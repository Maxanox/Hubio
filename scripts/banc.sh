#!/usr/bin/env bash
# Banc de petits modèles : pour chaque fichier GGUF donné, lance un
# llama-server, fait tourner tous les scénarios (5 essais par défaut) et
# ajoute le tableau au rapport.
#
#   scripts/banc.sh modeles/qwen3.5-4b-q4.gguf modeles/gemma-4-e4b-q4.gguf …
#
# Variables : ESSAIS (5), PORT (8089), RAPPORT (docs/banc-resultats.md),
# LLAMA_SERVER (llama-server), LLAMA_ARGS (arguments en plus pour
# llama-server, par exemple « -ngl 99 » avec un GPU), DELAI_APPEL (délai
# d'un appel de modèle, 600 s), DELAI_ESSAI (durée maximale d'un essai,
# 1800 s), SCENARIO (un seul scénario).
#
# Le mode « réflexion » des modèles qui en ont un (Qwen3.5…) est coupé :
# sur processeur, un long raisonnement à chaque tour dépasse vite les
# délais, et les tâches du banc n'en ont pas besoin. REFLEXION=1 le garde.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
essais="${ESSAIS:-5}"
port="${PORT:-8089}"
rapport="${RAPPORT:-$root/docs/banc-resultats.md}"
llama="${LLAMA_SERVER:-llama-server}"
delai_appel="${DELAI_APPEL:-600}"
delai_essai="${DELAI_ESSAI:-1800}"
read -r -a extra <<< "${LLAMA_ARGS:-}"
reflexion=(--chat-template-kwargs '{"enable_thinking":false}')
[[ -n ${REFLEXION:-} ]] && reflexion=()
only=()
[[ -n ${SCENARIO:-} ]] && only=(--only "$SCENARIO")
[[ $# -gt 0 ]] || { echo "usage : scripts/banc.sh MODELE.gguf…"; exit 2; }
command -v "$llama" >/dev/null || { echo "$llama introuvable (llama.cpp)"; exit 2; }

cargo build -q --release -p hubio-eval
[[ -f $rapport ]] || printf '# Banc de petits modèles : résultats\n\nProduit par `scripts/banc.sh`. Voir docs/banc.md.\n\n' > "$rapport"

for gguf in "$@"; do
  nom="$(basename "$gguf" .gguf)"
  echo "== $nom"
  log="/tmp/banc-$nom.log"
  "$llama" -m "$gguf" --jinja --port "$port" -c 16384 "${reflexion[@]}" "${extra[@]}" >"$log" 2>&1 &
  pid=$!
  trap 'kill $pid 2>/dev/null || true' EXIT
  pret=
  for _ in $(seq 600); do
    kill -0 "$pid" 2>/dev/null || break
    curl -sf "http://127.0.0.1:$port/health" >/dev/null && { pret=1; break; }
    sleep 1
  done
  if [[ -z $pret ]]; then
    echo "llama-server ne répond pas pour $nom. Fin du journal ($log) :"
    tail -n 20 "$log"
    kill "$pid" 2>/dev/null || true
    continue
  fi
  # Un premier appel court donne la vitesse de la machine.
  debut=$(date +%s%N)
  curl -sf "http://127.0.0.1:$port/v1/chat/completions" -H 'Content-Type: application/json' \
    -d '{"messages":[{"role":"user","content":"Réponds juste : ok"}],"max_tokens":8}' >/dev/null || true
  echo "premier appel : $(( ($(date +%s%N) - debut) / 1000000 )) ms"
  {
    echo "_$(date -I), $essais essais, machine : $(uname -m), $(nproc) cœurs, llama-server ${LLAMA_ARGS:-sans option}${REFLEXION:+, réflexion gardée}_"
    echo
    (cd "$root" && "$root/target/release/hubio-eval" --model "http://127.0.0.1:$port" \
      --model-name "$nom" --trials "$essais" --timeout-s "$delai_essai" \
      --model-timeout-s "$delai_appel" "${only[@]}" --out /dev/stdout) || true
    echo
  } >> "$rapport"
  kill $pid 2>/dev/null || true
  wait $pid 2>/dev/null || true
done
echo "Rapport : $rapport"
