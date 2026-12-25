//! Les widgets que Hubio fait pour l'utilisateur, sans app (W4,
//! docs/widgets.md) : la troisième provenance d'un widget, après ceux du
//! système (les blocs du Home) et ceux des apps (`app_preview.rs`).
//!
//! Un tel widget est une carte (la même que celle d'une app, vérifiée par
//! `PreviewCard::parse`) avec un nom, la demande de l'utilisateur (pour le
//! refaire ou le rafraîchir) et l'agent qui l'a fait. Il n'a ni action ni
//! repère : rien à ouvrir ni à écrire. Il se pose sur le Home comme un bloc
//! `mywidget:<id>`, ou dans un hub comme un bloc `widget` ; le cœur le garde dans `<état>/user-widgets.json`.

use std::collections::BTreeMap;
use std::path::Path;

use hubio_manifest::{Capability, ComponentId};
use hubio_tools::widget::{CheckArgs, DeleteArgs, IconSearchArgs, SaveArgs};
use hubio_tools::{Labels, ToolError, ToolRun};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app_preview::PreviewCard;
use crate::core::{Core, now_ms};
use crate::home::{BlockSize, HomeBlock, MY_WIDGET_KIND};
use crate::protocol::TaskId;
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

/// The first card of an app, given with its code (`app_create`): put right
/// like any card an agent writes, then checked like `widget.set`, items and
/// actions included.
pub(crate) fn app_card(card: &Value) -> anyhow::Result<Value> {
    if let Value::String(t) = card {
        serde_json::from_str::<Value>(t.trim())
            .map_err(|e| anyhow::anyhow!("the JSON text does not parse ({e})"))?;
    }
    let (card, _) = lenient(card, now_ms());
    let c = PreviewCard::parse(&card)?;
    anyhow::ensure!(c.error.is_none(), "error: nothing has failed yet");
    Ok(card)
}

/// Icons found for one search of `icon_search`, at most.
const MAX_ICONS_FOUND: usize = 14;

/// Les propriétés de brique qui sont des nombres.
const NUMBER_KEYS: &[&str] = &[
    "size",
    "gap",
    "padding",
    "grow",
    "opacity",
    "width",
    "height",
    "columns",
    "lines",
    "stroke_width",
    "thickness",
    "value",
    "min",
    "max",
    "highlight",
    "at",
    "angle",
    "steps",
    "goal",
];
/// Les propriétés de carte qui sont des objets ou des listes.
const STRUCT_KEYS: &[&str] = &["view", "views", "relevance", "timeline", "items", "actions"];
/// Des noms d'icônes que les modèles inventent, et l'icône qui les vaut.
const ICON_ALIASES: &[(&str, &str)] = &[
    ("sun-cloud", "cloud-sun"),
    ("partly-cloudy", "cloud-sun"),
    ("cloudy", "cloud"),
    ("rain", "cloud-rain"),
    ("snow", "cloud-snow"),
    ("storm", "cloud-lightning"),
    ("thunderstorm", "cloud-lightning"),
    ("lightning", "cloud-lightning"),
    ("drizzle", "cloud-drizzle"),
    ("fog", "cloud-fog"),
    ("mist", "cloud-fog"),
    ("temperature", "thermometer"),
    ("humidity", "droplets"),
    ("water", "droplet"),
    ("location", "map-pin"),
    ("pin", "map-pin"),
    ("home", "house"),
    ("time", "clock"),
    ("money", "wallet"),
];

