//! The Web pages of the hubs (lot W2, docs/web.md): which pages a hub's Web
//! tab lists, kept or open, and the pages closed lately.
//!
//! The shell draws a page while it is on screen (a view, forgotten when it
//! closes); the core remembers the list, so that pages survive a restart.
//! Only the user reads and writes it (audience `User`): an agent does not
//! see what one browses (W4 will let Hubio see a hub's pages).
//!
//! - A **kept** page stays in its hub until the user closes it, and its
//!   sites keep their cookies (the connection is kept).
//! - An **open** page is archived into the closed pages once it has not
//!   been used for `archive_after_hours` (Settings › Web pages, 12 h by
//!   default, 0 = never). Until then its sites keep their cookies if
//!   `keep_signed_in` (default), otherwise they are forgotten when the shell
//!   closes the page, as for a visit.
//!
//! - Hubio **names and groups** the pages (lot W3): when a hub's pages
//!   change, the core starts a pass of `org.hubio.web-pages`, an agent
//!   reduced to two tools (`web_pages_get`, `web_pages_arrange`) that sees
//!   only titles and addresses (site and path). A name or a group the user
//!   changed is never touched again; Pulse says what Hubio did, with Undo.
//!
//! Kept in `<state>/web_pages.json` (in memory without `--state`).

use std::path::Path;

use std::collections::BTreeMap;

use hubio_manifest::ComponentId;
use hubio_tools::pages as tools;
use hubio_tools::{ToolError, ToolRun, UndoEntry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, now_ms};
use crate::journal::blob_ref;
use crate::protocol::TaskId;

/// The agent that names and groups the pages: started by the core only.
pub const WEB_PAGES_AGENT: &str = "org.hubio.web-pages";
/// The `purpose` of its tasks.
pub const WEB_PAGES_PURPOSE: &str = "web_pages";
/// A hub's pages are left alone this long after their last change.
const SETTLE_MS: u64 = 20_000;
/// Two passes on the same hub are this far apart at least.
const MIN_GAP_MS: u64 = 2 * 60_000;
/// A pass still running after this long is cancelled.
const RUN_TIMEOUT_MS: u64 = 5 * 60_000;

const STATE_FILE: &str = "web_pages.json";
const MAX_URL: usize = 4096;
const MAX_TITLE: usize = 300;
/// Pages listed at most, open and kept together, in all hubs.
const MAX_OPEN: usize = 500;
/// Closed pages remembered at most, per hub.
const MAX_CLOSED_PER_HUB: usize = 50;
/// Main-frame sites remembered per page (sign-in flows go through a few).
const MAX_SITES: usize = 16;
/// The longest archive delay one can choose: 30 days.
const MAX_ARCHIVE_HOURS: u32 = 720;

/// Settings › Web pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebPagePrefs {
    /// An open page not used for this long is archived; 0 = never.
    pub archive_after_hours: u32,
    /// Open pages keep their cookies until they are archived.
    pub keep_signed_in: bool,
    /// Hubio names and groups the pages (W3).
    pub tidy: bool,
}

impl Default for WebPagePrefs {
    fn default() -> Self {
        Self {
            archive_after_hours: 12,
            keep_signed_in: true,
            tidy: true,
        }
    }
}

/// A group of pages in a hub's Web tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebGroup {
    pub id: String,
    pub hub: String,
    pub name: String,
    /// Made or renamed by the user: Hubio leaves it alone.
    #[serde(default)]
    pub by_user: bool,
}

/// Hubio's passes on a hub's pages.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TidyState {
    /// The pages changed (added, navigated, retitled) at this time, and
    /// no pass has seen them since.
    pub dirty_ms: Option<u64>,
    pub last_run_ms: u64,
    /// The pass running, and the page ids it numbered (`web_pages_get`).
    pub task: Option<TaskId>,
    pub numbers: Vec<String>,
    pub requested: bool,
    /// The last arrangement by Hubio, and the last change by the user.
    pub arranged_ms: u64,
    pub edited_ms: u64,
    /// The address of each numbered page when Hubio read it: a page that
    /// went elsewhere since keeps its name.
    pub urls: Vec<String>,
    /// The pass that already arranged the pages (once per pass).
    pub arranged_task: Option<TaskId>,
    /// After an Undo, Hubio leaves the hub alone until then (unless asked).
    pub held_until_ms: u64,
    /// Passes started on this hub today (`runs_day` = days since 1970).
    pub runs_day: u64,
    pub runs_today: u32,
}

/// A page of a hub's Web tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebPageRecord {
    pub id: String,
    /// The hub; empty for a page without a hub (Home's Web tab, W6).
    pub hub: String,
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub kept: bool,
    /// The sites (registrable domains) the page has shown in its main
    /// frame: their cookies are kept with the page.
    #[serde(default)]
    pub sites: Vec<String>,
    pub opened_ms: u64,
    pub used_ms: u64,
    /// Closed by the user, or archived (`archived`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_ms: Option<u64>,
    #[serde(default)]
    pub archived: bool,
    /// The short name the sidebar shows (by Hubio, or by the user if
    /// `name_by_user`); empty: the page's own title.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub name_by_user: bool,
    /// Its group ([`WebGroup::id`]), and whether the user put it there or
    /// took it out (then Hubio does not move it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default)]
    pub group_by_user: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WebPages {
    #[serde(default)]
    next_group: u64,
    #[serde(default)]
    pub groups: Vec<WebGroup>,
    /// Per hub (`""`: pages without a hub).
    #[serde(default)]
    pub tidy: BTreeMap<String, TidyState>,
    #[serde(default)]
    next: u64,
    #[serde(default)]
    pub prefs: WebPagePrefs,
    /// Kept and open pages, in the order of the sidebar.
    #[serde(default)]
    pub open: Vec<WebPageRecord>,
    /// Closed pages, the most recent first.
    #[serde(default)]
    pub closed: Vec<WebPageRecord>,
    /// What open pages showed when the user last opened Hubio over them
    /// (lot W4): in memory only, never written.
    #[serde(skip)]
    pub texts: BTreeMap<String, PageText>,
}

/// What a page showed, read by the shell when the user opened Hubio over
/// it. Text from the site: Hubio reads it as untrusted (`os_open`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageText {
    pub url: String,
    pub text: String,
    pub selection: String,
    pub truncated: bool,
    pub at_ms: u64,
}

/// How a request names the page the user is visiting: a visit is no page of
/// a Web tab, it has no number and is not in the catalogue.
pub const VISIT: &str = "page:visit";
/// Its key in [`WebPages::texts`].
const VISIT_KEY: &str = "visit";

/// Longest text and selection kept for a page.
pub const PAGE_TEXT_MAX: usize = 20_000;
pub const PAGE_SELECTION_MAX: usize = 8_000;
/// A page's text is given to Hubio this long after it was read.
const PAGE_TEXT_FRESH_MS: u64 = 30 * 60_000;

impl WebPages {
    /// Archives the open pages not used since `archive_after_hours`.
    /// Returns true if something moved.
    pub fn archive_stale(&mut self, now: u64) -> bool {
        let hours = self.prefs.archive_after_hours;
        if hours == 0 {
            return false;
        }
        let limit = u64::from(hours) * 3_600_000;
        let (stale, live): (Vec<_>, Vec<_>) = std::mem::take(&mut self.open)
            .into_iter()
            .partition(|p| !p.kept && now.saturating_sub(p.used_ms) >= limit);
        self.open = live;
        let moved = !stale.is_empty();
        for mut page in stale {
            page.closed_ms = Some(now);
            page.archived = true;
            self.push_closed(page);
        }
        moved
    }

    fn push_closed(&mut self, page: WebPageRecord) {
        let hub = page.hub.clone();
        self.closed.insert(0, page);
        let mut seen = 0;
        self.closed.retain(|p| {
            if p.hub != hub {
                return true;
            }
            seen += 1;
            seen <= MAX_CLOSED_PER_HUB
        });
    }

    /// The sites whose cookies the pages keep: those of kept pages, and of
    /// open pages if `keep_signed_in`.
    pub fn kept_sites(&self) -> Vec<String> {
        let mut sites: Vec<String> = self
            .open
            .iter()
            .filter(|p| p.kept || self.prefs.keep_signed_in)
            .flat_map(|p| p.sites.iter().cloned())
            .collect();
        sites.sort();
        sites.dedup();
        sites
    }
}

