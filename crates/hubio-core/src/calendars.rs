//! The calendars the user already has (Google, Apple, Outlook, a club, a
//! school…), shown in the agenda and read only.
//!
//! A calendar is an iCalendar address, or an `.ics` file of the user. The
//! core reads it again on its own ([`EVERY_MS`]) through `hubio-webd`, which
//! refuses the machine and the local network, and keeps the last text read
//! in `<state>/calendars/<id>.ics`: without a network, the agenda is still
//! there.
//!
//! - **The address is a secret**: whoever has it reads the calendar. It
//!   stays in `<state>/calendars.json` (the core's account only): the
//!   interface gets the site's name, the agents and the audit nothing.
//! - **The events come from outside**: anyone can send an invitation. An
//!   agent that reads them ([`Core::calendar_facts`]) has its task marked,
//!   and Hubio is first told only how many there are.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use hubio_tools::HomePath;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, now_ms};
use crate::ical;
use crate::protocol::{AgendaMark, CalendarAction};

const STATE_FILE: &str = "calendars.json";
const TEXTS: &str = "calendars";
const MAX_CALENDARS: usize = 20;
/// Bytes of an `.ics` file, as hubio-webd's limit for an address.
const MAX_BYTES: u64 = 3 * 1024 * 1024;

const MINUTE: u64 = 60_000;
const DAY: u64 = 24 * 60 * MINUTE;
/// A calendar is read again after this long.
const EVERY_MS: u64 = 30 * MINUTE;
/// … or this long after a failure.
const RETRY_MS: u64 = 5 * MINUTE;
/// What is shown: from some weeks ago to a little over a year ahead.
const BEFORE_MS: u64 = 62 * DAY;
const AFTER_MS: u64 = 400 * DAY;
/// An event is said this long before it starts, as those of the agenda.
const LEAD_MS: u64 = 10 * MINUTE;
const STAYS_MS: u64 = 5 * MINUTE;

/// The colours a calendar may have: names of `ui/src/lib/palette.svelte.ts`.
const COLORS: &[&str] = &[
    "coral", "teal", "violet", "sky", "rose", "green", "graphite",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Address(String),
    /// `~/…/holidays.ics`
    File(String),
}

impl Source {
    fn read(text: &str) -> anyhow::Result<Self> {
        let text = text.trim();
        if text.starts_with("~/") {
            let path = HomePath::parse(text).map_err(|e| anyhow::anyhow!("{e}"))?;
            anyhow::ensure!(
                path.tilde().to_ascii_lowercase().ends_with(".ics"),
                "a calendar is an .ics file"
            );
            return Ok(Source::File(path.tilde()));
        }
        let address = match text.split_once("://") {
            Some((scheme, rest)) if ["webcal", "webcals"].contains(&scheme) => {
                format!("https://{rest}")
            }
            _ => text.to_owned(),
        };
        let rest = address.strip_prefix("https://").ok_or_else(|| {
            anyhow::anyhow!("give an address that starts with https:// or webcal://")
        })?;
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        anyhow::ensure!(
            address.len() <= 2_000
                && host.contains('.')
                && !address.contains(|c: char| c.is_whitespace() || c.is_control()),
            "this is not the address of a calendar"
        );
        Ok(Source::Address(address))
    }

