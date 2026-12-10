//! Outils des contextes : un agent qui détient `context:…` (Hubio) liste et
//! lit les contextes de l'utilisateur, en crée, y range des fichiers, des
//! notes, des apps, des vues et des agents, et y rattache ses tâches.
//!
//! Comme `component_*`, ces outils ne font rien eux-mêmes : le cœur, qui
//! garde les contextes (module `contexts` de `hubio-core`), agit avec les
//! mêmes méthodes que pour l'utilisateur, après la politique. Par défaut :
//! lister et lire sont autorisés, créer et modifier demandent l'accord de
//! l'utilisateur. Rattacher une tâche (`context:<id>:attach`) lui donne les
//! accords du contexte : c'est redemandé à chaque fois, aucun accord ne le
//! couvre. Ressortir un contexte archivé reste à l'utilisateur. Aucun outil ne supprime un contexte ni n'y donne d'accord :
//! c'est l'utilisateur seul.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const LIST_TOOL: &str = "context_list";
pub const GET_TOOL: &str = "context_get";
pub const CREATE_TOOL: &str = "context_create";
pub const UPDATE_TOOL: &str = "context_update";
pub const ADD_TOOL: &str = "context_add";
pub const REMOVE_TOOL: &str = "context_remove";
pub const ATTACH_TOOL: &str = "context_attach_task";

/// Les noms de tous les outils des contextes.
pub const TOOLS: &[&str] = &[
    LIST_TOOL,
    GET_TOOL,
    CREATE_TOOL,
    UPDATE_TOOL,
    ADD_TOOL,
    REMOVE_TOOL,
    ATTACH_TOOL,
];

/// Un identifiant de contexte valide : minuscules, chiffres et tirets, comme
/// le cœur les choisit. `new` et `*` sont réservés aux capabilities.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id != "new"
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.starts_with('-')
}

fn check_id(id: &str) -> Result<(), ToolError> {
    if valid_id(id) {
        Ok(())
    } else {
        Err(ToolError::Invalid(format!(
            "identifiant de contexte invalide : {id} ; appeler context_list pour la liste"
        )))
    }
}

/// Les arguments de `context_get`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContextRef {
    /// Identifiant du contexte, tel que le donne context_list (ex. "voyage-lisbonne").
    pub context: String,
}

impl ContextRef {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let r: ContextRef = parse(args)?;
        check_id(&r.context)?;
        Ok(r)
    }
}

/// Les arguments de `context_create`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateArgs {
    /// Un nom court, dans la langue de l'utilisateur (ex. "Voyage à Lisbonne").
    pub name: String,
    /// Une phrase sur ce que l'utilisateur y fait (facultatif).
    #[serde(default)]
    pub description: String,
}

impl CreateArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: CreateArgs = parse(args)?;
        if a.name.trim().is_empty() {
            return Err(ToolError::Invalid("le nom est vide".into()));
        }
        Ok(a)
    }
}

/// Les arguments de `context_update`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateArgs {
    /// Identifiant du contexte.
    pub context: String,
    /// Nouveau nom (facultatif).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Nouvelle description (facultatif).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// true pour archiver le contexte (facultatif ; seul l'utilisateur le ressort).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
}

impl UpdateArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: UpdateArgs = parse(args)?;
        check_id(&a.context)?;
        Ok(a)
    }
}

/// Les arguments de `context_add` et `context_remove`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MemberArgs {
    /// Identifiant du contexte.
    pub context: String,
    /// Ce que l'on range : "file" (fichier ou dossier sous ~), "note" (note Markdown sous ~), "app", "view" (vue d'une app, "<app>#<vue>") ou "agent".
    pub kind: String,
    /// Le chemin ("~/Documents/Lisbonne/vol.pdf") ou l'identifiant ("org.hubio.notes").
    pub target: String,
}

impl MemberArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: MemberArgs = parse(args)?;
        check_id(&a.context)?;
        if !matches!(a.kind.as_str(), "file" | "note" | "app" | "view" | "agent") {
            return Err(ToolError::Invalid(format!(
                "kind « {} » inconnu : file, note, app, view ou agent",
                a.kind
            )));
        }
        if a.target.trim().is_empty() {
            return Err(ToolError::Invalid("target est vide".into()));
        }
        Ok(a)
    }
}

/// Les arguments de `context_attach_task`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AttachArgs {
    /// Identifiant du contexte.
    pub context: String,
    /// Le numéro de la tâche : la tienne, ou un thread que tu as lancé.
    pub task: u64,
}

impl AttachArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: AttachArgs = parse(args)?;
        check_id(&a.context)?;
        Ok(a)
    }
}

fn cap(scope: &str, action: &str) -> Result<Capability, ToolError> {
    Capability::new("context", scope, action).map_err(|e| ToolError::Invalid(e.to_string()))
}

