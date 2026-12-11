//! Les apps Linux livrées avec le système (ex. Steam dans gamescope), que le
//! shell peut lancer dans le compositeur.
//!
//! La liste est fermée : un fichier TOML par app dans un dossier du système
//! (`--native-apps`, `/usr/share/hubio/native-apps` dans l'image). Le shell
//! ne donne qu'un identifiant ; la commande lancée vient toujours de ces
//! fichiers, jamais de la requête.
//!
//! ```toml
//! id = "com.valvesoftware.Steam"
//! name = "Steam"
//! description = "Jeux Steam, dans gamescope"
//! exec = ["gamescope", "--backend", "wayland", "-f", "-e", "--", "steam", "-gamepadui"]
//! # Facultatif :
//! icon = "/usr/share/hubio/native-apps/steam.svg"
//! category = "games"
//! [env]
//! SDL_VIDEODRIVER = "wayland"
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Une app Linux déclarée par le système.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NativeApp {
    /// Identifiant (nom de domaine inversé), unique.
    pub id: String,
    /// Nom affiché.
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Le programme et ses arguments. Jamais passé à un shell.
    #[serde(skip_serializing)]
    pub exec: Vec<String>,
    /// Image de l'icône (chemin absolu), si l'app en a une.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<PathBuf>,
    /// Rangement dans l'interface : `games`, ou rien.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Variables d'environnement en plus.
    #[serde(default, skip_serializing)]
    pub env: BTreeMap<String, String>,
    /// Les URL que l'app sait ouvrir : un de ces préfixes suivi d'un nombre
    /// seulement (ex. `steam://rungameid/` pour lancer un jeu). L'URL
    /// s'ajoute à la fin de `exec` si l'app ne tourne pas encore.
    #[serde(default, skip_serializing)]
    pub urls: Vec<String>,
    /// La commande qui passe une URL à l'app qui tourne déjà (ex. `steam`,
    /// qui la transmet à l'instance lancée) ; l'URL s'ajoute à la fin.
    #[serde(default, skip_serializing)]
    pub forward: Vec<String>,
}

/// Un identifiant d'app acceptable : lettres, chiffres, `.`, `-`, `_`.
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

impl NativeApp {
    fn check(&self) -> Result<(), String> {
        if !valid_id(&self.id) {
            return Err(format!("identifiant invalide : {:?}", self.id));
        }
        if self.name.trim().is_empty() {
            return Err("nom vide".into());
        }
        match self.exec.first() {
            None => return Err("exec vide".into()),
            Some(program) if program.trim().is_empty() => return Err("programme vide".into()),
            Some(_) => {}
        }
        if let Some(icon) = &self.icon
            && !icon.is_absolute()
        {
            return Err("icon doit être un chemin absolu".into());
        }
        if !self.urls.is_empty() && self.forward.first().is_none_or(|p| p.trim().is_empty()) {
            return Err("urls sans forward".into());
        }
        if self.urls.iter().any(|u| !u.contains("://")) {
            return Err("urls : un préfixe d'URL attendu (schéma://…)".into());
        }
        Ok(())
    }

    /// L'URL est-elle une de celles que l'app sait ouvrir ? Un préfixe déclaré
    /// suivi d'un nombre, rien d'autre : pas d'option, pas de chemin.
    pub fn accepts(&self, url: &str) -> bool {
        self.urls.iter().any(|prefix| {
            url.strip_prefix(prefix.as_str()).is_some_and(|rest| {
                !rest.is_empty() && rest.len() <= 12 && rest.bytes().all(|b| b.is_ascii_digit())
            })
        })
    }

    /// La même app, lancée avec une autre commande (pour une URL).
    pub fn with_exec(&self, exec: Vec<String>) -> Self {
        Self {
            exec,
            ..self.clone()
        }
    }
}

