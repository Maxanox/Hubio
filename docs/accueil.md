# L'accueil de Hubio

L'accueil est la page que le shell affiche au démarrage (`hubio://ui/`). C'est
le point de départ de tout le reste : on y lance les apps, on y confie une
tâche à un agent, on y revient avec <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>H</kbd>.

![L'accueil rendu par Servo dans le compositeur Hubio](img/accueil-servo-2026-12-10.webp)

## Ce qu'il contient

| Zone | Rôle |
|---|---|
| Barre système | Marque et nom de la machine, date et heure, tâches d'agents en cours, demandes d'approbation (en jaune s'il y en a), réseau (Wi-Fi, câble, hors ligne), batterie |
| Heure et bandeau | Grande horloge ; un bandeau jaune quand un agent attend votre accord, et les tâches en cours |
| Lanceur | Un champ de recherche qui filtre les apps et les agents (sans tenir compte des accents). <kbd>Entrée</kbd> ouvre la première entrée ; si rien ne correspond, la phrase tapée est proposée à un agent (« Confier à un agent ») |
| Grille | Les apps (composants `kind = "app"`), la page Agents, puis les agents. Une pastille verte marque une app déjà ouverte |
| Basculeur | En bas : les apps ouvertes. Un clic ramène l'app devant, la croix la ferme |

La page Agents (`/agents`) reprend l'ancien tableau de bord : tâches, demandes
d'approbation, journal d'audit.

## Une fenêtre par app, isolée

Lancer une app, c'est relancer `hubio-shell` avec `--app <id>` :

```text
hubio-shell --engine servo --components … --app org.hubio.hello \
            --url hubio://app/org.hubio.hello/index.html
```

Le compositeur affiche cette nouvelle fenêtre en plein écran, par-dessus
l'accueil. Le titre de la fenêtre est le nom de l'app et son `app_id` Wayland
est l'identifiant du composant, ce qui permet au basculeur de les reconnaître.

Une fenêtre d'app ne voit que ses propres fichiers (`hubio://app/<son id>/…`) :
ni le cœur, ni la session, ni les autres apps. Le processus ne se connecte
même pas au cœur. L'app « Bonjour Hubio » le vérifie en essayant d'appeler le
cœur, et affiche « accès au cœur refusé, comme prévu ».

![L'app Bonjour Hubio dans sa propre fenêtre](img/app-servo-2026-12-10.webp)

Une app qui voudra parler au cœur passera plus tard par ses capabilities
déclarées, pas par le pont de l'accueil.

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
cargo dev demo compositor   # ou : scripts/demo.sh compositeur
```

Sous WSL2, la démo passe d'elle-même en rendu logiciel (`LIBGL_ALWAYS_SOFTWARE=1`). Hors du compositeur (shell
seul dans une fenêtre), le lanceur ouvre bien les apps, mais le basculeur est
masqué : il n'y a pas de fenêtres à gérer.

## Et ensuite

Prochaines étapes envisagées : un terminal et un navigateur, des réglages
(réseau, comptes, clés de modèles), les notifications des agents visibles
depuis n'importe quelle app, et une barre toujours visible au-dessus des apps
(protocole layer-shell).
