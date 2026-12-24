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

use crate::sites::Zoom;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use hubio_protocol::shortcuts::{Combo, Keymap, ShortcutAction};
use serde::Serialize;
use serde_json::{Value, json};

use crate::form::Fill;

/// Une app ouverte dans le moteur du shell.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppView {
    /// Identifiant de la vue (1, 2, …) ; 0 est l'accueil.
    pub id: u64,
    /// L'app (le composant), ex. `org.hubio.docs`.
    pub app_id: String,
    /// Le nom de l'app, pour le basculeur.
    pub title: String,
    /// L'adresse de départ, `hubio://app/<id>/<entrée>`.
    #[serde(skip)]
    pub url: String,
    /// Ouverte comme vue de ce hub : son pont réduit ses droits au hub.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hub: Option<String>,
    /// La ressource ouverte seule (un doc du hub), si l'accueil l'a dite.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    /// La boîte du contenu que l'app déclare (où l'on lit ou écrit), en
    /// pixels CSS de sa vue : l'accueil y centre la barre d'intention.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<ContentBox>,
    /// What the app has open and what else it could show, for the breadcrumb
    /// of the home page (`hubio://system/trail`).
    #[serde(skip)]
    pub trail: Option<Value>,
    /// L'app sait flotter (table `[pip]` de son manifeste) : ses tailles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pip: Option<PipSizes>,
    /// Elle flotte, dans ce cadre (pixels CSS de l'accueil).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floating: Option<FloatFrame>,
    /// It is beside what one does, at the right of the screen, in this part
    /// of the home page (docs/cote-a-cote.md). One view at most.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beside: Option<Viewport>,
    /// A Web page open as a tab of a hub (its Web tab), not an app: the
    /// shell follows its address, title and history for the sidebar.
    #[serde(skip)]
    pub web: Option<WebPage>,
    /// The first error the app did not catch, for « Fix it » (an app an agent
    /// wrote is never seen running by its author).
    #[serde(skip)]
    pub error: Option<String>,
    /// The version it runs: the app may be rewritten while it is open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

type Prover = fn(&str) -> Option<bool>;
static PROVER: std::sync::OnceLock<Prover> = std::sync::OnceLock::new();

/// Who knows whether a host proved who it is: the engine. Once, at start.
pub fn set_prover(prover: Prover) {
    let _ = PROVER.set(prover);
}

/// Whether the host's certificate is valid; `None`: it never answered.
fn proven(host: &str) -> Option<bool> {
    PROVER.get().and_then(|p| p(host))
}

/// The pseudo app id of a Web page open in a hub's Web tab.
pub const WEB_PAGE_APP: &str = "org.hubio.web";

/// A Web page open in a hub's Web tab (docs/web.md). Like a visit, it is
/// opened by the user, loads without approval and its box is forgotten
/// when it closes (W2 will let the user keep it); unlike a visit, it is a
/// view of its own, drawn in the app zone, and several can be open.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WebPage {
    /// The address of the page on screen (main frame), as the engine says
    /// once the page is really there. Empty until then.
    pub url: String,
    /// The address asked for, until its page shows.
    pub pending: Option<String>,
    pub title: Option<String>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub loading: bool,
    /// How many times a page has started to load here: a quick reload can
    /// begin and end between two looks at `loading`.
    pub loads: u64,
    /// Its id in the core's list of pages (`web_pages`), if it has one.
    pub page: Option<String>,
    /// The sites (registrable domains) its main frame has shown, sign-in
    /// hops included: the core keeps their cookies with the page.
    pub sites: std::collections::BTreeSet<String>,
    /// The hosts contacted (pages and resources): forgotten on close.
    seen: std::collections::BTreeSet<String>,
}

impl WebPage {
    /// What the home page shows: the site is computed here from the
    /// address, never from what the page displays.
    pub fn json(&self, zoom: u16) -> Value {
        let host = hubio_manifest::web::visit_host(&self.url);
        let site = host.as_deref().and_then(hubio_manifest::web::site_of);
        let pending_host = self
            .pending
            .as_deref()
            .and_then(hubio_manifest::web::visit_host);
        json!({
            "url": self.url, "host": host, "site": site, "zoom": zoom,
            "pending_url": self.pending, "pending_host": pending_host,
            "title": self.title.as_deref().map(plain),
            "can_go_back": self.can_go_back, "can_go_forward": self.can_go_forward,
            "loading": self.loading, "loads": self.loads, "page": self.page, "sites": self.sites,
            "proven": host.as_deref().and_then(proven),
        })
    }
}

/// Les tailles d'une app qui sait flotter, en pixels CSS.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PipSizes {
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
}

/// Le cadre d'une app qui flotte, en pixels CSS de l'accueil : l'accueil y
/// dessine la barre de titre (`bar` pixels en haut) et le bord ; l'app
/// occupe le reste. Le shell arrondit ses coins.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct FloatFrame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub bar: f64,
}

impl FloatFrame {
    /// La hauteur de la barre de titre par défaut.
    pub const BAR: f64 = 32.0;
    /// L'épaisseur du bord autour de l'app.
    pub const BORDER: f64 = 1.0;
    /// Le rayon des coins.
    pub const RADIUS: f64 = 14.0;
    /// Le coin où l'on attrape pour redimensionner (carré, en bas à droite).
    pub const GRIP: f64 = 16.0;

    /// La zone de l'app dans le cadre : sous la barre, dans le bord.
    pub fn content(&self) -> Viewport {
        let b = Self::BORDER;
        Viewport {
            x: self.x + b,
            y: self.y + self.bar,
            width: (self.width - 2.0 * b).max(1.0),
            height: (self.height - self.bar - b).max(1.0),
        }
    }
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
    /// Put this text in the clipboard.
    Copy(String),
    /// The person chose this in the breadcrumb: the app shows it. `None`:
    /// its list; `add`: a new one.
    Trail {
        view: u64,
        pick: Option<String>,
        add: bool,
    },
    /// The look changed (Settings › Appearance): tell the open apps.
    Appearance,
    /// Paste in the page in front, where its cursor is.
    Paste,
    /// Forget the Web sites nothing keeps any more (see `web_sweep`).
    SweepSites,
    /// Read what a Web page shows (its text and the selection) for Hubio,
    /// when the user opens Hubio over it (`page_read`).
    ReadPage { id: u64, read: u64 },
    /// Run a script of `form.rs` in a Web page: list its inputs, or write in
    /// them. Its answer goes to [`Views::form_answered`].
    PageForm { id: u64, read: u64, script: String },
    /// Load the page that draws the widget draft `id`, out of sight
    /// (`widget_check`); `None`: nothing is waited for, drop it.
    LoadDraft(Option<String>),
    /// The draft is drawn: take its picture for the core.
    ShootDraft(String),
    /// Créer la WebView de cette app (cachée tant qu'elle n'est pas au
    /// premier plan). Une app qui sait flotter a son propre tampon.
    Open(Box<AppView>),
    /// Détruire la WebView de cette vue.
    Close(u64),
    /// Créer la WebView de la visite `id` sur cette adresse.
    OpenVisit { id: u64, url: String },
    /// La visite charge une autre adresse (un autre lien ouvert).
    LoadVisit { id: u64, url: String },
    /// Reculer, avancer ou recharger dans la visite.
    NavVisit { id: u64, nav: VisitNav },
    /// Détruire la WebView de la visite et oublier les sites qu'elle a
    /// contactés ([`Views::closed_seen`]).
    CloseVisit { id: u64 },
    /// Oublier encore, un instant après : une page qui s'éteint peut avoir
    /// écrit un cookie après le premier effacement.
    ForgetVisit { id: u64 },
    /// Un processus de contenu a disparu : demander à chaque page si elle
    /// répond encore.
    ProbeViews,
    /// Fermer les pages qui n'ont pas répondu au tour `round`.
    ReapViews { round: u64 },
    /// Tell the home page something a page asks the person, `at` this place
    /// of the page (engine/asks.rs).
    PageAsk {
        view: u64,
        ask: Value,
        at: Option<(f64, f64, f64, f64)>,
    },
    /// The page does not ask it any more.
    PageAskGone(u64),
    /// The person's answer; `None`: closed without choosing.
    PageAnswer { ask: u64, value: Option<Value> },
    /// A page opened a window: the home page opens it as a page of its own.
    OpenLink { view: u64, url: String },
    /// The windows pages opened are not needed any more.
    DropOpened,
    /// Find these words in a page (engine/find.js), and tell the home page
    /// how many there are. `go`: `next`, `prev`, `close`, or nothing.
    Find {
        view: u64,
        words: String,
        go: String,
    },
    /// Show only the article of a page (engine/reader.js), or the page
    /// again. The home page is told which.
    Reader { view: u64 },
    /// Call this function of the home page with this value; `keyboard`: it
    /// also takes the keyboard.
    TellHome {
        function: &'static str,
        value: Value,
        keyboard: bool,
    },
    /// The page in front gets the keyboard again, that a click in the bar
    /// gave to the home page.
    KeyboardBack,
    /// Take a picture of the screen at the next frame, and tell the home page
    /// (`__hubioCapture`).
    Capture,
    /// Put this picture in the clipboard.
    CopyPicture(std::sync::Arc<image::RgbaImage>),
    /// Show the pages of this view's site bigger or smaller.
    Zoom { view: u64, zoom: Zoom },
}

