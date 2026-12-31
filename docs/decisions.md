# Décisions de départ

Validées par Maxence le 8 décembre 2026 (la licence le 7). Le détail et les
alternatives écartées sont dans le document « Hubio : décisions à trancher
avant le prototype ».

1. **Base système** : Fedora en mode image (bootc), épinglée sur Fedora 45.
   Repli : Debian + mkosi si bootc bloque plus de deux jours.
2. **Moteur Web** : Servo, pour l'interface écrite par Hubio seulement, derrière
   une interface (`UiEngine`). Repli : WPE WebKit. L'interface parle au cœur par
   des requêtes `hubio://`. On commence par un essai Servo d'une à deux semaines.
3. **Périmètre du prototype** : tranche verticale dans QEMU (démarrage, shell,
   une app, un agent qui range des fichiers avec approbation et audit). Hors
   périmètre : WASM, MCP, multi-agents, matériel réel, Web tiers (Smithay en
   faisait partie, il y est entré : voir 10).
4. **Manifeste** : `hubio.toml` à sept champs (`id`, `name`, `version`, `kind`,
   `entry`, `capabilities`, `provides`). Capability = `type:portée:action`.
   Un orchestrateur est un agent qui détient `task:*:delegate`.
   Amendée le 8 décembre 2026 : un agent déclaratif ajoute une table
   `[agent]` et peut avoir un `.md` comme `entry` (voir
   `docs/architecture-harness.md`).
5. **Autonomie** : réponse par capability (autorisé, demander, refusé), défauts
   par classe d'action, tâche toujours créée par l'utilisateur, budget d'actions
   par tâche, arrêt possible à tout moment.
6. **Interface** : WIT comme spec (`wit/hubio.wit`), JSON sur socket Unix comme
   transport dans le prototype.
7. **Licence** : Apache-2.0 seule.
8. **Dépôt** : monorepo, workspace Cargo. Seul `hubio-shell` dépend de Servo,
   seul `os/` connaît Fedora.

9. **Framework de l'interface** : SvelteKit est le framework officiel de l'UI
   Hubio (décidé par Maxence le 8 décembre 2026). L'interface est compilée en
   fichiers statiques (`adapter-static`, mode application monopage) et servie
   par le shell sous `hubio://ui/` : Node ne sert qu'au build, rien ne tourne
   côté serveur. Elle ne parle au cœur que par `hubio://core/…` (client typé
   dans `ui/src/lib/core.ts`).

10. **Compositeur** : Smithay entre dans le prototype (décidé par Maxence le
    8 décembre 2026), au lieu de Cage puis Smithay plus tard. Le crate
    `hubio-compositor` affiche le shell en plein écran sans bureau, et les
    autres apps en plein écran par-dessus. Deux modes : dans une fenêtre
    (winit, pour WSLg) et sur l'écran (DRM/KMS, pour QEMU). Voir
    [compositeur.md](compositeur.md).

11. **Agents et modèles IA** (validé par Maxence le 8 décembre 2026, détail
    dans les documents « Hubio : état de l'art Rust pour la gateway agents » et
    « Hubio : boucle agentique, modèle local et harnesses tiers ») :
    - La gouvernance (identité, politique, approbations, budgets, audit, garde
      des clés) est faite maison dans `hubio-core`, qui reste synchrone.
    - L'identité des composants (SO_PEERCRED, une unité systemd par agent)
      passe avant toute clé API.
    - Un service séparé `hubio-modeld` (async) est le seul à détenir les clés
      et l'accès réseau vers les modèles. Fournisseur compatible OpenAI
      d'abord ; `genai` au premier besoin d'une API native.
    - Moteur local par défaut : llama.cpp (`llama-server`) en unité isolée,
      distribué en image OCI. Ollama est un fournisseur optionnel. Le petit
      modèle par défaut sera choisi sur un banc d'essai de tâches Hubio.
      Provisoire (2026-12-09) : Gemma 4 E2B en Q4_K_M, le plus léger qui
      réussit le rangement sur processeur (docs/banc.md).
    - Boucle agentique maison : crate `hubio-agent` (machine d'états sans I/O,
      état journalisé par le cœur), un processus par agent
      (`hubio-agent@<id>.service`).
    - Harnesses tiers (goose en premier) branchés via ACP, en classe « invité »
      confinée : réseau privé, modèles uniquement par `hubio-modeld`.
    - Ordre : `hubio-modeld` + moteur local, puis boucle + exécuteur, puis un
      premier harness tiers.

12. **Fil des tâches dans l'interface** (décidé par Maxence le 9 décembre
    2026) : AG-UI n'est pas utilisé comme transport, car l'interface ne parle
    qu'au cœur, jamais à un agent. Hubio a son propre protocole d'événements des agents,
    inspiré du vocabulaire d'AG-UI, dans une crate dédiée (`hubio-agent-events`) :
    le cœur traduit le journal d'une tâche en fil d'événements typés
    (méthode `task_stream`), l'interface le replie (`ui/src/lib/agent-events.ts`).
    Voir [evenements-agents.md](evenements-agents.md).

13. **Composants WASM** (positionnement validé par Maxence le 9 décembre
    2026) : les composants WASM sont les citoyens de Hubio. Un composant
    (`kind = "service"`, `entry = "….wasm"`) exporte en WIT
    (`wit/component.wit`) des outils annoncés dans `provides` (`tool:<nom>`),
    que le cœur présente aux agents, toujours gouvernés par les capabilities.
    Wasmtime 36 LTS, sans WASI, une instance neuve par appel, dans `hubiod`.
    Les services de confiance restent natifs ; les apps Linux classiques
    seront des invitées en conteneur. Voir [composants-wasm.md](composants-wasm.md).

14. **L'agent natif et les threads** (demandé par Maxence le 10 décembre
    2026) : l'accueil est centré sur un agent natif, « Hubio »
    (`org.hubio.assistant`), à qui l'on parle. C'est un orchestrateur : il
    détient `task:*:delegate` et n'a aucun accès aux fichiers. Il lance des
    **threads**, des tâches filles (`parent`) confiées à d'autres agents, par
    l'outil `task_delegate` (et `agents_list` pour savoir à qui). Ces deux
    outils sont calculés par le cœur. Déléguer est autorisé par défaut :
    l'agent qui reçoit le thread agit avec ses propres droits et les
    approbations de l'utilisateur ; une tâche non fiable ne délègue jamais ;
    pas de délégation en chaîne (un orchestrateur ne confie rien à un autre
    orchestrateur). Budget d'un thread : 20 actions par défaut, 50 au plus,
    compté à part de celui de l'orchestrateur. Voir [accueil.md](accueil.md).

15. **Les apps et leurs outils** (demandé par Maxence le 10 décembre 2026,
    avec une vraie app d'exemple) : une fenêtre d'app appelle le cœur par
    une seule porte, `hubio://api/<outil>` (méthode `app_tool`). Le pont
    fixe l'identité de l'app ; le cœur n'exécute que les outils de fichiers
    (`Registry::for_apps`) dont chaque capability exigée est déclarée dans
    le `hubio.toml` de l'app. Ce que l'app déclare, l'utilisateur l'a
    accordé en l'installant : pas de demande d'accord ni de budget, car
    c'est lui qui agit dans l'app. Les écritures sont auditées au nom de
    l'app. Un seul outil propre aux apps, `fs_save`, remplace un fichier (la
    version précédente reste dans `~/.hubio/versions`) ; les agents ne l'ont
    jamais et n'écrasent toujours rien. App de référence : Notes
    (`org.hubio.docs`). Limite connue : les fenêtres d'app tournent sous le
    compte du shell, l'isolement repose donc sur le pont, jusqu'à ce que
    chaque app ait son unité. Voir [ecrire-une-app.md](ecrire-une-app.md).

16. **Des apps générées à la demande** (demandé par Maxence le 10 décembre
    2026) : Hubio confie « fais-moi une app qui… » au créateur d'apps
    (`org.hubio.app-builder`, qui détient `app:*:create`). Il écrit du vrai
    code (HTML, CSS, JavaScript) avec un SDK servi par le shell
    (`hubio://sdk/hubio.js` : stores `clock`, `battery`, `network`,
    `threads`, `tool(...)`, composants sans style ; `hubio://sdk/hubio.css`
    : le thème). Le cœur écrit l'app dans un dossier à part
    (`--user-apps`) ; elle s'ouvre comme les autres (`hubio-shell --app`),
    isolée, et ne parle au cœur que par son pont. Une app générée n'a
    **aucun droit tant que l'utilisateur ne les a pas approuvés** depuis
    l'accueil (gardés par le cœur dans `.grants.json`) ; une réécriture qui
    demande plus redevient « à approuver ». Ce qu'elle peut demander est
    borné : lister, lire, écrire, déplacer et mettre à la corbeille dans des
    dossiers précis, appeler l'outil d'un composant WASM, l'état de la
    machine, les threads (l'écriture est ouverte le même jour, à la demande
    de Maxence : « comment ça une app ne peut que lire ? »). Les règles
    « refuser » de l'utilisateur s'appliquent aux apps et chaque écriture est
    auditée. Ni réseau, ni modèle, ni shell, ni délégation. Le
    shell reste du code de confiance que l'agent ne modifie jamais. Voir
    [apps-generees.md](apps-generees.md).

