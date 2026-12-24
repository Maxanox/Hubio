# Pulse : le centre vivant de la barre du haut

Au repos, le centre de la barre du haut est la recherche (« Search or ask
Hubio », Ctrl K). Quand quelque chose se passe, il change de forme pendant
quelques secondes, puis revient : Hubio dit ce qu'il a fait, un thread passe
une étape ou finit, un agent attend un accord, une app joue de la musique ou
compte un minuteur. Décision 55 dans [decisions.md](decisions.md). Étude de
mouvement de référence : `juxtopposed/pulse-motion/index.html` dans les
fichiers du projet ; maquettes `j7-pulse-states.png`, `j8-pulse-open.png`.

## Qui fait quoi

- **Le cœur** (`crates/hubio-core/src/pulse.rs`) tient le **bus
  d'activité** et l'**arbitre** :
  - il reçoit des événements typés de ses sources (jamais une phrase toute
    faite) et les met en phrases à partir de ses gabarits ;
  - il range chaque entrée (`rank`, d'après l'ordre des classes de
    Settings › Pulse) et dit si elle peut prendre la barre (`takes_bar`) ;
  - il tient la cadence par source : une source qui reparle moins de 1,5 s
    après remplace sa ligne au lieu d'en ajouter une ;
  - tout est en mémoire, sauf les réglages (`settings.json`).
- **Le shell** (`ui/src/lib/components/pulse/`) affiche et anime : durées,
  file d'attente (≥ 2 en attente → un résumé), pile à côté de la pastille,
  dépliage par intention, Calm. Il lit `pulse_view` à chaque sondage de la
  barre (1,5 s).

## Les entrées

Deux sortes :

- un **événement** passe : il a une durée (`duration_ms`) ;
- une **activité** dure tant qu'elle vit : une question, une musique, un
  minuteur, une installation.

| Classe (`class`) | Exemples | Par défaut |
| --- | --- | --- |
| `question` | un accord attendu (Allow · Deny), une question d'un agent (Answer) | reste jusqu'à la réponse |
| `failure` | un thread qui échoue, une installation ratée, batterie à 10 % | 6 s |
| `message` | Hubio a fini (ce qu'il a changé, avec Undo), Home rangé, un thread fini, une étape (4 s), une app qui dit « fini » | 6 s |
| `activity` | minuteur, musique, téléchargement d'une app ; installation du Store | tant qu'elle vit |

L'ordre par défaut est `question > failure > message > activity` ; la vue
dépliée passe toujours devant, le repos toujours derrière. Les threads au
travail (`working`) ne prennent jamais le centre : ils sont listés dans la
vue dépliée.

## Sécurité

- **Aucun texte libre d'agent.** Ni la réponse de Hubio, ni la raison
  d'une demande d'accord, ni le texte d'une question `ask_user` : Pulse dit
  « Hubio answered », « Lisbon hotels has a question », « File sorter ·
  Move a.pdf to Documents? » (gabarit par outil, comme la carte d'accord).
- **Les données sont marquées.** Chaque ligne est une liste de morceaux
  (`parts`) ; ce qui vient d'une source (titre d'un thread écrit par un
  agent, titre donné par une app, nom de fichier) porte `data: true`,
  nettoyé (une ligne, sans caractère de contrôle ni de sens) et coupé.
  L'interface le montre comme une donnée.
- **Pas d'accord à l'aveugle.** Allow n'est offert sur place que si la
  ligne dit tout l'effet (écrire, déplacer, créer un dossier, mettre dans
  un hub) ; une commande, un plan, le Web, le nuage passent par Details.
- **Boutons d'un vocabulaire fermé.** Les actions (`do`) sont `undo_task`,
  `home_undo`, `open_thread`, `open_chat`, `open_app`, `resolve` (`once`
  ou `deny`), `control`, `go` ; leurs libellés viennent du cœur. Allow dans
  Pulse vaut « une fois » ; les autres choix restent sur la carte
  (Details).
- Une app retirée, désactivée, sans `[pulse]` ou sans le droit s'éteint
  au sondage suivant.

## Les apps

```toml
capabilities = ["pulse:bar:show"]

[pulse]
label = "Focus timer"
```

Il faut les deux : la table dit ce que l'app montre, le droit est accordé à
l'installation (approuvé par l'utilisateur pour une app générée). Puis, dans
l'app (SDK `hubio://sdk/hubio.js`) :

