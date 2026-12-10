//! `hubio-shell` : lance l'interface de Hubio.
//!
//! ```text
//! hubio-shell [--engine servo|headless] [--socket CHEMIN | --embedded-core]
//!             [--ui DOSSIER] [--components DOSSIER] [--url hubio://ui/]
//!             [--app ID] [--user-apps DOSSIER]
//! ```
//!
//! `--embedded-core` fait tourner un cœur dans le processus (développement).
//! `--app ID` ouvre une fenêtre d'app : la page n'a accès qu'aux fichiers de
//! l'app et aux outils de fichiers permis par son `hubio.toml`
//! (`hubio://api/`, par la socket du cœur si elle répond). C'est ainsi que
//! l'accueil lance chaque app, dans sa propre fenêtre.
//! `--user-apps` : le dossier des apps générées par les agents (écrit par le
//! cœur, `hubiod --user-apps`), que le shell lance et sert comme les autres.

use std::path::PathBuf;
use std::sync::Arc;

use hubio_core::Core;
use hubio_core::audit::AuditLog;
use hubio_core::client::CoreClient;
use hubio_core::policy::Policy;
use hubio_shell::bridge::{Bridge, CoreLink};
use hubio_shell::session::{Compositor, Launcher};

fn main() -> anyhow::Result<()> {
    let mut engine = hubio_shell::engine::available()[0].to_owned();
    let mut socket = hubio_core::client::default_socket();
    let mut embedded = false;
    let mut ui = PathBuf::from("ui/build");
    let mut components = PathBuf::from("components");
    let mut url = "hubio://ui/".to_owned();
    let mut app: Option<String> = None;
    let mut user_apps: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| anyhow::anyhow!("{arg} attend une valeur"))
        };
        match arg.as_str() {
            "--engine" => engine = value()?,
            "--socket" => socket = value()?.into(),
            "--embedded-core" => embedded = true,
            "--ui" => ui = value()?.into(),
            "--components" => components = value()?.into(),
            "--url" => url = value()?,
            "--app" => app = Some(value()?),
            "--user-apps" => user_apps = Some(value()?.into()),
            "-h" | "--help" => {
                println!(
                    "hubio-shell [--engine {}] [--socket CHEMIN | --embedded-core] [--ui DOSSIER] [--components DOSSIER] [--url URL] [--app ID] [--user-apps DOSSIER]",
                    hubio_shell::engine::available().join("|")
                );
                return Ok(());
            }
            other => anyhow::bail!("argument inconnu : {other}"),
        }
    }

    if let Some(id) = app {
        // Sans cœur, l'app s'ouvre quand même, sans outils (503 sur hubio://api/).
        let core = match CoreClient::connect(&socket) {
            Ok(client) => Some(CoreLink::Socket(client)),
            Err(e) => {
                eprintln!(
                    "hubio-shell : app {id} sans outils, cœur injoignable sur {} ({e})",
                    socket.display()
                );
                None
            }
        };
        let bridge = Arc::new(Bridge::for_app_in(&id, &components, user_apps, core)?);
        let engine = hubio_shell::engine::by_name(&engine)?;
        eprintln!(
            "hubio-shell : app {id}, moteur {}, départ {url}",
            engine.name()
        );
        return engine.run(&url, bridge);
    }

    let launcher = Launcher {
        exe: std::env::current_exe()?,
        engine: engine.clone(),
        components_root: std::path::absolute(&components)?,
        socket: (!embedded).then(|| socket.clone()),
        user_apps: user_apps.as_ref().map(std::path::absolute).transpose()?,
    };
    let link = if embedded {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(&components)?;
        if let Some(dir) = &user_apps {
            core.load_user_apps(dir)?;
        }
        CoreLink::InProcess(Box::new(core))
    } else {
        CoreLink::Socket(CoreClient::connect(&socket).map_err(|e| {
            anyhow::anyhow!(
                "cœur injoignable sur {} ({e}) ; lancez hubiod ou passez --embedded-core",
                socket.display()
            )
        })?)
    };
    let bridge = Arc::new(
        Bridge::new(link, ui, components)
            .with_user_apps(user_apps)
            .with_session(launcher, Compositor::from_env()),
    );
    let engine = hubio_shell::engine::by_name(&engine)?;
    eprintln!("hubio-shell : moteur {}, départ {url}", engine.name());
    engine.run(&url, bridge)
}
