# Visiter une page du Web

Hubio n'a pas de navigateur (principe de Maxence, 11 décembre 2026 : le Web
se fond dans l'OS). Un lien `https://` s'ouvre **en visite** : la page vient
par-dessus l'endroit où l'on est (accueil, hub, app), dans une feuille aux
coins arrondis, et le reste s'assombrit. On la ferme (Échap, la croix, un
clic à côté) et l'on se retrouve exactement où l'on était. Décision 30 dans
[decisions.md](decisions.md). Maquettes : `web/a1-visit-over-the-hub.png` et
le document « Le Web dans Hubio, sans navigateur » dans les fichiers du
projet. C'est le lot 1 ; garder une page dans un hub, Super+K, « Make it an
app », l'accord des agents, la recherche et le lecteur sont les lots suivants.

## Pour l'utilisateur

- Un lien `https://` cliqué dans l'accueil (réponse de Hubio, note d'un
  thread, page d'un hub) s'ouvre en visite. Ouvert depuis le modal Super+K,
  il ferme d'abord le modal.
- Un lien d'une **app Web** vers un autre site que le sien s'ouvre aussi en
  visite (avant : il ne faisait rien). L'app reste sur sa page.
- Il n'y a pas de barre d'adresse. Le **bandeau** de la feuille porte :
  retour, suivant, recharger ; la **pastille du site** (cadenas, nom de
  domaine, le domaine enregistrable en gras) ; le titre de la page ;
  « Visiting · nothing is kept » ; la croix. Le bandeau est dessiné par
  l'accueil, jamais par la page : une page ne peut pas imiter la pastille.
- Un clic sur la pastille déplie la **fiche du site** : connexion vérifiée,
  visite jetable, « Cannot see Hubio », adresse complète.
- Une seule visite à la fois : un autre lien remplace la page de la visite.
- Le modal Super+K cache la visite et la ramène à sa fermeture.

## La boîte jetable (ce que « nothing is kept » veut dire)

Un lien que l'utilisateur ouvre lui-même se charge **sans approbation**
(validé par Maxence le 12 décembre 2026). C'est la seule règle de sécurité
assouplie ; en échange, la visite ne laisse rien :

- la page n'a **aucun accès à `hubio://`** (ni API, ni SDK, ni actions du
  shell ; réponse 403), aucun script de Hubio n'y est injecté ;
- elle ne charge que du `https://` vers un nom de domaine (pas d'adresse IP,
  pas de nom d'une seule étiquette, pas d'identifiants dans l'adresse) ;
- le shell note chaque site contacté pendant la visite (domaine
  enregistrable, liste des suffixes publics) et, à la fermeture, **efface**
  pour ces sites les cookies, le stockage local et le stockage de session,
  puis vide le cache HTTP. Les sites gardés comme apps Web approuvées
  (`web:<domaine>:browse`) ne sont pas effacés : on ne déconnecte pas
  YouTube parce qu'une visite l'a croisé ;
- rien n'est écrit dans le cœur : ni historique, ni « récents ».

## Qui peut ouvrir une visite

- l'accueil (`hubio://shell/visit?url=`, réservé à l'accueil comme toutes les
  actions du shell) ;
- une app Web, par un lien du cadre principal vers un autre site.

Une app Hubio ordinaire **ne peut pas** : elle n'a pas de réseau, et ouvrir
une adresse de son choix serait un canal pour faire sortir des données. Un
agent ne peut pas non plus (son accord, sur place, est le lot 5).

## Technique

- `session.rs` : `Visit` (adresse, titre, historique, cadre), commandes
  `OpenVisit`, `LoadVisit`, `NavVisit`, `CloseVisit`.
- `bridge.rs` : rôle `Visit` ; actions `visit`, `visit_frame`
  (`x`, `y`, `w`, `h`, `bar` : le cadre que l'accueil a dessiné), `visit_nav`
  (`do=back|forward|reload`), `visit_close` ; `windows` rend aussi `visit`.
- `engine/servo.rs` : la visite a sa propre WebView et son propre tampon,
  composée après tout le reste par le peintre des fenêtres flottantes
  (`engine/floating.rs`, coins arrondis, plus un voile `u_dim` sur tout
  l'écran). Les clics hors du contenu vont à l'accueil ; le clavier va à la
  page tant que le dernier clic n'était pas sur l'accueil ; Échap est pris
  par le shell.
- `ui/src/lib/components/home/VisitSheet.svelte` : le bandeau, la fiche, et
  le gestionnaire qui transforme les liens `https://` de l'accueil en visites.

## Limites connues

- Servo 0.8 n'a pas de mode privé par WebView : la visite partage le profil
  du moteur. Pendant la visite, une page voit donc les cookies d'un site
  gardé comme app Web (comme dans un navigateur) ; l'effacement se fait à la
  fermeture, pas par cloisonnement.
- IndexedDB n'est pas effacé (Servo ne l'expose pas dans `clear_site_data`).
- Un lien qui demande une nouvelle fenêtre (`target="_blank"`,
  `window.open`) ne fait rien.
- Pas de vidéo ni de musique (voir [apps-web.md](apps-web.md)), pas de
  téléchargement, pas de recherche dans la page.
- Le lecteur (Reader / Live page), « Keep in hub » et « Make it an app » ne
  sont pas encore là : le bandeau n'a que la navigation.
