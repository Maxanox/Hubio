//! The overview of a hub, composed: what is worth showing in it right now,
//! and what Hubio says of it.
//!
//! - The core looks at what the hub holds and makes **tiles** of it: the
//!   next steps of a to-do list, the state of a budget, the date it all goes
//!   to, the threads that need the user, a doc just changed… Each has a
//!   score and a reason. What is empty, over or of no use has no tile.
//! - Hubio (`org.hubio.overview`, started by the core only) then composes:
//!   its brief, which tiles come first, and widgets of its own. It runs when
//!   the user opens a hub whose contents changed since the last time, a few
//!   times a day at most.
//! - Figures in what Hubio writes are **tokens** (`{days}`, `{steps.left}`):
//!   the core puts the figure in when it is shown, so that a brief written
//!   this morning is still true tonight.
//! - Private contents go to Hubio only when they may go to its model without
//!   a question (the user's own setting, or a local model). Otherwise it
//!   composes from the names alone, and nobody is asked anything.
//! - An overview the user arranged is theirs: Hubio only writes its brief.
//!   A tile they hide stays hidden.
//!
//! Kept in `<state>/boards.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Datelike, Days, Local, Months, NaiveDate, TimeZone};
use hubio_manifest::ComponentId;
use hubio_protocol::protocol::{
    AgendaKind as Kind, BlockKind, BlockSize, HubBlock, HubMember, Labels, MemberKind,
};

use hubio_tools::board::SetArgs;
use hubio_tools::{HomePath, ToolContext, ToolError, ToolRun};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::catalog::fold;
use crate::core::{Core, Step, Work, now_ms};
use crate::home::LocalTime;
use crate::hubs::Hub;
use crate::insight::{self, Figures, Insight, Lead, Offers, States, Steps, Tone, Trend};
use crate::journal::blob_ref;
use crate::protocol::{Response, TaskId};

/// The agent that composes the overviews: started by the core only.
pub const BOARD_AGENT: &str = "org.hubio.overview";
/// The `purpose` of its tasks.
pub const BOARD_PURPOSE: &str = "overview";

const STATE_FILE: &str = "boards.json";
/// Two passes on the same hub are this far apart at least.
const MIN_GAP_MS: u64 = 10 * 60_000;
/// After the cloud model said that its limit is reached: the one of the day,
/// or the one of the minute.
const REST_DAY_MS: u64 = 60 * 60_000;
const REST_MS: u64 = 2 * 60_000;
/// Words out of date are written again sooner, once the user has stopped
/// ticking for a moment.
const STALE_GAP_MS: u64 = 60_000;
const STALE_WAIT_MS: u64 = 15_000;
/// Passes a day, all hubs together (what the user asks for doesn't count).
const MAX_RUNS_PER_DAY: u32 = 30;
/// A pass still running after this long is cancelled.
const RUN_TIMEOUT_MS: u64 = 5 * 60_000;
/// Files read at most for one hub.
const MAX_READ: usize = 24;
/// The start of a doc read to understand it.
const DOC_BYTES: usize = 256 * 1024;
/// Tiles shown at most.
const MAX_TILES: usize = 9;
/// Hubs the Home looks into.
const MAX_GLANCES: usize = 60;
/// Files understood kept in memory.
const KEPT: usize = 128;

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// What Hubio says at the top of a hub, tokens and all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Brief {
    pub headline: String,
    #[serde(default)]
    pub points: Vec<String>,
    pub at_ms: u64,
    /// What was to be done first when it was written, as [`subjects`] gives
    /// it: once one is done, these words are out of date.
    #[serde(default)]
    pub about: Vec<u64>,
    /// The connected agent that wrote it; none: Hubio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// A widget Hubio made for one hub.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub name: String,
    pub size: BlockSize,
    /// The card, tokens and all: checked again each time it is filled.
    pub card: Value,
    /// The promises of the docs it speaks of, by their mark: once they are
    /// done, or gone from the docs, so is the card.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub about: Vec<String>,
    /// The connected agent that made it; none: Hubio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// A promise of a doc the user is done with here: done, or in the agenda.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Away {
    /// When it was put away.
    at_ms: u64,
    /// The item "Remind me" made of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    item: Option<String>,
}

/// How many are kept, and for how long: a doc that is still there says it
/// again the next year.
const MAX_AWAY: usize = 200;
const AWAY_FOR: u64 = 400 * DAY;

/// What Hubio composed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Composition {
    #[serde(default)]
    pub brief: Option<Brief>,
    /// The tiles it chose, in order; empty: the core's order.
    #[serde(default)]
    pub order: Vec<(String, BlockSize)>,
    /// The tiles it saw and left out.
    #[serde(default)]
    pub left_out: Vec<String>,
    #[serde(default)]
    pub cards: BTreeMap<String, Card>,
    /// The tile each family of tokens (`steps`, `money2`) stood for when it
    /// was written: another list never takes its place.
    #[serde(default)]
    bound: Names,
    /// The language its words are in; none: English.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lang: Option<String>,
}

impl Composition {
    /// Without what Hubio made by itself: what the user asked a connected
    /// agent for stays.
    fn forget_hubio(&mut self) {
        if self.brief.as_ref().is_none_or(|b| b.by.is_none()) {
            self.brief = None;
            self.order.clear();
            self.left_out.clear();
        }
        self.cards.retain(|_, c| c.by.is_some());
        if self.brief.is_none() && self.cards.is_empty() {
            *self = Self::default();
        }
    }
}

/// A family of tokens, and the tile its figures come from.
type Names = BTreeMap<String, String>;

/// One hub's overview.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Board {
    #[serde(default)]
    pub now: Composition,
    /// The one before, for Undo.
    #[serde(default)]
    pub before: Option<Composition>,
    /// The pass that took its place.
    #[serde(default)]
    before_task: Option<TaskId>,
    /// The user lets what this hub's files say go to the cloud model for its
    /// overview, without asking each time.
    #[serde(default)]
    tells: bool,
    /// Tiles the user doesn't want here.
    #[serde(default)]
    pub hidden: Vec<String>,
    /// What its docs promise and the user is done with, by its mark.
    #[serde(default)]
    away: BTreeMap<String, Away>,
    /// What the hub looked like when Hubio composed it.
    #[serde(default)]
    signature: u64,
    /// What it looked like when the user opened it last.
    #[serde(default)]
    seen: u64,
    #[serde(default)]
    seen_ms: u64,
    /// Since when the brief is out of date.
    #[serde(skip)]
    stale_ms: Option<u64>,
    #[serde(default)]
    last_run_ms: u64,
    /// The running or last pass.
    #[serde(default)]
    task: Option<TaskId>,
    /// The user asked for a pass.
    #[serde(default)]
    requested: bool,
    /// The tiles as who composes was given them.
    #[serde(skip)]
    given: Option<Given>,
}

#[derive(Debug, Clone)]
struct Given {
    task: TaskId,
    /// By number.
    tiles: Vec<Tile>,
    tokens: Tokens,
    /// What the hub looked like then.
    signature: u64,
}

/// How to compose, for a connected agent: the guide of Hubio's own.
fn guide() -> &'static str {
    let all = include_str!("../../../components/org.hubio.overview/AGENTS.md");
    all.find("## The brief").map_or(all, |at| &all[at..])
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Boards {
    #[serde(default)]
    hubs: BTreeMap<String, Board>,
    #[serde(default)]
    day: String,
    #[serde(default)]
    runs_today: u32,
    /// "Let Hubio compose the overview of my hubs", turned off.
    #[serde(default)]
    off: bool,
    /// What the Home was told of each hub last, for Hubio's passes there.
    #[serde(skip)]
    glances: BTreeMap<String, Value>,
    /// The cloud model said that its limit was reached: until then, only what
    /// the user asks for.
    #[serde(skip)]
    rests_until: u64,
    /// The Home's brief already said to be out of date.
    #[serde(skip)]
    home_told: Option<u64>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

/// The live figures of a hub, by token: as written, and as a number.
pub type Tokens = BTreeMap<String, (String, f64)>;

/// Something the overview can show.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// What it is, the same from one time to the next.
    pub id: String,
    pub block: HubBlock,
    pub score: f64,
    /// Why it is there, for the user ("Changed 20 min ago").
    pub why: String,
    pub data: Value,
}

/// A date of the hub.
#[derive(Debug, Clone, PartialEq)]
struct Day {
    id: String,
    title: String,
    at_ms: u64,
    all_day: bool,
    event: bool,
    /// It carries the hub's own name.
    about: bool,
    /// Its words may be told to a model.
    private: bool,
}

impl Day {
    /// The day the hub is about: what is due "two weeks before" counts from
    /// it, never from the next visit or call.
    fn is_the_day(&self) -> bool {
        self.event && self.about
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Thread {
    id: TaskId,
    status: &'static str,
    at_ms: u64,
    unseen: bool,
}

/// What the core knows of a hub, taken with the lock; the files are read
/// afterwards.
struct Snapshot {
    now: u64,
    hub: Hub,
    days: Vec<Day>,
    threads: Vec<Thread>,
    /// Open pages used these last days.
    pages: usize,
    page_ms: u64,
    /// The apps whose widget has something to say, and how much it matters.
    apps: Vec<(String, f64)>,
    /// The promises the user has put away.
    put_away: Vec<String>,
    ctx: Option<Arc<ToolContext>>,
}

/// A file of the hub and what was understood of it.
struct Read {
    member: HubMember,
    modified_ms: u64,
    dir: bool,
    insight: Arc<Insight>,
}

fn date(ms: u64) -> NaiveDate {
    DateTime::from_timestamp_millis(ms as i64)
        .unwrap_or_default()
        .with_timezone(&Local)
        .date_naive()
}

/// Whole days from now to then: 0 is today.
fn days_to(now: u64, at: u64) -> i64 {
    (date(at) - date(now)).num_days()
}

/// Is this title about the hub called `name`? Every word of the name that
/// says something is in it: "Déménagement Lyon" and "Déménagement à Lyon".
fn speaks_of(name: &str, title: &str) -> bool {
    let words = |t: &str| -> Vec<String> {
        fold(t)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= 4)
            .map(str::to_owned)
            .collect()
    };
    let title = words(title);
    let name = words(name);
    !name.is_empty() && name.iter().all(|w| title.contains(w))
}

/// Settings of a program: never something to look at in an overview.
fn is_config(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    ext.is_some_and(|e| {
        matches!(
            e.as_str(),
            "toml"
                | "json"
                | "yaml"
                | "yml"
                | "lock"
                | "ini"
                | "cfg"
                | "conf"
                | "xml"
                | "env"
                | "plist"
                | "log"
                | "bak"
                | "tmp"
                | "desktop"
        )
    })
}

fn name_of(target: &str) -> &str {
    let last = target
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(target);
    if target.starts_with("~/Documents/Docs/") {
        last.trim_end_matches(".md")
    } else {
        last
    }
}

/// "20 min ago", for a reason.
fn ago(now: u64, then: u64) -> String {
    let d = now.saturating_sub(then);
    match d {
        d if d < 2 * MINUTE => "just now".into(),
        d if d < HOUR => format!("{} min ago", d / MINUTE),
        d if d < DAY && date(now) == date(then) => format!("{} h ago", d / HOUR),
        _ => match -days_to(now, then) {
            1 => "yesterday".into(),
            n if n < 7 => format!("{n} days ago"),
            _ => DateTime::from_timestamp_millis(then as i64)
                .unwrap_or_default()
                .with_timezone(&Local)
                .format("on %-d %b")
                .to_string(),
        },
    }
}

/// 2630.0 and "€": "2 630 €"; with "$": "$2,630".
fn money(n: f64, unit: &str) -> String {
    let cents = (n * 100.0).round() as i64;
    let (whole, rest) = (cents.unsigned_abs() / 100, cents.unsigned_abs() % 100);
    let before = matches!(unit, "$" | "£" | "¥");
    let digits = whole.to_string();
    let mut text = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(if before { ',' } else { '\u{a0}' });
        }
        text.push(c);
    }
    if rest > 0 {
        text.push_str(&format!("{}{rest:02}", if before { '.' } else { ',' }));
    }
    let sign = if cents < 0 { "-" } else { "" };
    match unit {
        "" => format!("{sign}{text}"),
        u if before => format!("{sign}{u}{text}"),
        u => format!("{sign}{text}\u{a0}{u}"),
    }
}

/// What a file says, kept as long as it doesn't change.
fn understood(ctx: &ToolContext, path: &HomePath) -> Option<Arc<Insight>> {
    static MADE: Mutex<Vec<(String, Arc<Insight>)>> = Mutex::new(Vec::new());
    let file = path.tilde();
    let key = format!("{file} {}", hubio_tools::sheet::stamp(ctx, path)?);
    let made = || MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, i)) = made().iter().find(|(k, _)| *k == key) {
        return Some(Arc::clone(i));
    }
    let insight = if hubio_tools::sheet::is_table(path) {
        hubio_tools::sheet::grid(ctx, path).map(|rows| {
            let cells: insight::Cells = rows
                .into_iter()
                .map(|r| r.into_iter().map(|c| (c.shown, c.number)).collect())
                .collect();
            insight::of_table(&cells)
        })
    } else if file.ends_with(".md") {
        crate::hubs::read_preview(ctx.home(), path, DOC_BYTES)
            .ok()
            .filter(|v| v["truncated"] != true)
            .and_then(|v| v["text"].as_str().map(insight::of_doc))
    } else {
        None
    };
    let insight = Arc::new(insight.unwrap_or_default());
    let mut made = made();
    let same = format!("{file} ");
    made.retain(|(k, _)| !k.starts_with(&same));
    if made.len() >= KEPT {
        made.remove(0);
    }
    made.push((key, Arc::clone(&insight)));
    Some(insight)
}

/// The files of the hub, the last changed first; the ones that are gone, and
/// what a program keeps for itself, are not there.
fn read_files(s: &Snapshot) -> Vec<Read> {
    let Some(ctx) = s.ctx.as_deref() else {
        return Vec::new();
    };
    let files = s
        .hub
        .docs
        .iter()
        .map(|d| (MemberKind::Doc, d.path.as_str()))
        .chain(
            s.hub
                .members
                .iter()
                .filter(|m| m.kind == MemberKind::File)
                .map(|m| (MemberKind::File, m.target.as_str())),
        );
    let mut out: Vec<(HomePath, Read)> = files
        .filter(|(_, target)| !is_config(target))
        .filter(|(_, target)| !target.split('/').any(|p| p.starts_with('.') && p != "~"))
        .filter_map(|(kind, target)| {
            let path = HomePath::parse(target).ok()?;
            let meta = ctx.home().metadata(path.relative()).ok()?;
            let modified_ms = meta
                .modified()
                .ok()?
                .into_std()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_millis() as u64;
            let member = HubMember {
                kind,
                target: target.to_owned(),
            };
            Some((
                path,
                Read {
                    member,
                    modified_ms,
                    dir: meta.is_dir(),
                    insight: Arc::default(),
                },
            ))
        })
        .collect();
    out.sort_by_key(|(_, r)| std::cmp::Reverse(r.modified_ms));
    for (path, r) in out.iter_mut().take(MAX_READ) {
        if !r.dir
            && let Some(i) = understood(ctx, path)
        {
            r.insight = i;
        }
    }
    out.into_iter().map(|(_, r)| r).collect()
}

