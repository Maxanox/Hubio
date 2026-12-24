//! Le pont entre l'interface et le cœur : traduit une URL `hubio://` en réponse.
//!
//! - `hubio://core/<méthode>?params=<JSON encodé>` appelle le cœur. Seules les
//!   méthodes de l'utilisateur passent (créer ou arrêter une tâche, approuver,
//!   lire l'audit…) : une page ne peut pas se faire passer pour un agent.
//! - `hubio://ui/<chemin>` sert les fichiers de l'interface du shell (le build
//!   SvelteKit, `ui/build`). Un chemin sans extension introuvable renvoie
//!   `index.html`, pour le routage côté client de SvelteKit.
//! - `hubio://app/<id du composant>/<chemin>` sert les fichiers d'une app.
//! - `hubio://shell/<action>` : la session de l'accueil (ouvrir une app, lister
//!   et basculer les apps ouvertes, état de la machine). Voir [`crate::session`].
//!
//! - `hubio://api/<outil>?params=<JSON encodé>` : une fenêtre d'app appelle un
//!   outil de fichiers (méthode `app_tool` du cœur), dans la limite des
//!   capabilities de son `hubio.toml`.
//!
//! Le pont a un rôle. L'accueil (`hubio://ui/`) a tout. Une app ne voit que
//! ses propres fichiers et `hubio://api/` : ni les méthodes du cœur, ni la
//! session, ni les autres apps. Toutes les apps tournent dans le moteur de
//! l'accueil, une WebView par app, et chaque WebView a son propre pont
//! (voir [`Bridge::app_bridge`]) : le rôle est attaché à la WebView, pas à
//! l'URL demandée. C'est le pont, pas la page, qui dit au cœur de quelle app
//! vient l'appel.
//!
//! Seulement GET : l'interception de Servo ne donne pas le corps des requêtes.
//! Ce pont ne doit servir qu'à l'interface écrite par Hubio, jamais au Web tiers.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use hubio_core::Core;
use hubio_core::client::CoreClient;
use hubio_core::protocol::{Request, Response};
use hubio_protocol::shortcuts::Keymap;
use serde_json::{Value, json};

use crate::machine::Machine;
use crate::session::{
    Compositor, ContentBox, FieldPopup, FloatError, FloatFrame, PipSizes, Popup, SystemInfo,
    Viewport, Views, Visit, VisitNav,
};
use crate::sites::Zoom;

/// Décalage des identifiants des fenêtres invitées (compositeur) dans la
/// liste du basculeur, pour ne pas les confondre avec les vues du shell.
pub const GUEST: u64 = 1 << 40;

/// Méthodes du cœur ouvertes à l'interface.
pub const UI_METHODS: &[&str] = &[
    "ping",
    "list_components",
    "create_task",
    "cancel_task",
    "pause_task",
    "resume_task",
    "extend_budget",
    "continue_task",
    "list_threads",
    "thread_activity",
    "list_tasks",
    "write_to_thread",
    "mark_thread_seen",
    "task_events",
    "task_stream",
    "wait_changes",
    "relabel_task",
    "undo_task",
    "list_changes",
    "list_pending",
    "resolve",
    "answer_question",
    "request_status",
    "audit_tail",
    "get_component",
    "tool_catalog",
    "create_agent",
    "update_agent",
    "delete_agent",
    "list_apps",
    "approve_app",
    "revoke_app",
    "delete_app",
    "components_overview",
    "set_component_enabled",
    "install_component",
    "delete_component",
    "resolve_component_update",
    "store_catalog",
    "store_refresh",
    "store_install",
    "get_settings",
    "set_settings",
    "get_safety",
    "set_safety",
    "test_cloud",
    "updates",
    "list_connections",
    "create_connection",
    "update_connection",
    "delete_connection",
    "search",
    "os_search",
    "os_related",
    "os_map",
    "os_timeline",
    "list_hubs",
    "get_hub",
    "clear_conversation",
    "conversation_marks",
    "note_use",
    "recent_uses",
    "pulse_view",
    "widget_draft",
    "widget_drawn",
    "get_appearance",
    "set_appearance",
    "pulse_control",
    "set_pulse_settings",
    "web_pages",
    "web_page_save",
    "web_page_close",
    "web_page_reopen",
    "web_pages_clear_closed",
    "set_web_page_settings",
    "web_page_rename",
    "web_group_rename",
    "web_group_remove",
    "web_pages_tidy",
    "web_page_text_set",
    "web_page_move",
    "web_group_make_hub",
    "agenda",
    "agenda_save",
    "agenda_mark",
    "agenda_undo",
    "calendars",
    "agenda_run",
    "files",
    "file_preview",
    "files_recent",
    "files_trashed",
    "files_change",
    "files_undo",
    "get_home_layout",
    "widget_action",
    "set_home_layout",
    "set_home_settings",
    "home_respond",
    "list_memories",
    "save_memory",
    "confirm_memory",
    "delete_memory",
    "clear_memories",
    "set_memory_settings",
    "get_profile",
    "set_profile_field",
    "set_profile_access",
    "clear_profile",
    "web_form_settings",
    "set_web_form_settings",
    "web_form_match",
    "web_form_fill",
    "create_hub",
    "update_hub",
    "delete_hub",
    "add_to_hub",
    "remove_from_hub",
    "preview_hub_member",
    "hub_board",
    "hub_glances",
    "hub_board_act",
    "app_context",
    "set_task_hub",
    "grant_in_hub",
    "revoke_in_hub",
];

/// The methods that can take long: the core waits for something, or asks a
/// model, a registry or a site. Each gets a connection of its own, so that
/// nothing else waits behind it.
const SLOW_METHODS: &[&str] = &[
    "wait_changes",
    "test_cloud",
    "store_refresh",
    "store_install",
    "install_component",
];

/// How a request that needs the core is answered, away from the engine's
/// thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    /// One after the other, in order.
    Queue,
    /// On its own.
    Alone,
    /// The user's files, one after the other, beside the calls.
    Files,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl BridgeResponse {
    fn json(status: u16, value: &impl serde::Serialize) -> Self {
        Self {
            status,
            content_type: "application/json",
            body: serde_json::to_vec(value).expect("JSON sérialisable"),
        }
    }

    pub(crate) fn error(status: u16, msg: impl std::fmt::Display) -> Self {
        Self::json(status, &Response::err(msg))
    }

    /// The shell itself failed (500).
    pub fn failed(msg: impl std::fmt::Display) -> Self {
        Self::error(500, msg)
    }

    /// Une requête refusée (403).
    pub fn forbidden(msg: impl std::fmt::Display) -> Self {
        Self::error(403, msg)
    }
}

/// Lien vers le cœur : par la socket de `hubiod`, ou un cœur dans le processus
/// (développement, tests).
pub enum CoreLink {
    Socket(CoreClient),
    InProcess(Box<Core>),
}

impl CoreLink {
    fn call(&mut self, request: Request) -> anyhow::Result<Response> {
        match self {
            CoreLink::Socket(client) => client.call(&request),
            CoreLink::InProcess(core) => Ok(core.handle(request)),
        }
    }

    /// Another connection to the same core, if it is behind a socket.
    fn another(&self) -> Option<Self> {
        match self {
            CoreLink::Socket(client) => client.another().ok().map(Self::Socket),
            CoreLink::InProcess(_) => None,
        }
    }
}

fn another(spare: Option<&Mutex<CoreLink>>) -> Option<CoreLink> {
    spare?.lock().expect("verrou du lien").another()
}

/// The folder of the files given to pages of the Web: private, one per shell.
static UPLOADS: Mutex<Option<tempfile::TempDir>> = Mutex::new(None);

pub fn uploads() -> Result<PathBuf, String> {
    let mut dir = UPLOADS.lock().unwrap_or_else(|e| e.into_inner());
    if dir.is_none() {
        forget_old_uploads();
        let prefix = format!("{UPLOADS_NAME}{}-", std::process::id());
        let made = tempfile::Builder::new()
            .prefix(&prefix)
            .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .tempdir();
        *dir = Some(made.map_err(|e| format!("no folder to prepare the file in: {e}"))?);
    }
    Ok(dir.as_ref().expect("just made").path().to_owned())
}

const UPLOADS_NAME: &str = "hubio-uploads-";

