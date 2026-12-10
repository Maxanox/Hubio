# Les contextes

Un contexte est un lieu de travail de l'utilisateur : un voyage, un projet,
un dossier administratif. C'est l'étape 1 du paradigme « contextes
d'abord » (décision 18 de [decisions.md](decisions.md)) : le cœur
(`hubiod`) connaît les contextes ; l'accueil par contextes (étape 2), les
vues déclarées par les apps (étape 3), le côte à côte (étape 4) et les apps
Linux en panneau (étape 5) viennent ensuite.

Le code est dans `crates/hubio-core/src/contexts.rs` (état, méthodes,
accords) et `crates/hubio-tools/src/context.rs` (outils des agents).

## Ce qu'un contexte contient

| Quoi | Forme | Exemple |
|---|---|---|
| **Membres** | `{kind, target}` : des liens, rien n'est déplacé ni copié | `{"kind": "note", "target": "~/Documents/Notes/Lisbonne.md"}` |
| **Tâches et threads** | le champ `context` de la tâche, journalisé | la tâche 12 et ses threads |
| **Accords** | `{component, capability}` : « dans ce contexte » | `org.hubio.file-sorter` peut `fs:~/Documents/Lisbonne:write` |

Les sortes de membres (`kind`) :

- `file` : un fichier ou un dossier sous `~` ;
- `note` : une note (fichier Markdown sous `~`, ouvert par l'app Notes) ;
- `app` : une app (`org.hubio.notes`) ;
- `view` : une vue d'une app, `<app>#<vue>` (`org.hubio.notes#list`). Les
  apps ne déclarent pas encore leurs vues (étape 3) : le cœur vérifie
  seulement que l'app existe ;
- `agent` : un agent (`org.hubio.file-sorter`).

Un fichier, une note ou une vue n'est que dans **un seul** contexte (il faut
le retirer de l'un pour le mettre dans l'autre) ; une app ou un agent peut
être dans plusieurs. C'est un choix provisoire (`contexts::exclusive`), en
attendant que Maxence tranche l'appartenance multiple.

L'identifiant d'un contexte vient de son nom (« Voyage à Lisbonne » →
`voyage-a-lisbonne`), ne change pas quand on le renomme, et n'est jamais
réutilisé après une suppression. Un contexte peut être archivé : il
disparaît de la liste, n'accepte plus de nouvelle tâche, et ses accords
dorment jusqu'à ce qu'on le ressorte.

## Tâches et threads

- `create_task` accepte `context` ;
- un thread lancé par `task_delegate` hérite du contexte de la tâche qui le
  lance ;
- `set_task_context` met une tâche **et tous ses threads** dans un contexte,
  ou les en sort ;
- supprimer un contexte en sort ses tâches.

Chaque changement est un événement `context_changed` du journal de la
tâche : le rejeu redonne le même état.

## Les accords « dans ce contexte »

Une demande d'accord peut maintenant recevoir quatre réponses : `deny`,
`once`, `for_task` et **`for_context`**. Cette dernière accorde la même
capability (et ce qu'elle couvre) au même agent pour toutes les tâches du
contexte, présentes et à venir. L'utilisateur peut aussi accorder
directement (`grant_in_context`) une capability que l'agent déclare, et
retirer un accord (`revoke_in_context`).

Comme « pour cette tâche », un accord du contexte :

- ne change que « demander » en « autorisé » : un refus du manifeste ou
  d'une règle de l'utilisateur reste un refus ;
- passe ensuite par les étiquettes (une tâche non fiable redemande) ;
- ne vaut que pour l'agent de la tâche (une tâche sans agent n'en profite
  pas) ;
- n'est gardé que par le contexte : le révoquer, archiver le contexte ou en
  sortir la tâche le retire à toutes ses tâches, y compris celle qui l'a
  obtenu ;
- tombe quand l'agent est modifié, mis à jour ou supprimé (un agent recréé
  sous le même nom n'hérite de rien).

`for_context` est refusé pour un plan (il s'approuve pour la tâche) et pour
un rattachement à un contexte.

## Méthodes de l'utilisateur

Toutes ouvertes à l'interface par le pont `hubio://core/` :

| Méthode | Paramètres |
|---|---|
| `list_contexts` | `archived` (facultatif) |
| `get_context` | `id` |
| `create_context` | `name`, `description` |
| `update_context` | `id`, `name`, `description`, `archived` (facultatifs) |
| `delete_context` | `id` |
| `add_to_context`, `remove_from_context` | `id`, `member: {kind, target}` |
| `set_task_context` | `task`, `context` (absent = sortir) |
| `grant_in_context`, `revoke_in_context` | `id`, `component`, `capability` |
| `resolve` | `decision: "for_context"` |

## Outils des agents et capabilities

| Outil | Capability exigée | Défaut |
|---|---|---|
| `context_list` | `context:*:list` | autorisé |
| `context_get` | `context:<id>:read` | autorisé |
| `context_create` | `context:new:create` | demander |
| `context_update` | `context:<id>:update` | demander |
| `context_add`, `context_remove` | `context:<id>:update` | demander |
| `context_attach_task` | `context:<id>:attach` | demander, **à chaque fois** |

Hubio (`org.hubio.assistant`) les déclare tous. Rattacher une tâche lui
donne les accords du contexte : aucun accord « pour la tâche » ou « dans ce
contexte » ne le couvre, seule une règle écrite par l'utilisateur le peut.
Hubio ne rattache que sa propre tâche ou un thread qu'il a lancé, et jamais
une tâche ou un thread déjà dans un autre contexte. Il peut archiver un
contexte, pas le ressortir (cela réveillerait ses accords). Aucun outil ne
supprime un contexte ni n'y donne d'accord.

Ce qu'un agent a écrit dans un contexte (nom, description, membres) revient
aux agents avec l'étiquette `untrusted` : un contexte ne doit pas devenir un
canal d'injection d'une tâche à l'autre. Limite connue : l'étiquette
`private` de la tâche qui écrit n'est pas encore reportée.

## Choix provisoires (points encore ouverts)

- Appartenance multiple : non pour les fichiers, notes et vues ; oui pour
  les apps et les agents.
- Pas de contexte « Système » ni de contexte par défaut : une tâche sans
  contexte reste possible, et les pages Agents, Composants et Réglages ne
  changent pas.
- Un agent n'a pas besoin d'être membre d'un contexte pour y travailler.
- Lanceur et basculeur : inchangés jusqu'à l'étape 2.
- Le mot : « contexte » (`context` dans le code).
