//! Les widgets que Hubio fait pour l'utilisateur, sans app (W4,
//! docs/widgets.md) : la troisième provenance d'un widget, après ceux du
//! système (les blocs du Home) et ceux des apps (`app_preview.rs`).
//!
//! Un tel widget est une carte (la même que celle d'une app, vérifiée par
//! `PreviewCard::parse`) avec un nom, la demande de l'utilisateur (pour le
//! refaire ou le rafraîchir) et l'agent qui l'a fait. Il n'a ni action ni
//! repère : rien à ouvrir ni à écrire. Il se pose sur le Home comme un bloc
//! `mywidget:<id>` ; le cœur le garde dans `<état>/user-widgets.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hubio_manifest::ComponentId;
use hubio_tools::widget::{CheckArgs, DeleteArgs, SaveArgs};
use hubio_tools::{Labels, ToolError, ToolRun};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app_preview::PreviewCard;
use crate::core::{Core, now_ms};
use crate::home::{BlockSize, HomeBlock, MY_WIDGET_KIND};
use hubio_tools::widget::{MAX_NAME, MAX_REQUEST};

const STATE_FILE: &str = "user-widgets.json";
/// Au plus tant de widgets faits par Hubio.
const MAX_WIDGETS: usize = 50;

/// Un widget fait par Hubio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserWidget {
    pub name: String,
    /// La demande de l'utilisateur, dans ses mots.
    pub request: String,
    pub card: PreviewCard,
    /// L'agent qui l'a fait.
    pub by: String,
    pub created_ms: u64,
    pub updated_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserWidgets(pub BTreeMap<String, UserWidget>);

/// Une carte de widget sans app : vérifiée comme celle d'une app, sans
/// action, sans repère et sans erreur (rien ne la rafraîchit à part
/// Hubio, qui refait la carte entière).
pub(crate) fn parse_card(card: &Value) -> anyhow::Result<PreviewCard> {
    anyhow::ensure!(
        !touches(card),
        "item, action: a widget without an app has nothing to open or run (no item, no action)"
    );
    let c = PreviewCard::parse(card)?;
    anyhow::ensure!(
        c.actions.is_empty(),
        "actions: a widget without an app has nothing to run (no actions)"
    );
    anyhow::ensure!(
        c.error.is_none(),
        "error: a widget without an app has no source to fail (no error)"
    );
    Ok(c)
}

/// Une clé `item` ou `action` n'importe où dans la carte (lignes, lignes
/// d'un instant de la timeline, briques).
fn touches(v: &Value) -> bool {
    match v {
        Value::Object(o) => {
            o.contains_key("item") || o.contains_key("action") || o.values().any(touches)
        }
        Value::Array(a) => a.iter().any(touches),
        _ => false,
    }
}

