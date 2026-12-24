//! Outils que le cœur Hubio exécute pour les agents.
//!
//! Un agent natif n'a ni fichier ni réseau : il demande au cœur d'appeler un
//! outil (`call_tool`), et c'est le cœur qui l'exécute après avoir vérifié
//! les droits. Cette crate fournit le registre et les outils :
//!
//! - chaque outil déclare un schéma JSON de ses arguments (généré par
//!   `schemars` depuis une structure Rust ; ses commentaires deviennent les
//!   descriptions que lit le modèle), validé par `jsonschema` ;
//! - [`Tool::required`] calcule, **sans entrée-sortie**, les capabilities
//!   qu'exige un appel précis (le cœur l'appelle sous verrou) ;
//! - [`Tool::run`] exécute, hors verrou, dans la racine des données de
//!   l'utilisateur ouverte avec `cap-std` : impossible d'en sortir, ni par
//!   `..` ni par un lien symbolique.
//!
//! Les chemins s'écrivent comme dans les manifestes : `~/Downloads/a.pdf`.
//! `~` est la racine des données de l'utilisateur, résolue par le cœur.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub mod agenda;
pub mod agent;
pub mod app;
pub mod appearance;
pub mod ask;
pub mod board;
pub mod component;
mod csv;
pub mod doc;
pub mod doc_store;
pub mod form;
mod fs;
pub mod home;
pub mod hub;
pub mod memory;
pub mod os;
pub mod pages;
pub mod plan;
pub mod profile;
pub mod sheet;
pub mod shell;
pub mod task;
pub mod todo;
pub mod web;
pub mod widget;

pub use fs::{TRASH, changed_since, undo};

/// Taille maximale d'un résultat rendu à l'agent.
pub const MAX_OUTPUT: usize = 16 * 1024;

/// Ce que fait un outil, pour l'ordonnancement et la politique.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolEffect {
    /// Lit seulement : peut être rejoué sans risque.
    Read,
    /// Modifie l'état de la machine.
    Write,
    /// Fait sortir quelque chose de la machine (aucun pour l'instant).
    External,
}

/// Étiquettes de flux d'information portées par un résultat. Le cœur y
/// ajoute celles des chemins touchés (module `labels` de `hubio-core`).
pub use hubio_protocol::protocol::Labels;

