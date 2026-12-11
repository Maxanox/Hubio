//! Mode machine : le compositeur prend l'écran (DRM/KMS), le clavier et la
//! souris (libinput) directement, sans serveur graphique en dessous. C'est le
//! mode de l'image Hubio dans QEMU et sur une vraie machine.
//!
//! Volontairement simple pour le prototype : une seule carte graphique, un
//! seul écran (le premier branché), pas de branchement à chaud.

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use smithay::{
    backend::{
        allocator::{
            Format, Fourcc,
            dmabuf::Dmabuf,
            format::FormatSet,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmEvent, DrmEventMetadata, DrmEventTime, DrmNode, NodeType,
            compositor::FrameFlags,
            exporter::gbm::GbmFramebufferExporter,
            output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements},
        },
        egl::{EGLContext, EGLDevice, EGLDisplay},
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            ImportDma, ImportMemWl, element::memory::MemoryRenderBuffer, gles::GlesRenderer,
        },
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::{all_gpus, primary_gpu},
    },
    desktop::utils::OutputPresentationFeedback,
    output::{Mode as WlMode, Output, PhysicalProperties},
    reexports::{
        calloop::{
            EventLoop, LoopHandle,
            timer::{TimeoutAction, Timer},
        },
        drm::control::{Device as ControlDevice, ModeTypeFlags, connector, crtc},
        input::Libinput,
        rustix::fs::OFlags,
        wayland_protocols::wp::presentation_time::server::wp_presentation_feedback,
    },
    utils::{DeviceFd, Monotonic, Transform},
    wayland::presentation::Refresh,
};

use crate::{
    cursor,
    render::{CLEAR_COLOR, CursorDraw, HubioElement, monotonic_now, output_elements},
    state::{Backend, Hubio},
};

/// La donnée jointe à chaque image envoyée à l'écran : les retours de
/// présentation à envoyer aux apps quand elle sera affichée.
type HubioDrmOutput = DrmOutput<
    GbmAllocator<DrmDeviceFd>,
    GbmFramebufferExporter<DrmDeviceFd>,
    Option<OutputPresentationFeedback>,
    DrmDeviceFd,
>;

pub struct DrmData {
    session: LibSeatSession,
    renderer: GlesRenderer,
    // Garde le périphérique (et ses surfaces) en vie.
    _manager: DrmOutputManager<
        GbmAllocator<DrmDeviceFd>,
        GbmFramebufferExporter<DrmDeviceFd>,
        Option<OutputPresentationFeedback>,
        DrmDeviceFd,
    >,
    drm_output: HubioDrmOutput,
    output: Output,
    cursor_image: MemoryRenderBuffer,
    /// Faux pendant qu'on est sur une autre console (Ctrl+Alt+Fn).
    active: bool,
    /// Une image attend l'écran (le prochain « vblank »).
    frame_pending: bool,
    /// Un rendu est déjà programmé.
    render_scheduled: bool,
    refresh: Duration,
}

impl DrmData {
    pub fn import_dmabuf(&mut self, dmabuf: &Dmabuf) -> bool {
        self.renderer.import_dmabuf(dmabuf, None).is_ok()
    }

    pub fn change_vt(&mut self, vt: i32) {
        if let Err(err) = self.session.change_vt(vt) {
            tracing::warn!(?err, vt, "changement de console impossible");
        }
    }
}

/// Publie linux-dmabuf : les apps qui rendent avec le GPU (Servo via EGL)
/// nous passent leurs images sans copie. Commun aux deux modes.
pub fn create_dmabuf_global(state: &mut Hubio, formats: FormatSet, render_node: Option<DrmNode>) {
    use smithay::wayland::dmabuf::DmabufFeedbackBuilder;
    let formats: Vec<Format> = formats.into_iter().collect();
    let global = match render_node.and_then(|node| {
        DmabufFeedbackBuilder::new(node.dev_id(), formats.iter().copied())
            .build()
            .ok()
    }) {
        Some(feedback) => state
            .dmabuf_state
            .create_global_with_default_feedback::<Hubio>(&state.display_handle, &feedback),
        None => state
            .dmabuf_state
            .create_global::<Hubio>(&state.display_handle, formats),
    };
    state.dmabuf_global = Some(global);
}

