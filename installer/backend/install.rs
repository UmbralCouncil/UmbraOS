use crate::config::*;
use crate::disks::*;
use crate::net::require_internet;
use crate::process::*;
use crate::server::cgi_response;
use crate::validate::*;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

struct MountGuard {
    active: bool,
}

impl MountGuard {
    fn new() -> Self {
        Self { active: true }
    }

    fn cleanup(&mut self) {
        if self.active {
            let _ = Command::new("umount").args(["-R", "/mnt"]).status();
            self.active = false;
        }
    }
}

impl Drop for MountGuard {
    fn drop(&mut self) {
        self.cleanup();
    }
}

pub(crate) fn hash_password(password: &str) -> BackendResult<String> {
    let mut child = Command::new(MKPASSWD_BIN)
        .args(["-m", "yescrypt", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| BackendError::internal(format!("could not start mkpasswd: {error}")))?;
    child
        .stdin
        .take()
        .ok_or_else(|| BackendError::internal("mkpasswd stdin was unavailable"))?
        .write_all(password.as_bytes())
        .map_err(|error| BackendError::internal(format!("could not hash password: {error}")))?;
    let result = child
        .wait_with_output()
        .map_err(|error| BackendError::internal(format!("could not read password hash: {error}")))?;
    if !result.status.success() {
        return Err(BackendError::internal(format!(
            "mkpasswd failed: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

pub(crate) fn build_target_system() -> BackendResult<String> {
    fs::create_dir_all("/mnt/.umbra-installer-tmp").map_err(|error| {
        BackendError::internal(format!("could not create target build directory: {error}"))
    })?;
    let args = [
        "--extra-experimental-features",
        "nix-command flakes",
        "--store",
        "/mnt",
        "--extra-substituters",
        "auto?trusted=1",
        "build",
        "--show-trace",
        "--print-build-logs",
        "--verbose",
        "--no-link",
        "--print-out-paths",
        "--no-write-lock-file",
        "path:/mnt/etc/umbra#nixosConfigurations.default.config.system.build.toplevel",
    ];
    streamed_output(NIX_BIN, &args)
}

pub(crate) fn install_system(body: &str) -> BackendResult<String> {
    let mode = jq(body, ".mode // empty")?;
    let username = jq(body, ".username // empty")?;
    let hostname = jq(body, ".hostname // empty")?;
    let timezone = jq(body, ".timezone // empty")?;
    let keyboard_layout = jq(body, ".keyboard_layout // empty")?;
    let password = jq(body, ".password // empty")?;
    let confirmation = jq(body, ".confirmation // empty")?;

    // Each installation gets a fresh log so an earlier failure cannot be
    // mistaken for the current attempt.
    let _ = fs::write(LOG_PATH, "");
    log("========== installation request started ==========");
    log(&format!(
        "request settings: mode={mode} username={username} hostname={hostname} timezone={timezone}"
    ));

    if !validate_username(&username) {
        return Err(BackendError::client("invalid username"));
    }
    if !validate_hostname(&hostname) {
        return Err(BackendError::client("invalid hostname"));
    }
    if !validate_timezone(&timezone) {
        return Err(BackendError::client("invalid or unknown time zone"));
    }
    if !KEYBOARD_LAYOUTS.contains(&keyboard_layout.as_str()) {
        return Err(BackendError::client("unsupported keyboard layout"));
    }
    if password.len() < 8 {
        return Err(BackendError::client("password is too short"));
    }
    if !Path::new("/sys/firmware/efi").is_dir() {
        return Err(BackendError::client(
            "Umbra Installer currently requires UEFI boot",
        ));
    }
    // Fail before partitioning so a missing network can never leave the target
    // disk erased but uninstalled.
    require_internet()?;

    let (root, esp) = if mode == "erase" {
        let disk = jq(body, ".disk // empty")?;
        if device_type(&disk)? != "disk" {
            return Err(BackendError::client("target is not a disk"));
        }
        reject_live_device(&disk)?;
        if confirmation != format!("ERASE {disk}") {
            return Err(BackendError::client("confirmation mismatch"));
        }
        unmount_disk_tree(&disk)?;
        run("wipefs", &["--all", "--force", &disk])?;
        run("parted", &["-s", &disk, "mklabel", "gpt"])?;
        run(
            "parted",
            &["-s", &disk, "mkpart", "ESP", "fat32", "1MiB", "1025MiB"],
        )?;
        run("parted", &["-s", &disk, "set", "1", "esp", "on"])?;
        run(
            "parted",
            &["-s", &disk, "mkpart", "UmbraOS", "btrfs", "1025MiB", "100%"],
        )?;
        run("partprobe", &[&disk])?;
        run("udevadm", &["settle"])?;
        let esp = partition_by_number(&disk, "1")?;
        let root = partition_by_number(&disk, "2")?;
        run("mkfs.fat", &["-F", "32", "-n", "UMBRA_EFI", &esp])?;
        (root, esp)
    } else if mode == "manual" {
        let root = jq(body, ".root // empty")?;
        let esp = jq(body, ".esp // empty")?;
        if device_type(&root)? != "part" {
            return Err(BackendError::client("root target is not a partition"));
        }
        if device_type(&esp)? != "part" {
            return Err(BackendError::client("EFI target is not a partition"));
        }
        reject_live_device(&root)?;
        reject_live_device(&esp)?;
        if root == esp {
            return Err(BackendError::client(
                "root and EFI partitions must differ",
            ));
        }
        if confirmation != format!("FORMAT {root}") {
            return Err(BackendError::client("confirmation mismatch"));
        }
        if output("lsblk", &["-dnro", "FSTYPE", "--", &esp])? != "vfat" {
            return Err(BackendError::client(
                "EFI System Partition must be FAT32",
            ));
        }
        unmount_device(&root)?;
        unmount_device(&esp)?;
        (root, esp)
    } else {
        return Err(BackendError::client("invalid installation mode"));
    };

    run("mkfs.btrfs", &["-f", "-L", "UMBRA_ROOT", &root])?;
    run("mount", &[&root, "/mnt"])?;
    let mut mounts = MountGuard::new();
    fs::create_dir_all("/mnt/boot")
        .and_then(|_| fs::create_dir_all("/mnt/etc"))
        .map_err(|error| BackendError::internal(format!("could not prepare /mnt: {error}")))?;
    run("mount", &[&esp, "/mnt/boot"])?;
    // Install a real, root-owned checkout. Installed systems update from this
    // fixed upstream rather than an immutable Nix-store snapshot.
    run(
        "git",
        &[
            "clone", "--branch", "main", "--single-branch", "--origin", "origin",
            UMBRA_REPOSITORY, "/mnt/etc/umbra",
        ],
    )?;
    run("nixos-generate-config", &["--root", "/mnt"])?;
    run(
        "cp",
        &[
            "/mnt/etc/nixos/hardware-configuration.nix",
            "/mnt/etc/umbra/profile/default/hardware.nix",
        ],
    )?;

    let password_hash = hash_password(&password)?;
    let settings = format!(
        "{{\n  system = \"@SYSTEM@\";\n  timeZone = \"{timezone}\";\n  keyboardLayout = \"{keyboard_layout}\";\n  hostName = \"{hostname}\";\n  account = {{\n    name = \"{username}\";\n    hashedPasswordFile = \"/etc/umbra-password-hash\";\n  }};\n}}\n"
    );
    fs::write("/mnt/etc/umbra-password-hash", format!("{password_hash}\n"))
        .map_err(|error| BackendError::internal(format!("could not write password hash: {error}")))?;
    fs::set_permissions("/mnt/etc/umbra-password-hash", fs::Permissions::from_mode(0o600))
        .map_err(|error| BackendError::internal(format!("could not secure password hash: {error}")))?;
    fs::write("/mnt/etc/umbra/installer-settings.nix", settings)
        .map_err(|error| BackendError::internal(format!("could not write settings: {error}")))?;

    log("building target system online from the cloned flake lockfile");
    let system_path = build_target_system()?;
    if system_path.is_empty() {
        return Err(BackendError::internal(
            "target build returned no system path",
        ));
    }
    run(
        "nixos-install",
        &[
            "--no-root-passwd",
            "--root",
            "/mnt",
            "--system",
            &system_path,
        ],
    )?;
    let _ = fs::remove_dir_all("/mnt/.umbra-installer-tmp");
    run("sync", &[])?;
    mounts.cleanup();

    Ok(cgi_response(
        None,
        "application/json",
        "{\"ok\":true,\"message\":\"UmbraOS was installed successfully. You may reboot.\"}",
    ))
}