/// Une visite : une page Web ouverte par-dessus l'endroit où l'on est, sans
/// navigateur. C'est l'utilisateur qui l'ouvre (un lien, une adresse) : elle
/// se charge sans approbation, dans une boîte jetable. Le shell retient
/// chaque site contacté pendant la visite et oublie ses cookies et son
/// stockage à la fermeture (sauf ceux des sites gardés comme apps Web). Une
/// seule visite à la fois ; un autre lien la remplace dans la même boîte.
#[derive(Debug, Clone, PartialEq)]
pub struct Visit {
    /// L'identifiant de sa vue, pris dans la même suite que les apps.
    pub id: u64,
    /// L'adresse de la page affichée (cadre principal), dite par le moteur
    /// quand la page est vraiment là. Vide tant que rien n'est affiché :
    /// jamais l'adresse d'une demande, qui peut ne pas aboutir (le bandeau
    /// nommerait un site au-dessus de la page d'un autre).
    pub url: String,
    /// L'adresse demandée, tant que sa page n'est pas affichée.
    pub pending: Option<String>,
    pub title: Option<String>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub loading: bool,
    /// How many times a page has started to load here: a quick reload can
    /// begin and end between two looks at `loading`.
    pub loads: u64,
    /// La page a cessé de répondre (son processus est mort) : la feuille
    /// reste, avec de quoi la recharger.
    pub crashed: bool,
    /// Le cadre que l'accueil lui dessine (bandeau du site en haut).
    pub frame: Option<FloatFrame>,
    /// Les hôtes contactés pendant la visite (pages et ressources).
    seen: std::collections::BTreeSet<String>,
}

/// Un texte venu d'une page, pour le bandeau : sans caractères de contrôle
/// ni de sens d'écriture (une page ne réordonne pas le bandeau), borné.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
        .take(120)
        .collect()
}

impl Visit {
    /// Le rayon des coins de la feuille.
    pub const RADIUS: f64 = 20.0;
    /// De combien le reste de l'écran est assombri derrière elle (0 à 1).
    pub const DIM: f64 = 0.62;
    /// The same with the light theme.
    pub const DIM_LIGHT: f64 = 0.3;
    /// La hauteur du bandeau du site : au moins sa ligne, au plus la fiche
    /// du site dépliée.
    pub const BAR_MIN: f64 = 40.0;
    pub const BAR_MAX: f64 = 420.0;

    /// L'hôte de la page affichée.
    pub fn host(&self) -> Option<String> {
        hubio_manifest::web::visit_host(&self.url)
    }

    /// Ce que l'accueil affiche dans le bandeau : chez qui l'on est. Le site
    /// (domaine enregistrable) est calculé ici, pas par la page.
    /// `kept` : les domaines que l'utilisateur garde (apps Web) ; sur l'un
    /// d'eux, la visite n'est pas jetable et le bandeau le dit.
    pub fn json(&self, kept: &[String], zoom: u16) -> Value {
        let host = self.host();
        let site = host.as_deref().and_then(hubio_manifest::web::site_of);
        let pending_host = self
            .pending
            .as_deref()
            .and_then(hubio_manifest::web::visit_host);
        let is_kept = host.as_deref().is_some_and(|h| keeps(h, kept));
        json!({
            "zoom": zoom,
            "id": self.id, "url": self.url, "host": host, "site": site,
            "pending_host": pending_host, "kept": is_kept,
            "title": self.title.as_deref().map(plain), "can_go_back": self.can_go_back,
            "can_go_forward": self.can_go_forward, "loading": self.loading,
            "loads": self.loads, "crashed": self.crashed,
            "proven": host.as_deref().and_then(proven),
            "frame": self.frame,
        })
    }
}

/// Un déplacement dans l'historique de la visite, demandé depuis le bandeau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisitNav {
    Back,
    Forward,
    Reload,
}

/// Vrai si `name` (un hôte, ou le nom d'un site dans le moteur) touche un
/// domaine gardé : lui, l'un de ses sous-domaines, ou le site au-dessus de
/// lui (le moteur range cookies et stockage par site : un droit sur
/// `accounts.exemple.com` garde donc tout `exemple.com`).
fn keeps(name: &str, kept: &[String]) -> bool {
    let within = |a: &str, b: &str| a == b || a.strip_suffix(b).is_some_and(|r| r.ends_with('.'));
    kept.iter().any(|k| within(name, k) || within(k, name))
}

/// Les sites à oublier à la fin d'une visite, parmi ceux dont le moteur
/// garde des données (`stored`, sous les noms du moteur lui-même : c'est
/// avec ces noms qu'on efface) : ceux qui sont un hôte contacté ou au-dessus
/// de l'un d'eux, moins ceux que l'utilisateur garde (apps Web).
pub fn sites_to_forget(stored: &[String], seen: &[String], kept: &[String]) -> Vec<String> {
    stored
        .iter()
        .filter(|name| {
            let n = name.trim_end_matches('.').to_ascii_lowercase();
            seen.iter()
                .any(|h| *h == n || h.strip_suffix(n.as_str()).is_some_and(|r| r.ends_with('.')))
                && !keeps(&n, kept)
        })
        .cloned()
        .collect()
}

/// The sites to forget when the shell starts, among those the engine kept
/// from the last run (`stored`): every Web site (a name with a dot) that
/// nothing keeps any more (Web apps, kept pages, open pages still signed
/// in). Visits and pages closed since, or before a crash, leave nothing.
pub fn sites_not_kept(stored: &[String], kept: &[String]) -> Vec<String> {
    stored
        .iter()
        .filter(|name| {
            let n = name.trim_end_matches('.').to_ascii_lowercase();
            n.contains('.') && !keeps(&n, kept)
        })
        .cloned()
        .collect()
}

/// La zone où l'accueil affiche les apps, en pixels CSS de sa page.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Viewport {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What the home page shows over a field of a Web page (docs/web.md): its
/// place, in CSS pixels of the home page, and the keys it takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldPopup {
    /// The view of the page it belongs to: not drawn over another.
    pub view: u64,
    pub place: Viewport,
    /// Up and Down move in it, not in the page.
    pub arrows: bool,
    /// One of its lines is chosen: Enter takes it.
    pub enter: bool,
}

impl FieldPopup {
    /// The radius of its corners, as the home page draws them.
    pub const RADIUS: f64 = 12.0;
}

#[derive(Default)]
struct ViewsState {
    next_id: u64,
    open: Vec<AppView>,
    /// La vue au premier plan ; `None` = l'accueil.
    focused: Option<u64>,
    commands: VecDeque<ViewCommand>,
    viewport: Option<Viewport>,
    /// Les apps qui flottent sont cachées (Hubio est ouvert par-dessus tout,
    /// Super+K) ; elles gardent leur cadre et reviennent ensuite.
    /// La page Web ouverte par-dessus, s'il y en a une.
    visit: Option<Visit>,
    /// La dernière visite fermée et les hôtes qu'elle a contactés, le temps
    /// que le moteur les oublie.
    closed: Vec<(u64, std::collections::BTreeSet<String>)>,
    /// The Web pages just closed and their id in the core's list, until
    /// the engine tells the core (`take_closed_page`).
    closed_pages: Vec<(u64, Option<String>)>,
    /// A part of the app zone where the home page is drawn over the app
    /// (the Web tab's sidebar, back over the page in focus mode), CSS
    /// pixels of the home page. Clicks there go to the home page.
    overlay: Option<Viewport>,
    /// Where the home page is drawn over everything (a menu, a dialog of a
    /// page), and how much the rest darkens. It then has every click and
    /// key.
    popup: Option<Popup>,
    /// Where the home page is drawn over a Web page while it searches words
    /// in it. It has the clicks there only; the page keeps the others.
    find_bar: Option<Viewport>,
    field_popup: Option<FieldPopup>,
    /// Le dernier clic de l'utilisateur dans une app (sa vue, quand).
    app_click: Option<(u64, std::time::Instant)>,
    /// What Web pages showed when last read (`page_read`), by view, until
    /// the home page takes it (`page_text`).
    page_reads: Vec<(u64, u64, Option<Value>)>,
    page_read_next: u64,
    /// The scripts of `form.rs` asked for, by read number, until the home
    /// page takes their answer (`page_form_answer`).
    form_reads: Vec<(u64, Option<Value>)>,
}

/// Where the home page is drawn over everything (CSS pixels), how much the
/// rest darkens (0 to 1), and how round its corners are. `beside`: a second
/// card, next to the first (Hubio and its threads).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Popup {
    pub at: Viewport,
    pub beside: Option<Viewport>,
    pub dim: f64,
    pub radius: f64,
}

type Waker = Box<dyn Fn() + Send + Sync>;

