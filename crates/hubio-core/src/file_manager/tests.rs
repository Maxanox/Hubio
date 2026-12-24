use super::*;
use crate::audit::AuditLog;
use crate::journal::DEFAULT_RETENTION;
use crate::policy::Policy;

fn open(dir: &Path) -> Core {
    let home = dir.join("home");
    for d in ["Downloads", "Documents/Docs", "Pictures"] {
        std::fs::create_dir_all(home.join(d)).unwrap();
    }
    let mut core = Core::new(Policy::default(), AuditLog::in_memory());
    core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
        .unwrap();
    core.set_home(&home).unwrap();
    core.open_state(dir.join("state"), DEFAULT_RETENTION)
        .unwrap();
    core
}

fn put(dir: &Path, path: &str, text: &str) {
    let path = dir.join("home").join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn there(dir: &Path, path: &str) -> bool {
    dir.join("home").join(path).exists()
}

fn change(core: &mut Core, v: Value) -> Value {
    asked(core, "files_change", json!({"change": v}))
}

/// What the interface gets.
fn asked(core: &mut Core, method: &str, params: Value) -> Value {
    let request = json!({"method": method, "params": params});
    let r = core.handle(serde_json::from_value(request).unwrap());
    assert!(r.ok, "{:?}", r.error);
    r.result.unwrap()
}

fn preview(core: &mut Core, path: &str) -> Value {
    asked(core, "file_preview", json!({"path": path}))
}

fn names(v: &Value) -> Vec<&str> {
    let mut names: Vec<&str> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn a_folder_is_listed_without_its_hidden_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    put(dir.path(), "Downloads/a.txt", "a");
    put(dir.path(), "Downloads/.b", "b");
    let list = core.files_list("~/Downloads", false).unwrap();
    assert_eq!(names(&list), ["a.txt"]);
    assert_eq!(list["entries"][0]["untrusted"], true);
    assert_eq!(
        names(&core.files_list("~/Downloads", true).unwrap()).len(),
        2
    );
    assert!(core.files_list("~/../etc", false).is_err());
    let p = preview(&mut core, "~/Downloads/a.txt");
    assert_eq!(p["text"], "a");
    assert_eq!(
        asked(&mut core, "file_data", json!({"path": "~/Downloads/a.txt"}))["data"],
        "YQ=="
    );
}

#[test]
fn the_latest_files_come_from_every_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    put(dir.path(), "Documents/old.md", "a");
    put(dir.path(), "Trips/new.md", "b");
    put(dir.path(), "Trips/gone.md", "c");
    let home = dir.path().join("home");
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(home.join("Documents/old.md"))
        .unwrap()
        .set_modified(long_ago)
        .unwrap();
    core.scan_files_now().unwrap();
    std::fs::remove_file(home.join("Trips/gone.md")).unwrap();
    let recent = asked(&mut core, "files_recent", Value::Null);
    assert_eq!(names(&recent), ["new.md", "old.md"], "{recent}");
}

#[test]
fn renaming_moving_and_throwing_away_can_all_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut core = open(d);
    put(d, "Pictures/a.txt", "a");
    put(d, "Documents/a.txt", "other");
    let r = change(
        &mut core,
        json!({"action": "rename", "path": "~/Pictures/a.txt", "name": "b.txt"}),
    );
    assert_eq!(r["paths"][0], "~/Pictures/b.txt");
    core.files_undo(r["undo"].as_u64().unwrap()).unwrap();
    assert!(there(d, "Pictures/a.txt"));
    // Nothing is overwritten.
    let r = change(
        &mut core,
        json!({"action": "move", "paths": ["~/Pictures/a.txt"], "to": "~/Documents"}),
    );
    assert_eq!(r["paths"][0], "~/Documents/a (1).txt");
    core.files_undo(r["undo"].as_u64().unwrap()).unwrap();
    // The trash remembers the place, over a restart too, folders included.
    put(d, "Pictures/trip/one.txt", "1");
    let r = change(
        &mut core,
        json!({"action": "trash", "paths": ["~/Pictures/a.txt", "~/Pictures/trip"]}),
    );
    assert!(!there(d, "Pictures/trip") && !there(d, "Pictures/a.txt"));
    assert!(core.files_undo(r["undo"].as_u64().unwrap() + 1).is_err());
    drop(core);
    let mut core = open(d);
    let trash = core.files_trashed().unwrap();
    assert_eq!(names(&trash), ["a.txt", "trip"]);
    let r = change(&mut core, json!({"action": "restore", "names": ["trip"]}));
    assert_eq!(r["paths"][0], "~/Pictures/trip");
    assert!(there(d, "Pictures/trip/one.txt"));
    core.files_undo(r["undo"].as_u64().unwrap()).unwrap();
    assert_eq!(names(&core.files_trashed().unwrap()), ["a.txt", "trip"]);
    let r = change(
        &mut core,
        json!({"action": "erase", "names": ["trip", "a.txt"]}),
    );
    assert!(r["undo"].is_null());
    assert!(names(&core.files_trashed().unwrap()).is_empty());
}

