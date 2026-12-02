# Direct Ethernet boot

The prepared files in `/tmp/umbra-netboot` serve the existing ISO from `result/iso`.
Connect the target directly to `enp42s0` and run from the repository root:

```sh
sudo bash tools/netboot/serve.sh
```

Choose the target's UEFI IPv4 network boot entry and disable Secure Boot.
The approximately 3 GiB ISO loads into RAM. The HTTP-fetch variant below avoids
iPXE/UEFI memory allocation limits and is intended for the EliteBook with 6–8 GiB.
Ctrl-C stops HTTP, TFTP, and DHCP and removes the launcher's firewall rules.
The launcher leaves interface addresses unchanged and removes leftover Umbra PXE
instances. When MicroModem's `dnsmasq --conf-file=/tmp/dnsmasq.conf` is running,
it uses proxy DHCP: MicroModem assigns addresses and Umbra advertises boot files.
MicroModem's DNS, Wi-Fi, and routing remain active. A DHCP process paused by an
older launcher is resumed. Without that service, Umbra supplies addresses
`.200` through `.220` itself. It expects `10.79.0.1/24` on `enp42s0`.
Use only on the direct cable.
It temporarily permits DHCP/PXE (UDP 67 and 4011), TFTP (UDP 69 and
30000–30032), and HTTP (TCP 8080) on that Ethernet interface via iptables.
It also adds scoped rules before MicroModem's interface drop and in NixOS's
`input-allow` chain when present, removing its own rules on exit. MicroModem's
client blocklist stays ahead of these exceptions.
If binding fails, inspect the existing DHCP service before changing it.
The launcher also records a bounded negotiation trace in
`/tmp/umbra-netboot/pxe-trace.pcap` when tcpdump is available. This captures
DHCP, initial TFTP requests, and ARP on the direct Ethernet connection.

To regenerate the files after reboot (the output is temporary):

```sh
python3 tools/netboot/prepare.py result/iso/*.iso /tmp/umbra-netboot \
  --bsdtar /nix/store/aig2gm3l94ha8hllw2m4fx7si33pvrr3-libarchive-3.8.9/bin/bsdtar \
  --ipxe /nix/store/aqsfxyzcl92ppsqznfrhx9mjfjcwqvsc-ipxe-2.0.0
```

For the EliteBook, follow that command with this small-initrd build. It makes
`boot.ipxe` use a roughly 100 MiB initrd; Linux then downloads the ISO. This
variant currently includes the Intel `e1000e` driver from kernel 6.18.38 and
reuses the address and MAC supplied by iPXE on a `/24` direct Ethernet subnet.

```sh
python3 tools/netboot/prepare-http.py result/iso/*.iso /tmp/umbra-netboot \
  --bsdtar /nix/store/aig2gm3l94ha8hllw2m4fx7si33pvrr3-libarchive-3.8.9/bin/bsdtar \
  --curl /nix/store/5g20bqhw379iw2vp2jxwzzsf5n1gmh4h-curl-8.22.0-bin/bin/curl \
  --ip /nix/store/3n7aiwyh3vhx8iqpy6i7jabfr10h4akp-iproute2-7.0.0/bin/ip \
  --modules /nix/store/abml9slf3fznzpki861xpmz4pa8p976z-linux-6.18.38-modules
```

`prepare.py` uses bsdtar, zstd, cpio, and find. It changes only the copied initrd's
ISO mount to use an embedded ISO file. The source ISO and its system closure
remain unchanged. `serve.sh` defaults to tools already present on this host;
set `DNSMASQ`, `PYTHON`, and `IPTABLES` to absolute executable paths on another host.

`autoexec.ipxe` provides a direct HTTP chain after iPXE obtains an address, so
the second DHCP exchange does not depend on MicroModem returning a boot filename.
On failure it opens an iPXE shell so the actual error remains visible.
