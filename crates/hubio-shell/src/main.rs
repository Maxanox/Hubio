//! `hubio-shell` : lance l'interface de Hubio.
//!
//! ```text
//! hubio-shell [--engine servo|headless] [--socket CHEMIN | --embedded-core]
//!             [--ui DOSSIER] [--components DOSSIER] [--url hubio://ui/]
//! ```
//!
//! `--embedded-core` fait tourner un cœur dans le processus (développement).

use std::path::PathBuf;
use std::sync::Arc;

use hubio_core::Core;
use hubio_core::audit::AuditLog;
use hubio_core::client::CoreClient;
use hubio_core::policy::Policy;
use hubio_shell::bridge::{Bridge, CoreLink};

fn main() -> anyhow::Result<()> {
    let mut engine = hubio_shell::engine::available()[0].to_owned();
    let mut socket = hubio_core::client::default_socket();
    let mut embedded = false;
    let mut ui = PathBuf::from("ui/build");
    let mut components = PathBuf::from("components");
    let mut url = "hubio://ui/".to_owned();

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
            "-h" | "--help" => {
                println!(
                    "hubio-shell [--engine {}] [--socket CHEMIN | --embedded-core] [--ui DOSSIER] [--components DOSSIER] [--url URL]",
                    hubio_shell::engine::available().join("|")
                );
                return Ok(());
            }
            other => anyhow::bail!("argument inconnu : {other}"),
        }
    }

    let link = if embedded {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(&components)?;
        CoreLink::InProcess(Box::new(core))
    } else {
        CoreLink::Socket(CoreClient::connect(&socket).map_err(|e| {
            anyhow::anyhow!(
                "cœur injoignable sur {} ({e}) ; lancez hubiod ou passez --embedded-core",
                socket.display()
            )
        })?)
    };
    let bridge = Arc::new(Bridge::new(link, ui, components));
    let engine = hubio_shell::engine::by_name(&engine)?;
    eprintln!("hubio-shell : moteur {}, départ {url}", engine.name());
    engine.run(&url, bridge)
}
