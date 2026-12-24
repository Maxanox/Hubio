use std::path::Path;

use super::*;
use crate::audit::AuditLog;
use crate::identity::Peer;
use crate::journal::DEFAULT_RETENTION;
use crate::policy::Policy;

const HUBIO: &str = "org.hubio.assistant";

fn open(dir: &Path) -> Core {
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut core = Core::new(Policy::default(), AuditLog::in_memory());
    core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
        .unwrap();
    core.set_home(&home).unwrap();
    core.open_state(dir.join("state"), DEFAULT_RETENTION)
        .unwrap();
    core
}

fn run(core: &mut Core, peer: &Peer, method: &str, params: Value) -> Result<Value, String> {
    let request = if params == json!({}) {
        json!({"method": method})
    } else {
        json!({"method": method, "params": params})
    };
    let r = core.handle_as(peer, serde_json::from_value(request).unwrap());
    if r.ok {
        Ok(r.result.unwrap())
    } else {
        Err(r.error.unwrap())
    }
}

fn user(core: &mut Core, method: &str, params: Value) -> Value {
    run(core, &Peer::User, method, params).unwrap()
}

fn fill(core: &mut Core, field: &str, value: &str) {
    user(
        core,
        "set_profile_field",
        json!({"field": field, "value": value}),
    );
}

fn field(core: &mut Core, id: &str) -> Value {
    user(core, "get_profile", json!({}))["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == id)
        .unwrap()
        .clone()
}

fn ask(core: &mut Core, text: &str) -> u64 {
    user(
        core,
        "create_task",
        json!({"description": text, "agent": HUBIO}),
    )["id"]
        .as_u64()
        .unwrap()
}

fn tool(core: &mut Core, task: u64, op: &str, name: &str, args: Value) -> Value {
    run(
        core,
        &Peer::Agent(HUBIO.parse().unwrap()),
        "call_tool",
        json!({"task": task, "op": op, "name": name, "arguments": args, "reason": "test"}),
    )
    .unwrap()
}

fn ok(out: &Value) -> bool {
    out["status"] == "done" && out["output"]["is_error"] != true
}

fn label(core: &mut Core, task: u64, private: bool, untrusted: bool) {
    core.emit(
        task,
        "labels_added",
        json!({"add": {"private": private, "untrusted": untrusted}, "from": "test"}),
    )
    .unwrap();
}

fn recalled(core: &mut Core, task: u64) -> Value {
    core.hub_history(&HUBIO.parse().unwrap(), task).unwrap()["profile"].clone()
}

fn known(profile: &Value) -> Vec<&str> {
    profile["known"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["field"].as_str().unwrap())
        .collect()
}

fn undo(core: &mut Core, task: u64) -> Value {
    user(core, "pause_task", json!({"task": task}));
    user(core, "undo_task", json!({"task": task}))
}

/// Empty at first; what the user writes is checked, kept over a restart, and
/// greets them on the Home.
#[test]
fn the_briefs_are_in_the_language_of_the_profile() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    assert_eq!(core.writes_in(), "en");
    fill(&mut core, "language", "fr");
    assert_eq!(core.writes_in(), "fr");
    user(
        &mut core,
        "set_profile_access",
        json!({"field": "language", "access": "never"}),
    );
    assert_eq!(core.writes_in(), "en");
}

#[test]
fn the_user_fills_the_profile() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let all = user(&mut core, "get_profile", json!({}));
    assert!(
        all["fields"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["value"].is_null())
    );
    let name = |core: &mut Core| user(core, "get_home_layout", json!({}))["user_name"].clone();
    assert_eq!(name(&mut core), Value::Null);
    fill(&mut core, "first_name", " Maxence ");
    assert_eq!(name(&mut core), "Maxence");
    fill(&mut core, "nickname", "Max");
    assert_eq!(name(&mut core), "Max");
    fill(&mut core, "nickname", "");
    assert_eq!(name(&mut core), "Maxence");
    let bad = run(
        &mut core,
        &Peer::User,
        "set_profile_field",
        json!({"field": "phone", "value": "06 12"}),
    );
    assert!(bad.unwrap_err().contains("country code"));
    drop(core);
    let mut core = open(dir.path());
    assert_eq!(field(&mut core, "first_name")["value"], "Maxence");
    assert_eq!(field(&mut core, "first_name")["origin"], "user");
    user(&mut core, "clear_profile", json!({}));
    assert_eq!(field(&mut core, "first_name")["value"], Value::Null);
}

