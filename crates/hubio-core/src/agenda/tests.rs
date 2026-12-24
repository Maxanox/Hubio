use super::*;
use crate::audit::AuditLog;
use crate::identity::Peer;
use crate::journal::DEFAULT_RETENTION;
use crate::policy::Policy;

const HUBIO: &str = crate::components::NATIVE_AGENT;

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
    let request = if params.is_null() {
        json!({"method": method})
    } else {
        json!({"method": method, "params": params})
    };
    let r = core.handle_as(peer, serde_json::from_value(request).unwrap());
    if r.ok {
        Ok(r.result.unwrap_or_default())
    } else {
        Err(r.error.unwrap())
    }
}

fn user(core: &mut Core, method: &str, params: Value) -> Value {
    run(core, &Peer::User, method, params).unwrap()
}

fn ask(core: &mut Core) -> u64 {
    user(
        core,
        "create_task",
        json!({"description": "x", "agent": HUBIO}),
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

fn content(out: &Value) -> Value {
    assert_eq!(out["status"], "done", "{out}");
    let text = out["output"]["content"].as_str().unwrap();
    serde_json::from_str(text).unwrap_or_else(|_| panic!("{out}"))
}

fn at(text: &str) -> u64 {
    read_when(text).unwrap().0
}

fn said(ms: u64) -> String {
    local(ms).format("%Y-%m-%d %H:%M").to_string()
}

#[test]
fn the_next_time_of_a_series() {
    let next = |from: &str, repeat, day, now: &str| said(next_time(at(from), repeat, day, at(now)));
    use Repeat::*;
    let daily = next("2026-12-20 08:00", Daily, None, "2026-12-24 07:59");
    assert_eq!(daily, "2026-12-24 08:00");
    let daily = next("2026-12-20 08:00", Daily, None, "2026-12-24 08:00");
    assert_eq!(daily, "2026-12-25 08:00");
    // Done before its time: the one after it, not the same again.
    let early = next("2026-12-24 08:00", Daily, None, "2026-12-23 20:00");
    assert_eq!(early, "2026-12-25 08:00");
    // Friday, then Monday.
    let work = next("2026-12-25 09:00", Weekdays, None, "2026-12-25 10:00");
    assert_eq!(work, "2026-12-28 09:00");
    let weekly = next("2026-12-22 18:30", Weekly, None, "2026-12-22 19:00");
    assert_eq!(weekly, "2026-12-29 18:30");
    // The 31st comes back after a shorter month.
    let feb = next("2027-01-31 10:00", Monthly, Some(31), "2027-01-31 10:00");
    assert_eq!(feb, "2027-02-28 10:00");
    let march = next(&feb, Monthly, Some(31), &feb);
    assert_eq!(march, "2027-03-31 10:00");
    let year = next("2026-03-01 00:00", Yearly, Some(1), "2028-05-01 12:00");
    assert_eq!(year, "2029-03-01 00:00");
    // After years away, one step only.
    let long = next("2006-01-02 08:00", Daily, None, "2026-12-24 12:00");
    assert_eq!(long, "2026-12-25 08:00");
}

#[test]
fn a_reminder_stays_until_it_is_answered() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let now = now_ms();
    let due = user(
        &mut core,
        "agenda_save",
        json!({"item": {"kind": "todo", "title": "Call  mum\n", "at_ms": now - 1000}}),
    );
    assert_eq!(due["title"], "Call mum");
    let id = due["id"].as_str().unwrap().to_owned();
    let later = json!({"item": {"kind": "event", "title": "Lunch", "at_ms": now + HOUR}});
    user(&mut core, "agenda_save", later);
    let rings = |core: &mut Core| -> Vec<Value> {
        core.pulse_view(None, None)["live"]
            .as_array()
            .unwrap()
            .clone()
    };
    let live = rings(&mut core);
    assert_eq!(live.len(), 1, "{live:?}");
    assert_eq!(live[0]["kind"], "reminder");
    assert_eq!(live[0]["actions"][0]["mark"], "done");
    // Put off: gone, then back.
    user(
        &mut core,
        "agenda_mark",
        json!({"id": id, "mark": "snooze", "minutes": 10}),
    );
    assert!(rings(&mut core).is_empty());
    let item = core.agenda.item(&id).unwrap();
    assert!(item.rings(now_ms() + 11 * MINUTE));
    // Done, then undone.
    let done = user(&mut core, "agenda_mark", json!({"id": id, "mark": "done"}));
    assert!(done["item"]["done_ms"].is_u64());
    user(
        &mut core,
        "agenda_undo",
        json!({"version": done["version"]}),
    );
    assert!(core.agenda.item(&id).unwrap().done_ms.is_none());
    // Kept across a restart.
    drop(core);
    let core = open(dir.path());
    assert_eq!(core.agenda.items.len(), 2);
}

#[test]
fn a_timer_counts_down_then_rings_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let now = now_ms();
    let draft = |at_ms: u64| json!({"item": {"kind": "todo", "title": "Pasta", "at_ms": at_ms, "timer": true}});
    let live = |core: &mut Core| core.pulse_view(None, None)["live"].clone();
    let running = user(&mut core, "agenda_save", draft(now + 8 * MINUTE));
    let shown = live(&mut core);
    assert_eq!(shown[0]["kind"], "timer");
    assert_eq!(shown[0]["ends_at"], now + 8 * MINUTE);
    let mark = |core: &mut Core, item: &Value, mark: Value| {
        let mut args = mark;
        args["id"] = item["id"].clone();
        user(core, "agenda_mark", args)
    };
    mark(&mut core, &running, json!({"mark": "delete"}));
    let rung = user(&mut core, "agenda_save", draft(now - 1000));
    assert_eq!(live(&mut core)[0]["kind"], "reminder");
    // A little more: it counts down again.
    mark(&mut core, &rung, json!({"mark": "snooze", "minutes": 5}));
    let again = live(&mut core);
    assert_eq!(again.as_array().unwrap().len(), 1);
    assert!(again[0]["ends_at"].as_u64().unwrap() > now + 4 * MINUTE);
    mark(&mut core, &rung, json!({"mark": "done"}));
    assert!(core.agenda.items.is_empty());
}

