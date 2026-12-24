//! Reading iCalendar files (RFC 5545), as Google, Apple, Outlook and most
//! calendars give them: what a person planned, and when it comes back.
//!
//! Only events are read, and only what the agenda shows: a title, a place, a
//! note, a link to join, and the times. A text from outside never makes the
//! core work for long: what is read, and what a series unfolds to, is
//! bounded.

use std::collections::{HashMap, HashSet};

use chrono::{
    DateTime, Datelike, Days, Local, Months, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta,
    Weekday,
};
use chrono_tz::Tz;
use serde::Serialize;
use sha2::{Digest, Sha256};

/// Events read in one calendar, at most.
const MAX_SERIES: usize = 20_000;
/// Times given for one window, at most: the nearest stay.
const MAX_TIMES: usize = 4_000;
/// Periods (days, weeks, months, years) looked at for one series.
const MAX_PERIODS: u32 = 20_000;
/// Days looked at, and times found, for a whole calendar.
const MAX_WORK: u32 = 5_000_000;
/// Times held while a window is gathered, before the nearest are kept.
const MAX_HELD: usize = 50_000;
/// Bytes read of one written field: a note is cut far shorter.
const MAX_FIELD: usize = 64 * 1024;
const MAX_TITLE: usize = 160;
const MAX_PLACE: usize = 200;
const MAX_NOTE: usize = 2_000;
const DAY_MS: u64 = 86_400_000;

/// A date or a time as the file writes it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Moment {
    Day(NaiveDate),
    Utc(NaiveDateTime),
    Zoned(NaiveDateTime, Tz),
    /// The same hour wherever one is: the machine's clock.
    Floating(NaiveDateTime),
}

fn on_clock<Z: chrono::TimeZone>(t: NaiveDateTime, zone: &Z) -> i64 {
    t.and_local_timezone(zone.clone())
        .earliest()
        // An hour the clocks skip becomes the one after it.
        .or_else(|| {
            (t + TimeDelta::hours(1))
                .and_local_timezone(zone.clone())
                .earliest()
        })
        .map_or(0, |t| t.timestamp_millis())
}

impl Moment {
    fn naive(self) -> NaiveDateTime {
        match self {
            Moment::Day(d) => d.and_time(NaiveTime::MIN),
            Moment::Utc(t) | Moment::Zoned(t, _) | Moment::Floating(t) => t,
        }
    }

    /// The same kind of moment, at another date.
    fn at(self, t: NaiveDateTime) -> Self {
        match self {
            Moment::Day(_) => Moment::Day(t.date()),
            Moment::Utc(_) => Moment::Utc(t),
            Moment::Zoned(_, zone) => Moment::Zoned(t, zone),
            Moment::Floating(_) => Moment::Floating(t),
        }
    }

    fn ms(self) -> i64 {
        match self {
            Moment::Day(d) => on_clock(d.and_time(NaiveTime::MIN), &Local),
            Moment::Utc(t) => t.and_utc().timestamp_millis(),
            Moment::Zoned(t, zone) => on_clock(t, &zone),
            Moment::Floating(t) => on_clock(t, &Local),
        }
    }

