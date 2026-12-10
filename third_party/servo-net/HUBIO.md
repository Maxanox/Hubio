# servo-net 0.8.0, patché pour Hubio

Copie de la crate publiée `servo-net` 0.8.0 (crates.io), avec un seul
changement, branché par `[patch.crates-io]` dans le `Cargo.toml` du dépôt :

- `request_interceptor.rs` : la requête montrée à l'embarqueur
  (`WebResourceRequest.url`) porte l'adresse **courante** (`current_url()`),
  et non la première de la liste (`url()`). Sans cela, à chaque redirection,
  Servo redemande l'accord du shell avec l'adresse d'origine, déjà acceptée,
  puis charge la cible quel que soit son hôte : une app Web
  (docs/apps-web.md) pourrait sortir de ses domaines par un simple 302.

Les tests de la crate (`tests/`) ont été retirés de la copie. À proposer en
amont à Servo ; à retirer quand une version publiée corrige ce point.

Licence : MPL-2.0, celle de Servo (en-tête de chaque fichier source).
