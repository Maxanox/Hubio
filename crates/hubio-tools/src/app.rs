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
    /// Chemin relatif dans l'app, par exemple "index.html" ou "app.js". Pas de "..", pas de dossier caché.
    pub path: String,
    /// Le contenu du fichier (texte).
    pub content: String,
}

/// Les arguments de `app_create`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AppDraft {
    /// Le nom de l'app, court, dans la langue de l'utilisateur (ex. "Tableau de bord").
    pub name: String,
    /// Ce que fait l'app, en une phrase : l'utilisateur le lit avant d'approuver ses droits.
    pub description: String,
    /// Les droits que l'app demande, parmi ceux que donne app_catalog (ex. "tool:org.hubio.text-tools/text_stats:invoke", "fs:~/Downloads:list", "system:status:read", "task:*:read"). Aucun si l'app n'a besoin de rien.
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// Les fichiers de l'app. Il faut un "index.html", qui charge le SDK par import depuis "hubio://sdk/hubio.js".
    pub files: Vec<AppFile>,
    /// Pour réécrire une app déjà générée : son identifiant (ex. "user.tableau-de-bord"). Absent pour une nouvelle app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

impl AppDraft {
    /// Lit et vérifie la forme (le cœur vérifie le reste : droits, outils).
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let d: AppDraft = parse(args)?;
        let name = d.name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err(ToolError::Invalid(
                "le nom est vide ou trop long (40 caractères au plus)".into(),
            ));
        }
        if d.description.trim().is_empty() || d.description.chars().count() > 300 {
            return Err(ToolError::Invalid(
                "la description est vide ou trop longue (300 caractères au plus)".into(),
            ));
        }
        if d.files.is_empty() || d.files.len() > MAX_APP_FILES {
            return Err(ToolError::Invalid(format!(
                "il faut entre 1 et {MAX_APP_FILES} fichiers"
            )));
        }
        let mut total = 0;
        let mut seen = std::collections::BTreeSet::new();
        for f in &d.files {
            check_path(&f.path)?;
            if !seen.insert(f.path.as_str()) {
                return Err(ToolError::Invalid(format!(
                    "fichier en double : {}",
                    f.path
                )));
            }
            if f.content.len() > MAX_APP_FILE {
                return Err(ToolError::Invalid(format!(
                    "{} : trop gros (256 Kio au plus)",
                    f.path
                )));
            }
            total += f.content.len();
        }
        if total > MAX_APP_SIZE {
            return Err(ToolError::Invalid("app trop grosse (1 Mio au plus)".into()));
        }
        if !seen.contains("index.html") {
            return Err(ToolError::Invalid("il manque index.html".into()));
        }
        for c in &d.capabilities {
            c.parse::<Capability>()
                .map_err(|e| ToolError::Invalid(e.to_string()))?;
        }
        if let Some(app) = &d.app
            && app.parse::<hubio_manifest::ComponentId>().is_err()
        {
            return Err(ToolError::Invalid(format!(
                "identifiant d'app invalide : {app}"
            )));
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
    let bad = |why: &str| ToolError::Invalid(format!("chemin « {path} » : {why}"));
    if path.is_empty() || path.len() > 120 {
        return Err(bad("vide ou trop long"));
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.len() > 3 {
        return Err(bad("trop de dossiers (2 au plus)"));
    }
    for s in &segments {
        if s.is_empty() || s.starts_with('.') {
            return Err(bad("segment vide ou caché"));
        }
        if !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(bad("lettres ASCII, chiffres, - _ . seulement"));
        }
    }
    if segments == ["hubio.toml"] {
        return Err(bad("le manifeste est écrit par le cœur"));
    }
    let ext = path.rsplit_once('.').map(|(_, e)| e).unwrap_or_default();
    if !APP_EXTENSIONS.contains(&ext) {
        return Err(bad(&format!(
            "extension refusée (permises : {})",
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
        "Ce dont une app peut se servir : les outils qu'elle peut appeler (nom, description, schéma des arguments, droits), les autres droits possibles, la référence du SDK, et les apps déjà générées."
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

pub(crate) struct AppCreate;

impl Tool for AppCreate {
    fn name(&self) -> &'static str {
        APP_CREATE_TOOL
    }
    fn description(&self) -> &'static str {
        "Écrit une app (HTML, CSS, JavaScript) dans le dossier des apps générées, ou réécrit une app déjà générée (champ app). L'app apparaît dans l'accueil ; elle ne reçoit ses droits qu'une fois que l'utilisateur les a approuvés. Rend l'identifiant de l'app."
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
    fn un_brouillon_valide() {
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
    fn chemins_refuses() {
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
    fn brouillons_refuses() {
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
