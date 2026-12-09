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
use hubio_tools::{Registry, Tool, ToolContext, ToolEffect, ToolError, ToolInfo, ToolRun};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::budget;
use crate::core::{Core, PendingRequest, Step, budget_reason};
use crate::journal::{TaskEvent, blob_ref};
use crate::policy::Decision;
use crate::protocol::{Labels, RequestId, RequestState, Response, TaskId, ToolOutput, ToolState};

/// État du courtier, à côté de celui du cœur.
pub struct Broker {
    pub(crate) registry: Arc<Registry>,
    ctx: Option<Arc<ToolContext>>,
    /// Les opérations connues, par tâche et clé d'idempotence.
    ops: BTreeMap<(TaskId, String), Op>,
    /// Les opérations en cours d'exécution (hors verrou).
    in_flight: BTreeSet<(TaskId, String)>,
}

impl Default for Broker {
    fn default() -> Self {
        Self {
            registry: Arc::new(Registry::standard()),
            ctx: None,
            ops: BTreeMap::new(),
            in_flight: BTreeSet::new(),
        }
    }
}

struct Op {
    tool: String,
    arguments: Value,
    request: RequestId,
    started: bool,
    output: Option<ToolOutput>,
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
        TicketOutcome::Ran(self.tool.run(&self.ctx, &self.arguments))
    }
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

fn denied(reason: String) -> anyhow::Result<Step> {
    reply(ToolState::Denied { request: 0, reason })
}

impl Core {
    /// Fixe la racine des données de l'utilisateur, où les outils agissent
    /// (`~` dans les chemins).
    pub fn set_home(&mut self, dir: impl AsRef<Path>) -> anyhow::Result<()> {
        let dir = dir.as_ref();
        let ctx = ToolContext::open(dir)
            .map_err(|e| anyhow::anyhow!("racine des données {} : {e}", dir.display()))?;
        self.broker.ctx = Some(Arc::new(ctx));
        Ok(())
    }