/// Comment défaire une écriture.
///
/// Les deux premières formes touchent aux fichiers de l'utilisateur et
/// sont défaites ici ([`undo`]). Les autres touchent à l'état du cœur
/// (apps générées, hubs) : c'est le cœur qui les défait.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum UndoEntry {
    /// Remettre `to` à l'emplacement `from` (chemins en `~/…`).
    MoveBack { from: String, to: String },
    /// Supprimer un fichier ou un dossier vide créé par l'outil.
    Remove { path: String },
    /// Remettre le document `path` tel qu'il était avant `doc_edit` :
    /// `before` et `after` sont les empreintes du contenu d'avant (gardé
    /// dans `~/.hubio/versions/edits/<before>.md`) et d'après. Si le
    /// fichier a changé depuis l'écriture, rien n'est remis.
    Revert {
        path: String,
        before: String,
        after: String,
    },
    /// Supprimer l'app générée `app` (créée par `app_create`).
    DeleteApp { app: String },
    /// Supprimer le hub `hub` (créé par `hub_create`).
    DeleteHub { hub: String },
    /// Retirer du hub ce que `hub_add` y a rangé.
    HubRemove {
        hub: String,
        kind: String,
        target: String,
    },
    /// Rendre au hub ce que `hub_update` a changé (`None` : inchangé).
    /// `to_*` : ce que l'agent y a mis ; si le hub a changé depuis
    /// (l'utilisateur l'a renommé, archivé…), rien n'est rendu.
    HubRestore {
        hub: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        archived: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_archived: Option<bool>,
    },
    /// Rendre au Home l'arrangement d'avant `home_arrange` (`blocks` :
    /// `None` pour l'arrangement par défaut). `to_ms` : l'heure du
    /// changement ; si le Home a été arrangé depuis, rien n'est rendu.
    HomeLayoutRestore {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blocks: Option<Value>,
        arranged_by: String,
        to_ms: u64,
    },
    /// Rendre au Home le brief d'avant `home_brief` (`None` : pas de brief).
    HomeBriefRestore {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        brief: Option<Value>,
        to_ms: u64,
    },
    /// Retirer le souvenir `id` que `memory_save` a écrit. `to_ms` : l'heure
    /// de l'écriture ; si le souvenir a changé depuis, rien n'est retiré.
    MemoryRemove { id: u64, to_ms: u64 },
    /// Rendre au souvenir `id` ce qu'il était avant `memory_update` :
    /// `version` est sa ligne d'avant, gardée dans `memory.db` (jamais le
    /// texte ici : cette entrée va au journal et à l'audit).
    MemoryRestore { id: u64, version: u64, to_ms: u64 },
    /// Rendre le souvenir `id` que `memory_forget` a oublié.
    MemoryUnforget { id: u64, to_ms: u64 },
    /// Take off the agenda the item `agenda_add` put there. `to_ms`: the time
    /// of the change; if the item changed since, nothing is taken.
    AgendaRemove { item: String, to_ms: u64 },
    /// Give an agenda item back what it was before `agenda_change`:
    /// `version` is kept in the agenda (never its text here: this entry goes
    /// to the journal and the audit).
    AgendaRestore {
        item: String,
        version: u64,
        to_ms: u64,
    },
    /// Give a field of the profile back what it held before `profile_set`:
    /// `version` is its former row, kept in `memory.db` (never the value
    /// here: this entry goes to the journal and the audit log); none, the
    /// field was empty. `to_ms`: the time of the change; if the field
    /// changed since, nothing is given back.
    ProfileRestore {
        field: profile::Field,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<u64>,
        to_ms: u64,
    },
    /// Give a hub's Web pages back the names and groups they had before
    /// `web_pages_arrange` (`before`: the core's own record). `to_ms`: the
    /// time of the change; if the pages were arranged again since, nothing
    /// is given back.
    WebPagesRestore {
        hub: String,
        before: Value,
        to_ms: u64,
    },
    /// Back to the look before `appearance_set`. `after`: the look it
    /// gave; if the look was changed since, nothing is given back.
    AppearanceRestore { before: Value, after: Value },
}

impl UndoEntry {
    /// Le chemin que l'écriture a créé (le fichier déplacé ou écrit) : il
    /// hérite des étiquettes de la tâche. `None` pour un changement de
    /// l'état du cœur.
    pub fn created(&self) -> Option<&str> {
        match self {
            UndoEntry::MoveBack { from, .. } => Some(from),
            UndoEntry::Remove { path } => Some(path),
            UndoEntry::Revert { path, .. } => Some(path),
            _ => None,
        }
    }
}

/// Résultat d'une exécution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRun {
    pub output: String,
    pub labels: Labels,
    pub undo: Option<UndoEntry>,
}

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    /// Arguments refusés : le texte est fait pour le modèle.
    #[error("{0}")]
    Invalid(String),
    /// Échec à l'exécution (fichier absent, droits…).
    #[error("{0}")]
    Failed(String),
}

impl From<std::io::Error> for ToolError {
    fn from(e: std::io::Error) -> Self {
        Self::Failed(e.to_string())
    }
}

/// Le contexte d'exécution : la racine des données de l'utilisateur, et le
/// bac à sable des commandes s'il est configuré.
pub struct ToolContext {
    home: cap_std::fs::Dir,
    shell: Option<shell::Shell>,
    web: Option<web::Web>,
    /// La base des documents du cœur (`doc_store.rs`), posée au démarrage.
    docs: std::sync::OnceLock<Arc<doc_store::DocStore>>,
    /// Where widget drafts wait to be drawn, out of sight.
    booth: Arc<widget::Booth>,
}

/// The user's docs, from their home folder.
const DOCS_FOLDER: &str = "Documents/Docs";

