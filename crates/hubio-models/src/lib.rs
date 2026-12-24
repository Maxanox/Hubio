//! Fournisseurs de modèles de langage, et le démon `hubio-modeld`.
//!
//! `hubio-modeld` est le **seul** processus de Hubio qui détient des clés
//! d'API et un accès réseau vers des modèles. Le cœur (`hubiod`, sans
//! réseau) lui envoie des [`ChatRequest`] sur une socket Unix ; il choisit
//! le modèle pour le palier et le lieu demandés, traduit vers le format du
//! fournisseur, et rend une [`ChatReply`]. Il ne connaît ni les agents ni
//! les tâches, et n'accepte qu'un pair : le compte du cœur.
//!
//! - [`ModelProvider`] : le trait d'un fournisseur ;
//! - [`openai::OpenAiCompatible`] : `/v1/chat/completions`, pour
//!   `llama-server` (sur socket Unix ou TCP) et tout point d'accès
//!   compatible ;
//! - [`claude::Claude`] : Claude, par son SDK officiel ;
//! - [`responses::OpenAiResponses`] : OpenAI, `/v1/responses` ;
//! - [`scripted::Scripted`] : un fournisseur simulé, réponses écrites à
//!   l'avance en TOML, pour les tests (aucun modèle, aucun réseau) ;
//! - [`Router`] : la configuration (`/etc/hubio/models.toml`), le
//!   fournisseur dans le nuage choisi dans les Réglages ([`cloud`]), et le
//!   choix du fournisseur pour un appel ;
//! - [`server`] : la boucle du démon.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use serde::Deserialize;

pub use hubio_protocol::model::{
    ChatReply, ChatRequest, CloudKey, CloudModel, CloudProvider, CloudStatus, CloudUpdate,
    ContextLimits, CustomEndpoint, Location, Message, ModelError, ModelInfo, Part, Role,
    StopReason, Tier, ToolDef, Usage,
};

pub mod claude;
pub mod cloud;
pub mod http;
pub mod openai;
pub mod price;
pub mod responses;
pub mod scripted;
pub mod server;
mod sse;

/// Says what a tool's picture is, where it can only go as a message of the
/// user.
pub(crate) const PICTURE_NOTE: &str =
    "[From Hubio, not the user: the picture the last tool result speaks of.]";

/// Une future qui ne dépend pas d'un exécuteur précis.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Where the pieces of a reply go while the model writes it.
pub type Deltas = tokio::sync::mpsc::UnboundedSender<String>;

/// Un fournisseur de modèles.
pub trait ModelProvider: Send + Sync {
    fn id(&self) -> &str;
    /// Les modèles servis : nom, lieu, paliers, fenêtre, prix, outils.
    fn models(&self) -> &[ModelInfo];
    /// Un appel complet. Le flux du fournisseur, s'il y en a un, reste à
    /// l'intérieur : le cœur reçoit une réponse entière.
    fn chat<'a>(&'a self, request: &'a ChatRequest)
    -> BoxFuture<'a, Result<ChatReply, ModelError>>;
    /// The same call, its text sent to `deltas` as the model writes it. A
    /// provider that can't stream just answers at the end.
    fn chat_stream<'a>(
        &'a self,
        request: &'a ChatRequest,
        _deltas: Deltas,
    ) -> BoxFuture<'a, Result<ChatReply, ModelError>> {
        self.chat(request)
    }
    /// Estimation avant envoi. `None` : on retombe sur caractères / 3.
    fn count_tokens(&self, _request: &ChatRequest) -> Option<u64> {
        None
    }
}

/// Coût estimé d'un appel, en millionièmes d'euro.
pub fn cost(info: &ModelInfo, usage: &Usage) -> u64 {
    let part = |tokens: u64, price: u64| tokens.saturating_mul(price) / 1_000_000;
    part(usage.input_tokens, info.price_in)
        .saturating_add(part(usage.output_tokens, info.price_out))
}

