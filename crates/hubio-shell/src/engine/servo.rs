//! Moteur Servo (crate `servo` 0.9).
//!
//! Une seule instance de Servo pour tout le shell : l'accueil et chaque app
//! ouverte sont des WebViews de la même instance, dessinées dans la même
//! fenêtre. Chaque WebView a son propre délégué, qui porte son propre pont :
//! le rôle d'une page (accueil ou app `<id>`) est attaché à sa WebView, et
//! c'est ce pont qui dit au cœur de quelle app vient un appel.
//!
//! En mode multiprocessus (par défaut ; `HUBIO_SERVO_SINGLE_PROCESS=1` pour
//! l'éviter), Servo lance un processus de contenu par WebView : le JavaScript
//! d'une app ne tourne pas dans le processus du shell, et le plantage d'une
//! app n'emporte pas les autres.
//!
//! Chaque WebView peint dans son propre tampon (`OffscreenRenderingContext`),
//! que le moteur recopie dans la fenêtre : l'accueil en plein écran, puis
//! l'app du premier plan dans la zone que l'accueil lui réserve
//! (`hubio://shell/viewport`), entre sa barre système et son basculeur.
//!
//! Une app qui sait flotter (table `[pip]`) a son propre tampon : elle peut
//! être dessinée en même temps que l'app du premier plan, dans une petite
//! fenêtre aux coins arrondis par-dessus le reste (voir [`super::floating`]).
//!
//! Une visite (une page Web ouverte par-dessus le reste, voir
//! [`crate::session::Visit`]) est dessinée de la même façon, au-dessus de
//! tout, le reste de l'écran assombri derrière elle. Son bandeau (chez qui
//! l'on est) est dessiné par l'accueil, jamais par la page.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use euclid::Scale;
use http::header::{
    ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HeaderValue,
};
use http::{HeaderMap, StatusCode};
use hubio_protocol::shortcuts::{Combo, ShortcutAction};
use servo::{
    ClipboardAction, ClipboardDelegate, Code, DevicePoint, EventLoopWaker, InputEvent,
    JavaScriptEvaluationError, Key, KeyState, KeyboardEvent, Location, Modifiers, MouseButton,
    MouseButtonAction, MouseButtonEvent, MouseLeftViewportEvent, MouseMoveEvent, NamedKey,
    NavigationRequest, OffscreenRenderingContext, Opts, RenderingContext, Servo, ServoBuilder,
    StorageType, StringRequest, Theme, UserContentManager, UserScript, WebResourceLoad,
    WebResourceResponse, WebView, WebViewBuilder, WebViewDelegate, WheelDelta, WheelEvent,
    WheelMode, WindowRenderingContext,
};
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey as WinitNamedKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::platform::wayland::WindowAttributesExtWayland as WaylandAttributes;
use winit::platform::x11::EventLoopBuilderExtX11;
use winit::platform::x11::WindowAttributesExtX11 as X11Attributes;
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{CursorIcon, Window, WindowId};

use super::UiEngine;
use super::asks::{Asks, Then};
use super::floating::{self as pip, FloatPainter, Floating, GlRect, KeptRegion};
use super::probe::Probe;
use crate::bridge::Bridge;
use crate::session::{
    FieldPopup, FloatFrame, ViewCommand, Views, Visit, VisitNav, WebPage, sites_not_kept,
    sites_to_forget,
};
use crate::sites::Zoom;

pub struct ServoEngine;

impl UiEngine for ServoEngine {
    fn name(&self) -> &'static str {
        "servo"
    }

    fn run(self: Box<Self>, start_url: &str, bridge: Arc<Bridge>) -> anyhow::Result<()> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let mut builder = EventLoop::with_user_event();
        if prefer_x11() {
            // Sous WSLg, le compositeur Wayland coupe la fenêtre de Servo
            // (« Broken pipe ») ; XWayland marche. HUBIO_WAYLAND=1 pour forcer Wayland.
            builder.with_x11();
        }
        let event_loop = builder.build()?;
        let mut app = App::Initial {
            waker: Waker(event_loop.create_proxy()),
            start_url: Url::parse(start_url)?,
            bridge,
        };
        event_loop.run_app(&mut app)?;
        match app {
            App::Failed(reason) => Err(anyhow::anyhow!("{reason}{}", graphics_hint())),
            _ => Ok(()),
        }
    }
}

fn is_wsl() -> bool {
    std::fs::read_to_string("/proc/version")
        .map(|v| v.to_lowercase().contains("microsoft"))
        .unwrap_or(false)
}

fn prefer_x11() -> bool {
    is_wsl() && std::env::var_os("HUBIO_WAYLAND").is_none() && std::env::var_os("DISPLAY").is_some()
}

/// Conseil affiché quand l'affichage n'a pas pu démarrer.
fn graphics_hint() -> &'static str {
    if is_wsl() {
        "\nUnder WSL, Mesa often picks a driver that does not work. Run again with \
         LIBGL_ALWAYS_SOFTWARE=1 (software rendering) or GALLIUM_DRIVER=d3d12 (Windows GPU)."
    } else {
        "\nCheck that a display server is running (Wayland or X11) and that Mesa/EGL is installed. \
         LIBGL_ALWAYS_SOFTWARE=1 forces software rendering."
    }
}

/// L'échelle automatique de l'interface : combien de pixels de l'écran pour
/// un pixel CSS, quand Settings › Interface › Size est sur Auto (une taille
/// choisie là passe avant). Dans l'ordre : `HUBIO_SCALE` (ex. `2`, `1.5`) s'il est donné ;
/// l'échelle que le système annonce pour l'écran, si elle dépasse 1 ; sinon,
/// pour un grand écran qui annonce 1 (WSLg, X11 sans Xft.dpi), une échelle
/// devinée qui lui laisse environ 1600 pixels CSS de large, comme Windows
/// sur le même écran.
fn choose_scale(window: &Window) -> f32 {
    let (scale, from) = pick_scale(
        std::env::var("HUBIO_SCALE").ok().as_deref(),
        window.scale_factor(),
        window
            .current_monitor()
            .map(|m| m.size().width)
            .unwrap_or_else(|| window.inner_size().width),
    );
    eprintln!(
        "hubio-shell: automatic UI scale {scale} ({from}; Settings › Interface › Size or HUBIO_SCALE=<n> to change it)"
    );
    scale
}

fn pick_scale(forced: Option<&str>, system: f64, screen_width: u32) -> (f32, &'static str) {
    const MIN: f32 = 0.5;
    const MAX: f32 = 4.0;
    if let Some(s) = forced.and_then(|s| s.trim().parse::<f32>().ok())
        && s.is_finite()
        && s > 0.0
    {
        return (s.clamp(MIN, MAX), "HUBIO_SCALE");
    }
    if system.is_finite() && system > 1.0 {
        return ((system as f32).clamp(MIN, MAX), "from the display");
    }
    if screen_width >= 2400 {
        // Au quart près : 3840 → 2,5 ; 2560 → 1,5 ; 2880 → 1,75.
        let guess = (screen_width as f32 / 1600.0 * 4.0).round() / 4.0;
        return (guess.clamp(1.0, MAX), "guessed from the screen width");
    }
    (1.0, "default")
}

/// The page of a widget draft (ui/src/routes/draft): the three sizes, one
/// under the other.
const DRAFT_WIDTH: u32 = 792;
const DRAFT_HEIGHT: u32 = 852;

/// A picture as a PNG in base64.
fn draft_png(shot: &servo::RgbaImage) -> anyhow::Result<String> {
    use base64::Engine as _;
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, shot.width(), shot.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(shot.as_raw())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(&bytes))
}

/// Une page affichée : sa WebView et le tampon où elle peint.
struct View {
    webview: WebView,
    context: Rc<OffscreenRenderingContext>,
    /// A page of the Web: a visit, a page of a Web tab, a Web app.
    web: bool,
}

/// Un rectangle de la fenêtre, en pixels physiques, origine en haut à gauche.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl Area {
    fn contains(&self, p: DevicePoint) -> bool {
        p.x >= self.x as f32
            && p.y >= self.y as f32
            && p.x < (self.x + self.width as i32) as f32
            && p.y < (self.y + self.height as i32) as f32
    }

    fn size(&self) -> PhysicalSize<u32> {
        PhysicalSize::new(self.width.max(1), self.height.max(1))
    }

    /// Un rectangle de l'accueil (pixels CSS) en pixels de la fenêtre, à
    /// l'échelle `scale` (pixels physiques par pixel CSS).
    fn from_css(scale: f64, x: f64, y: f64, width: f64, height: f64) -> Self {
        Area {
            x: (x * scale).round() as i32,
            y: (y * scale).round() as i32,
            width: (width * scale).round().max(1.0) as u32,
            height: (height * scale).round().max(1.0) as u32,
        }
    }

    /// Le même rectangle en coordonnées OpenGL (origine en bas à gauche).
    fn gl(&self, window_height: u32) -> GlRect {
        GlRect {
            x: self.x,
            y: window_height as i32 - self.y - self.height as i32,
            width: self.width as i32,
            height: self.height as i32,
        }
    }
}

/// Where the home page is over everything (`Popup`), in the window's pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PopupArea {
    at: Area,
    beside: Option<Area>,
    dim: f32,
    radius: f32,
}

/// Une app qui flotte, en pixels de la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq)]
struct FloatArea {
    id: u64,
    frame: Area,
    content: Area,
    /// Pixels physiques par pixel CSS.
    scale: f32,
}

impl FloatArea {
    fn new(id: u64, f: FloatFrame, scale: f32) -> Self {
        let c = f.content();
        let s = scale as f64;
        Self {
            id,
            frame: Area::from_css(s, f.x, f.y, f.width, f.height),
            content: Area::from_css(s, c.x, c.y, c.width, c.height),
            scale,
        }
    }

    /// Le coin où l'on attrape pour redimensionner : à l'accueil.
    fn in_grip(&self, p: DevicePoint) -> bool {
        let grip = FloatFrame::GRIP as f32 * self.scale;
        p.x >= (self.frame.x + self.frame.width as i32) as f32 - grip
            && p.y >= (self.frame.y + self.frame.height as i32) as f32 - grip
    }
}

/// Où va la souris : l'accueil, ou l'app du premier plan.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    Home,
    App(u64),
}

// L'ordre des champs est l'ordre de destruction : les WebViews et le tampon
// des apps, puis Servo (qui s'arrête proprement dans son Drop), puis le
// contexte de rendu, puis la fenêtre.
/// Ce que Servo ne dessine pas seul dans un formulaire, fait dans la page : la
/// liste d'un `<select>` (qu'il laisse à l'embarqueur, et le shell n'a pas de
/// boîte à outils native) et le curseur d'un champ vide.
const CONTROLS_SCRIPT: &str = include_str!("../../../../ui/theme/controls.js");
/// Ctrl+Z in text fields, which Servo leaves out.
const UNDO_SCRIPT: &str = include_str!("../../../../ui/theme/undo.js");
/// Dans une app Hubio (`hubio://app/<id>/`), pas de stockage du moteur :
/// toutes les apps y partageraient la même origine, et rien ne serait
/// sauvegardé ni effaçable. L'app garde ses données par le cœur
/// (`hubio.storage`, `hubio.db` ; docs/stockage.md).
const NO_ENGINE_STORAGE_SCRIPT: &str = r#"(() => {
  // L'app, ou un cadre qu'elle crée (about:blank, srcdoc) et qui partage son
  // origine.
  const inApp = (w) => {
    try {
      return w.location.protocol === "hubio:" && w.location.host === "app";
    } catch (e) {
      return false;
    }
  };
  let w = window;
  let found = inApp(w);
  while (!found && w.parent && w.parent !== w) {
    w = w.parent;
    found = inApp(w);
  }
  if (!found) return;
  for (const name of ["localStorage", "sessionStorage", "indexedDB"]) {
    try {
      Object.defineProperty(window, name, {
        configurable: false,
        get() {
          throw new DOMException(`${name} is off in Hubio apps: use storage or db from hubio://sdk/hubio.js`, "SecurityError");
        },
      });
    } catch (e) {}
  }
})();"#;
/// The engine's error pages in Hubio's words and look, in every Web page.
const WEB_ERROR_SCRIPT: &str = include_str!("../../../../ui/theme/web-error.js");
const CONTROLS_STYLE: &str = include_str!("../../../../ui/theme/controls.css");

/// The corners of what the home page draws over everything (`.page-ask` in
/// PageAsks.svelte), CSS pixels.
const POPUP_RADIUS: f32 = 12.0;

/// The theme of Hubio, as the pages ask for it (`prefers-color-scheme`).
fn theme() -> Theme {
    if crate::appearance::is_light() {
        Theme::Light
    } else {
        Theme::Dark
    }
}

struct State {
    home: RefCell<Option<View>>,
    apps: RefCell<Vec<(u64, View)>>,
    /// The page that draws a widget draft out of sight, and its draft.
    draft: RefCell<Option<(String, View)>>,
    servo: Servo,
    /// Le script injecté dans chaque page (accueil et apps) : les contrôles
    /// que Servo délègue à l'embarqueur, dessinés dans la page.
    user_content: Rc<UserContentManager>,
    /// Celui des apps Web : vide. Un site tiers ne reçoit ni les scripts ni
    /// les styles de Hubio.
    web_content: Rc<UserContentManager>,
    rendering_context: Rc<WindowRenderingContext>,
    window: Rc<Window>,
    bridge: Arc<Bridge>,
    /// Les apps ouvertes (seulement pour l'accueil, pas pour `--app`).
    views: Option<Arc<Views>>,
    /// L'app affichée au dernier tour, pour montrer et cacher les WebViews.
    shown: Cell<Option<u64>>,
    /// Les apps qui flottent, de la plus basse à la plus haute.
    floating: RefCell<Vec<FloatArea>>,
    /// The app beside what the home page shows, and its place.
    beside: Cell<Option<(u64, Area)>>,
    /// The last click, menus apart, was in it: once what opened over the
    /// rest closes, it has the keyboard again.
    worked_beside: Cell<bool>,
    /// La visite montrée au dernier tour : sa vue (rangée avec celles des
    /// apps) et sa feuille.
    visit: Cell<Option<FloatArea>>,
    /// What the pages ask the person, until they answer.
    asks: Rc<Asks>,
    /// Questions of pages that are not on screen yet.
    held: RefCell<Vec<ViewCommand>>,
    /// The part of the window where the home page is over everything, and
    /// how much the rest darkens.
    popup: Cell<Option<PopupArea>>,
    /// The bar that finds words in a page, drawn by the home page over it.
    find_bar: Cell<Option<Area>>,
    /// What is left of a turn of the wheel with Ctrl held, that zooms.
    wheel: Cell<f64>,
    /// The last round of checks of the pages.
    alive: Rc<RefCell<Probe>>,
    /// Les WebViews d'apps montrées au dernier tour (premier plan,
    /// flottantes et visite).
    visible: RefCell<Vec<u64>>,
    /// Le peintre des apps qui flottent, créé à la première ; `Err` s'il n'a
    /// pas pu l'être (elles sont alors dessinées sans coins arrondis).
    painter: RefCell<Option<Result<FloatPainter, ()>>>,
    /// La zone des apps appliquée au dernier tour.
    area: Cell<Option<Area>>,
    /// Pixels physiques par pixel CSS, pour toutes les pages (voir
    /// `choose_scale`).
    scale: Cell<f32>,
    /// L'échelle automatique de l'écran (`choose_scale`).
    auto_scale: Cell<f32>,
    cursor: Cell<DevicePoint>,
    /// La cible d'un clic en cours : elle reçoit tout jusqu'au relâchement.
    grab: Cell<Option<Target>>,
    /// La page du dernier clic, et l'app alors au premier plan : le clavier
    /// y va tant que la même app reste devant. Un clic sur l'accueil hors de
    /// la zone des apps (la barre d'intention d'un hub) lui rend le clavier
    /// sans cacher l'app.
    clicked: Cell<Option<(Target, Option<u64>)>>,
    /// A picture of the screen is wanted, at the next frame.
    capturing: Cell<bool>,
    /// The page under the pointer at its last move.
    /// Shared with the views, which tell the cursor they want.
    hovered: Rc<Cell<Target>>,
    modifiers: Cell<ModifiersState>,
    /// Les touches de raccourci appuyées, dont on retient aussi le relâchement.
    suppressed: RefCell<Vec<winit::keyboard::PhysicalKey>>,
    /// Super appuyé seul jusqu'ici : relâché sans autre touche, il ouvre
    /// « Go anywhere » (le menu du logo de Hubio).
    super_alone: Cell<bool>,
    /// Quand Super a été appuyé : un appui long n'est pas « Super seul ».
    super_since: Cell<Option<std::time::Instant>>,
    /// The overlay drawn at the last turn (see `overlay_area`).
    overlay: Cell<Option<Area>>,
    /// The popup drawn at the last turn (see `field_popup_area`).
    field_popup: Cell<Option<Area>>,
    /// Where the overlay's pixels are kept while the app is drawn.
    kept: RefCell<Option<KeptRegion>>,
}