fn check_text(what: &str, text: &str, max: usize) -> anyhow::Result<()> {
    anyhow::ensure!(text.chars().count() <= max, "{what} is too long");
    anyhow::ensure!(
        !text.chars().any(char::is_control),
        "{what} has control characters"
    );
    Ok(())
}

fn page_json(p: &WebPageRecord) -> Value {
    json!({
        "id": p.id, "hub": p.hub, "url": p.url, "title": p.title, "kept": p.kept,
        "used_ms": p.used_ms, "opened_ms": p.opened_ms,
        "closed_ms": p.closed_ms, "archived": p.archived, "sites": p.sites,
        "name": p.name, "name_by_user": p.name_by_user, "group": p.group,
    })
}

impl Core {
    /// Reads `<dir>/web_pages.json`. Called by `open_state`.
    pub(crate) fn load_web_pages(&mut self, dir: &Path) {
        let path = dir.join(STATE_FILE);
        self.web_pages = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| match serde_json::from_str(&text) {
                Ok(pages) => Some(pages),
                Err(e) => {
                    eprintln!("hubiod: {STATE_FILE} unreadable, starting empty: {e}");
                    None
                }
            })
            .unwrap_or_default();
        self.web_pages_path = Some(path);
    }

    fn save_web_pages(&mut self) -> anyhow::Result<()> {
        // Pages are in the catalog (os_search, os_open: lot W4).
        self.index.catalog.dirty = true;
        let Some(path) = &self.web_pages_path else {
            return Ok(());
        };
        crate::files::write_atomic(path, &serde_json::to_vec_pretty(&self.web_pages)?)?;
        Ok(())
    }

    fn check_page_hub(&self, hub: &str) -> anyhow::Result<()> {
        if !hub.is_empty() {
            self.hub(hub)?;
        }
        Ok(())
    }

    /// The pages of `hub` (`""`: pages without a hub; `None`: all), after
    /// archiving the stale ones, with the settings.
    pub fn web_pages(&mut self, hub: Option<&str>) -> anyhow::Result<Value> {
        if self.web_pages.archive_stale(now_ms()) {
            self.save_web_pages()?;
        }
        let of_hub = |p: &&WebPageRecord| hub.is_none_or(|h| p.hub == h);
        let open: Vec<Value> = self
            .web_pages
            .open
            .iter()
            .filter(of_hub)
            .map(page_json)
            .collect();
        let closed: Vec<Value> = self
            .web_pages
            .closed
            .iter()
            .filter(of_hub)
            .map(page_json)
            .collect();
        let groups: Vec<&WebGroup> = self
            .web_pages
            .groups
            .iter()
            .filter(|g| hub.is_none_or(|h| g.hub == h))
            .collect();
        let tidying = hub.is_some_and(|h| {
            self.web_pages
                .tidy
                .get(h)
                .and_then(|t| t.task)
                .is_some_and(|t| self.tasks.get(&t).is_some_and(|t| !t.state.is_terminal()))
        });
        Ok(
            json!({"prefs": self.web_pages.prefs, "open": open, "closed": closed,
                  "groups": groups, "tidying": tidying}),
        )
    }

    /// Adds a page to `hub` (no `id`) or updates one: its address, title,
    /// whether it is kept, the sites its main frame showed (`sites`, from
    /// the shell; only registrable domains are taken). Each call counts as a use (the archive delay
    /// starts again). The site of `url` joins the page's sites.
    pub fn web_page_save(
        &mut self,
        id: Option<&str>,
        hub: Option<&str>,
        url: &str,
        title: Option<&str>,
        kept: Option<bool>,
        sites: &[String],
    ) -> anyhow::Result<Value> {
        check_text("address", url, MAX_URL)?;
        let host = hubio_manifest::web::visit_host(url)
            .filter(|_| url.starts_with("https://"))
            .ok_or_else(|| anyhow::anyhow!("only https:// pages on a domain name"))?;
        let site = hubio_manifest::web::site_of(&host).unwrap_or(host);
        if let Some(title) = title {
            check_text("title", title, MAX_TITLE)?;
        }
        let now = now_ms();
        let index = match id {
            Some(id) => self
                .web_pages
                .open
                .iter()
                .position(|p| p.id == id)
                .ok_or_else(|| anyhow::anyhow!("no open page {id}"))?,
            None => {
                let hub = hub.unwrap_or("");
                self.check_page_hub(hub)?;
                anyhow::ensure!(self.web_pages.open.len() < MAX_OPEN, "too many open pages");
                self.web_pages.next += 1;
                let page = WebPageRecord {
                    id: format!("p{}", self.web_pages.next),
                    hub: hub.to_owned(),
                    url: String::new(),
                    title: String::new(),
                    kept: false,
                    sites: Vec::new(),
                    opened_ms: now,
                    used_ms: now,
                    closed_ms: None,
                    archived: false,
                    name: String::new(),
                    name_by_user: false,
                    group: None,
                    group_by_user: false,
                };
                self.web_pages.open.push(page);
                self.web_pages.open.len() - 1
            }
        };
        let page = &mut self.web_pages.open[index];
        let moved = site_and_path(&page.url) != site_and_path(url);
        if moved && !page.name_by_user {
            // Hubio's name was for the page it was: back to the title.
            page.name.clear();
        }
        let retitled = title.is_some_and(|t| t.trim() != page.title) && page.name.is_empty();
        let changed = id.is_none() || moved || retitled;
        page.url = url.to_owned();
        if let Some(title) = title {
            page.title = title.trim().to_owned();
        }
        if changed {
            let hub = page.hub.clone();
            self.web_pages.tidy.entry(hub).or_default().dirty_ms = Some(now);
        }
        let page = &mut self.web_pages.open[index];
        if let Some(kept) = kept {
            page.kept = kept;
        }
        page.used_ms = now;
        // The sites its main frame showed (the shell's list: sign-in hops
        // too), then the current one, which is never evicted.
        let others = sites
            .iter()
            .map(|s| s.trim_end_matches('.').to_ascii_lowercase())
            .filter(|s| hubio_manifest::web::site_of(s).as_deref() == Some(s.as_str()));
        for s in others.chain(std::iter::once(site.clone())) {
            if page.sites.contains(&s) {
                continue;
            }
            if page.sites.len() >= MAX_SITES {
                let old = page.sites.iter().position(|x| *x != site).unwrap_or(0);
                page.sites.remove(old);
            }
            page.sites.push(s);
        }
        let result = page_json(page);
        self.save_web_pages()?;
        Ok(result)
    }

    /// Closes a page: it goes to the closed pages of its hub (kept or not,
    /// as it was: reopened, it is again). Its sites
    /// lose their cookies when the shell closes its view, unless another
    /// page keeps them.
    pub fn web_page_close(&mut self, id: &str) -> anyhow::Result<Value> {
        let Some(index) = self.web_pages.open.iter().position(|p| p.id == id) else {
            // Closed already (by the sidebar before the shell, or archived):
            // the same answer, so that the shell forgets its sites.
            return self
                .web_pages
                .closed
                .iter()
                .find(|p| p.id == id)
                .map(page_json)
                .ok_or_else(|| anyhow::anyhow!("no page {id}"));
        };
        let mut page = self.web_pages.open.remove(index);
        self.web_pages.texts.remove(&page.id);
        page.closed_ms = Some(now_ms());
        page.archived = false;
        let result = page_json(&page);
        self.web_pages.push_closed(page);
        self.save_web_pages()?;
        Ok(result)
    }

    /// Opens a closed page again, at the end of its hub's open pages.
    pub fn web_page_reopen(&mut self, id: &str) -> anyhow::Result<Value> {
        let index = self
            .web_pages
            .closed
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("no closed page {id}"))?;
        self.check_page_hub(&self.web_pages.closed[index].hub.clone())?;
        anyhow::ensure!(self.web_pages.open.len() < MAX_OPEN, "too many open pages");
        let mut page = self.web_pages.closed.remove(index);
        page.closed_ms = None;
        page.archived = false;
        page.used_ms = now_ms();
        let result = page_json(&page);
        self.web_pages.open.push(page);
        self.save_web_pages()?;
        Ok(result)
    }

    /// Forgets the closed pages of `hub` (`None`: all).
    pub fn web_pages_clear_closed(&mut self, hub: Option<&str>) -> anyhow::Result<Value> {
        let before = self.web_pages.closed.len();
        self.web_pages
            .closed
            .retain(|p| hub.is_some_and(|h| p.hub != h));
        self.save_web_pages()?;
        Ok(json!({"cleared": before - self.web_pages.closed.len()}))
    }

    /// Settings › Web pages. What is absent does not change.
    pub fn set_web_page_settings(
        &mut self,
        archive_after_hours: Option<u32>,
        keep_signed_in: Option<bool>,
        tidy: Option<bool>,
    ) -> anyhow::Result<Value> {
        if let Some(hours) = archive_after_hours {
            anyhow::ensure!(
                hours <= MAX_ARCHIVE_HOURS,
                "archive delay must be at most {MAX_ARCHIVE_HOURS} hours (0 = never)"
            );
            self.web_pages.prefs.archive_after_hours = hours;
        }
        if let Some(keep) = keep_signed_in {
            self.web_pages.prefs.keep_signed_in = keep;
        }
        if let Some(tidy) = tidy {
            self.web_pages.prefs.tidy = tidy;
        }
        self.save_web_pages()?;
        Ok(json!(self.web_pages.prefs))
    }

    /// The sites whose cookies the shell must not forget for the pages.
    /// Archives the stale pages first: an archived page keeps nothing.
    pub fn web_kept_sites(&mut self) -> anyhow::Result<Value> {
        if self.web_pages.archive_stale(now_ms()) {
            self.save_web_pages()?;
        }
        Ok(json!(self.web_pages.kept_sites()))
    }

    /// A deleted hub takes its pages with it.
    pub(crate) fn drop_hub_web_pages(&mut self, hub: &str) {
        let before = self.web_pages.open.len() + self.web_pages.closed.len();
        self.web_pages.open.retain(|p| p.hub != hub);
        self.web_pages.closed.retain(|p| p.hub != hub);
        self.web_pages.groups.retain(|g| g.hub != hub);
        self.web_pages.tidy.remove(hub);
        if before != self.web_pages.open.len() + self.web_pages.closed.len()
            && let Err(e) = self.save_web_pages()
        {
            eprintln!("hubiod: {STATE_FILE} not saved: {e}");
        }
    }
}

