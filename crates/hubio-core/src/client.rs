//! Client synchrone pour parler au cœur.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

use crate::protocol::{Request, Response};

/// Emplacement par défaut de la socket du cœur.
pub fn default_socket() -> std::path::PathBuf {
    std::env::var_os("HUBIO_SOCKET")
        .map(Into::into)
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(|d| Path::new(&d).join("hubio.sock")))
        .unwrap_or_else(|| "/tmp/hubio.sock".into())
}

pub struct CoreClient {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl CoreClient {
    pub fn connect(socket: impl AsRef<Path>) -> anyhow::Result<Self> {
        let stream = UnixStream::connect(socket)?;
        Ok(Self {
            writer: stream.try_clone()?,
            reader: BufReader::new(stream),
        })
    }

    pub fn call(&mut self, request: &Request) -> anyhow::Result<Response> {
        let mut line = serde_json::to_vec(request)?;
        line.push(b'\n');
        self.writer.write_all(&line)?;
        let mut answer = String::new();
        anyhow::ensure!(
            self.reader.read_line(&mut answer)? > 0,
            "le cœur a fermé la connexion"
        );
        Ok(serde_json::from_str(&answer)?)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::Core;
    use crate::audit::AuditLog;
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
        std::thread::spawn(move || crate::server::serve_listener(listener, core));

        let mut client = CoreClient::connect(&path).unwrap();
        let pong = client.call(&Request::Ping).unwrap();
        assert!(pong.ok);
        assert_eq!(pong.result.unwrap()["pong"], true);
        let bad = client.call(&Request::CancelTask { task: 42 }).unwrap();
        assert!(!bad.ok);
    }
}
