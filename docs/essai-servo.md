# Essai Servo (une à deux semaines)

But : savoir si Servo peut rendre l'interface de Hubio dans la VM, ou s'il faut
passer au repli WPE WebKit. L'essai porte sur `crates/hubio-shell`, option
`servo` (crate `servo` 0.8).

## Ce qui est en place

- `UiEngine` : le trait que tout moteur implémente. Le moteur `headless` sert
  déjà de référence (et de test du pont sans moteur Web).
- `engine/servo.rs` : fenêtre winit + WebView, adaptée de l'exemple officiel
  `winit_minimal` de Servo 0.8, avec l'interception des requêtes `hubio://`
  par `WebViewDelegate::load_web_resource`. Compile et affiche l'interface
  (voir le journal plus bas).
- `ui/index.html` : l'interface du prototype (tâches, approbations, audit), qui
  ne parle au cœur que par `fetch("hubio://core/…")`.

## Critères, dans l'ordre

| # | Question | Réussi si |
|---|---|---|
| 1 | Ça compile sur Fedora 45 avec la chaîne Rust de la distribution ou rustup | `cargo build -p hubio-shell --features servo` passe, temps et taille notés |
| 2 | La page `hubio://ui/` s'affiche | Servo charge un schéma inconnu via `load_web_resource`. Sinon : `ServoBuilder::protocol_registry` + `ProtocolHandler` |
| 3 | `fetch("hubio://core/ping")` répond depuis la page | Le JSON s'affiche dans l'en-tête de l'interface |
| 4 | Ça tourne dans QEMU sous cage | Affichage avec `virtio-vga-gl`, puis en rendu logiciel si le GL manque |
| 5 | C'est utilisable | Démarrage < 3 s dans la VM, saisie clavier et souris correctes, mémoire notée |

Abandon vers WPE WebKit si les critères 2 ou 4 restent bloqués au bout de la
deuxième semaine. Le trait `UiEngine` ne bouge pas : seul un nouveau fichier
`engine/wpe.rs` s'ajoute.

## Journal

Notez ici les résultats datés de chaque critère.

### 2026-12-08 : premier passage (conteneur Ubuntu 24.04, Xvfb, rendu logiciel Mesa)

- **Critère 1, réussi.** `cargo build -p hubio-shell --features servo` passe du
  premier coup avec Rust 1.97, sans avertissement : 4 min 50 sur 4 cœurs
  (619 crates, mozjs compris), binaire de debug de 1,3 Go. Reste à refaire sur
  Fedora 45 et en `--release`. À l'exécution il manquait seulement
  `libxkbcommon-x11` (pour winit sous X11) et `libegl1`.
- **Critère 2, réussi.** Servo transmet bien les requêtes vers le schéma
  inconnu `hubio://` à `load_web_resource` : `hubio://ui/` s'affiche, sans
  passer par `protocol_registry`.
- **Critère 3, réussi.** `fetch("hubio://core/ping")` répond depuis la page :
  l'en-tête affiche « cœur 0.1.0 » (capture : `img/essai-servo-2026-12-08.png`).
