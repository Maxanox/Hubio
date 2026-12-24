//! `hubio-modeld` : le seul processus de Hubio qui parle aux modèles.
//!
//! ```text
//! hubio-modeld --socket /run/hubio-modeld/modeld.sock --config /etc/hubio/models.toml --state /var/lib/hubio-modeld --peer hubiod
//! hubio-modeld --socket /tmp/modeld.sock --provider scripted:tests/script.toml --peer any
//! hubio-modeld --socket /tmp/modeld.sock --provider scripted:… --state /tmp/st --cloud gemini
//! ```
//!
//! `--state` : le dossier où modeld garde le fournisseur dans le nuage
//! choisi dans les Réglages, et sa clé (fichier 0600). Sans lui, ce réglage
//! ne peut pas changer.
//!
//! `--cloud FOURNISSEUR[:MODÈLE]` (avec `--state`) : choisit d'office le
//! fournisseur dans le nuage, comme la page Réglages (`gemini`, `mistral`, `anthropic`,
//! `groq`…). La clé reste celle enregistrée dans les Réglages. Sans modèle,
//! celui déjà choisi pour ce fournisseur, sinon son modèle par défaut.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use hubio_models::server::{self, Peers};
use hubio_models::{CloudUpdate, Config, ProviderConfig, Router, cloud};

fn usage() -> ! {
    eprintln!(
        "usage : hubio-modeld --socket CHEMIN (--config FICHIER | --provider scripted:FICHIER | --provider openai:POINT_D_ACCÈS) [--state DOSSIER [--cloud FOURNISSEUR[:MODÈLE]]] [--peer COMPTE|any]"
    );
    std::process::exit(2)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut socket: Option<PathBuf> = None;
    let mut config: Option<PathBuf> = None;
    let mut provider: Option<String> = None;
    let mut state: Option<PathBuf> = None;
    let mut cloud: Option<String> = None;
    let mut peer = String::from("hubiod");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" => socket = args.next().map(Into::into),
            "--config" => config = args.next().map(Into::into),
            "--provider" => provider = args.next(),
            "--state" => state = args.next().map(Into::into),
            "--cloud" => cloud = args.next(),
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
    if let Some(spec) = cloud {
        choose_cloud(&router, &spec)?;
    }
    let router = Arc::new(router);
    let peers = if peer == "any" {
        Peers::Any
    } else {
        Peers::Uid(server::account_uid(&peer).with_context(|| format!("--peer {peer}"))?)
    };

    let listener = server::bind(&socket)?;
    let models: Vec<String> = router.models().iter().map(|m| m.id.clone()).collect();
    eprintln!(
        "hubio-modeld prêt sur {} ({} ; pairs : {peer})",
        socket.display(),
        models.join(", ")
    );
    tokio::select! {
        r = server::serve_path(listener, socket.clone(), router, peers) => r,
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}

/// `--cloud` : le fournisseur dans le nuage choisi au lancement.
fn choose_cloud(router: &Router, spec: &str) -> anyhow::Result<()> {
    let (provider, model) = spec.split_once(':').unwrap_or((spec, ""));
    let current = router.cloud_status()?;
    let model = if model.is_empty() && current.provider == provider {
        current.model
    } else {
        model.to_owned()
    };
    let status = router
        .set_cloud(&CloudUpdate {
            provider: provider.to_owned(),
            model,
            api_key: None,
            forget_key: false,
            endpoint: None,
        })
        .with_context(|| format!("--cloud {spec}"))?;
    if status.key_set {
        eprintln!(
            "hubio-modeld: cloud: {} ({})",
            status.provider, status.model
        );
    } else {
        eprintln!(
            "hubio-modeld: cloud: {} ({}), no API key yet: enter it in Settings › Cloud provider",
            status.provider, status.model
        );
    }
    Ok(())
}
