//! The free drawings of a widget (`drawing` brick, docs/widgets.md): SVG
//! written by an agent or an app, read here element by element. Only shapes
//! and paint pass: no script, no style sheet, no link, no text, no image, no
//! reference outside the drawing. What comes out is written again from what
//! was understood, never copied.
//!
//! On top of SVG's shapes, a few helpers draw what is hard to get right by
//! hand (an arc, a wave, a moon at its phase, a stamp's edge…). They become
//! plain shapes, so the interface only knows SVG.

use std::collections::BTreeSet;
use std::f64::consts::TAU;
use std::fmt::Write as _;

use roxmltree::{Document, Node};

/// A drawing at most (bytes), as written and once its helpers are drawn: what
/// was drawn is read again each time Hubio starts, under the same limit.
pub const MAX_BYTES: usize = 24 * 1024;
/// Shapes in a drawing once drawn, copies included, at most.
const MAX_SHAPES: usize = 800;
/// Nodes read, copies, comments and spaces included, at most.
const MAX_VISITS: usize = 10_000;
const MAX_DEPTH: usize = 12;
/// A number in a drawing stays under this.
const MAX_NUMBER: f64 = 10_000.0;

/// What a color of the drawing becomes: what to write, or nothing if the
/// name is not a color (the caller keeps the fault).
pub type Paint<'a> = dyn FnMut(&str) -> Option<String> + 'a;

/// A drawing that was read.
#[derive(Debug, PartialEq)]
pub struct Drawing {
    /// The inside of the `<svg>`. Colors keep their token names.
    pub svg: String,
    /// The box the source's own `<svg viewBox>` gave, if any.
    pub size: Option<[f64; 2]>,
}

/// The shapes of SVG, with the attributes of their geometry.
const SHAPES: &[(&str, &[&str])] = &[
    ("g", &[]),
    ("defs", &[]),
    ("path", &["d"]),
    ("circle", &["cx", "cy", "r"]),
    ("ellipse", &["cx", "cy", "rx", "ry"]),
    ("rect", &["x", "y", "width", "height", "rx", "ry"]),
    ("line", &["x1", "y1", "x2", "y2"]),
    ("polyline", &["points"]),
    ("polygon", &["points"]),
    ("clipPath", &["id"]),
    (
        "linearGradient",
        &["id", "x1", "y1", "x2", "y2", "gradientUnits"],
    ),
    ("radialGradient", &["id", "cx", "cy", "r", "gradientUnits"]),
    ("stop", &["offset", "stop-color", "stop-opacity"]),
];

/// The helpers, with their own attributes.
const HELPERS: &[(&str, &[&str])] = &[
    ("smooth", &["points", "closed"]),
    ("arc", &["cx", "cy", "r", "from", "to", "wedge"]),
    ("burst", &["cx", "cy", "r", "inner", "n", "turn"]),
    ("wave", &["x", "y", "width", "height", "level", "amp", "n"]),
    ("moon", &["cx", "cy", "r", "phase", "shade"]),
    ("stamp", &["x", "y", "width", "height", "pitch"]),
    ("torn", &["x", "y", "width", "height", "n", "depth"]),
    ("pixels", &["x", "y", "cell", "text", "off", "dots"]),
    (
        "repeat",
        &["n", "dx", "dy", "columns", "turn", "cx", "cy", "on", "off"],
    ),
];

const PAINT: &[&str] = &[
    "fill",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-dasharray",
    "stroke-dashoffset",
    "opacity",
    "fill-opacity",
    "stroke-opacity",
    "fill-rule",
    "clip-rule",
    "transform",
    "clip-path",
];

/// Reads a drawing: the inside of an `<svg>`, or the whole of it. `Err`:
/// every fault found, each with where it is.
///
/// What comes out reads again as itself: a card is checked anew at each start.
pub fn read(source: &str, paint: &mut Paint<'_>) -> Result<Drawing, Vec<String>> {
    let first = read_once(source, paint)?;
    let again = read_once(&first.svg, paint)?;
    Ok(Drawing {
        svg: again.svg,
        size: first.size,
    })
}

fn read_once(source: &str, paint: &mut Paint<'_>) -> Result<Drawing, Vec<String>> {
    let mut source = source.trim();
    // The line many models start with.
    if source.starts_with("<?xml")
        && let Some((_, rest)) = source.split_once("?>")
    {
        source = rest.trim_start();
    }
    if source.len() > MAX_BYTES {
        return Err(vec![format!(
            "{} bytes, {MAX_BYTES} at most; fewer shapes, or a helper (repeat, smooth, wave)",
            source.len()
        )]);
    }
    let whole = format!("<drawing>{source}</drawing>");
    // No DTD: roxmltree refuses it by default, so no entity can grow.
    let doc = Document::parse(&whole).map_err(|e| {
        vec![format!(
            "not well-formed SVG ({e}); close every element, quote every value"
        )]
    })?;
    let mut r = Reader {
        out: String::new(),
        faults: Vec::new(),
        shapes: 0,
        visits: 0,
        ids: doc
            .descendants()
            .filter(|n| {
                matches!(
                    n.tag_name().name(),
                    "clipPath" | "linearGradient" | "radialGradient"
                )
            })
            .filter_map(|n| n.attribute("id"))
            .map(str::to_owned)
            .collect(),
        paint,
    };
    let mut root = doc.root_element();
    let mut size = None;
    let kids: Vec<_> = root.children().filter(Node::is_element).collect();
    if let [svg] = kids[..]
        && svg.tag_name().name() == "svg"
    {
        root = svg;
        size = svg
            .attribute("viewBox")
            .and_then(|v| match numbers(v)?[..] {
                [x, y, w, h] if x == 0.0 && y == 0.0 && w > 0.0 && h > 0.0 => Some([w, h]),
                _ => None,
            });
        if svg.attribute("viewBox").is_some() && size.is_none() {
            r.faults.push("viewBox: \"0 0 width height\"".into());
        }
    }
    r.children(root, 1);
    if r.out.is_empty() && r.faults.is_empty() {
        r.faults.push("no shape in it".into());
    }
    if r.out.len() > MAX_BYTES {
        r.faults.push(format!(
            "{} bytes once drawn, {MAX_BYTES} at most; fewer copies or shapes",
            r.out.len()
        ));
    }
    if r.faults.is_empty() {
        Ok(Drawing { svg: r.out, size })
    } else {
        Err(r.faults)
    }
}

