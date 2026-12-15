use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

// Absolute tool paths are substituted by default.nix at package build time.
// In dev builds (cargo run/test) the placeholders survive, and only then may
// environment overrides redirect paths — the installed systemd service runs
// with a fixed environment, so a user cannot widen this daemon's scope.
const NIX: &str = "@NIX@";
const NIXOS_REBUILD: &str = "@NIXOS_REBUILD@";

const DEFAULT_SOCKET: &str = "/run/umbra-settings/backend.sock";
const DEFAULT_SETTINGS_FILE: &str = "/etc/umbra/modules/desktop/user-settings.nix";
const DEFAULT_INSTALLER_FILE: &str = "/etc/umbra/installer-settings.nix";
const DEFAULT_FLAKE_ROOT: &str = "path:/etc/umbra";
const DEFAULT_CONFIG: &str = "default";
const LOG_PATH: &str = "/var/log/umbra-settings.log";

fn dev_overrides_allowed() -> bool {
    NIX.starts_with('@')
}

fn setting_path(env: &str, default: &str) -> String {
    if dev_overrides_allowed() {
        if let Ok(value) = std::env::var(env) {
            if !value.is_empty() {
                return value;
            }
        }
    }
    default.to_string()
}

fn socket_path() -> String {
    setting_path("UMBRA_SETTINGS_SOCKET", DEFAULT_SOCKET)
}
fn settings_file() -> String {
    setting_path("UMBRA_SETTINGS_FILE", DEFAULT_SETTINGS_FILE)
}
fn installer_file() -> String {
    setting_path("UMBRA_INSTALLER_FILE", DEFAULT_INSTALLER_FILE)
}
fn flake_root() -> String {
    setting_path("UMBRA_FLAKE_ROOT", DEFAULT_FLAKE_ROOT)
}
fn nixos_config() -> String {
    setting_path("UMBRA_NIXOS_CONFIG", DEFAULT_CONFIG)
}
fn nix_bin() -> String {
    if dev_overrides_allowed() {
        if let Ok(value) = std::env::var("UMBRA_NIX_BIN") {
            if !value.is_empty() {
                return value;
            }
        }
        "nix".to_string()
    } else {
        NIX.to_string()
    }
}
fn rebuild_bin() -> String {
    if dev_overrides_allowed() {
        if let Ok(value) = std::env::var("UMBRA_NIXOS_REBUILD_BIN") {
            if !value.is_empty() {
                return value;
            }
        }
        "nixos-rebuild".to_string()
    } else {
        NIXOS_REBUILD.to_string()
    }
}

// ---------------------------------------------------------------------------
// Schema: the single authoritative list of TUI-editable settings. Every
// field maps to a key in the flake's `settings` attrset (see UmbraOS
// flake.nix baseSettings defaults, which must be kept in sync).
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize)]
struct Field {
    id: String,
    category: String,
    label: String,
    description: String,
    kind: String, // "string" | "bool" | "int" | "enum"
    default: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<i64>,
}

fn schema() -> Vec<Field> {
    let s = |v: &str| Value::String(v.to_string());
    vec![
        Field { id: "hostName".into(), category: "System".into(),
            label: "Host name".into(),
            description: "Network host name of this machine (networking.hostName).".into(),
            kind: "string".into(), default: s("umbradev"), options: None, min: None, max: None },
        Field { id: "timeZone".into(), category: "System".into(),
            label: "Time zone".into(),
            description: "IANA time zone name, e.g. America/Chicago or Europe/Berlin.".into(),
            kind: "string".into(), default: s("America/Chicago"), options: None, min: None, max: None },
        Field { id: "i18n.defaultLocale".into(), category: "System".into(),
            label: "Locale".into(),
            description: "Default system locale (i18n.defaultLocale).".into(),
            kind: "enum".into(), default: s("en_US.UTF-8"),
            options: Some(["en_US.UTF-8","en_GB.UTF-8","de_DE.UTF-8","fr_FR.UTF-8","es_ES.UTF-8","it_IT.UTF-8","pt_BR.UTF-8","ja_JP.UTF-8"].iter().map(|v| s(v)).collect()),
            min: None, max: None },
        Field { id: "desktop.colorScheme".into(), category: "Appearance".into(),
            label: "Color scheme".into(),
            description: "GTK colour scheme: dark (Adwaita-dark) or light (Adwaita).".into(),
            kind: "enum".into(), default: s("dark"),
            options: Some(vec![s("dark"), s("light")]), min: None, max: None },
        Field { id: "desktop.gaps".into(), category: "Appearance".into(),
            label: "Window gaps".into(),
            description: "Gap (pixels) around Niri windows.".into(),
            kind: "int".into(), default: json!(8), options: None, min: Some(0), max: Some(32) },
        Field { id: "desktop.animations".into(), category: "Appearance".into(),
            label: "Animation speed".into(),
            description: "Niri animation slowdown: slow, normal or fast.".into(),
            kind: "enum".into(), default: s("normal"),
            options: Some(vec![s("slow"), s("normal"), s("fast")]), min: None, max: None },
        Field { id: "accessibility.cursorSize".into(), category: "Accessibility".into(),
            label: "Cursor size".into(),
            description: "Pointer cursor size in pixels.".into(),
            kind: "int".into(), default: json!(24), options: None, min: Some(16), max: Some(64) },
        Field { id: "keyboardLayout".into(), category: "Input".into(),
            label: "Keyboard layout".into(),
            description: "XKB keyboard layout used by the Niri session.".into(),
            kind: "enum".into(), default: s("us"),
            options: Some(["us","gb","de","fr","es","it","br","pl","se","no","dk","fi"].iter().map(|v| s(v)).collect()),
            min: None, max: None },
        Field { id: "desktop.focusFollowsMouse".into(), category: "Input".into(),
            label: "Focus follows mouse".into(),
            description: "Move keyboard focus to the window under the pointer.".into(),
            kind: "bool".into(), default: json!(true), options: None, min: None, max: None },
        Field { id: "desktop.touchpadTap".into(), category: "Input".into(),
            label: "Touchpad tap-to-click".into(),
            description: "Tap the touchpad to click.".into(),
            kind: "bool".into(), default: json!(true), options: None, min: None, max: None },
        Field { id: "networking.firewall".into(), category: "Network".into(),
            label: "Firewall".into(),
            description: "Enable the NixOS firewall (networking.firewall).".into(),
            kind: "bool".into(), default: json!(true), options: None, min: None, max: None },
    ]
}

