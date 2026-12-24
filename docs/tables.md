# Tables : un tableur que les agents remplissent

Un classeur, comme dans un tableur : des feuilles de cellules (A1, B2…),
des valeurs et des formules à la Excel. L'utilisateur l'édite dans l'app
Tables ; un agent le crée, le lit et le change par éditions, comme dans
Claude Sheets. Décisions 52 et 53.
Code : `crates/hubio-tools/src/sheet.rs` (outils), `components/org.hubio.tables/`
(app).

## Le format

- Un fichier `.xlsx`, rangé par défaut dans `~/Documents/Tables/`. Il
  s'ouvre aussi dans Excel, LibreOffice ou Google Sheets. Au plus 5 Mo et
  200 000 cellules.
- Le calcul est fait par le cœur avec IronCalc (Rust, MIT/Apache) : les
  formules d'Excel courantes (SUM, AVERAGE, IF, VLOOKUP, XLOOKUP, dates,
  texte…), les erreurs (`#DIV/0!`, `#NAME?`…), les formats de nombre, les
  références qui suivent les lignes et colonnes insérées ou retirées.
- Un `.xlsx` qui contient ce qu'IronCalc ne garderait pas en l'enregistrant
  (graphiques, dessins ou images, commentaires, tableaux croisés, macros,
  validation de données, filtres, protection) s'ouvre en lecture seule :
  `sheet_edit` le refuse, l'app le dit. Rien n'est perdu sans prévenir.
- Un `.csv` s'ouvre aussi, en valeurs seulement : une feuille, pas de
  formule ni de mise en forme. L'app propose « Save as workbook », qui en
  fait un `.xlsx` à côté. Ses champs restent le texte du fichier (`50%`,
  `1,000`, `01234`, `true` se réécrivent tels quels), sauf les nombres
  écrits comme le tableur les écrirait ; ses fins de ligne, sa marque
  d'ordre et ses lignes blanches sont gardées. Ce qu'on y tape reste aussi tel
  quel (`0123`).
- Le fichier est la source de vérité. La base des documents (`docs.db`,
  décision 50) garde, à chaque version, le contenu de chaque cellule en
  texte, l'auteur et le moment : c'est la révision, et ce qui permet de
  dire ce qu'un agent a changé. Une mise en forme seule ne change pas la
  révision.

## Les outils des agents

