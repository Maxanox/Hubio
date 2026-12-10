//! `hubio-modeld` : le seul processus de Hubio qui parle aux modèles.
//!
//! ```text
//! hubio-modeld --socket /run/hubio-modeld/modeld.sock --config /etc/hubio/models.toml --state /var/lib/hubio-modeld --peer hubiod
//! hubio-modeld --socket /tmp/modeld.sock --provider scripted:tests/script.toml --peer any
//! ```
//!
//! `--state` : le dossier où modeld garde le fournisseur dans le nuage
//! choisi dans les Réglages, et sa clé (fichier 0600). Sans lui, ce réglage
//! ne peut pas changer.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use hubio_models::server::{self, Peers};
use hubio_models::{Config, ProviderConfig, Router, cloud};

fn usage() -> ! {
    eprintln!(
        "usage : hubio-modeld --socket CHEMIN (--config FICHIER | --provider scripted:FICHIER | --provider openai:POINT_D_ACCÈS) [--state DOSSIER] [--peer COMPTE|any]"
    );
    std::process::exit(2)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut socket: Option<PathBuf> = None;
    let mut config: Option<PathBuf> = None;
    let mut provider: Option<String> = None;
    let mut state: Option<PathBuf> = None;
    let mut peer = String::from("hubiod");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" => socket = args.next().map(Into::into),
            "--config" => config = args.next().map(Into::into),
            "--provider" => provider = args.next(),
            "--state" => state = args.next().map(Into::into),
            "--peer" => peer = args.next().unwrap_or_else(|| usage()),
            _ => usage(),
        }
    }
    let socket = socket.unwrap_or_else(|| usage());

    let config = match (config, provider) {
        (Some(path), None) => Config::from_path(path)?,
        (None, Some(spec)) => {
            let (kind, value) = spec.split_once(':').unwrap_or_else(|| usage());
            let mut p: ProviderConfig =
                toml::from_str(&format!("id = \"{kind}\"\nkind = \"{kind}\""))?;
            match kind {
                "scripted" => p.script = Some(value.into()),
                "openai" => {
                    p.endpoint = value.into();
                    p.model = "default".into();
                }
                _ => usage(),
            }
            Config { providers: vec![p] }
        }
        _ => usage(),
    };
    let mut router = Router::from_config(&config)?;
    if let Some(dir) = state {
        let store =
            cloud::Store::open(&dir).with_context(|| format!("--state {}", dir.display()))?;
        router = router.with_store(store);
    }
    let router = Arc::new(router);
    let peers = if peer == "any" {
        Peers::Any
    } else {
        Peers::Uid(server::account_uid(&peer).with_context(|| format!("--peer {peer}"))?)
    };

    let _ = std::fs::remove_file(&socket);
    let listener = tokio::net::UnixListener::bind(&socket)
        .with_context(|| format!("socket {}", socket.display()))?;
    // Lisible par tous : le contrôle d'accès se fait par SO_PEERCRED.
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o666))?;
    let models: Vec<String> = router.models().iter().map(|m| m.id.clone()).collect();
    eprintln!(
        "hubio-modeld prêt sur {} ({} ; pairs : {peer})",
        socket.display(),
        models.join(", ")
    );
    tokio::select! {
        r = server::serve(listener, router, peers) => r,
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}
