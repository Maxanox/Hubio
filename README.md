<div align="center">

# Hubio

**Un système d'exploitation Web-native et agent-native.**

Le Web y est le langage de l'expérience, et les agents IA y vivent au même rang
que les applications et les services.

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

```mermaid
flowchart LR
    subgraph avant["Aujourd'hui"]
        direction TB
        OS1["Système d'exploitation<br/>fichiers, fenêtres, processus"]
        NAV["Navigateur<br/>un monde à part"]
        APP1["Applications natives<br/>un framework par OS"]
        IA1["Assistant IA<br/>ajouté par-dessus"]
        OS1 --- NAV
        OS1 --- APP1
        OS1 -.- IA1
    end

    subgraph hubio["Hubio"]
        direction TB
        H["Un seul environnement"]
        W["Le Web comme runtime<br/>et moteur de rendu universels"]
        C["Un modèle commun de ressources,<br/>de capabilities et de tâches"]
        H --> W --> C
        C --> HU["Humains"] & AP["Applications"] & AG["Agents"]
    end

    avant ==>|"unifier"| hubio
```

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

```mermaid
flowchart TB
    subgraph types["Quatre sortes de composants"]
        direction LR
        A["🖼️ Application<br/>interface et interactions"]
        G["🤖 Agent<br/>raisonne, planifie, agit"]
        S["⚙️ Service<br/>fonctions offertes aux autres"]
        O["🎼 Orchestrateur<br/>un agent qui peut déléguer"]
    end

    subgraph socle["Un socle commun de primitives"]
        direction LR
        P1["Identité"] ~~~ P2["Capabilities"] ~~~ P3["Cycle de vie"] ~~~ P4["Ressources"] ~~~ P5["Événements"]
        P6["IPC"] ~~~ P7["Tâches"] ~~~ P8["Délégation"] ~~~ P9["Audit"] ~~~ P10["Approbation humaine"]
    end

    types --> socle
```

Chaque composant se décrit dans un manifeste `hubio.toml` de sept champs. Une
**capability** s'écrit `type:portée:action`, par exemple
`fs:~/Downloads:read`. Un composant ne peut rien faire qui ne soit pas déclaré
dans son manifeste.

```toml
# components/org.hubio.file-sorter/hubio.toml
id = "org.hubio.file-sorter"
name = "Rangement de fichiers"
version = "0.1.0"
kind = "agent"
entry = "bin/file-sorter"
capabilities = [
  "fs:~/Downloads:read",
  "fs:~/Downloads:move",
  "fs:~/Documents:write",
]
provides = ["task:sort-files"]
```

### L'autonomie des agents, décidée capability par capability

Un agent ne travaille que dans une **tâche créée par l'utilisateur**, avec un
**budget d'actions**. Chaque demande passe par la politique d'autonomie, qui
répond *autorisé*, *demander* ou *refusé*, et tout finit dans un journal
d'audit chaîné.

```mermaid
flowchart TD
    R(["Un agent demande une capability<br/>dans une tâche"]) --> M{"Déclarée dans<br/>son hubio.toml ?"}
    M -- non --> X["❌ Refusé"]
    M -- oui --> T{"Tâche active et<br/>budget restant ?"}
    T -- non --> X
    T -- oui --> P{"Politique d'autonomie"}
    P -- "lire, lister, ouvrir" --> OK["✅ Autorisé"]
    P -- "supprimer, exécuter<br/>(sans règle explicite)" --> X
    P -- "tout le reste" --> Q["🙋 Demander à l'utilisateur"]
    Q -- approuve --> OK
    Q -- refuse --> X
    OK --> B["Une unité du budget consommée"]
    B --> AU[("Journal d'audit<br/>chaîné par SHA-256")]
    X --> AU
```

### Au-dessus des fichiers, un graphe de ressources

À terme, Hubio maintient un graphe des ressources et de leurs relations : un
fichier appartient à un projet, un commit modifie des fichiers, un ticket
concerne un commit, un agent travaille sur un ensemble de ressources. Ce graphe
ne remplace pas le système de fichiers, il donne du contexte aux applications
et aux agents.

