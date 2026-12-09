//! `file-sorter` : l'agent de rangement.
//!
//! ```text
//! file-sorter [--socket CHEMIN]
//! ```
//!
//! Il n'a besoin que de la socket du cœur : c'est le cœur qui touche aux
//! fichiers (dans sa racine des données, `hubiod --home`).

use hubio_agent_sorter::{Agent, Config};
use hubio_protocol::client::CoreClient;

fn main() -> anyhow::Result<()> {
    let mut socket = hubio_protocol::client::default_socket();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" => {
                socket = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--socket attend une valeur"))?
                    .into()
            }
            "-h" | "--help" => {
                println!("file-sorter [--socket CHEMIN]");
                return Ok(());
            }
            other => anyhow::bail!("argument inconnu : {other}"),
        }
    }

    let client = CoreClient::connect(&socket)
        .map_err(|e| anyhow::anyhow!("cœur injoignable sur {} : {e}", socket.display()))?;
    let config = Config::default();
    eprintln!(
        "file-sorter : range {} (par le cœur), en attente de tâches",
        config.source
    );
    Agent::new(client, config).serve()
}
