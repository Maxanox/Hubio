//! Lire une page : les résultats d'un moteur, ou le texte d'un article.

use std::collections::BTreeSet;

use scraper::{ElementRef, Html, Node, Selector};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::engines::Engine;

/// Un résultat de recherche.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub snippet: String,
}

/// Texte d'un élément, espaces resserrés.
fn text_of(e: ElementRef) -> String {
    squeeze(&e.text().collect::<Vec<_>>().join(" "))
}

fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        let mut t: String = s.chars().take(n - 1).collect();
        t.push('…');
        t
    }
}

/// Les résultats d'une page de moteur : d'abord par ses blocs connus ;
/// s'ils ne donnent rien (la page a changé), par tous les liens qui sortent
/// du moteur, avec le texte autour comme résumé.
pub fn results(engine: Engine, html: &str, page: &Url, limit: usize) -> Vec<Hit> {
    if engine == Engine::Brave {
        let data = brave(html, page, limit);
        if !data.is_empty() {
            return data;
        }
    }
    let doc = Html::parse_document(html);
    let known = by_layout(engine, &doc, page, limit);
    if !known.is_empty() {
        return known;
    }
    // Sans la mise en page connue, une page de blocage (captcha,
    // consentement) a encore des liens qui sortent (aide, confidentialité) :
    // ce ne sont pas des résultats, et le moteur suivant doit être essayé.
    if looks_blocked(html) {
        return Vec::new();
    }
    let found = generic(engine, &doc, page, limit);
    if found.len() < 2 { Vec::new() } else { found }
}

fn accept(engine: Engine, href: &str, page: &Url) -> Option<Url> {
    let url = engine.unwrap_link(href, page)?;
    if !matches!(url.scheme(), "http" | "https") || engine.is_own(&url) || engine.is_ad(&url) {
        return None;
    }
    Some(url)
}

