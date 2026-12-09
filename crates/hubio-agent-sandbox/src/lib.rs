//! Le bac à sable des commandes d'agents : un shell isolé par tâche.
//!
//! Chaque appel de `shell_exec` lance `sh -c <commande>` dans un bac à sable
//! neuf, qui ne voit que le **dossier de travail de la tâche** (monté sur
//! `/work`) et le système en lecture seule. Pas de réseau (seule l'interface
//! `lo` existe, et seules les sockets Unix sont permises), pas de dossier
//! personnel, aucune socket Hubio, aucun bus système. Le dossier de travail
//! survit entre deux appels de la même tâche ; rien d'autre ne survit (les
//! processus restés en arrière-plan sont tués à la fin de l'appel).
//!
//! Ce qui sort du bac à sable n'en sort que par le cœur : la sortie de la
//! commande lui revient (tronquée), et les fichiers passent par les outils
//! `shell_import` / `shell_export`, gouvernés par les capabilities et les
//! étiquettes comme les autres.
//!
//! Deux moteurs :
//!
//! - [`Backend::Systemd`] : une unité transitoire (`systemd-run`) avec un
//!   jeu de propriétés **fixé ici**, sous un compte dédié (`hubio-agent-sandbox`).
//!   Il faut être root : c'est `hubio-agent-sandboxd`, service séparé, qui le fait, à
//!   la demande du seul cœur (identifié par `SO_PEERCRED`). Le cœur, lui,
//!   reste sans privilège : compromis, il peut lancer des bacs à sable, rien
//!   d'autre.
//! - [`Backend::Bwrap`] : `bwrap` (bubblewrap), sans privilège, pour le
//!   développement et les tests. Mêmes règles : `/usr` en lecture seule,
//!   `/work`, pas de réseau.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Ce qu'on garde au plus de chaque flux (le cœur tronque encore à 16 Kio
/// ce qu'il rend à l'agent).
pub const MAX_CAPTURE: usize = 64 * 1024;

/// Délai par défaut d'une commande, en secondes.
pub const DEFAULT_TIMEOUT: u64 = 60;

/// Une commande à lancer dans le bac à sable d'une tâche.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub task: u64,
    /// Passée à `sh -c`.
    pub command: String,
    pub timeout_secs: u64,
}

/// Le résultat d'une commande.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// `None` si la commande a été tuée (délai dépassé, mémoire).
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    /// Une sortie dépassait [`MAX_CAPTURE`].
    pub truncated: bool,
}

/// Limites de chaque exécution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Délai maximal accepté, en secondes.
    pub max_timeout: u64,
    /// Mémoire maximale, en Mio (moteur systemd).
    pub memory_mib: u64,
    /// Nombre maximal de processus et fils (moteur systemd).
    pub tasks: u64,
    /// Part de CPU, en pourcentage d'un cœur (moteur systemd).
    pub cpu_percent: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_timeout: 600,
            memory_mib: 1024,
            tasks: 256,
            cpu_percent: 200,
        }
    }
}

/// Le moteur d'isolation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backend {
    /// Unité systemd transitoire, sous le compte `user` (root requis).
    Systemd { user: String },
    /// bubblewrap, sans privilège (développement, tests).
    Bwrap,
}

/// Un bac à sable : un moteur, le dossier des dossiers de travail, des limites.
#[derive(Debug, Clone)]
pub struct Sandbox {
    pub backend: Backend,
    /// Contient un dossier par tâche, nommé par son numéro.
    pub workspaces: PathBuf,
    pub limits: Limits,
}

/// Le dossier de travail d'une tâche, relatif au dossier des dossiers de
/// travail.
pub fn workspace_name(task: u64) -> String {
    task.to_string()
}

impl Sandbox {
    pub fn new(backend: Backend, workspaces: impl Into<PathBuf>) -> Self {
        Self {
            backend,
            workspaces: workspaces.into(),
            limits: Limits::default(),
        }
    }

