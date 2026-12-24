//! Outils de création d'apps : un agent qui détient `app:*:create` (le
//! créateur d'apps) écrit le code d'une app à la demande de l'utilisateur.
//!
//! Comme `task_delegate`, ces outils ne font rien eux-mêmes : c'est le cœur,
//! qui connaît le dossier des apps générées, les outils et les droits, qui
//! calcule leur résultat (voir `hubio-core`, module `apps`). Ce module ne
//! donne que la forme des arguments et les capabilities exigées.
//!
//! Une app créée ne reçoit **aucun** droit tant que l'utilisateur ne les a
//! pas approuvés depuis l'accueil : créer une app ne touche donc à aucune
//! donnée de l'utilisateur.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::task::NoArgs;
use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

/// Ce qu'une app peut demander, le SDK, et les apps déjà générées.
pub const APP_CATALOG_TOOL: &str = "app_catalog";
/// The files of a generated app, to change it.
pub const APP_READ_TOOL: &str = "app_read";
/// Écrire (ou réécrire) une app.
pub const APP_CREATE_TOOL: &str = "app_create";

/// Fichiers d'une app au plus.
pub const MAX_APP_FILES: usize = 16;
/// Taille d'un fichier au plus (256 Kio).
pub const MAX_APP_FILE: usize = 256 * 1024;
/// Taille d'une app au plus (1 Mio).
pub const MAX_APP_SIZE: usize = 1024 * 1024;
/// Extensions acceptées : du code Web, rien d'exécutable par la machine.
pub const APP_EXTENSIONS: &[&str] = &["html", "css", "js", "mjs", "json", "svg", "txt", "md"];

/// Un fichier de l'app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AppFile {
    /// Relative path in the app, for example "index.html" or "app.js". No "..", no hidden folder.
    pub path: String,
    /// The file content (text).
    pub content: String,
}

/// Les arguments de `app_create`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AppDraft {
    /// The app's short name, in the user's language (e.g. "Dashboard").
    pub name: String,
    /// What the app does, in one sentence: the user reads it before approving its rights.
    pub description: String,
    /// The rights the app asks for, among those given by app_catalog (e.g. "tool:org.hubio.text-tools/text_stats:invoke", "fs:~/Downloads:list", "system:status:read", "task:*:read"). None if the app needs nothing.
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// The app's files. An "index.html" is required, loading the SDK by import from "hubio://sdk/hubio.js".
    pub files: Vec<AppFile>,
    /// To rewrite an app already generated: its identifier (e.g. "user.dashboard"). Absent for a new app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// The app's icon: the name of a Lucide icon that says what the app is about, among those of the SDK (e.g. "wallet", "flame", "book-open"). A rewrite without it keeps the app's icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The app publishes a preview for the hubs' overviews: what it shows, in a few words (e.g. "Last score"). The app then gives its card with `preview.set({...})` from the SDK. Absent: no preview (a rewrite keeps the app's current one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// The app shows what it is doing now in Pulse, the centre of the top bar (a timer, music playing, a long task): what it shows, in a few words (e.g. "Focus timer"). The app then calls `pulse.set({...})` from the SDK; the right `pulse:bar:show` is added. Absent: no Pulse activity (a rewrite keeps the app's current one); "" on a rewrite removes it and its right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulse: Option<String>,
}

