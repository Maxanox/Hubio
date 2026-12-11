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
    /// Pas commencée.
    Pending,
    /// En cours : une seule à la fois.
    InProgress,
    /// Faite.
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// La tâche, en quelques mots, dans la langue de l'utilisateur.
    pub title: String,
    pub status: Status,
}

/// Les arguments de `todo_write` : la liste entière, qui remplace la précédente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Todo {
    /// Toutes les tâches, dans l'ordre, chacune avec son état.
    pub items: Vec<Item>,
}

impl Todo {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let todo: Todo = parse(args)?;
        if todo.items.len() > MAX_ITEMS {
            return Err(ToolError::Invalid(format!(
                "une liste a au plus {MAX_ITEMS} tâches"
            )));
        }
        for item in &todo.items {
            let title = item.title.trim();
            if title.is_empty() {
                return Err(ToolError::Invalid("une tâche a un titre vide".into()));
            }
            if title.chars().count() > MAX_TITLE {
                return Err(ToolError::Invalid(format!(
                    "un titre fait au plus {MAX_TITLE} caractères"
                )));
            }
        }
        let running = todo
            .items
            .iter()
            .filter(|i| i.status == Status::InProgress)
            .count();
        if running > 1 {
            return Err(ToolError::Invalid(
                "une seule tâche est en cours à la fois".into(),
            ));
        }
        Ok(todo)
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
        "Publie ta liste de tâches pour que l'utilisateur voie où tu en es. À utiliser pour un travail de trois étapes ou plus : donne la liste entière au début, puis rappelle l'outil à chaque changement d'état (une seule tâche en cours à la fois). Inutile pour une réponse simple."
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
    fn liste_valide() {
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

    #[test]
    fn listes_refusees() {
        let deux = json!({"items": [
            {"title": "a", "status": "in_progress"},
            {"title": "b", "status": "in_progress"}
        ]});
        assert!(Todo::parse(&deux).is_err());
        assert!(Todo::parse(&json!({"items": [{"title": " ", "status": "done"}]})).is_err());
        let long = "x".repeat(MAX_TITLE + 1);
        assert!(Todo::parse(&json!({"items": [{"title": long, "status": "done"}]})).is_err());
        let trop: Vec<_> = (0..=MAX_ITEMS)
            .map(|i| json!({"title": format!("t{i}"), "status": "pending"}))
            .collect();
        assert!(Todo::parse(&json!({"items": trop})).is_err());
    }
}
