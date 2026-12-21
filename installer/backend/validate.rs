use std::path::Path;

pub(crate) fn validate_username(value: &str) -> bool {
    let mut characters = value.chars();
    match characters.next() {
        Some(first) if first.is_ascii_lowercase() || first == '_' => {}
        _ => return false,
    }
    value.len() <= 31
        && characters.all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || character == '_'
                || character == '-'
        })
}

pub(crate) fn validate_hostname(value: &str) -> bool {
    value.len() <= 63
        && value
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphanumeric())
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '.' || character == '-'
        })
}

pub(crate) fn validate_timezone(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('/')
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || matches!(character, '_' | '+' | '-' | '/')
        })
        && Path::new("/etc/zoneinfo").join(value).exists()
}

pub(crate) fn json_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 2);
    escaped.push('"');
    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            character if character.is_control() => {
                escaped.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => escaped.push(character),
        }
    }
    escaped.push('"');
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_rules() {
        assert!(validate_username("umbra"));
        assert!(validate_username("_build-1"));
        assert!(!validate_username("1umbra"));
        assert!(!validate_username("Umbra"));
        assert!(!validate_username(""));
        assert!(!validate_username(&"a".repeat(32)));
    }

    #[test]
    fn hostname_rules() {
        assert!(validate_hostname("umbra-os"));
        assert!(validate_hostname("a.b"));
        assert!(!validate_hostname("-umbra"));
        assert!(!validate_hostname("umbra_os"));
        assert!(!validate_hostname(""));
    }

    #[test]
    fn timezone_rules() {
        // Structural rules only: whether a well-formed zone exists under
        // /etc/zoneinfo depends on the host (absent in the Nix sandbox),
        // so no positive filesystem case is asserted here.
        assert!(!validate_timezone("/etc/passwd"));
        assert!(!validate_timezone(""));
        assert!(!validate_timezone("../etc/passwd"));
        assert!(!validate_timezone("No/Such_Zone"));
        assert!(!validate_timezone("Europe London"));
    }

    #[test]
    fn json_escape_quotes_and_controls() {
        assert_eq!(json_escape("a\"b\nc"), "\"a\\\"b\\nc\"");
        assert_eq!(json_escape("plain"), "\"plain\"");
    }
}
