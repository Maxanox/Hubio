//! Les vues d'un widget : un arbre de briques (piles, texte, formes,
//! tracés, jauges, graphiques, points, heure vivante), en JSON, que le
//! cadre de confiance (le shell) dessine. Des données, jamais du code : ce
//! module lit l'arbre, refuse ce qui n'est pas dans le vocabulaire, borne
//! tout (profondeur, nombre de briques, textes, séries) et vérifie le
//! contraste du texte et des icônes sur le fond. Il rend l'arbre normalisé,
//! ou des fautes précises (`view.children[2].color: …`) qu'un agent peut
//! corriger. Voir docs/widgets.md.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::{Map, Value};

/// Briques d'une vue, au plus.
pub const MAX_NODES: usize = 250;
/// Profondeur d'une vue, au plus.
pub const MAX_DEPTH: usize = 10;
/// Enfants d'une pile ou d'une grille, au plus.
const MAX_CHILDREN: usize = 40;
/// Longueur d'un texte, au plus (en caractères).
const MAX_TEXT: usize = 300;
/// Points d'un graphique, au plus.
const MAX_SERIES: usize = 60;
/// Marques d'une grille de points, au plus.
const MAX_DOTS: usize = 400;
/// Pas d'un tracé, au plus.
const MAX_STEPS: usize = 200;
/// Taille d'une vue en JSON, au plus.
pub const MAX_BYTES: usize = 48 * 1024;

/// Les tailles de texte permises (en pixels CSS) : une échelle, pas un
/// nombre libre, pour que les widgets se ressemblent.
pub const TEXT_SIZES: &[u64] = &[11, 13, 15, 17, 20, 24, 28, 34, 40, 48, 56, 64, 80, 96];

/// Les illustrations que le shell sait dessiner (brique `art`). À garder
/// égal à `art.ts`. Celles de [`ART_LEVELS`] montrent une valeur.
pub const ART: &[&str] = &[
    "ball",
    "balloons",
    "battery",
    "bike",
    "book",
    "bread",
    "cake",
    "calendar",
    "cat",
    "cloud",
    "cloud-sun",
    "coins",
    "dumbbell",
    "flame",
    "gift",
    "glass",
    "heart",
    "house",
    "leaf",
    "moon",
    "mountain",
    "mug",
    "plane",
    "plant",
    "rain",
    "record",
    "rocket",
    "route",
    "shoe",
    "snow",
    "storm",
    "suitcase",
    "sun",
    "target",
    "ticket",
    "trophy",
];

/// Les illustrations qui montrent un niveau (`value`, de 0 à 1).
pub const ART_LEVELS: &[&str] = &[
    "battery", "coins", "glass", "moon", "mug", "plant", "route", "target",
];

/// Les décors d'une carte (`scene`), dessinés derrière la vue dans les
/// teintes de son thème.
pub const SCENES: &[&str] = &[
    "city",
    "confetti",
    "dunes",
    "grid",
    "hills",
    "mountains",
    "rays",
    "rings",
    "stars",
    "waves",
];

/// Les polices d'un texte : celle de l'OS, à chasse fixe, ronde (vie
/// quotidienne), à empattements (lecture, lettres), étroite (panneaux).
pub const FONTS: &[&str] = &["sans", "mono", "rounded", "serif", "condensed"];

/// Un thème de widget : son fond et la valeur de chaque jeton dessus. Une
/// seule source pour le cœur et l'interface : `ui/theme/widget-themes.json`.
#[derive(Debug, Deserialize)]
pub struct Theme {
    pub name: String,
    /// À quoi il va (dit à l'agent qui se trompe de nom).
    pub hint: String,
    background: Vec<String>,
    #[serde(flatten)]
    tokens: BTreeMap<String, Value>,
}

static THEMES: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../ui/theme/widget-themes.json"))
        .expect("widget-themes.json")
});

impl Theme {
    fn stops(&self) -> Vec<Rgba> {
        self.background.iter().filter_map(|c| hex(c)).collect()
    }

    /// La valeur d'un jeton dans ce thème, s'il la change.
    fn token(&self, name: &str) -> Option<Rgba> {
        match name {
            "bg" | "panel" => hex(self.background.first()?),
            // Plus discret, il ne se lirait plus : l'interface fait pareil.
            "faint" => self.token("muted"),
            _ => hex(self.tokens.get(name)?.as_str()?),
        }
    }
}

/// Le thème de ce nom, ou la faute qui les donne tous.
pub fn theme(name: &str) -> Result<&'static Theme, String> {
    THEMES.iter().find(|t| t.name == name).ok_or_else(|| {
        format!(
            "theme: no theme {name:?}; one of {}",
            THEMES
                .iter()
                .map(|t| format!("{} ({})", t.name, t.hint))
                .collect::<Vec<_>>()
                .join(", ")
        )
    })
}

/// The colors of a drawing that melt into the card's ground, if they are a
/// third of its fills or more: a few are details on other shapes.
pub fn melting(theme_name: &str, svg: &str) -> Vec<String> {
    let Ok(theme) = theme(theme_name) else {
        return Vec::new();
    };
    let ground = theme.stops();
    // Not the contrast: yellow on lilac shows, though equally light.
    let distance = |a: [f64; 3], b: [f64; 3]| {
        (a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>()).sqrt()
    };
    let mut fills: Vec<&str> = svg
        .split("fill=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .filter(|c| *c != "none")
        .collect();
    fills.sort_unstable();
    fills.dedup();
    let found: Vec<String> = fills
        .iter()
        .filter(|c| {
            hex(c).is_some_and(|ink| {
                ground
                    .iter()
                    .any(|bg| distance(rgb(over(ink, &[*bg])), rgb(*bg)) < 60.0)
            })
        })
        .map(|c| (*c).to_owned())
        .collect();
    if found.len() * 3 < fills.len() {
        return Vec::new();
    }
    found
}

/// Les couleurs nommées : les jetons du thème (`--hb-*`), en RGBA.
const TOKENS: &[(&str, [f64; 4])] = &[
    ("text", [236.0, 237.0, 241.0, 1.0]),
    ("muted", [160.0, 163.0, 175.0, 1.0]),
    ("faint", [112.0, 115.0, 128.0, 1.0]),
    ("accent", [142.0, 150.0, 255.0, 1.0]),
    ("accent-2", [240.0, 196.0, 110.0, 1.0]),
    ("track", [255.0, 255.0, 255.0, 0.1]),
    ("warn", [238.0, 184.0, 92.0, 1.0]),
    ("ok", [112.0, 208.0, 150.0, 1.0]),
    ("danger", [240.0, 128.0, 128.0, 1.0]),
    ("bg", [13.0, 14.0, 18.0, 1.0]),
    ("panel", [17.0, 18.0, 23.0, 1.0]),
    ("surface", [255.0, 255.0, 255.0, 0.04]),
    ("surface-strong", [255.0, 255.0, 255.0, 0.1]),
    ("line", [255.0, 255.0, 255.0, 0.08]),
    ("on-light", [19.0, 20.0, 26.0, 1.0]),
    ("white", [255.0, 255.0, 255.0, 1.0]),
    ("black", [0.0, 0.0, 0.0, 1.0]),
    ("clear", [0.0, 0.0, 0.0, 0.0]),
];

/// Le fond d'un bloc quand le widget n'en donne pas (`--hb-panel`).
const PANEL: [f64; 4] = [17.0, 18.0, 23.0, 1.0];

const COMMON: &[&str] = &[
    "type",
    "padding",
    "background",
    "radius",
    "width",
    "height",
    "grow",
    "opacity",
    "border",
    "align_self",
    "place",
    "offset",
    "action",
    "item",
];

/// Le nom d'une action de la carte (`actions[].id`) : lettres, chiffres,
/// `-` et `_`.
pub fn action_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// Ce qu'une brique ouvre dans l'app (`?item=`) : un repère de l'app,
/// court, sans caractère de contrôle.
pub fn item_ref(s: &str) -> bool {
    !s.is_empty() && s.chars().count() <= MAX_ITEM && !s.chars().any(char::is_control)
}

/// La longueur d'un repère `item`.
pub const MAX_ITEM: usize = 200;

/// Les actions qu'une vue nomme (`action` sur une brique), pour vérifier
/// qu'elles existent dans la carte.
pub fn actions_named(v: &Value, out: &mut Vec<String>) {
    if let Some(o) = v.as_object() {
        if let Some(a) = o.get("action").and_then(Value::as_str) {
            out.push(a.to_owned());
        }
        if let Some(Value::Array(kids)) = o.get("children") {
            for k in kids {
                actions_named(k, out);
            }
        }
    }
}

type Rgba = [f64; 4];

/// Ce qu'on garde en descendant l'arbre : les fautes, le nombre de briques
/// vues et l'opacité cumulée des parents (elle pâlit l'encre). Les fonds
/// possibles sous une brique (un dégradé en donne plusieurs) descendent en
/// paramètre. Limite connue : dans une pile `z`, un texte n'est vérifié que
/// sur le fond de la pile, pas sur les formes posées dessous.
struct Walk<'a> {
    faults: &'a mut Vec<String>,
    nodes: usize,
    alpha: f64,
    theme: Option<&'static Theme>,
}

