//! Les raccourcis clavier de Hubio (Settings › Shortcuts).
//!
//! Chaque action de l'OS (chercher partout, parler à Hubio…) a une liste de
//! combinaisons, écrites `Ctrl+Space`, `Super+K`, `Ctrl+Alt+K`. Le cœur les
//! garde (`<state>/settings.json`, clé `shortcuts`, seulement les actions
//! changées) ; le shell les applique, et les passe au compositeur pour les
//! fenêtres des apps Linux.
//!
//! Les variantes `Ctrl+…` existent parce que Super n'arrive pas toujours à
//! Hubio : dans une VM ou une fenêtre sous Windows (WSLg), Windows garde la
//! touche Windows pour lui. Elles évitent les raccourcis que les apps et le
//! Web utilisent déjà : `Ctrl+,` pour les réglages (comme VS Code, Slack…)
//! plutôt que `Ctrl+S` (enregistrer), `Ctrl+Space` pour chercher plutôt que
//! `Ctrl+K` (lien, palette de commandes de nombreuses apps Web).

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Une action de l'OS qu'un raccourci déclenche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ShortcutAction {
    /// Super+K : chercher partout (le modal de Hubio, vue recherche).
    Search,
    /// Super+J : parler à Hubio.
    Chat,
    /// Super+T : chercher sur le Web.
    Web,
    /// Super+S : les réglages.
    Settings,
    /// Revenir à l'accueil.
    Home,
    /// Passer à l'app suivante.
    NextWindow,
    /// Fermer l'app du premier plan.
    CloseApp,
    /// Faire flotter l'app (picture-in-picture) ou la ramener.
    Float,
    /// Le menu « Go anywhere » du logo de Hubio (aussi : Super seul).
    Anywhere,
    /// Hide or show the sidebar of a hub's Web tab (focus mode). Only
    /// taken while a Web page or the home page is in front: in an app, the
    /// key goes to the app.
    WebSidebar,
    /// A hub's tab menu, "Go to or add a tab" (only in a hub).
    AddTab,
    /// Super+V: what was copied lately, to paste again.
    Clipboard,
    /// Super+D: the app in front goes to the right of the screen, beside what
    /// one does next; again, it takes the whole screen back.
    Beside,
    /// A picture of the screen, or of a part of it.
    Capture,
    /// Find words in the Web page in front. These last ones, like the Web
    /// sidebar's, are taken only over a Web page ([`Self::on_a_page`]).
    FindInPage,
    /// Only the article of the page, or the page again.
    ReadingMode,
    ReloadPage,
    ReopenPage,
    PageBack,
    PageForward,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

impl ShortcutAction {
    pub const ALL: [ShortcutAction; 23] = [
        Self::Search,
        Self::Chat,
        Self::Web,
        Self::Settings,
        Self::Home,
        Self::NextWindow,
        Self::CloseApp,
        Self::Float,
        Self::Anywhere,
        Self::WebSidebar,
        Self::AddTab,
        Self::Clipboard,
        Self::Beside,
        Self::Capture,
        Self::FindInPage,
        Self::ReadingMode,
        Self::ReloadPage,
        Self::ReopenPage,
        Self::PageBack,
        Self::PageForward,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ZoomReset,
    ];

    /// An action on the Web page in front: anywhere else, the key goes to
    /// the app or the page that has the keyboard.
    pub fn on_a_page(self) -> bool {
        matches!(
            self,
            Self::WebSidebar
                | Self::FindInPage
                | Self::ReadingMode
                | Self::ReloadPage
                | Self::ReopenPage
                | Self::PageBack
                | Self::PageForward
                | Self::ZoomIn
                | Self::ZoomOut
                | Self::ZoomReset
        )
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Chat => "chat",
            Self::Web => "web",
            Self::Settings => "settings",
            Self::Home => "home",
            Self::NextWindow => "next_window",
            Self::CloseApp => "close_app",
            Self::Float => "float",
            Self::Anywhere => "anywhere",
            Self::WebSidebar => "web_sidebar",
            Self::AddTab => "add_tab",
            Self::Clipboard => "clipboard",
            Self::Beside => "beside",
            Self::Capture => "capture",
            Self::FindInPage => "find_in_page",
            Self::ReadingMode => "reading_mode",
            Self::ReloadPage => "reload_page",
            Self::ReopenPage => "reopen_page",
            Self::PageBack => "page_back",
            Self::PageForward => "page_forward",
            Self::ZoomIn => "zoom_in",
            Self::ZoomOut => "zoom_out",
            Self::ZoomReset => "zoom_reset",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }

    /// Le nom montré dans Settings › Shortcuts.
    pub fn name(self) -> &'static str {
        match self {
            Self::Search => "Search everywhere",
            Self::Chat => "Talk to Hubio",
            Self::Web => "Search the Web",
            Self::Settings => "Open Settings",
            Self::Home => "Go home",
            Self::NextWindow => "Next app",
            Self::CloseApp => "Close the app",
            Self::Float => "Float the app",
            Self::Anywhere => "Go anywhere",
            Self::WebSidebar => "Show or hide the Web sidebar",
            Self::AddTab => "Go to or add a tab (in a hub)",
            Self::Clipboard => "Paste something copied earlier",
            Self::Beside => "Put the app beside",
            Self::Capture => "Capture the screen",
            Self::FindInPage => "Find in the Web page",
            Self::ReadingMode => "Read the Web page in peace",
            Self::ReloadPage => "Reload the Web page",
            Self::ReopenPage => "Bring back the Web page closed last",
            Self::PageBack => "Back to the previous Web page",
            Self::PageForward => "Forward to the next Web page",
            Self::ZoomIn => "Make the Web page bigger",
            Self::ZoomOut => "Make the Web page smaller",
            Self::ZoomReset => "Web page at its own size",
        }
    }

    /// Les combinaisons par défaut : la variante Ctrl d'abord (elle marche
    /// partout, VM comprise), puis Super, puis Ctrl+Alt.
    pub fn defaults(self) -> &'static [&'static str] {
        match self {
            Self::Search => &["Ctrl+Space", "Super+K", "Ctrl+Alt+K"],
            Self::Chat => &["Ctrl+J", "Super+J", "Ctrl+Alt+J"],
            Self::Web => &["Ctrl+T", "Super+T", "Ctrl+Alt+T"],
            Self::Settings => &["Ctrl+Comma", "Super+S", "Ctrl+Alt+S"],
            Self::Home => &["Ctrl+Shift+H", "Super+H", "Super+Escape", "Ctrl+Alt+H"],
            Self::NextWindow => &["Ctrl+Tab", "Alt+Tab", "Super+Tab", "Ctrl+Alt+N"],
            Self::CloseApp => &["Ctrl+W", "Super+Q", "Ctrl+Alt+W"],
            Self::Float => &["Ctrl+Shift+P", "Super+P", "Ctrl+Alt+P"],
            Self::Anywhere => &["Ctrl+Shift+Space", "Super+G", "Ctrl+Alt+G"],
            Self::WebSidebar => &["Ctrl+S", "Super+B", "Ctrl+Alt+B"],
            Self::AddTab => &["Ctrl+Shift+A", "Super+A", "Ctrl+Alt+A"],
            Self::Clipboard => &["Ctrl+Shift+V", "Super+V", "Ctrl+Alt+V"],
            Self::Beside => &["Ctrl+Shift+D", "Super+D", "Ctrl+Alt+D"],
            Self::Capture => &["Print", "Ctrl+Shift+S", "Super+Shift+S"],
            Self::FindInPage => &["Ctrl+F", "F3"],
            Self::ReadingMode => &["F9", "Ctrl+Alt+R"],
            Self::ReloadPage => &["Ctrl+R", "F5"],
            Self::ReopenPage => &["Ctrl+Shift+T"],
            Self::PageBack => &["Alt+Left"],
            Self::PageForward => &["Alt+Right"],
            // `+` is Shift+= on many keyboards.
            Self::ZoomIn => &["Ctrl+Equal", "Ctrl+Shift+Equal"],
            Self::ZoomOut => &["Ctrl+Minus"],
            Self::ZoomReset => &["Ctrl+0"],
        }
    }
}

