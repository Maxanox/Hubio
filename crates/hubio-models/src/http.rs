//! HTTP towards the model providers: where a provider listens
//! ([`Endpoint`]), one POST ([`post`]), and how a refusal reads
//! ([`refusal`]). Shared by every provider of this crate, so that the TLS
//! roots and the rules about where a key may go are written once.

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::header::{CONTENT_TYPE, HOST, HeaderMap, HeaderValue};
use hyper::{Request, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::Value;

use crate::ModelError;

/// The host (an IPv6 address keeps its brackets) and port of an address.
fn host_and_port<'a>(text: &str, rest: &'a str, default: u16) -> anyhow::Result<(&'a str, u16)> {
    let rest = rest.trim_end_matches('/');
    let (host, port) = match rest.rsplit_once(':') {
        // The last colon of `[::1]` isn't followed by a port.
        Some((host, port)) if !port.ends_with(']') => (
            host,
            port.parse()
                .map_err(|_| anyhow::anyhow!("endpoint “{text}”: invalid port"))?,
        ),
        _ => (rest, default),
    };
    anyhow::ensure!(
        !host.is_empty() && !host.contains(['/', '@']),
        "endpoint “{text}”: only http://host:port or https://host[:port]"
    );
    Ok((host, port))
}

/// Où joindre le fournisseur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    Unix(std::path::PathBuf),
    /// `hôte:port`.
    Tcp(String),
    /// HTTPS : le nom (vérifié dans le certificat) et le port.
    Https {
        host: String,
        port: u16,
    },
}

impl Endpoint {
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        if let Some(path) = text.strip_prefix("unix:") {
            Ok(Self::Unix(path.into()))
        } else if let Some(rest) = text.strip_prefix("http://") {
            let (host, port) = host_and_port(text, rest, 80)?;
            Ok(Self::Tcp(format!("{host}:{port}")))
        } else if let Some(rest) = text.strip_prefix("https://") {
            let (host, port) = host_and_port(text, rest, 443)?;
            Ok(Self::Https {
                // A certificate names an IPv6 address without brackets.
                host: host.trim_matches(['[', ']']).to_owned(),
                port,
            })
        } else {
            anyhow::bail!("endpoint “{text}”: unix:/path, http://host:port or https://host")
        }
    }

    /// L'en-tête `Host` : le nom, et le port s'il n'est pas celui par défaut.
    pub(crate) fn host(&self) -> String {
        match self {
            Self::Unix(_) => "localhost".into(),
            Self::Tcp(host) => host.clone(),
            Self::Https { host, port } => {
                let host = if host.contains(':') {
                    format!("[{host}]")
                } else {
                    host.clone()
                };
                if *port == 443 {
                    host
                } else {
                    format!("{host}:{port}")
                }
            }
        }
    }

    /// Une clé peut-elle passer par là ? HTTPS, socket Unix, ou HTTP vers
    /// cette machine seulement (`localhost` ou une adresse de bouclage).
    pub(crate) fn is_private_channel(&self) -> bool {
        match self {
            Self::Unix(_) | Self::Https { .. } => true,
            Self::Tcp(hostport) => {
                let host = hostport
                    .rsplit_once(':')
                    .map_or(hostport.as_str(), |(h, _)| h)
                    .trim_start_matches('[')
                    .trim_end_matches(']');
                host == "localhost"
                    || host
                        .parse::<std::net::IpAddr>()
                        .is_ok_and(|ip| ip.is_loopback())
            }
        }
    }
}

/// La configuration TLS du client : racines de Mozilla (webpki-roots),
/// fournisseur cryptographique aws-lc-rs nommé explicitement (pas de choix
/// implicite au niveau du processus), TLS 1.2 et 1.3.
fn tls_config() -> anyhow::Result<std::sync::Arc<rustls::ClientConfig>> {
    static CONFIG: std::sync::OnceLock<std::sync::Arc<rustls::ClientConfig>> =
        std::sync::OnceLock::new();
    if let Some(config) = CONFIG.get() {
        return Ok(config.clone());
    }
    let mut roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    // Une autorité de plus, seulement si SSL_CERT_FILE la nomme (machine de
    // développement derrière un proxy qui re-chiffre, par exemple). L'image
    // ne la pose pas : hubio-modeld n'y garde que les racines de Mozilla.
    if let Some(path) = std::env::var_os("SSL_CERT_FILE").filter(|p| !p.is_empty()) {
        let added = extra_roots(&mut roots, std::path::Path::new(&path))?;
        eprintln!(
            "hubio-modeld: {added} extra root certificate(s) from SSL_CERT_FILE ({})",
            std::path::Path::new(&path).display()
        );
    }
    let config = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(CONFIG.get_or_init(|| std::sync::Arc::new(config)).clone())
}

/// Ajoute aux racines les certificats PEM d'un fichier ; rend leur nombre.
fn extra_roots(roots: &mut rustls::RootCertStore, path: &std::path::Path) -> anyhow::Result<usize> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let certs = CertificateDer::pem_file_iter(path)
        .map_err(|e| anyhow::anyhow!("SSL_CERT_FILE {}: {e}", path.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| anyhow::anyhow!("SSL_CERT_FILE {}: {e}", path.display()))?;
    let (added, _ignored) = roots.add_parsable_certificates(certs);
    Ok(added)
}