/// Le délégué d'une WebView : son pont (donc son rôle) et de quoi réveiller
/// la boucle.
struct ViewDelegate {
    bridge: Arc<Bridge>,
    /// The page under the pointer: only that one chooses the cursor.
    hovered: Rc<Cell<Target>>,
    /// Pour redessiner à chaque nouvelle image (faible : la fenêtre doit
    /// disparaître après Servo).
    window: std::rc::Weak<Window>,
    /// La vue de l'app (`None` pour l'accueil).
    view: Option<u64>,
    views: Option<Arc<Views>>,
    /// Cette vue est la visite : le shell suit sa page pour le bandeau.
    visit: bool,
    /// This view is a Web page of a hub's Web tab: the shell follows it
    /// for the sidebar.
    page: bool,
    asks: Rc<Asks>,
    /// The page of this widget draft, out of sight.
    draft: Option<String>,
}

impl State {
    fn new_view(
        &self,
        url: Url,
        context: Rc<OffscreenRenderingContext>,
        delegate: ViewDelegate,
    ) -> View {
        let content = if delegate.bridge.is_web() {
            &self.web_content
        } else {
            &self.user_content
        };
        let view = delegate.view;
        let web = delegate.bridge.is_web();
        let clipboard = Clipboard {
            views: self.views.clone(),
        };
        let webview = WebViewBuilder::new(&self.servo, context.clone())
            .clipboard_delegate(Rc::new(clipboard))
            .hidpi_scale_factor(Scale::new(self.scale.get()))
            .url(url)
            .user_content_manager(content.clone())
            .delegate(Rc::new(delegate))
            .build();
        webview.notify_theme_change(theme());
        if let (Some(id), Some(views)) = (view, &self.views) {
            views.downloads.page(format!("{:?}", webview.id()), id);
            views.downloads.touch(id);
        }
        View {
            webview,
            context,
            web,
        }
    }

    /// La zone des apps : celle que l'accueil a déclarée, bornée à la
    /// fenêtre ; toute la fenêtre à défaut.
    fn app_area(&self) -> Area {
        let size = self.window.inner_size();
        let full = Area {
            x: 0,
            y: 0,
            width: size.width,
            height: size.height,
        };
        let Some(v) = self.views.as_ref().and_then(|v| v.viewport()) else {
            return full;
        };
        let v = Area::from_css(self.scale.get() as f64, v.x, v.y, v.width, v.height);
        let x = (v.x as i64).clamp(0, size.width as i64 - 1) as i32;
        let y = (v.y as i64).clamp(0, size.height as i64 - 1) as i32;
        let width = (v.width as i64).clamp(1, size.width as i64 - x as i64) as u32;
        let height = (v.height as i64).clamp(1, size.height as i64 - y as i64) as u32;
        Area {
            x,
            y,
            width,
            height,
        }
    }

    /// Where the home page is drawn over the app in front, in window pixels.
    fn overlay_area(&self) -> Option<Area> {
        let views = self.views.as_ref()?;
        // Only over a Web page: a strip left by a Web tab that is gone (a
        // reloaded home page) never covers an app.
        let shown = self.shown.get()?;
        if !views
            .list()
            .iter()
            .any(|v| v.id == shown && v.web.is_some())
        {
            return None;
        }
        let v = views.overlay()?;
        Some(Area::from_css(
            self.scale.get() as f64,
            v.x,
            v.y,
            v.width,
            v.height,
        ))
    }

    /// Where a view is drawn, in window pixels (0: the home page).
    fn place_of(&self, view: u64) -> Area {
        if view == 0 {
            let size = self.window.inner_size();
            return Area {
                x: 0,
                y: 0,
                width: size.width,
                height: size.height,
            };
        }
        self.visit
            .get()
            .filter(|v| v.id == view)
            .map(|v| v.content)
            .or_else(|| {
                self.beside
                    .get()
                    .filter(|(id, _)| *id == view)
                    .map(|(_, area)| area)
            })
            .or_else(|| {
                self.floating
                    .borrow()
                    .iter()
                    .find(|f| f.id == view)
                    .map(|f| f.content)
            })
            .unwrap_or_else(|| self.area.get().unwrap_or_else(|| self.app_area()))
    }

    /// A picture of the screen is taken at the next frame.
    fn capture(&self) {
        // Asked again while the user chooses: not a picture of the choice.
        if let Some(id) = self.views.as_ref().and_then(|v| v.captures.held()) {
            return self.show_capture(id);
        }
        self.capturing.set(true);
        self.window.request_redraw();
    }

    /// The frame just drawn, before it goes to the screen.
    fn take_capture(&self, size: PhysicalSize<u32>) {
        let whole =
            euclid::Box2D::from_size(euclid::Size2D::new(size.width as i32, size.height as i32));
        let (Some(views), Some(picture)) =
            (&self.views, self.rendering_context.read_to_image(whole))
        else {
            return eprintln!("hubio-shell: the screen could not be captured");
        };
        self.show_capture(views.captures.keep(picture));
    }

    fn show_capture(&self, id: u64) {
        let Some(views) = &self.views else { return };
        views.command(ViewCommand::TellHome {
            function: "__hubioCapture",
            value: serde_json::json!({ "id": id }),
            keyboard: true,
        });
    }

    /// Calls a function the home page set, with this value.
    fn tell_home(&self, function: &str, value: &serde_json::Value) {
        if let Some(home) = self.home.borrow().as_ref() {
            home.webview.evaluate_javascript(
                format!("window.{function} && window.{function}({value})"),
                |_| {},
            );
        }
    }

    /// What was chosen in the breadcrumb, for the app of this view.
    fn trail(&self, id: u64, pick: Option<String>, add: bool) {
        let apps = self.apps.borrow();
        if let Some((_, view)) = apps.iter().find(|(i, v)| *i == id && !v.web) {
            let choice = serde_json::json!({ "id": pick, "add": add });
            view.webview.evaluate_javascript(
                format!("window.__hubioTrail && window.__hubioTrail({choice})"),
                |_| {},
            );
        }
    }

    /// Back, forward or reload in a page.
    fn nav(&self, id: u64, nav: VisitNav) {
        self.close_field_popup();
        let apps = self.apps.borrow();
        let Some((_, view)) = apps.iter().find(|(i, _)| *i == id) else {
            return;
        };
        match nav {
            VisitNav::Back if view.webview.can_go_back() => {
                view.webview.go_back(1);
            }
            VisitNav::Forward if view.webview.can_go_forward() => {
                view.webview.go_forward(1);
            }
            VisitNav::Reload => view.webview.reload(),
            _ => {}
        }
    }

    /// The page of the Web in front, if there is one: the visit, or the page
    /// or the Web app shown.
    fn web_in_front(&self) -> Option<u64> {
        let id = self
            .visit
            .get()
            .map(|v| v.id)
            .or_else(|| self.beside_in_use())
            .or(self.shown.get())?;
        let apps = self.apps.borrow();
        apps.iter().any(|(i, v)| *i == id && v.web).then_some(id)
    }

    /// This view is gone: the keyboard does not wait for it.
    fn left(&self, id: u64) {
        if self
            .clicked
            .get()
            .is_some_and(|(t, _)| t == Target::App(id))
        {
            self.clicked.set(None);
        }
    }

    /// The app beside, if the last click was in it: it has the keyboard, and
    /// what is asked of « the app in front ».
    fn beside_in_use(&self) -> Option<u64> {
        let (id, _) = self.beside.get()?;
        let (target, then) = self.clicked.get()?;
        (target == Target::App(id) && then == self.shown.get()).then_some(id)
    }

    /// Where a view is, in the home page's pixels.
    fn place_on_screen(&self, id: u64) -> serde_json::Value {
        let (a, scale) = (self.place_of(id), f64::from(self.scale.get()));
        serde_json::json!({
            "x": f64::from(a.x) / scale, "y": f64::from(a.y) / scale,
            "width": f64::from(a.width) / scale, "height": f64::from(a.height) / scale,
        })
    }

    /// Looks for words in a page, and tells the home page what it found.
    fn find(&self, id: u64, words: &str, go: &str) {
        let Some(views) = self.views.clone() else {
            return;
        };
        let apps = self.apps.borrow();
        let Some((_, view)) = apps.iter().find(|(i, v)| *i == id && v.web) else {
            return;
        };
        let (words, step) = (serde_json::json!(words), serde_json::json!(go));
        let script = format!("({FIND_SCRIPT})({words}, {step})");
        let closing = go == "close";
        let place = self.place_on_screen(id);
        view.webview.evaluate_javascript(script, move |answer| {
            if closing {
                return;
            }
            // The page's own world: only two numbers are taken from it.
            let found = match &answer {
                Ok(servo::JSValue::String(s)) => serde_json::from_str(s).ok(),
                other => {
                    eprintln!("hubio-shell: words not looked for in a page: {other:?}");
                    None
                }
            }
            .unwrap_or(serde_json::Value::Null);
            let number = |k: &str| found[k].as_i64().unwrap_or(-1);
            // Not from here: the engine is still giving this answer.
            views.command(ViewCommand::TellHome {
                function: "__hubioFound",
                value: serde_json::json!({
                    "view": id, "count": number("count"), "at": number("at"), "place": place,
                }),
                keyboard: false,
            });
        });
    }

    /// Only the article of a page, or the page again.
    fn reader(&self, id: u64) {
        let Some(views) = self.views.clone() else {
            return;
        };
        let apps = self.apps.borrow();
        let Some((_, view)) = apps.iter().find(|(i, v)| *i == id && v.web) else {
            return;
        };
        let script = format!("({READER_SCRIPT})('turn')");
        view.webview.evaluate_javascript(script, move |answer| {
            // The page's own world: only what is checked is taken from it.
            let told = match &answer {
                Ok(servo::JSValue::String(s)) => serde_json::from_str(s).ok(),
                other => {
                    eprintln!("hubio-shell: no reading mode in a page: {other:?}");
                    None
                }
            }
            .unwrap_or(serde_json::Value::Null);
            views.command(ViewCommand::TellHome {
                function: "__hubioReader",
                value: serde_json::json!({
                    "view": id,
                    "on": told["on"] == true,
                    "none": told["none"] == true || !told.is_object(),
                }),
                keyboard: false,
            });
        });
    }

    /// The home page opens the bar that finds words over this page, with the
    /// words selected in it, and has the keyboard.
    fn ask_find(&self, id: u64) {
        let Some(views) = self.views.clone() else {
            return;
        };
        let apps = self.apps.borrow();
        let Some((_, view)) = apps.iter().find(|(i, _)| *i == id) else {
            return;
        };
        let place = self.place_on_screen(id);
        view.webview.evaluate_javascript(
            "String(window.getSelection() || '').trim().slice(0, 200)",
            move |answer| {
                let words = match answer {
                    Ok(servo::JSValue::String(s)) if !s.contains('\n') => s,
                    _ => String::new(),
                };
                views.command(ViewCommand::TellHome {
                    function: "__hubioFind",
                    value: serde_json::json!({ "view": id, "words": words, "place": place }),
                    keyboard: true,
                });
            },
        );
    }

    /// Another size for the site of this page: every page of it open takes it.
    fn zoom(&self, id: u64, zoom: Zoom) {
        self.close_field_popup();
        let Some(views) = &self.views else { return };
        let apps = self.apps.borrow();
        let Some(url) = apps
            .iter()
            .find(|(i, v)| *i == id && v.web)
            .and_then(|(_, v)| v.webview.url())
        else {
            return;
        };
        let visit = self.visit.get().is_some_and(|v| v.id == id);
        if views.sites.step(url.as_str(), zoom, !visit).is_none() {
            return;
        }
        for (_, view) in apps.iter().filter(|(_, v)| v.web) {
            if let Some(url) = view.webview.url() {
                size_page(&view.webview, views.sites.zoom(url.as_str()));
            }
        }
    }

    /// Where the home page shows its popup over a Web page, in window pixels:
    /// only while that page is the one on screen (the visit first).
    fn field_popup_area(&self) -> Option<(FieldPopup, Area)> {
        let views = self.views.as_ref()?;
        let popup = views.field_popup()?;
        // Something of the home page is over everything.
        if self.popup.get().is_some() {
            return None;
        }
        let front = match self.visit.get() {
            Some(v) => v.id,
            None => self.shown.get().filter(|id| self.is_web_page(*id))?,
        };
        // Its corners need the painter; without it nothing would show.
        if front != popup.view || matches!(*self.painter.borrow(), Some(Err(()))) {
            return None;
        }
        let p = popup.place;
        let area = Area::from_css(self.scale.get() as f64, p.x, p.y, p.width, p.height);
        Some((popup, area))
    }

    /// A page of a Web tab, or the visit.
    fn is_web_page(&self, id: u64) -> bool {
        self.visit.get().is_some_and(|v| v.id == id)
            || self
                .views
                .as_ref()
                .is_some_and(|v| v.list().iter().any(|v| v.id == id && v.web.is_some()))
    }

    /// Calls a function the home page may have set on `window`.
    fn call_home(&self, name: &str, argument: &str) {
        if let Some(home) = self.home.borrow().as_ref() {
            home.webview.evaluate_javascript(
                format!("window.{name} && window.{name}({argument})"),
                |_| {},
            );
        }
    }

    /// The user went elsewhere: the popup over the field closes.
    fn close_field_popup(&self) {
        if let Some(views) = self.views.as_ref().filter(|v| v.field_popup().is_some()) {
            views.set_field_popup(None);
            self.call_home("__hubioPopupAway", "");
        }
    }

    fn focused_app(&self) -> Option<u64> {
        let id = self.views.as_ref()?.focused()?;
        self.apps
            .borrow()
            .iter()
            .any(|(i, _)| *i == id)
            .then_some(id)
    }

