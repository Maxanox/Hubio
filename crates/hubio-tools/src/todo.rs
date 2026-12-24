//! `todo_write` : l'agent publie la liste de ce qu'il compte faire et où il
//! en est, pour que l'utilisateur suive un travail long.
//!
//! L'outil ne touche à rien hors de la tâche : il n'exige aucune
//! capability, ne passe pas par la politique et ne coûte pas d'action. Le
//! cœur garde la liste sur la tâche (événement `todo_updated`) ; ce module
//! ne donne que la forme.

use hubio_manifest::Capability;
use hubio_protocol::model::{TodoItem, TodoStatus};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

/// Le nom de l'outil.
pub const TODO_TOOL: &str = "todo_write";

/// Nombre de lignes au plus.
pub const MAX_ITEMS: usize = 20;
/// Longueur d'un titre au plus, en caractères.
pub const MAX_TITLE: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Not started.
    Pending,
    /// In progress: only one at a time.
    InProgress,
    /// Done.
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Item {
    /// The task, in a few words, in the user's language.
    pub title: String,
    #[schemars(schema_with = "status_schema")]
    pub status: Status,
}

/// The three states as a plain `enum`: some models (Gemini) don't see the
/// ones derived as `$ref` and `oneOf`, and make up their own (“todo”).
fn status_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": "string",
        "enum": ["pending", "in_progress", "done"],
        "description": "pending: not started. in_progress: under way, only one task of a list at a time. done: finished."
    })
}

/// Les arguments de `todo_write` : la liste entière, qui remplace la
/// précédente. Une conversation peut en avoir plusieurs (`new`), et une
/// réponse peut reprendre celle d'une réponse d'avant (`list`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Todo {
    /// All the tasks, in order, each with its state.
    pub items: Vec<Item>,
    /// What the list is about, in a few words, in the user's language. Kept from the last call when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The id of the list to update, as this tool returned it or as your instructions give it. Left out: the list you last wrote in this reply, or a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
    /// true starts another list and leaves the others as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new: Option<bool>,
}

/// The words models use for a state, brought back to ours before the check:
/// a list that only shows progress must not stop the work it describes.
pub fn tidy(args: &mut Value) {
    let Some(items) = args.get_mut("items").and_then(Value::as_array_mut) else {
        return;
    };
    for item in items {
        let Some(status) = item.get_mut("status") else {
            continue;
        };
        let Some(word) = status.as_str() else {
            continue;
        };
        let ours = match word.trim().to_lowercase().replace([' ', '-'], "_").as_str() {
            "pending" | "todo" | "to_do" | "not_started" | "planned" | "open" => "pending",
            "in_progress" | "doing" | "started" | "active" | "running" => "in_progress",
            "done" | "completed" | "complete" | "finished" => "done",
            _ => continue,
        };
        *status = ours.into();
    }
}

impl Todo {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let todo: Todo = parse(args)?;
        if todo.items.len() > MAX_ITEMS {
            return Err(ToolError::Invalid(format!(
                "a list has at most {MAX_ITEMS} tasks"
            )));
        }
        for item in &todo.items {
            let title = item.title.trim();
            if title.is_empty() {
                return Err(ToolError::Invalid("a task has an empty title".into()));
            }
            if title.chars().count() > MAX_TITLE {
                return Err(ToolError::Invalid(format!(
                    "a title is {MAX_TITLE} characters at most"
                )));
            }
        }
        if let Some(title) = &todo.title
            && title.trim().chars().count() > MAX_TITLE
        {
            return Err(ToolError::Invalid(format!(
                "a title is {MAX_TITLE} characters at most"
            )));
        }
        if todo.new == Some(true) && todo.list.is_some() {
            return Err(ToolError::Invalid(
                "give either list (to update that list) or new (to start another), not both".into(),
            ));
        }
        let running = todo
            .items
            .iter()
            .filter(|i| i.status == Status::InProgress)
            .count();
        if running > 1 {
            return Err(ToolError::Invalid(
                "only one task of a list is in progress at a time".into(),
            ));
        }
        Ok(todo)
    }

    /// The list's title, if one is given.
    pub fn title(&self) -> Option<String> {
        self.title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
    }

    /// La liste telle que le cœur la garde.
    pub fn items(&self) -> Vec<TodoItem> {
        self.items
            .iter()
            .map(|i| TodoItem {
                title: i.title.trim().to_owned(),
                status: match i.status {
                    Status::Pending => TodoStatus::Pending,
                    Status::InProgress => TodoStatus::InProgress,
                    Status::Done => TodoStatus::Done,
                },
            })
            .collect()
    }
}