/// The copies of a shell that did not stop by itself: its number is in the
/// name of its folder.
fn forget_old_uploads() {
    for entry in std::fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name();
        let pid = name
            .to_str()
            .and_then(|n| n.strip_prefix(UPLOADS_NAME))
            .and_then(|n| n.split('-').next())
            .and_then(|n| n.parse::<u32>().ok());
        if pid.is_some_and(|pid| !std::path::Path::new(&format!("/proc/{pid}")).exists()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The shell stops: the copies go.
pub fn forget_uploads() {
    UPLOADS.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// The path and the version of a PDF, and its bytes.
type OpenPdf = ((String, String), Arc<Vec<u8>>);

/// Ce qu'une page servie par ce pont a le droit de faire.
enum Role {
    /// L'accueil : le cœur, la session, toutes les apps.
    Home {
        core: Arc<Mutex<CoreLink>>,
        /// Only to open others: the first link is held for as long as a call
        /// lasts, and what goes on its own doesn't wait for it.
        spare: Option<Mutex<CoreLink>>,
        /// Les apps ouvertes dans le moteur du shell.
        views: Arc<Views>,
        compositor: Compositor,
    },
    /// Une fenêtre d'app : ses propres fichiers, et `hubio://api/` (les
    /// outils de fichiers, au nom de l'app) si le cœur est joignable.
    App {
        id: String,
        name: String,
        /// Le dossier de l'app (du système ou générée).
        dir: PathBuf,
        /// Le lien de l'accueil, partagé : chaque appel porte l'id de l'app,
        /// fixé par ce pont.
        core: Option<Arc<Mutex<CoreLink>>>,
        /// Une app Web (`entry = "https://…"`) : les domaines que
        /// l'utilisateur lui a accordés (`web:<domaine>:browse`), vides tant
        /// qu'il ne l'a pas approuvée. Une app Web n'a aucune adresse
        /// `hubio://` : ni fichiers, ni outils, ni thème.
        web: Option<Vec<String>>,
        /// Ouverte comme vue de ce hub : chaque appel le porte, et le cœur
        /// réduit les droits de l'app aux ressources du hub. Fixé par
        /// l'accueil à l'ouverture, jamais par la page.
        hub: Option<String>,
        /// Sa vue dans le moteur, pour déclarer la boîte de son contenu.
        view: Option<(Arc<Views>, u64)>,
    },
    /// Une visite : une page Web quelconque, ouverte par l'utilisateur
    /// par-dessus le reste (voir [`crate::session::Visit`]). Comme une app
    /// Web, elle n'a aucune adresse `hubio://` ; ses pages vont sur tout
    /// site `https://` à nom de domaine.
    Visit,
}

pub struct Bridge {
    role: Role,
    ui_root: PathBuf,
    components_root: PathBuf,
    /// Le dossier des apps générées par les agents (`--user-apps`).
    user_apps: Option<PathBuf>,
    /// Where the engine keeps cookies and site storage between runs
    /// (`--web-data`); none: in memory only, lost when the shell stops.
    web_data: Option<PathBuf>,
    kept: crate::home_kept::HomeKept,
    /// The PDF on screen: its path, its date, its bytes.
    open_pdf: Mutex<Option<OpenPdf>>,
    /// Sound, brightness, Wi-Fi, what is busy, sleep (the home page only).
    machine: Machine,
}

/// Le dossier de l'app `id` : parmi celles du système, puis les apps
/// générées. `None` si l'identifiant est invalide ou inconnu.
pub fn find_app_dir(id: &str, components_root: &Path, user_apps: Option<&Path>) -> Option<PathBuf> {
    id.parse::<hubio_manifest::ComponentId>().ok()?;
    std::iter::once(components_root)
        .chain(user_apps)
        .map(|root| root.join(id))
        .find(|dir| dir.join("hubio.toml").is_file())
}

impl Bridge {
    pub fn new(
        core: CoreLink,
        ui_root: impl Into<PathBuf>,
        components_root: impl Into<PathBuf>,
    ) -> Self {
        Self {
            role: Role::Home {
                spare: core.another().map(Mutex::new),
                core: Arc::new(Mutex::new(core)),
                views: Arc::new(Views::new()),
                compositor: Compositor::none(),
            },
            ui_root: ui_root.into(),
            components_root: components_root.into(),
            user_apps: None,
            web_data: None,
            kept: crate::home_kept::HomeKept::default(),
            open_pdf: Mutex::default(),
            machine: Machine::default(),
        }
    }

    /// Le dossier des apps générées, dont l'accueil sert aussi les fichiers.
    pub fn with_user_apps(mut self, dir: Option<PathBuf>) -> Self {
        self.user_apps = dir;
        self
    }

    /// L'accueil parle au compositeur (pour les apps Linux invitées).
    /// Keeps the engine's cookies and site storage in `dir` between runs.
    pub fn with_web_data(mut self, dir: Option<PathBuf>) -> Self {
        self.kept = crate::home_kept::HomeKept::open(dir.as_deref());
        self.web_data = dir;
        self
    }

    /// See [`Self::with_web_data`].
    pub fn web_data(&self) -> Option<&Path> {
        self.web_data.as_deref()
    }

    pub fn with_compositor(mut self, new_compositor: Compositor) -> Self {
        if let Role::Home { compositor, .. } = &mut self.role {
            *compositor = new_compositor;
        }
        self
    }

    /// Les apps ouvertes, si ce pont est celui de l'accueil.
    pub fn views(&self) -> Option<Arc<Views>> {
        match &self.role {
            Role::Home { views, .. } => Some(Arc::clone(views)),
            Role::App { .. } | Role::Visit => None,
        }
    }

    /// Le pont de la WebView de l'app `id`, ouverte depuis l'accueil : ses
    /// fichiers, et ses outils par le lien de l'accueil vers le cœur, au nom
    /// de l'app. Réservé au pont de l'accueil.
    pub fn app_bridge(&self, id: &str) -> anyhow::Result<Self> {
        self.app_view_bridge(id, None, None)
    }

    /// Comme [`Bridge::app_bridge`], pour la vue `view` de l'app, ouverte
    /// seule ou comme vue du hub `hub` (l'app doit déclarer une table
    /// `[hub]`). Le hub est attaché au pont : la page ne peut pas en sortir.
    pub fn app_view_bridge(
        &self,
        id: &str,
        hub: Option<&str>,
        view: Option<u64>,
    ) -> anyhow::Result<Self> {
        let Role::Home { core, views, .. } = &self.role else {
            anyhow::bail!("only the home screen opens apps");
        };
        let mut bridge = Self::for_app_linked(
            id,
            self.components_root.clone(),
            self.user_apps.clone(),
            Some(Arc::clone(core)),
        )?;
        if let Role::App {
            hub: own_hub,
            view: own_view,
            dir,
            ..
        } = &mut bridge.role
        {
            if let Some(hub) = hub {
                anyhow::ensure!(valid_hub_id(hub), "invalid hub identifier: {hub}");
                let manifest = hubio_manifest::Manifest::from_path(dir.join("hubio.toml"))?;
                anyhow::ensure!(
                    manifest.hub.is_some(),
                    "{id} cannot be a view in a hub (no [hub] table)"
                );
                *own_hub = Some(hub.to_owned());
            }
            *own_view = view.map(|v| (Arc::clone(views), v));
        }
        Ok(bridge)
    }

    /// Le pont d'une fenêtre d'app : les fichiers de l'app `id`, et ses
    /// outils (`hubio://api/`) par `core` s'il est donné.
    pub fn for_app(
        id: &str,
        components_root: impl Into<PathBuf>,
        core: Option<CoreLink>,
    ) -> anyhow::Result<Self> {
        Self::for_app_in(id, components_root, None, core)
    }

    /// Comme [`Bridge::for_app`], l'app pouvant aussi être une app générée
    /// (dans `user_apps`).
    pub fn for_app_in(
        id: &str,
        components_root: impl Into<PathBuf>,
        user_apps: Option<PathBuf>,
        core: Option<CoreLink>,
    ) -> anyhow::Result<Self> {
        let core = core.map(|c| Arc::new(Mutex::new(c)));
        Self::for_app_linked(id, components_root, user_apps, core)
    }

    fn for_app_linked(
        id: &str,
        components_root: impl Into<PathBuf>,
        user_apps: Option<PathBuf>,
        core: Option<Arc<Mutex<CoreLink>>>,
    ) -> anyhow::Result<Self> {
        let components_root = components_root.into();
        let dir = find_app_dir(id, &components_root, user_apps.as_deref())
            .ok_or_else(|| anyhow::anyhow!("app {id} not found"))?;
        let manifest = hubio_manifest::Manifest::from_path(dir.join("hubio.toml"))?;
        anyhow::ensure!(
            manifest.kind == hubio_manifest::Kind::App,
            "{id} is not an app"
        );
        let web = manifest.web_start().map(|_| match &core {
            Some(core) => granted_web_domains(core, id).unwrap_or_else(|e| {
                eprintln!("hubio-shell: web rights of {id} unreadable: {e}");
                Vec::new()
            }),
            None => Vec::new(),
        });
        Ok(Self {
            role: Role::App {
                id: id.to_owned(),
                name: manifest.name,
                dir,
                core,
                web,
                hub: None,
                view: None,
            },
            ui_root: PathBuf::new(),
            components_root,
            user_apps,
            web_data: None,
            kept: crate::home_kept::HomeKept::default(),
            open_pdf: Mutex::default(),
            machine: Machine::default(),
        })
    }

    /// Whether the links of this window open: the apps that come with the
    /// system only. In one that Hubio made, an address could carry away what
    /// the app knows.
    pub fn opens_links(&self) -> bool {
        matches!(&self.role, Role::App { id, dir, web: None, .. }
            if *dir == self.components_root.join(id))
    }

    /// `hubio://system/open?path=~/…`: a file named in a document, opened by
    /// the home page where such a file is read. Right after a click only.
    fn open_for_app(&self, view: Option<&(Arc<Views>, u64)>, query: &str) -> BridgeResponse {
        let Some((views, id)) = view.filter(|_| self.opens_links()) else {
            return BridgeResponse::error(403, "this app does not open files elsewhere");
        };
        let Some(path) = query_param(query, "path")
            .filter(|p| p.starts_with("~/") && p.len() <= 1000 && !p.contains('\0'))
        else {
            return BridgeResponse::error(400, "path: a file of the home folder");
        };
        if !views.take_click(*id) {
            return BridgeResponse::error(409, "nothing was clicked here");
        }
        views.command(crate::session::ViewCommand::TellHome {
            function: "__hubioOpenFile",
            value: json!({ "path": path }),
            keyboard: false,
        });
        BridgeResponse::json(200, &json!({"ok": true}))
    }

    /// Le pont de la WebView d'une visite : rien de Hubio, le Web `https://`
    /// seulement. Réservé au pont de l'accueil.
    pub fn visit_bridge(&self) -> anyhow::Result<Self> {
        anyhow::ensure!(
            matches!(self.role, Role::Home { .. }),
            "only the home screen opens a visit"
        );
        Ok(Self {
            role: Role::Visit,
            ui_root: PathBuf::new(),
            components_root: PathBuf::new(),
            user_apps: None,
            web_data: None,
            kept: crate::home_kept::HomeKept::default(),
            open_pdf: Mutex::default(),
            machine: Machine::default(),
        })
    }

    /// Vrai pour une page du Web (app Web ou visite) : un site tiers, qui ne
    /// reçoit rien de Hubio (ni adresses `hubio://`, ni scripts injectés).
    pub fn is_web(&self) -> bool {
        matches!(self.role, Role::Visit) || self.web_access().is_some()
    }

    /// Vrai si ce pont est celui d'une visite.
    pub fn is_visit(&self) -> bool {
        matches!(self.role, Role::Visit)
    }

    /// Les domaines Web que l'utilisateur garde : ceux qu'il a accordés à
    /// ses apps Web. Une visite n'oublie pas leurs cookies en se fermant.
    /// Réservé au pont de l'accueil ; vide si le cœur ne répond pas (tout
    /// est alors oublié).
    pub fn kept_web_domains(&self) -> Vec<String> {
        let Role::Home { core, .. } = &self.role else {
            return Vec::new();
        };
        all_granted_web_domains(core).unwrap_or_else(|e| {
            eprintln!("hubio-shell: web rights unreadable: {e}");
            Vec::new()
        })
    }

    /// Closes the page `page` in the core's list (it may be closed there
    /// already) and gives the sites it kept, to forget with it.
    pub fn close_web_page(&self, page: &str) -> Vec<String> {
        let Role::Home { core, .. } = &self.role else {
            return Vec::new();
        };
        match core_value(
            core,
            json!({ "method": "web_page_close", "params": { "id": page } }),
        ) {
            Ok(record) => record["sites"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect(),
            Err(e) => {
                eprintln!("hubio-shell: page {page} not closed in the core: {e}");
                Vec::new()
            }
        }
    }

    /// The sites whose cookies survive a closed visit or page: those of
    /// the Web apps ([`Self::kept_web_domains`]) and those the hubs' Web
    /// pages keep (kept pages, and open ones until archived if the user
    /// keeps them signed in). An error if the core does not answer: then
    /// nothing must be forgotten.
    pub fn sites_kept(&self) -> anyhow::Result<Vec<String>> {
        let Role::Home { core, .. } = &self.role else {
            anyhow::bail!("not the home bridge");
        };
        let mut kept = all_granted_web_domains(core)?;
        let sites = core_value(core, json!({ "method": "web_kept_sites" }))?;
        kept.extend(
            sites
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().map(str::to_owned)),
        );
        Ok(kept)
    }

    /// The picture of a widget draft, for the agent that waits for it;
    /// `None`: it can't be drawn.
    pub fn draft_drawn(&self, id: &str, picture: Option<&str>) -> anyhow::Result<()> {
        let Role::Home { core, .. } = &self.role else {
            anyhow::bail!("not the home bridge");
        };
        core_value(
            core,
            json!({ "method": "widget_drawn", "params": { "id": id, "picture": picture } }),
        )
        .map(|_| ())
    }

    /// Les domaines accordés, si ce pont est celui d'une app Web.
    pub fn web_access(&self) -> Option<&[String]> {
        match &self.role {
            Role::App { web: Some(d), .. } => Some(d),
            _ => None,
        }
    }

    /// Vrai si l'app Web de ce pont peut afficher `url` comme page (cadre
    /// principal) : une adresse `https://` dont l'hôte est l'un de ses
    /// domaines accordés (ou un sous-domaine). Toujours faux pour un autre
    /// pont.
    pub fn web_allows(&self, url: &str) -> bool {
        // Une visite va où l'utilisateur l'emmène : toute page https à nom
        // de domaine.
        if self.is_visit() {
            return hubio_manifest::web::visit_host(url).is_some();
        }
        let Some(domains) = self.web_access() else {
            return false;
        };
        let domains: Vec<&str> = domains.iter().map(String::as_str).collect();
        hubio_manifest::web::url_host(url)
            .is_some_and(|host| hubio_manifest::web::host_allowed(&host, &domains))
    }

    /// Vrai si l'app Web de ce pont peut charger `url` comme ressource d'une
    /// page (image, script, style, vidéo, requête, cadre intégré), comme un
    /// navigateur : toute adresse `https://` à nom de domaine, une fois
    /// l'app approuvée. Pas de `http://`, pas d'adresse IP, pas de nom à un
    /// seul libellé (`localhost`), et jamais `hubio://`. Décision de Maxence
    /// (11 décembre 2026) : les domaines ne bornent que les pages.
    pub fn web_allows_resource(&self, url: &str) -> bool {
        // Une visite refuse en plus l'hôte à point final : le moteur le
        // range à part, sous un nom qu'elle n'effacerait pas.
        if self.is_visit() {
            return hubio_manifest::web::visit_host(url).is_some();
        }
        self.web_access().is_some_and(|d| !d.is_empty())
            && hubio_manifest::web::url_host(url).is_some()
    }

    /// Titre et identifiant (`app_id` Wayland) de la fenêtre à ouvrir.
    pub fn window_identity(&self) -> (String, String) {
        match &self.role {
            Role::Home { .. } => ("Hubio".to_owned(), "org.hubio.shell".to_owned()),
            Role::App { id, name, .. } => (name.clone(), id.clone()),
            Role::Visit => ("Visit".to_owned(), "org.hubio.visit".to_owned()),
        }
    }

    pub fn is_hubio_url(url: &str) -> bool {
        url.starts_with("hubio://")
    }

    /// Whether `url` needs the core, and how to ask it without holding up
    /// the engine. `None`: [`Self::handle`] answers at once.
    pub fn lane(&self, url: &str) -> Option<Lane> {
        if self.is_web() {
            return None;
        }
        let rest = url.strip_prefix("hubio://")?;
        if let Some(call) = rest.strip_prefix("core/") {
            let method = call.split(['?', '#']).next().unwrap_or_default();
            return Some(if SLOW_METHODS.contains(&method) {
                Lane::Alone
            } else {
                Lane::Queue
            });
        }
        if [
            "file/",
            "system/picture?",
            "system/paste_picture",
            "system/add_picture?",
        ]
        .iter()
        .any(|f| rest.starts_with(f))
        {
            return Some(Lane::Files);
        }
        // Programs are asked: some take their time (joining a network).
        if ["shell/machine", "shell/page_files", "shell/capture_"]
            .iter()
            .any(|slow| rest.starts_with(slow))
        {
            return Some(Lane::Alone);
        }
        rest.starts_with("api/").then_some(Lane::Queue)
    }

    pub fn handle(&self, url: &str) -> BridgeResponse {
        let Some(rest) = url.strip_prefix("hubio://") else {
            return BridgeResponse::error(400, "not a hubio:// URL");
        };
        let (rest, _fragment) = rest.split_once('#').unwrap_or((rest, ""));
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (host, path) = path.split_once('/').unwrap_or((path, ""));
        // Un site tiers (app Web ou visite) ne touche à rien de Hubio.
        if self.is_web() {
            return BridgeResponse::error(403, "a web page has no access to hubio://");
        }
        // Le thème (feuille de style, police) est le même pour l'accueil et
        // pour toute app : des fichiers fixes, sans rien de la session.
        if host == "theme" {
            return serve_theme(path);
        }
        if host == "sdk" {
            return serve_sdk(path);
        }
        if let Role::App {
            id: own,
            dir,
            core,
            hub,
            view,
            ..
        } = &self.role
        {
            if host == "api" {
                return app_tool(core.as_ref(), own, hub.as_deref(), path, query);
            }
            if host == "system" {
                return match path {
                    "hub" => app_hub(core.as_ref(), own, hub.as_deref()),
                    "hubs" => app_hubs(core.as_ref(), own),
                    "untag" => app_untag(core.as_ref(), own, hub.as_deref(), query),
                    "content-box" => content_box(view.as_ref(), query),
                    "trail" => app_trail(view.as_ref(), query),
                    "open" => self.open_for_app(view.as_ref(), query),
                    "picture" | "paste_picture" | "add_picture" => match core {
                        Some(core) if self.opens_links() => {
                            doc_picture(core, view.as_ref(), path, query)
                        }
                        _ => BridgeResponse::error(403, "this app has no pictures"),
                    },
                    _ => app_system(core.as_ref(), own, path),
                };
            }
            let (id, file) = path.split_once('/').unwrap_or((path, ""));
            if host != "app" || id != own {
                return BridgeResponse::error(403, "an app only sees its own files");
            }
            return serve_file(dir, file);
        }
        match host {
            "core" => self.core_call(path, query),
            "shell" => self.shell_call(path, query),
            "file" => self.file(path, query),
            "ui" if path == "kept.js" => BridgeResponse {
                status: 200,
                content_type: "text/javascript",
                body: self.kept.script().into_bytes(),
            },
            "ui" => serve_spa(&self.ui_root, path),
            "app" => {
                let (id, file) = path.split_once('/').unwrap_or((path, ""));
                if id.parse::<hubio_manifest::ComponentId>().is_err() {
                    return BridgeResponse::error(
                        400,
                        format!("invalid component identifier: {id}"),
                    );
                }
                let dir = find_app_dir(id, &self.components_root, self.user_apps.as_deref())
                    .unwrap_or_else(|| self.components_root.join(id));
                serve_file(&dir, file)
            }
            other => BridgeResponse::error(404, format!("unknown hubio:// host: {other}")),
        }
    }

    /// `hubio://shell/<action>?id=…` : la session de l'accueil.
    ///
    /// Les apps Hubio sont des vues du moteur du shell (identifiants 1, 2…,
    /// l'accueil étant 0). Les fenêtres des apps Linux invitées, gérées par
    /// le compositeur, s'y ajoutent avec un identifiant décalé de [`GUEST`].
    fn shell_call(&self, action: &str, query: &str) -> BridgeResponse {
        let Role::Home {
            views, compositor, ..
        } = &self.role
        else {
            return BridgeResponse::error(403, "reserved for the home screen");
        };
        let id = query_param(query, "id");
        let window_id = || id.as_deref().and_then(|i| i.parse::<u64>().ok());
        // Ramène la fenêtre du shell devant les apps invitées, s'il y en a.
        let shell_to_front = || {
            let _ = compositor.request(&json!({ "op": "home" }));
        };
        let ok = || BridgeResponse::json(200, &json!({ "ok": true }));
        match action {
            "system" => {
                let info = SystemInfo::read(compositor.request(&json!({"op":"list"})).is_some());
                BridgeResponse::json(200, &json!({ "ok": true, "result": info }))
            }
            "machine" => {
                BridgeResponse::json(200, &json!({ "ok": true, "result": self.machine.read() }))
            }
            "machine_chime" => match self.machine.chime() {
                Ok(()) => ok(),
                Err(e) => BridgeResponse::error(400, e),
            },
            "machine_load" => {
                BridgeResponse::json(200, &json!({ "ok": true, "result": self.machine.load() }))
            }
            "machine_wifi" => {
                let scan = query_param(query, "scan").as_deref() == Some("1");
                match self.machine.wifi_networks(scan) {
                    Ok(found) => BridgeResponse::json(200, &json!({ "ok": true, "result": found })),
                    Err(e) => BridgeResponse::error(400, e),
                }
            }
            "machine_set" => {
                let get = |name| query_param(query, name);
                let percent = || get("to").and_then(|v| v.parse::<u32>().ok());
                let on = get("to").as_deref() == Some("on");
                let done = match (get("what").as_deref(), percent()) {
                    (Some("volume"), Some(p)) => self.machine.set_volume(p),
                    (Some("brightness"), Some(p)) => self.machine.set_brightness(p),
                    (Some("muted"), _) => self.machine.set_muted(on),
                    (Some("wifi"), _) => self.machine.set_wifi(on),
                    (Some("network"), _) => self
                        .machine
                        .join_wifi(&get("to").unwrap_or_default(), get("password").as_deref()),
                    (Some("power"), _) => {
                        self.machine.sleep_or_stop(&get("to").unwrap_or_default())
                    }
                    _ => Err("what: volume, brightness, muted, wifi, network or power".into()),
                };
                match done {
                    Ok(()) => ok(),
                    Err(e) => BridgeResponse::error(400, e),
                }
            }
            "launch" => {
                let Some(id) = id else {
                    return BridgeResponse::error(400, "missing id");
                };
                // `hub` : l'app s'ouvre comme vue de ce hub ; `open` : sur
                // cette ressource (un doc du hub), seule.
                let hub = query_param(query, "hub").filter(|h| !h.is_empty());
                let open = query_param(query, "open").filter(|o| !o.is_empty());
                // `item` : un repère de l'app (une ligne de son widget) ; elle
                // le lit dans son adresse. Rien qu'un texte : aucun droit.
                let item = query_param(query, "item").filter(|i| !i.is_empty());
                if item
                    .as_deref()
                    .is_some_and(|i| i.chars().count() > 200 || i.chars().any(char::is_control))
                {
                    return BridgeResponse::error(400, "item: 1 to 200 characters");
                }
                match self.app_entry(&id, hub.as_deref(), open.as_deref()) {
                    Ok((title, mut url, pip, version)) => {
                        // Une app Web s'ouvre sur son site, sans le repère.
                        if let Some(item) =
                            item.as_ref().filter(|_| url.starts_with("hubio://app/"))
                        {
                            url.push(if url.contains('?') { '&' } else { '?' });
                            url.push_str(&format!("item={}", percent_encode(item)));
                        }
                        let view = views.open_with(
                            &id,
                            hub.as_deref(),
                            open.as_deref(),
                            &title,
                            &url,
                            pip,
                        );
                        views.opened_version(view, version);
                        shell_to_front();
                        BridgeResponse::json(
                            200,
                            &json!({ "ok": true, "result": { "view": view } }),
                        )
                    }
                    Err(e) => BridgeResponse::error(422, e),
                }
            }
            // Les apps Linux livrées avec le système (ex. Steam dans
            // gamescope) : le compositeur les connaît et les lance ; on ne
            // lui passe qu'un identifiant, jamais une commande.
            "native_apps" => match compositor.request(&json!({ "op": "native_apps" })) {
                None => BridgeResponse::json(200, &json!({ "ok": true, "result": [] })),
                Some(Ok(answer)) if answer["ok"] == true => BridgeResponse::json(
                    200,
                    &json!({ "ok": true, "result": answer["apps"].clone() }),
                ),
                Some(Ok(answer)) => BridgeResponse::json(422, &answer),
                Some(Err(e)) => BridgeResponse::error(502, e),
            },
            "launch_native" => {
                let Some(id) = id else {
                    return BridgeResponse::error(400, "missing id");
                };
                match compositor.request(&json!({ "op": "launch_native", "id": id })) {
                    None => BridgeResponse::error(404, "no compositor"),
                    Some(Ok(answer)) if answer["ok"] == true => ok(),
                    Some(Ok(answer)) => BridgeResponse::json(422, &answer),
                    Some(Err(e)) => BridgeResponse::error(502, e),
                }
            }
            // La bibliothèque Steam, lue dans les fichiers de Steam (page Jeux).
            "games" => BridgeResponse::json(
                200,
                &json!({ "ok": true, "result": crate::steam::read(crate::steam::find_root().as_deref()) }),
            ),
            // Une image d'un jeu, prise dans le cache d'images de Steam seulement.
            "game_art" => {
                let game = id.as_deref().and_then(|i| i.parse::<u32>().ok());
                let kind = query_param(query, "kind").unwrap_or_default();
                let found = game
                    .zip(crate::steam::find_root())
                    .and_then(|(game, root)| crate::steam::art_bytes(&root, game, &kind));
                match found {
                    Some((file, body)) => BridgeResponse {
                        status: 200,
                        content_type: content_type(&file),
                        body,
                    },
                    None => BridgeResponse::error(404, "pas d'image"),
                }
            }
            // Lance un jeu : Steam (dans gamescope) reçoit steam://rungameid/<id>.
            // Seul un nombre passe ; le compositeur vérifie encore l'URL.
            "launch_game" => {
                let Some(game) = id.as_deref().and_then(|i| i.parse::<u32>().ok()) else {
                    return BridgeResponse::error(400, "identifiant de jeu invalide");
                };
                let request = json!({
                    "op": "launch_native",
                    "id": STEAM_APP,
                    "url": format!("steam://rungameid/{game}"),
                });
                match compositor.request(&request) {
                    None => BridgeResponse::error(404, "pas de compositeur"),
                    Some(Ok(answer)) if answer["ok"] == true => ok(),
                    Some(Ok(answer)) => BridgeResponse::json(422, &answer),
                    Some(Err(e)) => BridgeResponse::error(502, e),
                }
            }
            "windows" => {
                let mut windows = views.windows_json();
                if let Some(Ok(answer)) = compositor.request(&json!({ "op": "list" })) {
                    let guests = answer["windows"].as_array().cloned().unwrap_or_default();
                    windows.extend(guests.into_iter().filter(|w| w["home"] != true).map(
                        |mut w| {
                            w["id"] = json!(w["id"].as_u64().unwrap_or(0) + GUEST);
                            w["guest"] = json!(true);
                            w
                        },
                    ));
                }
                // La page Web ouverte en visite, pour le bandeau du site.
                let visit = views.current_visit().map(|v| {
                    v.json(
                        &views.kept_cached(|| self.kept_web_domains()),
                        views.sites.zoom(&v.url),
                    )
                });
                BridgeResponse::json(
                    200,
                    &json!({ "ok": true, "available": true, "windows": windows, "visit": visit, "downloads": views.downloads.json(), "icons": views.sites.icons() }),
                )
            }
            // Une page Web en visite, par-dessus le reste : `visit?url=`
            // l'ouvre (ou y charge un autre lien), `visit_frame?x=&y=&w=&h=&bar=`
            // dit où l'accueil dessine sa feuille, `visit_nav?do=back|forward|reload`,
            // `visit_close`.
            "visit" => {
                let Some(url) = query_param(query, "url") else {
                    return BridgeResponse::error(400, "missing url");
                };
                match views.visit(&url) {
                    Some(view) => {
                        shell_to_front();
                        BridgeResponse::json(
                            200,
                            &json!({ "ok": true, "result": { "view": view } }),
                        )
                    }
                    None => BridgeResponse::error(
                        422,
                        "only https:// pages on a domain name can be visited",
                    ),
                }
            }
            "visit_frame" => {
                let number = |k: &str| {
                    query_param(query, k)
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && (0.0..=100_000.0).contains(v))
                };
                match (
                    number("x"),
                    number("y"),
                    number("w"),
                    number("h"),
                    number("bar"),
                ) {
                    (Some(x), Some(y), Some(width), Some(height), Some(bar))
                        if width >= 1.0 && height > bar.clamp(Visit::BAR_MIN, Visit::BAR_MAX) =>
                    {
                        let frame = FloatFrame {
                            x,
                            y,
                            width,
                            height,
                            bar,
                        };
                        if views.set_visit_frame(frame) {
                            ok()
                        } else {
                            BridgeResponse::error(404, "no visit")
                        }
                    }
                    _ => BridgeResponse::error(400, "x, y, w, h and bar expected (CSS pixels)"),
                }
            }
            "visit_nav" => {
                let nav = match query_param(query, "do").as_deref() {
                    Some("back") => VisitNav::Back,
                    Some("forward") => VisitNav::Forward,
                    Some("reload") => VisitNav::Reload,
                    _ => return BridgeResponse::error(400, "do=back, forward or reload"),
                };
                if views.visit_nav(nav) {
                    ok()
                } else {
                    BridgeResponse::error(404, "no visit")
                }
            }
            "visit_close" => {
                views.close_visit();
                ok()
            }
            "home" => {
                views.home();
                shell_to_front();
                ok()
            }
            // `shortcuts_paused?on=1` : Settings › Shortcuts enregistre une
            // touche, les raccourcis la laissent arriver à la page.
            // How Hubio looks (Settings › Appearance), worked out by the home
            // page: every app follows.
            "appearance" => {
                let get = |name| query_param(query, name).unwrap_or_default();
                match crate::appearance::set(get("theme") == "light", &get("tokens")) {
                    Ok(changed) => {
                        if changed {
                            views.repaint_apps();
                        }
                        ok()
                    }
                    Err(e) => BridgeResponse::error(400, e),
                }
            }
            "shortcuts_paused" => {
                views.pause_shortcuts(query_param(query, "on").is_some());
                ok()
            }
            "focus" | "close" => {
                let Some(window) = window_id() else {
                    return BridgeResponse::error(400, "missing window id");
                };
                if window >= GUEST {
                    return match compositor.request(&json!({ "op": action, "id": window - GUEST }))
                    {
                        None => BridgeResponse::error(404, "no compositor"),
                        Some(Ok(answer)) if answer["ok"] == true => ok(),
                        Some(Ok(answer)) => BridgeResponse::json(422, &answer),
                        Some(Err(e)) => BridgeResponse::error(502, e),
                    };
                }
                let done = match (action, window) {
                    ("focus", 0) => {
                        views.home();
                        true
                    }
                    ("focus", w) => views.focus(w),
                    (_, w) => views.close(w),
                };
                if !done {
                    return BridgeResponse::error(404, format!("no window {window}"));
                }
                shell_to_front();
                ok()
            }
            // Une app qui flotte : `float?id=` (en bas à droite, ou là où
            // elle flottait), `float?id=&x=&y=&w=&h=&bar=` (son cadre, en
            // pixels CSS de l'accueil), `float?id=&off=1` (elle revient au
            // premier plan).
            "float" => {
                let Some(window) = window_id().filter(|w| *w < GUEST) else {
                    return BridgeResponse::error(400, "missing view id");
                };
                if query_param(query, "off").is_some() {
                    return if views.unfloat(window) {
                        shell_to_front();
                        ok()
                    } else {
                        BridgeResponse::error(404, format!("view {window} is not floating"))
                    };
                }
                let number = |k: &str| {
                    query_param(query, k)
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && (-100_000.0..=100_000.0).contains(v))
                };
                let frame = match (number("x"), number("y"), number("w"), number("h")) {
                    (None, None, None, None) => None,
                    (Some(x), Some(y), Some(width), Some(height)) => Some(FloatFrame {
                        x,
                        y,
                        width,
                        height,
                        bar: number("bar").unwrap_or(FloatFrame::BAR),
                    }),
                    _ => return BridgeResponse::error(400, "x, y, w and h expected together"),
                };
                match views.float(window, frame) {
                    Ok(frame) => BridgeResponse::json(200, &json!({ "ok": true, "result": frame })),
                    Err(FloatError::NoView) => {
                        BridgeResponse::error(404, format!("no view {window}"))
                    }
                    Err(FloatError::NotFloatable) => BridgeResponse::error(
                        422,
                        "this app cannot float (no [pip] table in its manifest)",
                    ),
                }
            }
            // An app beside what the home page shows (docs/cote-a-cote.md).
            "beside" => {
                let Some(window) = window_id().filter(|w| *w < GUEST) else {
                    return BridgeResponse::error(400, "missing view id");
                };
                let number = |k: &str| {
                    query_param(query, k)
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && (0.0..=100_000.0).contains(v))
                };
                match (number("x"), number("y"), number("w"), number("h")) {
                    (Some(x), Some(y), Some(width), Some(height))
                        if width >= 1.0 && height >= 1.0 =>
                    {
                        let place = Viewport {
                            x,
                            y,
                            width,
                            height,
                        };
                        if views.put_beside(window, place) {
                            ok()
                        } else {
                            BridgeResponse::error(404, format!("no view {window}"))
                        }
                    }
                    _ => BridgeResponse::error(400, "x, y, w and h expected (CSS pixels)"),
                }
            }
            "viewport" => {
                let number = |k: &str| {
                    query_param(query, k)
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && *v >= 0.0)
                };
                match (number("x"), number("y"), number("w"), number("h")) {
                    (Some(x), Some(y), Some(width), Some(height))
                        if width >= 1.0 && height >= 1.0 =>
                    {
                        views.set_viewport(Viewport {
                            x,
                            y,
                            width,
                            height,
                        });
                        ok()
                    }
                    _ => BridgeResponse::error(400, "x, y, w and h expected (CSS pixels)"),
                }
            }
            // The Web pages of a hub's Web tab (docs/web.md):
            // `page_open?url=&hub=` opens one in front, `page_load?id=&url=`
            // loads another address in it, `page_nav?id=&do=back|forward|reload`.
            // They close like any view (`close?id=`), forgetting their box.
            "page_open" => {
                let Some(url) = query_param(query, "url") else {
                    return BridgeResponse::error(400, "missing url");
                };
                let hub = query_param(query, "hub").filter(|h| !h.is_empty());
                // The page's id in the core's list (web_pages), if it has one.
                let page = query_param(query, "page").filter(|p| {
                    !p.is_empty() && p.len() <= 32 && p.chars().all(|c| c.is_ascii_alphanumeric())
                });
                match views.open_page(&url, hub.as_deref(), page.as_deref()) {
                    Some(view) => {
                        shell_to_front();
                        BridgeResponse::json(
                            200,
                            &json!({ "ok": true, "result": { "view": view } }),
                        )
                    }
                    None => BridgeResponse::error(
                        422,
                        "only https:// pages on a domain name can be opened",
                    ),
                }
            }
            // `page_hub?id=&hub=`: the page moved to another hub (no `hub`:
            // Home's Web tab).
            "page_hub" => {
                let hub = query_param(query, "hub").filter(|h| !h.is_empty());
                match window_id() {
                    Some(page) if views.set_page_hub(page, hub) => ok(),
                    _ => BridgeResponse::error(404, "no such page"),
                }
            }
            // What a Web page shows, for Hubio (docs/web.md, lot W4):
            // A picture of the screen ([`crate::captures`]): `capture` takes
            // it and calls `__hubioCapture`, `capture_shown?id=` is the whole
            // of it, `capture_keep?id=&x=&y=&w=&h=` copies this part (`save`:
            // and saves it), `capture_drop?id=` forgets it.
            "capture" => {
                views.command(crate::session::ViewCommand::Capture);
                ok()
            }
            "capture_shown" => match window_id().and_then(|id| views.captures.shown(id)) {
                Some(body) => BridgeResponse {
                    status: 200,
                    content_type: "image/bmp",
                    body,
                },
                None => BridgeResponse::error(404, "no such picture"),
            },
            "capture_keep" => {
                let side = |k| query_param(query, k).and_then(|v| v.parse::<f64>().ok());
                let part = || {
                    Some(crate::captures::Part {
                        x: side("x")?,
                        y: side("y")?,
                        width: side("w")?,
                        height: side("h")?,
                    })
                };
                let cut = window_id()
                    .zip(part())
                    .and_then(|(id, part)| views.captures.part(id, part));
                let Some(cut) = cut else {
                    return BridgeResponse::error(400, "nothing to keep there");
                };
                let saved = match query_param(query, "save") {
                    Some(name) => match self.save_screenshot(&cut, name) {
                        Ok(path) => Some(path),
                        Err(e) => return BridgeResponse::error(422, e),
                    },
                    None => None,
                };
                views.command(crate::session::ViewCommand::CopyPicture(Arc::new(cut)));
                BridgeResponse::json(200, &json!({ "ok": true, "result": { "path": saved } }))
            }
            "capture_drop" => {
                if let Some(id) = window_id() {
                    views.captures.forget(id);
                }
                ok()
            }
            // The clipboard: `copy?text=`, or `copy?id=` for something copied
            // earlier; `clips` lists those; `paste` pastes in the page in
            // front; `clip_forget?id=` forgets one, without `id` all.
            "copy" => {
                let text = match window_id() {
                    Some(id) => views.clips.text(id),
                    None => query_param(query, "text"),
                };
                match text {
                    Some(text) => {
                        views.copy(text);
                        ok()
                    }
                    None => BridgeResponse::error(404, "nothing to copy"),
                }
            }
            // What this page keeps for the next start (ui/src/lib/kept.ts).
            "keep" => {
                let get = |name| query_param(query, name).unwrap_or_default();
                match self.kept.keep(&get("name"), &get("value")) {
                    Ok(()) => ok(),
                    Err(e) => BridgeResponse::error(400, e),
                }
            }
            "paste" => {
                views.paste();
                ok()
            }
            "clips" => {
                BridgeResponse::json(200, &json!({ "ok": true, "result": views.clips.list() }))
            }
            "clip_forget" => {
                views.clips.forget(window_id());
                ok()
            }
            // `page_read?id=` asks the engine to read it, `page_text?id=`
            // gives the text once read (`{"pending": true}` until then).
            "page_read" => match window_id() {
                Some(page) if views.read_page(page) => ok(),
                _ => BridgeResponse::error(404, "no such page"),
            },
            "page_text" => match window_id().map(|page| views.take_page_text(page)) {
                Some(Some(text)) => {
                    BridgeResponse::json(200, &json!({ "ok": true, "result": text }))
                }
                Some(None) => {
                    BridgeResponse::json(200, &json!({ "ok": true, "result": { "pending": true } }))
                }
                None => BridgeResponse::error(400, "missing id"),
            },
            // The form of a Web page (docs/web.md): `page_form?id=` lists its
            // inputs, `page_fill?id=&url=&items=` writes in them if the page
            // is still on the site of `url` (`clear=1` takes back what was
            // written). Both give a read number, whose answer comes with
            // `page_form_answer?id=<number>`. For a page of a Web tab or the
            // visit; the values come from the core (`web_form_match`).
            "page_form" => match window_id().and_then(|view| views.ask_form(view, None)) {
                Some(read) => {
                    BridgeResponse::json(200, &json!({ "ok": true, "result": { "read": read } }))
                }
                None => BridgeResponse::error(404, "no such page"),
            },
            "page_fill" => {
                let items = query_param(query, "items")
                    .filter(|i| i.len() <= 100_000)
                    .and_then(|i| serde_json::from_str::<Vec<crate::form::Fill>>(&i).ok());
                let (Some(view), Some(url), Some(items)) =
                    (window_id(), query_param(query, "url"), items)
                else {
                    return BridgeResponse::error(400, "id, url and items expected");
                };
                let clear = query_param(query, "clear").as_deref() == Some("1");
                match views.ask_form(view, Some((&url, &items, clear))) {
                    Some(read) => BridgeResponse::json(
                        200,
                        &json!({ "ok": true, "result": { "read": read } }),
                    ),
                    None => BridgeResponse::error(409, "the page went elsewhere"),
                }
            }
            "page_form_answer" => match window_id().map(|read| views.take_form(read)) {
                Some(Some(answer)) => {
                    BridgeResponse::json(200, &json!({ "ok": true, "result": answer }))
                }
                Some(None) => {
                    BridgeResponse::json(200, &json!({ "ok": true, "result": { "pending": true } }))
                }
                None => BridgeResponse::error(400, "missing id"),
            },
            // A widget draft drawn out of sight (docs/widgets.md):
            // `draft_load?draft=` loads its page (no `draft`: drops it),
            // `draft_ready?draft=` once drawn, for its picture.
            "draft_load" | "draft_ready" => {
                let draft = query_param(query, "draft").filter(|d| {
                    !d.is_empty() && d.len() <= 32 && d.chars().all(|c| c.is_ascii_alphanumeric())
                });
                match (action, draft) {
                    ("draft_ready", Some(id)) => views.shoot_draft(id),
                    ("draft_ready", None) => {
                        return BridgeResponse::error(400, "missing draft");
                    }
                    (_, draft) => views.load_draft(draft),
                }
                ok()
            }
            // The home page closed pages that had no view: forget the sites
            // nothing keeps any more.
            "web_sweep" => {
                views.request_sweep();
                ok()
            }
            "page_load" => {
                let (Some(page), Some(url)) = (window_id(), query_param(query, "url")) else {
                    return BridgeResponse::error(400, "id and url expected");
                };
                if views.load_page(page, &url) {
                    ok()
                } else {
                    BridgeResponse::error(
                        422,
                        "no such page, or only https:// pages on a domain name",
                    )
                }
            }
            "page_nav" => {
                let nav = match query_param(query, "do").as_deref() {
                    Some("back") => VisitNav::Back,
                    Some("forward") => VisitNav::Forward,
                    Some("reload") => VisitNav::Reload,
                    _ => return BridgeResponse::error(400, "do=back, forward or reload"),
                };
                match window_id() {
                    Some(page) if views.nav_page(page, nav) => ok(),
                    _ => BridgeResponse::error(404, "no such page"),
                }
            }
            // `find?view=&words=&go=`: looks for words in a Web page (go: next,
            // prev, close). The count comes back by `__hubioFound`.
            "find" => {
                let view = query_param(query, "view").and_then(|v| v.parse().ok());
                let (Some(view), words) = (view, query_param(query, "words").unwrap_or_default())
                else {
                    return BridgeResponse::error(400, "view: a number");
                };
                let go = query_param(query, "go").unwrap_or_default();
                if words.len() > 1000 || !matches!(go.as_str(), "" | "next" | "prev" | "close") {
                    return BridgeResponse::error(400, "go: next, prev or close");
                }
                views.command(crate::session::ViewCommand::Find { view, words, go });
                ok()
            }
            // `trail?view=&id=`: shows this in the app (its list without `id`;
            // `add=1`: a new one), chosen in the breadcrumb.
            "trail" => {
                let Some(view) = query_param(query, "view").and_then(|v| v.parse().ok()) else {
                    return BridgeResponse::error(400, "view: a number");
                };
                views.command(crate::session::ViewCommand::Trail {
                    view,
                    pick: query_param(query, "id").filter(|id| id.len() <= 1000),
                    add: query_param(query, "add").as_deref() == Some("1"),
                });
                ok()
            }
            // `reader?view=`: only the article of this page, or the page
            // again. The answer comes by `__hubioReader`.
            "reader" => {
                let Some(view) = query_param(query, "view").and_then(|v| v.parse().ok()) else {
                    return BridgeResponse::error(400, "view: a number");
                };
                views.command(crate::session::ViewCommand::Reader { view });
                ok()
            }
            "zoom" => {
                let zoom = match query_param(query, "do").as_deref() {
                    Some("in") => Zoom::In,
                    Some("out") => Zoom::Out,
                    Some("reset") => Zoom::Reset,
                    _ => return BridgeResponse::error(400, "do=in, out or reset"),
                };
                let Some(view) = query_param(query, "view").and_then(|v| v.parse().ok()) else {
                    return BridgeResponse::error(400, "view: a number");
                };
                views.command(crate::session::ViewCommand::Zoom { view, zoom });
                ok()
            }
            // The icon of a site shown in a Web tab.
            "site_icon" => {
                match query_param(query, "host").and_then(|host| views.sites.icon(&host)) {
                    Some(body) => BridgeResponse {
                        status: 200,
                        content_type: "image/png",
                        body,
                    },
                    None => BridgeResponse::error(404, "no icon"),
                }
            }
            // `find_bar?x=&y=&w=&h=`: where the home page draws the bar that
            // finds words, over the page; `find_bar` alone: nowhere.
            "find_bar" => {
                let number = |k: &str| {
                    query_param(query, k)
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && (0.0..=100_000.0).contains(v))
                };
                let bar = match (number("x"), number("y"), number("w"), number("h")) {
                    (Some(x), Some(y), Some(width), Some(height))
                        if width >= 1.0 && height >= 1.0 =>
                    {
                        Some(Viewport {
                            x,
                            y,
                            width,
                            height,
                        })
                    }
                    _ => None,
                };
                views.set_find_bar(bar);
                ok()
            }
            // The files of the Web on their way: `download_stop?id=`, and
            // `download_forget?id=` (without `id`: all that ended).
            "download_stop" | "download_forget" => {
                let id = query_param(query, "id").and_then(|i| i.parse().ok());
                match (action, id) {
                    ("download_stop", Some(id)) => views.downloads.stop(id),
                    ("download_forget", id) => views.downloads.forget(id),
                    _ => return BridgeResponse::error(400, "id: a number"),
                }
                ok()
            }
            // `popup?x=&y=&w=&h=&dim=`: the home page draws itself there over
            // everything (what a page asks the person, a menu of the bar,
            // Hubio); `x2, y2, w2, h2`: a second card beside the first;
            // `popup` alone: no more (`back=1`: the page behind gets the
            // keyboard again).
            "popup" => {
                let number = |k: &str| {
                    query_param(query, k)
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && (0.0..=100_000.0).contains(v))
                };
                let area = |x: &str, y: &str, w: &str, h: &str| {
                    Some(Viewport {
                        x: number(x)?,
                        y: number(y)?,
                        width: number(w)?,
                        height: number(h)?,
                    })
                    .filter(|v| v.width >= 1.0 && v.height >= 1.0)
                };
                let popup = area("x", "y", "w", "h").map(|at| Popup {
                    at,
                    beside: area("x2", "y2", "w2", "h2"),
                    dim: number("dim").unwrap_or(0.0).min(1.0),
                    radius: number("radius").unwrap_or(12.0).min(64.0),
                });
                views.set_popup(popup);
                if popup.is_none() && query_param(query, "back").is_some() {
                    views.command(crate::session::ViewCommand::KeyboardBack);
                }
                ok()
            }
            // `page_answer?ask=&value=<JSON>`: what the person chose; without
            // `value`, they closed it.
            "page_answer" => {
                let Some(ask) = query_param(query, "ask").and_then(|a| a.parse().ok()) else {
                    return BridgeResponse::error(400, "ask: a number");
                };
                let value = query_param(query, "value").and_then(|v| serde_json::from_str(&v).ok());
                views.command(crate::session::ViewCommand::PageAnswer { ask, value });
                ok()
            }
            // `page_files?ask=&paths=<JSON>`: the files chosen for a page. It
            // gets copies: the engine never reads the user's folders.
            "page_files" => {
                let Some(ask) = query_param(query, "ask").and_then(|a| a.parse().ok()) else {
                    return BridgeResponse::error(400, "ask: a number");
                };
                let paths: Vec<String> = query_param(query, "paths")
                    .and_then(|v| serde_json::from_str(&v).ok())
                    .unwrap_or_default();
                match self.copies(&paths) {
                    Ok(copies) => {
                        views.command(crate::session::ViewCommand::PageAnswer {
                            ask,
                            value: Some(json!(copies)),
                        });
                        ok()
                    }
                    Err(e) => BridgeResponse::error(422, e),
                }
            }
            // `overlay?x=&y=&w=&h=`: the home page draws itself over this part
            // of the app zone (and gets its clicks); `overlay` alone: nowhere.
            "overlay" => {
                let number = |k: &str| {
                    query_param(query, k)
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && (0.0..=100_000.0).contains(v))
                };
                match (number("x"), number("y"), number("w"), number("h")) {
                    (Some(x), Some(y), Some(width), Some(height))
                        if width >= 1.0 && height >= 1.0 =>
                    {
                        views.set_overlay(Some(Viewport {
                            x,
                            y,
                            width,
                            height,
                        }));
                        ok()
                    }
                    (None, None, None, None) => {
                        views.set_overlay(None);
                        ok()
                    }
                    _ => BridgeResponse::error(400, "x, y, w and h expected (CSS pixels), or none"),
                }
            }
            // `field-popup?id=&x=&y=&w=&h=`: the home page draws itself over this
            // part of the Web page or visit `id` (what the profile fills in a
            // field), corners rounded, and gets its clicks; `arrows=1` and
            // `enter=1`, those keys too. `field-popup` alone: closed.
            "field-popup" => {
                let number = |k: &str| {
                    query_param(query, k)
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && (0.0..=100_000.0).contains(v))
                };
                let on = |k: &str| query_param(query, k).as_deref() == Some("1");
                match (
                    window_id(),
                    number("x"),
                    number("y"),
                    number("w"),
                    number("h"),
                ) {
                    (Some(view), Some(x), Some(y), Some(width), Some(height))
                        if width >= 1.0 && height >= 1.0 =>
                    {
                        views.set_field_popup(Some(FieldPopup {
                            view,
                            place: Viewport {
                                x,
                                y,
                                width,
                                height,
                            },
                            arrows: on("arrows"),
                            enter: on("enter"),
                        }));
                        ok()
                    }
                    (None, None, None, None, None) => {
                        views.set_field_popup(None);
                        ok()
                    }
                    _ => BridgeResponse::error(400, "id, x, y, w and h expected, or none"),
                }
            }
            other => BridgeResponse::error(404, format!("unknown action: {other}")),
        }
    }

    /// Le nom et l'adresse de départ de l'app `id` ; refusé pour un agent,
    /// un service ou un identifiant douteux.
    fn app_entry(
        &self,
        id: &str,
        hub: Option<&str>,
        open: Option<&str>,
    ) -> Result<(String, String, Option<PipSizes>, String), String> {
        if id.parse::<hubio_manifest::ComponentId>().is_err() {
            return Err(format!("invalid component identifier: {id}"));
        }
        let dir = find_app_dir(id, &self.components_root, self.user_apps.as_deref())
            .ok_or_else(|| format!("app {id} not found"))?;
        let manifest = hubio_manifest::Manifest::from_path(dir.join("hubio.toml"))
            .map_err(|e| format!("manifest of {id} unreadable: {e}"))?;
        if manifest.kind != hubio_manifest::Kind::App {
            return Err(format!("{id} is not an app"));
        }
        let version = manifest.version.to_string();
        // Une app qui sait flotter (table [pip]), et une vue de hub non :
        // elle reste dans son hub.
        let pip = manifest.pip.as_ref().filter(|_| hub.is_none()).map(|p| {
            let [width, height] = p.start_size();
            let [min_width, min_height] = p.minimum();
            PipSizes {
                width: width.into(),
                height: height.into(),
                min_width: min_width.into(),
                min_height: min_height.into(),
            }
        });
        // Une app Web s'ouvre sur son site, une fois ses droits approuvés.
        if let Some(start) = manifest.web_start().map(str::to_owned) {
            if hub.is_some() || open.is_some() {
                return Err(format!("{id} is a web app: it does not open in a hub"));
            }
            let Role::Home { core, .. } = &self.role else {
                return Err("only the home screen opens apps".into());
            };
            let granted = granted_web_domains(core, id).map_err(|e| e.to_string())?;
            let granted: Vec<&str> = granted.iter().map(String::as_str).collect();
            let host = hubio_manifest::web::url_host(&start).unwrap_or_default();
            if !hubio_manifest::web::host_allowed(&host, &granted) {
                return Err(format!(
                    "{} is waiting for your approval: approve its web rights before opening it",
                    manifest.name
                ));
            }
            return Ok((manifest.name, start, pip, version));
        }
        let mut url = format!("hubio://app/{id}/{}", manifest.entry);
        if let Some(hub) = hub {
            if !valid_hub_id(hub) {
                return Err(format!("invalid hub identifier: {hub}"));
            }
            if manifest.hub.is_none() {
                return Err(format!("{id} cannot be a view in a hub (no [hub] table)"));
            }
            // L'adresse le dit à la page, pour l'affichage ; le droit vient du
            // pont de la vue, créé avec ce hub.
            url.push_str(&format!("?hub={}", percent_encode(hub)));
            if let Some(open) = open {
                url.push_str(&format!("&open={}", percent_encode(open)));
            }
        } else if open.is_some() {
            return Err("open goes with hub".into());
        }
        // Un titre par vue, pour le basculeur : « Docs · Lisbonne » pour une
        // doc seule, « Docs · voyage-a-lisbonne » dans un hub.
        let title = match (hub, open) {
            (_, Some(open)) => {
                let file = open.rsplit('/').next().unwrap_or(open);
                let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
                format!("{} · {stem}", manifest.name)
            }
            (Some(hub), None) => format!("{} · {hub}", manifest.name),
            (None, None) => manifest.name,
        };
        Ok((title, url, pip, version))
    }

    /// The bytes of a file of the user (`~/…`), read by the core.
    fn file_data(&self, path: String) -> Result<Vec<u8>, String> {
        let Role::Home { core, spare, .. } = &self.role else {
            return Err("reserved for the home screen".into());
        };
        // A link of its own: a large file doesn't hold up the other calls.
        let request = Request::FileData { path };
        let answer = match another(spare.as_ref()) {
            Some(mut link) => link.call(request),
            None => core.lock().expect("verrou du lien").call(request),
        };
        match answer {
            Ok(r) if r.ok => {
                crate::pictures::decode(&r.result.unwrap_or_default()).map_err(|e| e.to_string())
            }
            Ok(r) => Err(r.error.unwrap_or_default()),
            Err(e) => Err(format!("core unreachable: {e}")),
        }
    }

    /// Saves a picture of the screen under this name. Returns its path.
    fn save_screenshot(&self, picture: &image::RgbaImage, name: String) -> Result<String, String> {
        let Role::Home { core, spare, .. } = &self.role else {
            return Err("reserved for the home screen".into());
        };
        let bytes = crate::captures::png(picture)?;
        let mut own = another(spare.as_ref());
        send_file(&bytes, name, true, |request| match own.as_mut() {
            Some(link) => link.call(request),
            None => core.lock().expect("verrou du lien").call(request),
        })
    }

    /// Writes a file of the Web in the user's Downloads folder, in a thread of
    /// its own: `next` waits for its pieces (`None`: the last was the last;
    /// `Err`: the rest will not come).
    pub fn receive(
        &self,
        views: Arc<Views>,
        id: u64,
        wanted: crate::downloads::Wanted,
        mut next: impl FnMut() -> Result<Option<Vec<u8>>, String> + Send + 'static,
    ) {
        use base64::Engine as _;
        use hubio_protocol::protocol::FileReceive;
        let link = match &self.role {
            Role::Home { spare, .. } => another(spare.as_ref()),
            _ => None,
        };
        let Some(mut link) = link else {
            return views.downloads.finish(id, Err("core unreachable".into()));
        };
        std::thread::spawn(move || {
            let mut ask = |receive: FileReceive| match link.call(Request::FileReceive { receive }) {
                Ok(r) if r.ok => Ok(r.result.unwrap_or_default()),
                Ok(r) => Err(r.error.unwrap_or_default()),
                Err(e) => Err(format!("core unreachable: {e}")),
            };
            let started = ask(FileReceive::Start {
                name: wanted.name,
                from: wanted.from,
                screenshot: false,
                in_doc: false,
            });
            let started = match started {
                Ok(s) => s,
                Err(e) => return views.downloads.finish(id, Err(e)),
            };
            let file = started["id"].as_u64().unwrap_or(0);
            views
                .downloads
                .called(id, started["name"].as_str().unwrap_or("download"));
            // Small pieces go together: one message for each would be slow.
            const TOGETHER: usize = 512 * 1024;
            let mut waiting: Vec<u8> = Vec::new();
            let mut pour = || -> Result<bool, String> {
                loop {
                    let piece = next()?;
                    let last = piece.is_none();
                    let piece = piece.unwrap_or_default();
                    if !views.downloads.more(id, piece.len() as u64) {
                        return Ok(false);
                    }
                    waiting.extend(piece);
                    if waiting.len() >= TOGETHER || (last && !waiting.is_empty()) {
                        for part in waiting.chunks(8 * 1024 * 1024) {
                            let data = base64::engine::general_purpose::STANDARD.encode(part);
                            ask(FileReceive::Data { id: file, data })?;
                        }
                        waiting.clear();
                    }
                    if last {
                        return Ok(true);
                    }
                }
            };
            let end = match pour() {
                Ok(true) => ask(FileReceive::End { id: file })
                    .map(|r| r["path"].as_str().unwrap_or_default().to_owned()),
                Ok(false) => Err("stopped".into()),
                Err(e) => Err(e),
            };
            if end.is_err() {
                let _ = ask(FileReceive::Cancel { id: file });
            }
            views.downloads.finish(id, end);
        });
    }

    /// Copies of the user's files for a page of the Web, under their own
    /// names, gone with the shell ([`UPLOADS`]).
    fn copies(&self, paths: &[String]) -> Result<Vec<PathBuf>, String> {
        let root = uploads()?;
        let mut out = Vec::new();
        for path in paths {
            let bytes = self.file_data(path.clone())?;
            let name = path.rsplit('/').next().unwrap_or("file");
            let dir = tempfile::tempdir_in(&root)
                .map_err(|e| e.to_string())?
                .keep();
            let copy = dir.join(name);
            std::fs::write(&copy, bytes).map_err(|e| e.to_string())?;
            out.push(copy);
        }
        Ok(out)
    }

    /// `hubio://file/<path>`: see [`crate::pictures`].
    fn file(&self, path: &str, query: &str) -> BridgeResponse {
        if !matches!(self.role, Role::Home { .. }) {
            return BridgeResponse::error(403, "reserved for the home screen");
        }
        let path = match percent_decode(path) {
            Ok(p) => p,
            Err(e) => return BridgeResponse::error(400, e),
        };
        let Some(content_type) = crate::pictures::drawable(&path) else {
            return BridgeResponse::error(415, "not something to draw");
        };
        let number = |name: &str| query_param(query, name).and_then(|s| s.parse::<u32>().ok());
        let pdf = path.to_ascii_lowercase().ends_with(".pdf");
        // Every page of a PDF asks for the whole file: the last one is kept.
        let version = (path.clone(), query_param(query, "v").unwrap_or_default());
        if pdf
            && let Some((v, bytes)) = &*self.open_pdf.lock().expect("open pdf")
            && *v == version
        {
            return crate::pictures::pdf(bytes.clone(), number);
        }
        let bytes = match self.file_data(path) {
            Ok(b) => b,
            Err(e) => return BridgeResponse::error(404, e),
        };
        if pdf {
            let bytes = Arc::new(bytes);
            if number("thumb").is_none() {
                *self.open_pdf.lock().expect("open pdf") = Some((version, bytes.clone()));
            }
            return crate::pictures::pdf(bytes, number);
        }
        match number("thumb") {
            Some(side) => crate::pictures::thumbnail(bytes, content_type, side),
            None => Ok((bytes, content_type)),
        }
        .map_or_else(
            |e| BridgeResponse::error(422, e),
            |(body, content_type)| BridgeResponse {
                status: 200,
                content_type,
                body,
            },
        )
    }

    fn core_call(&self, method: &str, query: &str) -> BridgeResponse {
        let Role::Home { core, spare, .. } = &self.role else {
            return BridgeResponse::error(403, "reserved for the home screen");
        };
        if !UI_METHODS.contains(&method) {
            return BridgeResponse::error(
                403,
                format!("method not open to the interface: {method}"),
            );
        }
        let mut request = serde_json::json!({ "method": method });
        match params(query) {
            Ok(Some(p)) => request["params"] = p,
            Ok(None) => {}
            Err(e) => return e,
        }
        // Retirer ses droits à une app, la désactiver ou la supprimer ferme
        // ses vues ouvertes : une vue garde les droits lus à son ouverture
        // (les domaines d'une app Web, notamment).
        let withdrawn = match method {
            "revoke_app" | "delete_app" | "delete_component" => true,
            "set_component_enabled" => request["params"]["enabled"] == false,
            _ => false,
        }
        .then(|| request["params"]["id"].as_str().map(str::to_owned))
        .flatten();
        let request: Request = match serde_json::from_value(request) {
            Ok(r) => r,
            Err(e) => return BridgeResponse::error(400, format!("invalid request: {e}")),
        };
        let own;
        let core = if SLOW_METHODS.contains(&method) {
            match another(spare.as_ref()) {
                Some(link) => {
                    own = Mutex::new(link);
                    &own
                }
                None => core.as_ref(),
            }
        } else {
            core.as_ref()
        };
        // Les réglages portent les raccourcis (Settings › Shortcuts) : le
        // shell les applique dès que l'accueil les lit ou les change, et les
        // passe au compositeur pour les fenêtres des apps Linux.
        if matches!(method, "get_settings" | "set_settings") {
            // The link is free again before the views are touched: the
            // engine's thread takes the two in the other order.
            let result = core.lock().expect("verrou du lien").call(request);
            return match result {
                Ok(mut r) => {
                    // La taille de l'interface (Settings › Interface) : le
                    // shell l'applique, et dit l'échelle automatique.
                    if r.ok
                        && let Role::Home { views, .. } = &self.role
                        && let Some(interface) = r
                            .result
                            .as_mut()
                            .and_then(|v| v.get_mut("interface"))
                            .and_then(|v| v.as_object_mut())
                    {
                        let scale = interface
                            .get("scale")
                            .and_then(|s| s.as_u64())
                            .and_then(|s| u16::try_from(s).ok());
                        views.set_scale_setting(scale);
                        views.clips.set_on(
                            interface.get("clipboard_off").and_then(|v| v.as_bool()) != Some(true),
                        );
                        let auto = views.auto_scale();
                        if auto > 0 {
                            interface.insert("auto_scale".into(), json!(auto));
                        }
                    }
                    if r.ok
                        && let Role::Home {
                            views, compositor, ..
                        } = &self.role
                        && let Some(bindings) = r
                            .result
                            .as_ref()
                            .and_then(|v| v.pointer("/shortcuts/bindings"))
                        && let Ok(keymap) =
                            serde_json::from_value::<Keymap>(json!({ "bindings": bindings }))
                    {
                        apply_keymap(views, compositor, keymap);
                    }
                    BridgeResponse::json(if r.ok { 200 } else { 422 }, &r)
                }
                Err(e) => BridgeResponse::error(502, format!("core unreachable: {e}")),
            };
        }
        let answer = call(core, request);
        if let (Some(id), 200, Role::Home { views, .. }) = (withdrawn, answer.status, &self.role) {
            for view in views.list().into_iter().filter(|v| v.app_id == id) {
                views.close(view.id);
            }
        }
        answer
    }
}

