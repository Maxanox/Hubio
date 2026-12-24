# Journal du laboratoire

La branche `claude/hubio-lab` est une expérience : pendant 24 heures, du
23 décembre 2026 au soir au 24 décembre vers 21 h 50, Claude y fait avancer
Hubio seul, pour en faire un système qu'on a envie d'utiliser tous les jours.
Rien n'en part vers `main` sans que Maxence le décide.

## L'essayer

```bash
git fetch
git switch claude/hubio-lab
cargo dev demo --model gemini
```

Sans `--model`, la démo garde le modèle déjà choisi. La première fois est
longue : deux morceaux de Servo (`third_party/servo-net` et
`third_party/servo-layout`) ont changé et se recompilent. Il faut Rust 1.92 ou plus récent (`rustup update` sinon). Les
données de la démo restent où elles étaient ; revenir à `main` ne perd rien,
mais `main` ignore ce qu'il ne connaît pas (l'agenda, les blocs `agenda` et
`web` d'un hub rangé à la main).

À essayer d'abord :

- <kbd>Ctrl</kbd>+<kbd>Espace</kbd>, puis `18% of 240`, `call mum tomorrow at 5pm`,
  `light theme`, ou quelques lettres du nom d'un fichier ;
- <kbd>Ctrl</kbd>+<kbd>T</kbd> pour ouvrir une page, puis <kbd>Ctrl</kbd>+<kbd>F</kbd>,
  <kbd>Ctrl</kbd>+<kbd>+</kbd>, un clic du milieu sur un lien, un téléchargement ;
- <kbd>Ctrl</kbd>+<kbd>Maj</kbd>+<kbd>D</kbd> dans une app ou une page, puis aller ailleurs ;
- <kbd>Ctrl</kbd>+<kbd>Maj</kbd>+<kbd>V</kbd> pour recoller une copie d'avant ;
- <kbd>F9</kbd> sur un article ;
- un hub avec un PDF dedans ; Files ; Agenda ; l'icône tout à droite de la barre.

## Fait

### Un hub montre ce qu'il contient

