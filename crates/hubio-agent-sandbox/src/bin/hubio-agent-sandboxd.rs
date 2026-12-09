//! `hubio-agent-sandboxd` : lance les commandes des agents dans des bacs à sable.
//!
//! ```text
//! hubio-agent-sandboxd [--socket CHEMIN] [--workspaces DOSSIER] [--allow-user COMPTE]
//!             [--sandbox-user COMPTE] [--backend systemd|bwrap]
//! ```
//!
//! Service root séparé du cœur : lui seul peut créer des unités systemd.
//! Il ne sert que le compte du cœur (`--allow-user`, `hubiod` par défaut),
//! reconnu par `SO_PEERCRED`, et n'accepte qu'une chose : lancer `sh -c`
//! dans le bac à sable d'une tâche, avec des propriétés fixées dans
//! `hubio-agent-sandbox`. Au démarrage, il vérifie l'isolation (réseau, fichiers) et
//! refuse de servir si elle n'est pas conforme.

use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;

use hubio_agent_sandbox::{Backend, Sandbox};

fn main() -> anyhow::Result<()> {
    let mut socket = PathBuf::from("/run/hubio-agent-sandboxd/sandboxd.sock");
    let mut workspaces = PathBuf::from("/var/lib/hubio-agent-sandbox");
    let mut allow_user = "hubiod".to_owned();
    let mut sandbox_user = "hubio-agent-sandbox".to_owned();
    let mut backend = "systemd".to_owned();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| anyhow::anyhow!("{arg} attend une valeur"))
        };
        match arg.as_str() {
            "--socket" => socket = value()?.into(),
            "--workspaces" => workspaces = value()?.into(),
            "--allow-user" => allow_user = value()?,
            "--sandbox-user" => sandbox_user = value()?,
            "--backend" => backend = value()?,
            "-h" | "--help" => {
                println!(
                    "hubio-agent-sandboxd [--socket CHEMIN] [--workspaces DOSSIER] [--allow-user COMPTE] [--sandbox-user COMPTE] [--backend systemd|bwrap]"
                );
                return Ok(());
            }
            other => anyhow::bail!("argument inconnu : {other}"),
        }
    }
    let backend = match backend.as_str() {
        "systemd" => Backend::Systemd { user: sandbox_user },
        "bwrap" => Backend::Bwrap,
        other => anyhow::bail!("moteur inconnu : {other} (systemd ou bwrap)"),
    };
    let allowed = hubio_agent_sandbox::uid_of(&allow_user)?;
    std::fs::create_dir_all(&workspaces)?;
    let sandbox = Sandbox::new(backend, &workspaces);
    if let Err(e) = sandbox.self_test() {
        eprintln!("hubio-agent-sandboxd : test d'isolation échoué : {e}");
        diagnose();
        return Err(e);
    }
    eprintln!(
        "hubio-agent-sandboxd : bac à sable vérifié (pas de réseau, ni données de Hubio, ni dossiers personnels)"
    );

    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket)?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o660))?;
    eprintln!(
        "hubio-agent-sandboxd : écoute sur {} pour {allow_user} (uid {allowed})",
        socket.display()
    );
    hubio_agent_sandbox::serve(listener, sandbox, allowed)
}

/// Après un échec du test d'isolation : quelles briques de `systemd-run`
/// marchent ? Le résultat va dans le journal (et la console série en CI).
fn diagnose() {
    let tries: [&[&str]; 4] = [
        &["--quiet", "--wait", "--collect", "--", "/bin/true"],
        &[
            "--quiet",
            "--wait",
            "--pipe",
            "--collect",
            "--",
            "/bin/echo",
            "pipe",
        ],
        &[
            "--quiet",
            "--wait",
            "--pipe",
            "--collect",
            "-p",
            "User=hubio-agent-sandbox",
            "--",
            "/bin/id",
        ],
        &[
            "--quiet",
            "--wait",
            "--pipe",
            "--collect",
            "-p",
            "PrivateNetwork=yes",
            "-p",
            "ProtectHome=tmpfs",
            "-p",
            "TemporaryFileSystem=/var /run",
            "--",
            "/bin/echo",
            "props",
        ],
    ];
    for args in tries {
        let out = std::process::Command::new("systemd-run")
            .args(args)
            .stdin(std::process::Stdio::null())
            .output();
        match out {
            Ok(o) => eprintln!(
                "hubio-agent-sandboxd : diagnostic {:?} : {} ; sortie « {} » ; erreurs « {} »",
                args,
                o.status,
                String::from_utf8_lossy(&o.stdout).trim(),
                String::from_utf8_lossy(&o.stderr).trim()
            ),
            Err(e) => eprintln!("hubio-agent-sandboxd : diagnostic {args:?} : {e}"),
        }
    }
}
