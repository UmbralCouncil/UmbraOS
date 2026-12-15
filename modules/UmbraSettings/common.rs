use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

pub const DEFAULT_SOCKET: &str = "/run/umbra-settings/backend.sock";

pub fn socket_path() -> String {
    std::env::var("UMBRA_SETTINGS_SOCKET")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_SOCKET.to_string())
}

pub fn rpc(request: Value) -> Result<Value, String> {
    let socket = socket_path();
    let mut stream = UnixStream::connect(&socket)
        .map_err(|e| format!("settings service unavailable at {socket}: {e}"))?;
    stream
        .write_all(request.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    stream
        .shutdown(std::net::Shutdown::Write)
        .map_err(|e| e.to_string())?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|e| e.to_string())?;
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or(&response);
    serde_json::from_str(body).map_err(|_| format!("invalid reply from settings service: {body}"))
}

pub fn call(action: &str, extra: Value) -> Result<Value, String> {
    let mut request = json!({"action": action});
    if let (Some(target), Some(fields)) = (request.as_object_mut(), extra.as_object()) {
        target.extend(fields.clone());
    }
    let reply = rpc(request)?;
    if reply.get("ok") == Some(&Value::Bool(true)) {
        Ok(reply)
    } else {
        Err(reply
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("settings request failed")
            .to_string())
    }
}
