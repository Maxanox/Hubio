# KaTeX 0.16.47 (licence MIT, voir LICENSE)

Copie de `node_modules/katex/dist` : `katex.min.js`, `katex.min.css` (sources
des polices réduites au woff2) et `fonts/*.woff2`. Compilé dans hubio-shell
et servi à toute fenêtre sous `hubio://theme/katex/` (app Notes).
L'interface (ui/src) passe par le paquet npm `katex`, via svelte-streamdown.

Mettre à jour : recopier ces fichiers depuis la nouvelle version, enlever les
sources woff/ttf de la feuille, puis recompiler le shell (les polices sont
listées une à une dans crates/hubio-shell/src/bridge.rs, THEME).