/// Au plus tant de fautes rendues : assez pour corriger, pas un roman.
const MAX_FAULTS: usize = 20;
/// Un nombre de graphique reste lisible (et JavaScript le calcule bien).
const MAX_VALUE: f64 = 1e12;
/// Une date au-delà, JavaScript ne la sait plus.
const MAX_TIME: u64 = 8_640_000_000_000_000;

/// Lit une vue. `Ok` : la vue normalisée ; `Err` : toutes les fautes
/// trouvées (une par ligne). `theme` : le thème de la carte, dont les jetons
/// et le fond servent au contraste.
pub fn parse_view(
    path: &str,
    v: &Value,
    theme: Option<&'static Theme>,
) -> Result<Value, Vec<String>> {
    let bytes = serde_json::to_vec(v).map(|b| b.len()).unwrap_or(usize::MAX);
    if bytes > MAX_BYTES {
        return Err(vec![format!("{path}: {bytes} bytes, {MAX_BYTES} at most")]);
    }
    let mut faults = Vec::new();
    let mut w = Walk {
        faults: &mut faults,
        nodes: 0,
        alpha: 1.0,
        theme,
    };
    let ground = theme.map_or_else(|| vec![PANEL], Theme::stops);
    let out = node(&mut w, path, v, 1, &ground);
    // La racine reste le geste « ouvrir l'app » : une action sur tout le
    // widget se jouerait sans qu'on lise son verbe.
    if out.get("action").is_some() {
        w.faults.push(format!(
            "{path}.action: not on the whole widget, on a brick that shows its verb"
        ));
    }
    // Drawings grow when their helpers are drawn: what is kept must pass
    // again at the next start.
    let bytes = serde_json::to_vec(&out)
        .map(|b| b.len())
        .unwrap_or(usize::MAX);
    if bytes > MAX_BYTES {
        w.faults.push(format!(
            "{path}: {bytes} bytes once drawn, {MAX_BYTES} at most; fewer or simpler drawings"
        ));
    }
    let nodes = w.nodes;
    if nodes > MAX_NODES {
        faults.push(format!("{path}: {nodes} bricks, {MAX_NODES} at most"));
    }
    if faults.is_empty() {
        Ok(out)
    } else {
        if faults.len() > MAX_FAULTS {
            let more = faults.len() - MAX_FAULTS;
            faults.truncate(MAX_FAULTS);
            faults.push(format!("… and {more} more faults"));
        }
        Err(faults)
    }
}

fn node(w: &mut Walk<'_>, path: &str, v: &Value, depth: usize, under: &[Rgba]) -> Value {
    w.nodes += 1;
    // Trop de briques : la faute est dite à la fin, inutile de tout lire.
    if w.nodes > MAX_NODES {
        return Value::Null;
    }
    let alpha = w.alpha;
    let out = brick(w, path, v, depth, under);
    w.alpha = alpha;
    out
}