/// Lit toutes les apps d'un dossier (`*.toml`), triées par nom. Un fichier
/// illisible est ignoré avec un avertissement ; un identifiant en double
/// aussi (le premier dans l'ordre des noms de fichier gagne).
pub fn load_dir(dir: &Path) -> Vec<NativeApp> {
    let mut files: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect(),
        Err(err) => {
            tracing::warn!(dir = %dir.display(), %err, "dossier des apps Linux illisible");
            return Vec::new();
        }
    };
    files.sort();
    let mut apps: Vec<NativeApp> = Vec::new();
    for file in files {
        let parsed = std::fs::read_to_string(&file)
            .map_err(|e| e.to_string())
            .and_then(|text| toml::from_str::<NativeApp>(&text).map_err(|e| e.to_string()))
            .and_then(|app| app.check().map(|()| app));
        match parsed {
            Ok(app) if apps.iter().any(|a| a.id == app.id) => {
                tracing::warn!(file = %file.display(), id = %app.id, "app Linux en double, ignorée");
            }
            Ok(app) => apps.push(app),
            Err(err) => tracing::warn!(file = %file.display(), %err, "app Linux ignorée"),
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Délai laissé à une app Linux pour ouvrir sa fenêtre. Au-delà, une app lancée
/// sans fenêtre est tenue pour bloquée : un nouveau lancement la tue et la relance.
pub const START_TIMEOUT: Duration = Duration::from_secs(30);

/// Délai avant de passer une URL à une app qui vient de démarrer (`forward`) :
/// sa fenêtre paraît avant qu'elle n'écoute (Steam dans gamescope).
pub const FORWARD_DELAY: Duration = Duration::from_secs(20);

/// Ce qu'une app Linux ne doit pas voir : les sockets de Hubio. Le cœur
/// reconnaît l'utilisateur au compte du processus (SO_PEERCRED) ; une app Linux
/// tourne sous ce même compte, donc elle ne doit pas pouvoir joindre le cœur ni
/// la socket de contrôle du compositeur.
pub struct Hidden {
    /// Dossiers remplacés par un dossier vide.
    pub dirs: Vec<PathBuf>,
    /// Fichiers (sockets) remplacés par /dev/null.
    pub files: Vec<PathBuf>,
}

impl Hidden {
    /// Ce qu'il faut cacher dans cette session : /run/hubio (sockets du cœur et
    /// des services), le dossier de HUBIO_SOCKET s'il est ailleurs, et la socket
    /// de contrôle du compositeur.
    pub fn for_session(control_socket: Option<&Path>) -> Self {
        let mut dirs = vec![PathBuf::from("/run/hubio")];
        if let Some(socket) = std::env::var_os("HUBIO_SOCKET").map(PathBuf::from)
            && let Some(parent) = socket.parent().filter(|p| !p.as_os_str().is_empty())
            && !dirs.iter().any(|d| parent.starts_with(d))
        {
            dirs.push(parent.to_path_buf());
        }
        let files = control_socket.map(Path::to_path_buf).into_iter().collect();
        Self { dirs, files }
    }
}

/// La commande qui lance l'app dans bubblewrap : tout le système reste visible
/// (pilotes, Steam, jeux, /dev pour les manettes et le GPU), sauf les sockets
/// de Hubio. Ce n'est pas un bac à sable complet : c'est le minimum pour que
/// l'app ne parle pas au cœur au nom de l'utilisateur.
pub fn sandboxed_command(app: &NativeApp, hidden: &Hidden, bwrap: &Path) -> Command {
    let mut command = Command::new(bwrap);
    command.args(["--dev-bind", "/", "/"]);
    for dir in hidden.dirs.iter().filter(|d| d.is_dir()) {
        command.arg("--tmpfs").arg(dir);
    }
    for file in hidden.files.iter().filter(|f| f.exists()) {
        command.args(["--ro-bind", "/dev/null"]).arg(file);
    }
    command.args(["--die-with-parent", "--"]);
    command.args(&app.exec);
    command.envs(&app.env);
    command.env_remove("HUBIO_SOCKET");
    command.env_remove("HUBIO_COMPOSITOR_SOCKET");
    command
}

/// Cherche bwrap dans le PATH.
pub fn find_bwrap() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join("bwrap"))
        .find(|candidate| candidate.is_file())
}