pub fn init(event_loop: &mut EventLoop<'static, Hubio>, state: &mut Hubio) -> Result<()> {
    // La session (libseat, via logind ou seatd) nous donne l'écran et les
    // périphériques d'entrée sans être root, et gère Ctrl+Alt+Fn.
    let (mut session, notifier) = LibSeatSession::new()
        .map_err(|e| anyhow!("{e}"))
        .context("ouverture de la session (libseat) : lancez depuis une console (TTY) ou via systemd-logind/seatd")?;
    let seat_name = session.seat();

    let gpu_path = match std::env::var_os("HUBIO_DRM_DEVICE") {
        Some(path) => path.into(),
        None => match primary_gpu(&seat_name).ok().flatten() {
            Some(path) => path,
            None => all_gpus(&seat_name)
                .ok()
                .and_then(|gpus| gpus.into_iter().next())
                .context("aucune carte graphique (DRM) trouvée")?,
        },
    };
    tracing::info!(gpu = %gpu_path.display(), "carte graphique");

    let fd = session
        .open(
            &gpu_path,
            OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
        )
        .map_err(|e| anyhow!("{e}"))
        .with_context(|| format!("ouverture de {}", gpu_path.display()))?;
    let fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let node = DrmNode::from_file(&fd).ok();

    let (drm, drm_notifier) =
        DrmDevice::new(fd.clone(), true).map_err(|e| anyhow!("périphérique DRM : {e}"))?;
    let gbm = GbmDevice::new(fd.clone()).context("périphérique GBM")?;

    // SAFETY : `gbm` reste valide aussi longtemps que l'affichage EGL (il est
    // gardé par l'allocateur et le gestionnaire de sorties, qui vivent dans
    // `DrmData` avec le moteur de rendu).
    #[allow(unsafe_code)]
    let egl_display =
        unsafe { EGLDisplay::new(gbm.clone()) }.map_err(|e| anyhow!("affichage EGL : {e}"))?;
    let render_node = EGLDevice::device_for_display(&egl_display)
        .ok()
        .and_then(|device| device.try_get_render_node().ok().flatten())
        .or_else(|| node.and_then(|n| n.node_with_type(NodeType::Render)?.ok()));
    let context = EGLContext::new(&egl_display).map_err(|e| anyhow!("contexte EGL : {e}"))?;
    // SAFETY : le contexte EGL est neuf et n'est utilisé que par ce moteur.
    #[allow(unsafe_code)]
    let mut renderer =
        unsafe { GlesRenderer::new(context) }.map_err(|e| anyhow!("moteur de rendu GLES : {e}"))?;

    // L'écran : le premier connecteur branché, dans son mode préféré.
    let (connector, crtc, drm_mode) = pick_connector(&drm)?;
    let wl_mode = WlMode::from(drm_mode);
    let (phys_w, phys_h) = connector.size().unwrap_or((0, 0));
    let output_name = format!(
        "{}-{}",
        connector.interface().as_str(),
        connector.interface_id()
    );
    tracing::info!(écran = %output_name, taille = ?wl_mode.size, "écran");

    let output = Output::new(
        output_name,
        PhysicalProperties {
            size: (phys_w as i32, phys_h as i32).into(),
            subpixel: connector.subpixel().into(),
            make: "Hubio".into(),
            model: "Écran".into(),
        },
    );
    let _global = output.create_global::<Hubio>(&state.display_handle);
    output.change_current_state(
        Some(wl_mode),
        Some(Transform::Normal),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(wl_mode);
    state.space.map_output(&output, (0, 0));

    let allocator = GbmAllocator::new(
        gbm.clone(),
        GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
    );
    let exporter = GbmFramebufferExporter::new(gbm.clone(), render_node);
    let render_formats = renderer.egl_context().dmabuf_render_formats().clone();
    let mut manager = DrmOutputManager::new(
        drm,
        allocator,
        exporter,
        Some(gbm),
        [Fourcc::Abgr8888, Fourcc::Argb8888],
        render_formats,
    );
    let drm_output = manager
        .initialize_output::<_, HubioElement<GlesRenderer>>(
            crtc,
            drm_mode,
            &[connector.handle()],
            &output,
            None,
            &mut renderer,
            &DrmOutputRenderElements::default(),
        )
        .map_err(|e| anyhow!("initialisation de l'écran : {e}"))?;

    state.shm_state.update_formats(renderer.shm_formats());
    create_dmabuf_global(state, renderer.dmabuf_formats(), render_node);

    // La souris part du centre de l'écran.
    let center = (wl_mode.size.w as f64 / 2.0, wl_mode.size.h as f64 / 2.0);
    if let Some(pointer) = state.seat.get_pointer() {
        pointer.set_location(center.into());
    }

    let refresh_mhz = if wl_mode.refresh > 0 {
        wl_mode.refresh
    } else {
        60_000
    };
    let cursor_image = MemoryRenderBuffer::from_slice(
        &cursor::arrow_argb8888(),
        Fourcc::Argb8888,
        (cursor::WIDTH as i32, cursor::HEIGHT as i32),
        1,
        Transform::Normal,
        None,
    );

    // Clavier et souris : libinput, à travers la session.
    let mut libinput =
        Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.clone().into());
    libinput
        .udev_assign_seat(&seat_name)
        .map_err(|()| anyhow!("libinput : siège {seat_name} introuvable"))?;
    let handle = event_loop.handle();
    handle
        .insert_source(
            LibinputInputBackend::new(libinput.clone()),
            |event, _, state| {
                state.process_input_event(event);
            },
        )
        .map_err(|e| anyhow!("source libinput : {e}"))?;

    // L'écran a affiché l'image : on peut préparer la suivante.
    handle
        .insert_source(drm_notifier, |event, metadata, state| match event {
            DrmEvent::VBlank(_crtc) => frame_finished(state, metadata.as_ref()),
            DrmEvent::Error(err) => tracing::warn!(?err, "erreur DRM"),
        })
        .map_err(|e| anyhow!("source DRM : {e}"))?;

    // Ctrl+Alt+Fn : on rend l'écran à une autre console, puis on le reprend.
    handle
        .insert_source(notifier, move |event, _, state| {
            let Backend::Drm(data) = &mut state.backend else {
                return;
            };
            match event {
                SessionEvent::PauseSession => {
                    tracing::info!("session en pause (autre console)");
                    libinput.suspend();
                    data._manager.pause();
                    data.active = false;
                }
                SessionEvent::ActivateSession => {
                    tracing::info!("session reprise");
                    if libinput.resume().is_err() {
                        tracing::warn!("libinput ne reprend pas");
                    }
                    if let Err(err) = data._manager.activate(false) {
                        tracing::warn!(?err, "écran non réactivé");
                    }
                    data.active = true;
                    data.frame_pending = false;
                    schedule_render(state, Duration::ZERO);
                }
            }
        })
        .map_err(|e| anyhow!("source session : {e}"))?;

    state.backend = Backend::Drm(Box::new(DrmData {
        session,
        renderer,
        _manager: manager,
        drm_output,
        output,
        cursor_image,
        active: true,
        frame_pending: false,
        render_scheduled: false,
        refresh: Duration::from_secs_f64(1000.0 / refresh_mhz as f64),
    }));

    schedule_render(state, Duration::ZERO);
    Ok(())
}