```mermaid
flowchart LR
    PR(("Projet")) --- F1["main.rs"] & F2["README.md"]
    C["Commit a1b2c3"] -->|modifie| F1
    C -->|modifie| F2
    T["Ticket 42"] -->|concerne| C
    D["Documentation"] -->|décrit| FN["Fonctionnalité"]
    F1 -->|implémente| FN
    AG["🤖 Agent de dev"] -.->|travaille sur| PR
```

## L'architecture cible

Hubio s'organise en cinq couches. Les applications et les agents ne parlent
jamais directement au noyau : ils passent par **l'interface Hubio**, décrite en
[WIT](wit/hubio.wit). C'est ce qui permettra de changer de noyau sans les
réécrire.

```mermaid
flowchart TB
    subgraph XP["🎨 Experience Layer, en technologies Web"]
        direction LR
        X1["Navigation par<br/>ressources et contextes"] ~~~ X2["Interaction<br/>avec les agents"] ~~~ X3["Tâches en cours<br/>et approbations"] ~~~ X4["Surfaces spatiales<br/>(en option)"]
    end

    subgraph RT[" "]
        direction LR
        subgraph WEB["🌐 Unified Web Runtime"]
            W1["HTML, CSS, JS, WebAssembly<br/>GPU et composition des surfaces"]
        end
        subgraph AGR["🤖 Agent Runtime"]
            A1["Exécution des agents, accès aux modèles<br/>mémoires, planification, délégation"]
        end
    end

    API{{"🔌 Interface Hubio (WIT)<br/>la seule porte vers le système"}}

    subgraph SVC["⚙️ System Services, en Rust"]
        direction LR
        S1["Identité et<br/>capabilities"] ~~~ S2["Composants et<br/>cycle de vie"] ~~~ S3["IPC et<br/>événements"] ~~~ S4["Ressources<br/>et tâches"] ~~~ S5["Audit et<br/>supervision"]
    end

    subgraph K["🧬 Noyau et infrastructure"]
        K1["Matériel, mémoire, processus, stockage, réseau, isolation<br/>Linux aujourd'hui, un noyau Rust en phase 4"]
    end

    MCP["Adaptateur MCP<br/>pour les assistants externes"]
    LLM["Modèles IA<br/>locaux ou cloud, au choix"]

    XP --> WEB
    WEB --> API
    AGR --> API
    API --> SVC --> K
    AGR -.-> LLM
    MCP -.-> API
```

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

```mermaid
flowchart LR
    subgraph VM["🖥️ VM QEMU : Fedora bootc 45"]
        direction LR
        subgraph SHELL["hubio-shell"]
            UI["Interface Web<br/>ui/index.html"]
            ENG["Trait UiEngine<br/>Servo ou headless"]
            BR["Pont hubio://"]
            UI -->|"fetch hubio://core/…"| ENG --> BR
        end

        subgraph CORE["hubiod (hubio-core)"]
            POL["Politique<br/>d'autonomie"]
            TSK["Tâches<br/>et budgets"]
            AUD[("Audit<br/>chaîné")]
        end

        MAN["hubio-manifest<br/>lit les hubio.toml"]
        COMP["components/<br/>hello (app)<br/>file-sorter (agent)"]

        BR <-->|"JSON sur socket Unix"| CORE
        COMP --> MAN --> CORE
        COMP <-->|"JSON sur socket Unix"| CORE
    end
```

Voici le parcours complet de la démonstration :

```mermaid
sequenceDiagram
    autonumber
    actor U as Utilisateur
    participant S as hubio-shell (UI Web)
    participant C as hubiod
    participant A as Agent file-sorter
    participant J as Journal d'audit

    U->>S: « Ranger mes téléchargements », budget 20
    S->>C: hubio://core/create_task
    C->>J: tâche créée
    C-->>A: la tâche démarre
    A->>C: fs:~/Downloads:read
    C-->>A: ✅ autorisé (lecture)
    C->>J: autorisé, budget 1/20
    A->>C: fs:~/Downloads:move « facture.pdf »
    C-->>S: 🙋 demande en attente
    S->>U: Approuver le déplacement ?
    U->>S: Approuver
    S->>C: hubio://core/resolve
    C-->>A: ✅ autorisé
    C->>J: approuvé par l'utilisateur, budget 2/20
    U-->>C: à tout moment, cancel_task arrête la tâche
```