/// Ce qu'un modèle envoie de travers sans que le sens change, remis
/// d'aplomb avant la vérification (essai avec Gemini Flash-Lite : `view`
/// envoyé en texte JSON, `relevance: true`, nombres entre guillemets) :
/// la carte corrigée et une ligne par correction, que `widget_check` rend
/// pour que le modèle apprenne. Le reste est vérifié comme d'habitude.
pub(crate) fn lenient(card: &Value, now: u64) -> (Value, Vec<String>) {
    let mut fixed = Vec::new();
    let mut card = card.clone();
    // La carte en texte JSON : la forme que le schéma demande.
    if let Value::String(t) = &card
        && let Ok(v) = serde_json::from_str::<Value>(t.trim())
    {
        card = v;
    }
    let Value::Object(o) = &mut card else {
        return (card, fixed);
    };
    for k in ["name", "request", "size", "id"] {
        if o.remove(k).is_some() {
            fixed.push(format!(
                "card.{k}: removed, it is an argument of widget_save, not a field of the card"
            ));
        }
    }
    for k in STRUCT_KEYS {
        if let Some(v) = o.get_mut(*k) {
            unstring(v, k, &mut fixed);
        }
    }
    if let Some(Value::Object(views)) = o.get_mut("views") {
        for (size, v) in views.iter_mut() {
            unstring(v, &format!("views.{size}"), &mut fixed);
        }
    }
    if let Some(r) = o.get("relevance")
        && !r.is_object()
    {
        fixed.push(format!(
            "relevance: {r} removed; it is an object {{\"score\": 0 to 1, \"until\": ms}}, or leave it out"
        ));
        o.remove("relevance");
    }
    for k in ["title", "value", "caption"] {
        if let Some(n @ Value::Number(_)) = o.get(k) {
            let t = n.to_string();
            fixed.push(format!("{k}: a number, read as the text \"{t}\""));
            o.insert(k.into(), Value::from(t));
        }
    }
    for k in ["expires_ms", "progress"] {
        if let Some(v) = o.get_mut(k) {
            number(v, k, &mut fixed);
        }
    }
    if let Some(e) = o.get("expires_ms").and_then(Value::as_u64)
        && e <= now
    {
        fixed.push(format!(
            "expires_ms: {e} is already past (now is {now}), removed; to use it, give now plus how long the data stays true (now + 3 h = {})",
            now + 3 * 3_600_000
        ));
        o.remove("expires_ms");
    }
    if let Some(v) = o.get_mut("view") {
        bricks(v, "view", &mut fixed);
    }
    if let Some(Value::Object(views)) = o.get_mut("views") {
        for (size, v) in views.iter_mut() {
            bricks(v, &format!("views.{size}"), &mut fixed);
        }
    }
    if let Some(Value::Array(t)) = o.get_mut("timeline") {
        for (i, e) in t.iter_mut().enumerate() {
            if let Some(v) = e.get_mut("view") {
                unstring(v, &format!("timeline[{i}].view"), &mut fixed);
                bricks(v, &format!("timeline[{i}].view"), &mut fixed);
            }
            if let Some(v) = e.get_mut("at") {
                number(v, &format!("timeline[{i}].at"), &mut fixed);
            }
        }
    }
    (card, fixed)
}

/// Un objet ou une liste envoyé en texte JSON.
fn unstring(v: &mut Value, path: &str, fixed: &mut Vec<String>) {
    if let Value::String(t) = v
        && let Ok(p @ (Value::Object(_) | Value::Array(_))) =
            serde_json::from_str::<Value>(t.trim())
    {
        *v = p;
        fixed.push(format!(
            "{path}: sent as a JSON string, read as JSON (send it as an object, not a string)"
        ));
    }
}

/// Un nombre entre guillemets.
fn number(v: &mut Value, path: &str, fixed: &mut Vec<String>) {
    if let Value::String(t) = v
        && let Ok(n) = t.trim().parse::<f64>()
        && n.is_finite()
    {
        let t = t.clone();
        *v = if n.fract() == 0.0 && n.abs() < 9e15 {
            if n >= 0.0 {
                Value::from(n as u64)
            } else {
                Value::from(n as i64)
            }
        } else {
            Value::from(n)
        };
        fixed.push(format!("{path}: \"{t}\" read as the number {v}"));
    }
}

