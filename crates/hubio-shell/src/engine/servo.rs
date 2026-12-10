//! Moteur Servo (essai, crate `servo` 0.8).
//!
//! Adapté de l'exemple officiel `winit_minimal` de Servo 0.8 : une fenêtre
//! winit, une WebView, et l'interception des requêtes `hubio://` par
//! `WebViewDelegate::load_web_resource`.
//!
//! État (8 décembre 2026) : compile, affiche `hubio://ui/`, sert les
//! `fetch("hubio://core/…")` de la page, et transmet souris, molette et
//! clavier à la WebView. Voir `docs/essai-servo.md`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use http::header::{ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_TYPE, HeaderValue};
use http::{HeaderMap, StatusCode};
use servo::{
    Code, DevicePoint, EventLoopWaker, InputEvent, Key, KeyState, KeyboardEvent, Location,
    Modifiers, MouseButton, MouseButtonAction, MouseButtonEvent, MouseMoveEvent, NamedKey,
    RenderingContext, Servo, ServoBuilder, WebResourceLoad, WebResourceResponse, WebView,
    WebViewBuilder, WebViewDelegate, WheelDelta, WheelEvent, WheelMode, WindowRenderingContext,
};
use url::Url;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey as WinitNamedKey};
use winit::platform::wayland::WindowAttributesExtWayland as WaylandAttributes;
use winit::platform::x11::EventLoopBuilderExtX11;
use winit::platform::x11::WindowAttributesExtX11 as X11Attributes;
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

use super::UiEngine;
use crate::bridge::Bridge;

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
        "\nSous WSL, Mesa choisit souvent un pilote qui ne marche pas. Relancez avec \
         LIBGL_ALWAYS_SOFTWARE=1 (rendu logiciel) ou GALLIUM_DRIVER=d3d12 (GPU Windows)."
    } else {
        "\nVérifiez qu'un serveur graphique tourne (Wayland ou X11) et que Mesa/EGL est installé. \
         LIBGL_ALWAYS_SOFTWARE=1 force le rendu logiciel."
    }
}

// L'ordre des champs est l'ordre de destruction : la WebView, puis Servo (qui
// s'arrête proprement dans son Drop), puis le contexte de rendu, puis la fenêtre.
struct State {
    webview: RefCell<Option<WebView>>,
    servo: Servo,
    rendering_context: Rc<WindowRenderingContext>,
    window: Window,
    bridge: Arc<Bridge>,
    cursor: Cell<DevicePoint>,
    modifiers: Cell<ModifiersState>,
}

impl State {
    fn send(&self, event: InputEvent) {
        if let Some(webview) = self.webview.borrow().as_ref() {
            webview.notify_input_event(event);
        }
    }

    /// Traduit un événement winit en événement d'entrée Servo, s'il y a lieu.
    fn forward_input(&self, event: &WindowEvent) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let point = DevicePoint::new(position.x as f32, position.y as f32);
                self.cursor.set(point);
                self.send(InputEvent::MouseMove(MouseMoveEvent::new(point.into())));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    winit::event::MouseButton::Left => MouseButton::Primary,
                    winit::event::MouseButton::Right => MouseButton::Secondary,
                    winit::event::MouseButton::Middle => MouseButton::Auxiliary,
                    winit::event::MouseButton::Back => MouseButton::Back,
                    winit::event::MouseButton::Forward => MouseButton::Forward,
                    winit::event::MouseButton::Other(n) => MouseButton::Other(*n),
                };
                let action = match state {
                    ElementState::Pressed => MouseButtonAction::Down,
                    ElementState::Released => MouseButtonAction::Up,
                };
                let point = self.cursor.get().into();
                self.send(InputEvent::MouseButton(MouseButtonEvent::new(
                    action, button, point,
                )));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y, mode) = match delta {
                    MouseScrollDelta::LineDelta(dx, dy) => {
                        (*dx as f64 * 76.0, *dy as f64 * 76.0, WheelMode::DeltaLine)
                    }
                    MouseScrollDelta::PixelDelta(d) => (d.x, d.y, WheelMode::DeltaPixel),
                };
                let delta = WheelDelta { x, y, z: 0.0, mode };
                let point = self.cursor.get().into();
                self.send(InputEvent::Wheel(WheelEvent::new(delta, point)));
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers.set(m.state()),
            WindowEvent::KeyboardInput { event, .. } => {
                let Some(key) = convert_key(&event.logical_key) else {
                    return;
                };
                let state = match event.state {
                    ElementState::Pressed => KeyState::Down,
                    ElementState::Released => KeyState::Up,
                };
                self.send(InputEvent::Keyboard(KeyboardEvent::new_without_event(
                    state,
                    key,
                    Code::Unidentified,
                    Location::Standard,
                    convert_modifiers(self.modifiers.get()),
                    event.repeat,
                    false,
                )));
            }
            _ => {}
        }
    }
}

fn convert_modifiers(m: ModifiersState) -> Modifiers {
    let mut out = Modifiers::empty();
    out.set(Modifiers::SHIFT, m.shift_key());
    out.set(Modifiers::CONTROL, m.control_key());
    out.set(Modifiers::ALT, m.alt_key());
    out.set(Modifiers::META, m.super_key());
    out
}

