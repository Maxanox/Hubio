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
//! Kept in `<state>/web_pages.json` (in memory without `--state`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, now_ms};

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
}

impl Default for WebPagePrefs {
    fn default() -> Self {
        Self {
            archive_after_hours: 12,
            keep_signed_in: true,
        }
    }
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
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WebPages {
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
}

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

    fn save_web_pages(&self) -> anyhow::Result<()> {
        let Some(path) = &self.web_pages_path else {
            return Ok(());
        };
        let tmp: PathBuf = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&self.web_pages)?)?;
        std::fs::rename(tmp, path)?;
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
        Ok(json!({"prefs": self.web_pages.prefs, "open": open, "closed": closed}))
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
                };
                self.web_pages.open.push(page);
                self.web_pages.open.len() - 1
            }
        };
        let page = &mut self.web_pages.open[index];
        page.url = url.to_owned();
        if let Some(title) = title {
            page.title = title.trim().to_owned();
        }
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
        if before != self.web_pages.open.len() + self.web_pages.closed.len()
            && let Err(e) = self.save_web_pages()
        {
            eprintln!("hubiod: {STATE_FILE} not saved: {e}");
        }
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
            json!({"archive_after_hours": 24, "keep_signed_in": false})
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
}