17. **Un seul moteur Web pour toutes les apps** (demandé par Maxence le
    10 décembre 2026 : « je veux que ça soit sur le même moteur », l'idée de
    départ de Hubio) : les apps ne sont plus un processus `hubio-shell
    --app` et une fenêtre Wayland chacune (choix provisoire de la PR 44),
    mais des WebViews de **la même instance Servo** que l'accueil, dans la
    même fenêtre. Le shell gère lui-même les apps (ouvrir, basculer, fermer,
    Ctrl+Alt+H, Alt+Tab) et affiche celle du premier plan dans la zone que
    l'accueil lui réserve, entre la barre système et le basculeur qui
    restent visibles. Chaque app garde son origine (`hubio://app/<id>/`) et
    **son propre pont**, attaché à sa WebView et non à l'URL demandée : une
    app ne voit que ses fichiers et `hubio://api/`, et c'est ce pont qui
    donne au cœur l'identité de l'app (droits du `hubio.toml` ou approuvés,
    audit au nom de l'app), comme avant. Servo tourne en mode
    multiprocessus : un processus de contenu par WebView, donc le
    JavaScript d'une app ne tourne pas dans le processus du shell et le
    plantage d'une app n'emporte pas les autres (`HUBIO_SERVO_SINGLE_PROCESS=1`
    pour revenir à un seul processus). Mesuré sous Xvfb : l'accueil et trois
    apps prennent 439 Mo (PSS) au lieu de 654 Mo, et chaque app de plus
    2 à 30 Mo au lieu de 100 à 170 Mo (la première environ 110 Mo). Ce qu'on
    accepte : l'isolation entre
    apps repose sur le pont de chaque WebView et sur Servo, plus sur des
    processus séparés par l'OS ; les processus de contenu n'ont pas encore
    de bac à sable (ils héritent de l'environnement du shell), donc ils
    protègent des plantages, pas d'un contenu compromis ; un plantage du processus principal emporte toutes les apps. Les
    fenêtres Wayland et le compositeur restent pour les futures apps Linux
    invitées, qui s'ajoutent au basculeur. `hubio-shell --app <id>` reste
    pour mettre au point une app seule. Voir [accueil.md](accueil.md).

18. **Les hubs au cœur de Hubio** (paradigme « contextes d'abord »,
    choisi par Maxence le 10 décembre 2026 pour sortir du bureau ; étape 1
    sur 5) : le cœur connaît une ressource **hub**, le lieu de travail
    de l'utilisateur (un voyage, un projet). Un hub **possède** son
    contenu, sinon il ne sert à rien (leçon des Activités de KDE) : des
    **membres** (fichiers et notes sous `~`, apps, vues d'apps, agents ; de
    simples liens, rien n'est déplacé), des **tâches et threads** (une tâche
    porte au plus un hub, journalisé ; ses threads en héritent ; la
    déplacer les déplace) et des **accords « dans ce hub »**. Un accord
    vaut pour un agent et une capability dans toutes les tâches du
    hub ; il vient d'une réponse `for_hub` à une demande ou de
    `grant_in_hub`. Comme « pour cette tâche », il ne fait que changer
    « demander » en « autorisé » : jamais un refus du manifeste ou d'une
    règle, et les étiquettes durcissent après. L'utilisateur gère tout par
    des méthodes du cœur (`list_hubs`, `get_hub`, `create_hub`,
    `update_hub`, `delete_hub`, `add_to_hub`,
    `remove_from_hub`, `set_task_hub`, `grant_in_hub`,
    `revoke_in_hub`, ouvertes à l'interface) ; Hubio par les outils
    `hub_*`, gouvernés par
    `hub:<id>:list|read|create|update|attach` : lire est libre, créer
    et ranger demandent l'accord, rattacher une tâche (qui lui donne les
    accords du hub) est redemandé à chaque fois. Un accord du hub
    tombe si l'agent change ou disparaît.
    Supprimer un hub et y donner un accord restent à l'utilisateur
    seul. Les hubs sont gardés par le cœur dans
    `<state>/hubs.json` ; l'identifiant d'un hub supprimé n'est
    jamais réutilisé. Points encore ouverts, réglés provisoirement par des
    choix prudents et faciles à changer : un fichier, une note ou une vue
    dans **un seul** hub, une app ou un agent dans plusieurs
    (`hubs::exclusive`) ; aucun hub « Système » ni hub par
    défaut, les pages Agents, Composants et Réglages ne bougent pas ; le
    lanceur et le basculeur restent tels quels jusqu'à l'étape 2. Le mot
    est **Hub** (« ton hub Lisbonne »), choisi par Maxence le 10 décembre
    2026 ; `hub` dans le code (d'abord livré sous le nom provisoire
    `context`, PR 59). Voir
    [hubs.md](hubs.md).

19. **L'accueil par hubs et la page d'un hub** (étape 2 du paradigme,
    mise en page validée par Maxence le 10 décembre 2026, maquette
    `paradigmes/g2b`). L'accueil garde Hubio, le lanceur et le basculeur, et
    ajoute **Tes hubs**. La page d'un hub : onglets de ressources en haut,
    vue d'ensemble en blocs sur tout l'écran, accords affichés sur la
    ressource qu'ils touchent (pointillés ambre), barre d'intention
    flottante qui déplie la conversation continue du hub ou se garde
    ouverte à droite. Trois couches : le cadre (code de confiance du
    shell), la vue d'ensemble (une donnée du hub, `blocks`, que
    l'utilisateur ou un agent avec `hub:<id>:update` range), les vues
    (apps isolées, ouvertes dans la zone des onglets, dans le même moteur).
    La conversation continue : chaque message reste une tâche de Hubio
    dans le hub, et le cœur (`hub_history`) rend à Hubio les six derniers
    échanges du hub, sans la réponse d'une tâche non fiable, en reportant
    l'étiquette « privé » des réponses rendues sur la tâche. Voir
    [hubs.md](hubs.md#laccueil-par-hubs-et-la-page-dun-hub-étape-2).

20. **L'app reste l'unité ; certaines servent aussi de vue dans un hub**
    (étape 3 du paradigme, modèle proposé par Maxence le 10 décembre 2026).
    Toute app s'ouvre seule, en plein écran, avec sa portée normale. Une
    app qui déclare une table `[hub]` (`opens = ["note"]`) s'ouvre aussi
    comme vue d'un hub : le shell attache le hub au pont de sa vue, et le
    cœur exige qu'une capability soit couverte à la fois par le manifeste
    et par une ressource du hub d'un type que l'app ouvre (seul `fs_write`,
    qui n'écrase jamais, crée hors du hub, et range le fichier dans le hub).
    Deux formats : l'aperçu (facultatif, carte par défaut du cadre) et la
    vue ouverte, responsive. L'accueil reste les hubs et le champ
    d'intention ; la grille d'apps devient une seconde page, **Apps**, une
    galerie façon téléphone. La barre d'intention se centre sur la boîte du
    contenu, que l'app déclare. Voir [hubs.md](hubs.md#les-apps-et-les-hubs-étape-3).

21. **Les apps Web** (demandé par Maxence le 10 décembre 2026 : « ajouter des
    apps existantes pour tester, comme Spotify, YouTube, Twitch »). Une app
    dont l'entrée est un site `https://`, ouverte plein écran dans le moteur
    unique, hors hub. Ses seuls droits : `web:<domaine>:browse`, un par
    domaine (sous-domaines compris). Le shell ne l'ouvre qu'une fois ses
    droits approuvés et lui refuse toute adresse `hubio://`. Ses pages
    restent sur ses domaines ; leurs ressources viennent de toute adresse
    https, comme dans un navigateur (choix de Maxence le 11 décembre 2026,
    la liste stricte de tous les domaines cassait sans arrêt). Installée, elle est de provenance externe. Servo 0.8 n'a ni
    MSE ni EME, et notre build n'a pas GStreamer : on parcourt les sites,
    sans vidéo ni musique. Voir [apps-web.md](apps-web.md).

22. **Le Store et le registre** (conception validée par Maxence le
    11 décembre 2026, document « Store et registry de Hubio », maquettes
    dans `store/` des fichiers du projet). Un seul **Store**, troisième
    onglet à côté de Hubs et Apps, avec trois sources : le **registre
    Hubio** pour ce qui a un `hubio.toml` (archives `.hubio`, métadonnées
    TUF vérifiées par le cœur lui-même, hors ligne, avec des délégations
    par éditeur ; `hubio-stored`, qui a le réseau, ne fait que
    télécharger), **Flathub par Flatpak** pour les apps Linux comme
    Spotify (installation par utilisateur, droits traduits et réduits par
    Hubio, MPRIS dans la barre ; une app Linux n'est pas un composant), et
    **Créer avec Hubio**. Une app peut être livrée **avec ses agents** dans
    un paquet : agents liés à l'app, plafond de droits = le paquet (son
    dossier de données, les outils de ses services, le modèle de
    l'utilisateur), droits hors du paquet optionnels en liste fermée et en
    lecture seule, une approbation à l'installation (les agents arrivent
    activés), une version et une désinstallation communes ; les étiquettes
    ne changent pas. Le registre peut retirer une version : le cœur
    désactive le composant sans rien supprimer. Étape 1, faite : les
    outils des composants se nomment par leur composant
    (`tool:<id>/<outil>:invoke`, le modèle voit toujours le nom court) ;
    `hubio.toml` porte un champ `format` (1 par défaut ; un format plus
    récent est refusé avec une erreur claire) ; une mise à jour d'agent ou
    de service qui demande plus de droits attend l'accord de
    l'utilisateur, l'ancienne version restant en place
    (`resolve_component_update`). Voir [store.md](store.md).

23. **Les jeux : reprendre gamescope et Steam** (demandé par Maxence le
    11 décembre 2026 : « que Hubio soit full compatible pour lancer des
    jeux comme SteamOS »). Hubio ne refait pas le compositeur de jeu : il
    reprend gamescope, Steam et Proton, comme Bazzite sur une Fedora en
    image. Steam est installé dans l'image (RPM Fusion) plutôt qu'en
    Flatpak, dont l'emballage est communautaire et se branche moins bien
    sur gamescope. Étape 1 : Steam est une « app Linux du système » que le
    compositeur lance dans gamescope, ouvert comme une fenêtre ; les apps
    Linux du système sont une liste fermée de fichiers dans
    `/usr/share/hubio/native-apps`, le shell ne donne qu'un identifiant.
    Étape 2 : un mode jeu où gamescope a tout l'écran. Les jeux auront leur
    propre page (Jeux, à côté de Hubs, Apps et Store), pas un hub : un hub
    est lié à un projet et finit par disparaître ; un jeu peut en revanche
    être une vue dans un hub. Voir [jeux.md](jeux.md).
24. **Le mouvement de l'interface : sobre, en CSS** (demandé par Maxence le
    11 décembre 2026 : « un OS smooth et agréable », validé sur une démo
    interactive). L'interface répond tout de suite et le mouvement
    accompagne : surlignage qui glisse d'un élément actif à l'autre, contenu
    qui entre, fond qui se fond au survol. Durées de 200 à 480 ms, une seule
    courbe, fermetures plus courtes et sans élan. Tout est en transitions
    CSS réglées par des jetons du thème : Servo 0.8 n'a pas l'API Web
    Animations, donc pas les transitions de Svelte. Le mouvement réduit est
    un réglage de Hubio gardé par le cœur, car Servo ne connaît pas
    `prefers-reduced-motion`. Voir [mouvement.md](mouvement.md).

25. **La liste de tâches d'un agent** (demandé par Maxence le 11 décembre
    2026 : voir où en est un agent, comme dans les projets de Claude). Un
    agent publie sa liste avec l'outil `todo_write`, offert à tous. La liste
    ne sort pas de la tâche, donc l'outil n'exige aucune capability, ne
    passe pas par la politique et ne coûte pas d'action : c'est le seul
    outil dans ce cas. Le cœur la garde sur la tâche et dans le fil
    (`state_delta`). Voir [evenements-agents.md](evenements-agents.md).

26. **Les questions d'un agent** (demandé par Maxence le 11 décembre 2026 :
    des propositions A, B, C, dont seule la retenue reste visible). Un
    agent pose une question avec l'outil `ask_user`, deux à quatre choix.
    Même régime que `todo_write` : ni capability, ni action au budget. La
    tâche attend la réponse, que seul l'utilisateur peut donner
    (`answer_question`). Une question n'est jamais un accord : une action
    passe toujours par la politique, quelle que soit la réponse.

27. **Hubio réveillé par ses threads** (discuté avec Maxence le 11 décembre
    2026). Le réveil est déterministe et tenu par le cœur : un thread qui
    finit ou qui s'arrête faute de budget fait créer une tâche de réveil
    pour l'orchestrateur ; rien d'autre ne réveille. Le thread ne décide
    de rien, et son résultat arrive comme une information étiquetée, pas
    comme un ordre. L'orchestrateur, lui, décide de parler ou de se taire
    (`reply_skip`). Voir [accueil.md](accueil.md).

28. **Écrire dans un thread, et renvoyer ce qui n'y a pas sa place**
    (demandé par Maxence le 11 décembre 2026, d'après un fil de ce projet
    qui a fait suivre un message hors sujet au bon fil). L'utilisateur écrit
    dans un thread (`write_to_thread`) : le cœur crée une **suite du
    thread**, une tâche du même agent qui `follows` la tâche de départ, avec
    le même parent, le même hub et les étiquettes du thread. Son agent
    relit le thread (`hub_history`), puis le message. S'il vise un autre
    sujet, l'agent ne le traite pas : il appelle `thread_redirect` (outil
    ajouté par le cœur à cette seule tâche) avec une ligne pour
    l'utilisateur. Le cœur réveille Hubio avec le message de l'utilisateur
    mot pour mot et la liste de ses threads, sans rien de ce que l'agent a
    écrit ou lu (pas d'étiquettes). Hubio le confie au thread qui convient
    (`thread_forward`, même droit que `task_delegate` sur son agent, jamais
    au thread d'où il vient) ou en lance un ; le cœur note où il est allé
    (`redirect_routed`). L'utilisateur n'a rien à répéter. Une suite écrite
    par l'utilisateur ne réveille pas Hubio (il lit la réponse dans le
    thread) ; une suite confiée par Hubio, si. Garde-fous : un réveil compte
    sa profondeur aussi depuis la tâche de Hubio qui a écrit la suite (sinon
    Hubio et un thread se relanceraient sans fin) ; le renvoi n'est noté que
    si Hubio a bien été réveillé (sinon l'agent répond sur place) ; Hubio ne
    voit et n'écrit que dans les threads du hub de sa tâche, jamais dans un
    hub archivé, ni dans un thread arrêté ou à bout de budget (seul
    l'utilisateur le relance). Risque accepté : dans un thread non fiable,
    un contenu injecté peut pousser l'agent à renvoyer un message ; seul le
    texte de l'utilisateur passe à Hubio, sans étiquettes, mais il peut
    arriver hors de son contexte. Voir [accueil.md](accueil.md).
29. **L'agent généraliste, agent de base des threads** (demandé par
    Maxence le 12 décembre 2026 : Hubio refusait d'écrire une fiche de
    révision parce qu'aucun agent précis ne le faisait). Hubio confie une
    demande à un agent précis quand il y en a un ; sinon à l'agent
    généraliste `org.hubio.general-agent` (`provides = ["task:general"]` ;
    `agents_list` ne marque `default` que lui, jamais un agent installé ou
    créé qui déclarerait la même chose). Il rédige (fiche, plan, brouillon)
    et écrit ses notes dans `~/Documents/Docs` (politique ordinaire :
    « demander », ou un accord du hub). Trois règles du cœur vont avec :
    - un fichier qu'un agent crée par `fs_write` dans une tâche d'un hub est
      **rangé dans ce hub** (note si Markdown), sauf si un autre hub le
      contient déjà ; le hub devient « écrit par un agent » (ce qu'il
      contient est alors rendu aux agents comme non fiable, définitivement) ;
      annuler la tâche retire le fichier du hub. Le rangement n'est pas
      journalisé : un arrêt entre l'écriture et le rangement laisse le
      fichier hors du hub (risque accepté) ;
    - `task_delegate` accepte `hub` quand la tâche de l'orchestrateur n'est
      dans aucun hub : lancer le thread dans un hub, c'est l'y rattacher, la
      politique voit `hub:<id>:attach` (demandé à chaque fois) ;
    - **une écriture seule n'étiquette pas la tâche** : une capability
      `fs:…:write` (fichier ou dossier neuf, destination d'un déplacement)
      ne propage plus les étiquettes de son chemin. Le contenu va de la
      tâche vers le fichier ; l'outil ne rend que le chemin et la taille, au
      plus « existe déjà » (un bit, risque accepté ; de même `fs_mkdir`
      qui dit si le dossier existait, et `fs_move` qui renomme en « (1) »
      sur un conflit ; chaque sonde demande un accord d'écriture). Le fichier écrit hérite
      toujours des étiquettes de la tâche. Ainsi l'agent qui rédige sans
      rien lire reste dans le nuage si l'utilisateur le préfère, même avec
      « Keep private tasks on this machine ». Lire ou déplacer depuis un
      dossier étiqueté étiquette la tâche comme avant.

29 bis. **Les apps qui flottent** (demandé par Maxence le 12 décembre 2026 :
    « certaines apps peuvent rester ouvertes picture-in-picture like »,
    puis « je veux des coins arrondis »). Seule une app qui le déclare
    (table `[pip]` de son manifeste, taille de départ et minimale) peut
    flotter : bouton Float dans la barre ou Super+P, petite fenêtre
    par-dessus tout, déplaçable, redimensionnable, gardée d'une page à
    l'autre. Une telle app a son propre tampon (les autres partagent
    toujours le tampon commun, décision 17). L'accueil dessine le cadre
    (barre de titre, bord, poignée) ; le shell compose la fenêtre lui-même
    en OpenGL, coins arrondis et ombre, parce que la copie de Servo est un
    rectangle opaque. Une vue de hub ne flotte pas. Voir
    [flottantes.md](flottantes.md).

30. **Visiter une page du Web, sans navigateur** (demandé par Maxence les
    11 et 12 décembre 2026 : « le but c'est que le navigateur se fonde le
    plus possible avec l'OS », puis « A + C », « ça s'ouvre par-dessus »).
    Un lien `https://` s'ouvre en **visite** : une feuille par-dessus
    l'endroit où l'on est, fermée par Échap. Pas de barre d'adresse : le
    bandeau et la pastille du site sont dessinés par l'accueil. Un lien que
    l'utilisateur ouvre lui-même se charge **sans approbation** (« oui »,
    12 décembre), dans une boîte jetable : aucun accès à `hubio://`, et à la
    fermeture le shell efface cookies et stockage des sites contactés (sauf
    ceux gardés comme apps Web) et vide le cache. Seuls l'accueil et les
    liens sortants d'une app Web ouvrent une visite ; une app ordinaire ou
    un agent, non. Garder une page dans un hub, en faire une app, la
    recherche avec sources et le lecteur suivent. Voir
    [visite.md](visite.md).

31. **Un thread est un sous-agent de Hubio** (demandé par Maxence le 12
    décembre 2026 : « un thread c'est juste un agent, un sous-agent lancé
    par le coordinateur Hubio » ; il ne comprenait pas la page Activity et
    ses budgets). L'utilisateur voit trois choses : des **agents** (Hubio,
    le coordinateur, et ses sous-agents), des **threads** (chacun la
    conversation avec un agent) et l'**activité** (chaque action d'un
    agent : appel au modèle, outil, fichier, accord, décision du cœur,
    tirée de l'audit). **Hubio est universel** : un seul chat, continu sur
    tout l'OS, où que l'on soit ; le hub ou la page ne lui donnent que du
    contexte. Dessous, le cœur garde une tâche par **tour** (un message et
    le travail qu'il déclenche), invisible : c'est l'unité du journal, des
    limites, des droits « pour ce tour » et de l'annulation des écritures.
    **Plus de budget par tâche** : ni l'utilisateur ni Hubio n'en
    choisissent. Chaque réponse d'agent a les garde-fous de **Settings ›
    Limits** (défauts tirés des SDK d'agents, qui limitent les tours de
    modèle par réponse et la dépense) : 30 appels au modèle (16 actions au
    plus par appel, pour borner aussi un agent hors de la boucle) et 15 minutes
    par réponse, 2 € par jour dans le nuage (seulement chez un fournisseur
    payant), 8 threads au travail en même temps. À sa limite, l'agent fait
    une pause et l'utilisateur le laisse continuer (`continue_task`) ; un
    9ᵉ thread est refusé à Hubio, qui confie le travail à un thread
    existant. Au-delà du plafond du jour, le modèle local sert l'appel s'il
    le peut, sinon l'appel est refusé. Méthodes : `list_threads`,
    `thread_activity`, `continue_task` ; `create_task` sans budget ;
    `task_delegate` sans `budget`. L'audit chaîné reste tel quel : il dit ce
    qu'un agent a vraiment fait et trahit une modification. Il quitte la
    page Activity (retirée) pour Settings, et chaque thread montre ce que
    son agent a fait.

32. **Tout le texte de l'OS en anglais** (demandé par Maxence le 11
    décembre 2026 ; on continue de lui parler en français). Pages, apps,
    erreurs visibles, consignes et outils des agents, manifestes du
    système : en anglais (PR 96 et 100). Restent en français les
    commentaires, la documentation et les journaux des démons. Des
    identifiants d'API gardent leur nom (`kind` de `fs_list` :
    `fichier`, `dossier`…, la corbeille `~/.hubio/corbeille`) parce que
    des apps générées en dépendent. Locale de l'interface : en-GB.

33. **La page Home** (demandée par Maxence le 11 décembre 2026, maquettes
    validées le même jour). Home est le premier onglet de la barre
    (Home | Hubs | Apps | Games | Store) et la page d'ouverture : une
    mosaïque vivante (Today n/N, reprendre, récents, jeu, hubs, Continue)
    et la carte des threads, fixe à droite. Pas de chat dans la page : on
    parle à Hubio par Super+K (décision 34). L'utilisateur arrange le Home
    (déplacer, taille S/M/L, épingler, masquer) ; le cœur garde
    l'arrangement (`get_home_layout`, `set_home_layout`) et ce qu'on a
    ouvert (`note_use`, `recent_uses`). Par défaut Hubio pourra l'arranger
    lui-même (jamais un bloc épinglé, toujours annulable). Voir
    [home.md](home.md).

34. **Hubio par-dessus tout, avec Super+K** (demandé par Maxence les 11 et
    12 décembre 2026, maquettes validées : « ok je valide go »). Le champ
    de Hubio n'est plus sur les pages : Super+K (ou Ctrl+Alt+K) ouvre
    partout le même modal, par-dessus l'app ouverte (cachée le temps du
    modal, ramenée à sa fermeture). Il réunit la recherche globale (hubs,
    apps, notes, pages du système) et le chat de Hubio, avec des pastilles
    du contexte de la page. À droite, la carte des threads : ceux de
    l'endroit où l'on est passent devant, et cliquer un thread ouvre son
    chat dans la carte, le même que celui de Hubio (décision 31). Le
    chemin du raccourci : compositeur → shell → `window.__hubioAsk()`.