/// Tous les domaines Web accordés, toutes apps confondues.
fn core_value(
    core: &Mutex<CoreLink>,
    request: serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    let request: Request = serde_json::from_value(request)?;
    let response = core.lock().expect("verrou du lien").call(request)?;
    anyhow::ensure!(response.ok, "{:?}", response.error);
    Ok(response.result.unwrap_or_default())
}

fn all_granted_web_domains(core: &Mutex<CoreLink>) -> anyhow::Result<Vec<String>> {
    let request: Request = serde_json::from_value(json!({ "method": "list_apps" }))?;
    let response = core.lock().expect("verrou du lien").call(request)?;
    anyhow::ensure!(response.ok, "list_apps : {:?}", response.error);
    let apps = response.result.unwrap_or_default();
    let caps: Vec<hubio_manifest::Capability> = apps
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|app| app["rights"].as_array().into_iter().flatten())
        .filter(|r| r["granted"] == true)
        .filter_map(|r| r["capability"].as_str()?.parse().ok())
        .collect();
    Ok(hubio_manifest::web::web_domains(&caps)
        .into_iter()
        .map(str::to_owned)
        .collect())
}

/// Les domaines Web accordés à l'app `id`, d'après le cœur (`list_apps` :
/// droits accordés, app activée). Rien si l'app n'est pas listée.
fn granted_web_domains(core: &Mutex<CoreLink>, id: &str) -> anyhow::Result<Vec<String>> {
    let request: Request = serde_json::from_value(json!({ "method": "list_apps" }))?;
    let response = core.lock().expect("verrou du lien").call(request)?;
    anyhow::ensure!(response.ok, "list_apps : {:?}", response.error);
    let apps = response.result.unwrap_or_default();
    let Some(app) = apps
        .as_array()
        .and_then(|a| a.iter().find(|a| a["id"] == id))
    else {
        return Ok(Vec::new());
    };
    let caps: Vec<hubio_manifest::Capability> = app["rights"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["granted"] == true)
        .filter_map(|r| r["capability"].as_str()?.parse().ok())
        .collect();
    Ok(hubio_manifest::web::web_domains(&caps)
        .into_iter()
        .map(str::to_owned)
        .collect())
}

