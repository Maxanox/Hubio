# Écrire une app Hubio

Une app Hubio est une page Web, servie depuis le dossier de son composant,
qui s'ouvre dans le shell, **dans sa propre vue** (une WebView du même moteur que l'accueil, avec son origine `hubio://app/<id>/`). Elle ne voit que ses propres fichiers
et les outils de fichiers que son `hubio.toml` déclare. L'exemple de
référence est **Docs** (`components/org.hubio.docs`), une app de docs en
Markdown : ce guide la suit pas à pas.

![L'app Docs rendue par Servo](img/app-docs-servo-2026-12-10.webp)

## Pourquoi Docs

Docs sert tous les jours, et montre tout le modèle en peu de code :

- une vue isolée (son propre pont, son propre processus de contenu), ouverte depuis l'accueil ;
- des droits déclarés dans le manifeste, et rien d'autre : lister, lire,
  écrire et mettre à la corbeille dans `~/Documents/Docs` ;
- un dossier **partagé avec les agents** : l'agent « Résumés de dossier »
  (`org.hubio.folder-summarizer`) y écrit ses docs, et l'app les montre dès
  qu'elles apparaissent. Demande à Hubio « Fais un doc de mes projets »,
  approuve l'écriture, et le doc arrive dans Docs avec un badge « nouveau ».

## Les fichiers

```text
components/org.hubio.docs/
├── hubio.toml     le manifeste : identité et droits
├── index.html     la page (structure)
├── docs.css      la mise en page (les couleurs viennent du thème de Hubio)
├── docs.js       la logique de l'app
├── markdown.js    un rendu Markdown court, qui échappe tout le texte
└── hubio.js       le client de l'API des apps, à copier tel quel
```

Pas de build : du HTML, du CSS et du JavaScript servis tels quels. Une app
peut aussi être construite avec SvelteKit ou autre chose, tant que le
résultat est un dossier de fichiers statiques.

## 1. Le manifeste

```toml
id = "org.hubio.docs"
name = "Docs"
version = "0.1.0"
kind = "app"
entry = "index.html"
capabilities = [
  "ui:window:open",
  "fs:~/Documents/Docs:list",
  "fs:~/Documents/Docs:read",
  "fs:~/Documents/Docs:write",
  "fs:~/Documents/Docs:delete",
]
provides = []
```

- `id` : le nom du dossier du composant, et l'`app_id` Wayland de la fenêtre.
- `kind = "app"` : l'accueil la montre dans la grille des apps.
- `entry` : la page ouverte au lancement (`hubio://app/<id>/<entry>`).
- `capabilities` : **tout** ce que l'app peut faire. Une portée couvre ce qui
  est dessous (`~/Documents/Docs` couvre `~/Documents/Docs/a.md`). Demande
  le moins possible : Docs ne peut ni lire `~/Documents`, ni toucher à
  `~/Downloads`.

### Servir de vue dans un hub (facultatif)

Une app peut déclarer qu'elle sait aussi s'ouvrir **dans un hub**, avec des
droits réduits aux ressources du hub :

```toml
[hub]
opens = ["doc"]   # les types de ressources qu'elle ouvre : doc, file
```

Sans cette table, l'app s'ouvre seule, en plein écran, avec sa portée
normale : c'est le cas de la plupart des apps (jeux, lecteurs, apps Linux
invitées). Avec elle, l'accueil peut l'ouvrir depuis un hub
(`hubio://app/<id>/<entrée>?hub=<hub>`, et `&open=<chemin>` pour une
ressource seule). Le pont de sa vue porte alors le hub, et le cœur n'accepte
que les appels sur les ressources du hub dont l'app ouvre le type (et que
son manifeste couvre) ; un fichier créé par `fs_write` est rangé dans le
hub. Voir [hubs.md](hubs.md#les-apps-et-les-hubs-étape-3).

### Flotter par-dessus le reste (facultatif)

Une app qu'on veut garder sous les yeux (un minuteur, un lecteur) peut
déclarer qu'elle sait **flotter** dans une petite fenêtre par-dessus tout,
déplaçable et redimensionnable (bouton Float, Super+P) :

```toml
[pip]
size = [300, 210]      # taille de départ, en pixels CSS (facultatif)
min_size = [200, 140]  # taille minimale (facultatif)
```

Prévoir une mise en page qui reste lisible petite (tailles en `vmin`, par
exemple). Voir [flottantes.md](flottantes.md).

### Publier un widget (facultatif)

Une table `[widget]` (`label = "Last score"`) permet à l'app de montrer un
widget dans le Home et dans les hubs : une carte simple ou un arbre de
briques, donné par `widget.set(...)` du SDK. Une carte dit aussi ses
changements à venir (`timeline`), quand elle se périme (`expires_ms`), un
échec de mise à jour (`error`) et son importance du moment (`relevance`).
Il peut ouvrir l'app sur une chose (`item`, lu par `widget.item()`) et
porter des actions que le cœur joue sans l'app (`actions` : écrire ou
ajouter dans son stockage clé-valeur).
Tout est dans [widgets.md](widgets.md).