#[test]
fn what_is_heard_when_its_time_comes() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let past = now_ms() - 1_000;
    for (title, timer) in [("Pasta", true), ("Call", false)] {
        let item = json!({"kind": "todo", "title": title, "at_ms": past, "timer": timer});
        user(&mut core, "agenda_save", json!({"item": item}));
    }
    let mut heard = |prefs: Value| {
        user(&mut core, "set_pulse_settings", prefs);
        let live = user(&mut core, "pulse_view", json!({}))["live"].clone();
        let mut heard: Vec<&str> = (live.as_array().unwrap().iter())
            .filter(|e| e["sound"] == true)
            .map(|e| e["icon"].as_str().unwrap())
            .collect();
        heard.sort_unstable();
        heard.join(" ")
    };
    let sound = |s: &str| json!({"prefs": {"sound": s}});
    assert_eq!(heard(sound("all")), "bell timer");
    assert_eq!(heard(json!({"calm": true})), "timer");
    assert_eq!(heard(json!({"calm": false})), "bell timer");
    assert_eq!(heard(sound("timers")), "timer");
    assert_eq!(heard(sound("off")), "");
}

#[test]
fn hubio_starts_a_timer() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let task = ask(&mut core);
    let now = now_ms();
    let args = json!({"kind": "todo", "title": "Tea", "timer_minutes": 0.5});
    tool(&mut core, task, "a", "agenda_add", args);
    let end = core.agenda.items[0].counts_down(now).unwrap();
    assert!((25_000..35_000).contains(&(end - now)), "{}", end - now);
    let both = json!({"kind": "todo", "title": "Tea", "timer_minutes": 5, "when": "2030-01-01"});
    assert!(hubio_tools::agenda::AddArgs::parse(&both).is_err());
}

