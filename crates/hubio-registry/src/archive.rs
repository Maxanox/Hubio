//! L'archive `.hubio` : le dossier d'un composant (son `hubio.toml` à la
//! racine), en tar compressé par zstd.
//!
//! Le dépaquetage ne fait confiance à rien : seulement des fichiers et des
//! dossiers ordinaires (ni liens, ni périphériques), des chemins relatifs
//! sans `..`, un nombre de fichiers et une taille bornés. Les droits Unix de
//! l'archive sont ignorés (0644 et 0755 pour les dossiers).

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, bail, ensure};

/// Fichiers au plus dans une archive (les mêmes limites que l'installation
/// d'un composant dans le cœur, qui refuserait au-delà).
pub const MAX_FILES: usize = 2_000;
/// Taille décompressée au plus ; c'est aussi le plafond d'une archive.
pub const MAX_UNPACKED: u64 = 64 * 1024 * 1024;

/// Construit l'archive d'un dossier de composant. Les fichiers sont pris
/// dans l'ordre alphabétique, sans dates ni propriétaires : deux
/// constructions du même dossier donnent les mêmes octets.
pub fn pack(dir: &Path) -> anyhow::Result<Vec<u8>> {
    ensure!(
        dir.join("hubio.toml").is_file(),
        "{} : pas de hubio.toml",
        dir.display()
    );
    let mut files = Vec::new();
    walk(dir, Path::new(""), &mut files)?;
    let mut builder = tar::Builder::new(Vec::new());
    builder.mode(tar::HeaderMode::Deterministic);
    for (rel, is_dir) in files {
        let mut header = tar::Header::new_gnu();
        if is_dir {
            header.set_entry_type(tar::EntryType::Directory);
            header.set_mode(0o755);
            header.set_size(0);
            header.set_mtime(0);
            builder.append_data(&mut header, &rel, std::io::empty())?;
        } else {
            let bytes = std::fs::read(dir.join(&rel))?;
            header.set_entry_type(tar::EntryType::Regular);
            header.set_mode(0o644);
            header.set_size(bytes.len() as u64);
            header.set_mtime(0);
            builder.append_data(&mut header, &rel, bytes.as_slice())?;
        }
    }
    let tar = builder.into_inner()?;
    Ok(zstd::encode_all(tar.as_slice(), 19)?)
}

fn walk(root: &Path, rel: &Path, out: &mut Vec<(PathBuf, bool)>) -> anyhow::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(root.join(rel))?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name();
        let path = rel.join(&name);
        let kind = e.file_type()?;
        // Les marques de Hubio ne voyagent pas, ni le résumé du Store (il va
        // dans les métadonnées signées).
        if name == ".install.json"
            || name == ".git"
            || (rel.as_os_str().is_empty() && name == "store-summary.txt")
        {
            continue;
        }
        if kind.is_dir() {
            out.push((path.clone(), true));
            walk(root, &path, out)?;
        } else if kind.is_file() {
            out.push((path, false));
        } else {
            bail!("{} : ni fichier ni dossier, refusé", path.display());
        }
    }
    Ok(())
}

/// Dépaquette `bytes` dans `dest`, qui ne doit pas exister.
pub fn unpack(bytes: &[u8], dest: &Path) -> anyhow::Result<()> {
    ensure!(!dest.exists(), "{} existe déjà", dest.display());
    std::fs::create_dir_all(dest)?;
    let result = unpack_into(bytes, dest);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(dest);
    }
    result
}

fn unpack_into(bytes: &[u8], dest: &Path) -> anyhow::Result<()> {
    let decoder = zstd::Decoder::new(bytes).context("archive .hubio illisible")?;
    // Une borne sur ce que rend la décompression, quoi que dise l'en-tête.
    let mut archive = tar::Archive::new(decoder.take(MAX_UNPACKED + 1));
    let mut count = 0usize;
    let mut total = 0u64;
    for entry in archive.entries()? {
        let mut entry = entry?;
        count += 1;
        ensure!(
            count <= MAX_FILES,
            "plus de {MAX_FILES} fichiers dans l'archive"
        );
        let rel = entry.path()?.into_owned();
        ensure!(
            !rel.as_os_str().is_empty()
                && rel.components().all(|c| matches!(c, Component::Normal(_))),
            "chemin refusé dans l'archive : {}",
            rel.display()
        );
        ensure!(
            rel != Path::new(".install.json"),
            "l'archive ne fournit pas la marque d'installation"
        );
        let target = dest.join(&rel);
        match entry.header().entry_type() {
            tar::EntryType::Directory => std::fs::create_dir_all(&target)?,
            tar::EntryType::Regular | tar::EntryType::Continuous => {
                let size = entry.header().size()?;
                total += size;
                ensure!(
                    total <= MAX_UNPACKED,
                    "archive trop grosse une fois ouverte"
                );
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                ensure!(
                    !target.exists(),
                    "{} en double dans l'archive",
                    rel.display()
                );
                let mut file = std::fs::File::create(&target)?;
                let copied = std::io::copy(&mut (&mut entry).take(size), &mut file)?;
                ensure!(copied == size, "{} : archive tronquée", rel.display());
            }
            other => bail!("{} : type {:?} refusé dans l'archive", rel.display(), other),
        }
    }
    ensure!(
        dest.join("hubio.toml").is_file(),
        "l'archive n'a pas de hubio.toml à sa racine"
    );
    Ok(())
}