### Montrer son activité dans Pulse (si elle dure)

Pulse est le centre vivant de la barre du haut : ce qui se passe maintenant,
par-dessus toutes les apps. **Toute app qui fait quelque chose dans le
temps doit l'utiliser** : un minuteur, une musique ou une vidéo qui joue,
une importation ou une tâche longue avec sa progression. Il faut la table
et le droit :

```toml
capabilities = ["pulse:bar:show"]

[pulse]
label = "Focus timer"
```

Puis, dans l'app :

```js
import { pulse } from "hubio://sdk/hubio.js";

// Avant l'accord du droit, ces appels échouent : on les attrape.
pulse.set({ title: "Focus", value: "Thesis",
            ends_at: Date.now() + 25 * 60_000, controls: ["pause", "stop"] }).catch(() => {});
pulse.onControl((control) => { /* "pause", "stop"… */ });
pulse.done({ title: "Focus is over" }).catch(() => {});
pulse.clear().catch(() => {});
```

- Appeler `set` au départ et à chaque changement (pause, morceau suivant),
  jamais chaque seconde : avec `ends_at`, Pulse compte lui-même.
- Champs : `title` (≤ 60), `value` (≤ 40), `caption` (≤ 80), `progress`
  (0 à 1), `ends_at` (dans les 24 h), `playing`, `controls` parmi `play`,
  `pause`, `previous`, `next`, `stop`, `open` (3 au plus). Du texte
  seulement, montré comme une donnée.
- `done` : un message court à la fin (un toutes les 5 s au plus).
- L'activité s'éteint quand l'app se ferme, une minute après `ends_at`, ou
  après 6 h sans nouvelles. L'utilisateur peut faire taire une app dans
  Settings › Pulse.
- Attraper les erreurs de ces appels : avant l'accord du droit, ils
  échouent, et l'app doit marcher sans Pulse.

Exemple complet : le minuteur `examples/store/org.atelier.focus-timer`.
Une app générée par Hubio reçoit la table et le droit par le champ `pulse`
de `app_create`. Tout est dans [pulse.md](pulse.md).

## 2. Les adresses d'une fenêtre d'app

