//! Les métadonnées signées du registre et leur vérification.
//!
//! Un sous-ensemble de TUF (The Update Framework), écrit pour un cœur
//! synchrone et sans réseau. Ce qui est repris de TUF :
//!
//! - quatre rôles (`root`, `targets`, `snapshot`, `timestamp`), chacun avec
//!   ses clés et un seuil de signatures ;
//! - une racine de confiance livrée dans l'image, qui ne change que par une
//!   chaîne de racines signées par l'ancienne ET la nouvelle ;
//! - des dates d'expiration (attaque par gel), des numéros de version qui ne
//!   reculent jamais (attaque par retour en arrière), la longueur et le
//!   SHA-256 de chaque fichier annoncés par le rôle du dessus (attaque par
//!   mélange, fichier sans fin) ;
//! - des délégations : `targets` confie à un éditeur ses identifiants
//!   (`com.example` couvre `com.example` et `com.example.*`), avec ses
//!   propres clés.
//!
//! Ce qui diffère de TUF, exprès :
//!
//! - **signature des octets** : un fichier est `{"signed": "<texte JSON>",
//!   "signatures": [...]}` ; la signature porte sur les octets du texte, pas
//!   sur une forme canonique (pas de JSON canonique à réimplémenter, et deux
//!   compilations de Hubio ne sérialisent pas toujours pareil) ;
//! - Ed25519 seulement ; un seul niveau de délégation, sans chemins ni
//!   délégation terminale : un préfixe d'identifiant ;
//! - pas d'instantanés cohérents (`<version>.snapshot.json`) : le registre
//!   publie ses fichiers en place, `timestamp.json` en dernier ;
//! - les métadonnées d'un paquet (nom, résumé, sorte) sont dans `custom` et
//!   ne servent qu'à l'affichage : l'installation relit le manifeste de
//!   l'archive et le confronte à l'identifiant et à la version signés.

use std::collections::BTreeMap;

use anyhow::{Context, bail, ensure};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ed25519_dalek::{Signer, Verifier};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Taille maximale d'un fichier de racine ou de `timestamp.json`.
pub const MAX_ROOT: u64 = 512 * 1024;
pub const MAX_TIMESTAMP: u64 = 64 * 1024;
/// Plafond de `snapshot.json` et des fichiers `targets` (la longueur réelle
/// est annoncée par le rôle du dessus).
pub const MAX_META: u64 = 8 * 1024 * 1024;
/// Plafond d'une archive `.hubio`.
pub const MAX_PACKAGE: u64 = crate::archive::MAX_UNPACKED;
/// Rotations de racine suivies en une actualisation.
const MAX_ROTATIONS: u64 = 64;

pub const ROLE_ROOT: &str = "root";
pub const ROLE_TARGETS: &str = "targets";
pub const ROLE_SNAPSHOT: &str = "snapshot";
pub const ROLE_TIMESTAMP: &str = "timestamp";

/// Un fichier signé, tel qu'il est publié.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Envelope {
    /// Le contenu, en texte JSON : les signatures portent sur ses octets.
    pub signed: String,
    pub signatures: Vec<Signature>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Signature {
    pub keyid: String,
    /// Signature Ed25519, en base64.
    pub sig: String,
}

/// Une clé publique Ed25519, en base64.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PublicKey {
    pub ed25519: String,
}

impl PublicKey {
    pub fn from_verifying(key: &ed25519_dalek::VerifyingKey) -> Self {
        Self {
            ed25519: B64.encode(key.as_bytes()),
        }
    }

    fn verifying(&self) -> anyhow::Result<ed25519_dalek::VerifyingKey> {
        let bytes: [u8; 32] = B64
            .decode(&self.ed25519)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("clé Ed25519 de mauvaise longueur"))?;
        Ok(ed25519_dalek::VerifyingKey::from_bytes(&bytes)?)
    }

    /// L'identifiant d'une clé : SHA-256 de ses 32 octets, en hexadécimal.
    pub fn keyid(&self) -> anyhow::Result<String> {
        Ok(hex::encode(Sha256::digest(self.verifying()?.as_bytes())))
    }
}