fn brick(w: &mut Walk<'_>, path: &str, v: &Value, depth: usize, under: &[Rgba]) -> Value {
    let Some(obj) = v.as_object() else {
        w.faults.push(match v {
            Value::String(_) => format!(
                "{path}: a string that is not a valid JSON brick; send the brick as a JSON object with a \"type\" (no placeholders: write every brick out)"
            ),
            Value::Array(_) => format!("{path}: a brick is a JSON object with a \"type\", not a list"),
            Value::Null => format!("{path}: a brick is a JSON object with a \"type\", not null"),
            _ => format!(
                "{path}: a brick is a JSON object with a \"type\", not {v} (no placeholders: write every brick out)"
            ),
        });
        return Value::Null;
    };
    if depth > MAX_DEPTH {
        w.faults
            .push(format!("{path}: deeper than {MAX_DEPTH} levels"));
        return Value::Null;
    }
    let kind = obj.get("type").and_then(Value::as_str).unwrap_or("");
    let specific: &[&str] = match kind {
        "stack" => &["dir", "gap", "align", "justify", "children"],
        "grid" => &["columns", "gap", "children"],
        "spacer" => &[],
        "text" => &[
            "text", "size", "weight", "color", "font", "lines", "align", "tabular", "strike",
        ],
        "icon" => &["name", "weight", "size", "color", "fill"],
        "art" => &["name", "value", "size"],
        "drawing" => &["svg", "box", "size", "fit"],
        "shape" => &["shape", "fill", "stroke", "stroke_width"],
        "path" => &["d", "fill", "stroke", "stroke_width", "cap", "dash"],
        "ring" => &["value", "color", "track", "thickness", "size", "children"],
        "bar" => &["value", "color", "track", "thickness", "steps"],
        "chart" => &[
            "kind",
            "data",
            "labels",
            "color",
            "highlight",
            "min",
            "max",
            "values",
            "goal",
        ],
        "dots" => &["data", "columns", "color", "empty", "shape", "gap", "today"],
        "time" => &["at", "style", "size", "weight", "color", "tabular", "font"],
        "" => {
            w.faults.push(format!(
                "{path}.type: missing; every brick needs one: stack, grid, spacer, text, icon, drawing, art, shape, path, ring, bar, chart, dots, time"
            ));
            return Value::Null;
        }
        _ => {
            w.faults.push(format!(
                "{path}.type: {kind:?} is not a brick (stack, grid, spacer, text, icon, drawing, art, shape, path, ring, bar, chart, dots, time)"
            ));
            return Value::Null;
        }
    };
    let mut out = Map::new();
    for key in obj.keys() {
        if !COMMON.contains(&key.as_str()) && !specific.contains(&key.as_str()) {
            w.faults.push(format!("{path}.{key}: unknown for a {kind}"));
        }
    }
    out.insert("type".into(), Value::from(kind));

    // Les propriétés communes.
    match obj.get("padding") {
        // [vertical, horizontal] : une pastille.
        Some(Value::Array(_)) => pair(w, path, obj, &mut out, "padding", 0.0, 48.0),
        _ => num(w, path, obj, &mut out, "padding", 0.0, 48.0),
    }
    // Dans une pile `z` : où poser la brique, et de combien la décaler
    // (elle peut dépasser du bord, qui la coupe).
    word(
        w,
        path,
        obj,
        &mut out,
        "place",
        &[
            "top-left",
            "top",
            "top-right",
            "left",
            "center",
            "right",
            "bottom-left",
            "bottom",
            "bottom-right",
        ],
    );
    if obj.contains_key("offset") {
        pair(w, path, obj, &mut out, "offset", -200.0, 200.0);
    }
    num(w, path, obj, &mut out, "grow", 0.0, 10.0);
    num(w, path, obj, &mut out, "opacity", 0.0, 1.0);
    if let Some(o) = out.get("opacity").and_then(Value::as_f64) {
        w.alpha *= o;
    }
    for k in ["width", "height"] {
        match obj.get(k) {
            None => {}
            Some(Value::String(s)) if s == "fill" => {
                out.insert(k.into(), Value::from("fill"));
            }
            Some(x) => match x.as_f64() {
                Some(n) if n.is_finite() && (0.0..=800.0).contains(&n) => {
                    out.insert(k.into(), Value::from(n));
                }
                _ => w.faults.push(format!(
                    "{path}.{k}: a number from 0 to 800 (pixels) or \"fill\""
                )),
            },
        }
    }
    match obj.get("radius") {
        None => {}
        Some(Value::String(s)) if s == "full" => {
            out.insert("radius".into(), Value::from("full"));
        }
        Some(x) => match x.as_f64() {
            Some(n) if n.is_finite() && (0.0..=64.0).contains(&n) => {
                out.insert("radius".into(), Value::from(n));
            }
            _ => w
                .faults
                .push(format!("{path}.radius: a number from 0 to 64 or \"full\"")),
        },
    }
    word(
        w,
        path,
        obj,
        &mut out,
        "align_self",
        &["start", "center", "end", "stretch"],
    );
    // Une brique qu'on touche : une action de la carte, ou un repère que
    // l'app ouvre. Pas les deux.
    match (obj.get("action"), obj.get("item")) {
        (Some(_), Some(_)) => w.faults.push(format!("{path}: action or item, not both")),
        (Some(a), None) => match a.as_str() {
            Some(a) if action_id(a) => {
                out.insert("action".into(), Value::from(a));
            }
            _ => w.faults.push(format!(
                "{path}.action: the id of one of the card's actions"
            )),
        },
        (None, Some(i)) => match i.as_str() {
            Some(i) if item_ref(i) => {
                out.insert("item".into(), Value::from(i));
            }
            _ => w.faults.push(format!(
                "{path}.item: 1 to {MAX_ITEM} characters, what the app opens"
            )),
        },
        (None, None) => {}
    }
    if let Some(b) = obj.get("border")
        && let Some(c) = color(w, &format!("{path}.border"), b)
    {
        out.insert("border".into(), c.0);
    }
    // Le fond de cette brique devient celui de ses enfants.
    let mut here: Vec<Rgba> = under.to_vec();
    if let Some(bg) = obj.get("background")
        && let Some((value, stops)) = fill(w, &format!("{path}.background"), bg)
    {
        out.insert("background".into(), value);
        // Chaque arrêt posé sur chaque fond d'en dessous.
        here = stops
            .iter()
            .flat_map(|s| under.iter().map(move |u| over(*s, &[*u])))
            .collect();
    }

    match kind {
        "stack" => {
            word(w, path, obj, &mut out, "dir", &["v", "h", "z"]);
            num(w, path, obj, &mut out, "gap", 0.0, 48.0);
            word(
                w,
                path,
                obj,
                &mut out,
                "align",
                &["start", "center", "end", "stretch", "baseline"],
            );
            word(
                w,
                path,
                obj,
                &mut out,
                "justify",
                &["start", "center", "end", "between"],
            );
            children(w, path, obj, &mut out, depth, &here, true);
        }
        "grid" => {
            int(w, path, obj, &mut out, "columns", 1, 12, true);
            num(w, path, obj, &mut out, "gap", 0.0, 48.0);
            children(w, path, obj, &mut out, depth, &here, true);
        }
        "spacer" => {}
        "text" => {
            match obj.get("text") {
                Some(Value::String(t)) => match line(t) {
                    Ok(t) => {
                        out.insert("text".into(), Value::from(t));
                    }
                    Err(e) => w.faults.push(format!("{path}.text: {e}")),
                },
                Some(Value::Number(n)) => {
                    out.insert("text".into(), Value::from(n.to_string()));
                }
                _ => w.faults.push(format!("{path}.text: required, a string")),
            }
            let size = text_style(w, path, obj, &mut out);
            word(w, path, obj, &mut out, "font", FONTS);
            int(w, path, obj, &mut out, "lines", 1, 8, false);
            word(w, path, obj, &mut out, "align", &["start", "center", "end"]);
            flag(w, path, obj, &mut out, "tabular");
            flag(w, path, obj, &mut out, "strike");
            let need = if large(size, &out) { 3.0 } else { 4.5 };
            ink(w, path, obj, &mut out, "color", &here, need);
        }
        "icon" => {
            // A weight is Phosphor's: `heart` in duotone is `ph:heart`.
            let weighted = obj.contains_key("weight");
            let name = obj.get("name").and_then(Value::as_str);
            match name.and_then(|n| icon_name(n, weighted)) {
                Some(n) => {
                    if weighted {
                        if n.starts_with(hubio_icons::PHOSPHOR_PREFIX) {
                            word(w, path, obj, &mut out, "weight", hubio_icons::WEIGHTS);
                        } else {
                            w.faults.push(format!(
                                "{path}.weight: {n} is a Lucide icon, it has no weight; leave it out or take a Phosphor icon (ph:…, found with icon_search)"
                            ));
                        }
                    }
                    out.insert("name".into(), Value::from(n));
                }
                None => w.faults.push(unknown_icon(path, name)),
            }
            num(w, path, obj, &mut out, "size", 10.0, 96.0);
            paint(w, path, obj, &mut out, "fill");
            ink(w, path, obj, &mut out, "color", &here, 3.0);
        }
        "art" => {
            match obj.get("name").and_then(Value::as_str) {
                Some(n) if ART.contains(&n) => {
                    out.insert("name".into(), Value::from(n));
                    if obj.contains_key("value") && !ART_LEVELS.contains(&n) {
                        w.faults.push(format!(
                            "{path}.value: {n} shows no level; those that do: {}",
                            ART_LEVELS.join(", ")
                        ));
                    }
                }
                other => w.faults.push(format!(
                    "{path}.name: no art {:?}; one of {}",
                    other.unwrap_or(""),
                    ART.join(", ")
                )),
            }
            num(w, path, obj, &mut out, "value", 0.0, 1.0);
            num(w, path, obj, &mut out, "size", 24.0, 360.0);
        }
        "drawing" => drawing(w, path, obj, &mut out, &here),
        "shape" => {
            word(
                w,
                path,
                obj,
                &mut out,
                "shape",
                &["rect", "circle", "capsule"],
            );
            paint(w, path, obj, &mut out, "fill");
            paint(w, path, obj, &mut out, "stroke");
            num(w, path, obj, &mut out, "stroke_width", 0.5, 16.0);
        }
        "path" => {
            steps(w, path, obj, &mut out);
            paint(w, path, obj, &mut out, "fill");
            paint(w, path, obj, &mut out, "stroke");
            num(w, path, obj, &mut out, "stroke_width", 0.5, 16.0);
            word(w, path, obj, &mut out, "cap", &["round", "butt", "square"]);
            if let Some(d) = obj.get("dash") {
                match d
                    .as_array()
                    .map(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<_>>>())
                {
                    Some(Some(a))
                        if a.len() == 2
                            && a.iter().all(|x| x.is_finite() && (0.0..=50.0).contains(x)) =>
                    {
                        out.insert("dash".into(), Value::from(a));
                    }
                    _ => w
                        .faults
                        .push(format!("{path}.dash: [on, off], 2 numbers from 0 to 50")),
                }
            }
        }
        "ring" => {
            num(w, path, obj, &mut out, "value", 0.0, 1.0);
            paint(w, path, obj, &mut out, "color");
            paint(w, path, obj, &mut out, "track");
            num(w, path, obj, &mut out, "thickness", 2.0, 32.0);
            num(w, path, obj, &mut out, "size", 24.0, 320.0);
            children(w, path, obj, &mut out, depth, &here, false);
        }
        "bar" => {
            num(w, path, obj, &mut out, "value", 0.0, 1.0);
            paint(w, path, obj, &mut out, "color");
            paint(w, path, obj, &mut out, "track");
            num(w, path, obj, &mut out, "thickness", 2.0, 32.0);
            int(w, path, obj, &mut out, "steps", 2, 31, false);
        }
        "chart" => {
            word(
                w,
                path,
                obj,
                &mut out,
                "kind",
                &["bars", "line", "area", "pie"],
            );
            let n = numbers(w, path, obj, &mut out, "data", MAX_SERIES, false).unwrap_or(0);
            if let Some(l) = obj.get("labels") {
                match l.as_array() {
                    Some(a) if a.len() == n => {
                        let mut labels = Vec::new();
                        for (i, x) in a.iter().enumerate() {
                            match x.as_str().map(line) {
                                Some(Ok(t)) if t.chars().count() <= 8 => {
                                    labels.push(Value::from(t))
                                }
                                _ => w.faults.push(format!(
                                    "{path}.labels[{i}]: a string, 8 characters at most"
                                )),
                            }
                        }
                        out.insert("labels".into(), Value::from(labels));
                    }
                    _ => w
                        .faults
                        .push(format!("{path}.labels: one string per value of data ({n})")),
                }
            }
            paint(w, path, obj, &mut out, "color");
            if let Some(h) = obj.get("highlight") {
                match h.as_i64() {
                    Some(i) if n > 0 && i >= -(n as i64) && i < n as i64 => {
                        out.insert(
                            "highlight".into(),
                            Value::from(if i < 0 { n as i64 + i } else { i }),
                        );
                    }
                    _ => w.faults.push(format!(
                        "{path}.highlight: an index of data (-1 is the last)"
                    )),
                }
            }
            for k in ["min", "max", "goal"] {
                if let Some(x) = obj.get(k) {
                    match x.as_f64() {
                        Some(f) if f.is_finite() => {
                            out.insert(k.into(), Value::from(f));
                        }
                        _ => w.faults.push(format!("{path}.{k}: a number")),
                    }
                }
            }
            if let (Some(lo), Some(hi)) = (
                out.get("min").and_then(Value::as_f64),
                out.get("max").and_then(Value::as_f64),
            ) && lo >= hi
            {
                w.faults.push(format!("{path}.max: greater than min"));
            }
            for k in ["data", "min", "max", "goal"] {
                let big = |x: &Value| x.as_f64().is_some_and(|f| f.abs() > MAX_VALUE);
                let over = match out.get(k) {
                    Some(Value::Array(a)) => a.iter().any(big),
                    Some(x) => big(x),
                    None => false,
                };
                if over {
                    w.faults
                        .push(format!("{path}.{k}: numbers from -1e12 to 1e12"));
                }
            }
            flag(w, path, obj, &mut out, "values");
            let at = |k: &str| out.get(k).and_then(Value::as_f64);
            if let Some(goal) = at("goal")
                && (at("min").is_some_and(|lo| goal < lo) || at("max").is_some_and(|hi| goal > hi))
            {
                w.faults
                    .push(format!("{path}.goal: between min and max, or give no max"));
            }
            if obj.get("kind").and_then(Value::as_str) == Some("pie") {
                pie(w, path, obj);
            }
        }
        "dots" => {
            let n = numbers(w, path, obj, &mut out, "data", MAX_DOTS, true).unwrap_or(0);
            int(w, path, obj, &mut out, "columns", 1, 53, false);
            paint(w, path, obj, &mut out, "color");
            paint(w, path, obj, &mut out, "empty");
            word(w, path, obj, &mut out, "shape", &["circle", "square"]);
            num(w, path, obj, &mut out, "gap", 0.0, 12.0);
            if let Some(t) = obj.get("today") {
                match t.as_u64() {
                    Some(i) if (i as usize) < n => {
                        out.insert("today".into(), Value::from(i));
                    }
                    _ => w.faults.push(format!("{path}.today: an index of data")),
                }
            }
            if let Some(Value::Array(d)) = out.get("data")
                && d.iter()
                    .any(|x| x.as_f64().is_some_and(|f| !(0.0..=1.0).contains(&f)))
            {
                w.faults.push(format!(
                    "{path}.data: each mark is a number from 0 to 1, or null"
                ));
            }
        }
        "time" => {
            match obj.get("at").and_then(Value::as_u64) {
                Some(at) if at <= MAX_TIME => {
                    out.insert("at".into(), Value::from(at));
                }
                _ => w.faults.push(format!(
                    "{path}.at: required, a time in milliseconds since 1970"
                )),
            }
            word(
                w,
                path,
                obj,
                &mut out,
                "style",
                &["countdown", "relative", "clock", "date"],
            );
            word(w, path, obj, &mut out, "font", FONTS);
            let size = text_style(w, path, obj, &mut out);
            flag(w, path, obj, &mut out, "tabular");
            let need = if large(size, &out) { 3.0 } else { 4.5 };
            ink(w, path, obj, &mut out, "color", &here, need);
        }
        _ => unreachable!(),
    }
    Value::Object(out)
}