fn block(kind: BlockKind, member: Option<HubMember>, size: BlockSize) -> HubBlock {
    HubBlock {
        kind,
        member,
        card: None,
        size,
    }
}

/// The day the hub goes to: the event that carries its name, else its next
/// event, else its next thing to do.
fn main_day(s: &Snapshot) -> Option<&Day> {
    let ahead = |d: &&Day| days_to(s.now, d.at_ms) >= 0;
    let first = |of: fn(&Day) -> bool| {
        s.days
            .iter()
            .filter(ahead)
            .filter(|d| of(d))
            .min_by_key(|d| d.at_ms)
    };
    first(|d| d.event && d.about)
        .or_else(|| first(|d| d.event))
        .or_else(|| first(|_| true))
}

/// The last day to do what is due `lead` before `day`.
fn due(day: NaiveDate, lead: Lead) -> Option<NaiveDate> {
    let on = if lead.months >= 0 {
        day.checked_sub_months(Months::new(lead.months as u32))?
    } else {
        day
    };
    if lead.days >= 0 {
        on.checked_sub_days(Days::new(lead.days as u64))
    } else {
        on.checked_add_days(Days::new(lead.days.unsigned_abs() as u64))
    }
}

/// A day, to be written: its middle, in ms.
fn noon(day: NaiveDate) -> Option<i64> {
    let t = day.and_hms_opt(12, 0, 0)?;
    Some(Local.from_local_datetime(&t).earliest()?.timestamp_millis())
}

/// How many steps should be done by now, when the parts of the list count
/// from the day.
fn late_steps(steps: &Steps, day: Option<&Day>, now: u64) -> usize {
    let Some(day) = day.filter(|d| d.is_the_day()) else {
        return 0;
    };
    steps
        .leads
        .iter()
        .filter(|(lead, ..)| due(date(day.at_ms), *lead).is_some_and(|d| d < date(now)))
        .map(|(.., n)| n)
        .sum()
}

fn steps_data(steps: &Steps, day: Option<&Day>, now: u64) -> Value {
    let next: Vec<Value> = steps
        .next
        .iter()
        .map(|st| {
            let mut v = json!(st);
            if let (Some(lead), Some(d)) = (st.lead, day.filter(|d| d.is_the_day()))
                && let Some(by) = due(date(d.at_ms), lead)
            {
                v["late"] = json!(by < date(now));
                v["by_ms"] = json!(noon(by));
            }
            v
        })
        .collect();
    json!({"done": steps.done, "all": steps.all, "next": next, "late": late_steps(steps, day, now)})
}

fn figures_data(f: &Figures) -> Value {
    let mut v = json!(f);
    v["limit"] = json!(f.limit());
    v["over"] = json!(f.over());
    v
}

/// Prices side by side, and what a doc of the hub says there is to spend.
fn offers_data(o: &Offers, budget: Option<(&(f64, String), &str)>) -> Value {
    let mut v = json!(o);
    // A budget for something else (or per month) would not be of this size.
    let near = |b: f64| {
        let (low, high) = (o.prices[0].price, o.prices[o.prices.len() - 1].price);
        b >= low * 0.4 && b <= high * 2.5
    };
    let same = |unit: &str| unit.is_empty() || o.unit.is_empty() || unit == o.unit;
    if let Some(((limit, unit), path)) = budget.filter(|b| near(b.0.0) && same(&b.0.1)) {
        v["limit"] = json!(limit);
        if o.unit.is_empty() {
            v["unit"] = json!(unit);
        }
        v["limit_from"] = json!(path);
    }
    v
}

fn trend_data(t: &Trend) -> Value {
    let points: Vec<Value> = t
        .points
        .iter()
        .map(|(at, n)| json!({"at": at, "n": n}))
        .collect();
    let (first, last) = (&points[0], &points[points.len() - 1]);
    let change = last["n"].as_f64().unwrap_or(0.0) - first["n"].as_f64().unwrap_or(0.0);
    json!({"about": t.about, "unit": t.unit, "last": last["n"], "on": last["at"],
           "since": first["at"], "change": (change * 100.0).round() / 100.0, "points": points})
}

fn count_of(s: &States, tone: Tone) -> usize {
    s.states
        .iter()
        .filter(|s| s.tone == tone)
        .map(|s| s.count)
        .sum()
}

/// What the docs of the hub promise for these days, the soonest first. What
/// is past stays a few days: nobody said it was done.
fn promised(s: &Snapshot, files: &[Read]) -> Vec<(NaiveDate, Value)> {
    let today = date(s.now);
    let mut out: Vec<(NaiveDate, Value)> = Vec::new();
    for r in files.iter().filter(|r| r.member.kind == MemberKind::Doc) {
        for p in &r.insight.promises {
            let written = date(r.modified_ms);
            // Without a year: the first one after it was written.
            let on = match p.year {
                Some(y) => NaiveDate::from_ymd_opt(y, p.month, p.day),
                None => (written.year() - 1..=written.year() + 1)
                    .filter_map(|y| NaiveDate::from_ymd_opt(y, p.month, p.day))
                    .find(|d| (written - *d).num_days() < 30),
            };
            let Some(on) = on.filter(|d| (-3..=60).contains(&(*d - today).num_days())) else {
                continue;
            };
            // The same one whatever the year it is read for.
            let mark = format!("{} {}-{} {:?}", fold(&p.text), p.month, p.day, p.year);
            let id = format!("promise:{:x}", hash(&mark));
            if s.put_away.contains(&id) || out.iter().any(|(_, v)| v["id"] == id) {
                continue;
            }
            out.push((
                on,
                json!({"id": id, "title": p.text, "at_ms": noon(on), "day": on.to_string(), "all_day": true,
                       "event": false, "days": (on - today).num_days(), "path": r.member.target}),
            ));
        }
    }
    out.sort_by_key(|(on, _)| *on);
    out.truncate(4);
    out
}

/// Everything worth showing, the most useful first.
fn tiles_of(s: &Snapshot, files: &[Read]) -> Vec<Tile> {
    let now = s.now;
    let mut out: Vec<Tile> = Vec::new();
    let day = main_day(s);

    // ---- The threads that need the user, work, or have news
    let live: Vec<&Thread> = s
        .threads
        .iter()
        .filter(|t| match t.status {
            // One that went well has left its result here: that is what shows.
            "waiting" | "paused" | "working" => true,
            "failed" => t.unseen && now.saturating_sub(t.at_ms) < 3 * DAY,
            _ => false,
        })
        .collect();
    if !live.is_empty() {
        let any = |st: &str| live.iter().any(|t| t.status == st);
        let (score, why) = if any("waiting") {
            (1.0, "Waits for you")
        } else if any("paused") {
            (0.9, "Paused")
        } else if any("working") {
            (0.8, "Working now")
        } else {
            (0.72, "Didn't work out")
        };
        out.push(Tile {
            id: "threads".into(),
            block: block(BlockKind::Threads, None, BlockSize::Small),
            score,
            why: why.into(),
            data: json!({"threads": live.iter().map(|t| t.id).collect::<Vec<_>>()}),
        });
    }

    // ---- The date ahead, and what is late
    let late: Vec<&Day> = s
        .days
        .iter()
        .filter(|d| {
            !d.event
                && if d.all_day {
                    days_to(now, d.at_ms) < 0
                } else {
                    d.at_ms < now
                }
        })
        .collect();
    let mut promises = promised(s, files);
    if day.is_some() || !late.is_empty() || !promises.is_empty() {
        let days = promises.first().map(|(on, _)| (*on - date(now)).num_days());
        let left = day
            .map(|d| days_to(now, d.at_ms))
            .into_iter()
            .chain(days)
            .min();
        let score = match left {
            _ if !late.is_empty() => 0.95,
            Some(..=1) => 0.98,
            Some(..=7) => 0.9,
            Some(..=30) => 0.76,
            Some(..=120) => 0.66,
            _ => 0.45,
        };
        let shown = |d: &Day| {
            json!({"id": d.id, "title": d.title, "at_ms": d.at_ms, "all_day": d.all_day,
                   "event": d.event, "days": days_to(now, d.at_ms)})
        };
        let mut then: Vec<&Day> = s
            .days
            .iter()
            .filter(|d| Some(&d.id) != day.map(|m| &m.id))
            .filter(|d| late.iter().any(|l| l.id == d.id) || days_to(now, d.at_ms) >= 0)
            .collect();
        then.sort_by_key(|d| d.at_ms);
        // What the lists say is to be done by then, part by part.
        let mut marks: Vec<(NaiveDate, &str, usize, &str)> = files
            .iter()
            .filter_map(|r| Some((r.insight.steps.as_ref()?, r.member.target.as_str())))
            .flat_map(|(st, path)| st.leads.iter().map(move |l| (l, path)))
            .filter_map(|((lead, name, n), path)| {
                let by = due(date(day.filter(|d| d.is_the_day())?.at_ms), *lead)?;
                (by >= date(now)).then_some((by, name.as_str(), *n, path))
            })
            .collect();
        marks.sort_by_key(|m| m.0);
        let past = !promises.is_empty() && days < Some(0);
        // With no date of its own, the hub goes to the first thing promised.
        let big = day
            .map(shown)
            .or_else(|| (late.is_empty() && !promises.is_empty()).then(|| promises.remove(0).1));
        out.push(Tile {
            id: "next".into(),
            block: block(BlockKind::Next, None, BlockSize::Small),
            score,
            why: if late.is_empty() && !past {
                "Coming up"
            } else {
                "Late"
            }
            .into(),
            data: json!({"day": big, "late": late.len(),
                         "promises": promises.into_iter().map(|(_, p)| p).collect::<Vec<_>>(),
                         "marks": marks.iter().take(4).map(|(by, name, n, path)| json!({
                             "name": name, "left": n, "by_ms": noon(*by), "path": path})).collect::<Vec<_>>(),
                         "then": then.iter().take(5).map(|d| shown(d)).collect::<Vec<_>>()}),
        });
    }

    // ---- What the files say
    let mut plain: Vec<&Read> = Vec::new();
    let mut budgets = files
        .iter()
        .filter_map(|r| Some((r.insight.budget.as_ref()?, r.member.target.as_str())));
    // Two docs that give one: which is for this?
    let budget = budgets.next().filter(|_| budgets.next().is_none());
    for r in files {
        let of = |kind: BlockKind, size: BlockSize| block(kind, Some(r.member.clone()), size);
        let target = &r.member.target;
        let i = &r.insight;
        let changed = format!("Changed {}", ago(now, r.modified_ms));
        let mut said = false;
        if let Some(st) = &i.steps {
            let late = late_steps(st, day, now);
            if st.done < st.all {
                out.push(Tile {
                    id: format!("steps:{target}"),
                    block: of(
                        BlockKind::Steps,
                        if st.next.len() > 5 {
                            BlockSize::Tall
                        } else {
                            BlockSize::Small
                        },
                    ),
                    score: if late > 0 { 0.88 } else { 0.7 },
                    why: if late > 0 {
                        "Some of it is late"
                    } else {
                        "Next to do"
                    }
                    .into(),
                    data: steps_data(st, day, now),
                });
            }
            said = true;
        }
        if let Some(f) = &i.figures {
            out.push(Tile {
                id: format!("figures:{target}"),
                block: of(BlockKind::Figures, BlockSize::Small),
                score: if f.over().is_some() { 0.86 } else { 0.62 },
                why: if f.over().is_some() {
                    "Over budget".into()
                } else {
                    changed.clone()
                },
                data: figures_data(f),
            });
            said = true;
        }
        if let Some(st) = &i.states {
            let st = &st.on(date(s.now));
            let (late, waiting) = (count_of(st, Tone::Late), count_of(st, Tone::Waiting));
            out.push(Tile {
                id: format!("states:{target}"),
                block: of(BlockKind::States, BlockSize::Small),
                score: match (late, waiting) {
                    (1.., _) => 0.87,
                    (_, 1..) => 0.68,
                    _ => 0.5,
                },
                why: if late > 0 {
                    "Some of it is late".into()
                } else if waiting > 0 {
                    "Some answers are missing".into()
                } else {
                    changed.clone()
                },
                data: json!(st),
            });
            said = true;
        }
        if let Some(t) = &i.trend {
            out.push(Tile {
                id: format!("trend:{target}"),
                block: of(BlockKind::Trend, BlockSize::Small),
                score: 0.58,
                why: changed.clone(),
                data: trend_data(t),
            });
            said = true;
        }
        if let Some(o) = &i.offers {
            out.push(Tile {
                id: format!("offers:{target}"),
                block: of(BlockKind::Offers, BlockSize::Small),
                score: 0.64,
                why: "A choice to make".into(),
                data: offers_data(o, budget),
            });
            said = true;
        }
        if !said && !i.empty {
            plain.push(r);
        }
    }
    // A few to read here, the others in a list.
    let shown = if plain.len() <= 3 { plain.len() } else { 2 };
    let alone = out.is_empty() && plain.len() == 1;
    for r in &plain[..shown] {
        let target = &r.member.target;
        let doc = r.member.kind == MemberKind::Doc;
        let age = now.saturating_sub(r.modified_ms) as f64 / DAY as f64;
        let base = if doc { 0.42 } else { 0.36 };
        out.push(Tile {
            id: format!("{}:{target}", if doc { "doc" } else { "file" }),
            block: block(
                BlockKind::Member,
                Some(r.member.clone()),
                match (doc, alone) {
                    (true, _) if r.insight.short && r.insight.start.len() < 400 => BlockSize::Small,
                    (true, true) => BlockSize::Large,
                    (true, false) => BlockSize::Tall,
                    _ => BlockSize::Small,
                },
            ),
            score: base + 0.3 * (-age / 3.0).exp(),
            why: if r.dir {
                String::new()
            } else {
                format!("Changed {}", ago(now, r.modified_ms))
            },
            // What it says, for Hubio; the page reads the doc itself.
            data: if !r.insight.start.is_empty() {
                json!({"starts": r.insight.start, "whole": r.insight.short})
            } else {
                Value::Null
            },
        });
    }
    if plain.len() > shown {
        out.push(Tile {
            id: "files".into(),
            block: block(BlockKind::Resources, None, BlockSize::Small),
            score: 0.34,
            why: format!("{} more", plain.len() - shown),
            data: json!({"targets": plain[shown..].iter().map(|r| &r.member.target).collect::<Vec<_>>()}),
        });
    }

    // ---- Its apps' widgets, its pages
    for (app, matters) in &s.apps {
        out.push(Tile {
            id: format!("app:{app}"),
            block: block(
                BlockKind::Member,
                Some(HubMember {
                    kind: MemberKind::App,
                    target: app.clone(),
                }),
                BlockSize::Small,
            ),
            score: 0.4 + 0.5 * matters,
            why: String::new(),
            data: Value::Null,
        });
    }
    if s.pages > 0 {
        let fresh = now.saturating_sub(s.page_ms) < 2 * DAY;
        out.push(Tile {
            id: "web".into(),
            block: block(BlockKind::Web, None, BlockSize::Small),
            score: if fresh { 0.44 } else { 0.3 },
            why: format!("Last read {}", ago(now, s.page_ms)),
            data: Value::Null,
        });
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out
}

/// The families of tokens, in the order of the tiles' names.
fn names_of(tiles: &[Tile]) -> Names {
    let mut named: Vec<&Tile> = tiles.iter().collect();
    named.sort_by(|a, b| a.id.cmp(&b.id));
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut out = Names::new();
    for t in named {
        let Some(kind) = family(t.block.kind) else {
            continue;
        };
        let n = seen.entry(kind).or_insert(0);
        *n += 1;
        out.insert(
            if *n == 1 {
                kind.to_owned()
            } else {
                format!("{kind}{n}")
            },
            t.id.clone(),
        );
    }
    out
}

fn family(kind: BlockKind) -> Option<&'static str> {
    match kind {
        BlockKind::Steps => Some("steps"),
        BlockKind::Figures => Some("money"),
        BlockKind::States => Some("answers"),
        BlockKind::Trend => Some("trend"),
        _ => None,
    }
}

