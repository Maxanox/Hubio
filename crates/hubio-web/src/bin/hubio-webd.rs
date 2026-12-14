//! hubio-webd : cherche et lit le Web pour les agents de Hubio, sans clé
//! d'API (voir la crate `hubio-web` et docs/recherche-web.md).
//!
//!     hubio-webd --socket /run/hubio/webd.sock

use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let mut socket = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--socket" => socket = args.next().map(PathBuf::from),
            "--help" | "-h" => {
                println!("hubio-webd --socket <path>");
                return Ok(());
            }
            other => anyhow::bail!("unknown argument {other} (hubio-webd --socket <path>)"),
        }
    }
    let socket = socket.ok_or_else(|| anyhow::anyhow!("--socket <path> is required"))?;
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(hubio_web::server::serve(&socket))
}
