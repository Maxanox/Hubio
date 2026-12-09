//! La tranche verticale de bout en bout, sur une vraie socket : l'utilisateur
//! confie une tâche, l'agent demande, l'utilisateur approuve ou refuse, le
//! cœur déplace (l'agent n'a aucun accès aux fichiers), et tout finit dans
//! l'audit.

use std::os::unix::net::UnixListener;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hubio_agent_sorter::{Agent, Config};
use hubio_core::Core;
use hubio_core::audit::AuditLog;
use hubio_core::client::CoreClient;
use hubio_core::identity::IdentityMode;
use hubio_core::policy::Policy;
use hubio_core::protocol::Request;
use serde_json::{Value, json};

fn call(client: &mut CoreClient, request: Value) -> Value {
    let request: Request = serde_json::from_value(request).unwrap();
    let response = client.call(&request).unwrap();
    assert!(response.ok, "{:?}", response.error);
    response.result.unwrap()
}

#[test]
fn sort_downloads_with_approvals() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let downloads = home.join("Downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    for name in [
        "facture.pdf",
        "photo.jpg",
        "rapport.pdf",
        "musique.mp3",
        ".cache",
    ] {
        std::fs::write(downloads.join(name), name).unwrap();
    }

    let socket = tmp.path().join("hubio.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let mut core = Core::new(
        Policy::default(),
        AuditLog::open(tmp.path().join("audit.jsonl")).unwrap(),
    );
    core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
        .unwrap();
    core.set_home(&home).unwrap();
    let core = Arc::new(Mutex::new(core));
    std::thread::spawn(move || {
        hubio_core::server::serve_listener(listener, core, IdentityMode::Declared)
    });

    let mut user = CoreClient::connect(&socket).unwrap();
    let task = call(
        &mut user,
        json!({"method": "create_task", "params": {
        "description": "Ranger mes téléchargements", "budget": 50, "agent": "org.hubio.file-sorter"}}),
    );
    let task = task["id"].as_u64().unwrap();

    let agent_socket = socket.clone();
    let agent = std::thread::spawn(move || {
        let config = Config {
            poll: Duration::from_millis(20),
            ..Config::default()
        };
        let mut agent = Agent::new(CoreClient::connect(&agent_socket).unwrap(), config);
        assert_eq!(agent.assigned_tasks().unwrap(), vec![task]);
        agent.run_task(task).unwrap()
    });

    // L'utilisateur : refuse la catégorie Musique, approuve tout le reste.
    let deadline = Instant::now() + Duration::from_secs(20);
    while !agent.is_finished() {
        assert!(Instant::now() < deadline, "l'agent n'a pas fini à temps");
        for pending in call(&mut user, json!({"method": "list_pending"}))
            .as_array()
            .unwrap()
        {
            let approve = !pending["arguments"]["to_dir"]
                .as_str()
                .unwrap()
                .contains("Musique");
            call(
                &mut user,
                json!({"method": "resolve", "params": {"request": pending["request"], "approve": approve}}),
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let summary = agent.join().unwrap();

    assert_eq!(summary.moved, ["facture.pdf", "photo.jpg", "rapport.pdf"]);
    assert_eq!(summary.refused, ["musique.mp3"]);
    assert!(home.join("Documents/PDF/facture.pdf").is_file());
    assert!(home.join("Documents/Images/photo.jpg").is_file());
    assert!(downloads.join("musique.mp3").is_file());
    assert!(downloads.join(".cache").is_file());

    let tasks = call(&mut user, json!({"method": "list_tasks"}));
    assert_eq!(tasks[0]["state"], "done");

    // L'audit sur disque est intact et raconte toute l'histoire.
    let entries = hubio_core::audit::verify(tmp.path().join("audit.jsonl")).unwrap();
    let count = |t: &str| entries.iter().filter(|e| e.event["type"] == t).count();
    assert_eq!(count("task_created"), 1);
    // Un listage et quatre déplacements, dont trois approuvés et exécutés.
    assert_eq!(count("tool_called"), 5);
    assert_eq!(count("tool_returned"), 4);
    assert_eq!(count("action_reported"), 0);
    assert_eq!(count("task_completed"), 1);
    assert_eq!(count("resolved"), 4);

    // Le fil de la tâche (`task_stream`), lu par pages et replié comme le
    // fait l'interface, redonne l'état du cœur.
    let mut thread = hubio_agent_events::Thread::new();
    loop {
        let page = call(
            &mut user,
            json!({"method": "task_stream", "params": {"task": tasks[0]["id"], "after": thread.last, "limit": 4}}),
        );
        let events: Vec<hubio_agent_events::Event> =
            serde_json::from_value(page["events"].clone()).unwrap();
        for event in &events {
            thread.apply(event).unwrap();
        }
        thread.last = page["last"].as_u64().unwrap();
        if events.is_empty() {
            break;
        }
    }
    let view = thread.view().unwrap();
    assert_eq!(view.status, hubio_agent_events::RunStatus::Done);
    assert_eq!(
        serde_json::to_value(view.limits).unwrap(),
        tasks[0]["limits"]
    );
    assert_eq!(json!(view.actions_used), tasks[0]["used"]);
    assert_eq!(thread.tool_calls.len(), 5);
    let status = |s: hubio_agent_events::ToolStatus| {
        thread
            .tool_calls
            .values()
            .filter(|c| c.status == Some(s))
            .count()
    };
    assert_eq!(status(hubio_agent_events::ToolStatus::Done), 4);
    assert_eq!(status(hubio_agent_events::ToolStatus::Denied), 1);
    assert_eq!(thread.approvals.len(), 4);
}

#[test]
fn cancelling_stops_the_agent() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    std::fs::create_dir_all(home.join("Downloads")).unwrap();
    std::fs::write(home.join("Downloads/a.pdf"), "a").unwrap();

    let socket = tmp.path().join("hubio.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let mut core = Core::new(Policy::default(), AuditLog::in_memory());
    core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
        .unwrap();
    core.set_home(&home).unwrap();
    std::thread::spawn(move || {
        hubio_core::server::serve_listener(
            listener,
            Arc::new(Mutex::new(core)),
            IdentityMode::Declared,
        )
    });

    let mut user = CoreClient::connect(&socket).unwrap();
    let task = call(
        &mut user,
        json!({"method": "create_task", "params": {
        "description": "t", "budget": 50, "agent": "org.hubio.file-sorter"}}),
    )["id"]
        .as_u64()
        .unwrap();
    let agent_socket = socket.clone();
    let agent = std::thread::spawn(move || {
        let config = Config {
            poll: Duration::from_millis(20),
            ..Config::default()
        };
        Agent::new(CoreClient::connect(&agent_socket).unwrap(), config)
            .run_task(task)
            .unwrap()
    });
    // Attendre la première demande, puis arrêter la tâche au lieu de répondre.
    let deadline = Instant::now() + Duration::from_secs(10);
    while call(&mut user, json!({"method": "list_pending"}))
        .as_array()
        .unwrap()
        .is_empty()
    {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    call(
        &mut user,
        json!({"method": "cancel_task", "params": {"task": task}}),
    );
    let summary = agent.join().unwrap();
    assert_eq!(summary.stopped.as_deref(), Some("tâche arrêtée"));
    assert!(summary.moved.is_empty());
    assert_eq!(
        call(&mut user, json!({"method": "list_tasks"}))[0]["state"],
        "cancelled"
    );
}

#[test]
fn an_exhausted_budget_waits_for_the_user() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    std::fs::create_dir_all(home.join("Downloads")).unwrap();
    std::fs::write(home.join("Downloads/a.pdf"), "a").unwrap();

    let socket = tmp.path().join("hubio.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let mut core = Core::new(Policy::default(), AuditLog::in_memory());
    core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
        .unwrap();
    core.set_home(&home).unwrap();
    std::thread::spawn(move || {
        hubio_core::server::serve_listener(
            listener,
            Arc::new(Mutex::new(core)),
            IdentityMode::Declared,
        )
    });

    // Ranger un fichier coûte 2 actions (lister, déplacer) : avec 1, la
    // tâche se suspend au lieu d'échouer.
    let mut user = CoreClient::connect(&socket).unwrap();
    let task = call(
        &mut user,
        json!({"method": "create_task", "params": {
        "description": "t", "budget": 1, "agent": "org.hubio.file-sorter"}}),
    )["id"]
        .as_u64()
        .unwrap();
    let agent_socket = socket.clone();
    let agent = std::thread::spawn(move || {
        let config = Config {
            poll: Duration::from_millis(200),
            ..Config::default()
        };
        Agent::new(CoreClient::connect(&agent_socket).unwrap(), config)
            .run_task(task)
            .unwrap()
    });

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut extended = false;
    while !agent.is_finished() {
        assert!(Instant::now() < deadline, "l'agent n'a pas fini à temps");
        for pending in call(&mut user, json!({"method": "list_pending"}))
            .as_array()
            .unwrap()
        {
            call(
                &mut user,
                json!({"method": "resolve", "params": {"request": pending["request"], "approve": true}}),
            );
        }
        let t = call(&mut user, json!({"method": "list_tasks"}))[0].clone();
        if t["suspended"] == "budget" {
            assert!(!extended);
            call(
                &mut user,
                json!({"method": "extend_budget", "params": {"task": task, "extra": {"actions": 5}}}),
            );
            extended = true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let summary = agent.join().unwrap();
    assert!(extended, "la tâche aurait dû se suspendre faute de budget");
    assert_eq!(summary.moved, ["a.pdf"]);
    assert!(home.join("Documents/PDF/a.pdf").is_file());
}
