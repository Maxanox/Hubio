# Les icônes

Tout l'OS prend ses icônes dans deux jeux, et choisit celle qui montre le
mieux la chose (demande de Maxence, 24 décembre 2026) :

- [Lucide](https://lucide.dev) (ISC), au trait ;
- [Phosphor](https://phosphoricons.com) (MIT), qui a des sujets que Lucide n'a
  pas et quatre dessins par icône : `regular`, `bold`, `fill`, `duotone`.

## Laquelle choisir

1. L'icône qui montre exactement la chose gagne, quel que soit son jeu.
2. À égalité :
   - **une commande** (fermer, chercher, revenir, régler, menu) : Lucide ;
   - **une identité** (une app, un hub, un agent, un sujet) : Phosphor
     `duotone`, à partir de 16 px. Plus petit : `regular` ;
   - **un état plein** (aimé, épinglé, joué) : Phosphor `fill`.
3. Un seul jeu et un seul dessin dans une même rangée ou un même widget.

## Dans une page de Hubio

```svelte
import SearchIcon from '@lucide/svelte/icons/search';
import GuitarIcon from 'phosphor-svelte/lib/GuitarIcon';

<GuitarIcon class="size-5" weight="duotone" color="rgb({rgb})" />
```

Une icône par import, jamais le paquet entier. `iconColors()`
(`ui/src/lib/servo-compat.ts`) donne sa couleur aux deux jeux sous Servo. Une
icône dont le nom vient d'une donnée passe par `NamedIcon.svelte`.

## Dans un widget

`{"type": "icon", "name": "ph:guitar", "weight": "duotone", "color": "text",
"fill": "accent"}`. Un nom simple est une icône Lucide, `ph:` une icône
Phosphor. `fill` colore l'intérieur d'une icône Lucide, ou la couche pâle d'un
`duotone`. Le cœur accepte tous les noms des deux jeux, anciens noms compris,
et ajoute `ph:` quand seul Phosphor a l'icône. Un nom inconnu est refusé, avec
les plus proches.

L'outil `icon_search` (droit `widget:*:read`) cherche par sujet, en anglais,
jusqu'à huit à la fois.

## Dans une app

```js
import { icon } from "hubio://sdk/hubio.js";
button.append(icon("search", { size: 16 }));
title.prepend(icon("ph:guitar", { weight: "duotone", size: 24, color: "var(--h-accent)" }));
```

Le shell sert les dessins sous `hubio://theme/icons/lucide/<nom>.svg` et
`hubio://theme/icons/ph/<dessin>/<nom>.svg`, en `currentColor`. La fonction
`icon` les met dans la page à la bonne couleur (Servo dessine un SVG hors de
la cascade) et suit le thème.

## D'où elles viennent

`crates/hubio-icons` : les noms, les mots de recherche et les dessins, écrits
par `scripts/icons.mjs` (qui dit comment les mettre à jour). Le cœur s'en sert
pour vérifier et chercher, le shell pour servir.
