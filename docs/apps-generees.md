# Des apps sur demande

On demande à Hubio, depuis l'accueil : « Crée-moi une app tableau de bord
avec l'heure, la batterie et mes téléchargements ». Hubio confie le travail
au **créateur d'apps**, qui écrit le code de l'app. Elle apparaît dans
l'accueil, marquée « à approuver » : on lit ce qu'elle demande, on approuve,
elle s'ouvre dans le shell et reçoit ses données.

![L'app générée apparaît dans l'accueil, « à approuver »](img/accueil-app-a-approuver-2026-12-10.webp)

![Le panneau de ses droits](img/droits-de-l-app-2026-12-10.webp)

![« Mon tableau de bord », écrite par le créateur d'apps, rendue par Servo](img/app-tableau-de-bord-servo-2026-12-10.webp)

## En bref

| | |
|---|---|
| Qui écrit | `org.hubio.app-builder` (« Créateur d'apps »), agent déclaratif qui détient `app:*:create` |
| Quoi | du vrai code : HTML, CSS, JavaScript (modules), 16 fichiers et 1 Mio au plus |
| Avec quoi | le SDK servi par le shell : `hubio://sdk/hubio.js` et `hubio://sdk/hubio.css` |
| Où | le dossier des apps générées : `hubiod --user-apps` (`/var/lib/hubio-apps` dans l'image, `~/.local/state/hubio-demo/apps` en démo), écrit par le cœur seul |
| Dans un hub | une app créée (ou réécrite) dans un thread d'un hub est rangée dans ce hub par le cœur, avec un bloc Apps si la vue d'ensemble est rangée ; `app_create` le dit (`hub`, `in_hub`) et `app_catalog` liste les `hubs` de chaque app |
| Lancement | comme toute app : une WebView du moteur de l'accueil, avec son origine et son propre pont (décision 17) |
| Droits | aucun avant l'approbation de l'utilisateur, puis ceux de son manifeste, vérifiés par le cœur à chaque accès |
| Code | `crates/hubio-core/src/apps.rs`, `crates/hubio-tools/src/app.rs`, `crates/hubio-shell/sdk/` |

## Le parcours

1. **Demande** : l'utilisateur écrit à Hubio. Hubio appelle `agents_list`,
   trouve l'agent qui offre `task:create-app` et lui confie un thread
   (`task_delegate`).
2. **Écriture** : le créateur d'apps appelle `app_catalog` (les outils
   qu'une app peut appeler, avec leurs schémas ; les droits possibles ; les
   apps déjà générées), puis `app_create` avec le nom, une description, les
   droits demandés et les fichiers. Ces deux outils sont calculés par le
   cœur, comme `task_delegate`. Écrire une app est autorisé par défaut :
   rien ne touche aux données de l'utilisateur.
3. **Le cœur écrit l'app** dans `<dossier>/user.<nom>/` d'un coup (dossier
   temporaire puis renommage) : `hubio.toml` (`kind = "app"`, écrit par le
   cœur), `app.json` (description, auteur, thread) et les fichiers. Audité
   (`app_created`, `app_updated`).
4. **Approbation** : l'accueil relit `list_apps` et montre la tuile « à
   approuver ». Ouverte depuis un hub, un widget ou un lien, elle montre
   d'abord le même panneau. Le panneau des droits dit qui l'a écrite (et dans quel
   thread), ce qu'elle fait, et chaque droit en clair. « Approuver et
   ouvrir » appelle `approve_app` (audité) puis lance l'app. On peut ensuite
   retirer ses droits (`revoke_app`) ou la supprimer (`delete_app`).
5. **Usage** : la fenêtre de l'app ne parle au cœur que par son pont, qui
   fixe son identité. Chaque accès est vérifié contre les droits
   **accordés**.

Pour modifier une app, on le redemande à Hubio : le créateur d'apps la
réécrit (`app_create` avec `app = "user.<nom>"`). Si elle ne demande rien de
plus, l'approbation reste ; sinon, elle redevient « à approuver ».

## Ce qu'une app générée peut demander

| Droit | Ce qu'il ouvre |
|---|---|
| `fs:~/<dossier>:list` | lister le dossier (`fs_list`) |
| `fs:~/<dossier>:read` | lire ses fichiers, y chercher par nom (`fs_read`, `fs_search`, `fs_stat`) |
| `fs:~/<dossier>:write` | créer un fichier ou un dossier sans écraser (`fs_write`, `fs_mkdir`), remplacer un fichier en gardant sa version précédente (`fs_save`) |
| `fs:~/<dossier>:move` | déplacer un fichier dans un dossier, sans écraser (`fs_move`) |
| `fs:~/<dossier>:delete` | mettre un fichier à la corbeille de Hubio (`fs_trash`) : rien n'est effacé |
| `tool:<id du composant>/<outil>:invoke` | appeler l'outil d'un composant WASM (ex. `tool:org.hubio.text-tools/text_stats:invoke`), plus les droits `fs` qu'il exige ; ses chemins sont aussi vérifiés contre le manifeste du composant |
| `system:status:read` | batterie et réseau (`hubio://system/status`) |
| `task:*:read` | les threads et leur état (`hubio://system/threads`, méthode `app_tasks`) |
| `storage:kv:readwrite` | son clé-valeur à elle (`storage` du SDK), voir `docs/stockage.md` |
| `storage:db:readwrite` | sa base SQLite à elle (`db` du SDK), voir `docs/stockage.md` |
| `ui:window:open` | ouvrir sa fenêtre (ajouté d'office) |

Rien d'autre : `app_create` refuse un droit de réseau, de modèle, de shell,
de délégation, de gestion des agents ou de création d'apps, un chemin hors
de `~`, ou un outil qui n'est pas ouvert aux apps. Les apps du système
(Docs) gardent les droits de leur manifeste, installés avec elles.

### Les garde-fous d'une app qui agit

Une app générée peut écrire, déplacer et mettre à la corbeille, avec les
mêmes garde-fous que les autres apps :

- **droits déclarés** dans son manifeste, dossier par dossier et action par
  action ; le panneau des droits signale ceux qui modifient (« modifie ») ;
- **approbation** de l'utilisateur avant tout accès, et de nouveau si une
  réécriture demande un droit de plus ;
- **politique du cœur** : une règle « refuser » de l'utilisateur
  (`fs:~/Documents:write`, par exemple) l'emporte sur l'approbation ; l'app
  reçoit l'erreur ;
- **audit** : chaque écriture, chaque appel d'outil de composant et chaque
  refus par une règle est noté (`app_tool`, avec l'outil, les droits et le
  résultat) ;
- **rien d'irréversible** : les outils n'écrasent pas (`fs_save` garde la
  version précédente) et `fs_trash` met à la corbeille au lieu d'effacer.

## Images

Une app n'a pas de réseau et `app_create` n'écrit que du texte : une image
entre par `app_image_add` (`crates/hubio-tools/src/app_image.rs`), depuis un
fichier de `~` ou une adresse https.

- **Accord** : `app:<id>:import`, demandé pour chaque image quel que soit le
  profil de Settings › Safety (seule une exception ajoutée là le lève : ni
  « Always » ni « For the task », qui vaudraient pour toute image ; un plan
  approuvé, qui montre chaque image, vaut accord), plus le droit de lire la source (`fs:<fichier>:read` ou `net:<hôte>:read`). La
  carte dit quelle image, de quel site, sous quelle licence.
- **Contrôles** : le type vient des octets (PNG, JPEG ou WebP), jamais du nom
  ni du site, et l'extension doit suivre. 8 Mo et 40 mégapixels par image,
  24 images et 40 Mo par app. Une app générée seulement.
- **Web** : c'est `hubio-webd` qui lit l'adresse (jamais la machine ni le
  réseau local, une redirection vers un autre site se redemande). L'app,
  elle, ne charge toujours rien du Web.
- **Source et licence** : gardées dans `image-credits.json`, dans le dossier
  de l'app, qui peut les afficher ; le panneau des droits les montre aussi.
  La licence est obligatoire pour le Web (« unknown » si elle n'est pas
  trouvée). Le cœur garde ce que l'agent déclare, il ne le vérifie pas.
- **Réécriture** : les images restent ; `keep_images` d'`app_create` en
  retire. L'ajout d'une image ne se défait pas depuis la liste des
  changements.

## Le SDK

Servi par le shell à toutes les pages (code de confiance, compilé dans
`hubio-shell`) :

```html
<link rel="stylesheet" href="hubio://sdk/hubio.css">
<script type="module" src="app.js"></script>
```

```js
import { clock, battery, network, threads, tool, call, readText,
         text, list, bind, h, tabs, toggle, search, filter,
         readable, writable, derived, get, format } from "hubio://sdk/hubio.js";
```

- **Stores**, au contrat des stores Svelte (`subscribe(fn)` rend la fonction
  de désabonnement) : `clock` (une `Date` chaque seconde, sans droit),
  `battery`, `network`, `threads`, et `tool(nom, args, { every })` pour le
  résultat JSON d'un outil. Les stores de données valent
  `{ loading, data, error }` : l'app traite le JSON comme elle veut, et
  affiche le message d'erreur (droit manquant, pas encore approuvé).
- **Appels directs** : `call(nom, args)` (une promesse du JSON de l'outil),
  `readText(chemin)`.
- **Composants sans style** : `text`, `list`, `bind`, `h` (créer un
  élément), `tabs`, `toggle`, `search`, `filter`. Ils posent le
  comportement ; l'apparence vient du thème ou du CSS de l'app.
- **Formats** : heure, date, durée relative, taille, pourcentage, état d'un
  thread, en français.
- **Thème** (`hubio.css`) : les teintes de l'accueil et des classes `h-…`
  (`h-app`, `h-card`, `h-grid`, `h-stat`, `h-list`, `h-button`, `h-badge`,
  `h-bar`…). Cette feuille charge d'abord le thème de Hubio
  (`hubio://theme/hubio.css` : police, jetons `--hb-*`, classes `hb-…`) ; ses
  variables `--h-*` en sont des alias, pour une seule source de couleurs.

La référence complète, faite pour le modèle, est dans
[`components/org.hubio.app-builder/AGENTS.md`](../components/org.hubio.app-builder/AGENTS.md).

## Les adresses d'une fenêtre d'app

| Adresse | Réponse |
|---|---|
| `hubio://app/<son id>/…` | ses propres fichiers |
| `hubio://sdk/hubio.js`, `hubio://sdk/hubio.css` | le SDK |
| `hubio://api/<outil>?params=<JSON>` | un outil de fichiers (méthode `app_tool`, voir [ecrire-une-app.md](ecrire-une-app.md)) |
| `hubio://system/status` | batterie et réseau, avec `system:status:read` accordé |
| `hubio://system/threads` | les threads, avec `task:*:read` accordé |

Tout le reste (`hubio://core/…`, `hubio://shell/…`, les fichiers d'une autre
app) répond 403. C'est le pont, pas la page, qui dit au cœur de quelle app
vient l'appel.

## Méthodes du cœur

| Méthode | Qui | Rôle |
|---|---|---|
| `list_apps` | accueil | les apps, leurs droits expliqués, accordés ou non |
| `approve_app {id}` | accueil | accorde les droits du manifeste d'une app générée (audité) |
| `revoke_app {id}` | accueil | les retire (audité) |
| `delete_app {id}` | accueil | supprime une app générée et ses droits (audité) |
| `app_session {app}` | pont d'une app | les droits accordés à l'app |
| `app_tasks {app}` | pont d'une app | les threads, si `task:*:read` est accordé |
| `app_tool {app, name, arguments}` | pont d'une app | un outil de fichiers ou d'un composant WASM, dans la limite des droits accordés et des règles de l'utilisateur (écritures auditées) |

## Essayer

```bash
cargo dev demo compositor   # ou : scripts/demo.sh compositor
```

Demande à Hubio « Crée-moi une app tableau de bord ». Avec le modèle simulé,
le créateur d'apps écrit « Mon tableau de bord » : l'heure, la batterie, le
réseau, les threads et les fichiers de `~/Downloads`. Approuve ses trois
droits depuis l'accueil, puis ouvre-la. Les apps générées restent dans
`~/.local/state/hubio-demo/apps` d'une démo à l'autre.

Pour une app qui agit, demande « Crée-moi une app carnet de docs » : le
créateur écrit « Carnet », qui demande de lister, d'écrire et de mettre à la
corbeille dans `~/Documents/Docs` (les deux derniers droits marqués
« modifie »). Une fois approuvée, elle ajoute des docs (`fs_save`) et les
met à la corbeille (`fs_trash`) ; chaque action est dans le journal d'audit.

![L'app Carnet sous Servo](img/app-carnet-servo-2026-12-10.webp)

## Limites et suite

- Pas encore de Svelte compilé : le créateur écrit du JavaScript en
  modules. Les stores du SDK suivent le contrat de Svelte, pour qu'une
  compilation Svelte (dans le cœur, ou un composant WASM) s'y branche plus
  tard.
- Une app générée agit sur des fichiers et appelle les outils des
  composants WASM. Appeler les outils d'une autre app viendra avec un droit
  dédié, quand une app pourra exposer des outils.
- Un fichier remplacé ou mis à la corbeille par une app se récupère à la
  main (version précédente gardée par `fs_save`, corbeille de Hubio), pas
  encore par un bouton « annuler » comme pour les agents.
- Les fenêtres d'app tournent sous le compte du shell (décision 15) :
  l'isolement repose sur le pont.
- Pistes : des widgets dans l'accueil (une app générée affichée dans une
  zone de l'accueil, toujours par le pont), l'historique des versions d'une
  app, et la page d'accueil elle-même composée de ces briques.
