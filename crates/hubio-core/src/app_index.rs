//! Ce qu'une app donne à chercher : ses propres choses (une recette, une
//! tâche, un signet), ajoutées au catalogue de l'OS (`catalog.rs`) par
//! `hubio.index` (SDK), outils `index_put`, `index_remove`, `index_clear`.
//! Voir docs/catalogue.md, décision 39.
//!
//! - **Écrire seulement** : une app contribue, elle ne cherche pas. La
//!   carte de l'OS n'est pas pour les apps.
//! - **Droit** : `index:app:write`, déclaré dans `hubio.toml` (et approuvé
//!   par l'utilisateur pour une app générée).
//! - **À elle** : chaque chose est une ligne `item:<app>/<clé>`, de source
//!   l'app ; elle ne touche à aucune autre. Les lignes partent avec l'app.
//! - **Jamais fiable pour un agent** : le titre et le texte viennent de
//!   l'app (et de ce qu'elle a lu, peut-être sur le Web). L'utilisateur les
//!   voit dans Super+K ; un agent n'en reçoit que la référence.
//! - **Une vue** : le catalogue se refait (autre version du schéma) ; l'app
//!   redonne ses choses à son lancement (`put` remplace).

use hubio_manifest::{Capability, ComponentId};
use serde_json::{Value, json};

use crate::catalog::handle_of;
use crate::core::{Core, now_ms};
use crate::protocol::Response;

/// Le droit, tel qu'une app le déclare.
pub const INDEX_RIGHT: &str = "index:app:write";
/// Les outils que les apps appellent par `hubio://api/<nom>`.
pub const INDEX_TOOLS: &[&str] = &["index_put", "index_remove", "index_clear"];
/// Choses au plus par app.
pub const MAX_ITEMS: i64 = 5000;
/// Une clé : 200 octets ; un titre : 200 octets ; un texte : 4000 octets.
pub const MAX_KEY: usize = 200;
const MAX_TITLE: usize = 200;
const MAX_TEXT: usize = 4000;

/// Vrai si `name` est un outil de contribution à l'index.
pub fn is_index_tool(name: &str) -> bool {
    INDEX_TOOLS.contains(&name)
}