/// Les clés d'un rôle et le nombre de signatures exigées.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RoleKeys {
    pub keyids: Vec<String>,
    pub threshold: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Root {
    #[serde(rename = "_type")]
    pub kind: String,
    pub version: u64,
    /// Expiration, en secondes depuis l'époque Unix.
    pub expires: u64,
    /// Le nom du registre, pour l'affichage (« Hubio »).
    #[serde(default)]
    pub name: String,
    pub keys: BTreeMap<String, PublicKey>,
    pub roles: BTreeMap<String, RoleKeys>,
}

/// Ce qu'un rôle annonce d'un autre fichier.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MetaRef {
    pub version: u64,
    pub length: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Timestamp {
    #[serde(rename = "_type")]
    pub kind: String,
    pub version: u64,
    pub expires: u64,
    pub snapshot: MetaRef,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(rename = "_type")]
    pub kind: String,
    pub version: u64,
    pub expires: u64,
    /// `targets.json` et `delegated/<nom>.json`.
    pub meta: BTreeMap<String, MetaRef>,
}

/// Ce qu'on affiche d'un paquet avant de le télécharger.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackageInfo {
    pub id: String,
    pub version: String,
    /// `app`, `agent` ou `service`.
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub summary: String,
}

/// Un paquet : `packages/<id>/<version>.hubio`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Target {
    pub length: u64,
    pub sha256: String,
    pub custom: PackageInfo,
}

