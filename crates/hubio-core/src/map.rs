//! The map of the OS (`os_map`): everything the catalogue knows
//! (`catalog.rs`), sorted into groups the interface draws as places
//! (`ui/src/lib/pages/Map.svelte`, docs/map.md).
//!
//! - **Each thing in one place**: an app or an agent in its own group, the
//!   rest in the first hub it was put in, otherwise with its kind or its
//!   folder. Every other tie stays a link.
//! - **Everything is counted, not everything is sent**: a group gives its
//!   latest things and its real size.
//! - **The user only**, like `os_search`: titles come as they are.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use crate::core::Core;
use crate::hubs::DOCS_DIR;

/// Things sent per group, the latest first.
const MAX_HUB: usize = 240;
const MAX_GROUP: usize = 120;
/// Folders shown on their own, the fullest first; the rest is together.
const MAX_FOLDERS: usize = 8;

/// The folder a loose file belongs to on the map: the first level under
/// `~`, or `~` itself for a file that is directly in it.
fn folder_of(path: &str) -> String {
    let rest = path.trim_start_matches("~/");
    match rest.split_once('/') {
        Some((top, _)) => format!("~/{top}"),
        None => "~".to_owned(),
    }
}

/// The group of a thing that no hub holds.
fn own_group(kind: &str, path: &str) -> String {
    match kind {
        "app" => "apps".to_owned(),
        "agent" | "service" => "agents".to_owned(),
        "thread" => "threads".to_owned(),
        "page" => "pages".to_owned(),
        "item" => "items".to_owned(),
        _ if path.starts_with(&format!("{DOCS_DIR}/")) => "docs".to_owned(),
        _ => format!("folder:{}", folder_of(path)),
    }
}

/// A thing read from the catalogue, before it is sorted.
struct Row {
    id: i64,
    kind: String,
    group: String,
    item: Value,
}

impl Core {
    /// `os_map`: `groups` (`id`, `count`, and for a hub its `title`),
    /// `items` (the latest of each group, with `group` and `at_ms`),
    /// `links` (`[from, rel, to]`, between things sent, by their place in
    /// `items`; a hub's own things are not repeated there), `counts` by kind
    /// and `total`.
    pub(crate) fn os_map(&mut self) -> anyhow::Result<Value> {
        self.refresh_catalog();
        let conn = self.index.conn()?;

        // The hubs (archived ones are put away: what they held is loose).
        let mut groups: Vec<(String, String)> = Vec::new();
        let mut hub_group: HashMap<i64, String> = HashMap::new();
        {
            let mut stmt = conn.prepare(
                "SELECT id, ref, title FROM entity WHERE kind = 'hub' AND state = ''
                 ORDER BY created_ms, ref",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let reference: String = r.get(1)?;
                hub_group.insert(r.get(0)?, reference.clone());
                groups.push((reference, r.get(2)?));
            }
        }

        // The first hub of each thing, and every link.
        let mut home: HashMap<i64, String> = HashMap::new();
        let mut edges: Vec<(i64, String, i64)> = Vec::new();
        {
            let mut stmt = conn.prepare("SELECT src, rel, dst FROM edge ORDER BY ts, src, dst")?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let (src, dst): (i64, i64) = (r.get(0)?, r.get(2)?);
                if let Some(hub) = hub_group.get(&src) {
                    home.entry(dst).or_insert_with(|| hub.clone());
                }
                edges.push((src, r.get(1)?, dst));
            }
        }

