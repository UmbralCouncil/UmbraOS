//! Appending to a backend log file. Failures are intentionally silent:
//! logging must never take down a privileged backend mid-operation.
//! Timestamp/format choices stay with each backend's `log` wrapper.

use std::fs::OpenOptions;
use std::io::Write;

/// Append one line (plus newline) to the log file at `path`, creating it
/// if needed. All errors are ignored, as in the original backends.
pub fn append_log_line(path: &str, line: &str) {
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_lines_creating_the_file() {
        let path = std::env::temp_dir().join(format!(
            "umbra-backend-core-log-test-{}.log",
            std::process::id()
        ));
        let path_str = path.to_str().unwrap();
        let _ = std::fs::remove_file(&path);
        append_log_line(path_str, "first");
        append_log_line(path_str, "second");
        let contents = std::fs::read_to_string(&path).unwrap();
        assert_eq!(contents, "first\nsecond\n");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn unwritable_path_is_silently_ignored() {
        append_log_line("/nonexistent-directory-xyz/log", "x");
    }
}
