//! The two scripts that work on the forms of a Web page (docs/web.md): one
//! lists its inputs, the other writes in them what the user (or their
//! setting) chose from the profile.
//!
//! They run in the page's world, so the page can lie about its inputs and
//! reads what is written at once, sent or not. What holds anyway: the list
//! only carries what the page says of itself, and a value is written only
//! on the origin it was meant for (`location` can't be forged), in an input
//! the page still shows. The preview shows every value that leaves.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What to write in an input: the first of `values` it takes.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Fill {
    /// Its rank among the inputs of the page, and its identity there: a
    /// page that changed since is left alone.
    pub i: u32,
    pub key: String,
    pub values: Vec<String>,
}

/// Longest answer parsed from a page.
const ANSWER_MAX: usize = 200_000;
/// Inputs listed, at most (the core looks at as many).
const INPUTS_MAX: usize = 80;

/// How long a page may take to run [`fill_script`]; the home page waits a
/// little longer (`web-form.svelte.ts`).
const FILL_WITHIN_MS: u128 = 8_000;

/// Shared by both: every input of the page, its key, whether one sees it.
/// Hidden inputs (off screen, transparent, tiny) are how a page collects
/// more than it shows: neither listed nor written in.
const COMMON: &str = r#"
const all = [...document.querySelectorAll('input,select,textarea')];
const well = (t) => String(t ?? '').replace(/[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/g, '').replace(/\s+/g, ' ').trim().slice(0, 120);
const attr = (e, n) => well(e.getAttribute(n));
const tag = (e) => e.localName;
const label = (e) => {
  const by = (e.getAttribute('aria-labelledby') || '').split(/\s+/).filter(Boolean).map((i) => document.getElementById(i)?.textContent).join(' ');
  const own = e.labels && e.labels.length ? e.labels[0] : e.closest('label');
  let text = by;
  if (!text && own) { const c = own.cloneNode(true); c.querySelectorAll('select,textarea,script,style').forEach((x) => x.remove()); text = c.textContent; }
  return well(text || e.getAttribute('aria-label') || e.title);
};
const key = (e) => [tag(e), tag(e) === 'input' ? well(e.type) : '', attr(e, 'name'), attr(e, 'id'), label(e)].map((t) => t.slice(0, 60)).join('|');
const seen = (e) => {
  if (e.disabled || e.readOnly) return false;
  const r = e.getBoundingClientRect();
  if (r.width < 8 || r.height < 8 || r.right + scrollX <= 0 || r.bottom + scrollY <= 0) return false;
  if (getComputedStyle(e).visibility !== 'visible') return false;
  if (r.left + scrollX >= Math.max(document.documentElement.scrollWidth, innerWidth)) return false;
  // What is left of it once its ancestors cut it (a closed accordion).
  let [x0, y0, x1, y1] = [r.left, r.top, r.right, r.bottom];
  for (let p = e; p && p !== document.body && p !== document.documentElement; p = p.parentElement) {
    const s = getComputedStyle(p);
    if (Number(s.opacity) < 0.1) return false;
    if (p === e || s.overflowX === 'visible' && s.overflowY === 'visible') continue;
    const c = p.getBoundingClientRect();
    if (c.width < 8 || c.height < 8) return false;
    // Scrolled away is still there for the user.
    if (/auto|scroll/.test(s.overflowX + s.overflowY)) [x0, y0, x1, y1] = [c.left, c.top, c.right, c.bottom];
    else [x0, y0, x1, y1] = [Math.max(x0, c.left), Math.max(y0, c.top), Math.min(x1, c.right), Math.min(y1, c.bottom)];
    if (x1 - x0 < 8 || y1 - y0 < 8) return false;
  }
  return true;
};
const filled = (e) => tag(e) === 'select' ? e.selectedIndex > 0 && e.value !== '' : e.value !== '';
"#;

/// Lists the inputs, with their place in the page's view: `{ok, lang,
/// focus, inputs}`; `focus`: the rank of the one that has the keyboard, -1
/// for none.
pub fn scan_script() -> String {
    format!(
        r#"(() => {{ try {{ {COMMON}
const group = (e) => {{
  const names = [];
  for (let p = e.parentElement; p; p = p.parentElement) {{
    if (tag(p) === 'fieldset') names.push([...p.children].find((c) => tag(c) === 'legend')?.textContent);
    else if (p.getAttribute('role') === 'group') names.push(p.getAttribute('aria-label') || document.getElementById(p.getAttribute('aria-labelledby'))?.textContent);
  }}
  return well(names.filter(Boolean).join(' · '));
}};
const forms = [...document.forms];
const inputs = [];
const focus = all.indexOf(document.activeElement);
all.forEach((e, i) => {{
  if (inputs.length >= {INPUTS_MAX} || !seen(e) || ['password', 'hidden', 'checkbox', 'radio', 'file', 'submit', 'button', 'image', 'reset', 'range', 'color'].includes(e.type)) return;
  const r = e.getBoundingClientRect();
  inputs.push({{ i, x: r.x, y: r.y, w: r.width, h: r.height, key: key(e), form: e.form ? forms.indexOf(e.form) : -1, tag: tag(e), type: tag(e) === 'input' ? well(e.type) : '', autocomplete: attr(e, 'autocomplete'), name: attr(e, 'name'), id: attr(e, 'id'), label: label(e), group: group(e), placeholder: attr(e, 'placeholder'), max: Number(e.getAttribute('maxlength')) || 0, filled: filled(e) }});
}});
return JSON.stringify({{ ok: true, lang: attr(document.documentElement, 'lang'), focus, inputs }});
}} catch (e) {{ return '{{}}'; }} }})()"#
    )
}

