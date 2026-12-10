# Les hubs

Un hub est un lieu de travail de l'utilisateur : un voyage, un projet,
un dossier administratif. C'est l'étape 1 du paradigme « contextes
d'abord » (décision 18 de [decisions.md](decisions.md)) : le cœur
(`hubiod`) connaît les hubs ; l'accueil par hubs (étape 2), les
vues déclarées par les apps (étape 3), le côte à côte (étape 4) et les apps
Linux en panneau (étape 5) viennent ensuite.

Le code est dans `crates/hubio-core/src/hubs.rs` (état, méthodes,
accords) et `crates/hubio-tools/src/hub.rs` (outils des agents).

## Ce qu'un hub contient

| Quoi | Forme | Exemple |
|---|---|---|
| **Membres** | `{kind, target}` : des liens, rien n'est déplacé ni copié | `{"kind": "note", "target": "~/Documents/Notes/Lisbonne.md"}` |
| **Tâches et threads** | le champ `hub` de la tâche, journalisé | la tâche 12 et ses threads |
| **Accords** | `{component, capability}` : « dans ce hub » | `org.hubio.file-sorter` peut `fs:~/Documents/Lisbonne:write` |

Les sortes de membres (`kind`) :

- `file` : un fichier ou un dossier sous `~` ;
- `note` : une note (fichier Markdown sous `~`, ouvert par l'app Notes) ;
- `app` : une app (`org.hubio.notes`) ;
- `view` : une vue d'une app, `<app>#<vue>` (`org.hubio.notes#list`). Les
  apps ne déclarent pas encore leurs vues (étape 3) : le cœur vérifie
  seulement que l'app existe ;
- `agent` : un agent (`org.hubio.file-sorter`).

Un fichier, une note ou une vue n'est que dans **un seul** hub (il faut
le retirer de l'un pour le mettre dans l'autre) ; une app ou un agent peut
être dans plusieurs. C'est un choix provisoire (`hubs::exclusive`), en
attendant que Maxence tranche l'appartenance multiple.

L'identifiant d'un hub vient de son nom (« Voyage à Lisbonne » →
`voyage-a-lisbonne`), ne change pas quand on le renomme, et n'est jamais
réutilisé après une suppression. Un hub peut être archivé : il
disparaît de la liste, n'accepte plus de nouvelle tâche, et ses accords
dorment jusqu'à ce qu'on le ressorte.

## Tâches et threads

- `create_task` accepte `hub` ;
- un thread lancé par `task_delegate` hérite du hub de la tâche qui le
  lance ;
- `set_task_hub` met une tâche **et tous ses threads** dans un hub,
  ou les en sort ;
- supprimer un hub en sort ses tâches.

Chaque changement est un événement `hub_changed` du journal de la
tâche : le rejeu redonne le même état.

## Les accords « dans ce hub »

Une demande d'accord peut maintenant recevoir quatre réponses : `deny`,
`once`, `for_task` et **`for_hub`**. Cette dernière accorde la même
capability (et ce qu'elle couvre) au même agent pour toutes les tâches du
hub, présentes et à venir. L'utilisateur peut aussi accorder
directement (`grant_in_hub`) une capability que l'agent déclare, et
retirer un accord (`revoke_in_hub`).

Comme « pour cette tâche », un accord du hub :

- ne change que « demander » en « autorisé » : un refus du manifeste ou
  d'une règle de l'utilisateur reste un refus ;
- passe ensuite par les étiquettes (une tâche non fiable redemande) ;
- ne vaut que pour l'agent de la tâche (une tâche sans agent n'en profite
  pas) ;
- n'est gardé que par le hub : le révoquer, archiver le hub ou en
  sortir la tâche le retire à toutes ses tâches, y compris celle qui l'a
  obtenu ;
- tombe quand l'agent est modifié, mis à jour ou supprimé (un agent recréé
  sous le même nom n'hérite de rien).

`for_hub` est refusé pour un plan (il s'approuve pour la tâche) et pour
un rattachement à un hub.

## Méthodes de l'utilisateur

Toutes ouvertes à l'interface par le pont `hubio://core/` :

| Méthode | Paramètres |
|---|---|
| `list_hubs` | `archived` (facultatif) |
| `get_hub` | `id` |
| `create_hub` | `name`, `description` |
| `update_hub` | `id`, `name`, `description`, `archived` (facultatifs) |
| `delete_hub` | `id` |
| `add_to_hub`, `remove_from_hub` | `id`, `member: {kind, target}` |
| `set_task_hub` | `task`, `hub` (absent = sortir) |
| `grant_in_hub`, `revoke_in_hub` | `id`, `component`, `capability` |
| `resolve` | `decision: "for_hub"` |

## Outils des agents et capabilities

| Outil | Capability exigée | Défaut |
|---|---|---|
| `hub_list` | `hub:*:list` | autorisé |
| `hub_get` | `hub:<id>:read` | autorisé |
| `hub_create` | `hub:new:create` | demander |
| `hub_update` | `hub:<id>:update` | demander |
| `hub_add`, `hub_remove` | `hub:<id>:update` | demander |
| `hub_attach_task` | `hub:<id>:attach` | demander, **à chaque fois** |

Hubio (`org.hubio.assistant`) les déclare tous. Rattacher une tâche lui
donne les accords du hub : aucun accord « pour la tâche » ou « dans ce
hub » ne le couvre, seule une règle écrite par l'utilisateur le peut.
Hubio ne rattache que sa propre tâche ou un thread qu'il a lancé, et jamais
une tâche ou un thread déjà dans un autre hub. Il peut archiver un
hub, pas le ressortir (cela réveillerait ses accords). Aucun outil ne
supprime un hub ni n'y donne d'accord.

Ce qu'un agent a écrit dans un hub (nom, description, membres) revient
aux agents avec l'étiquette `untrusted` : un hub ne doit pas devenir un
canal d'injection d'une tâche à l'autre. Limite connue : l'étiquette
`private` de la tâche qui écrit n'est pas encore reportée.

## Choix provisoires (points encore ouverts)

- Appartenance multiple : non pour les fichiers, notes et vues ; oui pour
  les apps et les agents.
- Pas de hub « Système » ni de hub par défaut : une tâche sans
  hub reste possible, et les pages Agents, Composants et Réglages ne
  changent pas.
- Un agent n'a pas besoin d'être membre d'un hub pour y travailler.
- Lanceur et basculeur : inchangés jusqu'à l'étape 2.
- Le mot : **Hub** à l'écran (« ton hub Lisbonne »), `hub` dans le code,
  choisi par Maxence le 10 décembre 2026 (provisoirement `context` dans la
  PR 59).
