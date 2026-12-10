//! La session de l'accueil : lancer une app dans sa propre fenêtre, parler au
//! compositeur (liste des fenêtres, basculer, fermer) et lire l'état de la
//! machine pour la barre système.
//!
//! Tout passe par `hubio://shell/…`, que seul l'accueil peut appeler (voir
//! [`crate::bridge`]). Une app n'y a jamais accès.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use hubio_manifest::{Kind, Manifest};
use serde::Serialize;
use serde_json::{Value, json};

/// De quoi relancer `hubio-shell` pour une app : le même binaire, le même
/// moteur, le même dossier de composants.
#[derive(Debug, Clone)]
pub struct Launcher {
    pub exe: PathBuf,
    pub engine: String,
    pub components_root: PathBuf,
    /// La socket du cœur, transmise à l'app pour ses outils (`hubio://api/`).
    pub socket: Option<PathBuf>,
    /// Le dossier des apps générées par les agents (`--user-apps`).
    pub user_apps: Option<PathBuf>,
}

impl Launcher {
    /// La commande qui ouvre l'app `manifest` dans une nouvelle fenêtre.
    pub fn command(&self, manifest: &Manifest) -> Command {
        let id = manifest.id.as_str();
        let mut command = Command::new(&self.exe);
        command
            .arg("--engine")
            .arg(&self.engine)
            .arg("--components")
            .arg(&self.components_root)
            .arg("--app")
            .arg(id)
            .arg("--url")
            .arg(format!("hubio://app/{id}/{}", manifest.entry))
            .stdin(Stdio::null());
        if let Some(socket) = &self.socket {
            command.arg("--socket").arg(socket);
        }
        if let Some(dir) = &self.user_apps {
            command.arg("--user-apps").arg(dir);
        }
        command
    }

    /// Lance l'app `id` ; renvoie le pid de sa fenêtre.
    pub fn launch(&self, id: &str) -> Result<u32, String> {
        if id.parse::<hubio_manifest::ComponentId>().is_err() {
            return Err(format!("identifiant de composant invalide : {id}"));
        }
        let dir = crate::bridge::find_app_dir(id, &self.components_root, self.user_apps.as_deref())
            .ok_or_else(|| format!("app {id} introuvable"))?;
        let manifest = Manifest::from_path(dir.join("hubio.toml"))
            .map_err(|e| format!("manifeste de {id} illisible : {e}"))?;
        if manifest.kind != Kind::App {
            return Err(format!("{id} n'est pas une app"));
        }
        let mut child = self
            .command(&manifest)
            .spawn()
            .map_err(|e| format!("lancement de {id} : {e}"))?;
        let pid = child.id();
        // On attend la fin de l'app dans un fil à part, pour ne pas laisser de
        // processus zombie.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(pid)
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

/// Réponse vide quand il n'y a pas de compositeur : l'accueil masque alors le
/// basculeur.
pub fn no_windows() -> Value {
    json!({ "ok": true, "available": false, "windows": [] })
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
    fn commande_de_lancement() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let launcher = Launcher {
            exe: "/usr/bin/hubio-shell".into(),
            engine: "servo".into(),
            components_root: repo.join("components"),
            socket: Some("/run/hubio/hubio.sock".into()),
            user_apps: None,
        };
        let manifest =
            Manifest::from_path(repo.join("components/org.hubio.hello/hubio.toml")).unwrap();
        let command = launcher.command(&manifest);
        let args: Vec<String> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.windows(2).any(|w| w == ["--app", "org.hubio.hello"]));
        assert!(
            args.windows(2)
                .any(|w| w == ["--url", "hubio://app/org.hubio.hello/index.html"])
        );
        // L'app reçoit la socket du cœur, pour ses outils (hubio://api/).
        assert!(
            args.windows(2)
                .any(|w| w == ["--socket", "/run/hubio/hubio.sock"])
        );
        // Un agent ou un identifiant douteux ne se lance pas.
        assert!(launcher.launch("org.hubio.file-sorter").is_err());
        assert!(launcher.launch("../etc").is_err());
    }

    #[test]
    fn sans_compositeur() {
        assert!(Compositor::none().request(&json!({"op":"list"})).is_none());
    }
}
