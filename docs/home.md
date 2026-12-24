# La page Home

Home est la page d'ouverture de Hubio (`hubio://ui/#/`), le premier onglet de
la barre système (Home | Hubs | Apps | Games | Store). C'est la vue
d'ensemble de tout l'OS, vivante : ce qui t'attend, ce qui avance, et de quoi
reprendre en un clic. On n'y parle pas à Hubio : la conversation est dans son
panneau flottant.

## Ce qu'elle contient (premier lot)

Une mosaïque de blocs alignés sur une grille de 12 colonnes. Les blocs
occupent les 9 premières, la carte des threads les 3 dernières, du haut en bas.
Un bloc que rien ne suit sur son rang prend la place restante
(`ui/src/lib/home-fit.ts`), sauf quand tu ranges les blocs toi-même : là, ils
gardent la taille choisie. Sous 1000 px de large, les blocs passent sur deux colonnes, les threads dessous.

| Bloc | Rôle |
|---|---|
| Today | Ce qui t'attend (en ambre) et les threads qui avancent, chacun avec son avancement en clair : `3/5 steps`, tiré de la liste de tâches que l'agent publie (`todo_write`). « Review » ouvre le premier thread qui attend |
| Pick up | Les derniers hubs et apps ouverts, avec « open » si l'app est ouverte |
| Recent apps and tools | Icônes des apps, apps Linux et outils du système (Settings, Agents, Components) ouverts dernièrement |
| Games | Le jeu lancé en dernier dans Steam, avec **Play** (absent sans Steam) |
| Hubs | Les hubs, du dernier ouvert au plus ancien, avec leurs threads faits sur le total |
| Day | Le jour, en grand (carte `cream`, à ajouter dans Edit Home) |
| Continue | La dernière app ouverte, en grand (à ajouter dans Edit Home) |
| Threads | Carte fixe : **Waiting for you** (l'accord se donne sur place), **Working** (étape en cours, `n/N`, jauge en segments), **Queued**, **Done** |

## La journée dessinée

En grand (taille L), Today montre la journée de gauche à droite
(`DayStrip.svelte`, calcul dans `ui/src/lib/day-strip.ts`) : trois choses au
plus l'une sur l'autre, l'heure qu'il est, et une heure de ce qui est passé. La
place gagnée va à ce qui vient. Sans rien à venir aujourd'hui, elle disparaît.
Chaque bloc a sa couleur, prise dans les thèmes des widgets
([widgets.md](widgets.md)) : Today suit le ciel (matin, journée, soir,
nuit), Games est `plum`, un hub garde la sienne, une app celle de son icône.

## Ce qu'on a ouvert dernièrement

Le layout doc chaque ouverture : une app (`/app?id=`), un hub (`/hub?id=`),
un outil (Settings, Agents, Components) ; `shell.launchNative` doc une app
Linux. Le cœur garde la liste dans `<state>/recent.json` (48 entrées, la plus
récente d'abord, sans doublon) :

- `note_use {kind: "app" | "native" | "hub" | "tool", id}` ;
- `recent_uses {limit?}` → `[{kind, id, at_ms, count}]`, sans les hubs
  supprimés ou archivés.

Les deux méthodes sont réservées à l'utilisateur : un agent ne voit pas ce
que l'on ouvre.

## Modifier le Home (deuxième lot)

« Edit Home », en haut à droite : chaque bloc montre ses outils (flèches pour
le déplacer, taille S/M/L permise pour son genre, épingle, masquer), et la
colonne des threads laisse place au catalogue « Add a block » (les blocs
masqués ; la carte des threads y est marquée « Always on Home »). « Reset to
default » revient à l'arrangement livré, « Done » sort du mode.

Tailles sur les 9 colonnes de gauche : **S** = 3 colonnes sur un rang,
**M** = 6 sur un rang, **L** = 6 sur deux rangs ; la grille se remplit sans
trou (`grid-auto-flow: dense`).

Le cœur garde l'arrangement dans `<state>/home.json` :

- `get_home_layout` → `{blocks?, arranged_by: "default" | "user" | "hubio" | "agent", updated_ms}` ;
- `set_home_layout {blocks?}` : chaque bloc `{kind, size: "S"|"M"|"L", pinned?}`
  (24 au plus, un genre une fois) ; sans `blocks`, retour au défaut.

Une épingle dit à Hubio de ne jamais toucher à ce bloc : même place, même
taille, toujours affiché (vérifié par le cœur).

## Hubio arrange le Home et écrit le brief (troisième lot)

Par défaut, Hubio tient le Home à jour (maquettes `home/v6/`, validées le
2026-12-11) :

- **le brief** : le bloc Today devient « Evening brief · Written by Hubio » :
  une phrase (ce qu'il faut savoir maintenant), une seconde plus discrète, et
  jusqu'à six points. Un point qui parle d'un thread montre son avancement en
  direct (`3/5 steps`, `waiting for you`, `done`) et l'ouvre d'un clic.
  « Undo » remet le brief d'avant. Sans brief (réglage coupé, jamais écrit),
  Today montre ce que l'interface calcule elle-même, comme avant ;
- **l'arrangement** : Hubio déplace, redimensionne, ajoute ou masque des
  blocs selon le moment (le soir et le week-end, le jeu en cours plus haut ;
  aux heures de travail, Pick up et Hubs). Rien ne
  l'annonce, ni sur le Home ni dans Pulse : un Home vivant est le principe
  (Maxence, 2026-12-24). Le menu « Arranged by Hubio » garde le dernier
  changement, avec **Undo** et **Undo and don't do this again** (défait, et
  Hubio ne touche plus de lui-même à ces blocs ; « Give back » les lui rend) ;
- **la ligne sous « Good evening, Maxence »** (`greeting` du brief) : un mot
  personnel sur ce moment précis, tiré de la date et des faits, dans la langue
  du profil. Elle disparaît quand la partie de la journée change, quand
  quelque chose attend depuis, ou avec le réglage « Write the brief ». Sans
  elle, l'accueil reste seul.

### Quand

- **quand la journée change** : matin (5 h), après-midi (12 h), soir
  (18 h), nuit (23 h), à l'heure locale de la machine ;
- **quand un thread attend l'utilisateur** (un accord) **ou finit**, au plus
  une fois toutes les 20 minutes ;
- **à la demande** : « Arrange now » dans le menu « Arranged by Hubio », ou
  en le demandant à Hubio dans sa conversation (« update the brief », « put
  the game higher »).

Au plus 12 passages par jour (hors demandes et changements de moment), jamais deux en même temps,
au moins 5 minutes entre deux. Le cœur vérifie toutes les 5 secondes s'il est
temps (`home_tick`, fil de `serve_listener`).

### Qui

Un passage est une tâche de l'agent `org.hubio.home` (« Hubio (Home) »), que
le cœur crée lui-même, marquée `purpose: "home"` : l'interface ne la montre
ni comme un thread ni dans la conversation. C'est Hubio pour l'utilisateur ;
dessous, un agent réduit au Home (`home:*` et le modèle, rien d'autre), pour
qu'un travail lancé sans demande ne puisse rien faire d'autre. Hubio ne peut
pas lui confier de thread. À la demande, c'est Hubio lui-même
(`org.hubio.assistant`) qui appelle les mêmes outils.

### Outils et droits

| Outil | Droit | Rôle |
|---|---|---|
| `home_get` | `home:main:read` | Le moment, les blocs (épinglés ou non), ceux qu'on peut ajouter, ce que Hubio peut faire, le brief, et les faits du brief : threads (sujet, état, `n/N`), accords attendus, hubs |
| `home_arrange` | `home:layout:update` | Tous les blocs dans leur nouvel ordre, un `summary` et une `reason` |
| `home_brief` | `home:brief:write` | `headline`, `subline`, `greeting`, `points` (`text`, `thread?`, `waiting?`) |

La politique autorise `home:…` par défaut : le réglage est l'accord. Une
tâche qui a lu du contenu non fiable demande (étiquettes, règle 2).
`home_get` ne donne pas ce que l'utilisateur a ouvert (`recent_uses` reste
réservé à l'utilisateur) : les habitudes viendront avec la mémoire.

Un agent connecté (Settings › Connected agents) reçoit ces outils si
l'utilisateur lui a ouvert le Home : il agit comme sur demande, sort marqué
« By <nom> », et les agents de Hubio ne lisent pas le brief qu'il écrit.

Le cœur refuse :

- de bouger, redimensionner ou masquer un bloc épinglé (toujours, même à la
  demande) ;
- pour un passage de lui-même : ce que les réglages ne permettent pas, et
  les blocs mis hors de portée par « Don't do this again » ;
- un arrangement qui ne change rien, un genre ou une taille inconnus.

### Réglages

« Arranged by Hubio » (en haut à droite) ouvre : **Let Hubio arrange my
Home** (sans lui, aucun passage), puis **Move and resize blocks**, **Add and
hide blocks**, **Write the brief**, les blocs laissés tranquilles (« Give
back »), « Arrange now » et « Edit Home ». « Use my habits » attend la
mémoire.

### Annuler

Chaque arrangement et chaque brief se défont : sur le Home (Undo, dans le menu pour l'arrangement), ou par
Hubio (`changes_list`, `changes_undo` : entrées `home_layout_restore` et
`home_brief_restore`). Rien n'est rendu si le Home a été arrangé depuis
(ou un brief plus récent écrit).

### Méthodes du cœur (utilisateur)

- `get_home_layout` → en plus : `settings {arrange, move, add_hide, brief}`,
  `brief?`, `change?` (le dernier arrangement), `hands_off`, `schedule`,
  `last_run {task, state}` ;
- `set_home_settings {arrange?, move?, add_hide?, brief?, clear_hands_off?}` ;
- `home_respond {action: "undo" | "stop" | "undo_brief" | "refresh"}`.

`<state>/home.json` garde le tout.

## Les widgets des apps (décision 54)

Une app qui publie un widget (table `[widget]`, voir
[widgets.md](widgets.md)) peut être posée sur le Home : son bloc a le genre
`widget:<id de l'app>` et prend les tailles S, M et L. Edit Home la propose
dans « Add a block » ; `home_get` la liste dans `available` (nom de l'app et
ce que montre le widget, jamais son contenu) et Hubio peut la poser avec
`home_arrange`, comme les autres blocs. `get_home_layout` rend les widgets
avec leur vue (`widgets`), pour l'interface seulement. Un clic ouvre l'app.

## La suite

- **Vues Home des apps transversales** (Spotify, YouTube en pause, agenda,
  météo…), déclarées dans le manifeste comme les vues de hub.
- **Habitudes** : avec la mémoire, Hubio arrangera selon ce que
  l'utilisateur fait d'habitude (« games on Friday evening »).

Maquettes : `home/v5/` et `home/v6/` dans les fichiers du projet.
