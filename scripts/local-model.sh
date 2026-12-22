#!/usr/bin/env bash
# Lance un vrai modèle local pour la démo : llama-server (llama.cpp) avec
# Gemma 4 E2B, le modèle par défaut provisoire de Hubio (voir
# os/files/usr/share/containers/systemd/hubio-llama.container).
#
#   scripts/local-model.sh PORT LOG_FILE   # rend la main quand le modèle répond
#
# - llama-server : celui du PATH, ou LLAMA_SERVER=/chemin/llama-server. S'il
#   manque, la dernière version précompilée pour Linux x64 (processeur) est
#   téléchargée depuis les versions de llama.cpp sur GitHub, dans
#   ~/.cache/hubio/llama.cpp.
# - Le modèle (HUBIO_GGUF, par défaut ggml-org/gemma-4-E2B-it-GGUF:Q4_0,
#   2,8 Go) est téléchargé par llama-server lui-même (option -hf) la première
#   fois, dans son cache (~/.cache/llama.cpp). HUBIO_GGUF peut aussi être un
#   fichier .gguf local.
# - LLAMA_ARGS : arguments en plus (par exemple « -ngl 99 » avec un GPU).
set -euo pipefail
port="${1:?port}"
log_file="${2:?log_file}"
gguf="${HUBIO_GGUF:-ggml-org/gemma-4-E2B-it-GGUF:Q4_0}"
cache="${XDG_CACHE_HOME:-$HOME/.cache}/hubio/llama.cpp"
read -r -a extra <<< "${LLAMA_ARGS:-}"

llama="${LLAMA_SERVER:-$(command -v llama-server || true)}"
[[ -z $llama && -x $cache/llama-server ]] && llama="$cache/llama-server"
if [[ -z $llama ]]; then
  echo "llama-server introuvable : téléchargement de llama.cpp (Linux x64) dans $cache…"
  url=$(curl -fsSL https://api.github.com/repos/ggml-org/llama.cpp/releases/latest \
    | grep -oE '"browser_download_url": *"[^"]*-bin-ubuntu-x64\.(zip|tar\.gz)"' \
    | head -1 | sed -E 's/.*"(https[^"]*)"/\1/')
  [[ -n $url ]] || {
    echo "Version précompilée introuvable. Installez llama.cpp (https://github.com/ggml-org/llama.cpp/releases)"
    echo "puis relancez avec LLAMA_SERVER=/chemin/llama-server."
    exit 1
  }
  tmp=$(mktemp -d)
  curl -fL --progress-bar "$url" -o "$tmp/llama.archive"
  mkdir -p "$tmp/x"
  if [[ $url == *.zip ]]; then
    python3 -m zipfile -e "$tmp/llama.archive" "$tmp/x"
  else
    tar -xzf "$tmp/llama.archive" -C "$tmp/x"
  fi
  bin=$(find "$tmp/x" -type f -name llama-server | head -1)
  [[ -n $bin ]] || { echo "llama-server absent de $url"; exit 1; }
  rm -rf "$cache"
  mkdir -p "$(dirname "$cache")"
  mv "$(dirname "$bin")" "$cache"
  chmod +x "$cache"/llama-* 2>/dev/null || true
  rm -rf "$tmp"
  llama="$cache/llama-server"
fi

if [[ -f $gguf ]]; then
  source=(-m "$gguf")
else
  source=(-hf "$gguf")
fi
echo "Modèle local : $gguf, par $llama (journal : $log_file)."
echo "La première fois, le modèle est téléchargé (environ 2,8 Go) : patientez."
# Les bibliothèques de llama.cpp précompilé sont à côté de l'exécutable.
LD_LIBRARY_PATH="$(dirname "$llama")${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
  "$llama" "${source[@]}" --jinja --host 127.0.0.1 --port "$port" \
  --ctx-size 8192 --parallel 1 \
  --chat-template-kwargs '{"enable_thinking":false}' \
  "${extra[@]}" > "$log_file" 2>&1 &
pid=$!
echo "$pid" > "$log_file.pid"
# Prêt quand /health répond 200 (le chargement suit le téléchargement).
for _ in $(seq 1800); do
  if curl -fs "http://127.0.0.1:$port/health" >/dev/null 2>&1; then
    echo "Modèle local prêt sur http://127.0.0.1:$port."
    exit 0
  fi
  kill -0 "$pid" 2>/dev/null || { echo "llama-server s'est arrêté :"; tail -20 "$log_file"; exit 1; }
  sleep 1
done
echo "llama-server n'a pas répondu en 30 minutes (voir $log_file)."
exit 1
