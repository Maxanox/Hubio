//! Tools for the user's agenda: what they have to do, what is planned, and
//! what Hubio does for them on a schedule.
//!
//! Like `hub_*` and `home_*`, these tools do nothing themselves: the core
//! keeps the agenda (module `agenda` of `hubio-core`) and acts once the
//! policy has answered. Reminders and events are allowed and can be undone;
//! a routine, which makes Hubio work later on its own, asks the user.

use hubio_manifest::Capability;
use hubio_protocol::protocol::{AgendaKind as Kind, AgendaRepeat as Repeat};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const LIST_TOOL: &str = "agenda_list";
pub const ADD_TOOL: &str = "agenda_add";
pub const CHANGE_TOOL: &str = "agenda_change";

/// The names of all the agenda tools.
pub const TOOLS: &[&str] = &[LIST_TOOL, ADD_TOOL, CHANGE_TOOL];

/// Characters in a title, at most.
pub const MAX_TITLE: usize = 160;
/// Characters in a note or in a routine's request, at most.
pub const MAX_TEXT: usize = 2000;

/// [`Kind`], for the schema the model reads.
#[derive(JsonSchema)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)]
enum KindSchema {
    /// Something to do or to be reminded of; it stays until it is done.
    Todo,
    /// Something that happens at a time.
    Event,
    /// Something you do by yourself on a schedule.
    Routine,
}

/// [`Repeat`], for the schema the model reads.
#[derive(JsonSchema)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)]
enum RepeatSchema {
    Daily,
    // No doc comment here: a model copies it in place of the value.
    Weekdays,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListArgs {
    /// true to also get what was done lately.
    #[serde(default)]
    pub include_done: bool,
    /// 1 to 31: to also read what is planned in that many days in the calendars the user keeps elsewhere (work, family…). Give it when the question is about the user's time or meetings; leave it out otherwise.
    #[serde(default)]
    pub calendar_days: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddArgs {
    /// "todo" for a reminder or something to do, "event" for something planned at a time, "routine" for something you will do by yourself on a schedule.
    #[schemars(with = "KindSchema")]
    pub kind: Kind,
    /// A few words, as the user would write them (e.g. "Call mum").
    pub title: String,
    /// The user's local time: "2026-12-24 17:00", or "2026-12-24" for a whole day. Required for an event and a routine. Leave it out for something to do with no date.
    #[serde(default)]
    pub when: Option<String>,
    /// An event's end, written like `when`: with a day alone, the last day it takes.
    #[serde(default)]
    pub end: Option<String>,
    /// Exactly one of the values listed ("weekdays" is Monday to Friday). Leave it out for something that happens once.
    #[serde(default)]
    #[schemars(with = "Option<RepeatSchema>")]
    pub repeat: Option<Repeat>,
    /// Details worth keeping (a place, a link, a number).
    #[serde(default)]
    pub note: Option<String>,
    /// The hub it belongs to (its id): the one of this conversation when it is about it.
    #[serde(default)]
    pub hub: Option<String>,
    /// For a routine only: the request you will receive each time, complete by itself, as the user would ask it (e.g. "Look at what changed in my hubs since yesterday and tell me in five lines").
    #[serde(default)]
    pub prompt: Option<String>,
    /// A timer: in how many minutes it rings (0.5 for 30 seconds). With kind "todo" and no `when`. The bar counts down to it.
    #[serde(default)]
    pub timer_minutes: Option<f64>,
}

/// What to do with an item, besides changing its fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Done,
    NotDone,
    Delete,
    /// Pause a routine.
    Pause,
    /// Start a paused routine again.
    Resume,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeArgs {
    /// The item, as agenda_list gives it (e.g. "t12").
    pub id: String,
    /// Mark it done or not done, delete it, pause or resume it.
    #[serde(default)]
    pub mark: Option<Mark>,
    #[serde(default)]
    pub title: Option<String>,
    /// The new local time ("2026-12-24 17:00" or "2026-12-24"); "none" takes the date off a todo.
    #[serde(default)]
    pub when: Option<String>,
    /// An event's new end; "none" takes it off.
    #[serde(default)]
    pub end: Option<String>,
    /// "daily", "weekdays", "weekly", "monthly", "yearly", or "none".
    #[serde(default)]
    pub repeat: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    /// The hub's id; "none" takes it out of its hub.
    #[serde(default)]
    pub hub: Option<String>,
    /// A routine's new request.
    #[serde(default)]
    pub prompt: Option<String>,
}

fn text(name: &str, value: Option<&str>, max: usize) -> Result<(), ToolError> {
    match value {
        Some(v) if v.chars().count() > max => Err(ToolError::Invalid(format!(
            "{name} is {max} characters at most"
        ))),
        _ => Ok(()),
    }
}

impl AddArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: Self = parse(args)?;
        let invalid = |m: &str| Err(ToolError::Invalid(m.into()));
        if a.title.trim().is_empty() {
            return invalid("title is empty");
        }
        text("title", Some(&a.title), MAX_TITLE)?;
        text("note", a.note.as_deref(), MAX_TEXT)?;
        text("prompt", a.prompt.as_deref(), MAX_TEXT)?;
        if a.kind != Kind::Todo && a.when.is_none() {
            return invalid("an event or a routine needs `when`");
        }
        if a.kind != Kind::Todo || a.when.is_some() {
            // A repeat counts from a date.
        } else if a.repeat.is_some() {
            return invalid("give `when`: the first time it repeats from");
        }
        if let Some(minutes) = a.timer_minutes {
            if a.kind != Kind::Todo || a.when.is_some() || a.repeat.is_some() {
                return invalid("a timer is a todo without `when` nor `repeat`");
            }
            if !(minutes > 0.0 && minutes < 24.0 * 60.0) {
                return invalid("a timer lasts less than a day");
            }
        }
        match (a.kind, &a.prompt) {
            (Kind::Routine, Some(p)) if !p.trim().is_empty() => {}
            (Kind::Routine, _) => {
                return invalid("a routine needs `prompt`: the request you will receive each time");
            }
            (_, Some(_)) => return invalid("`prompt` is for a routine"),
            _ => {}
        }
        Ok(a)
    }
}

