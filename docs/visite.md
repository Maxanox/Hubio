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

- Un lien `https://` cliqué dans l'accueil (une réponse de Hubio, un
  thread) s'ouvre en visite. Ouvert depuis le modal Super+K, il ferme
  d'abord le modal. Les liens à l'intérieur d'une app (un doc dans Docs,
  la vue d'un hub) ne sont pas concernés : l'accueil ne les voit pas.
- Une adresse tapée dans **Super+K** (`google.com`, `www.lisboacard.org/prices`,
  `https://…`) propose en premier « Visit <site> » (groupe « On the Web ») :
  Entrée ouvre la visite. Un mot seul ou un nom de fichier (`notes.md`)
  n'est pas une adresse. Pour tout autre texte, « Search the Web » arrive
  en dernier.
- **Super+T** (Ctrl+Alt+T) cherche sur le Web, comme la recherche rapide
  d'un navigateur : une adresse propose « Visit <site> » (et l'app Web du
  site si elle est installée), le reste se cherche avec le moteur de
  Settings › Interface (DuckDuckGo par défaut ; Google, Bing, Brave Search,
  Ecosia), la page des résultats s'ouvrant en visite. C'est l'utilisateur
  qui lance la recherche : même règle qu'un lien qu'il ouvre (boîte
  jetable, sans approbation). Tab pose la question à Hubio.
- **Demandé à Hubio** (« open google ») : il répond par un lien vers la
  page, et c'est le clic de l'utilisateur qui l'ouvre en visite. Hubio
  n'ouvre jamais une page lui-même (voir plus bas), et il sait qu'il n'y a
  pas de navigateur à chercher (`components/org.hubio.assistant/AGENTS.md`).
- Un lien d'une **app Web** vers un autre site que le sien, **cliqué par
  l'utilisateur**, s'ouvre aussi en visite (avant : il ne faisait rien).
  L'app reste sur sa page. Il faut un clic récent dans cette app, qu'elle
  soit devant et qu'aucune visite ne soit ouverte : un script, une
  redirection ou une app cachée n'ouvrent rien, et une page ne remplace pas
  la visite qu'on lit.
- **Une question sur la page.** Depuis la recherche (Super+K), la page en
  visite est jointe à la demande, et une pastille la nomme. L'accueil dépose
  son texte dans le cœur sous l'identifiant `page:visit`
  (`web_page_text_set`) ; Hubio le lit par `os_open`, et sa demande est
  marquée comme ayant lu du contenu non fiable. Une seule page à la fois, en
  mémoire : la question suivante la remplace.
- Il n'y a pas de barre d'adresse. Le **bandeau** de la feuille porte :
  retour, suivant, recharger ; la **pastille du site** (cadenas, nom de
  domaine, le domaine enregistrable en gras) ; le titre de la page ;
  « Visiting · nothing is kept » ; la croix. Le bandeau est dessiné par
  l'accueil, jamais par la page : une page ne peut pas imiter la pastille.
  La pastille ne nomme un site qu'une fois sa page **affichée** (adresse
  dite par le moteur) ; avant, « Opening … » sans cadenas, et une demande
  qui n'aboutit pas laisse le nom de la page qu'on voit. Le domaine
  enregistrable n'est jamais tronqué (ce sont les sous-domaines qui cèdent
  la place). Le titre, qui vient de la page, est écrit en discret, sans
  caractères de contrôle ni de sens d'écriture, borné à 120 caractères.
- Un clic sur la pastille déplie la **fiche du site** : connexion vérifiée,
  visite jetable, « Cannot see Hubio », adresse complète.
- Une seule visite à la fois : un autre lien remplace la page de la visite.
- Le modal Super+K cache la visite et la ramène à sa fermeture.
- Tant qu'une visite est ouverte, Super+Q (Ctrl+Alt+W) la ferme, et
  Alt+Tab ou Super+P ne touchent pas à ce qu'il y a dessous.

## La boîte jetable (ce que « nothing is kept » veut dire)

Un lien que l'utilisateur ouvre lui-même se charge **sans approbation**
(validé par Maxence le 12 décembre 2026). C'est la seule règle de sécurité
assouplie ; en échange, la visite ne laisse rien :

- la page n'a **aucun accès à `hubio://`** (ni API, ni SDK, ni actions du
  shell ; réponse 403). Ni le SDK ni le pont n'y sont injectés ; seul le
  petit script de compatibilité des apps Web l'est (`document.all`, voir
  [apps-web.md](apps-web.md)) ;
