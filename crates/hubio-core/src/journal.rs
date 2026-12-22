//! Journal des tâches : la source de vérité du cœur.
//!
//! Chaque changement d'état d'une tâche est un événement ([`TaskEvent`]),
//! ajouté à `<état>/tasks/<id>/journal.jsonl` (une ligne JSON, `fsync` à
//! chaque entrée). Au démarrage, le cœur relit tous les journaux et rejoue
//! les événements : tâches, demandes en attente, budgets et autorisations
//! reviennent tels qu'ils étaient. Un redémarrage de `hubiod` ne perd plus
//! rien.
//!
//! Les contenus écrits par l'utilisateur ou un agent (description d'une tâche,
//! plus tard les prompts et les résultats d'outils) ne sont pas dans le
//! journal : ils vont dans des blocs adressés par leur SHA-256, chiffrés au
//! repos (XChaCha20-Poly1305), sous `<état>/blobs/`. Le journal n'en garde que
//! la référence `{"$blob": "<empreinte>"}`. Un bloc plus vieux que la durée
//! de conservation (30 jours par défaut) est effacé ; l'empreinte reste.
//!
//! La clé vient de l'identifiant systemd `journal-key` quand il existe
//! (`$CREDENTIALS_DIRECTORY/journal-key`), sinon de `<état>/journal.key`,
//! créé au premier démarrage (lisible du seul compte du cœur). La lier au TPM
//! viendra avec `LoadCredentialEncrypted=`.
//!
//! Sans dossier d'état (tests, cœur embarqué du shell), tout reste en mémoire.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::protocol::{Seq, TaskId};

pub use crate::protocol::TaskEvent;

/// Durée de conservation des blocs par défaut (décision du 8 décembre 2026).
pub const DEFAULT_RETENTION: Duration = Duration::from_secs(30 * 24 * 3600);

const NONCE_LEN: usize = 24;

/// Une référence à un bloc, telle qu'elle apparaît dans le corps d'un événement.
pub fn blob_ref(hash: &str) -> Value {
    serde_json::json!({ "$blob": hash })
}

pub struct Journal {
    store: Store,
}

enum Store {
    Memory {
        blobs: BTreeMap<String, String>,
    },
    Disk {
        dir: PathBuf,
        cipher: Box<XChaCha20Poly1305>,
        files: BTreeMap<TaskId, File>,
    },
}

/// Ce que le cœur retrouve à l'ouverture.
pub struct Replay {
    pub events: Vec<TaskEvent>,
    /// Lignes illisibles ignorées (fin de fichier coupée par un arrêt brutal).
    pub skipped: usize,
}

impl Journal {
    pub fn in_memory() -> Self {
        Self {
            store: Store::Memory {
                blobs: BTreeMap::new(),
            },
        }
    }

    /// Ouvre (ou crée) le journal dans `dir`, efface les blocs plus vieux que
    /// `retention`, et rend tous les événements, triés par numéro.
    pub fn open(dir: impl AsRef<Path>, retention: Duration) -> anyhow::Result<(Self, Replay)> {
        let dir = dir.as_ref().to_owned();
        std::fs::create_dir_all(dir.join("tasks"))?;
        std::fs::create_dir_all(dir.join("blobs"))?;
        let key = load_or_create_key(&dir)?;
        let cipher = XChaCha20Poly1305::new_from_slice(&key)
            .map_err(|_| anyhow::anyhow!("invalid journal key"))?;

        let mut replay = Replay {
            events: Vec::new(),
            skipped: 0,
        };
        for entry in std::fs::read_dir(dir.join("tasks"))? {
            let path = entry?.path().join("journal.jsonl");
            if !path.is_file() {
                continue;
            }
            // A last line cut short was never confirmed: it goes, so that
            // the next event starts on its own line.
            let whole = |line: &[u8]| serde_json::from_slice::<TaskEvent>(line).is_ok();
            if let Some(cut) = crate::files::repair_tail(&path, whole)? {
                eprintln!(
                    "hubiod: {}: incomplete last line removed ({} bytes)",
                    path.display(),
                    cut.len()
                );
                replay.skipped += 1;
            }
            // Bytes, not text: a damaged line is skipped alone, even when
            // it is not UTF-8.
            for line in BufReader::new(File::open(&path)?).split(b'\n') {
                let line = line?;
                if line.trim_ascii().is_empty() {
                    continue;
                }
                match serde_json::from_slice::<TaskEvent>(&line) {
                    Ok(event) => replay.events.push(event),
                    Err(e) => {
                        eprintln!("hubiod: {}: line ignored ({e})", path.display());
                        replay.skipped += 1;
                    }
                }
            }
        }
        replay.events.sort_by_key(|e| e.seq);
        purge_blobs(&dir.join("blobs"), retention)?;

        Ok((
            Self {
                store: Store::Disk {
                    dir,
                    cipher: Box::new(cipher),
                    files: BTreeMap::new(),
                },
            },
            replay,
        ))
    }

