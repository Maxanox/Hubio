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
    /// App seulement : elle sait flotter en petite fenêtre par-dessus le
    /// reste (picture-in-picture). Sans cette table, elle ne flotte pas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pip: Option<PipSection>,
    /// App seulement : elle publie un widget (une petite carte de données,
    /// son dernier score, ses tâches du jour) que le Home et la vue
    /// d'ensemble d'un hub montrent. Sans cette table, le bloc de l'app ne
    /// propose que de l'ouvrir. Table `[widget]` ; `[preview]`, son ancien
    /// nom, reste lu.
    #[serde(default, alias = "widget", skip_serializing_if = "Option::is_none")]
    pub preview: Option<PreviewSection>,
    /// App seulement : elle montre ce qu'elle fait en direct dans Pulse,
    /// le centre de la barre du haut (un minuteur, une musique, un
    /// téléchargement). Il lui faut aussi le droit `pulse:bar:show`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulse: Option<PulseSection>,
}

/// La table `[pulse]` d'une app qui montre une activité dans Pulse.
///
/// ```toml
/// capabilities = ["pulse:bar:show"]
///
/// [pulse]
/// label = "Focus timer"
/// ```
///
/// L'app donne son activité par le SDK (`pulse.set`, outil `pulse_set` :
/// titre, valeur, progression, compte à rebours, boutons d'un vocabulaire
/// fermé ; jamais du code). Le cœur la range parmi les autres (questions,
/// messages de Hubio), le shell la dessine. Voir docs/pulse.md.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PulseSection {
    /// Ce que l'app montre, en quelques mots (« Focus timer »).
    pub label: String,
}

impl PulseSection {
    /// Longueur maximale de `label`, en caractères.
    pub const MAX_LABEL: usize = 40;
    /// Le droit qui va avec la table.
    pub const RIGHT: &'static str = "pulse:bar:show";
}

/// La table `[widget]` (ancien nom `[preview]`) d'une app qui publie un
/// widget pour le Home et les hubs.
///
/// ```toml
/// [widget]
/// label = "Last score"
/// resources = true   # facultatif, avec [hub]
/// ```
///
/// Deux sources, cumulables, pour la même carte : ce que l'app donne par le
/// SDK (`preview.set`, outil `preview_set` : titre, valeur, lignes, jamais
/// du code), et, avec `resources = true`, les ressources du hub que l'app
/// ouvre (sa table `[hub]`), listées par le cœur, donc toujours à jour même
/// app fermée (c'est l'aperçu de Docs : les docs du hub). Le cadre de
/// confiance dessine la carte.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewSection {
    /// Ce que montre l'aperçu, en quelques mots (« Last score »).
    pub label: String,
    /// La carte liste aussi les ressources du hub que l'app ouvre (types
    /// de sa table `[hub]`), chacune s'ouvrant dans l'app.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resources: bool,
}

impl PreviewSection {
    /// Longueur maximale de `label`, en caractères.
    pub const MAX_LABEL: usize = 60;
}

/// La table `[pip]` d'une app qui sait flotter en petite fenêtre,
/// par-dessus les autres, déplaçable et redimensionnable.
///
/// ```toml
/// [pip]
/// size = [320, 220]      # taille de départ, en pixels CSS (facultatif)
/// min_size = [220, 150]  # taille minimale (facultatif)
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_size: Option<[u32; 2]>,
}

impl PipSection {
    /// Les bornes acceptées pour une taille de `[pip]`, en pixels CSS.
    pub const MIN: [u32; 2] = [160, 100];
    pub const MAX: [u32; 2] = [1600, 1200];
    pub const DEFAULT_SIZE: [u32; 2] = [320, 220];
    pub const DEFAULT_MIN_SIZE: [u32; 2] = [220, 150];

    /// La taille de départ (celle du manifeste, ou la taille par défaut).
    pub fn start_size(&self) -> [u32; 2] {
        let min = self.minimum();
        let [w, h] = self.size.unwrap_or(Self::DEFAULT_SIZE);
        [w.max(min[0]), h.max(min[1])]
    }