- **Critère 5, pas encore.** Le moteur ne transmet pas encore la souris ni le
  clavier à la WebView (l'exemple de départ ne gérait que la molette) : un clic
  sur « Créer » ne fait rien. Prochaine étape : convertir les événements winit
  en `InputEvent` de Servo, comme le fait servoshell.
- **Critère 4** : pas encore tenté (il faut l'image Fedora et QEMU). Réussi le soir même, voir plus bas.

![Interface Hubio rendue par Servo](img/essai-servo-2026-12-08.png)

### 2026-12-08 (après-midi) : souris et clavier

- **Critère 5, en bonne voie.** Le moteur transmet maintenant à Servo le
  déplacement et les clics de souris, la molette et le clavier (table de
  touches réduite ; celle de servoshell, `keyutils.rs`, est à reprendre si
  besoin). Sous Xvfb : saisie de « Ranger mes PDF », clic sur « Créer », la
  tâche apparaît et le journal d'audit affiche `task_created`
  (capture : `img/essai-servo-saisie-2026-12-08.png`).
- Piège : sous X11 sans gestionnaire de fenêtres, winit ne reçoit aucun
  événement clavier (la fenêtre n'a jamais le focus). Avec openbox, tout passe.
  Sous cage, le compositeur donne le focus à la seule fenêtre : pas de souci
  attendu dans l'image.
- Reste à mesurer : temps de démarrage et mémoire, en `--release` (fait le soir même, voir plus bas).

![Tâche créée à la souris et au clavier dans Servo](img/essai-servo-saisie-2026-12-08.png)

### 2026-12-08 (fin d'après-midi) : la tranche verticale sous Servo

Sous Xvfb + openbox, avec `hubiod`, l'agent `file-sorter` et le shell Servo :
création d'une tâche confiée à l'agent, quatre fichiers dans `Downloads`, trois
déplacements autorisés et une catégorie (Musique) refusée depuis l'interface.
Résultat : trois fichiers rangés dans `Documents/PDF` et `Documents/Images`, le
MP3 reste en place, la tâche passe à « done », et l'audit garde chaque demande,
décision et action (capture : `img/tranche-verticale-2026-12-08.png`).

### 2026-12-08 (soir) : Tailwind 4 et shadcn-svelte sous Servo

L'interface passe à Tailwind 4 + shadcn-svelte (style « vega ») + icônes
Lucide. Le CSS récent passe bien : `@layer`, couleurs `oklch`, opacités en
`color-mix` (`bg-destructive/10`), rayons et ombres. La tranche verticale marche
toujours (tâche, approbations, fichiers rangés, audit).

Deux écarts de Servo 0.8, contournés côté interface :

- `appearance: none` est ignoré sur `<select>` : la flèche native reste. Le
  chevron Lucide de `NativeSelect` est retiré pour éviter le doublon.
- Un SVG en ligne est dessiné sans la cascade CSS de la page : `currentColor`
  y devient du noir, et `oklch` n'y est pas compris. Les icônes sur fond sombre
  disparaissaient. `ui/src/lib/servo-compat.ts` (actif seulement sous Servo)
  donne aux icônes, dès leur création, une couleur rgb() lue dans le thème, par
  le contexte de Lucide (le bouton choisit selon sa variante). Défaut : la
  couleur d'une icône ne suit pas `:hover`.
- Piège : changer un attribut d'un SVG après coup fait redessiner tous les SVG
  de la page, et les icônes disparaissent le temps d'une image. Le premier
  contournement (repeindre les icônes avec un MutationObserver) faisait donc
  clignoter la page à chaque mise à jour. Mesuré à 30 images/s : 2 images
  vides sur 180 avant, 0 sur 240 après. L'interface ne remplace plus non plus
  les listes que le sondage renvoie inchangées.

![Interface shadcn-svelte rendue par Servo](img/ui-shadcn-servo-2026-12-08.png)

### 2026-12-08 (soir) : démarrage et mémoire, en `--release`

Mesures hors VM, sous Xvfb + openbox, rendu logiciel (`LIBGL_ALWAYS_SOFTWARE=1`,
llvmpipe), 4 cœurs, 16 Go. Démarrage = du lancement de `hubio-shell` jusqu'à ce
que l'interface SvelteKit soit dessinée (icônes visibles), trois essais chacun.
Mémoire = RSS 5 s plus tard.

| Profil | Démarrage | Mémoire (RSS) |
|---|---|---|
| `--release` | 0,47 à 0,53 s | 303 Mo |
| debug | 0,74 à 0,85 s | 374 Mo |

- Compilation `--release` de Servo et du shell : 8 min 41 s (dépendances déjà
  téléchargées). Binaire : 161 Mo, 120 Mo une fois `strip` passé.
- **Critère 5 : réussi hors VM** (démarrage bien sous les 3 s, saisie correcte,
  mémoire notée). Reste à refaire la mesure dans la VM, avec le critère 4.

### 2026-12-08 (soir) : l'interface dans la VM

- **Critère 4, réussi.** L'image Fedora bootc 45, installée par
  `bootc install to-disk` et démarrée dans QEMU (KVM, `virtio-vga`) par la CI,
  affiche l'interface Hubio en plein écran : `hubiod`, l'agent `file-sorter`,
  puis `hubio-shell` (Servo) dans le compositeur Hubio sur DRM/KMS. Pas de GL
  accéléré dans la VM : Mesa passe en rendu logiciel (llvmpipe), et Servo suit.
- Temps : systemd a fini en 9,7 s (noyau 1,2 s, initrd 3,3 s, espace
  utilisateur 5,2 s) et le compositeur lance le shell à 10,0 s.
- Ce qui manquait, vu sur la console série : `HOME` exigé par `file-sorter`,
  « : » refusé dans les champs GECOS de sysusers, `libwayland-egl` absente.
- La capture vient du journal du job « Démarrer dans QEMU » (PNG en base64).

![Interface Hubio dans la VM QEMU](img/vm-qemu-2026-12-08.png)
