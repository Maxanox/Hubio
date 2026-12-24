//! La politique de fenêtres de Hubio : chaque fenêtre occupe tout l'écran, la
//! plus récente au premier plan. Pas de déplacement ni de redimensionnement.
//! Le shell Hubio est « l'accueil » : un raccourci le ramène devant.

use smithay::{
    desktop::{PopupKind, Window},
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{Resource, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Rectangle, SERIAL_COUNTER},
    wayland::{
        compositor::with_states,
        shell::xdg::{ToplevelSurface, XdgToplevelSurfaceData},
    },
};

use crate::state::Hubio;

impl Hubio {
    /// La zone d'affichage : le premier écran. (Plusieurs écrans viendront plus
    /// tard ; en QEMU et sur un portable, il n'y en a qu'un.)
    pub fn output_geometry(&self) -> Option<Rectangle<i32, Logical>> {
        let output = self.space.outputs().next()?;
        self.space.output_geometry(output)
    }

    pub fn window_for_surface(&self, surface: &WlSurface) -> Option<Window> {
        self.space
            .elements()
            .find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == surface))
            .cloned()
    }

    /// Une nouvelle fenêtre : plein écran, au premier plan, avec le clavier.
    pub fn add_toplevel(&mut self, surface: ToplevelSurface) {
        apply_fullscreen_state(&surface, self.output_geometry());
        let window = Window::new_wayland_window(surface);
        let loc = self.output_geometry().map(|g| g.loc).unwrap_or_default();
        self.space.map_element(window.clone(), loc, true);
        // Le clavier ira à la fenêtre dès son premier affichage (voir focus_top).
        self.focus_top();
    }

    pub fn remove_toplevel(&mut self, surface: &ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.space.unmap_elem(&window);
        }
        self.focus_top();
    }

    /// Répond à toute demande de taille par « plein écran ».
    pub fn reconfigure_toplevel(&mut self, surface: &ToplevelSurface) {
        apply_fullscreen_state(surface, self.output_geometry());
        if surface.is_initial_configure_sent() {
            surface.send_pending_configure();
        }
    }

    /// L'écran a changé de taille : toutes les fenêtres suivent.
    pub fn relayout(&mut self) {
        let geometry = self.output_geometry();
        let windows: Vec<Window> = self.space.elements().cloned().collect();
        for window in windows {
            if let Some(toplevel) = window.toplevel() {
                apply_fullscreen_state(toplevel, geometry);
                if toplevel.is_initial_configure_sent() {
                    toplevel.send_pending_configure();
                }
            }
            let loc = geometry.map(|g| g.loc).unwrap_or_default();
            self.space.map_element(window, loc, false);
        }
        self.focus_top();
    }

    /// Donne le clavier et l'état « actif » à la fenêtre du premier plan.
    pub fn focus_top(&mut self) {
        let top = self.space.elements().next_back().cloned();
        let serial = SERIAL_COUNTER.next_serial();
        let keyboard = self.seat.get_keyboard().expect("le siège a un clavier");
        for window in self.space.elements() {
            let active = Some(window) == top.as_ref();
            window.set_activated(active);
            if let Some(toplevel) = window.toplevel()
                && toplevel.is_initial_configure_sent()
            {
                toplevel.send_pending_configure();
            }
        }
        // Locked: the lock screen, or nobody. Never the app behind it.
        let focus = match self.keyboard_layer() {
            None if self.locked.is_none() => {
                top.and_then(|w| w.toplevel().map(|t| t.wl_surface().clone()))
            }
            layer => layer,
        };
        keyboard.set_focus(self, focus, serial);
        // La souris suit : sans cela, un jeu qui a capturé la souris la
        // garderait après Super+H ou Alt+Tab, curseur figé sur le shell.
        self.refresh_pointer_focus();
    }

    /// Alt+Tab : la fenêtre du premier plan passe tout au fond, la suivante
    /// apparaît. Répété, on fait le tour de toutes les apps.
    pub fn cycle_windows(&mut self) {
        let stack: Vec<Window> = self.space.elements().cloned().collect();
        for window in cycle_stack(&stack) {
            self.space.raise_element(&window, false);
        }
        self.focus_top();
    }

    /// Super+H : ramène le shell Hubio devant.
    pub fn show_home(&mut self) {
        if let Some(home) = self.home_window() {
            self.space.raise_element(&home, true);
            self.focus_top();
        }
    }

    /// Super+Q : demande poliment à l'app du premier plan de se fermer.
    pub fn close_top(&mut self) {
        if let Some(toplevel) = self.space.elements().next_back().and_then(|w| w.toplevel()) {
            toplevel.send_close();
        }
    }

    /// La fenêtre du shell : celle du processus lancé au démarrage ; à défaut,
    /// la plus ancienne.
    pub fn home_window(&self) -> Option<Window> {
        let by_pid = self.shell_pid.and_then(|pid| {
            self.space
                .elements()
                .find(|w| self.window_pid(w) == Some(pid as i32))
                .cloned()
        });
        by_pid.or_else(|| self.space.elements().next().cloned())
    }

    /// True if the window in front is the shell's (known by its pid).
    pub fn shell_in_front(&self) -> bool {
        let top = self.space.elements().next_back();
        self.shell_pid
            .is_some_and(|pid| top.and_then(|w| self.window_pid(w)) == Some(pid as i32))
    }

    pub(crate) fn window_pid(&self, window: &Window) -> Option<i32> {
        let surface = window.toplevel()?.wl_surface();
        let client = surface.client()?;
        client
            .get_credentials(&self.display_handle)
            .ok()
            .map(|c| c.pid)
    }

    /// Après chaque `commit` : envoie la configuration initiale des fenêtres et
    /// des menus quand le client la attend.
    pub fn handle_commit(&mut self, surface: &WlSurface) {
        if let Some(window) = self.window_for_surface(surface) {
            let initial_configure_sent = with_states(surface, |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .and_then(|d| d.lock().ok().map(|d| d.initial_configure_sent))
                    .unwrap_or(true)
            });
            if !initial_configure_sent && let Some(toplevel) = window.toplevel() {
                apply_fullscreen_state(toplevel, self.output_geometry());
                toplevel.send_configure();
            }
        }

        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(xdg)) = self.popups.find_popup(surface)
            && !xdg.is_initial_configure_sent()
        {
            // La configuration initiale est toujours permise.
            let _ = xdg.send_configure();
        }
    }
}

