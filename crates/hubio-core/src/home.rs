//! La page Home : son arrangement (quels blocs, dans quel ordre, de quelle
//! taille, épinglés ou non), le brief que Hubio y écrit, et quand Hubio
//! l'arrange. Gardé par le cœur dans `<state>/home.json`.
//!
//! - L'utilisateur arrange son Home (« Edit Home », `set_home_layout`).
//! - Hubio l'arrange et écrit le brief (outils `home_get`, `home_arrange`,
//!   `home_brief`) : à la demande de l'utilisateur (Hubio, dans sa
//!   conversation), et de lui-même quand la journée change (matin,
//!   après-midi, soir, nuit), quand un thread attend l'utilisateur ou
//!   finit, ou quand l'utilisateur le demande depuis le Home. Ces passages
//!   sont des tâches de l'agent `org.hubio.home` (un Hubio réduit au Home :
//!   il ne lit et n'écrit que le Home), marquées `purpose: "home"` :
//!   l'interface ne les montre pas comme des threads.
//! - Le réglage « Let Hubio arrange my Home » ([`HomeSettings`]) est
//!   l'accord permanent de l'utilisateur pour ces passages : sans lui, rien
//!   ne se lance, et chaque sous-réglage (déplacer, ajouter ou masquer,
//!   écrire le brief) est vérifié par le cœur. Une demande explicite à
//!   Hubio passe outre les sous-réglages, jamais les épingles.
//! - Un bloc épinglé ne bouge jamais (même place, même taille). Chaque
//!   arrangement s'annonce sur le Home avec Undo / Keep / Don't do this
//!   again ; « Don't do this again » défait et met les blocs touchés hors
//!   de portée des passages suivants ([`HomeState::hands_off`]). Tout se
//!   défait aussi par `changes_undo` (Hubio) : entrées
//!   `home_layout_restore` et `home_brief_restore`.

use std::collections::BTreeSet;
use std::path::Path;

use hubio_manifest::ComponentId;
use hubio_protocol::model::TodoStatus;
use hubio_tools::home::{ArrangeArgs, BriefArgs};
use hubio_tools::{ToolError, ToolRun, UndoEntry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, now_ms};
use crate::journal::blob_ref;
use crate::protocol::{RequestId, TaskId};

const STATE_FILE: &str = "home.json";
const MAX_BLOCKS: usize = 24;
/// Assez pour `widget:` suivi d'un identifiant d'app.
const MAX_KIND: usize = 200;

/// L'agent des passages de Hubio sur le Home.
pub const HOME_AGENT: &str = "org.hubio.home";
/// La marque des tâches de ces passages.
pub const HOME_PURPOSE: &str = "home";
/// Entre deux passages provoqués par un événement (un thread qui attend ou
/// finit), au moins.
const EVENT_GAP_MS: u64 = 10 * 60 * 1000;
/// Entre deux passages, quel qu'en soit le motif (sauf demande de
/// l'utilisateur), au moins.
const MIN_GAP_MS: u64 = 5 * 60 * 1000;
/// Passages par jour, au plus (hors demandes de l'utilisateur).
const MAX_RUNS_PER_DAY: u32 = 12;
/// Un passage qui n'a pas fini après ce délai n'en bloque plus un autre.
const RUN_TIMEOUT_MS: u64 = 10 * 60 * 1000;

/// La taille d'un bloc sur la grille.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockSize {
    S,
    M,
    L,
}

impl BlockSize {
    fn rank(self) -> u8 {
        self as u8
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "S" | "s" => Some(Self::S),
            "M" | "m" => Some(Self::M),
            "L" | "l" => Some(Self::L),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeBlock {
    /// Ce que montre le bloc : `today`, `pickup`, `recent`, `game`, `hubs`,
    /// `continue`… (l'interface ignore un genre qu'elle ne connaît pas).
    pub kind: String,
    pub size: BlockSize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}

/// Les genres de blocs que Hubio peut poser, avec leurs tailles permises.
/// À garder égal à `GENRES` de `ui/src/lib/pages/Home.svelte`.
const KINDS: &[(&str, &str, &str, &[BlockSize])] = &[
    (
        "today",
        "Today",
        "The brief: what waits for the user, what moves forward",
        &[BlockSize::M, BlockSize::L],
    ),
    (
        "agenda",
        "Agenda",
        "What is planned and what is to do, today and next",
        &[BlockSize::S, BlockSize::M, BlockSize::L],
    ),
    (
        "day",
        "Day",
        "The date and its month",
        &[BlockSize::S, BlockSize::M],
    ),
    (
        "pickup",
        "Pick up",
        "The hubs and apps opened last",
        &[BlockSize::S, BlockSize::M],
    ),
    (
        "recent",
        "Recent apps and tools",
        "Icons, one click away",
        &[BlockSize::S, BlockSize::M],
    ),
    (
        "game",
        "Game in progress",
        "The game played last, with Play",
        &[BlockSize::S, BlockSize::M],
    ),
    (
        "hubs",
        "Hubs",
        "The hubs and their threads done",
        &[BlockSize::S, BlockSize::M],
    ),
    (
        "continue",
        "Continue",
        "The last app opened, in big",
        &[BlockSize::S, BlockSize::M],
    ),
];

/// Le préfixe du genre d'un bloc qui montre le widget d'une app :
/// `widget:<identifiant de l'app>`.
pub const WIDGET_KIND: &str = "widget:";
/// Le genre de bloc d'un widget fait par Hubio, sans app (W4) :
/// `mywidget:<id>`.
pub const MY_WIDGET_KIND: &str = "mywidget:";

/// Un widget prend toutes les tailles.
const WIDGET_SIZES: &[BlockSize] = &[BlockSize::S, BlockSize::M, BlockSize::L];

/// Un genre de bloc que Hubio peut poser : un genre fixe ([`KINDS`]) ou le
/// widget d'une app (`widget:<app>`).
#[derive(Debug, Clone)]
pub(crate) struct Kind {
    pub kind: String,
    pub name: String,
    pub shows: String,
    pub sizes: &'static [BlockSize],
}

/// Les genres fixes.
fn fixed_kinds() -> Vec<Kind> {
    KINDS
        .iter()
        .map(|(kind, name, shows, sizes)| Kind {
            kind: (*kind).into(),
            name: (*name).into(),
            shows: (*shows).into(),
            sizes,
        })
        .collect()
}

fn kind_info<'a>(kinds: &'a [Kind], kind: &str) -> Option<&'a Kind> {
    kinds.iter().find(|k| k.kind == kind)
}

/// L'arrangement par défaut. À garder égal à `DEFAUT` de
/// `ui/src/lib/pages/Home.svelte`.
fn default_blocks() -> Vec<HomeBlock> {
    [
        ("today", BlockSize::L),
        ("agenda", BlockSize::S),
        ("pickup", BlockSize::S),
        ("hubs", BlockSize::M),
        ("recent", BlockSize::S),
        ("game", BlockSize::S),
    ]
    .into_iter()
    .map(|(kind, size)| HomeBlock {
        kind: kind.into(),
        size,
        pinned: false,
    })
    .collect()
}

/// Qui a posé l'arrangement en dernier.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArrangedBy {
    #[default]
    Default,
    User,
    Hubio,
    /// An agent outside Hubio (Settings › Connected agents).
    Agent,
}

impl ArrangedBy {
    fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::User => "user",
            Self::Hubio => "hubio",
            Self::Agent => "agent",
        }
    }
}

const fn yes() -> bool {
    true
}

/// Ce que l'utilisateur laisse Hubio faire de lui-même sur son Home. Par
/// défaut, tout (maquettes v6, validées le 2026-12-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeSettings {
    /// « Let Hubio arrange my Home » : sans lui, aucun passage.
    #[serde(default = "yes")]
    pub arrange: bool,
    /// Déplacer et redimensionner les blocs.
    #[serde(default = "yes", rename = "move")]
    pub move_blocks: bool,
    /// Ajouter et masquer des blocs.
    #[serde(default = "yes")]
    pub add_hide: bool,
    /// Écrire le brief.
    #[serde(default = "yes")]
    pub brief: bool,
}

impl Default for HomeSettings {
    fn default() -> Self {
        Self {
            arrange: true,
            move_blocks: true,
            add_hide: true,
            brief: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefPoint {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<TaskId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<String>,
    /// What was to be done first in that hub when it was written (a mark, not
    /// the words): once it is done, the brief is out of date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waiting: bool,
}

/// Le brief écrit par Hubio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brief {
    pub headline: String,
    /// Written knowing what the user's files say.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subline: String,
    /// The personal line under "Good evening, Name".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub greeting: String,
    #[serde(default)]
    pub points: Vec<BriefPoint>,
    pub updated_ms: u64,
    /// Le moment de la journée où il a été écrit (`morning`, `evening`…).
    #[serde(default)]
    pub moment: String,
    pub task: TaskId,
    pub op: String,
    /// The agent outside Hubio that wrote it (Settings › Connected agents):
    /// its name. Hubio's own agents don't get such a text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// The language it is in; none: English.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    /// Écrit à la demande de l'utilisateur : montré même si le réglage
    /// « Write the brief » est coupé.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asked: bool,
    /// The approvals that waited when it was written: once one is answered,
    /// what it says of them is no longer true.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approvals: Vec<RequestId>,
}

/// Hubio's last arrangement. The Home doesn't announce it (it is alive by
/// design): its menu shows it, with Undo and Don't do this again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeChange {
    pub summary: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    /// Ce qui a changé, bloc par bloc, en clair.
    pub details: Vec<String>,
    /// Les genres de blocs touchés (déplacés, redimensionnés, ajoutés, masqués).
    pub touched: Vec<String>,
    /// Les blocs épinglés laissés en place.
    #[serde(default)]
    pub pinned_untouched: usize,
    /// À la demande de l'utilisateur (pas de « Don't do this again »).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asked: bool,
    /// The agent outside Hubio that did it: its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub task: TaskId,
    pub op: String,
    pub at_ms: u64,
}

/// Quand Hubio est passé, et pourquoi il repassera.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeSchedule {
    /// Le dernier moment de la journée vu (`2026-12-14 evening`).
    #[serde(default)]
    pub moment: String,
    #[serde(default)]
    pub last_run_ms: u64,
    /// Le jour compté (`2026-12-14`) et les passages de ce jour.
    #[serde(default)]
    pub day: String,
    #[serde(default)]
    pub runs_today: u32,
    /// Un événement attend un passage (un thread attend, ou a fini).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_event: Option<String>,
    /// L'utilisateur a demandé un passage depuis le Home.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requested: bool,
    /// La tâche du dernier passage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskId>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HomeLayout {
    /// `None` : l'arrangement par défaut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<Vec<HomeBlock>>,
    #[serde(default)]
    pub arranged_by: ArrangedBy,
    #[serde(default)]
    pub updated_ms: u64,
    #[serde(default)]
    pub settings: HomeSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<Brief>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<HomeChange>,
    /// Les blocs que Hubio ne touche plus de lui-même (« Don't do this
    /// again »). L'utilisateur les rend (`set_home_settings`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hands_off: Vec<String>,
    #[serde(default)]
    pub schedule: HomeSchedule,
    /// The approvals that waited when `home_get` gave its facts to a task:
    /// the brief it then writes speaks of those, not of what waits once it
    /// is written.
    #[serde(skip)]
    pub(crate) facts_given: Option<(TaskId, Vec<RequestId>)>,
    /// The pass whose headline said nothing: told so once.
    #[serde(skip)]
    vague: Option<TaskId>,
    /// The pass whose greeting was sent back once for saying nothing of its
    /// own.
    #[serde(skip)]
    plain: Option<TaskId>,
}

