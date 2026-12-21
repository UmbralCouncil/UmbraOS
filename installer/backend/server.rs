use crate::config::*;
use crate::disks::disks_response;
use crate::install::install_system;
use crate::net::*;
use crate::process::*;
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

pub(crate) fn cgi_response(status: Option<&str>, content_type: &str, body: &str) -> String {
    let mut response = String::new();
    if let Some(status) = status {
        response.push_str("Status: ");
        response.push_str(status);
        response.push_str("\r\n");
    }
    response.push_str("Content-Type: ");
    response.push_str(content_type);
    response.push_str("\r\nCache-Control: no-store\r\n\r\n");
    response.push_str(body);
    if !body.ends_with('\n') {
        response.push('\n');
    }
    response
}

pub(crate) fn handle_request(raw: &str, expected_token: &str, install_lock: &Mutex<()>) -> String {
    let result = (|| -> BackendResult<String> {
        let token = jq(raw, ".token // empty")?;
        if token != expected_token {
            return Err(BackendError::client("invalid installer token"));
        }
        let action = jq(raw, ".action // empty")?;
        let method = jq(raw, ".method // \"GET\"")?;
        let body = jq(raw, ".body // {} | @json")?;
        match action.as_str() {
            "disks" => disks_response(),
            "wifi" => wifi_response(),
            "wifi-connect" => {
                if method != "POST" {
                    return Err(BackendError::client("POST required"));
                }
                connect_wifi(&body)
            }
            "proxy-set" => {
                if method != "POST" {
                    return Err(BackendError::client("POST required"));
                }
                set_proxy(&body)
            }
            "time" => time_response(),
            "keyboard-set" => {
                if method != "POST" {
                    return Err(BackendError::client("POST required"));
                }
                set_keyboard(&body)
            }
            "install" => {
                if method != "POST" {
                    return Err(BackendError::client("POST required"));
                }
                let _guard = install_lock.try_lock().map_err(|_| {
                    BackendError::client("an installation is already in progress")
                })?;
                install_system(&body)
            }
            _ => Err(BackendError::client("unknown action")),
        }
    })();

    match result {
        Ok(response) => response,
        Err(error) => {
            log(&format!("request failed: {}", error.message));
            let status = if error.client {
                "400 Bad Request"
            } else {
                "500 Internal Server Error"
            };
            cgi_response(Some(status), "text/plain", &error.message)
        }
    }
}

pub(crate) fn handle_connection(
    mut stream: UnixStream,
    token: Arc<String>,
    install_lock: Arc<Mutex<()>>,
) {
    let mut request = String::new();
    if let Err(error) = Read::by_ref(&mut stream)
        .take(1_048_577)
        .read_to_string(&mut request)
    {
        log(&format!("could not read RPC request: {error}"));
        return;
    }
    if request.len() > 1_048_576 {
        let response = cgi_response(
            Some("413 Payload Too Large"),
            "text/plain",
            "installer request exceeded 1 MiB",
        );
        let _ = stream.write_all(response.as_bytes());
        return;
    }
    let response = handle_request(&request, &token, &install_lock);
    let _ = stream.write_all(response.as_bytes());
}