    /// Applique les changements demandés par l'accueil : ouvre et ferme les
    /// WebViews, montre l'app du premier plan, suit la zone des apps.
    fn sync_views(&self) {
        let Some(views) = self.views.clone() else {
            return;
        };
        let mut changed = self.apply_scale();
        for command in views.take_commands() {
            changed = true;
            match command {
                ViewCommand::Open(view) => {
                    // A Web page of a hub's Web tab: nothing of Hubio, only
                    // the https Web (the same bridge as a visit).
                    let page = view.web.is_some();
                    let bridge = match if page {
                        self.bridge.visit_bridge()
                    } else {
                        self.bridge.app_view_bridge(
                            &view.app_id,
                            view.hub.as_deref(),
                            Some(view.id),
                        )
                    } {
                        Ok(b) => Arc::new(b),
                        Err(e) => {
                            eprintln!("hubio-shell : app {} : {e}", view.app_id);
                            views.close(view.id);
                            continue;
                        }
                    };
                    let url = match Url::parse(&view.url) {
                        Ok(u) => u,
                        Err(e) => {
                            eprintln!("hubio-shell: address of {}: {e}", view.app_id);
                            views.close(view.id);
                            continue;
                        }
                    };
                    let delegate = ViewDelegate {
                        bridge,
                        hovered: Rc::clone(&self.hovered),
                        window: Rc::downgrade(&self.window),
                        view: Some(view.id),
                        views: Some(Arc::clone(&views)),
                        visit: false,
                        page,
                        asks: Rc::clone(&self.asks),
                        draft: None,
                    };
                    // A buffer of its own: two apps can be on screen side by
                    // side. It only takes room while the app is shown.
                    let context = Rc::new(
                        self.rendering_context
                            .offscreen_context(PhysicalSize::new(1, 1)),
                    );
                    let created = self.new_view(url, context, delegate);
                    created.webview.hide();
                    self.apps.borrow_mut().push((view.id, created));
                }
                ViewCommand::Close(id) => {
                    // La WebView est détruite avec sa vue ; Servo ferme son
                    // processus de contenu.
                    views.downloads.closed(id);
                    self.asks.take_back(id);
                    for ask in self.asks.closed(id) {
                        views.command(ViewCommand::PageAskGone(ask));
                    }
                    self.apps.borrow_mut().retain(|(i, _)| *i != id);
                    if self.shown.get() == Some(id) {
                        self.shown.set(None);
                    }
                    self.left(id);
                    self.visible.borrow_mut().retain(|i| *i != id);
                }
                ViewCommand::OpenVisit { id, url } => {
                    let opened = self
                        .bridge
                        .visit_bridge()
                        .map_err(|e| e.to_string())
                        .and_then(|b| Ok((b, Url::parse(&url).map_err(|e| e.to_string())?)));
                    let (bridge, url) = match opened {
                        Ok(ok) => ok,
                        Err(e) => {
                            eprintln!("hubio-shell: visit: {e}");
                            views.close_visit();
                            continue;
                        }
                    };
                    let delegate = ViewDelegate {
                        bridge: Arc::new(bridge),
                        hovered: Rc::clone(&self.hovered),
                        window: Rc::downgrade(&self.window),
                        view: Some(id),
                        views: Some(Arc::clone(&views)),
                        visit: true,
                        page: false,
                        asks: Rc::clone(&self.asks),
                        draft: None,
                    };
                    // Son propre tampon : elle est dessinée en même temps
                    // que ce qu'il y a dessous.
                    let context = Rc::new(
                        self.rendering_context
                            .offscreen_context(self.app_area().size()),
                    );
                    let created = self.new_view(url, context, delegate);
                    created.webview.hide();
                    self.apps.borrow_mut().push((id, created));
                }
                ViewCommand::LoadVisit { id, url } => {
                    views.downloads.touch(id);
                    let apps = self.apps.borrow();
                    let view = apps.iter().find(|(i, _)| *i == id).map(|(_, v)| v);
                    if let (Some(view), Ok(url)) = (view, Url::parse(&url)) {
                        view.webview.load(url);
                    }
                }
                ViewCommand::NavVisit { id, nav } => self.nav(id, nav),
                ViewCommand::CloseVisit { id } => {
                    // La WebView d'abord (son processus de contenu
                    // s'arrête), puis la boîte. Une page qui s'éteint peut
                    // encore écrire un cookie : on oublie de nouveau un
                    // instant plus tard (ForgetVisit).
                    self.apps.borrow_mut().retain(|(i, _)| *i != id);
                    self.visible.borrow_mut().retain(|i| *i != id);
                    self.left(id);
                    views.downloads.closed(id);
                    self.asks.take_back(id);
                    for ask in self.asks.closed(id) {
                        views.command(ViewCommand::PageAskGone(ask));
                    }
                    let mut seen = views.closed_seen(id);
                    // A page of a hub's Web tab: closed in the core's list
                    // too (whoever closed it: the sidebar, Ctrl+W, the page
                    // itself), and the sites it kept are forgotten with it.
                    if let Some(page) = views.take_closed_page(id) {
                        seen.extend(self.bridge.close_web_page(&page));
                    }
                    views.sites.visit_closed();
                    self.forget(&seen);
                    let later = Arc::clone(&views);
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(800));
                        later.forget_again(id);
                    });
                }
                ViewCommand::ProbeViews => {
                    // Chaque page répond « 1 » si son processus vit encore ;
                    // celles qui se taisent sont fermées dans cinq secondes.
                    let round = {
                        let asked = self.apps.borrow().iter().map(|(id, _)| *id).collect();
                        self.alive.borrow_mut().start(asked)
                    };
                    for (id, view) in self.apps.borrow().iter() {
                        let (alive, id) = (Rc::clone(&self.alive), *id);
                        view.webview.evaluate_javascript("1", move |answer| {
                            // A page between two documents answers « not
                            // ready »: its process is there.
                            if matches!(
                                answer,
                                Ok(_) | Err(JavaScriptEvaluationError::WebViewNotReady)
                            ) {
                                alive.borrow_mut().answered(round, id);
                            }
                        });
                    }
                    let later = Arc::clone(&views);
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(5));
                        later.reap_views(round);
                    });
                }
                ViewCommand::ReapViews { round } => {
                    let dead = self.alive.borrow_mut().silent(round);
                    let visit = views.current_visit().map(|v| v.id);
                    for id in dead {
                        if !self.apps.borrow().iter().any(|(i, _)| *i == id) {
                            continue; // closed since
                        }
                        if Some(id) == visit {
                            // La feuille reste, avec de quoi recharger.
                            eprintln!("hubio-shell: the visited page stopped responding");
                            self.apps.borrow_mut().retain(|(i, _)| *i != id);
                            self.visible.borrow_mut().retain(|i| *i != id);
                            views.visit_crashed(id);
                        } else {
                            eprintln!(
                                "hubio-shell: the app of view {id} stopped responding, closed"
                            );
                            views.close_dead(id);
                        }
                    }
                }
                ViewCommand::Appearance => {
                    let script = crate::appearance::script();
                    let list = views.list();
                    for (id, view) in self.apps.borrow().iter() {
                        // What `prefers-color-scheme` says, on the Web too.
                        view.webview.notify_theme_change(theme());
                        // The rest is for Hubio's apps only.
                        if list
                            .iter()
                            .any(|v| v.id == *id && v.url.starts_with("hubio://app/"))
                        {
                            view.webview.evaluate_javascript(&script, |_| {});
                        }
                    }
                }
                ViewCommand::SweepSites => self.sweep_sites(),
                ViewCommand::Find { view, words, go } => self.find(view, &words, &go),
                ViewCommand::Reader { view } => self.reader(view),
                ViewCommand::Trail { view, pick, add } => self.trail(view, pick, add),
                ViewCommand::Zoom { view, zoom } => self.zoom(view, zoom),
                ViewCommand::Capture => self.capture(),
                ViewCommand::CopyPicture(picture) => {
                    if let Some(views) = &self.views {
                        views.captures.copied(Some(picture.clone()));
                    }
                    system_clipboard(|c| {
                        c.set_image(arboard::ImageData {
                            width: picture.width() as usize,
                            height: picture.height() as usize,
                            bytes: picture.as_raw().into(),
                        })
                    });
                }
                ViewCommand::KeyboardBack => self.clicked.set(None),
                ViewCommand::TellHome {
                    function,
                    value,
                    keyboard,
                } => {
                    if keyboard {
                        self.clicked.set(Some((Target::Home, self.shown.get())));
                        if let Some(home) = self.home.borrow().as_ref() {
                            home.webview.set_focused(true);
                        }
                    }
                    self.tell_home(function, &value);
                }
                ViewCommand::LoadDraft(id) => self.load_draft(id),
                ViewCommand::ShootDraft(id) => self.shoot_draft(&id),
                ViewCommand::ReadPage { id, read } => {
                    let apps = self.apps.borrow();
                    let Some(view) = apps.iter().find(|(v, _)| *v == id).map(|(_, v)| v) else {
                        continue;
                    };
                    let later = Arc::clone(&views);
                    view.webview.evaluate_javascript(
                        crate::session::READ_PAGE_SCRIPT,
                        move |answer| {
                            let text = match &answer {
                                Ok(servo::JSValue::String(s)) => Some(s.as_str()),
                                _ => None,
                            };
                            later.page_was_read(id, read, crate::session::page_text_from(text));
                        },
                    );
                }
                ViewCommand::Copy(text) => {
                    if let Some(home) = self.home.borrow().as_ref() {
                        home.webview
                            .clipboard_delegate()
                            .set_text(home.webview.clone(), text);
                    }
                }
                ViewCommand::PageAsk { view, mut ask, at } => {
                    let id = ask["ask"].as_u64().unwrap_or(0);
                    if !self.asks.waits(id) {
                        continue;
                    }
                    // Asked by a page nobody sees (or not yet: a site may ask
                    // for a password before its page is on screen). A question
                    // waits for it to be seen; what follows a click closes.
                    if view != 0 && !self.visible.borrow().contains(&view) {
                        if matches!(ask["kind"].as_str(), Some("dialog" | "sign_in")) {
                            self.held
                                .borrow_mut()
                                .push(ViewCommand::PageAsk { view, ask, at });
                        } else {
                            self.asks.answer(id, None, |_| None);
                        }
                        continue;
                    }
                    if let Some((x, y, width, height)) = at {
                        // In CSS pixels of the home page, like all it draws.
                        let page = self.place_of(view);
                        let scale = self.scale.get() as f64;
                        ask["at"] = serde_json::json!({
                            "x": (page.x as f64 + x) / scale,
                            "y": (page.y as f64 + y) / scale,
                            "width": width / scale,
                            "height": height / scale,
                        });
                    }
                    ask["from"] = serde_json::json!(views.name_of(view));
                    self.tell_home("__hubioPageAsk", &ask);
                }
                ViewCommand::PageAskGone(id) => {
                    self.tell_home("__hubioPageAsk", &serde_json::json!({ "gone": id }));
                }
                ViewCommand::PageAnswer { ask, value } => {
                    let uploads = crate::bridge::uploads();
                    let file = |path: &str| {
                        let path = std::path::PathBuf::from(path);
                        uploads
                            .as_ref()
                            .is_ok_and(|root| {
                                let up = std::path::Component::ParentDir;
                                path.starts_with(root) && !path.components().any(|c| c == up)
                            })
                            .then_some(path)
                    };
                    // Only the files given have that shape: a list of paths.
                    let copies = value.iter().filter_map(|v| v.as_array()).flatten();
                    self.asks
                        .give(ask, copies.filter_map(|p| p.as_str()).filter_map(file));
                    match self.asks.answer(ask, value.as_ref(), file) {
                        Then::Nothing => {}
                        Then::Open { view, url } => {
                            views.open_link(view, &url, true);
                        }
                    }
                }
                ViewCommand::OpenLink { view, url } => {
                    let link = serde_json::json!({ "view": view, "url": url });
                    self.tell_home("__hubioOpenLink", &link);
                }
                ViewCommand::DropOpened => self.asks.opened.borrow_mut().clear(),
                ViewCommand::Paste => {
                    let target = views.focused().map_or(Target::Home, Target::App);
                    self.send_to(target, InputEvent::EditingAction(ClipboardAction::Paste));
                }
                ViewCommand::PageForm { id, read, script } => {
                    let apps = self.apps.borrow();
                    let Some(view) = apps.iter().find(|(v, _)| *v == id).map(|(_, v)| v) else {
                        continue;
                    };
                    let later = Arc::clone(&views);
                    let zoom = f64::from(view.webview.page_zoom());
                    view.webview.evaluate_javascript(&script, move |answer| {
                        let text = match &answer {
                            Ok(servo::JSValue::String(s)) => Some(s.as_str()),
                            _ => None,
                        };
                        later.form_answered(read, crate::form::answer_from(text, zoom));
                    });
                }
                ViewCommand::ForgetVisit { id } => {
                    self.forget(&views.closed_seen(id));
                    views.forgotten(id);
                }
            }
        }

        let area = self.app_area();
        if self.area.get() != Some(area) {
            self.area.set(Some(area));
            changed = true;
        }

        let focused = self.focused_app();
        // La visite, si l'accueil a dit où la dessiner et que sa vue existe.
        let visit = views
            .visit_frame()
            .map(|(id, f)| FloatArea::new(id, f, self.scale.get()))
            .filter(|v| self.apps.borrow().iter().any(|(i, _)| *i == v.id));
        let beside = views
            .beside()
            .filter(|(id, _)| self.apps.borrow().iter().any(|(i, _)| i == id))
            .map(|(id, v)| {
                let scale = self.scale.get() as f64;
                (id, Area::from_css(scale, v.x, v.y, v.width, v.height))
            });
        let floating: Vec<FloatArea> = views
            .floating()
            .into_iter()
            .map(|(id, f)| FloatArea::new(id, f, self.scale.get()))
            .collect();
        {
            // Chaque app qui a son tampon prend la taille de sa place : la
            // zone des apps au premier plan, son cadre si elle flotte.
            let apps = self.apps.borrow();
            let find = |id| apps.iter().find(|(i, _)| *i == id).map(|(_, v)| v);
            let mut sized: Vec<(u64, Area)> = floating.iter().map(|f| (f.id, f.content)).collect();
            sized.extend(focused.map(|id| (id, area)));
            sized.extend(beside);
            sized.extend(visit.map(|v| (v.id, v.content)));
            for (id, place) in sized {
                if let Some(v) = find(id)
                    && v.context.size() != place.size()
                {
                    v.webview.resize(place.size());
                    changed = true;
                }
            }

            let wanted: Vec<u64> = focused
                .into_iter()
                .chain(beside.map(|(id, _)| id))
                .chain(floating.iter().map(|f| f.id))
                .chain(visit.map(|v| v.id))
                .collect();
            let mut visible = self.visible.borrow_mut();
            for id in visible.iter().filter(|i| !wanted.contains(i)) {
                if let Some(v) = find(*id) {
                    v.webview.hide();
                    v.webview.set_focused(false);
                    v.context.resize(PhysicalSize::new(1, 1));
                }
            }
            for id in wanted.iter().filter(|i| !visible.contains(i)) {
                if let Some(v) = find(*id) {
                    v.webview.show();
                }
            }
            if self.shown.get() != focused {
                if let Some(new) = focused.and_then(find) {
                    new.webview.set_focused(true);
                }
                if let Some(home) = self.home.borrow().as_ref() {
                    home.webview.set_focused(focused.is_none());
                }
                self.shown.set(focused);
                // Une autre app devant (ou la même, revenue) : le dernier clic
                // ne dit plus rien, le clavier va à ce qui est devant.
                self.clicked.set(None);
                changed = true;
            }
            if *visible != wanted {
                *visible = wanted;
                changed = true;
                for ask in self.held.take() {
                    views.command(ask);
                }
            }
        }
        if self.beside.replace(beside) != beside {
            changed = true;
        }
        if *self.floating.borrow() != floating {
            self.floating.replace(floating);
            changed = true;
        }
        let before = self.visit.replace(visit);
        if before != visit {
            changed = true;
            if before.map(|v| v.id) != visit.map(|v| v.id) {
                // La visite apparaît (ou revient après Hubio) : le clavier
                // est à elle. Elle disparaît : il revient à ce qui est devant.
                self.clicked.set(None);
                let apps = self.apps.borrow();
                let find = |id| apps.iter().find(|(i, _)| *i == id).map(|(_, v)| v);
                let front = focused.and_then(find);
                if let Some(home) = self.home.borrow().as_ref() {
                    home.webview.set_focused(visit.is_none() && front.is_none());
                }
                if let Some(front) = front {
                    front.webview.set_focused(visit.is_none());
                }
                if let Some(v) = visit.and_then(|v| find(v.id)) {
                    v.webview.set_focused(true);
                }
            }
        }
        let popup = views.popup().map(|p| {
            let scale = self.scale.get() as f64;
            let area =
                |v: crate::session::Viewport| Area::from_css(scale, v.x, v.y, v.width, v.height);
            PopupArea {
                at: area(p.at),
                beside: p.beside.map(area),
                dim: p.dim as f32,
                radius: (p.radius * scale) as f32,
            }
        });
        let over = (self.popup.get(), self.find_bar.get());
        let had = self.popup.replace(popup);
        if had != popup {
            changed = true;
            if had.is_some() != popup.is_some() {
                // The home page has the keyboard while it asks something for
                // a page, which gets it back afterwards. The page is not told:
                // the engine takes its list back when it loses the focus.
                let front = visit.map(|v| v.id).or(focused);
                if let Some(home) = self.home.borrow().as_ref() {
                    home.webview.set_focused(popup.is_some() || front.is_none());
                }
            }
        }
        let bar = views
            .find_bar()
            .map(|v| Area::from_css(self.scale.get() as f64, v.x, v.y, v.width, v.height));
        let had = self.find_bar.replace(bar);
        if had != bar {
            changed = true;
            // The bar closed: the keyboard goes back to the page it was over,
            // unless something else of the home page has it since.
            if bar.is_none()
                && popup.is_none()
                && matches!(self.clicked.get(), Some((Target::Home, _)))
            {
                let front = visit.map(|v| v.id).or(focused);
                let apps = self.apps.borrow();
                if let Some((_, view)) = apps.iter().find(|(id, v)| Some(*id) == front && v.web) {
                    self.clicked.set(None);
                    if let Some(home) = self.home.borrow().as_ref() {
                        home.webview.set_focused(false);
                    }
                    view.webview.set_focused(true);
                }
            }
        }
        // What was over the rest closed: back to the app beside, if one was
        // working there.
        if popup.is_none()
            && bar.is_none()
            && self.worked_beside.get()
            && match self.clicked.get() {
                None => over.0.is_some() || over.1.is_some(),
                Some((Target::Home, _)) => over.1.is_some(),
                _ => false,
            }
        {
            let apps = self.apps.borrow();
            if let Some((id, _)) = beside
                && let Some((_, view)) = apps.iter().find(|(i, _)| *i == id)
            {
                self.clicked.set(Some((Target::App(id), focused)));
                if let Some(home) = self.home.borrow().as_ref() {
                    home.webview.set_focused(false);
                }
                view.webview.set_focused(true);
            }
        }
        let field = self.field_popup_area().map(|(_, area)| area);
        if self.field_popup.replace(field) != field {
            changed = true;
        }
        // Its page is no longer in front (a menu, another tab).
        if field.is_none() {
            self.close_field_popup();
        }
        let overlay = self.overlay_area();
        if self.overlay.replace(overlay) != overlay {
            changed = true;
        }
        if changed {
            self.window.request_redraw();
        }
    }

    /// Loads the page of the widget draft `id` in a view of its own, never
    /// painted on the window; drops the one before.
    fn load_draft(&self, id: Option<String>) {
        self.draft.borrow_mut().take();
        let Some(id) = id else { return };
        let Ok(url) = Url::parse(&format!("hubio://ui/#/draft?id={id}")) else {
            return;
        };
        let context = Rc::new(
            self.rendering_context
                .offscreen_context(PhysicalSize::new(DRAFT_WIDTH, DRAFT_HEIGHT)),
        );
        let delegate = ViewDelegate {
            bridge: Arc::clone(&self.bridge),
            hovered: Rc::clone(&self.hovered),
            window: Rc::downgrade(&self.window),
            view: None,
            views: self.views.clone(),
            visit: false,
            page: false,
            asks: Rc::clone(&self.asks),
            draft: Some(id.clone()),
        };
        let view = self.new_view(url, context, delegate);
        // One pixel for one pixel: a picture small enough for a model.
        view.webview.set_hidpi_scale_factor(Scale::new(1.0));
        view.webview.show();
        *self.draft.borrow_mut() = Some((id, view));
    }

    /// Takes the picture of the draft `id` and gives it to the core, out of
    /// the engine's thread.
    fn shoot_draft(&self, id: &str) {
        let draft = self.draft.borrow();
        let Some((_, view)) = draft.as_ref().filter(|(d, _)| d == id) else {
            return;
        };
        let (bridge, id) = (Arc::clone(&self.bridge), id.to_owned());
        view.webview.take_screenshot(None, move |shot| {
            let shot = match shot {
                Ok(shot) => shot,
                Err(e) => {
                    eprintln!("hubio-shell: widget draft not pictured: {e:?}");
                    return;
                }
            };
            std::thread::spawn(move || {
                let sent = draft_png(&shot).and_then(|png| bridge.draft_drawn(&id, Some(&png)));
                if let Err(e) = sent {
                    eprintln!("hubio-shell: widget draft not pictured: {e:#}");
                }
            });
        });
    }

    /// Vide la boîte d'une visite : les cookies et le stockage de chaque
    /// site contacté (`seen`, des hôtes), sous le nom que le moteur leur
    /// donne, sauf ceux que l'utilisateur garde comme apps Web ; et le cache
    /// HTTP (Servo n'en a qu'un, pour tout le shell).
    fn forget(&self, seen: &[String]) {
        let manager = self.servo.site_data_manager();
        let stored: Vec<String> = manager
            .site_data(StorageType::all())
            .iter()
            .map(|site| site.name())
            .collect();
        // Without an answer from the core, nothing is forgotten (rather
        // than signing out of kept pages and Web apps); the next sweep will.
        let kept = match self.bridge.sites_kept() {
            Ok(kept) => kept,
            Err(e) => {
                eprintln!("hubio-shell: kept sites unreadable, nothing forgotten: {e}");
                return;
            }
        };
        let forget = sites_to_forget(&stored, seen, &kept);
        let sites: Vec<&str> = forget.iter().map(String::as_str).collect();
        if !sites.is_empty() {
            manager.clear_site_data(&sites, StorageType::all());
        }
        self.servo.network_manager().clear_cache();
        // Pour un essai (HUBIO_CONSOLE=1) : ce qui reste, les sites gardés.
        if std::env::var_os("HUBIO_CONSOLE").is_some() {
            eprintln!(
                "hubio-shell: visit closed, {} site(s) forgotten, {} still hold data",
                sites.len(),
                manager.site_data(StorageType::all()).len()
            );
        }
    }

    /// At start, with `--web-data`: forgets the sites kept from the last
    /// run that nothing keeps any more (pages closed or archived since, a
    /// visit cut short by a crash).
    fn forget_unkept(&self) {
        if self.bridge.web_data().is_some() {
            self.sweep_sites();
        }
    }

    /// Forgets every Web site the engine holds data for that nothing keeps:
    /// not a Web app's, not a kept page's (or an open one's, signed in),
    /// not contacted by a page or visit on screen. Nothing if the core does
    /// not answer. At start, and when the home page closes a page that had
    /// no view (`web_sweep`).
    fn sweep_sites(&self) {
        let mut kept = match self.bridge.sites_kept() {
            Ok(kept) => kept,
            Err(e) => {
                eprintln!("hubio-shell: kept sites unreadable, nothing swept: {e}");
                return;
            }
        };
        if let Some(views) = &self.views {
            kept.extend(views.live_seen());
        }
        let manager = self.servo.site_data_manager();
        let stored: Vec<String> = manager
            .site_data(StorageType::all())
            .iter()
            .map(|site| site.name())
            .collect();
        if let Some(views) = &self.views {
            views
                .sites
                .forget_icons(|host| sites_not_kept(&[host.to_owned()], &kept).is_empty());
        }
        let forget = sites_not_kept(&stored, &kept);
        let sites: Vec<&str> = forget.iter().map(String::as_str).collect();
        if !sites.is_empty() {
            manager.clear_site_data(&sites, StorageType::all());
        }
        eprintln!(
            "hubio-shell: web data: {} site(s) kept, {} forgotten",
            stored.len() - sites.len(),
            sites.len()
        );
    }

    /// Peint l'accueil, puis l'app du premier plan dans sa zone.
    fn paint(&self) {
        if let Err(e) = self.rendering_context.make_current() {
            eprintln!("hubio-shell: rendering context lost: {e:?}");
            return;
        }
        let size = self.window.inner_size();
        let home = self.home.borrow();
        let apps = self.apps.borrow();
        let app = self
            .shown
            .get()
            .and_then(|id| apps.iter().find(|(i, _)| *i == id))
            .map(|(_, v)| v);
        let floating = self.floating.borrow();
        let find = |id: u64| apps.iter().find(|(i, _)| *i == id).map(|(_, v)| v);
        // Out of sight, but the engine takes a picture as it paints.
        if let Some((_, draft)) = self.draft.borrow().as_ref() {
            draft.webview.paint();
        }
        if let Some(home) = home.as_ref() {
            home.webview.paint();
        }
        if let Some(app) = app {
            app.webview.paint();
        }
        let beside = self
            .beside
            .get()
            .and_then(|(id, area)| Some((find(id)?, area)));
        if let Some((view, _)) = beside {
            view.webview.paint();
        }
        // Les fenêtres par-dessus, de la plus basse à la plus haute : les
        // apps qui flottent, puis la visite, qui assombrit tout le reste.
        let visit = self.visit.get();
        let light = theme() == Theme::Light;
        let veil = if light { Visit::DIM_LIGHT } else { Visit::DIM };
        let scale = self.scale.get();
        let layers: Vec<(FloatArea, f32, f32, f32)> = floating
            .iter()
            .map(|f| {
                (
                    *f,
                    FloatFrame::RADIUS as f32 * scale,
                    FloatFrame::GRIP as f32 * scale,
                    0.0,
                )
            })
            .chain(visit.map(|v| (v, Visit::RADIUS as f32 * scale, 0.0, veil as f32)))
            // What a page asks (and the bar that finds words in it), drawn by
            // the home page, over all of it.
            .chain(
                self.find_bar
                    .get()
                    .map(|frame| (frame, 0.0, POPUP_RADIUS * scale))
                    .into_iter()
                    .chain(self.popup.get().into_iter().flat_map(|p| {
                        [(p.at, p.dim, p.radius)]
                            .into_iter()
                            .chain(p.beside.map(|b| (b, 0.0, p.radius)))
                    }))
                    .map(|(frame, dim, radius)| {
                        let nothing = Area {
                            width: 0,
                            height: 0,
                            ..frame
                        };
                        let area = FloatArea {
                            id: 0,
                            frame,
                            content: nothing,
                            scale,
                        };
                        (area, radius, 0.0, dim)
                    }),
            )
            .collect();
        for (f, ..) in layers.iter() {
            if let Some(v) = find(f.id) {
                v.webview.paint();
            }
        }
        self.rendering_context.prepare_for_rendering();
        let gl = self.rendering_context.glow_gl_api();
        let target = pip::Target {
            framebuffer: pip::bound_framebuffer(&gl),
            width: size.width as i32,
            height: size.height as i32,
            scale,
        };
        let blit = |view: &View, area: Area| {
            if let Some(callback) = view.context.render_to_parent_callback() {
                // OpenGL compte les lignes depuis le bas de la fenêtre.
                let y = size.height as i32 - area.y - area.height as i32;
                callback(
                    &gl,
                    euclid::Rect::new(
                        euclid::Point2D::new(area.x, y),
                        euclid::Size2D::new(area.width as i32, area.height as i32),
                    ),
                );
            }
        };
        if let Some(home) = home.as_ref() {
            blit(
                home,
                Area {
                    x: 0,
                    y: 0,
                    width: size.width,
                    height: size.height,
                },
            );
        }
        // Les apps qui flottent : le cadre que l'accueil leur dessine est
        // gardé avant que l'app du premier plan ne le recouvre.
        let mut shapes: Vec<Floating> = layers
            .iter()
            .map(|(f, radius, grip, dim)| Floating {
                frame: f.frame.gl(size.height),
                content: f.content.gl(size.height),
                radius: *radius,
                grip: *grip,
                dim: *dim,
                shade: if light { 0.16 } else { 0.5 },
            })
            .collect();
        // The popup over a field of a Web page: the home page drew it all.
        let popup = self.field_popup_area().map(|(_, area)| Floating {
            frame: area.gl(size.height),
            content: GlRect::NOWHERE,
            radius: FieldPopup::RADIUS as f32 * scale,
            grip: 0.0,
            dim: 0.0,
            // Small, and often over a white page.
            shade: 0.2,
        });
        shapes.extend(popup);
        let mut painter = self.painter.borrow_mut();
        if !shapes.is_empty() && painter.is_none() {
            *painter = Some(FloatPainter::new(&gl).map_err(|e| {
                eprintln!("hubio-shell: floating windows drawn without rounded corners: {e}");
            }));
        }
        let painter = painter.as_mut().and_then(|p| p.as_mut().ok());
        let mut painter = painter;
        if let Some(p) = painter.as_deref_mut() {
            p.capture_frames(&gl, target, &shapes);
        }
        // The part of the home page drawn over the app, kept before the app
        // covers it.
        let overlay_gl = self.overlay_area().filter(|_| app.is_some()).and_then(|o| {
            o.gl(size.height)
                .clamp(size.width as i32, size.height as i32)
        });
        let mut kept = self.kept.borrow_mut();
        if overlay_gl.is_some() && kept.is_none() {
            *kept = KeptRegion::new(&gl)
                .map_err(|e| eprintln!("hubio-shell: overlay region: {e}"))
                .ok();
        }
        if let (Some(k), Some(r)) = (kept.as_mut(), overlay_gl) {
            k.capture(&gl, target, r);
        }
        if let Some(app) = app {
            blit(app, self.area.get().unwrap_or_else(|| self.app_area()));
            // The home page again over a part of the app (a Web tab's
            // sidebar back over the page in focus mode): put back as it
            // was kept before the app was drawn.
            if let (Some(k), Some(r)) = (kept.as_ref(), overlay_gl) {
                k.restore(&gl, target, r);
            }
        }
        if let Some((view, area)) = beside {
            blit(view, area);
        }
        for (index, ((f, ..), shape)) in layers.iter().zip(&shapes).enumerate() {
            let view = find(f.id);
            if view.is_none() && f.id != 0 {
                continue;
            }
            let content = || {
                if let Some(view) = view {
                    blit(view, f.content);
                }
            };
            match painter.as_deref_mut() {
                Some(p) => p.draw(&gl, target, index, shape, content),
                None => content(),
            }
        }
        if let (Some(shape), Some(p)) = (popup, painter) {
            p.draw(&gl, target, layers.len(), &shape, || {});
        }
        if self.capturing.take() {
            self.take_capture(size);
        }
        self.rendering_context.present();
    }

    fn resize(&self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.rendering_context.resize(size);
        if let Some(home) = self.home.borrow().as_ref() {
            home.webview.resize(size);
        }
        self.area.set(None);
        self.sync_views();
    }

    /// Change l'échelle de toutes les pages (l'écran a changé de densité).
    /// L'écran a changé de densité : nouvelle échelle automatique.
    fn rescale(&self, auto: f32) {
        self.auto_scale.set(auto);
        if let Some(views) = &self.views {
            views.set_auto_scale((auto * 100.0).round() as u16);
        }
        if self.apply_scale() {
            self.sync_views();
        }
    }

    /// L'échelle voulue : celle de Settings › Interface, sinon l'automatique.
    fn wanted_scale(&self) -> f32 {
        self.views
            .as_ref()
            .and_then(|v| v.scale_setting())
            .map(|p| p as f32 / 100.0)
            .unwrap_or(self.auto_scale.get())
    }

    /// Donne l'échelle voulue à toutes les pages. Vrai si elle a changé.
    fn apply_scale(&self) -> bool {
        let scale = self.wanted_scale();
        if self.scale.replace(scale) == scale {
            return false;
        }
        eprintln!("hubio-shell: UI scale {scale}");
        let factor = Scale::new(scale);
        if let Some(home) = self.home.borrow().as_ref() {
            home.webview.set_hidpi_scale_factor(factor);
        }
        for (_, view) in self.apps.borrow().iter() {
            view.webview.set_hidpi_scale_factor(factor);
        }
        self.area.set(None);
        true
    }

    /// Envoie un événement à une page.
    fn send_to(&self, target: Target, event: InputEvent) {
        match target {
            Target::Home => {
                if let Some(home) = self.home.borrow().as_ref() {
                    home.webview.notify_input_event(event);
                }
            }
            Target::App(id) => {
                if let Some((_, view)) = self.apps.borrow().iter().find(|(i, _)| *i == id) {
                    view.webview.notify_input_event(event);
                }
            }
        }
    }

    /// The pointer went over another page: its cursor replaces the last one.
    fn show_cursor_of(&self, target: Target) {
        let cursor = match target {
            Target::Home => self.home.borrow().as_ref().map(|v| v.webview.cursor()),
            Target::App(id) => {
                let apps = self.apps.borrow();
                apps.iter()
                    .find(|(app, _)| *app == id)
                    .map(|(_, v)| v.webview.cursor())
            }
        };
        show_cursor(&self.window, cursor.unwrap_or_default());
    }

    /// La page sous le point `p` (en pixels de la fenêtre), et le point dans
    /// cette page.
    fn target_at(&self, p: DevicePoint) -> (Target, DevicePoint) {
        // What a page asks: the home page has every click, one outside
        // closes it.
        if self.popup.get().is_some() {
            return (Target::Home, p);
        }
        if self.find_bar.get().is_some_and(|bar| bar.contains(p)) {
            return (Target::Home, p);
        }
        if self.field_popup_area().is_some_and(|(_, a)| a.contains(p)) {
            return (Target::Home, p);
        }
        // Une visite est par-dessus tout : la page dans sa feuille, tout le
        // reste à l'accueil (son bandeau, et le dehors, qui la referme).
        if let Some(v) = self.visit.get() {
            if v.content.contains(p) {
                return (
                    Target::App(v.id),
                    DevicePoint::new(p.x - v.content.x as f32, p.y - v.content.y as f32),
                );
            }
            return (Target::Home, p);
        }
        // Les apps qui flottent, de la plus haute à la plus basse : leur
        // barre, leur bord et leur poignée sont à l'accueil.
        for f in self.floating.borrow().iter().rev() {
            if f.frame.contains(p) {
                if f.content.contains(p) && !f.in_grip(p) {
                    return (
                        Target::App(f.id),
                        DevicePoint::new(p.x - f.content.x as f32, p.y - f.content.y as f32),
                    );
                }
                return (Target::Home, p);
            }
        }
        if let Some((id, area)) = self.beside.get().filter(|(_, a)| a.contains(p)) {
            return (
                Target::App(id),
                DevicePoint::new(p.x - area.x as f32, p.y - area.y as f32),
            );
        }
        if let Some(id) = self.shown.get() {
            let area = self.area.get().unwrap_or_else(|| self.app_area());
            // The home page drawn over the app (a Web tab's sidebar).
            if self.overlay_area().is_some_and(|o| o.contains(p)) {
                return (Target::Home, p);
            }
            if area.contains(p) {
                return (
                    Target::App(id),
                    DevicePoint::new(p.x - area.x as f32, p.y - area.y as f32),
                );
            }
        }
        (Target::Home, p)
    }

    /// Le point `p` de la fenêtre vu depuis la page `target`.
    fn point_in(&self, target: Target, p: DevicePoint) -> DevicePoint {
        match target {
            Target::Home => p,
            Target::App(id) => {
                let area = self.place_of(id);
                DevicePoint::new(p.x - area.x as f32, p.y - area.y as f32)
            }
        }
    }

    /// Les raccourcis du shell (les mêmes que ceux du compositeur, qui les
    /// laisse passer quand le shell est devant). Vrai si la touche est prise.
    fn shortcut(&self, event: &winit::event::KeyEvent) -> bool {
        let Some(views) = &self.views else {
            return false;
        };
        // Super seul (appuyé puis relâché sans autre touche ni clic) : Go
        // anywhere, le menu du logo de Hubio.
        let is_super = matches!(
            event.logical_key,
            WinitKey::Named(WinitNamedKey::Super | WinitNamedKey::Meta)
        );
        if is_super {
            if event.state == ElementState::Pressed {
                // Seul : sans autre modificateur déjà tenu (Ctrl+Super n'est
                // pas Super seul).
                let m = self.modifiers.get();
                if !event.repeat {
                    self.super_alone
                        .set(!(m.control_key() || m.alt_key() || m.shift_key()));
                    self.super_since.set(Some(std::time::Instant::now()));
                }
            } else {
                let held = self
                    .super_since
                    .take()
                    .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(600));
                if self.super_alone.replace(false) && held && !views.shortcuts_paused() {
                    self.ask("anywhere");
                }
            }
            return false;
        }
        if event.state == ElementState::Pressed {
            self.super_alone.set(false);
        }
        let suppressed = self
            .suppressed
            .borrow()
            .iter()
            .position(|k| *k == event.physical_key);
        if event.state == ElementState::Released {
            if let Some(i) = suppressed {
                self.suppressed.borrow_mut().remove(i);
                return true;
            }
            return false;
        }
        // The keys of the machine itself (sound, brightness): the home page
        // sets them and shows it in Pulse. Held down, they go on.
        if let Some(key) = machine_key(&event.logical_key) {
            if let Some(home) = self.home.borrow().as_ref() {
                home.webview.evaluate_javascript(
                    format!("window.__hubioMachine && window.__hubioMachine('{key}')"),
                    |_| {},
                );
            }
            if suppressed.is_none() {
                self.suppressed.borrow_mut().push(event.physical_key);
            }
            return true;
        }
        let m = self.modifiers.get();
        let named = |n: WinitNamedKey| event.logical_key == WinitKey::Named(n);
        // The popup over a field, like a browser's own: the page keeps the
        // keyboard, but for these keys. Any other closes it.
        if let Some((popup, _)) = self.field_popup_area() {
            let key = match &event.logical_key {
                WinitKey::Named(WinitNamedKey::Escape) if m.is_empty() => Some("escape"),
                WinitKey::Named(WinitNamedKey::ArrowDown) if popup.arrows && m.is_empty() => {
                    Some("down")
                }
                WinitKey::Named(WinitNamedKey::ArrowUp) if popup.arrows && m.is_empty() => {
                    Some("up")
                }
                WinitKey::Named(WinitNamedKey::Enter) if popup.enter && m.is_empty() => {
                    Some("enter")
                }
                WinitKey::Named(
                    WinitNamedKey::Shift | WinitNamedKey::Control | WinitNamedKey::Alt,
                ) => None,
                _ => {
                    self.close_field_popup();
                    None
                }
            };
            if let Some(key) = key {
                match key {
                    "escape" => self.close_field_popup(),
                    "enter" if event.repeat => {}
                    _ => {
                        // A line is chosen from now on, even before the home
                        // page says so: a quick Enter is not for the page.
                        if let Some(views) = &self.views {
                            views.set_field_popup(Some(FieldPopup {
                                enter: true,
                                ..popup
                            }));
                        }
                        self.call_home("__hubioPopupKey", &format!("'{key}'"));
                    }
                }
                if suppressed.is_none() {
                    self.suppressed.borrow_mut().push(event.physical_key);
                }
                return true;
            }
        }
        // Esc closes the bar that finds words, also from the page.
        if self.find_bar.get().is_some()
            && self.popup.get().is_none()
            && m.is_empty()
            && named(WinitNamedKey::Escape)
        {
            self.tell_home("__hubioFind", &serde_json::Value::Null);
            if suppressed.is_none() {
                self.suppressed.borrow_mut().push(event.physical_key);
            }
            return true;
        }
        // Échap referme la visite, où que soit le clavier.
        if self.visit.get().is_some()
            && self.popup.get().is_none()
            && m.is_empty()
            && named(WinitNamedKey::Escape)
        {
            if !event.repeat {
                views.close_visit();
            }
            if suppressed.is_none() {
                self.suppressed.borrow_mut().push(event.physical_key);
            }
            return true;
        }
        // Les raccourcis de Settings › Shortcuts : Ctrl+Space, Super+K ou
        // Ctrl+Alt+K pour chercher partout, etc. Hubio s'ouvre par-dessus
        // tout (c'est l'accueil qui le dessine, il reprend le clavier).
        let Some(action) = combo_of(event, m).and_then(|c| views.shortcut(&c)) else {
            return false;
        };
        // On a page of the Web only: elsewhere, the key is the app's.
        if action.on_a_page() && action != ShortcutAction::WebSidebar {
            let Some(id) = self.web_in_front().filter(|_| self.popup.get().is_none()) else {
                return false;
            };
            // Held down, zooming goes on.
            match action {
                ShortcutAction::ZoomIn => self.zoom(id, Zoom::In),
                ShortcutAction::ZoomOut => self.zoom(id, Zoom::Out),
                _ if event.repeat => {}
                ShortcutAction::ZoomReset => self.zoom(id, Zoom::Reset),
                ShortcutAction::FindInPage => self.ask_find(id),
                ShortcutAction::ReadingMode => self.reader(id),
                ShortcutAction::ReloadPage => self.nav(id, VisitNav::Reload),
                ShortcutAction::ReopenPage => {
                    self.tell_home("__hubioReopenPage", &serde_json::Value::Null);
                }
                ShortcutAction::PageBack => self.nav(id, VisitNav::Back),
                ShortcutAction::PageForward => self.nav(id, VisitNav::Forward),
                _ => {}
            }
            if suppressed.is_none() {
                self.suppressed.borrow_mut().push(event.physical_key);
            }
            return true;
        }
        // The Web sidebar key is taken only over a Web page: the home page
        // handles it itself, and an app keeps its own Ctrl+S.
        if action == ShortcutAction::WebSidebar {
            let on_page = views
                .focused()
                .is_some_and(|id| views.list().iter().any(|v| v.id == id && v.web.is_some()));
            if !on_page {
                return false;
            }
            if !event.repeat
                && let Some(home) = self.home.borrow().as_ref()
            {
                home.webview.evaluate_javascript(
                    "window.__hubioWebSidebar && window.__hubioWebSidebar()",
                    |_| {},
                );
            }
            if suppressed.is_none() {
                self.suppressed.borrow_mut().push(event.physical_key);
            }
            return true;
        }
        if !event.repeat {
            match action {
                ShortcutAction::Search => self.ask("search"),
                ShortcutAction::Chat => self.ask("chat"),
                ShortcutAction::Web => self.ask("web"),
                ShortcutAction::Settings => self.ask("settings"),
                ShortcutAction::Home => {
                    views.home();
                    self.tell_home("__hubioHome", &serde_json::Value::Null);
                }
                ShortcutAction::NextWindow => views.next(),
                ShortcutAction::CloseApp => {
                    match self.beside_in_use().filter(|_| self.visit.get().is_none()) {
                        Some(id) => {
                            views.close(id);
                        }
                        None => views.close_focused(),
                    }
                    // Its page is empty now: the home page leaves it.
                    self.tell_home("__hubioClosed", &serde_json::Value::Null);
                }
                ShortcutAction::Beside => {
                    self.tell_home("__hubioBeside", &serde_json::Value::Null);
                }
                ShortcutAction::Capture => self.capture(),
                ShortcutAction::Float => views.toggle_float(),
                ShortcutAction::Anywhere => self.ask("anywhere"),
                ShortcutAction::AddTab => self.ask("add_tab"),
                ShortcutAction::Clipboard => self.ask("clipboard"),
                // Those of a Web page, handled above.
                _ => {}
            }
        }
        if suppressed.is_none() {
            self.suppressed.borrow_mut().push(event.physical_key);
        }
        true
    }

    /// Ouvre Hubio dans l'accueil (`window.__hubioAsk`, posé par l'UI) sur
    /// une vue (`search`, `chat` ou `web`), ou les réglages (`settings` :
    /// `window.__hubioSettings`), et lui donne le clavier.
    fn ask(&self, view: &'static str) {
        self.clicked.set(Some((Target::Home, self.shown.get())));
        if let Some(home) = self.home.borrow().as_ref() {
            home.webview.set_focused(true);
            let script = if view == "settings" {
                "window.__hubioSettings && window.__hubioSettings()".to_string()
            } else if view == "anywhere" {
                "window.__hubioAnywhere && window.__hubioAnywhere()".to_string()
            } else if view == "add_tab" {
                "window.__hubioAddTab && window.__hubioAddTab()".to_string()
            } else {
                format!("window.__hubioAsk && window.__hubioAsk('{view}')")
            };
            home.webview.evaluate_javascript(script, |_| {});
        }
    }

    /// Traduit un événement winit en événement d'entrée Servo, pour la page
    /// concernée.
    fn forward_input(&self, event: &WindowEvent) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let point = DevicePoint::new(position.x as f32, position.y as f32);
                self.cursor.set(point);
                let (target, local) = match self.grab.get() {
                    Some(t) => (t, self.point_in(t, point)),
                    None => self.target_at(point),
                };
                // La page quittée l'apprend (sinon son survol reste collé).
                let previous = self.hovered.replace(target);
                if previous != target {
                    self.show_cursor_of(target);
                    self.send_to(
                        previous,
                        InputEvent::MouseLeftViewport(MouseLeftViewportEvent::default()),
                    );
                    // Servo fires no mouseleave in the page for that: the
                    // home page is told the pointer went over an app (a Web
                    // tab's sidebar folds back when the pointer leaves it).
                    if previous == Target::Home
                        && let Some(home) = self.home.borrow().as_ref()
                    {
                        home.webview.evaluate_javascript(
                            "window.__hubioPointerLeft && window.__hubioPointerLeft()",
                            |_| {},
                        );
                    }
                }
                self.send_to(
                    target,
                    InputEvent::MouseMove(MouseMoveEvent::new(local.into())),
                );
            }
            WindowEvent::MouseInput { state, button, .. } => {
                // Super+clic n'est pas « Super seul ».
                self.super_alone.set(false);
                let button = match button {
                    winit::event::MouseButton::Left => MouseButton::Primary,
                    winit::event::MouseButton::Right => MouseButton::Secondary,
                    winit::event::MouseButton::Middle => MouseButton::Auxiliary,
                    winit::event::MouseButton::Back => MouseButton::Back,
                    winit::event::MouseButton::Forward => MouseButton::Forward,
                    winit::event::MouseButton::Other(n) => MouseButton::Other(*n),
                };
                let cursor = self.cursor.get();
                let (target, local) = match (state, self.grab.get()) {
                    (ElementState::Released, Some(t)) => (t, self.point_in(t, cursor)),
                    _ => self.target_at(cursor),
                };
                // The side buttons of the mouse: back and forward.
                let side = match button {
                    MouseButton::Back => Some(VisitNav::Back),
                    MouseButton::Forward => Some(VisitNav::Forward),
                    _ => None,
                };
                if let (Some(nav), Target::App(id)) = (side, target)
                    && self.apps.borrow().iter().any(|(i, v)| *i == id && v.web)
                {
                    if *state == ElementState::Pressed {
                        self.nav(id, nav);
                    }
                    return;
                }
                let action = match state {
                    // In the popup over a field: the page keeps the keyboard.
                    ElementState::Pressed
                        if self
                            .field_popup_area()
                            .is_some_and(|(_, a)| a.contains(cursor)) =>
                    {
                        self.grab.set(Some(target));
                        MouseButtonAction::Down
                    }
                    ElementState::Pressed => {
                        self.close_field_popup();
                        self.grab.set(Some(target));
                        self.clicked.set(Some((target, self.shown.get())));
                        let menu = self.popup.get().is_some()
                            || self.find_bar.get().is_some_and(|b| b.contains(cursor));
                        if !menu {
                            let beside = self.beside.get().map(|(id, _)| Target::App(id));
                            self.worked_beside.set(Some(target) == beside);
                        }
                        // Le geste qui permet à une app Web d'ouvrir un
                        // lien sortant en visite.
                        if let (Target::App(id), Some(views)) = (target, &self.views) {
                            views.note_app_click(id);
                        }
                        // A click in an app: a field of the home page (the
                        // Web tab's address) loses its focus, as it would in
                        // a browser; the home page keeps no stale selection.
                        if matches!(target, Target::App(_))
                            && let Some(home) = self.home.borrow().as_ref()
                        {
                            home.webview.evaluate_javascript(
                                "document.activeElement && document.activeElement !== document.body && document.activeElement.blur && document.activeElement.blur()",
                                |_| {},
                            );
                        }
                        MouseButtonAction::Down
                    }
                    ElementState::Released => {
                        self.grab.set(None);
                        MouseButtonAction::Up
                    }
                };
                self.send_to(
                    target,
                    InputEvent::MouseButton(MouseButtonEvent::new(action, button, local.into())),
                );
                // A click may have entered a field: the home page looks at
                // what is there (CSS pixels of the page), and shows under it
                // what the profile can fill.
                if let (Target::App(id), ElementState::Released, MouseButton::Primary) =
                    (target, state, button)
                    && self.is_web_page(id)
                {
                    let scale = self.scale.get();
                    let (x, y) = (local.x / scale, local.y / scale);
                    self.call_home("__hubioField", &format!("{id}, {x}, {y}"));
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.super_alone.set(false);
                let (x, y, mode) = match delta {
                    MouseScrollDelta::LineDelta(dx, dy) => {
                        let line = 76.0 * self.scale.get() as f64;
                        (*dx as f64 * line, *dy as f64 * line, WheelMode::DeltaLine)
                    }
                    MouseScrollDelta::PixelDelta(d) => (d.x, d.y, WheelMode::DeltaPixel),
                };
                let (target, local) = self.target_at(self.cursor.get());
                // Ctrl and the wheel: the page of the Web, bigger or smaller.
                if let (true, Target::App(id), Some(front)) = (
                    self.modifiers.get().control_key(),
                    target,
                    self.web_in_front(),
                ) && id == front
                {
                    let notch = 76.0 * self.scale.get() as f64;
                    let turned = self.wheel.get() + y;
                    if turned.abs() < notch * 0.9 {
                        self.wheel.set(turned);
                    } else {
                        self.wheel.set(0.0);
                        self.zoom(id, if turned > 0.0 { Zoom::In } else { Zoom::Out });
                    }
                    return;
                }
                if matches!(target, Target::App(_)) {
                    self.close_field_popup();
                }
                let delta = WheelDelta { x, y, z: 0.0, mode };
                self.send_to(
                    target,
                    InputEvent::Wheel(WheelEvent::new(
                        delta,
                        local.into(),
                        convert_modifiers(self.modifiers.get()),
                    )),
                );
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers.set(m.state()),
            WindowEvent::Focused(_) => {
                // Super tenu en entrant ou en sortant de la fenêtre : pas un
                // Super seul.
                self.super_alone.set(false);
            }
            WindowEvent::KeyboardInput {
                is_synthetic: true, ..
            } => {
                // Touches tenues à la prise du focus (X11) : rien à envoyer.
                self.super_alone.set(false);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if self.shortcut(event) {
                    return;
                }
                let Some(key) = convert_key(&event.logical_key) else {
                    return;
                };
                let state = match event.state {
                    ElementState::Pressed => KeyState::Down,
                    ElementState::Released => KeyState::Up,
                };
                // Le clavier va à la page du dernier clic si l'app du premier
                // plan n'a pas changé depuis, sinon à cette app, sinon à
                // l'accueil.
                let shown = self.shown.get();
                let target = match (self.visit.get(), self.clicked.get()) {
                    _ if self.popup.get().is_some() => Target::Home,
                    // Une visite a le clavier, sauf après un clic sur son
                    // bandeau (à l'accueil).
                    (Some(_), Some((Target::Home, _))) => Target::Home,
                    (Some(v), _) => Target::App(v.id),
                    (None, Some((t, then))) if then == shown => t,
                    _ => shown.map_or(Target::Home, Target::App),
                };
                self.send_to(
                    target,
                    InputEvent::Keyboard(KeyboardEvent::new_without_event(
                        state,
                        key,
                        code_of(event.physical_key),
                        Location::Standard,
                        convert_modifiers(self.modifiers.get()),
                        event.repeat,
                        false,
                    )),
                );
                // Tab goes from field to field, as a click does.
                if let (Target::App(id), KeyState::Up) = (target, state)
                    && event.logical_key == WinitKey::Named(WinitNamedKey::Tab)
                    && self.is_web_page(id)
                {
                    self.call_home("__hubioField", &id.to_string());
                }
            }
            _ => {}
        }
    }
}