/// Choisit l'écran : le premier connecteur branché, un contrôleur (CRTC)
/// compatible, et le mode préféré de l'écran.
fn pick_connector(
    drm: &DrmDevice,
) -> Result<(
    connector::Info,
    crtc::Handle,
    smithay::reexports::drm::control::Mode,
)> {
    let resources = drm
        .resource_handles()
        .context("lecture des ressources DRM")?;
    for handle in resources.connectors() {
        let Ok(info) = drm.get_connector(*handle, false) else {
            continue;
        };
        if info.state() != connector::State::Connected || info.modes().is_empty() {
            continue;
        }
        let crtc = info
            .encoders()
            .iter()
            .filter_map(|e| drm.get_encoder(*e).ok())
            .flat_map(|encoder| resources.filter_crtcs(encoder.possible_crtcs()))
            .next();
        let Some(crtc) = crtc else { continue };
        let mode = info
            .modes()
            .iter()
            .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
            .copied()
            .unwrap_or(info.modes()[0]);
        return Ok((info, crtc, mode));
    }
    bail!("aucun écran branché")
}

fn frame_finished(state: &mut Hubio, metadata: Option<&DrmEventMetadata>) {
    let Backend::Drm(data) = &mut state.backend else {
        return;
    };
    match data.drm_output.frame_submitted() {
        Ok(Some(Some(mut feedback))) => {
            // L'instant donné par le noyau si on l'a, sinon maintenant.
            let (time, seq) = metadata
                .map(|m| {
                    let time = match m.time {
                        DrmEventTime::Monotonic(t) => t,
                        DrmEventTime::Realtime(_) => monotonic_now(),
                    };
                    (time, m.sequence as u64)
                })
                .unwrap_or_else(|| (monotonic_now(), 0));
            feedback.presented::<_, Monotonic>(
                time,
                Refresh::fixed(data.refresh),
                seq,
                wp_presentation_feedback::Kind::Vsync
                    | wp_presentation_feedback::Kind::HwClock
                    | wp_presentation_feedback::Kind::HwCompletion,
            );
        }
        Ok(_) => {}
        Err(err) => tracing::warn!(?err, "image non affichée"),
    }
    data.frame_pending = false;
    schedule_render(state, Duration::ZERO);
}

