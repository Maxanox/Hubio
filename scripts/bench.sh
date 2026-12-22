#!/usr/bin/env bash
# Banc de petits modèles : pour chaque fichier GGUF donné, lance un
# llama-server, fait tourner tous les scénarios (5 essais par défaut) et
# ajoute le tableau au rapport.
#
#   scripts/bench.sh modeles/qwen3.5-4b-q4.gguf modeles/gemma-4-e4b-q4.gguf …
#
# Variables : TRIALS (5), PORT (8089), REPORT (docs/banc-resultats.md),
# LLAMA_SERVER (llama-server), LLAMA_ARGS (arguments en plus pour
# llama-server, par exemple « -ngl 99 » avec un GPU), CALL_TIMEOUT (délai
# d'un appel de modèle, 600 s), TRIAL_TIMEOUT (durée maximale d'un essai,
# 1800 s), SCENARIO (un seul scénario).
#
# Le mode « réflexion » des modèles qui en ont un (Qwen3.5…) est coupé :
# sur processeur, un long raisonnement à chaque tour dépasse vite les
# délais, et les tâches du banc n'en ont pas besoin. THINKING=1 le garde.
#
# llama-server tourne avec un seul emplacement (-np 1) : tout le contexte
# sert à la tâche et le cache du prompt reste au même endroit d'un tour à
# l'autre. À la fin, le script résume le journal de llama-server : tokens de
# prompt vraiment recalculés (le reste vient du cache) et vitesse de
# génération. Les modèles hybrides (Qwen3.5 : attention + couches
# récurrentes) réutilisent mal ce cache dans llama.cpp et recalculent souvent
# tout le prompt à chaque tour : c'est ce qui les rend lents sur processeur.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
trials="${TRIALS:-5}"
port="${PORT:-8089}"
report="${REPORT:-$root/docs/banc-resultats.md}"
llama="${LLAMA_SERVER:-llama-server}"
call_timeout="${CALL_TIMEOUT:-600}"
trial_timeout="${TRIAL_TIMEOUT:-1800}"
read -r -a extra <<< "${LLAMA_ARGS:-}"
thinking=(--chat-template-kwargs '{"enable_thinking":false}')
[[ -n ${THINKING:-} ]] && thinking=()
only=()
[[ -n ${SCENARIO:-} ]] && only=(--only "$SCENARIO")
[[ $# -gt 0 ]] || { echo "usage : scripts/bench.sh MODELE.gguf…"; exit 2; }
command -v "$llama" >/dev/null || { echo "$llama introuvable (llama.cpp)"; exit 2; }

# Résumé du journal de llama-server : lignes « prompt eval time = X ms / N
# tokens » (prompt recalculé) et « eval time = X ms / N tokens » (génération).
summarize_log() {
  awk '
    /prompt eval time =/ { for (i = 1; i <= NF; i++) { if ($i == "=") pm += $(i+1); if ($i == "/") pn += $(i+1) } ; next }
    /eval time =/        { for (i = 1; i <= NF; i++) { if ($i == "=") gm += $(i+1); if ($i == "/") gn += $(i+1) } }
    END {
      if (pn + gn == 0) { print "journal de llama-server : pas de mesures"; exit }
      printf "llama-server : prompt recalculé %d tokens en %.1f s (%.0f tok/s) ; génération %d tokens en %.1f s (%.1f tok/s)\n",
        pn, pm / 1000, pn / (pm / 1000 + 1e-9), gn, gm / 1000, gn / (gm / 1000 + 1e-9)
    }' "$1"
}

cargo build -q --release -p hubio-eval
[[ -f $report ]] || printf '# Banc de petits modèles : résultats\n\nProduit par `scripts/bench.sh`. Voir docs/banc.md.\n\n' > "$report"

for gguf in "$@"; do
  name="$(basename "$gguf" .gguf)"
  echo "== $name"
  log="/tmp/banc-$name.log"
  "$llama" -m "$gguf" --jinja --port "$port" -c 16384 -np 1 "${thinking[@]}" "${extra[@]}" >"$log" 2>&1 &
  pid=$!
  trap 'kill $pid 2>/dev/null || true' EXIT
  ready=
  for _ in $(seq 600); do
    kill -0 "$pid" 2>/dev/null || break
    curl -sf "http://127.0.0.1:$port/health" >/dev/null && { ready=1; break; }
    sleep 1
  done
  if [[ -z $ready ]]; then
    echo "llama-server ne répond pas pour $name. Fin du journal ($log) :"
    tail -n 20 "$log"
    kill "$pid" 2>/dev/null || true
    continue
  fi
  # Un premier appel court donne la vitesse de la machine.
  started=$(date +%s%N)
  curl -sf "http://127.0.0.1:$port/v1/chat/completions" -H 'Content-Type: application/json' \
    -d '{"messages":[{"role":"user","content":"Réponds juste : ok"}],"max_tokens":8}' >/dev/null || true
  echo "premier appel : $(( ($(date +%s%N) - started) / 1000000 )) ms"
  {
    echo "_$(date -I), $trials essais, machine : $(uname -m), $(nproc) cœurs, llama-server ${LLAMA_ARGS:-sans option}${THINKING:+, réflexion gardée}_"
    echo
    (cd "$root" && "$root/target/release/hubio-eval" --model "http://127.0.0.1:$port" \
      --model-name "$name" --trials "$trials" --timeout-s "$trial_timeout" \
      --model-timeout-s "$call_timeout" "${only[@]}" --out /dev/stdout) || true
    echo
  } >> "$report"
  kill $pid 2>/dev/null || true
  wait $pid 2>/dev/null || true
  summarize_log "$log"
done
echo "Rapport : $report"
