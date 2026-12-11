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
            "the core closed the connection"
        );
        Ok(serde_json::from_str(&answer)?)
    }
}