/// The figures of the hub that can be named. The first list, budget and
/// table give `steps.*`, `money.*`, `answers.*`; the next ones `steps2.*`…
fn tokens_of(s: &Snapshot, tiles: &[Tile], names: &Names) -> Tokens {
    let mut t = Tokens::new();
    let mut put = |k: String, n: f64| {
        t.insert(k, (format!("{n}"), n));
    };
    // Words that change too: who has not answered, what is to be done first.
    let mut words: Vec<(String, String)> = Vec::new();
    // The day the tile shows: the one of the hub, or what a doc says is due.
    let shown = (tiles.iter().find(|t| t.id == "next"))
        .and_then(|t| t.data["day"]["days"].as_f64())
        .filter(|d| *d >= 0.0);
    if let Some(d) = shown.or(main_day(s).map(|d| days_to(s.now, d.at_ms) as f64)) {
        put("days".into(), d);
    }
    let mut texts: Vec<(String, String, f64)> = Vec::new();
    for (of, id) in names {
        let Some(tile) = tiles.iter().find(|t| t.id == *id) else {
            continue;
        };
        let Some(kind) = family(tile.block.kind) else {
            continue;
        };
        let num = |k: &str| tile.data[k].as_f64();
        match kind {
            "steps" => {
                let (done, all) = (num("done").unwrap_or(0.0), num("all").unwrap_or(1.0));
                put(format!("{of}.done"), done);
                put(format!("{of}.all"), all);
                put(format!("{of}.left"), all - done);
                put(format!("{of}.late"), num("late").unwrap_or(0.0));
                // The pace to keep, once there are weeks to spread them on.
                if let Some(d) = main_day(s).filter(|d| d.is_the_day()) {
                    let days = days_to(s.now, d.at_ms);
                    if days >= 10 && all > done {
                        put(
                            format!("{of}.a_week"),
                            ((all - done) * 7.0 / days as f64).ceil(),
                        );
                    }
                }
                put(format!("{of}.share"), (done / all * 100.0).round() / 100.0);
                let next = tile.data["next"]
                    .as_array()
                    .and_then(|n| n.iter().find(|x| x["late"] == true).or(n.first()));
                if let Some(text) = next.and_then(|x| x["text"].as_str()) {
                    words.push((format!("{of}.next"), short(text, 60)));
                }
            }
            "money" => {
                let unit = tile.data["unit"].as_str().unwrap_or_default();
                let mut say = |k: &str, n: Option<f64>| {
                    if let Some(n) = n {
                        texts.push((format!("{of}.{k}"), money(n, unit), n));
                    }
                };
                let limit = num("limit");
                say("planned", num("planned"));
                say("spent", num("spent"));
                say("limit", limit);
                say("over", num("over"));
                if let (Some(l), Some(s)) = (limit, num("spent")) {
                    say("left", Some(l - s));
                    if l > 0.0 {
                        put(
                            format!("{of}.share"),
                            ((s / l).clamp(0.0, 1.0) * 100.0).round() / 100.0,
                        );
                    }
                }
            }
            "trend" => {
                let said = |n: f64| format!("{n}");
                let unit = tile.data["unit"].as_str().unwrap_or_default();
                for k in ["last", "change"] {
                    let n = num(k).unwrap_or(0.0);
                    let sign = if k == "change" && n > 0.0 { "+" } else { "" };
                    let text = format!("{sign}{} {unit}", said(n));
                    texts.push((format!("{of}.{k}"), text.trim().to_owned(), n));
                }
            }
            _ => {
                put(format!("{of}.all"), num("all").unwrap_or(0.0));
                let (late, waiting) = (late_names(&tile.data), waiting_names(&tile.data));
                if let Some(name) = late.first().or(waiting.first()) {
                    words.push((format!("{of}.first"), short(name, 40)));
                    if let Some(why) = said_of(&tile.data, name) {
                        words.push((format!("{of}.first_why"), short(why, 40)));
                    }
                }
                let unit = tile.data["unit"].as_str().unwrap_or_default();
                for tone in ["late", "waiting"] {
                    if let Some(n) = amount_of(&tile.data, tone) {
                        texts.push((format!("{of}.{tone}_amount"), money(n, unit), n));
                    }
                }
                for tone in ["good", "waiting", "late", "bad"] {
                    let n: u64 = tile.data["states"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|s| s["tone"] == tone)
                        .filter_map(|s| s["count"].as_u64())
                        .sum();
                    put(format!("{of}.{tone}"), n as f64);
                }
            }
        }
    }
    for (k, text, n) in texts {
        t.insert(k, (text, n));
    }
    for (k, text) in words {
        t.insert(k, (text, 0.0));
    }
    t
}

/// `text` with its tokens replaced; the first one unknown otherwise.
fn fill(text: &str, tokens: &Tokens) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            return Err(after.to_owned());
        };
        let name = after[..close].trim();
        let (said, _) = tokens.get(name).ok_or_else(|| name.to_owned())?;
        out.push_str(said);
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The same in everything a card says. A text that is only a token becomes
/// its number where a number goes (`progress`, `value` of a brick…), and
/// what one reads elsewhere.
fn fill_card(card: &Value, tokens: &Tokens) -> Result<Value, String> {
    const NUMBERS: &[&str] = &["progress", "to", "from", "fraction", "max", "min"];
    Ok(match card {
        Value::String(t) => json!(fill(t, tokens)?),
        Value::Array(a) => json!(
            a.iter()
                .map(|v| fill_card(v, tokens))
                .collect::<Result<Vec<_>, _>>()?
        ),
        Value::Object(o) => {
            // A brick: its `value` is a level, not a text.
            let brick = o.contains_key("type");
            let mut out = serde_json::Map::new();
            for (k, v) in o {
                let only = v
                    .as_str()
                    .and_then(|t| t.trim().strip_prefix('{')?.strip_suffix('}'))
                    .filter(|_| NUMBERS.contains(&k.as_str()) || (brick && k == "value"));
                let filled = match only {
                    Some(name) => {
                        json!(tokens.get(name.trim()).ok_or_else(|| name.to_owned())?.1)
                    }
                    None => fill_card(v, tokens)?,
                };
                out.insert(k.clone(), filled);
            }
            Value::Object(out)
        }
        v => v.clone(),
    })
}

/// The soonest thing a doc promises, in the data of the "next" tile.
fn first_promise(data: &Value) -> Option<&Value> {
    promises_in(data).next()
}

/// All of them: the big day may be one.
fn promises_in(data: &Value) -> impl Iterator<Item = &Value> {
    Some(&data["day"])
        .filter(|d| d["path"].is_string())
        .into_iter()
        .chain(data["promises"].as_array().into_iter().flatten())
}

/// Does a card speak of what is promised? Half of the words that say
/// something are in it.
fn card_about(card: &Value, title: &str) -> bool {
    fn texts(v: &Value, out: &mut String) {
        match v {
            Value::Object(o) => {
                for key in ["title", "subtitle", "value", "label", "text"] {
                    if let Some(t) = o.get(key).and_then(Value::as_str) {
                        out.push_str(t);
                        out.push(' ');
                    }
                }
                o.values().for_each(|v| texts(v, out));
            }
            Value::Array(a) => a.iter().for_each(|v| texts(v, out)),
            _ => {}
        }
    }
    let mut said = String::new();
    texts(card, &mut said);
    let words = |t: &str| -> Vec<String> {
        fold(t)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= 4)
            .map(str::to_owned)
            .collect()
    };
    let (said, title) = (words(&said), words(title));
    let found = title.iter().filter(|w| said.contains(w)).count();
    found > 0 && found * 2 >= title.len()
}

/// What there is to know, when Hubio has not said it itself: facts only.
fn glance(s: &Snapshot, tiles: &[Tile]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut say = |text: String, tone: &str, tile: &str| {
        out.push(json!({"text": text, "tone": tone, "tile": tile}));
    };
    if let Some(d) = main_day(s).filter(|d| d.event) {
        let text = match days_to(s.now, d.at_ms) {
            0 => "It's today".into(),
            1 => "It's tomorrow".into(),
            n => format!("{n} days to go"),
        };
        say(
            text,
            if days_to(s.now, d.at_ms) <= 7 {
                "soon"
            } else {
                "plain"
            },
            "next",
        );
    }
    let many = |n: u64, one: &str, more: &str| format!("{n} {}", if n == 1 { one } else { more });
    for t in tiles {
        match t.block.kind {
            BlockKind::Next => {
                if let Some(n @ 1..) = t.data["late"].as_u64() {
                    say(many(n, "thing late", "things late"), "bad", &t.id);
                }
                if let Some(p) = first_promise(&t.data).filter(|p| p["days"].as_i64() <= Some(7)) {
                    let what = short(p["title"].as_str().unwrap_or_default(), 48);
                    let by = match p["days"].as_i64().unwrap_or(0) {
                        n @ ..0 => {
                            let when = match n {
                                -1 => "yesterday".to_owned(),
                                n => format!("{} days ago", -n),
                            };
                            say(format!("“{what}” was due {when}"), "bad", &t.id);
                            continue;
                        }
                        0 => "Due today".to_owned(),
                        1 => "Due tomorrow".into(),
                        n => format!("Due in {n} days"),
                    };
                    say(format!("{by}: {what}"), "soon", &t.id);
                }
            }
            BlockKind::Steps => {
                let late = t.data["late"].as_u64().unwrap_or(0);
                if late > 0 {
                    say(many(late, "step late", "steps late"), "bad", &t.id);
                } else {
                    let left =
                        t.data["all"].as_u64().unwrap_or(0) - t.data["done"].as_u64().unwrap_or(0);
                    say(many(left, "step to go", "steps to go"), "plain", &t.id);
                }
            }
            BlockKind::Figures => {
                let unit = t.data["unit"].as_str().unwrap_or_default();
                if let Some(over) = t.data["over"].as_f64() {
                    say(format!("{} over budget", money(over, unit)), "bad", &t.id);
                } else if let (Some(l), Some(sp)) =
                    (t.data["limit"].as_f64(), t.data["spent"].as_f64())
                    && sp > 0.0
                {
                    say(format!("{} left", money(l - sp, unit)), "plain", &t.id);
                }
            }
            BlockKind::States => {
                let count = |tone: &str| -> u64 {
                    t.data["states"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|s| s["tone"] == tone)
                        .filter_map(|s| s["count"].as_u64())
                        .sum()
                };
                let (late, waiting) = (count("late"), count("waiting"));
                if late > 0 {
                    let unit = t.data["unit"].as_str().unwrap_or_default();
                    let what = amount_of(&t.data, "late")
                        .map_or_else(|| late.to_string(), |n| money(n, unit));
                    say(format!("{what} late"), "bad", &t.id);
                } else if waiting > 0 {
                    let all = t.data["all"].as_u64().unwrap_or(0);
                    say(format!("{waiting} of {all} still open"), "plain", &t.id);
                }
            }
            BlockKind::Offers => {
                let prices = t.data["prices"].as_array().map_or(&[][..], Vec::as_slice);
                if let Some(limit) = t.data["limit"].as_f64() {
                    let fit = prices.iter().filter(|o| o["price"].as_f64() <= Some(limit));
                    let (fit, all) = (fit.count(), prices.len());
                    say(format!("{fit} of {all} within budget"), "plain", &t.id);
                } else {
                    say(format!("{} to choose from", prices.len()), "plain", &t.id);
                }
            }
            _ => {}
        }
    }
    out.truncate(4);
    out
}

