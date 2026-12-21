use crate::checkout::recover_checkout_transaction;
use crate::config::*;
use crate::process::{checked, log};
use crate::status::{set_status, UpdateStatus};
use crate::update::{fetch_status, install_update, set_proxy};
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex};
use std::thread;

pub(crate) fn response(value: Value) -> Vec<u8> {
    let body = value.to_string();
    format!(
        "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    )
    .into_bytes()
}

pub(crate) fn handle(mut stream: UnixStream, shared: Arc<Mutex<UpdateStatus>>, update_lock: Arc<Mutex<()>>) {
    let mut raw = String::new();
    if Read::by_ref(&mut stream)
        .take(65_537)
        .read_to_string(&mut raw)
        .is_err()
        || raw.len() > 65_536
    {
        return;
    }
    let request: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(_) => {
            let _ = stream.write_all(&response(json!({"ok":false,"error":"invalid request"})));
            return;
        }
    };
    let action = request.get("action").and_then(Value::as_str).unwrap_or("");
    let result: Result<Value, String> = match action {
        "GET_UPDATE_STATUS" => Ok(serde_json::to_value(shared.lock().unwrap().clone()).unwrap()),
        "CHECK_UPDATE" => fetch_status(&shared)
            .map(|_| serde_json::to_value(shared.lock().unwrap().clone()).unwrap()),
        "SET_UPDATE_PROXY" => match update_lock.try_lock() {
            Ok(_guard) => set_proxy(&request, &shared)
                .map(|_| serde_json::to_value(shared.lock().unwrap().clone()).unwrap()),
            Err(_) => Err("cannot change proxy while an update is in progress".into()),
        },
        "INSTALL_UPDATE" => match update_lock.try_lock() {
            Ok(_guard) => install_update(Arc::clone(&shared))
                .map(|_| serde_json::to_value(shared.lock().unwrap().clone()).unwrap()),
            Err(_) => Err("an update is already in progress".into()),
        },
        _ => Err("unknown update action".into()),
    };
    if let Err(error) = &result {
        log(error);
        set_status(&shared, |s| {
            if action != "SET_UPDATE_PROXY" {
                s.state = "failed".into();
                if s.build_activation_state == "running" {
                    s.build_activation_state = "failed".into();
                }
            }
            s.error = Some(error.clone());
        });
    }
    let payload = match result {
        Ok(status) => json!({"ok":true,"status":status}),
        Err(error) => json!({"ok":false,"error":error,"status":shared.lock().unwrap().clone()}),
    };
    let _ = stream.write_all(&response(payload));
}

pub fn run() {
    if let Err(error) = recover_checkout_transaction() {
        log(&format!("startup recovery failed: {error}"));
        eprintln!("startup recovery failed: {error}");
        std::process::exit(1);
    }
    let _ = fs::remove_file(SOCKET);
    let listener = UnixListener::bind(SOCKET).expect("could not bind update socket");
    fs::set_permissions(SOCKET, fs::Permissions::from_mode(0o660))
        .expect("could not secure update socket");
    checked("chown", &["root:wheel", SOCKET], None).expect("could not set update socket ownership");
    let mut initial: UpdateStatus = fs::read(STATUS_PATH)
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    // Proxy configuration is deliberately process-local and never restored.
    initial.proxy_configured = false;
    let shared = Arc::new(Mutex::new(initial));
    let update_lock = Arc::new(Mutex::new(()));
    for stream in listener.incoming().flatten() {
        let state = Arc::clone(&shared);
        let lock = Arc::clone(&update_lock);
        thread::spawn(move || handle(stream, state, lock));
    }
}
