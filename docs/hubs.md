# Les hubs

Un hub est un lieu de travail de l'utilisateur : un voyage, un projet,
un dossier administratif. C'est l'étape 1 du paradigme « contextes
d'abord » (décision 18 de [decisions.md](decisions.md)) : le cœur
(`hubiod`) connaît les hubs ; l'accueil par hubs et la page d'un hub (étape 2, ci-dessous), les
vues déclarées par les apps (étape 3), le côte à côte (étape 4) et les apps
Linux en panneau (étape 5) viennent ensuite.

Le code est dans `crates/hubio-core/src/hubs.rs` (état, méthodes,
accords) et `crates/hubio-tools/src/hub.rs` (outils des agents).

## Ce qu'un hub contient

| Quoi | Forme | Exemple |
|---|---|---|
| **Membres** | `{kind, target}` : des liens, rien n'est déplacé ni copié | `{"kind": "file", "target": "~/Documents/Lisbonne"}` |
| **Docs étiquetées** | `docs: [{path}]` : l'étiquette du hub sur des docs de `~/Documents/Docs` | `~/Documents/Docs/Lisbonne.md` |
| **Tâches et threads** | le champ `hub` de la tâche, journalisé | la tâche 12 et ses threads |
| **Accords** | `{component, capability}` : « dans ce hub » | `org.hubio.file-sorter` peut `fs:~/Documents/Lisbonne:write` |

Les sortes de membres (`kind`) :

- `file` : un fichier ou un dossier sous `~` ;
- `app` : une app (`org.hubio.docs`) ;
- `view` : une vue d'une app, `<app>#<vue>` (`org.hubio.docs#list`). Les
  apps ne déclarent pas encore leurs vues (étape 3) : le cœur vérifie
  seulement que l'app existe ;
- `agent` : un agent (`org.hubio.file-sorter`).

**Il n'y a pas de docs de hub** (décision de Maxence, 2026-12-12). Les
docs sont celles de l'app Docs (`~/Documents/Docs`) ; un hub **étiquette**
des docs (`docs` du hub, gardé par le cœur), et sa vue Docs (l'app Docs,
membre `app`) montre celles qui portent son étiquette. Un doc peut porter
plusieurs étiquettes. `add_to_hub` / `hub_add` avec `kind: "doc"` étiquette
le doc (le hub reçoit Docs s'il ne l'a pas) ; `remove_from_hub` avec
`kind: "doc"` retire l'étiquette. Un `.md` hors de `~/Documents/Docs` est
un `file`. Les anciens membres `doc` deviennent des étiquettes au
chargement (leurs blocs partent).

Un fichier ou une vue n'est que dans **un seul** hub (il faut
le retirer de l'un pour le mettre dans l'autre) ; une app ou un agent peut
être dans plusieurs. C'est un choix provisoire (`hubs::exclusive`), en
attendant que Maxence tranche l'appartenance multiple.

L'identifiant d'un hub vient de son nom (« Voyage à Lisbonne » →
`voyage-a-lisbonne`), ne change pas quand on le renomme, et n'est jamais
réutilisé après une suppression. Un hub peut être archivé : il
disparaît de la liste, n'accepte plus de nouvelle tâche, et ses accords
dorment jusqu'à ce qu'on le ressorte.

## Tâches et threads

- `create_task` accepte `hub` ;
- un thread lancé par `task_delegate` hérite du hub de la tâche qui le
  lance ; si elle n'est dans aucun hub, `task_delegate` accepte `hub` (le
  thread y est rattaché : la politique voit `hub:<id>:attach`, comme
  `hub_attach_task`) ;
- un fichier qu'un agent crée (`fs_write`) dans une tâche d'un hub est
  rangé dans ce hub (un doc de `~/Documents/Docs` reçoit son étiquette), sauf si un autre hub
  le contient déjà ; le hub ne devient non fiable que si la tâche l'était
  (`Hub::untrusted_words`, branche du labo ; avant : toujours, décision 29) ;
