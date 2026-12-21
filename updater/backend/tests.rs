    use super::checkout::*;
    use super::process::*;
    use std::fs;
    use std::thread;
    use std::os::unix::fs::{symlink, MetadataExt};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command as TestCommand};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_directory(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "umbra-updater-{label}-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn checkout_policy_allows_only_machine_local_files() {
        assert!(allowed_checkout_change(" M profile/default/hardware.nix"));
        assert!(allowed_checkout_change("M  profile/default/hardware.nix"));
        assert!(allowed_checkout_change("M /profile/default/hardware.nix"));
        assert!(allowed_checkout_change("?? installer-settings.nix"));
        assert!(allowed_checkout_change(
            "?? modules/apps/user-installed.nix"
        ));
        assert!(allowed_checkout_change(
            " M modules/desktop/user-settings.nix"
        ));
        assert!(allowed_checkout_change(
            "?? modules/desktop/user-settings.nix"
        ));
        assert!(!allowed_checkout_change(
            " M modules/desktop/other.nix"
        ));
        assert!(!allowed_checkout_change(
            " M other/modules/desktop/user-settings.nix"
        ));
        assert!(!allowed_checkout_change(" M flake.nix"));
        assert!(!allowed_checkout_change(
            " M other/profile/default/hardware.nix"
        ));
        assert!(!allowed_checkout_change(
            " M ../profile/default/hardware.nix"
        ));
        assert!(!allowed_checkout_change("?? arbitrary-command"));
        assert!(!allowed_checkout_change(""));
    }

    #[test]
    fn checker_accepts_installer_settings_in_each_git_state() {
        for line in [
            "?? installer-settings.nix",
            " A installer-settings.nix",
            "A  installer-settings.nix",
            " M installer-settings.nix",
            "M  installer-settings.nix",
            "MM installer-settings.nix",
            "AM installer-settings.nix",
            "A installer-settings.nix",
            "M /installer-settings.nix",
        ] {
            assert!(validate_checkout_status(line).is_ok(), "rejected {line:?}");
        }
    }

    #[test]
    fn checker_accepts_combined_machine_local_changes() {
        assert!(validate_checkout_status("").is_ok());
        assert!(validate_checkout_status(
            " A installer-settings.nix\n M profile/default/hardware.nix\nMM modules/apps/user-installed.nix\n?? modules/desktop/user-settings.nix\n"
        ).is_ok());
    }

    #[test]
    fn installer_settings_exception_does_not_hide_source_changes() {
        for path in [
            "flake.nix",
            "updater/backend.rs",
            "other/installer-settings.nix",
            "../installer-settings.nix",
            "installer-settings.nix.backup",
            "installer-settings.nix -> flake.nix",
        ] {
            let status = format!(" A installer-settings.nix\n M {path}\n");
            let error = validate_checkout_status(&status).unwrap_err();
            assert!(error.contains(path), "missing blocker in {error:?}");
        }
    }

    #[test]
    fn atomic_restore_replaces_content_and_mode_without_following_target() {
        let directory = temporary_directory("restore");
        let backup = directory.join("backup");
        let target = directory.join("hardware.nix");
        fs::write(&backup, b"machine hardware\n").unwrap();
        let victim = directory.join("victim");
        fs::write(&victim, b"must not change\n").unwrap();
        symlink(&victim, &target).unwrap();

        atomic_restore(backup.to_str().unwrap(), target.to_str().unwrap(), 0o640).unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"machine hardware\n");
        assert_eq!(fs::read(&victim).unwrap(), b"must not change\n");
        assert_eq!(fs::metadata(&target).unwrap().mode() & 0o7777, 0o640);
        fs::remove_file(backup).unwrap();
        fs::remove_file(target).unwrap();
        fs::remove_file(victim).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn durable_write_refuses_to_replace_an_existing_or_symlinked_file() {
        let directory = temporary_directory("durable");
        let path = directory.join("state");
        write_durable(path.to_str().unwrap(), b"first", 0o600).unwrap();
        assert!(write_durable(path.to_str().unwrap(), b"second", 0o600).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"first");
        fs::remove_file(path).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn interruption_worker() {
        let mode = match std::env::var("UMBRA_TEST_WORKER") {
            Ok(value) => value,
            Err(_) => return,
        };
        if mode == "recover" {
            recover_checkout_transaction().unwrap();
            return;
        }
        let old = std::env::var("UMBRA_TEST_OLD").unwrap();
        let new = std::env::var("UMBRA_TEST_NEW").unwrap();
        prepare_checkout_transaction(&old, &new).unwrap();
        git(&["reset", "--hard", &new]).unwrap();
        test_boundary("git_operation");
        recover_checkout_transaction().unwrap();
        // The real updater invokes the rebuild after the checkout journal has
        // been fully retired. These boundaries prove that killing later cannot
        // resurrect or lose machine-local checkout state.
        test_boundary("rebuild");
        test_boundary("activation");
    }

    fn namespace_worker(
        executable: &Path,
        checkout: &Path,
        state: &Path,
        mode: &str,
        stage: Option<&str>,
        marker: &Path,
        old: &str,
        new: &str,
    ) -> Child {
        let script = "mount --bind \"$1\" /etc/umbra; mount -t tmpfs tmpfs /var/lib; mkdir -p /var/lib/umbra-update; mount --bind \"$2\" /var/lib/umbra-update; exec \"$3\" --exact tests::interruption_worker --nocapture";
        let mut command = TestCommand::new("unshare");
        command
            .args(["-Urnm", "sh", "-c", script, "sh"])
            .arg(checkout)
            .arg(state)
            .arg(executable)
            .env("UMBRA_TEST_WORKER", mode)
            .env("UMBRA_TEST_MARKER", marker)
            .env("UMBRA_TEST_OLD", old)
            .env("UMBRA_TEST_NEW", new);
        if let Some(stage) = stage {
            command.env("UMBRA_TEST_PAUSE", stage);
        }
        command.spawn().unwrap()
    }

    #[test]
    fn process_interruption_recovers_every_checkout_boundary() {
        // This is a privileged host-integration test: it launches nested test
        // processes in user/mount namespaces and requires host Git, unshare,
        // and mount support. Nix package checks intentionally run in a sealed
        // build sandbox, so keep this opt-in rather than making ISO builds
        // depend on unavailable host tools or namespace privileges.
        if std::env::var_os("UMBRA_RUN_NAMESPACE_TESTS").is_none() {
            return;
        }
        let executable = std::env::current_exe().unwrap();
        for stage in [
            "snapshot",
            "journal_commit",
            "git_operation",
            "restore_hardware",
            "restore_settings",
            "restore_user_apps",
            "restore_user_settings",
            "rebuild",
            "activation",
        ] {
            let fixture = temporary_directory(stage);
            let checkout = fixture.join("checkout");
            let state = fixture.join("state");
            let marker = fixture.join("paused");
            fs::create_dir(&checkout).unwrap();
            fs::create_dir(&state).unwrap();
            checked("git", &["init", "-b", "main"], checkout.to_str()).unwrap();
            checked(
                "git",
                &["config", "user.email", "test@umbra.invalid"],
                checkout.to_str(),
            )
            .unwrap();
            checked(
                "git",
                &["config", "user.name", "Umbra Test"],
                checkout.to_str(),
            )
            .unwrap();
            fs::create_dir_all(checkout.join("profile/default")).unwrap();
            fs::write(
                checkout.join("profile/default/hardware.nix"),
                "upstream old\n",
            )
            .unwrap();
            fs::write(checkout.join("tracked"), "old\n").unwrap();
            checked("git", &["add", "."], checkout.to_str()).unwrap();
            checked("git", &["commit", "-m", "old"], checkout.to_str()).unwrap();
            let old = checked("git", &["rev-parse", "HEAD"], checkout.to_str()).unwrap();
            fs::write(
                checkout.join("profile/default/hardware.nix"),
                "upstream new\n",
            )
            .unwrap();
            fs::write(checkout.join("tracked"), "new\n").unwrap();
            checked("git", &["add", "."], checkout.to_str()).unwrap();
            checked("git", &["commit", "-m", "new"], checkout.to_str()).unwrap();
            let new = checked("git", &["rev-parse", "HEAD"], checkout.to_str()).unwrap();
            checked("git", &["reset", "--hard", &old], checkout.to_str()).unwrap();
            fs::write(
                checkout.join("profile/default/hardware.nix"),
                "machine hardware\n",
            )
            .unwrap();
            fs::write(
                checkout.join("installer-settings.nix"),
                "machine settings\n",
            )
            .unwrap();
            fs::create_dir_all(checkout.join("modules/apps")).unwrap();
            fs::write(
                checkout.join("modules/apps/user-installed.nix"),
                "machine apps\n",
            )
            .unwrap();
            fs::create_dir_all(checkout.join("modules/desktop")).unwrap();
            fs::write(
                checkout.join("modules/desktop/user-settings.nix"),
                "machine user settings\n",
            )
            .unwrap();

            let mut child = namespace_worker(
                &executable,
                &checkout,
                &state,
                "update",
                Some(stage),
                &marker,
                &old,
                &new,
            );
            for _ in 0..200 {
                if marker.exists() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(marker.exists(), "worker did not reach {stage}");
            child.kill().unwrap();
            let _ = child.wait();
            let mut recovery = namespace_worker(
                &executable,
                &checkout,
                &state,
                "recover",
                None,
                &marker,
                &old,
                &new,
            );
            assert!(
                recovery.wait().unwrap().success(),
                "recovery failed after {stage}"
            );
            assert_eq!(
                fs::read_to_string(checkout.join("profile/default/hardware.nix")).unwrap(),
                "machine hardware\n"
            );
            assert_eq!(
                fs::read_to_string(checkout.join("installer-settings.nix")).unwrap(),
                "machine settings\n"
            );
            assert_eq!(
                fs::read_to_string(checkout.join("modules/apps/user-installed.nix")).unwrap(),
                "machine apps\n"
            );
            assert_eq!(
                fs::read_to_string(checkout.join("modules/desktop/user-settings.nix")).unwrap(),
                "machine user settings\n"
            );
            assert!(!state.join("checkout-transaction").exists());
            fs::remove_dir_all(fixture).unwrap();
        }
    }
