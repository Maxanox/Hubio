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

Sans `--model`, la démo garde le modèle déjà choisi. **La première fois est
longue** (9 à 18 minutes sur 4 cœurs ici) : le moteur est maintenant compilé avec
optimisation, et deux morceaux de Servo (`third_party/servo-net` et
`third_party/servo-layout`) ont changé. Ensuite, une minute environ. Il faut Rust 1.92 ou plus récent (`rustup update` sinon). Les
données de la démo restent où elles étaient ; revenir à `main` ne perd rien,
mais `main` ignore ce qu'il ne connaît pas (l'agenda, les blocs `agenda` et
`web` d'un hub rangé à la main).

À essayer d'abord :

- un hub à toi, avec une liste à cocher et un tableau : ouvre-le, attends
  quelques secondes, coche une case ;
- <kbd>Ctrl</kbd>+<kbd>Espace</kbd>, puis `18% of 240`, `call mum tomorrow at 5pm`,
  `light theme`, `timer 10 min tea`, ou quelques lettres du nom d'un fichier ;
- <kbd>Ctrl</kbd>+<kbd>T</kbd> pour ouvrir une page, puis <kbd>Ctrl</kbd>+<kbd>F</kbd>,
  <kbd>Ctrl</kbd>+<kbd>+</kbd>, un clic du milieu sur un lien, un téléchargement ;
- <kbd>Ctrl</kbd>+<kbd>Maj</kbd>+<kbd>D</kbd> dans une app ou une page, puis aller ailleurs ;
- <kbd>Ctrl</kbd>+<kbd>Maj</kbd>+<kbd>V</kbd> pour recoller une copie d'avant ;
- <kbd>Impr. écran</kbd> ou <kbd>Ctrl</kbd>+<kbd>Maj</kbd>+<kbd>S</kbd>, un cadre à la souris,
  puis « Ask Hubio » et une question ;
- un tableur dans Tables : taper vite, tirer la poignée d'une case, figer un volet ;
- <kbd>F9</kbd> sur un article ;
- un hub avec un PDF dedans ; Files ; Agenda ; l'icône tout à droite de la barre.

## Fait

### Une vue d'ensemble que Hubio compose