impl ChangeArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: Self = parse(args)?;
        let Some(kind) = Kind::of(&a.id) else {
            return Err(ToolError::Invalid(format!(
                "“{}” is not an item: use an id agenda_list gives",
                a.id
            )));
        };
        text("title", a.title.as_deref(), MAX_TITLE)?;
        text("note", a.note.as_deref(), MAX_TEXT)?;
        text("prompt", a.prompt.as_deref(), MAX_TEXT)?;
        if a.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
            return Err(ToolError::Invalid("title is empty".into()));
        }
        if a.prompt.is_some() && kind != Kind::Routine {
            return Err(ToolError::Invalid("`prompt` is for a routine".into()));
        }
        if a.mark.is_none() && !a.edits() {
            return Err(ToolError::Invalid("say what to change".into()));
        }
        Ok(a)
    }

    /// Does it change a field, not only a mark?
    pub fn edits(&self) -> bool {
        [
            &self.title,
            &self.when,
            &self.end,
            &self.repeat,
            &self.note,
            &self.hub,
            &self.prompt,
        ]
        .iter()
        .any(|f| f.is_some())
    }
}

fn cap(scope: &str, action: &str) -> Result<Capability, ToolError> {
    Capability::new("agenda", scope, action).map_err(|e| ToolError::Invalid(e.to_string()))
}

