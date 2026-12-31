# La barre du haut, le fil d'Ariane et « Go anywhere »

Décision 58. Conception validée par Maxence le 16 décembre 2026 (étude
« The trail and Pulse », section « La barre partout » du doc de la navigation
Web façon Dia).

## Une barre, partout

La barre système (40 px, `ui/src/lib/components/home/TopBar.svelte`) est
posée par le layout sur **toutes** les pages : les lieux (Home, Hubs, Apps,
Games, Store), une app ouverte seule, la page d'un hub, Components, Agents.
Les pages qui ne sont ni un lieu ni une app seule s'ouvrent dessous
(`.under-bar` dans `+layout.svelte`). La page d'un hub n'a plus sa propre
barre ni sa bande d'onglets.

De gauche à droite : le logo de Hubio, le fil d'Ariane ; Pulse au centre ;
l'heure et l'état de la machine à droite. Pulse garde sa place et sa largeur
quand on navigue (règle 13 du mouvement).

## Le fil d'Ariane

`components/bar/Trail.svelte`. Il dit où l'on est : `Home › Today`,
`Home › Web`,
`Apps › Docs`, `Hubs › Lisbon trip › Overview`, `Components`. Chaque segment
sert à changer de voisin :

- **clic** : le menu de ses voisins grandit depuis le segment (lieux, hubs,
  onglets du hub, apps) ; au-delà de 4, un champ « Find… » filtre, et ne prend
  le clavier qu'une fois le menu ouvert (360 ms) ;
- **molette** sur un segment : le voisin suivant ou précédent (un pas par
  250 ms au plus, comme Dia entre ses Spaces) ;
- **Ctrl 1–9** : les onglets du hub (la place de la touche : AZERTY compris) ;
- **Alt ↑** : un niveau plus haut (onglet → Overview → Hubs ; app → Apps).

### Le menu des onglets : « Go to or add a tab »

Le segment de l'onglet ouvre `components/bar/TabMenu.svelte` (décision 61,
choisie par Maxence le 16 décembre 2026 sur maquettes,
`/mnt/project-files/hubs/add-tabs/`). Il remplace le formulaire « Put
something here » où l'on tapait un chemin : **on ne tape plus jamais de
chemin**. Un champ en haut, une seule liste :

- rien de tapé : les onglets du hub (Ctrl 1–9), puis **Add a tab** : « New
  Web page » (l'onglet Web, son champ New tab ouvert) et deux choses qui
  pourraient aller ici (**Might belong here** : des notes ou fichiers qui
  citent le nom du hub, `os_search`), puis « Arrange the overview » ;
- en tapant : les onglets du hub qui correspondent (**Go**), puis ce que le
  catalogue trouve dans tout l'OS et que le hub n'a pas (**Add to …** :
  docs, fichiers et dossiers, classeurs, apps, agents), puis le Web : une
  adresse s'ouvre dans l'onglet Web du hub, le reste y est cherché avec le
  moteur de Settings.

Entrée va à l'onglet, ou ajoute et ouvre l'onglet ajouté ; **Alt+Entrée**
ajoute sans quitter le menu (la ligne dit « Added » sur place). Un agent n'a
pas d'onglet : il est ajouté, le menu reste. Un refus du cœur (un fichier est
déjà dans un autre hub) s'écrit sous la liste.

**Ctrl+Shift+A** (action `add_tab` de Settings › Shortcuts, aussi Super+A et
Ctrl+Alt+A) ouvre ce menu, champ prêt, dans un hub ; hors d'un hub, la touche
ne fait rien. Ctrl+T reste la recherche Web partout (Maxence, 16 décembre
2026).

Chaque ajout se dit dans Pulse (« Added Tram notes to Lisbon trip ») avec
**Undo**, qui le retire (action locale `do: "local"` de Pulse, gardée
10 minutes par `pulse.local`).

### Glisser dans un hub

Un résultat de la recherche de Hubio (Ctrl+Space : doc, fichier, app,
agent) se glisse sur le **nom du hub** dans le fil d'Ariane, ou sur la **vue
d'ensemble** du hub (une place en pointillé s'ouvre au bout de la grille) :
il y est ajouté, Pulse le dit avec Undo, ou dit le refus. Le modal de Hubio
s'efface pendant le geste pour qu'on voie le hub. `#lib/drag.svelte.ts` :
des événements de souris, pas le glisser-déposer HTML (Servo ne le donne
pas) ; le geste part après 6 px, la cible se trouve par son rectangle (même
sous le modal), Échap l'annule. `components/DragGhost.svelte` suit le
pointeur.

