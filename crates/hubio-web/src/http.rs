//! Un client HTTPS minimal pour lire le Web : GET seulement, redirections
//! suivies une à une (chacune revérifiée), taille et durée bornées, jamais
//! vers la machine elle-même ni le réseau local.
//!
//! Même pile que hubio-modeld (hyper, tokio-rustls, aws-lc-rs, racines de
//! Mozilla) : rien de plus à faire confiance.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Empty, Limited};
use hyper::Request;
use url::Url;

/// Taille maximale d'une page lue (après décompression).
pub const MAX_BODY: usize = 3 * 1024 * 1024;
/// Redirections suivies au plus.
pub const MAX_REDIRECTS: usize = 5;
/// Durée maximale d'une lecture, redirections comprises.
pub const TIMEOUT: Duration = Duration::from_secs(15);

/// Un navigateur courant : les moteurs refusent souvent un client inconnu.
pub const USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0";

/// Une page lue.
#[derive(Debug, Clone)]
pub struct Page {
    /// L'adresse finale, après les redirections.
    pub url: Url,
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
}

impl Page {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

#[derive(Debug)]
pub enum FetchError {
    Refused(String),
    Network(String),
    Status(u16),
    /// Redirigée vers un autre site, que l'appelant n'a pas permis
    /// ([`Options::same_site`]).
    Moved(Url),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::Refused(m) | FetchError::Network(m) => f.write_str(m),
            FetchError::Status(s) => write!(f, "the site answered HTTP {s}"),
            FetchError::Moved(u) => write!(f, "the page moved to another site: {u}"),
        }
    }
}

impl std::error::Error for FetchError {}

/// Une adresse que le Web peut atteindre : ni la machine, ni le réseau
/// local, ni les plages réservées. Un lien écrit par une page ou un agent
/// ne doit pas servir à sonder la box, l'imprimante ou un service local.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64/10 (CGNAT)
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 192 && o[1] == 88 && o[2] == 99) // 6to4 relais
                || (o[0] == 198 && (o[1] & 0xfe) == 18) // 198.18/15
                || o[0] >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let s = v6.segments();
            let embedded = |hi: u16, lo: u16| {
                std::net::Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8)
            };
            // Une IPv4 cachée dans l'IPv6 : ::a.b.c.d (compatible),
            // 64:ff9b::/96 (NAT64), 2002::/16 (6to4). Elle est jugée seule.
            if s[..6] == [0, 0, 0, 0, 0, 0] && !(v6.is_loopback() || v6.is_unspecified()) {
                return is_public(IpAddr::V4(embedded(s[6], s[7])));
            }
            if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                return is_public(IpAddr::V4(embedded(s[6], s[7])));
            }
            if s[0] == 0x2002 {
                return is_public(IpAddr::V4(embedded(s[1], s[2])));
            }
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // fc00::/7
                || (s[0] & 0xffc0) == 0xfe80 // fe80::/10
                || (s[0] & 0xffc0) == 0xfec0 // fec0::/10 (site local)
                || (s[0] == 0x2001 && s[1] == 0x0db8))
        }
    }
}

/// Vérifie qu'une adresse est lisible : http(s), un hôte, pas d'identifiants.
pub fn check_url(url: &Url) -> Result<(), FetchError> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(FetchError::Refused(format!(
            "only http and https addresses can be read, not {}:",
            url.scheme()
        )));
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(FetchError::Refused("the address has no host".into()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(FetchError::Refused(
            "an address with a user name or password is not read".into(),
        ));
    }
    Ok(())
}

fn tls_config() -> Result<Arc<rustls::ClientConfig>, FetchError> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    if let Some(c) = CONFIG.get() {
        return Ok(c.clone());
    }
    let mut roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    // Une autorité de plus, seulement si SSL_CERT_FILE la nomme (machine de
    // développement derrière un proxy qui re-chiffre). L'image ne la pose pas.
    if let Some(path) = std::env::var_os("SSL_CERT_FILE").filter(|p| !p.is_empty()) {
        use rustls::pki_types::{CertificateDer, pem::PemObject};
        if let Ok(iter) = CertificateDer::pem_file_iter(&path) {
            let certs: Vec<_> = iter.filter_map(Result::ok).collect();
            roots.add_parsable_certificates(certs);
        }
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| FetchError::Network(e.to_string()))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(CONFIG.get_or_init(|| Arc::new(config)).clone())
}

