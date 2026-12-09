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

# Les paquets de développement servent à compiler Servo (mozjs, polices, EGL)
# et le compositeur (udev, libinput, libseat, GBM, DRM).
dnf -y install --setopt=install_weak_deps=False \
  cargo rust gcc gcc-c++ clang clang-devel cmake python3 pkgconf \
  fontconfig-devel freetype-devel libxkbcommon-devel mesa-libEGL-devel \
  systemd-devel libinput-devel libseat-devel mesa-libgbm-devel libdrm-devel
dnf clean all

<<<<<<< HEAD
cargo build --release --locked -p hubio-core -p hubio-models -p hubio-agent -p hubio-agent-sorter -p hubio-compositor
=======
cargo build --release --locked -p hubio-core -p hubio-agent -p hubio-agent-sorter -p hubio-compositor
>>>>>>> origin/main
cargo build --release --locked -p hubio-shell --features "$features"

target="${CARGO_TARGET_DIR:-target}"
mkdir -p "$out"
<<<<<<< HEAD
install -m 0755 "$target/release/hubiod" "$target/release/hubio-modeld" "$target/release/hubio-agent-run" "$target/release/file-sorter" \
=======
install -m 0755 "$target/release/hubiod" "$target/release/hubio-agent-run" "$target/release/file-sorter" \
>>>>>>> origin/main
  "$target/release/hubio-shell" "$target/release/hubio-compositor" "$out/"
ls -la "$out"
