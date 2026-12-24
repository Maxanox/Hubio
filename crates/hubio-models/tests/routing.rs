//! Routage local / nuage d'après les étiquettes de la tâche, vérifié du
//! côté de `hubio-modeld` : une tâche `private` n'atteint jamais le
//! fournisseur « nuage » simulé.

use std::sync::{Arc, Mutex};

use hubio_core::Core;
use hubio_core::audit::AuditLog;
use hubio_core::journal::DEFAULT_RETENTION;
use hubio_core::policy::Policy;
use hubio_core::protocol::Request;
use hubio_models::scripted::Scripted;
use hubio_models::server::{self, Peers};
use hubio_models::{
    BoxFuture, ChatReply, ChatRequest, Location, ModelError, ModelInfo, ModelProvider, Router, Tier,
};
use serde_json::{Value, json};

/// Un fournisseur qui note les appels reçus.
struct Spy {
    inner: Scripted,
    calls: Arc<Mutex<Vec<String>>>,
}

impl ModelProvider for Spy {
    fn id(&self) -> &str {
        self.inner.id()
    }
    fn models(&self) -> &[ModelInfo] {
        self.inner.models()
    }
    fn chat<'a>(
        &'a self,
        request: &'a ChatRequest,
    ) -> BoxFuture<'a, Result<ChatReply, ModelError>> {
        self.calls.lock().unwrap().push(request.call.clone());
        self.inner.chat(request)
    }
}

fn info(id: &str, location: Location) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        provider: id.into(),
        tiers: vec![Tier::Default],
        location,
        context_window: 0,
        compact_at: 0,
        tools: true,
        price_in: 0,
        price_out: 0,
    }
}

const SCRIPT: &str = r#"
[[reply]]
text = "1"
[[reply]]
text = "2"
[[reply]]
text = "3"
[[reply]]
text = "4"
"#;

struct World {
    dir: tempfile::TempDir,
    socket: std::path::PathBuf,
    local: Arc<Mutex<Vec<String>>>,
    cloud: Arc<Mutex<Vec<String>>>,
    _runtime: tokio::runtime::Runtime,
}

const AGENT: &str = "org.test.cloudy";

fn world() -> World {
    world_with(SCRIPT)
}

/// Comme `world`, avec le script du fournisseur « nuage ».
fn world_with(cloud_script: &str) -> World {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().join("components").join(AGENT);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("hubio.toml"),
        format!(
            "id = \"{AGENT}\"\nname = \"x\"\nversion = \"0.1.0\"\nkind = \"agent\"\nentry = \"bin/x\"\n\
             capabilities = [\"model:local:invoke\", \"model:cloud:invoke\", \"fs:~/Downloads:list\", \"fs:~/Public:list\", \"fs:~/Notes:list\", \"fs:~/Notes:read\"]\n"
        ),
    )
    .unwrap();
    for sub in ["Downloads", "Public", "Notes"] {
        std::fs::create_dir_all(dir.path().join("home").join(sub)).unwrap();
    }
    let socket = dir.path().join("modeld.sock");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let local = Arc::new(Mutex::new(Vec::new()));
    let cloud = Arc::new(Mutex::new(Vec::new()));
    let providers: Vec<Arc<dyn ModelProvider>> = vec![
        Arc::new(Spy {
            inner: Scripted::from_toml(info("local", Location::Local), SCRIPT).unwrap(),
            calls: Arc::clone(&local),
        }),
        Arc::new(Spy {
            inner: Scripted::from_toml(info("nuage", Location::Cloud), cloud_script).unwrap(),
            calls: Arc::clone(&cloud),
        }),
    ];
    let listener = {
        let _guard = runtime.enter();
        tokio::net::UnixListener::bind(&socket).unwrap()
    };
    runtime.spawn(server::serve(
        listener,
        Arc::new(Router::new(providers)),
        Peers::Any,
    ));
    World {
        dir,
        socket,
        local,
        cloud,
        _runtime: runtime,
    }
}

