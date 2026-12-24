# Settings › Safety : la sécurité réglable

Chacun place son curseur entre contrôle et tranquillité. Les étiquettes
`private` et `untrusted` (voir [etiquettes.md](etiquettes.md)) restent
**toujours calculées, montrées et auditées** ; ce qu'elles déclenchent, et ce
que les agents font seuls, se règle case par case dans Settings › Safety.
Décision 45. Code : `crates/hubio-core/src/safety.rs` ; page :
`ui/src/lib/components/SafetySettings.svelte`.

## Profils

| Profil | Pour qui |
|---|---|
| Strict | plus de demandes ; rien de privé ni de non fiable dans le nuage |
| Balanced | le défaut d'une installation neuve : le comportement historique de Hubio, case par case (des tests le vérifient) |
| Open | tout permis, dans le nuage aussi, mémoire comprise, et jamais de passage au modèle local de lui-même (ni plafond, ni quota, ni hors ligne : Maxence, 16 décembre) ; les cases rouges restent à « ask »/« deny » tant que l'utilisateur ne les lève pas (une confirmation, `lift_red`) |

Changer une case fait passer en « Custom » (`overrides` par-dessus le
profil) ; choisir un profil efface les cases changées à la main. Les profils
sont dans le code : une case ajoutée plus tard prend la valeur du profil.

## Les cases