fn by_layout(engine: Engine, doc: &Html, page: &Url, limit: usize) -> Vec<Hit> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for layout in engine.layouts() {
        let (Ok(block), Ok(title), Ok(snippet)) = (
            Selector::parse(layout.result),
            Selector::parse(layout.title),
            Selector::parse(layout.snippet),
        ) else {
            continue;
        };
        for b in doc.select(&block) {
            let Some(a) = b
                .select(&title)
                .find(|a| a.value().attr("href").is_some() && !text_of(*a).is_empty())
            else {
                continue;
            };
            let Some(url) = accept(engine, a.value().attr("href").unwrap_or(""), page) else {
                continue;
            };
            if !seen.insert(url.to_string()) {
                continue;
            }
            let t = text_of(a);
            let s = b
                .select(&snippet)
                .map(text_of)
                .find(|s| s.len() > 20 && *s != t)
                .unwrap_or_default();
            out.push(Hit {
                title: cut(&t, 160),
                url: url.to_string(),
                snippet: cut(&s, 320),
            });
            if out.len() >= limit {
                return out;
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out
}

/// Tous les liens qui sortent du moteur, dans l'ordre de la page.
fn generic(engine: Engine, doc: &Html, page: &Url, limit: usize) -> Vec<Hit> {
    let a_sel = Selector::parse("a[href]").expect("sélecteur fixe");
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for a in doc.select(&a_sel) {
        if in_chrome(a) {
            continue;
        }
        let Some(url) = accept(engine, a.value().attr("href").unwrap_or(""), page) else {
            continue;
        };
        let title = text_of(a);
        // Un lien sans texte (une image) ou un mot isolé (« More ») n'est
        // pas un résultat.
        if title.chars().count() < 8 || !seen.insert(url.to_string()) {
            continue;
        }
        // Le résumé : le texte du plus proche ancêtre qui en dit plus.
        let mut snippet = String::new();
        let mut node = a.parent();
        for _ in 0..4 {
            let Some(n) = node else { break };
            if let Some(e) = ElementRef::wrap(n) {
                let t = text_of(e);
                if t.len() > title.len() + 40 {
                    snippet = squeeze(&t.replacen(&title, "", 1));
                    break;
                }
            }
            node = n.parent();
        }
        out.push(Hit {
            title: cut(&title, 160),
            url: url.to_string(),
            snippet: cut(&snippet, 320),
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Brave met ses résultats dans les données de la page (un objet
/// JavaScript par résultat : `{title:"…",url:"…",…,description:"…",…,
/// type:"search_result",…}`). Vu le 2026-12-14 ; ses liens passent par
/// `/go/v1/…`, qui redirige vers le site.
fn brave(html: &str, page: &Url, limit: usize) -> Vec<Hit> {
    use std::sync::OnceLock;
    static FIELD: OnceLock<regex::Regex> = OnceLock::new();
    let field = FIELD.get_or_init(|| {
        regex::Regex::new(r#"(title|url|description):"((?:[^"\\]|\\.)*)""#).expect("motif fixe")
    });
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut from = 0;
    while let Some(at) = html[from..].find("type:\"search_result\"") {
        let end = from + at;
        from = end + 20;
        let Some(start) = html[..end].rfind("{title:\"") else {
            continue;
        };
        let object = &html[start..end];
        let mut title = String::new();
        let mut url = String::new();
        let mut description = String::new();
        for c in field.captures_iter(object) {
            let value = js_string(&c[2]);
            match &c[1] {
                "title" if title.is_empty() => title = value,
                "url" if url.is_empty() => url = value,
                "description" if description.is_empty() => description = value,
                _ => {}
            }
        }
        let Ok(url) = page.join(&url) else { continue };
        if title.is_empty()
            || !matches!(url.scheme(), "http" | "https")
            || !seen.insert(url.to_string())
        {
            continue;
        }
        out.push(Hit {
            title: cut(&squeeze(&plain(&title)), 160),
            url: url.to_string(),
            snippet: cut(&squeeze(&plain(&description)), 320),
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Une chaîne JavaScript entre guillemets, sans ses échappements.
fn js_string(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push(' '),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Du HTML court (un résumé avec `<strong>`) en texte.
fn plain(s: &str) -> String {
    let frag = Html::parse_fragment(s);
    frag.root_element().text().collect::<Vec<_>>().join("")
}

/// Un lien de l'en-tête, du menu ou du pied de page.
fn in_chrome(a: ElementRef) -> bool {
    a.ancestors().filter_map(ElementRef::wrap).any(|e| {
        matches!(e.value().name(), "header" | "nav" | "footer" | "form")
            || e.value().attr("role").is_some_and(|r| r == "navigation")
    })
}

/// Imbrication au-delà de laquelle une page n'est pas analysée : le
/// parseur HTML met un temps qui croît comme le carré de la profondeur
/// (une seconde vers 20 000 niveaux), et une vraie page dépasse rarement
/// quelques dizaines.
pub const MAX_DEPTH: usize = 4_000;

/// Une estimation rapide de la profondeur d'une page, sans l'analyser :
/// balises ouvrantes moins fermantes, hors éléments vides, éléments que
/// HTML ferme d'eux-mêmes (`<p>`, `<li>`…) et contenu des scripts.
pub fn too_deep(html: &str) -> bool {
    const IMPLIED: &[&str] = &[
        "p", "li", "dt", "dd", "option", "optgroup", "tr", "td", "th", "thead", "tbody", "tfoot",
        "rb", "rt", "rp", "colgroup", "caption", "html", "head", "body", "area", "base", "br",
        "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr", "param",
        "keygen",
    ];
    let b = html.as_bytes();
    let lower = html.to_ascii_lowercase();
    let mut depth: isize = 0;
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let closing = b[i + 1] == b'/';
        let start = i + 1 + usize::from(closing);
        let mut end = start;
        while end < b.len() && b[end].is_ascii_alphanumeric() {
            end += 1;
        }
        if end == start {
            i += 1;
            continue;
        }
        let name = &lower[start..end];
        let gt = lower[end..].find('>').map_or(b.len(), |g| end + g);
        if closing {
            if !IMPLIED.contains(&name) {
                depth -= 1;
            }
        } else if name == "script" || name == "style" {
            // Le contenu d'un script n'est pas du HTML.
            let close = format!("</{name}");
            i = lower[gt..].find(&close).map_or(b.len(), |c| gt + c);
            continue;
        } else if !IMPLIED.contains(&name) && !(gt > 0 && b[gt - 1] == b'/') {
            depth += 1;
            if depth > MAX_DEPTH as isize {
                return true;
            }
        }
        i = gt;
    }
    false
}

/// La page ressemble-t-elle à un blocage (captcha, trafic inhabituel) ?
pub fn looks_blocked(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    [
        "captcha",
        "unusual traffic",
        "are you a robot",
        "not a robot",
        "anomaly-modal",
        "challenge-form",
        "please enable javascript to continue",
        "trafic exceptionnel",
        // Google sans JavaScript : « activez JavaScript pour continuer ».
        "/httpservice/retry/enablejs",
    ]
    .iter()
    .any(|m| lower.contains(m))
}

/// Ce qu'une page dit, en texte : titre et texte principal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Article {
    pub title: String,
    pub text: String,
    /// Le texte a été coupé à `max` caractères.
    pub truncated: bool,
}

const SKIP: &[&str] = &[
    "script", "style", "noscript", "template", "svg", "canvas", "iframe", "nav", "footer", "aside",
    "button", "select", "option", "head", "dialog", "menu",
];

/// Sautés seulement quand on lit tout le `<body>` (l'en-tête du site) ; dans
/// un `<article>`, l'en-tête porte le titre.
const SKIP_IN_BODY: &[&str] = &["header"];

const BLOCK: &[&str] = &[
    "p",
    "div",
    "section",
    "article",
    "main",
    "li",
    "ul",
    "ol",
    "br",
    "tr",
    "table",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
    "dd",
    "dt",
    "dl",
    "figcaption",
    "hr",
];

/// Le texte lisible d'une page HTML : le contenu de `<article>` ou
/// `<main>` s'il en a assez, sinon celui de `<body>`, sans scripts, menus
/// ni pieds de page ; un paragraphe par ligne, les titres marqués `#`.
pub fn article(html: &str, max: usize) -> Article {
    let doc = Html::parse_document(html);
    let title = Selector::parse("title")
        .ok()
        .and_then(|s| doc.select(&s).next().map(text_of))
        .or_else(|| {
            Selector::parse("h1")
                .ok()
                .and_then(|s| doc.select(&s).next().map(text_of))
        })
        .unwrap_or_default();
    let mut text = String::new();
    for root in ["article", "main", "[role=main]", "body"] {
        let Ok(sel) = Selector::parse(root) else {
            continue;
        };
        let mut t = String::new();
        for e in doc.select(&sel) {
            // Un <article> dans un autre n'est pas lu deux fois.
            let nested = e
                .ancestors()
                .filter_map(ElementRef::wrap)
                .any(|a| sel.matches(&a));
            if !nested {
                walk(e, root == "body", &mut t);
            }
        }
        let t = tidy(&t);
        if t.chars().count() >= 400 || root == "body" {
            text = t;
            break;
        }
    }
    if text.is_empty() {
        // Pas de <body> (texte brut, fragment) : tout le texte lisible.
        let mut t = String::new();
        walk(doc.root_element(), false, &mut t);
        text = tidy(&t);
    }
    let truncated = text.chars().count() > max;
    if truncated {
        text = text.chars().take(max).collect();
    }
    Article {
        title: cut(&title, 200),
        text,
        truncated,
    }
}

fn skipped(e: &scraper::node::Element, in_body: bool) -> bool {
    let name = e.name();
    SKIP.contains(&name)
        || (in_body && SKIP_IN_BODY.contains(&name))
        || e.attr("hidden").is_some()
        || e.attr("aria-hidden") == Some("true")
}

/// Le texte d'un élément, parcouru sans récursion : une page piégée de
/// milliers d'éléments imbriqués ne fait pas déborder la pile.
fn walk(root: ElementRef, in_body: bool, out: &mut String) {
    use ego_tree::iter::Edge;
    // Profondeur dans un élément sauté (0 : on lit).
    let mut skipping = 0usize;
    for edge in root.traverse() {
        match edge {
            Edge::Open(node) => {
                if skipping > 0 {
                    if node.value().is_element() {
                        skipping += 1;
                    }
                    continue;
                }
                match node.value() {
                    Node::Text(t) => out.push_str(t),
                    Node::Element(e) => {
                        if skipped(e, in_body) {
                            skipping = 1;
                            continue;
                        }
                        let name = e.name();
                        if BLOCK.contains(&name) {
                            out.push('\n');
                        }
                        if let Some(level) =
                            name.strip_prefix('h').and_then(|n| n.parse::<usize>().ok())
                            && (1..=6).contains(&level)
                        {
                            out.push_str(&"#".repeat(level));
                            out.push(' ');
                        }
                        if name == "li" {
                            out.push_str("- ");
                        }
                    }
                    _ => {}
                }
            }
            Edge::Close(node) => {
                if let Node::Element(e) = node.value() {
                    if skipping > 0 {
                        skipping -= 1;
                        continue;
                    }
                    if BLOCK.contains(&e.name()) {
                        out.push('\n');
                    }
                }
            }
        }
    }
}

/// Une ligne par paragraphe, sans lignes vides répétées.
fn tidy(s: &str) -> String {
    let mut lines = Vec::new();
    for line in s.lines() {
        let l = squeeze(line);
        if l.is_empty() || l == "-" || l.chars().all(|c| c == '#' || c == ' ') {
            continue;
        }
        if lines.last() != Some(&l) {
            lines.push(l);
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DDG: &str = r#"<html><body>
<div class="result results_links results_links_deep result--ad">
  <a class="result__a" href="https://duckduckgo.com/y.js?ad_domain=ads.example">Ad: cheap flights</a>
</div>
<div class="result results_links results_links_deep web-result">
  <h2 class="result__title"><a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.vueling.com%2Ffr%2Fvols%2Fbarcelone&amp;rut=1">Vols pas chers pour Barcelone | Vueling</a></h2>
  <a class="result__snippet" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.vueling.com">Réservez vos vols pour Barcelone au meilleur prix avec Vueling, des départs tous les jours.</a>
</div>
<div class="result results_links results_links_deep web-result">
  <h2 class="result__title"><a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.skyscanner.fr%2Fvols-vers%2Fbcn&amp;rut=2">Vols vers Barcelone dès 19 € - Skyscanner</a></h2>
  <a class="result__snippet" href="x">Comparez les vols vers Barcelone de toutes les compagnies aériennes.</a>
</div>
</body></html>"#;

    #[test]
    fn duckduckgo_results_skip_ads_and_unwrap_links() {
        let page = Url::parse("https://html.duckduckgo.com/html/?q=vols").unwrap();
        let hits = results(Engine::Duckduckgo, DDG, &page, 10);
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert_eq!(hits[0].url, "https://www.vueling.com/fr/vols/barcelone");
        assert_eq!(hits[0].title, "Vols pas chers pour Barcelone | Vueling");
        assert!(hits[0].snippet.starts_with("Réservez vos vols"));
        assert_eq!(hits[1].url, "https://www.skyscanner.fr/vols-vers/bcn");
    }

    #[test]
    fn bing_results_by_their_blocks() {
        let html = r#"<ol id="b_results">
<li class="b_algo"><h2><a href="https://www.bing.com/ck/a?!&amp;&amp;p=1&amp;u=a1aHR0cHM6Ly93d3cua2F5YWsuZnIvdm9scw&amp;ntb=1">Kayak : vols pour Barcelone</a></h2>
<div class="b_caption"><p>Trouvez des vols pas chers pour Barcelone en comparant des centaines de sites.</p></div></li>
<li class="b_ad"><a href="https://www.bing.com/aclick?ld=1">Sponsored</a></li>
</ol>"#;
        let page = Url::parse("https://www.bing.com/search?q=vols").unwrap();
        let hits = results(Engine::Bing, html, &page, 10);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].url, "https://www.kayak.fr/vols");
        assert!(hits[0].snippet.contains("centaines"));
    }

    /// Une page dont les blocs ont changé : les liens qui sortent du
    /// moteur, sans ceux du menu ni du moteur lui-même.
    #[test]
    fn an_unknown_layout_falls_back_to_outgoing_links() {
        let html = r#"<html><body>
<header><a href="https://www.mojeek.com/about">About Mojeek search</a></header>
<section><div class="new-result-card">
  <a href="https://www.iberia.com/fr/vols-barcelone/">Iberia : vols pour Barcelone</a>
  <span>Des vols directs vers Barcelone depuis Paris, Lyon et Nice, à partir de 45 €.</span>
</div>
<div class="new-result-card">
  <a href="https://www.vueling.com/fr">Vueling : billets pas chers</a>
</div>
<div class="new-result-card">
  <a href="https://www.mojeek.com/search?q=more">More results from Mojeek</a>
</div></section>
<footer><a href="https://example.org/privacy">Privacy policy of the site</a></footer>
</body></html>"#;
        let page = Url::parse("https://www.mojeek.com/search?q=vols").unwrap();
        let hits = results(Engine::Mojeek, html, &page, 10);
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert_eq!(hits[0].url, "https://www.iberia.com/fr/vols-barcelone/");
        assert!(hits[0].snippet.contains("Des vols directs"), "{hits:?}");
    }

    #[test]
    fn brave_results_are_read_from_the_page_data() {
        let html = r#"<script>const data=[{title:"Vol pas cher Paris Barcelone (PAR - BCN) | Air France",url:"/go/v1/AY8Y9Bzp4g",full_title:void 0,description:"\u003Cstrong>Air France propose des vols fréquents\u003C/strong>, situé à 12 km au…",page_age:"2026-10-25",profile:{name:"Air France"},language:"fr",type:"search_result",subtype:"product"},{title:"Vols de Paris pour Barcelone | Skyscanner",url:"https://www.skyscanner.fr/itineraires/pari/bcn/",description:"Prix \"dès 38 €\"",type:"search_result"}]</script>"#;
        let page = Url::parse("https://search.brave.com/search?q=vols").unwrap();
        let hits = results(Engine::Brave, html, &page, 10);
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert_eq!(hits[0].url, "https://search.brave.com/go/v1/AY8Y9Bzp4g");
        assert_eq!(
            hits[0].snippet,
            "Air France propose des vols fréquents, situé à 12 km au…"
        );
        assert_eq!(
            hits[1].url,
            "https://www.skyscanner.fr/itineraires/pari/bcn/"
        );
        assert_eq!(hits[1].snippet, "Prix \"dès 38 €\"");
    }

    #[test]
    fn ecosia_titles_skip_the_extra_links() {
        let html = r#"<div data-test-id="mainline-result-web"><a data-test-id="organic-result-learn-more" href="https://support.ecosia.org/x">Learn more</a><a href="https://support.google.com/legal/x">Report result</a><a class="result-info__link" href="https://wwws.airfrance.fr/fr-fr/vols">https://wwws.airfrance.fr › fr-fr</a><a class="result__link link" href="https://wwws.airfrance.fr/fr-fr/vols">Vol pas cher Paris Barcelone - Air France</a><p class="result__description">Trouvez votre vol Paris Barcelone pas cher avec Air France.</p></div>"#;
        let page = Url::parse("https://www.ecosia.org/search?q=vols").unwrap();
        let hits = results(Engine::Ecosia, html, &page, 10);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].title, "Vol pas cher Paris Barcelone - Air France");
    }

    #[test]
    fn a_captcha_page_is_recognised() {
        assert!(looks_blocked(
            "<form id=captcha-form>Our systems have detected unusual traffic</form>"
        ));
        assert!(!looks_blocked(DDG));
    }

    #[test]
    fn an_article_is_read_without_menus_or_scripts() {
        let html = r#"<html><head><title>Barcelona travel guide</title><script>var x = 1;</script></head>
<body><nav><a href="/">Home</a><a href="/x">Menu item</a></nav>
<main><h1>Getting to Barcelona</h1>
<p>Barcelona–El Prat airport (BCN) is 12 km from the city centre.</p>
<ul><li>Aerobús: every 5 minutes, 35 minutes to Plaça Catalunya.</li><li>Metro L9 Sud.</li></ul>
<style>.x{}</style></main>
<footer>© Guide</footer></body></html>"#;
        let a = article(html, 10_000);
        assert_eq!(a.title, "Barcelona travel guide");
        assert!(a.text.contains("# Getting to Barcelona"), "{}", a.text);
        assert!(a.text.contains("- Aerobús: every 5 minutes"), "{}", a.text);
        assert!(
            !a.text.contains("Menu item") && !a.text.contains("var x") && !a.text.contains("©")
        );
        let short = article(html, 20);
        assert!(short.truncated);
        assert_eq!(short.text.chars().count(), 20);
    }

    #[test]
    fn pathological_nesting_is_spotted_without_parsing() {
        let deep = format!("<body>{}x</body>", "<div>".repeat(MAX_DEPTH + 1));
        assert!(too_deep(&deep));
        let ok = format!(
            "<body><script>if (a<b && c<d) {{}}</script>{}<div><img src=x><br/></div></body>",
            "<p>para<li>item".repeat(50_000)
        );
        assert!(!too_deep(&ok));
    }

    #[test]
    fn deeply_nested_pages_do_not_overflow_the_stack() {
        let depth = 3_000;
        let html = format!(
            "<html><body>{}deep text{}</body></html>",
            "<div>".repeat(depth),
            "</div>".repeat(depth)
        );
        let a = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || article(&html, 1000))
            .unwrap()
            .join()
            .unwrap();
        assert!(a.text.contains("deep text"));
    }

    #[test]
    fn an_article_keeps_its_header_and_is_read_once() {
        let body = "Lorem ipsum dolor sit amet. ".repeat(20);
        let html = format!(
            "<html><body><header>Site menu</header><article><header><h1>The title</h1></header><article><p>Unique-mark. {body}</p></article></article></body></html>"
        );
        let a = article(&html, 10_000);
        assert!(a.text.contains("# The title"), "{}", a.text);
        assert!(!a.text.contains("Site menu"));
        assert_eq!(a.text.matches("Unique-mark").count(), 1);
    }
}