/// L'utilisateur préfère le nuage et l'autorise ; `~/Public` n'est pas
/// privé. `local` : la machine a-t-elle un modèle local ?
fn core(w: &World, local: bool) -> Core {
    let policy = format!(
        r#"
        [[rule]]
        capability = "model:cloud:invoke"
        decision = "allow"
        [[label]]
        scope = "fs:~/Public"
        remove = ["private"]
        [models]
        prefer = "cloud"
        local = {local}
        "#
    );
    let mut core = Core::new(Policy::from_toml(&policy).unwrap(), AuditLog::in_memory());
    core.load_components(w.dir.path().join("components"))
        .unwrap();
    core.set_home(w.dir.path().join("home")).unwrap();
    core.open_state(
        w.dir.path().join(format!("state-{local}")),
        DEFAULT_RETENTION,
    )
    .unwrap();
    core.set_modeld(&w.socket);
    core
}

fn call(core: &mut Core, request: Value) -> Value {
    let request: Request = serde_json::from_value(request).unwrap();
    let response = core.handle(request);
    assert!(response.ok, "{:?}", response.error);
    response.result.unwrap()
}

fn task(core: &mut Core) -> u64 {
    call(
        core,
        json!({"method": "create_task", "params": {"description": "résumer", "budget": 20, "agent": AGENT}}),
    )["id"]
        .as_u64()
        .unwrap()
}

fn list(core: &mut Core, task: u64, dir: &str) {
    let r = call(
        core,
        json!({"method": "call_tool", "params": {"component": AGENT, "task": task, "op": format!("list{dir}"), "name": "fs_list", "arguments": {"dir": dir}, "reason": "voir"}}),
    );
    assert_eq!(r["status"], "done", "{r}");
}

fn invoke(core: &mut Core, task: u64, op: &str) -> Value {
    call(
        core,
        json!({"method": "invoke_model", "params": {
            "component": AGENT, "op": op, "task": task, "max_output_tokens": 50,
            "messages": [{"role": "user", "parts": [{"type": "text", "text": "Résume."}]}]
        }}),
    )
}

#[test]
fn a_private_task_never_reaches_the_cloud() {
    let w = world();
    let mut core = core(&w, true);
    let t = task(&mut core);

    // Rien de privé : le nuage, comme l'utilisateur le préfère.
    list(&mut core, t, "~/Public");
    assert_eq!(invoke(&mut core, t, "1")["status"], "done");
    assert_eq!(w.cloud.lock().unwrap().len(), 1);

    // La tâche lit un dossier privé : elle passe en local, et y reste.
    list(&mut core, t, "~/Notes");
    assert_eq!(invoke(&mut core, t, "2")["status"], "done");
    assert_eq!(w.cloud.lock().unwrap().len(), 1);
    assert_eq!(w.local.lock().unwrap().len(), 1);

    // Même une fois l'étiquette levée, le lieu ne revient pas au nuage.
    call(
        &mut core,
        json!({"method": "relabel_task", "params": {"task": t, "remove": {"private": true}, "reason": "rien de sensible"}}),
    );
    assert_eq!(invoke(&mut core, t, "3")["status"], "done");
    assert_eq!(w.cloud.lock().unwrap().len(), 1);
    assert_eq!(w.local.lock().unwrap().len(), 2);
}

/// L'utilisateur laisse les tâches privées aller dans le nuage
/// (`private_local = false`) : une tâche qui a lu ses notes y va.
#[test]
fn private_tasks_may_follow_the_preference() {
    let w = world();
    let mut core = core(&w, true);
    call(
        &mut core,
        json!({"method": "set_settings", "params": {"models": {"prefer": "cloud", "local": true, "private_local": false}}}),
    );
    let t = task(&mut core);
    list(&mut core, t, "~/Notes");
    let r = invoke(&mut core, t, "1");
    assert_eq!(r["status"], "done", "{r}");
    assert_eq!(w.cloud.lock().unwrap().len(), 1);
    assert_eq!(w.local.lock().unwrap().len(), 0);
}

