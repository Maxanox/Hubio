# Des morceaux de Hubio en GPUI (expérience)

Question de Maxence (24 décembre 2026) : y a-t-il des cas où
[GPUI](https://github.com/zed-industries/gpui), le moteur d'interface de Zed,
apporte un gain à Hubio sans perte d'ergonomie ? Cette branche n'est pas faite
pour `main`. Servo et SvelteKit restent la base de l'interface.

**Décision (Maxence, 24 décembre 2026) : pas de GPUI dans Hubio pour l'instant.**
L'expérience est gardée comme référence. Les « oui » ci-dessous disent par où
commencer si la question revient.

## Verdict, pièce par pièce

| Pièce | Verdict | Pourquoi |
|---|---|---|
| Écran de verrouillage | **Oui, premier candidat** | Un petit programme à part, qui n'a besoin ni du Web ni des apps. 113 Mo au lieu de 243 Mo pour la même page dans un second Servo. S'il plante, l'écran reste noir et verrouillé. |
| Pulse au-dessus des apps natives | **Oui, en complément** | Aujourd'hui Pulse disparaît derrière Steam ou un terminal. Ici on répond à une demande sans quitter l'app. Coût : environ 105 Mo de plus, et une deuxième version de Pulse à tenir à jour. |
| Pulse dans Hubio | **Non** | Celui de Svelte fait tout, et deux dessins du même objet finiraient par diverger. |
| Sélecteur Alt+Tab | **Pas encore** | Il marche, mais lancé à la demande il met 1,2 s à paraître. Il devrait rester en mémoire, et connaître aussi les apps ouvertes dans le shell. |
| Listes géantes (100 000 lignes) | **Non** | Moins de processeur, mais une fluidité proche de celle de Servo quand la page ne dessine que les lignes visibles. |
| Le reste (Home, hubs, apps) | **Non** | Ce sont des pages : elles viennent des apps, des agents et du Web. |

Le vrai gain vient surtout du **compositeur** : une surface réservée au système,
par-dessus tout, et un verrouillage qu'il tient lui-même. Un autre dessinateur
que GPUI pourrait s'y brancher.

## Mesures

Machine sans carte graphique : tout est dessiné par le processeur (llvmpipe pour
Servo, lavapipe pour GPUI), écran de 1280 x 800. **Seules les comparaisons
comptent**, et l'écart devrait se réduire avec une vraie carte graphique.
Refaire : `HUBIO_BIN=<dossier des binaires> python3 bench.py start|pulse|rows`.

| | GPUI | Servo |
|---|---|---|
| Pulse, musique en cours | 9 % d'un cœur, 50 images/s | 83 % d'un cœur, 24 images/s |
| dont hors dessin | 4 % | 17 % |
| Pulse, changement de forme (600 ms) | 30 images | 13 images |
| Pulse au repos | 0,3 % | 0,5 à 1 % |
| Mémoire de Pulse | 105 Mo, en plus du shell | compris dans le shell (environ 345 Mo) |
| Verrouillage, mémoire | 113 Mo | 243 Mo (processus à part) |
| Verrouillage, première image | 1 181 ms | **514 ms** |
| 100 000 lignes qui défilent | 41 % d'un cœur, 27 images/s, 129 Mo | 110 %, 22 images/s, 225 Mo |
| Binaire | 41 Mo | 204 Mo (tout le shell) |

- Une partie de l'écart sur Pulse vient de la taille de la surface : GPUI ne
  redessine que Pulse, Servo toute la fenêtre. Une animation plus légère côté
  Svelte (`transform` au lieu de `height`) n'y change rien : 82,9 % au lieu de
  83,2 %.
- Le démarrage plus lent de GPUI semble venir de Vulkan en logiciel (0,6 s
  environ d'après `strace`). À vérifier sur une vraie carte.

- Près de la moitié des 105 Mo de Pulse (48 Mo environ) sont les bibliothèques
  du pilote Vulkan, surtout celles du rendu logiciel. GPUI et notre code font le
  reste. À mesurer aussi sur une vraie carte.

## Ergonomie

| | Résultat |
|---|---|
| Aspect | Mêmes couleurs, police, tailles et durées : les jetons sont lus dans `ui/theme/hubio.css`. Texte un peu plus gras. |
| Souris | Clics et frappe à côté de Pulse vont à l'app. Ouverture après 600 ms de repos ou au clic, comme l'original. « Deny » a bien refusé la demande depuis un terminal. |
| Clavier | Verrouillage et sélecteur : complets, « é » et « ê » compris en clavier français. **Pulse n'a pas encore d'accès au clavier.** |
| Lecteur d'écran | GPUI expose les boutons, les libellés et le champ du mot de passe (lu par AT-SPI). L'accueil de Hubio sous Servo n'expose **rien** aujourd'hui. |
| Réglages | Taille de l'interface, mouvement réduit et thème choisis dans Settings ne sont pas encore suivis. |

## Sécurité

- Seuls les programmes lancés par le compositeur peuvent se dessiner par-dessus
  les apps. Le même binaire lancé par une app est refusé : une app ne peut pas
  montrer une fausse demande d'accord.
- Le verrouillage appartient au compositeur. Le programme tué, l'écran reste
  noir, les touches n'atteignent pas l'app, et il est relancé. La socket de
  contrôle refuse tout pendant ce temps.
- **Le mot de passe est factice** (`HUBIO_LAB_PASSWORD`, « hubio » par défaut).
  Un vrai demande PAM, dans un petit programme séparé.

## Risques de GPUI

- Avant la 1.0 (0.3.0 ici) : l'API peut changer d'une version à l'autre.
- Il lui faut le tout dernier Rust (1.100 ici, d'où `rust-toolchain.toml`), alors
  que Hubio annonce 1.94.
- Il lui faut un pilote Vulkan. Sans lui, le repli OpenGL a échoué ici et rien
  ne s'affiche : à surveiller sous WSL et en machine virtuelle.
- Pas de `cubic-bezier`, pas de taille animée automatique, champs de texte à
  écrire à la main, et pas de woff2 : les polices de `fonts/` sont celles de
  `ui/theme/fonts` converties en TTF avec fontTools.

## Essayer

```sh
HUBIO_GPUI_LAB=1 scripts/demo.sh compositor
```

Ctrl+Alt+L verrouille (mot de passe : `hubio`). Pulse en GPUI paraît dès qu'une
app native est devant. Quand Hubio est devant, seul son propre Pulse se voit.
La première compilation de GPUI prend plusieurs minutes.

## Fichiers

- `src/` : `pulse.rs`, `lock.rs`, `switcher.rs`, `rows.rs`, et ce qu'ils partagent.
- `compare/` : les mêmes pièces en pages Web, pour mesurer Servo.
- `lab.py`, `bench.py` : l'essai sur un écran caché, et les mesures.
- `crates/hubio-compositor/src/layers.rs` : les surfaces par-dessus les apps et
  le verrouillage (`--overlay`, `--lock`, `--switcher`).