    /// An instant, on the clock this moment is written for.
    fn naive_of(self, ms: i64) -> NaiveDateTime {
        let utc = DateTime::from_timestamp_millis(ms).unwrap_or_default();
        match self {
            Moment::Utc(_) => utc.naive_utc(),
            Moment::Zoned(_, zone) => utc.with_timezone(&zone).naive_local(),
            Moment::Day(_) | Moment::Floating(_) => utc.with_timezone(&Local).naive_local(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Every {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, PartialEq)]
struct Rule {
    every: Every,
    interval: u32,
    count: Option<u32>,
    until: Option<Moment>,
    /// With its rank: `1MO`, the first Monday; `-1FR`, the last Friday.
    days: Vec<(i32, Weekday)>,
    month_days: Vec<i32>,
    months: Vec<u32>,
    positions: Vec<i32>,
    week_start: Weekday,
}

#[derive(Debug, Clone)]
enum Length {
    Until(Moment),
    /// So many days for a whole day, so many ms otherwise.
    Days(u64),
    Ms(i64),
}

#[derive(Debug, Clone)]
struct Series {
    uid: String,
    title: String,
    place: String,
    note: String,
    join: Option<String>,
    start: Moment,
    length: Length,
    rule: Option<Rule>,
    more: Vec<Moment>,
    except: Vec<Moment>,
    /// This one replaces the time of the series that was planned then.
    instead_of: Option<Moment>,
    cancelled: bool,
}

/// One time something takes place.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Time {
    /// The same from one reading to the next.
    pub key: String,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub place: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The address of the call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join: Option<String>,
    pub at_ms: u64,
    pub end_ms: u64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub all_day: bool,
}

/// A calendar as it was read.
#[derive(Debug, Clone, Default)]
pub struct Calendar {
    /// The name it gives itself.
    pub name: Option<String>,
    series: Vec<Series>,
}

// ---------------------------------------------------------------- Reading

struct Line {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Line {
    /// `DTSTART;TZID="Europe/Paris":20261224T090000`. What is between quotes
    /// may hold any sign.
    fn read(text: &str) -> Option<Self> {
        let mut quoted = false;
        let colon = text.char_indices().find_map(|(i, c)| {
            quoted ^= c == '"';
            (c == ':' && !quoted).then_some(i)
        })?;
        let mut parts = Vec::new();
        let (mut from, mut quoted) = (0, false);
        for (i, c) in text[..colon].char_indices() {
            quoted ^= c == '"';
            if c == ';' && !quoted {
                parts.push(&text[from..i]);
                from = i + 1;
            }
        }
        parts.push(&text[from..colon]);
        let mut parts = parts.into_iter();
        Some(Self {
            name: parts.next()?.trim().to_ascii_uppercase(),
            params: parts
                .filter_map(|p| p.split_once('='))
                .map(|(k, v)| {
                    (
                        k.trim().to_ascii_uppercase(),
                        v.trim_matches('"').to_owned(),
                    )
                })
                .collect(),
            value: text[colon + 1..].to_owned(),
        })
    }

    fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    fn moment(&self) -> Option<Moment> {
        self.moments().next()
    }

    fn moments(&self) -> impl Iterator<Item = Moment> + '_ {
        let zone = self.param("TZID").and_then(zone);
        self.value.split(',').filter_map(move |v| moment(v, zone))
    }
}

fn moment(text: &str, zone: Option<Tz>) -> Option<Moment> {
    // A period (`start/end`), as RDATE may give: its start.
    let text = text.split('/').next()?.trim();
    if let Ok(day) = NaiveDate::parse_from_str(text, "%Y%m%d") {
        return Some(Moment::Day(day)).filter(|_| reasonable(day));
    }
    let (clock, utc) = match text.strip_suffix(['Z', 'z']) {
        Some(clock) => (clock, true),
        None => (text, false),
    };
    let t = NaiveDateTime::parse_from_str(clock, "%Y%m%dT%H%M%S").ok()?;
    if !reasonable(t.date()) {
        return None;
    }
    Some(match (utc, zone) {
        (true, _) => Moment::Utc(t),
        (false, Some(zone)) => Moment::Zoned(t, zone),
        (false, None) => Moment::Floating(t),
    })
}

fn reasonable(day: NaiveDate) -> bool {
    (1900..=2200).contains(&day.year())
}

/// A time zone by its name: `Europe/Paris`, the same behind a prefix, or the
/// names Windows and Outlook use.
fn zone(name: &str) -> Option<Tz> {
    if let Ok(tz) = name.parse() {
        return Some(tz);
    }
    let parts: Vec<&str> = name.split('/').collect();
    for n in [3, 2] {
        if parts.len() > n
            && let Ok(tz) = parts[parts.len() - n..].join("/").parse()
        {
            return Some(tz);
        }
    }
    WINDOWS_ZONES
        .iter()
        .find(|(windows, _)| windows.eq_ignore_ascii_case(name.trim()))
        .and_then(|(_, tz)| tz.parse().ok())
}

/// `P1DT2H30M`, in ms, and whether it is only made of days.
fn duration(text: &str) -> Option<(i64, bool)> {
    let text = text.trim().trim_start_matches('+');
    let text = text.strip_prefix('P')?;
    let (mut ms, mut number, mut days) = (0i64, 0i64, true);
    for c in text.chars() {
        let unit = match c {
            '0'..='9' => {
                number = number
                    .checked_mul(10)?
                    .checked_add(i64::from(c as u8 - b'0'))?;
                continue;
            }
            'T' => continue,
            'W' => 7 * DAY_MS as i64,
            'D' => DAY_MS as i64,
            'H' => 3_600_000,
            'M' => 60_000,
            'S' => 1_000,
            _ => return None,
        };
        days &= matches!(c, 'W' | 'D');
        ms = ms.checked_add(number.checked_mul(unit)?)?;
        number = 0;
    }
    Some((ms, days))
}

fn weekday(text: &str) -> Option<Weekday> {
    Some(match text {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

impl Rule {
    /// `None`: a rule the agenda does not know (every hour, by the week of
    /// the year…). The event is then shown once, at its first time.
    fn read(text: &str) -> Option<Self> {
        let mut rule = Rule {
            every: Every::Day,
            interval: 1,
            count: None,
            until: None,
            days: Vec::new(),
            month_days: Vec::new(),
            months: Vec::new(),
            positions: Vec::new(),
            week_start: Weekday::Mon,
        };
        let mut every = None;
        for part in text.trim().split(';').filter(|p| !p.is_empty()) {
            let (key, value) = part.split_once('=')?;
            let value = value.trim().to_ascii_uppercase();
            let numbers = || -> Option<Vec<i32>> {
                value.split(',').map(|n| n.trim().parse().ok()).collect()
            };
            match key.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    every = Some(match value.as_str() {
                        "DAILY" => Every::Day,
                        "WEEKLY" => Every::Week,
                        "MONTHLY" => Every::Month,
                        "YEARLY" => Every::Year,
                        _ => return None,
                    });
                }
                "INTERVAL" => rule.interval = value.parse::<u32>().ok()?.clamp(1, 1_000),
                "COUNT" => rule.count = Some(value.parse().ok()?),
                "UNTIL" => rule.until = Some(moment(&value, None)?),
                "BYDAY" => {
                    for day in value.split(',') {
                        let day = day.trim();
                        let at = day.len().checked_sub(2)?;
                        let rank = match day.get(..at)? {
                            "" => 0,
                            rank => rank.trim_start_matches('+').parse().ok()?,
                        };
                        rule.days.push((rank, weekday(day.get(at..)?)?));
                    }
                }
                "BYMONTHDAY" => rule.month_days = numbers()?,
                "BYMONTH" => {
                    rule.months = value
                        .split(',')
                        .map(|n| n.trim().parse().ok())
                        .collect::<Option<_>>()?;
                }
                "BYSETPOS" => rule.positions = numbers()?,
                "WKST" => rule.week_start = weekday(&value)?,
                // The hour of the first time is the one of all.
                "BYHOUR" | "BYMINUTE" | "BYSECOND" if !value.contains(',') => {}
                key if key.starts_with("BY") => return None,
                _ => {}
            }
        }
        rule.every = every?;
        // No list is longer than what it can name, whatever the file writes.
        let near = |n: i32, max: i32| n != 0 && n.abs() <= max;
        if !rule.days.iter().all(|(rank, _)| rank.abs() <= 53)
            || !rule.month_days.iter().all(|n| near(*n, 31))
            || !rule.months.iter().all(|m| (1..=12).contains(m))
            || !rule.positions.iter().all(|n| near(*n, 366))
        {
            return None;
        }
        rule.days
            .sort_unstable_by_key(|(rank, day)| (*rank, day.num_days_from_monday()));
        rule.days.dedup();
        rule.month_days.sort_unstable();
        rule.month_days.dedup();
        rule.months.sort_unstable();
        rule.months.dedup();
        rule.positions.sort_unstable();
        rule.positions.dedup();
        Some(rule)
    }

    /// The days one period makes the core look at.
    fn cost(&self) -> u32 {
        match self.every {
            Every::Day if self.month_days.is_empty() && self.days.is_empty() => 1,
            Every::Day | Every::Month => 31,
            Every::Week => 7,
            Every::Year if self.months.is_empty() && self.month_days.is_empty() => {
                if self.days.is_empty() { 31 } else { 366 }
            }
            Every::Year => 366,
        }
    }

    /// The days of a month that match, in order.
    fn of_month(&self, first: NaiveDate, day: u32) -> Vec<NaiveDate> {
        let month = first.month();
        let all: Vec<NaiveDate> = first
            .iter_days()
            .take_while(|d| d.month() == month)
            .collect();
        let count = all.len() as i32;
        if self.month_days.is_empty() && self.days.is_empty() {
            return all.get(day as usize - 1).copied().into_iter().collect();
        }
        all.iter()
            .copied()
            .filter(|d| {
                let n = d.day() as i32;
                (self.month_days.is_empty()
                    || self
                        .month_days
                        .iter()
                        .any(|m| *m == n || *m == n - count - 1))
                    && (self.days.is_empty()
                        || self.days.iter().any(|(rank, w)| {
                            *w == d.weekday()
                                && (*rank == 0
                                    || *rank == (n - 1) / 7 + 1
                                    || *rank == -((count - n) / 7 + 1))
                        }))
            })
            .collect()
    }

    /// The days of the `n`th period from `first`, in order. `None`: past
    /// what a calendar holds.
    fn period(&self, first: NaiveDate, n: u32) -> Option<Vec<NaiveDate>> {
        let step = n.checked_mul(self.interval)?;
        let in_months = |d: &NaiveDate| self.months.is_empty() || self.months.contains(&d.month());
        let mut days = match self.every {
            Every::Day => {
                let day = first.checked_add_days(Days::new(step.into()))?;
                let month = day.with_day(1)?;
                let there = (self.month_days.is_empty() && self.days.is_empty())
                    || self.of_month(month, day.day()).contains(&day);
                Some(day)
                    .filter(|d| there && in_months(d))
                    .into_iter()
                    .collect()
            }
            Every::Week => {
                let week = first.week(self.week_start).first_day();
                let week = week.checked_add_days(Days::new(u64::from(step) * 7))?;
                week.iter_days()
                    .take(7)
                    .filter(|d| {
                        if self.days.is_empty() {
                            d.weekday() == first.weekday()
                        } else {
                            self.days.iter().any(|(_, w)| *w == d.weekday())
                        }
                    })
                    .filter(in_months)
                    .collect()
            }
            Every::Month => {
                let month = first.with_day(1)?.checked_add_months(Months::new(step))?;
                if in_months(&month) {
                    self.of_month(month, first.day())
                } else {
                    Vec::new()
                }
            }
            Every::Year => {
                let year = i32::try_from(step).ok()?.checked_add(first.year())?;
                let month = |m: u32| NaiveDate::from_ymd_opt(year, m, 1);
                if !self.months.is_empty() {
                    self.months
                        .iter()
                        .filter_map(|m| month(*m))
                        .flat_map(|m| self.of_month(m, first.day()))
                        .collect()
                } else if !self.month_days.is_empty() {
                    (1..=12)
                        .filter_map(month)
                        .flat_map(|m| self.of_month(m, first.day()))
                        .collect()
                } else if !self.days.is_empty() {
                    // The rank counts in the year.
                    let last = NaiveDate::from_ymd_opt(year, 12, 31)?.ordinal0() as i32;
                    month(1)?
                        .iter_days()
                        .take_while(|d| d.year() == year)
                        .filter(|d| {
                            let n = d.ordinal0() as i32;
                            self.days.iter().any(|(rank, w)| {
                                *w == d.weekday()
                                    && (*rank == 0
                                        || *rank == n / 7 + 1
                                        || *rank == -((last - n) / 7 + 1))
                            })
                        })
                        .collect()
                } else {
                    self.of_month(month(first.month())?, first.day())
                }
            }
        };
        days.sort_unstable();
        days.dedup();
        if !self.positions.is_empty() {
            let count = days.len() as i32;
            let mut n = 0;
            days.retain(|_| {
                n += 1;
                self.positions
                    .iter()
                    .any(|p| *p == n || *p == n - count - 1)
            });
        }
        Some(days)
    }

    /// Periods surely over before `day`.
    fn skipped(&self, first: NaiveDate, day: NaiveDate) -> u32 {
        // What is counted is counted from the start.
        if self.count.is_some() || day <= first {
            return 0;
        }
        let days = (day - first).num_days();
        let gone = match self.every {
            Every::Day => days,
            Every::Week => days / 7,
            Every::Month => days / 31,
            Every::Year => days / 366,
        };
        (u32::try_from(gone).unwrap_or(0) / self.interval).saturating_sub(1)
    }
}

/// `\n`, `\,`, `\;` and `\\` as they are meant.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// Notes often come as a piece of Web page: only its words stay.
fn words(text: &str) -> String {
    let text = if text.contains('<') && text.contains('>') {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        // Past the last `>` nothing is a tag: no search goes there twice.
        let mut left = text.matches('>').count();
        while let Some(open) = rest.find('<').filter(|_| left > 0) {
            left -= rest[..open].matches('>').count();
            out.push_str(&rest[..open]);
            let tag = &rest[open + 1..];
            let named = tag.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
            match named.then(|| tag.find('>')).flatten() {
                Some(close) => {
                    let name = tag[..close].to_ascii_lowercase();
                    let name = name.split(' ').next().unwrap_or("");
                    match name.trim_end_matches('/') {
                        "br" | "p" | "/p" | "div" | "tr" | "ul" | "/ul" | "ol" | "/ol" => {
                            out.push('\n');
                        }
                        "li" => out.push_str("\n• "),
                        _ => {}
                    }
                    left -= 1;
                    rest = &tag[close + 1..];
                }
                None => {
                    out.push('<');
                    rest = tag;
                }
            }
        }
        out.push_str(rest);
        out.replace("&nbsp;", " ")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&amp;", "&")
    } else {
        text.to_owned()
    };
    let mut lines: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim) {
        if !(line.is_empty() && lines.last().is_none_or(|l| l.is_empty())) {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_owned()
}

/// The start of a field, as far as anything in it is of use.
fn field(text: &str) -> &str {
    let mut end = text.len().min(MAX_FIELD);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(max - 1).collect();
    short.push('…');
    short
}

fn one_line(text: &str, max: usize) -> String {
    cut(&text.split_whitespace().collect::<Vec<_>>().join(" "), max)
}

/// The sites whose links are calls to join.
const CALLS: &[&str] = &[
    "meet.google.com",
    "zoom.us",
    "zoom.com",
    "teams.microsoft.com",
    "teams.live.com",
    "webex.com",
    "whereby.com",
    "meet.jit.si",
    "facetime.apple.com",
    "discord.gg",
    "discord.com",
    "gather.town",
    "app.slack.com",
    "around.co",
    "bluejeans.com",
    "visio.numerique.gouv.fr",
];

/// The first link to a call in a text.
fn call_in(text: &str) -> Option<String> {
    let mut rest = text;
    while let Some(at) = rest.find("https://") {
        let link = &rest[at..];
        let end = link
            .find(|c: char| c.is_whitespace() || "\"'<>)]}\\".contains(c))
            .unwrap_or(link.len());
        let (link, after) = link.split_at(end);
        let host = link["https://".len()..]
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let known = CALLS
            .iter()
            .any(|c| host == *c || host.strip_suffix(c).is_some_and(|sub| sub.ends_with('.')));
        if known && link.len() <= 1_000 {
            return Some(link.trim_end_matches(['.', ',', ';']).to_owned());
        }
        rest = after;
    }
    None
}

/// The lines of the file, those cut in pieces put back together.
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => lines.push(line.to_owned()),
        }
    }
    lines
}

impl Calendar {
    pub fn read(text: &str) -> Result<Self, String> {
        let text = text.trim_start_matches('\u{feff}').trim_start();
        if !text
            .get(..15)
            .is_some_and(|t| t.eq_ignore_ascii_case("BEGIN:VCALENDAR"))
        {
            return Err("this is not a calendar".into());
        }
        let mut calendar = Calendar::default();
        // What is open around the line: an alarm inside an event has a
        // description of its own.
        let mut open: Vec<String> = Vec::new();
        let mut event: Vec<Line> = Vec::new();
        for line in unfold(text).iter().filter_map(|l| Line::read(l)) {
            match line.name.as_str() {
                "BEGIN" => {
                    open.push(line.value.trim().to_ascii_uppercase());
                    if open.len() == 2 {
                        event.clear();
                    }
                }
                "END" => {
                    if open.pop().as_deref() == Some("VEVENT") && open.len() == 1 {
                        let lines = std::mem::take(&mut event);
                        if calendar.series.len() < MAX_SERIES {
                            calendar.series.extend(Series::read(&lines));
                        }
                    }
                }
                "X-WR-CALNAME" | "NAME" if open.len() == 1 && calendar.name.is_none() => {
                    calendar.name =
                        Some(one_line(&unescape(field(&line.value)), 60)).filter(|n| !n.is_empty());
                }
                _ if open.len() == 2 && open[1] == "VEVENT" => event.push(line),
                _ => {}
            }
        }
        Ok(calendar)
    }

