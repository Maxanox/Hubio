//! La socket de hubio-webd : une requête JSON par ligne, une réponse par
//! ligne. Seul le cœur s'y connecte (l'unité systemd ne l'ouvre qu'à lui).

use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

use crate::{ImageRequest, ReadRequest, SearchRequest};

/// Taille maximale d'une requête.
const MAX_REQUEST: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
enum Call {
    Ping,
    Search(SearchRequest),
    Read(ReadRequest),
    FetchImage(ImageRequest),
}

/// Répond à une requête (une ligne JSON).
pub async fn answer(line: &str) -> Value {
    let call: Call = match serde_json::from_str(line) {
        Ok(c) => c,
        Err(e) => return json!({"ok": false, "error": format!("bad request: {e}")}),
    };
    match call {
        Call::Ping => json!({"ok": true, "result": "pong"}),
        Call::Search(r) => {
            if r.query.trim().is_empty() {
                return json!({"ok": false, "error": "empty query"});
            }
            if r.engines.is_empty() {
                return json!({"ok": false, "error": "no search engine chosen"});
            }
            let result = crate::search(&r).await;
            eprintln!(
                "hubio-webd: search via {} ({} result(s), {} engine(s) failed)",
                result.engine.map(|e| e.id()).unwrap_or("none"),
                result.results.len(),
                result.tried.len()
            );
            json!({"ok": true, "result": result})
        }
        Call::Read(r) => match crate::read(&r).await {
            Ok(page) => {
                eprintln!(
                    "hubio-webd: read {} ({} chars)",
                    url::Url::parse(&page.url)
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_owned))
                        .unwrap_or_default(),
                    page.text.chars().count()
                );
                json!({"ok": true, "result": page})
            }
            Err(e) => json!({"ok": false, "error": e}),
        },
        Call::FetchImage(r) => match crate::fetch_image(&r).await {
            Ok(image) => {
                eprintln!(
                    "hubio-webd: picture from {}",
                    url::Url::parse(&r.url)
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_owned))
                        .unwrap_or_default()
                );
                json!({"ok": true, "result": image})
            }
            Err(e) => json!({"ok": false, "error": e}),
        },
    }
}

async fn serve_one(stream: UnixStream) {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read.take(MAX_REQUEST as u64 * 16)).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let reply = if line.len() > MAX_REQUEST {
            json!({"ok": false, "error": "request too large"})
        } else {
            answer(&line).await
        };
        let mut out = reply.to_string();
        out.push('\n');
        if write.write_all(out.as_bytes()).await.is_err() {
            break;
        }
    }
}

use tokio::io::AsyncReadExt as _;

/// Écoute sur `socket` jusqu'à SIGTERM ou Ctrl+C.
pub async fn serve(socket: &Path) -> anyhow::Result<()> {
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket)?;
    eprintln!("hubio-webd: listening on {}", socket.display());
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, _)) => {
                        tokio::spawn(serve_one(stream));
                    }
                    // Trop de fichiers ouverts, par exemple : on attend un
                    // peu plutôt que d'arrêter le service.
                    Err(e) => {
                        eprintln!("hubio-webd: accept: {e}");
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    }
                }
            }
            _ = tokio::signal::ctrl_c() => break,
            _ = term.recv() => break,
        }
    }
    let _ = std::fs::remove_file(socket);
    Ok(())
}