| Case | Ce qu'elle décide | Strict | Balanced | Open |
|---|---|---|---|---|
| `base.write` | créer, modifier, déplacer des fichiers | ask | ask | allow |
| `base.new_docs` | créer un doc ou un tableau neuf dans `~/Documents/Docs` ou `~/Documents/Tables`, et continuer celui que le thread vient de faire tant que personne d’autre ne l’a changé (jamais par-dessus un fichier ; après un contenu non fiable, `untrusted.write` décide ; un agent connecté de l'extérieur suit `base.write`) | ask | allow | allow |
| `base.delete` | mettre un fichier à la corbeille | deny | deny | allow |
| `base.shell` | lancer une commande dans le bac à sable | deny | ask | allow |
| `base.delegate` | lancer un thread | ask | allow | allow |
| `base.apps` | créer une app (sans droits avant approbation) | ask | allow | allow |
| `base.hubs` | créer, changer, remplir un hub, y rattacher un thread | ask | ask | allow |
| `base.hub_messages` | Hubio écrit d'un hub à sa conversation dans un autre (`hub_message`), et la réponse revient | ask | ask | allow |
| `base.agents` | créer, changer, supprimer un agent ; installer un composant | ask | ask | allow |
| `base.network` | envoyer au réseau | deny | ask | allow |
| `untrusted.write` | écrire après un contenu non fiable (règle 2) | ask | ask | allow (rouge) |
| `untrusted.shell` | lancer une commande après un contenu non fiable | deny | ask | allow (rouge) |
| `untrusted.destructive` | supprimer, `exec`, déléguer après un contenu non fiable (règle 3) | deny | deny | allow (rouge) |
| `untrusted.agents` | agents et composants après un contenu non fiable | deny | ask | allow (rouge) |
| `untrusted.network` | réseau après un contenu non fiable | deny | ask | allow (rouge) |
| `untrusted.undo` | défaire ses changements après un contenu non fiable | ask | ask | allow |
| `untrusted.hubio_read` | Hubio lit lui-même un contenu non fiable (`os_open` : doc d'agent, téléchargement, thread qui a lu le Web) ; sa tâche prend l'étiquette et ne délègue plus pour le reste du tour (règle 3). `deny` : il confie la lecture à un thread | deny | allow | allow |
| `private.network` | réseau d'une tâche privée (règle 1) | deny | ask | allow (ambre) |
| `both.network` | réseau d'une tâche privée et non fiable (règle 4) | deny | deny | allow (rouge) |
| `model.private` | modèle d'une tâche privée : `local_only` / `cloud` (ex-`private_local`) | local_only | local_only | cloud (ambre) |
| `model.untrusted` | modèle d'une tâche non fiable : `local_only` / `local_first` / `cloud` | local_only | local_first | cloud |
| `model.both` | modèle d'une tâche privée et non fiable : `deny` / `local_only` / `cloud` | deny | local_only | cloud (ambre, rouge si une sortie non fiable est à allow) |
| `model.spend_cap` | plafond de dépense du jour atteint : `stop` / `switch_to_local` | stop | switch_to_local | stop |
| `model.quota` | le fournisseur refuse pour quota (HTTP 429) : `wait` / `switch_to_local` / `stop` | switch_to_local | wait | wait |
| `model.offline` | le nuage est injoignable : `wait` / `switch_to_local` / `stop` | switch_to_local | wait | wait |

Le profil règle aussi Settings › Memory (décision 44, `docs/memoire.md`) :
Strict = `write: ask`, `recall: confirmed` ; Balanced = `explicit`, `user` ;
Open = `explicit`, `all`. Un souvenir privé rappelé rend la tâche privée :
la case `model.private` décide alors s'il part dans le nuage. Un souvenir non
fiable n'est jamais rappelé, quel que soit le profil.

Quand plusieurs cases s'appliquent (tâche privée et non fiable), la plus
stricte gagne : `both.network`, `private.network` et `untrusted.network`
ensemble ; `model.both` à `cloud` laisse encore jouer `model.untrusted`.

Les autres capabilities gardent leur défaut fixe (`policy::default_for`) :
lire, modèle local, outils WASM, undo, `exec` hors `fs`.

- `local_only` sans modèle local : pour une tâche privée, la carte « Send
  this task to the cloud model » (décision de Maxence du 13 décembre) ; pour
  une tâche seulement non fiable, un refus. `local_first` : le local s'il
  existe, sinon le nuage.
- Dans la conversation d'un hub (ou celle hors des hubs), un oui vaut encore, pendant une heure après
  le dernier échange, pour les fichiers que la carte nommait (`cloud_still_agreed`), comme
  pour le thread que Hubio lance alors et ce qu'il rapporte : la suite ne
  redemande que si elle lit autre chose de privé (un autre fichier,
  une recherche, une liste), du non fiable, ou après un non, même donné à un
  thread. Ni pour une routine, ni en Strict.
- Un appel de modèle ne sait pas « demander » : les cases du modèle n'ont pas
  de valeur `ask`.
- Le lieu ne passe toujours que du nuage vers le local au cours d'une tâche.

## Rouge et ambre

- **Rouge, la prise de contrôle** : une case qui relâche ce qu'un contenu non
  fiable peut faire (plus ouverte que Balanced), et `model.both` à `cloud`
  dès qu'une sortie d'une tâche non fiable est à `allow`. Le cœur refuse de
  l'enregistrer sans `confirm_red` ; la réponse liste alors les cases et leur
  risque (`needs_confirmation`), et rien ne change.
- **Ambre, la vie privée** : le contenu part chez le fournisseur (tâche
  privée vers le nuage, mémoire dans le nuage).

## Ce qui ne se règle pas

- Un agent ne change aucun réglage : `get_safety` et `set_safety` sont
  réservés à l'interface de l'utilisateur.
- Une capability non déclarée dans le manifeste est refusée ; le calcul et
  l'affichage des étiquettes, la règle 6 (un fichier écrit hérite des
  étiquettes) et `relabel_task` ne changent pas.
- Un plan approuvé (règle 5) lève seulement la case non fiable de l'action
  quand elle est à `ask` : le cœur rejuge l'étape avec cette seule case
  ouverte, **toutes les étiquettes gardées** (avant S3, il retirait
  `untrusted` de la tâche avant de durcir). Jamais un `deny` réglé par
  l'utilisateur, ni une sortie de la machine, ni une case du modèle. La
  règle 3 (`untrusted.destructive` à `deny`) cède seulement pour un plan
  approuvé avant le contenu non fiable, et seulement si ce refus n'est pas un
  choix de l'utilisateur (profil Strict, ou case réglée à la main). En
  Balanced, ce refus est celui du profil : un plan approuvé avant le contenu
  non fiable le lève, comme avant S3 ; pour l'empêcher, choisir Strict.
- Les accords d'une carte (« for this task », « in this hub », « Always »)
  ne lèvent que la base ; les cases d'étiquettes s'appliquent après eux.
- Une réponse du modèle ne charge aucune ressource distante en s'affichant :
  le shell refuse tout Web tiers à l'accueil (`load_web_resource`), une
  image Markdown piégée ne part pas.

## Bascule vers le modèle local (S4)

Le lieu ne passe toujours que du nuage vers le local, jamais l'inverse.

- **Quota (`model.quota`) et hors ligne (`model.offline`)**, après un appel
  au nuage qui échoue : `wait` (Balanced, Open) laisse la boucle réessayer
  le nuage (1 s, 4 s, 16 s) ; `switch_to_local` passe la tâche au modèle
  local, s'il existe et que l'agent peut l'appeler (événement
  `model_fallback`, audit `model_switched`), et la boucle refait l'appel
  aussitôt (`ModelError.fallback`, sans compter un essai) ; sinon, comme
  `wait` ; `stop`
  arrête la réponse (l'erreur ne se réessaie plus). Le quota, c'est une
  réponse HTTP 429 (`ModelError.quota`) ; hors ligne, un échec avant
  d'avoir joint le fournisseur (connexion, TLS), pas `hubio-modeld`.
- **Sources (Settings › Safety › Model sources)** : une tâche dans un hub
  (`hub:<id>`) ou que fait un agent (`agent:<id>`) passe au modèle local,
  avant le plafond de dépense. `local_first` : le local s'il existe (et
  permis à l'agent), sinon le nuage ; `local_only` : sinon refusé, sans
  carte « Let the cloud model read … » (qui nomme les fichiers lus). La plus stricte gagne.
  `set_safety` prend `model_sources` ; `get_safety` les rend ; audit
  `model_source_added` / `model_source_removed`. **Pour un dossier**, on le
  marque `private` dans les sources d'étiquettes, avec `model.private` à
  « local only » : l'étiquette suit le contenu (fichiers écrits, suites du
  thread, historique du hub, mémoire), ce qu'une source « dossier » ne
  saurait pas faire (essayé puis retiré après relecture).
