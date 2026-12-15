# Tables : des tableaux que les agents remplissent

Un tableau à colonnes typées, que l'utilisateur édite dans l'app Tables et
qu'un agent crée, lit et modifie par opérations typées. Décision 52.
Code : `crates/hubio-tools/src/table.rs` (outils), `components/org.hubio.tables/`
(app).

## Le format

- Un fichier `.csv` (RFC 4180 : virgules, guillemets doublés, retours à la
  ligne dans une cellule entre guillemets), une ligne d'en-tête. Rangé par
  défaut dans `~/Documents/Tables/`. Au plus 1 Mo, 64 colonnes.
- Les types des colonnes : `text`, `number`, `date` (AAAA-MM-JJ), `bool`
  (`true`/`false`), `select` (avec `options`). Gardés par le cœur dans la
  base des documents (`meta`, clé `table.columns`), pas dans le fichier.
  Un `.csv` venu d'ailleurs reçoit des types devinés à la première lecture.
- Chaque ligne est une unité de la base des documents (`docs.db`, décision
  50) : identifiant stable, auteur et version du dernier changement.
  Chaque version garde aussi les identifiants de ses lignes, ce qui permet
  de dire ce qu'un agent a changé même après un ajout ou un retrait de
  colonne.

## Les outils des agents

| Outil | Ce qu'il fait |
|---|---|
| `table_create` | crée le fichier (jamais par-dessus un autre) avec ses colonnes et ses premières lignes ; défaisable (le fichier est retiré) |
| `table_read` | les colonnes et les lignes, chacune `{id, values}` (une colonne peut s'appeler `id`) ; `search` (quelques mots), `after` (page suivante), 200 lignes par défaut |
| `table_edit` | `add_row` (`after`/`before`), `update_row` (seulement les valeurs qui changent), `delete_row`, `add_column`, `rename_column`, `delete_column` ; tout ou rien, 200 opérations au plus ; défaisable (copie d'avant gardée) |

Garde « l'utilisateur gagne », comme `doc_edit` : changer ou retirer une
ligne demande de l'avoir lue telle qu'elle est maintenant ; retirer une
colonne demande d'avoir lu tout le tableau. Sinon : refus, rien n'est écrit.

Un tableau qu'un agent crée en travaillant dans un hub est rangé dans ce
hub (comme une note écrite par `fs_write`). L'agent généraliste a les trois
outils et le droit d'écrire dans `~/Documents/Tables`.

## L'app Tables

- Les outils d'apps `table_rows` (lignes, empreinte `base` de chaque ligne,
  qui l'a changée, et avec `since` ce qu'un agent a changé depuis cette
  version : `change` `edited` avec les valeurs d'avant `before`, ou
  `added`, et `removed`) et `table_save` (mêmes opérations, chaque ligne
  changée ou retirée gardée par son `base`). `table_create` sert aussi à
  l'app.
- Une cellule s'édite sur place (clic sur la cellule active, double-clic,
  Entrée, ou taper) ; Entrée descend, Tab passe à droite, Échap annule. Une
  case oui/non bascule d'un clic. Flèches pour se déplacer ; Suppr vide la
  cellule ; le numéro de ligne sélectionne (Maj : une plage, Ctrl : une de
  plus), Suppr retire les lignes choisies.
- Le menu d'une colonne : trier (la vue seulement), renommer, ajouter une
  colonne après, la retirer (deux clics). Filtrer les lignes en haut.
- Ce qu'un agent a changé depuis la dernière visite (version vue gardée
  dans le clé-valeur de l'app, `seen-rev/<chemin>`) : un trait dans la
  marge de la ligne, la valeur d'avant barrée au-dessus de la neuve, les
  lignes retirées en fantôme à leur place ; ↺ défait une ligne, « Undo
  all » tout, « Keep all » garde tout.
- Pour Hubio (Super+K) : le tableau ouvert, et les lignes choisies ou la
  cellule active en texte (`context_set`).
- Dans un hub : les tableaux du hub (fichiers `.csv` rangés dedans) ; un
  tableau créé dans la vue y est rangé. L'aperçu de la vue d'ensemble
  liste les tableaux du hub (seulement ce que l'app sait lire).

## Limites

- Un changement de colonnes par un agent (ajout, renommage, retrait) n'est
  pas signalé comme tel dans l'app : seules les valeurs des lignes le sont.
- Défaire un changement de colonnes d'un agent remet le fichier, pas les
  types gardés à côté : une colonne revenue a un type deviné.
- Seules les 50 dernières versions d'un tableau sont gardées : après 50
  éditions, un changement d'agent plus ancien sort de la revue.
- Un tableau importé : un nombre n'est vu comme tel que s'il se réécrit à
  l'identique (`01234`, un identifiant de 17 chiffres restent du texte) ;
  les fichiers séparés par `;` se lisent comme une seule colonne.
- Le tri et le filtre ne sont que des vues ; pas de formules, pas de
  cellules fusionnées.
- Vu sous Chromium avec un faux cœur ; pas encore sous Servo.
