//! Tools of a hub's overview (docs/hubs.md): Hubio reads what the hub
//! holds and composes its first page: a brief, which tiles come first, and
//! widgets of its own when they say something the tiles don't.
//!
//! Like `home_*`, these tools do nothing themselves: the core keeps the
//! overviews (`board.rs` in `hubio-core`) and acts after the policy. The
//! setting "Let Hubio compose the overview of my hubs" is the user's
//! standing consent, and an overview the user arranged is left as it is.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const GET_TOOL: &str = "overview_get";
pub const SET_TOOL: &str = "overview_set";

/// The names of all the tools of the overview.
pub const TOOLS: &[&str] = &[GET_TOOL, SET_TOOL];

/// The headline and each point, at most (characters).
pub const MAX_LINE: usize = 160;
pub const MAX_POINTS: usize = 3;
/// Widgets Hubio keeps in one hub, at most.
pub const MAX_CARDS: usize = 3;

/// `overview_get`: its hub is the one of the pass.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetArgs {
    /// The hub's id, from hub_list: only for an agent connected from outside. On a pass of Hubio's, leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<String>,
}

/// A tile, and how large.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TileArgs {
    /// The tile's number, as overview_get lists it.
    pub tile: u32,
    /// "small", "wide" (2 columns), "tall" (2 rows) or "large" (both). Left out: the size it has.
    #[serde(default)]
    pub size: Option<String>,
}

/// A widget of Hubio's own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardArgs {
    /// A few words: what it shows.
    pub name: String,
    /// The card, as JSON text: {"title","theme","font","view": a tree of bricks}, as in your guide. Numbers that change are written as tokens: a text "{steps.left}", a level "value":"{steps.share}".
    pub card: String,
    /// "small" or "wide".
    #[serde(default)]
    pub size: Option<String>,
}

/// The arguments of `overview_set`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetArgs {
    /// The brief: the one thing to know in this hub now, one or two short sentences. Write every figure that comes from the hub as a token: "The van is not booked and {days} days are left."
    pub headline: String,
    /// Up to 3 more facts, one short line each, only if they help decide what to do. Not what the tiles already say.
    #[serde(default)]
    pub points: Vec<String>,
    /// The tiles in the order you want, the most useful first. The ones you leave out are not shown. Empty: the order stays the system's.
    #[serde(default)]
    pub tiles: Vec<TileArgs>,
    /// ALL the widgets of your own in this hub, replacing the ones before; they come first. Usually none: only when it says something no tile says.
    #[serde(default)]
    pub cards: Vec<CardArgs>,
    /// The hub's id, from hub_list: only for an agent connected from outside. On a pass of Hubio's, leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<String>,
}

impl SetArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: SetArgs = parse(args)?;
        if a.headline.trim().is_empty() {
            return Err(ToolError::Invalid("headline is empty".into()));
        }
        if a.points.len() > MAX_POINTS {
            return Err(ToolError::Invalid(format!("{MAX_POINTS} points at most")));
        }
        if a.cards.len() > MAX_CARDS {
            return Err(ToolError::Invalid(format!("{MAX_CARDS} cards at most")));
        }
        if std::iter::once(&a.headline)
            .chain(&a.points)
            .any(|l| l.chars().count() > MAX_LINE)
        {
            return Err(ToolError::Invalid(format!(
                "each line of the brief is {MAX_LINE} characters at most"
            )));
        }
        for size in a
            .tiles
            .iter()
            .filter_map(|t| t.size.as_deref())
            .chain(a.cards.iter().filter_map(|c| c.size.as_deref()))
        {
            if !["small", "wide", "tall", "large"].contains(&size) {
                return Err(ToolError::Invalid(format!(
                    "{size}: a size is small, wide, tall or large"
                )));
            }
        }
        for c in &a.cards {
            let len = c.name.trim().chars().count();
            if len == 0 || len > 48 {
                return Err(ToolError::Invalid(
                    "the name of a card has 1 to 48 characters".into(),
                ));
            }
        }
        Ok(a)
    }
}

fn cap(action: &str) -> Result<Capability, ToolError> {
    Capability::new("overview", "hub", action).map_err(|e| ToolError::Invalid(e.to_string()))
}

macro_rules! board_tool {
    ($ty:ident, $name:expr, $action:literal, $effect:expr, $args:ty, $check:expr, $desc:literal) => {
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
                ("overview", &[$action])
            }
            fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
                let check: fn(&Value) -> Result<$args, ToolError> = $check;
                check(args)?;
                Ok(vec![cap($action)?])
            }
            fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
                self.required(args)?;
                Ok(ToolRun {
                    output: String::new(),
                    labels: Labels::default(),
                    undo: None,
                })
            }
        }
    };
}

board_tool!(
    OverviewGet,
    GET_TOOL,
    "read",
    ToolEffect::Read,
    GetArgs,
    parse,
    "Shows the hub this task works for: its name and what it is for, the time, the tiles that can be shown (numbered, the system's order), the tokens that stand for its live figures, its threads, its next dates, and the brief it has now."
);
/// `overview_set`. Before the core's turn, outside its lock, it waits for the
/// interface to draw the widgets out of sight ([`Seen`]); the core then
/// writes the answer, with what was seen.
pub(crate) struct OverviewSet;

