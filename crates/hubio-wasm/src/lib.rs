//! Runtime des composants WASM de Hubio (phase 2).
//!
//! Un composant WASM est un « citoyen » de Hubio : il déclare ses droits dans
//! son `hubio.toml` (`entry = "<fichier>.wasm"`) et exporte, par l'interface
//! WIT `hubio:component/tools` (voir `wit/component.wit`), des outils que le
//! cœur ajoute à son registre et présente aux agents comme les siens.
//!
//! Gouvernance, en trois couches :
//!
//! 1. **Au chargement** : chaque outil exporté doit figurer dans `provides`
//!    (`tool:<nom>`), ne demander que des droits qui existent (`fs:list`,
//!    `fs:read`, `fs:write`) et que le manifeste du composant déclare.
//! 2. **Avant l'appel** : [`Tool::required`] rend `tool:<id>/<nom>:invoke` et les
//!    capabilities que le composant dit nécessaires pour CET appel, toutes
//!    vérifiées contre son manifeste. Le cœur les évalue pour l'agent
//!    appelant (manifeste de l'agent, règles, autorisations de la tâche) : la
//!    plus stricte décide.
//! 3. **Pendant l'appel** : chaque fonction importée (`fs.read-file`…)
//!    exige une capability couverte par cet ensemble approuvé. Le composant
//!    ne peut rien toucher d'autre, même s'il le voulait.
//!
//! Le composant n'a aucun accès ambiant (pas de WASI : ni horloge, ni hasard,
//! ni réseau), donc il est déterministe : rappeler `required` pendant
//! l'exécution rend le même ensemble que celui que le cœur a autorisé.
//!
//! Chaque appel tourne dans une instance neuve, avec une limite de mémoire
//! et de carburant (nombre d'instructions) : un composant qui boucle est
//! arrêté, et il ne garde aucun état d'un appel à l'autre.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;

use hubio_manifest::{Capability, Kind, Manifest};
use hubio_tools::{HomePath, Tool, ToolContext, ToolEffect, ToolError, ToolRun, UndoEntry};
use serde_json::Value;
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store, StoreLimits, StoreLimitsBuilder};

mod bindings {
    wasmtime::component::bindgen!({
        world: "tool-provider",
        path: "../../wit/component.wit",
    });
}

use bindings::hubio::component::{fs, log, types};
use bindings::{ToolProvider, ToolProviderPre};

/// Mémoire maximale d'une instance.
pub const MAX_MEMORY: usize = 64 * 1024 * 1024;
/// Carburant d'un appel d'outil (de l'ordre du milliard d'instructions).
pub const CALL_FUEL: u64 = 2_000_000_000;
/// Carburant de `describe` et `required`, qui doivent être brefs.
pub const QUICK_FUEL: u64 = 50_000_000;
/// Taille maximale d'une lecture ou d'une écriture par le composant.
pub const MAX_IO: usize = 1024 * 1024;
/// Nombre maximal d'entrées rendues par `list-dir`.
pub const MAX_ENTRIES: usize = 1000;
/// Nombre maximal d'outils par composant.
pub const MAX_TOOLS: usize = 32;
/// Les droits qu'un composant peut demander dans cette version.
pub const SUPPORTED_NEEDS: &[&str] = &["fs:list", "fs:read", "fs:write"];

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("{id} : {message}")]
    Invalid { id: String, message: String },
    #[error("{id}: loading component {path}: {source}")]
    Wasm {
        id: String,
        path: String,
        source: wasmtime::Error,
    },
}

/// Le moteur partagé par tous les composants.
#[derive(Clone)]
pub struct Runtime {
    engine: Engine,
}

impl Runtime {
    pub fn new() -> Result<Self, wasmtime::Error> {
        let mut config = Config::new();
        config.consume_fuel(true);
        Ok(Self {
            engine: Engine::new(&config)?,
        })
    }

    /// Vrai si le manifeste désigne un composant WASM.
    pub fn is_wasm(manifest: &Manifest) -> bool {
        manifest.entry.ends_with(".wasm")
    }

