//! `hubio-updaterd`: updates the system for the core (see the crate).
//!
//! ```text
//! hubio-updaterd [--socket PATH] [--state DIR] [--allow-user ACCOUNT] [--bootc PROGRAM]
//! hubio-updaterd [--socket PATH] --ask '{"action":"get"}'
//! ```
//!
//! `--ask` sends one request to the running service and prints its answer:
//! `runuser -u hubiod -- hubio-updaterd --ask …` shows what the core sees.
//!
//! `--bootc` runs that program directly in place of bootc and systemctl, to
//! try the interface on a system that isn't a Hubio image.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use anyhow::Context;
use hubio_updater::{Runner, Updater, serve};

const USAGE: &str = "hubio-updaterd [--socket PATH] [--state DIR] [--allow-user ACCOUNT] [--bootc PROGRAM] [--ask REQUEST]";

/// An account's uid, read in `/etc/passwd`.
fn uid_of(user: &str) -> anyhow::Result<u32> {
    std::fs::read_to_string("/etc/passwd")?
        .lines()
        .filter_map(|l| {
            let mut f = l.split(':');
            Some((f.next()?, f.nth(1)?))
        })
        .find(|(name, _)| *name == user)
        .and_then(|(_, uid)| uid.parse().ok())
        .with_context(|| format!("account {user} not found in /etc/passwd"))
}

fn main() -> anyhow::Result<()> {
    let mut socket = PathBuf::from("/run/hubio-updaterd/updaterd.sock");
    let mut state = PathBuf::from("/var/lib/hubio-updaterd");
    let mut allow_user = "hubiod".to_owned();
    let mut bootc: Option<PathBuf> = None;
    let mut request: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--socket" => socket = value()?.into(),
            "--state" => state = value()?.into(),
            "--allow-user" => allow_user = value()?,
            "--bootc" => bootc = Some(value()?.into()),
            "--ask" => request = Some(value()?),
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => anyhow::bail!("unknown argument: {other}\n{USAGE}"),
        }
    }
    if let Some(request) = request {
        return ask(&socket, &request);
    }
    let allowed = uid_of(&allow_user)?;
    std::fs::create_dir_all(&state)?;
    let runner = bootc.map_or_else(|| Runner::Systemd(state.clone()), Runner::Direct);
    let updater = Updater::open(runner, &state);
    let listener = listen(&socket)?;
    eprintln!(
        "hubio-updaterd: listening on {} for {allow_user} (uid {allowed})",
        socket.display()
    );
    let watcher = updater.clone();
    std::thread::spawn(move || watcher.watch());
    serve(&listener, &updater, allowed);
    Ok(())
}

fn ask(socket: &Path, request: &str) -> anyhow::Result<()> {
    let mut stream = UnixStream::connect(socket).with_context(|| socket.display().to_string())?;
    writeln!(stream, "{request}")?;
    std::io::copy(&mut stream, &mut std::io::stdout())?;
    Ok(())
}

fn listen(socket: &Path) -> anyhow::Result<UnixListener> {
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket).with_context(|| socket.display().to_string())?;
    // The account is checked on every connection.
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o660))?;
    Ok(listener)
}