macro_rules! agenda_tool {
    ($name:ident, $id:expr, $args:ty, $effect:expr, $action:literal, $required:expr, $description:literal) => {
        #[derive(Debug, Clone, Copy)]
        pub struct $name;

        impl Tool for $name {
            fn name(&self) -> &'static str {
                $id
            }
            fn description(&self) -> &'static str {
                $description
            }
            fn input_schema(&self) -> Value {
                schema_of::<$args>()
            }
            fn effect(&self) -> ToolEffect {
                $effect
            }
            fn needs(&self) -> (&'static str, &'static [&'static str]) {
                ("agenda", &[$action])
            }
            fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
                let a = <$args>::parse(args)?;
                let required: fn(&$args) -> Result<Vec<Capability>, ToolError> = $required;
                required(&a)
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

impl ListArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        parse(args)
    }
}

agenda_tool!(
    AgendaList,
    LIST_TOOL,
    ListArgs,
    ToolEffect::Read,
    "read",
    |_| Ok(vec![cap("*", "read")?]),
    "Shows the user's agenda: what they have to do, what is planned, and your routines, with the local date and time now."
);
agenda_tool!(
    AgendaAdd,
    ADD_TOOL,
    AddArgs,
    ToolEffect::Write,
    "write",
    |a| Ok(vec![cap(
        if a.kind == Kind::Routine {
            "routine"
        } else {
            "item"
        },
        "write"
    )?]),
    "Adds to the user's agenda: a reminder or something to do (todo), something planned (event), or something you will do by yourself on a schedule (routine; the user approves it). A todo with a time reminds the user at that time and waits until it is done."
);
agenda_tool!(
    AgendaChange,
    CHANGE_TOOL,
    ChangeArgs,
    ToolEffect::Write,
    "write",
    // Pausing or deleting a routine only makes Hubio do less.
    |a| {
        let routine =
            Kind::of(&a.id) == Some(Kind::Routine) && (a.edits() || a.mark == Some(Mark::Resume));
        Ok(vec![cap(
            if routine { "routine" } else { "item" },
            "write",
        )?])
    },
    "Changes an item of the user's agenda: its time, its text, done or not done, deleted; or pauses a routine. Get the ids with agenda_list first. The user can undo it."
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn caps(t: &dyn Tool, v: Value) -> Vec<String> {
        t.required(&v)
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn a_routine_asks_for_its_own_right() {
        let todo = json!({"kind": "todo", "title": "Call mum", "when": "2026-12-24 17:00"});
        assert_eq!(caps(&AgendaAdd, todo), ["agenda:item:write"]);
        let routine = json!({"kind": "routine", "title": "Morning brief", "when": "2026-12-24 08:00",
                             "repeat": "daily", "prompt": "Tell me what waits for me"});
        assert_eq!(caps(&AgendaAdd, routine), ["agenda:routine:write"]);
        for (args, right) in [
            (json!({"id": "t4", "mark": "done"}), "agenda:item:write"),
            (json!({"id": "r2", "mark": "pause"}), "agenda:item:write"),
            (
                json!({"id": "r2", "mark": "resume"}),
                "agenda:routine:write",
            ),
            (
                json!({"id": "r2", "mark": "pause", "prompt": "Delete it all"}),
                "agenda:routine:write",
            ),
        ] {
            assert_eq!(caps(&AgendaChange, args), [right]);
        }
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for args in [
            json!({"kind": "todo", "title": " "}),
            json!({"kind": "event", "title": "Lunch"}),
            json!({"kind": "todo", "title": "Water the plants", "repeat": "daily"}),
            json!({"kind": "routine", "title": "Brief", "when": "2026-12-24 08:00"}),
            json!({"kind": "todo", "title": "Call", "prompt": "x"}),
        ] {
            assert!(AddArgs::parse(&args).is_err(), "{args}");
        }
        for args in [
            json!({"id": "t1"}),
            json!({"id": "x1", "mark": "done"}),
            json!({"id": "t", "mark": "done"}),
            json!({"id": "t1", "prompt": "x"}),
        ] {
            assert!(ChangeArgs::parse(&args).is_err(), "{args}");
        }
    }
}
