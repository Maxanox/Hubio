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
| `app`, `agent`, `service` | `app:org.hubio.notes` | les composants chargés |
| `thread` | `thread:<tâche de départ>` | le journal des tâches |
| `note` | `note:~/Documents/Notes/a.md` | le dossier des notes, et les étiquettes des hubs |
| `file` | `file:~/Documents/x.pdf` | les membres des hubs |

Chaque ligne garde un titre, un détail cherchable (la description d'un
hub, ce qu'un agent sait faire), un état (`archived`, `disabled`), des
dates, qui l'a créée ou rangée (`user`, un agent, une app), sa provenance
(`system`, `user`, `external`), ses **étiquettes** (`private`,
`untrusted`) et sa portée (le chemin, le hub ou le composant qui sert à
vérifier les droits), plus le dernier usage noté par l'interface.

Seuls le titre et le détail sont cherchables : ni le chemin d'un fichier,
ni l'identifiant d'un composant (sinon « notes » ferait sortir toutes les
notes, et « hubio » tous les agents).

Les étiquettes d'une ligne disent d'où vient **son titre** :

| Genre | `private` | `untrusted` |
|---|---|---|
| fichier, note | celles de son chemin | celles de son chemin, ou rangé au moins une fois par un agent ou une app |
| hub | non | un agent y a écrit (`agent_written`) |
| app, agent, service | non | venu d'ailleurs (`external`), ou app écrite par un agent |
| thread | celles de ses tours et de la tâche qui l'a lancé | de même |

Les liens (table `edge`) sont typés et vont dans un sens :

| Lien | De | Vers |
|---|---|---|
| `contains` | un hub | une app, un agent, un fichier |
| `tags` | un hub | une note |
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
du dossier des notes est regardée à chaque recherche (une note créée,
renommée ou effacée ailleurs est vue aussitôt).

**Conservation.** Le titre d'un thread est sa demande : passé la durée de
Settings › Privacy, il devient « Thread N ». Le catalogue est rapproché au
démarrage et dès que la durée change, et un texte remplacé ou effacé quitte
vraiment le fichier (FTS5 optimisé, WAL tronqué), comme pour l'index des
conversations.

## Chercher

Méthodes de l'utilisateur (aucun agent n'y a accès pour l'instant) :

- `os_search {query, kinds, hub, limit}` : `items`, les choses qui
  correspondent (mots cherchés comme préfixes, le titre compte plus que le
  détail, ce qui a servi dernièrement passe devant), filtrées par genre et
  par hub (un hub archivé n'en sort pas) ; `conversations`, ce que l'index trouve dans le texte des
  conversations. Sans `query` : les plus récentes. « Tout ce que contient ce
  hub » est `os_search {hub}`.
- `os_related {ref, rel, kinds, limit}` : ce qui est lié à une chose, dans
  les deux sens (`direction` : `out` ou `in`).

Super+K y cherche les notes, les fichiers et les agents de tout l'OS, en
plus du texte des conversations.

## Pas encore

Lots suivants : les outils de Hubio sur le catalogue (avec les étiquettes,
et le contenu non fiable rendu en référence seulement) ; le contenu des
notes et des fichiers, et la surveillance des dossiers ; la recherche bornée
des threads et la contribution des apps ; la ligne de temps des usages et
l'audit ; la recherche par le sens, à discuter d'abord.
