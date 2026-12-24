//! Outils du Home : Hubio lit la page Home, l'arrange et écrit son brief.
//!
//! Comme `hub_*`, ces outils ne font rien eux-mêmes : le cœur garde le Home
//! (module `home` de `hubio-core`) et agit après la politique. Le réglage de
//! l'utilisateur (« Let Hubio arrange my Home ») est son accord permanent :
//! la politique autorise `home:…` par défaut, et le cœur refuse ce que le
//! réglage ne permet pas. Les blocs épinglés ne bougent jamais, et chaque
//! changement se défait (`changes_undo`, ou « Undo » sur le Home).

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const GET_TOOL: &str = "home_get";
pub const ARRANGE_TOOL: &str = "home_arrange";
pub const BRIEF_TOOL: &str = "home_brief";

/// Les noms de tous les outils du Home.
pub const TOOLS: &[&str] = &[GET_TOOL, ARRANGE_TOOL, BRIEF_TOOL];

/// Points d'un brief, au plus.
pub const MAX_POINTS: usize = 6;
/// The line beside the greeting, at most (in characters): it stays on one line.
pub const MAX_GREETING: usize = 90;
/// Longueur d'une ligne du brief, au plus (en caractères).
pub const MAX_LINE: usize = 160;

/// `home_get` n'a pas d'argument.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

impl NoArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        parse(args)
    }
}

/// Un bloc du Home, tel que l'agent le pose.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Block {
    /// The block's kind, as home_get lists it ("today", "game", "hubs"…).
    pub kind: String,
    /// "S", "M" or "L", among the sizes home_get allows for this kind.
    pub size: String,
}

/// Les arguments de `home_arrange`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArrangeArgs {
    /// ALL the blocks of the Home, in order (the first is at the top left). Pinned blocks must stay exactly where home_get shows them, with the same size. A kind left out is hidden; a kind home_get lists as available but not shown is added.
    pub blocks: Vec<Block>,
    /// What you changed, in one short sentence (e.g. "Moved Games up"). The Home doesn't announce it: the user finds it in its menu.
    pub summary: String,
    /// Why, in a few words (e.g. "It's Friday evening"). Optional.
    #[serde(default)]
    pub reason: String,
}

impl ArrangeArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: ArrangeArgs = parse(args)?;
        if a.summary.trim().is_empty() {
            return Err(ToolError::Invalid(
                "summary is empty: say in one sentence what you changed".into(),
            ));
        }
        if a.summary.chars().count() > MAX_LINE || a.reason.chars().count() > MAX_LINE {
            return Err(ToolError::Invalid(format!(
                "summary and reason are {MAX_LINE} characters at most"
            )));
        }
        Ok(a)
    }
}

/// Un point du brief.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BriefPoint {
    /// One line (e.g. "Flight to Lisbon: the fare is held until 23:00").
    pub text: String,
    /// The thread this point is about, as home_get lists it (optional): the Home then shows its live progress and opens it on a click.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u64>,
    /// The hub this point is about, by its id in home_get (optional): a click opens it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<String>,
    /// true if the user has something to do (an approval, an answer).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waiting: bool,
}

/// Les arguments de `home_brief`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BriefArgs {
    /// The one thing to know now, in one short sentence (e.g. "One payment is waiting for you.").
    pub headline: String,
    /// A second, quieter sentence (optional; e.g. "Everything else is on track.").
    #[serde(default)]
    pub subline: String,
    /// The line under "Good evening, Name" at the top of the Home (optional, 90 characters at most): a personal word about this very moment, from the facts and the date, that doesn't repeat the headline. The system says hello itself: don't.
    #[serde(default)]
    pub greeting: String,
    /// Up to 6 points, most important first. Only facts from home_get: never invent one.
    #[serde(default)]
    pub points: Vec<BriefPoint>,
}

impl BriefArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: BriefArgs = parse(args)?;
        if a.headline.trim().is_empty() {
            return Err(ToolError::Invalid("headline is empty".into()));
        }
        if a.points.len() > MAX_POINTS {
            return Err(ToolError::Invalid(format!(
                "a brief has {MAX_POINTS} points at most"
            )));
        }
        let long = std::iter::once(&a.headline)
            .chain(std::iter::once(&a.subline))
            .chain(a.points.iter().map(|p| &p.text))
            .any(|l| l.chars().count() > MAX_LINE);
        if long {
            return Err(ToolError::Invalid(format!(
                "each line of the brief is {MAX_LINE} characters at most"
            )));
        }
        if a.greeting.chars().count() > MAX_GREETING {
            return Err(ToolError::Invalid(format!(
                "greeting is {MAX_GREETING} characters at most"
            )));
        }
        if a.points.iter().any(|p| p.text.trim().is_empty()) {
            return Err(ToolError::Invalid("a point has no text".into()));
        }
        Ok(a)
    }
}

fn cap(scope: &str, action: &str) -> Result<Capability, ToolError> {
    Capability::new("home", scope, action).map_err(|e| ToolError::Invalid(e.to_string()))
}

macro_rules! home_tool {
    ($ty:ident, $name:expr, $scope:literal, $action:literal, $effect:expr, $args:ty, $desc:literal) => {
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
                ("home", &[$action])
            }
            fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
                <$args>::parse(args)?;
                Ok(vec![cap($scope, $action)?])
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

home_tool!(
    HomeGet,
    GET_TOOL,
    "main",
    "read",
    ToolEffect::Read,
    NoArgs,
    "Shows the user's Home page: the time of day, its blocks in order (pinned ones never move), the blocks that can be added, what the user lets you change, the current brief, and the facts a brief is made of (threads with their progress, what waits for the user, hubs)."
);
home_tool!(
    HomeArrange,
    ARRANGE_TOOL,
    "layout",
    "update",
    ToolEffect::Write,
    ArrangeArgs,
    "Arranges the Home: moves, resizes, adds or hides blocks, never a pinned one. Give ALL the blocks in their new order. It isn't announced: the user finds your summary and reason, both in the language of `write_in`, in the Home's menu, with Undo and Don't do this again. Only change what helps now; if nothing needs to move, don't call it."
);
home_tool!(
    HomeBrief,
    BRIEF_TOOL,
    "brief",
    "write",
    ToolEffect::Write,
    BriefArgs,
    "Writes the Home's brief, replacing the previous one: a headline (the one thing to know now), a quieter second line, up to 6 points, and the personal line under the greeting, made only of facts from home_get. The user can undo it."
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
        assert_eq!(caps(&HomeGet, json!({})), ["home:main:read"]);
        assert_eq!(
            caps(
                &HomeArrange,
                json!({"blocks": [{"kind": "today", "size": "L"}], "summary": "Moved Today up"})
            ),
            ["home:layout:update"]
        );
        assert_eq!(
            caps(&HomeBrief, json!({"headline": "All quiet."})),
            ["home:brief:write"]
        );
    }

    #[test]
    fn invalid_arguments_are_refused() {
        assert!(ArrangeArgs::parse(&json!({"blocks": [], "summary": " "})).is_err());
        assert!(BriefArgs::parse(&json!({"headline": ""})).is_err());
        let many: Vec<_> = (0..7).map(|i| json!({"text": format!("p{i}")})).collect();
        assert!(BriefArgs::parse(&json!({"headline": "h", "points": many})).is_err());
        assert!(
            BriefArgs::parse(
                &json!({"headline": "h", "points": [{"text": "a", "thread": 3, "waiting": true}]})
            )
            .is_ok()
        );
    }
}