#[test]
fn a_series_done_goes_to_its_next_time_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let now = now_ms();
    let first = now + HOUR;
    let id = user(
        &mut core,
        "agenda_save",
        json!({"item": {"kind": "todo", "title": "Water the plants", "at_ms": first, "repeat": "weekly"}}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let done = user(&mut core, "agenda_mark", json!({"id": id, "mark": "done"}));
    assert!(done["item"]["done_ms"].is_null());
    assert!(done["item"]["at_ms"].as_u64().unwrap() > first + 6 * 24 * HOUR);
    assert_eq!(core.agenda.items.len(), 2);
    user(
        &mut core,
        "agenda_undo",
        json!({"version": done["version"]}),
    );
    assert_eq!(core.agenda.items.len(), 1);
    assert_eq!(core.agenda.item(&id).unwrap().at_ms, Some(first));
}

#[test]
fn an_unreadable_agenda_is_put_aside() {
    let dir = tempfile::tempdir().unwrap();
    drop(open(dir.path()));
    let path = dir.path().join("state").join(STATE_FILE);
    std::fs::write(&path, "{broken").unwrap();
    let mut core = open(dir.path());
    let item = json!({"item": {"kind": "todo", "title": "New"}});
    user(&mut core, "agenda_save", item);
    let kept = std::fs::read_dir(dir.path().join("state"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("agenda.json"))
        .count();
    assert_eq!(kept, 2);
}

#[test]
fn a_routine_is_a_request_to_hubio() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let now = now_ms();
    let id = user(
        &mut core,
        "agenda_save",
        json!({"item": {"kind": "routine", "title": "Morning brief", "at_ms": now + HOUR,
                        "repeat": "daily", "prompt": "What waits for me?"}}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!core.agenda_tick(now).unwrap());
    let time = now + HOUR + 1;
    assert!(core.agenda_tick(time).unwrap());
    let item = core.agenda.item(&id).unwrap().clone();
    let task = item.last_task.unwrap();
    let t = core.task(task).unwrap();
    assert_eq!(t.description, "What waits for me?");
    assert_eq!(t.routine.as_deref(), Some("Morning brief"));
    assert_eq!(t.agent.as_ref().unwrap().as_str(), HUBIO);
    assert!(t.parent.is_none() && t.purpose.is_none());
    assert!(item.at_ms.unwrap() > time);
    // Once a day; not again while the last one runs, and it says so.
    assert!(!core.agenda_tick(time + MINUTE).unwrap());
    assert!(run(&mut core, &Peer::User, "agenda_run", json!({"id": id})).is_err());
    // Paused, nothing starts; missed by a day, it waits for its next time.
    core.agenda_apply("user", &id, AgendaMark::Pause, None)
        .unwrap();
    let next = item.at_ms.unwrap() + 1;
    assert!(!core.agenda_tick(next).unwrap());
    core.agenda.items[0].paused = false;
    let before = core.next_task;
    assert!(core.agenda_tick(next + 8 * HOUR).unwrap());
    assert_eq!(core.next_task, before);
    // The title is read back from the journal.
    drop(core);
    let core = open(dir.path());
    let t = core.task(task).unwrap();
    assert_eq!(t.routine.as_deref(), Some("Morning brief"));
}

#[test]
fn hubio_adds_changes_and_undoes() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let task = ask(&mut core);
    let tomorrow = local(now_ms() + 24 * HOUR).format("%Y-%m-%d").to_string();
    let added = content(&tool(
        &mut core,
        task,
        "a",
        "agenda_add",
        json!({"kind": "todo", "title": "Call mum", "when": format!("{tomorrow} 17:00")}),
    ));
    let id = added["id"].as_str().unwrap().to_owned();
    assert_eq!(core.agenda.item(&id).unwrap().by, "hubio");
    content(&tool(
        &mut core,
        task,
        "b",
        "agenda_change",
        json!({"id": id, "when": format!("{tomorrow} 18:00"), "repeat": "weekly"}),
    ));
    let list = content(&tool(&mut core, task, "c", "agenda_list", json!({})));
    let when = list["items"][0]["when"].as_str().unwrap();
    assert!(when.starts_with(&format!("{tomorrow} 18:00 (")), "{when}");
    assert!(list["now"].is_string());
    run(
        &mut core,
        &Peer::Agent(HUBIO.parse().unwrap()),
        "complete_task",
        json!({"component": HUBIO, "task": task, "summary": "Done"}),
    )
    .unwrap();
    // The user undoes the whole reply: the change, then the addition.
    let undone = user(&mut core, "undo_task", json!({"task": task}));
    assert_eq!(undone.as_array().unwrap().len(), 2, "{undone}");
    assert!(core.agenda.items.is_empty(), "{:?}", core.agenda.items);
    // A time already gone is refused, with the time it is.
    let task = ask(&mut core);
    let past = tool(
        &mut core,
        task,
        "d",
        "agenda_add",
        json!({"kind": "event", "title": "Lunch", "when": "2020-01-01 12:00"}),
    );
    assert!(past.to_string().contains("past"), "{past}");
}

/// "I'm moving on the 6th: make a hub and put it in my agenda", asked in one
/// go: the model does not know the hub's id yet when it adds the date.
#[test]
fn a_date_goes_in_the_hub_just_made_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let task = ask(&mut core);
    let hub = json!({"name": "Déménagement à Lyon"});
    let made = tool(&mut core, task, "a", "hub_create", hub.clone());
    let request = made["request"].as_u64().unwrap();
    user(
        &mut core,
        "resolve",
        json!({"request": request, "decision": "once"}),
    );
    content(&tool(&mut core, task, "a", "hub_create", hub));
    let mut add = |op: &str, title: &str| {
        let args = json!({"kind": "todo", "title": title});
        let id = content(&tool(&mut core, task, op, "agenda_add", args))["id"].clone();
        let item = core.agenda.item(id.as_str().unwrap()).unwrap();
        item.hub.clone()
    };
    assert_eq!(
        add("b", "Jour du déménagement").as_deref(),
        Some("demenagement-a-lyon")
    );
    // The same call again is the same one.
    assert_eq!(
        add("b", "Jour du déménagement").as_deref(),
        Some("demenagement-a-lyon")
    );
    assert_eq!(add("c", "Buy milk"), None);
    // A routine would run there, with what the hub allows: only if it is said.
    let routine = json!({"kind": "routine", "title": "Jour du déménagement"});
    assert_eq!(core.hub_just_made_for(task, &routine), None);
}