impl AppDraft {
    /// Lit et vérifie la forme (le cœur vérifie le reste : droits, outils).
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let d: AppDraft = parse(args)?;
        let name = d.name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err(ToolError::Invalid(
                "the name is empty or too long (40 characters at most)".into(),
            ));
        }
        if d.description.trim().is_empty() || d.description.chars().count() > 300 {
            return Err(ToolError::Invalid(
                "the description is empty or too long (300 characters at most)".into(),
            ));
        }
        if d.files.is_empty() || d.files.len() > MAX_APP_FILES {
            return Err(ToolError::Invalid(format!(
                "between 1 and {MAX_APP_FILES} files are needed"
            )));
        }
        let mut total = 0;
        let mut seen = std::collections::BTreeSet::new();
        for f in &d.files {
            check_path(&f.path)?;
            if !seen.insert(f.path.as_str()) {
                return Err(ToolError::Invalid(format!("duplicate file: {}", f.path)));
            }
            if f.content.len() > MAX_APP_FILE {
                return Err(ToolError::Invalid(format!(
                    "{}: too big (256 KiB at most)",
                    f.path
                )));
            }
            total += f.content.len();
        }
        if total > MAX_APP_SIZE {
            return Err(ToolError::Invalid("app too big (1 MiB at most)".into()));
        }
        if !seen.contains("index.html") {
            return Err(ToolError::Invalid("index.html is missing".into()));
        }
        for c in &d.capabilities {
            c.parse::<Capability>()
                .map_err(|e| ToolError::Invalid(e.to_string()))?;
        }
        if let Some(label) = &d.preview {
            let n = label.trim().chars().count();
            if n == 0
                || n > hubio_manifest::PreviewSection::MAX_LABEL
                || label.chars().any(char::is_control)
            {
                return Err(ToolError::Invalid(format!(
                    "preview: 1 to {} characters, on one line",
                    hubio_manifest::PreviewSection::MAX_LABEL
                )));
            }
        }
        // Vide : retirer Pulse d'une app réécrite.
        if let Some(label) = d.pulse.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
            let n = label.chars().count();
            if n > hubio_manifest::PulseSection::MAX_LABEL || label.chars().any(char::is_control) {
                return Err(ToolError::Invalid(format!(
                    "pulse: 1 to {} characters, on one line",
                    hubio_manifest::PulseSection::MAX_LABEL
                )));
            }
        }
        if let Some(app) = &d.app
            && app.parse::<hubio_manifest::ComponentId>().is_err()
        {
            return Err(ToolError::Invalid(format!("invalid app identifier: {app}")));
        }
        Ok(d)
    }

    /// Les capabilities demandées, lues.
    pub fn capabilities(&self) -> Vec<Capability> {
        self.capabilities
            .iter()
            .filter_map(|c| c.parse().ok())
            .collect()
    }
}

/// Un chemin de fichier d'app : relatif, segments simples, extension connue.
pub fn check_path(path: &str) -> Result<(), ToolError> {
    let bad = |why: &str| ToolError::Invalid(format!("path “{path}”: {why}"));
    if path.is_empty() || path.len() > 120 {
        return Err(bad("empty or too long"));
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.len() > 3 {
        return Err(bad("too many folders (2 at most)"));
    }
    for s in &segments {
        if s.is_empty() || s.starts_with('.') {
            return Err(bad("empty or hidden segment"));
        }
        if !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(bad("ASCII letters, digits, - _ . only"));
        }
    }
    if segments == ["hubio.toml"] {
        return Err(bad("the manifest is written by the core"));
    }
    let ext = path.rsplit_once('.').map(|(_, e)| e).unwrap_or_default();
    if !APP_EXTENSIONS.contains(&ext) {
        return Err(bad(&format!(
            "extension refused (allowed: {})",
            APP_EXTENSIONS.join(", ")
        )));
    }
    Ok(())
}

fn create_any() -> Capability {
    Capability::new("app", "*", "create").expect("capability valide")
}

/// Rien à exécuter : le cœur remplace ce résultat.
fn computed_by_core() -> ToolRun {
    ToolRun {
        output: String::new(),
        labels: Labels::default(),
        undo: None,
    }
}

pub(crate) struct AppCatalog;

impl Tool for AppCatalog {
    fn name(&self) -> &'static str {
        APP_CATALOG_TOOL
    }
    fn description(&self) -> &'static str {
        "What an app can use: the tools it can call (name, description, argument schema, rights), the other possible rights, the SDK reference, and the apps already generated."
    }
    fn input_schema(&self) -> Value {
        schema_of::<NoArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("app", &["create"])
    }
    fn required(&self, _args: &Value) -> Result<Vec<Capability>, ToolError> {
        Ok(vec![create_any()])
    }
    fn run(&self, _ctx: &ToolContext, _args: &Value) -> Result<ToolRun, ToolError> {
        Ok(computed_by_core())
    }
}

