# L'accueil de Hubio

> Depuis décembre 2026, la page d'ouverture est **Home** ([home.md](home.md)) ;
> les hubs ont leur onglet (`#/hubs`). Ce qui suit décrit la page Hubs.

L'accueil est la page que le shell affiche au démarrage (`hubio://ui/`). On y
est accueilli par **Hubio, l'agent natif du système**, à qui l'on parle. Il
confie le travail à d'autres agents, chacun dans un **thread**, et l'accueil
range ces threads par état. On y revient avec <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>H</kbd>.

![L'accueil rendu par Servo : Hubio, sa réponse, et un thread qui attend un accord](img/accueil-hubio-servo-2026-12-10.webp)

## Ce qu'il contient

| Zone | Rôle |
|---|---|
| Barre système | Marque et les deux pages d'entrée (**Hubs**, **Apps**), date et heure, threads en cours (mène à la page Activité), demandes d'approbation (en jaune s'il y en a, mène aux threads), réseau, batterie |
| Hubio | L'accueil de l'agent natif, les trois derniers échanges faits hors de tout hub (ta demande, sa réponse, les threads qu'il a lancés) et le champ « Demande quelque chose à Hubio… ». Dessous, les agents à qui il peut confier une tâche, et le lien « Gérer les agents » |
| Tes hubs | Une carte par hub (un voyage, un projet) : ce qu'il contient, ce qui y tourne, ses accords en attente (en ambre). Un clic ouvre sa page, « Nouveau » en crée un. Voir [hubs.md](hubs.md#la-page-dun-hub) |
| Apps | Plus sur l'accueil depuis l'étape 3 des hubs : la barre système mène à la page **Apps** (`/apps`), une galerie d'icônes ; une app s'y ouvre seule, en plein écran (`/app?id=…`). « à approuver » y marque une app générée dont les droits attendent ton accord (un clic ouvre le panneau de ses droits, voir [apps-generees.md](apps-generees.md)). Voir [hubs.md](hubs.md#la-page-apps-et-lapp-seule) |
| Threads | Les tâches menées par les agents, par état : **T'attendent** (un accord ou du budget, avec « Autoriser » sur place), **En cours**, **Inactifs** (en pause), **Résolus** (les cinq derniers). Un clic ouvre le fil du thread |
| Fil d'un thread | Panneau par-dessus l'accueil : ce que l'agent a fait, les accords qu'il attend (avec les étapes d'un plan), mettre en pause, arrêter, annuler ses écritures, et un champ pour y écrire (voir « Écrire dans un thread ») |
| Apps ouvertes | Dans le menu du logo (« Running »), sur toutes les pages. Voir [barre.md](barre.md) |

Les agents ne sont pas des apps : ils sont natifs, n'ont pas de fenêtre et
apparaissent comme les destinataires des threads. La page Activité
(`/agents`) garde le tableau de bord complet et le journal d'audit.

## Hubio, l'orchestrateur

Hubio est un agent déclaratif (`components/org.hubio.assistant`) qui détient
`task:*:delegate` et rien d'autre (aucun fichier). Quand on lui écrit,
l'accueil crée une tâche pour lui. Il appelle :

- `agents_list` : les agents à qui confier une tâche (ni lui-même, ni un autre
  orchestrateur) ;
- `task_delegate` (`agent`, `description`, `budget`) : crée une tâche fille,
  le thread, avec `parent` = sa tâche. L'agent choisi la reçoit comme toute
  tâche, avec ses propres droits ; ses actions sensibles demandent ton accord.

Ces deux outils sont calculés par le cœur (`broker.rs`), comme `plan_propose`.
Le thread est journalisé (`task_created` avec `parent`) et audité. Déléguer
est autorisé par défaut, une tâche non fiable ne délègue jamais. Voir la
décision 14 dans [decisions.md](decisions.md).

Dans la démo, le modèle simulé (`scripts/demo-model.toml`) sert à chaque
agent ses propres réponses (`for_tool`). Elles sont choisies d'après la
conversation (`step`, `when`), pas dans l'ordre : à « Salut » ou à une
question, Hubio répond sans lancer de thread ; à une demande de rangement
(« range », « trie », « téléchargements »…), il confie le travail au rangeur,
qui propose un plan à approuver. On peut refaire la démo autant de fois
qu'on veut sans relancer le modèle.

Les agents se gèrent depuis **Activité → Gérer les agents** : voir leurs
droits et leurs instructions, en créer, les modifier, les supprimer. Voir
[gerer-agents.md](gerer-agents.md). Apps, agents et services ensemble : [composants.md](composants.md).

### Ce que Hubio écrit

Ses réponses sont rendues en Markdown (`Reply.svelte`, svelte-streamdown).
Il peut y citer un objet de l'OS, qui devient une pastille cliquable :
`<Hub id="…">nom</Hub>`, `<App id="…">nom</App>`, `<Thread id={12}>titre</Thread>`.
La liste est fermée : toute autre balise reste du texte, un agent ne pose
pas d'interface de son cru. Ce qui porte un état ou une décision (liste de
tâches, question à choix) ne passe pas par le texte mais par un outil du
cœur (`todo_write`, `ask_user`).

### Ce que tu lui désignes : `@` pour les acteurs, `#` pour les contenus

Dans tout champ de saisie d'une conversation avec Hubio, deux signes ouvrent
un menu de ce qu'on peut désigner :

- `@` pour les acteurs : les threads (les plus récents d'abord) et les agents ;
- `#` pour les contenus : d'abord ce que la page ouverte contient (les docs,
  fichiers et apps du hub), puis les hubs, les apps, et les docs et fichiers
  de tout l'OS que le catalogue trouve pour ce qu'on a tapé (`os_search`).
  Un `#` suivi d'une espace (un titre Markdown) n'ouvre rien.

On filtre en tapant, on choisit avec les flèches et Entrée (ou d'un clic),
Échap ferme. À l'envoi, `@Nom` ou `#Nom` devient la même balise que celles
de Hubio (`<Hub id="…">`, `<App>`, `<Thread>`, `<Agent>`, `<File id="chemin">`),
affichée en pastille dans la demande : l'agent reçoit l'identifiant exact,
pas un nom à deviner (un chemin de doc qu'il peut passer à `doc_read`).
Une mention ne donne aucun droit. (`#lib/mentions.ts`, `#lib/objects.ts`,
`ObjectChip.svelte`, `RequestText.svelte`.) Hubio n'a pas encore de contacts : le jour
où il en a, ils entrent dans le menu de `@`. La sélection de l'app ouverte
envoyée avec la demande viendra ensuite.

### Répondre à un passage

Sélectionne un passage d'une conversation (Hubio, ou un thread) : un petit
champ « Write a reply » s'ouvre à côté (`SelectionReply.svelte`). Ta réponse
rejoint les autres au-dessus du champ (`ReplyChips.svelte`, une croix la
retire) et tout part avec le message suivant, seul ou avec du texte. On peut
taper tout de suite après avoir sélectionné ; Échap ferme ce champ, pas la
conversation.

- **Dans le message**, chaque passage est une citation Markdown (lignes
  `>`) suivie de sa réponse (`#lib/quotes.ts`). Une balise d'objet dans le
  passage est neutralisée ; au-delà de 1200 caractères, il est coupé.
- **Un passage cité garde ses étiquettes.** C'est le texte de l'agent, pas
  tes mots : l'interface donne au cœur les tâches citées (`create_task`,
  `quotes`), et la demande naît `private` ou `untrusted` comme elles. Sans
  cela, citer une réponse non fiable la rendrait à Hubio avec ta voix, alors
  que `hub_history` la retient. Le passage non fiable n'est pas non plus
  rappelé aux demandes suivantes (seulement ce que tu as écrit). Dans un
  thread, la suite a déjà les étiquettes du thread. Conséquence : en
  Balanced, une demande qui cite une réponse tirée du Web ne lance pas de
  thread (`untrusted.destructive`, [securite.md](securite.md)).
- **Servo** : `Range.getClientRects()` y rend des éléments entiers, et
  d'autres plus bas ; le champ se place donc d'après la souris. La sélection
  de la page disparaît quand un champ prend le focus : elle est remise.

### Les commandes (/)

Un message qui commence par `/` n'est pas envoyé à l'agent : c'est
l'interface qui agit (`#lib/commands.ts`, liste courte et fermée). Taper
`/` ouvre leur menu.

- `/clear` efface la conversation où l'on est (celle de l'accueil, ou celle
  du hub). Le cœur garde la marque (`clear_conversation`, réservée à
  l'utilisateur ; `conversation_marks` la relit) : les échanges d'avant ne
  sont plus affichés ni rappelés à Hubio (`hub_history`). Rien n'est
  supprimé : les tâches, leurs threads et le journal d'audit restent.
- `/stop` arrête la réponse en cours, comme le bouton carré qui remplace
  « envoyer » tant que Hubio travaille et que le champ est vide
  (`cancel_task` ; les threads déjà lancés continuent).

À côté du bouton d'envoi, un indicateur discret dit quel modèle est utilisé
en ce moment : celui de la dernière réponse (événement `model_used` du fil),
sinon celui que les réglages désignent. Il mène aux Réglages. Le chrono de la ligne d'activité
part de l'heure que le cœur donne à l'activité en cours (`ts_ms`), pas du
moment où la page s'affiche.

### Une demande à la fois, et jamais « en cours » pour rien

Un agent mène ses tâches une à la fois, dans l'ordre. Une demande envoyée
pendant que Hubio travaille est donc en file d'attente : la conversation le
dit (« En file d'attente », avec « Retirer »), au lieu d'afficher une seconde
activité. Une tâche qui attend quelqu'un (un accord, la réponse à une carte
de choix, du budget) ne retient pas la file : l'agent la laisse suspendue,
passe aux suivantes, et la reprend quand on lui a répondu.

Une boucle d'agent ne reste pas en attente sans que le cœur le sache. Quand
elle renonce (le modèle ne répond plus après ses réessais, le cœur refuse
l'appel, trop d'erreurs d'outils de suite), elle le dit : `fail_task` met la
tâche en échec avec la raison, que la conversation affiche, et l'agent passe
à la demande suivante. Un thread qui échoue réveille Hubio comme un thread
qui finit.

« Trop d'erreurs d'outils de suite » compte des tours, pas des appels : un
tour où aucun outil n'a tourné et où le cœur a refusé un appel d'emblée
(outil inventé par le modèle, comme `web_search`, outil absent de la tâche,
arguments invalides) compte une erreur ; un outil qui tourne remet le compte
à zéro ; trois de suite, la boucle renonce, et la raison nomme la dernière
erreur (« Last error: web_search: unknown tool… »). Ces appels refusés vont
tous au cœur, qui les garde au journal et à l'audit (`tool_rejected`) : le
fil les montre en étape « Failed », avec la raison. Avant, ils ne laissaient
aucune trace. Avant, la boucle attendait une reprise que rien ne déclenchait :
la demande restait « en cours » pour toujours et bloquait les suivantes.

### Une seule conversation, sur tout l'OS

La barre système et la conversation avec Hubio ne sont pas rendues par les
pages : la barre est montée une seule fois dans le layout
(`+layout.svelte`), et l'état commun vit dans `#lib/session.svelte.ts`
(heure, machine, tâches, accords, fils de Hubio ; un seul sondage du cœur).
Passer de Hubs à Apps ne recrée donc que la page sous la barre. La
conversation hors hub est la même partout : à l'accueil elle est dans la
page (les trois derniers échanges), dans la galerie des apps et dans une app
ouverte seule elle se déplie au-dessus de la barre d'intention dès qu'on y
met le curseur (`HubioConversation.svelte`, montée par le layout : elle
n'est pas recréée de la galerie à une app). Un clic ailleurs ou Échap la
replie. Le texte en cours de saisie est le même dans tous les champs de
Hubio, accueil compris (`session.draft`). Devant une app, elle se range en colonne à droite (un panneau
flottant passerait sous la vue de l'app). Un hub garde sa propre
conversation ([hubs.md](hubs.md)).

### Quand un thread réveille Hubio

Hubio rend la main dès qu'il a lancé un thread. Pour qu'il puisse te
prévenir de la suite, le cœur le **réveille** : il lui crée une tâche de
réveil (`wake` dans `list_tasks` : les threads, la raison, la profondeur),
que Hubio mène comme une demande.

- **C'est le cœur qui décide du réveil**, jamais le thread. Réveillent :
  un thread qui finit (avec son résultat) et un thread arrêté faute de
  budget. Ne réveillent pas : le lancement, les appels d'outils, la pause
  et la reprise, une demande d'accord (tu la vois déjà dans la liste des
  threads), un thread que tu as arrêté.
- **Hubio décide de parler ou de se taire.** S'il n'a rien d'utile à dire,
  il appelle `reply_skip` : sa tâche de réveil est marquée `silent` et la
  conversation ne la montre pas, une fois finie.
- La tâche de réveil a un petit budget (5 actions) et porte les étiquettes
  du thread : un résultat tiré d'un contenu non fiable garde ses règles.
  Un thread ne réveille qu'une fois par raison, et la chaîne des réveils
  s'arrête à la profondeur 2.

Dans la conversation, une réponse née d'un réveil n'a pas de bulle de
demande : au-dessus d'elle, un trait coudé et le titre du thread qui l'a
causée (`WakeNote.svelte`) ; au survol, la liste des threads avec leur
état. Sous une réponse, le trait coudé montre à l'inverse les threads
qu'elle a lancés.

Pas encore fait : regrouper en un seul réveil plusieurs threads qui
finissent presque en même temps (chacun réveille à son tour), et relancer
l'utilisateur pour un accord resté longtemps sans réponse.

### Écrire dans un thread

Le fil d'un thread a un champ en bas : « Write to this thread… ». Ce que tu
y écris va à l'agent du thread, qui reprend le travail avec ce message
(`write_to_thread`). Le cœur crée pour cela une **suite du thread** : une
tâche du même agent, qui `follows` le thread, avec le même parent (c'est
toujours un thread de Hubio), le même hub et les étiquettes du thread.
L'agent relit le thread avant ton message : la demande de départ, puis
chaque message et sa réponse (`hub_history` rend les échanges du thread).
Les listes ne montrent qu'un thread, avec l'état de son dernier tour
(`ui/src/lib/threads.ts`) ; le fil montre chaque message, puis ce que l'agent
en a fait.

**Un message qui vise un autre sujet** n'est pas traité par le thread :
l'agent appelle `thread_redirect` avec une ligne pour toi (« Ça concerne
l'accueil, pas ce rangement »), et le cœur réveille Hubio. Le réveil
contient ton message mot pour mot et la liste des threads de Hubio, mais
rien de ce que l'agent du thread a écrit ou lu : il ne porte donc pas ses
étiquettes. Hubio confie le message au thread qui convient
(`thread_forward`), en lance un (`task_delegate`) ou répond lui-même, puis
te dit en une phrase où il est allé. Tu n'as rien à répéter. Dans le fil
d'où le message est parti, une ligne coudée donne la phrase de l'agent et
le thread où Hubio l'a confié (`redirect_routed`) ; dans le thread qui le
reçoit, le message porte « Hubio passed this on from… ».

- `thread_redirect` n'est offert qu'à une suite écrite par l'utilisateur,
  sans capability ni action au budget. Après lui, l'agent ne peut plus que
  conclure.
- `threads_list` (lire) et `thread_forward` (même droit que de confier un
  thread neuf à l'agent du thread) sont des outils de Hubio. Il ne rend
  jamais un message au thread qui le lui a renvoyé.
- Une suite que tu as écrite ne réveille pas Hubio quand elle finit : tu lis
  la réponse dans le thread. Une suite confiée par Hubio le réveille, pour
  qu'il te prévienne.

Dans la démo (modèle simulé) : demande « Tidy up my downloads » puis « Make
a doc of my projects », et écris dans le thread de rangement « Also add the
hotel in Lisbon to my projects doc ».

## Toutes les apps dans le même moteur

Les apps tournent dans **le même moteur Web que l'accueil** : une WebView de
la même instance Servo par app, dans la même fenêtre (décision 17 dans
[decisions.md](decisions.md)). Ouvrir une app, c'est créer sa WebView ; le
shell l'affiche dans la zone centrale de l'accueil, sous la barre système, qui
reste visible. Un clic dans la barre ou
<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>H</kbd>
ramènent l'accueil ; <kbd>Alt</kbd>+<kbd>Tab</kbd> (ou
<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>N</kbd>) passe à l'app suivante ;
<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>W</kbd> ferme celle du premier plan. Une
app cachée reste ouverte et garde son état.

![Docs ouverte dans le shell, sous la barre système et au-dessus du basculeur](img/apps-moteur-unique-servo-2026-12-10.webp)

- **Une origine et un pont par app.** Chaque WebView a son propre délégué,
  qui porte son propre pont (`Bridge::app_bridge`) : le rôle d'une page est
  attaché à sa WebView, pas à l'adresse qu'elle demande. Une app ne voit que
  ses propres fichiers (`hubio://app/<son id>/…`), le thème, le SDK et ses
  outils : ni les méthodes du cœur, ni la session, ni les autres apps, même
  si elle navigue vers `hubio://ui/`. L'app « Bonjour Hubio » le vérifie en
  essayant d'appeler le cœur, et affiche « accès au cœur refusé, comme prévu ».
- **Un processus de contenu par app.** Servo tourne en mode multiprocessus :
  il relance `hubio-shell --content-process` pour chaque WebView. Le
  JavaScript d'une app ne tourne pas dans le processus du shell, et le
  plantage d'une app n'emporte pas les autres. `HUBIO_SERVO_SINGLE_PROCESS=1`
  revient à un seul processus (pour déboguer). Ces processus n'ont pas encore de bac à
  sable : ils protègent des plantages (une app qui plante est fermée, les
  autres continuent), pas d'un contenu malveillant.
- **Pas de Web tiers.** Toute requête hors `hubio://` (sauf les adresses
  locales `data:`, `blob:`, `about:`) reçoit un refus, et une page ne peut pas
  naviguer hors de son domaine : l'accueil reste dans `hubio://`, une app
  dans `hubio://app/<son id>/`.
- **Le dessin.** L'accueil peint dans un tampon de la taille de la fenêtre,
  les apps dans un tampon commun de la taille de leur zone (une WebView a
  toujours la taille de son tampon, et seule l'app du premier plan y est
  visible). Le shell recopie l'accueil puis l'app dans la fenêtre. La souris
  va à la page sous le pointeur, le clavier à l'app du premier plan.
- **Mémoire** (mesurée sous Xvfb, rendu logiciel, PSS de tous les processus
  du shell) :

  | | Accueil seul | + Docs | + Bonjour Hubio | + une app générée |
  |---|---|---|---|---|
  | Avant (un processus et une fenêtre par app) | 263 Mo | 433 Mo | 555 Mo | 654 Mo |
  | Moteur unique | 298 Mo | 407 Mo | 409 Mo | 439 Mo |

  La première app coûte encore environ 110 Mo (son tampon et le moteur de
  rendu des apps) ; les suivantes, 2 à 30 Mo.

Les fenêtres Wayland ne servent plus qu'aux futures apps Linux invitées :
le compositeur les gère, et elles s'ajoutent au basculeur. Quand le shell est
au premier plan, le compositeur lui laisse les raccourcis (Alt+Tab seulement
s'il n'y a pas d'app invitée). Pour mettre au point une app seule, dans sa
propre fenêtre :

```text
hubio-shell --engine servo --components components --app org.hubio.hello \
            --url hubio://app/org.hubio.hello/index.html
```

Une app parle au cœur par une seule porte, `hubio://api/<outil>` : les outils
de fichiers, dans la limite des capabilities de son `hubio.toml`, au nom de
l'app (méthode `app_tool`, écritures auditées). L'app de référence est
**Docs** (`org.hubio.docs`), des docs en Markdown dans `~/Documents/Docs`,
le dossier où l'agent « Résumés de dossier » écrit aussi. Voir
[ecrire-une-app.md](ecrire-une-app.md).

## `hubio://shell/…` : la session de l'accueil

Seul l'accueil peut appeler ces adresses (code : `crates/hubio-shell/src/session.rs`).

| Adresse | Réponse |
|---|---|
| `hubio://shell/system` | Nom de la machine, durée depuis le démarrage, réseau, batterie, présence du compositeur (lus dans `/proc` et `/sys`) |
| `hubio://shell/launch?id=<app>` | Ouvre l'app au premier plan, ou la ramène devant si elle est déjà ouverte (refusé pour un agent ou un service) ; renvoie sa vue. `&hub=<hub>` l'ouvre comme vue de ce hub (l'app doit avoir une table `[hub]`), `&open=<chemin>` sur une ressource seule ; une vue par adresse |
| `hubio://shell/windows` | L'accueil (id 0) et les apps ouvertes (avec leur `hub`, leur `open` et la boîte du contenu qu'elles déclarent, `content`), puis les fenêtres des apps Linux invitées (`guest: true`, id décalé de 2^40) |
| `hubio://shell/focus?id=<n>` | Met l'app au premier plan (0 : l'accueil) |
| `hubio://shell/close?id=<n>` | Ferme l'app |
| `hubio://shell/home` | Ramène l'accueil devant |
| `hubio://shell/viewport?x=&y=&w=&h=` | La zone où le shell affiche les apps, en pixels CSS de la page de l'accueil (l'accueil la redéclare quand la fenêtre change de taille) |

Les apps invitées passent par la socket de contrôle du compositeur (voir
[compositeur.md](compositeur.md#la-socket-de-contrôle)).

## Particularités de Servo 0.8

- `history.pushState` refuse de changer le chemin d'une URL `hubio://`
  (comme le veut la norme pour tout schéma autre que http(s) : seul le
  fragment peut changer). L'interface utilise donc le routeur par fragment de
  SvelteKit (`hubio://ui/#/apps`) : passer d'une page à l'autre ne recharge
  rien, et chaque page démarre sur les dernières données lues
  (`src/lib/memo.ts`). Avant, chaque passage (Hubs → Apps…) rechargeait toute
  l'interface : écran vide, code relu, données relues.
- Servo n'expose pas `IntersectionObserver` (préférence désactivée) : le
  routeur de SvelteKit plantait au démarrage sans prendre la main sur les
  liens. `src/app.html` en pose une version qui n'observe rien.
- `HUBIO_CONSOLE=1` affiche la console des pages (erreurs JS comprises) sur la
  sortie d'erreur du shell.
- Servo sélectionne le texte indicatif d'un champ vide qui a le focus : la
  sélection est rendue transparente tant que le champ est vide.
- Les icônes reçoivent leur couleur à la création (voir `servo-compat.ts`).

## Essayer

```bash
cargo dev demo compositor                 # modèle simulé : quelques demandes connues
cargo dev demo compositor --model gemma   # vrai modèle local (Gemma 4 E2B)
```

Avec `--model gemma`, `scripts/local-model.sh` lance `llama-server`
(celui du PATH, sinon la dernière version précompilée de llama.cpp,
téléchargée dans `~/.cache/hubio/llama.cpp`) avec Gemma 4 E2B en Q4_0
(environ 2,8 Go, téléchargé par llama-server la première fois). Journal :
`~/.local/state/hubio-demo/llama.log`. `HUBIO_GGUF` change de modèle (dépôt
Hugging Face `org/nom:quant` ou fichier `.gguf`), `LLAMA_ARGS` ajoute des
options (`-ngl 99` avec un GPU).

Le modèle simulé sait : répondre à une salutation, ranger les
téléchargements, créer l'agent d'exemple (« fais un agent qui raconte des
blagues ») puis lui confier « raconte une blague ».

Sous WSL2, la démo passe d'elle-même en rendu logiciel (`LIBGL_ALWAYS_SOFTWARE=1`). Hors du compositeur (shell
seul dans une fenêtre), le lanceur ouvre bien les apps, mais le basculeur est
masqué : il n'y a pas de fenêtres à gérer.

## Et ensuite

Prochaines étapes envisagées : rendre à Hubio le résultat de ses threads
(pour qu'il en fasse la synthèse), une vraie conversation suivie avec lui, un
terminal et un navigateur, des réglages (réseau, comptes, clés de modèles),
les notifications des agents visibles depuis n'importe quelle app, et une
barre toujours visible au-dessus des apps (protocole layer-shell).
- De deux SVG en ligne au contenu identique, Servo n'en affiche parfois qu'un
  (l'icône d'un agent, présente dans le chat et dans la liste des threads) :
  `AppIcon` et `HubioMark` donnent un numéro à chaque exemplaire (`data-n`),
  lisent leur couleur une seule fois, et changent de taille par une classe,
  jamais par une règle CSS du parent.
- Une liste numérotée (`<ol>`) affiche « 0. » à chaque ligne : les numéros du
  plan à approuver sont écrits à la main.
- Les polices Web (`@font-face`, woff2 servi par `hubio://ui/` ou `hubio://theme/`) se chargent :
  Inter est embarquée, le rendu ne dépend plus des polices de la machine.

### Petites mises en page dans une réponse

Un agent peut illustrer sa réponse par un bloc `<View>` : cartes, chiffres,
jauges, étapes, badges, schéma de boîtes et de flèches, graphique. Ce n'est pas du
HTML. La liste des balises et de leurs attributs est fermée
(`ui/src/lib/view.ts`), et c'est l'OS qui les rend avec ses composants
(`AgentView.svelte`, `AgentDiagram.svelte`) : l'agent ne fournit ni style,
ni script, ni URL. Une balise inconnue ne rend que son texte, un attribut
inconnu est ignoré, les nombres sont bornés, et un bloc mal formé ou trop
gros (100 éléments, 6 niveaux, 12 boîtes) s'affiche en simple texte. Le seul
clic possible ouvre un objet de l'OS (les pastilles). Le bloc est sorti du
texte avant le Markdown : il ne passe jamais par un analyseur HTML.

Un graphique (`<Chart>` et ses `<Point name value series>`) ne contient que
des noms et des nombres. Il est dessiné par `ui/theme/charts.js`, le même
fichier que Tables, servi à toute app sous `hubio://theme/charts.js` et
`charts.css`. Un modèle oublie souvent le `<View>` autour d'un seul
graphique, schéma ou suite d'étapes : ils sont acceptés sans lui.

### Les accords de Hubio, dans la conversation

Quand Hubio lui-même attend un accord (créer un hub, un agent…), la demande
s'affiche dans l'échange, avec Autoriser et Refuser, dans toutes les
conversations (accueil, conversation dépliée, hub).
