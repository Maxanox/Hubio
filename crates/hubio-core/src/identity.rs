//! Identité de l'appelant : qui est au bout de la socket ?
//!
//! Le cœur ne croit plus ce qu'une requête dit d'elle-même. À l'acceptation
//! d'une connexion, il demande au noyau qui est le pair :
//!
//! 1. SO_PEERCRED donne le pid (et l'uid, le gid) du processus qui s'est
//!    connecté ;
//! 2. `/proc/<pid>/cgroup` donne l'unité systemd qui contient ce processus ;
//! 3. une table fixe donne le rôle : `hubio-agent@<id>.service` est l'agent
//!    `<id>` ; le compte `hubio-shell` (ou l'unité `hubio-shell.service`)
//!    parle au nom de l'utilisateur ; tout le reste est refusé.
//!
//! Le shell est reconnu par son compte plutôt que par son unité : il ouvre
//! une session logind (PAM, pour obtenir l'écran), et ses processus passent
//! alors dans `user.slice/…/session-N.scope`. Les apps Linux que lance le
//! compositeur (Steam, voir docs/jeux.md) tournent aussi sous ce compte : il
//! les lance dans bubblewrap, qui leur cache /run/hubio et la socket de
//! contrôle, pour qu'elles ne puissent pas joindre le cœur au nom de
//! l'utilisateur. Elles auront leur propre compte (et leur identité) quand
//! les apps Linux seront isolées pour de bon.
//!
//! Entre la lecture du pid et celle du cgroup, le processus pourrait mourir
//! et son pid être réattribué. On relit donc l'heure de démarrage du
//! processus (`/proc/<pid>/stat`) avant et après : si elle change, ce n'est
//! plus le même processus, et la connexion est refusée.
//!
//! Seul ce module connaît Linux (SO_PEERCRED, procfs, cgroups v2, systemd).
//! Le reste du cœur ne voit qu'un [`Peer`].
//!
//! En développement (`hubiod --identity declared`), le cœur garde l'ancien
//! comportement : il croit le champ `component` des requêtes. L'image ne
//! l'utilise jamais.

use std::os::unix::net::UnixStream;
use std::path::Path;

use hubio_manifest::ComponentId;
use serde::Serialize;

/// Préfixe et suffixe de l'unité d'un agent : `hubio-agent@<id>.service`.
const AGENT_UNIT_PREFIX: &str = "hubio-agent@";
const UNIT_SUFFIX: &str = ".service";
/// L'unité du shell, qui parle au nom de l'utilisateur.
const SHELL_UNIT: &str = "hubio-shell.service";
/// The unit that speaks MCP for connected agents.
const CONNECTOR_UNIT: &str = "hubio-mcpd.service";
/// Le compte du shell (`os/files/usr/lib/sysusers.d/hubio.conf`).
const SHELL_ACCOUNT: &str = "hubio-shell";

/// L'appelant, tel que le cœur l'a établi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "role", content = "component", rename_all = "lowercase")]
pub enum Peer {
    /// Mode développement : le cœur croit le champ `component` des requêtes
    /// et n'impose aucun rôle.
    Declared,
    /// Le shell, au nom de l'utilisateur.
    User,
    /// Un agent, identifié par son unité.
    Agent(ComponentId),
    /// `hubio-mcpd`: relays agents that run elsewhere. No right of its own,
    /// each request carries the token of a connection (`connections.rs`).
    Connector,
}

/// Comment le serveur établit l'identité des connexions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityMode {
    /// SO_PEERCRED + unité systemd. Le défaut, et le seul mode de l'image.
    Peercred,
    /// Développement et tests : le champ `component` fait foi.
    Declared,
}

impl std::str::FromStr for IdentityMode {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "peercred" => Ok(Self::Peercred),
            "declared" => Ok(Self::Declared),
            other => anyhow::bail!("unknown identity mode: {other} (peercred or declared)"),
        }
    }
}

/// Établit l'identité du pair d'une connexion.
pub fn identify(stream: &UnixStream, mode: IdentityMode) -> anyhow::Result<Peer> {
    match mode {
        IdentityMode::Declared => Ok(Peer::Declared),
        IdentityMode::Peercred => {
            let cred = rustix::net::sockopt::socket_peercred(stream)?;
            if account_uid(SHELL_ACCOUNT, Path::new("/etc/passwd")) == Some(cred.uid.as_raw()) {
                return Ok(Peer::User);
            }
            identify_pid(cred.pid.as_raw_pid(), Path::new("/proc"))
        }
    }
}

/// Établit l'identité d'un processus d'après son unité systemd.
/// `proc` est la racine de procfs (un autre dossier dans les tests).
fn identify_pid(pid: i32, proc: &Path) -> anyhow::Result<Peer> {
    let dir = proc.join(pid.to_string());
    let started = start_time(&dir)?;
    let cgroup = std::fs::read_to_string(dir.join("cgroup"))
        .map_err(|e| anyhow::anyhow!("cgroup of process {pid} unreadable: {e}"))?;
    anyhow::ensure!(
        start_time(&dir)? == started,
        "process {pid} changed during its identification"
    );
    peer_from_cgroup(&cgroup)
}

/// L'uid d'un compte, lu dans `passwd` (sysusers y écrit les comptes
/// système).
fn account_uid(name: &str, passwd: &Path) -> Option<u32> {
    std::fs::read_to_string(passwd)
        .ok()?
        .lines()
        .find_map(|line| {
            let mut fields = line.split(':');
            (fields.next()? == name)
                .then(|| fields.nth(1)?.parse().ok())
                .flatten()
        })
}