/// Les caractères qui retournent ou cachent du texte : refusés dans un nom.
fn hides_text(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// Un nom ou une demande acceptable (à l'envoi comme à la relecture).
fn check_text(name: &str, request: &str) -> Result<(), String> {
    let n = name.chars().count();
    if n == 0 || n > MAX_NAME {
        return Err(format!("name: 1 to {MAX_NAME} characters"));
    }
    let r = request.chars().count();
    if r == 0 || r > MAX_REQUEST {
        return Err(format!("request: 1 to {MAX_REQUEST} characters"));
    }
    if name.chars().any(|c| c.is_control() || hides_text(c))
        || request
            .chars()
            .any(|c| (c.is_control() && c != '\n') || hides_text(c))
    {
        return Err("no control, bidi or zero-width characters".into());
    }
    Ok(())
}

/// Un identifiant opaque (`w1`, `w2`…) : il ne dit rien du nom, qui reste
/// une donnée de l'utilisateur.
fn valid_id(id: &str) -> bool {
    id.len() <= 12
        && id.strip_prefix('w').is_some_and(|n| {
            !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && !n.starts_with('0')
        })
}

fn size_of(s: Option<&str>) -> BlockSize {
    match s {
        Some("S") => BlockSize::S,
        Some("L") => BlockSize::L,
        _ => BlockSize::M,
    }
}

fn output(v: Value) -> ToolRun {
    ToolRun {
        output: v.to_string(),
        labels: Labels::default(),
        undo: None,
    }
}

impl Core {
    pub(crate) fn load_user_widgets(&mut self, dir: &Path) {
        let path = dir.join(STATE_FILE);
        let mut w: UserWidgets = match std::fs::read_to_string(&path) {
            Err(_) => UserWidgets::default(),
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                eprintln!(
                    "hubiod: {}: unreadable, no Hubio widgets loaded: {e}",
                    path.display()
                );
                UserWidgets::default()
            }),
        };
        // Relue comme à l'envoi (un fichier retouché ne passe pas outre).
        w.0.retain(|id, u| {
            let ok = valid_id(id)
                && check_text(&u.name, &u.request).is_ok()
                && serde_json::to_value(&u.card)
                    .ok()
                    .and_then(|v| parse_card(&v).ok())
                    .map(|c| u.card = c)
                    .is_some();
            if !ok {
                eprintln!(
                    "hubiod: {}: widget {id:?} dropped (invalid)",
                    path.display()
                );
            }
            ok
        });
        while w.0.len() > MAX_WIDGETS {
            w.0.pop_last();
        }
        self.user_widgets = w;
        self.user_widgets_path = Some(path);
    }

    fn save_user_widgets(&self) -> anyhow::Result<()> {
        let Some(path) = &self.user_widgets_path else {
            return Ok(());
        };
        let tmp: PathBuf = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&self.user_widgets)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    /// Enregistre la carte des widgets, ou remet celle d'avant.
    fn commit_user_widgets(&mut self, before: UserWidgets) -> Result<(), ToolError> {
        self.save_user_widgets().map_err(|e| {
            self.user_widgets = before;
            ToolError::Failed(format!("could not save the widget: {e}"))
        })
    }

    /// Le widget `id`, s'il est de cet agent.
    fn own_widget(&self, caller: &ComponentId, id: &str) -> Result<(), ToolError> {
        match self.user_widgets.0.get(id) {
            None => Err(ToolError::Invalid(format!(
                "no widget {id:?}: leave id out to make a new one"
            ))),
            Some(w) if w.by != caller.to_string() => Err(ToolError::Invalid(format!(
                "widget {id:?} was made by another agent"
            ))),
            Some(_) => Ok(()),
        }
    }

    /// `widget_check` : les fautes, ou ce que chaque taille dessinera.
    pub(crate) fn widget_check_tool(&self, args: &Value) -> Result<ToolRun, ToolError> {
        let a = CheckArgs::parse(args)?;
        match parse_card(&a.card) {
            Err(e) => Ok(output(json!({
                "ok": false,
                "faults": format!("{e:#}").lines().collect::<Vec<_>>(),
            }))),
            Ok(c) => {
                let draws = |s: &str| {
                    if c.views.contains_key(s) {
                        format!("views.{s}")
                    } else if c.view.is_some() {
                        "view".into()
                    } else if let Some(o) =
                        ["M", "L", "S"].iter().find(|o| c.views.contains_key(**o))
                    {
                        format!("views.{o} (the nearest size)")
                    } else {
                        "the simple card (title, value, caption, items)".into()
                    }
                };
                let bytes = serde_json::to_vec(&c).map(|b| b.len()).unwrap_or(0);
                Ok(output(json!({
                    "ok": true,
                    "S": draws("S"), "M": draws("M"), "L": draws("L"),
                    "bytes": bytes,
                    "note": "S is 1 column by 1 row (about 230×180 px), M is 2 columns (about 480×180 px), L is 2 columns by 2 rows (about 480×380 px)."
                })))
            }
        }
    }

    /// `widget_save` : un widget neuf, posé à la fin du Home, ou la mise à
    /// jour d'un widget que cet agent a fait.
    pub(crate) fn widget_save_tool(
        &mut self,
        caller: &ComponentId,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let a = SaveArgs::parse(args)?;
        let card = parse_card(&a.card).map_err(|e| ToolError::Invalid(format!("{e:#}")))?;
        let now = now_ms();
        let name = a.name.split_whitespace().collect::<Vec<_>>().join(" ");
        let request = a.request.trim().to_owned();
        check_text(&name, &request).map_err(ToolError::Invalid)?;
        let before = self.user_widgets.clone();
        let (id, created) = match &a.id {
            Some(id) => {
                self.own_widget(caller, id)?;
                let w = self.user_widgets.0.get_mut(id).expect("vérifié");
                w.name = name.clone();
                w.request = request;
                w.card = card;
                w.updated_ms = now;
                (id.clone(), false)
            }
            None => {
                if self.user_widgets.0.len() >= MAX_WIDGETS {
                    return Err(ToolError::Invalid(format!(
                        "{MAX_WIDGETS} widgets at most: delete one first"
                    )));
                }
                let id = (1..)
                    .map(|i| format!("w{i}"))
                    .find(|i| !self.user_widgets.0.contains_key(i))
                    .expect("un id libre");
                self.user_widgets.0.insert(
                    id.clone(),
                    UserWidget {
                        name: name.clone(),
                        request,
                        card,
                        by: caller.to_string(),
                        created_ms: now,
                        updated_ms: now,
                    },
                );
                (id, true)
            }
        };
        self.commit_user_widgets(before)?;
        let kind = format!("{MY_WIDGET_KIND}{id}");
        let mut note = String::new();
        let mut on_home = !created;
        if created {
            // Posé à la fin du Home, sans toucher à qui l'a rangé.
            match self.home_append_block(HomeBlock {
                kind: kind.clone(),
                size: size_of(a.size.as_deref()),
                pinned: false,
            }) {
                Ok(true) => on_home = true,
                Ok(false) => {
                    note = "saved, but the Home is full: the user can add it from Edit Home".into()
                }
                Err(e) => {
                    note = format!(
                        "saved, but it could not be put on the Home ({e}): the user can add it from Edit Home"
                    )
                }
            }
            self.pulse_widget_added(&name);
        }
        Ok(output(json!({
            "id": id, "kind": kind, "on_home": on_home, "note": note,
        })))
    }

    /// `widget_delete` : un widget que cet agent a fait part, et son bloc
    /// du Home.
    pub(crate) fn widget_delete_tool(
        &mut self,
        caller: &ComponentId,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let a = DeleteArgs::parse(args)?;
        self.own_widget(caller, &a.id)?;
        let before = self.user_widgets.clone();
        self.user_widgets.0.remove(&a.id);
        self.commit_user_widgets(before)?;
        let kind = format!("{MY_WIDGET_KIND}{}", a.id);
        let note = match self.home_remove_kind(&kind) {
            Ok(()) => String::new(),
            Err(e) => format!("deleted; its Home block will go at the next start ({e})"),
        };
        Ok(output(json!({"deleted": a.id, "note": note})))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn des_ids_opaques() {
        assert!(valid_id("w1") && valid_id("w42"));
        assert!(!valid_id("w") && !valid_id("w01") && !valid_id("lisbon") && !valid_id("w1-a"));
    }

    #[test]
    fn des_noms_lisibles() {
        assert!(check_text("Lisbon", "a countdown").is_ok());
        assert!(check_text("Lis\u{202E}bon", "a countdown").is_err());
        assert!(check_text("Lis\u{200B}bon", "a countdown").is_err());
        assert!(check_text("Lisbon", "a\u{0007}").is_err());
        assert!(check_text("", "a").is_err());
    }

    #[test]
    fn sans_action_ni_repere() {
        assert!(parse_card(&json!({"value": "12 days"})).is_ok());
        assert!(
            parse_card(&json!({"value": "1", "items": [{"label": "a", "item": "x"}]})).is_err()
        );
        assert!(
            parse_card(&json!({"view": {"type": "stack", "children": [{"type": "text", "text": "a", "item": "x"}]}}))
                .is_err()
        );
        assert!(
            parse_card(
                &json!({"value": "1", "actions": [{"id": "a", "label": "A", "do": "open"}]})
            )
            .is_err()
        );
        // Un repère caché dans un instant de la timeline.
        assert!(
            parse_card(&json!({"value": "1", "timeline": [{"at": 1, "items": [{"label": "a", "item": "x"}]}]}))
                .is_err()
        );
        assert!(parse_card(&json!({"error": "offline"})).is_err());
    }
}

