# Deux choses côte à côte

Une app ou une page Web peut rester à droite de l'écran pendant qu'on va d'un
endroit à l'autre à gauche : lire une facture et remplir un tableau, suivre une
recette et écrire sa liste. Ce qui est à droite ne bouge pas quand la gauche
change de page ; la gauche peut être une app, un hub, Files, l'agenda ou Home.

## Pour l'utilisateur

- <kbd>Ctrl</kbd>+<kbd>Maj</kbd>+<kbd>D</kbd> (ou <kbd>Super</kbd>+<kbd>D</kbd>,
  ou le bouton du panneau dans la barre) : l'app devant va à droite, et la
  gauche revient à l'endroit d'avant.
- Pendant une visite : la page visitée reste, à droite, comme un onglet du hub
  où l'on est (ou de Home).
- Le même raccourci avec une app de chaque côté : elles échangent leurs
  places. Sans app à gauche : celle de droite reprend tout l'écran.
- Le bord entre les deux se tire ; un double clic partage par moitiés. La
  largeur est gardée.
- La barre de titre à droite : reprendre tout l'écran, fermer.
- Un clic dans l'app de droite lui donne le clavier, et avec lui ce qui vise
  « la page devant » : chercher, zoomer, recharger, fermer.
- Rouvrir l'app (la galerie, son onglet dans le hub) lui rend tout l'écran.
- Un lien de la page de droite qui veut une page à lui s'ouvre à gauche.

Avec moins de 1000 pixels pour elles, les pages de Hubio se resserrent (classe
`is-tight` du layout) : les threads passent sous les blocs, les détails d'un
fichier sous la liste. Docs et Tables montrent alors la liste ou le document,
un à la fois, avec un retour.

## Comment c'est fait

L'accueil fait la place : le layout rétrécit la page de la largeur
`--beside`, `Beside.svelte` dessine la barre de titre et le bord, et
`#lib/beside.svelte.ts` décide de ce qui va où. Il dit au shell où dessiner
l'app : `hubio://shell/beside?id=&x=&y=&w=&h=`. La session garde ce cadre avec
la vue (`AppView::beside`, une seule à la fois) ; `focus` et une nouvelle
ouverture l'effacent. Alt+Tab passe cette vue, comme celles qui flottent.

Dans le moteur, chaque app a maintenant son propre tampon : une WebView a
toujours la taille du sien, et deux apps de tailles différentes sont à
l'écran. Une app cachée réduit le sien à un pixel, donc il ne coûte de la
place que tant qu'elle se voit. Les menus, Hubio et les visites passent
par-dessus les deux côtés et les assombrissent ensemble.

## Limites connues

- Deux colonnes, pas plus ; ce qui est à droite n'est pas rouvert après un
  redémarrage.
- Les apps Linux ont leur propre fenêtre : elles ne vont pas à droite.
