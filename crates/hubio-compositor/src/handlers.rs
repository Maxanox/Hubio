//! Les protocoles Wayland que le compositeur sert aux apps. La politique de
//! fenêtres (tout en plein écran) est dans `shell.rs`.

use smithay::{
    backend::{allocator::dmabuf::Dmabuf, renderer::utils::on_commit_buffer_handler},
    delegate_compositor, delegate_data_device, delegate_dmabuf, delegate_output,
    delegate_pointer_constraints, delegate_presentation, delegate_relative_pointer, delegate_seat,
    delegate_shm, delegate_viewporter, delegate_xdg_decoration, delegate_xdg_shell,
    desktop::{PopupKind, find_popup_root_surface, get_popup_toplevel_coords},
    input::{
        Seat, SeatHandler, SeatState,
        pointer::{CursorImageStatus, PointerHandle},
    },
    reexports::{
        wayland_protocols::xdg::{
            decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
            shell::server::xdg_toplevel,
        },
        wayland_server::{
            Client, Resource,
            protocol::{wl_buffer, wl_output, wl_seat, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Point, Serial},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent,
            is_sync_subsurface,
        },
        dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
        output::OutputHandler,
        pointer_constraints::{PointerConstraintsHandler, with_pointer_constraint},
        selection::{
            SelectionHandler,
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
                set_data_device_focus,
            },
        },
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            decoration::XdgDecorationHandler,
        },
        shm::{ShmHandler, ShmState},
    },
};

use crate::state::{Backend, ClientState, Hubio};

// --- Pour gamescope et les jeux --------------------------------------------------
//
// wp_viewporter (mise à l'échelle d'une surface), wp_presentation (quand une
// image a été affichée), zwp_relative_pointer (déplacements bruts de la
// souris) et zwp_pointer_constraints (souris capturée pour viser). gamescope
// refuse de démarrer en fenêtre sans eux.

delegate_viewporter!(Hubio);
delegate_presentation!(Hubio);
delegate_relative_pointer!(Hubio);
delegate_pointer_constraints!(Hubio);

impl PointerConstraintsHandler for Hubio {
    fn new_constraint(&mut self, surface: &WlSurface, pointer: &PointerHandle<Self>) {
        // Toutes les fenêtres sont en plein écran : la contrainte s'active dès
        // que la souris est sur cette surface (sinon, à son arrivée).
        // Seul le verrouillage change le mouvement (input.rs) : la zone d'un
        // confinement n'est pas encore appliquée (docs/jeux.md, limites).
        if pointer.current_focus().as_ref() == Some(surface) {
            with_pointer_constraint(surface, pointer, |constraint| {
                if let Some(constraint) = constraint {
                    constraint.activate();
                }
            });
        }
    }

    fn cursor_position_hint(
        &mut self,
        _surface: &WlSurface,
        _pointer: &PointerHandle<Self>,
        _location: Point<f64, Logical>,
    ) {
        // Le curseur reste où il était quand la souris a été capturée.
    }
}

// --- wl_compositor, wl_shm ------------------------------------------------------

impl CompositorHandler for Hubio {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client
            .get_data::<ClientState>()
            .expect("tous nos clients ont un ClientState")
            .compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        self.log_commit(surface);
        on_commit_buffer_handler::<Self>(surface);
        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            if let Some(window) = self.window_for_surface(&root) {
                window.on_commit();
            }
        }
        if !self.commit_layer(surface) {
            self.handle_commit(surface);
        }
    }
}

impl BufferHandler for Hubio {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl ShmHandler for Hubio {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

delegate_compositor!(Hubio);
delegate_shm!(Hubio);

// --- linux-dmabuf : les tampons rendus par le GPU (Servo avec EGL) --------------

impl DmabufHandler for Hubio {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }

