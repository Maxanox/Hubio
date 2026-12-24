# Le compositeur Hubio

`crates/hubio-compositor` est un compositeur Wayland écrit avec
[Smithay](https://github.com/Smithay/smithay) 0.7. Il remplace un bureau : au
démarrage, il lance le shell Hubio et l'affiche en plein écran, sans barre ni
fenêtres autour. Chaque app Wayland lancée ensuite s'ouvre elle aussi en plein
écran, au premier plan ; on passe de l'une à l'autre au clavier.

La décision d'origine prévoyait Cage d'abord, puis Smithay plus tard.
Maxence a choisi de passer à Smithay dès maintenant (2026-12-08), pour que
Hubio puisse afficher plusieurs apps et décider lui-même de leur place.

## Deux modes d'affichage

| Mode | Pour quoi | Comment |
|---|---|---|
| `winit` | Essayer sur un bureau existant, y compris WSLg sous Windows | Le compositeur s'ouvre dans une fenêtre, qui joue le rôle de l'écran |
| `drm` | QEMU et une vraie machine | Le compositeur prend l'écran (DRM/KMS), le clavier et la souris (libinput) à travers la session (libseat : logind ou seatd) |

`--backend auto` (par défaut) prend `winit` si `WAYLAND_DISPLAY` ou `DISPLAY`
existe, sinon `drm`.

```sh
# Dans une fenêtre, avec la démo complète (cœur, agent, shell Servo)
scripts/demo.sh compositor

# À la main : le compositeur lance la commande donnée après --
cargo run -p hubio-compositor -- -- weston-terminal

# Sous Windows/WSL2 : rendu logiciel si Mesa ne trouve pas de pilote
LIBGL_ALWAYS_SOFTWARE=1 scripts/demo.sh compositor

# Depuis une console texte (TTY), ou dans la VM : mode drm
hubio-compositor --backend drm -- hubio-shell --engine servo --ui /usr/share/hubio/ui
```

Sous WSL, la fenêtre du compositeur passe par X11 (XWayland) : la connexion
Wayland vers WSLg casse (« Broken pipe »), comme pour `hubio-shell`.
`HUBIO_WAYLAND=1` force Wayland.

Le compositeur donne à ses programmes `WAYLAND_DISPLAY` (sa socket), retire
`DISPLAY` et pose `HUBIO_WAYLAND=1` : sous WSL, `hubio-shell` passe donc par
Wayland chez nous au lieu de X11. Une autre app peut s'y ouvrir avec
`WAYLAND_DISPLAY=wayland-1 mon-app` (le nom de la socket est dans le journal).

## Raccourcis

| Touches | Effet |
|---|---|
| Alt+Tab, Super+Tab, Ctrl+Alt+N | App suivante (l'app du premier plan passe au fond) |
| Super+H, Super+Échap, Ctrl+Alt+H | Revenir au shell Hubio |
| Super+Q, Ctrl+Alt+W | Fermer l'app du premier plan (elle reçoit une demande de fermeture) |
| Super+K, Ctrl+Alt+K | Chercher partout par-dessus tout (hubs, apps, docs, threads ; Tab demande à Hubio) |
| Super+J, Ctrl+Alt+J | Parler à Hubio par-dessus tout (sa conversation, les threads à droite) |
| Super+T, Ctrl+Alt+T | Chercher sur le Web (ou aller à une adresse) : la page s'ouvre en visite |
| Super+S, Ctrl+Alt+S | Ouvrir les réglages par-dessus tout (un modal plus grand ; aussi la roue crantée, les liens `#/settings?section=…`) |
| Ctrl+Alt+Retour arrière | Quitter le compositeur |
| Ctrl+Alt+F1 à F12 | Changer de console (mode `drm`) |

Sous Windows, Windows garde Alt+Tab et la touche Windows pour lui : dans la
fenêtre WSLg, prenez les variantes Ctrl+Alt.

Le clavier suit `XKB_DEFAULT_LAYOUT` (par exemple `XKB_DEFAULT_LAYOUT=fr`).
Le journal suit `HUBIO_LOG` (`info` par défaut, `debug` pour voir les
raccourcis). `HUBIO_DRM_DEVICE=/dev/dri/card1` force une carte graphique.

Quand le shell se termine, le compositeur s'arrête aussi (systemd relance alors
la session) ; `--keep-running` le garde ouvert.

## Par-dessus les apps (expérience)

| Option | Effet |
|---|---|
| `--overlay "<commande>"` | Programme dessiné par-dessus les apps natives, caché quand Hubio est devant (répétable) |
| `--lock "<commande>"` | Écran de verrouillage, sur Super+L ou Ctrl+Alt+L ; seule sa fin avec le code 0 déverrouille |
| `--switcher "<commande>"` | Sélecteur de fenêtres, sur Alt+Tab |

Seuls ces programmes voient `wlr-layer-shell`. Voir
[experiments/gpui](../experiments/gpui/README.md).

## Ce qui est servi aux apps

`wl_compositor`, `wl_shm`, `linux-dmabuf` (les images rendues par le GPU,
comme celles de Servo), `wl_seat` (clavier, souris), presse-papiers,
`wl_output` et `xdg-output`, `xdg-shell` (fenêtres et menus), et
`xdg-decoration` en mode « côté serveur » : les apps ne dessinent pas de barre
de titre, et le compositeur n'en dessine pas non plus.

Pour gamescope et les jeux (voir [jeux.md](jeux.md)) : `wp_viewporter`
(mise à l'échelle d'une surface), `wp_presentation` (l'instant où une image
a été affichée : à la synchronisation verticale en mode drm, à l'envoi en mode
fenêtre), `zwp_relative_pointer` (déplacements bruts de la souris) et
`zwp_pointer_constraints` (souris capturée : le curseur ne bouge plus, seuls
les déplacements relatifs partent vers le jeu). gamescope refuse de démarrer
en fenêtre sans eux.

## La socket de contrôle

Le compositeur ouvre une socket Unix (0600) dans `XDG_RUNTIME_DIR`, nommée
`hubio-compositor-<socket Wayland>.sock`, et en donne le chemin aux programmes
qu'il lance par `HUBIO_COMPOSITOR_SOCKET`. L'accueil s'en sert pour son
basculeur. Une connexion par requête, une ligne JSON dans chaque sens :

| Requête | Effet |
|---|---|
| `{"op":"list"}` | Les fenêtres (`id`, `title`, `app_id`, `home`, `focused`), de la plus ancienne au premier plan |
| `{"op":"focus","id":2}` | Met la fenêtre 2 au premier plan |
| `{"op":"close","id":2}` | Demande à la fenêtre 2 de se fermer |
| `{"op":"home"}` | Ramène l'accueil devant |
| `{"op":"native_apps"}` | Les apps Linux du système (`id`, `name`, `description`, `category`, `running`) |
| `{"op":"launch_native","id":"com.valvesoftware.Steam"}` | Lance cette app Linux, ou ramène sa fenêtre devant si elle tourne |
| `{"op":"launch_native","id":"com.valvesoftware.Steam","url":"steam://rungameid/620"}` | Ouvre cette URL dans l'app (une de ses `urls`, suivie d'un nombre) : par `forward` si elle tourne, sinon au démarrage |