35. **Les données propres des apps : clé-valeur et SQLite gardés par le
    cœur** (demandé par Maxence le 12 décembre 2026 : « ok fait avec SQLite
    alors. go »). Une app déclare `storage:kv:readwrite` et/ou
    `storage:db:readwrite` ; le cœur lui ouvre `kv.db` et `app.db` dans
    `<state>/appdata/<id>/`, hors de `~`, sans question à l'utilisateur
    (c'est son seul espace), avec quotas, authorizer SQLite, une copie par
    jour gardée 7 jours, restauration et effacement depuis Components.
    Moteur unique SQLite (rusqlite, compilé avec le cœur) pour le clé-valeur
    comme pour la base : une seule façon de sauvegarder et de compter.
    Les documents restent des fichiers ; le stockage du moteur est coupé
    dans les apps. Voir `docs/stockage.md`.

36. **Chercher dans les conversations, et choisir combien de temps les
    garder** (lot 3, demandé par Maxence le 12 décembre 2026 : « lot 3 le
    coeur »). Le cœur tient un index SQLite FTS5 (`<state>/index.db`) du
    texte des demandes et des réponses, vue reconstruisible du journal, qui
    reste la source de vérité ; Super+K y cherche (`search`). Settings ›
    Privacy règle la conservation (30 jours, un an, toujours), qui passe
    devant `--retention-days`. Les petits fichiers d'état restent en JSON.
    Voir `docs/stockage.md`.

37. **Hubio omniscient : un catalogue de tout l'OS dans la base du cœur**
    (demandé par Maxence le 12 décembre 2026 : « il faut faire en sorte que
    Hubio soit littéralement omniscient au sein de l'OS »). Le cœur tient
    dans `index.db` une carte de tout ce qui existe (hubs, apps, agents,
    services, threads, fichiers, notes) et des liens entre ces choses
    (tables `entity` et `edge`, texte en FTS5) : une vue reconstruisible,
    rapprochée de l'état du cœur avant chaque recherche. Une recherche
    croisée (« tout ce que contient ce hub ») est une seule requête
    (`os_search`, `os_related`). Hubio recevra des outils sur ce catalogue ;
    le contenu non fiable ne lui est rendu qu'en référence (il lance un
    thread pour le lire, sinon il ne pourrait plus déléguer) ; les
    sous-agents et les apps n'ont pas la carte entière. Plan en six lots,
    la recherche par le sens en dernier et à discuter d'abord. Voir
    `docs/catalogue.md`.
38. **Le contenu des notes et des fichiers est cherchable, suivi par un fil
    à part** (lot 3 de la décision 37). Le dossier personnel est parcouru
    hors du verrou du cœur ; le texte des notes et des fichiers texte va
    dans `index.db` (FTS5), tenu à jour par inotify et rattrapé au
    démarrage. L'utilisateur voit l'extrait ; un agent n'en reçoit jamais :
    Hubio apprend qu'une chose parle de ce qu'il cherche et l'ouvre avec
    `os_open` (droits, étiquettes), ou la confie à un thread si elle n'est
    pas fiable. Dépendance : `notify` (inotify). Voir `docs/catalogue.md`.
39. **Les threads cherchent dans ce que leur tâche laisse voir, et les apps
    donnent leurs choses à chercher** (lot 4 de la décision 37). Un agent
    de thread a `os:task:read` : le cœur borne `os_search` et `os_related`
    au hub de sa tâche et aux fichiers que son manifeste lui laisse lire.
    Une app a `index:app:write` et `hubio.index` (écrire seulement) : ses
    choses sortent dans Super+K, jamais fiables pour un agent. Ni les
    sous-agents ni les apps n'ont la carte entière.
40. **Une ligne de temps de l'OS, cherchable** (lot 5 de la décision 37).
    Le journal d'audit et ce que l'utilisateur ouvre sont indexés dans
    `index.db` (table `moment`) : l'utilisateur y cherche par le texte et
    la date (Settings › Audit log) ; Hubio a `os_timeline`, qui ne rend
    que des faits (quand, quoi, qui, quelle chose par son identifiant) et
    rend sa tâche privée. `audit.jsonl` reste la source, intact. Les
    ouvertures suivent la durée de conservation des conversations.
41. **Un hub se trouve par un nom approchant, et un thread sait qu'il
    existe.** `os_search` rend aussi les hubs dont un mot du nom ou de la
    description ressemble à un mot cherché (sans accents ni majuscules, le
    plus court des deux mots presque entier : « mathématiques » ou « hub
    de maths » trouvent « Maths courses », pas « computer » et
    « Comptabilité ») ; devant quand on cherche des hubs, après les
    résultats exacts sinon. Un thread voit le nom et la description des
    hubs au nom fiable, jamais leur contenu (cela amende la décision 39 :
    il répondait « ce hub n'existe pas »). `hub_add` ne rend à un autre
    agent que Hubio qu'un accusé, et son accord n'est jamais gardé pour la
    tâche. Hubio regarde les hubs avant de
    lancer un thread et le lance dans celui dont c'est le sujet ; l'agent
    généraliste a `hub_add` (accord à chaque fois) pour y ranger sa note
    quand on le lui demande dans le thread. Un hub d'avant `agent_named`
    que l'utilisateur ou Hubio a créé garde un nom fiable.
42. **Les agents défont leurs propres changements, comme l'utilisateur.**
    Tout agent a `changes_list` et `changes_undo` : un thread voit et défait
    les changements de son thread, Hubio ceux de ses réponses récentes et
    des threads lancés depuis elles (« undo tout »). Le droit
    `task:<tâche>:undo` est implicite (pas à déclarer), autorisé par défaut,
    demandé si la tâche qui défait a lu du contenu non fiable, refusable
    par une règle. Défaisables en plus des fichiers : app générée créée,
    hub créé, changé (nom, description, archive) ou rempli par `hub_add`.
    Rien de l'utilisateur n'est défait : un fichier modifié après l'agent,
    un hub où il a rangé quelque chose, une app réécrite depuis restent en
    place, et le résultat dit à l'agent ce qui ne l'a pas été. Voir
    `docs/etiquettes.md`, « Annuler ».
43. **Hubio arrange le Home et écrit son brief, de lui-même et à la
    demande** (lot 3 du Home, maquettes v6 validées le 2026-12-11). Le cœur
    lance un passage quand la journée change (matin, après-midi, soir,
    nuit), quand un thread attend l'utilisateur ou finit (au plus toutes
    les 20 minutes), et sur « Arrange now » ; 12 par jour au plus. Un
    passage est une tâche de `org.hubio.home`, un Hubio réduit au Home
    (`home:*` et le modèle seulement), marquée `purpose: "home"` et cachée
    des threads ; à la demande, Hubio lui-même a les mêmes outils
    (`home_get`, `home_arrange`, `home_brief`). Le réglage « Let Hubio
    arrange my Home » est l'accord (politique : `home:…` autorisé) ; le
    cœur vérifie les sous-réglages pour un passage de lui-même, et toujours
    les épingles. Chaque arrangement s'annonce avec Undo / Keep / Don't do
    this again (défait et met les blocs hors de portée) ; tout se défait
    aussi par `changes_undo`. `home_get` ne donne pas ce que l'utilisateur
    ouvre (`recent_uses` reste à lui) : les habitudes attendent la mémoire.
    Voir `docs/home.md`.
44. **Hubio se souvient de l'utilisateur** (lot M1 de la proposition
    « Mémoire et RAG natifs », 2026-12-14). Des souvenirs courts (faits,
    préférences) dans `<state>/memory.db`, base source à côté d'`index.db`.
    Seul Hubio écrit (`memory_save`, `memory_update`, `memory_forget`,
    `memory_read`, droits `memory:*:…`, autorisés par défaut : le réglage
    est l'accord, tout se défait) ; l'utilisateur voit, écrit, corrige et
    oublie dans Settings › Memory. Un souvenir garde les étiquettes de la
    tâche qui l'a écrit ; seul l'utilisateur, en le réécrivant, en fait un
    souvenir à lui. Rappel d'office au début de chaque demande, selon le
    réglage (`confirmed`, `user` par défaut, `all`, `off`), jamais un
    souvenir non fiable ; un souvenir privé rend la tâche privée. « Noted »
    vient de l'événement de l'outil, pas du modèle. « Forget » efface le
    souvenir pour de bon, pas la conversation d'où il vient. Les souvenirs
    ne suivent pas la durée de l'historique. Voir `docs/memoire.md`.
45. **La sécurité se règle finement : étiquettes fixes, effets réglables.**
    Demande de Maxence (14 décembre 2026) : un curseur contrôle ↔
    tranquillité, et tout réglable. Les étiquettes restent toujours
    calculées, montrées et auditées ; ce qu'elles déclenchent (règles 1 à 4,
    routage du modèle) et les défauts par genre d'action deviennent des
    cases de Settings › Safety. Profils Strict, Balanced (défaut, le
    comportement d'avant) et Open (tout permis, dans le nuage aussi) ; une
    case rouge (un contenu non fiable pourrait prendre la main) ne s'applique
    qu'après une confirmation, même en Open (Maxence : « oui ok ça
    demande »). Aucun agent ne change ces réglages. Voir `docs/securite.md`.