#[test]
fn without_a_local_model() {
    let w = world();
    let mut core = core(&w, false);

    // Privé : l'utilisateur décide (carte « Send to the cloud? ») ; rien
    // n'est envoyé avant sa réponse, et la même op attend.
    let t = task(&mut core);
    list(&mut core, t, "~/Notes");
    let r = invoke(&mut core, t, "1");
    assert_eq!(r["status"], "pending", "{r}");
    let request = r["request"].as_u64().unwrap();
    // Redemander ne fait pas une seconde carte.
    assert_eq!(invoke(&mut core, t, "1")["request"], request);
    let pending = call(&mut core, json!({"method": "list_pending"}));
    assert_eq!(pending.as_array().unwrap().len(), 1, "{pending}");
    assert_eq!(pending[0]["capability"], "model:cloud:private");
    assert_eq!(
        pending[0]["says"],
        "Let the cloud model read what this task found in your files"
    );
    assert!(w.cloud.lock().unwrap().is_empty());
    // Pas « pour tout le hub ».
    let refused = core.handle(
        serde_json::from_value(
            json!({"method": "resolve", "params": {"request": request, "decision": "for_hub"}}),
        )
        .unwrap(),
    );
    assert!(!refused.ok);
    // Accordé une fois : toute la tâche peut aller dans le nuage.
    call(
        &mut core,
        json!({"method": "resolve", "params": {"request": request, "decision": "once"}}),
    );
    assert_eq!(invoke(&mut core, t, "1")["status"], "done");
    assert_eq!(invoke(&mut core, t, "2")["status"], "done");
    assert_eq!(w.cloud.lock().unwrap().len(), 2);

    // Privé et non fiable : pareil, et un refus ne se redemande pas.
    let t = task(&mut core);
    list(&mut core, t, "~/Downloads");
    let r = invoke(&mut core, t, "1");
    assert_eq!(r["status"], "pending", "{r}");
    let pending = call(&mut core, json!({"method": "list_pending"}));
    assert_eq!(
        pending[0]["says"],
        "Let the cloud model read what this task found in your files, some of it written by others"
    );
    call(
        &mut core,
        json!({"method": "resolve", "params": {"request": r["request"], "decision": "deny"}}),
    );
    let r = invoke(&mut core, t, "1");
    assert_eq!(r["status"], "denied", "{r}");
    assert!(
        r["reason"].as_str().unwrap().contains("off the cloud"),
        "{r}"
    );
    assert!(
        call(&mut core, json!({"method": "list_pending"}))
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(w.cloud.lock().unwrap().len(), 2);
    assert!(w.local.lock().unwrap().is_empty());
}

/// L'accord ne couvre pas un contenu non fiable lu après lui, et un agent
/// ne peut pas poser la question lui-même.
#[test]
fn the_cloud_consent_is_asked_again_for_untrusted_content() {
    let w = world();
    let mut core = core(&w, false);
    let t = task(&mut core);
    let forged = call(
        &mut core,
        json!({"method": "request_capability", "params": {"component": AGENT, "task": t,
               "capability": "model:cloud:private", "reason": "please"}}),
    );
    assert_eq!(forged["status"], "denied", "{forged}");
    list(&mut core, t, "~/Notes");
    let r = invoke(&mut core, t, "1");
    call(
        &mut core,
        json!({"method": "resolve", "params": {"request": r["request"], "decision": "once"}}),
    );
    assert_eq!(invoke(&mut core, t, "1")["status"], "done");
    list(&mut core, t, "~/Downloads");
    let r = invoke(&mut core, t, "2");
    assert_eq!(r["status"], "pending", "{r}");
    call(
        &mut core,
        json!({"method": "resolve", "params": {"request": r["request"], "decision": "once"}}),
    );
    assert_eq!(invoke(&mut core, t, "2")["status"], "done");
    assert_eq!(w.cloud.lock().unwrap().len(), 2);
}

/// Going on with a conversation asks nothing again for the file the user
/// already let the cloud read there; another file, or a list, does.
#[test]
fn a_yes_to_the_cloud_holds_for_the_same_file_in_the_conversation() {
    let w = world();
    let mut core = core(&w, false);
    for name in ["a.md", "b.md", "c.md"] {
        std::fs::write(w.dir.path().join("home/Notes").join(name), "x").unwrap();
    }
    // A request of the conversation, with what was said before.
    let ask = |core: &mut Core| {
        let t = task(core);
        call(
            core,
            json!({"method": "hub_history", "params": {"component": AGENT, "task": t}}),
        );
        t
    };
    let read = |core: &mut Core, t: u64, name: &str| {
        let r = call(
            core,
            json!({"method": "call_tool", "params": {"component": AGENT, "task": t, "op": name,
                   "name": "fs_read", "arguments": {"path": format!("~/Notes/{name}")}, "reason": "see"}}),
        );
        assert_eq!(r["status"], "done", "{r}");
    };
    let finish = |core: &mut Core, t: u64| {
        call(
            core,
            json!({"method": "complete_task", "params": {"component": AGENT, "task": t, "summary": "It says x."}}),
        );
    };
    let answer = |core: &mut Core, r: &Value, decision: &str| {
        assert_eq!(r["status"], "pending", "{r}");
        call(
            core,
            json!({"method": "resolve", "params": {"request": r["request"], "decision": decision}}),
        );
    };

    let t = ask(&mut core);
    read(&mut core, t, "a.md");
    let r = invoke(&mut core, t, "1");
    answer(&mut core, &r, "once");
    assert_eq!(invoke(&mut core, t, "1")["status"], "done");
    // Read after the yes: it goes out under it, but no card named it.
    read(&mut core, t, "c.md");
    assert_eq!(invoke(&mut core, t, "2")["status"], "done");
    finish(&mut core, t);

    // Twice in a row, so that the second goes through one without a card.
    for _ in 0..2 {
        let t = ask(&mut core);
        assert_eq!(invoke(&mut core, t, "1")["status"], "done");
        read(&mut core, t, "a.md");
        assert_eq!(invoke(&mut core, t, "2")["status"], "done");
        finish(&mut core, t);
    }

    let t = ask(&mut core);
    list(&mut core, t, "~/Notes");
    assert_eq!(invoke(&mut core, t, "1")["status"], "pending");
    let t = ask(&mut core);
    read(&mut core, t, "c.md");
    assert_eq!(invoke(&mut core, t, "1")["status"], "pending");
    let t = ask(&mut core);
    read(&mut core, t, "b.md");
    let r = invoke(&mut core, t, "1");
    answer(&mut core, &r, "deny");
    assert_eq!(invoke(&mut core, t, "1")["status"], "denied");
    finish(&mut core, t);

    // After a no, everything is asked again.
    let t = ask(&mut core);
    let r = invoke(&mut core, t, "1");
    assert_eq!(r["status"], "pending");
    let pending = call(&mut core, json!({"method": "list_pending"}));
    let card = pending
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["request"] == r["request"])
        .unwrap();
    assert_eq!(
        card["says"],
        "Let the cloud model go on with this conversation, which knows things from your files"
    );
}