    /// Ajoute un événement, durablement, avant que le cœur ne l'applique.
    pub fn append(&mut self, event: &TaskEvent) -> anyhow::Result<()> {
        let Store::Disk { dir, files, .. } = &mut self.store else {
            return Ok(());
        };
        let file = match files.entry(event.task) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let task_dir = dir.join("tasks").join(event.task.to_string());
                std::fs::create_dir_all(&task_dir)?;
                entry.insert(
                    OpenOptions::new()
                        .create(true)
                        .append(true)
                        .mode(0o600)
                        .open(task_dir.join("journal.jsonl"))?,
                )
            }
        };
        let mut line = serde_json::to_vec(event)?;
        line.push(b'\n');
        crate::files::append_line(file, &line, true)?;
        Ok(())
    }

    /// Efface les blocs plus vieux que `retention` (réglage changé en
    /// cours de route ; au démarrage, [`Journal::open`] le fait).
    pub fn purge(&self, retention: Duration) -> anyhow::Result<()> {
        if let Store::Disk { dir, .. } = &self.store {
            purge_blobs(&dir.join("blobs"), retention)?;
        }
        Ok(())
    }

    /// Range un contenu dans un bloc chiffré et rend son empreinte.
    pub fn put_blob(&mut self, text: &str) -> anyhow::Result<String> {
        let hash = hex::encode(Sha256::digest(text.as_bytes()));
        match &mut self.store {
            Store::Memory { blobs } => {
                blobs.insert(hash.clone(), text.to_owned());
            }
            Store::Disk { dir, cipher, .. } => {
                let path = dir.join("blobs").join(&hash);
                if path.exists() {
                    // Written again: its retention starts again too.
                    let _ = OpenOptions::new()
                        .append(true)
                        .open(&path)
                        .and_then(|f| f.set_modified(SystemTime::now()));
                } else {
                    let mut nonce = [0u8; NONCE_LEN];
                    getrandom::fill(&mut nonce)
                        .map_err(|e| anyhow::anyhow!("randomness unavailable: {e}"))?;
                    let sealed = cipher
                        .encrypt(XNonce::from_slice(&nonce), text.as_bytes())
                        .map_err(|_| anyhow::anyhow!("encryption failed"))?;
                    let tmp = path.with_extension("tmp");
                    let mut file = OpenOptions::new()
                        .create(true)
                        .write(true)
                        .truncate(true)
                        .mode(0o600)
                        .open(&tmp)?;
                    file.write_all(&nonce)?;
                    file.write_all(&sealed)?;
                    file.sync_data()?;
                    std::fs::rename(&tmp, &path)?;
                }
            }
        }
        Ok(hash)
    }

    /// Le contenu d'un bloc, ou `None` s'il a été effacé (ou est illisible).
    pub fn get_blob(&self, hash: &str) -> Option<String> {
        match &self.store {
            Store::Memory { blobs } => blobs.get(hash).cloned(),
            Store::Disk { dir, cipher, .. } => {
                // L'empreinte vient du journal, mais on ne lui fait pas
                // confiance pour construire un chemin.
                if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                let data = std::fs::read(dir.join("blobs").join(hash)).ok()?;
                if data.len() < NONCE_LEN {
                    return None;
                }
                let (nonce, sealed) = data.split_at(NONCE_LEN);
                let plain = cipher.decrypt(XNonce::from_slice(nonce), sealed).ok()?;
                String::from_utf8(plain).ok()
            }
        }
    }

    /// Whether what it keeps outlives the process.
    pub(crate) fn is_saved(&self) -> bool {
        matches!(self.store, Store::Disk { .. })
    }

    /// Remplace, dans un corps d'événement, chaque `{"$blob": h}` par le
    /// contenu du bloc (`null` s'il a été effacé). Pour un lecteur qui a le
    /// droit de lire la tâche.
    pub fn render(&self, body: &Value) -> Value {
        match body {
            Value::Object(map) => {
                if map.len() == 1
                    && let Some(Value::String(hash)) = map.get("$blob")
                {
                    return self
                        .get_blob(hash)
                        .map(Value::String)
                        .unwrap_or(Value::Null);
                }
                Value::Object(
                    map.iter()
                        .map(|(k, v)| (k.clone(), self.render(v)))
                        .collect(),
                )
            }
            Value::Array(items) => Value::Array(items.iter().map(|v| self.render(v)).collect()),
            other => other.clone(),
        }
    }
}

