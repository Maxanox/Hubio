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
//! ([`Core::check_app_capabilities`]) : les fichiers sous `~` (lister, lire,
//! écrire, déplacer, mettre à la corbeille), les outils des composants WASM,
//! l'état de la machine, la liste des threads. Pas de réseau, pas de modèle,
//! pas de shell, pas de délégation. Chaque appel passe par les droits
//! accordés, puis par les règles « refuser » de l'utilisateur, et toute
//! action (écriture, outil de composant) est auditée au nom de l'app.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hubio_manifest::{Capability, ComponentId, Kind, Manifest};
use hubio_tools::app::{AppDraft, check_path};
use hubio_tools::{ToolError, ToolRun};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agents::{USER_PREFIX, slug};
use crate::core::Core;
use crate::identity::Peer;
use crate::policy::Decision;
use crate::protocol::{Labels, MemberKind};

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
        ("fs", "list") => format!("see the list of files in {}", c.scope()),
        ("fs", "read") => format!("read the files in {} (and search them)", c.scope()),
        ("fs", "write") => format!("create and edit files in {}", c.scope()),
        ("fs", "delete") => format!("move files in {} to the trash", c.scope()),
        ("fs", "move") => format!("move files in {}", c.scope()),
        ("tool", "invoke") => format!("use the {} tool of a component", c.scope()),
        ("system", "read") => "see the machine's status (battery, network)".into(),
        ("task", "read") => "see the threads and their state".into(),
        ("ui", "open") => "open its window".into(),
        ("storage", "readwrite") if c.scope() == "kv" => {
            "keep its own settings and state on this computer".into()
        }
        ("storage", "readwrite") if c.scope() == "db" => {
            "keep its own database on this computer".into()
        }
        ("index", "write") => {
            "make its own items findable from the search (Super+K) and known to Hubio".into()
        }
        ("pulse", "show") => {
            "show what it is doing live in Pulse, the centre of the top bar (a timer, music, a download)".into()
        }
        ("profile", "read") => match hubio_tools::profile::Field::from_id(c.scope()) {
            Some(f) => format!("read “{}” in your profile", f.label()),
            None => "read your whole profile (name, email, phone, address…)".into(),
        },
        ("web", "browse") => format!(
            "open the pages of {} and its subdomains; these pages load images, scripts, videos and frames from any https site",
            c.scope()
        ),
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
                    eprintln!(
                        "hubiod: {} skipped: not an app named {name}",
                        path.display()
                    );
                }
                Ok(m) if self.components.contains_key(&m.id) => {
                    eprintln!(
                        "hubiod: {} skipped: the id {} already exists",
                        path.display(),
                        m.id
                    );
                }
                Ok(m) => {
                    self.component_dirs.insert(m.id.clone(), entry.path());
                    self.register(m);
                    n += 1;
                }
                Err(e) => eprintln!("hubiod: {} skipped: {e}", path.display()),
            }
        }
        self.app_grants = match std::fs::read_to_string(dir.join(GRANTS)) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                eprintln!("hubiod: {GRANTS} unreadable ({e}): no app approved");
                AppGrants::default()
            }),
            Err(_) => AppGrants::default(),
        };
        if let Some(ctx) = &self.broker.ctx {
            ctx.set_apps_dir(dir.clone());
        }
        self.user_apps = Some(dir);
        Ok(n)
    }

    fn apps_dir(&self) -> anyhow::Result<PathBuf> {
        self.user_apps
            .clone()
            .ok_or_else(|| anyhow::anyhow!("no folder for generated apps (hubiod --user-apps)"))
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
            .ok_or_else(|| anyhow::anyhow!("unknown app {id}"))
    }

    fn save_grants(&self) -> anyhow::Result<()> {
        let dir = self.apps_dir()?;
        crate::files::write_atomic(
            &dir.join(GRANTS),
            &serde_json::to_vec_pretty(&self.app_grants)?,
        )?;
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

    pub(crate) fn app_meta(&self, id: &ComponentId) -> AppMeta {
        self.component_dirs
            .get(id)
            .and_then(|d| std::fs::read_to_string(d.join(META)).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Every right the app asks for is granted.
    pub(crate) fn app_approved(&self, manifest: &Manifest) -> bool {
        let granted = self.app_granted(&manifest.id);
        manifest.capabilities.iter().all(|c| granted.contains(c))
    }

    /// Une app, telle que l'accueil la montre.
    fn app_view(&self, manifest: &Manifest) -> Value {
        let id = &manifest.id;
        let granted = self.app_granted(id);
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
            "origin": self.origin_of(id),
            "generated": self.is_user_app(id),
            "description": meta.description,
            "author": meta.author,
            "task": meta.task,
            "rights": rights,
            "approved": self.app_approved(manifest),
            // Une app Web : l'adresse de son site (voir hubio_manifest::web).
            "web": manifest.web_start(),
            // Une icône fournie par l'app (icon.svg dans son dossier), que
            // l'accueil peut charger ; sinon l'accueil choisit la sienne.
            "icon": self
                .component_dirs
                .get(id)
                .filter(|d| d.join("icon.svg").is_file())
                .map(|_| format!("hubio://app/{id}/icon.svg")),
            // Sait servir de vue dans un hub (table [hub] du manifeste).
            "hub": manifest.hub,
            // Sait flotter en petite fenêtre (table [pip] du manifeste).
            "pip": manifest.pip,
            // Publie un aperçu pour les hubs (table [preview]).
            "preview": manifest.preview.as_ref().map(|p| &p.label),
            // Montre son activité dans Pulse (table [pulse]).
            "pulse": manifest.pulse.as_ref().map(|p| &p.label),
            // Its pictures, with their source and licence.
            "images": self.app_images(id),
        })
    }

    /// `list_apps` : toutes les apps, avec l'état de leurs droits.
    pub(crate) fn list_apps(&self) -> Value {
        Value::Array(
            self.components
                .values()
                .filter(|m| m.kind == Kind::App && self.is_enabled(&m.id))
                .map(|m| self.app_view(m))
                .collect(),
        )
    }

    /// `approve_app` : l'utilisateur accorde à une app générée tous les
    /// droits que son manifeste demande.
    pub(crate) fn approve_app(&mut self, peer: &Peer, id: ComponentId) -> anyhow::Result<Value> {
        let manifest = self.app_manifest(&id)?.clone();
        anyhow::ensure!(
            self.is_user_app(&id),
            "{id} is a system app: its rights come with it"
        );
        self.app_grants
            .0
            .insert(id.clone(), manifest.capabilities.clone());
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
        anyhow::ensure!(self.is_user_app(&id), "{id} is a system app");
        self.app_grants.0.remove(&id);
        self.save_grants()?;
        self.audit(Self::actor(peer), json!({"type": "app_revoked", "app": id}))?;
        Ok(self.app_view(&manifest))
    }

    /// `delete_app` : supprime une app générée et ses droits.
    pub(crate) fn delete_app(&mut self, peer: &Peer, id: ComponentId) -> anyhow::Result<Value> {
        self.app_manifest(&id)?;
        anyhow::ensure!(
            self.is_user_app(&id),
            "{id} is a system app: it can't be deleted"
        );
        if let Some(path) = self.component_dirs.remove(&id) {
            std::fs::remove_dir_all(&path)?;
        }
        self.components.remove(&id);
        if self.app_grants.0.remove(&id).is_some() {
            self.save_grants()?;
        }
        self.audit(Self::actor(peer), json!({"type": "app_deleted", "app": id}))?;
        self.forget_component_state(&id);
        Ok(json!({"deleted": id}))
    }

    /// `app_session` : ce que le pont d'une fenêtre d'app doit savoir.
    pub(crate) fn app_session(&self, id: &ComponentId) -> anyhow::Result<Value> {
        let manifest = self.app_manifest(id)?;
        anyhow::ensure!(
            self.is_enabled(id),
            "the app {id} is disabled: turn it back on from the Components page"
        );
        Ok(json!({
            "app": id,
            "name": manifest.name,
            "dir": self.component_dirs.get(id),
            "generated": self.is_user_app(id),
            "granted": self.app_granted(id),
        }))
    }

    fn app_holds(&self, app: &ComponentId, wanted: &Capability) -> anyhow::Result<()> {
        anyhow::ensure!(self.is_enabled(app), "the app {app} is disabled");
        let granted = self.app_granted(app);
        anyhow::ensure!(
            granted.iter().any(|g| g.covers(wanted)),
            "the app {app} doesn't have the right {wanted} ({}){}",
            describe_capability(wanted),
            if self.is_user_app(app)
                && !self
                    .app_manifest(app)?
                    .capabilities
                    .iter()
                    .any(|c| c.covers(wanted))
            {
                ": it isn't in its manifest"
            } else if self.is_user_app(app) {
                ": approve its rights in Apps"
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

    /// Les règles de l'utilisateur appliquées à un appel d'app : une règle
    /// « refuser » qui couvre une des capabilities l'emporte sur les droits
    /// accordés. « Demander » vaut accord : l'utilisateur a déjà approuvé ces
    /// droits pour l'app, et c'est lui qui agit dans l'app.
    pub(crate) fn app_rules_allow(&self, required: &[Capability]) -> anyhow::Result<()> {
        for c in required {
            // Une règle visant un seul agent ne vaut pas pour une app.
            if let Some(rule) = self.policy.all_rules().find(|r| {
                r.agent.is_none() && r.decision == Decision::Deny && r.capability.covers(c)
            }) {
                anyhow::bail!("{c} denied by the user's rule {}", rule.capability);
            }
        }
        Ok(())
    }

    /// Ce que le créateur d'apps peut utiliser (outil `app_catalog`).
    pub(crate) fn app_catalog(&self) -> Value {
        let describe = |t: &dyn hubio_tools::Tool, needs: Vec<String>| {
            json!({
                "name": t.name(),
                "description": t.description(),
                "effect": t.effect(),
                "input_schema": t.input_schema(),
                "needs": needs,
            })
        };
        let files = &self.broker.app_registry;
        // Les outils des classeurs (sheet_*) servent l'app Tables : leurs
        // schémas, longs, feraient déborder le catalogue.
        let mut tools: Vec<Value> = files
            .names()
            .filter(|n| !n.starts_with("sheet_"))
            .filter_map(|n| files.get(n))
            .map(|t| {
                let (kind, actions) = t.needs();
                describe(
                    t.as_ref(),
                    actions
                        .iter()
                        .map(|a| format!("{kind}:~/<folder>:{a}"))
                        .collect(),
                )
            })
            .collect();
        let all = &self.broker.registry;
        tools.extend(
            all.names()
                .filter_map(|n| all.get(n))
                .filter(|t| is_component_tool(t.as_ref()))
                .map(|t| {
                    describe(
                        t.as_ref(),
                        vec![
                            t.invoke_capability()
                                .map(ToString::to_string)
                                .unwrap_or_default(),
                            "fs:~/<folder>:<action read or written by the tool>".into(),
                        ],
                    )
                }),
        );
        let apps: Vec<Value> = self
            .components
            .values()
            .filter(|m| self.is_user_app(&m.id))
            .map(|m| {
                // Les hubs où l'app est rangée (identifiants) : le créateur
                // d'apps peut dire où elle est sans le deviner.
                let hubs: Vec<&str> = self
                    .hubs
                    .hubs
                    .values()
                    .filter(|c| {
                        !c.archived
                            && c.members
                                .iter()
                                .any(|x| x.kind == MemberKind::App && x.target == m.id.as_str())
                    })
                    .map(|c| c.id.as_str())
                    .collect();
                // The agents need no path of the user's files.
                let images: Vec<Value> = self
                    .app_images(&m.id)
                    .iter()
                    .map(|i| json!({"path": i.path, "license": i.license, "author": i.author}))
                    .collect();
                json!({"app": m.id, "name": m.name, "description": self.app_meta(&m.id).description, "capabilities": m.capabilities, "hubs": hubs, "images": images, "preview": m.preview.as_ref().map(|p| &p.label), "pulse": m.pulse.as_ref().map(|p| &p.label)})
            })
            .collect();
        json!({
            "tools": tools,
            "capabilities": {
                "fs:~/<folder>:list": "list a folder (fs_list)",
                "fs:~/<folder>:read": "read the folder's files, search by name, inspect a file (fs_read, fs_search, fs_stat)",
                "fs:~/<folder>:write": "create files and folders (fs_write, fs_mkdir), replace a file while keeping its previous version (fs_save)",
                "fs:~/<folder>:move": "move or rename (fs_move, with write on the destination folder)",
                "fs:~/<folder>:delete": "move to the trash (fs_trash, reversible)",
                "tool:<component id>/<tool>:invoke": "call a component's tool (e.g. tool:org.hubio.text-tools/text_stats:invoke), with the fs rights it requires",
                "system:status:read": "the SDK's battery and network stores",
                "task:*:read": "the SDK's threads store",
                "storage:kv:readwrite": "the app's own key-value store (hubio.storage: get, set, delete, list; JSON values, 64 KiB each, 10 MiB in all)",
                "storage:db:readwrite": "the app's own SQLite database (hubio.db: query, exec, batch; one statement per call, batch = one transaction; no ATTACH/BEGIN; FTS5 allowed; 200 MiB)",
                "pulse:bar:show": "show what the app is doing now in Pulse, the centre of the top bar (added for you when app_create gets a `pulse`)",
                "profile:<field>:read": format!("read one field of the user's profile (hubio.profile.get() gives the fields the app may read, null when empty); ask only for the ones the app uses. Fields: {}", hubio_tools::profile::Field::ALL.iter().map(|f| f.id()).collect::<Vec<_>>().join(", ")),
                "index:app:write": "make the app's own items findable from the OS search (hubio.index: put(key, {title, text}), remove(key), clear(); write-only, 5000 items; put them again when the app starts)",
            },
            "apps": apps,
            "images": "an app can't load a picture from the Web, and app_create writes text only. To give it one: create the app with <img src=\"img/name.jpg\"> in its pages, then call app_image_add for each picture (a file of the user or an https address, with its licence; the user approves each). It lands at that path, stays when the app is rewritten, and the app reads the credits in its image-credits.json to show them.",
            "pulse": "an app that does something over time (a timer, music or a video playing, a long task with progress) shows it in Pulse, the live centre of the top bar: give app_create a `pulse` (e.g. \"Focus timer\"; the right is added and the user approves it) and call `pulse.set({title, value, caption, progress, ends_at, playing, controls})` from the SDK when it starts or changes (not every second: `ends_at` lets Pulse count down), `pulse.onControl(fn)` for its buttons (play, pause, previous, next, stop, open), `pulse.done({title})` when it finishes, `pulse.clear()` when it stops. `apps[].pulse` says which apps already do.",
            "preview": "an app can publish a widget, shown in the hubs' overviews and on the Home (give every app that has something worth a glance one, and say so to the user): give app_create a `preview` (what the widget shows, e.g. \"Last score\") and call `widget.set({title, value, caption, items: [{label, value}], progress})` from the SDK when it changes and at start, before any call that needs a right. No right needed. Give app_create a first `widget` card too, so that it shows something before the app has run. `apps[].preview` is what the app's widget shows, if any.",
        })
    }

    /// The rights `app_image_add` needs, for a generated app only.
    pub(crate) fn app_image_required(
        &self,
        arguments: &Value,
    ) -> Result<Vec<Capability>, ToolError> {
        let a = hubio_tools::app_image::ImageArgs::parse(arguments)?;
        let known = a.app.parse::<ComponentId>().is_ok_and(|id| {
            self.is_user_app(&id) && self.origin_of(&id) != crate::agents::Origin::External
        });
        if !known {
            return Err(ToolError::Invalid(format!(
                "{} is not a generated app: create it first with app_create",
                a.app
            )));
        }
        self.broker
            .registry
            .get(hubio_tools::app_image::TOOL)
            .expect("in the registry")
            .required(arguments)
    }

    /// The pictures of a generated app, with their source and licence.
    fn app_images(&self, id: &ComponentId) -> Vec<hubio_tools::app_image::Credit> {
        if !self.is_user_app(id) {
            return Vec::new();
        }
        self.component_dirs
            .get(id)
            .and_then(|d| hubio_tools::app_image::credits(d).ok())
            .unwrap_or_default()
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
        self.check_app_capabilities(&capabilities)
            .map_err(invalid)?;
        let window: Capability = WINDOW.parse().expect("valide");
        if !capabilities.contains(&window) {
            capabilities.insert(0, window);
        }
        let (id, version, before, kept_preview, kept_pulse) = match &draft.app {
            Some(app) => {
                let id: ComponentId = app.parse().map_err(|e: hubio_manifest::ManifestError| {
                    ToolError::Invalid(e.to_string())
                })?;
                if !self.is_user_app(&id) || self.origin_of(&id) == crate::agents::Origin::External
                {
                    return Err(ToolError::Invalid(format!(
                        "{id} is not a generated app: only generated apps can be rewritten"
                    )));
                }
                let old = self.app_manifest(&id).map_err(invalid)?;
                let mut v = old.version.clone();
                v.patch += 1;
                let kept = old.preview.clone();
                (
                    id.clone(),
                    v,
                    self.app_granted(&id),
                    kept,
                    old.pulse.clone(),
                )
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
                (id, semver::Version::new(0, 1, 0), Vec::new(), None, None)
            }
        };
        // Pulse (docs/pulse.md) : l'étiquette donnée, sinon celle d'avant ;
        // le droit demandé seul prend le nom de l'app. La table et le droit
        // vont ensemble.
        let pulse_right: Capability = hubio_manifest::PulseSection::RIGHT
            .parse()
            .expect("droit valide");
        let pulse = match (&draft.pulse, kept_pulse) {
            // "" : Pulse retiré, droit compris.
            (Some(label), _) if label.trim().is_empty() => {
                capabilities.retain(|c| c != &pulse_right);
                None
            }
            (Some(label), _) => Some(label.trim().to_owned()),
            (None, Some(old)) => Some(old.label),
            (None, None) => capabilities.contains(&pulse_right).then(|| {
                draft
                    .name
                    .trim()
                    .chars()
                    .take(hubio_manifest::PulseSection::MAX_LABEL)
                    .collect()
            }),
        }
        .map(|label| hubio_manifest::PulseSection { label });
        if pulse.is_some() && !capabilities.contains(&pulse_right) {
            capabilities.push(pulse_right);
        }
        let manifest = Manifest {
            format: hubio_manifest::MANIFEST_FORMAT,
            id: id.clone(),
            name: draft.name.trim().to_owned(),
            version,
            kind: Kind::App,
            entry: "index.html".into(),
            capabilities: capabilities.clone(),
            provides: Vec::new(),
            agent: None,
            hub: None,
            pip: None,
            // Une réécriture sans `preview` garde l'aperçu de l'app.
            preview: match &draft.preview {
                Some(label) => Some(hubio_manifest::PreviewSection {
                    label: label.trim().to_owned(),
                    resources: false,
                }),
                None => kept_preview,
            },
            pulse,
        };
        let manifest =
            Manifest::from_toml(&toml::to_string(&manifest).map_err(|e| failed(e.into()))?)
                .map_err(|e| ToolError::Invalid(e.to_string()))?;
        // The first card, checked before anything is written.
        let first_card = draft
            .widget
            .as_ref()
            .map(|card| {
                if manifest.preview.is_none() {
                    return Err(ToolError::Invalid(
                        "widget: give `preview` too (what the widget shows, in a few words)".into(),
                    ));
                }
                crate::user_widgets::app_card(card)
                    .map_err(|e| ToolError::Invalid(format!("widget: the card has faults:\n{e:#}")))
            })
            .transpose()?;
        let meta = AppMeta {
            description: draft.description.trim().to_owned(),
            author: Some(caller.clone()),
            task: Some(task),
        };
        let path = write_app(&dir, &manifest, &meta, &draft).map_err(failed)?;
        // L'aperçu change de sens : l'ancienne carte ne vaut plus.
        let relabeled = self
            .components
            .get(&id)
            .and_then(|m| m.preview.as_ref())
            .is_some_and(|old| manifest.preview.as_ref().map(|p| &p.label) != Some(&old.label));
        if relabeled {
            self.forget_app_preview(&id);
        }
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
        // Last: the app exists, so a card that can't be kept is no failure of
        // the call. `widget_shown` says what shows.
        if let Some(card) = first_card
            && let Err(e) = self.app_preview(&id, "widget_set", card)
        {
            eprintln!("hubiod: first card of {id} not kept: {e:#}");
        }
        let rights: Vec<String> = capabilities
            .iter()
            .filter(|c| c.to_string() != WINDOW)
            .map(describe_capability)
            .collect();
        // Une app créée dans un thread d'un hub va dans ce hub, comme la
        // note qu'y écrit l'agent généraliste. Un échec ici n'annule pas
        // l'app, qui existe : il est audité, et le résultat dit qu'elle
        // n'y est pas (l'agent ne doit pas affirmer le contraire).
        let hub = self.tasks.get(&task).and_then(|t| t.hub.clone());
        let in_hub = match &hub {
            Some(h) => match self.add_app_to_hub(caller, h, &id) {
                Ok(_) => self.hub(h).is_ok_and(|c| {
                    c.members
                        .iter()
                        .any(|m| m.kind == MemberKind::App && m.target == id.as_str())
                }),
                Err(e) => {
                    self.audit(
                        caller.as_str(),
                        json!({"type": "hub_follow_up", "task": task, "hub": h, "app": id, "ok": false, "error": e.to_string()}),
                    )
                    .map_err(failed)?;
                    false
                }
            },
            None => false,
        };
        let place = match (&hub, in_hub) {
            (Some(h), true) => format!("The app is in the hub {h} and in the Apps gallery"),
            (Some(h), false) => {
                format!("The app is in the Apps gallery; it could not be put in the hub {h}")
            }
            (None, _) => "The app is in the Apps gallery".to_owned(),
        };
        Ok(ToolRun {
            output: json!({
                "app": id,
                "name": manifest.name,
                "updated": updated,
                "approved": approved || rights.is_empty(),
                "rights": rights,
                "hub": hub,
                "in_hub": in_hub,
                // L'aperçu déclaré (`[preview]`), à donner par `preview.set`.
                "preview": manifest.preview.as_ref().map(|p| &p.label),
                // The widget already has a card to show.
                "widget_shown": self.app_previews.0.contains_key(&id),
                // L'activité dans Pulse (`[pulse]`), à donner par `pulse.set`.
                "pulse": manifest.pulse.as_ref().map(|p| &p.label),
                "next": if approved || rights.is_empty() {
                    format!("{place}, ready to open.")
                } else {
                    format!("{place}. The user must approve its rights before it gets any data.")
                },
            })
            .to_string(),
            labels: Labels::default(),
            // Une app neuve se défait (supprimée) ; une réécriture non : sa
            // version d'avant n'est pas gardée.
            undo: (!updated).then(|| hubio_tools::UndoEntry::DeleteApp {
                app: id.to_string(),
            }),
        })
    }

    /// Ce qu'une app peut demander : les actions sur des fichiers sous `~`
    /// (lister, lire, écrire, déplacer, mettre à la corbeille), les outils
    /// des composants WASM, l'état de la machine, les threads.
    pub(crate) fn check_app_capabilities(&self, caps: &[Capability]) -> anyhow::Result<()> {
        anyhow::ensure!(caps.len() <= 24, "too many rights (24 at most)");
        for c in caps {
            match (c.kind(), c.action()) {
                ("ui", "open") if c.to_string() == WINDOW => {}
                ("system", "read") if c.scope() == "status" => {}
                ("task", "read") if c.scope() == "*" => {}
                ("storage", "readwrite") if matches!(c.scope(), "kv" | "db") => {}
                ("index", "write") if c.scope() == "app" => {}
                ("pulse", "show") if c.scope() == "bar" => {}
                ("profile", "read") => anyhow::ensure!(
                    hubio_tools::profile::Field::from_id(c.scope()).is_some(),
                    "{c}: name one field per right (see app_catalog)"
                ),
                ("fs", "read" | "list" | "write" | "move" | "delete") => {
                    hubio_tools::HomePath::parse(c.scope())
                        .map_err(|e| anyhow::anyhow!("{c} : {e}"))?;
                }
                ("tool", "invoke") => {
                    // Un outil précis, nommé par son composant
                    // (`<id>/<nom>`) : jamais `*`, ni un composant entier.
                    let registry = &self.broker.registry;
                    let t = registry
                        .names()
                        .filter_map(|n| registry.get(n))
                        .find(|t| t.invoke_capability() == Some(c))
                        .ok_or_else(|| {
                            anyhow::anyhow!(
                                "{c}: not a component tool (form tool:<component id>/<tool>:invoke); see app_catalog"
                            )
                        })?;
                    anyhow::ensure!(
                        t.visible_to(caps),
                        "{c}: the tool reads or writes files; add the fs rights it needs"
                    );
                }
                _ => anyhow::bail!(
                    "{c}: an app can't ask for this right (allowed: fs:~/…:list|read|write|move|delete, tool:<component id>/<tool>:invoke, system:status:read, task:*:read, storage:kv:readwrite, storage:db:readwrite, index:app:write, pulse:bar:show, profile:<field>:read)"
                ),
            }
        }
        Ok(())
    }
}

/// Un outil fourni par un composant WASM (`needs` = `tool:invoke`) : une app
/// peut l'appeler avec `tool:<id>/<nom>:invoke` et les droits `fs` qu'il exige.
pub(crate) fn is_component_tool(t: &dyn hubio_tools::Tool) -> bool {
    t.needs().0 == "tool"
}

/// Écrit `<dir>/<id>/` d'un coup : dossier temporaire puis renommage.
fn write_app(
    dir: &Path,
    manifest: &Manifest,
    meta: &AppMeta,
    draft: &AppDraft,
) -> anyhow::Result<PathBuf> {
    let target = dir.join(manifest.id.as_str());
    let tmp = dir.join(format!(".{}.tmp", manifest.id));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let header = "# App generated by an agent, written by the Hubio core (app_create).\n\
                  # Its rights only count once approved by the user.\n";
    std::fs::write(
        tmp.join("hubio.toml"),
        format!("{header}{}", toml::to_string(manifest)?),
    )?;
    std::fs::write(tmp.join(META), serde_json::to_vec_pretty(meta)?)?;
    for f in &draft.files {
        check_path(&f.path).map_err(|e| anyhow::anyhow!(e.to_string()))?;
        anyhow::ensure!(f.path != META, "{META} is written by the core");
        let path = tmp.join(&f.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, &f.content)?;
    }
    // Its pictures stay, but for those the draft leaves out.
    let _writing = hubio_tools::app_image::writing();
    let mut images =
        hubio_tools::app_image::credits(&target).map_err(|e| anyhow::anyhow!(e.to_string()))?;
    if let Some(keep) = &draft.keep_images {
        if let Some(lost) = keep.iter().find(|k| images.iter().all(|i| &i.path != *k)) {
            anyhow::bail!("keep_images: the app has no picture {lost}");
        }
        images.retain(|i| keep.contains(&i.path));
    }
    for image in &images {
        let path = tmp.join(&image.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(target.join(&image.path), path)?;
    }
    if !images.is_empty() {
        std::fs::write(
            tmp.join(hubio_tools::app_image::CREDITS),
            serde_json::to_vec_pretty(&images)?,
        )?;
    }
    restrict(&tmp)?;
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

/// Droits Unix d'une app écrite : lisible par le shell (groupe hubio),
/// modifiable par le cœur seul, même avec un masque qui laisserait le groupe
/// écrire (`UMask=0007` de `hubiod.service`).
fn restrict(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if path.is_dir() { 0o750 } else { 0o640 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    if path.is_dir() {
        for entry in std::fs::read_dir(path)? {
            restrict(&entry?.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::policy::Policy;
    use hubio_protocol::protocol::{Request, Response};

    struct Fixture {
        core: Core,
        apps: tempfile::TempDir,
        home: tempfile::TempDir,
    }

    fn fixture() -> Fixture {
        let apps = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("Downloads")).unwrap();
        std::fs::write(home.path().join("Downloads/a.pdf"), "pdf").unwrap();
        std::fs::write(home.path().join(".secret"), "non").unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.load_user_apps(apps.path()).unwrap();
        core.set_home(home.path()).unwrap();
        Fixture { core, apps, home }
    }

    fn call(core: &mut Core, json: Value) -> Response {
        let req: Request = serde_json::from_value(json).unwrap();
        core.handle_as(&Peer::User, req)
    }

    fn ok(core: &mut Core, json: Value) -> Value {
        let r = call(core, json);
        assert!(r.ok, "{:?}", r.error);
        r.result.unwrap()
    }

    fn builder() -> ComponentId {
        "org.hubio.app-builder".parse().unwrap()
    }

    fn draft() -> Value {
        json!({
            "name": "Mon tableau de bord",
            "description": "L'heure et les téléchargements.",
            "capabilities": ["fs:~/Downloads:list", "task:*:read", "system:status:read"],
            "files": [
                {"path": "index.html", "content": "<script type=module src=app.js></script>"},
                {"path": "app.js", "content": "import { clock } from 'hubio://sdk/hubio.js';"}
            ]
        })
    }

    fn create(core: &mut Core, args: Value) -> Result<Value, ToolError> {
        core.app_create(&builder(), 7, &args)
            .map(|r| serde_json::from_str(&r.output).unwrap())
    }

    fn app_tool(core: &mut Core, app: &str, name: &str, args: Value) -> Response {
        call(
            core,
            json!({"method": "app_tool", "params": {"app": app, "name": name, "arguments": args}}),
        )
    }

    /// Une app générée qui montre son activité dans Pulse : `pulse` donne la
    /// table et ajoute le droit (à approuver) ; avant l'accord, `pulse_set`
    /// est refusé ; une réécriture sans `pulse` la garde.
    #[test]
    fn a_generated_app_shows_its_activity_in_pulse() {
        let mut f = fixture();
        let mut d = draft();
        d["capabilities"] = json!([]);
        d["pulse"] = json!("Focus timer");
        let out = create(&mut f.core, d.clone()).unwrap();
        assert_eq!(out["pulse"], "Focus timer", "{out}");
        assert_eq!(
            out["approved"], false,
            "le droit pulse est à approuver : {out}"
        );
        let app = out["app"].as_str().unwrap().to_owned();
        let activite = json!({"title": "Focus", "ends_at": crate::core::now_ms() + 60_000, "controls": ["pause", "stop"]});
        assert!(!app_tool(&mut f.core, &app, "pulse_set", activite.clone()).ok);
        ok(
            &mut f.core,
            json!({"method": "approve_app", "params": {"id": app}}),
        );
        let r = app_tool(&mut f.core, &app, "pulse_set", activite);
        assert!(r.ok, "{:?}", r.error);
        // Réécrite sans `pulse` : la table et le droit restent.
        let mut again = d.clone();
        again.as_object_mut().unwrap().remove("pulse");
        again["app"] = json!(app);
        let out = create(&mut f.core, again).unwrap();
        assert_eq!(out["pulse"], "Focus timer", "{out}");
        let catalog = f.core.app_catalog();
        assert!(
            catalog["apps"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["app"] == app && a["pulse"] == "Focus timer"),
            "{catalog}"
        );
        // Une étiquette sur deux lignes : refusée.
        let mut bad = draft();
        bad["pulse"] = json!("a\nb");
        assert!(create(&mut f.core, bad).is_err());
        // "" retire Pulse et son droit.
        let mut off = d.clone();
        off["pulse"] = json!("");
        off["app"] = json!(app);
        let out = create(&mut f.core, off).unwrap();
        assert!(out["pulse"].is_null(), "{out}");
        assert!(!app_tool(&mut f.core, &app, "pulse_set", json!({"title": "x"})).ok);

        // Une app déjà approuvée, réécrite avec `pulse` : le nouveau droit
        // est à approuver, rien ne passe avant.
        let mut plain = draft();
        plain["capabilities"] = json!([]);
        plain["name"] = json!("Sans Pulse");
        let out = create(&mut f.core, plain.clone()).unwrap();
        let id = out["app"].as_str().unwrap().to_owned();
        ok(
            &mut f.core,
            json!({"method": "approve_app", "params": {"id": id}}),
        );
        plain["app"] = json!(id);
        plain["pulse"] = json!("Import");
        let out = create(&mut f.core, plain).unwrap();
        assert_eq!(out["approved"], false, "{out}");
        assert!(!app_tool(&mut f.core, &id, "pulse_set", json!({"title": "x"})).ok);
    }

    /// Un widget en briques : vérifié par le cœur (fautes précises), puis
    /// posable sur le Home (bloc `widget:<app>`) ; le Home le reçoit avec
    /// sa vue, Hubio seulement son nom et ce qu'il montre.
    #[test]
    fn an_app_gives_its_widget_to_home() {
        let mut f = fixture();
        let mut d = draft();
        d["capabilities"] = json!([]);
        d["preview"] = json!("Office move");
        let app = create(&mut f.core, d).unwrap()["app"]
            .as_str()
            .unwrap()
            .to_owned();
        let kind = format!("widget:{app}");

        // Une brique inconnue, un texte illisible : refusé, avec les fautes.
        let r = app_tool(
            &mut f.core,
            &app,
            "widget_set",
            json!({"view": {"type": "stack", "children": [{"type": "iframe"}, {"type": "text", "text": "x", "color": "#202020"}]}}),
        );
        assert!(!r.ok);
        let e = r.error.unwrap_or_default();
        assert!(
            e.contains("view.children[0].type") && e.contains("contrast"),
            "{e}"
        );

        // L'exemple de docs/widgets.md passe.
        let view = json!({"type": "stack", "dir": "h", "gap": 20, "padding": 18,
            "background": {"linear": ["#2a2160", "#171233"], "angle": 160},
            "children": [
              {"type": "stack", "gap": 2, "children": [
                {"type": "text", "text": "Office move", "size": 13, "color": "muted"},
                {"type": "text", "text": "21 days", "size": 34, "weight": "bold"},
                {"type": "text", "text": "Packing starts Jan 4", "size": 13, "color": "muted"}]},
              {"type": "spacer"},
              {"type": "dots", "data": [1, 1, 1, 0.6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
               "columns": 7, "color": "accent", "today": 3, "width": 180}]});
        let r = app_tool(
            &mut f.core,
            &app,
            "widget_set",
            json!({"title": "Office move", "view": view, "views": {"S": {"type": "text", "text": "21 days", "size": 34}}}),
        );
        assert!(r.ok, "{:?}", r.error);

        let home = ok(&mut f.core, json!({"method": "get_home_layout"}));
        let w = home["widgets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["kind"] == kind.as_str())
            .cloned();
        let w = w.unwrap_or_else(|| panic!("{home}"));
        assert_eq!(w["label"], "Office move");
        assert_eq!(
            w["card"]["view"]["children"][0]["children"][1]["text"],
            "21 days"
        );
        assert_eq!(w["card"]["views"]["S"]["size"], 34);
        // Posé sur le Home par l'utilisateur.
        ok(
            &mut f.core,
            json!({"method": "set_home_layout", "params": {"blocks": [{"kind": "today", "size": "L"}, {"kind": kind, "size": "M"}]}}),
        );
        // Hubio le connaît par son nom et ce qu'il montre, pas par sa vue.
        let k = f.core.home_kinds();
        let k = k.iter().find(|k| k.kind == kind).unwrap();
        assert_eq!(k.shows, "Office move");
        assert_eq!(k.sizes.len(), 3);

        // W2 : cartes à venir, péremption, importance, erreur.
        let set = |f: &mut Fixture, card: Value| app_tool(&mut f.core, &app, "widget_set", card);
        let r = set(
            &mut f,
            json!({"value": "B12", "expires_ms": 2_000_000_000_000u64,
                   "relevance": {"score": 0.9, "until": 4_000_000_000_000u64},
                   "timeline": [{"at": 1_000, "value": "Boarding"}, {"at": 2_000, "caption": "Gate closed"}]}),
        );
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(f.core.widget_relevance(&kind, 1_000), Some(0.9));
        assert_eq!(f.core.widget_relevance(&kind, 5_000_000_000_000), None);
        // Dans le désordre, avec un champ qu'une entrée ne change pas, ou
        // une vue illisible : refusé.
        for (bad, want) in [
            (
                json!([{"at": 2, "value": "a"}, {"at": 1, "value": "b"}]),
                "after",
            ),
            (json!([{"at": 1, "expires_ms": 5}]), "changes only"),
            (json!([{"at": 1, "timeline": []}]), "changes only"),
            (json!([{"at": 1}]), "changes nothing"),
            (json!([{"at": 1, "items": []}]), "changes nothing"),
            (
                json!([{"at": 1, "view": {"type": "iframe"}}]),
                "timeline[0]",
            ),
        ] {
            let r = set(&mut f, json!({"value": "x", "timeline": bad}));
            let e = r.error.unwrap_or_default();
            assert!(!r.ok && e.contains(want), "{want}: {e}");
        }
        let r = set(&mut f, json!({"value": "x", "relevance": {"score": 2}}));
        assert!(!r.ok);
        // `{error}` seul : la carte d'avant reste, avec sa date ; elle ne
        // compte plus pour le rangement.
        let r = set(
            &mut f,
            json!({"value": "B12", "relevance": {"score": 0.87}, "timeline": [{"at": 0, "value": "x"}]}),
        );
        assert!(r.ok, "{:?}", r.error);
        let now = crate::core::now_ms();
        assert_eq!(f.core.widget_relevance(&kind, now), Some(0.9));
        let id: ComponentId = app.parse().unwrap();
        let before = f.core.app_previews.0[&id].updated_ms;
        let r = set(&mut f, json!({"error": "Can't reach the airline"}));
        assert!(r.ok, "{:?}", r.error);
        let kept = &f.core.app_previews.0[&id];
        assert_eq!(kept.card.value.as_deref(), Some("B12"));
        assert_eq!(kept.card.error.as_deref(), Some("Can't reach the airline"));
        assert_eq!(kept.updated_ms, before);
        assert_eq!(f.core.widget_relevance(&kind, now), None);
    }

    /// Une app qui déclare un aperçu ([preview]) donne sa carte par
    /// `preview_set` ; l'interface la reçoit avec le hub (pas les agents) ;
    /// une app sans [preview] ne peut pas en donner ; une réécriture sans
    /// `preview` garde l'aperçu.
    #[test]
    fn an_app_gives_its_preview_to_the_hub() {
        let mut f = fixture();
        let mut d = draft();
        d["capabilities"] = json!([]);
        d["preview"] = json!("Last score");
        let out = create(&mut f.core, d.clone()).unwrap();
        assert_eq!(out["preview"], "Last score", "{out}");
        let app = out["app"].as_str().unwrap().to_owned();
        let plain = create(&mut f.core, json!({"name": "Sans aperçu", "description": "x", "files": [{"path": "index.html", "content": ""}]})).unwrap();
        let plain = plain["app"].as_str().unwrap().to_owned();
        ok(
            &mut f.core,
            json!({"method": "create_hub", "params": {"name": "Physique"}}),
        );
        for a in [&app, &plain] {
            ok(
                &mut f.core,
                json!({"method": "add_to_hub", "params": {"id": "physique", "member": {"kind": "app", "target": a}}}),
            );
        }
        let hub = ok(
            &mut f.core,
            json!({"method": "get_hub", "params": {"id": "physique"}}),
        );
        assert_eq!(hub["previews"][&app]["label"], "Last score", "{hub}");
        assert!(hub["previews"][&app]["card"].is_null(), "{hub}");
        assert!(hub["previews"].get(&plain).is_none(), "{hub}");

        let card = json!({"value": "8/10", "caption": "Quantum basics", "items": [{"label": "Best", "value": "9/10"}], "progress": 0.8});
        let r = app_tool(&mut f.core, &app, "preview_set", card.clone());
        assert!(r.ok, "{:?}", r.error);
        let hub = ok(
            &mut f.core,
            json!({"method": "get_hub", "params": {"id": "physique"}}),
        );
        assert_eq!(hub["previews"][&app]["card"]["value"], "8/10", "{hub}");
        // Les agents ne reçoivent pas la carte (elle vient de l'app).
        assert!(
            f.core
                .get_hub("physique")
                .unwrap()
                .get("previews")
                .is_none()
        );
        // Sans [preview], ou une carte mal formée : refusé.
        assert!(!app_tool(&mut f.core, &plain, "preview_set", card).ok);
        assert!(!app_tool(&mut f.core, &app, "preview_set", json!({"html": "<b>"})).ok);
        // Réécrite sans `preview` : l'aperçu reste.
        let mut again = d.clone();
        again.as_object_mut().unwrap().remove("preview");
        again["app"] = json!(app);
        let out = create(&mut f.core, again).unwrap();
        assert_eq!(out["preview"], "Last score", "{out}");
        let catalog = f.core.app_catalog();
        assert!(
            catalog["apps"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["app"] == app && a["preview"] == "Last score"),
            "{catalog}"
        );
        // Effacée par l'app.
        assert!(app_tool(&mut f.core, &app, "preview_clear", json!({})).ok);
        let hub = ok(
            &mut f.core,
            json!({"method": "get_hub", "params": {"id": "physique"}}),
        );
        assert!(hub["previews"][&app]["card"].is_null(), "{hub}");
    }

    /// `app_create` can give the widget's first card: it shows before the
    /// app is approved or has run, and is checked like `widget.set`.
    #[test]
    fn a_new_app_comes_with_its_first_card() {
        let mut f = fixture();
        let mut d = draft();
        d["widget"] = json!("{\"value\": \"12 days\"}");
        // Without `preview`, or with a faulty card: refused, nothing written.
        assert!(create(&mut f.core, d.clone()).is_err());
        d["preview"] = json!("Countdown");
        for bad in [
            json!("{\"html\": \"x\"}"),
            json!("{"),
            json!("{\"error\": \"x\"}"),
        ] {
            let mut d = d.clone();
            d["widget"] = bad;
            assert!(create(&mut f.core, d).is_err());
        }
        assert!(f.core.components.keys().all(|id| !f.core.is_user_app(id)));

        let out = create(&mut f.core, d.clone()).unwrap();
        assert_eq!(out["widget_shown"], true, "{out}");
        assert_eq!(out["approved"], false, "{out}");
        let app = out["app"].as_str().unwrap().to_owned();
        let view = f.core.preview_view(&app, None).unwrap();
        assert_eq!(view["card"]["value"], "12 days");
        assert_eq!(view["approved"], false);
        ok(
            &mut f.core,
            json!({"method": "approve_app", "params": {"id": app}}),
        );
        assert_eq!(f.core.preview_view(&app, None).unwrap()["approved"], true);
        // Rewritten without a card: the current one stays.
        d.as_object_mut().unwrap().remove("widget");
        d["app"] = json!(app);
        let out = create(&mut f.core, d).unwrap();
        assert_eq!(out["widget_shown"], true, "{out}");
    }

    /// A picture is asked for, whatever the profile, then stays when the app
    /// is rewritten, until the draft leaves it out.
    #[test]
    fn a_picture_waits_for_the_user_and_survives_a_rewrite() {
        let mut f = fixture();
        f.core.set_home(f.home.path()).unwrap();
        // A PNG header: 40 × 30.
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend([0, 0, 0, 40, 0, 0, 0, 30, 8, 6, 0, 0, 0, 0, 0, 0, 0]);
        std::fs::write(f.home.path().join("Downloads/a.png"), &png).unwrap();
        ok(
            &mut f.core,
            json!({"method": "set_safety", "params": {"profile": "open"}}),
        );
        let task = ok(
            &mut f.core,
            json!({"method": "create_task", "params": {"description": "Lisbon", "budget": 5, "agent": "org.hubio.app-builder"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let app = create(&mut f.core, draft()).unwrap()["app"]
            .as_str()
            .unwrap()
            .to_owned();
        let add = |core: &mut Core, app: &str, op: &str| {
            let r = core.handle_as(
                &Peer::Agent(builder()),
                serde_json::from_value(json!({"method": "call_tool", "params": {
                    "task": task, "op": op, "name": "app_image_add", "reason": "a picture",
                    "arguments": {"app": app, "from": "~/Downloads/a.png", "to": "img/a.png"}}}))
                .unwrap(),
            );
            serde_json::to_value(r.result.unwrap()).unwrap()
        };
        // Only a generated app takes one: said before the user is asked.
        for other in ["org.hubio.docs", "user.nothing"] {
            let r = add(&mut f.core, other, other);
            assert!(r.to_string().contains("not a generated app"), "{r}");
        }
        let r = add(&mut f.core, &app, "1");
        assert_eq!(r["status"], "pending", "{r}");
        // A yes for one picture, not for all those to come.
        let always = call(
            &mut f.core,
            json!({"method": "resolve", "params": {"request": r["request"], "decision": "always"}}),
        );
        assert!(!always.ok);
        let task_wide = call(
            &mut f.core,
            json!({"method": "resolve", "params": {"request": r["request"], "decision": "for_task"}}),
        );
        assert!(!task_wide.ok);
        ok(
            &mut f.core,
            json!({"method": "resolve", "params": {"request": r["request"], "approve": true}}),
        );
        let r = add(&mut f.core, &app, "1");
        assert_eq!(r["status"], "done", "{r}");
        let file = f.apps.path().join(&app).join("img/a.png");
        assert_eq!(std::fs::read(&file).unwrap(), png);

        let mut d = draft();
        d["app"] = json!(app);
        create(&mut f.core, d.clone()).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), png);
        let apps = ok(&mut f.core, json!({"method": "list_apps"}));
        let view = apps.as_array().unwrap().iter().find(|a| a["id"] == app);
        assert_eq!(view.unwrap()["images"][0]["source"], "~/Downloads/a.png");

        d["keep_images"] = json!(["img/b.png"]);
        assert!(create(&mut f.core, d.clone()).is_err());
        assert!(file.exists());
        d["keep_images"] = json!([]);
        create(&mut f.core, d).unwrap();
        assert!(!file.exists());
    }

    /// Une app créée dans un thread d'un hub va dans ce hub, et dans sa vue
    /// d'ensemble même rangée ; la réécrire ne la duplique pas ;
    /// `app_catalog` dit où elle est.
    #[test]
    fn an_app_created_in_a_hub_is_filed_there() {
        let mut f = fixture();
        let hub = ok(
            &mut f.core,
            json!({"method": "create_hub", "params": {"name": "Maths courses"}}),
        );
        let hub = hub["id"].as_str().unwrap().to_owned();
        // Une vue d'ensemble rangée, sans bloc d'apps.
        ok(
            &mut f.core,
            json!({"method": "update_hub", "params": {"id": hub, "blocks": [{"kind": "threads"}]}}),
        );
        let task = ok(
            &mut f.core,
            json!({"method": "create_task", "params": {"description": "Quiz", "budget": 5, "agent": "org.hubio.app-builder"}}),
        )["id"]
            .as_u64()
            .unwrap();
        ok(
            &mut f.core,
            json!({"method": "set_task_hub", "params": {"task": task, "hub": hub}}),
        );
        let made = |core: &mut Core, args: &Value| -> Value {
            serde_json::from_str(&core.app_create(&builder(), task, args).unwrap().output).unwrap()
        };
        let out = made(&mut f.core, &draft());
        assert_eq!(out["in_hub"], true, "{out}");
        assert!(out["next"].as_str().unwrap().contains(&hub), "{out}");
        let c = ok(
            &mut f.core,
            json!({"method": "get_hub", "params": {"id": hub}}),
        );
        let apps = |c: &Value| {
            c["members"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["kind"] == "app" && m["target"] == out["app"])
                .count()
        };
        assert_eq!(apps(&c), 1, "{c}");
        assert!(
            c["blocks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["kind"] == "apps"),
            "{c}"
        );
        // Réécrite : toujours une seule fois dans le hub.
        let mut again = draft();
        again["app"] = out["app"].clone();
        let out2 = made(&mut f.core, &again);
        assert_eq!(out2["in_hub"], true);
        let c = ok(
            &mut f.core,
            json!({"method": "get_hub", "params": {"id": hub}}),
        );
        assert_eq!(apps(&c), 1, "{c}");
        let blocks = c["blocks"].as_array().unwrap();
        assert_eq!(blocks.iter().filter(|b| b["kind"] == "apps").count(), 1);
        // Le catalogue du créateur d'apps dit où elle est.
        let catalog = f.core.app_catalog();
        let entry = catalog["apps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["app"] == out["app"])
            .unwrap()
            .clone();
        assert_eq!(entry["hubs"], json!([hub]));

        // Hors hub : pas de hub, et le résultat ne le prétend pas.
        let mut other = draft();
        other["name"] = json!("Autre");
        let out = create(&mut f.core, other).unwrap();
        assert_eq!(out["in_hub"], false);
        assert!(out["hub"].is_null());
    }

    #[test]
    fn a_generated_app_has_nothing_before_approval() {
        let mut f = fixture();
        let out = create(&mut f.core, draft()).unwrap();
        assert_eq!(out["app"], "user.mon-tableau-de-bord");
        assert_eq!(out["approved"], false);
        assert_eq!(out["rights"].as_array().unwrap().len(), 3);
        let dir = f.apps.path().join("user.mon-tableau-de-bord");
        assert!(dir.join("index.html").is_file() && dir.join("app.js").is_file());
        let manifest = Manifest::from_path(dir.join("hubio.toml")).unwrap();
        assert_eq!(manifest.kind, Kind::App);
        assert!(
            manifest
                .capabilities
                .iter()
                .any(|c| c.to_string() == WINDOW)
        );

        // Dans la liste des apps, à approuver.
        let apps = ok(&mut f.core, json!({"method": "list_apps"}));
        let app = apps
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == "user.mon-tableau-de-bord")
            .unwrap()
            .clone();
        assert_eq!(app["approved"], false);
        assert_eq!(app["generated"], true);
        assert_eq!(app["author"], "org.hubio.app-builder");
        assert_eq!(app["task"], 7);
        assert_eq!(app["description"], "L'heure et les téléchargements.");

        // Avant l'approbation : rien.
        let r = app_tool(
            &mut f.core,
            "user.mon-tableau-de-bord",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );
        assert!(r.error.unwrap().contains("approve"), "message clair");
        let r = call(
            &mut f.core,
            json!({"method": "app_tasks", "params": {"app": "user.mon-tableau-de-bord"}}),
        );
        assert!(!r.ok);
        let s = ok(
            &mut f.core,
            json!({"method": "app_session", "params": {"app": "user.mon-tableau-de-bord"}}),
        );
        assert_eq!(s["granted"], json!([]));

        // Approuvée : les données arrivent, dans la limite des droits.
        let a = ok(
            &mut f.core,
            json!({"method": "approve_app", "params": {"id": "user.mon-tableau-de-bord"}}),
        );
        assert_eq!(a["approved"], true);
        let r = app_tool(
            &mut f.core,
            "user.mon-tableau-de-bord",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );
        assert_eq!(r.result.unwrap()["entries"][0]["name"], "a.pdf");
        let r = app_tool(
            &mut f.core,
            "user.mon-tableau-de-bord",
            "fs_list",
            json!({"dir": "~"}),
        );
        assert!(r.error.unwrap().contains("fs:~:list"));
        let r = app_tool(
            &mut f.core,
            "user.mon-tableau-de-bord",
            "fs_read",
            json!({"path": "~/Downloads/a.pdf"}),
        );
        assert!(!r.ok, "lister n'est pas lire");
        assert!(
            ok(
                &mut f.core,
                json!({"method": "app_tasks", "params": {"app": "user.mon-tableau-de-bord"}})
            )
            .is_array()
        );

        // L'approbation survit à un redémarrage du cœur.
        let mut again = Core::new(Policy::default(), AuditLog::in_memory());
        again
            .load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        again.load_user_apps(f.apps.path()).unwrap();
        again.set_home(f.home.path()).unwrap();
        assert!(
            app_tool(
                &mut again,
                "user.mon-tableau-de-bord",
                "fs_list",
                json!({"dir": "~/Downloads"})
            )
            .ok
        );

        // Retirer, puis supprimer.
        ok(
            &mut f.core,
            json!({"method": "revoke_app", "params": {"id": "user.mon-tableau-de-bord"}}),
        );
        assert!(
            !app_tool(
                &mut f.core,
                "user.mon-tableau-de-bord",
                "fs_list",
                json!({"dir": "~/Downloads"})
            )
            .ok
        );
        ok(
            &mut f.core,
            json!({"method": "delete_app", "params": {"id": "user.mon-tableau-de-bord"}}),
        );
        assert!(!dir.exists());
        assert!(
            !call(
                &mut f.core,
                json!({"method": "approve_app", "params": {"id": "user.mon-tableau-de-bord"}})
            )
            .ok
        );

        // Tout est audité.
        let tail = ok(
            &mut f.core,
            json!({"method": "audit_tail", "params": {"limit": 50}}),
        )
        .to_string();
        for kind in ["app_created", "app_approved", "app_revoked", "app_deleted"] {
            assert!(tail.contains(kind), "{kind} : {tail}");
        }
    }

    #[test]
    fn rewriting_an_app_keeps_or_removes_the_approval() {
        let mut f = fixture();
        create(&mut f.core, draft()).unwrap();
        ok(
            &mut f.core,
            json!({"method": "approve_app", "params": {"id": "user.mon-tableau-de-bord"}}),
        );

        // Même droits (ou moins) : l'approbation reste.
        let mut d = draft();
        d["app"] = json!("user.mon-tableau-de-bord");
        d["capabilities"] = json!(["fs:~/Downloads:list"]);
        let out = create(&mut f.core, d.clone()).unwrap();
        assert_eq!(out["updated"], true);
        assert_eq!(out["approved"], true);
        let m = &f.core.components[&"user.mon-tableau-de-bord".parse::<ComponentId>().unwrap()];
        assert_eq!(m.version.to_string(), "0.1.1");

        // Un droit de plus : de nouveau à approuver.
        d["capabilities"] = json!(["fs:~/Downloads:list", "fs:~/Documents:read"]);
        let out = create(&mut f.core, d).unwrap();
        assert_eq!(out["approved"], false);
        assert!(
            !app_tool(
                &mut f.core,
                "user.mon-tableau-de-bord",
                "fs_list",
                json!({"dir": "~/Downloads"})
            )
            .ok
        );

        // Une app du nom déjà pris : un autre identifiant.
        let out = create(&mut f.core, draft()).unwrap();
        assert_eq!(out["app"], "user.mon-tableau-de-bord-2");
    }

    #[test]
    fn what_a_generated_app_cannot_request() {
        let mut f = fixture();
        for bad in [
            "fs:/etc:read",
            "fs:~/Documents:exec",
            "net:*:fetch",
            "model:local:invoke",
            "task:*:delegate",
            "app:*:create",
            "system:status:write",
            "tool:shell_exec:invoke",
        ] {
            let mut d = draft();
            d["capabilities"] = json!([bad]);
            assert!(create(&mut f.core, d).is_err(), "{bad}");
        }
        // Ni réécrire une app du système, ni écrire hors du dossier, ni le manifeste.
        let mut d = draft();
        d["app"] = json!("org.hubio.docs");
        assert!(create(&mut f.core, d).is_err());
        let mut d = draft();
        d["files"] =
            json!([{"path": "index.html", "content": ""}, {"path": "../x.js", "content": ""}]);
        assert!(create(&mut f.core, d).is_err());
        let mut d = draft();
        d["files"] =
            json!([{"path": "index.html", "content": ""}, {"path": "app.json", "content": "{}"}]);
        assert!(create(&mut f.core, d).is_err());
        // Les apps du système ne s'approuvent ni ne se suppriment.
        assert!(
            !call(
                &mut f.core,
                json!({"method": "approve_app", "params": {"id": "org.hubio.docs"}})
            )
            .ok
        );
        assert!(
            !call(
                &mut f.core,
                json!({"method": "delete_app", "params": {"id": "org.hubio.docs"}})
            )
            .ok
        );
        // Et elles gardent les droits de leur manifeste.
        let apps = ok(&mut f.core, json!({"method": "list_apps"}));
        let notes = apps
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == "org.hubio.docs")
            .unwrap()
            .clone();
        assert_eq!(notes["approved"], true);
        assert_eq!(notes["generated"], false);
        // Le dossier des apps n'est pas là : app_create échoue proprement.
        let mut bare = Core::new(Policy::default(), AuditLog::in_memory());
        assert!(bare.app_create(&builder(), 1, &draft()).is_err());
    }

    #[test]
    fn the_app_builder_goes_through_the_broker() {
        // Le vrai chemin : une tâche confiée au créateur d'apps, qui appelle
        // app_catalog puis app_create par call_tool ; tout est autorisé par
        // défaut (rien ne touche aux données), l'app attend l'approbation.
        let mut f = fixture();
        let task = ok(
            &mut f.core,
            json!({"method": "create_task", "params": {"description": "Crée une app", "budget": 5, "agent": "org.hubio.app-builder"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let agent = Peer::Agent(builder());
        let mut tool = |op: &str, name: &str, args: Value| {
            let req = json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args}});
            f.core
                .handle_as(&agent, serde_json::from_value(req).unwrap())
        };
        let r = tool("1", "app_catalog", json!({}));
        let out = r.result.unwrap();
        assert_eq!(out["status"], "done", "{out}");
        let catalog: Value =
            serde_json::from_str(out["output"]["content"].as_str().unwrap()).unwrap();
        let names: Vec<&str> = catalog["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(
            names.contains(&"fs_list") && names.contains(&"fs_read"),
            "{names:?}"
        );
        for name in ["fs_save", "fs_write", "fs_move", "fs_trash", "text_stats"] {
            assert!(names.contains(&name), "{name} : {names:?}");
        }
        for name in ["shell_exec", "task_delegate", "app_create", "agent_create"] {
            assert!(!names.contains(&name), "{name} : {names:?}");
        }
        let r = tool("2", "app_create", draft());
        let out = r.result.unwrap();
        assert_eq!(out["status"], "done", "{out}");
        assert!(
            out["output"]["content"]
                .as_str()
                .unwrap()
                .contains("user.mon-tableau-de-bord")
        );
        // Un agent sans app:*:create ne voit pas ces outils.
        let sorter = Peer::Agent("org.hubio.file-sorter".parse().unwrap());
        let t2 = ok(
            &mut f.core,
            json!({"method": "create_task", "params": {"description": "x", "budget": 5, "agent": "org.hubio.file-sorter"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let req = json!({"method": "list_tools", "params": {"task": t2}});
        let tools = f
            .core
            .handle_as(&sorter, serde_json::from_value(req).unwrap())
            .result
            .unwrap()
            .to_string();
        assert!(!tools.contains("app_create"));
    }

    #[test]
    fn an_approved_app_writes_moves_and_trashes() {
        let mut f = fixture();
        std::fs::create_dir_all(f.home.path().join("Documents")).unwrap();
        std::fs::write(
            f.home.path().join("Documents/rapport.md"),
            "# Titre\nun deux trois\n",
        )
        .unwrap();
        let mut d = draft();
        d["name"] = json!("Mes notes");
        d["capabilities"] = json!([
            "fs:~/Documents:read",
            "fs:~/Documents:write",
            "fs:~/Documents:move",
            "fs:~/Documents:delete",
            "tool:org.hubio.text-tools/text_stats:invoke"
        ]);
        let out = create(&mut f.core, d).unwrap();
        let app = out["app"].as_str().unwrap().to_owned();
        assert_eq!(out["approved"], false);

        // Avant l'approbation, aucune écriture.
        let args = json!({"path": "~/Documents/a.md", "content": "a"});
        assert!(!app_tool(&mut f.core, &app, "fs_write", args.clone()).ok);
        assert!(!f.home.path().join("Documents/a.md").exists());

        ok(
            &mut f.core,
            json!({"method": "approve_app", "params": {"id": app}}),
        );
        let r = app_tool(&mut f.core, &app, "fs_write", args);
        assert!(r.ok, "{:?}", r.error);
        let r = app_tool(
            &mut f.core,
            &app,
            "fs_save",
            json!({"path": "~/Documents/a.md", "content": "b"}),
        );
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(
            std::fs::read_to_string(f.home.path().join("Documents/a.md")).unwrap(),
            "b"
        );
        let r = app_tool(
            &mut f.core,
            &app,
            "fs_move",
            json!({"from": "~/Documents/a.md", "to_dir": "~/Documents/Archive"}),
        );
        assert!(r.ok, "{:?}", r.error);
        let r = app_tool(
            &mut f.core,
            &app,
            "fs_trash",
            json!({"path": "~/Documents/Archive/a.md"}),
        );
        assert!(r.ok, "{:?}", r.error);
        assert!(!f.home.path().join("Documents/Archive/a.md").exists());

        // Hors de ses droits : refusé.
        let r = app_tool(
            &mut f.core,
            &app,
            "fs_write",
            json!({"path": "~/Downloads/x.txt", "content": "x"}),
        );
        assert!(!r.ok);
        // Ni le shell, ni la délégation, même nommés.
        for name in ["shell_exec", "task_delegate", "app_create"] {
            assert!(!app_tool(&mut f.core, &app, name, json!({})).ok, "{name}");
        }

        // L'outil d'un composant WASM, avec le droit fs qu'il exige.
        let r = app_tool(
            &mut f.core,
            &app,
            "text_stats",
            json!({"path": "~/Documents/rapport.md"}),
        );
        assert!(r.ok, "{:?}", r.error);
        assert!(r.result.unwrap().to_string().contains("2 lines"));

        // Une règle « refuser » de l'utilisateur l'emporte sur l'approbation.
        f.core.policy.rules.push(crate::policy::Rule {
            capability: "fs:~/Documents:write".parse().unwrap(),
            decision: Decision::Deny,
            agent: None,
        });
        let r = app_tool(
            &mut f.core,
            &app,
            "fs_write",
            json!({"path": "~/Documents/c.md", "content": "c"}),
        );
        assert!(r.error.unwrap().contains("rule"));
        assert!(!f.home.path().join("Documents/c.md").exists());

        // Tout est audité, refus compris.
        let tail = ok(
            &mut f.core,
            json!({"method": "audit_tail", "params": {"limit": 50}}),
        )
        .to_string();
        for tool in ["fs_write", "fs_save", "fs_move", "fs_trash", "text_stats"] {
            assert!(
                tail.contains(&format!("\"tool\":\"{tool}\"")),
                "{tool} : {tail}"
            );
        }
        assert!(tail.contains("\"ok\":false"));
    }
}