#[test]
fn a_copy_and_a_new_folder_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut core = open(d);
    put(d, "Pictures/trip/one.txt", "1");
    let r = change(
        &mut core,
        json!({"action": "copy", "paths": ["~/Pictures/trip"], "to": "~/Pictures"}),
    );
    assert_eq!(r["paths"][0], "~/Pictures/trip (1)");
    assert!(there(d, "Pictures/trip (1)/one.txt"));
    core.files_undo(r["undo"].as_u64().unwrap()).unwrap();
    assert!(!there(d, "Pictures/trip (1)") && there(d, "Pictures/trip/one.txt"));
    let r = change(
        &mut core,
        json!({"action": "new_folder", "dir": "~", "name": "Taxes"}),
    );
    put(d, "Taxes/2026.txt", "x");
    // Something is in it now: it stays.
    assert!(core.files_undo(r["undo"].as_u64().unwrap()).is_err());
    assert!(there(d, "Taxes/2026.txt"));
}

#[test]
fn what_hubio_needs_and_bad_names_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    put(dir.path(), "a.txt", "a");
    put(dir.path(), "b/c.txt", "c");
    for bad in [
        json!({"action": "trash", "paths": ["~/Documents/Docs"]}),
        json!({"action": "trash", "paths": ["~"]}),
        json!({"action": "trash", "paths": ["~/.hubio/corbeille"]}),
        json!({"action": "rename", "path": "~/a.txt", "name": "../a.txt"}),
        json!({"action": "rename", "path": "~/a.txt", "name": "b"}),
        json!({"action": "move", "paths": ["~/a.txt"], "to": "~/.hubio"}),
        json!({"action": "move", "paths": ["~/b"], "to": "~/b"}),
        json!({"action": "erase", "names": [".."]}),
        json!({"action": "restore", "names": ["../../a.txt"]}),
    ] {
        let r = core.files_change(serde_json::from_value(bad.clone()).unwrap());
        assert!(r.is_err(), "{bad}: {r:?}");
    }
    assert!(there(dir.path(), "a.txt") && there(dir.path(), "b/c.txt"));
}

#[test]
fn hubs_and_labels_follow_a_moved_file() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut core = open(d);
    put(d, "Downloads/trip/plan.txt", "from the Web");
    let hub = core
        .handle(
            serde_json::from_value(json!({"method": "create_hub", "params": {"name": "Trip"}}))
                .unwrap(),
        )
        .result
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    core.add_to_hub(
        "user",
        &hub,
        &serde_json::from_value(json!({"kind": "file", "target": "~/Downloads/trip/plan.txt"}))
            .unwrap(),
    )
    .unwrap();
    let r = change(
        &mut core,
        json!({"action": "move", "paths": ["~/Downloads/trip"], "to": "~/Pictures"}),
    );
    let moved = preview(&mut core, "~/Pictures/trip/plan.txt");
    assert_eq!(moved["hubs"][0], hub.as_str());
    assert_eq!(moved["untrusted"], true);
    // The mark is kept over a restart.
    drop(core);
    let mut core = open(d);
    assert_eq!(
        preview(&mut core, "~/Pictures/trip/plan.txt")["untrusted"],
        true
    );
    let r2 = change(
        &mut core,
        json!({"action": "rename", "path": "~/Pictures/trip", "name": "Lisbon"}),
    );
    assert_eq!(
        preview(&mut core, "~/Pictures/Lisbon/plan.txt")["untrusted"],
        true
    );
    core.files_undo(r2["undo"].as_u64().unwrap()).unwrap();
    assert!(core.labels.moved().contains_key("~/Pictures/trip"));
    assert_eq!(core.labels.moved().len(), 1);
    assert!(r["undo"].is_u64());
}

