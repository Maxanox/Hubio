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
//! - [`scripted::Scripted`] : un fournisseur simulé, réponses écrites à
//!   l'avance en TOML, pour les tests (aucun modèle, aucun réseau) ;
//! - [`Router`] : la configuration (`/etc/hubio/models.toml`) et le choix du
//!   fournisseur ;
//! - [`server`] : la boucle du démon.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use serde::Deserialize;

pub use hubio_protocol::model::{
    ChatReply, ChatRequest, Location, Message, ModelError, ModelInfo, Part, Role, StopReason, Tier,
    ToolDef, Usage,
};

pub mod openai;
pub mod scripted;
pub mod server;

/// Une future qui ne dépend pas d'un exécuteur précis.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Un fournisseur de modèles.
pub trait ModelProvider: Send + Sync {
    fn id(&self) -> &str;
    /// Les modèles servis : nom, lieu, paliers, fenêtre, prix, outils.
    fn models(&self) -> &[ModelInfo];
    /// Un appel complet. Le flux du fournisseur, s'il y en a un, reste à
    /// l'intérieur : le cœur reçoit une réponse entière.
    fn chat<'a>(&'a self, request: &'a ChatRequest)
    -> BoxFuture<'a, Result<ChatReply, ModelError>>;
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
    /// `openai` (compatible OpenAI) ou `scripted` (simulé).
    pub kind: String,
    /// `openai` : `unix:/run/hubio-llama/llama.sock` ou `http://hôte:port`.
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
        .ok_or_else(|| anyhow::anyhow!("clé {name} demandée, mais pas de CREDENTIALS_DIRECTORY"))?;
    anyhow::ensure!(
        !name.contains('/') && !name.starts_with('.'),
        "nom d'identifiant invalide : {name}"
    );
    Ok(std::fs::read_to_string(Path::new(&dir).join(name))?
        .trim()
        .to_owned())
}

/// Les fournisseurs configurés, et le choix pour (palier, lieu).
pub struct Router {
    providers: Vec<Arc<dyn ModelProvider>>,
}

impl Router {
    pub fn new(providers: Vec<Arc<dyn ModelProvider>>) -> Self {
        Self { providers }
    }

    pub fn from_config(config: &Config) -> anyhow::Result<Self> {
        let mut providers: Vec<Arc<dyn ModelProvider>> = Vec::new();
        for p in &config.providers {
            match p.kind.as_str() {
                "openai" => {
                    let key = p.key_credential.as_deref().map(credential).transpose()?;
                    providers.push(Arc::new(openai::OpenAiCompatible::new(
                        p.info(),
                        &p.endpoint,
                        key,
                    )?));
                }
                "scripted" => {
                    let script = p.script.as_ref().ok_or_else(|| {
                        anyhow::anyhow!("fournisseur {} : `script` manquant", p.id)
                    })?;
                    providers.push(Arc::new(scripted::Scripted::from_path(p.info(), script)?));
                }
                other => anyhow::bail!("fournisseur {} : type inconnu « {other} »", p.id),
            }
        }
        Ok(Self::new(providers))
    }

    pub fn models(&self) -> Vec<ModelInfo> {
        self.providers
            .iter()
            .flat_map(|p| p.models().iter().cloned())
            .collect()
    }

    /// Le premier fournisseur qui sert ce palier à ce lieu ; à défaut, le
    /// premier qui sert ce lieu. Jamais un autre lieu : c'est le cœur qui
    /// décide si un contenu peut sortir.
    pub fn pick(
        &self,
        tier: Tier,
        location: Location,
    ) -> Option<(&Arc<dyn ModelProvider>, &ModelInfo)> {
        let at_location = || {
            self.providers.iter().flat_map(|p| {
                p.models()
                    .iter()
                    .filter(move |m| m.location == location)
                    .map(move |m| (p, m))
            })
        };
        at_location()
            .find(|(_, m)| m.tiers.contains(&tier))
            .or_else(|| at_location().next())
    }

    /// Un appel : choix du fournisseur, appel, coût.
    pub async fn chat(&self, request: &ChatRequest) -> Result<ChatReply, ModelError> {
        let (provider, info) = self.pick(request.tier, request.location).ok_or_else(|| {
            ModelError::before_send(format!(
                "aucun modèle {} configuré",
                request.location.as_str()
            ))
        })?;
        let timeout = std::time::Duration::from_millis(request.timeout_ms.into());
        let mut reply = match tokio::time::timeout(timeout, provider.chat(request)).await {
            Ok(result) => result?,
            Err(_) => {
                return Err(ModelError {
                    retryable: true,
                    detail: format!("délai dépassé ({} ms)", request.timeout_ms),
                    sent: true,
                    usage: None,
                });
            }
        };
        reply.usage.cost_micro = cost(info, &reply.usage);
        reply.location = info.location;
        Ok(reply)
    }

    pub fn count(&self, request: &ChatRequest) -> u64 {
        self.pick(request.tier, request.location)
            .and_then(|(p, _)| p.count_tokens(request))
            .unwrap_or_else(|| request.estimated_input())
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
        // Jamais un autre lieu.
        assert!(router.pick(Tier::Default, Location::Cloud).is_none());
    }

    #[test]
    fn cost_uses_prices_per_million() {
        let info = ModelInfo {
            id: "m".into(),
            provider: "p".into(),
            tiers: vec![],
            location: Location::Cloud,
            context_window: 0,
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
