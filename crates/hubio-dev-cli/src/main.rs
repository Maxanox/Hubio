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
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;

mod help;
mod style;

/// Les exemples de l'aide générale.
const EXAMPLES: &[(&str, &str)] = &[
    ("doctor", "See which tools are missing"),
    ("image --no-servo", "Build the image without Servo (faster)"),
    ("vm", "Boot the image in QEMU"),
    ("demo headless", "Run the demo in text mode"),
    ("update", "Get the latest version, then run the demo"),
    ("bench models/*.gguf --trials 5", "Benchmark local models"),
];

const BIN: &str = "hubio-dev-cli";

#[derive(Parser)]
#[command(
    name = BIN,
    version,
    styles = style::help_styles(),
    about = "Hubio development CLI: system image, QEMU VM, demo, model bench and checks",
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
    /// Update this checkout to the latest main, then run the demo
    Update(Update),
    /// Benchmark GGUF models and append to the report (scripts/bench.sh)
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
    /// Real model: `gemma` starts a local Gemma 4 E2B with llama-server (both
    /// downloaded on first use), or the URL of a running llama-server
    /// (http://127.0.0.1:8080, started with --jinja) or unix:/path.sock, or
    /// a cloud provider (gemini, groq, mistral, anthropic, openai, openrouter,
    /// custom, or gemini:<model>) with the
    /// key saved in Settings › Cloud provider, or `simulated` for a scripted
    /// model that plays a few known requests. Kept for the next demos:
    /// without it, the demo reuses the previous one (simulated the first time).
    #[arg(long, value_name = "URL", env = "HUBIO_MODEL")]
    model: Option<String>,
    /// Settings › Safety profile to apply: strict, balanced, open (red
    /// settings still ask), or open-all (red settings lifted too). Kept in
    /// the demo folder: without it, the demo keeps the current profile.
    #[arg(long, value_name = "PROFILE", env = "HUBIO_SAFETY")]
    safety: Option<String>,
    /// Demo folder (default: ~/.local/state/hubio-demo, kept across reboots)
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
struct Update {
    /// Only update the code, don't run the demo
    #[arg(long)]
    no_demo: bool,
    /// Arguments passed to `demo` (e.g. compositor --model gemini)
    #[arg(
        value_name = "DEMO_ARGS",
        trailing_var_arg = true,
        allow_hyphen_values = true
    )]
    demo: Vec<OsString>,
}

#[derive(Args)]
struct Bench {
    /// GGUF files to benchmark
    #[arg(required = true, value_name = "MODEL.gguf")]
    models: Vec<PathBuf>,
    /// Trials per scenario (default: 5)
    #[arg(long, value_name = "N")]
    trials: Option<u32>,
    /// Run a single scenario (e.g. sort-simple)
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
    let args: Vec<OsString> = std::env::args_os().collect();
    if let Some(path) = help::requested(&Cli::command(), &args) {
        help::print(&Cli::command(), &path, EXAMPLES);
        return ExitCode::SUCCESS;
    }
    match run_cli(Cli::parse_from(args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            style::error(&format!("{e:#}"));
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
            replace_process(&root, c)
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
            replace_process(&root, c)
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
            replace_process(&root, c)
        }
        Cmd::Demo(a) => {
            let mut c = script(&root, "scripts/demo.sh");
            // Le script garde ses noms de mode en français.
            c.arg(match a.mode {
                DemoMode::Servo => "servo",
                DemoMode::Compositor => "compositor",
                DemoMode::Headless => "headless",
            });
            match a.model {
                Some(m) => c.env("HUBIO_MODEL", m),
                None => c.env_remove("HUBIO_MODEL"),
            };
            match a.safety {
                Some(p) => c.env("HUBIO_SAFETY", p),
                None => c.env_remove("HUBIO_SAFETY"),
            };
            if let Some(d) = a.dir {
                c.env("HUBIO_DEMO_DIR", absolute(&d)?);
            }
            if a.rebuild_ui {
                c.env("HUBIO_UI_REBUILD", "1");
            }
            replace_process(&root, c)
        }
        Cmd::Update(a) => update(&root, a),
        Cmd::Bench(a) => {
            let mut c = script(&root, "scripts/bench.sh");
            for m in &a.models {
                c.arg(absolute(m)?);
            }
            let vars = [
                ("TRIALS", a.trials.map(|v| v.to_string())),
                ("SCENARIO", a.scenario),
                ("CALL_TIMEOUT", a.call_timeout.map(|v| v.to_string())),
                ("TRIAL_TIMEOUT", a.trial_timeout.map(|v| v.to_string())),
                ("LLAMA_ARGS", a.llama_args),
                ("PORT", a.port.map(|v| v.to_string())),
                ("THINKING", a.thinking.then(|| "1".to_string())),
            ];
            for (name, value) in vars {
                if let Some(v) = value {
                    c.env(name, v);
                }
            }
            if let Some(r) = a.report {
                c.env("REPORT", absolute(&r)?);
            }
            replace_process(&root, c)
        }
        Cmd::Components => replace_process(&root, script(&root, "scripts/build-components.sh")),
        Cmd::Ui => {
            let npm = |args: &[&str]| {
                let mut c = Command::new("npm");
                c.args(args).current_dir(root.join("ui"));
                c
            };
            steps(
                "ui",
                &root,
                vec![
                    ("npm ci", npm(&["ci"])),
                    ("npm run build", npm(&["run", "build"])),
                ],
            )
        }
        Cmd::Check(a) => {
            let cargo = |args: &[&str]| {
                let mut c = Command::new("cargo");
                c.args(args).current_dir(&root);
                c
            };
            let mut list = vec![("cargo fmt", cargo(&["fmt", "--all", "--check"]))];
            if !a.fast {
                list.push((
                    "cargo clippy",
                    cargo(&[
                        "clippy",
                        "--workspace",
                        "--all-targets",
                        "--locked",
                        "--",
                        "-D",
                        "warnings",
                    ]),
                ));
            }
            list.push(("cargo test", cargo(&["test", "--workspace", "--locked"])));
            steps("check", &root, list)
        }
        Cmd::Completions { .. } => unreachable!(),
    }
}