    /// Everything that takes place between two instants, in order.
    pub fn times(&self, from: u64, to: u64) -> Vec<Time> {
        // The times of a series that were moved or changed.
        let mut replaced: HashMap<&str, HashSet<i64>> = HashMap::new();
        for s in &self.series {
            if let Some(m) = s.instead_of {
                replaced.entry(&s.uid).or_default().insert(m.ms());
            }
        }
        let none = HashSet::new();
        let mut work = MAX_WORK;
        let mut found = Vec::new();
        for s in self.series.iter().filter(|s| !s.cancelled) {
            let gone = if s.instead_of.is_some() {
                &none
            } else {
                replaced.get(s.uid.as_str()).unwrap_or(&none)
            };
            s.unfold(from as i64, to as i64, gone, &mut work, &mut found);
            if found.len() > MAX_HELD {
                nearest(&mut found);
            }
        }
        nearest(&mut found);
        found.iter().map(Found::time).collect()
    }
}

/// One time of a series: written in full only once it is kept.
struct Found<'a> {
    series: &'a Series,
    at: i64,
    end: i64,
    /// The time it is known by, even once moved.
    named: i64,
    all_day: bool,
}

/// Keeps the first times, each once.
fn nearest(found: &mut Vec<Found>) {
    found.sort_by_key(|f| (f.at, f.series.uid.as_str(), f.named));
    found.dedup_by_key(|f| (f.series.uid.as_str(), f.named));
    found.truncate(MAX_TIMES);
}