    /// Charge le composant `dir/<entry>` et rend ses outils, vérifiés.
    pub fn load(&self, dir: &Path, manifest: &Manifest) -> Result<Vec<Arc<dyn Tool>>, LoadError> {
        let id = manifest.id.to_string();
        let invalid = |message: String| LoadError::Invalid {
            id: id.clone(),
            message,
        };
        if manifest.kind != Kind::Service {
            return Err(invalid(format!(
                "a WASM component must be kind = \"service\" (not {:?})",
                manifest.kind
            )));
        }
        let path = dir.join(&manifest.entry);
        let wasm_error = |source| LoadError::Wasm {
            id: id.clone(),
            path: path.display().to_string(),
            source,
        };
        let component = Component::from_file(&self.engine, &path).map_err(wasm_error)?;
        let mut linker = Linker::<HostState>::new(&self.engine);
        ToolProvider::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s).map_err(wasm_error)?;
        let pre = linker.instantiate_pre(&component).map_err(wasm_error)?;
        let pre = ToolProviderPre::new(pre).map_err(wasm_error)?;

        let loaded = Arc::new(Loaded {
            engine: self.engine.clone(),
            pre,
            manifest: manifest.clone(),
        });
        let (exported, _) = loaded
            .with_instance(None, Vec::new(), QUICK_FUEL, |store, p| {
                p.hubio_component_tools().call_describe(store)
            })
            .map_err(|e| invalid(format!("tools.describe : {e}")))?;
        if exported.len() > MAX_TOOLS {
            return Err(invalid(format!(
                "{} tools exported, {MAX_TOOLS} at most",
                exported.len()
            )));
        }

        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        let mut names = Vec::new();
        for t in exported {
            let tool = WasmTool::check(Arc::clone(&loaded), t).map_err(&invalid)?;
            if names.contains(&tool.name) {
                return Err(invalid(format!("tool {} exported twice", tool.name)));
            }
            names.push(tool.name.clone());
            tools.push(Arc::new(tool));
        }
        // Ce que le manifeste annonce doit exister : `provides` est la
        // vérité lisible sans exécuter le composant.
        for p in &manifest.provides {
            if let Some(name) = p.strip_prefix("tool:")
                && !names.iter().any(|n| n == name)
            {
                return Err(invalid(format!(
                    "provides announces {p}, which the component does not export"
                )));
            }
        }
        Ok(tools)
    }
}

/// Un composant chargé : compilé une fois, instancié à chaque appel.
struct Loaded {
    engine: Engine,
    pre: ToolProviderPre<HostState>,
    manifest: Manifest,
}

impl Loaded {
    /// Crée une instance neuve, l'utilise, la jette.
    fn with_instance<R>(
        &self,
        home: Option<cap_std::fs::Dir>,
        allowed: Vec<Capability>,
        fuel: u64,
        f: impl FnOnce(&mut Store<HostState>, &ToolProvider) -> wasmtime::Result<R>,
    ) -> wasmtime::Result<(R, HostState)> {
        let state = HostState {
            home,
            allowed,
            written: None,
            logs: Vec::new(),
            limits: StoreLimitsBuilder::new()
                .memory_size(MAX_MEMORY)
                .instances(16)
                .build(),
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_fuel(fuel)?;
        let provider = self.pre.instantiate(&mut store)?;
        let r = f(&mut store, &provider)?;
        Ok((r, store.into_data()))
    }
}

/// État d'une instance : ce que les fonctions importées ont le droit de
/// toucher.
struct HostState {
    home: Option<cap_std::fs::Dir>,
    allowed: Vec<Capability>,
    written: Option<String>,
    logs: Vec<String>,
    limits: StoreLimits,
}

impl HostState {
    /// Vérifie que l'appel en cours a le droit `fs:<path>:<action>` et rend
    /// le chemin normalisé.
    fn check(&self, path: &str, action: &str) -> Result<(HomePath, &cap_std::fs::Dir), String> {
        let home = self
            .home
            .as_ref()
            .ok_or("no file access outside a tool call")?;
        let path = HomePath::parse(path).map_err(|e| e.to_string())?;
        let needed = path.capability(action).map_err(|e| e.to_string())?;
        if !self.allowed.iter().any(|c| c.covers(&needed)) {
            return Err(format!("{needed} is not granted for this call"));
        }
        Ok((path, home))
    }
}

impl types::Host for HostState {}

impl log::Host for HostState {
    fn log(&mut self, message: String) {
        if self.logs.len() < 100 {
            let (message, _) = hubio_tools::truncate(message);
            self.logs.push(message);
        }
    }
}

impl fs::Host for HostState {
    fn list_dir(&mut self, path: String) -> Result<Vec<fs::Entry>, String> {
        let (path, home) = self.check(&path, "list")?;
        hubio_tools::refuse_links(home, &path, false).map_err(|e| e.to_string())?;
        let mut entries = Vec::new();
        for entry in home.read_dir(path.relative()).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let meta = entry.metadata().map_err(|e| e.to_string())?;
            entries.push(fs::Entry {
                name,
                is_dir: meta.is_dir(),
                size: meta.len(),
            });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries.truncate(MAX_ENTRIES);
        Ok(entries)
    }

