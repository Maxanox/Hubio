//! Les widgets que Hubio crée, sans app (W4, docs/widgets.md) : l'agent
//! qui fait les widgets vérifie une carte (`widget_check`), la pose sur le
//! Home (`widget_save`) ou l'enlève (`widget_delete`).
//!
//! Comme `home_*`, ces outils ne font rien eux-mêmes : le cœur garde les
//! widgets et vérifie chaque carte (briques, contraste, bornes). Un widget
//! n'est que des données : jamais de code, aucun accès aux fichiers. Créer
//! est permis par défaut (`widget:*:create`), comme écrire une app générée :
//! rien de l'utilisateur n'est touché et tout s'enlève.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const CHECK_TOOL: &str = "widget_check";
pub const SAVE_TOOL: &str = "widget_save";
pub const DELETE_TOOL: &str = "widget_delete";
pub const ICONS_TOOL: &str = "icon_search";

/// Les noms de tous les outils des widgets.
pub const TOOLS: &[&str] = &[CHECK_TOOL, SAVE_TOOL, DELETE_TOOL, ICONS_TOOL];

/// Longueur du nom d'un widget, au plus (en caractères).
pub const MAX_NAME: usize = 40;
/// Longueur de la demande gardée, au plus (en caractères).
pub const MAX_REQUEST: usize = 500;

/// The arguments of `widget_check`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckArgs {
    #[schemars(schema_with = "card_schema")]
    pub card: Value,
}

/// Le schéma d'une carte : un texte JSON. Essais avec Gemini Flash-Lite
/// (2026-12-16, météo de Valence) : une carte sans type arrive avec `view`
/// en texte JSON, mais cassé un coup sur deux ; un arbre typé « object » est
/// vidé par le décodage contraint de Gemini (`children: [0, false]`) ; la
/// carte entière en texte réussit en deux appels, trois fois sur trois. Le
/// cœur accepte aussi un objet (d'autres modèles l'envoient ainsi), remet
/// d'aplomb ce qui arrive de travers (`user_widgets::lenient`) et vérifie
/// le reste.
fn card_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::Schema::try_from(serde_json::json!({
        "type": "string",
        "description": "The widget card as JSON text: one object with view (the root brick, {\"type\": \"stack\", \"children\": [...]}), views (S, M, L), title, value, caption, items, expires_ms, timeline, relevance (docs/widgets.md). Write the whole object, every brick out. No actions, no item, no error: a widget without an app only shows."
    }))
    .expect("un objet")
}

impl CheckArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        parse(args)
    }
}

/// Searches in one call of `icon_search`, at most.
pub const MAX_ICON_QUERIES: usize = 8;

/// The arguments of `icon_search`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IconSearchArgs {
    /// What each icon should show, in English, one thing per entry: ["guitar", "sheet music", "practice"]. 1 to 8.
    pub queries: Vec<String>,
}

impl IconSearchArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: IconSearchArgs = parse(args)?;
        if a.queries.is_empty() || a.queries.len() > MAX_ICON_QUERIES {
            return Err(ToolError::Invalid(format!(
                "queries: 1 to {MAX_ICON_QUERIES}"
            )));
        }
        if a.queries.iter().any(|q| q.chars().count() > 80) {
            return Err(ToolError::Invalid(
                "queries: a few words each, 80 characters at most".into(),
            ));
        }
        Ok(a)
    }
}

/// The arguments of `widget_save`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveArgs {
    /// To update a widget you made before: its id (from a previous widget_save). Leave it out to make a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Its name, a few words the user reads in Edit Home ("Lisbon trip countdown").
    pub name: String,
    /// The user's request, in their words, kept so the widget can be remade or refreshed later.
    pub request: String,
    #[schemars(schema_with = "card_schema")]
    pub card: Value,
    /// The hub to show it in, instead of the Home (its identifier, as hub_list gives it). Your own thread's hub needs no further approval. On an update: also shows it there. Leave it out for the Home.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<String>,
    /// The size its block starts at, on the Home or in the hub: "S", "M" (default) or "L". Ignored where it already shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
}