fn check(blocks: &[HomeBlock]) -> anyhow::Result<()> {
    anyhow::ensure!(
        blocks.len() <= MAX_BLOCKS,
        "a Home has at most {MAX_BLOCKS} blocks"
    );
    let mut seen = BTreeSet::new();
    for b in blocks {
        anyhow::ensure!(
            !b.kind.is_empty()
                && b.kind.len() <= MAX_KIND
                && b.kind
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')),
            "invalid block kind: {:?}",
            b.kind
        );
        anyhow::ensure!(seen.insert(&b.kind), "block {} appears twice", b.kind);
    }
    Ok(())
}

/// Qui touche au Home.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Un passage de Hubio de lui-même : les réglages s'appliquent.
    Pass,
    /// Hubio, à la demande de l'utilisateur dans sa conversation.
    Asked,
}

/// Ce qu'un passage de Hubio peut changer.
#[derive(Debug, Clone, Copy)]
struct Allowed<'a> {
    move_blocks: bool,
    add_hide: bool,
    hands_off: &'a [String],
}

fn size_name(s: BlockSize) -> &'static str {
    match s {
        BlockSize::S => "S",
        BlockSize::M => "M",
        BlockSize::L => "L",
    }
}

fn block_name<'a>(kinds: &'a [Kind], kind: &'a str) -> &'a str {
    kind_info(kinds, kind).map_or(kind, |k| k.name.as_str())
}

/// Les blocs arrangés, ce qui a changé (en clair), les genres touchés.
type Arranged = (Vec<HomeBlock>, Vec<String>, Vec<String>);

