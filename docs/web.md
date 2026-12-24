# L'onglet Web d'un hub (lots W1 à W6)

Le Web vit dans les hubs, façon Dia (décision 59, conception validée par
Maxence le 16 décembre 2026, voir `docs/barre.md` et la décision 58).
Chaque hub a un onglet **Web** (dans le menu du fil d'Ariane, Ctrl 2) :

- à gauche, une barre latérale de 232 px : reculer, avancer, recharger,
  **New tab** (une adresse, ou une recherche avec le moteur choisi dans
  Settings), puis les pages du hub ;
- à droite, la page, dessinée par le shell dans la zone que l'onglet déclare ;
- le site s'affiche dans **Pulse** au repos : l'initiale, le domaine (calculé
  par le shell d'après l'adresse, jamais d'après la page), un cadenas, le
  titre. Un clic sur le site ouvre sa **fiche** (voir plus bas).

## Une page est une vue du shell

Une page est une vue comme une app (`AppView`), d'identifiant d'app
`org.hubio.web` (`WEB_PAGE_APP`), rangée dans son hub (`hub`). Elle a le pont
d'une visite (`Role::Visit`) : rien de Hubio, seulement le Web en `https://`,
sans approbation puisque c'est l'utilisateur qui l'ouvre. Le shell suit son
adresse, son titre, son historique et son chargement (`WebPage`, champ `web`
de `hubio://shell/windows`).

Actions du pont de l'accueil : `page_open?url=&hub=`, `page_load?id=&url=`,
`page_nav?id=&do=back|forward|reload`, `close?id=` (Ctrl+W aussi).

## Pages gardées, ouvertes, fermées (lot W2)

Le cœur garde la liste des pages de chaque hub (`<state>/web_pages.json`,
`crates/hubio-core/src/web_pages.rs`) ; le shell ne fait que dessiner celles
qui sont à l'écran. Une page a un identifiant (`p12`) que sa vue porte
(`page_open?…&page=`, champ `web.page` de `hubio://shell/windows`).

- **Gardée** (l'épingle en haut de la barre latérale) : elle reste dans le
  hub, en tête de liste, jusqu'à ce qu'on la ferme, et ses sites gardent
  leurs cookies (la connexion reste).
- **Ouverte** (sa tuile est en pointillé) : elle passe dans **Closed pages**
  après un délai sans usage, réglable dans Settings › Web pages (1 h, 12 h
  par défaut, un jour, une semaine, jamais). Elle reste connectée jusque-là
  si « Stay signed in until a page is archived » est coché (par défaut).
- **Fermée** (×, Ctrl+W, `window.close()` de la page, ou archivée) : dans
  Closed pages (50 par hub), d'où un clic la rouvre. « Clear » les oublie.
  C'est le shell qui la ferme dans la liste du cœur quand il ferme sa vue
  (`web_page_close`, qui répond pareil pour une page déjà fermée) ; une
  page dont le processus meurt reste dans la liste, endormie.

Après un redémarrage, les pages reviennent endormies (sans vue) : un clic
les réveille, et la dernière utilisée se réveille seule à l'arrivée dans
l'onglet. La page à l'écran compte comme utilisée toutes les 5 minutes, et
chaque navigation met à jour son adresse et son titre dans le cœur.

Méthodes du cœur (utilisateur seulement, un agent ne voit pas ce qu'on
lit) : `web_pages {hub}`, `web_page_save {id?, hub?, url, title?, kept?}`,
`web_page_close`, `web_page_reopen`, `web_pages_clear_closed`,
`set_web_page_settings`, `web_kept_sites`. Seules les pages en `https://`
sur un nom de domaine sont gardées. Un hub supprimé emporte ses pages.

### Les connexions

Avec `--web-data <dossier>` (la démo passe `$demo/web`), Servo garde
cookies et stockage des sites entre deux démarrages (écrits à l'arrêt
propre du shell). Ce qu'on garde : les domaines des apps Web, les sites
(domaines enregistrables) affichés par une page gardée, et par une page
ouverte si « Stay signed in » est coché. Le reste est oublié quand une page
ou une visite se ferme (les sites qu'elle a contactés et ceux que la page
gardait), et **au démarrage** ou quand on ferme une page endormie (action
`web_sweep` : tout site que rien ne garde et qu'aucune page ou visite à
l'écran n'a contacté). Si le cœur ne répond pas, rien n'est oublié. Les
sites d'une page sont ceux que son cadre principal a affichés (le shell les
suit, étapes de connexion comprises ; 16 au plus, l'actuel n'est jamais
évincé). Sans `--web-data`, tout
reste en mémoire et disparaît à l'arrêt, comme avant.

## Noms et groupes par Hubio (lot W3)

Quand les pages d'un hub changent (une page ouverte, une navigation, un
nouveau titre), le cœur attend qu'elles se posent (20 s), puis lance un
passage de Hubio (au plus un toutes les 2 minutes par hub) : l'agent
`org.hubio.web-pages` (« Hubio (Web pages) »), réduit à deux outils.

- `web_pages_get` : pour chaque page, un numéro, son titre (160 caractères
  au plus), son adresse **sans la requête ni le fragment** (site et chemin),
  son nom et qui l'a donné, son groupe ; et les groupes, avec qui les a
  faits. Rien d'autre : ni le contenu des pages, ni ce qu'on y a tapé.
- `web_pages_arrange {names, groups}` : des noms courts (48 caractères) et
  TOUS les groupes de Hubio (2 pages au moins, 8 groupes au plus), qui
  remplacent les siens.

Garde-fous du cœur : seul cet agent, sur un passage lancé par le cœur, et
seulement si « Let Hubio name and group my pages » est coché (Settings ›
Web pages, par défaut) ; un nom donné par l'utilisateur, un groupe qu'il a
renommé et une page qu'il a sortie d'un groupe (« Ungroup ») ne sont
jamais touchés ; Pulse le dit (« Hubio grouped 4 pages in Lisbon trip »,
des nombres et le nom du hub, jamais un texte de l'agent), avec **Undo**
(`WebPagesRestore`, refusé si Hubio ou l'utilisateur ont changé les pages
depuis). Le bouton ✦ de la barre latérale lance un passage tout de suite
(`web_pages_tidy`). Les titres viennent des sites : l'agent les traite comme
des données, et il ne peut rien faire d'autre que nommer et grouper.

Retenue (relecture de Fable) : un seul passage à la fois sur tous les hubs,
12 au plus par hub et par jour ; après un Undo, Hubio laisse le hub 12 h
(sauf ✦) ; un `web_pages_arrange` par passage, appliqué d'un bloc (un
numéro faux ne change rien) et sans effet s'il ne change rien (ni Pulse ni
Undo) ; une page partie ailleurs depuis `web_pages_get` garde son nom. Une
page qui change de site ou de chemin perd le nom donné par Hubio (pas celui
de l'utilisateur) ; un nouveau titre ne relance Hubio que si la page n'a
pas de nom. Valider un renommage sans rien changer n'en fait pas un nom de
l'utilisateur. L'adresse montrée à l'agent cache aussi les segments qui
ressemblent à un jeton.

Dans la barre latérale : les pages gardées, puis les groupes (le nom, « by
Hubio », renommer, défaire le groupe), puis les pages ouvertes. Le crayon
d'une page la renomme (vide : son titre revient, et Hubio peut la nommer
de nouveau). Pulse montre le nom de la page, à côté du domaine qui vient
toujours du moteur.