/// Le paramètre `params` (JSON encodé) d'une chaîne de requête.
fn params(query: &str) -> Result<Option<serde_json::Value>, BridgeResponse> {
    let Some(raw) = query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == "params")
        .map(|(_, v)| v)
    else {
        return Ok(None);
    };
    percent_decode(raw)
        .and_then(|p| serde_json::from_str(&p).map_err(|e| e.to_string()))
        .map(Some)
        .map_err(|e| BridgeResponse::error(400, format!("unreadable params: {e}")))
}

/// Applique des raccourcis dans le shell, et les passe au compositeur
/// (s'il y en a un) quand ils changent.
fn apply_keymap(views: &Views, compositor: &Compositor, keymap: Keymap) {
    let bindings = keymap.bindings.clone();
    if views.set_keymap(keymap)
        && let Some(Err(e)) =
            compositor.request(&json!({ "op": "shortcuts", "bindings": bindings }))
    {
        eprintln!("hubio-shell: shortcuts not passed to the compositor: {e}");
    }
}

fn call(core: &Mutex<CoreLink>, request: Request) -> BridgeResponse {
    match core.lock().expect("verrou du lien").call(request) {
        Ok(r) => BridgeResponse::json(if r.ok { 200 } else { 422 }, &r),
        Err(e) => BridgeResponse::error(502, format!("core unreachable: {e}")),
    }
}

