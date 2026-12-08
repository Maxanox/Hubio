//! La tranche verticale de bout en bout, sur une vraie socket : l'utilisateur
//! confie une tâche, l'agent demande, l'utilisateur approuve ou refuse,
//! l'agent déplace, et tout finit dans l'audit.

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
    let agent_home = home.clone();
    let agent = std::thread::spawn(move || {
        let mut config = Config::new(agent_home);
        config.poll = Duration::from_millis(20);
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
            let approve = !pending["capability"].as_str().unwrap().contains("Musique");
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
    assert_eq!(count("action_reported"), 3);
    assert_eq!(count("task_completed"), 1);
    assert!(count("resolved") >= 5);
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
        let mut config = Config::new(home);
        config.poll = Duration::from_millis(20);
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
    std::thread::spawn(move || {
        hubio_core::server::serve_listener(
            listener,
            Arc::new(Mutex::new(core)),
            IdentityMode::Declared,
        )
    });

    // Ranger un fichier coûte 3 actions (lire, écrire, déplacer) : avec 2,
    // la tâche se suspend au lieu d'échouer.
    let mut user = CoreClient::connect(&socket).unwrap();
    let task = call(
        &mut user,
        json!({"method": "create_task", "params": {
        "description": "t", "budget": 2, "agent": "org.hubio.file-sorter"}}),
    )["id"]
        .as_u64()
        .unwrap();
    let agent_socket = socket.clone();
    let agent_home = home.clone();
    let agent = std::thread::spawn(move || {
        let mut config = Config::new(agent_home);
        config.poll = Duration::from_millis(200);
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