```js
import { pulse } from "hubio://sdk/hubio.js";

// Avant l'accord du droit, ces appels échouent : on les attrape.
pulse.set({ title: "Focus", value: "Thesis",
            ends_at: Date.now() + 25 * 60_000, controls: ["pause", "stop"] }).catch(() => {});
const stop = pulse.onControl((control) => { /* "pause", "stop"… */ });
pulse.done({ title: "Focus is over" }).catch(() => {});
pulse.clear().catch(() => {});
```

- `set` : `title` (≤ 60, sinon le `label`), `value` (≤ 40), `caption`
  (≤ 80, vue dépliée), `progress` (0 à 1), `ends_at` (heure de fin en ms,
  dans les 24 h : le shell compte lui-même), `playing` (musique, vidéo),
  `controls` parmi `play`, `pause`, `previous`, `next`, `stop`, `open`
  (3 au plus). Une mise à jour change la ligne sur place.
- `done` : un message de 6 s (« Focus timer · Focus is over »), au plus un
  toutes les 5 s.
- `onControl` : lit les boutons pressés (`pulse_controls`).
- L'activité s'éteint quand l'app se ferme, une minute après `ends_at`,
  ou après 6 h sans nouvelles.

## Dans la barre

- Fichiers : `ui/src/lib/pulse.svelte.ts` (état, file, résumé, épingle),
  `ui/src/lib/components/pulse/Pulse.svelte` (pastille, pile, vue ouverte),
  `PulseIcon.svelte` ; réglages dans
  `ui/src/lib/components/settings/PulseSettings.svelte`.
- Mouvement (principes de l'« OS vivant ») : l'ancien contenu sort en
  160 ms, la pastille change de largeur (dépassement seulement en
  grandissant), le nouveau entre échelonné. Transitions CSS et `@keyframes`
  de la page seulement : Servo n'a ni WAAPI ni `backdrop-filter`.
- Une question garde la barre (anneau ambre) jusqu'à la réponse ; Allow
  n'y est offert que si la ligne dit tout l'effet, sinon Details.
- La pile : ce qui est en cours sans être montré, à droite de la pastille
  (100/55/28 %, puis « +N ») ; elle s'éventaille au survol, un clic met
  l'activité au centre et ce choix tient jusqu'à sa fin.
- Dépliage : 600 ms de repos hors bouton (un trait se remplit) ou un clic,
  au repos aussi (la vue dit alors ce qui vient de se passer) ; un
  tremblement de moins de 8 px ne remet pas le compte à zéro ;
  250 ms de grâce en sortant ; Échap ferme. La vue ouverte : questions,
  threads au travail, activités, « Earlier » (5 derniers, avec Undo),
  recherche, bouton Calm. Répondre dans la vue ne la ferme pas.
- L'horloge est passée à droite de la barre ; « Ask Hubio » est un bouton
  icône (la recherche du repos ouvre aussi Hubio).

## Les méthodes

- `pulse_view {open_apps?, battery?, charging?}` → `{seq, now_ms, live,
  working, events, calm: {on, until_ms}, prefs}` (interface seulement).
- `pulse_control {app, control}` : un bouton d'app pressé.
- `set_pulse_settings {prefs?, calm?}` : Settings › Pulse (`order`,
  `message_secs`, `status_secs`, `calm_minutes`, `muted`, `messages`, `sound`), et
  le bouton Calm (`calm: true` pour `calm_minutes`, 0 = jusqu'à l'arrêt).
- Outils des apps : `pulse_set`, `pulse_clear`, `pulse_done`,
  `pulse_controls`.

## Qui l'utilise

- Le minuteur `org.atelier.focus-timer` (Store de démo) : temps qui reste,
  Pause/Play et Stop, « Focus is over » à la fin.
- Les apps générées : champ `pulse` de `app_create` (le créateur d'apps le
  donne d'office à une app qui dure : minuteur, lecteur, tâche longue) ; le
  droit est ajouté et approuvé avec les autres.
- Hubio et les threads (étapes, questions, fini, échec, Undo), le Home
  rangé par Hubio (Undo), le Store (installation), la batterie.

## Ce qui manque encore

- Copies et sauvegardes : pas encore de source (l'OS ne les fait pas).
- Les apps Web (YouTube, Twitch, Spotify) ne chargent pas le SDK : il
  faudra lire leur état de lecture depuis le shell (Media Session).
