//! Filling the forms of Web pages with the profile (docs/web.md). The shell
//! lists the inputs of the page; here, what the profile puts in each, under
//! the user's settings; the home page shows the list, and the shell writes.
//!
//! The settings ([`Prefs`], Settings › Profile › Web forms): when to do it
//! ([`Mode`]), site by site if wanted, and which fields may be used. A
//! value typed in a page is the site's from then on: only the user's own
//! interface can ask for values here, and what was filled is audited, by
//! field names.

use std::collections::{BTreeMap, BTreeSet};

use hubio_manifest::ComponentId;
use hubio_manifest::web::{site_of, visit_host};
use hubio_tools::form::{self as tools, Input, MAX_INPUTS, OfferArgs, Part};
use hubio_tools::profile::Field;
use hubio_tools::{ToolError, ToolRun};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::Core;
use crate::protocol::Labels;

/// The key of [`Prefs`] in the `setting` table of `memory.db`.
const KEY: &str = "web_forms";
/// Sites with their own choice, at most.
const MAX_SITES: usize = 500;
/// Fewer matches than this are not worth an offer (a newsletter box); the
/// user can still ask.
const WORTH_OFFERING: usize = 2;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Filled as soon as the page shows it.
    Auto,
    /// A popup shows under the field the user enters; one click fills.
    #[default]
    Offer,
    /// Only when the user asks (the site's card, or Hubio).
    OnRequest,
    Never,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    mode: Mode,
    /// By registrable domain: what differs from `mode`.
    sites: BTreeMap<String, Mode>,
    /// The fields never used in a form.
    kept_out: BTreeSet<Field>,
}

