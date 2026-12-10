# Apps Web : des sites comme apps (YouTube, Twitch, Spotify)

Demande de Maxence (10 décembre 2026) : essayer la page Apps avec de vraies
apps existantes. Une **app Web** est une app dont l'entrée est un site :
Hubio l'ouvre dans le moteur unique (décision 17), plein écran, hors hub.
Elle ne déclare pas de vue de hub.

```toml
id = "com.youtube.web"
name = "YouTube"
version = "0.1.0"
kind = "app"
entry = "https://www.youtube.com/"
capabilities = ["web:youtube.com:browse", "web:ytimg.com:browse", "…"]
```

Exemples dans `examples/web-apps/` : YouTube, Twitch, Spotify, chacun avec son
`icon.svg`.

## Les droits

- **`web:<domaine>:browse`** : la vue de l'app peut ouvrir et charger des
  adresses `https://` de ce domaine et de ses sous-domaines
  (`web:youtube.com:browse` couvre `www.youtube.com`, pas `notyoutube.com`).
  Un domaine par droit, en minuscules, au moins deux libellés, sans joker, ni
  port, ni adresse IP ; 24 au plus. `https` seulement.
- L'hôte de `entry` doit être couvert par l'un de ces droits.
- Une app Web ne demande **que** des droits `web` (et `ui:window:open`) : ni
  fichiers, ni outils, ni état de la machine. Vérifié par le manifeste
  (`hubio_manifest::web`).
- Une app générée par Hubio ne peut jamais demander `web` (le créateur d'apps
  n'accepte que ses droits habituels, décision 16).

## Le shell

- `hubio://shell/launch` ouvre une app Web sur son site **seulement si
  l'utilisateur a approuvé ses droits** (sinon 422, « attend ton accord »). Le
  shell lit les droits accordés dans `list_apps` du cœur. Une app Web
  désactivée n'est pas listée, donc ne s'ouvre pas.
- Le pont de sa WebView (`Bridge::app_bridge`) porte les domaines accordés.
  - Navigation : seulement vers un domaine accordé.
  - Chargements (pages, scripts, images, fetch) : un domaine accordé va au
    réseau, par Servo ; `data:`, `blob:`, `about:` restent locaux ; tout le
    reste est refusé (403), et noté dans le journal du shell (adresse sans sa
    requête). Effet de bord voulu : les traqueurs et régies hors liste ne
    chargent pas.
  - **Aucune adresse `hubio://`** : ni cœur, ni outils, ni fichiers, ni
    thème, ni SDK.
  - Ni les scripts ni les styles que Hubio injecte dans ses propres pages
    (contrôles de formulaires) : une app Web a son propre gestionnaire de
    contenu, vide.
- Servo lit le mandataire de la machine (`HTTPS_PROXY`, `NO_PROXY`) ; le
  shell lui passe aussi `SSL_CERT_FILE` comme magasin d'autorités, s'il est
  posé.

## Le cœur

- `list_apps` ajoute deux champs : `web` (l'adresse du site, ou `null`) et
  `icon` (`hubio://app/<id>/icon.svg` si l'app fournit un `icon.svg`, ou
  `null`), que la page Apps affiche.
- `install_component` accepte une app Web sans fichier d'entrée. Une app
  installée est de provenance **externe** et n'a aucun droit avant
  l'approbation, comme toute app installée.
- Description d'un droit pour l'approbation : « ouvrir des pages de
  youtube.com et de ses sous-domaines (Web) ».

## Démo

`scripts/demo.sh` copie les exemples dans `~/Downloads/apps-web/` du dossier
de démo et les installe une fois (`install_component`). Approuve ensuite les
droits de l'app depuis l'accueil, puis ouvre-la.

## Ce qui marche, ce qui ne marche pas (Servo 0.8)

| | Pages | Vidéo, musique |
|---|---|---|
| YouTube | à essayer | non : pas de MSE dans Servo, pas de GStreamer dans notre build |
| Twitch | à essayer | non : pas de MSE |
| Spotify | à essayer | non : exige les DRM (EME, Widevine), absents de Servo |

- **MSE** (Media Source Extensions) : absent de Servo 0.8 (pas d'interface
  `MediaSource`). Un projet financé par NLnet (NGI0 Commons, depuis juin 2026)
  doit en apporter une première version.
- **EME** (DRM) : absent de Servo, et rien d'annoncé. Spotify, Netflix,
  Deezer, etc. ne joueront pas.
- **GStreamer** : Hubio compile Servo sans la fonction `media-gstreamer`, donc
  sans aucun décodage audio ou vidéo, même un simple MP4. L'activer demande
  les bibliothèques GStreamer de la machine.

## Limites

- Toutes les WebViews partagent le même profil Servo (cookies, stockage),
  comme les onglets d'un navigateur ; les origines restent séparées par le
  Web.
- Les processus de contenu de Servo n'ont pas de bac à sable (décision 17) :
  une faille de Servo exploitée par un site tourne avec le compte du shell.
  C'est la limite la plus sérieuse d'une app Web, à lever avant d'en livrer.
- Une règle « refuser » de l'utilisateur ne s'applique pas encore aux droits
  `web` (seulement aux outils des apps).
- Les domaines d'un site changent : un domaine manquant se voit dans le
  journal du shell (« chargement refusé »), et se corrige par une nouvelle
  version de l'app.
