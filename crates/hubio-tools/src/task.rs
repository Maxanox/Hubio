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
/// Ce que fournit l'agent généraliste (`provides`) : celui qu'un
/// orchestrateur lance quand aucun agent précis ne convient. `agents_list`
/// le marque `"default": true`.
pub const GENERAL_TASK: &str = "task:general";
/// L'agent généraliste du système, le seul marqué `default`.
pub const GENERAL_AGENT: &str = "org.hubio.general-agent";

/// Ne rien dire à l'utilisateur après un réveil par un thread.
pub const SKIP_TOOL: &str = "reply_skip";
/// Lister les threads de l'orchestrateur, pour en retrouver un.
pub const THREADS_TOOL: &str = "threads_list";
/// Écrire dans un thread existant (une suite du thread, menée par son agent).
pub const FORWARD_TOOL: &str = "thread_forward";
/// Côté thread : renvoyer à l'orchestrateur un message de l'utilisateur qui
/// vise un autre sujet. Offert seulement pour un message écrit par
/// l'utilisateur dans un thread (le cœur l'ajoute aux outils de la tâche).
pub const REDIRECT_TOOL: &str = "thread_redirect";

/// Lister les changements qu'on peut défaire : ceux de son thread, et pour
/// Hubio ceux de ses réponses et des threads qu'il a lancés.
pub const CHANGES_TOOL: &str = "changes_list";
/// Défaire des changements listés par `changes_list`.
pub const UNDO_TOOL: &str = "changes_undo";
/// Changements défaits au plus par appel.
pub const MAX_UNDO: usize = 64;

/// Longueur la plus grande d'un message écrit dans un thread.
pub const MAX_MESSAGE_CHARS: usize = 4000;
/// Longueur la plus grande de la ligne qui explique un renvoi.
pub const MAX_NOTE_CHARS: usize = 300;

/// The arguments of `task_delegate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Delegate {
    /// The agent identifier, as given by agents_list (e.g. "org.hubio.file-sorter").
    pub agent: String,
    /// What the agent must do, in one or two clear sentences, in the user's language.
    pub description: String,
    /// The thread's title in the user's thread list: 3 to 6 words, in the user's language, starting with a verb, no final period (e.g. "Find large stays in Valencia"). Always give one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Only when your task is in no hub: the hub the thread works in (e.g. a hub you just created for this request). Leave it out otherwise: the thread works in your task's hub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<String>,
}

impl Delegate {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let mut d: Delegate = parse(args)?;
        // Le hub approuvé (`hub:<id>:attach`) est celui où le thread démarre.
        d.hub = d.hub.map(|h| h.trim().to_owned()).filter(|h| !h.is_empty());
        d.title = d
            .title
            .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|t| !t.is_empty());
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

/// The arguments of `thread_forward`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Forward {
    /// The thread's number, as given by threads_list or task_delegate.
    pub thread: u64,
    /// The message for the thread's agent. When passing on what the user wrote, give their words as they are.
    pub message: String,
}

impl Forward {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let f: Forward = parse(args)?;
        if f.message.trim().is_empty() {
            return Err(ToolError::Invalid("the message is empty".into()));
        }
        if f.message.chars().count() > MAX_MESSAGE_CHARS {
            return Err(ToolError::Invalid(format!(
                "the message is too long ({MAX_MESSAGE_CHARS} characters at most)"
            )));
        }
        Ok(f)
    }
}

/// The arguments of `thread_redirect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Redirect {
    /// One short line for the user, saying what their message is about (e.g. "This is about the home screen layout, not this thread").
    pub note: String,
}

impl Redirect {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let r: Redirect = parse(args)?;
        if r.note.trim().is_empty() {
            return Err(ToolError::Invalid("the note is empty".into()));
        }
        Ok(r)
    }

    /// La ligne, d'un seul tenant et bornée.
    pub fn line(&self) -> String {
        let one = self.note.split_whitespace().collect::<Vec<_>>().join(" ");
        one.chars().take(MAX_NOTE_CHARS).collect()
    }
}