impl SaveArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: SaveArgs = parse(args)?;
        let n = a.name.trim().chars().count();
        if n == 0 || n > MAX_NAME {
            return Err(ToolError::Invalid(format!(
                "name: 1 to {MAX_NAME} characters"
            )));
        }
        let r = a.request.trim().chars().count();
        if r == 0 || r > MAX_REQUEST {
            return Err(ToolError::Invalid(format!(
                "request: 1 to {MAX_REQUEST} characters, the user's words"
            )));
        }
        if a.size
            .as_deref()
            .is_some_and(|s| !matches!(s, "S" | "M" | "L"))
        {
            return Err(ToolError::Invalid("size: S, M or L".into()));
        }
        if let Some(hub) = a.hub.as_deref().filter(|h| !crate::hub::valid_id(h)) {
            return Err(ToolError::Invalid(format!(
                "invalid hub identifier: {hub}; call hub_list for the list"
            )));
        }
        Ok(a)
    }
}

/// The arguments of `widget_delete`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteArgs {
    /// The id of a widget you made (widget_save gave it).
    pub id: String,
}

impl DeleteArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        parse(args)
    }
}

fn create_any() -> Result<Capability, ToolError> {
    Capability::new("widget", "*", "create").map_err(|e| ToolError::Invalid(e.to_string()))
}

/// Ce que demande chaque outil : vérifier ne change rien (`widget:*:read`,
/// une lecture, permise même à une tâche non fiable) ; créer ou mettre à jour,
/// `widget:*:create` ; enlever, `widget:<id>:remove` (demandé à
/// l'utilisateur par défaut).
fn required(tool: &str, args: &Value) -> Result<Vec<Capability>, ToolError> {
    match tool {
        CHECK_TOOL | ICONS_TOOL => Capability::new("widget", "*", "read")
            .map(|c| vec![c])
            .map_err(|e| ToolError::Invalid(e.to_string())),
        DELETE_TOOL => {
            let a = DeleteArgs::parse(args)?;
            Capability::new("widget", &a.id, "remove")
                .map(|c| vec![c])
                .map_err(|e| ToolError::Invalid(e.to_string()))
        }
        _ => Ok(vec![create_any()?]),
    }
}

macro_rules! widget_tool {
    ($ty:ident, $name:expr, $effect:expr, $args:ty, $desc:literal) => {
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
                match $name {
                    CHECK_TOOL | ICONS_TOOL => ("widget", &["read"]),
                    DELETE_TOOL => ("widget", &["remove"]),
                    _ => ("widget", &["create"]),
                }
            }
            fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
                <$args>::parse(args)?;
                required($name, args)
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

/// `widget_check`. Unlike the others it does something outside the core's
/// lock: it waits for the interface to draw the card, out of sight. The core
/// then writes the answer, with what came back ([`Drawn`]).
pub(crate) struct WidgetCheck;

impl Tool for WidgetCheck {
    fn name(&self) -> &'static str {
        CHECK_TOOL
    }
    fn description(&self) -> &'static str {
        "Checks a widget card without saving it, and draws it out of sight: every fault (unknown brick, contrast too low, too many bricks…) with where it is, or ok with what was seen once drawn (cut text, words too long, empty space) and, if you can see, a picture of the three sizes (S, M, L). Call it before widget_save, and fix every fault and everything seen."
    }
    fn input_schema(&self) -> Value {
        schema_of::<CheckArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("widget", &["read"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        CheckArgs::parse(args)?;
        required(CHECK_TOOL, args)
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a = CheckArgs::parse(args)?;
        let drawn = ctx.booth().draw(&a.card, DRAW_WAIT);
        Ok(ToolRun {
            output: serde_json::to_string(&drawn).unwrap_or_default(),
            labels: Labels::default(),
            undo: None,
        })
    }
}

/// How long `widget_check` waits for its card to be drawn, once its turn
/// comes.
const DRAW_WAIT: Duration = Duration::from_secs(12);
/// How long it waits for the picture once the page has measured the card.
const PICTURE_WAIT: Duration = Duration::from_secs(4);
/// How long it waits in all, its turn included.
const LINE_WAIT: Duration = Duration::from_secs(40);
/// The interface asks for drafts all the time; silent for this long, it is
/// not there (no screen, a test) and nothing waits.
const INTERFACE_GONE: Duration = Duration::from_secs(6);
/// What the page measured, at most.
const MAX_FACTS: usize = 16;
const MAX_FACT: usize = 200;
/// A picture, at most (bytes, in base64).
const MAX_PICTURE: usize = 2 * 1024 * 1024;

/// What drawing a card gave.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Drawn {
    /// What the page measured; none if it did not draw.
    pub facts: Option<Vec<String>>,
    /// A PNG in base64.
    pub picture: Option<String>,
}

