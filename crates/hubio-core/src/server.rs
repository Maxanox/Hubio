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

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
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

/// The largest request read: a whole file saved by an app, or a long
/// conversation, fits; a line without end can't fill the memory.
const MAX_REQUEST: u64 = 32 * 1024 * 1024;

/// How many connections one caller may keep open. Counted per caller, so an
/// agent that opens too many can't lock the user out.
const MAX_CONNECTIONS: usize = 256;

type Connections = Arc<Mutex<HashMap<String, usize>>>;

/// A caller's open connection, given back when it closes.
struct Slot {
    open: Connections,
    caller: String,
}

impl Slot {
    /// `None` when `caller` already has `max` open connections.
    fn take(open: &Connections, caller: String, max: usize) -> Option<Self> {
        let mut counts = open
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let count = counts.entry(caller.clone()).or_default();
        if *count >= max {
            return None;
        }
        *count += 1;
        Some(Self {
            open: Arc::clone(open),
            caller,
        })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut counts = self
            .open
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(count) = counts.get_mut(&self.caller) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&self.caller);
            }
        }
    }
}

/// Reads the next line, `None` at the end; an error past `max` bytes.
fn read_request(reader: &mut impl BufRead, max: u64) -> std::io::Result<Option<String>> {
    let mut line = String::new();
    if reader.by_ref().take(max + 1).read_line(&mut line)? == 0 {
        return Ok(None);
    }
    if line.len() as u64 > max {
        return Err(std::io::Error::other(format!(
            "request too large (more than {max} bytes)"
        )));
    }
    Ok(Some(line))
}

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
                // Hubio composes the overview of the hub one is looking at.
                let board = lock(&core).board_tick(crate::core::now_ms());
                if let Err(e) = &board {
                    eprintln!("hubiod: overview not composed: {e:#}");
                }
                // What is due in the agenda: routines, events over.
                let agenda = lock(&core).agenda_tick(crate::core::now_ms());
                if let Err(e) = &agenda {
                    eprintln!("hubiod: agenda not kept: {e:#}");
                }
                let idle = lock(&core).close_idle_works(crate::core::now_ms());
                if !stopped.is_empty()
                    || !idle.is_empty()
                    || matches!(agenda, Ok(true))
                    || matches!(home, Ok(Some(_)))
                    || matches!(pages, Ok(Some(_)))
                    || matches!(board, Ok(Some(_)))
                {
                    changed.notify_all();
                }
            }
        });
    }
    // The calendars the user has elsewhere: read in their own thread, the
    // network never holds the core.
    {
        let core = Arc::clone(&core);
        let changed = Arc::clone(&changed);
        std::thread::spawn(move || {
            loop {
                if crate::calendars::read_due(&core) {
                    changed.notify_all();
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        });
    }
    let open = Connections::default();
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
        let open = Arc::clone(&open);
        std::thread::spawn(move || {
            if let Err(e) = handle_connection(stream, &core, &changed, mode, &open) {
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
    open: &Connections,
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
    let caller = peer
        .as_ref()
        .map_or_else(|_| "refused".to_owned(), |p| format!("{p:?}"));
    let slot = Slot::take(open, caller, MAX_CONNECTIONS);
    let mut writer = stream.try_clone()?;
    if slot.is_none() {
        // Closed at once, or idle connections would still add up. Its
        // request is read first, briefly: closing on unread data would lose
        // the answer.
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        let _ = read_request(&mut BufReader::new(stream), 64 * 1024);
        let mut out = serde_json::to_vec(&Response::err(format!(
            "too many open connections (more than {MAX_CONNECTIONS})"
        )))?;
        out.push(b'\n');
        writer.write_all(&out)?;
        return Ok(());
    }
    let mut reader = BufReader::new(stream);
    loop {
        let line = match read_request(&mut reader, MAX_REQUEST) {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(e) => {
                // The rest of the line can't be told from a new request:
                // say why, and close.
                let mut out = serde_json::to_vec(&Response::err(e.to_string()))?;
                out.push(b'\n');
                let _ = writer.write_all(&out);
                return Err(e.into());
            }
        };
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
                        let result = ticket.run(&|| changed.notify_all());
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
                    Step::Work(work) => {
                        // A large file, a long copy: nobody waits for them.
                        drop(guard);
                        let conclude = work.run();
                        guard = lock(core);
                        conclude(&mut guard)
                    }
                    Step::RunUpdate(ticket) => {
                        drop(guard);
                        let response = ticket.run();
                        guard = lock(core);
                        response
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
    fn a_request_without_end_is_refused() {
        let mut short = std::io::Cursor::new(b"{}\nmore".to_vec());
        assert_eq!(read_request(&mut short, 4).unwrap().unwrap(), "{}\n");
        assert_eq!(read_request(&mut short, 4).unwrap().unwrap(), "more");
        assert!(read_request(&mut short, 4).unwrap().is_none());
        let mut long = std::io::Cursor::new(vec![b'a'; 100]);
        assert!(read_request(&mut long, 4).is_err());
    }

    #[test]
    fn one_caller_cannot_take_the_connections_of_another() {
        let open = Connections::default();
        let first = Slot::take(&open, "agent".into(), 1).unwrap();
        assert!(Slot::take(&open, "agent".into(), 1).is_none());
        assert!(Slot::take(&open, "user".into(), 1).is_some());
        drop(first);
        assert!(Slot::take(&open, "agent".into(), 1).is_some());
    }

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
