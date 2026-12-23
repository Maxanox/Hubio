# Les jeux

Hubio veut lancer les jeux aussi bien que SteamOS. Plutôt que de refaire ce que
Valve a construit, il le reprend : **gamescope** (le compositeur de jeu de
Valve, avec son propre XWayland), **Steam** et **Proton** (choisi par Steam
pour les jeux Windows). Bazzite fait déjà ainsi sur une Fedora en mode image,
comme Hubio. Voir la décision 23 dans [decisions.md](decisions.md).

## Les étapes

| Étape | Contenu | État |
|---|---|---|
| 0. Les bases | Son (PipeWire), Vulkan, bibliothèques 32 bits, règles des manettes (steam-devices), gamescope et Steam dans l'image | faite |
| 1. Steam comme une app | Tuile « Steam » dans la page Apps : le compositeur ouvre gamescope dans une fenêtre, Steam en Big Picture dedans | faite, à essayer sur une vraie carte graphique |
| 2. Mode jeu | Hubio prête tout l'écran à gamescope (mode drm), comme SteamOS, et le reprend en quittant ; surcouche Hubio sur le bouton Steam | à faire |
| 3. Finitions | Pilote NVIDIA, VRR, HDR, veille, plusieurs écrans | à faire |
| 4. La page Jeux | Notre bibliothèque, onglet « Games » de la barre : jeux installés lus dans les fichiers de Steam, lancement par `steam://rungameid/` | page bureau faite ; restent jeux non installés (API web), agent Jeux, fiche d'un jeu, mode télé |

## Ce que contient l'image

`os/Containerfile` ajoute RPM Fusion (free et nonfree) puis :

- le son : `pipewire`, `pipewire-pulseaudio`, `pipewire-alsa`, `wireplumber` ;
  la session du shell est une vraie session utilisateur (`pam_systemd`
  `class=user type=wayland`), donc PipeWire et le bus de session démarrent ;
- les pilotes : `mesa-vulkan-drivers`, `vulkan-loader`, et en 32 bits (Steam
  est un programme 32 bits) `mesa-dri-drivers.i686`, `mesa-vulkan-drivers.i686`,
  `vulkan-loader.i686`, `mesa-libGL.i686`, `mesa-libEGL.i686` ; un
  `dnf upgrade 'mesa-*'` garde les deux architectures à la même version ;
- `gamescope`, `steam` et `steam-devices` (règles udev des manettes : la
  session du shell sur seat0 y a accès) ;
  L'image **publiée** ne contient pas Steam, pour sa licence : voir
  [mises-a-jour.md](mises-a-jour.md) ;
- `bubblewrap`, pour lancer les apps Linux (voir plus bas).

Steam s'installe dans le dossier personnel du compte du shell
(`/var/lib/hubio-shell`) au premier lancement : il télécharge son runtime,
il faut donc le réseau.

## Comment Steam se lance

Le compositeur connaît une liste fermée d'**apps Linux du système** : un
fichier TOML par app dans `/usr/share/hubio/native-apps` (option
`--native-apps`). Celui de Steam :

```toml
id = "com.valvesoftware.Steam"
name = "Steam"
category = "games"
exec = ["gamescope", "--backend", "wayland", "--fullscreen", "--steam", "--", "steam", "-gamepadui"]
```

La page Apps les liste (`hubio://shell/native_apps`) et les lance
(`hubio://shell/launch_native?id=…`) ; le shell passe la demande au
compositeur par sa socket de contrôle (`native_apps`, `launch_native`). Seul
l'identifiant voyage : la commande vient toujours du fichier. Si l'app tourne
déjà, sa fenêtre revient devant (reconnue par le processus du client
Wayland).

L'app tourne sous le compte du shell, celui que le cœur reconnaît comme
l'utilisateur. Le compositeur la lance donc dans `bwrap` : tout le système
reste visible (pilotes, `/dev` pour le GPU et les manettes, le dossier de
Steam), mais `/run/hubio` est remplacé par un dossier vide et la socket de
contrôle du compositeur par `/dev/null`, et `HUBIO_SOCKET` n'est pas transmis.
Steam ne peut donc ni parler au cœur au nom de l'utilisateur ni piloter le
compositeur. Sans `bwrap`, le lancement est refusé.

