//! Le shell isolé des agents : `shell_exec`, `shell_import`, `shell_export`.
//!
//! Chaque tâche a un dossier de travail, vu comme `/work` dans le bac à
//! sable (crate `hubio-agent-sandbox`) : sans réseau, sans dossier personnel, sans
//! socket Hubio. Les trois outils exigent `shell:sandbox:run` :
//!
//! - `shell_exec(command)` lance `sh -c` dans le bac à sable ;
//! - `shell_import(from, to?)` copie un fichier de `~` vers le dossier de
//!   travail (exige aussi `fs:<from>:read` : ses étiquettes passent sur la
//!   tâche, comme pour `fs_read`) ;
//! - `shell_export(from, to)` copie un fichier du dossier de travail vers `~`
//!   (exige aussi `fs:<to>:write`) : c'est la seule sortie, et le fichier
//!   créé hérite des étiquettes de la tâche, comme avec `fs_write`.
//!
//! Le cœur ouvre le dossier de travail avec `cap-std` : un lien symbolique
//! posé par la commande ne mène nulle part ailleurs.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hubio_agent_sandbox::{DEFAULT_TIMEOUT, Executor, Request};
use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    HomePath, Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, UndoEntry, parse,
    schema_of,
};

/// Taille maximale d'un fichier importé ou exporté.
pub const MAX_COPY: u64 = 64 * 1024 * 1024;

/// La capability qui gouverne le shell isolé.
pub const CAPABILITY: &str = "shell:sandbox:run";

pub(crate) fn tools() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(ShellExec),
        Arc::new(ShellImport),
        Arc::new(ShellExport),
    ]
}

/// Le bac à sable configuré sur la machine.
pub(crate) struct Shell {
    executor: Executor,
    workspaces: cap_std::fs::Dir,
}

impl Shell {
    pub(crate) fn open(executor: Executor, workspaces: impl AsRef<Path>) -> std::io::Result<Self> {
        let path = workspaces.as_ref();
        std::fs::create_dir_all(path)?;
        let workspaces = cap_std::fs::Dir::open_ambient_dir(path, cap_std::ambient_authority())?;
        Ok(Self {
            executor,
            workspaces,
        })
    }

    /// Le dossier de travail de la tâche, créé s'il manque.
    fn workspace(&self, task: u64) -> std::io::Result<cap_std::fs::Dir> {
        let name = hubio_agent_sandbox::workspace_name(task);
        self.workspaces.create_dir_all(&name)?;
        self.workspaces.open_dir(&name)
    }
}

fn capability() -> Capability {
    CAPABILITY.parse().expect("capability valide")
}

fn needs_task() -> ToolError {
    ToolError::Failed("this tool runs for a task".into())
}

/// Un chemin dans le dossier de travail : relatif, sans `..`. `/work/…`
/// (le chemin vu par la commande) est accepté.
fn work_path(s: &str) -> Result<PathBuf, ToolError> {
    let rest = s
        .strip_prefix("/work/")
        .or_else(|| s.strip_prefix("./"))
        .unwrap_or(s);
    let mut path = PathBuf::new();
    for segment in rest.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                return Err(ToolError::Invalid(format!(
                    "path “{s}”: “..” is forbidden"
                )));
            }
            seg if seg.contains('\0') => {
                return Err(ToolError::Invalid(format!(
                    "path “{s}”: forbidden character"
                )));
            }
            seg => path.push(seg),
        }
    }
    if s.starts_with('/') && !s.starts_with("/work/") || path.as_os_str().is_empty() {
        return Err(ToolError::Invalid(format!(
            "path “{s}”: expected a file in the working folder, for example “result.csv” or “/work/result.csv”"
        )));
    }
    Ok(path)
}

/// Copie un fichier ordinaire d'un dossier à l'autre, sans jamais écraser.
fn copy(
    from_dir: &cap_std::fs::Dir,
    from: &Path,
    to_dir: &cap_std::fs::Dir,
    to: &Path,
    shown_to: &str,
) -> Result<u64, ToolError> {
    let meta = from_dir.metadata(from)?;
    if !meta.is_file() {
        return Err(ToolError::Failed(format!(
            "{} is not a file",
            from.display()
        )));
    }
    if meta.len() > MAX_COPY {
        return Err(ToolError::Failed(format!(
            "{} exceeds {} MiB",
            from.display(),
            MAX_COPY / 1024 / 1024
        )));
    }
    if let Some(parent) = to.parent()
        && !parent.as_os_str().is_empty()
    {
        to_dir.create_dir_all(parent)?;
    }
    let mut options = cap_std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    let mut out = to_dir.open_with(to, &options).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            ToolError::Failed(format!("{shown_to} already exists: pick another name"))
        } else {
            e.into()
        }
    })?;
    let input = from_dir.open(from)?;
    Ok(std::io::copy(&mut input.take(MAX_COPY), &mut out)?)
}

fn done(output: Value, undo: Option<UndoEntry>) -> ToolRun {
    ToolRun {
        output: output.to_string(),
        labels: Labels::default(),
        undo,
    }
}

