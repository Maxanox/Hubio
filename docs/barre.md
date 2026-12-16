# La barre du haut, le fil d'Ariane et « Go anywhere »

Décision 58. Conception validée par Maxence le 16 décembre 2026 (étude
« The trail and Pulse », section « La barre partout » du doc de la navigation
Web façon Dia).

## Une barre, partout

La barre système (40 px, `ui/src/lib/components/home/TopBar.svelte`) est
posée par le layout sur **toutes** les pages : les lieux (Home, Hubs, Apps,
Games, Store), une app ouverte seule, la page d'un hub, Components, Agents.
Les pages qui ne sont ni un lieu ni une app seule s'ouvrent dessous
(`.sous-barre` dans `+layout.svelte`). La page d'un hub n'a plus sa propre
barre ni sa bande d'onglets.

De gauche à droite : le logo de Hubio, le fil d'Ariane ; Pulse au centre ;
les icônes de l'état et l'heure à droite. Pulse garde sa place et sa largeur
quand on navigue (règle 13 du mouvement).

## Le fil d'Ariane

`components/bar/Trail.svelte`. Il dit où l'on est : `Home`,
`Apps › Notes`, `Hubs › Lisbon trip › Overview`, `Components`. Chaque segment
sert à changer de voisin :

- **clic** : le menu de ses voisins grandit depuis le segment (lieux, hubs,
  onglets du hub, apps) ; au-delà de 4, un champ « Find… » filtre, et ne prend
  le clavier qu'une fois le menu ouvert (360 ms) ;
- **molette** sur un segment : le voisin suivant ou précédent (un pas par
  250 ms au plus, comme Dia entre ses Spaces) ;
- **Ctrl 1–9** : les onglets du hub (la place de la touche : AZERTY compris) ;
- **Alt ↑** : un niveau plus haut (onglet → Overview → Hubs ; app → Apps).

Le menu des onglets d'un hub porte aussi ce que faisait la bande d'onglets :
« Put something here » (le formulaire `hub/HubAdd.svelte` en haut de la page)
et « Arrange the overview ».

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
(ce que le cœur garde de ce qu'on ouvre, `recent_uses`), puis Settings et
Calm. Taper filtre lieux, hubs, onglets du hub, apps et outils ; Tab (ou la
dernière ligne) passe ce qu'on a tapé à la recherche de Hubio.

Raccourci : action `anywhere` de Settings › Shortcuts (`Ctrl+Shift+Space`,
`Super+G`, `Ctrl+Alt+G`), et **Super seul** (appuyé puis relâché sans autre
touche ni clic, vu par le shell). Le shell appelle `window.__hubioAnywhere`.
Un point vert sur le logo dit que quelque chose tourne (app ouverte, thread
au travail).

Pas encore : Lock et Power (le système n'en a pas encore les moyens) ;
« Super seul » sous le compositeur, qui garde Super pour lui.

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
(`fil.ouvrir` / `fil.fermer`). La page du hub ne croit pas pour autant qu'on a
quitté son app (`session.modalRecent` tient compte des menus).

## Suite

L'onglet Web, sa barre latérale, le site dans Pulse et le mode focus
(Ctrl+S) sont faits (lot W1, `docs/web.md`) ; suite : lots W4 à W6 (W2 pages gardées, W3 noms et groupes par Hubio).
