# Protocole d'événements des agents

Version du protocole : **0.1.0**. Crate : [`crates/hubio-agent-events`](../crates/hubio-agent-events).
Client TypeScript : [`ui/src/lib/agent-events.ts`](../ui/src/lib/agent-events.ts).
Spec : interface `agent-events` de [`wit/hubio.wit`](../wit/hubio.wit).

Ce protocole ne décrit que les agents : il sert à montrer à l'utilisateur ce
qu'un agent fait sur une tâche (ce n'est pas un bus d'événements général) : ce que
l'agent dit, les outils qu'il appelle, ce qui attend son accord, où en est
le budget. Il reprend le vocabulaire d'[AG-UI](https://docs.ag-ui.com), le
protocole d'événements entre un agent et son interface, sans en reprendre
le transport (décision 12 de [decisions.md](decisions.md)).

## Le principe

```
agent ──call_tool──▶ cœur ──écrit──▶ journal de la tâche
                                         │
                       hubio-agent-events::Projector (traduction pure)
                                         │
UI ◀──task_stream (hubio://core/…)── fil d'événements typés
```

- **L'interface ne parle qu'au cœur.** Un agent n'envoie jamais rien à
  l'interface. Chez AG-UI, c'est l'agent qui émet le flux ; chez Hubio, le
  cœur le **tire du journal**. Ce que l'interface montre est donc ce qui
  est vraiment arrivé, et un agent ne peut pas y glisser autre chose.
- **Le journal reste la source de vérité.** La traduction est pure et
  déterministe : rejouer le même journal donne le même fil. Le cœur refait
  la projection à chaque demande, rien n'est stocké en plus.
- **Modulable.** La crate ne dépend que de `hubio-protocol`. Un autre client
  (un shell en ligne de commande, une app distante plus tard) peut lire le
  fil sans tirer le cœur, et le replier avec `hubio_agent_events::Thread`.

## Lire le fil

Méthode du cœur, réservée à l'utilisateur (ouverte au pont `hubio://`) :

```json
{"method": "task_stream", "params": {"task": 3, "after": 0, "limit": 200, "timeout_ms": 0}}
```

Réponse : `{"events": [...], "last": 41}`.

- `after` : le dernier `last` reçu (0 pour tout lire).
- `limit` : nombre d'événements **du journal** traduits au plus par appel
  (un événement du journal peut en donner plusieurs dans le fil).
- `timeout_ms` : attente longue, comme `wait_events`. Avec 0, la réponse est
  immédiate.

Chaque événement est un objet JSON à plat :

```json
{"seq": 14, "ts_ms": 1796775181000, "task": 3, "type": "tool_call_start", "call_id": "3.move.a.pdf", "tool": "fs_move"}
```

`seq` est le numéro de l'événement du journal dont il est tiré. Les
événements d'un même `seq` arrivent toujours ensemble, dans la même page.

## Le vocabulaire

| Famille | Événement | Correspondance AG-UI | Champs |
|---|---|---|---|
| Cycle de vie | `run_started` | `RUN_STARTED` | `goal`, `agent?`, `limits` |
| | `run_suspended` | (aucune) | `reason` (`paused`, `budget`, `approval`), `dimension?` |
| | `run_resumed` | (aucune) | |
| | `run_finished` | `RUN_FINISHED` | `outcome` (`done`, `cancelled`), `summary?` |
| | `run_error` | `RUN_ERROR` | `message` |
| | `step_started`, `step_finished` | `STEP_STARTED`, `STEP_FINISHED` | `step` |
| Messages | `text_message_start` | `TEXT_MESSAGE_START` | `message_id`, `role` (`user`, `assistant`, `reasoning`) |
| | `text_message_content` | `TEXT_MESSAGE_CONTENT` | `message_id`, `delta` |
| | `text_message_end` | `TEXT_MESSAGE_END` | `message_id` |
| Outils | `tool_call_start` | `TOOL_CALL_START` | `call_id`, `tool`, `parent_message_id?` |
| | `tool_call_args` | `TOOL_CALL_ARGS` | `call_id`, `delta` (morceau de JSON) |
| | `tool_call_end` | `TOOL_CALL_END` | `call_id` |
| | `tool_call_running` | (aucune) | `call_id` |
| | `tool_call_result` | `TOOL_CALL_RESULT` | `call_id`, `status` (`done`, `error`, `denied`, `indeterminate`), `content`, `truncated?`, `labels`, `undoable?` |
| Approbations | `approval_requested` | (interrupts, en projet chez AG-UI) | `request`, `component`, `capabilities`, `reason`, `call_id?` |
| | `approval_resolved` | | `request`, `approved`, `resolution?` (`deny`, `once`, `for_task`), `reason` |
| | `action_denied` | | `request`, `capability`, `reason`, `call_id?` |
| | `action_reported` | | `request`, `outcome`, `detail` |
| État | `state_snapshot` | `STATE_SNAPSHOT` | `snapshot` (voir plus bas) |
| | `state_delta` | `STATE_DELTA` | `delta` (JSON Patch, RFC 6902) |
| Extension | `custom` | `CUSTOM` | `name`, `value` |
| | `raw` | `RAW` | `kind`, `body` : un événement du journal que cette version ne sait pas traduire |

