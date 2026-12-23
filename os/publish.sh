#!/usr/bin/env bash
# Publishes the system image (CI only, through os/signing-key.sh with-key).
#
#   os/publish.sh image IMAGE VERSION   # pushes IMAGE as :VERSION, then :dev
#   os/publish.sh promote VERSION       # makes the published VERSION :stable
#
# Every name is signed on its own, then read back with the policy the image
# itself carries: if an installed Hubio would refuse it, this fails.
# TOKEN: a GitHub token that can write packages.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
registry="${REGISTRY_IMAGE:-ghcr.io/maxanox/hubio}"
policy="$root/os/files/etc/containers/policy.json"
sign=(--sign-by-sigstore-private-key "$SIGNING_DIR/hubio.key" --sign-passphrase-file "$SIGNING_DIR/pass")

# The paths the policy and the registry settings have in the image.
sudo install -Dm644 "$root/os/files/usr/share/hubio/image-signing.pub" /usr/share/hubio/image-signing.pub
sudo install -Dm644 "$root/os/files/etc/containers/registries.d/hubio.yaml" /etc/containers/registries.d/hubio.yaml

sudo podman login "${registry%%/*}" -u "${GITHUB_ACTOR:-hubio}" --password-stdin <<<"$TOKEN"
# Root's login file, shared by podman and skopeo.
trap 'sudo podman logout "${registry%%/*}" >/dev/null' EXIT

# Accepted by an installed Hubio? Layers already on this machine are reused.
check() { sudo podman pull --quiet --signature-policy "$policy" "$registry:$1" >/dev/null; }

# Gives the published $1 the name $2, signed under that name.
name() {
  sudo skopeo --policy "$policy" copy --retry-times 3 "${sign[@]}" \
    "docker://$registry:$1" "docker://$registry:$2"
  check "$2"
}

[[ ${*: -1} =~ ^[0-9]{8}\.[0-9]+$ ]] || { echo "Not a version (YYYYMMDD.N): ${*: -1}" >&2; exit 2; }
case "$1" in
  image)
    sudo podman push "${sign[@]}" "$2" "docker://$registry:$3"
    check "$3"
    name "$3" dev
    echo "::notice::Published $registry:$3 (dev)"
    ;;
  promote)
    name "$2" stable
    echo "::notice::$registry:$2 is now stable"
    ;;
  *) exit 2 ;;
esac
