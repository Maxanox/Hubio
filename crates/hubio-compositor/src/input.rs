//! Clavier et souris : les raccourcis du compositeur d'abord, puis tout le
//! reste est transmis à l'app du premier plan.

use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, Event, InputBackend, InputEvent, KeyState,
        KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
    },
    input::{
        keyboard::{FilterResult, Keysym, ModifiersState, keysyms},
        pointer::{AxisFrame, ButtonEvent, MotionEvent, RelativeMotionEvent},
    },
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::pointer_constraints::{PointerConstraint, with_pointer_constraint},
};

use hubio_protocol::shortcuts::{Combo, Keymap, ShortcutAction};

use crate::state::{Backend, Hubio};

/// Ce qu'un raccourci demande au compositeur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Quit,
    NextWindow,
    Home,
    CloseTop,
    /// Super+L: the lock screen (`--lock`).
    Lock,
    /// Super+K (chercher partout), Super+J (parler à Hubio), Super+T
    /// (chercher sur le Web) : Hubio s'ouvre par-dessus tout. C'est le shell
    /// qui le dessine : il reçoit la touche et choisit lui-même la vue.
    /// Super+S (les réglages) passe par le même chemin.
    Ask,
    SwitchVt(i32),
}

/// Le raccourci correspondant à une touche, s'il y en a un. `sym` est la
/// touche sans modificateurs (en lettres latines si la disposition en a
/// d'autres), `keycode` sa place (pour les chiffres d'un clavier AZERTY).
pub fn shortcut(
    mods: &ModifiersState,
    sym: Keysym,
    keycode: u32,
    keymap: &Keymap,
) -> Option<Action> {
    let raw = sym.raw();
    // Certaines dispositions donnent directement XF86Switch_VT_n avec Ctrl+Alt.
    if (keysyms::KEY_XF86Switch_VT_1..=keysyms::KEY_XF86Switch_VT_12).contains(&raw) {
        return Some(Action::SwitchVt(
            (raw - keysyms::KEY_XF86Switch_VT_1 + 1) as i32,
        ));
    }
    if mods.ctrl && mods.alt {
        if raw == keysyms::KEY_BackSpace {
            return Some(Action::Quit);
        }
        if (keysyms::KEY_F1..=keysyms::KEY_F12).contains(&raw) {
            return Some(Action::SwitchVt((raw - keysyms::KEY_F1 + 1) as i32));
        }
    }
    if (mods.logo || (mods.ctrl && mods.alt)) && raw == keysyms::KEY_l {
        return Some(Action::Lock);
    }
    // Les raccourcis de Settings › Shortcuts (Ctrl+Space, Super+K,
    // Ctrl+Alt+K…). Faire flotter une app ne concerne que les apps du
    // shell : la touche passe.
    let combo = combo_of(mods, raw, keycode)?;
    match keymap.action_for(&combo)? {
        ShortcutAction::Search
        | ShortcutAction::Chat
        | ShortcutAction::Web
        | ShortcutAction::Settings
        | ShortcutAction::Anywhere
        | ShortcutAction::AddTab => Some(Action::Ask),
        ShortcutAction::Home => Some(Action::Home),
        ShortcutAction::NextWindow => Some(Action::NextWindow),
        ShortcutAction::CloseApp => Some(Action::CloseTop),
        ShortcutAction::Float | ShortcutAction::WebSidebar => None,
    }
}

/// La combinaison d'une touche, au format de Settings › Shortcuts.
fn combo_of(mods: &ModifiersState, raw: u32, keycode: u32) -> Option<Combo> {
    let make = |key: &str| Combo::new(mods.ctrl, mods.alt, mods.shift, mods.logo, key);
    let named = match raw {
        keysyms::KEY_Tab | keysyms::KEY_ISO_Left_Tab => Some("Tab".to_owned()),
        keysyms::KEY_Escape => Some("Escape".to_owned()),
        keysyms::KEY_Return | keysyms::KEY_KP_Enter => Some("Enter".to_owned()),
        f if (keysyms::KEY_F1..=keysyms::KEY_F12).contains(&f) => {
            Some(format!("F{}", f - keysyms::KEY_F1 + 1))
        }
        c if (0x20..0x7f).contains(&c) => char::from_u32(c).map(String::from),
        _ => None,
    };
    if let Some(combo) = named.as_deref().and_then(make) {
        return Some(combo);
    }
    // Les chiffres de la rangée du haut (codes evdev 2 à 11, + 8 pour xkb).
    match keycode {
        10..=18 => make(&(keycode - 9).to_string()),
        19 => make("0"),
        _ => None,
    }
}