46. **Trois raccourcis pour Hubio : chercher, parler, le Web.** Demande de
    Maxence (14 décembre 2026). **Super+K** cherche partout (hubs, apps,
    notes, threads, conversations ; Tab demande encore à Hubio), **Super+J**
    ouvre la conversation avec Hubio, **Super+T** cherche sur le Web comme
    la recherche rapide d'un navigateur (Dia) : une adresse s'ouvre en
    visite, le reste dans le moteur choisi (Settings › Interface,
    DuckDuckGo par défaut), la page des résultats en visite par-dessus ;
    Tab pose la question à Hubio (la « réponse d'abord » de la décision
    « A + C », qui gagnera une vraie recherche quand Hubio aura un outil
    Web). Même modal, trois vues : le même raccourci referme, un autre
    passe à sa vue en gardant le texte tapé. Variantes Ctrl+Alt+K/J/T sous
    Windows. Si chaque hub a un jour sa conversation (thread « coordinateur
    par hub »), Super+J ouvrira celle de l'endroit où l'on est.

47. **Un seul Hubio, une conversation par hub** (demandé par Maxence le
    14 décembre 2026 : « un coordinateur par hub » ; il a choisi l'option
    hybride, « l'option me va »). Hubio reste un seul agent, universel et
    omniscient (mêmes outils, même mémoire partout), mais sa conversation
    est rangée par hub : une demande faite dans un hub ne rappelle que les
    échanges de ce hub, une demande hors de tout hub ceux de **Hubio
    Omniscient** (le nom choisi par Maxence). Chaque conversation a son
    « /clear ». Remplace la partie « un seul chat » des décisions 31 et 34 ;
    la recherche et le catalogue restent globaux. Suite prévue : le résumé
    de chaque hub, que Hubio Omniscient lit (pas les échanges entiers) ;
    passer une demande d'Omniscient à un hub, avec une confirmation qu'un
    réglage peut retirer ; instructions et modèle par hub ; une file par
    conversation. Voir [hubs.md](hubs.md).

48. **Les agents cherchent sur le Web sans clé d'API.** Demande de Maxence
    (14 décembre 2026) : « plutôt que mettre une api key », la plupart des
    moteurs directement, un par défaut et une liste à choisir dans les
    réglages. `hubio-webd` (nouveau service, seul à avoir le réseau pour
    les agents) lit la page de résultats du moteur, à la manière de SearXNG :
    DuckDuckGo par défaut, puis Bing, Brave, Mojeek, Startpage, Qwant,
    Ecosia, Google et une instance SearXNG au choix ; un moteur qui échoue
    (captcha, page changée) cède la place au suivant, et l'agent dit
    lesquels ont échoué. Outils `web_search` et `web_read` (droits
    `net:search:read`, `net:<hôte>:read`), pour Hubio (réponse rapide) et
    l'agent généraliste. Tout ce qui revient est non fiable ; une tâche
    privée demande avant de chercher (Settings › Safety). Voir
    `docs/recherche-web.md`.

49. **Les agents modifient un document par blocs.** Demande de Maxence
    (15 décembre 2026, après l'état de l'art des apps « agent-native » de
    Claude) : laisser les agents modifier une note existante, puis faire
    de Notes une app Docs et ajouter Tables. Jusqu'ici `fs_write` refusait
    d'écraser et `fs_save` restait aux apps. Deux outils, `doc_read` et
    `doc_edit` : le Markdown est découpé en blocs (titre, paragraphe,
    élément de liste, tableau, code…), chacun avec un identifiant tiré de
    son contenu ; l'agent remplace, insère ou supprime des blocs, ou
    remplace des mots cités exactement, tout ou rien. Un bloc que
    l'utilisateur a changé depuis la lecture n'a plus le même identifiant :
    l'écriture est refusée, l'agent relit. Le contenu d'avant est gardé
    (`~/.hubio/versions/edits/`) et `changes_undo` le remet si le fichier
    n'a pas changé depuis. Droits : lire et écrire le chemin (le résultat
    dit quelque chose du contenu, la tâche en prend les étiquettes). Étape suivante, décidée avec Maxence : une base
    de blocs avec des identifiants stables dans le cœur, pour Docs
    (commentaires, sections en attente, `#` dans le chat). Voir
    `docs/documents.md`.
