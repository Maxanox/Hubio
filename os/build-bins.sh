#!/usr/bin/env bash
# Compile les binaires Hubio pour l'image, dans un Fedora 45 (étape « build »
# du Containerfile, ou conteneur lancé par la CI avec un cache Cargo).
#
#   os/build-bins.sh DOSSIER_DE_SORTIE
#
# HUBIO_FEATURES="" donne un shell sans Servo (mode headless seulement).
set -euo pipefail

out="$1"
features="${HUBIO_FEATURES-servo}"

# Les paquets de développement servent à compiler Servo (mozjs, polices, EGL).
dnf -y install --setopt=install_weak_deps=False \
  cargo rust gcc gcc-c++ clang clang-devel cmake python3 pkgconf \
  fontconfig-devel freetype-devel libxkbcommon-devel mesa-libEGL-devel
dnf clean all

cargo build --release --locked -p hubio-core -p hubio-agent-sorter
cargo build --release --locked -p hubio-shell --features "$features"

target="${CARGO_TARGET_DIR:-target}"
mkdir -p "$out"
install -m 0755 "$target/release/hubiod" "$target/release/file-sorter" \
  "$target/release/hubio-shell" "$out/"
ls -la "$out"