Une app lancée sans fenêtre au bout de 30 secondes est tenue pour bloquée :
le lancement suivant la tue et la relance. À la sortie du compositeur, les
apps Linux sont arrêtées.

## La page Jeux

L'onglet « Games » de la barre (Hubs | Apps | Games | Store, route `/games`) montre notre bibliothèque,
pas l'interface de Steam. Le shell (`crates/hubio-shell/src/steam.rs`) lit ce
que Steam écrit dans le dossier du compte (`~/.local/share/Steam`, ou
`HUBIO_STEAM_ROOT` pour un essai) :

| Fichier | Ce qu'on en tire |
|---|---|
| `steamapps/libraryfolders.vdf` | les dossiers de bibliothèque (place libre lue sur le disque) |
| `<bibliothèque>/steamapps/appmanifest_<id>.acf` | un jeu installé : nom, taille, état (`StateFlags`), téléchargement en cours |
| `config/loginusers.vdf` | le dernier compte connecté |
| `userdata/<compte>/config/localconfig.vdf` | temps de jeu et dernière partie |
| `appcache/librarycache/` | jaquette, bannière, logo |

Proton et les runtimes de Steam, installés comme des jeux, sont écartés.
Actions du shell : `hubio://shell/games`, `hubio://shell/game_art?id=&kind=`
(cover, hero, logo, header ; seulement le cache d'images de Steam) et
`hubio://shell/launch_game?id=<nombre>`. Ce dernier demande au compositeur
`launch_native` avec `url = "steam://rungameid/<id>"` : le compositeur
n'accepte qu'une URL déclarée dans `urls` du fichier de l'app, suivie d'un
nombre. Steam fermé, il démarre avec l'URL ; Steam ouvert, la commande
`forward` (`steam <url>`) la lui passe, dans le même bac à sable.

La page : « Reprendre » (le dernier jeu lancé, sa bannière et Jouer),
recherche, tri (récents, A à Z, temps de jeu), « Joués récemment » puis toute
la bibliothèque en jaquettes ; à côté, téléchargements, Steam (ouvrir,
connexion) et stockage. Cliquer une jaquette lance le jeu. Restent dans
Steam : connexion, achats, installations, réglages des manettes.

gamescope en fenêtre a besoin de protocoles que le compositeur sert désormais :
`wp_viewporter`, `wp_presentation`, `zwp_relative_pointer` et
`zwp_pointer_constraints` (voir [compositeur.md](compositeur.md)).

Pour essayer hors de l'image : `cargo dev demo` en mode compositeur ajoute
Steam à la page Apps si `gamescope` et `steam` sont installés.

## Essais

- 2026-12-11, conteneur de Claude (Xvfb, rendu logiciel) : le compositeur
  sert bien tous les protocoles que gamescope exige en fenêtre
  (`wayland-info`), `native_apps` et `launch_native` marchent, gamescope
  3.16.17 démarre depuis Hubio. Il s'arrête ensuite : le rendu logiciel
  (lavapipe) n'a pas `VK_EXT_physical_device_drm`, que gamescope demande.
  Il faut donc une vraie carte graphique (Linux, pas WSL) pour aller plus
  loin. Un essai à la main de bubblewrap avec ces options a confirmé qu'une
  socket cachée n'est plus joignable de l'intérieur.

## Limites connues

- Les jeux dont l'anti-triche refuse Linux (League of Legends, Valorant,
  Fortnite, Call of Duty) ne tourneront pas, comme sur SteamOS.
- En fenêtre (étape 1), l'image passe par deux compositeurs : un peu moins
  fluide, sans VRR ni HDR. C'est l'étape 2 qui donne les performances de
  SteamOS.
- bubblewrap ne cache que les sockets de Hubio : ce n'est pas un bac à sable.
  Steam voit le dossier du compte du shell (et donc les données de Hubio
  qui s'y trouvent). Les droits réduits (réseau, manettes, dossier Jeux seulement) viendront avec
  les apps Linux du Store (Flatpak) ou un bac à sable dédié.
- La zone d'une souris « confinée » (et non verrouillée) n'est pas encore
  respectée : seul le verrouillage, celui des jeux à la souris, est géré.