/// Met dans l'état « en attente » d'une fenêtre : taille de l'écran, plein
/// écran, et décorations côté serveur (donc aucune).
fn apply_fullscreen_state(toplevel: &ToplevelSurface, geometry: Option<Rectangle<i32, Logical>>) {
    toplevel.with_pending_state(|state| {
        state.states.set(xdg_toplevel::State::Fullscreen);
        state.states.unset(xdg_toplevel::State::Maximized);
        state.size = geometry.map(|g| g.size);
    });
}

/// Nouvel ordre (du fond vers le premier plan) après Alt+Tab : l'élément du
/// premier plan passe au fond.
pub fn cycle_stack<T: Clone>(stack: &[T]) -> Vec<T> {
    match stack.split_last() {
        Some((top, rest)) if !rest.is_empty() => std::iter::once(top.clone())
            .chain(rest.iter().cloned())
            .collect(),
        _ => stack.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::cycle_stack;

    #[test]
    fn alt_tab_cycles_through_windows() {
        // Du fond vers le premier plan : c est devant.
        let stack = ["a", "b", "c"];
        let once = cycle_stack(&stack);
        assert_eq!(once, ["c", "a", "b"]); // b passe devant
        let twice = cycle_stack(&once);
        assert_eq!(twice, ["b", "c", "a"]); // puis a
        let thrice = cycle_stack(&twice);
        assert_eq!(thrice, stack); // retour au départ
    }

    #[test]
    fn alt_tab_does_nothing_with_zero_or_one_window() {
        assert_eq!(cycle_stack::<&str>(&[]), Vec::<&str>::new());
        assert_eq!(cycle_stack(&["seul"]), ["seul"]);
    }
}
