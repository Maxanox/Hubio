//! `hubio-compositor` : le compositeur Wayland de Hubio, écrit avec Smithay.
//!
//! Il remplace un bureau : au démarrage, il lance le shell Hubio et l'affiche
//! en plein écran. Chaque app Wayland lancée ensuite (par le shell ou à la main
//! avec `WAYLAND_DISPLAY`) s'ouvre elle aussi en plein écran, par-dessus. Pas
//! de barre, pas de fenêtres à déplacer : Hubio est l'interface.
//!
//! Deux modes d'affichage (voir `docs/compositeur.md`) :
//! - `winit` : dans une fenêtre, pour essayer sur un bureau existant ou sous
//!   WSLg ;
//! - `drm` : directement sur l'écran (DRM/KMS) avec libinput, pour QEMU et une
//!   vraie machine, lancé depuis un TTY ou par systemd.

mod cli;
mod control;
mod cursor;
mod drm;
mod handlers;
mod input;
mod layers;
mod native;
mod render;
mod shell;
mod state;
mod winit;

use std::process::Command;

use anyhow::{Context, Result};
use smithay::reexports::{calloop::EventLoop, wayland_server::Display};

use crate::cli::{Args, BackendChoice};
use crate::state::Hubio;

fn main() -> Result<()> {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(cli::Parsed::Run(args)) => args,
        Ok(cli::Parsed::Help) => {
            print!("{}", cli::HELP);
            return Ok(());
        }
        Err(message) => {
            eprintln!("hubio-compositor : {message}\n\n{}", cli::HELP);
            std::process::exit(2);
        }
    };

    let backend = args.backend.resolve();
    if backend == BackendChoice::Winit && prefer_x11() {
        // Sous WSLg, la connexion Wayland vers le compositeur de Windows casse
        // (« Broken pipe ») ; XWayland marche. winit choisit Wayland dès que
        // WAYLAND_DISPLAY existe : on le retire pour notre fenêtre (nos
        // programmes reçoivent de toute façon notre propre socket).
        // SAFETY : aucun autre thread n'existe encore (journal non démarré).
        #[allow(unsafe_code)]
        unsafe {
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("WAYLAND_SOCKET");
        }
    }

    // Journal sobre par défaut : nos messages, et seulement les alertes de Smithay.
    let filter = tracing_subscriber::EnvFilter::try_from_env("HUBIO_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,smithay=warn,winit=warn"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let mut event_loop: EventLoop<'static, Hubio> =
        EventLoop::try_new().context("création de la boucle d'événements")?;
    let display: Display<Hubio> = Display::new().context("création de l'affichage Wayland")?;
    let mut state = Hubio::new(&mut event_loop, display, &args)?;

    tracing::info!(?backend, socket = ?state.socket_name, "démarrage du compositeur");
    match backend {
        BackendChoice::Winit => winit::init(&mut event_loop, &mut state)?,
        BackendChoice::Drm => drm::init(&mut event_loop, &mut state)?,
        BackendChoice::Auto => unreachable!("resolve() choisit toujours un mode"),
    }

    // Sans socket de contrôle, l'accueil n'a pas de basculeur ; tout le reste marche.
    if let Err(err) = control::init(&mut state) {
        tracing::warn!(%err, "socket de contrôle indisponible");
    }

    if let Some(program) = args.command.first() {
        let mut command = Command::new(program);
        command.args(&args.command[1..]);
        prepare_child(&mut command, &state);
        let child = command
            .spawn()
            .with_context(|| format!("lancement du shell « {program} »"))?;
        tracing::info!(pid = child.id(), %program, "shell lancé");
        state.shell_pid = Some(child.id());
        state.shell_child = Some(child);
    } else {
        tracing::warn!("aucune commande donnée : le compositeur tourne à vide");
    }

    event_loop.run(None, &mut state, |state| {
        state.on_idle();
    })?;

    state.kill_overlays();
    state.native_running.kill_all();
    if let Some(mut child) = state.shell_child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(path) = &state.control_socket {
        control::cleanup(path);
    }
    tracing::info!("compositeur arrêté");
    Ok(())
}

fn is_wsl() -> bool {
    std::fs::read_to_string("/proc/version")
        .map(|v| v.to_lowercase().contains("microsoft"))
        .unwrap_or(false)
}

/// Sous WSL, la fenêtre passe par X11 (XWayland) ; HUBIO_WAYLAND=1 pour forcer Wayland.
fn prefer_x11() -> bool {
    is_wsl() && std::env::var_os("HUBIO_WAYLAND").is_none() && std::env::var_os("DISPLAY").is_some()
}

/// Prépare l'environnement d'un programme lancé dans le compositeur : il doit
/// parler à notre socket Wayland, et à rien d'autre.
pub fn prepare_child(command: &mut Command, state: &Hubio) {
    command
        .env("WAYLAND_DISPLAY", &state.socket_name)
        // Sans X11 : le programme ne doit pas s'afficher ailleurs que chez nous.
        .env_remove("DISPLAY")
        // hubio-shell choisit X11 sous WSL ; dans notre compositeur, c'est Wayland.
        .env("HUBIO_WAYLAND", "1")
        .env("XDG_SESSION_TYPE", "wayland")
        .env("HUBIO_COMPOSITOR", "1");
    if let Some(path) = &state.control_socket {
        command.env("HUBIO_COMPOSITOR_SOCKET", path);
    }
}