/// La page Réglages : passer au nuage suffit (pas de règle à écrire), une
/// tâche privée reste en local, et une règle « refuser » de l'utilisateur
/// garde le dernier mot.
#[test]
fn the_settings_page_switches_to_the_cloud() {
    let w = world();
    let policy = Policy::from_toml(
        r#"
        [[label]]
        scope = "fs:~/Public"
        remove = ["private"]
        "#,
    )
    .unwrap();
    let mut core = Core::new(policy, AuditLog::in_memory());
    core.load_components(w.dir.path().join("components"))
        .unwrap();
    core.set_home(w.dir.path().join("home")).unwrap();
    core.open_settings(w.dir.path().join("settings.json"))
        .unwrap();
    core.set_modeld(&w.socket);

    // Par défaut : local.
    let t = task(&mut core);
    list(&mut core, t, "~/Public");
    assert_eq!(invoke(&mut core, t, "1")["status"], "done");
    assert_eq!(w.local.lock().unwrap().len(), 1);

    // L'utilisateur choisit le nuage dans les Réglages.
    let r = call(
        &mut core,
        json!({"method": "set_settings", "params": {"models": {"prefer": "cloud", "local": true}}}),
    );
    assert_eq!(r["models"]["prefer"], "cloud");
    let t = task(&mut core);
    list(&mut core, t, "~/Public");
    assert_eq!(invoke(&mut core, t, "1")["status"], "done");
    assert_eq!(w.cloud.lock().unwrap().len(), 1);

    // Une tâche privée reste en local.
    let t = task(&mut core);
    list(&mut core, t, "~/Notes");
    assert_eq!(invoke(&mut core, t, "1")["status"], "done");
    assert_eq!(w.cloud.lock().unwrap().len(), 1);
    assert_eq!(w.local.lock().unwrap().len(), 2);

    // Le choix survit au redémarrage du cœur.
    let mut again = Core::new(Policy::default(), AuditLog::in_memory());
    again
        .open_settings(w.dir.path().join("settings.json"))
        .unwrap();
    let v = again.handle(Request::GetSettings);
    assert_eq!(v.result.unwrap()["models"]["prefer"], "cloud");

    // Une règle « refuser » écrite par l'utilisateur passe avant le réglage.
    let policy = Policy::from_toml(
        r#"
        [[rule]]
        capability = "model:cloud:invoke"
        decision = "deny"
        [[label]]
        scope = "fs:~/Public"
        remove = ["private"]
        [models]
        prefer = "cloud"
        "#,
    )
    .unwrap();
    let mut strict = Core::new(policy, AuditLog::in_memory());
    strict
        .load_components(w.dir.path().join("components"))
        .unwrap();
    strict.set_home(w.dir.path().join("home")).unwrap();
    strict.set_modeld(&w.socket);
    let t = task(&mut strict);
    list(&mut strict, t, "~/Public");
    assert_eq!(invoke(&mut strict, t, "1")["status"], "done");
    assert_eq!(w.cloud.lock().unwrap().len(), 1);
    assert_eq!(w.local.lock().unwrap().len(), 3);
}

