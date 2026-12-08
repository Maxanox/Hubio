//! Moteur Servo (essai, crate `servo` 0.8).
//!
//! Adapté de l'exemple officiel `winit_minimal` de Servo 0.8 : une fenêtre
//! winit, une WebView, et l'interception des requêtes `hubio://` par
//! `WebViewDelegate::load_web_resource`.
//!
//! État : écrit d'après l'API publiée, pas encore compilé ni lancé. Le faire
//! tourner est la première étape de l'essai (voir `docs/essai-servo.md`). Une
//! question ouverte précise : Servo transmet-il à `load_web_resource` les
//! requêtes vers un schéma qu'il ne connaît pas ? Sinon, il faudra passer par
//! `ServoBuilder::protocol_registry` et un `ProtocolHandler`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use http::header::{CONTENT_TYPE, HeaderValue};
use http::{HeaderMap, StatusCode};
use servo::{
    EventLoopWaker, RenderingContext, Servo, ServoBuilder, WebResourceLoad, WebResourceResponse,
    WebView, WebViewBuilder, WebViewDelegate, WindowRenderingContext,
};
use url::Url;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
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
        let event_loop = EventLoop::with_user_event().build()?;
        let mut app = App::Initial {
            waker: Waker(event_loop.create_proxy()),
            start_url: Url::parse(start_url)?,
            bridge,
        };
        event_loop.run_app(&mut app)?;
        Ok(())
    }
}

struct State {
    window: Window,
    servo: Servo,
    rendering_context: Rc<WindowRenderingContext>,
    webview: RefCell<Option<WebView>>,
    bridge: Arc<Bridge>,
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
        let display_handle = event_loop.display_handle().expect("poignée d'affichage");
        let window = event_loop
            .create_window(Window::default_attributes().with_title("Hubio"))
            .expect("fenêtre winit");
        let window_handle = window.window_handle().expect("poignée de fenêtre");
        let rendering_context = Rc::new(
            WindowRenderingContext::new(display_handle, window_handle, window.inner_size())
                .expect("contexte de rendu"),
        );
        let _ = rendering_context.make_current();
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
        let App::Running(state) = self else {
            return;
        };
        state.servo.spin_event_loop();
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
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
