# Widgets

Un **widget** est une petite vue de données qu'une app publie pour le Home
et pour la vue d'ensemble des hubs : son minuteur, ses tâches du jour, une
série de jours, un compte à rebours. Décision 54 (demande de Maxence du
16 décembre 2026, après l'étude des widgets de Claude).

Le principe ne change pas depuis les aperçus : **des données, jamais du
code**. L'app décrit ce qu'elle veut montrer ; le cœur le vérifie ; le shell
(le cadre de confiance) le dessine. Aucun HTML ni script d'app n'entre dans
le Home.

Deux formes, au choix de l'app :

- **la carte simple** : titre, valeur en grand, légende, barre, quelques
  lignes. Le shell la met en page ; elle montre plus de lignes quand le
  bloc grandit ;
- **les briques** : un arbre de briques (piles, texte, formes, tracés,
  jauges, graphiques, grilles de points, heure vivante), à la manière de
  SwiftUI. C'est ce qui permet des widgets aussi variés que ceux de Claude
  sans exécuter de code.

Lots suivants (voir la fin) : fraîcheur, actions, et un agent qui crée des
widgets à la demande.

## Déclarer un widget

Dans le `hubio.toml` de l'app :

```toml
[widget]
label = "Focus sessions"   # ce que montre le widget, 60 caractères au plus
resources = true           # facultatif, avec [hub] : liste aussi les ressources du hub
```

`[preview]`, l'ancien nom de la table, est toujours lu (pas les deux à la
fois). Une app qui déclare un widget peut être posée sur le Home (bloc
`widget:<id de l'app>`, tailles S, M et L) et dans un hub (son bloc d'app).

## Donner sa vue

Par le SDK, quand ce qu'elle montre change et à son lancement :

```js
import { widget } from "hubio://sdk/hubio.js";

// La carte simple.
await widget.set({ title: "Last score", value: "8/10",
                   caption: "Quantum basics, 2 min",
                   items: [{ label: "Best", value: "9/10" }], progress: 0.8 });

// Des briques, pour toutes les tailles…
await widget.set({ title: "Focus", view: { type: "stack", children: [/* … */] } });

// … ou une vue par taille : une plus grande taille ajoute une couche.
await widget.set({ title: "Focus", views: { S: small, M: medium, L: large } });

await widget.clear();
```

Outils : `widget_set`, `widget_clear` (`preview_set` et `preview_clear`
restent acceptés, et `preview` reste un alias de `widget` dans le SDK).
Pas de droit à approuver : l'app n'écrit que son widget, montré seulement à
l'utilisateur. Le cœur le garde dans `<state>/app-previews.json`. Aucun
agent ne reçoit la vue (elle vient de l'app) : Hubio sait seulement qu'une
app a un widget et ce qu'il montre (son `label`).

## Les tailles

| Taille | Home (grille de 9 colonnes) | Hub | Ce qu'on y met |
| --- | --- | --- | --- |
| S | 3 colonnes × 1 rang, environ 350 × 185 px | bloc `small` (et `tall`) | le chiffre héros et une ou deux lignes |
| M | 6 colonnes × 1 rang, environ 720 × 185 px | bloc `wide` | le chiffre et sa forme (points, barres), ou 3 lignes |
| L | 6 colonnes × 2 rangs, environ 720 × 385 px | bloc `large` | en plus : historique, liste plus longue |

Le bloc n'a pas de hauteur fixe au pixel près : une vue doit tenir dans ces
ordres de grandeur, et le shell coupe ce qui dépasse. Sans `views.<taille>`,
la vue `view` sert partout. Une vue sans `padding` à sa racine reçoit 16 px.

## Les briques

Chaque brique est un objet `{"type": …}`. Une propriété inconnue, une
valeur hors bornes ou un type inconnu font refuser tout le widget, avec la
liste des fautes (`view.children[2].size: one of 11, 13, …`).

| Brique | Propriétés |
| --- | --- |
| `stack` | `dir` (`v`, `h`, `z` : empilées les unes sur les autres), `gap`, `align` (`start`, `center`, `end`, `stretch`, `baseline`), `justify` (`start`, `center`, `end`, `between`), `children` |
| `grid` | `columns` (1 à 12), `gap`, `children` |
| `spacer` | prend la place libre (`grow`, 1 par défaut) |
| `text` | `text`, `size` (11, 13, 15, 17, 20, 24, 28, 34, 40, 48, 56, 64, 80, 96), `weight` (`regular`, `medium`, `semibold`, `bold`), `color`, `font` (`sans`, `mono`, `rounded`, `serif`, `condensed`), `lines` (1 à 8), `align`, `tabular`, `strike` |
| `icon` | `name` (toute icône de Lucide, `flame`, ou de Phosphor, `ph:guitar`, voir [icons.md](icons.md)), `weight` (Phosphor : `regular`, `bold`, `fill`, `duotone`), `size`, `color`, `fill` (l'intérieur, ou la couche pâle d'un `duotone`) |
| `drawing` | un dessin libre : `svg` (des formes SVG et des aides), `box` (`[largeur, hauteur]` de ses coordonnées, 100 × 100 sinon), `size` (sa hauteur, 16 à 385) ou `fit: "cover"` (remplit sa place). Voir [Les dessins](#les-dessins) |
| `art` | `name` (une des 36 illustrations de `ART` : `sun`, `moon`, `mug`, `plane`, `coins`…), `size` (24 à 360), `value` (0 à 1) pour celles qui montrent un niveau : `battery`, `coins`, `glass`, `moon`, `mug`, `plant`, `route`, `target` |
| `shape` | `shape` (`rect`, `circle`, `capsule`), `fill`, `stroke`, `stroke_width` |
| `path` | `d` : des pas dans un cadre de 0 à 1 (`["M", x, y]`, `["L", x, y]`, `["Q", cx, cy, x, y]`, `["C", …]`, `["Z"]`, 200 au plus), `fill`, `stroke`, `stroke_width`, `cap`, `dash` |
| `ring` | `value` (0 à 1), `color`, `track`, `thickness`, `size`, `children` (au centre) |
| `bar` | `value` (0 à 1), `color`, `track`, `thickness`, `steps` (2 à 31 : des segments) |
| `chart` | `kind` (`bars`, `line`, `area`, `pie`), `data` (60 nombres au plus), `labels` (un par valeur, 8 caractères), `color`, `highlight` (un index, -1 le dernier : les autres pâlissent), `min`, `max`, `goal` (une ligne pointillée), `values`. Un `pie` a 1 à 4 parts et seulement `data` et `color` ; sa légende s'écrit à côté |
| `dots` | `data` (400 marques au plus, de 0 à 1 ou `null` pour une place vide), `columns`, `color`, `empty`, `shape` (`circle`, `square`), `gap`, `today` (un index, cerclé) |
| `time` | `at` (millisecondes), `style` (`countdown`, `relative`, `clock`, `date`), et le style d'un texte. Le shell la fait avancer seul : à la seconde pour un compte à rebours de moins d'une heure, sinon toutes les 30 s |

Propriétés communes : `padding` (0 à 48, ou `[vertical, horizontal]`), `background`, `radius` (0 à 64 ou
`"full"`), `width` et `height` (pixels jusqu'à 800, ou `"fill"`), `grow`,
`opacity`, `border` (une couleur), `align_self`. Dans une pile `z`, `place`
(`top-left`, `top`… `bottom-right`) dit où poser une couche et `offset`
(`[x, y]`, -200 à 200) de combien la décaler : elle peut déborder du bloc,
qui la coupe.

**Couleurs** : un jeton du thème (`text`, `muted`, `faint`, `accent`,
`accent-2`, `track`, `warn`, `ok`, `danger`, `bg`, `panel`, `surface`, `surface-strong`, `line`,
`on-light`, `white`, `black`, `clear`) ou `#rgb`, `#rrggbb`, `#rrggbbaa`.
Un remplissage (`background`, `fill`, `color` d'une jauge) peut aussi être
un dégradé : `{"linear": ["#3b1d6e", "#1b1440"], "angle": 160}`.

**Bornes** : 250 briques, 10 niveaux, 40 enfants par pile, 300 caractères
par texte, 48 Ko par vue, 96 Ko pour toute la carte. Un graphique garde
ses nombres entre -1e12 et 1e12 (`min` < `max`), un tracé commence par `M`.
Au plus 20 fautes sont rendues. Les cartes gardées sont revérifiées au
démarrage du cœur, et le shell n'écrit dans un style qu'un jeton ou un
`#hex`.

**Contraste** : le cœur calcule le contraste de chaque texte et de chaque
icône sur le fond qu'ils ont dessous (dégradés compris : chaque couleur
compte, et l'encre doit être plus claire que toutes ou plus sombre que
toutes ; un fond translucide est posé sur chacune). L'opacité de la brique
et de ses parents pâlit l'encre. Il faut 4,5:1, ou 3:1 pour un grand texte
(24 px, ou 20 px en `semibold`/`bold`) et pour une icône. Sans couleur, le
texte est `text` ; sans fond, c'est celui du thème de la carte, ou du bloc
(`panel`) si elle n'en a pas. Limite : dans
une pile `z`, un texte n'est vérifié que sur le fond de la pile, pas sur les
formes posées dessous.

Une vue manquante pour une taille prend `view`, sinon la vue de la taille la
plus proche. Le widget d'une app désactivée ou supprimée disparaît du Home
et des hubs.

## Les dessins

La brique `drawing` porte un dessin écrit en SVG, comme `<circle cx='50'
cy='50' r='40' fill='accent'/>` : l'agent dessine le sujet lui-même au lieu
de choisir dans une liste (décision 77). Toujours des données : le cœur
(`crates/hubio-core/src/drawing.rs`) lit chaque forme et la réécrit de ce
qu'il a compris. Passent `g`, `defs`, `path`, `circle`, `ellipse`, `rect`,
`line`, `polyline`, `polygon`, `clipPath`, `linearGradient`, `radialGradient`,
`stop`, leur géométrie et leur peinture (`fill`, `stroke`, `opacity`,
`transform`…). Tout le reste est refusé avec sa faute : script, style, lien,
image, texte, animation, référence hors du dessin. Une couleur est `#rrggbb`
ou un jeton du thème. 24 Ko et 800 formes au plus, copies
comprises ; ce qui est gardé se relit à l'identique au démarrage suivant.

Des aides dessinent ce qui se rate à la main, et deviennent de simples
formes : `smooth` (une courbe par des points), `arc`, `burst`, `wave` (un
niveau d'eau), `moon`, `stamp` (bord de timbre), `torn` (papier déchiré),
`pixels` (lettres de points), `repeat` (rangée, grille ou couronne de copies).
Le guide du créateur de widgets les décrit
(`components/org.hubio.widget-builder/AGENTS.md`, « Drawing »).

## Le style d'une carte

Un widget a l'air de son sujet, pas de Hubio (demande de Maxence du
24 décembre 2026, avec les widgets de Claude pour modèle : une couleur
franche en aplat, un seul héros, un dessin qui *est* la donnée). Trois
champs de la carte, facultatifs, qu'une entrée de `timeline` ou un `then`
peut aussi changer :

| Champ | Effet |
| --- | --- |
| `theme` | La couleur du bloc entier et la valeur de chaque jeton dessus (`text`, `muted`, `accent`, `accent-2`, `track`, `ok`, `warn`, `danger`…). Sombres : `night`, `ocean`, `cobalt`, `indigo`, `forest`, `lagoon`, `plum`, `berry`, `ember`, `ink`. Clairs : `taxi`, `lemon`, `lime`, `coral`, `lilac`, `rose`, `ice`, `cream`, `snow` |
| `scene` | Un décor derrière la vue, dans les teintes du thème : `city`, `confetti`, `dunes`, `grid`, `hills`, `mountains`, `rays`, `rings`, `stars`, `waves` |
| `font` | La police des textes qui n'en disent pas : `rounded` (vie quotidienne), `serif` (lecture, lettres), `condensed` (panneaux, scores), `mono`, `sans` |

Les thèmes sont dans `ui/theme/widget-themes.json`, lu par le cœur (pour le
contraste) et par l'interface (pour dessiner). Un test vérifie que chacun se
lit. Une carte simple a les mêmes champs ; sans `theme`, elle prend une
couleur tirée de l'app, la même que son icône. Une vue en briques sans
`theme` garde le fond neutre du bloc. Un décor ne reste qu'une teinte du fond : le
texte discret garde 4,5:1 par-dessus. Sur un thème clair, les illustrations
changent leurs blancs et leurs jaunes pour rester visibles.

### Exemple : un compte à rebours de déménagement (taille M)

```json
{"type": "stack", "dir": "h", "gap": 20, "padding": 18,
 "background": {"linear": ["#2a2160", "#171233"], "angle": 160},
 "children": [
   {"type": "stack", "gap": 2, "children": [
     {"type": "text", "text": "Office move", "size": 13, "color": "muted"},
     {"type": "text", "text": "21 days", "size": 34, "weight": "bold"},
     {"type": "text", "text": "Packing starts Jan 4", "size": 13, "color": "muted"}]},
   {"type": "spacer"},
   {"type": "dots", "data": [1, 1, 1, 0.6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    "columns": 7, "color": "accent", "today": 3, "width": 180}]}
```

## Où c'est dessiné

- `crates/hubio-core/src/widget.rs` : la lecture et la vérification de
  l'arbre (types, bornes, contraste) ;
- `crates/hubio-core/src/app_preview.rs` : `widget_set`, la garde de la vue ;
- `crates/hubio-core/src/home.rs` : les blocs `widget:<app>` du Home
  (`home_kinds`, `widgets` dans `get_home_layout`), que Hubio peut poser
  avec `home_arrange` ;
- `ui/src/lib/components/widget/` : `Widget.svelte` (choix de la vue selon
  la taille, carte simple, horloge), `Brick.svelte` (chaque brique), en
  HTML et SVG simples que Servo sait rendre, `art.ts` (illustrations et
  décors), `system.ts` (les cartes de Hubio, comme le jour) ;
- `ui/theme/widget-themes.json` : les thèmes.

## La suite

- **W2, fraîcheur** : une date d'expiration (passée, le widget montre son
  âge, sinon rien), des états futurs datés (`timeline`), les états vide et
  erreur dessinés par le shell, une fenêtre de pertinence que
  `home_arrange` lit.
- **W3, actions** : des boutons typés (un verbe visible, un clic = un
  changement, Undo ensuite), des lignes qui ouvrent un objet précis de
  l'app.
- **W4, Ask Hubio for a widget** : un agent créateur de widgets
  (`org.hubio.widget-builder`), avec un guide de direction artistique, des
  exemples et un outil qui vérifie la vue avant de la publier ; des widgets
  sans app, nourris par une table, une recherche ou une routine.

## Fraîcheur (W2)

Une carte dit elle-même quand elle change et quand elle ne vaut plus rien,
pour que le Home reste juste sans réveiller l'app :

| Champ | Effet |
|---|---|
| `timeline` | Jusqu'à 24 entrées `{at, …}` en ordre croissant. À partir de `at` (ms depuis 1970), les champs de l'entrée remplacent ceux de la carte ; les entrées passées s'appliquent dans l'ordre. Une entrée ne change que `title`, `value`, `caption`, `items`, `progress`, `view`, `views`, vérifiés comme la carte. Le shell se réveille juste à l'heure de la prochaine entrée. Une entrée qui donne `view` remplace aussi les `views` héritées ; un `value` ou un `caption` ne se voit que si la carte n'a pas de vue en briques ; une entrée n'efface pas un champ (`null` est ignoré). |
| `expires_ms` | Passé cette heure, la carte est périmée : le shell la pâlit et écrit « Out of date · updated 3 h ago ». |
| `error` | La dernière mise à jour a échoué (une ligne, 160 caractères). `widget.set({error: "…"})` seul garde la carte d'avant et sa date, pâlie, avec cette ligne en orange ; une carte entière avec `error` garde aussi la date des dernières bonnes données. L'app renvoie la carte sans `error` quand tout va bien. |
| `relevance` | `{score: 0 à 1, until?}` : l'importance du widget maintenant, au plus 24 h après l'envoi (`until` est borné). Hubio la lit pour les widgets déjà sur le Home (`relevant_now` dans `home_get`, arrondi au dixième, jamais la carte) pour monter un widget qui compte (un vol qui embarque). Une carte périmée ou en erreur ne compte plus. C'est l'estimation de l'app : Hubio n'ajoute jamais un widget pour elle et ne déplace jamais un bloc épinglé. |

Exemple : un vol dont la carte passe seule à « Boarding now ».

```json
{"title": "Flight", "view": {…}, "relevance": {"score": 0.9, "until": 1765900000000},
 "timeline": [{"at": 1765896400000, "view": {"type": "text", "text": "Boarding now", "size": 28, "weight": "bold"}}]}
```

## Actions (W3)

Un widget se touche. Trois gestes, tous joués au toucher de l'utilisateur,
avec un verbe visible, jamais par l'app ni par un agent :

- **Ouvrir sur une chose.** Une ligne (`items[].item`) ou une brique
  (`item`) donne un repère de l'app (200 caractères) : l'app s'ouvre avec
  `?item=<repère>` dans son adresse, que `widget.item()` du SDK rend. Le
  repère n'est qu'un texte : il ne donne aucun droit. Depuis un hub, l'app
  s'ouvre seule (pas encore dans l'onglet du hub).
- **Une action de la carte.** `actions` (4 au plus) :
  `{id, label, icon?, do, item?, key?, value?, by?, then?, confirm?}`.
  - `do: "open"` ouvre l'app (sur `item` s'il y en a un).
  - `do: "set"` écrit `value` (JSON, 1 Ko) sous `key` dans le stockage
    clé-valeur de l'app ; `do: "add"` ajoute `by` (1 par défaut) au nombre
    rangé sous `key`. Le cœur les joue sans l'app, avec ses droits à elle :
    il faut `storage:kv:readwrite`, approuvé. L'app relit la valeur à son
    prochain lancement et redonne sa carte.
  - `then` : les champs d'une entrée de `timeline` que la carte montre
    aussitôt après (« Logged », le nouveau compte).
  - `confirm: true` : un second toucher dans les 4 s (« Confirm: Reset »).
  - Une action qu'aucune brique ne nomme devient un bouton en bas du
    widget ; une brique qui porte `action: "<id>"` la joue à sa place.
    Une brique ne montre pas toujours le verbe : `set` et `add` lancés par
    une brique demandent un second toucher qui le dit (« Tap again: +1
    glass »). La racine ne porte pas d'action (elle ouvre l'app).
  - `add` refuse une clé qui ne contient pas un nombre (rien n'est
    écrasé) ; deux entiers donnent un entier.
  - Une fois l'écriture faite, l'action réussit même si `then` ne peut pas
    s'afficher (le cœur refuse d'ailleurs dès l'envoi un `then` qui
    rendrait la carte trop grosse). `then` passe devant les entrées de
    `timeline` déjà passées.
  - Une app Web s'ouvre sans le repère.
