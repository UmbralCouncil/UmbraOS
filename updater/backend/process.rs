use crate::config::{GIT, LOG_PATH, REPOSITORY};
use std::process::Output;
use std::thread;

pub(crate) fn log(message: &str) {
    umbra_backend_core::log::append_log_line(LOG_PATH, message);
}

pub(crate) fn command(program: &str, args: &[&str], cwd: Option<&str>) -> Result<Output, String> {
    log(&format!("executing {program} {}", args.join(" ")));
    umbra_backend_core::run_output(program, args, cwd)
}

pub(crate) fn checked(program: &str, args: &[&str], cwd: Option<&str>) -> Result<String, String> {
    let result = command(program, args, cwd)?;
    let stdout = String::from_utf8_lossy(&result.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&result.stderr).trim().to_owned();
    if !result.status.success() {
        return Err(format!(
            "{program} failed ({}): {}",
            result.status,
            if stderr.is_empty() { stdout } else { stderr }
        ));
    }
    Ok(stdout)
}

pub(crate) fn git(args: &[&str]) -> Result<String, String> {
    #[cfg(test)]
    let program = if GIT.starts_with('@') { "git" } else { GIT };
    #[cfg(not(test))]
    let program = GIT;
    checked(program, args, Some(REPOSITORY))
}

pub(crate) fn git_retry(args: &[&str], cwd: Option<&str>) -> Result<String, String> {
    let mut last_error = String::new();
    for attempt in 1..=3 {
        match checked(GIT, args, cwd) {
            Ok(output) => return Ok(output),
            Err(error) => {
                last_error = error;
                if attempt < 3 {
                    thread::sleep(std::time::Duration::from_millis(500 * attempt));
                }
            }
        }
    }
    Err(format!("{last_error} (after 3 attempts)"))
}

#[cfg(test)]
pub(crate) fn test_boundary(name: &str) {
    if std::env::var("UMBRA_TEST_PAUSE").ok().as_deref() == Some(name) {
        let marker = std::env::var("UMBRA_TEST_MARKER").unwrap();
        std::fs::write(marker, name).unwrap();
        loop {
            thread::sleep(std::time::Duration::from_secs(1));
        }
    }
}

#[cfg(not(test))]
pub(crate) fn test_boundary(_name: &str) {}
