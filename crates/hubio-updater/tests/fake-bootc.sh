#!/bin/sh
# A stand-in for bootc and systemctl, for the tests: its state is in files next
# to the link it is run through.
d=$(dirname "$0"); echo "$*" >> "$d/calls"
[ -e "$d/slow" ] && sleep 0.3
v() { echo "{\"image\":{\"image\":{\"image\":\"ghcr.io/maxanox/hubio:dev\"},\"version\":\"$1\",\"timestamp\":null,\"imageDigest\":\"sha256:$1\"},\"cachedUpdate\":$2}"; }
case "$1" in
status)
  c=null; [ -e "$d/found" ] && c='{"version":"2","timestamp":null,"imageDigest":"sha256:2"}'
  s=null; [ -e "$d/staged" ] && s=$(v 2 null)
  q=false; [ -e "$d/back" ] && q=true
  echo "{\"spec\":{\"image\":{\"image\":\"ghcr.io/maxanox/hubio:dev\"}},\"status\":{\"booted\":$(v 1 "$c"),\"staged\":$s,\"rollback\":$(v 0 null),\"rollbackQueued\":$q}}";;
upgrade)
  [ -e "$d/fail" ] && { echo "pulling" >&2; echo "error: A signature was required, but no signature exists" >&2; exit 1; }
  touch "$d/found"; [ "$2" = --check ] || touch "$d/staged";;
rollback) rm -f "$d/staged"; touch "$d/back";;
esac
