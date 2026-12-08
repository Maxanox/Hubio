#!/usr/bin/env bash
# Construit l'image conteneur Hubio puis un disque qcow2 pour QEMU.
# À lancer depuis n'importe où, sur une machine Linux avec podman (rootful).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
image="${HUBIO_IMAGE:-localhost/hubio:dev}"
out="$root/os/output"
mkdir -p "$out"

sudo podman build -f "$root/os/Containerfile" -t "$image" "$root"

config="$root/os/config.toml"
if [[ -f "${HUBIO_SSH_KEY:-$HOME/.ssh/id_ed25519.pub}" ]]; then
  config="$out/config.toml"
  sed "s|REMPLACER_PAR_VOTRE_CLE_SSH_PUBLIQUE|$(cat "${HUBIO_SSH_KEY:-$HOME/.ssh/id_ed25519.pub}")|" \
    "$root/os/config.toml" > "$config"
fi

sudo podman run --rm -it --privileged --pull=newer \
  --security-opt label=type:unconfined_t \
  -v "$config":/config.toml:ro \
  -v "$out":/output \
  -v /var/lib/containers/storage:/var/lib/containers/storage \
  quay.io/centos-bootc/bootc-image-builder:latest \
  --type qcow2 --rootfs xfs --local "$image"

echo "Disque prêt : $out/qcow2/disk.qcow2 (lancez os/run-qemu.sh)"
