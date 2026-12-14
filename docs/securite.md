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
| Open | tout permis, dans le nuage aussi, mémoire comprise ; les cases rouges restent à « ask »/« deny » tant que l'utilisateur ne les lève pas (une confirmation, `lift_red`) |

Changer une case fait passer en « Custom » (`overrides` par-dessus le
profil) ; choisir un profil efface les cases changées à la main. Les profils
sont dans le code : une case ajoutée plus tard prend la valeur du profil.

## Les cases

| Case | Ce qu'elle décide | Strict | Balanced | Open |
|---|---|---|---|---|
| `base.write` | créer, modifier, déplacer des fichiers | ask | ask | allow |
| `base.delete` | mettre un fichier à la corbeille | deny | deny | allow |
| `base.shell` | lancer une commande dans le bac à sable | deny | ask | allow |
| `base.delegate` | lancer un thread | ask | allow | allow |
| `base.apps` | créer une app (sans droits avant approbation) | ask | allow | allow |
| `base.hubs` | créer, changer, remplir un hub, y rattacher un thread | ask | ask | allow |
| `base.agents` | créer, changer, supprimer un agent ; installer un composant | ask | ask | allow |
| `base.network` | envoyer au réseau | deny | ask | allow |
| `untrusted.write` | écrire après un contenu non fiable (règle 2) | ask | ask | allow (rouge) |
| `untrusted.shell` | lancer une commande après un contenu non fiable | deny | ask | allow (rouge) |
| `untrusted.destructive` | supprimer, `exec`, déléguer après un contenu non fiable (règle 3) | deny | deny | allow (rouge) |
| `untrusted.agents` | agents et composants après un contenu non fiable | deny | ask | allow (rouge) |
| `untrusted.network` | réseau après un contenu non fiable | deny | ask | allow (rouge) |
| `untrusted.undo` | défaire ses changements après un contenu non fiable | ask | ask | allow |
| `private.network` | réseau d'une tâche privée (règle 1) | deny | ask | allow (ambre) |
| `both.network` | réseau d'une tâche privée et non fiable (règle 4) | deny | deny | allow (rouge) |
| `model.private` | modèle d'une tâche privée : `local_only` / `cloud` (ex-`private_local`) | local_only | local_only | cloud (ambre) |
| `model.untrusted` | modèle d'une tâche non fiable : `local_only` / `local_first` / `cloud` | local_only | local_first | cloud |
| `model.both` | modèle d'une tâche privée et non fiable : `deny` / `local_only` / `cloud` | deny | local_only | cloud (ambre, rouge si une sortie non fiable est à allow) |
| `model.spend_cap` | plafond de dépense du jour atteint : `stop` / `switch_to_local` | stop | switch_to_local | switch_to_local |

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
- Un plan approuvé (règle 5) lève une case non fiable à `ask`, jamais un
  `deny` réglé par l'utilisateur, ni une sortie de la machine. La règle 3
  (`untrusted.destructive` à `deny`) cède seulement pour un plan approuvé
  avant le contenu non fiable, comme avant.
- Les accords d'une carte (« for this task », « in this hub ») ne lèvent que
  la base ; les cases d'étiquettes s'appliquent après eux.
- Une réponse du modèle ne charge aucune ressource distante en s'affichant :
  le shell refuse tout Web tiers à l'accueil (`load_web_resource`), une
  image Markdown piégée ne part pas.

## Où c'est gardé

`<state>/settings.json`, clé `safety` : `{ profile, lift_red, overrides }`,
qui passe devant `[safety]` de `policy.toml`. `[models] private_local = false`
(ancien réglage) devient `model.private = "cloud"`, et `private_local` suit
ensuite la case (la tuile « Keep private tasks on this machine » de Settings ›
Models la change aussi). Chaque changement est audité :
`safety_profile_changed`, puis une ligne `safety_changed` par case (valeur,
avant, rouge ou non).

Les raisons des décisions citent la case (`Settings › Safety ›
untrusted.write`) ; `list_pending` les rend dans `why`, et la carte d'accord
renvoie à la ligne (`#/settings?section=securite&cell=…`).

## Démo

`cargo dev demo --safety open` (ou `HUBIO_SAFETY=open`) pose Open ;
`open-all` lève aussi les cases rouges ; `strict`, `balanced`. Sans l'option,
le profil choisi reste. Choisir un modèle dans le nuage n'implique jamais
Open.

## Plus tard

S3 : exceptions (`[[rule]]`) et sources d'étiquettes (`[[label]]`) dans
l'interface, choix « Always » sur les cartes (jamais sur une carte posée par
une étiquette), étiquettes par hub et par app. S4 : bascule selon la source,
hors ligne, quota du fournisseur. Des cases plus fines pour la mémoire.