#[cfg(test)]
mod broker_tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::identity::Peer;
    use crate::policy::Policy;
    use hubio_protocol::protocol::Request;

    /// Le vrai chemin : une tâche confiée au créateur de widgets vérifie
    /// une carte, la pose sur le Home, la met à jour puis l'enlève ; tout
    /// est permis par défaut (rien ne touche aux données de l'utilisateur).
    #[test]
    fn le_createur_de_widgets_pose_un_widget_sur_le_home() {
        let state = tempfile::tempdir().unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.open_state(state.path(), crate::journal::DEFAULT_RETENTION)
            .unwrap();
        let home_dir = tempfile::tempdir().unwrap();
        core.set_home(home_dir.path()).unwrap();
        let user = |core: &mut Core, method: &str, params: Value| {
            let r = core.handle_as(
                &Peer::User,
                serde_json::from_value::<Request>(if params.is_null() {
                    json!({"method": method})
                } else {
                    json!({"method": method, "params": params})
                })
                .unwrap(),
            );
            assert!(r.ok, "{:?}", r.error);
            r.result.unwrap()
        };
        let task = user(
            &mut core,
            "create_task",
            json!({"description": "A countdown to Lisbon", "budget": 5, "agent": "org.hubio.widget-builder"}),
        )["id"]
            .as_u64()
            .unwrap();
        let agent = Peer::Agent("org.hubio.widget-builder".parse().unwrap());
        let tool = |core: &mut Core, op: &str, name: &str, args: Value| -> Value {
            let req = json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args}});
            let r = core.handle_as(&agent, serde_json::from_value(req).unwrap());
            let out = r.result.unwrap_or_else(|| panic!("{name}: {:?}", r.error));
            assert_eq!(out["status"], "done", "{out}");
            serde_json::from_str(out["output"]["content"].as_str().unwrap()).unwrap()
        };
        // Une faute de contraste : dite, rien d'enregistré.
        let bad = json!({"view": {"type": "text", "text": "12 days", "color": "#202020"}});
        let r = tool(&mut core, "1", "widget_check", json!({"card": bad}));
        assert_eq!(r["ok"], false, "{r}");
        let card = json!({"value": "12 days", "caption": "Lisbon"});
        let r = tool(&mut core, "2", "widget_check", json!({"card": card}));
        assert_eq!(r["ok"], true, "{r}");
        let r = tool(
            &mut core,
            "3",
            "widget_save",
            json!({"name": "Lisbon countdown", "request": "a countdown to my Lisbon trip", "card": card}),
        );
        assert_eq!(r["id"], "w1", "{r}");
        assert_eq!(r["on_home"], true, "{r}");
        let home = user(&mut core, "get_home_layout", Value::Null);
        assert!(
            home["blocks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["kind"] == "mywidget:w1"),
            "{home}"
        );
        let w = home["widgets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["kind"] == "mywidget:w1")
            .cloned()
            .unwrap();
        assert_eq!(w["card"]["value"], "12 days");
        assert!(w["app"].is_null());
        // Mis à jour par son id : pas de second widget.
        let r = tool(
            &mut core,
            "4",
            "widget_save",
            json!({"id": "w1", "name": "Lisbon countdown", "request": "a countdown to my Lisbon trip", "card": {"value": "11 days"}}),
        );
        assert_eq!(r["id"], "w1");
        assert_eq!(core.user_widgets.0.len(), 1);
        assert_eq!(
            core.user_widgets.0["w1"].card.value.as_deref(),
            Some("11 days")
        );
        // Un autre agent n'y touche pas.
        let other = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let req = json!({"method": "call_tool", "params": {"task": task, "op": "x", "name": "widget_save", "arguments": {"id": "w1", "name": "X", "request": "x", "card": {"value": "1"}}}});
        let r = core.handle_as(&other, serde_json::from_value(req).unwrap());
        assert!(r.result.is_none_or(|o| o["status"] != "done"));
        assert_eq!(core.user_widgets.0["w1"].name, "Lisbon countdown");
        // Enlevé, après l'accord de l'utilisateur : il quitte aussi le Home.
        let del = json!({"method": "call_tool", "params": {"task": task, "op": "5", "name": "widget_delete", "arguments": {"id": "w1"}}});
        let r = core.handle_as(&agent, serde_json::from_value(del.clone()).unwrap());
        let pending = r.result.unwrap();
        assert_eq!(pending["status"], "pending", "{pending}");
        assert_eq!(core.user_widgets.0.len(), 1, "rien avant l'accord");
        user(
            &mut core,
            "resolve",
            json!({"request": pending["request"], "approve": true}),
        );
        let r = core.handle_as(&agent, serde_json::from_value(del).unwrap());
        assert_eq!(r.result.unwrap()["status"], "done");
        assert!(core.user_widgets.0.is_empty());
        let home = user(&mut core, "get_home_layout", Value::Null);
        assert!(
            !home["blocks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["kind"] == "mywidget:w1"),
            "{home}"
        );
    }
}
