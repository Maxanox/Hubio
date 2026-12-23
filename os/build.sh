#!/usr/bin/env bash
# Construit l'image conteneur Hubio puis un disque qcow2 pour QEMU, comme la CI
# (bootc install to-disk ; bootc-image-builder échoue sur Ubuntu et WSL).
# À lancer sur Linux ou WSL2 avec podman : sudo apt install podman qemu-utils
#
#   os/build.sh               # compile les binaires (Servo compris) dans l'image
#   HUBIO_FEATURES= os/build.sh   # sans Servo, plus rapide (shell headless)
#
# The installed system then follows the published image (`bootc upgrade` in the
# VM replaces this local build with it). HUBIO_UPDATES=ghcr.io/maxanox/hubio:stable
# follows the stable channel instead. See docs/mises-a-jour.md.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
image="${HUBIO_IMAGE:-localhost/hubio:dev}"
out="$root/os/output"
mkdir -p "$out/qcow2"

sudo podman build --build-arg HUBIO_FEATURES="${HUBIO_FEATURES-servo}" \
  -f "$root/os/Containerfile" -t "$image" "$root"

# Votre clé SSH publique ouvre le compte root de la VM (ssh -p 2222 root@localhost).
key="${HUBIO_SSH_KEY:-$HOME/.ssh/id_ed25519.pub}"
keyopt=()
if [[ -f $key ]]; then
  cp "$key" "$out/authorized_keys"
  keyopt=(--root-ssh-authorized-keys /output/authorized_keys)
fi

# XFS comme la CI, sauf si le noyau ne le connaît pas (WSL2) : alors ext4,
# car bootc doit monter le disque pour l'installer. HUBIO_FS force le choix.
fs="${HUBIO_FS:-}"
if [[ -z $fs ]]; then
  # Sous WSL2, le noyau liste souvent xfs mais refuse de monter un XFS fait
  # par le mkfs.xfs de Fedora 45 (fonctions trop récentes pour ce noyau) :
  # on prend ext4 d'office. HUBIO_FS=xfs|ext4 force le choix.
  if grep -qi microsoft /proc/version; then
    fs=ext4
  elif grep -qw xfs /proc/filesystems || sudo modprobe xfs 2>/dev/null; then
    fs=xfs
  else
    fs=ext4
  fi
fi
echo "Système de fichiers du disque : $fs"

rm -f "$out/disk.raw"
truncate -s 12G "$out/disk.raw"
sudo podman run --rm --privileged --pid=host \
  --security-opt label=type:unconfined_t \
  -v /dev:/dev -v /var/lib/containers:/var/lib/containers \
  -v "$out":/output \
  "$image" \
  bootc install to-disk --via-loopback --generic-image --filesystem "$fs" \
    --target-imgref "${HUBIO_UPDATES:-ghcr.io/maxanox/hubio:dev}" \
    "${keyopt[@]}" /output/disk.raw
sudo chown -R "$(id -u):$(id -g)" "$out"
qemu-img convert -O qcow2 "$out/disk.raw" "$out/qcow2/disk.qcow2"
rm -f "$out/disk.raw"

echo "Disque prêt : $out/qcow2/disk.qcow2 (lancez os/run-qemu.sh)"
