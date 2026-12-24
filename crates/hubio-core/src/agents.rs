//! Les agents de l'utilisateur : les voir, les créer, les modifier, les
//! supprimer.
//!
//! Deux dossiers de composants :
//!
//! - celui du système (`/usr/share/hubio/components` dans l'image), en
//!   lecture seule : ses agents se consultent mais ne se modifient pas ;
//! - celui de l'utilisateur (`hubiod --user-agents`, `/var/lib/hubio-agents`
//!   dans l'image), où le cœur écrit les agents déclaratifs que
//!   l'utilisateur compose : un `hubio.toml` et un `AGENTS.md` par agent,
//!   dans `<dossier>/<id>/`, comme ceux du système.
//!
//! Le cœur reste seul à écrire ce dossier. Un agent créé est enregistré
//! aussitôt ; c'est le lanceur (`hubio-agent-run --supervise` en
//! développement, `hubio-agents.path` dans l'image) qui démarre son
//! processus. Chaque création, modification ou suppression est auditée.
//!
//! Deux chemins, mêmes contrôles : l'utilisateur appelle ces méthodes
//! depuis l'interface ; un agent qui détient les capabilities
//! `agent:<id>:create|update|delete` (Hubio) passe par les outils
//! `agent_create`, `agent_update`, `agent_delete`, soumis à la politique
//! (par défaut « demander »). Un agent créé a les droits qu'on lui donne ;
//! la politique d'autonomie s'applique ensuite à chaque action, comme pour
//! un agent du système.

use std::path::{Path, PathBuf};

use hubio_manifest::{AgentLimits, AgentSection, ComponentId, Kind, Manifest};
use hubio_protocol::protocol::AgentDraft;
use serde_json::{Value, json};

use crate::core::Core;
use crate::identity::Peer;

/// Préfixe des identifiants des agents de l'utilisateur.
pub const USER_PREFIX: &str = "user";
/// Le fichier d'instructions d'un agent déclaratif.
const ENTRY: &str = "AGENTS.md";
/// Taille au plus des instructions (64 Kio).
const MAX_INSTRUCTIONS: usize = 64 * 1024;

/// D'où vient un composant, quelle que soit sa sorte (décision de
/// Maxence, 2026-12-10) :
/// - `system` : livré avec l'OS (lecture seule) ;
/// - `user` : créé par l'utilisateur, y compris ce qu'un agent crée à sa
///   demande (agent, app générée) ;
/// - `external` : installé depuis une autre source (`install_component`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    System,
    User,
    External,
}

/// Un nom lisible → un libellé d'identifiant : minuscules ASCII, chiffres et
/// tirets (« Résumé des mails » → `resume-des-mails`).
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(fold_accent) {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.trim_end_matches('-').chars().take(40).collect();
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() { "agent".into() } else { out }
}

/// Retire les accents courants du français.
fn fold_accent(c: char) -> Vec<char> {
    let s = match c {
        'à' | 'â' | 'ä' | 'á' | 'À' | 'Â' | 'Ä' => "a",
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => "e",
        'î' | 'ï' | 'í' | 'Î' | 'Ï' => "i",
        'ô' | 'ö' | 'ó' | 'Ô' | 'Ö' => "o",
        'ù' | 'û' | 'ü' | 'ú' | 'Ù' | 'Û' | 'Ü' => "u",
        'ç' | 'Ç' => "c",
        'ÿ' => "y",
        'œ' | 'Œ' => "oe",
        'æ' | 'Æ' => "ae",
        _ => return vec![c],
    };
    s.chars().collect()
}

/// Le manifeste d'un agent de l'utilisateur, à partir de ce qu'il a composé.
pub fn manifest_of(
    id: ComponentId,
    version: semver::Version,
    draft: &AgentDraft,
) -> anyhow::Result<Manifest> {
    let manifest = Manifest {
        format: hubio_manifest::MANIFEST_FORMAT,
        id,
        name: draft.name.trim().to_owned(),
        version,
        kind: Kind::Agent,
        entry: ENTRY.into(),
        capabilities: draft.capabilities.clone(),
        provides: clean(&draft.provides),
        agent: Some(AgentSection {
            tier: draft.tier.clone(),
            tools: clean(&draft.tools),
            skills: Vec::new(),
            plan: draft.plan.clone(),
            limits: AgentLimits {
                turns: draft.turns,
                ..Default::default()
            },
        }),
        hub: None,
        pip: None,
        preview: None,
        pulse: None,
    };
    // Repasse par le texte : mêmes vérifications qu'un `hubio.toml` écrit à
    // la main (nom, palier, plan…).
    Ok(Manifest::from_toml(&toml::to_string(&manifest)?)?)
}