/// Une combinaison de touches : des modificateurs et une touche.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
    /// Le nom canonique de la touche (voir [`KEYS`]) : `K`, `7`, `Space`,
    /// `Comma`, `F5`…
    pub key: String,
}

/// Les touches qu'un raccourci peut utiliser, hors lettres et chiffres :
/// nom canonique et caractère produit (sur un clavier QWERTY).
pub const KEYS: &[(&str, Option<char>)] = &[
    ("Space", Some(' ')),
    ("Tab", None),
    ("Escape", None),
    ("Enter", None),
    ("Left", None),
    ("Right", None),
    ("Comma", Some(',')),
    ("Period", Some('.')),
    ("Slash", Some('/')),
    ("Semicolon", Some(';')),
    ("Quote", Some('\'')),
    ("BracketLeft", Some('[')),
    ("BracketRight", Some(']')),
    ("Backslash", Some('\\')),
    ("Minus", Some('-')),
    ("Equal", Some('=')),
    ("Backquote", Some('`')),
    ("Print", None),
];

/// Le nom canonique d'une touche, quelle que soit sa casse, ou `None` si
/// elle ne peut pas servir de raccourci.
pub fn canonical_key(name: &str) -> Option<String> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase().to_string());
        }
        // Un caractère : `,` → Comma.
        return KEYS
            .iter()
            .find(|(_, ch)| *ch == Some(c))
            .map(|(n, _)| (*n).to_owned());
    }
    let lower = name.to_ascii_lowercase();
    if let Some(n) = lower.strip_prefix('f')
        && let Ok(n) = n.parse::<u8>()
        && (1..=12).contains(&n)
    {
        return Some(format!("F{n}"));
    }
    let alias = match lower.as_str() {
        "esc" => "escape",
        "return" => "enter",
        "spacebar" => "space",
        "printscreen" => "print",
        _ => lower.as_str(),
    };
    KEYS.iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(alias))
        .map(|(n, _)| (*n).to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboError(pub String);

impl fmt::Display for ComboError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ComboError {}

impl FromStr for Combo {
    type Err = ComboError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        // `Ctrl++` n'existe pas (pas de touche Plus dans la liste) : on peut
        // couper sur `+` sans souci.
        let parts: Vec<&str> = s.split('+').map(str::trim).collect();
        let Some((key, mods)) = parts.split_last() else {
            return Err(ComboError("empty shortcut".into()));
        };
        let mut combo = Combo {
            ctrl: false,
            alt: false,
            shift: false,
            logo: false,
            key: canonical_key(key)
                .ok_or_else(|| ComboError(format!("“{key}” can't be used in a shortcut")))?,
        };
        for m in mods {
            let flag = match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => &mut combo.ctrl,
                "alt" | "option" => &mut combo.alt,
                "shift" => &mut combo.shift,
                "super" | "meta" | "win" | "logo" | "cmd" => &mut combo.logo,
                other => return Err(ComboError(format!("unknown modifier “{other}”"))),
            };
            if *flag {
                return Err(ComboError(format!("“{m}” twice")));
            }
            *flag = true;
        }
        Ok(combo)
    }
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        if self.logo {
            f.write_str("Super+")?;
        }
        f.write_str(&self.key)
    }
}

