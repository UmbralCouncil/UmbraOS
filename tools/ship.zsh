#!/usr/bin/env zsh

X86_ONLY=0
ALL_DISTROS_PIBBLE=0
BUILD_ISO=0
prompt_commit() {
	local answer
	read -r "answer?Commit message for $1: "
	[[ -n "$answer" ]] || { print -u2 "Commit message cannot be empty"; return 1; }
	REPLY="$answer"
}
for arg in "$@"; do
	case "$arg" in
		--x86_64-only|--x86_64) X86_ONLY=1 ;;
		--all-distros-pibble|--all-distro-pibble) ALL_DISTROS_PIBBLE=1 ;;
		--iso) BUILD_ISO=1 ;;
		-h|--help)
			print "usage: ship.zsh [--x86_64-only] [--all-distros-pibble] [--iso]"
			print "  --all-distros-pibble  also build Pibble for Linux distro packages"
			print "                        (Debian, Fedora, Arch; x86_64 and aarch64)"
			print "  --iso                 after releasing/pinning, build the UmbraOS ISO(s)"
			print "                        and upload them (with .sha256) to SourceForge, like"
			print "                        tools/beefcake (x86_64 only with --x86_64-only;"
			print "                        honours UMBRA_OS_SERIES, SOURCEFORGE_USER,"
			print "                        SOURCEFORGE_PROJECT, SOURCEFORGE_FOLDER,"
			print "                        SOURCEFORGE_UPLOAD_ATTEMPTS (default 5),"
			print "                        SOURCEFORGE_UPLOAD_RETRY_DELAY, seconds (default 30))"
			exit 0
			;;
		*) print -u2 "Unknown option: $arg"; exit 2 ;;
	esac
done