/// La place de la touche (`KeyboardEvent.code` : `Digit1`, `KeyA`…), que
/// la page lit pour un raccourci qui ne dépend pas de la disposition
/// (Ctrl 1–9 des onglets d'un hub, AZERTY compris). Les noms de winit sont
/// ceux du W3C.
fn code_of(key: winit::keyboard::PhysicalKey) -> Code {
    use winit::keyboard::KeyCode;
    match key {
        // winit dit Super, le W3C Meta.
        winit::keyboard::PhysicalKey::Code(KeyCode::SuperLeft) => Code::MetaLeft,
        winit::keyboard::PhysicalKey::Code(KeyCode::SuperRight) => Code::MetaRight,
        winit::keyboard::PhysicalKey::Code(c) => {
            format!("{c:?}").parse().unwrap_or(Code::Unidentified)
        }
        _ => Code::Unidentified,
    }
}

/// The clipboard of every page: the system's, and what goes in is kept for
/// Super+V ([`crate::clips::Clips`]).
struct Clipboard {
    views: Option<Arc<Views>>,
}

impl ClipboardDelegate for Clipboard {
    fn clear(&self, _: WebView) {
        system_clipboard(|c| c.clear());
    }

    fn get_text(&self, _: WebView, request: StringRequest) {
        let kept = || self.views.as_ref().and_then(|v| v.clips.latest());
        match system_clipboard(|c| c.get_text()).or_else(kept) {
            Some(text) => request.success(text),
            None => request.failure("the clipboard holds no text".into()),
        }
    }

