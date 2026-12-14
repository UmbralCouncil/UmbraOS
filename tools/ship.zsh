#!/usr/bin/env zsh

X86_ONLY=0
ALL_DISTROS_PIBBLE=0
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
		-h|--help)
			print "usage: ship.zsh [--x86_64-only] [--all-distros-pibble]"
			print "  --all-distros-pibble  also build Pibble for every distro/arch"
			print "                        (Linux distros plus Windows/macOS x amd64+arm64)"
			print "                        and publish them as GitHub release assets"
			exit 0
			;;
		*) print -u2 "Unknown option: $arg"; exit 2 ;;
	esac
done

pin_in_umbra() {
	# ADDITIONAL PIN STEP, pins the latest app releases in UmbraOS.
	local os_dir="$HOME/Projects/UmbraProject/UmbraOS"
	local helper="$os_dir/tools/beefcake-support.py"
	local studio_version note_version gwd_version pibble_version
	local studio_x86 studio_arm note_x86 note_arm gwd_x86 gwd_arm pibble_x86 pibble_arm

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
	print "UmbraStudio $studio_version"
	print "UmbraNote $note_version"
	print "UmbraGWD $gwd_version"
	print "Pibble $pibble_version"

	print "Prefetching release archives and calculating hashes..."
	studio_x86=$(release_hash \
		"https://github.com/UmbralCouncil/UmbraOS/releases/download/studio-v${studio_version}/umbra-studio-x86_64-linux.tar.zst") || return 1
	note_x86=$(release_hash \
		"https://github.com/UmbralCouncil/UmbraNote/releases/download/v${note_version}/umbra-note-x86_64-linux.tar.zst") || return 1
	gwd_x86=$(release_hash \
		"https://github.com/UmbralCouncil/UmbraGWD/releases/download/v${gwd_version}/umbra-gwd-x86_64-linux.tar.zst") || return 1
	pibble_x86=$(release_hash \
		"https://github.com/UmbralCouncil/pibble/releases/download/v${pibble_version}/pibble-x86_64-linux.tar.zst") || return 1
	if [[ "$X86_ONLY" == 0 ]]; then
		studio_arm=$(release_hash \
			"https://github.com/UmbralCouncil/UmbraOS/releases/download/studio-v${studio_version}/umbra-studio-aarch64-linux.tar.zst") || return 1
		note_arm=$(release_hash \
			"https://github.com/UmbralCouncil/UmbraNote/releases/download/v${note_version}/umbra-note-aarch64-linux.tar.zst") || return 1
		gwd_arm=$(release_hash \
			"https://github.com/UmbralCouncil/UmbraGWD/releases/download/v${gwd_version}/umbra-gwd-aarch64-linux.tar.zst") || return 1
		pibble_arm=$(release_hash \
			"https://github.com/UmbralCouncil/pibble/releases/download/v${pibble_version}/pibble-aarch64-linux.tar.zst") || return 1
	fi

	local -a studio_pins=(x86_64-linux "$studio_x86")
	local -a note_pins=(x86_64-linux "$note_x86")
	local -a gwd_pins=(x86_64-linux "$gwd_x86")
	local -a pibble_pins=(x86_64-linux "$pibble_x86")
	if [[ "$X86_ONLY" == 0 ]]; then
		studio_pins+=(aarch64-linux "$studio_arm")
		note_pins+=(aarch64-linux "$note_arm")
		gwd_pins+=(aarch64-linux "$gwd_arm")
		pibble_pins+=(aarch64-linux "$pibble_arm")
	fi
	python3 "$helper" pin "$os_dir/modules/studio/package.nix" "$studio_version" "${studio_pins[@]}" || return 1
	python3 "$helper" pin "$os_dir/modules/note/package.nix" "$note_version" "${note_pins[@]}" || return 1
	python3 "$helper" pin "$os_dir/modules/gwd/package.nix" "$gwd_version" "${gwd_pins[@]}" || return 1
	python3 "$helper" pin "$os_dir/modules/pibble/package.nix" "$pibble_version" "${pibble_pins[@]}" || return 1

	cd "$os_dir" || return 1
	nix-instantiate --parse modules/studio/package.nix modules/note/package.nix modules/gwd/package.nix modules/pibble/package.nix >/dev/null || return 1
	nix flake lock >/dev/null || return 1
	git add flake.nix flake.lock modules/studio/package.nix modules/note/package.nix modules/gwd/package.nix modules/pibble/package.nix || return 1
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
    package_json(root / "desktop/package.json")
    package_lock(root / "desktop/package-lock.json")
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
		(cd "$repo" && ./packaging/build-all.sh nix-x86_64) || return 1
		if [[ "$X86_ONLY" == 0 ]]; then (cd "$repo" && ./packaging/build-all.sh nix-aarch64) || return 1; fi
		if [[ "$ALL_DISTROS_PIBBLE" == 1 ]]; then
			(cd "$repo" && ./packaging/build-all.sh debian-amd64 fedora-amd64 arch-amd64) || return 1
			if [[ "$X86_ONLY" == 0 ]]; then (cd "$repo" && ./packaging/build-all.sh debian-arm64 fedora-arm64 arch-arm64) || return 1; fi
			# Portable targets require an appropriate Rust linker/toolchain on the
			# release host (or a preconfigured cross-compilation environment).
			(cd "$repo" && ./packaging/build-all.sh windows-x86_64 macos-x86_64) || return 1
			if [[ "$X86_ONLY" == 0 ]]; then (cd "$repo" && ./packaging/build-all.sh windows-aarch64 macos-aarch64) || return 1; fi
		fi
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
			for portable in windows-x86_64 windows-aarch64 macos-x86_64 macos-aarch64; do
				local portable_file="$repo/dist/portable/$portable/pibble"
				[[ "$portable" == windows-* ]] && portable_file+=".exe"
				[[ -f "$portable_file" ]] || { print -u2 "Pibble $portable artifact missing"; return 1; }
				assets+=("$portable_file")
			done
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
		esac
		local -a arches=(x86_64-linux)
		[[ "$X86_ONLY" == 0 ]] && arches+=(aarch64-linux)
		for arch in "${arches[@]}"; do
			if [[ "$app" == UmbraGWD || "$app" == UmbraNote || "$app" == UmbraStudio ]]; then
				# These flakes split app (default) from the self-contained
				# release bundle; the default's launcher references the
				# producer's store and must never ship as-is.
				(cd "$repo" && nix build ".#packages.$arch.release-bundle" --out-link "result-$arch") || return 1
				cp -L "$repo/result-$arch" "$asset_dir/$base_name-$arch.tar.zst" || return 1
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
for spec in 'UmbraStudio:UmbraStudio::crates/umbra-gui/Cargo.toml' 'UmbraNote:UmbraNote:v:package.json' 'UmbraGWD:UmbraGWD:v:package.json' 'Pibble:../pibble:v:Cargo.toml'; do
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
