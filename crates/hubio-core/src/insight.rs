//! What a doc or a table says that is worth showing by itself: the next
//! steps of a to-do list, the state of a budget, how the answers of a list
//! are shared.
//!
//! Nothing is guessed: a table is a budget only if its headers say so (in
//! English or in French), and what is not understood stays a plain preview.

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::catalog::fold;
use crate::file_manager::box_of;

/// Steps shown at most.
const MAX_STEPS: usize = 12;
/// Lines of a budget shown at most.
const MAX_PARTS: usize = 6;
/// Different answers a column may have.
const MAX_STATES: usize = 6;
/// Names kept for each answer.
const MAX_NAMES: usize = 4;

/// Points of a followed figure shown at most.
const MAX_POINTS: usize = 14;

/// A table read cell by cell: what is shown, and its number.
pub type Cells = Vec<Vec<(String, Option<f64>)>>;

/// How long before (or after, negative) the day a part of a list is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Lead {
    pub months: i32,
    pub days: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    /// Its place among the boxes of the doc, to tick it.
    pub nth: usize,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(skip)]
    pub lead: Option<Lead>,
}

/// A doc with boxes to tick.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Steps {
    pub done: usize,
    pub all: usize,
    /// The first ones still to do.
    pub next: Vec<Step>,
    /// How many are still to do in each part said to be due before the day.
    #[serde(skip)]
    pub leads: Vec<(Lead, String, usize)>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Part {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planned: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spent: Option<f64>,
}

/// A budget.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Figures {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planned: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spent: Option<f64>,
    /// What the whole must not go over, when the table says it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cap: Option<f64>,
    /// `€`, `$`… or nothing.
    pub unit: String,
    /// The largest lines first.
    pub parts: Vec<Part>,
    pub lines: usize,
}

impl Figures {
    /// What it is measured against: the budget, or what was planned.
    pub fn limit(&self) -> Option<f64> {
        self.cap.or(self.planned)
    }

    /// By how much the plan, or what is spent, goes over.
    pub fn over(&self) -> Option<f64> {
        let limit = self.limit()?;
        let most = self
            .spent
            .into_iter()
            .chain(self.planned)
            .fold(f64::MIN, f64::max);
        (most > limit + 0.005).then_some(most - limit)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Good,
    Waiting,
    /// To act on: overdue, blocked.
    Late,
    /// No, and nothing left to do: refused, cancelled.
    Bad,
    Plain,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct State {
    pub name: String,
    pub tone: Tone,
    pub count: usize,
    /// How many people that is, when the table says it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub people: Option<f64>,
    /// What these lines add up to, when the table has amounts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<f64>,
    /// The first ones.
    pub who: Vec<String>,
}

/// A column that says where each line is.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct States {
    /// The header of the column.
    pub about: String,
    pub all: usize,
    /// The currency of the amounts, when they say it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub unit: String,
    pub states: Vec<State>,
    /// The lines still open that have a day to be done by: see
    /// [`States::on`].
    #[serde(skip)]
    pub dues: Vec<Due>,
}

/// A line still open, and its day.
#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    /// The name of its state.
    state: String,
    who: String,
    people: Option<f64>,
    amount: Option<f64>,
    /// Year, month and day: twice when it can be read two ways (3/5).
    by: Vec<Written>,
}

/// A day as it is written: its year may be left out.
type Written = (Option<i32>, u32, u32);

impl States {
    /// The table as it stands on this day: an invoice "Sent" and due last
    /// week is late, whether or not someone wrote it.
    #[must_use]
    pub fn on(&self, today: NaiveDate) -> States {
        let mut now = self.clone();
        let mut past = State {
            name: "Past due".to_owned(),
            tone: Tone::Late,
            count: 0,
            people: Some(0.0),
            amount: Some(0.0),
            who: Vec::new(),
        };
        let over = |by: &Written| nearest(*by, today).is_some_and(|d| d < today);
        for d in &self.dues {
            let Some(s) = now.states.iter_mut().find(|s| s.name == d.state) else {
                continue;
            };
            if d.by.is_empty() || !d.by.iter().all(over) {
                continue;
            }
            s.count -= 1;
            s.people = s.people.zip(d.people).map(|(a, b)| a - b);
            s.amount = s.amount.zip(d.amount).map(|(a, b)| a - b);
            s.who.retain(|w| *w != d.who);
            past.count += 1;
            past.people = past.people.zip(d.people).map(|(a, b)| a + b);
            past.amount = past.amount.zip(d.amount).map(|(a, b)| a + b);
            if past.who.len() < MAX_NAMES {
                past.who.push(d.who.clone());
            }
        }
        if past.count > 0 {
            now.states.retain(|s| s.count > 0);
            let at = now.states.iter().take_while(|s| s.tone == Tone::Late);
            now.states.insert(at.count(), past);
        }
        now
    }
}

/// This day, in the year that puts it the closest when none is given:
/// "30 Nov" read on Christmas Eve is a month ago, "15 Jan" in three weeks.
fn nearest((year, month, day): Written, today: NaiveDate) -> Option<NaiveDate> {
    let year = year.map(|y| if y < 100 { y + 2000 } else { y });
    let years = year.map_or(today.year() - 1..=today.year() + 1, |y| y..=y);
    years
        .filter_map(|y| NaiveDate::from_ymd_opt(y, month, day))
        .min_by_key(|d| (*d - today).num_days().abs())
}

/// The day a cell gives, in the ways it can be read.
fn written(text: &str) -> Vec<Written> {
    let said = fold(text.trim());
    let w = words(&said);
    let numbers: Option<Vec<u32>> = w.iter().map(|x| x.parse().ok()).collect();
    let either = |y: Option<i32>, a: u32, b: u32| match (a, b) {
        (13.., _) => vec![(y, b, a)],
        (_, 13..) => vec![(y, a, b)],
        _ if a == b => vec![(y, a, b)],
        _ => vec![(y, b, a), (y, a, b)],
    };
    match numbers.as_deref() {
        Some([y, m, d]) if *y >= 1000 => vec![(Some(*y as i32), *m, *d)],
        Some([a, b, y]) => either(Some(*y as i32), *a, *b),
        Some([a, b]) => either(None, *a, *b),
        _ => day_in(&w).map(|(d, m, y)| (y, m, d)).into_iter().collect(),
    }
}

/// A figure written down day after day.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trend {
    /// The column: "Km", "Weight".
    pub about: String,
    /// "kg", "€"… or nothing.
    pub unit: String,
    /// When, as the table says it, and how much, in its order.
    pub points: Vec<(String, f64)>,
}

/// Prices side by side for one thing to choose: quotes, flats, hotels.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offers {
    pub unit: String,
    /// The lowest first.
    pub prices: Vec<Offer>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offer {
    pub name: String,
    pub price: f64,
    /// What else the table says of it, in a word: "March".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub also: String,
}

/// What was understood of a file.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Insight {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<Steps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub figures: Option<Figures>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub states: Option<States>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trend: Option<Trend>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offers: Option<Offers>,
    /// "Budget: 8,500 euros all in": what a doc says there is to spend.
    #[serde(skip)]
    pub budget: Option<(f64, String)>,
    /// What it says is to be done by a day.
    #[serde(skip)]
    pub promises: Vec<Promise>,
    /// There is nothing in it yet.
    pub empty: bool,
    /// How a doc begins, without its title.
    #[serde(skip)]
    pub start: String,
    /// All of it is there.
    #[serde(skip)]
    pub short: bool,
}

/// The marks of Markdown taken off a piece of a line.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // A link says its words, not its address.
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|i| open + i) else {
            break;
        };
        let Some(end) = rest[close..].find(')').map(|i| close + i) else {
            break;
        };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..close]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out.replace("**", "")
        .replace("__", "")
        .replace('`', "")
        .trim()
        .to_owned()
}