- `set_task_hub` met une tâche **et tous ses threads** dans un hub,
  ou les en sort ;
- supprimer un hub en sort ses tâches.

Chaque changement est un événement `hub_changed` du journal de la
tâche : le rejeu redonne le même état.

## Les accords « dans ce hub »

Une demande d'accord peut maintenant recevoir quatre réponses : `deny`,
`once`, `for_task` et **`for_hub`**. Cette dernière accorde la même
capability (et ce qu'elle couvre) au même agent pour toutes les tâches du
hub, présentes et à venir. L'utilisateur peut aussi accorder
directement (`grant_in_hub`) une capability que l'agent déclare, et
retirer un accord (`revoke_in_hub`).

Comme « pour cette tâche », un accord du hub :

- ne change que « demander » en « autorisé » : un refus du manifeste ou
  d'une règle de l'utilisateur reste un refus ;
- passe ensuite par les étiquettes (une tâche non fiable redemande) ;
- ne vaut que pour l'agent de la tâche (une tâche sans agent n'en profite
  pas) ;
- n'est gardé que par le hub : le révoquer, archiver le hub ou en
  sortir la tâche le retire à toutes ses tâches, y compris celle qui l'a
  obtenu ;
- tombe quand l'agent est modifié, mis à jour ou supprimé (un agent recréé
  sous le même nom n'hérite de rien).