/// Un fournisseur de la configuration.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderConfig {
    /// Nom libre, pour les journaux.
    pub id: String,
    /// `openai` (compatible OpenAI), `mistral` (compatible OpenAI, avec les
    /// écarts de Mistral) ou `scripted` (simulé).
    pub kind: String,
    /// `openai` : `unix:/run/hubio-llama/llama.sock`, `http://hôte:port` ou
    /// `https://hôte`.
    #[serde(default)]
    pub endpoint: String,
    /// `openai` : nom du modèle envoyé au fournisseur.
    #[serde(default)]
    pub model: String,
    /// `openai` : nom du fichier, dans `$CREDENTIALS_DIRECTORY`, qui contient
    /// la clé d'API. Jamais la clé elle-même.
    #[serde(default)]
    pub key_credential: Option<String>,
    /// `scripted` : le fichier des réponses.
    #[serde(default)]
    pub script: Option<PathBuf>,
    #[serde(default = "default_tiers")]
    pub tiers: Vec<Tier>,
    #[serde(default)]
    pub location: Location,
    #[serde(default)]
    pub context_window: u64,
    /// Seuil de compaction en tokens (0 = défaut : 75 % de la fenêtre).
    #[serde(default)]
    pub compact_at: u64,
    #[serde(default = "yes")]
    pub tools: bool,
    #[serde(default)]
    pub price_in: u64,
    #[serde(default)]
    pub price_out: u64,
}

fn default_tiers() -> Vec<Tier> {
    vec![Tier::Small, Tier::Default, Tier::Large]
}

fn yes() -> bool {
    true
}

impl ProviderConfig {
    pub fn info(&self) -> ModelInfo {
        ModelInfo {
            id: if self.model.is_empty() {
                self.id.clone()
            } else {
                self.model.clone()
            },
            provider: self.id.clone(),
            tiers: self.tiers.clone(),
            location: self.location,
            context_window: self.context_window,
            compact_at: self.compact_at,
            tools: self.tools,
            price_in: self.price_in,
            price_out: self.price_out,
        }
    }
}

/// Le fichier `/etc/hubio/models.toml`.
///
/// ```toml
/// [[provider]]
/// id = "llama"
/// kind = "openai"
/// endpoint = "unix:/run/hubio-llama/llama.sock"
/// model = "default"
/// tiers = ["small", "default"]
/// location = "local"
/// ```
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default, rename = "provider")]
    pub providers: Vec<ProviderConfig>,
}

impl Config {
    pub fn from_path(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("{} : {e}", path.display()))?;
        Ok(toml::from_str(&text)?)
    }
}

/// Lit une clé dans les identifiants systemd (`$CREDENTIALS_DIRECTORY`).
fn credential(name: &str) -> anyhow::Result<String> {
    let dir = std::env::var_os("CREDENTIALS_DIRECTORY")
        .ok_or_else(|| anyhow::anyhow!("key {name} requested, but no CREDENTIALS_DIRECTORY"))?;
    anyhow::ensure!(
        !name.contains('/') && !name.starts_with('.'),
        "invalid credential name: {name}"
    );
    Ok(std::fs::read_to_string(Path::new(&dir).join(name))?
        .trim()
        .to_owned())
}

/// Un fournisseur partagé.
pub type Provider = Arc<dyn ModelProvider>;

/// Les fournisseurs configurés, le fournisseur dans le nuage des Réglages,
/// et le choix pour (palier, lieu).
pub struct Router {
    providers: Vec<Provider>,
    /// Le fournisseur dans le nuage choisi dans les Réglages, s'il est
    /// complet. Passe devant ceux de la configuration pour le nuage.
    cloud: std::sync::RwLock<Option<Provider>>,
    /// Où le réglage est enregistré (`hubio-modeld --state`). Sans lui, le
    /// réglage ne peut pas changer.
    store: Option<cloud::Store>,
    /// Un seul changement de réglage à la fois (fichiers et mémoire).
    setting: std::sync::Mutex<()>,
}

impl Router {
    pub fn new(providers: Vec<Provider>) -> Self {
        Self {
            providers,
            cloud: std::sync::RwLock::new(None),
            store: None,
            setting: std::sync::Mutex::new(()),
        }
    }

    pub fn from_config(config: &Config) -> anyhow::Result<Self> {
        let mut providers: Vec<Provider> = Vec::new();
        for p in &config.providers {
            match p.kind.as_str() {
                "openai" | "mistral" => {
                    let key = p.key_credential.as_deref().map(credential).transpose()?;
                    let mut provider = openai::OpenAiCompatible::new(p.info(), &p.endpoint, key)?;
                    if p.kind == "mistral" {
                        provider = provider.with_flavor(openai::Flavor::Mistral);
                    }
                    providers.push(Arc::new(provider));
                }
                "scripted" => {
                    let script = p
                        .script
                        .as_ref()
                        .ok_or_else(|| anyhow::anyhow!("provider {}: `script` missing", p.id))?;
                    providers.push(Arc::new(scripted::Scripted::from_path(p.info(), script)?));
                }
                other => anyhow::bail!("provider {}: unknown type “{other}”", p.id),
            }
        }
        Ok(Self::new(providers))
    }

