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
2. Archive `.hubio`, vérification TUF dans le cœur, `hubio-stored`, page
   Store (registre seulement), mises à jour avec délai, retour arrière,
   retraits.
3. Paquets app + agents : `[bundle]`, `@data`, optionnels en liste fermée,
   écran d'approbation groupé.
4. Flatpak : essai réel de Spotify sur le compositeur, puis Flathub dans le
   Store, apps invitées, MPRIS dans la barre, backend de portails.
5. Côté serveur : publication, délégations par éditeur, relecture,
   vérification des domaines.

## Reste ouvert

- Pas de migration : un agent ou une app générée qui déclarait
  `tool:<outil>:invoke` (nom seul) ne voit plus l'outil ; le cœur le signale
  au démarrage. Il faut réécrire le droit avec l'id du composant.
- Un changement d'instructions (`AGENTS.md`) sans nouveau droit passe sans
  accord ; le délai et la relecture du registre (étape 2) le couvriront.
- Les accords « dans ce hub » d'un agent tombent encore à chaque mise à
  jour, même sans nouveau droit.
- Les noms d'outils restent uniques dans tout le système (un second service
  ne peut pas réutiliser un nom) : le modèle voit le nom court.