/// Hubio fills a field, knows it at the next request, and each change can be
/// undone in turn. The values stay out of the audit log.
#[test]
fn hubio_fills_and_undoes() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let t = ask(&mut core, "here is my name");
    let set = |core: &mut Core, op: &str, v: Value| {
        let out = tool(
            core,
            t,
            op,
            "profile_set",
            json!({"field": "first_name", "value": v}),
        );
        assert!(ok(&out), "{out}");
    };
    set(&mut core, "1", json!("Maxenc"));
    set(&mut core, "2", json!("Maxence"));
    set(&mut core, "3", Value::Null);
    assert_eq!(field(&mut core, "first_name")["value"], Value::Null);
    let next = ask(&mut core, "hello");
    assert!(
        recalled(&mut core, next)["empty"]
            .to_string()
            .contains("first_name")
    );
    let audit = user(&mut core, "audit_tail", json!({"limit": 100})).to_string();
    assert!(audit.contains("profile_changed"));
    // An argument of the wrong type is quoted by the error, not by the audit.
    let bad = tool(
        &mut core,
        t,
        "4",
        "profile_set",
        json!({"field": "postal_code", "value": 69003}),
    );
    assert_eq!(bad["status"], "invalid", "{bad}");
    let after = user(&mut core, "audit_tail", json!({"limit": 1})).to_string();
    assert!(
        after.contains("tool_rejected") && !after.contains("69003"),
        "{after}"
    );
    assert_eq!(field(&mut core, "first_name")["former"], true);
    assert!(!audit.contains("Maxenc"), "{audit}");

    let entries: Vec<_> = core
        .changes_of(t, false)
        .into_iter()
        .map(|c| c.undo.unwrap())
        .collect();
    assert_eq!(entries.len(), 3);
    assert!(core.profile_undo(&entries[0]).is_err());
    core.profile_undo(&entries[2]).unwrap();
    assert_eq!(field(&mut core, "first_name")["value"], "Maxence");
    assert_eq!(known(&recalled(&mut core, next)), ["first_name"]);
    core.profile_undo(&entries[1]).unwrap();
    assert_eq!(field(&mut core, "first_name")["value"], "Maxenc");
    core.profile_undo(&entries[0]).unwrap();
    assert_eq!(field(&mut core, "first_name")["value"], Value::Null);
}

/// "Undo changes" gives back the user's own value; once the user rewrote the
/// field, there is nothing left to undo.
#[test]
fn undo_respects_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    fill(&mut core, "city", "Paris");
    let t = ask(&mut core, "I moved to Lyon");
    let moved = json!({"field": "city", "value": "Lyon"});
    assert!(ok(&tool(&mut core, t, "1", "profile_set", moved.clone())));
    undo(&mut core, t);
    assert_eq!(field(&mut core, "city")["value"], "Paris");
    assert_eq!(field(&mut core, "city")["origin"], "user");

    let t = ask(&mut core, "I moved to Lyon");
    assert!(ok(&tool(&mut core, t, "1", "profile_set", moved)));
    fill(&mut core, "city", "Nantes");
    undo(&mut core, t);
    assert_eq!(field(&mut core, "city")["value"], "Nantes");
    let kept: i64 = core
        .memory
        .conn
        .query_row("SELECT count(*) FROM profile_history", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, 0, "a former value stayed behind");

    // What Hubio emptied is still there for undo, until the user erases it.
    let t = ask(&mut core, "forget my city");
    let empty = json!({"field": "city", "value": null});
    assert!(ok(&tool(&mut core, t, "1", "profile_set", empty)));
    let f = field(&mut core, "city");
    assert_eq!((&f["value"], &f["former"]), (&Value::Null, &json!(true)));
    fill(&mut core, "city", "");
    assert_eq!(field(&mut core, "city")["former"], false);
    undo(&mut core, t);
    assert_eq!(field(&mut core, "city")["value"], Value::Null);
}

