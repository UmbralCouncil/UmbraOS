#!/usr/bin/env bash
# Run with sudo on a direct cable, isolated from other LANs.
set -euo pipefail
root=${1:-/tmp/umbra-netboot}
iface=${2:-enp42s0}
server=${3:-10.79.0.1}
dnsmasq=${DNSMASQ:-/nix/store/8cdh0paz7df5gjq2f2cz6s5r1m8p72vp-dnsmasq-2.93/bin/dnsmasq}
python=${PYTHON:-/etc/profiles/per-user/taptsecd/bin/python3}
iptables=${IPTABLES:-/nix/store/055skq6qnzl8pyhhzycp25nlnz4dy547-iptables-1.8.13/bin/iptables}
tcpdump=${TCPDUMP:-/nix/store/54i8sdxxbbjvg6y0rsswlz3q6qgpb7a1-tcpdump-4.99.6/bin/tcpdump}
[[ $EUID == 0 ]] || { echo 'Run this launcher with sudo.' >&2; exit 1; }
# Serialize launches, including launches from another terminal.
exec 9>/run/umbra-netboot.lock
flock -n 9 || { echo 'Umbra PXE is already running; stop that instance first.' >&2; exit 1; }
for file in boot.ipxe bzImage initrd ipxe.efi undionly.kpxe; do
  [[ -r "$root/$file" ]] || { echo "Missing $root/$file" >&2; exit 1; }