/// Les briques d'un arbre : nombres et booléens entre guillemets, taille de
/// texte hors de l'échelle, nom d'icône inventé.
fn bricks(v: &mut Value, path: &str, fixed: &mut Vec<String>) {
    match v {
        Value::Array(a) => {
            for (i, x) in a.iter_mut().enumerate() {
                bricks(x, &format!("{path}[{i}]"), fixed);
            }
        }
        Value::Object(o) => {
            for k in NUMBER_KEYS {
                if let Some(x) = o.get_mut(*k) {
                    number(x, &format!("{path}.{k}"), fixed);
                }
            }
            for k in ["tabular", "strike"] {
                if let Some(Value::String(t)) = o.get(k)
                    && let Ok(b) = t.trim().parse::<bool>()
                {
                    fixed.push(format!("{path}.{k}: \"{t}\" read as {b}"));
                    o.insert(k.into(), Value::from(b));
                }
            }
            if let Some(Value::Array(d)) = o.get_mut("data") {
                let before = d.clone();
                for x in d.iter_mut() {
                    if let Value::String(t) = x
                        && let Ok(n) = t.trim().parse::<f64>()
                        && n.is_finite()
                    {
                        *x = Value::from(n);
                    }
                }
                if *d != before {
                    fixed.push(format!("{path}.data: numbers in quotes read as numbers"));
                }
            }
            let kind = o
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if matches!(kind.as_str(), "text" | "time")
                && let Some(n) = o.get("size").and_then(Value::as_f64)
                && !(n.fract() == 0.0 && crate::widget::TEXT_SIZES.contains(&(n as u64)))
            {
                let to = crate::widget::nearest_text_size(n);
                fixed.push(format!(
                    "{path}.size: {n} is not on the type scale, {to} used"
                ));
                o.insert("size".into(), Value::from(to));
            }
            if kind == "icon"
                && let Some(Value::String(name)) = o.get("name")
                && hubio_icons::find(name).is_none()
                && let Some((_, to)) = ICON_ALIASES
                    .iter()
                    .find(|(from, _)| *from == name.to_lowercase().replace([' ', '_'], "-"))
            {
                fixed.push(format!("{path}.name: no icon {name:?}, {to:?} used"));
                o.insert("name".into(), Value::from(*to));
            }
            for k in ["background", "fill"] {
                if let Some(b) = o.get_mut(k) {
                    unstring(b, &format!("{path}.{k}"), fixed);
                    if let Some(a) = b.get_mut("angle") {
                        number(a, &format!("{path}.{k}.angle"), fixed);
                    }
                }
            }
            if let Some(c) = o.get_mut("children") {
                unstring(c, &format!("{path}.children"), fixed);
                bricks(c, &format!("{path}.children"), fixed);
            }
        }
        _ => {}
    }
}

/// La carte d'un agent : remise d'aplomb (`lenient`) puis vérifiée. Les fautes, une par ligne, ou la carte ; les corrections
/// dans les deux cas.
fn agent_card(card: &Value, now: u64) -> (Result<PreviewCard, Vec<String>>, Vec<String>) {
    // One closing brace too many, after a whole object: seen with Gemini.
    if let Value::String(t) = card
        && let mut whole = serde_json::Deserializer::from_str(t).into_iter::<Value>()
        && let Some(Ok(v @ Value::Object(_))) = whole.next()
        && let rest = t[whole.byte_offset()..].trim()
        && !rest.is_empty()
        && rest
            .chars()
            .all(|c| matches!(c, '}' | ']') || c.is_whitespace())
    {
        let (r, mut fixed) = agent_card(&v, now);
        fixed.push("card: a closing brace too many at the end".into());
        return (r, fixed);
    }
    if let Value::String(t) = card
        && let Err(e) = serde_json::from_str::<Value>(t.trim())
    {
        return (
            Err(vec![format!(
                "card: the JSON text does not parse ({e}); write one complete JSON object"
            )]),
            Vec::new(),
        );
    }
    let (card, fixed) = lenient(card, now);
    let r = parse_card(&card).map_err(|e| format!("{e:#}").lines().map(str::to_owned).collect());
    (r, fixed)
}

/// The card an agent wrote, as it would be drawn; none if it has faults.
pub(crate) fn to_draw(card: &Value) -> Option<Value> {
    serde_json::to_value(agent_card(card, now_ms()).0.ok()?).ok()
}

