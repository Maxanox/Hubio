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
  grep -aqE "Started (hubiod.service|Hubio : cœur)|hubiod : écoute" "$out/serial.log" 2>/dev/null && core=yes
  grep -aqE "Started (hubio-shell.service|Hubio : shell)|hubio-shell : moteur" "$out/serial.log" 2>/dev/null && shell=yes
  [[ $core == yes && $shell == yes ]] && break
  kill -0 $qemu 2>/dev/null || { echo "QEMU s'est arrêté"; break; }
  sleep 5
done
agent=no
identity=no
# L'agent démarre dans son unité, après que hubio-agent-run a vérifié que le
# cœur l'identifie par elle (SO_PEERCRED) : usurpation et resolve refusés.
for _ in $(seq 24); do
  grep -aq "identité vérifiée pour org.hubio.file-sorter" "$out/serial.log" 2>/dev/null && identity=yes
  [[ $identity == yes ]] && break
  kill -0 $qemu 2>/dev/null || break
  sleep 5
done
grep -aqE "Started (hubio-agent@org.hubio.file-sorter.service|Hubio : agent)|agent déclaratif" "$out/serial.log" 2>/dev/null && agent=yes
# hubio-modeld démarre même sans modèle installé (llama-server, lui, attend
# un fichier GGUF).
modeld=no
grep -aq "hubio-modeld prêt" "$out/serial.log" 2>/dev/null && modeld=yes
echo "hubio-modeld prêt : $modeld"
# hubio-agent-sandboxd vérifie l'isolation du shell des agents au démarrage (une
# commande dans une unité transitoire : pas de réseau, ni données de Hubio).
sandboxd=no
grep -aq "hubio-agent-sandboxd : bac à sable vérifié" "$out/serial.log" 2>/dev/null && sandboxd=yes
echo "bac à sable du shell vérifié : $sandboxd"
echo "cœur démarré : $core ; identité de l'agent vérifiée : $identity ; agent démarré : $agent ; shell démarré : $shell"

# Laisse le temps à Servo d'afficher l'interface, puis capture l'écran.
if [[ $shell == yes ]]; then sleep 60; fi
if [[ -S "$out/monitor.sock" ]]; then
  echo "screendump $out/screen.ppm" | socat - UNIX-CONNECT:"$out/monitor.sock" >/dev/null || true
  sleep 2
  [[ -f "$out/screen.ppm" ]] && convert "$out/screen.ppm" "$out/screen.png" && rm "$out/screen.ppm"
fi

rm -f "$out/monitor.sock"
# Les artefacts de CI ne sont pas toujours lisibles : on montre la fin de la
# console série et les lignes Hubio dans le journal du job.
echo "--- lignes Hubio de la console série ---"
grep -a -iE "hubio|file-sorter|cage|identité|modeld|sandboxd|bac à sable" "$out/serial.log" | head -80 || true
echo "--- fin de la console série ---"
tail -n 80 "$out/serial.log" | cut -c1-240 || true
# La capture d'écran, réduite, en base64 dans le journal du job : lisible sans
# télécharger l'artefact (décoder ce qui suit la ligne de repère).
if [[ -f "$out/screen.png" ]]; then
  convert "$out/screen.png" -resize 800x800 "$out/screen-small.png"
  echo "--- capture (PNG en base64) ---"
  base64 -w0 "$out/screen-small.png"
  echo
  echo "--- fin de la capture ---"
fi
# Le shell doit être reconnu par le cœur (rôle utilisateur), jamais refusé.
refused=no
grep -aq "appelant refusé" "$out/serial.log" && refused=yes
echo "appelant refusé par le cœur : $refused"
[[ $core == yes && $identity == yes && $refused == no && $modeld == yes ]]
