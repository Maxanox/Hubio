//! Le fournisseur dans le nuage choisi par l'utilisateur (page Réglages).
//!
//! L'utilisateur choisit un fournisseur du [`catalog`], un modèle, et donne
//! sa clé d'API. La clé va de l'interface à `hubio-modeld` en passant par le
//! cœur, qui ne la garde pas ; `hubio-modeld` l'écrit dans son propre
//! dossier d'état (`--state`, `/var/lib/hubio-modeld` dans l'image : compte
//! `hubio-modeld`, droits 0700, fichier 0600) et ne la rend jamais : le
//! cœur et l'interface n'en voient que les 4 derniers caractères.
//!
//! Fichiers du dossier d'état :
//!
//! - `cloud.toml` : `provider` et `model`, et l'adresse du fournisseur
//!   « custom » (`[endpoint]`) ;
//! - `cloud-key.<fournisseur>` : la clé de ce fournisseur, seule. Une clé
//!   ne part jamais chez un autre fournisseur que le sien. (`cloud-key`, sans
//!   suffixe, est l'ancien nom de la clé Mistral, relu tel quel.)
//!
//! Ce réglage s'ajoute aux fournisseurs de `/etc/hubio/models.toml` et passe
//! devant eux pour le lieu `cloud`. Qu'un appel aille dans le nuage ou non,
//! c'est toujours le cœur qui le décide (étiquettes, préférence, droits).

use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::claude::{Claude, Tuning};
use crate::http::Endpoint;
use crate::openai::{Flavor, OpenAiCompatible};
use crate::price::Price;
use crate::responses::OpenAiResponses;
use crate::{CloudModel, CloudProvider, CustomEndpoint, Location, ModelInfo, Provider, Tier};

/// The provider whose address the user gives.
pub const CUSTOM: &str = "custom";

/// How to talk to a provider.
#[derive(Debug, Clone, Copy)]
pub enum Api {
    /// The OpenAI chat completions format.
    Chat {
        endpoint: &'static str,
        path: &'static str,
        flavor: Flavor,
    },
    /// Claude's Messages API.
    Claude,
    /// OpenAI's Responses API.
    Responses,
    /// The OpenAI chat completions format, at [`CustomEndpoint::url`].
    Custom,
}

/// Window and price of a model. The window is what Hubio uses of it, often
/// less than the model accepts: a long conversation is summarized earlier,
/// which costs less.
#[derive(Debug, Clone, Copy)]
pub struct Spec {
    pub id: &'static str,
    pub window: u64,
    pub price: Price,
    /// Claude only.
    pub tuning: Option<Tuning>,
}

const fn spec(id: &'static str, window: u64, input: u64, output: u64) -> Spec {
    Spec {
        id,
        window,
        price: Price::flat(input, output),
        tuning: None,
    }
}

/// `spec`, with prices in hundredths of a dollar per million tokens. Writing
/// to the cache costs 1.25 times the input at both Anthropic and OpenAI.
const fn cached(id: &'static str, window: u64, input: u64, output: u64, cache_read: u64) -> Spec {
    Spec {
        id,
        window,
        price: Price {
            input: input * 10_000,
            output: output * 10_000,
            cache_read: cache_read * 10_000,
            cache_write: input * 12_500,
        },
        tuning: None,
    }
}

const fn claude(spec: Spec, effort: &'static str, fallback: bool) -> Spec {
    Spec {
        tuning: Some(Tuning { effort, fallback }),
        ..spec
    }
}

/// Un fournisseur du catalogue, avec ce qu'il faut pour le joindre.
pub struct Entry {
    pub provider: CloudProvider,
    pub api: Api,
    /// What Hubio knows of each model.
    pub specs: &'static [Spec],
    /// La fenêtre d'un modèle hors catalogue (« Autre… »).
    pub default_window: u64,
}

