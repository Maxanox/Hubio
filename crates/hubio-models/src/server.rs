//! La boucle du démon : une ligne JSON par requête, une ligne par réponse,
//! comme le protocole du cœur. Un fil (tâche tokio) par connexion.

use std::sync::Arc;

use hubio_protocol::model::ModeldRequest;
use hubio_protocol::protocol::Response;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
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
        .ok_or_else(|| anyhow::anyhow!("compte {name} introuvable"))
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
                eprintln!("hubio-modeld : connexion : {e}");
            }
        });
    }
}

async fn connection(stream: UnixStream, router: Arc<Router>, peers: Peers) -> anyhow::Result<()> {
    if let Peers::Uid(allowed) = peers {
        let uid = stream.peer_cred()?.uid();
        if uid != allowed {
            eprintln!("hubio-modeld : pair refusé (uid {uid})");
            // Lire la requête avant de répondre : fermer avec des données
            // non lues ferait perdre la réponse au client (RST).
            let (read, mut stream) = stream.into_split();
            let _ = BufReader::new(read).lines().next_line().await;
            let mut out = serde_json::to_vec(&Response::err(format!(
                "seul le cœur peut appeler hubio-modeld (uid {uid} refusé)"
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
            Err(e) => Response::err(format!("requête illisible : {e}")),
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
                        "hubio-modeld : nuage réglé : « {} » {} (clé {})",
                        status.provider,
                        status.model,
                        if update.api_key.is_some() {
                            "nouvelle"
                        } else if update.forget_key {
                            "oubliée"
                        } else {
                            "inchangée"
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
            Ok(ModeldRequest::Chat(request)) => match router.chat(&request).await {
                Ok(reply) => {
                    eprintln!(
                        "hubio-modeld : appel {} : {} tokens ({})",
                        request.call,
                        reply.usage.total(),
                        reply.model
                    );
                    Response::ok(reply)
                }
                Err(error) => {
                    eprintln!("hubio-modeld : appel {} : {}", request.call, error.detail);
                    Response {
                        ok: false,
                        error: Some(error.detail.clone()),
                        result: Some(serde_json::to_value(&error)?),
                    }
                }
            },
        };
        let mut out = serde_json::to_vec(&response)?;
        out.push(b'\n');
        write.write_all(&out).await?;
    }
    Ok(())
}
