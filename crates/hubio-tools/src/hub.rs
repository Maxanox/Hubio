//! Outils des hubs : un agent qui détient `hub:…` (Hubio) liste et
//! lit les hubs de l'utilisateur, en crée, y range des fichiers, des
//! notes, des apps, des vues et des agents, et y rattache ses tâches.
//!
//! Comme `component_*`, ces outils ne font rien eux-mêmes : le cœur, qui
//! garde les hubs (module `hubs` de `hubio-core`), agit avec les
//! mêmes méthodes que pour l'utilisateur, après la politique. Par défaut :
//! lister et lire sont autorisés, créer et modifier demandent l'accord de
//! l'utilisateur. Rattacher une tâche (`hub:<id>:attach`) lui donne les
//! accords du hub : c'est redemandé à chaque fois, aucun accord ne le
//! couvre. Ressortir un hub archivé reste à l'utilisateur. Aucun outil ne supprime un hub ni n'y donne d'accord :
//! c'est l'utilisateur seul.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const LIST_TOOL: &str = "hub_list";
pub const GET_TOOL: &str = "hub_get";
pub const CREATE_TOOL: &str = "hub_create";
pub const UPDATE_TOOL: &str = "hub_update";
pub const ADD_TOOL: &str = "hub_add";
pub const REMOVE_TOOL: &str = "hub_remove";
pub const ATTACH_TOOL: &str = "hub_attach_task";
/// Hubio writes to its own conversation in another hub.
pub const MESSAGE_TOOL: &str = "hub_message";

/// Longest message to another hub.
pub const MAX_MESSAGE_CHARS: usize = 4000;
/// Stands for Hubio Omniscient (outside any hub) in the scope of
/// `hub:<from>><to>:message`: `@` can't be in a hub identifier.
pub const OUTSIDE_HUBS: &str = "@omniscient";

/// Les noms de tous les outils des hubs.
pub const TOOLS: &[&str] = &[
    LIST_TOOL,
    GET_TOOL,
    CREATE_TOOL,
    UPDATE_TOOL,
    ADD_TOOL,
    REMOVE_TOOL,
    ATTACH_TOOL,
    MESSAGE_TOOL,
];

/// Un identifiant de hub valide : minuscules, chiffres et tirets, comme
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
            "invalid hub identifier: {id}; call hub_list for the list"
        )))
    }
}

/// Les arguments de `hub_get`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HubRef {
    /// Hub identifier, as given by hub_list (e.g. "trip-to-lisbon").
    pub hub: String,
}

impl HubRef {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let r: HubRef = parse(args)?;
        check_id(&r.hub)?;
        Ok(r)
    }
}

/// Les arguments de `hub_create`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateArgs {
    /// A short name, in the user's language (e.g. "Trip to Lisbon").
    pub name: String,
    /// One sentence on what the user does there (optional). Dates as the user said them: no year of your own.
    #[serde(default)]
    pub description: String,
}

impl CreateArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: CreateArgs = parse(args)?;
        if a.name.trim().is_empty() {
            return Err(ToolError::Invalid("the name is empty".into()));
        }
        Ok(a)
    }
}

/// Les arguments de `hub_update`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateArgs {
    /// Hub identifier.
    pub hub: String,
    /// New name (optional).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// New description (optional).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// true to archive the hub (optional; only the user can bring it back).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    /// REPLACES the whole overview, in order (optional; [] goes back to the template): only when the user asks to rearrange it or to remove blocks. To show one more thing, use add_blocks. Each block: {"kind": "member"|"resources"|"threads"|"agents"|"apps"|"agenda"|"web", "member": {"kind", "target"} for "member" only, "size": "small"|"wide"|"tall"|"large"}. A "member" block shows a member already in the hub (an app's block shows its preview if the app has one); "agenda" what is planned in the hub; "web" its Web pages. hub_get's "overview" is what the overview shows now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<Vec<Value>>,
    /// Blocks to ADD at the end of the overview, keeping every block already there (optional; same form as blocks). The usual way to show something more, e.g. an app's preview: [{"kind": "member", "member": {"kind": "app", "target": "<app id>"}, "size": "wide"}].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_blocks: Option<Vec<Value>>,
}