/// Les adresses de l'hôte, toutes publiques, sinon un refus. On se
/// connecte ensuite à l'une d'elles (pas de seconde résolution qui pourrait
/// répondre autre chose).
async fn resolve(host: &str, port: u16, allow_local: bool) -> Result<Vec<SocketAddr>, FetchError> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| FetchError::Network(format!("{host}: {e}")))?
        .collect();
    if addrs.is_empty() {
        return Err(FetchError::Network(format!("{host}: no address")));
    }
    if !allow_local && addrs.iter().any(|a| !is_public(a.ip())) {
        return Err(FetchError::Refused(format!(
            "{host} is on this machine or the local network: not read"
        )));
    }
    Ok(addrs)
}

/// Options d'une lecture.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Langues préférées (en-tête Accept-Language).
    pub languages: Option<String>,
    /// Permettre une adresse locale (une instance SearXNG sur la machine,
    /// choisie par l'utilisateur dans Settings ; jamais pour un lien).
    pub allow_local: bool,
    /// Un `Accept` particulier (JSON pour SearXNG).
    pub accept: Option<String>,
    /// Ne suivre que les redirections vers le même site (même hôte, au
    /// `www.` près) : une page lue par un agent ne l'emmène pas ailleurs
    /// que là où il a le droit d'aller ([`FetchError::Moved`] sinon).
    pub same_site: bool,
    /// Another limit than [`MAX_BODY`] (a picture).
    pub max_body: Option<usize>,
}

/// Deux hôtes du même site : égaux, au `www.` près.
pub fn same_site(a: &str, b: &str) -> bool {
    let bare = |h: &str| h.strip_prefix("www.").unwrap_or(h).to_ascii_lowercase();
    bare(a) == bare(b)
}

/// Lit une adresse : GET, redirections suivies (chaque hôte revérifié).
pub async fn get(url: &Url, options: &Options) -> Result<Page, FetchError> {
    tokio::time::timeout(TIMEOUT, get_inner(url.clone(), options))
        .await
        .map_err(|_| {
            FetchError::Network(format!(
                "{}: no answer within {} s",
                url.host_str().unwrap_or("?"),
                TIMEOUT.as_secs()
            ))
        })?
}

async fn get_inner(mut url: Url, options: &Options) -> Result<Page, FetchError> {
    let first = url.clone();
    for _ in 0..=MAX_REDIRECTS {
        check_url(&url)?;
        // Une adresse locale n'est permise qu'à l'adresse choisie par
        // l'utilisateur (son instance SearXNG), jamais là où elle redirige.
        let local = options.allow_local
            && url.host_str() == first.host_str()
            && url.port_or_known_default() == first.port_or_known_default();
        let (status, headers, body) = once(&url, options, local).await?;
        if (300..400).contains(&status) && status != 304 {
            let location = headers.get("location").ok_or_else(|| {
                FetchError::Refused(format!("HTTP {status} without a destination"))
            })?;
            let next = url
                .join(location)
                .map_err(|e| FetchError::Refused(format!("bad redirection: {e}")))?;
            if url.scheme() == "https" && next.scheme() != "https" {
                return Err(FetchError::Refused(
                    "the site redirects from https to an unencrypted address: not followed".into(),
                ));
            }
            if options.same_site
                && !same_site(
                    first.host_str().unwrap_or_default(),
                    next.host_str().unwrap_or_default(),
                )
            {
                check_url(&next)?;
                return Err(FetchError::Moved(next));
            }
            url = next;
            continue;
        }
        let content_type = headers.get("content-type").cloned().unwrap_or_default();
        let body = if headers
            .get("content-encoding")
            .is_some_and(|e| e.eq_ignore_ascii_case("gzip") || e.eq_ignore_ascii_case("x-gzip"))
        {
            gunzip(&body, options.max_body.unwrap_or(MAX_BODY))?
        } else {
            body
        };
        return Ok(Page {
            url,
            status,
            content_type,
            body,
        });
    }
    Err(FetchError::Refused(format!(
        "more than {MAX_REDIRECTS} redirections"
    )))
}

fn gunzip(body: &[u8], max: usize) -> Result<Vec<u8>, FetchError> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(body)
        .take(max as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| FetchError::Network(format!("unreadable compressed page: {e}")))?;
    if out.len() > max {
        return Err(FetchError::Refused(format!(
            "the page is larger than {} MB",
            max / (1024 * 1024)
        )));
    }
    Ok(out)
}

type Headers = std::collections::BTreeMap<String, String>;