/// L'heure de démarrage du processus (22ᵉ champ de `/proc/<pid>/stat`, en
/// tops d'horloge depuis le démarrage). Avec le pid, elle identifie un
/// processus de façon unique.
fn start_time(dir: &Path) -> anyhow::Result<u64> {
    let stat = std::fs::read_to_string(dir.join("stat"))?;
    // Le 2ᵉ champ (le nom, entre parenthèses) peut contenir des espaces : on
    // repart de la dernière parenthèse fermante. Les champs suivants
    // commencent au 3ᵉ ; le 22ᵉ est donc le 20ᵉ après la parenthèse.
    let rest = stat
        .rsplit_once(')')
        .map(|(_, rest)| rest)
        .ok_or_else(|| anyhow::anyhow!("/proc/<pid>/stat unreadable"))?;
    rest.split_whitespace()
        .nth(19)
        .and_then(|f| f.parse().ok())
        .ok_or_else(|| anyhow::anyhow!("/proc/<pid>/stat: start time missing"))
}

/// Le rôle qui correspond au contenu de `/proc/<pid>/cgroup` (cgroups v2 :
/// une ligne `0::/chemin`). La dernière composante en `.service` du chemin
/// est l'unité.
pub fn peer_from_cgroup(cgroup: &str) -> anyhow::Result<Peer> {
    let path = cgroup
        .lines()
        .find_map(|line| line.strip_prefix("0::"))
        .ok_or_else(|| anyhow::anyhow!("no cgroup v2 for the caller"))?;
    let unit = path
        .rsplit('/')
        .find(|c| c.ends_with(UNIT_SUFFIX))
        .ok_or_else(|| anyhow::anyhow!("caller outside any systemd unit ({path})"))?;
    if unit == SHELL_UNIT {
        return Ok(Peer::User);
    }
    if unit == CONNECTOR_UNIT {
        return Ok(Peer::Connector);
    }
    if let Some(id) = unit
        .strip_prefix(AGENT_UNIT_PREFIX)
        .and_then(|rest| rest.strip_suffix(UNIT_SUFFIX))
    {
        let id: ComponentId = id
            .parse()
            .map_err(|e| anyhow::anyhow!("unit {unit}: invalid agent identifier: {e}"))?;
        return Ok(Peer::Agent(id));
    }
    anyhow::bail!("unrecognized caller: unit {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_and_shell_units() {
        let agent = peer_from_cgroup(
            "0::/system.slice/system-hubio\\x2dagent.slice/hubio-agent@org.hubio.file-sorter.service\n",
        )
        .unwrap();
        assert_eq!(agent, Peer::Agent("org.hubio.file-sorter".parse().unwrap()));
        assert_eq!(
            peer_from_cgroup("0::/system.slice/hubio-shell.service").unwrap(),
            Peer::User
        );
        assert_eq!(
            peer_from_cgroup("0::/system.slice/hubio-mcpd.service").unwrap(),
            Peer::Connector
        );
    }

    #[test]
    fn everything_else_is_refused() {
        for cgroup in [
            "0::/system.slice/sshd.service",
            "0::/user.slice/user-1000.slice/session-2.scope",
            "0::/",
            "",
            "1:name=systemd:/system.slice/hubio-shell.service",
            "0::/system.slice/hubio-agent@.service",
            "0::/system.slice/hubio-agent@Pas Un Id.service",
            "0::/system.slice/hubio-shell.service.d/x",
        ] {
            assert!(peer_from_cgroup(cgroup).is_err(), "{cgroup:?}");
        }
    }

    #[test]
    fn a_process_that_changes_is_refused() {
        let proc = tempfile::tempdir().unwrap();
        let dir = proc.path().join("42");
        std::fs::create_dir(&dir).unwrap();
        let stat = |start: u64| {
            format!(
                "42 (nom (bizarre) ) S 1 42 42 0 -1 4194560 0 0 0 0 0 0 0 0 20 0 1 0 {start} 0 0"
            )
        };
        std::fs::write(dir.join("stat"), stat(1234)).unwrap();
        std::fs::write(dir.join("cgroup"), "0::/system.slice/hubio-shell.service\n").unwrap();
        assert_eq!(start_time(&dir).unwrap(), 1234);
        assert_eq!(identify_pid(42, proc.path()).unwrap(), Peer::User);
        assert!(identify_pid(43, proc.path()).is_err());
    }

    #[test]
    fn shell_account_uid() {
        let dir = tempfile::tempdir().unwrap();
        let passwd = dir.path().join("passwd");
        std::fs::write(
            &passwd,
            "root:x:0:0:root:/root:/bin/bash\nhubio-shell:x:976:975:Hubio - shell:/var/lib/hubio-shell:/usr/sbin/nologin\n",
        )
        .unwrap();
        assert_eq!(account_uid("hubio-shell", &passwd), Some(976));
        assert_eq!(account_uid("hubio-agent", &passwd), None);
        assert_eq!(account_uid("hubio-shell", &dir.path().join("absent")), None);
    }

    #[test]
    fn peercred_on_a_real_socket() {
        // Ce processus de test n'est ni le shell ni un agent : refusé, sans
        // paniquer, avec une raison lisible.
        let (a, _b) = UnixStream::pair().unwrap();
        assert_eq!(
            identify(&a, IdentityMode::Declared).unwrap(),
            Peer::Declared
        );
        if Path::new("/proc/self/cgroup").exists() {
            let err = identify(&a, IdentityMode::Peercred)
                .unwrap_err()
                .to_string();
            assert!(!err.is_empty());
        }
    }
}