/// Turns the card of an agent into the one to draw; `None` if it has faults.
type Checker = fn(&Value) -> Option<Value>;

/// Widget drafts waiting to be drawn, one at a time. An agent's thread waits
/// here, without the core's lock; the interface takes the first draft, draws
/// it out of sight, and says what it saw.
#[derive(Default)]
pub struct Booth {
    checker: OnceLock<Checker>,
    line: Mutex<Line>,
    changed: Condvar,
}

#[derive(Default)]
struct Line {
    last: u64,
    drafts: VecDeque<Draft>,
    asked: Option<Instant>,
}

struct Draft {
    id: String,
    card: Value,
    drawn: Drawn,
    /// When its turn came.
    since: Option<Instant>,
}

impl Booth {
    pub fn set_checker(&self, checker: Checker) {
        let _ = self.checker.set(checker);
    }

    fn line(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until the card is drawn, or `wait` at most. `None`: the card
    /// has faults, or nobody draws.
    pub fn draw(&self, card: &Value, wait: Duration) -> Option<Drawn> {
        let card = self.checker.get()?(card)?;
        let mut line = self.line();
        if line.asked.is_none_or(|t| t.elapsed() > INTERFACE_GONE) {
            return None;
        }
        line.last += 1;
        let id = format!("d{}", line.last);
        line.drafts.push_back(Draft {
            id: id.clone(),
            card,
            drawn: Drawn::default(),
            since: None,
        });
        let last = Instant::now() + LINE_WAIT.max(wait);
        let mut picture_by = None;
        // Gone from the line: it can't be drawn.
        while let Some(d) = line.drafts.iter().find(|d| d.id == id) {
            if d.drawn.picture.is_some() {
                break;
            }
            // Measured: the picture follows at once, or never.
            if d.drawn.facts.is_some() && picture_by.is_none() {
                picture_by = Some(Instant::now() + PICTURE_WAIT);
            }
            let end = d
                .since
                .map(|t| t + wait)
                .into_iter()
                .chain(picture_by)
                .fold(last, Instant::min);
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || line.asked.is_none_or(|t| t.elapsed() > INTERFACE_GONE) {
                break;
            }
            // Its turn can come meanwhile: looked at again each second.
            line = self
                .changed
                .wait_timeout(line, left.min(Duration::from_secs(1)))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        let at = line.drafts.iter().position(|d| d.id == id)?;
        let drawn = line.drafts.remove(at)?.drawn;
        (drawn != Drawn::default()).then_some(drawn)
    }

    /// The draft to draw now, for the interface.
    pub fn first(&self) -> Option<String> {
        let mut line = self.line();
        line.asked = Some(Instant::now());
        let draft = line.drafts.iter_mut().find(|d| d.drawn.picture.is_none())?;
        draft.since.get_or_insert_with(Instant::now);
        Some(draft.id.clone())
    }

    pub fn card(&self, id: &str) -> Option<Value> {
        self.line()
            .drafts
            .iter()
            .find(|d| d.id == id)
            .map(|d| d.card.clone())
    }

    /// What the page measured, then the shell's picture; neither: it can't be
    /// drawn, the agent stops waiting. False if nobody
    /// waits for this draft any more.
    pub fn drawn(&self, id: &str, facts: Option<Vec<String>>, picture: Option<String>) -> bool {
        let mut line = self.line();
        let Some(at) = line.drafts.iter().position(|d| d.id == id) else {
            return false;
        };
        if facts.is_none() && picture.is_none() {
            line.drafts.remove(at);
            self.changed.notify_all();
            return true;
        }
        let drawn = &mut line.drafts[at].drawn;
        if let Some(facts) = facts {
            drawn.facts = Some(
                facts
                    .iter()
                    .take(MAX_FACTS)
                    .map(|f| f.chars().take(MAX_FACT).collect())
                    .collect(),
            );
        }
        if let Some(p) = picture.filter(|p| p.len() <= MAX_PICTURE) {
            drawn.picture = Some(p);
        }
        self.changed.notify_all();
        true
    }
}

widget_tool!(
    IconSearch,
    ICONS_TOOL,
    ToolEffect::Read,
    IconSearchArgs,
    "Finds icons by what they show, among all of Lucide and Phosphor (about 3,700). Returns the names to use in an icon brick, a widget action or an app."
);
widget_tool!(
    WidgetSave,
    SAVE_TOOL,
    ToolEffect::Write,
    SaveArgs,
    "Saves a widget you made (no app behind it) and puts it on the user's Home, or in a hub's overview (hub), or updates one you made before (id). The card is checked like widget_check: a card with faults is refused. Returns its id."
);
widget_tool!(
    WidgetDelete,
    DELETE_TOOL,
    ToolEffect::Write,
    DeleteArgs,
    "Deletes a widget you made (and takes it off the Home). Only when the user asks; the user approves it."
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_draft_waits_to_be_drawn() {
        let booth = std::sync::Arc::new(Booth::default());
        let card = json!({"value": "12"});
        booth.set_checker(|c| c["value"].is_string().then(|| c.clone()));
        let long = Duration::from_secs(20);
        // Nobody draws: no wait.
        assert_eq!(booth.draw(&card, long), None);
        assert_eq!(booth.first(), None);
        // A card with faults is not drawn.
        assert_eq!(booth.draw(&json!({}), long), None);
        let agent = {
            let (booth, card) = (booth.clone(), card.clone());
            std::thread::spawn(move || booth.draw(&card, long))
        };
        let id = loop {
            if let Some(id) = booth.first() {
                break id;
            }
            std::thread::yield_now();
        };
        assert_eq!(booth.card(&id), Some(card.clone()));
        assert!(booth.drawn(&id, Some(vec!["x".repeat(900); 40]), None));
        assert!(booth.drawn(&id, None, Some("png".into())));
        let seen = agent.join().unwrap().unwrap();
        assert_eq!(seen.picture.as_deref(), Some("png"));
        let facts = seen.facts.unwrap();
        assert_eq!((facts.len(), facts[0].len()), (MAX_FACTS, MAX_FACT));
        assert!(!booth.drawn(&id, None, None));
        // It can't be drawn: the wait ends at once.
        let agent = {
            let (booth, card) = (booth.clone(), card.clone());
            std::thread::spawn(move || booth.draw(&card, long))
        };
        let id = loop {
            if let Some(id) = booth.first() {
                break id;
            }
            std::thread::yield_now();
        };
        assert!(booth.drawn(&id, None, None));
        assert_eq!(agent.join().unwrap(), None);
    }

    #[test]
    fn arguments_are_parsed() {
        let ok = json!({"name": "Lisbon", "request": "a countdown to Lisbon", "card": {"value": "12 days"}});
        assert!(SaveArgs::parse(&ok).is_ok());
        let mut bad = ok.clone();
        bad["name"] = json!("");
        assert!(SaveArgs::parse(&bad).is_err());
        let mut bad = ok.clone();
        bad["size"] = json!("XL");
        assert!(SaveArgs::parse(&bad).is_err());
        assert!(DeleteArgs::parse(&json!({})).is_err());
    }
}
