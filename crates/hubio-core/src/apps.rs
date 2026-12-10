//! Les apps générées : Hubio écrit une app à la demande, l'utilisateur
//! approuve ses droits, puis l'app récupère des données par le cœur.
//!
//! - **Où** : un dossier à part (`hubiod --user-apps`, `/var/lib/hubio-apps`
//!   dans l'image), que le cœur seul écrit, comme celui des agents de
//!   l'utilisateur. Une app y est un `hubio.toml` (`kind = "app"`), un
//!   `app.json` (description, qui l'a écrite) et ses fichiers Web.
//! - **Qui écrit** : un agent qui détient `app:*:create` (le créateur
//!   d'apps, `org.hubio.app-builder`), par l'outil `app_create`, que le cœur
//!   calcule. Le code est du vrai code (HTML, CSS, JavaScript) qui s'appuie
//!   sur le SDK servi par le shell (`hubio://sdk/hubio.js`).
//! - **Droits** : une app générée n'a **aucun** droit tant que l'utilisateur
//!   ne les a pas approuvés (`approve_app`). L'approbation est gardée par le
//!   cœur dans `<dossier>/.grants.json`, hors de portée de l'agent. Une app
//!   réécrite qui demande plus que ce qui était approuvé redevient « à
//!   approuver ». Les apps du système ont les droits de leur manifeste.
//! - **Accès** : la fenêtre d'une app (`hubio-shell --app <id>`) passe par
//!   son pont (code de confiance du shell), qui fixe l'identité de l'app :
//!   `hubio://api/<outil>` devient `app_tool` (outils de fichiers, voir
//!   `broker.rs`), `hubio://system/threads` devient `app_tasks`. Le cœur
//!   vérifie chaque appel contre les droits **accordés** ([`Core::app_granted`]).
//!
//! Ce qu'une app générée peut demander est borné
//! ([`Core::check_app_capabilities`]) : lister et lire des dossiers, l'état
//! de la machine, la liste des threads. Pas d'écriture, pas de réseau, pas
//! de modèle : une app générée affiche et organise des données ; pour agir,
//! on demande à Hubio, et ses agents passent par les approbations.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hubio_manifest::{Capability, ComponentId, Kind, Manifest};
use hubio_tools::app::{AppDraft, check_path};
use hubio_tools::{ToolEffect, ToolError, ToolRun};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agents::{Origin, USER_PREFIX, slug};
use crate::core::Core;
use crate::identity::Peer;
use crate::protocol::Labels;

/// Le fichier des droits approuvés, dans le dossier des apps générées.
const GRANTS: &str = ".grants.json";
/// Les métadonnées d'une app générée.
const META: &str = "app.json";
/// Le droit de toute app : ouvrir sa fenêtre.
const WINDOW: &str = "ui:window:open";

/// Ce que le cœur sait d'une app générée, au-delà de son manifeste.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppMeta {
    pub description: String,
    /// L'agent qui l'a écrite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<ComponentId>,
    /// Le thread où elle a été écrite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
}

/// Droits approuvés par l'utilisateur, par app générée.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppGrants(BTreeMap<ComponentId, Vec<Capability>>);

/// Une capability qu'une app peut demander, avec son explication pour
/// l'utilisateur (l'accueil la montre avant l'approbation).
pub fn describe_capability(c: &Capability) -> String {
    match (c.kind(), c.action()) {
        ("fs", "list") => format!("voir le contenu du dossier {}", c.scope()),
        ("fs", "read") => format!("lire les fichiers de {}", c.scope()),
        ("system", "read") => "voir l'état de la machine (batterie, réseau)".into(),
        ("task", "read") => "voir les threads et leur état".into(),
        ("ui", "open") => "ouvrir sa fenêtre".into(),
        _ => c.to_string(),
    }
}

