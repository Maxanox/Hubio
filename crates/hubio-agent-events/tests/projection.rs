//! Un journal réaliste (celui du rangeur de fichiers, plus une pause, un
//! budget épuisé et un message), projeté puis replié.

use hubio_agent_events::{
    Event, EventKind, Projector, RunStatus, SuspendReason, Thread, ToolStatus, project,
    project_after,
};
use hubio_protocol::protocol::TaskEvent;
use serde_json::{Value, json};

fn journal() -> Vec<TaskEvent> {
    let items = [
        (
            "task_created",
            json!({"description": "Range mes téléchargements", "budget": 3, "limits": {"actions": 3}, "agent": "org.hubio.file-sorter"}),
        ),
        ("loop_started", json!({"tools": ["fs_list", "fs_move"]})),
        (
            "tool_called",
            json!({"op": "1.list", "tool": "fs_list", "arguments": "{\"path\":\"~/Downloads\"}", "component": "org.hubio.file-sorter", "capabilities": ["fs:~/Downloads:list"], "capability": "fs:~/Downloads:list", "reason": "voir ce qu'il y a", "request": 1, "state": {"status": "allowed", "request": 1, "reason": "lister est autorisé"}}),
        ),
        ("tool_started", json!({"op": "1.list"})),
        (
            "tool_returned",
            json!({"op": "1.list", "request": 1, "content": "[\"a.pdf\"]", "is_error": false, "truncated": false, "labels": {"private": true}}),
        ),
        (
            "tool_called",
            json!({"op": "1.move.a.pdf", "tool": "fs_move", "arguments": "{\"from\":\"~/Downloads/a.pdf\"}", "component": "org.hubio.file-sorter", "capabilities": ["fs:~/Downloads/a.pdf:move", "fs:~/Documents:write"], "capability": "fs:~/Documents:write", "reason": "ranger a.pdf", "request": 2, "state": {"status": "pending", "request": 2, "reason": "écrire demande l'accord"}}),
        ),
        ("suspended", json!({"reason": "paused"})),
        ("resumed", json!({"reason": "paused"})),
        (
            "request_resolved",
            json!({"request": 2, "decision": "for_task", "state": {"status": "allowed", "request": 2, "reason": "approuvée par l'utilisateur pour toute la tâche"}}),
        ),
        ("tool_started", json!({"op": "1.move.a.pdf"})),
        (
            "tool_returned",
            json!({"op": "1.move.a.pdf", "request": 2, "content": "{\"to\":\"~/Documents/a.pdf\"}", "is_error": false, "truncated": false, "labels": {}, "undo": {"move_back": {"from": "~/Documents/a.pdf", "to": "~/Downloads/a.pdf"}}}),
        ),
        (
            "tool_called",
            json!({"op": "1.move.b.pdf", "tool": "fs_move", "arguments": "{}", "component": "org.hubio.file-sorter", "capabilities": ["fs:~/Documents:write"], "capability": "fs:~/Documents:write", "reason": "ranger b.pdf", "request": 3, "state": {"status": "denied", "request": 3, "reason": "budget épuisé (actions)"}}),
        ),
        ("limit_reached", json!({"dimension": "actions"})),
        ("budget_extended", json!({"extra": {"actions": 2}})),
        (
            "model_called",
            json!({"op": "1.3", "request": "{}", "location": "local", "reserved": {"turns": 1, "tokens": 100}}),
        ),
        (
            "model_returned",
            json!({"op": "1.3", "result": "{\"Ok\":{\"message\":{\"role\":\"assistant\",\"parts\":[{\"type\":\"text\",\"text\":\"Je résume.\"}]},\"stop\":\"end\",\"usage\":{\"input_tokens\":5,\"output_tokens\":2},\"model\":\"m\",\"location\":\"local\"}}", "spent": {"turns": 1, "tokens": 7}}),
        ),
        (
            "message",
            json!({"message_id": "m1", "role": "assistant", "content": "J'ai rangé a.pdf."}),
        ),
        ("something_new", json!({"x": 1})),
        ("task_completed", json!({"summary": "1 fichier rangé"})),
    ];
    items
        .into_iter()
        .enumerate()
        .map(|(i, (kind, body))| TaskEvent {
            seq: 10 + i as u64,
            ts_ms: 1_000 + i as u64,
            task: 7,
            kind: kind.into(),
            op: None,
            body,
        })
        .collect()
}

