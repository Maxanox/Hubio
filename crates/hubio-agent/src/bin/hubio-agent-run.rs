//! `hubio-agent-run` : le lanceur des agents.
//!
//! ```text
//! hubio-agent-run --component ID [--components DOSSIER]… [--check-identity] [-- ARGUMENTS…]
//! hubio-agent-run --supervise [--components DOSSIER]…
//! ```
//!
//! `--components` peut se répéter : l'agent est cherché dans chaque dossier,
//! dans l'ordre. Par défaut : `/usr/share/hubio/components` (système), puis
//! `/var/lib/hubio-agents` (agents créés par l'utilisateur).
//!
//! Un agent déclaratif relit son manifeste et ses instructions à chaque
//! nouvelle tâche : une modification faite depuis l'interface vaut pour la
//! tâche suivante, sans redémarrage.
//!
//! `--supervise` (développement, `scripts/demo.sh`) : lance un processus
//! par agent trouvé dans les dossiers, en démarre un pour chaque agent créé,
//! arrête celui d'un agent supprimé, relance celui qui s'arrête. L'image
//! n'en a pas besoin : chaque agent y a son unité (`hubio-agent@<id>`), et
//! `hubio-agents.path` démarre ou arrête celles des agents de l'utilisateur.
//!
//! Le gabarit `hubio-agent@.service` le démarre avec `--component %i`. Il lit
//! le manifeste de l'agent et remplace son image par l'exécutable `entry`
//! (agent en code), en lui passant les arguments qui suivent `--` et la
//! variable `HUBIO_COMPONENT`. Le processus garde donc l'unité, et le cœur
//! l'identifie par elle.
//!
//! `--check-identity` (lancé en `ExecStartPre=` par le gabarit) vérifie, avant
//! de démarrer l'agent, que le cœur l'identifie bien par son unité : il doit
//! se voir comme l'agent `ID`, se voir refuser une requête faite au nom d'un
//! autre composant, et se voir refuser `resolve` (réservée à l'utilisateur).
//! Le résultat va dans le journal, que `os/ci-boot.sh` lit.

use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use hubio_agent::{Launch, find_dir, list_agents, resolve};
use hubio_manifest::ComponentId;
use hubio_protocol::client::{CoreClient, default_socket};
use hubio_protocol::protocol::Request;

const USAGE: &str = "hubio-agent-run --component ID [--components DOSSIER]… [--check-identity] [-- ARGUMENTS…]\n       hubio-agent-run --supervise [--components DOSSIER]…";

fn main() -> anyhow::Result<()> {
    let mut component: Option<ComponentId> = None;
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut check_identity = false;
    let mut supervise = false;
    let mut extra: Vec<String> = Vec::new();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| anyhow::anyhow!("{arg} attend une valeur"))
        };
        match arg.as_str() {
            "--component" => component = Some(value()?.parse()?),
            "--components" => dirs.push(value()?.into()),
            "--check-identity" => check_identity = true,
            "--supervise" => supervise = true,
            "--" => {
                extra = args.by_ref().collect();
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => anyhow::bail!("argument inconnu : {other}\n{USAGE}"),
        }
    }
    if dirs.is_empty() {
        dirs = hubio_agent::DEFAULT_DIRS
            .iter()
            .map(PathBuf::from)
            .collect();
    }
    if supervise {
        return supervisor(&dirs);
    }
    let component = component.ok_or_else(|| anyhow::anyhow!("--component manque\n{USAGE}"))?;

    if check_identity {
        return check(&component);
    }

    let components = find_dir(&dirs, &component)?.to_path_buf();
    match resolve(&components, &component)? {
        Launch::Executable(path) => {
            eprintln!("hubio-agent-run : {component} → {}", path.display());
            // `exec` ne rend la main qu'en cas d'échec.
            let err = std::process::Command::new(&path)
                .args(&extra)
                .env("HUBIO_COMPONENT", component.as_str())
                .exec();
            Err(anyhow::anyhow!(
                "impossible de lancer {} : {err}",
                path.display()
            ))
        }
        Launch::Declarative(path) => declarative(&components, &component, &path),
    }
}

/// Fait tourner la boucle de Hubio pour un agent déclaratif.
fn declarative(
    components: &std::path::Path,
    component: &ComponentId,
    entry: &std::path::Path,
) -> anyhow::Result<()> {
    let (manifest, instructions) = hubio_agent::declarative::load(components, component)?;
    eprintln!(
        "hubio-agent-run : {component} → agent déclaratif ({})",
        entry.display()
    );
    let kept = std::sync::Mutex::new((manifest, instructions));
    hubio_agent::pilot::serve_many(
        connect,
        Some(component.clone()),
        30_000,
        TASKS_AT_ONCE,
        |task, goal, tools| {
            let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
            // Relu à chaque tâche : une modification vaut pour la suivante. Si
            // l'agent est illisible (en cours d'écriture, supprimé), on garde
            // la dernière version lue.
            match hubio_agent::declarative::load(components, component) {
                Ok(fresh) => *kept = fresh,
                Err(e) => eprintln!(
                    "hubio-agent-run : {component} relu sans succès ({e}), version précédente gardée"
                ),
            }
            hubio_agent::declarative::loop_config(&kept.0, &kept.1, task, goal, tools)
        },
    )
}

