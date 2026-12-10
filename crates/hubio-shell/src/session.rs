//! La session de l'accueil : les apps ouvertes dans le moteur du shell, la
//! socket du compositeur (pour les futures apps Linux invitées) et l'état de
//! la machine pour la barre système.
//!
//! Toutes les apps tournent dans **le même moteur Web** que l'accueil : une
//! WebView par app, chacune à son adresse (`hubio://app/<id>/`) et avec son
//! propre pont (rôle App), donc ses propres droits. (L'origine d'un schéma
//! `hubio://` est opaque : l'isolement vient du pont de chaque WebView, pas
//! de l'origine.) [`Views`] tient la liste
//! des apps ouvertes et celle qui est au premier plan ; le moteur la lit et
//! crée, montre ou ferme les WebViews en conséquence (voir la décision 17).
//!
//! Tout passe par `hubio://shell/…`, que seul l'accueil peut appeler (voir
//! [`crate::bridge`]). Une app n'y a jamais accès.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

/// Une app ouverte dans le moteur du shell.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppView {
    /// Identifiant de la vue (1, 2, …) ; 0 est l'accueil.
    pub id: u64,
    /// L'app (le composant), ex. `org.hubio.notes`.
    pub app_id: String,
    /// Le nom de l'app, pour le basculeur.
    pub title: String,
    /// L'adresse de départ, `hubio://app/<id>/<entrée>`.
    #[serde(skip)]
    pub url: String,
    /// Ouverte comme vue de ce hub : son pont réduit ses droits au hub.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hub: Option<String>,
    /// La ressource ouverte seule (une note du hub), si l'accueil l'a dite.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    /// La boîte du contenu que l'app déclare (où l'on lit ou écrit), en
    /// pixels CSS de sa vue : l'accueil y centre la barre d'intention.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<ContentBox>,
}

/// La colonne où l'on lit ou écrit dans une app, en pixels CSS de sa vue.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ContentBox {
    pub x: f64,
    pub width: f64,
}

/// Ce que le moteur doit faire de ses WebViews.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewCommand {
    /// Créer la WebView de cette app (cachée tant qu'elle n'est pas au premier plan).
    Open(AppView),
    /// Détruire la WebView de cette vue.
    Close(u64),
}

/// La zone où l'accueil affiche les apps, en pixels CSS de sa page.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Viewport {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Default)]
struct ViewsState {
    next_id: u64,
    open: Vec<AppView>,
    /// La vue au premier plan ; `None` = l'accueil.
    focused: Option<u64>,
    commands: VecDeque<ViewCommand>,
    viewport: Option<Viewport>,
}

type Waker = Box<dyn Fn() + Send + Sync>;

/// Les apps ouvertes dans le moteur du shell, partagées entre le pont (qui
/// reçoit les demandes de l'accueil) et le moteur (qui affiche les WebViews).
#[derive(Default)]
pub struct Views {
    state: Mutex<ViewsState>,
    /// Réveille le moteur quand quelque chose change.
    waker: Mutex<Option<Waker>>,
}

impl Views {
    pub fn new() -> Self {
        Self::default()
    }

    /// Le moteur s'inscrit pour être réveillé à chaque changement.
    pub fn set_waker(&self, waker: impl Fn() + Send + Sync + 'static) {
        *self.waker.lock().expect("verrou du réveil") = Some(Box::new(waker));
    }

    fn change<T>(&self, f: impl FnOnce(&mut ViewsState) -> T) -> T {
        let out = f(&mut self.state.lock().expect("verrou des vues"));
        if let Some(wake) = self.waker.lock().expect("verrou du réveil").as_ref() {
            wake();
        }
        out
    }

    fn read<T>(&self, f: impl FnOnce(&ViewsState) -> T) -> T {
        f(&self.state.lock().expect("verrou des vues"))
    }

    /// Ouvre l'app au premier plan, ou ramène devant sa vue si elle est déjà
    /// ouverte. Renvoie l'identifiant de la vue.
    pub fn open(&self, app_id: &str, title: &str, url: &str) -> u64 {
        self.open_in(app_id, None, None, title, url)
    }

