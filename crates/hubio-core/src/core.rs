//! État du cœur et traitement des requêtes, sans aucune entrée-sortie réseau
//! (le transport est dans [`crate::server`]).
//!
//! Le traitement d'une requête se fait en trois temps, pour que le verrou du
//! cœur ne soit jamais tenu pendant une entrée-sortie longue (outil, appel de
//! modèle, attente) :
//! 1. [`Core::begin`], sous verrou : décider, réserver, journaliser ;
//! 2. hors verrou, le serveur exécute ce que [`Step`] lui demande ;
//! 3. sous verrou, `Core::finish_*` conclut (résultat, règlement, journal).
//!
//! Aujourd'hui toutes les requêtes se règlent au premier temps
//! ([`Step::Reply`]). Les variantes `RunTool`, `RunModel` et `Wait` arrivent
//! avec le courtier, `hubio-modeld` et les tâches durables
//! (voir `docs/architecture-harness.md`, section 2.5).
//!
//! L'appelant est un [`Peer`], établi par le serveur à partir de la socket
//! (voir [`crate::identity`]). Une méthode de l'utilisateur appelée par un
//! agent est refusée, et inversement ; un agent qui se dit un autre
//! composant est refusé. En mode développement ([`Peer::Declared`]), le
//! cœur croit le champ `component` des requêtes.

use std::collections::BTreeMap;
use std::path::Path;

use hubio_manifest::{Capability, ComponentId, Manifest};
use serde::Serialize;
use serde_json::json;

use crate::audit::AuditLog;
use crate::identity::Peer;
use crate::policy::{Decision, Policy};
use crate::protocol::{Audience, Outcome, Request, RequestId, RequestState, Response, TaskId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskState {
    Running,
    Cancelled,
    Done,
}

#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: TaskId,
    pub description: String,
    pub budget: u32,
    pub used: u32,
    pub state: TaskState,
    /// L'agent à qui la tâche est confiée, s'il y en a un.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<ComponentId>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingRequest {
    pub request: RequestId,
    pub task: TaskId,
    pub component: ComponentId,
    pub capability: Capability,
    pub reason: String,
}

/// Ce que le serveur doit faire après [`Core::begin`].
#[derive(Debug)]
pub enum Step {
    /// La requête est réglée : renvoyer cette réponse.
    Reply(Response),
}

pub struct Core {
    components: BTreeMap<ComponentId, Manifest>,
    policy: Policy,
    audit: AuditLog,
    tasks: BTreeMap<TaskId, Task>,
    requests: BTreeMap<RequestId, (PendingRequest, RequestState)>,
    next_task: TaskId,
    next_request: RequestId,
}

impl Core {
    pub fn new(policy: Policy, audit: AuditLog) -> Self {
        Self {
            components: BTreeMap::new(),
            policy,
            audit,
            tasks: BTreeMap::new(),
            requests: BTreeMap::new(),
            next_task: 1,
            next_request: 1,
        }
    }

    pub fn register(&mut self, manifest: Manifest) {
        self.components.insert(manifest.id.clone(), manifest);
    }