/// Gives a file of the user's to the core, piece by piece. Its path.
fn send_file(
    bytes: &[u8],
    name: String,
    screenshot: bool,
    mut call: impl FnMut(Request) -> anyhow::Result<Response>,
) -> Result<String, String> {
    use base64::Engine as _;
    use hubio_protocol::protocol::FileReceive;
    let mut ask = |receive: FileReceive| match call(Request::FileReceive { receive }) {
        Ok(r) if r.ok => Ok(r.result.unwrap_or_default()),
        Ok(r) => Err(r.error.unwrap_or_default()),
        Err(e) => Err(format!("core unreachable: {e}")),
    };
    let started = ask(FileReceive::Start {
        name,
        from: String::new(),
        screenshot,
        in_doc: !screenshot,
    })?;
    let id = started["id"].as_u64().unwrap_or(0);
    let mut whole = || {
        for part in bytes.chunks(8 * 1024 * 1024) {
            let data = base64::engine::general_purpose::STANDARD.encode(part);
            ask(FileReceive::Data { id, data })?;
        }
        let end = ask(FileReceive::End { id })?;
        Ok(end["path"].as_str().unwrap_or_default().to_owned())
    };
    let end = whole();
    if end.is_err() {
        let _ = ask(FileReceive::Cancel { id });
    }
    end
}

/// Where the pictures of a doc can be.
const PICTURE_FOLDERS: &[&str] = &["~/Documents/Docs/", "~/Pictures/"];
/// A larger file is drawn smaller: a photo is worth many times the page.
const LARGE_PICTURE: usize = 1_500_000;

/// The pictures of a doc, for the apps of the system:
/// `picture?path=` draws one, `paste_picture?name=` keeps the one of the
/// clipboard (no `path` when it holds text, or nothing), and `add_picture`
/// takes one the user chose, piece by piece (`step=start&name=`,
/// `step=data&id=&data=`, `step=end&id=`).
fn doc_picture(
    core: &Mutex<CoreLink>,
    view: Option<&(Arc<Views>, u64)>,
    what: &str,
    query: &str,
) -> BridgeResponse {
    use hubio_protocol::protocol::FileReceive;
    let ask = |request| match core.lock().expect("verrou du lien").call(request) {
        Ok(r) if r.ok => Ok(r.result.unwrap_or_default()),
        Ok(r) => Err(r.error.unwrap_or_default()),
        Err(e) => Err(format!("core unreachable: {e}")),
    };
    let param = |name| query_param(query, name).unwrap_or_default();
    let kind = |name: &str| {
        crate::pictures::drawable(name).filter(|_| !name.to_ascii_lowercase().ends_with(".pdf"))
    };
    let kept = |path: Option<String>| BridgeResponse::json(200, &json!({"ok": true, "path": path}));
    if what == "picture" {
        let path = param("path");
        let Some(content_type) =
            kind(&path).filter(|_| PICTURE_FOLDERS.iter().any(|f| path.starts_with(f)))
        else {
            return BridgeResponse::error(415, "not a picture of a doc");
        };
        let drawn = ask(Request::FileData { path }).and_then(|r| {
            let bytes = crate::pictures::decode(&r).map_err(|e| e.to_string())?;
            if bytes.len() < LARGE_PICTURE || content_type == "image/gif" {
                return Ok((bytes, content_type));
            }
            crate::pictures::thumbnail(bytes, content_type, 1024).map_err(|e| e.to_string())
        });
        return match drawn {
            Ok((body, content_type)) => BridgeResponse {
                status: 200,
                content_type,
                body,
            },
            Err(e) => BridgeResponse::error(404, e),
        };
    }
    if what == "paste_picture" {
        let Some(picture) = view.and_then(|(views, _)| views.captures.pasted()) else {
            return kept(None);
        };
        let name = param("name");
        let sent = crate::captures::png(&picture).and_then(|bytes| {
            send_file(&bytes, name, false, |r| {
                core.lock().expect("verrou du lien").call(r)
            })
        });
        return match sent {
            Ok(path) => kept(Some(path)),
            Err(e) => BridgeResponse::error(422, e),
        };
    }
    let id = param("id").parse().unwrap_or(0);
    let receive = match param("step").as_str() {
        "start" if kind(&param("name")).is_some() => FileReceive::Start {
            name: param("name"),
            from: String::new(),
            screenshot: false,
            in_doc: true,
        },
        "start" => return BridgeResponse::error(415, "not a picture that can be shown"),
        "data" => FileReceive::Data {
            id,
            data: param("data"),
        },
        "end" => FileReceive::End { id },
        _ => return BridgeResponse::error(400, "step: start, data or end"),
    };
    match ask(Request::FileReceive { receive }) {
        Ok(result) => BridgeResponse::json(200, &json!({"ok": true, "result": result})),
        Err(e) => BridgeResponse::error(422, e),
    }
}

/// `hubio://api/<outil>?params=…` depuis une fenêtre d'app : la méthode
/// `app_tool` du cœur, au nom de l'app `app` (fixé par le pont, jamais par la
/// page). Le cœur vérifie les capabilities déclarées par l'app.
fn app_tool(
    core: Option<&Arc<Mutex<CoreLink>>>,
    app: &str,
    hub: Option<&str>,
    tool: &str,
    query: &str,
) -> BridgeResponse {
    let Some(core) = core else {
        return BridgeResponse::error(503, "core unreachable: this window has no tools");
    };
    let arguments = match params(query) {
        Ok(p) => p.unwrap_or_else(|| json!({})),
        Err(e) => return e,
    };
    let mut request = json!({
        "method": "app_tool",
        "params": { "app": app, "name": tool, "arguments": arguments },
    });
    if let Some(hub) = hub {
        request["params"]["hub"] = json!(hub);
    }
    match serde_json::from_value(request) {
        Ok(request) => call(core, request),
        Err(e) => BridgeResponse::error(400, format!("invalid request: {e}")),
    }
}

/// Les fichiers du SDK des apps, compilés dans le shell (code de confiance) :
/// `hubio://sdk/hubio.js` (stores, outils, composants sans style) et
/// `hubio://sdk/hubio.css` (le thème de Hubio). Servis à toutes les pages.
const SDK: &[(&str, &str, &str)] = &[
    (
        "hubio.js",
        "text/javascript; charset=utf-8",
        include_str!("../sdk/hubio.js"),
    ),
    (
        "icons.js",
        "text/javascript; charset=utf-8",
        include_str!("../sdk/icons.js"),
    ),
    (
        "hubio.css",
        "text/css; charset=utf-8",
        include_str!("../sdk/hubio.css"),
    ),
];

fn serve_sdk(path: &str) -> BridgeResponse {
    match SDK.iter().find(|(name, _, _)| *name == path) {
        Some((_, content_type, body)) => BridgeResponse {
            status: 200,
            content_type,
            body: body.as_bytes().to_vec(),
        },
        None => BridgeResponse::error(404, format!("not in the SDK: {path}")),
    }
}