fn clip(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

fn key_of(args: &Value) -> anyhow::Result<&str> {
    let key = args["key"].as_str().unwrap_or_default();
    anyhow::ensure!(
        !key.is_empty() && key.len() <= MAX_KEY && !key.chars().any(char::is_control),
        "key: 1 to {MAX_KEY} bytes, no control character"
    );
    Ok(key)
}

impl Core {
    /// Un outil `index_*` appelé par une app. Les droits ont la même source
    /// que ceux des outils de fichiers ([`Core::app_granted`]).
    pub(crate) fn app_index(
        &mut self,
        app: &ComponentId,
        name: &str,
        args: Value,
    ) -> anyhow::Result<Response> {
        let right: Capability = INDEX_RIGHT.parse().expect("capability valide");
        anyhow::ensure!(
            self.app_granted(app).iter().any(|g| g.covers(&right)),
            "{app} didn't declare {right} in its hubio.toml, or the right is not approved yet"
        );
        self.app_rules_allow(std::slice::from_ref(&right))?;
        let result = self.index_call(app, name, &args);
        // Retirer est audité ; donner une chose, non (comme une écriture
        // dans son propre clé-valeur).
        if name != "index_put" {
            self.audit(
                app.as_str(),
                json!({"type": "app_index", "tool": name, "ok": result.is_ok()}),
            )?;
        }
        Ok(match result {
            Ok(v) => Response::ok(v),
            Err(e) => Response::err(e),
        })
    }

    fn index_call(&mut self, app: &ComponentId, name: &str, args: &Value) -> anyhow::Result<Value> {
        // L'app elle-même doit être au catalogue : ses choses y sont liées.
        self.refresh_catalog();
        let source = app.to_string();
        let conn = self.index.conn()?;
        let owner: i64 = conn
            .query_row(
                "SELECT id FROM entity WHERE ref = ?1",
                [format!("app:{app}")],
                |r| r.get(0),
            )
            .map_err(|_| anyhow::anyhow!("{app} is not in the catalog yet: try again"))?;
        let tx = conn.unchecked_transaction()?;
        // Un texte remplacé ou effacé : à effacer vraiment du fichier.
        let mut scrub = false;
        let out = match name {
            "index_put" => {
                let key = key_of(args)?;
                let title = clip(args["title"].as_str().unwrap_or_default(), MAX_TITLE);
                anyhow::ensure!(!title.is_empty(), "title: a few words that name the item");
                let text = clip(args["text"].as_str().unwrap_or_default(), MAX_TEXT);
                let reference = format!("item:{app}/{key}");
                let known: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM entity WHERE ref = ?1 AND source = ?2",
                        [&reference, &source],
                        |r| r.get(0),
                    )
                    .ok();
                if known.is_none() {
                    let n: i64 = tx.query_row(
                        "SELECT count(*) FROM entity WHERE source = ?1",
                        [&source],
                        |r| r.get(0),
                    )?;
                    anyhow::ensure!(
                        n < MAX_ITEMS,
                        "the index of {app} is full ({MAX_ITEMS} items): remove some first"
                    );
                }
                let now = now_ms() as i64;
                tx.execute(
                    "INSERT INTO entity (id, ref, kind, title, detail, author, origin, private,
                         untrusted, scope, created_ms, updated_ms, used_ms, uses, state, source,
                         hash, text_hash, handle)
                     VALUES (?1, ?2, 'item', ?3, ?4, ?5, 'user', 1, 1, ?5, ?6, ?6, 0, 0, '', ?5,
                         0, 0, ?7)
                     ON CONFLICT (ref) DO UPDATE SET title = excluded.title,
                         detail = excluded.detail, updated_ms = excluded.updated_ms",
                    rusqlite::params![
                        known,
                        reference,
                        title,
                        text,
                        source,
                        now,
                        handle_of(&reference)
                    ],
                )?;
                let id: i64 =
                    tx.query_row("SELECT id FROM entity WHERE ref = ?1", [&reference], |r| {
                        r.get(0)
                    })?;
                if known.is_some() {
                    tx.execute("DELETE FROM entity_text WHERE rowid = ?1", [id])?;
                    scrub = true;
                }
                tx.execute(
                    "INSERT INTO entity_text (rowid, title, detail) VALUES (?1, ?2, ?3)",
                    rusqlite::params![id, title, text],
                )?;
                tx.execute(
                    "INSERT OR REPLACE INTO edge (src, rel, dst, ts, by, source)
                     VALUES (?1, 'provides', ?2, ?3, ?4, ?4)",
                    rusqlite::params![owner, id, now, source],
                )?;
                json!({"key": key, "id": handle_of(&reference)})
            }
            "index_remove" | "index_clear" => {
                let only = if name == "index_remove" {
                    Some(format!("item:{app}/{}", key_of(args)?))
                } else {
                    None
                };
                let removed = remove_items(&tx, &source, only.as_deref())?;
                scrub = removed > 0;
                json!({"removed": removed})
            }
            other => anyhow::bail!("unknown index tool: {other}"),
        };
        tx.commit()?;
        if scrub {
            let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
        Ok(out)
    }

    /// Efface ce qu'ont donné les apps qui ne sont plus là, sont arrêtées
    /// ou n'ont plus le droit de contribuer (appelé après chaque
    /// rapprochement du catalogue).
    pub(crate) fn drop_orphan_items(&mut self) -> anyhow::Result<()> {
        let conn = self.index.conn()?;
        let sources: Vec<String> = conn
            .prepare("SELECT DISTINCT source FROM entity WHERE kind = 'item'")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        for source in sources {
            // Encore là, en service, et avec le droit de contribuer.
            let right: Capability = INDEX_RIGHT.parse().expect("capability valide");
            let here = source.parse::<ComponentId>().is_ok_and(|id| {
                self.components.contains_key(&id)
                    && self.is_enabled(&id)
                    && self.app_granted(&id).iter().any(|g| g.covers(&right))
            });
            if !here {
                let conn = self.index.conn()?;
                let tx = conn.unchecked_transaction()?;
                remove_items(&tx, &source, None)?;
                tx.commit()?;
                let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
            }
        }
        Ok(())
    }
}