pub(crate) fn serve(socket: &str, token: String) -> BackendResult<()> {
    if socket != BACKEND_SOCKET {
        return Err(BackendError::client(format!(
            "backend socket must be {BACKEND_SOCKET}"
        )));
    }
    if token.len() != 48
        || !token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(BackendError::client(
            "backend token must be 48 lowercase hexadecimal characters",
        ));
    }

    let socket_path = Path::new(socket);
    let parent = socket_path
        .parent()
        .ok_or_else(|| BackendError::internal("socket has no parent directory"))?;
    fs::create_dir_all(parent)
        .map_err(|error| BackendError::internal(format!("could not create socket dir: {error}")))?;
    fs::set_permissions(parent, fs::Permissions::from_mode(0o750))
        .map_err(|error| BackendError::internal(format!("could not secure socket dir: {error}")))?;
    let parent_text = parent
        .to_str()
        .ok_or_else(|| BackendError::internal("socket directory is not valid UTF-8"))?;
    run("chown", &["root:users", parent_text])?;
    let _ = fs::remove_file(LOG_PATH);
    fs::write(LOG_PATH, "")
        .map_err(|error| BackendError::internal(format!("could not create installer log: {error}")))?;
    fs::set_permissions(LOG_PATH, fs::Permissions::from_mode(0o640))
        .map_err(|error| BackendError::internal(format!("could not secure installer log: {error}")))?;
    run("chown", &["root:users", LOG_PATH])?;
    if socket_path.exists() {
        fs::remove_file(socket_path)
            .map_err(|error| BackendError::internal(format!("could not replace socket: {error}")))?;
    }
    let listener = UnixListener::bind(socket_path)
        .map_err(|error| BackendError::internal(format!("could not bind socket: {error}")))?;
    fs::set_permissions(socket_path, fs::Permissions::from_mode(0o600))
        .map_err(|error| BackendError::internal(format!("could not secure socket: {error}")))?;
    run("chown", &["nixos:users", socket])?;
    fs::write(BACKEND_PID, std::process::id().to_string())
        .map_err(|error| BackendError::internal(format!("could not write backend PID: {error}")))?;
    fs::set_permissions(BACKEND_PID, fs::Permissions::from_mode(0o644))
        .map_err(|error| BackendError::internal(format!("could not secure backend PID: {error}")))?;
    log(&format!("Rust backend listening on {socket}"));

    let token = Arc::new(token);
    let install_lock = Arc::new(Mutex::new(()));

    for connection in listener.incoming() {
        match connection {
            Ok(stream) => {
                let token = Arc::clone(&token);
                let install_lock = Arc::clone(&install_lock);
                thread::spawn(move || handle_connection(stream, token, install_lock));
            }
            Err(error) => log(&format!("socket accept failed: {error}")),
        }
    }
    Ok(())
}

pub(crate) fn stop() -> BackendResult<()> {
    let pid_text = fs::read_to_string(BACKEND_PID)
        .map_err(|error| BackendError::internal(format!("could not read backend PID: {error}")))?;
    let pid = pid_text
        .trim()
        .parse::<u32>()
        .map_err(|_| BackendError::internal("backend PID file is invalid"))?;
    let running_exe = fs::canonicalize(format!("/proc/{pid}/exe"))
        .map_err(|error| BackendError::internal(format!("could not inspect backend process: {error}")))?;
    let this_exe = fs::canonicalize(
        env::current_exe()
            .map_err(|error| BackendError::internal(format!("could not identify backend: {error}")))?,
    )
    .map_err(|error| BackendError::internal(format!("could not resolve backend path: {error}")))?;
    if running_exe != this_exe {
        return Err(BackendError::client(
            "refusing to stop a process that is not the Umbra installer backend",
        ));
    }
    let status = Command::new("kill")
        .arg(pid.to_string())
        .status()
        .map_err(|error| BackendError::internal(format!("could not stop backend: {error}")))?;
    if !status.success() {
        return Err(BackendError::internal("backend stop command failed"));
    }
    for _ in 0..50 {
        if !Path::new(&format!("/proc/{pid}")).exists() {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = fs::remove_file(BACKEND_SOCKET);
    let _ = fs::remove_file(BACKEND_PID);
    Ok(())
}

pub fn entry() {
    env::set_var("PATH", RUNTIME_PATH);
    let arguments: Vec<String> = env::args().collect();
    let result = match arguments.as_slice() {
        [_, mode, socket] if mode == "serve" => (|| -> BackendResult<()> {
            let mut token = String::new();
            std::io::stdin().read_line(&mut token)
                .map_err(|error| BackendError::internal(format!("could not read backend token: {error}")))?;
            serve(socket, token.trim().to_owned())
        })(),
        [_, mode] if mode == "stop" => stop(),
        _ => Err(BackendError::client(
            "usage: umbra-installer-backend serve SOCKET | stop",
        )),
    };
    if let Err(error) = result {
        log(&error.message);
        eprintln!("{}", error.message);
        std::process::exit(1);
    }
}