fn computed_by_core() -> ToolRun {
    ToolRun {
        output: String::new(),
        labels: Labels::default(),
        undo: None,
    }
}

/// Un outil des contextes : son nom, son action, sa description, le type de
/// ses arguments et la portée de la capability qu'il exige.
macro_rules! context_tool {
    ($ty:ident, $name:expr, $action:literal, $effect:expr, $args:ty, $desc:literal, |$a:ident| $scope:expr) => {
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
                ("context", &[$action])
            }
            fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
                let $a = <$args>::parse(args)?;
                Ok(vec![cap(&$scope, $action)?])
            }
            fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
                <$args>::parse(args)?;
                Ok(computed_by_core())
            }
        }
    };
}

/// `context_list` n'a pas d'argument.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

impl NoArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        parse(args)
    }
}

context_tool!(
    ContextList,
    LIST_TOOL,
    "list",
    ToolEffect::Read,
    NoArgs,
    "Liste les contextes de l'utilisateur (ses lieux de travail : un voyage, un projet…) avec leur identifiant, leur nom et le nombre de leurs membres et tâches.",
    |_a| String::from("*")
);
context_tool!(
    ContextGet,
    GET_TOOL,
    "read",
    ToolEffect::Read,
    ContextRef,
    "Montre un contexte : ses membres (fichiers, notes, apps, vues, agents), ses tâches et threads, et les accords que l'utilisateur y a donnés.",
    |a| a.context
);
context_tool!(
    ContextCreate,
    CREATE_TOOL,
    "create",
    ToolEffect::Write,
    CreateArgs,
    "Crée un contexte vide, après l'accord de l'utilisateur. Rend son identifiant.",
    |_a| String::from("new")
);
context_tool!(
    ContextUpdate,
    UPDATE_TOOL,
    "update",
    ToolEffect::Write,
    UpdateArgs,
    "Renomme, décrit ou archive un contexte, après l'accord de l'utilisateur. Ressortir un contexte archivé, c'est l'utilisateur seul.",
    |a| a.context
);
context_tool!(
    ContextAdd,
    ADD_TOOL,
    "update",
    ToolEffect::Write,
    MemberArgs,
    "Range dans un contexte un fichier, une note, une app, une vue ou un agent, après l'accord de l'utilisateur. Ce n'est qu'un lien : rien n'est déplacé. Un fichier, une note ou une vue n'appartient qu'à un seul contexte.",
    |a| a.context
);
context_tool!(
    ContextRemove,
    REMOVE_TOOL,
    "update",
    ToolEffect::Write,
    MemberArgs,
    "Retire un membre d'un contexte, après l'accord de l'utilisateur. Le fichier, l'app ou l'agent restent intacts.",
    |a| a.context
);
context_tool!(
    ContextAttachTask,
    ATTACH_TOOL,
    "attach",
    ToolEffect::Write,
    AttachArgs,
    "Rattache ta tâche, ou un thread que tu as lancé, à un contexte (avec ses threads), après l'accord de l'utilisateur, demandé à chaque fois : elle reçoit les accords du contexte. Une tâche ou un thread déjà dans un autre contexte ne se déplace que par l'utilisateur.",
    |a| a.context
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn droits_exiges() {
        let caps = |t: &dyn Tool, v: Value| -> Vec<String> {
            t.required(&v)
                .unwrap()
                .iter()
                .map(|c| c.to_string())
                .collect()
        };
        assert_eq!(caps(&ContextList, json!({})), ["context:*:list"]);
        assert_eq!(
            caps(&ContextGet, json!({"context": "voyage-lisbonne"})),
            ["context:voyage-lisbonne:read"]
        );
        assert_eq!(
            caps(&ContextCreate, json!({"name": "Lisbonne"})),
            ["context:new:create"]
        );
        assert_eq!(
            caps(
                &ContextAdd,
                json!({"context": "lisbonne", "kind": "note", "target": "~/Documents/Notes/L.md"})
            ),
            ["context:lisbonne:update"]
        );
        assert_eq!(
            caps(
                &ContextAttachTask,
                json!({"context": "lisbonne", "task": 3})
            ),
            ["context:lisbonne:attach"]
        );
        // Identifiants réservés ou mal formés, kind inconnu.
        for bad in ["new", "*", "../x", "Lisbonne", "-a", ""] {
            assert!(
                ContextGet.required(&json!({"context": bad})).is_err(),
                "{bad}"
            );
        }
        assert!(
            ContextAdd
                .required(&json!({"context": "a", "kind": "folder", "target": "~/x"}))
                .is_err()
        );
        assert!(ContextCreate.required(&json!({"name": "  "})).is_err());
    }
}