pin_in_umbra() {
	# ADDITIONAL PIN STEP, pins the latest app releases in UmbraOS.
	local os_dir="$HOME/Projects/UmbraProject/UmbraOS"
	local helper="$os_dir/tools/beefcake-support.py"
	local studio_version note_version gwd_version pibble_version settings_version
	local studio_x86 studio_arm note_x86 note_arm gwd_x86 gwd_arm pibble_x86 pibble_arm settings_x86 settings_arm

	[[ -f "$helper" ]] || { print -u2 "UmbraOS Beefcake helper not found: $helper"; return 1; }
	command -v nix >/dev/null || { print -u2 "pin_in_umbra requires nix"; return 1; }
	command -v gh >/dev/null || { print -u2 "pin_in_umbra requires gh (and an authenticated GitHub CLI)"; return 1; }

	# Read the newest GitHub release tag and remove the app-specific tag prefix.
	latest_version() {
		local repository="$1" prefix="$2" tag
		tag=$(gh release list --repo "$repository" --limit 100 --json tagName,isDraft | \
			python3 -c 'import json, sys
prefix = sys.argv[1]
releases = json.load(sys.stdin)
for release in releases:
    tag = release["tagName"]
    if not release["isDraft"] and tag.startswith(prefix):
        print(tag)
        break
else:
    raise SystemExit(f"no release found with tag prefix {prefix!r}")' "$prefix") || return 1
		[[ "$tag" == "$prefix"* ]] || {
			print -u2 "Unexpected release tag for $repository: $tag"
			return 1
		}
		print -r -- "${tag#$prefix}"
	}

	# Prefetch the archive and return the SRI hash Nix expects in fetchurl.
	release_hash() {
		local url="$1" metadata
		metadata=$(nix store prefetch-file --json --hash-type sha256 "$url") || return 1
		python3 -c 'import json, sys; print(json.load(sys.stdin)["hash"])' <<< "$metadata"
	}

	print "Finding latest release versions..."
	# Studio archives are published as assets on UmbraOS releases; Note and GWD
	# releases are published in their respective application repositories.
	studio_version=$(latest_version UmbralCouncil/UmbraOS studio-v) || return 1
	note_version=$(latest_version UmbralCouncil/UmbraNote v) || return 1
	gwd_version=$(latest_version UmbralCouncil/UmbraGWD v) || return 1
	pibble_version=$(latest_version UmbralCouncil/pibble v) || return 1
	settings_version=$(latest_version UmbralCouncil/UmbraSettings v) || return 1
	print "UmbraStudio $studio_version"
	print "UmbraNote $note_version"
	print "UmbraGWD $gwd_version"
	print "Pibble $pibble_version"
	print "UmbraSettings $settings_version"

	print "Prefetching release archives and calculating hashes..."
	studio_x86=$(release_hash \
		"https://github.com/UmbralCouncil/UmbraOS/releases/download/studio-v${studio_version}/umbra-studio-x86_64-linux.tar.zst") || return 1
	note_x86=$(release_hash \
		"https://github.com/UmbralCouncil/UmbraNote/releases/download/v${note_version}/umbra-note-x86_64-linux.tar.zst") || return 1
	gwd_x86=$(release_hash \
		"https://github.com/UmbralCouncil/UmbraGWD/releases/download/v${gwd_version}/umbra-gwd-x86_64-linux.tar.zst") || return 1
	pibble_x86=$(release_hash \
		"https://github.com/UmbralCouncil/pibble/releases/download/v${pibble_version}/pibble-x86_64-linux.tar.zst") || return 1
	settings_x86=$(release_hash \
		"https://github.com/UmbralCouncil/UmbraSettings/releases/download/v${settings_version}/umbra-settings-x86_64-linux.tar.zst") || return 1
	if [[ "$X86_ONLY" == 0 ]]; then
		studio_arm=$(release_hash \
			"https://github.com/UmbralCouncil/UmbraOS/releases/download/studio-v${studio_version}/umbra-studio-aarch64-linux.tar.zst") || return 1
		note_arm=$(release_hash \
			"https://github.com/UmbralCouncil/UmbraNote/releases/download/v${note_version}/umbra-note-aarch64-linux.tar.zst") || return 1
		gwd_arm=$(release_hash \
			"https://github.com/UmbralCouncil/UmbraGWD/releases/download/v${gwd_version}/umbra-gwd-aarch64-linux.tar.zst") || return 1
		pibble_arm=$(release_hash \
			"https://github.com/UmbralCouncil/pibble/releases/download/v${pibble_version}/pibble-aarch64-linux.tar.zst") || return 1
		settings_arm=$(release_hash \
			"https://github.com/UmbralCouncil/UmbraSettings/releases/download/v${settings_version}/umbra-settings-aarch64-linux.tar.zst") || return 1
	fi

	local -a studio_pins=(x86_64-linux "$studio_x86")
	local -a note_pins=(x86_64-linux "$note_x86")
	local -a gwd_pins=(x86_64-linux "$gwd_x86")
	local -a pibble_pins=(x86_64-linux "$pibble_x86")
	local -a settings_pins=(x86_64-linux "$settings_x86")
	if [[ "$X86_ONLY" == 0 ]]; then
		studio_pins+=(aarch64-linux "$studio_arm")
		note_pins+=(aarch64-linux "$note_arm")
		gwd_pins+=(aarch64-linux "$gwd_arm")
		pibble_pins+=(aarch64-linux "$pibble_arm")
		settings_pins+=(aarch64-linux "$settings_arm")
	fi
	python3 "$helper" pin "$os_dir/modules/studio/package.nix" "$studio_version" "${studio_pins[@]}" || return 1
	python3 "$helper" pin "$os_dir/modules/note/package.nix" "$note_version" "${note_pins[@]}" || return 1
	python3 "$helper" pin "$os_dir/modules/gwd/package.nix" "$gwd_version" "${gwd_pins[@]}" || return 1
	python3 "$helper" pin "$os_dir/modules/pibble/package.nix" "$pibble_version" "${pibble_pins[@]}" || return 1
	python3 "$helper" pin "$os_dir/modules/UmbraSettings/package.nix" "$settings_version" "${settings_pins[@]}" || return 1

	cd "$os_dir" || return 1
	nix-instantiate --parse modules/studio/package.nix modules/note/package.nix modules/gwd/package.nix modules/pibble/package.nix modules/UmbraSettings/package.nix >/dev/null || return 1
	nix flake lock >/dev/null || return 1
	git add flake.nix flake.lock modules/studio/package.nix modules/note/package.nix modules/gwd/package.nix modules/pibble/package.nix modules/UmbraSettings/package.nix || return 1
	if git diff --cached --quiet; then
		print "UmbraOS app pins are already current; nothing to commit."
		return 0
	fi
	prompt_commit UmbraOS || return 1
	git commit -m "$REPLY" || return 1
	git push origin HEAD || return 1
	print "UmbraOS app pins committed and pushed."
}

umbra() {
	pin_in_umbra "$@"
}

# Build the UmbraOS ISO(s) from the (just-pinned) UmbraOS checkout and push
# them to SourceForge, mirroring the ISO section of UmbraOS/tools/beefcake:
# same `packages.<system>.iso` outputs, same `result-beefcake-release/` staging
# names (`UmbraOS-<series>-<YYYYMMDD>[vN]-<system>.iso` + .sha256), and the same
# rsync upload to frs.sourceforge.net. Beefcake's app publishing, pinning, VM
# test, and Nix-daemon proxy drop-in are not repeated here: ship.zsh has
# already released the apps and pinned them above.
build_and_upload_iso() {
	local os_dir="$HOME/Projects/UmbraProject/UmbraOS"
	local release_dir="$os_dir/result-beefcake-release"
	local os_series="${UMBRA_OS_SERIES:-26.11}"
	local sf_user="${SOURCEFORGE_USER:-taptsecd}"
	local sf_project="${SOURCEFORGE_PROJECT:-umbraos}"
	local sf_folder="${SOURCEFORGE_FOLDER:-}"
	local system candidate legacy_candidate collision=0 revision=1 revision_suffix=""
	local date_stamp base_name iso_result iso_name published built_iso rc
	local proxy="${https_proxy:-${http_proxy:-${HTTPS_PROXY:-${HTTP_PROXY:-}}}}"
	local proxy_dir="" rsync_rsh=ssh remote_dir
	local -a systems=(x86_64-linux)
	local -a sourceforge_assets=()
	local -a built_isos=()
	local upload_attempt=1 upload_attempts="${SOURCEFORGE_UPLOAD_ATTEMPTS:-5}" retry_delay="${SOURCEFORGE_UPLOAD_RETRY_DELAY:-30}"
	local -A published_isos=()
	local -A iso_hashes=()
	local -a nix_options=(--max-jobs "${UMBRA_BUILD_JOBS:-auto}" --cores "${UMBRA_BUILD_CORES:-0}" --option builders-use-substitutes true)

	[[ "$X86_ONLY" == 0 ]] && systems+=(aarch64-linux)
	[[ -n "${UMBRA_BUILDERS:-}" ]] && nix_options+=(--builders "$UMBRA_BUILDERS")

	[[ "$os_series" =~ ^[0-9]+\.[0-9]+$ ]] || { print -u2 "unsafe UmbraOS series: $os_series"; return 1; }
	[[ "$sf_user" =~ ^[A-Za-z0-9._-]+$ ]] || { print -u2 "unsafe SourceForge username"; return 1; }
	[[ "$sf_project" =~ ^[A-Za-z0-9._/-]+$ && "$sf_project" != *".."* ]] || { print -u2 "unsafe SourceForge project path"; return 1; }
	sf_folder="${sf_folder#/}"
	sf_folder="${sf_folder%/}"
	[[ -z "$sf_folder" || ( "$sf_folder" =~ ^[A-Za-z0-9._/-]+$ && "$sf_folder" != *".."* ) ]] || { print -u2 "unsafe SourceForge folder"; return 1; }

	# SourceForge's FRS host drops connections pre-banner under rate
	# limiting, frequently right after a long build. The upload below
	# retries with exponential backoff (capped); rsync --partial
	# --append-verify makes each retry resume instead of restarting.
	[[ "$upload_attempts" == <-> && "$upload_attempts" -ge 1 ]] || upload_attempts=5
	[[ "$retry_delay" == <-> && "$retry_delay" -ge 1 ]] || retry_delay=30

	for system in nix rsync ssh sha256sum ln date python3; do
		command -v "$system" >/dev/null || { print -u2 "build_and_upload_iso requires: $system"; return 1; }
	done
	[[ -d "$os_dir" ]] || { print -u2 "UmbraOS checkout not found: $os_dir"; return 1; }

	# Same proxy handling as beefcake for the upload itself: inherit
	# http(s)_proxy and tunnel SourceForge SSH through it with nc.
	if [[ -n "$proxy" ]]; then
		command -v nc >/dev/null || { print -u2 "nc is required for a proxied SourceForge upload"; return 1; }
		proxy=$(python3 "$os_dir/tools/beefcake-support.py" proxy-endpoint "$proxy") || return 1
		proxy_dir=$(mktemp -d) || return 1
		print "#!/usr/bin/env bash" "exec ssh -o 'ProxyCommand=nc -X connect -x $proxy %h %p' \"\$@\"" > "$proxy_dir/ssh-via-proxy" || { rm -rf -- "$proxy_dir"; return 1; }
		chmod 700 "$proxy_dir/ssh-via-proxy" || { rm -rf -- "$proxy_dir"; return 1; }
		rsync_rsh="$proxy_dir/ssh-via-proxy"
	fi

	mkdir -p -- "$release_dir" || { [[ -z "$proxy_dir" ]] || rm -rf -- "$proxy_dir"; return 1; }
	date_stamp=$(date +%Y%m%d)
	base_name="UmbraOS-$os_series-$date_stamp"
	while :; do
		revision_suffix=""
		(( revision == 1 )) || revision_suffix="v$revision"
		collision=0
		for system in "${systems[@]}"; do
			candidate="$release_dir/$base_name$revision_suffix-$system.iso"
			legacy_candidate="$os_dir/$base_name$revision_suffix-$system.iso"
			if [[ -e "$candidate" || -L "$candidate" || -e "$candidate.sha256" || -e "$legacy_candidate" || -e "$legacy_candidate.sha256" ]]; then
				collision=1
			fi
		done
		(( collision )) || break
		(( revision += 1 ))
	done

	for system in "${systems[@]}"; do
		print "Building the UmbraOS ISO ($system)"
		iso_result="$os_dir/result-beefcake-iso-$system"
		nix --extra-experimental-features 'nix-command flakes' build "${nix_options[@]}" "$os_dir#packages.$system.iso" -o "$iso_result" || { [[ -z "$proxy_dir" ]] || rm -rf -- "$proxy_dir"; return 1; }
		built_isos=( "$iso_result"/iso/*.iso(N) )
		if (( ${#built_isos} != 1 )); then
			print -u2 "expected one ISO under $iso_result/iso, found ${#built_isos}"
			[[ -z "$proxy_dir" ]] || rm -rf -- "$proxy_dir"
			return 1
		fi
		built_iso="${built_isos[1]}"
		iso_name="$base_name$revision_suffix-$system.iso"
		published="$release_dir/$iso_name"
		published_isos[$system]="$published"
		ln -s -- "../${iso_result:t}/iso/${built_iso:t}" "$published" || { [[ -z "$proxy_dir" ]] || rm -rf -- "$proxy_dir"; return 1; }
		iso_hashes[$system]=$(nix hash file --type sha256 --sri "$published") || { [[ -z "$proxy_dir" ]] || rm -rf -- "$proxy_dir"; return 1; }
		(cd -- "$release_dir" && sha256sum "$iso_name" > "$iso_name.sha256") || { [[ -z "$proxy_dir" ]] || rm -rf -- "$proxy_dir"; return 1; }
		sourceforge_assets+=("$published" "$published.sha256")
		print "ISO ($system): $published"
		print "ISO ($system) SRI: ${iso_hashes[$system]}"
	done

	remote_dir="/home/frs/project/$sf_project"
	[[ -z "$sf_folder" ]] || remote_dir="$remote_dir/$sf_folder"
	print "Uploading ISO(s) and checksums to SourceForge: $sf_user@frs.sourceforge.net:$remote_dir/"
	while (( upload_attempt <= upload_attempts )); do
		RSYNC_RSH="$rsync_rsh" rsync \
			--archive --copy-links --human-readable --info=progress2 --partial --append-verify \
			"${sourceforge_assets[@]}" "$sf_user@frs.sourceforge.net:$remote_dir/"
		rc=$?
		(( rc == 0 )) && break
		if (( upload_attempt == upload_attempts )); then
			print -u2 "SourceForge upload failed after $upload_attempts attempt(s) (rsync rc=$rc)"
			break
		fi
		print -u2 "SourceForge upload attempt $upload_attempt/$upload_attempts failed (rsync rc=$rc); retrying in ${retry_delay}s..."
		sleep "$retry_delay"
		(( upload_attempt++ ))
		retry_delay=$(( retry_delay * 2 ))
		(( retry_delay > 600 )) && retry_delay=600
	done
	[[ -z "$proxy_dir" ]] || rm -rf -- "$proxy_dir"
	(( rc == 0 )) || return 1
	print "SourceForge transfer complete."
	for system in "${systems[@]}"; do
		print "UmbraOS ISO: ${published_isos[$system]}"
		print "UmbraOS SRI: ${iso_hashes[$system]}"
	done
}

latest_semver() {
	local repo="$1" tag
	# Step 2 reads the *remote* released version: refresh tags first
	# (pruning locally-cached tags deleted on the remote), so a stale
	# clone can never re-release an existing version or miss one.
	git -C "$repo" fetch --tags --prune origin >/dev/null 2>&1 || return 1
	tag=$(git -C "$repo" tag --list | sed -nE 's/^(v|studio-v)?([0-9]+\.[0-9]+\.[0-9]+)$/\2/p' | sort -V | tail -1)
	print -r -- "${tag:-0.0.0}"
}

increment_patch() {
	local version="$1" major minor patch
	IFS=. read -r major minor patch <<< "$version"
	[[ "$major" == <-> && "$minor" == <-> && "$patch" == <-> ]] || return 1
	print -r -- "$major.$minor.$((patch + 1))"
}

set_release_version() {
	local app="$1" repo="$2" version="$3"
	python3 - "$app" "$repo" "$version" <<'PY'
import json
import re
import sys
from pathlib import Path

app, root, version = sys.argv[1], Path(sys.argv[2]), sys.argv[3]

def replace(path, pattern, replacement):
    source = path.read_text()
    result, count = re.subn(pattern, replacement, source, count=1, flags=re.MULTILINE)
    if count != 1:
        raise SystemExit(f"Could not update version in {path}")
    path.write_text(result)

def package_json(path):
    data = json.loads(path.read_text())
    data["version"] = version
    path.write_text(json.dumps(data, indent=2) + "\n")

def package_lock(path):
    data = json.loads(path.read_text())
    data["version"] = version
    data["packages"][""]["version"] = version
    path.write_text(json.dumps(data, indent=2) + "\n")

def cargo_lock(path, package):
    source = path.read_text()
    pattern = rf'(^name = "{re.escape(package)}"\nversion = ")[^"]+("$)'
    result, count = re.subn(pattern, rf'\g<1>{version}\g<2>', source, count=1, flags=re.MULTILINE)
    if count != 1:
        raise SystemExit(f"Could not update {package} in {path}")
    path.write_text(result)

if app == "UmbraStudio":
    replace(root / "flake.nix", r'(^\s*version = ")[^"]+(";)', rf'\g<1>{version}\g<2>')
    replace(root / "crates/umbra-gui/Cargo.toml", r'(^version = ")[^"]+("$)', rf'\g<1>{version}\g<2>')
    cargo_lock(root / "Cargo.lock", "umbra-studio-native")
elif app == "UmbraNote":
    replace(root / "flake.nix", r'(^\s*version = ")[^"]+(";)', rf'\g<1>{version}\g<2>')
    package_json(root / "package.json")
    package_lock(root / "package-lock.json")
elif app == "UmbraGWD":
    package_json(root / "package.json")
    package_lock(root / "package-lock.json")
    replace(root / "packaging/package.nix", r'(^\s*version = ")[^"]+(";)', rf'\g<1>{version}\g<2>')
    # Older releases embedded the version in a portable bundle derivation;
    # update it when present, while current package versions live above.
    flake = root / "flake.nix"
    source = flake.read_text()
    result, count = re.subn(
        r'("umbra-gwd-)[0-9]+\.[0-9]+\.[0-9]+(-\$\{system\}\.tar\.zst")',
        rf'\g<1>{version}\g<2>', source, count=1, flags=re.MULTILINE)
    if count:
        flake.write_text(result)
elif app == "UmbraSettings":
    replace(root / "Cargo.toml", r'(^version = ")[^"]+("$)', rf'\g<1>{version}\g<2>')
    cargo_lock(root / "Cargo.lock", "umbra-settings")
    replace(root / "default.nix", r'(^\s*version = ")[^"]+(";)', rf'\g<1>{version}\g<2>')
elif app == "Pibble":
    replace(root / "Cargo.toml", r'(^version = ")[^"]+("$)', rf'\g<1>{version}\g<2>')
    cargo_lock(root / "Cargo.lock", "pibble")
    replace(root / "flake.nix", r'(^\s*version = ")[^"]+(";)', rf'\g<1>{version}\g<2>')
    replace(root / "packaging/PKGBUILD", r'(^pkgver=)[^\n]+$', rf'\g<1>{version}')
    replace(root / "packaging/rpm/pibble.spec", r'(^%global cargo_version )[^\n]+$', rf'\g<1>{version}')
    replace(root / "packaging/rpm/pibble.spec", r'(^Version:\s*)[^\n]+$', rf'\g<1>{version}')
PY
}

# True if the repo has changes a parent-repo release would actually contain.
# A gitlink (submodule/embedded repo) whose recorded pointer still matches
# its HEAD is dirty-inside but unchanged-from-here: its internal edits are
# not captured by `git add -A` in the parent, so treating it as a change
# made ship cut a fresh release on every run forever. Removed legacy gitlinks
# should be staged as ordinary parent-repository deletions.
has_releasable_changes() {
	local app="$1" repo="$2" line changed_path mode recorded head committed dirty
	dirty=$(git -C "$repo" status --porcelain --untracked-files=normal) || return 2
	while IFS= read -r line; do
		[[ -n "$line" ]] || continue
		changed_path="${line[4,-1]}"
		changed_path="${changed_path##* -> }"
		mode=$(git -C "$repo" ls-files -s -- "$changed_path" 2>/dev/null | awk 'NR==1{print $1}')
		if [[ -z "$mode" && -e "$repo/$changed_path/.git" ]]; then
			print "$app: ignoring untracked nested Git repository $changed_path"
			continue
		fi
		if [[ "$mode" == "160000" ]]; then
			recorded=$(git -C "$repo" ls-files -s -- "$changed_path" | awk 'NR==1{print $2}')
			head=$(git -C "$repo/$changed_path" rev-parse HEAD 2>/dev/null)
			# Ignore only when neither the staged pointer nor the
			# submodule's own HEAD has moved from the parent's last
			# commit: pure internal dirt cannot ship in a parent release.
			committed=$(git -C "$repo" rev-parse "HEAD:$changed_path" 2>/dev/null)
			if [[ -n "$head" && "$recorded" == "$committed" && "$head" == "$committed" ]]; then
				print "$app: ignoring $changed_path - gitlink pointer unchanged; uncommitted changes inside it cannot ship in a parent release (commit inside $changed_path, then stage the pointer)"
				continue
			fi
		fi
		return 0
	done <<< "$dirty"
	return 1
}

# Stage ordinary tracked changes and untracked files, but never absorb a
# nested Git checkout as an embedded repository in the parent project.
stage_release_changes() {
	python3 - "$1" <<'PY'
import os
import subprocess
import sys
from pathlib import Path

repo = Path(sys.argv[1])
def git(*args):
    return subprocess.run(["git", "-C", str(repo), *args], check=True)

git("add", "-u")
untracked = subprocess.check_output([
    "git", "-C", str(repo), "ls-files", "--others", "--exclude-standard",
    "--directory", "-z",
])
for raw_path in untracked.split(b"\0"):
    if not raw_path:
        continue
    rel = os.fsdecode(raw_path).rstrip("/")
    if (repo / rel / ".git").exists():
        print(f"Skipping nested Git repository: {rel}")
        continue
    git("add", "-A", "--", rel)
PY
}

ship_app() {
	local app="$1" repo="$2" tag_prefix="$3" version_file="$4" tagged version message arch tag rc
	has_releasable_changes "$app" "$repo"; rc=$?
	if (( rc == 1 )); then
		print "$app: no releasable changes; skipping"
		return 2
	elif (( rc != 0 )); then
		print -u2 "$app: failed to inspect local changes"
		return 1
	fi
	[[ -z "$(git -C "$repo" ls-files -u)" ]] || { print -u2 "$app has unresolved conflicts"; return 1; }
	tagged=$(latest_semver "$repo") || { print -u2 "$app: failed to fetch remote tags"; return 1; }
	# The release version is always the last remote tag, patch-bumped.
	# Manual working-tree bumps are overwritten; aborted runs are
	# idempotent because they leave the files at exactly this version,
	# which the next run recomputes identically from the unchanged tag.
	version=$(increment_patch "$tagged") || { print -u2 "$app: invalid version"; return 1; }
	print "$app: releasing $version"
	prompt_commit "$app" || return 1
	message="$REPLY"
	set_release_version "$app" "$repo" "$version" || return 1
	if [[ "$app" == Pibble ]]; then
		local -a pibble_targets=(nix-x86_64)
		local -a pibble_pids pibble_labels
		local pibble_target pibble_pid pibble_failed=0
		[[ "$X86_ONLY" == 0 ]] && pibble_targets+=(nix-aarch64)
		for pibble_target in "${pibble_targets[@]}"; do
			(cd "$repo" && ./packaging/build-all.sh "$pibble_target") &
			pibble_pids+=($!)
			pibble_labels+=("$pibble_target")
		done
		if [[ "$ALL_DISTROS_PIBBLE" == 1 ]]; then
			# Debian containers share the source tree's Cargo target directory.
			local -a debian_targets=(debian-amd64)
			[[ "$X86_ONLY" == 0 ]] && debian_targets+=(debian-arm64)
			(cd "$repo" && ./packaging/build-all.sh "${debian_targets[@]}") &
			pibble_pids+=($!)
			pibble_labels+=("${(j:, :)debian_targets}")
			# Fedora and Arch both create dist/pibble-$version.tar.gz, so
			# keep their builds in one job while the other targets run.
			local -a archive_targets=(fedora-amd64 arch-amd64)
			[[ "$X86_ONLY" == 0 ]] && archive_targets+=(fedora-arm64 arch-arm64)
			(cd "$repo" && ./packaging/build-all.sh "${archive_targets[@]}") &
			pibble_pids+=($!)
			pibble_labels+=("${(j:, :)archive_targets}")
		fi
		for (( pibble_target = 1; pibble_target <= ${#pibble_pids}; pibble_target++ )); do
			pibble_pid=${pibble_pids[pibble_target]}
			if ! wait "$pibble_pid"; then
				print -u2 "Pibble build failed: ${pibble_labels[pibble_target]}"
				pibble_failed=1
			fi
		done
		(( pibble_failed == 0 )) || return 1
	else
		(cd "$repo" && nix build .#packages.x86_64-linux.default) || return 1
		if [[ "$X86_ONLY" == 0 ]]; then (cd "$repo" && nix build .#packages.aarch64-linux.default) || return 1; fi
	fi
	local -a assets
	local asset_dir="$repo/dist/release-assets"
	mkdir -p "$asset_dir" || return 1
	if [[ "$app" == Pibble ]]; then
		tar --zstd -cf "$asset_dir/pibble-x86_64-linux.tar.zst" -C "$repo/dist/nix-x86_64" bin || return 1
		assets+=("$asset_dir/pibble-x86_64-linux.tar.zst")
		if [[ "$X86_ONLY" == 0 ]]; then
			tar --zstd -cf "$asset_dir/pibble-aarch64-linux.tar.zst" -C "$repo/dist/nix-aarch64" bin || return 1
			assets+=("$asset_dir/pibble-aarch64-linux.tar.zst")
		fi
		if [[ "$ALL_DISTROS_PIBBLE" == 1 ]]; then
			local -a deb_x86=( "$repo"/dist/debian/pibble_${version}_amd64.deb(N) )
			local -a rpm_x86=( "$repo"/dist/fedora/pibble-${version}-*.x86_64.rpm(N) )
			local -a pkg_x86=( "$repo"/dist/arch/pibble-${version}-*-x86_64.pkg.tar.*(N) )
			if (( ${#deb_x86} != 1 || ${#rpm_x86} != 1 || ${#pkg_x86} != 1 )); then
				print -u2 "Pibble $version x86_64 distro artifacts missing or ambiguous"
				return 1
			fi
			assets+=("${deb_x86[@]}" "${rpm_x86[@]}" "${pkg_x86[@]}")
			if [[ "$X86_ONLY" == 0 ]]; then
				local -a deb_arm=( "$repo"/dist/debian/pibble_${version}_arm64.deb(N) )
				local -a rpm_arm=( "$repo"/dist/fedora/pibble-${version}-*.aarch64.rpm(N) )
				local -a pkg_arm=( "$repo"/dist/arch/pibble-${version}-*-aarch64.pkg.tar.*(N) )
				if (( ${#deb_arm} != 1 || ${#rpm_arm} != 1 || ${#pkg_arm} != 1 )); then
					print -u2 "Pibble $version aarch64 distro artifacts missing or ambiguous"
					return 1
				fi
				assets+=("${deb_arm[@]}" "${rpm_arm[@]}" "${pkg_arm[@]}")
			fi
		fi
	else
		local base_name
		case "$app" in
			UmbraStudio) base_name=umbra-studio ;;
			UmbraNote) base_name=umbra-note ;;
			UmbraGWD) base_name=umbra-gwd ;;
			UmbraSettings) base_name=umbra-settings ;;
		esac
		local -a arches=(x86_64-linux)
		[[ "$X86_ONLY" == 0 ]] && arches+=(aarch64-linux)
		for arch in "${arches[@]}"; do
			if [[ "$app" == UmbraGWD || "$app" == UmbraNote || "$app" == UmbraStudio ]]; then
				# These flakes split app (default) from the self-contained
				# release bundle; the default's launcher references the
				# producer's store and must never ship as-is.
				(cd "$repo" && nix build ".#packages.$arch.release-bundle" --out-link "result-$arch") || return 1
				local staged_asset
				staged_asset=$(mktemp "$asset_dir/.release-XXXXXXXX.tar.zst") || return 1
				cp -L "$repo/result-$arch" "$staged_asset" || return 1
				chmod u+w "$staged_asset" || return 1
				mv -f "$staged_asset" "$asset_dir/$base_name-$arch.tar.zst" || return 1
			else
				(cd "$repo" && nix build ".#packages.$arch.default" --out-link "result-$arch") || return 1
				tar --zstd -cf "$asset_dir/$base_name-$arch.tar.zst" -C "$repo/result-$arch" . || return 1
			fi
			assets+=("$asset_dir/$base_name-$arch.tar.zst")
		done
	fi
	stage_release_changes "$repo" || return 1
	(cd "$repo" && git commit -m "$message" && git push origin HEAD) || return 1
	commit_hash=$(git -C "$repo" rev-parse HEAD) || return 1
	tag="${tag_prefix}${version}"
	(cd "$repo" && git tag -a "$tag" "$commit_hash" -m "Release $version" && git push origin "$tag") || return 1
	local release_repo="UmbralCouncil/$app"
	[[ "$app" == UmbraStudio ]] && release_repo=UmbralCouncil/UmbraOS && tag="studio-v$version"
	gh release create "$tag" --repo "$release_repo" --title "$app $version" --generate-notes "${assets[@]}" || return 1
	print "$app: released $tag"
	return 0
}

released=0
for spec in 'UmbraStudio:UmbraStudio::crates/umbra-gui/Cargo.toml' 'UmbraNote:UmbraNote:v:package.json' 'UmbraGWD:UmbraGWD:v:package.json' 'Pibble:../pibble:v:Cargo.toml' 'UmbraSettings:UmbraSettings:v:Cargo.toml'; do
	local_app="${spec%%:*}"
	rest="${spec#*:}"
	local_dir="${rest%%:*}"
	rest="${rest#*:}"
	local_prefix="${rest%%:*}"
	local_file="${rest#*:}"
	ship_app "$local_app" "$HOME/Projects/UmbraProject/$local_dir" "$local_prefix" "$local_file"
	case $? in
		0) released=1 ;;
		2) ;;
		*) exit 1 ;;
	esac
done
if [[ "$released" == 1 ]]; then
	umbra || exit $?
else
	print 'No app changes; no versions or pins updated.'
fi
if [[ "$BUILD_ISO" == 1 ]]; then
	build_and_upload_iso || exit $?
fi