#[test]
fn an_approval_names_what_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let task = ask(&mut core);
    let added = content(&tool(
        &mut core,
        task,
        "a",
        "agenda_add",
        json!({"kind": "event", "title": "Review", "when": "2099-12-24 14:00"}),
    ));
    let id = added["id"].as_str().unwrap();
    let says = |tool: &str, args: Value| {
        core.agenda_question(tool, &args).map(|(parts, rest)| {
            let whole = rest.is_empty();
            let text: String = parts.into_iter().chain(rest).map(|p| p.0).collect();
            (text, whole)
        })
    };
    let moved = says(
        "agenda_change",
        json!({"id": id, "when": "2099-12-24 16:00"}),
    );
    assert_eq!(
        moved,
        Some(("Move Review to Thu 24 Dec 2099, 16:00".into(), true))
    );
    let gone = says("agenda_change", json!({"id": id, "mark": "delete"}));
    assert_eq!(gone, Some(("Take Review off your agenda".into(), true)));
    // The rest is said too, and keeps the full card.
    let renamed = says("agenda_change", json!({"id": id, "title": "Other"}));
    assert_eq!(
        renamed,
        Some(("Change Review in your agenda, renamed Other".into(), false))
    );
    let trip =
        json!({"kind": "event", "title": "Lisbon", "when": "2027-03-12", "end": "2027-03-15"});
    let on = says("agenda_add", trip).unwrap().0;
    assert!(on.starts_with("Add Lisbon on Fri 12 to Mon 15 Mar"), "{on}");
    let noted = json!({"kind": "todo", "title": "Slides", "note": "http://x.example"});
    assert_eq!(
        says("agenda_add", noted),
        Some((
            "Add Slides to your agenda, with the note http://x.example".into(),
            false
        ))
    );
    let all = json!({"id": id, "when": "2099-12-25", "title": "Other", "repeat": "weekly",
                     "hub": "none", "end": "none"});
    assert_eq!(
        says("agenda_change", all).unwrap().0,
        "Move Review to Fri 25 Dec 2099, with no end, every week, renamed Other, out of its hub"
    );
    let routine =
        json!({"kind": "routine", "title": "R", "prompt": "p", "when": "2099-12-24 16:00"});
    assert_eq!(says("agenda_add", routine), None);
}

