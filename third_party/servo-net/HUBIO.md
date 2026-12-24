# servo-net 0.9.0, patché pour Hubio

Copie de la crate publiée `servo-net` 0.9.0 (crates.io), avec quatre
changements, branchée par `[patch.crates-io]` dans le `Cargo.toml` du dépôt :

- `request_interceptor.rs` : la requête montrée à l'embarqueur
  (`WebResourceRequest.url`) porte l'adresse **courante** (`current_url()`),
  et non la première de la liste (`url()`). Sans cela, à chaque redirection,
  Servo redemande l'accord du shell avec l'adresse d'origine, déjà acceptée,
  puis charge la cible quel que soit son hôte : une app Web
  (docs/apps-web.md) pourrait sortir de ses domaines par un simple 302.

- `downloads.rs` (nouveau), appelé dans `http_loader.rs`
  (`http_network_fetch`) et `fetch/methods.rs` (`main_fetch`, adresses `blob:`
  et `data:`) : l'embarqueur peut prendre la réponse d'une navigation comme un
  fichier, d'après ses en-têtes. Ses octets lui sont donnés au fur et à mesure
  et la navigation finit comme une réponse sans contenu (204). Servo affiche
  sinon tout ce qu'il reçoit, une archive comprise.

- `proofs.rs` (nouveau), appelé dans `connector.rs` (`verify_server_cert`) :
  l'embarqueur sait si un hôte a prouvé qui il est. Sans cela, une page
  acceptée malgré son certificat (« Continue anyway ») se montre comme une
  autre, cadenas compris. L'embarqueur accepte aussi un certificat lui-même
  (`accept`), pour un hôte et ce certificat seulement, jusqu'à la fin du
  processus, et seulement quand la page affichée parle de ce certificat (noté
  dans `fetch/methods.rs`), car tout script peut le demander : le bouton de Servo ne marche pas en multiprocessus (le secret de
  sa page est tiré au sort dans chaque processus, et l'adresse
  `chrome:allowcert` est refusée avant d'arriver).

- `image_cache.rs` (`forget_vector_image`) : des `<svg>` de même source
  partagent un dessin, et le retrait de l'un effaçait celui des autres. Le
  dessin part maintenant avec le dernier qui s'en sert. Une image demandée avec
  l'ancre `#hubio-silhouette` est rendue en blanc, pour les masques
  (`mask-image`, voir `../servo-layout/HUBIO.md`). D'un fichier demandé avec
  l'ancre `#hubio-sprite`, on garde le texte (`sprite`) : la mise en page y
  prend des icônes. Ni un fichier de plus de 1 Mio, ni un fichier qu'une
  redirection prend sur un autre site.

- `fetch/methods.rs` (`lost_style_nonce`) : script oublie le `nonce` d'un
  `<link rel=stylesheet>`, et un site dont la politique (CSP) en exige un
  (hex.pm) s'affichait sans aucun style. Une feuille du site lui-même est
  acceptée ; une feuille d'ailleurs (Google Fonts) reste refusée.

Les tests de la crate (`tests/`) ont été retirés de la copie. À proposer en
amont à Servo ; à retirer quand une version publiée corrige ce point.

Licence : MPL-2.0, celle de Servo (en-tête de chaque fichier source).
