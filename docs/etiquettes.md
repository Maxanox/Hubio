# Étiquettes : contrôle de flux d'information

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
| Un fichier écrit par une tâche étiquetée | les étiquettes de la tâche, qu'aucune règle ne retire |
| La description de la tâche, l'`AGENTS.md` et les compétences installées | aucune |
| Les règles `[[label]]` de l'utilisateur | celles qu'elles ajoutent ou retirent |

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

Seul l'utilisateur peut en lever une : méthode `relabel_task` (bouton
« Lever » dans l'interface), avec une raison. C'est journalisé
(`label_removed`) et audité. Toucher de nouveau une source étiquetée remet
l'étiquette.

## Règles imposées

Appliquées après la politique ordinaire (manifeste, autorisations « pour
cette tâche », règles, défauts). Elles ne peuvent que durcir un verdict.

| # | Condition | Effet |
|---|---|---|
| 1 | Tâche `private` | Modèle dans le nuage ou sortie réseau : « demander » au mieux |
| 2 | Tâche `untrusted` | Toute écriture permise (règle `allow` ou « pour cette tâche ») redevient « demander », avec la source du contenu non fiable. Les lectures restent permises |
| 3 | Tâche `untrusted` | `delete`, `exec`, `delegate` : refusés, même avec une règle `allow` |
| 4 | Tâche `private` et `untrusted` | Toute sortie de la machine est refusée, sans demande |
| 6 | Écriture par une tâche étiquetée | Le fichier produit porte les étiquettes de la tâche |

La règle 5 (une action d'un plan approuvé avant l'arrivée de `untrusted`
reste permise) vient avec le plan approuvé, étape 8.

## Routage du modèle

L'agent demande un palier, jamais un lieu. Le cœur choisit le lieu :

| Situation | Lieu |
|---|---|
| Préférence locale (défaut), ou nuage non déclaré, ou non autorisé | local |
| `prefer = "cloud"`, `model:cloud:invoke` déclarée et autorisée, tâche non privée | nuage |
| Tâche `private` | local |
| Tâche `private`, pas de modèle local (`local = false`) | refusé : l'utilisateur peut lever `private` |
| Tâche `private` et `untrusted`, pas de modèle local | refusé, sans demande |

Le lieu est fixé au premier appel et ne change que du nuage vers le local.

```toml
# policy.toml
[[rule]]
capability = "model:cloud:invoke"
decision = "allow"

[models]
prefer = "cloud"   # défaut : "local"
local = true       # la machine a-t-elle un modèle local ?
```

## Limites connues

- L'étiquette de tâche est collante : une tâche qui a lu `~/Downloads`
  demande un accord pour chaque écriture jusqu'au bout. Le plan approuvé
  (étape 8) et le découpage en tâches sont les réponses prévues.
- Les étiquettes des fichiers écrits sont reconstruites depuis les journaux
  des tâches : elles suivent leur durée de conservation (30 jours). Les
  attributs étendus des fichiers viendront plus tard.
- Un dossier listé ne prend pas les étiquettes des fichiers écrits dedans.