/// Un éditeur à qui `targets` confie des identifiants.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Delegation {
    /// Nom du rôle : `delegated/<name>.json`.
    pub name: String,
    /// Le nom affiché, garanti par le signataire de `targets`.
    pub publisher: String,
    /// Identifiants couverts : `prefix` lui-même et `prefix.*`.
    pub prefix: String,
    pub keyids: Vec<String>,
    pub threshold: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Delegations {
    pub keys: BTreeMap<String, PublicKey>,
    pub roles: Vec<Delegation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Targets {
    #[serde(rename = "_type")]
    pub kind: String,
    pub version: u64,
    pub expires: u64,
    pub targets: BTreeMap<String, Target>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegations: Option<Delegations>,
}

/// Ce que l'on va chercher : un fichier du registre, ou rien s'il n'existe
/// pas. Le téléchargeur n'est pas de confiance : tout ce qu'il rend est
/// vérifié ici.
pub trait Fetch {
    /// Au plus `max` octets ; `Ok(None)` : le fichier n'existe pas.
    fn fetch(&mut self, path: &str, max: u64) -> anyhow::Result<Option<Vec<u8>>>;
}

/// Un registre (ou un cache) dans un dossier local.
pub struct DirFetcher(pub std::path::PathBuf);

impl Fetch for DirFetcher {
    fn fetch(&mut self, path: &str, max: u64) -> anyhow::Result<Option<Vec<u8>>> {
        crate::stored::check_path(path)?;
        let file = self.0.join(path);
        match std::fs::metadata(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
            Ok(m) => ensure!(m.len() <= max, "{path} : plus de {max} octets"),
        }
        Ok(Some(std::fs::read(file)?))
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Signe `payload` avec chaque clé.
pub fn sign<T: Serialize>(
    payload: &T,
    keys: &[&ed25519_dalek::SigningKey],
) -> anyhow::Result<Vec<u8>> {
    let signed = serde_json::to_string_pretty(payload)?;
    let signatures = keys
        .iter()
        .map(|k| {
            Ok(Signature {
                keyid: PublicKey::from_verifying(&k.verifying_key()).keyid()?,
                sig: B64.encode(k.sign(signed.as_bytes()).to_bytes()),
            })
        })
        .collect::<anyhow::Result<_>>()?;
    let mut out = serde_json::to_vec_pretty(&Envelope { signed, signatures })?;
    out.push(b'\n');
    Ok(out)
}

/// Lit un fichier signé, vérifie `threshold` signatures de clés distinctes
/// parmi `keyids`, puis son `_type`.
fn verify<T: DeserializeOwned>(
    bytes: &[u8],
    kind: &str,
    keys: &BTreeMap<String, PublicKey>,
    role: &RoleKeys,
) -> anyhow::Result<T> {
    let envelope: Envelope = serde_json::from_slice(bytes).context("fichier signé illisible")?;
    ensure!(role.threshold >= 1, "{kind} : seuil nul");
    let mut good = std::collections::BTreeSet::new();
    for s in &envelope.signatures {
        if !role.keyids.contains(&s.keyid) || good.contains(&s.keyid) {
            continue;
        }
        let Some(key) = keys.get(&s.keyid) else {
            continue;
        };
        // La clé doit bien porter l'identifiant annoncé.
        if key.keyid().ok().as_deref() != Some(s.keyid.as_str()) {
            continue;
        }
        let Ok(raw) = B64.decode(&s.sig) else {
            continue;
        };
        let Ok(sig) = ed25519_dalek::Signature::from_slice(&raw) else {
            continue;
        };
        if key
            .verifying()?
            .verify(envelope.signed.as_bytes(), &sig)
            .is_ok()
        {
            good.insert(s.keyid.clone());
        }
    }
    ensure!(
        good.len() >= role.threshold as usize,
        "{kind} : {} signature(s) valide(s) sur {} exigée(s)",
        good.len(),
        role.threshold
    );
    #[derive(Deserialize)]
    struct Head {
        #[serde(rename = "_type")]
        kind: String,
    }
    let head: Head = serde_json::from_str(&envelope.signed)?;
    ensure!(head.kind == kind, "{kind} attendu, {} reçu", head.kind);
    serde_json::from_str(&envelope.signed).with_context(|| format!("{kind} illisible"))
}

fn role<'a>(root: &'a Root, name: &str) -> anyhow::Result<&'a RoleKeys> {
    root.roles
        .get(name)
        .ok_or_else(|| anyhow::anyhow!("la racine ne définit pas le rôle {name}"))
}

fn check_expiry(kind: &str, expires: u64, now: Option<u64>) -> anyhow::Result<()> {
    if let Some(now) = now {
        ensure!(
            expires > now,
            "{kind} a expiré : le registre n'est plus tenu à jour (ou l'horloge est fausse)"
        );
    }
    Ok(())
}

fn fetch_exact(fetch: &mut dyn Fetch, path: &str, meta: &MetaRef) -> anyhow::Result<Vec<u8>> {
    let bytes = fetch
        .fetch(path, meta.length)?
        .ok_or_else(|| anyhow::anyhow!("{path} manque au registre"))?;
    ensure!(
        bytes.len() as u64 == meta.length,
        "{path} : {} octets au lieu de {}",
        bytes.len(),
        meta.length
    );
    ensure!(
        sha256_hex(&bytes) == meta.sha256,
        "{path} : empreinte SHA-256 fausse"
    );
    Ok(bytes)
}

/// Un nom de délégation : minuscules, chiffres, `.` et `-`.
pub fn check_role_name(name: &str) -> anyhow::Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 64
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
            && !name.starts_with('.')
            && !name.contains("..")
            // Réservé : le registre lui-même.
            && name != ROLE_TARGETS,
        "nom de délégation invalide : {name}"
    );
    Ok(())
}

/// `prefix` couvre-t-il l'identifiant `id` ?
pub fn prefix_covers(prefix: &str, id: &str) -> bool {
    id == prefix
        || id
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('.'))
}

/// Le chemin d'un paquet dans le registre.
pub fn package_path(id: &str, version: &str) -> String {
    format!("packages/{id}/{version}.hubio")
}

fn check_target(path: &str, t: &Target) -> anyhow::Result<()> {
    ensure!(
        path == package_path(&t.custom.id, &t.custom.version),
        "{path} : ne correspond pas à {} {}",
        t.custom.id,
        t.custom.version
    );
    crate::stored::check_path(path)?;
    semver::Version::parse(&t.custom.version)
        .with_context(|| format!("{path} : version invalide"))?;
    ensure!(
        matches!(t.custom.kind.as_str(), "app" | "agent" | "service"),
        "{path} : sorte inconnue {}",
        t.custom.kind
    );
    ensure!(t.length <= MAX_PACKAGE, "{path} : paquet trop gros");
    ensure!(
        t.sha256.len() == 64 && t.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
        "{path} : empreinte invalide"
    );
    Ok(())
}

/// Un fichier vérifié, avec ses octets (gardés pour le cache).
#[derive(Debug, Clone)]
pub struct Verified<T> {
    pub bytes: Vec<u8>,
    pub value: T,
}