/// La taille de texte de l'échelle la plus proche.
pub fn nearest_text_size(n: f64) -> u64 {
    // À égale distance, la plus grande (plus lisible).
    *TEXT_SIZES
        .iter()
        .min_by(|a, b| {
            ((**a as f64) - n)
                .abs()
                .total_cmp(&((**b as f64) - n).abs())
                .then(b.cmp(a))
        })
        .expect("échelle non vide")
}

/// A free drawing: its SVG, read again shape by shape ([`crate::drawing`]),
/// and the box its coordinates are in.
fn drawing(
    w: &mut Walk<'_>,
    path: &str,
    obj: &Map<String, Value>,
    out: &mut Map<String, Value>,
    under: &[Rgba],
) {
    let Some(source) = obj.get("svg").and_then(Value::as_str) else {
        w.faults.push(format!(
            "{path}.svg: the shapes as SVG text, with single quotes: \"<circle cx='50' cy='50' r='40' fill='accent'/>\""
        ));
        return;
    };
    // The colors of its shapes, to see that something shows on the ground.
    let mut inks: Vec<Rgba> = Vec::new();
    let read = crate::drawing::read(source, &mut |c| {
        let mut quiet = Vec::new();
        let mut here = Walk {
            faults: &mut quiet,
            nodes: 0,
            alpha: 1.0,
            theme: w.theme,
        };
        let (v, rgba) = color(&mut here, "", &Value::from(c))?;
        inks.push(rgba);
        v.as_str().map(str::to_owned)
    });
    let own = match read {
        Ok(d) => {
            out.insert("svg".into(), Value::from(d.svg));
            d.size
        }
        Err(faults) => {
            for f in faults {
                w.faults.push(format!("{path}.svg: {f}"));
            }
            return;
        }
    };
    if !inks.is_empty()
        && !inks.iter().any(|c| {
            under
                .iter()
                .all(|bg| contrast(rgb(over(*c, &[*bg])), rgb(*bg)) >= 1.4)
        })
    {
        w.faults.push(format!(
            "{path}.svg: none of its colors shows on this ground; take some much lighter or darker"
        ));
    }
    let size = match obj.get("box") {
        Some(v) => match v.as_array().map(|a| a.iter().map(Value::as_f64).collect()) {
            Some(Some::<Vec<f64>>(b)) if b.len() == 2 => [b[0], b[1]],
            _ => [0.0, 0.0],
        },
        None => own.unwrap_or([100.0, 100.0]),
    };
    if !size.iter().all(|x| (4.0..=2000.0).contains(x)) {
        w.faults.push(format!(
            "{path}.box: [width, height] of the drawing's own coordinates (or its viewBox), 4 to 2000 each"
        ));
        return;
    }
    if !(0.1..=10.0).contains(&(size[0] / size[1])) {
        w.faults.push(format!(
            "{path}.box: at most ten times wider than high, or the other way"
        ));
    }
    out.insert("box".into(), Value::from(size.to_vec()));
    num(w, path, obj, out, "size", 16.0, 385.0);
    word(w, path, obj, out, "fit", &["contain", "cover"]);
}

