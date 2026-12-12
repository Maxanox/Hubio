# Les apps qui flottent (picture-in-picture)

Une app peut rester sous les yeux pendant qu'on fait autre chose : elle
**flotte** dans une petite fenêtre par-dessus tout le reste (accueil, hubs,
autres apps), qu'on déplace en tenant sa barre et qu'on agrandit par le coin.
Exemple : le minuteur `org.atelier.focus-timer` du registre de démonstration.
Décision 29 dans [decisions.md](decisions.md). Maquettes :
`pip/p1-float-button.png`, `p2-floating.png`, `p3-move-resize.png` dans les
fichiers du projet.

## Le manifeste

Seule une app qui le déclare peut flotter :

```toml
[pip]
size = [300, 210]      # taille de départ de l'app, en pixels CSS (facultatif)
min_size = [200, 140]  # taille minimale (facultatif)
```

Sans `size`, 320 × 220 ; sans `min_size`, 220 × 150 (ou `size` si elle est
plus petite). Bornes : de 160 × 100 à 1600 × 1200. La table n'existe que pour
`kind = "app"` ; elle ne donne aucun droit. Une app ouverte comme vue d'un
hub ne flotte pas (elle reste dans son hub). L'app doit rester lisible
petite : le minuteur dimensionne ses chiffres en `vmin`.

## Pour l'utilisateur

- **Float** (ou Super+P, Ctrl+Alt+P sous WSL) dans la barre d'une app ouverte
  seule : elle part en bas à droite, à sa taille de départ, et l'on revient
  à la page d'avant.
- La barre de la fenêtre : l'icône et le nom, ↗ pour la remettre en grand,
  × pour la fermer. On la déplace en tenant la barre, on la redimensionne
  par le coin en bas à droite.
- Super+P sans app devant ramène en grand la dernière qui flotte.
- Alt+Tab passe les apps qui flottent : elles restent où elles sont.
- Hubio (Super+K) les cache le temps d’être ouvert, puis les ramène à leur place (`hubio://shell/float_hidden?on=1`).
- Ouvrir l'app depuis la galerie la remet en grand.

## Comment c'est fait

La session (`crates/hubio-shell/src/session.rs`) garde, pour chaque vue, ses
tailles `[pip]` et son **cadre** s'il flotte (`FloatFrame` : x, y, largeur,
hauteur, hauteur de la barre, en pixels CSS de l'accueil). L'app occupe le
cadre moins la barre et un bord de 1 px. Pont de l'accueil :
`hubio://shell/float?id=` (place par défaut), `&x=&y=&w=&h=&bar=` (déplacer,
redimensionner ; la taille minimale s'applique), `&off=1` (revenir).
`hubio://shell/windows` donne `pip` et `floating` de chaque vue.

Le rendu (`crates/hubio-shell/src/engine/`) :

- une app qui a `[pip]` a **son propre tampon** dès son ouverture (les autres
  partagent le tampon commun) : elle peut être dessinée en même temps que
  l'app du premier plan sans être rechargée ;
- l'accueil dessine le **cadre** (`FloatingFrames.svelte`, monté par le
  layout sur toutes les pages) : barre de titre, bord, poignée ;
- la copie de Servo (`glBlitFramebuffer`) est un rectangle opaque. Pour les
  coins arrondis, `engine/floating.rs` compose la fenêtre lui-même : il garde
  le cadre de l'accueil juste après la copie de l'accueil, puis, après celle
  de l'app du premier plan, garde ce qu'il y a sous la fenêtre, y copie
  l'app, la garde, et dessine un seul rectangle avec un shader (ombre, cadre,
  app, coins arrondis lissés). Les copies sont de petites zones, faites par
  le GPU. Tout l'état OpenGL touché est remis comme avant (WebRender partage
  le contexte et se souvient de ce qu'il a lié) ;
- les clics : dans l'app → l'app ; sur la barre, le bord et la poignée →
  l'accueil, qui reçoit ensuite tous les mouvements jusqu'au relâchement.

Rayon (14 px), barre (32 px) et poignée (16 px) sont des constantes de
`FloatFrame`, reprises dans `FloatingFrames.svelte`.

## Limites connues

- Les pixels CSS de l'accueil sont pris pour des pixels de la fenêtre, comme
  pour la zone des apps (`viewport`) : à revoir avec un écran à densité 2.
- Le modal Super+K (autre fil) devra passer au-dessus : il est dessiné par
  l'accueil, sous les apps. Le plus simple sera de cacher les apps qui
  flottent tant qu'il est ouvert.
- Une seule app de la démo le déclare (le minuteur). Les apps Web peuvent le
  déclarer aussi (une vidéo YouTube qui flotte).
