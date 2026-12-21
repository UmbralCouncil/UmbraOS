use crate::config::STATUS_PATH;
use serde::{Deserialize, Serialize};
use std::fs;
use std::sync::{Arc, Mutex};

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct UpdateStatus {
    pub(crate) state: String,
    pub(crate) build_activation_state: String,
    pub(crate) installed_revision: Option<String>,
    pub(crate) available_revision: Option<String>,
    pub(crate) previous_revision: Option<String>,
    #[serde(default)]
    pub(crate) proxy_configured: bool,
    pub(crate) error: Option<String>,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            state: "idle".into(),
            build_activation_state: "not_started".into(),
            installed_revision: None,
            available_revision: None,
            previous_revision: None,
            proxy_configured: false,
            error: None,
        }
    }
}

pub(crate) fn persist(status: &UpdateStatus) {
    if let Ok(data) = serde_json::to_vec_pretty(status) {
        let temporary = format!("{STATUS_PATH}.tmp");
        if fs::write(&temporary, data).is_ok() {
            let _ = fs::rename(temporary, STATUS_PATH);
        }
    }
}

pub(crate) fn set_status(shared: &Arc<Mutex<UpdateStatus>>, change: impl FnOnce(&mut UpdateStatus)) {
    if let Ok(mut status) = shared.lock() {
        change(&mut status);
        persist(&status);
    }
}
