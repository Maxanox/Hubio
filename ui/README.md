# Interface du shell Hubio

SvelteKit (Svelte 5), compilé en fichiers statiques par `adapter-static` en
mode application monopage. `hubio-shell` sert `build/` sous `hubio://ui/` ; la
page ne parle au cœur que par `hubio://core/…`, via le client typé de
`src/lib/core.ts` (qui suit l'interface `user` de `wit/hubio.wit`).

Composants : [shadcn-svelte](https://shadcn-svelte.com) (style « vega »,
copiés dans `src/lib/components/ui/`, à nous de les modifier), Tailwind 4 et
les icônes [Lucide](https://lucide.dev) (`@lucide/svelte`). Le thème est dans
`src/app.css` : les variables shadcn, et les jetons `--hb-*` de l'accueil
(couleurs, rayons, tailles de texte), que tout composant de
`src/lib/components/home/` utilise au lieu de valeurs en dur. Les icônes SVG
reprennent ces couleurs en `rgb()` depuis `src/lib/palette.ts`. La police est
Inter, embarquée (`src/lib/fonts/`, licence OFL). Deux écarts de Servo sont contournés, voir
`src/lib/servo-compat.ts` et `docs/essai-servo.md`.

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
