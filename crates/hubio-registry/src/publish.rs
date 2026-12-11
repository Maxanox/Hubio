//! Construire et signer un registre (outil de développement et tests).
//!
//! Un registre est un dossier servi tel quel (HTTPS ou `file:`) :
//!
//! ```text
//! 1.root.json  2.root.json …   racines successives
//! timestamp.json snapshot.json targets.json
//! delegated/<éditeur>.json
//! packages/<id>/<version>.hubio
//! ```
//!
//! Les clés privées sont rangées à part (`keys/`, à ne pas publier) : une
//! par rôle, une par éditeur. C'est un outil de développement : un vrai
//! registre garde la clé racine hors ligne et signe à plusieurs.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use ed25519_dalek::SigningKey;
use serde::Serialize;

use crate::metadata::{
    self, Delegation, Delegations, MetaRef, PackageInfo, ROLE_ROOT, ROLE_SNAPSHOT, ROLE_TARGETS,
    ROLE_TIMESTAMP, RoleKeys, Root, Snapshot, Target, Targets, Timestamp, sha256_hex,
};

const DAY: u64 = 24 * 3600;

pub fn now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Un registre en construction : `dir` est publié, `keys` ne l'est pas.
pub struct Repo {
    pub dir: PathBuf,
    pub keys: PathBuf,
}

fn read_key(path: &Path) -> anyhow::Result<SigningKey> {
    let text = std::fs::read_to_string(path).with_context(|| format!("{}", path.display()))?;
    let bytes: [u8; 32] = hex::decode(text.trim())?
        .try_into()
        .map_err(|_| anyhow::anyhow!("{} : clé de mauvaise longueur", path.display()))?;
    Ok(SigningKey::from_bytes(&bytes))
}

fn write_key(path: &Path, key: &SigningKey) -> anyhow::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("{}", path.display()))?;
    writeln!(f, "{}", hex::encode(key.to_bytes()))?;
    Ok(())
}

fn read_signed<T: serde::de::DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    let env: metadata::Envelope = serde_json::from_slice(
        &std::fs::read(path).with_context(|| format!("{}", path.display()))?,
    )?;
    Ok(serde_json::from_str(&env.signed)?)
}

fn write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