| Adresse | Ce qu'elle fait |
|---|---|
| `hubio://app/<son id>/<fichier>` | Ses propres fichiers (HTML, CSS, JS, images) |
| `hubio://api/<outil>?params=<JSON encodé>` | Un outil de fichiers, exécuté par le cœur |
| `hubio://theme/hubio.css` | Le thème de Hubio, le même pour toutes les fenêtres (voir plus bas) |
| `hubio://system/hub` | Le hub dont l'app est la vue (nom, ressources qu'elle ouvre), ou `null` |
| `hubio://system/hubs` | Les hubs qui rangent des ressources que l'app ouvre et peut lire, avec ces ressources (Docs y voit le hub de chaque doc) |
| `hubio://system/untag?path=` | Dans un hub : le doc perd l'étiquette du hub (le fichier reste) |
| `hubio://system/content-box?x=&width=` | Dit à l'accueil où est la colonne où l'on lit ou écrit (pixels CSS de la vue) : la barre d'intention s'y centre |
| `hubio://system/trail?now=` | Ce que l'app a d'ouvert et ce qu'elle pourrait montrer d'autre, pour le fil d'Ariane (« Apps › Tables › Lisbon trip » et son menu) : `trail.set` et `trail.onPick` du SDK. Le choix revient à l'app par `window.__hubioTrail` |
| `hubio://system/open?path=` | Apps du système seulement, juste après un clic : ouvre un fichier (`~/…`) là où il se lit (une autre app, ou Files) |
| `hubio://system/picture?path=` | Apps du système seulement : une image de `~/Documents/Docs/` ou `~/Pictures/`, à mettre dans un `<img>` |
| `hubio://system/paste_picture?name=` | Apps du système seulement : range l'image copiée dans `~/Documents/Docs/Pictures` et rend son chemin (`null` : pas d'image copiée) |
| `hubio://system/add_picture?step=start\|data\|end` | Apps du système seulement : y range l'image que l'utilisateur vient de choisir |

Tout le reste est refusé : les méthodes du cœur (`hubio://core/…`), la
session de l'accueil (`hubio://shell/…`), l'interface (`hubio://ui/…`) et les
fichiers des autres apps. Une app ne quitte jamais ses fichiers. Un lien
`https://` cliqué dans une app du système (un doc, par exemple) s'ouvre en
visite, par-dessus. Dans une app faite par Hubio, un lien ne mène nulle part :
son adresse pourrait emporter ce que l'app sait lire.

Seul `GET` passe (Servo ne transmet pas le corps des requêtes) : les
arguments voyagent dans l'URL, encodés.

### Pas de barre de titre

Une app qui ouvre une chose à la fois (un doc, un classeur, une recette) ne
répète ni son nom ni celui de la chose : la barre du haut les dit déjà. Elle
donne la chose ouverte à `trail`, replie sa liste quand quelque chose est
ouvert (`hubio://theme/pane.js` et `pane.css` : un bouton, Ctrl+Maj+L, le
choix est retenu) et range dans un menu « … » ce qui sert rarement (chemin,
corbeille, export). Docs et Tables sont faites ainsi.

### Le thème : `hubio://theme/hubio.css`

Toute fenêtre, d'app comme de l'accueil, peut charger le thème de Hubio, que
le shell sert (source : `ui/theme/hubio.css`), avec le look choisi dans
Settings › Appearance :

```html
<link rel="stylesheet" href="hubio://theme/hubio.css">
<body class="hb-app">
```

Il apporte la police (Inter, embarquée), les jetons `--hb-*` (couleurs,
rayons, tailles de texte) et des classes pour les éléments courants :
`hb-btn` (`primary`, `quiet`, `danger`), `hb-input`, `hb-label`, `hb-chip`,
`hb-card`, `hb-row`, `hb-kbd`, `hb-title`, `hb-text`, `hb-hint`. La règle,
pour qu'une app ait l'allure du système : aucune couleur en dur, toujours un
jeton, et l'app suit le thème de l'utilisateur, clair ou sombre, même
ouverte ([appearance.md](appearance.md)). Un SVG en ligne ne lit pas les
jetons sous Servo : `rgb(126, 129, 142)` se lit sur les deux. Une liste dans un panneau latéral, le contenu dans une colonne de
lecture de 44rem. `docs.css` ne contient que la mise en page de Docs.

Le shell sert aussi KaTeX (source : `ui/theme/katex/`, version 0.16) pour
afficher des formules mathématiques. Docs s'en sert pour les `$…$` et
`$$…$$` de ses docs :

