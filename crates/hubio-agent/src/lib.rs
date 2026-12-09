//! Harness des agents Hubio.
//!
//! Aujourd'hui cette crate ne fournit que le lanceur, `hubio-agent-run`, que
//! le gabarit systemd `hubio-agent@<id>.service` démarre pour chaque agent.
//! La boucle (machine d'états sans entrée-sortie, voir
//! `docs/architecture-harness.md`, section 4) arrivera à l'étape 5 du plan.

use std::path::{Path, PathBuf};

use hubio_manifest::{ComponentId, Kind, Manifest};

/// Ce que le lanceur doit démarrer pour un agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// Un agent en code : l'exécutable `entry`, relatif au dossier du composant.
    Executable(PathBuf),
    /// Un agent déclaratif (`entry` = un `.md`) : pris en charge à l'étape 6.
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
        let id: ComponentId = "org.hubio.file-sorter".parse().unwrap();
        assert_eq!(
            resolve(&components(), &id).unwrap(),
            Launch::Executable(components().join("org.hubio.file-sorter/bin/file-sorter"))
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