impl Repo {
    pub fn open(dir: impl Into<PathBuf>, keys: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            keys: keys.into(),
        }
    }

    fn key(&self, role: &str) -> anyhow::Result<SigningKey> {
        read_key(&self.keys.join(format!("{role}.key")))
    }

    fn sign_to<T: Serialize>(&self, file: &str, payload: &T, role: &str) -> anyhow::Result<()> {
        let key = self.key(role)?;
        write(&self.dir.join(file), &metadata::sign(payload, &[&key])?)
    }

    /// Le dernier `<n>.root.json`.
    pub fn root_path(&self) -> anyhow::Result<PathBuf> {
        let mut n = 1;
        while self.dir.join(format!("{}.root.json", n + 1)).is_file() {
            n += 1;
        }
        let p = self.dir.join(format!("{n}.root.json"));
        ensure!(
            p.is_file(),
            "{} : pas de registre ici (init d'abord)",
            self.dir.display()
        );
        Ok(p)
    }

    /// Crée un registre vide : une clé par rôle, la racine v1, puis
    /// `targets`, `snapshot` et `timestamp`.
    pub fn init(&self, name: &str) -> anyhow::Result<()> {
        ensure!(
            !self.dir.join("1.root.json").exists(),
            "{} : un registre existe déjà",
            self.dir.display()
        );
        std::fs::create_dir_all(&self.dir)?;
        std::fs::create_dir_all(&self.keys)?;
        let mut keys = std::collections::BTreeMap::new();
        let mut roles = std::collections::BTreeMap::new();
        for role in [ROLE_ROOT, ROLE_TARGETS, ROLE_SNAPSHOT, ROLE_TIMESTAMP] {
            let k = metadata::generate_key()?;
            write_key(&self.keys.join(format!("{role}.key")), &k)?;
            let (id, public) = metadata::public(&k)?;
            keys.insert(id.clone(), public);
            roles.insert(
                role.to_string(),
                RoleKeys {
                    keyids: vec![id],
                    threshold: 1,
                },
            );
        }
        let root = Root {
            kind: ROLE_ROOT.into(),
            version: 1,
            expires: now_s() + 365 * DAY,
            name: name.into(),
            keys,
            roles,
        };
        self.sign_to("1.root.json", &root, ROLE_ROOT)?;
        let targets = Targets {
            kind: ROLE_TARGETS.into(),
            version: 1,
            expires: now_s() + 365 * DAY,
            targets: Default::default(),
            delegations: None,
        };
        self.sign_to("targets.json", &targets, ROLE_TARGETS)?;
        self.resign()
    }

    /// Confie à un éditeur les identifiants `prefix` et `prefix.*`.
    pub fn delegate(&self, name: &str, publisher: &str, prefix: &str) -> anyhow::Result<()> {
        metadata::check_role_name(name)?;
        ensure!(!prefix.is_empty(), "préfixe vide");
        let mut targets: Targets = read_signed(&self.dir.join("targets.json"))?;
        let d = targets.delegations.get_or_insert_with(Delegations::default);
        ensure!(
            !d.roles.iter().any(|r| r.name == name),
            "l'éditeur {name} existe déjà"
        );
        let key = metadata::generate_key()?;
        write_key(&self.keys.join(format!("delegated-{name}.key")), &key)?;
        let (id, public) = metadata::public(&key)?;
        d.keys.insert(id.clone(), public);
        d.roles.push(Delegation {
            name: name.into(),
            publisher: publisher.into(),
            prefix: prefix.into(),
            keyids: vec![id],
            threshold: 1,
        });
        targets.version += 1;
        targets.expires = now_s() + 365 * DAY;
        self.sign_to("targets.json", &targets, ROLE_TARGETS)?;
        let empty = Targets {
            kind: ROLE_TARGETS.into(),
            version: 1,
            expires: now_s() + 365 * DAY,
            targets: Default::default(),
            delegations: None,
        };
        self.sign_to(
            &format!("delegated/{name}.json"),
            &empty,
            &format!("delegated-{name}"),
        )?;
        self.resign()
    }

    /// Emballe un composant et l'ajoute au registre (ou à un éditeur).
    /// Rend le chemin du paquet.
    pub fn publish(
        &self,
        component: &Path,
        info: PackageInfo,
        publisher: Option<&str>,
    ) -> anyhow::Result<String> {
        let bytes = crate::archive::pack(component)?;
        let path = metadata::package_path(&info.id, &info.version);
        write(&self.dir.join(&path), &bytes)?;
        let target = Target {
            length: bytes.len() as u64,
            sha256: sha256_hex(&bytes),
            custom: info,
        };
        let (file, role) = match publisher {
            None => ("targets.json".to_string(), ROLE_TARGETS.to_string()),
            Some(name) => (
                format!("delegated/{name}.json"),
                format!("delegated-{name}"),
            ),
        };
        let mut t: Targets = read_signed(&self.dir.join(&file))
            .with_context(|| format!("{file} : éditeur inconnu ?"))?;
        t.targets.insert(path.clone(), target);
        t.version += 1;
        t.expires = now_s() + 365 * DAY;
        self.sign_to(&file, &t, &role)?;
        self.resign()?;
        Ok(path)
    }

    /// Nouveaux `snapshot.json` et `timestamp.json` (à refaire avant leur
    /// expiration, ou après tout changement). `targets.json` et les fichiers
    /// des éditeurs qui expirent dans moins de 90 jours sont renouvelés
    /// aussi (avec leurs clés, rangées dans `keys/`).
    pub fn resign(&self) -> anyhow::Result<()> {
        let soon = now_s() + 90 * DAY;
        // La racine aussi : même clés, version suivante, signée par la clé racine.
        let root: Root = read_signed(&self.root_path()?)?;
        if root.expires < soon {
            let mut next = root.clone();
            next.version += 1;
            next.expires = now_s() + 365 * DAY;
            self.sign_to(&format!("{}.root.json", next.version), &next, ROLE_ROOT)?;
        }
        let mut files = vec![("targets.json".to_string(), ROLE_TARGETS.to_string())];
        if let Ok(dir) = std::fs::read_dir(self.dir.join("delegated")) {
            for e in dir {
                let name = e?.file_name().to_string_lossy().into_owned();
                if let Some(role) = name.strip_suffix(".json") {
                    files.push((format!("delegated/{name}"), format!("delegated-{role}")));
                }
            }
        }
        for (file, role) in files {
            let mut t: Targets = read_signed(&self.dir.join(&file))?;
            if t.expires < soon {
                t.version += 1;
                t.expires = now_s() + 365 * DAY;
                self.sign_to(&file, &t, &role)?;
            }
        }
        self.resign_snapshot()
    }

    fn resign_snapshot(&self) -> anyhow::Result<()> {
        let meta_of = |file: &str| -> anyhow::Result<MetaRef> {
            let bytes = std::fs::read(self.dir.join(file))?;
            let env: metadata::Envelope = serde_json::from_slice(&bytes)?;
            #[derive(serde::Deserialize)]
            struct V {
                version: u64,
            }
            let v: V = serde_json::from_str(&env.signed)?;
            Ok(MetaRef {
                version: v.version,
                length: bytes.len() as u64,
                sha256: sha256_hex(&bytes),
            })
        };
        let mut meta = std::collections::BTreeMap::new();
        meta.insert("targets.json".to_string(), meta_of("targets.json")?);
        let deleg = self.dir.join("delegated");
        if deleg.is_dir() {
            for e in std::fs::read_dir(&deleg)? {
                let name = e?.file_name().to_string_lossy().into_owned();
                if name.ends_with(".json") {
                    let file = format!("delegated/{name}");
                    meta.insert(file.clone(), meta_of(&file)?);
                }
            }
        }
        let old_snapshot: Option<Snapshot> = read_signed(&self.dir.join("snapshot.json")).ok();
        let snapshot = Snapshot {
            kind: ROLE_SNAPSHOT.into(),
            version: old_snapshot.map_or(1, |s| s.version + 1),
            expires: now_s() + 30 * DAY,
            meta,
        };
        self.sign_to("snapshot.json", &snapshot, ROLE_SNAPSHOT)?;
        let old_ts: Option<Timestamp> = read_signed(&self.dir.join("timestamp.json")).ok();
        let ts = Timestamp {
            kind: ROLE_TIMESTAMP.into(),
            version: old_ts.map_or(1, |t| t.version + 1),
            expires: now_s() + 7 * DAY,
            snapshot: meta_of("snapshot.json")?,
        };
        self.sign_to("timestamp.json", &ts, ROLE_TIMESTAMP)
    }

    /// Change la clé d'un rôle : nouvelle racine signée par l'ancienne et
    /// la nouvelle clé racine (si `role` est `root`).
    pub fn rotate(&self, role: &str) -> anyhow::Result<()> {
        if ![ROLE_ROOT, ROLE_TARGETS, ROLE_SNAPSHOT, ROLE_TIMESTAMP].contains(&role) {
            bail!("rôle inconnu : {role}");
        }
        let current: Root = read_signed(&self.root_path()?)?;
        let old_root_key = self.key(ROLE_ROOT)?;
        let new_key = metadata::generate_key()?;
        let (id, public) = metadata::public(&new_key)?;
        let mut root = current.clone();
        root.version += 1;
        root.expires = now_s() + 365 * DAY;
        root.keys.insert(id.clone(), public);
        root.roles.insert(
            role.into(),
            RoleKeys {
                keyids: vec![id],
                threshold: 1,
            },
        );
        // Les clés que plus aucun rôle n'utilise s'en vont.
        let used: std::collections::BTreeSet<String> =
            root.roles.values().flat_map(|r| r.keyids.clone()).collect();
        root.keys.retain(|k, _| used.contains(k));
        let signers: Vec<&SigningKey> = if role == ROLE_ROOT {
            vec![&old_root_key, &new_key]
        } else {
            vec![&old_root_key]
        };
        write(
            &self.dir.join(format!("{}.root.json", root.version)),
            &metadata::sign(&root, &signers)?,
        )?;
        let key_file = self.keys.join(format!("{role}.key"));
        std::fs::rename(
            &key_file,
            self.keys.join(format!("{role}.key.v{}", current.version)),
        )?;
        write_key(&key_file, &new_key)?;
        // Ce que signait l'ancienne clé est re-signé.
        if role == ROLE_TARGETS {
            let mut t: Targets = read_signed(&self.dir.join("targets.json"))?;
            t.version += 1;
            t.expires = now_s() + 365 * DAY;
            self.sign_to("targets.json", &t, ROLE_TARGETS)?;
        }
        self.resign()
    }
}