// ---- shell_exec ---------------------------------------------------------------

/// Lance une commande shell dans le bac à sable de la tâche.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExecArgs {
    /// Command passed to `sh -c`, run in /work, for example
    /// "python3 analyse.py > result.csv".
    command: String,
    /// Seconds before the command is killed (60 by default,
    /// 600 at most).
    #[serde(default)]
    #[schemars(range(min = 1, max = 600))]
    timeout_secs: Option<u64>,
}

struct ShellExec;

impl Tool for ShellExec {
    fn name(&self) -> &'static str {
        "shell_exec"
    }
    fn description(&self) -> &'static str {
        "Runs a shell command (sh -c) in the task's isolated working folder, /work, which keeps its files from one call to the next. No network, no access to the user's files: copy a file in with shell_import, take a result out with shell_export. Returns the exit code, stdout and stderr."
    }
    fn input_schema(&self) -> Value {
        schema_of::<ExecArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("shell", &["run"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: ExecArgs = parse(args)?;
        if a.command.trim().is_empty() {
            return Err(ToolError::Invalid("empty command".into()));
        }
        Ok(vec![capability()])
    }
    fn run(&self, _ctx: &ToolContext, _args: &Value) -> Result<ToolRun, ToolError> {
        Err(needs_task())
    }
    fn run_for_task(
        &self,
        ctx: &ToolContext,
        task: u64,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let a: ExecArgs = parse(args)?;
        let shell = ctx.shell()?;
        let reply = shell
            .executor
            .run(&Request {
                task,
                command: a.command,
                timeout_secs: a.timeout_secs.unwrap_or(DEFAULT_TIMEOUT),
            })
            .map_err(|e| ToolError::Failed(format!("sandbox: {e}")))?;
        let mut out = json!({
            "exit_code": reply.exit_code,
            "stdout": reply.stdout,
            "stderr": reply.stderr,
        });
        if reply.timed_out {
            out["timed_out"] = json!(true);
        }
        if reply.truncated {
            out["truncated"] = json!(true);
        }
        Ok(done(out, None))
    }
}

// ---- shell_import -------------------------------------------------------------

/// Copie un fichier de l'utilisateur dans le dossier de travail.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ImportArgs {
    /// File to copy, for example "~/Documents/sales.csv".
    from: String,
    /// Path in the work folder (by default, the file name),
    /// for example "data/sales.csv".
    #[serde(default)]
    to: Option<String>,
}

struct ShellImport;

impl ShellImport {
    fn paths(args: &Value) -> Result<(HomePath, PathBuf), ToolError> {
        let a: ImportArgs = parse(args)?;
        let from = HomePath::parse(&a.from)?;
        let to = match &a.to {
            Some(to) => work_path(to)?,
            None => work_path(from.file_name().ok_or_else(|| {
                ToolError::Invalid(format!("{} is not a file", from.tilde()))
            })?)?,
        };
        Ok((from, to))
    }
}

impl Tool for ShellImport {
    fn name(&self) -> &'static str {
        "shell_import"
    }
    fn description(&self) -> &'static str {
        "Copies a user file (~/…) into the task's isolated working folder, so shell_exec can read it. Overwrites nothing."
    }
    fn input_schema(&self) -> Value {
        schema_of::<ImportArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("shell", &["run"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let (from, _) = Self::paths(args)?;
        Ok(vec![from.capability("read")?, capability()])
    }
    fn run(&self, _ctx: &ToolContext, _args: &Value) -> Result<ToolRun, ToolError> {
        Err(needs_task())
    }
    fn run_for_task(
        &self,
        ctx: &ToolContext,
        task: u64,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let (from, to) = Self::paths(args)?;
        let work = ctx.shell()?.workspace(task)?;
        let shown = format!("/work/{}", to.display());
        let size = copy(ctx.home(), from.relative(), &work, &to, &shown)?;
        Ok(done(
            json!({"from": from.tilde(), "to": shown, "size": size}),
            None,
        ))
    }
}

// ---- shell_export -------------------------------------------------------------

/// Copie un fichier du dossier de travail chez l'utilisateur.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportArgs {
    /// File in the work folder, for example "result.csv".
    from: String,
    /// File to create in the user's files, for example
    /// "~/Documents/result.csv".
    to: String,
}

struct ShellExport;

impl ShellExport {
    fn paths(args: &Value) -> Result<(PathBuf, HomePath), ToolError> {
        let a: ExportArgs = parse(args)?;
        Ok((work_path(&a.from)?, HomePath::parse(&a.to)?))
    }
}