50. **Les documents ont des blocs à identifiants stables, gardés par le
    cœur.** Choix de Maxence (15 décembre 2026, « si la tendance c'est le
    stockage de blocs, pourquoi md ? ») : blocs dans le cœur plutôt que
    fichiers seuls. `<état>/docs.db` (SQLite) garde, pour chaque document,
    ses blocs avec un identifiant qui ne change plus (un bloc modifié
    garde le sien) et ses 50 dernières versions avec leur auteur (un agent
    et sa tâche, ou un changement venu d'ailleurs). Le fichier Markdown
    reste à son chemin, tenu à jour : les hubs, la recherche, Notes et
    l'utilisateur continuent de s'en servir. Un fichier changé ailleurs est
    rapproché de la base (ce qui est identique, puis ce qui a été retouché
    sur place, garde son identifiant) ; un fichier déplacé est retrouvé par
    son contenu. Les notes y entrent au démarrage du cœur. Comme les
    identifiants ne viennent plus du contenu, « l'utilisateur gagne » vient
    de ce que la tâche a lu : elle ne remplace ni ne supprime un bloc
    qu'elle n'a pas lu tel qu'il est maintenant. Code :
    `crates/hubio-tools/src/doc_store.rs`.
51. **Notes devient Docs.** Demande de Maxence (15 décembre 2026). L'app
    garde son identifiant et son dossier ; elle montre le document bloc par
    bloc, édite un bloc sur place et n'écrit que lui (`doc_save`, gardé par
    l'empreinte du bloc), surligne ce qu'un agent a écrit depuis la dernière
    visite, anime les sections « en attente » qu'un agent écrit (`doc_edit`
    op `pending`). Voir `docs/documents.md`.