impl UpdateArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: UpdateArgs = parse(args)?;
        check_id(&a.hub)?;
        Ok(a)
    }
}

/// Les arguments de `hub_add` et `hub_remove`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MemberArgs {
    /// Hub identifier.
    pub hub: String,
    /// What to add: "file" (file or folder under ~), "doc" (tags a document of the Docs app, a Markdown file of ~/Documents/Docs, with the hub: the hub's Docs tab shows it, a doc can be in several hubs; a .md elsewhere is a "file"), "app", "view" (an app's view, "<app>#<view>") or "agent".
    pub kind: String,
    /// The path ("~/Documents/Lisbon/flight.pdf") or the identifier ("org.hubio.docs").
    pub target: String,
}

impl MemberArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: MemberArgs = parse(args)?;
        check_id(&a.hub)?;
        if !matches!(a.kind.as_str(), "file" | "doc" | "app" | "view" | "agent") {
            return Err(ToolError::Invalid(format!(
                "unknown kind “{}”: file, doc, app, view or agent",
                a.kind
            )));
        }
        if a.target.trim().is_empty() {
            return Err(ToolError::Invalid("target is empty".into()));
        }
        Ok(a)
    }
}

/// Les arguments de `hub_attach_task`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AttachArgs {
    /// Hub identifier.
    pub hub: String,
    /// The task number: yours, or a thread you started.
    pub task: u64,
}

impl AttachArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: AttachArgs = parse(args)?;
        check_id(&a.hub)?;
        Ok(a)
    }
}

/// The arguments of `hub_message`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MessageArgs {
    /// The other hub's identifier, as os_search or hub_list gives it (e.g. "trip-to-lisbon").
    pub hub: String,
    /// What you ask or tell there, in the user's language. The user reads these exact words before they are sent. That conversation knows nothing of this one: say everything it needs (names, dates, what you expect back).
    pub message: String,
}

impl MessageArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let mut a: MessageArgs = parse(args)?;
        check_id(&a.hub)?;
        a.message = a.message.trim().to_owned();
        if a.message.is_empty() {
            return Err(ToolError::Invalid("the message is empty".into()));
        }
        if a.message.chars().count() > MAX_MESSAGE_CHARS {
            return Err(ToolError::Invalid(format!(
                "the message is too long ({MAX_MESSAGE_CHARS} characters at most)"
            )));
        }
        Ok(a)
    }
}

/// The right to write from one conversation to another:
/// `hub:<from>><to>:message`. Both ends are in the scope, so that "Always"
/// covers this pair and this direction only.
pub fn message_capability(from: Option<&str>, to: &str) -> Result<Capability, ToolError> {
    cap(&format!("{}>{to}", from.unwrap_or(OUTSIDE_HUBS)), "message")
}

fn cap(scope: &str, action: &str) -> Result<Capability, ToolError> {
    Capability::new("hub", scope, action).map_err(|e| ToolError::Invalid(e.to_string()))
}

fn computed_by_core() -> ToolRun {
    ToolRun {
        output: String::new(),
        labels: Labels::default(),
        undo: None,
    }
}

/// Un outil des hubs : son nom, son action, sa description, le type de
/// ses arguments et la portée de la capability qu'il exige.
macro_rules! hub_tool {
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
                ("hub", &[$action])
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

/// `hub_list` n'a pas d'argument.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

impl NoArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        parse(args)
    }
}