/// Ce que le cœur tient pour vrai.
#[derive(Debug, Clone)]
pub struct Trusted {
    /// Les racines acceptées, de la racine de l'image à la dernière.
    roots: Vec<Verified<Root>>,
    timestamp: Option<Verified<Timestamp>>,
    snapshot: Option<Verified<Snapshot>>,
    targets: Option<Verified<Targets>>,
    delegated: BTreeMap<String, Verified<Targets>>,
    /// Les éditeurs dont le dernier fichier n'a pas passé la vérification
    /// (expiré, absent, hors de son préfixe…) : leurs paquets sortent du
    /// catalogue, mais leur dernière version acceptée reste, pour refuser un
    /// retour en arrière. Un éditeur défaillant ne bloque pas les autres.
    stale: BTreeMap<String, (Option<Verified<Targets>>, String)>,
}

/// Un paquet du catalogue, avec l'éditeur qui le signe.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CatalogEntry {
    pub path: String,
    #[serde(flatten)]
    pub target: Target,
    /// Le rôle qui le signe : `targets` (le registre) ou une délégation.
    pub role: String,
    /// Le nom affiché de l'éditeur.
    pub publisher: String,
    /// Publié par le registre lui-même (`targets.json`).
    pub official: bool,
}

impl Trusted {
    /// La racine de l'image : elle doit être signée par ses propres clés.
    pub fn from_root(bytes: &[u8]) -> anyhow::Result<Self> {
        let envelope: Envelope = serde_json::from_slice(bytes).context("racine illisible")?;
        let unverified: Root =
            serde_json::from_str(&envelope.signed).context("racine illisible")?;
        let root: Root = verify(
            bytes,
            ROLE_ROOT,
            &unverified.keys,
            role(&unverified, ROLE_ROOT)?,
        )?;
        for r in [ROLE_TARGETS, ROLE_SNAPSHOT, ROLE_TIMESTAMP] {
            role(&root, r)?;
        }
        Ok(Self {
            roots: vec![Verified {
                bytes: bytes.to_vec(),
                value: root,
            }],
            timestamp: None,
            snapshot: None,
            targets: None,
            delegated: BTreeMap::new(),
            stale: BTreeMap::new(),
        })
    }

    pub fn root(&self) -> &Root {
        &self
            .roots
            .last()
            .expect("au moins la racine de l'image")
            .value
    }

    /// La version de `timestamp.json` tenue pour vraie (0 : aucune).
    pub fn timestamp_version(&self) -> u64 {
        self.timestamp.as_ref().map_or(0, |t| t.value.version)
    }

    /// Ce qui place cet état dans le temps : (version de la racine, version
    /// de `timestamp.json`). Une rotation de racine peut faire repartir la
    /// numérotation de `timestamp.json` : la racine compte d'abord.
    pub fn generation(&self) -> (u64, u64) {
        (self.root().version, self.timestamp_version())
    }

    /// Les éditeurs écartés à la dernière actualisation, et pourquoi.
    pub fn warnings(&self) -> Vec<String> {
        self.stale
            .iter()
            .map(|(name, (_, why))| format!("{name} : {why}"))
            .collect()
    }

    /// L'expiration d'un paquet du catalogue : celle du registre et celle de
    /// l'éditeur qui le signe.
    pub fn entry_expires(&self, entry: &CatalogEntry) -> Option<u64> {
        let e = self.expires()?;
        Some(match self.delegated.get(&entry.role) {
            Some(d) if !entry.official => e.min(d.value.expires),
            _ => e,
        })
    }

    /// La plus proche expiration du registre lui-même (racine, timestamp,
    /// snapshot, targets ; `None` : jamais actualisé). Les éditeurs
    /// comptent paquet par paquet ([`Trusted::entry_expires`]).
    pub fn expires(&self) -> Option<u64> {
        let t = self.timestamp.as_ref()?;
        let mut e = self.root().expires.min(t.value.expires);
        if let Some(s) = &self.snapshot {
            e = e.min(s.value.expires);
        }
        if let Some(t) = &self.targets {
            e = e.min(t.value.expires);
        }
        Some(e)
    }

