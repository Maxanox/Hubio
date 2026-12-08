# Essai Servo (une à deux semaines)

But : savoir si Servo peut rendre l'interface de Hubio dans la VM, ou s'il faut
passer au repli WPE WebKit. L'essai porte sur `crates/hubio-shell`, option
`servo` (crate `servo` 0.8).

## Ce qui est en place

- `UiEngine` : le trait que tout moteur implémente. Le moteur `headless` sert
  déjà de référence (et de test du pont sans moteur Web).
- `engine/servo.rs` : fenêtre winit + WebView, adaptée de l'exemple officiel
  `winit_minimal` de Servo 0.8, avec l'interception des requêtes `hubio://`
  par `WebViewDelegate::load_web_resource`.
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
