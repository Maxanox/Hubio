//! Le Store : le catalogue du registre signé et l'installation de ses
//! paquets (docs/store.md, décision 22).
//!
//! Le cœur tient la confiance, `hubio-stored` tient le réseau :
//!
//! - la racine du registre est livrée dans l'image (`hubiod --store-root`) ;
//!   le cœur vérifie lui-même, hors ligne, tout ce que rapporte
//!   `hubio-stored` (signatures, seuils, versions, expirations, longueurs,
//!   empreintes : `hubio_registry::metadata`) ;
//! - l'état vérifié est gardé dans `<state>/store/meta/` et relu au
//!   démarrage, avec la même vérification (sans juger les expirations) ;
//! - téléchargement et dépaquetage se font hors verrou ([`StoreTicket`]) ;
//!   l'installation, sous le verrou, passe par le chemin habituel
//!   ([`Core::install_dir`]) : provenance externe, app à approuver, agent ou
//!   service désactivé à l'arrivée, mise à jour qui demande plus mise en
//!   attente. Le manifeste de l'archive doit porter l'identifiant et la
//!   version signés.

use std::path::{Path, PathBuf};

use hubio_manifest::ComponentId;
use hubio_registry::stored::StoredClient;
use hubio_registry::{CatalogEntry, DirFetcher, Trusted};
use serde_json::{Value, json};

use crate::agents::Origin;
use crate::core::{Core, Step};
use crate::identity::Peer;
use crate::protocol::Response;

/// L'état du Store.
#[derive(Default)]
pub struct Store {
    /// L'état vérifié (au moins la racine de l'image).
    pub(crate) trusted: Option<Trusted>,
    /// `<state>/store`.
    pub(crate) dir: Option<PathBuf>,
    /// La socket de `hubio-stored`.
    pub(crate) stored: Option<PathBuf>,
    pub(crate) refreshed_ms: Option<u64>,
    pub(crate) error: Option<String>,
}

#[derive(Debug)]
enum Job {
    Refresh(Box<Trusted>),
    Install(Box<CatalogEntry>, PathBuf),
}

/// Une actualisation ou un téléchargement, à faire hors verrou.
#[derive(Debug)]
pub struct StoreTicket {
    peer: Peer,
    socket: PathBuf,
    job: Job,
}

/// Le résultat de [`StoreTicket::run`].
pub struct StoreOutcome(anyhow::Result<Option<Trusted>>);

fn now_s() -> u64 {
    crate::core::now_ms() / 1000
}

impl StoreTicket {
    /// Va chercher et vérifie. Sans tenir le verrou du cœur.
    pub fn run(&self) -> StoreOutcome {
        let mut client = StoredClient::new(&self.socket);
        StoreOutcome(match &self.job {
            Job::Refresh(trusted) => trusted.update(&mut client, Some(now_s())).map(Some),
            Job::Install(entry, staging) => download(&mut client, entry, staging).map(|()| None),
        })
    }
}

fn download(client: &mut StoredClient, entry: &CatalogEntry, staging: &Path) -> anyhow::Result<()> {
    use hubio_registry::Fetch;
    let t = &entry.target;
    let bytes = client
        .fetch(&entry.path, t.length)?
        .ok_or_else(|| anyhow::anyhow!("{} is missing from the registry", entry.path))?;
    anyhow::ensure!(
        bytes.len() as u64 == t.length && hubio_registry::metadata::sha256_hex(&bytes) == t.sha256,
        "{}: the package received is not the one the registry signed",
        entry.path
    );
    hubio_registry::archive::unpack(&bytes, staging)
}

