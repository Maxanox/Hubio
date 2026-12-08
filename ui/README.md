# Interface du shell Hubio

SvelteKit (Svelte 5), compilé en fichiers statiques par `adapter-static` en
mode application monopage. `hubio-shell` sert `build/` sous `hubio://ui/` ; la
page ne parle au cœur que par `hubio://core/…`, via le client typé de
`src/lib/core.ts` (qui suit l'interface `user` de `wit/hubio.wit`).

```sh
npm ci
npm run check   # types et Svelte
npm run build   # → build/
```

`npm run dev` sert la page dans un navigateur ordinaire, mais les appels
`hubio://` n'y répondent pas : pour l'essayer pour de vrai, lancez
`scripts/demo.sh` à la racine du dépôt.
