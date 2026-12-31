# Réglages de Hubio

La page Réglages (`ui/src/routes/settings`, menu de l'heure en haut à
droite, « Go anywhere » ou le raccourci) change les paramètres de Hubio. Elle ne parle qu'au cœur, comme
toute l'interface ; le cœur garde ce qui le concerne et relaie le reste à
`hubio-modeld`.

## Interface

| Réglage | Qui le garde | Où |
|---|---|---|
| Réduire les animations (`interface.reduce_motion`) | le cœur | `<state>/settings.json` |

Le cœur ne fait que garder ce réglage (il n'est pas audité : il ne change
aucun droit) ; c'est l'interface qui l'applique, voir
[mouvement.md](mouvement.md).

## Sécurité

Settings › Safety : profils Strict / Balanced / Open et une case par cas
(confirmations des agents, où tourne le modèle, mémoire). Voir
[securite.md](securite.md). Méthodes `get_safety` / `set_safety`.

## Mises à jour

Settings › Updates : version en marche, nouvelle version, retour en arrière et
ce que Hubio fait seul (`off`, `check`, `download`). Gardé par
`hubio-updaterd`, pas par le cœur. Méthode `updates`. Voir
[mises-a-jour.md](mises-a-jour.md).

## Modèles

| Réglage | Qui le garde | Où |
|---|---|---|
| Préférence : sur cette machine ou dans le nuage (`prefer`) | le cœur | `<state>/settings.json` (`/var/lib/hubio` dans l'image) |
| Un modèle local est installé (`local`) | le cœur | idem |
| Fournisseur dans le nuage et modèle | `hubio-modeld` | `/var/lib/hubio-modeld/cloud.toml` |
| Clés d'API, une par fournisseur | `hubio-modeld` seul | `/var/lib/hubio-modeld/cloud-key.<fournisseur>`, 0600, compte `hubio-modeld` |
| Adresse, prix et fenêtre du fournisseur « Other » | `hubio-modeld` | `cloud-endpoint.toml` |

- `settings.json` passe devant `[models]` de `policy.toml` : c'est le dernier
  choix de l'utilisateur.
- Choisir le nuage vaut accord pour `model:cloud:invoke` (les agents du
  système la déclarent, ainsi que le gabarit des nouveaux agents ; un agent
  de l'utilisateur créé avant doit l'ajouter à ses droits). Les étiquettes s'appliquent toujours ensuite : une
  tâche `private` (qui a lu `~`) reste en local. Voir `docs/etiquettes.md`.
- La clé va de la page au cœur (`set_settings`), qui la passe à
  `hubio-modeld` sans la garder : ni mémoire, ni journal, ni audit (l'audit
  doc `cloud_settings_changed` avec `key: new | forgotten | unchanged`). Le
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

## Fournisseurs dans le nuage

Chacun apporte ses clés (BYOK, décision 68). Catalogue :
`crates/hubio-models/src/cloud.rs`. Chaque fournisseur a sa propre clé
(`cloud-key.<fournisseur>`, 0600), qui ne part jamais chez un autre ; Settings
montre celles qui sont enregistrées et permet d'en oublier une. Le menu « Modèle » propose aussi « Autre… »
pour saisir le nom exact d'un modèle hors catalogue.

| Fournisseur | Gratuit ? | Modèles proposés | Écarts au format OpenAI |
|---|---|---|---|
| Google Gemini (recommandé) | oui, sans carte bancaire ; dans l'UE, les requêtes ne servent pas à l'entraînement | `gemini-3.5-flash-lite` (par défaut, ~500 requêtes/jour gratuites), `gemini-3.8-flash` (20 requêtes/jour seulement : quelques messages), `gemini-3.1-flash-lite` | chemin `/v1beta/openai/chat/completions` ; signature de pensée de chaque appel d'outil (`extra_content.google.thought_signature`) gardée dans une partie opaque et renvoyée telle quelle, signature factice documentée pour un appel qu'il n'a pas produit ; `reasoning_effort: low` |
| Groq | oui, sans carte bancaire, mais 30 requêtes/min, 1 000/jour, 8 000 tokens/min | `openai/gpt-oss-120b`, `qwen/qwen3.8-27b` | chemin `/openai/v1/chat/completions` ; fenêtre réglée à 8 000 tokens (le plafond par minute) |
| Anthropic (Claude) | non | `claude-opus-5-6` (par défaut), `claude-sonnet-5-6`, `claude-haiku-5-5`, `claude-fable-5-2` | API Messages par le SDK Rust officiel, avec notre transport (`claude.rs`) ; blocs de réflexion renvoyés tels quels, cache du début de conversation, repli d'Anthropic (`fallbacks: "default"`) si un modèle décline |
| OpenAI | non | `gpt-6.2-sol` (par défaut), `gpt-6.3-astra`, `gpt-6.1-terra`, `gpt-6-luna` | API Responses (`responses.rs`) : les modèles actuels n'appellent pas d'outils par `/v1/chat/completions` ; `store: false`, raisonnement chiffré renvoyé au même modèle |
| OpenRouter | non (crédits prépayés) | `openrouter/auto`, `anthropic/claude-sonnet-5.6`, tout autre par « Other… » | chemin `/api/v1/chat/completions` ; coût exact lu dans chaque réponse (`usage.cost`) ; `reasoning_details` renvoyés |
| Other (OpenAI-compatible) | selon le service | nom saisi | adresse de base saisie, `/chat/completions` ajouté ; clé facultative |
| Mistral AI | non : le mode Free ne sert plus l'API (402 « You need a subscription »), il faut le paiement à l'usage | `mistral-small-latest`, `ministral-8b-latest`, `ministral-3b-latest`, `mistral-medium-latest` | identifiants d'appels d'outil de 9 caractères, nom de l'outil sur les résultats |

Gemini, Groq et Mistral vérifiés le 11 décembre 2026, les autres le 24 ; les
limites gratuites et les prix changent souvent.

**Coût et plafond par jour.** Le coût de chaque appel alimente « Cloud spend
per day » (Settings › Limits), remises du cache comprises. Un dollar compte
pour un euro : le plafond tombe un peu tôt, jamais trop tard. Un modèle saisi
à la main compte au prix le plus haut connu chez ce fournisseur. OpenRouter
donne le coût dans sa réponse. Pour « Other », c'est le prix saisi ; sans
prix, rien ne compte, et Settings le dit.

**Fenêtre.** Hubio n'utilise que 200 000 tokens des grands modèles (100 000
pour Haiku) : au-delà, les prix montent, et la conversation est résumée avant.