struct Reader<'a, 'p> {
    out: String,
    faults: Vec<String>,
    shapes: usize,
    visits: usize,
    ids: BTreeSet<String>,
    paint: &'a mut Paint<'p>,
}

/// `stroke-width` for `strokeWidth`: JSX is what models read most.
fn dashed(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// At most two decimals: enough on a drawing, and short.
fn n(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    if r == 0.0 { "0".into() } else { format!("{r}") }
}

fn number(s: &str) -> Option<f64> {
    let s = s.trim();
    let x: f64 = s.strip_suffix("px").unwrap_or(s).parse().ok()?;
    (x.is_finite() && x.abs() <= MAX_NUMBER).then_some(x)
}

/// Numbers separated by spaces or commas.
fn numbers(s: &str) -> Option<Vec<f64>> {
    s.split([' ', ',', '\n', '\t', '\r'])
        .filter(|p| !p.is_empty())
        .map(number)
        .collect()
}

fn points(s: &str) -> Option<Vec<(f64, f64)>> {
    let v = numbers(s)?;
    (v.len() >= 4 && v.len() % 2 == 0).then(|| v.chunks(2).map(|p| (p[0], p[1])).collect())
}

/// A path's `d`, read command by command and written again.
fn path_data(d: &str) -> Result<String, String> {
    let bytes = d.as_bytes();
    let mut i = 0;
    let mut out = String::new();
    let mut command = None;
    let skip = |i: &mut usize| {
        while bytes
            .get(*i)
            .is_some_and(|b| b.is_ascii_whitespace() || *b == b',')
        {
            *i += 1;
        }
    };
    loop {
        skip(&mut i);
        let Some(&b) = bytes.get(i) else { break };
        if b.is_ascii_alphabetic() {
            command = Some(b);
            i += 1;
        } else if command.is_none_or(|c| c.eq_ignore_ascii_case(&b'z')) {
            return Err("a number with no command before it".into());
        } else if command == Some(b'M') {
            // More points after a move are lines.
            command = Some(b'L');
        } else if command == Some(b'm') {
            command = Some(b'l');
        }
        let c = command.unwrap_or(b'M');
        let count = match c.to_ascii_uppercase() {
            b'M' | b'L' | b'T' => 2,
            b'H' | b'V' => 1,
            b'C' => 6,
            b'S' | b'Q' => 4,
            b'A' => 7,
            b'Z' => 0,
            _ => return Err(format!("no command {:?}", c as char)),
        };
        if out.is_empty() && !c.eq_ignore_ascii_case(&b'm') {
            return Err("a path starts with M".into());
        }
        out.push(c as char);
        for k in 0..count {
            skip(&mut i);
            let start = i;
            // The two flags of an arc may be glued to what follows (`01.5`).
            if c.eq_ignore_ascii_case(&b'a') && (k == 3 || k == 4) {
                match bytes.get(i) {
                    Some(b'0' | b'1') => i += 1,
                    _ => return Err("an arc is rx ry turn large(0/1) sweep(0/1) x y".into()),
                }
            } else {
                if matches!(bytes.get(i), Some(b'+' | b'-')) {
                    i += 1;
                }
                let mut dot = false;
                while let Some(&b) = bytes.get(i) {
                    match b {
                        b'0'..=b'9' => i += 1,
                        b'.' if !dot => {
                            dot = true;
                            i += 1;
                        }
                        b'e' | b'E' if i > start => {
                            i += 1;
                            if matches!(bytes.get(i), Some(b'+' | b'-')) {
                                i += 1;
                            }
                        }
                        _ => break,
                    }
                }
            }
            let x = number(&d[start..i])
                .ok_or_else(|| format!("{} takes {count} numbers", c as char))?;
            if k > 0 {
                out.push(' ');
            }
            out.push_str(&n(x));
        }
    }
    if out.is_empty() {
        return Err("empty".into());
    }
    Ok(out)
}

/// `rotate(45 50 50) translate(3, 4)`.
fn transform(s: &str) -> Option<String> {
    let mut out = String::new();
    for part in s.split(')').map(str::trim).filter(|p| !p.is_empty()) {
        let (name, args) = part.trim_start_matches(',').split_once('(')?;
        let name = name.trim();
        let args = numbers(args)?;
        let fits = match name {
            "translate" | "scale" => matches!(args.len(), 1 | 2),
            "rotate" => matches!(args.len(), 1 | 3),
            "skewX" | "skewY" => args.len() == 1,
            "matrix" => args.len() == 6,
            _ => false,
        };
        if !fits {
            return None;
        }
        // Three decimals: a scale of 0.005 counts.
        let args: Vec<String> = args
            .iter()
            .map(|x| format!("{}", (x * 1000.0).round() / 1000.0))
            .collect();
        let _ = write!(
            out,
            "{}{name}({})",
            if out.is_empty() { "" } else { " " },
            args.join(" ")
        );
    }
    (!out.is_empty()).then_some(out)
}

/// `url(#sky)`: the id, when it is one of the drawing.
fn local(s: &str) -> Option<&str> {
    s.strip_prefix("url(")?
        .strip_suffix(')')?
        .trim_matches(['\'', '"'])
        .strip_prefix('#')
}

fn is_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

impl Reader<'_, '_> {
    fn children(&mut self, node: Node<'_, '_>, depth: usize) {
        for child in node.children() {
            self.visits += 1;
            if self.visits > MAX_VISITS || self.out.len() > MAX_BYTES {
                self.faults.push(format!(
                    "too much once drawn ({MAX_BYTES} bytes at most, copies included); fewer copies or shapes"
                ));
                return;
            }
            if child.is_element() {
                self.element(child, depth);
            } else if child.is_text() && !child.text().unwrap_or("").trim().is_empty() {
                self.faults.push(
                    "text between elements: a drawing has shapes only (words are text bricks, or the pixels helper)".into(),
                );
            }
            if self.shapes > MAX_SHAPES || self.faults.len() > 20 {
                return;
            }
        }
    }

    fn element(&mut self, node: Node<'_, '_>, depth: usize) {
        let name = node.tag_name().name();
        if matches!(name, "title" | "desc" | "metadata") {
            return;
        }
        self.shapes += 1;
        if self.shapes > MAX_SHAPES {
            self.faults
                .push(format!("more than {MAX_SHAPES} shapes, copies included"));
            return;
        }
        if depth > MAX_DEPTH {
            self.faults
                .push(format!("<{name}>: deeper than {MAX_DEPTH} levels"));
            return;
        }
        let known = |list: &[(&str, &'static [&'static str])]| {
            list.iter().find(|(k, _)| *k == name).map(|(_, a)| *a)
        };
        if let Some(own) = known(SHAPES) {
            let attributes = self.attributes(node, name, own);
            let _ = write!(self.out, "<{name}{attributes}");
            if node.has_children() {
                self.out.push('>');
                self.children(node, depth + 1);
                let _ = write!(self.out, "</{name}>");
            } else {
                self.out.push_str("/>");
            }
        } else if let Some(own) = known(HELPERS) {
            let paint = self.attributes(node, name, &[]);
            for a in node.attributes() {
                let a = a.name();
                if !own.contains(&a) && !PAINT.contains(&dashed(a).as_str()) && a != "style" {
                    self.faults.push(format!(
                        "<{name}> {a}: unknown; it takes {}",
                        own.join(", ")
                    ));
                }
            }
            self.helper(node, name, &paint, depth);
        } else {
            let names: Vec<&str> = SHAPES.iter().chain(HELPERS).map(|(k, _)| *k).collect();
            self.faults.push(format!(
                "<{name}>: not allowed; one of {}",
                names.join(", ")
            ));
        }
    }

    /// The attributes to write, checked one by one. A helper's own are left
    /// to it (`own` is empty then, and they are not reported here).
    fn attributes(&mut self, node: Node<'_, '_>, name: &str, own: &[&str]) -> String {
        let helper = HELPERS.iter().any(|(k, _)| *k == name);
        let mut all: Vec<(String, String)> = Vec::new();
        for a in node.attributes() {
            if a.name() == "style" {
                for one in a.value().split(';') {
                    if let Some((k, v)) = one.split_once(':') {
                        all.push((k.trim().to_owned(), v.trim().to_owned()));
                    }
                }
            } else {
                all.push((a.name().to_owned(), a.value().trim().to_owned()));
            }
        }
        let mut out = String::new();
        let mut seen = BTreeSet::new();
        for (key, value) in all {
            let key = if own.contains(&key.as_str()) {
                key
            } else {
                dashed(&key)
            };
            if !own.contains(&key.as_str()) && !PAINT.contains(&key.as_str()) {
                if !helper {
                    self.faults.push(format!("<{name}> {key}: not allowed"));
                }
                continue;
            }
            if !seen.insert(key.clone()) {
                continue;
            }
            match self.value(&key, &value) {
                Ok(v) => {
                    let _ = write!(out, " {key}=\"{v}\"");
                }
                Err(why) => self.faults.push(format!("<{name}> {key}={value:?}: {why}")),
            }
        }
        out
    }

    fn value(&mut self, key: &str, v: &str) -> Result<String, String> {
        let one_of = |all: &[&str]| {
            if all.contains(&v) {
                Ok(v.to_owned())
            } else {
                Err(format!("one of {}", all.join(", ")))
            }
        };
        match key {
            "d" => path_data(v),
            "points" => points(v)
                .map(|p| {
                    p.iter()
                        .map(|(x, y)| format!("{},{}", n(*x), n(*y)))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .ok_or_else(|| "pairs of numbers, two points at least".into()),
            "transform" => transform(v).ok_or_else(|| {
                "translate, rotate, scale, skewX, skewY or matrix, with numbers".into()
            }),
            "fill" | "stroke" if local(v).is_some() => self.reference(v),
            "clip-path" => self.reference(v),
            "fill" | "stroke" | "stop-color" => self.color(v),
            "id" if is_id(v) => Ok(v.to_owned()),
            "id" => Err("letters, digits, - and _".into()),
            "stroke-linecap" => one_of(&["round", "butt", "square"]),
            "stroke-linejoin" => one_of(&["round", "miter", "bevel"]),
            "fill-rule" | "clip-rule" => one_of(&["nonzero", "evenodd"]),
            "gradientUnits" => one_of(&["userSpaceOnUse", "objectBoundingBox"]),
            "stroke-dasharray" => match numbers(v) {
                Some(a) if a.len() <= 8 && a.iter().all(|x| *x >= 0.0) => {
                    Ok(a.iter().map(|x| n(*x)).collect::<Vec<_>>().join(" "))
                }
                _ if v == "none" => Ok("none".into()),
                _ => Err("up to 8 numbers".into()),
            },
            "r" | "rx" | "ry" | "width" | "height" | "stroke-width" => match number(v) {
                Some(x) if x >= 0.0 => Ok(n(x)),
                _ => {
                    Err("a number, 0 or more, in the coordinates of the box (no percentage)".into())
                }
            },
            // A share: 0 to 1, or a percentage.
            "offset" | "opacity" | "fill-opacity" | "stroke-opacity" | "stop-opacity" => v
                .strip_suffix('%')
                .map_or_else(|| number(v), |p| number(p).map(|x| x / 100.0))
                .filter(|x| (0.0..=1.0).contains(x))
                .map(n)
                .ok_or_else(|| "a number from 0 to 1".into()),
            _ => number(v)
                .map(n)
                .ok_or_else(|| "a number, in the coordinates of the box (no percentage)".into()),
        }
    }

    fn reference(&self, v: &str) -> Result<String, String> {
        match local(v) {
            Some(id) if is_id(id) && self.ids.contains(id) => Ok(format!("url(#{id})")),
            _ if v == "none" => Ok("none".into()),
            _ => Err("url(#id) of something in this drawing".into()),
        }
    }

    fn color(&mut self, v: &str) -> Result<String, String> {
        match v {
            "none" | "transparent" => return Ok("none".into()),
            "currentColor" => return Ok("text".into()),
            _ => {}
        }
        // `rgb(240, 80, 30)` is written as `#f0501e`.
        let hex = v
            .strip_prefix("rgb(")
            .and_then(|r| r.strip_suffix(')'))
            .and_then(numbers)
            .filter(|c| c.len() == 3 && c.iter().all(|x| (0.0..=255.0).contains(x)))
            .map(|c| format!("#{:02x}{:02x}{:02x}", c[0] as u8, c[1] as u8, c[2] as u8));
        (self.paint)(hex.as_deref().unwrap_or(v))
            .ok_or_else(|| "#rrggbb, none, or a name of the theme (text, muted, accent, accent-2, surface, track, white, black)".into())
    }

    /// A number of a helper, within bounds.
    fn arg(&mut self, node: Node<'_, '_>, key: &str, default: f64, min: f64, max: f64) -> f64 {
        let Some(v) = node.attribute(key) else {
            return default;
        };
        match number(v) {
            Some(x) if (min..=max).contains(&x) => x,
            _ => {
                self.faults.push(format!(
                    "<{}> {key}={v:?}: a number from {} to {}",
                    node.tag_name().name(),
                    n(min),
                    n(max)
                ));
                default
            }
        }
    }

    fn helper(&mut self, node: Node<'_, '_>, name: &str, paint: &str, depth: usize) {
        const M: f64 = 2_000.0;
        let yes = |k: &str| matches!(node.attribute(k), Some("yes" | "true" | "1"));
        match name {
            "smooth" => match node.attribute("points").and_then(points) {
                Some(p) => {
                    let d = smooth(&p, yes("closed"));
                    let _ = write!(self.out, "<path d=\"{d}\"{paint}/>");
                }
                None => self
                    .faults
                    .push("<smooth> points: pairs of numbers, two points at least".into()),
            },
            "arc" => {
                let (cx, cy) = (
                    self.arg(node, "cx", 50.0, -M, M),
                    self.arg(node, "cy", 50.0, -M, M),
                );
                let r = self.arg(node, "r", 40.0, 0.1, M);
                let from = self.arg(node, "from", 0.0, -720.0, 720.0);
                let to = self.arg(node, "to", 270.0, -720.0, 720.0);
                let d = arc(cx, cy, r, from, to, yes("wedge"));
                let open = !yes("wedge") && !paint.contains(" fill=");
                if open && !paint.contains(" stroke=") {
                    self.faults
                        .push("<arc> stroke: missing, so it would not show".into());
                }
                let _ = write!(
                    self.out,
                    "<path d=\"{d}\"{}{paint}/>",
                    if open { " fill=\"none\"" } else { "" }
                );
            }
            "burst" => {
                let (cx, cy) = (
                    self.arg(node, "cx", 50.0, -M, M),
                    self.arg(node, "cy", 50.0, -M, M),
                );
                let r = self.arg(node, "r", 40.0, 0.1, M);
                let inner = self.arg(node, "inner", r * 0.5, 0.0, M);
                let count = self.arg(node, "n", 5.0, 3.0, 60.0).round() as usize;
                let turn = self.arg(node, "turn", 0.0, -360.0, 360.0);
                let mut d = String::new();
                for i in 0..count * 2 {
                    let a = 180.0 * i as f64 / count as f64 + turn;
                    let (x, y) = polar(cx, cy, if i % 2 == 0 { r } else { inner }, a);
                    let _ = write!(d, "{}{} {}", if i == 0 { 'M' } else { 'L' }, n(x), n(y));
                }
                let _ = write!(self.out, "<path d=\"{d}Z\"{paint}/>");
            }
            "wave" => {
                let (x, y) = (
                    self.arg(node, "x", 0.0, -M, M),
                    self.arg(node, "y", 0.0, -M, M),
                );
                let w = self.arg(node, "width", 100.0, 1.0, M);
                let h = self.arg(node, "height", 100.0, 1.0, M);
                let level = self.arg(node, "level", 0.5, 0.0, 1.0);
                let count = self.arg(node, "n", 2.0, 1.0, 20.0).round();
                let amp = self.arg(node, "amp", h * 0.05, 0.0, M);
                // Empty and full are flat: no wave spills out.
                let amp = amp.min(h * level).min(h * (1.0 - level));
                let top = y + h * (1.0 - level);
                let steps = count as usize * 2;
                let mut d = format!("M{} {}", n(x), n(top));
                for i in 0..steps {
                    let at = |k: f64| n(x + w * (i as f64 + k) / steps as f64);
                    let up = if i % 2 == 0 { -2.0 } else { 2.0 };
                    let _ = write!(
                        d,
                        "Q{} {} {} {}",
                        at(0.5),
                        n(top + up * amp),
                        at(1.0),
                        n(top)
                    );
                }
                let _ = write!(d, "V{}H{}Z", n(y + h), n(x));
                let _ = write!(self.out, "<path d=\"{d}\"{paint}/>");
            }
            "moon" => {
                let (cx, cy) = (
                    self.arg(node, "cx", 50.0, -M, M),
                    self.arg(node, "cy", 50.0, -M, M),
                );
                let r = self.arg(node, "r", 40.0, 0.1, M);
                let phase = self.arg(node, "phase", 0.5, 0.0, 1.0);
                self.shapes += 2;
                match self.color(node.attribute("shade").unwrap_or("track")) {
                    Ok(shade) => {
                        let _ = write!(
                            self.out,
                            "<g{paint}><circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{shade}\"/>",
                            n(cx),
                            n(cy),
                            n(r)
                        );
                    }
                    Err(why) => self.faults.push(format!("<moon> shade: {why}")),
                }
                // The lit side is on the right while it grows.
                let wane = phase > 0.5;
                let edge = (phase * TAU).cos();
                let (limb, back) = if wane {
                    (0, edge > 0.0)
                } else {
                    (1, edge <= 0.0)
                };
                let _ = write!(
                    self.out,
                    "<path d=\"M{cx} {top}A{r} {r} 0 0 {limb} {cx} {bottom}A{rx} {r} 0 0 {} {cx} {top}Z\"/></g>",
                    u8::from(back),
                    cx = n(cx),
                    top = n(cy - r),
                    bottom = n(cy + r),
                    r = n(r),
                    rx = n(r * edge.abs()),
                );
            }
            "stamp" => {
                let (x, y) = (
                    self.arg(node, "x", 0.0, -M, M),
                    self.arg(node, "y", 0.0, -M, M),
                );
                let w = self.arg(node, "width", 100.0, 4.0, M);
                let h = self.arg(node, "height", 100.0, 4.0, M);
                let pitch = self
                    .arg(node, "pitch", 10.0, 2.0, 200.0)
                    .max((w + h) / 60.0);
                let d = stamp(x, y, w, h, pitch);
                let _ = write!(self.out, "<path d=\"{d}\"{paint}/>");
            }
            "torn" => {
                let (x, y) = (
                    self.arg(node, "x", 0.0, -M, M),
                    self.arg(node, "y", 0.0, -M, M),
                );
                let w = self.arg(node, "width", 100.0, 1.0, M);
                let h = self.arg(node, "height", 100.0, 1.0, M);
                let count = self.arg(node, "n", 14.0, 3.0, 60.0).round() as usize;
                let depth = self.arg(node, "depth", h * 0.08, 0.0, h);
                let mut d = format!("M{} {}H{}", n(x), n(y), n(x + w));
                for i in 0..=count {
                    // Uneven, and the same at each drawing.
                    let jag = ((i * 7919 + 13) % 97) as f64 / 97.0;
                    let up = if i % 2 == 0 {
                        0.0
                    } else {
                        depth * (0.5 + jag / 2.0)
                    };
                    let across = x + w * (1.0 - i as f64 / count as f64);
                    let _ = write!(d, "L{} {}", n(across), n(y + h - up));
                }
                let _ = write!(self.out, "<path d=\"{d}Z\"{paint}/>");
            }
            "pixels" => self.pixels(node, paint),
            "repeat" => self.repeat(node, paint, depth),
            _ => {}
        }
    }

    fn pixels(&mut self, node: Node<'_, '_>, paint: &str) {
        let x = self.arg(node, "x", 0.0, -2_000.0, 2_000.0);
        let y = self.arg(node, "y", 0.0, -2_000.0, 2_000.0);
        let cell = self.arg(node, "cell", 4.0, 0.2, 200.0);
        let text = node.attribute("text").unwrap_or("").to_uppercase();
        if text.trim().is_empty() || text.chars().count() > 24 {
            self.faults.push("<pixels> text: 1 to 24 characters".into());
            return;
        }
        let dots = matches!(node.attribute("dots"), Some("yes" | "true" | "1"));
        let mut lit = String::new();
        let mut unlit = String::new();
        for (i, c) in text.chars().enumerate() {
            let Some((_, rows)) = FONT.iter().find(|(k, _)| *k == c) else {
                self.faults.push(format!(
                    "<pixels> text: no {c:?}; it has A to Z, 0 to 9, space and . , : - + % / ! ?"
                ));
                return;
            };
            for (row, bits) in rows.iter().enumerate() {
                let on = |column: usize| column < 5 && bits & (16 >> column) != 0;
                let mut column = 0;
                while column < 5 {
                    let (px, py) = (x + (i * 6 + column) as f64 * cell, y + row as f64 * cell);
                    let d = if on(column) { &mut lit } else { &mut unlit };
                    if dots {
                        let r = cell * 0.4;
                        let _ = write!(
                            d,
                            "M{} {}a{r} {r} 0 1 1 0 {down}a{r} {r} 0 1 1 0 -{down}Z",
                            n(px + cell / 2.0),
                            n(py + cell * 0.1),
                            r = n(r),
                            down = n(r * 2.0),
                        );
                        column += 1;
                    } else {
                        // Neighbours alike make one bar, a hair larger so that
                        // no seam shows between rows.
                        let run = (column..5).take_while(|c| on(*c) == on(column)).count();
                        let wide = n(cell * (run as f64 + 0.02));
                        let high = n(cell * 1.02);
                        let _ = write!(d, "M{} {}h{wide}v{high}h-{wide}Z", n(px), n(py));
                        column += run;
                    }
                }
            }
        }
        let _ = write!(self.out, "<g{paint}>");
        self.shapes += 2;
        if let Some(off) = node.attribute("off") {
            match self.color(off) {
                Ok(c) => {
                    let _ = write!(self.out, "<path d=\"{unlit}\" fill=\"{c}\"/>");
                }
                Err(why) => self.faults.push(format!("<pixels> off: {why}")),
            }
        }
        if !lit.is_empty() {
            let _ = write!(self.out, "<path d=\"{lit}\"/>");
        }
        self.out.push_str("</g>");
    }

    fn repeat(&mut self, node: Node<'_, '_>, paint: &str, depth: usize) {
        const M: f64 = 2_000.0;
        let count = self.arg(node, "n", 2.0, 1.0, 100.0).round() as usize;
        let dx = self.arg(node, "dx", 0.0, -M, M);
        let dy = self.arg(node, "dy", 0.0, -M, M);
        let columns = self.arg(node, "columns", 0.0, 0.0, 100.0).round() as usize;
        let turn = self.arg(node, "turn", 0.0, -360.0, 360.0);
        let cx = self.arg(node, "cx", 50.0, -M, M);
        let cy = self.arg(node, "cy", 50.0, -M, M);
        let on = self.arg(node, "on", count as f64, 0.0, 100.0).round() as usize;
        let off = self.arg(node, "off", 0.25, 0.0, 1.0);
        let far = count as f64 * dx.abs().max(dy.abs());
        if far > MAX_NUMBER {
            self.faults
                .push("<repeat> dx, dy: the last copies are far outside the box".into());
            return;
        }
        let _ = write!(self.out, "<g{paint}>");
        for i in 0..count {
            self.shapes += 1;
            let (across, down) = if columns > 0 {
                ((i % columns) as f64 * dx, (i / columns) as f64 * dy)
            } else {
                (i as f64 * dx, i as f64 * dy)
            };
            let mut place = String::new();
            if across != 0.0 || down != 0.0 {
                let _ = write!(place, "translate({} {})", n(across), n(down));
            }
            if turn != 0.0 && i > 0 {
                let _ = write!(
                    place,
                    "{}rotate({} {} {})",
                    if place.is_empty() { "" } else { " " },
                    n((turn * i as f64) % 360.0),
                    n(cx),
                    n(cy)
                );
            }
            self.out.push_str("<g");
            if !place.is_empty() {
                let _ = write!(self.out, " transform=\"{place}\"");
            }
            if i >= on {
                let _ = write!(self.out, " opacity=\"{}\"", n(off));
            }
            self.out.push('>');
            self.children(node, depth + 2);
            self.out.push_str("</g>");
            if self.shapes > MAX_SHAPES || !self.faults.is_empty() {
                break;
            }
        }
        self.out.push_str("</g>");
    }
}

/// The point at `degrees` of a circle: 0 at the top, clockwise.
fn polar(cx: f64, cy: f64, r: f64, degrees: f64) -> (f64, f64) {
    let a = degrees.to_radians();
    (cx + r * a.sin(), cy - r * a.cos())
}

fn arc(cx: f64, cy: f64, r: f64, from: f64, to: f64, wedge: bool) -> String {
    // A whole turn has no end point of its own: a hair less is drawn.
    let sweep = (to - from).clamp(-359.9, 359.9);
    let (x1, y1) = polar(cx, cy, r, from);
    let (x2, y2) = polar(cx, cy, r, from + sweep);
    let turn = format!(
        "A{r} {r} 0 {} {} {} {}",
        u8::from(sweep.abs() > 180.0),
        u8::from(sweep > 0.0),
        n(x2),
        n(y2),
        r = n(r)
    );
    if wedge {
        format!("M{} {}L{} {}{turn}Z", n(cx), n(cy), n(x1), n(y1))
    } else {
        format!("M{} {}{turn}", n(x1), n(y1))
    }
}

/// A curve through every point (Catmull-Rom, as Béziers).
fn smooth(p: &[(f64, f64)], closed: bool) -> String {
    let len = p.len() as isize;
    let at = |i: isize| {
        if closed {
            p[i.rem_euclid(len) as usize]
        } else {
            p[i.clamp(0, len - 1) as usize]
        }
    };
    let mut d = format!("M{} {}", n(p[0].0), n(p[0].1));
    for i in 0..(if closed { len } else { len - 1 }) {
        let (a, b, c, e) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let _ = write!(
            d,
            "C{} {} {} {} {} {}",
            n(b.0 + (c.0 - a.0) / 6.0),
            n(b.1 + (c.1 - a.1) / 6.0),
            n(c.0 - (e.0 - b.0) / 6.0),
            n(c.1 - (e.1 - b.1) / 6.0),
            n(c.0),
            n(c.1)
        );
    }
    if closed {
        d.push('Z');
    }
    d
}

/// A rectangle with a stamp's edge: half-circles bitten out of each side.
fn stamp(x: f64, y: f64, w: f64, h: f64, pitch: f64) -> String {
    let mut d = format!("M{} {}", n(x), n(y));
    let sides = [(w, 1.0, 0.0), (h, 0.0, 1.0), (w, -1.0, 0.0), (h, 0.0, -1.0)];
    for (length, ux, uy) in sides {
        let count = (length / pitch).round().max(1.0);
        let step = length / count;
        let bite = step * 0.56;
        let flat = (step - bite) / 2.0;
        for _ in 0..count as usize {
            let _ = write!(
                d,
                "l{} {}a{r} {r} 0 0 0 {} {}l{} {}",
                n(ux * flat),
                n(uy * flat),
                n(ux * bite),
                n(uy * bite),
                n(ux * flat),
                n(uy * flat),
                r = n(bite / 2.0),
            );
        }
    }
    d.push('Z');
    d
}

/// Letters of 5 × 7 cells, one row per number (its 5 low bits).
const FONT: &[(char, [u8; 7])] = &[
    (' ', [0, 0, 0, 0, 0, 0, 0]),
    ('A', [14, 17, 17, 31, 17, 17, 17]),
    ('B', [30, 17, 17, 30, 17, 17, 30]),
    ('C', [14, 17, 16, 16, 16, 17, 14]),
    ('D', [30, 17, 17, 17, 17, 17, 30]),
    ('E', [31, 16, 16, 30, 16, 16, 31]),
    ('F', [31, 16, 16, 30, 16, 16, 16]),
    ('G', [14, 17, 16, 23, 17, 17, 15]),
    ('H', [17, 17, 17, 31, 17, 17, 17]),
    ('I', [14, 4, 4, 4, 4, 4, 14]),
    ('J', [7, 2, 2, 2, 2, 18, 12]),
    ('K', [17, 18, 20, 24, 20, 18, 17]),
    ('L', [16, 16, 16, 16, 16, 16, 31]),
    ('M', [17, 27, 21, 21, 17, 17, 17]),
    ('N', [17, 17, 25, 21, 19, 17, 17]),
    ('O', [14, 17, 17, 17, 17, 17, 14]),
    ('P', [30, 17, 17, 30, 16, 16, 16]),
    ('Q', [14, 17, 17, 17, 21, 18, 13]),
    ('R', [30, 17, 17, 30, 20, 18, 17]),
    ('S', [15, 16, 16, 14, 1, 1, 30]),
    ('T', [31, 4, 4, 4, 4, 4, 4]),
    ('U', [17, 17, 17, 17, 17, 17, 14]),
    ('V', [17, 17, 17, 17, 17, 10, 4]),
    ('W', [17, 17, 17, 21, 21, 21, 10]),
    ('X', [17, 17, 10, 4, 10, 17, 17]),
    ('Y', [17, 17, 17, 10, 4, 4, 4]),
    ('Z', [31, 1, 2, 4, 8, 16, 31]),
    ('0', [14, 17, 19, 21, 25, 17, 14]),
    ('1', [4, 12, 4, 4, 4, 4, 14]),
    ('2', [14, 17, 1, 2, 4, 8, 31]),
    ('3', [31, 2, 4, 2, 1, 17, 14]),
    ('4', [2, 6, 10, 18, 31, 2, 2]),
    ('5', [31, 16, 30, 1, 1, 17, 14]),
    ('6', [6, 8, 16, 30, 17, 17, 14]),
    ('7', [31, 1, 2, 4, 8, 8, 8]),
    ('8', [14, 17, 17, 14, 17, 17, 14]),
    ('9', [14, 17, 17, 15, 1, 2, 12]),
    ('.', [0, 0, 0, 0, 0, 12, 12]),
    (',', [0, 0, 0, 0, 12, 4, 8]),
    (':', [0, 12, 12, 0, 12, 12, 0]),
    ('-', [0, 0, 0, 31, 0, 0, 0]),
    ('+', [0, 4, 4, 31, 4, 4, 0]),
    ('%', [24, 25, 2, 4, 8, 19, 3]),
    ('/', [0, 1, 2, 4, 8, 16, 0]),
    ('!', [4, 4, 4, 4, 4, 0, 4]),
    ('?', [14, 17, 1, 2, 4, 0, 4]),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn paint(c: &str) -> Option<String> {
        (["accent", "text", "track"].contains(&c) || c.starts_with('#')).then(|| c.to_owned())
    }
    fn ok(s: &str) -> String {
        read(s, &mut paint)
            .unwrap_or_else(|f| panic!("{s}\n{f:#?}"))
            .svg
    }
    fn faults(s: &str) -> String {
        read(s, &mut paint).unwrap_err().join("\n")
    }

    #[test]
    fn shapes_are_written_again() {
        assert_eq!(
            ok("<circle cx='50' cy='40.123456' r='30' fill='accent'/>"),
            r#"<circle cx="50" cy="40.12" r="30" fill="accent"/>"#
        );
        // JSX names, `style`, a whole <svg>, comments and titles.
        let d = read(
            "<svg viewBox='0 0 120 80'><title>x</title><!-- c --><path d='m1 1 2 2a5 5 0 01.5.5z' strokeWidth='2' style='fill:rgb(255, 0, 16); stroke: currentColor'/></svg>",
            &mut paint,
        )
        .unwrap();
        assert_eq!(d.size, Some([120.0, 80.0]));
        assert_eq!(
            d.svg,
            r##"<path d="m1 1l2 2a5 5 0 0 1 0.5 0.5z" stroke-width="2" fill="#ff0010" stroke="text"/>"##
        );
    }

    #[test]
    fn only_shapes_and_paint_pass() {
        for bad in [
            "<script>alert(1)</script>",
            "<style>*{}</style>",
            "<image href='https://example.com/x.png'/>",
            "<use href='#a'/>",
            "<foreignObject><div/></foreignObject>",
            "<a href='x'><circle r='3'/></a>",
            "<text>hello</text>",
            "<animate attributeName='x'/>",
            "<circle r='3' onclick='x()'/>",
            "<circle r='3' class='x'/>",
            "<circle r='3' fill='red\"/>'/>",
            "<circle r='3' fill='url(https://example.com)'/>",
            "<circle r='3' fill='url(#nowhere)'/>",
            "<circle r='3' transform='rotate(1);x'/>",
            "<circle r='-3'/>",
            "<circle r='1e9'/>",
            "<path d='M0 0 X3'/>",
            "<path d='L3 3'/>",
            "<path d='M0 0L3'/>",
            "<rect width='3'",
            "hello",
            "",
            "<!DOCTYPE x [<!ENTITY a 'b'>]><circle r='3'/>",
            "</drawing><circle r='3'/><drawing>",
        ] {
            assert!(read(bad, &mut paint).is_err(), "{bad}");
        }
        assert!(faults("<blob/>").contains("one of g, defs, path"));
    }

    #[test]
    fn clips_and_gradients_stay_inside() {
        let s = ok(
            "<defs><clipPath id='jar'><rect width='10' height='10'/></clipPath><linearGradient id='g'><stop offset='50%' stop-color='accent'/></linearGradient></defs><g clip-path='url(#jar)'><rect width='20' height='20' fill='url(#g)'/></g>",
        );
        assert!(s.contains(r#"clip-path="url(#jar)""#) && s.contains(r#"offset="0.5""#));
    }

    #[test]
    fn helpers_become_shapes() {
        for (helper, start) in [
            (
                "<smooth points='0,0 10,10 20,0' closed='yes' fill='accent'/>",
                "<path d=\"M0 0C",
            ),
            (
                "<arc r='40' from='0' to='90' stroke='accent' strokeWidth='6'/>",
                "<path d=\"M50 10A40 40 0 0 1 90 50\" fill=\"none\" stroke=\"accent\"",
            ),
            ("<burst n='8' r='40' inner='30'/>", "<path d=\"M50 10L"),
            ("<wave level='0.4' fill='accent'/>", "<path d=\"M0 60Q"),
            (
                "<moon phase='0.2' fill='#ffffff'/>",
                "<g fill=\"#ffffff\"><circle cx=\"50\" cy=\"50\" r=\"40\" fill=\"track\"/><path",
            ),
            (
                "<stamp width='60' height='80' fill='accent'/>",
                "<path d=\"M0 0l",
            ),
            (
                "<torn width='60' height='80' fill='accent'/>",
                "<path d=\"M0 0H60L60 80",
            ),
            (
                "<pixels text='21:30' fill='accent' off='track'/>",
                "<g fill=\"accent\"><path d=\"M",
            ),
            (
                "<repeat n='7' dx='12' on='3'><circle r='5'/></repeat>",
                "<g><g><circle r=\"5\"/></g>",
            ),
        ] {
            let s = ok(helper);
            assert!(s.starts_with(start), "{helper}\n{s}");
            assert!(!s.contains("NaN"), "{s}");
            // What was drawn reads again as itself: cards are checked anew
            // each time Hubio starts.
            assert_eq!(ok(&s), s);
        }
        let s = ok("<repeat n='7' dx='12' on='3'><circle r='5'/></repeat>");
        assert_eq!(s.matches("opacity=\"0.25\"").count(), 4);
        assert!(faults("<arc radius='3'/>").contains("it takes cx, cy, r"));
        assert!(faults("<pixels text='é'/>").contains("A to Z"));
    }

    /// Whatever is accepted is accepted again, the same: otherwise a widget
    /// is lost at the next start.
    #[test]
    fn what_is_drawn_reads_again() {
        for s in [
            "<pixels text='HELLO WORLD' dots='yes' off='track' fill='accent'/>",
            "<pixels text='ABCDEFGHIJKLMNOPQRSTUVWX' off='track'/>",
            "<pixels text=' '/>",
            "<repeat n='60' dx='2'><moon/><moon/><moon/><moon/></repeat>",
            "<repeat n='100' turn='137.5'><circle cy='9' r='3'/></repeat>",
            "<repeat n='100' dx='120'><circle r='3'/></repeat>",
            "<repeat n='100' dx='1'><circle r='1'/><circle r='2'/><circle r='3'/><circle r='4'/><circle r='5'/></repeat>",
            "<title id='t'>x</title><rect width='5' height='5' fill='url(#t)'/>",
            "<stamp width='2000' height='2000' pitch='2'/>",
            "<torn n='60' width='0.5' height='2000'/>",
            "<wave width='1' n='20' height='1'/>",
            "<arc r='0.1' from='-720' to='720' stroke='accent'/>",
        ] {
            if let Ok(d) = read(s, &mut paint) {
                assert_eq!(ok(&d.svg), d.svg, "{s}");
            }
        }
        let sunflower = ok("<repeat n='100' turn='137.5'><circle cy='9' r='3'/></repeat>");
        assert!(sunflower.contains("rotate(137.5 50 50)"));
        assert!(!ok("<pixels text='21:30' dots='yes' off='track'/>").is_empty());
        assert!(faults("<rect width='100%' height='100%'/>").contains("no percentage"));
        assert!(faults("<arc r='3'/>").contains("stroke: missing"));
        ok("<?xml version='1.0'?><svg viewBox='0 0 9 9'><circle r='3'/></svg>");
    }

    #[test]
    fn a_drawing_stays_small() {
        assert!(faults(&"<circle r='3'/>".repeat(1200)).contains("more than"));
        // Nothing to draw costs too.
        let empty = "<?a?>".repeat(1500);
        assert!(
            faults(&format!(
                "<repeat n='100'>{empty}<repeat n='100'>{empty}</repeat></repeat>"
            ))
            .contains("too much")
        );
        assert!(
            faults("<repeat n='100'><repeat n='100'><circle r='3'/></repeat></repeat>")
                .contains("copies included")
        );
        let deep = format!("{}<circle r='3'/>{}", "<g>".repeat(40), "</g>".repeat(40));
        assert!(faults(&deep).contains("deeper"));
    }
}