/// `hubio://system/<quoi>` depuis une fenêtre d'app :
/// - `status` : batterie et réseau, si l'app détient `system:status:read` ;
/// - `threads` : les threads (méthode `app_tasks`), si elle détient `task:*:read`.
///
/// Dans les deux cas, c'est le cœur qui dit ce qui est accordé à l'app.
fn app_system(core: Option<&Arc<Mutex<CoreLink>>>, app: &str, what: &str) -> BridgeResponse {
    let Some(core) = core else {
        return BridgeResponse::error(503, "core unreachable: this window has no data");
    };
    let request = |method: &str| -> Result<Request, BridgeResponse> {
        serde_json::from_value(json!({"method": method, "params": {"app": app}}))
            .map_err(|e| BridgeResponse::error(400, format!("invalid request: {e}")))
    };
    match what {
        "threads" => match request("app_tasks") {
            Ok(r) => call(core, r),
            Err(e) => e,
        },
        "status" => {
            let session = match request("app_session") {
                Ok(r) => core.lock().expect("verrou du lien").call(r),
                Err(e) => return e,
            };
            let granted = match session {
                Ok(r) if r.ok => r.result.unwrap_or_default()["granted"].clone(),
                Ok(r) => return BridgeResponse::json(422, &r),
                Err(e) => return BridgeResponse::error(502, format!("core unreachable: {e}")),
            };
            let wanted: hubio_manifest::Capability = "system:status:read".parse().expect("valide");
            let holds = granted
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c.as_str()?.parse::<hubio_manifest::Capability>().ok())
                .any(|c| c.covers(&wanted));
            if !holds {
                return BridgeResponse::error(
                    422,
                    format!(
                        "app {app} lacks the system:status:read right (approve its rights from the home screen)"
                    ),
                );
            }
            let info = SystemInfo::read(false);
            BridgeResponse::json(
                200,
                &json!({"ok": true, "result": {"network": info.network, "battery": info.battery}}),
            )
        }
        other => BridgeResponse::error(404, format!("unknown hubio://system/{other}")),
    }
}

/// `hubio://system/hub` : pour une app ouverte comme vue d'un hub, le nom du
/// hub et ses ressources qu'elle ouvre. `null` pour une app ouverte seule.
fn app_hub(core: Option<&Arc<Mutex<CoreLink>>>, app: &str, hub: Option<&str>) -> BridgeResponse {
    let Some(hub) = hub else {
        return BridgeResponse::json(200, &json!({"ok": true, "result": null}));
    };
    let Some(core) = core else {
        return BridgeResponse::error(503, "core unreachable: this window has no data");
    };
    match serde_json::from_value(json!({"method": "app_hub", "params": {"app": app, "hub": hub}})) {
        Ok(request) => call(core, request),
        Err(e) => BridgeResponse::error(400, format!("invalid request: {e}")),
    }
}

/// `hubio://system/hubs` : pour une app ouverte seule ou dans un hub, les
/// hubs qui rangent des ressources qu'elle ouvre et peut lire (l'app Docs y
/// voit à quel hub appartient chaque doc).
fn app_hubs(core: Option<&Arc<Mutex<CoreLink>>>, app: &str) -> BridgeResponse {
    let Some(core) = core else {
        return BridgeResponse::error(503, "core unreachable: this window has no data");
    };
    match serde_json::from_value(json!({"method": "app_hubs", "params": {"app": app}})) {
        Ok(request) => call(core, request),
        Err(e) => BridgeResponse::error(400, format!("invalid request: {e}")),
    }
}

/// `hubio://system/untag?path=<~/…>` : pour une app ouverte comme vue d'un
/// hub, retirer l'étiquette du hub d'un doc (le hub vient du pont).
fn app_untag(
    core: Option<&Arc<Mutex<CoreLink>>>,
    app: &str,
    hub: Option<&str>,
    query: &str,
) -> BridgeResponse {
    let Some(hub) = hub else {
        return BridgeResponse::error(409, "this app is not open in a hub");
    };
    let Some(path) = query_param(query, "path") else {
        return BridgeResponse::error(400, "path is missing");
    };
    let Some(core) = core else {
        return BridgeResponse::error(503, "core unreachable: this window has no data");
    };
    match serde_json::from_value(
        json!({"method": "app_untag_doc", "params": {"app": app, "hub": hub, "path": path}}),
    ) {
        Ok(request) => call(core, request),
        Err(e) => BridgeResponse::error(400, format!("invalid request: {e}")),
    }
}

/// `hubio://system/content-box?x=…&width=…` : l'app dit où est la colonne
/// où l'on lit ou écrit (pixels CSS de sa vue), pour que l'accueil y centre
/// la barre d'intention. Une simple indication d'affichage.
fn content_box(view: Option<&(Arc<Views>, u64)>, query: &str) -> BridgeResponse {
    let Some((views, id)) = view else {
        return BridgeResponse::error(409, "this window is not a home screen view");
    };
    let num = |name: &str| {
        query_param(query, name)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0 && *v < 100_000.0)
    };
    let (Some(x), Some(width)) = (num("x"), num("width")) else {
        return BridgeResponse::error(400, "x and width: positive numbers");
    };
    views.set_content_box(*id, ContentBox { x, width });
    BridgeResponse::json(200, &json!({"ok": true}))
}

/// `hubio://system/trail?now={…}`: what the app has open (`open`, one of
/// `items`), what else it could show, and the words of its « new » entry
/// (`add`), for the breadcrumb. Without `now`: nothing to say.
fn app_trail(view: Option<&(Arc<Views>, u64)>, query: &str) -> BridgeResponse {
    let Some((views, id)) = view else {
        return BridgeResponse::error(409, "this window is not a home screen view");
    };
    let trail = match query_param(query, "now") {
        None => None,
        Some(now) => match serde_json::from_str::<Value>(&now)
            .ok()
            .and_then(|v| clean_trail(&v))
        {
            Some(trail) => Some(trail),
            None => return BridgeResponse::error(400, "now: {open, title, items, add}"),
        },
    };
    if views.set_trail(*id, trail) {
        views.command(crate::session::ViewCommand::TellHome {
            function: "__hubioTrail",
            value: json!({ "view": id }),
            keyboard: false,
        });
    }
    BridgeResponse::json(200, &json!({"ok": true}))
}

/// Only what the breadcrumb shows, and no more of it than a menu holds.
fn clean_trail(now: &Value) -> Option<Value> {
    let words = |v: &Value, max: usize| -> Option<String> {
        let line: String = v
            .as_str()?
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(max)
            .collect();
        let line = line.trim();
        (!line.is_empty()).then(|| line.to_owned())
    };
    let id = |v: &Value| v.as_str().filter(|s| s.len() <= 1000).map(str::to_owned);
    let items: Vec<Value> = now["items"]
        .as_array()?
        .iter()
        .take(300)
        .filter_map(|i| Some(json!({ "id": id(&i["id"])?, "title": words(&i["title"], 120)? })))
        .collect();
    Some(json!({
        "open": id(&now["open"]),
        "title": words(&now["title"], 120),
        "items": items,
        "add": words(&now["add"], 40),
    }))
}

/// Un identifiant de hub : `[a-z0-9-]`, 1 à 64 caractères (comme le cœur).
fn valid_hub_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Encode un paramètre d'URL (tout sauf `[A-Za-z0-9-._~/]`).
fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Comme [`serve_file`], avec repli sur `index.html` pour les routes de
/// l'application monopage (chemins sans extension).
fn serve_spa(root: &Path, path: &str) -> BridgeResponse {
    let response = serve_file(root, path);
    let is_route = Path::new(path).extension().is_none();
    if response.status == 404 && is_route {
        serve_file(root, "index.html")
    } else {
        response
    }
}

/// L'app Linux qui lance les jeux Steam (os/files/usr/share/hubio/native-apps).
const STEAM_APP: &str = "com.valvesoftware.Steam";

fn serve_file(root: &Path, path: &str) -> BridgeResponse {
    let path = match percent_decode(path) {
        Ok(p) => p,
        Err(e) => return BridgeResponse::error(400, e),
    };
    let relative = Path::new(if path.is_empty() { "index.html" } else { &path });
    if relative
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return BridgeResponse::error(403, "path refused");
    }
    let full = root.join(relative);
    match std::fs::read(&full) {
        Ok(body) => BridgeResponse {
            status: 200,
            content_type: content_type(&full),
            body,
        },
        Err(_) => BridgeResponse::error(404, format!("not found: {path}")),
    }
}

/// Le thème de Hubio (`ui/theme/`), compilé dans le shell : une fenêtre d'app
/// n'a pas le dossier de l'interface, et la direction artistique ne doit pas
/// dépendre de ce que l'app embarque.
const THEME: &[(&str, &[u8])] = &[
    ("hubio.css", include_bytes!("../../../ui/theme/hubio.css")),
    // Charts, for any app.
    ("charts.js", include_bytes!("../../../ui/theme/charts.js")),
    ("charts.css", include_bytes!("../../../ui/theme/charts.css")),
    ("pane.js", include_bytes!("../../../ui/theme/pane.js")),
    ("pane.css", include_bytes!("../../../ui/theme/pane.css")),
    (
        "fonts/inter-latin-400-italic.woff2",
        include_bytes!("../../../ui/theme/fonts/inter-latin-400-italic.woff2"),
    ),
    (
        "fonts/inter-latin-600-italic.woff2",
        include_bytes!("../../../ui/theme/fonts/inter-latin-600-italic.woff2"),
    ),
    (
        "fonts/inter-latin-ext-400-italic.woff2",
        include_bytes!("../../../ui/theme/fonts/inter-latin-ext-400-italic.woff2"),
    ),
    (
        "fonts/inter-latin-ext-600-italic.woff2",
        include_bytes!("../../../ui/theme/fonts/inter-latin-ext-600-italic.woff2"),
    ),
    (
        "fonts/inter-latin-400-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/inter-latin-400-normal.woff2"),
    ),
    (
        "fonts/inter-latin-500-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/inter-latin-500-normal.woff2"),
    ),
    (
        "fonts/inter-latin-600-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/inter-latin-600-normal.woff2"),
    ),
    (
        "fonts/inter-latin-ext-400-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/inter-latin-ext-400-normal.woff2"),
    ),
    (
        "fonts/inter-latin-ext-500-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/inter-latin-ext-500-normal.woff2"),
    ),
    (
        "fonts/inter-latin-ext-600-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/inter-latin-ext-600-normal.woff2"),
    ),
    (
        "fonts/nunito-latin-400-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/nunito-latin-400-normal.woff2"),
    ),
    (
        "fonts/nunito-latin-500-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/nunito-latin-500-normal.woff2"),
    ),
    (
        "fonts/nunito-latin-600-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/nunito-latin-600-normal.woff2"),
    ),
    (
        "fonts/nunito-latin-ext-400-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/nunito-latin-ext-400-normal.woff2"),
    ),
    (
        "fonts/nunito-latin-ext-500-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/nunito-latin-ext-500-normal.woff2"),
    ),
    (
        "fonts/nunito-latin-ext-600-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/nunito-latin-ext-600-normal.woff2"),
    ),
    (
        "fonts/source-serif-4-latin-400-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/source-serif-4-latin-400-normal.woff2"),
    ),
    (
        "fonts/source-serif-4-latin-500-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/source-serif-4-latin-500-normal.woff2"),
    ),
    (
        "fonts/source-serif-4-latin-600-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/source-serif-4-latin-600-normal.woff2"),
    ),
    (
        "fonts/source-serif-4-latin-ext-400-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/source-serif-4-latin-ext-400-normal.woff2"),
    ),
    (
        "fonts/source-serif-4-latin-ext-500-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/source-serif-4-latin-ext-500-normal.woff2"),
    ),
    (
        "fonts/source-serif-4-latin-ext-600-normal.woff2",
        include_bytes!("../../../ui/theme/fonts/source-serif-4-latin-ext-600-normal.woff2"),
    ),
    // KaTeX (formules mathématiques des docs et des réponses), servi à
    // toute app sous hubio://theme/katex/ : woff2 seulement (Servo les lit).
    (
        "katex/katex.min.js",
        include_bytes!("../../../ui/theme/katex/katex.min.js"),
    ),
    (
        "katex/katex.min.css",
        include_bytes!("../../../ui/theme/katex/katex.min.css"),
    ),
    (
        "katex/fonts/KaTeX_AMS-Regular.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_AMS-Regular.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Caligraphic-Bold.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Caligraphic-Bold.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Caligraphic-Regular.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Caligraphic-Regular.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Fraktur-Bold.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Fraktur-Bold.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Fraktur-Regular.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Fraktur-Regular.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Main-Bold.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Main-Bold.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Main-BoldItalic.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Main-BoldItalic.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Main-Italic.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Main-Italic.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Main-Regular.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Main-Regular.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Math-BoldItalic.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Math-BoldItalic.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Math-Italic.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Math-Italic.woff2"),
    ),
    (
        "katex/fonts/KaTeX_SansSerif-Bold.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_SansSerif-Bold.woff2"),
    ),
    (
        "katex/fonts/KaTeX_SansSerif-Italic.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_SansSerif-Italic.woff2"),
    ),
    (
        "katex/fonts/KaTeX_SansSerif-Regular.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_SansSerif-Regular.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Script-Regular.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Script-Regular.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Size1-Regular.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Size1-Regular.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Size2-Regular.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Size2-Regular.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Size3-Regular.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Size3-Regular.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Size4-Regular.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Size4-Regular.woff2"),
    ),
    (
        "katex/fonts/KaTeX_Typewriter-Regular.woff2",
        include_bytes!("../../../ui/theme/katex/fonts/KaTeX_Typewriter-Regular.woff2"),
    ),
];

/// `icons/lucide/<name>.svg` and `icons/ph/<weight>/<name>.svg`, in
/// `currentColor`: for Hubio's pages and for any app (docs/icons.md).
fn serve_icon(path: &str) -> BridgeResponse {
    let icon = path.strip_suffix(".svg").and_then(|p| {
        let parts: Vec<&str> = p.split('/').collect();
        match parts[..] {
            ["lucide", name] => hubio_icons::find(name)
                .filter(|i| !i.is_phosphor())
                .map(|i| i.svg("")),
            ["ph", weight, name] if hubio_icons::WEIGHTS.contains(&weight) => {
                hubio_icons::find_phosphor(name).map(|i| i.svg(weight))
            }
            _ => None,
        }
    });
    match icon {
        Some(svg) => BridgeResponse {
            status: 200,
            content_type: "image/svg+xml",
            body: svg.into_bytes(),
        },
        None => BridgeResponse::error(404, format!("no such icon: {path}")),
    }
}

fn serve_theme(path: &str) -> BridgeResponse {
    if let Some(icon) = path.strip_prefix("icons/") {
        return serve_icon(icon);
    }
    match THEME.iter().find(|(name, _)| *name == path) {
        Some((name, body)) => {
            let mut body = body.to_vec();
            if *name == "hubio.css" {
                body.extend(crate::appearance::sheet().into_bytes());
            }
            BridgeResponse {
                status: 200,
                content_type: content_type(Path::new(name)),
                body,
            }
        }
        None => BridgeResponse::error(404, format!("not found in the theme: {path}")),
    }
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("wasm") => "application/wasm",
        Some("map") => "application/json",
        Some("txt") => "text/plain; charset=utf-8",
        Some("ico") => "image/x-icon",
        Some("webp") => "image/webp",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        _ => "application/octet-stream",
    }
}

/// La valeur décodée du paramètre `name` d'une chaîne de requête.
fn query_param(query: &str, name: &str) -> Option<String> {
    query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == name)
        .and_then(|(_, v)| percent_decode(v).ok())
}

fn percent_decode(s: &str) -> Result<String, String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = s.get(i + 1..i + 3).ok_or("truncated % escape")?;
                out.push(u8::from_str_radix(hex, 16).map_err(|_| "invalid % escape")?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| "invalid UTF-8".to_owned())
}

#[cfg(test)]
mod tests {
    use hubio_core::audit::AuditLog;
    use hubio_core::policy::Policy;

    use super::*;

    fn bridge() -> (Bridge, tempfile::TempDir) {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(repo.join("components")).unwrap();
        let ui = tempfile::tempdir().unwrap();
        std::fs::write(ui.path().join("index.html"), "<h1>Hubio</h1>").unwrap();
        let b = Bridge::new(
            CoreLink::InProcess(Box::new(core)),
            ui.path(),
            repo.join("components"),
        );
        (b, ui)
    }

    fn json(r: &BridgeResponse) -> serde_json::Value {
        serde_json::from_slice(&r.body).unwrap()
    }