| Outil | Ce qu'il fait |
|---|---|
| `sheet_create` | crée le classeur (jamais par-dessus un autre), ses feuilles et leurs premières cellules depuis A1 ; défaisable (le fichier est retiré) |
| `sheet_read` | sans `sheet` : la révision et les feuilles avec leur plage remplie ; avec `sheet` (et `range`) : les cellules ligne par ligne ; une formule se lit `{formula, value}`, une erreur `{error}`, un nombre formaté `{number, shown}` ; 5 000 cellules par lecture |
| `sheet_edit` | une liste d'éditions faites dans l'ordre, tout ou rien, gardée par `base` (la révision lue) ; défaisable (copie d'avant gardée) |

Les éditions : `writeCells` (un rectangle depuis `topLeft` ; un nombre,
`true`/`false`, du texte tel qu'on le tape, `'` devant pour forcer le texte,
une formule `=…`, ou `null` pour vider ; un texte qui commence par `+` ou
`-` sans être un nombre reste du texte), `clearCells`, `insertRows`,
`deleteRows`, `insertColumns`, `deleteColumns`, `addSheet`, `renameSheet`,
`deleteSheet`, `formatCells` (gras, italique, souligné, barré, couleurs,
alignement, retour à la ligne, `numberFormat`), `setColumnWidths`,
`setSheetSettings` (lignes et colonnes figées). 64 éditions par appel.

Garde « l'utilisateur gagne » : si quelqu'un a changé le classeur depuis la
révision lue, `sheet_edit` refuse (`baseIsNotTheRevision`) et rien n'est
écrit. Une formule fausse n'est pas refusée : elle montre une erreur, que
`sheet_edit` liste dans `errors`.

Un classeur qu'un agent crée en travaillant dans un hub est rangé dans ce
hub. L'agent généraliste a les trois outils et le droit d'écrire dans
`~/Documents/Tables`.

## L'app Tables

- Les outils d'apps `sheet_view` (une feuille comme elle s'affiche : valeur
  affichée, contenu tapé, type, apparence, largeurs, volets figés ; avec
  `since`, les cellules qu'un agent a changées depuis cette révision, avec
  leur contenu d'avant) et `sheet_save` (les éditions de `sheet_edit`,
  gardées par la révision montrée). `sheet_create` sert aussi à l'app. Ces
  trois outils ne sont pas dans le catalogue du créateur d'apps.
- La grille : lettres des colonnes, numéros des lignes, barre de formule
  (adresse ou plage, contenu de la cellule active), onglets des feuilles
  (ajouter, renommer par double-clic, supprimer en deux fois), barre
  d'outils (gras, italique, souligné, barré, couleurs, alignement, retour à
  la ligne, formats de nombre, figer).
- Écrire se fait à la vitesse de la frappe : ce qui est tapé s'affiche tout
  de suite, l'enregistrement suit dans une file. Si le fichier a changé
  entre-temps ailleurs que dans ces cellules, l'écriture passe quand même ;
  sinon elle est refusée et l'app dit laquelle (« D17 was changed
  meanwhile »).
- Clavier : flèches (Maj : étendre ; Ctrl : jusqu'au bout de ce qui est
  rempli), Début, Fin, Ctrl+Début, Ctrl+Fin, page haut et bas. Entrée ou F2
  pour éditer, taper remplace (les flèches quittent alors la cellule), Tab
  passe à droite, Entrée descend et, après une suite de Tab, revient sous la
  première cellule de la ligne. Échap annule, Suppr vide, Ctrl+B/I/U,
  Ctrl+A, Ctrl+D (recopier vers le bas), Ctrl+Z et Ctrl+Y (ou Ctrl+Maj+Z),
  mise en forme comprise.
- Formules : le nom des fonctions est proposé pendant la frappe avec ce
  qu'elles attendent ; les flèches ou la souris désignent les cellules ; F4
  passe de `B2` à `$B$2` ; la parenthèse oubliée est ajoutée. Σ propose la
  somme de ce qui est au-dessus ou à gauche.
- Copier, couper, coller : entre deux endroits de l'app, avec les formules
  (qui suivent) et l'apparence ; avec un autre tableur, en texte séparé par
  des tabulations.
- Le coin de la sélection se tire : une formule suit, une suite continue
  (1, 2 ; Mon, Tue ; Week 1 ; dates), le reste se répète. Double-clic : jusqu'au
  bas de la colonne voisine.
- Colonnes : tirer le bord, double-clic pour la largeur juste. Un nombre ou
  une date trop large s'affiche `####` (jamais coupé, on le lirait comme un
  autre) ; une colonne jamais réglée s'élargit à l'écran
  pour ses nombres, sans que le fichier change.
- Seules les lignes proches de ce qui est à l'écran sont dans la page, par
  blocs de 30. Un `sheet_view` montre jusqu'à 200 000 cases ; la relecture
  toutes les 3 secondes passe `known` (le `stamp` d'avant) et ne coûte rien
  tant que le fichier n'a pas changé.
- Le menu d'une ligne ou d'une colonne (clic droit, ou clic sur un en-tête
  déjà choisi) : insérer, largeur, figer jusque-là, supprimer.
- En bas à droite : somme, moyenne et nombre des cellules choisies.
- Ce qu'un agent a changé depuis la dernière visite (révision vue gardée
  dans le clé-valeur de l'app, `seen-rev/<chemin>`) : un coin accent et un
  fond léger sur chaque cellule, un point sur l'onglet de la feuille ; la
  barre de revue dit le contenu d'avant de la cellule active, « Undo this »
  la remet, ‹ › passe d'un changement à l'autre, « Undo all » remet tout,
  « Keep all » garde tout.
- Un graphique par feuille (bouton de la barre, `ui/theme/charts.js`) : colonnes,
  barres, lignes ou parts, des cases choisies, ou du tableau autour de la
  cellule. Il trouve les noms et les en-têtes, laisse de côté le total et ce
  qui n'est pas à la même échelle (un clic dans la légende le montre), et suit
  les cellules. Il est gardé dans les réglages de l'app (`charts/<chemin>`),
  pas dans le `.xlsx` : Excel ne le voit pas, un agent non plus.
- Quatre classeurs tout prêts (`templates.js` : budget du mois, budget de
  voyage, suivi de tâches, plan d'épargne), sur la page vide et sous le bouton
  « + ». Ce sont des feuilles ordinaires : `sheet_create`, puis `sheet_save`
  pour l'apparence.
- Pour Hubio (Super+K) : le classeur, la feuille et la plage choisie, avec
  ses valeurs en texte (`context_set`).
- Dans un hub : les classeurs du hub ; un classeur créé dans la vue y est
  rangé.

## Limites

- Ce qu'un agent a changé se compare cellule par cellule, en suivant les
  lignes : d'une version à l'autre, les lignes sont appariées (début et fin
  communs, puis plus longue suite commune sur le reste ; une ligne vide ne
  sert jamais d'ancre). Une ligne insérée est marquée, les lignes qu'elle
  pousse ne le sont pas ; une ligne retirée perd ses marques. Les colonnes,
  elles, se comparent encore à la même lettre : insérer une colonne peut
  marquer les cellules déplacées. « Undo all » de l'app remet les contenus,
  pas la structure ; l'agent, lui, peut tout défaire (`changes_undo` remet
  le fichier d'avant).
- Pas encore : graphiques gardés dans le `.xlsx`, mise en forme conditionnelle, tableaux croisés,
  cellules fusionnées dans l'app, validation de données, plusieurs
  utilisateurs en même temps.
- IronCalc retape les cellules qu'il déplace : un texte qui ressemble à un
  nombre (« 02139 ») changerait de nature ; le cœur le remet en texte.