/// Ce qui manque à une carte valide pour avoir de l'allure : une couleur,
/// une forme qui montre, un héros, une vue pensée pour les petites tailles.
/// Des conseils pour l'agent, jamais un refus.
fn design_notes(c: &PreviewCard) -> Vec<String> {
    fn any(v: &Value, test: &dyn Fn(&Value) -> bool) -> bool {
        test(v)
            || v.get("children")
                .and_then(Value::as_array)
                .is_some_and(|k| k.iter().any(|x| any(x, test)))
    }
    let kind = |v: &Value, names: &[&str]| v["type"].as_str().is_some_and(|t| names.contains(&t));
    let size = |v: &Value| v["size"].as_f64().unwrap_or(0.0);
    let views: Vec<(String, &Value)> = c
        .view
        .iter()
        .map(|v| ("view".to_owned(), v))
        .chain(c.views.iter().map(|(s, v)| (format!("views.{s}"), v)))
        .collect();
    let mut notes = Vec::new();
    if c.theme.is_none() && !views.iter().any(|(_, v)| v.get("background").is_some()) {
        notes.push("theme: none, so the widget is gray; pick the one that fits the subject".into());
    }
    if views.is_empty() {
        notes.push("view: none, so only the simple card shows; draw one with bricks".into());
    }
    for (path, v) in &views {
        let shows = |x: &Value| {
            kind(x, &["drawing", "art", "ring", "chart", "dots", "bar", "path"])
                || (kind(x, &["icon"]) && size(x) >= 28.0)
                // Une plaque de couleur posée sur la carte (une porte, un score).
                || (kind(x, &["stack"])
                    && !std::ptr::eq(x, *v)
                    && x["background"].as_str().is_some_and(|b| b != "surface"))
        };
        if !any(v, &shows) {
            notes.push(format!(
                "{path}: only words; add the shape that shows the fact (a drawing, chart, ring, dots, bar with steps)"
            ));
        }
        if !any(v, &|x| {
            (kind(x, &["text", "time"]) && size(x) >= 34.0)
                || (kind(x, &["art", "drawing"]) && (size(x) >= 90.0 || x["fit"] == "cover"))
        }) {
            notes.push(format!(
                "{path}: no hero; make the one thing to read 40 to 80 px"
            ));
        }
    }
    for (path, v) in &views {
        let mut drawings = Vec::new();
        drawings_of(v, None, &mut drawings);
        // Small ones are fine beside a large one, or in the small view.
        let high = |d: &Value| match d["size"].as_f64() {
            _ if d["fit"] == "cover" => 385.0,
            size => size.unwrap_or(96.0),
        };
        let largest = drawings.iter().map(|(d, _)| high(d)).fold(0.0, f64::max);
        if path != "views.S" && (1.0..80.0).contains(&largest) {
            notes.push(format!(
                "{path}: the drawing is only {largest} px high, too small to be recognised; 100 to 148, or a simpler icon"
            ));
        }
        for (d, on_panel) in drawings {
            // On a panel, the ground is not the card's.
            let lost = match (&c.theme, d["svg"].as_str()) {
                (Some(theme), Some(svg)) if !on_panel && d.get("background").is_none() => {
                    crate::widget::melting(theme, svg)
                }
                _ => Vec::new(),
            };
            if !lost.is_empty() {
                notes.push(format!(
                    "{path}: in the drawing, {} melts into the ground of the card; if a main shape has it, give it a much lighter or darker color",
                    lost.join(", ")
                ));
            }
        }
    }
    if !views.is_empty() && !c.views.contains_key("S") {
        notes.push("views.S: missing; the small size needs its own simpler view".into());
    }
    notes
}

