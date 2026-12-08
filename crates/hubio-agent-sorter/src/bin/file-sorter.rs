//! `file-sorter` : l'agent de rangement.
//!
//! ```text
//! file-sorter [--socket CHEMIN] [--home DOSSIER]
//! ```

use hubio_agent_sorter::{Agent, Config};
use hubio_protocol::client::CoreClient;

fn main() -> anyhow::Result<()> {
    let mut socket = hubio_protocol::client::default_socket();
    // HOME n'est lu que si --home manque : un service systemd n'a pas de HOME.
    let mut home: Option<std::path::PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| anyhow::anyhow!("{arg} attend une valeur"))
        };
        match arg.as_str() {
            "--socket" => socket = value()?.into(),
            "--home" => home = Some(value()?.into()),
            "-h" | "--help" => {
                println!("file-sorter [--socket CHEMIN] [--home DOSSIER]");
                return Ok(());
            }
            other => anyhow::bail!("argument inconnu : {other}"),
        }
    }

    let home = match home {
        Some(home) => home,
        None => std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("HOME n'est pas défini ; passez --home"))?,
    };

    let client = CoreClient::connect(&socket)
        .map_err(|e| anyhow::anyhow!("cœur injoignable sur {} : {e}", socket.display()))?;
    eprintln!(
        "file-sorter : range {}/Downloads, en attente de tâches",
        home.display()
    );
    Agent::new(client, Config::new(home)).serve()
}
