# L'apparence de Hubio

Settings › Appearance : Hubio prend les goûts de son utilisateur, et ses
agents les connaissent (décision 73).

## Ce qui se règle

| Réglage | Valeurs |
|---|---|
| `theme` | `dark`, `light`, `auto` (clair de 7 h à 19 h) |
| `accent` | huit noms, ou `#rrggbb` |
| `ground` (la teinte du fond) | huit noms, ou `#rrggbb` |
| `backdrop` (derrière les pages) | `glow`, `plain`, `aurora`, `dusk`, `meadow`, `paper` |
| `font` | `clean` (Inter), `rounded` (Nunito), `serif` (Source Serif 4), `mono` |
| `corners` | `soft`, `round`, `square` |
| `blocks` (les blocs que Hubio dessine sur le Home) | `colourful`, `quiet` |
| `notes` | l'ambiance voulue, en toutes lettres (2 000 caractères) |

Neuf looks tout prêts servent de point de départ. Une couleur libre ne rend
jamais Hubio illisible : d'un fond on ne garde que la teinte (et une part
bornée de sa force), et un accent est éclairci ou foncé jusqu'à un contraste
de 4,5:1.

## Le chemin

1. **Le cœur garde les choix** (`settings.json`, `appearance` ;
   `crates/hubio-core/src/appearance.rs`). Ce sont des noms et des couleurs,
   jamais du CSS. Méthodes `get_appearance` et `set_appearance` (une partie
   seulement, le reste ne bouge pas).
2. **L'interface calcule les jetons** `--hb-*` (`ui/src/lib/look.ts`, une
   fonction pure) et les pose sur `<html>`
   (`ui/src/lib/appearance.svelte.ts`). Les icônes SVG, que Servo dessine
   sans la cascade, prennent leurs couleurs de `palette.svelte.ts` : les lire
   dans un gabarit ou un `$derived`, jamais une fois pour toutes.
3. **Le shell les donne aux apps** (`hubio://shell/appearance`,
   `crates/hubio-shell/src/appearance.rs`) : ajoutés à la fin de
   `hubio://theme/hubio.css` pour celles qui s'ouvrent, posés sur la page de
   celles qui sont ouvertes. Un site Web, lui, reçoit seulement
   `prefers-color-scheme`.

Une app qui n'emploie que les jetons suit donc sans rien faire.

## Ce que Hubio en fait

- `appearance_get` et `appearance_set` : « fais-moi quelque chose de plus
  chaleureux ». Permis par défaut (Settings › Safety peut le changer), défait
  d'un clic dans la page ou par `changes_undo`. Si le look a changé depuis,
  rien n'est défait. `appearance_set` ne peut pas écrire les `notes` : elles
  sont à l'utilisateur.
- Tout agent qui dessine (il a `app_create`, `widget_save`, `home_arrange` ou
  `appearance_set`) reçoit au début de sa tâche le look actuel et les `notes`
  (`agent_style`). Elles portent sur le style seulement : elles ne donnent ni
  tâche ni droit, et la demande du moment passe avant.
- Les `notes` partent donc au modèle choisi avec tout ce que font ces
  agents, Hubio lui-même compris (chacune de ses réponses) ; la page le dit.
  Une tâche privée reste sur le modèle local, notes comprises, comme le veut
  Settings › Safety.
