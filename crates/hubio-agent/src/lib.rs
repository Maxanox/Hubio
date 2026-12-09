//! Harness des agents Hubio.
//!
//! - [`machine`] : la boucle, une machine d'états **sans entrée-sortie**
//!   (ni fichier, ni réseau, ni horloge, ni hasard ; voir
//!   `docs/architecture-harness.md`, section 4) ;
//! - [`pilot`] : le pilote, qui exécute les effets de la boucle en parlant au
//!   cœur à travers le trait [`pilot::Port`] (la socket est fournie par le
//!   lanceur ; les tests branchent un cœur en mémoire) ;
//! - [`declarative`] : les agents sans code (`hubio.toml` + `AGENTS.md`) ;
//! - [`resolve`] : ce que le lanceur `hubio-agent-run` doit démarrer. Le
//!   gabarit systemd `hubio-agent@<id>.service` le lance pour chaque agent.

use std::path::{Path, PathBuf};

pub mod declarative;
pub mod machine;
pub mod pilot;

use hubio_manifest::{ComponentId, Kind, Manifest};

/// Ce que le lanceur doit démarrer pour un agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// Un agent en code : l'exécutable `entry`, relatif au dossier du composant.
    Executable(PathBuf),
    /// Un agent déclaratif (`entry` = un `.md`) : la boucle de Hubio, avec ce
    /// fichier comme prompt système.
    Declarative(PathBuf),
}

/// Lit `<components>/<id>/hubio.toml` et dit quoi lancer.
///
/// Le dossier doit porter l'identifiant, le composant doit être un agent. Le
/// manifeste interdit déjà les `entry` absolus ou avec `..`.
pub fn resolve(components: &Path, id: &ComponentId) -> anyhow::Result<Launch> {
    let dir = components.join(id.as_str());
    let manifest = Manifest::from_path(dir.join("hubio.toml"))?;
    anyhow::ensure!(
        &manifest.id == id,
        "{} : l'id du manifeste ({}) n'est pas celui du dossier",
        dir.display(),
        manifest.id
    );
    anyhow::ensure!(manifest.kind == Kind::Agent, "{id} n'est pas un agent");
    let entry = dir.join(&manifest.entry);
    Ok(if manifest.entry.ends_with(".md") {
        Launch::Declarative(entry)
    } else {
        Launch::Executable(entry)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn components() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components")
    }

    #[test]
    fn resolves_the_sorter() {
        // Le rangeur est devenu un agent déclaratif.
        let id: ComponentId = "org.hubio.file-sorter".parse().unwrap();
        assert_eq!(
            resolve(&components(), &id).unwrap(),
            Launch::Declarative(components().join("org.hubio.file-sorter/AGENTS.md"))
        );
    }

    #[test]
    fn refuses_apps_and_unknown_components() {
        let hello: ComponentId = "org.hubio.hello".parse().unwrap();
        assert!(resolve(&components(), &hello).is_err());
        let nobody: ComponentId = "org.hubio.nobody".parse().unwrap();
        assert!(resolve(&components(), &nobody).is_err());
    }
}