/// Les touches utiles à l'interface du prototype. servoshell a une table
/// complète (`keyutils.rs`) à reprendre si besoin.
fn convert_key(key: &WinitKey) -> Option<Key> {
    Some(match key {
        WinitKey::Character(c) => Key::Character(c.to_string()),
        WinitKey::Named(named) => match named {
            WinitNamedKey::Space => Key::Character(" ".into()),
            WinitNamedKey::Enter => Key::Named(NamedKey::Enter),
            WinitNamedKey::Backspace => Key::Named(NamedKey::Backspace),
            WinitNamedKey::Delete => Key::Named(NamedKey::Delete),
            WinitNamedKey::Tab => Key::Named(NamedKey::Tab),
            WinitNamedKey::Escape => Key::Named(NamedKey::Escape),
            WinitNamedKey::ArrowLeft => Key::Named(NamedKey::ArrowLeft),
            WinitNamedKey::ArrowRight => Key::Named(NamedKey::ArrowRight),
            WinitNamedKey::ArrowUp => Key::Named(NamedKey::ArrowUp),
            WinitNamedKey::ArrowDown => Key::Named(NamedKey::ArrowDown),
            WinitNamedKey::Home => Key::Named(NamedKey::Home),
            WinitNamedKey::End => Key::Named(NamedKey::End),
            WinitNamedKey::Shift => Key::Named(NamedKey::Shift),
            WinitNamedKey::Control => Key::Named(NamedKey::Control),
            WinitNamedKey::Alt => Key::Named(NamedKey::Alt),
            _ => return None,
        },
        _ => return None,
    })
}

impl WebViewDelegate for State {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.window.request_redraw();
    }

    fn load_web_resource(&self, _webview: WebView, load: WebResourceLoad) {
        let url = load.request().url.as_str().to_owned();
        if !Bridge::is_hubio_url(&url) {
            // Le shell n'affiche que l'interface de Hubio : pas de Web tiers.
            return;
        }
        let answer = self.bridge.handle(&url);
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(answer.content_type));
        // Les modules JavaScript (SvelteKit) sont chargés en mode CORS, et
        // l'origine d'un schéma hubio:// est opaque : on autorise explicitement.
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
        // Une réponse du cœur ne se garde jamais en cache : la même adresse
        // (`hubio://api/fs_list?…`) doit relire les fichiers, et une
        // écriture doit toujours atteindre le cœur.
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        let response = WebResourceResponse::new(load.request().url.clone().into_url())
            .headers(headers)
            .status_code(
                StatusCode::from_u16(answer.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            );
        let mut intercepted = load.intercept(response);
        intercepted.send_body_data(answer.body);
        intercepted.finish();
    }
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
                .map_err(|e| format!("pas d'affichage : {e}"))?;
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
                .map_err(|e| format!("impossible de créer la fenêtre : {e}"))?;
            let handle = window
                .window_handle()
                .map_err(|e| format!("fenêtre inutilisable : {e}"))?;
            let context = WindowRenderingContext::new(display, handle, window.inner_size())
                .map_err(|e| format!("impossible de créer le contexte OpenGL/EGL : {e:?}"))?;
            context
                .make_current()
                .map_err(|e| format!("contexte OpenGL/EGL inutilisable : {e:?}"))?;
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
        let servo = ServoBuilder::default()
            .event_loop_waker(Box::new(waker.clone()))
            .build();
        servo.setup_logging();

        let state = Rc::new(State {
            window,
            servo,
            rendering_context,
            webview: RefCell::new(None),
            bridge: Arc::clone(bridge),
            cursor: Cell::new(DevicePoint::new(0.0, 0.0)),
            modifiers: Cell::new(ModifiersState::empty()),
        });
        let webview = WebViewBuilder::new(&state.servo, state.rendering_context.clone())
            .url(start_url.clone())
            .delegate(state.clone())
            .build();
        *state.webview.borrow_mut() = Some(webview);
        *self = App::Running(state);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: WakerEvent) {
        if let App::Running(state) = self {
            state.servo.spin_event_loop();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            // La WebView garde l'état comme délégué : la retirer casse le cycle,
            // pour que Servo soit détruit (et arrêté proprement) avant la sortie.
            // Sans ça, mozjs plante à la fin du processus.
            if let App::Running(state) = std::mem::replace(self, App::Closed) {
                state.webview.borrow_mut().take();
                if Rc::strong_count(&state) > 1 {
                    eprintln!(
                        "hubio-shell : l'état est encore référencé, arrêt de Servo non garanti"
                    );
                }
                drop(state);
            }
            event_loop.exit();
            return;
        }
        let App::Running(state) = self else {
            return;
        };
        state.servo.spin_event_loop();
        state.forward_input(&event);
        match event {
            WindowEvent::RedrawRequested => {
                if let Some(webview) = state.webview.borrow().as_ref() {
                    webview.paint();
                    state.rendering_context.present();
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(webview) = state.webview.borrow().as_ref() {
                    webview.resize(size);
                }
            }
            _ => {}
        }
    }
}

#[derive(Clone)]
struct Waker(EventLoopProxy<WakerEvent>);

#[derive(Debug)]
struct WakerEvent;

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        let _ = self.0.send_event(WakerEvent);
    }
}