![Le hub d'un site à faire pour un café, composé par Hubio](overview.webp)

C'est le plus gros travail du 24 décembre, après ton retour. La page d'un hub
ne liste plus ce qu'il contient : elle dit ce qui compte maintenant.

- Le système lit les docs et les tableaux, sans modèle : ce qui est en retard,
  ce qui est promis et pour quand, le budget dépassé, qui n'a pas répondu, les
  devis face au budget, un poids ou des kilomètres suivis au fil des jours.
- Hubio écrit une phrase (la situation, puis quoi faire d'abord), met devant ce
  qui sert et laisse le reste de côté. Plus de tableau vide ni de `hubio.toml`.
- Il dessine ses propres widgets, les regarde avant de les montrer et les
  corrige s'il le faut. Chaque hub a ses couleurs.
- Les chiffres sont vivants : coche une case, la phrase suit.
- Tu gardes la main : annuler, masquer une tuile, tout ranger toi-même.

Quatre hubs que je n'avais pas prévus, pour vérifier que ça ne marche pas que
sur mes exemples : une recherche d'emploi, un chiot, des factures, une cuisine.

![Quatre hubs différents, composés par Gemini Flash-Lite](four-hubs.webp)

Puis quatre autres, en français : un bébé, une voiture, des études, une chorale.
Une cotisation « En attente » dont l'échéance est passée est dite en retard,
même si personne ne l'a écrit dans le tableau.

![Un bébé, une voiture, des études de droit et une chorale](four-hubs-fr.webp)

Ce qui a mal marché en route, et qui est corrigé : tous les widgets étaient
roses (le modèle copiait l'exemple), une facture envoyée passait pour une
question sans réponse, un widget répétait la tuile d'à côté. Une relecture
indépendante a trouvé onze autres défauts, dont « payé en retard » compté comme
en retard. En détail : [overview.md](../overview.md).

### Claude, connecté, compose aussi

![Le hub d'un bébé, composé en français par un agent connecté par MCP](claude-hub.webp)

Un agent que tu connectes (Settings › Connected agents, « Full control ») compose
la page d'un hub comme Hubio : la phrase, l'ordre des tuiles, jusqu'à trois
widgets. La page dit qui l'a écrite et tout s'annule. Hubio réécrit la phrase
quand le hub change, et garde les widgets que tu as demandés. Essayé en vrai : je
me suis connecté à la démo par MCP et j'ai composé cette page.

![Les réglages d'un agent connecté, tout ouvert](agents-tout-ouvert.webp)

« Open everything » lui donne tout ce que Hubio sait faire : Home, mémoire,
profil, threads, timeline, apparence. Essayé aussi : une routine écrite (elle
attend ton accord), puis un thread lancé et sa réponse lue, dans le même travail.
Une routine écrite par un agent connecté tourne pour lui, donc sans ta mémoire ni
ton profil : une relecture indépendante a montré que ce n'était pas encore le cas,
et c'est corrigé.

### Un Home qui part de tes hubs

![Le Home, avec le brief, les deux semaines qui viennent et les hubs](home-francais.webp)

Le brief commence par ce qui est en retard, où que ce soit, puis par ce qui
approche. Il montre les deux semaines qui viennent, et les cartes de hubs disent
quoi faire dans chacun. Il est écrit dans ta langue : Settings › Profile ›
Language (« fr »), et les hubs suivent. Un widget demandé à Hubio s'y pose aussi :

![Un widget de respiration, dessiné par Hubio à la demande](widget-breathe.webp)

Rien n'annonce plus que le Home a bougé : c'est son principe. La place va à
« Good evening, Maxence » et à une ligne que Hubio écrit pour ce moment (ce que
tu as fini aujourd'hui, les jours libres devant toi, une date). Si elle pourrait
être dite à n'importe qui, le système la renvoie une fois, puis s'en passe. Le
dernier changement se défait dans le menu « Arranged by Hubio ».

### Des apps sans encadrement

![Tables : une seule barre, et le nom du tableau dans le fil d'Ariane](tables-now.webp)

Le haut des apps prenait trop de place. Le nom et le menu sont passés dans la
barre du système, la liste se replie, et il reste une rangée d'outils. Pareil
dans Docs, Files et Agenda.

### Venu de `main`, et repris ici

![Map, tout ce que Hubio connaît](map.webp)

Tout `main` est dans cette branche jusqu'à la PR 225 : Map, listes de tâches,
style des widgets, icônes Phosphor, agents connectés, profil et formulaires Web,
avec la proposition sous le champ, juste aussi quand la page est agrandie.
Je me suis connecté à l'OS par ses propres agents connectés pour tenir un vrai
hub de bout en bout.

![Un champ d'un site, et ce que ton profil y propose](field-popup.webp)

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

![Un doc avec des liens et son plan dans la marge](docs-links.webp)

![Une image dans un doc](docs-picture.webp)

- **Les liens s'ouvrent.** Avant, un clic sur un lien d'un doc ne faisait rien.
  Une page s'ouvre en visite par-dessus, un autre doc s'ouvre à sa place, un
  tableau dans Tables. Une adresse collée telle quelle devient un lien.
- **`[[` relie deux docs** : on tape le début du nom, Entrée. Sous un doc,
  « Linked from » dit lesquels y renvoient.
- **Des images** : on colle une capture, ou `/picture` et on choisit un fichier.
  Elles se voient aussi dans l'aperçu de Files et dans un hub. Un clic puis
  Suppr l'enlève du doc (le fichier reste).
- **« Word file »** fait un `.docx` du doc, avec ses images, ses listes et ses
  tableaux, pour l'envoyer à quelqu'un. On peut aussi le demander à Hubio.
  Vérifié avec LibreOffice, pas avec Word lui-même.

![Le même doc en fichier Word](word-file.webp)

- Un long doc montre son plan dans la marge ; un clic y mène.
- Les docs changés en dernier sont en haut de la liste. Et un agent qui
  remplace un mot par un autre de même longueur se voit tout de suite : avant,
  l'app ne regardait que la taille du fichier.
- Si un agent change le passage que tu écris, rien n'est écrasé : les deux
  textes sont montrés, et tu choisis.
- L'historique compte quelques minutes d'écriture comme une seule version.
- L'italique se voit enfin, dans tout l'OS : sa police manquait.

### Tables : un vrai tableur

![Un budget dans Tables](tables.webp)

On tape au clavier sans rien perdre, on tire la poignée d'une case pour
recopier ou continuer une suite, et un double-clic la remplit jusqu'en bas. Une
colonne que personne n'a réglée prend la largeur de ses mots.
`=` propose les fonctions avec leurs arguments. Une feuille de 3 000 lignes et 31 colonnes
s'ouvre : seules les lignes à l'écran sont dessinées. Les volets figés, le
CSV et le thème sombre suivent, et annuler remet chaque valeur telle qu'elle
était (« 02139 » reste un texte, une date reste une date).

- Une case vide mais mise en forme affichait 0 dans les fichiers écrits par
  certains programmes : elle est vide.

### Montrer quelque chose à Hubio

![Une partie de l'écran choisie](capture.webp)

<kbd>Impr. écran</kbd>, <kbd>Ctrl+Maj+S</kbd> ou <kbd>Super+Maj+S</kbd> (comme sous
Windows) fige l'écran ; on tire un cadre, puis on copie, on range dans
`Pictures/Screenshots`, ou on demande à Hubio. Hubio et ses agents **voient**
maintenant les images : une capture, une photo, un ticket.

![Hubio répond sur la capture](ask-capture.webp)

Essayé avec Gemini Flash-Lite : il a lu le tableau et fait la bonne somme, mais
sur une question plus longue il s'est repris au milieu de sa réponse. Un
modèle plus fort fera mieux.

- « Montre-moi la photo de… » : Hubio répond par la photo elle-même, pas par
  son nom. Un clic l'ouvre.

![Hubio montre une photo](show-picture.webp)

- Des graphiques : on choisit des cases, le bouton de la barre les dessine à
  côté (colonnes, barres, lignes, parts), et le dessin suit les cellules.

![Un graphique dans Tables](chart.webp)

### La journée d'un coup d'œil

![Home en sombre, avec la journée dessinée](home-day.webp)

Le bloc Today de Home dessine la journée de gauche à droite : ce qui est prévu,
ce qui tombe en même temps, ce qui est libre, et un trait pour l'heure qu'il
est. Un clic ouvre la chose dans Agenda, où la même journée est dessinée en
haut de la page.

### Des réponses qu'on regarde

![Une réponse de Hubio avec un graphique](answer-chart.webp)

« Montre-moi la part de chaque chose » : Hubio dessine un graphique dans sa
réponse, avec le même dessin que Tables. Il ne donne que des nombres et des
noms ; la forme, les couleurs et la bulle au survol sont celles de l'OS.

![Une question sur la page en visite](visit-ask.webp)

Une question tapée dans la recherche pendant qu'on visite une page Web porte
sur cette page : une pastille le dit, et une croix l'enlève. Rien n'est gardé
de la page une fois qu'on l'a quittée.

### Et partout

- Home ne laisse plus de trou : un bloc sans voisin prend la place, et tout se
  replie dans une petite fenêtre.
- Un agent qui nomme un hub inventé se l'entend dire tout de suite, au lieu de
  te demander un accord pour rien ; et une demande d'accord nomme le hub.
- « Ajoute la gym demain à 11 h 30 » : si l'heure est prise, Hubio le dit et
  propose un autre moment, calendriers reliés compris.
- Avec un calendrier relié, chaque question sur la journée redemandait
  l'accord pour le modèle du nuage. « Never ask » règle la question pour de
  bon ; Settings › Safety revient en arrière.
- Une demande d'accord sur l'agenda dit ce qui change (« Add Prepare the slides
  on Thu 24 Dec, 15:30? »), et Pulse ne coupe plus le nom de la chose.
- Dans la conversation d'un hub, « rappelle-moi de vérifier les vols » se range
  dans l'agenda du hub ; « rappelle-moi d'acheter du lait », non. Et un hub
  montre ses fichiers avec leur vraie icône, les derniers ajoutés d'abord.
- Dans Files, « Recent » montre les derniers fichiers changés, par toi
  ou par un agent, où qu'ils soient, et « Show in its folder » mène au vrai.
- Un fichier que Hubio nomme dans sa réponse s'ouvre d'un clic.
- Dans la recherche, ce qui porte le nom tapé passe avant ce qui contient juste
  le mot : « dark », Entrée, et le thème change.
- « Go anywhere » accepte une adresse : la page s'ouvre en visite.

- Un minuteur depuis la recherche : `timer 8 min pasta`. La barre compte, dit
  « time's up », sonne, et propose cinq minutes de plus. Les rappels sonnent
  aussi (Settings › Pulse). Je n'ai pas pu l'entendre ici : pas de carte son.
- Un premier démarrage moins vide : Docs s'ouvre sur son doc d'accueil, Tables
  propose quatre tableaux tout prêts, Hubs quatre idées de hubs.
- Toute la démo est plus rapide : le moteur était compilé sans optimisation.
- `Ctrl+W` ferme ce qui est devant, et seulement cela.
- Le panneau de la barre ne reste plus coincé derrière une app qui s'ouvre.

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

### Ce qui attend ta réponse, au même endroit

- **La cloche montre ce qui attend.** Elle comptait les demandes mais ne menait
  nulle part quand elles venaient du chat. Un clic les montre maintenant toutes,
  avec Allow, Deny et View, même par-dessus une app ou un site. View ouvre la
  bonne conversation, à la hauteur de la demande et plus à la fin.
- **Chaque chose a la même icône partout** : dans la recherche, les pastilles
  des réponses et les menus de la barre. Une photo y a sa miniature.
- **Le thème clair a été revu page par page** : Home, Agenda, Files, Hubs,
  Store, Docs, Tables, réglages, menus et pages Web.

![Ce qui attend, sous la cloche](waiting.webp)

### Une demande, un accord, tout est prêt

![Une seule demande : le hub, la liste, le budget et la date](one-request.webp)

Une phrase suffit : Hubio fait le hub, la liste, le budget, et met la date dans
l'agenda du hub. Il ne demande qu'un accord, pour le hub, là où il en demandait
un à chaque étape. Essayé aussi avec un voyage, un mariage et les repas de la
semaine.

![Le hub du déménagement : on coche la liste sans ouvrir le doc](one-hub.webp)

- Les cases d'une liste se cochent là où le doc est montré (dans son hub, dans
  Files), et le doc est à jour partout.
- Un tableau montre ses premières cellules dans son hub et dans Files, au lieu
  d'une icône et d'une taille.
- Un tableau fait par un agent a des colonnes assez larges et ses titres en
  gras, dans Hubio comme dans Excel.
- Un thread lancé hors d'un hub puis mis dedans y amène les docs et les
  tableaux qu'il a écrits, et la carte les nomme.

![L'accord dit quel document le modèle du nuage va lire](approval.webp)

- Les accords parlent clair : « Let the cloud model read Planning de repas »
  remplace « Send this task to the cloud model ».
- Une modification qui ne peut pas se faire est refusée à l'agent tout de
  suite, sans te déranger pour rien.
- Un agent ne peut plus poser une date déjà passée, et une chose de plusieurs
  jours se montre sur tous ses jours.

![Ce qu'un agent a changé dans un doc, à garder ou à défaire](docs-review.webp)

- Dans la recherche, les mots se tapent dans l'ordre qu'on veut (« lyon
  budget »), et ce qui les a tous passe devant.
- Un thread fini se voit dans la liste des threads, à droite du Home : il ne prend
  plus la place de la phrase qui dit ce qui est en retard.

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

- **Corriger nous-mêmes le moteur Web plutôt qu'attendre.** Servo est le moteur
  qui dessine tout Hubio : l'interface, les apps et les sites. Il lui manquait
  des choses qui se voient tous les jours (listes numérotées qui affichaient
  « 0. », texte coupé net au lieu de finir par « … », icônes de la mauvaise
  couleur). Deux morceaux de son code sont donc copiés dans le dépôt et modifiés :
  `servo-net`, qui charge les pages (il l'était déjà avant cette branche), et
  `servo-layout`, qui les met en page (ajouté ici). Le prix : à chaque nouvelle
  version de Servo, reporter ces corrections, ou les retirer si Servo les a
  faites. Chacune est notée dans le `HUBIO.md` du morceau concerné. Rien n'a été
  envoyé à Servo.
- **Un morceau de politique de sécurité assoupli.** Pour hex.pm, une feuille de
  style du site lui-même est acceptée même si Servo a perdu son `nonce` ; celles
  d'ailleurs restent refusées.
- **Une capture d'écran n'est pas sûre d'office.** Elle peut montrer une page
  ou un message écrits par d'autres, avec une consigne cachée dedans. Elle est
  donc marquée comme venue de dehors, et l'envoyer à un modèle du nuage
  demande deux accords : le contenu privé, puis le contenu non sûr.
- **Un agent ne voit que l'image qu'il a ouverte.** Si le fichier change
  ensuite, elle ne part plus : il doit la rouvrir, et ses droits sont revus.
- **Une première compilation plus longue, contre une démo rapide tous les
  jours.** Le profil de développement optimise les dépendances seulement.
- **Les invitations sont écrites par d'autres.** Hubio n'en voit d'abord que
  le nombre ; quand il les lit, sa demande est marquée comme ayant lu du
  contenu non fiable, et avec un modèle dans le nuage il redemande l'accord.

- **Un nouveau doc ne demande plus d'accord** dans `Documents/Docs` et
  `Documents/Tables` : rien n'est écrasé et tout s'annule. Le thread peut aussi
  continuer ce qu'il vient d'écrire, tant que personne d'autre n'y a touché.
  Settings › Safety remet la question (« Write new docs and tables »).
- **Un oui au modèle du cloud vaut pour la suite de la conversation**, pour les
  mêmes fichiers seulement et pendant une heure. Avant, chaque nouveau message
  redemandait pour la même liste. Un autre fichier, une recherche, un contenu
  écrit par d'autres ou un non : la question revient. Jamais en Strict.
  Le thread que Hubio lance alors, et ce qu'il rapporte, suivent la même règle.
  Faire cocher une ligne d'une liste demandait quatre accords ; il en reste un,
  celui de la modification.
- **Demander depuis un hub n'oblige plus à approuver un thread dans ce hub** :
  il y naissait déjà sans question quand le modèle ne nommait pas le hub.
- **Changer un doc à toi demande toujours**, même si tu viens de le demander :
  c'est le prochain réglage à discuter, car ce changement s'annule aussi.

## Pas encore, ou pas prouvé

- La vue d'ensemble n'a été essayée qu'avec Gemini Flash-Lite. La correction
  d'un widget raté marche, vérifiée avec un modèle dont j'écrivais les réponses ;
  Gemini n'en a pas encore raté un devant moi.
- La clé gratuite permet 15 demandes par minute et 500 par jour. Au-delà, la
  page reste celle du système, sans la phrase de Hubio.
- Les graphiques de Tables ne sont pas gardés dans le fichier Excel.
- Les adresses iCal sont essayées contre un faux service Web, pas contre un
  vrai compte Google, Apple ou Outlook ; les fichiers `.ics`, oui.
- Avec une clé Claude ou OpenAI (arrivées de `main`), la réponse s'affiche
  maintenant en direct, essayé contre de faux services : sans vraie clé, rien
  ne prouve que les vrais répondent pareil.
- Les images ne sont vues que par les modèles qui le peuvent : Gemini, Claude,
  OpenAI, et ceux-là par OpenRouter. Avec Mistral, un service compatible ou un
  modèle local, l'agent dit qu'il ne la voit pas. Seul Gemini a été essayé.
- Une capture prise devant une app Linux montre Hubio, pas cette app.
- Vidéo et musique dans les pages : Servo ne sait pas les lire en continu.
- Une connexion par fenêtre surgissante (« Se connecter avec… ») peut échouer.
- Son, luminosité, Wi-Fi et arrêt : écrits et testés sans matériel. Le
  conteneur n'en a pas ; à essayer sur une vraie machine.
- L'essai se fait avec Gemini Flash-Lite ; un autre modèle peut se
  comporter autrement.
