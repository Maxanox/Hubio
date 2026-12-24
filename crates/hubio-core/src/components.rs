//! Gérer les composants, les trois sortes ensemble : apps, agents, services.
//!
//! - **Voir** (`components_overview`) : chaque composant avec son origine
//!   (système ou utilisateur), son état (activé, désactivé, à approuver),
//!   ses droits, et pour un service les outils qu'il fournit ; plus l'état
//!   des services du système que le cœur connaît (lui-même, `hubio-modeld`,
//!   le bac à sable du shell des agents).
//! - **Activer, désactiver** (`set_component_enabled`) : un composant
//!   désactivé reste installé mais ne sert plus. Une app ne s'ouvre plus,
//!   un agent ne reçoit plus de tâche (ni de thread), les outils d'un
//!   service sortent du registre. L'état est gardé par le cœur dans
//!   `<state>/components.json`. Hubio, l'agent natif, ne se désactive pas.
//! - **Installer, mettre à jour** (`install_component`) : depuis un dossier
//!   sous `~` qui contient un `hubio.toml` (et ses fichiers). Le cœur copie
//!   le dossier dans celui de l'utilisateur qui correspond à sa sorte
//!   (`--user-apps`, `--user-agents`, `--user-services`). Le même
//!   identifiant qu'un composant de l'utilisateur, avec une version plus
//!   grande, est une mise à jour. Un composant du système ne se remplace
//!   pas. Une app installée n'a aucun droit avant l'approbation de
//!   l'utilisateur, comme une app générée.
//! - **Supprimer** (`delete_component`) : un composant créé par
//!   l'utilisateur ou installé, jamais un du système.
//!
//! Trois provenances, quelle que soit la sorte (décision de Maxence) :
//! `system` (livré avec l'OS), `user` (créé par l'utilisateur, y compris
//! par un agent à sa demande : agent, app générée) et `external` (installé
//! depuis une autre source). Un composant externe porte une marque
//! `.install.json` dans son dossier (source, version, date), écrite par le
//! cœur ; il ne se modifie pas sur place, il se met à jour en réinstallant
//! une version plus grande.
//!
//! Mêmes contrôles pour l'utilisateur et pour un agent : un agent qui
//! détient `component:<id>:enable|disable|delete` ou `component:new:install`
//! passe par les outils `component_*` (module `component` de `hubio-tools`),
//! que le cœur exécute avec ces mêmes méthodes, après la politique (par
//! défaut « demander » pour le type `component`). Chaque changement est
//! audité.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hubio_manifest::{ComponentId, Kind, Manifest};
use hubio_tools::{Registry, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agents::Origin;
use crate::core::Core;
use crate::identity::Peer;

/// L'agent natif : il tient l'accueil, il ne se désactive pas.
pub const NATIVE_AGENT: &str = "org.hubio.assistant";
/// Le fichier d'état, dans le dossier `--state`.
const STATE_FILE: &str = "components.json";
/// La marque d'un composant installé depuis une autre source, écrite par le
/// cœur dans son dossier.
const INSTALL_MARK: &str = ".install.json";
/// Limites d'une installation.
const MAX_FILES: usize = hubio_registry::archive::MAX_FILES;
const MAX_BYTES: u64 = hubio_registry::archive::MAX_UNPACKED;

#[derive(Debug, Default, Serialize, Deserialize)]
struct ComponentsState {
    #[serde(default)]
    disabled: BTreeSet<ComponentId>,
}

/// Les outils d'un service WASM chargé, gardés pour pouvoir les retirer du
/// registre (service désactivé ou supprimé) et les y remettre.
pub(crate) type ServiceTools = std::collections::BTreeMap<ComponentId, Vec<Arc<dyn Tool>>>;

fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::App => "app",
        Kind::Agent => "agent",
        Kind::Service => "service",
    }
}

impl Core {
    // ----- État activé / désactivé -------------------------------------

    /// Un composant activé ? (tous le sont par défaut)
    pub fn is_enabled(&self, id: &ComponentId) -> bool {
        !self.disabled.contains(id)
    }