/// The name to keep for an icon, or `None` if neither set has it. A name
/// that only Phosphor has takes its prefix; with a weight, Phosphor's icon of
/// that name wins.
pub fn icon_name(name: &str, weighted: bool) -> Option<String> {
    let icon = if weighted {
        hubio_icons::find_phosphor(name).or_else(|| hubio_icons::find(name))
    } else {
        hubio_icons::find(name)
    };
    icon.map(|i| i.full_name())
}

/// An unknown icon: those that fit its words.
fn unknown_icon(path: &str, name: Option<&str>) -> String {
    let Some(name) = name else {
        return format!("{path}.name: the name of an icon (icon_search finds one)");
    };
    let near: Vec<String> = hubio_icons::search(name, 8)
        .iter()
        .map(hubio_icons::Icon::full_name)
        .collect();
    if near.is_empty() {
        format!("{path}.name: no icon {name:?}; look for one with icon_search")
    } else {
        format!(
            "{path}.name: no icon {name:?}; closest: {}. Look for others with icon_search",
            near.join(", ")
        )
    }
}

fn children(
    w: &mut Walk<'_>,
    path: &str,
    obj: &Map<String, Value>,
    out: &mut Map<String, Value>,
    depth: usize,
    under: &[Rgba],
    required: bool,
) {
    match obj.get("children") {
        None if !required => {}
        Some(Value::Array(a)) if a.len() <= MAX_CHILDREN => {
            let kids: Vec<Value> = a
                .iter()
                .enumerate()
                .map(|(i, c)| node(w, &format!("{path}.children[{i}]"), c, depth + 1, under))
                .collect();
            out.insert("children".into(), Value::from(kids));
        }
        _ => w.faults.push(format!(
            "{path}.children: a list of {MAX_CHILDREN} bricks at most"
        )),
    }
}

/// Grand texte au sens du WCAG : 24 px, ou 20 px en gras.
fn large(size: f64, out: &Map<String, Value>) -> bool {
    let bold = matches!(
        out.get("weight").and_then(Value::as_str),
        Some("semibold" | "bold")
    );
    size >= 24.0 || (bold && size >= 20.0)
}

/// Taille et graisse d'un texte ; rend la taille (pour le contraste).
fn text_style(
    w: &mut Walk<'_>,
    path: &str,
    obj: &Map<String, Value>,
    out: &mut Map<String, Value>,
) -> f64 {
    let mut size = 15.0;
    if let Some(s) = obj.get("size") {
        match s.as_u64() {
            Some(n) if TEXT_SIZES.contains(&n) => {
                size = n as f64;
                out.insert("size".into(), Value::from(n));
            }
            _ => {
                let scale = TEXT_SIZES
                    .iter()
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                w.faults.push(match s.as_f64() {
                    Some(n) => format!(
                        "{path}.size: {n} is not on the type scale, use {} (the scale: {scale})",
                        nearest_text_size(n)
                    ),
                    None => format!("{path}.size: a number, one of {scale}"),
                })
            }
        }
    }
    word(
        w,
        path,
        obj,
        out,
        "weight",
        &["regular", "medium", "semibold", "bold"],
    );
    size
}

fn num(
    w: &mut Walk<'_>,
    path: &str,
    obj: &Map<String, Value>,
    out: &mut Map<String, Value>,
    k: &str,
    lo: f64,
    hi: f64,
) {
    if let Some(x) = obj.get(k) {
        match x.as_f64() {
            Some(n) if n.is_finite() && (lo..=hi).contains(&n) => {
                out.insert(k.into(), Value::from(n));
            }
            _ => w
                .faults
                .push(format!("{path}.{k}: a number from {lo} to {hi}")),
        }
    }
}

/// Un camembert : 1 à 4 parts (au-delà, les nuances se confondent), rien
/// de ce qui va avec un axe ; la légende se fait en textes à côté.
fn pie(w: &mut Walk<'_>, path: &str, obj: &Map<String, Value>) {
    let data: Vec<f64> = obj
        .get("data")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default();
    if data.is_empty()
        || data.len() > 4
        || data.iter().any(|x| *x < 0.0)
        || data.iter().sum::<f64>() <= 0.0
    {
        w.faults.push(format!(
            "{path}.data: a pie has 1 to 4 shares, none negative, not all 0 (group the small ones)"
        ));
    }
    for k in ["labels", "highlight", "min", "max", "values", "goal"] {
        if obj.contains_key(k) {
            w.faults.push(format!(
                "{path}.{k}: not on a pie; write its legend beside it with text bricks"
            ));
        }
    }
}

/// Deux nombres : `[vertical, horizontal]` ou `[x, y]`.
fn pair(
    w: &mut Walk<'_>,
    path: &str,
    obj: &Map<String, Value>,
    out: &mut Map<String, Value>,
    k: &str,
    lo: f64,
    hi: f64,
) {
    let two = obj.get(k).and_then(Value::as_array).and_then(|a| {
        let n: Option<Vec<f64>> = a
            .iter()
            .map(|x| {
                x.as_f64()
                    .filter(|f| f.is_finite() && (lo..=hi).contains(f))
            })
            .collect();
        n.filter(|n| n.len() == 2)
    });
    match two {
        Some(n) => {
            out.insert(k.into(), Value::from(n));
        }
        None => w
            .faults
            .push(format!("{path}.{k}: 2 numbers from {lo} to {hi}")),
    }
}

#[allow(clippy::too_many_arguments)]
fn int(
    w: &mut Walk<'_>,
    path: &str,
    obj: &Map<String, Value>,
    out: &mut Map<String, Value>,
    k: &str,
    lo: u64,
    hi: u64,
    required: bool,
) {
    match obj.get(k) {
        None if !required => {}
        Some(x) if x.as_u64().is_some_and(|n| (lo..=hi).contains(&n)) => {
            out.insert(k.into(), x.clone());
        }
        _ => w
            .faults
            .push(format!("{path}.{k}: a whole number from {lo} to {hi}")),
    }
}

fn word(
    w: &mut Walk<'_>,
    path: &str,
    obj: &Map<String, Value>,
    out: &mut Map<String, Value>,
    k: &str,
    allowed: &[&str],
) {
    if let Some(x) = obj.get(k) {
        match x.as_str() {
            Some(s) if allowed.contains(&s) => {
                out.insert(k.into(), Value::from(s));
            }
            _ => w
                .faults
                .push(format!("{path}.{k}: one of {}", allowed.join(", "))),
        }
    }
}