pub(crate) struct TodoWrite;

impl Tool for TodoWrite {
    fn name(&self) -> &'static str {
        TODO_TOOL
    }
    fn description(&self) -> &'static str {
        "Publishes your task list so the user sees where you are. Use it for work of three steps or more: give the whole list at the start, then call the tool again at each change of state (only one task of a list in progress at a time). You can keep several lists: when the user asks for something else while a list is unfinished, start another with new: true instead of overwriting it. To go on with an unfinished list, even one from an earlier reply, pass its id as list, with all its tasks. An empty items drops a list the user no longer wants. Not needed for a simple answer."
    }
    fn input_schema(&self) -> Value {
        schema_of::<Todo>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("todo", &[])
    }
    /// Aucune : la liste ne sort pas de la tâche.
    fn required(&self, _args: &Value) -> Result<Vec<Capability>, ToolError> {
        Ok(Vec::new())
    }
    /// Le cœur garde la liste lui-même, sans passer par ici.
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        Todo::parse(args)?;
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
    fn other_words_for_a_state() {
        let mut args = json!({"items": [
            {"title": "a", "status": "Completed"},
            {"title": "b", "status": "In progress"},
            {"title": "c", "status": "not_started"},
            {"title": "d", "status": "blocked"}
        ]});
        tidy(&mut args);
        let status = |i: usize| args["items"][i]["status"].as_str().unwrap();
        assert_eq!(
            [status(0), status(1), status(2), status(3)],
            ["done", "in_progress", "pending", "blocked"]
        );
    }

    #[test]
    fn valid_list() {
        let todo = Todo::parse(&json!({"items": [
            {"title": " Lister ", "status": "done"},
            {"title": "Ranger", "status": "in_progress"},
            {"title": "Conclure", "status": "pending"}
        ]}))
        .unwrap();
        let items = todo.items();
        assert_eq!(items[0].title, "Lister");
        assert_eq!(items[1].status, TodoStatus::InProgress);
    }

    /// Every model reads the three states in the schema itself.
    #[test]
    fn the_states_are_in_the_schema() {
        let schema = schema_of::<Todo>();
        assert_eq!(
            schema["properties"]["items"]["items"]["properties"]["status"]["enum"],
            json!(["pending", "in_progress", "done"]),
            "{schema}"
        );
    }

    #[test]
    fn invalid_lists_are_refused() {
        let two_active = json!({"items": [
            {"title": "a", "status": "in_progress"},
            {"title": "b", "status": "in_progress"}
        ]});
        assert!(Todo::parse(&two_active).is_err());
        assert!(Todo::parse(&json!({"items": [{"title": " ", "status": "done"}]})).is_err());
        let long = "x".repeat(MAX_TITLE + 1);
        assert!(Todo::parse(&json!({"items": [{"title": long, "status": "done"}]})).is_err());
        let too_many: Vec<_> = (0..=MAX_ITEMS)
            .map(|i| json!({"title": format!("t{i}"), "status": "pending"}))
            .collect();
        assert!(Todo::parse(&json!({"items": too_many})).is_err());
        let both = json!({"items": [], "list": "3", "new": true});
        assert!(Todo::parse(&both).is_err());
    }
}