impl Core {
    /// Unreadable choices turn the filling off.
    fn web_form_prefs(&self) -> anyhow::Result<Prefs> {
        let saved: Option<String> = self
            .memory
            .conn
            .query_row("SELECT value FROM setting WHERE key = ?1", [KEY], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(match saved {
            None => Prefs::default(),
            Some(s) => serde_json::from_str(&s).unwrap_or(Prefs {
                mode: Mode::Never,
                ..Prefs::default()
            }),
        })
    }

    pub fn web_form_settings(&self) -> anyhow::Result<Value> {
        self.memory_ready()?;
        Ok(json!(self.web_form_prefs()?))
    }

    /// What is absent does not change. `site_mode` left out: the site
    /// follows the general choice again.
    pub fn set_web_form_settings(
        &mut self,
        mode: Option<&str>,
        site: Option<&str>,
        site_mode: Option<&str>,
        field: Option<&str>,
        field_used: Option<bool>,
    ) -> anyhow::Result<Value> {
        self.memory_ready()?;
        let parse = |m: &str| -> anyhow::Result<Mode> {
            serde_json::from_value(json!(m)).map_err(|_| {
                anyhow::anyhow!("a mode is \"auto\", \"offer\", \"on_request\" or \"never\"")
            })
        };
        let mut prefs = self.web_form_prefs()?;
        if let Some(m) = mode {
            prefs.mode = parse(m)?;
        }
        if let Some(site) = site {
            let name =
                site_of(site.trim()).ok_or_else(|| anyhow::anyhow!("{site} is not a site"))?;
            match site_mode.map(parse).transpose()? {
                None => {
                    prefs.sites.remove(&name);
                }
                Some(m) => {
                    anyhow::ensure!(
                        prefs.sites.contains_key(&name) || prefs.sites.len() < MAX_SITES,
                        "{MAX_SITES} sites at most have their own choice"
                    );
                    prefs.sites.insert(name, m);
                }
            }
        }
        if let (Some(id), Some(used)) = (field, field_used) {
            let field = super::parse_field(id)?;
            if used {
                prefs.kept_out.remove(&field);
            } else {
                prefs.kept_out.insert(field);
            }
        }
        self.memory.conn.execute(
            "INSERT INTO setting(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![KEY, serde_json::to_string(&prefs)?],
        )?;
        self.audit(
            "user",
            json!({"type": "web_form_settings", "mode": prefs.mode, "site": site, "site_mode": site_mode, "field": field, "used": field_used}),
        )?;
        Ok(json!(prefs))
    }

    /// What the profile puts in the inputs of the page at `url`. `lang`:
    /// the page's language, to write a date its way.
    pub fn web_form_match(
        &self,
        url: &str,
        lang: &str,
        inputs: Vec<Value>,
    ) -> anyhow::Result<Value> {
        self.memory_ready()?;
        let site = page_site(url)?;
        let prefs = self.web_form_prefs()?;
        let mode = prefs.sites.get(&site).copied().unwrap_or(prefs.mode);
        let head = |items: Vec<Value>, missing: Vec<&str>, worth: bool| {
            json!({"site": site, "mode": mode, "general": prefs.mode,
                   "site_mode": prefs.sites.get(&site),
                   "items": items, "missing": missing, "worth_offering": worth})
        };
        if mode == Mode::Never {
            return Ok(head(vec![], vec![], false));
        }
        let inputs: Vec<Input> = inputs
            .into_iter()
            .take(MAX_INPUTS)
            .filter_map(|i| serde_json::from_value(i).ok())
            .collect();
        let mut values = BTreeMap::new();
        for f in Field::ALL {
            if !prefs.kept_out.contains(f)
                && let Some(v) = self.memory.profile_value(*f)?
            {
                values.insert(*f, v);
            }
        }
        let form = tools::best_form(&inputs);
        let whole_address = !form
            .iter()
            .any(|(_, p)| matches!(p, Part::PostalCode | Part::City));
        let mut items = Vec::new();
        let mut missing: Vec<&str> = Vec::new();
        for (input, part) in form.iter().filter(|(i, _)| !i.filled) {
            let written = tools::write(input, *part, lang, whole_address, &|f| {
                values.get(&f).cloned()
            });
            match written {
                Some(w) => items.push(json!({
                    "i": input.i, "key": input.key, "fields": w.fields, "values": w.values,
                    "label": tools::fields_of(*part)[0].label(),
                    "select": input.tag == "select",
                    "country": *part == Part::Country, "language": *part == Part::Language,
                })),
                None => {
                    for f in tools::fields_of(*part) {
                        if !values.contains_key(f)
                            && !prefs.kept_out.contains(f)
                            && !missing.contains(&f.label())
                        {
                            missing.push(f.label());
                        }
                    }
                }
            }
        }
        let worth = items.len() >= WORTH_OFFERING;
        Ok(head(items, missing, worth))
    }

    /// The home page is about to write these fields in the page at `url`:
    /// checked against the settings once more, and audited (names only)
    /// before the page can read anything, whatever it then takes.
    pub fn web_form_fill(
        &mut self,
        url: &str,
        fields: &[String],
        auto: bool,
    ) -> anyhow::Result<Value> {
        self.memory_ready()?;
        let site = page_site(url)?;
        let prefs = self.web_form_prefs()?;
        let mode = prefs.sites.get(&site).copied().unwrap_or(prefs.mode);
        anyhow::ensure!(
            mode != Mode::Never && (!auto || mode == Mode::Auto),
            "forms on {site} are not filled (Settings › Profile)"
        );
        let mut used = BTreeSet::new();
        for id in fields {
            let field = super::parse_field(id)?;
            anyhow::ensure!(
                !prefs.kept_out.contains(&field),
                "{} is kept out of Web forms (Settings › Profile)",
                field.label()
            );
            used.insert(field);
        }
        anyhow::ensure!(!used.is_empty(), "nothing to fill");
        self.audit(
            if auto { "core" } else { "user" },
            json!({"type": "web_form_fill", "site": site, "fields": used, "auto": auto}),
        )?;
        Ok(json!({"ok": true, "site": site}))
    }

    /// `web_form_offer`: nothing is filled, the home page shows the list
    /// under the reply. The model gets neither the fields nor the values.
    pub(crate) fn web_form_offer_tool(
        &self,
        caller: &ComponentId,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let a: OfferArgs =
            serde_json::from_value(args.clone()).map_err(|e| ToolError::Invalid(e.to_string()))?;
        if caller.as_str() != crate::components::NATIVE_AGENT && !self.is_connected(caller) {
            return Err(ToolError::Invalid(
                "only Hubio, or an agent the user connected, offers to fill a form".into(),
            ));
        }
        let outside = self.is_connected(caller);
        let id = a.page.trim();
        let id = id.strip_prefix("page:").unwrap_or(id);
        let page = self
            .web_pages
            .open
            .iter()
            .find(|p| p.id == id)
            // A page of a hub kept on this machine isn't there for an agent
            // outside.
            .filter(|p| !outside || !self.kept_hubs().iter().any(|k| k.is(&p.hub)))
            .ok_or_else(|| ToolError::Invalid(format!("no open page {}", a.page)))?;
        let prefs = self
            .memory_ready()
            .and_then(|()| self.web_form_prefs())
            .map_err(super::failed)?;
        let site = page_site(&page.url).map_err(super::failed)?;
        if prefs.sites.get(&site).copied().unwrap_or(prefs.mode) == Mode::Never {
            // Nor is the name of its site for that agent to learn this way.
            let site = if outside { "this site" } else { &site };
            return Err(ToolError::Invalid(format!(
                "the user turned off form filling on {site} (Settings › Profile, Web forms)"
            )));
        }
        Ok(ToolRun {
            output: json!({"ok": true, "page": format!("page:{id}"),
                "note": "The list is shown in Hubio, under this conversation's last reply. Nothing is filled yet: the user checks it and clicks Fill, then sends the form themselves. The list says so itself if the page has no form the profile can fill."})
            .to_string(),
            labels: Labels::default(),
            undo: None,
        })
    }
}

/// The site (registrable domain) of an https page.
fn page_site(url: &str) -> anyhow::Result<String> {
    visit_host(url)
        .as_deref()
        .and_then(site_of)
        .ok_or_else(|| anyhow::anyhow!("only https pages on a domain name have forms to fill"))
}