/// Le plus grand numéro d'événement, pour reprendre la numérotation.
pub fn last_seq(events: &[TaskEvent]) -> Seq {
    events.iter().map(|e| e.seq).max().unwrap_or(0)
}

fn load_or_create_key(dir: &Path) -> anyhow::Result<[u8; 32]> {
    let credential = std::env::var_os("CREDENTIALS_DIRECTORY")
        .map(|d| Path::new(&d).join("journal-key"))
        .filter(|p| p.is_file());
    let path = credential.unwrap_or_else(|| dir.join("journal.key"));
    if !path.exists() {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(|e| anyhow::anyhow!("randomness unavailable: {e}"))?;
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(&key)?;
        file.sync_all()?;
        return Ok(key);
    }
    let bytes = std::fs::read(&path)?;
    bytes
        .as_slice()
        .try_into()
        .map_err(|_| anyhow::anyhow!("{}: the key must be 32 bytes", path.display()))
}

fn purge_blobs(dir: &Path, retention: Duration) -> anyhow::Result<()> {
    let now = SystemTime::now();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let old = entry
            .metadata()?
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age > retention);
        if old {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(seq: Seq, task: TaskId) -> TaskEvent {
        TaskEvent {
            seq,
            ts_ms: 0,
            task,
            kind: "test".into(),
            op: None,
            body: serde_json::json!({"n": seq}),
        }
    }

    #[test]
    fn events_survive_a_reopen_in_order() {
        let dir = tempfile::tempdir().unwrap();
        {
            let (mut j, replay) = Journal::open(dir.path(), DEFAULT_RETENTION).unwrap();
            assert!(replay.events.is_empty());
            j.append(&event(1, 1)).unwrap();
            j.append(&event(2, 2)).unwrap();
            j.append(&event(3, 1)).unwrap();
        }
        // Une fin de fichier coupée par un arrêt brutal est ignorée.
        let path = dir.path().join("tasks/1/journal.jsonl");
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(b"{\"seq\":4,\"ts_").unwrap();

        let (_, replay) = Journal::open(dir.path(), DEFAULT_RETENTION).unwrap();
        let seqs: Vec<_> = replay.events.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, [1, 2, 3]);
        assert_eq!(replay.skipped, 1);
        assert_eq!(last_seq(&replay.events), 3);
    }

    #[test]
    fn blobs_are_encrypted_and_rendered() {
        let dir = tempfile::tempdir().unwrap();
        let (mut j, _) = Journal::open(dir.path(), DEFAULT_RETENTION).unwrap();
        let hash = j.put_blob("Ranger mes factures EDF").unwrap();
        let raw = std::fs::read(dir.path().join("blobs").join(&hash)).unwrap();
        assert!(!raw.windows(8).any(|w| w == b"factures"));
        let body = serde_json::json!({"description": blob_ref(&hash), "budget": 3});
        assert_eq!(
            j.render(&body),
            serde_json::json!({"description": "Ranger mes factures EDF", "budget": 3})
        );

        // Même clé après réouverture.
        let (j, _) = Journal::open(dir.path(), DEFAULT_RETENTION).unwrap();
        assert_eq!(
            j.get_blob(&hash).as_deref(),
            Some("Ranger mes factures EDF")
        );
        // Une empreinte qui n'en est pas une ne sort pas du dossier.
        assert_eq!(j.get_blob("../journal.key"), None);

        // Conservation à zéro : le bloc est effacé, la référence rend null.
        std::thread::sleep(Duration::from_millis(20));
        let (j, _) = Journal::open(dir.path(), Duration::from_millis(1)).unwrap();
        assert_eq!(j.render(&body)["description"], Value::Null);
    }

    #[test]
    fn memory_journal_keeps_blobs() {
        let mut j = Journal::in_memory();
        let hash = j.put_blob("x").unwrap();
        assert_eq!(j.get_blob(&hash).as_deref(), Some("x"));
        j.append(&event(1, 1)).unwrap();
    }
}