impl Core {
    /// Le dossier des apps générées : créé s'il manque, ses apps chargées.
    /// À appeler après [`Core::load_components`] (et les agents de
    /// l'utilisateur) : une app qui porte un identifiant déjà pris est
    /// écartée.
    pub fn load_user_apps(&mut self, dir: impl AsRef<Path>) -> anyhow::Result<usize> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir)?;
        let mut n = 0;
        let mut entries: Vec<_> = std::fs::read_dir(&dir)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let path = entry.path().join("hubio.toml");
            if name.starts_with('.') || !path.is_file() {
                continue;
            }
            match Manifest::from_path(&path) {
                Ok(m) if m.id.as_str() != name || m.kind != Kind::App => {
                    eprintln!("hubiod : {} écarté : pas une app nommée {name}", path.display());
                }
                Ok(m) if self.components.contains_key(&m.id) => {
                    eprintln!("hubiod : {} écarté : l'id {} existe déjà", path.display(), m.id);
                }
                Ok(m) => {
                    self.component_dirs.insert(m.id.clone(), entry.path());
                    self.register(m);
                    n += 1;
                }
                Err(e) => eprintln!("hubiod : {} écarté : {e}", path.display()),
            }
        }
        self.app_grants = match std::fs::read_to_string(dir.join(GRANTS)) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                eprintln!("hubiod : {GRANTS} illisible ({e}) : aucune app approuvée");
                AppGrants::default()
            }),
            Err(_) => AppGrants::default(),
        };
        self.user_apps = Some(dir);
        Ok(n)
    }

    fn apps_dir(&self) -> anyhow::Result<PathBuf> {
        self.user_apps
            .clone()
            .ok_or_else(|| anyhow::anyhow!("pas de dossier pour les apps générées (hubiod --user-apps)"))
    }

    /// Une app générée (dans le dossier des apps de l'utilisateur) ?
    pub fn is_user_app(&self, id: &ComponentId) -> bool {
        match (self.component_dirs.get(id), &self.user_apps) {
            (Some(d), Some(u)) => d.starts_with(u),
            _ => false,
        }
    }

    fn app_manifest(&self, id: &ComponentId) -> anyhow::Result<&Manifest> {
        self.components
            .get(id)
            .filter(|m| m.kind == Kind::App)
            .ok_or_else(|| anyhow::anyhow!("app {id} inconnue"))
    }

    fn save_grants(&self) -> anyhow::Result<()> {
        let dir = self.apps_dir()?;
        let tmp = dir.join(".grants.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&self.app_grants)?)?;
        std::fs::rename(tmp, dir.join(GRANTS))?;
        Ok(())
    }

    /// Les droits dont une app dispose maintenant : ceux de son manifeste
    /// pour une app du système, ceux que l'utilisateur a approuvés (et que
    /// le manifeste demande encore) pour une app générée.
    pub fn app_granted(&self, id: &ComponentId) -> Vec<Capability> {
        let Ok(manifest) = self.app_manifest(id) else {
            return Vec::new();
        };
        if !self.is_user_app(id) {
            return manifest.capabilities.clone();
        }
        let approved = self.app_grants.0.get(id).cloned().unwrap_or_default();
        manifest
            .capabilities
            .iter()
            .filter(|c| approved.contains(c))
            .cloned()
            .collect()
    }

    fn app_meta(&self, id: &ComponentId) -> AppMeta {
        self.component_dirs
            .get(id)
            .and_then(|d| std::fs::read_to_string(d.join(META)).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Une app, telle que l'accueil la montre.
    fn app_view(&self, manifest: &Manifest) -> Value {
        let id = &manifest.id;
        let granted = self.app_granted(id);
        let pending: Vec<&Capability> = manifest
            .capabilities
            .iter()
            .filter(|c| !granted.contains(c))
            .collect();
        let rights: Vec<Value> = manifest
            .capabilities
            .iter()
            .filter(|c| c.to_string() != WINDOW)
            .map(|c| json!({"capability": c, "label": describe_capability(c), "granted": granted.contains(c)}))
            .collect();
        let meta = self.app_meta(id);
        json!({
            "id": id,
            "name": manifest.name,
            "version": manifest.version.to_string(),
            "origin": if self.is_user_app(id) { Origin::User } else { Origin::System },
            "generated": self.is_user_app(id),
            "description": meta.description,
            "author": meta.author,
            "task": meta.task,
            "rights": rights,
            "approved": pending.is_empty(),
        })
    }

    /// `list_apps` : toutes les apps, avec l'état de leurs droits.
    pub(crate) fn list_apps(&self) -> Value {
        Value::Array(
            self.components
                .values()
                .filter(|m| m.kind == Kind::App)
                .map(|m| self.app_view(m))
                .collect(),
        )
    }

    /// `approve_app` : l'utilisateur accorde à une app générée tous les
    /// droits que son manifeste demande.
    pub(crate) fn approve_app(&mut self, peer: &Peer, id: ComponentId) -> anyhow::Result<Value> {
        let manifest = self.app_manifest(&id)?.clone();
        anyhow::ensure!(self.is_user_app(&id), "{id} est une app du système : ses droits viennent avec elle");
        self.app_grants.0.insert(id.clone(), manifest.capabilities.clone());
        self.save_grants()?;
        self.audit(
            Self::actor(peer),
            json!({"type": "app_approved", "app": id, "capabilities": manifest.capabilities}),
        )?;
        Ok(self.app_view(&manifest))
    }

    /// `revoke_app` : retire les droits d'une app générée.
    pub(crate) fn revoke_app(&mut self, peer: &Peer, id: ComponentId) -> anyhow::Result<Value> {
        let manifest = self.app_manifest(&id)?.clone();
        anyhow::ensure!(self.is_user_app(&id), "{id} est une app du système");
        self.app_grants.0.remove(&id);
        self.save_grants()?;
        self.audit(Self::actor(peer), json!({"type": "app_revoked", "app": id}))?;
        Ok(self.app_view(&manifest))
    }

    /// `delete_app` : supprime une app générée et ses droits.
    pub(crate) fn delete_app(&mut self, peer: &Peer, id: ComponentId) -> anyhow::Result<Value> {
        self.app_manifest(&id)?;
        anyhow::ensure!(self.is_user_app(&id), "{id} est une app du système : elle ne se supprime pas");
        if let Some(path) = self.component_dirs.remove(&id) {
            std::fs::remove_dir_all(&path)?;
        }
        self.components.remove(&id);
        if self.app_grants.0.remove(&id).is_some() {
            self.save_grants()?;
        }
        self.audit(Self::actor(peer), json!({"type": "app_deleted", "app": id}))?;
        Ok(json!({"deleted": id}))
    }

    /// `app_session` : ce que le pont d'une fenêtre d'app doit savoir.
    pub(crate) fn app_session(&self, id: &ComponentId) -> anyhow::Result<Value> {
        let manifest = self.app_manifest(id)?;
        Ok(json!({
            "app": id,
            "name": manifest.name,
            "dir": self.component_dirs.get(id),
            "generated": self.is_user_app(id),
            "granted": self.app_granted(id),
        }))
    }

    fn app_holds(&self, app: &ComponentId, wanted: &Capability) -> anyhow::Result<()> {
        let granted = self.app_granted(app);
        anyhow::ensure!(
            granted.iter().any(|g| g.covers(wanted)),
            "l'app {app} n'a pas le droit {wanted} ({}){}",
            describe_capability(wanted),
            if self.is_user_app(app) && !self.app_manifest(app)?.capabilities.iter().any(|c| c.covers(wanted)) {
                " : il n'est pas dans son manifeste"
            } else if self.is_user_app(app) {
                " : approuve ses droits depuis l'accueil"
            } else {
                ""
            }
        );
        Ok(())
    }

    /// `app_tasks` : les threads, pour une app qui détient `task:*:read`.
    /// Sans contenu sensible : identifiant, description, agent, état.
    pub(crate) fn app_tasks(&mut self, app: ComponentId) -> anyhow::Result<Value> {
        self.app_holds(&app, &Capability::new("task", "*", "read")?)?;
        Ok(Value::Array(
            self.tasks
                .values()
                .map(|t| {
                    json!({
                        "id": t.id,
                        "description": t.description,
                        "agent": t.agent,
                        "parent": t.parent,
                        "state": t.state,
                        "suspended": t.suspended,
                    })
                })
                .collect(),
        ))
    }

    /// Ce que le créateur d'apps peut utiliser (outil `app_catalog`).
    pub(crate) fn app_catalog(&self) -> Value {
        let registry = &self.broker.app_registry;
        let tools: Vec<Value> = registry
            .names()
            .filter_map(|n| registry.get(n))
            .filter(|t| t.effect() == ToolEffect::Read)
            .map(|t| {
                let (kind, actions) = t.needs();
                json!({
                    "name": t.name(),
                    "description": t.description(),
                    "input_schema": t.input_schema(),
                    "needs": actions.iter().map(|a| format!("{kind}:~/<dossier>:{a}")).collect::<Vec<_>>(),
                })
            })
            .collect();
        let apps: Vec<Value> = self
            .components
            .values()
            .filter(|m| self.is_user_app(&m.id))
            .map(|m| json!({"app": m.id, "name": m.name, "description": self.app_meta(&m.id).description, "capabilities": m.capabilities}))
            .collect();
        json!({
            "tools": tools,
            "capabilities": {
                "fs:~/<dossier>:list": "lister un dossier et chercher dedans (fs_list, fs_stat, fs_search)",
                "fs:~/<dossier>:read": "lire les fichiers du dossier (fs_read)",
                "system:status:read": "store battery et network du SDK",
                "task:*:read": "store threads du SDK",
            },
            "apps": apps,
        })
    }

    /// Exécute `app_create` pour l'agent `caller`, dans la tâche `task`.
    pub(crate) fn app_create(
        &mut self,
        caller: &ComponentId,
        task: u64,
        arguments: &Value,
    ) -> Result<ToolRun, ToolError> {
        let invalid = |e: anyhow::Error| ToolError::Invalid(e.to_string());
        let failed = |e: anyhow::Error| ToolError::Failed(e.to_string());
        let draft = AppDraft::parse(arguments)?;
        let dir = self.apps_dir().map_err(failed)?;
        let mut capabilities = draft.capabilities();
        self.check_app_capabilities(&capabilities).map_err(invalid)?;
        let window: Capability = WINDOW.parse().expect("valide");
        if !capabilities.contains(&window) {
            capabilities.insert(0, window);
        }
        let (id, version, before) = match &draft.app {
            Some(app) => {
                let id: ComponentId = app.parse().map_err(|e: hubio_manifest::ManifestError| ToolError::Invalid(e.to_string()))?;
                if !self.is_user_app(&id) {
                    return Err(ToolError::Invalid(format!("{id} n'est pas une app générée : on ne peut que la réécrire si elle l'est")));
                }
                let old = self.app_manifest(&id).map_err(invalid)?;
                let mut v = old.version.clone();
                v.patch += 1;
                (id.clone(), v, self.app_granted(&id))
            }
            None => {
                let base = slug(&draft.name);
                let id = (1..)
                    .map(|i| match i {
                        1 => format!("{USER_PREFIX}.{base}"),
                        i => format!("{USER_PREFIX}.{base}-{i}"),
                    })
                    .filter_map(|s| s.parse::<ComponentId>().ok())
                    .find(|id| !self.components.contains_key(id) && !dir.join(id.as_str()).exists())
                    .expect("un identifiant libre finit par se trouver");
                (id, semver::Version::new(0, 1, 0), Vec::new())
            }
        };
        let manifest = Manifest {
            id: id.clone(),
            name: draft.name.trim().to_owned(),
            version,
            kind: Kind::App,
            entry: "index.html".into(),
            capabilities: capabilities.clone(),
            provides: Vec::new(),
            agent: None,
        };
        let manifest = Manifest::from_toml(&toml::to_string(&manifest).map_err(|e| failed(e.into()))?)
            .map_err(|e| ToolError::Invalid(e.to_string()))?;
        let meta = AppMeta {
            description: draft.description.trim().to_owned(),
            author: Some(caller.clone()),
            task: Some(task),
        };
        let path = write_app(&dir, &manifest, &meta, &draft).map_err(failed)?;
        let updated = draft.app.is_some();
        self.component_dirs.insert(id.clone(), path);
        self.register(manifest.clone());
        // Une réécriture qui ne demande rien de plus garde son approbation.
        let approved = updated && capabilities.iter().all(|c| before.contains(c));
        if !approved && self.app_grants.0.remove(&id).is_some() {
            self.save_grants().map_err(failed)?;
        }
        self.audit(
            caller.as_str(),
            json!({"type": if updated { "app_updated" } else { "app_created" }, "app": id, "task": task, "capabilities": capabilities, "files": draft.files.iter().map(|f| &f.path).collect::<Vec<_>>()}),
        )
        .map_err(failed)?;
        let rights: Vec<String> = capabilities
            .iter()
            .filter(|c| c.to_string() != WINDOW)
            .map(describe_capability)
            .collect();
        Ok(ToolRun {
            output: json!({
                "app": id,
                "name": manifest.name,
                "updated": updated,
                "approved": approved || rights.is_empty(),
                "rights": rights,
                "next": if approved || rights.is_empty() {
                    "L'app est dans l'accueil, prête à ouvrir."
                } else {
                    "L'app est dans l'accueil. L'utilisateur doit approuver ses droits avant qu'elle reçoive des données."
                },
            })
            .to_string(),
            labels: Labels::default(),
            undo: None,
        })
    }

    /// Ce qu'une app peut demander : des outils en lecture, les chemins
    /// qu'ils lisent, l'état de la machine, les threads.
    pub(crate) fn check_app_capabilities(&self, caps: &[Capability]) -> anyhow::Result<()> {
        anyhow::ensure!(caps.len() <= 24, "trop de droits (24 au plus)");
        for c in caps {
            match (c.kind(), c.action()) {
                ("ui", "open") if c.to_string() == WINDOW => {}
                ("system", "read") if c.scope() == "status" => {}
                ("task", "read") if c.scope() == "*" => {}
                ("fs", "read" | "list") => {
                    hubio_tools::HomePath::parse(c.scope()).map_err(|e| anyhow::anyhow!("{c} : {e}"))?;
                }
                _ => anyhow::bail!(
                    "{c} : une app ne peut pas demander ce droit (permis : fs:~/…:list, fs:~/…:read, system:status:read, task:*:read)"
                ),
            }
        }
        Ok(())
    }
}

/// Écrit `<dir>/<id>/` d'un coup : dossier temporaire puis renommage.
fn write_app(dir: &Path, manifest: &Manifest, meta: &AppMeta, draft: &AppDraft) -> anyhow::Result<PathBuf> {
    let target = dir.join(manifest.id.as_str());
    let tmp = dir.join(format!(".{}.tmp", manifest.id));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let header = "# App générée par un agent, écrite par le cœur Hubio (app_create).\n\
                  # Ses droits ne valent qu'une fois approuvés par l'utilisateur.\n";
    std::fs::write(tmp.join("hubio.toml"), format!("{header}{}", toml::to_string(manifest)?))?;
    std::fs::write(tmp.join(META), serde_json::to_vec_pretty(meta)?)?;
    for f in &draft.files {
        check_path(&f.path).map_err(|e| anyhow::anyhow!(e.to_string()))?;
        anyhow::ensure!(f.path != META, "{META} est écrit par le cœur");
        let path = tmp.join(&f.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, &f.content)?;
    }
    if target.exists() {
        let old = dir.join(format!(".{}.old", manifest.id));
        let _ = std::fs::remove_dir_all(&old);
        std::fs::rename(&target, &old)?;
        std::fs::rename(&tmp, &target)?;
        let _ = std::fs::remove_dir_all(&old);
    } else {
        std::fs::rename(&tmp, &target)?;
    }
    Ok(target)
}