- Chaque action est notée dans le journal d'audit (`widget_action`).

```json
{"value": "3 glasses",
 "actions": [{"id": "drink", "label": "+1 glass", "icon": "plus", "do": "add", "key": "glasses",
              "then": {"value": "4 glasses"}}]}
```

## Les widgets faits par Hubio (W4)

La troisième provenance : un widget **sans app**, que Hubio fait à la
demande (« mets sur mon Home mes dépenses du mois »).

- **Qui le fait.** Hubio confie la demande à l'agent
  `org.hubio.widget-builder` (`task:create-widget`). Celui-ci cherche les
  faits (`os_search`, `fs_read`, `doc_read`, `sheet_read`, `web_search`,
  `web_read`), dessine la carte selon son guide de direction artistique
  (`components/org.hubio.widget-builder/AGENTS.md` : un héros, trois
  niveaux au plus, une couleur d'accent, une heure vivante pour un compte à
  rebours, `expires_ms` pour une donnée qui vieillit), la vérifie et la
  pose.
- **Outils** (`widget:*:create`, permis par défaut : rien de
  l'utilisateur n'est touché ; enlever demande `widget:<id>:remove`, que
  la politique soumet à l'utilisateur) :
  - `widget_check {card}` (`widget:*:read`, une lecture) : la carte en
    **texte JSON** (essais avec Gemini Flash-Lite : un objet est abîmé par
    son décodage contraint, le texte passe), ce que le cœur a remis
    d'aplomb (`fixed` : `view` en texte, nombres entre guillemets, taille
    hors de l'échelle, icône inventée connue, `relevance` qui n'est pas un
    objet, `expires_ms` passé, `name`/`request` glissés dans la carte),
    `now_ms`, et les fautes (une par ligne), ou ce que chaque
    taille dessinera, avec `design` : des conseils quand la carte est
    juste mais terne (pas de thème, que des mots, pas de héros, pas de
    vue S, dessin trop petit ou fondu dans son fond). Ils n'empêchent pas d'enregistrer. La carte est aussi
    **dessinée hors de l'écran** avant la réponse (voir plus bas) ;
  - `widget_save {id?, name, request, card, size?, hub?}` : un widget neuf, posé
    à la fin du Home, ou dans la vue d'ensemble de `hub` (taille M par défaut ; si le Home est plein, il
    attend dans Edit Home, et la réponse le dit), ou la mise à jour d'un
    widget fait avant (`id`) ; Pulse dit « Hubio added the widget … » ;
    poser le bloc ne change pas qui a rangé le Home ;
  - `widget_delete {id}` : il part, avec son bloc.
  Un agent ne met à jour ni n'enlève que les widgets qu'il a faits. Les
  ids sont opaques (`w1`, `w2`…) : ils ne répètent pas le nom. Rien ne se
  défait par Undo : on redemande à Hubio.
