#!/usr/bin/env bash
# Démarre le disque Hubio dans QEMU (UEFI, virtio, SSH sur le port 2222 de l'hôte).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
disk="${1:-$root/os/output/qcow2/disk.qcow2}"
firmware="${OVMF:-/usr/share/edk2/ovmf/OVMF_CODE.fd}"

exec qemu-system-x86_64 \
  -machine q35,accel=kvm:tcg -cpu host -m 4096 -smp 4 \
  -drive if=pflash,format=raw,readonly=on,file="$firmware" \
  -drive file="$disk",if=virtio,format=qcow2 \
  -device virtio-vga-gl -display gtk,gl=on \
  -nic user,model=virtio-net-pci,hostfwd=tcp::2222-:22
