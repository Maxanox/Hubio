//! Outils du catalogue de l'OS : un agent qui détient `os:*:read` (Hubio)
//! cherche dans tout ce que l'OS contient (hubs, apps, agents, services,
//! threads, fichiers, notes, texte des conversations) et suit les liens
//! entre ces choses ; avec `os:*:open`, il en ouvre une.
//!
//! Comme `hub_*`, ces outils ne font rien eux-mêmes : le cœur, qui garde le
//! catalogue (module `catalog` de `hubio-core`), répond, après la
//! politique. Chaque chose est nommée par un identifiant opaque (`id`) :
//! ce qui n'est pas fiable (un fichier téléchargé, ce qu'un agent a écrit)
//! n'est rendu que par cet identifiant, sans son nom. `os_open` exige en
//! plus le droit de lire ce qu'il ouvre (`fs:<chemin>:read` pour un fichier
//! ou une note, `hub:<id>:read` pour un hub) : c'est le cœur qui le calcule,
//! d'après le catalogue.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const SEARCH_TOOL: &str = "os_search";
pub const RELATED_TOOL: &str = "os_related";
pub const OPEN_TOOL: &str = "os_open";

/// Les noms de tous les outils du catalogue.
pub const TIMELINE_TOOL: &str = "os_timeline";
pub const TOOLS: &[&str] = &[SEARCH_TOOL, RELATED_TOOL, OPEN_TOOL, TIMELINE_TOOL];

/// Les genres qu'on peut demander.
pub const KINDS: &[&str] = &[
    "hub",
    "app",
    "agent",
    "service",
    "thread",
    "file",
    "doc",
    "item",
    "conversation",
    "page",
];

fn check_kinds(kinds: &[String]) -> Result<(), ToolError> {
    for k in kinds {
        if !KINDS.contains(&k.as_str()) {
            return Err(ToolError::Invalid(format!(
                "unknown kind: {k}; one of {}",
                KINDS.join(", ")
            )));
        }
    }
    Ok(())
}

/// Un identifiant du catalogue : l'identifiant opaque qu'il rend (`x` et
/// seize chiffres hexadécimaux), ou une référence `kind:key` (`hub:maths`).
fn check_id(id: &str) -> Result<(), ToolError> {
    if id.trim().is_empty() || id.len() > 600 {
        return Err(ToolError::Invalid(
            "id is empty or too long: give an id returned by os_search".into(),
        ));
    }
    Ok(())
}

/// The arguments of `os_search`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchArgs {
    /// Words to look for in names, descriptions and conversations. Leave
    /// out to list the most recent things.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Kinds wanted: hub, app, agent, service, thread, file, doc (a document of the Docs app), item
    /// (something an app made findable), conversation, page (a Web page
    /// open in a hub's Web tab). Leave out for all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<String>>,
    /// Only what this hub contains (hub identifier, e.g. "trip-to-lisbon").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<String>,
    /// How many results at most (default 12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

impl SearchArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: SearchArgs = parse(args)?;
        check_kinds(a.kinds.as_deref().unwrap_or_default())?;
        if a.query.as_deref().is_some_and(|q| q.len() > 400) {
            return Err(ToolError::Invalid("query is too long".into()));
        }
        Ok(a)
    }
}

/// The arguments of `os_related`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RelatedArgs {
    /// The id of a thing, as returned by os_search.
    pub id: String,
    /// Only one kind of link: contains, tags, has_thread, has_page, runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    /// Only linked things of these kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<String>>,
}

impl RelatedArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: RelatedArgs = parse(args)?;
        check_id(&a.id)?;
        check_kinds(a.kinds.as_deref().unwrap_or_default())?;
        Ok(a)
    }
}

/// The arguments of `os_timeline`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TimelineArgs {
    /// Only what happened in the last N hours (e.g. 24 for the last day).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_hours: Option<u32>,
    /// Only what happened more than N hours ago (with last_hours: a window,
    /// e.g. last_hours 48 and until_hours 24 for the day before).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_hours: Option<u32>,
    /// Only kinds of events, e.g. tool_called, decision, task_created,
    /// task_completed, hub_member_added, opened (the user opened an app or
    /// a hub). Leave out for all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<Vec<String>>,
    /// Only what this actor did: "user", "core", or a component id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    /// Only what happened in this thread (its number).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u64>,
    /// Only what happened in this hub (hub identifier).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<String>,
    /// Only what touched this file or doc (an id returned by os_search).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// How many events at most (30 by default, 100 at most), newest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

impl TimelineArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: TimelineArgs = parse(args)?;
        if let Some(id) = &a.item {
            check_id(id)?;
        }
        let short = |s: &Option<String>| s.as_ref().is_none_or(|s| s.len() <= 200);
        if !short(&a.actor) || !short(&a.hub) || a.types.as_ref().is_some_and(|t| t.len() > 20) {
            return Err(ToolError::Invalid("a filter is too long".into()));
        }
        Ok(a)
    }
}

