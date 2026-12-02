#!/usr/bin/env python3
"""Prepare a small initrd that downloads the live ISO after Linux starts."""
import argparse
import pathlib
import re
import shutil
import subprocess
import tempfile

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('iso', type=pathlib.Path)
p.add_argument('output', type=pathlib.Path)
p.add_argument('--bsdtar', required=True)
p.add_argument('--curl', required=True)
p.add_argument('--ip', required=True)
p.add_argument('--modules', required=True, type=pathlib.Path)
p.add_argument('--server', default='10.79.0.1')
a = p.parse_args()
iso, out = a.iso.resolve(strict=True), a.output.resolve()
out.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory(prefix='umbra-http-') as td:
    tmp = pathlib.Path(td)
    subprocess.run([a.bsdtar, '-xf', str(iso), '-C', str(tmp), 'boot/nix',
                    'EFI/BOOT/grub.cfg'], check=True)
    original, = tmp.glob('boot/nix/store/*/initrd')
    kernel, = tmp.glob('boot/nix/store/*/bzImage')
    root = tmp / 'root'
    root.mkdir()
    dec = subprocess.Popen(['zstd', '-dc', str(original)], stdout=subprocess.PIPE)
    subprocess.run(['cpio', '-idm', '--quiet'], cwd=root, stdin=dec.stdout, check=True)
    dec.stdout.close()
    if dec.wait():
        raise RuntimeError('initrd decompression failed')
    # Include the actual runtime closures, not binaries with missing libraries.
    for exe in [a.curl, a.ip]:
        package = str(pathlib.Path(exe).parents[1])
        paths = subprocess.check_output(['nix-store', '-qR', package], text=True).splitlines()
        for source in paths:
            dest = root / source.lstrip('/')
            if not dest.exists():
                if pathlib.Path(source).is_dir():
                    shutil.copytree(source, dest, symlinks=True)
                else:
                    shutil.copy2(source, dest)
    # Add the Intel Ethernet driver and its dependencies from this exact kernel.
    deps = subprocess.check_output([str(root / 'bin/modprobe'), '--show-depends',
        '-d', str(a.modules), '-S', '6.18.38', 'e1000e'], text=True).splitlines()
    loads = []
    for dep in deps:
        if dep.startswith('insmod '):
            source = dep.split()[1]
            dest = root / source.lstrip('/')
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, dest)
            loads.append(f'/bin/insmod {source} || true')
    fstab, = root.glob('nix/store/*-initrd-fstab')
    text = fstab.read_text()
    old = '/dev/disk/by-label/UMBRALIVE /iso iso9660 x-initrd.mount'
    if old not in text:
        raise RuntimeError('Unsupported ISO initrd')
    fstab.chmod(0o644)
    fstab.write_text(text.replace(old, '/umbra.iso /iso iso9660 x-initrd.mount,loop'))
    units = root / 'etc/systemd/system'
    original_units = root / str(units.readlink()).lstrip('/')
    units.unlink()
    shutil.copytree(original_units, units, symlinks=True)
    units.chmod(0o755)
    script = root / 'umbra-fetch'
    script.write_text('''#!/bin/sh
set -eu
export PATH=/bin:/sbin
ipaddr=
mac=
for param in $(cat /proc/cmdline); do
  case "$param" in
    umbra.ip=*) ipaddr=${param#umbra.ip=} ;;
    umbra.mac=*) mac=${param#umbra.mac=} ;;
  esac
done
test -n "$ipaddr"
test -n "$mac"
''' + '\n'.join(loads) + '''
iface=
for attempt in $(seq 1 100); do
  for dev in /sys/class/net/*; do
    read -r address < "$dev/address"
    if [ "$address" = "$mac" ]; then iface=${dev##*/}; break; fi
  done
  [ -z "$iface" ] || break
  sleep 0.1
done
test -n "$iface"
''' + f'''{a.ip} link set dev "$iface" up
{a.ip} address replace "$ipaddr/24" dev "$iface"
for attempt in $(seq 1 150); do
  carrier=0
  read -r carrier < "/sys/class/net/$iface/carrier" || true
  [ "$carrier" != 1 ] || break
  sleep 0.2
done
test "$carrier" = 1
echo 'Downloading UmbraOS live ISO into RAM...'
{a.curl} --noproxy '*' --fail --show-error --retry 5 --retry-all-errors --retry-delay 2 --connect-timeout 30 \\
  --output /umbra.iso http://{a.server}:8080/umbra.iso
''')
    script.chmod(0o755)
    (units / 'umbra-fetch.service').write_text('''[Unit]
Description=Download UmbraOS live ISO
DefaultDependencies=no
IgnoreOnIsolate=yes
After=systemd-udevd.service
Before=sysroot-iso.mount
[Service]
Type=oneshot
ExecStart=/umbra-fetch
TimeoutStartSec=20min
RemainAfterExit=yes
StandardOutput=journal+console
StandardError=journal+console
''')
    dropin = units / 'sysroot-iso.mount.d'
    dropin.mkdir()
    (dropin / 'fetch.conf').write_text('[Unit]\nRequires=umbra-fetch.service\nAfter=umbra-fetch.service\n')
    with (out / 'initrd-http').open('wb') as target:
        enc = subprocess.Popen(['zstd', '-T0', '-1', '-c'], stdin=subprocess.PIPE, stdout=target)
        files = subprocess.Popen(['find', '.', '-print0'], cwd=root, stdout=subprocess.PIPE)
        subprocess.run(['cpio', '--null', '-o', '-H', 'newc', '--quiet'], cwd=root,
                       stdin=files.stdout, stdout=enc.stdin, check=True)
        files.stdout.close()
        enc.stdin.close()
        if files.wait() or enc.wait():
            raise RuntimeError('initrd packing failed')
    shutil.copyfile(kernel, out / 'bzImage')
    params = re.search(r'^  linux .*?\$\{isoboot\} (.*)$',
        (tmp / 'EFI/BOOT/grub.cfg').read_text(), re.M).group(1)
    (out / 'boot-http.ipxe').write_text(f'''#!ipxe
set base http://{a.server}:8080
kernel ${{base}}/bzImage initrd=initrd-http {params} umbra.ip=${{net0/ip}} umbra.mac=${{net0/mac}}
initrd ${{base}}/initrd-http
boot
''')
link = out / 'umbra.iso'
if link.is_symlink():
    link.unlink()
link.symlink_to(iso)
shutil.copyfile(out / 'boot-http.ipxe', out / 'boot.ipxe')
print(f'Prepared {out / "boot-http.ipxe"}: {(out / "initrd-http").stat().st_size // 1048576} MiB initrd')
