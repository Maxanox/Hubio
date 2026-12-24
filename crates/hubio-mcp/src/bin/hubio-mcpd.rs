//! hubio-mcpd: lets an agent that runs elsewhere drive Hubio over MCP (see
//! the crate `hubio-mcp` and docs/connected-agents.md).
//!
//!     hubio-mcpd --socket /run/hubio/hubio.sock [--listen 127.0.0.1:7411] [--offer-stdio]
//!     HUBIO_TOKEN=… hubio-mcpd stdio --socket /run/hubio/hubio.sock
//!
//! `--offer-stdio`: Settings › Connected agents also shows the second form,
//! for a client that may open the core's socket itself (the demo).

use std::net::SocketAddr;
use std::path::PathBuf;

const USAGE: &str = "hubio-mcpd [stdio] [--socket <path>] [--listen <address>] [--offer-stdio]";
const LISTEN: &str = "127.0.0.1:7411";

fn main() -> anyhow::Result<()> {
    let mut socket = hubio_protocol::client::default_socket();
    let mut listen: SocketAddr = LISTEN.parse()?;
    let (mut stdio, mut offer_stdio) = (false, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| anyhow::anyhow!("{a} needs a value ({USAGE})"))
        };
        match a.as_str() {
            "stdio" => stdio = true,
            "--socket" => socket = PathBuf::from(value()?),
            "--listen" => listen = value()?.parse()?,
            "--offer-stdio" => offer_stdio = true,
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => anyhow::bail!("unknown argument {other} ({USAGE})"),
        }
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    if stdio {
        // Never an argument: everyone on the machine can read those.
        let token = std::env::var("HUBIO_TOKEN")
            .ok()
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| {
                anyhow::anyhow!("HUBIO_TOKEN is not set: Hubio, Settings › Connected agents")
            })?;
        let served = runtime.block_on(hubio_mcp::serve_stdio(socket, token));
        // Reading standard input can't be interrupted.
        runtime.shutdown_background();
        return served;
    }
    let command = if offer_stdio {
        vec![
            std::env::current_exe()?.display().to_string(),
            "stdio".into(),
            "--socket".into(),
            std::path::absolute(&socket)?.display().to_string(),
        ]
    } else {
        Vec::new()
    };
    runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(listen)
            .await
            .map_err(|e| anyhow::anyhow!("{listen}: {e}"))?;
        let address = listener.local_addr()?;
        eprintln!("hubio-mcpd: http://{address}{}", hubio_mcp::http::PATH);
        tokio::spawn(hubio_mcp::http::hello(socket.clone(), address, command));
        hubio_mcp::http::serve(listener, socket).await
    })
}