impl Found<'_> {
    fn time(&self) -> Time {
        let s = self.series;
        let hash = Sha256::digest(format!("{}\n{}", s.uid, self.named));
        Time {
            key: hex::encode(&hash[..8]),
            title: s.title.clone(),
            place: s.place.clone(),
            note: s.note.clone(),
            join: s.join.clone(),
            at_ms: self.at as u64,
            end_ms: self.end as u64,
            all_day: self.all_day,
        }
    }
}

impl Series {
    fn read(lines: &[Line]) -> Option<Self> {
        let get = |name: &str| lines.iter().find(|l| l.name == name);
        let text = |name: &str| {
            get(name)
                .map(|l| unescape(field(&l.value)))
                .unwrap_or_default()
        };
        let start = get("DTSTART")?.moment()?;
        let day = matches!(start, Moment::Day(_));
        let length = if let Some(end) = get("DTEND").and_then(Line::moment) {
            match (start, end) {
                (Moment::Day(from), Moment::Day(to)) => {
                    Length::Days((to - from).num_days().max(1) as u64)
                }
                _ => Length::Until(end),
            }
        } else if let Some((ms, days)) = get("DURATION").and_then(|l| duration(&l.value)) {
            if day && days {
                Length::Days((ms / DAY_MS as i64).max(1) as u64)
            } else {
                Length::Ms(ms)
            }
        } else if day {
            Length::Days(1)
        } else {
            Length::Ms(0)
        };
        let title = one_line(&text("SUMMARY"), MAX_TITLE);
        let place = text("LOCATION");
        let note = words(&text("DESCRIPTION"));
        let given = [
            "X-GOOGLE-CONFERENCE",
            "CONFERENCE",
            "X-MICROSOFT-SKYPETEAMSMEETINGURL",
        ]
        .iter()
        .find_map(|name| call_in(&text(name)));
        let join = given
            .or_else(|| call_in(&place))
            .or_else(|| call_in(&note))
            .or_else(|| call_in(&text("URL")));
        let place = one_line(&place, MAX_PLACE);
        Some(Self {
            // Some files name no event: its title does, then.
            uid: Some(text("UID"))
                .filter(|uid| !uid.is_empty())
                .unwrap_or_else(|| title.clone()),
            title: if title.is_empty() {
                "(No title)".into()
            } else {
                title
            },
            // An address one joins at is no place.
            place: if place.starts_with("https://") && !place.contains(' ') {
                String::new()
            } else {
                place
            },
            note: cut(&note, MAX_NOTE),
            join,
            start,
            length,
            rule: get("RRULE").and_then(|l| Rule::read(&l.value)),
            more: lines
                .iter()
                .filter(|l| l.name == "RDATE")
                .flat_map(Line::moments)
                .take(1_000)
                .collect(),
            except: lines
                .iter()
                .filter(|l| l.name == "EXDATE")
                .flat_map(Line::moments)
                .take(5_000)
                .collect(),
            instead_of: get("RECURRENCE-ID").and_then(Line::moment),
            cancelled: text("STATUS").trim().eq_ignore_ascii_case("CANCELLED"),
        })
    }