`for_hub` est refusé pour un plan (il s'approuve pour la tâche) et pour
un rattachement à un hub.

## Méthodes de l'utilisateur

Toutes ouvertes à l'interface par le pont `hubio://core/` :

| Méthode | Paramètres |
|---|---|
| `list_hubs` | `archived` (facultatif) |
| `get_hub` | `id` |
| `create_hub` | `name`, `description` |
| `update_hub` | `id`, `name`, `description`, `archived`, `blocks` (facultatifs) |
| `delete_hub` | `id` |
| `add_to_hub`, `remove_from_hub` | `id`, `member: {kind, target}` |
| `preview_hub_member` | `id`, `member: {kind, target}` (fichier ou doc du hub) |
| `set_task_hub` | `task`, `hub` (absent = sortir) |
| `grant_in_hub`, `revoke_in_hub` | `id`, `component`, `capability` |
| `resolve` | `decision: "for_hub"` |

## Outils des agents et capabilities

| Outil | Capability exigée | Défaut |
|---|---|---|
| `hub_list` | `hub:*:list` | autorisé |
| `hub_get` | `hub:<id>:read` | autorisé |
| `hub_create` | `hub:new:create` | demander |
| `hub_update` (nom, description, archive, blocs) | `hub:<id>:update` | demander |
| `hub_add`, `hub_remove` | `hub:<id>:update` | demander |
| `hub_attach_task` | `hub:<id>:attach` | demander, **à chaque fois** |
| `hub_message` | `hub:<de>><vers>:message` (`@omniscient` hors des hubs) | demander (case `base.hub_messages`) |

Hubio (`org.hubio.assistant`) les déclare tous. Rattacher une tâche lui
donne les accords du hub : aucun accord « pour la tâche » ou « dans ce
hub » ne le couvre, seule une règle écrite par l'utilisateur le peut. Rien
n'est demandé pour un hub que la tâche vient de créer. Et un thread naît dans
le hub de la tâche qui le lance : `task_delegate` qui nomme ce même hub ne
demande donc rien de plus que sans le nommer (`base.delegate` décide).
Hubio ne rattache que sa propre tâche ou un thread qu'il a lancé, et jamais
une tâche ou un thread déjà dans un autre hub. Il peut archiver un
hub, pas le ressortir (cela réveillerait ses accords). Aucun outil ne
supprime un hub ni n'y donne d'accord.

Ce qu'un agent a écrit dans un hub (nom, description, membres) revient
aux agents avec l'étiquette `untrusted` : un hub ne doit pas devenir un
canal d'injection d'une tâche à l'autre. Limite connue : l'étiquette
`private` de la tâche qui écrit n'est pas encore reportée.

## L'accueil par hubs et la page d'un hub (étape 2)

Mise en page validée par Maxence le 10 décembre 2026 (maquette
`paradigmes/g2b`). L'accueil (`/`) montre **Tes hubs** sous Hubio : une
carte par hub, avec le nombre de ressources, ce qui tourne et les accords
qui attendent ; « Nouveau » en crée un. Depuis l'étape 3, les apps ne sont
plus sur l'accueil mais sur une seconde page, **Apps** (voir plus bas) ; le
basculeur reste tel quel.

La page d'un hub (`/hub?id=<id>`) :

| Zone | Rôle |
|---|---|
| Barre | Hubs › le hub (icône, nom, description), l'heure, les threads en cours du hub, les demandes d'accord |
| Onglets | **Vue d'ensemble**, puis une ressource par onglet (fichier, dossier, doc, app, vue ; les agents n'ont pas d'onglet), **Threads**, **Activité** (le journal d'audit du hub). Depuis la décision 58, ils se choisissent par le fil d'Ariane de la barre (menu du dernier segment, Ctrl 1–9), qui porte aussi « Go to or add a tab » (ajouter sans taper de chemin, Ctrl+T, ou glisser un résultat de recherche sur le hub) et « Arrange the overview » : plus de bande d'onglets sous la barre (`docs/barre.md`) |
| Vue d'ensemble | Des blocs sur tout l'écran, dans une grille (voir plus bas) |
| Accords sur place | Une demande d'accord d'une tâche du hub s'affiche **sur la ressource qu'elle touche**, en pointillés ambre : Autoriser, Dans ce hub (`for_hub`), Voir (le fil du thread), Refuser. Une pastille ambre marque l'onglet de la ressource, et un rappel « N choses attendent ton accord dans ce hub » flotte au-dessus de la barre d'intention |
| Barre d'intention | Flottante en bas : « Demande quelque chose à Hubio, dans « nom du hub »… ». Elle déplie au-dessus d'elle la **conversation avec Hubio**, la même que partout (Échap la replie) ou se garde ouverte en colonne à droite |
| Onglet d'une app | L'app s'ouvre dans la zone sous les onglets, dans le même moteur (sa propre vue, isolée) ; la barre d'intention reste visible dessous, la conversation se range à droite le temps de l'app. Le clavier suit le dernier clic : un clic dans la barre d'intention lui donne la frappe sans cacher l'app. Une app qui sait servir de vue dans un hub s'y ouvre **comme vue du hub** (étape 3) ; un onglet de doc s'ouvre dans Docs, le doc seule ; un onglet de fichier ou de dossier montre son aperçu en pleine page |

![La page d'un hub rendue par Servo : les blocs, un accord en pointillés sur le dossier Docs, le rappel et la barre d'intention](img/hub-accords-sur-place-servo-2026-12-10.webp)

La première page est maintenant composée par Hubio : [overview.md](overview.md).

### Trois couches

1. **Le cadre**, du code de confiance : la barre, les onglets, la barre
   d'intention, les accords, et le dessin de chaque sorte de bloc
   (`ui/src/routes/hub/`, `ui/src/lib/components/hub/`).
2. **La vue d'ensemble**, une donnée du hub : la liste `blocks`, rangée par
   l'utilisateur (« Ranger ») ou par un agent (`hub_update`, avec son
   accord). Absente, le cœur donne un gabarit tiré des membres (`overview`
   de `get_hub`) : un bloc par fichier ou doc (trois au plus, sinon une
   liste), les threads, ce qui est prévu, les pages du Web, puis les apps
   et les agents. Au-dessus, le nom et la description du hub (un clic les
   réécrit), « Arrange », « Add » et « Ask Hubio ».