/// Le parent d'un processus, lu dans /proc.
fn parent_pid(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Le nom peut contenir des espaces et des parenthèses : on part de la dernière.
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// `pid` est-il `ancestor` ou un de ses descendants ? (gamescope, Steam, le jeu…
/// la fenêtre vient souvent d'un petit-enfant du processus lancé.)
pub fn descends_from(pid: u32, ancestor: u32) -> bool {
    let mut current = pid;
    for _ in 0..64 {
        if current == ancestor {
            return true;
        }
        match parent_pid(current) {
            Some(parent) if parent != 0 && parent != current => current = parent,
            _ => return false,
        }
    }
    false
}

/// Les apps Linux lancées, pour les attendre (pas de processus zombie).
#[derive(Default)]
pub struct Running {
    children: Vec<(String, Child, Instant)>,
}

impl Running {
    pub fn push(&mut self, id: String, child: Child) {
        self.children.push((id, child, Instant::now()));
    }

    /// Ramasse les apps terminées.
    pub fn reap(&mut self) {
        self.children
            .retain_mut(|(id, child, _)| match child.try_wait() {
                Ok(Some(status)) => {
                    tracing::info!(%id, %status, "app Linux terminée");
                    false
                }
                Ok(None) => true,
                Err(_) => false,
            });
    }

    /// L'app tourne-t-elle encore ?
    pub fn is_running(&mut self, id: &str) -> bool {
        self.pid(id).is_some()
    }

    /// Le processus de l'app, si elle tourne.
    pub fn pid(&mut self, id: &str) -> Option<u32> {
        self.reap();
        self.children
            .iter()
            .find(|(i, _, _)| i == id)
            .map(|(_, child, _)| child.id())
    }

    /// Depuis quand l'app tourne.
    pub fn started(&self, id: &str) -> Option<Duration> {
        self.children
            .iter()
            .find(|(i, _, _)| i == id)
            .map(|(_, _, at)| at.elapsed())
    }

    /// Arrête l'app (bwrap --die-with-parent emporte ses enfants).
    pub fn kill(&mut self, id: &str) {
        self.children.retain_mut(|(i, child, _)| {
            if i != id {
                return true;
            }
            let _ = child.kill();
            let _ = child.wait();
            false
        });
    }

    /// Arrête toutes les apps, à la sortie du compositeur.
    pub fn kill_all(&mut self) {
        for (_, child, _) in &mut self.children {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.children.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, text: &str) {
        std::fs::write(dir.join(name), text).unwrap();
    }

    #[test]
    fn lit_les_apps_valides_et_ignore_le_reste() {
        let dir = std::env::temp_dir().join(format!("hubio-native-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write(
            &dir,
            "steam.toml",
            r#"id = "com.valvesoftware.Steam"
name = "Steam"
exec = ["gamescope", "--", "steam"]
category = "games"
[env]
A = "b"
"#,
        );
        write(&dir, "vide.toml", "id = \"x.y\"\nname = \"X\"\nexec = []\n");
        write(
            &dir,
            "id.toml",
            "id = \"a b\"\nname = \"X\"\nexec = [\"x\"]\n",
        );
        write(
            &dir,
            "inconnu.toml",
            "id = \"a.b\"\nname = \"X\"\nexec = [\"x\"]\nshell = true\n",
        );
        write(
            &dir,
            "icone.toml",
            "id = \"a.c\"\nname = \"X\"\nexec = [\"x\"]\nicon = \"rel.svg\"\n",
        );
        write(
            &dir,
            "zz-double.toml",
            "id = \"com.valvesoftware.Steam\"\nname = \"Autre\"\nexec = [\"y\"]\n",
        );
        write(&dir, "notes.txt", "pas du toml");
        let apps = load_dir(&dir);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "Steam");
        assert_eq!(apps[0].exec, ["gamescope", "--", "steam"]);
        assert_eq!(apps[0].env.get("A").map(String::as_str), Some("b"));
        // La commande ne sort jamais vers le shell.
        let json = serde_json::to_value(&apps[0]).unwrap();
        assert!(json.get("exec").is_none() && json.get("env").is_none());
        assert_eq!(json["category"], "games");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn la_commande_cache_les_sockets_de_hubio() {
        let dir = std::env::temp_dir().join(format!("hubio-hidden-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let control = dir.join("ctl.sock");
        std::fs::write(&control, "").unwrap();
        let app = NativeApp {
            id: "a.b".into(),
            name: "A".into(),
            description: String::new(),
            exec: vec!["jeu".into(), "--x".into()],
            icon: None,
            category: None,
            env: BTreeMap::from([("HUBIO_SOCKET".into(), "/run/hubio/hubio.sock".into())]),
            urls: vec![],
            forward: vec![],
        };
        let hidden = Hidden {
            dirs: vec![dir.clone(), dir.join("absent")],
            files: vec![control.clone(), dir.join("absent.sock")],
        };
        let command = sandboxed_command(&app, &hidden, Path::new("/usr/bin/bwrap"));
        let args: Vec<String> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let d = dir.to_string_lossy().into_owned();
        let c = control.to_string_lossy().into_owned();
        assert_eq!(
            args,
            [
                "--dev-bind",
                "/",
                "/",
                "--tmpfs",
                &d,
                "--ro-bind",
                "/dev/null",
                &c,
                "--die-with-parent",
                "--",
                "jeu",
                "--x"
            ]
        );
        // Même déclarée par le fichier, la socket du cœur ne passe pas.
        assert!(
            command
                .get_envs()
                .any(|(k, v)| k == "HUBIO_SOCKET" && v.is_none())
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn urls_acceptees() {
        let app = NativeApp {
            id: "s".into(),
            name: "S".into(),
            description: String::new(),
            exec: vec!["s".into()],
            icon: None,
            category: None,
            env: BTreeMap::new(),
            urls: vec!["steam://rungameid/".into()],
            forward: vec!["steam".into()],
        };
        assert!(app.check().is_ok());
        assert!(app.accepts("steam://rungameid/620"));
        for bad in [
            "steam://rungameid/",
            "steam://rungameid/620 -x",
            "steam://rungameid/62a",
            "steam://install/620",
            "steam://rungameid/1234567890123",
        ] {
            assert!(!app.accepts(bad), "{bad}");
        }
        let sans_forward = NativeApp {
            forward: vec![],
            ..app.clone()
        };
        assert!(sans_forward.check().is_err());
    }

    #[test]
    fn ascendance_des_processus() {
        let me = std::process::id();
        assert!(descends_from(me, me));
        assert!(descends_from(me, 1) || parent_pid(me).is_some());
        let mut child = std::process::Command::new("sleep")
            .arg("5")
            .spawn()
            .unwrap();
        assert!(descends_from(child.id(), me));
        assert!(!descends_from(me, child.id()));
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn dossier_absent() {
        assert!(load_dir(Path::new("/nexiste/pas")).is_empty());
    }
}
