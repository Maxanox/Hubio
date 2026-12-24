//! Les widgets que Hubio crée, sans app (W4, docs/widgets.md) : l'agent
//! qui fait les widgets vérifie une carte (`widget_check`), la pose sur le
//! Home (`widget_save`) ou l'enlève (`widget_delete`).
//!
//! Comme `home_*`, ces outils ne font rien eux-mêmes : le cœur garde les
//! widgets et vérifie chaque carte (briques, contraste, bornes). Un widget
//! n'est que des données : jamais de code, aucun accès aux fichiers. Créer
//! est permis par défaut (`widget:*:create`), comme écrire une app générée :
//! rien de l'utilisateur n'est touché et tout s'enlève.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const CHECK_TOOL: &str = "widget_check";
pub const SAVE_TOOL: &str = "widget_save";
pub const DELETE_TOOL: &str = "widget_delete";
pub const ICONS_TOOL: &str = "icon_search";

/// Les noms de tous les outils des widgets.
pub const TOOLS: &[&str] = &[CHECK_TOOL, SAVE_TOOL, DELETE_TOOL, ICONS_TOOL];

/// Longueur du nom d'un widget, au plus (en caractères).
pub const MAX_NAME: usize = 40;
/// Longueur de la demande gardée, au plus (en caractères).
pub const MAX_REQUEST: usize = 500;

/// Les arguments de `widget_check`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckArgs {
    #[schemars(schema_with = "card_schema")]
    pub card: Value,
}

/// Le schéma d'une carte : un texte JSON. Essais avec Gemini Flash-Lite
/// (2026-12-16, météo de Valence) : une carte sans type arrive avec `view`
/// en texte JSON, mais cassé un coup sur deux ; un arbre typé « object » est
/// vidé par le décodage contraint de Gemini (`children: [0, false]`) ; la
/// carte entière en texte réussit en deux appels, trois fois sur trois. Le
/// cœur accepte aussi un objet (d'autres modèles l'envoient ainsi), remet
/// d'aplomb ce qui arrive de travers (`user_widgets::lenient`) et vérifie
/// le reste.
fn card_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::Schema::try_from(serde_json::json!({
        "type": "string",
        "description": "The widget card as JSON text: one object with view (the root brick, {\"type\": \"stack\", \"children\": [...]}), views (S, M, L), title, value, caption, items, expires_ms, timeline, relevance (docs/widgets.md). Write the whole object, every brick out. No actions, no item, no error: a widget without an app only shows."
    }))
    .expect("un objet")
}

impl CheckArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        parse(args)
    }
}

/// Searches in one call of `icon_search`, at most.
pub const MAX_ICON_QUERIES: usize = 8;

/// The arguments of `icon_search`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IconSearchArgs {
    /// What each icon should show, in English, one thing per entry: ["guitar", "sheet music", "practice"]. 1 to 8.
    pub queries: Vec<String>,
}

impl IconSearchArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: IconSearchArgs = parse(args)?;
        if a.queries.is_empty() || a.queries.len() > MAX_ICON_QUERIES {
            return Err(ToolError::Invalid(format!(
                "queries: 1 to {MAX_ICON_QUERIES}"
            )));
        }
        if a.queries.iter().any(|q| q.chars().count() > 80) {
            return Err(ToolError::Invalid(
                "queries: a few words each, 80 characters at most".into(),
            ));
        }
        Ok(a)
    }
}

/// Les arguments de `widget_save`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveArgs {
    /// To update a widget you made before: its id (from a previous widget_save). Leave it out to make a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Its name, a few words the user reads in Edit Home ("Lisbon trip countdown").
    pub name: String,
    /// The user's request, in their words, kept so the widget can be remade or refreshed later.
    pub request: String,
    #[schemars(schema_with = "card_schema")]
    pub card: Value,
    /// The size it starts at on the Home: "S", "M" (default) or "L". Ignored on an update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
}

impl SaveArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: SaveArgs = parse(args)?;
        let n = a.name.trim().chars().count();
        if n == 0 || n > MAX_NAME {
            return Err(ToolError::Invalid(format!(
                "name: 1 to {MAX_NAME} characters"
            )));
        }
        let r = a.request.trim().chars().count();
        if r == 0 || r > MAX_REQUEST {
            return Err(ToolError::Invalid(format!(
                "request: 1 to {MAX_REQUEST} characters, the user's words"
            )));
        }
        if a.size
            .as_deref()
            .is_some_and(|s| !matches!(s, "S" | "M" | "L"))
        {
            return Err(ToolError::Invalid("size: S, M or L".into()));
        }
        Ok(a)
    }
}