    #[test]
    fn an_app_window_only_sees_its_own_files() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let b = Bridge::for_app("org.hubio.hello", repo.join("components"), None).unwrap();
        assert_eq!(
            b.window_identity(),
            ("Hello Hubio".to_owned(), "org.hubio.hello".to_owned())
        );
        assert_eq!(
            b.handle("hubio://app/org.hubio.hello/index.html").status,
            200
        );
        assert_eq!(b.handle("hubio://core/ping").status, 403);
        assert_eq!(
            b.handle("hubio://shell/launch?id=org.hubio.hello").status,
            403
        );
        assert_eq!(b.handle("hubio://ui/").status, 403);
        // Le thème est le même pour tous : la feuille de style et la police.
        let css = b.handle("hubio://theme/hubio.css");
        assert_eq!(
            (css.status, css.content_type),
            (200, "text/css; charset=utf-8")
        );
        assert_eq!(
            b.handle("hubio://theme/fonts/inter-latin-400-normal.woff2")
                .status,
            200
        );
        assert_eq!(b.handle("hubio://theme/../Cargo.toml").status, 404);
        let icon = |p: &str| b.handle(&format!("hubio://theme/icons/{p}"));
        assert_eq!(icon("lucide/flame.svg").content_type, "image/svg+xml");
        assert_eq!(icon("ph/duotone/guitar.svg").status, 200);
        for none in [
            "lucide/no-such.svg",
            "ph/huge/guitar.svg",
            "ph/fill/../x",
            "",
        ] {
            assert_eq!(icon(none).status, 404, "{none}");
        }
        // KaTeX, pour les formules : le script, sa feuille et chaque police
        // que la feuille cite.
        assert_eq!(b.handle("hubio://theme/katex/katex.min.js").status, 200);
        let katex = b.handle("hubio://theme/katex/katex.min.css");
        assert_eq!(katex.status, 200);
        let katex = String::from_utf8(katex.body).unwrap();
        for font in katex.split("url(").skip(1) {
            let font = &font[..font.find(')').unwrap()];
            assert_eq!(
                b.handle(&format!("hubio://theme/katex/{font}")).status,
                200,
                "{font}"
            );
        }
        assert_eq!(
            b.handle("hubio://app/org.hubio.file-sorter/hubio.toml")
                .status,
            403
        );
        // Un agent n'a pas de fenêtre.
        assert!(Bridge::for_app("org.hubio.file-sorter", repo.join("components"), None).is_err());
        // Sans cœur, pas d'outils.
        assert_eq!(b.handle("hubio://api/fs_list").status, 503);
    }

    #[test]
    fn an_app_calls_its_tools_in_its_own_name() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let home = tempfile::tempdir().unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(repo.join("components")).unwrap();
        core.set_home(home.path()).unwrap();
        let b = Bridge::for_app(
            "org.hubio.docs",
            repo.join("components"),
            Some(CoreLink::InProcess(Box::new(core))),
        )
        .unwrap();
        // {"path":"~/Documents/Docs/a.md","content":"# A"}
        let write =
            "%7B%22path%22%3A%22~%2FDocuments%2FDocs%2Fa.md%22%2C%22content%22%3A%22%23%20A%22%7D";
        let r = b.handle(&format!("hubio://api/fs_write?params={write}"));
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        assert!(home.path().join("Documents/Docs/a.md").exists());
        // Hors du dossier déclaré : refusé par le cœur.
        let r = b.handle("hubio://api/fs_list?params=%7B%22dir%22%3A%22~%22%7D");
        assert_eq!(r.status, 422);
        // Les méthodes du cœur restent fermées à une app.
        assert_eq!(b.handle("hubio://core/ping").status, 403);
    }

    #[test]
    fn a_web_app_opens_its_site_only_once_approved_and_sees_nothing_of_hubio() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let apps = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dir = apps.path().join("com.example.video");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("hubio.toml"),
            r#"id = "com.example.video"
name = "Vidéo"
version = "0.1.0"
kind = "app"
entry = "https://www.example.com/"
capabilities = ["web:example.com:browse", "web:examplecdn.net:browse"]
"#,
        )
        .unwrap();
        std::fs::write(dir.join("icon.svg"), "<svg/>").unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(repo.join("components")).unwrap();
        core.load_user_apps(apps.path()).unwrap();
        core.set_home(home.path()).unwrap();
        let home_shell = Bridge::new(
            CoreLink::InProcess(Box::new(core)),
            "ui",
            repo.join("components"),
        )
        .with_user_apps(Some(apps.path().to_path_buf()));

        // Avant l'approbation : ne s'ouvre pas, et son pont n'a aucun domaine.
        let r = home_shell.handle("hubio://shell/launch?id=com.example.video");
        assert_eq!(r.status, 422);
        assert!(String::from_utf8_lossy(&r.body).contains("approval"));
        let b = home_shell.app_bridge("com.example.video").unwrap();
        assert_eq!(b.web_access(), Some(&[][..]));
        assert!(!b.web_allows("https://www.example.com/"));
        assert!(!b.web_allows_resource("https://img.examplecdn.net/a.jpg"));
        // L'accueil sert son icône.
        assert_eq!(
            home_shell
                .handle("hubio://app/com.example.video/icon.svg")
                .status,
            200
        );

        let r = home_shell
            .handle("hubio://core/approve_app?params=%7B%22id%22%3A%22com.example.video%22%7D");
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        let r = home_shell.handle("hubio://shell/launch?id=com.example.video");
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        let opened = home_shell.views().unwrap().windows_json();
        assert!(
            opened.iter().any(
                |w| w.to_string().contains("https://www.example.com/") || w["title"] == "Vidéo"
            ),
            "{opened:?}"
        );

        // Ses domaines sont gardés : une visite n'oublie pas leurs cookies.
        let mut kept = home_shell.kept_web_domains();
        kept.sort();
        assert_eq!(kept, ["example.com", "examplecdn.net"]);

        // Approuvée : ses domaines (et sous-domaines), rien d'autre.
        let b = home_shell.app_bridge("com.example.video").unwrap();
        assert!(b.is_web() && !b.is_visit());
        assert!(b.web_allows("https://www.example.com/watch?v=1"));
        assert!(b.web_allows("https://img.examplecdn.net/a.jpg"));
        assert!(!b.web_allows("http://www.example.com/"));
        assert!(!b.web_allows("https://tracker.net/p.gif"));
        assert!(!b.web_allows("https://example.com.tracker.net/"));
        assert!(!b.web_allows("hubio://ui/"));
        // Ses ressources viennent d'où elles veulent, en https, à nom de domaine.
        assert!(b.web_allows_resource("https://tracker.net/p.gif"));
        assert!(!b.web_allows_resource("http://tracker.net/p.gif"));
        assert!(!b.web_allows_resource("https://192.168.1.1/"));
        assert!(!b.web_allows_resource("https://localhost/"));
        assert!(!b.web_allows_resource("hubio://core/ping"));
        // Rien de Hubio : ni cœur, ni outils, ni fichiers, ni thème.
        for url in [
            "hubio://core/ping",
            "hubio://api/fs_list",
            "hubio://system/status",
            "hubio://app/com.example.video/icon.svg",
            "hubio://theme/hubio.css",
            "hubio://sdk/hubio.js",
            "hubio://shell/launch?id=org.hubio.docs",
            "hubio://ui/",
        ] {
            assert_eq!(b.handle(url).status, 403, "{url}");
        }
        // Retirer ses droits ferme sa vue.
        let r = home_shell
            .handle("hubio://core/revoke_app?params=%7B%22id%22%3A%22com.example.video%22%7D");
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        assert!(
            home_shell
                .views()
                .unwrap()
                .list()
                .iter()
                .all(|v| v.app_id != "com.example.video")
        );
        // Une app ordinaire n'a pas d'accès Web.
        let docs = home_shell.app_bridge("org.hubio.docs").unwrap();
        assert_eq!(docs.web_access(), None);
        assert!(!docs.web_allows("https://www.example.com/"));
        assert!(!docs.web_allows_resource("https://www.example.com/"));
    }

    #[test]
    fn a_visit_goes_anywhere_on_the_web_and_sees_nothing_of_hubio() {
        let (home_shell, _home) = bridge();
        let views = home_shell.views().unwrap();
        // Seul l'accueil ouvre une visite, et seulement sur une page https.
        for bad in [
            "http%3A%2F%2Fexample.com%2F",
            "hubio%3A%2F%2Fcore%2Fping",
            "https%3A%2F%2F10.0.0.1%2F",
            "javascript%3Aalert(1)",
        ] {
            let r = home_shell.handle(&format!("hubio://shell/visit?url={bad}"));
            assert_eq!(r.status, 422, "{bad}");
        }
        assert_eq!(home_shell.handle("hubio://shell/visit").status, 400);
        assert_eq!(
            home_shell.handle("hubio://shell/visit_nav?do=back").status,
            404
        );
        let r = home_shell
            .handle("hubio://shell/visit?url=https%3A%2F%2Fwww.lisboacard.org%2Fprices%3Fa%3D1");
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        let id = json(&r)["result"]["view"].as_u64().unwrap();
        let visit = views.current_visit().unwrap();
        // L'adresse demandée n'est pas encore celle qu'on affiche.
        assert_eq!(visit.url, "");
        assert_eq!(
            visit.pending.as_deref(),
            Some("https://www.lisboacard.org/prices?a=1")
        );

        // L'accueil lit chez qui l'on est dans la liste des fenêtres.
        let w = json(&home_shell.handle("hubio://shell/windows"));
        assert_eq!(w["visit"]["id"], id);
        assert_eq!(w["visit"]["host"], serde_json::Value::Null);
        assert_eq!(w["visit"]["pending_host"], "www.lisboacard.org");
        // La page est là (dit par le moteur) : le bandeau nomme son site.
        views.update_visit(id, |v| {
            v.url = v.pending.take().unwrap();
        });
        let w = json(&home_shell.handle("hubio://shell/windows"));
        assert_eq!(w["visit"]["site"], "lisboacard.org");
        assert_eq!(w["visit"]["host"], "www.lisboacard.org");
        assert_eq!(w["visit"]["kept"], false);
        // Elle n'est pas une app ouverte.
        assert_eq!(w["windows"].as_array().unwrap().len(), 1);

        // Son cadre, ses déplacements.
        assert_eq!(
            home_shell
                .handle("hubio://shell/visit_frame?x=1&y=2&w=3")
                .status,
            400
        );
        assert_eq!(
            home_shell
                .handle("hubio://shell/visit_frame?x=160&y=64&w=1120&h=780&bar=48")
                .status,
            200
        );
        assert_eq!(views.visit_frame().unwrap().1.bar, 48.0);
        assert_eq!(
            home_shell
                .handle("hubio://shell/visit_nav?do=reload")
                .status,
            200
        );
        assert_eq!(
            home_shell
                .handle("hubio://shell/visit_nav?do=sideways")
                .status,
            400
        );

        // Son pont : tout le Web https à nom de domaine, rien de Hubio.
        let b = home_shell.visit_bridge().unwrap();
        assert!(b.is_web() && b.is_visit());
        assert_eq!(b.web_access(), None);
        assert!(b.views().is_none());
        assert!(b.web_allows("https://www.lisboacard.org/"));
        assert!(b.web_allows("https://anything.example/page"));
        assert!(b.web_allows_resource("https://cdn.example.net/a.js"));
        for bad in [
            "http://www.lisboacard.org/",
            "https://192.168.1.1/",
            "https://localhost/",
            "https://user@lisboacard.org/",
            "hubio://ui/",
            "file:///etc/passwd",
        ] {
            assert!(!b.web_allows(bad), "{bad}");
            assert!(!b.web_allows_resource(bad), "{bad}");
        }
        for url in [
            "hubio://core/ping",
            "hubio://api/fs_list",
            "hubio://shell/visit?url=https%3A%2F%2Fa.example%2F",
            "hubio://theme/hubio.css",
            "hubio://sdk/hubio.js",
            "hubio://ui/",
        ] {
            assert_eq!(b.handle(url).status, 403, "{url}");
        }
        // Une visite n'en ouvre pas une autre, une app non plus.
        assert!(b.visit_bridge().is_err());
        assert!(b.kept_web_domains().is_empty());
        let docs = home_shell.app_bridge("org.hubio.docs").unwrap();
        assert!(docs.visit_bridge().is_err());
        assert!(!docs.is_web());
        assert_eq!(
            docs.handle("hubio://shell/visit?url=https%3A%2F%2Fa.example%2F")
                .status,
            403
        );

        assert_eq!(home_shell.handle("hubio://shell/visit_close").status, 200);
        assert!(views.current_visit().is_none());
        assert!(json(&home_shell.handle("hubio://shell/windows"))["visit"].is_null());
    }

    #[test]
    fn a_generated_app_gets_data_only_once_approved() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let apps = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("Downloads")).unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(repo.join("components")).unwrap();
        core.load_user_apps(apps.path()).unwrap();
        core.set_home(home.path()).unwrap();
        // L'app, comme le créateur d'apps l'aurait écrite.
        let dir = apps.path().join("user.tableau");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("hubio.toml"),
            r#"id = "user.tableau"