    /// Un agent désactivé n'agit plus, même pour une tâche déjà en cours :
    /// ni outil, ni modèle.
    pub(crate) fn ensure_enabled(&self, id: &ComponentId) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.is_enabled(id),
            "{id} is disabled: turn it back on from the Components page"
        );
        Ok(())
    }

    /// Oublie l'état d'un composant supprimé (un nouveau composant au même
    /// identifiant repart activé).
    pub(crate) fn forget_component_state(&mut self, id: &ComponentId) {
        self.forget_app_data(id);
        self.forget_app_preview(id);
        self.forget_app_pulse(id);
        if self.disabled.remove(id)
            && let Err(e) = self.save_components_state()
        {
            eprintln!("hubiod: {STATE_FILE} not written: {e:#}");
        }
    }

    /// Lit `<dir>/components.json` (appelé par `open_state`).
    pub(crate) fn load_components_state(&mut self, dir: &Path) {
        let path = dir.join(STATE_FILE);
        let read = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(anyhow::Error::from),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ComponentsState::default()),
            Err(e) => Err(e.into()),
        };
        let state = read.unwrap_or_else(|e| {
            // What was turned off is unknown: what doesn't come with the
            // system waits for the user to turn it on again.
            let state = ComponentsState {
                disabled: self
                    .components
                    .keys()
                    .filter(|id| self.origin_of(id) != Origin::System)
                    .cloned()
                    .collect(),
            };
            let kept = serde_json::to_vec_pretty(&state)
                .map_err(std::io::Error::from)
                .and_then(|bytes| crate::files::replace_unreadable(&path, &bytes))
                .map_or_else(
                    |e| format!("not replaced ({e})"),
                    |aside| format!("kept in {}", aside.display()),
                );
            eprintln!(
                "hubiod: {} unreadable ({e}), {kept}: {} component(s) turned off",
                path.display(),
                state.disabled.len()
            );
            state
        });
        self.disabled = state.disabled;
        self.components_state = Some(path);
        self.rebuild_registry();
    }

    fn save_components_state(&self) -> anyhow::Result<()> {
        let Some(path) = &self.components_state else {
            return Ok(());
        };
        crate::files::write_atomic(
            path,
            &serde_json::to_vec_pretty(&ComponentsState {
                disabled: self.disabled.clone(),
            })?,
        )?;
        Ok(())
    }

    /// Refait le registre des outils : ceux du système, plus ceux des
    /// services activés. Les appels en cours gardent l'ancien registre.
    pub(crate) fn rebuild_registry(&mut self) {
        let mut registry = Registry::standard();
        for (id, tools) in &self.service_tools {
            if !self.is_enabled(id) {
                continue;
            }
            for tool in tools {
                if let Err(e) = registry.try_add(Arc::clone(tool)) {
                    eprintln!("hubiod: tool of {id} skipped: {e}");
                }
            }
        }
        self.broker.registry = Arc::new(registry);
    }

    /// Un nom d'outil déjà pris (par le système ou par un autre service,
    /// même désactivé) écarte le service entier. Ses propres outils, lors
    /// d'une mise à jour, ne comptent pas.
    pub(crate) fn check_tool_names(
        &self,
        id: &ComponentId,
        tools: &[Arc<dyn Tool>],
    ) -> anyhow::Result<()> {
        let system = Registry::standard();
        for tool in tools {
            let name = tool.name();
            let other = self
                .service_tools
                .iter()
                .filter(|(other, _)| *other != id)
                .any(|(_, ts)| ts.iter().any(|t| t.name() == name));
            anyhow::ensure!(
                system.get(name).is_none() && !other,
                "the tool {name} already exists"
            );
        }
        Ok(())
    }

    pub(crate) fn set_component_enabled(
        &mut self,
        peer: &Peer,
        id: ComponentId,
        enabled: bool,
    ) -> anyhow::Result<Value> {
        anyhow::ensure!(self.components.contains_key(&id), "unknown component {id}");
        anyhow::ensure!(
            enabled || id.as_str() != NATIVE_AGENT,
            "Hubio, the native agent, can't be disabled: it runs the home screen"
        );
        anyhow::ensure!(
            !self.is_connected(&id) || matches!(peer, Peer::User | Peer::Declared),
            "only the user turns a connected agent on or off (Settings › Connected agents)"
        );
        let changed = if enabled {
            self.disabled.remove(&id)
        } else {
            self.disabled.insert(id.clone())
        };
        if !enabled {
            self.forget_app_context(&id);
        }
        if changed {
            if let Err(e) = self.save_components_state() {
                // Rien n'a changé : on revient à l'état d'avant.
                if enabled {
                    self.disabled.insert(id.clone());
                } else {
                    self.disabled.remove(&id);
                }
                return Err(e);
            }
            if self.service_tools.contains_key(&id) {
                self.rebuild_registry();
            }
            self.audit(
                Self::actor(peer),
                json!({"type": if enabled { "component_enabled" } else { "component_disabled" }, "component": id}),
            )?;
        }
        self.component_view(&id)
    }

    /// Retient comment le shell isolé s'exécute, pour l'état des services.
    pub fn note_sandbox(&mut self, spec: &str) {
        self.sandbox_spec = Some(spec.to_owned());
    }

    // ----- Voir ---------------------------------------------------------

    /// La provenance : système (hors des dossiers de l'utilisateur), externe
    /// (marque d'installation), sinon créé par l'utilisateur.
    pub(crate) fn origin_of(&self, id: &ComponentId) -> Origin {
        if self.is_connected(id) {
            return Origin::External;
        }
        let user_dirs = [&self.user_agents, &self.user_apps, &self.user_services];
        match self.component_dirs.get(id) {
            Some(d)
                if user_dirs
                    .iter()
                    .any(|u| u.as_ref().is_some_and(|u| d.starts_with(u))) =>
            {
                if d.join(INSTALL_MARK).is_file() {
                    Origin::External
                } else {
                    Origin::User
                }
            }
            _ => Origin::System,
        }
    }

    /// The component that provides this tool, if it was
    /// installed from elsewhere (neither the system's nor the user's).
    pub(crate) fn external_component_of(&self, tool: &dyn hubio_tools::Tool) -> Option<String> {
        let c = tool.invoke_capability()?;
        let id: ComponentId = c.scope().split('/').next()?.parse().ok()?;
        // The identifier, not the name its author chose freely.
        (self.origin_of(&id) == Origin::External).then(|| format!("the component {id}"))
    }

    /// D'où un composant externe a été installé.
    fn install_info(&self, id: &ComponentId) -> Option<Value> {
        let d = self.component_dirs.get(id)?;
        serde_json::from_str(&std::fs::read_to_string(d.join(INSTALL_MARK)).ok()?).ok()
    }

    /// Un composant, tel que la page de gestion le montre.
    pub(crate) fn component_view(&self, id: &ComponentId) -> anyhow::Result<Value> {
        let m = self
            .components
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("unknown component {id}"))?;
        let origin = self.origin_of(id);
        let enabled = self.is_enabled(id);
        let mut view = json!({
            "id": m.id,
            "name": m.name,
            "version": m.version.to_string(),
            "kind": kind_label(m.kind),
            "origin": origin,
            "enabled": enabled,
            "essential": id.as_str() == NATIVE_AGENT,
            // An agent that runs elsewhere (Settings › Connected agents).
            "connected": self.is_connected(id),
            "capabilities": m.capabilities,
            "provides": m.provides,
            "entry": m.entry,
            "installed": self.install_info(id),
        });
        let mut state = if enabled { "enabled" } else { "disabled" };
        match m.kind {
            Kind::Service => {
                let tools: Vec<Value> = self
                    .service_tools
                    .get(id)
                    .into_iter()
                    .flatten()
                    .map(|t| json!({"name": t.name(), "description": t.description()}))
                    .collect();
                view["tools"] = json!(tools);
                view["runtime"] = json!(if hubio_wasm::Runtime::is_wasm(m) {
                    "wasm"
                } else {
                    "other"
                });
            }
            Kind::Agent => {
                let active = self
                    .tasks
                    .values()
                    .filter(|t| t.agent.as_ref() == Some(id) && !t.state.is_terminal())
                    .count();
                let total = self
                    .tasks
                    .values()
                    .filter(|t| t.agent.as_ref() == Some(id))
                    .count();
                view["tasks"] = json!({"active": active, "total": total});
                view["tools"] = json!(
                    m.agent
                        .as_ref()
                        .map(|a| a.tools.clone())
                        .unwrap_or_default()
                );
            }
            Kind::App => {
                let approved =
                    self.app_granted(id).len() >= m.capabilities.len() || !self.is_user_app(id);
                view["approved"] = json!(approved);
                if enabled && !approved {
                    state = "pending";
                }
            }
        }
        if let Some((next, _)) = self.pending_update(id) {
            view["pending_update"] = json!({
                "version": next.version.to_string(),
                "added": privilege_changes(m, &next),
                "capabilities": next.capabilities,
            });
        }
        view["state"] = json!(state);
        Ok(view)
    }

    /// `components_overview` : tous les composants, et les services du
    /// système que le cœur connaît.
    pub(crate) fn components_overview(&self) -> Value {
        let components: Vec<Value> = self
            .components
            .keys()
            .filter_map(|id| self.component_view(id).ok())
            .collect();
        json!({
            "components": components,
            "system": self.system_services(),
            "install": {
                "app": self.user_apps.is_some(),
                "agent": self.user_agents.is_some(),
                "service": self.user_services.is_some(),
            },
        })
    }

    /// Les services du système vus par le cœur : il les sonde sans rien
    /// changer (ils se gèrent avec l'image, par systemd).
    fn system_services(&self) -> Value {
        let probe = |socket: &Path| match std::os::unix::net::UnixStream::connect(socket) {
            Ok(_) => "running",
            Err(_) => "unreachable",
        };
        let modeld = match &self.models.socket {
            Some(s) => json!({"state": probe(s), "detail": s.display().to_string()}),
            None => json!({"state": "not_configured", "detail": "hubiod --modeld"}),
        };
        let sandbox = match &self.sandbox_spec {
            Some(spec) => match spec.strip_prefix("sandboxd:") {
                Some(socket) => json!({"state": probe(Path::new(socket)), "detail": socket}),
                None => json!({"state": "running", "detail": format!("{spec}, in the core")}),
            },
            None => json!({"state": "not_configured", "detail": "hubiod --sandbox"}),
        };
        json!([
            {"id": "hubiod", "name": "Core", "role": "capabilities, tasks, audit, tools",
             "state": "running", "detail": format!("version {}", env!("CARGO_PKG_VERSION"))},
            {"id": "hubio-modeld", "name": "Models", "role": "agents' model calls (local or cloud)",
             "state": modeld["state"], "detail": modeld["detail"]},
            {"id": "hubio-agent-sandboxd", "name": "Sandbox", "role": "agents' isolated shell (shell_exec)",
             "state": sandbox["state"], "detail": sandbox["detail"]},
        ])
    }

    // ----- Services de l'utilisateur ------------------------------------

    /// Le dossier des services installés par l'utilisateur : créé s'il
    /// manque, ses services chargés (et compilés, pour un WASM). À appeler
    /// après les composants du système.
    pub fn load_user_services(&mut self, dir: impl AsRef<Path>) -> anyhow::Result<usize> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir)?;
        let mut n = 0;
        let mut entries: Vec<_> = std::fs::read_dir(&dir)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name.starts_with('.') || !entry.path().join("hubio.toml").is_file() {
                continue;
            }
            match self.load_service_dir(&entry.path()) {
                Ok(_) => n += 1,
                Err(e) => eprintln!("hubiod: service {name} skipped: {e:#}"),
            }
        }
        self.user_services = Some(dir);
        Ok(n)
    }

    /// Charge un service depuis son dossier (dans celui de l'utilisateur).
    fn load_service_dir(&mut self, path: &Path) -> anyhow::Result<ComponentId> {
        let m = Manifest::from_path(path.join("hubio.toml"))?;
        anyhow::ensure!(m.kind == Kind::Service, "it isn't a service");
        anyhow::ensure!(
            path.file_name().and_then(|n| n.to_str()) == Some(m.id.as_str()),
            "the folder must be named {}",
            m.id
        );
        anyhow::ensure!(
            !self.components.contains_key(&m.id),
            "the id {} already exists",
            m.id
        );
        if hubio_wasm::Runtime::is_wasm(&m) {
            self.load_wasm(path, &m)?;
        }
        self.component_dirs.insert(m.id.clone(), path.to_path_buf());
        let id = m.id.clone();
        self.register(m);
        Ok(id)
    }

    // ----- Installer, mettre à jour, supprimer ---------------------------

    /// Le dossier de l'utilisateur pour une sorte de composant.
    fn user_dir_for(&self, kind: Kind) -> anyhow::Result<PathBuf> {
        let (dir, option) = match kind {
            Kind::App => (&self.user_apps, "--user-apps"),
            Kind::Agent => (&self.user_agents, "--user-agents"),
            Kind::Service => (&self.user_services, "--user-services"),
        };
        dir.clone().ok_or_else(|| {
            anyhow::anyhow!(
                "no folder for the user's {}s (hubiod {option})",
                kind_label(kind)
            )
        })
    }

    /// Le dossier source d'une installation : sous `~`, sans lien
    /// symbolique qui en sortirait.
    fn install_source(&self, source: &str) -> anyhow::Result<PathBuf> {
        let rel = hubio_tools::HomePath::parse(source).map_err(|e| anyhow::anyhow!("{e}"))?;
        let home = self
            .home_dir
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("no home folder (hubiod --home)"))?;
        let home = home.canonicalize()?;
        let path = home
            .join(rel.relative())
            .canonicalize()
            .map_err(|e| anyhow::anyhow!("{source} : {e}"))?;
        anyhow::ensure!(
            path.starts_with(&home),
            "{source} is outside the home folder"
        );
        anyhow::ensure!(path.is_dir(), "{source} is not a folder");
        Ok(path)
    }

    pub(crate) fn install_component(&mut self, peer: &Peer, source: &str) -> anyhow::Result<Value> {
        let src = self.install_source(source)?;
        self.install_dir(peer, &src, source, None)
    }

    /// Installe le composant du dossier `src`. `source` est noté dans la
    /// marque d'installation et à l'audit. `expected` : l'identifiant, la
    /// version et la sorte qu'un registre a signés (Store), que le manifeste
    /// doit porter.
    pub(crate) fn install_dir(
        &mut self,
        peer: &Peer,
        src: &Path,
        source: &str,
        expected: Option<(&str, &str, &str, &str)>,
    ) -> anyhow::Result<Value> {
        let src = src.to_path_buf();
        let manifest = Manifest::from_path(src.join("hubio.toml"))
            .map_err(|e| anyhow::anyhow!("{source}/hubio.toml : {e}"))?;
        if let Some((id, version, kind, name)) = expected {
            anyhow::ensure!(
                manifest.id.as_str() == id
                    && manifest.version.to_string() == version
                    && kind_label(manifest.kind) == kind
                    && manifest.name == name,
                "the package holds {} {} ({}, “{}”) and not {id} {version} ({kind}, “{name}”) as signed",
                manifest.id,
                manifest.version,
                kind_label(manifest.kind),
                manifest.name
            );
        }
        let id = manifest.id.clone();
        anyhow::ensure!(
            !id.as_str().starts_with(crate::connections::ID_PREFIX),
            "{id}: identifiers in “{}” are for the agents connected from outside",
            crate::connections::ID_PREFIX
        );
        let dir = self.user_dir_for(manifest.kind)?;
        anyhow::ensure!(
            !dir.starts_with(&src),
            "{source} contains the components folder: pick the component's own folder"
        );
        // Ce qui démarre : un agent installé est déclaratif (ses
        // instructions en Markdown, lancées par hubio-agent-run), jamais un
        // exécutable ; l'entrée d'une app ou d'un agent doit exister.
        if manifest.kind == Kind::Agent {
            anyhow::ensure!(
                manifest.entry.ends_with(".md"),
                "an installed agent must be declarative (entry = \"AGENTS.md\"), not {}",
                manifest.entry
            );
        }
        // Une app Web n'a pas de fichier d'entrée : c'est son site, borné par
        // ses droits web (vérifié par le manifeste).
        anyhow::ensure!(
            manifest.web_start().is_some()
                || hubio_tools::HomePath::parse(&format!("~/{}", manifest.entry)).is_ok()
                    && src.join(&manifest.entry).is_file(),
            "{source}: the entry file {} is missing",
            manifest.entry
        );
        let previous = self.components.get(&id).cloned();
        if let Some(old) = &previous {
            match self.origin_of(&id) {
                Origin::System => {
                    anyhow::bail!("{id} is a system component: it can't be replaced")
                }
                Origin::User => {
                    anyhow::bail!("{id} was made by you: an installed component doesn't replace it")
                }
                Origin::External => {}
            }
            anyhow::ensure!(
                old.kind == manifest.kind,
                "{id} is already installed as {} (not {})",
                kind_label(old.kind),
                kind_label(manifest.kind)
            );
            anyhow::ensure!(
                manifest.version > old.version,
                "{id} is already at version {}: the update must have a higher version (not {})",
                old.version,
                manifest.version
            );
        }
        // Copier, d'un coup : dossier temporaire puis renommage.
        let target = dir.join(id.as_str());
        anyhow::ensure!(
            previous.is_some() || !target.exists(),
            "{} already exists without being loaded: remove it first",
            target.display()
        );
        let tmp = dir.join(format!(".{id}.install"));
        let _ = std::fs::remove_dir_all(&tmp);
        let mut budget = (0usize, 0u64);
        if let Err(e) = copy_tree(&src, &tmp, &mut budget) {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(e);
        }
        let mark = json!({"source": source, "version": manifest.version.to_string(),
                          "installed_ms": crate::core::now_ms(), "by": Self::actor(peer)});
        std::fs::write(tmp.join(INSTALL_MARK), serde_json::to_vec_pretty(&mark)?)?;
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                tmp.join(INSTALL_MARK),
                std::fs::Permissions::from_mode(0o640),
            )?;
        }
        // Le service : compilé avant de remplacer quoi que ce soit.
        if manifest.kind == Kind::Service && hubio_wasm::Runtime::is_wasm(&manifest) {
            if self.wasm.is_none() {
                self.wasm = Some(hubio_wasm::Runtime::new()?);
            }
            let checked = self
                .wasm
                .as_ref()
                .expect("créé")
                .load(&tmp, &manifest)
                .map_err(anyhow::Error::from)
                .and_then(|tools| self.check_tool_names(&id, &tools));
            if let Err(e) = checked {
                let _ = std::fs::remove_dir_all(&tmp);
                anyhow::bail!("{id} : {e}");
            }
        }
        // Une mise à jour d'agent ou de service qui demande plus de droits
        // attend l'accord de l'utilisateur ; l'ancienne version reste en
        // place (une app, elle, a déjà ses droits à réapprouver).
        if let Some(old) = &previous
            && manifest.kind != Kind::App
            && !privilege_changes(old, &manifest).is_empty()
        {
            let pending = dir.join(pending_name(&id));
            let _ = std::fs::remove_dir_all(&pending);
            if let Err(e) = std::fs::rename(&tmp, &pending) {
                let _ = std::fs::remove_dir_all(&tmp);
                return Err(e.into());
            }
            self.audit(
                Self::actor(peer),
                json!({"type": "component_update_pending", "component": id,
                       "version": manifest.version.to_string(), "from": source,
                       "added": privilege_changes(old, &manifest)}),
            )?;
            return self.component_view(&id);
        }
        self.apply_install(peer, &dir, &tmp, manifest, previous, source)
    }

    /// Met en place la version copiée dans `tmp` (vérifiée, compilée) :
    /// renommages, état, registre, audit.
    fn apply_install(
        &mut self,
        peer: &Peer,
        dir: &Path,
        tmp: &Path,
        manifest: Manifest,
        previous: Option<Manifest>,
        source: &str,
    ) -> anyhow::Result<Value> {
        let id = manifest.id.clone();
        let target = dir.join(id.as_str());
        // Une version en attente que celle-ci rattrape n'a plus lieu d'être ;
        // une plus récente continue d'attendre.
        let pending = dir.join(pending_name(&id));
        if pending.as_path() != tmp
            && Manifest::from_path(pending.join("hubio.toml"))
                .map_or(true, |p| p.version <= manifest.version)
        {
            let _ = std::fs::remove_dir_all(&pending);
        }
        if target.exists() {
            let old = dir.join(format!(".{id}.old"));
            let _ = std::fs::remove_dir_all(&old);
            std::fs::rename(&target, &old)?;
            if let Err(e) = std::fs::rename(tmp, &target) {
                // L'ancienne version revient.
                let _ = std::fs::rename(&old, &target);
                let _ = std::fs::remove_dir_all(tmp);
                return Err(e.into());
            }
            let _ = std::fs::remove_dir_all(&old);
        } else if let Err(e) = std::fs::rename(tmp, &target) {
            let _ = std::fs::remove_dir_all(tmp);
            return Err(e.into());
        }
        // Un agent ou un service nouveau arrive désactivé : l'utilisateur
        // voit ses droits sur la page Composants avant de l'activer (une app,
        // elle, attend l'approbation de ses droits). Une mise à jour garde
        // l'état d'avant.
        if previous.is_none() && manifest.kind != Kind::App {
            self.disabled.insert(id.clone());
            self.save_components_state()?;
        }
        // Enregistrer.
        self.service_tools.remove(&id);
        match manifest.kind {
            Kind::Service => {
                self.components.remove(&id);
                self.load_service_dir(&target)?;
                self.rebuild_registry();
            }
            Kind::App | Kind::Agent => {
                self.component_dirs.insert(id.clone(), target);
                self.register(manifest.clone());
            }
        }
        if previous.is_some() {
            self.purge_hub_grants(Self::actor(peer), &id)?;
        }
        self.audit(
            Self::actor(peer),
            json!({"type": if previous.is_some() { "component_updated" } else { "component_installed" },
                   "component": id, "kind": kind_label(manifest.kind), "version": manifest.version.to_string(),
                   "from": source, "capabilities": manifest.capabilities}),
        )?;
        self.component_view(&id)
    }

    /// La version en attente d'un composant, si une mise à jour attend
    /// l'accord de l'utilisateur : son manifeste et son dossier.
    fn pending_update(&self, id: &ComponentId) -> Option<(Manifest, PathBuf)> {
        let dir = self.pending_dir(id)?;
        Some((Manifest::from_path(dir.join("hubio.toml")).ok()?, dir))
    }

    /// Où attendrait une mise à jour de ce composant (agent ou service
    /// installé), qu'il y en ait une ou non.
    pub(crate) fn pending_dir(&self, id: &ComponentId) -> Option<PathBuf> {
        let m = self.components.get(id)?;
        if m.kind == Kind::App || self.origin_of(id) != Origin::External {
            return None;
        }
        Some(self.user_dir_for(m.kind).ok()?.join(pending_name(id)))
    }

    /// `resolve_component_update` : l'utilisateur accepte ou refuse la mise
    /// à jour en attente d'un agent ou d'un service (plus de droits). La
    /// version est celle que l'utilisateur a vue : si une autre l'a
    /// remplacée entre-temps, rien ne se fait.
    pub(crate) fn resolve_component_update(
        &mut self,
        peer: &Peer,
        id: ComponentId,
        version: String,
        approve: bool,
    ) -> anyhow::Result<Value> {
        let (manifest, pending) = self
            .pending_update(&id)
            .ok_or_else(|| anyhow::anyhow!("no update of {id} is waiting for your approval"))?;
        anyhow::ensure!(
            manifest.version.to_string() == version,
            "the pending update of {id} is now v{}: review its rights again",
            manifest.version
        );
        let previous = self.components.get(&id).cloned();
        if !approve {
            std::fs::remove_dir_all(&pending)?;
            self.audit(
                Self::actor(peer),
                json!({"type": "component_update_refused", "component": id,
                       "version": manifest.version.to_string()}),
            )?;
            return self.component_view(&id);
        }
        // Revérifier : le registre des outils a pu changer depuis.
        anyhow::ensure!(
            previous
                .as_ref()
                .is_some_and(|old| old.kind == manifest.kind && manifest.version > old.version),
            "the pending version of {id} no longer replaces the installed version"
        );
        if manifest.kind == Kind::Service && hubio_wasm::Runtime::is_wasm(&manifest) {
            if self.wasm.is_none() {
                self.wasm = Some(hubio_wasm::Runtime::new()?);
            }
            let tools = self
                .wasm
                .as_ref()
                .expect("créé")
                .load(&pending, &manifest)
                .map_err(|e| anyhow::anyhow!("{id} : {e}"))?;
            self.check_tool_names(&id, &tools)?;
        }
        let source = self
            .pending_source(&pending)
            .unwrap_or_else(|| "?".to_owned());
        let dir = self.user_dir_for(manifest.kind)?;
        self.apply_install(peer, &dir, &pending, manifest, previous, &source)
    }

    /// La source notée dans la marque d'installation d'une version en attente.
    fn pending_source(&self, pending: &Path) -> Option<String> {
        let mark: Value =
            serde_json::from_str(&std::fs::read_to_string(pending.join(INSTALL_MARK)).ok()?)
                .ok()?;
        mark["source"].as_str().map(str::to_owned)
    }

    pub(crate) fn delete_component(
        &mut self,
        peer: &Peer,
        id: ComponentId,
    ) -> anyhow::Result<Value> {
        if self.is_connected(&id) {
            return self.delete_connection(peer, &id);
        }
        let m = self
            .components
            .get(&id)
            .ok_or_else(|| anyhow::anyhow!("unknown component {id}"))?
            .clone();
        anyhow::ensure!(
            self.origin_of(&id) != Origin::System,
            "{id} is a system component: it can't be deleted (it can be disabled)"
        );
        let pending = self.pending_dir(&id);
        let out = match m.kind {
            Kind::Agent => self.delete_agent(peer, id.clone())?,
            Kind::App => self.delete_app(peer, id.clone())?,
            Kind::Service => {
                if let Some(path) = self.component_dirs.remove(&id) {
                    std::fs::remove_dir_all(&path)?;
                }
                self.components.remove(&id);
                self.service_tools.remove(&id);
                self.rebuild_registry();
                self.audit(
                    Self::actor(peer),
                    json!({"type": "service_deleted", "service": id}),
                )?;
                json!({"deleted": id})
            }
        };
        if let Some(p) = pending {
            let _ = std::fs::remove_dir_all(p);
        }
        self.forget_component_state(&id);
        Ok(out)
    }
}