    /// La taille minimale (celle du manifeste, ou la taille par défaut,
    /// jamais plus grande que la taille de départ déclarée).
    pub fn minimum(&self) -> [u32; 2] {
        self.min_size.unwrap_or_else(|| match self.size {
            Some([w, h]) => [
                w.min(Self::DEFAULT_MIN_SIZE[0]),
                h.min(Self::DEFAULT_MIN_SIZE[1]),
            ],
            None => Self::DEFAULT_MIN_SIZE,
        })
    }
}

/// La table `[hub]` d'une app qui sait servir de vue dans un hub.
///
/// ```toml
/// [hub]
/// opens = ["doc"]
/// ```
///
/// Dans un hub, l'app ne voit que les ressources du hub dont elle ouvre le
/// type, dans la limite de ses capabilities : ses droits sont réduits au hub.
/// L'aperçu (la carte de la vue d'ensemble) reste facultatif : sans aperçu
/// fourni par l'app, le cadre dessine une carte par défaut.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HubSection {
    /// Les types de ressources que l'app ouvre dans un hub : `doc`, `file`.
    /// `note`, the old name of `doc` (an app made before notes became
    /// docs), is read as `doc`.
    #[serde(deserialize_with = "resource_kinds")]
    pub opens: Vec<String>,
}

fn resource_kinds<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let kinds = Vec::<String>::deserialize(d)?;
    Ok(kinds
        .into_iter()
        .map(|k| if k == "note" { "doc".to_owned() } else { k })
        .collect())
}

/// Les types de ressources qu'une app peut ouvrir dans un hub.
pub const HUB_RESOURCE_KINDS: &[&str] = &["doc", "file"];

