#!/usr/bin/env bash
# Démo de la tranche verticale sur votre machine (Linux ou WSL2) :
# le cœur, hubio-modeld, les agents déclaratifs et le shell, avec un dossier
# personnel de démo (rien n'est touché dans votre vrai dossier personnel).
#
# Modèle : HUBIO_MODEL=gemma lance un vrai modèle local (Gemma 4 E2B par
# llama-server, téléchargés la première fois : scripts/local-model.sh) ;
# HUBIO_MODEL=http://127.0.0.1:8080 (un llama-server lancé avec --jinja) ou
# unix:/chemin/llama.sock en utilise un déjà lancé. HUBIO_MODEL=gemini (ou
# mistral, groq, gemini:<modèle>) choisit ce fournisseur dans le nuage, avec
# la clé enregistrée dans Settings › Cloud provider. HUBIO_MODEL=simulated :
# un modèle simulé (scripts/demo-model.toml) joue quelques demandes connues.
# Sans HUBIO_MODEL, la démo reprend le modèle de la fois précédente (gardé
# dans $demo/model) ; la toute première fois, le modèle simulé.
#
# Le dossier de démo est gardé d'un redémarrage à l'autre
# (~/.local/state/hubio-demo) : dans /tmp, Ubuntu sous WSL l'effaçait à chaque
# démarrage, et avec lui la clé, les réglages et le choix du modèle.
#
#   scripts/demo.sh              # shell Servo (compile Servo la première fois)
#   scripts/demo.sh compositor   # shell Servo en plein écran dans le compositeur Hubio
#   scripts/demo.sh headless     # shell en mode texte
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
mode="${1:-servo}"
engine="$mode"
# « compositeur » : l'ancien nom du mode, gardé.
[[ $mode == compositeur ]] && mode=compositor
[[ $mode == compositor ]] && engine=servo
demo="${HUBIO_DEMO_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/hubio-demo}"
socket="$demo/hubio.sock"

