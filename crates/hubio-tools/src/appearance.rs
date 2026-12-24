//! The look of Hubio (Settings › Appearance): Hubio reads it and changes it
//! when the user asks. Like `home_*`, the core does the work after the
//! policy; everything can be undone, and the user's style notes are theirs:
//! an agent reads them, never writes them.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::home::NoArgs;
use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const GET_TOOL: &str = "appearance_get";
pub const SET_TOOL: &str = "appearance_set";
pub const TOOLS: &[&str] = &[GET_TOOL, SET_TOOL];

/// The arguments of `appearance_set`. Texts here, checked by the core: a
/// model that gets a name wrong is told the right ones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetArgs {
    /// "dark", "light" or "auto" (light by day, dark in the evening).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// The one colour of links, choices and focus: periwinkle, sky, teal, green, rose, violet, coral, graphite, or any "#rrggbb".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// The tint of the pages and panels: slate, black, ocean, forest, plum, wine, cocoa, stone, or any "#rrggbb" (only its hue is used, so texts stay readable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<String>,
    /// What is drawn behind the pages: glow, plain, aurora, dusk, meadow, paper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop: Option<String>,
    /// clean, rounded, serif or mono.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// soft, round or square.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corners: Option<String>,
    /// The Home's own blocks: "colourful" or "quiet".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<String>,
    /// What you changed, in a few words the user reads in Settings ("A warmer, darker look").
    pub summary: String,
}

impl SetArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: Self = parse(args)?;
        let n = a.summary.trim().chars().count();
        if n == 0 || n > 120 {
            return Err(ToolError::Invalid("summary: 1 to 120 characters".into()));
        }
        Ok(a)
    }
}

macro_rules! appearance_tool {
    ($ty:ident, $name:expr, $action:literal, $effect:expr, $args:ty, $desc:literal) => {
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
                ("appearance", &[$action])
            }
            fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
                <$args>::parse(args)?;
                Capability::new("appearance", "main", $action)
                    .map(|c| vec![c])
                    .map_err(|e| ToolError::Invalid(e.to_string()))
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

appearance_tool!(
    AppearanceGet,
    GET_TOOL,
    "read",
    ToolEffect::Read,
    NoArgs,
    "Shows how Hubio looks now (theme, accent, ground, backdrop, font, corners, the Home's blocks), the values each can take, and the user's style notes: the mood they want, in their words."
);
appearance_tool!(
    AppearanceSet,
    SET_TOOL,
    "update",
    ToolEffect::Write,
    SetArgs,
    "Changes how Hubio looks, when the user asks for it (\"make it warmer\", \"a light theme\", \"something like a forest\"). Give only what changes. Follow the user's style notes. It applies right away, everywhere; the user can undo it."
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rights_and_arguments() {
        let set = json!({"theme": "light", "summary": "A light theme"});
        let caps = |t: &dyn Tool, v: &Value| t.required(v).unwrap()[0].to_string();
        assert_eq!(caps(&AppearanceGet, &json!({})), "appearance:main:read");
        assert_eq!(caps(&AppearanceSet, &set), "appearance:main:update");
        assert!(SetArgs::parse(&json!({"theme": "light"})).is_err());
        // The notes are the user's.
        assert!(SetArgs::parse(&json!({"notes": "x", "summary": "x"})).is_err());
    }
}
