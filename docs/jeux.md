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
| 4. La page Jeux | Notre bibliothèque (fichiers locaux de Steam, API web, `steam://`), agent Jeux, fiche d'un jeu, mode télé | à faire, maquettes faites |

## Ce que contient l'image

`os/Containerfile` ajoute RPM Fusion (free et nonfree) puis : `pipewire`,
`pipewire-pulseaudio`, `pipewire-alsa`, `wireplumber`, `mesa-vulkan-drivers`,
`vulkan-loader`, leurs versions `.i686` et celles de `mesa-libGL` et
`mesa-libEGL` (Steam est un programme 32 bits), `gamescope`, `steam` et
`steam-devices` (règles udev des manettes : la session du shell sur seat0 y
a accès).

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
  loin.

## Limites connues

- Les jeux dont l'anti-triche refuse Linux (League of Legends, Valorant,
  Fortnite, Call of Duty) ne tourneront pas, comme sur SteamOS.
- En fenêtre (étape 1), l'image passe par deux compositeurs : un peu moins
  fluide, sans VRR ni HDR. C'est l'étape 2 qui donne les performances de
  SteamOS.
- Steam est une app Linux : il voit le dossier du compte du shell. Les
  droits réduits (réseau, manettes, dossier Jeux seulement) viendront avec
  les apps Linux du Store (Flatpak) ou un bac à sable dédié.
