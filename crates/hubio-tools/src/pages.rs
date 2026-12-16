//! Tools of the Web pages of a hub (lot W3, docs/web.md): Hubio names the
//! pages of a hub's Web tab and groups them, from their titles and
//! addresses only.
//!
//! Like `home_*`, these tools do nothing themselves: the core keeps the
//! pages (`web_pages.rs` in `hubio-core`) and acts after the policy. The
//! setting "Let Hubio name and group my pages" (Settings › Web pages) is
//! the user's standing consent; the core never touches a name or a group
//! the user changed by hand, and everything can be undone.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const GET_TOOL: &str = "web_pages_get";
pub const ARRANGE_TOOL: &str = "web_pages_arrange";

/// The names of all the tools of the pages.
pub const TOOLS: &[&str] = &[GET_TOOL, ARRANGE_TOOL];

/// A page name, at most (characters).
pub const MAX_NAME: usize = 48;
/// A group name, at most (characters).
pub const MAX_GROUP: usize = 32;
/// Groups in a hub, at most.
pub const MAX_GROUPS: usize = 8;

/// `web_pages_get` has no argument.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

/// A name for a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageName {
    /// The page's number, as web_pages_get lists it.
    pub page: u32,
    /// A short name saying what the page is for (e.g. "Tram 28 · stops and hours"), 48 characters at most.
    pub name: String,
}

/// A group of pages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageGroup {
    /// A short name for the group (e.g. "Getting around"), 32 characters at most.
    pub name: String,
    /// The numbers of its pages, as web_pages_get lists them (2 at least).
    pub pages: Vec<u32>,
}

/// The arguments of `web_pages_arrange`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArrangeArgs {
    /// New names, only for pages whose name you change. Pages the user named themselves are left as they are.
    #[serde(default)]
    pub names: Vec<PageName>,
    /// ALL the groups you want, replacing the ones you made before (groups the user made or renamed stay). Pages left out are not grouped. An empty list removes your groups.
    #[serde(default)]
    pub groups: Vec<PageGroup>,
}

impl ArrangeArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: ArrangeArgs = parse(args)?;
        for n in &a.names {
            let len = n.name.trim().chars().count();
            if len == 0 || len > MAX_NAME {
                return Err(ToolError::Invalid(format!(
                    "page {}: a name has 1 to {MAX_NAME} characters",
                    n.page
                )));
            }
        }
        if a.groups.len() > MAX_GROUPS {
            return Err(ToolError::Invalid(format!("{MAX_GROUPS} groups at most")));
        }
        for g in &a.groups {
            let len = g.name.trim().chars().count();
            if len == 0 || len > MAX_GROUP {
                return Err(ToolError::Invalid(format!(
                    "a group name has 1 to {MAX_GROUP} characters"
                )));
            }
            if g.pages.len() < 2 {
                return Err(ToolError::Invalid(format!(
                    "the group “{}” has fewer than 2 pages: leave them ungrouped",
                    g.name.trim()
                )));
            }
        }
        Ok(a)
    }
}

fn cap(action: &str) -> Result<Capability, ToolError> {
    Capability::new("pages", "hub", action).map_err(|e| ToolError::Invalid(e.to_string()))
}

macro_rules! pages_tool {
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
                ("pages", &[$action])
            }
            fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
                let _: $args = parse(args)?;
                Ok(vec![cap($action)?])
            }
            fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
                let _: $args = parse(args)?;
                Ok(ToolRun {
                    output: String::new(),
                    labels: Labels::default(),
                    undo: None,
                })
            }
        }
    };
}

pages_tool!(
    WebPagesGet,
    GET_TOOL,
    "read",
    ToolEffect::Read,
    NoArgs,
    "Lists the Web pages of the hub this task works for: for each, a number, its title (as the site gives it), its address (site and path only), the name it has now and who gave it, and its group. Also the groups, and which ones the user made."
);
pages_tool!(
    WebPagesArrange,
    ARRANGE_TOOL,
    "arrange",
    ToolEffect::Write,
    ArrangeArgs,
    "Names the hub's Web pages and groups them. Give new names only for pages whose name should change, and ALL the groups you want (yours are replaced; the user's stay). Never renames a page the user named. The user sees it in the top bar with Undo."
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rights_and_arguments() {
        assert_eq!(
            WebPagesGet.required(&json!({})).unwrap()[0].to_string(),
            "pages:hub:read"
        );
        let ok = json!({"names": [{"page": 1, "name": "Tram 28"}], "groups": [{"name": "Getting around", "pages": [1, 2]}]});
        assert_eq!(
            WebPagesArrange.required(&ok).unwrap()[0].to_string(),
            "pages:hub:arrange"
        );
        assert!(ArrangeArgs::parse(&ok).is_ok());
        assert!(ArrangeArgs::parse(&json!({"names": [{"page": 1, "name": " "}]})).is_err());
        assert!(ArrangeArgs::parse(&json!({"groups": [{"name": "Solo", "pages": [1]}]})).is_err());
        let long = "x".repeat(MAX_NAME + 1);
        assert!(ArrangeArgs::parse(&json!({"names": [{"page": 1, "name": long}]})).is_err());
    }
}
