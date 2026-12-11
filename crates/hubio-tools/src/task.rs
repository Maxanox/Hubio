//! Outils d'orchestration : un agent qui détient `task:<agent>:delegate`
//! (un orchestrateur) lance des tâches filles, les « threads », confiées à
//! d'autres agents.
//!
//! Comme `plan_propose`, ces outils ne font rien eux-mêmes : c'est le cœur,
//! qui connaît les composants et les tâches, qui calcule leur résultat (voir
//! `hubio-core`, module `broker`). Ce module ne donne que la forme et les
//! capabilities exigées.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

/// Lister les agents à qui l'on peut confier une tâche.
pub const AGENTS_TOOL: &str = "agents_list";
/// Lancer une tâche fille confiée à un autre agent.
pub const DELEGATE_TOOL: &str = "task_delegate";

/// Ne rien dire à l'utilisateur après un réveil par un thread.
pub const SKIP_TOOL: &str = "reply_skip";

/// Budget d'actions d'une tâche fille quand l'orchestrateur n'en donne pas.
pub const DEFAULT_CHILD_BUDGET: u32 = 20;
/// Budget d'actions le plus grand qu'un orchestrateur peut donner.
pub const MAX_CHILD_BUDGET: u32 = 50;

/// Les arguments de `task_delegate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Delegate {
    /// The agent identifier, as given by agents_list (e.g. "org.hubio.file-sorter").
    pub agent: String,
    /// What the agent must do, in one or two clear sentences, in the user's language.
    pub description: String,
    /// Maximum number of actions (20 by default, 50 at most).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<u32>,
}

impl Delegate {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let d: Delegate = parse(args)?;
        if d.description.trim().is_empty() {
            return Err(ToolError::Invalid("the description is empty".into()));
        }
        if d.agent.parse::<hubio_manifest::ComponentId>().is_err() {
            return Err(ToolError::Invalid(format!(
                "invalid agent identifier: {}; call agents_list for the list",
                d.agent
            )));
        }
        Ok(d)
    }

    /// Le budget retenu : celui demandé, borné.
    pub fn budget(&self) -> u32 {
        self.budget
            .unwrap_or(DEFAULT_CHILD_BUDGET)
            .clamp(1, MAX_CHILD_BUDGET)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

fn delegate_any() -> Capability {
    Capability::new("task", "*", "delegate").expect("capability valide")
}

/// Rien à exécuter : le cœur remplace ce résultat.
fn computed_by_core() -> ToolRun {
    ToolRun {
        output: String::new(),
        labels: Labels::default(),
        undo: None,
    }
}

pub(crate) struct AgentsList;

impl Tool for AgentsList {
    fn name(&self) -> &'static str {
        AGENTS_TOOL
    }
    fn description(&self) -> &'static str {
        "Lists the agents a task can be assigned to: identifier, name, what they can do."
    }
    fn input_schema(&self) -> Value {
        schema_of::<NoArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("task", &["delegate"])
    }
    fn required(&self, _args: &Value) -> Result<Vec<Capability>, ToolError> {
        Ok(vec![delegate_any()])
    }
    fn run(&self, _ctx: &ToolContext, _args: &Value) -> Result<ToolRun, ToolError> {
        Ok(computed_by_core())
    }
}

pub(crate) struct ReplySkip;

impl Tool for ReplySkip {
    fn name(&self) -> &'static str {
        SKIP_TOOL
    }
    fn description(&self) -> &'static str {
        "After being woken by a thread: decide to tell the user nothing, when what happened isn't worth bothering them. Your answer won't be shown to them."
    }
    fn input_schema(&self) -> Value {
        schema_of::<NoArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    /// Montré aux orchestrateurs seulement.
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("task", &["delegate"])
    }
    /// Aucune : le silence ne sort pas de la tâche (le cœur le note).
    fn required(&self, _args: &Value) -> Result<Vec<Capability>, ToolError> {
        Ok(Vec::new())
    }
    fn run(&self, _ctx: &ToolContext, _args: &Value) -> Result<ToolRun, ToolError> {
        Ok(computed_by_core())
    }
}

pub(crate) struct TaskDelegate;

impl Tool for TaskDelegate {
    fn name(&self) -> &'static str {
        DELEGATE_TOOL
    }
    fn description(&self) -> &'static str {
        "Starts a thread: a new task assigned to another agent, which carries it out on its own (with its own rights and the user's approvals). Returns the thread's number."
    }
    fn input_schema(&self) -> Value {
        schema_of::<Delegate>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("task", &["delegate"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let d = Delegate::parse(args)?;
        Capability::new("task", &d.agent, "delegate")
            .map(|c| vec![c])
            .map_err(|e| ToolError::Invalid(e.to_string()))
    }
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        Delegate::parse(args)?;
        Ok(computed_by_core())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn delegation_exige_le_droit_sur_l_agent() {
        let args = json!({"agent": "org.hubio.file-sorter", "description": "Ranger"});
        let required = TaskDelegate.required(&args).unwrap();
        assert_eq!(
            required[0].to_string(),
            "task:org.hubio.file-sorter:delegate"
        );
        assert!(delegate_any().covers(&required[0]));
        assert_eq!(
            Delegate::parse(&args).unwrap().budget(),
            DEFAULT_CHILD_BUDGET
        );
        let big = json!({"agent": "org.hubio.x", "description": "x", "budget": 999});
        assert_eq!(Delegate::parse(&big).unwrap().budget(), MAX_CHILD_BUDGET);
    }

    #[test]
    fn arguments_refuses() {
        assert!(Delegate::parse(&json!({"agent": "../x", "description": "a"})).is_err());
        assert!(Delegate::parse(&json!({"agent": "org.hubio.x", "description": " "})).is_err());
    }

    #[test]
    fn visible_seulement_pour_un_orchestrateur() {
        assert!(TaskDelegate.visible_to(&[delegate_any()]));
        let fs = Capability::new("fs", "~/Downloads", "read").unwrap();
        assert!(!TaskDelegate.visible_to(&[fs]));
    }
}
