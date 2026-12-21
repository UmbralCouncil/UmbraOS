use crate::config::*;
use crate::process::*;
use crate::server::cgi_response;
use crate::validate::json_escape;
use std::fs;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Stdio};

pub(crate) fn split_nmcli_line(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut escaped = false;
    for character in line.chars() {
        if escaped {
            fields.last_mut().unwrap().push(character);
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == ':' {
            fields.push(String::new());
        } else {
            fields.last_mut().unwrap().push(character);
        }
    }
    if escaped {
        fields.last_mut().unwrap().push('\\');
    }
    fields
}

pub(crate) fn wifi_response() -> BackendResult<String> {
    let rows = output(
        "nmcli",
        &["-t", "--escape", "yes", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "device", "wifi", "list", "--rescan", "yes"],
    )?;
    let mut networks = Vec::new();
    for line in rows.lines() {
        let fields = split_nmcli_line(line);
        if fields.len() != 4 || fields[1].is_empty() {
            continue;
        }
        networks.push(format!(
            "{{\"connected\":{},\"ssid\":{},\"signal\":{},\"security\":{}}}",
            if fields[0] == "*" { "true" } else { "false" },
            json_escape(&fields[1]),
            fields[2].parse::<u8>().unwrap_or_default(),
            json_escape(&fields[3]),
        ));
    }
    let body = format!(
        "{{\"networks\":[{}],\"online\":{}}}",
        networks.join(","),
        verify_https().is_ok(),
    );
    Ok(cgi_response(None, "application/json", &body))
}

pub(crate) fn connect_wifi(body: &str) -> BackendResult<String> {
    let ssid = jq(body, ".ssid // empty")?;
    let password = jq(body, ".password // empty")?;
    if ssid.is_empty() || ssid.as_bytes().len() > 32 {
        return Err(BackendError::client("invalid Wi-Fi network name"));
    }
    if !password.is_empty() && !(8..=63).contains(&password.len()) {
        return Err(BackendError::client(
            "Wi-Fi password must contain between 8 and 63 characters",
        ));
    }
    let mut command = Command::new("nmcli");
    command.args(["--wait", "30", "device", "wifi", "connect"])
        .arg(&ssid);
    if !password.is_empty() {
        command.args(["password", password.as_str()]);
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = command.spawn().map_err(|error| {
        BackendError::internal(format!("could not start nmcli: {error}"))
    })?;
    let result = child.wait_with_output().map_err(|error| {
        BackendError::internal(format!("could not read nmcli output: {error}"))
    })?;
    if !result.status.success() {
        return Err(BackendError::client(format!(
            "nmcli failed: {}", String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    let online = verify_https().is_ok();
    Ok(cgi_response(None, "application/json", &format!(
        "{{\"ok\":true,\"ssid\":{},\"online\":{online}}}",
        json_escape(&ssid),
    )))
}

pub(crate) fn time_response() -> BackendResult<String> {
    let timezone = output("timedatectl", &["show", "--property=Timezone", "--value"])?;
    let zones = output("timedatectl", &["list-timezones"])?;
    let zones = zones.lines().map(json_escape).collect::<Vec<_>>().join(",");
    let body = format!(
        "{{\"timezone\":{},\"timezones\":[{}]}}",
        json_escape(&timezone),
        zones,
    );
    Ok(cgi_response(None, "application/json", &body))
}

pub(crate) fn set_keyboard(body: &str) -> BackendResult<String> {
    let layout = jq(body, ".layout // empty")?;
    if !KEYBOARD_LAYOUTS.contains(&layout.as_str()) {
        return Err(BackendError::client("unsupported keyboard layout"));
    }
    let runtime = Path::new("/run/user/1000");
    let socket = fs::read_dir(runtime)
        .map_err(|error| BackendError::internal(format!("could not inspect Niri runtime: {error}")))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name().and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("niri.") && name.ends_with(".sock"))
                && fs::metadata(path).is_ok_and(|metadata| metadata.file_type().is_socket())
        })
        .ok_or_else(|| BackendError::internal("Niri IPC socket was not found"))?;

    let staged = "/run/umbra-installer/niri-live.kdl";
    let destination = "/home/nixos/.config/niri/live.kdl";
    const OVERRIDE_MARKER: &str = "// Managed by the UmbraOS installer: keyboard override";
    let current = fs::read_to_string(destination)
        .map_err(|error| BackendError::internal(format!("could not read Niri live config: {error}")))?;
    let original = current.split_once(OVERRIDE_MARKER)
        .map_or(current.as_str(), |(before, _)| before)
        .trim_end();
    let fragment = format!(
        "{original}\n\n{OVERRIDE_MARKER}\ninput {{\n    keyboard {{\n        xkb {{ layout \"{layout}\"; }}\n    }}\n}}\n"
    );
    fs::write(staged, fragment)
        .map_err(|error| BackendError::internal(format!("could not stage keyboard layout: {error}")))?;
    fs::set_permissions(staged, fs::Permissions::from_mode(0o644))
        .map_err(|error| BackendError::internal(format!("could not secure keyboard layout: {error}")))?;
    let copied = Command::new("runuser")
        .args(["-u", "nixos", "--", "cp", "--remove-destination", staged, destination])
        .status()
        .map_err(|error| BackendError::internal(format!("could not install keyboard layout: {error}")))?;
    if !copied.success() {
        return Err(BackendError::internal("could not install the Niri keyboard override"));
    }
    let status = Command::new("runuser")
        .args(["-u", "nixos", "--"])
        .env("NIRI_SOCKET", &socket)
        .arg(NIRI_BIN)
        .args([
            "msg", "action", "load-config-file", "--path",
            "/home/nixos/.config/niri/config.kdl",
        ])
        .status()
        .map_err(|error| BackendError::internal(format!("could not switch keyboard layout: {error}")))?;
    if !status.success() {
        return Err(BackendError::internal("Niri rejected the keyboard layout change"));
    }
    Ok(cgi_response(None, "application/json", "{\"ok\":true}"))
}

pub(crate) fn verify_https() -> BackendResult<()> {
    output(
        "curl",
        &["--fail", "--silent", "--show-error", "--head", "--max-time", "15", "https://cache.nixos.org/"],
    )
    .map(|_| ())
    .map_err(|error| BackendError::client(format!("HTTPS verification failed: {}", error.message)))
}

pub(crate) fn set_proxy(body: &str) -> BackendResult<String> {
    let value = jq(body, ".url // empty")?;
    if !value.is_empty()
        && (!(value.starts_with("http://") || value.starts_with("https://"))
            || value.len() > 2048
            || value.chars().any(|character| character.is_control() || character.is_whitespace()))
    {
        return Err(BackendError::client(
            "proxy must be an http:// or https:// URL without whitespace",
        ));
    }

    let previous = umbra_backend_core::proxy_state()
        .get()
        .map_err(BackendError::internal)?;
    umbra_backend_core::proxy_state()
        .set((!value.is_empty()).then_some(value))
        .map_err(BackendError::internal)?;

    if let Err(error) = verify_https() {
        let _ = umbra_backend_core::proxy_state().set(previous);
        return Err(error);
    }

    Ok(cgi_response(None, "application/json", "{\"ok\":true}"))
}

pub(crate) fn require_internet() -> BackendResult<()> {
    verify_https()
}
