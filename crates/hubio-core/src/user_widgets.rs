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
/// action ni repère.
pub(crate) fn parse_card(card: &Value) -> anyhow::Result<PreviewCard> {
    let c = PreviewCard::parse(card)?;
    anyhow::ensure!(
        c.actions.is_empty(),
        "actions: a widget without an app has nothing to run (no actions)"
    );
    anyhow::ensure!(
        !c.items.iter().any(|i| i.item.is_some()) && !touches(&serde_json::to_value(&c)?),
        "item: a widget without an app has nothing to open (no item)"
    );
    Ok(c)
}

/// Une brique `item` ou `action` quelque part dans la carte.
fn touches(v: &Value) -> bool {
    match v {
        Value::Object(o) => {
            (o.contains_key("type") && (o.contains_key("item") || o.contains_key("action")))
                || o.values().any(touches)
        }
        Value::Array(a) => a.iter().any(touches),
        _ => false,
    }
}

/// Un identifiant tiré du nom : `lisbon-trip`, `lisbon-trip-2`…
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out
        .trim_end_matches('-')
        .chars()
        .take(32)
        .collect::<String>();
    if out.is_empty() { "widget".into() } else { out }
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
        let mut w: UserWidgets = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        // Relue comme à l'envoi (un fichier retouché ne passe pas outre).
        w.0.retain(|_, u| {
            serde_json::to_value(&u.card)
                .ok()
                .and_then(|v| parse_card(&v).ok())
                .map(|c| u.card = c)
                .is_some()
        });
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
    /// jour d'un widget déjà fait.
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
        if name.chars().any(char::is_control)
            || request.chars().any(|c| c.is_control() && c != '\n')
        {
            return Err(ToolError::Invalid("no control characters".into()));
        }
        let (id, created) = match &a.id {
            Some(id) => {
                let w = self.user_widgets.0.get_mut(id).ok_or_else(|| {
                    ToolError::Invalid(format!("no widget {id:?}: leave id out to make a new one"))
                })?;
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
                let base = slug(&name);
                let id = (1..)
                    .map(|i| {
                        if i == 1 {
                            base.clone()
                        } else {
                            format!("{base}-{i}")
                        }
                    })
                    .find(|i| !self.user_widgets.0.contains_key(i))
                    .expect("un nom libre");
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
        self.save_user_widgets()
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        let kind = format!("{MY_WIDGET_KIND}{id}");
        let mut placed = false;
        if created {
            // Posé à la fin du Home (s'il y a de la place).
            let mut blocks = self.home_blocks();
            if !blocks.iter().any(|b| b.kind == kind) {
                blocks.push(HomeBlock {
                    kind: kind.clone(),
                    size: size_of(a.size.as_deref()),
                    pinned: false,
                });
                placed = self.set_home_layout(Some(blocks)).is_ok();
            }
            self.pulse_widget_added(&name);
        }
        Ok(output(json!({
            "id": id, "kind": kind,
            "on_home": placed || !created,
            "note": if created && !placed { "saved, but the Home is full: the user can add it from Edit Home" } else { "" }
        })))
    }

    /// `widget_delete` : le widget part, et son bloc du Home.
    pub(crate) fn widget_delete_tool(&mut self, args: &Value) -> Result<ToolRun, ToolError> {
        let a = DeleteArgs::parse(args)?;
        if self.user_widgets.0.remove(&a.id).is_none() {
            return Err(ToolError::Invalid(format!("no widget {:?}", a.id)));
        }
        self.save_user_widgets()
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        let kind = format!("{MY_WIDGET_KIND}{}", a.id);
        if let Some(blocks) = self.home.blocks.clone()
            && blocks.iter().any(|b| b.kind == kind)
        {
            let kept = blocks.into_iter().filter(|b| b.kind != kind).collect();
            let _ = self.set_home_layout(Some(kept));
        }
        Ok(output(json!({"deleted": a.id})))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_slug() {
        assert_eq!(slug("Lisbon trip, July!"), "lisbon-trip-july");
        assert_eq!(slug("…"), "widget");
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
        assert_eq!(r["id"], "lisbon-countdown", "{r}");
        assert_eq!(r["on_home"], true, "{r}");
        let home = user(&mut core, "get_home_layout", Value::Null);
        assert!(
            home["blocks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["kind"] == "mywidget:lisbon-countdown"),
            "{home}"
        );
        let w = home["widgets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["kind"] == "mywidget:lisbon-countdown")
            .cloned()
            .unwrap();
        assert_eq!(w["card"]["value"], "12 days");
        assert!(w["app"].is_null());
        // Mis à jour par son id : pas de second widget.
        let r = tool(
            &mut core,
            "4",
            "widget_save",
            json!({"id": "lisbon-countdown", "name": "Lisbon countdown", "request": "a countdown to my Lisbon trip", "card": {"value": "11 days"}}),
        );
        assert_eq!(r["id"], "lisbon-countdown");
        assert_eq!(core.user_widgets.0.len(), 1);
        assert_eq!(
            core.user_widgets.0["lisbon-countdown"]
                .card
                .value
                .as_deref(),
            Some("11 days")
        );
        // Enlevé : il quitte aussi le Home.
        tool(
            &mut core,
            "5",
            "widget_delete",
            json!({"id": "lisbon-countdown"}),
        );
        let home = user(&mut core, "get_home_layout", Value::Null);
        assert!(
            !home["blocks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["kind"] == "mywidget:lisbon-countdown"),
            "{home}"
        );
    }
}