    fn read_file(&mut self, path: String, offset: u64, limit: u32) -> Result<Vec<u8>, String> {
        let (path, home) = self.check(&path, "read")?;
        hubio_tools::refuse_links(home, &path, false).map_err(|e| e.to_string())?;
        let mut file = home.open(path.relative()).map_err(|e| e.to_string())?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| e.to_string())?;
        let limit = (limit as usize).min(MAX_IO);
        let mut buf = Vec::with_capacity(limit.min(64 * 1024));
        file.take(limit as u64)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        Ok(buf)
    }

    fn write_file(&mut self, path: String, content: Vec<u8>) -> Result<(), String> {
        if self.written.is_some() {
            return Err("only one file can be created per tool call".into());
        }
        if content.len() > MAX_IO {
            return Err(format!("content too long: {MAX_IO} bytes at most"));
        }
        let (path, home) = self.check(&path, "write")?;
        hubio_tools::refuse_links(home, &path, false).map_err(|e| e.to_string())?;
        let mut options = cap_std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        let mut file = home
            .open_with(path.relative(), &options)
            .map_err(|e| format!("{} : {e}", path.tilde()))?;
        let tilde = path.tilde();
        // Noté avant l'écriture : un fichier à moitié écrit se défait aussi.
        self.written = Some(tilde);
        file.write_all(&content).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Un outil exporté par un composant WASM.
pub struct WasmTool {
    loaded: Arc<Loaded>,
    name: String,
    description: String,
    schema: Value,
    effect: ToolEffect,
    /// Actions `fs` dont l'outil peut avoir besoin.
    needs: Vec<String>,
    /// `tool:<id du composant>/<nom>:invoke`.
    invoke: Capability,
}

fn valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 64
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

impl WasmTool {
    /// Vérifie un outil exporté contre le manifeste du composant.
    fn check(loaded: Arc<Loaded>, t: types::Tool) -> Result<Self, String> {
        let manifest = &loaded.manifest;
        if !valid_name(&t.name) {
            return Err(format!(
                "invalid tool name “{}”: [a-z][a-z0-9_]*, 64 characters at most",
                t.name
            ));
        }
        if !manifest.provides.contains(&format!("tool:{}", t.name)) {
            return Err(format!(
                "tool {} is not announced in provides (“tool:{}”)",
                t.name, t.name
            ));
        }
        let schema: Value = serde_json::from_str(&t.input_schema)
            .map_err(|e| format!("schema of {}: invalid JSON: {e}", t.name))?;
        if schema.get("type").and_then(Value::as_str) != Some("object") {
            return Err(format!("schema of {}: it must describe an object", t.name));
        }
        let mut needs = Vec::new();
        for need in &t.needs {
            if !SUPPORTED_NEEDS.contains(&need.as_str()) {
                return Err(format!(
                    "{}: unknown right “{need}”; possible: {}",
                    t.name,
                    SUPPORTED_NEEDS.join(", ")
                ));
            }
            let (kind, action) = need.split_once(':').expect("forme vérifiée");
            if !manifest
                .capabilities
                .iter()
                .any(|c| c.kind() == kind && (c.action() == action || c.action() == "*"))
            {
                return Err(format!(
                    "{} asks for “{need}”, which the component's hubio.toml declares for no scope",
                    t.name
                ));
            }
            needs.push(action.to_owned());
        }
        let effect = match t.effect {
            types::Effect::Read => ToolEffect::Read,
            types::Effect::Write => ToolEffect::Write,
        };
        if effect == ToolEffect::Read && needs.iter().any(|n| n == "write") {
            return Err(format!(
                "{} asks for fs:write but says it is read-only",
                t.name
            ));
        }
        let invoke = Capability::new("tool", &format!("{}/{}", manifest.id, t.name), "invoke")
            .map_err(|e| e.to_string())?;
        Ok(Self {
            loaded,
            name: t.name,
            description: t.description,
            schema,
            effect,
            needs,
            invoke,
        })
    }

    /// Le composant qui fournit l'outil.
    pub fn component(&self) -> &Manifest {
        &self.loaded.manifest
    }

    /// Les capabilities de fichiers que le composant demande pour cet appel,
    /// vérifiées contre ses besoins déclarés et son manifeste.
    fn fs_required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let (r, _) = self
            .loaded
            .with_instance(None, Vec::new(), QUICK_FUEL, |store, p| {
                p.hubio_component_tools()
                    .call_required(store, &self.name, &args.to_string())
            })
            .map_err(|e| self.trap(e))?;
        let mut caps = Vec::new();
        for text in r.map_err(convert)? {
            let cap: Capability = text.parse().map_err(|e: hubio_manifest::CapabilityError| {
                ToolError::Failed(format!("{} : {e}", self.name))
            })?;
            if cap.kind() != "fs" || !self.needs.iter().any(|n| n == cap.action()) {
                return Err(ToolError::Failed(format!(
                    "{} asks for {cap}, outside its declared needs",
                    self.name
                )));
            }
            // Portée normalisée, sous `~`.
            let path = HomePath::parse(cap.scope())?;
            let cap = path.capability(cap.action())?;
            if !self.loaded.manifest.declares(&cap) {
                return Err(ToolError::Failed(format!(
                    "{} asks for {cap}, which the hubio.toml of {} does not declare",
                    self.name, self.loaded.manifest.id
                )));
            }
            caps.push(cap);
        }
        Ok(caps)
    }

    fn trap(&self, e: wasmtime::Error) -> ToolError {
        ToolError::Failed(format!(
            "component {} stopped during {}: {e}",
            self.loaded.manifest.id, self.name
        ))
    }
}

fn convert(e: types::ToolError) -> ToolError {
    match e {
        types::ToolError::Invalid(m) => ToolError::Invalid(m),
        types::ToolError::Failed(m) => ToolError::Failed(m),
    }
}

impl Tool for WasmTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn input_schema(&self) -> Value {
        self.schema.clone()
    }