    /// Crée (si besoin) et rend le dossier de travail d'une tâche. Mode
    /// `2770` : le groupe du bac à sable, que le cœur partage, y lit et
    /// écrit ; personne d'autre.
    pub fn workspace(&self, task: u64) -> anyhow::Result<PathBuf> {
        let dir = self.workspaces.join(workspace_name(task));
        if !dir.is_dir() {
            std::fs::create_dir_all(&dir)?;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o2770))?;
        }
        Ok(dir)
    }

    /// Lance une commande et attend sa fin (ou le délai).
    pub fn run(&self, request: &Request) -> anyhow::Result<Reply> {
        anyhow::ensure!(!request.command.is_empty(), "commande vide");
        anyhow::ensure!(
            !request.command.contains('\0'),
            "commande : caractère nul interdit"
        );
        let timeout = request.timeout_secs.clamp(1, self.limits.max_timeout);
        let work = self.workspace(request.task)?;
        match &self.backend {
            Backend::Bwrap => {
                let mut cmd = bwrap_command(&work, &request.command);
                capture(&mut cmd, Duration::from_secs(timeout), || {})
            }
            Backend::Systemd { user } => {
                let unit = format!(
                    "hubio-agent-sandbox-{}-{}",
                    request.task,
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or_default()
                );
                anyhow::ensure!(
                    Path::new("/work").is_dir(),
                    "/work manque : il doit exister dans l'image système (point de montage du dossier de travail)"
                );
                // Pas de `--pipe` : passer nos descripteurs à systemd par le
                // bus échoue sur Fedora (« Connection reset by peer »). La
                // sortie va dans des fichiers que l'unité ne voit pas
                // (`.sorties/`, hors de son `/work`), lus puis effacés ici.
                let outputs = self.workspaces.join(".sorties");
                std::fs::create_dir_all(&outputs)?;
                std::fs::set_permissions(&outputs, std::fs::Permissions::from_mode(0o700))?;
                let out = outputs.join(format!("{unit}.out"));
                let err = outputs.join(format!("{unit}.err"));
                let mut cmd = systemd_command(
                    &unit,
                    user,
                    &work,
                    (&out, &err),
                    &request.command,
                    timeout,
                    &self.limits,
                );
                // Filet : si l'unité survit au délai (RuntimeMaxSec devrait
                // l'avoir arrêtée), on la tue.
                let started = Instant::now();
                let launcher = capture(&mut cmd, Duration::from_secs(timeout + 5), || {
                    let _ = Command::new("systemctl")
                        .args(["kill", "--signal=SIGKILL", &format!("{unit}.service")])
                        .status();
                });
                let stdout = read_capped(&out);
                let stderr = read_capped(&err);
                let _ = std::fs::remove_file(&out);
                let _ = std::fs::remove_file(&err);
                let mut reply = launcher?;
                let (Some((stdout, cut_out)), Some((stderr, cut_err))) = (stdout, stderr) else {
                    anyhow::bail!("systemd-run : {}", reply.stderr.trim());
                };
                reply.stdout = stdout;
                reply.stderr = stderr;
                reply.truncated = cut_out || cut_err;
                // RuntimeMaxSec tue l'unité : systemd-run sort en erreur une
                // fois le délai écoulé.
                if reply.exit_code != Some(0) && started.elapsed() >= Duration::from_secs(timeout) {
                    reply.timed_out = true;
                    reply.exit_code = None;
                }
                Ok(reply)
            }
        }
    }

    /// Vérifie l'isolation : écriture dans `/work`, aucune interface réseau
    /// hors `lo`, données de Hubio et dossiers personnels invisibles.
    pub fn self_test(&self) -> anyhow::Result<()> {
        let reply = self.run(&Request {
            task: 0,
            command: SELF_TEST.into(),
            timeout_secs: 30,
        })?;
        let code = self.run(&Request {
            task: 0,
            command: "exit 3".into(),
            timeout_secs: 30,
        })?;
        let _ = std::fs::remove_dir_all(self.workspaces.join(workspace_name(0)));
        anyhow::ensure!(
            code.exit_code == Some(3),
            "code de sortie non transmis : {:?}",
            code.exit_code
        );
        let out = reply.stdout.trim();
        anyhow::ensure!(
            reply.exit_code == Some(0) && out == "ok sans-réseau isolé",
            "bac à sable non conforme : code {:?}, sortie « {out} », erreurs « {} »",
            reply.exit_code,
            reply.stderr.trim()
        );
        Ok(())
    }
}

