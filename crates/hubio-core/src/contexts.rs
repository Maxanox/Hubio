//! Les contextes : les lieux de travail de l'utilisateur (un voyage, un
//! projet, un dossier administratif). Voir la décision 18 de
//! `docs/decisions.md` et `docs/contextes.md`.
//!
//! Un contexte **possède** son contenu, à la différence des Activités de KDE :
//! - des **membres** : fichiers et notes sous `~`, apps, vues d'apps, agents.
//!   Ce ne sont que des liens (rien n'est déplacé ni copié) ;
//! - des **tâches et threads** : une tâche porte au plus un contexte
//!   (`Task::context`, journalisé : `task_created`, `context_changed`) et
//!   les threads qu'elle lance en héritent ;
//! - des **accords** « dans ce contexte » : une capability accordée à un
//!   agent pour toutes les tâches du contexte, par l'utilisateur
//!   (`grant_in_context`) ou en répondant à une demande (`for_context`). Comme
//!   « pour cette tâche », un accord ne fait que changer « demander » en
//!   « autorisé » : jamais un refus du manifeste ou d'une règle, et les
//!   étiquettes durcissent après.
//!
//! L'utilisateur gère les contextes par des méthodes du cœur (audience
//! `User`) ; un agent, par les outils `context_*` gouvernés par les
//! capabilities `context:<id>:list|read|create|update|attach` (créer et
//! modifier demandent l'accord par défaut ; rattacher une tâche, qui lui
//! donne les accords du contexte, est redemandé à chaque fois). Supprimer un contexte et y donner des
//! accords restent à l'utilisateur seul.
//!
//! Les contextes sont gardés par le cœur dans `<state>/contexts.json` (en
//! mémoire sans `--state`). Les identifiants d'un contexte supprimé ne sont
//! jamais réutilisés : une ancienne tâche ne peut pas tomber dans un
//! nouveau contexte du même nom.
//!
//! Choix prudents, faciles à changer (points encore ouverts) :
//! - un fichier, une note ou une vue n'appartient qu'à un seul contexte ;
//!   une app ou un agent peuvent être dans plusieurs ([`exclusive`]) ;
//! - aucun contexte « Système » n'est créé ; pas de contexte par défaut ;
//! - un agent n'a pas besoin d'être membre d'un contexte pour y travailler ;
//! - les accords d'un contexte archivé ne s'appliquent plus.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use hubio_manifest::{Capability, ComponentId, Kind};
use hubio_tools::context as tools;
use hubio_tools::{HomePath, ToolError, ToolRun};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, now_ms};
use crate::protocol::{ContextId, ContextMember, Labels, MemberKind, RequestId, TaskId};

/// Le fichier des contextes, dans le dossier d'état.
const STATE_FILE: &str = "contexts.json";
const MAX_NAME: usize = 80;
const MAX_DESCRIPTION: usize = 500;
const MAX_MEMBERS: usize = 500;

/// Un fichier, une note ou une vue n'appartiennent qu'à un seul contexte ;
/// une app ou un agent servent dans plusieurs. Le seul endroit à changer si
/// l'utilisateur veut l'appartenance multiple.
pub fn exclusive(kind: MemberKind) -> bool {
    matches!(kind, MemberKind::File | MemberKind::Note | MemberKind::View)
}

/// Un membre, avec qui l'a ajouté et quand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub kind: MemberKind,
    pub target: String,
    pub added_ms: u64,
    /// `user` ou l'identifiant de l'agent.
    pub added_by: String,
}

/// Un accord « dans ce contexte ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextGrant {
    /// L'agent à qui il est donné.
    pub component: ComponentId,
    pub capability: Capability,
    pub granted_ms: u64,
    /// La demande approuvée « pour ce contexte », s'il vient d'une demande.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<RequestId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    pub id: ContextId,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub archived: bool,
    pub created_ms: u64,
    /// Dernier changement (membres, tâches, accords, nom).
    pub updated_ms: u64,
    /// `user` ou l'identifiant de l'agent qui l'a créé.
    pub created_by: String,
    #[serde(default)]
    pub members: Vec<Member>,
    #[serde(default)]
    pub grants: Vec<ContextGrant>,
    /// Un agent a écrit dans ce contexte (nom, description, membres) : ce
    /// qu'il contient est alors rendu aux agents comme non fiable.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent_written: bool,
}

/// Ce que le cœur garde sur disque.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Contexts {
    #[serde(default)]
    pub contexts: BTreeMap<ContextId, Context>,
    /// Identifiants des contextes supprimés, jamais réutilisés.
    #[serde(default)]
    pub retired: BTreeSet<ContextId>,
}

/// Un identifiant lisible tiré du nom : minuscules ASCII, chiffres, tirets.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        let folded = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
            'ç' => "c",
            'è' | 'é' | 'ê' | 'ë' => "e",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'ñ' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => "o",
            'ù' | 'ú' | 'û' | 'ü' => "u",
            'ý' | 'ÿ' => "y",
            'œ' => "oe",
            'æ' => "ae",
            c if c.is_ascii_alphanumeric() => {
                out.push(c);
                continue;
            }
            _ => "-",
        };
        out.push_str(folded);
    }
    let mut slug = String::new();
    for part in out.split('-').filter(|p| !p.is_empty()) {
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(part);
    }
    let mut slug: String = slug.chars().take(40).collect();
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() || slug == "new" {
        slug = "context".into();
    }
    slug
}

fn check_name(name: &str) -> anyhow::Result<String> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "le contexte n'a pas de nom");
    anyhow::ensure!(
        name.chars().count() <= MAX_NAME,
        "nom trop long ({MAX_NAME} caractères au plus)"
    );
    Ok(name.to_owned())
}

fn check_description(description: &str) -> anyhow::Result<String> {
    let description = description.trim();
    anyhow::ensure!(
        description.chars().count() <= MAX_DESCRIPTION,
        "description trop longue ({MAX_DESCRIPTION} caractères au plus)"
    );
    Ok(description.to_owned())
}