    /// Comme [`Views::open`], l'app pouvant être ouverte comme vue d'un hub
    /// (`hub`) sur une ressource (`open`). Une vue par adresse : la même app
    /// seule et dans un hub, ou sur deux notes, fait deux vues.
    pub fn open_in(
        &self,
        app_id: &str,
        hub: Option<&str>,
        open: Option<&str>,
        title: &str,
        url: &str,
    ) -> u64 {
        self.change(|s| {
            if let Some(view) = s
                .open
                .iter()
                .find(|v| v.app_id == app_id && v.url == url)
            {
                s.focused = Some(view.id);
                return view.id;
            }
            s.next_id += 1;
            let view = AppView {
                id: s.next_id,
                app_id: app_id.to_owned(),
                title: title.to_owned(),
                url: url.to_owned(),
                hub: hub.map(str::to_owned),
                open: open.map(str::to_owned),
                content: None,
            };
            s.commands.push_back(ViewCommand::Open(view.clone()));
            s.open.push(view);
            s.focused = Some(s.next_id);
            s.next_id
        })
    }

    /// Met la vue `id` au premier plan ; faux si elle n'existe pas.
    pub fn focus(&self, id: u64) -> bool {
        self.change(|s| {
            let found = s.open.iter().any(|v| v.id == id);
            if found {
                s.focused = Some(id);
            }
            found
        })
    }

    /// Ramène l'accueil devant (les apps restent ouvertes, cachées).
    pub fn home(&self) {
        self.change(|s| s.focused = None);
    }

    /// Alt+Tab : l'app suivante (dans l'ordre d'ouverture), en revenant à
    /// l'accueil après la dernière.
    pub fn next(&self) {
        self.change(|s| {
            let ids: Vec<u64> = s.open.iter().map(|v| v.id).collect();
            s.focused = match s.focused.and_then(|f| ids.iter().position(|i| *i == f)) {
                None => ids.first().copied(),
                Some(i) => ids.get(i + 1).copied(),
            };
        });
    }

    /// Ferme la vue `id` ; faux si elle n'existe pas. L'accueil revient devant
    /// si c'était l'app du premier plan.
    pub fn close(&self, id: u64) -> bool {
        self.change(|s| {
            let Some(i) = s.open.iter().position(|v| v.id == id) else {
                return false;
            };
            s.open.remove(i);
            if s.focused == Some(id) {
                s.focused = None;
            }
            s.commands.push_back(ViewCommand::Close(id));
            true
        })
    }

    /// Ferme l'app du premier plan, s'il y en a une.
    pub fn close_focused(&self) {
        if let Some(id) = self.focused() {
            self.close(id);
        }
    }

    /// L'app de la vue `id` déclare la boîte de son contenu. Ne réveille pas
    /// le moteur : seul l'accueil la lit, à son prochain sondage.
    pub fn set_content_box(&self, id: u64, content: ContentBox) -> bool {
        let mut s = self.state.lock().expect("verrou des vues");
        match s.open.iter_mut().find(|v| v.id == id) {
            Some(v) => {
                v.content = Some(content);
                true
            }
            None => false,
        }
    }

    /// L'accueil dit où il affiche les apps (pixels CSS de sa page).
    pub fn set_viewport(&self, viewport: Viewport) {
        self.change(|s| s.viewport = Some(viewport));
    }

    pub fn viewport(&self) -> Option<Viewport> {
        self.read(|s| s.viewport)
    }

    pub fn focused(&self) -> Option<u64> {
        self.read(|s| s.focused)
    }

    pub fn list(&self) -> Vec<AppView> {
        self.read(|s| s.open.clone())
    }

    /// Les commandes en attente, pour le moteur.
    pub fn take_commands(&self) -> Vec<ViewCommand> {
        self.state
            .lock()
            .expect("verrou des vues")
            .commands
            .drain(..)
            .collect()
    }

    /// La liste des fenêtres pour le basculeur : l'accueil (id 0), puis les
    /// apps, au format de la socket du compositeur.
    pub fn windows_json(&self) -> Vec<Value> {
        self.read(|s| {
            std::iter::once(json!({
                "id": 0, "title": "Hubio", "app_id": "org.hubio.shell",
                "home": true, "focused": s.focused.is_none(),
            }))
            .chain(s.open.iter().map(|v| {
                json!({
                    "id": v.id, "title": v.title, "app_id": v.app_id,
                    "home": false, "focused": s.focused == Some(v.id),
                    "hub": v.hub, "open": v.open, "content": v.content,
                })
            }))
            .collect()
        })
    }
}