# L'ancien dossier de démo (/tmp/hubio-demo), repris une fois s'il existe
# encore : clé, réglages, agents, apps et docs.
if [[ -z "${HUBIO_DEMO_DIR:-}" && ! -e "$demo" && -d /tmp/hubio-demo/state ]]; then
  mkdir -p "$(dirname "$demo")"
  cp -a /tmp/hubio-demo "$demo"
  rm -f "$demo"/*.sock "$demo/demo.lock"
  echo "Dossier de démo repris de /tmp/hubio-demo : $demo"
fi
mkdir -p "$demo/home/Downloads"
# Une seule démo à la fois par dossier : une seconde effacerait les sockets
# de la première (modeld.sock, hubio.sock), qui resterait ouverte mais
# injoignable (« hubio-modeld unreachable: No such file or directory »).
# Le verrou tombe avec le processus, même s'il est tué.
if command -v flock >/dev/null; then
  exec {lock}>"$demo/demo.lock"
  if ! flock -n "$lock"; then
    echo "Une démo tourne déjà avec $demo : fermez-la d'abord (ou HUBIO_DEMO_DIR=… pour une autre)."
    exit 1
  fi
fi
for f in electricity-bill.pdf holidays.jpg internship-report.pdf playlist.mp3 notes.md archive.zip; do
  [[ -e "$demo/home/Downloads/$f" ]] || echo "demo file: $f" > "$demo/home/Downloads/$f"
done
# Docs et projets de démonstration (app Docs, agent Folder summaries), une
# seule fois : ce que tu modifies d'une démo à l'autre est gardé.
# (.notes-demo-en : le repère d'avant que les notes deviennent des docs ;
# le cœur déplace alors lui-même ~/Documents/Notes.)
if [[ ! -e "$demo/home/.docs-demo-en" && ! -e "$demo/home/.notes-demo-en" ]]; then
  cp -r "$root/os/files/usr/share/hubio/demo-home/." "$demo/home/"
  touch "$demo/home/.docs-demo-en"
fi

# Sous WSL, Mesa choisit Zink (Vulkan), qui échoue (« ZINK: failed to choose
# pdev ») : on passe en rendu logiciel (llvmpipe), sauf choix explicite
# (LIBGL_ALWAYS_SOFTWARE=0, ou GALLIUM_DRIVER=d3d12 pour le GPU de Windows).
if grep -qi microsoft /proc/version 2>/dev/null \
  && [[ -z "${LIBGL_ALWAYS_SOFTWARE:-}" && -z "${GALLIUM_DRIVER:-}" ]]; then
  export LIBGL_ALWAYS_SOFTWARE=1
  echo "WSL : rendu logiciel (LIBGL_ALWAYS_SOFTWARE=1)."
fi

# L'interface SvelteKit, compilée en fichiers statiques (ui/build) : à la
# première fois, puis dès qu'un fichier de ui/ est plus récent que le build.
if [[ ! -f "$root/ui/build/index.html" || -n "${HUBIO_UI_REBUILD:-}" ]] \
  || [[ -n "$(find "$root/ui/src" "$root/ui/package.json" -newer "$root/ui/build/index.html" -print -quit)" ]]; then
  command -v npm >/dev/null || { echo "Node.js et npm sont nécessaires pour compiler l'interface (ui/)."; exit 1; }
  (cd "$root/ui" && npm ci --silent && npm run build --silent)
fi

features=()
[[ $engine == servo ]] && features=(--features servo)
cargo build -q -p hubio-core -p hubio-models -p hubio-agent -p hubio-registry -p hubio-stored -p hubio-web -p hubio-mcp
cargo build -q -p hubio-shell "${features[@]}"
[[ $mode == compositor ]] && cargo build -q -p hubio-compositor

# hubio-modeld : le seul qui parle au modèle. Hors de l'image, il accepte
# tous les pairs.
# Le modèle : celui demandé, sinon celui de la fois précédente.
model_file="$demo/model"
if [[ -z "${HUBIO_MODEL:-}" && -s $model_file ]]; then
  HUBIO_MODEL=$(<"$model_file")
  echo "Modèle de la démo précédente : $HUBIO_MODEL (--model simulated pour le modèle simulé)."
fi
[[ ${HUBIO_MODEL:-} == scripted ]] && HUBIO_MODEL=simulated
if [[ -n "${HUBIO_MODEL:-}" ]]; then
  echo "$HUBIO_MODEL" > "$model_file"
fi
[[ ${HUBIO_MODEL:-} == simulated ]] && HUBIO_MODEL=""
model_socket="$demo/modeld.sock"
rm -f "$model_socket"
llama_pid=""
cloud=()
if [[ "${HUBIO_MODEL:-}" == gemma || "${HUBIO_MODEL:-}" == local ]]; then
  llama_port="${HUBIO_LLAMA_PORT:-8089}"
  "$root/scripts/local-model.sh" "$llama_port" "$demo/llama.log"
  llama_pid=$(cat "$demo/llama.log.pid")
  provider="openai:http://127.0.0.1:$llama_port"
elif [[ "${HUBIO_MODEL:-}" =~ ^(unix:|https?://) ]]; then
  provider="openai:$HUBIO_MODEL"
elif [[ -n "${HUBIO_MODEL:-}" ]]; then
  # Un fournisseur dans le nuage (gemini, mistral, groq, anthropic, openai, openrouter, custom, éventuellement
  # gemini:<modèle>) : choisi comme dans Settings › Cloud provider, avec la
  # clé enregistrée là. hubio-modeld veut un fournisseur local : le modèle
  # simulé, mais le cœur ne l'appelle jamais (« pas de modèle local » posé
  # plus bas) ; une tâche privée demande avant d'aller dans le nuage.
  provider="scripted:$root/scripts/demo-model.toml"
  cloud=(--cloud "$HUBIO_MODEL")
  echo "Modèle dans le nuage : $HUBIO_MODEL (clé : Settings › Cloud provider)."
else
  provider="scripted:$root/scripts/demo-model.toml"
  echo "Modèle simulé (cargo dev demo --model gemini, ou --model gemma, pour un vrai modèle ; gardé pour les démos suivantes)."
fi
# --state : le fournisseur dans le nuage et sa clé, choisis dans la page
# Réglages, gardés d'une démo à l'autre (fichier 0600).
# Son journal va dans $demo/modeld.log. S'il s'arrête pendant la démo, on
# le dit (avec la fin du journal) et on le relance : sinon chaque message à
# Hubio finirait en « hubio-modeld unreachable ».
model_log="$demo/modeld.log"
: > "$model_log"
(
  child=""
  trap '[[ -n $child ]] && kill "$child" 2>/dev/null; exit 0' TERM INT
  while :; do
    "$root/target/debug/hubio-modeld" --socket "$model_socket" --provider "$provider" \
      --state "$demo/modeld" "${cloud[@]}" --peer any 2>>"$model_log" &
    child=$!
    code=0
    wait "$child" || code=$?
    # Pas même démarré : le script le dit plus bas, sans relancer en boucle.
    [[ -S $model_socket ]] || exit 1
    echo "hubio-modeld s'est arrêté (code $code) ; fin de $model_log :" >&2
    tail -n 15 "$model_log" >&2
    echo "hubio-modeld relancé." >&2
    sleep 1
  done
) &
pids=($! $llama_pid)
trap 'kill "${pids[@]}" 2>/dev/null || true' EXIT
for _ in $(seq 100); do [[ -S $model_socket ]] && break; sleep 0.1; done
if [[ ! -S $model_socket ]]; then
  echo "hubio-modeld n'a pas démarré ; fin de $model_log :"
  tail -n 15 "$model_log"
  exit 1
fi
echo "Journal de hubio-modeld : $model_log"

# Le Store : un registre signé local ($demo/registry, clés à part dans
# $demo/registry-keys), créé une fois, où l'on publie examples/store/ (une
# nouvelle version dès qu'un exemple change de version). hubio-stored le sert
# au cœur, qui vérifie tout avec la racine 1.root.json (comme celle de
# l'image). Voir docs/store.md.
version_of() { sed -n 's/^version = "\(.*\)"/\1/p' "$1/hubio.toml" 2>/dev/null; }
registry="$demo/registry"
registry_tool=("$root/target/debug/hubio-registry")
if [[ ! -f "$registry/1.root.json" ]]; then
  "${registry_tool[@]}" init "$registry" --keys "$demo/registry-keys" --name "Hubio (demo)" >/dev/null
  "${registry_tool[@]}" delegate "$registry" atelier --keys "$demo/registry-keys" \
    --prefix org.atelier --publisher "Atelier Exemple" >/dev/null
fi
for pkg in "$root"/examples/store/*/; do
  id=$(basename "$pkg")
  [[ -f "$registry/packages/$id/$(version_of "$pkg").hubio" ]] && continue
  publisher=()
  [[ $id == org.atelier.* ]] && publisher=(--publisher atelier)
  "${registry_tool[@]}" publish "$registry" "$pkg" --keys "$demo/registry-keys" "${publisher[@]}" >/dev/null