/// "1. Two weeks before" says "Two weeks before".
fn unnumbered(heading: &str) -> &str {
    let after = heading.trim_start_matches(|c: char| c.is_ascii_digit());
    if after.len() < heading.len()
        && let Some(rest) = after.strip_prefix(['.', ')'])
        && !rest.trim().is_empty()
        && rest.starts_with(' ')
    {
        return rest.trim();
    }
    heading.trim()
}

/// When a part of a list is for, if its heading counts from the day: "2 to 3
/// months before", "1 semaine avant", "Le jour J", "After the move".
fn lead_of(heading: &str) -> Option<Lead> {
    let folded = fold(unnumbered(heading));
    let words: Vec<&str> = folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |w: &str| words.contains(&w);
    // "À" is no "a": the words as they are written.
    let written = heading.to_lowercase();
    let one = written
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| matches!(w, "un" | "une" | "one" | "a"));
    let before = has("before") || has("avant");
    let on_the_day =
        (has("jour") && has("j")) || folded.contains("the day") || folded.contains("moving day");
    if before {
        // "2 to 3 months before" is over two months before: the smallest.
        let unit = words.iter().find_map(|w| match *w {
            "mois" | "month" | "months" => Some((1, 0)),
            "semaine" | "semaines" | "week" | "weeks" => Some((0, 7)),
            "jour" | "jours" | "day" | "days" => Some((0, 1)),
            _ => None,
        });
        if has("veille") {
            return Some(Lead { months: 0, days: 1 });
        }
        let (months, days) = unit?;
        let count = words
            .iter()
            .filter_map(|w| match *w {
                "two" | "deux" => Some(2),
                w => w.parse::<i32>().ok(),
            })
            .filter(|n| (1..=36).contains(n))
            .min()
            .or_else(|| (one || folded.contains("day before")).then_some(1))?;
        return Some(Lead {
            months: months * count,
            days: days * count,
        });
    }
    if has("veille") {
        return Some(Lead { months: 0, days: 1 });
    }
    if on_the_day {
        return Some(Lead { months: 0, days: 0 });
    }
    if has("after") || has("apres") {
        return Some(Lead {
            months: 0,
            days: -30,
        });
    }
    None
}

