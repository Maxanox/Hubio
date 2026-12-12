<div align="center">

<img src="docs/img/readme/hero.webp" alt="Hubio : le Web comme langage de l'expérience, les agents comme citoyens du système" width="100%">

# Hubio

**Un système d'exploitation Web-native et agent-native.**

[![CI](https://github.com/Maxanox/Hubio/actions/workflows/ci.yml/badge.svg)](https://github.com/Maxanox/Hubio/actions/workflows/ci.yml)
[![Licence Apache-2.0](https://img.shields.io/badge/licence-Apache--2.0-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-surtout-orange.svg?logo=rust)
![Phase](https://img.shields.io/badge/phase-1%20%C2%B7%20prototype-yellow.svg)

[La vision](#la-vision) ·
[Les principes](#les-principes) ·
[Les composants](#un-modèle-de-composants-unifié) ·
[L'architecture cible](#larchitecture-cible) ·
[Le prototype](#le-prototype-phase-1) ·
[La feuille de route](#la-feuille-de-route) ·
[Essayer](#essayer)

</div>

---

## La vision

Aujourd'hui, l'ordinateur est coupé en deux. D'un côté, le système
d'exploitation gère le matériel, les fichiers et les fenêtres. De l'autre, le
navigateur fait tourner le Web dans une application à part. L'IA, elle, arrive
après coup, sous forme d'assistant posé par-dessus.

Hubio part d'une autre idée : **il n'y a plus de navigateur, le moteur Web est
le moteur de rendu et d'exécution du système tout entier**. Et les agents ne
sont pas des applications privilégiées : ce sont des composants de première
classe, avec une identité, des permissions explicites, un cycle de vie et un
historique de leurs actions.

<p align="center">
  <img src="docs/img/readme/vision.webp" alt="Aujourd'hui des silos et une IA posée par-dessus ; avec Hubio un seul environnement où le Web est le runtime et où humains, applications et agents partagent un modèle commun" width="100%">
</p>

Dans Hubio, on ne passe plus d'un logiciel à l'autre : on navigue entre des
**ressources** et des **contextes de travail**. Le code d'un projet, sa
documentation, ses logs et ses tickets font partie d'un même espace, et on peut
en afficher plusieurs côte à côte quand c'est utile. La spatialisation est un
outil, pas le paradigme principal.

> Ce projet ne cherche pas à faire une distribution Linux avec un bureau en
> HTML. Il explore un nouveau paradigme, où humains, applications et agents
> partagent un même environnement fondé sur des ressources et des capabilities.

## Les principes

| | Principe | Ce que ça veut dire |
|---|---|---|
| 🌐 | **Web-native, pas Web-wrapped** | Le Web est au cœur du système, pas une interface posée sur un OS classique |
| 🤖 | **Agent-native, pas AI-added** | Les agents font partie des abstractions de base dès le départ |
| 🔑 | **Capabilities plutôt qu'autorité ambiante** | Un composant n'a que les droits qu'on lui a explicitement donnés |
| 🧱 | **Modularité et isolation** | Applications, agents et services sont isolés les uns des autres |
| 🔀 | **Indépendance des modèles** | Aucun fournisseur d'IA n'est indispensable ; modèles locaux, cloud ou plusieurs à la fois |
| 🧑 | **L'humain garde la main** | Les actions sensibles demandent une approbation, tout est audité, tout peut être arrêté |
| 🪂 | **Dégradation gracieuse** | L'OS reste utilisable sans Internet, sans modèle IA, et même si le moteur Web tombe |
| ✨ | **Unifier avant de copier l'existant** | Les conventions héritées ne sont pas des contraintes par défaut |

## Un modèle de composants unifié

Le **composant** est l'unité de base de Hubio. Il en existe quatre sortes, qui
partagent toutes le même socle.

<p align="center">
  <img src="docs/img/readme/composants.webp" alt="Les quatre sortes de composants (application, agent, service, orchestrateur), les dix primitives communes et le manifeste hubio.toml" width="100%">
</p>

Chaque composant se décrit dans un manifeste `hubio.toml` de sept champs. Une
**capability** s'écrit `type:portée:action`, par exemple
`fs:~/Downloads:read`. Un composant ne peut rien faire qui ne soit pas déclaré
dans son manifeste.


### L'autonomie des agents, décidée capability par capability

On parle à **Hubio**, l'agent du système, qui lance des **sous-agents** : un
thread est la conversation avec l'un d'eux. Chaque réponse d'agent a des
**limites** réglables (pas, durée, dépense dans le nuage). Chaque demande
passe par la politique d'autonomie, qui
répond *autorisé*, *demander* ou *refusé*, et tout finit dans un journal
d'audit chaîné.

<p align="center">
  <img src="docs/img/readme/autonomie.webp" alt="Une demande de capability passe par le manifeste, la tâche et son budget, puis la politique qui répond autorisé, demander ou refusé ; tout finit dans l'audit chaîné" width="100%">
</p>

### Au-dessus des fichiers, un graphe de ressources

À terme, Hubio maintient un graphe des ressources et de leurs relations : un
fichier appartient à un projet, un commit modifie des fichiers, un ticket
concerne un commit, un agent travaille sur un ensemble de ressources. Ce graphe
ne remplace pas le système de fichiers, il donne du contexte aux applications
et aux agents.

<p align="center">
  <img src="docs/img/readme/graphe.webp" alt="Graphe de ressources : un projet contient des fichiers, un commit les modifie, un ticket concerne le commit, un agent travaille sur le projet" width="100%">
</p>

## L'architecture cible

Hubio s'organise en cinq couches. Les applications et les agents ne parlent
jamais directement au noyau : ils passent par **l'interface Hubio**, décrite en
[WIT](wit/hubio.wit). C'est ce qui permettra de changer de noyau sans les
réécrire.

<p align="center">
  <img src="docs/img/readme/architecture.webp" alt="Architecture cible en cinq couches : Experience Layer, Unified Web Runtime, Agent Runtime, interface Hubio en WIT, System Services et noyau" width="100%">
</p>

| Couche | Rôle | Pistes techniques |
|---|---|---|
| **Experience Layer** | Navigation dans les ressources, contextes de travail, dialogue avec les agents, suivi des tâches | HTML, CSS, TypeScript, WebAssembly |
| **Unified Web Runtime** | Le moteur de rendu et d'exécution de tout le système, pas un navigateur en plein écran | [Servo](https://servo.org/) (en essai), repli WPE WebKit ; composition avec [Smithay](https://github.com/Smithay/smithay) |
| **Agent Runtime** | Exécuter les agents, quels que soient leur moteur et leur modèle | Indépendant des fournisseurs ; [MCP](https://modelcontextprotocol.io/) seulement comme adaptateur d'interop |
| **System Services** | Identité, capabilities, IPC, tâches, cycle de vie, audit | Rust, [Wasmtime](https://wasmtime.dev/) et WIT pour les composants isolés |
| **Noyau** | Matériel et isolation | Linux (Fedora bootc, systemd, Landlock, seccomp), puis [Asterinas](https://github.com/asterinas/asterinas) ou [Redox](https://www.redox-os.org/) |

### Pourquoi partir de Linux

Écrire tout de suite un noyau, un moteur Web, un runtime d'agents et une
nouvelle interface serait hors de portée. Hubio part donc de **Fedora en mode
image (bootc)**, sans environnement de bureau : on garde le noyau, systemd et
les pilotes, et on remplace seulement la couche bureau et session par les
services Hubio en Rust. Comme rien ne parle à Linux en dehors de l'interface
Hubio, la phase 4 pourra remplacer ce socle par un noyau Rust.

## Le prototype (phase 1)

Ce dépôt contient une **tranche verticale** qui tourne dans QEMU : on démarre,
le shell s'affiche, une app s'ouvre, et un agent range des fichiers en
demandant l'approbation de l'utilisateur, chaque action étant inscrite au
journal d'audit.

<p align="center">
  <img src="docs/img/readme/prototype.webp" alt="Le prototype dans une VM QEMU Fedora bootc : hubio-shell, le démon hubiod et les composants, reliés en JSON sur socket Unix" width="100%">
</p>

Voici le parcours complet de la démonstration :

<p align="center">
  <img src="docs/img/readme/demo.webp" alt="Diagramme de séquence de la démonstration : création de la tâche, lecture autorisée, déplacement approuvé par l'utilisateur, audit" width="100%">
</p>

La vraie interface du prototype, rendue par Servo lors du premier passage de l'essai
(8 décembre 2026) :

<p align="center">
  <img src="docs/img/ui-shadcn-servo-2026-12-08.png" alt="Interface du prototype Hubio (SvelteKit + shadcn-svelte) rendue par Servo : panneaux Tâches, À approuver et Journal d'audit" width="600">
</p>

Depuis le 10 décembre 2026, le shell s'ouvre sur un **accueil** centré sur
Hubio, l'agent natif : on lui parle, il lance des threads confiés aux autres
agents, et l'accueil les range par état (t'attendent, en cours, inactifs,
résolus). Les apps tournent dans le même moteur que l'accueil, une vue isolée par app. Voir
[docs/accueil.md](docs/accueil.md). L'app de référence est **Notes**, des notes
en Markdown partagées avec les agents : [docs/ecrire-une-app.md](docs/ecrire-une-app.md)
explique comment écrire une app en la suivant.

<p align="center">
  <img src="docs/img/accueil-hubio-servo-2026-12-10.webp" alt="L'accueil de Hubio rendu par Servo : l'agent natif Hubio, sa réponse, et un thread qui attend un accord" width="600">
</p>

Où en est l'essai Servo : la compilation, l'affichage de `hubio://ui/` et
l'appel `fetch("hubio://core/ping")` fonctionnent. Restent à valider le
démarrage dans QEMU et la saisie clavier et souris. Le détail est dans
[docs/essai-servo.md](docs/essai-servo.md).

### Organisation du dépôt

| Dossier | Rôle |
|---|---|
| [`crates/hubio-manifest`](crates/hubio-manifest) | Lecture et validation de `hubio.toml` et des capabilities `type:portée:action` |
| [`crates/hubio-protocol`](crates/hubio-protocol) | Les messages du protocole (JSON sur socket Unix) et le client synchrone, pour parler au cœur sans dépendre de lui |
| [`crates/hubio-agent-events`](crates/hubio-agent-events) | Le protocole d'événements des agents, inspiré d'AG-UI : ce que fait un agent sur une tâche, traduit pour l'interface en fil (cycle de vie, messages, appels d'outils, approbations, état en JSON Patch) |
| [`crates/hubio-models`](crates/hubio-models) | Les fournisseurs de modèles (compatible OpenAI pour `llama-server`, simulé pour les tests) et le démon `hubio-modeld`, seul détenteur des clés et du réseau |
| [`crates/hubio-core`](crates/hubio-core) | Le cœur : politique d'autonomie, tâches et budgets, audit chaîné, IPC JSON sur socket Unix, démon `hubiod` |
| [`crates/hubio-agent`](crates/hubio-agent) | Le harness des agents : la boucle (machine d'états sans entrée-sortie, reprise par rejeu), son pilote, et le lanceur `hubio-agent-run` (une unité systemd par agent) |
| [`crates/hubio-agent-sorter`](crates/hubio-agent-sorter) | L'agent de la tranche verticale : range `~/Downloads` dans `~/Documents`, chaque déplacement approuvé et audité |
| [`crates/hubio-eval`](crates/hubio-eval) | Les bancs : scénarios de bout en bout dans [`scenarios/`](scenarios) (dont injection), avec un modèle simulé (CI) ou réel ([docs/banc.md](docs/banc.md)) |
| [`crates/hubio-shell`](crates/hubio-shell) | Le shell : moteur Web derrière le trait `UiEngine` (Servo en essai, WPE WebKit en repli), pont `hubio://` vers le cœur |
| [`crates/hubio-compositor`](crates/hubio-compositor) | Le compositeur Wayland (Smithay) : le shell en plein écran sans bureau, les apps par-dessus ; dans une fenêtre ou directement sur l'écran (DRM/KMS) |
| [`ui/`](ui) | L'interface du shell en SvelteKit (framework officiel de l'UI Hubio), compilée en fichiers statiques et servie par `hubio://ui/` |
| [`components/`](components) | Les composants d'exemple, un dossier par id avec son `hubio.toml` |
| [`wit/hubio.wit`](wit/hubio.wit) | La spec de l'interface Hubio (référence ; le prototype la transporte en JSON) |
| [`os/`](os) | L'image système Fedora bootc 45 et les scripts QEMU. Seul ce dossier connaît Fedora |
| [`docs/`](docs) | [Décisions](docs/decisions.md), [architecture du harness](docs/architecture-harness.md), [étiquettes, plan et annulation](docs/etiquettes.md), [réglages et fournisseurs de modèles](docs/reglages.md), [événements d'agents](docs/evenements-agents.md), [shell isolé des agents](docs/shell-isole.md), [écrire une app](docs/ecrire-une-app.md), [apps Web](docs/apps-web.md), [visiter une page du Web](docs/visite.md), [bancs](docs/banc.md), [essai Servo](docs/essai-servo.md) et [compositeur](docs/compositeur.md) |

Deux règles tiennent l'architecture : **seul `hubio-shell` dépend de Servo**
(et seulement avec l'option `servo`), et **aucune app ni aucun agent ne parle à
Linux** en dehors de l'interface Hubio.

## La feuille de route

<p align="center">
  <img src="docs/img/readme/feuille-de-route.webp" alt="Feuille de route en quatre phases : prototype du paradigme, runtime de composants, intégration agentique, autonomie système" width="100%">
</p>

Les grandes questions encore ouvertes : la représentation des contextes et de
la navigation, la place de la recherche universelle, l'organisation des
mémoires d'agents, la distribution et la mise à jour des composants. Les
décisions déjà prises sont dans [docs/decisions.md](docs/decisions.md).

## Essayer

Toutes les tâches du dépôt passent par une CLI de développement,
`hubio-dev-cli` (crate `crates/hubio-dev-cli`), qui lance les scripts de
`os/` et `scripts/` :

```sh
cargo dev doctor          # vérifie podman, QEMU, OVMF, KVM, llama-server…
cargo dev demo headless   # la démo (servo, compositor ou headless)
cargo dev image           # l'image système et son disque qcow2
cargo dev vm              # démarre le disque dans QEMU
cargo dev ssh             # session root dans la VM
cargo dev bench modeles/*.gguf --trials 5
cargo dev check           # format, clippy et tests, comme la CI
```

`cargo dev` marche sans rien installer. Pour l'avoir partout, avec
l'autocomplétion zsh :

```sh
cargo install --path crates/hubio-dev-cli
mkdir -p ~/.zfunc && hubio-dev-cli completions zsh > ~/.zfunc/_hubio-dev-cli
# dans ~/.zshrc, avant compinit : fpath=(~/.zfunc $fpath)
```

La démo complète (cœur, agent de rangement et shell Servo), avec un dossier
personnel de démo dans `/tmp/hubio-demo`. Il faut Rust et Node.js 22 (pour
compiler l'interface SvelteKit, une seule fois) :

```sh
scripts/demo.sh              # avec Servo
scripts/demo.sh compositeur  # avec Servo, en plein écran dans le compositeur Hubio
scripts/demo.sh headless     # en mode texte
```

Dans l'interface : créez une tâche confiée à « Rangement de fichiers », puis
autorisez ou refusez les demandes de l'agent. Le journal d'audit suit tout.

Pièce par pièce :

```sh
# L'interface (SvelteKit) : ui/build, servi par le shell
cd ui && npm ci && npm run build && cd ..
```

Il faut une chaîne Rust récente (stable).

```sh
cargo test

# Le cœur, avec les composants d'exemple et un journal d'audit. Hors de
# l'image, --identity declared : le cœur croit le champ « component » des
# requêtes (dans l'image, il identifie chaque appelant par son unité systemd).
cargo run -p hubio-core --bin hubiod -- --socket /tmp/hubio.sock \
  --components components --audit /tmp/hubio-audit.jsonl --identity declared

# Dans un autre terminal : le shell sans écran, qui lit des URL hubio:// sur stdin
cargo run -p hubio-shell -- --engine headless --socket /tmp/hubio.sock
hubio://core/ping
hubio://core/create_task?params=%7B%22description%22%3A%22Ranger%22%2C%22budget%22%3A5%7D
hubio://core/audit_tail?params=%7B%22limit%22%3A10%7D
```

Avec Servo (long à compiler, voir [docs/essai-servo.md](docs/essai-servo.md)) :

```sh
cargo run -p hubio-shell --features servo -- --engine servo --embedded-core
```

Sous Windows, passez par WSL2 (WSLg affiche la fenêtre). Le shell choisit X11
tout seul sous WSL ; si Mesa ne trouve pas de pilote, forcez le rendu logiciel :

```sh
LIBGL_ALWAYS_SOFTWARE=1 cargo run -p hubio-shell --features servo -- --engine servo --embedded-core
```

Le compositeur Hubio (Smithay), qui affiche le shell en plein écran sans
bureau autour : voir [docs/compositeur.md](docs/compositeur.md). Il faut les
bibliothèques système `libudev`, `libinput`, `libseat`, `libgbm`, `libdrm` et
`libxkbcommon` (paquets `-dev` sur Debian/Ubuntu, `-devel` sur Fedora).

L'image système et la VM : voir [os/README.md](os/README.md).

## Inspirations

[Redox OS](https://www.redox-os.org/) pour un OS en Rust,
[Fuchsia](https://fuchsia.dev/) pour son modèle de composants et de
capabilities, [Tauri](https://tauri.app/) pour le mariage de Rust et du Web,
[Servo](https://servo.org/), [WebAssembly](https://webassembly.org/),
[WASI](https://wasi.dev/), [Wasmtime](https://wasmtime.dev/) et
[Smithay](https://github.com/Smithay/smithay).

## Les visuels

Les images de ce README sont des pages HTML dans [docs/visuels/](docs/visuels), capturées en WebP avec Playwright : `node docs/visuels/capture.js`.

## Licence

Hubio est distribué sous licence [Apache-2.0](LICENSE).