done
# timestamp.json expire en 7 jours : on le re-signe à chaque démo.
"${registry_tool[@]}" resign "$registry" --keys "$demo/registry-keys"
stored_socket="$demo/stored.sock"
"$root/target/debug/hubio-stored" --socket "$stored_socket" --registry "file:$registry" &
pids+=($!)
# hubio-webd : la recherche et la lecture du Web des agents (web_search,
# web_read), sans clé d'API ; le moteur se choisit dans Settings › Web
# search. Son journal va dans $demo/webd.log.
webd_socket="$demo/webd.sock"
rm -f "$webd_socket"
"$root/target/debug/hubio-webd" --socket "$webd_socket" 2>>"$demo/webd.log" &
pids+=($!)

# Une socket laissée par une démo précédente ferait croire que le cœur est
# déjà prêt : on l'efface, puis on attend que hubiod la recrée.
rm -f "$socket"
# Hors de l'image, les processus n'ont pas d'unité systemd Hubio : le cœur
# croit le champ « component » des requêtes (mode développement).
"$root/target/debug/hubiod" --socket "$socket" --components "$root/components" \
  --user-agents "$demo/agents" --user-apps "$demo/apps" --user-services "$demo/services" --audit "$demo/audit.jsonl" --state "$demo/state" --home "$demo/home" --identity declared \
  --modeld "$model_socket" --webd "$webd_socket" --store-root "$registry/1.root.json" --stored "$stored_socket" &
