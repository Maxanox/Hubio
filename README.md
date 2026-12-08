# Hubio

Hubio est un système d'exploitation où le Web est le runtime et le moteur de
rendu universels, et où les agents IA sont des composants de première classe,
au même rang que les applications et les services. Le code est surtout en Rust.

Ce dépôt contient le prototype de la phase 1 : une tranche verticale qui tourne
dans QEMU. On démarre, le shell s'affiche, une app s'ouvre, et un agent range
des fichiers en demandant l'approbation de l'utilisateur, chaque action étant
inscrite au journal d'audit.

## Organisation

| Dossier | Rôle |
|---|---|
| `crates/hubio-manifest` | Lecture et validation de `hubio.toml` et des capabilities `type:portée:action` |
| `crates/hubio-core` | Le cœur : politique d'autonomie, tâches et budgets, audit chaîné, IPC JSON sur socket Unix, démon `hubiod` |
| `crates/hubio-shell` | Le shell : moteur Web derrière le trait `UiEngine` (Servo en essai, WPE WebKit en repli), pont `hubio://` vers le cœur |
| `ui/` | L'interface du shell (HTML), servie par `hubio://ui/` |
| `components/` | Les composants d'exemple, un dossier par id avec son `hubio.toml` |
| `wit/hubio.wit` | La spec de l'interface Hubio (référence ; le prototype la transporte en JSON) |
| `os/` | L'image système Fedora bootc 45 et les scripts QEMU. Seul ce dossier connaît Fedora |
| `docs/` | Décisions et plan de l'essai Servo |

Deux règles tiennent l'architecture : seul `hubio-shell` dépend de Servo (et
seulement avec l'option `servo`), et aucune app ni aucun agent ne parle à Linux
en dehors de l'interface Hubio.

## Essayer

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

Avec Servo (long à compiler, voir `docs/essai-servo.md`) :

```sh
cargo run -p hubio-shell --features servo -- --engine servo --embedded-core
```

L'image système : voir `os/README.md`.

## Licence

Apache-2.0, voir `LICENSE`.
