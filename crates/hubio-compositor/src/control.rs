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
//! → {"op":"native_apps"}       ← {"ok":true,"apps":[{"id":"com.valvesoftware.Steam","name":"Steam","running":false}]}
//! → {"op":"launch_native","id":"com.valvesoftware.Steam"}  ← {"ok":true,"pid":1234}
//! → {"op":"shortcuts","bindings":{"search":["Ctrl+Space","Super+K"],…}}  ← {"ok":true}
//! ```
//!
//! `launch_native` ne lance qu'une app déclarée par le système (voir
//! `native.rs`) : la commande vient du fichier de l'app, jamais de la requête.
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
    Focus {
        id: u64,
    },
    Close {
        id: u64,
    },
    Home,
    /// Locks the session (`--lock`).
    Lock,
    NativeApps,
    LaunchNative {
        id: String,
        /// Une URL à ouvrir dans l'app (ex. `steam://rungameid/620`) : elle
        /// doit être une de celles que le fichier de l'app déclare.
        #[serde(default)]
        url: Option<String>,
    },
    /// Les raccourcis de Settings › Shortcuts, envoyés par le shell quand
    /// ils changent : chaque action (`search`, `home`…) et ses combinaisons.
    Shortcuts {
        bindings: std::collections::BTreeMap<String, Vec<String>>,
    },
}

