# Étiquettes, plan approuvé et annulation

C'est la défense principale de Hubio contre l'injection de prompt. L'agent et
son modèle sont traités comme des boîtes noires non fiables : le cœur ne suit
pas les données à l'intérieur du prompt, **il étiquette la tâche entière**. Ce
que la tâche a touché marque tout ce qu'elle fera ensuite. C'est grossier,
mais c'est imposé par le cœur, sans faire confiance ni à l'agent ni au modèle.

Code : `crates/hubio-core/src/labels.rs`. Conception : section 7.3 de
[architecture-harness.md](architecture-harness.md).

## Les deux étiquettes

| Étiquette | Sens | Effet principal |
|---|---|---|
| `private` | La tâche a touché des données qui ne doivent pas sortir de la machine | Modèle local seulement ; toute sortie demande un accord |
| `untrusted` | La tâche a lu du contenu que l'utilisateur n'a ni écrit ni validé | Les écritures demandent un accord, `delete`, `exec`, `delegate` sont refusés |

## D'où elles viennent

| Source | Étiquette |
|---|---|
| Tout le dossier personnel (`~`) | `private` |
| `~/Downloads` | `private` et `untrusted` |
| `~/Pictures/Screenshots` | `private` et `untrusted` : un écran montre aussi ce que d'autres ont écrit |
| Un fichier écrit par une tâche étiquetée | les étiquettes de la tâche, qu'aucune règle ne retire |
| Une consigne ou un message que l'orchestrateur écrit à un thread (`task_delegate`, `thread_forward`) | celles de sa tâche : il a pu y recopier ce qu'il a lu |
| La description d'une tâche écrite par l'utilisateur, l'`AGENTS.md` et les compétences installées | aucune |
| Les règles `[[label]]` de l'utilisateur (`policy.toml`, ou Settings › Safety › Label sources) | celles qu'elles ajoutent ou retirent |

Les règles s'appliquent de la moins précise à la plus précise : une règle sur
un sous-dossier l'emporte sur celle du dossier parent.

```toml
# policy.toml (hubiod --policy)
[[label]]
scope = "fs:~/Documents/Public"
remove = ["private"]

[[label]]
scope = "fs:~/Courrier"
add = ["private", "untrusted"]
```

## Propagation

Chaque appel d'outil porte les étiquettes des chemins qu'il touche (ses
capabilities `fs:…`), plus celles que l'outil rend lui-même. Le cœur les
ajoute à la tâche dans l'événement `tool_returned`, **avant** de rendre le
résultat à l'agent. Une tâche ne perd jamais une étiquette seule.

Exception : une capability d'écriture seule (`fs:…:write` : créer un
fichier ou un dossier neuf, destination d'un déplacement) ne propage pas les
étiquettes de son chemin. Le contenu va de la tâche vers le fichier, et
l'outil ne rend rien de ce qui était là (au plus « existe déjà »). Le
fichier écrit, lui, hérite des étiquettes de la tâche. Décision 29.

Seul l'utilisateur peut en lever une : méthode `relabel_task` (bouton
« Lever » dans l'interface), avec une raison. C'est journalisé
(`label_removed`) et audité. Toucher de nouveau une source étiquetée remet
l'étiquette.

## Règles imposées

Appliquées après la politique ordinaire (manifeste, autorisations « pour
cette tâche », règles, défauts). Elles ne peuvent que durcir un verdict.
Leurs effets se règlent dans Settings › Safety (décision 45,
[securite.md](securite.md)) ; le tableau ci-dessous est le profil Balanced,
celui d'une installation neuve.

| # | Condition | Effet |
|---|---|---|
| 1 | Tâche `private` | Modèle dans le nuage ou sortie réseau : « demander » au mieux |
| 2 | Tâche `untrusted` | Toute écriture permise (règle `allow` ou « pour cette tâche ») redevient « demander », avec la source du contenu non fiable. Les lectures restent permises |
| 3 | Tâche `untrusted` | `delete`, `exec`, `delegate` : refusés, même avec une règle `allow` |
| 4 | Tâche `private` et `untrusted` | Toute sortie de la machine est refusée, sans demande |
| 5 | Étape d'un plan approuvé, arguments identiques | Permise (voir plus bas) |
| 6 | Écriture par une tâche étiquetée | Le fichier produit porte les étiquettes de la tâche |

**Plan approuvé (règle 5).** Une étape d'un plan approuvé (outil
`plan_propose`, voir plus bas) est jugée comme telle : l'approbation vaut
« autorisé » là où la politique dirait « demander », jamais contre un refus.
La règle 2 ne joue pas pour elle quand sa case est à « ask » : l'utilisateur a
vu l'appel exact, avec l'avertissement de contenu non fiable (le cœur rejuge
l'étape avec cette seule case ouverte, toutes les étiquettes gardées). La règle 3 ne cède que pour un plan
approuvé **avant** le contenu non fiable. Les règles 1 et 4 (sorties de la
machine) restent entières.

## Plan approuvé

Un agent dont le manifeste dit `[agent] plan = "always"` (ou `"sensitive"`)
reçoit l'outil `plan_propose`. Il y met un résumé et la liste exacte de ses
actions (outil et arguments). Le cœur valide chaque étape comme un vrai
appel, calcule leurs capabilities et décide pour le bloc ; l'utilisateur voit
les étapes dans la demande et approuve une fois. Ensuite, chaque étape, à
l'identique et une seule fois, passe sans nouvelle demande. Toute autre
action redemande. Le plan est dans le journal : il survit à un redémarrage.

## Annuler

Chaque écriture enregistre de quoi la défaire (déplacement inverse, retrait
d'un fichier créé). `undo_task` (bouton « Annuler » sur une tâche arrêtée ou
en pause) les défait de la plus récente à la plus ancienne, sans jamais rien
détruire : si l'emplacement d'origine est repris, cette annulation échoue et
le dit ; un dossier n'est retiré que s'il est vide. `list_changes` donne
les écritures d'un thread tour par tour, et `undo_task` avec `op` n'en défait
qu'une : le panneau « Undo changes » d'un thread défait un changement, une
réponse ou tout le thread. `fs_trash` met un fichier
dans `~/.hubio/corbeille` au lieu de l'effacer (capability `fs:<chemin>:delete`,
refusée par défaut).

