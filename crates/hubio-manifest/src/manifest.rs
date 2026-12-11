use std::fmt;
use std::path::Path;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::Capability;

/// Identifiant d'un composant, en notation DNS inversée : `org.hubio.file-sorter`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ComponentId(String);

impl ComponentId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ComponentId {
    type Err = ManifestError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let labels: Vec<&str> = s.split('.').collect();
        let label_ok = |l: &&str| {
            !l.is_empty()
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !l.starts_with('-')
                && !l.ends_with('-')
        };
        if labels.len() < 2 || !labels.iter().all(label_ok) {
            return Err(ManifestError::BadId(s.to_owned()));
        }
        Ok(Self(s.to_owned()))
    }
}

impl TryFrom<String> for ComponentId {
    type Error = ManifestError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<ComponentId> for String {
    fn from(id: ComponentId) -> String {
        id.0
    }
}

impl fmt::Display for ComponentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Les trois sortes de composants. L'orchestrateur est un agent qui détient
/// `task:*:delegate`, pas une sorte à part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    App,
    Agent,
    Service,
}

/// Contenu d'un fichier `hubio.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Version du format de ce fichier. Absente : 1. Un cœur qui ne connaît
    /// pas le format le dit clairement, au lieu de buter sur un champ
    /// inconnu (les paquets du registre, avec `[bundle]`, viendront en 2).
    #[serde(default = "default_format", skip_serializing_if = "is_default_format")]
    pub format: u32,
    pub id: ComponentId,
    pub name: String,
    pub version: semver::Version,
    pub kind: Kind,
    /// Point d'entrée, relatif au dossier du composant (une page HTML pour une
    /// app, un exécutable pour un agent ou un service). Une app Web a pour
    /// entrée l'adresse `https://` de son site (voir le module `web`).
    pub entry: String,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    /// Ce que le composant offre aux autres, par exemple `task:sort-files`.
    #[serde(default)]
    pub provides: Vec<String>,
    /// Agent déclaratif seulement (amendement de la décision 4) : comment
    /// faire tourner la boucle. Ne donne aucun droit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentSection>,
    /// App seulement : elle sait aussi servir de vue dans un hub. Sans cette
    /// table, l'app s'ouvre seule, avec sa portée normale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<HubSection>,
}

/// La table `[hub]` d'une app qui sait servir de vue dans un hub.
///
/// ```toml
/// [hub]
/// opens = ["note"]
/// ```
///
/// Dans un hub, l'app ne voit que les ressources du hub dont elle ouvre le
/// type, dans la limite de ses capabilities : ses droits sont réduits au hub.
/// L'aperçu (la carte de la vue d'ensemble) reste facultatif : sans aperçu
/// fourni par l'app, le cadre dessine une carte par défaut.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HubSection {
    /// Les types de ressources que l'app ouvre dans un hub : `note`, `file`.
    pub opens: Vec<String>,
}

/// Les types de ressources qu'une app peut ouvrir dans un hub.
pub const HUB_RESOURCE_KINDS: &[&str] = &["note", "file"];

impl HubSection {
    /// Vrai si l'app ouvre ce type de ressource (`note`, `file`).
    pub fn opens(&self, kind: &str) -> bool {
        self.opens.iter().any(|k| k == kind)
    }
}

/// La table `[agent]` d'un agent déclaratif.
///
/// ```toml
/// [agent]
/// tier = "small"
/// tools = ["fs_list", "fs_move"]
///
/// [agent.limits]
/// turns = 30
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentSection {
    /// Palier de modèle : `small`, `default` ou `large`. Jamais un fournisseur.
    #[serde(default = "default_tier")]
    pub tier: String,
    /// Outils montrés au modèle. Vide : tous ceux que les capabilities
    /// permettent. Un outil sans capability déclarée n'est jamais montré.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Dossiers de compétences au format Agent Skills (`SKILL.md`), relatifs
    /// au dossier du composant.
    #[serde(default)]
    pub skills: Vec<String>,
    /// Plan à faire approuver : `never`, `sensitive` ou `always` (étape 8).
    #[serde(default = "default_plan")]
    pub plan: String,
    #[serde(default)]
    pub limits: AgentLimits,
}

fn default_tier() -> String {
    "default".into()
}

fn default_plan() -> String {
    "never".into()
}

/// Le format de `hubio.toml` que ce code comprend.
pub const MANIFEST_FORMAT: u32 = 1;

fn check_format(format: u32) -> Result<(), ManifestError> {
    match format {
        0 => Err(ManifestError::BadFormat(0)),
        f if f > MANIFEST_FORMAT => Err(ManifestError::Format(f)),
        _ => Ok(()),
    }
}