Les apps Linux du système sont une liste fermée : un fichier TOML par app
dans le dossier donné par `--native-apps` (`/usr/share/hubio/native-apps`
dans l'image). La commande vient toujours de ce fichier, jamais de la
requête ; un fichier invalide ou un identifiant en double est ignoré.

Voir aussi [accueil.md](accueil.md).

## Organisation du code

| Fichier | Rôle |
|---|---|
| `main.rs` | Démarrage, choix du mode, lancement du shell |
| `cli.rs` | Options de la ligne de commande |
| `state.rs` | L'état : protocoles, espace des fenêtres, siège |
| `handlers.rs` | Les protocoles Wayland servis |
| `shell.rs` | La politique de fenêtres : plein écran, premier plan, accueil |
| `input.rs` | Raccourcis puis transmission à l'app |
| `control.rs` | La socket de contrôle (liste, premier plan, fermeture, apps Linux) |
| `native.rs` | Les apps Linux livrées avec le système (lecture, processus lancés) |
| `render.rs` | Ce qu'on dessine : fenêtres puis curseur |
| `cursor.rs` | La flèche dessinée quand l'app ne fournit pas de curseur |
| `winit.rs`, `drm.rs` | Les deux modes d'affichage |

Limites voulues pour le prototype : un seul écran (le premier branché), une
seule carte graphique, pas de branchement à chaud, pas de XWayland (les apps X11
ne s'affichent pas ; gamescope apporte le sien pour les jeux), pas d'écran de verrouillage.

## Journal

### 2026-12-08 : premiers essais

- **Mode `winit`, réussi** (conteneur Ubuntu 24.04, Xvfb, rendu logiciel
  Mesa) : `weston-terminal` puis `weston-simple-egl` (EGL) s'ouvrent en plein
  écran, sans décoration ; Alt+Tab passe de l'un à l'autre, Super+Q ferme
  l'app du premier plan.
- **hubio-shell (Servo) dans le compositeur, réussi** : avec
  `LIBGL_ALWAYS_SOFTWARE=1`, Servo s'affiche par Wayland en plein écran ; clic,
  saisie et création d'une tâche marchent ; Super+H ramène le shell devant un
  terminal.

  ![hubio-shell en plein écran dans le compositeur](img/compositeur-fenetre-2026-12-08.webp)

- **Mode `drm`, réussi** dans une VM QEMU (noyau Ubuntu 6.8, `virtio-vga`
  sans GL, seatd, rendu logiciel llvmpipe par GBM) : l'écran 1280×800 s'allume,
  le curseur est dessiné, une app EGL s'affiche en plein écran, et le clavier et
  la souris de QEMU (virtio) passent par libinput : Alt+Tab et la saisie dans un
  terminal marchent.

  ![Le compositeur en mode drm dans QEMU](img/compositeur-drm-2026-12-08.webp)

- **Image Fedora** : `hubio-shell.service` lance maintenant
  `hubio-compositor --backend drm -- hubio-shell …` sur tty1, à la place de
  cage (session logind ouverte par PAM, disposition `fr`). Reste à l'essayer
  avec `virtio-vga-gl`.