fn flag(
    w: &mut Walk<'_>,
    path: &str,
    obj: &Map<String, Value>,
    out: &mut Map<String, Value>,
    k: &str,
) {
    if let Some(x) = obj.get(k) {
        match x.as_bool() {
            Some(b) => {
                out.insert(k.into(), Value::from(b));
            }
            None => w.faults.push(format!("{path}.{k}: true or false")),
        }
    }
}

/// Une série de nombres (`nullable` : `null` permis, une place vide).
fn numbers(
    w: &mut Walk<'_>,
    path: &str,
    obj: &Map<String, Value>,
    out: &mut Map<String, Value>,
    k: &str,
    max: usize,
    nullable: bool,
) -> Option<usize> {
    let bad = |w: &mut Walk<'_>| {
        w.faults.push(format!(
            "{path}.{k}: required, a list of 1 to {max} numbers{}",
            if nullable { " (or null)" } else { "" }
        ))
    };
    let Some(a) = obj.get(k).and_then(Value::as_array) else {
        bad(w);
        return None;
    };
    if a.is_empty() || a.len() > max {
        bad(w);
        return None;
    }
    let ok = a
        .iter()
        .all(|x| x.as_f64().is_some_and(f64::is_finite) || (nullable && x.is_null()));
    if !ok {
        bad(w);
        return None;
    }
    out.insert(k.into(), Value::from(a.clone()));
    Some(a.len())
}

/// Les pas d'un tracé, dans un cadre de 0 à 1 (le coin en haut à gauche
/// est 0, 0) : `["M", x, y]`, `["L", x, y]`, `["Q", cx, cy, x, y]`,
/// `["C", c1x, c1y, c2x, c2y, x, y]`, `["Z"]`.
fn steps(w: &mut Walk<'_>, path: &str, obj: &Map<String, Value>, out: &mut Map<String, Value>) {
    let Some(a) = obj.get("d").and_then(Value::as_array) else {
        w.faults.push(format!(
            "{path}.d: required, a list of steps like [\"M\", 0, 1]"
        ));
        return;
    };
    if a.is_empty() || a.len() > MAX_STEPS {
        w.faults.push(format!("{path}.d: 1 to {MAX_STEPS} steps"));
        return;
    }
    if a[0]
        .as_array()
        .and_then(|s| s.first())
        .and_then(Value::as_str)
        != Some("M")
    {
        w.faults
            .push(format!("{path}.d[0]: a path starts with [\"M\", x, y]"));
        return;
    }
    let mut kept = Vec::new();
    for (i, s) in a.iter().enumerate() {
        let step = s.as_array().and_then(|s| {
            let (cmd, rest) = s.split_first()?;
            let cmd = cmd.as_str()?;
            let want = match cmd {
                "M" | "L" => 2,
                "Q" => 4,
                "C" => 6,
                "Z" => 0,
                _ => return None,
            };
            let nums: Option<Vec<f64>> = rest
                .iter()
                .map(|x| {
                    x.as_f64()
                        .filter(|f| f.is_finite() && (-0.5..=1.5).contains(f))
                })
                .collect();
            let nums = nums?;
            (nums.len() == want).then(|| {
                let mut v = vec![Value::from(cmd)];
                v.extend(nums.into_iter().map(Value::from));
                Value::from(v)
            })
        });
        match step {
            Some(v) => kept.push(v),
            None => w.faults.push(format!(
                "{path}.d[{i}]: [\"M\"|\"L\", x, y], [\"Q\", cx, cy, x, y], [\"C\", c1x, c1y, c2x, c2y, x, y] or [\"Z\"], numbers from -0.5 to 1.5"
            )),
        }
    }
    out.insert("d".into(), Value::from(kept));
}

/// Une couleur pleine : un jeton (`accent`) ou `#rgb`, `#rrggbb`,
/// `#rrggbbaa`. Rend la valeur normalisée et sa couleur.
fn color(w: &mut Walk<'_>, path: &str, v: &Value) -> Option<(Value, Rgba)> {
    let s = v.as_str().unwrap_or("");
    if let Some((name, rgba)) = TOKENS.iter().find(|(n, _)| *n == s) {
        let here = w.theme.and_then(|t| t.token(name)).unwrap_or(*rgba);
        return Some((Value::from(*name), here));
    }
    match hex(s) {
        Some(rgba) => Some((Value::from(s.to_ascii_lowercase()), rgba)),
        None => {
            w.faults.push(format!(
                "{path}: a color, \"#rrggbb\", \"#rrggbbaa\" or one of {}",
                TOKENS.iter().map(|t| t.0).collect::<Vec<_>>().join(", ")
            ));
            None
        }
    }
}

/// Un remplissage : une couleur, ou `{"linear": [2 à 4 couleurs], "angle":
/// 0 à 360}`. Rend aussi ses couleurs (pour le contraste).
fn fill(w: &mut Walk<'_>, path: &str, v: &Value) -> Option<(Value, Vec<Rgba>)> {
    if let Some(o) = v.as_object() {
        let stops = o.get("linear").and_then(Value::as_array);
        let unknown = o.keys().any(|k| k != "linear" && k != "angle");
        let Some(stops) = stops.filter(|s| (2..=4).contains(&s.len()) && !unknown) else {
            w.faults.push(format!(
                "{path}: a color, or {{\"linear\": [2 to 4 colors], \"angle\": 0 to 360}}"
            ));
            return None;
        };
        let mut values = Vec::new();
        let mut rgbas = Vec::new();
        for (i, s) in stops.iter().enumerate() {
            let (v, c) = color(w, &format!("{path}.linear[{i}]"), s)?;
            values.push(v);
            rgbas.push(c);
        }
        let mut g = Map::new();
        g.insert("linear".into(), Value::from(values));
        if let Some(a) = o.get("angle") {
            match a.as_f64() {
                Some(f) if f.is_finite() && (0.0..=360.0).contains(&f) => {
                    g.insert("angle".into(), Value::from(f));
                }
                _ => {
                    w.faults
                        .push(format!("{path}.angle: a number from 0 to 360"));
                    return None;
                }
            }
        }
        return Some((Value::Object(g), rgbas));
    }
    color(w, path, v).map(|(v, c)| (v, vec![c]))
}

fn paint(
    w: &mut Walk<'_>,
    path: &str,
    obj: &Map<String, Value>,
    out: &mut Map<String, Value>,
    k: &str,
) {
    if let Some(x) = obj.get(k)
        && let Some((v, _)) = fill(w, &format!("{path}.{k}"), x)
    {
        out.insert(k.into(), v);
    }
}

/// La couleur d'un texte ou d'une icône, avec le contraste demandé sur
/// chaque fond possible.
fn ink(
    w: &mut Walk<'_>,
    path: &str,
    obj: &Map<String, Value>,
    out: &mut Map<String, Value>,
    k: &str,
    under: &[Rgba],
    need: f64,
) {
    let (value, mut c) = match obj.get(k) {
        None => (
            None,
            w.theme.and_then(|t| t.token("text")).unwrap_or(TOKENS[0].1),
        ),
        Some(x) => match color(w, &format!("{path}.{k}"), x) {
            Some((v, c)) => (Some(v), c),
            None => return,
        },
    };
    if let Some(v) = value {
        out.insert(k.into(), v);
    }
    // L'opacité de la brique et de ses parents pâlit l'encre.
    c[3] *= w.alpha;
    // Sur un dégradé, les couleurs du milieu comptent aussi : l'encre doit
    // être plus claire que tous les arrêts, ou plus sombre que tous.
    if under.len() > 1 {
        let gap = |bg: &Rgba| luminance(rgb(over(c, &[*bg]))) - luminance(rgb(*bg));
        let lighter = under.iter().any(|bg| gap(bg) > 1e-3);
        let darker = under.iter().any(|bg| gap(bg) < -1e-3);
        if lighter && darker {
            w.faults.push(format!(
                "{path}.{k}: on this gradient the {k} is lighter than one end and darker than the other, so it disappears in the middle (choose a {k} lighter or darker than every color)"
            ));
            return;
        }
    }
    for bg in under {
        let ratio = contrast(rgb(over(c, &[*bg])), rgb(*bg));
        if ratio + 1e-9 < need {
            w.faults.push(format!(
                "{path}.{k}: contrast {ratio:.1}:1 on {}, needs {need}:1 (choose a lighter or darker {k}, or another background)",
                css(*bg)
            ));
            break;
        }
    }
}

