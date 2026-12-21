//! Running subprocesses to completion with the shared proxy applied.

use crate::proxy::proxy_state;
use std::process::{Command, Output, Stdio};

/// Run `program` with `args`, capturing stdout/stderr, applying the
/// process-wide proxy environment, and optionally setting the working
/// directory. Error strings match what both backends historically
/// produced ("could not run {program}: {error}"); callers wrap them in
/// their own error types.
pub fn run_output(program: &str, args: &[&str], cwd: Option<&str>) -> Result<Output, String> {
    let mut command = Command::new(program);
    command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    proxy_state().apply_to(&mut command);
    if let Some(directory) = cwd {
        command.current_dir(directory);
    }
    command
        .output()
        .map_err(|error| format!("could not run {program}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_a_command_and_captures_output() {
        let output = run_output("printf", &["hello"], None).unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8_lossy(&output.stdout), "hello");
    }

    #[test]
    fn missing_program_is_an_error_naming_the_program() {
        let error = run_output("umbra-no-such-program-xyz", &[], None).unwrap_err();
        assert!(error.starts_with("could not run umbra-no-such-program-xyz:"));
    }
}
