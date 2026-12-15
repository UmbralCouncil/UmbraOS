#[path = "common.rs"]
mod common;

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::{IsTerminal, Read, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

// ---------------------------------------------------------------------------
// Minimal terminal handling: `stty` for raw mode (no extra crates), ANSI
// escapes for drawing. The daemon does all validation; this is only a view.
// ---------------------------------------------------------------------------

struct RawMode {
    saved: String,
}

impl RawMode {
    fn enter() -> Option<Self> {
        let saved = Command::new("stty")
            .arg("-g")
            .stdin(Stdio::inherit())
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())?;
        let _ = Command::new("stty")
            .args(["raw", "-echo"])
            .stdin(Stdio::inherit())
            .status();
        Some(Self { saved })
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = Command::new("stty")
            .arg(&self.saved)
            .stdin(Stdio::inherit())
            .status();
    }
}

fn terminal_size() -> (usize, usize) {
    // (cols, rows)
    if let Ok(output) = Command::new("stty")
        .arg("size")
        .stdin(Stdio::inherit())
        .output()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        let nums: Vec<usize> = text.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        if nums.len() == 2 {
            let cols = if nums[1] >= 20 { nums[1] } else { 80 };
            let rows = if nums[0] >= 5 { nums[0] } else { 24 };
            return (cols, rows);
        }
    }
    (80, 24)
}

#[derive(Clone, PartialEq)]
enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
    Backspace,
    Tab,
    Char(char),
}