fn clean(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in list.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if !out.iter().any(|o| o == s) {
            out.push(s.to_owned());
        }
    }
    out
}

/// Écrit `<dir>/<id>/` (manifeste et instructions) d'un coup : dans un
/// dossier temporaire, puis renommé. Un lecteur ne voit jamais un agent à
/// moitié écrit.
fn write_agent(dir: &Path, manifest: &Manifest, instructions: &str) -> anyhow::Result<PathBuf> {
    let target = dir.join(manifest.id.as_str());
    let tmp = dir.join(format!(".{}.tmp", manifest.id));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let header = "# User agent, written by the Hubio core (create_agent).\n\
                  # Editable from the interface: this file will be rewritten.\n";
    std::fs::write(
        tmp.join("hubio.toml"),
        format!("{header}{}", toml::to_string(manifest)?),
    )?;
    std::fs::write(tmp.join(ENTRY), instructions)?;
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

impl Core {
    /// Le dossier des agents de l'utilisateur : créé s'il manque, et ses
    /// agents chargés. À appeler après [`Core::load_components`] : un agent
    /// qui porte l'identifiant d'un composant du système est écarté.
    pub fn load_user_agents(&mut self, dir: impl AsRef<Path>) -> anyhow::Result<usize> {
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
                Ok(m) if m.id.as_str() != name => {
                    eprintln!(
                        "hubiod: {} skipped: the folder must be named {}",
                        path.display(),
                        m.id
                    );
                }
                Ok(m) if self.components.contains_key(&m.id) => {
                    eprintln!(
                        "hubiod: {} skipped: the id {} already exists",
                        path.display(),
                        m.id
                    );
                }
                Ok(m) if m.kind != Kind::Agent => {
                    eprintln!("hubiod: {} skipped: it isn't an agent", path.display());
                }
                Ok(m) => {
                    self.component_dirs.insert(m.id.clone(), entry.path());
                    self.register(m);
                    n += 1;
                }
                Err(e) => eprintln!("hubiod: {} skipped: {e}", path.display()),
            }
        }
        self.user_agents = Some(dir);
        Ok(n)
    }

    /// D'où vient ce composant.
    pub fn origin(&self, id: &ComponentId) -> Origin {
        self.origin_of(id)
    }

    pub(crate) fn get_component(&self, id: &ComponentId) -> anyhow::Result<Value> {
        let manifest = self
            .components
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("unknown component {id}"))?;
        let instructions = match (manifest.agent.is_some(), self.component_dirs.get(id)) {
            (true, Some(dir)) => std::fs::read_to_string(dir.join(&manifest.entry)).ok(),
            _ => None,
        };
        let origin = self.origin(id);
        let running = self
            .tasks
            .values()
            .filter(|t| t.agent.as_ref() == Some(id) && !t.state.is_terminal())
            .count();
        let total = self
            .tasks
            .values()
            .filter(|t| t.agent.as_ref() == Some(id))
            .count();
        Ok(json!({
            "manifest": manifest,
            "instructions": instructions,
            "origin": origin,
            "editable": origin == Origin::User,
            "tasks": {"active": running, "total": total},
        }))
    }

    pub(crate) fn tool_catalog(&self) -> Value {
        let registry = &self.broker.registry;
        let mut names: Vec<&str> = registry.names().collect();
        names.sort_unstable();
        let tools: Vec<Value> = names
            .into_iter()
            .filter_map(|n| registry.get(n))
            .map(|t| {
                let (kind, actions) = t.needs();
                let mut v = json!({
                    "name": t.name(),
                    "description": t.description(),
                    "effect": t.effect(),
                    "needs": {"kind": kind, "actions": actions},
                });
                // L'outil d'un composant : le droit exact à déclarer.
                if let Some(c) = t.invoke_capability() {
                    v["capability"] = json!(c);
                }
                v
            })
            .collect();
        json!(tools)
    }

    /// Vérifie ce que l'utilisateur a composé, au-delà du manifeste.
    fn check_draft(&self, draft: &AgentDraft) -> anyhow::Result<()> {
        anyhow::ensure!(!draft.name.trim().is_empty(), "the agent has no name");
        anyhow::ensure!(
            draft.name.chars().count() <= 60,
            "name too long (60 characters at most)"
        );
        anyhow::ensure!(
            !draft.instructions.trim().is_empty(),
            "the agent has no instructions"
        );
        anyhow::ensure!(
            draft.instructions.len() <= MAX_INSTRUCTIONS,
            "instructions too long (64 KiB at most)"
        );
        for tool in &draft.tools {
            let t = self
                .broker
                .registry
                .get(tool.trim())
                .ok_or_else(|| anyhow::anyhow!("unknown tool: {tool}"))?;
            anyhow::ensure!(
                t.visible_to(&draft.capabilities),
                "the tool {tool} needs {} rights ({}) that the agent doesn't have",
                t.needs().0,
                t.needs().1.join(", ")
            );
        }
        Ok(())
    }

    /// Le brouillon d'un agent de l'utilisateur, tel qu'il est : pour une
    /// modification partielle (`agent_update`).
    pub(crate) fn draft_of(&self, id: &ComponentId) -> anyhow::Result<AgentDraft> {
        let m = self.editable(id)?;
        let a = m.agent.clone().unwrap_or_default();
        let instructions = self
            .component_dirs
            .get(id)
            .and_then(|d| std::fs::read_to_string(d.join(&m.entry)).ok())
            .unwrap_or_default();
        Ok(AgentDraft {
            name: m.name.clone(),
            instructions,
            capabilities: m.capabilities.clone(),
            tools: a.tools,
            provides: m.provides.clone(),
            tier: a.tier,
            plan: a.plan,
            turns: a.limits.turns,
        })
    }

    fn user_dir(&self) -> anyhow::Result<PathBuf> {
        self.user_agents.clone().ok_or_else(|| {
            anyhow::anyhow!("no folder for the user's agents (hubiod --user-agents)")
        })
    }

    fn editable(&self, id: &ComponentId) -> anyhow::Result<&Manifest> {
        let manifest = self
            .components
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("unknown component {id}"))?;
        match self.origin(id) {
            Origin::User => {}
            Origin::System => anyhow::bail!("{id} is a system agent: it can't be edited"),
            Origin::External => anyhow::bail!(
                "{id} was installed from another source: it's updated by installing a higher version"
            ),
        }
        Ok(manifest)
    }

    pub(crate) fn create_agent(&mut self, peer: &Peer, draft: AgentDraft) -> anyhow::Result<Value> {
        let dir = self.user_dir()?;
        self.check_draft(&draft)?;
        let base = slug(&draft.name);
        let id: ComponentId = (1..)
            .map(|i| match i {
                1 => format!("{USER_PREFIX}.{base}"),
                i => format!("{USER_PREFIX}.{base}-{i}"),
            })
            .filter_map(|s| s.parse::<ComponentId>().ok())
            .find(|id| !self.components.contains_key(id) && !dir.join(id.as_str()).exists())
            .expect("un identifiant libre finit par se trouver");
        let manifest = manifest_of(id.clone(), semver::Version::new(0, 1, 0), &draft)?;
        let path = write_agent(&dir, &manifest, &draft.instructions)?;
        self.component_dirs.insert(id.clone(), path);
        self.register(manifest.clone());
        self.audit(
            Self::actor(peer),
            json!({"type": "agent_created", "agent": id, "manifest": manifest}),
        )?;
        self.get_component(&id)
    }

    pub(crate) fn update_agent(
        &mut self,
        peer: &Peer,
        id: ComponentId,
        draft: AgentDraft,
    ) -> anyhow::Result<Value> {
        let dir = self.user_dir()?;
        let old = self.editable(&id)?;
        self.check_draft(&draft)?;
        let mut version = old.version.clone();
        version.patch += 1;
        version.pre = semver::Prerelease::EMPTY;
        let manifest = manifest_of(id.clone(), version, &draft)?;
        let path = write_agent(&dir, &manifest, &draft.instructions)?;
        self.component_dirs.insert(id.clone(), path);
        self.register(manifest.clone());
        // Un agent changé n'est plus celui que l'utilisateur a approuvé.
        self.purge_hub_grants(Self::actor(peer), &id)?;
        self.audit(
            Self::actor(peer),
            json!({"type": "agent_updated", "agent": id, "manifest": manifest}),
        )?;
        self.get_component(&id)
    }

    pub(crate) fn delete_agent(&mut self, peer: &Peer, id: ComponentId) -> anyhow::Result<Value> {
        if self.is_connected(&id) {
            return self.delete_connection(peer, &id);
        }
        anyhow::ensure!(self.components.contains_key(&id), "unknown component {id}");
        match self.origin(&id) {
            Origin::System => {
                anyhow::bail!("{id} is a system agent: it can't be edited")
            }
            // Un agent installé se supprime, mais ne s'édite pas ici : il se
            // met à jour en réinstallant une version plus grande.
            Origin::User | Origin::External => {}
        }
        let active = self
            .tasks
            .values()
            .filter(|t| t.agent.as_ref() == Some(&id) && !t.state.is_terminal())
            .count();
        anyhow::ensure!(
            active == 0,
            "{id} has {active} running task(s): stop them first"
        );
        let pending = self.pending_dir(&id);
        if let Some(path) = self.component_dirs.remove(&id) {
            std::fs::remove_dir_all(&path)?;
        }
        self.components.remove(&id);
        // Une mise à jour en attente part avec lui.
        if let Some(p) = pending {
            let _ = std::fs::remove_dir_all(p);
        }
        // Un agent recréé sous le même nom n'hérite de rien.
        self.purge_hub_grants(Self::actor(peer), &id)?;
        self.audit(
            Self::actor(peer),
            json!({"type": "agent_deleted", "agent": id}),
        )?;
        self.forget_component_state(&id);
        Ok(json!({"deleted": id}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::policy::Policy;
    use hubio_protocol::protocol::{Request, Response};

    fn core(user: &Path) -> Core {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.load_user_agents(user).unwrap();
        core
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

    fn err(core: &mut Core, json: Value) -> String {
        let r = call(core, json);
        assert!(!r.ok, "aurait dû échouer : {:?}", r.result);
        r.error.unwrap()
    }

    fn draft(name: &str) -> Value {
        json!({
            "name": name,
            "instructions": "# Notes\n\nRésume le dossier demandé.",
            "capabilities": ["fs:~/Documents:list", "fs:~/Documents:read", "model:local:invoke"],
            "tools": ["fs_list", "fs_read"],
            "provides": ["task:summarize"],
            "tier": "small",
            "turns": 12
        })
    }

    #[test]
    fn create_update_delete() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = core(dir.path());

        let a = ok(
            &mut c,
            json!({"method": "create_agent", "params": {"agent": draft("Résumé de dossier")}}),
        );
        assert_eq!(a["manifest"]["id"], "user.resume-de-dossier");
        assert_eq!(a["manifest"]["version"], "0.1.0");
        assert_eq!(a["editable"], true);
        assert_eq!(a["origin"], "user");
        assert!(a["instructions"].as_str().unwrap().contains("Résume"));
        assert!(
            dir.path()
                .join("user.resume-de-dossier/AGENTS.md")
                .is_file()
        );
        // Visible de tous, y compris de Hubio qui délègue.
        let list = ok(&mut c, json!({"method": "list_components"}));
        assert!(
            list.as_array()
                .unwrap()
                .iter()
                .any(|m| m["id"] == "user.resume-de-dossier")
        );

        // Même nom : un autre identifiant.
        let b = ok(
            &mut c,
            json!({"method": "create_agent", "params": {"agent": draft("Résumé de dossier")}}),
        );
        assert_eq!(b["manifest"]["id"], "user.resume-de-dossier-2");

        // Modifier : nouvelle version, nouvelles instructions.
        let mut d = draft("Résumé de dossier");
        d["instructions"] = json!("Fais court.");
        d["tier"] = json!("large");
        let u = ok(
            &mut c,
            json!({"method": "update_agent", "params": {"id": "user.resume-de-dossier", "agent": d}}),
        );
        assert_eq!(u["manifest"]["version"], "0.1.1");
        assert_eq!(u["manifest"]["agent"]["tier"], "large");
        assert_eq!(u["instructions"], "Fais court.");

        // Un nouveau cœur relit le dossier.
        let mut c2 = core(dir.path());
        let r = ok(
            &mut c2,
            json!({"method": "get_component", "params": {"id": "user.resume-de-dossier"}}),
        );
        assert_eq!(r["instructions"], "Fais court.");

        // Une tâche en cours empêche la suppression.
        let t = ok(
            &mut c,
            json!({"method": "create_task", "params": {"description": "résume", "budget": 5, "agent": "user.resume-de-dossier"}}),
        );
        let e = err(
            &mut c,
            json!({"method": "delete_agent", "params": {"id": "user.resume-de-dossier"}}),
        );
        assert!(e.contains("running"), "{e}");
        ok(
            &mut c,
            json!({"method": "cancel_task", "params": {"task": t["id"]}}),
        );
        ok(
            &mut c,
            json!({"method": "delete_agent", "params": {"id": "user.resume-de-dossier"}}),
        );
        assert!(!dir.path().join("user.resume-de-dossier").exists());
        err(
            &mut c,
            json!({"method": "get_component", "params": {"id": "user.resume-de-dossier"}}),
        );

        // Tout est audité.
        let audit = ok(
            &mut c,
            json!({"method": "audit_tail", "params": {"limit": 50}}),
        );
        let types: Vec<String> = audit
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["event"]["type"].as_str().unwrap_or_default().to_owned())
            .collect();
        for t in ["agent_created", "agent_updated", "agent_deleted"] {
            assert!(types.iter().any(|x| x == t), "{t} absent de {types:?}");
        }
    }

    #[test]
    fn system_agents_cannot_be_modified() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = core(dir.path());
        let s = ok(
            &mut c,
            json!({"method": "get_component", "params": {"id": "org.hubio.file-sorter"}}),
        );
        assert_eq!(s["editable"], false);
        assert!(s["instructions"].as_str().unwrap().len() > 10);
        let e = err(
            &mut c,
            json!({"method": "update_agent", "params": {"id": "org.hubio.file-sorter", "agent": draft("x")}}),
        );
        assert!(e.contains("system"), "{e}");
        let e = err(
            &mut c,
            json!({"method": "delete_agent", "params": {"id": "org.hubio.file-sorter"}}),
        );
        assert!(e.contains("system"), "{e}");
        assert!(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../components/org.hubio.file-sorter")
                .is_dir()
        );
    }

    #[test]
    fn invalid_drafts_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = core(dir.path());
        let mut d = draft("Sans droits");
        d["capabilities"] = json!(["model:local:invoke"]);
        let e = err(
            &mut c,
            json!({"method": "create_agent", "params": {"agent": d}}),
        );
        assert!(e.contains("fs_list"), "{e}");
        let mut d = draft("Outil inconnu");
        d["tools"] = json!(["rm_rf"]);
        assert!(
            err(
                &mut c,
                json!({"method": "create_agent", "params": {"agent": d}})
            )
            .contains("unknown")
        );
        let mut d = draft("Mauvais palier");
        d["tier"] = json!("geant");
        err(
            &mut c,
            json!({"method": "create_agent", "params": {"agent": d}}),
        );
        let mut d = draft("Vide");
        d["instructions"] = json!("  ");
        err(
            &mut c,
            json!({"method": "create_agent", "params": {"agent": d}}),
        );
        // Rien n'a été écrit.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        // Le catalogue des outils dit ce que chaque outil demande.
        let cat = ok(&mut c, json!({"method": "tool_catalog"}));
        let mv = cat
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "fs_move")
            .unwrap();
        assert_eq!(mv["needs"]["kind"], "fs");
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Résumé des mails"), "resume-des-mails");
        assert_eq!(slug("  Œuvre  d'art !! "), "oeuvre-d-art");
        assert_eq!(slug("???"), "agent");
    }
}