L'interface du prototype, rendue par Servo lors du premier passage de l'essai
(8 décembre 2026) :

<p align="center">
  <img src="docs/img/essai-servo-2026-12-08.png" alt="Interface du prototype Hubio rendue par Servo : panneaux Tâches, À approuver et Journal d'audit" width="600">
</p>

Où en est l'essai Servo : la compilation, l'affichage de `hubio://ui/` et
l'appel `fetch("hubio://core/ping")` fonctionnent. Restent à valider le
démarrage dans QEMU et la saisie clavier et souris. Le détail est dans
[docs/essai-servo.md](docs/essai-servo.md).

### Organisation du dépôt

| Dossier | Rôle |
|---|---|
| [`crates/hubio-manifest`](crates/hubio-manifest) | Lecture et validation de `hubio.toml` et des capabilities `type:portée:action` |
| [`crates/hubio-core`](crates/hubio-core) | Le cœur : politique d'autonomie, tâches et budgets, audit chaîné, IPC JSON sur socket Unix, démon `hubiod` |
| [`crates/hubio-shell`](crates/hubio-shell) | Le shell : moteur Web derrière le trait `UiEngine` (Servo en essai, WPE WebKit en repli), pont `hubio://` vers le cœur |
| [`ui/`](ui) | L'interface du shell (HTML), servie par `hubio://ui/` |
| [`components/`](components) | Les composants d'exemple, un dossier par id avec son `hubio.toml` |
| [`wit/hubio.wit`](wit/hubio.wit) | La spec de l'interface Hubio (référence ; le prototype la transporte en JSON) |
| [`os/`](os) | L'image système Fedora bootc 45 et les scripts QEMU. Seul ce dossier connaît Fedora |
| [`docs/`](docs) | [Décisions](docs/decisions.md) et [essai Servo](docs/essai-servo.md) |

Deux règles tiennent l'architecture : **seul `hubio-shell` dépend de Servo**
(et seulement avec l'option `servo`), et **aucune app ni aucun agent ne parle à
Linux** en dehors de l'interface Hubio.

## La feuille de route

```mermaid
timeline
    title Hubio, phase par phase
    Phase 1 · Prototype du paradigme : Linux (Fedora bootc)
                                     : Shell Web avec Servo
                                     : Manifeste et capabilities
                                     : Un agent avec approbation et audit
    Phase 2 · Runtime de composants : Composants WebAssembly (Wasmtime, WIT)
                                    : Isolation par composant
                                    : Événements et cycle de vie
                                    : Compositeur Smithay
    Phase 3 · Intégration agentique : Runtime d'agents multi-modèles
                                    : Mémoires et délégation
                                    : Orchestration multi-agents
                                    : Adaptateur MCP
    Phase 4 · Autonomie système : Remplacer Linux pièce par pièce
                                : Asterinas ou Redox
```

Les grandes questions encore ouvertes : la représentation des contextes et de
la navigation, la place de la recherche universelle, l'organisation des
mémoires d'agents, la distribution et la mise à jour des composants. Les
décisions déjà prises sont dans [docs/decisions.md](docs/decisions.md).

## Essayer

Il faut une chaîne Rust récente (stable).

```sh
cargo test

# Le cœur, avec les composants d'exemple et un journal d'audit
cargo run -p hubio-core --bin hubiod -- --socket /tmp/hubio.sock \
  --components components --audit /tmp/hubio-audit.jsonl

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

L'image système et la VM : voir [os/README.md](os/README.md).

## Inspirations

[Redox OS](https://www.redox-os.org/) pour un OS en Rust,
[Fuchsia](https://fuchsia.dev/) pour son modèle de composants et de
capabilities, [Tauri](https://tauri.app/) pour le mariage de Rust et du Web,
[Servo](https://servo.org/), [WebAssembly](https://webassembly.org/),
[WASI](https://wasi.dev/), [Wasmtime](https://wasmtime.dev/) et
[Smithay](https://github.com/Smithay/smithay).

## Licence

Hubio est distribué sous licence [Apache-2.0](LICENSE).
