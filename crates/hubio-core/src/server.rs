//! Serveur : socket Unix, une ligne JSON par requête, un fil par connexion.
//!
//! Le verrou du cœur n'est tenu que pendant [`Core::begin`] (et plus tard
//! `finish_*`) : l'entrée-sortie demandée par un [`Step`] se fait verrou
//! relâché, pour qu'un appel de modèle ou un outil lent ne bloque pas les
//! autres connexions.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::Core;
use crate::core::Step;
use crate::protocol::{Request, Response};

/// Crée la socket (en remplaçant une socket orpheline) et sert pour toujours.
pub fn serve(socket: impl AsRef<Path>, core: Core) -> anyhow::Result<()> {
    let socket = socket.as_ref();
    if socket.exists() {
        std::fs::remove_file(socket)?;
    }
    let listener = UnixListener::bind(socket)?;
    serve_listener(listener, Arc::new(Mutex::new(core)))
}

pub fn serve_listener(listener: UnixListener, core: Arc<Mutex<Core>>) -> anyhow::Result<()> {
    for stream in listener.incoming() {
        let stream = stream?;
        let core = Arc::clone(&core);
        std::thread::spawn(move || {
            if let Err(e) = handle_connection(stream, &core) {
                eprintln!("hubiod : connexion fermée sur erreur : {e}");
            }
        });
    }
    Ok(())
}

fn handle_connection(stream: UnixStream, core: &Mutex<Core>) -> anyhow::Result<()> {
    let mut writer = stream.try_clone()?;
    for line in BufReader::new(stream).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Request>(&line) {
            Ok(request) => {
                // Le verrou est relâché à la fin de cette instruction.
                let step = lock(core).begin(request);
                match step {
                    Step::Reply(response) => response,
                }
            }
            Err(e) => Response::err(format!("requête illisible : {e}")),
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
        std::thread::spawn(move || serve_listener(listener, core));

        let mut client = CoreClient::connect(&path).unwrap();
        let pong = client.call(&Request::Ping).unwrap();
        assert!(pong.ok);
        assert_eq!(pong.result.unwrap()["pong"], true);
        let bad = client.call(&Request::CancelTask { task: 42 }).unwrap();
        assert!(!bad.ok);
    }
}
