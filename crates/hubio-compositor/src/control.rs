//! La socket de contrôle : le shell Hubio y demande la liste des fenêtres, en
//! ramène une devant ou en ferme une. C'est ce qui permet à l'accueil d'avoir
//! un basculeur de fenêtres et une barre des apps ouvertes.
//!
//! Protocole : une connexion par requête, une ligne JSON dans chaque sens.
//!
//! ```text
//! → {"op":"list"}
//! ← {"ok":true,"windows":[{"id":2,"title":"Bonjour Hubio","app_id":"org.hubio.hello","home":false,"focused":true}]}
//! → {"op":"focus","id":2}      ← {"ok":true}
//! → {"op":"close","id":2}      ← {"ok":true}
//! → {"op":"home"}              ← {"ok":true}
//! ```
//!
//! La socket est créée en 0600 dans `XDG_RUNTIME_DIR` ; son chemin est donné
//! aux programmes lancés dans le compositeur par `HUBIO_COMPOSITOR_SOCKET`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use smithay::desktop::Window;
use smithay::reexports::calloop::{Interest, Mode, PostAction, generic::Generic};
use smithay::wayland::compositor::with_states;
use smithay::wayland::shell::xdg::XdgToplevelSurfaceData;

use crate::state::Hubio;

/// Identifiant stable d'une fenêtre, rangé dans ses données.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WindowNumber(u64);

static NEXT_WINDOW: AtomicU64 = AtomicU64::new(1);

/// Le numéro d'une fenêtre (attribué à la première demande).
pub fn window_number(window: &Window) -> u64 {
    window
        .user_data()
        .insert_if_missing(|| WindowNumber(NEXT_WINDOW.fetch_add(1, Ordering::Relaxed)));
    window
        .user_data()
        .get::<WindowNumber>()
        .map(|n| n.0)
        .unwrap_or(0)
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ControlRequest {
    List,
    Focus { id: u64 },
    Close { id: u64 },
    Home,
}

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    /// La fenêtre du shell (l'accueil).
    pub home: bool,
    /// Au premier plan.
    pub focused: bool,
}

/// Où mettre la socket : `XDG_RUNTIME_DIR`, sinon le dossier temporaire.
pub fn socket_path(wayland_socket: &std::ffi::OsStr) -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let mut name = std::ffi::OsString::from("hubio-compositor-");
    name.push(wayland_socket);
    name.push(".sock");
    dir.join(name)
}

/// Ouvre la socket de contrôle et la branche sur la boucle d'événements.
pub fn init(state: &mut Hubio) -> Result<()> {
    let path = socket_path(&state.socket_name);
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)
        .with_context(|| format!("socket de contrôle {}", path.display()))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    state
        .loop_handle
        .insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            |_, listener, state| {
                while let Ok((stream, _)) = listener.accept() {
                    if let Err(err) = serve(state, stream) {
                        tracing::debug!(%err, "requête de contrôle abandonnée");
                    }
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|e| anyhow::anyhow!("source de contrôle : {e}"))?;
    tracing::info!(path = %path.display(), "socket de contrôle prête");
    state.control_socket = Some(path);
    Ok(())
}

/// Retire la socket à l'arrêt.
pub fn cleanup(path: &Path) {
    let _ = std::fs::remove_file(path);
}

fn serve(state: &mut Hubio, stream: UnixStream) -> Result<()> {
    stream.set_nonblocking(false)?;
    // Le client est local et attendu : s'il traîne, on abandonne vite plutôt
    // que de geler l'affichage.
    stream.set_read_timeout(Some(Duration::from_millis(200)))?;
    stream.set_write_timeout(Some(Duration::from_millis(200)))?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    let response = match serde_json::from_str::<ControlRequest>(line.trim()) {
        Ok(request) => state.control(request),
        Err(err) => json!({ "ok": false, "error": format!("requête illisible : {err}") }),
    };
    let mut stream = stream;
    writeln!(stream, "{response}")?;
    Ok(())
}

impl Hubio {
    /// Exécute une requête de contrôle et donne la réponse JSON.
    pub fn control(&mut self, request: ControlRequest) -> serde_json::Value {
        match request {
            ControlRequest::List => json!({ "ok": true, "windows": self.window_list() }),
            ControlRequest::Home => {
                self.show_home();
                json!({ "ok": true })
            }
            ControlRequest::Focus { id } => match self.window_by_number(id) {
                Some(window) => {
                    self.space.raise_element(&window, true);
                    self.focus_top();
                    json!({ "ok": true })
                }
                None => json!({ "ok": false, "error": format!("fenêtre inconnue : {id}") }),
            },
            ControlRequest::Close { id } => match self.window_by_number(id) {
                Some(window) => {
                    if let Some(toplevel) = window.toplevel() {
                        toplevel.send_close();
                    }
                    json!({ "ok": true })
                }
                None => json!({ "ok": false, "error": format!("fenêtre inconnue : {id}") }),
            },
        }
    }

    /// Les fenêtres, de la plus ancienne à la plus récente au premier plan.
    pub fn window_list(&self) -> Vec<WindowInfo> {
        let home = self.home_window();
        let top = self.space.elements().next_back().cloned();
        self.space
            .elements()
            .map(|window| {
                let (title, app_id) = window
                    .toplevel()
                    .map(|t| {
                        with_states(t.wl_surface(), |states| {
                            states
                                .data_map
                                .get::<XdgToplevelSurfaceData>()
                                .and_then(|d| d.lock().ok())
                                .map(|d| {
                                    (
                                        d.title.clone().unwrap_or_default(),
                                        d.app_id.clone().unwrap_or_default(),
                                    )
                                })
                                .unwrap_or_default()
                        })
                    })
                    .unwrap_or_default();
                WindowInfo {
                    id: window_number(window),
                    title,
                    app_id,
                    home: Some(window) == home.as_ref(),
                    focused: Some(window) == top.as_ref(),
                }
            })
            .collect()
    }

    fn window_by_number(&self, id: u64) -> Option<Window> {
        self.space
            .elements()
            .find(|w| window_number(w) == id)
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lit_les_requetes() {
        let parse = |s: &str| serde_json::from_str::<ControlRequest>(s).unwrap();
        assert_eq!(parse(r#"{"op":"list"}"#), ControlRequest::List);
        assert_eq!(parse(r#"{"op":"home"}"#), ControlRequest::Home);
        assert_eq!(
            parse(r#"{"op":"focus","id":3}"#),
            ControlRequest::Focus { id: 3 }
        );
        assert_eq!(
            parse(r#"{"op":"close","id":4}"#),
            ControlRequest::Close { id: 4 }
        );
        assert!(serde_json::from_str::<ControlRequest>(r#"{"op":"rm"}"#).is_err());
    }

    #[test]
    fn chemin_de_la_socket() {
        let path = socket_path(std::ffi::OsStr::new("wayland-1"));
        assert!(path.ends_with("hubio-compositor-wayland-1.sock"));
    }
}