    /// Charge tous les `<id>/hubio.toml` directement sous `dir`. Le dossier
    /// d'un composant porte son identifiant.
    pub fn load_components(&mut self, dir: impl AsRef<Path>) -> anyhow::Result<usize> {
        let mut n = 0;
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path().join("hubio.toml");
            if path.is_file() {
                let manifest = Manifest::from_path(&path)?;
                anyhow::ensure!(
                    entry.file_name().to_str() == Some(manifest.id.as_str()),
                    "{} : le dossier doit s'appeler comme l'id ({})",
                    path.display(),
                    manifest.id
                );
                self.register(manifest);
                n += 1;
            }
        }
        Ok(n)
    }

    /// Premier temps du traitement, sous verrou. Ne fait aucune entrée-sortie
    /// longue : ce qui en demande est rendu au serveur sous forme de [`Step`].
    pub fn begin(&mut self, peer: &Peer, request: Request) -> Step {
        Step::Reply(match self.dispatch(peer, request) {
            Ok(r) => r,
            Err(e) => Response::err(e),
        })
    }

    /// Traite une requête de bout en bout, sans relâcher `&mut self`, en
    /// mode développement ([`Peer::Declared`]). Pour les tests et le cœur
    /// embarqué du shell (`--embedded-core`). Les erreurs deviennent des
    /// réponses `ok: false`.
    pub fn handle(&mut self, request: Request) -> Response {
        self.handle_as(&Peer::Declared, request)
    }

    /// Comme [`Core::handle`], pour un appelant donné.
    pub fn handle_as(&mut self, peer: &Peer, request: Request) -> Response {
        match self.begin(peer, request) {
            Step::Reply(r) => r,
        }
    }

    /// Vérifie que l'appelant a le droit d'appeler cette méthode.
    fn check_audience(peer: &Peer, request: &Request) -> anyhow::Result<()> {
        let method = request.method();
        match (request.audience(), peer) {
            (_, Peer::Declared) | (Audience::Any, _) => Ok(()),
            (Audience::User, Peer::User) | (Audience::Agent, Peer::Agent(_)) => Ok(()),
            (Audience::User, Peer::Agent(id)) => anyhow::bail!(
                "identité : « {method} » est réservée à l'utilisateur, l'appelant est l'agent {id}"
            ),
            (Audience::Agent, Peer::User) => anyhow::bail!(
                "identité : « {method} » est réservée aux agents, l'appelant est l'utilisateur"
            ),
        }
    }

    /// Le composant au nom duquel un agent agit. Hors mode développement, il
    /// vient de la socket ; un `component` déclaré différent est refusé.
    fn caller(peer: &Peer, declared: Option<ComponentId>) -> anyhow::Result<ComponentId> {
        match (peer, declared) {
            (Peer::Agent(id), None) => Ok(id.clone()),
            (Peer::Agent(id), Some(declared)) => {
                anyhow::ensure!(
                    &declared == id,
                    "identité : la requête se dit {declared}, l'appelant est {id}"
                );
                Ok(declared)
            }
            (Peer::Declared, Some(declared)) => Ok(declared),
            (Peer::Declared, None) => {
                anyhow::bail!("mode déclaré : le champ « component » est requis")
            }
            (Peer::User, _) => anyhow::bail!("identité : l'utilisateur n'est pas un composant"),
        }
    }

    /// Nom de l'acteur dans l'audit.
    fn actor(peer: &Peer) -> &str {
        match peer {
            Peer::Agent(id) => id.as_str(),
            Peer::User | Peer::Declared => "user",
        }
    }

    fn audit(&mut self, actor: &str, event: serde_json::Value) -> anyhow::Result<()> {
        self.audit.record(actor, event)?;
        Ok(())
    }

    fn dispatch(&mut self, peer: &Peer, request: Request) -> anyhow::Result<Response> {
        Self::check_audience(peer, &request)?;
        Ok(match request {
            Request::Ping => {
                Response::ok(json!({"pong": true, "version": env!("CARGO_PKG_VERSION")}))
            }
            Request::Whoami => Response::ok(peer),
            Request::ListComponents => Response::ok(self.components.values().collect::<Vec<_>>()),
            Request::CreateTask {
                description,
                budget,
                agent,
            } => {
                anyhow::ensure!(
                    !description.trim().is_empty(),
                    "la tâche n'a pas de description"
                );
                if let Some(agent) = &agent {
                    let manifest = self
                        .components
                        .get(agent)
                        .ok_or_else(|| anyhow::anyhow!("composant {agent} inconnu"))?;
                    anyhow::ensure!(
                        manifest.kind == hubio_manifest::Kind::Agent,
                        "{agent} n'est pas un agent"
                    );
                }
                let id = self.next_task;
                self.next_task += 1;
                let task = Task {
                    id,
                    description,
                    budget,
                    used: 0,
                    state: TaskState::Running,
                    agent,
                };
                self.audit(Self::actor(peer), json!({"type": "task_created", "task": id, "description": task.description, "budget": budget, "agent": task.agent}))?;
                self.tasks.insert(id, task.clone());
                Response::ok(task)
            }
            Request::CancelTask { task } => {
                let t = self
                    .tasks
                    .get_mut(&task)
                    .ok_or_else(|| anyhow::anyhow!("tâche {task} inconnue"))?;
                t.state = TaskState::Cancelled;
                let t = t.clone();
                for (pending, state) in self.requests.values_mut() {
                    if pending.task == task && matches!(state, RequestState::Pending { .. }) {
                        *state = RequestState::Denied {
                            request: pending.request,
                            reason: "tâche arrêtée".into(),
                        };
                    }
                }
                self.audit(
                    Self::actor(peer),
                    json!({"type": "task_cancelled", "task": task}),
                )?;
                Response::ok(t)
            }
            Request::CompleteTask {
                component,
                task,
                summary,
            } => {
                let component = Self::caller(peer, component)?;
                let t = self
                    .tasks
                    .get_mut(&task)
                    .ok_or_else(|| anyhow::anyhow!("tâche {task} inconnue"))?;
                anyhow::ensure!(
                    t.agent.as_ref() == Some(&component),
                    "la tâche {task} n'est pas confiée à {component}"
                );
                anyhow::ensure!(
                    t.state == TaskState::Running,
                    "la tâche {task} n'est plus en cours"
                );
                t.state = TaskState::Done;
                let t = t.clone();
                self.audit(
                    component.as_str(),
                    json!({"type": "task_completed", "task": task, "summary": summary}),
                )?;
                Response::ok(t)
            }
            Request::ListTasks => Response::ok(self.tasks.values().collect::<Vec<_>>()),
            Request::MyTasks { component } => {
                let component = Self::caller(peer, component)?;
                Response::ok(
                    self.tasks
                        .values()
                        .filter(|t| t.agent.as_ref() == Some(&component))
                        .collect::<Vec<_>>(),
                )
            }
            Request::RequestCapability {
                component,
                task,
                capability,
                reason,
            } => {
                let component = Self::caller(peer, component)?;
                let state = self.request_capability(component, task, capability, reason)?;
                Response::ok(state)
            }
            Request::RequestStatus { request } => {
                let (pending, state) = self
                    .requests
                    .get(&request)
                    .ok_or_else(|| anyhow::anyhow!("demande {request} inconnue"))?;
                // Un agent ne voit que ses propres demandes.
                if let Peer::Agent(id) = peer {
                    anyhow::ensure!(&pending.component == id, "demande {request} inconnue");
                }
                Response::ok(state)
            }
            Request::ListPending => Response::ok(
                self.requests
                    .values()
                    .filter(|(_, s)| matches!(s, RequestState::Pending { .. }))
                    .map(|(p, _)| p)
                    .collect::<Vec<_>>(),
            ),
            Request::Resolve { request, approve } => {
                Response::ok(self.resolve(Self::actor(peer).to_owned(), request, approve)?)
            }
            Request::Report {
                component,
                request,
                outcome,
                detail,
            } => {
                let component = Self::caller(peer, component)?;
                let (pending, state) = self
                    .requests
                    .get(&request)
                    .ok_or_else(|| anyhow::anyhow!("demande {request} inconnue"))?;
                anyhow::ensure!(
                    pending.component == component,
                    "la demande {request} n'appartient pas à {component}"
                );
                anyhow::ensure!(
                    matches!(state, RequestState::Allowed { .. }),
                    "la demande {request} n'a pas été autorisée"
                );
                let event = json!({"type": "action_reported", "request": request, "task": pending.task, "capability": pending.capability, "outcome": outcome, "detail": detail});
                self.audit(component.as_str(), event)?;
                Response::ok(json!({"recorded": true, "outcome": outcome == Outcome::Done}))
            }
            Request::AuditTail { limit } => Response::ok(self.audit.tail(limit)),
        })
    }

    fn request_capability(
        &mut self,
        component: ComponentId,
        task: TaskId,
        capability: Capability,
        reason: String,
    ) -> anyhow::Result<RequestState> {
        let manifest = self
            .components
            .get(&component)
            .ok_or_else(|| anyhow::anyhow!("composant {component} inconnu"))?;
        let t = self
            .tasks
            .get(&task)
            .ok_or_else(|| anyhow::anyhow!("tâche {task} inconnue"))?;
        let id = self.next_request;
        self.next_request += 1;

        let verdict = if t.state != TaskState::Running {
            crate::policy::Verdict {
                decision: Decision::Deny,
                reason: "tâche arrêtée".into(),
            }
        } else if t.agent.as_ref().is_some_and(|a| a != &component) {
            crate::policy::Verdict {
                decision: Decision::Deny,
                reason: "tâche confiée à un autre agent".into(),
            }
        } else if t.used >= t.budget {
            crate::policy::Verdict {
                decision: Decision::Deny,
                reason: format!("budget de la tâche épuisé ({})", t.budget),
            }
        } else {
            self.policy.evaluate(manifest, &capability)
        };

        let state = match verdict.decision {
            Decision::Allow => RequestState::Allowed {
                request: id,
                reason: verdict.reason.clone(),
            },
            Decision::Ask => RequestState::Pending {
                request: id,
                reason: verdict.reason.clone(),
            },
            Decision::Deny => RequestState::Denied {
                request: id,
                reason: verdict.reason.clone(),
            },
        };
        if verdict.decision == Decision::Allow {
            self.tasks.get_mut(&task).expect("vérifiée").used += 1;
        }
        self.audit(
            component.as_str(),
            json!({"type": "capability_requested", "request": id, "task": task, "capability": capability, "reason": reason}),
        )?;
        self.audit("core", json!({"type": "decision", "request": id, "decision": verdict.decision, "why": verdict.reason}))?;
        let pending = PendingRequest {
            request: id,
            task,
            component,
            capability,
            reason,
        };
        self.requests.insert(id, (pending, state.clone()));
        Ok(state)
    }

    fn resolve(
        &mut self,
        actor: String,
        request: RequestId,
        approve: bool,
    ) -> anyhow::Result<RequestState> {
        let (pending, state) = self
            .requests
            .get(&request)
            .ok_or_else(|| anyhow::anyhow!("demande {request} inconnue"))?
            .clone();
        anyhow::ensure!(
            matches!(state, RequestState::Pending { .. }),
            "la demande {request} n'attend plus de réponse"
        );
        let task = self
            .tasks
            .get_mut(&pending.task)
            .expect("une demande vise une tâche existante");
        let new_state = if !approve {
            RequestState::Denied {
                request,
                reason: "refusée par l'utilisateur".into(),
            }
        } else if task.state != TaskState::Running {
            RequestState::Denied {
                request,
                reason: "tâche arrêtée".into(),
            }
        } else if task.used >= task.budget {
            RequestState::Denied {
                request,
                reason: format!("budget de la tâche épuisé ({})", task.budget),
            }
        } else {
            task.used += 1;
            RequestState::Allowed {
                request,
                reason: "approuvée par l'utilisateur".into(),
            }
        };
        self.audit(
            &actor,
            json!({"type": "resolved", "request": request, "approve": approve, "state": new_state}),
        )?;
        self.requests.insert(request, (pending, new_state.clone()));
        Ok(new_state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core() -> Core {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        let n = core
            .load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        assert!(n >= 2);
        core
    }

    fn call(core: &mut Core, json: serde_json::Value) -> serde_json::Value {
        let req: Request = serde_json::from_value(json).unwrap();
        let resp = core.handle(req);
        assert!(resp.ok, "{:?}", resp.error);
        resp.result.unwrap()
    }

    fn ask(core: &mut Core, task: u64, cap: &str) -> serde_json::Value {
        call(
            core,
            json!({"method": "request_capability", "params": {
            "component": "org.hubio.file-sorter", "task": task, "capability": cap, "reason": "test"}}),
        )
    }

    #[test]
    fn vertical_slice_flow() {
        let mut core = core();
        let task = call(
            &mut core,
            json!({"method": "create_task", "params": {"description": "Ranger Téléchargements", "budget": 2}}),
        );
        let task = task["id"].as_u64().unwrap();

        // Lire : autorisé sans demander.
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/a.pdf:read")["status"],
            "allowed"
        );
        // Déplacer : il faut l'utilisateur.
        let pending = ask(&mut core, task, "fs:~/Downloads/a.pdf:move");
        assert_eq!(pending["status"], "pending");
        let id = pending["request"].as_u64().unwrap();
        assert_eq!(
            call(&mut core, json!({"method": "list_pending"}))
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            call(
                &mut core,
                json!({"method": "resolve", "params": {"request": id, "approve": true}})
            )["status"],
            "allowed"
        );
        call(
            &mut core,
            json!({"method": "report", "params": {"component": "org.hubio.file-sorter", "request": id, "outcome": "done", "detail": "a.pdf → ~/Documents/PDF"}}),
        );

        // Budget de 2 consommé : la suite est refusée.
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/b.pdf:read")["status"],
            "denied"
        );
        // Hors manifeste : refusé.
        assert_eq!(
            ask(&mut core, task, "fs:~/.ssh/id:read")["status"],
            "denied"
        );

        let audit = call(
            &mut core,
            json!({"method": "audit_tail", "params": {"limit": 100}}),
        );
        let types: Vec<_> = audit
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["event"]["type"].as_str().unwrap().to_owned())
            .collect();
        assert!(types.contains(&"task_created".to_owned()));
        assert!(types.contains(&"resolved".to_owned()));
        assert!(types.contains(&"action_reported".to_owned()));
    }

    #[test]
    fn cancelling_a_task_denies_pending_requests() {
        let mut core = core();
        let task = call(
            &mut core,
            json!({"method": "create_task", "params": {"description": "t", "budget": 10}}),
        )["id"]
            .as_u64()
            .unwrap();
        let id = ask(&mut core, task, "fs:~/Downloads/a:move")["request"]
            .as_u64()
            .unwrap();
        call(
            &mut core,
            json!({"method": "cancel_task", "params": {"task": task}}),
        );
        assert_eq!(
            call(
                &mut core,
                json!({"method": "request_status", "params": {"request": id}})
            )["status"],
            "denied"
        );
        assert!(
            !core
                .handle(Request::Resolve {
                    request: id,
                    approve: true
                })
                .ok
        );
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/a:read")["status"],
            "denied"
        );
    }

    #[test]
    fn a_task_given_to_an_agent_is_only_its_own() {
        let mut core = core();
        let task = call(
            &mut core,
            json!({"method": "create_task", "params": {"description": "t", "budget": 10, "agent": "org.hubio.file-sorter"}}),
        );
        assert_eq!(task["agent"], "org.hubio.file-sorter");
        let task = task["id"].as_u64().unwrap();
        // Une app ne peut pas recevoir de tâche.
        let resp = core.handle(Request::CreateTask {
            description: "t".into(),
            budget: 1,
            agent: Some("org.hubio.hello".parse().unwrap()),
        });
        assert!(!resp.ok);
        // Un autre composant ne peut pas agir pour la tâche.
        let other = call(
            &mut core,
            json!({"method": "request_capability", "params": {
                "component": "org.hubio.hello", "task": task, "capability": "ui:window:open", "reason": "x"}}),
        );
        assert_eq!(other["status"], "denied");
        // Seul l'agent chargé la termine.
        let hello = core.handle(Request::CompleteTask {
            component: Some("org.hubio.hello".parse().unwrap()),
            task,
            summary: String::new(),
        });
        assert!(!hello.ok);
        let done = call(
            &mut core,
            json!({"method": "complete_task", "params": {"component": "org.hubio.file-sorter", "task": task, "summary": "3 fichiers rangés"}}),
        );
        assert_eq!(done["state"], "done");
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/a:read")["status"],
            "denied"
        );
    }

    #[test]
    fn report_requires_an_allowed_request() {
        let mut core = core();
        let task = call(
            &mut core,
            json!({"method": "create_task", "params": {"description": "t", "budget": 10}}),
        )["id"]
            .as_u64()
            .unwrap();
        let id = ask(&mut core, task, "fs:~/Downloads/a:move")["request"]
            .as_u64()
            .unwrap();
        let resp = core.handle(Request::Report {
            component: Some("org.hubio.file-sorter".parse().unwrap()),
            request: id,
            outcome: Outcome::Done,
            detail: String::new(),
        });
        assert!(!resp.ok);
    }

    fn sorter() -> Peer {
        Peer::Agent("org.hubio.file-sorter".parse().unwrap())
    }

    fn as_peer(core: &mut Core, peer: &Peer, json: serde_json::Value) -> Response {
        core.handle_as(peer, serde_json::from_value(json).unwrap())
    }

    #[test]
    fn an_agent_cannot_pretend_to_be_another() {
        let mut core = core();
        let task = as_peer(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "t", "budget": 10, "agent": "org.hubio.file-sorter"}}),
        );
        let task = task.result.unwrap()["id"].as_u64().unwrap();
        let hello = Peer::Agent("org.hubio.hello".parse().unwrap());

        // Se dire le sorter quand on est hello : refusé.
        let spoof = as_peer(
            &mut core,
            &hello,
            json!({"method": "request_capability", "params": {
                "component": "org.hubio.file-sorter", "task": task, "capability": "fs:~/Downloads/a:read", "reason": "x"}}),
        );
        assert!(!spoof.ok);
        assert!(spoof.error.unwrap().contains("identité"));

        // Sans `component`, l'identité vient de la socket.
        let ok = as_peer(
            &mut core,
            &sorter(),
            json!({"method": "request_capability", "params": {
                "task": task, "capability": "fs:~/Downloads/a:read", "reason": "x"}}),
        );
        assert_eq!(ok.result.unwrap()["status"], "allowed");

        // Et hello ne peut pas agir pour la tâche du sorter.
        let other = as_peer(
            &mut core,
            &hello,
            json!({"method": "request_capability", "params": {
                "task": task, "capability": "ui:window:open", "reason": "x"}}),
        );
        assert_eq!(other.result.unwrap()["status"], "denied");

        // my_tasks : chacun les siennes.
        let mine = as_peer(
            &mut core,
            &sorter(),
            json!({"method": "my_tasks", "params": {}}),
        );
        assert_eq!(mine.result.unwrap().as_array().unwrap().len(), 1);
        let theirs = as_peer(
            &mut core,
            &hello,
            json!({"method": "my_tasks", "params": {}}),
        );
        assert_eq!(theirs.result.unwrap().as_array().unwrap().len(), 0);
    }

    #[test]
    fn roles_are_enforced() {
        let mut core = core();
        let task = as_peer(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "t", "budget": 10, "agent": "org.hubio.file-sorter"}}),
        )
        .result
        .unwrap()["id"]
            .as_u64()
            .unwrap();
        let pending = as_peer(
            &mut core,
            &sorter(),
            json!({"method": "request_capability", "params": {
                "task": task, "capability": "fs:~/Downloads/a:move", "reason": "x"}}),
        )
        .result
        .unwrap();
        let request = pending["request"].as_u64().unwrap();

        // Un agent n'approuve pas ses propres demandes, ni ne crée de tâche.
        for json in [
            json!({"method": "resolve", "params": {"request": request, "approve": true}}),
            json!({"method": "create_task", "params": {"description": "t", "budget": 1}}),
            json!({"method": "list_tasks"}),
            json!({"method": "audit_tail", "params": {"limit": 10}}),
        ] {
            let resp = as_peer(&mut core, &sorter(), json);
            assert!(!resp.ok);
            assert!(resp.error.unwrap().contains("réservée à l'utilisateur"));
        }
        // L'utilisateur n'agit pas à la place d'un agent.
        let resp = as_peer(
            &mut core,
            &Peer::User,
            json!({"method": "complete_task", "params": {"component": "org.hubio.file-sorter", "task": task, "summary": ""}}),
        );
        assert!(resp.error.unwrap().contains("réservée aux agents"));

        // L'agent suit sa demande ; un autre agent ne la voit pas.
        assert!(
            as_peer(
                &mut core,
                &sorter(),
                json!({"method": "request_status", "params": {"request": request}})
            )
            .ok
        );
        let hello = Peer::Agent("org.hubio.hello".parse().unwrap());
        assert!(
            !as_peer(
                &mut core,
                &hello,
                json!({"method": "request_status", "params": {"request": request}})
            )
            .ok
        );

        // L'utilisateur approuve ; l'audit le note au nom de l'utilisateur.
        let resolved = as_peer(
            &mut core,
            &Peer::User,
            json!({"method": "resolve", "params": {"request": request, "approve": true}}),
        );
        assert_eq!(resolved.result.unwrap()["status"], "allowed");
        let who = as_peer(&mut core, &sorter(), json!({"method": "whoami"}));
        assert_eq!(
            who.result.unwrap(),
            json!({"role": "agent", "component": "org.hubio.file-sorter"})
        );
    }
}
