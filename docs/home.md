# La page Home

Home est la page d'ouverture de Hubio (`hubio://ui/#/`), le premier onglet de
la barre système (Home | Hubs | Apps | Games | Store). C'est la vue
d'ensemble de tout l'OS, vivante : ce qui t'attend, ce qui avance, et de quoi
reprendre en un clic. On n'y parle pas à Hubio : la conversation est dans son
panneau flottant.

## Ce qu'elle contient (premier lot)

Une mosaïque de blocs alignés sur une grille de 12 colonnes. Les blocs
occupent les 9 premières, la carte des threads les 3 dernières, du haut en bas.

| Bloc | Rôle |
|---|---|
| Today | Ce qui t'attend (en ambre) et les threads qui avancent, chacun avec son avancement en clair : `3/5 steps`, tiré de la liste de tâches que l'agent publie (`todo_write`). « Review » ouvre le premier thread qui attend |
| Pick up | Les derniers hubs et apps ouverts, avec « open » si l'app est ouverte |
| Recent apps and tools | Icônes des apps, apps Linux et outils du système (Settings, Agents, Components) ouverts dernièrement |
| Games | Le jeu lancé en dernier dans Steam, avec **Play** (absent sans Steam) |
| Hubs | Les hubs, du dernier ouvert au plus ancien, avec leurs threads faits sur le total |
| Continue | La dernière app ouverte, en grand |
| Threads | Carte fixe : **Waiting for you** (l'accord se donne sur place), **Working** (étape en cours, `n/N`, jauge en segments), **Queued**, **Done** |

## Ce qu'on a ouvert dernièrement

Le layout note chaque ouverture : une app (`/app?id=`), un hub (`/hub?id=`),
un outil (Settings, Agents, Components) ; `shell.launchNative` note une app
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

- `get_home_layout` → `{blocks?, arranged_by: "default" | "user" | "hubio", updated_ms}` ;
- `set_home_layout {blocks?}` : chaque bloc `{kind, size: "S"|"M"|"L", pinned?}`
  (24 au plus, un genre une fois) ; sans `blocks`, retour au défaut.

Une épingle ne change rien pour l'instant : elle dira à Hubio de ne pas
toucher à ce bloc quand il arrangera le Home.

## La suite (validée en maquettes, décembre 2026)

1. **Hubio arrange le Home**, par défaut : il déplace et ajoute les blocs non
   épinglés selon le moment (plus tard, selon tes habitudes, avec la
   mémoire), toujours annulable, et écrit le **brief** (ce qu'il faut savoir).
   Réglage « Let Hubio arrange my Home ».
2. **Vues Home des apps transversales** (Spotify, YouTube en pause, agenda,
   météo…), déclarées dans le manifeste comme les vues de hub.

Maquettes : `home/v5/` et `home/v6/` dans les fichiers du projet.