- **Jamais de local** : le profil Open ne passe jamais au local de lui-même
  (plafond à `stop`, quota et hors ligne à `wait`, privé et non fiable
  dans le nuage) ; seule une source ajoutée par l'utilisateur l'y fait
  passer. Choisir « On this machine » dans Settings › Models reste
  un choix à part.

## Exceptions (S3)

Settings › Safety › Exceptions liste les règles `[[rule]]` : celles de
`policy.toml`, verrouillées (« Set by policy.toml »), puis celles de
l'interface, qu'on ajoute et retire. Une exception vise une capability (et ce
qu'elle couvre), pour tous les agents ou pour un seul (`agent`, l'id du
composant). Elles passent avant les cases de base ; parmi celles qui couvrent
une demande, la plus stricte gagne, d'où qu'elle vienne ; les étiquettes
s'appliquent après.

**« Always » sur une carte d'accord** ajoute une exception `allow` pour cet
agent et chaque capability exacte qui demandait (`resolve` avec
`decision: "always"`). Pas de « Always » :

- sur une carte posée par une étiquette (`label_card` dans
  `list_pending` : une des capabilities, permise sans étiquette, serait
  durcie par les étiquettes de la tâche) ; « in this hub » non plus, le cœur
  refuse les deux. Un clic ne doit pas faire croire que la prochaine fois
  passera, ni rendre silencieuse une tâche sans étiquette ;
