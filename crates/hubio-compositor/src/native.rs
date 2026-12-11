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
use std::process::Child;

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
        Ok(())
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

/// Les apps Linux lancées, pour les attendre (pas de processus zombie).
#[derive(Default)]
pub struct Running {
    children: Vec<(String, Child)>,
}

impl Running {
    pub fn push(&mut self, id: String, child: Child) {
        self.children.push((id, child));
    }

    /// Ramasse les apps terminées.
    pub fn reap(&mut self) {
        self.children
            .retain_mut(|(id, child)| match child.try_wait() {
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
            .find(|(i, _)| i == id)
            .map(|(_, child)| child.id())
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
    fn dossier_absent() {
        assert!(load_dir(Path::new("/nexiste/pas")).is_empty());
    }
}
