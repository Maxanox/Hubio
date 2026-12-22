//! L'état du compositeur : les protocoles Wayland servis, l'espace où sont
//! posées les fenêtres, le siège (clavier, souris) et le mode d'affichage.

use std::{ffi::OsString, process::Child, sync::Arc, time::Instant};

use anyhow::{Context, Result};
use smithay::{
    desktop::{PopupManager, Space, Window, WindowSurfaceType},
    input::{
        Seat, SeatState,
        keyboard::{Keycode, XkbConfig},
        pointer::CursorImageStatus,
    },
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction, generic::Generic,
        },
        wayland_server::{
            Display, DisplayHandle,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Point},
    wayland::{
        compositor::{CompositorClientState, CompositorState},
        dmabuf::{DmabufGlobal, DmabufState},
        output::OutputManagerState,
        pointer_constraints::PointerConstraintsState,
        presentation::PresentationState,
        relative_pointer::RelativePointerManagerState,
        selection::data_device::DataDeviceState,
        shell::xdg::{XdgShellState, decoration::XdgDecorationState},
        shm::ShmState,
        socket::ListeningSocketSource,
        viewporter::ViewporterState,
    },
};

use crate::cli::Args;

/// Le mode d'affichage en cours, avec ses données propres.
pub enum Backend {
    /// Pendant l'initialisation, avant que le mode soit prêt.
    Uninitialized,
    Winit(Box<crate::winit::WinitData>),
    Drm(Box<crate::drm::DrmData>),
}

pub struct Hubio {
    pub start_time: Instant,
    pub socket_name: OsString,
    pub display_handle: DisplayHandle,
    pub loop_handle: LoopHandle<'static, Hubio>,
    pub loop_signal: LoopSignal,

    /// Les fenêtres, toutes en plein écran ; la dernière est au premier plan.
    pub space: Space<Window>,
    pub popups: PopupManager,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub xdg_decoration_state: XdgDecorationState,
    pub shm_state: ShmState,
    pub dmabuf_state: DmabufState,
    pub dmabuf_global: Option<DmabufGlobal>,
    pub output_manager_state: OutputManagerState,
    pub seat_state: SeatState<Hubio>,
    pub data_device_state: DataDeviceState,
    // Demandés par gamescope (et utiles aux jeux) : mise à l'échelle des
    // surfaces, retour de présentation des images, souris relative et
    // capturée (viser à la souris dans un jeu).
    pub viewporter_state: ViewporterState,
    pub presentation_state: PresentationState,
    pub relative_pointer_state: RelativePointerManagerState,
    pub pointer_constraints_state: PointerConstraintsState,
    pub seat: Seat<Self>,
    /// Ce que le client sous la souris veut comme curseur.
    pub cursor_status: CursorImageStatus,
    /// Touches de raccourci enfoncées : leur relâchement n'est pas transmis.
    pub suppressed_keys: Vec<Keycode>,
    /// Les raccourcis de l'OS (Settings › Shortcuts), donnés par le shell
    /// (`{"op":"shortcuts"}`) ; les défauts jusque-là.
    pub keymap: hubio_protocol::shortcuts::Keymap,

    pub backend: Backend,

    /// Le shell Hubio lancé au démarrage : sa fenêtre est « l'accueil ».
    pub shell_child: Option<Child>,
    pub shell_pid: Option<u32>,
    pub quit_with_shell: bool,
    /// La socket de contrôle (voir `control.rs`), si elle a pu être ouverte.
    pub control_socket: Option<std::path::PathBuf>,
    /// Les apps Linux déclarées par le système (voir `native.rs`).
    pub native_apps: Vec<crate::native::NativeApp>,
    /// Celles qui tournent.
    pub native_running: crate::native::Running,
}

