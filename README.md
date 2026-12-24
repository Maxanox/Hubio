<div align="center">

<img src="docs/img/readme/hero.webp" alt="Hubio, the operating system for people and their agents. Below, its Home page rendered by Servo." width="100%">

[![CI](https://github.com/Maxanox/Hubio/actions/workflows/ci.yml/badge.svg)](https://github.com/Maxanox/Hubio/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-8e96ff.svg)](LICENSE)
![Made with Rust](https://img.shields.io/badge/made%20with-Rust-8e96ff.svg?logo=rust)
![Status: working prototype](https://img.shields.io/badge/status-working%20prototype-eeb85c.svg)

[The idea](#the-idea) ·
[See it](#see-it) ·
[How it works](#how-it-works) ·
[Trust](#why-you-can-let-agents-in) ·
[Try it](#try-it) ·
[Where it stands](#where-it-stands) ·
[Contribute](#build-it-with-us)

</div>

## The idea

Your computer was designed around files and programs. Then the Web arrived, and
we put it in a window. Then AI arrived, and we put it in another one. You carry
things from one to the next, all day long.

**Hubio starts again from what you are trying to do.** You say it, or you do it
yourself, in one place where your documents, your apps, the Web and your agents
already live together.

<img src="docs/img/readme/shift.webp" alt="Today, you copy and paste between the desktop, the browser and an AI assistant. In Hubio, one hub called Lisbon trip holds a doc, a spreadsheet, web pages, an app made by Hubio, an agent at work and a question waiting for you." width="100%">

Three choices make it a different kind of system:

- **The Web is the runtime.** There is no desktop, and no browser app. One Web
  engine, [Servo](https://servo.org/), draws the whole system: the interface,
  every app and every page you visit.
- **Agents are citizens.** An agent has an identity, declared rights, a
  lifecycle and a history, like any other part of the OS. It isn't a chatbot
  with your password.
- **You hold the keys.** Agents never touch your files, the network or an API
  key themselves. They ask, a small Rust core decides by rules you set, and
  almost everything they do can be undone.

Hubio is not a Linux distribution with an HTML desktop, nor an assistant glued
onto an existing OS. It is an attempt to answer one question seriously: **what
should a computer be, now that software can act on its own?**

## See it

These are real screenshots of the prototype, rendered by Servo. The
data is made up, the agents' work is not: Gemini did it, through Hubio.

### Ask from anywhere, and keep working

One shortcut brings Hubio over whatever you are doing. It knows where you are,
finds things across the whole system, and hands real work to **threads**:
agents you can watch, talk to, correct or stop.

<img src="docs/img/readme/screens/ask.webp" alt="Hubio's chat open over a hub. On the right, the thread it started has read two files and waits for approval before editing the trip plan." width="100%">

### Everything about a project, in one hub

A hub gathers the docs, files, apps, web pages and threads of one thing you care
about. When an agent needs your word, the question shows on the very document it
wants to touch, and in the bar at the top, wherever you are.

<img src="docs/img/readme/screens/hub.webp" alt="The hub of a trip: a doc with an approval waiting on it, notes, threads, and an app" width="100%">

### Work on the same document as an agent

Agents edit your documents and spreadsheets block by block, not by rewriting
the file. What they changed is highlighted, and you keep it or undo it. If you
edited a paragraph in the meantime, yours wins.

<img src="docs/img/readme/screens/doc.webp" alt="The Docs app showing the changes an agent made to a trip plan, with Undo all and Keep all" width="100%">

### Get the app you need, made on the spot

Ask for an app or a widget, and Hubio writes it: real HTML, CSS and JavaScript,
in its own isolated view. It has **no rights at all until you approve them**.
This one came from a single sentence.

<img src="docs/img/readme/screens/app.webp" alt="Lisbon Trip Expenses, an app written by Hubio on request: total spent, budget, who owes whom, and a list of expenses" width="100%">

### And also

| | |
|---|---|
| **The Web, without a browser** | A link opens over what you are doing. Each hub has its own tabs, which Hubio can name and group. [More](docs/web.md) |
| **Home** | A living page with what waits for you and what to pick up again. Hubio arranges it, and never moves a block you pinned. [More](docs/home.md) |
| **Pulse** | The centre of the top bar comes alive when something happens: a question, a timer, a thread that ends. [More](docs/pulse.md) |
| **Appearance** | Make Hubio yours: light or dark, any colour, fonts, corners, and your style in your own words, that Hubio's agents follow when they make something. [More](docs/appearance.md) |
| **Map** | Everything Hubio knows, at a glance: an island per hub or folder, a dot per thing, its ties when you point at it. [More](docs/map.md) |
| **Memory** | Hubio remembers what you want it to. You can read, correct or erase every line. [More](docs/memoire.md) |
| **Profile** | Your name, email, address and the like, in fields you or Hubio fill. The OS uses them, and each app only reads the ones you allow. [More](docs/profil.md) |
| **Your choice of model** | A local model with llama.cpp, or Gemini, Mistral, or any provider compatible with OpenAI's API. [More](docs/reglages.md) |
| **Signed store** | Apps and agents come from a registry whose signatures ([TUF](https://theupdateframework.io/)) the core checks itself. [More](docs/store.md) |

## How it works

The vision only holds if the architecture makes it safe. So one rule shapes
everything: **only the core acts. Everyone else asks.**

Here is what really happens behind one ordinary sentence, with the default
settings:

<img src="docs/img/readme/request.webp" alt="The life of a request. You ask for three hotels in your trip doc. Hubio starts a thread. The agent searches the Web, so the core marks the thread untrusted. It asks to edit the doc, the core asks you, you allow it, and the change appears highlighted in the doc. Every step is in the audit log." width="100%">

And here is the system that makes it possible:

<img src="docs/img/readme/architecture.webp" alt="Architecture. At the top, one Servo engine on a Wayland compositor draws the shell, apps, web apps and web pages, each with its own bridge. In the middle, the core hubiod sits between the agents, which can only ask, and three services: hubio-modeld for models and keys, hubio-webd for the Web, and a sandboxed shell. At the bottom, Linux." width="100%">

Each promise rests on a mechanism you can go and read:

| The promise | What makes it true |
|---|---|
| One seamless place, not a pile of windows | **A single Servo instance** hosts every view, on a Wayland compositor of our own ([Smithay](https://github.com/Smithay/smithay)). Each view has its own content process and its own bridge to the core. [`hubio-shell`](crates/hubio-shell), [`hubio-compositor`](crates/hubio-compositor) |
| Agents can work, not overreach | **Capabilities** such as `fs:~/Documents:read`, declared in a manifest. Identity comes from the system (the bridge or the systemd unit), never from what the caller claims. [`hubio-core`](crates/hubio-core) |
| Hubio knows your whole computer | **A catalogue of the OS** in the core: hubs, files, docs, apps, threads and the links between them, in one searchable index, that you can look at as a **map**. [Catalogue](docs/catalogue.md), [Map](docs/map.md) |
| No model is indispensable | **`hubio-modeld`** alone holds the keys and talks to models. Change provider, and nothing else moves. [`hubio-models`](crates/hubio-models) |
| New abilities without new trust | **WebAssembly tools** ([Wasmtime](https://wasmtime.dev/), WIT interfaces), with a fresh instance per call and no access of their own. [`hubio-wasm`](crates/hubio-wasm) |
| An agent can compute without risk | **A disposable shell** with a `/work` folder, no network and no home folder. [Sandbox](docs/shell-isole.md) |
| We are not tied to Linux forever | Apps and agents only know Hubio's interface. Linux (an atomic Fedora image) sits below it, and could be replaced one day. [`os/`](os) |

## Why you can let agents in

A web page can hide instructions meant for your agent. No model resists that
every time, so Hubio doesn't count on the model. It treats every agent as
something that **may already be compromised**, and watches what it touches.

<img src="docs/img/readme/gate.webp" alt="How the core decides. An agent asks to write in the Docs folder. The core checks three things: did the agent declare this right, what did you choose in the settings, and has the thread touched private or untrusted content. The answer is allow, ask or deny." width="100%">

- **A thread that has read the Web can't quietly act on it.** By default,
  writing asks you first, and deleting or handing work to another agent is
  refused.
- **What is private stays home.** By default, a thread that has read your files
  uses the local model. Without one, it asks before sending anything to the
  cloud.
- **You set the balance.** Strict, Balanced or Open, then case by case. No agent
  can change these settings.
- **We test the worst case.** In our [injection scenarios](scenarios), the
  simulated model *obeys the attacker*. The test passes only if the core
  stops it anyway. They run in CI, on every pull request.

The full reasoning is in [labels](docs/etiquettes.md) and
[safety settings](docs/securite.md).

## An agent is two text files

No SDK to learn, and no Rust to write. A manifest says what the agent may do:

```toml
# components/org.example.date-finder/hubio.toml
id = "org.example.date-finder"
name = "Date finder"
version = "0.1.0"
kind = "agent"
entry = "AGENTS.md"
capabilities = [
  "fs:~/Documents/Projects:list",
  "fs:~/Documents/Projects:read",
  "fs:~/Documents/Docs:write",
  "model:local:invoke",
  "model:cloud:invoke",
]
provides = ["task:find-dates"]

[agent]
tools = ["fs_list", "fs_read", "fs_write"]
```

And plain language says how it works:

```markdown
<!-- components/org.example.date-finder/AGENTS.md -->
# Date finder

Read the notes in `~/Documents/Projects`. Write every date that matters to
`~/Documents/Docs/Dates.md`, the soonest first, with the note it comes from.
Never invent a date.
```

Restart the demo with a real model ([see below](#try-it)), and ask Hubio: *"Find
the dates in my projects."* It reads those notes and nothing else, and asks you
before it writes. An app is just as simple: [a manifest and a web
page](docs/ecrire-une-app.md).

## Try it

You need Linux, or Windows with WSL2, plus stable Rust and Node.js 22. On
Ubuntu or Debian:

```sh
sudo apt install build-essential clang cmake pkg-config libfontconfig1-dev \
  libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev libgbm-dev libegl1-mesa-dev

git clone https://github.com/Maxanox/Hubio && cd Hubio
cargo dev demo
```

The first build compiles Servo, so give it some time. The demo has its own home
folder, and never touches yours. At first a scripted model plays a few known
requests, such as *"Tidy up my downloads"*. For the real thing:

```sh
cargo dev demo --model gemma      # local: Gemma 4 E2B, downloaded once
cargo dev demo --model gemini     # cloud: add your key in Settings › Cloud provider
```

| Command | What it does |
|---|---|
| `cargo dev demo headless` | The core and the agents in text mode, without compiling Servo |
| `cargo dev doctor` | Checks which tools are missing |
| `cargo dev image && cargo dev vm` | Builds the whole OS image, then boots it in QEMU |
| `cargo dev check` | Runs what CI runs: format, clippy and tests |
| `cargo dev update` | Gets the latest version, then runs the demo |

<details>
<summary>Something doesn't work?</summary>

- **Under WSL**, the demo uses software rendering by itself. Elsewhere, if
  nothing is drawn, try `LIBGL_ALWAYS_SOFTWARE=1 cargo dev demo`.
- **`cargo dev check` and the compositor** also need `libudev-dev`,
  `libinput-dev`, `libseat-dev` and `libdrm-dev`. See
  [the compositor](docs/compositeur.md).
- **The OS image** needs podman and QEMU. See [os/README.md](os/README.md).

</details>

## Where it stands

Hubio is a young prototype, and a working one: about 87,000 lines of Rust and
more than 500 tests, and an OS image that boots in QEMU. It is **not ready to be
your daily system**.

| | |
|---|---|
| **Works today** | Everything in the screenshots above. Hubs, Home, Docs, Tables, web tabs, floating apps and Pulse. Threads, approvals, undo, labels and the audit log. Generated apps and widgets. Local and cloud models. The signed registry. |
| **In progress** | A signed OS image published for everyone, with updates and rollback. Games through Steam and gamescope, still to be tried on a real graphics card. |
| **Next** | Search by meaning in your own content. Apps delivered with their agents. Linux apps from Flathub. Agents and apps in WebAssembly. Your own MCP servers as tools for Hubio. |
| **One day** | A Rust kernel in place of Linux. [Asterinas](https://github.com/asterinas/asterinas) and [Redox](https://www.redox-os.org/) are the candidates. |

The limits we know about, plainly:

- Servo doesn't render every site well yet, and can't play the video of sites
  such as YouTube (it lacks MSE and EME).
- Servo's content processes aren't sandboxed yet. The bridges isolate apps from
  the system, but a flaw in the engine itself would get past them.
- We have tested in a window, under WSL and in QEMU, not yet across real
  machines.

## Build it with us

Most of the big questions of this kind of OS have no accepted answer yet. That
is what makes now a good time to join: what you build here can shape the
paradigm, not only the code.

| If you like… | You could… |
|---|---|
| **Security** | Break it. Write a [scenario](scenarios) where an agent does what it shouldn't, or help sandbox Servo's content processes |
| **Rust and systems** | Work on the core, the sandbox, updates, or the compositor on real hardware |
| **The Web platform** | Close the gaps that hold us back in Servo, or make web pages feel at home in the OS |
| **Interfaces** | Invent what replaces the desktop, in Svelte and CSS: [the UI](ui/README.md), [its motion](docs/mouvement.md), [widgets](docs/widgets.md) |
| **Agents and models** | Write a useful agent, or [benchmark small local models](docs/banc.md) on real tasks |
| **Writing** | Translate the docs. Most are still in French, and English opens them to everyone |

Start with **[CONTRIBUTING.md](CONTRIBUTING.md)**: setup, the few rules that
hold the architecture together, and how a change gets in. Have an idea, or an
objection? [Open an issue](https://github.com/Maxanox/Hubio/issues). A good
argument against a choice is a contribution too: they are all written down, with
their reasons, in [the decision log](docs/decisions.md) (in French).

## Find your way around

<details>
<summary>What is in each folder</summary>

| Folder | Role |
|---|---|
| [`crates/hubio-core`](crates/hubio-core) | The core, `hubiod`: identity, policy, labels, threads, audit, hubs, catalogue, app data |
| [`crates/hubio-tools`](crates/hubio-tools) | The tools agents and apps can call: files, docs, spreadsheets, hubs, search |
| [`crates/hubio-agent`](crates/hubio-agent) | The agent loop, and the process that runs each agent |
| [`crates/hubio-models`](crates/hubio-models) | `hubio-modeld` and the model providers |
| [`crates/hubio-updater`](crates/hubio-updater) | `hubio-updaterd`: system updates, the only service that runs bootc |
| [`crates/hubio-web`](crates/hubio-web) | `hubio-webd`: Web search and reading for agents, without an API key |
| [`crates/hubio-mcp`](crates/hubio-mcp) | `hubio-mcpd`: lets [an agent of yours, like Claude](docs/connected-agents.md), drive Hubio over MCP |
| [`crates/hubio-agent-sandbox`](crates/hubio-agent-sandbox) | The isolated shell |
| [`crates/hubio-wasm`](crates/hubio-wasm), [`wit/`](wit) | WebAssembly tools and their interfaces |
| [`crates/hubio-shell`](crates/hubio-shell) | The shell: Servo, the bridges, floating apps |
| [`crates/hubio-compositor`](crates/hubio-compositor) | The Wayland compositor |
| [`crates/hubio-registry`](crates/hubio-registry), [`crates/hubio-stored`](crates/hubio-stored) | The signed registry, and the service that downloads from it |
| [`crates/hubio-manifest`](crates/hubio-manifest), [`crates/hubio-protocol`](crates/hubio-protocol), [`crates/hubio-agent-events`](crates/hubio-agent-events) | The manifest, the core's protocol, the events of a thread |
| [`crates/hubio-eval`](crates/hubio-eval), [`scenarios/`](scenarios) | End-to-end scenarios, including the injections |
| [`crates/hubio-dev-cli`](crates/hubio-dev-cli) | `cargo dev` |
| [`components/`](components) | What ships with the system: Hubio itself, the other agents, Docs, Tables |
| [`ui/`](ui) | The interface, in SvelteKit |
| [`os/`](os) | The Fedora image and the QEMU scripts |
| [`docs/`](docs) | Design notes, one per subject. The illustrations of this page are HTML, in [`docs/visuals/`](docs/visuals) |

</details>

Hubio stands on the shoulders of [Servo](https://servo.org/),
[Smithay](https://github.com/Smithay/smithay),
[Wasmtime](https://wasmtime.dev/), [llama.cpp](https://github.com/ggml-org/llama.cpp),
[IronCalc](https://github.com/ironcalc/IronCalc) and [Svelte](https://svelte.dev/), and
owes ideas to [Fuchsia](https://fuchsia.dev/) and
[Redox](https://www.redox-os.org/).

## License

[Apache-2.0](LICENSE).