/// Runs git in the repository and returns its trimmed output.
fn git(root: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .stderr(std::process::Stdio::inherit())
        .output()
        .context("cannot run git")?;
    if !out.status.success() {
        bail!("git {} failed", args.join(" "));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// True if a demo holds the lock of the default demo folder (scripts/demo.sh).
fn demo_running() -> bool {
    let dir = match (
        std::env::var_os("HUBIO_DEMO_DIR"),
        std::env::var_os("XDG_STATE_HOME"),
        std::env::var_os("HOME"),
    ) {
        (Some(d), _, _) => PathBuf::from(d),
        (_, Some(d), _) => Path::new(&d).join("hubio-demo"),
        (_, _, Some(h)) => Path::new(&h).join(".local/state/hubio-demo"),
        _ => return false,
    };
    let lock = dir.join("demo.lock");
    // Without `flock`, demo.sh takes no lock either.
    lock.exists()
        && Command::new("flock")
            .args(["--nonblock", "--conflict-exit-code", "75"])
            .arg(lock)
            .arg("true")
            .status()
            .is_ok_and(|s| s.code() == Some(75))
}

/// Fast-forwards main to origin/main (never merges, never touches local
/// commits), says what is new, then runs the demo from the new code.
fn update(root: &Path, a: Update) -> Result<()> {
    if demo_running() {
        bail!("the demo is running: close it first, then update");
    }
    let branch = git(root, &["branch", "--show-current"])?;
    if branch != "main" {
        let on = if branch.is_empty() {
            "no branch".into()
        } else {
            format!("branch {branch}")
        };
        bail!("this checkout is on {on}, not main: run `git switch main` first");
    }
    git(root, &["fetch", "--quiet", "origin", "main"])?;
    let before = git(root, &["rev-parse", "HEAD"])?;
    git(root, &["merge", "--quiet", "--ff-only", "FETCH_HEAD"]).context(
        "not updated: this checkout has local changes or commits that main doesn't have (see `git status`)",
    )?;
    let news = git(root, &["log", "--format=%s", &format!("{before}..HEAD")])?;
    let news: Vec<&str> = news.lines().collect();
    if news.is_empty() {
        println!("Hubio is already up to date.");
    } else {
        println!("Hubio updated, {} change(s):", news.len());
        for subject in news.iter().take(15) {
            println!("  · {subject}");
        }
        if news.len() > 15 {
            println!("  … and {} more", news.len() - 15);
        }
    }
    if a.no_demo {
        return Ok(());
    }
    // Through cargo, not this process: the CLI itself may have changed.
    let mut c = Command::new("cargo");
    c.args(["run", "-q", "-p", BIN, "--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .args(["--", "demo"])
        .args(a.demo);
    replace_process(root, c)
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
fn replace_process(root: &Path, mut c: Command) -> Result<()> {
    style::announce(root, &c);
    let err = c.exec();
    Err(err).with_context(|| format!("cannot run {:?}", c.get_program()))
}

/// Enchaîne des étapes avec une ligne de séparation avant chacune, puis un
/// tableau récapitulatif (résultat et durée). S'arrête à la première qui échoue.
fn steps(title: &str, root: &Path, list: Vec<(&str, Command)>) -> Result<()> {
    style::banner(title, &root.display().to_string());
    let mut done: Vec<(&str, Option<bool>, Duration)> = Vec::new();
    let mut failed = None;
    for (name, mut c) in list {
        if failed.is_some() {
            done.push((name, None, Duration::ZERO));
            continue;
        }
        style::rule(name);
        let start = Instant::now();
        let ok = c
            .status()
            .with_context(|| format!("cannot run {:?}", c.get_program()))?
            .success();
        done.push((name, Some(ok), start.elapsed()));
        if !ok {
            failed = Some(name);
        }
    }
    println!();
    let mut t = style::table(&["Step", "Result", "Time"]);
    for (name, ok, time) in &done {
        let result = match ok {
            Some(ok) => style::status_cell(*ok, "passed", "failed"),
            None => style::dim_cell("skipped"),
        };
        let time = if ok.is_some() {
            format!("{:.1} s", time.as_secs_f64())
        } else {
            "–".into()
        };
        t.add_row(vec![
            comfy_table::Cell::new(name),
            result,
            style::dim_cell(time),
        ]);
    }
    println!("{t}");
    match failed {
        Some(name) => bail!("{name} failed"),
        None => {
            anstream::println!(
                "{}✓ all steps passed{}",
                style::OK,
                style::OK.render_reset()
            );
            Ok(())
        }
    }
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
        .unwrap_or(false)
}

/// Un élément vérifié par `doctor` : nom, présent, comment l'obtenir.
type Item<'a> = (&'a str, bool, String);

fn doctor(root: &Path) -> Result<()> {
    let wsl = std::fs::read_to_string("/proc/version")
        .map(|v| v.to_lowercase().contains("microsoft"))
        .unwrap_or(false);
    let apt = |pkg: &str| format!("sudo apt install {pkg}");
    let ovmf = std::env::var_os("OVMF").is_some()
        || [
            "/usr/share/edk2/ovmf/OVMF_CODE.fd",
            "/usr/share/OVMF/OVMF_CODE_4M.fd",
            "/usr/share/OVMF/OVMF_CODE.fd",
        ]
        .iter()
        .any(|f| Path::new(f).is_file());
    let kvm = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/kvm")
        .is_ok();
    let wasm_target = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("wasm32-unknown-unknown"))
        .unwrap_or(false);

    let groups: Vec<(&str, Vec<Item>)> = vec![
        (
            "Development|check, demo, ui",
            vec![
                ("cargo", on_path("cargo"), "install Rust with rustup".into()),
                ("npm", on_path("npm"), "install Node.js 22".into()),
                (
                    "UI built",
                    root.join("ui/build/index.html").is_file(),
                    format!("{BIN} ui"),
                ),
            ],
        ),
        (
            "System image & VM|image, vm, ssh",
            vec![
                ("podman", on_path("podman"), apt("podman")),
                ("qemu-img", on_path("qemu-img"), apt("qemu-utils")),
                (
                    "qemu-system-x86_64",
                    on_path("qemu-system-x86_64"),
                    apt("qemu-system-x86"),
                ),
                ("OVMF (UEFI)", ovmf, apt("ovmf")),
                (
                    "KVM",
                    kvm,
                    if wsl {
                        "sudo usermod -aG kvm $USER, then wsl --shutdown".into()
                    } else {
                        "sudo usermod -aG kvm $USER (else slow emulation)".into()
                    },
                ),
                ("ssh", on_path("ssh"), apt("openssh-client")),
                (
                    "disk built",
                    root.join("os/output/qcow2/disk.qcow2").is_file(),
                    format!("{BIN} image"),
                ),
            ],
        ),
        (
            "Model bench|bench",
            vec![
                (
                    "llama-server",
                    on_path("llama-server") || std::env::var_os("LLAMA_SERVER").is_some(),
                    "install llama.cpp or set LLAMA_SERVER".into(),
                ),
                ("curl", on_path("curl"), apt("curl")),
            ],
        ),
        (
            "WASM components|components",
            vec![
                (
                    "wasm-tools",
                    on_path("wasm-tools"),
                    "cargo install wasm-tools".into(),
                ),
                (
                    "wasm32 target",
                    wasm_target,
                    "rustup target add wasm32-unknown-unknown".into(),
                ),
            ],
        ),
    ];

    style::banner("doctor", if wsl { "Linux · WSL2" } else { "Linux" });
    println!();
    let mut t = style::table(&["Area", "Tool", "Status", "Fix"]);
    let (mut total, mut missing) = (0, 0);
    for (area, items) in &groups {
        for (i, (name, ok, fix)) in items.iter().enumerate() {
            total += 1;
            if !ok {
                missing += 1;
            }
            // Le domaine sur la première ligne, ses commandes en dessous.
            let (name_of_area, commands) = area.split_once('|').unwrap_or((area, ""));
            let area = match i {
                0 => {
                    comfy_table::Cell::new(name_of_area).add_attribute(comfy_table::Attribute::Bold)
                }
                1 => style::dim_cell(commands),
                _ => comfy_table::Cell::new(""),
            };
            let fix = if *ok {
                comfy_table::Cell::new("")
            } else {
                style::dim_cell(fix)
            };
            t.add_row(vec![
                area,
                comfy_table::Cell::new(name),
                style::status_cell(*ok, "ok", "missing"),
                fix,
            ]);
        }
    }
    println!("{t}");
    if missing == 0 {
        anstream::println!(
            "{}✓ all {total} checks passed{}",
            style::OK,
            style::OK.render_reset()
        );
    } else {
        anstream::println!(
            "{}{}/{total} ready{} {}· only the commands of an area need its tools{}",
            style::BOLD,
            total - missing,
            style::BOLD.render_reset(),
            style::DIM,
            style::DIM.render_reset()
        );
    }
    Ok(())
}
