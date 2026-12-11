# Réglages de Hubio

La page Réglages (`ui/src/routes/settings`, roue crantée dans la barre de
l'accueil) change les paramètres de Hubio. Elle ne parle qu'au cœur, comme
toute l'interface ; le cœur garde ce qui le concerne et relaie le reste à
`hubio-modeld`.

## Interface

| Réglage | Qui le garde | Où |
|---|---|---|
| Réduire les animations (`interface.reduce_motion`) | le cœur | `<state>/settings.json` |

Le cœur ne fait que garder ce réglage (il n'est pas audité : il ne change
aucun droit) ; c'est l'interface qui l'applique, voir
[mouvement.md](mouvement.md).

## Modèles

| Réglage | Qui le garde | Où |
|---|---|---|
| Préférence : sur cette machine ou dans le nuage (`prefer`) | le cœur | `<state>/settings.json` (`/var/lib/hubio` dans l'image) |
| Un modèle local est installé (`local`) | le cœur | idem |
| Fournisseur dans le nuage et modèle | `hubio-modeld` | `/var/lib/hubio-modeld/cloud.toml` |
| Clé d'API | `hubio-modeld` seul | `/var/lib/hubio-modeld/cloud-key`, 0600, compte `hubio-modeld` |

- `settings.json` passe devant `[models]` de `policy.toml` : c'est le dernier
  choix de l'utilisateur.
- Choisir le nuage vaut accord pour `model:cloud:invoke` (les agents du
  système la déclarent, ainsi que le gabarit des nouveaux agents ; un agent
  de l'utilisateur créé avant doit l'ajouter à ses droits). Les étiquettes s'appliquent toujours ensuite : une
  tâche `private` (qui a lu `~`) reste en local. Voir `docs/etiquettes.md`.
- La clé va de la page au cœur (`set_settings`), qui la passe à
  `hubio-modeld` sans la garder : ni mémoire, ni journal, ni audit (l'audit
  note `cloud_settings_changed` avec `key: new | forgotten | unchanged`). Le
  type `ApiKey` masque sa valeur dans tout `Debug`. `hubio-modeld` ne la rend
  jamais : la page n'en voit que les 4 derniers caractères (`key_hint`).
- Si le nuage n'est pas permis pour une tâche (tâche non fiable : le nuage
  passe en « demander ») ou qu'aucun fournisseur n'est prêt, l'appel est
  servi par le modèle local quand il y en a un : rester sur la machine est
  toujours permis.
- Le pont du shell ne connaît que des URL (`hubio://core/…?params=`) : la
  clé y passe, dans le processus du shell seulement ; la page efface ensuite
  la trace Resource Timing. À remplacer par un corps de requête quand le
  moteur le permettra.
- Une clé ne part qu'en HTTPS (rustls, racines de Mozilla embarquées) ; une
  clé vers un `http://` qui n'est pas la machine elle-même est refusée.
- « Tester la clé » fait un appel de 8 tokens au plus (`test_cloud`, audité).

Méthodes du cœur (interface `user`) : `get_settings`, `set_settings`
(`models` et/ou `cloud`, ce qui est absent ne change pas), `test_cloud`.
Méthodes de `hubio-modeld` (compte `hubiod` seulement) : `get_cloud`,
`set_cloud`, `test_cloud`. Les appels à `hubio-modeld` se font verrou du cœur
relâché (`Step::RunSettings`).

## Mistral, offre gratuite

Le seul fournisseur du catalogue pour l'instant (`crates/hubio-models/src/cloud.rs`),
joint sur `https://api.mistral.ai` au format OpenAI, avec ses deux écarts :
identifiants d'appels d'outil de 9 caractères alphanumériques (les autres
sont hachés, toujours de la même façon) et nom de l'outil sur chaque
résultat.

Modèles proposés : `mistral-small-latest` (Mistral Small 4, recommandé pour
les appels d'outils), `ministral-8b-latest`, `ministral-3b-latest`,
`mistral-medium-latest`.

Obtenir une clé gratuite (vérifié en décembre 2026) :

1. Créer un compte sur <https://console.mistral.ai> ; un nouveau compte est
   en mode gratuit (« Free »), sans carte bancaire. Mistral peut demander
   une vérification par SMS.
2. **Admin › Privacy** : désactiver l'usage des données pour améliorer les
   modèles (sur l'offre gratuite, Mistral peut s'en servir sinon).
3. **API Keys › Create new key** : nom, expiration, puis copier la clé
   (affichée une seule fois).
4. Dans Hubio : Réglages › Modèles, fournisseur Mistral AI, coller la clé,
   Enregistrer, puis « Tester la clé ». Choisir « Dans le nuage » pour que
   les agents s'en servent.

Limites : Mistral ne publie plus les chiffres du mode gratuit (débit par
seconde, tokens par minute, tokens par mois) ; ils sont dans **Admin › API ›
Limits**. Au-delà, l'API répond 429 et la boucle de l'agent réessaie.

## Démo

`scripts/demo.sh` lance `hubio-modeld --state /tmp/hubio-demo/modeld` : le
réglage du nuage et la clé sont gardés d'une démo à l'autre.