- elle ne charge que du `https://` vers un nom de domaine (pas d'adresse IP
  sous aucune écriture, pas de nom d'une seule étiquette, pas d'identifiants
  dans l'adresse, pas d'hôte à point final) ;
- le shell doc chaque hôte contacté pendant la visite (pages, ressources,
  redirections) et, à la fermeture, **efface** les cookies, le stockage
  local et le stockage de session de leurs sites, puis vide le cache HTTP.
  Il efface sous les noms que le moteur donne lui-même aux sites (il lui
  demande la liste), pour qu'aucun n'échappe (`user.github.io` est un site
  à lui seul). Il efface une seconde fois un instant plus tard : une page
  qui s'éteint peut encore écrire un cookie ;
- les sites gardés comme apps Web approuvées (`web:<domaine>:browse`) ne
  sont pas effacés : on ne déconnecte pas YouTube parce qu'une visite l'a
  croisé. Sur un tel site le bandeau dit « Visiting · a site you keep ».
  L'unité est le site du moteur : un droit sur `accounts.exemple.com` garde
  tout `exemple.com` ;
- rien n'est écrit dans le cœur : ni historique, ni « récents ».

## Quand la page plante

Chaque page a son processus de contenu : s'il meurt (pile débordée dans le
moteur, mémoire), le shell et les autres pages continuent. Servo ne
prévient pas l'embarqueur ; le shell surveille donc ses processus fils
(`live_children`, toutes les deux secondes) et, dès qu'il en manque un,
demande à chaque page de répondre (`ProbeViews`) ; celles qui se taisent
cinq secondes sont fermées (`ReapViews`). Pour une visite, la feuille reste
et dit « This page stopped working », avec Reload (une nouvelle WebView à la
même adresse) ; une app est fermée, comme pour un plantage que Servo signale.

La pile des threads de style de Servo (Stylo) est portée de 512 Ko à 8 Mo à
la compilation (`SERVO_STYLE_THREAD_STACK_SIZE_KB`, dans
`.cargo/config.toml`) : de grandes pages la débordaient (« thread
'StyleThread' has overflowed its stack »). Changer cette valeur recompile
Stylo et ce qui en dépend.

## Qui peut ouvrir une visite

- l'accueil (`hubio://shell/visit?url=`, réservé à l'accueil comme toutes les
  actions du shell) ;
- une app Web, par un lien du cadre principal vers un autre site.

Une app Hubio ordinaire **ne peut pas** : elle n'a pas de réseau, et ouvrir
une adresse de son choix serait un canal pour faire sortir des données. Un
agent ne peut pas non plus ouvrir une visite (son accord, sur place, est le
lot 5). Mais un agent **écrit des liens** dans ses réponses : un lien
`https://site/?q=<données>` cliqué par l'utilisateur part sans approbation.
Risque connu, le même que pour tout lien d'un texte qu'on n'a pas écrit ;
montrer la destination avant d'ouvrir est à faire avec le lot 5.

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
- IndexedDB n'est pas effacé (Servo ne l'expose pas dans `clear_site_data`)
  alors qu'il est activé (YouTube en a besoin) : une page peut y laisser
  une trace jusqu'à l'arrêt du shell. Rien n'est écrit sur le disque.
- Une visite qui croise un site dont une app Web se sert sans en avoir le
  droit (connexion par un tiers, ressources) efface ses cookies : l'app
  peut devoir se reconnecter.
- Échap n'arrive jamais à la page (il ferme la visite) ; un formulaire
  d'une app Web envoyé vers un autre site y repart en simple lecture.
- Un lien qui demande une nouvelle fenêtre s'ouvre dans la même visite.
- Un certificat qui ne prouve rien (expiré, auto-signé, mauvais nom) donne une
  page qui le dit. « Continue anyway » l'accepte pour ce site et ce certificat,
  jusqu'à l'arrêt de Hubio ; la pastille dit alors « Not secure », en ambre,
  jamais un cadenas (`third_party/servo-net/proofs.rs`).
- Pas de vidéo ni de musique (voir [apps-web.md](apps-web.md)). Listes,
  messages, téléchargements, recherche : voir [web.md](web.md).
- Le bandeau a aussi la lecture (F9), « Open as a tab » et le panneau, qui
  garde la page à droite ([cote-a-cote.md](cote-a-cote.md)). « Make it an app »
  n'y est pas encore.