/// Les fournisseurs dans le nuage que Hubio sait joindre.
pub fn catalog() -> Vec<Entry> {
    let model = |id: &str, name: &str, note: &str| CloudModel {
        id: id.into(),
        name: name.into(),
        note: note.into(),
    };
    vec![
        Entry {
            provider: CloudProvider {
                id: "gemini".into(),
                name: "Google Gemini".into(),
                key_url: "https://aistudio.google.com/apikey".into(),
                note: "Free with no credit card (Google AI Studio), with per-minute and per-day \
                       limits shown in AI Studio. In the European Union, Google applies the \
                       paid tier terms: your requests are not used to train its models."
                    .into(),
                models: vec![
                    model(
                        "gemini-3.5-flash-lite",
                        "Gemini 3.5 Flash-Lite",
                        "Recommended: free up to about 500 requests a day, can call tools.",
                    ),
                    model(
                        "gemini-3.8-flash",
                        "Gemini 3.8 Flash",
                        "Smarter, but only 20 free requests a day: a few messages to Hubio.",
                    ),
                    model(
                        "gemini-3.1-flash-lite",
                        "Gemini 3.1 Flash-Lite",
                        "Older and lighter, same free limits as 3.5 Flash-Lite.",
                    ),
                ],
                // Un message à Hubio fait 3 à 6 appels : les 20 requêtes par
                // jour de l'offre gratuite de 3.8 Flash partent en quelques
                // messages (essai du 2026-12-13).
                default_model: "gemini-3.5-flash-lite".into(),
                custom: false,
            },
            api: Api::Chat {
                endpoint: "https://generativelanguage.googleapis.com",
                path: "/v1beta/openai/chat/completions",
                flavor: Flavor::Gemini,
            },
            default_window: 128_000,
            // Fenêtre volontairement réduite : le résumé arrive plus tôt et
            // ménage le quota gratuit (tokens par minute).
            specs: const {
                &[
                    spec("gemini-3.5-flash-lite", 128_000, 0, 0),
                    spec("gemini-3.8-flash", 128_000, 0, 0),
                    spec("gemini-3.1-flash-lite", 128_000, 0, 0),
                ]
            },
        },
        Entry {
            provider: CloudProvider {
                id: "groq".into(),
                name: "Groq".into(),
                key_url: "https://console.groq.com/keys".into(),
                note: "Free with no credit card, very fast, but tight: 30 requests per \
                       minute, 1,000 per day and 8,000 tokens per minute. Good for short \
                       exchanges; a long task may have to wait a minute between two turns."
                    .into(),
                models: vec![
                    model(
                        "openai/gpt-oss-120b",
                        "GPT-OSS 120B",
                        "Recommended on Groq: good at calling tools.",
                    ),
                    model(
                        "qwen/qwen3.8-27b",
                        "Qwen 3.8 27B",
                        "Smaller, same free limits.",
                    ),
                ],
                default_model: "openai/gpt-oss-120b".into(),
                custom: false,
            },
            api: Api::Chat {
                endpoint: "https://api.groq.com",
                path: "/openai/v1/chat/completions",
                flavor: Flavor::OpenAi,
            },
            default_window: 8_000,
            // 8 000 tokens par minute en gratuit : une requête plus grosse
            // échouerait, la fenêtre s'aligne dessus.
            specs: const {
                &[
                    spec("openai/gpt-oss-120b", 8_000, 0, 0),
                    spec("qwen/qwen3.8-27b", 8_000, 0, 0),
                ]
            },
        },
        Entry {
            provider: CloudProvider {
                id: "mistral".into(),
                name: "Mistral AI".into(),
                key_url: "https://console.mistral.ai/api-keys".into(),
                note: "Paid: Mistral's free mode no longer gives API access (error \
                       402). You need to turn on pay-as-you-go (prepaid credits) in \
                       Admin › Billing."
                    .into(),
                models: vec![
                    model(
                        "mistral-small-latest",
                        "Mistral Small 4",
                        "Reliable at calling tools, fast, cheap.",
                    ),
                    model(
                        "ministral-8b-latest",
                        "Ministral 3 8B",
                        "Lighter and faster, a little less reliable on long tasks.",
                    ),
                    model(
                        "ministral-3b-latest",
                        "Ministral 3 3B",
                        "The lightest: for simple answers.",
                    ),
                    model(
                        "mistral-medium-latest",
                        "Mistral Medium 3.5",
                        "More capable, more expensive.",
                    ),
                ],
                default_model: "mistral-small-latest".into(),
                custom: false,
            },
            api: Api::Chat {
                endpoint: "https://api.mistral.ai",
                path: crate::openai::DEFAULT_PATH,
                flavor: Flavor::Mistral,
            },
            default_window: 32_000,
            specs: const {
                &[
                    spec("mistral-small-latest", 128_000, 140_000, 560_000),
                    spec("ministral-8b-latest", 128_000, 140_000, 140_000),
                    spec("ministral-3b-latest", 128_000, 95_000, 95_000),
                    spec("mistral-medium-latest", 128_000, 380_000, 1_900_000),
                ]
            },
        },
        Entry {
            provider: CloudProvider {
                id: "anthropic".into(),
                name: "Anthropic (Claude)".into(),
                key_url: "https://platform.claude.com/settings/keys".into(),
                note: "Paid, billed to your Anthropic account: a Claude subscription doesn't \
                       cover the API. Anthropic keeps requests to Opus 5.6 for 30 days."
                    .into(),
                models: vec![
                    model(
                        "claude-opus-5-6",
                        "Claude Opus 5.6",
                        "Recommended: strong at long work with tools. $4 in, $20 out per \
                         million tokens.",
                    ),
                    model(
                        "claude-sonnet-5-6",
                        "Claude Sonnet 5.6",
                        "Half the price of Opus. $2 in, $10 out.",
                    ),
                    model(
                        "claude-haiku-5-5",
                        "Claude Haiku 5.5",
                        "Fast and very cheap. $0.10 in, $0.50 out.",
                    ),
                    model(
                        "claude-fable-5-2",
                        "Claude Fable 5.2",
                        "The most capable, slower and more expensive. $8 in, $40 out.",
                    ),
                ],
                default_model: "claude-opus-5-6".into(),
                custom: false,
            },
            api: Api::Claude,
            default_window: 128_000,
            specs: const {
                &[
                    claude(
                        cached("claude-opus-5-6", 200_000, 400, 2_000, 20),
                        "medium",
                        true,
                    ),
                    claude(
                        cached("claude-sonnet-5-6", 200_000, 200, 1_000, 10),
                        "medium",
                        true,
                    ),
                    // Above 100K tokens of input, Haiku costs 5 times more.
                    claude(
                        cached("claude-haiku-5-5", 100_000, 10, 50, 1),
                        "medium",
                        false,
                    ),
                    claude(
                        cached("claude-fable-5-2", 200_000, 800, 4_000, 20),
                        "high",
                        true,
                    ),
                ]
            },
        },
        Entry {
            provider: CloudProvider {
                id: "openai".into(),
                name: "OpenAI".into(),
                key_url: "https://platform.openai.com/api-keys".into(),
                note: "Paid, billed to your OpenAI account: a ChatGPT subscription doesn't cover \
                       the API. Hubio asks OpenAI not to store the conversations."
                    .into(),
                models: vec![
                    model(
                        "gpt-6.2-sol",
                        "GPT-6.2 Sol",
                        "Recommended: good balance. $2 in, $10 out per million tokens.",
                    ),
                    model(
                        "gpt-6.3-astra",
                        "GPT-6.3 Astra",
                        "The most capable, more expensive. $8 in, $40 out.",
                    ),
                    model("gpt-6.1-terra", "GPT-6.1 Terra", "Cheaper. $1 in, $5 out."),
                    model(
                        "gpt-6-luna",
                        "GPT-6 Luna",
                        "Fast and very cheap. $0.10 in, $0.50 out.",
                    ),
                ],
                default_model: "gpt-6.2-sol".into(),
                custom: false,
            },
            api: Api::Responses,
            default_window: 128_000,
            specs: const {
                &[
                    cached("gpt-6.2-sol", 200_000, 200, 1_000, 10),
                    cached("gpt-6.3-astra", 200_000, 800, 4_000, 40),
                    cached("gpt-6.1-terra", 200_000, 100, 500, 5),
                    cached("gpt-6-luna", 200_000, 10, 50, 1),
                ]
            },
        },
        Entry {
            provider: CloudProvider {
                id: "openrouter".into(),
                name: "OpenRouter".into(),
                key_url: "https://openrouter.ai/settings/keys".into(),
                note:
                    "One key for hundreds of models, paid with prepaid credits. Your requests go \
                       through OpenRouter, then to the company that runs the model."
                        .into(),
                models: vec![
                    model(
                        "openrouter/auto",
                        "Auto",
                        "OpenRouter picks a model for each request; the price follows.",
                    ),
                    model(
                        "anthropic/claude-sonnet-5.6",
                        "Claude Sonnet 5.6",
                        "For any other model, choose Other and copy its name from openrouter.ai/models.",
                    ),
                ],
                default_model: "openrouter/auto".into(),
                custom: false,
            },
            api: Api::Chat {
                endpoint: "https://openrouter.ai",
                path: "/api/v1/chat/completions",
                flavor: Flavor::OpenRouter,
            },
            default_window: 128_000,
            // The replies say what they cost: no price to keep here.
            specs: &[],
        },
        Entry {
            provider: CloudProvider {
                id: CUSTOM.into(),
                name: "Other (OpenAI-compatible)".into(),
                key_url: String::new(),
                note: "Any service or server that speaks the OpenAI chat completions format: \
                       DeepSeek, Together, LiteLLM, vLLM, Ollama… Hubio treats it as a cloud \
                       provider, even on your own machine: private tasks follow the same rules."
                    .into(),
                models: vec![],
                default_model: String::new(),
                custom: true,
            },
            api: Api::Custom,
            default_window: 32_000,
            specs: &[],
        },
    ]
}

