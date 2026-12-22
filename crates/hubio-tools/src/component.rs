//! Outils de gestion des composants (apps, agents, services) : un agent qui
//! détient `component:<id>:enable|disable|delete` ou `component:new:install`
//! active, désactive, installe ou supprime un composant quand
//! l'utilisateur le lui demande.
//!
//! Comme `agent_create`, ces outils ne font rien eux-mêmes : le cœur agit
//! avec les méthodes de la page Composants (module `components` de
//! `hubio-core`), après la politique, par défaut « demander » pour le type
//! `component`. Pour installer, la demande montre le dossier source à
//! l'utilisateur ; le cœur le lit lui-même (sous `~`, sans lien qui en sort).

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    HomePath, Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of,
};

pub const ENABLE_TOOL: &str = "component_enable";
pub const DISABLE_TOOL: &str = "component_disable";
pub const INSTALL_TOOL: &str = "component_install";
pub const DELETE_TOOL: &str = "component_delete";
pub const LIST_TOOL: &str = "component_list";

/// Les arguments de `component_enable`, `component_disable`, `component_delete`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComponentRef {
    /// Component identifier (e.g. "org.hubio.text-tools").
    pub component: String,
}

impl ComponentRef {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let r: ComponentRef = parse(args)?;
        r.component
            .parse::<hubio_manifest::ComponentId>()
            .map_err(|_| ToolError::Invalid(format!("invalid identifier: {}", r.component)))?;
        Ok(r)
    }
}

/// Les arguments de `component_install`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InstallArgs {
    /// Folder under ~ holding the component's hubio.toml (e.g. "~/Downloads/my-service").
    pub source: String,
}

impl InstallArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: InstallArgs = parse(args)?;
        HomePath::parse(&a.source)?;
        Ok(a)
    }
}

fn cap(kind: &str, scope: &str, action: &str) -> Result<Capability, ToolError> {
    Capability::new(kind, scope, action).map_err(|e| ToolError::Invalid(e.to_string()))
}

fn computed_by_core() -> ToolRun {
    ToolRun {
        output: String::new(),
        labels: Labels::default(),
        undo: None,
    }
}

macro_rules! ref_tool {
    ($ty:ident, $name:expr, $action:literal, $desc:literal) => {
        pub(crate) struct $ty;

        impl Tool for $ty {
            fn name(&self) -> &'static str {
                $name
            }
            fn description(&self) -> &'static str {
                $desc
            }
            fn input_schema(&self) -> Value {
                schema_of::<ComponentRef>()
            }
            fn effect(&self) -> ToolEffect {
                ToolEffect::Write
            }
            fn needs(&self) -> (&'static str, &'static [&'static str]) {
                ("component", &[$action])
            }
            fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
                Ok(vec![cap(
                    "component",
                    &ComponentRef::parse(args)?.component,
                    $action,
                )?])
            }
            fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
                ComponentRef::parse(args)?;
                Ok(computed_by_core())
            }
        }
    };
}

ref_tool!(
    ComponentEnable,
    ENABLE_TOOL,
    "enable",
    "Turns a disabled component (app, agent or service) back on, after the user's approval."
);
ref_tool!(
    ComponentDisable,
    DISABLE_TOOL,
    "disable",
    "Disables a component without deleting it (an app no longer opens, an agent no longer gets tasks, a service's tools go away), after the user's approval."
);
ref_tool!(
    ComponentDelete,
    DELETE_TOOL,
    "delete",
    "Deletes a component installed by the user, after their approval. System components can't be deleted."
);

/// `component_list` : les composants installés, pour retrouver un
/// identifiant (lecture seule, `component:*:list`).
pub(crate) struct ComponentList;

impl Tool for ComponentList {
    fn name(&self) -> &'static str {
        LIST_TOOL
    }
    fn description(&self) -> &'static str {
        "Lists the installed components (apps, agents, services) with their identifier, their origin (system, user, external) and their state (enabled, disabled, pending)."
    }
    fn input_schema(&self) -> Value {
        serde_json::json!({"type": "object", "properties": {}, "additionalProperties": false})
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("component", &["list"])
    }
    fn required(&self, _args: &Value) -> Result<Vec<Capability>, ToolError> {
        Ok(vec![cap("component", "*", "list")?])
    }
    fn run(&self, _ctx: &ToolContext, _args: &Value) -> Result<ToolRun, ToolError> {
        Ok(computed_by_core())
    }
}

pub(crate) struct ComponentInstall;

impl Tool for ComponentInstall {
    fn name(&self) -> &'static str {
        INSTALL_TOOL
    }
    fn description(&self) -> &'static str {
        "Installs a component (app, agent or service) from a folder under ~ that contains its hubio.toml, or updates it if its version is higher, after the user's approval."
    }
    fn input_schema(&self) -> Value {
        schema_of::<InstallArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("component", &["install"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        InstallArgs::parse(args)?;
        Ok(vec![cap("component", "new", "install")?])
    }
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        InstallArgs::parse(args)?;
        Ok(computed_by_core())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn required_rights() {
        let r = json!({"component": "org.hubio.text-tools"});
        assert_eq!(
            ComponentDisable.required(&r).unwrap()[0].to_string(),
            "component:org.hubio.text-tools:disable"
        );
        let i = json!({"source": "~/Paquets/outils/"});
        let caps: Vec<String> = ComponentInstall
            .required(&i)
            .unwrap()
            .iter()
            .map(|c| c.to_string())
            .collect();
        assert_eq!(caps, ["component:new:install"]);
        assert!(InstallArgs::parse(&json!({"source": "/etc"})).is_err());
        assert!(ComponentRef::parse(&json!({"component": "../x"})).is_err());
    }
}