- pour un plan, un rattachement à un hub, un rangement dans un hub par un
  autre agent que Hubio, la mémoire, la carte « Let the cloud
  model read … » ;
- pour une demande directe (`request_capability`, dont l'agent choisit la
  portée) ou une portée ou une action ouverte (`*`) ;
- quand il ne changerait rien (règle plus stricte de `policy.toml`,
  exception déjà là pour cette action, rien qui demandait) : le cœur le dit.

Une exception ne peut pas non plus permettre (`allow`) ce que le cœur
redemande toujours : rattacher à un hub, ranger dans un hub pour un autre
agent que Hubio, la mémoire. Les exceptions d'un agent tombent quand il est
modifié, mis à jour ou supprimé (`safety_rules_purged`), comme ses accords
de hub.

## Sources d'étiquettes (S3)

Settings › Safety › Label sources montre d'où viennent `private` et
`untrusted` : les sources du système (`~` privé, `~/Downloads` non fiable) et
celles de `policy.toml`, verrouillées, puis celles de l'interface. Une
source vise un dossier sous `~` (jamais `~` entier), y marque ou y retire
`private` et `untrusted` ; le dossier le plus précis gagne, et à dossier
égal, celle de l'interface. Les étiquettes posées sur un fichier écrit par
une tâche (règle 6) ne se retirent pas, et une tâche garde les étiquettes
qu'elle a déjà.

- Retirer `untrusted` d'un dossier est **rouge** : `set_safety` demande
  `confirm_red` (`needs_confirmation` avec `label:<dossier>`).
- Retirer `private` est **ambre**.
- Retirer une source de l'interface qui marquait un dossier ne demande pas
  de confirmation : c'est l'utilisateur qui l'avait ajoutée.

`set_safety` prend `rules` et `labels`, qui remplacent les listes de
l'interface ; `get_safety` rend `rules` et `label_sources` avec leur
`origin` (`system`, `policy.toml`, `settings`). Audit :
`safety_rule_added` / `safety_rule_removed` (avec `request` pour « Always »),
`label_source_added` (avec `red`) / `label_source_removed`.

## Où c'est gardé

Si `settings.json` devient illisible (disque abîmé), il est mis de côté
(`settings.json.unreadable`), la sécurité repart en Strict et aucune
conversation n'est effacée. Les exceptions et sources d'étiquettes ajoutées à
la main sont à refaire (la copie les garde). C'est audité (`settings_unreadable`). De même, un
`components.json` illisible désactive tout ce qui ne vient pas du système.

`<state>/settings.json`, clé `safety` : `{ profile, lift_red, overrides }`,
qui passe devant `[safety]` de `policy.toml` ; clé `exceptions` :
`{ rules, labels, model_sources }`, qui s'ajoutent à `[[rule]]` et `[[label]]` de
`policy.toml`. `[models] private_local = false`
(ancien réglage) devient `model.private = "cloud"`, et `private_local` suit
ensuite la case (la tuile « Keep private tasks on this machine » de Settings ›
Models la change aussi). Chaque changement est audité :
`safety_profile_changed`, puis une ligne `safety_changed` par case (valeur,
avant, rouge ou non).

Les raisons des décisions citent la case (`Settings › Safety ›
untrusted.write`) ; `list_pending` les rend dans `why`, et la carte d'accord
renvoie à la ligne (`#/settings?section=safety&cell=…`).

## Démo

`cargo dev demo --safety open` (ou `HUBIO_SAFETY=open`) pose Open ;
`open-all` lève aussi les cases rouges ; `strict`, `balanced`. Sans l'option,
le profil choisi reste. Choisir un modèle dans le nuage n'implique jamais
Open.

## Plus tard

Étiquettes par hub et par app (reste de S3). Des cases plus fines pour la
mémoire.
