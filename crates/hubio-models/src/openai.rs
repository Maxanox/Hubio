//! Fournisseur compatible OpenAI : `POST /v1/chat/completions`.
//!
//! Sert `llama-server` (llama.cpp), qui écoute sur une socket Unix dans
//! Hubio (`--host /run/hubio-llama/llama.sock`), tout point d'accès
//! compatible joignable en HTTP, et les fournisseurs dans le nuage en HTTPS
//! (rustls, racines de Mozilla embarquées), dont Mistral
//! ([`Flavor::Mistral`] : ses quelques écarts au format OpenAI).
//!
//! La traduction entre les types Hubio ([`Message`], [`Part`]) et le format
//! OpenAI ne se fait qu'ici.

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::Request;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};

use crate::{
    BoxFuture, ChatReply, ChatRequest, ContextLimits, Location, Message, ModelError, ModelInfo,
    ModelProvider, Part, Role, StopReason, Usage,
};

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

/// Les écarts d'un fournisseur au format OpenAI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Flavor {
    #[default]
    OpenAi,
    /// Mistral : les identifiants d'appels d'outil font exactement 9
    /// caractères alphanumériques, et un résultat d'outil porte le nom de
    /// l'outil.
    Mistral,
    /// Gemini (couche compatible OpenAI) : chaque appel d'outil peut porter
    /// une « signature de pensée » (`extra_content.google.thought_signature`)
    /// qu'il faut renvoyer telle quelle, sinon l'API répond 400 ; la
    /// réflexion est réglée au plus bas (`reasoning_effort: low`), pour
    /// ménager le quota gratuit.
    Gemini,
}

/// Le chemin des complétions, par défaut.
pub const DEFAULT_PATH: &str = "/v1/chat/completions";

/// La signature factice que Gemini accepte pour un appel d'outil qu'il n'a
/// pas produit lui-même (relance de la boucle, autre modèle) : documentée
/// par Google pour ce cas précis.
const GEMINI_NO_SIGNATURE: &str = "skip_thought_signature_validator";

