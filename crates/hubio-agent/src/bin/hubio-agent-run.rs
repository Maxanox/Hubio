//! `hubio-agent-run` : le lanceur des agents.
//!
//! ```text
//! hubio-agent-run --component ID [--components DOSSIER] [--check-identity] [-- ARGUMENTS…]
//! ```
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

use hubio_agent::{Launch, resolve};
use hubio_manifest::ComponentId;
use hubio_protocol::client::{CoreClient, default_socket};
use hubio_protocol::protocol::Request;

const USAGE: &str =
    "hubio-agent-run --component ID [--components DOSSIER] [--check-identity] [-- ARGUMENTS…]";

fn main() -> anyhow::Result<()> {
    let mut component: Option<ComponentId> = None;
    let mut components = PathBuf::from("/usr/share/hubio/components");
    let mut check_identity = false;
    let mut extra: Vec<String> = Vec::new();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| anyhow::anyhow!("{arg} attend une valeur"))
        };
        match arg.as_str() {
            "--component" => component = Some(value()?.parse()?),
            "--components" => components = value()?.into(),
            "--check-identity" => check_identity = true,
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
    let component = component.ok_or_else(|| anyhow::anyhow!("--component manque\n{USAGE}"))?;

    if check_identity {
        return check(&component);
    }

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
    let dir = components.join(component.as_str());
    let manifest = hubio_manifest::Manifest::from_path(dir.join("hubio.toml"))?;
    let agents_md =
        std::fs::read_to_string(entry).map_err(|e| anyhow::anyhow!("{} : {e}", entry.display()))?;
    let skills: Vec<_> = manifest
        .agent
        .iter()
        .flat_map(|a| a.skills.iter())
        .filter_map(|s| std::fs::read_to_string(dir.join(s).join("SKILL.md")).ok())
        .filter_map(|text| hubio_agent::declarative::parse_skill(&text))
        .collect();
    let instructions = hubio_agent::declarative::instructions(&agents_md, &skills);
    eprintln!(
        "hubio-agent-run : {component} → agent déclaratif ({})",
        entry.display()
    );
    let mut sleep = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
    let mut pilot = hubio_agent::pilot::Pilot {
        port: connect()?,
        component: Some(component.clone()),
        wait_ms: 30_000,
        sleep: &mut sleep,
        max_effects: None,
    };
    pilot.serve(|task, goal, tools| {
        hubio_agent::declarative::loop_config(&manifest, &instructions, task, goal, tools)
    })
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
        !spoof.ok && spoof.error.as_deref().unwrap_or("").contains("identité"),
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
                .contains("réservée à l'utilisateur"),
        "resolve n'a pas été refusé à un agent : {resolve:?}"
    );

    println!(
        "hubio-agent-run : identité vérifiée pour {component} (usurpation refusée, resolve refusé)"
    );
    Ok(())
}