/// The drawings of a view, each with whether a filled panel is under it.
fn drawings_of<'a>(v: &'a Value, on_panel: Option<bool>, out: &mut Vec<(&'a Value, bool)>) {
    // The background of the view itself covers the card.
    let here = on_panel.unwrap_or(false) || v.get("background").is_some();
    if v["type"] == "drawing" {
        out.push((v, on_panel.unwrap_or(false)));
    }
    for child in v["children"].as_array().into_iter().flatten() {
        drawings_of(child, Some(here), out);
    }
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

    /// A widget Hubio made, for the interface. Never for the agents: its
    /// name and card may come from private data.
    pub(crate) fn user_widget_view(&self, id: &str) -> Option<Value> {
        let w = self.user_widgets.0.get(id)?;
        Some(json!({
            "app": null, "name": w.name, "label": w.name, "card": w.card,
            "updated_ms": w.updated_ms, "request": w.request,
        }))
    }

    /// What `widget_save` needs: the right to make widgets, and to change
    /// the hub it goes in, unless the task already works there (what it
    /// makes is put there, like an app: `app_create`).
    pub(crate) fn widget_save_required(
        &self,
        task: TaskId,
        args: &Value,
    ) -> Result<Vec<Capability>, ToolError> {
        let a = SaveArgs::parse(args)?;
        let cap = |kind: &str, scope: &str, action: &str| {
            Capability::new(kind, scope, action).map_err(|e| ToolError::Invalid(e.to_string()))
        };
        let mut required = vec![cap("widget", "*", "create")?];
        if let Some(hub) = &a.hub
            && self.tasks.get(&task).and_then(|t| t.hub.as_ref()) != Some(hub)
        {
            required.push(cap("hub", hub, "update")?);
        }
        Ok(required)
    }

    fn save_user_widgets(&self) -> anyhow::Result<()> {
        let Some(path) = &self.user_widgets_path else {
            return Ok(());
        };
        crate::files::write_atomic(path, &serde_json::to_vec_pretty(&self.user_widgets)?)?;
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
    /// `seen`: what the page measured once drawn, if the interface drew it;
    /// `pictured`: a picture of it goes with the answer.
    pub(crate) fn widget_check_tool(
        &self,
        args: &Value,
        seen: Option<Vec<String>>,
        pictured: bool,
    ) -> Result<ToolRun, ToolError> {
        let a = CheckArgs::parse(args)?;
        let now = now_ms();
        let (r, fixed) = agent_card(&a.card, now);
        match r {
            Err(faults) => Ok(output(json!({
                "ok": false,
                "faults": faults,
                "fixed": fixed,
                "now_ms": now,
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
                let design = design_notes(&c);
                let cut = seen.as_ref().is_some_and(|s| !s.is_empty());
                let mut next = String::new();
                if cut {
                    next.push_str(
                        "Look at each thing in seen: fix it unless it is meant, then check again. ",
                    );
                }
                if !design.is_empty() {
                    next.push_str("The card is valid but plain: fix each design note. ");
                }
                if pictured {
                    next.push_str("If a picture of the three sizes follows, look at it as the user would, twice: is each drawing recognised at once, is anything cut, crowded, lopsided or lost on its ground, does one thing lead, does it fit their taste? Fix what is wrong and check again. ");
                }
                next.push_str(if cut || !design.is_empty() {
                    "Then call widget_save."
                } else {
                    "When nothing is left to fix, call widget_save with this same card (the corrections above are applied again)."
                });
                let drawn = match &seen {
                    Some(_) => "drawn out of sight: seen lists what looks wrong",
                    None => "not drawn: nobody has seen this card yet, don't say you looked at it",
                };
                let bytes = serde_json::to_vec(&c).map(|b| b.len()).unwrap_or(0);
                Ok(output(json!({
                    "ok": true,
                    "S": draws("S"), "M": draws("M"), "L": draws("L"),
                    "bytes": bytes,
                    "fixed": fixed,
                    "now_ms": now,
                    "design": design,
                    "drawn": drawn,
                    "seen": seen.unwrap_or_default(),
                    "next": next,
                    "note": "S is up to 370×185 px, M up to 760×185 px, L up to 760×385 px; on a small screen the widths shrink to about 290 and 600."
                })))
            }
        }
    }

    /// `icon_search`: the icons of both sets that fit some words.
    pub(crate) fn icon_search_tool(&self, args: &Value) -> Result<ToolRun, ToolError> {
        let a = IconSearchArgs::parse(args)?;
        let mut answer = serde_json::Map::new();
        for query in &a.queries {
            let names: Vec<String> = hubio_icons::search(query, MAX_ICONS_FOUND)
                .iter()
                .map(hubio_icons::Icon::full_name)
                .collect();
            answer.insert(query.trim().to_owned(), json!(names));
        }
        Ok(output(json!({
            "icons": answer,
            "note": "A plain name is a Lucide icon (thin lines). ph: is a Phosphor icon, with a weight: regular, bold, fill or duotone. Take the one that shows the thing best; keep one set and one weight within a widget. Nothing fits: draw it."
        })))
    }

    /// `widget_save` : un widget neuf, posé à la fin du Home, ou la mise à
    /// jour d'un widget que cet agent a fait.
    pub(crate) fn widget_save_tool(
        &mut self,
        caller: &ComponentId,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let a = SaveArgs::parse(args)?;
        let now = now_ms();
        let card = agent_card(&a.card, now).0.map_err(|f| {
            ToolError::Invalid(format!(
                "the card has faults (fix them with widget_check):\n{}",
                f.join("\n")
            ))
        })?;
        let name = a.name.split_whitespace().collect::<Vec<_>>().join(" ");
        let request = a.request.trim().to_owned();
        check_text(&name, &request).map_err(ToolError::Invalid)?;
        if let Some(hub) = &a.hub {
            let open = self.hub(hub).map(|h| !h.archived);
            if !open.map_err(|e| ToolError::Invalid(e.to_string()))? {
                return Err(ToolError::Invalid(format!("the hub {hub} is archived")));
            }
        }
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
        let mut on_home = self.home_blocks().iter().any(|b| b.kind == kind);
        let mut in_hub = false;
        if let Some(hub) = &a.hub {
            use crate::protocol::BlockSize as HubSize;
            let size = match size_of(a.size.as_deref()) {
                BlockSize::S => HubSize::Small,
                BlockSize::M => HubSize::Wide,
                BlockSize::L => HubSize::Large,
            };
            match self.add_widget_to_hub(caller.as_str(), hub, &id, size) {
                Ok(true) => in_hub = true,
                Ok(false) => {
                    note = "saved, but the hub's overview is full: the user can remove a block, then add it from Arrange the overview".into()
                }
                Err(e) => note = format!("saved, but it could not be put in the hub ({e})"),
            }
            // Only what shows somewhere is announced.
            if created && in_hub {
                self.pulse_widget_added(&name, Some(hub.as_str()));
            }
        } else if created {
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
            self.pulse_widget_added(&name, None);
        }
        Ok(output(json!({
            "id": id, "kind": kind, "on_home": on_home, "hub": a.hub, "in_hub": in_hub, "note": note,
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
        let gone = self
            .home_remove_kind(&kind)
            .and_then(|()| self.drop_lost_widgets());
        let note = match gone {
            Ok(()) => String::new(),
            Err(e) => format!("deleted, but its block could not be taken away ({e})"),
        };
        Ok(output(json!({"deleted": a.id, "note": note})))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_opaque() {
        assert!(valid_id("w1") && valid_id("w42"));
        assert!(!valid_id("w") && !valid_id("w01") && !valid_id("lisbon") && !valid_id("w1-a"));
    }

    /// `widget_save` with `hub`: the widget shows in the hub, not on the
    /// Home. The task's own hub needs nothing more; another one, the right
    /// to change it. Deleted, it leaves the hub too.
    #[test]
    fn a_widget_in_a_hub() {
        let mut core = Core::new(
            crate::policy::Policy::default(),
            crate::audit::AuditLog::in_memory(),
        );
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        let agent: ComponentId = "org.hubio.widget-builder".parse().unwrap();
        for name in ["Lisbon", "Porto"] {
            core.create_hub("user", name, "").unwrap();
        }
        let req = json!({"method": "create_task", "params": {"description": "x", "budget": 5, "agent": agent, "hub": "lisbon"}});
        let r = core.handle_as(
            &crate::identity::Peer::User,
            serde_json::from_value(req).unwrap(),
        );
        let task = r.result.unwrap()["id"].as_u64().unwrap();
        let args = |hub: &str| json!({"name": "Countdown", "request": "a countdown", "card": "{\"value\": \"12 days\"}", "size": "L", "hub": hub});
        let caps = |core: &Core, hub: &str| -> Vec<String> {
            core.widget_save_required(task, &args(hub))
                .unwrap()
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(caps(&core, "lisbon"), ["widget:*:create"]);
        assert_eq!(
            caps(&core, "porto"),
            ["widget:*:create", "hub:porto:update"]
        );

        let save = |core: &mut Core, hub: &str| -> Result<Value, ToolError> {
            core.widget_save_tool(&agent, &args(hub))
                .map(|r| serde_json::from_str(&r.output).unwrap())
        };
        assert!(save(&mut core, "madrid").is_err());
        assert!(core.user_widgets.0.is_empty());
        let out = save(&mut core, "lisbon").unwrap();
        assert_eq!(out["in_hub"], true, "{out}");
        assert_eq!(out["on_home"], false, "{out}");
        let hub = core.get_hub_view("lisbon").unwrap();
        let blocks = hub["blocks"].as_array().unwrap();
        // After what the overview showed already.
        assert_eq!(blocks[0]["kind"], "threads", "{hub}");
        assert_eq!(
            blocks[1],
            json!({"kind": "widget", "widget": "w1", "size": "large"})
        );
        assert_eq!(hub["widgets"]["w1"]["card"]["value"], "12 days");
        // The agents get the block, never the card.
        assert!(core.get_hub("lisbon").unwrap().get("widgets").is_none());

        // The user puts it in another hub; one that doesn't exist, no.
        let mut put = |blocks: Value| {
            core.update_hub(
                "user",
                "porto",
                None,
                None,
                None,
                Some(serde_json::from_value(blocks).unwrap()),
            )
        };
        assert!(put(json!([{"kind": "widget", "widget": "w9"}])).is_err());
        assert!(put(json!([{"kind": "widget"}])).is_err());
        assert!(put(json!([{"kind": "threads", "widget": "w1"}])).is_err());
        put(json!([{"kind": "widget", "widget": "w1"}])).unwrap();

        // Its file unreadable: the block stays, and can still be arranged.
        let kept = std::mem::take(&mut core.user_widgets);
        let again = json!([{"kind": "widget", "widget": "w1"}, {"kind": "threads"}]);
        core.update_hub(
            "user",
            "porto",
            None,
            None,
            None,
            Some(serde_json::from_value(again).unwrap()),
        )
        .unwrap();
        core.user_widgets = kept;
        core.update_hub(
            "user",
            "porto",
            None,
            None,
            None,
            Some(serde_json::from_value(json!([{"kind": "widget", "widget": "w1"}])).unwrap()),
        )
        .unwrap();

        core.widget_delete_tool(&agent, &json!({"id": "w1"}))
            .unwrap();
        let hub = core.get_hub("lisbon").unwrap();
        assert_eq!(hub["blocks"].as_array().unwrap().len(), 1, "{hub}");
        assert!(core.get_hub("porto").unwrap().get("blocks").is_none());
    }

    #[test]
    fn names_are_readable() {
        assert!(check_text("Lisbon", "a countdown").is_ok());
        assert!(check_text("Lis\u{202E}bon", "a countdown").is_err());
        assert!(check_text("Lis\u{200B}bon", "a countdown").is_err());
        assert!(check_text("Lisbon", "a\u{0007}").is_err());
        assert!(check_text("", "a").is_err());
    }

    #[test]
    fn without_action_or_marker() {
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
mod lenient_tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    /// Ce que Gemini Flash-Lite a envoyé pour la météo de Valence
    /// (2026-12-16) : remis d'aplomb, puis accepté.
    #[test]
    fn malformed_cards_from_gemini() {
        let view = json!({"type": "stack", "gap": "16", "padding": 18, "children": [
            {"type": "text", "text": "17°C", "size": "48", "weight": "bold"},
            {"type": "text", "text": "Valencia", "size": 12, "tabular": "true"},
            {"type": "icon", "name": "partly-cloudy", "size": 24},
            {"type": "chart", "kind": "bars", "data": ["16", "19"], "labels": ["12h", "15h"]}]});
        let card = json!({
            "title": "Valencia Weather", "value": 17,
            "name": "Valencia", "request": "weather",
            "relevance": true,
            "expires_ms": 1_740_000_000_000u64,
            "view": view.to_string(),
            "views": json!({"S": view.to_string()}).to_string(),
        });
        let (r, fixed) = agent_card(&card, NOW);
        let c = r.unwrap_or_else(|f| panic!("{f:?} {fixed:?}"));
        assert!(c.relevance.is_none() && c.expires_ms.is_none());
        assert_eq!(c.value.as_deref(), Some("17"));
        let v = serde_json::to_value(c.view.unwrap()).unwrap();
        assert_eq!(v["gap"].as_f64(), Some(16.0));
        assert_eq!(v["children"][0]["size"].as_f64(), Some(48.0));
        assert_eq!(v["children"][1]["size"].as_f64(), Some(13.0));
        assert_eq!(v["children"][1]["tabular"], true);
        assert_eq!(v["children"][2]["name"], "cloud-sun");
        assert_eq!(v["children"][3]["data"][1].as_f64(), Some(19.0));
        assert!(c.views.contains_key("S"));
        // Chaque correction est dite.
        for k in [
            "view:",
            "views:",
            "relevance",
            "expires_ms",
            "card.name",
            "card.request",
            "size: 12",
        ] {
            assert!(
                fixed.iter().any(|f| f.contains(k)),
                "{k} absent de {fixed:?}"
            );
        }
    }

    /// Ce qui ne se devine pas reste une faute, dite clairement.
    #[test]
    fn errors_are_clear() {
        let (r, _) = agent_card(&json!({"view": "{type:"}), NOW);
        let f = r.unwrap_err().join("\n");
        assert!(f.contains("not a valid JSON brick"), "{f}");
        let (r, _) = agent_card(
            &json!({"view": {"type": "stack", "children": ["..."]}}),
            NOW,
        );
        assert!(r.unwrap_err().join("\n").contains("no placeholders"));
        let (r, _) = agent_card(&json!({"view": {"dir": "v", "children": []}}), NOW);
        assert!(r.unwrap_err().join("\n").contains("type: missing"));
        let (r, _) = agent_card(
            &json!({"view": {"type": "icon", "name": "cloud-sunny"}}),
            NOW,
        );
        let f = r.unwrap_err().join("\n");
        assert!(
            f.contains("closest: cloud,") || f.contains("closest: cloud-"),
            "{f}"
        );
        let (r, fixed) = agent_card(&json!("{\"value\": \"12\"}\n}"), NOW);
        assert_eq!(r.unwrap().value.as_deref(), Some("12"));
        assert_eq!(fixed.len(), 1);
        assert!(agent_card(&json!("{\"value\": \"12\"}, 3"), NOW).0.is_err());
    }

    /// Les exemples du guide de l'agent passent tels quels.
    #[test]
    fn guide_examples() {
        let guide = include_str!("../../../components/org.hubio.widget-builder/AGENTS.md");
        let mut n = 0;
        for block in guide.split("```json\n").skip(1) {
            let text = block.split("```").next().unwrap();
            let card: Value = serde_json::from_str(text).unwrap();
            let (r, fixed) = agent_card(&card, NOW);
            let card = r.unwrap_or_else(|f| panic!("exemple {n} : {f:?}"));
            assert!(fixed.is_empty(), "exemple {n} : {fixed:?}");
            let notes = design_notes(&card);
            assert!(notes.is_empty(), "exemple {n} : {notes:?}");
            n += 1;
        }
        assert!(n >= 3);
    }
}

#[cfg(test)]
mod broker_tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::identity::Peer;
    use crate::policy::Policy;
    use hubio_protocol::protocol::Request;

    /// Seen with a real model: a red guitar, small, on a red card.
    #[test]
    fn a_drawing_lost_on_its_ground_is_said() {
        let notes = |size: u32, fill: &str| {
            let card = json!({"theme": "ember", "views": {"M": {"type": "stack", "children": [
                {"type": "text", "text": "25", "size": 64},
                {"type": "drawing", "size": size, "svg": format!("<circle cx='50' cy='50' r='40' fill='{fill}'/><circle cx='50' cy='50' r='9' fill='#fff6e5'/>")}
            ]}, "S": {"type": "stack", "children": [{"type": "text", "text": "25", "size": 64}, {"type": "bar", "value": 0.8}]}}});
            design_notes(&parse_card(&card).unwrap()).join("\n")
        };
        let bad = notes(68, "#b9452b");
        assert!(
            bad.contains("68 px") && bad.contains("#b9452b melts"),
            "{bad}"
        );
        assert_eq!(notes(120, "#2b2440"), "");
    }

    /// Le vrai chemin : une tâche confiée au créateur de widgets vérifie
    /// une carte, la pose sur le Home, la met à jour puis l'enlève ; tout
    /// est permis par défaut (rien ne touche aux données de l'utilisateur).
    #[test]
    fn the_widget_builder_places_a_widget_on_home() {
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
            json!({"description": "A countdown to Lisbon", "budget": 6, "agent": "org.hubio.widget-builder"}),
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
        let r = tool(
            &mut core,
            "1",
            "widget_check",
            json!({"card": bad.to_string()}),
        );
        assert_eq!(r["ok"], false, "{r}");
        let card = json!({"value": "12 days", "caption": "Lisbon"});
        let r = tool(
            &mut core,
            "2",
            "widget_check",
            json!({"card": card.to_string()}),
        );
        assert_eq!(r["ok"], true, "{r}");
        // Nobody drew it: said, never made up.
        assert!(r["drawn"].as_str().unwrap().starts_with("not drawn"));
        // With an interface there, it is drawn first.
        user(&mut core, "pulse_view", json!({}));
        let booth = core.broker.ctx.as_ref().unwrap().booth().clone();
        let interface = std::thread::spawn(move || {
            let id = loop {
                if let Some(id) = booth.first() {
                    break id;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            };
            assert_eq!(booth.card(&id).unwrap()["value"], "12 days");
            booth.drawn(&id, Some(vec!["S: the text is cut".into()]), None);
            booth.drawn(&id, None, Some("UE5H".into()));
        });
        let req = json!({"method": "call_tool", "params": {"task": task, "op": "2b", "name": "widget_check", "arguments": {"card": card.to_string()}}});
        let out = core
            .handle_as(&agent, serde_json::from_value(req).unwrap())
            .result
            .unwrap();
        interface.join().unwrap();
        assert_eq!(out["output"]["picture"], "UE5H", "{out}");
        let r: Value = serde_json::from_str(out["output"]["content"].as_str().unwrap()).unwrap();
        assert_eq!(r["seen"][0], "S: the text is cut");
        assert!(r["next"].as_str().unwrap().contains("thing in seen"));
        let r = user(&mut core, "pulse_view", json!({}));
        assert!(r["draft"].is_null());
        let r = tool(
            &mut core,
            "3",
            "widget_save",
            json!({"name": "Lisbon countdown", "request": "a countdown to my Lisbon trip", "card": card.to_string()}),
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
            json!({"id": "w1", "name": "Lisbon countdown", "request": "a countdown to my Lisbon trip", "card": "{\"value\": \"11 days\"}"}),
        );
        assert_eq!(r["id"], "w1");
        assert_eq!(core.user_widgets.0.len(), 1);
        assert_eq!(
            core.user_widgets.0["w1"].card.value.as_deref(),
            Some("11 days")
        );
        // Un autre agent n'y touche pas.
        let other = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let req = json!({"method": "call_tool", "params": {"task": task, "op": "x", "name": "widget_save", "arguments": {"id": "w1", "name": "X", "request": "x", "card": "{\"value\": \"1\"}"}}});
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