Ce qu'ajoute Hubio, et pourquoi :

- **Suspension et reprise.** Une tâche Hubio peut attendre (pause, budget
  épuisé, accord de l'utilisateur) sans consommer : AG-UI n'a pas d'état
  intermédiaire entre « en cours » et « fini ».
- **`tool_call_running`.** Chez Hubio, l'appel et l'exécution sont séparés :
  la politique, et parfois l'utilisateur, passent entre les deux, puis
  c'est le cœur qui exécute.
- **Approbations.** C'est le cœur du modèle de sécurité de Hubio ; AG-UI ne
  les a qu'en projet.

Ordre garanti : `run_started` puis `state_snapshot` ouvrent le fil ;
`run_finished` ou `run_error` le ferment ; `tool_call_start`,
`tool_call_args`, `tool_call_end` se suivent, et `tool_call_result` vient
après. Un `state_delta` est placé avant l'événement de fin.

## L'état suivi (`state_snapshot`, `state_delta`)

```json
{
  "status": "suspended",
  "suspended": "approval",
  "goal": "Range mes téléchargements",
  "agent": "org.hubio.file-sorter",
  "limits": {"actions": 20, "turns": 0, "tokens": 0, "cost_micro": 0, "wall_ms": 0},
  "actions_used": 2,
  "tools": ["fs_list", "fs_move"],
  "pending": [7],
  "labels": {"private": true},
  "todo": [
    {"title": "Regarder les téléchargements", "status": "done"},
    {"title": "Proposer un plan de rangement", "status": "in_progress"},
    {"title": "Déplacer les fichiers", "status": "pending"}
  ]
}
```

Le statut est dérivé comme dans le cœur : pause, puis budget, puis
approbation. `actions_used` compte les actions autorisées ; les autres
dimensions consommées (tokens, durée) se lisent dans `list_tasks`, car elles
dépendent de l'horloge du cœur.

`todo` est la liste de tâches que l'agent publie avec l'outil `todo_write`
pour dire où il en est d'un travail long (absente tant qu'il n'en publie
pas). L'outil prend la liste entière (20 tâches au plus, une seule en
cours) et remplace la précédente. `todo` est la liste écrite en dernier :
une réponse peut en tenir plusieurs, voir plus bas. Il ne sort pas de la tâche : aucune
capability, aucune demande, aucune action au budget ; le cœur écrit
`todo_updated` au journal et la garde sur la tâche (`todo` dans
`list_tasks`). C'est du texte de l'agent, montré tel quel.