    /// What may be shown of it.
    fn shown(&self) -> String {
        match self {
            Source::Address(url) => url
                .trim_start_matches("https://")
                .split(['/', '?', '#', ':'])
                .next()
                .unwrap_or("")
                .to_owned(),
            Source::File(path) => path.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Calendar {
    /// `c1`
    id: String,
    source: Source,
    /// The name the user gave; otherwise the calendar's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    color: String,
    #[serde(default)]
    hidden: bool,
    /// Its events are said ten minutes before.
    #[serde(default = "yes")]
    remind: bool,
    /// Last read well, last tried.
    #[serde(default)]
    read_ms: u64,
    #[serde(default)]
    tried_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip)]
    content: Arc<ical::Calendar>,
    /// What takes place around now ([`BEFORE_MS`], [`AFTER_MS`]).
    #[serde(skip)]
    times: Vec<ical::Time>,
}

fn yes() -> bool {
    true
}

impl Calendar {
    fn name(&self) -> String {
        self.name
            .clone()
            .or_else(|| self.content.name.clone())
            .unwrap_or_else(|| match &self.source {
                Source::Address(_) => self.source.shown(),
                Source::File(path) => path
                    .rsplit('/')
                    .next()
                    .unwrap_or(path)
                    .trim_end_matches(".ics")
                    .to_owned(),
            })
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Calendars {
    #[serde(default)]
    list: Vec<Calendar>,
    #[serde(default)]
    next: u64,
    /// The reminders the user answered: `c1:key`, and until when to be quiet.
    #[serde(default)]
    answered: BTreeMap<String, u64>,
    /// Taken off since the core started, to put back.
    #[serde(skip)]
    removed: Vec<(Calendar, Option<String>)>,
    /// Grows with every change of what is shown.
    #[serde(skip)]
    version: u64,
    #[serde(skip)]
    dir: Option<PathBuf>,
    #[serde(skip)]
    webd: Option<PathBuf>,
}

/// An event that Pulse says now.
pub(crate) struct Ringing {
    pub id: String,
    pub title: String,
    pub at_ms: u64,
    /// When it began to be shown.
    pub since_ms: u64,
}

/// A calendar to read again, out of the core's lock.
pub(crate) struct Due {
    id: String,
    source: Source,
    content: Arc<ical::Calendar>,
    webd: Option<PathBuf>,
    home: Option<cap_std::fs::Dir>,
}

impl Due {
    fn read(&self) -> Result<String, String> {
        match &self.source {
            Source::File(path) => {
                let home = self.home.as_ref().ok_or("no home folder")?;
                let path = HomePath::parse(path).map_err(|e| e.to_string())?;
                let gone = |e: std::io::Error| format!("the file can't be read: {e}");
                let meta = home.metadata(path.relative()).map_err(gone)?;
                if !meta.is_file() || meta.len() > MAX_BYTES {
                    return Err("this file is not a calendar".into());
                }
                let mut bytes = Vec::new();
                home.open(path.relative())
                    .and_then(|f| f.take(MAX_BYTES).read_to_end(&mut bytes))
                    .map_err(gone)?;
                Ok(String::from_utf8_lossy(&bytes).into_owned())
            }
            Source::Address(url) => {
                let socket = self.webd.as_ref().ok_or("the Web service is not running")?;
                ask_webd(socket, url)
            }
        }
    }
}

fn ask_webd(socket: &Path, url: &str) -> Result<String, String> {
    let away = |_| "the Web service can't be reached".to_owned();
    let stream = UnixStream::connect(socket).map_err(away)?;
    let limit = Some(Duration::from_secs(30));
    stream.set_read_timeout(limit).map_err(away)?;
    stream.set_write_timeout(limit).map_err(away)?;
    let line = json!({"method": "calendar", "params": {"url": url}});
    (&stream)
        .write_all(format!("{line}\n").as_bytes())
        .map_err(away)?;
    let mut answer = String::new();
    // Every byte of the text may be written as `\u001f`.
    BufReader::new(stream.take(MAX_BYTES * 6 + 1024))
        .read_line(&mut answer)
        .map_err(|_| "the Web service did not answer".to_owned())?;
    let v: Value = serde_json::from_str(&answer)
        .map_err(|_| "the Web service gave no readable answer".to_owned())?;
    match (v["ok"].as_bool(), v["result"].as_str()) {
        (Some(true), Some(text)) => Ok(text.to_owned()),
        _ => Err(v["error"].as_str().unwrap_or("it can't be read").to_owned()),
    }
}

fn lock(core: &Mutex<Core>) -> MutexGuard<'_, Core> {
    core.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the calendars that are due. Called every second or two by a thread
/// of the server: the network and the parsing hold nobody. `true` if
/// something changed.
pub(crate) fn read_due(core: &Mutex<Core>) -> bool {
    let due = lock(core).calendars_due(now_ms());
    let any = !due.is_empty();
    for calendar in due {
        let read = calendar.read().and_then(|text| {
            let content = ical::Calendar::read(&text).map_err(|e| match &calendar.source {
                Source::Address(_) if text.trim_start().starts_with('<') => {
                    "this address opens a Web page, not a calendar: copy the one “in iCal format”"
                        .to_owned()
                }
                _ => e,
            })?;
            Ok((text, Arc::new(content)))
        });
        let now = now_ms();
        // Not read: the days go by all the same in what was read before.
        let times = around(read.as_ref().map_or(&calendar.content, |(_, c)| c), now);
        if let Err(e) = lock(core).calendar_read(&calendar.id, read, times, now) {
            eprintln!("hubiod: calendar not kept: {e:#}");
        }
    }
    any
}

/// What takes place around now.
fn around(content: &ical::Calendar, now: u64) -> Vec<ical::Time> {
    content.times(now.saturating_sub(BEFORE_MS), now + AFTER_MS)
}

impl Core {
    /// Reads `<dir>/calendars.json` and the texts kept. Called by
    /// `open_state`.
    pub(crate) fn load_calendars(&mut self, dir: &Path) {
        let path = dir.join(STATE_FILE);
        let webd = self.calendars.webd.take();
        self.calendars = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                eprintln!("hubiod: calendars not readable ({e}): put aside");
                if let Err(e) = crate::files::set_aside(&path) {
                    eprintln!("hubiod: calendars not put aside: {e}");
                }
                Calendars::default()
            }),
            Err(_) => Calendars::default(),
        };
        let now = now_ms();
        for c in &mut self.calendars.list {
            let text = std::fs::read_to_string(dir.join(TEXTS).join(format!("{}.ics", c.id)));
            if let Some(content) = text.ok().and_then(|t| ical::Calendar::read(&t).ok()) {
                c.times = around(&content, now);
                c.content = Arc::new(content);
            }
        }
        self.calendars.webd = webd;
        self.calendars.dir = Some(dir.to_owned());
        // Not one the interface may have seen before a restart.
        self.calendars.version = now;
    }