    fn set_text(&self, _: WebView, text: String) {
        if let Some(views) = &self.views {
            views.clips.remember(&text);
            views.captures.copied(None);
        }
        system_clipboard(|c| c.set_text(text));
    }
}

/// The clipboard shared with the other windows. Where there is none (no
/// display server that has one), Hubio's own.
fn system_clipboard<T>(
    act: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Option<T> {
    thread_local! {
        static CLIPBOARD: RefCell<Option<arboard::Clipboard>> = const { RefCell::new(None) };
    }
    CLIPBOARD.with_borrow_mut(|c| {
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        act(c.as_mut()?).ok()
    })
}

/// Préférences expérimentales de Servo 0.9 activées par Hubio : la liste de
/// servoshell (`EXPERIMENTAL_PREFS`), moins `dom_async_clipboard_enabled`,
/// `dom_entries_api_enabled`, `dom_navigator_protocol_handlers_enabled`,
/// `dom_notification_enabled`, `dom_permissions_enabled` et
/// `dom_webgpu_enabled` (voir l'appel), et `dom_webgl2_enabled` (code GPU
/// encore jeune, exposé à toute page sans bac à sable). À revoir à chaque
/// version de Servo : un nom inconnu fait paniquer `set_value` au démarrage
/// (test `experimental_prefs_exist`).
const SERVO_EXPERIMENTAL_PREFS: &[&str] = &[
    "dom_exec_command_enabled",
    "dom_fontface_enabled",
    "dom_offscreen_canvas_enabled",
    "dom_sanitizer_enabled",
    "dom_storage_manager_api_enabled",
    "layout_css_aspect_ratio_enabled",
    "layout_css_backdrop_filter_enabled",
    "layout_css_columns_enabled",
    "layout_css_container_queries_enabled",
    "layout_css_ellipse_corners_enabled",
    "layout_css_font_variations_enabled",
    "layout_css_writing_mode_enabled",
];

/// La combinaison d'une touche appuyée, pour les raccourcis de l'OS. La
/// touche est lue sans les modificateurs (avec Ctrl+Alt, AltGr sur un
/// clavier français, T donnerait « ŧ ») ; à défaut (les chiffres d'un
/// clavier AZERTY), sa place sur un clavier QWERTY.
fn combo_of(event: &winit::event::KeyEvent, m: ModifiersState) -> Option<Combo> {
    use winit::keyboard::{KeyCode, PhysicalKey};
    let named = match event.key_without_modifiers() {
        WinitKey::Named(n) => match n {
            WinitNamedKey::Space => Some("Space".to_owned()),
            WinitNamedKey::Tab => Some("Tab".to_owned()),
            WinitNamedKey::Escape => Some("Escape".to_owned()),
            WinitNamedKey::Enter => Some("Enter".to_owned()),
            WinitNamedKey::ArrowLeft => Some("Left".to_owned()),
            WinitNamedKey::ArrowRight => Some("Right".to_owned()),
            WinitNamedKey::PrintScreen => Some("Print".to_owned()),
            other => {
                let text = format!("{other:?}");
                text.strip_prefix('F')
                    .and_then(|n| n.parse::<u8>().ok())
                    .map(|_| text.clone())
            }
        },
        WinitKey::Character(c) => Some(c.to_string()),
        _ => None,
    };
    let make = |key: &str| {
        Combo::new(
            m.control_key(),
            m.alt_key(),
            m.shift_key(),
            m.super_key(),
            key,
        )
    };
    if let Some(combo) = named.as_deref().and_then(make) {
        return Some(combo);
    }
    let PhysicalKey::Code(code) = event.physical_key else {
        return None;
    };
    let code = match code {
        KeyCode::Digit0 => "0",
        KeyCode::Digit1 => "1",
        KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3",
        KeyCode::Digit4 => "4",
        KeyCode::Digit5 => "5",
        KeyCode::Digit6 => "6",
        KeyCode::Digit7 => "7",
        KeyCode::Digit8 => "8",
        KeyCode::Digit9 => "9",
        KeyCode::Comma => "Comma",
        KeyCode::Period => "Period",
        KeyCode::Slash => "Slash",
        KeyCode::Semicolon => "Semicolon",
        KeyCode::Minus => "Minus",
        KeyCode::Equal => "Equal",
        _ => return None,
    };
    make(code)
}

fn convert_modifiers(m: ModifiersState) -> Modifiers {
    let mut out = Modifiers::empty();
    out.set(Modifiers::SHIFT, m.shift_key());
    out.set(Modifiers::CONTROL, m.control_key());
    out.set(Modifiers::ALT, m.alt_key());
    out.set(Modifiers::META, m.super_key());
    out
}

/// What a key of the keyboard asks of the machine itself.
fn machine_key(key: &WinitKey) -> Option<&'static str> {
    match key {
        WinitKey::Named(WinitNamedKey::AudioVolumeUp) => Some("louder"),
        WinitKey::Named(WinitNamedKey::AudioVolumeDown) => Some("quieter"),
        WinitKey::Named(WinitNamedKey::AudioVolumeMute) => Some("mute"),
        WinitKey::Named(WinitNamedKey::BrightnessUp) => Some("brighter"),
        WinitKey::Named(WinitNamedKey::BrightnessDown) => Some("dimmer"),
        _ => None,
    }
}