52. **Tables : des tableaux typés que les agents remplissent.** Demande de
    Maxence (15 décembre 2026). Un tableau est un fichier `.csv` (le format
    reste lisible partout) ; ses lignes sont des unités de la base des
    documents (identifiant stable, auteur), ses types de colonnes (texte,
    nombre, date, oui/non, liste) sont gardés à côté. Les agents
    l'écrivent par opérations typées (`table_create`, `table_read`,
    `table_edit`), gardées comme `doc_edit` (« l'utilisateur gagne ») ;
    l'app Tables édite une cellule à la fois et montre ce qu'un agent a
    changé. Voir `docs/tables.md`.
53. **Tables devient un tableur (IronCalc, .xlsx).** Demande de Maxence
    (15 décembre 2026) : « comme le Sheets de Claude ». Un tableau est un
    classeur `.xlsx` (feuilles, cellules A1, formules à la Excel, mise en
    forme), calculé par le cœur avec IronCalc (Rust). Les agents
    l'écrivent par éditions gardées par la révision lue (`sheet_create`,
    `sheet_read`, `sheet_edit`, comme Claude Sheets), défaisables ; l'app
    est une grille avec barre de formule, onglets et barre d'outils, et
    marque cellule par cellule ce qu'un agent a changé. Remplace les
    `table_*` de la décision 52 ; un `.csv` s'ouvre encore, en valeurs.
    Voir `docs/tables.md`.
54. **Les widgets : un format pour le Home et les hubs, en briques.**
    Demande de Maxence (16 décembre 2026), après l'étude des widgets de
    Claude. L'aperçu d'une app devient son widget (table `[widget]`, outil
    `widget_set`), posable dans un hub et sur le Home (bloc
    `widget:<app>`, tailles S/M/L). Un widget est une carte simple ou un
    arbre de briques en JSON (piles, texte, formes, tracés, jauges,
    graphiques, points, heure vivante), une vue par taille au besoin :
    des données, jamais du code, vérifiées par le cœur (bornes, contraste)
    et dessinées par le shell. Écarté : une mini page HTML par widget
    (lourde, et ce n'est plus le cadre de confiance qui dessine). Voir
    `docs/widgets.md`.
55. **Pulse : le centre vivant de la barre du haut.** Demande de Maxence
    (validée le 15 décembre 2026). Au repos, la recherche ; quand quelque
    chose se passe, la barre change de forme quelques secondes (un
    message de Hubio, une étape d'un thread, une question qui reste, une
    musique, un minuteur). Le cœur tient le bus d'activité et l'arbitre
    (rang par classe réglable dans Settings › Pulse, Calm, cadence par
    source) et met chaque événement en phrase à partir de gabarits :
    aucun texte libre d'agent, les données d'une source sont marquées
    comme telles. Les apps passent par la table `[pulse]`, le droit
    `pulse:bar:show` et le SDK `pulse.set` ; le shell anime (règles de
    mouvement « OS vivant »). Voir `docs/pulse.md`.
56. **Exceptions, sources d'étiquettes et « Always » (sécurité, S3).**
    Demande de Maxence (16 décembre 2026). Les `[[rule]]` et `[[label]]`
    se voient et se règlent dans Settings › Safety (celles de
    `policy.toml` verrouillées) ; une exception peut viser un seul agent.
    « Always » sur une carte d'accord ajoute une exception pour cet agent
    et la capability exacte, jamais sur une carte posée par une étiquette
    (« in this hub » non plus). Retirer `untrusted` d'un dossier est
    rouge. Un plan approuvé ne lève plus qu'une case « ask », toutes les
    étiquettes gardées. Voir `docs/securite.md`.
57. **Bascule vers le modèle local réglable (sécurité, S4).** Demande de
    Maxence (16 décembre 2026) : tout se règle, y compris « jamais de
    local ». Cases `model.quota` et `model.offline` (attendre, passer au
    local, arrêter) et sources qui gardent une tâche en local (dossier lu,
    hub, agent). Open ne passe jamais au local de lui-même (plafond à
    « stop »). Voir `docs/securite.md`.
58. **Une barre de 40 px partout, avec un fil d'Ariane ; le Web façon Dia.**
    Demande de Maxence (validée le 16 décembre 2026). La même barre sur
    toutes les pages : en haut à gauche le logo de Hubio (« Go anywhere »)
    et le fil « Hubs › Lisbon trip › Web », qui sert aussi à changer de
    lieu, de hub ou d'onglet (les onglets d'un hub ne sont plus une bande
    sous la barre). Le Web vit dans un onglet Web par hub, avec une barre
    latérale d'onglets façon Dia (lots W1 à W6) ; le site s'affiche dans
    Pulse ; Hubio reste dans son modal, sans panneau de chat. Voir
    `docs/barre.md`.
59. **Une page Web est une vue du shell, rangée dans son hub.** L'onglet
    Web d'un hub (lot W1) montre des pages ouvertes par l'utilisateur : des
    vues comme les apps (`org.hubio.web`), avec le pont d'une visite (le Web
    https seulement), oubliées à la fermeture comme une visite tant que
    « garder » (W2) n'existe pas. Le mode focus redessine une part de
    l'accueil par-dessus la page (`overlay`) plutôt que de la
    redimensionner. Voir `docs/web.md`.
60. **Le cœur garde la liste des pages, le moteur garde les connexions.**
    Les pages de l'onglet Web d'un hub (lot W2) sont gardées par le cœur
    (`web_pages.json`, audience utilisateur seulement) : une page **gardée**
    reste jusqu'à ce qu'on la ferme, une page **ouverte** passe dans
    « Closed pages » après un délai sans usage (12 h par défaut, réglable,
    « Never » possible). Le shell garde les cookies et le stockage des sites
    entre deux démarrages (`--web-data`) ; ce que rien ne garde plus (apps
    Web, pages gardées, pages ouvertes si « Stay signed in » est coché) est
    oublié à la fermeture d'une page et au démarrage. Voir `docs/web.md`.