    pub(crate) fn set_calendars_webd(&mut self, socket: PathBuf) {
        self.calendars.webd = Some(socket);
    }

    fn save_calendars(&mut self) -> anyhow::Result<()> {
        self.calendars.version += 1;
        if let Some(dir) = &self.calendars.dir {
            crate::files::write_atomic(
                &dir.join(STATE_FILE),
                &serde_json::to_vec_pretty(&self.calendars)?,
            )?;
        }
        Ok(())
    }

    fn keep_calendar_text(&self, id: &str, text: &str) -> anyhow::Result<()> {
        if let Some(dir) = &self.calendars.dir {
            let texts = dir.join(TEXTS);
            std::fs::create_dir_all(&texts)?;
            crate::files::write_atomic(&texts.join(format!("{id}.ics")), text.as_bytes())?;
        }
        Ok(())
    }

    fn calendar_mut(&mut self, id: &str) -> anyhow::Result<&mut Calendar> {
        self.calendars
            .list
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| anyhow::anyhow!("no calendar {id}"))
    }

    /// The calendars, for the user: never their address.
    pub(crate) fn calendars_view(&self) -> Value {
        json!({
            "version": self.calendars.version,
            "list": self.calendars.list.iter().map(|c| json!({
                "id": c.id,
                "name": c.name(),
                "from": c.source.shown(),
                "color": c.color,
                "hidden": c.hidden,
                "remind": c.remind,
                "read_ms": (c.read_ms > 0).then_some(c.read_ms),
                "reading": c.tried_ms == 0,
                "error": c.error,
            })).collect::<Vec<_>>(),
        })
    }

    pub(crate) fn calendars_do(&mut self, action: CalendarAction) -> anyhow::Result<Value> {
        let log = |id: &str, what: &str| json!({"type": "calendar", "calendar": id, "what": what});
        let (id, what) = match action {
            CalendarAction::Events => {
                let events: Vec<Value> = self
                    .calendars
                    .list
                    .iter()
                    .filter(|c| !c.hidden)
                    .flat_map(|c| {
                        c.times.iter().map(|t| {
                            let mut v = json!(t);
                            v["calendar"] = json!(c.id);
                            v
                        })
                    })
                    .collect();
                return Ok(json!({"version": self.calendars.version, "events": events}));
            }
            CalendarAction::Add { source } => {
                let source = Source::read(&source)?;
                let list = &self.calendars.list;
                anyhow::ensure!(
                    list.len() < MAX_CALENDARS,
                    "{MAX_CALENDARS} calendars at most"
                );
                if let Some(same) = list.iter().find(|c| c.source == source) {
                    anyhow::bail!("“{}” is already there", same.name());
                }
                let used = |color: &str| list.iter().filter(|c| c.color == color).count();
                let color = COLORS
                    .iter()
                    .min_by_key(|c| used(c))
                    .expect("there are colours");
                let color = (*color).to_owned();
                self.calendars.next += 1;
                let id = format!("c{}", self.calendars.next);
                self.calendars.list.push(Calendar {
                    id: id.clone(),
                    source,
                    name: None,
                    color,
                    hidden: false,
                    remind: true,
                    read_ms: 0,
                    tried_ms: 0,
                    error: None,
                    content: Arc::default(),
                    times: Vec::new(),
                });
                (id, "added")
            }
            CalendarAction::Change {
                id,
                name,
                color,
                hidden,
                remind,
            } => {
                if let Some(color) = &color {
                    anyhow::ensure!(COLORS.contains(&color.as_str()), "no colour “{color}”");
                }
                let c = self.calendar_mut(&id)?;
                if let Some(name) = name {
                    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                    anyhow::ensure!(name.chars().count() <= 60, "60 characters at most");
                    c.name = Some(name).filter(|n| !n.is_empty());
                }
                c.color = color.unwrap_or_else(|| c.color.clone());
                c.hidden = hidden.unwrap_or(c.hidden);
                c.remind = remind.unwrap_or(c.remind);
                (id, "changed")
            }
            CalendarAction::Read { id } => {
                self.calendar_mut(&id)?.tried_ms = 0;
                self.calendars.version += 1;
                return Ok(self.calendars_view());
            }
            CalendarAction::Remove { id } => {
                self.calendar_mut(&id)?;
                let at = self.calendars.list.iter().position(|c| c.id == id);
                let gone = self.calendars.list.remove(at.expect("just found"));
                let file = self
                    .calendars
                    .dir
                    .as_ref()
                    .map(|d| d.join(TEXTS).join(format!("{id}.ics")));
                let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
                if let Some(file) = file.filter(|_| text.is_some()) {
                    std::fs::remove_file(file)?;
                }
                self.calendars.removed.push((gone, text));
                (id, "removed")
            }
            CalendarAction::Restore { id } => {
                let at = self
                    .calendars
                    .removed
                    .iter()
                    .rposition(|(c, _)| c.id == id)
                    .ok_or_else(|| anyhow::anyhow!("this calendar can't be put back any more"))?;
                let (back, text) = self.calendars.removed.remove(at);
                if let Some(text) = &text {
                    self.keep_calendar_text(&id, text)?;
                }
                self.calendars.list.push(back);
                self.calendars
                    .list
                    .sort_by_key(|c| c.id[1..].parse::<u64>().unwrap_or(u64::MAX));
                (id, "restored")
            }
        };
        self.save_calendars()?;
        self.audit("user", log(&id, what))?;
        let mut view = self.calendars_view();
        view["id"] = json!(id);
        Ok(view)
    }

    /// The calendars whose turn it is.
    fn calendars_due(&self, now: u64) -> Vec<Due> {
        self.calendars
            .list
            .iter()
            .filter(|c| {
                let wait = if c.error.is_some() {
                    RETRY_MS
                } else {
                    EVERY_MS
                };
                // A clock put back does not stop the reading.
                c.tried_ms == 0 || now.abs_diff(c.tried_ms) >= wait
            })
            .map(|c| Due {
                id: c.id.clone(),
                source: c.source.clone(),
                content: Arc::clone(&c.content),
                webd: self.calendars.webd.clone(),
                home: self.user_home().ok(),
            })
            .collect()
    }

    fn calendar_read(
        &mut self,
        id: &str,
        read: Result<(String, Arc<ical::Calendar>), String>,
        times: Vec<ical::Time>,
        now: u64,
    ) -> anyhow::Result<()> {
        // Taken off in the meantime.
        let Ok(c) = self.calendar_mut(id) else {
            return Ok(());
        };
        c.tried_ms = now;
        c.times = times;
        match read {
            Ok((text, content)) => {
                c.content = content;
                c.read_ms = now;
                c.error = None;
                self.keep_calendar_text(id, &text)?;
            }
            // What was read before stays.
            Err(e) => c.error = Some(e.chars().take(300).collect()),
        }
        self.calendars
            .answered
            .retain(|_, until| *until + DAY > now);
        self.save_calendars()
    }

    // ---- Said on time ----

    pub(crate) fn calendars_ringing(&self, now: u64) -> Vec<Ringing> {
        self.calendars
            .list
            .iter()
            .filter(|c| c.remind && !c.hidden)
            .flat_map(|c| {
                c.times
                    .iter()
                    .filter(|t| !t.all_day)
                    .filter(|t| now + LEAD_MS >= t.at_ms && now < t.at_ms + STAYS_MS)
                    .map(|t| Ringing {
                        id: format!("{}:{}", c.id, t.key),
                        title: t.title.clone(),
                        at_ms: t.at_ms,
                        since_ms: t.at_ms.saturating_sub(LEAD_MS),
                    })
            })
            .filter_map(|r| match self.calendars.answered.get(&r.id) {
                Some(later) if now < *later => None,
                Some(later) => Some(Ringing {
                    since_ms: r.since_ms.max(*later),
                    ..r
                }),
                None => Some(r),
            })
            .collect()
    }

    /// Answers a reminder. The calendar itself is never changed.
    pub(crate) fn calendar_mark(
        &mut self,
        id: &str,
        mark: AgendaMark,
        minutes: Option<u32>,
    ) -> anyhow::Result<Value> {
        let now = now_ms();
        let until = match mark {
            AgendaMark::Dismiss => now + DAY,
            AgendaMark::Snooze => now + u64::from(minutes.unwrap_or(5).clamp(1, 24 * 60)) * MINUTE,
            _ => anyhow::bail!("this event is in another calendar: change it there"),
        };
        let known = self.calendars.list.iter().any(|c| {
            id.strip_prefix(&c.id)
                .and_then(|r| r.strip_prefix(':'))
                .is_some_and(|key| c.times.iter().any(|t| t.key == key))
        });
        anyhow::ensure!(known, "no event {id}");
        self.calendars.answered.insert(id.to_owned(), until);
        self.save_calendars()?;
        Ok(json!({"version": 0, "item": null}))
    }

    // ---- For the agents ----

    /// Those that take place before `until` and are not over.
    fn calendar_times(&self, now: u64, until: u64) -> Vec<(&Calendar, &ical::Time)> {
        let mut times: Vec<_> = self
            .calendars
            .list
            .iter()
            .filter(|c| !c.hidden)
            .flat_map(|c| c.times.iter().map(move |t| (c, t)))
            .filter(|(_, t)| t.at_ms < until && t.end_ms.max(t.at_ms + 1) > now)
            .collect();
        times.sort_by_key(|(_, t)| t.at_ms);
        times
    }

    /// How many events there are before `until`, without a word of theirs.
    /// `None`: no calendar.
    pub(crate) fn calendar_count(&self, now: u64, until: u64) -> Option<usize> {
        self.calendars
            .list
            .iter()
            .any(|c| !c.hidden)
            .then(|| self.calendar_times(now, until).len())
    }

    /// The times already taken between two others, without a word of theirs.
    /// Whole days take none.
    pub(crate) fn calendar_taken(
        &self,
        from: u64,
        until: u64,
        when: impl Fn(u64, bool) -> String,
    ) -> Vec<Value> {
        self.calendar_times(from, until)
            .into_iter()
            .filter(|(_, t)| !t.all_day)
            .map(|(_, t)| {
                json!({
                    "when": when(t.at_ms, false),
                    "end": when(t.end_ms, false),
                    "title": "(in a calendar the user keeps elsewhere)",
                })
            })
            .collect()
    }

    /// The events themselves, words of others.
    pub(crate) fn calendar_facts(
        &self,
        now: u64,
        until: u64,
        titles: bool,
        when: impl Fn(u64, bool) -> String,
    ) -> Vec<Value> {
        self.calendar_times(now, until)
            .into_iter()
            .take(100)
            .map(|(c, t)| {
                let mut v = json!({
                    "when": when(t.at_ms, t.all_day),
                    // The end of whole days is the day after the last.
                    "end": when(if t.all_day { t.end_ms.saturating_sub(1) } else { t.end_ms }, t.all_day),
                });
                if titles {
                    v["title"] = json!(t.title);
                    v["calendar"] = json!(c.name());
                    if !t.place.is_empty() {
                        v["place"] = json!(t.place);
                    }
                    if !t.note.is_empty() {
                        v["note"] = json!(t.note.chars().take(300).collect::<String>());
                    }
                }
                v
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