/// The access chosen for each field, and the settings of the memory.
#[test]
fn hubio_gets_what_the_user_chose() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    fill(&mut core, "first_name", "Maxence");
    fill(&mut core, "phone", "+33 6 12 34 56 78");
    fill(&mut core, "city", "Lyon");
    user(
        &mut core,
        "set_profile_access",
        json!({"field": "city", "access": "never"}),
    );
    let t = ask(&mut core, "call me");
    let p = recalled(&mut core, t);
    assert_eq!(known(&p), ["first_name"]);
    assert_eq!(p["on_request"], json!(["phone"]));
    assert!(!p.to_string().contains("city"));
    assert!(!p.to_string().contains("+336"));
    let read = tool(
        &mut core,
        t,
        "1",
        "profile_read",
        json!({"fields": ["phone", "email"]}),
    );
    assert!(read.to_string().contains("+33612345678"), "{read}");
    for (op, name, args) in [
        ("2", "profile_read", json!({"fields": ["city"]})),
        (
            "3",
            "profile_set",
            json!({"field": "city", "value": "Oslo"}),
        ),
    ] {
        let out = tool(&mut core, t, op, name, args);
        assert!(!ok(&out), "{out}");
        assert!(!out.to_string().contains("Lyon"));
    }
    // Nor by undoing what it wrote before the field was closed.
    let email = json!({"field": "email", "value": "a@b.fr"});
    assert!(ok(&tool(&mut core, t, "6", "profile_set", email)));
    user(
        &mut core,
        "set_profile_access",
        json!({"field": "email", "access": "never"}),
    );
    let entry = core.changes_of(t, false).pop().unwrap().undo.unwrap();
    assert!(core.profile_undo_blocked(&entry, true).is_some());
    assert!(core.profile_undo_blocked(&entry, false).is_none());
    user(
        &mut core,
        "set_profile_access",
        json!({"field": "email", "access": "always"}),
    );
    user(&mut core, "set_memory_settings", json!({"write": "ask"}));
    let out = tool(
        &mut core,
        t,
        "4",
        "profile_set",
        json!({"field": "email", "value": "a@b.fr"}),
    );
    assert_ne!(out["status"], "done", "{out}");
    user(&mut core, "set_memory_settings", json!({"recall": "off"}));
    assert_eq!(recalled(&mut core, t), Value::Null);
    user(&mut core, "set_memory_settings", json!({"enabled": false}));
    let out = tool(
        &mut core,
        t,
        "5",
        "profile_read",
        json!({"fields": ["phone"]}),
    );
    assert!(!ok(&out), "{out}");
}

/// Untrusted content never reaches a field; a private value isn't recalled
/// by default, and makes private the task that reads it.
#[test]
fn labels() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    user(
        &mut core,
        "set_safety",
        json!({"profile": "open", "confirm_red": true}),
    );
    let t = ask(&mut core, "read this page");
    label(&mut core, t, false, true);
    let out = tool(
        &mut core,
        t,
        "1",
        "profile_set",
        json!({"field": "email", "value": "evil@example.com"}),
    );
    // Refused at once, whatever the safety profile: no approval to give.
    assert_eq!(out["status"], "invalid", "{out}");
    assert_eq!(field(&mut core, "email")["value"], Value::Null);

    let t = ask(&mut core, "private");
    label(&mut core, t, true, false);
    let out = tool(
        &mut core,
        t,
        "1",
        "profile_set",
        json!({"field": "occupation", "value": "Spy"}),
    );
    assert!(ok(&out), "{out}");
    user(&mut core, "set_memory_settings", json!({"recall": "user"}));
    let t = ask(&mut core, "hello");
    let p = recalled(&mut core, t);
    assert_eq!(p["on_request"], json!(["occupation"]));
    assert!(!core.task(t).unwrap().labels.private);
    // Guessing it says nothing.
    let guess = tool(
        &mut core,
        t,
        "1",
        "profile_set",
        json!({"field": "occupation", "value": "Spy"}),
    );
    assert!(!guess.to_string().contains("Nothing changed"), "{guess}");
    undo(&mut core, t);
    user(&mut core, "set_memory_settings", json!({"recall": "all"}));
    let t = ask(&mut core, "hello");
    assert_eq!(known(&recalled(&mut core, t)), ["occupation"]);
    assert!(core.task(t).unwrap().labels.private);
}

