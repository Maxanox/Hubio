# Les mises à jour de Hubio

Le système entier est une image bootc. Un Hubio installé suit une image
publiée : bootc télécharge la nouvelle à côté de l'ancienne, sans toucher au
système en marche, et bascule au redémarrage. `bootc rollback` revient à
l'image d'avant.

## Les images publiées

`ghcr.io/maxanox/hubio`, construite, démarrée dans QEMU, signée et publiée
par la CI (`.github/workflows/os.yml`) :

| Nom | Contenu |
|---|---|
| `:20261223.42` | une version, datée ; elle ne change plus |
| `:dev` | la dernière version de `main` qui a démarré dans QEMU |
| `:stable` | une version choisie à la main : la même image, sans recompiler |

Rendre une version stable : Actions › « Image système » › Run workflow, avec
la version dans `promote`.

## Sans Steam

L'image publiée ne contient pas Steam. La licence livrée avec le paquet
(l'accord d'abonné, partie 2.G) interdit de copier et de distribuer le client
sans accord écrit de Valve. Un ancien texte de Valve (2013) l'autorisait pour
Linux et le paquet de RPM Fusion s'y réfère encore, mais ce texte n'est plus
dans le paquet. gamescope, les pilotes et les règles des manettes restent.

Une image faite chez soi (`os/build.sh`) garde Steam : elle n'est distribuée
à personne. Attention, `bootc upgrade` la remplace par l'image publiée, sans
Steam. À faire : installer Steam à la demande, téléchargé chez l'utilisateur.

## La signature

La clé privée est le secret GitHub `HUBIO_SIGNING_KEY` (EC P-256, PEM) ; sa
moitié publique est dans l'image
(`os/files/usr/share/hubio/image-signing.pub`). `/etc/containers/policy.json`
refuse toute image `ghcr.io/maxanox/hubio` qui n'est pas signée par elle, pour
podman comme pour bootc. Chaque nom a sa propre signature : une image signée
pour `:dev` est refusée sous `:stable`.

`os/publish.sh` relit chaque image publiée avec cette même politique, et
échoue si un Hubio installé la refuserait. Sans le secret, ou sans la clé
publique dans le dépôt, la CI construit et démarre l'image mais ne publie rien.

Pas de signature « sans clé » (Fulcio) : la politique de containers ne sait
vérifier qu'une identité par adresse e-mail, pas celle d'un workflow GitHub.

Changer de clé : publier d'abord une image qui accepte l'ancienne et la
nouvelle (`keyPaths`), attendre que les machines l'aient, puis signer avec la
nouvelle.

## Settings › Updates

La page montre la version en marche, la suivante et la précédente, avec
« Check now », « Download », « Restart… » (qui demande confirmation) et
« Go back ». « On its own » règle ce que Hubio fait seul :

| Choix | Ce que Hubio fait |
|---|---|
| Off | rien sans qu'on le demande |
| Tell me (par défaut) | regarde une fois par jour et le montre sur la page |
| Download | regarde une fois par jour et télécharge ; appliqué au redémarrage suivant |

« Go back » ramène « Download » à « Tell me », sinon la version quittée
reviendrait d'elle-même.

Le cœur n'a ni réseau ni privilèges. Il relaie à `hubio-updaterd`
(`crates/hubio-updater`, méthode `updates` du cœur, réservée à l'utilisateur,
chaque action auditée) :

- service root, qui ne sert que le compte `hubiod` (SO_PEERCRED) ;
- liste fermée d'actions, sans nom d'image ni option : on installe ce que le
  système suit déjà, et bootc vérifie la signature ;
- bootc tourne dans une unité transitoire (`hubio-bootc.service`), une seule à
  la fois et deux heures au plus ; le service lui-même n'a ni réseau ni écriture sur le système.

Sans ce service (la démo), la page dit que ce Hubio ne se met pas à jour
lui-même et renvoie à `cargo dev update`.

## À la main

```sh
bootc status            # l'image en marche et celle qu'on suit
bootc upgrade           # télécharge ; appliqué au prochain redémarrage
bootc rollback          # l'image d'avant, au prochain redémarrage
bootc switch ghcr.io/maxanox/hubio:stable   # changer de canal
runuser -u hubiod -- hubio-updaterd --ask '{"action":"get"}'   # ce que voit la page
```

Hubio ne redémarre jamais tout seul : l'image de base de Fedora active un
minuteur (`bootc-fetch-apply-updates.timer`) qui le ferait, il est masqué.

Un disque fait par `os/build.sh` suit `:dev` : `bootc upgrade` y remplace la
version locale par l'image publiée.

## Vérifié par la CI

Sur chaque pull request, `os/ci-update.sh` installe l'image, refuse une image
signée par une autre clé, passe à l'image publiée, redémarre, vérifie que les
données sont là, puis revient à la version d'avant, par le même service que la
page.

## Limites

- Une nouvelle version ne se voit que sur la page : pas de notification.
- La page ne change pas de canal (`stable` est encore vide).
- Chaque version a son propre `/etc` : revenir en arrière rend les réglages
  système d'avant (réseaux Wi-Fi, mots de passe changés depuis).
- `bootc rollback` ne ramène pas `/var`, donc pas les données de Hubio. Une
  migration à sens unique (comme Notes → Docs) n'est pas défaite. Une copie de
  l'état avant mise à jour est à faire.
- Pas encore de retour en arrière automatique quand le cœur ou l'interface ne
  démarre pas (greenboot, prévu).
- La signature dit qui a fait l'image, pas qu'elle est la plus récente.
- Les couches Fedora sont refaites à chaque construction : une mise à jour
  retélécharge presque toute l'image.
