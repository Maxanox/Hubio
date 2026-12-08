//! `hubiod` : le démon du cœur Hubio.
//!
//! ```text
//! hubiod [--socket CHEMIN] [--components DOSSIER] [--policy policy.toml] [--audit audit.jsonl]
//! ```

use std::path::PathBuf;

use hubio_core::Core;
use hubio_core::audit::AuditLog;
use hubio_core::policy::Policy;

fn main() -> anyhow::Result<()> {
    let mut socket = hubio_core::client::default_socket();
    let mut components: Option<PathBuf> = None;
    let mut policy = Policy::default();
    let mut audit: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| anyhow::anyhow!("{arg} attend une valeur"))
        };
        match arg.as_str() {
            "--socket" => socket = value()?.into(),
            "--components" => components = Some(value()?.into()),
            "--policy" => policy = Policy::from_path(value()?)?,
            "--audit" => audit = Some(value()?.into()),
            "-h" | "--help" => {
                println!(
                    "hubiod [--socket CHEMIN] [--components DOSSIER] [--policy policy.toml] [--audit audit.jsonl]"
                );
                return Ok(());
            }
            other => anyhow::bail!("argument inconnu : {other}"),
        }
    }

    let audit = match audit {
        Some(path) => AuditLog::open(path)?,
        None => AuditLog::in_memory(),
    };
    let mut core = Core::new(policy, audit);
    if let Some(dir) = components {
        let n = core.load_components(&dir)?;
        eprintln!(
            "hubiod : {n} composant(s) chargé(s) depuis {}",
            dir.display()
        );
    }
    eprintln!("hubiod : écoute sur {}", socket.display());
    hubio_core::server::serve(socket, core)
}