```html
<link rel="stylesheet" href="hubio://theme/katex/katex.min.css">
<script src="hubio://theme/katex/katex.min.js"></script>
<!-- puis : katex.renderToString(tex, { output: "html", throwOnError: false }) -->
```

Rendre en `output: "html"` (c'est ce qui est vérifié sous Servo), puis, une
fois le HTML dans la page, passer sur ses SVG comme `fixMath` dans
`components/org.hubio.docs/markdown.js` : Servo dessine un SVG en ligne
sans la feuille de style de la page (le trait d'une racine sortirait noir)
et réduit les SVG de 400em de large de KaTeX (le symbole de la racine
disparaîtrait).

## 3. Appeler un outil

`hubio.js` enveloppe l'API :

```js
const { entries } = await hubio.call("fs_list", { dir: "~/Documents/Docs" });
const { content } = await hubio.readText("~/Documents/Docs/Courses.md");
await hubio.call("fs_save", { path: "~/Documents/Docs/Courses.md", content });
```

`hubio.call` rend le résultat de l'outil, ou lève une `Error` dont le message
est lisible (« org.hubio.docs n'a pas déclaré fs:~/Documents:list dans son
hubio.toml »).

| Outil | Arguments | Capability exigée |
|---|---|---|
| `fs_list` | `dir` | `list` sur le dossier |
| `fs_stat` | `path` | `read` |
| `fs_read` | `path`, `offset`, `limit` (16 Kio au plus) | `read` |
| `fs_search` | `dir`, `pattern` | `list` |
| `fs_write` | `path`, `content` : crée, **n'écrase jamais** | `write` |
| `fs_save` | `path`, `content` : crée ou remplace | `write` |
| `fs_mkdir` | `path` | `write` |
| `fs_move` | `from`, `to_dir` | `move` sur la source, `write` sur la cible |
| `fs_trash` | `path` : à la corbeille, récupérable | `delete` |

Ce sont les outils des agents, avec un ajout : **`fs_save`**, le seul outil
qui remplace un fichier existant. Il est réservé aux apps (un agent ne l'a
jamais), car c'est l'utilisateur qui vient de taper ce qu'il enregistre. La
version précédente est gardée dans `~/.hubio/versions/…`, et le remplacement
est atomique. Docs crée une nouvelle doc avec `fs_write` (un nom libre,
tiré du titre) et enregistre les suivantes avec `fs_save`.

Les apps n'ont ni plan, ni délégation, ni shell : ce sont des outils
d'agents.

Pour son propre état (pas les documents), une app déclare
`storage:kv:readwrite` ou `storage:db:readwrite` et a un clé-valeur ou une
base SQLite à elle, gardés par le cœur : voir `docs/stockage.md`. Docs y
garde la dernière doc ouverte et les sections repliées
(`hubio.storage.get` / `set`).

Pour que ses propres choses (une recette, une tâche, un signet) sortent
dans la recherche de l'OS (Super+K), une app déclare `index:app:write` et
les donne avec `hubio.index.put(key, { title, text })` (puis `remove(key)`,
`clear()`). Elle écrit seulement : une app ne cherche pas dans l'OS. À
refaire au lancement de l'app (`put` remplace). Voir `docs/catalogue.md`.

Pour se servir de ce que l'utilisateur a dit de lui (son prénom dans un
accueil, son adresse dans un en-tête), une app déclare un droit par champ,
`profile:first_name:read`, et lit `await profile.get()` du SDK : les champs
permis, `null` quand ils sont vides. Voir [profil.md](profil.md).

## 4. Ce que fait le cœur

Le pont de la fenêtre (`crates/hubio-shell/src/bridge.rs`) traduit
`hubio://api/<outil>` en une requête `app_tool` au cœur, avec l'identifiant
de l'app. C'est le pont, pas la page, qui dit de quelle app vient l'appel.
Le cœur (`app_tool`, dans `crates/hubio-core/src/broker.rs`) :

1. vérifie que l'app existe et est bien une app ;
2. calcule les capabilities exigées par l'appel (les mêmes règles que pour un
   agent) et refuse s'il en manque une au manifeste ;