fn parse_keys(chunk: &[u8]) -> Vec<Key> {
    let mut keys = Vec::new();
    let mut i = 0;
    while i < chunk.len() {
        match chunk[i] {
            0x1b if i + 2 < chunk.len() && chunk[i + 1] == b'[' => {
                keys.push(match chunk[i + 2] {
                    b'A' => Key::Up,
                    b'B' => Key::Down,
                    b'C' => Key::Right,
                    b'D' => Key::Left,
                    _ => Key::Escape,
                });
                i += 3;
            }
            0x1b => {
                keys.push(Key::Escape);
                i += 1;
            }
            b'\r' | b'\n' => {
                keys.push(Key::Enter);
                i += 1;
            }
            0x7f | 0x08 => {
                keys.push(Key::Backspace);
                i += 1;
            }
            b'\t' => {
                keys.push(Key::Tab);
                i += 1;
            }
            0x01..=0x1a => {
                i += 1; // ignore other control keys
            }
            _ => {
                let rest = &chunk[i..];
                match std::str::from_utf8(rest) {
                    Ok(s) => {
                        let ch = s.chars().next().unwrap();
                        keys.push(Key::Char(ch));
                        i += ch.len_utf8();
                    }
                    Err(_) => i += 1,
                }
            }
        }
    }
    keys
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

struct Field {
    id: String,
    category: String,
    label: String,
    description: String,
    kind: String,
    options: Vec<Value>,
    min: i64,
    max: i64,
}

struct App {
    schema: Vec<Field>,
    effective: Map<String, Value>,
    draft: Map<String, Value>,
    categories: Vec<String>,
    category: usize,
    selected: usize, // index into visible_fields()
    search: String,
    searching: bool,
    editing: bool,
    edit_buf: String,
    message: String,
    error: Option<String>,
    parse_error: Option<String>,
    quit_armed: bool,
    applying: bool,
}

impl App {
    fn load() -> Result<Self, String> {
        let reply = common::call("GET_SCHEMA", json!({}))?;
        let mut app = App {
            schema: Vec::new(),
            effective: Map::new(),
            draft: Map::new(),
            categories: Vec::new(),
            category: 0,
            selected: 0,
            search: String::new(),
            searching: false,
            editing: false,
            edit_buf: String::new(),
            message: String::new(),
            error: None,
            parse_error: None,
            quit_armed: false,
            applying: false,
        };
        app.apply_reply(&reply);
        Ok(app)
    }

    fn apply_reply(&mut self, reply: &Value) {
        self.schema = reply
            .get("schema")
            .and_then(Value::as_array)
            .map(|fields| {
                fields
                    .iter()
                    .map(|f| Field {
                        id: f["id"].as_str().unwrap_or("").to_string(),
                        category: f["category"].as_str().unwrap_or("").to_string(),
                        label: f["label"].as_str().unwrap_or("").to_string(),
                        description: f["description"].as_str().unwrap_or("").to_string(),
                        kind: f["kind"].as_str().unwrap_or("").to_string(),
                        options: f
                            .get("options")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default(),
                        min: f.get("min").and_then(Value::as_i64).unwrap_or(0),
                        max: f.get("max").and_then(Value::as_i64).unwrap_or(64),
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.effective = reply
            .get("effective")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        self.draft = self.effective.clone();
        self.parse_error = reply
            .get("parseError")
            .and_then(Value::as_str)
            .map(str::to_string);
        self.categories.clear();
        for field in &self.schema {
            if !self.categories.contains(&field.category) {
                self.categories.push(field.category.clone());
            }
        }
        self.selected = 0;
    }

    fn reload(&mut self) {
        match common::call("GET_SCHEMA", json!({})) {
            Ok(reply) => {
                self.apply_reply(&reply);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn visible_fields(&self) -> Vec<usize> {
        let query = self.search.to_lowercase();
        self.schema
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                if !query.is_empty() {
                    return f.label.to_lowercase().contains(&query)
                        || f.description.to_lowercase().contains(&query)
                        || f.category.to_lowercase().contains(&query);
                }
                self.categories.get(self.category).map(|c| &f.category == c).unwrap_or(true)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn selected_field(&self) -> Option<&Field> {
        self.visible_fields()
            .get(self.selected)
            .map(|&i| &self.schema[i])
    }

    fn changed(&self) -> Map<String, Value> {
        let mut patch = Map::new();
        for field in &self.schema {
            if self.draft.get(&field.id) != self.effective.get(&field.id) {
                if let Some(value) = self.draft.get(&field.id) {
                    patch.insert(field.id.clone(), value.clone());
                }
            }
        }
        patch
    }

    fn adjust(&mut self, direction: i64) {
        let Some(field) = self.selected_field().cloned_field() else { return };
        let current = self.draft.get(&field.id).cloned().unwrap_or(json!(null));
        let next = match field.kind.as_str() {
            "bool" => Value::Bool(direction > 0 || current.as_bool() == Some(false) && direction == 0),
            "enum" => {
                if field.options.is_empty() {
                    current.clone()
                } else {
                    let idx = field
                        .options
                        .iter()
                        .position(|o| o == &current)
                        .unwrap_or(0);
                    let len = field.options.len() as i64;
                    let next = (idx as i64 + direction).rem_euclid(len);
                    field.options[next as usize].clone()
                }
            }
            "int" => {
                let n = current.as_i64().unwrap_or(field.min) + direction;
                json!(n.clamp(field.min, field.max))
            }
            _ => current.clone(),
        };
        if field.kind == "bool" && direction != 0 {
            // Left/right on a toggle flips it either way.
            self.draft.insert(field.id.clone(), Value::Bool(current.as_bool() != Some(true)));
        } else {
            self.draft.insert(field.id.clone(), next);
        }
        self.quit_armed = false;
    }

    fn activate(&mut self, out: &mut impl Write) {
        let Some(field) = self.selected_field().cloned_field() else { return };
        match field.kind.as_str() {
            "bool" => self.adjust(0),
            "enum" => self.adjust(1),
            "string" => {
                self.edit_buf = self
                    .draft
                    .get(&field.id)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                self.editing = true;
                self.draw(out);
            }
            _ => {}
        }
        let _ = out;
    }

    fn apply(&mut self, out: &mut impl Write) {
        let patch = self.changed();
        if patch.is_empty() {
            self.message = "No changes to apply.".into();
            return;
        }
        self.applying = true;
        self.message = "Writing settings and evaluating the flake…".into();
        self.draw(out);
        let step = (|| -> Result<(), String> {
            common::call("SET_SETTINGS", json!({"values": patch}))?;
            common::call("APPLY_SETTINGS", json!({}))?;
            Ok(())
        })();
        if let Err(e) = step {
            self.applying = false;
            self.error = Some(e);
            self.reload();
            return;
        }
        // Poll the daemon until the rebuild finishes.
        for _ in 0..1200 {
            std::thread::sleep(Duration::from_millis(500));
            match common::call("GET_STATUS", json!({})) {
                Ok(reply) => {
                    let state = reply["status"]["state"].as_str().unwrap_or("").to_string();
                    self.message = match state.as_str() {
                        "evaluating" => "Evaluating flake…".into(),
                        "rebuilding" => "Rebuilding system (nixos-rebuild switch)…".into(),
                        _ => self.message.clone(),
                    };
                    self.draw(out);
                    match state.as_str() {
                        "succeeded" => {
                            self.applying = false;
                            self.error = None;
                            self.message = "Settings applied. Log out/in for session changes to take effect.".into();
                            self.reload();
                            return;
                        }
                        "failed" => {
                            self.applying = false;
                            self.error = Some(
                                reply["status"]["error"]
                                    .as_str()
                                    .unwrap_or("apply failed")
                                    .to_string(),
                            );
                            self.reload();
                            return;
                        }
                        _ => {}
                    }
                }
                Err(e) => {
                    self.error = Some(format!("lost contact with settings service: {e}"));
                    break;
                }
            }
        }
        self.applying = false;
    }

    fn widget(&self, field: &Field) -> String {
        let value = self.draft.get(&field.id).cloned().unwrap_or(json!(null));
        match field.kind.as_str() {
            "bool" => {
                if value.as_bool() == Some(true) {
                    "[✓] on".into()
                } else {
                    "[ ] off".into()
                }
            }
            "enum" => format!("< {} >", value.as_str().unwrap_or("?")),
            "int" => {
                let n = value.as_i64().unwrap_or(field.min);
                let span = (field.max - field.min).max(1);
                let filled = (((n - field.min) * 20) / span).clamp(0, 20) as usize;
                let bar: String = (0..20)
                    .map(|i| if i < filled { '█' } else { '░' })
                    .collect();
                format!("{bar} {n}")
            }
            _ => {
                if self.editing
                    && self.selected_field().map(|f| f.id.clone()) == Some(field.id.clone())
                {
                    format!("\"{}\"▊", self.edit_buf)
                } else {
                    format!("\"{}\"", value.as_str().unwrap_or(""))
                }
            }
        }
    }

    fn draw(&self, out: &mut impl Write) {
        let (cols, rows) = terminal_size();
        let mut lines: Vec<String> = Vec::new();
        let title = " UmbraOS Settings ";
        let status = if self.applying {
            "applying…"
        } else if !self.changed().is_empty() {
            "● unsaved changes"
        } else {
            "up to date"
        };
        lines.push(format!("{title}{}", "─".repeat(cols.saturating_sub(title.chars().count()))));
        lines.push(format!("  {status}   /={} search  a=apply  r=reload  q=quit", if self.searching {"…"} else {" "}));
        if self.applying || !self.message.is_empty() {
            lines.push(format!("  {}", self.message));
        }
        if let Some(error) = &self.error {
            for chunk in wrap(error, cols.saturating_sub(4).max(20)) {
                lines.push(format!("  error: {chunk}"));
            }
        }
        if let Some(parse_error) = &self.parse_error {
            lines.push("  ! user-settings.nix could not be parsed; press r in the".into());
            lines.push("    CLI (umbra-settingsctl reset) to restore defaults.".into());
            let _ = parse_error;
        }
        if !self.search.is_empty() || self.searching {
            lines.push(format!("  search: \"{}\"", self.search));
        }
        lines.push(String::new());

        let visible = self.visible_fields();
        let mut current_category = String::new();
        for (row, &idx) in visible.iter().enumerate() {
            let field = &self.schema[idx];
            if self.search.is_empty() && field.category != current_category {
                current_category = field.category.clone();
                lines.push(format!("  {}", field.category.to_uppercase()));
            } else if !self.search.is_empty() && field.category != current_category {
                current_category = field.category.clone();
                lines.push(format!("  {} —", field.category));
            }
            let marker = if row == self.selected { "›" } else { " " };
            lines.push(format!(
                "  {marker} {:<26} {}",
                field.label,
                self.widget(field)
            ));
            if row == self.selected {
                lines.push(format!("      {}", field.description));
            }
        }
        if visible.is_empty() {
            lines.push("  (no settings match)".into());
        }
        while lines.len() < rows.saturating_sub(2) {
            lines.push(String::new());
        }
        if self.search.is_empty() && !self.categories.is_empty() {
            let cats: Vec<String> = self
                .categories
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    if i == self.category { format!("[{c}]") } else { format!(" {c} ") }
                })
                .collect();
            lines.push(format!("  Tab ◀ {} ▶", cats.join("")));
        }
        lines.push("  ↑↓/jk move · ←→/hl adjust · Enter edit · space toggle/cycle · a apply · r reload · q quit".into());

        let mut frame = String::from("\x1b[H\x1b[2J");
        for (i, line) in lines.iter().take(rows).enumerate() {
            if i > 0 {
                frame.push_str("\r\n");
            }
            frame.push_str(&truncate(line, cols));
        }
        let _ = out.write_all(frame.as_bytes());
        let _ = out.flush();
    }
}

trait CloneField {
    fn cloned_field(&self) -> Option<Field>;
}

impl CloneField for Option<&Field> {
    fn cloned_field(&self) -> Option<Field> {
        self.map(|f| Field {
            id: f.id.clone(),
            category: f.category.clone(),
            label: f.label.clone(),
            description: f.description.clone(),
            kind: f.kind.clone(),
            options: f.options.clone(),
            min: f.min,
            max: f.max,
        })
    }
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if line.chars().count() + word.chars().count() + 1 > width && !line.is_empty() {
            lines.push(line);
            line = String::new();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn truncate(text: &str, cols: usize) -> String {
    if text.chars().count() <= cols {
        text.to_string()
    } else {
        text.chars().take(cols.saturating_sub(1)).collect()
    }
}

fn print_plain() -> i32 {
    match common::call("GET_SCHEMA", json!({})) {
        Ok(reply) => {
            let schema: Vec<Value> = reply["schema"].as_array().cloned().unwrap_or_default();
            let effective: Map<String, Value> = reply["effective"]
                .as_object()
                .cloned()
                .unwrap_or_default();
            let mut by_category: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            for field in &schema {
                by_category
                    .entry(field["category"].as_str().unwrap_or("").to_string())
                    .or_default()
                    .push(field.clone());
            }
            for (category, fields) in &by_category {
                println!("{category}");
                for field in fields {
                    let id = field["id"].as_str().unwrap_or("");
                    println!(
                        "  {id} = {}",
                        effective.get(id).map(|v| v.to_string()).unwrap_or_default()
                    );
                }
            }
            if let Some(error) = reply.get("parseError").and_then(Value::as_str) {
                eprintln!("warning: {error}");
            }
            0
        }
        Err(e) => {
            eprintln!("umbra-settings: {e}");
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--plain") || !std::io::stdout().is_terminal() {
        std::process::exit(print_plain());
    }

    let _raw = RawMode::enter();
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(b"\x1b[?1049h"); // alternate screen
    let mut app = match App::load() {
        Ok(app) => app,
        Err(e) => {
            let _ = stdout.write_all(format!("umbra-settings: {e}\r\nIs umbra-settings-backend running?\r\n").as_bytes());
            std::process::exit(1);
        }
    };
    app.draw(&mut stdout);

    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut buffer = [0u8; 64];
    'main: loop {
        let n = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        for key in parse_keys(&buffer[..n]) {
            if app.searching || app.editing {
                match key {
                    Key::Enter => {
                        if app.editing {
                            if let Some(field) = app.selected_field().cloned_field() {
                                app.draft
                                    .insert(field.id, Value::String(app.edit_buf.clone()));
                            }
                            app.editing = false;
                        } else {
                            app.searching = false;
                        }
                    }
                    Key::Escape => {
                        app.editing = false;
                        app.searching = false;
                        if !app.search.is_empty() {
                            app.search.clear();
                            app.selected = 0;
                        }
                    }
                    Key::Backspace => {
                        if app.editing {
                            app.edit_buf.pop();
                        } else {
                            app.search.pop();
                            app.selected = 0;
                        }
                    }
                    Key::Char(ch) => {
                        if app.editing {
                            app.edit_buf.push(ch);
                        } else {
                            app.search.push(ch);
                            app.selected = 0;
                        }
                    }
                    Key::Up => app.selected = app.selected.saturating_sub(1),
                    Key::Down => {
                        let len = app.visible_fields().len();
                        if len > 0 {
                            app.selected = (app.selected + 1).min(len - 1);
                        }
                    }
                    _ => {}
                }
                app.draw(&mut stdout);
                continue;
            }
            match key {
                Key::Char('q') => {
                    if !app.changed().is_empty() && !app.quit_armed {
                        app.quit_armed = true;
                        app.message = "Unsaved changes — press q again to quit without applying.".into();
                    } else {
                        break 'main;
                    }
                }
                Key::Up | Key::Char('k') => {
                    app.selected = app.selected.saturating_sub(1);
                }
                Key::Down | Key::Char('j') => {
                    let len = app.visible_fields().len();
                    if len > 0 {
                        app.selected = (app.selected + 1).min(len - 1);
                    }
                }
                Key::Left | Key::Char('h') => app.adjust(-1),
                Key::Right | Key::Char('l') => app.adjust(1),
                Key::Char(' ') => {
                    let kind = app.selected_field().map(|f| f.kind.clone()).unwrap_or_default();
                    if kind == "bool" {
                        app.adjust(0);
                    } else if kind == "enum" {
                        app.adjust(1);
                    }
                }
                Key::Enter => app.activate(&mut stdout),
                Key::Tab => {
                    if app.search.is_empty() && !app.categories.is_empty() {
                        app.category = (app.category + 1) % app.categories.len();
                        app.selected = 0;
                    }
                }
                Key::Char('/') => {
                    app.searching = true;
                }
                Key::Char('a') => app.apply(&mut stdout),
                Key::Char('r') if app.parse_error.is_some() => {
                    match common::call("RESET_SETTINGS", json!({})) {
                        Ok(_) => {
                            app.message = "Settings reset to defaults.".into();
                            app.reload();
                        }
                        Err(e) => app.error = Some(e),
                    }
                }
                Key::Char('r') => app.reload(),
                Key::Escape => {
                    app.quit_armed = false;
                    app.message.clear();
                }
                _ => {}
            }
            if key != Key::Char('q') {
                app.quit_armed = false;
            }
        }
        app.draw(&mut stdout);
    }
    let _ = stdout.write_all(b"\x1b[?1049l");
    let _ = stdout.flush();
}
