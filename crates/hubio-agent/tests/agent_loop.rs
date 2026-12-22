//! La boucle de bout en bout, avec un vrai cœur (en mémoire) et un
//! `hubio-modeld` simulé : 5 tours, une approbation au milieu. Puis le même
//! scénario en tuant l'agent (et le cœur) après chaque effet : même état
//! final, même nombre d'actions.

use std::sync::Arc;

use hubio_agent::machine::{LoopConfig, Outcome};
use hubio_agent::pilot::{Pilot, Port};
use hubio_core::Core;
use hubio_core::audit::AuditLog;
use hubio_core::journal::DEFAULT_RETENTION;
use hubio_core::policy::Policy;
use hubio_core::protocol::{Request, Response};
use hubio_models::scripted::Scripted;
use hubio_models::server::{self, Peers};
use hubio_models::{Location, ModelInfo, ModelProvider, Router, Tier};
use serde_json::{Value, json};

const AGENT: &str = "org.test.sorter";

const SCRIPT: &str = r#"
[[reply]]
text = "Je regarde les téléchargements."
[[reply.tool_call]]
name = "fs_list"
arguments = '{"dir": "~/Downloads"}'

[[reply]]
expect = "a.pdf"
text = "Je range a.pdf."
[[reply.tool_call]]
name = "fs_move"
arguments = '{"from": "~/Downloads/a.pdf", "to_dir": "~/Documents/PDF"}'

[[reply]]
text = "Puis b.pdf."
[[reply.tool_call]]
name = "fs_move"
arguments = '{"from": "~/Downloads/b.pdf", "to_dir": "~/Documents/PDF"}'

[[reply]]
text = "Je vérifie."
[[reply.tool_call]]
name = "fs_list"
arguments = '{"dir": "~/Documents/PDF"}'

[[reply]]
expect = "b.pdf"
text = "J'ai rangé a.pdf et b.pdf dans Documents/PDF."
"#;

struct World {
    dir: tempfile::TempDir,
    socket: std::path::PathBuf,
    _runtime: tokio::runtime::Runtime,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let comp = dir.path().join("components").join(AGENT);
    std::fs::create_dir_all(&comp).unwrap();
    std::fs::write(
        comp.join("hubio.toml"),
        format!(
            "id = \"{AGENT}\"\nname = \"t\"\nversion = \"0.1.0\"\nkind = \"agent\"\nentry = \"AGENTS.md\"\ncapabilities = [\"model:local:invoke\", \"fs:~/Downloads:list\", \"fs:~/Downloads:move\", \"fs:~/Documents:list\", \"fs:~/Documents:write\"]\n"
        ),
    )
    .unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(home.join("Downloads")).unwrap();
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(home.join("Downloads/a.pdf"), "a").unwrap();
    std::fs::write(home.join("Downloads/b.pdf"), "b").unwrap();

    let socket = dir.path().join("modeld.sock");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let info = ModelInfo {
        id: "simulé".into(),
        provider: "scripted".into(),
        tiers: vec![Tier::Default],
        location: Location::Local,
        context_window: 0,
        compact_at: 0,
        tools: true,
        price_in: 0,
        price_out: 0,
    };
    let provider: Arc<dyn ModelProvider> = Arc::new(Scripted::from_toml(info, SCRIPT).unwrap());
    let listener = {
        let _guard = runtime.enter();
        tokio::net::UnixListener::bind(&socket).unwrap()
    };
    runtime.spawn(server::serve(
        listener,
        Arc::new(Router::new(vec![provider])),
        Peers::Any,
    ));
    World {
        dir,
        socket,
        _runtime: runtime,
    }
}

fn core(w: &World) -> Core {
    let mut core = Core::new(Policy::default(), AuditLog::in_memory());
    core.load_components(w.dir.path().join("components"))
        .unwrap();
    core.set_home(w.dir.path().join("home")).unwrap();
    core.open_state(w.dir.path().join("state"), DEFAULT_RETENTION)
        .unwrap();
    core.set_modeld(&w.socket);
    core
}

/// Le cœur en mémoire. Quand l'agent attend, « l'utilisateur » approuve ce
/// qui est en attente (une fois, pas pour toute la tâche).
struct Mem<'a> {
    core: &'a mut Core,
    approvals: &'a mut usize,
}