**« Other ».** HTTPS seulement, ou `http://` vers cette machine. La clé est
liée au serveur (schéma, nom, port) : changer d'adresse l'oublie. Le service
compte toujours comme « nuage », même sur cette machine : mêmes étiquettes,
mêmes accords pour une tâche privée.

### Obtenir une clé Gemini gratuite

1. Aller sur <https://aistudio.google.com/apikey> avec un compte Google.
2. « Create API key » (un projet Google Cloud est créé au besoin), copier la
   clé.
3. Dans Hubio : Réglages › Modèles, fournisseur Google Gemini, coller la
   clé, Enregistrer, puis « Tester la clé ». Choisir « Dans le nuage ».

Les limites du projet sont dans AI Studio (page Rate limit). Au-delà,
l'API répond 429 et la boucle de l'agent réessaie.

### Obtenir une clé Groq gratuite

<https://console.groq.com/keys> › « Create API Key », puis même chemin
dans Hubio.

## Démo

`scripts/demo.sh` lance `hubio-modeld --state ~/.local/state/hubio-demo/modeld` : le
réglage du nuage et la clé sont gardés d'une démo à l'autre, comme le modèle
choisi par `--model` (`cargo dev demo` sans `--model` reprend le précédent).
Avec un fournisseur dans le nuage, la démo pose `prefer = "cloud"` et
`local = false` : le modèle simulé, que `hubio-modeld` garde comme fournisseur
local, n'est jamais appelé. Sans clé ou sans droit au nuage, l'appel échoue et
l'erreur s'affiche ; plus aucun repli silencieux du nuage vers le local.

Derrière un proxy qui re-chiffre le HTTPS (machine de développement, conteneur
d'essai), `hubio-modeld` ajoute aux racines de Mozilla les autorités du
fichier nommé par `SSL_CERT_FILE`, s'il est posé. L'image ne le pose pas.