/// Writes `items` on `origin` only, in inputs still there, seen and empty;
/// `clear`: empties those that still hold what was written. `{ok, done}`,
/// the ranks written. A page too busy to run it in time is left alone: the
/// home page has given up by then, and would offer no way back.
pub fn fill_script(origin: &str, items: &[Fill], clear: bool) -> String {
    let origin = json!(origin);
    let items = json!(items);
    let until = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
        + FILL_WITHIN_MS;
    format!(
        r#"(() => {{ try {{
if (location.origin !== {origin} || Date.now() > {until}) return '{{}}';
{COMMON}
const items = {items};
const same = (a, b) => a.trim().toLowerCase() === b.trim().toLowerCase();
// A page may space a number its own way: still what was written.
const bare = (t) => t.toLowerCase().replace(/[^\p{{L}}\p{{N}}]/gu, '');
const set = (e, v) => {{
  const P = tag(e) === 'select' ? HTMLSelectElement : tag(e) === 'textarea' ? HTMLTextAreaElement : HTMLInputElement;
  Object.getOwnPropertyDescriptor(P.prototype, 'value').set.call(e, v);
  e.dispatchEvent(new Event('input', {{ bubbles: true }}));
  e.dispatchEvent(new Event('change', {{ bubbles: true }}));
}};
const option = (e, values) => {{
  for (const v of values) for (const o of e.options) {{
    // The value of a month in a list may count from 0: a number is only
    // looked for there when the text is one too.
    const value = !/^\d{{1,2}}$/.test(v) || /\d/.test(o.text);
    if (!o.disabled && (same(o.text, v) || (value && same(o.value, v)))) return o;
  }}
}};
const done = [];
for (const {{ i, key: k, values }} of items) {{
  const e = all[i];
  if (!e || key(e) !== k || !seen(e)) continue;
  const list = tag(e) === 'select';
  const o = list ? option(e, values) : undefined;
  if ({clear}) {{
    if (!filled(e)) {{ done.push(i); continue; }}
    if (list ? !o || o !== e.options[e.selectedIndex] : bare(e.value) !== bare(values[0])) continue;
    set(e, list ? (e.options[0]?.value ?? '') : '');
    done.push(i);
    continue;
  }}
  if (filled(e) || (list && !o)) continue;
  set(e, list ? o.value : values[0]);
  if (filled(e) || (list && e.options[e.selectedIndex] === o)) done.push(i);
}}
return JSON.stringify({{ ok: true, done }});
}} catch (e) {{ return '{{}}'; }} }})()"#
    )
}

/// `https://host[:port]` of a page the shell shows.
pub fn origin(url: &str) -> Option<String> {
    hubio_manifest::web::visit_host(url)?;
    let end = url
        .char_indices()
        .skip("https://".len())
        .find(|(_, c)| matches!(c, '/' | '?' | '#'))
        .map_or(url.len(), |(i, _)| i);
    Some(url[..end].to_ascii_lowercase())
}