impl Tool for OverviewSet {
    fn name(&self) -> &'static str {
        SET_TOOL
    }
    fn description(&self) -> &'static str {
        "Composes the hub's overview: its brief, the tiles in order, and widgets of your own if one says what no tile says. Replaces what you had composed before. The answer says how your widgets look once drawn, with a picture if you can see. The user can undo it or hide a tile."
    }
    fn input_schema(&self) -> Value {
        schema_of::<SetArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("overview", &["compose"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        SetArgs::parse(args)?;
        Ok(vec![cap("compose")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a = SetArgs::parse(args)?;
        let mut seen = Seen::default();
        // One wait for all of them: the brief should not be late for a look.
        let by = std::time::Instant::now() + crate::widget::LINE_WAIT;
        for c in &a.cards {
            let left = by.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            let Some(drawn) = ctx.booth().draw(
                &Value::String(sample(&c.card)),
                crate::widget::DRAW_WAIT.min(left),
                left,
            ) else {
                continue;
            };
            // As it will be shown: the draft page draws three sizes.
            let size = match c.size.as_deref() {
                Some("wide") => "M",
                Some("large") => "L",
                _ => "S",
            };
            let facts = drawn.facts.unwrap_or_default();
            seen.facts.extend(
                facts
                    .iter()
                    .filter_map(|f| f.strip_prefix(size))
                    .map(|f| format!("“{}”{f}", c.name.trim())),
            );
            seen.drawn += 1;
            if seen.picture.is_none() && drawn.picture.is_some() {
                seen.picture = drawn.picture;
                seen.pictured = Some((c.name.trim().to_owned(), size.to_owned()));
            }
        }
        Ok(ToolRun {
            output: serde_json::to_string(&seen).unwrap_or_default(),
            labels: Labels::default(),
            undo: None,
        })
    }
}

/// What drawing the widgets of a composition gave.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    /// How many were drawn.
    pub drawn: usize,
    /// What looks wrong, each with the widget's name.
    pub facts: Vec<String>,
    /// A PNG in base64, and which widget and size to look at in it.
    pub picture: Option<String>,
    pub pictured: Option<(String, String)>,
}

/// The card with something of an ordinary length in place of each token: only
/// the core knows what they stand for.
pub fn sample(card: &str) -> String {
    let mut out = String::with_capacity(card.len());
    let mut rest = card;
    while let Some(at) = rest.find('{') {
        let after = &rest[at + 1..];
        let name = after.find('}').map(|end| &after[..end]).filter(|n| {
            !n.is_empty()
                && n.starts_with(|c: char| c.is_ascii_lowercase())
                && n.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._".contains(c))
        });
        let Some(name) = name else {
            out.push_str(&rest[..=at]);
            rest = after;
            continue;
        };
        out.push_str(&rest[..at]);
        rest = &after[name.len() + 1..];
        out.push_str(match name {
            n if n.ends_with(".share") => "0.6",
            n if n.ends_with(".first") => "Lucas Bernard",
            n if n.ends_with(".first_why") => "No reply yet",
            n if n.ends_with(".next") => "Book the removal van",
            n if n.starts_with("money") || n.ends_with("_amount") => "€1,240",
            n if n.starts_with("trend") => "+1.4 kg",
            _ => "12",
        });
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_sample_stands_for_each_token() {
        let card = r#"{"value": "{steps.done} of {steps.total}", "view": {"type": "bar", "value": "{steps.share}", "children": []}, "caption": "{answers.first}"}"#;
        let v: Value = serde_json::from_str(&sample(card)).unwrap();
        assert_eq!(v["value"], "12 of 12");
        assert_eq!(v["caption"], "Lucas Bernard");
        assert_eq!(v["view"]["type"], "bar");
        assert_eq!(sample("{money.share} {money2.left}"), "0.6 €1,240");
        assert_eq!(
            sample("{answers.late_amount} {steps2.next}"),
            "€1,240 Book the removal van"
        );
        assert_eq!(sample("{\"a\": {}}"), "{\"a\": {}}");
        assert_eq!(sample("{open"), "{open");
    }

    #[test]
    fn rights_and_arguments() {
        assert_eq!(
            OverviewGet.required(&json!({})).unwrap()[0].to_string(),
            "overview:hub:read"
        );
        let ok = json!({"headline": "Book the van.", "tiles": [{"tile": 2, "size": "wide"}, {"tile": 1}],
                        "cards": [{"name": "Boxes", "card": "{\"value\": \"{steps.done}\"}"}]});
        assert_eq!(
            OverviewSet.required(&ok).unwrap()[0].to_string(),
            "overview:hub:compose"
        );
        for bad in [
            json!({"headline": " "}),
            json!({"headline": "a", "tiles": [{"tile": 1, "size": "huge"}]}),
            json!({"headline": "a", "points": ["1", "2", "3", "4"]}),
            json!({"headline": "a".repeat(MAX_LINE + 1)}),
            json!({"headline": "a", "cards": [{"name": "", "card": "{}"}]}),
        ] {
            assert!(OverviewSet.required(&bad).is_err(), "{bad}");
        }
    }
}