pids+=($!)
# hubio-mcpd: agents that run elsewhere (Claude Code, Claude Desktop) drive
# this Hubio once connected in Settings › Connected agents
# (docs/connected-agents.md). This machine only. Its log: $demo/mcpd.log.
"$root/target/debug/hubio-mcpd" --socket "$socket" --offer-stdio 2>>"$demo/mcpd.log" &
pids+=($!)
for _ in $(seq 100); do [[ -S $socket ]] && break; sleep 0.1; done
[[ -S $socket ]] || { echo "hubiod n'a pas démarré (pas de socket $socket)."; exit 1; }
# Où tournent les modèles, d'après le modèle de la démo : avec un
# fournisseur dans le nuage, tout va au nuage et il n'y a pas de modèle
# local (le modèle simulé ne répond jamais à la place de Gemini) ; sinon,
# tout va au modèle local (simulé ou Gemma).
if [[ ${#cloud[@]} -gt 0 ]]; then where=cloud; else where=local; fi
python3 - "$socket" "$where" <<'PY' || echo "Réglage des modèles non posé : choisissez-le dans Settings."
import json, socket, sys
def call(method, params=None):
    s = socket.socket(socket.AF_UNIX)
    s.connect(sys.argv[1])
    body = {"method": method}
    if params is not None:
        body["params"] = params
    s.sendall((json.dumps(body) + "\n").encode())
    answer = json.loads(s.makefile().readline())
    if not answer.get("ok"):
        sys.exit(f"{method} : {answer.get('error')}")
    return answer["result"]
models = call("get_settings")["models"]
wanted = {"prefer": sys.argv[2], "local": sys.argv[2] == "local"}
if any(models.get(k) != v for k, v in wanted.items()):
    models.update(wanted)
    call("set_settings", {"models": models})
PY

# Settings › Safety (docs/securite.md) : HUBIO_SAFETY=strict|balanced|open
# pose ce profil ; open-all lève aussi les cases rouges. Sans lui, le profil
# déjà choisi reste (gardé dans $demo/state/settings.json). Choisir un
# modèle dans le nuage n'implique jamais Open.
if [[ -n ${HUBIO_SAFETY:-} ]]; then
  python3 - "$socket" "$HUBIO_SAFETY" <<'PY' || echo "Profil de sécurité non posé : choisissez-le dans Settings › Safety."
import json, socket, sys
def call(method, params=None):
    s = socket.socket(socket.AF_UNIX)
    s.connect(sys.argv[1])
    s.sendall((json.dumps({"method": method, "params": params or {}}) + "\n").encode())
    answer = json.loads(s.makefile().readline())
    if not answer.get("ok"):
        sys.exit(f"{method} : {answer.get('error')}")
    return answer["result"]
wanted = sys.argv[2]
profile = "open" if wanted == "open-all" else wanted
call("set_safety", {"profile": profile})
if wanted == "open-all":
    call("set_safety", {"lift_red": True, "confirm_red": True})
print(f"Settings › Safety : {wanted}")
PY
fi

# Apps Web (YouTube, Twitch, Spotify) : des apps externes, installées comme
# depuis un téléchargement, puis mises à jour quand la version de l'exemple
# change. Leurs droits Web s'approuvent depuis la page Apps avant de les
# ouvrir (de nouveau après une mise à jour qui en demande plus). Voir
# docs/apps-web.md.
mkdir -p "$demo/home/Downloads/apps-web"
for app in "$root"/examples/web-apps/*/; do
  id=$(basename "$app")
  [[ "$(version_of "$demo/apps/$id")" == "$(version_of "$app")" ]] && continue
  rm -rf "$demo/home/Downloads/apps-web/$id"
  cp -r "$app" "$demo/home/Downloads/apps-web/"
  python3 - "$socket" "~/Downloads/apps-web/$id" <<'PY' || echo "App Web $id non installée."
import json, socket, sys
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
s.sendall((json.dumps({"method": "install_component", "params": {"source": sys.argv[2]}}) + "\n").encode())
answer = json.loads(s.makefile().readline())
if not answer.get("ok"):
    sys.exit(f"install_component : {answer.get('error')}")
PY
done

# Les agents déclaratifs (hubio.toml + AGENTS.md) : la boucle de Hubio, dans
# hubio-agent-run. Ils n'ont pas accès au dossier de démo : c'est le cœur qui
# exécute leurs outils. Le superviseur lance un processus par agent, ceux du
# système (components/) comme ceux que vous créez depuis l'interface
# ($demo/agents, gardés d'une démo à l'autre).
HUBIO_SOCKET="$socket" "$root/target/debug/hubio-agent-run" --supervise \
  --components "$root/components" --components "$demo/agents" &
supervisor=$!
pids+=($supervisor)
trap 'pkill -P "$supervisor" 2>/dev/null; kill "${pids[@]}" 2>/dev/null || true' EXIT

echo "Dossier de démo : $demo/home (Downloads → Documents)"
echo "Demandez à Hubio, depuis l'accueil : « Tidy up my downloads » ou « Write a doc about my projects », puis approuvez les demandes du thread. Le doc apparaît dans l'app Docs."
echo "Vos agents (créer, modifier, supprimer) : page Agents → Gérer, gardés dans $demo/agents."
echo "Ou : « Make me a dashboard app » (elle lit) ou « Make me a notebook app » (elle écrit et met à la corbeille). L'app générée apparaît dans l'accueil (gardée dans $demo/apps) ; approuve ses droits, puis ouvre-la."
shell=("$root/target/debug/hubio-shell" --engine "$engine" --socket "$socket"
  --ui "$root/ui/build" --components "$root/components" --user-apps "$demo/apps"
  --web-data "$demo/web")
if [[ $mode == compositor ]]; then
  echo "Compositeur : Ctrl+Alt+H revient au shell, Ctrl+Alt+Retour arrière quitte."
  # Steam (dans gamescope) apparaît dans les apps si les deux sont installés.
  natives=()
  if command -v gamescope >/dev/null && command -v steam >/dev/null; then
    natives=(--native-apps "$root/os/files/usr/share/hubio/native-apps")
  fi
  # HUBIO_GPUI_LAB=1: the pieces of experiments/gpui (Pulse above native apps,
  # lock screen on Ctrl+Alt+L, password "hubio", window switcher on Alt+Tab).
  lab=()
  if [[ -n ${HUBIO_GPUI_LAB:-} ]]; then
    (cd "$root/experiments/gpui" && cargo build --release)
    piece="$root/experiments/gpui/target/release/hubio-gpui-lab"
    lab=(--overlay "$piece pulse" --lock "$piece lock" --switcher "$piece switcher")
  fi
  "$root/target/debug/hubio-compositor" "${natives[@]}" "${lab[@]}" -- "${shell[@]}"
else
  "${shell[@]}"
fi