    fn effect(&self) -> ToolEffect {
        self.effect
    }

    fn reversible(&self) -> bool {
        // La seule écriture possible crée un fichier : on sait la défaire.
        self.effect == ToolEffect::Write
    }

    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("tool", &["invoke"])
    }

    /// Visible pour un agent qui déclare `tool:<id>/<nom>:invoke` (ou une
    /// capability qui la couvre) et, pour chaque besoin, une capability `fs`
    /// de cette action.
    fn visible_to(&self, declared: &[Capability]) -> bool {
        declared.iter().any(|c| c.covers(&self.invoke))
            && self.needs.iter().all(|action| {
                declared
                    .iter()
                    .any(|c| c.kind() == "fs" && (c.action() == action || c.action() == "*"))
            })
    }

    fn invoke_capability(&self) -> Option<&Capability> {
        Some(&self.invoke)
    }

    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let mut caps = vec![self.invoke.clone()];
        caps.extend(self.fs_required(args)?);
        Ok(caps)
    }

    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        // Le composant est déterministe : c'est l'ensemble que le cœur vient
        // d'autoriser.
        let allowed = self.fs_required(args)?;
        let home = ctx.home().try_clone()?;
        let (r, state) = self
            .loaded
            .with_instance(Some(home), allowed, CALL_FUEL, |store, p| {
                p.hubio_component_tools()
                    .call_call(store, &self.name, &args.to_string())
            })
            .map_err(|e| self.trap(e))?;
        for line in &state.logs {
            eprintln!("hubiod : [{}] {line}", self.loaded.manifest.id);
        }
        let undo = state.written.map(|path| UndoEntry::Remove { path });
        match r {
            Ok(output) => Ok(ToolRun {
                output,
                labels: Default::default(),
                undo,
            }),
            Err(e) => {
                // Un fichier créé avant l'échec est retiré.
                if let Some(UndoEntry::Remove { path }) = &undo
                    && let Ok(p) = HomePath::parse(path)
                {
                    let _ = ctx.home().remove_file(p.relative());
                }
                Err(convert(e))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn component_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components/org.hubio.text-tools")
    }

    fn load_with(manifest: &str) -> Result<Vec<Arc<dyn Tool>>, LoadError> {
        let m = Manifest::from_toml(manifest).unwrap();
        Runtime::new().unwrap().load(&component_dir(), &m)
    }

    fn load_err(manifest: &str) -> String {
        match load_with(manifest) {
            Ok(_) => panic!("chargement accepté"),
            Err(e) => e.to_string(),
        }
    }

    fn real_manifest() -> String {
        std::fs::read_to_string(component_dir().join("hubio.toml")).unwrap()
    }

    fn tools() -> Vec<Arc<dyn Tool>> {
        load_with(&real_manifest()).unwrap()
    }

    fn tool(name: &str) -> Arc<dyn Tool> {
        tools().into_iter().find(|t| t.name() == name).unwrap()
    }

    fn home() -> (tempfile::TempDir, ToolContext) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Documents/Docs")).unwrap();
        std::fs::write(
            dir.path().join("Documents/rapport.md"),
            "# Rapport\nbonjour monde bonjour\n## Détails\ntexte\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("secret.txt"), "clé").unwrap();
        let ctx = ToolContext::open(dir.path()).unwrap();
        (dir, ctx)
    }

    fn caps(list: &[&str]) -> Vec<Capability> {
        list.iter().map(|c| c.parse().unwrap()).collect()
    }

    #[test]
    fn loads_the_example_component() {
        let tools = tools();
        let names: Vec<_> = tools.iter().map(|t| t.name().to_owned()).collect();
        assert_eq!(names, ["text_stats", "markdown_outline", "text_slug"]);
        let outline = &tools[1];
        assert_eq!(outline.effect(), ToolEffect::Write);
        assert!(outline.reversible());
        assert_eq!(outline.input_schema()["required"], json!(["path", "to"]));
    }

    #[test]
    fn visibility_needs_invoke_and_fs_actions() {
        let stats = tool("text_stats");
        assert!(!stats.visible_to(&caps(&["fs:~/Documents:read"])));
        assert!(!stats.visible_to(&caps(&["tool:org.hubio.text-tools/text_stats:invoke"])));
        assert!(stats.visible_to(&caps(&[
            "tool:org.hubio.text-tools/text_stats:invoke",
            "fs:~/Documents:read"
        ])));
        assert!(stats.visible_to(&caps(&["tool:*:invoke", "fs:~:*"])));
        // Tous les outils du composant, par son id.
        assert!(stats.visible_to(&caps(&["tool:org.hubio.text-tools:invoke", "fs:~:*"])));
        let slug = tool("text_slug");
        assert!(slug.visible_to(&caps(&["tool:org.hubio.text-tools/text_slug:invoke"])));
        assert!(!slug.visible_to(&caps(&["tool:org.hubio.text-tools/text_stats:invoke"])));
        // Le nom seul ne suffit plus : il ne dit pas qui fournit l'outil.
        assert!(!slug.visible_to(&caps(&["tool:text_slug:invoke"])));
        assert!(!slug.visible_to(&caps(&["tool:org.example.other/text_slug:invoke"])));
    }

    #[test]
    fn required_is_checked_against_the_component_manifest() {
        let stats = tool("text_stats");
        let r = stats
            .required(&json!({"path": "~/Documents//rapport.md"}))
            .unwrap();
        let r: Vec<String> = r.iter().map(ToString::to_string).collect();
        assert_eq!(
            r,
            [
                "tool:org.hubio.text-tools/text_stats:invoke",
                "fs:~/Documents/rapport.md:read"
            ]
        );
        // Hors du manifeste du composant : refusé avant tout appel.
        let err = stats
            .required(&json!({"path": "~/secret.txt"}))
            .unwrap_err();
        assert!(err.to_string().contains("does not declare"), "{err}");
        let err = stats.required(&json!({"path": "/etc/passwd"})).unwrap_err();
        assert!(err.to_string().contains("~/"), "{err}");
        // Calcul pur : seulement le droit d'invoquer.
        let r = tool("text_slug").required(&json!({"text": "x"})).unwrap();
        assert_eq!(r, caps(&["tool:org.hubio.text-tools/text_slug:invoke"]));
    }

    #[test]
    fn runs_with_only_the_granted_files() {
        let (dir, ctx) = home();
        let out = tool("text_stats")
            .run(&ctx, &json!({"path": "~/Documents/rapport.md"}))
            .unwrap();
        assert!(out.output.starts_with("4 lines, 8 words"), "{}", out.output);
        assert!(out.output.contains("bonjour (2)"), "{}", out.output);
        assert!(out.undo.is_none());

        let out = tool("markdown_outline")
            .run(
                &ctx,
                &json!({"path": "~/Documents/rapport.md", "to": "~/Documents/Docs/plan.md"}),
            )
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("Documents/Docs/plan.md")).unwrap(),
            "- Rapport\n  - Détails\n"
        );
        assert_eq!(
            out.undo,
            Some(UndoEntry::Remove {
                path: "~/Documents/Docs/plan.md".into()
            })
        );
        // Jamais d'écrasement.
        let err = tool("markdown_outline")
            .run(
                &ctx,
                &json!({"path": "~/Documents/rapport.md", "to": "~/Documents/Docs/plan.md"}),
            )
            .unwrap_err();
        assert!(matches!(err, ToolError::Failed(_)), "{err}");

        let out = tool("text_slug")
            .run(&ctx, &json!({"text": "Rapport d'activité"}))
            .unwrap();
        assert_eq!(out.output, "rapport-d-activite");
    }

    #[test]
    fn host_refuses_what_was_not_granted() {
        let (_dir, ctx) = home();
        let mut state = HostState {
            home: Some(ctx.home().try_clone().unwrap()),
            allowed: caps(&["fs:~/Documents/rapport.md:read"]),
            written: None,
            logs: Vec::new(),
            limits: StoreLimitsBuilder::new().build(),
        };
        use fs::Host as _;
        assert!(
            state
                .read_file("~/Documents/rapport.md".into(), 0, 10)
                .is_ok()
        );
        for path in ["~/secret.txt", "~/Documents/../secret.txt", "/etc/passwd"] {
            assert!(state.read_file(path.into(), 0, 10).is_err(), "{path}");
        }
        assert!(state.list_dir("~/Documents".into()).is_err());
        assert!(state.write_file("~/Documents/x".into(), vec![]).is_err());
        // Sans racine (pendant `required`) : rien.
        state.home = None;
        assert!(
            state
                .read_file("~/Documents/rapport.md".into(), 0, 10)
                .is_err()
        );
    }

    #[test]
    fn rejects_inconsistent_manifests() {
        let m = real_manifest();
        // Un outil exporté mais non annoncé.
        let err = load_err(&m.replace(r#", "tool:text_slug""#, ""));
        assert!(err.contains("provides"), "{err}");
        // Un outil annoncé mais absent.
        let err = load_err(&m.replace(r#""tool:text_slug""#, r#""tool:text_slug", "tool:x""#));
        assert!(err.contains("does not export"), "{err}");
        // Un besoin que le composant ne déclare pas.
        let err = load_err(&m.replace(r#""fs:~/Documents/Docs:write","#, ""));
        assert!(err.contains("fs:write"), "{err}");
        // Seul un service peut être un composant WASM.
        let err = load_err(&m.replace(r#"kind = "service""#, r#"kind = "app""#));
        assert!(err.contains("service"), "{err}");
    }
}