    /// Les fichiers à garder en cache (chemin dans le registre → octets).
    /// La racine de l'image n'en fait pas partie.
    pub fn files(&self) -> Vec<(String, &[u8])> {
        let mut out: Vec<(String, &[u8])> = self.roots[1..]
            .iter()
            .map(|r| (format!("{}.root.json", r.value.version), r.bytes.as_slice()))
            .collect();
        if let Some(t) = &self.timestamp {
            out.push(("timestamp.json".into(), &t.bytes));
        }
        if let Some(s) = &self.snapshot {
            out.push(("snapshot.json".into(), &s.bytes));
        }
        if let Some(t) = &self.targets {
            out.push(("targets.json".into(), &t.bytes));
        }
        for (name, d) in &self.delegated {
            out.push((format!("delegated/{name}.json"), &d.bytes));
        }
        // La dernière version acceptée d'un éditeur écarté : pour la mémoire
        // des versions (relue au démarrage, elle ne compte qu'au catalogue
        // jusqu'à la prochaine actualisation, qui la juge de nouveau).
        for (name, (old, _)) in &self.stale {
            if let Some(d) = old {
                out.push((format!("delegated/{name}.json"), &d.bytes));
            }
        }
        out
    }

    /// Actualise depuis `fetch`. `now` : l'heure (secondes Unix) pour les
    /// expirations, ou `None` pour relire un cache sans les juger. Rend le
    /// nouvel état ; `self` n'est pas touché si quoi que ce soit échoue.
    pub fn update(&self, fetch: &mut dyn Fetch, now: Option<u64>) -> anyhow::Result<Self> {
        let mut next = self.clone();
        next.rotate_root(fetch)?;
        check_expiry("la racine du registre", next.root().expires, now)?;
        // `timestamp.json`.
        let root = next.root().clone();
        let bytes = fetch
            .fetch("timestamp.json", MAX_TIMESTAMP)?
            .ok_or_else(|| anyhow::anyhow!("timestamp.json manque au registre"))?;
        let ts: Timestamp = verify(
            &bytes,
            ROLE_TIMESTAMP,
            &root.keys,
            role(&root, ROLE_TIMESTAMP)?,
        )?;
        if let Some(old) = &next.timestamp {
            ensure!(
                ts.version >= old.value.version,
                "timestamp.json recule (v{} après v{}) : retour en arrière refusé",
                ts.version,
                old.value.version
            );
            ensure!(
                ts.version > old.value.version || bytes == old.bytes,
                "timestamp.json v{} change sans changer de version",
                ts.version
            );
            ensure!(
                ts.snapshot.version >= old.value.snapshot.version,
                "snapshot.json recule : retour en arrière refusé"
            );
        }
        check_expiry("timestamp.json", ts.expires, now)?;
        // `snapshot.json`.
        let snapshot = match &next.snapshot {
            Some(s)
                if s.value.version == ts.snapshot.version
                    && s.bytes.len() as u64 == ts.snapshot.length
                    && sha256_hex(&s.bytes) == ts.snapshot.sha256 =>
            {
                s.clone()
            }
            old => {
                ensure!(ts.snapshot.length <= MAX_META, "snapshot.json trop gros");
                let bytes = fetch_exact(fetch, "snapshot.json", &ts.snapshot)?;
                let s: Snapshot = verify(
                    &bytes,
                    ROLE_SNAPSHOT,
                    &root.keys,
                    role(&root, ROLE_SNAPSHOT)?,
                )?;
                ensure!(
                    s.version == ts.snapshot.version,
                    "snapshot.json v{} au lieu de v{}",
                    s.version,
                    ts.snapshot.version
                );
                if let Some(old) = old {
                    for (name, m) in &old.value.meta {
                        if let Some(new) = s.meta.get(name) {
                            ensure!(
                                new.version >= m.version,
                                "{name} recule : retour en arrière refusé"
                            );
                        }
                    }
                }
                Verified { bytes, value: s }
            }
        };
        check_expiry("snapshot.json", snapshot.value.expires, now)?;
        // `targets.json`.
        let meta = snapshot
            .value
            .meta
            .get("targets.json")
            .ok_or_else(|| anyhow::anyhow!("snapshot.json n'annonce pas targets.json"))?
            .clone();
        let targets = load_targets(
            fetch,
            "targets.json",
            &meta,
            next.targets.as_ref(),
            &root.keys,
            role(&root, ROLE_TARGETS)?,
        )?;
        check_expiry("targets.json", targets.value.expires, now)?;
        for (path, t) in &targets.value.targets {
            check_target(path, t)?;
        }
        // Les éditeurs : chacun vérifié à part ; un éditeur défaillant est
        // écarté (avec sa dernière version acceptée, pour les retours en
        // arrière) sans bloquer le registre.
        let mut delegated = BTreeMap::new();
        let mut stale = BTreeMap::new();
        if let Some(d) = &targets.value.delegations {
            for r in &d.roles {
                check_role_name(&r.name)?;
                ensure!(!r.prefix.is_empty(), "{} : préfixe vide", r.name);
                ensure!(
                    !delegated.contains_key(&r.name) && !stale.contains_key(&r.name),
                    "éditeur {} délégué deux fois",
                    r.name
                );
                let old = next
                    .delegated
                    .get(&r.name)
                    .or_else(|| next.stale.get(&r.name).and_then(|(o, _)| o.as_ref()))
                    .cloned();
                match load_delegated(fetch, &snapshot.value, r, d, old.as_ref(), now) {
                    Ok(v) => {
                        delegated.insert(r.name.clone(), v);
                    }
                    Err(e) => {
                        stale.insert(r.name.clone(), (old, format!("{e:#}")));
                    }
                }
            }
        }
        next.timestamp = Some(Verified { bytes, value: ts });
        next.snapshot = Some(snapshot);
        next.targets = Some(targets);
        next.delegated = delegated;
        next.stale = stale;
        Ok(next)
    }