        // Everything, the latest first.
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut rows_out: Vec<Row> = Vec::new();
        {
            let mut stmt = conn.prepare(
                "SELECT id, ref, kind, title, state, origin, private, untrusted, scope,
                     max(updated_ms, used_ms, created_ms) AS at
                 FROM entity WHERE state != 'archived' ORDER BY at DESC, ref",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let id: i64 = r.get(0)?;
                let kind: String = r.get(2)?;
                let scope: String = r.get(8)?;
                *counts.entry(kind.clone()).or_default() += 1;
                // A hub is a place, not a thing in one. An app or an agent
                // serves several hubs: it keeps its own place.
                let group = match kind.as_str() {
                    "hub" => continue,
                    "app" | "agent" | "service" => own_group(&kind, &scope),
                    _ => home
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| own_group(&kind, &scope)),
                };
                let mut item = json!({
                    "ref": r.get::<_, String>(1)?,
                    "kind": kind,
                    "title": r.get::<_, String>(3)?,
                    "origin": r.get::<_, String>(5)?,
                    "at_ms": r.get::<_, i64>(9)?,
                });
                let state: String = r.get(4)?;
                if !state.is_empty() {
                    item["state"] = json!(state);
                }
                for (name, col) in [("private", 6), ("untrusted", 7)] {
                    if r.get::<_, bool>(col)? {
                        item[name] = json!(true);
                    }
                }
                rows_out.push(Row {
                    id,
                    kind,
                    group,
                    item,
                });
            }
        }
        let total: usize = counts.values().sum();

        // The small folders together, so that the map stays readable.
        let mut sizes: HashMap<String, usize> = HashMap::new();
        for row in &rows_out {
            *sizes.entry(row.group.clone()).or_default() += 1;
        }
        let mut folders: Vec<(usize, String)> = sizes
            .iter()
            .filter(|(g, _)| g.starts_with("folder:"))
            .map(|(g, n)| (*n, g.clone()))
            .collect();
        folders.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        if folders.len() > MAX_FOLDERS {
            let small: std::collections::HashSet<String> = folders
                .split_off(MAX_FOLDERS - 1)
                .into_iter()
                .map(|(_, g)| g)
                .collect();
            for row in rows_out.iter_mut().filter(|r| small.contains(&r.group)) {
                row.group = "folders".to_owned();
            }
        }
        // By name: a file more does not move a folder on the map.
        folders.sort_by(|a, b| a.1.cmp(&b.1));

        // The latest things of each group.
        let mut sent: HashMap<String, usize> = HashMap::new();
        let mut full: HashMap<String, usize> = HashMap::new();
        let mut place: HashMap<i64, usize> = HashMap::new();
        let mut items: Vec<Value> = Vec::new();
        for mut row in rows_out {
            *full.entry(row.group.clone()).or_default() += 1;
            let n = sent.entry(row.group.clone()).or_default();
            let max = if row.group.starts_with("hub:") {
                MAX_HUB
            } else {
                MAX_GROUP
            };
            // An app or an agent is what others are tied to: always there.
            if *n >= max && !matches!(row.kind.as_str(), "app" | "agent" | "service") {
                continue;
            }
            *n += 1;
            row.item["group"] = json!(row.group);
            place.insert(row.id, items.len());
            items.push(row.item);
        }

        // A link from a hub names the hub; the place says the rest.
        let links: Vec<Value> = edges
            .iter()
            .filter_map(|(src, rel, dst)| {
                let to = *place.get(dst)?;
                if let Some(hub) = hub_group.get(src) {
                    return (items[to]["group"] != json!(hub)).then(|| json!([hub, rel, to]));
                }
                Some(json!([*place.get(src)?, rel, to]))
            })
            .collect();

        let mut out: Vec<Value> = groups
            .into_iter()
            .map(|(id, title)| {
                let n = full.get(&id).copied().unwrap_or(0);
                json!({"id": id, "title": title, "count": n})
            })
            .collect();
        let rest = ["docs", "threads", "pages", "items", "apps", "agents"]
            .into_iter()
            .map(str::to_owned)
            .chain(folders.into_iter().map(|(_, g)| g))
            .chain(["folders".to_owned()]);
        for id in rest {
            if let Some(n) = full.get(&id) {
                out.push(json!({"id": id, "count": n}));
            }
        }
        Ok(json!({
            "groups": out,
            "items": items,
            "links": links,
            "counts": counts,
            "total": total,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::identity::Peer;
    use crate::policy::Policy;
    use hubio_protocol::protocol::Request;
    use std::path::Path;

    fn core_in(dir: &Path) -> Core {
        let (home, state) = (dir.join("home"), dir.join("state"));
        std::fs::create_dir_all(home.join("Documents/Docs")).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.set_home(&home).unwrap();
        core.open_state(&state, crate::journal::DEFAULT_RETENTION)
            .unwrap();
        core
    }

    fn write(dir: &Path, path: &str) {
        let file = dir.join("home").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "text").unwrap();
    }

    fn call(core: &mut Core, method: &str, params: Value) -> Value {
        let req: Request =
            serde_json::from_value(json!({"method": method, "params": params})).unwrap();
        let r = core.handle_as(&Peer::User, req);
        assert!(r.ok, "{method}: {:?}", r.error);
        r.result.unwrap()
    }

    fn map(core: &mut Core) -> Value {
        let req: Request = serde_json::from_value(json!({"method": "os_map"})).unwrap();
        let r = core.handle_as(&Peer::User, req);
        assert!(r.ok, "{:?}", r.error);
        r.result.unwrap()
    }

    fn item<'a>(map: &'a Value, reference: &str) -> (usize, &'a Value) {
        map["items"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .find(|(_, i)| i["ref"] == reference)
            .unwrap_or_else(|| panic!("{reference} is not on the map"))
    }

    fn count(map: &Value, group: &str) -> Option<u64> {
        let groups = map["groups"].as_array().unwrap();
        groups.iter().find(|g| g["id"] == group)?["count"].as_u64()
    }

    #[test]
    fn each_thing_has_one_place_and_keeps_its_other_ties() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = core_in(dir.path());
        write(dir.path(), "Documents/Docs/Riemann.md");
        write(dir.path(), "Documents/Docs/Groceries.md");
        write(dir.path(), "Pictures/lisbon/tram.jpg");
        core.scan_files_now().unwrap();
        let mut hubs = Vec::new();
        for name in ["Maths", "Exams"] {
            let hub = call(&mut core, "create_hub", json!({"name": name}));
            let id = hub["id"].as_str().unwrap().to_owned();
            call(
                &mut core,
                "add_to_hub",
                json!({"id": id, "member": {"kind": "doc", "target": "~/Documents/Docs/Riemann.md"}}),
            );
            hubs.push(format!("hub:{id}"));
        }
        let m = map(&mut core);

        // In the first hub, with a link from the other.
        let (at, riemann) = item(&m, "doc:~/Documents/Docs/Riemann.md");
        let group = riemann["group"].as_str().unwrap();
        assert!(hubs.iter().any(|h| h == group), "{group}");
        let other = hubs.iter().find(|h| *h != group).unwrap();
        let ties: Vec<&Value> = m["links"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l[2] == json!(at))
            .collect();
        assert!(
            !ties.is_empty() && ties.iter().all(|l| l[0] == json!(other)),
            "{ties:?}"
        );

        // Out of any hub: by kind, or by folder.
        assert_eq!(
            item(&m, "doc:~/Documents/Docs/Groceries.md").1["group"],
            "docs"
        );
        assert_eq!(
            item(&m, "file:~/Pictures/lisbon/tram.jpg").1["group"],
            "folder:~/Pictures"
        );
        assert_eq!(item(&m, "app:org.hubio.docs").1["group"], "apps");

        // An archived hub is off the map; what it held is loose again.
        for h in &hubs {
            let id = h.strip_prefix("hub:").unwrap();
            call(&mut core, "update_hub", json!({"id": id, "archived": true}));
        }
        let m = map(&mut core);
        assert_eq!(count(&m, &hubs[0]), None);
        assert_eq!(
            item(&m, "doc:~/Documents/Docs/Riemann.md").1["group"],
            "docs"
        );
    }

    #[test]
    fn a_full_folder_is_counted_whole_and_sent_in_part() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = core_in(dir.path());
        for i in 0..MAX_GROUP + 30 {
            write(dir.path(), &format!("Pictures/{i}.jpg"));
        }
        for i in 0..MAX_FOLDERS + 3 {
            write(dir.path(), &format!("small-{i}/a.jpg"));
        }
        core.scan_files_now().unwrap();
        let m = map(&mut core);
        assert_eq!(count(&m, "folder:~/Pictures"), Some(MAX_GROUP as u64 + 30));
        let sent = |group: &str| {
            let items = m["items"].as_array().unwrap();
            items.iter().filter(|i| i["group"] == group).count()
        };
        assert_eq!(sent("folder:~/Pictures"), MAX_GROUP);
        // Pictures and six small folders on their own, the others together.
        assert_eq!(count(&m, "folders"), Some(5));
        let whole: u64 = m["counts"]
            .as_object()
            .unwrap()
            .values()
            .map(|n| n.as_u64().unwrap())
            .sum();
        assert_eq!(m["total"].as_u64(), Some(whole));
    }
}