![La vue d'ensemble d'un hub, avec un PDF dessiné, l'agenda et les pages Web du hub](hub.webp)

La vue d'ensemble était presque vide. Elle a maintenant un en-tête (nom et
description, qu'un clic réécrit), l'agenda du hub avec une ligne pour y
ajouter quelque chose, et ses pages Web. Un PDF et une image se montrent tels
quels, dans leur bloc et dans leur onglet. Les cartes de la page Hubs disent
ce que chaque hub contient et ce qui y est prévu.

### Hubio s'ouvre par-dessus ce qu'on fait

![La recherche de Hubio par-dessus une page Web assombrie](over.webp)

Hubio, Settings, Pulse et les menus de la barre cachaient l'app ou la page
devant. Ils passent maintenant par-dessus ; l'app reste là, assombrie, et
retrouve le clavier à la fermeture. La recherche calcule, convertit, note
dans l'agenda, change le thème et mène à toutes les pages.

### Deux choses côte à côte

![Un doc à gauche, un tableur à droite](beside.webp)

<kbd>Ctrl</kbd>+<kbd>Maj</kbd>+<kbd>D</kbd> met l'app ou la page devant à droite
de l'écran, et elle y reste pendant qu'on change d'endroit à gauche. Le même
raccourci échange les deux, ou rend tout l'écran à celle de droite. Une page
en visite peut rester à droite aussi. Les pages de Hubio, Docs et Tables se
resserrent quand il reste peu de place ([côte à côte](../cote-a-cote.md)).

### Le Web, comme on en a l'habitude

![Chercher un mot dans une page](find.webp)

Listes déroulantes, messages, clic droit, envoi de fichiers, mots de passe,
nouveaux onglets : Servo laisse tout cela à Hubio, qui ne le faisait pas.
Aussi : téléchargements vers Files, recherche dans la page, taille par site,
icônes des sites, onglet fermé qu'on rouvre, thème sombre, pages d'erreur
lisibles.

![Le même article, seul, avec un mot cherché dedans](reader.webp)

<kbd>F9</kbd> (ou le livre dans la barre) ne garde que l'article d'une page :
plus de pubs, de menus ni de colonnes, dans les couleurs de Hubio. La page
revient telle quelle à la deuxième pression. Essayé sur une page piégée du
labo, sur GitHub et sur le blog de Node.js.

### De vrais sites, affichés comme ailleurs

![GitLab et Hex, dans Hubio](sites.webp)

Ouvrir de vrais sites a montré des manques du moteur, corrigés un par un :

- les icônes SVG étaient noires, absentes ou en carrés pleins ;
- toute liste numérotée affichait « 0. », comme les lignes d'un morceau de code ;
- les textes trop longs étaient coupés en pleine lettre, dans Hubio aussi ;
- un panneau vide couvrait GitLab, faute de `:has()` ;
- hex.pm sortait sans aucun style (politique de sécurité mal suivie) ;
- boutons et champs avaient l'air d'un autre âge.

YouTube, Twitch, GitLab, Node.js, PyPI, crates.io, RubyGems, Packagist, pub.dev
et Hackage ont été regardés après cela. GitHub n'a pas pu l'être : le réseau de
l'essai bloque l'hôte de ses styles.

Un certificat invalide ne montre plus un cadenas vert : la page le dit, et si
l'on continue, la pastille reste « Not secure ».

### Agenda et Files

![L'agenda, avec deux calendriers venus d'ailleurs](agenda.webp)

L'agenda est nouveau : choses à faire, rendez-vous, rappels dans la barre, et
routines (« tous les matins, dis-moi… ») que Hubio exécute à l'heure. On
écrit « Lunch with Sam on Friday at noon », il comprend.

Tes calendriers existants (Google, Apple, Outlook, ou un fichier `.ics`) s'y
ajoutent, chacun avec sa couleur : dans la liste, le mois, le Home, Super+K et
les rappels. Hubio les lit sans jamais y écrire, et sait répondre à « quelles
réunions demain ? » ([agenda](../agenda.md)).

![Files](files.webp)

Files aussi est nouveau : parcourir, prévisualiser, renommer, déplacer,
corbeille, tout s'annule. Les PDF, Word, PowerPoint et LibreOffice sont lus,
trouvés par leur contenu et affichés.

### Docs : écrire comme sur une feuille

On clique dans le texte et on écrit. Entrée passe à la ligne suivante, les
flèches vont d'une ligne à l'autre, `# `, `- `, `1. `, `[] ` ou `> ` donnent un
titre, une liste, une case ou une citation, et `/` montre le reste (tableau,
code, formule). Tout s'enregistre seul. Avant, chaque bloc s'ouvrait un par un
dans un petit champ qui montrait ses signes Markdown.

![Écrire dans Docs](docs.webp)

- Si un agent change le passage que tu écris, rien n'est écrasé : les deux
  textes sont montrés, et tu choisis.
- L'historique compte quelques minutes d'écriture comme une seule version.
- L'italique se voit enfin, dans tout l'OS : sa police manquait.

### Et partout

- Les réponses s'affichent pendant qu'elles s'écrivent, et plusieurs threads
  avancent en même temps, même avec le même agent.
- Thème clair, sombre ou selon l'heure ; couleur d'accent.
- `note` suivi d'une phrase dans la recherche : elle est gardée dans le doc
  Quick notes, sous son jour.
- Le menu du logo (« Go anywhere ») mène aussi aux pages de Settings, et ferme
  la page en visite quand on va ailleurs.
- Le Store propose « Open » dès qu'une app est installée.
- Un agent connecté par MCP (Claude Code, Claude Desktop) voit aussi l'agenda.
- Un historique du presse-papiers, en mémoire seulement. Au même endroit
  (`Ctrl+Maj+V`), un emoji se trouve par son nom, en français ou en anglais :
  « fusée », Entrée, et il est écrit là où l'on était.
- `Ctrl+Z` et `Ctrl+Y` dans tous les champs de texte : Servo n'en a pas.
- Une longue demande tapée dans la recherche va à Hubio avec Entrée ; après un
  accord donné dans la barre, le clavier revient à l'app.
- La façon de montrer les dossiers et la place du partage de l'écran sont
  gardées d'un démarrage à l'autre : elles étaient perdues à chaque fois.
- Le menu de l'ordinateur : son, luminosité, Wi-Fi, ce qui occupe la machine,
  veille et arrêt.
- Un premier démarrage qui demande la clé d'un modèle là où elle manque.
- « Fais-moi une app » : l'app suit le style de Hubio, s'ouvre depuis le chat,
  et si elle échoue, elle le dit et se fait réparer.
- Un brief du Home qui parle d'accords déjà donnés s'efface.

![Le même hub en clair](hub-light.webp)

## Choisi en route

- **Un seul calque par-dessus tout.** Tout ce que Hubio pose sur une app passe
  par le même chemin (`popup` du shell) : un seul comportement pour les clics,
  le clavier et l'assombrissement.
- **Rien de l'extérieur n'entre sans étiquette.** Un fichier téléchargé reste
  marqué comme venu de dehors, même renommé ou déplacé.
- **Les documents sont lus à part**, par du code Rust sans `unsafe`, dans un
  processus à lui : un PDF piégé n'atteint ni l'interface ni le cœur.
- **Le basculeur du bas de la page Hubs est parti** : les apps ouvertes sont
  dans le menu du logo, sur toutes les pages.

- **Porter deux morceaux de Servo plutôt qu'attendre.** `servo-net` l'était
  déjà ; `servo-layout` s'y ajoute (2,4 Mo de source). Chaque changement est
  noté dans leur `HUBIO.md`, à proposer à Servo ou à retirer à la mise à jour
  suivante. C'est le prix d'un Web qu'on peut utiliser tous les jours.
- **Un morceau de politique de sécurité assoupli.** Pour hex.pm, une feuille de
  style du site lui-même est acceptée même si Servo a perdu son `nonce` ; celles
  d'ailleurs restent refusées.
- **Les invitations sont écrites par d'autres.** Hubio n'en voit d'abord que
  le nombre ; quand il les lit, sa demande est marquée comme ayant lu du
  contenu non fiable, et avec un modèle dans le nuage il redemande l'accord.

## Pas encore, ou pas prouvé

- Les adresses iCal sont essayées contre un faux service Web, pas contre un
  vrai compte Google, Apple ou Outlook ; les fichiers `.ics`, oui.
- Avec une clé Claude ou OpenAI (arrivées de `main`), la réponse s'affiche
  maintenant en direct, essayé contre de faux services : sans vraie clé, rien
  ne prouve que les vrais répondent pareil.

- Vidéo et musique dans les pages : Servo ne sait pas les lire en continu.
- Une connexion par fenêtre surgissante (« Se connecter avec… ») peut échouer.
- Son, luminosité, Wi-Fi et arrêt : écrits et testés sans matériel. Le
  conteneur n'en a pas ; à essayer sur une vraie machine.
- L'essai se fait avec Gemini 3.5 Flash-Lite ; un autre modèle peut se
  comporter autrement.