    /// Suit les racines `<n>.root.json` publiées après la nôtre.
    fn rotate_root(&mut self, fetch: &mut dyn Fetch) -> anyhow::Result<()> {
        for _ in 0..MAX_ROTATIONS {
            let current = self.root().clone();
            let n = current.version + 1;
            let Some(bytes) = fetch.fetch(&format!("{n}.root.json"), MAX_ROOT)? else {
                return Ok(());
            };
            // Signée par l'ancienne racine…
            let _: Root = verify(&bytes, ROLE_ROOT, &current.keys, role(&current, ROLE_ROOT)?)
                .with_context(|| format!("{n}.root.json, clés de la v{}", current.version))?;
            // … et par la nouvelle.
            let envelope: Envelope = serde_json::from_slice(&bytes)?;
            let unverified: Root = serde_json::from_str(&envelope.signed)?;
            let new: Root = verify(
                &bytes,
                ROLE_ROOT,
                &unverified.keys,
                role(&unverified, ROLE_ROOT)?,
            )
            .with_context(|| format!("{n}.root.json, ses propres clés"))?;
            ensure!(
                new.version == n,
                "{n}.root.json porte la version {}",
                new.version
            );
            for r in [ROLE_TARGETS, ROLE_SNAPSHOT, ROLE_TIMESTAMP] {
                role(&new, r)?;
            }
            // Des clés changées : on oublie ce qu'elles signaient, pour qu'un
            // registre qui a perdu ses clés puisse repartir (comme TUF).
            if new.roles.get(ROLE_TIMESTAMP) != current.roles.get(ROLE_TIMESTAMP) {
                self.timestamp = None;
                self.snapshot = None;
            }
            if new.roles.get(ROLE_SNAPSHOT) != current.roles.get(ROLE_SNAPSHOT) {
                self.timestamp = None;
                self.snapshot = None;
            }
            self.roots.push(Verified { bytes, value: new });
        }
        bail!("plus de {MAX_ROTATIONS} rotations de racine d'un coup")
    }

