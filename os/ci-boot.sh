#!/usr/bin/env bash
# Démarre le disque Hubio dans QEMU sans écran, attend que le cœur et le shell
# soient lancés (d'après la console série), puis fait une capture de l'écran
# virtuel. Utilisé par la CI (.github/workflows/os.yml), utilisable à la main.
#
#   os/ci-boot.sh DISQUE.qcow2 DOSSIER_DE_SORTIE [DÉLAI_EN_SECONDES]
set -euo pipefail

disk="$1"
out="$2"
timeout="${3:-600}"
mkdir -p "$out"
firmware="${OVMF:-/usr/share/OVMF/OVMF_CODE_4M.fd}"
accel=tcg
[[ -w /dev/kvm ]] && accel=kvm

qemu-system-x86_64 \
  -machine q35,accel="$accel" -m 4096 -smp 4 \
  -drive if=pflash,format=raw,readonly=on,file="$firmware" \
  -drive file="$disk",if=virtio,format=qcow2,snapshot=on \
  -device virtio-vga -display none \
  -serial file:"$out/serial.log" \
  -monitor unix:"$out/monitor.sock",server,nowait \
  -nic user,model=virtio-net-pci &
qemu=$!
trap 'kill $qemu 2>/dev/null || true' EXIT

echo "QEMU lancé (accélération : $accel), délai $timeout s"
deadline=$((SECONDS + timeout))
core=no
shell=no
while (( SECONDS < deadline )); do
  grep -q "Started hubiod.service" "$out/serial.log" 2>/dev/null && core=yes
  grep -q "Started hubio-shell.service" "$out/serial.log" 2>/dev/null && shell=yes
  [[ $core == yes && $shell == yes ]] && break
  kill -0 $qemu 2>/dev/null || { echo "QEMU s'est arrêté"; break; }
  sleep 5
done
agent=no
grep -q "Started hubio-file-sorter.service" "$out/serial.log" 2>/dev/null && agent=yes
echo "cœur démarré : $core ; agent démarré : $agent ; shell démarré : $shell"

# Laisse le temps à Servo d'afficher l'interface, puis capture l'écran.
if [[ $shell == yes ]]; then sleep 60; fi
if [[ -S "$out/monitor.sock" ]]; then
  echo "screendump $out/screen.ppm" | socat - UNIX-CONNECT:"$out/monitor.sock" >/dev/null || true
  sleep 2
  [[ -f "$out/screen.ppm" ]] && convert "$out/screen.ppm" "$out/screen.png" && rm "$out/screen.ppm"
fi

rm -f "$out/monitor.sock"
[[ $core == yes ]]
