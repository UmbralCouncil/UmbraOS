use crate::checkout::*;
use crate::config::*;
use crate::process::*;
use crate::status::{set_status, UpdateStatus};
use serde_json::Value;
use std::sync::{Arc, Mutex};

pub(crate) fn set_proxy(request: &Value, shared: &Arc<Mutex<UpdateStatus>>) -> Result<(), String> {
    let value = request
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| "proxy URL must be a string".to_string())?;
    if !value.is_empty()
        && (!(value.starts_with("http://") || value.starts_with("https://"))
            || value.len() > 2048
            || value
                .chars()
                .any(|character| character.is_control() || character.is_whitespace()))
    {
        return Err("proxy must be an http:// or https:// URL without whitespace".into());
    }
    let previous = umbra_backend_core::proxy_state().get()?;
    umbra_backend_core::proxy_state()
        .set((!value.is_empty()).then(|| value.to_owned()))?;

    // Test only the compile-time UmbraOS endpoint. The client cannot use this
    // operation to make the root service connect to an arbitrary destination.
    if let Err(error) = git_retry(
        &["ls-remote", "--exit-code", REMOTE_URL, "refs/heads/main"],
        None,
    ) {
        umbra_backend_core::proxy_state().set(previous)?;
        return Err(format!("proxy connectivity verification failed: {error}"));
    }
    set_status(shared, |s| {
        s.proxy_configured = !value.is_empty();
        s.error = None;
    });
    Ok(())
}

pub(crate) fn fetch_status(shared: &Arc<Mutex<UpdateStatus>>) -> Result<(), String> {
    recover_checkout_transaction()?;
    validate_checkout()?;
    set_status(shared, |s| {
        s.state = "checking".into();
        s.error = None;
    });
    git_retry(&["fetch", "--prune", "origin", BRANCH], Some(REPOSITORY))?;
    let installed = revision("HEAD")?;
    let available = revision("origin/main")?;
    set_status(shared, |s| {
        s.state = if installed == available {
            "up_to_date"
        } else {
            "update_available"
        }
        .into();
        s.installed_revision = Some(installed);
        s.available_revision = Some(available);
    });
    Ok(())
}

pub(crate) fn install_update(shared: Arc<Mutex<UpdateStatus>>) -> Result<(), String> {
    recover_checkout_transaction()?;
    validate_checkout()?;
    set_status(&shared, |s| {
        s.state = "fetching".into();
        s.build_activation_state = "not_started".into();
        s.error = None;
    });
    git_retry(&["fetch", "--prune", "origin", BRANCH], Some(REPOSITORY))?;
    let old = revision("HEAD")?;
    let new = revision("origin/main")?;
    if old == new {
        set_status(&shared, |s| {
            s.state = "up_to_date".into();
            s.installed_revision = Some(old);
            s.available_revision = Some(new);
        });
        return Ok(());
    }
    if checked(
        GIT,
        &["merge-base", "--is-ancestor", &new, &old],
        Some(REPOSITORY),
    )
    .is_ok()
    {
        set_status(&shared, |s| {
            s.state = "up_to_date".into();
            s.installed_revision = Some(old);
            s.available_revision = Some(new);
        });
        return Ok(());
    }
    checked(
        GIT,
        &["merge-base", "--is-ancestor", &old, &new],
        Some(REPOSITORY),
    )
    .map_err(|_| "origin/main is not a fast-forward from the installed revision".to_string())?;
    prepare_checkout_transaction(&old, &new)?;
    if let Err(error) = git(&["reset", "--hard", &new]) {
        let _ = recover_checkout_transaction();
        return Err(error);
    }
    test_boundary("git_operation");
    recover_checkout_transaction()?;
    set_status(&shared, |s| {
        s.state = "building".into();
        s.build_activation_state = "running".into();
        s.previous_revision = Some(old.clone());
        s.installed_revision = Some(new.clone());
        s.available_revision = Some(new.clone());
    });
    test_boundary("rebuild");
    let result = command(
        NIXOS_REBUILD,
        &["switch", "--flake", "path:/etc/umbra#default"],
        None,
    )?;
    if !result.status.success() {
        let detail = String::from_utf8_lossy(&result.stderr).trim().to_owned();
        return Err(format!("Git updated to {new}, but Nix build/activation failed; the previous NixOS generation remains available and the prior Git revision was {old}: {detail}"));
    }
    test_boundary("activation");
    set_status(&shared, |s| {
        s.state = "complete".into();
        s.build_activation_state = "succeeded".into();
    });
    Ok(())
}