/// Vérifie l'arrangement que propose Hubio et le rend, épingles comprises,
/// avec ce qui a changé (en clair) et les genres touchés.
fn agent_arrangement(
    before: &[HomeBlock],
    asked: &[hubio_tools::home::Block],
    allowed: Allowed<'_>,
    kinds: &[Kind],
) -> Result<Arranged, String> {
    let block_name = |kind: &str| block_name(kinds, kind).to_owned();
    let mut after = Vec::with_capacity(asked.len());
    for b in asked {
        let Some(info) = kind_info(kinds, &b.kind) else {
            return Err(format!(
                "unknown block “{}”: the kinds are {}",
                b.kind,
                kinds
                    .iter()
                    .map(|k| k.kind.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        };
        let size = BlockSize::parse(&b.size)
            .filter(|s| info.sizes.contains(s))
            .ok_or_else(|| {
                format!(
                    "“{}” can't be size {:?}: allowed {}",
                    b.kind,
                    b.size,
                    info.sizes
                        .iter()
                        .map(|s| size_name(*s))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?;
        let pinned = before.iter().any(|o| o.kind == b.kind && o.pinned);
        after.push(HomeBlock {
            kind: b.kind.clone(),
            size,
            pinned,
        });
    }
    check(&after).map_err(|e| e.to_string())?;
    // Les épingles, et les blocs que l'utilisateur a mis hors de portée :
    // même place, même taille.
    for (i, b) in before.iter().enumerate() {
        let fixed = b.pinned || allowed.hands_off.contains(&b.kind);
        if !fixed {
            continue;
        }
        let why = if b.pinned {
            "is pinned"
        } else {
            "is one the user asked you to leave alone"
        };
        match after.iter().position(|a| a.kind == b.kind) {
            None => return Err(format!("“{}” {why}: keep it on the Home", b.kind)),
            Some(j) if j != i => {
                return Err(format!(
                    "“{}” {why}: it must stay at position {} (it is at {} in your list)",
                    b.kind,
                    i + 1,
                    j + 1
                ));
            }
            Some(j) if after[j].size != b.size => {
                return Err(format!(
                    "“{}” {why}: keep its size {}",
                    b.kind,
                    size_name(b.size)
                ));
            }
            _ => {}
        }
    }
    for a in &after {
        if allowed.hands_off.contains(&a.kind) && !before.iter().any(|b| b.kind == a.kind) {
            return Err(format!(
                "“{}” is one the user asked you to leave alone: don't add it",
                a.kind
            ));
        }
    }
    // Ce qui a changé.
    let mut details = Vec::new();
    let mut touched = Vec::new();
    let common_before: Vec<&str> = before
        .iter()
        .filter(|b| after.iter().any(|a| a.kind == b.kind))
        .map(|b| b.kind.as_str())
        .collect();
    let common_after: Vec<&str> = after
        .iter()
        .filter(|a| before.iter().any(|b| b.kind == a.kind))
        .map(|a| a.kind.as_str())
        .collect();
    let mut moved = false;
    let mut added_hidden = false;
    for (j, a) in after.iter().enumerate() {
        match before.iter().position(|b| b.kind == a.kind) {
            None => {
                added_hidden = true;
                touched.push(a.kind.clone());
                details.push(format!("{} added", block_name(&a.kind)));
            }
            Some(i) => {
                let rank_b = common_before.iter().position(|k| *k == a.kind);
                let rank_a = common_after.iter().position(|k| *k == a.kind);
                let size_changed = before[i].size != a.size;
                let up = rank_a < rank_b;
                let down = rank_a > rank_b;
                if size_changed || up || down {
                    moved = true;
                }
                // Un bloc poussé vers le bas par un autre qui monte n'a
                // pas été choisi : « Don't do this again » ne le fige pas.
                if size_changed || up {
                    touched.push(a.kind.clone());
                }
                if up {
                    details.push(format!("{} moved up", block_name(&a.kind)));
                } else if down && j + 1 == after.len() && i + 1 != before.len() {
                    details.push(format!("{} moved down", block_name(&a.kind)));
                }
                if size_changed {
                    details.push(format!(
                        "{} made {}",
                        block_name(&a.kind),
                        if (a.size as u8) > (before[i].size as u8) {
                            "bigger"
                        } else {
                            "smaller"
                        }
                    ));
                }
            }
        }
    }
    for b in before {
        if !after.iter().any(|a| a.kind == b.kind) {
            added_hidden = true;
            touched.push(b.kind.clone());
            details.push(format!("{} hidden", block_name(&b.kind)));
        }
    }
    if touched.is_empty() && !moved {
        return Err(
            "this is the Home as it already is: nothing to change, don't call home_arrange".into(),
        );
    }
    if moved && !allowed.move_blocks {
        return Err("the user doesn't let you move or resize blocks on your own (Home settings): don't move any".into());
    }
    if added_hidden && !allowed.add_hide {
        return Err("the user doesn't let you add or hide blocks on your own (Home settings): keep the same blocks".into());
    }
    Ok((after, details, touched))
}

/// L'heure locale de la machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    /// 0 = dimanche.
    pub weekday: u32,
}

impl LocalTime {
    pub fn at(ms: u64) -> Self {
        use chrono::{Datelike, TimeZone, Timelike};
        let t = chrono::Local
            .timestamp_millis_opt(ms as i64)
            .single()
            .unwrap_or_else(chrono::Local::now);
        Self {
            year: t.year(),
            month: t.month(),
            day: t.day(),
            hour: t.hour(),
            minute: t.minute(),
            weekday: t.weekday().num_days_from_sunday(),
        }
    }

    /// Le moment de la journée.
    pub fn moment(&self) -> &'static str {
        match self.hour {
            5..=11 => "morning",
            12..=17 => "afternoon",
            18..=22 => "evening",
            _ => "night",
        }
    }

    pub fn weekend(&self) -> bool {
        self.weekday == 0 || self.weekday == 6
    }

    pub fn day_key(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn describe(&self) -> String {
        const DAYS: [&str; 7] = [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ];
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        format!(
            "{} {} {} {}, {:02}:{:02} ({}{})",
            DAYS[self.weekday as usize % 7],
            self.day,
            MONTHS[(self.month as usize + 11) % 12],
            self.year,
            self.hour,
            self.minute,
            self.moment(),
            if self.weekend() { ", weekend" } else { "" }
        )
    }
}

/// The start of each word, to know the same things again: "invoices" is about
/// an invoice.
fn word_starts(text: &str) -> BTreeSet<String> {
    crate::catalog::fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4)
        .map(|w| w.chars().take(5).collect())
        .collect()
}

/// The line under the greeting without a hello of its own, nor the name: the
/// page says both just above.
fn without_hello(line: &str, name: Option<&str>) -> String {
    const HELLOS: &[&str] = &[
        "good morning",
        "good afternoon",
        "good evening",
        "good night",
        "hello",
        "hi",
        "hey",
        "welcome back",
        "bonjour",
        "bonsoir",
        "bonne nuit",
        "salut",
    ];
    // What follows `start`, when it is a whole word there.
    let after = |text: &str, start: &str| -> Option<String> {
        let mut rest = text.chars();
        for want in start.chars() {
            if !rest.next()?.to_lowercase().eq(want.to_lowercase()) {
                return None;
            }
        }
        let rest = rest.as_str();
        (!rest.starts_with(char::is_alphanumeric)).then(|| {
            rest.trim_start_matches(|c: char| c.is_whitespace() || ",.!:;–—-".contains(c))
                .to_owned()
        })
    };
    let line = line.trim();
    let Some(mut rest) = HELLOS.iter().find_map(|h| after(line, h)) else {
        return line.to_owned();
    };
    if let Some(r) = name.and_then(|n| after(&rest, n)) {
        rest = r;
    }
    let mut chars = rest.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

impl Core {
    /// Lit `<dir>/home.json`. Appelée par `open_state`.
    pub(crate) fn load_home(&mut self, dir: &Path) {
        let path = dir.join(STATE_FILE);
        self.home = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        self.home_path = Some(path);
    }

    fn save_home(&self) -> anyhow::Result<()> {
        let Some(path) = &self.home_path else {
            return Ok(());
        };
        crate::files::write_atomic(path, &serde_json::to_vec_pretty(&self.home)?)?;
        Ok(())
    }

    /// Les genres de blocs du Home : les genres fixes, puis le widget de
    /// chaque app activée qui en publie un (table `[widget]`).
    pub(crate) fn home_kinds(&self) -> Vec<Kind> {
        let mut kinds = fixed_kinds();
        for (id, m) in &self.components {
            let Some(w) = &m.preview else { continue };
            if m.kind != hubio_manifest::Kind::App || !self.is_enabled(id) {
                continue;
            }
            kinds.push(Kind {
                kind: format!("{WIDGET_KIND}{id}"),
                name: format!("{} widget", m.name),
                shows: w.label.clone(),
                sizes: WIDGET_SIZES,
            });
        }
        // Son nom a été écrit par un agent (peut-être d'après des données
        // privées ou le Web) : les agents n'en voient qu'un nom neutre.
        for id in self.user_widgets.0.keys() {
            kinds.push(Kind {
                kind: format!("{MY_WIDGET_KIND}{id}"),
                name: "A widget of yours".into(),
                shows: "a widget Hubio made".into(),
                sizes: WIDGET_SIZES,
            });
        }
        kinds
    }

    /// L'importance qu'un widget se donne maintenant (0 à 1), si son app en
    /// a dit une qui court encore. Seul ce nombre va aux agents, jamais la
    /// carte.
    pub(crate) fn widget_relevance(&self, kind: &str, now: u64) -> Option<f64> {
        let card = match kind.strip_prefix(MY_WIDGET_KIND) {
            Some(id) => &self.user_widgets.0.get(id)?.card,
            None => {
                let app: ComponentId = kind.strip_prefix(WIDGET_KIND)?.parse().ok()?;
                &self.app_previews.0.get(&app)?.card
            }
        };
        // Périmée ou en erreur : elle ne compte plus.
        if card.error.is_some() || card.expires_ms.is_some_and(|t| t <= now) {
            return None;
        }
        let r = card.relevance.as_ref()?;
        // Un chiffre après la virgule : assez pour ranger, et l'app ne fait
        // pas passer de texte aux agents par ce nombre.
        r.until
            .is_none_or(|t| t > now)
            .then_some((r.score * 10.0).round() / 10.0)
    }

    /// Les widgets que le Home peut montrer, pour l'interface : `{kind, app,
    /// name, label, card, updated_ms}` (`card` nul tant que l'app n'en a pas
    /// donné). Jamais pour les agents : la carte vient de l'app.
    fn home_widgets(&self) -> Vec<Value> {
        self.home_kinds()
            .into_iter()
            .filter_map(|k| {
                if let Some(id) = k.kind.strip_prefix(MY_WIDGET_KIND) {
                    let w = self.user_widgets.0.get(id)?;
                    return Some(json!({
                        "kind": k.kind, "app": null, "name": w.name, "label": w.name,
                        "card": w.card, "updated_ms": w.updated_ms, "request": w.request,
                    }));
                }
                let app = k.kind.strip_prefix(WIDGET_KIND)?.to_owned();
                let view = self.preview_view(&app, None)?;
                Some(json!({
                    "kind": k.kind, "app": app, "name": k.name, "label": view["label"],
                    "card": view["card"], "updated_ms": view["updated_ms"],
                }))
            })
            .collect()
    }

    /// Les blocs montrés : ceux enregistrés, sinon ceux par défaut.
    /// Les blocs du Home. Le widget d'une app désactivée ou supprimée est
    /// laissé de côté : ni montré aux agents, ni gardé au prochain rangement
    /// (sinon un bloc épinglé qu'aucun agent ne peut nommer bloquerait tout).
    pub(crate) fn home_blocks(&self) -> Vec<HomeBlock> {
        let mut blocks = self.home.blocks.clone().unwrap_or_else(default_blocks);
        let widget = |k: &str| k.starts_with(WIDGET_KIND) || k.starts_with(MY_WIDGET_KIND);
        if blocks.iter().any(|b| widget(&b.kind)) {
            let kinds = self.home_kinds();
            blocks.retain(|b| !widget(&b.kind) || kind_info(&kinds, &b.kind).is_some());
        }
        blocks
    }

    pub fn get_home_layout(&self) -> Value {
        let mut v = json!(self.home);
        // L'état du dernier passage, pour l'interface (« Arranging… »).
        if let Some(obj) = v.as_object_mut() {
            obj.insert("widgets".into(), json!(self.home_widgets()));
            // Who the greeting is for (Settings › Profile).
            obj.insert("user_name".into(), json!(self.user_name()));
            let last = self.home.schedule.task.and_then(|t| self.tasks.get(&t));
            obj.insert(
                "last_run".into(),
                json!(last.map(|t| json!({"task": t.id, "state": t.state}))),
            );
        }
        v
    }

    /// L'utilisateur arrange son Home ; `None` revient à l'arrangement par défaut.
    /// Pose un bloc à la fin du Home sans en faire un arrangement : ni
    /// `arranged_by` ni l'arrangement en attente de Hubio ne changent (un
    /// widget que Hubio vient de faire, W4). `false` : le Home est plein.
    pub(crate) fn home_append_block(&mut self, block: HomeBlock) -> anyhow::Result<bool> {
        let mut blocks = self.home.blocks.clone().unwrap_or_else(default_blocks);
        if blocks.iter().any(|b| b.kind == block.kind) {
            return Ok(true);
        }
        if blocks.len() >= MAX_BLOCKS {
            return Ok(false);
        }
        blocks.push(block);
        check(&blocks)?;
        self.home.blocks = Some(blocks);
        self.save_home()?;
        Ok(true)
    }

    /// Retire le bloc d'un genre, s'il y est, de la même façon.
    pub(crate) fn home_remove_kind(&mut self, kind: &str) -> anyhow::Result<()> {
        if let Some(blocks) = &mut self.home.blocks
            && blocks.iter().any(|b| b.kind == kind)
        {
            blocks.retain(|b| b.kind != kind);
            self.save_home()?;
        }
        Ok(())
    }

    pub fn set_home_layout(&mut self, blocks: Option<Vec<HomeBlock>>) -> anyhow::Result<Value> {
        if let Some(b) = &blocks {
            check(b)?;
        }
        self.home.arranged_by = if blocks.is_some() {
            ArrangedBy::User
        } else {
            ArrangedBy::Default
        };
        self.home.blocks = blocks;
        self.home.updated_ms = now_ms();
        // L'arrangement de Hubio annoncé n'est plus celui à l'écran.
        self.home.change = None;
        self.save_home()?;
        Ok(self.get_home_layout())
    }

    /// Les réglages « Let Hubio arrange my Home », et `hands_off` rendu
    /// vide (`clear_hands_off`).
    pub fn set_home_settings(
        &mut self,
        arrange: Option<bool>,
        move_blocks: Option<bool>,
        add_hide: Option<bool>,
        brief: Option<bool>,
        clear_hands_off: bool,
    ) -> anyhow::Result<Value> {
        let s = &mut self.home.settings;
        if let Some(v) = arrange {
            s.arrange = v;
        }
        if let Some(v) = move_blocks {
            s.move_blocks = v;
        }
        if let Some(v) = add_hide {
            s.add_hide = v;
        }
        if let Some(v) = brief {
            s.brief = v;
        }
        if clear_hands_off {
            self.home.hands_off.clear();
        }
        self.audit(
            "user",
            json!({"type": "home_settings", "settings": self.home.settings, "hands_off": self.home.hands_off}),
        )?;
        self.save_home()?;
        Ok(self.get_home_layout())
    }

    /// La réponse de l'utilisateur sur le Home : `undo` (défaire
    /// l'arrangement annoncé), `keep` (le garder), `stop` (le défaire et ne
    /// plus toucher à ces blocs), `undo_brief` (rendre le brief d'avant),
    /// `refresh` (demander un passage maintenant).
    pub fn home_respond(&mut self, action: &str) -> anyhow::Result<Value> {
        match action {
            "undo" | "stop" => {
                let change =
                    self.home.change.clone().ok_or_else(|| {
                        anyhow::anyhow!("there is no arrangement of Hubio's to undo")
                    })?;
                let (ok, message) = self.undo_op("user", change.task, &change.op)?;
                anyhow::ensure!(ok, "{message}");
                if action == "stop" && !change.asked {
                    for k in change.touched {
                        if !self.home.hands_off.contains(&k) {
                            self.home.hands_off.push(k);
                        }
                    }
                }
                self.home.change = None;
                self.save_home()?;
            }
            "undo_brief" => {
                let brief = self
                    .home
                    .brief
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("there is no brief to undo"))?;
                let (ok, message) = self.undo_op("user", brief.task, &brief.op)?;
                anyhow::ensure!(ok, "{message}");
            }
            "refresh" => {
                anyhow::ensure!(
                    self.home.settings.arrange,
                    "turn on “Let Hubio arrange my Home” first"
                );
                let agent: ComponentId = HOME_AGENT.parse().expect("identifiant valide");
                anyhow::ensure!(
                    self.components.contains_key(&agent) && self.is_enabled(&agent),
                    "Hubio's Home agent ({HOME_AGENT}) is missing or turned off (Components)"
                );
                self.home.schedule.requested = true;
                self.save_home()?;
                anyhow::ensure!(
                    self.home_tick(now_ms())?.is_some(),
                    "Hubio is already arranging the Home"
                );
            }
            other => {
                anyhow::bail!("unknown action {other}: undo, stop, undo_brief or refresh")
            }
        }
        self.audit("user", json!({"type": "home_respond", "action": action}))?;
        Ok(self.get_home_layout())
    }

    /// Défait l'opération `op` de la tâche `task`, par son entrée
    /// d'annulation (la même que `changes_undo`).
    fn undo_op(&mut self, actor: &str, task: TaskId, op: &str) -> anyhow::Result<(bool, String)> {
        let change = self
            .changes_of(task, false)
            .into_iter()
            .find(|c| c.op == op)
            .ok_or_else(|| anyhow::anyhow!("this change is no longer in the journal"))?;
        if change.undone {
            return Ok((true, "already undone".into()));
        }
        let entry = change
            .undo
            .clone()
            .ok_or_else(|| anyhow::anyhow!("this change can't be undone"))?;
        if let Some(why) = self.home_undo_blocked(&entry) {
            return Ok((false, why));
        }
        self.undo_entry(actor, task, op, &entry)
    }

    /// Qui touche au Home : un passage de Hubio (l'agent du Home, sur une
    /// tâche que le cœur a lancée), ou Hubio dans sa conversation, à la
    /// demande de l'utilisateur (une réponse, pas un thread ni un réveil).
    /// Personne d'autre : un autre agent qui déclarerait `home:…` est
    /// refusé ici.
    fn home_mode(&self, caller: &ComponentId, task: TaskId) -> Result<Mode, ToolError> {
        let t = self
            .tasks
            .get(&task)
            .ok_or_else(|| ToolError::Failed(format!("unknown task {task}")))?;
        let pass = t.purpose.as_deref() == Some(HOME_PURPOSE);
        match caller.as_str() {
            HOME_AGENT if pass => Ok(Mode::Pass),
            crate::components::NATIVE_AGENT
                if !pass && t.parent.is_none() && t.wake.is_none() && t.message.is_none() =>
            {
                Ok(Mode::Asked)
            }
            // The user turned it on for this agent (Settings › Connected
            // agents), and asked it something in its own app.
            _ if self.is_connected(caller) => Ok(Mode::Asked),
            _ => Err(ToolError::Invalid(
                "only Hubio changes the Home: when the user asks it, or on its own passes".into(),
            )),
        }
    }

    /// The name of a caller outside Hubio, to say who did it.
    pub(crate) fn outside_name(&self, caller: &ComponentId) -> Option<String> {
        self.is_connected(caller)
            .then(|| self.components.get(caller).map(|m| m.name.clone()))
            .flatten()
    }

    // ---- Les outils des agents ----

    /// `home_get` : ce que Hubio doit savoir pour arranger le Home et
    /// écrire le brief.
    pub(crate) fn home_get_tool(
        &mut self,
        caller: &ComponentId,
        task: TaskId,
    ) -> Result<ToolRun, ToolError> {
        let now = now_ms();
        let local = LocalTime::at(now);
        let scheduled = self.home_mode(caller, task)? == Mode::Pass;
        let s = self.home.settings;
        let blocks = self.home_blocks();
        let kinds = self.home_kinds();
        let shown: Vec<Value> = blocks
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let mut v = json!({"position": i + 1, "kind": b.kind, "name": block_name(&kinds, &b.kind), "size": size_name(b.size),
                       "pinned": b.pinned, "leave_alone": scheduled && self.home.hands_off.contains(&b.kind)});
                if let Some(r) = self.widget_relevance(&b.kind, now) {
                    v["relevant_now"] = json!(r);
                }
                if self.home_block_empty(&b.kind) {
                    v["nothing_to_show"] = json!(true);
                }
                v
            })
            .collect();
        // Un widget : le nom de l'app et ce qu'il montre (son `label`),
        // jamais sa carte.
        let available: Vec<Value> = kinds
            .iter()
            .map(|k| {
                let v = json!({"kind": k.kind, "name": k.name, "shows": k.shows,
                       "sizes": k.sizes.iter().map(|s| size_name(*s)).collect::<Vec<_>>(),
                       "on_home": blocks.iter().any(|b| b.kind == k.kind)});
                v
            })
            .collect();
        let may = if self.is_connected(caller) {
            let write = self.components.get(caller).is_some_and(|m| {
                self.visible_tools(m)
                    .iter()
                    .any(|t| t == hubio_tools::home::ARRANGE_TOOL)
            });
            json!({"move_and_resize": write, "add_and_hide": write, "write_brief": write,
                   "note": "only what the user asks for; pinned blocks never move"})
        } else if scheduled {
            json!({"move_and_resize": s.move_blocks, "add_and_hide": s.add_hide, "write_brief": s.brief})
        } else {
            json!({"move_and_resize": true, "add_and_hide": true, "write_brief": true,
                   "note": "the user asked you: do what they asked; pinned blocks still never move"})
        };
        let outside = self.is_connected(caller);
        let kept = if outside {
            self.kept_hubs()
        } else {
            Vec::new()
        };
        let waiting = self.waiting_requests();
        // Its words come from the user's files: only for a pass that may know
        // them.
        let hold = |b: &Brief| b.private && !(scheduled && self.hubs_told());
        let brief = self.home.brief.as_ref().map(|b| {
            if b.by.is_some() && !outside {
                return json!({"written": ago(now, b.updated_ms),
                       "note": "written by an agent outside Hubio: not shown"});
            }
            if !kept.is_empty() {
                return json!({"written": ago(now, b.updated_ms),
                       "note": "not shown: it may tell about a hub kept on this machine"});
            }
            let mut v = if hold(b) {
                json!({"headline": "(written from what the user's files say: not told)",
                       "written": ago(now, b.updated_ms)})
            } else {
                json!({"headline": b.headline, "subline": b.subline, "greeting": b.greeting, "points": b.points,
                       "written": ago(now, b.updated_ms)})
            };
            if b.lang.as_deref().unwrap_or("en") != self.writes_in() {
                v["out_of_date"] = json!("it is not in the language of write_in: write it again");
            } else if b.approvals.iter().any(|r| !waiting.contains(r)) {
                v["out_of_date"] = json!(
                    "an approval it was written with is answered: the user no longer sees it"
                );
            }
            v
        });
        let mut facts = self.home_facts(now, &kept);
        if !scheduled && let Some(hubs) = facts["hubs"].as_array_mut() {
            // A conversation has its own rules on what it may know: what the
            // files of the hubs say is for the Home's passes.
            for h in hubs.iter_mut().filter_map(Value::as_object_mut) {
                h.remove("now");
            }
        }
        let told = facts["hubs"]
            .as_array()
            .is_some_and(|l| l.iter().any(|h| !h["now"].is_null()))
            || self
                .home
                .brief
                .as_ref()
                .is_some_and(|b| b.private && !hold(b));
        let output = json!({
            "now": local.describe(),
            "write_in": self.writes_in(),
            "blocks": shown,
            "grid": "Blocks fill a 9-column grid in order: S = 3 columns, M = 6 columns, L = 6 columns on two rows. The threads card on the right is always there.",
            "available": available,
            "you_may": may,
            "arranged_by": self.home.arranged_by.name(),
            "brief": brief,
            "facts": facts,
        });
        self.home.facts_given = Some((task, waiting));
        Ok(ToolRun {
            output: output.to_string(),
            labels: crate::protocol::Labels {
                private: told || outside,
                ..Default::default()
            },
            undo: None,
        })
    }

    /// A block that has nothing to show yet: Hubio doesn't bring it forward.
    fn home_block_empty(&self, kind: &str) -> bool {
        match kind {
            "hubs" => self.hubs.hubs.values().all(|h| h.archived),
            "agenda" => {
                self.agenda.items.iter().all(|i| i.done_ms.is_some())
                    && self
                        .calendar_count(now_ms(), now_ms() + 7 * 86_400_000)
                        .unwrap_or(0)
                        == 0
            }
            "pickup" | "recent" | "continue" => self.recent.uses.is_empty(),
            "game" => {
                let there = |home: cap_std::fs::Dir| {
                    [
                        ".local/share/Steam/steamapps",
                        ".steam/steam/steamapps",
                        ".steam/root/steamapps",
                    ]
                    .iter()
                    .any(|p| home.symlink_metadata(p).is_ok_and(|m| m.is_dir()))
                };
                !self.user_home().is_ok_and(there)
            }
            _ => false,
        }
    }

    fn waiting_requests(&self) -> Vec<RequestId> {
        self.requests
            .iter()
            .filter(|(_, (_, s))| matches!(s, crate::protocol::RequestState::Pending { .. }))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Les faits d'un brief : threads (avec leur avancement), ce qui attend
    /// l'utilisateur, hubs. Rien de ce que les agents ont lu ou écrit :
    /// seulement ce que l'utilisateur et Hubio ont dit (les sujets des
    /// threads) et l'état que tient le cœur. `kept`: hubs to leave out.
    fn home_facts(&self, now: u64, kept: &[crate::connections::KeptHub]) -> Value {
        let left_out = |id: &str| kept.iter().any(|k| k.is(id));
        let native: ComponentId = crate::components::NATIVE_AGENT
            .parse()
            .expect("identifiant valide");
        let mut roots: Vec<&crate::core::Task> = self
            .tasks
            .values()
            .filter(|t| t.follows.is_none() && !t.description.is_empty())
            .filter(|t| {
                t.parent
                    .and_then(|p| self.tasks.get(&p))
                    .is_some_and(|p| p.agent.as_ref() == Some(&native))
            })
            .filter(|t| !t.hub.as_ref().is_some_and(|h| left_out(h.as_str())))
            .collect();
        roots.sort_by_key(|t| std::cmp::Reverse(t.id));
        let threads: Vec<Value> = roots
            .into_iter()
            .take(12)
            .map(|t| {
                let current = self.current_turn(t.id).unwrap_or(t);
                let done = current
                    .todo
                    .iter()
                    .filter(|i| i.status == TodoStatus::Done)
                    .count();
                let steps =
                    (!current.todo.is_empty()).then(|| format!("{done}/{}", current.todo.len()));
                let last_ms = self
                    .thread_turns(t.id)
                    .iter()
                    .map(|x| x.last_ts_ms())
                    .max()
                    .unwrap_or(0);
                // Le sujet est écrit par la tâche de Hubio qui a lancé le
                // thread, avant que le thread ne lise quoi que ce soit : il
                // porte les étiquettes de cette tâche. Privé ou non fiable,
                // il ne sort pas (l'agent du Home peut appeler un modèle du
                // nuage) ; ce que le thread a lu depuis n'y est pas.
                let labels = t
                    .parent
                    .and_then(|p| self.tasks.get(&p))
                    .map(|p| p.labels)
                    .unwrap_or_default();
                let about = if labels.private || labels.untrusted {
                    "(a private thread)".to_owned()
                } else {
                    crate::app_context::without_viewing(&t.description)
                        .chars()
                        .take(140)
                        .collect::<String>()
                };
                json!({
                    "thread": t.id,
                    "about": about,
                    "status": self.thread_status(current),
                    "steps": steps,
                    "hub": t.hub.as_ref().map(|h| self.hub_name(h)),
                    "last_activity": ago(now, last_ms),
                })
            })
            .collect();
        let approvals = self.waiting_requests().len();
        let mut hubs: Vec<&crate::hubs::Hub> = self
            .hubs
            .hubs
            .values()
            .filter(|h| !h.archived && !left_out(h.id.as_str()))
            .collect();
        hubs.sort_by_key(|h| std::cmp::Reverse(h.updated_ms));
        // The most pressing first: one that is late is told, however long ago
        // the user opened it.
        let presses: std::collections::BTreeMap<String, (i64, String)> = hubs
            .iter()
            .filter_map(|h| Some((h.id.to_string(), self.hub_presses(&h.id, now)?)))
            .collect();
        hubs.sort_by_key(|h| presses.get(h.id.as_str()).map_or(i64::MAX, |p| p.0));
        let start_here: Vec<Value> = hubs
            .iter()
            .filter_map(|h| Some(json!({"hub": h.id, "fact": presses.get(h.id.as_str())?.1})))
            .take(4)
            .collect();
        let hubs: Vec<Value> = hubs
            .into_iter()
            .take(8)
            .map(|h| {
                let mut v = json!({"hub": h.id, "name": h.name});
                if let Some(now) = self.hub_glance_told(&h.id) {
                    v["now"] = now;
                }
                v
            })
            .collect();
        json!({
            "start_here": start_here,
            "approvals_waiting": approvals,
            "agenda": self.agenda_facts(now, &self.kept_hubs()),
            "for_the_greeting": self.greeting_facts(now, &self.kept_hubs()),
            "something_is_late": self.hubs_late(),
            "threads": threads,
            "hubs": hubs,
        })
    }

    /// `home_arrange`.
    pub(crate) fn home_arrange_tool(
        &mut self,
        caller: &ComponentId,
        task: TaskId,
        op: &str,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let a = ArrangeArgs::parse(args)?;
        let scheduled = self.home_mode(caller, task)? == Mode::Pass;
        let s = self.home.settings;
        if scheduled && !s.arrange {
            return Err(ToolError::Invalid(
                "the user turned off “Let Hubio arrange my Home”: change nothing".into(),
            ));
        }
        let before = self.home_blocks();
        let no_hands_off: Vec<String> = Vec::new();
        let allowed = if scheduled {
            Allowed {
                move_blocks: s.move_blocks,
                add_hide: s.add_hide,
                hands_off: &self.home.hands_off,
            }
        } else {
            Allowed {
                move_blocks: true,
                add_hide: true,
                hands_off: &no_hands_off,
            }
        };
        let (after, details, touched) =
            agent_arrangement(&before, &a.blocks, allowed, &self.home_kinds())
                .map_err(ToolError::Invalid)?;
        // An empty block brought forward pushes away one that says something.
        for (i, b) in after.iter().enumerate() {
            if !self.home_block_empty(&b.kind) {
                continue;
            }
            let forward = match before.iter().position(|o| o.kind == b.kind) {
                None => true,
                Some(was) => {
                    let ahead = |list: &[HomeBlock], at: usize| -> Vec<String> {
                        list[..at].iter().map(|o| o.kind.clone()).collect()
                    };
                    let now_ahead = ahead(&after, i);
                    b.size.rank() > before[was].size.rank()
                        || ahead(&before, was).iter().any(|k| {
                            !now_ahead.contains(k)
                                && !self.home_block_empty(k)
                                && after.iter().any(|o| o.kind == *k)
                        })
                }
            };
            if forward {
                return Err(ToolError::Invalid(format!(
                    "{} has nothing to show yet: leave it where it is, lower, or out",
                    b.kind
                )));
            }
        }
        let at = now_ms().max(self.home.updated_ms + 1);
        let undo = UndoEntry::HomeLayoutRestore {
            blocks: self.home.blocks.as_ref().map(|b| json!(b)),
            arranged_by: self.home.arranged_by.name().into(),
            to_ms: at,
        };
        let pinned_untouched = before.iter().filter(|b| b.pinned).count();
        self.home.blocks = Some(after);
        self.home.arranged_by = if self.is_connected(caller) {
            ArrangedBy::Agent
        } else {
            ArrangedBy::Hubio
        };
        self.home.updated_ms = at;
        self.home.change = Some(HomeChange {
            summary: a.summary.trim().to_owned(),
            reason: a.reason.trim().to_owned(),
            details: details.clone(),
            touched,
            pinned_untouched,
            asked: !scheduled,
            by: self.outside_name(caller),
            task,
            op: op.to_owned(),
            at_ms: at,
        });
        self.save_home()
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        let _ = self.audit(
            caller.as_str(),
            json!({"type": "home_arranged", "task": task, "summary": a.summary, "details": details}),
        );
        Ok(ToolRun {
            output: json!({"ok": true, "changed": details,
            "note": "Nothing announces it: the user finds it in the Home's menu, with Undo."})
            .to_string(),
            labels: crate::protocol::Labels::default(),
            undo: Some(undo),
        })
    }

    /// Does this text name something: of these others, a hub or the agenda?
    fn names_something(&self, text: &str, others: &[&str]) -> bool {
        let said = word_starts(text);
        let names = |other: &str| !said.is_disjoint(&word_starts(other));
        others.iter().any(|o| names(o))
            || self.hubs.hubs.values().any(|h| names(&h.name))
            || self.agenda.items.iter().any(|i| names(&i.title))
    }

    fn headline_names(&self, a: &BriefArgs) -> bool {
        let points: Vec<&str> = a.points.iter().map(|p| p.text.as_str()).collect();
        self.names_something(&a.headline, &points)
    }

    /// `home_brief`.
    pub(crate) fn home_brief_tool(
        &mut self,
        caller: &ComponentId,
        task: TaskId,
        op: &str,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let a = BriefArgs::parse(args)?;
        let s = self.home.settings;
        let scheduled = self.home_mode(caller, task)? == Mode::Pass;
        if scheduled && !(s.arrange && s.brief) {
            return Err(ToolError::Invalid(
                "the user doesn't let you write the brief on your own (Home settings)".into(),
            ));
        }
        for p in &a.points {
            if let Some(h) = &p.hub
                && !self.hubs.hubs.contains_key(h)
            {
                return Err(ToolError::Invalid(format!(
                    "{h} is not a hub: use the ids home_get gives"
                )));
            }
            if let Some(t) = p.thread {
                let known = self.tasks.get(&t).is_some_and(|x| self.is_thread(x));
                if !known {
                    return Err(ToolError::Invalid(format!(
                        "{t} is not a thread: use the thread numbers home_get gives"
                    )));
                }
            }
        }
        let now = now_ms();
        let at = now.max(self.home.brief.as_ref().map_or(0, |b| b.updated_ms + 1));
        let previous = self.home.brief.as_ref().map(|b| json!(b));
        let approvals = match &self.home.facts_given {
            Some((given, approvals)) if *given == task => approvals.clone(),
            _ => self.waiting_requests(),
        };
        // A thread that went well is in the card beside: on its own passes,
        // Hubio doesn't repeat it here.
        let over = |p: &hubio_tools::home::BriefPoint| {
            scheduled
                && p.thread.is_some_and(|t| {
                    self.tasks
                        .get(&t)
                        .map(|x| self.current_turn(t).unwrap_or(x))
                        .is_some_and(|x| self.thread_status(x) == "done")
                })
        };
        // A point that names a hub is about it, said or not.
        let about = |p: &hubio_tools::home::BriefPoint| {
            p.hub.clone().or_else(|| {
                let named = |h: &&crate::hubs::Hub| {
                    p.thread.is_none()
                        && !h.archived
                        && !h.name.is_empty()
                        && p.text.contains(&h.name)
                };
                self.hubs.hubs.values().find(named).map(|h| h.id.clone())
            })
        };
        let late = self.hubs_late();
        if scheduled
            && late
            && approvals.is_empty()
            && self.home.vague != Some(task)
            && !self.headline_names(&a)
        {
            self.home.vague = Some(task);
            return Err(ToolError::Invalid(
                "the headline names nothing of what is late. No greeting, no wish: say the most                  pressing thing itself (the first of start_here: who to call, what to send), then                  call home_brief again"
                    .into(),
            ));
        }
        let mut greeting = without_hello(&a.greeting, self.user_name().as_deref());
        // A word that could be said to anybody is no greeting, and small models
        // leave it out: once more, from what is true today, else the page says
        // hello alone.
        if scheduled && !self.names_something(&greeting, &[]) {
            let facts = self.greeting_facts(now, &self.kept_hubs());
            if !facts.is_empty() && self.home.plain != Some(task) {
                self.home.plain = Some(task);
                return Err(ToolError::Invalid(format!(
                    "the greeting is missing, or could be said to anybody. Say one of these in it, \
                     named, in one short friendly sentence of your own, in the language of \
                     write_in: {}. Then call home_brief again with the rest unchanged",
                    facts.join("; ")
                )));
            }
            greeting.clear();
        }
        self.home.brief = Some(Brief {
            headline: a.headline.trim().to_owned(),
            private: self.tasks.get(&task).is_some_and(|t| t.labels.private),
            // Not while something is late.
            subline: if late && a.subline.to_lowercase().contains("on track") {
                String::new()
            } else {
                a.subline.trim().to_owned()
            },
            greeting,
            points: a
                .points
                .iter()
                .filter(|p| !over(p))
                .map(|p| BriefPoint {
                    text: match about(p) {
                        Some(h) => without_name(&p.text, &self.hub_name(&h)),
                        None => p.text.trim().to_owned(),
                    },
                    thread: p.thread.map(|t| self.thread_root(t).unwrap_or(t)),
                    first: about(p).and_then(|h| self.hub_first(&h)),
                    hub: about(p),
                    waiting: p.waiting,
                })
                .collect(),
            updated_ms: at,
            moment: LocalTime::at(now).moment().to_owned(),
            task,
            op: op.to_owned(),
            by: self.outside_name(caller),
            lang: (!self.is_connected(caller)).then(|| self.writes_in()),
            asked: !scheduled,
            approvals,
        });
        self.save_home()
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        let _ = self.audit(
            caller.as_str(),
            json!({"type": "home_brief", "task": task, "headline": a.headline, "points": a.points.len()}),
        );
        Ok(ToolRun {
            output:
                json!({"ok": true, "note": "The brief is on the Home now, in the Today block."})
                    .to_string(),
            labels: crate::protocol::Labels::default(),
            undo: Some(UndoEntry::HomeBriefRestore {
                brief: previous,
                to_ms: at,
            }),
        })
    }

    // ---- Annulation ----

    /// Pourquoi une entrée du Home ne se défait pas maintenant.
    pub(crate) fn home_undo_blocked(&self, entry: &UndoEntry) -> Option<String> {
        match entry {
            UndoEntry::HomeLayoutRestore { to_ms, .. } if self.home.updated_ms != *to_ms => {
                Some("the Home was arranged again since: left as it is".into())
            }
            UndoEntry::HomeBriefRestore { to_ms, .. }
                if self.home.brief.as_ref().map(|b| b.updated_ms) != Some(*to_ms) =>
            {
                Some("a newer brief was written since: left as it is".into())
            }
            _ => None,
        }
    }

    /// Défait une entrée du Home.
    pub(crate) fn home_undo(&mut self, entry: &UndoEntry) -> anyhow::Result<String> {
        if let Some(why) = self.home_undo_blocked(entry) {
            anyhow::bail!(why);
        }
        match entry {
            UndoEntry::HomeLayoutRestore {
                blocks,
                arranged_by,
                ..
            } => {
                self.home.blocks = match blocks {
                    Some(v) => Some(serde_json::from_value(v.clone())?),
                    None => None,
                };
                self.home.arranged_by =
                    serde_json::from_value(json!(arranged_by)).unwrap_or_default();
                self.home.updated_ms = now_ms().max(self.home.updated_ms + 1);
                self.home.change = None;
                self.save_home()?;
                Ok("the Home is arranged as it was".into())
            }
            UndoEntry::HomeBriefRestore { brief, .. } => {
                self.home.brief = match brief {
                    Some(v) => Some(serde_json::from_value(v.clone())?),
                    None => None,
                };
                self.save_home()?;
                Ok(if self.home.brief.is_some() {
                    "the previous brief is back".into()
                } else {
                    "the brief was taken off the Home".into()
                })
            }
            _ => anyhow::bail!("not a change to the Home"),
        }
    }

    /// Le changement en clair.
    pub(crate) fn describe_home_change(entry: &UndoEntry) -> Option<String> {
        match entry {
            UndoEntry::HomeLayoutRestore { .. } => Some("arranged the Home".into()),
            UndoEntry::HomeBriefRestore { .. } => Some("wrote the Home's brief".into()),
            _ => None,
        }
    }

    // ---- Quand Hubio passe ----

    /// Un événement qui mérite un passage : un thread attend l'utilisateur,
    /// ou a fini.
    pub(crate) fn home_note_event(&mut self, what: &str) {
        if self.home.settings.arrange && self.home.schedule.pending_event.is_none() {
            self.home.schedule.pending_event = Some(what.to_owned());
            let _ = self.save_home();
        }
    }

    /// Lance un passage de Hubio sur le Home s'il est temps. Appelée toutes
    /// les quelques secondes par le serveur, et quand l'utilisateur demande
    /// un passage. Rend la tâche créée.
    pub fn home_tick(&mut self, now: u64) -> anyhow::Result<Option<TaskId>> {
        let agent: ComponentId = HOME_AGENT.parse().expect("identifiant valide");
        if !self.components.contains_key(&agent) || !self.is_enabled(&agent) {
            return Ok(None);
        }
        if !self.home.settings.arrange {
            return Ok(None);
        }
        let sched = &self.home.schedule;
        let requested = sched.requested;
        // Un passage en cours n'en lance pas un autre ; trop vieux, il est
        // arrêté (il attend sans doute quelque chose qui ne viendra pas).
        let previous = sched
            .task
            .filter(|t| self.tasks.get(t).is_some_and(|t| !t.state.is_terminal()));
        if previous.is_some() && now.saturating_sub(sched.last_run_ms) < RUN_TIMEOUT_MS {
            if requested {
                self.home.schedule.requested = false;
                self.save_home()?;
            }
            return Ok(None);
        }
        let local = LocalTime::at(now);
        let moment_key = format!("{} {}", local.day_key(), local.moment());
        let since = now.saturating_sub(sched.last_run_ms);
        let held = since < MIN_GAP_MS || self.rests(now);
        // A busy day never costs the brief of the evening: only what happens
        // in between is counted.
        let full = sched.day == local.day_key() && sched.runs_today >= MAX_RUNS_PER_DAY;
        let reason = if requested {
            Some("the user asked for it from the Home".to_owned())
        } else if held {
            None
        } else if sched.moment != moment_key && local.moment() != "night" {
            Some(format!("it's {} now", local.moment()))
        } else if let Some(e) = &sched.pending_event
            && !full
            && since >= EVENT_GAP_MS
        {
            Some(e.clone())
        } else {
            None
        };
        let Some(reason) = reason else {
            return Ok(None);
        };
        let s = self.home.settings;
        let mut may = Vec::new();
        if s.move_blocks {
            may.push("move and resize blocks");
        }
        if s.add_hide {
            may.push("add and hide blocks");
        }
        if s.brief {
            may.push("write the brief");
        }
        if may.is_empty() {
            may.push("only look (the user turned everything off)");
        }
        if let Some(old) = previous {
            self.emit(old, "task_cancelled", json!({}))?;
            self.audit(
                "hubiod",
                json!({"type": "task_cancelled", "task": old, "why": "Home pass timed out"}),
            )?;
        }
        let description = format!(
            "Refresh the user's Home ({reason}; {}). You may {}. Call home_get, then write the brief \
             if it is out of date, and arrange the blocks only if it helps right now. \
             Then say in one line what you did.{}",
            local.describe(),
            may.join(", "),
            self.write_it_in()
        );
        let id = self.next_task;
        let limits = self.reply_budget();
        let hash = self.journal.put_blob(&description)?;
        self.emit(
            id,
            "task_created",
            json!({"description": blob_ref(&hash), "budget": limits.actions, "limits": limits,
                   "agent": agent, "purpose": HOME_PURPOSE}),
        )?;
        self.audit(
            "hubiod",
            json!({"type": "task_created", "task": id, "description": description, "budget": limits.actions,
                   "limits": limits, "agent": agent, "purpose": HOME_PURPOSE}),
        )?;
        if self.hubs_told() {
            self.emit(id, "cloud_consent", json!({"untrusted": false}))?;
        }
        let sched = &mut self.home.schedule;
        if sched.day != local.day_key() {
            sched.day = local.day_key();
            sched.runs_today = 0;
        }
        if !requested {
            sched.runs_today += 1;
        }
        sched.moment = moment_key;
        sched.last_run_ms = now;
        sched.pending_event = None;
        sched.requested = false;
        sched.task = Some(id);
        self.save_home()?;
        Ok(Some(id))
    }
}

/// « il y a 3 min », pour les agents.
fn ago(now: u64, ms: u64) -> String {
    if ms == 0 {
        return "unknown".into();
    }
    let m = now.saturating_sub(ms) / 60_000;
    match m {
        0 => "just now".into(),
        1..=59 => format!("{m} min ago"),
        60..=1439 => format!("{} h ago", m / 60),
        _ => format!("{} days ago", m / 1440),
    }
}

/// "Café Nour: send her two ideas": the page names the hub beside the point.
fn without_name(text: &str, hub: &str) -> String {
    let text = text.trim();
    let rest = text
        .strip_prefix(hub)
        .and_then(|r| r.trim_start().strip_prefix(':'))
        .map(str::trim)
        .filter(|r| !r.is_empty());
    let Some(rest) = rest else {
        return text.to_owned();
    };
    let mut c = rest.chars();
    c.next()
        .map(|first| first.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hubio_tools::home::Block as Asked;

    fn agent_arrangement_t(
        before: &[HomeBlock],
        asked: &[Asked],
        allowed: Allowed<'_>,
    ) -> Result<Arranged, String> {
        agent_arrangement(before, asked, allowed, &fixed_kinds())
    }

    fn block(kind: &str) -> HomeBlock {
        HomeBlock {
            kind: kind.into(),
            size: BlockSize::M,
            pinned: false,
        }
    }

    fn six_blocks() -> Vec<HomeBlock> {
        ["today", "pickup", "recent", "game", "hubs", "continue"]
            .map(|kind| HomeBlock {
                size: if kind == "today" {
                    BlockSize::L
                } else {
                    BlockSize::S
                },
                ..block(kind)
            })
            .to_vec()
    }

    fn asked(list: &[(&str, &str)]) -> Vec<Asked> {
        list.iter()
            .map(|(k, s)| Asked {
                kind: (*k).into(),
                size: (*s).into(),
            })
            .collect()
    }

    const ALL: Allowed<'static> = Allowed {
        move_blocks: true,
        add_hide: true,
        hands_off: &[],
    };

    #[test]
    fn a_point_does_not_name_its_hub_twice() {
        let of = |t| without_name(t, "Café Nour");
        assert_eq!(of("Café Nour: send her two ideas"), "Send her two ideas");
        assert_eq!(of("Call Café Nour: no answer"), "Call Café Nour: no answer");
        assert_eq!(of("Café Nour:"), "Café Nour:");
    }

    #[test]
    fn a_valid_arrangement() {
        assert!(check(&[block("today"), block("hubs")]).is_ok());
        assert!(check(&[block("today"), block("today")]).is_err());
        assert!(check(&[block("<script>")]).is_err());
        assert!(check(&[]).is_ok());
        let many: Vec<_> = (0..30).map(|i| block(&format!("b{i}"))).collect();
        assert!(check(&many).is_err());
    }

    #[test]
    fn hubio_leaves_pinned_blocks_alone() {
        let mut before = six_blocks();
        before[3].pinned = true; // game, en 4e place
        // Le jeu monte : refusé, il est épinglé.
        let up = asked(&[
            ("game", "S"),
            ("today", "L"),
            ("pickup", "S"),
            ("recent", "S"),
            ("hubs", "S"),
            ("continue", "S"),
        ]);
        let e = agent_arrangement_t(&before, &up, ALL).unwrap_err();
        assert!(e.contains("pinned"), "{e}");
        // Les hubs montent, le jeu reste en 4e place : permis.
        let ok = asked(&[
            ("hubs", "S"),
            ("today", "L"),
            ("pickup", "S"),
            ("game", "S"),
            ("recent", "S"),
            ("continue", "S"),
        ]);
        let (after, details, touched) = agent_arrangement_t(&before, &ok, ALL).unwrap();
        assert!(after[3].pinned);
        assert!(details.iter().any(|d| d == "Hubs moved up"), "{details:?}");
        assert!(!touched.contains(&"game".to_string()));
        // Le masquer : refusé.
        let hidden = asked(&[("today", "L"), ("pickup", "S"), ("recent", "S")]);
        assert!(agent_arrangement_t(&before, &hidden, ALL).is_err());
    }

    #[test]
    fn hubio_respects_the_settings() {
        let before = six_blocks();
        let moved = asked(&[
            ("game", "M"),
            ("today", "L"),
            ("pickup", "S"),
            ("recent", "S"),
            ("hubs", "S"),
            ("continue", "S"),
        ]);
        let no_move = Allowed {
            move_blocks: false,
            ..ALL
        };
        assert!(agent_arrangement_t(&before, &moved, no_move).is_err());
        let hidden = asked(&[
            ("today", "L"),
            ("pickup", "S"),
            ("recent", "S"),
            ("game", "S"),
            ("hubs", "S"),
        ]);
        let no_hide = Allowed {
            add_hide: false,
            ..ALL
        };
        assert!(agent_arrangement_t(&before, &hidden, no_hide).is_err());
        let (_, details, _) = agent_arrangement_t(&before, &hidden, no_move).unwrap();
        assert_eq!(details, ["Continue hidden"]);
        // Rien ne change : refusé.
        let same = asked(&[
            ("today", "L"),
            ("pickup", "S"),
            ("recent", "S"),
            ("game", "S"),
            ("hubs", "S"),
            ("continue", "S"),
        ]);
        assert!(agent_arrangement_t(&before, &same, ALL).is_err());
        // Une taille non permise, un genre inconnu : refusés.
        let big = asked(&[("pickup", "L")]);
        assert!(agent_arrangement_t(&before, &big, ALL).is_err());
        let unknown = asked(&[("weather", "S")]);
        assert!(agent_arrangement_t(&before, &unknown, ALL).is_err());
        // Un bloc hors de portée : il ne bouge pas et ne revient pas.
        let off = vec!["game".to_string()];
        let leave = Allowed {
            hands_off: &off,
            ..ALL
        };
        assert!(agent_arrangement_t(&before, &moved, leave).is_err());
    }

    #[test]
    fn parts_of_the_day() {
        let t = |hour| LocalTime {
            year: 2026,
            month: 12,
            day: 14,
            hour,
            minute: 0,
            weekday: 1,
        };
        assert_eq!(t(7).moment(), "morning");
        assert_eq!(t(13).moment(), "afternoon");
        assert_eq!(t(19).moment(), "evening");
        assert_eq!(t(23).moment(), "night");
        assert_eq!(t(2).moment(), "night");
        assert!(
            t(19)
                .describe()
                .starts_with("Monday 14 December 2026, 19:00 (evening")
        );
    }

    // ---- Avec le cœur ----

    use std::path::Path;

    use crate::audit::AuditLog;
    use crate::identity::Peer;
    use crate::journal::DEFAULT_RETENTION;
    use crate::policy::Policy;

    fn open(dir: &Path) -> Core {
        let home = dir.join("home");
        std::fs::create_dir_all(home.join(".local/share/Steam/steamapps")).unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.set_home(&home).unwrap();
        core.open_state(dir.join("state"), DEFAULT_RETENTION)
            .unwrap();
        core
    }

    fn run(core: &mut Core, peer: &Peer, method: &str, params: Value) -> Result<Value, String> {
        let request = if params == json!({}) {
            json!({"method": method})
        } else {
            json!({"method": method, "params": params})
        };
        let r = core.handle_as(peer, serde_json::from_value(request).unwrap());
        if r.ok {
            Ok(r.result.unwrap())
        } else {
            Err(r.error.unwrap())
        }
    }

    fn user(core: &mut Core, method: &str, params: Value) -> Value {
        run(core, &Peer::User, method, params).unwrap()
    }

    fn tool(core: &mut Core, agent: &str, task: u64, op: &str, name: &str, args: Value) -> Value {
        run(
            core,
            &Peer::Agent(agent.parse().unwrap()),
            "call_tool",
            json!({"task": task, "op": op, "name": name, "arguments": args, "reason": "test"}),
        )
        .unwrap()
    }

    fn ok(out: &Value) -> bool {
        out["status"] == "done" && out["output"]["is_error"] != true
    }

    const HUBIO: &str = "org.hubio.assistant";

    fn order(core: &mut Core) -> Vec<String> {
        let h = user(core, "get_home_layout", json!({}));
        h["blocks"]
            .as_array()
            .map(|b| {
                b.iter()
                    .map(|x| x["kind"].as_str().unwrap().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn games_first() -> Value {
        json!({"blocks": [
            {"kind": "game", "size": "M"}, {"kind": "today", "size": "L"}, {"kind": "agenda", "size": "S"}, {"kind": "pickup", "size": "S"},
            {"kind": "hubs", "size": "M"}, {"kind": "recent", "size": "S"}],
            "summary": "Moved Games up", "reason": "It's Friday evening"})
    }

    #[test]
    fn a_headline_names_the_thing() {
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path());
        let said = |headline: &str| {
            let a = json!({"headline": headline, "points": [{"text": "Relancer les factures d'Alma Studio"}]});
            core.headline_names(&BriefArgs::parse(&a).unwrap())
        };
        assert!(!said("It's Christmas Eve."));
        assert!(!said("Bonne soirée !"));
        assert!(said("La facture d'Alma est en retard."));
    }

    /// À la demande de l'utilisateur, Hubio lit le Home, écrit le brief et
    /// l'arrange ; l'utilisateur défait l'arrangement depuis le Home, Hubio
    /// défait le brief par changes_undo.
    #[test]
    fn hubio_arranges_home_and_writes_the_brief() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = open(dir.path());
        let t = user(
            &mut core,
            "create_task",
            json!({"description": "update the Home brief", "agent": HUBIO}),
        )["id"]
            .as_u64()
            .unwrap();
        let got = tool(&mut core, HUBIO, t, "1", "home_get", json!({}));
        assert!(ok(&got), "{got}");
        let text = got.to_string();
        assert!(text.contains("approvals_waiting"), "{text}");
        let brief = tool(
            &mut core,
            HUBIO,
            t,
            "2",
            "home_brief",
            json!({"headline": "All quiet.", "subline": "Nothing is running.",
                   "greeting": "Good evening! The night is yours.", "points": []}),
        );
        assert!(ok(&brief), "{brief}");
        // It speaks of what waited when it read the facts, even if the user
        // answered before it was written.
        assert_eq!(
            core.home.brief.as_ref().unwrap().approvals,
            Vec::<RequestId>::new()
        );
        core.home.facts_given = Some((t, vec![7]));
        let late = tool(
            &mut core,
            HUBIO,
            t,
            "2b",
            "home_brief",
            json!({"headline": "One thread is waiting.", "points": []}),
        );
        assert!(ok(&late), "{late}");
        assert_eq!(core.home.brief.as_ref().unwrap().approvals, vec![7]);
        let undone = tool(
            &mut core,
            HUBIO,
            t,
            "2c",
            "changes_undo",
            json!({"changes": [format!("{t}:2b")]}),
        );
        assert!(ok(&undone), "{undone}");
        let arranged = tool(&mut core, HUBIO, t, "3", "home_arrange", games_first());
        assert!(ok(&arranged), "{arranged}");
        let h = user(&mut core, "get_home_layout", json!({}));
        assert_eq!(h["arranged_by"], "hubio");
        assert_eq!(h["brief"]["headline"], "All quiet.");
        assert_eq!(h["brief"]["greeting"], "The night is yours.");
        assert_eq!(h["change"]["summary"], "Moved Games up");
        assert_eq!(h["change"]["details"][0], "Game in progress moved up");
        // Undo sur le Home : l'arrangement par défaut revient.
        user(&mut core, "home_respond", json!({"action": "undo"}));
        let h = user(&mut core, "get_home_layout", json!({}));
        assert!(h.get("blocks").is_none(), "{h}");
        assert_eq!(h["arranged_by"], "default");
        assert!(h.get("change").is_none());
        // Hubio défait son brief.
        let listed = tool(&mut core, HUBIO, t, "4", "changes_list", json!({}));
        let content = listed.to_string();
        assert!(content.contains("wrote the Home's brief"), "{content}");
        let id = format!("{t}:2");
        let undone = tool(
            &mut core,
            HUBIO,
            t,
            "5",
            "changes_undo",
            json!({"changes": [id]}),
        );
        assert!(ok(&undone), "{undone}");
        let h = user(&mut core, "get_home_layout", json!({}));
        assert!(h.get("brief").is_none(), "{h}");
    }

    #[test]
    fn a_greeting_for_anybody_goes_back_once_then_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = open(dir.path());
        user(
            &mut core,
            "agenda_save",
            json!({"item": {"kind": "event", "title": "Interview with Lumen",
                   "at_ms": crate::core::now_ms() + 9 * 24 * 3_600_000u64}}),
        );
        let now = (0..24)
            .map(|h| crate::core::now_ms() + h * 3_600_000)
            .find(|&ms| LocalTime::at(ms).moment() != "night")
            .unwrap();
        let t = core.home_tick(now).unwrap().expect("a pass");
        let brief = |g: &str| json!({"headline": "All quiet.", "greeting": g, "points": []});
        let mut say = |op: &str, g: &str| {
            let out = tool(&mut core, HOME_AGENT, t, op, "home_brief", brief(g));
            (out, core.home.brief.as_ref().map(|b| b.greeting.clone()))
        };
        let (out, kept) = say("1", "A quiet evening to rest.");
        assert!(!ok(&out) && kept.is_none(), "{out}");
        assert!(out.to_string().contains("Interview with Lumen"), "{out}");
        let (out, kept) = say("2", "A quiet evening to rest.");
        assert!(ok(&out), "{out}");
        assert_eq!(kept.as_deref(), Some(""));
        let own = "Free days ahead until the interview with Lumen.";
        let (_, kept) = say("3", own);
        assert_eq!(kept.as_deref(), Some(own));
    }

    #[test]
    fn the_line_under_the_greeting_does_not_say_hello_again() {
        let clean = |l: &str| without_hello(l, Some("Maxence"));
        assert_eq!(
            clean("Bonsoir Maxence, c'est le réveillon."),
            "C'est le réveillon."
        );
        assert_eq!(
            clean("Good evening, Maxence. Élise is waiting."),
            "Élise is waiting."
        );
        assert_eq!(
            clean("Hiking tomorrow: early night?"),
            "Hiking tomorrow: early night?"
        );
        assert_eq!(
            clean("Maxence has a free evening"),
            "Maxence has a free evening"
        );
        assert_eq!(clean("Hello!"), "");
    }

    /// Une épingle ne bouge jamais, même à la demande.
    #[test]
    fn a_pinned_block_does_not_move() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = open(dir.path());
        user(
            &mut core,
            "set_home_layout",
            json!({"blocks": [{"kind": "today", "size": "L", "pinned": true}, {"kind": "game", "size": "S"}]}),
        );
        let t = user(
            &mut core,
            "create_task",
            json!({"description": "x", "agent": HUBIO}),
        )["id"]
            .as_u64()
            .unwrap();
        let out = tool(
            &mut core,
            HUBIO,
            t,
            "1",
            "home_arrange",
            json!({"blocks": [{"kind": "game", "size": "M"}, {"kind": "today", "size": "L"}], "summary": "Games up"}),
        );
        assert!(!ok(&out), "{out}");
        assert!(out.to_string().contains("pinned"), "{out}");
        assert_eq!(order(&mut core), ["today", "game"]);
        let out = tool(
            &mut core,
            HUBIO,
            t,
            "2",
            "home_arrange",
            json!({"blocks": [{"kind": "today", "size": "L"}, {"kind": "game", "size": "M"}], "summary": "Game bigger"}),
        );
        assert!(ok(&out), "{out}");
        let h = user(&mut core, "get_home_layout", json!({}));
        assert_eq!(h["blocks"][0]["pinned"], true);
    }

    /// Le cœur lance Hubio sur le Home quand c'est le moment, une fois ; le
    /// passage respecte les réglages ; « Don't do this again » met les blocs
    /// touchés hors de portée.
    #[test]
    fn hubio_passes_over_home() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = open(dir.path());
        // Nothing starts by itself at night: the next hour that isn't, so that
        // the test passes at any time.
        let now = (0..24)
            .map(|h| crate::core::now_ms() + h * 3_600_000)
            .find(|&ms| LocalTime::at(ms).moment() != "night")
            .unwrap();
        let t = core.home_tick(now).unwrap().expect("un passage");
        assert_eq!(core.task(t).unwrap().purpose.as_deref(), Some(HOME_PURPOSE));
        assert_eq!(
            core.task(t).unwrap().agent.as_ref().unwrap().as_str(),
            HOME_AGENT
        );
        // Pas de second passage tant que le premier travaille.
        assert_eq!(core.home_tick(now + 60_000).unwrap(), None);
        // Le passage ne peut pas déplacer si l'utilisateur ne le permet pas.
        user(&mut core, "set_home_settings", json!({"move": false}));
        let out = tool(&mut core, HOME_AGENT, t, "1", "home_arrange", games_first());
        assert!(!ok(&out), "{out}");
        user(&mut core, "set_home_settings", json!({"move": true}));
        let out = tool(&mut core, HOME_AGENT, t, "2", "home_arrange", games_first());
        assert!(ok(&out), "{out}");
        // It isn't announced: the Home is alive by design.
        let pulse = user(&mut core, "pulse_view", json!({"open_apps": []}));
        assert!(!pulse.to_string().contains("arranged your Home"), "{pulse}");
        // « Don't do this again » : défait, et le jeu est hors de portée.
        user(&mut core, "home_respond", json!({"action": "stop"}));
        let h = user(&mut core, "get_home_layout", json!({}));
        assert_eq!(h["hands_off"], json!(["game"]), "{h}");
        assert!(h.get("blocks").is_none());
        let out = tool(&mut core, HOME_AGENT, t, "3", "home_arrange", games_first());
        assert!(!ok(&out), "{out}");
        // Mais Hubio, à la demande de l'utilisateur, peut encore.
        let mine = user(
            &mut core,
            "create_task",
            json!({"description": "games up", "agent": HUBIO}),
        )["id"]
            .as_u64()
            .unwrap();
        let out = tool(&mut core, HUBIO, mine, "1", "home_arrange", games_first());
        assert!(ok(&out), "{out}");
        // Un autre agent ne touche pas au Home, même s'il le déclarait ;
        // l'agent du Home non plus hors d'un passage.
        let other = user(
            &mut core,
            "create_task",
            json!({"description": "x", "agent": HOME_AGENT}),
        )["id"]
            .as_u64()
            .unwrap();
        let out = tool(&mut core, HOME_AGENT, other, "1", "home_get", json!({}));
        assert!(!ok(&out), "{out}");
        // « Arrange now » pendant un passage : refusé, rien de lancé.
        assert!(
            run(
                &mut core,
                &Peer::User,
                "home_respond",
                json!({"action": "refresh"})
            )
            .is_err()
        );
        user(&mut core, "cancel_task", json!({"task": t}));
        user(&mut core, "home_respond", json!({"action": "refresh"}));
        let h = user(&mut core, "get_home_layout", json!({}));
        assert_ne!(h["schedule"]["task"], json!(t), "{h}");
        // The model's limit of the day is reached: nothing by itself for a
        // while, then again.
        let next = core.home.schedule.task.unwrap();
        user(&mut core, "cancel_task", json!({"task": next}));
        let later = now + 3_600_000 * 7;
        let day = (0..24)
            .map(|h| later + h * 3_600_000)
            .find(|&ms| LocalTime::at(ms).moment() != "night")
            .unwrap();
        // A full day still gets the brief of its evening, not one more event.
        let sched = &mut core.home.schedule;
        sched.day = LocalTime::at(day).day_key();
        sched.runs_today = MAX_RUNS_PER_DAY;
        sched.moment = format!("{} {}", sched.day, LocalTime::at(day).moment());
        sched.pending_event = Some("a thread is done".into());
        (sched.last_run_ms, sched.task) = (0, None);
        assert_eq!(core.home_tick(day).unwrap(), None);
        core.home.schedule.moment = "before".into();
        let more = core.home_tick(day).unwrap().expect("the evening's");
        user(&mut core, "cancel_task", json!({"task": more}));
        core.home.schedule.last_run_ms = 0;
        core.cloud_limit("429: requests per day limit exceeded", day);
        assert!(core.rests(day + 59 * 60_000) && !core.rests(day + 61 * 60_000));
        core.home.schedule.moment.clear();
        assert_eq!(core.home_tick(day).unwrap(), None);
        // Réglage coupé : plus aucun passage, même demandé.
        user(&mut core, "set_home_settings", json!({"arrange": false}));
        assert_eq!(core.home_tick(now + 3_600_000 * 7).unwrap(), None);
        assert!(
            run(
                &mut core,
                &Peer::User,
                "home_respond",
                json!({"action": "refresh"})
            )
            .is_err()
        );
        // Hubio ne confie pas de thread à l'agent du Home.
        let agents = tool(&mut core, HUBIO, mine, "2", "agents_list", json!({}));
        assert!(!agents.to_string().contains(HOME_AGENT), "{agents}");
    }
}