/// `c` posée sur le premier fond de `under` (un alpha mélange).
fn over(c: Rgba, under: &[Rgba]) -> Rgba {
    let base = under.first().copied().unwrap_or(PANEL);
    let a = c[3];
    [
        c[0] * a + base[0] * (1.0 - a),
        c[1] * a + base[1] * (1.0 - a),
        c[2] * a + base[2] * (1.0 - a),
        1.0,
    ]
}

fn hex(s: &str) -> Option<Rgba> {
    let h = s.strip_prefix('#')?;
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(f64::from);
    match h.len() {
        3 => {
            let d = |i: usize| {
                u8::from_str_radix(&h[i..=i].repeat(2), 16)
                    .ok()
                    .map(f64::from)
            };
            Some([d(0)?, d(1)?, d(2)?, 1.0])
        }
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 1.0]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)? / 255.0]),
        _ => None,
    }
}

fn rgb(c: Rgba) -> [f64; 3] {
    [c[0], c[1], c[2]]
}

fn css(c: Rgba) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        c[0].round() as u8,
        c[1].round() as u8,
        c[2].round() as u8
    )
}

fn luminance(c: [f64; 3]) -> f64 {
    let lin = |v: f64| {
        let v = v / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// Le rapport de contraste WCAG entre deux couleurs.
fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Un texte d'une ligne (les espaces regroupés), sans caractère de contrôle
/// ni de sens d'écriture, borné.
fn line(text: &str) -> Result<String, String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().any(|c| {
        c.is_control()
            || matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
    }) {
        return Err("no control or direction character".into());
    }
    let n = text.chars().count();
    if n == 0 || n > MAX_TEXT {
        return Err(format!("1 to {MAX_TEXT} characters"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ok(v: Value) -> Value {
        parse_view("view", &v, None).unwrap_or_else(|e| panic!("{e:#?}"))
    }
    fn faults(v: Value) -> Vec<String> {
        parse_view("view", &v, None).unwrap_err()
    }

    #[test]
    fn a_rich_view() {
        let v = ok(json!({
            "type": "stack", "dir": "v", "gap": 8, "padding": 16,
            "background": {"linear": ["#3b1d6e", "#1b1440"], "angle": 160},
            "children": [
                {"type": "text", "text": "  Office   move ", "size": 13, "color": "muted"},
                {"type": "stack", "dir": "h", "align": "center", "children": [
                    {"type": "text", "text": "21 days", "size": 34, "weight": "bold"},
                    {"type": "spacer", "grow": 1},
                    {"type": "icon", "name": "package", "size": 28, "color": "accent"}
                ]},
                {"type": "dots", "data": [1, 1, 0.5, 0, null], "columns": 7, "color": "accent", "today": 2},
                {"type": "chart", "kind": "bars", "data": [3, 5, 2], "labels": ["Jul", "Aug", "Sep"], "highlight": -1},
                {"type": "ring", "value": 0.4, "size": 64, "children": [{"type": "text", "text": 3, "size": 20}]},
                {"type": "path", "d": [["M", 0, 1], ["Q", 0.5, 0, 1, 1], ["Z"]], "fill": "warn"},
                {"type": "time", "at": 1734281400000u64, "style": "countdown", "size": 20}
            ]
        }));
        assert_eq!(v["children"][0]["text"], "Office move");
        assert_eq!(v["children"][3]["highlight"], 2);
        assert_eq!(v["children"][4]["children"][0]["text"], "3");
    }

    #[test]
    fn a_free_drawing() {
        let v = ok(json!({"type": "drawing", "size": 120, "svg":
            "<svg viewBox='0 0 60 80'><rect width='60' height='80' rx='8' fill='accent'/></svg>"}));
        assert_eq!(v["box"], json!([60.0, 80.0]));
        assert_eq!(ok(v.clone()), v);
        let bad = |b: Value| faults(b).join("\n");
        assert!(bad(json!({"type": "drawing"})).contains("view.svg: the shapes"));
        assert!(
            bad(json!({"type": "drawing", "svg": "<circle r='9' fill='pink'/>"}))
                .contains("#rrggbb")
        );
        assert!(
            bad(json!({"type": "drawing", "svg": "<circle r='9' fill='bg'/>"}))
                .contains("shows on this ground")
        );
        assert!(
            bad(json!({"type": "drawing", "box": [10, 900], "svg": "<circle r='9'/>"}))
                .contains("ten times")
        );
        for size in ["0 0 2400 1600", "0 0 1 1"] {
            let svg = format!("<svg viewBox='{size}'><circle r='9'/></svg>");
            assert!(bad(json!({"type": "drawing", "svg": svg})).contains("4 to 2000"));
        }
        let board = json!({"type": "drawing", "svg": "<pixels text='888888888888' off='track' fill='accent'/>"});
        assert!(bad(json!({"type": "stack", "children": vec![board; 9]})).contains("once drawn"));
    }

    #[test]
    fn icons_of_both_sets() {
        let v = ok(json!({"type": "stack", "children": [
            {"type": "icon", "name": "flame"},
            {"type": "icon", "name": "ph:guitar", "weight": "duotone", "fill": "accent"},
            {"type": "icon", "name": "piano-keys"},
            {"type": "icon", "name": "heart", "weight": "fill"},
        ]}));
        let names: Vec<_> = (0..4).map(|i| &v["children"][i]["name"]).collect();
        assert_eq!(names, ["flame", "ph:guitar", "ph:piano-keys", "ph:heart"]);
        assert_eq!(v["children"][1]["weight"], "duotone");
        let f = faults(json!({"type": "stack", "children": [
            {"type": "icon", "name": "guitars"},
            {"type": "icon", "name": "ph:heart", "weight": "huge"},
            {"type": "icon", "name": "badge-check", "weight": "fill"},
        ]}))
        .join("\n");
        assert!(f.contains("closest: ") && f.contains("ph:guitar"), "{f}");
        assert!(f.contains("children[1].weight"), "{f}");
        assert!(
            f.contains("children[2].weight: badge-check is a Lucide"),
            "{f}"
        );
    }

    #[test]
    fn errors_are_precise() {
        let f = faults(json!({"type": "stack", "children": [
            {"type": "div"},
            {"type": "text", "text": "x", "size": 14, "onclick": "alert(1)"},
            {"type": "icon", "name": "no-such-icon"},
            {"type": "shape", "fill": "red"},
        ]}));
        let all = f.join("\n");
        assert!(all.contains("view.children[0].type"), "{all}");
        assert!(all.contains("view.children[1].size"), "{all}");
        assert!(all.contains("view.children[1].onclick: unknown"), "{all}");
        assert!(all.contains("view.children[2].name"), "{all}");
        assert!(all.contains("view.children[3].fill"), "{all}");
        assert!(
            faults(json!({"type": "text"}))
                .join("")
                .contains("text: required")
        );
        assert!(
            faults(json!({"type": "text", "text": "a\u{202E}b"}))
                .join("")
                .contains("direction")
        );
        assert!(
            faults(json!({"type": "path", "d": [["M", 0, 9]]}))
                .join("")
                .contains("d[0]")
        );
        assert!(
            faults(json!({"type": "chart", "data": [1, 2], "labels": ["a"]}))
                .join("")
                .contains("labels")
        );
        assert!(
            faults(json!({"type": "dots", "data": [2]}))
                .join("")
                .contains("0 to 1")
        );
        let f = faults(json!({"type": "chart", "data": [1e300], "min": 5, "max": 1}));
        assert!(f.join("").contains("greater than min"), "{f:?}");
        assert!(f.join("").contains("1e12"), "{f:?}");
        assert!(
            faults(json!({"type": "path", "d": [["L", 0, 1]]}))
                .join("")
                .contains("starts with")
        );
        assert!(
            faults(json!({"type": "time", "at": u64::MAX}))
                .join("")
                .contains(".at")
        );
        // Beaucoup de fautes : bornées.
        let bad: Vec<Value> = (0..40)
            .map(|_| json!({"type": "icon", "name": "nope"}))
            .collect();
        let f = faults(json!({"type": "stack", "children": bad}));
        assert!(
            f.len() <= MAX_FAULTS + 1 && f.last().unwrap().contains("more"),
            "{f:?}"
        );
    }

    #[test]
    fn contrast() {
        // Du texte sombre sur le fond sombre du bloc : refusé.
        let f = faults(json!({"type": "text", "text": "x", "color": "#222222"}));
        assert!(f[0].contains("contrast"), "{f:?}");
        // Blanc sur jaune vif : refusé ; encre sombre sur jaune : permis.
        let yellow = |c: &str| json!({"type": "stack", "background": "#f5d90a", "children": [{"type": "text", "text": "Gate B12", "size": 34, "color": c}]});
        assert!(parse_view("view", &yellow("white"), None).is_err());
        ok(yellow("on-light"));
        // Un dégradé : chaque couleur compte.
        let f = faults(
            json!({"type": "stack", "background": {"linear": ["#000000", "#ffffff"]},
                               "children": [{"type": "text", "text": "x", "color": "white"}]}),
        );
        assert!(f[0].contains("contrast"), "{f:?}");
        // Gris moyen sur noir → blanc : assez sur chaque bout, perdu au milieu.
        let f = faults(
            json!({"type": "stack", "background": {"linear": ["#000000", "#ffffff"]},
                               "children": [{"type": "text", "text": "x", "color": "#767676"}]}),
        );
        assert!(f[0].contains("middle"), "{f:?}");
        // Un fond translucide sur un dégradé : chaque arrêt compte encore.
        let f = faults(
            json!({"type": "stack", "background": {"linear": ["#000000", "#ffffff"]},
                   "children": [{"type": "stack", "background": "clear",
                                 "children": [{"type": "text", "text": "x", "color": "white"}]}]}),
        );
        assert!(f[0].contains("contrast"), "{f:?}");
        // L'opacité pâlit l'encre.
        let f = faults(json!({"type": "stack", "opacity": 0.1,
                              "children": [{"type": "text", "text": "x"}]}));
        assert!(f[0].contains("contrast"), "{f:?}");
        // Grand texte : 24 px, ou 20 px en gras.
        assert!(large(24.0, &Map::new()));
        assert!(!large(20.0, &Map::new()));
    }

    /// Chaque thème se lit : texte et texte discret partout (même sur une
    /// surface), accents et états en grand ou en forme.
    #[test]
    fn themes_are_readable() {
        assert!(THEMES.len() >= 12);
        for t in THEMES.iter() {
            assert_eq!(t.stops().len(), t.background.len(), "{}", t.name);
            for (name, _) in TOKENS {
                if [
                    "faint",
                    "on-light",
                    "white",
                    "black",
                    "clear",
                    "surface-strong",
                ]
                .contains(name)
                {
                    continue;
                }
                assert!(t.token(name).is_some(), "{}: {name}", t.name);
            }
            let view = |ground: Value, color: &str, size: u32| {
                json!({"type": "stack", "background": ground, "children": [
                    {"type": "text", "text": "x", "size": size, "color": color}]})
            };
            for color in ["text", "muted"] {
                parse_view("v", &view(json!("surface"), color, 13), Some(t))
                    .unwrap_or_else(|f| panic!("{}: {f:?}", t.name));
            }
            for color in ["accent", "accent-2", "ok", "warn", "danger"] {
                parse_view("v", &view(json!("clear"), color, 13), Some(t))
                    .unwrap_or_else(|f| panic!("{}: {f:?}", t.name));
                parse_view("v", &view(json!("surface"), color, 24), Some(t))
                    .unwrap_or_else(|f| panic!("{}: {f:?}", t.name));
            }
        }
        // Le même texte blanc : lisible sur un thème sombre, refusé sur un clair.
        let white = json!({"type": "text", "text": "x", "color": "white"});
        assert!(parse_view("v", &white, theme("ocean").ok()).is_ok());
        assert!(parse_view("v", &white, theme("taxi").ok()).is_err());
        assert!(theme("beige").unwrap_err().contains("ocean"));
    }

    #[test]
    fn a_pie_has_a_few_shares_and_a_goal_stays_on_the_axis() {
        let chart = |v: Value| {
            let mut c = json!({"type": "chart"});
            for (k, x) in v.as_object().unwrap() {
                c[k] = x.clone();
            }
            c
        };
        ok(chart(json!({"kind": "pie", "data": [122, 68, 55]})));
        for bad in [
            json!({"kind": "pie", "data": [0, 0]}),
            json!({"kind": "pie", "data": [3, -1]}),
            json!({"kind": "pie", "data": [1, 1, 1, 1, 1]}),
            json!({"kind": "pie", "data": [1, 2], "labels": ["a", "b"]}),
            json!({"data": [10, 20], "max": 50, "goal": 100}),
        ] {
            assert_eq!(faults(chart(bad.clone())).len(), 1, "{bad}");
        }
        ok(chart(json!({"data": [10, 20], "goal": 100})));
    }

    #[test]
    fn art_layers_and_steps() {
        ok(json!({"type": "stack", "dir": "z", "children": [
            {"type": "art", "name": "moon", "value": 0.3, "size": 140, "place": "right", "offset": [20, -10]},
            {"type": "stack", "padding": [4, 10], "radius": "full", "background": "surface",
             "children": [{"type": "text", "text": "Tonight", "size": 13, "font": "rounded"}]},
            {"type": "bar", "value": 0.5, "steps": 8},
            {"type": "icon", "name": "heart", "size": 30, "fill": "accent"},
            {"type": "chart", "data": [1, 2, 3], "goal": 2}
        ]}));
        let f = faults(json!({"type": "stack", "children": [
            {"type": "art", "name": "dragon"},
            {"type": "art", "name": "sun", "value": 0.5},
            {"type": "text", "text": "x", "offset": [1]},
        ]}))
        .join("\n");
        assert!(f.contains("no art \"dragon\"; one of ball"), "{f}");
        assert!(f.contains("sun shows no level"), "{f}");
        assert!(f.contains("offset: 2 numbers"), "{f}");
    }

    #[test]
    fn bounds() {
        let mut v = json!({"type": "text", "text": "x"});
        for _ in 0..MAX_DEPTH {
            v = json!({"type": "stack", "children": [v]});
        }
        assert!(faults(v).join("").contains("deeper"));
        let many: Vec<Value> = (0..40).map(|_| json!({"type": "spacer"})).collect();
        let rows: Vec<Value> = (0..7)
            .map(|_| json!({"type": "stack", "children": many.clone()}))
            .collect();
        assert!(
            faults(json!({"type": "stack", "children": rows}))
                .join("")
                .contains("bricks")
        );
    }
}