/// Nuage préféré, tâche non fiable mais pas privée : le nuage, durci en
/// « demander » par l'étiquette, n'est pas permis ; le modèle local sert
/// l'appel au lieu d'un refus.
#[test]
fn an_untrusted_task_falls_back_to_the_local_model() {
    let w = world();
    let policy = Policy::from_toml(
        r#"
        [[label]]
        scope = "fs:~/Downloads"
        remove = ["private"]
        [models]
        prefer = "cloud"
        "#,
    )
    .unwrap();
    let mut core = Core::new(policy, AuditLog::in_memory());
    core.load_components(w.dir.path().join("components"))
        .unwrap();
    core.set_home(w.dir.path().join("home")).unwrap();
    core.set_modeld(&w.socket);
    let t = task(&mut core);
    list(&mut core, t, "~/Downloads");
    assert_eq!(invoke(&mut core, t, "1")["status"], "done");
    assert!(w.cloud.lock().unwrap().is_empty());
    assert_eq!(w.local.lock().unwrap().len(), 1);
}

/// Même tâche non fiable, mais sans modèle local : le nuage sert l'appel
/// au lieu d'un refus silencieux (la réponse restait sur « Thinking »).
#[test]
fn an_untrusted_task_without_a_local_model_uses_the_cloud() {
    let w = world();
    let policy = Policy::from_toml(
        r#"
        [[label]]
        scope = "fs:~/Downloads"
        remove = ["private"]
        [models]
        prefer = "cloud"
        local = false
        "#,
    )
    .unwrap();
    let mut core = Core::new(policy, AuditLog::in_memory());
    core.load_components(w.dir.path().join("components"))
        .unwrap();
    core.set_home(w.dir.path().join("home")).unwrap();
    core.set_modeld(&w.socket);
    let t = task(&mut core);
    list(&mut core, t, "~/Downloads");
    assert_eq!(invoke(&mut core, t, "1")["status"], "done");
    assert_eq!(w.cloud.lock().unwrap().len(), 1);
    assert!(w.local.lock().unwrap().is_empty());
}

fn untrusted_core(w: &World, local: bool) -> Core {
    let policy = Policy::from_toml(&format!(
        r#"
        [[label]]
        scope = "fs:~/Downloads"
        remove = ["private"]
        [models]
        prefer = "cloud"
        local = {local}
        "#
    ))
    .unwrap();
    let mut core = Core::new(policy, AuditLog::in_memory());
    core.load_components(w.dir.path().join("components"))
        .unwrap();
    core.set_home(w.dir.path().join("home")).unwrap();
    core.set_modeld(&w.socket);
    core
}