impl Core {
    /// Lit `<dir>/contexts.json`. Appelée par `open_state`, avant le rejeu.
    pub(crate) fn load_contexts(&mut self, dir: &Path) {
        let path = dir.join(STATE_FILE);
        self.contexts = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                // Ne pas écraser un fichier illisible : le garder à côté.
                let aside = path.with_extension("json.illisible");
                eprintln!(
                    "hubiod : {} illisible ({e}) : gardé dans {}, aucun contexte",
                    path.display(),
                    aside.display()
                );
                let _ = std::fs::rename(&path, aside);
                Contexts::default()
            }),
            Err(_) => Contexts::default(),
        };
        self.contexts_path = Some(path);
    }

    fn save_contexts(&self) -> anyhow::Result<()> {
        let Some(path) = &self.contexts_path else {
            return Ok(());
        };
        let tmp: PathBuf = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&self.contexts)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub(crate) fn context(&self, id: &str) -> anyhow::Result<&Context> {
        self.contexts
            .contexts
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("contexte {id} inconnu"))
    }

    fn context_mut(&mut self, id: &str) -> anyhow::Result<&mut Context> {
        self.contexts
            .contexts
            .get_mut(id)
            .ok_or_else(|| anyhow::anyhow!("contexte {id} inconnu"))
    }

    /// Change un contexte, l'enregistre, et rétablit l'état d'avant si
    /// l'écriture échoue.
    fn change_context<T>(
        &mut self,
        id: &str,
        f: impl FnOnce(&mut Context) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let before = self.context(id)?.clone();
        let ctx = self.context_mut(id)?;
        let out = f(ctx)?;
        ctx.updated_ms = now_ms();
        if let Err(e) = self.save_contexts() {
            self.contexts.contexts.insert(id.to_owned(), before);
            return Err(e);
        }
        self.sync_context_grants();
        Ok(out)
    }

    /// Recopie dans chaque tâche les accords de son contexte qui valent pour
    /// son agent (`Task::context_grants`, lu par `evaluate_unlabeled`). Une
    /// tâche sans agent n'en reçoit aucun ; un contexte archivé non plus.
    pub(crate) fn sync_context_grants(&mut self) {
        let ids: Vec<TaskId> = self.tasks.keys().copied().collect();
        for id in ids {
            self.sync_task_grants(id);
        }
    }

    /// [`Core::sync_context_grants`] pour une seule tâche.
    pub(crate) fn sync_task_grants(&mut self, id: TaskId) {
        if let Some(task) = self.tasks.get_mut(&id) {
            task.context_grants = match (&task.context, &task.agent) {
                (Some(ctx), Some(agent)) => self
                    .contexts
                    .contexts
                    .get(ctx)
                    .filter(|c| !c.archived)
                    .map(|c| {
                        c.grants
                            .iter()
                            .filter(|g| &g.component == agent)
                            .map(|g| g.capability.clone())
                            .collect()
                    })
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
        }
    }

    /// Retire tous les accords donnés à un composant, dans tous les
    /// contextes : à sa modification, sa mise à jour ou sa suppression.
    pub(crate) fn purge_context_grants(
        &mut self,
        actor: &str,
        component: &ComponentId,
    ) -> anyhow::Result<()> {
        let mut purged = Vec::new();
        for c in self.contexts.contexts.values_mut() {
            let before = c.grants.len();
            c.grants.retain(|g| &g.component != component);
            if c.grants.len() != before {
                purged.push(c.id.clone());
            }
        }
        if purged.is_empty() {
            return Ok(());
        }
        self.save_contexts()?;
        self.sync_context_grants();
        self.audit(
            actor,
            json!({"type": "context_grants_purged", "component": component, "contexts": purged}),
        )
    }

    /// Retire les accords venus d'une demande (sa résolution a échoué).
    pub(crate) fn drop_request_grants(&mut self, id: &str, request: RequestId) {
        if let Some(c) = self.contexts.contexts.get_mut(id) {
            c.grants.retain(|g| g.request != Some(request));
        }
        if let Err(e) = self.save_contexts() {
            eprintln!("hubiod : contexts.json non réécrit ({e})");
        }
        self.sync_context_grants();
    }

    /// Le nom d'un contexte pour les raisons affichées.
    pub(crate) fn context_name(&self, id: &str) -> String {
        self.contexts
            .contexts
            .get(id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| id.to_owned())
    }

    /// Les tâches d'un contexte, les plus récentes d'abord.
    fn context_tasks(&self, id: &str) -> Vec<Value> {
        let mut tasks: Vec<_> = self
            .tasks
            .values()
            .filter(|t| t.context.as_deref() == Some(id))
            .collect();
        tasks.sort_by_key(|t| std::cmp::Reverse(t.last));
        tasks
            .into_iter()
            .map(|t| {
                json!({"id": t.id, "description": t.description, "state": t.state,
                       "agent": t.agent, "parent": t.parent})
            })
            .collect()
    }

    fn context_summary(&self, c: &Context) -> Value {
        let tasks = self.context_tasks(&c.id);
        let live = tasks
            .iter()
            .filter(|t| matches!(t["state"].as_str(), Some("running" | "suspended")))
            .count();
        json!({"id": c.id, "name": c.name, "description": c.description,
               "archived": c.archived, "created_ms": c.created_ms, "updated_ms": c.updated_ms,
               "members": c.members.len(), "tasks": tasks.len(), "live_tasks": live,
               "grants": c.grants.len()})
    }

    /// Les contextes, le plus récemment changé d'abord.
    pub fn list_contexts(&self, archived: bool) -> Value {
        let mut list: Vec<&Context> = self
            .contexts
            .contexts
            .values()
            .filter(|c| archived || !c.archived)
            .collect();
        list.sort_by_key(|c| std::cmp::Reverse(c.updated_ms));
        Value::Array(list.into_iter().map(|c| self.context_summary(c)).collect())
    }

    /// Un contexte en entier : membres, tâches, accords.
    pub fn get_context(&self, id: &str) -> anyhow::Result<Value> {
        let c = self.context(id)?;
        let mut v = serde_json::to_value(c)?;
        v["tasks"] = Value::Array(self.context_tasks(id));
        Ok(v)
    }

    pub fn create_context(
        &mut self,
        actor: &str,
        name: &str,
        description: &str,
    ) -> anyhow::Result<Value> {
        let name = check_name(name)?;
        let description = check_description(description)?;
        let base = slug(&name);
        // Jamais un identifiant déjà vu : ni vivant, ni retiré, ni porté par
        // une tâche du journal (si `contexts.json` a été perdu).
        let taken = |id: &str| {
            self.contexts.contexts.contains_key(id)
                || self.contexts.retired.contains(id)
                || self
                    .tasks
                    .values()
                    .any(|t| t.context.as_deref() == Some(id))
        };
        let mut id = base.clone();
        let mut n = 2;
        while taken(&id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        let now = now_ms();
        self.contexts.contexts.insert(
            id.clone(),
            Context {
                id: id.clone(),
                name: name.clone(),
                description,
                archived: false,
                created_ms: now,
                updated_ms: now,
                created_by: actor.to_owned(),
                members: Vec::new(),
                grants: Vec::new(),
                agent_written: actor != "user",
            },
        );
        if let Err(e) = self.save_contexts() {
            self.contexts.contexts.remove(&id);
            return Err(e);
        }
        self.audit(
            actor,
            json!({"type": "context_created", "context": id, "name": name}),
        )?;
        self.get_context(&id)
    }

    pub fn update_context(
        &mut self,
        actor: &str,
        id: &str,
        name: Option<String>,
        description: Option<String>,
        archived: Option<bool>,
    ) -> anyhow::Result<Value> {
        let name = name.map(|n| check_name(&n)).transpose()?;
        let description = description.map(|d| check_description(&d)).transpose()?;
        self.change_context(id, |c| {
            if let Some(n) = &name {
                c.name = n.clone();
            }
            if let Some(d) = &description {
                c.description = d.clone();
            }
            if let Some(a) = archived {
                c.archived = a;
            }
            if actor != "user" && (name.is_some() || description.is_some()) {
                c.agent_written = true;
            }
            Ok(())
        })?;
        self.audit(
            actor,
            json!({"type": "context_updated", "context": id, "name": name, "description": description, "archived": archived}),
        )?;
        self.get_context(id)
    }

    /// Supprime un contexte : ses tâches en sortent (`context_changed`,
    /// journalisé), ses accords tombent, son identifiant est retiré.
    pub fn delete_context(&mut self, actor: &str, id: &str) -> anyhow::Result<Value> {
        let removed = self.context(id)?.clone();
        let attached: Vec<TaskId> = self
            .tasks
            .values()
            .filter(|t| t.context.as_deref() == Some(id))
            .map(|t| t.id)
            .collect();
        self.contexts.contexts.remove(id);
        self.contexts.retired.insert(id.to_owned());
        if let Err(e) = self.save_contexts() {
            self.contexts.retired.remove(id);
            self.contexts.contexts.insert(id.to_owned(), removed);
            return Err(e);
        }
        for task in &attached {
            self.emit(
                *task,
                "context_changed",
                json!({"context": null, "from": id, "by": actor}),
            )?;
        }
        self.sync_context_grants();
        self.audit(
            actor,
            json!({"type": "context_deleted", "context": id, "name": removed.name, "tasks": attached}),
        )?;
        Ok(json!({"deleted": id, "tasks": attached}))
    }

    /// Vérifie et normalise un membre : chemin sous `~`, app ou agent connus.
    fn check_member(&self, member: &ContextMember) -> anyhow::Result<ContextMember> {
        let target = member.target.trim();
        let component = |id: &str, kind: Kind| -> anyhow::Result<ComponentId> {
            let id: ComponentId = id
                .parse()
                .map_err(|_| anyhow::anyhow!("identifiant invalide : {id}"))?;
            let m = self
                .components
                .get(&id)
                .ok_or_else(|| anyhow::anyhow!("composant {id} inconnu"))?;
            anyhow::ensure!(
                m.kind == kind,
                "{id} n'est pas {}",
                if kind == Kind::App {
                    "une app"
                } else {
                    "un agent"
                }
            );
            Ok(id)
        };
        let target = match member.kind {
            MemberKind::File | MemberKind::Note => HomePath::parse(target)
                .map_err(|e: ToolError| anyhow::anyhow!("{e}"))?
                .tilde(),
            MemberKind::App => component(target, Kind::App)?.to_string(),
            MemberKind::Agent => component(target, Kind::Agent)?.to_string(),
            MemberKind::View => {
                let (app, view) = target.split_once('#').ok_or_else(|| {
                    anyhow::anyhow!("une vue s'écrit <app>#<vue> (ex. org.hubio.notes#list)")
                })?;
                anyhow::ensure!(
                    !view.is_empty()
                        && view.len() <= 64
                        && view
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                    "nom de vue invalide : {view}"
                );
                format!("{}#{view}", component(app, Kind::App)?)
            }
        };
        Ok(ContextMember {
            kind: member.kind,
            target,
        })
    }

    pub fn add_to_context(
        &mut self,
        actor: &str,
        id: &str,
        member: &ContextMember,
    ) -> anyhow::Result<Value> {
        let member = self.check_member(member)?;
        let c = self.context(id)?;
        if c.members
            .iter()
            .any(|m| m.kind == member.kind && m.target == member.target)
        {
            return self.get_context(id);
        }
        anyhow::ensure!(
            c.members.len() < MAX_MEMBERS,
            "le contexte {id} a déjà {MAX_MEMBERS} membres"
        );
        if exclusive(member.kind)
            && let Some(other) = self.contexts.contexts.values().find(|o| {
                o.id != id
                    && o.members
                        .iter()
                        .any(|m| m.kind == member.kind && m.target == member.target)
            })
        {
            anyhow::bail!(
                "{} est déjà dans le contexte « {} » ({}) : le retirer de là d'abord",
                member.target,
                other.name,
                other.id
            );
        }
        let entry = Member {
            kind: member.kind,
            target: member.target.clone(),
            added_ms: now_ms(),
            added_by: actor.to_owned(),
        };
        let by_agent = actor != "user";
        self.change_context(id, |c| {
            c.members.push(entry);
            c.agent_written |= by_agent;
            Ok(())
        })?;
        self.audit(
            actor,
            json!({"type": "context_member_added", "context": id, "member": member}),
        )?;
        self.get_context(id)
    }

    pub fn remove_from_context(
        &mut self,
        actor: &str,
        id: &str,
        member: &ContextMember,
    ) -> anyhow::Result<Value> {
        // Pas de vérification d'existence : on doit pouvoir retirer une app
        // désinstallée ou un fichier disparu.
        let target = match member.kind {
            MemberKind::File | MemberKind::Note => HomePath::parse(member.target.trim())
                .map(|p| p.tilde())
                .unwrap_or_else(|_| member.target.trim().to_owned()),
            _ => member.target.trim().to_owned(),
        };
        let found = self.change_context(id, |c| {
            let before = c.members.len();
            c.members
                .retain(|m| !(m.kind == member.kind && m.target == target));
            Ok(c.members.len() != before)
        })?;
        anyhow::ensure!(found, "{target} n'est pas dans le contexte {id}");
        self.audit(
            actor,
            json!({"type": "context_member_removed", "context": id, "member": {"kind": member.kind, "target": target}}),
        )?;
        self.get_context(id)
    }

    /// La tâche et tous ses threads (descendants), elle d'abord.
    fn with_threads(&self, task: TaskId) -> Vec<TaskId> {
        let mut out = vec![task];
        let mut i = 0;
        while i < out.len() {
            let parent = out[i];
            out.extend(
                self.tasks
                    .values()
                    .filter(|t| t.parent == Some(parent))
                    .map(|t| t.id),
            );
            i += 1;
        }
        out
    }

    /// Met une tâche et ses threads dans un contexte (ou les en sort).
    pub fn set_task_context(
        &mut self,
        actor: &str,
        task: TaskId,
        context: Option<ContextId>,
    ) -> anyhow::Result<Value> {
        self.task(task)?;
        if let Some(c) = &context {
            anyhow::ensure!(
                !self.context(c)?.archived,
                "le contexte {c} est archivé : le ressortir d'abord"
            );
        }
        let moved: Vec<TaskId> = self
            .with_threads(task)
            .into_iter()
            .filter(|id| self.tasks.get(id).is_some_and(|t| t.context != context))
            .collect();
        for id in &moved {
            let from = self.tasks.get(id).and_then(|t| t.context.clone());
            self.emit(
                *id,
                "context_changed",
                json!({"context": context, "from": from, "by": actor}),
            )?;
        }
        if !moved.is_empty() {
            for c in [context.as_deref()].into_iter().flatten() {
                if let Some(ctx) = self.contexts.contexts.get_mut(c) {
                    ctx.updated_ms = now_ms();
                }
            }
            // Seule la date de changement est en jeu : les tâches ont bougé
            // (journalisé), l'appel ne doit pas échouer pour si peu.
            if let Err(e) = self.save_contexts() {
                eprintln!("hubiod : contexts.json non réécrit ({e})");
            }
            self.audit(
                actor,
                json!({"type": "task_context_set", "task": task, "context": context, "tasks": moved}),
            )?;
        }
        Ok(json!({"task": task, "context": context, "tasks": moved}))
    }

    /// Ajoute des accords « dans ce contexte » pour un agent.
    pub(crate) fn add_context_grants(
        &mut self,
        actor: &str,
        id: &str,
        component: &ComponentId,
        capabilities: &[Capability],
        request: Option<RequestId>,
    ) -> anyhow::Result<()> {
        let now = now_ms();
        let added = self.change_context(id, |c| {
            let mut added = Vec::new();
            for cap in capabilities {
                if !c
                    .grants
                    .iter()
                    .any(|g| &g.component == component && &g.capability == cap)
                {
                    c.grants.push(ContextGrant {
                        component: component.clone(),
                        capability: cap.clone(),
                        granted_ms: now,
                        request,
                    });
                    added.push(cap.clone());
                }
            }
            Ok(added)
        })?;
        if !added.is_empty() {
            self.audit(
                actor,
                json!({"type": "context_granted", "context": id, "component": component, "capabilities": added, "request": request}),
            )?;
        }
        Ok(())
    }

    pub fn grant_in_context(
        &mut self,
        actor: &str,
        id: &str,
        component: &ComponentId,
        capability: Capability,
    ) -> anyhow::Result<Value> {
        let m = self
            .components
            .get(component)
            .ok_or_else(|| anyhow::anyhow!("composant {component} inconnu"))?;
        anyhow::ensure!(m.kind == Kind::Agent, "{component} n'est pas un agent");
        // Un accord ne vaut que pour ce que l'agent déclare : le dire tout
        // de suite plutôt que d'accorder une ligne qui ne servira jamais.
        anyhow::ensure!(
            m.declares(&capability),
            "{capability} n'est pas déclarée dans le hubio.toml de {component}"
        );
        self.add_context_grants(actor, id, component, &[capability], None)?;
        self.get_context(id)
    }

    pub fn revoke_in_context(
        &mut self,
        actor: &str,
        id: &str,
        component: &ComponentId,
        capability: &Capability,
    ) -> anyhow::Result<Value> {
        let found = self.change_context(id, |c| {
            let before = c.grants.len();
            c.grants
                .retain(|g| !(&g.component == component && &g.capability == capability));
            Ok(c.grants.len() != before)
        })?;
        anyhow::ensure!(
            found,
            "aucun accord {capability} pour {component} dans {id}"
        );
        self.audit(
            actor,
            json!({"type": "context_revoked", "context": id, "component": component, "capability": capability}),
        )?;
        self.get_context(id)
    }

    /// Exécute un outil `context_*` pour un agent, après la politique.
    pub(crate) fn run_context_tool(
        &mut self,
        caller: &ComponentId,
        task: TaskId,
        name: &str,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let actor = caller.to_string();
        let invalid = |e: anyhow::Error| ToolError::Invalid(format!("{e:#}"));
        let mut labels = Labels::default();
        let out = match name {
            tools::LIST_TOOL => {
                tools::NoArgs::parse(args)?;
                // Ce qu'un agent a écrit est rendu comme non fiable.
                labels.untrusted = self
                    .contexts
                    .contexts
                    .values()
                    .any(|c| !c.archived && c.agent_written);
                self.list_contexts(false)
            }
            tools::GET_TOOL => {
                let r = tools::ContextRef::parse(args)?;
                labels.untrusted = self.context(&r.context).map_err(invalid)?.agent_written;
                self.get_context(&r.context).map_err(invalid)?
            }
            tools::CREATE_TOOL => {
                let a = tools::CreateArgs::parse(args)?;
                self.create_context(&actor, &a.name, &a.description)
                    .map_err(invalid)?
            }
            tools::UPDATE_TOOL => {
                let a = tools::UpdateArgs::parse(args)?;
                // Ressortir un contexte archivé réveille ses accords : c'est
                // l'utilisateur seul.
                if a.archived == Some(false) && self.context(&a.context).map_err(invalid)?.archived
                {
                    return Err(ToolError::Invalid(
                        "seul l'utilisateur ressort un contexte archivé".into(),
                    ));
                }
                self.update_context(&actor, &a.context, a.name, a.description, a.archived)
                    .map_err(invalid)?
            }
            tools::ADD_TOOL | tools::REMOVE_TOOL => {
                let a = tools::MemberArgs::parse(args)?;
                let member = ContextMember {
                    kind: serde_json::from_value(json!(a.kind))
                        .map_err(|e| ToolError::Invalid(e.to_string()))?,
                    target: a.target,
                };
                if name == tools::ADD_TOOL {
                    self.add_to_context(&actor, &a.context, &member)
                } else {
                    self.remove_from_context(&actor, &a.context, &member)
                }
                .map_err(invalid)?
            }
            tools::ATTACH_TOOL => {
                let a = tools::AttachArgs::parse(args)?;
                let t = self.task(a.task).map_err(invalid)?;
                if a.task != task && t.parent != Some(task) {
                    return Err(ToolError::Invalid(format!(
                        "la tâche {} n'est ni la tienne ni un thread que tu as lancé",
                        a.task
                    )));
                }
                if let Some(current) = &t.context
                    && current != &a.context
                {
                    return Err(ToolError::Invalid(format!(
                        "la tâche {} est déjà dans le contexte {current} : seul l'utilisateur la déplace",
                        a.task
                    )));
                }
                self.context(&a.context).map_err(invalid)?;
                // Les threads déjà placés ailleurs, par l'utilisateur, ne
                // suivent pas sans lui.
                if let Some(other) = self.with_threads(a.task).into_iter().find(|id| {
                    self.tasks
                        .get(id)
                        .is_some_and(|t| t.context.as_ref().is_some_and(|c| c != &a.context))
                }) {
                    return Err(ToolError::Invalid(format!(
                        "le thread {other} est dans un autre contexte : seul l'utilisateur le déplace"
                    )));
                }
                self.set_task_context(&actor, a.task, Some(a.context))
                    .map_err(invalid)?
            }
            other => {
                return Err(ToolError::Failed(format!(
                    "outil des contextes inconnu : {other}"
                )));
            }
        };
        Ok(ToolRun {
            output: out.to_string(),
            labels,
            undo: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::identity::Peer;
    use crate::journal::DEFAULT_RETENTION;
    use crate::policy::Policy;

    #[test]
    fn slugs() {
        assert_eq!(slug("Voyage à Lisbonne"), "voyage-a-lisbonne");
        assert_eq!(slug("  Impôts 2026 !! "), "impots-2026");
        assert_eq!(slug("new"), "context");
        assert_eq!(slug("…"), "context");
        assert!(slug(&"très long ".repeat(20)).len() <= 40);
        assert!(hubio_tools::context::valid_id(&slug("Œuvre d'art")));
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        home: PathBuf,
        state: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(home.join("Downloads")).unwrap();
        std::fs::write(home.join("Downloads/a.pdf"), "a").unwrap();
        std::fs::write(home.join("Downloads/b.pdf"), "b").unwrap();
        let state = dir.path().join("state");
        Fixture {
            _dir: dir,
            home,
            state,
        }
    }

    fn open_with(f: &Fixture, policy: &str) -> Core {
        let mut core = Core::new(Policy::from_toml(policy).unwrap(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.set_home(&f.home).unwrap();
        core.open_state(&f.state, DEFAULT_RETENTION).unwrap();
        core
    }

    fn open(f: &Fixture) -> Core {
        open_with(f, "")
    }

    fn try_run(core: &mut Core, peer: &Peer, v: Value) -> Result<Value, String> {
        let r = core.handle_as(peer, serde_json::from_value(v).unwrap());
        if r.ok {
            Ok(r.result.unwrap())
        } else {
            Err(r.error.unwrap())
        }
    }

    fn run(core: &mut Core, peer: &Peer, v: Value) -> Value {
        try_run(core, peer, v).unwrap()
    }

    fn user(core: &mut Core, method: &str, params: Value) -> Value {
        run(
            core,
            &Peer::User,
            json!({"method": method, "params": params}),
        )
    }

    fn user_err(core: &mut Core, method: &str, params: Value) -> String {
        try_run(
            core,
            &Peer::User,
            json!({"method": method, "params": params}),
        )
        .unwrap_err()
    }

    fn sorter() -> Peer {
        Peer::Agent("org.hubio.file-sorter".parse().unwrap())
    }

    fn task(core: &mut Core, agent: &str, context: Option<&str>) -> u64 {
        user(
            core,
            "create_task",
            json!({"description": "Ranger", "budget": 20, "agent": agent, "context": context}),
        )["id"]
            .as_u64()
            .unwrap()
    }

    fn call_tool(
        core: &mut Core,
        peer: &Peer,
        task: u64,
        op: &str,
        name: &str,
        args: Value,
    ) -> Value {
        run(
            core,
            peer,
            json!({"method": "call_tool", "params": {"task": task, "op": op, "name": name, "arguments": args, "reason": "test"}}),
        )
    }

    fn move_to(from: &str) -> Value {
        json!({"from": from, "to_dir": "~/Documents/PDF"})
    }

    /// Créer, lister, renommer, archiver, supprimer ; un identifiant
    /// supprimé n'est jamais réutilisé.
    #[test]
    fn cycle_de_vie_d_un_contexte() {
        let f = fixture();
        let mut core = open(&f);
        let c = user(
            &mut core,
            "create_context",
            json!({"name": "Voyage à Lisbonne"}),
        );
        assert_eq!(c["id"], "voyage-a-lisbonne");
        let c2 = user(
            &mut core,
            "create_context",
            json!({"name": "Voyage à Lisbonne"}),
        );
        assert_eq!(c2["id"], "voyage-a-lisbonne-2");
        assert!(user_err(&mut core, "create_context", json!({"name": "  "})).contains("nom"));

        let renamed = user(
            &mut core,
            "update_context",
            json!({"id": "voyage-a-lisbonne", "name": "Lisbonne, mai", "archived": true}),
        );
        assert_eq!(renamed["name"], "Lisbonne, mai");
        // L'identifiant ne change pas avec le nom ; un archivé est caché.
        assert_eq!(renamed["id"], "voyage-a-lisbonne");
        let listed = user(&mut core, "list_contexts", json!({}));
        assert_eq!(listed.as_array().unwrap().len(), 1);
        let all = user(&mut core, "list_contexts", json!({"archived": true}));
        assert_eq!(all.as_array().unwrap().len(), 2);
        // Pas de nouvelle tâche dans un contexte archivé.
        let err = try_run(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "x", "budget": 1, "context": "voyage-a-lisbonne"}}),
        )
        .unwrap_err();
        assert!(err.contains("archivé"), "{err}");

        user(
            &mut core,
            "delete_context",
            json!({"id": "voyage-a-lisbonne-2"}),
        );
        let again = user(
            &mut core,
            "create_context",
            json!({"name": "Voyage à Lisbonne"}),
        );
        assert_eq!(again["id"], "voyage-a-lisbonne-3");

        // Tout survit à un redémarrage.
        drop(core);
        let mut core = open(&f);
        let all = user(&mut core, "list_contexts", json!({"archived": true}));
        assert_eq!(all.as_array().unwrap().len(), 2);
        let next = user(
            &mut core,
            "create_context",
            json!({"name": "Voyage à Lisbonne"}),
        );
        assert_eq!(next["id"], "voyage-a-lisbonne-4");
    }

    /// Les membres : chemins sous `~` normalisés, apps et agents connus ;
    /// un fichier dans un seul contexte, un agent dans plusieurs.
    #[test]
    fn membres() {
        let f = fixture();
        let mut core = open(&f);
        user(&mut core, "create_context", json!({"name": "A"}));
        user(&mut core, "create_context", json!({"name": "B"}));
        let add = |core: &mut Core, id: &str, kind: &str, target: &str| {
            try_run(
                core,
                &Peer::User,
                json!({"method": "add_to_context", "params": {"id": id, "member": {"kind": kind, "target": target}}}),
            )
        };
        let c = add(&mut core, "a", "file", "~/Downloads//a.pdf").unwrap();
        assert_eq!(c["members"][0]["target"], "~/Downloads/a.pdf");
        assert_eq!(c["members"][0]["added_by"], "user");
        // Deux fois le même : sans effet.
        let c = add(&mut core, "a", "file", "~/Downloads/a.pdf").unwrap();
        assert_eq!(c["members"].as_array().unwrap().len(), 1);
        // Un fichier n'est que dans un contexte.
        let err = add(&mut core, "b", "file", "~/Downloads/a.pdf").unwrap_err();
        assert!(err.contains("déjà dans le contexte"), "{err}");
        // Un agent, une app : dans plusieurs.
        add(&mut core, "a", "agent", "org.hubio.file-sorter").unwrap();
        add(&mut core, "b", "agent", "org.hubio.file-sorter").unwrap();
        add(&mut core, "a", "app", "org.hubio.notes").unwrap();
        add(&mut core, "a", "view", "org.hubio.notes#list").unwrap();
        add(&mut core, "a", "note", "~/Documents/Notes/Lisbonne.md").unwrap();
        // Refusés : hors de ~, composant inconnu, mauvais type, vue mal écrite.
        for (kind, target) in [
            ("file", "/etc/passwd"),
            ("file", "~/../x"),
            ("agent", "org.hubio.nobody"),
            ("agent", "org.hubio.notes"),
            ("app", "org.hubio.file-sorter"),
            ("view", "org.hubio.notes"),
            ("view", "org.hubio.notes#a b"),
        ] {
            assert!(
                add(&mut core, "a", kind, target).is_err(),
                "{kind} {target}"
            );
        }
        assert!(add(&mut core, "inconnu", "file", "~/x").is_err());

        let c = user(
            &mut core,
            "remove_from_context",
            json!({"id": "a", "member": {"kind": "file", "target": "~/Downloads/a.pdf"}}),
        );
        assert_eq!(c["members"].as_array().unwrap().len(), 4);
        // Retiré de A : il peut aller dans B.
        add(&mut core, "b", "file", "~/Downloads/a.pdf").unwrap();
        // Les fichiers ne sont que des liens : rien n'a bougé.
        assert!(f.home.join("Downloads/a.pdf").exists());
    }

    /// Une tâche dans un contexte ; ses threads en héritent, la déplacer
    /// les déplace ; supprimer le contexte les en sort. Tout est journalisé.
    #[test]
    fn taches_et_threads() {
        let f = fixture();
        let mut core = open(&f);
        user(&mut core, "create_context", json!({"name": "Lisbonne"}));
        user(&mut core, "create_context", json!({"name": "Impôts"}));
        let parent = task(&mut core, "org.hubio.assistant", Some("lisbonne"));
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let out = call_tool(
            &mut core,
            &hubio,
            parent,
            "1",
            "task_delegate",
            json!({"agent": "org.hubio.file-sorter", "description": "Range"}),
        );
        assert_eq!(out["status"], "done", "{out}");
        let child = core.tasks.keys().copied().max().unwrap();
        assert_eq!(
            core.task(child).unwrap().context.as_deref(),
            Some("lisbonne")
        );
        let c = user(&mut core, "get_context", json!({"id": "lisbonne"}));
        assert_eq!(c["tasks"].as_array().unwrap().len(), 2);

        let moved = user(
            &mut core,
            "set_task_context",
            json!({"task": parent, "context": "impots"}),
        );
        assert_eq!(moved["tasks"].as_array().unwrap().len(), 2);
        assert_eq!(core.task(child).unwrap().context.as_deref(), Some("impots"));

        user(&mut core, "delete_context", json!({"id": "impots"}));
        assert_eq!(core.task(parent).unwrap().context, None);
        assert_eq!(core.task(child).unwrap().context, None);

        user(
            &mut core,
            "set_task_context",
            json!({"task": parent, "context": "lisbonne"}),
        );
        drop(core);
        let core = open(&f);
        assert_eq!(
            core.task(child).unwrap().context.as_deref(),
            Some("lisbonne")
        );
    }

    /// « Pour ce contexte » : l'accord vaut pour le même agent dans les
    /// autres tâches du contexte, pas ailleurs ni pour un autre agent, ne
    /// lève jamais un refus et tombe quand le contexte est archivé.
    #[test]
    fn accord_dans_ce_contexte() {
        let f = fixture();
        let mut core = open_with(
            &f,
            r#"
            [[rule]]
            capability = "fs:~/Downloads/b.pdf:move"
            decision = "deny"
            "#,
        );
        user(&mut core, "create_context", json!({"name": "Lisbonne"}));
        let t1 = task(&mut core, "org.hubio.file-sorter", Some("lisbonne"));
        let outside = task(&mut core, "org.hubio.file-sorter", None);

        // Sans contexte, « pour ce contexte » est refusé.
        let pending = call_tool(
            &mut core,
            &sorter(),
            outside,
            "o",
            "fs_move",
            move_to("~/Downloads/a.pdf"),
        );
        assert_eq!(pending["status"], "pending", "{pending}");
        let err = user_err(
            &mut core,
            "resolve",
            json!({"request": pending["request"], "decision": "for_context"}),
        );
        assert!(err.contains("aucun contexte"), "{err}");
        user(
            &mut core,
            "resolve",
            json!({"request": pending["request"], "decision": "deny"}),
        );

        let pending = call_tool(
            &mut core,
            &sorter(),
            t1,
            "1",
            "fs_move",
            move_to("~/Downloads/a.pdf"),
        );
        assert_eq!(pending["status"], "pending", "{pending}");
        let state = user(
            &mut core,
            "resolve",
            json!({"request": pending["request"], "decision": "for_context"}),
        );
        assert_eq!(state["status"], "allowed", "{state}");
        let c = user(&mut core, "get_context", json!({"id": "lisbonne"}));
        assert_eq!(c["grants"][0]["component"], "org.hubio.file-sorter");
        assert_eq!(c["grants"][0]["request"], pending["request"]);

        // Une autre tâche du même agent dans le contexte : plus de demande
        // pour ce qui est couvert…
        let t2 = task(&mut core, "org.hubio.file-sorter", Some("lisbonne"));
        let pdf = |core: &Core, t: u64, cap: &str| {
            let t = core.task(t).unwrap();
            let m = core.components.get(t.agent.as_ref().unwrap()).unwrap();
            Core::evaluate(&core.policy, m, t, &cap.parse().unwrap())
        };
        let granted: Vec<String> = c["grants"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["capability"].as_str().unwrap().to_owned())
            .collect();
        for cap in &granted {
            let v = pdf(&core, t2, cap);
            assert_eq!(v.decision, crate::policy::Decision::Allow, "{cap} {v:?}");
            assert!(v.reason.contains("contexte"), "{v:?}");
            // … mais pas hors du contexte.
            assert_eq!(
                pdf(&core, outside, cap).decision,
                crate::policy::Decision::Ask
            );
        }
        // Un refus de règle reste un refus, même accordé dans le contexte.
        user(
            &mut core,
            "grant_in_context",
            json!({"id": "lisbonne", "component": "org.hubio.file-sorter", "capability": "fs:~/Downloads:move"}),
        );
        assert_eq!(
            pdf(&core, t2, "fs:~/Downloads/b.pdf:move").decision,
            crate::policy::Decision::Deny
        );
        assert_eq!(
            pdf(&core, t2, "fs:~/Downloads/c.pdf:move").decision,
            crate::policy::Decision::Allow
        );
        // Un agent qui ne déclare pas la capability : accord refusé.
        let err = user_err(
            &mut core,
            "grant_in_context",
            json!({"id": "lisbonne", "component": "org.hubio.assistant", "capability": "fs:~/Downloads:move"}),
        );
        assert!(err.contains("pas déclarée"), "{err}");

        // Les accords survivent au redémarrage.
        drop(core);
        let mut core = open(&f);
        assert_eq!(
            pdf(&core, t2, "fs:~/Downloads/c.pdf:move").decision,
            crate::policy::Decision::Allow
        );
        // Archivé : les accords dorment. Ressorti : ils reviennent.
        user(
            &mut core,
            "update_context",
            json!({"id": "lisbonne", "archived": true}),
        );
        assert_eq!(
            pdf(&core, t2, "fs:~/Downloads/c.pdf:move").decision,
            crate::policy::Decision::Ask
        );
        user(
            &mut core,
            "update_context",
            json!({"id": "lisbonne", "archived": false}),
        );
        user(
            &mut core,
            "revoke_in_context",
            json!({"id": "lisbonne", "component": "org.hubio.file-sorter", "capability": "fs:~/Downloads:move"}),
        );
        assert_eq!(
            pdf(&core, t2, "fs:~/Downloads/c.pdf:move").decision,
            crate::policy::Decision::Ask
        );
        // Sortie du contexte, la tâche perd ses accords.
        user(&mut core, "set_task_context", json!({"task": t2}));
        for cap in &granted {
            assert_eq!(pdf(&core, t2, cap).decision, crate::policy::Decision::Ask);
        }
    }

    /// Hubio gère les contextes par ses outils : lire sans accord, créer et
    /// ranger avec l'accord de l'utilisateur ; il ne rattache que ses tâches.
    #[test]
    fn hubio_range_dans_les_contextes() {
        let f = fixture();
        let mut core = open(&f);
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let t = task(&mut core, "org.hubio.assistant", None);
        let tools = run(
            &mut core,
            &hubio,
            json!({"method": "list_tools", "params": {"task": t}}),
        );
        let names = tools.to_string();
        for name in hubio_tools::context::TOOLS {
            assert!(names.contains(name), "{name}");
        }
        let listed = call_tool(&mut core, &hubio, t, "1", "context_list", json!({}));
        assert_eq!(listed["status"], "done", "{listed}");

        let created = call_tool(
            &mut core,
            &hubio,
            t,
            "2",
            "context_create",
            json!({"name": "Lisbonne"}),
        );
        assert_eq!(created["status"], "pending", "{created}");
        user(
            &mut core,
            "resolve",
            json!({"request": created["request"], "decision": "once"}),
        );
        let created = call_tool(
            &mut core,
            &hubio,
            t,
            "2",
            "context_create",
            json!({"name": "Lisbonne"}),
        );
        assert_eq!(created["status"], "done", "{created}");
        let c = core.context("lisbonne").unwrap();
        assert_eq!(c.created_by, "org.hubio.assistant");

        // Appeler un outil, et l'approuver une fois s'il le demande.
        let approved = |core: &mut Core, task: u64, op: &str, name: &str, args: Value| {
            let first = call_tool(core, &hubio, task, op, name, args.clone());
            if first["status"] != "pending" {
                return first;
            }
            user(
                core,
                "resolve",
                json!({"request": first["request"], "decision": "once"}),
            );
            call_tool(core, &hubio, task, op, name, args)
        };

        let attach = json!({"context": "lisbonne", "task": t});
        let pending = call_tool(
            &mut core,
            &hubio,
            t,
            "3",
            "context_attach_task",
            attach.clone(),
        );
        assert_eq!(pending["status"], "pending", "{pending}");
        user(
            &mut core,
            "resolve",
            json!({"request": pending["request"], "decision": "for_task"}),
        );
        let done = call_tool(
            &mut core,
            &hubio,
            t,
            "3",
            "context_attach_task",
            attach.clone(),
        );
        assert_eq!(done["status"], "done", "{done}");
        assert_eq!(core.task(t).unwrap().context.as_deref(), Some("lisbonne"));
        // Même accordé « pour la tâche », rattacher redemande ; et cela ne
        // s'approuve jamais pour tout le contexte.
        let again = call_tool(&mut core, &hubio, t, "3b", "context_attach_task", attach);
        assert_eq!(again["status"], "pending", "{again}");
        let err = user_err(
            &mut core,
            "resolve",
            json!({"request": again["request"], "decision": "for_context"}),
        );
        assert!(err.contains("une fois"), "{err}");
        user(
            &mut core,
            "resolve",
            json!({"request": again["request"], "decision": "deny"}),
        );

        // Pas la tâche d'un autre.
        let other = task(&mut core, "org.hubio.file-sorter", None);
        let bad = approved(
            &mut core,
            t,
            "4",
            "context_attach_task",
            json!({"context": "lisbonne", "task": other}),
        );
        assert_eq!(bad["output"]["is_error"], true, "{bad}");
        assert_eq!(core.task(other).unwrap().context, None);

        // Ranger une note, avec accord.
        let added = approved(
            &mut core,
            t,
            "5",
            "context_add",
            json!({"context": "lisbonne", "kind": "note", "target": "~/Documents/Notes/L.md"}),
        );
        assert_eq!(added["status"], "done", "{added}");
        assert_eq!(
            core.context("lisbonne").unwrap().members[0].added_by,
            "org.hubio.assistant"
        );
        // Ce qu'un agent a écrit revient non fiable.
        let got = call_tool(
            &mut core,
            &hubio,
            t,
            "6",
            "context_get",
            json!({"context": "lisbonne"}),
        );
        assert_eq!(got["output"]["labels"]["untrusted"], true, "{got}");

        // Archiver, oui ; ressortir, l'utilisateur seul. (Une autre tâche :
        // celle-ci est devenue non fiable.)
        let t2 = task(&mut core, "org.hubio.assistant", None);
        let arch = approved(
            &mut core,
            t2,
            "7",
            "context_update",
            json!({"context": "lisbonne", "archived": true}),
        );
        assert_eq!(arch["status"], "done", "{arch}");
        let back = approved(
            &mut core,
            t2,
            "8",
            "context_update",
            json!({"context": "lisbonne", "archived": false}),
        );
        assert_eq!(back["output"]["is_error"], true, "{back}");
        assert!(core.context("lisbonne").unwrap().archived);

        // Un thread placé ailleurs par l'utilisateur ne suit pas.
        let t3 = task(&mut core, "org.hubio.assistant", None);
        let out = approved(
            &mut core,
            t3,
            "d",
            "task_delegate",
            json!({"agent": "org.hubio.file-sorter", "description": "Range"}),
        );
        let child = serde_json::from_str::<Value>(out["output"]["content"].as_str().unwrap())
            .unwrap()["thread"]
            .as_u64()
            .unwrap();
        user(&mut core, "create_context", json!({"name": "Impôts"}));
        user(&mut core, "create_context", json!({"name": "Maison"}));
        user(
            &mut core,
            "set_task_context",
            json!({"task": child, "context": "impots"}),
        );
        let bad = approved(
            &mut core,
            t3,
            "a",
            "context_attach_task",
            json!({"context": "maison", "task": t3}),
        );
        assert_eq!(bad["output"]["is_error"], true, "{bad}");
        assert_eq!(core.task(child).unwrap().context.as_deref(), Some("impots"));
        assert_eq!(core.task(t3).unwrap().context, None);

        // Les accords d'un agent tombent quand il est modifié ou supprimé.
        user(
            &mut core,
            "grant_in_context",
            json!({"id": "maison", "component": "org.hubio.file-sorter", "capability": "fs:~/Downloads:move"}),
        );
        assert_eq!(core.context("maison").unwrap().grants.len(), 1);
        core.purge_context_grants("user", &"org.hubio.file-sorter".parse().unwrap())
            .unwrap();
        assert!(core.context("maison").unwrap().grants.is_empty());

        // Un agent qui ne déclare pas context:* ne voit pas ces outils.
        let s = task(&mut core, "org.hubio.file-sorter", None);
        let tools = run(
            &mut core,
            &sorter(),
            json!({"method": "list_tools", "params": {"task": s}}),
        );
        assert!(!tools.to_string().contains("context_list"));
    }
}
