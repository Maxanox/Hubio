# L'accueil de Hubio

L'accueil est la page que le shell affiche au démarrage (`hubio://ui/`). On y
est accueilli par **Hubio, l'agent natif du système**, à qui l'on parle. Il
confie le travail à d'autres agents, chacun dans un **thread**, et l'accueil
range ces threads par état. On y revient avec <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>H</kbd>.

![L'accueil rendu par Servo : Hubio, sa réponse, et un thread qui attend un accord](img/accueil-hubio-servo-2026-12-10.webp)

## Ce qu'il contient

| Zone | Rôle |
|---|---|
| Barre système | Marque et nom de la machine, date et heure, threads en cours (mène à la page Activité), demandes d'approbation (en jaune s'il y en a, mène aux threads), réseau, batterie |
| Hubio | L'accueil de l'agent natif, les trois derniers échanges (ta demande, sa réponse, les threads qu'il a lancés) et le champ « Demande quelque chose à Hubio… ». Dessous, les agents à qui il peut confier une tâche, et le lien « Gérer les agents » |
| Apps | Les apps (`kind = "app"`), en tuiles de taille fixe. Une pastille verte marque une app déjà ouverte ; « à approuver » marque une app générée dont les droits attendent ton accord (un clic ouvre le panneau de ses droits, voir [apps-generees.md](apps-generees.md)) |
| Threads | Les tâches menées par les agents, par état : **T'attendent** (un accord ou du budget, avec « Autoriser » sur place), **En cours**, **Inactifs** (en pause), **Résolus** (les cinq derniers). Un clic ouvre le fil du thread |
| Fil d'un thread | Panneau par-dessus l'accueil : ce que l'agent a fait, les accords qu'il attend (avec les étapes d'un plan), mettre en pause, arrêter, annuler ses écritures |
| Basculeur | En bas : les apps ouvertes. Un clic ramène l'app devant, la croix la ferme |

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

Dans la démo, le modèle simulé (`scripts/demo-modele.toml`) sert à chaque
agent ses propres réponses (`for_tool`). Elles sont choisies d'après la
conversation (`step`, `when`), pas dans l'ordre : à « Salut » ou à une
question, Hubio répond sans lancer de thread ; à une demande de rangement
(« range », « trie », « téléchargements »…), il confie le travail au rangeur,
qui propose un plan à approuver. On peut refaire la démo autant de fois
qu'on veut sans relancer le modèle.

Les agents se gèrent depuis **Activité → Gérer les agents** : voir leurs
droits et leurs instructions, en créer, les modifier, les supprimer. Voir
[gerer-agents.md](gerer-agents.md). Apps, agents et services ensemble : [composants.md](composants.md).

## Une fenêtre par app, isolée

Lancer une app, c'est relancer `hubio-shell` avec `--app <id>` :

```text
hubio-shell --engine servo --components … --app org.hubio.hello \
            --url hubio://app/org.hubio.hello/index.html
```

Le compositeur affiche cette nouvelle fenêtre en plein écran, par-dessus
l'accueil. Le titre de la fenêtre est le nom de l'app et son `app_id` Wayland
est l'identifiant du composant, ce qui permet au basculeur de les reconnaître.

Une fenêtre d'app ne voit que ses propres fichiers (`hubio://app/<son id>/…`)
et ses outils (voir plus bas) : ni les méthodes du cœur, ni la session, ni les
autres apps. L'app « Bonjour Hubio » le vérifie en essayant d'appeler le
cœur, et affiche « accès au cœur refusé, comme prévu ».

![L'app Bonjour Hubio dans sa propre fenêtre](img/app-servo-2026-12-10.webp)

Une app parle au cœur par une seule porte, `hubio://api/<outil>` : les outils
de fichiers, dans la limite des capabilities de son `hubio.toml`, au nom de
l'app (méthode `app_tool`, écritures auditées). L'app de référence est
**Notes** (`org.hubio.notes`), des notes en Markdown dans `~/Documents/Notes`,
le dossier où l'agent « Notes de dossier » écrit aussi. Voir
[ecrire-une-app.md](ecrire-une-app.md).

## `hubio://shell/…` : la session de l'accueil

Seul l'accueil peut appeler ces adresses (code : `crates/hubio-shell/src/session.rs`).

| Adresse | Réponse |
|---|---|
| `hubio://shell/system` | Nom de la machine, durée depuis le démarrage, réseau, batterie, présence du compositeur (lus dans `/proc` et `/sys`) |
| `hubio://shell/launch?id=<app>` | Ouvre l'app dans une nouvelle fenêtre (refusé pour un agent ou un service) |
| `hubio://shell/windows` | Les fenêtres ouvertes ; `available: false` hors du compositeur Hubio |
| `hubio://shell/focus?id=<n>` | Met la fenêtre au premier plan |
| `hubio://shell/close?id=<n>` | Ferme la fenêtre |
| `hubio://shell/home` | Ramène l'accueil devant |

Les quatre dernières passent par la socket de contrôle du compositeur (voir
[compositeur.md](compositeur.md#la-socket-de-contrôle)).

## Particularités de Servo 0.8

- `goto` de SvelteKit ne change pas de page sous Servo (l'historique refuse les
  URL `hubio://`) : l'accueil navigue avec `location.assign`, comme un lien.
- Servo sélectionne le texte indicatif d'un champ vide qui a le focus : la
  sélection est rendue transparente tant que le champ est vide.
- Les icônes reçoivent leur couleur à la création (voir `servo-compat.ts`).

## Essayer

```bash
cargo dev demo compositor                 # modèle simulé : quelques demandes connues
cargo dev demo compositor --model gemma   # vrai modèle local (Gemma 4 E2B)
```

Avec `--model gemma`, `scripts/modele-local.sh` lance `llama-server`
(celui du PATH, sinon la dernière version précompilée de llama.cpp,
téléchargée dans `~/.cache/hubio/llama.cpp`) avec Gemma 4 E2B en Q4_0
(environ 2,8 Go, téléchargé par llama-server la première fois). Journal :
`/tmp/hubio-demo/llama.log`. `HUBIO_GGUF` change de modèle (dépôt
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