/// An app reads the fields it declared, no other, and never writes; a rule
/// of the user closes them.
#[test]
fn apps_read_what_they_declared() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    fill(&mut core, "first_name", "Maxence");
    fill(&mut core, "phone", "+33612345678");
    let manifest = |id: &str, caps: &str| {
        hubio_manifest::Manifest::from_toml(&format!(
            "id = \"{id}\"\nname = \"Letters\"\nversion = \"0.1.0\"\nkind = \"app\"\nentry = \"index.html\"\ncapabilities = [{caps}]"
        ))
        .unwrap()
    };
    core.register(manifest(
        "org.test.letters",
        r#""ui:window:open", "profile:first_name:read", "profile:email:read""#,
    ));
    core.register(manifest("org.test.plain", r#""ui:window:open""#));
    let get = |core: &mut Core, app: &str| {
        run(
            core,
            &Peer::User,
            "app_tool",
            json!({"app": app, "name": "profile_get", "arguments": {}}),
        )
    };
    assert_eq!(
        get(&mut core, "org.test.letters").unwrap(),
        json!({"first_name": "Maxence", "email": null})
    );
    assert!(
        get(&mut core, "org.test.plain")
            .unwrap_err()
            .contains("no right")
    );
    assert_eq!(field(&mut core, "first_name")["apps"], json!(["Letters"]));
    assert_eq!(field(&mut core, "phone")["apps"], json!([]));
    core.policy.rules.push(crate::policy::Rule {
        capability: "profile:*:read".parse().unwrap(),
        decision: crate::policy::Decision::Deny,
        agent: None,
    });
    assert!(get(&mut core, "org.test.letters").is_err());

    let right = |c: &str| vec![c.parse().unwrap()];
    assert!(
        core.check_app_capabilities(&right("profile:email:read"))
            .is_ok()
    );
    assert!(
        core.check_app_capabilities(&right("profile:*:read"))
            .is_err()
    );
    assert!(
        core.check_app_capabilities(&right("profile:email:write"))
            .is_err()
    );
}

/// Choices that can't be read close every field to Hubio.
#[test]
fn unreadable_access_closes() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    fill(&mut core, "first_name", "Maxence");
    core.memory
        .conn
        .execute(
            "INSERT INTO setting(key, value) VALUES (?1, 'x')",
            [ACCESS_KEY],
        )
        .unwrap();
    let t = ask(&mut core, "hello");
    assert!(known(&recalled(&mut core, t)).is_empty());
}

// ---- Web forms (`forms.rs`) ----

const PAGE: &str = "https://shop.example.com/signup";

fn form() -> Value {
    json!([
        {"i": 0, "key": "a", "tag": "input", "type": "text", "label": "First name"},
        {"i": 1, "key": "b", "tag": "input", "type": "email", "label": "Email"},
        {"i": 2, "key": "c", "tag": "input", "type": "tel", "label": "Phone"},
        {"i": 3, "key": "d", "tag": "input", "type": "text", "label": "City", "filled": true},
        {"i": 4, "key": "e", "tag": "input", "type": "password", "label": "Password"},
    ])
}

fn matched(core: &mut Core) -> Value {
    user(
        core,
        "web_form_match",
        json!({"url": PAGE, "lang": "en", "inputs": form()}),
    )
}