- **La carte** est celle d'une app, vérifiée pareil, **sans** `actions`,
  `item` (nulle part, timeline comprise) ni `error` : rien à ouvrir, à
  écrire ni à rafraîchir. Sur le Home, ce n'est pas un bouton. Le cœur garde le nom, la demande de
  l'utilisateur (pour refaire ou rafraîchir le widget) et l'agent qui l'a
  fait, dans `<état>/user-widgets.json` (relu et revérifié au démarrage :
  id, nom, demande et carte ; un widget invalide est écarté et noté dans
  le journal), 50 au plus.
- **Sur le Home**, c'est un bloc `mywidget:<id>` (S, M, L), que l'agent du
  Home voit sous un nom neutre (« A widget Hubio made ») : le nom choisi
  reste une donnée de l'utilisateur.
- **Dans un hub**, c'est un bloc `{"kind": "widget", "widget": "w1"}` de la
  vue d'ensemble, posé par `widget_save` (`hub`), par `hub_update`, ou par
  l'utilisateur (« Arrange the overview »). Le hub du thread ne demande rien
  de plus que `widget:*:create` (comme une app créée dans un thread) ; un
  autre hub demande aussi `hub:<id>:update`. L'interface reçoit la carte
  avec le hub (`widgets`), les agents seulement l'identifiant.