/// Settings › Safety, profil Open avec les cases rouges levées : une tâche
/// privée qui a lu du contenu non fiable va dans le nuage, même avec un
/// modèle local. Lever les rouges demande une confirmation.
#[test]
fn the_open_profile_sends_everything_to_the_cloud() {
    let w = world();
    let mut core = core(&w, true);
    let r = call(
        &mut core,
        json!({"method": "set_safety", "params": {"profile": "open"}}),
    );
    assert_eq!(r["profile"], "open", "{r}");
    assert!(!r["red_candidates"].as_array().unwrap().is_empty());
    let r = call(
        &mut core,
        json!({"method": "set_safety", "params": {"lift_red": true}}),
    );
    assert!(r["needs_confirmation"].is_array(), "{r}");
    let r = call(
        &mut core,
        json!({"method": "set_safety", "params": {"lift_red": true, "confirm_red": true}}),
    );
    assert_eq!(r["lift_red"], true, "{r}");

    let t = task(&mut core);
    list(&mut core, t, "~/Downloads");
    let r = invoke(&mut core, t, "1");
    assert_eq!(r["status"], "done", "{r}");
    assert_eq!(w.cloud.lock().unwrap().len(), 1);
    assert!(w.local.lock().unwrap().is_empty());
}

/// Profil Strict sans modèle local : une tâche privée qui a lu du contenu
/// non fiable est refusée, sans carte « Send to the cloud? ».
#[test]
fn strict_refuses_a_private_untrusted_task_without_asking() {
    let w = world();
    let mut core = core(&w, false);
    call(
        &mut core,
        json!({"method": "set_safety", "params": {"profile": "strict"}}),
    );
    let t = task(&mut core);
    list(&mut core, t, "~/Downloads");
    let r = invoke(&mut core, t, "1");
    assert_ne!(r["status"], "done", "{r}");
    assert_ne!(r["status"], "pending", "{r}");
    let pending = call(&mut core, json!({"method": "list_pending"}));
    assert!(pending.as_array().unwrap().is_empty(), "{pending}");
    assert!(w.cloud.lock().unwrap().is_empty());
}

/// Case model.untrusted à « local only » sans modèle local : refusé, au
/// lieu du nuage de Balanced.
#[test]
fn untrusted_local_only_never_falls_back_to_the_cloud() {
    let w = world();
    let mut core = untrusted_core(&w, false);
    call(
        &mut core,
        json!({"method": "set_safety", "params": {"overrides": {"model.untrusted": "local_only"}}}),
    );
    let t = task(&mut core);
    list(&mut core, t, "~/Downloads");
    assert_ne!(invoke(&mut core, t, "1")["status"], "done");
    assert!(w.cloud.lock().unwrap().is_empty());
}

/// Case model.untrusted à « cloud » : le nuage, même avec un modèle local.
#[test]
fn untrusted_cloud_skips_the_local_model() {
    let w = world();
    let mut core = untrusted_core(&w, true);
    call(
        &mut core,
        json!({"method": "set_safety", "params": {"overrides": {"model.untrusted": "cloud"}}}),
    );
    let t = task(&mut core);
    list(&mut core, t, "~/Downloads");
    assert_eq!(invoke(&mut core, t, "1")["status"], "done");
    assert_eq!(w.cloud.lock().unwrap().len(), 1);
    assert!(w.local.lock().unwrap().is_empty());
}

/// Le fournisseur refuse pour quota (429), puis répond.
const QUOTA: &str = r#"
[[reply]]
error = "nuage answered 429: quota"
retryable = true
quota = true
[[reply]]
text = "2"
[[reply]]
text = "3"
"#;