/// The page's answer, reduced to what is expected of it.
pub fn answer_from(answer: Option<&str>, zoom: f64) -> Value {
    let parsed: Value = answer
        .filter(|a| a.len() <= ANSWER_MAX)
        .and_then(|a| serde_json::from_str(a).ok())
        .unwrap_or(Value::Null);
    if parsed["ok"] != true {
        return json!({"ok": false});
    }
    let text = |v: &Value| -> String {
        v.as_str()
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .take(400)
            .collect()
    };
    // In the pixels of the home page: those of a page made bigger are bigger.
    let place = |v: &Value| (v.as_f64().unwrap_or(0.0) * zoom).clamp(-100_000.0, 100_000.0);
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let inputs: Vec<Value> = list(&parsed["inputs"])
        .iter()
        .take(INPUTS_MAX)
        .map(|i| {
            json!({
                "i": i["i"].as_u64().unwrap_or(0) as u32,
                "form": i["form"].as_i64().unwrap_or(-1) as i32,
                "max": i["max"].as_u64().unwrap_or(0).min(100_000),
                "filled": i["filled"].as_bool().unwrap_or(true),
                "key": text(&i["key"]), "tag": text(&i["tag"]), "type": text(&i["type"]),
                "autocomplete": text(&i["autocomplete"]), "name": text(&i["name"]),
                "id": text(&i["id"]), "label": text(&i["label"]),
                "placeholder": text(&i["placeholder"]), "group": text(&i["group"]),
                "x": place(&i["x"]), "y": place(&i["y"]),
                "w": place(&i["w"]), "h": place(&i["h"]),
            })
        })
        .collect();
    let done: Vec<u64> = list(&parsed["done"])
        .iter()
        .take(INPUTS_MAX)
        .filter_map(Value::as_u64)
        .collect();
    let focus = parsed["focus"].as_i64().unwrap_or(-1) as i32;
    json!({
        "ok": true, "lang": text(&parsed["lang"]), "focus": focus,
        "inputs": inputs, "done": done,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Views;

    #[test]
    fn origins() {
        assert_eq!(
            origin("https://Shop.example.com/a?b#c").as_deref(),
            Some("https://shop.example.com")
        );
        assert_eq!(
            origin("https://example.com?x=1").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(origin("http://example.com/"), None);
        assert_eq!(origin("hubio://app/x/"), None);
    }

    #[test]
    fn the_answer_of_a_page_is_reduced() {
        let a = answer_from(
            Some(
                r#"{"ok":true,"lang":"fr","extra":1,"inputs":[{"i":2,"x":10,"key":"k","label":"No\u0007m","filled":false}],"done":[1,"x"]}"#,
            ),
            1.5,
        );
        assert_eq!(a["inputs"][0]["label"], "Nom");
        assert_eq!(a["inputs"][0]["form"], -1);
        assert_eq!(a["done"], json!([1]));
        assert_eq!(a["focus"], -1);
        assert_eq!(a["inputs"][0]["x"], 15.0, "the page is 1.5 times bigger");
        assert!(a.get("extra").is_none());
        assert_eq!(answer_from(Some("{}"), 1.0)["ok"], false);
        assert_eq!(answer_from(None, 1.0)["ok"], false);
    }

    /// Values are only sent to a page still on the origin they were meant
    /// for, and are data in the script.
    #[test]
    fn filling_stays_on_the_origin() {
        let views = Views::default();
        let id = views
            .open_page("https://a.example.com/form", None, None)
            .unwrap();
        let fill = [Fill {
            i: 0,
            key: "k".into(),
            values: vec!["\"); alert(1); (\"".into()],
        }];
        assert_eq!(
            views.ask_form(id, Some(("https://a.example.com/", &fill, false))),
            None,
            "nothing shown yet"
        );
        views.update_page(id, |p| p.url = "https://a.example.com/form".into());
        assert!(views.ask_form(id, None).is_some());
        assert!(
            views
                .ask_form(id, Some(("https://a.example.com/x", &fill, false)))
                .is_some()
        );
        assert_eq!(
            views.ask_form(id, Some(("https://b.example.com/", &fill, false))),
            None
        );
        assert_eq!(views.ask_form(99, None), None);
        let script = fill_script("https://a.example.com", &fill, false);
        assert!(script.contains(r#"["\"); alert(1); (\""]"#), "{script}");

        let read = views.ask_form(id, None).unwrap();
        assert_eq!(views.take_form(read), None);
        views.form_answered(read, json!({"ok": true}));
        assert!(views.take_form(read).is_some());
        assert_eq!(views.take_form(read), None, "once");
    }
}