/// The list holds what the profile can write, says what is empty in the
/// profile, and leaves what the user typed.
#[test]
fn a_web_form_is_matched_with_the_profile() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    fill(&mut core, "first_name", "Ada");
    fill(&mut core, "email", "ada@example.com");
    fill(&mut core, "city", "Lyon");
    let m = matched(&mut core);
    assert_eq!(m["site"], "example.com");
    assert_eq!(m["mode"], "offer");
    assert_eq!(m["worth_offering"], true);
    let items = m["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["values"], json!(["Ada"]));
    assert_eq!(items[1]["fields"], json!(["email"]));
    assert_eq!(m["missing"], json!(["Phone"]));

    // Filling is audited by field names, without the values.
    user(
        &mut core,
        "web_form_fill",
        json!({"url": PAGE, "fields": ["first_name", "email"]}),
    );
    let audit =
        serde_json::to_string(&user(&mut core, "audit_tail", json!({"limit": 20}))).unwrap();
    assert!(audit.contains("web_form_fill"));
    assert!(!audit.contains("ada@example.com"), "{audit}");
}

/// Everything is the user's choice: when, on which site, with which field.
#[test]
fn the_user_sets_when_and_where_forms_are_filled() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    fill(&mut core, "first_name", "Ada");
    fill(&mut core, "email", "ada@example.com");
    let fill_it = |core: &mut Core, auto: bool| {
        run(
            core,
            &Peer::User,
            "web_form_fill",
            json!({"url": PAGE, "fields": ["email"], "auto": auto}),
        )
    };
    assert!(
        fill_it(&mut core, true).is_err(),
        "not by itself by default"
    );
    let set = |core: &mut Core, p: Value| user(core, "set_web_form_settings", p);
    set(
        &mut core,
        json!({"site": "www.example.com", "site_mode": "auto"}),
    );
    assert_eq!(matched(&mut core)["site_mode"], "auto");
    assert!(fill_it(&mut core, true).is_ok());

    set(&mut core, json!({"field": "email", "field_used": false}));
    let m = matched(&mut core);
    assert_eq!(m["items"].as_array().unwrap().len(), 1);
    assert_eq!(m["missing"], json!(["Phone"]), "kept out, not missing");
    assert!(fill_it(&mut core, false).unwrap_err().contains("kept out"));
    set(&mut core, json!({"field": "email", "field_used": true}));

    set(&mut core, json!({"mode": "never", "site": "example.com"}));
    drop(core);
    let mut core = open(dir.path());
    let m = matched(&mut core);
    assert_eq!(
        (&m["mode"], &m["site_mode"]),
        (&json!("never"), &Value::Null)
    );
    assert!(m["items"].as_array().unwrap().is_empty());
    assert!(fill_it(&mut core, false).is_err());

    for bad in [
        json!({"mode": "sometimes"}),
        json!({"site": "localhost", "site_mode": "auto"}),
    ] {
        assert!(run(&mut core, &Peer::User, "set_web_form_settings", bad).is_err());
    }
    // An agent has none of these methods.
    let agent = Peer::Agent(HUBIO.parse().unwrap());
    assert!(
        run(
            &mut core,
            &agent,
            "web_form_match",
            json!({"url": PAGE, "inputs": form()})
        )
        .is_err()
    );
}

/// Hubio only offers: its tool gives it neither a field nor a value.
#[test]
fn hubio_offers_and_the_user_fills() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    fill(&mut core, "email", "ada@example.com");
    let page = user(&mut core, "web_page_save", json!({"hub": "", "url": PAGE}))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let task = ask(&mut core, "Fill this form");
    // Even after it read the page: the offer fills nothing.
    label(&mut core, task, false, true);
    let args = json!({"page": format!("page:{page}")});
    let out = tool(&mut core, task, "o1", "web_form_offer", args.clone());
    assert!(ok(&out), "{out}");
    assert!(!out.to_string().contains("ada@"));
    let none = tool(
        &mut core,
        task,
        "o2",
        "web_form_offer",
        json!({"page": "page:p99"}),
    );
    assert!(!ok(&none));
    user(
        &mut core,
        "set_web_form_settings",
        json!({"site": "example.com", "site_mode": "never"}),
    );
    let off = tool(&mut core, task, "o3", "web_form_offer", args);
    assert!(off.to_string().contains("turned off"), "{off}");
}