hub_tool!(
    HubList,
    LIST_TOOL,
    "list",
    ToolEffect::Read,
    NoArgs,
    "Lists the user's hubs (their places of work: a trip, a project…) with their identifier, their name and the number of their members and tasks.",
    |_a| String::from("*")
);
hub_tool!(
    HubGet,
    GET_TOOL,
    "read",
    ToolEffect::Read,
    HubRef,
    "Shows a hub: its members (files, docs, apps, views, agents), its tasks and threads, and the approvals the user has given there. A doc is a document of the Docs app: call it a doc, never a note.",
    |a| a.hub
);
hub_tool!(
    HubCreate,
    CREATE_TOOL,
    "create",
    ToolEffect::Write,
    CreateArgs,
    "Creates an empty hub, after the user's approval. Returns its identifier.",
    |_a| String::from("new")
);
hub_tool!(
    HubUpdate,
    UPDATE_TOOL,
    "update",
    ToolEffect::Write,
    UpdateArgs,
    "Renames, describes, archives a hub, adds blocks to its overview (add_blocks) or rearranges it (blocks), after the user's approval. Only the user can bring back an archived hub.",
    |a| a.hub
);
hub_tool!(
    HubAdd,
    ADD_TOOL,
    "update",
    ToolEffect::Write,
    MemberArgs,
    "Puts a file, a doc (a document of the Docs app), an app, a view or an agent in a hub, after the user's approval. It's only a link: nothing is moved. A file or a view belongs to one hub only; a doc can be in several.",
    |a| a.hub
);
hub_tool!(
    HubRemove,
    REMOVE_TOOL,
    "update",
    ToolEffect::Write,
    MemberArgs,
    "Removes a member from a hub, after the user's approval. The file, app or agent stays intact.",
    |a| a.hub
);
hub_tool!(
    HubAttachTask,
    ATTACH_TOOL,
    "attach",
    ToolEffect::Write,
    AttachArgs,
    "Attaches your task, or a thread you started, to a hub (with its threads, and the files it made), after the user's approval, asked every time: it gets the hub's approvals. A task or thread already in another hub can only be moved by the user.",
    |a| a.hub
);

// The core replaces this right with the one of the pair of hubs
// ([`message_capability`]): it alone knows where the task was asked.
hub_tool!(
    HubMessage,
    MESSAGE_TOOL,
    "message",
    ToolEffect::Write,
    MessageArgs,
    "Sends a message to your own conversation in another hub, to ask it something or have something done there, with that hub's content and approvals. The user sees the exact message and approves it (once, or always from here to there). The answer comes back to you here by itself, later: end your reply after sending. One message per hub in a reply.",
    |a| a.hub
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn required_rights() {
        let caps = |t: &dyn Tool, v: Value| -> Vec<String> {
            t.required(&v)
                .unwrap()
                .iter()
                .map(|c| c.to_string())
                .collect()
        };
        assert_eq!(caps(&HubList, json!({})), ["hub:*:list"]);
        assert_eq!(
            caps(&HubGet, json!({"hub": "voyage-lisbonne"})),
            ["hub:voyage-lisbonne:read"]
        );
        assert_eq!(
            caps(&HubCreate, json!({"name": "Lisbonne"})),
            ["hub:new:create"]
        );
        assert_eq!(
            caps(
                &HubAdd,
                json!({"hub": "lisbonne", "kind": "doc", "target": "~/Documents/Docs/L.md"})
            ),
            ["hub:lisbonne:update"]
        );
        assert_eq!(
            caps(&HubAttachTask, json!({"hub": "lisbonne", "task": 3})),
            ["hub:lisbonne:attach"]
        );
        assert_eq!(
            message_capability(Some("maths"), "lisbonne")
                .unwrap()
                .to_string(),
            "hub:maths>lisbonne:message"
        );
        assert!(
            HubMessage
                .required(&json!({"hub": "a", "message": "  "}))
                .is_err()
        );
        // Identifiants réservés ou mal formés, kind inconnu.
        for bad in ["new", "*", "../x", "Lisbonne", "-a", ""] {
            assert!(HubGet.required(&json!({"hub": bad})).is_err(), "{bad}");
        }
        assert!(
            HubAdd
                .required(&json!({"hub": "a", "kind": "folder", "target": "~/x"}))
                .is_err()
        );
        assert!(HubCreate.required(&json!({"name": "  "})).is_err());
    }
}