/// La commande du test d'isolation (voir [`Sandbox::self_test`]).
const SELF_TEST: &str = r#"echo ok > sonde && w=$(cat sonde) && rm sonde
n=$(tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' ' | grep -v '^lo$' | tr '\n' ' ')
v=isolé
for p in /var/lib/hubio /run/hubio /run/hubio-agent-sandboxd /run/dbus /home/* /root/*; do [ -e "$p" ] && v="visible:$p"; done
echo "$w ${n:-sans-réseau} $v""#;

fn bwrap_command(work: &Path, command: &str) -> Command {
    let mut cmd = Command::new("bwrap");
    cmd.args([
        "--unshare-all",
        "--die-with-parent",
        "--new-session",
        "--clearenv",
        "--setenv",
        "PATH",
        "/usr/local/bin:/usr/bin:/bin",
        "--setenv",
        "HOME",
        "/work",
        "--setenv",
        "LANG",
        "C.UTF-8",
        "--ro-bind",
        "/usr",
        "/usr",
        "--symlink",
        "usr/bin",
        "/bin",
        "--symlink",
        "usr/sbin",
        "/sbin",
        "--symlink",
        "usr/lib",
        "/lib",
        "--symlink",
        "usr/lib64",
        "/lib64",
        "--ro-bind-try",
        "/etc/alternatives",
        "/etc/alternatives",
        "--ro-bind-try",
        "/etc/ld.so.cache",
        "/etc/ld.so.cache",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--tmpfs",
        "/tmp",
        "--bind",
    ]);
    cmd.arg(work)
        .args(["/work", "--chdir", "/work", "sh", "-c", command]);
    cmd
}

/// La ligne `systemd-run` : toutes les propriétés sont fixées ici, rien ne
/// vient de l'appelant sauf la commande, la tâche et le délai.
fn systemd_command(
    unit: &str,
    user: &str,
    work: &Path,
    (out, err): (&Path, &Path),
    command: &str,
    timeout: u64,
    limits: &Limits,
) -> Command {
    let props = [
        format!("User={user}"),
        format!("Group={user}"),
        "UMask=0007".into(),
        format!("BindPaths={}:/work", work.display()),
        "WorkingDirectory=/work".into(),
        "Environment=HOME=/work LANG=C.UTF-8 PATH=/usr/local/bin:/usr/bin:/bin".into(),
        // Système en lecture seule, rien de l'utilisateur ni de Hubio.
        "ProtectSystem=strict".into(),
        "ProtectHome=tmpfs".into(),
        "TemporaryFileSystem=/var /run /srv /mnt /media /opt".into(),
        "PrivateTmp=yes".into(),
        "PrivateDevices=yes".into(),
        "PrivateIPC=yes".into(),
        "ProtectProc=invisible".into(),
        "ProtectKernelTunables=yes".into(),
        "ProtectKernelModules=yes".into(),
        "ProtectKernelLogs=yes".into(),
        "ProtectControlGroups=yes".into(),
        "ProtectClock=yes".into(),
        "ProtectHostname=yes".into(),
        // Pas de réseau.
        "PrivateNetwork=yes".into(),
        "IPAddressDeny=any".into(),
        "RestrictAddressFamilies=AF_UNIX".into(),
        // Pas d'élévation.
        "NoNewPrivileges=yes".into(),
        "CapabilityBoundingSet=".into(),
        "RestrictSUIDSGID=yes".into(),
        "RestrictNamespaces=yes".into(),
        "RestrictRealtime=yes".into(),
        "LockPersonality=yes".into(),
        "SystemCallArchitectures=native".into(),
        "SystemCallFilter=@system-service".into(),
        // Ressources.
        format!("RuntimeMaxSec={timeout}"),
        format!("MemoryMax={}M", limits.memory_mib),
        "MemorySwapMax=0".into(),
        format!("TasksMax={}", limits.tasks),
        format!("CPUQuota={}%", limits.cpu_percent),
        "LimitCORE=0".into(),
        // Taille maximale d'un fichier écrit (sorties comprises).
        "LimitFSIZE=1G".into(),
        format!("StandardOutput=truncate:{}", out.display()),
        format!("StandardError=truncate:{}", err.display()),
    ];
    let mut cmd = Command::new("systemd-run");
    cmd.args([
        "--quiet",
        "--wait",
        "--collect",
        "--service-type=exec",
        &format!("--unit={unit}"),
        "--description=Hubio : commande d'agent (bac à sable)",
    ]);
    for p in props {
        cmd.arg("-p").arg(p);
    }
    cmd.args(["--", "/bin/sh", "-c", command]);
    cmd
}

/// Les [`MAX_CAPTURE`] premiers octets d'un fichier de sortie, et s'il en
/// avait plus. `None` si le fichier n'existe pas (l'unité n'a pas démarré).
fn read_capped(path: &Path) -> Option<(String, bool)> {
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut kept = Vec::new();
    file.take(MAX_CAPTURE as u64).read_to_end(&mut kept).ok()?;
    Some((
        String::from_utf8_lossy(&kept).into_owned(),
        len > MAX_CAPTURE as u64,
    ))
}

/// Lit un flux jusqu'au bout en ne gardant que [`MAX_CAPTURE`] octets.
fn drain(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<(Vec<u8>, bool)> {
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut cut = false;
        let mut buf = [0u8; 8192];
        loop {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let room = MAX_CAPTURE.saturating_sub(kept.len());
                    kept.extend_from_slice(&buf[..n.min(room)]);
                    cut |= n > room;
                }
            }
        }
        (kept, cut)
    })
}

fn capture(cmd: &mut Command, timeout: Duration, on_timeout: impl Fn()) -> anyhow::Result<Reply> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child: Child = cmd.spawn().map_err(|e| {
        anyhow::anyhow!(
            "lancement de {} impossible : {e}",
            cmd.get_program().to_string_lossy()
        )
    })?;
    let out = drain(child.stdout.take().expect("stdout"));
    let err = drain(child.stderr.take().expect("stderr"));
    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            timed_out = true;
            on_timeout();
            let _ = child.kill();
            break child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (stdout, cut_out) = out.join().unwrap_or_default();
    let (stderr, cut_err) = err.join().unwrap_or_default();
    Ok(Reply {
        exit_code: if timed_out { None } else { status.code() },
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        timed_out,
        truncated: cut_out || cut_err,
    })
}

/// Qui exécute les commandes, vu du cœur.
#[derive(Debug, Clone)]
pub enum Executor {
    /// Dans le processus du cœur (moteur bwrap, développement).
    Local(Sandbox),
    /// Par `hubio-agent-sandboxd`, à travers sa socket (image système).
    Daemon(PathBuf),
}

impl Executor {
    /// `bwrap` ou `sandboxd:/run/hubio-agent-sandboxd/sandboxd.sock`.
    pub fn parse(spec: &str, workspaces: &Path) -> anyhow::Result<Self> {
        match spec.split_once(':') {
            _ if spec == "bwrap" => Ok(Self::Local(Sandbox::new(Backend::Bwrap, workspaces))),
            Some(("sandboxd", socket)) if !socket.is_empty() => Ok(Self::Daemon(socket.into())),
            _ => anyhow::bail!("bac à sable inconnu : {spec} (bwrap ou sandboxd:SOCKET)"),
        }
    }

    pub fn run(&self, request: &Request) -> anyhow::Result<Reply> {
        match self {
            Self::Local(sandbox) => sandbox.run(request),
            Self::Daemon(socket) => call(socket, request),
        }
    }
}

/// Réponse de `hubio-agent-sandboxd` sur sa socket.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Wire {
    Done(Reply),
    Error(String),
}

/// Envoie une requête à `hubio-agent-sandboxd` (une ligne JSON, une ligne en retour).
pub fn call(socket: &Path, request: &Request) -> anyhow::Result<Reply> {
    let mut stream = UnixStream::connect(socket).map_err(|e| {
        anyhow::anyhow!(
            "hubio-agent-sandboxd ({}) injoignable : {e}",
            socket.display()
        )
    })?;
    let mut line = serde_json::to_string(request)?;
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer)?;
    match serde_json::from_str(&answer)? {
        Wire::Done(reply) => Ok(reply),
        Wire::Error(message) => anyhow::bail!("{message}"),
    }
}

/// Sert les requêtes du cœur : un fil par connexion, une requête par
/// connexion. Seul `allowed_uid` (le compte de `hubiod`) est servi.
pub fn serve(listener: UnixListener, sandbox: Sandbox, allowed_uid: u32) -> anyhow::Result<()> {
    let sandbox = std::sync::Arc::new(sandbox);
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let sandbox = std::sync::Arc::clone(&sandbox);
        std::thread::spawn(move || {
            let reply = handle(&stream, &sandbox, allowed_uid);
            let wire = match reply {
                Ok(reply) => Wire::Done(reply),
                Err(e) => Wire::Error(e.to_string()),
            };
            if let Ok(mut line) = serde_json::to_string(&wire) {
                line.push('\n');
                let _ = (&stream).write_all(line.as_bytes());
            }
        });
    }
    Ok(())
}

fn handle(stream: &UnixStream, sandbox: &Sandbox, allowed_uid: u32) -> anyhow::Result<Reply> {
    let cred = rustix::net::sockopt::socket_peercred(stream)?;
    let uid = cred.uid.as_raw();
    anyhow::ensure!(uid == allowed_uid, "appelant refusé (uid {uid})");
    let mut line = String::new();
    BufReader::new(stream.take(1024 * 1024)).read_line(&mut line)?;
    let request: Request = serde_json::from_str(&line)?;
    anyhow::ensure!(request.task != 0, "tâche 0 réservée au test d'isolation");
    eprintln!(
        "hubio-agent-sandboxd : tâche {}, commande de {} octets, délai {} s",
        request.task,
        request.command.len(),
        request.timeout_secs
    );
    sandbox.run(&request)
}

/// L'uid d'un compte, lu dans `/etc/passwd`.
pub fn uid_of(user: &str) -> anyhow::Result<u32> {
    let passwd = std::fs::read_to_string("/etc/passwd")?;
    passwd
        .lines()
        .filter_map(|l| {
            let mut f = l.split(':');
            Some((f.next()?, f.nth(1)?))
        })
        .find(|(name, _)| *name == user)
        .and_then(|(_, uid)| uid.parse().ok())
        .ok_or_else(|| anyhow::anyhow!("compte {user} introuvable dans /etc/passwd"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// bwrap marche-t-il ici ? (absent, ou espaces de noms interdits, sur
    /// certaines machines de CI : les tests d'isolation sont alors sautés).
    fn sandbox() -> Option<(tempfile::TempDir, Sandbox)> {
        let dir = tempfile::tempdir().unwrap();
        let sb = Sandbox::new(Backend::Bwrap, dir.path());
        match sb.run(&Request {
            task: 1,
            command: "true".into(),
            timeout_secs: 10,
        }) {
            Ok(r) if r.exit_code == Some(0) => Some((dir, sb)),
            other => {
                eprintln!("bwrap indisponible, test sauté : {other:?}");
                None
            }
        }
    }

    fn run(sb: &Sandbox, task: u64, command: &str) -> Reply {
        sb.run(&Request {
            task,
            command: command.into(),
            timeout_secs: 10,
        })
        .unwrap()
    }

    #[test]
    fn isolation_self_test() {
        let Some((_dir, sb)) = sandbox() else { return };
        sb.self_test().unwrap();
    }

    #[test]
    fn workspace_persists_per_task() {
        let Some((dir, sb)) = sandbox() else { return };
        let r = run(&sb, 7, "echo bonjour > a.txt && pwd");
        assert_eq!(r.exit_code, Some(0), "{r:?}");
        assert_eq!(r.stdout.trim(), "/work");
        assert_eq!(run(&sb, 7, "cat a.txt").stdout, "bonjour\n");
        // Une autre tâche ne voit pas ce dossier.
        let r = run(&sb, 8, "ls /work; cat a.txt");
        assert_ne!(r.exit_code, Some(0));
        assert!(dir.path().join("7/a.txt").is_file());
        assert!(!dir.path().join("8/a.txt").exists());
    }

    #[test]
    fn no_host_files_and_exit_codes() {
        let Some((dir, sb)) = sandbox() else { return };
        std::fs::write(dir.path().join("secret"), "x").unwrap();
        let r = run(&sb, 3, "ls ..; cat ../secret; exit 3");
        assert_eq!(r.exit_code, Some(3));
        assert!(!r.stdout.contains("secret"), "{r:?}");
        let r = run(&sb, 3, "echo erreur >&2");
        assert_eq!(r.stderr, "erreur\n");
    }

    #[test]
    fn timeout_kills() {
        let Some((_dir, sb)) = sandbox() else { return };
        let started = Instant::now();
        let r = sb
            .run(&Request {
                task: 4,
                command: "sleep 30".into(),
                timeout_secs: 1,
            })
            .unwrap();
        assert!(r.timed_out && r.exit_code.is_none(), "{r:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn output_is_capped() {
        let Some((_dir, sb)) = sandbox() else { return };
        let r = run(&sb, 5, "head -c 200000 /dev/zero | tr '\\0' a");
        assert!(r.truncated);
        assert_eq!(r.stdout.len(), MAX_CAPTURE);
    }

    #[test]
    fn executor_specs() {
        let ws = Path::new("/tmp/ws");
        assert!(matches!(
            Executor::parse("bwrap", ws),
            Ok(Executor::Local(_))
        ));
        assert!(matches!(
            Executor::parse("sandboxd:/run/x.sock", ws),
            Ok(Executor::Daemon(p)) if p == Path::new("/run/x.sock")
        ));
        assert!(Executor::parse("docker", ws).is_err());
        assert!(Executor::parse("sandboxd:", ws).is_err());
    }

    #[test]
    fn systemd_properties_are_fixed() {
        let cmd = systemd_command(
            "hubio-agent-sandbox-1-2",
            "hubio-agent-sandbox",
            Path::new("/var/lib/hubio-agent-sandbox/1"),
            (Path::new("/o/x.out"), Path::new("/o/x.err")),
            "ls",
            30,
            &Limits::default(),
        );
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        for wanted in [
            "PrivateNetwork=yes",
            "ProtectHome=tmpfs",
            "BindPaths=/var/lib/hubio-agent-sandbox/1:/work",
            "RuntimeMaxSec=30",
            "User=hubio-agent-sandbox",
            "StandardOutput=truncate:/o/x.out",
        ] {
            assert!(args.iter().any(|a| a == wanted), "{wanted} absent");
        }
        assert_eq!(&args[args.len() - 4..], ["--", "/bin/sh", "-c", "ls"]);
    }

    #[test]
    fn sandboxd_round_trip_and_peer_check() {
        let Some((dir, sb)) = sandbox() else { return };
        let socket = dir.path().join("sandboxd.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let me = rustix::process::getuid().as_raw();
        let sb2 = sb.clone();
        std::thread::spawn(move || serve(listener, sb2, me));
        let req = Request {
            task: 9,
            command: "echo via sandboxd".into(),
            timeout_secs: 5,
        };
        assert_eq!(call(&socket, &req).unwrap().stdout, "via sandboxd\n");
        // Un autre uid est refusé.
        let socket2 = dir.path().join("sandboxd2.sock");
        let listener = UnixListener::bind(&socket2).unwrap();
        std::thread::spawn(move || serve(listener, sb, me + 1));
        let err = call(&socket2, &req).unwrap_err().to_string();
        assert!(err.contains("appelant refusé"), "{err}");
    }
}
