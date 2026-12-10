# Les hubs

Un hub est un lieu de travail de l'utilisateur : un voyage, un projet,
un dossier administratif. C'est l'étape 1 du paradigme « contextes
d'abord » (décision 18 de [decisions.md](decisions.md)) : le cœur
(`hubiod`) connaît les hubs ; l'accueil par hubs et la page d'un hub (étape 2, ci-dessous), les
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
| `update_hub` | `id`, `name`, `description`, `archived`, `blocks` (facultatifs) |
| `delete_hub` | `id` |
| `add_to_hub`, `remove_from_hub` | `id`, `member: {kind, target}` |
| `preview_hub_member` | `id`, `member: {kind, target}` (fichier ou note du hub) |
| `set_task_hub` | `task`, `hub` (absent = sortir) |
| `grant_in_hub`, `revoke_in_hub` | `id`, `component`, `capability` |
| `resolve` | `decision: "for_hub"` |

## Outils des agents et capabilities

| Outil | Capability exigée | Défaut |
|---|---|---|
| `hub_list` | `hub:*:list` | autorisé |
| `hub_get` | `hub:<id>:read` | autorisé |
| `hub_create` | `hub:new:create` | demander |
| `hub_update` (nom, description, archive, blocs) | `hub:<id>:update` | demander |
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

## L'accueil par hubs et la page d'un hub (étape 2)

Mise en page validée par Maxence le 10 décembre 2026 (maquette
`paradigmes/g2b`). L'accueil (`/`) montre **Tes hubs** sous Hubio : une
carte par hub, avec le nombre de ressources, ce qui tourne et les accords
qui attendent ; « Nouveau » en crée un. Le lanceur (la grille des apps) et le
basculeur restent tels quels.

La page d'un hub (`/hub?id=<id>`) :

| Zone | Rôle |
|---|---|
| Barre | Hubs › le hub (icône, nom, description), l'heure, les threads en cours du hub, les demandes d'accord |
| Onglets | **Vue d'ensemble**, puis une ressource par onglet (fichier, dossier, note, app, vue ; les agents n'ont pas d'onglet), « + » pour en ranger une ; à droite **Threads**, **Activité** (le journal d'audit du hub) et **Ranger** |
| Vue d'ensemble | Des blocs sur tout l'écran, dans une grille (voir plus bas) |
| Accords sur place | Une demande d'accord d'une tâche du hub s'affiche **sur la ressource qu'elle touche**, en pointillés ambre : Autoriser, Dans ce hub (`for_hub`), Voir (le fil du thread), Refuser. Une pastille ambre marque l'onglet de la ressource, et un rappel « N choses attendent ton accord dans ce hub » flotte au-dessus de la barre d'intention |
| Barre d'intention | Flottante en bas : « Demande quelque chose dans ce hub… ». Elle déplie au-dessus d'elle la **conversation du hub** (Échap la replie) ou se garde ouverte en colonne à droite |
| Onglet d'une app | L'app s'ouvre dans la zone sous les onglets, dans le même moteur (sa propre vue, isolée) ; la barre d'intention reste visible dessous, la conversation se range à droite le temps de l'app. Le clavier suit le dernier clic : un clic dans la barre d'intention lui donne la frappe sans cacher l'app. Un onglet de fichier ou de note montre son aperçu en pleine page (« Ouvrir dans Notes » pour une note) |

![La page d'un hub rendue par Servo : les blocs, un accord en pointillés sur le dossier Notes, le rappel et la barre d'intention](img/hub-accords-sur-place-servo-2026-12-10.webp)

### Trois couches

1. **Le cadre**, du code de confiance : la barre, les onglets, la barre
   d'intention, les accords, et le dessin de chaque sorte de bloc
   (`ui/src/routes/hub/`, `ui/src/lib/components/hub/`).
2. **La vue d'ensemble**, une donnée du hub : la liste `blocks`, rangée par
   l'utilisateur (« Ranger ») ou par un agent (`hub_update`, avec son
   accord). Absente, l'interface propose un gabarit tiré des membres : un
   bloc par fichier ou note (trois au plus, sinon une liste), les threads,
   puis les apps et les agents.
3. **Les vues** : les apps (et bientôt leurs vues déclarées, étape 3),
   chacune dans sa vue isolée, sans accès au hub autre que ses droits.

Un bloc : `{"kind", "member"?, "size"}`.

| `kind` | Ce qu'il montre |
|---|---|
| `member` | Un membre du hub (`member` obligatoire) : le début d'une note, le contenu d'un dossier, une app ou une vue à ouvrir, ce qu'un agent fait ici |
| `resources` | Les fichiers et notes du hub |
| `threads` | Les threads du hub et leur état |
| `agents` | Les agents du hub et ceux qui y travaillent |
| `apps` | Les apps et vues du hub |

`size` : `small` (une case), `wide` (deux colonnes), `tall` (deux rangées),
`large` (les deux). Les blocs n'ont pas de texte libre : un agent qui les
range ne rend pas le hub non fiable. Au plus 24 blocs ; un bloc `member` doit montrer un
membre du hub, et retirer le membre retire son bloc. `update_hub` avec
`blocks: []` revient au gabarit.

### L'aperçu des fichiers et notes

`preview_hub_member {id, member}` (méthode de l'utilisateur) rend, pour un
fichier ou une note **membre du hub**, le début du texte (4 Ko, rien pour un
fichier binaire ou spécial), ou les 30 entrées les plus récentes d'un
dossier (fichiers cachés exclus, 2 000 entrées parcourues au plus). La
lecture passe par la racine des données (`cap-std`) : un lien symbolique ne
sort pas de `~`. Pas d'aperçu d'un chemin caché (`~/.ssh/…`), même rangé
dans le hub.

### La conversation du hub

Chaque message de la barre d'intention est une tâche de Hubio dans le hub
(`create_task` avec `hub`) : le cœur la garde, et les threads qu'elle lance
en héritent. Pour que ce soit une seule conversation, `hubio-agent-run`
demande au cœur l'historique du hub (`hub_history {task}`, méthode
d'agent) et le rappelle à Hubio dans ses consignes : l'identifiant du hub et
ses six derniers échanges dans ce hub (la demande et le résumé rendu à la
fin de la tâche, mis sur une ligne, coupés à 600 caractères et présentés
comme des données citées). C'est le cœur qui décide de ce qui est rendu :

- la réponse d'une tâche non fiable, ou dont l'utilisateur a levé
  l'étiquette « non fiable », n'est pas rendue (seulement la demande) : un
  hub ne doit pas devenir un canal d'injection ;
- les étiquettes des réponses rendues passent à la tâche qui les reçoit
  (événement `labels_added`, journalisé) : une réponse privée garde la
  tâche sur la machine.

Seul un agent qui converse (un orchestrateur) reçoit ce rappel, et
seulement pour une demande de l'utilisateur, pas pour un thread.

## Choix provisoires (points encore ouverts)

- Appartenance multiple : non pour les fichiers, notes et vues ; oui pour
  les apps et les agents.
- Pas de hub « Système » ni de hub par défaut : une tâche sans
  hub reste possible, et les pages Agents, Composants et Réglages ne
  changent pas.
- Un agent n'a pas besoin d'être membre d'un hub pour y travailler.
- Lanceur et basculeur : inchangés (la suppression reste à trancher).
- Le mot : **Hub** à l'écran (« ton hub Lisbonne »), `hub` dans le code,
  choisi par Maxence le 10 décembre 2026 (provisoirement `context` dans la
  PR 59).
