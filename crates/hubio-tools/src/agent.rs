//! Outils de gestion des agents : un agent qui détient `agent:*:create`
//! (Hubio, l'agent natif) crée, modifie ou supprime un agent de
//! l'utilisateur quand celui-ci le lui demande.
//!
//! Comme `task_delegate`, ces outils ne font rien eux-mêmes : c'est le cœur,
//! qui tient le dossier des agents de l'utilisateur, qui agit (module
//! `agents` de `hubio-core`), une fois la demande approuvée. La politique
//! par défaut est « demander » pour les trois actions : l'utilisateur voit
//! ce que l'agent veut créer (nom, instructions, droits) avant que ce soit
//! fait. Les agents du système ne se modifient jamais.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const CREATE_TOOL: &str = "agent_create";
pub const UPDATE_TOOL: &str = "agent_update";
pub const DELETE_TOOL: &str = "agent_delete";

/// La portée d'une création : l'identifiant n'existe pas encore (le cœur le
/// choisit).
pub const NEW_SCOPE: &str = "new";

/// Les arguments de `agent_create`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentSpec {
    /// Nom lisible de l'agent, court (ex. « Conteur de blagues »).
    pub name: String,
    /// Ses instructions (AGENTS.md), à la deuxième personne : qui il est, ce qu'il fait, comment, ses règles.
    pub instructions: String,
    /// Outils qu'il peut appeler (noms exacts). Vide : aucun, il ne fait que répondre.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Droits nécessaires à ces outils, au format type:portée:action (ex. "fs:~/Documents:read" ; pour l'outil d'un composant, le droit que donne agents_list ou le catalogue, ex. "tool:org.hubio.text-tools/text_stats:invoke"). model:local:invoke est ajouté d'office.
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// Ce qu'il sait faire, pour pouvoir lui confier des tâches (ex. "task:tell-jokes").
    #[serde(default)]
    pub provides: Vec<String>,
}

impl AgentSpec {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let s: AgentSpec = parse(args)?;
        if s.name.trim().is_empty() {
            return Err(ToolError::Invalid("le nom est vide".into()));
        }
        if s.instructions.trim().is_empty() {
            return Err(ToolError::Invalid("les instructions sont vides".into()));
        }
        Ok(s)
    }
}

/// Les arguments de `agent_update` : seuls les champs donnés changent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentChange {
    /// Identifiant de l'agent à modifier (un agent de l'utilisateur, ex. "user.conteur-de-blagues").
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Nouvelles instructions complètes (remplacent les anciennes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provides: Option<Vec<String>>,
}

/// Les arguments de `agent_delete`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentRef {
    /// Identifiant de l'agent à supprimer (un agent de l'utilisateur).
    pub agent: String,
}

fn agent_id(s: &str) -> Result<(), ToolError> {
    s.parse::<hubio_manifest::ComponentId>()
        .map(|_| ())
        .map_err(|_| ToolError::Invalid(format!("identifiant d'agent invalide : {s}")))
}

impl AgentChange {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let c: AgentChange = parse(args)?;
        agent_id(&c.agent)?;
        Ok(c)
    }
}

impl AgentRef {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let r: AgentRef = parse(args)?;
        agent_id(&r.agent)?;
        Ok(r)
    }
}

fn capability(scope: &str, action: &str) -> Result<Vec<Capability>, ToolError> {
    Capability::new("agent", scope, action)
        .map(|c| vec![c])
        .map_err(|e| ToolError::Invalid(e.to_string()))
}

/// Rien à exécuter : le cœur remplace ce résultat.
fn computed_by_core() -> ToolRun {
    ToolRun {
        output: String::new(),
        labels: Labels::default(),
        undo: None,
    }
}

pub(crate) struct AgentCreate;

impl Tool for AgentCreate {
    fn name(&self) -> &'static str {
        CREATE_TOOL
    }
    fn description(&self) -> &'static str {
        "Crée un nouvel agent de l'utilisateur (nom, instructions, outils, droits), après son accord. Rend son identifiant. L'agent est aussitôt disponible pour task_delegate."
    }
    fn input_schema(&self) -> Value {
        schema_of::<AgentSpec>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("agent", &["create"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        AgentSpec::parse(args)?;
        capability(NEW_SCOPE, "create")
    }
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        AgentSpec::parse(args)?;
        Ok(computed_by_core())
    }
}

pub(crate) struct AgentUpdate;

impl Tool for AgentUpdate {
    fn name(&self) -> &'static str {
        UPDATE_TOOL
    }
    fn description(&self) -> &'static str {
        "Modifie un agent de l'utilisateur, après son accord : seuls les champs donnés changent. Les agents du système ne se modifient pas."
    }
    fn input_schema(&self) -> Value {
        schema_of::<AgentChange>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("agent", &["update"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        capability(&AgentChange::parse(args)?.agent, "update")
    }
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        AgentChange::parse(args)?;
        Ok(computed_by_core())
    }
}

pub(crate) struct AgentDelete;

impl Tool for AgentDelete {
    fn name(&self) -> &'static str {
        DELETE_TOOL
    }
    fn description(&self) -> &'static str {
        "Supprime un agent de l'utilisateur, après son accord (refusé s'il a une tâche en cours). Les agents du système ne se suppriment pas."
    }
    fn input_schema(&self) -> Value {
        schema_of::<AgentRef>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("agent", &["delete"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        capability(&AgentRef::parse(args)?.agent, "delete")
    }
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        AgentRef::parse(args)?;
        Ok(computed_by_core())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn droits_exiges() {
        let create = json!({"name": "Blagues", "instructions": "Raconte une blague."});
        assert_eq!(
            AgentCreate.required(&create).unwrap()[0].to_string(),
            "agent:new:create"
        );
        let up = json!({"agent": "user.blagues", "instructions": "Plus court."});
        assert_eq!(
            AgentUpdate.required(&up).unwrap()[0].to_string(),
            "agent:user.blagues:update"
        );
        let del = json!({"agent": "user.blagues"});
        assert_eq!(
            AgentDelete.required(&del).unwrap()[0].to_string(),
            "agent:user.blagues:delete"
        );
        let any = Capability::new("agent", "*", "create").unwrap();
        assert!(any.covers(&AgentCreate.required(&create).unwrap()[0]));
        assert!(AgentCreate.visible_to(&[any]));
    }

    #[test]
    fn arguments_refuses() {
        assert!(AgentSpec::parse(&json!({"name": " ", "instructions": "x"})).is_err());
        assert!(AgentSpec::parse(&json!({"name": "x", "instructions": ""})).is_err());
        assert!(AgentRef::parse(&json!({"agent": "../x"})).is_err());
        assert!(AgentChange::parse(&json!({"agent": "user.x", "oups": 1})).is_err());
    }
}