/// A name typed by the user or written by Hubio: one line, trimmed.
fn clean_name(name: &str, max: usize) -> anyhow::Result<String> {
    let name: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    anyhow::ensure!(
        name.chars().count() <= max,
        "a name has {max} characters at most"
    );
    Ok(name)
}

/// What Hubio sees of an address: the site and the path, never the query
/// (it may hold a token) nor the fragment.
fn address_for_agent(url: &str) -> String {
    // A long segment mixing letters and digits may be a token (a share
    // link, a reset link): it is left out.
    let token = |seg: &str| {
        seg.len() > 40
            || (seg.len() >= 16
                && seg.chars().any(|c| c.is_ascii_digit())
                && seg.chars().any(|c| c.is_ascii_alphabetic())
                && !seg.contains('-'))
    };
    let address = site_and_path(url);
    let shown: Vec<&str> = address
        .split('/')
        .filter(|seg| !seg.is_empty())
        .map(|seg| if token(seg) { "…" } else { seg })
        .take(6)
        .collect();
    shown.join("/").chars().take(100).collect()
}

/// The site and path of an address, without scheme, query or fragment.
fn site_and_path(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let rest = &rest[..end];
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    format!("{host}/{}", path.trim_end_matches('/'))
}

/// Two snapshots (`pages_snapshot`) give the same names and groups.
fn same_arrangement(a: &Value, b: &Value) -> bool {
    a == b
}

/// Pages whose name changed between two snapshots.
fn count_renamed(before: &Value, after: &Value) -> usize {
    let name_of = |v: &Value, id: &str| {
        v["pages"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["id"] == id)
            .map(|p| p["name"].clone())
    };
    after["pages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| {
            let id = p["id"].as_str().unwrap_or("");
            name_of(before, id) != Some(p["name"].clone())
        })
        .count()
}

/// Passes Hubio may start on one hub in a day.
const MAX_RUNS_PER_DAY: u32 = 12;
/// After an Undo, Hubio leaves the hub alone this long.
const HOLD_AFTER_UNDO_MS: u64 = 12 * 3_600_000;

impl Core {
    // ---- What Hubio sees of a page (lot W4) ----

    /// The shell read what the page `id` shows (the user opened Hubio over
    /// it): kept in memory, for `os_open` on that page.
    pub fn web_page_text_set(
        &mut self,
        id: &str,
        url: &str,
        text: &str,
        selection: &str,
        truncated: bool,
    ) -> anyhow::Result<Value> {
        let (name, page_url) = if id == VISIT_KEY {
            anyhow::ensure!(
                hubio_manifest::web::visit_host(url).is_some(),
                "only https:// pages on a domain name"
            );
            (String::new(), url.to_owned())
        } else {
            let page = self
                .web_pages
                .open
                .iter()
                .find(|p| p.id == id)
                .ok_or_else(|| anyhow::anyhow!("no open page {id}"))?;
            // The page went elsewhere since: what it showed is not this page
            // (the address the page itself gave, fragment aside).
            let bare = |u: &str| u.split('#').next().unwrap_or("").to_owned();
            anyhow::ensure!(
                bare(&page.url) == bare(url),
                "the page is no longer at this address"
            );
            (page.name.clone(), page.url.clone())
        };
        let cut = |t: &str, max: usize| -> (String, bool) {
            (t.chars().take(max).collect(), t.chars().count() > max)
        };
        let (text, t1) = cut(text, PAGE_TEXT_MAX);
        let (selection, t2) = cut(selection, PAGE_SELECTION_MAX);
        // Only open pages, and only fresh texts, stay.
        let now = now_ms();
        let open: Vec<String> = self.web_pages.open.iter().map(|p| p.id.clone()).collect();
        self.web_pages.texts.retain(|k, t| {
            (k == VISIT_KEY || open.contains(k)) && now.saturating_sub(t.at_ms) < PAGE_TEXT_FRESH_MS
        });
        self.web_pages.texts.insert(
            id.to_owned(),
            PageText {
                url: page_url,
                text,
                selection,
                truncated: truncated || t1 || t2,
                at_ms: now_ms(),
            },
        );
        Ok(json!({"ok": true, "page": format!("page:{id}"), "name": name}))
    }

    /// What the visited page showed when the user asked about it, while it
    /// is fresh.
    pub(crate) fn visit_text(&self) -> Option<&PageText> {
        self.web_pages
            .texts
            .get(VISIT_KEY)
            .filter(|t| now_ms().saturating_sub(t.at_ms) < PAGE_TEXT_FRESH_MS)
    }

    /// The user asked `task`, or the request it was started for, about the
    /// page they were visiting.
    pub(crate) fn asked_about_visit(&self, task: TaskId) -> bool {
        let mut at = Some(task);
        while let Some(t) = at.and_then(|id| self.task(id).ok()) {
            if t.description.contains(VISIT) {
                return true;
            }
            at = t.parent;
        }
        false
    }

