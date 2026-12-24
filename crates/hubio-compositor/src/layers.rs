//! Surfaces above the apps (`wlr-layer-shell`) and the locked session.
//!
//! Experiment (`experiments/gpui`): small native programs draw
//! pieces of the OS over any app, even one that is not Hubio's (Steam, a
//! terminal). Only the programs the compositor started itself (`--overlay`,
//! `--lock`) see the protocol: an app must not be able to draw a fake
//! approval over the screen.
//!
//! The lock belongs to the compositor, not to the program that draws it:
//! while locked, nothing but the lock program's surface is drawn and nothing
//! but it gets the keyboard and the mouse. If that program dies, the screen
//! stays black and locked, and the program is started again. Only its clean
//! exit (code 0) unlocks.

use std::{
    collections::HashSet,
    process::{Child, Command},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use smithay::{
    delegate_layer_shell,
    desktop::{LayerSurface, WindowSurfaceType, layer_map_for_output},
    output::Output,
    reexports::wayland_server::{
        Client, DisplayHandle, Resource,
        protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    },
    utils::{Logical, Point},
    wayland::{
        compositor::with_states,
        shell::wlr_layer::{
            KeyboardInteractivity, Layer, LayerSurface as WlrLayerSurface, LayerSurfaceData,
            WlrLayerShellHandler, WlrLayerShellState,
        },
    },
};

use crate::{
    render::AboveApps,
    state::{ClientState, Hubio},
};

/// How long to wait before starting a dead program again.
const RESTART_AFTER: Duration = Duration::from_millis(500);

/// The process ids allowed to draw above the apps.
pub type TrustedPids = Arc<Mutex<HashSet<i32>>>;

/// A program that draws above the apps, started again when it dies.
pub struct Overlay {
    command: Vec<String>,
    child: Option<Child>,
    restart_at: Instant,
}

impl Overlay {
    pub fn new(command: Vec<String>) -> Self {
        Self {
            command,
            child: None,
            restart_at: Instant::now(),
        }
    }
}

/// The session is locked: which program may draw and get input.
pub struct Locked {
    program: Overlay,
}

pub fn layer_shell_state(dh: &DisplayHandle, trusted: TrustedPids) -> WlrLayerShellState {
    WlrLayerShellState::new_with_filter::<Hubio, _>(dh, move |client| {
        client_pid(client).is_some_and(|pid| trusted.lock().is_ok_and(|t| t.contains(&pid)))
    })
}

fn client_pid(client: &Client) -> Option<i32> {
    client.get_data::<ClientState>().and_then(|data| data.pid)
}

impl WlrLayerShellHandler for Hubio {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        _output: Option<WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        let Some(output) = self.space.outputs().next().cloned() else {
            return;
        };
        let layer = LayerSurface::new(surface, namespace);
        if let Err(err) = layer_map_for_output(&output).map_layer(&layer) {
            tracing::warn!(?err, "layer surface refused");
        }
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        for output in self.space.outputs() {
            let mut map = layer_map_for_output(output);
            let gone = map
                .layers()
                .find(|l| l.layer_surface() == &surface)
                .cloned();
            if let Some(layer) = gone {
                map.unmap_layer(&layer);
            }
        }
        self.focus_top();
    }
}

delegate_layer_shell!(Hubio);

impl Hubio {
    fn output(&self) -> Option<Output> {
        self.space.outputs().next().cloned()
    }

    fn layers(&self) -> Vec<LayerSurface> {
        self.output()
            .map(|o| layer_map_for_output(&o).layers().cloned().collect())
            .unwrap_or_default()
    }

    /// First commit of a layer surface: it waits for its size. Returns true
    /// if `surface` is one.
    pub fn commit_layer(&mut self, surface: &WlSurface) -> bool {
        let Some(output) = self.output() else {
            return false;
        };
        let mut map = layer_map_for_output(&output);
        let Some(layer) = map
            .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
            .cloned()
        else {
            return false;
        };
        map.arrange();
        let configured = with_states(surface, |states| {
            states
                .data_map
                .get::<LayerSurfaceData>()
                .and_then(|d| d.lock().ok().map(|d| d.initial_configure_sent))
                .unwrap_or(true)
        });
        if !configured {
            layer.layer_surface().send_configure();
        }
        drop(map);
        if self.keyboard_layer() != self.keyboard_focus() && self.keyboard_layer().is_some() {
            self.focus_top();
        }
        true
    }

    fn keyboard_focus(&self) -> Option<WlSurface> {
        self.seat.get_keyboard().and_then(|k| k.current_focus())
    }

    /// The surface above the apps that takes the whole keyboard, if any
    /// (the lock screen, a switcher).
    pub fn keyboard_layer(&self) -> Option<WlSurface> {
        if self.locked.is_some() {
            return self.lock_surface().map(|l| l.wl_surface().clone());
        }
        self.layers()
            .iter()
            .rev()
            .find(|l| {
                l.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
                    && matches!(l.layer(), Layer::Top | Layer::Overlay)
            })
            .map(|l| l.wl_surface().clone())
    }