impl Hubio {
    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        match event {
            InputEvent::Keyboard { event, .. } => self.on_key::<I>(event),
            InputEvent::PointerMotion { event, .. } => {
                let pointer = self.seat.get_pointer().expect("le siège a une souris");
                // Souris capturée par un jeu : le curseur ne bouge plus, seuls
                // les déplacements relatifs partent vers l'app.
                let pos = if self.pointer_locked() {
                    pointer.current_location()
                } else {
                    let pos = self.clamp_to_output(pointer.current_location() + event.delta());
                    self.pointer_moved(pos, event.time_msec());
                    pos
                };
                let under = self.surface_under(pos);
                pointer.relative_motion(
                    self,
                    under,
                    &RelativeMotionEvent {
                        delta: event.delta(),
                        delta_unaccel: event.delta_unaccel(),
                        utime: event.time(),
                    },
                );
                pointer.frame(self);
            }
            InputEvent::PointerMotionAbsolute { event, .. } => {
                let Some(geo) = self.output_geometry() else {
                    return;
                };
                let pos = event.position_transformed(geo.size) + geo.loc.to_f64();
                let pointer = self.seat.get_pointer().expect("le siège a une souris");
                let previous = pointer.current_location();
                if self.pointer_locked() {
                    // Souris capturée (mode fenêtre) : le curseur reste, le
                    // jeu reçoit le déplacement en relatif.
                    let delta = pos - previous;
                    let under = self.surface_under(previous);
                    pointer.relative_motion(
                        self,
                        under,
                        &RelativeMotionEvent {
                            delta,
                            delta_unaccel: delta,
                            utime: u64::from(event.time_msec()) * 1000,
                        },
                    );
                } else {
                    self.pointer_moved(pos, event.time_msec());
                }
                pointer.frame(self);
            }
            InputEvent::PointerButton { event, .. } => {
                let pointer = self.seat.get_pointer().expect("le siège a une souris");
                let serial = SERIAL_COUNTER.next_serial();
                pointer.button(
                    self,
                    &ButtonEvent {
                        button: event.button_code(),
                        state: event.state(),
                        serial,
                        time: event.time_msec(),
                    },
                );
                // Le clic ne change pas le premier plan : tout est en plein écran.
                pointer.frame(self);
            }
            InputEvent::PointerAxis { event, .. } => self.on_axis::<I>(event),
            _ => {}
        }
    }

    fn on_key<I: InputBackend>(&mut self, event: I::KeyboardKeyEvent) {
        let serial = SERIAL_COUNTER.next_serial();
        let time = Event::time_msec(&event);
        let keycode = event.key_code();
        let key_state = event.state();
        let keyboard = self.seat.get_keyboard().expect("le siège a un clavier");

        let action = keyboard.input::<Action, _>(
            self,
            keycode,
            key_state,
            serial,
            time,
            |state, mods, handle| {
                match key_state {
                    KeyState::Pressed => {
                        let sym = handle
                            .raw_latin_sym_or_raw_current_sym()
                            .unwrap_or_else(|| handle.modified_sym());
                        if let Some(action) =
                            shortcut(mods, sym, handle.raw_code().raw(), &state.keymap)
                        {
                            // Locked: every key goes to the lock screen, but
                            // changing the console stays possible.
                            if state.locked.is_some() && !matches!(action, Action::SwitchVt(_)) {
                                return FilterResult::Forward;
                            }
                            // The switcher is up: Alt+Tab is its own.
                            if action == Action::NextWindow && state.keyboard_layer().is_some() {
                                return FilterResult::Forward;
                            }
                            // Le shell gère lui-même ses apps (une WebView par
                            // app) : quand il est devant, il reçoit ces raccourcis.
                            if state.shell_handles(&action) {
                                return FilterResult::Forward;
                            }
                            // Super+K devant une app invitée : on ramène le
                            // shell et la touche lui est renvoyée (voir plus
                            // bas) ; son relâchement lui revient aussi.
                            if action != Action::Ask {
                                state.suppressed_keys.push(keycode);
                            }
                            return FilterResult::Intercept(action);
                        }
                        FilterResult::Forward
                    }
                    KeyState::Released => {
                        // Le relâchement d'un raccourci ne doit pas arriver à l'app.
                        if let Some(i) = state.suppressed_keys.iter().position(|k| *k == keycode) {
                            state.suppressed_keys.remove(i);
                            // L'action n'est exécutée qu'à l'appui (voir plus bas).
                            return FilterResult::Intercept(Action::Home);
                        }
                        FilterResult::Forward
                    }
                }
            },
        );

        if let Some(action) = action
            && key_state == KeyState::Pressed
        {
            self.run_action(action);
            // Sans shell devant (pas de shell), la touche n'irait qu'à l'app
            // qu'on vient de quitter : on ne la renvoie pas.
            if action == Action::Ask && self.shell_handles(&action) {
                // Le shell est maintenant devant : il reçoit Super+K et
                // ouvre Hubio lui-même.
                let keyboard = self.seat.get_keyboard().expect("le siège a un clavier");
                keyboard.input::<(), _>(
                    self,
                    keycode,
                    key_state,
                    SERIAL_COUNTER.next_serial(),
                    time,
                    |_, _, _| FilterResult::Forward,
                );
            } else if action == Action::Ask {
                // Pas de shell devant : la touche reste à nous, son
                // relâchement aussi (l'app n'en a pas vu l'appui).
                self.suppressed_keys.push(keycode);
            }
        }
    }

    /// Vrai si le raccourci revient au shell : sa fenêtre (reconnue à son
    /// pid) est au premier plan, et c'est à lui de basculer entre ses apps.
    /// Les apps invitées restent atteignables par le basculeur de l'accueil.
    fn shell_handles(&self, action: &Action) -> bool {
        if !self.shell_in_front() {
            return false;
        }
        matches!(
            action,
            Action::Home | Action::CloseTop | Action::NextWindow | Action::Ask
        )
    }

    fn run_action(&mut self, action: Action) {
        tracing::debug!(?action, "raccourci");
        match action {
            Action::Quit => self.quit(),
            Action::Lock => {
                self.lock_session();
            }
            Action::NextWindow => {
                if !self.show_switcher() {
                    self.cycle_windows();
                }
            }
            Action::Home | Action::Ask => self.show_home(),
            Action::CloseTop => self.close_top(),
            Action::SwitchVt(vt) => {
                if let Backend::Drm(data) = &mut self.backend {
                    data.change_vt(vt);
                }
            }
        }
    }

    fn on_axis<I: InputBackend>(&mut self, event: I::PointerAxisEvent) {
        let source = event.source();
        let amount = |axis| {
            event
                .amount(axis)
                .unwrap_or_else(|| event.amount_v120(axis).unwrap_or(0.0) * 15.0 / 120.)
        };
        let mut frame = AxisFrame::new(event.time_msec()).source(source);
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let value = amount(axis);
            if value != 0.0 {
                frame = frame.value(axis, value);
                if let Some(discrete) = event.amount_v120(axis) {
                    frame = frame.v120(axis, discrete as i32);
                }
            }
            if source == AxisSource::Finger && event.amount(axis) == Some(0.0) {
                frame = frame.stop(axis);
            }
        }
        let pointer = self.seat.get_pointer().expect("le siège a une souris");
        pointer.axis(self, frame);
        pointer.frame(self);
    }

    fn pointer_moved(&mut self, pos: Point<f64, Logical>, time: u32) {
        let pointer = self.seat.get_pointer().expect("le siège a une souris");
        let under = self.surface_under(pos);
        pointer.motion(
            self,
            under.clone(),
            &MotionEvent {
                location: pos,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        // Une contrainte en attente sur la surface sous la souris s'active.
        if let Some((surface, _)) = under {
            with_pointer_constraint(&surface, &pointer, |constraint| {
                if let Some(constraint) = constraint
                    && !constraint.is_active()
                {
                    constraint.activate();
                }
            });
        }
    }

    /// Après un changement de premier plan : la souris passe à la surface
    /// désormais sous elle (le verrou de l'ancienne tombe, celui de la
    /// nouvelle s'active).
    pub fn refresh_pointer_focus(&mut self) {
        let pointer = self.seat.get_pointer().expect("le siège a une souris");
        let pos = pointer.current_location();
        self.pointer_moved(pos, self.start_time.elapsed().as_millis() as u32);
        pointer.frame(self);
    }

    /// La surface sous la souris a-t-elle capturé la souris (verrou actif) ?
    /// Seulement si elle est à la fenêtre du premier plan.
    fn pointer_locked(&self) -> bool {
        let pointer = self.seat.get_pointer().expect("le siège a une souris");
        let Some(surface) = pointer.current_focus() else {
            return false;
        };
        let Some(top) = self.space.elements().next_back() else {
            return false;
        };
        let mut root = surface.clone();
        while let Some(parent) = smithay::wayland::compositor::get_parent(&root) {
            root = parent;
        }
        if top.toplevel().map(|t| t.wl_surface()) != Some(&root) {
            return false;
        }
        with_pointer_constraint(&surface, &pointer, |constraint| {
            constraint.is_some_and(|c| c.is_active() && matches!(&*c, PointerConstraint::Locked(_)))
        })
    }

    fn clamp_to_output(&self, pos: Point<f64, Logical>) -> Point<f64, Logical> {
        let Some(geo) = self.output_geometry() else {
            return pos;
        };
        let geo = geo.to_f64();
        let x = pos.x.clamp(geo.loc.x, geo.loc.x + geo.size.w - 1.0);
        let y = pos.y.clamp(geo.loc.y, geo.loc.y + geo.size.h - 1.0);
        (x, y).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods(ctrl: bool, alt: bool, logo: bool) -> ModifiersState {
        ModifiersState {
            ctrl,
            alt,
            logo,
            ..Default::default()
        }
    }

    fn sym(raw: u32) -> Keysym {
        Keysym::new(raw)
    }

    fn sc(mods: &ModifiersState, sym: Keysym) -> Option<Action> {
        shortcut(mods, sym, 0, &Keymap::default())
    }

    #[test]
    fn ctrl_variants_and_changed_shortcuts() {
        let ctrl = mods(true, false, false);
        assert_eq!(sc(&ctrl, sym(keysyms::KEY_space)), Some(Action::Ask));
        assert_eq!(sc(&ctrl, sym(keysyms::KEY_j)), Some(Action::Ask));
        assert_eq!(sc(&ctrl, sym(keysyms::KEY_comma)), Some(Action::Ask));
        assert_eq!(sc(&ctrl, sym(keysyms::KEY_w)), Some(Action::CloseTop));
        assert_eq!(sc(&ctrl, sym(keysyms::KEY_Tab)), Some(Action::NextWindow));
        // Ctrl+S, Ctrl+K restent à l'app.
        assert_eq!(sc(&ctrl, sym(keysyms::KEY_s)), None);
        assert_eq!(sc(&ctrl, sym(keysyms::KEY_k)), None);
        // Un raccourci changé dans Settings › Shortcuts.
        let mut o = hubio_protocol::shortcuts::ShortcutOverrides::new();
        o.insert("home".into(), vec!["Ctrl+1".into()]);
        let keymap = Keymap::from_overrides(&o);
        // AZERTY : la touche 1 donne « & », sa place (code 10) dit 1.
        assert_eq!(
            shortcut(&ctrl, sym(keysyms::KEY_ampersand), 10, &keymap),
            Some(Action::Home)
        );
        assert_eq!(
            shortcut(&mods(false, false, true), sym(keysyms::KEY_h), 0, &keymap),
            None
        );
    }

    #[test]
    fn shortcuts() {
        assert_eq!(
            sc(&mods(true, true, false), sym(keysyms::KEY_BackSpace)),
            Some(Action::Quit)
        );
        assert_eq!(
            sc(&mods(false, true, false), sym(keysyms::KEY_Tab)),
            Some(Action::NextWindow)
        );
        assert_eq!(
            sc(&mods(false, false, true), sym(keysyms::KEY_Tab)),
            Some(Action::NextWindow)
        );
        assert_eq!(
            sc(&mods(false, false, true), sym(keysyms::KEY_h)),
            Some(Action::Home)
        );
        assert_eq!(
            sc(&mods(false, false, true), sym(keysyms::KEY_Escape)),
            Some(Action::Home)
        );
        assert_eq!(
            sc(&mods(false, false, true), sym(keysyms::KEY_q)),
            Some(Action::CloseTop)
        );
        assert_eq!(
            sc(&mods(true, true, false), sym(keysyms::KEY_F3)),
            Some(Action::SwitchVt(3))
        );
        let ctrl_alt = mods(true, true, false);
        assert_eq!(sc(&ctrl_alt, sym(keysyms::KEY_n)), Some(Action::NextWindow));
        assert_eq!(sc(&ctrl_alt, sym(keysyms::KEY_h)), Some(Action::Home));
        assert_eq!(sc(&ctrl_alt, sym(keysyms::KEY_k)), Some(Action::Ask));
        assert_eq!(
            sc(&mods(false, false, true), sym(keysyms::KEY_k)),
            Some(Action::Ask)
        );
        // Super+J (Hubio), Super+T (le Web) et Super+S (les réglages) passent
        // par le même chemin.
        for key in [keysyms::KEY_j, keysyms::KEY_t, keysyms::KEY_s] {
            assert_eq!(sc(&ctrl_alt, sym(key)), Some(Action::Ask));
            assert_eq!(sc(&mods(false, false, true), sym(key)), Some(Action::Ask));
        }
        assert_eq!(sc(&ctrl_alt, sym(keysyms::KEY_w)), Some(Action::CloseTop));
        assert_eq!(
            sc(&mods(true, true, false), sym(keysyms::KEY_XF86Switch_VT_2)),
            Some(Action::SwitchVt(2))
        );
    }

    #[test]
    fn ordinary_keys_go_to_the_app() {
        assert_eq!(sc(&mods(false, false, false), sym(keysyms::KEY_Tab)), None);
        assert_eq!(sc(&mods(false, false, false), sym(keysyms::KEY_q)), None);
        assert_eq!(
            sc(&mods(true, false, false), sym(keysyms::KEY_BackSpace)),
            None
        );
        assert_eq!(sc(&mods(false, false, false), sym(keysyms::KEY_F3)), None);
    }
}
