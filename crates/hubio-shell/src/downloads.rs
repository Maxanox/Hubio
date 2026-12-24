//! What a page of the Web gives as a file goes to the user's Downloads
//! folder. The engine hands over the bytes (third_party/servo-net,
//! `downloads.rs`); the core, which alone has the user's folders, writes
//! them (`file_receive`). Hubio shows where they are and what they became.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// A page may give a file this long after the person did something in it.
const GESTURE: Duration = Duration::from_secs(60);
/// `<a download>` and the navigation it makes.
const NAMED: Duration = Duration::from_secs(5);
/// Files one gesture gives: a page can't fill the disk from a single click.
const PER_GESTURE: u32 = 5;
/// A document opens by itself this long after the click that asked for it.
const AT_ONCE: Duration = Duration::from_secs(8);
/// As many as the list shows.
const KEPT: usize = 20;

#[derive(Debug, Clone, PartialEq)]
enum State {
    Coming,
    Done { path: String },
    Failed { why: String },
    Stopped,
}

#[derive(Debug, Clone)]
struct Download {
    id: u64,
    name: String,
    /// The site it comes from.
    from: String,
    total: Option<u64>,
    received: u64,
    state: State,
    /// A document to read rather than a file to keep: the person followed a
    /// link to it.
    read: bool,
}

#[derive(Default)]
pub struct Downloads {
    next: AtomicU64,
    list: Mutex<Vec<Download>>,
    /// The engine's name for a page → its view.
    pages: Mutex<HashMap<String, u64>>,
    /// When the person last did something in a view, and the files given
    /// since.
    touched: Mutex<HashMap<u64, (Instant, u32)>>,
    named: Mutex<HashMap<u64, Named>>,
}

struct Named {
    name: String,
    at: Instant,
    /// A navigation went through on its account.
    used: bool,
}

/// What an answer to a navigation says of itself.
pub struct Headers<'a> {
    pub url: &'a str,
    pub content_type: Option<&'a str>,
    pub disposition: Option<&'a str>,
}

/// A file to take.
#[derive(Debug, PartialEq)]
pub struct Wanted {
    pub name: String,
    pub from: String,
    pub read: bool,
}

fn essence(content_type: Option<&str>) -> Option<String> {
    let t = content_type?.split(';').next()?.trim().to_ascii_lowercase();
    (!t.is_empty()).then_some(t)
}

/// What the engine shows as a page.
fn shown(kind: &str) -> bool {
    match kind.split_once('/') {
        Some(("text", sub)) => !matches!(sub, "csv" | "calendar" | "vcard" | "x-vcard"),
        Some(("image", _)) => true,
        Some(("application", sub)) => {
            matches!(sub, "xml" | "json" | "javascript" | "x-javascript")
                || sub.ends_with("+xml")
                || sub.ends_with("+json")
        }
        Some(("multipart", _)) | None => true,
        _ => false,
    }
}

/// `Content-Disposition`: whether it is a file, and its name.
fn disposition(value: &str) -> (bool, Option<String>) {
    let mut parts = Vec::new();
    let (mut part, mut quoted, mut escaped) = (String::new(), false, false);
    for c in value.chars() {
        match c {
            _ if escaped => {
                part.push(c);
                escaped = false;
            }
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ';' if !quoted => parts.push(std::mem::take(&mut part)),
            _ => part.push(c),
        }
    }
    parts.push(part);
    let attachment = !parts[0].trim().eq_ignore_ascii_case("inline") && !parts[0].contains('=');
    let mut name = None;
    for p in &parts {
        let Some((key, value)) = p.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim().to_ascii_lowercase().as_str() {
            // `UTF-8''caf%C3%A9.pdf`: it wins, whatever the order.
            "filename*" => {
                if let Some(encoded) = value.splitn(3, '\'').nth(2) {
                    return (attachment, Some(decoded(encoded)));
                }
            }
            "filename" => name = Some(value.to_owned()),
            _ => {}
        }
    }
    (attachment, name)
}

fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
        match (bytes[i], hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) {
            (b'%', Some(a), Some(b)) => {
                out.push((a * 16 + b) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The ending of a file whose address has none.
fn ending(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "application/pdf" => "pdf",
        "application/zip" => "zip",
        "application/gzip" => "gz",
        "application/json" => "json",
        "text/csv" => "csv",
        "text/calendar" => "ics",
        "text/vcard" | "text/x-vcard" => "vcf",
        "text/plain" => "txt",
        "text/html" => "html",
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/svg+xml" => "svg",
        "image/webp" => "webp",
        "audio/mpeg" => "mp3",
        "video/mp4" => "mp4",
        _ => return None,
    })
}

/// Whether this answer is a file, and how to call it. `named`: the page
/// asked for a file (`<a download>`), with this name if it gave one.
pub fn wanted(h: &Headers, named: Option<&str>) -> Option<Wanted> {
    let kind = essence(h.content_type);
    let (attachment, said) = h.disposition.map_or((false, None), disposition);
    let displayed = kind.as_deref().is_none_or(shown);
    // What a page made itself is never a page: it only got here as a file.
    let local = h.url.starts_with("blob:") || h.url.starts_with("data:");
    if !attachment && named.is_none() && displayed && !local {
        return None;
    }
    let address = h.url.split(['?', '#']).next().unwrap_or("");
    let last = address
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'))
        .and_then(|(_, path)| path.rsplit('/').next())
        .filter(|_| !local)
        .map(decoded);
    let filled = |n: &String| !n.trim().is_empty();
    let mut name = said
        .filter(filled)
        .or_else(|| named.map(str::to_owned).filter(filled))
        .or_else(|| last.filter(filled))
        .unwrap_or_else(|| "download".into());
    if !name.trim_start_matches('.').contains('.')
        && let Some(e) = kind.as_deref().and_then(ending)
    {
        name = format!("{name}.{e}");
    }
    let from = h
        .url
        .trim_start_matches("blob:")
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
        .unwrap_or("")
        .to_owned();
    Some(Wanted {
        name,
        from,
        read: !attachment && named.is_none() && kind.as_deref() == Some("application/pdf"),
    })
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Downloads {
    /// `page`: how the engine calls the page of this view.
    pub fn page(&self, page: String, view: u64) {
        lock(&self.pages).insert(page, view);
    }

    pub fn view_of(&self, page: &str) -> Option<u64> {
        lock(&self.pages).get(page).copied()
    }

    pub fn closed(&self, view: u64) {
        lock(&self.pages).retain(|_, v| *v != view);
        lock(&self.touched).remove(&view);
        lock(&self.named).remove(&view);
    }

    /// The person did something in this view, or sent it somewhere.
    pub fn touch(&self, view: u64) {
        lock(&self.touched).insert(view, (Instant::now(), 0));
    }

    /// A page left alone gives no file, and one gesture only gives a few.
    /// `Some(true)`: it answers the click just made.
    pub fn may_give(&self, view: u64) -> Option<bool> {
        let mut touched = lock(&self.touched);
        let (at, given) = touched.get_mut(&view)?;
        let since = at.elapsed();
        if since > GESTURE || *given >= PER_GESTURE {
            return None;
        }
        *given += 1;
        Some(*given == 1 && since <= AT_ONCE)
    }

    /// The next navigation of this view is a file, with this name.
    pub fn name_next(&self, view: u64, name: &str) {
        let name = name.chars().take(300).collect();
        let named = Named {
            name,
            at: Instant::now(),
            used: false,
        };
        lock(&self.named).insert(view, named);
    }

    /// It said so, just now: one navigation goes through, not two.
    pub fn let_through(&self, view: u64) -> bool {
        lock(&self.named)
            .get_mut(&view)
            .is_some_and(|n| n.at.elapsed() <= NAMED && !std::mem::replace(&mut n.used, true))
    }

    pub fn take_name(&self, view: u64) -> Option<String> {
        let n = lock(&self.named).remove(&view)?;
        (n.at.elapsed() <= NAMED).then_some(n.name)
    }

    pub fn start(&self, wanted: &Wanted, total: Option<u64>) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let mut list = lock(&self.list);
        while list.len() >= KEPT {
            let Some(i) = list.iter().position(|d| d.state != State::Coming) else {
                break;
            };
            list.remove(i);
        }
        list.push(Download {
            id,
            name: wanted.name.clone(),
            from: wanted.from.clone(),
            total,
            received: 0,
            state: State::Coming,
            read: wanted.read,
        });
        id
    }

    fn change(&self, id: u64, f: impl FnOnce(&mut Download)) {
        if let Some(d) = lock(&self.list).iter_mut().find(|d| d.id == id) {
            f(d);
        }
    }

    /// The name kept, once made safe.
    pub fn called(&self, id: u64, name: &str) {
        self.change(id, |d| d.name = name.to_owned());
    }

    /// `false`: the person stopped it.
    pub fn more(&self, id: u64, bytes: u64) -> bool {
        self.change(id, |d| d.received += bytes);
        lock(&self.list)
            .iter()
            .any(|d| d.id == id && d.state == State::Coming)
    }

    pub fn finish(&self, id: u64, end: Result<String, String>) {
        self.change(id, |d| {
            if d.state == State::Coming {
                d.state = match end {
                    Ok(path) => State::Done { path },
                    Err(why) => State::Failed { why },
                };
            }
        });
    }

    pub fn stop(&self, id: u64) {
        self.change(id, |d| {
            if d.state == State::Coming {
                d.state = State::Stopped;
            }
        });
    }

    /// Takes one from the list, or all that ended. The files stay.
    pub fn forget(&self, id: Option<u64>) {
        lock(&self.list).retain(|d| d.state == State::Coming || id.is_some_and(|id| id != d.id));
    }

    /// The latest first.
    pub fn json(&self) -> Value {
        let list = lock(&self.list);
        let one = |d: &Download| {
            let mut v = json!({
                "id": d.id, "name": d.name, "from": d.from,
                "total": d.total, "received": d.received, "read": d.read,
            });
            match &d.state {
                State::Coming => v["state"] = json!("coming"),
                State::Stopped => v["state"] = json!("stopped"),
                State::Done { path } => {
                    v["state"] = json!("done");
                    v["path"] = json!(path);
                }
                State::Failed { why } => {
                    v["state"] = json!("failed");
                    v["why"] = json!(why);
                }
            }
            v
        };
        list.iter().rev().map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(url: &str, kind: &str, disposition: &str, named: Option<&str>) -> Option<Wanted> {
        let some = |s: &'static str| (!s.is_empty()).then_some(s);
        let (kind, disposition) = (kind.to_owned().leak(), disposition.to_owned().leak());
        wanted(
            &Headers {
                url,
                content_type: some(kind),
                disposition: some(disposition),
            },
            named,
        )
    }

    #[test]
    fn pages_stay_pages() {
        for kind in [
            "",
            "text/html; charset=utf-8",
            "text/plain",
            "image/png",
            "application/json",
            "application/xhtml+xml",
        ] {
            assert_eq!(ask("https://a.com/x", kind, "", None), None, "{kind}");
        }
        assert_eq!(ask("https://a.com/", "text/html", "inline", None), None);
    }

    #[test]
    fn files_are_taken_with_their_name() {
        let name = |u, k, d, n| ask(u, k, d, n).unwrap().name;
        let zip = "application/zip";
        assert_eq!(
            name("https://a.com/b/c%20d.zip?x=1", zip, "", None),
            "c d.zip"
        );
        assert_eq!(name("https://a.com/get", zip, "", None), "get.zip");
        assert_eq!(name("https://a.com/", zip, "", None), "download.zip");
        let said = "attachment; filename=\"a; b.txt\"";
        assert_eq!(name("https://a.com/x", "text/html", said, None), "a; b.txt");
        let both = "attachment; filename*=UTF-8''caf%C3%A9.pdf; filename=\"cafe.pdf\"";
        assert_eq!(name("https://a.com/x", "", both, None), "café.pdf");
        assert_eq!(
            name("blob:https://a.com/1-2", "text/plain", "", Some("list.txt")),
            "list.txt"
        );
        assert_eq!(
            name("blob:https://a.com/1-2", "text/csv", "", Some("")),
            "download.csv"
        );
    }

    #[test]
    fn a_pdf_followed_is_to_read_one_given_is_to_keep() {
        let pdf = "application/pdf";
        assert!(ask("https://a.com/x.pdf", pdf, "", None).unwrap().read);
        assert!(
            !ask("https://a.com/x.pdf", pdf, "attachment", None)
                .unwrap()
                .read
        );
        assert_eq!(
            ask("https://a.com:8443/x.pdf", pdf, "", None).unwrap().from,
            "a.com:8443"
        );
    }

    #[test]
    fn a_page_left_alone_gives_no_file() {
        let d = Downloads::default();
        assert_eq!(d.may_give(3), None);
        d.touch(3);
        assert_eq!(d.may_give(3), Some(true));
        for _ in 1..PER_GESTURE {
            assert_eq!(d.may_give(3), Some(false));
        }
        assert_eq!(d.may_give(3), None);
        d.touch(3);
        assert_eq!(d.may_give(3), Some(true));
        assert!(!d.let_through(3));
        d.name_next(3, "x.csv");
        assert!(d.let_through(3));
        assert!(!d.let_through(3));
        assert_eq!(d.take_name(3).as_deref(), Some("x.csv"));
        assert_eq!(d.take_name(3), None);
        d.closed(3);
        assert_eq!(d.may_give(3), None);
        // Its own page, without a name: a file all the same.
        assert!(ask("data:text/html,x", "text/html", "", None).is_some());
    }

    #[test]
    fn a_download_stopped_stays_stopped() {
        let d = Downloads::default();
        let w = ask("https://a.com/x.zip", "application/zip", "", None).unwrap();
        let id = d.start(&w, Some(10));
        assert!(d.more(id, 4));
        d.stop(id);
        assert!(!d.more(id, 4));
        d.finish(id, Ok("~/Downloads/x.zip".into()));
        assert_eq!(d.json()[0]["state"], "stopped");
        d.forget(None);
        assert_eq!(d.json(), json!([]));
    }
}
