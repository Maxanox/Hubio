//! `hubiod` : le démon du cœur Hubio.
//!
//! ```text
//! hubiod [--socket CHEMIN] [--components DOSSIER] [--user-agents DOSSIER] [--user-apps DOSSIER] [--user-services DOSSIER] [--policy policy.toml] [--audit audit.jsonl]
//!        [--identity peercred|declared] [--state DOSSIER] [--retention-days N] [--home DOSSIER]
//!        [--modeld SOCKET] [--model-timeout-s N] [--store-root root.json --stored SOCKET] [--updater SOCKET] [--sandbox bwrap|sandboxd:SOCKET --workspaces DOSSIER]
//! ```
//!
//! `--user-agents` : dossier des agents que l'utilisateur crée depuis
//! l'interface (`create_agent`), écrit par le cœur seul. Sans lui, ces
//! méthodes échouent.
//! `--user-services` : dossier des services que l'utilisateur installe
//! (`install_component`), écrit par le cœur seul.
//! `--user-apps` : dossier des apps générées par les agents (`app_create`),
//! écrit par le cœur seul ; les droits approuvés y sont gardés
//! (`.grants.json`). Sans lui, l'outil `app_create` échoue.
//! `--home` : racine des données de l'utilisateur, où le cœur exécute les
//! outils des agents (`~` dans les chemins).
//! `--modeld` : socket de `hubio-modeld`, à qui le cœur relaie les appels de
//! modèle des agents (`invoke_model`). Sans lui, ces appels échouent.
//! `--sandbox` : qui exécute les commandes du shell isolé des agents
//! (`shell_exec`) : `sandboxd:SOCKET` (le service `hubio-agent-sandboxd`, image système)
//! ou `bwrap` (dans le processus, pour le développement). `--workspaces` :
//! le dossier des dossiers de travail, un par tâche. Sans `--sandbox`, les
//! outils du shell échouent.
//! `--model-timeout-s` : délai d'un appel de modèle (120 s par défaut).
//! `--state` : dossier du journal des tâches (`tasks/`, `blobs/`, clé). Sans
//! lui, les tâches ne survivent pas à un redémarrage. `--retention-days` :
//! durée de conservation des contenus chiffrés (30 jours par défaut).
//!
//! `--store-root` : la racine du registre du Store, livrée dans l'image ;
//! l'état vérifié est gardé dans `<state>/store/` (exige `--state`).
//! `--stored` : socket de `hubio-stored`, le téléchargeur du Store. Sans
//! eux, la page Store dit que le Store n'est pas configuré.
//!
//! `--updater`: socket of `hubio-updaterd`. Without it, Settings › Updates
//! says that this Hubio doesn't update itself.
//!
//! `--identity` : `peercred` (défaut) identifie chaque appelant par son unité
//! systemd ; `declared` croit le champ `component` des requêtes, pour le
//! développement (`scripts/demo.sh`) seulement.

use std::path::PathBuf;

use hubio_core::Core;
use hubio_core::audit::AuditLog;
use hubio_core::identity::IdentityMode;
use hubio_core::policy::Policy;