    /// Le catalogue : la dernière version de chaque paquet. Le registre
    /// (`targets.json`) passe devant les éditeurs, puis l'ordre des
    /// délégations.
    pub fn catalog(&self) -> Vec<CatalogEntry> {
        let Some(targets) = &self.targets else {
            return Vec::new();
        };
        let name = if self.root().name.is_empty() {
            "Registre".to_string()
        } else {
            self.root().name.clone()
        };
        let mut sources: Vec<(String, String, &Targets)> =
            vec![(ROLE_TARGETS.into(), name, &targets.value)];
        if let Some(d) = &targets.value.delegations {
            for r in &d.roles {
                if let Some(v) = self.delegated.get(&r.name) {
                    sources.push((r.name.clone(), r.publisher.clone(), &v.value));
                }
            }
        }
        let mut best: BTreeMap<String, (usize, semver::Version, CatalogEntry)> = BTreeMap::new();
        for (rank, (role, publisher, t)) in sources.iter().enumerate() {
            for (path, target) in &t.targets {
                let Ok(version) = semver::Version::parse(&target.custom.version) else {
                    continue;
                };
                let entry = CatalogEntry {
                    path: path.clone(),
                    target: target.clone(),
                    role: role.clone(),
                    publisher: publisher.clone(),
                    official: rank == 0,
                };
                match best.get(&target.custom.id) {
                    // Un identifiant appartient au premier rôle qui le cite.
                    Some((r, _, _)) if *r < rank => {}
                    Some((r, v, _)) if *r == rank && *v >= version => {}
                    _ => {
                        best.insert(target.custom.id.clone(), (rank, version, entry));
                    }
                }
            }
        }
        best.into_values().map(|(_, _, e)| e).collect()
    }
}

fn load_delegated(
    fetch: &mut dyn Fetch,
    snapshot: &Snapshot,
    r: &Delegation,
    d: &Delegations,
    old: Option<&Verified<Targets>>,
    now: Option<u64>,
) -> anyhow::Result<Verified<Targets>> {
    let file = format!("delegated/{}.json", r.name);
    let meta = snapshot
        .meta
        .get(&file)
        .ok_or_else(|| anyhow::anyhow!("snapshot.json n'annonce pas {file}"))?;
    let keys = RoleKeys {
        keyids: r.keyids.clone(),
        threshold: r.threshold,
    };
    let v = load_targets(fetch, &file, meta, old, &d.keys, &keys)?;
    check_expiry(&file, v.value.expires, now)?;
    ensure!(
        v.value.delegations.is_none(),
        "{file} : une délégation ne délègue pas"
    );
    for (path, t) in &v.value.targets {
        check_target(path, t)?;
        ensure!(
            prefix_covers(&r.prefix, &t.custom.id),
            "{file} : {} sort de {}",
            t.custom.id,
            r.prefix
        );
    }
    Ok(v)
}

fn load_targets(
    fetch: &mut dyn Fetch,
    path: &str,
    meta: &MetaRef,
    old: Option<&Verified<Targets>>,
    keys: &BTreeMap<String, PublicKey>,
    role: &RoleKeys,
) -> anyhow::Result<Verified<Targets>> {
    if let Some(old) = old {
        ensure!(
            meta.version >= old.value.version,
            "{path} recule : retour en arrière refusé"
        );
        if old.value.version == meta.version
            && old.bytes.len() as u64 == meta.length
            && sha256_hex(&old.bytes) == meta.sha256
        {
            // Mêmes octets : déjà vérifiés, mais peut-être avec d'autres clés.
            let _: Targets = verify(&old.bytes, ROLE_TARGETS, keys, role)?;
            return Ok(old.clone());
        }
    }
    ensure!(meta.length <= MAX_META, "{path} trop gros");
    let bytes = fetch_exact(fetch, path, meta)?;
    let t: Targets = verify(&bytes, ROLE_TARGETS, keys, role)?;
    ensure!(
        t.version == meta.version,
        "{path} v{} au lieu de v{}",
        t.version,
        meta.version
    );
    Ok(Verified { bytes, value: t })
}

/// Une clé privée tirée au hasard.
pub fn generate_key() -> anyhow::Result<ed25519_dalek::SigningKey> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| anyhow::anyhow!("hasard indisponible : {e}"))?;
    Ok(ed25519_dalek::SigningKey::from_bytes(&seed))
}

/// La clé publique et son identifiant.
pub fn public(key: &ed25519_dalek::SigningKey) -> anyhow::Result<(String, PublicKey)> {
    let p = PublicKey::from_verifying(&key.verifying_key());
    Ok((p.keyid()?, p))
}