/// A hub in one look, and how pressing it is.
fn look(s: &Snapshot, hidden: &[String]) -> (f64, Value) {
    let files = read_files(s);
    let mut tiles = tiles_of(s, &files);
    tiles.retain(|t| !hidden.contains(&t.id));
    let score = |t: &Tile| match t.block.kind {
        // The Home has the threads already.
        BlockKind::Threads | BlockKind::Member | BlockKind::Resources | BlockKind::Web => 0.0,
        _ => t.score,
    };
    // What was promised for these days goes before a step with no day.
    let promise = tiles.iter().find_map(|t| {
        let p = first_promise(&t.data).filter(|p| p["days"].as_i64() <= Some(7))?;
        Some(
            json!({"text": p["title"], "path": p["path"], "late": p["days"].as_i64() < Some(0),
                    "by_ms": p["at_ms"]}),
        )
    });
    let first = tiles.iter().find_map(|t| {
        if t.block.kind != BlockKind::Steps {
            return None;
        }
        let next = t.data["next"].as_array()?.first()?;
        let mut v = json!({"text": next["text"], "path": t.block.member.as_ref()?.target});
        v["late"] = json!(next["late"] == true);
        v["by_ms"] = next["by_ms"].clone();
        Some(v)
    });
    let owed = tiles.iter().find_map(|t| {
        let late = late_names(&t.data);
        (t.block.kind == BlockKind::States && !late.is_empty()).then(|| {
            let unit = t.data["unit"].as_str().unwrap_or_default();
            let sum = amount_of(&t.data, "late").map(|n| money(n, unit));
            let table = title_of(t);
            let of = match sum {
                Some(sum) => format!("{table}, {sum} in all"),
                None => table,
            };
            json!({"text": late.join(", "), "late": true, "of": of,
                   "path": t.block.member.as_ref().map(|m| &m.target)})
        })
    });
    let first = match first {
        Some(step) if step["late"] == true => Some(step),
        step => owed.or(promise).or(step),
    };
    let call = tiles
        .iter()
        .filter(|t| t.block.kind == BlockKind::States)
        .flat_map(|t| unanswered(&t.data))
        .take(3)
        .collect::<Vec<_>>();
    let day = main_day(s).map(|d| {
        json!({"title": d.title, "days": days_to(s.now, d.at_ms), "at_ms": d.at_ms, "event": d.event})
    });
    let share = tiles
        .iter()
        .find(|t| t.block.kind == BlockKind::Steps)
        .map(|t| json!({"done": t.data["done"], "all": t.data["all"]}));
    let open = first
        .as_ref()
        .and_then(|f| f["text"].as_str())
        .or(call.first().copied());
    let v = json!({
        "key": open.map(|w| format!("{:x}", hash(w))),
        "hub": s.hub.id, "name": s.hub.name, "day": day, "steps": share, "first": first,
        "call": call,
        // The days have their own place.
        "glance": glance(s, &tiles).into_iter().filter(|g| g["tile"] != "next" || g["tone"] == "bad").collect::<Vec<_>>(),
    });
    let most = tiles.iter().map(score).fold(0.0, f64::max);
    // What is late goes before what comes.
    let late = v["first"]["late"] == true;
    (if late { 1.0 + most } else { most }, v)
}

/// What the hub looks like: when it changes, Hubio has something to say.
fn signature(s: &Snapshot, tiles: &[Tile]) -> u64 {
    let mut said = date(s.now).to_string();
    let mut parts: Vec<String> = tiles
        .iter()
        .map(|t| {
            let d = &t.data;
            match t.block.kind {
                BlockKind::Next => format!(
                    "{} {} {}",
                    d["day"]["id"], d["late"], d["promises"][0]["id"]
                ),
                BlockKind::Steps => {
                    format!(
                        "{} {} {} {} {}",
                        t.id, d["all"], d["done"], d["late"], d["next"][0]["text"]
                    )
                }
                BlockKind::States => format!(
                    "{} {} {:?} {:?}",
                    t.id,
                    d["all"],
                    late_names(d),
                    waiting_names(d)
                ),
                BlockKind::Figures => {
                    format!("{} {} {} {}", t.id, d["planned"], d["spent"], d["cap"])
                }
                BlockKind::Trend => format!("{} {} {}", t.id, d["on"], d["last"]),
                BlockKind::Offers => format!("{} {} {}", t.id, d["prices"], d["limit"]),
                BlockKind::Threads => s
                    .threads
                    .iter()
                    .map(|t| format!("{}{}", t.id, t.status))
                    .collect(),
                BlockKind::Member => format!("{} {}", t.id, d["starts"]),
                _ => t.id.clone(),
            }
        })
        .collect();
    parts.sort();
    for p in parts {
        said.push('\n');
        said.push_str(&p);
    }
    said.push_str(&s.hub.name);
    said.push_str(&s.hub.description);
    // FNV-1a: small, and the same after a restart.
    hash(&said)
}

fn hash(said: &str) -> u64 {
    said.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A tile Hubio may move but not leave out: what waits for the user, is late
/// or over, and the day the hub goes to once it is close.
fn stays(t: &Tile) -> bool {
    let close = t.data["day"]["days"]
        .as_i64()
        .is_some_and(|d| (0..=45).contains(&d));
    t.score >= 0.86 || (t.id == "next" && close)
}

/// What is open in the hub: each step to do, each person who has to answer,
/// each budget gone over. With `first`, only what a brief would start with.
fn subjects(tiles: &[Tile], first: bool) -> Vec<u64> {
    let mut out = Vec::new();
    for t in tiles {
        let texts: Vec<&str> = match t.block.kind {
            BlockKind::Steps => t.data["next"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x["text"].as_str())
                .collect(),
            BlockKind::States => {
                let mut open = late_names(&t.data);
                open.extend(waiting_names(&t.data));
                open
            }
            // The day first: a promise put in the agenda is still the same
            // thing to do.
            BlockKind::Next => {
                let mut said: Vec<&str> = t.data["day"]["title"].as_str().into_iter().collect();
                let promise = first_promise(&t.data).and_then(|p| p["title"].as_str());
                said.extend(promise.filter(|p| Some(p) != said.first()));
                said
            }
            BlockKind::Figures if !t.data["over"].is_null() => vec!["over"],
            _ => continue,
        };
        let few = if first { 1 } else { texts.len() };
        out.extend(
            texts
                .iter()
                .take(few)
                .map(|x| hash(&format!("{} {x}", t.id))),
        );
    }
    out
}

/// Tokens that say words, not figures.
fn is_words(token: &str) -> bool {
    token.ends_with(".next") || token.ends_with(".first")
}

/// The token a widget shows in big, when that is all it shows there.
fn hero(card: &Value) -> Option<String> {
    fn biggest<'a>(v: &'a Value, best: &mut (f64, &'a str)) {
        if let (Some("text"), Some(text)) = (v["type"].as_str(), v["text"].as_str()) {
            let size = v["size"].as_f64().unwrap_or(15.0);
            if size > best.0 {
                *best = (size, text);
            }
        }
        for c in v["children"].as_array().into_iter().flatten() {
            biggest(c, best);
        }
    }
    let mut best = (0.0, card["value"].as_str().unwrap_or_default());
    biggest(&card["view"], &mut best);
    // "{days}", or "{days} days".
    let (token, unit) = best.1.trim().strip_prefix('{')?.split_once('}')?;
    let bare = unit.chars().count() <= 8 && unit.chars().all(|c| c.is_alphabetic() || c == ' ');
    (bare && !token.contains('{')).then(|| token.trim().to_owned())
}

/// "22 days" written as such is wrong tomorrow: the token takes its place.
fn live_days(text: &str, tokens: &Tokens) -> String {
    let Some((n, _)) = tokens.get("days") else {
        return text.to_owned();
    };
    let mut out = text.to_owned();
    for unit in [" days", " jours", " day", " jour"] {
        let said = format!("{n}{unit}");
        let mut from = 0;
        while let Some(at) = out[from..].find(&said).map(|at| from + at) {
            let alone = !out[..at].ends_with(|c: char| c.is_alphanumeric() || ".,-".contains(c))
                && !out[at + said.len()..].starts_with(char::is_alphanumeric);
            // "15 days ago" is another day.
            let past = out[at + said.len()..].trim_start().starts_with("ago");
            let live = format!("{{days}}{unit}");
            from = at
                + if alone && !past {
                    out.replace_range(at..at + said.len(), &live);
                    live.len()
                } else {
                    said.len()
                };
        }
    }
    out
}

fn live_card(card: &mut Value, tokens: &Tokens) {
    match card {
        Value::String(t) => *t = live_days(t, tokens),
        Value::Array(a) => a.iter_mut().for_each(|v| live_card(v, tokens)),
        Value::Object(o) => o.values_mut().for_each(|v| live_card(v, tokens)),
        _ => {}
    }
}

/// A gauge whose level is written by hand measures nothing.
fn made_up_level(card: &Value) -> bool {
    match card {
        Value::Array(a) => a.iter().any(made_up_level),
        Value::Object(o) => {
            let gauge = matches!(o.get("type").and_then(Value::as_str), Some("bar" | "ring"));
            let level = |v: &Value| v.as_f64().is_some_and(|n| n > 0.0 && n < 1.0);
            (gauge && o.get("value").is_some_and(level)) || o.values().any(made_up_level)
        }
        _ => false,
    }
}

/// The words of a widget's view, and whether it has a picture.
fn said_in(card: &Value) -> (String, bool) {
    fn walk(v: &Value, said: &mut String, picture: &mut bool) {
        match v {
            Value::Object(o) => {
                *picture |= matches!(
                    o.get("type").and_then(Value::as_str),
                    Some("art" | "drawing" | "chart" | "ring" | "bar" | "dots" | "path" | "image")
                ) || (o.get("type").is_some_and(|t| t == "icon")
                    && o.get("size").and_then(Value::as_f64) >= Some(56.0));
                for k in ["title", "subtitle", "value", "label", "text"] {
                    if let Some(t) = o.get(k).and_then(Value::as_str) {
                        said.push_str(t);
                        said.push(' ');
                    }
                }
                o.values().for_each(|v| walk(v, said, picture));
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, said, picture)),
            _ => {}
        }
    }
    let (mut said, mut picture) = (String::new(), false);
    walk(&card["view"], &mut said, &mut picture);
    (said, picture)
}

/// Why a widget is not worth its place: it says only what the title of the
/// page says, or leaves a wide place empty.
fn says_little(card: &Value, hub: &str, size: BlockSize) -> Option<&'static str> {
    if !card["view"].is_object() {
        return None;
    }
    let (said, picture) = said_in(card);
    let words = |t: &str| -> Vec<String> {
        fold(t)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() > 3 && !w.chars().all(|c| c.is_ascii_digit()))
            .map(str::to_owned)
            .collect()
    };
    let known = words(hub);
    let new = words(&said);
    if !said.contains('{') && !new.is_empty() && new.iter().all(|w| known.contains(w)) {
        return Some(
            "it only repeats the name and the description of the hub, which are at the top of \
             the page. Show instead the one fact of a doc or a list that counts for the next \
             days, with a picture of it",
        );
    }
    (!picture && size != BlockSize::Small).then_some(
        "words alone leave a wide widget empty: put a picture in it (a big `icon`, `drawing`, `art`, \
         `ring`), or make it small",
    )
}

/// Whether a tile already shows this figure in big.
fn in_a_tile(token: &str) -> bool {
    let of = token.split_once('.').map_or(token, |(_, k)| k);
    matches!(
        of,
        "days"
            | "next"
            | "left"
            | "over"
            | "late"
            | "late_amount"
            | "waiting"
            | "waiting_amount"
            | "planned"
            | "limit"
            | "share"
            | "last"
            | "change"
    )
}

/// At most `n` characters, cut at a word.
fn short(text: &str, n: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= n {
        return text.to_owned();
    }
    let cut: String = text.chars().take(n).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(a, _)| a);
    format!("{}…", cut.trim_end_matches([',', ' ', '(']))
}

/// A widget names someone by the token that stands for them: once they have
/// answered, it names the next one.
fn name_by_token(card: &mut Value, tokens: &Tokens) {
    match card {
        Value::String(t) => {
            for (k, (said, _)) in tokens.iter().filter(|(k, _)| is_words(k)) {
                if said.chars().count() > 3 && t.contains(said.as_str()) {
                    *t = t.replace(said.as_str(), &format!("{{{k}}}"));
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|v| name_by_token(v, tokens)),
        Value::Object(o) => o.values_mut().for_each(|v| name_by_token(v, tokens)),
        _ => {}
    }
}

fn waiting_names(states: &Value) -> Vec<&str> {
    names_that(states, "waiting")
}

/// Those who were asked and have not answered. What is only under way (an
/// invoice sent, a task started) is not one.
fn unanswered(states: &Value) -> Vec<&str> {
    let says = |v: &Value| {
        let said = fold(v.as_str().unwrap_or_default());
        ["rsvp", "repon", "respon", "repl", "answer", "confirm"]
            .iter()
            .any(|w| said.contains(w))
    };
    let asked = says(&states["about"]);
    states["states"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["tone"] == "waiting" && (asked || says(&s["name"])))
        .flat_map(|s| s["who"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect()
}

/// What the table says of this one, in its own words: "No reply", "Late".
fn said_of<'a>(states: &'a Value, name: &str) -> Option<&'a str> {
    (states["states"].as_array()?.iter()).find(|s| {
        s["who"]
            .as_array()
            .is_some_and(|w| w.iter().any(|w| w == name))
    })?["name"]
        .as_str()
}

/// Who or what is late: an invoice past its day, a task that is blocked.
fn late_names(states: &Value) -> Vec<&str> {
    names_that(states, "late")
}

/// What the lines in this state add up to, when the table has amounts.
fn amount_of(states: &Value, tone: &str) -> Option<f64> {
    // All of them, or nothing: a part of the sum would be taken for it.
    let sums: Option<Vec<f64>> = states["states"]
        .as_array()?
        .iter()
        .filter(|s| s["tone"] == tone)
        .map(|s| s["amount"].as_f64())
        .collect();
    let sum = sums?.iter().sum::<f64>();
    (sum > 0.0).then_some(sum)
}

fn names_that<'a>(states: &'a Value, tone: &str) -> Vec<&'a str> {
    states["states"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|x| x["tone"] == tone)
        .flat_map(|x| x["who"].as_array().into_iter().flatten())
        .filter_map(|x| x.as_str())
        .collect()
}

/// The size asked for, unless there is too little to fill it.
fn fitting(t: &Tile, size: BlockSize) -> BlockSize {
    let little = match t.block.kind {
        BlockKind::Steps => t.data["next"].as_array().is_none_or(|n| n.len() <= 5),
        BlockKind::States => t.data["states"].as_array().is_none_or(|n| n.len() <= 3),
        BlockKind::Member => {
            t.data["starts"].as_str().is_some_and(|s| {
                // A few lines of a table, or a few of a doc.
                let table = s.starts_with('|') && s.lines().count() <= 6;
                table || (t.data["whole"] == true && s.len() < 400)
            })
        }
        _ => false,
    };
    match size {
        BlockSize::Tall if little => BlockSize::Small,
        BlockSize::Large if little => BlockSize::Wide,
        size => size,
    }
}

/// The size of a widget of Hubio's: never a tall one, and wide when its view
/// goes from left to right.
fn card_size(card: &Value, size: BlockSize) -> BlockSize {
    let across = card["view"]["dir"] == "h";
    match size {
        BlockSize::Large => size,
        _ if across => BlockSize::Wide,
        BlockSize::Wide => size,
        _ => BlockSize::Small,
    }
}