3. exécute l'outil dans la racine des données de l'utilisateur ;
4. audite chaque écriture au nom de l'app (`app_tool` dans le journal
   d'audit). Les lectures ne sont pas auditées : une app relit souvent son
   dossier.

Pas de demande d'accord ni de budget : l'utilisateur agit lui-même, dans une
app qu'il a installée avec ces droits (décision 15 de
[decisions.md](decisions.md)).

## 5. Travailler avec les agents

Une app et un agent se rencontrent dans un dossier. Docs relit
`~/Documents/Docs` toutes les trois secondes (`fs_list`, puis `fs_read` des
seules docs dont la taille a changé) :

- un doc apparue pendant que l'app est ouverte reçoit un badge « nouveau »
  et un message ;
- si le doc ouverte change ailleurs, l'aperçu se met à jour, sauf si tu es
  en train de la modifier (un message prévient alors que ton enregistrement
  la remplacera).

Côté agent, rien de spécial : `org.hubio.folder-summarizer` déclare
`fs:~/Documents/Docs:write`, et son écriture passe par la politique (par
défaut : ton accord, dans l'accueil).

## 6. Pièges de Servo 0.8

- Pas d'emoji dans l'interface : des icônes en SVG. (Ceux que l'on écrit
  soi-même s'affichent en couleur, avec la police Noto de l'image.)
- Un SVG en ligne n'hérite pas de la couleur CSS : couleur en attribut
  (`stroke="rgb(…)"`), et ne jamais modifier un SVG après coup (tous les SVG
  de la page clignotent). Les boutons qui changent sont en texte.
- Le focus d'un champ vide sélectionne le texte indicatif : sélection rendue
  transparente (`input:placeholder-shown::selection`).
- Pas de `alert`, `confirm` ni `prompt` : un message dans la page.
- Un `<select>` s'écrit normalement : le shell injecte dans chaque fenêtre de
  quoi dessiner sa liste d'options (`ui/theme/controls.js`), et le curseur
  d'un champ vide.
- `:focus-within` n'existe pas, et une règle dont la liste de sélecteurs le
  contient est ignorée en entier : poser une classe au focus (voir
  `.search.focus` dans Docs).
- Une case de `<table>` (`td`, `th`, même en `position: relative`) ne sert
  de repère ni à un enfant en `position: absolute` (il se place et se
  dimensionne d'après un ancêtre plus haut : l'éditeur de Tables couvrait
  toute la grille) ni au `position: sticky` (une case collante reste prise
  dans sa ligne). Pour une grille avec en-têtes ou volets figés, mettre le
  tableau en blocs et en lignes flex (`components/org.hubio.tables/tables.css`).

## Essayer

```bash
cargo dev demo compositor   # ou : scripts/demo.sh compositor
```

Ouvre Docs depuis l'accueil. La démo dépose deux docs (« Bienvenue dans
Docs », « Courses ») et un dossier `~/Documents/Projets`. Reviens à
l'accueil (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>H</kbd>), demande à Hubio
« Fais un doc de mes projets », approuve l'écriture, puis retourne dans
Docs (<kbd>Alt</kbd>+<kbd>Tab</kbd>) : le doc « Projets » est là. Pour
rejouer, mets-la à la corbeille depuis l'app.

Une fenêtre d'app seule, sans l'accueil :

```bash
hubio-shell --engine servo --socket ~/.local/state/hubio-demo/hubio.sock \
  --components components --app org.hubio.docs \
  --url hubio://app/org.hubio.docs/index.html
```

## Pour une nouvelle app

1. Copie `components/org.hubio.docs` sous `components/<ton id>/`.
2. Change `id`, `name` et les `capabilities` (le moins possible).
3. Garde `hubio.js`, remplace le reste.
4. `cargo test -p hubio-manifest` vérifie que le manifeste se lit.
