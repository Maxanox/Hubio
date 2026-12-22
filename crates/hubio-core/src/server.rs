//! Serveur : socket Unix, une ligne JSON par requête, un fil par connexion.
//!
//! Le verrou du cœur n'est tenu que pendant [`Core::begin`] (et plus tard
//! `finish_*`) : l'entrée-sortie demandée par un [`Step`] se fait verrou
//! relâché, pour qu'un appel de modèle ou un outil lent ne bloque pas les
//! autres connexions.
//!
//! L'attente longue (`wait_events`) dort sur une `Condvar` partagée par
//! toutes les connexions, réveillée après chaque requête traitée : un agent
//! qui attend une approbation ne consomme rien.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::Core;

/// Tous les combien la limite de durée des tâches est vérifiée.
const WALL_CHECK: Duration = Duration::from_secs(5);
use crate::core::Step;
use crate::identity::{IdentityMode, identify};
use crate::protocol::{Request, Response};

/// Crée la socket (en remplaçant une socket orpheline) et sert pour toujours.
pub fn serve(socket: impl AsRef<Path>, core: Core, mode: IdentityMode) -> anyhow::Result<()> {
    let socket = socket.as_ref();
    if socket.exists() {
        std::fs::remove_file(socket)?;
    }
    let listener = UnixListener::bind(socket)?;
    serve_listener(listener, Arc::new(Mutex::new(core)), mode)
}

/// Sert les connexions de `listener`, un fil par connexion. L'identité de
/// chaque connexion est établie une fois, à l'acceptation.
pub fn serve_listener(
    listener: UnixListener,
    core: Arc<Mutex<Core>>,
    mode: IdentityMode,
) -> anyhow::Result<()> {
    let changed = Arc::new(Condvar::new());
    // La limite de durée par réponse, appliquée même à une tâche qui ne
    // demande plus rien (agent arrêté, attente sans fin).
    {
        let core = Arc::clone(&core);
        let changed = Arc::clone(&changed);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(WALL_CHECK);
                let stopped = lock(&core).enforce_wall_limits();
                // Hubio repasse sur le Home quand c'est le moment (module home).
                let home = lock(&core).home_tick(crate::core::now_ms());
                if let Err(e) = &home {
                    eprintln!("hubiod: Home not refreshed: {e:#}");
                }
                // Hubio names and groups a hub's Web pages once they settle.
                let pages = lock(&core).web_pages_tick(crate::core::now_ms());
                if let Err(e) = &pages {
                    eprintln!("hubiod: Web pages not tidied: {e:#}");
                }
                if !stopped.is_empty()
                    || matches!(home, Ok(Some(_)))
                    || matches!(pages, Ok(Some(_)))
                {
                    changed.notify_all();
                }
            }
        });
    }
    for stream in listener.incoming() {
        // Too many open files, a connection given up: noted, and the core
        // goes on after a short pause (as hubio-modeld does).
        let stream = match stream {
            Ok(stream) => stream,
            Err(e) => {
                eprintln!("hubiod: accept: {e}");
                std::thread::sleep(std::time::Duration::from_millis(100));
                continue;
            }
        };
        let core = Arc::clone(&core);
        let changed = Arc::clone(&changed);
        std::thread::spawn(move || {
            if let Err(e) = handle_connection(stream, &core, &changed, mode) {
                eprintln!("hubiod: connection closed on error: {e}");
            }
        });
    }
    Ok(())
}