impl Combo {
    /// Une combinaison avec ces modificateurs et cette touche (nom quelconque,
    /// voir [`canonical_key`]).
    pub fn new(ctrl: bool, alt: bool, shift: bool, logo: bool, key: &str) -> Option<Self> {
        Some(Combo {
            ctrl,
            alt,
            shift,
            logo,
            key: canonical_key(key)?,
        })
    }

    /// Pourquoi cette combinaison ne peut pas être un raccourci de Hubio,
    /// s'il y a une raison.
    pub fn refused(&self) -> Option<&'static str> {
        let function = self.key.len() > 1
            && self.key.starts_with('F')
            && self.key[1..].bytes().all(|b| b.is_ascii_digit());
        // Nor does Print type anything.
        let print = self.key == "Print";
        if (function || print) && !self.ctrl && !self.alt && !self.logo && !self.shift {
            return None;
        }
        if !self.ctrl && !self.alt && !self.logo {
            // Shift seul, ou rien : c'est taper du texte.
            return Some("needs Ctrl, Alt or Super: without them, it's typing");
        }
        if self.ctrl && self.alt && (self.key.starts_with('F') && self.key.len() > 1) {
            return Some("Ctrl+Alt+F1…F12 switch to a text console");
        }
        if self.ctrl && !self.alt && !self.logo && !self.shift {
            return match self.key.as_str() {
                "C" | "V" | "X" => Some("copy and paste use it everywhere"),
                "Z" | "Y" => Some("undo and redo use it everywhere"),
                "A" => Some("select all uses it everywhere"),
                _ => None,
            };
        }
        None
    }

    /// Ce que cette combinaison fait déjà ailleurs : Hubio la prendra avant
    /// l'app ou la page, qui ne la verra plus.
    pub fn warning(&self) -> Option<&'static str> {
        let only = |ctrl, alt, shift, logo| {
            self.ctrl == ctrl && self.alt == alt && self.shift == shift && self.logo == logo
        };
        if only(true, false, false, false) {
            return match self.key.as_str() {
                "S" => Some("apps save with it (Docs too)"),
                "N" => Some("apps create a new item with it (Docs too)"),
                "E" => Some("Docs switches between reading and editing with it"),
                "F" => Some("apps and pages search with it (Docs too)"),
                "K" => Some("many web apps open their command palette or insert a link with it"),
                "B" | "I" | "U" => Some("text editors use it for bold, italic or underline"),
                "P" => Some("apps print with it"),
                "R" => Some("pages reload with it"),
                "L" => Some("apps and pages use it (address bar, go to line)"),
                "Enter" => Some("chats and forms send with it"),
                "Escape" => Some("Windows opens its Start menu with it"),
                "H" => Some("text editors use it to find and replace"),
                _ => None,
            };
        }
        if only(true, false, true, false) {
            return match self.key.as_str() {
                "Z" => Some("some apps redo with it"),
                "V" => Some("apps paste without formatting with it"),
                _ => None,
            };
        }
        None
    }
}

