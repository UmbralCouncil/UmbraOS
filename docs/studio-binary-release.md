# Shipping proprietary Umbra Studio

UmbraOS does not import the private UmbraStudio source repository. It consumes
a source-free archive published with the public UmbraOS releases, while the
Umbra Core microVM remains reproducible from this repository.

## Produce the archive

Build the Electron release locally from the UmbraStudio checkout:

```sh
./tools/build-electron-release x86_64-linux
./tools/build-electron-release aarch64-linux
```

The second command builds the Rust backend for ARM and reuses the
architecture-neutral Electron UI. Each archive contains the native backend,
compiled UI, icon, and EULA. It contains no Classic interface. UmbraOS supplies
the Electron runtime and MicroVM runner. The release helper audits each archive
for required files, architecture, and source leaks.

## Publish and pin

Publish both archives and `.sha256` files to the public UmbraOS GitHub release
`studio-v<version>`. Set the corresponding version and SHA-256 SRI hash for each
architecture in `modules/studio/package.nix`. BEEFCAKE performs these steps
and verifies public downloads before changing the pins.

Build the persistent UmbraOS configuration and both live ISOs locally before
shipping them. The live ISO and installed system have distinct package sets.

The installed closure contains the compiled Studio application, its desktop
assets and EULA, plus the open Umbra Core guest runner. It does not contain the
private Studio repository or external courses.

The live ISO contains neither Studio nor the MicroVM/lab payloads. It provides
only the live desktop and Umbra Installer; the installer clones this repository
and builds the persistent configuration into the target system.

## Automated release: BEEFCAKE

`./tools/beefcake` locally builds and audits Umbra Studio, Umbra Note, and
Umbra GWD for x86_64 and aarch64 Linux. It publishes application archives and
checksums to their GitHub releases, verifies the public downloads, and updates
architecture-specific UmbraOS version and SHA-256 pins. It then builds both
UmbraOS ISOs and uploads each ISO with its checksum to SourceForge using
resumable rsync. The pair is built before either upload begins.

```sh
./tools/beefcake --version 0.3.0-preview.5 --note-version 0.0.4 \
  --gwd-version 0.4.0 --yes
```

Run from a clean source checkout for each app. `UMBRA_STUDIO_DIR`,
`UMBRA_NOTE_DIR`, and `UMBRA_GWD_DIR` can select separate worktrees. The
orchestrator verifies Studio and Note package versions rather than rewriting
source files. Existing audited archives are reused on restart. GWD's ARM
packager fetches the matching official Electron runtime, verifies its pinned
SHA-256, and rejects native files with the wrong architecture. Note 0.0.4 has
a matching ARM packager for its existing x86 release. Future Note releases
must use their own ARM Nix output until explicitly supported.

The ISO names include the architecture, such as
`UmbraOS-26.11-20261211-x86_64-linux.iso` and the corresponding
`aarch64-linux.iso`. If that pair exists locally, BEEFCAKE chooses the next
shared revision. A checkout lock prevents overlapping release runs. GitHub
application publication occurs before the ISO build, so a failed ISO does not
roll back an application release. `--skip-sourceforge` still builds both ISOs.
`--continue-sourceforge` resumes upload of the newest verified local ISO pair.
`--check-builders` only tests the build setup. Use `--jobs` and `--cores` to
limit local build pressure. `--proxy HOST:PORT` can route downloads and
SourceForge SSH through a CONNECT proxy.

The `--update` option commits and syncs app and UmbraOS worktrees after the
verified application pins. Use it only with clean release worktrees; the
normal mode leaves source changes available for review and a separate commit.

Run the orchestration regression tests without building or publishing:

```sh
python3 tools/test_beefcake.py
```

Use `./tools/beefcake --help` for path and account overrides. Run it as the
normal development user; the Nix daemon performs privileged builds.
