//! Construire et signer un registre de paquets Hubio (outil de développement).
//!
//! ```text
//! hubio-registry init     DIR --keys KEYS [--name NOM]
//! hubio-registry delegate DIR --keys KEYS NOM --prefix PRÉFIXE [--publisher « Nom affiché »]
//! hubio-registry publish  DIR --keys KEYS COMPOSANT [--publisher NOM] [--summary TEXTE]
//!                         (sans --summary : COMPOSANT/store-summary.txt)
//! hubio-registry resign   DIR --keys KEYS
//! hubio-registry rotate   DIR --keys KEYS ROLE
//! ```
//!
//! `DIR` est le dossier publié ; `KEYS` garde les clés privées et ne se
//! publie pas. La racine à livrer dans l'image est le premier
//! `DIR/1.root.json` (le cœur suit ensuite les rotations).

use std::path::PathBuf;

use anyhow::{Context, bail};
use hubio_registry::PackageInfo;
use hubio_registry::publish::Repo;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let usage = "hubio-registry init|delegate|publish|resign|rotate DIR --keys KEYS …";
    let command = args.next().context(usage)?;
    let mut positional = Vec::new();
    let mut keys: Option<PathBuf> = None;
    let mut name: Option<String> = None;
    let mut prefix: Option<String> = None;
    let mut publisher: Option<String> = None;
    let mut summary: Option<String> = None;
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .with_context(|| format!("{arg} attend une valeur"))
        };
        match arg.as_str() {
            "--keys" => keys = Some(value()?.into()),
            "--name" => name = Some(value()?),
            "--prefix" => prefix = Some(value()?),
            "--publisher" => publisher = Some(value()?),
            "--summary" => summary = Some(value()?),
            "-h" | "--help" => {
                println!("{usage}");
                return Ok(());
            }
            other if other.starts_with("--") => bail!("argument inconnu : {other}"),
            _ => positional.push(arg),
        }
    }
    let dir = positional.first().context(usage)?;
    let repo = Repo::open(dir, keys.context("--keys DOSSIER est obligatoire")?);
    match command.as_str() {
        "init" => {
            repo.init(name.as_deref().unwrap_or("Registre de développement"))?;
            println!("registre créé : racine à livrer {}/1.root.json", dir);
        }
        "delegate" => {
            let role = positional
                .get(1)
                .context("delegate DIR NOM --prefix PRÉFIXE")?;
            let prefix = prefix.context("--prefix est obligatoire")?;
            repo.delegate(role, publisher.as_deref().unwrap_or(role), &prefix)?;
            println!("éditeur {role} : identifiants {prefix} et {prefix}.*");
        }
        "publish" => {
            let src = PathBuf::from(positional.get(1).context("publish DIR COMPOSANT")?);
            let m = hubio_manifest::Manifest::from_path(src.join("hubio.toml"))
                .with_context(|| format!("{}/hubio.toml", src.display()))?;
            let kind = serde_json::to_value(m.kind)?
                .as_str()
                .context("sorte de composant")?
                .to_string();
            let info = PackageInfo {
                id: m.id.to_string(),
                version: m.version.to_string(),
                kind,
                name: m.name.clone(),
                // Sans --summary : store-summary.txt du composant, s'il existe.
                summary: summary.unwrap_or_else(|| {
                    std::fs::read_to_string(src.join("store-summary.txt"))
                        .map(|s| s.trim().to_string())
                        .unwrap_or_default()
                }),
            };
            let path = repo.publish(&src, info, publisher.as_deref())?;
            println!("publié : {path}");
        }
        "resign" => repo.resign()?,
        "rotate" => repo.rotate(positional.get(1).context("rotate DIR ROLE")?)?,
        other => bail!("commande inconnue : {other} ({usage})"),
    }
    Ok(())
}
