//! Le cœur relaie les appels de modèle d'un agent vers `hubio-modeld`
//! (fournisseur simulé) : capability, budget, idempotence, reprise.

use std::sync::Arc;

use hubio_core::Core;
use hubio_core::audit::AuditLog;
use hubio_core::journal::DEFAULT_RETENTION;
use hubio_core::policy::Policy;
use hubio_core::protocol::Request;
use hubio_models::scripted::Scripted;
use hubio_models::server::{self, Peers};
use hubio_models::{Location, ModelInfo, ModelProvider, Router, Tier};
use serde_json::{Value, json};

struct World {
    dir: tempfile::TempDir,
    socket: std::path::PathBuf,
    _runtime: tokio::runtime::Runtime,
}

/// Un hubio-modeld simulé, et deux agents : l'un déclare le modèle local,
/// l'autre non.
fn world(script: &str) -> World {
    let dir = tempfile::tempdir().unwrap();
    for (id, caps) in [
        (
            "org.test.thinker",
            r#"["model:local:invoke", "fs:~/Downloads:list"]"#,
        ),
        ("org.test.mute", r#"["fs:~/Downloads:list"]"#),
    ] {
        let d = dir.path().join("components").join(id);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("hubio.toml"),
            format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\nkind = \"agent\"\nentry = \"bin/x\"\ncapabilities = {caps}\n"),
        )
        .unwrap();
    }
    std::fs::create_dir_all(dir.path().join("home/Downloads")).unwrap();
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
    let provider: Arc<dyn ModelProvider> = Arc::new(Scripted::from_toml(info, script).unwrap());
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

fn call(core: &mut Core, request: Value) -> Value {
    let request: Request = serde_json::from_value(request).unwrap();
    let response = core.handle(request);
    assert!(response.ok, "{:?}", response.error);
    response.result.unwrap()
}

fn task(core: &mut Core, agent: &str, budget: Value) -> u64 {
    call(
        core,
        json!({"method": "create_task", "params": {"description": "réfléchir", "budget": budget, "agent": agent}}),
    )["id"]
        .as_u64()
        .unwrap()
}

fn invoke(core: &mut Core, agent: &str, task: u64, op: &str) -> Value {
    call(
        core,
        json!({"method": "invoke_model", "params": {
            "component": agent, "op": op, "task": task, "max_output_tokens": 50,
            "messages": [{"role": "user", "parts": [{"type": "text", "text": "Que faire de a.pdf ?"}]}]
        }}),
    )
}

fn spent(core: &mut Core, task: u64) -> Value {
    let tasks = call(core, json!({"method": "list_tasks"}));
    tasks
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == task)
        .unwrap()
        .clone()
}

const SCRIPT: &str = r#"
[[reply]]
text = "Le ranger dans Documents."
[[reply]]
text = "Deuxième réponse."
"#;

#[test]
fn an_agent_gets_an_answer_and_pays_for_it_once() {
    let w = world(SCRIPT);
    let mut core = core(&w);
    let t = task(&mut core, "org.test.thinker", json!(10));

    let first = invoke(&mut core, "org.test.thinker", t, "1.0");
    assert_eq!(first["status"], "done", "{first}");
    assert_eq!(
        first["reply"]["message"]["parts"][0]["text"],
        "Le ranger dans Documents."
    );
    let after = spent(&mut core, t);
    assert_eq!(after["spent"]["turns"], 1);
    let tokens = after["spent"]["tokens"].as_u64().unwrap();
    assert!(tokens > 0);
    assert_eq!(after["reserved"]["tokens"], 0);

    // Rejouer le même op : même réponse, aucun débit, modeld pas rappelé.
    let again = invoke(&mut core, "org.test.thinker", t, "1.0");
    assert_eq!(again, first);
    assert_eq!(spent(&mut core, t)["spent"]["tokens"], tokens);

    // Un nouvel op appelle vraiment.
    let second = invoke(&mut core, "org.test.thinker", t, "1.1");
    assert_eq!(
        second["reply"]["message"]["parts"][0]["text"],
        "Deuxième réponse."
    );
    assert_eq!(spent(&mut core, t)["spent"]["turns"], 2);

    // Après un redémarrage du cœur, le journal suffit : même réponse.
    drop(core);
    let mut core = self::core(&w);
    assert_eq!(invoke(&mut core, "org.test.thinker", t, "1.0"), first);
    assert_eq!(spent(&mut core, t)["spent"]["turns"], 2);
}

#[test]
fn without_the_capability_the_call_is_refused() {
    let w = world(SCRIPT);
    let mut core = core(&w);
    let t = task(&mut core, "org.test.mute", json!(10));
    let state = invoke(&mut core, "org.test.mute", t, "1.0");
    assert_eq!(state["status"], "denied");
    assert!(
        state["reason"]
            .as_str()
            .unwrap()
            .contains("model:local:invoke"),
        "{state}"
    );
    assert_eq!(spent(&mut core, t)["spent"]["turns"], 0);
}

#[test]
fn a_token_budget_suspends_the_task() {
    let w = world(SCRIPT);
    let mut core = core(&w);
    let t = task(
        &mut core,
        "org.test.thinker",
        json!({"actions": 10, "tokens": 20}),
    );
    let state = invoke(&mut core, "org.test.thinker", t, "1.0");
    assert_eq!(state["status"], "denied");
    let task = spent(&mut core, t);
    assert_eq!(task["suspended"], "budget");
    assert_eq!(task["exhausted"], "tokens");
    assert_eq!(task["spent"]["turns"], 0);
}

#[test]
fn a_provider_error_is_returned_and_counted() {
    let w = world("[[reply]]\nerror = \"surcharge\"\nretryable = true\n");
    let mut core = core(&w);
    let t = task(&mut core, "org.test.thinker", json!(10));
    let state = invoke(&mut core, "org.test.thinker", t, "1.0");
    assert_eq!(state["status"], "failed");
    assert_eq!(state["error"]["retryable"], true);
    // Partie chez le fournisseur : un tour compté.
    assert_eq!(spent(&mut core, t)["spent"]["turns"], 1);
}