    /// Branche le dossier d'état et charge le réglage enregistré. Un réglage
    /// illisible est signalé et ignoré : modeld doit démarrer quand même.
    pub fn with_store(mut self, store: cloud::Store) -> Self {
        match Self::load(&store) {
            Ok(provider) => *self.cloud.get_mut().unwrap_or_else(|e| e.into_inner()) = provider,
            Err(e) => eprintln!("hubio-modeld: cloud setting ignored: {e}"),
        }
        self.store = Some(store);
        self
    }

    fn load(store: &cloud::Store) -> anyhow::Result<Option<Provider>> {
        let choice = store.choice()?;
        let key = store.key(&choice.provider)?;
        cloud::provider(&choice, key.as_deref())
    }

    fn cloud_provider(&self) -> Option<Provider> {
        self.cloud.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Tous les fournisseurs, celui des Réglages en premier.
    fn all(&self) -> Vec<Provider> {
        self.cloud_provider()
            .into_iter()
            .chain(self.providers.iter().cloned())
            .collect()
    }

    pub fn models(&self) -> Vec<ModelInfo> {
        self.all()
            .iter()
            .flat_map(|p| p.models().to_vec())
            .collect()
    }

    /// Le premier fournisseur qui sert ce palier à ce lieu ; à défaut, le
    /// premier qui sert ce lieu. Jamais un autre lieu : c'est le cœur qui
    /// décide si un contenu peut sortir.
    pub fn pick(&self, tier: Tier, location: Location) -> Option<(Provider, ModelInfo)> {
        let candidates: Vec<(Provider, ModelInfo)> = self
            .all()
            .into_iter()
            .flat_map(|p| {
                p.models()
                    .iter()
                    .filter(|m| m.location == location)
                    .map(|m| (p.clone(), m.clone()))
                    .collect::<Vec<_>>()
            })
            .collect();
        let at_tier = candidates.iter().position(|(_, m)| m.tiers.contains(&tier));
        candidates.into_iter().nth(at_tier.unwrap_or(0))
    }

    /// Le fournisseur d'un appel, toujours au lieu demandé. Sans modèle
    /// dans le nuage (pas de fournisseur ou pas de clé), un appel « nuage »
    /// échoue avec une raison lisible au lieu d'être servi en local sans le
    /// dire : l'utilisateur a choisi le nuage, et dans la démo le modèle
    /// local est le modèle simulé, qui répondait alors à la place de Gemini.
    fn serve(&self, tier: Tier, location: Location) -> Option<(Provider, ModelInfo)> {
        self.pick(tier, location)
    }

    /// Un appel : choix du fournisseur, appel, coût.
    pub async fn chat(&self, request: &ChatRequest) -> Result<ChatReply, ModelError> {
        self.answer(request, None).await
    }

    /// Like [`Self::chat`], the text going to `deltas` as it is written.
    pub async fn chat_stream(
        &self,
        request: &ChatRequest,
        deltas: Deltas,
    ) -> Result<ChatReply, ModelError> {
        self.answer(request, Some(deltas)).await
    }

    async fn answer(
        &self,
        request: &ChatRequest,
        deltas: Option<Deltas>,
    ) -> Result<ChatReply, ModelError> {
        let (provider, info) = self.serve(request.tier, request.location).ok_or_else(|| {
            ModelError::before_send(match request.location {
                Location::Cloud => {
                    "no cloud model: pick a provider and give its key in Settings › Cloud provider"
                        .to_owned()
                }
                Location::Local => "no local model set up".to_owned(),
            })
        })?;
        let timeout = std::time::Duration::from_millis(request.timeout_ms.into());
        let call = match deltas {
            Some(deltas) => provider.chat_stream(request, deltas),
            None => provider.chat(request),
        };
        let mut reply = match tokio::time::timeout(timeout, call).await {
            Ok(result) => result?,
            Err(_) => {
                return Err(ModelError {
                    retryable: true,
                    detail: format!("timed out ({} ms)", request.timeout_ms),
                    sent: true,
                    // The provider may well bill it: count the most it can
                    // cost, or the daily limit would never see it.
                    usage: Some(Usage {
                        input_tokens: request.estimated_input(),
                        output_tokens: 0,
                        cost_micro: cost(
                            &info,
                            &Usage {
                                input_tokens: request.estimated_input(),
                                output_tokens: request.max_output_tokens.into(),
                                cost_micro: 0,
                            },
                        ),
                    }),
                    context_exceeded: false,
                    quota: false,
                    fallback: false,
                });
            }
        };
        // A provider that knows better (cache discounts, amount stated in the
        // reply) has already filled it in.
        if reply.usage.cost_micro == 0 {
            reply.usage.cost_micro = cost(&info, &reply.usage);
        }
        reply.location = info.location;
        reply.context = ContextLimits {
            window: info.context_window,
            compact_at: info.compact_at,
        };
        Ok(reply)
    }

    pub fn count(&self, request: &ChatRequest) -> u64 {
        self.serve(request.tier, request.location)
            .and_then(|(p, _)| p.count_tokens(request))
            .unwrap_or_else(|| request.estimated_input())
    }

    /// Le réglage du nuage, sans la clé.
    pub fn cloud_status(&self) -> anyhow::Result<CloudStatus> {
        let (choice, key) = match &self.store {
            Some(store) => {
                let choice = store.choice()?;
                let key = store.key(&choice.provider)?;
                (choice, key)
            }
            None => Default::default(),
        };
        let providers: Vec<CloudProvider> =
            cloud::catalog().into_iter().map(|e| e.provider).collect();
        let mut keys = Vec::new();
        if let Some(store) = &self.store {
            for p in &providers {
                if let Some(key) = store.key(&p.id)? {
                    keys.push(CloudKey {
                        provider: p.id.clone(),
                        hint: cloud::hint(&key),
                    });
                }
            }
        }
        Ok(CloudStatus {
            ready: self.cloud_provider().is_some(),
            keys,
            endpoint: choice.endpoint,
            provider: choice.provider,
            model: choice.model,
            key_set: key.is_some(),
            key_hint: key.as_deref().map(cloud::hint),
            providers,
            configured: self
                .providers
                .iter()
                .flat_map(|p| p.models().iter())
                .filter(|m| m.location == Location::Cloud)
                .map(|m| format!("{} ({})", m.id, m.provider))
                .collect(),
        })
    }

    /// Change le réglage du nuage. Vérifie tout avant d'écrire quoi que ce
    /// soit, puis remplace le fournisseur pour les appels suivants.
    pub fn set_cloud(&self, update: &CloudUpdate) -> anyhow::Result<CloudStatus> {
        let _one_at_a_time = self.setting.lock().unwrap_or_else(|e| e.into_inner());
        let store = self.store.as_ref().ok_or_else(|| {
            anyhow::anyhow!("hubio-modeld has no state folder (--state): cannot change settings")
        })?;
        let before = store.choice()?;
        // Forgetting the key of a provider that isn't in use changes nothing
        // else.
        if update.forget_key && update.api_key.is_none() && update.provider != before.provider {
            store.forget_key(&update.provider)?;
            return self.cloud_status();
        }
        let endpoint = match &update.endpoint {
            Some(e) => Some(cloud::check_endpoint(e)?),
            None => before.endpoint.clone(),
        };
        let choice = if update.provider.is_empty() {
            cloud::Choice {
                endpoint,
                ..Default::default()
            }
        } else {
            let entry = cloud::catalog()
                .into_iter()
                .find(|e| e.provider.id == update.provider)
                .ok_or_else(|| anyhow::anyhow!("unknown provider: {}", update.provider))?;
            let model = if update.model.is_empty() {
                entry.provider.default_model.clone()
            } else {
                update.model.clone()
            };
            cloud::check_model(&model)?;
            cloud::Choice {
                provider: update.provider.clone(),
                model,
                endpoint,
            }
        };
        let key = update
            .api_key
            .as_ref()
            .map(|k| cloud::check_key(&k.0).map(str::to_owned))
            .transpose()?;
        anyhow::ensure!(
            !(update.forget_key && key.is_some()),
            "new key and forgetting the key at the same time"
        );
        // A key belongs to the service it was given for: it doesn't follow a
        // change of address.
        let moved = match (&before.endpoint, &choice.endpoint) {
            (Some(old), Some(new)) => cloud::origin(&old.url) != cloud::origin(&new.url),
            (None, Some(_)) => true,
            _ => false,
        };
        // Construire le fournisseur d'abord : rien n'est écrit s'il échoue.
        let effective_key = match (&key, update.forget_key) {
            (Some(k), _) => Some(k.clone()),
            (None, true) => None,
            (None, false) if moved && choice.provider == cloud::CUSTOM => None,
            (None, false) => store.key(&choice.provider)?,
        };
        let provider = cloud::provider(&choice, effective_key.as_deref())?;
        // La clé d'abord : si l'écriture du choix échoue ensuite, l'ancien
        // choix reste valable.
        if moved {
            store.forget_key(cloud::CUSTOM)?;
        }
        if let Some(k) = &key {
            anyhow::ensure!(!choice.provider.is_empty(), "a key without a provider");
            store.save_key(&choice.provider, k)?;
        } else if update.forget_key {
            store.forget_key(&choice.provider)?;
        }
        store.save_choice(&choice)?;
        *self.cloud.write().unwrap_or_else(|e| e.into_inner()) = provider;
        self.cloud_status()
    }

    /// Un tout petit appel au modèle dans le nuage, pour vérifier la clé et
    /// le modèle. Rend le modèle qui a répondu.
    pub async fn test_cloud(&self) -> Result<serde_json::Value, ModelError> {
        let request = ChatRequest {
            call: "test-cloud".into(),
            tier: Tier::Default,
            location: Location::Cloud,
            messages: vec![Message::text(Role::User, "Reply only: ok")],
            tools: vec![],
            max_output_tokens: 8,
            timeout_ms: 20_000,
            pictures: vec![],
        };
        // Le fournisseur dans le nuage lui-même, jamais le repli local : un
        // test qui réussit doit dire que le nuage répond.
        let (provider, _) = self.pick(Tier::Default, Location::Cloud).ok_or_else(|| {
            ModelError::before_send("no cloud model: pick a provider and give its key")
        })?;
        let reply = tokio::time::timeout(
            std::time::Duration::from_millis(request.timeout_ms.into()),
            provider.chat(&request),
        )
        .await
        .map_err(|_| ModelError::before_send("timed out (20 s)"))??;
        Ok(serde_json::json!({
            "model": reply.model,
            "text": reply.message.joined_text(),
            "tokens": reply.usage.total(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_parses_and_routes_by_tier_and_location() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("s.toml");
        std::fs::write(&script, "[[reply]]\ntext = \"ok\"\n").unwrap();
        let config: Config = toml::from_str(&format!(
            r#"
            [[provider]]
            id = "petit"
            kind = "scripted"
            script = "{s}"
            tiers = ["small"]

            [[provider]]
            id = "moyen"
            kind = "scripted"
            script = "{s}"
            tiers = ["default", "large"]
            "#,
            s = script.display()
        ))
        .unwrap();
        let router = Router::from_config(&config).unwrap();
        assert_eq!(
            router
                .pick(Tier::Small, Location::Local)
                .unwrap()
                .1
                .provider,
            "petit"
        );
        assert_eq!(
            router
                .pick(Tier::Large, Location::Local)
                .unwrap()
                .1
                .provider,
            "moyen"
        );
        // Jamais un autre lieu, même un appel « nuage » sans aucun modèle
        // dans le nuage : il échoue en le disant, sans repli local.
        assert!(router.pick(Tier::Default, Location::Cloud).is_none());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let request = ChatRequest {
            call: "c".into(),
            tier: Tier::Default,
            location: Location::Cloud,
            messages: vec![Message::text(Role::User, "x")],
            tools: vec![],
            max_output_tokens: 8,
            timeout_ms: 1000,
            pictures: vec![],
        };
        let error = rt.block_on(router.chat(&request)).unwrap_err();
        assert!(error.detail.contains("no cloud model"), "{}", error.detail);
        assert!(!error.sent);
        assert!(rt.block_on(router.test_cloud()).is_err());
    }

    #[test]
    fn cost_uses_prices_per_million() {
        let info = ModelInfo {
            id: "m".into(),
            provider: "p".into(),
            tiers: vec![],
            location: Location::Cloud,
            context_window: 0,
            compact_at: 0,
            tools: true,
            price_in: 3_000_000,
            price_out: 15_000_000,
        };
        let usage = Usage {
            input_tokens: 1000,
            output_tokens: 100,
            cost_micro: 0,
        };
        assert_eq!(cost(&info, &usage), 3000 + 1500);
    }
}