impl Port for Mem<'_> {
    fn call(&mut self, request: Request) -> anyhow::Result<Response> {
        if matches!(request, Request::WaitEvents { .. }) {
            let pending = self.core.handle(Request::ListPending).result.unwrap();
            for p in pending.as_array().unwrap() {
                let resolve: Request = serde_json::from_value(
                    json!({"method": "resolve", "params": {"request": p["request"], "decision": "once"}}),
                )?;
                assert!(self.core.handle(resolve).ok);
                *self.approvals += 1;
            }
        }
        Ok(self.core.handle(request))
    }
}

fn call(core: &mut Core, request: Value) -> Value {
    let response = core.handle(serde_json::from_value(request).unwrap());
    assert!(response.ok, "{:?}", response.error);
    response.result.unwrap()
}

/// Lance (ou relance) l'agent sur la tâche ; rend l'issue, ou `None` s'il a
/// été « tué » après `max_effects` effets.
fn run(
    core: &mut Core,
    task: u64,
    approvals: &mut usize,
    max_effects: Option<usize>,
) -> Option<Outcome> {
    let mut sleep = |_ms: u64| {};
    let mut pilot = Pilot {
        port: Mem { core, approvals },
        component: Some(AGENT.parse().unwrap()),
        wait_ms: 0,
        sleep: &mut sleep,
        max_effects,
    };
    let tools = pilot.tools(task).unwrap();
    let config = LoopConfig::new(task, "Range mes PDF", "Tu ranges des fichiers.", tools);
    pilot.run_task(config).unwrap()
}

#[derive(Debug, PartialEq)]
struct Final {
    outcome: Option<Outcome>,
    files: Vec<String>,
    actions: Value,
    turns: Value,
    state: Value,
    summary_ok: bool,
}

fn snapshot(w: &World, core: &mut Core, task: u64, outcome: Option<Outcome>) -> Final {
    let t = call(core, json!({"method": "list_tasks"}))
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == task)
        .unwrap()
        .clone();
    let mut files = walk(&w.dir.path().join("home"), w.dir.path());
    files.sort();
    let events = call(
        core,
        json!({"method": "task_events", "params": {"task": task}}),
    );
    let summary_ok = events.as_array().unwrap().iter().any(|e| {
        e["kind"] == "task_completed"
            && e["body"]["summary"] == "J'ai rangé a.pdf et b.pdf dans Documents/PDF."
    });
    Final {
        outcome,
        files,
        actions: t["spent"]["actions"].clone(),
        turns: t["spent"]["turns"].clone(),
        state: t["state"].clone(),
        summary_ok,
    }
}

fn walk(dir: &std::path::Path, root: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(walk(&path, root));
        } else {
            out.push(path.strip_prefix(root).unwrap().display().to_string());
        }
    }
    out
}

fn new_task(core: &mut Core) -> u64 {
    call(
        core,
        json!({"method": "create_task", "params": {"description": "Range mes PDF", "budget": 20, "agent": AGENT}}),
    )["id"]
        .as_u64()
        .unwrap()
}

#[test]
fn five_turns_with_approvals() {
    let w = world();
    let mut core = core(&w);
    let task = new_task(&mut core);
    let mut approvals = 0;
    let outcome = run(&mut core, task, &mut approvals, None);
    let f = snapshot(&w, &mut core, task, outcome);
    assert_eq!(f.outcome, Some(Outcome::Done));
    assert_eq!(f.state, "done");
    assert!(f.summary_ok);
    assert_eq!(f.turns, 5);
    // Deux listages et deux déplacements, chaque déplacement approuvé.
    assert_eq!(f.actions, 4);
    assert_eq!(approvals, 2);
    assert!(
        f.files.contains(&"home/Documents/PDF/a.pdf".to_string()),
        "{:?}",
        f.files
    );
    assert!(f.files.contains(&"home/Documents/PDF/b.pdf".to_string()));
}

#[test]
fn killing_the_agent_at_any_step_changes_nothing() {
    // Référence : sans interruption.
    let reference = {
        let w = world();
        let mut core = core(&w);
        let task = new_task(&mut core);
        let mut approvals = 0;
        let outcome = run(&mut core, task, &mut approvals, None);
        snapshot(&w, &mut core, task, outcome)
    };
    for kill_after in 0..14 {
        let w = world();
        let mut core = core(&w);
        let task = new_task(&mut core);
        let mut approvals = 0;
        let first = run(&mut core, task, &mut approvals, Some(kill_after));
        // Le cœur aussi redémarre : il relit son journal.
        drop(core);
        let mut core = self::core(&w);
        let outcome = if first.is_some() {
            first
        } else {
            run(&mut core, task, &mut approvals, None)
        };
        let f = snapshot(&w, &mut core, task, outcome);
        assert_eq!(f, reference, "agent tué après {kill_after} effets");
    }
}