fn handle_connection(
    stream: UnixStream,
    core: &Mutex<Core>,
    changed: &Condvar,
    mode: IdentityMode,
) -> anyhow::Result<()> {
    // Un appelant non reconnu garde sa connexion, mais chaque requête reçoit
    // la raison du refus : plus facile à diagnostiquer qu'une socket fermée.
    let peer = identify(&stream, mode).map_err(|e| e.to_string());
    match &peer {
        Ok(peer) if mode == IdentityMode::Peercred => {
            eprintln!("hubiod: connection from {peer:?}");
        }
        Err(e) => eprintln!("hubiod: caller refused: {e}"),
        _ => {}
    }
    let mut writer = stream.try_clone()?;
    for line in BufReader::new(stream).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match (serde_json::from_str::<Request>(&line), &peer) {
            (_, Err(e)) => Response::err(format!("identity: caller refused: {e}")),
            (Ok(request), Ok(peer)) => {
                let mut guard = lock(core);
                let response = match guard.begin(peer, request) {
                    Step::Reply(response) => response,
                    Step::RunTool(ticket) => {
                        // L'outil s'exécute verrou relâché.
                        drop(guard);
                        let outcome = ticket.run();
                        guard = lock(core);
                        guard.finish_tool(ticket, outcome)
                    }
                    Step::RunModel(ticket) => {
                        // L'appel de modèle aussi : il peut durer.
                        drop(guard);
                        let result = ticket.run();
                        guard = lock(core);
                        guard.finish_model(ticket, result)
                    }
                    Step::RunSettings(ticket) => {
                        // Réglage chez hubio-modeld : hors verrou aussi.
                        drop(guard);
                        let outcome = ticket.run();
                        guard = lock(core);
                        guard.finish_settings(ticket, outcome)
                    }
                    Step::RunStore(ticket) => {
                        // Téléchargement et vérification : hors verrou aussi.
                        drop(guard);
                        let outcome = ticket.run();
                        guard = lock(core);
                        guard.finish_store(ticket, outcome)
                    }
                    Step::Wait { wait, deadline } => loop {
                        let (ready, response) = guard.poll_wait(&wait);
                        let now = Instant::now();
                        if ready || now >= deadline {
                            break response;
                        }
                        // `wait_timeout` relâche le verrou pendant l'attente.
                        guard = changed
                            .wait_timeout(guard, deadline - now)
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .0;
                    },
                };
                drop(guard);
                // Un état a peut-être changé : réveiller ceux qui attendent.
                changed.notify_all();
                response
            }
            (Err(e), Ok(_)) => Response::err(format!("unreadable request: {e}")),
        };
        let mut out = serde_json::to_vec(&response)?;
        out.push(b'\n');
        writer.write_all(&out)?;
    }
    Ok(())
}

/// Prend le verrou du cœur. Un fil qui a paniqué en le tenant ne doit pas
/// rendre le démon inutilisable : l'état du cœur reste cohérent entre deux
/// requêtes, on reprend donc la main sur un verrou empoisonné.
fn lock(core: &Mutex<Core>) -> std::sync::MutexGuard<'_, Core> {
    core.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use super::*;
    use crate::audit::AuditLog;
    use crate::client::CoreClient;
    use crate::policy::Policy;

    #[test]
    fn round_trip_over_a_real_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hubio.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let core = Arc::new(Mutex::new(Core::new(
            Policy::default(),
            AuditLog::in_memory(),
        )));
        std::thread::spawn(move || serve_listener(listener, core, IdentityMode::Declared));

        let mut client = CoreClient::connect(&path).unwrap();
        let pong = client.call(&Request::Ping).unwrap();
        assert!(pong.ok);
        assert_eq!(pong.result.unwrap()["pong"], true);
        let bad = client.call(&Request::CancelTask { task: 42 }).unwrap();
        assert!(!bad.ok);
    }

    #[test]
    fn unknown_callers_are_refused_with_a_reason() {
        // Le processus de test n'est ni le shell ni un agent.
        if !Path::new("/proc/self/cgroup").exists() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hubio.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let core = Arc::new(Mutex::new(Core::new(
            Policy::default(),
            AuditLog::in_memory(),
        )));
        std::thread::spawn(move || serve_listener(listener, core, IdentityMode::Peercred));
        let mut client = CoreClient::connect(&path).unwrap();
        let resp = client.call(&Request::Ping).unwrap();
        assert!(!resp.ok);
        assert!(resp.error.unwrap().starts_with("identity"));
    }

    #[test]
    fn a_waiting_agent_wakes_up_when_the_user_answers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hubio.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        let core = Arc::new(Mutex::new(core));
        std::thread::spawn(move || serve_listener(listener, core, IdentityMode::Declared));

        let mut user = CoreClient::connect(&path).unwrap();
        let call = |c: &mut CoreClient, v: serde_json::Value| {
            let r = c.call(&serde_json::from_value(v).unwrap()).unwrap();
            assert!(r.ok, "{:?}", r.error);
            r.result.unwrap()
        };
        let task = call(
            &mut user,
            serde_json::json!({"method": "create_task", "params": {"description": "t", "budget": 5, "agent": "org.hubio.file-sorter"}}),
        )["last"]
            .as_u64()
            .unwrap();

        let agent_path = path.clone();
        let waiter = std::thread::spawn(move || {
            let mut agent = CoreClient::connect(&agent_path).unwrap();
            let start = Instant::now();
            let r = agent
                .call(
                    &serde_json::from_value(
                        serde_json::json!({"method": "wait_events", "params": {
                        "component": "org.hubio.file-sorter", "after": task, "timeout_ms": 10000}}),
                    )
                    .unwrap(),
                )
                .unwrap();
            (r.result.unwrap(), start.elapsed())
        });
        std::thread::sleep(std::time::Duration::from_millis(200));
        call(
            &mut user,
            serde_json::json!({"method": "pause_task", "params": {"task": 1}}),
        );
        let (events, waited) = waiter.join().unwrap();
        assert_eq!(events[0]["kind"], "suspended");
        assert!(waited < std::time::Duration::from_secs(5));
    }
}