    fn end_of(&self, start: Moment) -> i64 {
        let at = start.ms();
        let end = match &self.length {
            Length::Days(n) => start
                .naive()
                .checked_add_days(Days::new(*n))
                .map_or(at, |t| start.at(t).ms()),
            Length::Ms(ms) => at.saturating_add(*ms),
            Length::Until(end) => at.saturating_add(end.ms().saturating_sub(self.start.ms())),
        };
        end.max(at)
    }

    /// Adds the times of this series that touch `[from, to)`.
    fn unfold<'a>(
        &'a self,
        from: i64,
        to: i64,
        gone: &HashSet<i64>,
        work: &mut u32,
        found: &mut Vec<Found<'a>>,
    ) {
        let days_off: HashSet<NaiveDate> = self
            .except
            .iter()
            .filter_map(|m| match m {
                Moment::Day(d) => Some(*d),
                _ => None,
            })
            .collect();
        let off: HashSet<i64> = self.except.iter().map(|m| m.ms()).collect();
        let mut add = |m: Moment| {
            let (at, end) = (m.ms(), self.end_of(m));
            let touches = at < to && (end > from || at >= from);
            if touches
                && at >= 0
                && !gone.contains(&at)
                && !off.contains(&at)
                && !days_off.contains(&m.naive().date())
            {
                found.push(Found {
                    series: self,
                    at,
                    end,
                    // A moved time keeps the key of the time it replaces.
                    named: self.instead_of.map_or(at, Moment::ms),
                    all_day: matches!(m, Moment::Day(_)),
                });
            }
        };
        *work = work.saturating_sub(self.more.len() as u32);
        for m in &self.more {
            add(*m);
        }
        let Some(rule) = &self.rule else {
            return add(self.start);
        };
        let first = self.start.naive();
        let over = |m: Moment| match rule.until {
            None => false,
            Some(Moment::Day(last)) => m.naive().date() > last,
            Some(until @ Moment::Utc(_)) => m.ms() > until.ms(),
            Some(until) => m.naive() > until.naive(),
        };
        // From far enough that something long, begun before, is seen.
        let length = self.end_of(self.start) - self.start.ms();
        let seen = self
            .start
            .naive_of(
                (from.saturating_sub(length))
                    .saturating_sub(DAY_MS as i64)
                    .max(0),
            )
            .date();
        let mut n = rule.skipped(first.date(), seen);
        let mut left = rule.count.unwrap_or(u32::MAX);
        for _ in 0..MAX_PERIODS {
            if *work == 0 {
                return;
            }
            *work = work.saturating_sub(rule.cost());
            let Some(days) = rule.period(first.date(), n) else {
                return;
            };
            n += 1;
            for day in days.into_iter().filter(|d| *d >= first.date()) {
                let m = self.start.at(day.and_time(first.time()));
                if left == 0 || over(m) || m.ms() >= to {
                    return;
                }
                left -= 1;
                add(m);
            }
        }
    }
}