async fn once(
    url: &Url,
    options: &Options,
    allow_local: bool,
) -> Result<(u16, Headers, Vec<u8>), FetchError> {
    let host = url.host_str().expect("vérifié").to_owned();
    let https = url.scheme() == "https";
    let port = url
        .port_or_known_default()
        .unwrap_or(if https { 443 } else { 80 });
    let addrs = resolve(&host, port, allow_local).await?;
    let mut last = None;
    let mut tcp = None;
    for addr in &addrs {
        match tokio::net::TcpStream::connect(addr).await {
            Ok(s) => {
                tcp = Some(s);
                break;
            }
            Err(e) => last = Some(e),
        }
    }
    let tcp = tcp.ok_or_else(|| {
        FetchError::Network(format!(
            "{host} unreachable: {}",
            last.map(|e| e.to_string()).unwrap_or_default()
        ))
    })?;
    let mut path = url.path().to_owned();
    if let Some(q) = url.query() {
        path.push('?');
        path.push_str(q);
    }
    let host_header = match url.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.clone(),
    };
    let request = Request::get(path)
        .header("host", host_header)
        .header("user-agent", USER_AGENT)
        .header(
            "accept",
            options
                .accept
                .as_deref()
                .unwrap_or("text/html,application/xhtml+xml;q=0.9,text/plain;q=0.8,*/*;q=0.5"),
        )
        .header(
            "accept-language",
            options
                .languages
                .as_deref()
                .unwrap_or("en-US,en;q=0.8,fr;q=0.6"),
        )
        .header("accept-encoding", "gzip")
        .header("connection", "close")
        .body(Empty::<Bytes>::new())
        .map_err(|e| FetchError::Refused(e.to_string()))?;

    macro_rules! exchange {
        ($io:expr) => {{
            let io = hyper_util::rt::TokioIo::new($io);
            let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
                .await
                .map_err(|e| FetchError::Network(format!("{host}: {e}")))?;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            let response = sender
                .send_request(request)
                .await
                .map_err(|e| FetchError::Network(format!("{host}: {e}")))?;
            let status = response.status().as_u16();
            let headers: Headers = response
                .headers()
                .iter()
                .filter_map(|(k, v)| Some((k.as_str().to_owned(), v.to_str().ok()?.to_owned())))
                .collect();
            let max = options.max_body.unwrap_or(MAX_BODY);
            let body = Limited::new(response.into_body(), max)
                .collect()
                .await
                .map(|b| b.to_bytes().to_vec())
                .or_else(|e| {
                    if e.downcast_ref::<http_body_util::LengthLimitError>()
                        .is_some()
                    {
                        Err(FetchError::Refused(format!(
                            "the page is larger than {} MB",
                            max / (1024 * 1024)
                        )))
                    } else {
                        Err(FetchError::Network(format!("{host}: {e}")))
                    }
                })?;
            Ok((status, headers, body))
        }};
    }

    if https {
        let config = tls_config()?;
        let bare = host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_owned();
        let name = rustls::pki_types::ServerName::try_from(bare)
            .map_err(|e| FetchError::Refused(format!("host name {host}: {e}")))?;
        let tls = tokio_rustls::TlsConnector::from(config)
            .connect(name, tcp)
            .await
            .map_err(|e| FetchError::Network(format!("TLS with {host}: {e}")))?;
        exchange!(tls)
    } else {
        exchange!(tcp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_addresses_are_not_public() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:192.168.1.1",
            "224.0.0.1",
            "ff02::1",
            "64:ff9b::c0a8:101",
            "::c0a8:101",
            "2002:c0a8:101::1",
            "fec0::1",
            "192.88.99.1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "1.1.1.1",
            "142.250.1.1",
            "2606:4700::1111",
            "64:ff9b::101:101",
        ] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn only_plain_web_addresses_are_read() {
        for bad in [
            "file:///etc/passwd",
            "ftp://x.org/",
            "https://user:pw@x.org/",
        ] {
            assert!(check_url(&Url::parse(bad).unwrap()).is_err(), "{bad}");
        }
        assert!(check_url(&Url::parse("https://example.org/a?b=c").unwrap()).is_ok());
    }

    #[test]
    fn www_is_the_same_site() {
        assert!(same_site("www.example.org", "example.org"));
        assert!(!same_site("example.org", "evil.org"));
    }

    /// A picture may be larger than a page, up to its own limit.
    #[tokio::test]
    async fn a_picture_has_its_own_limit() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let _ = s.read(&mut [0; 4096]).await;
                    let body = vec![7u8; MAX_BODY + 10];
                    let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n", body.len());
                    let _ = s.write_all(head.as_bytes()).await;
                    let _ = s.write_all(&body).await;
                });
            }
        });
        let url = Url::parse(&format!("http://127.0.0.1:{port}/a.png")).unwrap();
        let get_up_to = async |max_body| {
            let options = Options {
                allow_local: true,
                max_body,
                ..Default::default()
            };
            get(&url, &options).await.map(|p| p.body.len())
        };
        assert!(matches!(get_up_to(None).await, Err(FetchError::Refused(_))));
        assert_eq!(get_up_to(Some(MAX_BODY * 2)).await.unwrap(), MAX_BODY + 10);
    }
}