impl HubSection {
    /// Vrai si l'app ouvre ce type de ressource (`doc`, `file`).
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

/// Plafond de `[agent.limits] output-tokens`.
pub const MAX_OUTPUT_TOKENS: u32 = 32_768;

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
    /// Tokens de sortie d'un appel de modèle (0 = la valeur de la boucle,
    /// 1024). Plus pour un agent qui écrit beaucoup d'un coup (une app).
    #[serde(default)]
    pub output_tokens: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error(
        "invalid identifier “{0}”: at least two [a-z0-9-] labels separated by dots are required"
    )]
    BadId(String),
    #[error("format {0}: this Hubio only reads hubio.toml format {MANIFEST_FORMAT}; update Hubio")]
    Format(u32),
    #[error("invalid format {0}: formats start at 1")]
    BadFormat(u32),
    #[error("the field “{0}” is empty")]
    Empty(&'static str),
    #[error("entry “{0}” must be a relative path without “..”")]
    BadEntry(String),
    #[error("app Web : {0}")]
    Web(String),
    #[error("table [agent] : {0}")]
    AgentSection(String),
    #[error("table [hub] : {0}")]
    HubSection(String),
    #[error("table [pip] : {0}")]
    PipSection(String),
    #[error("table [widget] : {0}")]
    PreviewSection(String),
    #[error("table [pulse] : {0}")]
    PulseSection(String),
    #[error("reading {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("invalid hubio.toml: {0}")]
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
                return Err(ManifestError::HubSection("only for kind = \"app\"".into()));
            }
            if hub.opens.is_empty() {
                return Err(ManifestError::HubSection(
                    "opens: at least one type (doc, file)".into(),
                ));
            }
            if let Some(bad) = hub
                .opens
                .iter()
                .find(|k| !HUB_RESOURCE_KINDS.contains(&k.as_str()))
            {
                return Err(ManifestError::HubSection(format!(
                    "opens: unknown type “{bad}” (doc, file)"
                )));
            }
        }
        if let Some(pip) = &self.pip {
            if self.kind != Kind::App {
                return Err(ManifestError::PipSection("only for kind = \"app\"".into()));
            }
            for (name, size) in [("size", pip.size), ("min_size", pip.min_size)] {
                if let Some([w, h]) = size {
                    let [min_w, min_h] = PipSection::MIN;
                    let [max_w, max_h] = PipSection::MAX;
                    if !(min_w..=max_w).contains(&w) || !(min_h..=max_h).contains(&h) {
                        return Err(ManifestError::PipSection(format!(
                            "{name}: from {min_w}×{min_h} to {max_w}×{max_h} CSS pixels"
                        )));
                    }
                }
            }
            if let (Some(size), Some(min)) = (pip.size, pip.min_size)
                && (min[0] > size[0] || min[1] > size[1])
            {
                return Err(ManifestError::PipSection(
                    "min_size larger than size".into(),
                ));
            }
        }
        if let Some(preview) = &self.preview {
            if self.kind != Kind::App {
                return Err(ManifestError::PreviewSection(
                    "only for kind = \"app\"".into(),
                ));
            }
            let n = preview.label.trim().chars().count();
            if n == 0
                || n > PreviewSection::MAX_LABEL
                || preview.label.chars().any(char::is_control)
            {
                return Err(ManifestError::PreviewSection(format!(
                    "label: 1 to {} characters, on one line",
                    PreviewSection::MAX_LABEL
                )));
            }
            if preview.resources && self.hub.is_none() {
                return Err(ManifestError::PreviewSection(
                    "resources = true needs a [hub] table (the types the app opens)".into(),
                ));
            }
        }
        if let Some(pulse) = &self.pulse {
            if self.kind != Kind::App {
                return Err(ManifestError::PulseSection(
                    "only for kind = \"app\"".into(),
                ));
            }
            let n = pulse.label.trim().chars().count();
            if n == 0 || n > PulseSection::MAX_LABEL || pulse.label.chars().any(char::is_control) {
                return Err(ManifestError::PulseSection(format!(
                    "label: 1 to {} characters, on one line",
                    PulseSection::MAX_LABEL
                )));
            }
            let right: Capability = PulseSection::RIGHT.parse().expect("droit valide");
            if !self.capabilities.iter().any(|c| c.covers(&right)) {
                return Err(ManifestError::PulseSection(format!(
                    "add \"{}\" to capabilities",
                    PulseSection::RIGHT
                )));
            }
        }
        if let Some(agent) = &self.agent {
            if self.kind != Kind::Agent {
                return Err(ManifestError::AgentSection(
                    "only for kind = \"agent\"".into(),
                ));
            }
            if !["small", "default", "large"].contains(&agent.tier.as_str()) {
                return Err(ManifestError::AgentSection(format!(
                    "tier “{}”: small, default or large",
                    agent.tier
                )));
            }
            if agent.limits.output_tokens > MAX_OUTPUT_TOKENS {
                return Err(ManifestError::AgentSection(format!(
                    "limits.output-tokens {}: at most {MAX_OUTPUT_TOKENS}",
                    agent.limits.output_tokens
                )));
            }
            if !["never", "sensitive", "always"].contains(&agent.plan.as_str()) {
                return Err(ManifestError::AgentSection(format!(
                    "plan “{}”: never, sensitive or always",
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
                        "skill “{skill}”: relative path without “..”"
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
            err.contains("format 2") && err.contains("update Hubio"),
            "{err}"
        );
        let zero = Manifest::from_toml(&format!("format = 0\n{SORTER}")).unwrap_err();
        assert!(zero.to_string().contains("invalid"), "{zero}");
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
        assert!(m.hub.as_ref().unwrap().opens("doc"));
        assert!(!m.hub.as_ref().unwrap().opens("file"));
        assert!(Manifest::from_toml(&format!("{SORTER}\n[hub]\nopens = [\"note\"]")).is_err());
        assert!(Manifest::from_toml(&format!("{app}\n[hub]\nopens = []")).is_err());
        assert!(Manifest::from_toml(&format!("{app}\n[hub]\nopens = [\"agent\"]")).is_err());
        assert!(Manifest::from_toml(&format!("{app}\n[hub]\nopens = [\"note\"]\nx = 1")).is_err());
    }

    #[test]
    fn table_pulse() {
        let app = "id = \"org.example.timer\"\nname = \"Timer\"\nversion = \"1.0.0\"\nkind = \"app\"\nentry = \"index.html\"";
        assert!(Manifest::from_toml(app).unwrap().pulse.is_none());
        let with = |caps: &str, table: &str| {
            Manifest::from_toml(&format!("{app}\ncapabilities = [{caps}]\n[pulse]\n{table}"))
        };
        let m = with("\"pulse:bar:show\"", "label = \"Focus timer\"").unwrap();
        assert_eq!(m.pulse.unwrap().label, "Focus timer");
        assert!(
            with("", "label = \"Focus timer\"").is_err(),
            "le droit manque"
        );
        assert!(with("\"pulse:bar:show\"", "label = \"\"").is_err());
        assert!(with("\"pulse:bar:show\"", "label = \"x\"\ncolor = 1").is_err());
        assert!(with("\"pulse:bar:show\"", "").is_err());
    }

    #[test]
    fn table_preview() {
        let app = "id = \"user.quiz\"\nname = \"Quiz\"\nversion = \"1.0.0\"\nkind = \"app\"\nentry = \"index.html\"";
        assert!(Manifest::from_toml(app).unwrap().preview.is_none());
        let m = Manifest::from_toml(&format!("{app}\n[preview]\nlabel = \"Last score\"")).unwrap();
        assert_eq!(m.preview.unwrap().label, "Last score");
        assert!(Manifest::from_toml(&format!("{app}\n[preview]\nlabel = \"\"")).is_err());
        assert!(Manifest::from_toml(&format!("{app}\n[preview]")).is_err());
        assert!(Manifest::from_toml(&format!("{app}\n[preview]\nlabel = \"x\"\ny = 1")).is_err());
        assert!(Manifest::from_toml(&format!("{SORTER}\n[preview]\nlabel = \"x\"")).is_err());
        // resources = true : seulement avec [hub].
        assert!(
            Manifest::from_toml(&format!(
                "{app}\n[preview]\nlabel = \"x\"\nresources = true"
            ))
            .is_err()
        );
        let m = Manifest::from_toml(&format!(
            "{app}\n[hub]\nopens = [\"note\"]\n[preview]\nlabel = \"Docs\"\nresources = true"
        ))
        .unwrap();
        assert!(m.preview.unwrap().resources);
        // Le nouveau nom de la table.
        let m = Manifest::from_toml(&format!("{app}\n[widget]\nlabel = \"Today\"")).unwrap();
        assert_eq!(m.preview.unwrap().label, "Today");
        assert!(
            Manifest::from_toml(&format!(
                "{app}\n[widget]\nlabel = \"a\"\n[preview]\nlabel = \"b\""
            ))
            .is_err()
        );
    }

    #[test]
    fn table_pip() {
        let app = "id = \"org.atelier.focus-timer\"\nname = \"Focus timer\"\nversion = \"1.0.0\"\nkind = \"app\"\nentry = \"index.html\"";
        assert!(Manifest::from_toml(app).unwrap().pip.is_none());
        let m = Manifest::from_toml(&format!("{app}\n[pip]")).unwrap();
        let pip = m.pip.unwrap();
        assert_eq!(pip.start_size(), PipSection::DEFAULT_SIZE);
        assert_eq!(pip.minimum(), PipSection::DEFAULT_MIN_SIZE);
        let m = Manifest::from_toml(&format!("{app}\n[pip]\nsize = [200, 120]")).unwrap();
        let pip = m.pip.unwrap();
        assert_eq!(pip.start_size(), [200, 120]);
        assert_eq!(pip.minimum(), [200, 120]);
        let ok = format!("{app}\n[pip]\nsize = [400, 300]\nmin_size = [240, 160]");
        assert_eq!(
            Manifest::from_toml(&ok).unwrap().pip.unwrap().minimum(),
            [240, 160]
        );
        for bad in [
            "size = [10, 10]",
            "size = [5000, 300]",
            "size = [300, 200]\nmin_size = [400, 200]",
            "size = [300, 200]\nx = 1",
        ] {
            assert!(
                Manifest::from_toml(&format!("{app}\n[pip]\n{bad}")).is_err(),
                "{bad}"
            );
        }
        assert!(Manifest::from_toml(&format!("{SORTER}\n[pip]")).is_err());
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