fn defaults_nested() -> Value {
    let mut root = json!({});
    for field in schema() {
        set_path(&mut root, &field.id, field.default.clone());
    }
    root
}

fn split_id(id: &str) -> Vec<&str> {
    id.split('.').collect()
}

fn set_path(root: &mut Value, id: &str, value: Value) {
    let parts = split_id(id);
    let mut current = root;
    for part in &parts[..parts.len() - 1] {
        if !current.is_object() {
            *current = json!({});
        }
        current = current
            .as_object_mut()
            .unwrap()
            .entry(part.to_string())
            .or_insert_with(|| json!({}));
    }
    if !current.is_object() {
        *current = json!({});
    }
    current
        .as_object_mut()
        .unwrap()
        .insert(parts[parts.len() - 1].to_string(), value);
}

fn get_path<'a>(root: &'a Value, id: &str) -> Option<&'a Value> {
    let mut current = root;
    for part in split_id(id) {
        current = current.get(part)?;
    }
    Some(current)
}

fn deep_merge(base: &mut Value, overlay: &Value) {
    match (base, overlay) {
        (Value::Object(b), Value::Object(o)) => {
            for (key, value) in o {
                match b.get_mut(key) {
                    Some(existing) => deep_merge(existing, value),
                    None => {
                        b.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (slot, overlay) => *slot = overlay.clone(),
    }
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

fn valid_hostname(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 63
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn valid_timezone(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !value.starts_with('/')
        && !value.ends_with('/')
        && !value.contains("..")
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '+' | '-' | '.'))
        && value.split('/').all(|segment| !segment.is_empty())
}

fn validate_string_field(field: &Field, value: &str) -> Result<(), String> {
    if value.chars().any(|c| c.is_control()) || value.len() > 256 {
        return Err(format!("{}: invalid string", field.label));
    }
    match field.id.as_str() {
        "hostName" if !valid_hostname(value) => {
            Err("hostName must be 1-63 letters, digits or hyphens, not starting or ending with a hyphen".into())
        }
        "timeZone" if !valid_timezone(value) => {
            Err("timeZone must be an IANA name such as America/Chicago or Europe/Berlin".into())
        }
        _ => Ok(()),
    }
}

/// Validate a patch of id -> value against the schema. Returns the patch.
fn validate_patch(patch: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let fields: BTreeMap<String, Field> =
        schema().into_iter().map(|f| (f.id.clone(), f)).collect();
    let mut checked = Map::new();
    for (id, value) in patch {
        let field = fields
            .get(id)
            .ok_or_else(|| format!("unknown setting: {id}"))?;
        match field.kind.as_str() {
            "bool" => {
                if !value.is_boolean() {
                    return Err(format!("{} must be true or false", field.label));
                }
            }
            "int" => {
                let n = value
                    .as_i64()
                    .ok_or_else(|| format!("{} must be a whole number", field.label))?;
                if (field.min.is_some() && n < field.min.unwrap())
                    || (field.max.is_some() && n > field.max.unwrap())
                {
                    return Err(format!(
                        "{} must be between {} and {}",
                        field.label,
                        field.min.unwrap_or(i64::MIN),
                        field.max.unwrap_or(i64::MAX)
                    ));
                }
            }
            "enum" => {
                let options = field.options.as_ref().unwrap();
                if !options.contains(value) {
                    return Err(format!(
                        "{} must be one of: {}",
                        field.label,
                        options
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            }
            "string" => {
                let text = value
                    .as_str()
                    .ok_or_else(|| format!("{} must be text", field.label))?;
                validate_string_field(field, text)?;
            }
            other => return Err(format!("unsupported field kind {other}")),
        }
        checked.insert(id.clone(), value.clone());
    }
    Ok(checked)
}

// ---------------------------------------------------------------------------
// Minimal Nix attrset parser for the generated/ subset format:
// attrsets, strings, integers, floats, booleans, null, dotted attr paths,
// # and /* */ comments. Anything else is rejected with a clear error so a
// hand-written exotic expression is never silently mangled.
// ---------------------------------------------------------------------------

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

#[derive(Debug, PartialEq)]
enum ParsedValue {
    Object(BTreeMap<String, ParsedValue>),
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Null,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self { bytes: text.as_bytes(), pos: 0 }
    }

    fn error(&self, message: &str) -> String {
        let line = self.bytes[..self.pos.min(self.bytes.len())]
            .iter()
            .filter(|&&b| b == b'\n')
            .count()
            + 1;
        format!("{message} (line {line})")
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) -> Result<(), String> {
        loop {
            match self.peek() {
                Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r') => self.pos += 1,
                Some(b'#') => {
                    while let Some(b) = self.peek() {
                        if b == b'\n' {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                Some(b'/') if self.bytes.get(self.pos + 1) == Some(&b'*') => {
                    self.pos += 2;
                    let mut closed = false;
                    while self.pos + 1 < self.bytes.len() {
                        if self.bytes[self.pos] == b'*' && self.bytes[self.pos + 1] == b'/' {
                            self.pos += 2;
                            closed = true;
                            break;
                        }
                        self.pos += 1;
                    }
                    if !closed {
                        return Err(self.error("unterminated block comment"));
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), String> {
        self.skip_ws()?;
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.error(&format!("expected '{}'", byte as char)))
        }
    }

    fn parse_ident(&mut self) -> Result<String, String> {
        self.skip_ws()?;
        let start = self.pos;
        match self.peek() {
            Some(b) if b.is_ascii_alphabetic() || b == b'_' => self.pos += 1,
            _ => return Err(self.error("expected an attribute name")),
        }
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'\'' | b'-') {
                self.pos += 1;
            } else {
                break;
            }
        }
        Ok(std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| self.error("invalid UTF-8 in attribute name"))?
            .to_string())
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.skip_ws()?;
        if self.peek() != Some(b'"') {
            return Err(self.error("expected a string"));
        }
        self.pos += 1;
        let mut out = String::new();
        loop {
            match self.peek() {
                None => return Err(self.error("unterminated string")),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    match self.peek() {
                        Some(b'"') => out.push('"'),
                        Some(b'\\') => out.push('\\'),
                        Some(b'n') => out.push('\n'),
                        Some(b'r') => out.push('\r'),
                        Some(b't') => out.push('\t'),
                        Some(b'$') => out.push('$'),
                        other => {
                            return Err(self.error(&format!(
                                "unsupported string escape \\{}",
                                other.map(|b| b as char).unwrap_or('?')
                            )))
                        }
                    }
                    self.pos += 1;
                }
                Some(_) => {
                    // Copy one UTF-8 char.
                    let rest = std::str::from_utf8(&self.bytes[self.pos..])
                        .map_err(|_| self.error("invalid UTF-8 in string"))?;
                    let ch = rest.chars().next().unwrap();
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    fn parse_number(&mut self) -> Result<ParsedValue, String> {
        self.skip_ws()?;
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let mut digits = false;
        while matches!(self.peek(), Some(b) if b.is_ascii_digit()) {
            digits = true;
            self.pos += 1;
        }
        if !digits {
            return Err(self.error("expected a number"));
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            while matches!(self.peek(), Some(b) if b.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap();
        if is_float {
            text.parse::<f64>()
                .map(ParsedValue::Float)
                .map_err(|_| self.error("invalid number"))
        } else {
            text.parse::<i64>()
                .map(ParsedValue::Int)
                .map_err(|_| self.error("invalid number"))
        }
    }

    fn parse_value(&mut self) -> Result<ParsedValue, String> {
        self.skip_ws()?;
        match self.peek() {
            Some(b'{') => self.parse_attrset(),
            Some(b'"') => Ok(ParsedValue::Str(self.parse_string()?)),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_number(),
            Some(b) if b.is_ascii_alphabetic() || b == b'_' => {
                let word = self.parse_ident()?;
                match word.as_str() {
                    "true" => Ok(ParsedValue::Bool(true)),
                    "false" => Ok(ParsedValue::Bool(false)),
                    "null" => Ok(ParsedValue::Null),
                    _ => Err(self.error(&format!(
                        "unsupported expression '{word}'; only literal attrsets, strings, numbers and booleans are supported"
                    ))),
                }
            }
            _ => Err(self.error("expected a value")),
        }
    }

    fn insert_path(
        map: &mut BTreeMap<String, ParsedValue>,
        path: &[String],
        value: ParsedValue,
    ) -> Result<(), String> {
        if path.len() == 1 {
            // Dotted paths and nested sets for the same prefix merge
            // (desktop.gaps = 4; desktop = { colorScheme = "x"; };);
            // duplicate leaf values are still an error.
            if let Some(ParsedValue::Object(existing)) = map.get_mut(&path[0]) {
                if let ParsedValue::Object(incoming) = value {
                    for (key, child) in incoming {
                        Self::insert_path(existing, &[key], child)?;
                    }
                    return Ok(());
                }
                return Err(format!(
                    "duplicate attribute '{}' in settings file",
                    path[0]
                ));
            }
            if map.contains_key(&path[0]) {
                return Err(format!(
                    "duplicate attribute '{}' in settings file",
                    path[0]
                ));
            }
            map.insert(path[0].clone(), value);
            return Ok(());
        }
        let entry = map
            .entry(path[0].clone())
            .or_insert_with(|| ParsedValue::Object(BTreeMap::new()));
        match entry {
            ParsedValue::Object(child) => Self::insert_path(child, &path[1..], value),
            _ => Err(format!(
                "attribute '{}' is both a value and a set",
                path[0]
            )),
        }
    }

    fn parse_attrset(&mut self) -> Result<ParsedValue, String> {
        self.expect(b'{')?;
        let mut map = BTreeMap::new();
        loop {
            self.skip_ws()?;
            match self.peek() {
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(ParsedValue::Object(map));
                }
                None => return Err(self.error("unterminated attrset")),
                _ => {}
            }
            // Attribute path: ident (.ident)* or a quoted name.
            let mut path = Vec::new();
            loop {
                self.skip_ws()?;
                if self.peek() == Some(b'"') {
                    path.push(self.parse_string()?);
                } else {
                    path.push(self.parse_ident()?);
                }
                self.skip_ws()?;
                if self.peek() == Some(b'.') {
                    self.pos += 1;
                    continue;
                }
                break;
            }
            self.expect(b'=')?;
            let value = self.parse_value()?;
            self.expect(b';')?;
            Self::insert_path(&mut map, &path, value)?;
        }
    }
}

fn parsed_to_json(value: ParsedValue) -> Value {
    match value {
        ParsedValue::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, parsed_to_json(v)))
                .collect(),
        ),
        ParsedValue::Str(s) => Value::String(s),
        ParsedValue::Int(n) => json!(n),
        ParsedValue::Float(n) => serde_json::Number::from_f64(n)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        ParsedValue::Bool(b) => Value::Bool(b),
        ParsedValue::Null => Value::Null,
    }
}

fn parse_settings_text(text: &str) -> Result<Value, String> {
    let mut parser = Parser::new(text);
    parser.skip_ws()?;
    if parser.peek().is_none() {
        return Ok(json!({}));
    }
    let value = parser.parse_value()?;
    parser.skip_ws()?;
    if parser.peek().is_some() {
        return Err(parser.error("unexpected trailing content"));
    }
    match value {
        ParsedValue::Object(_) => Ok(parsed_to_json(value)),
        _ => Err("settings file must contain a single attribute set".into()),
    }
}

// ---------------------------------------------------------------------------
// Nix rendering (canonical form written by this daemon)
// ---------------------------------------------------------------------------

fn nix_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn render_value(value: &Value, indent: usize, out: &mut String) {
    match value {
        Value::Object(map) if map.is_empty() => out.push_str("{ }"),
        Value::Object(map) => {
            out.push_str("{\n");
            let pad = " ".repeat(indent + 2);
            for (key, child) in map {
                out.push_str(&pad);
                out.push_str(&format!("{} = ", key));
                render_value(child, indent + 2, out);
                out.push_str(";\n");
            }
            out.push_str(&" ".repeat(indent));
            out.push('}');
        }
        Value::String(s) => out.push_str(&format!("\"{}\"", nix_escape(s))),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::Null => out.push_str("null"),
        Value::Array(_) => out.push_str("[ ]"), // schema has no array settings
    }
}

fn render_settings(values: &Value) -> String {
    let mut out = String::from(
        "# Generated by Umbra Settings. Manual edits are supported for plain\n\
         # literal attrsets; anything else is rejected on the next save.\n",
    );
    render_value(values, 0, &mut out);
    out.push('\n');
    out
}

// ---------------------------------------------------------------------------
// File access (scoped: exactly one fixed file, never a symlink target)
// ---------------------------------------------------------------------------

fn read_file_values(path: &str) -> Result<(Option<String>, Value), String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((None, json!({}))),
        Err(e) => return Err(format!("cannot inspect {path}: {e}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{path} must be a regular file, not a symlink"));
    }
    if !dev_overrides_allowed() && metadata.uid() != 0 {
        return Err(format!("{path} must be owned by root"));
    }
    let text = fs::read_to_string(path)
        .map_err(|e| format!("cannot read {path}: {e}"))?;
    let values = parse_settings_text(&text)
        .map_err(|e| format!("cannot parse {path}: {e}"))?;
    Ok((Some(text), values))
}

fn write_file_atomic(path: &str, content: &str) -> Result<(), String> {
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(format!("{path} must be a regular file, not a symlink"));
        }
    }
    let dir = Path::new(path)
        .parent()
        .ok_or_else(|| format!("invalid settings path {path}"))?;
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let temporary = dir.join(format!(".user-settings.nix.tmp-{}", std::process::id()));
    let _ = fs::remove_file(&temporary);
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&temporary)
            .map_err(|e| format!("cannot create settings temp file: {e}"))?;
        file.write_all(content.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("cannot persist settings: {e}"))?;
    }
    fs::rename(&temporary, path)
        .map_err(|e| format!("cannot install settings file: {e}"))?;
    if let Ok(dir_file) = OpenOptions::new().read(true).open(dir) {
        let _ = dir_file.sync_all();
    }
    Ok(())
}

fn effective_values() -> Result<(Value, Value, Option<String>), String> {
    let mut effective = defaults_nested();
    let (_, installer) = read_file_values(&installer_file()).unwrap_or((None, json!({})));
    deep_merge(&mut effective, &installer);
    let (raw, user) = read_file_values(&settings_file())?;
    deep_merge(&mut effective, &user);
    // Project onto schema fields only, in schema order.
    let mut projected = Map::new();
    for field in schema() {
        if let Some(value) = get_path(&effective, &field.id) {
            projected.insert(field.id.clone(), value.clone());
        }
    }
    Ok((Value::Object(projected), user, raw))
}

// ---------------------------------------------------------------------------
// Nix evaluation / rebuild
// ---------------------------------------------------------------------------

fn log(message: &str) {
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(LOG_PATH)
    {
        let _ = writeln!(file, "{message}");
    }
}

fn run_command(program: &str, args: &[&str]) -> Result<std::process::Output, String> {
    log(&format!("executing {program} {}", args.join(" ")));
    Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("could not run {program}: {e}"))
}

fn eval_flake() -> Result<(), String> {
    let target = format!(
        "{}#nixosConfigurations.{}.config.system.build.toplevel.drvPath",
        flake_root(),
        nixos_config()
    );
    let result = run_command(&nix_bin(), &["eval", "--impure", "--raw", &target])?;
    if result.status.success() {
        Ok(())
    } else {
        let detail = String::from_utf8_lossy(&result.stderr).trim().to_string();
        let tail: Vec<&str> = detail.lines().rev().take(12).collect();
        let mut tail: Vec<&str> = tail.into_iter().rev().collect();
        tail.dedup();
        Err(format!("flake evaluation failed: {}", tail.join("\n")))
    }
}

fn rebuild_switch() -> Result<(), String> {
    let target = format!("{}#{}", flake_root(), nixos_config());
    let result = run_command(
        &rebuild_bin(),
        &["switch", "--impure", "--flake", &target],
    )?;
    if result.status.success() {
        Ok(())
    } else {
        let detail = String::from_utf8_lossy(&result.stderr).trim().to_string();
        let lines: Vec<&str> = detail.lines().rev().take(12).collect();
        let mut lines: Vec<&str> = lines.into_iter().rev().collect();
        lines.dedup();
        Err(format!("nixos-rebuild failed: {}", lines.join("\n")))
    }
}

/// Write new values, eval-check the flake, and roll the file back on failure.
fn write_and_check(new_values: &Value) -> Result<(), String> {
    let path = settings_file();
    let previous = match fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.file_type().is_symlink() && metadata.is_file() => {
            Some(fs::read(&path).map_err(|e| format!("cannot snapshot settings: {e}"))?)
        }
        Ok(_) => return Err(format!("{path} must be a regular file, not a symlink")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("cannot inspect {path}: {e}")),
    };
    write_file_atomic(&path, &render_settings(new_values))?;
    if let Err(error) = eval_flake() {
        let restored = match &previous {
            Some(bytes) => write_file_atomic(
                &path,
                &String::from_utf8_lossy(bytes),
            ),
            None => fs::remove_file(&path).map_err(|e| e.to_string()),
        };
        match restored {
            Ok(()) => Err(format!("{error}; previous settings were restored")),
            Err(r) => Err(format!("{error}; rollback also failed: {r}")),
        }
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Peer authorization: root, or a member of the wheel group (the same class
// of users the updater socket and nix trusted-users already trust).
// ---------------------------------------------------------------------------

fn wheel_authorized_uids(passwd: &str, group: &str) -> Result<Vec<u32>, String> {
    let mut wheel_gid: Option<u32> = None;
    let mut members: Vec<u32> = Vec::new();
    for line in group.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() >= 4 && parts[0] == "wheel" {
            wheel_gid = parts[2].parse().ok();
            for name in parts[3].split(',').filter(|n| !n.is_empty()) {
                for entry in passwd.lines() {
                    let fields: Vec<&str> = entry.split(':').collect();
                    if fields.len() >= 6 && fields[0] == name {
                        if let Ok(uid) = fields[2].parse() {
                            members.push(uid);
                        }
                    }
                }
            }
        }
    }
    let gid = wheel_gid.ok_or("no wheel group found")?;
    for entry in passwd.lines() {
        let fields: Vec<&str> = entry.split(':').collect();
        if fields.len() >= 6 {
            if let (Ok(uid), Ok(primary)) = (fields[2].parse::<u32>(), fields[3].parse::<u32>()) {
                if primary == gid && !members.contains(&uid) {
                    members.push(uid);
                }
            }
        }
    }
    Ok(members)
}

#[repr(C)]
struct UCred {
    pid: i32,
    uid: u32,
    gid: u32,
}

extern "C" {
    fn getsockopt(
        fd: i32,
        level: i32,
        optname: i32,
        optval: *mut UCred,
        optlen: *mut u32,
    ) -> i32;
}

fn peer_uid(stream: &UnixStream) -> Option<u32> {
    use std::os::unix::io::AsRawFd;
    let mut credential = UCred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of::<UCred>() as u32;
    // SOL_SOCKET = 1, SO_PEERCRED = 17 on Linux.
    let result = unsafe {
        getsockopt(
            stream.as_raw_fd(),
            1,
            17,
            &mut credential,
            &mut len,
        )
    };
    if result == 0 {
        Some(credential.uid)
    } else {
        None
    }
}

fn peer_authorized(stream: &UnixStream) -> bool {
    if dev_overrides_allowed() {
        return true;
    }
    let Some(uid) = peer_uid(stream) else {
        return false;
    };
    if uid == 0 {
        return true;
    }
    let (Ok(passwd), Ok(group)) = (
        fs::read_to_string("/etc/passwd"),
        fs::read_to_string("/etc/group"),
    ) else {
        return false;
    };
    wheel_authorized_uids(&passwd, &group)
        .map(|uids| uids.contains(&uid))
        .unwrap_or(false)
}

#[derive(Clone, Serialize)]
struct ApplyStatus {
    state: String, // idle | evaluating | rebuilding | succeeded | failed
    error: Option<String>,
}

impl Default for ApplyStatus {
    fn default() -> Self {
        Self { state: "idle".into(), error: None }
    }
}

fn schema_response(status: &ApplyStatus) -> Result<Value, String> {
    match effective_values() {
        Ok((effective, user, raw)) => Ok(json!({
            "ok": true,
            "status": status,
            "schema": schema(),
            "effective": effective,
            "fileValues": user,
            "fileExists": raw.is_some(),
            "rawText": raw,
            "settingsFile": settings_file(),
            "parseError": Value::Null,
        })),
        // A hand-edited file outside the supported subset must not brick the
        // UI: serve schema + defaults and let the client offer a reset.
        Err(error) => {
            let raw = fs::read_to_string(settings_file()).ok();
            let mut effective = Map::new();
            for field in schema() {
                effective.insert(field.id.clone(), field.default.clone());
            }
            Ok(json!({
                "ok": true,
                "status": status,
                "schema": schema(),
                "effective": Value::Object(effective),
                "fileValues": {},
                "fileExists": raw.is_some(),
                "rawText": raw,
                "settingsFile": settings_file(),
                "parseError": error,
            }))
        }
    }
}

fn set_settings(
    request: &Value,
    status: &ApplyStatus,
    write_lock: &Mutex<()>,
) -> Result<Value, String> {
    let _guard = write_lock
        .try_lock()
        .map_err(|_| "another settings write is in progress".to_string())?;
    let patch = request
        .get("values")
        .and_then(Value::as_object)
        .ok_or("values must be an object of setting id to value")?;
    let patch = validate_patch(patch)?;
    let (_, mut current, _) = effective_values_raw_user()?;
    if !current.is_object() {
        current = json!({});
    }
    for (id, value) in &patch {
        set_path(&mut current, id, value.clone());
    }
    write_and_check(&current)?;
    schema_response(status)
}

fn reset_settings(status: &ApplyStatus, write_lock: &Mutex<()>) -> Result<Value, String> {
    let _guard = write_lock
        .try_lock()
        .map_err(|_| "another settings write is in progress".to_string())?;
    write_and_check(&json!({}))?;
    schema_response(status)
}

fn handle(
    mut stream: UnixStream,
    apply_status: Arc<Mutex<ApplyStatus>>,
    write_lock: Arc<Mutex<()>>,
    apply_lock: Arc<Mutex<()>>,
) {
    let mut raw = String::new();
    if Read::by_ref(&mut stream)
        .take(65_537)
        .read_to_string(&mut raw)
        .is_err()
        || raw.len() > 65_536
    {
        return;
    }
    let authorized = peer_authorized(&stream);
    let mut reply = |payload: Value| {
        let body = payload.to_string();
        let _ = stream.write_all(
            format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            )
            .as_bytes(),
        );
    };
    let request: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(_) => {
            reply(json!({"ok": false, "error": "invalid request"}));
            return;
        }
    };
    if !authorized {
        reply(json!({"ok": false, "error": "not authorized: root or wheel group membership is required"}));
        return;
    }
    let action = request.get("action").and_then(Value::as_str).unwrap_or("");
    let result: Result<Value, String> = match action {
        "GET_SCHEMA" => {
            let status = apply_status.lock().unwrap().clone();
            schema_response(&status)
        }
        "GET_STATUS" => {
            let status = apply_status.lock().unwrap().clone();
            Ok(json!({"ok": true, "status": status}))
        }
        "SET_SETTINGS" => set_settings(
            &request,
            &apply_status.lock().unwrap().clone(),
            &write_lock,
        ),
        "RESET_SETTINGS" => reset_settings(
            &apply_status.lock().unwrap().clone(),
            &write_lock,
        ),
        "APPLY_SETTINGS" => match apply_lock.try_lock() {
            Ok(_guard) => {
                {
                    let mut status = apply_status.lock().unwrap();
                    status.state = "evaluating".into();
                    status.error = None;
                }
                let shared = Arc::clone(&apply_status);
                thread::spawn(move || {
                    let finish = |state: &str, error: Option<String>, shared: &Arc<Mutex<ApplyStatus>>| {
                        let mut status = shared.lock().unwrap();
                        status.state = state.into();
                        status.error = error;
                    };
                    if let Err(e) = eval_flake() {
                        log(&format!("apply eval failed: {e}"));
                        finish("failed", Some(e), &shared);
                        return;
                    }
                    {
                        let mut status = shared.lock().unwrap();
                        status.state = "rebuilding".into();
                    }
                    match rebuild_switch() {
                        Ok(()) => finish("succeeded", None, &shared),
                        Err(e) => {
                            log(&format!("apply rebuild failed: {e}"));
                            finish("failed", Some(e), &shared);
                        }
                    }
                });
                Ok(json!({"ok": true, "status": apply_status.lock().unwrap().clone()}))
            }
            Err(_) => Err("an apply is already in progress".into()),
        },
        _ => Err("unknown settings action".into()),
    };
    match result {
        Ok(payload) => reply(payload),
        Err(error) => {
            log(&error);
            reply(json!({"ok": false, "error": error}))
        }
    }
}

/// Current user-file values only (no installer/defaults merge) for patching.
fn effective_values_raw_user() -> Result<(Value, Value, Option<String>), String> {
    let (raw, user) = read_file_values(&settings_file())?;
    Ok((json!({}), user, raw))
}

fn main() {
    let socket = socket_path();
    if let Some(parent) = Path::new(&socket).parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).expect("could not bind settings socket");
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o660))
        .expect("could not secure settings socket");
    if !dev_overrides_allowed() {
        Command::new("chown")
            .args(["root:wheel", &socket])
            .status()
            .expect("could not set settings socket ownership");
    }
    let apply_status = Arc::new(Mutex::new(ApplyStatus::default()));
    let write_lock = Arc::new(Mutex::new(()));
    let apply_lock = Arc::new(Mutex::new(()));
    for stream in listener.incoming().flatten() {
        let status = Arc::clone(&apply_status);
        let write = Arc::clone(&write_lock);
        let apply = Arc::clone(&apply_lock);
        thread::spawn(move || handle(stream, status, write, apply));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validated(pairs: &[(&str, Value)]) -> Result<Map<String, Value>, String> {
        let patch: Map<String, Value> =
            pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        validate_patch(&patch)
    }

    #[test]
    fn rejects_unknown_and_mistyped_values() {
        assert!(validated(&[("nope", json!(1))]).is_err());
        assert!(validated(&[("desktop.gaps", json!("wide"))]).is_err());
        assert!(validated(&[("desktop.gaps", json!(33))]).is_err());
        assert!(validated(&[("desktop.gaps", json!(-1))]).is_err());
        assert!(validated(&[("desktop.colorScheme", json!("purple"))]).is_err());
        assert!(validated(&[("networking.firewall", json!("yes"))]).is_err());
        assert!(validated(&[("keyboardLayout", json!("xx"))]).is_err());
    }

    #[test]
    fn validates_hostname_and_timezone() {
        assert!(validated(&[("hostName", json!("my-box1"))]).is_ok());
        assert!(validated(&[("hostName", json!("-bad"))]).is_err());
        assert!(validated(&[("hostName", json!("bad-"))]).is_err());
        assert!(validated(&[("hostName", json!("bad name"))]).is_err());
        assert!(validated(&[("hostName", json!(""))]).is_err());
        assert!(validated(&[("timeZone", json!("Europe/Berlin"))]).is_ok());
        assert!(validated(&[("timeZone", json!("UTC"))]).is_ok());
        assert!(validated(&[("timeZone", json!("../etc/passwd"))]).is_err());
        assert!(validated(&[("timeZone", json!("America/../secret"))]).is_err());
        assert!(validated(&[("timeZone", json!("/America/Chicago"))]).is_err());
        assert!(validated(&[("hostName", json!("a\tb"))]).is_err());
    }

    #[test]
    fn round_trips_render_through_parser() {
        let mut values = defaults_nested();
        set_path(&mut values, "hostName", json!("workstation-2"));
        set_path(&mut values, "desktop.gaps", json!(20));
        set_path(&mut values, "desktop.focusFollowsMouse", json!(false));
        let rendered = render_settings(&values);
        let parsed = parse_settings_text(&rendered).unwrap();
        assert_eq!(parsed, values);
    }

    #[test]
    fn parser_reads_hand_edited_subset() {
        let text = "{\n  # a comment\n  hostName = \"box\"; /* block */\n  desktop.gaps = 4;\n  desktop = { colorScheme = \"light\"; };\n}\n";
        let parsed = parse_settings_text(text).unwrap();
        assert_eq!(parsed["hostName"], json!("box"));
        assert_eq!(parsed["desktop"]["gaps"], json!(4));
        assert_eq!(parsed["desktop"]["colorScheme"], json!("light"));
    }

    #[test]
    fn parser_rejects_expressions() {
        assert!(parse_settings_text("{ hostName = builtins.getEnv \"X\"; }").is_err());
        assert!(parse_settings_text("{ hostName = \"x\" ").is_err());
        assert!(parse_settings_text("{ hostName = \"x\"; hostName = \"y\"; }").is_err());
        assert!(parse_settings_text("[ 1 2 ]").is_err());
        assert!(parse_settings_text("{ a = 1; b.c = 2; b = 3; }").is_err());
    }

    #[test]
    fn deep_merge_and_path_helpers() {
        let mut base = json!({"a": {"x": 1, "y": 2}});
        deep_merge(&mut base, &json!({"a": {"y": 9, "z": 3}}));
        assert_eq!(base, json!({"a": {"x": 1, "y": 9, "z": 3}}));
        let mut root = json!({});
        set_path(&mut root, "desktop.gaps", json!(6));
        assert_eq!(get_path(&root, "desktop.gaps"), Some(&json!(6)));
        assert_eq!(get_path(&root, "desktop.missing.deep"), None);
    }

    #[test]
    fn wheel_membership_parsing() {
        let passwd = "root:x:0:0::/root:/bin/sh\n\
                      umbra:x:1000:100:Umbra:/home/umbra:/bin/zsh\n\
                      boss:x:1001:10:Boss:/home/boss:/bin/sh\n\
                      guest:x:1002:100:Guest:/home/guest:/bin/sh\n";
        let group = "wheel:x:10:umbra\nusers:x:100:\nroot:x:0:\n";
        let uids = wheel_authorized_uids(passwd, group).unwrap();
        assert!(uids.contains(&1000), "supplementary member: {uids:?}");
        assert!(uids.contains(&1001), "primary-group member: {uids:?}");
        assert!(!uids.contains(&1002));
    }

    #[test]
    fn schema_defaults_cover_every_field() {
        for field in schema() {
            assert!(
                get_path(&defaults_nested(), &field.id).is_some(),
                "missing default for {}",
                field.id
            );
        }
    }
}