63. **Hubio lit une page sur demande, par une référence.** Ouvert par-dessus
    une page de l'onglet Web, le modal joint `<Viewing app="Web" page=…>`
    sans texte ; le shell a lu la page (sélection, texte visible) et le cœur
    la garde en mémoire seulement. Hubio la lit avec `os_open`, comme une
    chose non fiable : les règles de Settings › Safety s'appliquent, et
    aucun texte du site n'entre dans la demande de l'utilisateur. Les pages
    ouvertes sont dans le catalogue (`page`). Voir `docs/web.md`.

62. **Hubio nomme et groupe les pages d'un hub de lui-même.** Comme pour le
    Home, le cœur lance un agent réduit (`org.hubio.web-pages`, outils
    `web_pages_get` / `web_pages_arrange`, droit `pages:hub:*` autorisé par
    le réglage) quand les pages d'un hub ont changé. Il ne voit que les
    titres et les adresses sans requête ; ses titres ne sont pas étiquetés
    « non fiables » parce qu'il ne peut que nommer et grouper, que tout se
    défait et que Pulse n'affiche jamais son texte. Ce que l'utilisateur a
    nommé ou défait n'est plus touché. Voir `docs/web.md`.

61. **On ajoute à un hub depuis son menu d'onglets, ou en glissant.**
    Choisi par Maxence le 16 décembre 2026 sur maquettes (piste B + glisser) :
    le menu du segment de l'onglet devient « Go to or add a tab » (aller à
    un onglet ou ajouter ce que le catalogue trouve, une adresse va dans
    l'onglet Web), ouvert aussi par Ctrl+Shift+A dans un hub (Ctrl+T reste
    la recherche Web) ; un résultat de
    recherche se glisse sur le hub. Plus de chemin à taper ; chaque ajout se
    défait depuis Pulse. Voir `docs/barre.md`.

60. **Hubio lit le résultat d'un thread, même non fiable.** Demande de
    Maxence (16 décembre 2026) : un thread de l'agent généraliste avait
    cherché des logements sur le Web et écrit une note ; à « dis-moi ce
    qu'il y a », Hubio ne pouvait ni ouvrir la note (non fiable, gardée pour
    un thread) ni le dire, et répétait « la note a été créée ». Désormais :
    case Settings › Safety › `untrusted.hubio_read` (Strict `deny`,
    Balanced et Open `allow`) : Hubio ouvre lui-même une chose non fiable
    avec `os_open`, sa tâche prend l'étiquette et ne délègue plus pour le
    reste du tour (règle 3), ce qui ne relâche rien de plus qu'un réveil par
    un thread non fiable. `os_open` accepte aussi un numéro de thread et un
    chemin sous `~`. Le thread et le réveil rendent les trouvailles
    elles-mêmes (liste courte avec liens) quand la demande était de
    chercher ou comparer, et Hubio dit clairement ce qu'il n'a pas pu faire
    au lieu de redonner un résultat qui ne répond pas
    ([catalogue.md](catalogue.md), [securite.md](securite.md)).

63. **Plus de notes dans l'OS : tout est un doc de Docs.** Maxence
    (2026-12-16) : « les notes doivent disparaître de l'OS complètement au
    profit des docs ». Le membre de hub `note` devient `doc` (`Hub.docs`),
    le dossier `~/Documents/Notes` devient `~/Documents/Docs`, l'app
    `org.hubio.notes` devient `org.hubio.docs` et l'agent « Folder notes »
    (`org.hubio.note-taker`) devient « Folder summaries »
    (`org.hubio.folder-summarizer`). Au démarrage, le cœur déplace ce qui
    portait les anciens noms (`crates/hubio-core/src/docs_migration.rs`) ;
    le journal d'audit garde les siens. Les décisions plus haut parlent
    encore de notes : c'est leur histoire.
64. **Les pages sans hub vivent dans l'onglet Web de Home.** Une page
    gardée hors de tout hub (« Home · no hub » dans la visite, ou une page
    rangée nulle part) a sa place dans l'onglet Web de Home (`#/web`,
    `Home › Web` dans le fil d'Ariane, à côté de `Home › Today`), avec la
    même barre latérale que l'onglet Web d'un hub. Un groupe de Hubio y
    devient un hub d'un clic (« Make it a hub ») et une page part dans un
    hub par « Move to ». Choisi par défaut (Maxence, 2026-12-16) : pas
    d'onglet Web hors des hubs ailleurs que dans Home. Voir `docs/web.md`.