#[test]
fn a_text_is_written_unless_someone_wrote_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut core = open(d);
    put(d, "Documents/list.txt", "milk");
    let read = preview(&mut core, "~/Documents/list.txt");
    let write = |text: &str, at: &Value| json!({"action": "write", "path": "~/Documents/list.txt", "text": text, "modified_ms": at});
    let r = change(&mut core, write("milk, eggs", &read["modified_ms"]));
    assert_eq!(
        preview(&mut core, "~/Documents/list.txt")["text"],
        "milk, eggs"
    );
    core.files_undo(r["undo"].as_u64().unwrap()).unwrap();
    assert_eq!(preview(&mut core, "~/Documents/list.txt")["text"], "milk");
    let old = write("lost", &json!(12));
    assert!(
        core.files_change(serde_json::from_value(old).unwrap())
            .is_err()
    );
    let r = change(
        &mut core,
        json!({"action": "write", "path": "~/Documents/list.txt", "text": "", "modified_ms": 0}),
    );
    assert_eq!(r["paths"][0], "~/Documents/list (1).txt");
}

#[test]
fn a_document_is_read_found_and_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("../hubio-documents/tests/files");
    std::fs::copy(
        files.join("invoice.pdf"),
        dir.path().join("home/Documents/invoice.pdf"),
    )
    .unwrap();
    put(dir.path(), "Documents/broken.pdf", "not a pdf");
    let p = preview(&mut core, "~/Documents/invoice.pdf");
    assert!(p["text"].as_str().unwrap().contains("Alma Studio, Lisbon"));
    assert_eq!(p["extracted"], true);
    let broken = preview(&mut core, "~/Documents/broken.pdf");
    assert_eq!(
        (&broken["text"], broken["note"].is_string()),
        (&Value::Null, true)
    );
    let write = json!({"action": "write", "path": "~/Documents/invoice.pdf", "text": "x",
                       "modified_ms": p["modified_ms"]});
    assert!(
        core.files_change(serde_json::from_value(write).unwrap())
            .is_err()
    );
    core.scan_files_now().unwrap();
    let found = core.os_search("workshop", vec![], None, None).unwrap();
    assert!(found.to_string().contains("invoice.pdf"), "{found}");
}

#[test]
fn the_mark_stays_with_the_file_whatever_happens() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut core = open(d);
    put(d, "Downloads/a.txt", "from the Web");
    change(
        &mut core,
        json!({"action": "move", "paths": ["~/Downloads/a.txt"], "to": "~/Pictures"}),
    );
    // A move that fails: the file is still there, still marked.
    put(d, "Documents/full/b.txt", "b");
    let home = core.user_home().unwrap();
    let (from, to) = (parse("~/Pictures/a.txt"), parse("~/Documents/full"));
    assert!(core.relocate(&home, &from.unwrap(), &to.unwrap()).is_err());
    assert_eq!(preview(&mut core, "~/Pictures/a.txt")["untrusted"], true);
    assert_eq!(
        preview(&mut core, "~/Documents/full/b.txt")["untrusted"],
        Value::Null
    );
    // A rule about a folder inside the one that moves.
    put(d, "Documents/work/inbox/mail.txt", "from someone");
    put(d, "Documents/work/mine.txt", "mine");
    core.labels.set_user(vec![crate::labels::LabelRule {
        scope: "fs:~/Documents/work/inbox".into(),
        add: vec![crate::labels::Label::Untrusted],
        remove: vec![],
    }]);
    change(
        &mut core,
        json!({"action": "rename", "path": "~/Documents/work", "name": "job"}),
    );
    let mail = preview(&mut core, "~/Documents/job/inbox/mail.txt");
    assert_eq!(mail["untrusted"], true);
    assert!(mail["item"].as_str().unwrap().starts_with('x'));
    let mine = preview(&mut core, "~/Documents/job/mine.txt");
    assert_eq!(mine["untrusted"], Value::Null);
}

fn receive(core: &mut Core, v: Value) -> Response {
    let request = json!({"method": "file_receive", "params": {"receive": v}});
    core.handle(serde_json::from_value(request).unwrap())
}

