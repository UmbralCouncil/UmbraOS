//! Process-local HTTP proxy configuration shared by both backends.
//!
//! The value is deliberately never persisted: each backend starts with
//! no proxy, the GUI may set one (verified against a fixed endpoint),
//! and a failed verification restores the previous value via
//! [`ProxyState::set`] returning it.

use std::process::Command;
use std::sync::{OnceLock, RwLock};

/// Error returned when the proxy lock is poisoned.
pub const UNAVAILABLE: &str = "proxy state is unavailable";

/// Mutable holder for the currently configured proxy URL, if any.
pub struct ProxyState {
    value: RwLock<Option<String>>,
}

impl ProxyState {
    fn new() -> Self {
        Self {
            value: RwLock::new(None),
        }
    }

    /// Current proxy URL, if one is configured.
    pub fn get(&self) -> Result<Option<String>, String> {
        self.value
            .read()
            .map(|value| value.clone())
            .map_err(|_| UNAVAILABLE.to_string())
    }

    /// Replace the proxy URL, returning the previous value so callers
    /// can roll back if their connectivity check fails.
    pub fn set(&self, value: Option<String>) -> Result<Option<String>, String> {
        self.value
            .write()
            .map(|mut slot| std::mem::replace(&mut *slot, value))
            .map_err(|_| UNAVAILABLE.to_string())
    }

    /// Apply the current proxy (if any) to a command's environment.
    /// A poisoned lock is treated as "no proxy", matching the backends'
    /// original `apply_proxy` behaviour.
    pub fn apply_to(&self, command: &mut Command) {
        if let Ok(Some(proxy)) = self.value.read().map(|value| value.clone()) {
            command.envs([
                ("http_proxy", proxy.as_str()),
                ("https_proxy", proxy.as_str()),
                ("HTTP_PROXY", proxy.as_str()),
                ("HTTPS_PROXY", proxy.as_str()),
            ]);
        }
    }
}

static PROXY: OnceLock<ProxyState> = OnceLock::new();

/// The backend-process-wide proxy state.
pub fn proxy_state() -> &'static ProxyState {
    PROXY.get_or_init(ProxyState::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn set_returns_previous_and_get_round_trips() {
        let state = ProxyState::new();
        assert_eq!(state.get().unwrap(), None);
        assert_eq!(
            state.set(Some("http://proxy:3128".into())).unwrap(),
            None
        );
        assert_eq!(
            state.get().unwrap(),
            Some("http://proxy:3128".to_string())
        );
        assert_eq!(
            state.set(None).unwrap(),
            Some("http://proxy:3128".to_string())
        );
        assert_eq!(state.get().unwrap(), None);
    }

    #[test]
    fn apply_to_sets_all_proxy_variables() {
        let state = ProxyState::new();
        state.set(Some("https://proxy:8443".into())).unwrap();
        let mut command = Command::new("true");
        state.apply_to(&mut command);
        let envs: Vec<(&str, &OsStr)> = command
            .get_envs()
            .map(|(key, value)| (key.to_str().unwrap(), value.unwrap()))
            .collect();
        assert_eq!(envs.len(), 4);
        assert!(envs.iter().all(|(_, value)| *value == "https://proxy:8443"));
    }

    #[test]
    fn apply_to_without_proxy_sets_nothing() {
        let state = ProxyState::new();
        let mut command = Command::new("true");
        state.apply_to(&mut command);
        assert_eq!(command.get_envs().count(), 0);
    }
}