/// Les apps ouvertes dans le moteur du shell, partagées entre le pont (qui
/// reçoit les demandes de l'accueil) et le moteur (qui affiche les WebViews).
#[derive(Default)]
pub struct Views {
    /// What was copied lately (Super+V).
    pub clips: crate::clips::Clips,
    /// The picture of the screen just taken.
    pub captures: crate::captures::Captures,
    /// The files the pages of the Web gave.
    pub downloads: crate::downloads::Downloads,
    /// The size and the icon of the sites.
    pub sites: crate::sites::Sites,
    state: Mutex<ViewsState>,
    /// Réveille le moteur quand quelque chose change.
    waker: Mutex<Option<Waker>>,
    kept: Mutex<Option<(std::time::Instant, Vec<String>)>>,
    /// Les raccourcis de l'OS (Settings › Shortcuts), lus dans les
    /// réglages du cœur ; les défauts tant que l'accueil ne les a pas lus.
    keymap: Mutex<Keymap>,
    /// Settings › Shortcuts enregistre une touche : la page la reçoit.
    shortcuts_paused: std::sync::atomic::AtomicBool,
    /// La taille de l'interface choisie dans Settings › Interface, en pour
    /// cent ; `None` : automatique (et tant que l'accueil n'a pas lu les
    /// réglages).
    scale_setting: Mutex<Option<u16>>,
    /// L'échelle automatique que le moteur a choisie pour l'écran, en pour
    /// cent, montrée dans Settings (0 : pas encore connue).
    auto_scale: std::sync::atomic::AtomicU16,
}

impl Views {
    pub fn new() -> Self {
        Self::default()
    }

    /// Le moteur s'inscrit pour être réveillé à chaque changement.
    pub fn set_waker(&self, waker: impl Fn() + Send + Sync + 'static) {
        *self.waker.lock().expect("verrou du réveil") = Some(Box::new(waker));
    }

    /// Les raccourcis à appliquer désormais. Vrai s'ils ont changé.
    pub fn set_keymap(&self, keymap: Keymap) -> bool {
        let mut current = self.keymap.lock().expect("verrou des raccourcis");
        if *current == keymap {
            return false;
        }
        *current = keymap;
        true
    }

    /// La taille d'interface choisie dans les réglages (`None` :
    /// automatique). Réveille le moteur si elle change.
    pub fn set_scale_setting(&self, scale: Option<u16>) {
        let changed = {
            let mut current = self.scale_setting.lock().expect("verrou de l'échelle");
            std::mem::replace(&mut *current, scale) != scale
        };
        if changed && let Some(wake) = self.waker.lock().expect("verrou du réveil").as_ref() {
            wake();
        }
    }

    pub fn scale_setting(&self) -> Option<u16> {
        *self.scale_setting.lock().expect("verrou de l'échelle")
    }

