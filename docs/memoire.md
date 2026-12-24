# La mémoire de Hubio

Hubio se souvient de l'utilisateur d'une conversation à l'autre : des faits
et des préférences durables (« Prefers one folder per course », « Is
preparing a calculus exam in January »). C'est le lot M1 de la proposition
« Mémoire et RAG natifs » (décision 44). Code :
`crates/hubio-core/src/memory.rs`, outils `crates/hubio-tools/src/memory.rs`.

Ce qui a un nom et un format (prénom, téléphone, ville…) va dans les champs
du profil, dans la même base : voir [profil.md](profil.md).

## Où

`<state>/memory.db` (SQLite, dossier d'état 0700). Au contraire de
`index.db`, c'est une base **source** : on ne peut pas la recalculer.
Chaque souvenir : un texte court (400 caractères au plus), une sorte
(`fact`, `preference`), le hub dont il parle, son origine, la tâche et
l'appel qui l'ont écrit, **ses étiquettes**, s'il est confirmé par
l'utilisateur, et ses dates. 500 souvenirs au plus.

| Origine | Qui |
|---|---|
| `user` | écrit ou réécrit par l'utilisateur dans Settings › Memory |
| `chat` | retenu par Hubio pendant une demande de l'utilisateur |
| `wake` | retenu par Hubio réveillé par un thread |
| `outside` | écrit ou corrigé par un agent connecté (Settings › Connected agents) |
| `connected` | de même, quand l'utilisateur a choisi de ne pas relire ce que cet agent écrit : rappelé comme `chat` |

La durée de conservation de l'historique (Settings › Privacy) ne s'y
applique pas : un souvenir reste jusqu'à ce qu'on l'oublie. Elle s'applique
à ce qui sert à défaire : la ligne d'avant une correction de Hubio (table
`memory_history`) et les souvenirs que Hubio a mis de côté, effacés au
démarrage quand les journaux qui permettaient de les défaire sont partis.

Pas de WAL (`journal_mode=DELETE`, `secure_delete`) : un texte effacé ne
traîne pas dans un fichier à côté. Les identifiants ne reviennent jamais
(`AUTOINCREMENT`). Si la base ne s'ouvre pas, la mémoire est
**indisponible** (outils en erreur, Settings le dit) plutôt que gardée en
mémoire vive pour se perdre au redémarrage ; des réglages illisibles
éteignent la mémoire.

## Qui écrit

Hubio (`org.hubio.assistant`), avec quatre outils :

| Outil | Droit | Effet |
|---|---|---|
| `memory_save` | `memory:*:write` | retient un fait ou une préférence (sans doublon) |
| `memory_update` | `memory:*:write` | corrige un souvenir ; il n'est plus « confirmé » |
| `memory_forget` | `memory:*:delete` | met un souvenir de côté (défaisable) |
| `memory_read` | `memory:*:read` | relit la mémoire, avec les identifiants `m<n>` |

Un agent connecté (Settings › Connected agents) reçoit ces outils si
l'utilisateur a ouvert la mémoire pour lui. Ce qu'il écrit ou corrige a
l'origine `outside` : Hubio ne le rappelle pas et n'en lit pas le texte tant
que l'utilisateur ne l'a pas confirmé.

Les autres agents de Hubio ne les ont pas : un thread dit à Hubio ce qui mérite d'être retenu, et
les consignes de Hubio lui font demander l'utilisateur avant de retenir ce
qu'il n'a lu que dans un fichier ou un thread.

Politique : `memory:…` est autorisé par défaut, le réglage est l'accord, et
tout changement d'un agent se défait (`changes_undo`, « Undo changes »).
Le réglage « Ask me each time » remet chaque écriture à « demander ». Les
étiquettes durcissent comme ailleurs : une tâche non fiable demande pour
écrire (règle 2) et ne peut pas oublier (règle 3).

## Étiquettes

Un souvenir prend les étiquettes de la tâche qui l'écrit, gardées dans la
base (la carte des fichiers écrits, elle, s'efface avec les journaux). Une
correction les ajoute, jamais ne les retire. Seul l'utilisateur en fait un
souvenir à lui, en réécrivant son texte dans Settings › Memory (sans
étiquette, confirmé). Confirmer garde les étiquettes.

- Une tâche dont l'utilisateur a retiré l'étiquette « non fiable »
  (`relabel_task`) écrit quand même un souvenir non fiable, comme le rappel
  de la conversation ignore sa réponse.
- « Already remembered » ne compare qu'aux souvenirs que la tâche pourrait
  lire sans changer d'étiquette : il ne trahit pas un souvenir privé.
- `memory_read` rend un souvenir non fiable par son identifiant seulement,
  jamais son texte (comme `os_search`) ; ce qu'il rend de privé rend la
  tâche privée.
- Un souvenir non fiable n'est **jamais** rappelé d'office, quel que soit
  le réglage.

## Rappel d'office

Au début de chaque demande, le cœur rend à Hubio (`hub_history`, champ
`memory`) les souvenirs que le réglage permet, les plus récents d'abord,
environ 1 500 jetons au plus. L'agent les ajoute à ses consignes sous
« What you know about the user », présentés comme des docs, jamais des
consignes.

| Réglage (`recall`) | Rappelé d'office |
|---|---|
| `confirmed` | ce que l'utilisateur a écrit ou confirmé |
| `user` (défaut) | en plus, ce que Hubio a retenu pendant une demande sans étiquette |
| `all` | tout souvenir fiable, privé compris : la tâche devient privée (`labels_added`), et le lieu du modèle suit `private_local` et la carte « Send to … ? » |
| `off` | rien : Hubio relit sa mémoire avec `memory_read` |

## L'interface

- **Settings › Memory** : activer, quand Hubio retient (« When it is
  clear » ou « Ask me each time »), ce qu'il rappelle, la liste des
  souvenirs avec leur origine, leurs étiquettes et s'ils sont rappelés ;
  ajouter, modifier, confirmer, oublier, tout oublier.
- **« Noted: … »** sous une réponse : tiré de l'événement d'un
  `memory_save` réussi, jamais du texte du modèle, avec « not recalled
  automatically » quand le résultat de l'outil le dit (`recalled`). Le lien
  ouvre Settings › Memory.
- Un souvenir non fiable ne se confirme pas (le réécrire) ; les souvenirs
  mis de côté par Hubio s'affichent à part : « Restore » ou « Forget for
  good ».
- Seul un passage de Hubio dans une conversation écrit : un passage pour le
  Home (`purpose`) peut seulement relire.

## Oublier

« Forget » dans Settings efface la ligne pour de bon (pas d'annulation,
`secure_delete`). La conversation d'où le souvenir vient n'est pas touchée
(choix de Maxence) : son texte reste dans le journal (chiffré) et l'index
jusqu'à la fin de sa conservation. L'audit ne garde jamais le texte d'un
souvenir, seulement son identifiant : ni l'entrée d'annulation (qui pointe
une version de `memory_history`), ni la raison donnée à l'appel d'un outil
`memory_*`. Si le résultat d'un outil ne peut pas être journalisé, le
changement est défait aussitôt (il ne se déferait plus).

## Pas encore

- Le texte de `memory.db` est en clair (comme `index.db`), alors que les
  blocs du journal sont chiffrés.
- Les souvenirs ne sont pas encore au catalogue (`os_search`, Super+K) :
  lot M2, avec la recherche par le sens.
- L'extraction automatique après chaque conversation (profil Open) et les
  épisodes : lot M3.
- Les profils Strict / Balanced / Open viendront avec la sécurité
  réglable ; les réglages de la mémoire en sont des cases.