/// Ce qu'a fait `launch_native`.
enum Launched {
    Started(u32),
    /// Elle tournait déjà : sa fenêtre est revenue devant.
    Raised,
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
        // Locked: nothing changes what is behind the lock screen.
        if self.locked.is_some() && request != ControlRequest::Lock {
            return json!({ "ok": false, "error": "the session is locked" });
        }
        match request {
            ControlRequest::Lock => {
                if self.lock_session() {
                    json!({ "ok": true })
                } else {
                    json!({ "ok": false, "error": "no lock screen program" })
                }
            }
            ControlRequest::List => json!({ "ok": true, "windows": self.window_list() }),
            ControlRequest::Shortcuts { bindings } => {
                self.keymap = hubio_protocol::shortcuts::Keymap { bindings };
                json!({ "ok": true })
            }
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
            ControlRequest::NativeApps => {
                let mut apps = Vec::new();
                for app in self.native_apps.clone() {
                    let mut value = serde_json::to_value(&app).unwrap_or_default();
                    value["running"] = json!(self.native_running.is_running(&app.id));
                    apps.push(value);
                }
                json!({ "ok": true, "apps": apps })
            }
            ControlRequest::LaunchNative { id, url } => {
                match self.launch_native(&id, url.as_deref()) {
                    Ok(Launched::Started(pid)) => json!({ "ok": true, "pid": pid }),
                    Ok(Launched::Raised) => json!({ "ok": true, "already": true }),
                    Err(err) => json!({ "ok": false, "error": err }),
                }
            }
        }
    }

    /// Lance une app Linux déclarée par le système. Déjà lancée : on ramène
    /// sa fenêtre devant plutôt que d'en ouvrir une seconde.
    ///
    /// Avec `url` : si l'app tourne, sa commande `forward` lui passe l'URL
    /// (dans le même bac à sable) ; sinon l'app démarre avec l'URL.
    fn launch_native(&mut self, id: &str, url: Option<&str>) -> Result<Launched, String> {
        let mut app = self
            .native_apps
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .ok_or_else(|| format!("app Linux inconnue : {id}"))?;
        if let Some(url) = url
            && !app.accepts(url)
        {
            return Err(format!("{} n'ouvre pas cette URL", app.name));
        }
        if let Some(pid) = self.native_running.pid(&app.id) {
            let window = self
                .space
                .elements()
                .rfind(|w| {
                    self.window_pid(w)
                        .and_then(|p| u32::try_from(p).ok())
                        .is_some_and(|p| crate::native::descends_from(p, pid))
                })
                .cloned();
            let starting = self
                .native_running
                .started(&app.id)
                .is_some_and(|t| t < crate::native::START_TIMEOUT);
            if let Some(url) = url
                && (window.is_some() || starting)
            {
                // La fenêtre (gamescope) paraît bien avant que Steam écoute :
                // passée trop tôt, l'URL lancerait un second Steam hors de
                // gamescope. On attend que l'app tourne depuis un moment.
                let ready = self
                    .native_running
                    .started(&app.id)
                    .is_some_and(|t| t >= crate::native::FORWARD_DELAY);
                if !ready {
                    return Err(format!("{} démarre, réessaie dans un instant", app.name));
                }
                self.forward_url(&app, url)?;
            }
            if let Some(window) = window {
                self.space.raise_element(&window, true);
                self.focus_top();
                return Ok(Launched::Raised);
            }
            if starting {
                // L'URL attend que l'app soit prête ; sans URL, rien à faire.
                return match url {
                    Some(_) => Ok(Launched::Raised),
                    None => Err(format!("{} démarre déjà", app.name)),
                };
            }
            // Toujours pas de fenêtre après un long moment : bloquée, on relance.
            tracing::warn!(id = %app.id, "app Linux sans fenêtre depuis trop longtemps : relancée");
            self.native_running.kill(&app.id);
            self.native_running.kill(&format!("{}#url", app.id));
        }
        if let Some(url) = url {
            let mut exec = app.exec.clone();
            exec.push(url.to_string());
            app = app.with_exec(exec);
        }
        let child = self.spawn_native(&app)?;
        let pid = child.id();
        tracing::info!(%id, pid, "app Linux lancée");
        self.native_running.push(app.id, child);
        Ok(Launched::Started(pid))
    }

    /// Passe une URL à l'app qui tourne, par sa commande `forward`.
    fn forward_url(&mut self, app: &crate::native::NativeApp, url: &str) -> Result<(), String> {
        let mut exec = app.forward.clone();
        exec.push(url.to_string());
        let child = self.spawn_native(&app.with_exec(exec))?;
        // Un seul passage d'URL à la fois par app ; il se termine seul.
        let key = format!("{}#url", app.id);
        self.native_running.kill(&key);
        self.native_running.push(key, child);
        Ok(())
    }

    /// Démarre la commande de l'app dans bubblewrap (sockets de Hubio cachées).
    fn spawn_native(&self, app: &crate::native::NativeApp) -> Result<std::process::Child, String> {
        let bwrap = crate::native::find_bwrap()
            .ok_or("bubblewrap (bwrap) manque : les apps Linux ne se lancent pas sans lui")?;
        let hidden = crate::native::Hidden::for_session(self.control_socket.as_deref());
        let mut command = crate::native::sandboxed_command(app, &hidden, &bwrap);
        crate::prepare_child(&mut command, self);
        // prepare_child donne la socket de contrôle : pas à une app Linux.
        command.env_remove("HUBIO_COMPOSITOR_SOCKET");
        command.stdin(std::process::Stdio::null());
        command
            .spawn()
            .map_err(|e| format!("lancement de {} : {e}", app.name))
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
    fn reads_requests() {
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
        assert_eq!(parse(r#"{"op":"native_apps"}"#), ControlRequest::NativeApps);
        assert_eq!(
            parse(r#"{"op":"launch_native","id":"a.b"}"#),
            ControlRequest::LaunchNative {
                id: "a.b".into(),
                url: None
            }
        );
        assert_eq!(
            parse(r#"{"op":"launch_native","id":"a.b","url":"steam://rungameid/1"}"#),
            ControlRequest::LaunchNative {
                id: "a.b".into(),
                url: Some("steam://rungameid/1".into())
            }
        );
        // Pas de commande dans la requête : seul l'identifiant compte.
        assert!(serde_json::from_str::<ControlRequest>(r#"{"op":"launch_native"}"#).is_err());
        assert!(serde_json::from_str::<ControlRequest>(r#"{"op":"rm"}"#).is_err());
    }

    #[test]
    fn socket_path_is_derived() {
        let path = socket_path(std::ffi::OsStr::new("wayland-1"));
        assert!(path.ends_with("hubio-compositor-wayland-1.sock"));
    }
}