name = "Tableau"
version = "0.1.0"
kind = "app"
entry = "index.html"
capabilities = ["ui:window:open", "system:status:read", "task:*:read", "fs:~/Downloads:list"]
"#,
        )
        .unwrap();
        std::fs::write(dir.join("index.html"), "<h1>Tableau</h1>").unwrap();
        core.load_user_apps(apps.path()).unwrap();
        let link = |c: Core| Some(CoreLink::InProcess(Box::new(c)));

        // Avant l'approbation : ses fichiers et le SDK, mais aucune donnée.
        let b = Bridge::for_app_in(
            "user.tableau",
            repo.join("components"),
            Some(apps.path().to_path_buf()),
            link(core),
        )
        .unwrap();
        assert_eq!(b.window_identity().0, "Tableau");
        // Its links go nowhere, and it opens no file elsewhere.
        assert!(!b.opens_links());
        assert_eq!(
            b.handle("hubio://system/open?path=~%2FDownloads%2Fa.pdf")
                .status,
            403
        );
        let docs =
            Bridge::for_app_in("org.hubio.docs", repo.join("components"), None, None).unwrap();
        assert!(docs.opens_links());
        assert_eq!(b.handle("hubio://app/user.tableau/index.html").status, 200);
        let sdk = b.handle("hubio://sdk/hubio.js");
        assert_eq!(
            (sdk.status, sdk.content_type),
            (200, "text/javascript; charset=utf-8")
        );
        assert!(String::from_utf8_lossy(&sdk.body).contains("export const clock"));
        assert_eq!(b.handle("hubio://sdk/hubio.css").status, 200);
        assert_eq!(b.handle("hubio://sdk/../hubio.toml").status, 404);
        assert_eq!(b.handle("hubio://system/status").status, 422);
        assert_eq!(b.handle("hubio://system/threads").status, 422);
        let r = b.handle("hubio://api/fs_list?params=%7B%22dir%22%3A%22~%2FDownloads%22%7D");
        assert_eq!(r.status, 422);
        assert!(String::from_utf8_lossy(&r.body).contains("approve"));
        assert_eq!(
            b.handle("hubio://core/approve_app").status,
            403,
            "une app ne s'approuve pas"
        );

        // Approuvée par l'utilisateur (l'accueil) : les données arrivent.
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(repo.join("components")).unwrap();
        core.load_user_apps(apps.path()).unwrap();
        core.set_home(home.path()).unwrap();
        let home_shell = Bridge::new(
            CoreLink::InProcess(Box::new(core)),
            "ui",
            repo.join("components"),
        )
        .with_user_apps(Some(apps.path().to_path_buf()));
        let r = home_shell
            .handle("hubio://core/approve_app?params=%7B%22id%22%3A%22user.tableau%22%7D");
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        assert_eq!(
            home_shell
                .handle("hubio://app/user.tableau/index.html")
                .status,
            200
        );
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(repo.join("components")).unwrap();
        core.load_user_apps(apps.path()).unwrap();
        core.set_home(home.path()).unwrap();
        let b = Bridge::for_app_in(
            "user.tableau",
            repo.join("components"),
            Some(apps.path().to_path_buf()),
            link(core),
        )
        .unwrap();
        assert_eq!(b.handle("hubio://system/status").status, 200);
        assert_eq!(b.handle("hubio://system/threads").status, 200);
        let r = b.handle("hubio://api/fs_list?params=%7B%22dir%22%3A%22~%2FDownloads%22%7D");
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        assert_eq!(b.handle("hubio://system/rm").status, 404);
    }

    #[test]
    fn an_app_that_declares_it_floats() {
        let (b, _ui) = bridge();
        let apps = tempfile::tempdir().unwrap();
        let dir = apps.path().join("user.chrono");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("hubio.toml"),
            "id = \"user.chrono\"\nname = \"Chrono\"\nversion = \"1.0.0\"\nkind = \"app\"\n\
             entry = \"index.html\"\n[pip]\nsize = [300, 200]",
        )
        .unwrap();
        let b = b.with_user_apps(Some(apps.path().to_path_buf()));
        let views = b.views().unwrap();
        assert_eq!(
            b.handle("hubio://shell/launch?id=org.hubio.hello").status,
            200
        );
        let r = b.handle("hubio://shell/launch?id=user.chrono");
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        let w = json(&b.handle("hubio://shell/windows"));
        assert_eq!(w["windows"][2]["pip"]["width"], 300.0);
        assert!(w["windows"][1]["pip"].is_null());

        // Hello ne le déclare pas.
        assert_eq!(b.handle("hubio://shell/float?id=1").status, 422);
        assert_eq!(b.handle("hubio://shell/float").status, 400);
        assert_eq!(b.handle("hubio://shell/float?id=9").status, 404);
        assert_eq!(b.handle("hubio://shell/float?id=2&x=1").status, 400);
        assert_eq!(b.handle("hubio://shell/float?id=2&off=1").status, 404);

        let r = b.handle("hubio://shell/float?id=2");
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        assert_eq!(json(&r)["result"]["width"], 302.0);
        assert_eq!(views.focused(), None);
        let r = b.handle("hubio://shell/float?id=2&x=40&y=60&w=400&h=300&bar=30");
        assert_eq!(json(&r)["result"]["x"], 40.0);
        assert_eq!(views.floating()[0].1.bar, 30.0);
        let w = json(&b.handle("hubio://shell/windows"));
        assert_eq!(w["windows"][2]["floating"]["height"], 300.0);

        assert_eq!(b.handle("hubio://shell/float?id=2&off=1").status, 200);
        assert_eq!(views.focused(), Some(2));
        assert!(views.floating().is_empty());
    }

    #[test]
    fn what_covers_a_page_and_what_is_asked_of_it() {
        use crate::session::ViewCommand;
        let (b, _ui) = bridge();
        let views = b.views().unwrap();
        let get = |path: &str| b.handle(&format!("hubio://shell/{path}")).status;
        assert_eq!(get("popup?x=1&y=2&w=30&h=40&radius=14"), 200);
        let p = views.popup().unwrap();
        assert_eq!((p.at.width, p.dim, p.radius), (30.0, 0.0, 14.0));
        assert_eq!(get("popup?back=1"), 200);
        assert!(views.popup().is_none());
        assert_eq!(views.take_commands(), [ViewCommand::KeyboardBack]);

        assert_eq!(get("find_bar?x=1&y=2&w=30&h=40"), 200);
        assert!(views.find_bar().is_some());
        assert_eq!(get("find_bar"), 200);
        assert!(views.find_bar().is_none());
        assert_eq!(get("find?view=3&words=caf%C3%A9&go=next"), 200);
        assert_eq!(get("find?view=3&go=sideways"), 400);
        assert_eq!(get("find?words=a"), 400);
        assert_eq!(get("zoom?view=3&do=in"), 200);
        assert_eq!(get("reader?view=3"), 200);
        assert_eq!(get("reader"), 400);
        assert_eq!(get("zoom?view=3&do=400"), 400);
        assert_eq!(views.take_commands().len(), 3);
        assert_eq!(get("site_icon?host=nowhere.example"), 404);
    }

    #[test]
    fn home_session_without_compositor() {
        let (b, _ui) = bridge();
        let r = b.handle("hubio://shell/windows");
        assert_eq!(r.status, 200);
        assert_eq!(json(&r)["available"], true);
        assert_eq!(
            json(&r)["windows"].as_array().unwrap().len(),
            1,
            "l'accueil seul"
        );
        let r = b.handle("hubio://shell/system");
        assert_eq!(r.status, 200);
        assert_eq!(json(&r)["result"]["compositor"], false);
        assert_eq!(b.handle("hubio://shell/focus").status, 400);
        assert_eq!(b.handle("hubio://shell/rm").status, 404);
    }

    #[test]
    fn apps_open_in_the_shell_engine_with_their_own_rights() {
        let (b, _ui) = bridge();
        let views = b.views().unwrap();
        // Un agent ou un identifiant douteux ne s'ouvre pas.
        assert_eq!(
            b.handle("hubio://shell/launch?id=org.hubio.file-sorter")
                .status,
            422
        );
        assert_eq!(b.handle("hubio://shell/launch?id=..%2Fetc").status, 422);
        let r = b.handle("hubio://shell/launch?id=org.hubio.hello");
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        assert_eq!(json(&r)["result"]["view"], 1);
        let opened = views.take_commands();
        assert!(matches!(
            &opened[..],
            [crate::session::ViewCommand::Open(v)]
                if v.url == "hubio://app/org.hubio.hello/index.html" && v.title == "Hello Hubio"
        ));
        let w = json(&b.handle("hubio://shell/windows"));
        assert_eq!(w["windows"][1]["app_id"], "org.hubio.hello");
        assert_eq!(w["windows"][1]["focused"], true);
        assert_eq!(b.handle("hubio://shell/focus?id=0").status, 200);
        assert_eq!(views.focused(), None);
        assert_eq!(b.handle("hubio://shell/focus?id=1").status, 200);
        assert_eq!(b.handle("hubio://shell/home").status, 200);
        assert_eq!(views.focused(), None);
        assert_eq!(b.handle("hubio://shell/focus?id=7").status, 404);
        assert_eq!(
            b.handle(&format!("hubio://shell/focus?id={GUEST}")).status,
            404
        );
        assert_eq!(
            b.handle("hubio://shell/viewport?x=0&y=48&w=1280&h=700")
                .status,
            200
        );
        assert_eq!(views.viewport().unwrap().y, 48.0);
        assert_eq!(
            b.handle("hubio://shell/viewport?x=0&y=0&w=0&h=1").status,
            400
        );

        // La WebView de l'app a son propre pont : le rôle d'une app, quelle
        // que soit l'URL que sa page demande.
        let app = b.app_bridge("org.hubio.hello").unwrap();
        assert_eq!(app.window_identity().1, "org.hubio.hello");
        assert_eq!(
            app.handle("hubio://app/org.hubio.hello/index.html").status,
            200
        );
        assert_eq!(app.handle("hubio://core/ping").status, 403);
        assert_eq!(
            app.handle("hubio://shell/launch?id=org.hubio.docs").status,
            403
        );
        assert_eq!(
            app.handle("hubio://shell/viewport?x=0&y=0&w=9&h=9").status,
            403
        );
        assert_eq!(app.handle("hubio://ui/").status, 403);
        assert_eq!(
            app.handle("hubio://app/org.hubio.docs/index.html").status,
            403
        );
        assert!(
            app.app_bridge("org.hubio.docs").is_err(),
            "une app n'ouvre pas d'app"
        );
        assert!(b.app_bridge("org.hubio.file-sorter").is_err());

        assert_eq!(b.handle("hubio://shell/close?id=1").status, 200);
        assert_eq!(b.handle("hubio://shell/close?id=1").status, 404);
    }

    #[test]
    fn apps_share_the_home_link_but_call_in_their_own_name() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let home = tempfile::tempdir().unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(repo.join("components")).unwrap();
        core.set_home(home.path()).unwrap();
        let home_shell = Bridge::new(
            CoreLink::InProcess(Box::new(core)),
            "ui",
            repo.join("components"),
        );
        let docs = home_shell.app_bridge("org.hubio.docs").unwrap();
        let hello = home_shell.app_bridge("org.hubio.hello").unwrap();
        // {"path":"~/Documents/Docs/a.md","content":"# A"}
        let write =
            "%7B%22path%22%3A%22~%2FDocuments%2FDocs%2Fa.md%22%2C%22content%22%3A%22%23%20A%22%7D";
        let r = docs.handle(&format!("hubio://api/fs_write?params={write}"));
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        // Hello Hubio n'a pas le droit d'écrire dans les docs.
        let r = hello.handle(&format!("hubio://api/fs_write?params={write}"));
        assert_eq!(r.status, 422, "{}", String::from_utf8_lossy(&r.body));
        // L'audit nomme l'app qui a écrit.
        let audit =
            json(&home_shell.handle("hubio://core/audit_tail?params=%7B%22limit%22%3A50%7D"));
        assert!(audit.to_string().contains("org.hubio.docs"), "{audit}");
    }

    /// Une app ouverte comme vue d'un hub : le hub vient de l'accueil, la
    /// page ne voit que les docs du hub et déclare la boîte de son contenu.
    #[test]
    fn an_app_opened_in_a_hub_only_sees_the_hub() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("Documents/Docs")).unwrap();
        std::fs::write(home.path().join("Documents/Docs/L.md"), "# L").unwrap();
        std::fs::write(home.path().join("Documents/Docs/C.md"), "# C").unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(repo.join("components")).unwrap();
        core.set_home(home.path()).unwrap();
        let home_shell = Bridge::new(
            CoreLink::InProcess(Box::new(core)),
            "ui",
            repo.join("components"),
        );
        let ok = |r: BridgeResponse| {
            assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
            json(&r)
        };
        ok(home_shell.handle("hubio://core/create_hub?params=%7B%22name%22%3A%22Lisbonne%22%7D"));
        // {"id":"lisbonne","member":{"kind":"doc","target":"~/Documents/Docs/L.md"}}
        ok(home_shell.handle("hubio://core/add_to_hub?params=%7B%22id%22%3A%22lisbonne%22%2C%22member%22%3A%7B%22kind%22%3A%22doc%22%2C%22target%22%3A%22~%2FDocuments%2FDocs%2FL.md%22%7D%7D"));
        // Ouvrir Docs dans le hub : une vue à part, avec le hub dans l'adresse.
        let standalone = ok(home_shell.handle("hubio://shell/launch?id=org.hubio.docs"))["result"]
            ["view"]
            .clone();
        let in_hub =
            ok(home_shell.handle("hubio://shell/launch?id=org.hubio.docs&hub=lisbonne"))["result"]
                ["view"]
                .clone();
        assert_ne!(standalone, in_hub);
        let views = home_shell.views().unwrap();
        let doc_view = views
            .list()
            .into_iter()
            .find(|v| json!(v.id) == in_hub)
            .unwrap();
        assert_eq!(doc_view.hub.as_deref(), Some("lisbonne"));
        assert!(
            doc_view.url.ends_with("index.html?hub=lisbonne"),
            "{}",
            doc_view.url
        );
        let doc = ok(home_shell.handle(
            "hubio://shell/launch?id=org.hubio.docs&hub=lisbonne&open=~%2FDocuments%2FDocs%2FL.md",
        ));
        let opened_doc = views
            .list()
            .into_iter()
            .find(|v| json!(v.id) == doc["result"]["view"])
            .unwrap();
        assert_eq!(opened_doc.open.as_deref(), Some("~/Documents/Docs/L.md"));
        // Un repère de widget (item) : dans l'adresse, seule ou dans un hub.
        let r = ok(home_shell.handle("hubio://shell/launch?id=org.hubio.docs&item=task%2F42"));
        let v = views
            .list()
            .into_iter()
            .find(|v| json!(v.id) == r["result"]["view"])
            .unwrap();
        assert!(v.url.ends_with("index.html?item=task/42"), "{}", v.url);
        let r = ok(home_shell.handle("hubio://shell/launch?id=org.hubio.docs&hub=lisbonne&item=x"));
        let v = views
            .list()
            .into_iter()
            .find(|v| json!(v.id) == r["result"]["view"])
            .unwrap();
        assert!(v.url.ends_with("?hub=lisbonne&item=x"), "{}", v.url);
        // Une app sans table [hub] ne s'ouvre pas dans un hub ; open va avec hub.
        assert_eq!(
            home_shell
                .handle("hubio://shell/launch?id=org.hubio.hello&hub=lisbonne")
                .status,
            422
        );
        assert_eq!(
            home_shell
                .handle("hubio://shell/launch?id=org.hubio.docs&open=x")
                .status,
            422
        );
        assert!(
            home_shell
                .app_view_bridge("org.hubio.hello", Some("lisbonne"), None)
                .is_err()
        );
        assert!(
            home_shell
                .app_view_bridge("org.hubio.docs", Some("../x"), None)
                .is_err()
        );

        let docs = home_shell
            .app_view_bridge("org.hubio.docs", Some("lisbonne"), doc_view.id.into())
            .unwrap();
        let hub = ok(docs.handle("hubio://system/hub"))["result"].clone();
        assert_eq!(hub["name"], "Lisbonne");
        assert_eq!(hub["members"][0]["target"], "~/Documents/Docs/L.md");
        let read = |b: &Bridge, f: &str| {
            b.handle(&format!(
                "hubio://api/fs_read?params=%7B%22path%22%3A%22~%2FDocuments%2FDocs%2F{f}%22%7D"
            ))
            .status
        };
        assert_eq!(read(&docs, "L.md"), 200);
        assert_eq!(read(&docs, "C.md"), 422);
        // Seule, Docs voit toutes ses docs, et pas de hub.
        let global_bridge = home_shell.app_bridge("org.hubio.docs").unwrap();
        assert_eq!(read(&global_bridge, "C.md"), 200);
        assert!(ok(global_bridge.handle("hubio://system/hub"))["result"].is_null());
        // La boîte du contenu arrive dans la liste des fenêtres de l'accueil.
        ok(docs.handle("hubio://system/content-box?x=304&width=720"));
        assert_eq!(
            docs.handle("hubio://system/content-box?x=-1&width=2")
                .status,
            400
        );
        // What it has open, cleaned: the breadcrumb of the home page shows it.
        ok(docs.handle("hubio://system/trail?now=%7B%22open%22%3A%22a%22%2C%22title%22%3A%22A%5CnB%22%2C%22items%22%3A%5B%7B%22id%22%3A%22a%22%2C%22title%22%3A%22A%22%2C%22x%22%3A1%7D%5D%7D"));
        assert_eq!(docs.handle("hubio://system/trail?now=%7B%7D").status, 400);
        let windows = ok(home_shell.handle("hubio://shell/windows"));
        assert!(windows["windows"].as_array().unwrap().iter().any(|w| w["trail"]
            == json!({"open": "a", "title": "A B", "items": [{"id": "a", "title": "A"}], "add": null})));
        let w = windows["windows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["id"] == json!(doc_view.id))
            .unwrap()
            .clone();
        assert_eq!(w["content"]["width"], 720.0);
        assert_eq!(w["hub"], "lisbonne");
    }

    #[test]
    fn calls_the_core() {
        let (b, _ui) = bridge();
        let r = b.handle("hubio://core/ping");
        assert_eq!(r.status, 200);
        assert_eq!(json(&r)["result"]["pong"], true);

        let params = "%7B%22description%22%3A%22Ranger%22%2C%22budget%22%3A3%7D";
        let r = b.handle(&format!("hubio://core/create_task?params={params}"));
        assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
        assert_eq!(json(&r)["result"]["budget"], 3);
        assert_eq!(
            b.handle("hubio://core/cancel_task?params=%7B%22task%22%3A99%7D")
                .status,
            422
        );
    }

    #[test]
    fn ui_cannot_impersonate_an_agent() {
        let (b, _ui) = bridge();
        assert_eq!(
            b.handle("hubio://core/request_capability?params=%7B%7D")
                .status,
            403
        );
        assert_eq!(b.handle("hubio://core/report").status, 403);
        // Ni les outils ni les modèles : seuls les agents passent par là.
        assert_eq!(b.handle("hubio://core/call_tool").status, 403);
        assert_eq!(b.handle("hubio://core/invoke_model").status, 403);
    }

    #[test]
    fn serves_files_without_escaping_the_root() {
        let (b, _ui) = bridge();
        let r = b.handle("hubio://ui/");
        assert_eq!(
            (r.status, r.content_type),
            (200, "text/html; charset=utf-8")
        );
        assert_eq!(
            b.handle("hubio://app/org.hubio.hello/index.html").status,
            200
        );
        assert_eq!(b.handle("hubio://ui/../Cargo.toml").status, 403);
        assert_eq!(b.handle("hubio://ui/%2e%2e/Cargo.toml").status, 403);
        assert_eq!(b.handle("hubio://app/../x").status, 400);
        assert_eq!(b.handle("hubio://nope/").status, 404);
        // Route de l'application monopage : repli sur index.html ; fichier manquant : 404.
        assert_eq!(b.handle("hubio://ui/taches/3").status, 200);
        assert_eq!(b.handle("hubio://ui/_app/manquant.js").status, 404);
    }
}
