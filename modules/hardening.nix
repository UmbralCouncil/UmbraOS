# Installed-system hardening, adapted from kernelstub's pwnbox flake
# (Private-Flakes-main/modules/nixos/security/hardening.nix et al.) to
# UmbraOS's nixpkgs 26.11 / Niri / Limine setup.
#
# This is deliberately a *port*, not a copy. Dropped from pwnbox, on purpose:
#   - volatile journald + 64M /var/log tmpfs (contradicts the auditd below,
#     and erases the logs a training platform needs)
#   - ip_forward=0 / ipv6 forwarding=0 (breaks VM/lab routing; pwnbox's own
#     docker/libvirt stack fights it too)
#   - kernel.io_uring_disabled=2, vsyscall=none, lockKernelModules,
#     thunderbolt/udf/hfsplus/can blacklists (break legitimate workloads)
#   - oops=panic, consoleLogLevel=0/quiet (hide failures instead of fixing)
#   - GRUB/systemd-boot limits for the wrong bootloader, the custom kernel,
#     the env-derived account, allowInsecurePredicate=_, and the 14-day
#     home-directory file deletion (pwnbox modules/home/privacy)
#
# Imported only for installed systems (see compose.nix); the live ISO and
# the lab microVM guests are intentionally unchanged.
{
  lib,
  system,
  config,
  ...
}:
let
  cfg = config.umbra.hardening;