/// Client de la socket de contrôle du compositeur (`HUBIO_COMPOSITOR_SOCKET`).
#[derive(Debug, Clone)]
pub struct Compositor {
    socket: Option<PathBuf>,
}

impl Compositor {
    pub fn from_env() -> Self {
        Self {
            socket: std::env::var_os("HUBIO_COMPOSITOR_SOCKET").map(PathBuf::from),
        }
    }

    pub fn none() -> Self {
        Self { socket: None }
    }

    /// Envoie une requête ; `None` si le shell ne tourne pas dans le
    /// compositeur Hubio (sous WSL en fenêtre, par exemple).
    pub fn request(&self, request: &Value) -> Option<Result<Value, String>> {
        let socket = self.socket.as_ref()?;
        Some(send(socket, request))
    }
}

fn send(socket: &Path, request: &Value) -> Result<Value, String> {
    let mut stream =
        UnixStream::connect(socket).map_err(|e| format!("compositeur injoignable : {e}"))?;
    let timeout = Some(Duration::from_millis(500));
    stream
        .set_read_timeout(timeout)
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(timeout)
        .map_err(|e| e.to_string())?;
    writeln!(stream, "{request}").map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(&stream)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&line).map_err(|e| format!("réponse du compositeur illisible : {e}"))
}