impl Hubio {
    pub fn new(
        event_loop: &mut EventLoop<'static, Hubio>,
        display: Display<Hubio>,
        args: &Args,
    ) -> Result<Self> {
        let dh = display.handle();

        let compositor_state = CompositorState::new::<Self>(&dh);
        let xdg_shell_state = XdgShellState::new::<Self>(&dh);
        let xdg_decoration_state = XdgDecorationState::new::<Self>(&dh);
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let data_device_state = DataDeviceState::new::<Self>(&dh);
        let viewporter_state = ViewporterState::new::<Self>(&dh);
        // Horloge des instants de présentation : CLOCK_MONOTONIC (1).
        let presentation_state = PresentationState::new::<Self>(&dh, 1);
        let relative_pointer_state = RelativePointerManagerState::new::<Self>(&dh);
        let pointer_constraints_state = PointerConstraintsState::new::<Self>(&dh);
        let mut seat_state = SeatState::new();
        let mut seat: Seat<Self> = seat_state.new_wl_seat(&dh, "seat0");

        // La disposition du clavier vient de XKB_DEFAULT_LAYOUT & co (libxkbcommon
        // les lit quand les champs sont vides).
        seat.add_keyboard(XkbConfig::default(), 400, 30)
            .context("initialisation du clavier (xkbcommon)")?;
        seat.add_pointer();

        let socket_name = init_wayland_listener(display, event_loop)?;

        Ok(Self {
            start_time: Instant::now(),
            socket_name,
            display_handle: dh,
            loop_handle: event_loop.handle(),
            loop_signal: event_loop.get_signal(),
            space: Space::default(),
            popups: PopupManager::default(),
            compositor_state,
            xdg_shell_state,
            xdg_decoration_state,
            shm_state,
            dmabuf_state: DmabufState::new(),
            dmabuf_global: None,
            output_manager_state,
            seat_state,
            data_device_state,
            viewporter_state,
            presentation_state,
            relative_pointer_state,
            pointer_constraints_state,
            seat,
            cursor_status: CursorImageStatus::default_named(),
            suppressed_keys: Vec::new(),
            keymap: Default::default(),
            backend: Backend::Uninitialized,
            shell_child: None,
            shell_pid: None,
            quit_with_shell: args.quit_with_shell,
            control_socket: None,
            native_apps: args
                .native_apps
                .as_deref()
                .map(crate::native::load_dir)
                .unwrap_or_default(),
            native_running: crate::native::Running::default(),
        })
    }

    /// La surface (et sa position) sous un point de l'espace.
    pub fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.space
            .element_under(pos)
            .and_then(|(window, location)| {
                window
                    .surface_under(pos - location.to_f64(), WindowSurfaceType::ALL)
                    .map(|(s, p)| (s, (p + location).to_f64()))
            })
    }

    /// Appelé à chaque tour de boucle : ménage, envoi des messages aux clients,
    /// et arrêt si le shell s'est terminé.
    pub fn on_idle(&mut self) {
        self.space.refresh();
        self.popups.cleanup();
        let _ = self.display_handle.flush_clients();
        self.native_running.reap();

        if let Some(child) = self.shell_child.as_mut()
            && let Ok(Some(status)) = child.try_wait()
        {
            tracing::info!(%status, "le shell s'est terminé");
            self.shell_child = None;
            if self.quit_with_shell {
                self.loop_signal.stop();
            }
        }
    }

    /// Demande d'arrêt (raccourci clavier, fenêtre fermée).
    pub fn quit(&mut self) {
        tracing::info!("arrêt demandé");
        self.loop_signal.stop();
        self.loop_signal.wakeup();
    }
}

fn init_wayland_listener(
    display: Display<Hubio>,
    event_loop: &mut EventLoop<'static, Hubio>,
) -> Result<OsString> {
    // Choisit tout seul un nom libre : wayland-1, wayland-2...
    let listening_socket =
        ListeningSocketSource::new_auto().context("création de la socket Wayland")?;
    let socket_name = listening_socket.socket_name().to_os_string();
    let handle = event_loop.handle();

    handle
        .insert_source(listening_socket, |client_stream, _, state| {
            if let Err(err) = state
                .display_handle
                .insert_client(client_stream, Arc::new(ClientState::default()))
            {
                tracing::warn!(?err, "client Wayland refusé");
            }
        })
        .map_err(|e| anyhow::anyhow!("socket Wayland : {e}"))?;

    handle
        .insert_source(
            Generic::new(display, Interest::READ, Mode::Level),
            |_, display, state| {
                // SAFETY : l'affichage n'est jamais détruit tant que la source vit
                // (c'est la condition de `get_mut`).
                #[allow(unsafe_code)]
                let display = unsafe { display.get_mut() };
                if let Err(err) = display.dispatch_clients(state) {
                    tracing::warn!(?err, "erreur en traitant les messages des clients");
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|e| anyhow::anyhow!("source Wayland : {e}"))?;

    Ok(socket_name)
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}