Le cœur défait aussi ses propres changements faits par un agent : app
générée créée (supprimée, et retirée de ses hubs), hub créé (supprimé),
hub changé (nom, description, archive rendus) ou rempli (`hub_add` retiré).
Une réécriture d'app ne se défait pas (sa version d'avant n'est pas gardée).

Les agents défont avec les mêmes entrées (décision 42) : `changes_list`
donne les changements du périmètre de l'agent (son thread ; pour Hubio, ses
12 dernières réponses et leurs threads), avec un identifiant
`<tâche>:<op>` et ce qui ne se défait pas ; `changes_undo` les défait du plus
récent au plus ancien et rend `undone` et `not_undone` (avec la raison).
Chaque tâche visée exige `task:<tâche>:undo`, droit implicite autorisé par
défaut et durci par les étiquettes (demandé pour une tâche non fiable).
Avant d'essayer, sans rien journaliser, le cœur laisse en place : un fichier
modifié après l'écriture de l'agent (l'utilisateur peut le défaire depuis le
thread), un hub où l'utilisateur a rangé quelque chose, une app réécrite
depuis par un autre thread, un hub changé encore depuis (renommé, ressorti
des archives…), un membre que l'utilisateur a rangé de nouveau, le
changement d'un thread qui travaille encore. Un essai qui échoue (dossier pas
vide, emplacement repris) peut être refait plus tard.

## Routage du modèle

L'agent demande un palier, jamais un lieu. Le cœur choisit le lieu :

| Situation | Lieu |
|---|---|
| Préférence locale (défaut), ou nuage non déclaré, ou non autorisé | local |
| `prefer = "cloud"`, `model:cloud:invoke` déclarée (et pas refusée par une règle), tâche non privée | nuage |
| Tâche `untrusted` non privée, nuage préféré | local s'il existe, sinon nuage |
| Tâche `private` | local |
| Tâche `private` (et peut-être `untrusted`), pas de modèle local (`local = false`) | carte « Send this task to the cloud model » (`model:cloud:private`, demandée par le cœur seul) : oui → nuage pour cette tâche, son réveil et les suites écrites par l'utilisateur ; non → refusé, sans redemander. Un contenu non fiable lu après le oui fait redemander. |
| Tâche `private`, réglage « Keep private tasks on this machine » désactivé (`private_local = false`) | comme une tâche non privée (le reste des étiquettes s'applique) |

`private_local` (page Réglages, ou `[models]` dans `policy.toml`) est activé par
défaut. C'est la case `model.private` de Settings › Safety ; les cases
`model.untrusted`, `model.both` et `model.spend_cap` règlent les autres lignes
de ce tableau (voir [securite.md](securite.md)). Désactivé, le contenu des fichiers personnels peut partir chez le
fournisseur dans le nuage : c'est le choix de l'utilisateur, pas d'un agent.

Le lieu est fixé au premier appel et ne change que du nuage vers le local.

Choisir le nuage (`prefer = "cloud"`, dans `policy.toml` ou dans la page
Réglages, voir `docs/reglages.md`) vaut accord pour `model:cloud:invoke` :
pas besoin d'écrire une règle. Une règle `deny` ou `ask` de l'utilisateur
garde le dernier mot. La page Réglages passe devant `[models]` de
`policy.toml` (`<state>/settings.json`).

```toml
# policy.toml
[models]
prefer = "cloud"   # défaut : "local"
local = true       # la machine a-t-elle un modèle local ?
```

## Limites connues

- L'étiquette de tâche est collante : une tâche qui a lu `~/Downloads`
  demande un accord pour chaque écriture hors plan jusqu'au bout. Le plan
  approuvé et le découpage en tâches sont les réponses.
- Les étiquettes des fichiers écrits sont reconstruites depuis les journaux
  des tâches : elles suivent leur durée de conservation (30 jours). Les
  attributs étendus des fichiers viendront plus tard.
- Les instructions d'un agent, le nom ou la description d'un hub écrits par
  une tâche privée (`agent_create`, `hub_update`…) ne portent pas son
  étiquette : une tâche qui les lit ensuite ne devient pas privée.
- Une recherche (`fs_search`) prend les étiquettes de chaque dossier où elle
  a trouvé un nom. Le résultat d'un outil d'un composant installé d'ailleurs
  est toujours non fiable.
- Les droits et les étiquettes se jugent sur le chemin écrit : un chemin qui
  passe par un lien symbolique est refusé. Seule exception, `~/Documents/Docs`
  peut être un lien : c'est l'utilisateur qui choisit où vivent ses docs.
- Un dossier listé ne prend pas les étiquettes des fichiers écrits dedans.
