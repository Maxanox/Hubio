<div align="center">

<img src="docs/img/readme/hero.webp" alt="Hubio : le Web comme langage de l'expérience, les agents comme citoyens du système" width="100%">

# Hubio

**Le système d'exploitation où l'on ne lance plus de logiciels : on demande, et Hubio orchestre.**

Web-native : pas de navigateur, le moteur Web *est* le système.
Agent-native : les agents sont des citoyens gouvernés, pas une app de plus.

[![CI](https://github.com/Maxanox/Hubio/actions/workflows/ci.yml/badge.svg)](https://github.com/Maxanox/Hubio/actions/workflows/ci.yml)
[![Licence Apache-2.0](https://img.shields.io/badge/licence-Apache--2.0-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-surtout-orange.svg?logo=rust)
![Phase](https://img.shields.io/badge/phase-3%20%C2%B7%20int%C3%A9gration%20agentique-blueviolet.svg)

[Le paradigme](#un-nouveau-paradigme) ·
[Ce qu'il rend possible](#ce-que-ce-paradigme-rend-possible) ·
[L'architecture](#une-architecture-unique-en-son-genre) ·
[La sécurité](#des-agents-puissants-et-tenus-en-laisse) ·
[La feuille de route](#la-feuille-de-route) ·
[Essayer](#essayer)

</div>

<p align="center">
  <img src="docs/img/readme/ecrans/home.webp" alt="La page Home de Hubio rendue par Servo : la barre Home, Hubs, Apps, Games, Store, la mosaïque du jour, les apps récentes, Continue, et la carte des threads à droite" width="100%">
  <br><sub>La page Home, rendue par Servo dans le prototype (12 décembre 2026).</sub>
</p>

---

## Un nouveau paradigme

Aujourd'hui, l'ordinateur est coupé en trois mondes : un **bureau** qui gère des
fichiers et des fenêtres, un **navigateur** où vit le Web, et un **assistant IA**
posé par-dessus, avec des droits flous. On passe ses journées à jongler entre
des logiciels pour faire le travail soi-même.

Hubio repart de zéro.

- **Plus de bureau.** Cinq lieux le remplacent : **Home** (reprendre là où l'on
  en était), **Hubs** (ses projets), **Apps**, **Games** et **Store**.
- **Plus de navigateur.** Le moteur Web rend tout le système, et une seule
  instance de [Servo](https://servo.org/) fait tourner l'interface, chaque app
  et chaque page visitée. Un lien s'ouvre par-dessus l'endroit où l'on est,
  sans barre d'adresse.
- **Un agent au centre, sous contrôle.** On parle à **Hubio**, le coordinateur
  du système, partout et dans une seule conversation. Il confie le travail à
  des **sous-agents**, chacun avec ses propres droits, et range le résultat là
  où l'on travaille. Un **cœur** en Rust décide de tout ce qu'ils ont le droit
  de faire, et garde la trace de tout.

<p align="center">
  <img src="docs/img/readme/paradigme.webp" alt="Le paradigme de Hubio : on parle à Hubio partout avec Super+K, il lance des threads qui sont des sous-agents, et le travail atterrit dans un hub ; Home, Hubs, Apps, Games, Store à la place du bureau" width="100%">
</p>

> Hubio n'est pas une distribution Linux avec un bureau en HTML, ni un
> chatbot greffé sur un OS. C'est une exploration : que devient un ordinateur
> quand le Web est le runtime universel et que les agents font partie des
> abstractions de base, avec une identité, des capabilities, un cycle de vie
> et un journal d'audit ?

## Ce que ce paradigme rend possible

Tout ce qui suit tourne dans le prototype, sauf ce qui est marqué 🚧 (en cours)
ou 🗺️ (prévu). Chaque fonction renvoie à sa décision dans
[docs/decisions.md](docs/decisions.md) et à sa documentation.

### 🪄 Hubio, partout, dans une seule conversation

Le même modal s'ouvre par-dessus n'importe quelle page ou app : **Super+K**
pour la recherche globale (hubs, apps, docs, conversations, pages du
système), **Super+J** pour le chat de Hubio, avec des pastilles qui disent ce
qu'il voit de la page, **Super+T** pour chercher sur le Web. Il n'y a
pas un chat par app ou par hub : **un seul Hubio, continu sur tout l'OS**,
l'endroit où l'on est ne faisant que lui donner du contexte.

<p align="center">
  <img src="docs/img/readme/ecrans/super-k-thread.webp" alt="Super+K ouvert sur la page Home : à gauche la recherche et la conversation avec Hubio, à droite le thread de l'agent généraliste qui attend l'accord pour écrire une fiche de révision" width="100%">
</p>

### 🧵 Des threads qui sont des sous-agents

Un **thread** est un sous-agent lancé par Hubio. On le voit travailler (sa liste
de tâches en `n/N`, chaque action), on lui écrit directement, on répond à ses
questions à choix, on donne un accord sur place, on l'arrête. Quand il finit,
le cœur réveille Hubio, qui décide s'il faut vous en parler. Un message écrit
au mauvais thread est renvoyé à Hubio, qui le fait suivre au bon, sans que vous
ayez à le répéter. Sans agent spécialisé pour une demande, Hubio la confie à
l'**agent généraliste**, qui rédige fiches, plans et brouillons dans vos docs.
*(Décisions 14, 25 à 29, 31.)*

### 🗂️ Des hubs plutôt que des dossiers et des fenêtres

Un **hub** est un lieu de travail : un voyage, un cours, un projet. Il possède
son contenu (docs, fichiers, apps, threads) et ses **accords** : « cet agent
peut écrire ici, dans ce hub », visibles sur la ressource qu'ils touchent. Ce
qu'un agent écrit pour un hub y est rangé tout seul. Les apps qui le déclarent
s'ouvrent comme **vues** d'un hub, bornées à son contenu. *(Décisions 18 à 20,
[docs/hubs.md](docs/hubs.md).)*

<p align="center">
  <img src="docs/img/readme/ecrans/super-k-hub.webp" alt="Le hub Trip to Lisbon avec Hubio ouvert par-dessus : Hubio a lancé un thread qui attend l'accord de l'utilisateur, les pastilles montrent le hub, ses fichiers et l'accord en attente" width="100%">
</p>

### 🏠 Home, une page qui sait où vous en étiez

Home est une mosaïque vivante : ce qui est en cours aujourd'hui (`n/N`), ce
qu'on peut reprendre, les apps récentes, le dernier jeu, l'avancement de vos
hubs, et vos threads dans une carte fixe. On l'arrange soi-même (déplacer,
tailles S/M/L, épingler, masquer) ; le cœur garde l'arrangement. 🚧 Hubio
l'arrangera lui-même, sans jamais toucher un bloc épinglé.
*(Décision 33, [docs/home.md](docs/home.md).)*

### ✨ Des apps générées à la demande

« Fais-moi une app qui… » : Hubio confie la demande au **créateur d'apps**, qui
écrit du vrai code (HTML, CSS, JavaScript) avec le SDK de Hubio. L'app s'ouvre
dans le moteur unique, isolée, et n'a **aucun droit tant que vous ne les avez
pas approuvés**. Elle peut garder ses propres données en clé-valeur ou en
SQLite, gardées par le cœur, avec quotas et copies quotidiennes.
*(Décisions 16 et 35, [docs/apps-generees.md](docs/apps-generees.md),
[docs/stockage.md](docs/stockage.md).)*

### 🌐 Le Web fondu dans l'OS, sans navigateur

Un lien `https://` s'ouvre en **visite** : une feuille par-dessus l'endroit où
l'on est, fermée par Échap, sans barre d'adresse, dans une boîte jetable dont
rien n'est gardé. YouTube, Twitch ou Spotify s'installent comme des **apps
Web**, avec un seul droit par domaine. 🗺️ Garder une page dans un hub, en faire
une app d'un geste, des réponses avec sources et un mode lecture suivent.
*(Décisions 21 et 30, [docs/visite.md](docs/visite.md),
[docs/apps-web.md](docs/apps-web.md).)*

<p align="center">
  <img src="docs/img/readme/ecrans/visite-web.webp" alt="Une visite de Twitch ouverte par-dessus la page Home, avec le bandeau de Hubio qui indique que rien n'est gardé" width="100%">
</p>

### 📝 Docs, étiquettes et maths

**Docs** est l'app de référence : des docs en Markdown dans vos fichiers,
partagées avec les agents. Il n'y a pas de « docs de hub » à part : un hub
étiquette des docs de l'app, et sa vue Docs les filtre. Les formules LaTeX
sont rendues par KaTeX, dans les docs comme dans les réponses de Hubio.
*([docs/ecrire-une-app.md](docs/ecrire-une-app.md).)*

### 🪟 Des apps qui flottent

Une app qui le déclare (un minuteur, un lecteur) peut **flotter** par-dessus
tout, comme une vidéo en picture-in-picture : Super+P, déplaçable,
redimensionnable, gardée d'une page à l'autre, avec des coins arrondis que le
shell compose lui-même en OpenGL. *(Décision 29 bis,
[docs/flottantes.md](docs/flottantes.md).)*

<p align="center">
  <img src="docs/img/readme/ecrans/app-flottante.webp" alt="L'app Docs ouverte avec le minuteur Focus timer qui flotte en bas à droite" width="100%">
</p>

### 🛍️ Un Store signé, 🎮 et des jeux

Le **Store** installe des composants depuis un registre dont les métadonnées
[TUF](https://theupdateframework.io/) sont vérifiées **par le cœur lui-même**,
hors ligne ; une mise à jour qui demande plus de droits attend votre accord,
l'ancienne version restant en place. 🗺️ Viennent ensuite les paquets « app +
ses agents » et les apps Linux de Flathub. Côté jeux, Hubio reprend ce qui
marche (gamescope, Steam, Proton, comme SteamOS) : Steam s'ouvre comme une app
et la page **Games** liste vos jeux installés. 🗺️ Le mode jeu plein écran suit.
*(Décisions 22 et 23, [docs/store.md](docs/store.md), [docs/jeux.md](docs/jeux.md).)*

### 🔭 Hubio omniscient 🚧

Hubio doit pouvoir répondre à « qu'est-ce que j'ai sur Lisbonne ? » comme à
« retrouve le doc où je parlais de Riemann ». Le cœur tient un **catalogue de
tout l'OS** (hubs, apps, agents, threads, fichiers, docs et les liens entre
eux, avec leur texte en plein texte) : une recherche croisée est une seule
requête. Hubio a trois outils dessus, `os_search`, `os_related` et `os_open`,
et Super+K s'en sert aussi. Ce qui n'est pas fiable ne lui revient qu'en
**référence**, jamais en contenu : il en confie la lecture à un thread.
Lots 1 à 3 sur 5 faits ; viennent les threads bornés à leurs droits et la
ligne de temps. *(Décisions 37 et 38, [docs/catalogue.md](docs/catalogue.md).)*

## Une architecture unique en son genre

Le paradigme ne tient que parce que l'architecture le rend sûr. Le principe :
**personne d'autre que le cœur ne touche au système**. L'interface, les apps et
les agents n'ont ni fichier, ni réseau, ni clé ; ils demandent, et le cœur
décide.

<p align="center">
  <img src="docs/img/readme/architecture.webp" alt="L'architecture du prototype : le compositeur Smithay contient une seule instance de Servo avec une WebView par vue et un pont par WebView ; en dessous le cœur hubiod (capabilities, étiquettes, audit chaîné, tours et threads, hubs, catalogue, données des apps, composants WASM, registre signé), les agents à gauche, hubio-modeld et hubio-stored à droite, et Linux Fedora bootc en bas" width="100%">
</p>

| Pièce | Ce qui la rend différente |
|---|---|
| ⚖️ **Le cœur** (`hubiod`) | Un seul processus en Rust, synchrone, gouverne tout : identité des appelants (pont ou unité systemd, jamais la requête), capabilities, politique, **étiquettes** posées sur toute la tâche, **audit chaîné** en SHA-256, hubs, catalogue de l'OS, données des apps. |
| 🔐 **`hubio-modeld`** | Le **seul** processus qui détient les clés et parle aux modèles : llama.cpp en local par défaut, Gemini, Mistral ou tout fournisseur compatible OpenAI. Un agent ne voit jamais une clé, et une tâche privée reste sur la machine. |
| 🌐 **Servo, moteur unique** | Une seule instance de Servo pour l'interface, toutes les apps, les apps Web et les visites : une WebView et un processus de contenu par vue, et **un pont par WebView**, qui donne au cœur l'identité de l'app. Une app ne voit que ses fichiers et ses outils. |
| 🖥️ **Compositeur Smithay** | Un compositeur Wayland maison : le shell en plein écran sans bureau autour, dans une fenêtre (WSLg) ou directement sur l'écran (DRM/KMS). Il lance aussi gamescope et Steam. |
| 🧩 **Composants WASM** | Des outils en WebAssembly (Wasmtime, interfaces en WIT, sans WASI, une instance neuve par appel) que le cœur présente aux agents, toujours sous capabilities. C'est ainsi que l'OS s'étend sans code de confiance en plus. |
| 🤖 **Agents** | Un processus confiné par agent (`hubio-agent@<id>.service`), une boucle maison sans entrée-sortie, rejouable depuis le journal. Un agent peut tenir dans un fichier Markdown. Un **shell isolé** lui donne un `/work` sans réseau ni dossier personnel quand il doit calculer. |
| 🗄️ **Données des apps** | Clé-valeur et SQLite par app, hors du dossier personnel, ouverts par le cœur avec quotas, filtre SQLite et une copie par jour. |
| 🐧 **Linux, pour l'instant** | Fedora 45 en image atomique (bootc), sans bureau. Aucune app ni aucun agent ne parle à Linux : la phase 4 pourra changer de noyau sans rien réécrire au-dessus. |

## Des agents puissants, et tenus en laisse

Hubio traite l'agent et son modèle comme des boîtes noires non fiables. Il ne
cherche pas à deviner ce qu'il y a dans le prompt : **il étiquette la tâche
entière** selon ce qu'elle a touché, et l'impose sans faire confiance ni à
l'agent ni au modèle. C'est sa défense principale contre l'injection de prompt.

| Étiquette | Posée quand la tâche a touché… | Effet |
|---|---|---|
| `private` | votre dossier personnel | reste sur le modèle local (réglage « Keep private tasks on this machine ») ; toute sortie demande un accord |
| `untrusted` | un contenu que vous n'avez ni écrit ni validé (`~/Downloads` par exemple) | les écritures demandent un accord ; supprimer, exécuter et déléguer sont refusés |

Chaque demande d'un agent passe ensuite par le manifeste et la politique, qui
répond *autorisé*, *demander* ou *refusé*. On accorde « pour ce tour » ou
« dans ce hub », jamais plus. Chaque réponse d'agent a des limites (appels au
modèle, durée, dépense dans le nuage), et tout finit dans le journal chaîné.
Voir [docs/etiquettes.md](docs/etiquettes.md).

<p align="center">
  <img src="docs/img/readme/autonomie.webp" alt="Une demande d'agent passe par le manifeste, les étiquettes et la politique, qui répond autorisé, demander ou refusé ; tout finit dans l'audit chaîné" width="100%">
</p>

## Un modèle de composants unifié

Applications, agents, services et orchestrateurs partagent le même socle et le
même manifeste, `hubio.toml`. Une **capability** s'écrit `type:portée:action`,
par exemple `fs:~/Downloads:read`, et un composant ne peut rien faire qui n'y
soit déclaré. Chaque composant a une **provenance** : livré avec le système,
créé par vous (y compris par Hubio à votre demande), ou installé d'ailleurs.

<p align="center">
  <img src="docs/img/readme/composants.webp" alt="Les quatre sortes de composants (application, agent, service, orchestrateur), les dix primitives communes et le manifeste hubio.toml" width="100%">
</p>

## Les principes

| | Principe | Ce que ça veut dire |
|---|---|---|
| 🌐 | **Web-native, pas Web-wrapped** | Le Web est le moteur du système, pas une interface posée sur un OS classique |
| 🤖 | **Agent-native, pas AI-added** | Les agents font partie des abstractions de base dès le départ |
| 🔑 | **Capabilities plutôt qu'autorité ambiante** | Un composant n'a que les droits qu'on lui a explicitement donnés |
| 🔀 | **Indépendance des modèles** | Aucun fournisseur d'IA n'est indispensable ; local, nuage, ou les deux |
| 🧑 | **L'humain garde la main** | Les actions sensibles demandent un accord, tout est audité, tout peut être arrêté |
| 🪂 | **Dégradation gracieuse** | L'OS reste utilisable sans Internet et sans modèle IA |
| ✨ | **Unifier avant de copier l'existant** | Les conventions héritées ne sont pas des contraintes par défaut |

<p align="center">
  <img src="docs/img/readme/vision.webp" alt="Aujourd'hui des silos et une IA posée par-dessus ; avec Hubio un seul environnement où le Web est le runtime et où humains, applications et agents partagent un modèle commun" width="100%">
</p>

## La feuille de route

<p align="center">
  <img src="docs/img/readme/feuille-de-route.webp" alt="Feuille de route en quatre phases : prototype du paradigme (fait), runtime de composants (l'essentiel fait), intégration agentique (en cours), autonomie système (prévue)" width="100%">
</p>

**Ce qui marche aujourd'hui**, dans le prototype : le système démarre dans
QEMU depuis une image Fedora bootc ; le shell Servo tourne en plein écran dans
le compositeur Smithay ; Home, Hubs, Apps, Games et Store ; Hubio par Super+K,
ses threads sous-agents, l'agent généraliste ; les étiquettes, accords, limites
et l'audit chaîné ; Docs, les apps générées et leurs données ; les visites et
les apps Web ; les apps flottantes ; le registre signé ; le catalogue de l'OS et
la recherche dans les docs, fichiers et conversations ; des modèles locaux
(llama.cpp) ou dans le nuage.

**Ce qui vient** : la fin de Hubio omniscient (threads bornés, ligne de temps,
puis la recherche par le sens, à discuter d'abord) ; Hubio qui arrange Home ;
garder une page du Web dans un hub ; les paquets app + agents et Flathub ; le
mode jeu plein écran ; les agents et apps en WebAssembly ; les mémoires
d'agents ; puis, en phase 4, un noyau en Rust.

Les limites connues sont écrites dans chaque doc (par exemple : Servo 0.8 n'a
ni MSE ni EME, donc pas de vidéo sur YouTube ; les processus de contenu de
Servo n'ont pas encore de bac à sable). Toutes les décisions et leurs raisons
sont dans [docs/decisions.md](docs/decisions.md).

## Essayer

Toutes les tâches du dépôt passent par une CLI de développement,
`hubio-dev-cli`, appelable par `cargo dev` sans rien installer :

```sh
cargo dev doctor                  # vérifie podman, QEMU, OVMF, KVM, llama-server…
cargo dev demo                    # la démo avec Servo (servo, compositor ou headless)
cargo dev demo --model gemma      # avec un vrai modèle local (Gemma 4 E2B, téléchargé une fois)
cargo dev demo --model gemini     # avec Gemini, clé enregistrée dans Settings
cargo dev update                  # récupère la dernière version, puis relance la démo
cargo dev image && cargo dev vm   # l'image système, puis la VM QEMU
cargo dev check                   # format, clippy et tests, comme la CI
```

Sans `--model`, la démo reprend le modèle de la fois précédente ; la toute
première fois (ou avec `--model simulated`), un modèle simulé joue quelques
demandes connues. Avec un modèle dans le nuage, il n'y a pas de modèle local :
le modèle simulé ne répond jamais à sa place, une erreur s'affiche (clé
absente, quota…). La démo travaille dans un dossier personnel de démo, gardé
d'un redémarrage à l'autre (`~/.local/state/hubio-demo`). Il faut Rust
stable et Node.js 22 (pour compiler l'interface SvelteKit, une seule fois) ; la
première compilation de Servo est longue (voir
[docs/essai-servo.md](docs/essai-servo.md)).

Sous Windows, passez par WSL2 (WSLg affiche la fenêtre ; le shell choisit X11
tout seul). Si Mesa ne trouve pas de pilote, forcez le rendu logiciel avec
`LIBGL_ALWAYS_SOFTWARE=1`. Le compositeur demande `libudev`, `libinput`,
`libseat`, `libgbm`, `libdrm` et `libxkbcommon` (voir
[docs/compositeur.md](docs/compositeur.md)) ; l'image et la VM sont décrites
dans [os/README.md](os/README.md).

Pour l'avoir partout, avec l'autocomplétion zsh :

```sh
cargo install --path crates/hubio-dev-cli
mkdir -p ~/.zfunc && hubio-dev-cli completions zsh > ~/.zfunc/_hubio-dev-cli
# dans ~/.zshrc, avant compinit : fpath=(~/.zfunc $fpath)
```

<details>
<summary>Pièce par pièce, sans la CLI</summary>

```sh
# L'interface (SvelteKit) : ui/build, servi par le shell
cd ui && npm ci && npm run build && cd ..

# Le cœur, avec les composants d'exemple et un journal d'audit. Hors de
# l'image, --identity declared : le cœur croit le champ « component » des
# requêtes (dans l'image, il identifie chaque appelant par son unité systemd).
cargo run -p hubio-core --bin hubiod -- --socket /tmp/hubio.sock \
  --components components --audit /tmp/hubio-audit.jsonl --identity declared

# Dans un autre terminal : le shell sans écran, qui lit des URL hubio:// sur stdin
cargo run -p hubio-shell -- --engine headless --socket /tmp/hubio.sock
hubio://core/ping

# Ou le shell Servo, avec un cœur intégré
cargo run -p hubio-shell --features servo -- --engine servo --embedded-core
```

</details>

## Organisation du dépôt

| Dossier | Rôle |
|---|---|
| [`crates/hubio-core`](crates/hubio-core) | Le cœur `hubiod` : politique, étiquettes, tours et threads, audit chaîné, hubs, catalogue, données des apps |
| [`crates/hubio-models`](crates/hubio-models) | Les fournisseurs de modèles et le démon `hubio-modeld`, seul détenteur des clés |
| [`crates/hubio-agent`](crates/hubio-agent) | Le harness des agents : la boucle sans entrée-sortie, son pilote, le lanceur `hubio-agent-run` |
| [`crates/hubio-agent-sandbox`](crates/hubio-agent-sandbox) | Le shell isolé des agents (`hubio-agent-sandboxd`) |
| [`crates/hubio-tools`](crates/hubio-tools) | Les outils offerts aux agents et aux apps (fichiers, hubs, catalogue…) |
| [`crates/hubio-wasm`](crates/hubio-wasm) | Les composants WebAssembly (Wasmtime, WIT) |
| [`crates/hubio-shell`](crates/hubio-shell) | Le shell : Servo derrière le trait `UiEngine`, ponts `hubio://`, apps flottantes |
| [`crates/hubio-compositor`](crates/hubio-compositor) | Le compositeur Wayland (Smithay) |
| [`crates/hubio-registry`](crates/hubio-registry), [`crates/hubio-stored`](crates/hubio-stored) | Le registre signé (TUF) et le service de téléchargement du Store |
| [`crates/hubio-manifest`](crates/hubio-manifest), [`crates/hubio-protocol`](crates/hubio-protocol), [`crates/hubio-agent-events`](crates/hubio-agent-events) | Le manifeste `hubio.toml`, le protocole JSON du cœur, les événements d'agents (inspirés d'AG-UI) |
| [`crates/hubio-eval`](crates/hubio-eval) | Les bancs : scénarios de bout en bout dans [`scenarios/`](scenarios), dont l'injection ([docs/banc.md](docs/banc.md)) |
| [`crates/hubio-dev-cli`](crates/hubio-dev-cli) | La CLI de développement (`cargo dev`) |
| [`ui/`](ui) | L'interface du shell en SvelteKit, servie par `hubio://ui/` |
| [`components/`](components) | Les composants livrés : Hubio, l'agent généraliste, le créateur d'apps, Docs… |
| [`wit/`](wit) | Les interfaces Hubio en WIT |
| [`os/`](os) | L'image Fedora bootc 45 et les scripts QEMU. Seul ce dossier connaît Fedora |
| [`docs/`](docs) | [Décisions](docs/decisions.md), [architecture du harness](docs/architecture-harness.md), [étiquettes](docs/etiquettes.md), [hubs](docs/hubs.md), [catalogue](docs/catalogue.md), [écrire une app](docs/ecrire-une-app.md) et le reste |

Deux règles tiennent l'architecture : **seul `hubio-shell` dépend de Servo**, et
**aucune app ni aucun agent ne parle à Linux** en dehors de l'interface Hubio.

## Inspirations

[Redox OS](https://www.redox-os.org/) pour un OS en Rust,
[Fuchsia](https://fuchsia.dev/) pour son modèle de composants et de
capabilities, [SteamOS](https://store.steampowered.com/steamos) et
[Bazzite](https://bazzite.gg/) pour les jeux sur une image atomique,
[Servo](https://servo.org/), [WebAssembly](https://webassembly.org/),
[Wasmtime](https://wasmtime.dev/), [Smithay](https://github.com/Smithay/smithay)
et [The Update Framework](https://theupdateframework.io/).

## Les visuels

Les schémas de ce README sont des pages HTML dans [docs/visuels/](docs/visuels),
capturées en WebP avec Playwright : `node docs/visuels/capture.js`. Les écrans
dans [docs/img/readme/ecrans/](docs/img/readme/ecrans) sont de vraies captures
du prototype, rendues par Servo.

## Licence

Hubio est distribué sous licence [Apache-2.0](LICENSE).
