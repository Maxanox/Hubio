# Apps Web : des sites comme apps (YouTube, Twitch, Spotify)

Demande de Maxence (10 décembre 2026) : essayer la page Apps avec de vraies
apps existantes. Une **app Web** est une app dont l'entrée est un site :
Hubio l'ouvre dans le moteur unique (décision 17), plein écran, hors hub.
Elle ne déclare pas de vue de hub.

```toml
id = "com.youtube.web"
name = "YouTube"
version = "0.4.0"
kind = "app"
entry = "https://www.youtube.com/"
capabilities = ["web:youtube.com:browse", "web:accounts.google.com:browse"]
```

Exemples dans `examples/web-apps/` : YouTube, Twitch, Spotify, chacun avec son
`icon.svg`.

## Les droits

- **`web:<domaine>:browse`** : les **pages** de l'app (cadre principal)
  peuvent aller sur ce domaine et ses sous-domaines
  (`web:youtube.com:browse` couvre `www.youtube.com`, pas `notyoutube.com`).
  Comme dans un navigateur, ces pages chargent leurs ressources (images,
  scripts, styles, vidéos, requêtes, cadres intégrés) depuis toute adresse
  `https://` à nom de domaine. Décision de Maxence (11 décembre 2026) : la
  première version bornait aussi les ressources à une liste de domaines,
  qui cassait à chaque changement du site (YouTube en charge une quinzaine)
  et demandait de réapprouver à chaque ajout. Un bloqueur de traqueurs
  viendra plus tard, après un état de l'art (Firefox, Brave, Dia,
  extensions de blocage).
  Un domaine par droit, en minuscules, au moins deux libellés, sans joker, ni
  port, ni adresse IP ; 24 au plus. `https` seulement. Jamais un suffixe
  public (`co.uk`, `github.io`, `appspot.com`, liste de Mozilla, crate
  `psl`) : un seul droit couvrirait les sites de tout le monde. Préférer un
  sous-domaine précis quand le domaine héberge aussi d'autres sites
  (`web:www.google.com:browse` plutôt que `google.com`).
- L'hôte de `entry` doit être couvert par l'un de ces droits.
- Une app Web ne demande **que** des droits `web` (et `ui:window:open`) : ni
  fichiers, ni outils, ni état de la machine. Vérifié par le manifeste
  (`hubio_manifest::web`).
- Une app générée par Hubio ne peut jamais demander `web` (le créateur d'apps
  n'accepte que ses droits habituels, décision 16).

## Le shell

- `hubio://shell/launch` ouvre une app Web sur son site **seulement si
  l'utilisateur a approuvé ses droits** (sinon 422, « attend ton accord »). Le
  shell lit les droits accordés dans `list_apps` du cœur. Une app Web
  désactivée n'est pas listée, donc ne s'ouvre pas.
- Le pont de sa WebView (`Bridge::app_bridge`) porte les domaines accordés.
  - Page (cadre principal, `is_for_main_frame`) : seulement sur un domaine
    accordé, vérifié au chargement, redirections comprises.
  - Ressources et cadres intégrés : toute adresse `https://` à nom de
    domaine (pas `http://`, pas d'adresse IP, pas de nom à un libellé comme
    `localhost`), une fois l'app approuvée ; rien avant.
  - `data:`, `blob:`, `about:` restent locaux ; une navigation vers `data:`
    ou `blob:` est refusée (seuls `about:blank` et `about:srcdoc` passent).
  - Le reste est refusé (403) et noté dans le journal du shell (adresse sans
    sa requête).
  - **Redirections** : Servo 0.8 montrait au shell l'adresse d'origine
    d'une redirection, déjà acceptée, puis chargeait la cible quel que soit
    son hôte. Hubio compile une copie patchée de `servo-net`
    (`third_party/servo-net`, voir son `HUBIO.md`) qui montre la cible : un
    302 de la page vers un domaine non accordé est refusé comme un
    chargement direct.
  - **Aucune adresse `hubio://`** : ni cœur, ni outils, ni fichiers, ni
    thème, ni SDK.
  - Ni les scripts ni les styles que Hubio injecte dans ses propres pages
    (contrôles de formulaires) : une app Web a son propre gestionnaire de
    contenu, vide.
- Les requêtes qui ne viennent d'aucune page (`navigator.sendBeacon`,
  rapports CSP et Reporting) arrivent au délégué de Servo et non à celui
  d'une WebView : le shell les refuse toutes (avant ce changement, elles
  partaient au réseau, depuis n'importe quelle app).
- Retirer ses droits à une app, la désactiver ou la supprimer depuis
  l'interface ferme ses vues ouvertes (une vue garde les droits lus à son
  ouverture).
- Servo lit le mandataire de la machine (`HTTPS_PROXY`, `NO_PROXY`) ; le
  shell lui passe aussi `SSL_CERT_FILE` comme magasin d'autorités, s'il est
  posé.

## Le cœur

- `list_apps` ajoute deux champs, pour la page Apps : `web` (l'adresse du
  site, ou `null`) et `icon` (`hubio://app/<id>/icon.svg` si l'app fournit
  un `icon.svg`, ou `null`). L'icône vient d'une app tierce et l'accueil la
  sert dans sa propre origine : à n'afficher qu'en `<img>`, jamais en ligne,
  ni en `<object>` ou `<iframe>` (un SVG peut porter du script).
- `install_component` accepte une app Web sans fichier d'entrée. Une app
  installée est de provenance **externe** et n'a aucun droit avant
  l'approbation, comme toute app installée.
- Description d'un droit pour l'approbation : « ouvrir des pages de
  youtube.com et de ses sous-domaines (Web) ».