/// Refuses `path` if one of its folders is a symbolic link, or itself unless
/// `itself_ok`. What doesn't exist yet is fine. The Docs folder may be a
/// link: the user chose where their docs live (a synced folder), no tool can
/// create a link, and the rights on Docs mean that place.
pub fn refuse_links(
    home: &cap_std::fs::Dir,
    path: &HomePath,
    itself_ok: bool,
) -> Result<(), ToolError> {
    let mut walked = std::path::PathBuf::new();
    let mut parts = Path::new(path.relative()).components().peekable();
    while let Some(part) = parts.next() {
        walked.push(part);
        if itself_ok && parts.peek().is_none() {
            break;
        }
        if walked == Path::new(DOCS_FOLDER) {
            continue;
        }
        if home
            .symlink_metadata(&walked)
            .is_ok_and(|m| m.file_type().is_symlink())
        {
            return Err(ToolError::Invalid(format!(
                "~/{} is a symbolic link: use the real path of the file",
                walked.display()
            )));
        }
    }
    Ok(())
}

impl ToolContext {
    /// Ouvre la racine. C'est le seul accès « ambiant » au système de
    /// fichiers : tout le reste passe par ce dossier.
    pub fn open(home: impl AsRef<Path>) -> std::io::Result<Self> {
        let home = cap_std::fs::Dir::open_ambient_dir(home, cap_std::ambient_authority())?;
        Ok(Self {
            home,
            shell: None,
            web: None,
            docs: std::sync::OnceLock::new(),
            booth: Arc::default(),
        })
    }

    /// Branche la base des documents (une seule fois).
    pub fn set_docs(&self, store: Arc<doc_store::DocStore>) {
        let _ = self.docs.set(store);
    }

    pub fn booth(&self) -> &Arc<widget::Booth> {
        &self.booth
    }

    /// La base des documents, si le cœur en a une.
    pub fn docs(&self) -> Option<&Arc<doc_store::DocStore>> {
        self.docs.get()
    }

    /// Configure le bac à sable des commandes (`shell_exec`) : qui les
    /// exécute, et le dossier des dossiers de travail (un par tâche), que
    /// le cœur ouvre pour `shell_import` et `shell_export`.
    pub fn set_shell(
        &mut self,
        executor: hubio_agent_sandbox::Executor,
        workspaces: impl AsRef<Path>,
    ) -> std::io::Result<()> {
        self.shell = Some(shell::Shell::open(executor, workspaces)?);
        Ok(())
    }

    pub(crate) fn shell(&self) -> Result<&shell::Shell, ToolError> {
        self.shell.as_ref().ok_or_else(|| {
            ToolError::Failed("no sandbox set up on this machine (hubiod --sandbox)".into())
        })
    }

    /// Refuses the symbolic links on the paths these rights name. Rights and
    /// labels are judged on the path as written: through a link, a call
    /// would touch a file that neither covers. Acting on a link itself
    /// is not refused here: `fs_stat` describes it, move and trash say that
    /// it is not a file.
    pub fn refuse_links(&self, capabilities: &[Capability], stat: bool) -> Result<(), ToolError> {
        for c in capabilities.iter().filter(|c| c.kind() == "fs") {
            let path = HomePath::parse(c.scope())?;
            let itself = stat || !matches!(c.action(), "read" | "list" | "write");
            refuse_links(&self.home, &path, itself)?;
        }
        Ok(())
    }

    /// La racine des données de l'utilisateur (`~`).
    pub fn home(&self) -> &cap_std::fs::Dir {
        &self.home
    }
}