/// One POST of a JSON body, and the whole answer. `who` names the provider
/// in errors; `on_data` sees the body of a success as it arrives. Never
/// follows a redirect: a key only goes to `endpoint`.
pub(crate) async fn post_live(
    endpoint: &Endpoint,
    who: &str,
    path: &str,
    headers: HeaderMap,
    body: Vec<u8>,
    on_data: &mut (dyn FnMut(&[u8]) + Send),
) -> Result<(StatusCode, HeaderMap, Bytes), ModelError> {
    let response = open(endpoint, who, path, headers, body).await?;
    let (head, mut body) = response.into_parts();
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        if let Some(data) = frame.map_err(lost)?.data_ref() {
            if head.status.is_success() {
                on_data(data);
            }
            bytes.extend_from_slice(data);
        }
    }
    Ok((head.status, head.headers, Bytes::from(bytes)))
}

fn lost(e: hyper::Error) -> ModelError {
    ModelError {
        retryable: true,
        sent: true,
        ..ModelError::before_send(format!("exchange interrupted: {e}"))
    }
}

/// The same, with the body still to be read. Dropping it ends the exchange.
pub(crate) async fn open(
    endpoint: &Endpoint,
    who: &str,
    path: &str,
    headers: HeaderMap,
    body: Vec<u8>,
) -> Result<hyper::Response<Incoming>, ModelError> {
    let unreachable = |e: std::io::Error| ModelError {
        retryable: true,
        detail: format!("{} ({}) unreachable: {e}", who, endpoint.host()),
        sent: false,
        usage: None,
        context_exceeded: false,
        quota: false,
        fallback: false,
    };
    let mut request = Request::post(path)
        .body(Full::new(Bytes::from(body)))
        .map_err(|e| ModelError::before_send(e.to_string()))?;
    *request.headers_mut() = headers;
    let host = HeaderValue::from_str(&endpoint.host())
        .map_err(|e| ModelError::before_send(e.to_string()))?;
    request.headers_mut().insert(HOST, host);
    request
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    macro_rules! send {
        ($stream:expr) => {{
            let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new($stream))
                .await
                .map_err(|e| ModelError {
                    retryable: true,
                    detail: format!("HTTP handshake: {e}"),
                    sent: false,
                    usage: None,
                    context_exceeded: false,
                    quota: false,
                    fallback: false,
                })?;
            tokio::spawn(conn);
            sender.send_request(request).await.map_err(lost)?
        }};
    }
    Ok(match endpoint {
        Endpoint::Unix(path) => {
            send!(
                tokio::net::UnixStream::connect(path)
                    .await
                    .map_err(unreachable)?
            )
        }
        Endpoint::Tcp(host) => {
            send!(
                tokio::net::TcpStream::connect(host)
                    .await
                    .map_err(unreachable)?
            )
        }
        Endpoint::Https { host, port } => {
            let tcp = tokio::net::TcpStream::connect((host.as_str(), *port))
                .await
                .map_err(unreachable)?;
            let config = tls_config().map_err(|e| ModelError::before_send(e.to_string()))?;
            let name = rustls::pki_types::ServerName::try_from(host.clone())
                .map_err(|e| ModelError::before_send(format!("host name {host}: {e}")))?;
            let tls = tokio_rustls::TlsConnector::from(config)
                .connect(name, tcp)
                .await
                .map_err(|e| ModelError {
                    retryable: true,
                    detail: format!("TLS with {host}: {e}"),
                    sent: false,
                    usage: None,
                    context_exceeded: false,
                    quota: false,
                    fallback: false,
                })?;
            send!(tls)
        }
    })
}

/// The error of a provider that answered something else than a success.
pub(crate) fn refusal(
    provider: &str,
    model: &str,
    status: u16,
    value: &Value,
    raw: &[u8],
) -> ModelError {
    let detail = value["error"]["message"]
        .as_str()
        .or_else(|| value["message"].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| String::from_utf8_lossy(raw).chars().take(300).collect());
    ModelError {
        retryable: status == 429 || status >= 500,
        detail: format!("{provider} ({model}) answered {status}: {detail}"),
        sent: true,
        usage: None,
        context_exceeded: exceeds_context(status, value, &detail),
        quota: status == 429,
        fallback: false,
    }
}

/// The status an error would have had, for one said inside a reply that
/// began well (its code is then a number, or a word).
pub(crate) fn code_said(error: &Value) -> u16 {
    if let Some(code) = error["code"].as_u64().and_then(|c| u16::try_from(c).ok()) {
        return code;
    }
    let said = |key: &str| error[key].as_str().unwrap_or_default();
    let said = format!("{} {}", said("code"), said("type")).to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| said.contains(w));
    if any(&["rate_limit", "quota", "too_many"]) {
        429
    } else if any(&[
        "context_length",
        "context_size",
        "invalid",
        "policy",
        "filter",
    ]) {
        400
    } else {
        502
    }
}

/// Le refus d'une demande trop longue pour la fenêtre du modèle :
/// llama-server (`exceed_context_size_error`), OpenAI
/// (`context_length_exceeded`), Mistral (« … maximum context length »),
/// Anthropic (« prompt is too long »).
pub(crate) fn exceeds_context(status: u16, body: &Value, detail: &str) -> bool {
    if status != 400 && status != 413 {
        return false;
    }
    let code = |v: &Value| {
        v.as_str()
            .is_some_and(|c| c.contains("context_length") || c.contains("context_size"))
    };
    let detail = detail.to_lowercase();
    code(&body["error"]["type"])
        || code(&body["error"]["code"])
        || code(&body["type"])
        || code(&body["code"])
        || detail.contains("context length")
        || detail.contains("context size")
        || detail.contains("context window")
        || detail.contains("prompt is too long")
}
