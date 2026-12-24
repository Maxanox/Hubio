# Le catalogue de l'OS

Hubio doit tout savoir de l'OS et tout y retrouver vite (décision 37). Le
cœur tient pour cela **une carte de tout ce qui existe et des liens entre
ces choses**, dans `<state>/index.db`, à côté de l'index des conversations
([stockage.md](stockage.md)). Code : `crates/hubio-core/src/catalog.rs`.

## Ce qu'il contient

Une ligne par chose (table `entity`), nommée par sa **référence**
`genre:clé` :

| Genre | Référence | D'où elle vient |
|---|---|---|
| `hub` | `hub:<id>` | `hubs.json` |
| `app`, `agent`, `service` | `app:org.hubio.docs` | les composants chargés |
| `thread` | `thread:<tâche de départ>` | le journal des tâches |
| `doc` | `note:~/Documents/Docs/a.md` | le dossier des docs, et les étiquettes des hubs |
| `file` | `file:~/Documents/x.pdf` | les membres des hubs |

Chaque ligne garde un titre, un détail cherchable (la description d'un
hub, ce qu'un agent sait faire), un état (`archived`, `disabled`), des
dates, qui l'a créée ou rangée (`user`, un agent, une app), sa provenance
(`system`, `user`, `external`), ses **étiquettes** (`private`,
`untrusted`) et sa portée (le chemin, le hub ou le composant qui sert à
vérifier les droits), plus le dernier usage noté par l'interface.

Seuls le titre et le détail sont cherchables : ni le chemin d'un fichier,
ni l'identifiant d'un composant (sinon « docs » ferait sortir toutes les
docs, et « hubio » tous les agents).

Les étiquettes d'une ligne disent d'où vient **son titre** :

| Genre | `private` | `untrusted` |
|---|---|---|
| fichier, doc | celles de son chemin | celles de son chemin (téléchargé, ou écrit par une tâche non fiable) |
| hub | non | un agent autre que Hubio l'a nommé (`agent_named`) |
| app, agent, service | non | venu d'ailleurs (`external`) |
| thread | celles de ses tours et de la tâche qui l'a lancé | de même |

Les liens (table `edge`) sont typés et vont dans un sens :

| Lien | De | Vers |
|---|---|---|
| `contains` | un hub | une app, un agent, un fichier |
| `tags` | un hub | un doc |
| `has_thread` | un hub | un thread |
| `runs` | un agent | un thread |

Le texte (titre et détail) est dans une table FTS5 (`entity_text`).

## Une vue, toujours à jour

Le catalogue n'est la source de rien : les hubs, les composants, les tâches
et les fichiers restent la vérité. Le cœur recalcule les lignes depuis son
état et **rapproche** la base : ce qui est neuf ou a changé est réécrit, ce
qui a disparu est effacé (une empreinte par ligne évite de réécrire ce qui
n'a pas bougé). Perdu ou d'une autre version, il se refait.

Toute requête au cœur qui n'est pas une recherche marque le catalogue « à
revoir » ; il est rapproché juste avant d'être interrogé. Aucun chemin
d'écriture ne peut donc l'oublier. Pour ce qui change hors du cœur, la date
du dossier des docs est regardée à chaque recherche (un doc créé,
renommée ou effacée ailleurs est vue aussitôt).

**Conservation.** Le titre d'un thread est sa demande : passé la durée de
Settings › Privacy, il devient « Thread N ». Le catalogue est rapproché au
démarrage et dès que la durée change, et un texte remplacé ou effacé quitte
vraiment le fichier (FTS5 optimisé, WAL tronqué), comme pour l'index des
conversations.

## Le contenu des docs et des fichiers

`crates/hubio-core/src/content.rs` (décision 38). Deux tables de plus dans
`index.db` : `doc` (un fichier sous `~` : chemin, date, taille) et
`doc_text` (FTS5, son texte).

- **Quoi** : tout le dossier personnel, sauf les fichiers et dossiers
  cachés, les liens symboliques (jamais suivis : chaque dossier est ouvert
  depuis celui qui le contient, et ce qui est ouvert doit être l'entrée
  vue), quelques dossiers de build (`node_modules`, `target`…) et le
  dossier d'état s'il est sous `~` ; 8 niveaux, 20 000 fichiers texte et
  20 000 autres au plus, les moins profonds d'abord. Chaque fichier a sa ligne dans le catalogue
  (cherchable par son nom, même hors de tout hub). Le texte est indexé pour
  les docs et les fichiers texte (Markdown, texte, CSV, JSON, code… par
  l'extension) : les 256 premiers Kio, s'ils sont bien du texte. Pas encore
  les PDF ni les documents bureautiques.
- **Hors du verrou du cœur** : un fil à part (`Core::watch_files`, lancé
  par `hubiod`) parcourt (dates et tailles), relit seulement ce qui a
  changé, et écrit avec sa propre connexion, par petites transactions. Il
  dit au cœur que la liste a changé (un compteur) ; le cœur relit alors la
  liste, pas les fichiers.
- **À jour** : rattrapage au démarrage (dates et tailles comparées à la
  base), puis surveillance des dossiers parcourus (inotify, un dossier à la
  fois : pas les dossiers cachés) ; un parcours suit chaque rafale
  d'écritures (au plus un toutes les deux secondes ; un fichier qui change
  sans cesse n'est relu que toutes les trente secondes), et toutes les
  cinq minutes à défaut. Un texte effacé ou réécrit quitte la base et son
  journal (FTS5 `secure-delete`, WAL tronqué).
- **Les étiquettes** restent celles du chemin au moment de chercher. Pour
  l'utilisateur (Super+K), un résultat trouvé par son contenu porte
  `match: "content"` et un extrait (`snippet`). Pour un agent, **jamais
  d'extrait** : Hubio apprend qu'un doc ou un fichier parle de ce qu'il
  cherche (`match: "content"`), et l'ouvre avec `os_open`, qui vérifie les
  droits et étiquette la tâche. Chercher n'étiquette donc toujours pas.
  Pour qu'il n'en tire pas plus : un agent cherche dans le contenu par
  **mots entiers** d'au moins trois lettres (par préfixes, il devinerait
  lettre après lettre des mots qu'il ne connaît pas), et ce qui n'est pas
  fiable ne sort jamais par son contenu. Reste, choix assumé comme pour les
  noms : il apprend qu'un fichier privé contient les mots entiers qu'il a
  lui-même cherchés.
- Le texte est en clair dans `index.db` (dossier d'état en 0700), comme
  celui des conversations.

## Chercher

Méthodes de l'utilisateur :

- `os_search {query, kinds, hub, limit}` : `items`, les choses qui
  correspondent (mots cherchés comme préfixes, le titre compte plus que le
  détail, ce qui a servi dernièrement passe devant), filtrées par genre et
  par hub (un hub archivé n'en sort pas) ; `conversations`, ce que l'index trouve dans le texte des
  conversations. Sans `query` : les plus récentes. « Tout ce que contient ce
  hub » est `os_search {hub}`. Les hubs dont le nom ou la description
  ressemble à un mot cherché sortent aussi (sans accents : « mathématiques »
  trouve « Maths courses »), devant si `kinds` demande des hubs, après les
  résultats exacts sinon ; pour un agent, jamais un hub dont le nom n'est
  pas fiable.
- `os_related {ref, rel, kinds, limit}` : ce qui est lié à une chose, dans
  les deux sens (`direction` : `out` ou `in`).

- `os_map` : tout le catalogue rangé par lieux, pour la page Map
  ([map.md](map.md)).

Super+K y cherche les docs, les fichiers (par leur nom et par leur
contenu, avec l'extrait) et les agents de tout l'OS, en plus du texte des
conversations. Un fichier hors de tout hub amorce une question à Hubio
(avec son chemin, ou sa seule référence `<Item>` s'il n'est pas fiable).

## Les outils de Hubio

Hubio (et lui seul : `os:*:read`) interroge le catalogue par trois outils,
déclarés dans `crates/hubio-tools/src/os.rs` et exécutés par le cœur
(`crates/hubio-core/src/os_tools.rs`) :

| Outil | Droit | Rôle |
|---|---|---|
| `os_search {query, kinds, hub, limit}` | `os:*:read` | Chercher dans tout l'OS, conversations comprises |
| `os_related {id, rel, kinds}` | `os:*:read` | Suivre les liens d'une chose |
| `os_open {id}` | `os:*:open`, plus le droit de lire ce qui est ouvert | Lire un doc, un fichier, un hub, les échanges d'un thread, la fiche d'un composant |

Chaque chose est rendue avec un **identifiant opaque** (`id` : `x` et seize
chiffres hexadécimaux, tirés de sa référence : stable, et il ne dit rien du
nom). Dans une réponse, `<Item id="x…"/>` devient une pastille : c'est
l'interface qui retrouve le nom, auprès du cœur.

**Savoir où est tout, sans tout lire.** Une tâche qui lit du contenu non
fiable ne peut plus déléguer (règle 3 de [etiquettes.md](etiquettes.md)) :
si Hubio lisait un fichier téléchargé, il ne pourrait plus lancer de
thread. Donc :

- Une chose **non fiable** (son nom ne vient ni de l'utilisateur ni de
  Hubio) n'est rendue à un agent qu'**en référence** : son `id`, son genre,
  ses dates, ses hubs. Ni son nom ni son chemin : un nom de fichier peut
  porter une consigne. Chercher n'étiquette donc pas la tâche.
- Un orchestrateur **n'ouvre ce qui n'est pas fiable que si Settings ›
  Safety › `untrusted.hubio_read` le permet** (Balanced et Open ; décision
  60). Il le fait quand l'utilisateur veut savoir ce que dit la chose (« dis
  moi ce qu'il y a » après un thread qui a cherché sur le Web) : sa tâche
  prend l'étiquette, la sortie le lui rappelle (`note`), et la règle 3 lui
  retire la délégation pour le reste du tour. Lire ne relâche donc rien :
  c'est le même risque qu'un réveil par un thread non fiable, dont la tâche
  porte déjà les étiquettes du thread. Sous Strict (`deny`), le cœur refuse
  avant toute étiquette et lui dit de confier la lecture à un thread, à qui
  il passe l'`id`. L'agent généraliste a `os_open` pour cela (et
  `fs:~/Downloads:read`) : c'est lui qui devient non fiable.
- `os_open` prend l'`id`, une référence (`thread:50`), un numéro de thread
  (`50`, `#50`, d'une suite aussi) ou un chemin sous `~` (le doc, sinon le
  fichier) : un modèle donne souvent ce qu'il a lu dans la conversation.
  La suite juge comme pour l'`id` (bornes d'un thread, droits, étiquettes).
- `os_open` exige le droit de lire ce qu'il ouvre : `fs:<chemin>:read` pour
  un fichier ou un doc, `hub:<id>:read` pour un hub, `os:*:read` pour un
  thread ou un composant. Le cœur le calcule d'après le catalogue ; la
  politique décide comme pour `fs_read`. Le contenu lu étiquette la tâche
  (un doc sous `~` : privée, donc modèle local, ou nuage selon
  `private_local`).
- Les noms et chemins de ce qui est fiable ne sont pas étiquetés « privé »,
  comme pour `hub_get` et `component_list` : seul le contenu l'est.
- Dans les conversations, la réponse d'une tâche non fiable (ou dont
  l'étiquette a été levée) n'est pas rendue, comme dans `hub_history` ; une
  réponse privée rend privée la tâche qui cherche.
- Un hub s'ouvre par le catalogue (ses liens, chaque chose passée par la
  même règle), jamais par `get_hub`, qui rendrait les chemins. Un dossier
  ne rend pas les noms de ses fichiers. Un lien symbolique (le fichier ou
  un dossier de son chemin) ne s'ouvre pas : il mènerait ailleurs que là où
  les droits et les étiquettes ont été jugés. `os_open` ne se met pas dans
  un plan (ses droits dépendent de ce que l'identifiant désigne).
- Ce qui n'est pas fiable et n'est ni un fichier ni un doc (un thread, un
  hub, un composant) : sous Strict, Hubio le cite et l'utilisateur l'ouvre ;
  sinon Hubio peut l'ouvrir et sa tâche prend l'étiquette (un hub non
  fiable garde quand même son nom caché : l'ouvrir apporte peu). Une
  réponse tirée d'un contenu non fiable n'est pas rendue au tour suivant
  (`hub_history`) : Hubio rouvre la chose si l'utilisateur en redemande.

Le nom d'un hub est fiable s'il vient de l'utilisateur, ou de Hubio dans
une tâche fiable (ce qu'il écrit alors, l'utilisateur l'a demandé ou
approuvé) : champ `agent_named` du hub ; un hub d'avant ce champ suit
`agent_written`, jusqu'à ce que l'utilisateur le renomme. Le nom d'un
fichier rangé par un agent n'est fiable que si le fichier existe (sinon
c'est du texte libre).

## Les threads : une recherche bornée

L'agent d'un thread peut chercher lui aussi (`os_search`, `os_related`),
avec le droit `os:task:read` au lieu de `os:*:read` : le cœur **borne** ce
qu'il voit, il ne s'en remet pas à l'agent.

- Il voit le hub de sa tâche et ce que ce hub contient ou étiquette (pas
  ses autres threads : leur titre est la demande d'un autre), et les
  fichiers et docs que son manifeste lui laisse lire (`fs:<chemin>:read`)
  **et** que la politique de l'utilisateur autorise sans demander ; un
  dossier que l'utilisateur refuse ou soumet à accord ne sort pas, même
  rangé dans le hub.
- Des autres hubs au nom fiable, il ne connaît que le nom et la description (décision
  41 : l'utilisateur lui parle de « mon hub de maths », et l'agent
  généraliste y range son doc avec `hub_add` et un accord). Leur contenu
  n'existe pas pour lui : filtrer par un autre hub, suivre ses liens ou
  l'ouvrir répond comme pour un hub inconnu.
- Rien d'autre n'existe pour lui : ni les apps et agents hors de son hub,
  ni les conversations, ni ce que les apps ont donné. Parmi les hubs
  d'une chose, seul le sien est nommé.
- Ce qui n'est pas fiable sort sans nom, le contenu se cherche par mots
  entiers et sans extrait, lire passe par `os_open` et ses droits.
- **Chercher étiquette un thread** : des noms de fichiers privés listés
  rendent sa tâche privée, comme `fs_list`. Hubio ne lit jamais de contenu
  non fiable, un thread peut en avoir lu : « privé et non fiable » doit
  alors l'empêcher de rien sortir de la machine (règle 4).

L'agent généraliste a `os:task:read`. Un outil du catalogue n'entre pas
dans un plan pour un agent borné.

## Ce que les apps donnent à chercher

`crates/hubio-core/src/app_index.rs` (décision 39). Une app déclare
`index:app:write` et donne ses propres choses au catalogue par le SDK :
`hubio.index.put(key, {title, text})`, `remove(key)`, `clear()` (outils
`index_put`, `index_remove`, `index_clear`).

- **Écrire seulement** : une app contribue, elle ne cherche pas dans l'OS.
- Chaque chose est une ligne de genre `item`, de référence
  `item:<app>/<clé>`, liée à son app (`provides`). Une app ne touche qu'à
  ses lignes ; 5000 au plus, titre de 200 octets, texte de 4000. Elles
  partent avec l'app (retirée, arrêtée, ou droit retiré).
- **Jamais fiable pour un agent** : titre et texte viennent de l'app, et de
  ce qu'elle a lu. Super+K les montre à l'utilisateur (groupe « In apps »,
  l'app s'ouvre, cherché à part pour ne pas prendre la place des docs) ;
  un agent n'en reçoit que la référence, et seulement s'il demande le
  genre `item` ; il la cite avec `<Item>` et ne peut pas l'ouvrir.
- Le catalogue est une vue : s'il est refait, l'app redonne ses choses à
  son lancement (`put` remplace).

## La ligne de temps

`crates/hubio-core/src/timeline.rs` (décision 40) : ce qui s'est passé, et
quand. Une table `moment` (et `moment_text`, FTS5) dans `index.db` :

- **Le journal d'audit**, entrée par entrée (genre, acteur, tâche, hub,
  outil, décision, premier chemin touché, et les valeurs de l'entrée pour
  la recherche ; une décision reprend la tâche et l'outil de sa demande).
  Le texte des conversations et ce qu'un agent rédige (`description`,
  `summary`, `reason`…) n'y est **pas** copié : il a sa durée de
  conservation. `audit.jsonl` reste la source et n'est pas touché ; la
  table est rattrapée par numéro d'entrée avant chaque question, et refaite
  si le journal n'est plus le même (empreinte de la dernière entrée lue).
- **Ce que l'utilisateur a ouvert** (apps, hubs, pages : `note_use`), genre
  `opened`. C'est la seule trace de l'historique des ouvertures ; elle est
  effacée passé la durée de conservation des conversations (Settings ›
  Privacy). Le journal d'audit, lui, est gardé à part.

`os_timeline {query, from_ms, to_ms, types, actor, thread, hub, limit}`
(utilisateur) rend les moments, les plus récents d'abord, chacun avec son
entrée d'audit entière. Settings › Audit log y cherche dans tout le journal.

Hubio a l'outil `os_timeline {last_hours, types, actor, thread, hub, item,
limit}` (`os:*:read`). Il ne reçoit que **des faits** : l'heure, le genre,
l'acteur (par son identifiant opaque s'il vient d'ailleurs), le thread, le
hub, l'outil, la décision, et la chose touchée par son identifiant opaque.
Seul un orchestrateur y a droit. Jamais le texte de l'entrée (un chemin, une raison
écrite par un agent), et pas de recherche par le texte. Ce que
l'utilisateur ouvre et fait est privé : l'appel rend la tâche privée.
L'agent d'un thread n'y a pas accès.

## Pas encore

Lots suivants : le texte des PDF et des documents bureautiques ; ouvrir une
chose d'app à l'endroit précis dans l'app ; la recherche par le sens,
à discuter d'abord. `hub_list` et `hub_get` rendent encore à Hubio ce
qu'un agent a écrit dans un hub (et l'étiquettent alors non fiable) : ses
consignes lui font préférer `os_search`.