fn steps_of(doc: &str) -> Option<Steps> {
    let mut fence: Option<&str> = None;
    let mut part: Option<(String, Option<Lead>)> = None;
    let mut steps = Steps {
        done: 0,
        all: 0,
        next: Vec::new(),
        leads: Vec::new(),
    };
    for line in doc.lines() {
        let start = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| start.starts_with(m));
        match (fence, mark) {
            (None, Some(m)) => fence = Some(m),
            (Some(open), Some(m)) if open == m => fence = None,
            (None, None) => {
                if start.starts_with('#') {
                    let heading = plain(start.trim_start_matches('#'));
                    // The title of the doc is not one of its parts.
                    let title = start.starts_with("# ");
                    part = (!title && !heading.is_empty())
                        .then(|| (unnumbered(&heading).to_owned(), lead_of(&heading)));
                } else if let Some((column, said)) = box_of(line) {
                    let nth = steps.all;
                    steps.all += 1;
                    if !line[column..].starts_with("[ ]") {
                        steps.done += 1;
                        continue;
                    }
                    let lead = part.as_ref().and_then(|p| p.1);
                    if let (Some(lead), Some((name, _))) = (lead, &part) {
                        match steps.leads.iter_mut().find(|l| l.0 == lead) {
                            Some(l) => l.2 += 1,
                            None => steps.leads.push((lead, name.clone(), 1)),
                        }
                    }
                    if steps.next.len() < MAX_STEPS {
                        steps.next.push(Step {
                            nth,
                            text: said.to_owned(),
                            part: part.as_ref().map(|p| p.0.clone()),
                            lead,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    (steps.all >= 2).then_some(steps)
}

/// "6 000 €", "$1,250.50", "13,3": the number, and the money it is in.
/// `None` when the cell says something else too, or a percentage.
fn amount(text: &str) -> Option<(f64, String)> {
    let mut digits = String::new();
    let mut unit = String::new();
    for c in plain(text).chars() {
        match c {
            '0'..='9' | '.' | ',' | '-' => digits.push(c),
            c if c.is_whitespace() || c == '\u{202f}' || c == '\'' => {}
            '€' | '$' | '£' | '¥' | '₣' => unit = c.to_string(),
            _ => return None,
        }
    }
    if !digits.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let last = digits.rfind(['.', ',']);
    let cleaned = match last {
        // The last mark is a decimal one unless three digits follow it.
        Some(at) if digits.len() - at - 1 != 3 => {
            let whole = digits[..at].replace(['.', ','], "");
            format!("{whole}.{}", &digits[at + 1..])
        }
        _ => digits.replace(['.', ','], ""),
    };
    cleaned.parse().ok().map(|n| (n, unit))
}

/// The tables of a Markdown doc.
fn tables_of(doc: &str) -> Vec<Cells> {
    let mut out: Vec<Cells> = Vec::new();
    let mut open = false;
    for line in doc.lines() {
        let line = line.trim();
        if !(line.starts_with('|') && line.len() > 2) {
            open = false;
            continue;
        }
        let row: Vec<(String, Option<f64>)> = line
            .trim_matches('|')
            .split('|')
            .map(|c| (plain(c), amount(c).map(|a| a.0)))
            .collect();
        let rule = row
            .iter()
            .all(|(c, _)| !c.is_empty() && c.chars().all(|c| matches!(c, '-' | ':' | ' ')));
        if rule {
            continue;
        }
        if !open {
            out.push(Vec::new());
            open = true;
        }
        if let Some(t) = out.last_mut() {
            t.push(row);
        }
    }
    out
}

fn words(folded: &str) -> Vec<&str> {
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

/// A line that adds up the others, or says what is left of them. "Solde
/// traiteur" and "Sommier" are lines like the others.
fn sums_up(folded: &str) -> bool {
    let w = words(folded);
    w.iter().any(|w| {
        matches!(
            *w,
            "total" | "totaux" | "totals" | "subtotal" | "somme" | "sum"
        )
    }) || (matches!(
        w.first(),
        Some(&("solde" | "reste" | "remaining" | "balance" | "left"))
    ) && w.get(1).is_none_or(|x| {
        matches!(
            *x,
            "a" | "to" | "restant" | "final" | "disponible" | "budget" | "left"
        )
    }))
}

fn any(folded: &str, words: &[&str]) -> bool {
    words.iter().any(|w| folded.contains(w))
}

const NOT_AN_AMOUNT: &[&str] = &[
    "ecart",
    "reste",
    "left",
    "remaining",
    "difference",
    "variance",
    "solde",
    "%",
    "pourcent",
    "percent",
    "part du",
    "share",
    "balance",
];
const PLANNED: &[&str] = &[
    "plan",
    "budget",
    "prevu",
    "previs",
    "estim",
    "expected",
    "forecast",
    "alloue",
    "allocated",
];
const SPENT: &[&str] = &["spent", "actual", "reel", "depens", "paid", "paye", "regle"];
const PRICE: &[&str] = &["cost", "cout", "price", "prix", "montant", "amount"];

fn unit_in(text: &str) -> Option<String> {
    text.chars()
        .find(|c| matches!(c, '€' | '$' | '£' | '¥'))
        .map(|c| c.to_string())
}

/// Euros and dollars in one column: they don't add up, nor compare.
fn many_moneys(cells: &Cells, column: usize) -> bool {
    let mut seen = cells
        .iter()
        .filter_map(|r| unit_in(&r.get(column)?.0))
        .collect::<Vec<_>>();
    seen.sort();
    seen.dedup();
    seen.len() > 1
}

fn figures_of(cells: &Cells) -> Option<Figures> {
    let (header, rows) = cells.split_first()?;
    let heads: Vec<String> = header.iter().map(|(h, _)| fold(h)).collect();
    // What a line is about: its first column with words.
    let label = (0..heads.len()).find(|c| {
        !heads[*c].is_empty()
            && rows
                .iter()
                .any(|r| r.get(*c).is_some_and(|x| !x.0.is_empty() && x.1.is_none()))
    })?;
    let column = |words: &[&str], not: Option<usize>| {
        (0..heads.len()).find(|c| {
            *c != label
                && Some(*c) != not
                && !any(&heads[*c], NOT_AN_AMOUNT)
                && any(&heads[*c], words)
                && rows
                    .iter()
                    .filter(|r| r.get(*c).is_some_and(|x| x.1.is_some()))
                    .count()
                    >= 2
        })
    };
    let spent = column(SPENT, None);
    // Prices side by side are a budget when they are added up, spent, or
    // said to be expenses: three quotes for one job are not.
    let expenses = any(
        &heads[label],
        &["depense", "expense", "poste", "categor", "item", "cost"],
    ) || rows
        .iter()
        .any(|r| r.get(label).is_some_and(|x| sums_up(&fold(&x.0))));
    let planned = column(PLANNED, spent).or_else(|| {
        (expenses || spent.is_some())
            .then(|| column(PRICE, spent))
            .flatten()
    });
    let main = planned.or(spent)?;
    let number = |r: &[(String, Option<f64>)], c: Option<usize>| c.and_then(|c| r.get(c)?.1);
    let mut cap = None;
    let mut parts = Vec::new();
    for r in rows {
        let name = r.get(label).map(|x| x.0.trim()).unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let said = fold(name);
        let total = sums_up(&said);
        let budget = said.contains("budget");
        let whole = budget
            && (total
                || said == "budget"
                || any(
                    &said,
                    &["initial", "max", "allou", "alloc", "overall", "global"],
                ));
        if whole {
            cap = cap.or(number(r, Some(main)));
            continue;
        }
        if total {
            continue;
        }
        let part = Part {
            label: name.to_owned(),
            planned: number(r, planned),
            spent: number(r, spent),
        };
        if part.planned.is_some() || part.spent.is_some() {
            parts.push(part);
        }
    }
    if parts.len() < 2 {
        return None;
    }
    let sum = |of: fn(&Part) -> Option<f64>| parts.iter().filter_map(of).sum::<f64>();
    let unit = unit_in(&header[main].0)
        .or_else(|| rows.iter().find_map(|r| unit_in(&r.get(main)?.0)))
        .unwrap_or_default();
    let figures = Figures {
        planned: planned.map(|_| sum(|p| p.planned)),
        spent: spent.map(|_| sum(|p| p.spent)),
        cap: cap.filter(|c| *c > 0.0),
        unit,
        lines: parts.len(),
        parts: {
            let size = |p: &Part| p.planned.unwrap_or(0.0).max(p.spent.unwrap_or(0.0));
            parts.sort_by(|a, b| size(b).total_cmp(&size(a)));
            parts.retain(|p| size(p) > 0.0);
            parts.truncate(MAX_PARTS);
            parts
        },
    };
    // Nothing in it yet: a template.
    (!figures.parts.is_empty()).then_some(figures)
}

/// What an answer means: good, still to come, bad. Read word by word:
/// "Présent" is not "sent", and "non confirmé" not "confirmé".
fn tone_of(said: &str) -> Tone {
    let f = fold(said);
    let w = words(&f);
    let is = |list: &[&str]| w.iter().any(|w| list.contains(w));
    let starts = |list: &[&str]| w.iter().any(|w| list.iter().any(|s| w.starts_with(s)));
    if matches!(f.as_str(), "no" | "non" | "ko") {
        return Tone::Bad;
    }
    // "À confirmer", "to book".
    if matches!(w.first(), Some(&("a" | "to" | "todo"))) || f.contains('?') {
        return Tone::Waiting;
    }
    if is(&["not", "non", "pas", "no", "sans", "never", "jamais"]) {
        return if is(&[
            "coming",
            "vient",
            "viendra",
            "attending",
            "available",
            "disponible",
            "going",
        ]) {
            Tone::Bad
        } else {
            Tone::Waiting
        };
    }
    // "Paid late", "Livré en retard": it came in the end.
    let settled = is(&[
        "paid",
        "paye",
        "payee",
        "regle",
        "reglee",
        "done",
        "fait",
        "faite",
        "delivered",
        "livre",
        "livree",
        "received",
        "recu",
        "recue",
        "finished",
        "returned",
        "rendu",
        "rendue",
    ]);
    if settled && !is(&["being", "to", "a"]) {
        Tone::Good
    } else if is(&["late"]) || starts(&["block", "bloqu", "retard", "overdue"]) {
        Tone::Late
    } else if is(&["lost", "perdu"])
        || starts(&[
            "refus", "declin", "annul", "cancel", "absent", "fail", "rejet", "reject", "unavail",
            "indispo",
        ])
    {
        Tone::Bad
    } else if is(&["sent", "doing", "maybe", "cours", "open", "ouvert"])
        || starts(&[
            "attente",
            "attend",
            "pending",
            "wait",
            "await",
            "peut",
            "progress",
            "start",
            "commenc",
            "invit",
            "envoy",
            "unpaid",
            "impay",
            "incompl",
            "inachev",
            "unconfirm",
            "tentative",
        ])
    {
        Tone::Waiting
    } else if is(&[
        "yes", "oui", "ok", "x", "fait", "faite", "done", "paid", "signed", "signe",
    ]) || starts(&[
        "confirm", "accept", "termin", "paye", "book", "reserv", "present", "valid", "approv",
        "finish", "complet",
    ]) {
        Tone::Good
    } else {
        Tone::Plain
    }
}

fn states_of(cells: &Cells) -> Option<States> {
    let (header, rows) = cells.split_first()?;
    let heads: Vec<String> = header.iter().map(|(h, _)| fold(h.trim())).collect();
    let at = heads.iter().position(|h| {
        [
            "status",
            "statut",
            "etat",
            "state",
            "rsvp",
            "reponse",
            "response",
            "answer",
            "avancement",
            "progress",
            "stage",
            "confirmation",
            "confirmed",
            "confirme",
        ]
        .iter()
        .any(|w| h == w || h.split(' ').any(|x| x == *w))
    })?;
    let people = heads.iter().position(|h| {
        any(
            h,
            &[
                "personnes",
                "people",
                "guests",
                "seats",
                "places",
                "nombre d'invites",
            ],
        )
    });
    let first_name = heads.iter().position(|h| any(h, &["prenom", "first name"]));
    let name =
        (0..heads.len()).find(|c| *c != at && Some(*c) != first_name && !heads[*c].is_empty());
    let price = (0..heads.len()).find(|c| {
        *c != at
            && Some(*c) != name
            && !any(&heads[*c], NOT_AN_AMOUNT)
            && any(&heads[*c], PRICE)
            && rows
                .iter()
                .filter(|r| r.get(*c).is_some_and(|x| x.1.is_some()))
                .count()
                >= 2
            && !many_moneys(cells, *c)
    });
    let asked = any(
        &heads[at],
        &["rsvp", "repon", "respon", "answer", "confirm"],
    );
    let silence = if asked { "No answer" } else { "Not said" };
    let due = heads.iter().position(|h| {
        let w = words(h);
        let is = |x: &str| w.contains(&x);
        is("due")
            || is("deadline")
            || is("echeance")
            || is("limite")
            || h.contains("pay by")
            || h.contains("payer avant")
            || h.contains("rendre avant")
    });
    let mut dues: Vec<Due> = Vec::new();
    let mut said_once = false;
    let mut states: Vec<State> = Vec::new();
    let mut all = 0;
    for r in rows {
        let said = r.get(at).map(|x| x.0.trim()).unwrap_or_default();
        let text = |c: Option<usize>| {
            c.and_then(|c| r.get(c))
                .map(|x| x.0.trim())
                .unwrap_or_default()
        };
        let who = [text(first_name), text(name)]
            .into_iter()
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        // A line that has a name and no answer is one to wait for; the rest
        // is empty lines and totals.
        if who.is_empty() || (said.is_empty() && sums_up(&fold(&who))) {
            continue;
        }
        said_once |= !said.is_empty();
        let (said, tone) = match said {
            "" => (silence, Tone::Waiting),
            // "Late stage" is how far a deal is, not that it waits.
            _ if fold(said).starts_with("late ") && heads[at].contains("stage") => {
                (said, Tone::Plain)
            }
            _ => (said, tone_of(said)),
        };
        if r.get(at).is_some_and(|x| x.1.is_some()) || said.chars().count() > 28 {
            return None;
        }
        all += 1;
        let count = people.and_then(|c| r.get(c)).and_then(|x| x.1);
        let known = states.iter().position(|s| fold(&s.name) == fold(said));
        let s = match known {
            Some(i) => &mut states[i],
            None => {
                states.push(State {
                    name: said.to_owned(),
                    tone,
                    count: 0,
                    people: people.map(|_| 0.0),
                    amount: price.map(|_| 0.0),
                    who: Vec::new(),
                });
                states.last_mut()?
            }
        };
        s.count += 1;
        if let (Some(p), Some(n)) = (&mut s.people, count) {
            *p += n;
        }
        // One amount missing, and the sum would say less than there is.
        let paid = price.and_then(|c| r.get(c)).and_then(|x| x.1);
        s.amount = s.amount.zip(paid).map(|(sum, n)| sum + n);
        if tone == Tone::Waiting && due.is_some() {
            dues.push(Due {
                state: s.name.clone(),
                who: who.clone(),
                people: count,
                amount: paid,
                by: written(text(due)),
            });
        }
        if s.who.len() < MAX_NAMES {
            s.who.push(who);
        }
    }
    let rank = |t: Tone| match t {
        Tone::Late => 0,
        Tone::Good => 1,
        Tone::Waiting => 2,
        Tone::Plain => 3,
        Tone::Bad => 4,
    };
    states.sort_by_key(|s| (rank(s.tone), std::cmp::Reverse(s.count)));
    (said_once && all >= 2 && (1..=MAX_STATES).contains(&states.len()) && states.len() < all.max(3))
        .then(|| States {
            about: header[at].0.trim().to_owned(),
            all,
            unit: price
                .and_then(|c| {
                    unit_in(&header[c].0)
                        .or_else(|| rows.iter().find_map(|r| unit_in(&r.get(c)?.0)))
                })
                .unwrap_or_default(),
            states,
            dues,
        })
}

/// Something a doc says is to be done by a day: "Send her two ideas before
/// 29 December".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Promise {
    /// What, without the day.
    pub text: String,
    pub day: u32,
    pub month: u32,
    /// Absent when the doc doesn't say it.
    pub year: Option<i32>,
}

const MONTHS: [&[&str]; 12] = [
    &["january", "janvier", "jan"],
    &["february", "fevrier", "feb", "fev"],
    &["march", "mars", "mar"],
    &["april", "avril", "apr", "avr"],
    &["may", "mai"],
    &["june", "juin", "jun"],
    &["july", "juillet", "jul", "juil"],
    &["august", "aout", "aug"],
    &["september", "septembre", "sep", "sept"],
    &["october", "octobre", "oct"],
    &["november", "novembre", "nov"],
    &["december", "decembre", "dec"],
];

/// What may stand between "before" and a date.
#[rustfmt::skip]
const DAYS: &[&str] = &[
    "the", "le", "of",
    "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday",
    "mon", "tue", "tues", "wed", "thu", "thur", "thurs", "fri", "sat", "sun",
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
    "lun", "mer", "jeu", "ven", "sam", "dim",
];

/// The sentences of a line. "Mr. Dupont", "No. 12" and "Jan. 5" are not ends.
fn sentences(line: &str) -> Vec<&str> {
    #[rustfmt::skip]
    const SHORT: &[&str] = &["mr", "mrs", "ms", "dr", "m", "mme", "no", "nr", "st", "vs", "etc", "approx", "env"];
    let mut out = Vec::new();
    let mut from = 0;
    for (at, _) in line.match_indices(". ") {
        let before = line[from..at]
            .rsplit(|c: char| !c.is_alphanumeric())
            .next()
            .unwrap_or_default();
        let before = fold(before);
        // "Jan. 5", but not "le 21 mars. Réserver".
        let month = before.len() <= 4
            && line[at + 2..].starts_with(|c: char| c.is_ascii_digit())
            && MONTHS.iter().any(|m| m.contains(&before.as_str()));
        if SHORT.contains(&before.as_str()) || month {
            continue;
        }
        out.push(&line[from..at]);
        from = at + 2;
    }
    out.push(&line[from..]);
    out
}

/// Does a sentence that has a "by" and a day ask for nothing: "Nothing is due
/// before 3 May", "The shop is closed before 3 May"?
fn asks_nothing(w: &[&str]) -> bool {
    #[rustfmt::skip]
    const NOT: &[&str] = &[
        "not", "t", "cannot", "never", "nothing", "none", "nobody", "ne", "pas", "rien", "jamais", "aucun", "aucune",
        "closed", "open", "valid", "ferme", "fermee", "ouvert", "ouverte", "valable",
    ];
    // "Don't forget to send it before 3 May" asks for it.
    if w.iter()
        .any(|x| x.starts_with("forget") || x.starts_with("oubli"))
    {
        return false;
    }
    w.iter().enumerate().any(|(i, x)| {
        NOT.contains(x)
            || (*x == "no"
                && !w
                    .get(i + 1)
                    .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit())))
    })
}

/// A day written in full, at the start of `w`: "Tuesday 29 December",
/// "January 15th, 2027", "le 1er mars". "Friday" alone is not one: it
/// depends on the day it was written.
fn day_in(w: &[&str]) -> Option<(u32, u32, Option<i32>)> {
    let number = |x: &str| -> Option<u32> {
        let digits = x.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let rest = &x[digits.len()..];
        (matches!(rest, "" | "st" | "nd" | "rd" | "th" | "er"))
            .then(|| digits.parse().ok())
            .flatten()
            .filter(|n| (1..=31).contains(n))
    };
    let month = |x: &str| {
        MONTHS
            .iter()
            .position(|m| m.contains(&x))
            .map(|m| m as u32 + 1)
    };
    let mut w = w;
    while let Some(x) = w.first() {
        // "mar" is Tuesday in "mar 5 mai", March in "mar 5".
        let tuesday = *x == "mar" && w.get(2).is_some_and(|m| month(m).is_some());
        if !tuesday && !DAYS.contains(x) {
            break;
        }
        w = &w[1..];
    }
    let (a, b) = (*w.first()?, *w.get(1)?);
    let after = if b == "of" { *w.get(2)? } else { b };
    let (day, month, used) = match (number(a), month(after)) {
        (Some(d), Some(m)) => (d, m, if b == "of" { 3 } else { 2 }),
        _ => (number(b)?, month(a)?, 2),
    };
    let year = w
        .get(used)
        .and_then(|y| y.parse::<i32>().ok())
        .filter(|y| (2000..2100).contains(y));
    Some((day, month, year))
}

/// What a doc promises, in its order. What is ticked is done.
fn promises_of(doc: &str) -> Vec<Promise> {
    const BY: &[&str] = &[
        "before", "by", "due", "deadline", "avant", "echeance", "limite",
    ];
    // "is due by", "est à rendre avant".
    const TAIL: &[&str] = &[
        "is", "are", "be", "to", "est", "sont", "a", "au", "plus", "tard",
    ];
    let mut out: Vec<Promise> = Vec::new();
    let mut code = false;
    let lines = doc
        .lines()
        .map(str::trim)
        .filter(|l| {
            let fence = l.starts_with("```") || l.starts_with("~~~");
            code ^= fence;
            !code && !fence
        })
        .filter(|l| !l.starts_with(['#', '|', '>']))
        .filter(|l| !["[x]", "[X]", "~~"].iter().any(|done| l.contains(done)));
    for said in lines.flat_map(sentences) {
        let said = plain(said.trim_start_matches(['-', '*', '+', '[', ']', ' ']));
        let said = said.trim().trim_end_matches(['.', ';']);
        // Each word, and where it is.
        let mut at = 0;
        let spans: Vec<(usize, String)> = said
            .split(|c: char| !c.is_alphanumeric())
            .map(|w| {
                let from = at;
                at += w.len();
                at += said[at..].chars().next().map_or(0, char::len_utf8);
                (from, fold(w))
            })
            .filter(|(_, w)| !w.is_empty())
            .collect();
        let folded: Vec<&str> = spans.iter().map(|(_, w)| w.as_str()).collect();
        // "Rendre le dossier pour le 3 mai" asks for it, "un billet pour le 3
        // mai" doesn't.
        let asks = folded
            .first()
            .is_some_and(|v| v.len() > 3 && ["er", "ir", "re"].iter().any(|end| v.ends_with(end)));
        let by = |i: usize| {
            BY.contains(&folded[i])
                || (folded[i] == "ici" && folded[i - 1] == "d")
                || (asks && folded[i] == "pour")
        };
        let found = (1..folded.len()).find_map(|i| {
            by(i)
                .then(|| day_in(&folded[i + 1..]))
                .flatten()
                .map(|d| (i, d))
        });
        let Some((i, (day, month, year))) = found else {
            continue;
        };
        // "due by", "d'ici le", "au plus tard avant".
        let mut cut = i;
        while cut > 1 && (by(cut - 1) || folded[cut - 1] == "d" || TAIL.contains(&folded[cut - 1]))
        {
            cut -= 1;
        }
        if asks_nothing(&folded[..i]) {
            continue;
        }
        let text = said[..spans[cut].0]
            .trim()
            .trim_end_matches([',', ':', '-', '('])
            .trim();
        if text.chars().count() < 6 || out.iter().any(|p| p.text == text) {
            continue;
        }
        out.push(Promise {
            text: text.chars().take(120).collect(),
            day,
            month,
            year,
        });
        if out.len() == 6 {
            break;
        }
    }
    out
}

/// What a Markdown doc says.
pub fn of_doc(doc: &str) -> Insight {
    let tables = tables_of(doc);
    let words = doc
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .any(|l| l.chars().any(char::is_alphanumeric));
    let start = doc
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty() && !l.starts_with("# "))
        .collect::<Vec<_>>()
        .join("\n");
    Insight {
        offers: None,
        budget: budget_in(doc),
        trend: None,
        steps: steps_of(doc),
        figures: tables.iter().find_map(figures_of),
        states: tables.iter().find_map(states_of),
        promises: promises_of(doc),
        empty: !words,
        short: start.chars().count() <= MAX_START && !start.is_empty(),
        start: start.chars().take(MAX_START).collect(),
    }
}

/// What is kept of the beginning of a doc, in characters.
const MAX_START: usize = 700;

/// "8 km", "71,5 kg", "42": the number, and what it counts.
fn measure(text: &str) -> Option<(f64, String)> {
    let text = text.trim();
    let end = text
        .char_indices()
        .take_while(|(i, c)| c.is_ascii_digit() || matches!(c, '.' | ',') || (*i == 0 && *c == '-'))
        .last()
        .map(|(i, c)| i + c.len_utf8())?;
    let (n, unit) = (amount(&text[..end])?.0, text[end..].trim());
    let word = unit.chars().count() <= 6 && !unit.chars().any(|c| c.is_ascii_digit() || c == ':');
    word.then(|| (n, unit.to_owned()))
}

/// Where a day stands among the others, and after how long they start again
/// (a date without its year, a day of the week).
fn moment(text: &str) -> Option<(f64, Option<f64>)> {
    let said = fold(text.trim());
    let w = words(&said);
    let day = |y: Option<i32>, m: u32, d: u32| {
        let at = f64::from(y.unwrap_or(0)) * 372.0 + f64::from(m * 31 + d);
        (at, y.is_none().then_some(372.0))
    };
    let month = |x: &str| {
        MONTHS
            .iter()
            .position(|m| m.contains(&x))
            .map(|m| m as u32 + 1)
    };
    let numbers: Option<Vec<u32>> = w.iter().map(|x| x.parse().ok()).collect();
    match numbers.as_deref() {
        Some([y, m, d]) if *y >= 1000 => return Some(day(Some(*y as i32), *m, *d)),
        Some([d, m, y]) => {
            let (d, m) = if *m > 12 { (m, d) } else { (d, m) };
            return Some(day(Some(*y as i32), *m, *d));
        }
        Some([d, m]) => return Some(day(None, *m, *d)),
        Some([n]) => return Some((f64::from(*n), None)),
        _ => {}
    }
    if let Some((d, m, y)) = day_in(&w) {
        return Some(day(y, m, d));
    }
    if let Some(m) = w.first().and_then(|x| month(x)) {
        let year = w.get(1).and_then(|y| y.parse().ok());
        return Some(day(year, m, 0));
    }
    const WEEK: [&[&str]; 7] = [
        &["mon", "monday", "lun", "lundi"],
        &["tue", "tues", "tuesday", "mar", "mardi"],
        &["wed", "wednesday", "mer", "mercredi"],
        &["thu", "thur", "thurs", "thursday", "jeu", "jeudi"],
        &["fri", "friday", "ven", "vendredi"],
        &["sat", "saturday", "sam", "samedi"],
        &["sun", "sunday", "dim", "dimanche"],
    ];
    if let [x] = w[..]
        && let Some(d) = WEEK.iter().position(|d| d.contains(&x))
    {
        return Some((d as f64, Some(7.0)));
    }
    // "Week 3", "S12".
    let digits: String = said.chars().filter(char::is_ascii_digit).collect();
    (w.len() <= 2)
        .then(|| digits.parse().ok())
        .flatten()
        .map(|n| (n, None))
}

/// Are these days written the oldest first (`Some(true)`), the newest first,
/// or in no order anyone can tell?
fn oldest_first<'a>(days: impl Iterator<Item = &'a str>) -> Option<bool> {
    let days: Vec<_> = days.map(moment).collect::<Option<_>>()?;
    let turn = days.first()?.1;
    if days.iter().any(|d| d.1 != turn) {
        return None;
    }
    // The whole way, when each step goes this way: a year passes once.
    let way = |sign: f64| {
        let steps = days.windows(2).map(|w| (w[1].0 - w[0].0) * sign);
        match turn {
            _ if steps.clone().all(|s| s >= 0.0) => Some(steps.sum::<f64>()),
            Some(turn) => {
                Some(steps.map(|s| s.rem_euclid(turn)).sum()).filter(|all: &f64| *all <= turn * 0.9)
            }
            None => None,
        }
    };
    match (way(1.0), way(-1.0)) {
        (Some(a), Some(b)) => Some(a <= b),
        (a, b) => a.map(|_| true).or(b.map(|_| false)),
    }
}

/// A figure that is followed: a column of days, and the first column that has
/// a number on each. Runs, weights, savings, readings of a meter.
fn trend_of(cells: &Cells) -> Option<Trend> {
    let (header, rows) = cells.split_first()?;
    let heads: Vec<String> = header.iter().map(|(h, _)| fold(h.trim())).collect();
    #[rustfmt::skip]
    const WHEN: &[&str] = &[
        "date", "day", "week", "month", "year", "when", "jour", "semaine", "mois", "annee", "quand",
    ];
    let when = heads
        .iter()
        .position(|h| h.split(' ').any(|w| WHEN.contains(&w)))?;
    let rows: Vec<_> = rows
        .iter()
        .filter(|r| {
            r.get(when)
                .is_some_and(|x| !x.0.trim().is_empty() && !sums_up(&fold(&x.0)))
        })
        .collect();
    (0..heads.len())
        .filter(|c| *c != when && !heads[*c].is_empty())
        .filter(|c| {
            !matches!(
                heads[*c].as_str(),
                "id" | "no" | "n" | "nr" | "number" | "numero" | "nights" | "nuits"
            )
        })
        // What each thing cost is a list of things, not a figure followed.
        .filter(|c| !any(&heads[*c], PRICE) || heads.len() == 2)
        .filter(|c| !many_moneys(cells, *c))
        .find_map(|c| {
            let read = |r: &&Vec<(String, Option<f64>)>| {
                let (text, n) = r.get(c)?;
                match n {
                    Some(n) => Some((*n, unit_in(text).unwrap_or_default())),
                    None => measure(text),
                }
            };
            let mut points = Vec::new();
            let mut unit = String::new();
            for r in &rows {
                match read(r) {
                    Some((n, u)) => {
                        if unit.is_empty() {
                            unit = u;
                        }
                        points.push((r[when].0.trim().to_owned(), n));
                    }
                    // To come, or not measured. Words make it another column.
                    None if r.get(c).is_none_or(|x| x.0.trim().is_empty()) => {}
                    None => return None,
                }
            }
            if points.len() < 3 {
                return None;
            }
            if !oldest_first(points.iter().map(|p| p.0.as_str()))? {
                points.reverse();
            }
            points.drain(..points.len().saturating_sub(MAX_POINTS));
            if unit.is_empty() {
                unit = unit_in(&header[c].0).unwrap_or_default();
            }
            Some(Trend {
                about: header[c].0.trim().to_owned(),
                unit,
                points,
            })
        })
}

/// Who or what is chosen among: a list of things to buy is not one.
const CHOSEN: &[&str] = &[
    "contractor",
    "artisan",
    "company",
    "entreprise",
    "societe",
    "supplier",
    "fournisseur",
    "vendor",
    "provider",
    "prestataire",
    "quote",
    "devis",
    "offer",
    "offre",
    "option",
    "choice",
    "choix",
    "hotel",
    "flat",
    "apartment",
    "appart",
    "logement",
    "house",
    "maison",
    "venue",
    "lieu",
    "salle",
    "caterer",
    "traiteur",
    "photograph",
    "airline",
    "insurer",
    "assureur",
    "agency",
    "agence",
    "school",
    "ecole",
    "model",
];

/// The budget a doc gives in one line of words.
fn budget_in(doc: &str) -> Option<(f64, String)> {
    let lines = doc.lines().filter(|l| !l.trim_start().starts_with('|'));
    let mut found = lines.filter_map(|l| {
        let said = fold(l);
        let after = &said[said.find("budget")?..];
        let from = after.find(|c: char| c.is_ascii_digit())?;
        // Digits, and the marks between thousands: a comma or a full stop
        // with a space after it ends the number.
        let said: Vec<(usize, char)> = after[from..].char_indices().collect();
        let digits_at = |i: usize, n: usize| {
            (i..i + n).all(|i| said.get(i).is_some_and(|c| c.1.is_ascii_digit()))
        };
        let long = (0..said.len())
            .find(|i| match said[*i].1 {
                ',' | '.' | '\'' => !digits_at(i + 1, 1),
                ' ' | '\u{a0}' | '\u{202f}' => !digits_at(i + 1, 3) || digits_at(i + 4, 1),
                c => !c.is_ascii_digit(),
            })
            .map_or(after.len() - from, |i| said[i].0);
        let (digits, rest) = after[from..].split_at(long);
        let rest = rest.trim_start();
        let (rest, times) = match rest.strip_prefix('k') {
            Some(r) if !r.starts_with(char::is_alphabetic) => (r.trim_start(), 1000.0),
            _ => (rest, 1.0),
        };
        if rest.starts_with("million") || rest.starts_with("m€") {
            return None;
        }
        // Said to be money, right there: "€8,500", "8,500 euros".
        let money = |t: &str| ["€", "$", "£"].iter().any(|m| t.contains(m));
        let words = ["€", "$", "£", "eur", "dollar", "pound"];
        if !money(&after[..from]) && !words.iter().any(|m| rest.starts_with(m)) {
            return None;
        }
        let unit = ["€", "$", "£"]
            .into_iter()
            .find(|m| after[..from].contains(m) || rest.starts_with(m))
            .or(rest.starts_with("eur").then_some("€"))
            .unwrap_or_default();
        amount(digits).map(|a| (a.0 * times, unit.to_owned()))
    });
    let budget = found.next()?;
    // Two of them: which one is for this?
    (found.next().is_none() && budget.0 >= 10.0).then_some(budget)
}

/// A column of names and one of prices, nothing added up.
fn offers_of(cells: &Cells) -> Option<Offers> {
    let (header, rows) = cells.split_first()?;
    let heads: Vec<String> = header.iter().map(|(h, _)| fold(h.trim())).collect();
    let price = heads
        .iter()
        .position(|h| any(h, PRICE) && !any(h, NOT_AN_AMOUNT))?;
    let name = (0..heads.len())
        .find(|c| *c != price && rows.iter().all(|r| r.get(*c).is_none_or(|x| x.1.is_none())))?;
    if !any(&heads[name], CHOSEN) || many_moneys(cells, price) {
        return None;
    }
    // A day to pay by, or one it was paid: bills, unless they are called
    // offers.
    #[rustfmt::skip]
    const BILL: &[&str] = &["date", "due", "paid", "paye", "echeance", "invoice", "facture"];
    let offers = [
        "quote", "devis", "offer", "offre", "option", "choice", "choix",
    ];
    if !any(&heads[name], &offers) && heads.iter().any(|h| any(h, BILL)) {
        return None;
    }
    let also = (0..heads.len()).find(|c| *c != price && *c != name && !heads[*c].is_empty());
    let mut prices: Vec<Offer> = rows
        .iter()
        .filter_map(|r| {
            Some(Offer {
                name: r.get(name)?.0.trim().to_owned(),
                price: r.get(price)?.1?,
                also: also
                    .and_then(|c| r.get(c))
                    .map(|x| x.0.trim())
                    .filter(|x| x.chars().count() <= 16)
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .filter(|o| !o.name.is_empty() && o.price > 0.0)
        .collect();
    prices.sort_by(|a, b| a.price.total_cmp(&b.price));
    (2..=8).contains(&prices.len()).then(|| Offers {
        unit: unit_in(&header[price].0)
            .or_else(|| rows.iter().find_map(|r| unit_in(&r.get(price)?.0)))
            .unwrap_or_default(),
        prices,
    })
}

/// The first lines of a table nothing here understands, for Hubio to read.
fn first_rows(cells: &Cells) -> String {
    let mut out = String::new();
    for r in cells
        .iter()
        .filter(|r| r.iter().any(|c| !c.0.trim().is_empty()))
        .take(9)
    {
        let line: Vec<&str> = r.iter().take(6).map(|c| c.0.trim()).collect();
        let line = format!("| {} |\n", line.join(" | "));
        if out.len() + line.len() > MAX_START {
            break;
        }
        out.push_str(&line);
    }
    out
}

/// What a table says.
pub fn of_table(cells: &Cells) -> Insight {
    let (figures, states) = (figures_of(cells), states_of(cells));
    Insight {
        steps: None,
        start: first_rows(cells),
        offers: (figures.is_none() && states.is_none())
            .then(|| offers_of(cells))
            .flatten(),
        trend: (figures.is_none() && states.is_none())
            .then(|| trend_of(cells))
            .flatten(),
        figures,
        states,
        // Headers alone are a table to fill.
        empty: cells
            .iter()
            .skip(1)
            .all(|r| r.iter().all(|c| c.0.trim().is_empty())),
        ..Insight::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(rows: &[&[&str]]) -> Cells {
        rows.iter()
            .map(|r| {
                r.iter()
                    .map(|c| ((*c).to_owned(), amount(c).map(|a| a.0)))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn numbers_as_people_write_them() {
        for (said, n) in [
            ("6 000 €", 6000.0),
            ("**15 000 €**", 15000.0),
            ("$1,250.50", 1250.5),
            ("1.250,50 €", 1250.5),
            ("13,3", 13.3),
            ("1,250", 1250.0),
            ("-30", -30.0),
        ] {
            assert_eq!(amount(said).map(|a| a.0), Some(n), "{said}");
        }
        for said in ["40 %", "2 kg", "", "—", "€"] {
            assert_eq!(amount(said), None, "{said}");
        }
    }

    #[test]
    fn the_next_steps_of_a_list_and_when_they_are_due() {
        let doc = "# Moving\n\n## 1. 2 à 3 mois avant\n- [x] Notice\n- [ ] Ask for **quotes**\n\
                   ```\n- [ ] not a step\n```\n## 2. 1 month before\n* [ ] Boxes\n## 4. Le jour J\n- [ ] Keys\n\
                   ## After the move\n- [ ] Unpack\n";
        let s = of_doc(doc).steps.unwrap();
        assert_eq!((s.done, s.all), (1, 5));
        assert_eq!(s.next[0].nth, 1);
        assert_eq!(s.next[0].part.as_deref(), Some("2 à 3 mois avant"));
        let lead = |months, days| Lead { months, days };
        assert_eq!(
            s.leads.iter().map(|l| (l.0, l.2)).collect::<Vec<_>>(),
            [
                (lead(2, 0), 1),
                (lead(1, 0), 1),
                (lead(0, 0), 1),
                (lead(0, -30), 1)
            ]
        );
        // One box is not a list, and a heading that counts nothing has no time.
        assert_eq!(of_doc("- [ ] alone\n").steps, None);
        assert_eq!(lead_of("Before we start"), None);
        assert_eq!(lead_of("Budget"), None);
    }

    #[test]
    fn what_came_late_is_not_late() {
        for said in ["Paid late", "Payé en retard", "Delivered late"] {
            assert_eq!(tone_of(said), Tone::Good, "{said}");
        }
        for said in ["Late", "En retard", "Overdue", "Late payment", "Blocked"] {
            assert_eq!(tone_of(said), Tone::Late, "{said}");
        }
        let deals = of_table(&cells(&[
            &["Client", "Stage"],
            &["Alma", "Late stage"],
            &["Tide", "Late stage"],
            &["Nour", "Early"],
        ]));
        assert!(
            deals
                .states
                .unwrap()
                .states
                .iter()
                .all(|s| s.tone == Tone::Plain)
        );
    }

    #[test]
    fn a_month_ends_a_sentence() {
        assert_eq!(
            sentences("À Saint-Paul, le 21 mars. Réserver avant le 10 janvier. On Jan. 5 too"),
            [
                "À Saint-Paul, le 21 mars",
                "Réserver avant le 10 janvier",
                "On Jan. 5 too"
            ]
        );
    }

    #[test]
    fn an_open_line_past_its_day_is_late() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let s = of_table(&cells(&[
            &["Client", "Amount", "Due", "Status"],
            &["Alma", "1800", "30 Nov", "Sent"],
            &["Nour", "950", "15 Jan", "Sent"],
            &["Tom", "1200", "10 Dec", "Paid"],
            &["Ferry", "640", "2026-12-20", "Late"],
            &["Odile", "100", "24 Dec", "Sent"],
        ]))
        .states
        .unwrap();
        let now = s.on(today);
        let line = |s: &States, i: usize| {
            let x = &s.states[i];
            (x.name.clone(), x.count, x.amount, x.who.join(", "))
        };
        assert_eq!(
            line(&now, 0),
            ("Late".into(), 1, Some(640.0), "Ferry".into())
        );
        assert_eq!(
            line(&now, 1),
            ("Past due".into(), 1, Some(1800.0), "Alma".into())
        );
        assert_eq!(
            line(&now, 3),
            ("Sent".into(), 2, Some(1050.0), "Nour, Odile".into())
        );
        // A month earlier, nothing was.
        let before = s.on(NaiveDate::from_ymd_opt(2026, 11, 20).unwrap());
        assert_eq!(before, s);
        // 3/12 may be March or December: late only if both are.
        assert_eq!(written("3/12/2026").len(), 2);
        assert_eq!(written("30/11/26"), [(Some(26), 11, 30)]);
        assert_eq!(
            nearest((Some(26), 11, 30), today),
            NaiveDate::from_ymd_opt(2026, 11, 30)
        );
        assert!(written("soon").is_empty());
    }

    #[test]
    fn sums_say_all_or_nothing() {
        let of = |rows: &[&[&str]]| of_table(&cells(rows)).states.unwrap().states[0].amount;
        let head: &[&str] = &["Client", "Amount", "Status"];
        let (paid, c) = (&["C", "€10", "Paid"][..], &["D", "€20", "Paid"][..]);
        let a: &[&str] = &["A", "€1200", "Late"];
        assert_eq!(
            of(&[head, a, &["B", "€900", "Late"], paid, c]),
            Some(2100.0)
        );
        assert_eq!(of(&[head, a, &["B", "$900", "Late"], paid, c]), None);
        assert_eq!(of(&[head, a, &["B", "", "Late"], paid, c]), None);
    }

    #[test]
    fn a_budget_is_one_number() {
        for (said, n) in [
            ("Budget: €8,500, 3 rooms to redo", 8500.0),
            ("Budget: €9,000. 2 quotes are in.", 9000.0),
            ("Budget: €15k", 15000.0),
            ("Budget : 8 500 € au plus", 8500.0),
            ("The budget is 1,234.50 euros", 1234.5),
        ] {
            assert_eq!(budget_in(said).map(|b| b.0), Some(n), "{said}");
        }
    }

    #[test]
    fn bills_are_not_offers() {
        let rows: &[&[&str]] = &[
            &["Supplier", "Amount", "Date"],
            &["A1", "120", "3 May"],
            &["B2", "480", "9 May"],
        ];
        assert_eq!(of_table(&cells(rows)).offers, None);
        let rows: &[&[&str]] = &[
            &["Quote", "Price", "Date"],
            &["Rivet", "120", "3 May"],
            &["Lenoir", "480", "9 May"],
        ];
        assert!(of_table(&cells(rows)).offers.is_some());
        let rows: &[&[&str]] = &[&["Quote", "Price"], &["Rivet", "€120"], &["Lenoir", "$480"]];
        assert_eq!(of_table(&cells(rows)).offers, None);
    }

    #[test]
    fn days_are_put_in_order() {
        let of = |days: &[&str]| oldest_first(days.iter().copied());
        assert_eq!(of(&["6 Dec", "13 Dec", "20 Dec"]), Some(true));
        assert_eq!(of(&["20 Dec", "13 Dec", "6 Dec"]), Some(false));
        assert_eq!(of(&["Nov", "Dec", "Jan"]), Some(true));
        assert_eq!(of(&["2026-01-04", "2025-12-28", "2025-12-21"]), Some(false));
        assert_eq!(of(&["Week 9", "Week 10", "Week 11"]), Some(true));
        assert_eq!(of(&["Mon", "Wed", "Fri"]), Some(true));
        assert_eq!(of(&["12/12/2026", "5/12/2026", "28/11/2026"]), Some(false));
        assert_eq!(of(&["3 May", "1 Dec", "9 June"]), None);
        assert_eq!(of(&["before", "after", "later"]), None);
        let t = of_table(&cells(&[
            &["Date", "Poids"],
            &["20 Dec", "71,4 kg"],
            &["13 Dec", "72 kg"],
            &["6 Dec", "72,5 kg"],
        ]));
        assert_eq!(t.trend.unwrap().points[2], ("20 Dec".into(), 71.4));
        for rows in [
            &[
                ["Day", "City", "Nights"],
                ["1", "Porto", "2"],
                ["3", "Braga", "1"],
                ["4", "Faro", "3"],
            ],
            &[
                ["Date", "What", "Amount"],
                ["1 May", "Paint", "20"],
                ["3 May", "Wood", "50"],
                ["4 May", "Nails", "3"],
            ],
        ] {
            let rows: Vec<&[&str]> = rows.iter().map(|r| &r[..]).collect();
            assert_eq!(of_table(&cells(&rows)).trend, None);
        }
    }

    #[test]
    fn a_figure_written_down_day_after_day() {
        let t = of_table(&cells(&[
            &["Date", "Km", "Pace"],
            &["6 Dec", "8", "5:58"],
            &["13 Dec", "10", "5:51"],
            &["20 Dec", "11", "5:44"],
            &["27 Dec", "", ""],
            &["Total", "29", ""],
        ]))
        .trend
        .unwrap();
        assert_eq!((t.about.as_str(), t.unit.as_str()), ("Km", ""));
        assert_eq!(
            t.points,
            [("6 Dec", 8.0), ("13 Dec", 10.0), ("20 Dec", 11.0)].map(|(d, n)| (d.to_owned(), n))
        );
        let t = of_table(&cells(&[
            &["Semaine", "Humeur", "Poids"],
            &["1", "bien", "72,5 kg"],
            &["2", "moyen", "72 kg"],
            &["3", "bien", "71,4 kg"],
        ]))
        .trend
        .unwrap();
        assert_eq!((t.about.as_str(), t.unit.as_str()), ("Poids", "kg"));
        assert_eq!(t.points[2].1, 71.4);
        // Two points say nothing yet, and a plan of days has no figure.
        for rows in [
            &[["Date", "Km"], ["6 Dec", "8"], ["9 Dec", "9"]][..],
            &[
                ["Day", "Place"],
                ["1", "Porto"],
                ["2", "Braga"],
                ["3", "Lisbon"],
            ][..],
        ] {
            let rows: Vec<&[&str]> = rows.iter().map(|r| &r[..]).collect();
            assert_eq!(of_table(&cells(&rows)).trend, None);
        }
    }

    #[test]
    fn who_has_not_answered_is_waited_for() {
        let s = of_table(&cells(&[
            &["Nom", "Réponse"],
            &["Odile", "Oui"],
            &["Julie", ""],
            &["Samir"],
            &["Claire", "Non"],
            &["Total", ""],
        ]))
        .states
        .unwrap();
        assert_eq!(s.all, 4);
        let wait = s.states.iter().find(|s| s.tone == Tone::Waiting).unwrap();
        assert_eq!((wait.name.as_str(), wait.count), ("No answer", 2));
        assert_eq!(wait.who, ["Julie", "Samir"]);
        // Nobody was asked yet.
        let empty = [&["Nom", "Réponse"][..], &["Odile", ""], &["Julie", ""]];
        assert_eq!(of_table(&cells(&empty)).states, None);
    }

    #[test]
    fn a_budget_with_its_total_and_its_cap() {
        let f = of_table(&cells(&[
            &[
                "Poste de dépense",
                "Budget prévisionnel (€)",
                "Dépense réelle (€)",
                "Écart (€)",
                "Reste à payer (€)",
            ],
            &["Budget total alloué", "2500", "2500", "0", "0"],
            &["Camion", "800", "0", "800", "800"],
            &["Cartons", "100", "40", "60", "60"],
            &["Dépôt", "1730", "0", "1000", "1000"],
            &["Total dépensé", "2630", "40", "", ""],
            &["Solde restant", "-130", "2460", "", ""],
        ]))
        .figures
        .unwrap();
        assert_eq!(
            (f.planned, f.spent, f.cap),
            (Some(2630.0), Some(40.0), Some(2500.0))
        );
        assert_eq!(f.over(), Some(130.0));
        assert_eq!(f.unit, "€");
        assert_eq!(f.parts[0].label, "Dépôt");
        assert_eq!(f.lines, 3);

        let doc = "| Poste de dépense | Montant estimé (€) | Pourcentage du budget |\n| :--- | :--- | :--- |\n\
                   | **Traiteur** | 6 000 € | 40 % |\n| **Lieu** | 4 500 € | 30 % |\n| **Total** | **10 500 €** | **100 %** |\n";
        let f = of_doc(doc).figures.unwrap();
        assert_eq!((f.planned, f.spent, f.cap), (Some(10500.0), None, None));
        assert_eq!(f.over(), None);
    }

    #[test]
    fn a_table_that_is_not_a_budget_is_not_made_one() {
        for t in [
            cells(&[&["Code", "Day", "Qty"], &["a", "1", "2"], &["b", "2", "3"]]),
            cells(&[&["Item", "Price"], &["a", ""], &["b", ""]]),
            cells(&[&["What", "Cost"], &["Train", "0"], &["Hotel", "0"]]),
            cells(&[]),
        ] {
            assert_eq!(of_table(&t).figures, None);
        }
    }

    #[test]
    fn the_answers_of_a_list() {
        let s = of_table(&cells(&[
            &["Nom", "Prénom", "RSVP", "Nombre de personnes"],
            &["Dupont", "Jean", "Confirmé", "2"],
            &["Bernard", "Lucas", "En attente", "2"],
            &["Martin", "Sophie", "Confirmé", "1"],
            &["Thomas", "Chloé", "Refusé", "0"],
        ]))
        .states
        .unwrap();
        assert_eq!((s.about.as_str(), s.all), ("RSVP", 4));
        assert_eq!(s.states[0].tone, Tone::Good);
        assert_eq!((s.states[0].count, s.states[0].people), (2, Some(3.0)));
        assert_eq!(s.states[1].who, ["Lucas Bernard"]);
        assert_eq!(s.states[2].tone, Tone::Bad);
        // A column of notes is not a state.
        let notes = cells(&[
            &["Task", "Status"],
            &["a", "waiting for the answer of the town hall"],
            &["b", "ok"],
        ]);
        assert_eq!(of_table(&notes).states, None);
    }

    #[test]
    fn a_file_to_fill_is_empty() {
        assert!(of_doc("# Notes\n\n").empty);
        assert!(!of_doc("# Notes\n\nhello").empty);
        assert!(of_table(&cells(&[&["Item", "Price"], &["", ""]])).empty);
        assert!(of_table(&cells(&[])).empty);
    }

    /// What a reviewer found: a space after the words, accents, words in
    /// other words, prices that are no budget.
    #[test]
    fn ordinary_words_are_not_taken_for_others() {
        let s = of_doc("- [ ] Écrire au propriétaire \n- [x] Payé \n")
            .steps
            .unwrap();
        assert_eq!((s.done, s.all), (1, 2));
        assert_eq!(lead_of("À faire avant le jour J"), None);
        assert_eq!(lead_of("The day before"), Some(Lead { months: 0, days: 1 }));
        for (said, tone) in [
            ("À confirmer", Tone::Waiting),
            ("Non confirmé", Tone::Waiting),
            ("Unpaid", Tone::Waiting),
            ("Impayé", Tone::Waiting),
            ("Présent", Tone::Good),
            ("Incomplete", Tone::Waiting),
            ("Ne vient pas", Tone::Bad),
            ("Not paid yet", Tone::Waiting),
            ("Confirmé", Tone::Good),
            ("En attente", Tone::Waiting),
            ("Refusé", Tone::Bad),
        ] {
            assert_eq!(tone_of(said), tone, "{said}");
        }
        let quotes = cells(&[&["Mover", "Quote"], &["Alpha", "800 €"], &["Beta", "950 €"]]);
        assert_eq!(of_table(&quotes).figures, None);
        let budget = cells(&[
            &["Poste", "Prévu"],
            &["Solde traiteur", "3000 €"],
            &["Sommier", "400 €"],
            &["Total", "3400 €"],
        ]);
        let f = of_table(&budget).figures.unwrap();
        assert_eq!((f.planned, f.lines), (Some(3400.0), 2));
    }
}