impl Tool for ShellExport {
    fn name(&self) -> &'static str {
        "shell_export"
    }
    fn description(&self) -> &'static str {
        "Copies a file from the task's isolated working folder to the user's files (~/…). It's the only way to take a result out. Refuses to overwrite an existing file."
    }
    fn input_schema(&self) -> Value {
        schema_of::<ExportArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn reversible(&self) -> bool {
        true
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("shell", &["run"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let (_, to) = Self::paths(args)?;
        Ok(vec![to.capability("write")?, capability()])
    }
    fn run(&self, _ctx: &ToolContext, _args: &Value) -> Result<ToolRun, ToolError> {
        Err(needs_task())
    }
    fn run_for_task(
        &self,
        ctx: &ToolContext,
        task: u64,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let (from, to) = Self::paths(args)?;
        let work = ctx.shell()?.workspace(task)?;
        let size = copy(&work, &from, ctx.home(), to.relative(), &to.tilde())?;
        Ok(done(
            json!({"from": format!("/work/{}", from.display()), "to": to.tilde(), "size": size}),
            Some(UndoEntry::Remove { path: to.tilde() }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Registry;
    use hubio_agent_sandbox::{Backend, Sandbox};

    fn setup() -> Option<(tempfile::TempDir, ToolContext, Registry)> {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let ws = dir.path().join("ws");
        std::fs::create_dir_all(home.join("Documents")).unwrap();
        std::fs::write(home.join("Documents/ventes.csv"), "a,1\nb,2\n").unwrap();
        let sandbox = Sandbox::new(Backend::Bwrap, &ws);
        if !matches!(
            sandbox.run(&Request { task: 1, command: "true".into(), timeout_secs: 10 }),
            Ok(r) if r.exit_code == Some(0)
        ) {
            eprintln!("bwrap indisponible, test sauté");
            return None;
        }
        let mut ctx = ToolContext::open(&home).unwrap();
        ctx.set_shell(Executor::Local(sandbox), &ws).unwrap();
        Some((dir, ctx, Registry::standard()))
    }

    fn call(r: &Registry, ctx: &ToolContext, tool: &str, args: Value) -> Result<Value, ToolError> {
        r.validate(tool, &args).map_err(ToolError::Invalid)?;
        let run = r.get(tool).unwrap().run_for_task(ctx, 42, &args)?;
        Ok(serde_json::from_str(&run.output).unwrap())
    }

    #[test]
    fn import_exec_export() {
        let Some((dir, ctx, r)) = setup() else { return };
        call(
            &r,
            &ctx,
            "shell_import",
            json!({"from": "~/Documents/ventes.csv"}),
        )
        .unwrap();
        let out = call(
            &r,
            &ctx,
            "shell_exec",
            json!({"command": "awk -F, '{s+=$2} END {print s}' ventes.csv > total.txt && cat total.txt"}),
        )
        .unwrap();
        assert_eq!(out["exit_code"], 0, "{out}");
        assert_eq!(out["stdout"], "3\n");
        let out = call(
            &r,
            &ctx,
            "shell_export",
            json!({"from": "/work/total.txt", "to": "~/Documents/total.txt"}),
        )
        .unwrap();
        assert_eq!(out["to"], "~/Documents/total.txt");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("home/Documents/total.txt")).unwrap(),
            "3\n"
        );
        // Jamais d'écrasement.
        let err = call(
            &r,
            &ctx,
            "shell_export",
            json!({"from": "total.txt", "to": "~/Documents/total.txt"}),
        )
        .unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
    }

    #[test]
    fn symlinks_do_not_escape_the_workspace() {
        let Some((dir, ctx, r)) = setup() else { return };
        std::fs::write(dir.path().join("ws/secret"), "x").unwrap();
        call(
            &r,
            &ctx,
            "shell_exec",
            json!({"command": "ln -s ../secret lien; ln -s /etc/passwd mdp"}),
        )
        .unwrap();
        for from in ["lien", "mdp"] {
            assert!(
                call(
                    &r,
                    &ctx,
                    "shell_export",
                    json!({"from": from, "to": format!("~/{from}")})
                )
                .is_err(),
                "{from}"
            );
        }
    }

    #[test]
    fn capabilities_and_paths() {
        let r = Registry::standard();
        let req = |tool: &str, args: Value| -> Vec<String> {
            r.get(tool)
                .unwrap()
                .required(&args)
                .unwrap()
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(req("shell_exec", json!({"command": "ls"})), [CAPABILITY]);
        assert_eq!(
            req("shell_import", json!({"from": "~/a/b.csv"})),
            ["fs:~/a/b.csv:read", CAPABILITY]
        );
        assert_eq!(
            req("shell_export", json!({"from": "x", "to": "~/Documents/x"})),
            ["fs:~/Documents/x:write", CAPABILITY]
        );
        for bad in ["../x", "/etc/passwd", "", "/work/", "a/../../b"] {
            assert!(work_path(bad).is_err(), "{bad}");
        }
        assert_eq!(work_path("/work/a/b").unwrap(), Path::new("a/b"));
        assert!(
            r.validate("shell_exec", &json!({"command": "ls", "timeout_secs": 0}))
                .is_err()
        );
        let ctx = ToolContext::open(tempfile::tempdir().unwrap().path()).unwrap();
        let err = r
            .get("shell_exec")
            .unwrap()
            .run_for_task(&ctx, 1, &json!({"command": "ls"}))
            .unwrap_err();
        assert!(err.to_string().contains("no sandbox"), "{err}");
    }
}
