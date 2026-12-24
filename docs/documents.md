# Documents : lire et modifier par blocs

Un agent modifie un document Markdown existant (un doc de
`~/Documents/Docs`, un `.md` ou un `.txt` qu'il a le droit d'écrire) sans
le réécrire en entier. Décision 49. Code : `crates/hubio-tools/src/doc.rs`.

## Les deux outils

| Outil | Ce qu'il fait | Droit |
|---|---|---|
| `doc_read` | rend le document en blocs, chacun précédé de `<!-- id -->` ; `view: "outline"` rend une ligne par bloc (id, genre, premiers mots) ; `from` reprend la lecture d'un long document | `fs:<chemin>:read` |
| `doc_edit` | applique une liste d'opérations, tout ou rien | `fs:<chemin>:read` et `fs:<chemin>:write` (le résultat dit quelque chose du contenu : la tâche en prend les étiquettes) |
| `doc_export` | fait un fichier Word (`.docx`) du document, à côté de lui, avec ses images, listes et tableaux ; ne remplace jamais rien (`Trip (1).docx`) ; `pictures_left_out` dit combien d'images manquent. Un agent n'y met que les images de `~/Documents/Docs` | `fs:<chemin>:read` et `fs:<dossier>:write` |

Opérations de `doc_edit` :

```json
{"path": "~/Documents/Docs/Voyage.md", "edits": [
  {"op": "replace", "id": "b3f2a91", "markdown": "## Budget\n\n900 € en tout."},
  {"op": "insert", "after": "b77c01d", "markdown": "- Acheter un guide"},
  {"op": "insert", "at": "end", "markdown": "Dernière mise à jour : mai."},
  {"op": "delete", "id": "b0e44a2"},
  {"op": "replace_text", "find": "le 3 mai", "with": "le 4 mai"}
]}
```

## Les blocs

Titre, paragraphe, élément de liste (un élément imbriqué est un bloc à
lui), citation, tableau, bloc de code, formule `$$…$$`, filet, en-tête YAML.
Découper puis recoller redonne le fichier à l'octet près. Une écriture ne
change que les blocs visés ; seules les lignes vides qui les touchent
peuvent être réglées (une ligne vide entre deux blocs, aucune entre deux
éléments de liste). Garde-fou : après les opérations, chaque bloc non nommé
doit se retrouver tel quel et dans l'ordre, sinon rien n'est écrit (un bloc
de code laissé ouvert, deux blocs qui fusionneraient). Les fins de ligne
Windows sont gardées.

### Des identifiants stables : la base des documents (décision 50)

Le cœur garde chaque document en blocs dans `<état>/docs.db` (SQLite,
`crates/hubio-tools/src/doc_store.rs`). Un bloc a un identifiant (`b` + 6
chiffres hexadécimaux) **qui ne change plus** : un bloc remplacé ou
retouché garde le sien, seul un bloc neuf en reçoit un. La base garde aussi
les 50 dernières versions de chaque document, avec leur auteur : `import`
(le document entre dans la base), `agent` (un `doc_edit`, avec sa tâche) ou
`outside` (le fichier a changé hors des outils : l'utilisateur dans Docs,
une autre app).

Le fichier Markdown reste à son chemin et à jour : les hubs, la recherche,
Docs et l'utilisateur continuent de s'en servir. À chaque lecture, le
fichier est rapproché de la base : les blocs identiques gardent leur
identifiant (même déplacés), puis, entre deux blocs identiques, les blocs
changés sont appariés dans l'ordre (un paragraphe retouché sur place garde
le sien). Un fichier déplacé ou renommé est retrouvé par son contenu. Les
docs de `~/Documents/Docs` entrent dans la base au démarrage du cœur ;
un autre document, à sa première lecture.

Sans base (les essais de `hubio-tools`), l'identifiant est l'empreinte du
texte du bloc, comme avant.

Garde-fous de la base :