/// Un outil fourni par le système.
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn input_schema(&self) -> Value;
    fn effect(&self) -> ToolEffect;
    fn reversible(&self) -> bool {
        false
    }
    /// Type et actions des capabilities que l'outil peut exiger, pour savoir
    /// s'il a un sens pour un composant (`("fs", &["move", "write"])`).
    fn needs(&self) -> (&'static str, &'static [&'static str]);
    /// L'outil a-t-il un sens pour un composant qui déclare ces
    /// capabilities ? Par défaut : toutes les actions de [`Tool::needs`] sont
    /// déclarées pour ce type. Ne donne aucun droit.
    fn visible_to(&self, declared: &[Capability]) -> bool {
        let (kind, actions) = self.needs();
        actions.iter().all(|action| {
            declared
                .iter()
                .any(|c| c.kind() == kind && (c.action() == *action || c.action() == "*"))
        })
    }
    /// Pour l'outil d'un composant : le droit de l'appeler,
    /// `tool:<id du composant>/<nom>:invoke`. Le nom montré au modèle reste
    /// court ; le droit, lui, nomme qui fournit l'outil, pour qu'un autre
    /// composant ne puisse pas se faire passer pour lui. `None` pour un
    /// outil du système.
    fn invoke_capability(&self) -> Option<&Capability> {
        None
    }
    /// Les capabilities exigées par CET appel. Pure, sans entrée-sortie.
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError>;
    /// What the call reads besides what its arguments name (the pictures of
    /// a document): judged like the rest, before it runs. `app`: an app asks,
    /// not an agent.
    fn also_reads(
        &self,
        _ctx: &ToolContext,
        _args: &Value,
        _app: bool,
    ) -> Result<Vec<Capability>, ToolError> {
        Ok(Vec::new())
    }
    /// Exécute l'appel, après autorisation.
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError>;
    /// Exécute l'appel pour une tâche précise : c'est ce qu'appelle le cœur.
    /// Seuls les outils qui ont un état par tâche (le dossier de travail du
    /// shell) la redéfinissent.
    fn run_for_task(
        &self,
        ctx: &ToolContext,
        _task: u64,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        self.run(ctx, args)
    }
    /// Après un plantage pendant une écriture : l'appel a-t-il eu lieu ?
    /// `None` : on ne sait pas le dire.
    fn already_done(&self, _ctx: &ToolContext, _args: &Value) -> Option<ToolRun> {
        None
    }
}

/// La description d'un outil telle que la voit un agent (ou un modèle).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInfo {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub effect: ToolEffect,
    pub reversible: bool,
}

struct Entry {
    tool: Arc<dyn Tool>,
    validator: jsonschema::Validator,
}

/// Le registre des outils du système.
pub struct Registry {
    tools: BTreeMap<String, Entry>,
}

impl Registry {
    /// Les outils du système : fichiers, plan, shell isolé.
    pub fn standard() -> Self {
        let mut registry = Self {
            tools: BTreeMap::new(),
        };
        for tool in fs::tools() {
            registry.add(tool);
        }
        for tool in doc::tools() {
            registry.add(tool);
        }
        for tool in sheet::tools() {
            registry.add(tool);
        }
        registry.add(Arc::new(plan::PlanPropose));
        registry.add(Arc::new(todo::TodoWrite));
        registry.add(Arc::new(ask::AskUser));
        registry.add(Arc::new(task::AgentsList));
        registry.add(Arc::new(task::TaskDelegate));
        registry.add(Arc::new(task::ReplySkip));
        registry.add(Arc::new(task::ThreadsList));
        registry.add(Arc::new(task::ThreadForward));
        registry.add(Arc::new(task::ThreadRedirect));
        registry.add(Arc::new(task::ChangesList));
        registry.add(Arc::new(task::ChangesUndo));
        registry.add(Arc::new(app::AppCatalog));
        registry.add(Arc::new(app::AppRead));
        registry.add(Arc::new(app::AppCreate));
        registry.add(Arc::new(agent::AgentCreate));
        registry.add(Arc::new(agent::AgentUpdate));
        registry.add(Arc::new(agent::AgentDelete));
        registry.add(Arc::new(component::ComponentEnable));
        registry.add(Arc::new(component::ComponentDisable));
        registry.add(Arc::new(component::ComponentInstall));
        registry.add(Arc::new(component::ComponentDelete));
        registry.add(Arc::new(component::ComponentList));
        registry.add(Arc::new(hub::HubList));
        registry.add(Arc::new(hub::HubGet));
        registry.add(Arc::new(hub::HubCreate));
        registry.add(Arc::new(hub::HubUpdate));
        registry.add(Arc::new(hub::HubAdd));
        registry.add(Arc::new(hub::HubRemove));
        registry.add(Arc::new(hub::HubAttachTask));
        registry.add(Arc::new(hub::HubMessage));
        registry.add(Arc::new(home::HomeGet));
        registry.add(Arc::new(home::HomeArrange));
        registry.add(Arc::new(home::HomeBrief));
        registry.add(Arc::new(board::OverviewGet));
        registry.add(Arc::new(board::OverviewSet));
        registry.add(Arc::new(appearance::AppearanceGet));
        registry.add(Arc::new(appearance::AppearanceSet));
        registry.add(Arc::new(pages::WebPagesGet));
        registry.add(Arc::new(pages::WebPagesArrange));
        registry.add(Arc::new(agenda::AgendaList));
        registry.add(Arc::new(agenda::AgendaAdd));
        registry.add(Arc::new(agenda::AgendaChange));
        registry.add(Arc::new(widget::WidgetCheck));
        registry.add(Arc::new(widget::IconSearch));
        registry.add(Arc::new(widget::WidgetSave));
        registry.add(Arc::new(widget::WidgetDelete));
        registry.add(Arc::new(memory::MemorySave));
        registry.add(Arc::new(memory::MemoryUpdate));
        registry.add(Arc::new(memory::MemoryForget));
        registry.add(Arc::new(memory::MemoryRead));
        registry.add(Arc::new(profile::ProfileSet));
        registry.add(Arc::new(profile::ProfileRead));
        registry.add(Arc::new(form::WebFormOffer));
        registry.add(Arc::new(os::OsSearch));
        registry.add(Arc::new(os::OsRelated));
        registry.add(Arc::new(os::OsOpen));
        registry.add(Arc::new(os::OsTimeline));
        registry.add(Arc::new(web::WebSearch));
        registry.add(Arc::new(web::WebRead));
        for tool in shell::tools() {
            registry.add(tool);
        }
        registry
    }