    /// L'échelle automatique de l'écran, en pour cent (0 : inconnue).
    pub fn set_auto_scale(&self, percent: u16) {
        self.auto_scale
            .store(percent, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn auto_scale(&self) -> u16 {
        self.auto_scale.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Les raccourcis laissent passer les touches jusqu'à l'accueil, le
    /// temps que Settings › Shortcuts en enregistre un.
    pub fn pause_shortcuts(&self, paused: bool) {
        self.shortcuts_paused
            .store(paused, std::sync::atomic::Ordering::Relaxed);
    }

    /// Settings › Shortcuts enregistre une touche en ce moment.
    pub fn shortcuts_paused(&self) -> bool {
        self.shortcuts_paused
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// L'action de l'OS liée à cette combinaison, s'il y en a une.
    pub fn shortcut(&self, combo: &Combo) -> Option<ShortcutAction> {
        if self
            .shortcuts_paused
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return None;
        }
        self.keymap
            .lock()
            .expect("verrou des raccourcis")
            .action_for(combo)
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

    /// Comme [`Views::open_in`], pour une app qui sait flotter (`pip`).
    /// Une vue qui flotte déjà reste où elle est.
    pub fn open_with(
        &self,
        app_id: &str,
        hub: Option<&str>,
        open: Option<&str>,
        title: &str,
        url: &str,
        pip: Option<PipSizes>,
    ) -> u64 {
        self.change(|s| {
            if let Some(view) = s
                .open
                .iter_mut()
                .find(|v| v.app_id == app_id && v.url == url)
            {
                if view.floating.is_none() {
                    view.beside = None;
                    s.focused = Some(view.id);
                }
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
                trail: None,
                pip,
                floating: None,
                beside: None,
                web: None,
                error: None,
                version: None,
            };
            s.commands
                .push_back(ViewCommand::Open(Box::new(view.clone())));
            s.open.push(view);
            s.focused = Some(s.next_id);
            s.next_id
        })
    }

    /// The version a view has just opened with (kept while it is open).
    pub fn opened_version(&self, id: u64, version: String) {
        let mut s = self.state.lock().expect("verrou des vues");
        if let Some(view) = s.open.iter_mut().find(|v| v.id == id) {
            view.version.get_or_insert(version);
        }
    }

    /// Fait flotter la vue `id` dans `frame` (ou, sans cadre, en bas à
    /// droite de la zone des apps, à sa taille de départ), ou déplace son
    /// cadre. Le cadre est ramené à la taille minimale de l'app et repasse
    /// au-dessus des autres vues flottantes. Si elle était au premier plan,
    /// l'accueil revient devant.
    pub fn float(&self, id: u64, frame: Option<FloatFrame>) -> Result<FloatFrame, FloatError> {
        self.change(|s| {
            let viewport = s.viewport;
            let i = s
                .open
                .iter()
                .position(|v| v.id == id)
                .ok_or(FloatError::NoView)?;
            let pip = s.open[i].pip.ok_or(FloatError::NotFloatable)?;
            let mut frame = frame.or(s.open[i].floating).unwrap_or_else(|| {
                let area = viewport.unwrap_or(Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: 1280.0,
                    height: 800.0,
                });
                let margin = 24.0;
                let width = pip.width + 2.0 * FloatFrame::BORDER;
                let height = pip.height + FloatFrame::BAR + FloatFrame::BORDER;
                FloatFrame {
                    x: (area.x + area.width - width - margin).max(0.0),
                    y: (area.y + area.height - height - margin).max(0.0),
                    width,
                    height,
                    bar: FloatFrame::BAR,
                }
            });
            frame.bar = frame.bar.clamp(16.0, 64.0);
            frame.width = frame.width.max(pip.min_width + 2.0 * FloatFrame::BORDER);
            frame.height = frame
                .height
                .max(pip.min_height + frame.bar + FloatFrame::BORDER);
            let mut view = s.open.remove(i);
            view.floating = Some(frame);
            view.beside = None;
            // La dernière de la liste est dessinée par-dessus les autres.
            s.open.push(view);
            if s.focused == Some(id) {
                s.focused = None;
            }
            Ok(frame)
        })
    }

    /// La vue `id` ne flotte plus et revient au premier plan.
    pub fn unfloat(&self, id: u64) -> bool {
        self.change(|s| match s.open.iter_mut().find(|v| v.id == id) {
            Some(v) if v.floating.is_some() => {
                v.floating = None;
                s.focused = Some(id);
                true
            }
            _ => false,
        })
    }

    /// Puts the view `id` beside what the home page shows, in this part of
    /// it, or moves it there. What was beside before goes back behind.
    pub fn put_beside(&self, id: u64, place: Viewport) -> bool {
        self.change(|s| {
            if !s.open.iter().any(|v| v.id == id) {
                return false;
            }
            for view in &mut s.open {
                view.beside = (view.id == id).then_some(place);
                if view.id == id {
                    view.floating = None;
                }
            }
            if s.focused == Some(id) {
                s.focused = None;
            }
            true
        })
    }

    /// The view beside, and where.
    pub fn beside(&self) -> Option<(u64, Viewport)> {
        self.read(|s| s.open.iter().find_map(|v| Some((v.id, v.beside?))))
    }

    /// Super+P : l'app du premier plan flotte (si elle le sait) ; sinon la
    /// dernière app qui flotte revient au premier plan.
    pub fn toggle_float(&self) {
        // Une visite est par-dessus : rien ne bouge dessous.
        if self.read(|s| s.visit.is_some()) {
            return;
        }
        if let Some(id) = self.focused() {
            let _ = self.float(id, None);
        } else if let Some(id) = self.read(|s| {
            s.open
                .iter()
                .rev()
                .find(|v| v.floating.is_some())
                .map(|v| v.id)
        }) {
            self.unfloat(id);
        }
    }

    /// Les vues qui flottent, de la plus basse à la plus haute : leur id et
    /// leur cadre.
    pub fn floating(&self) -> Vec<(u64, FloatFrame)> {
        self.read(|s| {
            s.open
                .iter()
                .filter_map(|v| v.floating.map(|f| (v.id, f)))
                .collect()
        })
    }

    /// Ouvre `url` en visite, par-dessus le reste ; une visite déjà ouverte
    /// charge cette adresse dans la même boîte. L'adresse doit être une
    /// page `https://` à nom de domaine (vérifié par l'appelant aussi).
    pub fn visit(&self, url: &str) -> Option<u64> {
        hubio_manifest::web::visit_host(url)?;
        Some(self.change(|s| {
            if let Some(v) = s.visit.as_mut() {
                // L'adresse affichée ne change que quand la page est là.
                v.pending = Some(url.to_owned());
                v.loading = true;
                // Une page morte n'a plus de WebView : on lui en refait une.
                let command = if std::mem::take(&mut v.crashed) {
                    ViewCommand::OpenVisit {
                        id: v.id,
                        url: url.to_owned(),
                    }
                } else {
                    ViewCommand::LoadVisit {
                        id: v.id,
                        url: url.to_owned(),
                    }
                };
                s.commands.push_back(command);
                return v.id;
            }
            s.next_id += 1;
            s.visit = Some(Visit {
                id: s.next_id,
                url: String::new(),
                pending: Some(url.to_owned()),
                title: None,
                can_go_back: false,
                can_go_forward: false,
                loading: true,
                loads: 0,
                crashed: false,
                frame: None,
                seen: Default::default(),
            });
            s.commands.push_back(ViewCommand::OpenVisit {
                id: s.next_id,
                url: url.to_owned(),
            });
            s.next_id
        }))
    }

    /// L'utilisateur vient de cliquer dans l'app `id`.
    pub fn note_app_click(&self, id: u64) {
        self.downloads.touch(id);
        let mut s = self.state.lock().expect("verrou des vues");
        s.app_click = Some((id, std::time::Instant::now()));
    }

    /// The last click of the person was in this view, and not used yet.
    pub fn just_clicked(&self, id: u64) -> bool {
        const GESTURE: std::time::Duration = std::time::Duration::from_millis(1500);
        self.read(|s| s.app_click)
            .is_some_and(|(view, at)| view == id && at.elapsed() <= GESTURE)
    }

    /// [`Self::just_clicked`], and the click is used now.
    pub fn take_click(&self, id: u64) -> bool {
        const GESTURE: std::time::Duration = std::time::Duration::from_millis(1500);
        let mut s = self.state.lock().expect("verrou des vues");
        s.app_click
            .take_if(|(view, at)| *view == id && at.elapsed() <= GESTURE)
            .is_some()
    }

    /// Une app Web veut aller sur un autre site : ouvert en visite seulement
    /// si c'est le geste de l'utilisateur, c'est-à-dire si l'app est devant,
    /// qu'il vient d'y cliquer (ce clic ne sert qu'une fois) et qu'aucune
    /// visite n'est ouverte (une page ne remplace pas ce qu'il lit). Un
    /// script, une redirection ou une app cachée n'ouvrent rien.
    pub fn visit_from_app(&self, app: u64, url: &str) -> Option<u64> {
        const GESTURE: std::time::Duration = std::time::Duration::from_millis(1500);
        {
            let mut s = self.state.lock().expect("verrou des vues");
            let clicked = s
                .app_click
                .is_some_and(|(id, at)| id == app && at.elapsed() <= GESTURE);
            let on_screen =
                s.focused == Some(app) || s.open.iter().any(|v| v.id == app && v.beside.is_some());
            if !clicked || s.visit.is_some() || s.popup.is_some() || !on_screen {
                return None;
            }
            s.app_click = None;
        }
        self.visit(url)
    }

    /// Ferme la visite ; faux s'il n'y en a pas. Le moteur oublie les sites
    /// qu'elle a contactés.
    pub fn close_visit(&self) -> bool {
        self.change(|s| match s.visit.take() {
            Some(v) => {
                s.closed.push((v.id, v.seen));
                s.commands.push_back(ViewCommand::CloseVisit { id: v.id });
                true
            }
            None => false,
        })
    }

    /// Les hôtes contactés par la visite fermée `id`, y compris pendant
    /// qu'elle s'éteint.
    pub fn closed_seen(&self, id: u64) -> Vec<String> {
        self.read(|s| {
            s.closed
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, seen)| seen.iter().cloned().collect())
                .unwrap_or_default()
        })
    }

    /// Demande au moteur d'oublier une seconde fois la visite fermée `id`.
    pub fn forget_again(&self, id: u64) {
        self.change(|s| s.commands.push_back(ViewCommand::ForgetVisit { id }));
    }

    /// La visite fermée `id` est oubliée : on ne garde pas sa trace.
    /// The core id of the Web page `id` that was just closed, once: the
    /// engine closes it in the core's list too (Ctrl+W, `window.close()`).
    pub fn take_closed_page(&self, id: u64) -> Option<String> {
        let mut s = self.state.lock().expect("verrou des vues");
        let i = s.closed_pages.iter().position(|(v, _)| *v == id)?;
        s.closed_pages.remove(i).1
    }

    /// Closes a view whose content process died. A Web page stays in the
    /// core's list (asleep): only its view goes.
    pub fn close_dead(&self, id: u64) -> bool {
        let closed = self.close(id);
        let mut s = self.state.lock().expect("verrou des vues");
        for (v, page) in s.closed_pages.iter_mut() {
            if *v == id {
                *page = None;
            }
        }
        closed
    }

    /// The hosts the open Web pages and the visit have contacted: a sweep
    /// must not sign them out under the user.
    pub fn live_seen(&self) -> Vec<String> {
        self.read(|s| {
            s.open
                .iter()
                .filter_map(|v| v.web.as_ref())
                .flat_map(|p| p.seen.iter().chain(&p.sites).cloned())
                .chain(s.visit.iter().flat_map(|v| v.seen.iter().cloned()))
                .collect()
        })
    }

    /// Asks the engine to read what the Web page `id` shows. False if
    /// `id` is not a Web page of a hub's Web tab, nor the visit. Each read has its number:
    /// a late answer to an earlier read is dropped.
    pub fn read_page(&self, id: u64) -> bool {
        self.change(|s| {
            let visit = s.visit.as_ref().map(|v| v.id);
            let open: Vec<u64> = s.open.iter().map(|v| v.id).chain(visit).collect();
            s.page_reads
                .retain(|(v, _, _)| *v != id && open.contains(v));
            let page = visit == Some(id) || s.open.iter().any(|v| v.id == id && v.web.is_some());
            if page {
                s.page_read_next += 1;
                let read = s.page_read_next;
                s.page_reads.push((id, read, None));
                s.commands.push_back(ViewCommand::ReadPage { id, read });
            }
            page
        })
    }

    /// The engine read the page `id` (see [`page_text_from`]).
    pub fn page_was_read(&self, id: u64, read: u64, text: Value) {
        let mut s = self.state.lock().expect("verrou des vues");
        if let Some(entry) = s
            .page_reads
            .iter_mut()
            .find(|(v, r, _)| *v == id && *r == read)
        {
            entry.2 = Some(text);
        }
    }

    /// What the page `id` showed: `None` while the read is running (or if
    /// none was asked), then the text once.
    pub fn take_page_text(&self, id: u64) -> Option<Value> {
        let mut s = self.state.lock().expect("verrou des vues");
        let i = s
            .page_reads
            .iter()
            .position(|(v, _, t)| *v == id && t.is_some())?;
        s.page_reads.remove(i).2
    }

    pub fn copy(&self, text: String) {
        self.change(|s| s.commands.push_back(ViewCommand::Copy(text)));
    }

    pub fn paste(&self) {
        self.change(|s| s.commands.push_back(ViewCommand::Paste));
    }

    /// Lists the inputs of the Web page or visit `id`, or (`fill`: the
    /// address they were listed at, what to write, and whether to take it
    /// back) writes in them. None: no such page, or no longer on that origin
    /// (the script checks it again, in the page). Gives the read's number.
    pub fn ask_form(&self, id: u64, fill: Option<(&str, &[Fill], bool)>) -> Option<u64> {
        self.change(|s| {
            let url = s
                .open
                .iter()
                .find(|v| v.id == id)
                .and_then(|v| v.web.as_ref())
                .map(|w| w.url.clone())
                .or_else(|| {
                    s.visit
                        .as_ref()
                        .filter(|v| v.id == id)
                        .map(|v| v.url.clone())
                })?;
            let script = match fill {
                None => crate::form::scan_script(),
                Some((from, items, clear)) => {
                    let origin = crate::form::origin(&url)?;
                    if crate::form::origin(from)? != origin {
                        return None;
                    }
                    crate::form::fill_script(&origin, items, clear)
                }
            };
            s.page_read_next += 1;
            let read = s.page_read_next;
            // An answer nobody took does not pile up.
            if s.form_reads.len() >= 16 {
                s.form_reads.remove(0);
            }
            s.form_reads.push((read, None));
            s.commands
                .push_back(ViewCommand::PageForm { id, read, script });
            Some(read)
        })
    }

    pub fn form_answered(&self, read: u64, answer: Value) {
        let mut s = self.state.lock().expect("verrou des vues");
        if let Some(entry) = s.form_reads.iter_mut().find(|(r, _)| *r == read) {
            entry.1 = Some(answer);
        }
    }

    /// The answer of a read, once.
    pub fn take_form(&self, read: u64) -> Option<Value> {
        let mut s = self.state.lock().expect("verrou des vues");
        let i = s
            .form_reads
            .iter()
            .position(|(r, a)| *r == read && a.is_some())?;
        s.form_reads.remove(i).1
    }

    /// The home page says which widget draft to draw out of sight.
    pub fn load_draft(&self, id: Option<String>) {
        self.change(|s| s.commands.push_back(ViewCommand::LoadDraft(id)));
    }

    /// The page that draws the draft is done.
    pub fn shoot_draft(&self, id: String) {
        self.change(|s| s.commands.push_back(ViewCommand::ShootDraft(id)));
    }

    pub fn request_sweep(&self) {
        self.change(|s| s.commands.push_back(ViewCommand::SweepSites));
    }

    pub fn forgotten(&self, id: u64) {
        let mut s = self.state.lock().expect("verrou des vues");
        s.closed.retain(|(i, _)| *i != id);
    }

    /// L'accueil dit où il dessine la feuille de la visite.
    pub fn set_visit_frame(&self, mut frame: FloatFrame) -> bool {
        frame.bar = frame.bar.clamp(Visit::BAR_MIN, Visit::BAR_MAX);
        self.change(|s| match s.visit.as_mut() {
            Some(v) => {
                v.frame = Some(frame);
                true
            }
            None => false,
        })
    }

    pub fn visit_nav(&self, nav: VisitNav) -> bool {
        // Une page morte : recharger, c'est la rouvrir à son adresse.
        let reopen = self.read(|s| match &s.visit {
            Some(v) if v.crashed => Some(v.url.clone()),
            _ => None,
        });
        if let Some(url) = reopen {
            return nav == VisitNav::Reload && self.visit(&url).is_some();
        }
        self.change(|s| match s.visit.as_mut() {
            Some(v) => {
                let id = v.id;
                // The engine does not say that a reload it was asked for starts.
                if nav == VisitNav::Reload {
                    v.loading = true;
                    v.loads += 1;
                }
                s.commands.push_back(ViewCommand::NavVisit { id, nav });
                true
            }
            None => false,
        })
    }

    /// La page de la visite `id` ne répond plus : la feuille reste, sans
    /// page, et propose de recharger.
    pub fn visit_crashed(&self, id: u64) {
        self.change(|s| {
            if let Some(v) = s.visit.as_mut().filter(|v| v.id == id) {
                v.crashed = true;
                v.loading = false;
                v.pending = None;
                v.can_go_back = false;
                v.can_go_forward = false;
            }
        });
    }

    /// Un processus de contenu a disparu : le moteur vérifie ses pages.
    pub fn probe_views(&self) {
        self.change(|s| s.commands.push_back(ViewCommand::ProbeViews));
    }

    pub fn reap_views(&self, round: u64) {
        self.change(|s| s.commands.push_back(ViewCommand::ReapViews { round }));
    }

    /// Les domaines gardés (apps Web), relus au plus toutes les trois
    /// secondes : l'accueil les demande à chaque sondage d'une visite.
    pub fn kept_cached(&self, read: impl FnOnce() -> Vec<String>) -> Vec<String> {
        let mut cache = self.kept.lock().expect("verrou des domaines gardés");
        match cache.as_ref() {
            Some((at, kept)) if at.elapsed() < std::time::Duration::from_secs(3) => kept.clone(),
            _ => {
                let kept = read();
                *cache = Some((std::time::Instant::now(), kept.clone()));
                kept
            }
        }
    }

    /// La visite, telle que l'accueil l'affiche.
    pub fn current_visit(&self) -> Option<Visit> {
        self.read(|s| s.visit.clone())
    }

    /// La visite à dessiner : son id et son cadre. Rien tant que l'accueil
    /// n'a pas dit où.
    pub fn visit_frame(&self) -> Option<(u64, FloatFrame)> {
        self.read(|s| {
            s.visit
                .as_ref()
                .filter(|v| !v.crashed)
                .and_then(|v| Some((v.id, v.frame?)))
        })
    }

    /// Le moteur suit la page de la visite `id` (adresse, titre, historique,
    /// chargement). Ne réveille pas le moteur : seul l'accueil le lit.
    pub fn update_visit(&self, id: u64, f: impl FnOnce(&mut Visit)) {
        let mut s = self.state.lock().expect("verrou des vues");
        if let Some(v) = s.visit.as_mut().filter(|v| v.id == id) {
            f(v);
        }
    }

    /// La visite `id` a contacté cet hôte (page ou ressource) : son site
    /// sera oublié à la fermeture. Compte encore pendant qu'elle s'éteint.
    pub fn visit_saw(&self, id: u64, host: &str) {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let mut s = self.state.lock().expect("verrou des vues");
        if let Some(v) = s.visit.as_mut().filter(|v| v.id == id) {
            v.seen.insert(host);
        } else if let Some(page) = s
            .open
            .iter_mut()
            .find(|v| v.id == id)
            .and_then(|v| v.web.as_mut())
        {
            page.seen.insert(host);
        } else if let Some((_, seen)) = s.closed.iter_mut().find(|(i, _)| *i == id) {
            seen.insert(host);
        }
    }

    /// Comme [`Views::open`], l'app pouvant être ouverte comme vue d'un hub
    /// (`hub`) sur une ressource (`open`). Une vue par adresse : la même app
    /// seule et dans un hub, ou sur deux docs, fait deux vues.
    pub fn open_in(
        &self,
        app_id: &str,
        hub: Option<&str>,
        open: Option<&str>,
        title: &str,
        url: &str,
    ) -> u64 {
        self.open_with(app_id, hub, open, title, url, None)
    }

    /// Met la vue `id` au premier plan ; faux si elle n'existe pas.
    /// Une vue qui flotte revient alors à sa place normale.
    pub fn focus(&self, id: u64) -> bool {
        self.change(|s| match s.open.iter_mut().find(|v| v.id == id) {
            Some(v) => {
                v.floating = None;
                v.beside = None;
                s.focused = Some(id);
                true
            }
            None => false,
        })
    }

    /// Ramène l'accueil devant (les apps restent ouvertes, cachées).
    pub fn home(&self) {
        self.change(|s| s.focused = None);
    }

    /// The look of Hubio changed (Settings › Appearance).
    pub fn repaint_apps(&self) {
        self.change(|s| s.commands.push_back(ViewCommand::Appearance));
    }

    /// Alt+Tab : l'app suivante (dans l'ordre d'ouverture), en revenant à
    /// l'accueil après la dernière. Les apps qui flottent restent à leur place.
    pub fn next(&self) {
        self.change(|s| {
            // Une visite est par-dessus : rien ne bouge dessous.
            if s.visit.is_some() {
                return;
            }
            let ids: Vec<u64> = s
                .open
                .iter()
                .filter(|v| v.floating.is_none() && v.beside.is_none())
                .map(|v| v.id)
                .collect();
            s.focused = match s.focused.and_then(|f| ids.iter().position(|i| *i == f)) {
                None => ids.first().copied(),
                Some(i) => ids.get(i + 1).copied(),
            };
        });
    }

    /// Ferme la vue `id` ; faux si elle n'existe pas. L'accueil revient devant
    /// si c'était l'app du premier plan.
    pub fn close(&self, id: u64) -> bool {
        if self.read(|s| s.visit.as_ref().is_some_and(|v| v.id == id)) {
            return self.close_visit();
        }
        self.change(|s| {
            let Some(i) = s.open.iter().position(|v| v.id == id) else {
                return false;
            };
            let view = s.open.remove(i);
            if s.focused == Some(id) {
                s.focused = None;
            }
            match view.web {
                // A Web page: its box is forgotten, like a visit's.
                Some(page) => {
                    s.closed_pages.push((id, page.page.clone()));
                    s.closed.push((id, page.seen));
                    s.commands.push_back(ViewCommand::CloseVisit { id });
                }
                None => s.commands.push_back(ViewCommand::Close(id)),
            }
            true
        })
    }

    /// Ferme l'app du premier plan, s'il y en a une.
    pub fn close_focused(&self) {
        // Ce qui est devant, c'est d'abord la visite.
        if self.close_visit() {
            return;
        }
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

    /// The app of this view says what it has open. True when that changed.
    pub fn set_trail(&self, id: u64, trail: Option<Value>) -> bool {
        let mut s = self.state.lock().expect("verrou des vues");
        match s.open.iter_mut().find(|v| v.id == id) {
            Some(v) if v.trail != trail => {
                v.trail = trail;
                true
            }
            _ => false,
        }
    }

    /// Opens `url` (https on a domain name) as a Web page of `hub`'s Web
    /// tab, in front. `None` if the address cannot be opened.
    pub fn open_page(&self, url: &str, hub: Option<&str>, page: Option<&str>) -> Option<u64> {
        let host = hubio_manifest::web::visit_host(url)?;
        Some(self.change(|s| {
            s.next_id += 1;
            let view = AppView {
                id: s.next_id,
                app_id: WEB_PAGE_APP.to_owned(),
                title: host,
                url: url.to_owned(),
                hub: hub.map(str::to_owned),
                open: None,
                content: None,
                trail: None,
                pip: None,
                floating: None,
                beside: None,
                error: None,
                version: None,
                web: Some(WebPage {
                    pending: Some(url.to_owned()),
                    loading: true,
                    page: page.map(str::to_owned),
                    ..WebPage::default()
                }),
            };
            s.commands
                .push_back(ViewCommand::Open(Box::new(view.clone())));
            s.open.push(view);
            s.focused = Some(s.next_id);
            s.next_id
        }))
    }

    /// A Web page moved to another hub (`None`: Home's Web tab): its view
    /// follows, so that the hub's Web tab shows it.
    pub fn set_page_hub(&self, id: u64, hub: Option<String>) -> bool {
        self.change(
            |s| match s.open.iter_mut().find(|v| v.id == id && v.web.is_some()) {
                Some(v) => {
                    v.hub = hub;
                    true
                }
                None => false,
            },
        )
    }

    /// Loads another address in the Web page `id`; false if there is no
    /// such page or the address cannot be opened.
    pub fn load_page(&self, id: u64, url: &str) -> bool {
        if hubio_manifest::web::visit_host(url).is_none() {
            return false;
        }
        self.change(|s| {
            let Some(page) = s
                .open
                .iter_mut()
                .find(|v| v.id == id)
                .and_then(|v| v.web.as_mut())
            else {
                return false;
            };
            page.pending = Some(url.to_owned());
            page.loading = true;
            s.commands.push_back(ViewCommand::LoadVisit {
                id,
                url: url.to_owned(),
            });
            true
        })
    }

    /// Back, forward or reload in the Web page `id`.
    pub fn nav_page(&self, id: u64, nav: VisitNav) -> bool {
        self.change(|s| {
            let Some(page) = s
                .open
                .iter_mut()
                .find(|v| v.id == id)
                .and_then(|v| v.web.as_mut())
            else {
                return false;
            };
            // The engine does not say that a reload it was asked for starts.
            if nav == VisitNav::Reload {
                page.loading = true;
                page.loads += 1;
            }
            s.commands.push_back(ViewCommand::NavVisit { id, nav });
            true
        })
    }

    /// The app in the view `id` hit an error it did not catch. Its words are
    /// the page's own: one line, short, and the first one only.
    pub fn note_error(&self, id: u64, text: &str) {
        let line: String = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        let mut s = self.state.lock().expect("verrou des vues");
        if let Some(view) = s.open.iter_mut().find(|v| v.id == id)
            && view.error.is_none()
            && !line.is_empty()
        {
            view.error = Some(line);
        }
    }

    /// The engine follows the Web page `id` (address, title, history,
    /// loading). Does not wake the engine: only the home page reads it.
    pub fn update_page(&self, id: u64, f: impl FnOnce(&mut WebPage)) {
        let mut s = self.state.lock().expect("verrou des vues");
        if let Some(page) = s
            .open
            .iter_mut()
            .find(|v| v.id == id)
            .and_then(|v| v.web.as_mut())
        {
            f(page);
            // Each address its main frame shows adds its site.
            if let Some(site) = hubio_manifest::web::visit_host(&page.url)
                .and_then(|h| hubio_manifest::web::site_of(&h))
                && page.sites.len() < 32
            {
                page.sites.insert(site);
            }
        }
    }

    /// The home page draws itself over this part of the app zone (CSS
    /// pixels), or nowhere.
    pub fn set_overlay(&self, overlay: Option<Viewport>) {
        self.change(|s| s.overlay = overlay);
    }

    /// The popup over a field of a Web page, or none.
    pub fn set_field_popup(&self, popup: Option<FieldPopup>) {
        self.change(|s| s.field_popup = popup);
    }

    pub fn field_popup(&self) -> Option<FieldPopup> {
        self.read(|s| s.field_popup)
    }

    pub fn overlay(&self) -> Option<Viewport> {
        self.read(|s| s.overlay)
    }

    /// The home page draws itself over everything, here (CSS pixels), the
    /// rest darkened by `dim` (0 to 1); or nowhere.
    pub fn set_popup(&self, popup: Option<Popup>) {
        self.change(|s| s.popup = popup);
    }

    pub fn popup(&self) -> Option<Popup> {
        self.read(|s| s.popup)
    }

    /// The bar that finds words in a page is here, over everything but a
    /// popup; or nowhere.
    pub fn set_find_bar(&self, bar: Option<Viewport>) {
        self.change(|s| s.find_bar = bar);
    }

    pub fn find_bar(&self) -> Option<Viewport> {
        self.read(|s| s.find_bar)
    }

    /// Who a view belongs to, as the person knows it: the site a Web page
    /// is really on, the name of an app. `None`: the home page.
    pub fn name_of(&self, view: u64) -> Option<String> {
        self.read(|s| {
            if let Some(v) = s.visit.as_ref().filter(|v| v.id == view) {
                return v.host();
            }
            let v = s.open.iter().find(|v| v.id == view)?;
            match &v.web {
                Some(web) => hubio_manifest::web::visit_host(&web.url),
                None => Some(v.title.clone()),
            }
        })
    }

    /// Something for the engine to do next.
    pub fn command(&self, command: ViewCommand) {
        self.change(|s| s.commands.push_back(command));
    }

    /// A page wants a window of its own (`target=_blank`, « Open in a new
    /// tab »): a page of the same Web tab, the same sheet for a visit, a
    /// visit for a Web app. Only an address that may be visited, and only
    /// if the person has just clicked there (`asked`: they chose it in a
    /// menu).
    pub fn open_link(&self, view: u64, url: &str, asked: bool) -> bool {
        const GESTURE: std::time::Duration = std::time::Duration::from_millis(1500);
        if hubio_manifest::web::visit_host(url).is_none() {
            return false;
        }
        let (visit, page, clicked) = {
            let mut s = self.state.lock().expect("verrou des vues");
            let clicked = asked
                || s.app_click
                    .is_some_and(|(id, at)| id == view && at.elapsed() <= GESTURE);
            // One window for one click.
            if clicked {
                s.app_click = None;
            }
            (
                s.visit.as_ref().is_some_and(|v| v.id == view),
                s.open.iter().any(|v| v.id == view && v.web.is_some()),
                clicked,
            )
        };
        if !clicked {
            return false;
        }
        if page {
            self.command(ViewCommand::OpenLink {
                view,
                url: url.to_owned(),
            });
            return true;
        }
        // Over an app, a visit; from a visit, the same one goes there.
        (visit || self.current_visit().is_none()) && self.visit(url).is_some()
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
                    "pip": v.pip, "floating": v.floating, "beside": v.beside,
                    "web": v.web.as_ref().map(|w| w.json(self.sites.zoom(&w.url))),
                    "error": v.error, "trail": v.trail,
                })
            }))
            .collect()
        })
    }
}