fn default_format() -> u32 {
    1
}

fn is_default_format(f: &u32) -> bool {
    *f == 1
}

/// Limites par défaut d'une tâche confiée à l'agent (0 = celles du cœur).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct AgentLimits {
    #[serde(default)]
    pub actions: u32,
    #[serde(default)]
    pub turns: u32,
    #[serde(default)]
    pub tokens: u64,
    #[serde(default)]
    pub wall_ms: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error(
        "identifiant « {0} » invalide : il faut au moins deux libellés [a-z0-9-] séparés par des points"
    )]
    BadId(String),
    #[error(
        "format {0} : ce Hubio ne lit que le format {MANIFEST_FORMAT} de hubio.toml ; mets Hubio à jour"
    )]
    Format(u32),
    #[error("format {0} invalide : les formats commencent à 1")]
    BadFormat(u32),
    #[error("le champ « {0} » est vide")]
    Empty(&'static str),
    #[error("entry « {0} » doit être un chemin relatif sans « .. »")]
    BadEntry(String),
    #[error("app Web : {0}")]
    Web(String),
    #[error("table [agent] : {0}")]
    AgentSection(String),
    #[error("table [hub] : {0}")]
    HubSection(String),
    #[error("lecture de {path} : {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("hubio.toml invalide : {0}")]
    Toml(#[from] toml::de::Error),
}

impl Manifest {
    pub fn from_toml(text: &str) -> Result<Self, ManifestError> {
        // Le format d'abord : un champ inconnu d'un format plus récent ne
        // doit pas masquer la vraie raison.
        #[derive(Deserialize)]
        struct Head {
            #[serde(default = "default_format")]
            format: u32,
        }
        let head: Head = toml::from_str::<toml::Table>(text)?.try_into()?;
        check_format(head.format)?;
        let manifest: Manifest = toml::from_str(text)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn from_path(path: impl AsRef<Path>) -> Result<Self, ManifestError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|source| ManifestError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::from_toml(&text)
    }

    fn validate(&self) -> Result<(), ManifestError> {
        check_format(self.format)?;
        if self.name.trim().is_empty() {
            return Err(ManifestError::Empty("name"));
        }
        if self.entry.trim().is_empty() {
            return Err(ManifestError::Empty("entry"));
        }
        self.validate_web()?;
        let entry = Path::new(&self.entry);
        if self.web_start().is_some() {
            // Une app Web : l'entrée est son site, vérifié par validate_web.
        } else if entry.is_absolute()
            || entry
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(ManifestError::BadEntry(self.entry.clone()));
        }
        if let Some(hub) = &self.hub {
            if self.kind != Kind::App {
                return Err(ManifestError::HubSection(
                    "seulement pour kind = \"app\"".into(),
                ));
            }
            if hub.opens.is_empty() {
                return Err(ManifestError::HubSection(
                    "opens : au moins un type (note, file)".into(),
                ));
            }
            if let Some(bad) = hub
                .opens
                .iter()
                .find(|k| !HUB_RESOURCE_KINDS.contains(&k.as_str()))
            {
                return Err(ManifestError::HubSection(format!(
                    "opens : type « {bad} » inconnu (note, file)"
                )));
            }
        }
        if let Some(agent) = &self.agent {
            if self.kind != Kind::Agent {
                return Err(ManifestError::AgentSection(
                    "seulement pour kind = \"agent\"".into(),
                ));
            }
            if !["small", "default", "large"].contains(&agent.tier.as_str()) {
                return Err(ManifestError::AgentSection(format!(
                    "tier « {} » : small, default ou large",
                    agent.tier
                )));
            }
            if !["never", "sensitive", "always"].contains(&agent.plan.as_str()) {
                return Err(ManifestError::AgentSection(format!(
                    "plan « {} » : never, sensitive ou always",
                    agent.plan
                )));
            }
            for skill in &agent.skills {
                let p = Path::new(skill);
                if p.is_absolute()
                    || p.components()
                        .any(|c| matches!(c, std::path::Component::ParentDir))
                {
                    return Err(ManifestError::AgentSection(format!(
                        "compétence « {skill} » : chemin relatif sans « .. »"
                    )));
                }
            }
        }
        Ok(())
    }

    /// Vrai si l'une des capabilities déclarées couvre `requested`.
    pub fn declares(&self, requested: &Capability) -> bool {
        self.capabilities.iter().any(|c| c.covers(requested))
    }

    /// Un orchestrateur est un agent qui peut déléguer des tâches.
    pub fn is_orchestrator(&self) -> bool {
        self.kind == Kind::Agent
            && self.declares(&Capability::new("task", "*", "delegate").expect("valide"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SORTER: &str = r#"
        id = "org.hubio.file-sorter"
        name = "Rangement de fichiers"
        version = "0.1.0"
        kind = "agent"
        entry = "bin/file-sorter"
        capabilities = ["fs:~/Downloads:read", "fs:~/Downloads:move", "fs:~/Documents:write"]
        provides = ["task:sort-files"]
    "#;

    #[test]
    fn parses_the_example() {
        let m = Manifest::from_toml(SORTER).unwrap();
        assert_eq!(m.id.as_str(), "org.hubio.file-sorter");
        assert_eq!(m.kind, Kind::Agent);
        assert_eq!(m.capabilities.len(), 3);
        assert!(m.declares(&"fs:~/Downloads/x.pdf:read".parse().unwrap()));
        assert!(!m.declares(&"fs:~/.ssh:read".parse().unwrap()));
        assert!(!m.is_orchestrator());
    }

    #[test]
    fn format_defaults_to_1_and_a_newer_one_is_named() {
        assert_eq!(Manifest::from_toml(SORTER).unwrap().format, 1);
        let one = format!("format = 1\n{SORTER}");
        assert_eq!(Manifest::from_toml(&one).unwrap().format, 1);
        // Un format plus récent, avec ses champs : la vraie raison d'abord.
        let newer = format!("format = 2\n{SORTER}\n[bundle]\nmembers = [\"agents/a\"]\n");
        let err = Manifest::from_toml(&newer).unwrap_err().to_string();
        assert!(
            err.contains("format 2") && err.contains("mets Hubio à jour"),
            "{err}"
        );
        let zero = Manifest::from_toml(&format!("format = 0\n{SORTER}")).unwrap_err();
        assert!(zero.to_string().contains("invalide"), "{zero}");
        // Le format 1 ne s'écrit pas : les manifestes générés restent courts.
        let written = toml::to_string(&Manifest::from_toml(SORTER).unwrap()).unwrap();
        assert!(!written.contains("format"), "{written}");
    }

    #[test]
    fn orchestrator_is_an_agent_that_delegates() {
        let text = SORTER.replace(
            r#"capabilities = ["#,
            r#"capabilities = ["task:*:delegate", "#,
        );
        assert!(Manifest::from_toml(&text).unwrap().is_orchestrator());
        let app = text.replace(r#"kind = "agent""#, r#"kind = "app""#);
        assert!(!Manifest::from_toml(&app).unwrap().is_orchestrator());
    }

    #[test]
    fn rejects_unknown_fields_and_bad_values() {
        assert!(Manifest::from_toml(&format!("{SORTER}\nextra = 1")).is_err());
        assert!(Manifest::from_toml(&SORTER.replace("agent", "orchestrator")).is_err());
        assert!(Manifest::from_toml(&SORTER.replace("org.hubio.file-sorter", "sorter")).is_err());
        assert!(matches!(
            Manifest::from_toml(&SORTER.replace("bin/file-sorter", "../etc/passwd")),
            Err(ManifestError::BadEntry(_))
        ));
        assert!(Manifest::from_toml(&SORTER.replace("fs:~/Downloads:read", "fs-read")).is_err());
    }

    #[test]
    fn hub_section_for_apps_only() {
        let app = SORTER.replace(r#"kind = "agent""#, r#"kind = "app""#);
        let m = Manifest::from_toml(&format!("{app}\n[hub]\nopens = [\"note\"]")).unwrap();
        assert!(m.hub.as_ref().unwrap().opens("note"));
        assert!(!m.hub.as_ref().unwrap().opens("file"));
        assert!(Manifest::from_toml(&format!("{SORTER}\n[hub]\nopens = [\"note\"]")).is_err());
        assert!(Manifest::from_toml(&format!("{app}\n[hub]\nopens = []")).is_err());
        assert!(Manifest::from_toml(&format!("{app}\n[hub]\nopens = [\"agent\"]")).is_err());
        assert!(Manifest::from_toml(&format!("{app}\n[hub]\nopens = [\"note\"]\nx = 1")).is_err());
    }

    #[test]
    fn example_manifests_in_repo_are_valid() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components");
        for dir in std::fs::read_dir(&root).unwrap() {
            let path = dir.unwrap().path().join("hubio.toml");
            Manifest::from_path(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        }
    }
}