    /// Les outils qu'une app peut appeler (méthode `app_tool` du cœur) :
    /// les outils de fichiers, plus `fs_save`, qui remplace un fichier et
    /// n'est jamais donné aux agents. Pas de plan, de délégation ni de shell.
    pub fn for_apps() -> Self {
        let mut registry = Self {
            tools: BTreeMap::new(),
        };
        for tool in fs::tools() {
            registry.add(tool);
        }
        registry.add(Arc::new(fs::FsSave));
        for tool in doc::app_tools() {
            registry.add(tool);
        }
        for tool in sheet::app_tools() {
            registry.add(tool);
        }
        registry
    }

    pub fn add(&mut self, tool: Arc<dyn Tool>) {
        self.try_add(tool).expect("outil valide");
    }

    /// Ajoute un outil venu d'ailleurs (un composant WASM) : refuse un nom
    /// déjà pris ou un schéma invalide au lieu de paniquer.
    pub fn try_add(&mut self, tool: Arc<dyn Tool>) -> Result<(), String> {
        let name = tool.name().to_owned();
        if self.tools.contains_key(&name) {
            return Err(format!("the tool {name} already exists"));
        }
        let validator = jsonschema::validator_for(&tool.input_schema())
            .map_err(|e| format!("invalid schema for the tool {name}: {e}"))?;
        self.tools.insert(name, Entry { tool, validator });
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(name).map(|e| Arc::clone(&e.tool))
    }

    pub fn names(&self) -> impl Iterator<Item = &str> + '_ {
        self.tools.keys().map(String::as_str)
    }

    pub fn info(&self, name: &str) -> Option<ToolInfo> {
        self.tools.get(name).map(|e| ToolInfo {
            name: e.tool.name().to_owned(),
            description: e.tool.description().to_owned(),
            input_schema: e.tool.input_schema(),
            effect: e.tool.effect(),
            reversible: e.tool.reversible(),
        })
    }

    /// Vérifie les arguments contre le schéma de l'outil. L'erreur donne les
    /// chemins fautifs, lisibles par un modèle (« /to_dir : … »).
    pub fn validate(&self, name: &str, args: &Value) -> Result<(), String> {
        let entry = self.tools.get(name).ok_or_else(|| {
            let known: Vec<_> = self.tools.keys().map(String::as_str).collect();
            format!(
                "unknown tool: {name}; available tools: {}",
                known.join(", ")
            )
        })?;
        let errors: Vec<String> = entry
            .validator
            .iter_errors(args)
            .flat_map(|e| explain(&e))
            .collect();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "invalid arguments for {name}: {}",
                errors.join(" ; ")
            ))
        }
    }
}

