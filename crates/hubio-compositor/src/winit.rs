//! Mode fenêtré : le compositeur s'affiche dans une fenêtre d'un bureau
//! existant (Wayland ou X11, y compris WSLg). Pratique pour essayer Hubio sans
//! machine dédiée ; la fenêtre joue le rôle de l'écran.

use std::time::Duration;

use anyhow::{Context, Result};
use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        egl::EGLDevice,
        renderer::{
            ImportDma, ImportMemWl, damage::OutputDamageTracker,
            element::memory::MemoryRenderBuffer, gles::GlesRenderer,
        },
        winit::{self, WinitEvent, WinitGraphicsBackend},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::calloop::EventLoop,
    utils::{Rectangle, Transform},
};

use crate::{
    cursor,
    render::{CLEAR_COLOR, CursorDraw, output_elements},
    state::{Backend, Hubio},
};

pub struct WinitData {
    backend: WinitGraphicsBackend<GlesRenderer>,
    output: Output,
    damage_tracker: OutputDamageTracker,
    cursor_image: MemoryRenderBuffer,
}

impl WinitData {
    pub fn import_dmabuf(&mut self, dmabuf: &Dmabuf) -> bool {
        self.backend.renderer().import_dmabuf(dmabuf, None).is_ok()
    }
}

pub fn init(event_loop: &mut EventLoop<'static, Hubio>, state: &mut Hubio) -> Result<()> {
    let (mut backend, winit) = winit::init::<GlesRenderer>()
        .map_err(|e| anyhow::anyhow!("ouverture de la fenêtre (winit) : {e}"))
        .context("Vérifiez qu'un bureau tourne (WAYLAND_DISPLAY ou DISPLAY) ; sous WSL, essayez LIBGL_ALWAYS_SOFTWARE=1")?;
    backend.window().set_title("Hubio");
    // Le curseur est dessiné par nous (celui que l'app demande).
    backend.window().set_cursor_visible(false);

    let mode = Mode {
        size: backend.window_size(),
        refresh: 60_000,
    };
    let output = Output::new(
        "hubio-fenetre".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Hubio".into(),
            model: "Fenêtre".into(),
        },
    );
    let _global = output.create_global::<Hubio>(&state.display_handle);
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    state.space.map_output(&output, (0, 0));

    // Formats des tampons acceptés des apps : mémoire partagée et dmabuf (GPU).
    state
        .shm_state
        .update_formats(backend.renderer().shm_formats());
    let render_node = EGLDevice::device_for_display(backend.renderer().egl_context().display())
        .ok()
        .and_then(|device| device.try_get_render_node().ok().flatten());
    let formats = backend.renderer().dmabuf_formats();
    crate::drm::create_dmabuf_global(state, formats, render_node);

    let damage_tracker = OutputDamageTracker::from_output(&output);
    let cursor_image = MemoryRenderBuffer::from_slice(
        &cursor::arrow_argb8888(),
        smithay::backend::allocator::Fourcc::Argb8888,
        (cursor::WIDTH as i32, cursor::HEIGHT as i32),
        1,
        Transform::Normal,
        None,
    );

    state.backend = Backend::Winit(Box::new(WinitData {
        backend,
        output,
        damage_tracker,
        cursor_image,
    }));

    event_loop
        .handle()
        .insert_source(winit, |event, _, state| match event {
            WinitEvent::Resized { size, .. } => {
                if let Backend::Winit(data) = &mut state.backend {
                    data.output.change_current_state(
                        Some(Mode {
                            size,
                            refresh: 60_000,
                        }),
                        None,
                        None,
                        None,
                    );
                }
                state.relayout();
            }
            WinitEvent::Input(event) => state.process_input_event(event),
            WinitEvent::Redraw => redraw(state),
            WinitEvent::CloseRequested => state.quit(),
            _ => (),
        })
        .map_err(|e| anyhow::anyhow!("source winit : {e}"))?;

    Ok(())
}

fn redraw(state: &mut Hubio) {
    let Backend::Winit(data) = &mut state.backend else {
        return;
    };
    let pointer = state.seat.get_pointer().expect("le siège a une souris");
    let size = data.backend.window_size();
    let damage = Rectangle::from_size(size);

    let rendered = match data.backend.bind() {
        Ok((renderer, mut framebuffer)) => {
            let elements = output_elements(
                renderer,
                &state.space,
                &data.output,
                Some(CursorDraw {
                    status: &state.cursor_status,
                    location: pointer.current_location(),
                    default_image: &data.cursor_image,
                }),
            );
            let result = data.damage_tracker.render_output(
                renderer,
                &mut framebuffer,
                0,
                &elements,
                CLEAR_COLOR,
            );
            if let Err(err) = &result {
                tracing::warn!(?err, "rendu de l'image");
            }
            result.is_ok()
        }
        Err(err) => {
            tracing::warn!(?err, "fenêtre indisponible pour le rendu");
            false
        }
    };
    if rendered {
        let mut feedback = crate::render::take_feedback(&state.space, &data.output);
        match data.backend.submit(Some(&[damage])) {
            // Pas d'instant précis dans une fenêtre : l'image est tenue pour
            // affichée dès qu'elle est envoyée à l'hôte.
            Ok(()) => feedback.presented::<_, smithay::utils::Monotonic>(
                crate::render::monotonic_now(),
                smithay::wayland::presentation::Refresh::Unknown,
                0,
                smithay::reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind::empty(),
            ),
            // Image perdue : le retour est abandonné (discarded) en tombant.
            Err(err) => tracing::warn!(?err, "affichage de l'image"),
        }
    }

    let output = data.output.clone();
    let elapsed = state.start_time.elapsed();
    for window in state.space.elements() {
        window.send_frame(&output, elapsed, Some(Duration::ZERO), |_, _| {
            Some(output.clone())
        });
    }

    // Image suivante dès que possible : la fenêtre se cale sur l'écran de l'hôte.
    if let Backend::Winit(data) = &mut state.backend {
        data.backend.window().request_redraw();
    }
}
