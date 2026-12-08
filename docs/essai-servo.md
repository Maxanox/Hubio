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
- **Critère 4** : pas encore tenté (il faut l'image Fedora et QEMU).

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
- Reste à mesurer : temps de démarrage et mémoire, en `--release`.

![Tâche créée à la souris et au clavier dans Servo](img/essai-servo-saisie-2026-12-08.png)

### 2026-12-08 (fin d'après-midi) : la tranche verticale sous Servo

Sous Xvfb + openbox, avec `hubiod`, l'agent `file-sorter` et le shell Servo :
création d'une tâche confiée à l'agent, quatre fichiers dans `Downloads`, trois
déplacements autorisés et une catégorie (Musique) refusée depuis l'interface.
Résultat : trois fichiers rangés dans `Documents/PDF` et `Documents/Images`, le
MP3 reste en place, la tâche passe à « done », et l'audit garde chaque demande,
décision et action (capture : `img/tranche-verticale-2026-12-08.png`).
