#!/usr/bin/env bash
# Really updates a Hubio in QEMU: installs the published image over the one on
# the disk, reboots into it, then goes back. Used by the CI on pull requests
# (.github/workflows/os.yml), usable by hand.
#
#   os/ci-update.sh DISK.qcow2 OUTPUT_DIR SSH_PRIVATE_KEY
#
# The disk must follow a published image that isn't the one it holds, and its
# root account must accept the key. The disk itself isn't changed.
set -euo pipefail

disk="$1"
out="$2"
key="$3"
port="${SSH_PORT:-2223}"
firmware="${OVMF:-/usr/share/OVMF/OVMF_CODE_4M.fd}"
mkdir -p "$out"

accel=(-machine q35,accel=tcg -cpu max)
[[ -w /dev/kvm ]] && accel=(-machine q35,accel=kvm -cpu host)
qemu-system-x86_64 "${accel[@]}" -m 4096 -smp 4 \
  -drive if=pflash,format=raw,readonly=on,file="$firmware" \
  -drive file="$disk",if=virtio,format=qcow2,snapshot=on \
  -device virtio-vga -display none -serial file:"$out/update-serial.log" \
  -nic user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:"$port"-:22 &
qemu=$!
finish() {
  code=$?
  if (( code != 0 )); then
    echo "--- end of the serial console ---"
    tail -n 60 "$out/update-serial.log" | cut -c1-240 || true
  fi
  kill "$qemu" 2>/dev/null || true
  exit "$code"
}
trap finish EXIT

vm() {
  ssh -i "$key" -p "$port" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
    -o LogLevel=ERROR -o ConnectTimeout=5 -o ServerAliveInterval=15 root@127.0.0.1 "$@"
}
die() { echo "::error::$*"; exit 1; }
say() { echo; echo "=== $* ==="; }

# Waits for a boot other than $1 (a boot id, or nothing), then for Hubio.
boot=""
wait_boot() {
  local deadline=$((SECONDS + 420)) id=""
  while (( SECONDS < deadline )); do
    kill -0 "$qemu" 2>/dev/null || die "QEMU stopped"
    id="$(vm cat /proc/sys/kernel/random/boot_id 2>/dev/null || true)"
    [[ -n $id && $id != "$1" ]] && break
    id=""
    sleep 3
  done
  [[ -n $id ]] || die "The machine didn't come back"
  boot="$id"
  for unit in hubiod hubio-modeld hubio-shell; do
    until vm systemctl is-active --quiet "$unit"; do
      (( SECONDS < deadline )) || { vm journalctl -b -u "$unit" -n 40 --no-pager || true; die "$unit isn't running"; }
      sleep 3
    done
  done
  echo "Hubio runs."
}
reboot_vm() { vm systemctl reboot || true; wait_boot "$boot"; }
status() { vm bootc status --format json | jq -r "$1"; }
booted='.status.booted.image.imageDigest'

# Settings › Updates, as the core sees it (hubio-updaterd).
ask() {
  vm "runuser -u hubiod -- hubio-updaterd --ask '{\"action\":\"$1\"}'" > "$out/answer.json"
  jq -e .ok "$out/answer.json" >/dev/null || { cat "$out/answer.json"; die "hubio-updaterd refused: $1"; }
}
# Asks, then waits for the work in the background. The state is in answer.json.
ask_and_wait() {
  local deadline=$((SECONDS + 900))
  ask "$1"
  while ask get; [[ "$(answer .busy)" != null ]]; do
    (( SECONDS < deadline )) || die "$1 doesn't end"
    sleep 3
  done
}
answer() { jq -r ".result$1" "$out/answer.json"; }
# The restart may cut the answer: only a refusal counts.
ask_restart() {
  vm "runuser -u hubiod -- hubio-updaterd --ask '{\"action\":\"restart\"}'" > "$out/answer.json" || true
  if grep -q '"ok":false' "$out/answer.json"; then cat "$out/answer.json"; die "Restart refused"; fi
  wait_boot "$boot"
}

wait_boot ""
first="$(status "$booted")"
echo "booted: $first, follows $(status '.spec.image.image')"
[[ "$(vm systemctl is-enabled bootc-fetch-apply-updates.timer || true)" == masked ]] \
  || die "Fedora's timer that reboots on its own isn't masked"
vm 'echo kept > /var/lib/hubio/ci-marker; df -h /sysroot | tail -1'

say "An image signed with another key is refused"
openssl ecparam -name prime256v1 -genkey -noout | openssl pkey -pubout | vm 'cat > /etc/other.pub'
vm 'cp -a /etc/containers/policy.json /root/policy.json
    sed -i "s#/usr/share/hubio/image-signing.pub#/etc/other.pub#" /etc/containers/policy.json
    grep -q other.pub /etc/containers/policy.json'
ask_and_wait download
answer .error
[[ "$(answer .error)" == *[Ss]ignature* ]] || die "No refusal about the signature"
[[ "$(status '.status.staged')" == null ]] || die "The refused image is staged"
vm 'cp -a /root/policy.json /etc/containers/policy.json; rm /etc/other.pub'

say "Update"
start=$SECONDS
ask_and_wait check
[[ "$(answer .available.digest)" == sha256:* ]] || { cat "$out/answer.json"; die "The new version wasn't found"; }
[[ "$(status '.status.staged')" == null ]] || die "Checking downloaded the image"
ask_and_wait download
answer ''
[[ "$(answer .error)" == null ]] || die "The download failed"
next="$(status '.status.staged.image.imageDigest')"
echo "staged after $((SECONDS - start)) s: $next"
[[ $next == sha256:* && $next != "$first" ]] || die "Nothing new was staged"
[[ "$(answer .ready.digest)" == "$next" ]] || die "The service doesn't say what is ready"
vm df -h /sysroot | tail -1
ask_restart
[[ "$(status "$booted")" == "$next" ]] || die "The new image isn't the one running"
[[ "$(vm cat /var/lib/hubio/ci-marker)" == kept ]] || die "/var/lib/hubio wasn't kept"
echo "The new image runs, data kept."

say "Back to the previous image"
# The published image may be older than the service.
if vm test -x /usr/bin/hubio-updaterd; then
  ask_and_wait rollback
  [[ "$(answer .going_back)" == true ]] || { cat "$out/answer.json"; die "Not going back"; }
  ask_restart
else
  vm bootc rollback
  reboot_vm
fi
[[ "$(status "$booted")" == "$first" ]] || die "The previous image isn't the one running"
[[ "$(vm cat /var/lib/hubio/ci-marker)" == kept ]] || die "/var/lib/hubio wasn't kept"
echo "The previous image runs, data kept."
