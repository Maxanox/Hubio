#!/usr/bin/env bash
# The key that signs the published Hubio image (CI only, see os.yml).
#
#   os/signing-key.sh check          # prints publish=yes or publish=no
#   os/signing-key.sh with-key CMD…  # runs CMD with SIGNING_DIR set
#
# HUBIO_SIGNING_KEY (a GitHub secret) is an EC P-256 private key in PEM. Its
# public half is in the image and in the repository, and must match.
# SIGNING_DIR holds the key in the format podman and skopeo sign with
# (hubio.key, with the empty passphrase in `pass`), only while CMD runs.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
public="$root/os/files/usr/share/hubio/image-signing.pub"
cosign_version=v3.1.7
cosign_sha256=51c91de4d1a42872db0067b48518175e8cb08f6c1d53c21bdc8cb1c552f53afe

public_half() { openssl pkey -pubout <<<"$HUBIO_SIGNING_KEY"; }

case "${1:-}" in
  check)
    if [[ -z ${HUBIO_SIGNING_KEY:-} ]]; then
      echo "::notice::No HUBIO_SIGNING_KEY secret: the image is built and booted, not published." >&2
      echo "publish=no"
    elif ! half="$(public_half 2>/dev/null)"; then
      echo "::error::HUBIO_SIGNING_KEY is not a PEM private key." >&2
      exit 1
    elif [[ ! -f $public ]]; then
      echo "::warning::No os/files/usr/share/hubio/image-signing.pub yet: not published. Commit this public key:" >&2
      echo "$half" >&2
      echo "publish=no"
    elif [[ $half != "$(<"$public")" ]]; then
      echo "::error::HUBIO_SIGNING_KEY doesn't match image-signing.pub: installed systems would refuse the image." >&2
      exit 1
    else
      echo "publish=yes"
    fi
    ;;
  with-key)
    shift
    [[ "$(public_half)" == "$(<"$public")" ]] || { echo "Wrong or missing signing key." >&2; exit 1; }
    SIGNING_DIR="$(mktemp -d)"
    export SIGNING_DIR
    trap 'rm -rf "$SIGNING_DIR"' EXIT
    curl -sSfL --retry 3 -o "$SIGNING_DIR/cosign" \
      "https://github.com/sigstore/cosign/releases/download/$cosign_version/cosign-linux-amd64"
    echo "$cosign_sha256  $SIGNING_DIR/cosign" | sha256sum --check --quiet
    chmod +x "$SIGNING_DIR/cosign"
    (umask 077; printf '%s\n' "$HUBIO_SIGNING_KEY" > "$SIGNING_DIR/key.pem"; : > "$SIGNING_DIR/pass")
    COSIGN_PASSWORD="" "$SIGNING_DIR/cosign" import-key-pair \
      --key "$SIGNING_DIR/key.pem" --output-key-prefix "$SIGNING_DIR/hubio" >/dev/null
    rm "$SIGNING_DIR/key.pem"
    unset HUBIO_SIGNING_KEY
    "$@"
    ;;
  *)
    sed -n '2,11p' "$0"
    exit 2
    ;;
esac