- un document n'est lu ou écrit que par un appel à la fois (relecture,
  écriture du fichier et base d'un seul tenant) ;
- un fichier n'est retrouvé par son contenu que s'il a au moins 64
  caractères, qu'un seul document disparu a ce contenu et les mêmes blocs
  (jamais un doc vide ou un gabarit court) ;
- au démarrage, ce dont le fichier n'existe plus quitte la base (son texte
  avec), et les versions plus vieilles que Settings › Privacy partent, sauf
  la dernière ; `docs.db` est lisible par l'utilisateur seul ;
- si la base tombe en panne en route, les outils reviennent aux
  identifiants d'empreinte plutôt que de ne plus rien lire.

Limites connues : défaire un `doc_edit` remet le fichier, puis la base le
rapproche (un bloc supprimé puis remis reçoit un nouvel identifiant, et la
version est notée `outside`) ; un plan (`view: "outline"`, 90 caractères
par bloc) compte comme une lecture ; un `insert after` vise l'identifiant,
qui peut avoir glissé sur le bloc voisin si l'utilisateur a supprimé
l'un et retouché l'autre.

## Ce qui protège l'utilisateur

- **L'utilisateur gagne.** La base retient ce que chaque tâche a lu (en
  mémoire). Une tâche ne remplace ni ne supprime un bloc qu'elle n'a pas
  lu, ou qui a changé depuis sa lecture : l'opération est refusée, rien
  n'est écrit, l'agent relit et refait son changement sur ce qui est là.
  Ce qu'elle vient d'écrire, elle le connaît, sauf un `replace_text` sur
  un bloc qu'elle n'avait pas lu tel quel (la citation garde ce seul
  remplacement, pas la suite). Ce que l'utilisateur a
  changé ailleurs reste, puisque seuls les blocs visés bougent. (Sans
  base : l'identifiant d'un bloc changé n'existe plus, même effet.)
- **Relecture juste avant l'écriture** : si le fichier a changé pendant
  l'appel, rien n'est écrit.
- **Défaisable.** Le contenu d'avant est gardé dans
  `~/.hubio/versions/edits/<empreinte>.md`. L'entrée d'annulation
  (`revert`) ne remet ce contenu que si le fichier est encore tel que
  l'agent l'a laissé : un changement de l'utilisateur après l'agent n'est
  jamais écrasé, ni par le bouton « Undo changes » ni par `changes_undo`.
  Ces copies sont nettoyées au démarrage du cœur (`prune_edits`) : plus
  vieilles que la durée de l'historique (`history.keep_days`, 0 = sans
  limite d'âge), puis les plus anciennes tant que le dossier dépasse
  500 Mo. Seuls les fichiers `<16 chiffres hex>.md` sont touchés.
- Un document modifié par une tâche hérite de ses étiquettes, comme un
  fichier qu'elle écrit.
- Pas dans `~/.hubio`, pas plus d'1 Mo, seulement `.md`, `.markdown`,
  `.txt`.

## Qui s'en sert

L'agent généraliste (« ajoute une section à ma fiche », « corrige la
date ») et l'agent Résumés de dossier (il met à jour son doc au lieu d'en
écrire une deuxième). Un agent les voit s'il déclare des droits de
fichiers en lecture ou en écriture et les nomme dans `[agent] tools`.

## L'app Docs (l'ancienne Docs, lot 2)

`components/org.hubio.docs` s'appelle maintenant **Docs** (même
identifiant, même dossier `~/Documents/Docs`, pour ne rien casser des
hubs ni des réglages). Elle montre un document bloc par bloc :