/// Hubio's order first, then what appeared since; without it, by score.
fn compose(tiles: Vec<Tile>, board: &Board, tokens: &Tokens) -> Vec<Tile> {
    let c = &board.now;
    let mut left: Vec<Tile> = tiles
        .into_iter()
        .filter(|t| !board.hidden.contains(&t.id))
        // Left out by Hubio, unless it became pressing since.
        .filter(|t| stays(t) || !c.left_out.contains(&t.id))
        .collect();
    let mut out: Vec<Tile> = Vec::new();
    // What waits for the user is never below.
    if let Some(i) = left
        .iter()
        .position(|t| t.id == "threads" && t.score >= 1.0)
    {
        out.push(left.remove(i));
    }
    let promised: Vec<&str> = left
        .iter()
        .filter(|t| t.id == "next")
        .flat_map(|t| promises_in(&t.data))
        .filter_map(|p| p["id"].as_str())
        .collect();
    let mut cards = Vec::new();
    for (id, card) in &c.cards {
        if !card.about.iter().all(|p| promised.contains(&p.as_str())) {
            continue;
        }
        // A figure it was made of is gone: so is the card.
        if let Ok(filled) = fill_card(&card.card, tokens)
            && let Ok(shown) = crate::user_widgets::parse_card(&filled)
            && !board.hidden.contains(&format!("card:{id}"))
        {
            cards.push(Tile {
                id: format!("card:{id}"),
                block: HubBlock {
                    kind: BlockKind::Card,
                    member: None,
                    card: Some(id.clone()),
                    size: card_size(&card.card, card.size),
                },
                score: 0.8,
                why: format!(
                    "Made by {} for this hub",
                    card.by.as_deref().unwrap_or("Hubio")
                ),
                data: json!({"name": card.name, "card": shown, "by": card.by}),
            });
        }
    }
    out.append(&mut cards);
    // Pressing, though Hubio did not take it: before the rest.
    while let Some(i) = left
        .iter()
        .position(|t| stays(t) && c.left_out.contains(&t.id))
    {
        out.push(left.remove(i));
    }
    for (id, size) in &c.order {
        if let Some(i) = left.iter().position(|t| t.id == *id) {
            let mut t = left.remove(i);
            t.block.size = fitting(&t, *size);
            out.push(t);
        }
    }
    out.extend(left);
    out.truncate(MAX_TILES);
    once(&mut out);
    out
}

/// A step with its day ("Send it before 31 December") is in its list, with a
/// box to tick: the tile of the days doesn't repeat it.
fn once(tiles: &mut [Tile]) {
    let steps: Vec<(String, String)> = tiles
        .iter()
        .filter(|t| t.block.kind == BlockKind::Steps)
        .flat_map(|t| {
            let of = t.block.member.as_ref().map(|m| m.target.clone());
            let next = t.data["next"].as_array().into_iter().flatten();
            // What the small tile has room for.
            next.take(3).filter_map(move |x| {
                let text = x["text"].as_str()?;
                Some((of.clone()?, fold(text)))
            })
        })
        .collect();
    let Some(next) = tiles.iter_mut().find(|t| t.id == "next") else {
        return;
    };
    if let Some(promises) = next.data["promises"].as_array_mut() {
        promises.retain(|p| {
            let title = fold(p["title"].as_str().unwrap_or_default());
            !steps
                .iter()
                .any(|(of, text)| p["path"] == **of && text.starts_with(&title))
        });
    }
}

/// The tiles of an overview the user arranged: theirs, with what each has to
/// show, and whether that is nothing.
fn arranged(blocks: &[HubBlock], tiles: &[Tile], all: Vec<Tile>) -> Vec<Tile> {
    blocks
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let found = tiles.iter().chain(&all).find(|t| {
                t.block.kind == b.kind && t.block.member == b.member && t.block.card == b.card
            });
            // A preview the core made something better of is still a preview.
            let plain = b.kind == BlockKind::Member
                || (b.kind == BlockKind::Agenda && tiles.iter().any(|t| t.id == "next"))
                || matches!(b.kind, BlockKind::Resources | BlockKind::Apps);
            Tile {
                id: found.map_or_else(|| format!("own:{i}"), |t| t.id.clone()),
                block: b.clone(),
                score: found.map_or(if plain { 0.4 } else { 0.0 }, |t| t.score),
                why: found.map(|t| t.why.clone()).unwrap_or_default(),
                data: match b.kind {
                    // The whole list, not only what the tile left aside.
                    BlockKind::Resources | BlockKind::Threads => Value::Null,
                    _ => found.map(|t| t.data.clone()).unwrap_or_default(),
                },
            }
        })
        .collect()
}

/// How things stand with Hubio, for [`view`].
struct Standing {
    off: bool,
    working: bool,
    tells: bool,
    rests: bool,
}

fn view(s: &Snapshot, board: &Board, now: &Standing) -> (Value, u64, bool) {
    let files = read_files(s);
    let all = tiles_of(s, &files);
    let visible: Vec<Tile> = all
        .iter()
        .filter(|t| !board.hidden.contains(&t.id))
        .cloned()
        .collect();
    let tokens = tokens_of(s, &visible, &board.now.bound);
    let signature = signature(s, &all);
    let glance = glance(s, &all);
    let own = s.hub.blocks.as_ref().filter(|b| !b.is_empty());
    let composed = compose(all.clone(), board, &tokens);
    let hidden: Vec<Value> = all
        .iter()
        .filter(|t| board.hidden.contains(&t.id))
        .map(|t| json!({"id": t.id, "name": title_of(t)}))
        .collect();
    let by_hubio = board.now != Composition::default();
    let shown = match own {
        Some(blocks) => arranged(blocks, &all, composed),
        None => composed,
    };
    let open = subjects(&all, false);
    let stale = (board.now.brief.as_ref()).is_some_and(|b| {
        b.about.iter().any(|a| !open.contains(a))
            || std::iter::once(&b.headline)
                .chain(&b.points)
                .any(|l| fill(l, &tokens).is_err())
    });
    let brief = board.now.brief.as_ref().filter(|_| !stale).and_then(|b| {
        // Yesterday's words are not today's.
        let fresh = days_to(b.at_ms, s.now) == 0;
        let headline = fill(&b.headline, &tokens).ok()?;
        let points: Vec<String> = b
            .points
            .iter()
            .filter_map(|p| fill(p, &tokens).ok())
            .collect();
        fresh.then(|| json!({"headline": headline, "points": points, "at_ms": b.at_ms, "by": b.by}))
    });
    let v = json!({
        "hub": s.hub.id,
        "mode": if own.is_some() { "you" } else if by_hubio { "hubio" } else { "auto" },
        "off": now.off,
        "working": now.working,
        "rests": now.rests,
        // There is more to say than the names: the user may let Hubio.
        "names_only": !now.tells && !now.off && all.iter().any(|t| t.block.member.is_some()),
        "reads": board.tells,
        "undo": board.before.is_some(),
        "brief": brief,
        "glance": glance,
        "tiles": shown.iter().map(|t| json!({
            "id": t.id, "block": t.block, "why": t.why, "data": t.data,
            "empty": t.score <= 0.0,
        })).collect::<Vec<_>>(),
        "hidden": hidden,
    });
    (v, signature, stale)
}

/// What a tile is called, for the user and for Hubio.
fn title_of(t: &Tile) -> String {
    if let Some(m) = &t.block.member {
        return name_of(&m.target).to_owned();
    }
    match t.block.kind {
        BlockKind::Next => "Coming up",
        BlockKind::Threads => "Threads",
        BlockKind::Web => "Web pages",
        BlockKind::Resources => "Files",
        _ => t.data["name"].as_str().unwrap_or("Tile"),
    }
    .to_owned()
}

impl Core {
    pub(crate) fn load_boards(&mut self, dir: &Path) {
        let path = dir.join(STATE_FILE);
        self.boards = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        self.boards.path = Some(path);
    }

    fn save_boards(&self) -> anyhow::Result<()> {
        if let Some(path) = &self.boards.path {
            crate::files::write_atomic(path, &serde_json::to_vec_pretty(&self.boards)?)?;
        }
        Ok(())
    }

    /// A hub that goes away takes its overview with it.
    pub(crate) fn drop_board(&mut self, hub: &str) {
        if self.boards.hubs.remove(hub).is_some() {
            let _ = self.save_boards();
        }
    }

    fn board_snapshot(&self, id: &str, now: u64) -> anyhow::Result<Snapshot> {
        let hub = self.hub(id)?.clone();
        let days = self
            .agenda
            .items
            .iter()
            .filter(|i| i.done_ms.is_none() && i.kind != Kind::Routine && !i.timer)
            .filter_map(|i| {
                let about = speaks_of(&hub.name, &i.title);
                let here = i.hub.as_deref() == Some(id) || (i.hub.is_none() && about);
                Some(Day {
                    id: i.id.clone(),
                    title: i.title.clone(),
                    at_ms: i.at_ms.filter(|_| here)?,
                    all_day: i.all_day,
                    event: i.kind == Kind::Event,
                    about,
                    private: !i.labels.is_empty(),
                })
            })
            .collect();
        let threads = self
            .tasks
            .values()
            .filter(|t| t.hub.as_deref() == Some(id) && t.follows.is_none())
            .filter(|t| self.is_thread(t))
            .map(|t| {
                let turns = self.thread_turns(t.id);
                let last = turns.iter().map(|x| x.last).max().unwrap_or(t.last);
                Thread {
                    id: t.id,
                    status: self.thread_status(self.current_turn(t.id).unwrap_or(t)),
                    at_ms: turns.iter().map(|x| x.last_ts_ms()).max().unwrap_or(0),
                    unseen: t.seen.is_none_or(|s| s < last),
                }
            })
            .collect();
        let pages: Vec<u64> = self
            .web_pages
            .open
            .iter()
            .filter(|p| p.hub == id && now.saturating_sub(p.used_ms) < 14 * DAY)
            .map(|p| p.used_ms)
            .collect();
        let apps = hub
            .members
            .iter()
            .filter(|m| m.kind == MemberKind::App)
            .filter_map(|m| {
                let app: ComponentId = m.target.parse().ok()?;
                self.components.get(&app)?.preview.as_ref()?;
                let card = &self.app_previews.0.get(&app)?.card;
                (card.error.is_none() && card.expires_ms.is_none_or(|t| t > now)).then(|| {
                    let kind = format!("widget:{app}");
                    (
                        m.target.clone(),
                        self.widget_relevance(&kind, now).unwrap_or(0.0),
                    )
                })
            })
            .collect();
        let put_away = self
            .boards
            .hubs
            .get(&hub.id)
            .into_iter()
            .flat_map(|b| b.away.keys().cloned())
            .collect();
        Ok(Snapshot {
            now,
            hub,
            days,
            threads,
            pages: pages.len(),
            page_ms: pages.into_iter().max().unwrap_or(0),
            apps,
            put_away,
            ctx: self.broker.ctx.clone(),
        })
    }

    fn board_working(&self, board: &Board) -> bool {
        board
            .task
            .and_then(|t| self.tasks.get(&t))
            .is_some_and(|t| !t.state.is_terminal())
    }

    /// `hub_board`: the overview of a hub, composed. The files are read
    /// without the lock.
    pub fn hub_board(&self, id: &str) -> anyhow::Result<Step> {
        let snapshot = self.board_snapshot(id, now_ms())?;
        let board = self.boards.hubs.get(id).cloned().unwrap_or_default();
        let standing = Standing {
            off: self.boards.off,
            working: self.board_working(&board) || board.requested,
            tells: self.board_tells(&board),
            rests: self.rests(now_ms()),
        };
        let id = id.to_owned();
        Ok(Step::Work(Work::new(move || {
            let (v, signature, stale) = view(&snapshot, &board, &standing);
            Box::new(move |core| {
                core.board_seen(&id, signature, stale);
                Response::ok(v)
            })
        })))
    }