    /// Les outils qui ont un sens pour ce composant : toutes les actions
    /// dont l'outil peut avoir besoin sont déclarées dans le manifeste, et,
    /// pour un agent déclaratif, l'outil est dans `[agent] tools` (si la
    /// liste n'est pas vide). La liste ne donne aucun droit.
    fn visible_tools(&self, manifest: &Manifest) -> Vec<String> {
        let wanted = manifest
            .agent
            .as_ref()
            .map(|a| a.tools.clone())
            .unwrap_or_default();
        self.broker
            .registry
            .names()
            .filter(|name| wanted.is_empty() || wanted.iter().any(|w| w == name))
            .filter(|name| {
                let tool = self.broker.registry.get(name).expect("outil du registre");
                let (kind, actions) = tool.needs();
                actions.iter().all(|action| {
                    manifest
                        .capabilities
                        .iter()
                        .any(|c| c.kind() == kind && (c.action() == *action || c.action() == "*"))
                })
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
            "la tâche {task} n'est pas confiée à {component}"
        );
        if let Some(tools) = &t.tools {
            return Ok(tools.clone());
        }
        let manifest = self
            .components
            .get(component)
            .ok_or_else(|| anyhow::anyhow!("composant {component} inconnu"))?;
        let tools = self.visible_tools(manifest);
        self.emit(task, "loop_started", json!({"tools": tools}))?;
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

    pub(crate) fn call_tool(
        &mut self,
        component: &ComponentId,
        task: TaskId,
        op: String,
        name: String,
        arguments: Value,
        reason: String,
    ) -> anyhow::Result<Step> {
        anyhow::ensure!(!op.is_empty() && op.len() <= 200, "op vide ou trop long");
        let tools = self.task_tools(component, task)?;
        let key = (task, op.clone());

        // Une opération déjà vue : jamais refaite.
        if let Some(rec) = self.broker.ops.get(&key) {
            if rec.tool != name || rec.arguments != arguments {
                return reply(ToolState::Invalid {
                    message: format!("op « {op} » déjà utilisé pour un autre appel"),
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
                .ok_or_else(|| anyhow::anyhow!("demande {request} inconnue"))?;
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
                        "op « {op} » en cours d'exécution"
                    );
                    if self.task(task)?.state.is_terminal() {
                        return denied("tâche arrêtée".into());
                    }
                    self.start(task, op, request, &name, arguments, started)
                }
            };
        }

        // Refus temporaires : rien n'est enregistré, le même op pourra
        // être rejoué quand la tâche repartira.
        let t = self.task(task)?;
        if t.state.is_terminal() {
            return denied("tâche arrêtée".into());
        }
        if t.paused {
            return denied("tâche en pause".into());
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
            "le cœur n'a pas de racine des données (hubiod --home)"
        );

        // Contrôles qui font foi : outil connu et disponible, arguments.
        if let Err(message) = self.broker.registry.validate(&name, &arguments) {
            return reply(ToolState::Invalid { message });
        }
        if !tools.contains(&name) {
            return reply(ToolState::Invalid {
                message: format!(
                    "outil non disponible pour cette tâche : {name} ; outils disponibles : {}",
                    tools.join(", ")
                ),
            });
        }
        let tool = self.broker.registry.get(&name).expect("validé");
        let required = match tool.required(&arguments) {
            Ok(required) if !required.is_empty() => required,
            Ok(_) => anyhow::bail!("l'outil {name} n'exige aucune capability"),
            Err(e) => {
                return reply(ToolState::Invalid {
                    message: e.to_string(),
                });
            }
        };

        // Chaque capability est évaluée ; la plus stricte décide.
        let manifest = self.components.get(component).expect("vérifié");
        let verdicts: Vec<_> = required
            .iter()
            .map(|c| (c, Self::evaluate(&self.policy, manifest, t, c)))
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
            .expect("au moins une capability");

        let request = self.next_request;
        let why = format!("{} ({deciding})", verdict.reason);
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
        };
        self.emit(task, "tool_called", serde_json::to_value(called)?)?;
        self.audit(
            component.as_str(),
            json!({"type": "tool_called", "request": request, "task": task, "tool": name, "capabilities": required, "reason": reason}),
        )?;
        self.audit(
            "core",
            json!({"type": "decision", "request": request, "decision": verdict.decision, "why": why}),
        )?;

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
        let ctx = self.broker.ctx.clone().ok_or_else(|| {
            anyhow::anyhow!("le cœur n'a pas de racine des données (hubiod --home)")
        })?;
        let tool = self
            .broker
            .registry
            .get(name)
            .ok_or_else(|| anyhow::anyhow!("outil inconnu : {name}"))?;
        if !resumed {
            self.emit(task, "tool_started", json!({"op": op}))?;
        }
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
        self.broker
            .in_flight
            .remove(&(ticket.task, ticket.op.clone()));
        match self.record_result(&ticket, outcome) {
            Ok(state) => Response::ok(state),
            Err(e) => Response::err(e),
        }
    }

    fn record_result(
        &mut self,
        ticket: &ToolTicket,
        outcome: TicketOutcome,
    ) -> anyhow::Result<ToolState> {
        let (content, is_error, labels, undo, indeterminate) = match outcome {
            TicketOutcome::Ran(Ok(run)) => (run.output, false, run.labels, run.undo, false),
            TicketOutcome::Ran(Err(e)) => (e.to_string(), true, Labels::default(), None, false),
            TicketOutcome::Indeterminate => (
                "résultat inconnu : le cœur s'est arrêté pendant cette action ; vérifier l'état avant de recommencer".to_owned(),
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
        let (touched, source) = self.labels.of_call(&capabilities);
        let labels = labels.union(touched);
        let (content, truncated) = hubio_tools::truncate(content);
        let blob = self.journal.put_blob(&content)?;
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
        self.emit(
            ticket.task,
            "tool_returned",
            serde_json::to_value(returned)?,
        )?;
        let actor = self
            .requests
            .get(&ticket.request)
            .map(|(p, _)| p.component.to_string())
            .unwrap_or_default();
        self.audit(
            &actor,
            json!({"type": "tool_returned", "request": ticket.request, "task": ticket.task, "tool": ticket.tool.name(), "is_error": is_error, "undo": undo}),
        )?;
        let output = ToolOutput {
            content,
            is_error,
            truncated,
            labels,
        };
        Ok(if indeterminate {
            ToolState::Indeterminate {
                message: output.content,
            }
        } else {
            ToolState::Done { output }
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
                if let Some(rec) = self.broker.ops.get_mut(&(id, r.op)) {
                    rec.output = Some(ToolOutput {
                        content,
                        is_error: r.is_error,
                        truncated: r.truncated,
                        labels: r.labels,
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
                if let Some(undo) = &r.undo {
                    self.labels.stamp(undo.created(), stamp);
                }
            }
            _ => {}
        }
        Ok(())
    }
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

    fn move_a() -> Value {
        json!({"from": "~/Downloads/a.pdf", "to_dir": "~/Documents/PDF"})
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
                .contains("contenu non fiable : ~/Downloads"),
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
}