/// Le dossier d'une version qui attend l'accord de l'utilisateur, à côté
/// des composants (un nom en `.` n'est jamais chargé).
fn pending_name(id: &ComponentId) -> String {
    format!(".{id}.pending")
}

/// Ce que la nouvelle version peut faire de plus que l'ancienne, à faire
/// approuver : les droits qu'aucun droit de l'ancienne ne couvre (écrits
/// tels quels), les outils nouveaux d'un service (qu'un agent qui a
/// `tool:<id>:invoke` recevrait), et pour un agent un plan moins exigé,
/// plus d'outils ou des limites plus hautes.
pub(crate) fn privilege_changes(old: &Manifest, new: &Manifest) -> Vec<String> {
    let mut out: Vec<String> = new
        .capabilities
        .iter()
        .filter(|c| !old.capabilities.iter().any(|o| o.covers(c)))
        .map(ToString::to_string)
        .collect();
    for p in &new.provides {
        if p.starts_with("tool:") && !old.provides.contains(p) {
            out.push(format!("new tool {}", &p["tool:".len()..]));
        }
    }
    if let (Some(a), Some(b)) = (&old.agent, &new.agent) {
        if a.plan != b.plan && a.plan == "always" {
            out.push(format!("plan: {} → {}", a.plan, b.plan));
        }
        if !a.tools.is_empty() && b.tools.is_empty() {
            out.push("tools: all those its rights allow".into());
        }
        for t in b
            .tools
            .iter()
            .filter(|t| !a.tools.is_empty() && !a.tools.contains(t))
        {
            out.push(format!("tool {t}"));
        }
        let (la, lb) = (&a.limits, &b.limits);
        let higher = |x: u64, y: u64| x != 0 && (y == 0 || y > x);
        if higher(la.actions.into(), lb.actions.into())
            || higher(la.turns.into(), lb.turns.into())
            || higher(la.tokens, lb.tokens)
            || higher(la.wall_ms, lb.wall_ms)
        {
            out.push("higher limits".into());
        }
    } else if old.agent.is_none() != new.agent.is_none() {
        out.push("[agent] table changed".into());
    }
    out
}

