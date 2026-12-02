#!/usr/bin/env python3
"""Turn an UmbraOS systemd-initrd ISO into a RAM-backed iPXE image."""
import argparse
import pathlib
import re
import shutil
import subprocess
import tempfile

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('iso', type=pathlib.Path)
p.add_argument('output', type=pathlib.Path)
p.add_argument('--server', default='10.79.0.1')
p.add_argument('--bsdtar', default='bsdtar')
p.add_argument('--ipxe', required=True, type=pathlib.Path)
a = p.parse_args()
iso, out = a.iso.resolve(strict=True), a.output.resolve()
out.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory(prefix='umbra-netboot-') as tmp:
    tmp = pathlib.Path(tmp)
    subprocess.run([a.bsdtar, '-xf', str(iso), '-C', str(tmp),
                    'boot/nix', 'EFI/BOOT/grub.cfg'], check=True)
    kernel, = tmp.glob('boot/nix/store/*/bzImage')
    initrd, = tmp.glob('boot/nix/store/*/initrd')
    root = tmp / 'root'
    root.mkdir()
    decoder = subprocess.Popen(['zstd', '-dc', str(initrd)], stdout=subprocess.PIPE)
    subprocess.run(['cpio', '-idm', '--quiet'], cwd=root, stdin=decoder.stdout, check=True)
    decoder.stdout.close()
    if decoder.wait():
        raise RuntimeError('initrd decompression failed')
    fstab, = root.glob('nix/store/*-initrd-fstab')
    text = fstab.read_text()
    old = '/dev/disk/by-label/UMBRALIVE /iso iso9660 x-initrd.mount'
    if old not in text:
        raise RuntimeError('Unsupported ISO: expected UmbraOS systemd initrd fstab')
    fstab.chmod(0o644)
    fstab.write_text(text.replace(old, '/umbra.iso /iso iso9660 x-initrd.mount,loop'))
    # Keep the ISO mounted through switch-root, including its original store.
    shutil.copyfile(iso, root / 'umbra.iso')
    with (out / 'initrd').open('wb') as target:
        compressor = subprocess.Popen(['zstd', '-T0', '-1', '-c'], stdin=subprocess.PIPE, stdout=target)
        files = subprocess.Popen(['find', '.', '-print0'], cwd=root, stdout=subprocess.PIPE)
        subprocess.run(['cpio', '--null', '-o', '-H', 'newc', '--quiet'], cwd=root,
                       stdin=files.stdout, stdout=compressor.stdin, check=True)
        files.stdout.close()
        compressor.stdin.close()
        if files.wait() or compressor.wait():
            raise RuntimeError('initrd packing failed')
    shutil.copyfile(kernel, out / 'bzImage')
    config = (tmp / 'EFI/BOOT/grub.cfg').read_text()
    params = re.search(r'^  linux .*?\$\{isoboot\} (.*)$', config, re.M).group(1)
    (out / 'boot.ipxe').write_text(
        f'#!ipxe\nset base http://{a.server}:8080\n'
        f'kernel ${{base}}/bzImage initrd=initrd {params}\n'
        'initrd ${base}/initrd\nboot\n')
for name in ['ipxe.efi', 'undionly.kpxe']:
    shutil.copyfile(a.ipxe / name, out / name)
(out / 'autoexec.ipxe').write_text(
    '#!ipxe\n'
    'echo Loading UmbraOS over Ethernet...\n'
    'dhcp || goto failed\n'
    f'chain http://{a.server}:8080/boot.ipxe || goto failed\n'
    ':failed\n'
    'echo UmbraOS boot failed. Use the iPXE shell to inspect the error.\n'
    'shell\n')
print(f'Prepared {out}; target needs at least 8 GiB RAM and Secure Boot disabled.')