3. **Les vues** : les apps, chacune dans sa vue isolée. Une app qui le
   déclare s'ouvre comme vue du hub, avec des droits réduits au hub
   (étape 3, plus bas).

Un bloc : `{"kind", "member"?, "size"}`.

| `kind` | Ce qu'il montre |
|---|---|
| `member` | Un membre du hub (`member` obligatoire) : le contenu d'un dossier, une app ou une vue à ouvrir (le bloc de Docs liste les docs étiquetés), ce qu'un agent fait ici ; ou un doc étiqueté (`{kind: "doc"}`), rendue comme dans Docs (Markdown, formules), qui part avec son étiquette |
| `resources` | Les fichiers du hub |
| `threads` | Les threads du hub et leur état |
| `agents` | Les agents du hub et ceux qui y travaillent |
| `apps` | Les apps et vues du hub |
| `agenda` | Ce qui est prévu dans ce hub, et une ligne pour ajouter quelque chose |
| `web` | Les pages de son onglet Web |

`size` : `small` (une case), `wide` (deux colonnes), `tall` (deux rangées),
`large` (les deux). Les blocs n'ont pas de texte libre : un agent qui les
range ne rend pas le hub non fiable. Au plus 24 blocs ; un bloc `member` doit montrer un
membre du hub, et retirer le membre retire son bloc. `update_hub` avec
`blocks: []` revient au gabarit.

