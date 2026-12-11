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
//! - `cloud-key` : la clé seule.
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
    pub flavor: Flavor,
    /// Fenêtre et prix (millionièmes d'euro par million de tokens) de
    /// chaque modèle : approximatifs, pour le budget des tâches.
    pub specs: &'static [(&'static str, u64, u64, u64)],
}

/// Les fournisseurs dans le nuage que Hubio sait joindre.
pub fn catalog() -> Vec<Entry> {
    let model = |id: &str, name: &str, note: &str| CloudModel {
        id: id.into(),
        name: name.into(),
        note: note.into(),
    };
    vec![Entry {
        provider: CloudProvider {
            id: "mistral".into(),
            name: "Mistral AI".into(),
            key_url: "https://console.mistral.ai/api-keys".into(),
            note: "Offre gratuite (mode Free) : sans carte bancaire, avec un quota mensuel et \
                   des limites de débit modestes. Sur cette offre, Mistral peut se servir de \
                   tes requêtes pour entraîner ses modèles, sauf si tu le désactives dans \
                   Admin › Privacy. Les tâches privées restent sur ta machine dans tous les cas."
                .into(),
            models: vec![
                model(
                    "mistral-small-latest",
                    "Mistral Small 4",
                    "Recommandé : fiable pour appeler des outils, rapide, peu coûteux.",
                ),
                model(
                    "ministral-8b-latest",
                    "Ministral 3 8B",
                    "Plus léger et plus rapide, un peu moins sûr sur les tâches longues.",
                ),
                model(
                    "ministral-3b-latest",
                    "Ministral 3 3B",
                    "Le plus léger : pour des réponses simples.",
                ),
                model(
                    "mistral-medium-latest",
                    "Mistral Medium 3.5",
                    "Plus capable, mais épuise plus vite le quota gratuit.",
                ),
            ],
            default_model: "mistral-small-latest".into(),
        },
        endpoint: "https://api.mistral.ai",
        flavor: Flavor::Mistral,
        specs: &[
            ("mistral-small-latest", 128_000, 140_000, 560_000),
            ("ministral-8b-latest", 128_000, 140_000, 140_000),
            ("ministral-3b-latest", 128_000, 95_000, 95_000),
            ("mistral-medium-latest", 128_000, 380_000, 1_900_000),
        ],
    }]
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
const KEY: &str = "cloud-key";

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

    pub fn key(&self) -> anyhow::Result<Option<String>> {
        match std::fs::read_to_string(self.dir.join(KEY)) {
            Ok(text) => Ok(Some(text.trim().to_owned()).filter(|k| !k.is_empty())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save_choice(&self, choice: &Choice) -> anyhow::Result<()> {
        write_private(&self.dir.join(CHOICE), toml::to_string(choice)?.as_bytes())
    }

    pub fn save_key(&self, key: &str) -> anyhow::Result<()> {
        write_private(&self.dir.join(KEY), key.as_bytes())
    }

    pub fn forget_key(&self) -> anyhow::Result<()> {
        match std::fs::remove_file(self.dir.join(KEY)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

/// Écrit un fichier lisible par son seul propriétaire, d'un coup : fichier
/// temporaire créé en 0600, synchronisé, puis renommé.
fn write_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let tmp = path.with_extension("tmp");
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
    anyhow::ensure!(!key.is_empty(), "clé d'API vide");
    anyhow::ensure!(key.len() <= 512, "clé d'API trop longue");
    anyhow::ensure!(
        key.bytes().all(|b| b.is_ascii_graphic()),
        "clé d'API invalide : seulement des caractères ASCII visibles, sans espace"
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
        .ok_or_else(|| anyhow::anyhow!("fournisseur inconnu : {}", choice.provider))?;
    let (window, price_in, price_out) = entry
        .specs
        .iter()
        .find(|(id, ..)| *id == choice.model)
        .map(|&(_, w, i, o)| (w, i, o))
        .unwrap_or((32_000, 0, 0));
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
            .with_flavor(entry.flavor),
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
        "nom de modèle invalide : « {model} »"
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
        assert_eq!(store.key().unwrap(), None);
        store.save_key("sk-abcdef1234").unwrap();
        let mode = std::fs::metadata(dir.path().join("state").join(KEY))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let dmode = std::fs::metadata(dir.path().join("state"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(dmode & 0o777, 0o700);
        assert_eq!(store.key().unwrap().as_deref(), Some("sk-abcdef1234"));
        assert_eq!(hint("sk-abcdef1234"), "…1234");
        store.forget_key().unwrap();
        store.forget_key().unwrap();
        assert_eq!(store.key().unwrap(), None);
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