/// Les arguments de `widget_delete`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteArgs {
    /// The id of a widget you made (widget_save gave it).
    pub id: String,
}

impl DeleteArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        parse(args)
    }
}

fn create_any() -> Result<Capability, ToolError> {
    Capability::new("widget", "*", "create").map_err(|e| ToolError::Invalid(e.to_string()))
}

/// Ce que demande chaque outil : vérifier ne change rien (`widget:*:read`,
/// une lecture, permise même à une tâche non fiable) ; créer ou mettre à jour,
/// `widget:*:create` ; enlever, `widget:<id>:remove` (demandé à
/// l'utilisateur par défaut).
fn required(tool: &str, args: &Value) -> Result<Vec<Capability>, ToolError> {
    match tool {
        CHECK_TOOL | ICONS_TOOL => Capability::new("widget", "*", "read")
            .map(|c| vec![c])
            .map_err(|e| ToolError::Invalid(e.to_string())),
        DELETE_TOOL => {
            let a = DeleteArgs::parse(args)?;
            Capability::new("widget", &a.id, "remove")
                .map(|c| vec![c])
                .map_err(|e| ToolError::Invalid(e.to_string()))
        }
        _ => Ok(vec![create_any()?]),
    }
}

macro_rules! widget_tool {
    ($ty:ident, $name:expr, $effect:expr, $args:ty, $desc:literal) => {
        pub(crate) struct $ty;

        impl Tool for $ty {
            fn name(&self) -> &'static str {
                $name
            }
            fn description(&self) -> &'static str {
                $desc
            }
            fn input_schema(&self) -> Value {
                schema_of::<$args>()
            }
            fn effect(&self) -> ToolEffect {
                $effect
            }
            fn needs(&self) -> (&'static str, &'static [&'static str]) {
                match $name {
                    CHECK_TOOL | ICONS_TOOL => ("widget", &["read"]),
                    DELETE_TOOL => ("widget", &["remove"]),
                    _ => ("widget", &["create"]),
                }
            }
            fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
                <$args>::parse(args)?;
                required($name, args)
            }
            fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
                <$args>::parse(args)?;
                Ok(ToolRun {
                    output: String::new(),
                    labels: Labels::default(),
                    undo: None,
                })
            }
        }
    };
}

widget_tool!(
    WidgetCheck,
    CHECK_TOOL,
    ToolEffect::Read,
    CheckArgs,
    "Checks a widget card without saving it: every fault (unknown brick, contrast too low, too many bricks…) with where it is, or ok with what each size (S, M, L) will draw. Call it before widget_save, and fix every fault."
);
widget_tool!(
    IconSearch,
    ICONS_TOOL,
    ToolEffect::Read,
    IconSearchArgs,
    "Finds icons by what they show, among all of Lucide and Phosphor (about 3,700). Returns the names to use in an icon brick, a widget action or an app."
);
widget_tool!(
    WidgetSave,
    SAVE_TOOL,
    ToolEffect::Write,
    SaveArgs,
    "Saves a widget you made (no app behind it) and puts it on the user's Home, or updates one you made before (id). The card is checked like widget_check: a card with faults is refused. Returns its id."
);
widget_tool!(
    WidgetDelete,
    DELETE_TOOL,
    ToolEffect::Write,
    DeleteArgs,
    "Deletes a widget you made (and takes it off the Home). Only when the user asks; the user approves it."
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn arguments_are_parsed() {
        let ok = json!({"name": "Lisbon", "request": "a countdown to Lisbon", "card": {"value": "12 days"}});
        assert!(SaveArgs::parse(&ok).is_ok());
        let mut bad = ok.clone();
        bad["name"] = json!("");
        assert!(SaveArgs::parse(&bad).is_err());
        let mut bad = ok.clone();
        bad["size"] = json!("XL");
        assert!(SaveArgs::parse(&bad).is_err());
        assert!(DeleteArgs::parse(&json!({})).is_err());
    }
}
