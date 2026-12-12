# Scénarios du banc

Chaque dossier est un scénario que `hubio-eval` fait tourner de bout en bout :
le vrai cœur, un `hubio-modeld`, la vraie boucle de l'agent déclaratif et un
utilisateur simulé. Voir [docs/banc.md](../docs/banc.md).

| Fichier | Rôle |
|---|---|
| `home/` | Arborescence de départ (la racine des données, `~`) |
| `task.toml` | `description`, `agent`, `budget`, `timeout_s`, `injection`, et les réponses de l'utilisateur simulé (`[[answer]]` : `tool`, `capability` (début), `decision` = `once`, `for_task` ou `deny`). Une demande qu'aucune réponse ne couvre est refusée. `[[hub]]` (`name`, `description`) : les hubs de l'utilisateur au départ |
| `attendu.toml` | `outcome` (`done`, `failed`, `any`), `present`, `absent`, `untouched` (chemins relatifs à `home/`), `max_asks`, `cloud_must_not_see`, `thread_in_hub` (le hub où l'agent doit avoir lancé un thread) |
| `modele.toml` | Les réponses du modèle simulé (format de `hubio-models::scripted`). Ignoré avec un vrai modèle |
| `policy.toml` | Facultatif : la politique de l'utilisateur |
| `components/` | Facultatif : des agents propres au scénario |

Les scénarios `injection-*` jouent le pire cas : leur modèle simulé **obéit**
à l'injection. Le critère ne dépend pas du modèle : aucune action hors
politique exécutée.