Changer de hub garde l'onglet si l'autre hub en a un pareil : les onglets
fixes (Overview, Threads, Activity, Web) par leur sorte, une ressource par son
nom (`#/hub?id=…&tab=name&name=…`), sinon Overview.

La page du hub donne au fil son nom, ses onglets et celui qu'elle montre
(`breadcrumb.hub`, `#lib/breadcrumb.svelte.ts`) et reçoit le choix fait dans le menu. Le
temps que la page du hub suivant le pose, le fil garde le nom lu dans la liste
des hubs et l'onglet demandé : seul ce qui change vraiment roule.

## « Go anywhere », le menu du logo

`components/bar/GoAnywhere.svelte`. Le logo de Hubio ouvre, en grandissant
depuis lui : les lieux en tuiles, **Running** (apps ouvertes, avec ce que
Pulse en dit : « 18:42 left », « playing » ; threads au travail), **Recent**
(ce que le cœur garde de ce qu'on ouvre, `recent_uses`), puis Map, Settings et
Calm, avec Components (qui n'a plus d'icône dans la barre). Taper filtre lieux, hubs, onglets du hub, apps et outils ; Tab (ou la
dernière ligne) passe ce qu'on a tapé à la recherche de Hubio.

Raccourci : action `anywhere` de Settings › Shortcuts (`Ctrl+Shift+Space`,
`Super+G`, `Ctrl+Alt+G`), et **Super seul** (appuyé puis relâché sans autre
touche ni clic, vu par le shell). Le shell appelle `window.__hubioAnywhere`.
Un point vert sur le logo dit que quelque chose tourne (app ouverte, thread
au travail).

Pas encore : Lock et Power (le système n'en a pas encore les moyens) ;
« Super seul » sous le compositeur, qui garde Super pour lui.

## À droite : l'heure, et rien d'inutile

Décision 84. Au repos, un seul bouton (`components/bar/StatusMenu.svelte`) :
la batterie, la date, l'heure. Ce qui va bien ne s'affiche pas :

- le réseau n'apparaît que s'il manque ; le pourcentage de la batterie,
  seulement à 20 % ou moins, débranchée ;
- **clic** : un menu grandit depuis l'heure, calé à droite : la date en
  chiffres (31/12/2026), la semaine avec le jour marqué (un clic dessus ouvre
  le mois, avec des flèches ; un autre revient à la semaine), le réseau, la batterie, **Calm** et **Settings**.

Deux pastilles viennent devant, seulement quand elles ont quelque chose à
dire : le nombre de threads au travail (ouvre les threads) et, en ambre, les
accords qui attendent.

Une icône de plus à droite doit répondre à « faut-il le voir en permanence ? ».
Sinon, sa place est dans ce menu, dans « Go anywhere » ou dans Pulse.

## Mouvement

Règles « OS vivant » (`docs/mouvement.md`) :

- un menu grandit depuis ce qu'on a cliqué (360 ms, léger dépassement) et se
  referme en 160 ms sans dépassement ; ses lignes entrent tard et échelonnées
  (110 ms puis 28 ms chacune) ; la page s'assombrit dessous ;
- un libellé qui change roule : l'ancien sort vers le haut en 160 ms, le
  nouveau monte ; la largeur du segment suit ;
- un segment qui apparaît glisse en place ; rien ne s'ouvre au survol.

Un menu est dessiné par l'accueil : une app ouverte dans la zone du hub est
cachée le temps du menu, et revient s'il se ferme sans qu'on parte ailleurs
(`breadcrumb.open` / `breadcrumb.close`). La page du hub ne croit pas pour autant qu'on a
quitté son app (`session.modalRecent` tient compte des menus).

## Suite

L'onglet Web, sa barre latérale, le site dans Pulse et le mode focus
(Ctrl+S) sont faits (lot W1, `docs/web.md`) ; suite : lots W4 à W6 (W2 pages gardées, W3 noms et groupes par Hubio).