/// Pourquoi une vue ne peut pas flotter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatError {
    NoView,
    /// L'app ne le déclare pas (pas de table `[pip]`).
    NotFloatable,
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
        UnixStream::connect(socket).map_err(|e| format!("compositor unreachable: {e}"))?;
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
    serde_json::from_str(&line).map_err(|e| format!("unreadable compositor reply: {e}"))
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

/// Longest page text kept for Hubio, and longest selection.
pub const PAGE_TEXT_MAX: usize = 20_000;
pub const PAGE_SELECTION_MAX: usize = 8_000;

/// The script that reads what a Web page shows: its selection and its
/// visible text, as JSON. The page can lie (it runs in the page's world):
/// what it gives is data from the site, never trusted.
pub const READ_PAGE_SCRIPT: &str = "(function(){try{\
var w=function(t){return String(t).replace(/[\\ud800-\\udbff](?![\\udc00-\\udfff])|(?<![\\ud800-\\udbff])[\\udc00-\\udfff]/g,'');};\
var s=String(window.getSelection?window.getSelection():'');\
var b=document.body?document.body.innerText:'';\
return JSON.stringify({url:String(location.href),selection:w(s.slice(0,8001)),text:w(String(b).slice(0,20001))});}catch(e){return '{}';}})()";

/// Longest answer parsed from a page (it writes it: it could be huge).
const PAGE_ANSWER_MAX: usize = 400_000;