/// The arguments of `changes_list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangesArgs {
    /// Only for Hubio: one thread's number (from threads_list), to see only its changes. Leave it out to see the changes of your recent replies and of the threads you started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u64>,
}

impl ChangesArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        parse(args)
    }
}

/// The arguments of `changes_undo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UndoArgs {
    /// The ids of the changes to undo, exactly as changes_list gives them (e.g. ["12:op-3", "14:op-1"]).
    pub changes: Vec<String>,
}

impl UndoArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: UndoArgs = parse(args)?;
        if a.changes.is_empty() {
            return Err(ToolError::Invalid(
                "no change given: call changes_list, then give the ids to undo".into(),
            ));
        }
        if a.changes.len() > MAX_UNDO {
            return Err(ToolError::Invalid(format!(
                "{MAX_UNDO} changes at most per call"
            )));
        }
        for id in &a.changes {
            change_id(id)?;
        }
        Ok(a)
    }
}

/// Un identifiant de changement : `<tâche>:<op>`.
pub fn change_id(id: &str) -> Result<(u64, String), ToolError> {
    id.trim()
        .split_once(':')
        .and_then(|(t, op)| Some((t.parse::<u64>().ok()?, op.to_owned())))
        .filter(|(_, op)| !op.is_empty())
        .ok_or_else(|| {
            ToolError::Invalid(format!(
                "“{id}” is not a change id: give the ids from changes_list (e.g. \"12:op-3\")"
            ))
        })
}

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
        "Lists the agents a task can be assigned to: identifier, name, what they can do. The one marked default (the general agent) takes any request no other agent covers."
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

pub(crate) struct ThreadsList;

impl Tool for ThreadsList {
    fn name(&self) -> &'static str {
        THREADS_TOOL
    }
    fn description(&self) -> &'static str {
        "Lists the threads you started, newest first: number, agent, what it is about, state, hub."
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

/// Un droit que le cœur remplace par celui des tâches visées.
fn undo_any(action: &str) -> Capability {
    Capability::new("task", "*", action).expect("capability valide")
}

pub(crate) struct ChangesList;

impl Tool for ChangesList {
    fn name(&self) -> &'static str {
        CHANGES_TOOL
    }
    fn description(&self) -> &'static str {
        "Lists the changes that can be undone: those made in your thread (for Hubio: in your recent replies and in the threads you started), newest first, each with an id for changes_undo. It also lists what was done that can't be undone."
    }
    fn input_schema(&self) -> Value {
        schema_of::<ChangesArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    /// Offert à tout agent (le cœur borne ce qu'il voit).
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("task", &[])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        ChangesArgs::parse(args)?;
        Ok(vec![undo_any("changes")])
    }
    fn run(&self, _ctx: &ToolContext, _args: &Value) -> Result<ToolRun, ToolError> {
        Ok(computed_by_core())
    }
}

pub(crate) struct ChangesUndo;

impl Tool for ChangesUndo {
    fn name(&self) -> &'static str {
        UNDO_TOOL
    }
    fn description(&self) -> &'static str {
        "Undoes changes listed by changes_list (files created or moved, apps created, hubs created or changed, things put in a hub), newest first. Use it when the user asks to undo, or to undo your own mistake. The result says, for each change, whether it was undone: tell the user exactly what was undone and what was not."
    }
    fn input_schema(&self) -> Value {
        schema_of::<UndoArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("task", &[])
    }
    /// Le cœur exige `task:<tâche>:undo` pour chaque tâche visée.
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        UndoArgs::parse(args)?;
        Ok(vec![undo_any("undo")])
    }
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        UndoArgs::parse(args)?;
        Ok(computed_by_core())
    }
}

pub(crate) struct ThreadForward;

impl Tool for ThreadForward {
    fn name(&self) -> &'static str {
        FORWARD_TOOL
    }
    fn description(&self) -> &'static str {
        "Writes a message in one of your existing threads: its agent picks the work up again with it, in the same thread. Use it to give a thread a request that belongs to it."
    }
    fn input_schema(&self) -> Value {
        schema_of::<Forward>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("task", &["delegate"])
    }
    /// Le droit sur l'agent du thread est vérifié par le cœur, qui seul
    /// connaît le thread.
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        Forward::parse(args)?;
        Ok(vec![delegate_any()])
    }
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        Forward::parse(args)?;
        Ok(computed_by_core())
    }
}