/// The names Outlook and Exchange give time zones.
const WINDOWS_ZONES: &[(&str, &str)] = &[
    ("UTC", "Etc/UTC"),
    ("GMT Standard Time", "Europe/London"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("Romance Standard Time", "Europe/Paris"),
    ("W. Europe Standard Time", "Europe/Berlin"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("FLE Standard Time", "Europe/Kiev"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("Morocco Standard Time", "Africa/Casablanca"),
    ("W. Central Africa Standard Time", "Africa/Lagos"),
    ("E. Africa Standard Time", "Africa/Nairobi"),
    ("Arab Standard Time", "Asia/Riyadh"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("Iran Standard Time", "Asia/Tehran"),
    ("Pakistan Standard Time", "Asia/Karachi"),
    ("India Standard Time", "Asia/Kolkata"),
    ("Bangladesh Standard Time", "Asia/Dhaka"),
    ("SE Asia Standard Time", "Asia/Bangkok"),
    ("China Standard Time", "Asia/Shanghai"),
    ("Taipei Standard Time", "Asia/Taipei"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("W. Australia Standard Time", "Australia/Perth"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("E. Australia Standard Time", "Australia/Brisbane"),
    ("Cen. Australia Standard Time", "Australia/Adelaide"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("Alaskan Standard Time", "America/Anchorage"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("US Mountain Standard Time", "America/Phoenix"),
    ("Mountain Standard Time", "America/Denver"),
    ("Central Standard Time", "America/Chicago"),
    ("Central Standard Time (Mexico)", "America/Mexico_City"),
    ("Canada Central Standard Time", "America/Regina"),
    ("Eastern Standard Time", "America/New_York"),
    ("US Eastern Standard Time", "America/Indiana/Indianapolis"),
    ("SA Pacific Standard Time", "America/Bogota"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("Newfoundland Standard Time", "America/St_Johns"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("Argentina Standard Time", "America/Argentina/Buenos_Aires"),
    ("Pacific SA Standard Time", "America/Santiago"),
    ("Azores Standard Time", "Atlantic/Azores"),
];

#[cfg(test)]
mod tests;