/// The page's answer, checked and cut: `{selection, text, truncated}`.
pub fn page_text_from(answer: Option<&str>) -> Value {
    let parsed: Value = answer
        .filter(|a| a.len() <= PAGE_ANSWER_MAX)
        .and_then(|a| serde_json::from_str(a).ok())
        .unwrap_or(Value::Null);
    let cut = |v: &Value, max: usize| -> (String, bool) {
        let t = v.as_str().unwrap_or("");
        let clean: String = t
            .chars()
            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
            .collect();
        let long = clean.chars().count() > max;
        (clean.chars().take(max).collect(), long)
    };
    let (selection, cut_sel) = cut(&parsed["selection"], PAGE_SELECTION_MAX);
    let (text, cut_text) = cut(&parsed["text"], PAGE_TEXT_MAX);
    let url = parsed["url"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(8192)
        .collect::<String>();
    json!({"ok": parsed.is_object(), "url": url, "selection": selection.trim(), "text": text.trim(),
           "truncated": cut_sel || cut_text})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_text_is_checked_and_cut() {
        let t = page_text_from(Some(
            r#"{"url":"https://a.com/x","selection":" hi ","text":"a\u0007b"}"#,
        ));
        assert_eq!(t["ok"], true);
        assert_eq!(t["url"], "https://a.com/x");
        assert_eq!(t["selection"], "hi");
        assert_eq!(t["text"], "ab");
        let long = format!(r#"{{"text":"{}"}}"#, "x".repeat(PAGE_TEXT_MAX + 5));
        assert_eq!(page_text_from(Some(&long))["truncated"], true);
        assert_eq!(page_text_from(Some("not json"))["ok"], false);
        assert_eq!(
            page_text_from(Some(&"x".repeat(PAGE_ANSWER_MAX + 1)))["ok"],
            false
        );
        assert_eq!(page_text_from(None)["ok"], false);
    }

    fn write(root: &Path, path: &str, content: &str) {
        let full = root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, content).unwrap();
    }

    #[test]
    fn reads_the_machine_status() {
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
    fn machine_without_network_or_battery() {
        let root = tempfile::tempdir().unwrap();
        let info = SystemInfo::read_from(root.path(), false);
        assert_eq!(info.hostname, "hubio");
        assert_eq!(info.network.kind, "none");
        assert_eq!(info.battery, None);
    }

    #[test]
    fn an_app_floats_above_the_rest() {
        let views = Views::new();
        views.set_viewport(Viewport {
            x: 0.0,
            y: 40.0,
            width: 1440.0,
            height: 860.0,
        });
        let docs = views.open("org.hubio.docs", "Docs", "hubio://app/org.hubio.docs/");
        let pip = PipSizes {
            width: 320.0,
            height: 220.0,
            min_width: 220.0,
            min_height: 150.0,
        };
        let url = "hubio://app/org.atelier.focus-timer/index.html";
        let timer = views.open_with(
            "org.atelier.focus-timer",
            None,
            None,
            "Focus timer",
            url,
            Some(pip),
        );
        assert_eq!(views.focused(), Some(timer));
        // Une app qui ne le déclare pas ne flotte pas.
        assert_eq!(views.float(docs, None), Err(FloatError::NotFloatable));
        assert_eq!(views.float(99, None), Err(FloatError::NoView));

        // Sans cadre : en bas à droite de la zone des apps, à sa taille de
        // départ, et l'accueil revient devant.
        let frame = views.float(timer, None).unwrap();
        assert_eq!((frame.width, frame.height), (322.0, 253.0));
        assert_eq!(
            (frame.x, frame.y),
            (1440.0 - 322.0 - 24.0, 900.0 - 253.0 - 24.0)
        );
        assert_eq!(views.focused(), None);
        assert_eq!(views.floating(), vec![(timer, frame)]);
        let content = frame.content();
        assert_eq!((content.width, content.height), (320.0, 220.0));

        // On la déplace ; trop petite, elle reprend sa taille minimale.
        let moved = views
            .float(
                timer,
                Some(FloatFrame {
                    x: 10.0,
                    y: 50.0,
                    width: 50.0,
                    height: 50.0,
                    bar: 32.0,
                }),
            )
            .unwrap();
        assert_eq!((moved.x, moved.width, moved.height), (10.0, 222.0, 183.0));

        // Alt+Tab passe les apps qui flottent ; rouvrir l'app la laisse flotter.
        views.focus(docs);
        views.next();
        assert_eq!(views.focused(), None);
        assert_eq!(
            views.open_with(
                "org.atelier.focus-timer",
                None,
                None,
                "Focus timer",
                url,
                Some(pip)
            ),
            timer
        );
        assert_eq!(views.focused(), None);
        assert_eq!(views.windows_json()[2]["floating"]["x"], 10.0);

        // Super+P sans app devant : la dernière qui flotte revient.
        views.toggle_float();
        assert_eq!(views.focused(), Some(timer));
        assert!(views.floating().is_empty());
        // Super+P de nouveau : elle flotte, à son dernier cadre oublié.
        views.toggle_float();
        assert_eq!(views.floating().len(), 1);
        assert!(views.unfloat(timer));
        assert!(!views.unfloat(timer));
        assert!(views.close(timer));
    }

    #[test]
    fn an_app_beside_what_one_does() {
        let views = Views::new();
        let docs = views.open("org.hubio.docs", "Docs", "hubio://app/docs/");
        let tables = views.open("org.hubio.tables", "Tables", "hubio://app/tables/");
        let place = Viewport {
            x: 720.0,
            y: 74.0,
            width: 720.0,
            height: 826.0,
        };
        // The one in front goes beside: the home page is in front.
        assert!(views.put_beside(tables, place));
        assert_eq!(views.beside(), Some((tables, place)));
        assert_eq!(views.focused(), None);
        assert!(!views.put_beside(99, place));
        assert_eq!(views.beside(), Some((tables, place)));

        // The switcher leaves it there.
        views.next();
        assert_eq!(views.focused(), Some(docs));
        views.next();
        assert_eq!(views.focused(), None);

        // Only one at a time: the other goes back behind.
        views.focus(docs);
        assert!(views.put_beside(docs, place));
        assert_eq!(views.beside(), Some((docs, place)));
        assert_eq!(views.windows_json()[2]["beside"], Value::Null);

        // Opened again, it takes the whole screen.
        views.open("org.hubio.docs", "Docs", "hubio://app/docs/");
        assert_eq!(views.focused(), Some(docs));
        assert_eq!(views.beside(), None);
    }

    #[test]
    fn a_visited_web_page() {
        let views = Views::new();
        // Seulement une page https à nom de domaine.
        for bad in [
            "http://lisboacard.org/",
            "https://192.168.1.1/",
            "https://localhost/",
            "hubio://ui/",
            "file:///etc/passwd",
            "https://user@lisboacard.org/",
            "https://lisboacard.org./",
            "https://127.0.0.0x1/",
        ] {
            assert_eq!(views.visit(bad), None, "{bad}");
        }
        assert!(views.take_commands().is_empty());
        assert!(!views.close_visit());

        let docs = views.open("org.hubio.docs", "Docs", "hubio://app/org.hubio.docs/");
        let id = views.visit("https://www.lisboacard.org/prices").unwrap();
        assert_ne!(id, docs);
        // L'app reste devant : la visite est par-dessus, elle ne prend pas sa place.
        assert_eq!(views.focused(), Some(docs));
        assert_eq!(views.list().len(), 1);
        // Pas dessinée tant que l'accueil n'a pas dit où.
        assert_eq!(views.visit_frame(), None);
        let frame = FloatFrame {
            x: 160.0,
            y: 64.0,
            width: 1120.0,
            height: 780.0,
            bar: 1000.0,
        };
        assert!(views.set_visit_frame(frame));
        let (shown, f) = views.visit_frame().unwrap();
        assert_eq!((shown, f.bar), (id, Visit::BAR_MAX));

        // Tant que la page n'est pas là, le bandeau ne nomme aucun site.
        let json = views.current_visit().unwrap().json(&[], 100);
        assert_eq!(json["host"], Value::Null);
        assert_eq!(json["pending_host"], "www.lisboacard.org");
        // Une visite par-dessus : les raccourcis ne touchent pas l'app dessous.
        views.next();
        views.toggle_float();
        assert_eq!(views.focused(), Some(docs));

        // Le moteur suit la page ; le site affiché est calculé par le shell.
        views.update_visit(id, |v| {
            v.url = "https://shop.lisboacard.org/cart?x=1".into();
            v.pending = None;
            v.title = Some("Cart\u{202E}\n".into());
            v.can_go_back = true;
            v.loading = false;
        });
        views.update_visit(id + 1, |v| v.title = Some("another view".into()));
        let kept = ["lisboacard.org".to_string()];
        assert_eq!(
            views.current_visit().unwrap().json(&kept, 100)["kept"],
            true
        );
        let json = views.current_visit().unwrap().json(&[], 100);
        assert_eq!(json["kept"], false);
        assert_eq!(json["host"], "shop.lisboacard.org");

        assert_eq!(json["site"], "lisboacard.org");
        assert_eq!(json["title"], "Cart");
        assert_eq!(json["can_go_back"], true);

        // Les hôtes contactés (pages et ressources).
        for host in [
            "www.lisboacard.org",
            "shop.lisboacard.org",
            "cdn.tracker.example",
            "user.github.io",
            "www.youtube.com",
        ] {
            views.visit_saw(id, host);
        }
        // Un autre lien : la même visite, la même boîte ; le bandeau garde
        // le site affiché tant que la nouvelle page n'est pas là.
        assert_eq!(views.visit("https://www.carris.pt/"), Some(id));
        let json = views.current_visit().unwrap().json(&[], 100);
        assert_eq!(json["host"], "shop.lisboacard.org");
        assert_eq!(json["pending_host"], "www.carris.pt");
        assert!(views.visit_nav(VisitNav::Back));
        assert!(views.close(id));
        assert_eq!(views.current_visit(), None);
        assert!(!views.visit_nav(VisitNav::Reload));
        assert!(!views.set_visit_frame(frame));
        let commands = views.take_commands();
        assert_eq!(
            commands[1..],
            [
                ViewCommand::OpenVisit {
                    id,
                    url: "https://www.lisboacard.org/prices".into()
                },
                ViewCommand::LoadVisit {
                    id,
                    url: "https://www.carris.pt/".into()
                },
                ViewCommand::NavVisit {
                    id,
                    nav: VisitNav::Back
                },
                ViewCommand::CloseVisit { id },
            ]
        );
        // Une requête partie pendant que la page s'éteint compte encore.
        views.visit_saw(id, "late.example");
        let seen = views.closed_seen(id);
        assert_eq!(seen.len(), 6);
        // À la fermeture, on efface sous les noms du moteur : le site de
        // chaque hôte contacté (un suffixe public comme github.io est rangé
        // sous l'hôte entier), sauf les sites gardés comme apps Web, et
        // jamais un site que la visite n'a pas touché.
        let stored: Vec<String> = [
            "lisboacard.org",
            "tracker.example",
            "user.github.io",
            "youtube.com",
            "google.com",
            "late.example",
            "elsewhere.org",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            sites_to_forget(
                &stored,
                &seen,
                &["youtube.com".into(), "accounts.google.com".into()]
            ),
            [
                "lisboacard.org",
                "tracker.example",
                "user.github.io",
                "late.example"
            ]
        );
        // Un droit sur un sous-domaine garde tout le site (unité du moteur).
        assert!(
            sites_to_forget(
                &["google.com".into()],
                &["www.google.com".into()],
                &["accounts.google.com".into()]
            )
            .is_empty()
        );
        views.forget_again(id);
        assert_eq!(views.take_commands(), [ViewCommand::ForgetVisit { id }]);
        views.forgotten(id);
        assert!(views.closed_seen(id).is_empty());

        // Une app Web n'ouvre une visite que sur un clic récent de
        // l'utilisateur dans cette app, devant, et sans visite ouverte.
        assert_eq!(views.visit_from_app(docs, "https://www.carris.pt/"), None);
        views.note_app_click(docs);
        assert_eq!(
            views.visit_from_app(docs + 50, "https://www.carris.pt/"),
            None
        );
        let second = views
            .visit_from_app(docs, "https://www.carris.pt/")
            .unwrap();
        // Le clic ne sert qu'une fois, et une visite ouverte n'est pas remplacée.
        views.note_app_click(docs);
        assert_eq!(views.visit_from_app(docs, "https://evil.example/"), None);
        // La page meurt : la feuille reste, sans page ; recharger la rouvre
        // à son adresse, dans une nouvelle WebView.
        views.update_visit(second, |v| {
            v.url = v.pending.take().unwrap();
        });
        views.set_visit_frame(frame);
        views.take_commands();
        views.visit_crashed(second);
        assert_eq!(views.visit_frame(), None);
        assert_eq!(
            views.current_visit().unwrap().json(&[], 100)["crashed"],
            true
        );
        assert!(!views.visit_nav(VisitNav::Back));
        assert!(views.visit_nav(VisitNav::Reload));
        assert_eq!(
            views.take_commands(),
            [ViewCommand::OpenVisit {
                id: second,
                url: "https://www.carris.pt/".into()
            }]
        );
        assert!(views.visit_frame().is_some());
        // Super+Q ferme la visite, pas l'app dessous.
        views.close_focused();
        assert_eq!(views.current_visit(), None);
        assert_eq!(views.focused(), Some(docs));
        assert!(second > id);
        // L'app n'a pas bougé.
        assert_eq!(views.focused(), Some(docs));
    }

    #[test]
    fn apps_in_the_shell_engine() {
        let views = Views::new();
        assert_eq!(views.focused(), None);
        let docs = views.open(
            "org.hubio.docs",
            "Docs",
            "hubio://app/org.hubio.docs/index.html",
        );
        let hello = views.open(
            "org.hubio.hello",
            "Bonjour",
            "hubio://app/org.hubio.hello/index.html",
        );
        assert_eq!((docs, hello), (1, 2));
        assert_eq!(views.focused(), Some(hello));
        // Rouvrir une app déjà ouverte (même adresse) la ramène devant, sans
        // nouvelle vue.
        assert_eq!(
            views.open(
                "org.hubio.docs",
                "Docs",
                "hubio://app/org.hubio.docs/index.html"
            ),
            docs
        );
        assert_eq!(views.focused(), Some(docs));
        let commands = views.take_commands();
        assert_eq!(commands.len(), 2);
        assert!(matches!(&commands[0], ViewCommand::Open(v) if v.app_id == "org.hubio.docs"));
        assert!(views.take_commands().is_empty());

        // Alt+Tab : Docs → Bonjour → accueil → Docs.
        views.next();
        assert_eq!(views.focused(), Some(hello));
        views.next();
        assert_eq!(views.focused(), None);
        views.next();
        assert_eq!(views.focused(), Some(docs));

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
    fn the_engine_is_woken_up() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let views = Views::new();
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        views.set_waker(move || {
            c.fetch_add(1, Ordering::SeqCst);
        });
        views.open("org.hubio.docs", "Docs", "u");
        views.home();
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn without_compositor() {
        assert!(Compositor::none().request(&json!({"op":"list"})).is_none());
    }

    #[test]
    fn at_start_only_sites_nothing_keeps_are_forgotten() {
        let stored: Vec<String> = [
            "mail.google.com",
            "google.com",
            "tracker.net",
            "ui",
            "www.youtube.com",
        ]
        .map(String::from)
        .to_vec();
        let kept = ["google.com".to_owned(), "youtube.com".to_owned()];
        assert_eq!(sites_not_kept(&stored, &kept), ["tracker.net"]);
        assert_eq!(sites_not_kept(&stored, &[]).len(), 4);
    }

    #[test]
    fn web_pages_of_a_hub_are_views_forgotten_on_close() {
        let views = Views::new();
        assert_eq!(
            views.open_page("http://example.com/", Some("lisbon"), None),
            None
        );
        assert_eq!(
            views.open_page("hubio://app/x/", Some("lisbon"), None),
            None
        );
        let a = views
            .open_page("https://www.lisboacard.org/", Some("lisbon"), Some("p1"))
            .unwrap();
        let b = views
            .open_page("https://www.carris.pt/", Some("lisbon"), None)
            .unwrap();
        assert_ne!(a, b);
        assert_eq!(views.focused(), Some(b));
        let w = views.windows_json();
        assert_eq!(w[1]["app_id"], WEB_PAGE_APP);
        assert_eq!(w[1]["hub"], "lisbon");
        // Nothing is named before the page shows.
        assert_eq!(w[1]["web"]["host"], Value::Null);
        assert_eq!(w[1]["web"]["pending_host"], "www.lisboacard.org");
        assert_eq!(w[1]["web"]["page"], "p1");

        views.update_page(a, |p| {
            p.url = "https://shop.lisboacard.org/".into();
            p.pending = None;
            p.title = Some("Cart\u{202E}".into());
        });
        let w = views.windows_json();
        assert_eq!(w[1]["web"]["site"], "lisboacard.org");
        assert_eq!(w[1]["web"]["title"], "Cart");

        assert!(views.load_page(a, "https://www.metrolisboa.pt/"));
        assert!(!views.load_page(a, "ftp://x.pt/"));
        assert!(views.nav_page(a, VisitNav::Back));
        assert!(!views.nav_page(999, VisitNav::Back));

        views.visit_saw(a, "shop.lisboacard.org");
        views.visit_saw(a, "cdn.tracker.example");
        views.take_commands();
        assert!(views.close(a));
        // Closed like a visit: its box is forgotten.
        assert_eq!(views.take_commands(), [ViewCommand::CloseVisit { id: a }]);
        let mut seen = views.closed_seen(a);
        seen.sort();
        assert_eq!(seen, ["cdn.tracker.example", "shop.lisboacard.org"]);
        // Still counted while it shuts down, then forgotten.
        views.visit_saw(a, "late.example");
        assert_eq!(views.closed_seen(a).len(), 3);
        views.forgotten(a);
        assert!(views.closed_seen(a).is_empty());

        let popup = FieldPopup {
            view: 1,
            place: Viewport {
                x: 1.0,
                y: 2.0,
                width: 300.0,
                height: 80.0,
            },
            arrows: true,
            enter: false,
        };
        views.set_field_popup(Some(popup));
        assert_eq!(views.field_popup(), Some(popup));
        views.set_field_popup(None);
        assert_eq!(views.field_popup(), None);
        // The overlay of the Web tab's sidebar.
        let r = Viewport {
            x: 0.0,
            y: 40.0,
            width: 6.0,
            height: 900.0,
        };
        views.set_overlay(Some(r));
        assert_eq!(views.overlay(), Some(r));
        views.set_overlay(None);
        assert_eq!(views.overlay(), None);
    }
}
