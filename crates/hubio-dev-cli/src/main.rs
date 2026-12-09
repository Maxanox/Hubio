//! `hubio-dev-cli` : la CLI de développement de Hubio.
//!
//! Une seule commande pour les tâches du dépôt : construire l'image, la
//! démarrer dans QEMU, lancer la démo, passer des modèles au banc, etc.
//! Les scripts (`os/*.sh`, `scripts/*.sh`) restent la référence : cette CLI
//! les lance avec les bonnes variables, et ajoute une aide, l'autocomplétion
//! et une vérification des prérequis. L'interface (commandes, options, aide)
//! est en anglais ; les commentaires restent en français comme le reste du dépôt.

use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use anyhow::{Context, Result, bail};
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;

const BIN: &str = "hubio-dev-cli";

#[derive(Parser)]
#[command(
    name = BIN,
    version,
    about = "Hubio development CLI",
    long_about = "Hubio development CLI: system image, QEMU VM, demo, model bench, WASM \
                  components, UI and checks.\n\n\
                  Without installing: `cargo dev <command>` from the repository.\n\
                  Installed (`cargo install --path crates/hubio-dev-cli`): `hubio-dev-cli <command>` \
                  from any folder of the repository (or set HUBIO_ROOT).",
    after_help = "Examples:\n  \
                  hubio-dev-cli doctor\n  \
                  hubio-dev-cli image --no-servo\n  \
                  hubio-dev-cli vm\n  \
                  hubio-dev-cli demo headless\n  \
                  hubio-dev-cli bench models/*.gguf --trials 5"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Check the required tools (podman, QEMU, OVMF, KVM, llama-server…)
    Doctor,
    /// Build the system image and the qcow2 disk for QEMU (os/build.sh)
    Image(Image),
    /// Boot the Hubio disk in QEMU (os/run-qemu.sh)
    Vm(Vm),
    /// Open a root SSH session in the VM started by `vm`
    Ssh(Ssh),
    /// Run the demo on this machine: core, agents and shell (scripts/demo.sh)
    Demo(Demo),
    /// Benchmark GGUF models and append to the report (scripts/banc.sh)
    Bench(Bench),
    /// Build the WASM components in components/*/source (scripts/build-components.sh)
    Components,
    /// Build the SvelteKit UI into ui/build
    Ui,
    /// Run the CI checks: format, clippy and tests
    Check(Check),
    /// Print the completion script for a shell (zsh, bash, fish…)
    Completions {
        /// Target shell
        shell: Shell,
    },
}