    fn dmabuf_imported(
        &mut self,
        _global: &DmabufGlobal,
        dmabuf: Dmabuf,
        notifier: ImportNotifier,
    ) {
        let ok = match &mut self.backend {
            Backend::Winit(data) => data.import_dmabuf(&dmabuf),
            Backend::Drm(data) => data.import_dmabuf(&dmabuf),
            Backend::Uninitialized => false,
        };
        if ok {
            let _ = notifier.successful::<Hubio>();
        } else {
            notifier.failed();
        }
    }
}

delegate_dmabuf!(Hubio);

// --- wl_seat, presse-papiers ----------------------------------------------------

impl SeatHandler for Hubio {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Hubio> {
        &mut self.seat_state
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.cursor_status = image;
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let dh = &self.display_handle;
        let client = focused.and_then(|s| dh.get_client(s.id()).ok());
        set_data_device_focus(dh, seat, client);
    }
}

delegate_seat!(Hubio);

impl SelectionHandler for Hubio {
    type SelectionUserData = ();
}

impl DataDeviceHandler for Hubio {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl ClientDndGrabHandler for Hubio {}
impl ServerDndGrabHandler for Hubio {}

delegate_data_device!(Hubio);

// --- wl_output ------------------------------------------------------------------

impl OutputHandler for Hubio {}
delegate_output!(Hubio);

// --- xdg-shell : fenêtres et menus ----------------------------------------------

impl XdgShellHandler for Hubio {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.add_toplevel(surface);
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.remove_toplevel(&surface);
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        self.unconstrain_popup(&surface);
        if let Err(err) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            tracing::warn!(?err, "menu refusé");
        }
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        surface.send_repositioned(token);
    }

    // Tout est en plein écran : on ignore déplacer/redimensionner, et on
    // répond aux demandes d'agrandissement par la même configuration.
    fn move_request(&mut self, _surface: ToplevelSurface, _seat: wl_seat::WlSeat, _serial: Serial) {
    }

    fn resize_request(
        &mut self,
        _surface: ToplevelSurface,
        _seat: wl_seat::WlSeat,
        _serial: Serial,
        _edges: xdg_toplevel::ResizeEdge,
    ) {
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.reconfigure_toplevel(&surface);
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.reconfigure_toplevel(&surface);
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        _output: Option<wl_output::WlOutput>,
    ) {
        self.reconfigure_toplevel(&surface);
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.reconfigure_toplevel(&surface);
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {
        // Les menus « grab » (fermés au clic ailleurs) ne sont pas encore gérés.
    }
}

delegate_xdg_shell!(Hubio);

// --- xdg-decoration : pas de barre de titre dessinée par les apps ---------------

impl XdgDecorationHandler for Hubio {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        set_server_side(&toplevel);
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, _mode: DecorationMode) {
        set_server_side(&toplevel);
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        set_server_side(&toplevel);
    }
}

/// « Décorations côté serveur » : l'app ne dessine pas de barre de titre ; et
/// comme le compositeur n'en dessine pas non plus, il n'y en a aucune.
fn set_server_side(toplevel: &ToplevelSurface) {
    toplevel.with_pending_state(|state| {
        state.decoration_mode = Some(DecorationMode::ServerSide);
    });
    if toplevel.is_initial_configure_sent() {
        toplevel.send_pending_configure();
    }
}

delegate_xdg_decoration!(Hubio);

impl Hubio {
    /// Garde un menu dans l'écran.
    fn unconstrain_popup(&self, popup: &PopupSurface) {
        let Ok(root) = find_popup_root_surface(&PopupKind::Xdg(popup.clone())) else {
            return;
        };
        let Some(window) = self.window_for_surface(&root) else {
            return;
        };
        let Some(output_geo) = self.output_geometry() else {
            return;
        };
        let Some(window_geo) = self.space.element_geometry(&window) else {
            return;
        };

        let mut target = output_geo;
        target.loc -= get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
        target.loc -= window_geo.loc;

        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }
}