## Hubio voit les pages du hub (lot W4)

Pas de panneau : Hubio reste dans son modal. Ouvert par-dessus une page de
l'onglet Web (Ctrl+J, Ctrl+Space), le modal montre une pastille « nom de la
page · site » ; un clic la retire.

- **Ce que voit le shell** : à l'ouverture, l'accueil demande au shell de
  lire la page (`page_read?id=`, puis `page_text?id=` jusqu'à la réponse) ;
  le moteur exécute un script dans la page (`READ_PAGE_SCRIPT` : sélection
  et `innerText`, 8 000 et 20 000 caractères au plus, plus `location.href`
  ; chaque lecture a son numéro, une réponse en retard est jetée). Le texte
  ne quitte l'accueil que si l'utilisateur **envoie** sa demande avec la
  pastille : il le confie alors au cœur (`web_page_text_set`), qui le garde
  **en mémoire seulement**, 30 minutes, tant que la page reste à la même
  adresse ; fermer la page l'efface.
- **Ce que reçoit Hubio** : la demande ne porte qu'une référence,
  `<Viewing app="Web" page="page:p3" site="lisboacard.org"></Viewing>`,
  jamais le texte ni le titre du site. Hubio appelle `os_open` sur la page :
  son nom, son titre, son adresse sans requête, son groupe, et ce qu'elle
  montrait (`shown`, `selection`). Une page sur laquelle on ne l'a pas
  ouvert n'a pas de texte : `web_read` lit la page publique.
- **Les autres pages** : chaque page ouverte est une chose du catalogue
  (`page:<id>`, genre `page`, lien `has_page` depuis son hub) :
  `os_open` sur le hub en liste 12 à part (`web_pages`), `os_search` ne les
  rend à un agent que s'il demande le genre `page` (comme `item`). Elles sont **non
  fiables** (titres des sites, noms tirés de ces titres) : un agent n'en voit
  que l'identifiant, et les ouvrir donne l'étiquette « non fiable » à la
  tâche, avec ce que Settings › Safety en dit (`untrusted.hubio_read` : en
  Strict, Hubio dit qu'il ne peut pas lire la page). Hubio n'ouvre la page
  que si la demande la concerne, et délègue d'abord s'il faut un thread.
- **Citer une page** : `<Item id="…"/>` devient une pastille (globe + nom) qui
  ouvre la page dans l'onglet Web de son hub (`#/hub?id=…&tab=web&page=p3`)
  et ferme le modal.

## Du coup d'œil à l'onglet (lot W5)

La visite (une page ouverte par-dessus, rien n'est gardé, `docs/visite.md`)
a un bouton **Open as a tab** dans son bandeau. Dans un hub, la page devient
un onglet de l'onglet Web de ce hub ; ailleurs, le bandeau s'agrandit (comme
la fiche du site) et propose les hubs, les plus récents d'abord.

Ordre des choses, pour garder la connexion faite pendant la visite : le cœur
enregistre d'abord la page (`web_page_save` avec le site de la visite), puis
la visite se ferme (le shell n'oublie pas un site qu'une page ouverte
garde, si « Stay signed in » est coché dans Settings › Web pages, le
défaut), puis l'accueil va à `#/hub?id=…&tab=web&page=pN`, qui rouvre la
page dans une vue de page. La page se recharge (un formulaire en cours est
perdu). Les sauts de connexion vers d'autres sites (SSO) faits pendant la
visite ne sont pas gardés : seul le site de la page l'est. Une page déjà
ouverte à la même adresse dans ce hub est reprise, pas doublée.

## Les pages sans hub (lot W6)

Une page qui n'appartient à aucun hub (`hub` vide dans `web_pages.json`)
vit dans l'onglet **Web de Home** : route `#/web`, fil d'Ariane
`Home › Web` (Home a maintenant deux onglets, `Today` et `Web`, que le
segment et la molette parcourent comme ceux d'un hub). C'est le
même composant que l'onglet Web d'un hub (`HubWeb.svelte`, `hubId` vide) ;
il ne compte pas d'usage récent.

- La visite propose en premier « Home · no hub » dans son choix de hubs :
  la page part dans l'onglet Web de Home.
- Hubio range aussi ces pages en groupes (W3, même agent, hub vide).
- **Make it a hub** sous un groupe : le cœur crée un hub du nom du groupe
  (`web_group_make_hub`), y déplace les pages ouvertes du groupe, retire le
  groupe ; l'accueil va à l'onglet Web du nouveau hub.
- **Move to** (flèche sur une ligne, dans Home comme dans un hub) : la
  liste des autres hubs, et « Home · no hub » depuis un hub ; le cœur change
  le hub de la page (`web_page_move`, la page quitte son groupe, les deux
  hubs sont marqués modifiés pour que Hubio les range de nouveau) et le
  shell déplace la vue (`page_hub`), sans recharger la page.

## La fiche du site

Un clic sur le site dans Pulse déplie sa fiche depuis Pulse, comme la vue
« Live now » (même panneau, mêmes règles : la page est cachée le temps de
la fiche, Échap ou un clic à côté la referme et la page revient). Elle dit :

- d'où vient la page : le domaine (du shell) et la connexion https ;
- ce que devient sa connexion : gardée tant que la page est gardée, gardée
  jusqu'à sa fermeture ou son archivage pour une page ouverte (avec le délai
  de Settings › Web pages), ou oubliée à la fermeture et au redémarrage si
  « Stay signed in » est décoché ; rien n'est dit tant que le cœur n'a pas
  répondu ;
- ce qu'elle ne voit pas : ni fichiers, ni docs, ni apps ; Hubio ne lit ce
  qu'elle montre que si on lui demande (son titre et son adresse servent à
  nommer et grouper les pages, W3) ;
- l'adresse entière.

Deux boutons : **Edit address** (referme la fiche et ouvre le champ
d'adresse, l'ancien effet du clic ; la page reste cachée tant que le champ
a le clavier, Entrée ou Échap la ramènent) et **Keep this page** / **Stop keeping**,
qui change sur place sans refermer la fiche. C'est `pulse.site.card`,
rempli par l'onglet Web (`HubWeb.svelte`) ; la vue est `{ view: "site" }`
dans `pulse.svelte.ts`.

## Remplir un formulaire avec le profil

Demande de Maxence (24 décembre 2026), décision 80. Quand on clique dans un
champ que le [profil](profil.md) sait remplir (ou qu'on y arrive avec Tab), une
popup s'ouvre dessous, comme celle d'un gestionnaire de mots de passe :

- « Fill 9 fields » remplit tout le formulaire, avec l'aperçu des valeurs ;
- la valeur de ce champ seul ;
- « More… » : chaque champ avec sa case, et le choix pour ce site ;
- « Never on … ».

Les flèches et Entrée choisissent, Échap, une frappe, un défilement ou un clic
ailleurs la ferment. Après le remplissage, « Undo » y reste six secondes, puis
revient quand on clique dans un champ rempli. On envoie toujours soi-même.

La liste complète s'ouvre aussi, quel que soit le réglage :

- **en visite** : bouton « Fill the form » dans le bandeau, dès qu'un champ
  est reconnu ;
- **dans la fiche du site** (Pulse) : « Fill the form » ;
- **par Hubio** : « fill this form », demandé par-dessus la page. L'outil
  `web_form_offer` montre la liste sous sa réponse. Hubio ne voit pas les
  valeurs, ne remplit rien et n'envoie rien.

### La popup n'est pas dans la page

Le site lirait ce qu'elle montre, et pourrait cliquer dedans. C'est l'accueil
qui la dessine (`FieldPopup.svelte`), et le shell qui recopie ce morceau de
l'accueil par-dessus la page (`field-popup` du pont, peint comme une app qui flotte :
coins arrondis et ombre). La page garde le clavier, sauf les touches de la
popup. Un site peut essayer de la faire paraître où il veut, ou sous un clic
déjà parti. D'où ces règles :

- elle ne s'ouvre que sur un clic ou Tab, que le shell signale à l'accueil ;
  après un clic, seulement sous le champ **cliqué**, même si la page donne le
  clavier à un autre ;
- si le champ bouge ou perd le clavier, elle se ferme, sans suivre ;
- elle reste dans le cadre de la page (la position vient d'elle) ;
- un clic ou Entrée ne compte pas dans les 350 millisecondes après sa
  parution ;
- Entrée ne va à la popup qu'après une flèche, jamais parce que le pointeur
  passe dessus ;
- un menu ou un autre onglet passe devant la page : elle se ferme.

### Le chemin

1. Le shell exécute un script dans la page (`form.rs`) et liste les champs
   **visibles** : libellé, titre du groupe, nom, type, `autocomplete`. Ce qui
   est transparent, hors de la page ou coupé par un bloc replié n'en fait pas
   partie (un champ recouvert par autre chose, si).
2. Le cœur (`web_form_match`) dit quel champ du profil va où, d'après les
   réglages et l'adresse. La reconnaissance est faite de règles en français
   et en anglais (`hubio-tools/src/form.rs`), sans modèle : rien ne part
   ailleurs. Il convertit aussi : date dans l'ordre que la page demande,
   téléphone national ou international. L'interface ajoute le nom du pays
   dans la langue de la page, en anglais et en français.
3. L'accueil montre la popup. Au clic, le cœur vérifie de nouveau les
   réglages et note dans l'audit le site et les champs qu'on va écrire,
   **jamais les valeurs** (`web_form_fill`) : avant l'écriture, que la page
   les prenne ou non.
4. Le shell écrit, seulement si la page est encore à la même origine, puis
   envoie les événements qu'une frappe enverrait.

Laissés de côté : mot de passe, carte, code reçu, identifiant, et les champs
qui parlent de quelqu'un d'autre (contact d'urgence, destinataire, deuxième
passager). Hors du mot de passe, reconnu à son type, cela tient aux mots de la
page. Jamais par-dessus ce qui est déjà écrit. Seul le formulaire le mieux reconnu de la
page est rempli (sous un champ : le sien). « Fill by itself » attend au moins
deux champs reconnus : une case « Email » de newsletter n'est pas remplie toute
seule.

### Les réglages (Settings › Profile › Web forms)

| Choix | Ce qui se passe |
|---|---|
| **Offer to fill** (défaut) | Une popup sous le champ où l'on clique |
| **Fill by itself** | Rempli dès que le formulaire paraît, chaque champ une fois par chargement (au plus 5 fois par minute et par page) ; Pulse le dit, avec Undo |
| **Only when I ask** | Depuis la fiche du site ou Hubio |
| **Never** | Hubio ne regarde pas les formulaires |

Un site peut avoir son propre choix (aussi depuis la popup), et chaque champ
du profil peut être écarté des formulaires.

### Limites

- Un site lit ce qui est écrit dans sa page, même sans envoi : c'est pour
  cela que « Fill by itself » n'est pas le défaut.
- Les champs dans un cadre intégré (`iframe`) ou un *shadow DOM* ne sont pas
  vus.
- Une page peut mentir sur ses libellés. La liste montre ce qui part, pas ce
  que le site en fera.
- Les formulaires dans une autre langue que le français ou l'anglais ne sont
  reconnus que par leurs attributs (`autocomplete`, `type`, `name`).

## Le mode focus

Ctrl+S (Settings › Shortcuts, action `web_sidebar`) cache la barre latérale :
la page prend toute la largeur. Le shell ne prend Ctrl+S que si une page Web
est devant ; dans une app, la touche reste à l'app.

Le pointeur posé 150 ms sur le bord gauche ramène la barre latérale
**par-dessus** la page, sans la redimensionner : l'accueil déclare au shell
une zone `overlay` (6 px au bord, puis la barre entière), que le shell
redessine depuis l'accueil après la page (`KeptRegion` : la zone est gardée
avant que la page la couvre, puis remise) ; les clics y vont à l'accueil.
Elle se replie 250 ms après que le pointeur l'a quittée (le shell prévient
l'accueil par `__hubioPointerLeft`, Servo ne donnant pas de `mouseleave`).

## Ce qu'une page demande, ce qu'on lui demande

Servo laisse à son embarqueur tout ce qui n'est pas la page elle-même.
Hubio le dessine dans l'accueil, jamais dans la page, et dit qui demande.

- **Listes, menus, messages, fichiers, couleurs, mots de passe**
  (`engine/asks.rs`, `components/asks/PageAsks.svelte`). L'accueil déclare au
  shell un rectangle (`popup`) : le shell le redessine par-dessus tout et lui
  donne chaque clic et chaque touche jusqu'à sa fermeture. Le choix d'un
  fichier montre les dossiers de l'utilisateur ; la page n'en reçoit qu'une
  copie, le moteur ne lit jamais ces dossiers. Une page qui répète ses
  messages peut être fait taire.
- **Nouvelle page** : `target=_blank`, `window.open`, le clic du milieu et
  Ctrl+clic ouvrent une page du même onglet Web, seulement après un geste.
- **Téléchargements** (`third_party/servo-net/HUBIO.md`,
  `crates/hubio-shell/src/downloads.rs`, `file_manager/received.rs`) : ce que
  Servo afficherait en charabia arrive dans `~/Downloads`, étiqueté comme tout
  fichier venu de dehors. La barre montre l'avancement, Pulse le dit, un PDF
  suivi par un lien s'ouvre pour être lu. Une page que personne n'a touchée
  ne donne pas de fichier.
- **Lire** (F9 ou Ctrl+Alt+R, `engine/reader.js`, `ReaderButton.svelte`) : le
  shell trouve l'article (le bloc dont les paragraphes en disent le plus) et
  le réécrit avec des éléments neufs : aucun style, classe ni script de la
  page. La page est seulement cachée, ses feuilles de style coupées ; elle
  revient telle quelle, au même endroit. Rien n'est téléchargé. Le site peut
  toujours agir sur sa page : c'est du confort, pas une protection.
- **Chercher** (Ctrl+F, `engine/find.js`, `FindBar.svelte`) : le shell cherche
  dans la page et pose les marques dans un arbre d'ombre fermé. Servo donne la
  boîte d'un texte entier pour un bout de ce texte : les mots sont mesurés en
  les isolant un instant, puis la page est remise comme elle était. Les cadres
  (`iframe`) et les arbres d'ombre de la page ne sont pas fouillés.
- **Taille** (Ctrl + et -, Ctrl+0, Ctrl+molette) : par site, gardée dans le
  dossier des données du Web (`zoom.json`) ; celle choisie pendant une visite
  est oubliée avec elle.
- **Icônes** : celle du site, gardée avec ses données et oubliée avec elles
  (`crates/hubio-shell/src/sites.rs`) ; une initiale teintée d'ici là.
- **Onglets** : fermer une page montre sa voisine, Ctrl+Shift+T la ramène, le
  clic du milieu sur sa ligne la ferme.

Toutes ces touches se changent dans Settings › Shortcuts ; elles ne valent que
devant une page du Web, une app garde les siennes.

## Ce que Hubio ajoute à Servo

Servo 0.9 dessine déjà la plupart des sites, mais de petits manques en abîment
beaucoup. Hubio porte donc deux de ses morceaux, `third_party/servo-layout` et
`third_party/servo-net` ; leur `HUBIO.md` dit chaque changement et ce qu'il ne
fait pas :

- une ligne trop longue finit par « … » (`text-overflow`) ;
- les icônes SVG prennent la couleur du texte ou celle que disent les feuilles
  de style, et celles rangées dans un autre fichier (`<use>`) sont dessinées ;
- masques (`mask-image`) et titres en dégradé (`background-clip: text`) ;
- listes numérotées et compteurs ;
- `:has()`, avec ce qui change dans la page ;
- boutons et champs sans style ont l'allure d'aujourd'hui, claire ou sombre ;
- les feuilles d'un site qui exige un `nonce` (CSP) sont acceptées.

Essayé sur YouTube, Twitch, GitLab, Node.js, PyPI, crates.io, RubyGems,
Packagist, pub.dev, hex.pm et Hackage. Manquent encore : `@container` (un site
retombe sur sa mise en page de base) et `line-clamp`.

## Limites

- Ctrl 1–9 ne change d'onglet que si l'accueil a le clavier (comme pour les
  apps) ; dans la page, ces touches vont à la page.
- Une page ouverte par une autre ne garde pas de lien avec elle
  (`window.opener`) : une connexion en fenêtre surgissante peut échouer.
- Un téléchargement coupé reprend de zéro.
- Une page archivée pendant que son hub n'est pas ouvert garde sa vue
  jusqu'à ce qu'on revienne dans l'onglet Web du hub.
- Les cookies ne sont écrits qu'à l'arrêt propre du shell : après un
  plantage, les connexions de la session sont perdues.

## Suite

Hubio qui propose de ranger une page de Home dans le hub qui lui ressemble ;
la fiche d'un site gardé comme app Web.
