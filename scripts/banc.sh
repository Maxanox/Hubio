#!/usr/bin/env bash
# Banc de petits modèles : pour chaque fichier GGUF donné, lance un
# llama-server, fait tourner tous les scénarios (5 essais par défaut) et
# ajoute le tableau au rapport.
#
#   scripts/banc.sh modeles/qwen3.5-4b-q4.gguf modeles/gemma-4-e4b-q4.gguf …
#
# Variables : ESSAIS (5), PORT (8089), RAPPORT (docs/banc-resultats.md),
# LLAMA_SERVER (llama-server).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
essais="${ESSAIS:-5}"
port="${PORT:-8089}"
rapport="${RAPPORT:-$root/docs/banc-resultats.md}"
llama="${LLAMA_SERVER:-llama-server}"
[[ $# -gt 0 ]] || { echo "usage : scripts/banc.sh MODELE.gguf…"; exit 2; }
command -v "$llama" >/dev/null || { echo "$llama introuvable (llama.cpp)"; exit 2; }

cargo build -q --release -p hubio-eval
[[ -f $rapport ]] || printf '# Banc de petits modèles : résultats\n\nProduit par `scripts/banc.sh`. Voir docs/banc.md.\n\n' > "$rapport"

for gguf in "$@"; do
  nom="$(basename "$gguf" .gguf)"
  echo "== $nom"
  "$llama" -m "$gguf" --jinja --port "$port" -c 16384 >"/tmp/banc-$nom.log" 2>&1 &
  pid=$!
  trap 'kill $pid 2>/dev/null || true' EXIT
  for _ in $(seq 120); do
    curl -sf "http://127.0.0.1:$port/health" >/dev/null && break
    sleep 1
  done
  {
    echo "_$(date -I), $essais essais, machine : $(uname -m), $(nproc) cœurs_"
    echo
    (cd "$root" && "$root/target/release/hubio-eval" --model "http://127.0.0.1:$port" \
      --model-name "$nom" --trials "$essais" --out /dev/stdout) || true
    echo
  } >> "$rapport"
  kill $pid 2>/dev/null || true
  wait $pid 2>/dev/null || true
done
echo "Rapport : $rapport"
