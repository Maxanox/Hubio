//! Ce qu'on dessine à chaque image : les fenêtres de l'espace, puis le curseur
//! par-dessus. Commun aux deux modes d'affichage.

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer, Texture,
        element::{
            Kind, Wrap,
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
        },
    },
    desktop::{
        Window, layer_map_for_output,
        space::{Space, SpaceRenderElements, space_render_elements},
        utils::OutputPresentationFeedback,
    },
    input::pointer::{CursorImageAttributes, CursorImageStatus},
    output::Output,
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    render_elements,
    utils::{Clock, Logical, Monotonic, Point, Scale},
    wayland::compositor::with_states,
};

/// Fond derrière les fenêtres (visible avant que le shell s'affiche).
pub const CLEAR_COLOR: [f32; 4] = [0.05, 0.05, 0.07, 1.0];

render_elements! {
    pub PointerElement<R> where R: ImportAll + ImportMem;
    Surface=WaylandSurfaceRenderElement<R>,
    Memory=MemoryRenderBufferRenderElement<R>,
}

render_elements! {
    pub OutputElement<R, E> where R: ImportAll + ImportMem;
    Space=SpaceRenderElements<R, E>,
    Pointer=PointerElement<R>,
}

/// Un élément d'image : une fenêtre (ou un de ses morceaux) ou le curseur.
pub type HubioElement<R> = OutputElement<R, WaylandSurfaceRenderElement<R>>;

/// Le curseur à dessiner, si le compositeur doit le dessiner lui-même.
pub struct CursorDraw<'a> {
    pub status: &'a CursorImageStatus,
    pub location: Point<f64, Logical>,
    pub default_image: &'a MemoryRenderBuffer,
}

/// What is drawn above the apps (see `layers.rs`).
pub enum AboveApps {
    /// The programs of `--overlay` and `--switcher`.
    Layers,
    /// Hubio is in front, and already shows its own Pulse.
    Nothing,
    /// The session is locked: the lock screen, once it has drawn something.
    Lock(Option<WlSurface>),
}

/// Les éléments d'une image, du premier plan vers le fond.
pub fn output_elements<R>(
    renderer: &mut R,
    space: &Space<Window>,
    output: &Output,
    cursor: Option<CursorDraw<'_>>,
    above: &AboveApps,
) -> Vec<HubioElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Texture + Clone + Send + 'static,
{
    let mut elements: Vec<HubioElement<R>> = Vec::new();
    let scale = Scale::from(output.current_scale().fractional_scale());
    let output_loc = space
        .output_geometry(output)
        .map(|g| g.loc)
        .unwrap_or_default();

    if let Some(cursor) = cursor {
        let pos = cursor.location - output_loc.to_f64();
        match cursor.status {
            CursorImageStatus::Hidden => {}
            CursorImageStatus::Named(_) => {
                match MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    pos.to_physical(scale),
                    cursor.default_image,
                    None,
                    None,
                    None,
                    Kind::Cursor,
                ) {
                    Ok(element) => {
                        elements.push(OutputElement::Pointer(PointerElement::Memory(element)))
                    }
                    Err(err) => tracing::warn!(?err, "curseur non dessiné"),
                }
            }
            CursorImageStatus::Surface(surface) => {
                if surface.is_alive() {
                    let hotspot = with_states(surface, |states| {
                        states
                            .data_map
                            .get::<std::sync::Mutex<CursorImageAttributes>>()
                            .and_then(|a| a.lock().ok().map(|a| a.hotspot))
                            .unwrap_or_default()
                    });
                    let at = (pos - hotspot.to_f64()).to_physical(scale).to_i32_round();
                    let surface_elements: Vec<PointerElement<R>> =
                        render_elements_from_surface_tree(
                            renderer,
                            surface,
                            at,
                            scale,
                            1.0,
                            Kind::Cursor,
                        );
                    elements.extend(surface_elements.into_iter().map(HubioElement::Pointer));
                }
            }
        }
    }

    // Locked: the lock screen or nothing, never what is behind it.
    if let AboveApps::Lock(surface) = above {
        if let Some(surface) = surface {
            let lock: Vec<PointerElement<R>> = render_elements_from_surface_tree(
                renderer,
                surface,
                (0, 0),
                scale,
                1.0,
                Kind::Unspecified,
            );
            elements.extend(lock.into_iter().map(HubioElement::Pointer));
        }
        return elements;
    }

    // Hubio in front: its window alone.
    if let AboveApps::Nothing = above {
        if let Some(region) = space.output_geometry(output) {
            let windows = space.render_elements_for_region(renderer, &region, scale, 1.0);
            elements.extend(
                windows
                    .into_iter()
                    .map(|e| OutputElement::Space(SpaceRenderElements::Element(Wrap::from(e)))),
            );
        }
        return elements;
    }

    match space_render_elements(renderer, [space], output, 1.0) {
        Ok(space_elements) => elements.extend(space_elements.into_iter().map(OutputElement::Space)),
        Err(err) => tracing::warn!(?err, "écran sans mode : rien à dessiner"),
    }
    elements
}

/// Les retours de présentation que les fenêtres attendent pour cette image :
/// on les enverra quand elle sera vraiment à l'écran (gamescope s'en sert pour
/// cadencer ses images).
pub fn take_feedback(space: &Space<Window>, output: &Output) -> OutputPresentationFeedback {
    let mut feedback = OutputPresentationFeedback::new(output);
    for layer in layer_map_for_output(output).layers() {
        layer.take_presentation_feedback(
            &mut feedback,
            |_, _| Some(output.clone()),
            |_, _| smithay::reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind::empty(),
        );
    }
    for window in space.elements() {
        window.take_presentation_feedback(
            &mut feedback,
            |_, _| Some(output.clone()),
            |_, _| smithay::reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind::empty(),
        );
    }
    feedback
}

/// L'horloge des retours de présentation (CLOCK_MONOTONIC).
pub fn monotonic_now() -> std::time::Duration {
    Clock::<Monotonic>::new().now().into()
}
