# Gérer ses agents

Depuis l'interface (**Activité → Gérer les agents**, page `/agents/manage`),
l'utilisateur voit chaque agent (infos, droits, outils, instructions
`AGENTS.md`), en crée, les modifie et les supprime.

![Gérer les agents](img/gerer-agents-2026-12-10.webp)

## Deux sortes d'agents

| | Agents du système | Agents de l'utilisateur |
|---|---|---|
| Où | `/usr/share/hubio/components` (image, lecture seule) | `/var/lib/hubio-agents` (`hubiod --user-agents`) |
| Identifiant | `org.hubio.…` | `user.<nom>`, choisi par le cœur |
| Consulter | oui | oui |
| Modifier, supprimer | non : **Dupliquer** en fait une copie à soi | oui |

Un agent de l'utilisateur est un agent déclaratif comme les autres : un
`hubio.toml` et un `AGENTS.md` dans `<dossier>/<id>/`. Le cœur seul écrit ce
dossier, d'un coup (dossier temporaire puis renommage).

## Méthodes du cœur

Réservées à l'utilisateur (le shell), auditées (`agent_created`,
`agent_updated`, `agent_deleted`). Code : `crates/hubio-core/src/agents.rs`.

| Méthode | Rôle |
|---|---|
| `get_component {id}` | manifeste, instructions, origine (`system`/`user`), modifiable, tâches |
| `tool_catalog` | les outils du cœur et les droits que chacun demande |
| `create_agent {agent}` | crée `user.<nom>` (version 0.1.0) |
| `update_agent {id, agent}` | remplace un agent de l'utilisateur, version +1 |
| `delete_agent {id}` | refusé tant qu'une tâche de l'agent est en cours ; l'historique reste |

`agent` est un brouillon : `name`, `instructions`, `capabilities`, `tools`,
`provides`, `tier`, `plan`, `turns`. Le cœur vérifie tout : un outil coché
sans les droits qu'il demande est refusé, comme un palier ou un plan
inconnus. Les droits sont ceux que l'utilisateur donne ; chaque action passe
ensuite par la politique d'autonomie, comme pour un agent du système. Hubio
peut confier un thread à un agent de l'utilisateur dès sa création.

## Lancement, sans redémarrage

- Un agent déclaratif relit son manifeste et ses instructions **à chaque
  nouvelle tâche** : une modification vaut pour la tâche suivante.
- Démo (`cargo dev demo`) : `hubio-agent-run --supervise` lance un processus
  par agent, en démarre un pour chaque agent créé et arrête celui d'un agent
  supprimé. Les agents créés restent dans `/tmp/hubio-demo/agents`.
- Image : chaque agent a son unité `hubio-agent@<id>.service` (son identité).
  `hubio-agents.path` surveille `/var/lib/hubio-agents` et lance
  `/usr/libexec/hubio/agents-sync`, qui démarre les unités des agents créés
  et arrête celles des agents supprimés.
