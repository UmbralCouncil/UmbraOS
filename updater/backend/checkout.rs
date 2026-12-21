use crate::config::*;
use crate::process::{git, log, test_boundary};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

#[derive(Serialize, Deserialize)]
pub(crate) struct CheckoutTransaction {
    pub(crate) previous_revision: String,
    pub(crate) target_revision: String,
    pub(crate) hardware_mode: u32,
    pub(crate) settings_mode: u32,
    pub(crate) user_apps_mode: u32,
    // Journals written by older backends predate user-settings preservation;
    // default their mode so startup recovery can still restore them.
    #[serde(default = "default_local_file_mode")]
    pub(crate) user_settings_mode: u32,
}

pub(crate) fn default_local_file_mode() -> u32 {
    0o644
}

// Machine-local configuration may change independently of the upstream checkout.
// Both checking for updates and installing them use this same exception list.
const LOCAL_CHECKOUT_FILES: &[&str] = &[
    "profile/default/hardware.nix",
    "installer-settings.nix",
    "modules/apps/user-installed.nix",
    "modules/desktop/user-settings.nix",
];

pub(crate) fn allowed_checkout_change(line: &str) -> bool {
    // Porcelain normally reports `XY path`, but tolerate the leading slash
    // form surfaced by installed-system tooling. Normalize only that one
    // presentation difference; the resulting path must still exactly match a
    // machine-local file and can never be an arbitrary suffix match.
    let Some(path) = line.get(2..).map(str::trim_start) else {
        return false;
    };
    let path = path.strip_prefix('/').unwrap_or(path);
    LOCAL_CHECKOUT_FILES.contains(&path)
}

pub(crate) fn validate_checkout_status(status: &str) -> Result<(), String> {
    for line in status.lines() {
        if !allowed_checkout_change(line) {
            return Err(format!(
                "update blocked by unexpected checkout change: {line}"
            ));
        }
    }
    Ok(())
}

pub(crate) fn ensure_local_checkout_file(path: &str, content: &[u8], label: &str) -> Result<(), String> {
    if Path::new(path).exists() {
        return Ok(());
    }
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(path)
    {
        Ok(mut file) => file
            .write_all(content)
            .map_err(|e| format!("cannot initialize {label}: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(format!("cannot initialize {label}: {e}")),
    }
    Ok(())
}

pub(crate) fn ensure_root_owned_file(path: &str, label: &str) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|_| format!("{label} is missing"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.uid() != 0 {
        return Err(format!("{label} must be a root-owned regular file"));
    }
    Ok(())
}

pub(crate) fn validate_checkout() -> Result<(), String> {
    let path = Path::new(REPOSITORY);
    let metadata =
        fs::symlink_metadata(path).map_err(|e| format!("cannot inspect {REPOSITORY}: {e}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() || metadata.uid() != 0 {
        return Err(format!(
            "{REPOSITORY} must be a root-owned directory, not a symlink"
        ));
    }
    let canonical =
        fs::canonicalize(path).map_err(|e| format!("cannot resolve {REPOSITORY}: {e}"))?;
    if canonical != path {
        return Err(format!("{REPOSITORY} resolves to an unexpected path"));
    }
    let git_dir = fs::symlink_metadata(path.join(".git"))
        .map_err(|_| format!("{REPOSITORY} is not a Git checkout"))?;
    if git_dir.file_type().is_symlink() || !git_dir.is_dir() || git_dir.uid() != 0 {
        return Err("the checkout Git directory is not safe".into());
    }
    let hardware = fs::symlink_metadata(HARDWARE_FILE)
        .map_err(|_| "hardware configuration is missing".to_string())?;
    if hardware.file_type().is_symlink() || !hardware.is_file() || hardware.uid() != 0 {
        return Err("the hardware configuration must be a root-owned regular file".into());
    }
    let settings = fs::symlink_metadata(SETTINGS_FILE)
        .map_err(|_| "installer settings are missing".to_string())?;
    if settings.file_type().is_symlink() || !settings.is_file() || settings.uid() != 0 {
        return Err("installer settings must be a root-owned regular file".into());
    }
    ensure_local_checkout_file(USER_APPS_FILE, b"{ ... }: { }\n", "user-installed apps module")?;
    ensure_root_owned_file(USER_APPS_FILE, "user-installed apps module")?;
    ensure_local_checkout_file(USER_SETTINGS_FILE, b"{ }\n", "user settings module")?;
    ensure_root_owned_file(USER_SETTINGS_FILE, "user settings module")?;
    if git(&["remote", "get-url", "origin"])? != REMOTE_URL {
        return Err("the checkout origin does not match the UmbraOS repository".into());
    }
    if git(&["symbolic-ref", "--short", "HEAD"])? != BRANCH {
        return Err("the checkout must be on main".into());
    }
    validate_checkout_status(&git(&[
        "status", "--porcelain", "--untracked-files=all",
    ])?)
}

pub(crate) fn revision(name: &str) -> Result<String, String> {
    git(&["rev-parse", "--verify", name])
}

pub(crate) fn write_durable(path: &str, data: &[u8], mode: u32) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(mode);
    let mut file = options
        .open(path)
        .map_err(|e| format!("cannot create {path}: {e}"))?;
    file.write_all(data)
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("cannot persist {path}: {e}"))
}

pub(crate) fn remove_transaction_files() -> Result<(), String> {
    for path in [
        TRANSACTION_MANIFEST,
        HARDWARE_BACKUP,
        SETTINGS_BACKUP,
        USER_APPS_BACKUP,
        USER_SETTINGS_BACKUP,
    ] {
        match fs::remove_file(path) {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => return Err(format!("cannot clean transaction file {path}: {error}")),
        }
    }
    match fs::remove_dir(TRANSACTION_DIR) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot clean transaction directory: {error}")),
    }
}