`get_hub` rend aussi `overview`, la vue d'ensemble telle qu'on la voit (le
gabarit tant que personne ne l'a rangée, calculé par le cœur comme par
l'interface). Un agent qui veut montrer une chose de plus passe
`add_blocks` à `hub_update` : ses blocs s'ajoutent à la fin, rien ne part
(un bloc déjà là n'est pas doublé). `blocks` remplace toute la vue : le
résultat dit alors ce qui n'y est plus (`removed_blocks`), pour que l'agent
ne le taise pas. Vu dans la démo (14 décembre 2026) : à « je voudrais un
aperçu de mon quiz dans le hub », un modèle avait remplacé toute la vue
par le seul bloc de l'app.

### Le widget d'une app (aperçu)

Une app peut publier un **widget** (l'ancien « aperçu ») : une petite vue de
données (son dernier score, ses tâches du jour) que son bloc `member` montre
dans la vue d'ensemble, et que le Home peut montrer aussi. Carte simple ou
arbre de briques : tout est dans [widgets.md](widgets.md). Elle le déclare
dans son manifeste :

```toml
[widget]               # ancien nom : [preview]
label = "Last score"   # ce que montre le widget, 60 caractères au plus
```

Avec `resources = true` (et une table `[hub]`), la carte liste aussi les
ressources du hub que l'app ouvre, lues par le cœur (donc à jour même app
fermée), chacune s'ouvrant dans l'app. C'est l'aperçu de Docs (les docs
du hub) : plus aucun bloc d'app n'est dessiné à part.

L'app donne sa carte par le SDK, quand elle change et à son lancement :
`widget.set({title, value, caption, items: [{label, value}], progress})`
ou `widget.set({view: …})` pour des briques (outil `widget_set` ;
`widget_clear` l'efface ; les noms `preview_*` restent acceptés). La carte
est une donnée, jamais du code : le cadre la dessine (`Widget.svelte`).
Dans un hub, un bloc `small` ou `tall` montre la vue S, `wide` la vue M,
`large` la vue L. Pas de droit à approuver : l'app
n'écrit que sa carte, montrée seulement à l'utilisateur. Le cœur la garde
dans `<state>/app-previews.json` et la joint à `get_hub` pour l'interface
(`previews`, par app membre) ; un agent ne la reçoit jamais (elle vient de
l'app), il sait seulement si l'app a un aperçu. Code : `app_preview.rs`.

Le créateur d'apps donne un aperçu à toute app qui a quelque chose à
montrer d'un coup d'œil, de lui-même, et le dit à l'utilisateur (demande
de Maxence du 14 décembre 2026). Il ajoute un aperçu à une app générée (champ `preview` de
`app_create`, une réécriture sans ce champ garde l'aperçu). Dans le résultat
de `hub_update`, `app_blocks` dit pour chaque bloc d'app s'il montre un
aperçu, s'il attend que l'app le donne, ou si l'app n'en a pas (le bloc
n'est alors qu'un bouton pour l'ouvrir, et Hubio ne doit pas parler
d'aperçu).

### L'aperçu des fichiers et docs

`preview_hub_member {id, member}` (méthode de l'utilisateur) rend, pour un
fichier ou un doc **membre du hub**, le début du texte (4 Ko, rien pour un
fichier binaire ou spécial), ou les 30 entrées les plus récentes d'un
dossier (fichiers cachés exclus, 2 000 entrées parcourues au plus). La
lecture passe par la racine des données (`cap-std`) : un lien symbolique ne
sort pas de `~`. Pas d'aperçu d'un chemin caché (`~/.ssh/…`), même rangé
dans le hub.

### Un seul Hubio, une conversation par hub

Décision de Maxence du 14 décembre 2026 (décision 47, qui remplace celle du
11 décembre où un hub n'avait pas sa conversation) : Hubio reste un seul
agent, avec les mêmes outils et la même mémoire partout, mais sa
conversation est **rangée par hub**. Une demande faite depuis un hub est une
tâche de Hubio qui porte ce hub (`create_task` avec `hub`) : elle ne
rappelle que les échanges de ce hub, et les threads qu'elle lance en
héritent. Hors de tout hub, c'est la conversation de **Hubio Omniscient**.
Chaque conversation a son « /clear » (`clear_conversation {hub?}`), qui
n'arrête que les demandes en cours de cette conversation ; la marque est
gardée par hub dans `hubs.json` (`cleared`, clé vide pour Hubio
Omniscient). Un ancien fichier, d'avant la décision 47, où un « /clear »
valait pour tout, donne sa marque à chaque conversation à la lecture.

`hubio-agent-run` demande au cœur l'historique (`hub_history {task}`,
méthode d'agent) et le rappelle à Hubio dans ses consignes : les six
derniers échanges de la conversation de la demande (même hub, ou hors de
tout hub) (la demande et le résumé rendu à la fin de la tâche, mis sur une
ligne, coupés à 600 caractères et présentés comme des données citées), et
le hub d'où vient la demande en cours s'il y en a un. C'est le cœur qui décide de ce qui est rendu :

- la réponse d'une tâche non fiable, ou dont l'utilisateur a levé
  l'étiquette « non fiable », n'est pas rendue (seulement la demande) : la
  conversation ne doit pas devenir un canal d'injection ;
- les étiquettes des réponses rendues passent à la tâche qui les reçoit
  (événement `labels_added`, journalisé) : une réponse privée garde la
  tâche sur la machine.

Seul un agent qui converse (un orchestrateur) reçoit ce rappel, et
seulement pour une demande de l'utilisateur, pas pour un thread.

### Les messages entre hubs

Décision 66 (`crates/hubio-core/src/hub_messages.rs`). Depuis sa
conversation dans un hub, Hubio peut s'écrire dans un autre : demander ce
qu'il y sait, ou y faire faire quelque chose avec le contenu et les accords
de ce hub-là.

1. **L'accord.** La carte montre le message exact et le hub visé : « Send
   once », « Always from Maths to Lisbon trip », « Don't send ». Le cœur
   calcule lui-même la capability, d'après la conversation de la tâche. Un
   « Always » est une exception de Settings › Safety, pour cette paire et ce
   sens. Une carte posée par une étiquette n'offre pas « Always ». Une tâche
   non fiable suit la case `untrusted.destructive`.
2. **L'envoi.** Le message devient une demande à Hubio dans l'autre
   conversation (`Task.message`), avec les étiquettes de la tâche qui l'a
   écrit. Le modèle et l'interface disent qu'il vient de Hubio, pas de
   l'utilisateur. Ce qu'il y fait passe par les accords habituels.
3. **La réponse.** Quand cette demande, ses threads et leurs réveils sont
   finis, le cœur garde la réponse (événement `message_answered`) et réveille
   Hubio dans la première conversation, avec les étiquettes de ce dont elle
   vient. Si l'utilisateur arrête la demande, rien ne revient ; si elle
   échoue, ou si un thread y reste en pause, Hubio le dit ; la réponse d'un
   travail repris arrive ensuite. Une étiquette levée par l'utilisateur ne
   l'était que pour la tâche : ce qui en sort la reprend.

Un agent connecté peut écrire de la même façon, si l'utilisateur lui ouvre
« Threads » ([connected-agents.md](connected-agents.md)) : Hubio lui répond dans
le hub, et l'agent vient chercher la réponse avec `wait`.

Garde-fous : un seul message par hub et par réponse ; un travail né d'un
message n'en envoie pas ; la réponse compte comme un réveil, dont la chaîne
est bornée ; pas d'envoi vers un hub archivé, ni depuis un plan. Effacer la
conversation d'origine fait que la réponse n'y revient pas.

À l'écran : « Sent to Lisbon trip » sous la réponse qui a écrit, puis
« 2 messages with Lisbon trip » au-dessus de celle qui rapporte ; un clic
déplie les deux messages et mène à l'autre conversation, où la demande porte
« From Hubio in Maths ».

## Les apps et les hubs (étape 3)

Modèle retenu avec Maxence le 10 décembre 2026 : **l'unité reste l'app**.

- Toute app s'ouvre **seule**, en plein écran, avec sa portée normale
  (Docs seule = toutes les docs de `~/Documents/Docs`). Jeux, streaming,
  apps Linux invitées n'ont rien à déclarer.
- **Certaines** apps déclarent en plus, dans leur manifeste, qu'elles savent
  servir de **vue dans un hub** : la table `[hub]`, avec les types de
  ressources qu'elles y ouvrent.

```toml
[hub]
opens = ["doc"]   # doc, file
```

- Deux formats seulement : l'**aperçu** (la carte de la vue d'ensemble,
  facultatif, table `[preview]`, voir « Aperçu d'une app » : sans aperçu
  fourni par l'app, le cadre dessine la carte par défaut) et la **vue ouverte**, une seule
  page responsive qui s'adapte à la moitié ou au plein écran.

### Une app ouverte dans un hub

L'accueil ouvre l'app avec `hubio://shell/launch?id=<app>&hub=<hub>`
(et `&open=<chemin>` pour une ressource seule). Le shell crée une **vue à
part** (la même app seule et dans un hub, ou sur deux docs, fait deux
vues) et lui donne un pont qui porte le hub : c'est le pont, pas la page,
qui le dit au cœur (`app_tool` avec `hub`). La page le lit dans son adresse
(`?hub=…&open=…`) pour l'affichage seulement.

Le cœur réduit alors les droits de l'app aux ressources du hub :

- chaque capability exigée par l'appel doit être couverte **à la fois** par
  le manifeste de l'app **et** par un membre du hub d'un type que l'app
  ouvre (un dossier couvre ce qu'il contient) ; pas d'outil d'un composant
  WASM dans un hub ;
- seule exception, `fs_write` (qui crée un fichier neuf et n'écrase jamais)
  peut écrire hors du hub, dans les droits déclarés de l'app : le fichier
  est alors **rangé dans le hub**, sauf si un autre hub le contient déjà
  (au nom de l'app, qui agit pour
  l'utilisateur : le hub ne devient pas « écrit par un agent ») ;
- un membre mis à la corbeille (`fs_trash`) sort du hub ; un membre ne se
  déplace pas (`fs_move`) depuis une vue de hub ;
- un doc ne couvre qu'elle-même ; un dossier (`file`) couvre ce qu'il
  contient ;
- un refus dû au hub, ou à une règle de l'utilisateur, est audité au nom de
  l'app, avec le hub ;
- `open` ne sert qu'à l'affichage : une vue « doc seule » a les droits de
  l'app sur tout le hub.

Hors d'un hub aussi, un doc mise à la corbeille par une app sort des hubs
où elle était rangée.

`hubio://system/hub` donne à l'app le nom du hub et ses seules ressources
d'un type qu'elle ouvre (`app_hub`) ; rien pour une app ouverte seule.
Les docs étiquetés y paraissent comme ressources `doc`.
`hubio://system/hubs` (`app_hubs`) donne, à une app ouverte seule, les hubs
qui rangent des ressources qu'elle ouvre et peut lire, avec ces ressources.
`hubio://system/untag?path=` (`app_untag_note`) retire, depuis la vue d'un
hub, l'étiquette du hub d'un doc (rien n'est effacé).

Docs est la première : dans un hub, sa liste montre les docs qui portent
l'étiquette du hub, un doc créé y reçoit l'étiquette, et « Remove from
hub » la retire. Ouverte seule, Docs montre toutes les docs du dossier,
rangées par hub (une section par étiquette, puis « Not in a hub ») ; une
doc dit ses hubs sous son titre. La vue d'un hub n'est donc qu'un filtre
de Docs.

### La page Apps et l'app seule

L'accueil par défaut reste les hubs et le champ d'intention, sans grille
d'apps. La barre système porte deux pages d'entrée, **Hubs** et **Apps**.
`/apps` présente les apps en galerie, comme l'écran d'apps d'un téléphone
(une grille d'icônes, une recherche), pas comme un bureau : ni fenêtres, ni
fichiers posés, ni barre des tâches. Une pastille marque les apps qui savent
servir de vue dans un hub ; les pages du système (Agents, Composants,
Réglages, Activité) ont la marque de Hubio ; « Créer une app » prépare la
demande à Hubio. Toucher une app ouvre `/app?id=<app>` : une barre fine
« Apps › Docs », puis l'app seule dans tout le reste de l'écran.

![La galerie des apps rendue par Servo](img/apps-galerie-servo-2026-12-10.webp)

### La barre d'intention se centre sur le contenu

Règle de Maxence : la barre flottante se centre dans **la boîte du
contenu** (la colonne où l'on lit ou écrit), pas sur toute la largeur de
l'écran. Une page du cadre marque cette boîte (`data-box` : la grille des
blocs, la colonne de lecture) ; une app la déclare
(`hubio://system/content-box?x=&width=`, en pixels de sa vue), et le shell
la rend à l'accueil dans `hubio://shell/windows` (`content`). Dans Docs, la
barre se centre sous l'éditeur, pas sous la liste et l'éditeur.

![Docs dans un hub : le doc seule, la barre centrée sous la colonne de lecture](img/hub-doc-dans-docs-servo-2026-12-10.webp)

## Choix provisoires (points encore ouverts)

- Appartenance multiple : non pour les fichiers et vues ; oui pour les
  apps, les agents et les étiquettes de docs.
- Pas de hub « Système » ni de hub par défaut : une tâche sans
  hub reste possible, et les pages Agents, Composants et Réglages ne
  changent pas.
- Un agent n'a pas besoin d'être membre d'un hub pour y travailler.
- Le lanceur (la grille d'apps de l'accueil) est devenu la page **Apps** ;
  le basculeur reste (sa suppression reste à trancher).
- Aperçu fourni par l'app (carte déclarative ou sur mesure) : pas encore ;
  le cadre dessine la carte par défaut.
- Une app générée ne déclare pas encore de table `[hub]`.
- Le mot : **Hub** à l'écran (« ton hub Lisbonne »), `hub` dans le code,
  choisi par Maxence le 10 décembre 2026 (provisoirement `context` dans la
  PR 59).