/// Copie récursive bornée : fichiers et dossiers ordinaires seulement (un
/// lien symbolique est refusé), `MAX_FILES` entrées et `MAX_BYTES` octets au
/// plus, droits 2750 / 0640.
fn copy_tree(src: &Path, dst: &Path, budget: &mut (usize, u64)) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    budget.0 += 1;
    anyhow::ensure!(budget.0 <= MAX_FILES, "more than {MAX_FILES} files");
    std::fs::create_dir_all(dst)?;
    // Droits fixés par le cœur, pas ceux de la source : le groupe hubio
    // (shell, agents) lit, seul le cœur écrit.
    std::fs::set_permissions(dst, std::fs::Permissions::from_mode(0o2750))?;
    let mut entries: Vec<_> = std::fs::read_dir(src)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let meta = std::fs::symlink_metadata(entry.path())?;
        let to = dst.join(entry.file_name());
        if meta.file_type().is_symlink() {
            anyhow::bail!("{}: symbolic links are refused", entry.path().display());
        } else if meta.is_dir() {
            copy_tree(&entry.path(), &to, budget)?;
        } else if meta.is_file() {
            budget.0 += 1;
            budget.1 += meta.len();
            anyhow::ensure!(budget.0 <= MAX_FILES, "more than {MAX_FILES} files");
            anyhow::ensure!(budget.1 <= MAX_BYTES, "more than 64 MiB");
            std::fs::copy(entry.path(), &to)?;
            std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o640))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::journal::DEFAULT_RETENTION;
    use crate::policy::Policy;

    struct Fixture {
        _dir: tempfile::TempDir,
        home: PathBuf,
        state: PathBuf,
        user: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        Fixture {
            home,
            state: dir.path().join("state"),
            user: dir.path().join("user"),
            _dir: dir,
        }
    }

    fn open(f: &Fixture) -> Core {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.load_user_services(f.user.join("services")).unwrap();
        core.load_user_apps(f.user.join("apps")).unwrap();
        core.load_user_agents(f.user.join("agents")).unwrap();
        core.set_home(&f.home).unwrap();
        core.open_state(&f.state, DEFAULT_RETENTION).unwrap();
        core
    }

    fn call(core: &mut Core, peer: &Peer, v: Value) -> Result<Value, String> {
        let r = core.handle_as(peer, serde_json::from_value(v).unwrap());
        if r.ok {
            Ok(r.result.unwrap())
        } else {
            Err(r.error.unwrap())
        }
    }

    fn ok(core: &mut Core, v: Value) -> Value {
        call(core, &Peer::User, v).unwrap()
    }

    fn err(core: &mut Core, v: Value) -> String {
        call(core, &Peer::User, v).expect_err("aurait dû échouer")
    }

    fn find<'a>(overview: &'a Value, id: &str) -> Option<&'a Value> {
        overview["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
    }

    fn tool_names(core: &mut Core) -> Vec<String> {
        ok(core, json!({"method": "tool_catalog"}))
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Écrit un composant à installer sous `~/<rel>`.
    fn source(f: &Fixture, rel: &str, toml: &str) {
        let d = f.home.join(rel);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("hubio.toml"), toml).unwrap();
        std::fs::write(d.join("AGENTS.md"), "Raconte une blague.").unwrap();
    }

    fn agent_toml(version: &str) -> String {
        format!(
            r#"
            id = "org.example.jokes"
            name = "Blagues"
            version = "{version}"
            kind = "agent"
            entry = "AGENTS.md"
            capabilities = []
            [agent]
            tools = []
            "#
        )
    }

    #[test]
    fn the_view_shows_the_three_kinds_and_the_system_services() {
        let f = fixture();
        let mut core = open(&f);
        let o = ok(&mut core, json!({"method": "components_overview"}));
        let text = find(&o, "org.hubio.text-tools").unwrap();
        assert_eq!(text["kind"], "service");
        assert_eq!(text["origin"], "system");
        assert_eq!(text["state"], "enabled");
        assert_eq!(text["runtime"], "wasm");
        assert_eq!(text["tools"].as_array().unwrap().len(), 3);
        assert_eq!(find(&o, "org.hubio.docs").unwrap()["kind"], "app");
        let hubio = find(&o, NATIVE_AGENT).unwrap();
        assert_eq!(hubio["kind"], "agent");
        assert_eq!(hubio["essential"], true);
        let system: Vec<_> = o["system"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap())
            .collect();
        assert_eq!(system, ["hubiod", "hubio-modeld", "hubio-agent-sandboxd"]);
        assert_eq!(o["system"][1]["state"], "not_configured");
        assert_eq!(o["install"]["service"], true);
    }

    #[test]
    fn disabling_a_service_removes_its_tools_and_survives_a_restart() {
        let f = fixture();
        let mut core = open(&f);
        assert!(tool_names(&mut core).contains(&"text_stats".to_owned()));
        let v = ok(
            &mut core,
            json!({"method": "set_component_enabled", "params": {"id": "org.hubio.text-tools", "enabled": false}}),
        );
        assert_eq!(v["state"], "disabled");
        assert!(!tool_names(&mut core).contains(&"text_stats".to_owned()));
        let listed = ok(&mut core, json!({"method": "list_components"}));
        assert!(
            !listed
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["id"] == "org.hubio.text-tools")
        );
        // Toujours visible sur la page de gestion, pour le réactiver.
        let o = ok(&mut core, json!({"method": "components_overview"}));
        assert_eq!(find(&o, "org.hubio.text-tools").unwrap()["enabled"], false);

        drop(core);
        let mut core = open(&f);
        assert!(!tool_names(&mut core).contains(&"text_stats".to_owned()));
        ok(
            &mut core,
            json!({"method": "set_component_enabled", "params": {"id": "org.hubio.text-tools", "enabled": true}}),
        );
        assert!(tool_names(&mut core).contains(&"text_stats".to_owned()));
    }

    #[test]
    fn a_disabled_agent_gets_no_more_tasks_and_hubio_stays() {
        let f = fixture();
        let mut core = open(&f);
        ok(
            &mut core,
            json!({"method": "set_component_enabled", "params": {"id": "org.hubio.file-sorter", "enabled": false}}),
        );
        let e = err(
            &mut core,
            json!({"method": "create_task", "params": {"description": "Ranger", "budget": 5, "agent": "org.hubio.file-sorter"}}),
        );
        assert!(e.contains("disabled"), "{e}");
        let e = err(
            &mut core,
            json!({"method": "set_component_enabled", "params": {"id": NATIVE_AGENT, "enabled": false}}),
        );
        assert!(e.contains("can't be disabled"), "{e}");
    }

    #[test]
    fn install_update_and_remove_an_agent() {
        let f = fixture();
        let mut core = open(&f);
        source(&f, "Téléchargements/jokes", &agent_toml("0.1.0"));
        let v = ok(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/Téléchargements/jokes"}}),
        );
        assert_eq!(v["origin"], "external");
        assert_eq!(v["installed"]["version"], "0.1.0");
        // Nouveau : désactivé, l'utilisateur voit ses droits puis l'active.
        assert_eq!(v["state"], "disabled");
        ok(
            &mut core,
            json!({"method": "set_component_enabled", "params": {"id": "org.example.jokes", "enabled": true}}),
        );
        assert!(f.user.join("agents/org.example.jokes/AGENTS.md").is_file());

        // Un agent installé ne s'édite pas sur place.
        let e = err(
            &mut core,
            json!({"method": "update_agent", "params": {"id": "org.example.jokes", "agent": {"name": "X", "instructions": "y", "tools": [], "capabilities": []}}}),
        );
        assert!(e.contains("another source"), "{e}");

        // Même version : refusée ; plus grande : mise à jour.
        let e = err(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/Téléchargements/jokes"}}),
        );
        assert!(e.contains("higher version"), "{e}");
        source(&f, "Téléchargements/jokes", &agent_toml("0.2.0"));
        let v = ok(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/Téléchargements/jokes"}}),
        );
        assert_eq!(v["version"], "0.2.0");
        assert_eq!(v["state"], "enabled", "une mise à jour garde l'état");

        // Retrouvé après un redémarrage, toujours externe.
        drop(core);
        let mut core = open(&f);
        let o = ok(&mut core, json!({"method": "components_overview"}));
        assert_eq!(find(&o, "org.example.jokes").unwrap()["origin"], "external");

        ok(
            &mut core,
            json!({"method": "delete_component", "params": {"id": "org.example.jokes"}}),
        );
        assert!(!f.user.join("agents/org.example.jokes").exists());
    }

    /// Une mise à jour qui demande plus de droits attend l'accord ; la
    /// version en place reste, même après un redémarrage.
    #[test]
    fn an_update_that_asks_for_more_waits_for_approval() {
        let f = fixture();
        let mut core = open(&f);
        let with_caps = |version: &str, caps: &str| {
            agent_toml(version).replace("capabilities = []", &format!("capabilities = [{caps}]"))
        };
        source(&f, "jokes", &with_caps("0.1.0", r#""fs:~/Documents:read""#));
        ok(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/jokes"}}),
        );
        ok(
            &mut core,
            json!({"method": "set_component_enabled", "params": {"id": "org.example.jokes", "enabled": true}}),
        );

        // Un droit couvert par l'ancien : la mise à jour passe.
        source(
            &f,
            "jokes",
            &with_caps("0.2.0", r#""fs:~/Documents/Docs:read""#),
        );
        let v = ok(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/jokes"}}),
        );
        assert_eq!(v["version"], "0.2.0");
        assert!(v.get("pending_update").is_none(), "{v}");

        // Un droit nouveau : la 0.2.0 reste, la 0.3.0 attend.
        source(
            &f,
            "jokes",
            &with_caps(
                "0.3.0",
                r#""fs:~/Documents/Docs:read", "fs:~/Documents/Docs:write""#,
            ),
        );
        let v = ok(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/jokes"}}),
        );
        assert_eq!(v["version"], "0.2.0");
        assert_eq!(v["state"], "enabled");
        assert_eq!(v["pending_update"]["version"], "0.3.0");
        assert_eq!(
            v["pending_update"]["added"],
            json!(["fs:~/Documents/Docs:write"])
        );
        drop(core);
        let mut core = open(&f);
        let o = ok(&mut core, json!({"method": "components_overview"}));
        let j = find(&o, "org.example.jokes").unwrap();
        assert_eq!(j["version"], "0.2.0");
        assert_eq!(j["pending_update"]["version"], "0.3.0");

        // Refusée : rien ne change, plus rien n'attend.
        let v = ok(
            &mut core,
            json!({"method": "resolve_component_update", "params": {"id": "org.example.jokes", "version": "0.3.0", "approve": false}}),
        );
        assert_eq!(v["version"], "0.2.0");
        assert!(v.get("pending_update").is_none(), "{v}");
        let e = err(
            &mut core,
            json!({"method": "resolve_component_update", "params": {"id": "org.example.jokes", "version": "0.3.0", "approve": true}}),
        );
        assert!(e.contains("no update"), "{e}");

        // Proposée de nouveau, puis acceptée : la 0.3.0 est en place.
        ok(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/jokes"}}),
        );
        // Une carte périmée (autre version) n'approuve rien.
        let e = err(
            &mut core,
            json!({"method": "resolve_component_update", "params": {"id": "org.example.jokes", "version": "0.2.9", "approve": true}}),
        );
        assert!(e.contains("v0.3.0"), "{e}");
        let v = ok(
            &mut core,
            json!({"method": "resolve_component_update", "params": {"id": "org.example.jokes", "version": "0.3.0", "approve": true}}),
        );
        assert_eq!(v["version"], "0.3.0");
        assert_eq!(v["state"], "enabled");
        assert!(v.get("pending_update").is_none(), "{v}");
        assert!(!f.user.join("agents/.org.example.jokes.pending").exists());
        assert_eq!(v["installed"]["source"], "~/jokes");

        // Mêmes droits, mais un plan qui n'est plus exigé : à approuver aussi.
        let caps = r#""fs:~/Documents/Docs:read", "fs:~/Documents/Docs:write""#;
        let old = with_caps("0.3.0", caps).replace("tools = []", "tools = []\nplan = \"always\"");
        let new = with_caps("0.4.0", caps).replace("tools = []", "tools = []\nplan = \"never\"");
        let (old, new) = (
            Manifest::from_toml(&old).unwrap(),
            Manifest::from_toml(&new).unwrap(),
        );
        assert_eq!(privilege_changes(&old, &new), ["plan: always → never"]);

        // Supprimé : la mise à jour en attente part avec lui.
        source(&f, "jokes", &with_caps("0.5.0", r#""fs:~/Downloads:read""#));
        let v = ok(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/jokes"}}),
        );
        assert_eq!(v["pending_update"]["version"], "0.5.0");
        ok(
            &mut core,
            json!({"method": "delete_component", "params": {"id": "org.example.jokes"}}),
        );
        assert!(!f.user.join("agents/.org.example.jokes.pending").exists());
    }

    #[test]
    fn a_system_component_cannot_be_replaced_or_removed() {
        let f = fixture();
        let mut core = open(&f);
        source(
            &f,
            "faux",
            &agent_toml("9.0.0").replace("org.example.jokes", "org.hubio.file-sorter"),
        );
        let e = err(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/faux"}}),
        );
        assert!(e.contains("system"), "{e}");
        let e = err(
            &mut core,
            json!({"method": "delete_component", "params": {"id": "org.hubio.text-tools"}}),
        );
        assert!(e.contains("system"), "{e}");
        // Un agent installé est déclaratif, jamais un exécutable.
        source(
            &f,
            "bin",
            &agent_toml("1.0.0").replace("AGENTS.md", "run.sh"),
        );
        std::fs::write(f.home.join("bin/run.sh"), "#!/bin/sh").unwrap();
        let e = err(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/bin"}}),
        );
        assert!(e.contains("declarative"), "{e}");
        // Hors du dossier personnel : refusé.
        let e = err(
            &mut core,
            json!({"method": "install_component", "params": {"source": "/etc"}}),
        );
        assert!(!e.is_empty());
    }

    #[test]
    fn an_installed_app_waits_for_approval() {
        let f = fixture();
        let mut core = open(&f);
        let d = f.home.join("apps/compteur");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("hubio.toml"),
            r#"
            id = "org.example.counter"
            name = "Compteur"
            version = "1.0.0"
            kind = "app"
            entry = "index.html"
            capabilities = ["fs:~/Documents:read"]
            "#,
        )
        .unwrap();
        std::fs::write(d.join("index.html"), "<p>0</p>").unwrap();
        let v = ok(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/apps/compteur"}}),
        );
        assert_eq!(v["origin"], "external");
        assert_eq!(v["state"], "pending");
        assert_eq!(v["approved"], false);
    }

    #[test]
    fn a_web_app_installs_without_an_entry_file() {
        let f = fixture();
        let mut core = open(&f);
        let d = f.home.join("apps/video");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("hubio.toml"),
            r#"
            id = "com.example.video"
            name = "Vidéo"
            version = "1.0.0"
            kind = "app"
            entry = "https://www.example.com/"
            capabilities = ["web:example.com:browse"]
            "#,
        )
        .unwrap();
        std::fs::write(d.join("icon.svg"), "<svg/>").unwrap();
        let v = ok(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/apps/video"}}),
        );
        assert_eq!(v["origin"], "external");
        assert_eq!(v["approved"], false);
        let apps = ok(&mut core, json!({"method": "list_apps"}));
        let app_of = |apps: &Value| {
            apps.as_array()
                .unwrap()
                .iter()
                .find(|a| a["id"] == "com.example.video")
                .cloned()
                .unwrap()
        };
        let app = app_of(&apps);
        assert_eq!(app["web"], "https://www.example.com/");
        assert_eq!(app["icon"], "hubio://app/com.example.video/icon.svg");
        assert_eq!(app["rights"][0]["granted"], false);
        assert!(
            app["rights"][0]["label"]
                .as_str()
                .unwrap()
                .contains("example.com")
        );
        ok(
            &mut core,
            json!({"method": "approve_app", "params": {"id": "com.example.video"}}),
        );
        let apps = ok(&mut core, json!({"method": "list_apps"}));
        assert_eq!(app_of(&apps)["approved"], true);
    }

    #[test]
    fn an_installed_service_brings_its_tools_without_conflict() {
        let f = fixture();
        let mut core = open(&f);
        let src =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components/org.hubio.text-tools");
        let toml = std::fs::read_to_string(src.join("hubio.toml")).unwrap();
        let d = f.home.join("svc");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::copy(src.join("text_tools.wasm"), d.join("text_tools.wasm")).unwrap();
        // Même noms d'outils qu'un service du système : refusé, rien ne reste.
        std::fs::write(
            d.join("hubio.toml"),
            toml.replace("org.hubio.text-tools", "org.example.text"),
        )
        .unwrap();
        let e = err(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/svc"}}),
        );
        assert!(e.contains("already exists"), "{e}");
        assert!(!f.user.join("services/org.example.text").exists());
        let o = ok(&mut core, json!({"method": "components_overview"}));
        assert!(find(&o, "org.example.text").is_none());

        // Le service du système désactivé ne libère pas ses noms.
        ok(
            &mut core,
            json!({"method": "set_component_enabled", "params": {"id": "org.hubio.text-tools", "enabled": false}}),
        );
        let e = err(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/svc"}}),
        );
        assert!(e.contains("already exists"), "{e}");
    }

    /// Un agent qui détient `component:*:disable` passe par l'outil, avec
    /// l'accord de l'utilisateur (politique « demander »).
    #[test]
    fn an_agent_disables_a_component_with_user_approval() {
        let f = fixture();
        let mut core = open(&f);
        core.register(
            Manifest::from_toml(
                r#"
                id = "org.example.admin"
                name = "Admin"
                version = "0.1.0"
                kind = "agent"
                entry = "AGENTS.md"
                capabilities = ["tool:*:invoke", "component:*:disable"]
                [agent]
                tools = ["component_disable"]
                "#,
            )
            .unwrap(),
        );
        let admin = Peer::Agent("org.example.admin".parse().unwrap());
        let task = ok(
            &mut core,
            json!({"method": "create_task", "params": {"description": "Couper", "budget": 5, "agent": "org.example.admin"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let step = |core: &mut Core| {
            call(
                core,
                &admin,
                json!({"method": "call_tool", "params": {"task": task, "op": "1", "name": "component_disable",
                       "arguments": {"component": "org.hubio.text-tools"}, "reason": "demandé"}}),
            )
            .unwrap()
        };
        let pending = step(&mut core);
        assert_eq!(pending["status"], "pending");
        assert!(core.is_enabled(&"org.hubio.text-tools".parse().unwrap()));
        ok(
            &mut core,
            json!({"method": "resolve", "params": {"request": pending["request"], "approve": true}}),
        );
        let done = step(&mut core);
        assert_eq!(done["status"], "done", "{done}");
        assert!(!core.is_enabled(&"org.hubio.text-tools".parse().unwrap()));

        // Désactivé en pleine tâche : plus aucun outil.
        ok(
            &mut core,
            json!({"method": "set_component_enabled", "params": {"id": "org.example.admin", "enabled": false}}),
        );
        let e = call(
            &mut core,
            &admin,
            json!({"method": "call_tool", "params": {"task": task, "op": "2", "name": "component_disable",
                   "arguments": {"component": "org.hubio.docs"}, "reason": "x"}}),
        )
        .expect_err("désactivé");
        assert!(e.contains("disabled"), "{e}");
    }

    #[test]
    fn unreadable_state_turns_off_what_the_system_did_not_bring() {
        let f = fixture();
        let mut core = open(&f);
        source(&f, "jokes", &agent_toml("1.0.0"));
        ok(
            &mut core,
            json!({"method": "install_component", "params": {"source": "~/jokes"}}),
        );
        drop(core);
        std::fs::write(f.state.join(STATE_FILE), b"{\"disab\xff").unwrap();
        for _ in 0..2 {
            let core = open(&f);
            assert!(!core.is_enabled(&"org.example.jokes".parse().unwrap()));
            assert!(core.is_enabled(&"org.hubio.text-tools".parse().unwrap()));
        }
    }

    /// What a component from elsewhere answers is not the user's.
    #[test]
    fn tools_from_elsewhere_are_known_as_such() {
        let src =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components/org.hubio.text-tools");
        let toml = std::fs::read_to_string(src.join("hubio.toml")).unwrap();
        let f = fixture();
        let d = f.user.join("services/org.example.text");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::copy(src.join("text_tools.wasm"), d.join("text_tools.wasm")).unwrap();
        std::fs::write(
            d.join("hubio.toml"),
            toml.replace("org.hubio.text-tools", "org.example.text"),
        )
        .unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_user_services(f.user.join("services")).unwrap();
        let of = |core: &Core| {
            let tool = core.broker.registry.get("text_stats").unwrap().clone();
            core.external_component_of(tool.as_ref())
        };
        assert_eq!(of(&core), None);
        std::fs::write(d.join(INSTALL_MARK), "{}").unwrap();
        assert!(of(&core).unwrap().starts_with("the component "));

        // The task that used it becomes untrusted.
        let agents = f.user.join("agents");
        let dir = agents.join("org.example.jokes");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("AGENTS.md"), "Count words.").unwrap();
        std::fs::write(
            dir.join("hubio.toml"),
            r#"
                id = "org.example.jokes"
                name = "Counter"
                version = "0.1.0"
                kind = "agent"
                entry = "AGENTS.md"
                capabilities = ["fs:~/Documents:read", "tool:org.example.text/text_stats:invoke", "model:local:invoke"]

                [agent]
                tools = ["text_stats"]
            "#,
        )
        .unwrap();
        core.load_user_agents(&agents).unwrap();
        std::fs::create_dir_all(f.home.join("Documents")).unwrap();
        std::fs::write(f.home.join("Documents/a.md"), "two words").unwrap();
        core.set_home(&f.home).unwrap();
        core.policy.safety.profile = crate::safety::Profile::Open;
        let task = ok(
            &mut core,
            json!({"method": "create_task", "params": {"description": "x", "budget": 5, "agent": "org.example.jokes"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let r = call(
            &mut core,
            &Peer::Agent("org.example.jokes".parse().unwrap()),
            json!({"method": "call_tool", "params": {"task": task, "op": "1", "name": "text_stats",
                "arguments": {"path": "~/Documents/a.md"}, "reason": "x"}}),
        )
        .unwrap();
        assert_eq!(r["status"], "done", "{r}");
        assert!(core.task(task).unwrap().labels.untrusted, "{r}");
    }
}