in
{
  options.umbra.hardening = {
    enable = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Apply the UmbraOS installed-system hardening baseline.";
    };
    auditd = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Enable auditd + the kernel audit subsystem. Logs go to the regular
        on-disk /var/log/audit (no tmpfs), so they survive reboot and do
        not share a 64M tmpfs with the journal.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    boot = {
      tmp.cleanOnBoot = true;

      # Core dumps routinely contain secrets (keys, tokens, passwords in
      # memory); a training host does not need them by default.
      kernel.sysctl."kernel.core_pattern" = "/dev/null";

      # audit=1 deliberately omitted: security.audit.enable adds it.
      kernelParams = [
        "init_on_alloc=1"
        "init_on_free=1"
        "page_alloc.shuffle=1"
        "slab_nomerge"
        "randomize_kstack_offset=on"
        "iommu.passthrough=0"
        # nohibernate comes from security.protectKernelImage below.
        "debugfs=off"
      ]
      ++ lib.optional (system == "x86_64-linux") "amd_iommu=on";

      kernel.sysctl = {
        "kernel.dmesg_restrict" = 1;
        "kernel.kptr_restrict" = 2;
        # Root/admin perf still works; unprivileged profiling does not.
        "kernel.perf_event_paranoid" = 3;
        "kernel.yama.ptrace_scope" = 1;
        # 1 (delayed, requires CAP_SYS_ADMIN) rather than pwnbox's 2:
        # learners doing legitimate eBPF work keep an admin path.
        "kernel.unprivileged_bpf_disabled" = 1;
        "kernel.sysrq" = 0;
        "kernel.kexec_load_disabled" = 1;
        "kernel.randomize_va_space" = 2;
        "net.core.bpf_jit_harden" = 2;
        "net.core.bpf_jit_kallsyms" = 0;
        "dev.tty.ldisc_autoload" = 0;
        "dev.tty.legacy_tiocsti" = 0;

        "fs.protected_fifos" = 2;
        "fs.protected_regular" = 2;
        "fs.protected_hardlinks" = 1;
        "fs.protected_symlinks" = 1;
        "fs.suid_dumpable" = 0;
        "vm.mmap_min_addr" = 65536;
        # userfaultfd stays enabled: Chromium's V8 sandbox and several
        # debuggers need it, and disabling it is a common false economy.

        "net.ipv4.conf.all.rp_filter" = 1;
        "net.ipv4.conf.default.rp_filter" = 1;
        "net.ipv4.conf.all.accept_source_route" = 0;
        "net.ipv4.conf.default.accept_source_route" = 0;
        "net.ipv4.conf.all.accept_redirects" = 0;
        "net.ipv4.conf.default.accept_redirects" = 0;
        "net.ipv4.conf.all.secure_redirects" = 0;
        "net.ipv4.conf.all.send_redirects" = 0;
        "net.ipv4.conf.default.send_redirects" = 0;
        "net.ipv4.conf.all.log_martians" = 1;
        "net.ipv4.conf.default.log_martians" = 1;
        "net.ipv4.icmp_echo_ignore_broadcasts" = 1;
        "net.ipv4.icmp_ignore_bogus_error_responses" = 1;
        "net.ipv4.tcp_syncookies" = 1;
        "net.ipv4.tcp_rfc1337" = 1;
        # NOTE: ip_forward / ipv6 forwarding intentionally unset.
        # UmbraOS hosts network-capable lab VMs; VM tooling owns that bit.
        "net.ipv6.conf.all.accept_redirects" = 0;
        "net.ipv6.conf.default.accept_redirects" = 0;
        "net.ipv6.conf.all.accept_source_route" = 0;
        "net.ipv6.conf.default.accept_source_route" = 0;
      };

      # Obsolete/unused protocol & driver surface only. Compat-relevant
      # modules (thunderbolt docks, udf/hfsplus media, can, sctp, 802.15.4
      # lab radios) are deliberately NOT blacklisted here.
      blacklistedKernelModules = [
        "dccp"
        "rds"
        "tipc"
        "firewire_core"
        "firewire_ohci"
        "cramfs"
        "freevxfs"
        "jffs2"
        "vivid"
        "appletalk"
        "decnet"
        "ipx"
        "p8022"
        "psnap"
        "ax25"
        "x25"
        "rose"
        "netrom"
        "n_hdlc"
        "floppy"
        "n_gsm"
      ];

      loader.systemd-boot.editor = false;
      loader.systemd-boot.configurationLimit = 10;
    };

    security = lib.mkMerge [
      {
        protectKernelImage = true;
        forcePageTableIsolation = lib.mkIf (system == "x86_64-linux") true;
        apparmor.enable = true;

        sudo.wheelNeedsPassword = true;
        pam.services.sudo.failDelay.enable = true;
      }
      (lib.mkIf cfg.auditd {
        auditd.enable = true;
        audit.enable = true;
      })
    ];

    # mkDefault: an installer-preserved or explicitly configured root
    # password still wins; otherwise root stays locked, as in pwnbox.
    # (compose.nix already leaves the *account* password to the installer.)
    users.users.root.hashedPassword = lib.mkDefault "!";

    services = {
      journald = {
        forwardToSyslog = false;
        upload.enable = false;
        # 26.11: extraConfig is a no-op; settings.Journal is the real knob.
        settings.Journal = {
          Compress = "yes";
          RateLimitIntervalSec = "30s";
          RateLimitBurst = "10000";
        };
      };

      # Explicit pins (all default off today) so a future profile change
      # that turns these on fails review, not silently. mkDefault so an
      # explicit enable elsewhere still wins without a priority conflict.
      avahi.enable = lib.mkDefault false;
      printing.enable = lib.mkDefault false;
      geoclue2.enable = lib.mkDefault false;
      openssh.enable = lib.mkDefault false;

      # Privacy: no LLMNR/mDNS name leakage; DNSSEC stays at NixOS's
      # default (allow-downgrade) rather than pwnbox's off/plaintext-Quad9,
      # and no hardcoded fallback resolver is forced on learners.
      resolved = {
        enable = true;
        settings.Resolve = {
          LLMNR = false;
          MulticastDNS = false;
          Cache = true;
        };
      };

      chrony = {
        enable = true;
        enableNTS = true;
        servers = [
          "time.cloudflare.com"
          "nts.netnod.se"
          "ptbtime1.ptb.de"
          "ptbtime2.ptb.de"
        ];
      };
    };

    networking = {
      networkmanager.wifi.scanRandMacAddress = true;
      firewall = {
        allowPing = false;
        logRefusedConnections = true;
      };
    };

    systemd = {
      coredump.enable = false;
      tmpfiles.rules = [
        "x /tmp/.X11-unix"
        "x /tmp/.ICE-unix"
        "x /tmp/.XIM-unix"
        "x /tmp/.font-unix"
        "e /tmp 1777 root root 7d"
      ];
      timers.systemd-tmpfiles-clean.timerConfig = {
        OnBootSec = "15min";
        OnUnitActiveSec = "6h";
      };
    };

    nix = {
      settings = {
        # compose.nix owns trusted-users (@wheel); only tighten the
        # any-user default here. No blanket allowInsecurePredicate.
        allowed-users = [ "@wheel" ];
        auto-optimise-store = true;
      };
      gc = {
        automatic = true;
        dates = "weekly";
        # 30d, not pwnbox's 7d: cached lab/course images are expensive
        # to re-fetch on a training platform.
        options = "--delete-older-than 30d";
      };
    };
  };
}
