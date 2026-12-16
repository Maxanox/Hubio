# L'onglet Web d'un hub (lot W1)

Le Web vit dans les hubs, façon Dia (décision 59, conception validée par
Maxence le 16 décembre 2026, voir `docs/barre.md` et la décision 58).
Chaque hub a un onglet **Web** (dans le menu du fil d'Ariane, Ctrl 2) :

- à gauche, une barre latérale de 232 px : reculer, avancer, recharger,
  **New tab** (une adresse, ou une recherche avec le moteur choisi dans
  Settings), puis les pages du hub ;
- à droite, la page, dessinée par le shell dans la zone que l'onglet déclare ;
- le site s'affiche dans **Pulse** au repos : l'initiale, le domaine (calculé
  par le shell d'après l'adresse, jamais d'après la page), un cadenas, le
  titre. Un clic sur le site permet de taper une autre adresse.

## Une page est une vue du shell

Une page est une vue comme une app (`AppView`), d'identifiant d'app
`org.hubio.web` (`WEB_PAGE_APP`), rangée dans son hub (`hub`). Elle a le pont
d'une visite (`Role::Visit`) : rien de Hubio, seulement le Web en `https://`,
sans approbation puisque c'est l'utilisateur qui l'ouvre. Le shell suit son
adresse, son titre, son historique et son chargement (`WebPage`, champ `web`
de `hubio://shell/windows`).

Actions du pont de l'accueil : `page_open?url=&hub=`, `page_load?id=&url=`,
`page_nav?id=&do=back|forward|reload`, `close?id=` (Ctrl+W aussi).

**Fermer une page l'oublie** comme une visite : cookies et stockage de chaque
site contacté, sauf les sites gardés comme apps Web. Garder une page (et sa
connexion) jusqu'à l'archivage, délai réglable, c'est le lot W2.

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

## Limites

- Pas d'icône des sites : une initiale teintée.
- Ctrl 1–9 ne change d'onglet que si l'accueil a le clavier (comme pour les
  apps) ; dans la page, ces touches vont à la page.
- `target=_blank` ne fait rien ; pas de téléchargements.
- Les pages ne survivent pas à un redémarrage (W2).

## Suite

W2 pages gardées (archivage et connexion réglables), W3 titres et groupes
par Hubio, W4 Hubio voit les pages du hub, W5 coup d'œil → onglet, W6 pages
sans hub dans l'onglet Web de Home.