/// The key a page receives. winit and Servo both name keys as the W3C does,
/// so the name is enough: function keys, PageUp or Insert get through too.
fn convert_key(key: &WinitKey) -> Option<Key> {
    match key {
        WinitKey::Character(c) => Some(Key::Character(c.to_string())),
        WinitKey::Named(WinitNamedKey::Space) => Some(Key::Character(" ".into())),
        // Super belongs to the OS.
        WinitKey::Named(WinitNamedKey::Super | WinitNamedKey::Meta) => None,
        WinitKey::Named(named) => format!("{named:?}")
            .parse::<NamedKey>()
            .ok()
            .map(Key::Named),
        _ => None,
    }
}

/// Injecté dans les apps Web : ce qui manque à Servo (0.8 et 0.9) et casse de grands
/// sites. `document.all` n'existe pas dans Servo, il vaut donc `undefined` ;
/// les navigateurs en font un objet « presque undefined » (falsy, mais
/// `document.all !== undefined`). Le nettoyeur de valeurs de YouTube (Resin)
/// compare `valeur === document.all` : sous Servo, toute liaison `undefined`
/// devenait « zClosurez », ce qui cachait les résultats de recherche et les
/// icônes (`hidden="zClosurez"`). `NaN` est falsy comme `document.all` et
/// n'est égal à rien, pas même à `undefined`.
const WEB_COMPAT_SCRIPT: &str = r#"(() => {
  if (document.all === undefined) {
    Object.defineProperty(Document.prototype, 'all', { configurable: true, get: () => NaN });
  }
  // A page that accepts the dark theme (`color-scheme`, by CSS or `<meta>`)
  // and paints no background relies on a dark canvas; Servo's is always
  // white, under light text.
  const canvas = () => {
    const root = document.documentElement;
    if (!root || !document.body || !matchMedia('(prefers-color-scheme: dark)').matches) return;
    const body = getComputedStyle(document.body);
    const text = (body.color.match(/\d+/g) || []).slice(0, 3).map(Number);
    const bare = (s) => s.backgroundImage === 'none' && /^(transparent|rgba\(.*, 0\))$/.test(s.backgroundColor);
    if (Math.min(...text) > 150 && bare(getComputedStyle(root)) && bare(body)) {
      root.style.backgroundColor = '#121212';
    }
  };
  addEventListener('DOMContentLoaded', canvas);
  addEventListener('load', canvas);
  // Servo opens the list of a `<select>` on `mousedown`, then closes it when
  // the focus that follows arrives: focused first, it stays open.
  const listOf = (e) => {
    const s = e.target instanceof Element && e.target.closest('select');
    return s && !s.disabled ? s : null;
  };
  addEventListener('mousedown', (e) => {
    if (e.isTrusted && e.button === 0) listOf(e)?.focus();
  }, true);
  // A link with the middle button, or Ctrl held: in a page of its own.
  const link = (e) => e.target instanceof Element && e.target.closest('a[href]');
  let pressed = null;
  addEventListener('mousedown', (e) => {
    pressed = e.button === 1 && link(e);
  }, true);
  addEventListener('mouseup', (e) => {
    const a = e.isTrusted && e.button === 1 && link(e);
    if (a && a === pressed && /^https?:$/.test(a.protocol)) window.open(a.href, '_blank');
    pressed = null;
  }, true);
  addEventListener('click', (e) => {
    const a = e.isTrusted && !e.defaultPrevented && e.ctrlKey && link(e);
    if (!a || !/^https?:$/.test(a.protocol) || a.hasAttribute('download')) return;
    e.preventDefault();
    window.open(a.href, '_blank');
  });
  // The arrows choose, as everywhere; Servo has no key for a list.
  addEventListener('keydown', (e) => {
    const s = listOf(e);
    if (!s || s.multiple || e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return;
    const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!by) return;
    e.preventDefault();
    const off = (o) => o.disabled || o.hidden || o.parentElement?.disabled;
    let i = s.selectedIndex + by;
    while (s.options[i] && off(s.options[i])) i += by;
    if (!s.options[i]) return;
    s.selectedIndex = i;
    s.dispatchEvent(new Event('input', { bubbles: true }));
    s.dispatchEvent(new Event('change', { bubbles: true }));
  });
})();"#;

/// Avec `HUBIO_CONSOLE=1` seulement : Servo n'affiche d'une erreur passée à
/// `console.error` que « Error at <lieu> » ; ce script y ajoute son message
/// et sa pile, et signale les erreurs et rejets non rattrapés.
const CONSOLE_DETAIL_SCRIPT: &str = r#"(() => {
  const detail = (v) => v instanceof Error
    ? `${v.name}: ${v.message}\n${v.stack || ''}`
    : v;
  for (const level of ['error', 'warn']) {
    const original = console[level].bind(console);
    console[level] = (...args) => original(...args.map(detail));
  }
  addEventListener('error', (e) =>
    console.error('non rattrapée :', e.error || e.message, `${e.filename}:${e.lineno}`));
  addEventListener('unhandledrejection', (e) =>
    console.error('promesse rejetée :', e.reason));
})();"#;

/// In the pages of Hubio and its apps: tells the shell the errors the page did
/// not catch ([`APP_ERROR`]).
const APP_ERROR_SCRIPT: &str = r#"(() => {
  const say = (e, where) => {
    const at = where || /(\/[\w.-]+\.m?js:\d+)/.exec(e && e.stack || '')?.[1] || '';
    const text = e instanceof Error ? `${e.name}: ${e.message}` : String(e);
    console.error('hubio-app-error ' + text + (at ? ` (${at.split('/').pop()})` : ''));
  };
  addEventListener('error', (e) =>
    say(e.error || e.message, e.filename ? `${e.filename}:${e.lineno}` : ''));
  addEventListener('unhandledrejection', (e) => say(e.reason));
})();"#;
const APP_ERROR: &str = "hubio-app-error ";

/// In every page: `<a download>` and its name, which the engine tells its
/// embedder nothing of. The next navigation is that file ([`NAMED_FILE`]).
const DOWNLOAD_SCRIPT: &str = r#"(() => {
  const say = console.info.bind(console);
  let last = '';
  const mark = (a) => {
    if (!a.hasAttribute('download') || !a.href) return false;
    const local = /^(blob|data):/.test(a.href);
    // From elsewhere, that site decides (as in every browser).
    if (!local && a.origin !== location.origin) return false;
    last = a.href;
    say('hubio-download ' + a.getAttribute('download'));
    return true;
  };
  addEventListener('click', (e) => {
    const a = e.target instanceof Element && e.target.closest('a[download]');
    if (a && !e.defaultPrevented) mark(a);
  });
  // The engine has no `a.download`: pages that set it mean the attribute.
  for (const kind of [HTMLAnchorElement, HTMLAreaElement])
    if (!('download' in kind.prototype))
      Object.defineProperty(kind.prototype, 'download', {
        get() {
          return this.getAttribute('download') || '';
        },
        set(name) {
          this.setAttribute('download', name);
        },
        configurable: true,
        enumerable: true
      });
  // A link made by a script, clicked without ever being in the page: the
  // engine doesn't follow those.
  const { click, dispatchEvent } = HTMLAnchorElement.prototype;
  const go = (a) => mark(a) && location.assign(a.href);
  HTMLAnchorElement.prototype.click = function () {
    return this.isConnected || !go(this) ? click.call(this) : undefined;
  };
  HTMLAnchorElement.prototype.dispatchEvent = function (e) {
    const done = dispatchEvent.call(this, e);
    if (done && e.type === 'click' && !this.isConnected) go(this);
    return done;
  };
  // Often given back at once: the file is still being read.
  const revoke = URL.revokeObjectURL.bind(URL);
  URL.revokeObjectURL = (u) => (String(u) === last ? setTimeout(revoke, 20000, u) : revoke(u));
})();"#;
const NAMED_FILE: &str = "hubio-download ";
/// Windows of pages waiting for their address.
const MAX_OPENED: usize = 4;
/// Finds words in a page: a function of the words and where to go.
const FIND_SCRIPT: &str = include_str!("find.js");
/// Reading mode.
const READER_SCRIPT: &str = include_str!("reader.js");

/// A page at this size, in percent.
fn size_page(page: &WebView, percent: u16) {
    let zoom = f32::from(percent) / 100.0;
    if (page.page_zoom() - zoom).abs() > 0.001 {
        page.set_page_zoom(zoom);
    }
}

/// An icon as Servo gives it, in the pixels the shell writes.
fn pixels(icon: &servo::Image) -> Option<image::RgbaImage> {
    use servo::PixelFormat;
    let data = icon.data();
    let rgba: Vec<u8> = match icon.format {
        PixelFormat::RGBA8 => data.to_vec(),
        PixelFormat::BGRA8 => data
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect(),
        PixelFormat::RGB8 => data
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        PixelFormat::K8 => data.iter().flat_map(|k| [*k, *k, *k, 255]).collect(),
        PixelFormat::KA8 => data
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
    };
    image::RgbaImage::from_raw(icon.width, icon.height, rgba)
}

impl ViewDelegate {
    /// Si cette vue est la visite, note ce que sa page est devenue.
    fn update_visit(&self, f: impl FnOnce(&mut Visit)) {
        if let (true, Some(id), Some(views)) = (self.visit, self.view, &self.views) {
            views.update_visit(id, f);
        }
    }

    /// If this view is a Web page of a Web tab, notes what it became.
    fn update_page(&self, f: impl FnOnce(&mut WebPage)) {
        if let (true, Some(id), Some(views)) = (self.page, self.view, &self.views) {
            views.update_page(id, f);
        }
    }
}

/// Notes a change of the page in the visit or the Web page this view is
/// (both have the same fields).
macro_rules! track {
    ($delegate:expr, |$p:ident| $body:expr) => {{
        $delegate.update_visit(|$p| $body);
        $delegate.update_page(|$p| $body);
    }};
}

/// The files the pages give go to the user's Downloads folder
/// (crate::downloads).
fn take_files(bridge: Arc<Bridge>, views: Arc<Views>) {
    use net::downloads::{Offer, Piece, set_taker};
    crate::session::set_prover(net::proofs::proven);
    set_taker(move |offer: Offer| {
        let view = views.downloads.view_of(&format!("{:?}", offer.webview?))?;
        let named = views.downloads.take_name(view);
        let headers = crate::downloads::Headers {
            url: &offer.url,
            content_type: offer.content_type.as_deref(),
            disposition: offer.disposition.as_deref(),
        };
        let mut wanted = crate::downloads::wanted(&headers, named.as_deref())?;
        if Bridge::is_hubio_url(offer.url.trim_start_matches("blob:")) {
            wanted.from = views.name_of(view).unwrap_or_default();
        }
        let may = views.downloads.may_give(view);
        // It opens by itself only as the answer to a click.
        wanted.read &= may == Some(true);
        let id = views.downloads.start(&wanted, offer.length);
        // The engine waits when the core is slower than the network.
        let (sink, mut pieces) = tokio::sync::mpsc::channel(64);
        if may.is_none() {
            let why = "a page gives a file when one clicks in it, not by itself".to_owned();
            views.downloads.finish(id, Err(why));
            return Some(sink);
        }
        bridge.receive(Arc::clone(&views), id, wanted, move || {
            match pieces.blocking_recv() {
                Some(Piece::Bytes(bytes)) => Ok(Some(bytes.to_vec())),
                Some(Piece::Done) => Ok(None),
                Some(Piece::Failed(why)) => Err(why),
                None => Err("cut short".into()),
            }
        });
        Some(sink)
    });
}

