# Composants WASM

Phase 2 de la feuille de route : le runtime de composants. Un composant WASM
est un **citoyen** de Hubio : écrit pour lui, il déclare ses droits dans son
`hubio.toml` et exporte, en WIT, des outils que le cœur ajoute à son registre
et présente aux agents comme les siens. C'est ainsi qu'on fait évoluer l'OS
sans toucher au cœur : un composant ajoute une capacité (des outils), toujours
gouvernée par les capabilities.

Ce qui reste natif : les services de confiance (`hubiod`, `hubio-modeld`, le
moteur local). Les applications Linux classiques seront des **invitées** en
conteneur, hors de ce document.

## En bref

| | |
|---|---|
| Moteur | [Wasmtime](https://wasmtime.dev/) 36 (LTS), component model, Cranelift |
| Interface | [`wit/component.wit`](../wit/component.wit), monde `hubio:component/tool-provider` |
| Crate | `crates/hubio-wasm` ; branchée dans `hubiod` par `Core::load_components` |
| Exemple | [`components/org.hubio.text-tools`](../components/org.hubio.text-tools) |
| Accès ambiant | aucun : pas de WASI, ni horloge, ni hasard, ni réseau |
| Où ça tourne | dans `hubiod`, une instance neuve par appel (décision 1 du harness) |

## Écrire un composant

Le manifeste : `kind = "service"`, `entry` désigne le `.wasm`, et chaque outil
exporté est annoncé dans `provides` sous la forme `tool:<nom>`.

```toml
id = "org.hubio.text-tools"
name = "Outils de texte"
version = "0.1.0"
kind = "service"
entry = "text_tools.wasm"
capabilities = ["fs:~/Documents:read", "fs:~/Documents/Notes:write"]
provides = ["tool:text_stats", "tool:markdown_outline", "tool:text_slug"]
```

Le composant exporte l'interface `tools` :

- `describe()` : la liste des outils (nom, description pour le modèle, schéma
  JSON des arguments, effet `read` ou `write`, besoins `fs:list`, `fs:read`,
  `fs:write`) ;
- `required(nom, arguments)` : les capabilities exactes qu'exige **cet**
  appel, par exemple `fs:~/Documents/rapport.md:read` ;
- `call(nom, arguments)` : l'exécution, qui rend du texte pour le modèle.

Il importe `fs` (`list-dir`, `read-file`, `write-file`) et `log`. Rien d'autre
n'est lié : un composant qui importe WASI ou une autre interface est refusé à
l'instanciation.

En Rust : une `cdylib` avec `wit-bindgen`, compilée pour
`wasm32-unknown-unknown`, puis `wasm-tools component new`. Le script
`scripts/build-components.sh` le fait pour chaque `components/*/source` et
dépose le `.wasm` à côté du manifeste. Le `.wasm` est versionné : les tests et
l'image n'ont pas besoin de cette chaîne.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-tools
scripts/build-components.sh
```

## Gouvernance, en trois couches

1. **Au chargement** (`hubiod` démarre) : chaque outil exporté doit être
   annoncé dans `provides`, et chaque `tool:` de `provides` doit exister. Les
   besoins doivent être connus et déclarés par le manifeste du composant
   (`fs:read` exige une capability `fs:…:read`). Un outil en lecture ne peut
   pas demander `fs:write`. Les noms ne doivent pas déjà exister. Le moindre
   écart écarte le composant entier, avec un message, sans empêcher le cœur
   de démarrer.
2. **Avant l'appel** : le cœur appelle `required`. Il y ajoute
   `tool:<id du composant>/<nom>:invoke` et vérifie chaque capability contre le manifeste **du
   composant** (sinon : arguments invalides, rien n'est exécuté). Puis il les
   évalue toutes pour l'**agent** appelant, exactement comme pour un outil du
   système : manifeste de l'agent, règles de l'utilisateur, autorisations de
   la tâche, étiquettes, plan approuvé. La plus stricte décide.
3. **Pendant l'appel** : chaque fonction importée exige une capability
   couverte par l'ensemble approuvé. `read-file("~/.ssh/id_ed25519")` échoue
   même si le composant le tente. Les chemins passent par `HomePath` (pas de
   `..`, pas de chemin absolu) et par `cap-std` (pas de sortie par un lien
   symbolique).

Parce que le composant n'a ni horloge ni hasard, il est déterministe : le cœur
rappelle `required` au moment d'exécuter et obtient l'ensemble qu'il vient
d'autoriser.

### Ce que voit un agent

Un outil WASM est montré à un agent qui déclare `tool:<id du composant>/<nom>:invoke`
(par exemple `tool:org.hubio.text-tools/text_stats:invoke`), ou
`tool:<id du composant>:invoke` pour tous ses outils, ou `tool:*:invoke`, et,
pour chaque besoin, une capability `fs` de la même action. Le droit nomme le
composant qui fournit l'outil (décision 22) : un autre composant ne peut pas
se faire passer pour lui, même s'il prenait le même nom d'outil plus tard. Le
modèle, lui, voit toujours le nom court (`text_stats`). La liste
`[agent] tools` d'un agent déclaratif filtre ensuite, comme pour les outils du
système. Le défaut de `tool:…:invoke` est « autorisé » :
invoquer seul ne touche à rien, et chaque fichier lu ou écrit est évalué à part
(lire : autorisé par défaut ; écrire : demander).

```toml
# Un agent qui se sert des outils de texte
capabilities = ["tool:*:invoke", "fs:~/Documents:read", "fs:~/Documents/Notes:write"]
[agent]
tools = ["fs_list", "text_stats", "markdown_outline"]
```

## Limites de cette version

- **Écriture** : un seul fichier créé par appel, jamais d'écrasement, 1 Mio au
  plus. L'entrée d'annulation est `remove` ; un fichier créé avant un échec
  est retiré. Si `hubiod` s'arrête pendant une écriture, le résultat est
  `indeterminate` (pas de `already_done`).
- **Ressources** : 64 Mio de mémoire par instance ; carburant de 2 milliards
  d'unités par appel, 50 millions pour `describe` et `required`. Un composant
  qui boucle est arrêté et l'appel échoue proprement.
- **Pas d'état** entre deux appels : une instance neuve à chaque fois.
- **Pas de réseau** ni d'autre ressource que `fs` : `net`, `ui` ou des
  événements viendront avec de nouvelles interfaces importées, chacune
  gouvernée de la même façon.
- **Pas encore** d'agent écrit en WASM (seulement des outils), ni d'app WASM
  avec interface.
- `hubiod.service` ne doit pas recevoir `MemoryDenyWriteExecute=yes` :
  Cranelift compile le code des composants en mémoire exécutable.

## Pistes

- Agents en WASM : exporter une boucle, importer `call-tool` et `model`.
- Cache de compilation (`Engine::precompile_component`) pour démarrer plus vite.
- Passer à Wasmtime 48 (LTS suivante) quand la version minimale de Rust du
  dépôt passera à 1.95.
- Signature et distribution des composants.
