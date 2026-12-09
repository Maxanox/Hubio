//! `hubiod` : le démon du cœur Hubio.
//!
//! ```text
//! hubiod [--socket CHEMIN] [--components DOSSIER] [--policy policy.toml] [--audit audit.jsonl]
//!        [--identity peercred|declared]
//! ```
//!
//! `--identity` : `peercred` (défaut) identifie chaque appelant par son unité
//! systemd ; `declared` croit le champ `component` des requêtes, pour le
//! développement (`scripts/demo.sh`) seulement.

use std::path::PathBuf;

use hubio_core::Core;
use hubio_core::audit::AuditLog;
use hubio_core::identity::IdentityMode;
use hubio_core::policy::Policy;

fn main() -> anyhow::Result<()> {
    let mut socket = hubio_core::client::default_socket();
    let mut components: Option<PathBuf> = None;
    let mut policy = Policy::default();
    let mut audit: Option<PathBuf> = None;
    let mut identity = IdentityMode::Peercred;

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
            "--identity" => identity = value()?.parse()?,
            "-h" | "--help" => {
                println!(
                    "hubiod [--socket CHEMIN] [--components DOSSIER] [--policy policy.toml] [--audit audit.jsonl] [--identity peercred|declared]"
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
    if identity == IdentityMode::Declared {
        eprintln!("hubiod : mode développement, le champ « component » des requêtes fait foi");
    }
    eprintln!("hubiod : écoute sur {}", socket.display());
    hubio_core::server::serve(socket, core, identity)
}