/// A window a page asked for: only there to learn its address.
struct OpenedWindow {
    view: u64,
    views: Arc<Views>,
}

impl WebViewDelegate for OpenedWindow {
    fn request_navigation(&self, _: WebView, request: NavigationRequest) {
        let url = request.url.to_string();
        if url.starts_with("about:") {
            return request.allow();
        }
        request.deny();
        self.views.open_link(self.view, &url, false);
        self.views.command(ViewCommand::DropOpened);
    }

    /// Nothing is loaded for it.
    fn load_web_resource(&self, _: WebView, load: WebResourceLoad) {
        if !load.request().url.as_str().starts_with("about:") {
            answer_load(load, crate::bridge::BridgeResponse::forbidden("not shown"));
        }
    }
}

/// Puts on the window the cursor a page asks for (a hand on a link, a bar on
/// text).
fn show_cursor(window: &Window, cursor: servo::Cursor) {
    let icon = cursor_icon(cursor);
    if let Some(icon) = icon {
        window.set_cursor(icon);
    }
    window.set_cursor_visible(icon.is_some());
}

/// The same cursor for winit; `None` when the page hides it.
fn cursor_icon(cursor: servo::Cursor) -> Option<CursorIcon> {
    use servo::Cursor;
    Some(match cursor {
        Cursor::None => return None,
        Cursor::Default => CursorIcon::Default,
        Cursor::Pointer => CursorIcon::Pointer,
        Cursor::ContextMenu => CursorIcon::ContextMenu,
        Cursor::Help => CursorIcon::Help,
        Cursor::Progress => CursorIcon::Progress,
        Cursor::Wait => CursorIcon::Wait,
        Cursor::Cell => CursorIcon::Cell,
        Cursor::Crosshair => CursorIcon::Crosshair,
        Cursor::Text => CursorIcon::Text,
        Cursor::VerticalText => CursorIcon::VerticalText,
        Cursor::Alias => CursorIcon::Alias,
        Cursor::Copy => CursorIcon::Copy,
        Cursor::Move => CursorIcon::Move,
        Cursor::NoDrop => CursorIcon::NoDrop,
        Cursor::NotAllowed => CursorIcon::NotAllowed,
        Cursor::Grab => CursorIcon::Grab,
        Cursor::Grabbing => CursorIcon::Grabbing,
        Cursor::EResize => CursorIcon::EResize,
        Cursor::NResize => CursorIcon::NResize,
        Cursor::NeResize => CursorIcon::NeResize,
        Cursor::NwResize => CursorIcon::NwResize,
        Cursor::SResize => CursorIcon::SResize,
        Cursor::SeResize => CursorIcon::SeResize,
        Cursor::SwResize => CursorIcon::SwResize,
        Cursor::WResize => CursorIcon::WResize,
        Cursor::EwResize => CursorIcon::EwResize,
        Cursor::NsResize => CursorIcon::NsResize,
        Cursor::NeswResize => CursorIcon::NeswResize,
        Cursor::NwseResize => CursorIcon::NwseResize,
        Cursor::ColResize => CursorIcon::ColResize,
        Cursor::RowResize => CursorIcon::RowResize,
        Cursor::AllScroll => CursorIcon::AllScroll,
        Cursor::ZoomIn => CursorIcon::ZoomIn,
        Cursor::ZoomOut => CursorIcon::ZoomOut,
    })
}

impl WebViewDelegate for ViewDelegate {
    /// La console des pages (`console.log`, erreurs JS) sur la sortie
    /// d'erreur, avec `HUBIO_CONSOLE=1` : sans outils de développement dans
    /// Servo, c'est le seul moyen de voir pourquoi une page ne réagit pas.
    fn show_console_message(&self, _: WebView, level: servo::ConsoleLogLevel, message: String) {
        if std::env::var_os("HUBIO_CONSOLE").is_some() {
            eprintln!("hubio-shell : console {level:?} : {message}");
        }
        if let (Some(text), Some(id), Some(views), false) = (
            message.trim_start().strip_prefix(APP_ERROR),
            self.view,
            &self.views,
            self.bridge.is_web(),
        ) {
            views.note_error(id, text);
        }
        if let (Some(name), Some(id), Some(views)) =
            (message.strip_prefix(NAMED_FILE), self.view, &self.views)
        {
            views.downloads.name_next(id, name);
        }
    }

    /// La visite a changé de page : le bandeau de l'accueil dit chez qui
    /// l'on est d'après cette adresse (celle du cadre principal), jamais
    /// d'après ce que la page affiche.
    fn notify_url_changed(&self, page: WebView, mut url: Url) {
        // A name and password in the address stay between the engine and the
        // site: never on screen, nor in the list of pages.
        let _ = url.set_username("");
        let _ = url.set_password(None);
        if let (true, Some(views)) = (self.bridge.is_web(), &self.views) {
            size_page(&page, views.sites.zoom(url.as_str()));
        }
        // La page est là : c'est maintenant, et seulement maintenant, que
        // le bandeau nomme son site.
        track!(self, |v| {
            // Another document: its title is not there yet.
            if v.url.split('#').next() != url.as_str().split('#').next() && v.loading {
                v.title = None;
            }
            v.url = url.to_string();
            v.pending = None;
        });
    }

    fn notify_page_title_changed(&self, _: WebView, title: Option<String>) {
        track!(self, |v| v.title =
            title.clone().filter(|t| !t.trim().is_empty()));
    }

    fn notify_favicon_changed(&self, page: WebView) {
        // A visit leaves nothing, its icon either.
        let Some(views) = self.views.as_ref().filter(|_| self.page) else {
            return;
        };
        let host = page
            .url()
            .and_then(|url| hubio_manifest::web::visit_host(url.as_str()));
        let icon = page.favicon().and_then(|icon| pixels(&icon));
        if let (Some(host), Some(icon)) = (host, icon) {
            views.sites.set_icon(&host, icon);
        }
    }

    fn notify_history_changed(&self, _: WebView, entries: Vec<Url>, current: usize) {
        track!(self, |v| {
            v.can_go_back = current > 0;
            v.can_go_forward = current + 1 < entries.len();
        });
    }

    fn notify_load_status_changed(&self, _: WebView, status: servo::LoadStatus) {
        if status == servo::LoadStatus::Started
            && let Some(views) = &self.views
        {
            match self.view {
                // Loaded again, a page is whole: out of reading mode.
                Some(id) => views.command(ViewCommand::TellHome {
                    function: "__hubioReader",
                    value: serde_json::json!({"view": id, "on": false, "none": false}),
                    keyboard: false,
                }),
                None => self.asks.close_all(),
            }
        }
        track!(self, |v| {
            v.loading = !matches!(
                status,
                servo::LoadStatus::Complete | servo::LoadStatus::Stopped
            );
            if matches!(status, servo::LoadStatus::Started) {
                v.loads += 1;
            }
            // Une demande qui n'a pas abouti (réponse sans page) n'est plus
            // en attente.
            if !v.loading {
                v.pending = None;
            }
        });
    }

    fn show_embedder_control(&self, _: WebView, control: servo::EmbedderControl) {
        let Some(views) = &self.views else {
            return;
        };
        let view = self.view.unwrap_or(0);
        if let Some(told) = self.asks.take(view, self.bridge.is_web(), control) {
            views.command(ViewCommand::PageAsk {
                view: told.view,
                ask: told.ask,
                at: told.at,
            });
        }
    }

    fn hide_embedder_control(&self, _: WebView, control: servo::EmbedderControlId) {
        if let (Some(id), Some(views)) = (self.asks.gone(control), &self.views) {
            views.command(ViewCommand::PageAskGone(id));
        }
    }

    /// The server asks for a name and a password (never a proxy: that is the
    /// machine's own affair).
    fn request_authentication(&self, _: WebView, request: servo::AuthenticationRequest) {
        if let (Some(view), Some(views), false) = (self.view, &self.views, request.for_proxy()) {
            let told = self.asks.sign_in(view, request);
            views.command(ViewCommand::PageAsk {
                view: told.view,
                ask: told.ask,
                at: told.at,
            });
        }
    }

    /// `target=_blank`, `window.open()`: Servo asks for a window, and only
    /// then says for which address. That window is never shown: its address
    /// opens as a page of Hubio.
    fn request_create_new(&self, parent: WebView, request: servo::CreateNewWebViewRequest) {
        let (Some(view), Some(views)) = (self.view, &self.views) else {
            return;
        };
        // A page left alone opens nothing, and never many at once.
        if !views.just_clicked(view) {
            return;
        }
        if self.asks.opened.borrow().len() >= MAX_OPENED {
            return views.command(ViewCommand::DropOpened);
        }
        let opened = request
            .builder(parent.rendering_context())
            .delegate(Rc::new(OpenedWindow {
                view,
                views: Arc::clone(views),
            }))
            .build();
        opened.hide();
        self.asks.opened.borrow_mut().push(opened);
    }

    fn notify_cursor_changed(&self, _: WebView, cursor: servo::Cursor) {
        let me = self.view.map_or(Target::Home, Target::App);
        if self.hovered.get() == me
            && let Some(window) = self.window.upgrade()
        {
            show_cursor(&window, cursor);
        }
    }

    fn notify_new_frame_ready(&self, _: WebView) {
        if let Some(window) = self.window.upgrade() {
            window.request_redraw();
        }
    }

    /// `window.close()` dans une app : sa vue se ferme.
    fn notify_closed(&self, _: WebView) {
        if let (Some(id), Some(views)) = (self.view, &self.views) {
            views.close(id);
        }
    }

    /// Le processus de contenu d'une page a planté : l'app est fermée (les
    /// autres continuent) ; l'accueil est rechargé.
    fn notify_crashed(&self, webview: WebView, reason: String, _: Option<String>) {
        match (self.view, &self.views) {
            (Some(id), Some(views)) => {
                eprintln!("hubio-shell: the app of view {id} crashed, closed: {reason}");
                views.close(id);
            }
            _ if let Some(id) = self.draft.clone() => {
                eprintln!("hubio-shell: the page of a widget draft crashed: {reason}");
                let bridge = Arc::clone(&self.bridge);
                std::thread::spawn(move || bridge.draft_drawn(&id, None));
            }
            (_, views) => {
                eprintln!("hubio-shell: the home screen crashed, reloading: {reason}");
                if let Some(views) = views {
                    views.set_overlay(None);
                }
                webview.reload();
            }
        }
    }

    /// Une page ne quitte pas son domaine : l'accueil reste dans `hubio://`,
    /// une app dans ses propres fichiers (`hubio://app/<id>/`), une app Web
    /// dans ses domaines accordés.
    fn request_navigation(&self, _: WebView, request: NavigationRequest) {
        let url = request.url.as_str();
        let file = (url.starts_with("blob:") || url.starts_with("data:"))
            && matches!((self.view, &self.views), (Some(id), Some(v)) if v.downloads.let_through(id));
        let allowed = match self.bridge.window_identity() {
            // Never shown: taken as a file (`take_files`).
            _ if file => true,
            // Une app Web : toute page https (un cadre intégré peut venir
            // d'ailleurs) ; le cadre principal est borné à ses domaines au
            // chargement (load_web_resource), redirections comprises.
            _ if self.bridge.is_web() => {
                self.bridge.web_allows_resource(url)
                    || url == "about:blank"
                    || url == "about:srcdoc"
            }
            _ if !Bridge::is_hubio_url(url) => false,
            // The user's files are pictures in a page, never a page: an SVG
            // could carry a script.
            _ if url.starts_with("hubio://file/") => false,
            _ if self.view.is_none() && self.views.is_some() => true,
            (_, app_id) => url.starts_with(&format!("hubio://app/{app_id}/")),
        };
        if allowed {
            request.allow();
        } else {
            // A link in a document of the user: a visit, if they clicked it.
            let visited = self.bridge.opens_links()
                && matches!((self.view, &self.views), (Some(id), Some(v)) if v.visit_from_app(id, url).is_some());
            if !visited {
                eprintln!("hubio-shell: navigation refused to {}", short_url(url));
            }
            request.deny();
        }
    }

    fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
        let url = load.request().url.as_str().to_owned();
        // "Continue anyway", on the engine's page about a bad certificate:
        // for the host of that page and the certificate it showed. Any other
        // page that asks has a valid one, or was gone on with already.
        if url == "chrome:allowcert" && self.bridge.is_web() {
            if let Some(host) = webview.url().and_then(|u| u.host_str().map(str::to_owned)) {
                net::proofs::accept(&host);
            }
            return answer_load(load, crate::bridge::BridgeResponse::forbidden("noted"));
        }
        // A file of the user is drawn in a page or fetched by it, never a
        // document of its own (a frame, an object).
        if url.starts_with("hubio://file/")
            && !matches!(load.request().destination.as_str(), "" | "image")
        {
            return answer_load(
                load,
                crate::bridge::BridgeResponse::forbidden("a file is not a page"),
            );
        }
        // What needs the core is answered later: the interface keeps moving.
        if Bridge::is_hubio_url(&url)
            && let Some(lane) = self.bridge.lane(&url)
        {
            DEFERRED.with(|d| {
                d.get().expect("set before the first view").start(
                    lane,
                    Arc::clone(&self.bridge),
                    load,
                );
            });
            return;
        }
        // Le shell n'affiche que des pages de Hubio : pas de Web tiers (ni
        // page, ni image, ni fetch), refusé ici plutôt que laissé au réseau.
        // Les adresses locales (`data:`, `blob:`, `about:`) restent à Servo :
        // il dessine les SVG en ligne par des `data:`.
        let answer = if self.bridge.is_web() && !Bridge::is_hubio_url(&url) {
            // Une app Web, comme un navigateur : la page (cadre principal)
            // seulement sur ses domaines accordés ; ses ressources (images,
            // scripts, vidéos, requêtes, cadres intégrés) depuis toute
            // adresse https à nom de domaine. Les adresses hubio:// passent
            // par son pont, qui les refuse toutes.
            let request = load.request();
            let allowed = if request.is_for_main_frame {
                self.bridge.web_allows(&url)
            } else {
                self.bridge.web_allows_resource(&url)
            };
            if allowed
                || ["data:", "blob:", "about:"]
                    .iter()
                    .any(|s| url.starts_with(s))
            {
                // Une visite retient chaque site contacté (page ou
                // ressource) : sa boîte est vidée à la fermeture.
                if let (true, Some(id), Some(views), Some(host)) = (
                    self.visit || self.page,
                    self.view,
                    &self.views,
                    hubio_manifest::web::url_host(&url),
                ) {
                    views.visit_saw(id, &host);
                }
                return;
            }
            eprintln!("hubio-shell: web page, load refused: {}", short_url(&url));
            // Un lien d'une app Web vers un autre site, cliqué par
            // l'utilisateur : il s'ouvre en visite par-dessus l'app, qui
            // reste sur sa page.
            // Seulement sur un clic récent de l'utilisateur dans cette
            // app : un script ou une redirection n'ouvrent rien.
            if request.is_for_main_frame
                && !self.visit
                && !self.page
                && let (Some(views), Some(app)) = (&self.views, self.view)
            {
                views.visit_from_app(app, &url);
            }
            if request.is_for_main_frame {
                // Un lien vers un autre site : 204, Servo abandonne la
                // navigation et la page reste (un 403 remplacerait l'app
                // par une page d'erreur sans retour).
                crate::bridge::BridgeResponse {
                    status: 204,
                    content_type: "text/plain",
                    body: Vec::new(),
                }
            } else {
                crate::bridge::BridgeResponse::forbidden("domain not granted to this app")
            }
        } else if Bridge::is_hubio_url(&url) {
            // Le pont de cette WebView : l'accueil, ou l'app qu'elle affiche.
            self.bridge.handle(&url)
        } else if ["data:", "blob:", "about:"]
            .iter()
            .any(|s| url.starts_with(s))
        {
            return;
        } else {
            crate::bridge::BridgeResponse::forbidden("no third-party web in the shell")
        };
        answer_load(load, answer);
    }
}

thread_local! {
    /// The calls to the core under way (the engine's thread only).
    static DEFERRED: std::cell::OnceCell<super::deferred::Deferred> =
        const { std::cell::OnceCell::new() };
}