#[test]
fn a_file_from_the_web_lands_in_downloads_once_whole() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    put(dir.path(), "Downloads/plan.txt", "mine");
    // Left by a run that stopped halfway.
    put(dir.path(), "Downloads/.hubio-receiving-7", "half");
    let started = receive(
        &mut core,
        json!({"step": "start", "name": "../plan.txt", "from": "example.com"}),
    );
    let id = started.result.unwrap()["id"].as_u64().unwrap();
    assert!(!there(dir.path(), "Downloads/.hubio-receiving-7") || id == 7);
    for data in ["aGVs", "bG8="] {
        assert!(receive(&mut core, json!({"step": "data", "id": id, "data": data})).ok);
    }
    assert!(!there(dir.path(), "Downloads/plan (1).txt"));
    let end = receive(&mut core, json!({"step": "end", "id": id}));
    assert_eq!(end.result.unwrap()["path"], "~/Downloads/plan (1).txt");
    let home = dir.path().join("home/Downloads");
    assert_eq!(std::fs::read(home.join("plan (1).txt")).unwrap(), b"hello");
    assert_eq!(std::fs::read(home.join("plan.txt")).unwrap(), b"mine");
    // Done: nothing more can be added to it.
    assert!(!receive(&mut core, json!({"step": "data", "id": id, "data": "eA=="})).ok);
}

#[test]
fn a_picture_for_a_doc_goes_beside_the_docs() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let start = json!({"step": "start", "name": "a.png", "from": "", "in_doc": true});
    for path in ["a.png", "a (1).png"] {
        let started = receive(&mut core, start.clone());
        let id = started.result.unwrap()["id"].as_u64().unwrap();
        let end = receive(&mut core, json!({"step": "end", "id": id}));
        let path = format!("~/Documents/Docs/Pictures/{path}");
        assert_eq!(end.result.unwrap()["path"], json!(path));
    }
}

#[test]
fn a_download_stopped_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let start = json!({"step": "start", "name": "big.zip", "from": "example.com"});
    let started = receive(&mut core, start.clone());
    let id = started.result.unwrap()["id"].as_u64().unwrap();
    assert!(receive(&mut core, json!({"step": "cancel", "id": id})).ok);
    let left = std::fs::read_dir(dir.path().join("home/Downloads")).unwrap();
    assert_eq!(left.count(), 0);
    // A page can't start hundreds of them.
    let started = (0..50)
        .filter(|_| receive(&mut core, start.clone()).ok)
        .count();
    assert!(started < 20, "{started}");
}

#[test]
fn a_quick_note_goes_under_its_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let read =
        || std::fs::read_to_string(dir.path().join("home/Documents/Docs/Quick notes.md")).unwrap();
    let note = |text: &str, day: &str| json!({"action": "note", "text": text, "day": day});
    change(&mut core, note("buy  flowers\n", "Thursday 24 December"));
    change(&mut core, note("door code 4512", "Thursday 24 December"));
    assert_eq!(
        read(),
        "# Quick notes\n\n## Thursday 24 December\n\n- buy flowers\n- door code 4512\n"
    );
    let r = change(&mut core, note("call Sam", "Friday 25 December"));
    let two = read();
    assert!(two.ends_with("- door code 4512\n\n## Friday 25 December\n\n- call Sam\n"));
    // Undone, only that one leaves.
    asked(&mut core, "files_undo", json!({"id": r["undo"]}));
    assert!(!read().contains("Friday"));
    // What was written there by hand stays.
    put(
        dir.path(),
        "Documents/Docs/Quick notes.md",
        "Mine\n\n## Friday 25 December\n\nA paragraph.\n",
    );
    change(&mut core, note("call Sam", "Friday 25 December"));
    assert_eq!(
        read(),
        "Mine\n\n## Friday 25 December\n\nA paragraph.\n\n- call Sam\n"
    );
}

#[test]
fn a_box_is_ticked_where_the_doc_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let doc = "# Move\n\n```\n- [ ] not a box\n```\n- [ ] Boxes\n  1. [x] Truck\n- [y] odd\n";
    put(dir.path(), "Documents/Docs/Move.md", doc);
    let path = "~/Documents/Docs/Move.md";
    let read = || std::fs::read_to_string(dir.path().join("home/Documents/Docs/Move.md")).unwrap();
    let tick = |nth: usize, text: &str, done: bool| json!({"action": "tick", "path": path, "nth": nth, "text": text, "done": done});
    change(&mut core, tick(0, "Boxes", true));
    let r = change(&mut core, tick(1, "Truck", false));
    assert_eq!(
        read(),
        doc.replace("[ ] Boxes", "[x] Boxes")
            .replace("[x] Truck", "[ ] Truck")
    );
    asked(&mut core, "files_undo", json!({"id": r["undo"]}));
    assert!(read().contains("[x] Truck"));
    // The list changed since it was shown: nothing is ticked by mistake.
    let request = json!({"method": "files_change", "params": {"change": tick(0, "Truck", true)}});
    let refused = core.handle_as(
        &crate::identity::Peer::User,
        serde_json::from_value(request).unwrap(),
    );
    assert!(!refused.ok);
}