/// What is wrong, with its path. For a choice between several shapes (the
/// edits of a doc, told apart by `op`), "not valid under any of the schemas"
/// says nothing a model can act on: this says what the shape it chose is
/// missing, or which shapes there are.
fn explain(error: &jsonschema::ValidationError) -> Vec<String> {
    use jsonschema::error::ValidationErrorKind as Kind;
    let at = |e: &jsonschema::ValidationError, text: String| {
        let path = e.instance_path().to_string();
        if path.is_empty() {
            text
        } else {
            format!("{path} : {text}")
        }
    };
    let (Kind::OneOfNotValid { context } | Kind::AnyOf { context }) = error.kind() else {
        return vec![at(error, error.to_string())];
    };
    let mut tags: Vec<String> = Vec::new();
    let mut meant = Vec::new();
    for shape in context {
        let mut other = false;
        for e in shape {
            if let Kind::Constant { expected_value } = e.kind() {
                other = true;
                let tag = expected_value.to_string();
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
        }
        if !other {
            meant.push(shape);
        }
    }
    match (&meant[..], tags.is_empty()) {
        ([shape], false) => shape.iter().flat_map(explain).collect(),
        ([], false) => vec![at(
            error,
            format!("not one of the known kinds: {}", tags.join(", ")),
        )],
        _ => vec![at(error, error.to_string())],
    }
}

/// Le schéma JSON d'une structure d'arguments.
pub(crate) fn schema_of<T: JsonSchema>() -> Value {
    let mut schema = serde_json::to_value(schemars::schema_for!(T)).expect("schéma sérialisable");
    plain_choices(&mut schema);
    schema
}

/// Turns each choice of documented words (`oneOf` of `const`, what schemars
/// writes for an enum with doc comments) into a plain `enum`, with what each
/// word means in the description. Some providers drop `oneOf`: the model
/// then guessed the words ("todo", "not_started"), and the error it got
/// back named none of them.
fn plain_choices(schema: &mut Value) {
    match schema {
        Value::Array(items) => items.iter_mut().for_each(plain_choices),
        Value::Object(map) => {
            map.values_mut().for_each(plain_choices);
            let Some(Value::Array(options)) = map.get("oneOf") else {
                return;
            };
            let mut words = Vec::new();
            let mut meanings = Vec::new();
            for option in options {
                if option["type"] != "string" {
                    return;
                }
                let here: Vec<Value> = match (option.get("const"), option.get("enum")) {
                    (Some(word), _) => vec![word.clone()],
                    (None, Some(Value::Array(several))) => several.clone(),
                    _ => return,
                };
                if let (Some(meaning), [word]) = (option["description"].as_str(), &here[..]) {
                    meanings.push(format!("{word}: {}", meaning.replace('\n', " ")));
                }
                words.extend(here);
            }
            let mut says: Vec<String> = map
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .into_iter()
                .collect();
            says.extend(meanings);
            map.remove("oneOf");
            map.insert("type".into(), "string".into());
            map.insert("enum".into(), Value::Array(words));
            if !says.is_empty() {
                map.insert("description".into(), says.join("\n").into());
            }
        }
        _ => {}
    }
}

/// Lit les arguments d'un outil.
pub(crate) fn parse<T: DeserializeOwned>(args: &Value) -> Result<T, ToolError> {
    serde_json::from_value(args.clone()).map_err(|e| ToolError::Invalid(e.to_string()))
}

/// Un chemin sous `~`, vérifié : pas de `..`, pas de chemin absolu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomePath {
    /// Relatif à la racine (vide pour `~` lui-même).
    relative: PathBuf,
}

impl HomePath {
    pub fn parse(s: &str) -> Result<Self, ToolError> {
        let rest = if s == "~" {
            ""
        } else {
            s.strip_prefix("~/")
                .ok_or_else(|| ToolError::Invalid(format!("path “{s}”: it must start with ~/")))?
        };
        let mut relative = PathBuf::new();
        for segment in rest.split('/') {
            match segment {
                "" | "." => {}
                ".." => {
                    return Err(ToolError::Invalid(format!("path “{s}”: “..” is forbidden")));
                }
                s if s.contains('\\') || s.contains('\0') => {
                    return Err(ToolError::Invalid(format!(
                        "path “{s}”: forbidden character"
                    )));
                }
                s => relative.push(s),
            }
        }
        Ok(Self { relative })
    }

    /// Le chemin pour `cap-std` (`.` pour la racine).
    pub fn relative(&self) -> &Path {
        if self.relative.as_os_str().is_empty() {
            Path::new(".")
        } else {
            &self.relative
        }
    }

    /// La forme `~/…`, normalisée.
    pub fn tilde(&self) -> String {
        if self.relative.as_os_str().is_empty() {
            "~".to_owned()
        } else {
            format!("~/{}", self.relative.display())
        }
    }