/// Gives the page the answer to one of its `hubio://` requests.
fn answer_load(load: WebResourceLoad, answer: crate::bridge::BridgeResponse) {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(answer.content_type));
    // Les modules JavaScript (SvelteKit) sont chargés en mode CORS, et
    // l'origine d'un schéma hubio:// est opaque : on autorise explicitement.
    headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    // Une réponse du cœur ne se garde jamais en cache : la même adresse
    // (`hubio://api/fs_list?…`) doit relire les fichiers, et une
    // écriture doit toujours atteindre le cœur.
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if answer.content_type == "image/svg+xml" {
        // Opened as a page all the same, it would run nothing.
        headers.insert(
            CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox; script-src 'none'"),
        );
    }
    let response = WebResourceResponse::new(load.request().url.clone().into_url())
        .headers(headers)
        .status_code(
            StatusCode::from_u16(answer.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        );
    let mut intercepted = load.intercept(response);
    intercepted.send_body_data(answer.body);
    intercepted.finish();
}

enum App {
    Initial {
        waker: Waker,
        start_url: Url,
        bridge: Arc<Bridge>,
    },
    Running(Rc<State>),
    /// L'affichage n'a pas pu démarrer ; la boucle s'arrête avec ce motif.
    Failed(String),
    /// La fenêtre a été fermée et Servo arrêté.
    Closed,
}

impl ApplicationHandler<WakerEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let App::Initial {
            waker,
            start_url,
            bridge,
        } = self
        else {
            return;
        };
        let setup = || -> Result<(Window, WindowRenderingContext), String> {
            let display = event_loop
                .display_handle()
                .map_err(|e| format!("no display: {e}"))?;
            // Titre et app_id : le compositeur s'en sert pour le basculeur.
            let (title, app_id) = bridge.window_identity();
            let attributes = Window::default_attributes().with_title(title);
            let attributes = if prefer_x11() {
                X11Attributes::with_name(attributes, &app_id, &app_id)
            } else {
                WaylandAttributes::with_name(attributes, &app_id, "")
            };
            let window = event_loop
                .create_window(attributes)
                .map_err(|e| format!("cannot create the window: {e}"))?;
            // On X11, winit gives a new window no cursor of its own: it has
            // the one of the desktop, and there may be none (WSLg). Showing
            // it again is what sets the arrow.
            window.set_cursor_visible(false);
            window.set_cursor_visible(true);
            let handle = window
                .window_handle()
                .map_err(|e| format!("window unusable: {e}"))?;
            let context = WindowRenderingContext::new(display, handle, window.inner_size())
                .map_err(|e| format!("cannot create the OpenGL/EGL context: {e:?}"))?;
            context
                .make_current()
                .map_err(|e| format!("OpenGL/EGL context unusable: {e:?}"))?;
            Ok((window, context))
        };
        let (window, rendering_context) = match setup() {
            Ok(ok) => ok,
            Err(reason) => {
                *self = App::Failed(reason);
                event_loop.exit();
                return;
            }
        };
        let rendering_context = Rc::new(rendering_context);
        // Une app = un processus de contenu, sauf HUBIO_SERVO_SINGLE_PROCESS=1.
        let opts = Opts {
            multiprocess: std::env::var_os("HUBIO_SERVO_SINGLE_PROCESS").is_none(),
            // Les autorités de certification de la machine, si elle en
            // désigne (SSL_CERT_FILE), pour les apps Web.
            certificate_path: std::env::var("SSL_CERT_FILE")
                .ok()
                .filter(|p| !p.is_empty()),
            // Cookies and site storage kept between runs (`--web-data`):
            // kept pages and Web apps stay signed in after a restart. What
            // nothing keeps is forgotten at start (`forget_unkept`).
            config_dir: bridge.web_data().and_then(|dir| {
                std::fs::create_dir_all(dir)
                    .map_err(|e| eprintln!("hubio-shell: {}: {e}", dir.display()))
                    .ok()?;
                Some(dir.to_path_buf())
            }),
            ..Opts::default()
        };
        // Le mandataire HTTP(S) de la machine (HTTPS_PROXY…) : Servo le lit
        // lui-même dans ses préférences par défaut.
        // Fonctions du Web que Servo 0.8 gardait derrière une préférence et
        // dont les grands sites ne se passent pas : sans IntersectionObserver,
        // YouTube et Spotify plantent en boucle et n'affichent rien.
        let mut preferences = servo::Preferences {
            dom_intersection_observer_enabled: true,
            dom_indexeddb_enabled: true,
            ..servo::Preferences::default()
        };
        // Les fonctions « expérimentales » de Servo, celles qu'active
        // `--enable-experimental-web-platform-features` dans servoshell
        // (Google Docs en a besoin depuis 0.9), sauf celles qui touchent à
        // l'OS ou à l'utilisateur et que Hubio doit d'abord encadrer par un
        // droit : presse-papiers, notifications, permissions, gestionnaires
        // de protocoles, dossiers déposés. WebGPU et WebGL 2 restent coupés
        // (accès au GPU, code encore jeune). Désactivables d'un coup par
        // HUBIO_SERVO_NO_EXPERIMENTAL=1 pour comparer.
        if std::env::var_os("HUBIO_SERVO_NO_EXPERIMENTAL").is_none() {
            for pref in SERVO_EXPERIMENTAL_PREFS {
                preferences.set_value(pref, servo::PrefValue::Bool(true));
            }
        }
        let servo = ServoBuilder::default()
            .opts(opts)
            .preferences(preferences)
            .event_loop_waker(Box::new(waker.clone()))
            .build();
        servo.setup_logging();
        // Les requêtes qui ne viennent d'aucune page (navigator.sendBeacon,
        // rapports CSP et Reporting) arrivent ici et non au délégué d'une
        // WebView : sans ce refus, elles partiraient au réseau, depuis une
        // app comme depuis une app Web.
        servo.set_delegate(Rc::new(NoOrphanLoads));

        let proxy = waker.0.clone();
        let _ = DEFERRED.with(|d| {
            d.set(super::deferred::Deferred::new(move || {
                let _ = proxy.send_event(WakerEvent::Spin);
            }))
        });
        let views = bridge.views();
        if let Some(views) = &views {
            let proxy = waker.0.clone();
            views.set_waker(move || {
                let _ = proxy.send_event(WakerEvent::Spin);
            });
            // Servo ne dit rien quand un processus de contenu meurt (pile
            // débordée, tué par le système) : sa page resterait une image
            // figée. On surveille donc le nombre de processus fils vivants ;
            // dès qu'il baisse, le moteur vérifie ses pages.
            let watched = Arc::clone(views);
            std::thread::spawn(move || {
                let mut before = live_children();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    let now = live_children();
                    if now < before {
                        watched.probe_views();
                    }
                    before = now;
                }
            });
        }
        if let Some(views) = &views {
            take_files(Arc::clone(&bridge), Arc::clone(views));
            if let Some(dir) = bridge.web_data() {
                views.sites.open(dir.to_path_buf());
            }
        }
        let size = window.inner_size();
        let scale = choose_scale(&window);
        if let Some(views) = &views {
            views.set_auto_scale((scale * 100.0).round() as u16);
        }
        let user_content = Rc::new(UserContentManager::new(&servo));
        user_content.add_script(Rc::new(UserScript::new(CONTROLS_SCRIPT.to_owned(), None)));
        user_content.add_script(Rc::new(UserScript::new(UNDO_SCRIPT.to_owned(), None)));
        user_content.add_script(Rc::new(UserScript::new(
            NO_ENGINE_STORAGE_SCRIPT.to_owned(),
            None,
        )));
        user_content.add_script(Rc::new(UserScript::new(APP_ERROR_SCRIPT.to_owned(), None)));
        user_content.add_script(Rc::new(UserScript::new(DOWNLOAD_SCRIPT.to_owned(), None)));
        if let Ok(url) = Url::parse("hubio://theme/controls.css") {
            user_content.add_stylesheet(Rc::new(servo::user_contents::UserStyleSheet::new(
                CONTROLS_STYLE.to_owned(),
                url,
            )));
        }
        let web_content = Rc::new(UserContentManager::new(&servo));
        web_content.add_script(Rc::new(UserScript::new(WEB_COMPAT_SCRIPT.to_owned(), None)));
        web_content.add_script(Rc::new(UserScript::new(WEB_ERROR_SCRIPT.to_owned(), None)));
        web_content.add_script(Rc::new(UserScript::new(DOWNLOAD_SCRIPT.to_owned(), None)));
        if std::env::var_os("HUBIO_CONSOLE").is_some() {
            for manager in [&user_content, &web_content] {
                manager.add_script(Rc::new(UserScript::new(
                    CONSOLE_DETAIL_SCRIPT.to_owned(),
                    None,
                )));
            }
        }
        let state = Rc::new(State {
            window: Rc::new(window),
            servo,
            user_content,
            web_content,
            rendering_context,
            home: RefCell::new(None),
            apps: RefCell::new(Vec::new()),
            bridge: Arc::clone(bridge),
            views: views.clone(),
            draft: RefCell::new(None),
            shown: Cell::new(None),
            floating: RefCell::new(Vec::new()),
            beside: Cell::new(None),
            worked_beside: Cell::new(false),
            visit: Cell::new(None),
            asks: Rc::default(),
            held: RefCell::default(),
            popup: Cell::new(None),
            find_bar: Cell::new(None),
            wheel: Cell::new(0.0),
            alive: Rc::default(),
            visible: RefCell::new(Vec::new()),
            painter: RefCell::new(None),
            area: Cell::new(None),
            scale: Cell::new(scale),
            auto_scale: Cell::new(scale),
            cursor: Cell::new(DevicePoint::new(0.0, 0.0)),
            grab: Cell::new(None),
            clicked: Cell::new(None),
            capturing: Cell::new(false),
            hovered: Rc::new(Cell::new(Target::Home)),
            modifiers: Cell::new(ModifiersState::empty()),
            suppressed: RefCell::new(Vec::new()),
            super_alone: Cell::new(false),
            super_since: Cell::new(None),
            overlay: Cell::new(None),
            field_popup: Cell::new(None),
            kept: RefCell::new(None),
        });
        let delegate = ViewDelegate {
            bridge: Arc::clone(bridge),
            hovered: Rc::clone(&state.hovered),
            window: Rc::downgrade(&state.window),
            view: None,
            views,
            visit: false,
            page: false,
            asks: Rc::clone(&state.asks),
            draft: None,
        };
        let context = Rc::new(
            state
                .rendering_context
                .offscreen_context(PhysicalSize::new(size.width.max(1), size.height.max(1))),
        );
        let home = state.new_view(start_url.clone(), context, delegate);
        home.webview.set_focused(true);
        *state.home.borrow_mut() = Some(home);
        state.forget_unkept();
        *self = App::Running(state);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: WakerEvent) {
        if let App::Running(state) = self {
            DEFERRED.with(|d| {
                if let Some(d) = d.get() {
                    d.deliver(answer_load);
                }
            });
            state.servo.spin_event_loop();
            state.sync_views();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            // La WebView garde l'état comme délégué : la retirer casse le cycle,
            // pour que Servo soit détruit (et arrêté proprement) avant la sortie.
            // Sans ça, mozjs plante à la fin du processus.
            if let App::Running(state) = std::mem::replace(self, App::Closed) {
                state.painter.borrow_mut().take();
                state.apps.borrow_mut().clear();
                state.home.borrow_mut().take();
                state.draft.borrow_mut().take();
                if Rc::strong_count(&state) > 1 {
                    eprintln!("hubio-shell: state still referenced, Servo shutdown not guaranteed");
                }
                drop(state);
            }
            crate::bridge::forget_uploads();
            event_loop.exit();
            return;
        }
        let App::Running(state) = self else {
            return;
        };
        state.servo.spin_event_loop();
        state.forward_input(&event);
        match event {
            WindowEvent::RedrawRequested => state.paint(),
            WindowEvent::Resized(size) => state.resize(size),
            WindowEvent::ScaleFactorChanged { .. } => {
                state.rescale(choose_scale(&state.window));
            }
            _ => {}
        }
    }
}

#[derive(Clone)]
struct Waker(EventLoopProxy<WakerEvent>);

/// Servo ou les vues ont du travail.
#[derive(Debug)]
enum WakerEvent {
    Spin,
}

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        let _ = self.0.send_event(WakerEvent::Spin);
    }
}

/// Une adresse sans sa requête ni son fragment, pour le journal (une requête
/// peut porter des identifiants).
fn short_url(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// Le délégué de Servo lui-même : refuse tout chargement qui n'est rattaché
/// à aucune WebView.
struct NoOrphanLoads;

/// Le nombre de processus fils vivants du shell (les processus de contenu
/// de Servo), lu dans /proc ; un fils mort mais pas encore recueilli
/// (zombie) ne compte pas. Zéro hors de Linux.
fn live_children() -> usize {
    let me = std::process::id().to_string();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
        })
        .filter_map(|e| std::fs::read_to_string(e.path().join("stat")).ok())
        .filter(|stat| {
            // « pid (nom) état père … » : le nom peut contenir des espaces
            // et des parenthèses, on lit après la dernière.
            let mut fields = stat
                .rsplit_once(')')
                .map_or("", |(_, rest)| rest)
                .split_whitespace();
            let state = fields.next();
            state.is_some_and(|s| s != "Z" && s != "X") && fields.next() == Some(me.as_str())
        })
        .count()
}

impl servo::ServoDelegate for NoOrphanLoads {
    fn load_web_resource(&self, load: WebResourceLoad) {
        // Des dizaines par page sur un grand site (balises de mesure) : dites
        // seulement pendant un essai.
        if std::env::var_os("HUBIO_CONSOLE").is_some() {
            eprintln!(
                "hubio-shell: off-page request refused: {}",
                short_url(load.request().url.as_str())
            );
        }
        let response = WebResourceResponse::new(load.request().url.clone().into_url())
            .status_code(StatusCode::FORBIDDEN);
        load.intercept(response).finish();
    }
}

#[cfg(test)]
mod experimental_prefs_tests {
    /// Une préférence renommée ou retirée par une nouvelle version de Servo
    /// ferait paniquer le shell au démarrage : on le voit ici.
    #[test]
    fn experimental_prefs_exist() {
        let mut preferences = servo::Preferences::default();
        for pref in super::SERVO_EXPERIMENTAL_PREFS {
            preferences.set_value(pref, servo::PrefValue::Bool(true));
        }
    }
}

#[cfg(test)]
mod key_tests {
    use super::{Key, NamedKey, WinitKey, WinitNamedKey, convert_key};

    #[test]
    fn pages_receive_every_named_key_but_super() {
        for (from, to) in [
            (WinitNamedKey::F2, NamedKey::F2),
            (WinitNamedKey::F12, NamedKey::F12),
            (WinitNamedKey::PageUp, NamedKey::PageUp),
            (WinitNamedKey::PageDown, NamedKey::PageDown),
            (WinitNamedKey::Insert, NamedKey::Insert),
            (WinitNamedKey::ContextMenu, NamedKey::ContextMenu),
            (WinitNamedKey::Enter, NamedKey::Enter),
            (WinitNamedKey::Backspace, NamedKey::Backspace),
            (WinitNamedKey::Delete, NamedKey::Delete),
            (WinitNamedKey::Tab, NamedKey::Tab),
            (WinitNamedKey::Escape, NamedKey::Escape),
            (WinitNamedKey::ArrowLeft, NamedKey::ArrowLeft),
            (WinitNamedKey::ArrowRight, NamedKey::ArrowRight),
            (WinitNamedKey::ArrowUp, NamedKey::ArrowUp),
            (WinitNamedKey::ArrowDown, NamedKey::ArrowDown),
            (WinitNamedKey::Home, NamedKey::Home),
            (WinitNamedKey::End, NamedKey::End),
            (WinitNamedKey::Shift, NamedKey::Shift),
            (WinitNamedKey::Control, NamedKey::Control),
            (WinitNamedKey::Alt, NamedKey::Alt),
        ] {
            assert_eq!(convert_key(&WinitKey::Named(from)), Some(Key::Named(to)));
        }
        assert_eq!(
            convert_key(&WinitKey::Named(WinitNamedKey::Space)),
            Some(Key::Character(" ".into()))
        );
        assert_eq!(convert_key(&WinitKey::Named(WinitNamedKey::Super)), None);
    }
}

#[cfg(test)]
mod scale_tests {
    use super::pick_scale;

    #[test]
    fn a_big_screen_that_says_1_is_scaled_like_windows() {
        assert_eq!(pick_scale(None, 1.0, 3840).0, 2.5);
        assert_eq!(pick_scale(None, 1.0, 2560).0, 1.5);
        assert_eq!(pick_scale(None, 1.0, 1920).0, 1.0);
    }

    #[test]
    fn the_system_scale_then_hubio_scale_win() {
        assert_eq!(pick_scale(None, 2.0, 3840).0, 2.0);
        assert_eq!(pick_scale(Some("1.75"), 2.0, 3840).0, 1.75);
        assert_eq!(pick_scale(Some("abc"), 1.0, 1600).0, 1.0);
        assert_eq!(pick_scale(Some("0"), 1.0, 3840).0, 2.5);
    }
}
