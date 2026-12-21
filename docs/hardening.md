# Installed-system hardening

`modules/hardening.nix` is a curated port of the hardening portions of
kernelstub's pwnbox flake (`Private-Flakes-main`), adapted to UmbraOS's
nixpkgs 26.11 / Niri / Limine setup — not a wholesale import. It applies
**only to installed systems** (`compose.nix`, non-live configs). The live
ISO (`umbra-live-*`) and lab microVM guests (`umbra-core-lab-*`,
`modules/virt/isolated-guest.nix`) are deliberately unchanged.

## What it enables by default (ours: `umbra.hardening.*`)

- Kernel params: `init_on_alloc/free`, `page_alloc.shuffle`, `slab_nomerge`,
  `randomize_kstack_offset`, `iommu.passthrough=0`, `amd_iommu=on` (x86_64),
  `debugfs=off` (`nohibernate` via `protectKernelImage`), plus AppArmor/PTI
  params added by their NixOS modules.
- Sysctls: `kptr_restrict=2`, `dmesg_restrict`, `perf_event_paranoid=3`,
  `yama.ptrace_scope=1`, `unprivileged_bpf_disabled=1`, `sysrq=0`,
  `kexec_load_disabled`, BPF JIT hardening, `fs.protected_*`,
  `suid_dumpable=0`, and the IPv4/IPv6 redirect/source-route/rp_filter/
  syncookies set. Core dumps are disabled.
- `security.auditd` + `security.audit` (on-disk `/var/log/audit`),
  AppArmor, `protectKernelImage`, PTI on x86_64, sudo password + failDelay,
  locked root password (`mkDefault "!"`).
- Firewall: ping off, refused-connection logging on (enable itself stays
  owned by `settings.networking.firewall` in `compose.nix`).
- systemd-resolved with LLMNR/mDNS off; chrony with NTS; NetworkManager
  randomises Wi-Fi scan MACs. No resolver is hardcoded.
- Nix: `allowed-users = [ "@wheel" ]`, auto-optimise-store, weekly GC
  (30-day retention for lab/course caches).
- Blacklists only obsolete modules (dccp, rds, tipc, firewire, appletalk,
  decnet, ipx, amateur-radio stack, floppy, …).

## What was deliberately *not* ported from pwnbox

- Volatile journal + 64M `/var/log` tmpfs (contradicts auditd; loses logs).
- `ip_forward=0` (breaks VM/lab routing — VM tooling owns forwarding here).
- `kernel.io_uring_disabled=2`, `lockKernelModules`, thunderbolt/udf/
  hfsplus/can/sctp blacklists (break legitimate lab and desktop workloads).
- `oops=panic`, `loglevel=0`/quiet boot (hide failures).
- Its desktop, bootloader, custom kernel, env-derived account,
  `allowInsecurePredicate = _: true`, anti-forensics machine-id/USBGuard,
  and the 14-day home-directory file deletion.

## Toggling

```nix
umbra.hardening.enable = false;   # whole baseline
umbra.hardening.auditd = false;   # audit subsystem only
```

Both default to `true` on installed systems.