done
ip -4 addr show dev "$iface" | grep -Fq "inet $server/" || {
  echo "Expected $server on $iface; refusing to change network configuration." >&2; exit 1;
}
# iPXE requests this file on startup, before a second DHCP exchange. Supply a
# direct chain so MicroModem need not provide the HTTP boot filename itself.
cat > "$root/autoexec.ipxe" <<EOF
#!ipxe
echo Loading UmbraOS over Ethernet...
dhcp || goto failed
chain http://$server:8080/boot.ipxe || goto failed
:failed
echo UmbraOS boot failed. Use the iPXE shell to inspect the error.
shell
EOF
conf=$(mktemp)
http_pid=
trace_pid=
dhcp_pid=
proxy_dhcp=0
nft=${NFT:-/run/current-system/sw/bin/nft}
nft_comment=umbra-pxe-$$
udp_rule=0
tcp_rule=0
udp_args=(-i "$iface" -p udp -m multiport --dports 67,69,4011,30000:30032 -m comment --comment umbra-pxe -j ACCEPT)
tcp_args=(-i "$iface" -p tcp --dport 8080 -m comment --comment umbra-pxe -j ACCEPT)
cleanup() {
  trap - EXIT INT TERM
  if [[ -n $dhcp_pid ]]; then
    kill "$dhcp_pid" 2>/dev/null || true
    wait "$dhcp_pid" 2>/dev/null || true
  fi
  [[ -z $http_pid ]] || kill "$http_pid" 2>/dev/null || true
  if [[ -n $trace_pid ]]; then
    kill "$trace_pid" 2>/dev/null || true
    wait "$trace_pid" 2>/dev/null || true
  fi
  if (( udp_rule )); then "$iptables" -w -D INPUT "${udp_args[@]}" || true; fi
  if (( tcp_rule )); then "$iptables" -w -D INPUT "${tcp_args[@]}" || true; fi
  for chain in 'micromodem input' 'nixos-fw input-allow'; do
    read -r table chain_name <<< "$chain"
    while read -r handle; do
      [[ -z $handle ]] || "$nft" delete rule inet "$table" "$chain_name" handle "$handle" || true
    done < <("$nft" -a list chain inet "$table" "$chain_name" 2>/dev/null |
      awk -v tag="\"$nft_comment\"" 'index($0,tag) { print $NF }')
  done
  unlink "$conf"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
# Remove only servers from earlier versions of this launcher, identified by
# executable and their temporary config's Umbra TFTP directory.
for proc in /proc/[0-9]*; do
  [[ -r $proc/cmdline ]] || continue
  args=()
  mapfile -d '' -t args < "$proc/cmdline" 2>/dev/null || continue
  [[ ${args[0]:-} == "$dnsmasq" ]] || continue
  for arg in "${args[@]}"; do
    if [[ $arg == --conf-file=/tmp/tmp.* ]]; then
      old_conf=${arg#--conf-file=}
      if { [[ -r $old_conf ]] && grep -Fxq "tftp-root=$root" "$old_conf"; } ||
         { [[ ! -e $old_conf ]] && [[ " ${args[*]} " == *' --pid-file= '* ]]; }; then
        echo "Stopping leftover Umbra PXE process ${proc##*/}"
        kill -TERM "${proc##*/}" 2>/dev/null || true
        for attempt in {1..30}; do
          kill -0 "${proc##*/}" 2>/dev/null || break
          sleep 0.1
        done
      fi
    fi
  done
done
# MicroModem's container supplies addresses. Advertise only PXE boot information
# alongside it; never offer a competing lease from the same server address.
for proc in /proc/[0-9]*; do
  [[ -r $proc/cmdline ]] || continue
  args=()
  mapfile -d '' -t args < "$proc/cmdline" 2>/dev/null || continue
  executable=${args[0]:-}
  [[ ${executable##*/} == dnsmasq ]] || continue
  for arg in "${args[@]}"; do
    if [[ $arg == --conf-file=/tmp/dnsmasq.conf ]]; then
      proxy_dhcp=1
      # Recover a process paused by an earlier version of this launcher.
      if [[ $(awk '/^State:/ {print $2}' "$proc/status") == T ]]; then
        kill -CONT "${proc##*/}"
      fi
    fi
  done
done
if (( proxy_dhcp )); then
  echo 'Using MicroModem DHCP with Umbra proxy PXE.'
  dhcp_range="$server,proxy,255.255.255.0"
else
  dhcp_range="${server%.*}.200,${server%.*}.220,255.255.255.0,1h"
fi
cat > "$conf" <<EOF
port=0
interface=$iface
bind-interfaces
dhcp-range=$dhcp_range
dhcp-leasefile=$root/dnsmasq.leases
dhcp-option=3
dhcp-option=6
dhcp-option-force=66,"$server"
dhcp-userclass=set:ipxe,iPXE
dhcp-match=set:efi64,option:client-arch,7
dhcp-match=set:efi64,option:client-arch,9
dhcp-boot=tag:!ipxe,tag:!efi64,undionly.kpxe,,$server
dhcp-boot=tag:!ipxe,tag:efi64,ipxe.efi,,$server
dhcp-boot=tag:ipxe,http://$server:8080/boot.ipxe
enable-tftp
tftp-port-range=30000,30032
tftp-root=$root
log-dhcp
log-facility=-
EOF
if (( proxy_dhcp )); then
  cat >> "$conf" <<EOF
pxe-service=tag:!ipxe,tag:!efi64,x86PC,"UmbraOS",undionly.kpxe,$server
pxe-service=tag:!ipxe,tag:efi64,BC_EFI,"UmbraOS",ipxe.efi,$server
pxe-service=tag:!ipxe,tag:efi64,X86-64_EFI,"UmbraOS",ipxe.efi,$server
EOF
fi
"$dnsmasq" --test --conf-file="$conf"
# An accept in iptables cannot override a drop in another nftables base chain.
# Insert before MicroModem's final interface drop, preserving its blocklist.
for chain in 'micromodem input' 'nixos-fw input-allow'; do
  read -r table chain_name <<< "$chain"
  if listing=$("$nft" -a list chain inet "$table" "$chain_name" 2>/dev/null); then
    position=()
    if [[ $table == micromodem ]]; then
      handle=$(awk -v needle="iifname \"$iface\" drop" 'index($0,needle) {print $NF; exit}' <<< "$listing")
      [[ -n $handle ]] || { echo 'Cannot locate MicroModem Ethernet drop rule.' >&2; exit 1; }
      position=(position "$handle")
    fi
    "$nft" insert rule inet "$table" "$chain_name" "${position[@]}" \
      iifname "$iface" ip daddr "$server" udp dport '{ 67, 69, 4011, 30000-30032 }' \
      accept comment "\"$nft_comment\""
    "$nft" insert rule inet "$table" "$chain_name" "${position[@]}" \
      iifname "$iface" ip daddr "$server" tcp dport 8080 accept comment "\"$nft_comment\""
  fi
done
"$iptables" -w -I INPUT 1 "${udp_args[@]}"
udp_rule=1
"$iptables" -w -I INPUT 1 "${tcp_args[@]}"
tcp_rule=1
if [[ -x $tcpdump ]]; then
  # Only capture boot negotiation headers, never the large HTTP image transfer.
  touch "$root/pxe-trace.pcap"
  chmod 644 "$root/pxe-trace.pcap"
  "$tcpdump" -i "$iface" -nn -s 1500 -U -Z root -C 4 -W 1 \
    -w "$root/pxe-trace.pcap" 'arp or (udp and (port 67 or port 68 or port 69 or port 4011))' &
  trace_pid=$!
fi
"$python" -m http.server 8080 --bind "$server" --directory "$root" &
http_pid=$!
sleep 0.3
kill -0 "$http_pid" 2>/dev/null || { echo 'HTTP server failed to start.' >&2; exit 1; }
echo "Serving UmbraOS on $iface ($server). Ctrl-C stops the server."
"$dnsmasq" --keep-in-foreground --conf-file="$conf" --pid-file= &
dhcp_pid=$!
wait "$dhcp_pid"