/// L'état de la machine affiché dans la barre système.
#[derive(Debug, Serialize, PartialEq)]
pub struct SystemInfo {
    pub hostname: String,
    pub uptime_s: u64,
    pub network: Network,
    pub battery: Option<Battery>,
    /// Le shell tourne-t-il dans le compositeur Hubio (fenêtres gérées) ?
    pub compositor: bool,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Network {
    /// `wifi`, `ethernet` ou `none` : la meilleure connexion active.
    pub kind: &'static str,
    /// Le nom de l'interface active (ex. `wlan0`).
    pub interface: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

impl SystemInfo {
    pub fn read(compositor: bool) -> Self {
        Self::read_from(Path::new("/"), compositor)
    }

    /// Lit l'état sous `root` (`/` en vrai ; un dossier de test sinon).
    pub fn read_from(root: &Path, compositor: bool) -> Self {
        let read = |p: &str| std::fs::read_to_string(root.join(p)).ok();
        let hostname = read("proc/sys/kernel/hostname")
            .or_else(|| read("etc/hostname"))
            .map(|h| h.trim().to_owned())
            .unwrap_or_else(|| "hubio".to_owned());
        let uptime_s = read("proc/uptime")
            .and_then(|u| u.split('.').next().and_then(|s| s.parse().ok()))
            .unwrap_or(0);
        Self {
            hostname,
            uptime_s,
            network: network(&root.join("sys/class/net")),
            battery: battery(&root.join("sys/class/power_supply")),
            compositor,
        }
    }
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    paths.sort();
    paths
}

fn network(dir: &Path) -> Network {
    let mut best: Option<(&'static str, String)> = None;
    for path in entries(dir) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name == "lo" {
            continue;
        }
        let state = std::fs::read_to_string(path.join("operstate")).unwrap_or_default();
        if state.trim() != "up" {
            continue;
        }
        // Les interfaces virtuelles (ponts, conteneurs) ne comptent pas.
        if !path.join("device").exists() {
            continue;
        }
        let kind = if path.join("wireless").exists() || path.join("phy80211").exists() {
            "wifi"
        } else {
            "ethernet"
        };
        // Un câble passe avant le Wi-Fi.
        if best
            .as_ref()
            .is_none_or(|(k, _)| *k == "wifi" && kind == "ethernet")
        {
            best = Some((kind, name));
        }
    }
    match best {
        Some((kind, name)) => Network {
            kind,
            interface: Some(name),
        },
        None => Network {
            kind: "none",
            interface: None,
        },
    }
}

fn battery(dir: &Path) -> Option<Battery> {
    entries(dir).into_iter().find_map(|path| {
        let kind = std::fs::read_to_string(path.join("type")).ok()?;
        if kind.trim() != "Battery" {
            return None;
        }
        let percent = std::fs::read_to_string(path.join("capacity"))
            .ok()?
            .trim()
            .parse::<u8>()
            .ok()?;
        let status = std::fs::read_to_string(path.join("status")).unwrap_or_default();
        Some(Battery {
            percent: percent.min(100),
            charging: matches!(status.trim(), "Charging" | "Full"),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, path: &str, content: &str) {
        let full = root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, content).unwrap();
    }

    #[test]
    fn lit_l_etat_de_la_machine() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        write(r, "proc/sys/kernel/hostname", "atelier\n");
        write(r, "proc/uptime", "3600.42 100.0\n");
        write(r, "sys/class/net/lo/operstate", "unknown\n");
        write(r, "sys/class/net/wlan0/operstate", "up\n");
        write(r, "sys/class/net/wlan0/wireless/x", "");
        write(r, "sys/class/net/wlan0/device/x", "");
        write(r, "sys/class/net/docker0/operstate", "up\n");
        write(r, "sys/class/power_supply/AC/type", "Mains\n");
        write(r, "sys/class/power_supply/BAT0/type", "Battery\n");
        write(r, "sys/class/power_supply/BAT0/capacity", "87\n");
        write(r, "sys/class/power_supply/BAT0/status", "Discharging\n");

        let info = SystemInfo::read_from(r, true);
        assert_eq!(info.hostname, "atelier");
        assert_eq!(info.uptime_s, 3600);
        assert_eq!(
            info.network,
            Network {
                kind: "wifi",
                interface: Some("wlan0".into())
            }
        );
        assert_eq!(
            info.battery,
            Some(Battery {
                percent: 87,
                charging: false
            })
        );

        // Un câble branché passe avant le Wi-Fi.
        write(r, "sys/class/net/enp1s0/operstate", "up\n");
        write(r, "sys/class/net/enp1s0/device/x", "");
        let info = SystemInfo::read_from(r, false);
        assert_eq!(info.network.kind, "ethernet");
    }

    #[test]
    fn machine_sans_reseau_ni_batterie() {
        let root = tempfile::tempdir().unwrap();
        let info = SystemInfo::read_from(root.path(), false);
        assert_eq!(info.hostname, "hubio");
        assert_eq!(info.network.kind, "none");
        assert_eq!(info.battery, None);
    }

    #[test]
    fn les_apps_dans_le_moteur_du_shell() {
        let views = Views::new();
        assert_eq!(views.focused(), None);
        let notes = views.open(
            "org.hubio.notes",
            "Notes",
            "hubio://app/org.hubio.notes/index.html",
        );
        let hello = views.open(
            "org.hubio.hello",
            "Bonjour",
            "hubio://app/org.hubio.hello/index.html",
        );
        assert_eq!((notes, hello), (1, 2));
        assert_eq!(views.focused(), Some(hello));
        // Rouvrir une app déjà ouverte (même adresse) la ramène devant, sans
        // nouvelle vue.
        assert_eq!(
            views.open("org.hubio.notes", "Notes", "hubio://app/org.hubio.notes/index.html"),
            notes
        );
        assert_eq!(views.focused(), Some(notes));
        let commands = views.take_commands();
        assert_eq!(commands.len(), 2);
        assert!(matches!(&commands[0], ViewCommand::Open(v) if v.app_id == "org.hubio.notes"));
        assert!(views.take_commands().is_empty());

        // Alt+Tab : Notes → Bonjour → accueil → Notes.
        views.next();
        assert_eq!(views.focused(), Some(hello));
        views.next();
        assert_eq!(views.focused(), None);
        views.next();
        assert_eq!(views.focused(), Some(notes));

        let windows = views.windows_json();
        assert_eq!(windows.len(), 3);
        assert_eq!(windows[0]["home"], true);
        assert_eq!(windows[1]["focused"], true);

        views.home();
        assert_eq!(views.focused(), None);
        assert!(views.focus(hello));
        assert!(!views.focus(99));
        assert!(views.close(hello));
        assert_eq!(views.focused(), None, "l'accueil revient devant");
        assert!(!views.close(hello));
        assert_eq!(views.take_commands(), vec![ViewCommand::Close(hello)]);
        assert_eq!(views.list().len(), 1);
    }

    #[test]
    fn le_moteur_est_reveille() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let views = Views::new();
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        views.set_waker(move || {
            c.fetch_add(1, Ordering::SeqCst);
        });
        views.open("org.hubio.notes", "Notes", "u");
        views.home();
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn sans_compositeur() {
        assert!(Compositor::none().request(&json!({"op":"list"})).is_none());
    }
}
