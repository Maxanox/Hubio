//! Le protocole de `hubio-stored`, le téléchargeur du Store.
//!
//! `hubio-stored` a le réseau et rien d'autre : il va chercher un fichier
//! du registre et le rend tel quel. Il n'est pas de confiance : le cœur
//! vérifie tout ce qu'il rend ([`crate::metadata`]).
//!
//! Une requête par ligne, en JSON : `{"fetch": "<chemin>", "max": N}`.
//! Réponse : une ligne JSON `{"ok": true, "length": L}` suivie de `L`
//! octets, ou `{"ok": false, "not_found": bool, "error": "…"}`.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::ensure;
use serde::{Deserialize, Serialize};

use crate::metadata::Fetch;

#[derive(Debug, Serialize, Deserialize)]
pub struct FetchRequest {
    pub fetch: String,
    pub max: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct FetchHeader {
    pub ok: bool,
    #[serde(default)]
    pub length: u64,
    #[serde(default)]
    pub not_found: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Un chemin du registre : relatif, `[A-Za-z0-9._-]` par segment, ni `.`
/// ni `..`.
pub fn check_path(path: &str) -> anyhow::Result<()> {
    ensure!(
        !path.is_empty()
            && path.len() <= 256
            && path.split('/').all(|seg| {
                !seg.is_empty()
                    && seg != "."
                    && seg != ".."
                    && seg.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+')
                    })
            }),
        "chemin de registre invalide : {path}"
    );
    Ok(())
}

/// Le client du cœur.
pub struct StoredClient {
    pub socket: PathBuf,
    /// Délai pour un fichier entier.
    pub timeout: Duration,
}

impl StoredClient {
    pub fn new(socket: impl AsRef<Path>) -> Self {
        Self {
            socket: socket.as_ref().to_path_buf(),
            timeout: Duration::from_secs(120),
        }
    }
}

impl Fetch for StoredClient {
    fn fetch(&mut self, path: &str, max: u64) -> anyhow::Result<Option<Vec<u8>>> {
        check_path(path)?;
        let stream = UnixStream::connect(&self.socket)
            .map_err(|e| anyhow::anyhow!("hubio-stored injoignable : {e}"))?;
        stream.set_read_timeout(Some(self.timeout))?;
        stream.set_write_timeout(Some(self.timeout))?;
        let mut writer = stream.try_clone()?;
        let mut line = serde_json::to_vec(&FetchRequest {
            fetch: path.into(),
            max,
        })?;
        line.push(b'\n');
        writer.write_all(&line)?;
        let deadline = std::time::Instant::now() + self.timeout;
        let mut reader = BufReader::new(stream);
        // L'en-tête : une ligne bornée, sous le même délai que le fichier.
        let left = |what: &str| {
            deadline
                .checked_duration_since(std::time::Instant::now())
                .filter(|d| !d.is_zero())
                .ok_or_else(|| anyhow::anyhow!("{path} : délai dépassé ({what})"))
        };
        let mut line = Vec::new();
        loop {
            reader.get_ref().set_read_timeout(Some(left("en-tête")?))?;
            let buf = reader.fill_buf()?;
            ensure!(!buf.is_empty(), "hubio-stored a fermé la connexion");
            match buf.iter().position(|&b| b == b'\n') {
                Some(i) => {
                    line.extend_from_slice(&buf[..i]);
                    reader.consume(i + 1);
                    break;
                }
                None => {
                    let n = buf.len();
                    line.extend_from_slice(buf);
                    reader.consume(n);
                }
            }
            ensure!(line.len() <= 4096, "hubio-stored : en-tête trop long");
        }
        let head = String::from_utf8(line)?;
        let header: FetchHeader = serde_json::from_str(&head)
            .map_err(|e| anyhow::anyhow!("hubio-stored : réponse illisible ({e})"))?;
        if !header.ok {
            if header.not_found {
                return Ok(None);
            }
            anyhow::bail!(
                "{path} : {}",
                header.error.unwrap_or_else(|| "erreur inconnue".into())
            );
        }
        ensure!(header.length <= max, "{path} : plus de {max} octets");
        // Un délai pour le fichier entier, pas pour chaque lecture : un
        // téléchargeur qui distille un octet à la fois ne retient pas le cœur.
        let mut bytes = Vec::with_capacity(header.length.min(16 << 20) as usize);
        let mut chunk = vec![0u8; 64 * 1024];
        while (bytes.len() as u64) < header.length {
            reader.get_ref().set_read_timeout(Some(left("contenu")?))?;
            let want = chunk
                .len()
                .min((header.length - bytes.len() as u64) as usize);
            let n = reader.read(&mut chunk[..want])?;
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..n]);
        }
        ensure!(
            bytes.len() as u64 == header.length,
            "{path} : réponse tronquée"
        );
        Ok(Some(bytes))
    }
}

/// Sert une connexion : une requête par ligne, chaque fichier demandé à
/// `fetch` (côté `hubio-stored`, et dans les tests).
pub fn serve_connection(
    stream: UnixStream,
    timeout: Duration,
    mut fetch: impl FnMut(&str, u64) -> anyhow::Result<Option<Vec<u8>>>,
) -> anyhow::Result<()> {
    stream.set_read_timeout(Some(timeout))?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if (&mut reader).take(4096).read_line(&mut line)? == 0 {
            return Ok(());
        }
        let request: FetchRequest = serde_json::from_str(&line)?;
        let result = check_path(&request.fetch).and_then(|()| fetch(&request.fetch, request.max));
        let (header, body) = match result {
            Ok(Some(bytes)) if bytes.len() as u64 <= request.max => (
                FetchHeader {
                    ok: true,
                    length: bytes.len() as u64,
                    ..FetchHeader::default()
                },
                bytes,
            ),
            Ok(Some(_)) => (
                FetchHeader {
                    error: Some(format!("plus de {} octets", request.max)),
                    ..FetchHeader::default()
                },
                Vec::new(),
            ),
            Ok(None) => (
                FetchHeader {
                    not_found: true,
                    ..FetchHeader::default()
                },
                Vec::new(),
            ),
            Err(e) => (
                FetchHeader {
                    error: Some(format!("{e:#}")),
                    ..FetchHeader::default()
                },
                Vec::new(),
            ),
        };
        let mut head = serde_json::to_vec(&header)?;
        head.push(b'\n');
        writer.write_all(&head)?;
        writer.write_all(&body)?;
    }
}

/// Sert un registre en dossier sur `socket`, dans un fil à part (tests,
/// démonstration). Rend aussitôt.
pub fn spawn_dir_server(socket: &Path, dir: PathBuf) -> anyhow::Result<()> {
    let _ = std::fs::remove_file(socket);
    let listener = std::os::unix::net::UnixListener::bind(socket)?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let dir = dir.clone();
            std::thread::spawn(move || {
                let mut f = crate::DirFetcher(dir);
                let _ = serve_connection(stream, Duration::from_secs(30), |p, m| f.fetch(p, m));
            });
        }
    });
    Ok(())
}