- **Rafraîchir** : redemander à Hubio (« update my spending widget ») ;
  l'agent reprend la demande gardée et refait la carte par son `id`. Un
  rafraîchissement planifié (routine) viendra plus tard.

### L'agent regarde son widget

`widget_check` attend que la carte soit dessinée, 12 s au plus une fois son tour venu, sans tenir le
verrou du cœur (`Booth`, `crates/hubio-tools/src/widget.rs`) :

1. l'accueil apprend par `pulse_view` (`draft`) qu'une carte attend ; le
   shell charge `#/draft?id=…` dans une vue à elle, jamais peinte dans la
   fenêtre ;
2. la page dessine la carte en S, M et L avec le code du Home, mesure ce qui
   ne va pas (`measure.ts` : texte coupé, mot trop long, partie hors de la carte,
   vide), aussi aux largeurs d'un petit écran, et le dit au cœur ;
3. le shell prend l'image (PNG) et la donne au cœur.

L'agent reçoit `seen` (les mesures, utiles même à un modèle qui ne voit pas)
et l'image si son modèle voit : Claude, GPT par l'API d'OpenAI, Gemini, et
ces trois-là par OpenRouter quand le modèle est choisi par son nom (pas
`openrouter/auto`). Les autres n'ont que le texte. Seule la dernière
image reste dans la conversation, et le journal n'en garde aucune. Un agent
connecté (MCP) n'a que le texte. Sans interface (pas d'écran), rien n'attend et `drawn` dit que la
carte n'a pas été dessinée : l'agent ne peut pas prétendre l'avoir vue.