/// S4, model.quota : « switch_to_local » passe la tâche au modèle local
/// (l'appel se refait aussitôt) ; « stop » arrête ; « wait » (Balanced)
/// laisse la boucle réessayer le nuage.
#[test]
fn a_quota_error_follows_the_setting() {
    // Passer au local.
    let w = world_with(QUOTA);
    let mut c = core(&w, true);
    call(
        &mut c,
        json!({"method": "set_safety", "params": {"overrides": {"model.quota": "switch_to_local"}}}),
    );
    let t = task(&mut c);
    let r = invoke(&mut c, t, "1");
    assert_eq!(r["status"], "failed", "{r}");
    assert_eq!(r["error"]["retryable"], true, "{r}");
    assert!(
        r["error"]["detail"]
            .as_str()
            .unwrap()
            .contains("local model"),
        "{r}"
    );
    let r = invoke(&mut c, t, "2");
    assert_eq!(r["status"], "done", "{r}");
    assert_eq!(w.cloud.lock().unwrap().len(), 1);
    assert_eq!(w.local.lock().unwrap().len(), 1);

    // Arrêter.
    let w = world_with(QUOTA);
    let mut c = core(&w, true);
    call(
        &mut c,
        json!({"method": "set_safety", "params": {"overrides": {"model.quota": "stop"}}}),
    );
    let t = task(&mut c);
    let r = invoke(&mut c, t, "1");
    assert_eq!(r["error"]["retryable"], false, "{r}");

    // Attendre (Balanced) : réessayé, toujours dans le nuage.
    let w = world_with(QUOTA);
    let mut c = core(&w, true);
    let t = task(&mut c);
    let r = invoke(&mut c, t, "1");
    assert_eq!(r["error"]["retryable"], true, "{r}");
    assert_eq!(invoke(&mut c, t, "2")["status"], "done");
    assert_eq!(w.cloud.lock().unwrap().len(), 2);
    assert!(w.local.lock().unwrap().is_empty());
}

/// S4, Model sources : un agent ou un hub gardent la tâche sur le modèle
/// local ; « local only » sans modèle local refuse, sans carte.
#[test]
fn model_sources_keep_a_task_local() {
    let w = world();
    let mut c = core(&w, true);
    let r = call(
        &mut c,
        json!({"method": "set_safety", "params": {"model_sources": [{"scope": format!("agent:{AGENT}"), "model": "local_first"}]}}),
    );
    assert_eq!(
        r["model_sources"][0]["scope"],
        format!("agent:{AGENT}"),
        "{r}"
    );
    let t = task(&mut c);
    assert_eq!(invoke(&mut c, t, "1")["status"], "done");
    assert!(w.cloud.lock().unwrap().is_empty());
    assert_eq!(w.local.lock().unwrap().len(), 1);

    // L'agent, « local only », sans modèle local : refusé.
    let w = world();
    let mut c = core(&w, false);
    call(
        &mut c,
        json!({"method": "set_safety", "params": {"model_sources": [{"scope": format!("agent:{AGENT}"), "model": "local_only"}]}}),
    );
    let t = task(&mut c);
    let r = invoke(&mut c, t, "1");
    assert_eq!(r["status"], "denied", "{r}");
    // Une tâche privée : refusée aussi, sans carte « Send to the cloud? ».
    let t = task(&mut c);
    list(&mut c, t, "~/Notes");
    let r = invoke(&mut c, t, "1");
    assert_eq!(r["status"], "denied", "{r}");
    let pending = call(&mut c, json!({"method": "list_pending"}));
    assert!(pending.as_array().unwrap().is_empty(), "{pending}");
    assert!(w.cloud.lock().unwrap().is_empty());
    // Une source invalide est refusée.
    let bad: Request = serde_json::from_value(
        json!({"method": "set_safety", "params": {"model_sources": [{"scope": "fs:~/Finance", "model": "local_only"}]}}),
    )
    .unwrap();
    assert!(!c.handle(bad).ok);
}

/// Open ne passe jamais au modèle local de lui-même (Maxence : « jamais
/// le local » dans ses essais).
#[test]
fn open_never_switches_to_the_local_model() {
    let w = world();
    let mut core = core(&w, true);
    let r = call(
        &mut core,
        json!({"method": "set_safety", "params": {"profile": "open"}}),
    );
    for cell in r["cells"].as_array().unwrap() {
        let id = cell["id"].as_str().unwrap();
        if id.starts_with("model.") {
            assert!(
                !matches!(
                    cell["value"].as_str(),
                    Some("switch_to_local" | "local_only" | "local_first")
                ),
                "{id}: {cell}"
            );
        }
    }
}
