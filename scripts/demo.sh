#!/usr/bin/env bash
# Démo de la tranche verticale sur votre machine (Linux ou WSL2) :
# le cœur, l'agent de rangement et le shell, avec un dossier personnel de démo
# (rien n'est touché dans votre vrai dossier personnel).
#
#   scripts/demo.sh            # shell Servo (compile Servo la première fois)
#   scripts/demo.sh headless   # shell en mode texte
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
engine="${1:-servo}"
demo="${HUBIO_DEMO_DIR:-/tmp/hubio-demo}"
socket="$demo/hubio.sock"

mkdir -p "$demo/home/Downloads"
for f in facture-edf.pdf vacances.jpg rapport-stage.pdf playlist.mp3 notes.md archive.zip; do
  [[ -e "$demo/home/Downloads/$f" ]] || echo "fichier de démo : $f" > "$demo/home/Downloads/$f"
done

features=()
[[ $engine == servo ]] && features=(--features servo)
cargo build -q -p hubio-core -p hubio-agent-sorter
cargo build -q -p hubio-shell "${features[@]}"

"$root/target/debug/hubiod" --socket "$socket" --components "$root/components" \
  --audit "$demo/audit.jsonl" &
pids=($!)
trap 'kill "${pids[@]}" 2>/dev/null || true' EXIT
for _ in $(seq 50); do [[ -S $socket ]] && break; sleep 0.1; done

"$root/target/debug/file-sorter" --socket "$socket" --home "$demo/home" &
pids+=($!)

echo "Dossier de démo : $demo/home (Downloads → Documents)"
echo "Créez une tâche confiée à « Rangement de fichiers », puis approuvez les demandes."
"$root/target/debug/hubio-shell" --engine "$engine" --socket "$socket" \
  --ui "$root/ui" --components "$root/components"
