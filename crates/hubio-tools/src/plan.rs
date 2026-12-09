//! `plan_propose` : l'agent propose la liste exacte de ses actions,
//! l'utilisateur l'approuve d'un bloc. Le cœur valide chaque étape, calcule
//! leurs capabilities et décide ; ce module ne donne que la forme.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

/// Le nom de l'outil.
pub const PLAN_TOOL: &str = "plan_propose";

/// Nombre d'étapes au plus dans un plan.
pub const MAX_STEPS: usize = 100;

/// Une étape : un appel d'outil exact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanStep {
    /// L'outil, par exemple "fs_move".
    pub tool: String,
    /// Ses arguments exacts : seul cet appel, à l'identique, sera couvert.
    pub arguments: Value,
}

/// Les arguments de `plan_propose`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// Ce que fait le plan, en une phrase, pour l'utilisateur.
    pub summary: String,
    /// Les actions, dans l'ordre. Lectures inutiles : elles sont déjà permises.
    pub steps: Vec<PlanStep>,
}

impl Plan {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let plan: Plan = parse(args)?;
        if plan.steps.is_empty() {
            return Err(ToolError::Invalid("un plan a au moins une étape".into()));
        }
        if plan.steps.len() > MAX_STEPS {
            return Err(ToolError::Invalid(format!(
                "un plan a au plus {MAX_STEPS} étapes"
            )));
        }
        if plan.steps.iter().any(|s| s.tool == PLAN_TOOL) {
            return Err(ToolError::Invalid(
                "un plan ne contient pas d'autre plan".into(),
            ));
        }
        Ok(plan)
    }
}

pub(crate) struct PlanPropose;

impl Tool for PlanPropose {
    fn name(&self) -> &'static str {
        PLAN_TOOL
    }
    fn description(&self) -> &'static str {
        "Propose à l'utilisateur la liste exacte des actions à faire (outil et arguments). Une fois le plan approuvé, ces actions, à l'identique, ne redemandent pas d'accord ; toute autre action, si."
    }
    fn input_schema(&self) -> Value {
        schema_of::<Plan>()
    }
    fn effect(&self) -> ToolEffect {
        // Une demande à l'utilisateur : jamais en parallèle d'autres appels.
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("plan", &[])
    }
    /// Les capabilities sont celles des étapes : calculées par le cœur, qui
    /// connaît le registre et les outils de la tâche.
    fn required(&self, _args: &Value) -> Result<Vec<Capability>, ToolError> {
        Ok(Vec::new())
    }
    /// Exécuté une fois le plan approuvé : il n'y a plus rien à faire.
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let plan = Plan::parse(args)?;
        Ok(ToolRun {
            output: json!({"approved": true, "steps": plan.steps.len()}).to_string(),
            labels: Labels::default(),
            undo: None,
        })
    }
    fn already_done(&self, ctx: &ToolContext, args: &Value) -> Option<ToolRun> {
        self.run(ctx, args).ok()
    }
}