#[derive(Args)]
struct Image {
    /// Without Servo: faster to build, the image shell is text-only
    #[arg(long)]
    no_servo: bool,
    /// Disk filesystem (default: ext4 on WSL, xfs elsewhere)
    #[arg(long, value_enum)]
    fs: Option<Filesystem>,
    /// Public SSH key that opens the VM root account (default: ~/.ssh/id_ed25519.pub)
    #[arg(long, value_name = "FILE")]
    ssh_key: Option<PathBuf>,
    /// Container image name (default: localhost/hubio:dev)
    #[arg(long, value_name = "NAME")]
    image_name: Option<String>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Filesystem {
    Ext4,
    Xfs,
}

#[derive(Args)]
struct Vm {
    /// Disk to boot (default: os/output/qcow2/disk.qcow2)
    disk: Option<PathBuf>,
    /// Force a GL display (off by default on WSL)
    #[arg(long, conflicts_with = "no_gl")]
    gl: bool,
    /// Force a display without GL
    #[arg(long)]
    no_gl: bool,
}

#[derive(Args)]
struct Ssh {
    /// Host port forwarded to the VM SSH server
    #[arg(long, default_value_t = 2222)]
    port: u16,
    /// Command to run in the VM (default: interactive shell)
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    command: Vec<OsString>,
}

#[derive(Args)]
struct Demo {
    /// Shell mode
    #[arg(value_enum, default_value_t = DemoMode::Servo)]
    mode: DemoMode,
    /// Real model: http://127.0.0.1:8080 (llama-server --jinja) or unix:/path.sock.
    /// Without it, a scripted model plays a file-sorting task.
    #[arg(long, value_name = "URL", env = "HUBIO_MODEL")]
    model: Option<String>,
    /// Demo folder (default: /tmp/hubio-demo)
    #[arg(long, value_name = "DIR")]
    dir: Option<PathBuf>,
    /// Rebuild the UI even if ui/build already exists
    #[arg(long)]
    rebuild_ui: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum DemoMode {
    /// Servo shell in a window
    Servo,
    /// Servo shell fullscreen in the Hubio compositor
    Compositor,
    /// Text-only shell
    Headless,
}

#[derive(Args)]
struct Bench {
    /// GGUF files to benchmark
    #[arg(required = true, value_name = "MODEL.gguf")]
    models: Vec<PathBuf>,
    /// Trials per scenario (default: 5)
    #[arg(long, value_name = "N")]
    trials: Option<u32>,
    /// Run a single scenario (e.g. rangement-simple)
    #[arg(long, value_name = "NAME")]
    scenario: Option<String>,
    /// Timeout of one model call, in seconds (default: 600)
    #[arg(long, value_name = "SECS")]
    call_timeout: Option<u32>,
    /// Maximum duration of one trial, in seconds (default: 1800)
    #[arg(long, value_name = "SECS")]
    trial_timeout: Option<u32>,
    /// Extra llama-server arguments, e.g. "-ngl 99" with a GPU
    #[arg(long, value_name = "ARGS", allow_hyphen_values = true)]
    llama_args: Option<String>,
    /// Keep the "thinking" mode of models that have one
    #[arg(long)]
    thinking: bool,
    /// llama-server port (default: 8089)
    #[arg(long)]
    port: Option<u16>,
    /// Report file (default: docs/banc-resultats.md)
    #[arg(long, value_name = "FILE")]
    report: Option<PathBuf>,
}

#[derive(Args)]
struct Check {
    /// Skip clippy (format and tests only)
    #[arg(long)]
    fast: bool,
}

fn main() -> ExitCode {
    match run_cli(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{BIN}: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run_cli(cli: Cli) -> Result<()> {
    if let Cmd::Completions { shell } = cli.command {
        clap_complete::generate(shell, &mut Cli::command(), BIN, &mut std::io::stdout());
        return Ok(());
    }
    let root = repo_root()?;
    match cli.command {
        Cmd::Doctor => doctor(&root),
        Cmd::Image(a) => {
            let mut c = script(&root, "os/build.sh");
            if a.no_servo {
                c.env("HUBIO_FEATURES", "");
            }
            if let Some(fs) = a.fs {
                c.env(
                    "HUBIO_FS",
                    match fs {
                        Filesystem::Ext4 => "ext4",
                        Filesystem::Xfs => "xfs",
                    },
                );
            }
            if let Some(key) = a.ssh_key {
                c.env("HUBIO_SSH_KEY", absolute(&key)?);
            }
            if let Some(name) = a.image_name {
                c.env("HUBIO_IMAGE", name);
            }
            replace_process(c)
        }
        Cmd::Vm(a) => {
            let mut c = script(&root, "os/run-qemu.sh");
            if let Some(disk) = a.disk {
                c.arg(absolute(&disk)?);
            }
            if a.gl {
                c.env("HUBIO_QEMU_GL", "1");
            } else if a.no_gl {
                c.env("HUBIO_QEMU_GL", "0");
            }
            replace_process(c)
        }
        Cmd::Ssh(a) => {
            // La VM change de clé d'hôte à chaque disque reconstruit : on ne
            // la garde pas dans known_hosts.
            let mut c = Command::new("ssh");
            c.args(["-p", &a.port.to_string()])
                .args(["-o", "StrictHostKeyChecking=no"])
                .args(["-o", "UserKnownHostsFile=/dev/null"])
                .args(["-o", "LogLevel=ERROR"])
                .arg("root@localhost")
                .args(a.command);
            replace_process(c)
        }
        Cmd::Demo(a) => {
            let mut c = script(&root, "scripts/demo.sh");
            // Le script garde ses noms de mode en français.
            c.arg(match a.mode {
                DemoMode::Servo => "servo",
                DemoMode::Compositor => "compositeur",
                DemoMode::Headless => "headless",
            });
            match a.model {
                Some(m) => c.env("HUBIO_MODEL", m),
                None => c.env_remove("HUBIO_MODEL"),
            };
            if let Some(d) = a.dir {
                c.env("HUBIO_DEMO_DIR", absolute(&d)?);
            }
            if a.rebuild_ui {
                c.env("HUBIO_UI_REBUILD", "1");
            }
            replace_process(c)
        }
        Cmd::Bench(a) => {
            let mut c = script(&root, "scripts/banc.sh");
            for m in &a.models {
                c.arg(absolute(m)?);
            }
            // Les variables du script gardent leurs noms français.
            let vars = [
                ("ESSAIS", a.trials.map(|v| v.to_string())),
                ("SCENARIO", a.scenario),
                ("DELAI_APPEL", a.call_timeout.map(|v| v.to_string())),
                ("DELAI_ESSAI", a.trial_timeout.map(|v| v.to_string())),
                ("LLAMA_ARGS", a.llama_args),
                ("PORT", a.port.map(|v| v.to_string())),
                ("REFLEXION", a.thinking.then(|| "1".to_string())),
            ];
            for (name, value) in vars {
                if let Some(v) = value {
                    c.env(name, v);
                }
            }
            if let Some(r) = a.report {
                c.env("RAPPORT", absolute(&r)?);
            }
            replace_process(c)
        }
        Cmd::Components => replace_process(script(&root, "scripts/build-components.sh")),
        Cmd::Ui => {
            let ui = root.join("ui");
            run(Command::new("npm").arg("ci").current_dir(&ui))?;
            run(Command::new("npm").args(["run", "build"]).current_dir(&ui))?;
            println!("UI ready: {}", ui.join("build").display());
            Ok(())
        }
        Cmd::Check(a) => {
            run(Command::new("cargo")
                .args(["fmt", "--all", "--check"])
                .current_dir(&root))?;
            if !a.fast {
                run(Command::new("cargo")
                    .args([
                        "clippy",
                        "--workspace",
                        "--all-targets",
                        "--locked",
                        "--",
                        "-D",
                        "warnings",
                    ])
                    .current_dir(&root))?;
            }
            run(Command::new("cargo")
                .args(["test", "--workspace", "--locked"])
                .current_dir(&root))
        }
        Cmd::Completions { .. } => unreachable!(),
    }
}

/// Le dépôt : HUBIO_ROOT, sinon le premier dossier parent du dossier courant
/// qui contient os/build.sh, sinon le dépôt où la CLI a été compilée.
fn repo_root() -> Result<PathBuf> {
    let is_repo = |p: &Path| p.join("os/build.sh").is_file() && p.join("Cargo.toml").is_file();
    if let Some(r) = std::env::var_os("HUBIO_ROOT") {
        let r = PathBuf::from(r);
        if !is_repo(&r) {
            bail!("HUBIO_ROOT={} is not a Hubio repository", r.display());
        }
        return Ok(r);
    }
    let cwd = std::env::current_dir()?;
    if let Some(r) = cwd.ancestors().find(|p| is_repo(p)) {
        return Ok(r.to_path_buf());
    }
    let built_from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if is_repo(&built_from) {
        return Ok(built_from.canonicalize()?);
    }
    bail!("Hubio repository not found: run from inside the repository or set HUBIO_ROOT")
}

/// Les chemins donnés par l'utilisateur sont relatifs au dossier courant,
/// pas au dépôt (les scripts s'y placent) : on les rend absolus.
fn absolute(p: &Path) -> Result<PathBuf> {
    Ok(if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()?.join(p)
    })
}

fn script(root: &Path, path: &str) -> Command {
    let mut c = Command::new("bash");
    c.arg(root.join(path)).current_dir(root);
    c
}

/// Remplace ce processus par la commande : Ctrl+C, le code de sortie et
/// l'affichage passent tels quels.
fn replace_process(mut c: Command) -> Result<()> {
    let err = c.exec();
    Err(err).with_context(|| format!("cannot run {:?}", c.get_program()))
}

fn run(c: &mut Command) -> Result<()> {
    let status = c
        .status()
        .with_context(|| format!("cannot run {:?}", c.get_program()))?;
    if !status.success() {
        bail!(
            "failed: {:?} {:?}",
            c.get_program(),
            c.get_args().collect::<Vec<_>>()
        );
    }
    Ok(())
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
        .unwrap_or(false)
}

fn doctor(root: &Path) -> Result<()> {
    let wsl = std::fs::read_to_string("/proc/version")
        .map(|v| v.to_lowercase().contains("microsoft"))
        .unwrap_or(false);
    let apt = |pkg: &str| format!("sudo apt install {pkg}");
    let mut missing = 0;
    let mut line = |ok: bool, name: &str, fix: &str| {
        if ok {
            println!("  ✓ {name}");
        } else {
            missing += 1;
            println!("  ✗ {name}: {fix}");
        }
    };

    println!("Machine: {}", if wsl { "WSL2" } else { "Linux" });
    println!("\nDevelopment (check, demo)");
    line(on_path("cargo"), "cargo", "install Rust with rustup");
    line(
        on_path("npm"),
        "npm",
        "install Node.js 22 (to build the UI)",
    );
    line(
        root.join("ui/build/index.html").is_file(),
        "UI built (ui/build)",
        &format!("{BIN} ui (the demo also does it)"),
    );

    println!("\nSystem image and VM (image, vm, ssh)");
    line(on_path("podman"), "podman", &apt("podman"));
    line(on_path("qemu-img"), "qemu-img", &apt("qemu-utils"));
    line(
        on_path("qemu-system-x86_64"),
        "qemu-system-x86_64",
        &apt("qemu-system-x86"),
    );
    let ovmf = std::env::var_os("OVMF").is_some()
        || [
            "/usr/share/edk2/ovmf/OVMF_CODE.fd",
            "/usr/share/OVMF/OVMF_CODE_4M.fd",
            "/usr/share/OVMF/OVMF_CODE.fd",
        ]
        .iter()
        .any(|f| Path::new(f).is_file());
    line(ovmf, "OVMF (UEFI firmware)", &apt("ovmf"));
    let kvm = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/kvm")
        .is_ok();
    line(
        kvm,
        "KVM (/dev/kvm)",
        "sudo usermod -aG kvm $USER, then `wsl --shutdown` on WSL (without it QEMU emulates, slowly)",
    );
    line(on_path("ssh"), "ssh", &apt("openssh-client"));
    line(
        root.join("os/output/qcow2/disk.qcow2").is_file(),
        "disk built (os/output/qcow2/disk.qcow2)",
        &format!("{BIN} image"),
    );

    println!("\nModel bench (bench)");
    line(
        on_path("llama-server") || std::env::var_os("LLAMA_SERVER").is_some(),
        "llama-server",
        "install llama.cpp (or set LLAMA_SERVER=/path/to/llama-server)",
    );
    line(on_path("curl"), "curl", &apt("curl"));

    println!("\nWASM components (components)");
    line(
        on_path("wasm-tools"),
        "wasm-tools",
        "cargo install wasm-tools",
    );
    let target = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("wasm32-unknown-unknown"))
        .unwrap_or(false);
    line(
        target,
        "wasm32-unknown-unknown target",
        "rustup target add wasm32-unknown-unknown",
    );

    println!();
    if missing == 0 {
        println!("All good.");
    } else {
        println!("{missing} missing: only the commands listed with them need them.");
    }
    Ok(())
}