## Démo

`scripts/demo.sh` copie les exemples dans `~/Downloads/apps-web/` du dossier
de démo et les installe (`install_component`), puis les met à jour quand la
version d'un exemple change ; une mise à jour qui demande de nouveaux
domaines redevient « à approuver ». Approuve ensuite les
droits de l'app depuis l'accueil, puis ouvre-la.

## Servo 0.9 (décembre 2026)

Hubio est passé à Servo 0.9.0. Le shell active aussi la plupart des
fonctions « expérimentales » de Servo, celles que servoshell active avec
`--enable-experimental-web-platform-features` (Google Docs se charge avec) :
`execCommand`, `FontFace`, `OffscreenCanvas`, Sanitizer, StorageManager,
`aspect-ratio`, `backdrop-filter`, colonnes, requêtes de conteneur,
polices variables, modes d'écriture verticaux (liste
`SERVO_EXPERIMENTAL_PREFS` dans `engine/servo.rs`). Restent coupés, tant
qu'un droit Hubio ne les encadre pas : presse-papiers asynchrone,
notifications, permissions, gestionnaires de protocoles, dossiers déposés
(Entries API), ainsi que WebGPU et WebGL 2 (code GPU encore jeune, exposé
à toute page sans bac à sable). `HUBIO_SERVO_NO_EXPERIMENTAL=1` les coupe toutes
pour comparer.

Rien ne change pour la vidéo : Servo 0.9 n'a toujours ni MSE ni EME, ni
`document.all` (le script de compatibilité reste), et l'API Web Animations
n'y est qu'une ébauche derrière une préférence.

## Ce qui marche, ce qui ne marche pas (Servo 0.8)

| | Pages | Vidéo, musique |
|---|---|---|
| YouTube | oui : accueil, recherche, miniatures | non : pas de MSE dans Servo, pas de GStreamer dans notre build |
| Twitch | oui : accueil, chaînes | non : pas de MSE |
| Spotify | interface ; connexion Google, Facebook, Apple permise (0.4.0 : Google repasse par accounts.youtube.com) | non : exige les DRM (EME, Widevine), absents de Servo |

Ce que Hubio comble pour les apps Web (`engine/servo.rs`) :

- **IntersectionObserver** et **IndexedDB** existent dans Servo 0.8 mais sont
  coupés par défaut ; le shell les active (préférences de Servo). Sans
  IntersectionObserver, YouTube et Spotify plantaient en boucle.
- **`document.all`** n'existe pas dans Servo. Les navigateurs en font un objet
  « presque undefined » (faux, mais différent de `undefined`). Le nettoyeur
  de valeurs de YouTube compare `valeur === document.all` : sous Servo, toute
  liaison `undefined` devenait « zClosurez » et cachait les résultats de
  recherche et les icônes. Un script injecté dans les apps Web seulement
  donne à `document.all` la valeur `NaN` (fausse, égale à rien).
- Avec `HUBIO_CONSOLE=1`, les erreurs passées à `console.error` et les
  erreurs non rattrapées sont affichées avec leur message et leur pile
  (Servo n'affichait que « Error at <lieu> »).

- **MSE** (Media Source Extensions) : absent de Servo 0.8 (pas d'interface
  `MediaSource`). Un projet financé par NLnet (NGI0 Commons, depuis juin 2026)
  doit en apporter une première version.
- **EME** (DRM) : absent de Servo, et rien d'annoncé. Spotify, Netflix,
  Deezer, etc. ne joueront pas.
- **GStreamer** : Hubio compile Servo sans la fonction `media-gstreamer`, donc
  sans aucun décodage audio ou vidéo, même un simple MP4. L'activer demande
  les bibliothèques GStreamer de la machine.

## Limites

- Toutes les WebViews partagent le même profil Servo (cookies, stockage),
  comme les onglets d'un navigateur ; les origines restent séparées par le
  Web.
- Les processus de contenu de Servo n'ont pas de bac à sable (décision 17) :
  une faille de Servo exploitée par un site tourne avec le compte du shell.
  C'est la limite la plus sérieuse d'une app Web, à lever avant d'en livrer.
- Une app Web désactivée ou supprimée par un agent (outils `component_*`)
  garde ses vues ouvertes jusqu'à leur fermeture.
- `hubio-shell --app <id>` (ancien mode une fenêtre par app) n'ouvre pas le
  site d'une app Web.
- Une navigation **à l'intérieur** d'un cadre intégré (lien, formulaire)
  est traitée comme une page : bornée aux domaines de l'app. Un formulaire
  de connexion ou de paiement tiers dans un cadre peut donc casser.
- Un lien de la page vers un autre site s'ouvre en visite, par-dessus
  l'app, qui reste sur sa page (voir [visite.md](visite.md)).
- Comme dans un navigateur, une page peut envoyer ce qu'elle voit à
  n'importe quel site https (traqueurs, régies) : seul ce qu'elle voit est
  en jeu, elle n'a accès ni à tes fichiers ni à Hubio. Un nom de domaine
  qui pointe vers la machine ou le réseau local (`x.localhost`,
  `imprimante.local`, DNS rebinding) n'est pas filtré, ni le port ; le
  certificat https et CORS en limitent la portée, comme dans un
  navigateur. Le cœur n'écoute que sur des sockets Unix.
- Une règle « refuser » de l'utilisateur ne s'applique pas encore aux droits
  `web` (seulement aux outils des apps).
- Le domaine d'une page change rarement ; s'il manque (connexion sur un
  autre site), le journal du shell le montre (« chargement refusé ») et une
  nouvelle version de l'app l'ajoute.
