# Le Store et le registre

Conception validée par Maxence le 11 décembre 2026 (décision 22). Le
document complet, avec les maquettes, est « Store et registry de Hubio » ;
les maquettes et leurs sources HTML sont dans le dossier `store/` des
fichiers du projet.

## En bref

- **Un Store, trois sources** : le registre Hubio (apps, agents, services,
  paquets qui les combinent), Flathub par Flatpak (apps Linux comme
  Spotify), et « Créer avec Hubio » quand rien ne convient. Le Store est un
  troisième onglet à côté de Hubs et Apps ; les composants installés se
  gèrent dans la page Composants.
- **Le cœur vérifie, pas le téléchargeur** : `hubio-stored` a le réseau et
  télécharge l'index et les archives `.hubio` ; le cœur, sans réseau,
  vérifie la chaîne TUF (clé racine dans l'image, délégations par éditeur),
  l'empreinte, puis installe avec l'accord de l'utilisateur.
- **Paquets app + agents** : un `hubio.toml` d'app liste ses membres
  (`[bundle] members`, format 2). Les agents du paquet ne touchent que le
  paquet (son dossier `@data`, les outils de ses services, le modèle de
  l'utilisateur) ; un droit hors du paquet est optionnel, en lecture seule,
  coupé par défaut. Les étiquettes s'appliquent comme partout.
- **Apps Linux** : Flatpak en installation par utilisateur ; Hubio traduit
  leurs droits et coupe d'office le dossier personnel entier, l'hôte et X11.
  Elles s'ouvrent en plein écran, sans vue dans un hub ni outils pour les
  agents, sauf les commandes média (MPRIS).

## Plan

1. **Prérequis dans le cœur (fait)** :
   - les outils d'un composant se demandent par
     `tool:<id du composant>/<outil>:invoke` (ou `tool:<id>:invoke` pour
     tous ses outils, `tool:*:invoke` pour tous) ; un nom seul ne suffit
     plus, pour qu'un composant ne se fasse pas passer pour un autre. Le
     modèle voit toujours le nom court ;
   - `hubio.toml` porte un champ `format` (absent = 1) ; un format plus
     récent est refusé avec « mets Hubio à jour » plutôt qu'une erreur de
     champ inconnu ;
   - une mise à jour d'agent ou de service qui peut faire plus que
     l'ancienne (un droit qu'elle ne couvrait pas, un nouvel outil de
     service, un plan moins exigé, plus d'outils ou des limites plus hautes)
     attend l'accord de l'utilisateur (dossier `.<id>.pending`, méthode
     `resolve_component_update` avec la version vue), et l'ancienne version
     reste en place. Voir [composants.md](composants.md).
2. **Registre signé et page Store (fait)** : voir « Le registre » plus bas.
   Restent de cette étape : mises à jour avec délai, retour arrière,
   retraits à distance.
3. Paquets app + agents : `[bundle]`, `@data`, optionnels en liste fermée,
   écran d'approbation groupé.
4. Flatpak : essai réel de Spotify sur le compositeur, puis Flathub dans le
   Store, apps invitées, MPRIS dans la barre, backend de portails.
5. Côté serveur : publication, délégations par éditeur, relecture,
   vérification des domaines.

## Le registre (étape 2)

Trois pièces :

- **`hubio-registry`** (crate) : les métadonnées signées et leur
  vérification, l'archive `.hubio`, le protocole de `hubio-stored`, et
  l'outil de développement `hubio-registry` (`init`, `delegate`,
  `publish`, `resign`, `rotate`) qui construit et signe un registre
  (`resign` renouvelle aussi ce qui expire dans moins de 90 jours, racine
  comprise) ;
- **`hubio-stored`** : le téléchargeur. Il a le réseau (HTTPS, racines de
  Mozilla, redirections HTTPS suivies) ou sert un dossier (`file:`), et rend
  les octets tels quels. Il n'est pas de confiance : il n'a ni clé, ni accès
  aux composants, ni droit d'installer ;
- **le cœur** (`crates/hubio-core/src/store.rs`) : `hubiod --store-root
  root.json --stored SOCKET`. La racine vient de l'image ; l'état vérifié
  est gardé dans `<state>/store/meta/` et revérifié au démarrage. Méthodes
  (pour l'interface seulement) : `store_catalog`, `store_refresh`,
  `store_install {id}`. Téléchargement, vérification et dépaquetage se font
  hors verrou ; l'installation passe par le chemin habituel (provenance
  externe, marque `store:<chemin>`, app à approuver, agent ou service
  désactivé à l'arrivée, mise à jour qui demande plus mise en attente). Le
  manifeste de l'archive doit porter l'identifiant, la version et la sorte
  signés.

Le registre publié :

```text
1.root.json 2.root.json …       racines successives
timestamp.json snapshot.json targets.json
delegated/<éditeur>.json         paquets d'un éditeur
packages/<id>/<version>.hubio    tar + zstd, hubio.toml à la racine
```

### Ce qui vient de TUF, et ce qui en diffère

Repris : quatre rôles (`root`, `targets`, `snapshot`, `timestamp`) avec
clés et seuil ; rotation de racine signée par l'ancienne et la nouvelle ;
expirations (gel) ; versions qui ne reculent pas (retour en arrière) ;
longueur et SHA-256 de chaque fichier annoncés par le rôle du dessus ;
délégations par éditeur, chacune bornée à un préfixe d'identifiant
(`org.atelier` couvre `org.atelier` et `org.atelier.*`) et nommée par le
registre (le nom affiché vient de `targets`, pas de l'éditeur).

Différences, exprès :

- les signatures portent sur les octets du texte JSON (`{"signed": "<texte>",
  "signatures": […]}`), pas sur un JSON canonique : rien à canoniser, et
  deux compilations ne sérialisent pas toujours pareil ;
- Ed25519 seulement ; un seul niveau de délégation, par préfixe
  d'identifiant, sans chemins ni délégation terminale ; un identifiant
  appartient au premier rôle qui le cite (`targets`, puis les éditeurs dans
  l'ordre) ;
- pas d'instantanés cohérents (`<n>.snapshot.json`) : le registre publie en
  place, `timestamp.json` en dernier. Un client qui lit pendant une
  publication échoue et réessaie ;
- un éditeur dont le fichier ne passe pas (expiré, absent, hors de son
  préfixe) est écarté seul : ses paquets sortent du catalogue, sa dernière
  version acceptée reste pour refuser un retour en arrière, et le reste du
  registre continue. L'expiration qui bloque une installation est celle du
  registre et de l'éditeur du paquet ;
- le nom, le résumé et la sorte d'un paquet (`custom`) servent à
  l'affichage ; l'installation relit le manifeste de l'archive, qui doit
  porter le même identifiant, la même version, la même sorte et le même
  nom.

Limites : une archive fait au plus 64 Mio une fois ouverte et 2 000
fichiers (les limites de l'installation d'un composant), refusée avant
téléchargement si `targets` annonce plus. Le cœur donne 120 s à
`hubio-stored` pour un fichier entier. `hubio-stored` suit les redirections
HTTPS, jamais vers `localhost` ni une adresse IP.

### Démonstration

`scripts/demo.sh` crée un registre local (`$demo/registry`, clés dans
`$demo/registry-keys`), y publie `examples/store/` (un agent du registre,
une app de l'éditeur « Atelier Exemple »), lance `hubio-stored` sur ce
dossier et passe la racine au cœur.

## Reste ouvert

- Pas de migration : un agent ou une app générée qui déclarait
  `tool:<outil>:invoke` (nom seul) ne voit plus l'outil ; le cœur le signale
  au démarrage. Il faut réécrire le droit avec l'id du composant.
- Un changement d'instructions (`AGENTS.md`) sans nouveau droit passe sans
  accord ; le délai et la relecture du registre le couvriront.
- Pas encore de retrait à distance ni de délai de mise à jour ; pas de
  vérification automatique en tâche de fond (le Store vérifie le registre
  une fois à l'ouverture, puis à la demande).
- Une seule racine de registre ; l'image du système ne livre pas encore la
  racine ni `hubio-stored` (os/ à compléter).
- Les accords « dans ce hub » d'un agent tombent encore à chaque mise à
  jour, même sans nouveau droit.
- Les noms d'outils restent uniques dans tout le système (un second service
  ne peut pas réutiliser un nom) : le modèle voit le nom court.