#[test]
fn an_event_says_what_already_takes_its_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let task = ask(&mut core);
    let day = local(now_ms() + 24 * HOUR).format("%Y-%m-%d").to_string();
    let mut add = |op: &str, title: &str, from: &str, to: Option<&str>| {
        let mut args = json!({"kind": "event", "title": title, "when": format!("{day} {from}")});
        if let Some(to) = to {
            args["end"] = json!(format!("{day} {to}"));
        }
        content(&tool(&mut core, task, op, "agenda_add", args))
    };
    assert!(add("a", "Review", "14:00", Some("15:00"))["same_time"].is_null());
    // One after the other is not at the same time.
    assert!(add("b", "Break", "15:00", Some("15:15"))["same_time"].is_null());
    let taken = add("c", "Deep work", "13:30", None);
    assert_eq!(taken["same_time"].as_array().unwrap().len(), 1, "{taken}");
    assert_eq!(taken["same_time"][0]["title"], "Review");
}

#[test]
fn a_routine_of_hubio_waits_for_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let task = ask(&mut core);
    let out = tool(
        &mut core,
        task,
        "a",
        "agenda_add",
        json!({"kind": "routine", "title": "Brief", "when": "2099-12-24 08:00", "repeat": "daily",
               "prompt": "Tell me what waits for me"}),
    );
    assert_eq!(out["status"], "pending", "{out}");
    assert!(core.agenda.items.is_empty());
    // Each one is read: never approved for all that will come.
    let request = out["request"].clone();
    let always = json!({"request": request, "decision": "always"});
    let e = run(&mut core, &Peer::User, "resolve", always).unwrap_err();
    assert!(e.contains("approved each time"), "{e}");
}

#[test]
fn a_routine_may_be_let_use_the_cloud() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let routine = json!({"kind": "routine", "title": "Brief", "at_ms": now_ms() + HOUR,
                         "repeat": "daily", "prompt": "Read my plan", "cloud": true});
    let saved = user(&mut core, "agenda_save", json!({"item": routine}));
    assert_eq!(saved["cloud"], true);
    let id = saved["id"].as_str().unwrap().to_owned();
    let consent = |core: &mut Core| {
        let t = user(core, "agenda_run", json!({"id": id}))["id"]
            .as_u64()
            .unwrap();
        let task = core.task(t).unwrap();
        let said = (task.cloud_consent, task.cloud_consent_untrusted);
        user(core, "cancel_task", json!({"task": t}));
        said
    };
    // Never for content from outside.
    assert_eq!(consent(&mut core), (Some(true), false));
    // Rewritten by an agent, it is another request: it asks again.
    let by_hubio = Writer {
        own_words: false,
        asked_by: None,
        actor: HUBIO,
        by: "hubio",
        labels: Labels::default(),
    };
    let mut draft: AgendaDraft = serde_json::from_value(routine).unwrap();
    // Moved only: it is still the request the user agreed to.
    draft.at_ms = Some(now_ms() + 2 * HOUR);
    draft.cloud = false;
    core.agenda_write(&by_hubio, Some(&id), draft.clone())
        .unwrap();
    assert_eq!(consent(&mut core), (Some(true), false));
    draft.prompt = Some("Read my letters".into());
    core.agenda_write(&by_hubio, Some(&id), draft).unwrap();
    assert_eq!(consent(&mut core), (None, false));
}

#[test]
fn a_mark_that_makes_no_sense_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let task = ask(&mut core);
    let added = content(&tool(
        &mut core,
        task,
        "a",
        "agenda_add",
        json!({"kind": "todo", "title": "Call mum"}),
    ));
    let id = added["id"].as_str().unwrap().to_owned();
    let out = tool(
        &mut core,
        task,
        "b",
        "agenda_change",
        json!({"id": id, "title": "Call dad", "mark": "pause"}),
    );
    assert!(out.to_string().contains("only a routine"), "{out}");
    assert_eq!(core.agenda.item(&id).unwrap().title, "Call mum");
}