**Plusieurs listes.** Une conversation (un thread, ou celle de Hubio dans un
hub) peut avoir plusieurs listes à la fois. `todo_write` prend en plus
`title` (de quoi il s'agit), `new: true` (commencer une autre liste sans
toucher aux autres) et `list` (l'identifiant de la liste à mettre à jour,
rendu par l'outil). Sans `list` ni `new`, il met à jour la dernière liste
écrite par cette réponse, ou en commence une.

- L'identifiant est le numéro de la tâche qui a créé la liste, puis `12.2`,
  `12.3`… pour les suivantes.
- Une réponse peut **reprendre** une liste qu'une réponse d'avant a laissée
  inachevée. Le cœur rend les cinq dernières à l'agent avec l'historique
  (`lists` dans `hub_history`) ; la boucle les met dans ses consignes
  (« Open task lists »).
- Rien n'est partagé entre les tâches : chacune garde ses listes comme elle
  les a laissées (`todo_lists` dans `list_tasks`), et l'état le plus récent
  (`updated`) fait foi (`crates/hubio-core/src/todo_lists.rs`).
- Une liste sur laquelle une autre réponse travaille encore ne se prend pas,
  et une réponse arrêtée à sa limite ne réécrit pas une liste reprise depuis.
- Une liste écrite avec `items` vide est abandonnée : elle ne se montre plus.
- Au-delà des six derniers échanges, une liste inachevée n'est rendue que si
  elle n'ajoute aucune étiquette : une vieille liste privée ne doit pas
  garder toutes les réponses suivantes hors du nuage.
- Même règle que les réponses rappelées : dans la conversation de Hubio, ce
  qu'une tâche non fiable a écrit n'est ni rendu ni repris (sauf par une
  tâche déjà non fiable), et les étiquettes de ce qui est rendu passent à
  la tâche.

Dans l'interface (`TodoCard.svelte`, `ui/src/lib/todo-lists.ts`) : à faire
en pointillé, en cours avec un anneau qui tourne, fait coché. Une liste ne se
montre en entier qu'à un endroit, sous la dernière réponse qui y a travaillé ;
là où elle était avant, une ligne y mène. Inachevée alors que l'agent ne
travaille plus, elle est notée « Paused ». Quand on a remonté la
conversation (`FeedStatus.svelte`), une pastille au-dessus du champ dit la
tâche en cours et l'avancement (un clic montre la liste), à côté du bouton
pour redescendre ; tant que l'agent travaille, la flèche de ce bouton laisse
place aux trois points. Sous une réponse de
Hubio, la notation d'un thread montre un point par tâche, celui de la tâche
en cours sautille.

`questions` porte les questions que l'agent pose avec l'outil `ask_user` :
une question courte et deux à quatre choix (`label`, `detail`), dont un
peut être conseillé. Comme `todo_write`, l'outil n'exige aucune capability
et ne coûte pas d'action. La tâche attend (`suspended` : `approval`) tant
que l'utilisateur n'a pas répondu ; il répond par `answer_question`
(`{"request": 12, "choice": 1}`, réservée à l'utilisateur), et le même
appel d'outil, rappelé par la boucle, rend alors le choix. Sa réponse est
de confiance : ce sont ses mots. Dans l'interface (`ChoiceCard.svelte`),
les choix sont lettrés A, B, C… ; une fois le choix fait, lui seul reste,
coché.

Les textes de `todo` et de `questions` sont gardés dans des blocs du
journal, comme les arguments d'un outil : ils s'effacent avec eux.

## Traduction du journal

| Journal | Fil |
|---|---|
| `task_created` | `run_started`, `state_snapshot` |
| `loop_started` | `state_delta` (`tools`) |
| `todo_updated` | `state_delta` (`todo`) |
| `question_asked`, `question_answered` | `state_delta` (`questions`), `run_suspended` ou `run_resumed` |
| `tool_called` | `tool_call_start`, `tool_call_args`, `tool_call_end`, puis selon le verdict : rien, `approval_requested`, ou `action_denied` + `tool_call_result` (`denied`) |
| `tool_started` | `tool_call_running` |
| `tool_returned` | `tool_call_result` |
| `tool_rejected` | `tool_call_start`, `tool_call_args`, `tool_call_end`, `tool_call_result` (`error`, avec la raison) : appel refusé d'emblée (outil inconnu ou absent, arguments invalides) |
| `capability_requested` | rien, `approval_requested` ou `action_denied` |
| `request_resolved` | `approval_resolved` (et `tool_call_result` `denied` si refusé) |
| `action_reported` | `action_reported` |
| `suspended`, `resumed`, `limit_reached`, `budget_extended` | `state_delta`, `run_suspended` ou `run_resumed` |
| `task_completed` | `run_finished` (`done`) |
| `task_cancelled` | `approval_resolved` refusé pour chaque demande en attente, `run_finished` (`cancelled`) |
| `task_failed` | `run_error` |
| `message` (boucle, étape 5) | `text_message_start`, `text_message_content`, `text_message_end` |
| `turn_started`, `turn_finished` (boucle, étape 5) | `step_started`, `step_finished` |
| autre | `raw` |

Chaque changement de l'état produit en plus un `state_delta`.

## Replier le fil côté client

En TypeScript :

```ts
import { core, newThread, applyEvent } from '#lib';

const thread = newThread();
const page = await core.taskStream(task, thread.last);
for (const e of page.events) applyEvent(thread, e);
thread.last = page.last;
// thread.items : l'ordre d'affichage ; thread.messages, thread.toolCalls,
// thread.approvals : les entrées ; thread.state : l'état de la tâche.
```

En Rust, `hubio_agent_events::Thread` fait la même chose. Si `applyEvent` (ou
`Thread::apply`) échoue, un événement a été manqué : repartir de zéro.
Le composant `ui/src/lib/components/TaskThread.svelte` affiche le fil sous
chaque tâche (bouton « Fil »).

## Faire évoluer le protocole

- **Ajouter un événement** : un cas dans `EventKind` (Rust), dans
  `EventKind` de `agent-events.ts` et dans `event-kind` du WIT, plus sa ligne dans
  les tableaux ci-dessus. La version ne change pas : un client ignore les
  types qu'il ne connaît pas (le repli `default` de `applyEvent`).
- **Changer la forme d'un événement** : nouvelle version de
  `PROTOCOL_VERSION`, des deux côtés.
- **Traduire un nouvel événement du journal** : une branche dans
  `Projector::translate`. Tant qu'elle n'existe pas, l'événement passe en
  `raw`, sans rien perdre.

Les tests de la crate (`cargo test -p hubio-agent-events`) vérifient qu'à chaque
pas, replier le fil redonne l'état du projecteur, et qu'un client peut
reprendre après n'importe quel `seq`. Le test `flow` du rangeur vérifie la
même chose sur un vrai cœur. Pour vérifier le client TypeScript sur le même
journal :

```sh
HUBIO_EVENTS_DUMP=/tmp/events.json cargo test -p hubio-agent-events dump
```

puis replier `/tmp/events.json` avec `applyEvent` et comparer `state` au
champ `view` du fichier.
