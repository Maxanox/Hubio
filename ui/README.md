# Interface du shell Hubio

SvelteKit (Svelte 5), compilé en fichiers statiques par `adapter-static` en
mode application monopage. `hubio-shell` sert `build/` sous `hubio://ui/` ; la
page ne parle au cœur que par `hubio://core/…`, via le client typé de
`src/lib/core.ts` (qui suit l'interface `user` de `wit/hubio.wit`).

Composants : [shadcn-svelte](https://shadcn-svelte.com) (style « vega »,
copiés dans `src/lib/components/ui/`, à nous de les modifier), Tailwind 4 et
les icônes [Lucide](https://lucide.dev) (`@lucide/svelte`) et
[Phosphor](https://phosphoricons.com) (`phosphor-svelte`), selon celle qui
montre le mieux la chose (`docs/icons.md`).

Le thème est dans `theme/hubio.css`, en CSS simple : la police (Inter,
embarquée, licence OFL), les jetons `--hb-*` (couleurs, rayons, tailles de
texte) et des classes `.hb-*` (page, barre, bouton, champ, ligne de liste,
étiquette). `src/app.css` l'importe, et le shell sert le même fichier aux apps
sous `hubio://theme/hubio.css`. Règles pour une page ou un composant :

- aucune couleur en dur, toujours un jeton ; les icônes SVG prennent les
  mêmes couleurs en `rgb()` dans `src/lib/palette.svelte.ts` ; elles suivent
  Settings › Appearance (`docs/appearance.md`), clair compris : les lire dans
  un gabarit ou un `$derived` ;
- une page autre que l'accueil : `hb-page` (sous la barre du haut, posée par
  le layout sur toutes les pages), l'en-tête `PageBar`, puis `hb-body`
  avec une colonne de lecture (`hb-column`) et, s'il y a une liste, un panneau
  latéral (`hb-side`) ;
- des lignes sans cadre pour les listes, une carte (`hb-card`) seulement pour
  ce qui demande de l'attention ;
- on tutoie l'utilisateur ;
- le mouvement suit `docs/mouvement.md` : durées et courbe prises dans les
  jetons `--hb-motion-*`, `--hb-move-*` et `--hb-ease-out`, en transitions
  CSS (pas de `transition:` ni d'`animate:` de Svelte, que Servo ne sait pas
  jouer) ; `.hb-enter` sur le contenu qui arrive, l'action `glide` pour un
  groupe de boutons dont un est actif ;
- un lien vers une page se construit avec `resolve('/apps')` de `$app/paths`
  (routeur par fragment, voir `vite.config.ts`) et on navigue avec `goto`,
  jamais `href="/apps"` ni `location.assign`, qui rechargeraient toute
  l'interface ; un `#ancre` ne sert plus d'ancre.

Deux écarts de Servo sont contournés, voir
`src/lib/servo-compat.ts` et `docs/essai-servo.md`.

Formulaires sous Servo : hubio-shell injecte `theme/controls.js` et
`theme/controls.css` dans chaque fenêtre (accueil et apps). Un `<select>`
natif ouvre ainsi une liste d'options dessinée dans la page (Servo laisse
cette liste à l'embarqueur), et un champ vide qui a le focus montre un
curseur. Rien à faire dans une page : écrire `<select class="hb-input">`.
`theme/undo.js` y ajoute Ctrl+Z et Ctrl+Y dans les champs de texte ; une page
qui a les siens arrête la touche (`preventDefault` ou `stopPropagation`).
Servo 0.8 ne connaît pas `:focus-within` (et ignore toute la règle dont la
liste de sélecteurs le contient) : pour le cadre d'un champ composé, poser
une classe au focus (voir `.search.focus` dans Docs).

`text-overflow: ellipsis`, `:has()`, les listes numérotées, `currentColor`
dans un SVG et deux SVG identiques marchent, mais seulement grâce aux morceaux
de Servo portés par Hubio (`third_party/servo-layout/HUBIO.md`).

Pour ajouter un composant, copier sa source depuis le registre shadcn-svelte
(`docs/src/lib/registry/ui/<nom>/` sur GitHub ; licence MIT, voir
`src/lib/components/ui/LICENSE-shadcn-svelte.md`) et sa section de
`styles/style-vega.css` dans `src/lib/components/ui/style-vega.css`, en
remplaçant `$lib/utils.js` par `#lib/utils.js`.

```sh
npm ci
npm run check   # types et Svelte
npm run build   # → build/
```

`npm run dev` sert la page dans un navigateur ordinaire, mais les appels
`hubio://` n'y répondent pas : pour l'essayer pour de vrai, lancez
`scripts/demo.sh` à la racine du dépôt.

## Pages de base, gardées en mémoire

Les pages entre lesquelles on passe par la barre système (Home, Hubs, Apps,
Games, Store) sont des composants de `src/lib/pages/`, listés dans
`src/lib/pages/base.ts`. Le layout les monte une fois et les garde : passer
de l'une à l'autre montre une page déjà prête (environ 13 ms de script au
lieu de 25 à 55, et le défilement comme la saisie restent en place). Le
`+page.svelte` de leur route est vide.

Pour en ajouter une, suis les quatre étapes écrites en tête de `base.ts`.
La règle qui compte : la page reçoit `active` et ne sonde, n'écoute et ne
parle au shell que si elle est vraie.
