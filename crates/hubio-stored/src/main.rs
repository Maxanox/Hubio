//! `hubio-stored` : le téléchargeur du Store.
//!
//! ```text
//! hubio-stored --socket CHEMIN --registry https://hôte/chemin/ | file:/dossier
//! ```
//!
//! Il va chercher les fichiers du registre que le cœur lui demande et les
//! rend tels quels (protocole : `hubio_registry::stored`). Il n'est pas de
//! confiance : le cœur vérifie signatures, versions, longueurs et
//! empreintes. Il n'a ni clé, ni accès aux composants, ni droit d'installer.
//! Il ne parle qu'à l'adresse du registre (plus ses redirections HTTPS).

use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use bytes::Bytes;
use http_body_util::{BodyExt, Empty};
use hubio_registry::stored::check_path;
use hyper_util::rt::TokioIo;

/// Délai pour un fichier entier.
const TIMEOUT: Duration = Duration::from_secs(120);
const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone)]
enum Registry {
    Dir(PathBuf),
    Https {
        host: String,
        port: u16,
        base: String,
    },
}

/// Une adresse `https://hôte[:port]/chemin/`.
fn parse_https(url: &str) -> anyhow::Result<(String, u16, String)> {
    let rest = url
        .strip_prefix("https://")
        .with_context(|| format!("{url} : seulement https://"))?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    ensure!(
        !authority.is_empty() && !authority.contains('@'),
        "{url} : hôte invalide"
    );
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse().context("port invalide")?),
        None => (authority.to_string(), 443),
    };
    Ok((host, port, format!("/{path}")))
}

impl Registry {
    fn parse(text: &str) -> anyhow::Result<Self> {
        if let Some(dir) = text.strip_prefix("file:") {
            return Ok(Self::Dir(dir.into()));
        }
        let (host, port, mut base) = parse_https(text)?;
        if !base.ends_with('/') {
            base.push('/');
        }
        Ok(Self::Https { host, port, base })
    }

    fn fetch(&self, path: &str, max: u64) -> anyhow::Result<Option<Vec<u8>>> {
        check_path(path)?;
        match self {
            Self::Dir(dir) => hubio_registry::Fetch::fetch(
                &mut hubio_registry::DirFetcher(dir.clone()),
                path,
                max,
            ),
            Self::Https { host, port, base } => {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                runtime.block_on(async {
                    tokio::time::timeout(
                        TIMEOUT,
                        get(host.clone(), *port, format!("{base}{path}"), max),
                    )
                    .await
                    .map_err(|_| anyhow::anyhow!("{path} : délai dépassé"))?
                })
            }
        }
    }
}

fn tls_config() -> anyhow::Result<std::sync::Arc<rustls::ClientConfig>> {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    Ok(std::sync::Arc::new(
        rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth(),
    ))
}

/// GET en HTTPS, au plus `max` octets, en suivant les redirections HTTPS.
async fn get(
    mut host: String,
    mut port: u16,
    mut path: String,
    max: u64,
) -> anyhow::Result<Option<Vec<u8>>> {
    let config = tls_config()?;
    for _ in 0..=MAX_REDIRECTS {
        let tcp = tokio::net::TcpStream::connect((host.as_str(), port))
            .await
            .with_context(|| format!("{host} injoignable"))?;
        let name = rustls::pki_types::ServerName::try_from(host.clone())?;
        let tls = tokio_rustls::TlsConnector::from(config.clone())
            .connect(name, tcp)
            .await
            .with_context(|| format!("TLS avec {host}"))?;
        let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls)).await?;
        tokio::spawn(conn);
        let authority = if port == 443 {
            host.clone()
        } else {
            format!("{host}:{port}")
        };
        let request = hyper::Request::get(path.as_str())
            .header("host", authority)
            .header("user-agent", "hubio-stored")
            .body(Empty::<Bytes>::new())?;
        let response = sender.send_request(request).await?;
        let status = response.status().as_u16();
        if (300..400).contains(&status) {
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .context("redirection sans adresse")?
                .to_string();
            if location.starts_with('/') {
                path = location;
            } else {
                (host, port, path) = parse_https(&location)?;
                // Pas de détour vers la machine ou le réseau local.
                ensure!(
                    host != "localhost"
                        && host.parse::<std::net::IpAddr>().is_err()
                        && !host.starts_with('['),
                    "redirection refusée vers {host}"
                );
            }
            continue;
        }
        if status == 404 {
            return Ok(None);
        }
        ensure!(status == 200, "le registre répond {status}");
        let mut body = response.into_body();
        let mut out = Vec::new();
        while let Some(frame) = body.frame().await {
            if let Ok(data) = frame?.into_data() {
                out.extend_from_slice(&data);
                ensure!(out.len() as u64 <= max, "plus de {max} octets");
            }
        }
        return Ok(Some(out));
    }
    bail!("trop de redirections")
}

fn serve(registry: &Registry, stream: UnixStream) -> anyhow::Result<()> {
    hubio_registry::stored::serve_connection(stream, TIMEOUT, |path, max| registry.fetch(path, max))
}

fn main() -> anyhow::Result<()> {
    let mut socket: Option<PathBuf> = None;
    let mut registry: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .with_context(|| format!("{arg} attend une valeur"))
        };
        match arg.as_str() {
            "--socket" => socket = Some(value()?.into()),
            "--registry" => registry = Some(value()?),
            "-h" | "--help" => {
                println!(
                    "hubio-stored --socket CHEMIN --registry https://hôte/chemin/|file:/dossier"
                );
                return Ok(());
            }
            other => bail!("argument inconnu : {other}"),
        }
    }
    let socket = socket.context("--socket est obligatoire")?;
    let registry = Registry::parse(&registry.context("--registry est obligatoire")?)?;
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).with_context(|| format!("{}", socket.display()))?;
    eprintln!(
        "hubio-stored : à l'écoute sur {} ({registry:?})",
        socket.display()
    );
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let registry = registry.clone();
        std::thread::spawn(move || {
            if let Err(e) = serve(&registry, stream) {
                eprintln!("hubio-stored : {e:#}");
            }
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresses() {
        assert_eq!(
            parse_https("https://r.example/hubio/").unwrap(),
            ("r.example".into(), 443, "/hubio/".into())
        );
        assert_eq!(
            parse_https("https://r.example:8443").unwrap(),
            ("r.example".into(), 8443, "/".into())
        );
        assert!(parse_https("http://r.example/").is_err());
        assert!(parse_https("https://u@r.example/").is_err());
        assert!(Registry::parse("ftp://x").is_err());
    }

    #[test]
    fn sert_un_dossier() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("timestamp.json"), b"abc").unwrap();
        let sock = dir.path().join("s.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let registry = Registry::Dir(dir.path().into());
        std::thread::spawn(move || {
            for s in listener.incoming() {
                let r = registry.clone();
                std::thread::spawn(move || serve(&r, s.unwrap()));
            }
        });
        let mut client = hubio_registry::stored::StoredClient::new(&sock);
        use hubio_registry::Fetch;
        assert_eq!(client.fetch("timestamp.json", 10).unwrap().unwrap(), b"abc");
        assert!(client.fetch("absent.json", 10).unwrap().is_none());
        assert!(client.fetch("timestamp.json", 2).is_err());
        assert!(client.fetch("../etc/passwd", 10).is_err());
    }
}