pub(crate) fn atomic_restore(backup: &str, target: &str, mode: u32) -> Result<(), String> {
    let data =
        fs::read(backup).map_err(|e| format!("cannot read transaction backup {backup}: {e}"))?;
    let temporary = format!("{target}.umbra-update-restore");
    match fs::remove_file(&temporary) {
        Ok(()) => (),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
        Err(error) => return Err(format!("cannot clear restore temporary file: {error}")),
    }
    write_durable(&temporary, &data, mode)?;
    fs::rename(&temporary, target).map_err(|e| format!("cannot atomically restore {target}: {e}"))
}

pub(crate) fn recover_checkout_transaction() -> Result<(), String> {
    if !Path::new(TRANSACTION_MANIFEST).exists() {
        // A crash while preparing backups occurs before Git is changed.
        return remove_transaction_files();
    }
    let transaction: CheckoutTransaction = serde_json::from_slice(
        &fs::read(TRANSACTION_MANIFEST)
            .map_err(|e| format!("cannot read update transaction: {e}"))?,
    )
    .map_err(|e| format!("update transaction is invalid: {e}"))?;
    // A kill can land before, during, or after reset. Normalize the tracked
    // tree at the journaled HEAD, then restore the local files. A third commit
    // is never guessed at under root.
    let head = git(&["rev-parse", "--verify", "HEAD"])?;
    if head != transaction.previous_revision && head != transaction.target_revision {
        return Err(format!(
            "checkout HEAD {head} is outside the pending update transaction"
        ));
    }
    git(&["reset", "--hard", &head])?;
    atomic_restore(HARDWARE_BACKUP, HARDWARE_FILE, transaction.hardware_mode)?;
    test_boundary("restore_hardware");
    atomic_restore(SETTINGS_BACKUP, SETTINGS_FILE, transaction.settings_mode)?;
    test_boundary("restore_settings");
    atomic_restore(USER_APPS_BACKUP, USER_APPS_FILE, transaction.user_apps_mode)?;
    test_boundary("restore_user_apps");
    atomic_restore(
        USER_SETTINGS_BACKUP,
        USER_SETTINGS_FILE,
        transaction.user_settings_mode,
    )?;
    test_boundary("restore_user_settings");
    remove_transaction_files()?;
    log(&format!(
        "recovered machine-local files after interrupted checkout transaction {} -> {}",
        transaction.previous_revision, transaction.target_revision
    ));
    Ok(())
}

pub(crate) fn prepare_checkout_transaction(old: &str, new: &str) -> Result<(), String> {
    recover_checkout_transaction()?;
    fs::create_dir(TRANSACTION_DIR)
        .map_err(|e| format!("cannot create checkout transaction: {e}"))?;
    fs::set_permissions(TRANSACTION_DIR, fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("cannot secure checkout transaction: {e}"))?;
    let hardware = fs::read(HARDWARE_FILE)
        .map_err(|e| format!("cannot preserve hardware configuration: {e}"))?;
    let settings =
        fs::read(SETTINGS_FILE).map_err(|e| format!("cannot preserve installer settings: {e}"))?;
    let user_apps = fs::read(USER_APPS_FILE)
        .map_err(|e| format!("cannot preserve user-installed apps: {e}"))?;
    let user_settings = fs::read(USER_SETTINGS_FILE)
        .map_err(|e| format!("cannot preserve user settings: {e}"))?;
    test_boundary("snapshot");
    let hardware_mode = fs::metadata(HARDWARE_FILE)
        .map_err(|e| e.to_string())?
        .mode()
        & 0o7777;
    let settings_mode = fs::metadata(SETTINGS_FILE)
        .map_err(|e| e.to_string())?
        .mode()
        & 0o7777;
    let user_apps_mode = fs::metadata(USER_APPS_FILE)
        .map_err(|e| e.to_string())?
        .mode()
        & 0o7777;
    let user_settings_mode = fs::metadata(USER_SETTINGS_FILE)
        .map_err(|e| e.to_string())?
        .mode()
        & 0o7777;
    write_durable(HARDWARE_BACKUP, &hardware, 0o600)?;
    write_durable(SETTINGS_BACKUP, &settings, 0o600)?;
    write_durable(USER_APPS_BACKUP, &user_apps, 0o600)?;
    write_durable(USER_SETTINGS_BACKUP, &user_settings, 0o600)?;
    let manifest = serde_json::to_vec(&CheckoutTransaction {
        previous_revision: old.into(),
        target_revision: new.into(),
        hardware_mode,
        settings_mode,
        user_apps_mode,
        user_settings_mode,
    })
    .map_err(|e| format!("cannot encode checkout transaction: {e}"))?;
    // The manifest is the commit marker: Git is never changed before it is durable.
    write_durable(TRANSACTION_MANIFEST, &manifest, 0o600)?;
    test_boundary("journal_commit");
    Ok(())
}
