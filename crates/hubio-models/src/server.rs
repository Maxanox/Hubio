//! La boucle du démon : une ligne JSON par requête, une ligne par réponse,
//! comme le protocole du cœur. Un fil (tâche tokio) par connexion.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;

use hubio_protocol::model::{ChatReply, ChatRequest, Delta, ModelError, ModeldRequest};
use hubio_protocol::protocol::Response;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

use crate::Router;

/// Qui a le droit de parler au démon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Peers {
    /// Mode développement : tout le monde.
    Any,
    /// Le compte du cœur seulement (vérifié par SO_PEERCRED).
    Uid(u32),
}

/// L'uid d'un compte, lu dans `/etc/passwd`.
pub fn account_uid(name: &str) -> anyhow::Result<u32> {
    let passwd = std::fs::read_to_string("/etc/passwd")?;
    passwd
        .lines()
        .filter_map(|l| {
            let mut f = l.split(':');
            Some((f.next()?, f.nth(1)?))
        })
        .find(|(n, _)| *n == name)
        .and_then(|(_, uid)| uid.parse().ok())
        .ok_or_else(|| anyhow::anyhow!("account {name} not found"))
}

/// Sert les connexions jusqu'à l'arrêt du processus.
pub async fn serve(
    listener: UnixListener,
    router: Arc<Router>,
    peers: Peers,
) -> anyhow::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let router = router.clone();
        tokio::spawn(async move {
            if let Err(e) = connection(stream, router, peers).await {
                eprintln!("hubio-modeld: connection: {e}");
            }
        });
    }
}

/// Lie la socket (lisible par tous : le contrôle d'accès se fait par
/// SO_PEERCRED), après avoir effacé une socket laissée par un ancien démon.
pub fn bind(socket: &Path) -> anyhow::Result<UnixListener> {
    let _ = std::fs::remove_file(socket);
    let listener =
        UnixListener::bind(socket).with_context(|| format!("socket {}", socket.display()))?;
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o666))?;
    Ok(listener)
}

/// Comme [`serve`], avec la socket liée par [`bind`] à un chemin que le démon surveille : si le
/// fichier de la socket disparaît (effacé par un autre processus, par
/// exemple une seconde démo lancée puis arrêtée), le démon en recrée une au
/// même endroit au lieu de rester vivant mais injoignable. Une socket
/// recréée par un autre processus n'est pas touchée.
pub async fn serve_path(
    mut listener: UnixListener,
    socket: PathBuf,
    router: Arc<Router>,
    peers: Peers,
) -> anyhow::Result<()> {
    let mut check =
        tokio::time::interval_at(tokio::time::Instant::now() + SOCKET_CHECK, SOCKET_CHECK);
    check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                // Une erreur d'accept (trop de fichiers ouverts, connexion
                // abandonnée) ne doit pas arrêter le démon : on la note et on
                // continue, après une courte pause.
                let stream = match accepted {
                    Ok((stream, _)) => stream,
                    Err(e) => {
                        eprintln!("hubio-modeld: accept: {e}");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                };
                let router = router.clone();
                tokio::spawn(async move {
                    if let Err(e) = connection(stream, router, peers).await {
                        eprintln!("hubio-modeld: connection: {e}");
                    }
                });
            }
            _ = check.tick() => {
                if matches!(std::fs::symlink_metadata(&socket), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
                    eprintln!("hubio-modeld: socket {} removed by someone else: recreated", socket.display());
                    listener = bind(&socket)?;
                }
            }
        }
    }
}

/// Tous les combien le démon vérifie que sa socket existe encore.
const SOCKET_CHECK: Duration = Duration::from_secs(2);

/// How much of a refused caller's request is read.
const REFUSED_REQUEST: u64 = 64 * 1024;

/// The response line of a model call, and its line in the log.
fn answer(
    request: &ChatRequest,
    result: Result<ChatReply, ModelError>,
) -> anyhow::Result<Response> {
    Ok(match result {
        Ok(reply) => {
            eprintln!(
                "hubio-modeld: call {}: {} tokens ({})",
                request.call,
                reply.usage.total(),
                reply.model
            );
            Response::ok(reply)
        }
        Err(error) => {
            eprintln!("hubio-modeld: call {}: {}", request.call, error.detail);
            Response {
                ok: false,
                error: Some(error.detail.clone()),
                result: Some(serde_json::to_value(&error)?),
            }
        }
    })
}

async fn connection(stream: UnixStream, router: Arc<Router>, peers: Peers) -> anyhow::Result<()> {
    if let Peers::Uid(allowed) = peers {
        let uid = stream.peer_cred()?.uid();
        if uid != allowed {
            eprintln!("hubio-modeld: peer refused (uid {uid})");
            // Lire la requête avant de répondre : fermer avec des données
            // non lues ferait perdre la réponse au client (RST).
            let (read, mut stream) = stream.into_split();
            // Nothing it sends is used: no more than this is kept.
            let _ = BufReader::new(read.take(REFUSED_REQUEST))
                .lines()
                .next_line()
                .await;
            let mut out = serde_json::to_vec(&Response::err(format!(
                "only the core can call hubio-modeld (uid {uid} refused)"
            )))?;
            out.push(b'\n');
            stream.write_all(&out).await?;
            return Ok(());
        }
    }
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    while let Some(line) = lines.next_line().await? {
        let response = match serde_json::from_str::<ModeldRequest>(&line) {
            Err(e) => Response::err(format!("unreadable request: {e}")),
            Ok(ModeldRequest::ListModels) => Response::ok(router.models()),
            Ok(ModeldRequest::Count(request)) => Response::ok(router.count(&request)),
            Ok(ModeldRequest::GetCloud) => match router.cloud_status() {
                Ok(status) => Response::ok(status),
                Err(e) => Response::err(e.to_string()),
            },
            Ok(ModeldRequest::SetCloud(update)) => match router.set_cloud(&update) {
                Ok(status) => {
                    // Jamais la clé : le fournisseur, le modèle, ce qui a changé.
                    eprintln!(
                        "hubio-modeld: cloud set: “{}” {} (key {})",
                        status.provider,
                        status.model,
                        if update.api_key.is_some() {
                            "new"
                        } else if update.forget_key {
                            "forgotten"
                        } else {
                            "unchanged"
                        }
                    );
                    Response::ok(status)
                }
                Err(e) => Response::err(e.to_string()),
            },
            Ok(ModeldRequest::TestCloud) => match router.test_cloud().await {
                Ok(result) => Response::ok(result),
                Err(e) => Response::err(e.detail),
            },
            Ok(ModeldRequest::Chat(request)) => answer(&request, router.chat(&request).await)?,
            Ok(ModeldRequest::ChatStream(request)) => {
                let (deltas, mut pieces) = tokio::sync::mpsc::unbounded_channel();
                let call = router.chat_stream(&request, deltas);
                tokio::pin!(call);
                let result = loop {
                    tokio::select! {
                        // The pieces first: none is left behind the answer.
                        biased;
                        Some(mut piece) = pieces.recv() => {
                            while let Ok(more) = pieces.try_recv() {
                                piece.push_str(&more);
                            }
                            let mut out = serde_json::to_vec(&Delta { delta: piece })?;
                            out.push(b'\n');
                            write.write_all(&out).await?;
                        }
                        result = &mut call => break result,
                    }
                };
                answer(&request, result)?
            }
        };
        let mut out = serde_json::to_vec(&response)?;
        out.push(b'\n');
        write.write_all(&out).await?;
    }
    Ok(())
}