/// Le réglage enregistré (`cloud.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Choice {
    pub provider: String,
    pub model: String,
    /// The address of the custom provider, kept when another is in use.
    /// It has its own file: the previous version of Hubio must still read
    /// `cloud.toml` after a rollback.
    #[serde(skip)]
    pub endpoint: Option<CustomEndpoint>,
}

/// Le dossier d'état de `hubio-modeld`.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

const CHOICE: &str = "cloud.toml";
const ENDPOINT: &str = "cloud-endpoint.toml";
/// L'ancien nom de la clé, quand Mistral était le seul fournisseur.
const LEGACY_KEY: &str = "cloud-key";
const LEGACY_PROVIDER: &str = "mistral";

impl Store {
    /// Ouvre (et crée au besoin) le dossier, en 0700.
    pub fn open(dir: impl Into<PathBuf>) -> anyhow::Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        Ok(Self { dir })
    }

    pub fn choice(&self) -> anyhow::Result<Choice> {
        let read = |name: &str| match std::fs::read_to_string(self.dir.join(name)) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        };
        let mut choice: Choice = toml::from_str(&read(CHOICE)?.unwrap_or_default())?;
        choice.endpoint = read(ENDPOINT)?.map(|t| toml::from_str(&t)).transpose()?;
        Ok(choice)
    }

    fn key_path(&self, provider: &str) -> anyhow::Result<PathBuf> {
        anyhow::ensure!(
            !provider.is_empty()
                && provider
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "invalid provider: {provider}"
        );
        Ok(self.dir.join(format!("{LEGACY_KEY}.{provider}")))
    }

    /// La clé de ce fournisseur, et seulement la sienne.
    pub fn key(&self, provider: &str) -> anyhow::Result<Option<String>> {
        if provider.is_empty() {
            return Ok(None);
        }
        let mut paths = vec![self.key_path(provider)?];
        if provider == LEGACY_PROVIDER {
            paths.push(self.dir.join(LEGACY_KEY));
        }
        for path in paths {
            match std::fs::read_to_string(&path) {
                Ok(text) => return Ok(Some(text.trim().to_owned()).filter(|k| !k.is_empty())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(None)
    }

    pub fn save_choice(&self, choice: &Choice) -> anyhow::Result<()> {
        if let Some(endpoint) = &choice.endpoint {
            let text = toml::to_string(endpoint)?;
            write_private(&self.dir.join(ENDPOINT), text.as_bytes())?;
        }
        write_private(&self.dir.join(CHOICE), toml::to_string(choice)?.as_bytes())
    }

    pub fn save_key(&self, provider: &str, key: &str) -> anyhow::Result<()> {
        write_private(&self.key_path(provider)?, key.as_bytes())?;
        if provider == LEGACY_PROVIDER {
            remove(&self.dir.join(LEGACY_KEY))?;
        }
        Ok(())
    }

    pub fn forget_key(&self, provider: &str) -> anyhow::Result<()> {
        remove(&self.key_path(provider)?)?;
        if provider == LEGACY_PROVIDER {
            remove(&self.dir.join(LEGACY_KEY))?;
        }
        Ok(())
    }
}

fn remove(path: &Path) -> anyhow::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Écrit un fichier lisible par son seul propriétaire, d'un coup : fichier
/// temporaire créé en 0600, synchronisé, puis renommé.
fn write_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let _ = std::fs::remove_file(&tmp);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)?;
    // Le renommage lui-même, durable.
    if let Some(dir) = path.parent() {
        std::fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// Vérifie une clé saisie : ni vide, ni espaces, ni caractères de contrôle
/// (elle part dans un en-tête HTTP).
pub fn check_key(key: &str) -> anyhow::Result<&str> {
    let key = key.trim();
    anyhow::ensure!(!key.is_empty(), "empty API key");
    anyhow::ensure!(key.len() <= 512, "API key too long");
    anyhow::ensure!(
        key.bytes().all(|b| b.is_ascii_graphic()),
        "invalid API key: only visible ASCII characters, no spaces"
    );
    Ok(key)
}

/// Les 4 derniers caractères, pour reconnaître une clé sans la montrer. A
/// short key (`1234`, `ollama`) would be shown whole: nothing of it then.
pub fn hint(key: &str) -> String {
    if key.chars().count() < 12 {
        return "…".into();
    }
    let tail: String = key
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("…{tail}")
}

/// Splits an address after its host.
fn split_path(url: &str) -> (&str, &str) {
    let host = url.find("://").map_or(0, |i| i + 3);
    let end = url[host..].find('/').map_or(url.len(), |i| host + i);
    url.split_at(end)
}

/// The scheme, host and port of an address: what a key is given for. The
/// default port is the same service as no port.
pub fn origin(url: &str) -> String {
    let origin = split_path(url).0.to_ascii_lowercase();
    let default = if origin.starts_with("https:") {
        ":443"
    } else {
        ":80"
    };
    match origin.strip_suffix(default) {
        Some(short) => short.to_owned(),
        None => origin,
    }
}

/// Splits a custom address into where to connect and the path of the
/// completions.
fn custom_target(url: &str) -> anyhow::Result<(String, String)> {
    let path = split_path(url).1.trim_end_matches('/');
    let path = if path.is_empty() {
        crate::openai::DEFAULT_PATH.to_owned()
    } else if path.ends_with("/chat/completions") {
        path.to_owned()
    } else {
        format!("{path}/chat/completions")
    };
    Ok((origin(url), path))
}

/// The price of a provider's model. One typed by hand counts at the highest
/// price known there: the daily limit may stop too early, never too late.
pub(crate) fn price_of(provider: &str, model: &str) -> Price {
    let specs = catalog()
        .into_iter()
        .find(|e| e.provider.id == provider)
        .map_or(&[][..], |e| e.specs);
    match specs.iter().find(|s| s.id == model) {
        Some(known) => known.price,
        None => specs.iter().fold(Price::default(), |p, s| p.max(s.price)),
    }
}

/// Checks an address given by the user. HTTPS only, or this machine: the
/// conversations go there, with or without a key.
pub fn check_endpoint(endpoint: &CustomEndpoint) -> anyhow::Result<CustomEndpoint> {
    let url = endpoint.url.trim().trim_end_matches('/');
    anyhow::ensure!(!url.is_empty(), "give the address of the service");
    anyhow::ensure!(
        url.len() <= 300
            && url.bytes().all(|b| b.is_ascii_graphic())
            && !url.contains(['?', '#', '@', '\\']),
        "invalid address: only https://host/path, without a user name or parameters"
    );
    let (origin, _) = custom_target(url)?;
    anyhow::ensure!(
        !origin.starts_with("unix:") && Endpoint::parse(&origin)?.is_private_channel(),
        "the address must start with https:// (http:// only for this machine)"
    );
    anyhow::ensure!(
        endpoint.context_window == 0 || (4_000..=10_000_000).contains(&endpoint.context_window),
        "invalid context window: give it in tokens, for example 128000"
    );
    anyhow::ensure!(
        endpoint.price_in.max(endpoint.price_out) <= 1_000_000_000,
        "invalid price: give it per million tokens"
    );
    Ok(CustomEndpoint {
        url: url.to_owned(),
        ..endpoint.clone()
    })
}

/// Le fournisseur pour ce réglage, s'il est complet (fournisseur connu,
/// modèle, clé ; pour une adresse donnée par l'utilisateur, la clé est
/// facultative).
pub fn provider(choice: &Choice, key: Option<&str>) -> anyhow::Result<Option<Provider>> {
    if choice.provider.is_empty() {
        return Ok(None);
    }
    let entry = catalog()
        .into_iter()
        .find(|e| e.provider.id == choice.provider)
        .ok_or_else(|| anyhow::anyhow!("unknown provider: {}", choice.provider))?;
    if key.is_none() && !entry.provider.custom {
        return Ok(None);
    }
    let known = entry.specs.iter().find(|s| s.id == choice.model);
    let mut window = known.map_or(entry.default_window, |s| s.window);
    let mut price = price_of(&choice.provider, &choice.model);
    if entry.provider.custom {
        let endpoint = choice
            .endpoint
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("give the address of the service"))?;
        price = Price::flat(endpoint.price_in, endpoint.price_out);
        if endpoint.context_window > 0 {
            window = endpoint.context_window;
        }
    }
    let info = ModelInfo {
        id: choice.model.clone(),
        provider: entry.provider.id.clone(),
        tiers: vec![Tier::Small, Tier::Default, Tier::Large],
        location: Location::Cloud,
        context_window: window,
        compact_at: 0,
        tools: true,
        price_in: price.input,
        price_out: price.output,
    };
    let key = key.map(str::to_owned);
    Ok(Some(match entry.api {
        Api::Chat {
            endpoint,
            path,
            flavor,
        } => Arc::new(
            OpenAiCompatible::new(info, endpoint, key)?
                .with_flavor(flavor)
                .with_path(path)?,
        ),
        Api::Claude => Arc::new(Claude::new(
            info,
            crate::claude::ENDPOINT,
            &key.unwrap_or_default(),
            known.and_then(|s| s.tuning),
            price,
        )?),
        Api::Responses => Arc::new(OpenAiResponses::new(
            info,
            crate::responses::ENDPOINT,
            &key.unwrap_or_default(),
            price,
        )?),
        Api::Custom => {
            let url = choice.endpoint.as_ref().map_or("", |e| e.url.as_str());
            let (origin, path) = custom_target(url)?;
            Arc::new(OpenAiCompatible::new(info, &origin, key)?.with_path(&path)?)
        }
    }))
}

/// Un nom de modèle acceptable : ce que le fournisseur attend, rien qui
/// sorte du JSON.
pub fn check_model(model: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !model.is_empty()
            && model.len() <= 100
            && model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:/@~+".contains(&b)),
        "invalid model name: “{model}”"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_is_stored_private_and_never_shown() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("state")).unwrap();
        assert_eq!(store.key("gemini").unwrap(), None);
        store.save_key("gemini", "sk-abcdef1234").unwrap();
        let mode = std::fs::metadata(dir.path().join("state").join("cloud-key.gemini"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let dmode = std::fs::metadata(dir.path().join("state"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(dmode & 0o777, 0o700);
        assert_eq!(
            store.key("gemini").unwrap().as_deref(),
            Some("sk-abcdef1234")
        );
        // Jamais la clé d'un autre fournisseur.
        assert_eq!(store.key("groq").unwrap(), None);
        assert!(store.key("../x").is_err());
        assert_eq!(hint("sk-abcdef1234"), "…1234");
        assert_eq!(hint("ollama"), "…");
        store.forget_key("gemini").unwrap();
        store.forget_key("gemini").unwrap();
        assert_eq!(store.key("gemini").unwrap(), None);
        // L'ancienne clé (Mistral seul) est relue pour Mistral seulement.
        std::fs::write(dir.path().join("state").join("cloud-key"), "old").unwrap();
        assert_eq!(store.key("mistral").unwrap().as_deref(), Some("old"));
        assert_eq!(store.key("gemini").unwrap(), None);
    }

    #[test]
    fn the_address_has_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let choice = Choice {
            provider: "groq".into(),
            model: "m".into(),
            endpoint: Some(CustomEndpoint {
                url: "https://h/v1".into(),
                ..Default::default()
            }),
        };
        store.save_choice(&choice).unwrap();
        assert_eq!(store.choice().unwrap(), choice);
        // The previous version refuses any other field.
        let text = std::fs::read_to_string(dir.path().join(CHOICE)).unwrap();
        assert_eq!(text, "provider = \"groq\"\nmodel = \"m\"\n");
    }

    #[test]
    fn keys_and_models_are_checked() {
        assert_eq!(check_key("  abc  ").unwrap(), "abc");
        assert!(check_key("").is_err());
        assert!(check_key("a b").is_err());
        assert!(check_key("a\r\nX-Evil: 1").is_err());
        assert!(check_model("mistral-small-latest").is_ok());
        assert!(check_model("x\"y").is_err());
    }

    #[test]
    fn incomplete_choice_gives_no_provider() {
        let choice = Choice {
            provider: "mistral".into(),
            model: "mistral-small-latest".into(),
            ..Default::default()
        };
        assert!(provider(&choice, None).unwrap().is_none());
        let p = provider(&choice, Some("k")).unwrap().unwrap();
        assert_eq!(p.models()[0].location, Location::Cloud);
        assert_eq!(p.models()[0].provider, "mistral");
        assert!(
            provider(
                &Choice {
                    provider: "inconnu".into(),
                    model: "m".into(),
                    ..Default::default()
                },
                Some("k")
            )
            .is_err()
        );
    }

    #[test]
    fn custom_addresses() {
        let at = |url: &str| CustomEndpoint {
            url: url.into(),
            ..Default::default()
        };
        for (url, origin, path) in [
            (
                "https://api.example.com",
                "https://api.example.com",
                "/v1/chat/completions",
            ),
            (
                "https://API.example.com/v1/",
                "https://api.example.com",
                "/v1/chat/completions",
            ),
            (
                "https://h:8443/a/b",
                "https://h:8443",
                "/a/b/chat/completions",
            ),
            (
                "http://127.0.0.1:11434/v1",
                "http://127.0.0.1:11434",
                "/v1/chat/completions",
            ),
            (
                "http://localhost/v1",
                "http://localhost",
                "/v1/chat/completions",
            ),
            (
                "https://[::1]:443/v1",
                "https://[::1]",
                "/v1/chat/completions",
            ),
            (
                "https://h/x/chat/completions",
                "https://h",
                "/x/chat/completions",
            ),
        ] {
            let checked = check_endpoint(&at(url)).unwrap();
            assert_eq!(
                custom_target(&checked.url).unwrap(),
                (origin.to_owned(), path.to_owned())
            );
        }
        for bad in [
            "",
            "example.com",
            "http://192.168.1.10:8080/v1",
            "https://user:pass@h/v1",
            "https://h/v1?key=1",
            "https://h\\@evil/v1",
            "unix:/run/x.sock",
            "https:///v1",
            "https://h:99999/v1",
            "https://h:/v1",
        ] {
            assert!(check_endpoint(&at(bad)).is_err(), "{bad}");
        }
        // No key needed: a server on this machine often has none.
        let choice = Choice {
            provider: CUSTOM.into(),
            model: "llama".into(),
            endpoint: Some(at("http://localhost:11434/v1")),
        };
        assert!(provider(&choice, None).unwrap().is_some());
        let nowhere = Choice {
            endpoint: None,
            ..choice
        };
        assert!(provider(&nowhere, None).is_err());
    }

    #[test]
    fn every_offered_model_is_known_and_counted() {
        for entry in catalog() {
            let p = &entry.provider;
            if p.custom {
                continue;
            }
            assert!(p.models.iter().any(|m| m.id == p.default_model), "{}", p.id);
            for m in &p.models {
                assert!(
                    entry.specs.is_empty() || entry.specs.iter().any(|s| s.id == m.id),
                    "{}",
                    m.id
                );
            }
            let choice = Choice {
                provider: p.id.clone(),
                model: "typed-by-hand".into(),
                ..Default::default()
            };
            let made = provider(&choice, Some("k")).unwrap().unwrap();
            let highest = entry.specs.iter().map(|s| s.price.output).max();
            assert_eq!(made.models()[0].price_out, highest.unwrap_or(0));
        }
    }
}