/// Programme un rendu (un seul à la fois).
fn schedule_render(state: &mut Hubio, delay: Duration) {
    let Backend::Drm(data) = &mut state.backend else {
        return;
    };
    if data.render_scheduled {
        return;
    }
    data.render_scheduled = true;
    insert_render_timer(&state.loop_handle, delay);
}

fn insert_render_timer(handle: &LoopHandle<'static, Hubio>, delay: Duration) {
    let timer = if delay.is_zero() {
        Timer::immediate()
    } else {
        Timer::from_duration(delay)
    };
    let _ = handle.insert_source(timer, |_, _, state| {
        if let Backend::Drm(data) = &mut state.backend {
            data.render_scheduled = false;
        }
        render(state);
        TimeoutAction::Drop
    });
}

fn render(state: &mut Hubio) {
    let Backend::Drm(data) = &mut state.backend else {
        return;
    };
    if !data.active || data.frame_pending {
        return;
    }
    let pointer = state.seat.get_pointer().expect("le siège a une souris");
    let elements = output_elements(
        &mut data.renderer,
        &state.space,
        &data.output,
        Some(CursorDraw {
            status: &state.cursor_status,
            location: pointer.current_location(),
            default_image: &data.cursor_image,
        }),
    );

    let has_damage = match data.drm_output.render_frame(
        &mut data.renderer,
        &elements,
        CLEAR_COLOR,
        FrameFlags::DEFAULT,
    ) {
        Ok(result) => !result.is_empty,
        Err(err) => {
            tracing::warn!(?err, "rendu de l'image");
            false
        }
    };

    let mut queued = false;
    if has_damage {
        let feedback = crate::render::take_feedback(&state.space, &data.output);
        match data.drm_output.queue_frame(Some(feedback)) {
            Ok(()) => queued = true,
            Err(err) => tracing::warn!(?err, "envoi de l'image à l'écran"),
        }
    }
    data.frame_pending = queued;
    let refresh = data.refresh;

    let output = data.output.clone();
    let elapsed = state.start_time.elapsed();
    for window in state.space.elements() {
        window.send_frame(&output, elapsed, Some(refresh), |_, _| Some(output.clone()));
    }

    // Rien de neuf à afficher : on revérifie à la prochaine image.
    if !queued {
        schedule_render(state, refresh);
    }
}