/// The arguments of `app_read`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AppReadArgs {
    /// The identifier of a generated app (e.g. "user.dashboard").
    pub app: String,
}

pub(crate) struct AppRead;

impl Tool for AppRead {
    fn name(&self) -> &'static str {
        APP_READ_TOOL
    }
    fn description(&self) -> &'static str {
        "The files of a generated app as they are now, with its name, description and rights: call it before changing or fixing an app."
    }
    fn input_schema(&self) -> Value {
        schema_of::<AppReadArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("app", &["create"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: AppReadArgs = parse(args)?;
        Capability::new("app", &a.app, "create")
            .map(|c| vec![c])
            .map_err(|e| ToolError::Invalid(e.to_string()))
    }
    fn run(&self, _ctx: &ToolContext, _args: &Value) -> Result<ToolRun, ToolError> {
        Ok(computed_by_core())
    }
}

pub(crate) struct AppCreate;

impl Tool for AppCreate {
    fn name(&self) -> &'static str {
        APP_CREATE_TOOL
    }
    fn description(&self) -> &'static str {
        "Writes an app (HTML, CSS, JavaScript) into the generated apps folder, or rewrites an already generated app (app field). The app shows up on the home screen; it only gets its rights once the user has approved them. Returns the app's identifier."
    }
    fn input_schema(&self) -> Value {
        schema_of::<AppDraft>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("app", &["create"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let d = AppDraft::parse(args)?;
        match &d.app {
            None => Ok(vec![create_any()]),
            Some(id) => Capability::new("app", id, "create")
                .map(|c| vec![c])
                .map_err(|e| ToolError::Invalid(e.to_string())),
        }
    }
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        AppDraft::parse(args)?;
        Ok(computed_by_core())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn draft() -> Value {
        json!({
            "name": "Tableau de bord",
            "description": "L'heure, la batterie et les threads.",
            "capabilities": ["system:status:read", "task:*:read"],
            "files": [
                {"path": "index.html", "content": "<script type=module src=app.js></script>"},
                {"path": "app.js", "content": "import { clock } from 'hubio://sdk/hubio.js';"}
            ]
        })
    }

    #[test]
    fn a_valid_draft() {
        let d = AppDraft::parse(&draft()).unwrap();
        assert_eq!(d.capabilities().len(), 2);
        assert_eq!(
            AppCreate.required(&draft()).unwrap()[0].to_string(),
            "app:*:create"
        );
        let mut update = draft();
        update["app"] = json!("user.tableau-de-bord");
        assert_eq!(
            AppCreate.required(&update).unwrap()[0].to_string(),
            "app:user.tableau-de-bord:create"
        );
    }

    #[test]
    fn paths_are_refused() {
        for bad in [
            "../x.html",
            "/etc/passwd",
            ".cache/x.js",
            "a//b.js",
            "run.sh",
            "app.wasm",
            "hubio.toml",
            "a/b/c/d.js",
            "é.html",
            "",
        ] {
            assert!(check_path(bad).is_err(), "{bad}");
        }
        for good in ["index.html", "src/app.js", "assets/icon.svg", "style.css"] {
            check_path(good).unwrap();
        }
    }

    #[test]
    fn invalid_drafts_are_refused() {
        let mut d = draft();
        d["files"] = json!([{"path": "app.js", "content": ""}]);
        assert!(AppDraft::parse(&d).is_err(), "sans index.html");
        let mut d = draft();
        d["capabilities"] = json!(["n'importe quoi"]);
        assert!(AppDraft::parse(&d).is_err());
        let mut d = draft();
        d["files"][1]["content"] = json!("x".repeat(MAX_APP_FILE + 1));
        assert!(AppDraft::parse(&d).is_err());
        let mut d = draft();
        d["name"] = json!("  ");
        assert!(AppDraft::parse(&d).is_err());
    }
}
