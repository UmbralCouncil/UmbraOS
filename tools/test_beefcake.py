#!/usr/bin/env python3
"""Release pin and archive regression checks for the current Beefcake workflow."""

import importlib.util
import io
from pathlib import Path
import struct
import subprocess
import tarfile
import tempfile
import unittest

HELPER = Path(__file__).with_name("beefcake-support.py")
spec = importlib.util.spec_from_file_location("beefcake_support", HELPER)
support = importlib.util.module_from_spec(spec)
spec.loader.exec_module(support)


def elf(machine):
    header = bytearray(64)
    header[:6] = b"\x7fELF\x02\x01"
    struct.pack_into("<H", header, 18, machine)
    return bytes(header)


def archive(path, entries):
    with tempfile.NamedTemporaryFile() as raw:
        with tarfile.open(fileobj=raw, mode="w") as tar:
            for name, content, mode in entries:
                info = tarfile.TarInfo(name)
                info.size = len(content)
                info.mode = mode
                tar.addfile(info, io.BytesIO(content))
        raw.flush()
        with path.open("wb") as output:
            subprocess.run(["zstd", "-q", "-c", raw.name], stdout=output, check=True)


class PinTests(unittest.TestCase):
    def test_preview_studio_and_both_architectures(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "package.nix"
            path.write_text('''
            x86_64-linux = { version = "0.2.4"; hash = lib.fakeHash; electron = false; };
            aarch64-linux = { version = "0.2.4"; hash = lib.fakeHash; electron = false; };
            ''')
            digest = "sha256-" + "A" * 43 + "="
            support.pin(path, "0.3.0-preview.5", {
                "x86_64-linux": digest,
                "aarch64-linux": digest,
            })
            text = path.read_text()
            self.assertEqual(text.count('version = "0.3.0-preview.5"'), 2)
            self.assertEqual(text.count(f'hash = "{digest}"'), 2)
            self.assertEqual(text.count("electron = false"), 2)

    def test_bad_hash_preserves_file(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "package.nix"
            original = 'x86_64-linux = { version = "0.0.1"; hash = lib.fakeHash; };'
            path.write_text(original)
            with self.assertRaises(ValueError):
                support.pin(path, "0.0.2", {"x86_64-linux": "sha256-nope"})
            self.assertEqual(path.read_text(), original)

    def test_unknown_system_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "package.nix"
            path.write_text("")
            with self.assertRaises(ValueError):
                support.pin(path, "0.0.4", {"riscv64-linux": "sha256-" + "A" * 43 + "="})


class ArchiveTests(unittest.TestCase):
    def test_studio_arm_bundle(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "studio.tar.zst"
            archive(path, [
                ("libexec/umbra-studio-native", elf(183), 0o755),
                ("share/umbra-studio/app/package.json", b'{"version":"0.3.0-preview.5"}', 0o644),
                ("share/umbra-studio/app/dist-electron/main.cjs", b"", 0o644),
                ("share/licenses/umbra-studio/EULA.md", b"EULA", 0o644),
            ])
            support.audit_electron(path, "aarch64-linux", "studio", "0.3.0-preview.5")
            with self.assertRaisesRegex(ValueError, "wrong architecture"):
                support.audit_electron(path, "x86_64-linux", "studio")
            with self.assertRaisesRegex(ValueError, "bundle version"):
                support.audit_electron(path, "aarch64-linux", "studio", "0.3.0-preview.4")

    def test_gwd_source_file_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "gwd.tar.zst"
            archive(path, [
                ("bin/umbra-gwd", b"#!/bin/sh\n", 0o755),
                ("lib/umbra-gwd/electron-runtime/electron", elf(62), 0o755),
                ("lib/umbra-gwd/package.json", b"{}", 0o644),
                ("lib/umbra-gwd/dist/index.html", b"", 0o644),
                ("lib/umbra-gwd/src/main.ts", b"source", 0o644),
            ])
            with self.assertRaisesRegex(ValueError, "development source"):
                support.audit_electron(path, "x86_64-linux", "gwd")

    def test_mixed_native_architecture_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "gwd.tar.zst"
            archive(path, [
                ("bin/umbra-gwd", b"#!/bin/sh\n", 0o755),
                ("lib/umbra-gwd/electron-runtime/electron", elf(183), 0o755),
                ("lib/umbra-gwd/electron-runtime/libffmpeg.so", elf(62), 0o644),
                ("lib/umbra-gwd/package.json", b"{}", 0o644),
                ("lib/umbra-gwd/dist/index.html", b"", 0o644),
            ])
            with self.assertRaisesRegex(ValueError, "wrong architecture"):
                support.audit_electron(path, "aarch64-linux", "gwd")


if __name__ == "__main__":
    unittest.main()