/// Écrit l'état vérifié d'un coup : dossier temporaire, puis renommage.
fn save(dir: &Path, trusted: &Trusted) -> anyhow::Result<()> {
    let tmp = dir.join("meta.tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    for (name, bytes) in trusted.files() {
        let p = tmp.join(name);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(p, bytes)?;
    }
    std::fs::create_dir_all(&tmp)?;
    let meta = dir.join("meta");
    let old = dir.join("meta.old");
    let _ = std::fs::remove_dir_all(&old);
    if meta.exists() {
        std::fs::rename(&meta, &old)?;
    }
    std::fs::rename(&tmp, &meta)?;
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

impl Core {
    /// Ouvre le Store : la racine livrée dans l'image, puis l'état vérifié
    /// gardé dans `dir` (relu et revérifié).
    pub fn open_store(&mut self, root: &Path, dir: impl Into<PathBuf>) -> anyhow::Result<()> {
        let dir = dir.into();
        let bytes = std::fs::read(root)
            .map_err(|e| anyhow::anyhow!("registry root {}: {e}", root.display()))?;
        let image = Trusted::from_root(&bytes)?;
        std::fs::create_dir_all(&dir)?;
        let _ = std::fs::remove_dir_all(dir.join("staging"));
        // `meta.old` : une coupure entre les deux renommages de `save`.
        let meta = [dir.join("meta"), dir.join("meta.old")]
            .into_iter()
            .find(|d| d.is_dir());
        let trusted = match meta {
            Some(meta) => match image.update(&mut DirFetcher(meta), None) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("hubiod: Store state unreadable, ignored: {e:#}");
                    self.store.error = Some(format!(
                        "the Store's saved verified state was unreadable ({e:#}): started again from the root"
                    ));
                    image
                }
            },
            None => image,
        };
        self.store.trusted = Some(trusted);
        self.store.dir = Some(dir);
        Ok(())
    }

    /// Indique où joindre `hubio-stored`.
    pub fn set_stored(&mut self, socket: impl Into<PathBuf>) {
        self.store.stored = Some(socket.into());
    }

    fn store_ready(&self) -> anyhow::Result<(&Trusted, &PathBuf, &PathBuf)> {
        let trusted = self
            .store
            .trusted
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("the Store is not set up (hubiod --store-root)"))?;
        let socket = self
            .store
            .stored
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("the core has no hubio-stored (hubiod --stored)"))?;
        let dir = self.store.dir.as_ref().expect("ouvert avec la racine");
        Ok((trusted, socket, dir))
    }

    /// Le catalogue vérifié, et ce qui est déjà installé.
    pub(crate) fn store_catalog(&self) -> Value {
        let Some(trusted) = &self.store.trusted else {
            return json!({"configured": false, "packages": []});
        };
        let expires = trusted.expires();
        let packages: Vec<Value> = trusted
            .catalog()
            .into_iter()
            .map(|e| {
                let info = &e.target.custom;
                let id: Option<ComponentId> = info.id.parse().ok();
                let installed = id.as_ref().and_then(|id| self.components.get(id));
                let origin = id
                    .as_ref()
                    .filter(|_| installed.is_some())
                    .map(|id| self.origin_of(id));
                let update = installed.is_some_and(|m| {
                    semver::Version::parse(&info.version).is_ok_and(|v| v > m.version)
                });
                // Un composant du système ou de l'utilisateur garde son nom.
                let blocked = match origin {
                    Some(Origin::System) => Some("a system component has this name"),
                    Some(Origin::User) => Some("a component you created has this name"),
                    _ => None,
                };
                json!({
                    "id": info.id,
                    "version": info.version,
                    "kind": info.kind,
                    "name": info.name,
                    "summary": info.summary,
                    "publisher": e.publisher,
                    "official": e.official,
                    "size": e.target.length,
                    "installed": installed.map(|m| m.version.to_string()),
                    "update": update && blocked.is_none(),
                    "blocked": blocked,
                })
            })
            .collect();
        json!({
            "configured": true,
            "connected": self.store.stored.is_some(),
            "registry": trusted.root().name,
            "refreshed_ms": self.store.refreshed_ms,
            "expires_ms": expires.map(|s| s * 1000),
            "expired": expires.is_some_and(|e| e <= now_s()),
            "error": self.store.error,
            "warnings": trusted.warnings(),
            "packages": packages,
        })
    }

    pub(crate) fn store_refresh(&self, peer: &Peer) -> anyhow::Result<Step> {
        let (trusted, socket, _) = self.store_ready()?;
        Ok(Step::RunStore(StoreTicket {
            peer: peer.clone(),
            socket: socket.clone(),
            job: Job::Refresh(Box::new(trusted.clone())),
        }))
    }

    pub(crate) fn store_install(&mut self, peer: &Peer, id: &ComponentId) -> anyhow::Result<Step> {
        let (trusted, socket, dir) = self.store_ready()?;
        let entry = trusted
            .catalog()
            .into_iter()
            .find(|e| e.target.custom.id == id.as_str())
            .ok_or_else(|| anyhow::anyhow!("{id} is not in the Store catalog"))?;
        anyhow::ensure!(
            trusted.entry_expires(&entry).is_some_and(|e| e > now_s()),
            "the Store catalog is out of date: refresh it first"
        );
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let staging = dir
            .join("staging")
            .join(format!("{id}-{}-{n}", crate::core::now_ms()));
        let socket = socket.clone();
        // Pulse montre l'installation en cours.
        self.pulse_install_started(id, &entry.target.custom.name);
        Ok(Step::RunStore(StoreTicket {
            peer: peer.clone(),
            socket,
            job: Job::Install(Box::new(entry), staging),
        }))
    }

    /// Conclut une actualisation ou une installation, sous le verrou.
    pub fn finish_store(&mut self, ticket: StoreTicket, outcome: StoreOutcome) -> Response {
        self.index.catalog.dirty = true;
        match (ticket.job, outcome.0) {
            (Job::Refresh(_), Ok(Some(next))) => {
                // Une autre actualisation, plus récente, a pu passer
                // entre-temps : la plus avancée reste (racine d'abord, une
                // rotation pouvant faire repartir `timestamp.json`).
                let current = self.store.trusted.as_ref().map(Trusted::generation);
                if current.is_some_and(|c| next.generation() < c) {
                    return Response::err(anyhow::anyhow!(
                        "a newer refresh happened in the meantime: try again"
                    ));
                }
                let saved = match &self.store.dir {
                    Some(dir) => save(dir, &next),
                    None => Ok(()),
                };
                self.store.trusted = Some(next);
                self.store.refreshed_ms = Some(crate::core::now_ms());
                // Gardé en mémoire, mais pas sur le disque : on le dit.
                self.store.error = saved.err().map(|e| {
                    eprintln!("hubiod: Store state not saved: {e:#}");
                    format!("verified state not saved to disk: {e:#}")
                });
                Response::ok(self.store_catalog())
            }
            (Job::Refresh(_), Err(e)) => {
                self.store.error = Some(format!("{e:#}"));
                Response::err(e)
            }
            (Job::Install(entry, staging), Ok(_)) => {
                let result = self.install_from_store(&ticket.peer, &entry, &staging);
                let _ = std::fs::remove_dir_all(&staging);
                self.pulse_store_finished(&entry, result.is_ok());
                match result {
                    Ok(v) => Response::ok(v),
                    Err(e) => Response::err(e),
                }
            }
            (Job::Install(entry, staging), Err(e)) => {
                let _ = std::fs::remove_dir_all(&staging);
                self.pulse_store_finished(&entry, false);
                Response::err(e)
            }
            (Job::Refresh(_), Ok(None)) => Response::err(anyhow::anyhow!("empty refresh")),
        }
    }

    fn pulse_store_finished(&mut self, entry: &CatalogEntry, ok: bool) {
        let info = &entry.target.custom;
        if let Ok(id) = info.id.parse::<ComponentId>() {
            self.pulse_install_finished(&id, &info.name, ok);
        }
    }

    fn install_from_store(
        &mut self,
        peer: &Peer,
        entry: &CatalogEntry,
        staging: &Path,
    ) -> anyhow::Result<Value> {
        // Le paquet doit être encore celui du catalogue (une actualisation a
        // pu le retirer ou le remplacer pendant le téléchargement).
        let still = self.store.trusted.as_ref().is_some_and(|t| {
            t.catalog()
                .iter()
                .any(|e| e.path == entry.path && e.target.sha256 == entry.target.sha256)
        });
        anyhow::ensure!(
            still,
            "{} changed in the catalog during the download: try again",
            entry.path
        );
        let info = &entry.target.custom;
        self.install_dir(
            peer,
            staging,
            &format!("store:{}", entry.path),
            Some((&info.id, &info.version, &info.kind, &info.name)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::journal::DEFAULT_RETENTION;
    use crate::policy::Policy;
    use hubio_registry::PackageInfo;
    use hubio_registry::publish::Repo;

    fn call(core: &mut Core, v: Value) -> Result<Value, String> {
        let r = core.handle_as(&Peer::User, serde_json::from_value(v).unwrap());
        if r.ok {
            Ok(r.result.unwrap())
        } else {
            Err(r.error.unwrap())
        }
    }

    fn agent(dir: &Path, id: &str, version: &str, caps: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join("hubio.toml"),
            format!("id = \"{id}\"\nname = \"Blagues\"\nversion = \"{version}\"\nkind = \"agent\"\nentry = \"AGENTS.md\"\ncapabilities = [{caps}]\n[agent]\ntools = []\n"),
        )
        .unwrap();
        std::fs::write(dir.join("AGENTS.md"), "Raconte une blague.").unwrap();
    }

    fn info(id: &str, version: &str) -> PackageInfo {
        PackageInfo {
            id: id.into(),
            version: version.into(),
            kind: "agent".into(),
            name: "Blagues".into(),
            summary: "Une blague par jour.".into(),
        }
    }

    fn open(tmp: &Path, root: &Path) -> Core {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.load_user_agents(tmp.join("user/agents")).unwrap();
        core.load_user_services(tmp.join("user/services")).unwrap();
        core.load_user_apps(tmp.join("user/apps")).unwrap();
        core.set_home(tmp.join("home")).unwrap();
        core.open_state(tmp.join("state"), DEFAULT_RETENTION)
            .unwrap();
        core.open_store(root, tmp.join("state/store")).unwrap();
        core.set_stored(tmp.join("stored.sock"));
        core
    }

    #[test]
    fn installer_depuis_le_store() {
        let tmp = tempfile::tempdir().unwrap();
        let t = tmp.path();
        std::fs::create_dir_all(t.join("home")).unwrap();
        let repo = Repo::open(t.join("reg"), t.join("keys"));
        repo.init("Hubio").unwrap();
        repo.delegate("example", "Exemple & Cie", "org.example")
            .unwrap();
        agent(&t.join("src"), "org.example.jokes", "1.0.0", "");
        repo.publish(
            &t.join("src"),
            info("org.example.jokes", "1.0.0"),
            Some("example"),
        )
        .unwrap();
        hubio_registry::stored::spawn_dir_server(&t.join("stored.sock"), repo.dir.clone()).unwrap();
        let root = repo.dir.join("1.root.json");
        let mut core = open(t, &root);

        // Avant actualisation : rien, et pas d'installation possible.
        let c = call(&mut core, json!({"method": "store_catalog"})).unwrap();
        assert_eq!(c["packages"].as_array().unwrap().len(), 0);
        let e = call(
            &mut core,
            json!({"method": "store_install", "params": {"id": "org.example.jokes"}}),
        )
        .unwrap_err();
        assert!(e.contains("not in the Store catalog"), "{e}");

        let c = call(&mut core, json!({"method": "store_refresh"})).unwrap();
        let p = &c["packages"][0];
        assert_eq!(p["id"], "org.example.jokes");
        assert_eq!(p["publisher"], "Exemple & Cie");
        assert_eq!(p["official"], false);
        assert!(p["installed"].is_null());

        let v = call(
            &mut core,
            json!({"method": "store_install", "params": {"id": "org.example.jokes"}}),
        )
        .unwrap();
        assert_eq!(v["version"], "1.0.0");
        assert_eq!(v["origin"], "external");
        // Un agent du Store arrive désactivé, comme tout agent installé.
        assert_ne!(v["state"], "enabled", "{v}");
        assert!(
            !t.join("state/store/staging")
                .read_dir()
                .unwrap()
                .any(|_| true)
        );
        let c = call(&mut core, json!({"method": "store_catalog"})).unwrap();
        assert_eq!(c["packages"][0]["installed"], "1.0.0");

        // Un paquet dont le contenu ne correspond pas à ce qui est signé.
        agent(&t.join("src"), "org.example.jokes", "1.0.0", "");
        repo.publish(
            &t.join("src"),
            info("org.example.jokes", "1.1.0"),
            Some("example"),
        )
        .unwrap();
        call(&mut core, json!({"method": "store_refresh"})).unwrap();
        let e = call(
            &mut core,
            json!({"method": "store_install", "params": {"id": "org.example.jokes"}}),
        )
        .unwrap_err();
        assert!(e.contains("as signed"), "{e}");

        // Une mise à jour qui demande plus attend l'accord.
        agent(
            &t.join("src"),
            "org.example.jokes",
            "1.2.0",
            r#""fs:~/Documents:write""#,
        );
        repo.publish(
            &t.join("src"),
            info("org.example.jokes", "1.2.0"),
            Some("example"),
        )
        .unwrap();
        let c = call(&mut core, json!({"method": "store_refresh"})).unwrap();
        assert_eq!(c["packages"][0]["update"], true);
        let v = call(
            &mut core,
            json!({"method": "store_install", "params": {"id": "org.example.jokes"}}),
        )
        .unwrap();
        assert_eq!(v["version"], "1.0.0");
        assert_eq!(v["pending_update"]["version"], "1.2.0");

        // Le paquet servi est remplacé par un autre : refusé, rien ne change.
        let path = repo.dir.join("packages/org.example.jokes/1.2.0.hubio");
        let mut bytes = std::fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        std::fs::write(&path, bytes).unwrap();
        let e = call(
            &mut core,
            json!({"method": "store_install", "params": {"id": "org.example.jokes"}}),
        )
        .unwrap_err();
        assert!(e.contains("not the one the registry signed"), "{e}");

        // Redémarrage : le catalogue vérifié est relu du cache.
        drop(core);
        let mut core = open(t, &root);
        let c = call(&mut core, json!({"method": "store_catalog"})).unwrap();
        assert_eq!(c["packages"][0]["version"], "1.2.0");
        assert_eq!(c["registry"], "Hubio");
    }

    #[test]
    fn un_composant_du_systeme_ne_se_remplace_pas_par_le_store() {
        let tmp = tempfile::tempdir().unwrap();
        let t = tmp.path();
        std::fs::create_dir_all(t.join("home")).unwrap();
        let repo = Repo::open(t.join("reg"), t.join("keys"));
        repo.init("Hubio").unwrap();
        let src = t.join("src");
        std::fs::create_dir_all(src.join("ui")).unwrap();
        std::fs::write(
            src.join("hubio.toml"),
            "id = \"org.hubio.notes\"\nname = \"Notes\"\nversion = \"99.0.0\"\nkind = \"app\"\nentry = \"ui/index.html\"\n",
        )
        .unwrap();
        std::fs::write(src.join("ui/index.html"), "x").unwrap();
        let mut i = info("org.hubio.notes", "99.0.0");
        i.kind = "app".into();
        i.name = "Notes".into();
        repo.publish(&src, i, None).unwrap();
        hubio_registry::stored::spawn_dir_server(&t.join("stored.sock"), repo.dir.clone()).unwrap();
        let mut core = open(t, &repo.dir.join("1.root.json"));
        let c = call(&mut core, json!({"method": "store_refresh"})).unwrap();
        let p = c["packages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == "org.hubio.notes")
            .cloned();
        {
            let p = p.expect("au catalogue");
            assert!(p["blocked"].is_string(), "{p}");
            assert_eq!(p["update"], false);
            let e = call(
                &mut core,
                json!({"method": "store_install", "params": {"id": "org.hubio.notes"}}),
            )
            .unwrap_err();
            assert!(e.contains("system"), "{e}");
        }
    }
}