    pub fn join(&self, name: &str) -> Result<Self, ToolError> {
        Self::parse(&format!("{}/{name}", self.tilde()))
    }

    pub fn file_name(&self) -> Option<&str> {
        self.relative.file_name().and_then(|n| n.to_str())
    }

    /// La capability `fs:<chemin>:<action>`.
    pub fn capability(&self, action: &str) -> Result<Capability, ToolError> {
        Capability::new("fs", &self.tilde(), action).map_err(|e| ToolError::Invalid(e.to_string()))
    }
}

/// Coupe un résultat trop long sur une frontière de caractère.
pub fn truncate(mut output: String) -> (String, bool) {
    if output.len() <= MAX_OUTPUT {
        return (output, false);
    }
    let mut cut = MAX_OUTPUT;
    while !output.is_char_boundary(cut) {
        cut -= 1;
    }
    output.truncate(cut);
    (output, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// No provider has to know `oneOf` for a choice of words, and a wrong
    /// word is answered with the right ones.
    #[test]
    fn choices_are_plain_enums() {
        fn words_in_one_of(v: &Value) -> bool {
            match v {
                Value::Array(a) => a.iter().any(words_in_one_of),
                Value::Object(m) => {
                    m.get("oneOf")
                        .and_then(Value::as_array)
                        .is_some_and(|o| o.iter().all(|x| x["type"] == "string"))
                        || m.values().any(words_in_one_of)
                }
                _ => false,
            }
        }
        let registry = Registry::standard();
        for name in registry.names() {
            let schema = registry.info(name).unwrap().input_schema;
            assert!(!words_in_one_of(&schema), "{name}: {schema}");
        }
        let wrong = json!({"items": [{"title": "Pack", "status": "someday"}]});
        let error = registry.validate("todo_write", &wrong).unwrap_err();
        assert!(error.contains("in_progress"), "{error}");

        // An edit of a doc: what is wrong in the shape that was chosen.
        let edit =
            |e: Value| registry.validate("doc_edit", &json!({"path": "~/a.md", "edits": [e]}));
        let error = edit(json!({"op": "insert", "at": "end", "text": "x"})).unwrap_err();
        assert!(error.contains("markdown"), "{error}");
        assert!(!error.contains("oneOf"), "{error}");
        let error = edit(json!({"op": "append", "markdown": "x"})).unwrap_err();
        assert!(error.contains("\"insert\", \"delete\""), "{error}");
    }

    #[test]
    fn home_paths() {
        let p = HomePath::parse("~/Downloads//./a.pdf").unwrap();
        assert_eq!(p.tilde(), "~/Downloads/a.pdf");
        assert_eq!(p.relative(), Path::new("Downloads/a.pdf"));
        assert_eq!(HomePath::parse("~").unwrap().relative(), Path::new("."));
        for bad in [
            "/etc/passwd",
            "~/../x",
            "Downloads",
            "~/a/../../b",
            "~root/x",
        ] {
            assert!(HomePath::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(
            p.capability("move").unwrap().to_string(),
            "fs:~/Downloads/a.pdf:move"
        );
    }

    #[test]
    fn validation_errors_are_readable() {
        let r = Registry::standard();
        assert!(
            r.validate(
                "fs_move",
                &serde_json::json!({"from": "~/a", "to_dir": "~/b"})
            )
            .is_ok()
        );
        let err = r
            .validate("fs_move", &serde_json::json!({"from": "~/a"}))
            .unwrap_err();
        assert!(err.contains("to_dir"), "{err}");
        let err = r
            .validate(
                "fs_move",
                &serde_json::json!({"from": "~/a", "to_dir": "~/b", "x": 1}),
            )
            .unwrap_err();
        assert!(err.contains("invalid arguments"), "{err}");
        let err = r.validate("exec", &serde_json::json!({})).unwrap_err();
        assert!(
            err.contains("unknown tool") && err.contains("fs_list"),
            "{err}"
        );
    }

    #[test]
    fn truncation_respects_utf8() {
        let (out, cut) = truncate("é".repeat(MAX_OUTPUT));
        assert!(cut);
        assert!(out.len() <= MAX_OUTPUT);
    }
}