/// Les raccourcis enregistrés : seulement les actions changées par
/// l'utilisateur (les autres gardent leurs défauts, même s'ils changent).
pub type ShortcutOverrides = BTreeMap<String, Vec<String>>;

/// Les raccourcis effectifs : chaque action et ses combinaisons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keymap {
    pub bindings: BTreeMap<String, Vec<String>>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::from_overrides(&ShortcutOverrides::new())
    }
}

impl Keymap {
    /// Les défauts, remplacés action par action par les choix enregistrés.
    /// Une combinaison illisible est ignorée (les choix sont vérifiés avant
    /// d'être enregistrés).
    pub fn from_overrides(overrides: &ShortcutOverrides) -> Self {
        // What the user chose for one action wins over what a Web page's
        // would take by default.
        let chosen: Vec<Combo> = overrides
            .values()
            .flatten()
            .filter_map(|c| c.parse().ok())
            .collect();
        let free = |a: &ShortcutAction, c: &str| {
            !a.on_a_page() || !c.parse().is_ok_and(|c: Combo| chosen.contains(&c))
        };
        let bindings = ShortcutAction::ALL
            .iter()
            .map(|a| {
                let combos = match overrides.get(a.id()) {
                    Some(list) => list
                        .iter()
                        .filter_map(|c| c.parse::<Combo>().ok())
                        .map(|c| c.to_string())
                        .collect(),
                    None => a
                        .defaults()
                        .iter()
                        .filter(|c| free(a, c))
                        .map(|s| (*s).to_owned())
                        .collect(),
                };
                (a.id().to_owned(), combos)
            })
            .collect();
        Keymap { bindings }
    }

    /// L'action liée à cette combinaison, s'il y en a une.
    pub fn action_for(&self, combo: &Combo) -> Option<ShortcutAction> {
        self.bindings.iter().find_map(|(id, combos)| {
            combos
                .iter()
                .any(|c| c.parse::<Combo>().is_ok_and(|c| &c == combo))
                .then(|| ShortcutAction::from_id(id))
                .flatten()
        })
    }
}