impl Endpoint {
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        if let Some(path) = text.strip_prefix("unix:") {
            Ok(Self::Unix(path.into()))
        } else if let Some(rest) = text.strip_prefix("http://") {
            let host = rest.trim_end_matches('/');
            anyhow::ensure!(
                !host.is_empty() && !host.contains('/'),
                "endpoint “{text}”: only http://host:port"
            );
            Ok(Self::Tcp(host.to_owned()))
        } else if let Some(rest) = text.strip_prefix("https://") {
            let rest = rest.trim_end_matches('/');
            anyhow::ensure!(
                !rest.is_empty() && !rest.contains('/') && !rest.contains('@'),
                "endpoint “{text}”: only https://host[:port]"
            );
            let (host, port) = match rest.rsplit_once(':') {
                Some((host, port)) => (host, port.parse()?),
                None => (rest, 443),
            };
            Ok(Self::Https {
                host: host.to_owned(),
                port,
            })
        } else {
            anyhow::bail!("endpoint “{text}”: unix:/path, http://host:port or https://host")
        }
    }

    /// L'en-tête `Host` : le nom, et le port s'il n'est pas celui par défaut.
    fn host(&self) -> String {
        match self {
            Self::Unix(_) => "localhost".into(),
            Self::Tcp(host) => host.clone(),
            Self::Https { host, port: 443 } => host.clone(),
            Self::Https { host, port } => format!("{host}:{port}"),
        }
    }

    /// Une clé peut-elle passer par là ? HTTPS, socket Unix, ou HTTP vers
    /// cette machine seulement (`localhost` ou une adresse de bouclage).
    fn is_private_channel(&self) -> bool {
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

/// Les tokens de sortie demandés, au plus la moitié de la fenêtre connue du
/// modèle (un petit modèle local ou Groq refuserait 16K tokens de sortie).
fn output_cap(asked: u32, window: u64) -> u32 {
    if window == 0 {
        asked
    } else {
        asked
            .min(u32::try_from(window / 2).unwrap_or(u32::MAX))
            .max(1)
    }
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

pub struct OpenAiCompatible {
    /// Nom du fournisseur dans la configuration.
    provider: String,
    info: [ModelInfo; 1],
    endpoint: Endpoint,
    key: Option<String>,
    flavor: Flavor,
    /// Chemin des complétions (`/v1/chat/completions`, ou
    /// `/v1beta/openai/chat/completions` chez Gemini…).
    path: String,
}

impl OpenAiCompatible {
    pub fn new(info: ModelInfo, endpoint: &str, key: Option<String>) -> anyhow::Result<Self> {
        let endpoint = Endpoint::parse(endpoint)?;
        anyhow::ensure!(
            key.is_none() || endpoint.is_private_channel(),
            "provider {}: an API key is only sent over HTTPS (or to this machine)",
            info.provider
        );
        Ok(Self {
            provider: info.provider.clone(),
            info: [info],
            endpoint,
            key,
            flavor: Flavor::OpenAi,
            path: DEFAULT_PATH.into(),
        })
    }

    pub fn with_flavor(mut self, flavor: Flavor) -> Self {
        self.flavor = flavor;
        self
    }

    /// Un autre chemin des complétions. Il doit commencer par `/`.
    pub fn with_path(mut self, path: &str) -> anyhow::Result<Self> {
        anyhow::ensure!(
            path.starts_with('/')
                && !path.contains("..")
                && path.bytes().all(|b| b.is_ascii_graphic()),
            "invalid path: {path}"
        );
        self.path = path.into();
        Ok(self)
    }

    /// Le corps de la requête, au format OpenAI.
    pub fn body(&self, request: &ChatRequest) -> Value {
        let mut messages = Vec::new();
        // Le nom de l'outil de chaque appel, pour les résultats (Mistral).
        let mut names = std::collections::HashMap::new();
        for m in &request.messages {
            messages.extend(to_openai(m, self.flavor, &mut names));
        }
        let mut body = json!({
            "model": self.info[0].id,
            "messages": messages,
            "max_tokens": output_cap(request.max_output_tokens, self.info[0].context_window),
            "stream": false,
        });
        if self.info[0].location == Location::Local {
            // llama-server : garder le prompt en cache d'un tour à l'autre
            // (c'est le défaut, mais on le dit). Pas pour le nuage : l'API
            // d'OpenAI refuse les champs qu'elle ne connaît pas.
            body["cache_prompt"] = json!(true);
        }
        // Gemini 3 et suivants réfléchissent ; au plus bas pour ménager le
        // quota. Un modèle sans réflexion refuserait le champ.
        if self.flavor == Flavor::Gemini
            && ["gemini-3", "gemini-4"]
                .iter()
                .any(|p| self.info[0].id.starts_with(p))
        {
            body["reasoning_effort"] = json!("low");
        }
        if !request.tools.is_empty() {
            body["tools"] = request
                .tools
                .iter()
                .map(|t| {
                    json!({"type": "function", "function": {
                        "name": t.name, "description": t.description, "parameters": t.input_schema
                    }})
                })
                .collect();
        }
        body
    }

    /// Sends the request; `on_data` sees the body of a successful answer as
    /// it arrives.
    async fn post(
        &self,
        body: Vec<u8>,
        on_data: &mut (dyn FnMut(&[u8]) + Send),
    ) -> Result<(u16, Bytes), ModelError> {
        let unreachable = |e: std::io::Error| ModelError {
            retryable: true,
            detail: format!(
                "{} ({}) unreachable: {e}",
                self.provider,
                self.endpoint.host()
            ),
            sent: false,
            usage: None,
            context_exceeded: false,
            quota: false,
            fallback: false,
        };
        let request = {
            let mut builder = Request::post(self.path.as_str())
                .header("host", self.endpoint.host())
                .header("content-type", "application/json");
            if let Some(key) = &self.key {
                builder = builder.header("authorization", format!("Bearer {key}"));
            }
            builder
                .body(Full::new(Bytes::from(body)))
                .map_err(|e| ModelError::before_send(e.to_string()))?
        };
        let lost = |e: hyper::Error| ModelError {
            retryable: true,
            detail: format!("exchange interrupted: {e}"),
            sent: true,
            usage: None,
            context_exceeded: false,
            quota: false,
            fallback: false,
        };
        macro_rules! send {
            ($stream:expr) => {{
                let (mut sender, conn) =
                    hyper::client::conn::http1::handshake(TokioIo::new($stream))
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
                let response = sender.send_request(request).await.map_err(lost)?;
                let status = response.status().as_u16();
                let mut body = response.into_body();
                let mut bytes = Vec::new();
                while let Some(frame) = body.frame().await {
                    if let Some(data) = frame.map_err(lost)?.data_ref() {
                        if (200..300).contains(&status) {
                            on_data(data);
                        }
                        bytes.extend_from_slice(data);
                    }
                }
                (status, Bytes::from(bytes))
            }};
        }
        Ok(match &self.endpoint {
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
}

impl OpenAiCompatible {
    /// The provider's answer (`value`, read from `bytes`) as a Hubio reply.
    fn reply(
        &self,
        request: &ChatRequest,
        status: u16,
        value: &Value,
        bytes: &[u8],
    ) -> Result<ChatReply, ModelError> {
        // Google puts its errors in a list of one.
        let value = value.get(0).unwrap_or(value);
        // An error can also come inside a stream that started well (200).
        let failed = value.get("error").is_some_and(|e| !e.is_null());
        if !(200..300).contains(&status) || failed {
            let detail = value["error"]["message"]
                .as_str()
                .or_else(|| value["message"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| String::from_utf8_lossy(bytes).chars().take(300).collect());
            let code = value["error"]["code"]
                .as_u64()
                .and_then(|c| u16::try_from(c).ok())
                .filter(|_| (200..300).contains(&status))
                .unwrap_or(status);
            return Err(ModelError {
                retryable: code == 429 || code >= 500,
                detail: format!(
                    "{} ({}) answered {code}: {detail}",
                    self.provider, self.info[0].id
                ),
                sent: true,
                usage: None,
                context_exceeded: exceeds_context(code, value, &detail),
                quota: code == 429,
                fallback: false,
            });
        }
        let mut reply = from_openai(value, &self.info[0])?;
        if reply.usage.input_tokens == 0 {
            // Fournisseur muet sur l'usage : estimer.
            reply.usage.input_tokens = request.estimated_input();
            reply.usage.output_tokens = (reply.message.chars() as u64).div_ceil(3);
        }
        Ok(reply)
    }
}

/// Un identifiant d'appel d'outil tel que Mistral l'accepte : exactement 9
/// caractères `[a-zA-Z0-9]`. Un identifiant déjà conforme (ceux que Mistral
/// a produits) est gardé ; un autre est haché, toujours de la même façon,
/// pour que l'appel et son résultat restent appariés.
pub fn mistral_call_id(id: &str) -> String {
    if id.len() == 9 && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return id.to_owned();
    }
    const ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    // FNV-1a 64 bits : stable d'une version à l'autre, sans dépendance.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (0..9)
        .map(|_| {
            let c = ALPHABET[(hash % 62) as usize] as char;
            hash /= 62;
            c
        })
        .collect()
}

/// Un message Hubio en messages OpenAI : les résultats d'outils deviennent
/// chacun un message `tool`. `names` retient le nom de l'outil de chaque
/// appel, pour le remettre sur son résultat (Mistral).
fn to_openai(
    m: &Message,
    flavor: Flavor,
    names: &mut std::collections::HashMap<String, String>,
) -> Vec<Value> {
    let call_id = |id: &str| match flavor {
        Flavor::OpenAi | Flavor::Gemini => id.to_owned(),
        Flavor::Mistral => mistral_call_id(id),
    };
    // Gemini : les signatures gardées (parties opaques), par appel.
    let extras: std::collections::HashMap<String, Value> = m
        .parts
        .iter()
        .filter_map(|p| match p {
            Part::Opaque { data } => {
                let v: Value = serde_json::from_str(data).ok()?;
                let extra = v.get("tool_call_extra")?;
                let content = extra.get("extra_content").filter(|e| !e.is_null())?;
                Some((extra["id"].as_str()?.to_owned(), content.clone()))
            }
            _ => None,
        })
        .collect();
    let text: String = m.joined_text();
    match m.role {
        Role::System => vec![json!({"role": "system", "content": text})],
        Role::User => vec![json!({"role": "user", "content": text})],
        Role::Assistant => {
            let mut calls: Vec<Value> = m
                .parts
                .iter()
                .filter_map(|p| match p {
                    Part::ToolCall {
                        id,
                        name,
                        arguments,
                    } => {
                        names.insert(id.clone(), name.clone());
                        let mut call = json!({"id": call_id(id), "type": "function", "function": {"name": name, "arguments": arguments}});
                        if flavor == Flavor::Gemini
                            && let Some(extra) = extras.get(id)
                        {
                            call["extra_content"] = extra.clone();
                        }
                        Some(call)
                    }
                    _ => None,
                })
                .collect();
            // Gemini exige une signature sur le premier appel de chaque
            // réponse ; un appel qu'il n'a pas produit n'en a pas.
            if flavor == Flavor::Gemini
                && let Some(first) = calls.first_mut()
                && first.get("extra_content").is_none()
            {
                first["extra_content"] =
                    json!({"google": {"thought_signature": GEMINI_NO_SIGNATURE}});
            }
            let mut message = json!({"role": "assistant", "content": text});
            if !calls.is_empty() {
                message["tool_calls"] = Value::Array(calls);
            }
            vec![message]
        }
        Role::Tool => m
            .parts
            .iter()
            .filter_map(|p| match p {
                Part::ToolResult { id, content, .. } => {
                    let mut message =
                        json!({"role": "tool", "tool_call_id": call_id(id), "content": content});
                    if flavor == Flavor::Mistral
                        && let Some(name) = names.get(id)
                    {
                        message["name"] = json!(name);
                    }
                    Some(message)
                }
                _ => None,
            })
            .collect(),
    }
}

/// Un identifiant pour un appel d'outil que le fournisseur n'a pas nommé :
/// unique d'une réponse à l'autre (sinon les `tool_call_id` de l'historique
/// seraient ambigus).
fn fallback_call_id(body: &Value, i: usize) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in body.to_string().bytes().chain(nanos.to_le_bytes()) {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("call{hash:016x}{i}")
}

/// La réponse OpenAI en réponse Hubio.
pub fn from_openai(body: &Value, model: &ModelInfo) -> Result<ChatReply, ModelError> {
    let bad = |what: &str| ModelError {
        retryable: false,
        detail: format!("unreadable provider reply: {what}"),
        sent: true,
        usage: None,
        context_exceeded: false,
        quota: false,
        fallback: false,
    };
    let choice = body["choices"].get(0).ok_or_else(|| bad("no choices[0]"))?;
    let message = &choice["message"];
    let mut parts = Vec::new();
    if let Some(reasoning) = message["reasoning_content"]
        .as_str()
        .filter(|r| !r.is_empty())
    {
        parts.push(Part::Opaque {
            data: json!({"reasoning_content": reasoning}).to_string(),
        });
    }
    if let Some(text) = message["content"].as_str().filter(|t| !t.is_empty()) {
        parts.push(Part::Text { text: text.into() });
    }
    for (i, call) in message["tool_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let arguments = match &call["function"]["arguments"] {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let id = call["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| fallback_call_id(body, i));
        // Gemini : la signature de pensée de l'appel, à renvoyer telle quelle.
        if let Some(extra) = call.get("extra_content").filter(|e| !e.is_null()) {
            parts.push(Part::Opaque {
                data: json!({"tool_call_extra": {"id": id, "extra_content": extra}}).to_string(),
            });
        }
        parts.push(Part::ToolCall {
            id,
            name: call["function"]["name"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            arguments,
        });
    }
    let has_calls = parts.iter().any(|p| matches!(p, Part::ToolCall { .. }));
    let stop = match choice["finish_reason"].as_str() {
        Some("length") => StopReason::MaxTokens,
        Some("content_filter") => StopReason::Refused,
        Some("tool_calls") => StopReason::ToolCalls,
        _ if has_calls => StopReason::ToolCalls,
        _ => StopReason::End,
    };
    let usage = Usage {
        input_tokens: body["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
        output_tokens: body["usage"]["completion_tokens"].as_u64().unwrap_or(0),
        cost_micro: 0,
    };
    Ok(ChatReply {
        message: Message {
            role: Role::Assistant,
            parts,
        },
        stop,
        usage,
        model: body["model"]
            .as_str()
            .filter(|m| !m.is_empty())
            .unwrap_or(&model.id)
            .to_owned(),
        location: model.location,
        context: ContextLimits {
            window: model.context_window,
            compact_at: model.compact_at,
        },
    })
}

/// Le refus d'une demande trop longue pour la fenêtre du modèle :
/// llama-server (`exceed_context_size_error`), OpenAI
/// (`context_length_exceeded`), Mistral (« … maximum context length »),
/// Anthropic (« prompt is too long »).
fn exceeds_context(status: u16, body: &Value, detail: &str) -> bool {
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

impl ModelProvider for OpenAiCompatible {
    fn id(&self) -> &str {
        &self.provider
    }

    fn models(&self) -> &[ModelInfo] {
        &self.info
    }

    fn chat<'a>(
        &'a self,
        request: &'a ChatRequest,
    ) -> BoxFuture<'a, Result<ChatReply, ModelError>> {
        Box::pin(async move {
            let body = serde_json::to_vec(&self.body(request))
                .map_err(|e| ModelError::before_send(e.to_string()))?;
            let (status, bytes) = self.post(body, &mut |_| {}).await?;
            let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            self.reply(request, status, &value, &bytes)
        })
    }

    fn chat_stream<'a>(
        &'a self,
        request: &'a ChatRequest,
        deltas: crate::Deltas,
    ) -> BoxFuture<'a, Result<ChatReply, ModelError>> {
        Box::pin(async move {
            let mut body = self.body(request);
            body["stream"] = json!(true);
            // Mistral counts the tokens of a stream by itself, and refuses
            // the fields it does not know.
            if self.flavor != Flavor::Mistral {
                body["stream_options"] = json!({"include_usage": true});
            }
            let body =
                serde_json::to_vec(&body).map_err(|e| ModelError::before_send(e.to_string()))?;
            let mut streamed = crate::sse::StreamedReply::default();
            let (status, bytes) = self
                .post(body, &mut |data| {
                    let text = streamed.push(data);
                    if !text.is_empty() {
                        let _ = deltas.send(text);
                    }
                })
                .await?;
            // An error, or a provider that does not stream: one JSON body.
            let value = match streamed.finish() {
                Some(value) => value,
                None => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            };
            self.reply(request, status, &value, &bytes)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Location, Tier, ToolDef};

    fn info() -> ModelInfo {
        ModelInfo {
            id: "qwen".into(),
            provider: "llama".into(),
            tiers: vec![Tier::Default],
            location: Location::Local,
            context_window: 0,
            compact_at: 0,
            tools: true,
            price_in: 0,
            price_out: 0,
        }
    }

    #[test]
    fn endpoints() {
        assert_eq!(
            Endpoint::parse("unix:/run/x.sock").unwrap(),
            Endpoint::Unix("/run/x.sock".into())
        );
        assert_eq!(
            Endpoint::parse("http://127.0.0.1:8080/").unwrap(),
            Endpoint::Tcp("127.0.0.1:8080".into())
        );
        assert_eq!(
            Endpoint::parse("https://api.mistral.ai/").unwrap(),
            Endpoint::Https {
                host: "api.mistral.ai".into(),
                port: 443
            }
        );
        assert_eq!(
            Endpoint::parse("https://h.example:8443").unwrap(),
            Endpoint::Https {
                host: "h.example".into(),
                port: 8443
            }
        );
        assert!(Endpoint::parse("https://api.example.com/v1").is_err());
        assert!(Endpoint::parse("ftp://x").is_err());
        // Une clé ne part pas en clair vers une autre machine.
        assert!(OpenAiCompatible::new(info(), "http://10.0.0.2:80", Some("k".into())).is_err());
        assert!(OpenAiCompatible::new(info(), "http://127.0.0.1:80", Some("k".into())).is_ok());
        assert!(OpenAiCompatible::new(info(), "http://localhost:80", Some("k".into())).is_ok());
        for sly in [
            "http://localhost.example.com:80",
            "http://127.example.com:80",
        ] {
            assert!(
                OpenAiCompatible::new(info(), sly, Some("k".into())).is_err(),
                "{sly}"
            );
        }
        assert_eq!(
            Endpoint::parse("https://h.example:8443").unwrap().host(),
            "h.example:8443"
        );
    }

    #[test]
    fn gemini_thought_signatures_go_back_untouched() {
        let mut cloud = info();
        cloud.location = Location::Cloud;
        cloud.id = "gemini-3.8-flash".into();
        let body = json!({
            "choices": [{"finish_reason": "tool_calls", "message": {
                "role": "assistant", "content": null,
                "tool_calls": [
                    {"id": "a", "type": "function", "function": {"name": "fs_list", "arguments": "{}"},
                     "extra_content": {"google": {"thought_signature": "SIG-A"}}},
                    {"id": "b", "type": "function", "function": {"name": "fs_stat", "arguments": "{}"}}
                ]
            }}]
        });
        let reply = from_openai(&body, &cloud).unwrap();
        let p = OpenAiCompatible::new(cloud.clone(), "https://g.example", Some("k".into()))
            .unwrap()
            .with_flavor(Flavor::Gemini)
            .with_path("/v1beta/openai/chat/completions")
            .unwrap();
        let request = ChatRequest {
            call: "c".into(),
            tier: Tier::Default,
            location: Location::Cloud,
            messages: vec![
                reply.message,
                // Un appel que Gemini n'a pas produit : signature factice.
                Message {
                    role: Role::Assistant,
                    parts: vec![Part::ToolCall {
                        id: "x".into(),
                        name: "fs_list".into(),
                        arguments: "{}".into(),
                    }],
                },
            ],
            tools: vec![],
            max_output_tokens: 8,
            timeout_ms: 1000,
        };
        let out = p.body(&request);
        let calls = &out["messages"][0]["tool_calls"];
        assert_eq!(
            calls[0]["extra_content"]["google"]["thought_signature"],
            "SIG-A"
        );
        assert!(calls[1].get("extra_content").is_none());
        assert_eq!(
            out["messages"][1]["tool_calls"][0]["extra_content"]["google"]["thought_signature"],
            GEMINI_NO_SIGNATURE
        );
        assert_eq!(out["reasoning_effort"], "low");
        // Un modèle hors catalogue sans réflexion : pas de champ.
        let mut older = cloud.clone();
        older.id = "gemini-2.0-flash".into();
        let p2 = OpenAiCompatible::new(older, "https://g.example", Some("k".into()))
            .unwrap()
            .with_flavor(Flavor::Gemini);
        assert!(p2.body(&request).get("reasoning_effort").is_none());
        assert!(p.with_path("pas/un/chemin").is_err());
    }

    #[test]
    fn mistral_ids_and_tool_names() {
        assert_eq!(mistral_call_id("aB3dE5gH9"), "aB3dE5gH9");
        let h = mistral_call_id("call_0");
        assert_eq!(h.len(), 9);
        assert!(h.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert_eq!(h, mistral_call_id("call_0"));
        assert_ne!(h, mistral_call_id("call_1"));

        let p = OpenAiCompatible::new(info(), "unix:/x", None)
            .unwrap()
            .with_flavor(Flavor::Mistral);
        let request = ChatRequest {
            call: "c".into(),
            tier: Tier::Default,
            location: Location::Cloud,
            messages: vec![
                Message {
                    role: Role::Assistant,
                    parts: vec![Part::ToolCall {
                        id: "call_0".into(),
                        name: "fs_list".into(),
                        arguments: "{}".into(),
                    }],
                },
                Message {
                    role: Role::Tool,
                    parts: vec![Part::ToolResult {
                        id: "call_0".into(),
                        content: "[]".into(),
                        is_error: false,
                    }],
                },
            ],
            tools: vec![],
            max_output_tokens: 8,
            timeout_ms: 1000,
        };
        let body = p.body(&request);
        assert_eq!(body["messages"][0]["tool_calls"][0]["id"], json!(h));
        assert_eq!(
            body["messages"][1],
            json!({"role": "tool", "tool_call_id": h, "content": "[]", "name": "fs_list"})
        );
    }

    #[test]
    fn request_body_translates_parts() {
        let p = OpenAiCompatible::new(info(), "unix:/x", None).unwrap();
        let request = ChatRequest {
            call: "c".into(),
            tier: Tier::Default,
            location: Location::Local,
            messages: vec![
                Message::text(Role::System, "Tu ranges des fichiers."),
                Message::text(Role::User, "Range."),
                Message {
                    role: Role::Assistant,
                    parts: vec![Part::ToolCall {
                        id: "c1".into(),
                        name: "fs_list".into(),
                        arguments: "{}".into(),
                    }],
                },
                Message {
                    role: Role::Tool,
                    parts: vec![Part::ToolResult {
                        id: "c1".into(),
                        content: "[]".into(),
                        is_error: false,
                    }],
                },
            ],
            tools: vec![ToolDef {
                name: "fs_list".into(),
                description: "Liste".into(),
                input_schema: json!({"type": "object"}),
            }],
            max_output_tokens: 64,
            timeout_ms: 1000,
        };
        let body = p.body(&request);
        assert_eq!(body["model"], "qwen");
        assert_eq!(
            body["messages"][2]["tool_calls"][0]["function"]["name"],
            "fs_list"
        );
        assert_eq!(
            body["messages"][3],
            json!({"role": "tool", "tool_call_id": "c1", "content": "[]"})
        );
        assert_eq!(body["tools"][0]["function"]["parameters"]["type"], "object");
    }

    #[test]
    fn reply_translates_tool_calls_and_usage() {
        let body = json!({
            "model": "qwen3",
            "choices": [{"finish_reason": "tool_calls", "message": {
                "role": "assistant", "content": "",
                "tool_calls": [{"id": "x", "type": "function", "function": {"name": "fs_move", "arguments": "{\"a\":1}"}}]
            }}],
            "usage": {"prompt_tokens": 120, "completion_tokens": 9}
        });
        let reply = from_openai(&body, &info()).unwrap();
        assert_eq!(reply.stop, StopReason::ToolCalls);
        assert_eq!(reply.usage.total(), 129);
        assert_eq!(reply.model, "qwen3");
        assert!(
            matches!(&reply.message.parts[0], Part::ToolCall { name, .. } if name == "fs_move")
        );
    }

    #[test]
    fn recognizes_a_context_that_is_too_long() {
        let llama = json!({"error": {"code": 400, "message": "the request exceeds the available context size, try increasing it", "type": "exceed_context_size_error"}});
        assert!(exceeds_context(
            400,
            &llama,
            "the request exceeds the available context size"
        ));
        let mistral =
            "Prompt contains 140000 tokens, too large for model with 131072 maximum context length";
        assert!(exceeds_context(400, &Value::Null, mistral));
        assert!(exceeds_context(
            400,
            &Value::Null,
            "prompt is too long: 210000 tokens > 200000 maximum"
        ));
        assert!(!exceeds_context(429, &llama, "rate limit"));
        assert!(!exceeds_context(400, &Value::Null, "invalid tool schema"));
    }
}
