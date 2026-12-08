//! Journal d'audit : une ligne JSON par événement, ajoutée en fin de fichier.
//!
//! Chaque entrée porte l'empreinte SHA-256 de la précédente (`prev`) et la
//! sienne (`hash`), calculée sur l'entrée sans son champ `hash`. Modifier ou
//! retirer une ligne casse la chaîne, ce que [`verify`] détecte. Ce n'est pas
//! une signature : quelqu'un qui peut réécrire tout le fichier peut refaire la
//! chaîne. Ça suffit pour le prototype.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub seq: u64,
    pub ts_ms: u64,
    /// Qui agit : `user`, `core`, ou l'id d'un composant.
    pub actor: String,
    pub event: serde_json::Value,
    pub prev: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hash: String,
}

impl Entry {
    fn digest(&self) -> String {
        let mut unhashed = self.clone();
        unhashed.hash.clear();
        let bytes = serde_json::to_vec(&unhashed).expect("une entrée se sérialise toujours");
        hex::encode(Sha256::digest(bytes))
    }
}

pub struct AuditLog {
    path: Option<PathBuf>,
    file: Option<File>,
    last_hash: String,
    next_seq: u64,
    recent: Vec<Entry>,
}

impl AuditLog {
    /// Un journal tenu en mémoire seulement (tests, essais).
    pub fn in_memory() -> Self {
        Self {
            path: None,
            file: None,
            last_hash: GENESIS.to_owned(),
            next_seq: 0,
            recent: Vec::new(),
        }
    }

    /// Ouvre (ou crée) le journal et reprend la chaîne là où elle s'arrête.
    pub fn open(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let existing = if path.exists() {
            verify(&path)?
        } else {
            Vec::new()
        };
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let (last_hash, next_seq) = existing
            .last()
            .map(|e| (e.hash.clone(), e.seq + 1))
            .unwrap_or_else(|| (GENESIS.to_owned(), 0));
        Ok(Self {
            path: Some(path),
            file: Some(file),
            last_hash,
            next_seq,
            recent: existing,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn record(&mut self, actor: &str, event: serde_json::Value) -> anyhow::Result<&Entry> {
        let ts_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let mut entry = Entry {
            seq: self.next_seq,
            ts_ms,
            actor: actor.to_owned(),
            event,
            prev: self.last_hash.clone(),
            hash: String::new(),
        };
        entry.hash = entry.digest();
        if let Some(file) = &mut self.file {
            let mut line = serde_json::to_vec(&entry)?;
            line.push(b'\n');
            file.write_all(&line)?;
            file.flush()?;
        }
        self.last_hash = entry.hash.clone();
        self.next_seq += 1;
        self.recent.push(entry);
        Ok(self.recent.last().expect("on vient de l'ajouter"))
    }

    /// Les `limit` dernières entrées, de la plus ancienne à la plus récente.
    pub fn tail(&self, limit: usize) -> &[Entry] {
        &self.recent[self.recent.len().saturating_sub(limit)..]
    }
}

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("ligne {line} : {msg}")]
    Broken { line: usize, msg: String },
}

/// Relit tout le journal et vérifie la chaîne d'empreintes.
pub fn verify(path: impl AsRef<Path>) -> anyhow::Result<Vec<Entry>> {
    let reader = BufReader::new(File::open(path)?);
    let mut prev = GENESIS.to_owned();
    let mut entries = Vec::new();
    for (i, line) in reader.lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let broken = |msg: &str| VerifyError::Broken {
            line: i + 1,
            msg: msg.to_owned(),
        };
        let entry: Entry = serde_json::from_str(&line).map_err(|e| broken(&e.to_string()))?;
        if entry.prev != prev {
            return Err(broken("le champ prev ne suit pas l'entrée précédente").into());
        }
        if entry.digest() != entry.hash {
            return Err(broken("l'empreinte ne correspond pas au contenu").into());
        }
        if entry.seq != entries.len() as u64 {
            return Err(broken("numéro de séquence inattendu").into());
        }
        prev = entry.hash.clone();
        entries.push(entry);
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chain_survives_reopen_and_detects_tampering() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        {
            let mut log = AuditLog::open(&path).unwrap();
            log.record("user", json!({"type": "task_created", "task": 1}))
                .unwrap();
            log.record(
                "org.hubio.file-sorter",
                json!({"type": "capability_requested"}),
            )
            .unwrap();
        }
        {
            let mut log = AuditLog::open(&path).unwrap();
            assert_eq!(log.tail(10).len(), 2);
            log.record("core", json!({"type": "decision"})).unwrap();
        }
        assert_eq!(verify(&path).unwrap().len(), 3);

        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replace("task_created", "task_deleted")).unwrap();
        assert!(verify(&path).is_err());
    }
}