/// Vérifie des choix avant de les enregistrer : actions connues,
/// combinaisons lisibles et permises, pas de combinaison pour deux actions
/// (en comptant les défauts des actions non changées). Rend les choix
/// remis au propre (combinaisons canoniques, sans doublon).
pub fn check_overrides(overrides: &ShortcutOverrides) -> Result<ShortcutOverrides, String> {
    let mut clean = ShortcutOverrides::new();
    for (id, list) in overrides {
        let action =
            ShortcutAction::from_id(id).ok_or_else(|| format!("unknown shortcut action “{id}”"))?;
        if list.len() > 6 {
            return Err(format!("{}: 6 shortcuts at most", action.name()));
        }
        let mut combos: Vec<String> = Vec::new();
        for text in list {
            let combo: Combo = text.parse().map_err(|e| format!("{text}: {e}"))?;
            if let Some(why) = combo.refused() {
                return Err(format!("{combo}: {why}"));
            }
            let text = combo.to_string();
            if !combos.contains(&text) {
                combos.push(text);
            }
        }
        clean.insert(id.clone(), combos);
    }
    let keymap = Keymap::from_overrides(&clean);
    let mut seen: BTreeMap<Combo, &str> = BTreeMap::new();
    for (id, combos) in &keymap.bindings {
        for c in combos {
            let combo: Combo = c.parse().expect("canonique");
            if let Some(other) = seen.insert(combo.clone(), id) {
                let name = |id: &str| ShortcutAction::from_id(id).map_or("?", |a| a.name());
                return Err(format!(
                    "{combo} is used twice: {} and {}",
                    name(other),
                    name(id)
                ));
            }
        }
    }
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_are_read_and_written_the_same_way() {
        for (text, canon) in [
            ("ctrl+space", "Ctrl+Space"),
            ("Super+k", "Super+K"),
            ("Alt+Ctrl+t", "Ctrl+Alt+T"),
            ("Ctrl+,", "Ctrl+Comma"),
            ("ctrl+shift+F5", "Ctrl+Shift+F5"),
            ("Meta+Esc", "Super+Escape"),
        ] {
            assert_eq!(text.parse::<Combo>().unwrap().to_string(), canon);
        }
        assert!("Ctrl+Ctrl+K".parse::<Combo>().is_err());
        assert!("Ctrl+Hyper+K".parse::<Combo>().is_err());
        assert!("Ctrl+ArrowLeft".parse::<Combo>().is_err());
    }

    #[test]
    fn the_defaults_are_valid_and_distinct() {
        assert_eq!(
            check_overrides(&ShortcutOverrides::new()),
            Ok(ShortcutOverrides::new())
        );
        let keymap = Keymap::default();
        for a in ShortcutAction::ALL {
            let first: Combo = keymap.bindings[a.id()][0].parse().unwrap();
            // La première variante n'a jamais Super : elle marche dans une VM.
            assert!(!first.logo, "{a:?}");
            assert!(first.refused().is_none());
            assert_eq!(keymap.action_for(&first), Some(a));
        }
    }

    #[test]
    fn copy_paste_and_typing_are_refused() {
        for text in ["Ctrl+C", "Ctrl+V", "Ctrl+Z", "Shift+K", "K", "Ctrl+Alt+F2"] {
            assert!(text.parse::<Combo>().unwrap().refused().is_some(), "{text}");
        }
        let mut o = ShortcutOverrides::new();
        o.insert("search".into(), vec!["Ctrl+V".into()]);
        assert!(check_overrides(&o).unwrap_err().contains("paste"));
    }

    #[test]
    fn a_combo_cannot_serve_two_actions() {
        let mut o = ShortcutOverrides::new();
        // Ctrl+J est déjà « Talk to Hubio » par défaut.
        o.insert("search".into(), vec!["Ctrl+J".into()]);
        let e = check_overrides(&o).unwrap_err();
        assert!(e.contains("Ctrl+J") && e.contains("Talk to Hubio"), "{e}");
        // En la retirant de Talk to Hubio, elle peut servir ailleurs.
        o.insert("chat".into(), vec!["Super+J".into()]);
        let clean = check_overrides(&o).unwrap();
        let keymap = Keymap::from_overrides(&clean);
        assert_eq!(
            keymap.action_for(&"ctrl+j".parse().unwrap()),
            Some(ShortcutAction::Search)
        );
        assert_eq!(keymap.action_for(&"Ctrl+Space".parse().unwrap()), None);
    }

    #[test]
    fn a_page_gives_way_to_what_the_user_chose() {
        let mut o = ShortcutOverrides::new();
        o.insert("search".into(), vec!["Ctrl+F".into()]);
        let keymap = Keymap::from_overrides(&check_overrides(&o).unwrap());
        assert_eq!(
            keymap.action_for(&"Ctrl+F".parse().unwrap()),
            Some(ShortcutAction::Search)
        );
        assert_eq!(keymap.bindings["find_in_page"], ["F3"]);
    }

    #[test]
    fn known_app_shortcuts_are_flagged() {
        assert!("Ctrl+S".parse::<Combo>().unwrap().warning().is_some());
        assert!("Ctrl+K".parse::<Combo>().unwrap().warning().is_some());
        assert!("Ctrl+Space".parse::<Combo>().unwrap().warning().is_none());
    }
}
