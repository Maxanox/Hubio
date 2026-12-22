//! `ask_user` : l'agent pose une question à l'utilisateur et lui propose
//! deux à quatre choix. La tâche attend la réponse ; l'outil rend le choix
//! retenu.
//!
//! Comme `todo_write`, l'outil ne sort pas de la tâche : aucune capability,
//! aucune action au budget. Le cœur garde la question et sa réponse
//! (événements `question_asked` et `question_answered`) ; ce module ne donne
//! que la forme.

use hubio_manifest::Capability;
use hubio_protocol::model::QuestionOption;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

/// Le nom de l'outil.
pub const ASK_TOOL: &str = "ask_user";

pub const MIN_OPTIONS: usize = 2;
pub const MAX_OPTIONS: usize = 4;
/// Longueur de la question au plus, en caractères.
pub const MAX_QUESTION: usize = 300;
/// Longueur d'un choix ou de sa conséquence au plus, en caractères.
pub const MAX_LABEL: usize = 80;
pub const MAX_DETAIL: usize = 200;
/// Questions au plus par tâche.
pub const MAX_QUESTIONS: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// The choice, in a few words.
    pub label: String,
    /// What happens if the user picks it, in one sentence.
    #[serde(default)]
    pub detail: String,
}

/// Les arguments de `ask_user`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    /// The question, short, in the user's language.
    pub question: String,
    /// Two to four choices.
    pub options: Vec<Choice>,
    /// The index (from 0) of the choice you recommend, if you recommend one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended: Option<u32>,
}

fn sized(what: &str, text: &str, max: usize) -> Result<(), ToolError> {
    if text.trim().is_empty() {
        return Err(ToolError::Invalid(format!("{what}: empty text")));
    }
    if text.chars().count() > max {
        return Err(ToolError::Invalid(format!(
            "{what}: {max} characters at most"
        )));
    }
    Ok(())
}

impl Ask {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let ask: Ask = parse(args)?;
        sized("la question", &ask.question, MAX_QUESTION)?;
        if !(MIN_OPTIONS..=MAX_OPTIONS).contains(&ask.options.len()) {
            return Err(ToolError::Invalid(format!(
                "a question has {MIN_OPTIONS} to {MAX_OPTIONS} choices"
            )));
        }
        for option in &ask.options {
            sized("a choice", &option.label, MAX_LABEL)?;
            if option.detail.chars().count() > MAX_DETAIL {
                return Err(ToolError::Invalid(format!(
                    "a consequence: {MAX_DETAIL} characters at most"
                )));
            }
        }
        if ask
            .recommended
            .is_some_and(|r| r as usize >= ask.options.len())
        {
            return Err(ToolError::Invalid(
                "recommended doesn't point to any of the choices".into(),
            ));
        }
        Ok(ask)
    }

    /// Les choix tels que le cœur les garde.
    pub fn options(&self) -> Vec<QuestionOption> {
        self.options
            .iter()
            .map(|o| QuestionOption {
                label: o.label.trim().to_owned(),
                detail: o.detail.trim().to_owned(),
            })
            .collect()
    }
}

pub(crate) struct AskUser;

impl Tool for AskUser {
    fn name(&self) -> &'static str {
        ASK_TOOL
    }
    fn description(&self) -> &'static str {
        "Asks the user a question with two to four choices, when what comes next depends on a decision that is theirs. The task waits for their answer; the tool returns the chosen option. Don't use it to ask for approval of an action: the system asks for that itself."
    }
    fn input_schema(&self) -> Value {
        schema_of::<Ask>()
    }
    fn effect(&self) -> ToolEffect {
        // Une demande à l'utilisateur : jamais en parallèle d'autres appels.
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("ask", &[])
    }
    /// Aucune : la question ne sort pas de la tâche.
    fn required(&self, _args: &Value) -> Result<Vec<Capability>, ToolError> {
        Ok(Vec::new())
    }
    /// Le cœur garde la question et rend la réponse lui-même.
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        Ask::parse(args)?;
        Ok(ToolRun {
            output: String::new(),
            labels: Labels::default(),
            undo: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn valid_question() {
        let ask = Ask::parse(&json!({
            "question": "Où ranger les photos ?",
            "options": [
                {"label": " Par année ", "detail": "Un dossier par année."},
                {"label": "Par lieu"}
            ],
            "recommended": 0
        }))
        .unwrap();
        assert_eq!(ask.options()[0].label, "Par année");
        assert_eq!(ask.options()[1].detail, "");
    }

    #[test]
    fn invalid_questions_are_refused() {
        let single_option = json!({"question": "q", "options": [{"label": "a"}]});
        assert!(Ask::parse(&single_option).is_err());
        let five: Vec<_> = (0..5).map(|i| json!({"label": format!("c{i}")})).collect();
        assert!(Ask::parse(&json!({"question": "q", "options": five})).is_err());
        let out_of_range =
            json!({"question": "q", "options": [{"label": "a"}, {"label": "b"}], "recommended": 2});
        assert!(Ask::parse(&out_of_range).is_err());
        let empty = json!({"question": " ", "options": [{"label": "a"}, {"label": "b"}]});
        assert!(Ask::parse(&empty).is_err());
    }
}
