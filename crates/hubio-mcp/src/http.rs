//! MCP over HTTP, for clients on this machine: `http://127.0.0.1:7411/mcp`.
//!
//! Only loopback addresses are served. A Web page open in a browser on the
//! same machine can reach them too: requests that carry an `Origin`, or a
//! `Host` that isn't this machine, are refused (DNS rebinding), and nothing
//! answers without a token.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, combinators::BoxBody};
use hubio_protocol::protocol::Request as CoreRequest;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use tokio::net::TcpListener;

use crate::{CoreError, Hubio, ask, bearer};

pub const PATH: &str = "/mcp";
/// How often the core is told that we run (it forgets after 90 s).
const HELLO: Duration = Duration::from_secs(30);
/// Clients at once, well over what one person connects.
const MAX_CLIENTS: usize = 128;

type Service = StreamableHttpService<Hubio, LocalSessionManager>;

fn refuse(status: StatusCode, why: &str) -> Response<BoxBody<Bytes, Infallible>> {
    let mut response = Response::new(Full::new(Bytes::from(why.to_owned())).boxed());
    *response.status_mut() = status;
    if status == StatusCode::UNAUTHORIZED {
        response.headers_mut().insert(
            hyper::header::WWW_AUTHENTICATE,
            hyper::header::HeaderValue::from_static("Bearer"),
        );
    }
    response
}

async fn handle(
    request: Request<Incoming>,
    service: Service,
    socket: PathBuf,
) -> Response<BoxBody<Bytes, Infallible>> {
    if request.uri().path() != PATH {
        return refuse(StatusCode::NOT_FOUND, "Hubio answers at /mcp");
    }
    if request.headers().contains_key(hyper::header::ORIGIN) {
        return refuse(StatusCode::FORBIDDEN, "not for Web pages");
    }
    let Some(token) = bearer(request.headers()) else {
        return refuse(
            StatusCode::UNAUTHORIZED,
            "a token is needed: Hubio, Settings › Connected agents",
        );
    };
    match ask(&socket, CoreRequest::ConnectorCheck { token }).await {
        Ok(_) => service.handle(request).await,
        Err(CoreError::Token(why)) => refuse(StatusCode::UNAUTHORIZED, &why),
        Err(CoreError::Other(why)) => refuse(StatusCode::SERVICE_UNAVAILABLE, &why),
    }
}

/// Serves for ever on `listener`.
pub async fn serve(listener: TcpListener, socket: PathBuf) -> anyhow::Result<()> {
    anyhow::ensure!(
        listener.local_addr()?.ip().is_loopback(),
        "only an address of this machine (127.0.0.1 or ::1) is served"
    );
    let handler = Hubio::new(socket.clone(), None);
    // No sessions: each request stands alone, as in the current
    // specification, so a restart of Hubio cuts nobody off.
    let service: Service = StreamableHttpService::new(
        move || Ok(handler.clone()),
        Default::default(),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .enforce_origin_validation(),
    );
    let clients = std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_CLIENTS));
    loop {
        let slot = std::sync::Arc::clone(&clients).acquire_owned().await?;
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(e) => {
                eprintln!("hubio-mcpd: accept: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let (service, socket) = (service.clone(), socket.clone());
        tokio::spawn(async move {
            let _slot = slot;
            let answer = service_fn(move |request| {
                let (service, socket) = (service.clone(), socket.clone());
                async move { Ok::<_, Infallible>(handle(request, service, socket).await) }
            });
            // A client that opens a connection and says nothing is let go.
            let served = hyper::server::conn::http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(10))
                .serve_connection(TokioIo::new(stream), answer)
                .await;
            if let Err(e) = served
                && !e.is_timeout()
                && !e.is_incomplete_message()
            {
                eprintln!("hubio-mcpd: {e}");
            }
        });
    }
}

/// Tells the core, again and again, where we answer: Settings › Connected
/// agents shows it.
pub async fn hello(socket: PathBuf, address: SocketAddr, command: Vec<String>) {
    let distro = std::env::var("WSL_DISTRO_NAME").ok();
    let mut known = false;
    loop {
        let said = ask(
            &socket,
            CoreRequest::ConnectorHello {
                url: Some(format!("http://{address}{PATH}")),
                command: command.clone(),
                distro: distro.clone(),
            },
        )
        .await;
        match said {
            Ok(_) => known = true,
            Err(e) if known => {
                eprintln!("hubio-mcpd: the core doesn't answer: {}", e.message());
                known = false;
            }
            Err(_) => {}
        }
        // The core may be starting too: soon again until it answers.
        tokio::time::sleep(if known { HELLO } else { Duration::from_secs(2) }).await;
    }
}