#[test]
fn what_an_untrusted_task_writes_keeps_its_label() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let task = ask(&mut core);
    core.emit(
        task,
        "labels_added",
        json!({"add": {"untrusted": true}, "from": "test"}),
    )
    .unwrap();
    let args = json!({"kind": "todo", "title": "Pay the invoice"});
    let out = tool(&mut core, task, "a", "agenda_add", args);
    assert_eq!(out["status"], "pending", "{out}");
    let request = out["request"].clone();
    user(
        &mut core,
        "resolve",
        json!({"request": request, "decision": "once"}),
    );
    let args = json!({"kind": "todo", "title": "Pay the invoice"});
    content(&tool(&mut core, task, "a", "agenda_add", args));
    assert!(core.agenda.items[0].labels.untrusted);
    // Another task that reads it takes the label; a brief does not show it.
    let other = ask(&mut core);
    content(&tool(&mut core, other, "b", "agenda_list", json!({})));
    assert!(core.task(other).unwrap().labels.untrusted);
    core.agenda.items[0].at_ms = Some(now_ms());
    assert!(
        !core
            .agenda_facts(now_ms(), &[])
            .to_string()
            .contains("invoice")
    );
}

#[test]
fn a_date_already_past_goes_back_to_the_agent_before_any_question() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let task = ask(&mut core);
    let trip = |when: &str, end: &str| json!({"kind": "event", "title": "Trip to Lisbon", "when": when, "end": end});
    // The right day of the wrong year, for whole days as for an hour.
    let past = tool(
        &mut core,
        task,
        "a",
        "agenda_add",
        trip("2020-03-12", "2020-03-15"),
    );
    assert_eq!(past["status"], "invalid", "{past}");
    assert!(
        past.to_string().contains("Did you mean another year"),
        "{past}"
    );
    assert!(core.agenda.items.is_empty());
    let added = tool(
        &mut core,
        task,
        "b",
        "agenda_add",
        trip("2099-03-12", "2099-03-15"),
    );
    let id = content(&added)["id"].clone();
    // The last day is part of it, and comes back as it was given.
    let item = &core.agenda.items[0];
    let last = local(item.end_ms.unwrap() - 1).format("%Y-%m-%d %H:%M");
    assert_eq!(last.to_string(), "2099-03-15 23:59");
    let end = core.agenda_fact(item)["end"].to_string();
    assert!(end.contains("2099-03-15"), "{end}");
    let back = tool(
        &mut core,
        task,
        "c",
        "agenda_change",
        json!({"id": id, "when": "2020-03-12"}),
    );
    assert_eq!(back["status"], "invalid", "{back}");
    // What is still going on is not past, and a birthday comes back.
    let now = tool(
        &mut core,
        task,
        "d",
        "agenda_add",
        trip("2020-03-12", "2099-03-15"),
    );
    assert_eq!(now["status"], "done", "{now}");
    let birthday =
        json!({"kind": "event", "title": "Lea", "when": "1998-01-09", "repeat": "yearly"});
    let birthday = tool(&mut core, task, "e", "agenda_add", birthday);
    assert_eq!(birthday["status"], "done", "{birthday}");
}

#[test]
fn the_greeting_knows_what_is_done_and_how_long_the_agenda_is_free() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(dir.path());
    let now = instant(local(now_ms()).date_naive().and_hms_opt(20, 0, 0).unwrap());
    const DAY: u64 = 24 * 3_600_000;
    let task = ask(&mut core);
    for (op, title) in [("a", "Book the ferry"), ("b", "Interview with Lumen")] {
        let args = json!({"kind": "todo", "title": title, "when": "2099-01-02 10:00"});
        let r = tool(&mut core, task, op, "agenda_add", args);
        assert_ne!(r["status"], "invalid", "{r}");
    }
    core.agenda.items[0].done_ms = Some(now - 3_600_000);
    core.agenda.items[1].at_ms = Some(now + 4 * DAY);
    let facts = core.greeting_facts(now, &[]);
    assert_eq!(facts[0], "finished today: “Book the ferry”");
    let free = "the agenda is empty for 3 whole days, until “Interview with Lumen”";
    assert!(facts[1].starts_with(free), "{facts:?}");
    // Yesterday's is no news.
    core.agenda.items[0].done_ms = Some(now - DAY);
    assert_eq!(core.greeting_facts(now, &[]).len(), 1);
    // Something private comes first: nothing is said of what is ahead.
    core.agenda.items[1].labels.private = true;
    assert!(core.greeting_facts(now, &[]).is_empty());
}
