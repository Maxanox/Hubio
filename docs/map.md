# La carte (Map)

Tout ce que Hubio connaît de l'ordinateur, à voir d'un coup d'œil
(décision 70). La page montre le catalogue ([catalogue.md](catalogue.md)),
la même carte que Hubio interroge avec `os_search`.

On y va par le menu du logo (« Map »), la page Hubs, ou Hubio (Ctrl+Espace,
« map »).

![La carte](img/readme/screens/map.webp)

## Ce qu'on voit

- **Une île par lieu** : les hubs au milieu, à leur couleur ; autour, en
  gris, ce qui n'est dans aucun hub, par genre (Docs, Threads, Apps, Agents)
  ou par dossier (Pictures, Downloads).
- **Un point par chose**, d'autant plus clair qu'elle a bougé récemment. Un
  thread au travail a un anneau qui respire.
- **En s'approchant** (molette, `+`, clic sur le nom d'une île), les points
  deviennent des icônes, puis prennent leur nom.
- **Un clic sur une chose** ouvre sa fiche : où elle est, ce à quoi elle est
  liée, si elle est privée ou venue d'ailleurs. Ses liens se dessinent. De
  là : « Open », ou « Ask Hubio », qui la nomme dans le champ.
- **La recherche** est `os_search`, texte des docs et des fichiers compris :
  ce qui est trouvé s'allume, le reste s'efface.
- Les pastilles (Docs, Files, Threads…) comptent chaque genre et n'allument
  que lui.

Clavier : `/` cherche, `+` `-` `0` zoome et recadre, Échap referme. Les îles
et les fiches sont de vrais boutons ; seuls les points sont dans un canvas.

## Pourquoi des îles

Trois formes ont été comparées sur les mêmes données :

- **un graphe de liens** (façon Obsidian) : vivant, mais la place d'un point
  ne veut rien dire, elle change à chaque ouverture, et ce qui n'est pas lié
  flotte au hasard ;
- **un radar du temps** (Hubio au centre, le récent près de lui) : joli, mais
  on n'y retrouve pas une chose ;
- **des îles** : la place dit où la chose est rangée. Les liens n'apparaissent
  que pour ce qu'on regarde. Retenu ; la clarté des points garde l'idée du
  radar.

## Comment ça marche

`os_map` (`crates/hubio-core/src/map.rs`), méthode de l'utilisateur
seulement, comme `os_search` :

- `groups` : les îles, avec leur vrai compte ; les plus petits dossiers
  au-delà de huit sont réunis (`folders`) ;
- `items` : les choses les plus récentes de chaque île (240 pour un hub, 120
  ailleurs), chacune dans **une seule** île : une app ou un agent dans la
  sienne, le reste dans le premier hub qui l'a reçu, sinon son genre ou son
  dossier ;
- `links` : tous les autres liens entre ce qui est envoyé ;
- `counts`, `total` : tout, même ce qui n'est pas dessiné.

`ui/src/lib/map.ts` décide des places, sans rien dessiner. Une carte ne vaut
que si elle ne bouge pas : la taille d'une île change par paliers, et une
chose garde sa place d'une relecture à l'autre (toutes les 10 secondes).
`components/map/OsMapView.svelte` dessine.

Les noms sont des éléments de la page, jamais du `fillText` : sous Servo 0.9,
chaque texte dessiné dans un canvas envoie sa police avec lui, et au-delà de
64 dans un même envoi le shell entier s'arrête (`MAX_FDS_IN_CMSG`).

## Limites

- Une île pleine ne montre que ses choses les plus récentes ; la recherche
  trouve les autres, sans pouvoir les situer.
- Les souvenirs de Hubio ne sont pas au catalogue : la page en donne le
  nombre et renvoie à Settings › Memory.
