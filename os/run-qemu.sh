#!/usr/bin/env bash
# Démarre le disque Hubio dans QEMU (UEFI, virtio, SSH sur le port 2222 de l'hôte).
# Marche sur Fedora, Ubuntu et WSL2 (WSLg affiche la fenêtre).
#
#   os/run-qemu.sh [disque.qcow2]
#   HUBIO_QEMU_GL=0 os/run-qemu.sh   # sans GL (défaut sous WSL ; =1 pour le forcer)
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
disk="${1:-$root/os/output/qcow2/disk.qcow2}"

# Le micrologiciel UEFI : chemin Fedora, puis Ubuntu/Debian (paquet ovmf).
firmware="${OVMF:-}"
if [[ -z $firmware ]]; then
  for f in /usr/share/edk2/ovmf/OVMF_CODE.fd /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/OVMF/OVMF_CODE.fd; do
    [[ -f $f ]] && { firmware=$f; break; }
  done
fi
[[ -n $firmware ]] || { echo "OVMF introuvable : sudo apt install ovmf (ou dnf install edk2-ovmf)"; exit 1; }

# KVM s'il est là (WSL2 l'a en général sous Windows 11), sinon émulation, lente.
if [[ -w /dev/kvm ]]; then
  accel=(-machine q35,accel=kvm -cpu host)
else
  echo "Pas de /dev/kvm accessible : émulation (lent). Sous WSL : sudo usermod -aG kvm \$USER puis wsl --shutdown."
  accel=(-machine q35,accel=tcg -cpu max)
fi

# Écran : virtio avec GL si possible, sinon sans (le compositeur rend alors en
# logiciel, avec llvmpipe dans la VM, comme en CI). Sous WSL, le GL de l'hôte
# (Mesa/Zink via WSLg) échoue : sans GL par défaut. HUBIO_QEMU_GL=1|0 force.
gl="${HUBIO_QEMU_GL:-}"
if [[ -z $gl ]]; then
  if grep -qi microsoft /proc/version; then gl=0; else gl=1; fi
fi
if [[ $gl == 1 ]]; then
  display=(-device virtio-vga-gl -display gtk,gl=on)
else
  display=(-device virtio-vga -display gtk)
fi

exec qemu-system-x86_64 \
  "${accel[@]}" -m 4096 -smp 4 \
  -drive if=pflash,format=raw,readonly=on,file="$firmware" \
  -drive file="$disk",if=virtio,format=qcow2 \
  "${display[@]}" \
  -device virtio-keyboard-pci -device virtio-tablet-pci \
  -nic user,model=virtio-net-pci,hostfwd=tcp::2222-:22