    /// What `os_open` gives of a page: its name, title, address (no query),
    /// group, and what it showed if the user opened Hubio over it lately.
    pub(crate) fn page_for_agent(&self, id: &str) -> anyhow::Result<Value> {
        if id == VISIT_KEY {
            let t = self
                .visit_text()
                .ok_or_else(|| anyhow::anyhow!("{VISIT} is gone"))?;
            let mut out = json!({
                "address": format!("https://{}", address_for_agent(&t.url)),
                "visit": "the user is only visiting it: it is kept nowhere, so cite it by its name in plain text, never with <Item>",
                "shown": t.text,
            });
            if !t.selection.is_empty() {
                out["selection"] = json!(t.selection);
            }
            if t.truncated {
                out["truncated"] = json!(true);
            }
            return Ok(out);
        }
        let p = self
            .web_pages
            .open
            .iter()
            .chain(&self.web_pages.closed)
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("page:{id} is gone"))?;
        let group = p
            .group
            .as_ref()
            .and_then(|g| self.web_pages.groups.iter().find(|x| x.id == *g))
            .map(|g| g.name.clone());
        let mut out = json!({
            "name": if p.name.is_empty() { Value::Null } else { json!(p.name) },
            "title": p.title.chars().take(300).collect::<String>(),
            "address": format!("https://{}", address_for_agent(&p.url)),
            "group": group,
            "kept": p.kept,
            "open": p.closed_ms.is_none(),
        });
        let fresh =
            self.web_pages.texts.get(id).filter(|t| {
                t.url == p.url && now_ms().saturating_sub(t.at_ms) < PAGE_TEXT_FRESH_MS
            });
        match fresh {
            Some(t) => {
                if !t.selection.is_empty() {
                    out["selection"] = json!(t.selection);
                }
                out["shown"] = json!(t.text);
                if t.truncated {
                    out["truncated"] = json!(true);
                }
            }
            None => {
                out["shown"] = Value::Null;
                out["how_to_read"] = json!(
                    "Its text is not here: the user has not opened you over this page lately. \
                     web_read on its address reads the public page (not what the user sees signed in)."
                );
            }
        }
        Ok(out)
    }

    // ---- What the user changes by hand ----

    /// Renames a page (`""`: back to its own title, and Hubio may name it
    /// again). A name typed by the user is never changed by Hubio.
    pub fn web_page_rename(&mut self, id: &str, name: &str) -> anyhow::Result<Value> {
        let name = clean_name(name, tools::MAX_NAME)?;
        let now = now_ms();
        let page = self
            .web_pages
            .open
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("no open page {id}"))?;
        page.name_by_user = !name.is_empty();
        page.name = name;
        let result = page_json(page);
        let hub = page.hub.clone();
        self.web_pages.tidy.entry(hub).or_default().edited_ms = now;
        self.save_web_pages()?;
        Ok(result)
    }

    /// Renames a group: it becomes the user's, Hubio leaves it alone.
    pub fn web_group_rename(&mut self, id: &str, name: &str) -> anyhow::Result<Value> {
        let name = clean_name(name, tools::MAX_GROUP)?;
        anyhow::ensure!(!name.is_empty(), "a group needs a name");
        let now = now_ms();
        let group = self
            .web_pages
            .groups
            .iter_mut()
            .find(|g| g.id == id)
            .ok_or_else(|| anyhow::anyhow!("no group {id}"))?;
        group.name = name;
        group.by_user = true;
        let result = json!(group);
        let hub = group.hub.clone();
        self.web_pages.tidy.entry(hub).or_default().edited_ms = now;
        self.save_web_pages()?;
        Ok(result)
    }

    /// Moves an open page to another hub (`""`: Home's Web tab, no hub).
    /// It leaves its group; its name stays.
    pub fn web_page_move(&mut self, id: &str, hub: &str) -> anyhow::Result<Value> {
        self.check_page_hub(hub)?;
        let page = self
            .web_pages
            .open
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("no open page {id}"))?;
        if page.hub == hub {
            return Ok(page_json(page));
        }
        let result = self.move_page_record(id, hub, true);
        self.save_web_pages()?;
        Ok(result)
    }

    /// Moves the record of an open page (not saved). The page leaves its
    /// group and counts as used now, so it is not archived right after.
    fn move_page_record(&mut self, id: &str, hub: &str, mark_dest: bool) -> Value {
        let now = now_ms();
        let Some(page) = self.web_pages.open.iter_mut().find(|p| p.id == id) else {
            return Value::Null;
        };
        let from = std::mem::replace(&mut page.hub, hub.to_owned());
        page.group = None;
        page.group_by_user = false;
        page.used_ms = now;
        let result = page_json(page);
        let from_tidy = self.web_pages.tidy.entry(from).or_default();
        from_tidy.edited_ms = now;
        from_tidy.dirty_ms = Some(now);
        let to_tidy = self.web_pages.tidy.entry(hub.to_owned()).or_default();
        to_tidy.edited_ms = now;
        if mark_dest {
            to_tidy.dirty_ms = Some(now);
        }
        result
    }

    /// "Make it a hub": a new hub named as the group, with the group's
    /// open pages; the group goes. A name Hubio gave the group (read from
    /// sites) stays marked as written by an agent on the hub.
    pub fn web_group_make_hub(&mut self, id: &str) -> anyhow::Result<Value> {
        let group = self
            .web_pages
            .groups
            .iter()
            .find(|g| g.id == id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no group {id}"))?;
        let members: Vec<String> = self
            .web_pages
            .open
            .iter()
            .filter(|p| p.group.as_deref() == Some(id) && p.hub == group.hub)
            .map(|p| p.id.clone())
            .collect();
        if members.is_empty() {
            anyhow::bail!("group {id} has no open page");
        }
        let mut hub = self.create_hub("user", &group.name, "")?;
        let hub_id = hub["id"].as_str().unwrap_or_default().to_owned();
        if !group.by_user
            && let Some(h) = self.hubs.hubs.get_mut(&hub_id)
        {
            h.agent_named = Some(true);
            h.untrusted_words = Some(true);
            self.save_hubs()?;
            hub = self.get_hub(&hub_id)?;
        }
        self.web_pages.groups.retain(|g| g.id != id);
        for p in self.web_pages.closed.iter_mut() {
            if p.group.as_deref() == Some(id) {
                p.group = None;
            }
        }
        for page in &members {
            // Hubio does not regroup the new hub at once: its name is the group.
            self.move_page_record(page, &hub_id, false);
        }
        self.save_web_pages()?;
        Ok(json!({"hub": hub, "pages": members}))
    }

    /// Ungroups: the group goes, its pages stay, out of any group (Hubio
    /// does not group them again).
    pub fn web_group_remove(&mut self, id: &str) -> anyhow::Result<Value> {
        let index = self
            .web_pages
            .groups
            .iter()
            .position(|g| g.id == id)
            .ok_or_else(|| anyhow::anyhow!("no group {id}"))?;
        let group = self.web_pages.groups.remove(index);
        for p in self
            .web_pages
            .open
            .iter_mut()
            .chain(self.web_pages.closed.iter_mut())
        {
            if p.group.as_deref() == Some(id) {
                p.group = None;
                p.group_by_user = true;
            }
        }
        self.web_pages.tidy.entry(group.hub).or_default().edited_ms = now_ms();
        self.save_web_pages()?;
        Ok(json!({"removed": id}))
    }

    /// "Tidy now": a pass of Hubio on the pages of `hub`.
    pub fn web_pages_tidy(&mut self, hub: &str) -> anyhow::Result<Value> {
        anyhow::ensure!(
            self.web_pages.prefs.tidy,
            "turn on “Let Hubio name and group my pages” first (Settings › Web pages)"
        );
        let agent: ComponentId = WEB_PAGES_AGENT.parse().expect("valid id");
        anyhow::ensure!(
            self.components.contains_key(&agent) && self.is_enabled(&agent),
            "Hubio's pages agent ({WEB_PAGES_AGENT}) is missing or turned off (Components)"
        );
        self.check_page_hub(hub)?;
        self.web_pages
            .tidy
            .entry(hub.to_owned())
            .or_default()
            .requested = true;
        let task = self.web_pages_tick(now_ms())?;
        anyhow::ensure!(task.is_some(), "Hubio is already tidying these pages");
        Ok(json!({"task": task}))
    }

    // ---- When Hubio passes ----

    /// Starts a pass of Hubio on a hub whose pages changed, once they have
    /// settled. Called every few seconds by the server, and by "Tidy now".
    /// Returns the task created.
    pub fn web_pages_tick(&mut self, now: u64) -> anyhow::Result<Option<TaskId>> {
        if !self.web_pages.prefs.tidy {
            return Ok(None);
        }
        let agent: ComponentId = WEB_PAGES_AGENT.parse().expect("valid id");
        if !self.components.contains_key(&agent) || !self.is_enabled(&agent) {
            return Ok(None);
        }
        let today = now / 86_400_000;
        let live = |t: &TidyState| {
            t.task
                .filter(|id| self.tasks.get(id).is_some_and(|t| !t.state.is_terminal()))
        };
        // One pass at a time, over all hubs (unless it timed out).
        let busy = self
            .web_pages
            .tidy
            .values()
            .any(|t| live(t).is_some() && now.saturating_sub(t.last_run_ms) < RUN_TIMEOUT_MS);
        let mut due = None;
        let mut dropped = Vec::new();
        for (hub, t) in &self.web_pages.tidy {
            let has_pages = self.web_pages.open.iter().any(|p| p.hub == *hub);
            if !has_pages {
                if t.requested || t.dirty_ms.is_some() {
                    dropped.push(hub.clone());
                }
                continue;
            }
            if busy {
                continue;
            }
            let runs = if t.runs_day == today { t.runs_today } else { 0 };
            let settled = t
                .dirty_ms
                .is_some_and(|d| now.saturating_sub(d) >= SETTLE_MS)
                && now.saturating_sub(t.last_run_ms) >= MIN_GAP_MS
                && now >= t.held_until_ms
                && runs < MAX_RUNS_PER_DAY;
            if t.requested || settled {
                due = Some((hub.clone(), live(t)));
                break;
            }
        }
        for hub in dropped {
            let t = self.web_pages.tidy.entry(hub).or_default();
            t.requested = false;
            t.dirty_ms = None;
        }
        let Some((hub, previous)) = due else {
            return Ok(None);
        };
        if let Some(old) = previous {
            self.emit(old, "task_cancelled", json!({}))?;
            self.audit(
                "hubiod",
                json!({"type": "task_cancelled", "task": old, "why": "pages pass timed out"}),
            )?;
        }
        let place = if hub.is_empty() {
            "the pages without a hub".to_owned()
        } else {
            format!("the hub “{}”", self.hub_name(&hub))
        };
        let description = format!(
            "Name and group the Web pages of {place}. Call web_pages_get, then web_pages_arrange \
             once if names or groups would help; if everything already reads well, change nothing. \
             Then say in one line what you did."
        );
        let id = self.next_task;
        let limits = self.reply_budget();
        let hash = self.journal.put_blob(&description)?;
        self.emit(
            id,
            "task_created",
            json!({"description": blob_ref(&hash), "budget": limits.actions, "limits": limits,
                   "agent": agent, "purpose": WEB_PAGES_PURPOSE}),
        )?;
        self.audit(
            "hubiod",
            json!({"type": "task_created", "task": id, "description": description, "budget": limits.actions,
                   "limits": limits, "agent": agent, "purpose": WEB_PAGES_PURPOSE}),
        )?;
        let t = self.web_pages.tidy.entry(hub).or_default();
        t.task = Some(id);
        t.last_run_ms = now;
        t.dirty_ms = None;
        t.requested = false;
        t.held_until_ms = 0;
        t.numbers.clear();
        t.urls.clear();
        t.arranged_task = None;
        if t.runs_day != today {
            t.runs_day = today;
            t.runs_today = 0;
        }
        t.runs_today += 1;
        self.save_web_pages()?;
        Ok(Some(id))
    }

    /// The hub a pass works on: only `org.hubio.web-pages`, on a task the
    /// core started for that hub.
    fn pages_pass_hub(&self, caller: &ComponentId, task: TaskId) -> Result<String, ToolError> {
        let t = self
            .tasks
            .get(&task)
            .ok_or_else(|| ToolError::Failed(format!("unknown task {task}")))?;
        if caller.as_str() != WEB_PAGES_AGENT || t.purpose.as_deref() != Some(WEB_PAGES_PURPOSE) {
            return Err(ToolError::Invalid(
                "only Hubio names and groups the Web pages, on its own passes".into(),
            ));
        }
        self.web_pages
            .tidy
            .iter()
            .find(|(_, s)| s.task == Some(task))
            .map(|(hub, _)| hub.clone())
            .ok_or_else(|| ToolError::Invalid("this pass is over".into()))
    }

    /// `web_pages_get`: titles and addresses only.
    pub(crate) fn web_pages_get_tool(
        &mut self,
        caller: &ComponentId,
        task: TaskId,
    ) -> Result<ToolRun, ToolError> {
        let hub = self.pages_pass_hub(caller, task)?;
        if !self.web_pages.prefs.tidy {
            return Err(ToolError::Invalid(
                "the user turned off “Let Hubio name and group my pages”: stop here".into(),
            ));
        }
        let pages: Vec<&WebPageRecord> = self
            .web_pages
            .open
            .iter()
            .filter(|p| p.hub == hub)
            .collect();
        let numbers: Vec<String> = pages.iter().map(|p| p.id.clone()).collect();
        let urls: Vec<String> = pages.iter().map(|p| p.url.clone()).collect();
        let group_name = |id: &Option<String>| {
            id.as_ref()
                .and_then(|id| self.web_pages.groups.iter().find(|g| g.id == *id))
                .map(|g| g.name.clone())
        };
        let listed: Vec<Value> = pages
            .iter()
            .enumerate()
            .map(|(i, p)| {
                json!({
                    "page": i + 1,
                    "title": p.title.chars().take(160).collect::<String>(),
                    "address": address_for_agent(&p.url),
                    "name": p.name,
                    "named_by": if p.name.is_empty() { Value::Null } else if p.name_by_user { json!("user") } else { json!("you") },
                    "group": group_name(&p.group),
                    "placed_by_user": p.group_by_user,
                    "kept": p.kept,
                })
            })
            .collect();
        let groups: Vec<Value> = self
            .web_pages
            .groups
            .iter()
            .filter(|g| g.hub == hub)
            .map(|g| json!({"name": g.name, "made_by": if g.by_user { "user" } else { "you" }}))
            .collect();
        let output = json!({
            "pages": listed,
            "groups": groups,
            "rules": "Name a page by what it is for, in a few words (often the site's subject plus the page's topic). \
                      Group pages only when 2 or more clearly belong together. Pages named by the user, groups made by the user \
                      and pages placed by the user stay as they are.",
        });
        if let Some(t) = self.web_pages.tidy.get_mut(&hub) {
            t.numbers = numbers;
            t.urls = urls;
        }
        Ok(ToolRun {
            output: output.to_string(),
            labels: crate::protocol::Labels::default(),
            undo: None,
        })
    }

    /// The names and groups of a hub, to give back on Undo.
    fn pages_snapshot(&self, hub: &str) -> Value {
        let pages: Vec<Value> = self
            .web_pages
            .open
            .iter()
            .chain(&self.web_pages.closed)
            .filter(|p| p.hub == hub)
            .map(|p| {
                json!({"id": p.id, "name": p.name, "name_by_user": p.name_by_user,
                            "group": p.group, "group_by_user": p.group_by_user})
            })
            .collect();
        let groups: Vec<&WebGroup> = self
            .web_pages
            .groups
            .iter()
            .filter(|g| g.hub == hub)
            .collect();
        json!({"pages": pages, "groups": groups})
    }

    /// `web_pages_arrange`. Everything is checked before anything changes:
    /// a wrong page number changes nothing.
    pub(crate) fn web_pages_arrange_tool(
        &mut self,
        caller: &ComponentId,
        task: TaskId,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let a = tools::ArrangeArgs::parse(args)?;
        let hub = self.pages_pass_hub(caller, task)?;
        if !self.web_pages.prefs.tidy {
            return Err(ToolError::Invalid(
                "the user turned off “Let Hubio name and group my pages”: change nothing".into(),
            ));
        }
        let state = self.web_pages.tidy.get(&hub).cloned().unwrap_or_default();
        if state.numbers.is_empty() {
            return Err(ToolError::Invalid("call web_pages_get first".into()));
        }
        if state.arranged_task == Some(task) {
            return Err(ToolError::Invalid(
                "you already arranged these pages in this pass: stop here".into(),
            ));
        }
        let id_of = |n: u32| -> Result<String, ToolError> {
            state
                .numbers
                .get((n as usize).wrapping_sub(1))
                .cloned()
                .ok_or_else(|| ToolError::Invalid(format!("there is no page {n}")))
        };
        // A page that went somewhere else since web_pages_get keeps its name.
        let unchanged = |id: &str| {
            let i = state.numbers.iter().position(|x| x == id);
            let url = self
                .web_pages
                .open
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.url.as_str());
            i.and_then(|i| state.urls.get(i)).map(String::as_str) == url
        };
        let mut names: Vec<(String, String)> = Vec::new();
        for n in &a.names {
            let id = id_of(n.page)?;
            let name = clean_name(&n.name, tools::MAX_NAME)
                .map_err(|e| ToolError::Invalid(e.to_string()))?;
            if unchanged(&id) {
                names.push((id, name));
            }
        }
        let mut wanted: Vec<(String, Vec<String>)> = Vec::new();
        for g in &a.groups {
            let name = clean_name(&g.name, tools::MAX_GROUP)
                .map_err(|e| ToolError::Invalid(e.to_string()))?;
            let mut members = Vec::new();
            for n in &g.pages {
                let id = id_of(*n)?;
                if !members.contains(&id) {
                    members.push(id);
                }
            }
            wanted.push((name, members));
        }

        // Checked: now change.
        let before = self.pages_snapshot(&hub);
        for (id, name) in names {
            if let Some(p) = self.web_pages.open.iter_mut().find(|p| p.id == id)
                && !p.name_by_user
                && p.hub == hub
            {
                p.name = name;
            }
        }
        // Hubio's groups are replaced (a group of the same name keeps its
        // id); the user's stay, with their pages.
        let old: Vec<WebGroup> = self
            .web_pages
            .groups
            .iter()
            .filter(|g| g.hub == hub && !g.by_user)
            .cloned()
            .collect();
        let old_ids: Vec<&str> = old.iter().map(|g| g.id.as_str()).collect();
        self.web_pages
            .groups
            .retain(|g| !old_ids.contains(&g.id.as_str()));
        for p in self
            .web_pages
            .open
            .iter_mut()
            .chain(self.web_pages.closed.iter_mut())
        {
            if p.group.as_deref().is_some_and(|g| old_ids.contains(&g)) {
                p.group = None;
            }
        }
        let mut grouped = 0;
        let mut groups = 0;
        for (name, ids) in wanted {
            let members: Vec<String> = ids
                .into_iter()
                .filter(|id| {
                    self.web_pages.open.iter().any(|p| {
                        p.id == *id && p.hub == hub && p.group.is_none() && !p.group_by_user
                    })
                })
                .collect();
            if members.len() < 2 {
                continue;
            }
            let gid = match old.iter().find(|g| g.name == name) {
                Some(g) => g.id.clone(),
                None => {
                    self.web_pages.next_group += 1;
                    format!("g{}", self.web_pages.next_group)
                }
            };
            for p in self.web_pages.open.iter_mut() {
                if members.contains(&p.id) {
                    p.group = Some(gid.clone());
                }
            }
            grouped += members.len();
            groups += 1;
            self.web_pages.groups.push(WebGroup {
                id: gid,
                hub: hub.clone(),
                name,
                by_user: false,
            });
        }
        let after = self.pages_snapshot(&hub);
        let t = self.web_pages.tidy.entry(hub.clone()).or_default();
        t.arranged_task = Some(task);
        // Nothing changed: no Pulse, nothing to undo.
        if same_arrangement(&before, &after) {
            self.save_web_pages()
                .map_err(|e| ToolError::Failed(e.to_string()))?;
            return Ok(ToolRun {
                output: json!({"ok": true, "changed": false}).to_string(),
                labels: crate::protocol::Labels::default(),
                undo: None,
            });
        }
        let named = count_renamed(&before, &after);
        let ungrouped = old.len();
        let at = now_ms().max(t.arranged_ms + 1);
        t.arranged_ms = at;
        self.save_web_pages()
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        let _ = self.audit(
            caller.as_str(),
            json!({"type": "web_pages_arranged", "task": task, "hub": hub, "named": named,
                   "groups": groups, "grouped": grouped}),
        );
        if named > 0 || groups > 0 || ungrouped > 0 {
            let place = if hub.is_empty() {
                "Home".to_owned()
            } else {
                self.hub_name(&hub)
            };
            self.pulse_web_pages_arranged(task, &hub, &place, named, grouped, groups);
        }
        Ok(ToolRun {
            output: json!({"ok": true, "named": named, "groups": groups,
                           "note": "The user sees what you did in the top bar, with Undo."})
            .to_string(),
            labels: crate::protocol::Labels::default(),
            undo: Some(UndoEntry::WebPagesRestore {
                hub,
                before,
                to_ms: at,
            }),
        })
    }

    // ---- Undo ----

    /// Why Hubio's arrangement can't be undone now.
    pub(crate) fn web_pages_undo_blocked(&self, entry: &UndoEntry) -> Option<String> {
        let UndoEntry::WebPagesRestore { hub, to_ms, .. } = entry else {
            return None;
        };
        if !hub.is_empty() && self.hub(hub).is_err() {
            return Some("the hub is gone".into());
        }
        let t = self.web_pages.tidy.get(hub)?;
        if t.arranged_ms != *to_ms {
            Some("the pages were arranged again since: left as they are".into())
        } else if t.edited_ms > *to_ms {
            Some("you changed the pages since: left as they are".into())
        } else {
            None
        }
    }

    pub(crate) fn web_pages_undo(&mut self, entry: &UndoEntry) -> anyhow::Result<String> {
        if let Some(why) = self.web_pages_undo_blocked(entry) {
            anyhow::bail!(why);
        }
        let UndoEntry::WebPagesRestore { hub, before, .. } = entry else {
            anyhow::bail!("not a change to the Web pages");
        };
        let groups: Vec<WebGroup> = serde_json::from_value(before["groups"].clone())?;
        self.web_pages.groups.retain(|g| g.hub != *hub);
        self.web_pages.groups.extend(groups);
        for b in before["pages"].as_array().into_iter().flatten() {
            let Some(id) = b["id"].as_str() else { continue };
            if let Some(p) = self
                .web_pages
                .open
                .iter_mut()
                .chain(self.web_pages.closed.iter_mut())
                .find(|p| p.id == id)
            {
                p.name = b["name"].as_str().unwrap_or("").to_owned();
                p.name_by_user = b["name_by_user"].as_bool().unwrap_or(false);
                p.group = b["group"].as_str().map(str::to_owned);
                p.group_by_user = b["group_by_user"].as_bool().unwrap_or(false);
            }
        }
        // Pages added since keep no group that is gone.
        let ids: Vec<String> = self.web_pages.groups.iter().map(|g| g.id.clone()).collect();
        for p in self
            .web_pages
            .open
            .iter_mut()
            .chain(self.web_pages.closed.iter_mut())
        {
            if p.hub == *hub && p.group.as_ref().is_some_and(|g| !ids.contains(g)) {
                p.group = None;
            }
        }
        let t = self.web_pages.tidy.entry(hub.clone()).or_default();
        t.arranged_ms = now_ms().max(t.arranged_ms + 1);
        // The user undid it: Hubio leaves this hub alone for a while.
        t.held_until_ms = now_ms() + HOLD_AFTER_UNDO_MS;
        t.dirty_ms = None;
        self.save_web_pages()?;
        Ok("the pages have their names and groups back".into())
    }

    pub(crate) fn describe_web_pages_change(entry: &UndoEntry) -> Option<String> {
        matches!(entry, UndoEntry::WebPagesRestore { .. })
            .then(|| "named and grouped the Web pages".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::identity::Peer;
    use crate::policy::Policy;
    use crate::protocol::{Request, Response};

    fn call(core: &mut Core, json: Value) -> Response {
        let req: Request = serde_json::from_value(json).unwrap();
        core.handle_as(&Peer::User, req)
    }

    fn ok(core: &mut Core, json: Value) -> Value {
        let r = call(core, json);
        assert!(r.ok, "{:?}", r.error);
        r.result.unwrap()
    }

    fn core_with_hub() -> (Core, String) {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        let hub = ok(
            &mut core,
            json!({"method": "create_hub", "params": {"name": "Lisbon trip"}}),
        );
        (core, hub["id"].as_str().unwrap().to_owned())
    }

    #[test]
    fn pages_are_kept_closed_and_reopened() {
        let (mut core, hub) = core_with_hub();
        let page = ok(
            &mut core,
            json!({"method": "web_page_save", "params": {"hub": hub, "url": "https://www.lisboacard.org/prices", "title": "Prices"}}),
        );
        let id = page["id"].as_str().unwrap().to_owned();
        assert_eq!(page["kept"], false);
        // Navigating updates the page and adds the site.
        ok(
            &mut core,
            json!({"method": "web_page_save", "params": {"id": id, "url": "https://accounts.example.com/login", "kept": true}}),
        );
        let sites = ok(&mut core, json!({"method": "web_kept_sites"}));
        assert_eq!(sites, json!(["example.com", "lisboacard.org"]));
        // The shell's sign-in hops; not a host, not a public suffix.
        ok(
            &mut core,
            json!({"method": "web_page_save", "params": {"id": id, "url": "https://accounts.example.com/login", "sites": ["sso.net", "www.sso.org", "com"]}}),
        );
        let sites = ok(&mut core, json!({"method": "web_kept_sites"}));
        assert_eq!(sites, json!(["example.com", "lisboacard.org", "sso.net"]));
        let list = ok(
            &mut core,
            json!({"method": "web_pages", "params": {"hub": hub}}),
        );
        assert_eq!(list["open"][0]["title"], "Prices");
        assert_eq!(list["open"][0]["kept"], true);
        // Closing moves it to the closed pages; its sites are no longer kept.
        ok(
            &mut core,
            json!({"method": "web_page_close", "params": {"id": id}}),
        );
        assert_eq!(
            ok(&mut core, json!({"method": "web_kept_sites"})),
            json!([])
        );
        let list = ok(
            &mut core,
            json!({"method": "web_pages", "params": {"hub": hub}}),
        );
        assert_eq!(list["open"], json!([]));
        assert_eq!(list["closed"][0]["id"], id);
        ok(
            &mut core,
            json!({"method": "web_page_reopen", "params": {"id": id}}),
        );
        let list = ok(
            &mut core,
            json!({"method": "web_pages", "params": {"hub": hub}}),
        );
        assert_eq!(list["open"][0]["id"], id);
        assert_eq!(list["closed"], json!([]));
    }

    #[test]
    fn only_https_pages_of_existing_hubs() {
        let (mut core, hub) = core_with_hub();
        for url in [
            "http://example.com/",
            "hubio://app/x",
            "https://192.168.1.1/",
            "javascript:alert(1)",
        ] {
            let r = call(
                &mut core,
                json!({"method": "web_page_save", "params": {"hub": hub, "url": url}}),
            );
            assert!(!r.ok, "{url} accepted");
        }
        let r = call(
            &mut core,
            json!({"method": "web_page_save", "params": {"hub": "nope", "url": "https://example.com/"}}),
        );
        assert!(!r.ok);
        // A page without a hub (Home's Web tab).
        ok(
            &mut core,
            json!({"method": "web_page_save", "params": {"url": "https://example.com/"}}),
        );
        let list = ok(
            &mut core,
            json!({"method": "web_pages", "params": {"hub": ""}}),
        );
        assert_eq!(list["open"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn open_pages_are_archived_after_the_delay_kept_ones_stay() {
        let mut pages = WebPages::default();
        for (id, kept, used) in [
            ("p1", false, 0),
            ("p2", true, 0),
            ("p3", false, 11 * 3_600_000),
        ] {
            pages.open.push(WebPageRecord {
                id: id.into(),
                hub: "h".into(),
                url: "https://example.com/".into(),
                title: String::new(),
                kept,
                sites: vec![format!("{id}.com")],
                opened_ms: 0,
                used_ms: used,
                closed_ms: None,
                archived: false,
                name: String::new(),
                name_by_user: false,
                group: None,
                group_by_user: false,
            });
        }
        assert_eq!(pages.kept_sites(), ["p1.com", "p2.com", "p3.com"]);
        assert!(pages.archive_stale(12 * 3_600_000));
        let open: Vec<&str> = pages.open.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(open, ["p2", "p3"]);
        assert!(pages.closed[0].archived);
        pages.prefs.keep_signed_in = false;
        assert_eq!(pages.kept_sites(), ["p2.com"]);
        pages.prefs.archive_after_hours = 0;
        assert!(!pages.archive_stale(u64::MAX));
    }

    #[test]
    fn settings_are_checked_and_a_deleted_hub_takes_its_pages() {
        let (mut core, hub) = core_with_hub();
        let prefs = ok(
            &mut core,
            json!({"method": "set_web_page_settings", "params": {"archive_after_hours": 24, "keep_signed_in": false}}),
        );
        assert_eq!(
            prefs,
            json!({"archive_after_hours": 24, "keep_signed_in": false, "tidy": true})
        );
        assert!(
            !call(
                &mut core,
                json!({"method": "set_web_page_settings", "params": {"archive_after_hours": 10000}})
            )
            .ok
        );
        ok(
            &mut core,
            json!({"method": "web_page_save", "params": {"hub": hub, "url": "https://example.com/"}}),
        );
        ok(
            &mut core,
            json!({"method": "delete_hub", "params": {"id": hub}}),
        );
        let list = ok(&mut core, json!({"method": "web_pages", "params": {}}));
        assert_eq!(list["open"], json!([]));
    }

    #[test]
    fn an_agent_cannot_read_the_pages() {
        let req: Request =
            serde_json::from_value(json!({"method": "web_pages", "params": {}})).unwrap();
        assert_eq!(req.audience(), crate::protocol::Audience::User);
    }

    // ---- W3: Hubio names and groups ----

    fn open_core(dir: &std::path::Path) -> Core {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"),
        )
        .unwrap();
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        core.set_home(&home).unwrap();
        core.open_state(dir.join("state"), std::time::Duration::from_secs(86_400))
            .unwrap();
        core
    }

    fn tool(core: &mut Core, agent: &str, task: u64, op: &str, name: &str, args: Value) -> Value {
        let r = core.handle_as(
            &Peer::Agent(agent.parse().unwrap()),
            serde_json::from_value(json!({"method": "call_tool", "params":
                {"task": task, "op": op, "name": name, "arguments": args, "reason": "test"}}))
            .unwrap(),
        );
        assert!(r.ok, "{:?}", r.error);
        r.result.unwrap()
    }

    fn done(out: &Value) -> bool {
        out["status"] == "done" && out["output"]["is_error"] != true
    }

    #[test]
    fn hubio_names_and_groups_never_over_the_user() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = open_core(dir.path());
        let hub = ok(
            &mut core,
            json!({"method": "create_hub", "params": {"name": "Lisbon trip"}}),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut ids = Vec::new();
        for (url, title) in [
            (
                "https://www.carris.pt/tram-28?session=secret",
                "Carris | Elétrico 28 | Horários e paragens",
            ),
            (
                "https://www.aerobus.pt/en",
                "Aerobus Lisbon – Airport shuttle to the city",
            ),
            ("https://www.lisboacard.org/prices", "Prices – Lisboa Card"),
        ] {
            let p = ok(
                &mut core,
                json!({"method": "web_page_save", "params": {"hub": hub, "url": url, "title": title}}),
            );
            ids.push(p["id"].as_str().unwrap().to_owned());
        }
        // The user names the third page.
        ok(
            &mut core,
            json!({"method": "web_page_rename", "params": {"id": ids[2], "name": "Our card"}}),
        );
        // Not before the pages settle.
        let now = now_ms();
        assert_eq!(core.web_pages_tick(now).unwrap(), None);
        let t = core
            .web_pages_tick(now + SETTLE_MS + 1)
            .unwrap()
            .expect("a pass");
        assert_eq!(
            core.task(t).unwrap().purpose.as_deref(),
            Some(WEB_PAGES_PURPOSE)
        );
        assert_eq!(core.web_pages_tick(now + SETTLE_MS + 2).unwrap(), None);
        // Another agent can't touch this pass.
        let other = core.handle_as(
            &Peer::Agent("org.hubio.assistant".parse().unwrap()),
            serde_json::from_value(json!({"method": "call_tool", "params":
                {"task": t, "op": "1", "name": "web_pages_get", "arguments": {}, "reason": "test"}}))
            .unwrap(),
        );
        assert!(!other.ok || !done(other.result.as_ref().unwrap()));
        // Arrange before reading: refused.
        let early = tool(
            &mut core,
            WEB_PAGES_AGENT,
            t,
            "1",
            "web_pages_arrange",
            json!({"names": []}),
        );
        assert!(!done(&early), "{early}");
        let got = tool(
            &mut core,
            WEB_PAGES_AGENT,
            t,
            "2",
            "web_pages_get",
            json!({}),
        );
        assert!(done(&got), "{got}");
        let text = got.to_string();
        assert!(
            text.contains(":\\\"carris.pt/tram-28") && !text.contains("secret"),
            "{text}"
        );
        let out = tool(
            &mut core,
            WEB_PAGES_AGENT,
            t,
            "3",
            "web_pages_arrange",
            json!({"names": [{"page": 1, "name": "Tram 28 · stops"}, {"page": 3, "name": "Lisboa Card"}],
                   "groups": [{"name": "Getting around", "pages": [1, 2]}]}),
        );
        assert!(done(&out), "{out}");
        let list = ok(
            &mut core,
            json!({"method": "web_pages", "params": {"hub": hub}}),
        );
        assert_eq!(list["open"][0]["name"], "Tram 28 · stops");
        assert_eq!(list["open"][2]["name"], "Our card", "the user's name stays");
        let group = list["groups"][0]["id"].as_str().unwrap().to_owned();
        assert_eq!(list["open"][0]["group"], group.as_str());
        assert_eq!(list["open"][1]["group"], group.as_str());
        assert_eq!(list["open"][2]["group"], Value::Null);
        // The pass ends; Undo (in Pulse) gives everything back.
        let r = core.handle_as(
            &Peer::Agent(WEB_PAGES_AGENT.parse().unwrap()),
            serde_json::from_value(json!({"method": "complete_task", "params": {"task": t, "summary": "Named 2 pages."}}))
                .unwrap(),
        );
        assert!(r.ok, "{:?}", r.error);
        ok(
            &mut core,
            json!({"method": "undo_task", "params": {"task": t}}),
        );
        let list = ok(
            &mut core,
            json!({"method": "web_pages", "params": {"hub": hub}}),
        );
        assert_eq!(list["open"][0]["name"], "");
        assert_eq!(list["groups"], json!([]));
        assert_eq!(list["open"][2]["name"], "Our card");
        // Ungrouped by the user: Hubio does not group these pages again.
        let t2 = core.web_pages_tidy(&hub).unwrap()["task"].as_u64().unwrap();
        tool(
            &mut core,
            WEB_PAGES_AGENT,
            t2,
            "1",
            "web_pages_get",
            json!({}),
        );
        let args = json!({"groups": [{"name": "Getting around", "pages": [1, 2]}]});
        assert!(done(&tool(
            &mut core,
            WEB_PAGES_AGENT,
            t2,
            "2",
            "web_pages_arrange",
            args.clone()
        )));
        let list = ok(
            &mut core,
            json!({"method": "web_pages", "params": {"hub": hub}}),
        );
        let g = list["groups"][0]["id"].as_str().unwrap().to_owned();
        ok(
            &mut core,
            json!({"method": "web_group_remove", "params": {"id": g}}),
        );
        // Once per pass.
        assert!(!done(&tool(
            &mut core,
            WEB_PAGES_AGENT,
            t2,
            "3",
            "web_pages_arrange",
            args.clone()
        )));
        let r = core.handle_as(
            &Peer::Agent(WEB_PAGES_AGENT.parse().unwrap()),
            serde_json::from_value(
                json!({"method": "complete_task", "params": {"task": t2, "summary": "Grouped."}}),
            )
            .unwrap(),
        );
        assert!(r.ok, "{:?}", r.error);
        let t3 = core.web_pages_tidy(&hub).unwrap()["task"].as_u64().unwrap();
        tool(
            &mut core,
            WEB_PAGES_AGENT,
            t3,
            "1",
            "web_pages_get",
            json!({}),
        );
        let same = tool(
            &mut core,
            WEB_PAGES_AGENT,
            t3,
            "2",
            "web_pages_arrange",
            args,
        );
        assert!(
            done(&same) && same.to_string().contains("changed"),
            "{same}"
        );
        let list = ok(
            &mut core,
            json!({"method": "web_pages", "params": {"hub": hub}}),
        );
        assert_eq!(list["groups"], json!([]), "{list}");
        // Turned off: no pass, and no arrangement.
        ok(
            &mut core,
            json!({"method": "set_web_page_settings", "params": {"tidy": false}}),
        );
        let refused = call(
            &mut core,
            json!({"method": "web_pages_tidy", "params": {"hub": hub}}),
        );
        assert!(!refused.ok);
        let off = tool(
            &mut core,
            WEB_PAGES_AGENT,
            t3,
            "4",
            "web_pages_arrange",
            json!({"names": []}),
        );
        assert!(!done(&off), "{off}");
    }

    #[test]
    fn hubio_name_follows_the_page() {
        assert_eq!(site_and_path("https://www.A.com/x/?q=1#f"), "a.com/x");
        let (mut core, hub) = core_with_hub();
        let page = ok(
            &mut core,
            json!({"method": "web_page_save", "params": {"hub": hub, "url": "https://a.com/x", "title": "X"}}),
        );
        let id = page["id"].as_str().unwrap().to_owned();
        core.web_pages.open[0].name = "Hubio's name".into();
        core.web_pages.tidy.get_mut(&hub).unwrap().dirty_ms = None;
        // Same page, other query: the name stays, nothing to do.
        ok(
            &mut core,
            json!({"method": "web_page_save", "params": {"id": id, "url": "https://a.com/x?y=2", "title": "X (2)"}}),
        );
        assert_eq!(core.web_pages.open[0].name, "Hubio's name");
        assert_eq!(core.web_pages.tidy[&hub].dirty_ms, None);
        // Another page: back to its title, and Hubio may look again.
        ok(
            &mut core,
            json!({"method": "web_page_save", "params": {"id": id, "url": "https://a.com/z"}}),
        );
        assert_eq!(core.web_pages.open[0].name, "");
        assert!(core.web_pages.tidy[&hub].dirty_ms.is_some());
    }

    #[test]
    fn pages_without_a_hub_move_and_make_a_hub() {
        let (mut core, hub) = core_with_hub();
        let a = ok(
            &mut core,
            json!({"method": "web_page_save", "params": {"url": "https://cosmyc.app/", "title": "Dashboard"}}),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let b = ok(
            &mut core,
            json!({"method": "web_page_save", "params": {"url": "https://github.com/cosmyc", "title": "Cosmyc"}}),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let home = ok(
            &mut core,
            json!({"method": "web_pages", "params": {"hub": ""}}),
        );
        assert_eq!(home["open"].as_array().unwrap().len(), 2);
        // A group of Home's pages becomes a hub.
        core.web_pages.next_group += 1;
        core.web_pages.groups.push(WebGroup {
            id: "g9".into(),
            hub: String::new(),
            name: "Cosmyc".into(),
            by_user: false,
        });
        for p in core.web_pages.open.iter_mut() {
            p.group = Some("g9".into());
        }
        let made = ok(
            &mut core,
            json!({"method": "web_group_make_hub", "params": {"id": "g9"}}),
        );
        let new_hub = made["hub"]["id"].as_str().unwrap().to_owned();
        let list = ok(
            &mut core,
            json!({"method": "web_pages", "params": {"hub": new_hub}}),
        );
        assert_eq!(list["open"].as_array().unwrap().len(), 2);
        assert!(core.web_pages.groups.is_empty());
        // The group's name came from Hubio: the hub says so to agents.
        assert!(core.hubs.hubs[&new_hub].named_by_agent());
        // One page moves on, to another hub, then back to Home.
        ok(
            &mut core,
            json!({"method": "web_page_move", "params": {"id": a, "hub": hub}}),
        );
        ok(
            &mut core,
            json!({"method": "web_page_move", "params": {"id": b, "hub": ""}}),
        );
        let home = ok(
            &mut core,
            json!({"method": "web_pages", "params": {"hub": ""}}),
        );
        assert_eq!(home["open"][0]["id"], b.as_str());
        let r = call(
            &mut core,
            json!({"method": "web_page_move", "params": {"id": a, "hub": "nowhere"}}),
        );
        assert!(!r.ok);
    }
}