    /// `hub_glances`: the hubs in one look, for the Home.
    pub(crate) fn hub_glances(&self) -> anyhow::Result<Step> {
        let now = now_ms();
        let mut hubs: Vec<&Hub> = self.hubs.hubs.values().filter(|h| !h.archived).collect();
        hubs.sort_by_key(|h| std::cmp::Reverse(h.updated_ms));
        let snapshots = hubs
            .into_iter()
            .take(MAX_GLANCES)
            .map(|h| {
                let hidden = self.boards.hubs.get(&h.id).map(|b| b.hidden.clone());
                Ok((self.board_snapshot(&h.id, now)?, hidden.unwrap_or_default()))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        Ok(Step::Work(Work::new(move || {
            let mut all: Vec<(f64, Value)> = snapshots
                .iter()
                .map(|(s, hidden)| look(s, hidden))
                .collect();
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            let list: Vec<Value> = all.into_iter().map(|(_, v)| v).collect();
            Box::new(move |core| {
                core.boards.glances = list
                    .iter()
                    .filter_map(|v| Some((v["hub"].as_str()?.to_owned(), v.clone())))
                    .collect();
                let points = core.home.brief.iter().flat_map(|b| &b.points);
                let done = points
                    .filter_map(|p| Some((p.hub.as_deref()?, p.first.clone())))
                    .any(|(hub, first)| first.is_some() && first != core.hub_first(hub));
                // Said once: the brief is off the page until it is written again.
                let said = core.home.brief.as_ref().map(|b| b.updated_ms);
                if done && core.boards.home_told != said {
                    core.boards.home_told = said;
                    core.home_note_event("what the brief said to do first is done");
                }
                Response::ok(json!({"hubs": list}))
            })
        })))
    }

    /// What the Home's pass may know of a hub beyond its name: nothing
    /// unless the user lets Hubio read it.
    pub(crate) fn hub_glance_told(&self, id: &str) -> Option<Value> {
        let board = self.boards.hubs.get(id).cloned().unwrap_or_default();
        // One yes covers every hub that may be told: not one kept on this
        // machine, since the pass may go to the cloud for the others.
        if !self.board_tells(&board) || self.kept_hubs().iter().any(|k| k.is(id)) {
            return None;
        }
        let hub = self.hub(id).ok()?;
        // One file from outside is enough to say nothing of what they say.
        let outside = hub
            .members
            .iter()
            .map(|m| m.target.as_str())
            .chain(hub.docs.iter().map(|d| d.path.as_str()))
            .any(|p| p.starts_with('~') && self.labels.of_path(p).untrusted);
        if outside {
            return None;
        }
        let g = self.boards.glances.get(id)?;
        let says: Vec<&str> = (g["glance"].as_array()?.iter())
            .filter_map(|x| x["text"].as_str())
            .collect();
        Some(
            json!({"says": says, "first_to_do": g["first"]["text"], "late": g["first"]["late"],
                    "days_left": g["day"]["days"], "no_answer_from": g["call"]}),
        )
    }

    /// What is to be done first in a hub, as the Home was told last: a mark
    /// to know it again, not its words.
    pub(crate) fn hub_first(&self, id: &str) -> Option<String> {
        self.boards.glances.get(id)?["key"]
            .as_str()
            .map(str::to_owned)
    }

    /// Something is late in a hub, as the Home was told last.
    pub(crate) fn hubs_late(&self) -> bool {
        self.boards
            .glances
            .values()
            .any(|g| g["first"]["late"] == true)
    }

    /// The user lets Hubio read at least one hub: said once for all, its
    /// passes don't ask again.
    pub(crate) fn hubs_told(&self) -> bool {
        self.boards.hubs.values().any(|b| b.tells)
    }

    /// What Hubio wrote on the hubs is to be written again: each one the next
    /// time the user opens it.
    pub(crate) fn boards_again(&mut self) {
        for b in self.boards.hubs.values_mut() {
            b.signature = 0;
        }
        if let Err(e) = self.save_boards() {
            eprintln!("hubiod: overviews not written: {e:#}");
        }
    }

    /// The user is looking at this hub, as it is now.
    fn board_seen(&mut self, id: &str, signature: u64, stale: bool) {
        let now = now_ms();
        if self.hub(id).is_err() {
            return;
        }
        // Read every few seconds while it is open: kept in memory, and on
        // the disk when Hubio runs.
        let b = self.boards.hubs.entry(id.to_owned()).or_default();
        if b.seen != signature || !stale || b.stale_ms.is_none() {
            b.stale_ms = stale.then_some(now);
        }
        b.seen = signature;
        b.seen_ms = now;
    }

    /// What presses in a hub, in one line to start a brief from, and how much
    /// (the least first). For whom may know it: see [`Core::hub_glance_told`].
    pub(crate) fn hub_presses(&self, id: &str, now: u64) -> Option<(i64, String)> {
        self.hub_glance_told(id)?;
        let g = self.boards.glances.get(id)?;
        let name = g["name"].as_str()?;
        let first = g["first"]["text"].as_str();
        let by = g["first"]["by_ms"].as_u64();
        let left = g["day"]["days"].as_i64();
        let call: Vec<&str> = (g["call"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .collect();
        if let Some(first) = first {
            if g["first"]["late"] == true {
                let of = g["first"]["of"].as_str();
                let of = of.map_or(String::new(), |of| format!(" ({of})"));
                return Some((-1, format!("Late in “{name}”{of}: {first}")));
            }
            if let Some(by) = by.filter(|by| days_to(now, *by) <= 14) {
                let day = date(by).format("%A %-d %B");
                return Some((days_to(now, by), format!("By {day}, for “{name}”: {first}")));
            }
        }
        let left = left.filter(|n| (0..=45).contains(n))?;
        let what = match (first, call.is_empty()) {
            (Some(first), true) => format!("first to do: {first}"),
            (Some(first), false) => {
                format!(
                    "first to do: {first}; no answer yet from {}",
                    call.join(", ")
                )
            }
            (None, false) => format!("no answer yet from {}", call.join(", ")),
            (None, true) => return None,
        };
        Some((left, format!("{left} days left in “{name}”; {what}")))
    }

    /// `hub_board_act`: what the user does with it: `hide` or `show` a tile,
    /// `compose` (Hubio, now), `undo`, `off`, `on`.
    pub fn hub_board_act(
        &mut self,
        id: &str,
        action: &str,
        tile: Option<&str>,
    ) -> anyhow::Result<Step> {
        self.hub(id)?;
        if let Some(mark) = tile.filter(|t| t.starts_with("promise:")) {
            return self.promise_act(id, action, mark);
        }
        let b = self.boards.hubs.entry(id.to_owned()).or_default();
        match (action, tile) {
            ("hide", Some(t)) => {
                anyhow::ensure!(t.len() <= 1024, "unknown tile");
                if !b.hidden.iter().any(|h| h == t) {
                    anyhow::ensure!(b.hidden.len() < 200, "too many hidden tiles");
                    b.hidden.push(t.to_owned());
                }
            }
            ("show", Some(t)) => b.hidden.retain(|h| h != t),
            ("compose", None) => b.requested = true,
            ("tell", None) => {
                b.tells = true;
                b.requested = true;
            }
            ("untell", None) => {
                // What it wrote with what they say goes too.
                b.tells = false;
                b.now.forget_hubio();
                b.before = None;
                b.requested = true;
            }
            ("undo", None) => {
                let before = b
                    .before
                    .take()
                    .ok_or_else(|| anyhow::anyhow!("nothing to undo"))?;
                b.now = before;
                // What the same work composes next can be undone too.
                b.before_task = None;
            }
            ("off", None) => {
                self.boards.off = true;
                for b in self.boards.hubs.values_mut() {
                    b.now.forget_hubio();
                    b.before = None;
                    b.signature = 0;
                }
            }
            ("on", None) => {
                self.boards.off = false;
                if let Some(b) = self.boards.hubs.get_mut(id) {
                    b.requested = true;
                }
            }
            _ => anyhow::bail!("hide, show (with a tile), compose, tell, untell, undo, off or on"),
        }
        self.save_boards()?;
        self.audit(
            "user",
            json!({"type": "hub_board", "hub": id, "action": action, "tile": tile}),
        )?;
        if matches!(action, "compose" | "on" | "tell" | "untell") {
            self.board_tick(now_ms())?;
        }
        self.hub_board(id)
    }

    /// What the user does with something a doc promises: `hide` (done),
    /// `remind` (into the agenda, for that day), `show` (undoes either).
    fn promise_act(&mut self, id: &str, action: &str, mark: &str) -> anyhow::Result<Step> {
        let now = now_ms();
        if action == "show" {
            let away = self
                .boards
                .hubs
                .get_mut(id)
                .and_then(|b| b.away.remove(mark));
            if let Some(item) = away.and_then(|a| a.item) {
                self.agenda_take_back(&item)?;
            }
            self.save_boards()?;
            return self.hub_board(id);
        }
        anyhow::ensure!(
            matches!(action, "hide" | "remind"),
            "hide, remind or show a promise"
        );
        // Asked twice: once is enough.
        let done = self.boards.hubs.get(id).and_then(|b| b.away.get(mark));
        if let Some(a) = done {
            return Ok(Step::Reply(Response::ok(json!({"item": a.item}))));
        }
        // Its words and its day are read in the doc, not given by the page.
        let snapshot = self.board_snapshot(id, now)?;
        let (id, mark, remind) = (id.to_owned(), mark.to_owned(), action == "remind");
        Ok(Step::Work(Work::new(move || {
            let found = promised(&snapshot, &read_files(&snapshot))
                .into_iter()
                .map(|(_, p)| p)
                .find(|p| p["id"] == mark);
            Box::new(move |core| {
                let done = found
                    .ok_or_else(|| anyhow::anyhow!("no doc of this hub says it any more"))
                    .and_then(|p| core.put_away(&id, &mark, remind.then_some(&p), now));
                match done {
                    Ok(item) => Response::ok(json!({"item": item})),
                    Err(e) => Response::err(e),
                }
            })
        })))
    }

    fn put_away(
        &mut self,
        id: &str,
        mark: &str,
        remind: Option<&Value>,
        now: u64,
    ) -> anyhow::Result<Option<String>> {
        self.hub(id)?;
        let board = self.boards.hubs.get(id).cloned().unwrap_or_default();
        let item = match remind {
            None => None,
            Some(p) => {
                // The words are the doc's, not the user's: they keep what
                // the doc is.
                let path = p["path"].as_str().unwrap_or_default();
                let mut labels = self.labels.of_path(path);
                labels.private |= !self.board_tells(&board);
                let title = p["title"].as_str().unwrap_or_default();
                let on = p["at_ms"].as_u64().unwrap_or(now);
                Some(self.agenda_from_doc(id, title, on, labels)?)
            }
        };
        let b = self.boards.hubs.entry(id.to_owned()).or_default();
        b.away.retain(|_, a| now.saturating_sub(a.at_ms) < AWAY_FOR);
        if b.away.len() >= MAX_AWAY
            && let Some(oldest) = b.away.iter().min_by_key(|(_, a)| a.at_ms)
        {
            let oldest = oldest.0.clone();
            b.away.remove(&oldest);
        }
        let away = Away {
            at_ms: now,
            item: item.clone(),
        };
        b.away.insert(mark.to_owned(), away);
        self.save_boards()?;
        let action = if item.is_some() { "remind" } else { "hide" };
        self.audit(
            "user",
            json!({"type": "hub_board", "hub": id, "action": action, "tile": mark}),
        )?;
        Ok(item)
    }

    // ---- Hubio's passes ----

    /// May what the user's files say go to the model without a question?
    fn board_tells(&self, board: &Board) -> bool {
        let private = Labels {
            private: true,
            ..Labels::default()
        };
        board.tells
            || self.policy.models.local
            || !crate::labels::for_models(private, &self.policy.safety).private
    }

    /// Starts a pass on a hub the user has just opened, if it changed since
    /// Hubio composed it. Called every few seconds by the server.
    /// The cloud model's limit was reached a moment ago: Hubio's own passes
    /// (hubs, Home) leave what is left to the user.
    pub(crate) fn rests(&self, now: u64) -> bool {
        now < self.boards.rests_until
    }

    /// The cloud model answered that a limit is reached (`detail`: its words).
    pub(crate) fn cloud_limit(&mut self, detail: &str, now: u64) {
        let said = detail.to_lowercase();
        let day = ["per day", "perday", "insufficient_quota"]
            .iter()
            .any(|w| said.contains(w));
        let rest = if day { REST_DAY_MS } else { REST_MS };
        self.boards.rests_until = self.boards.rests_until.max(now + rest);
    }

    pub fn board_tick(&mut self, now: u64) -> anyhow::Result<Option<TaskId>> {
        let agent: ComponentId = BOARD_AGENT.parse().expect("a valid id");
        if self.boards.off || !self.components.contains_key(&agent) || !self.is_enabled(&agent) {
            return Ok(None);
        }
        let today = LocalTime::at(now).day_key();
        let spent = self.rests(now)
            || (self.boards.day == today && self.boards.runs_today >= MAX_RUNS_PER_DAY);
        let running = |c: &Core, b: &Board| {
            c.board_working(b) && now.saturating_sub(b.last_run_ms) < RUN_TIMEOUT_MS
        };
        let wanted = self.boards.hubs.iter().find_map(|(id, b)| {
            let hub = self.hubs.hubs.get(id)?;
            if running(self, b) || hub.archived {
                return None;
            }
            // One pass for words out of date, not one after another.
            let stale = b
                .stale_ms
                .is_some_and(|t| now.saturating_sub(t) >= STALE_WAIT_MS && b.last_run_ms < t);
            let looked = now.saturating_sub(b.seen_ms) < MINUTE && (stale || b.seen != b.signature);
            let since = now.saturating_sub(b.last_run_ms);
            let due = looked && !spent && (since >= MIN_GAP_MS || (stale && since >= STALE_GAP_MS));
            // Nothing to compose: an empty hub needs no words.
            let full = !hub.docs.is_empty()
                || !hub.members.is_empty()
                || self.tasks.values().any(|t| t.hub.as_deref() == Some(id));
            (b.requested || (due && full)).then(|| (id.clone(), b.requested, b.task))
        });
        let Some((hub, requested, old)) = wanted else {
            return Ok(None);
        };
        if let Some(old) = old
            && self.tasks.get(&old).is_some_and(|t| !t.state.is_terminal())
        {
            self.emit(old, "task_cancelled", json!({}))?;
            self.audit(
                "hubiod",
                json!({"type": "task_cancelled", "task": old, "why": "overview pass timed out"}),
            )?;
        }
        let description = format!(
            "Compose the overview of the hub the user has just opened ({}). Call overview_get, \
             then overview_set. Then say in one line what you did.{}",
            LocalTime::at(now).describe(),
            self.write_it_in()
        );
        let id = self.next_task;
        let limits = self.reply_budget();
        let hash = self.journal.put_blob(&description)?;
        self.emit(
            id,
            "task_created",
            json!({"description": blob_ref(&hash), "budget": limits.actions, "limits": limits,
                   "agent": agent, "purpose": BOARD_PURPOSE}),
        )?;
        self.audit(
            "hubiod",
            json!({"type": "task_created", "task": id, "description": description,
                   "budget": limits.actions, "limits": limits, "agent": agent,
                   "purpose": BOARD_PURPOSE}),
        )?;
        if self.boards.hubs.get(&hub).is_some_and(|b| b.tells) {
            // Said once for this hub ("Let Hubio read this hub").
            self.emit(id, "cloud_consent", json!({"untrusted": false}))?;
        }
        if self.boards.day != today {
            self.boards.day = today;
            self.boards.runs_today = 0;
        }
        if !requested {
            self.boards.runs_today += 1;
        }
        if let Some(b) = self.boards.hubs.get_mut(&hub) {
            b.requested = false;
            b.last_run_ms = now;
            b.task = Some(id);
            // Tried for this state: a pass that fails is not started again
            // until something changes.
            b.signature = b.seen;
        }
        self.save_boards()?;
        Ok(Some(id))
    }

    /// The hub to compose: the one of the pass, for `org.hubio.overview` on a
    /// task the core started for it; the one it names, for an agent the user
    /// connected: they asked it, so "Let Hubio compose the overview of my
    /// hubs", which is about Hubio's own passes, doesn't count.
    fn board_pass(
        &self,
        caller: &ComponentId,
        task: TaskId,
        named: Option<&str>,
    ) -> Result<String, ToolError> {
        if self.is_connected(caller) {
            let id = named
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| {
                    ToolError::Invalid("say which `hub`: its id, from hub_list".into())
                })?;
            let hub = self
                .hub(id)
                .map_err(|e| ToolError::Invalid(e.to_string()))?;
            if hub.archived {
                return Err(ToolError::Invalid("this hub is archived".into()));
            }
            return Ok(hub.id.to_string());
        }
        let ours = caller.as_str() == BOARD_AGENT
            && self
                .tasks
                .get(&task)
                .is_some_and(|t| t.purpose.as_deref() == Some(BOARD_PURPOSE));
        if !ours {
            return Err(ToolError::Invalid(
                "only Hubio composes an overview, on its own passes".into(),
            ));
        }
        if self.boards.off {
            return Err(ToolError::Invalid(
                "the user turned off “Let Hubio compose the overview of my hubs”: stop here".into(),
            ));
        }
        self.boards
            .hubs
            .iter()
            .find(|(_, b)| b.task == Some(task))
            .map(|(hub, _)| hub.clone())
            .ok_or_else(|| ToolError::Invalid("this pass is over".into()))
    }

    /// What `overview_set` was given, as the page will show it: the colours of
    /// the hub on its widgets, since they are drawn before the core's turn.
    /// None to draw on a page the user arranged.
    pub(crate) fn overview_dressed(
        &self,
        caller: &ComponentId,
        task: TaskId,
        mut args: Value,
    ) -> Value {
        let Ok(hub) = self.board_pass(caller, task, args["hub"].as_str()) else {
            return args;
        };
        let own = self
            .hub(&hub)
            .is_ok_and(|h| h.blocks.as_ref().is_some_and(|b| !b.is_empty()));
        let Some(cards) = args.get_mut("cards").and_then(Value::as_array_mut) else {
            return args;
        };
        if own {
            cards.clear();
        }
        for (i, c) in cards.iter_mut().enumerate() {
            let text = c["card"].as_str().unwrap_or_default();
            if let Ok(mut card) = serde_json::from_str::<Value>(text)
                && card.is_object()
            {
                dress(&mut card, &hub, i);
                c["card"] = json!(card.to_string());
            }
        }
        args
    }

    /// `overview_get`: what Hubio needs to know to compose the overview.
    pub(crate) fn overview_get_tool(
        &mut self,
        caller: &ComponentId,
        task: TaskId,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let hub = self.board_pass(caller, task, args["hub"].as_str())?;
        let outside = self.is_connected(caller);
        let now = now_ms();
        let mut s = self
            .board_snapshot(&hub, now)
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        // The files were read when the user opened the hub: what is read
        // again here is only what changed since.
        let files = read_files(&s);
        let board = self.boards.hubs.get(&hub).cloned().unwrap_or_default();
        let mut tiles = tiles_of(&s, &files);
        let signature = signature(&s, &tiles);
        // What was written with a file that stays here stays too.
        let mut whole = true;
        if outside {
            // A file that is also in a hub kept on this machine stays here.
            let kept = self.kept_hubs();
            let stays = |path: &str| kept.iter().any(|k| k.touches(path));
            let of = (s.hub.members.len(), s.hub.docs.len());
            s.hub.members.retain(|m| !stays(&m.target));
            s.hub.docs.retain(|d| !stays(&d.path));
            if of != (s.hub.members.len(), s.hub.docs.len()) {
                whole = false;
                tiles = tiles_of(&s, &read_files(&s));
            }
        }
        tiles.retain(|t| !board.hidden.contains(&t.id));
        let tokens = tokens_of(&s, &tiles, &names_of(&tiles));
        // What goes to a connected agent is held until the user lets it
        // leave, like the rest of what it reads ([`Core::gate`]).
        let tells = outside || self.board_tells(&board);
        let from_outside = |path: &str| self.labels.of_path(path).untrusted;
        // What it wrote before came from the same files.
        let mut told = tells && board.now != Composition::default();
        let listed: Vec<Value> = tiles
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let outside = t.block.member.as_ref().is_some_and(|m| {
                    matches!(m.kind, MemberKind::Doc | MemberKind::File) && from_outside(&m.target)
                });
                let mut v = json!({"tile": i + 1, "shows": kind_said(t.block.kind),
                       "name": if outside { "(a file from outside)".into() } else { title_of(t) },
                       "size": t.block.size});
                if tells {
                    v["why"] = json!(t.why);
                }
                let own = t.block.member.is_none()
                    || matches!(
                        t.block.kind,
                        BlockKind::Steps
                            | BlockKind::Figures
                            | BlockKind::States
                            | BlockKind::Trend
                            | BlockKind::Offers
                            | BlockKind::Member
                    );
                if own && tells && !outside && t.block.kind != BlockKind::Threads {
                    if t.block.kind == BlockKind::Next && s.days.iter().any(|d| d.private) {
                        v["says"] = json!("(something private)");
                    } else if !t.data.is_null() {
                        told = true;
                        v["says"] = told_of(&t.data, &from_outside);
                    }
                } else if outside {
                    v["says"] = json!("(written outside Hubio: not told)");
                }
                v
            })
            .collect();
        // Words from a file written outside stay out of the model's sight.
        let names = names_of(&tiles);
        let hidden_words = |k: &str| {
            let id = k.split('.').next().and_then(|of| names.get(of));
            let tile = id.and_then(|id| tiles.iter().find(|t| t.id == *id));
            tile.and_then(|t| t.block.member.as_ref())
                .is_none_or(|m| from_outside(&m.target))
        };
        let values: Value = if tells {
            tokens
                .iter()
                .map(|(k, (said, n))| {
                    let hold = (is_words(k) || k.ends_with(".first_why")) && hidden_words(k);
                    (
                        format!("{{{k}}}"),
                        if hold {
                            json!("(not told)")
                        } else if k.starts_with("trend") && hidden_words(k) {
                            // Its unit is a word of the file too.
                            json!(n)
                        } else {
                            json!(said)
                        },
                    )
                })
                .collect::<serde_json::Map<_, _>>()
                .into()
        } else {
            json!(
                tokens
                    .keys()
                    .map(|k| format!("{{{k}}}"))
                    .collect::<Vec<_>>()
            )
        };
        let count = |st: &str| s.threads.iter().filter(|t| t.status == st).count();
        let own = s.hub.blocks.as_ref().is_some_and(|b| !b.is_empty());
        let words = !s.hub.untrusted_words.unwrap_or(false);
        // Their words come from outside: Hubio only knows that they stay.
        let kept = if outside {
            0
        } else {
            self.cards_from_outside(&board, &tiles, &tokens).len()
        };
        // Words in another language than the one to write in are no example.
        let lang = self.writes_in();
        let spoken = board.now.lang.as_deref().unwrap_or("en") == lang;
        let first = board.given.as_ref().is_none_or(|g| g.task != task);
        let output = json!({
            "hub": if words { json!({"name": s.hub.name, "for": s.hub.description}) } else { json!({"name": "(named outside Hubio)"}) },
            "now": LocalTime::at(now).describe(),
            // Its own setting says whether a connected agent knows the profile.
            "write_in": if outside { "the language the user speaks with you".into() } else { lang },
            "tiles": listed,
            "start_here": tells.then(|| start_here(&s, &tiles, &|m| from_outside(&m.target))),
            "tokens": values,
            "threads": {"waiting_for_the_user": count("waiting"), "working": count("working")},
            "your_cards_now": board.now.cards.values().filter(|c| tells && whole && (outside || (c.by.is_none() && spoken))).map(|c| json!({"name": c.name, "card": c.card.to_string(), "size": c.size})).collect::<Vec<_>>(),
            "arranged_by_the_user": own.then_some("the tiles are the user's: write only the brief"),
            "widgets_that_stay": (kept > 0).then(|| format!("{kept}, made by another agent at the user's request: they are not yours to change, and you may add {} at most", hubio_tools::board::MAX_CARDS - kept)),
            "brief_now": board.now.brief.as_ref().filter(|_| outside && whole).map(|b| json!({"headline": b.headline, "points": b.points, "by": b.by.as_deref().unwrap_or("Hubio")})),
            "guide": (outside && first).then(guide),
            "note": if tells { "What the files say is here: use the tokens for every figure." }
                    else { "The user keeps what their files say from the model: you have the names and the tokens, not the values. Say only what stays true whatever they are." },
        });
        // The user may never have opened it.
        let b = self.boards.hubs.entry(hub).or_default();
        b.given = Some(Given {
            task,
            tiles,
            tokens,
            signature,
        });
        Ok(ToolRun {
            output: output.to_string(),
            labels: Labels {
                private: told || outside,
                ..Labels::default()
            },
            undo: None,
        })
    }

    #[cfg(test)]
    pub(crate) fn board_now(&self, hub: &str) -> &Composition {
        &self.boards.hubs[hub].now
    }

    /// The widgets a connected agent made here that still say something: the
    /// user asked it for them, so Hubio's own passes leave them.
    fn cards_from_outside(
        &self,
        board: &Board,
        tiles: &[Tile],
        tokens: &Tokens,
    ) -> BTreeMap<String, Card> {
        let names = names_of(tiles);
        let promised: Vec<&str> = tiles
            .iter()
            .filter(|t| t.id == "next")
            .flat_map(|t| promises_in(&t.data))
            .filter_map(|p| p["id"].as_str())
            .collect();
        board
            .now
            .cards
            .iter()
            .filter(|(id, c)| {
                let text = c.card.to_string();
                // The same tokens still stand for the same lists.
                let same = board.now.bound.iter().all(|(family, tile)| {
                    names.get(family) == Some(tile)
                        || !(text.contains(&format!("{{{family}."))
                            || text.contains(&format!("{{{family}}}")))
                });
                c.by.is_some()
                    && same
                    && !board.hidden.contains(&format!("card:{id}"))
                    && c.about.iter().all(|p| promised.contains(&p.as_str()))
                    && fill_card(&c.card, tokens).is_ok()
            })
            .map(|(id, c)| (id.clone(), c.clone()))
            .collect()
    }

    /// `overview_set`: Hubio composes, or an agent the user connected.
    pub(crate) fn overview_set_tool(
        &mut self,
        caller: &ComponentId,
        task: TaskId,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let mut a = SetArgs::parse(args)?;
        let hub = self.board_pass(caller, task, a.hub.as_deref())?;
        let by = self.outside_name(caller);
        let now = now_ms();
        let own = self
            .hub(&hub)
            .is_ok_and(|h| h.blocks.as_ref().is_some_and(|b| !b.is_empty()));
        let about_hub = &self
            .hub(&hub)
            .map(|h| format!("{} {}", h.name, h.description))
            .unwrap_or_default();
        let Some(Given {
            tiles,
            tokens,
            signature,
            ..
        }) = self
            .boards
            .hubs
            .get(&hub)
            .and_then(|b| b.given.clone())
            .filter(|g| g.task == task)
        else {
            return Err(ToolError::Invalid("call overview_get first".into()));
        };
        let (tiles, tokens) = (&tiles, &tokens);
        // What the user asked another agent for is not Hubio's to take away.
        let kept = match self.boards.hubs.get(&hub) {
            Some(b) if by.is_none() => self.cards_from_outside(b, tiles, tokens),
            _ => BTreeMap::new(),
        };
        if kept.len() + a.cards.len() > hubio_tools::board::MAX_CARDS {
            return Err(ToolError::Invalid(format!(
                "{} widgets made at the user's request stay here: {} of yours at most",
                kept.len(),
                hubio_tools::board::MAX_CARDS - kept.len()
            )));
        }
        a.headline = live_days(&a.headline, tokens);
        for p in &mut a.points {
            *p = live_days(p, tokens);
        }
        let known = || {
            let names: Vec<String> = tokens.keys().map(|k| format!("{{{k}}}")).collect();
            if names.is_empty() {
                "there are none in this hub".to_owned()
            } else {
                format!("the tokens here are {}", names.join(", "))
            }
        };
        for line in std::iter::once(&a.headline).chain(&a.points) {
            fill(line, tokens)
                .map_err(|t| ToolError::Invalid(format!("unknown token {{{t}}}: {}", known())))?;
        }
        let size = |s: Option<&str>, default: BlockSize| match s {
            Some("small") => BlockSize::Small,
            Some("wide") => BlockSize::Wide,
            Some("tall") => BlockSize::Tall,
            Some("large") => BlockSize::Large,
            _ => default,
        };
        let mut order: Vec<(String, BlockSize)> = Vec::new();
        for t in &a.tiles {
            let tile = (t.tile as usize)
                .checked_sub(1)
                .and_then(|i| tiles.get(i))
                .ok_or_else(|| {
                    ToolError::Invalid(format!("there is no tile {}: 1 to {}", t.tile, tiles.len()))
                })?;
            if !order.iter().any(|(id, _)| *id == tile.id) {
                order.push((tile.id.clone(), size(t.size.as_deref(), tile.block.size)));
            }
        }
        let mut cards = kept;
        for (i, c) in a.cards.iter().enumerate() {
            let fault = |e: String| ToolError::Invalid(format!("card “{}”: {e}", c.name));
            let (mut raw, _) = crate::user_widgets::lenient(&json!(c.card), now);
            name_by_token(&mut raw, tokens);
            live_card(&mut raw, tokens);
            dress(&mut raw, &hub, i);
            if !raw.is_object() {
                return Err(fault("write one complete JSON object".into()));
            }
            if made_up_level(&raw) {
                return Err(fault(
                    "a bar or a ring shows a level nobody measured. Its `value` is a token of a \
                     share (like {steps.share}), or there is no gauge"
                        .into(),
                ));
            }
            if let Some(t) = hero(&raw).filter(|t| in_a_tile(t)) {
                return Err(fault(format!(
                    "a tile already shows {{{t}}} in big. Show what no tile says \
                     (like {{steps.a_week}}, {{answers.first}}), or send no card"
                )));
            }
            if let Some(why) =
                says_little(&raw, about_hub, size(c.size.as_deref(), BlockSize::Small))
            {
                return Err(fault(why.into()));
            }
            let filled = fill_card(&raw, tokens)
                .map_err(|t| fault(format!("unknown token {{{t}}}: {}", known())))?;
            if crate::user_widgets::parse_card(&filled).is_err() {
                // The error quotes what is in the card: never a value of the
                // files, which may not have been told.
                let plain = serde_json::from_str(&hubio_tools::board::sample(&raw.to_string()))
                    .unwrap_or_default();
                return Err(fault(match crate::user_widgets::parse_card(&plain) {
                    Err(e) => format!("{e:#}"),
                    Ok(_) => {
                        "a token stands where its value doesn't fit: words and figures go in a \
                         `text`, a share in a `value` or `progress`"
                            .into()
                    }
                }));
            }
            let about: Vec<String> = tiles
                .iter()
                .filter(|t| t.id == "next")
                .flat_map(|t| promises_in(&t.data))
                .filter(|p| card_about(&raw, p["title"].as_str().unwrap_or_default()))
                .filter_map(|p| p["id"].as_str())
                .map(str::to_owned)
                .collect();
            let (words, picture) = said_in(&raw);
            let compared = offers_named(tiles, &words) >= 2;
            if compared && !picture {
                return Err(fault(
                    "a tile already puts these prices side by side. Show another fact, or send no card"
                        .into(),
                ));
            }
            if !about.is_empty() && raw["view"].is_object() && !said_in(&raw).1 {
                return Err(fault(
                    "the tile with the date says it already, with a box to tick. Said again it \
                     needs a picture of the thing (a big `icon`, `drawing`, `art`); or show another fact"
                        .into(),
                ));
            }
            cards.insert(
                card_id(&c.name, i, &cards),
                Card {
                    name: c.name.trim().to_owned(),
                    size: size(c.size.as_deref(), BlockSize::Small),
                    card: raw,
                    about,
                    by: by.clone(),
                },
            );
        }
        let left_out = if order.is_empty() {
            Vec::new()
        } else {
            tiles
                .iter()
                .filter(|t| !order.iter().any(|(id, _)| *id == t.id))
                .map(|t| t.id.clone())
                .collect()
        };
        // What the tile with the date shows, with a box to tick.
        let promised: Vec<String> = tiles
            .iter()
            .filter(|t| t.id == "next" && (stays(t) || !left_out.contains(&t.id)))
            .flat_map(|t| promises_in(&t.data))
            .filter_map(|p| p["title"].as_str().map(str::to_owned))
            .collect();
        let mut next = Composition {
            brief: Some(Brief {
                headline: a.headline.trim().to_owned(),
                points: a
                    .points
                    .iter()
                    .map(|p| p.trim().to_owned())
                    .filter(|p| {
                        !p.is_empty()
                            && !repeats_a_tile(p)
                            && !repeats_a_promise(p, &promised)
                            && !offers_priced(tiles, p)
                    })
                    .collect(),
                at_ms: now,
                about: subjects(tiles, true),
                by: by.clone(),
            }),
            order,
            left_out,
            cards,
            bound: names_of(tiles),
            lang: by.is_none().then(|| self.writes_in()),
        };
        let pass = self.boards.hubs.get(&hub).and_then(|b| b.task);
        if by.is_some()
            && let Some(pass) = pass
            && self
                .tasks
                .get(&pass)
                .is_some_and(|t| !t.state.is_terminal())
        {
            // Hubio was at it: what the user asked for takes its place.
            self.emit(pass, "task_cancelled", json!({}))
                .map_err(|e| ToolError::Failed(e.to_string()))?;
            let _ = self.audit(
                "hubiod",
                json!({"type": "task_cancelled", "task": pass, "why": "a connected agent composed this overview"}),
            );
        }
        let board = self.boards.hubs.entry(hub.clone()).or_default();
        if own {
            // The page is the user's: the widgets they kept stay as they are.
            next.order.clear();
            next.left_out.clear();
            next.cards = board.now.cards.clone();
        }
        let before = std::mem::replace(&mut board.now, next);
        // Undo goes back to before this pass, not to its own first try.
        // A connected agent's work can last: what it wrote a while ago is
        // another request, not a first try.
        let earlier = by.is_some()
            && (before.brief.as_ref()).is_some_and(|b| now.saturating_sub(b.at_ms) > 10 * MINUTE);
        if board.before_task != Some(task) || earlier {
            board.before = Some(before);
            board.before_task = Some(task);
        }
        if by.is_some() {
            // Composed for the hub as it is: Hubio has nothing to add until
            // something changes, and a pass of its own under way is over.
            board.task = None;
            board.requested = false;
            board.signature = signature;
            board.seen = signature;
            board.stale_ms = None;
            board.last_run_ms = now;
        }
        self.save_boards()
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        let _ = self.audit(
            caller.as_str(),
            json!({"type": "hub_board_composed", "task": task, "hub": hub,
                   "tiles": a.tiles.len(), "cards": a.cards.len()}),
        );
        let note = if own {
            "The user arranged this page: your brief is there, the tiles and widgets stay as they \
             put them. You are done."
        } else {
            "The overview is as you composed it."
        };
        Ok(ToolRun {
            output: json!({"ok": true, "note": note}).to_string(),
            labels: Labels::default(),
            undo: None,
        })
    }
}

/// The answer of `overview_set`, with how its widgets look once drawn.
pub(crate) fn with_seen(run: ToolRun, seen: &hubio_tools::board::Seen) -> ToolRun {
    if seen.drawn == 0 {
        return run;
    }
    let mut out: Value = serde_json::from_str(&run.output).unwrap_or_default();
    let mut next = String::new();
    if !seen.facts.is_empty() {
        out["seen"] = json!(seen.facts);
        next.push_str("Fix what `seen` says, unless it is meant. ");
    }
    if let Some((name, size)) = &seen.pictured {
        let which = match size.as_str() {
            "S" => "the first, the narrowest",
            "M" => "the second",
            _ => "the third, the tallest",
        };
        next.push_str(&format!(
            "If a picture follows, it shows “{name}” in three sizes, with made-up figures: look \
             at {which}, the size it has on the page. Is its picture recognised at once, is \
             anything cut, crowded or lost on its ground? "
        ));
    }
    if next.is_empty() {
        next.push_str("Your widgets were drawn and nothing is cut. You are done.");
    } else {
        next.push_str(
            "Wrong: call overview_set once more, whole, with only that changed (or without the \
             widget). Right: you are done.",
        );
    }
    out["next"] = json!(next);
    ToolRun {
        output: out.to_string(),
        ..run
    }
}

/// What a tile shows, without what comes from files from outside.
fn told_of(data: &Value, outside: &dyn Fn(&str) -> bool) -> Value {
    let mut v = data.clone();
    if let Some(marks) = v.get_mut("marks").and_then(Value::as_array_mut) {
        marks.retain(|m| !m["path"].as_str().is_some_and(outside));
    }
    if let Some(targets) = v.get_mut("targets").and_then(Value::as_array_mut) {
        targets.retain(|t| !t.as_str().is_some_and(outside));
    }
    let from = |p: &Value| p["path"].as_str().is_some_and(outside);
    if let Some(promises) = v.get_mut("promises").and_then(Value::as_array_mut) {
        promises.retain(|p| !from(p));
    }
    if v["limit_from"].as_str().is_some_and(outside)
        && let Some(o) = v.as_object_mut()
    {
        o.remove("limit");
        o.remove("limit_from");
    }
    if from(&v["day"]) {
        v["day"] = Value::Null;
    }
    v
}

/// A card goes by its name: hiding one never hides another.
fn card_id(name: &str, i: usize, cards: &BTreeMap<String, Card>) -> String {
    let slug: String = fold(name)
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(40)
        .collect();
    if !slug.is_empty() && !cards.contains_key(&slug) {
        return slug;
    }
    (i + 1..)
        .map(|n| format!("{slug}-{n}"))
        .find(|id| !cards.contains_key(id))
        .expect("few cards")
}

/// The theme `auto`: a colour of the hub's own, not the same for its second
/// widget. A model takes the colour of the example it copies, and all the
/// hubs would look alike.
fn dress(card: &mut Value, hub: &str, nth: usize) {
    if card.is_object() && matches!(card["theme"].as_str(), None | Some("auto")) {
        card["theme"] = json!(themes_for(hub)[nth % 4]);
    }
}

fn themes_for(hub: &str) -> [&'static str; 4] {
    const BRIGHT: [&str; 7] = ["taxi", "lemon", "lime", "coral", "lilac", "ice", "cream"];
    const DEEP: [&str; 7] = [
        "ocean", "cobalt", "indigo", "lagoon", "plum", "berry", "ember",
    ];
    let h = hash(hub) as usize;
    [
        BRIGHT[h % 7],
        DEEP[h / 7 % 7],
        BRIGHT[(h + 3) % 7],
        DEEP[(h / 7 + 3) % 7],
    ]
}

/// The facts a brief is about, in words: what is late first.
fn start_here(s: &Snapshot, tiles: &[Tile], outside: &dyn Fn(&HubMember) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    for t in tiles {
        if t.block.member.as_ref().is_some_and(outside) {
            continue;
        }
        let d = &t.data;
        match t.block.kind {
            BlockKind::Steps => {
                let late = d["late"].as_u64().unwrap_or(0) > 0;
                let first: Vec<&str> = d["next"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|x| !late || x["late"] == true)
                    .filter_map(|x| x["text"].as_str())
                    .take(3)
                    .collect();
                out.push(format!(
                    "{}, in order: {}",
                    if late { "Late" } else { "Next to do" },
                    first.join("; ")
                ));
            }
            BlockKind::Figures if !d["over"].is_null() => {
                if let Some(p) = d["parts"][0]["label"].as_str() {
                    out.push(format!("Over budget; the largest line is: {p}"));
                }
            }
            BlockKind::Offers => {
                let unit = d["unit"].as_str().unwrap_or_default();
                let limit = d["limit"].as_f64().filter(|_| {
                    let path = d["limit_from"].as_str().unwrap_or_default();
                    !outside(&HubMember {
                        kind: MemberKind::Doc,
                        target: path.to_owned(),
                    })
                });
                let said: Vec<String> = d["prices"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|o| {
                        let price = o["price"].as_f64().unwrap_or(0.0);
                        let fits = match limit {
                            Some(l) if price > l => " (over the budget)",
                            Some(_) => " (fits the budget)",
                            None => "",
                        };
                        let name = o["name"].as_str().unwrap_or_default();
                        let also = o["also"]
                            .as_str()
                            .map_or(String::new(), |a| format!(", {a}"));
                        format!("{name}, {}{also}{fits}", money(price, unit))
                    })
                    .collect();
                out.push(format!(
                    "A choice to make in “{}”: {}",
                    title_of(t),
                    said.join("; ")
                ));
            }
            BlockKind::States => {
                let late = late_names(d);
                if !late.is_empty() {
                    let sum = amount_of(d, "late").map_or(String::new(), |n| {
                        format!(
                            " ({} in all)",
                            money(n, d["unit"].as_str().unwrap_or_default())
                        )
                    });
                    out.insert(0, format!("Late{sum}: {}", late.join(", ")));
                }
                let who = unanswered(d);
                if !who.is_empty() {
                    out.push(format!("No answer yet from: {}", who.join(", ")));
                }
                // In the table's own words: “Sent” is not “no answer”.
                for state in d["states"].as_array().into_iter().flatten() {
                    let names: Vec<&str> = state["who"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter(|w| !who.contains(w))
                        .collect();
                    if state["tone"] == "waiting" && !names.is_empty() {
                        let name = state["name"].as_str().unwrap_or_default();
                        out.push(format!("{name}: {}", names.join(", ")));
                    }
                }
            }
            BlockKind::Next => {
                let own = Some(&d["day"]).filter(|p| p["path"].is_string());
                for p in own
                    .into_iter()
                    .chain(d["promises"].as_array().into_iter().flatten())
                {
                    let Some(path) = p["path"].as_str() else {
                        continue;
                    };
                    let from = HubMember {
                        kind: MemberKind::Doc,
                        target: path.to_owned(),
                    };
                    if !outside(&from) {
                        out.push(format!(
                            "“{}” says: {}, by {}",
                            name_of(path),
                            p["title"].as_str().unwrap_or_default(),
                            p["day"].as_str().unwrap_or_default()
                        ));
                    }
                }
            }
            BlockKind::Member => {
                for said in promises(d["starts"].as_str().unwrap_or_default()) {
                    let at = out.iter().filter(|o| o.starts_with("Late")).count();
                    out.insert(at, format!("“{}” says: {said}", title_of(t)));
                }
            }
            _ => {}
        }
    }
    if out.is_empty()
        && let Some(d) = main_day(s).filter(|d| !d.private)
    {
        out.push(format!("Nothing is late. What comes: {}", d.title));
    }
    // Only pages of text: the look at a glance has to come from Hubio.
    let bare = |t: &Tile| matches!(t.block.kind, BlockKind::Member | BlockKind::Resources);
    if tiles.iter().any(|t| t.block.kind == BlockKind::Member) && tiles.iter().all(bare) {
        out.push(
            "The tiles here are only text to read: a wide widget with a picture, of what the \
             docs say to do next, is worth making"
                .into(),
        );
    }
    out
}

/// How many of the offers a tile compares are named in a text.
fn offers_named(tiles: &[Tile], text: &str) -> usize {
    let said = fold(text);
    tiles
        .iter()
        .filter(|t| t.block.kind == BlockKind::Offers)
        .flat_map(|t| t.data["prices"].as_array().into_iter().flatten())
        .filter_map(|o| o["name"].as_str())
        .filter(|n| names_it(&said, n))
        .count()
}

/// Is this name there, in whole words? Not for one of a letter or two:
/// "Option A" would be in every sentence.
fn names_it(folded: &str, name: &str) -> bool {
    let plain = |t: &str| {
        let w: Vec<&str> = (t.split(|c: char| !c.is_alphanumeric()))
            .filter(|w| !w.is_empty())
            .collect();
        format!(" {} ", w.join(" "))
    };
    let name = plain(&fold(name));
    name.trim().chars().count() >= 3 && plain(folded).contains(&name)
}

/// An offer and its price in a line: the tile says it.
fn offers_priced(tiles: &[Tile], line: &str) -> bool {
    let said = fold(line);
    let digits: String = line
        .chars()
        .filter(|c| !matches!(c, ' ' | ',' | '.' | '\u{a0}' | '\u{202f}'))
        .collect();
    tiles
        .iter()
        .filter(|t| t.block.kind == BlockKind::Offers)
        .flat_map(|t| t.data["prices"].as_array().into_iter().flatten())
        .any(|o| {
            let price = o["price"].as_f64().unwrap_or(0.0);
            names_it(&said, o["name"].as_str().unwrap_or_default())
                && digits.contains(&format!("{price:.0}"))
        })
}

/// A short line that only names something promised, already on its tile.
fn repeats_a_promise(line: &str, promised: &[String]) -> bool {
    line.split_whitespace().count() <= 8
        && promised
            .iter()
            .any(|title| card_about(&json!({"text": line}), title))
}

/// A line under the headline that only gives a figure a tile shows in big.
fn repeats_a_tile(line: &str) -> bool {
    let tokens: Vec<&str> = line
        .split('{')
        .skip(1)
        .filter_map(|t| t.split_once('}'))
        .map(|(t, _)| t.trim())
        .collect();
    !tokens.is_empty() && tokens.iter().all(|t| in_a_tile(t) && !is_words(t))
}

/// The sentences of a doc that give a day to keep: what was promised, what is
/// due. At most two.
fn promises(text: &str) -> Vec<String> {
    const DUE: &[&str] = &[
        "before", "by", "until", "due", "deadline", "avant", "pour", "ici", "echeance", "limite",
    ];
    const DAYS: &[&str] = &[
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
        "janvier",
        "fevrier",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "aout",
        "septembre",
        "octobre",
        "novembre",
        "decembre",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "lundi",
        "mardi",
        "mercredi",
        "jeudi",
        "vendredi",
        "samedi",
        "dimanche",
        "tomorrow",
        "demain",
    ];
    text.lines()
        .filter(|l| !l.starts_with(['#', '|']) && !l.contains("[x]") && !l.contains("[X]"))
        .flat_map(|l| l.split_inclusive(['.', '!', '?', ';']))
        .map(|s| s.trim().trim_start_matches(['-', '*', ' ']))
        .filter(|s| {
            let folded = fold(s);
            let mut words = folded.split(|c: char| !c.is_alphanumeric());
            let any = |list: &[&str], w: &str| list.contains(&w);
            words.clone().any(|w| any(DUE, w)) && words.any(|w| any(DAYS, w))
        })
        .map(|s| short(s, 160))
        .take(2)
        .collect()
}

/// What a tile shows, for Hubio.
fn kind_said(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Steps => "the next steps of a to-do list, to tick here",
        BlockKind::Figures => "a budget: planned, spent, left",
        BlockKind::States => "how the answers of a list are shared",
        BlockKind::Trend => "a figure followed day after day: the last one, and how it went",
        BlockKind::Offers => "a choice: the prices side by side, and the budget",
        BlockKind::Next => "the days left to the hub's date, and what comes after",
        BlockKind::Threads => "threads that wait, work, or have just failed",
        BlockKind::Web => "the Web pages opened here lately",
        BlockKind::Resources => "a list of the other files",
        BlockKind::Card => "a widget of yours",
        _ => "a preview",
    }
}

#[cfg(test)]
mod tests;