fn types(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .map(|e| {
            serde_json::to_value(e).unwrap()["type"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

#[test]
fn the_thread_tells_the_story() {
    let events = project(&journal());
    let t = types(&events);
    assert_eq!(&t[..2], ["run_started", "state_snapshot"]);
    assert!(t.contains(&"approval_requested".into()));
    assert!(t.contains(&"action_denied".into()));
    assert!(t.contains(&"text_message_content".into()));
    assert!(t.contains(&"raw".into()));
    assert_eq!(t.last().unwrap(), "run_finished");

    // Les raisons de suspension, dans l'ordre.
    let suspended: Vec<SuspendReason> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::RunSuspended { reason, .. } => Some(reason),
            _ => None,
        })
        .collect();
    assert_eq!(
        suspended,
        [
            SuspendReason::Approval,
            SuspendReason::Paused,
            SuspendReason::Approval,
            SuspendReason::Budget
        ]
    );
    let budget = events.iter().find_map(|e| match e.kind {
        EventKind::RunSuspended {
            reason: SuspendReason::Budget,
            dimension,
        } => dimension,
        _ => None,
    });
    assert!(budget.is_some());
}

#[test]
fn folding_the_thread_gives_the_projector_state() {
    let journal = journal();
    let mut projector = Projector::new();
    let mut thread = Thread::new();
    for source in &journal {
        for event in projector.push(source) {
            thread.apply(&event).unwrap();
        }
        // À chaque pas, le client a le même état que le cœur.
        assert_eq!(thread.view().as_ref(), projector.view());
    }
    let view = thread.view().unwrap();
    assert_eq!(view.status, RunStatus::Done);
    assert_eq!(view.actions_used, 2);
    assert_eq!(view.limits.actions, 5);
    assert!(view.labels.private);
    assert_eq!(thread.last, journal.last().unwrap().seq);

    let moved = &thread.tool_calls["1.move.a.pdf"];
    assert_eq!(moved.status, Some(ToolStatus::Done));
    assert!(moved.undoable);
    assert_eq!(
        thread.tool_calls["1.move.b.pdf"].status,
        Some(ToolStatus::Denied)
    );
    assert_eq!(thread.approvals[&2].approved, Some(true));
    assert_eq!(thread.messages["m1"].text, "J'ai rangé a.pdf.");
    assert_eq!(thread.messages["model:1.3"].text, "Je résume.");
}

#[test]
fn a_client_can_resume_after_any_seq() {
    let journal = journal();
    let all = project(&journal);
    for cut in [0, 12, 15, 20, 26] {
        let mut thread = Thread::new();
        for e in all.iter().filter(|e| e.seq <= cut) {
            thread.apply(e).unwrap();
        }
        for e in project_after(&journal, thread.last.max(cut)) {
            thread.apply(&e).unwrap();
        }
        let mut whole = Thread::new();
        for e in &all {
            whole.apply(e).unwrap();
        }
        assert_eq!(thread, whole, "reprise après {cut}");
    }
}

#[test]
fn cancelling_closes_pending_approvals() {
    let mut journal: Vec<TaskEvent> = journal().into_iter().take(6).collect();
    journal.push(TaskEvent {
        seq: 99,
        ts_ms: 2_000,
        task: 7,
        kind: "task_cancelled".into(),
        op: None,
        body: json!({}),
    });
    let mut thread = Thread::new();
    for e in project(&journal) {
        thread.apply(&e).unwrap();
    }
    assert_eq!(thread.approvals[&2].approved, Some(false));
    assert_eq!(
        thread.tool_calls["1.move.a.pdf"].status,
        Some(ToolStatus::Denied)
    );
    let view = thread.view().unwrap();
    assert_eq!(view.status, RunStatus::Cancelled);
    assert!(view.pending.is_empty());
}

#[test]
fn events_are_flat_json_and_round_trip() {
    for event in project(&journal()) {
        let value = serde_json::to_value(&event).unwrap();
        assert!(value["type"].is_string());
        assert!(value["seq"].is_u64());
        let back: Event = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(back, event, "{value}");
    }
    let start: Value = serde_json::to_value(&project(&journal())[0]).unwrap();
    assert_eq!(start["goal"], "Range mes téléchargements");
    assert_eq!(start["agent"], "org.hubio.file-sorter");
}

/// Écrit le fil du journal d'exemple et l'état final, pour vérifier le
/// client TypeScript (`HUBIO_EVENTS_DUMP=fichier cargo test`).
#[test]
fn dump_for_the_typescript_client() {
    let Ok(path) = std::env::var("HUBIO_EVENTS_DUMP") else {
        return;
    };
    let journal = journal();
    let mut projector = Projector::new();
    let events: Vec<Event> = journal.iter().flat_map(|e| projector.push(e)).collect();
    let dump = json!({"events": events, "view": projector.view()});
    std::fs::write(path, serde_json::to_vec(&dump).unwrap()).unwrap();
}

#[test]
fn a_lifted_label_reaches_the_client() {
    let items = [
        (
            "task_created",
            json!({"description": "Lire", "budget": 3, "agent": "org.hubio.folder-summarizer"}),
        ),
        (
            "tool_returned",
            json!({"op": "1", "request": 1, "content": "{}", "is_error": false, "truncated": false, "labels": {"private": true, "untrusted": true}, "source": "~/Downloads/a.txt"}),
        ),
        (
            "label_removed",
            json!({"remove": {"private": true}, "reason": "rien de sensible"}),
        ),
    ];
    let journal: Vec<TaskEvent> = items
        .into_iter()
        .enumerate()
        .map(|(i, (kind, body))| TaskEvent {
            seq: 1 + i as u64,
            ts_ms: i as u64,
            task: 3,
            kind: kind.into(),
            op: None,
            body,
        })
        .collect();
    let mut projector = Projector::new();
    let mut thread = Thread::new();
    let mut custom = Vec::new();
    for source in &journal {
        for event in projector.push(source) {
            if let EventKind::Custom { name, value } = &event.kind {
                custom.push((name.clone(), value.clone()));
            }
            thread.apply(&event).unwrap();
        }
        assert_eq!(thread.view().as_ref(), projector.view());
    }
    let view = thread.view().unwrap();
    assert!(!view.labels.private);
    assert!(view.labels.untrusted);
    assert_eq!(custom[0].0, "label_removed");
    assert_eq!(custom[0].1["reason"], "rien de sensible");
}

/// Le résumé du contexte (op `<tâche>.<tour>.compact<n>`) donne une ligne
/// `context_compacted`, jamais un message de l'agent : son texte ne doit pas
/// passer pour une réponse dans la conversation d'un hub.
#[test]
fn a_context_summary_is_not_a_message() {
    let reply = "{\"Ok\":{\"message\":{\"role\":\"assistant\",\"parts\":[{\"type\":\"text\",\"text\":\"Notes internes.\"}]},\"stop\":\"end\",\"usage\":{\"input_tokens\":5,\"output_tokens\":2},\"model\":\"m\",\"location\":\"local\"}}";
    let items = [
        (
            "task_created",
            json!({"description": "Range", "budget": 3, "agent": "org.hubio.file-sorter"}),
        ),
        (
            "model_called",
            json!({"op": "7.9.compact0", "request": "{}", "location": "local", "reserved": {"turns": 1, "tokens": 100}}),
        ),
        (
            "model_returned",
            json!({"op": "7.9.compact0", "result": reply, "spent": {"turns": 1, "tokens": 7}}),
        ),
    ];
    let journal: Vec<TaskEvent> = items
        .into_iter()
        .enumerate()
        .map(|(i, (kind, body))| TaskEvent {
            seq: 1 + i as u64,
            ts_ms: i as u64,
            task: 7,
            kind: kind.into(),
            op: None,
            body,
        })
        .collect();
    let events = project(&journal);
    let t = types(&events);
    assert!(!t.contains(&"text_message_content".into()), "{t:?}");
    assert!(events.iter().any(|e| matches!(
        &e.kind,
        EventKind::Custom { name, value } if name == "context_compacted" && value["ok"] == true
    )));
}

/// Un appel refusé d'emblée par le cœur (`tool_rejected` : outil inventé,
/// arguments invalides) devient une étape d'outil en erreur, avec la raison.
#[test]
fn a_rejected_call_is_a_failed_step() {
    let source = TaskEvent {
        seq: 3,
        ts_ms: 1_000,
        task: 7,
        kind: "tool_rejected".into(),
        op: None,
        body: json!({"op": "7.4.1", "tool": "web_search", "arguments": "{\"query\":\"vols\"}", "message": "unknown tool: web_search; available tools: fs_list"}),
    };
    let created = TaskEvent {
        seq: 2,
        ts_ms: 900,
        task: 7,
        kind: "task_created".into(),
        op: None,
        body: json!({"description": "Vols pour Barcelone", "agent": "org.hubio.general-agent"}),
    };
    let mut projector = Projector::new();
    let mut thread = Thread::new();
    for source in [&created, &source] {
        for event in projector.push(source) {
            thread.apply(&event).unwrap();
        }
    }
    let call = &thread.tool_calls["7.4.1"];
    assert_eq!(call.tool, "web_search");
    assert_eq!(call.status, Some(ToolStatus::Error));
    assert!(call.result.as_deref().unwrap().starts_with("unknown tool"));
}