    /// The surface above the apps under the mouse. A surface says which part
    /// of it takes the mouse (its input region): the rest lets clicks through.
    pub fn layer_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        if self.locked.is_none() && self.shell_in_front() {
            return None;
        }
        let output = self.output()?;
        let origin = self.space.output_geometry(&output)?.loc;
        let map = layer_map_for_output(&output);
        let lock = self.lock_surface_in(&map);
        map.layers()
            .rev()
            .filter(|l| match &self.locked {
                Some(_) => Some(*l) == lock.as_ref(),
                None => matches!(l.layer(), Layer::Top | Layer::Overlay),
            })
            .find_map(|layer| {
                let at = map.layer_geometry(layer)?.loc + origin;
                layer
                    .surface_under(pos - at.to_f64(), WindowSurfaceType::ALL)
                    .map(|(s, p)| (s, (p + at).to_f64()))
            })
    }

    /// The surface of the lock program, once it has drawn one.
    pub fn lock_surface(&self) -> Option<LayerSurface> {
        let output = self.output()?;
        self.lock_surface_in(&layer_map_for_output(&output))
    }

    fn lock_surface_in(&self, map: &smithay::desktop::LayerMap) -> Option<LayerSurface> {
        let pid = self.locked.as_ref()?.program.child.as_ref()?.id() as i32;
        map.layers()
            .find(|l| l.wl_surface().client().as_ref().and_then(client_pid) == Some(pid))
            .cloned()
    }

    /// Locks the session, if a lock program was given (`--lock`).
    pub fn lock_session(&mut self) -> bool {
        let Some(command) = self.lock_command.clone() else {
            return false;
        };
        if self.locked.is_none() {
            tracing::info!("session locked");
            self.locked = Some(Locked {
                program: Overlay::new(command),
            });
            self.suppressed_keys.clear();
            self.focus_top();
        }
        true
    }

    /// On each turn of the loop: starts the missing programs, sees the ones
    /// that ended.
    pub fn tend_overlays(&mut self) {
        let mut overlays = std::mem::take(&mut self.overlays);
        for overlay in &mut overlays {
            self.tend(overlay);
        }
        self.overlays = overlays;

        // The switcher runs once: it is not started again.
        if let Some(mut switcher) = self.switcher.take() {
            if self.tend(&mut switcher).is_none() {
                self.switcher = Some(switcher);
            } else {
                self.focus_top();
            }
        }

        if let Some(mut locked) = self.locked.take() {
            if self.tend(&mut locked.program) == Some(true) {
                tracing::info!("session unlocked");
            } else {
                self.locked = Some(locked);
                return;
            }
            self.focus_top();
        }
    }

    /// `Some(true)` if the program just ended well, `Some(false)` if it died.
    fn tend(&mut self, overlay: &mut Overlay) -> Option<bool> {
        if let Some(child) = overlay.child.as_mut() {
            let Ok(Some(status)) = child.try_wait() else {
                return None;
            };
            self.trust(child.id(), false);
            tracing::info!(%status, program = %overlay.command[0], "overlay program ended");
            overlay.child = None;
            overlay.restart_at = Instant::now() + RESTART_AFTER;
            return Some(status.success());
        }
        if Instant::now() >= overlay.restart_at {
            let mut command = Command::new(&overlay.command[0]);
            command.args(&overlay.command[1..]);
            crate::prepare_child(&mut command, self);
            match command.spawn() {
                Ok(child) => {
                    self.trust(child.id(), true);
                    overlay.child = Some(child);
                }
                Err(err) => {
                    tracing::warn!(%err, program = %overlay.command[0], "overlay not started");
                    overlay.restart_at = Instant::now() + RESTART_AFTER * 10;
                }
            }
        }
        None
    }

    fn trust(&self, pid: u32, trusted: bool) {
        if let Ok(mut pids) = self.trusted_pids.lock() {
            if trusted {
                pids.insert(pid as i32);
            } else {
                pids.remove(&(pid as i32));
            }
        }
    }

    /// Alt+Tab over an app: shows the switcher (`--switcher`), if there is
    /// one. It gets the next keys itself, and picks the window.
    pub fn show_switcher(&mut self) -> bool {
        let Some(command) = self.switcher_command.clone() else {
            return false;
        };
        if self.switcher.is_none() {
            self.switcher = Some(Overlay::new(command));
        }
        true
    }

    /// Writes when a client gave a new image (`HUBIO_COMMIT_LOG`).
    pub fn log_commit(&mut self, surface: &WlSurface) {
        use std::io::Write;
        let Some(log) = self.commit_log.as_mut() else {
            return;
        };
        let pid = surface.client().as_ref().and_then(client_pid).unwrap_or(0);
        let at = crate::render::monotonic_now().as_micros();
        let _ = writeln!(log, "{at} {pid}");
        let _ = log.flush();
    }

    pub fn kill_overlays(&mut self) {
        let lock = self.locked.take().map(|l| l.program);
        let switcher = self.switcher.take();
        for mut overlay in self.overlays.drain(..).chain(lock).chain(switcher) {
            if let Some(child) = overlay.child.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    /// What to draw above the apps now.
    pub fn above_apps(&self) -> AboveApps {
        if self.locked.is_some() {
            AboveApps::Lock(self.lock_surface().map(|l| l.wl_surface().clone()))
        } else if self.shell_in_front() {
            AboveApps::Nothing
        } else {
            AboveApps::Layers
        }
    }

    /// Tells what is on screen that it may draw its next image. Locked, only
    /// the lock program: the apps behind it stop drawing.
    pub fn send_frames(&self, output: &Output, throttle: Option<Duration>) {
        let elapsed = self.start_time.elapsed();
        if self.locked.is_some() {
            if let Some(layer) = self.lock_surface() {
                layer.send_frame(output, elapsed, throttle, |_, _| Some(output.clone()));
            }
            return;
        }
        for window in self.space.elements() {
            window.send_frame(output, elapsed, throttle, |_, _| Some(output.clone()));
        }
        // Behind Hubio, the overlays stop drawing.
        if self.shell_in_front() {
            return;
        }
        for layer in layer_map_for_output(output).layers() {
            layer.send_frame(output, elapsed, throttle, |_, _| Some(output.clone()));
        }
    }
}
