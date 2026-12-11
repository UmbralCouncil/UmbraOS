#!/usr/bin/env python3
"""Create the Note 0.0.4 ARM release using its architecture-neutral app files.

Electron 43.6.0 is downloaded from its upstream GitHub release and checked
against the upstream SHA-256. The x86 bundle supplies only Note's JS/assets.
"""

from pathlib import Path
import hashlib
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile

VERSION = "0.0.4"
ELECTRON_VERSION = "43.6.0"
ELECTRON_SHA256 = "e8b4ef7acdfb3f254463f832dded44c17cb8c65f790d0377e8c04f91bbeeb3a4"
ZIP_NAME = f"electron-v{ELECTRON_VERSION}-linux-arm64.zip"


def main():
    if len(sys.argv) not in (3, 4):
        raise SystemExit("Usage: compose-note-arm.py X86_BUNDLE ARM_BUNDLE [ELECTRON_ZIP]")
    x86, arm = map(Path, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="umbra-note-arm-") as temp_dir:
        temp = Path(temp_dir)
        if len(sys.argv) == 4:
            electron_zip = Path(sys.argv[3])
        else:
            subprocess.run(["gh", "release", "download", f"v{ELECTRON_VERSION}",
                            "--repo", "electron/electron", "--pattern", ZIP_NAME,
                            "--dir", str(temp)], check=True)
            electron_zip = temp / ZIP_NAME
        if hashlib.sha256(electron_zip.read_bytes()).hexdigest() != ELECTRON_SHA256:
            raise SystemExit("Electron ARM archive failed its pinned SHA-256")
        stage = temp / "stage"
        stage.mkdir()
        with x86.open("rb") as input_file:
            zstd = subprocess.Popen(["zstd", "-dc"], stdin=input_file, stdout=subprocess.PIPE)
            with tarfile.open(fileobj=zstd.stdout, mode="r|") as source:
                for member in source:
                    path = Path(member.name)
                    if path.is_absolute() or ".." in path.parts or member.issym() or member.islnk():
                        raise SystemExit(f"Unsafe Note archive member: {member.name}")
                    source.extract(member, stage, filter="data")
            if zstd.wait() != 0:
                raise SystemExit("Note x86 archive failed decompression")
        runtime = stage / "lib/umbra-note/electron"
        if (runtime / "version").read_text().strip() != ELECTRON_VERSION:
            raise SystemExit("Note x86 bundle expects a different Electron version")
        for path in runtime.rglob("*"):
            path.chmod(path.stat().st_mode | 0o200)
        shutil.rmtree(runtime)
        runtime.mkdir()
        with zipfile.ZipFile(electron_zip) as source:
            for member in source.infolist():
                path = Path(member.filename)
                if path.is_absolute() or ".." in path.parts:
                    raise SystemExit(f"Unsafe Electron archive member: {member.filename}")
                target = runtime / path
                if member.is_dir():
                    target.mkdir(parents=True, exist_ok=True)
                    continue
                target.parent.mkdir(parents=True, exist_ok=True)
                with source.open(member) as incoming, target.open("wb") as outgoing:
                    shutil.copyfileobj(incoming, outgoing)
                target.chmod((member.external_attr >> 16) & 0o777 or 0o644)
        elf_count = 0
        for path in stage.rglob("*"):
            if not path.is_file():
                continue
            with path.open("rb") as source:
                header = source.read(20)
            if header.startswith(b"\x7fELF"):
                elf_count += 1
                if len(header) < 20 or struct.unpack_from("<H", header, 18)[0] != 183:
                    raise SystemExit(f"Non-ARM native file in Note ARM bundle: {path}")
        if elf_count < 2:
            raise SystemExit("No Electron runtime found")
        provenance = stage / "share/umbra-note/BUILD-PROVENANCE.txt"
        provenance.parent.mkdir(parents=True, exist_ok=True)
        provenance.write_text(
            f"Umbra Note {VERSION} app assets from its x86 release bundle.\n"
            f"Electron {ELECTRON_VERSION} Linux ARM64 from electron/electron; SHA-256 {ELECTRON_SHA256}.\n"
        )
        arm.parent.mkdir(parents=True, exist_ok=True)
        with arm.open("wb") as output:
            tar = subprocess.Popen(["tar", "--sort=name", "--mtime=@1", "--owner=0",
                                    "--group=0", "--numeric-owner", "-C", str(stage),
                                    "-cf", "-", "."], stdout=subprocess.PIPE)
            zstd = subprocess.Popen(["zstd", "-19", "-T0"], stdin=tar.stdout, stdout=output)
            tar.stdout.close()
            if zstd.wait() != 0 or tar.wait() != 0:
                raise SystemExit("Note ARM packaging failed")
    print(arm)


if __name__ == "__main__":
    main()