- **un clic sur un bloc l'édite sur place** (Ctrl+Entrée ou quitter le
  champ enregistre, Échap annule, un bloc vidé disparaît) ; « + Write
  more » ajoute à la fin ; cocher une case ne change que son bloc. L'app
  écrit avec `doc_save` (ci-dessous) : seul ce bloc change, et si un agent
  l'a changé entre-temps, rien n'est écrasé (l'app montre ce qui est là) ;
- **ce qu'un agent a changé depuis la dernière visite se voit comme une
  revue** (la version vue est gardée par l'app, `seen-rev/<chemin>`) : un
  trait dans la marge par passage changé, les mots ajoutés surlignés et les
  mots retirés barrés dans un bloc retouché, les blocs retirés en fantôme à
  leur place ; « ↺ » dans la marge défait un changement, la barre du haut
  dit combien et quand, va de l'un à l'autre (‹ ›), « Undo all » ou
  « Keep all ». Le cœur fournit ce qu'il faut : `doc_blocks` avec `since`
  (la version vue) joint à chaque bloc retouché par un agent son texte
  d'avant (`before`), l'heure du changement (`at`), et les blocs qu'un agent
  a retirés (`removed`, avec le bloc après lequel ils étaient). Les versions
  sont suivies une à une : ce que l'utilisateur a changé lui-même
  entre-temps n'est jamais montré comme le fait d'un agent (son texte
  devient le point de départ). Chaque bloc dit `change` : `edited` (avec
  `before`) ou `added`. Jamais vu, ou version vue purgée : depuis la plus
  ancienne version gardée ; un bloc d'agent qu'on ne sait pas expliquer
  reste marqué, sans « ↺ » (on ne devine pas ce qu'il y avait). « Undo all »
  remet d'abord les blocs retirés, puis défait le reste, par paquets de 50 ;
- **une section « en attente »** s'anime (« Hubio is writing: … ») tant
  que l'agent l'écrit ; l'app relit alors toutes les secondes ;
- « Source » édite tout le Markdown d'un coup, comme avant (`fs_save` ;
  la base le rapproche ensuite, version `outside`).

Outils des apps (dans `Registry::for_apps`, pas pour les agents) :

| Outil | Ce qu'il fait | Droit |
|---|---|---|
| `doc_blocks` | les blocs : `id`, `kind`, `markdown`, `base` (empreinte), `rev` et `by` (`import`, `agent` + `task`, `user`, `outside`), `pending` pour une section en attente | lire le chemin |
| `doc_save` | `replace` / `delete` (avec `base`) et `insert`, tout ou rien, version `user` | lire et écrire le chemin |

Pour les agents, `doc_edit` gagne l'opération `pending` (`after`,
`before` ou `at`, et `intent`) : elle pose `<!-- hubio:pending intention -->`
que l'agent remplace ensuite par la section.

## Les tableaux dans Docs

Un tableau d'un doc reste un tableau Markdown (`| a | b |`), un seul bloc.
Docs le montre comme un petit tableur (`components/org.hubio.docs/table.js`) :

- un clic édite une case (son texte est choisi : taper le remplace) ;
  Entrée descend, Tab avance (au bout, une ligne de plus), Échap annule ;
- « ⋯ » d'une colonne : trier (nombres comme nombres, vides à la fin),
  aligner (écrit dans la ligne `---:` du Markdown), insérer, supprimer ;
  « ⋯ » d'une ligne : insérer au-dessus ou au-dessous, supprimer ;
- « + Row », « + Column », « Markdown » (le champ texte d'origine), et
  « + Table » à la fin du doc ;
- une colonne de nombres s'aligne à droite d'elle-même ;
- ce qu'un agent a changé se voit case par case (valeur d'avant barrée),
  lignes ajoutées et retirées comprises (les lignes se suivent par leur
  première case).

Chaque changement réécrit le bloc entier, colonnes alignées, par `doc_save`
gardé par l'empreinte du bloc. Les agents l'écrivent comme tout bloc
(`doc_edit`). Pour des formules, plusieurs feuilles ou beaucoup de lignes :
l'app Tables (`docs/tables.md`).

## L'historique des versions

Le bouton « History » de Docs liste les versions gardées par la base des
documents (50 par document) : qui l'a faite (vous, un agent, hors de
Hubio, l'import), quand, et un extrait. Un clic montre la version entière ;
« Restore this version » la remet. Outil d'app `doc_versions` :

- `{path}` : la liste, de la plus récente à la plus ancienne.
- `{path, rev}` : le texte de cette version.
- `{path, rev, restore: true, current}` : remet cette version, seulement si
  `current` est encore la dernière révision (sinon « changed since », rien
  n'est écrit). Les fins de ligne CRLF du fichier sont gardées, les blocs
  inchangés gardent leur identifiant, et la remise est une nouvelle version
  de l'utilisateur : rien n'est perdu, on peut revenir en arrière.

Lecture, et écriture pour la remise : comme `doc_save`.

## Suite

Les commentaires adressés à Hubio, accrochés aux identifiants.

## La sélection avec la demande

Quand on ouvre Hubio par-dessus une app (Super+K, J), il sait ce qu'on y
regardait : le document ouvert et le texte sélectionné.

- **L'app le dit** au cœur quand ça change : `hubio.context.set({title,
  path, selection})` (outils d'app `context_set` / `context_clear`, rien à
  déclarer dans le `hubio.toml`). Docs le fait pour le rendu, un bloc en
  cours d'édition et la source, et le redit quand sa fenêtre reprend la
  main. Le cœur le garde en mémoire seulement, par app, borné (titre coupé,
  sélection coupée à 8000 caractères, `truncated`), sans caractère de
  contrôle, de sens ni invisible ; `path` doit être un fichier que l'app a
  le droit de lire (sinon refus, et l'ancien contexte est effacé) ; oublié
  quand l'app est désactivée ou supprimée
  (crates/hubio-core/src/app_context.rs).
- **Le modal le montre** : à l'ouverture, il lit (`app_context`) le
  contexte de l'app qui était devant, et l'affiche en pastille au-dessus
  du champ (« “About 900 €…” · Docs », ou le document ouvert). Un clic la
  retire.
- **Il part avec la demande**, une fois, depuis la conversation (là où
  la pastille se voit ; depuis la recherche il reste, montré, pour la
  suite), en tête du message :
  `<Viewing app="Docs" id="org.hubio.docs" path="~/…" title="…">texte
  sélectionné</Viewing>` (une balise d'objet dans le texte est neutralisée).
  Hubio le lit comme une donnée que l'utilisateur a choisi d'envoyer
  (« this » = la sélection) ; pour changer le texte, il délègue avec le
  chemin et le texte, et le thread édite ces blocs (`doc_edit`). La
  demande l'affiche en citation au-dessus du texte (`RequestText.svelte`).

## Écrire dans l'app Docs

`components/org.hubio.docs/write.js` fait des blocs un texte continu : le bloc
où l'on est devient un champ qui a l'allure de ce qu'il écrit, sans ses signes
Markdown. Chaque bloc s'enregistre seul (`doc_save`), en le quittant ou après
une pause, l'un après l'autre.

- **Un bloc seulement ouvert ne change pas**, pas même d'une espace.
- **L'utilisateur ne perd rien et n'écrase rien.** Un refus (le bloc a changé
  depuis) garde son texte sous celui qui est là, avec « Use mine » et « Keep
  what is there ». Si le bloc a disparu, son texte revient à sa place. Le texte
  refusé attend aussi quand on ouvre un autre doc.
- `doc_save` rend `edits` : pour chaque opération, les blocs qu'elle a laissés
  avec leur empreinte. L'app repart de ce qu'elle a écrit, jamais de ce qu'un
  autre a écrit depuis.
- `typing: true` marque les enregistrements en cours d'écriture : l'historique
  n'en montre qu'un pour cinq minutes, et ils partent les premiers quand il y a
  plus de 50 versions, sauf celui qui suit un agent.
