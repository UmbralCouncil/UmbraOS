use crate::config::{LOG_PATH, RUNTIME_PATH};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use umbra_backend_core::proxy_state;

#[derive(Debug)]
pub(crate) struct BackendError {
    pub(crate) client: bool,
    pub(crate) message: String,
}

pub(crate) type BackendResult<T> = Result<T, BackendError>;

impl BackendError {
    pub(crate) fn client(message: impl Into<String>) -> Self {
        Self {
            client: true,
            message: message.into(),
        }
    }

    pub(crate) fn internal(message: impl Into<String>) -> Self {
        Self {
            client: false,
            message: message.into(),
        }
    }
}

pub(crate) fn log(message: &str) {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or_default();
    umbra_backend_core::log::append_log_line(LOG_PATH, &format!("[{timestamp}] {message}"));
}

pub(crate) fn output(program: &str, args: &[&str]) -> BackendResult<String> {
    let result = umbra_backend_core::run_output(program, args, None)
        .map_err(BackendError::internal)?;
    let stdout = String::from_utf8_lossy(&result.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&result.stderr).trim().to_owned();
    if !stderr.is_empty() {
        log(&format!("{program}: {stderr}"));
    }
    if !result.status.success() {
        return Err(BackendError::internal(format!(
            "{program} exited with {}{}",
            result.status,
            if stderr.is_empty() {
                String::new()
            } else {
                format!(": {stderr}")
            }
        )));
    }
    Ok(stdout)
}

pub(crate) fn status_description(status: std::process::ExitStatus) -> String {
    if let Some(code) = status.code() {
        format!("exit code {code}")
    } else if let Some(signal) = status.signal() {
        format!("signal {signal}")
    } else {
        status.to_string()
    }
}

pub(crate) fn output_tail(text: &str, limit: usize) -> String {
    let characters: Vec<char> = text.chars().collect();
    characters[characters.len().saturating_sub(limit)..]
        .iter()
        .collect()
}

pub(crate) fn stream_pipe<R>(reader: R, label: &'static str) -> thread::JoinHandle<Vec<u8>>
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut captured = Vec::new();
        loop {
            let mut chunk = Vec::new();
            match reader.read_until(b'\n', &mut chunk) {
                Ok(0) => break,
                Ok(_) => {
                    captured.extend_from_slice(&chunk);
                    let line = String::from_utf8_lossy(&chunk)
                        .trim_end_matches(['\r', '\n'])
                        .to_owned();
                    if !line.is_empty() {
                        log(&format!("[nix {label}] {line}"));
                    }
                }
                Err(error) => {
                    log(&format!("[nix {label}] stream read failed: {error}"));
                    break;
                }
            }
        }
        captured
    })
}

pub(crate) fn streamed_output(program: &str, args: &[&str]) -> BackendResult<String> {
    log(&format!("executing: {program} {}", args.join(" ")));
    let started = SystemTime::now();
    let mut command = Command::new(program);
    command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if Path::new("/mnt/.umbra-installer-tmp").is_dir() {
        command.env("TMPDIR", "/mnt/.umbra-installer-tmp");
    }
    proxy_state().apply_to(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| {
            BackendError::internal(format!(
                "could not start {program}: {error}; PATH={RUNTIME_PATH}"
            ))
        })?;
    log(&format!("spawned {program} as PID {}", child.id()));
    let stdout_thread = stream_pipe(
        child
            .stdout
            .take()
            .ok_or_else(|| BackendError::internal("nix stdout pipe was unavailable"))?,
        "stdout",
    );
    let stderr_thread = stream_pipe(
        child
            .stderr
            .take()
            .ok_or_else(|| BackendError::internal("nix stderr pipe was unavailable"))?,
        "stderr",
    );
    let status = child
        .wait()
        .map_err(|error| BackendError::internal(format!("could not wait for {program}: {error}")))?;
    let stdout = stdout_thread
        .join()
        .map_err(|_| BackendError::internal("nix stdout logger panicked"))?;
    let stderr = stderr_thread
        .join()
        .map_err(|_| BackendError::internal("nix stderr logger panicked"))?;
    let elapsed = started
        .elapsed()
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    let status_text = status_description(status);
    log(&format!("{program} finished with {status_text} after {elapsed}s"));
    let stdout = String::from_utf8_lossy(&stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&stderr).trim().to_owned();
    if !status.success() {
        let details = if stderr.is_empty() {
            output_tail(&stdout, 12_000)
        } else {
            output_tail(&stderr, 12_000)
        };
        return Err(BackendError::internal(format!(
            "target system build failed with {status_text} after {elapsed}s\n\n{details}\n\nFull log: {LOG_PATH}"
        )));
    }
    Ok(stdout)
}

pub(crate) fn run(program: &str, args: &[&str]) -> BackendResult<()> {
    log(&format!("running {program} {}", args.join(" ")));
    output(program, args).map(|_| ())
}

pub(crate) fn jq(input: &str, filter: &str) -> BackendResult<String> {
    let mut child = Command::new("jq")
        .args(["-er", filter])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| BackendError::internal(format!("could not run jq: {error}")))?;
    child
        .stdin
        .take()
        .ok_or_else(|| BackendError::internal("jq stdin was unavailable"))?
        .write_all(input.as_bytes())
        .map_err(|error| BackendError::internal(format!("could not write to jq: {error}")))?;
    let result = child
        .wait_with_output()
        .map_err(|error| BackendError::internal(format!("could not read jq output: {error}")))?;
    if !result.status.success() {
        return Err(BackendError::client(format!(
            "invalid installer request: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}