/// Efface les choses de `source` (une seule si `only`), leur texte et leurs
/// liens.
fn remove_items(
    tx: &rusqlite::Transaction<'_>,
    source: &str,
    only: Option<&str>,
) -> anyhow::Result<usize> {
    let ids: Vec<i64> = tx
        .prepare(
            "SELECT id FROM entity WHERE source = ?1 AND kind = 'item'
             AND (?2 IS NULL OR ref = ?2)",
        )?
        .query_map(rusqlite::params![source, only], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for id in &ids {
        tx.execute("DELETE FROM entity_text WHERE rowid = ?1", [id])?;
        tx.execute("DELETE FROM edge WHERE src = ?1 OR dst = ?1", [id])?;
        tx.execute("DELETE FROM entity WHERE id = ?1", [id])?;
    }
    Ok(ids.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::identity::Peer;
    use crate::policy::Policy;
    use hubio_protocol::protocol::Request;
    use std::path::Path;

    /// Un cœur avec les apps `ids` ; `org.example.recipes` a le droit de
    /// contribuer, pas les autres.
    fn core_with(comps: &Path, state: &Path, ids: &[&str]) -> Core {
        for id in ids {
            let caps = if *id == "org.example.recipes" {
                r#""ui:window:open", "index:app:write""#
            } else {
                r#""ui:window:open""#
            };
            let d = comps.join(id);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(
                d.join("hubio.toml"),
                format!("id = \"{id}\"\nname = \"Recipes\"\nversion = \"0.1.0\"\nkind = \"app\"\nentry = \"index.html\"\ncapabilities = [{caps}]\n"),
            )
            .unwrap();
            std::fs::write(d.join("index.html"), "<p>").unwrap();
        }
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(comps).unwrap();
        core.open_state(state, crate::journal::DEFAULT_RETENTION)
            .unwrap();
        core
    }

    fn call(core: &mut Core, method: &str, params: Value) -> Response {
        let req: Request =
            serde_json::from_value(json!({"method": method, "params": params})).unwrap();
        core.handle_as(&Peer::User, req)
    }

    fn tool(core: &mut Core, app: &str, name: &str, args: Value) -> Response {
        call(
            core,
            "app_tool",
            json!({"app": app, "name": name, "arguments": args}),
        )
    }

    fn found(core: &mut Core, query: &str) -> Vec<Value> {
        let r = call(
            core,
            "os_search",
            json!({"query": query, "kinds": ["item"]}),
        );
        assert!(r.ok, "{:?}", r.error);
        r.result.unwrap()["items"].as_array().unwrap().clone()
    }

    const APP: &str = "org.example.recipes";

    #[test]
    fn an_app_makes_its_items_findable_and_they_leave_with_it() {
        let state = tempfile::tempdir().unwrap();
        let one = tempfile::tempdir().unwrap();
        {
            let mut core = core_with(one.path(), state.path(), &[APP, "org.example.plain"]);
            let put = json!({"key": "r/1", "title": "Lemon tart", "text": "butter, sugar, lemons"});
            assert!(tool(&mut core, APP, "index_put", put).ok);
            let put = json!({"key": "r/2", "title": "Onion soup"});
            assert!(tool(&mut core, APP, "index_put", put).ok);
            // Par le titre et par le texte ; jamais fiable pour un agent.
            let items = found(&mut core, "lemon");
            assert_eq!(items.len(), 1, "{items:?}");
            assert_eq!(items[0]["title"], "Lemon tart");
            assert_eq!(items[0]["scope"], APP);
            assert_eq!(items[0]["labels"]["untrusted"], true);
            assert_eq!(found(&mut core, "butter").len(), 1);
            // Remplacer : l'ancien titre ne sort plus.
            let put = json!({"key": "r/1", "title": "Lime tart", "text": "limes"});
            assert!(tool(&mut core, APP, "index_put", put).ok);
            assert!(found(&mut core, "lemon").is_empty());
            assert_eq!(found(&mut core, "tart").len(), 1);
            // Liée à son app.
            let r = call(
                &mut core,
                "os_related",
                json!({"ref": format!("app:{APP}")}),
            );
            let links = r.result.unwrap()["links"].as_array().unwrap().clone();
            assert_eq!(links.len(), 2, "{links:?}");
            assert!(links.iter().all(|l| l["rel"] == "provides"));
            // Sans le droit : refusé. Une clé vide, un titre vide : aussi.
            let put = json!({"key": "x", "title": "Spam"});
            assert!(!tool(&mut core, "org.example.plain", "index_put", put).ok);
            assert!(
                !tool(
                    &mut core,
                    APP,
                    "index_put",
                    json!({"key": "", "title": "a"})
                )
                .ok
            );
            assert!(
                !tool(
                    &mut core,
                    APP,
                    "index_put",
                    json!({"key": "a", "title": " "})
                )
                .ok
            );
            // Retirer une chose.
            let r = tool(&mut core, APP, "index_remove", json!({"key": "r/2"}));
            assert_eq!(r.result.unwrap()["removed"], 1);
            assert!(found(&mut core, "onion").is_empty());
        }
        // Après un redémarrage, ce que l'app a donné est encore là.
        {
            let mut core = core_with(one.path(), state.path(), &[]);
            assert_eq!(found(&mut core, "lime").len(), 1);
        }
        // L'app n'est plus là : ses choses non plus.
        let two = tempfile::tempdir().unwrap();
        let mut core = core_with(two.path(), state.path(), &["org.example.plain"]);
        assert!(found(&mut core, "lime").is_empty());
        let text = std::fs::read(state.path().join("index.db")).unwrap();
        assert!(!text.windows(9).any(|w| w == b"Lime tart"));
    }
}
