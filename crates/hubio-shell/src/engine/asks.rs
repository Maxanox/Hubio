//! What a page asks the person, outside its own box: the list of a `<select>`,
//! the right-click menu, `alert()`, `confirm()`, `prompt()`, a file or a
//! colour to choose, a password asked by the server.
//!
//! Servo hands these to the embedder. The home page draws them (over the page:
//! [`Views::set_popup`](crate::session::Views::set_popup)), so they look like
//! Hubio and a page can neither draw nor answer them. Each one waits here,
//! under a number, for `hubio://shell/page_answer`.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::Instant;

use serde_json::{Value, json};
use servo::{
    AuthenticationRequest, ColorPicker, ContextMenu, ContextMenuAction, ContextMenuItem,
    DeviceIntRect, EmbedderControl, EmbedderControlId, FilePicker, RgbColor, SelectElement,
    SelectElementOption, SelectElementOptionOrOptgroup, SimpleDialog, WebView,
};

enum Asked {
    Select(SelectElement),
    Menu(ContextMenu),
    Dialog(SimpleDialog),
    Files(FilePicker),
    Color(ColorPicker),
    SignIn(AuthenticationRequest),
}

struct Waiting {
    id: u64,
    /// The view that asks (0: the home page).
    view: u64,
    control: Option<EmbedderControlId>,
    asked: Asked,
}

/// What the engine must do for a choice Servo does not do itself.
#[derive(Debug, PartialEq)]
pub enum Then {
    Nothing,
    /// Open this address from the view that asked, in front or behind.
    Open {
        view: u64,
        url: String,
    },
}

/// One request, as the home page gets it, and where it points in the page
/// (pixels of the page).
pub struct Told {
    pub view: u64,
    pub ask: Value,
    pub at: Option<(f64, f64, f64, f64)>,
}

#[derive(Default)]
pub struct Asks {
    next: Cell<u64>,
    waiting: RefCell<Vec<Waiting>>,
    /// The windows pages opened (`target=_blank`): alive until their address
    /// is known, then it opens as a page of Hubio.
    pub opened: RefCell<Vec<WebView>>,
    /// The copies of files given to each view, gone with it.
    given: RefCell<Vec<(u64, PathBuf)>>,
    /// The last name and password given: from where, to which site, when.
    signed_in: RefCell<Option<(u64, String, Instant)>>,
}

