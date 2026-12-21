use crate::process::*;
use crate::server::cgi_response;
use std::io::Write;
use std::process::{Command, Stdio};

pub(crate) fn device_type(device: &str) -> BackendResult<String> {
    output("lsblk", &["-dnro", "TYPE", "--", device])
}

pub(crate) fn root_disk(device: &str) -> BackendResult<String> {
    let names = output("lsblk", &["-s", "-nrpo", "NAME", "--", device])?;
    names
        .lines()
        .last()
        .map(str::to_owned)
        .ok_or_else(|| BackendError::client(format!("could not resolve parent disk for {device}")))
}

pub(crate) fn live_disk() -> String {
    let source = output("findmnt", &["-nro", "SOURCE", "/iso"]).unwrap_or_default();
    if source.is_empty() {
        String::new()
    } else {
        root_disk(&source).unwrap_or_default()
    }
}

pub(crate) fn reject_live_device(device: &str) -> BackendResult<()> {
    let candidate = root_disk(device)?;
    let live = live_disk();
    if !live.is_empty() && candidate == live {
        return Err(BackendError::client(format!(
            "refusing to modify the disk backing the live UmbraOS session ({live})"
        )));
    }
    Ok(())
}

pub(crate) fn unmount_device(device: &str) -> BackendResult<()> {
    let targets = output("findmnt", &["-rn", "-S", device, "-o", "TARGET"]).unwrap_or_default();
    let mut targets: Vec<&str> = targets.lines().filter(|target| !target.is_empty()).collect();
    targets.sort_by_key(|target| std::cmp::Reverse(target.len()));
    for target in targets {
        if target == "/"
            || target == "/iso"
            || target == "/nix"
            || target.starts_with("/nix/")
            || target == "/run/current-system"
        {
            return Err(BackendError::client(format!(
                "refusing to unmount critical live filesystem {target}"
            )));
        }
        log(&format!("unmounting {device} from {target}"));
        run("umount", &["--", target]).map_err(|_| {
            BackendError::client(format!(
                "could not unmount {device} from {target}; close any open files and retry"
            ))
        })?;
    }
    Ok(())
}

pub(crate) fn unmount_disk_tree(disk: &str) -> BackendResult<()> {
    let devices = output("lsblk", &["-lnpo", "NAME", "--", disk])?;
    for device in devices.lines().rev() {
        unmount_device(device)?;
    }
    Ok(())
}

pub(crate) fn disks_response() -> BackendResult<String> {
    let devices = output(
        "lsblk",
        &[
            "-J",
            "-b",
            "-o",
            "NAME,PATH,TYPE,SIZE,MODEL,FSTYPE,LABEL,PARTTYPE,MOUNTPOINTS",
        ],
    )?;
    let live = live_disk();
    let mut child = Command::new("jq")
        .args(["--arg", "live_disk", &live, ". + {umbra_live_disk: $live_disk}"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| BackendError::internal(format!("could not start jq: {error}")))?;
    child
        .stdin
        .take()
        .ok_or_else(|| BackendError::internal("jq stdin was unavailable"))?
        .write_all(devices.as_bytes())
        .map_err(|error| BackendError::internal(format!("could not send lsblk JSON: {error}")))?;
    let result = child
        .wait_with_output()
        .map_err(|error| BackendError::internal(format!("could not read disk JSON: {error}")))?;
    if !result.status.success() {
        return Err(BackendError::internal(format!(
            "could not compose disk JSON: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    Ok(cgi_response(
        None,
        "application/json",
        &String::from_utf8_lossy(&result.stdout),
    ))
}

pub(crate) fn partition_by_number(disk: &str, number: &str) -> BackendResult<String> {
    let rows = output("lsblk", &["-lnpo", "PATH,PARTN", "--", disk])?;
    rows.lines()
        .filter_map(|line| line.rsplit_once(char::is_whitespace))
        .find_map(|(path, partn)| (partn.trim() == number).then(|| path.trim().to_owned()))
        .ok_or_else(|| BackendError::internal(format!("could not discover partition {number} on {disk}")))
}
