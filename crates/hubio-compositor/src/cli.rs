//! Lecture de la ligne de commande, sans dépendance : il y a peu d'options.

pub const HELP: &str = "\
hubio-compositor : le compositeur Wayland de Hubio (plein écran, sans bureau)

Usage : hubio-compositor [options] [-- commande du shell...]

Options :
  --backend <mode>   auto (défaut), winit (dans une fenêtre) ou drm (écran direct)
  --keep-running     ne pas s'arrêter quand le shell se termine
  --native-apps <dossier>
                     apps Linux que le shell peut lancer (un .toml par app)
  --overlay <command>
                     a program drawn above the apps (repeatable; words split on spaces)
  --lock <command>   the lock screen program (Super+L); its exit with code 0 unlocks
  --switcher <command>
                     what Alt+Tab shows over the app in front
  -h, --help         afficher cette aide

Raccourcis :
  Alt+Tab / Super+Tab / Ctrl+Alt+N    passer à l'app suivante
  Super+H / Super+Échap / Ctrl+Alt+H  revenir au shell Hubio
  Super+Q / Ctrl+Alt+W                fermer l'app au premier plan
  Super+K / Ctrl+Alt+K                chercher partout (hubs, apps, notes) par-dessus tout
  Super+J / Ctrl+Alt+J                parler à Hubio par-dessus tout
  Super+T / Ctrl+Alt+T                chercher sur le Web
  Ctrl+Alt+Retour arrière             quitter le compositeur
  Ctrl+Alt+F1..F12                    changer de console (mode drm)
  (Sous Windows, Windows garde Alt+Tab et la touche Windows : prenez Ctrl+Alt.)

Variables : HUBIO_LOG (niveau de journal), XKB_DEFAULT_LAYOUT (ex. fr),
HUBIO_DRM_DEVICE (carte DRM à utiliser, ex. /dev/dri/card0).

Exemple : hubio-compositor -- hubio-shell --engine servo --ui ui/build
";

/// Où afficher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendChoice {
    /// `winit` si un serveur graphique tourne déjà (Wayland ou X11), sinon `drm`.
    Auto,
    Winit,
    Drm,
}

impl BackendChoice {
    pub fn resolve(self) -> Self {
        self.resolve_with(|name| std::env::var_os(name).is_some())
    }

    fn resolve_with(self, has_var: impl Fn(&str) -> bool) -> Self {
        match self {
            Self::Auto if has_var("WAYLAND_DISPLAY") || has_var("DISPLAY") => Self::Winit,
            Self::Auto => Self::Drm,
            other => other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub backend: BackendChoice,
    /// S'arrêter quand le shell se termine (vrai par défaut : systemd relance
    /// alors toute la session proprement).
    pub quit_with_shell: bool,
    /// Le dossier des apps Linux déclarées par le système (voir `native.rs`).
    pub native_apps: Option<std::path::PathBuf>,
    /// Programs drawn above the apps, and the lock screen (see `layers.rs`).
    pub overlays: Vec<Vec<String>>,
    pub lock: Option<Vec<String>>,
    pub switcher: Option<Vec<String>>,
    /// Le shell à lancer, avec ses arguments.
    pub command: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    Run(Args),
    Help,
}

impl Args {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Parsed, String> {
        let mut parsed = Args {
            backend: BackendChoice::Auto,
            quit_with_shell: true,
            native_apps: None,
            overlays: Vec::new(),
            lock: None,
            switcher: None,
            command: Vec::new(),
        };
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "-h" | "--help" => return Ok(Parsed::Help),
                "--keep-running" => parsed.quit_with_shell = false,
                "--backend" => {
                    let value = args.next().ok_or("--backend attend une valeur")?;
                    parsed.backend = match value.as_str() {
                        "auto" => BackendChoice::Auto,
                        "winit" => BackendChoice::Winit,
                        "drm" => BackendChoice::Drm,
                        other => return Err(format!("mode d'affichage inconnu : {other}")),
                    };
                }
                "--native-apps" => {
                    let value = args.next().ok_or("--native-apps attend un dossier")?;
                    parsed.native_apps = Some(value.into());
                }
                "--overlay" => parsed.overlays.push(words(args.next(), "--overlay")?),
                "--switcher" => parsed.switcher = Some(words(args.next(), "--switcher")?),
                "--lock" => parsed.lock = Some(words(args.next(), "--lock")?),
                "--" => {
                    parsed.command = args.collect();
                    break;
                }
                other if other.starts_with('-') => {
                    return Err(format!("option inconnue : {other}"));
                }
                // Sans `--`, le premier mot libre commence la commande.
                _ => {
                    parsed.command = std::iter::once(arg).chain(args).collect();
                    break;
                }
            }
        }
        Ok(Parsed::Run(parsed))
    }
}

/// A command given as one argument: its words, split on spaces.
fn words(value: Option<String>, option: &str) -> Result<Vec<String>, String> {
    let words: Vec<String> = value
        .unwrap_or_default()
        .split_whitespace()
        .map(String::from)
        .collect();
    if words.is_empty() {
        return Err(format!("{option} needs a command"));
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Parsed, String> {
        Args::parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn defaults_to_auto_without_a_command() {
        let Parsed::Run(args) = parse(&[]).unwrap() else {
            panic!()
        };
        assert_eq!(args.backend, BackendChoice::Auto);
        assert!(args.quit_with_shell);
        assert!(args.command.is_empty());
        assert!(args.native_apps.is_none());
        let Parsed::Run(args) = parse(&["--native-apps", "/a", "x"]).unwrap() else {
            panic!()
        };
        assert_eq!(
            args.native_apps.as_deref(),
            Some(std::path::Path::new("/a"))
        );
        assert_eq!(args.command, ["x"]);
    }

    #[test]
    fn command_after_double_dash() {
        let Parsed::Run(args) =
            parse(&["--backend", "drm", "--", "hubio-shell", "--engine", "servo"]).unwrap()
        else {
            panic!()
        };
        assert_eq!(args.backend, BackendChoice::Drm);
        assert_eq!(args.command, ["hubio-shell", "--engine", "servo"]);
    }

    #[test]
    fn command_without_double_dash() {
        let Parsed::Run(args) = parse(&["--keep-running", "foot", "-e", "top"]).unwrap() else {
            panic!()
        };
        assert!(!args.quit_with_shell);
        assert_eq!(args.command, ["foot", "-e", "top"]);
    }

    #[test]
    fn errors() {
        assert!(parse(&["--backend"]).is_err());
        assert!(parse(&["--backend", "x11"]).is_err());
        assert!(parse(&["--inconnue"]).is_err());
        assert!(parse(&["--native-apps"]).is_err());
        assert!(parse(&["--lock", " "]).is_err());
        assert_eq!(parse(&["-h"]).unwrap(), Parsed::Help);
    }

    #[test]
    fn auto_picks_from_the_environment() {
        let none = |_: &str| false;
        let wayland = |name: &str| name == "WAYLAND_DISPLAY";
        let x11 = |name: &str| name == "DISPLAY";
        assert_eq!(BackendChoice::Auto.resolve_with(none), BackendChoice::Drm);
        assert_eq!(
            BackendChoice::Auto.resolve_with(wayland),
            BackendChoice::Winit
        );
        assert_eq!(BackendChoice::Auto.resolve_with(x11), BackendChoice::Winit);
        assert_eq!(BackendChoice::Drm.resolve_with(wayland), BackendChoice::Drm);
    }
}