/// Each copy has a folder of its own.
fn drop_copy(copy: &std::path::Path) {
    if let Some(dir) = copy.parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn rect(r: DeviceIntRect) -> Option<(f64, f64, f64, f64)> {
    Some((
        r.min.x.into(),
        r.min.y.into(),
        (r.max.x - r.min.x).into(),
        (r.max.y - r.min.y).into(),
    ))
}

/// A page writes these: no longer than what a person reads.
fn short(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn option(o: &SelectElementOption) -> Value {
    json!({ "id": o.id, "label": short(o.label.trim(), 200), "disabled": o.is_disabled })
}

/// The names the home page knows (`PageMenuItem` in ui/src/lib/shell.ts).
fn action_name(a: ContextMenuAction) -> &'static str {
    match a {
        ContextMenuAction::GoBack => "back",
        ContextMenuAction::GoForward => "forward",
        ContextMenuAction::Reload => "reload",
        ContextMenuAction::CopyLink => "copy_link",
        ContextMenuAction::OpenLinkInNewWebView => "open_link",
        ContextMenuAction::CopyImageLink => "copy_image_link",
        ContextMenuAction::OpenImageInNewView => "open_image",
        ContextMenuAction::Cut => "cut",
        ContextMenuAction::Copy => "copy",
        ContextMenuAction::Paste => "paste",
        ContextMenuAction::SelectAll => "select_all",
    }
}

impl Asks {
    /// Keeps what a page asks and says how to show it; `None`: nothing to
    /// show (it is answered as if it had been closed). `web`: a page of the
    /// Web, which has a history of its own.
    pub fn take(&self, view: u64, web: bool, control: EmbedderControl) -> Option<Told> {
        let id = control.id();
        let (asked, ask, at) = match control {
            EmbedderControl::SelectElement(s) => {
                let groups: Vec<Value> = s
                    .options()
                    .iter()
                    .map(|o| match o {
                        SelectElementOptionOrOptgroup::Option(o) => option(o),
                        SelectElementOptionOrOptgroup::Optgroup { label, options } => json!({
                            "group": short(label, 200),
                            "options": options.iter().map(option).collect::<Vec<_>>(),
                        }),
                    })
                    .collect();
                let ask = json!({
                    "kind": "select",
                    "options": groups,
                    "selected": s.selected_options(),
                    "multiple": s.allow_select_multiple(),
                });
                let at = rect(s.position());
                (Asked::Select(s), ask, at)
            }
            EmbedderControl::ContextMenu(m) => {
                let items: Vec<&str> = m
                    .items()
                    .iter()
                    .filter_map(|i| match i {
                        ContextMenuItem::Item {
                            action,
                            enabled: true,
                            ..
                        } => Some(action_name(*action)),
                        _ => None,
                    })
                    .filter(|a| web || !matches!(*a, "back" | "forward" | "reload"))
                    .collect();
                if items.is_empty() {
                    m.dismiss();
                    return None;
                }
                let info = m.element_info();
                let ask = json!({
                    "kind": "menu",
                    "items": items,
                    "link": info.link_url.as_ref().map(|u| short(u.as_str(), 2000)),
                    "image": info.image_url.as_ref().map(|u| short(u.as_str(), 2000)),
                });
                let at = rect(m.position());
                (Asked::Menu(m), ask, at)
            }
            EmbedderControl::SimpleDialog(d) => {
                let (what, message, value) = match &d {
                    SimpleDialog::Alert(a) => ("alert", a.message(), None),
                    SimpleDialog::Confirm(c) => ("confirm", c.message(), None),
                    SimpleDialog::Prompt(p) => {
                        ("prompt", p.message(), Some(short(p.current_value(), 2000)))
                    }
                };
                let ask = json!({
                    "kind": "dialog",
                    "what": what,
                    "message": short(message, 1500),
                    "value": value,
                });
                (Asked::Dialog(d), ask, None)
            }
            EmbedderControl::FilePicker(f) if !f.select_directory() => {
                let ask = json!({
                    "kind": "files",
                    "multiple": f.allow_select_multiple(),
                    "endings": f.filter_patterns().iter().map(|p| &p.0).collect::<Vec<_>>(),
                });
                (Asked::Files(f), ask, None)
            }
            EmbedderControl::ColorPicker(c) => {
                let now = c.current_color().map_or_else(
                    || "#000000".to_owned(),
                    |c| format!("#{:02x}{:02x}{:02x}", c.red, c.green, c.blue),
                );
                let at = rect(c.position());
                (
                    Asked::Color(c),
                    json!({ "kind": "color", "value": now }),
                    at,
                )
            }
            _ => return None,
        };
        Some(self.keep(view, Some(id), asked, ask, at))
    }

    /// The server of a page asks for a name and a password.
    pub fn sign_in(&self, view: u64, request: AuthenticationRequest) -> Told {
        let host = request.url().host_str().unwrap_or_default().to_owned();
        // Asked again right after an answer: it was not the right one.
        let wrong = self
            .signed_in
            .take()
            .is_some_and(|(v, h, at)| v == view && h == host && at.elapsed().as_secs() < 20);
        let ask = json!({ "kind": "sign_in", "host": host, "wrong": wrong });
        self.keep(view, None, Asked::SignIn(request), ask, None)
    }

    fn keep(
        &self,
        view: u64,
        control: Option<EmbedderControlId>,
        asked: Asked,
        mut ask: Value,
        at: Option<(f64, f64, f64, f64)>,
    ) -> Told {
        let id = self.next.get() + 1;
        self.next.set(id);
        ask["ask"] = json!(id);
        ask["view"] = json!(view);
        self.waiting.borrow_mut().push(Waiting {
            id,
            view,
            control,
            asked,
        });
        Told { view, ask, at }
    }

    /// The page does not ask any more (it moved on): the number of what must
    /// disappear.
    pub fn gone(&self, control: EmbedderControlId) -> Option<u64> {
        let mut waiting = self.waiting.borrow_mut();
        let i = waiting.iter().position(|w| w.control == Some(control))?;
        Some(waiting.remove(i).id)
    }

    /// The view closed: what it asked goes with it (each is answered as
    /// closed when dropped).
    pub fn closed(&self, view: u64) -> Vec<u64> {
        let mut out = Vec::new();
        self.waiting.borrow_mut().retain(|w| {
            if w.view == view {
                out.push(w.id);
            }
            w.view != view
        });
        out
    }

    /// The person's answer (`None`: closed without choosing). `file` finds
    /// a file of theirs from its `~/` path.
    /// Nobody answered it yet, and its page is still there.
    pub fn waits(&self, ask: u64) -> bool {
        self.waiting.borrow().iter().any(|w| w.id == ask)
    }

    /// These copies were made for the view that asked.
    pub fn give(&self, ask: u64, copies: impl Iterator<Item = PathBuf>) {
        let view = self
            .waiting
            .borrow()
            .iter()
            .find(|w| w.id == ask)
            .map(|w| w.view);
        // Nobody waits any more: they go at once.
        let mut given = self.given.borrow_mut();
        for copy in copies {
            match view {
                Some(view) => given.push((view, copy)),
                None => drop_copy(&copy),
            }
        }
    }

    /// The page is gone, and what it was given with it.
    pub fn take_back(&self, view: u64) {
        self.given.borrow_mut().retain(|(v, copy)| {
            if *v == view {
                drop_copy(copy);
            }
            *v != view
        });
    }

    /// The home page starts again: nobody can answer any more.
    pub fn close_all(&self) {
        let ids: Vec<u64> = self.waiting.borrow().iter().map(|w| w.id).collect();
        for id in ids {
            self.answer(id, None, |_| None);
        }
    }

    pub fn answer(
        &self,
        id: u64,
        value: Option<&Value>,
        file: impl Fn(&str) -> Option<PathBuf>,
    ) -> Then {
        let found = {
            let mut waiting = self.waiting.borrow_mut();
            let Some(i) = waiting.iter().position(|w| w.id == id) else {
                return Then::Nothing;
            };
            waiting.remove(i)
        };
        let text = |name: &str| {
            value
                .and_then(|v| v[name].as_str())
                .unwrap_or_default()
                .to_owned()
        };
        match (found.asked, value) {
            (Asked::Select(mut s), Some(v)) => {
                if let Some(chosen) = v.as_array() {
                    s.select(
                        chosen
                            .iter()
                            .filter_map(|n| n.as_u64().map(|n| n as usize))
                            .collect(),
                    );
                }
                s.submit();
            }
            (Asked::Menu(m), Some(v)) => {
                let wanted = v.as_str().unwrap_or_default();
                let opens = match wanted {
                    "open_link" => m.element_info().link_url.clone(),
                    "open_image" => m.element_info().image_url.clone(),
                    _ => None,
                };
                if let Some(url) = opens {
                    m.dismiss();
                    return Then::Open {
                        view: found.view,
                        url: url.to_string(),
                    };
                }
                let action = m.items().iter().find_map(|i| match i {
                    ContextMenuItem::Item {
                        action,
                        enabled: true,
                        ..
                    } if action_name(*action) == wanted => Some(*action),
                    _ => None,
                });
                match action {
                    Some(a) => m.select(a),
                    None => m.dismiss(),
                }
            }
            (Asked::Dialog(d), Some(v)) => match d {
                SimpleDialog::Alert(a) => a.confirm(),
                SimpleDialog::Confirm(c) => c.confirm(),
                SimpleDialog::Prompt(mut p) => {
                    p.set_current_value(v.as_str().unwrap_or_default());
                    p.confirm();
                }
            },
            (Asked::Files(mut f), Some(v)) => {
                let paths: Vec<PathBuf> = v
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| p.as_str().and_then(&file))
                    .collect();
                if paths.is_empty() {
                    f.dismiss();
                } else {
                    f.select(&paths);
                    f.submit();
                }
            }
            (Asked::Color(mut c), Some(v)) => {
                if let Some(color) = v.as_str().and_then(color) {
                    c.select(Some(color));
                }
                c.submit();
            }
            (Asked::SignIn(r), Some(_)) => {
                let host = r.url().host_str().unwrap_or_default().to_owned();
                *self.signed_in.borrow_mut() = Some((found.view, host, Instant::now()));
                r.authenticate(text("name"), text("password"));
            }
            // Closed: what Servo answers when the request is dropped (no
            // choice, « Cancel », no password).
            (_, None) => {}
        }
        Then::Nothing
    }
}

fn color(text: &str) -> Option<RgbColor> {
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6)?;
    let part = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    Some(RgbColor {
        red: part(0)?,
        green: part(2)?,
        blue: part(4)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read() {
        let c = color("#0a80ff").unwrap();
        assert_eq!((c.red, c.green, c.blue), (10, 128, 255));
        assert!(color("red").is_none() && color("#12345é").is_none());
    }

    #[test]
    fn an_unknown_answer_does_nothing() {
        let asks = Asks::default();
        assert_eq!(
            asks.answer(4, Some(&json!("copy")), |_| None),
            Then::Nothing
        );
        assert!(asks.closed(1).is_empty());
    }
}