fn main() -> anyhow::Result<()> {
    // Started only to read a document (`hubio_documents::apart`).
    if hubio_documents::apart::work_if_asked() {
        return Ok(());
    }
    let mut socket = hubio_core::client::default_socket();
    let mut components: Option<PathBuf> = None;
    let mut user_agents: Option<PathBuf> = None;
    let mut user_apps: Option<PathBuf> = None;
    let mut user_services: Option<PathBuf> = None;
    let mut policy = Policy::default();
    let mut audit: Option<PathBuf> = None;
    let mut identity = IdentityMode::Peercred;
    let mut state: Option<PathBuf> = None;
    let mut home: Option<PathBuf> = None;
    let mut modeld: Option<PathBuf> = None;
    let mut store_root: Option<PathBuf> = None;
    let mut stored: Option<PathBuf> = None;
    let mut updater: Option<PathBuf> = None;
    let mut model_timeout: Option<u64> = None;
    let mut retention = hubio_core::journal::DEFAULT_RETENTION;
    let mut sandbox: Option<String> = None;
    let mut workspaces: Option<PathBuf> = None;
    let mut webd: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| anyhow::anyhow!("{arg} attend une valeur"))
        };
        match arg.as_str() {
            "--socket" => socket = value()?.into(),
            "--components" => components = Some(value()?.into()),
            "--user-agents" => user_agents = Some(value()?.into()),
            "--user-apps" => user_apps = Some(value()?.into()),
            "--user-services" => user_services = Some(value()?.into()),
            "--policy" => policy = Policy::from_path(value()?)?,
            "--audit" => audit = Some(value()?.into()),
            "--identity" => identity = value()?.parse()?,
            "--state" => state = Some(value()?.into()),
            "--home" => home = Some(value()?.into()),
            "--modeld" => modeld = Some(value()?.into()),
            "--webd" => webd = Some(value()?.into()),
            "--store-root" => store_root = Some(value()?.into()),
            "--stored" => stored = Some(value()?.into()),
            "--updater" => updater = Some(value()?.into()),
            "--sandbox" => sandbox = Some(value()?),
            "--workspaces" => workspaces = Some(value()?.into()),
            "--model-timeout-s" => model_timeout = Some(value()?.parse()?),
            "--retention-days" => {
                let days: u64 = value()?.parse()?;
                retention = std::time::Duration::from_secs(days * 24 * 3600);
            }
            "-h" | "--help" => {
                println!(
                    "hubiod [--socket CHEMIN] [--components DOSSIER] [--user-agents DOSSIER] [--user-apps DOSSIER] [--user-services DOSSIER] [--policy policy.toml] [--audit audit.jsonl] [--identity peercred|declared] [--state DOSSIER] [--retention-days N] [--home DOSSIER] [--modeld SOCKET] [--webd SOCKET] [--model-timeout-s N] [--store-root root.json --stored SOCKET] [--updater SOCKET] [--sandbox bwrap|sandboxd:SOCKET --workspaces DOSSIER]"
                );
                return Ok(());
            }
            other => anyhow::bail!("argument inconnu : {other}"),
        }
    }

    // Notes became docs (2026-12-16): old names and paths move, once,
    // before anything reads them.
    if let Some(dir) = &state {
        let user_dirs: Vec<std::path::PathBuf> = [&user_agents, &user_apps, &user_services]
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        hubio_core::docs_migration::migrate(dir, home.as_deref(), &user_dirs);
    }
    let audit = match audit {
        Some(path) => AuditLog::open(path)?,
        None => AuditLog::in_memory(),
    };
    let mut core = Core::new(policy, audit);
    if let Some(dir) = components {
        let n = core.load_components(&dir)?;
        eprintln!(
            "hubiod : {n} composant(s) chargé(s) depuis {}",
            dir.display()
        );
    }
    if let Some(dir) = user_agents {
        let n = core.load_user_agents(&dir)?;
        eprintln!(
            "hubiod : {n} agent(s) de l'utilisateur dans {}",
            dir.display()
        );
    }
    if let Some(dir) = user_services {
        let n = core.load_user_services(&dir)?;
        eprintln!(
            "hubiod : {n} service(s) de l'utilisateur dans {}",
            dir.display()
        );
    }
    if let Some(dir) = user_apps {
        let n = core.load_user_apps(&dir)?;
        eprintln!("hubiod : {n} app(s) générée(s) dans {}", dir.display());
    }
    if let Some(dir) = home {
        core.set_home(&dir)?;
        eprintln!("hubiod : outils des agents dans {}", dir.display());
    }
    if let Some(spec) = sandbox {
        let dir = workspaces.ok_or_else(|| anyhow::anyhow!("--sandbox demande --workspaces"))?;
        let executor = hubio_agent_sandbox::Executor::parse(&spec, &dir)?;
        core.set_sandbox(executor, &dir)?;
        core.note_sandbox(&spec);
        eprintln!(
            "hubiod : shell isolé des agents par {spec}, dossiers de travail dans {}",
            dir.display()
        );
    }
    if let Some(socket) = webd {
        core.set_webd(&socket)?;
        eprintln!(
            "hubiod : recherche et lecture du Web relayées à {}",
            socket.display()
        );
    }
    if let Some(socket) = modeld {
        eprintln!("hubiod : appels de modèle relayés à {}", socket.display());
        core.set_modeld(socket);
        if let Some(s) = model_timeout {
            core.set_model_timeout(std::time::Duration::from_secs(s));
        }
    }
    if let Some(dir) = state {
        // La durée choisie dans Settings › Privacy passe devant
        // --retention-days.
        // Un fichier de réglages illisible : on n'efface rien cette fois-ci
        // (l'utilisateur a peut-être choisi « toujours »).
        match hubio_core::settings::Settings::load(&dir.join("settings.json")) {
            Ok(s) => {
                if let Some(history) = s.history {
                    retention = history.retention();
                }
            }
            Err(e) => {
                eprintln!("hubiod : settings.json illisible ({e}) : aucune conversation effacée");
                retention = std::time::Duration::MAX;
            }
        }
        let n = core.open_state(&dir, retention)?;
        // Les réglages (page Réglages) passent devant `[models]` de la politique.
        core.open_settings(dir.join("settings.json"))?;
        eprintln!("hubiod : {n} tâche(s) retrouvée(s) dans {}", dir.display());
        if let Some(root) = &store_root {
            core.open_store(root, dir.join("store"))?;
            eprintln!("hubiod : Store ouvert, racine {}", root.display());
        }
    } else if store_root.is_some() {
        anyhow::bail!("--store-root exige --state (l'état vérifié du Store y est gardé)");
    }
    if let Some(socket) = stored {
        eprintln!("hubiod : téléchargements du Store par {}", socket.display());
        core.set_stored(socket);
    }
    if let Some(socket) = updater {
        core.set_updater(socket);
    }
    // Le contenu des notes et des fichiers, suivi par un fil à part.
    if let Err(e) = core.watch_files() {
        eprintln!("hubiod : fichiers non suivis ({e:#})");
    }
    if identity == IdentityMode::Declared {
        eprintln!("hubiod : mode développement, le champ « component » des requêtes fait foi");
    }
    eprintln!("hubiod : écoute sur {}", socket.display());
    hubio_core::server::serve(socket, core, identity)
}
