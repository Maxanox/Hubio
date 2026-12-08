//! Serveur : socket Unix, une ligne JSON par requête, un fil par connexion.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::Core;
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
            Ok(request) => core.lock().expect("verrou du cœur").handle(request),
            Err(e) => Response::err(format!("requête illisible : {e}")),
        };
        let mut out = serde_json::to_vec(&response)?;
        out.push(b'\n');
        writer.write_all(&out)?;
    }
    Ok(())
}