/// The arguments of `os_open`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenArgs {
    /// The id of a thing, as returned by os_search or os_related (like
    /// x3f2a91c04b7d5e60). A thread's number also works.
    pub id: String,
}

impl OpenArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: OpenArgs = parse(args)?;
        check_id(&a.id)?;
        Ok(a)
    }
}

/// Le droit de chercher dans le catalogue.
pub fn read_capability() -> Capability {
    Capability::new("os", "*", "read").expect("capability valide")
}

/// Le droit de chercher dans ce que sa tâche laisse voir (l'agent d'un
/// thread) : le hub de la tâche et les fichiers qu'il peut lire.
/// `os:*:read` le couvre.
pub fn task_read_capability() -> Capability {
    Capability::new("os", "task", "read").expect("capability valide")
}

/// Le droit d'ouvrir une chose du catalogue (en plus de celui de la lire).
pub fn open_capability() -> Capability {
    Capability::new("os", "*", "open").expect("capability valide")
}

fn computed_by_core() -> ToolRun {
    ToolRun {
        output: String::new(),
        labels: Labels::default(),
        undo: None,
    }
}

macro_rules! os_tool {
    ($ty:ident, $name:expr, $action:literal, $cap:expr, $args:ty, $desc:literal) => {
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
                ToolEffect::Read
            }
            fn needs(&self) -> (&'static str, &'static [&'static str]) {
                ("os", &[$action])
            }
            fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
                <$args>::parse(args)?;
                Ok(vec![$cap])
            }
            fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
                <$args>::parse(args)?;
                Ok(computed_by_core())
            }
        }
    };
}

os_tool!(
    OsSearch,
    SEARCH_TOOL,
    "read",
    read_capability(),
    SearchArgs,
    "Searches, in one call, everything you are allowed to see in the OS: hubs, apps, agents, services, threads, files, docs (documents of the Docs app: call them docs, never notes), the text inside docs and text files, and past conversations (the main assistant sees all of it; an agent working in a thread sees its hub and the folders it can read). Filter by words, by kind and by hub (\"every doc and file of this hub\"). Each result has an id for os_related and os_open; one found by what it says inside has match \"content\": open it to read it. A result marked untrusted comes without its name: cite it with <Item id=\"…\"/>."
);
os_tool!(
    OsRelated,
    RELATED_TOOL,
    "read",
    read_capability(),
    RelatedArgs,
    "Follows the links of one thing, both ways, within what you are allowed to see: what a hub contains, which hub holds a file or a doc and, for the main assistant, the threads of a hub or of an agent."
);
os_tool!(
    OsTimeline,
    TIMELINE_TOOL,
    "read",
    read_capability(),
    TimelineArgs,
    "Tells what happened in the OS and when, newest first: what agents did (tool calls, decisions, threads started and finished), what changed in hubs, what the user opened. Filter by time (last_hours, until_hours; times are UTC), kind, actor, thread, hub, or one file or doc (item). Each event gives facts only: time, kind, actor, thread, hub, tool, decision, and the id of the thing touched (cite it with <Item id=\"…\"/>)."
);
// Le cœur ajoute le droit de lire ce qui est ouvert (voir l'en-tête).
os_tool!(
    OsOpen,
    OPEN_TOOL,
    "open",
    open_capability(),
    OpenArgs,
    "Opens one thing found by os_search: the text of a doc or a file, the content of a hub, the exchanges of a thread (with what it found), the description of an app or an agent, a Web page of a hub (its address, and its text if the user opened you over it). Give the id from os_search or os_related, or a thread's number; never make one up."
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rights_and_arguments() {
        let caps = |t: &dyn Tool, v: Value| -> Vec<String> {
            t.required(&v)
                .unwrap()
                .iter()
                .map(|c| c.to_string())
                .collect()
        };
        assert_eq!(caps(&OsSearch, json!({})), ["os:*:read"]);
        assert_eq!(
            caps(
                &OsSearch,
                json!({"query": "riemann", "kinds": ["doc"], "hub": "maths"})
            ),
            ["os:*:read"]
        );
        assert_eq!(
            caps(&OsRelated, json!({"id": "x0123456789abcdef"})),
            ["os:*:read"]
        );
        assert_eq!(caps(&OsOpen, json!({"id": "hub:maths"})), ["os:*:open"]);
        assert!(OsSearch.required(&json!({"kinds": ["secret"]})).is_err());
        assert!(OsOpen.required(&json!({"id": " "})).is_err());
        assert!(OsOpen.required(&json!({})).is_err());
        // Visible seulement de qui déclare le droit.
        let declared = vec![read_capability()];
        assert!(OsSearch.visible_to(&declared));
        assert!(!OsOpen.visible_to(&declared));
    }
}
