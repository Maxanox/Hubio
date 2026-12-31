# Gérer les composants

Apps, agents et services se voient et se gèrent au même endroit : la page
**Composants** (`/components`, dans « Go anywhere », le menu du logo, ou
depuis Activité). Code : `crates/hubio-core/src/components.rs` (cœur),
`crates/hubio-tools/src/component.rs` (outils des agents),
`ui/src/routes/components/+page.svelte` (page).

![Composants](img/composants-2026-12-10.webp)

## Trois provenances

Quelle que soit la sorte (décision de Maxence, 2026-12-10) :

| Provenance | Quoi | Où | Modifier | Supprimer |
|---|---|---|---|---|
| `system` | livré avec Hubio | `/usr/share/hubio/components` (image) | non | non (on le désactive) |
| `user` | créé par l'utilisateur, y compris par un agent à sa demande (agent créé, app générée) | dossiers de l'utilisateur | agent : oui (page Agents) | oui |
| `external` | installé depuis une autre source | dossiers de l'utilisateur, avec la marque `.install.json` | non : il se met à jour en réinstallant une version plus grande | oui |

Les dossiers de l'utilisateur : `hubiod --user-apps`, `--user-agents`,
`--user-services` (`/var/lib/hubio-apps`, `-agents`, `-services` dans
l'image ; `~/.local/state/hubio-demo/…` en démo). Le cœur seul les écrit.

## Ce que la page montre et fait

- **Voir** : sorte, version, provenance, état (activé, désactivé, droits à
  approuver pour une app), droits, ce qu'il fournit ; pour un service, ses
  outils (nom et description) et son exécution (WebAssembly isolé) ; pour un
  agent, ses tâches et les outils qu'il utilise.
- **Activer, désactiver** : un composant désactivé reste installé mais ne
  sert plus. Une app ne s'ouvre plus et quitte l'accueil ; un agent
  ne reçoit plus de tâche ni de thread de Hubio, et ses tâches en cours ne
  peuvent plus appeler d'outil ni de modèle ; les outils d'un service
  sortent du registre (les agents ne les voient plus). L'état est gardé dans
  `<state>/components.json`. Hubio, l'agent natif, ne se désactive pas.
- **Installer, mettre à jour** : depuis un dossier sous `~` qui contient un
  `hubio.toml` et ses fichiers. Le cœur copie le dossier (fichiers ordinaires
  seulement, pas de lien symbolique, 2 000 fichiers et 64 Mio au plus) dans
  le dossier de l'utilisateur de sa sorte, puis le marque `external`. Un
  service WASM est compilé, et ses noms d'outils vérifiés, avant de remplacer
  quoi que ce soit. Le même id externe en version plus grande est une mise à
  jour ; un id du système ou créé par l'utilisateur est refusé. Une app
  installée n'a aucun droit avant l'approbation de l'utilisateur ; un agent
  ou un service nouveau arrive désactivé, l'utilisateur voit ses droits puis
  l'active (une mise à jour garde l'état). Une mise à jour d'agent ou de
  service qui peut faire plus que l'ancienne version (un droit qu'elle ne
  couvrait pas, un nouvel outil de service, un plan qui n'est plus exigé,
  plus d'outils ou des limites plus hautes pour un agent)
  **attend ton accord** : elle est gardée à côté (`.<id>.pending`),
  l'ancienne reste en place, et la page montre les droits ajoutés avec
  « Refuser » et « Autoriser et mettre à jour » (méthode
  `resolve_component_update {id, version, approve}` : la version est celle
  que tu as vue, une autre ne passe pas). Une app, elle, garde ses droits
  approuvés : ceux qu'une nouvelle version ajoute sont à réapprouver. Un agent installé est déclaratif
  (`entry` en `.md`), jamais un exécutable. Les fichiers copiés prennent les
  droits fixés par le cœur (2750 / 0640), pas ceux de la source.
  L'installation se fait sous le verrou du cœur (copie et compilation) :
  acceptable pour une action rare et approuvée.
- **Supprimer** : un composant `user` ou `external`, jamais un du système.
- **Services du système** : le cœur (`hubiod`), les modèles
  (`hubio-modeld`) et le bac à sable (`hubio-agent-sandboxd`), sondés par le
  cœur (en marche, injoignable, non configuré). Ils viennent avec l'image et
  se gèrent par systemd : la page les montre, sans action.

## Méthodes du cœur

Réservées à l'utilisateur (le shell), auditées (`component_enabled`,
`component_disabled`, `component_installed`, `component_updated`, et les
suppressions).

| Méthode | Rôle |
|---|---|
| `components_overview` | tous les composants, les services du système, les sortes installables |
| `set_component_enabled {id, enabled}` | activer ou désactiver |
| `install_component {source}` | installer ou mettre à jour depuis `~/…` |
| `delete_component {id}` | supprimer (agent et app : mêmes règles que `delete_agent`, `delete_app`) |
| `resolve_component_update {id, version, approve}` | accepter ou refuser la mise à jour en attente d'un agent ou d'un service (plus de droits) |

`list_components` ne rend plus les composants désactivés.

## Pour un agent

« Ce que je peux faire, un agent peut le faire s'il a la capability. » Les
outils `component_list`, `component_enable`, `component_disable`,
`component_install` et `component_delete` appellent ces mêmes méthodes.
Ils demandent `component:*:list`, `component:<id>:enable|disable|delete` et
`component:new:install`. Par défaut, lister est autorisé et le reste est à
demander à chaque fois (type `component`, voir `policy.rs`). Hubio les
détient.
