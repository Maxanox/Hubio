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
//! - `cloud.toml` : `provider` et `model` ;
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

use serde::{Deserialize, Serialize};

use crate::openai::{Flavor, OpenAiCompatible};
use crate::{CloudModel, CloudProvider, Location, ModelInfo, Tier};

/// Un fournisseur du catalogue, avec ce qu'il faut pour le joindre.
pub struct Entry {
    pub provider: CloudProvider,
    pub endpoint: &'static str,
    /// Le chemin des complétions chez ce fournisseur.
    pub path: &'static str,
    pub flavor: Flavor,
    /// Fenêtre et prix (millionièmes d'euro par million de tokens) de
    /// chaque modèle : approximatifs, pour le budget des tâches.
    pub specs: &'static [(&'static str, u64, u64, u64)],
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
                       paid tier terms: your requests are not used to train its models. \
                       Private tasks stay on your machine in every case."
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
            },
            endpoint: "https://generativelanguage.googleapis.com",
            path: "/v1beta/openai/chat/completions",
            flavor: Flavor::Gemini,
            default_window: 128_000,
            // Fenêtre volontairement réduite : le résumé arrive plus tôt et
            // ménage le quota gratuit (tokens par minute).
            specs: &[
                ("gemini-3.5-flash-lite", 128_000, 0, 0),
                ("gemini-3.8-flash", 128_000, 0, 0),
                ("gemini-3.1-flash-lite", 128_000, 0, 0),
            ],
        },
        Entry {
            provider: CloudProvider {
                id: "groq".into(),
                name: "Groq".into(),
                key_url: "https://console.groq.com/keys".into(),
                note: "Free with no credit card, very fast, but tight: 30 requests per \
                       minute, 1,000 per day and 8,000 tokens per minute. Good for short \
                       exchanges; a long task may have to wait a minute between two turns. \
                       Private tasks stay on your machine in every case."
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
            },
            endpoint: "https://api.groq.com",
            path: "/openai/v1/chat/completions",
            flavor: Flavor::OpenAi,
            default_window: 8_000,
            // 8 000 tokens par minute en gratuit : une requête plus grosse
            // échouerait, la fenêtre s'aligne dessus.
            specs: &[
                ("openai/gpt-oss-120b", 8_000, 0, 0),
                ("qwen/qwen3.8-27b", 8_000, 0, 0),
            ],
        },
        Entry {
            provider: CloudProvider {
                id: "mistral".into(),
                name: "Mistral AI".into(),
                key_url: "https://console.mistral.ai/api-keys".into(),
                note: "Paid: Mistral's free mode no longer gives API access (error \
                       402). You need to turn on pay-as-you-go (prepaid credits) in \
                       Admin › Billing. Private tasks stay on your machine in every \
                       case."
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
            },
            endpoint: "https://api.mistral.ai",
            path: crate::openai::DEFAULT_PATH,
            flavor: Flavor::Mistral,
            default_window: 32_000,
            specs: &[
                ("mistral-small-latest", 128_000, 140_000, 560_000),
                ("ministral-8b-latest", 128_000, 140_000, 140_000),
                ("ministral-3b-latest", 128_000, 95_000, 95_000),
                ("mistral-medium-latest", 128_000, 380_000, 1_900_000),
            ],
        },
    ]
}

/// Le réglage enregistré (`cloud.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Choice {
    pub provider: String,
    pub model: String,
}

/// Le dossier d'état de `hubio-modeld`.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

const CHOICE: &str = "cloud.toml";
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
        match std::fs::read_to_string(self.dir.join(CHOICE)) {
            Ok(text) => Ok(toml::from_str(&text)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Choice::default()),
            Err(e) => Err(e.into()),
        }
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

/// Les 4 derniers caractères, pour reconnaître une clé sans la montrer.
pub fn hint(key: &str) -> String {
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

/// Le fournisseur pour ce réglage, s'il est complet (fournisseur connu,
/// modèle, clé).
pub fn provider(choice: &Choice, key: Option<&str>) -> anyhow::Result<Option<OpenAiCompatible>> {
    if choice.provider.is_empty() {
        return Ok(None);
    }
    let Some(key) = key else { return Ok(None) };
    let entry = catalog()
        .into_iter()
        .find(|e| e.provider.id == choice.provider)
        .ok_or_else(|| anyhow::anyhow!("unknown provider: {}", choice.provider))?;
    let (window, price_in, price_out) = entry
        .specs
        .iter()
        .find(|(id, ..)| *id == choice.model)
        .map(|&(_, w, i, o)| (w, i, o))
        .unwrap_or((entry.default_window, 0, 0));
    let info = ModelInfo {
        id: choice.model.clone(),
        provider: entry.provider.id.clone(),
        tiers: vec![Tier::Small, Tier::Default, Tier::Large],
        location: Location::Cloud,
        context_window: window,
        compact_at: 0,
        tools: true,
        price_in,
        price_out,
    };
    Ok(Some(
        OpenAiCompatible::new(info, entry.endpoint, Some(key.to_owned()))?
            .with_flavor(entry.flavor)
            .with_path(entry.path)?,
    ))
}

/// Un nom de modèle acceptable : ce que le fournisseur attend, rien qui
/// sorte du JSON.
pub fn check_model(model: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !model.is_empty()
            && model.len() <= 100
            && model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:/".contains(&b)),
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
        store.forget_key("gemini").unwrap();
        store.forget_key("gemini").unwrap();
        assert_eq!(store.key("gemini").unwrap(), None);
        // L'ancienne clé (Mistral seul) est relue pour Mistral seulement.
        std::fs::write(dir.path().join("state").join("cloud-key"), "old").unwrap();
        assert_eq!(store.key("mistral").unwrap().as_deref(), Some("old"));
        assert_eq!(store.key("gemini").unwrap(), None);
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
        };
        assert!(provider(&choice, None).unwrap().is_none());
        let p = provider(&choice, Some("k")).unwrap().unwrap();
        use crate::ModelProvider;
        assert_eq!(p.models()[0].location, Location::Cloud);
        assert_eq!(p.models()[0].provider, "mistral");
        assert!(
            provider(
                &Choice {
                    provider: "inconnu".into(),
                    model: "m".into()
                },
                Some("k")
            )
            .is_err()
        );
    }
}