65. **L'image du système est publique, signée, et ne redémarre pas seule.**
    Maxence (2026-12-23) a validé la publication publique. La CI publie
    `ghcr.io/maxanox/hubio` (`:dev` à chaque `main` qui démarre, `:stable`
    choisie à la main), signée par une clé ; un Hubio installé refuse le
    reste. Le minuteur de Fedora qui met à jour et redémarre est masqué.
    Steam n'est pas dans l'image publiée (sa licence l'interdit).
    Voir [mises-a-jour.md](mises-a-jour.md).
66. **Hubio écrit d'un hub à l'autre, après un accord.** Maxence
    (2026-12-23) voulait, entre les conversations de Hubio (décision 47), ce
    que font les projets de Claude : envoyer un message dans un autre, avec
    « juste cette fois » ou « toujours ». L'outil `hub_message` demande un
    droit par paire et par sens (`hub:<de>><vers>:message`) : « Always »
    n'ouvre que Maths vers Lisbon trip, pas le retour ni un autre hub. La
    carte montre le message exact. Le cœur ramène la réponse quand la demande
    et ses threads sont finis, avec leurs étiquettes. Pas de boucle : un
    travail né d'un message n'en envoie pas. Voir [hubs.md](hubs.md).
67. **Les mises à jour passent par un petit service root à part.** Le cœur
    n'a ni réseau ni privilèges : `hubio-updaterd` seul lance bootc, pour le
    cœur seulement, avec une liste fermée d'actions. Par défaut Hubio regarde
    une fois par jour et le dit, sans télécharger ; il ne redémarre jamais
    seul. Revenir en arrière coupe le téléchargement automatique. Voir
    [mises-a-jour.md](mises-a-jour.md).
68. **Chacun apporte ses clés (BYOK).** Maxence (2026-12-24). En plus de
    Gemini, Groq et Mistral : Claude, OpenAI, OpenRouter, et tout service
    compatible OpenAI à l'adresse donnée. Une clé par fournisseur, gardée par
    `hubio-modeld` seul, liée à son serveur. Les règles ne dépendent pas du
    fournisseur : étiquettes, accord pour le contenu privé, plafond de
    dépense par jour. Claude passe par son SDK officiel, sur notre propre
    transport HTTP ; OpenAI par l'API Responses, la seule où ses modèles
    actuels appellent des outils. Voir [reglages.md](reglages.md).
69. **Un agent du dehors pilote Hubio par MCP, comme un agent de Hubio.**
    Claude Code ou Claude Desktop se branche dans Settings › Connected agents
    et reçoit les outils des agents, pas une API à part : mêmes cartes
    d'accord, étiquettes, audit et retour en arrière. MCP n'est qu'un
    adaptateur, tenu par `hubio-mcpd`, qui n'a aucun droit : le jeton désigne
    la connexion et le cœur le vérifie à chaque appel. Ce que l'agent lit part
    chez son fournisseur : les résultats passent donc par les mêmes cases que
    le modèle du nuage. Il travaille lui-même, sans lancer de thread. Le
    service n'écoute que cette machine ; l'ouvrir à Internet (claude.ai) sera
    une décision à part. Voir [connected-agents.md](connected-agents.md).
70. **Ce que Hubio connaît se voit, sur une carte.** Maxence (2026-12-24)
    voulait pouvoir regarder le catalogue de l'OS. La page Map le dessine en
    îles : une par hub, dossier ou genre, un point par chose, plus clair s'il
    est récent. Préférée à un graphe de liens, où la place ne veut rien dire
    et change sans cesse ; les liens ne se montrent que pour ce qu'on
    regarde. Voir [map.md](map.md).
71. **Plusieurs listes de tâches par conversation, à reprendre plus tard.**
    Maxence (2026-12-24) : une demande nouvelle ne doit pas écraser la liste
    en cours, et une liste laissée de côté doit pouvoir repartir. Chaque
    réponse garde ses listes comme elle les a laissées, la plus récente fait
    foi : pas d'objet partagé entre tâches, donc rien de plus à tenir au
    rejeu ni pour les étiquettes. L'agent reprend une liste par son
    identifiant, plutôt que par son titre, qu'un modèle reformule. Complète
    la décision 25. Voir [evenements-agents.md](evenements-agents.md).
72. **Un widget a l'air de son sujet.** Maxence trouvait les widgets bien
    moins beaux que ceux de Claude (24 décembre 2026). Une carte choisit un
    thème (une couleur franche en aplat), un décor, une police et des
    illustrations dans des listes fermées : toujours des données, jamais du
    code. Le cœur vérifie le contraste sur la couleur choisie et conseille
    l'agent quand la carte est terne. Écarté : des couleurs libres seules
    (essai : des gradients sombres qui se ressemblent) et des images
    envoyées par l'app. Voir [widgets.md](widgets.md).
73. **Hubio prend les goûts de son utilisateur, et ses agents les
    connaissent.** Demande de Maxence (24 décembre 2026) : personnaliser le
    thème le plus possible, et décrire l'ambiance voulue pour que Hubio en
    tienne compte quand il change le thème ou crée une app, un widget. Le
    cœur garde des noms et des couleurs, l'interface en déduit les jetons en
    gardant tout lisible. Écarté : du CSS libre (un agent ou une app
    pourrait cacher une carte d'accord). Les consignes sont écrites par
    l'utilisateur seul et données aux agents qui dessinent. Voir
    [appearance.md](appearance.md).
74. **Deux jeux d'icônes, Lucide et Phosphor.** Demande de Maxence
    (24 décembre 2026) : prendre dans tout l'OS, widgets compris, celle qui
    convient le mieux. Lucide pour les commandes, Phosphor en deux tons pour
    les identités (apps, hubs, sujets). Les deux jeux entiers sont dans une
    crate commune au cœur et au shell : un agent cherche une icône par son
    sujet au lieu de choisir parmi soixante. Voir [icons.md](icons.md).
75. **Le Home et la mémoire s'ouvrent à un agent connecté, sur demande.**
    Maxence (2026-12-24) : oui, mais réglable et éteint par défaut. Deux
    réglages par connexion (Off, See, Change), séparés de l'accès. Ce qui en
    sort est privé. Un souvenir écrit du dehors ne sert à Hubio qu'une fois
    confirmé par l'utilisateur, et ses agents ne lisent pas un brief écrit du
    dehors : le cœur ignore ce que cet agent a lu ailleurs. Complète les
    décisions 43, 44 et 69. Voir [connected-agents.md](connected-agents.md).
76. **Ce qu'on sait de l'utilisateur a aussi des champs typés.** Maxence
    (2026-12-24) : prénom, téléphone, adresse… dans une structure faite
    d'avance, vide au départ, que Hubio ou lui remplit, et dont l'OS et les
    apps permises se servent. C'est de la mémoire (même base, mêmes
    réglages), mais du code peut compter dessus : formats vérifiés, jamais de
    valeur venue d'un contenu non fiable. Une liste fermée plutôt que des
    clés libres, que chaque app nommerait autrement ; un droit par champ
    plutôt qu'un pour tout. Pour chaque champ, l'utilisateur choisit si Hubio
    le connaît toujours, au besoin ou jamais. Voir [profil.md](profil.md).
77. **Hubio dessine lui-même ses illustrations.** Demande de Maxence
    (24 décembre 2026) : faire comme les widgets de Claude, qui n'ont pas de
    banque d'illustrations. Une brique `drawing` prend du SVG, que les modèles
    écrivent bien, relu forme par forme par le cœur ; des aides couvrent ce
    qu'ils ratent (arcs, courbes, niveaux). Les 36 illustrations restent en
    secours. Écarté : du JavaScript qui peint (du code d'agent dans le cadre
    de confiance) et des images générées (floues, lourdes, un modèle de plus).
    Complète la décision 72. Voir [widgets.md](widgets.md).
78. **Le profil s'ouvre aussi à un agent connecté, et la relecture se règle.**
    Maxence (2026-12-24) préfère que presque tout soit réglable, pour ne pas
    enfermer l'utilisateur, quitte à déconseiller un choix. Le profil a donc
    son réglage par connexion, éteint par défaut. Et ce qu'un agent écrit sur
    l'utilisateur (souvenirs, profil) attend son accord, sauf s'il coupe
    cette relecture pour cet agent. Reste fixe : une tâche qui a lu du
    contenu non fiable n'écrit pas le profil. Complète les décisions 75 et
    76. Voir [connected-agents.md](connected-agents.md).
79. **Un agent regarde le widget qu'il a fait avant de le montrer.** Demande
    de Maxence (24 décembre 2026) : faire comme Claude, qui repeint après
    avoir regardé. `widget_check` rend la carte dessinée par le vrai code du
    Home, hors de l'écran : des mesures pour tous les modèles, une image pour
    ceux qui voient. Dans le même outil plutôt qu'un second, qu'un petit
    modèle oublierait. Écarté : un moteur SVG dans le cœur (resvg), qui ne
    verrait que le dessin, ni le texte ni la mise en page. Voir
    [widgets.md](widgets.md).
80. **Le profil remplit les formulaires Web, et on choisit jusqu'où.**
    Maxence (24 décembre 2026) : oui, et presque tout doit être réglable. Par
    défaut Hubio propose dans une popup sous le champ, dessinée par l'accueil
    par-dessus la page (d'abord une liste dans la barre latérale : Maxence la
    voulait sur les champs, comme un gestionnaire de mots de passe) ; « Fill by itself », « Only when I ask »
    et « Never » existent partout ou site par site, et chaque champ peut être
    écarté. La reconnaissance des champs est faite de règles dans le cœur, pas
    d'un modèle : rien de la page ni du profil ne part ailleurs. Restent sans
    réglage : ni mot de passe, ni carte, ni envoi du formulaire. Écarté :
    donner les valeurs à Hubio pour qu'il remplisse lui-même (une page lui
    dicterait quoi écrire). Voir
    [web.md](web.md#remplir-un-formulaire-avec-le-profil).
81. **Un agent connecté peut tout ce que Hubio peut, si on le lui ouvre.**
    Maxence (24 décembre 2026) : un agent connecté est un agent externe comme
    un autre, il doit pouvoir faire tout comme Hubio s'il est réglé pour. Les
    threads, les messages entre hubs, l'historique et l'apparence ont donc
    chacun leur réglage, éteint par défaut, et « Open everything » ouvre tout.
    Il n'est pas réveillé quand un thread finit (il tourne ailleurs) : il
    attend avec `wait`. Ce que Hubio fait pour lui n'a ni la mémoire, ni le
    profil, ni le Home : sinon un réglage fermé se contournerait en demandant
    à Hubio. Complète les décisions 69, 75 et 78. Voir
    [connected-agents.md](connected-agents.md).
82. **Une app se montre avant d'avoir tourné, et ses droits où qu'on l'ouvre**
    (2026-12-25) : un hub créé par un agent connecté laissait des blocs vides
    et ouvrait une app sans montrer ses droits. Tout chemin de l'interface qui
    ouvre une app montre d'abord les droits qui attendent, puis l'ouvre là où
    on l'avait demandée. `app_create` accepte une première carte (`widget`),
    et un bloc vide dit quoi faire, avec son bouton. Un widget fait par Hubio
    peut aussi vivre dans un hub (bloc `widget`, `hub` dans `widget_save`) :
    plus besoin d'une app pour un compte à rebours. La hauteur d'un bloc vient
    de sa taille, jamais de son contenu. Voir [hubs.md](hubs.md) et
    [widgets.md](widgets.md).

83. **Des images dans une app, copiées par un agent après accord**
    (Maxence, 25 décembre 2026) : depuis ses fichiers ou le Web, avec son
    accord à chaque image (`app:<id>:import`, demandé quel que soit le
    profil, sauf exception choisie). L'app n'a toujours aucun réseau :
    `hubio-webd` va chercher l'image, le cœur vérifie ce qu'elle est
    vraiment (PNG, JPEG, WebP), sa taille, et garde sa source et sa licence.
    Écarté : ouvrir les images distantes aux apps (chaque affichage serait
    une sortie). Voir [apps-generees.md](apps-generees.md#images).

84. **À droite de la barre, seulement ce qu'il faut voir en permanence**
    (Maxence, 31 décembre 2026 : « des trucs presque inutiles, je veux que ça
    soit propre »). Au repos : la batterie, la date et l'heure, un seul
    bouton dont le menu porte le réseau, la batterie, Calm et Settings. Les
    threads au travail et les accords qui attendent ne s'affichent que s'il y
    en a. Retirés : l'icône du chat (Pulse au centre le fait), Components
    (passé dans « Go anywhere »), la cloche vide et la roue crantée. Voir
    [barre.md](barre.md).

## Choix faits en posant le squelette

- **Défauts d'autonomie** : lire, lister, ouvrir = autorisé ; supprimer,
  exécuter = refusé sans règle explicite ; tout le reste = demander. Une
  capability absente du `hubio.toml` est toujours refusée, quelle que soit la
  règle. Chaque action autorisée consomme une unité du budget de la tâche
  (sans limite depuis la décision 31, qui borne les appels au modèle).
- **Dossier d'un composant = son id** (`components/org.hubio.file-sorter/`).
- **Journal d'audit** : lignes JSON chaînées par SHA-256, vérifiées à
  l'ouverture. Détecte une modification, pas une réécriture complète.
- **Le pont `hubio://` n'ouvre que les méthodes de l'utilisateur** : une page ne
  peut pas demander de capability au nom d'un agent.
- **Identité des composants** : le cœur croit le champ `component` des requêtes
  pour l'instant. À remplacer par SO_PEERCRED et une unité systemd par
  composant quand les agents tourneront dans l'image.
- **Servo** : la dernière version publiée est la 0.8 (novembre 2026), pas 0.9.
