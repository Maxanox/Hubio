# Mouvement de l'interface

L'interface répond tout de suite, le mouvement accompagne : il montre d'où
vient une chose, confirme un geste ou signale qu'un agent attend
l'utilisateur. Jamais décoratif (décision 24 de [decisions.md](decisions.md)).

## Les jetons

Dans `ui/theme/hubio.css`, donc aussi pour les apps (`hubio://theme/hubio.css`).

| Jeton | Valeur | Pour |
|---|---|---|
| `--hb-motion-1` | 200 ms | survol, appui, couleur |
| `--hb-motion-2` | 360 ms | surlignage qui glisse, entrée d'un contenu |
| `--hb-motion-3` | 480 ms | panneau, conversation, déplacement dans une liste |
| `--hb-motion-out` | 160 ms | toute fermeture |
| `--hb-move-1` à `-3` | comme `--hb-motion-*` | ce qui se déplace (zéro en mouvement réduit) |
| `--hb-ease-out` | `cubic-bezier(0.2, 0, 0, 1)` | partout : part vite, se pose doucement |

Une transition de couleur ou d'opacité prend un `--hb-motion-*` ; une
transition de `transform`, de taille ou de position prend un `--hb-move-*`.

## Les règles

- On anime `transform` et `opacity`, plus les couleurs et les ombres de
  petits éléments. Pas la taille d'une boîte de page.
- Le contenu entre (`.hb-enter` : fondu et montée de 6 px), les barres ne
  bougent pas. Jamais `.hb-enter` sur la page entière, ni sur un élément qui
  contient du `position: fixed`.
- Une fermeture est plus courte que l'ouverture et part sans élan (pas de
  courbe `ease-in`, qui donne une impression de retard).
- Rien en boucle, sauf le point d'un agent au travail.
- Pas de carte qui se soulève au survol : seul le fond change. L'appui
  enfonce un bouton d'un rien (`scale(0.97)`, 60 ms).
- Le texte tapé, le défilement et l'horloge restent immédiats.

## Ce qui existe

- **Survol, appui, focus** : dans les classes `.hb-btn`, `.hb-row`,
  `.hb-input` du thème. Un composant qui a ses propres éléments cliquables
  reprend les mêmes transitions avec les jetons.
- **Surlignage qui glisse** : l'action `glisse` de `ui/src/lib/glisse.ts`,
  sur un groupe dont un élément est actif (Hubs | Apps dans la barre, onglets
  d'un hub). Elle pose un `.hb-glide` sous l'élément actif et le déplace
  quand il change. Avec `cle`, le surlignage repart de sa place d'avant
  quand le groupe est recréé par un changement de page.
- **Entrée d'un contenu** : la classe `.hb-enter` sur le corps d'une page ou
  le contenu d'un onglet.
- **Panneaux et surfaces qui s'ouvrent** : `.hb-panel-in` (panneau latéral,
  avec `.hb-scrim-in` sur son voile), `.hb-pop-in` (menu, liste déroulante :
  celle des `<select>` l'a d'office), `.hb-rise-in` (surface qui monte d'une
  barre, comme la conversation d'un hub). La fermeture est immédiate : sans
  l'API Web Animations, un `{#if}` ne peut pas attendre une sortie.
- **Conversation** : un échange entre avec `.hb-enter`. Sous la réponse en
  cours, `Activite.svelte` dit ce que fait l'agent (« Réfléchit », « Lit un
  fichier », « Attend ton accord ») avec la durée qui défile ; le libellé
  vient du fil d'événements (`ui/src/lib/activite.ts`). Les trois points
  `.hb-dots` sont, avec le point d'un agent au travail, la seule boucle.
  `ThreadNote.svelte` note sous une réponse le thread qu'elle a lancé.
- **Texte des réponses** : `Reponse.svelte` le rend en Markdown avec
  svelte-streamdown (MIT), qui accepte un texte encore incomplet. Sous Servo
  les listes numérotées affichent « 0. » et les compteurs CSS restent à zéro :
  le composant pose lui-même les numéros.
- **Listes vivantes** : l'action `vivante` de `ui/src/lib/vivante.ts` sur
  une liste dont les éléments portent `data-vivant={id}` (les threads de
  l'accueil). Un élément qui change de place, même recréé dans un autre
  groupe, glisse de l'ancienne à la nouvelle ; un nouveau venu entre en fondu.
- **Compteurs** : `Compteur.svelte`, le nouveau chiffre monte à sa place
  (`.hb-tick`). **Cloche** : `.hb-nudge` une fois quand une demande d'accord
  arrive. **Agent au travail** : `.hb-breathe` sur son point.
- **Mouvement réduit** : Réglages, Interface, « Réduire les animations ». Le
  cœur garde `interface.reduce_motion` (`get_settings`, `set_settings`),
  l'interface pose `hb-reduce-motion` sur `<html>` (`ui/src/lib/mouvement.ts`) :
  les `--hb-move-*` passent à zéro, les fondus à 100 ms. Les apps ne le
  reçoivent pas encore.

## Servo 0.8 : ce qui marche et ce qui manque

Vérifié dans le vrai moteur, en rendu logiciel (llvmpipe).

- Marchent : les transitions CSS (`transform`, `opacity`, couleurs,
  `box-shadow`, `width`), `transitionend`, `cubic-bezier()`, les `@keyframes`
  écrits dans une feuille de la page.
- Manquent : l'API Web Animations (`element.animate`), donc les `transition:`
  et `animate:flip` de Svelte 5 ne font rien ; les transitions de vue ;
  `@starting-style` ; `IntersectionObserver` ; `prefers-reduced-motion` ;
  `scrollbar-width` et `scrollbar-color` (Servo ne dessine d'ailleurs aucune
  barre de défilement).
- Un `@keyframes` dans une feuille **injectée** par le shell fait planter
  Stylo : les mettre dans le thème.
- `ResizeObserver` et `document.fonts.ready` rappellent dès l'inscription :
  un code qui « suit sans animer » sur ces signaux ne doit pas court-circuiter
  une animation en attente (voir `placer` dans `glisse.ts`).
- Fluidité : un petit élément glisse à près de 100 images par seconde ; le
  fondu d'une zone de 700 × 860 px tombe vers 50. D'où des entrées courtes,
  sur le contenu seulement.

Pour voir une transition image par image sous Xvfb : enregistrer la zone
avec `ffmpeg -f x11grab -framerate 60` pendant un clic `xdotool`, puis en
faire une mosaïque (`-vf tile`).