/// The most tasks one agent moves at the same time. How many threads Hubio
/// starts is up to the user (Settings › Limits, 8 by default).
const TASKS_AT_ONCE: usize = 16;

/// Un processus par agent, tenu à jour (voir l'en-tête). Développement
/// seulement : sous `--identity declared`, le cœur croit le composant que
/// chaque processus déclare.
fn supervisor(dirs: &[PathBuf]) -> anyhow::Result<()> {
    use std::collections::BTreeMap;
    use std::process::{Child, Command};

    let exe = std::env::current_exe()?;
    let mut children: BTreeMap<ComponentId, (Child, Instant)> = BTreeMap::new();
    eprintln!(
        "hubio-agent-run : supervision des agents de {}",
        dirs.iter()
            .map(|d| d.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    loop {
        let wanted = list_agents(dirs);
        // Arrêter ceux qui ont disparu.
        let gone: Vec<ComponentId> = children
            .keys()
            .filter(|id| !wanted.contains(id))
            .cloned()
            .collect();
        for id in gone {
            if let Some((mut child, _)) = children.remove(&id) {
                eprintln!("hubio-agent-run : {id} supprimé, arrêt");
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        // Oublier ceux qui se sont arrêtés (relancés au plus toutes les 5 s).
        children.retain(|id, (child, started)| match child.try_wait() {
            Ok(Some(status)) if started.elapsed() >= Duration::from_secs(5) => {
                eprintln!("hubio-agent-run : {id} arrêté ({status}), relance");
                false
            }
            _ => true,
        });
        // Démarrer les nouveaux.
        for id in wanted {
            if children.contains_key(&id) {
                continue;
            }
            let mut cmd = Command::new(&exe);
            cmd.arg("--component").arg(id.as_str());
            for d in dirs {
                cmd.arg("--components").arg(d);
            }
            match cmd.spawn() {
                Ok(child) => {
                    eprintln!("hubio-agent-run : {id} démarré");
                    children.insert(id, (child, Instant::now()));
                }
                Err(e) => eprintln!("hubio-agent-run : {id} non démarré : {e}"),
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Se connecte au cœur, en lui laissant quelques secondes pour démarrer.
fn connect() -> anyhow::Result<CoreClient> {
    let socket = default_socket();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match CoreClient::connect(&socket) {
            Ok(client) => return Ok(client),
            Err(e) if Instant::now() >= deadline => {
                anyhow::bail!("cœur injoignable sur {} : {e}", socket.display())
            }
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

/// Vérifie que le cœur identifie l'appelant par son unité (voir l'en-tête).
fn check(component: &ComponentId) -> anyhow::Result<()> {
    let mut core = connect()?;

    let who = core.call(&Request::Whoami)?;
    let who = who
        .result
        .ok_or_else(|| anyhow::anyhow!("whoami refusé : {}", who.error.unwrap_or_default()))?;
    anyhow::ensure!(
        who["role"] == "agent" && who["component"] == component.as_str(),
        "le cœur ne m'identifie pas comme {component} : {who}"
    );

    // Une requête faite au nom d'un autre composant doit être refusée pour
    // une raison d'identité (et non parce que la tâche n'existe pas).
    let other: ComponentId = if component.as_str() == "org.hubio.hello" {
        "org.hubio.file-sorter"
    } else {
        "org.hubio.hello"
    }
    .parse()?;
    let spoof = core.call(&Request::MyTasks {
        component: Some(other.clone()),
    })?;
    anyhow::ensure!(
        !spoof.ok && spoof.error.as_deref().unwrap_or("").contains("identity"),
        "une requête au nom de {other} n'a pas été refusée : {spoof:?}"
    );

    let resolve = core.call(&Request::Resolve {
        request: 0,
        approve: true,
        decision: None,
    })?;
    anyhow::ensure!(
        !resolve.ok
            && resolve
                .error
                .as_deref()
                .unwrap_or("")
                .contains("reserved for the user"),
        "resolve n'a pas été refusé à un agent : {resolve:?}"
    );

    println!(
        "hubio-agent-run : identité vérifiée pour {component} (usurpation refusée, resolve refusé)"
    );
    Ok(())
}