pub(crate) struct ThreadRedirect;

impl Tool for ThreadRedirect {
    fn name(&self) -> &'static str {
        REDIRECT_TOOL
    }
    fn description(&self) -> &'static str {
        "The user's last message is about something else than this thread's work: pass it to Hubio, who will give it to the right thread. Don't do any of it yourself. Then end with the same short line, without any other tool."
    }
    fn input_schema(&self) -> Value {
        schema_of::<Redirect>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    /// Aucun composant ne déclare ce type : l'outil n'est jamais visible
    /// d'office, le cœur l'ajoute à la tâche qui en a besoin.
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("thread", &["redirect"])
    }
    /// Aucune : le message est celui de l'utilisateur, et seul
    /// l'orchestrateur décide de ce qu'il en fait.
    fn required(&self, _args: &Value) -> Result<Vec<Capability>, ToolError> {
        Ok(Vec::new())
    }
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        Redirect::parse(args)?;
        Ok(computed_by_core())
    }
}

pub(crate) struct TaskDelegate;

impl Tool for TaskDelegate {
    fn name(&self) -> &'static str {
        DELEGATE_TOOL
    }
    fn description(&self) -> &'static str {
        "Starts a thread: a new task assigned to another agent, which carries it out on its own (with its own rights and the user's approvals). It works in your task's hub; when your task is in no hub, `hub` starts it in a hub (after the user's approval). Returns the thread's number."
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
        let invalid = |e: hubio_manifest::CapabilityError| ToolError::Invalid(e.to_string());
        let mut caps = vec![Capability::new("task", &d.agent, "delegate").map_err(invalid)?];
        // Lancer le thread dans un hub, c'est l'y rattacher : le même droit
        // que `hub_attach_task` (la politique le demande à chaque fois).
        if let Some(hub) = &d.hub {
            caps.push(Capability::new("hub", hub, "attach").map_err(invalid)?);
        }
        Ok(caps)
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
    fn delegation_requires_the_right_on_the_agent() {
        let args = json!({"agent": "org.hubio.file-sorter", "description": "Ranger"});
        let required = TaskDelegate.required(&args).unwrap();
        assert_eq!(
            required[0].to_string(),
            "task:org.hubio.file-sorter:delegate"
        );
        assert!(delegate_any().covers(&required[0]));
        // Plus de budget par thread (décision 31) : il a les limites d'une
        // réponse, réglées dans Settings › Limits.
        let schema = serde_json::to_string(&schemars::schema_for!(Delegate)).unwrap();
        assert!(!schema.contains("budget"), "{schema}");
    }

    #[test]
    fn invalid_arguments_are_refused() {
        assert!(Delegate::parse(&json!({"agent": "../x", "description": "a"})).is_err());
        assert!(Delegate::parse(&json!({"agent": "org.hubio.x", "description": " "})).is_err());
    }

    #[test]
    fn referral_and_forwarding() {
        assert!(Forward::parse(&json!({"thread": 3, "message": " "})).is_err());
        let long = "x".repeat(MAX_MESSAGE_CHARS + 1);
        assert!(Forward::parse(&json!({"thread": 3, "message": long})).is_err());
        assert!(ThreadForward.visible_to(&[delegate_any()]));
        let r = Redirect::parse(&json!({"note": "  About the\nhome   screen "})).unwrap();
        assert_eq!(r.line(), "About the home screen");
        assert!(Redirect::parse(&json!({"note": ""})).is_err());
        // Jamais visible d'office, même pour un orchestrateur.
        assert!(!ThreadRedirect.visible_to(&[delegate_any()]));
        assert!(
            ThreadRedirect
                .required(&json!({"note": "x"}))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn visible_only_to_an_orchestrator() {
        assert!(TaskDelegate.visible_to(&[delegate_any()]));
        let fs = Capability::new("fs", "~/Downloads", "read").unwrap();
        assert!(!TaskDelegate.visible_to(&[fs]));
    }
}
