use super::*;

const NOW: u64 = 1_798_100_000_000;

fn at(days: i64) -> u64 {
    (NOW as i64 + days * DAY as i64) as u64
}

fn hub(name: &str) -> Hub {
    serde_json::from_value(json!({
        "id": "h", "name": name, "description": "", "archived": false, "created_ms": 1,
        "updated_ms": 1, "created_by": "user", "members": [], "grants": [], "docs": []
    }))
    .unwrap()
}

fn snapshot(name: &str) -> Snapshot {
    Snapshot {
        now: NOW,
        hub: hub(name),
        days: Vec::new(),
        threads: Vec::new(),
        pages: 0,
        page_ms: 0,
        apps: Vec::new(),
        put_away: Vec::new(),
        ctx: None,
    }
}

fn day(id: &str, title: &str, in_days: i64, event: bool, about: bool) -> Day {
    Day {
        id: id.into(),
        title: title.into(),
        at_ms: at(in_days),
        all_day: true,
        event,
        about,
        private: false,
    }
}

fn doc(name: &str, days_ago: i64, text: &str) -> Read {
    Read {
        member: HubMember {
            kind: MemberKind::Doc,
            target: format!("~/Documents/Docs/{name}.md"),
        },
        modified_ms: at(-days_ago),
        dir: false,
        insight: Arc::new(insight::of_doc(text)),
    }
}

fn ids(tiles: &[Tile]) -> Vec<&str> {
    tiles.iter().map(|t| t.id.as_str()).collect()
}

const LIST: &str = "## 1 month before\n- [ ] Van\n- [x] Boxes\n## 1 week before\n- [ ] Keys\n";
const BUDGET: &str = "| Item | Planned (€) | Paid |\n|---|---|---|\n| Budget total | 1000 | |\n| Van | 800 | 100 |\n| Boxes | 300 | 0 |\n";

#[test]
fn an_empty_hub_shows_nothing_and_nothing_empty_is_shown() {
    let mut s = snapshot("Trip");
    assert!(tiles_of(&s, &[]).is_empty());
    // An empty doc, a thread already read, a list all done.
    s.threads = vec![Thread {
        id: 1,
        status: "done",
        at_ms: at(0),
        unseen: false,
    }];
    let files = [
        doc("Empty", 0, "# Empty\n"),
        doc("Over", 0, "- [x] a\n- [x] b\n"),
    ];
    assert!(
        tiles_of(&s, &files).is_empty(),
        "{:?}",
        ids(&tiles_of(&s, &files))
    );
}

#[test]
fn what_is_late_and_over_comes_first() {
    let mut s = snapshot("Move to Lyon");
    s.days = vec![
        day("e1", "Move to Lyon", 20, true, true),
        day("e2", "Dinner", 3, true, false),
    ];
    let files = [
        doc("List", 1, LIST),
        doc("Budget", 40, BUDGET),
        doc("Notes", 2, "Some words."),
    ];
    let tiles = tiles_of(&s, &files);
    assert_eq!(
        ids(&tiles),
        [
            "steps:~/Documents/Docs/List.md",
            "figures:~/Documents/Docs/Budget.md",
            "next",
            "doc:~/Documents/Docs/Notes.md",
        ]
    );
    // The van was due 30 days before, and 20 are left: late. The keys not.
    assert_eq!(tiles[0].data["late"], 1);
    assert_eq!(tiles[0].data["next"][0]["late"], true);
    assert_eq!(tiles[0].data["next"][1]["late"], false);
    // The day of the hub, not the dinner before it.
    assert_eq!(tiles[2].data["day"]["title"], "Move to Lyon");
    assert_eq!(tiles[2].data["then"][0]["title"], "Dinner");
    let said: Vec<String> = glance(&s, &tiles)
        .iter()
        .map(|g| g["text"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        said,
        ["20 days to go", "1 step late", "100\u{a0}€ over budget"]
    );
}

#[test]
fn an_agenda_title_that_carries_the_name_of_the_hub() {
    assert!(speaks_of("Déménagement Lyon", "Déménagement à Lyon"));
    assert!(speaks_of("Mariage", "Mariage de ma sœur"));
    assert!(!speaks_of("Déménagement Lyon", "Dentist in Lyon"));
    assert!(!speaks_of("TV", "TV"), "too short to be sure");
}

#[test]
fn hubio_composes_and_new_things_still_show() {
    let mut s = snapshot("Move");
    s.days = vec![day("e1", "Move", 60, true, true)];
    let files = [doc("List", 1, LIST), doc("Notes", 2, "Some words.")];
    let tiles = tiles_of(&s, &files);
    let tokens = tokens_of(&s, &tiles, &names_of(&tiles));
    assert_eq!(tokens["days"].0, "60");
    assert_eq!(tokens["steps.left"].1, 2.0);
    let mut board = Board::default();
    board.now.order = vec![("doc:~/Documents/Docs/Notes.md".into(), BlockSize::Wide)];
    board.now.left_out = vec!["next".into()];
    board.now.cards.insert(
        "c1".into(),
        Card {
            by: None,
            name: "Packed".into(),
            size: BlockSize::Small,
            card: json!({"title": "Packed", "value": "{steps.done} of {steps.all}", "progress": "{steps.share}"}),
            about: Vec::new(),
        },
    );
    // The day is close: it can be moved, not left out.
    let mut soon = snapshot("Move");
    soon.days = vec![day("e1", "Move", 12, true, true)];
    let near = tiles_of(&soon, &files);
    let shown = compose(
        near.clone(),
        &board,
        &tokens_of(&soon, &near, &names_of(&near)),
    );
    assert_eq!(ids(&shown)[..2], ["card:c1", "next"]);
    let shown = compose(tiles.clone(), &board, &tokens);
    assert_eq!(
        ids(&shown),
        [
            "card:c1",
            "doc:~/Documents/Docs/Notes.md",
            "steps:~/Documents/Docs/List.md"
        ]
    );
    assert_eq!(shown[0].data["card"]["value"], "1 of 3");
    assert_eq!(shown[1].block.size, BlockSize::Wide);
    // Left out, until it presses.
    s.days[0].at_ms = at(1);
    let near = compose(tiles_of(&s, &files), &board, &tokens);
    assert!(ids(&near).contains(&"next"));
    // Hidden by the user: gone, whatever Hubio says.
    board.hidden = vec!["doc:~/Documents/Docs/Notes.md".into(), "card:c1".into()];
    assert_eq!(
        ids(&compose(tiles, &board, &tokens)),
        ["steps:~/Documents/Docs/List.md"]
    );
    // The list it was made of is gone: so is the card.
    board.hidden.clear();
    assert!(!ids(&compose(Vec::new(), &board, &Tokens::new())).contains(&"card:c1"));
}

#[test]
fn tokens_in_words() {
    let mut t = Tokens::new();
    t.insert("days".into(), ("12".into(), 12.0));
    assert_eq!(fill("{days} days, { days }", &t).unwrap(), "12 days, 12");
    assert_eq!(fill("{nope}", &t).unwrap_err(), "nope");
    assert!(fill("{days", &t).is_err());
    assert_eq!(money(2630.0, "€"), "2\u{a0}630\u{a0}€");
    assert_eq!(money(-1234567.5, "$"), "-$1,234,567.50");
    assert_eq!(money(12.0, ""), "12");
}

#[test]
fn an_arranged_overview_says_what_is_empty() {
    let s = snapshot("Trip");
    let notes = doc("Notes", 0, "Some words.");
    let blocks = [
        block(
            BlockKind::Member,
            Some(notes.member.clone()),
            BlockSize::Large,
        ),
        block(BlockKind::Threads, None, BlockSize::Small),
        block(BlockKind::Web, None, BlockSize::Small),
    ];
    let tiles = tiles_of(&s, &[notes]);
    let own = arranged(&blocks, &tiles, Vec::new());
    assert_eq!(
        own.iter().map(|t| t.score > 0.0).collect::<Vec<_>>(),
        [true, false, false]
    );
}

#[test]
fn what_a_program_keeps_for_itself_is_not_shown() {
    assert!(is_config("~/Projects/app/hubio.toml"));
    assert!(is_config("~/x/package-lock.json"));
    assert!(!is_config("~/Documents/plan.md"));
    assert!(!is_config("~/Documents/Trip"));
}

/// The widgets the guide gives as examples are ones the system takes.
#[test]
fn the_examples_of_the_guide_pass() {
    let guide = include_str!("../../../../components/org.hubio.overview/AGENTS.md");
    let mut t = Tokens::new();
    for (name, said, n) in [
        ("steps.a_week", "3", 3.0),
        ("steps.share", "0.4", 0.4),
        ("days", "20", 20.0),
        ("money.left", "2\u{a0}630\u{a0}€", 2630.0),
        ("money.share", "0.35", 0.35),
        ("answers.first", "Ann Lee", 0.0),
        ("answers.first_why", "No reply", 0.0),
    ] {
        t.insert(name.into(), (said.into(), n));
    }
    let mut seen = 0;
    for example in guide.split("```json\n").skip(1) {
        let text = example.split("```").next().unwrap();
        let (mut card, _) = crate::user_widgets::lenient(&json!(text), 0);
        dress(&mut card, "piano", 0);
        assert_ne!(card["theme"], "auto");
        let filled = fill_card(&card, &t).unwrap();
        assert!(!hero(&card).is_some_and(|t| in_a_tile(&t)), "{text}");
        crate::user_widgets::parse_card(&filled).unwrap_or_else(|e| panic!("{e:#}: {text}"));
        seen += 1;
    }
    assert_eq!(seen, 5);
}

#[test]
fn a_widget_names_people_by_their_token() {
    let mut t = Tokens::new();
    t.insert("answers.first".into(), ("Lucas Bernard".into(), 0.0));
    let mut card =
        json!({"title": "Call Lucas Bernard", "view": {"children": [{"text": "Lucas Bernard"}]}});
    name_by_token(&mut card, &t);
    assert_eq!(card["title"], "Call {answers.first}");
    assert_eq!(card["view"]["children"][0]["text"], "{answers.first}");
    assert_eq!(
        hero(&json!({"value": "{steps.left}"})).as_deref(),
        Some("steps.left")
    );
    assert_eq!(hero(&json!({"value": "{steps.left} of {steps.all}"})), None);
    // They answered, and nobody is left: the widget goes.
    assert!(fill_card(&card, &Tokens::new()).is_err());
    assert_eq!(
        short("Prévenir les organismes (banque, assurances)", 30),
        "Prévenir les organismes…"
    );
}

#[test]
fn what_a_doc_promises() {
    assert_eq!(
        promises(
            "## Notes\nSend a first draft of chapter 1 before 15 January. Compare with 2019.\n- [x] Call by Monday\nBelém on Saturday."
        ),
        ["Send a first draft of chapter 1 before 15 January."]
    );
    assert_eq!(promises("Envoyer le devis avant le 3 février").len(), 1);
}

#[test]
fn what_is_promised_comes_with_the_date() {
    let of = |text: &str| -> Vec<(String, u32, u32, Option<i32>)> {
        insight::of_doc(text)
            .promises
            .iter()
            .map(|p| (p.text.clone(), p.day, p.month, p.year))
            .collect()
    };
    let one = |t: &str, d, m, y| vec![(t.to_owned(), d, m, y)];
    assert_eq!(
        of("Nour wants two languages. Send her two colour ideas before Tuesday 29 December."),
        one("Send her two colour ideas", 29, 12, None)
    );
    assert_eq!(
        of("- [ ] Envoyer le **devis** au traiteur, d'ici le 1er février 2027"),
        one("Envoyer le devis au traiteur", 1, 2, Some(2027))
    );
    assert_eq!(
        of("Pay the deposit by January 15th, 2027!"),
        one("Pay the deposit", 15, 1, Some(2027))
    );
    // Ticked, a title, a day that depends on when it was written, no promise.
    for none in [
        "- [x] Send it before 3 May",
        "## Before 3 May",
        "Call her before Friday",
        "We met on 3 May and talked for 12 hours",
        "By 3 May",
        "Nothing is due before 15 January",
        "The shop is closed until 4 January",
        "Offer valid until 31 December",
        "Billets de train pour le 3 janvier",
        "Ne pas payer la caution avant le 3 janvier",
        "Don't pay the deposit before 3 January",
        "~~Send the plan before 3 May~~",
        "```\nrun the job before 3 May\n```",
    ] {
        assert!(of(none).is_empty(), "{none}");
    }

    for (said, text, d, m) in [
        (
            "Send the contract to Mr. Dupont before 5 January.",
            "Send the contract to Mr. Dupont",
            5,
            1,
        ),
        ("Pay invoice No. 12 by Jan. 5.", "Pay invoice No. 12", 5, 1),
        ("The rent is due by the 5th of January", "The rent", 5, 1),
        (
            "Don't forget to call Ana before Sat 12 June",
            "Don't forget to call Ana",
            12,
            6,
        ),
        (
            "Rendre le dossier pour le mar 5 mai",
            "Rendre le dossier",
            5,
            5,
        ),
        (
            "N'oublie pas le cadeau avant le 5 mars",
            "N'oublie pas le cadeau",
            5,
            3,
        ),
    ] {
        assert_eq!(of(said), one(text, d, m, None), "{said}");
    }

    // The soonest is the day of a hub that has none, and leads the others.
    let said = |n: i64| date(at(n)).format("%-d %B %Y").to_string();
    let text = format!(
        "Send the plan before {}.\nBook the room by {}.",
        said(12),
        said(3)
    );
    let mut s = snapshot("Launch");
    let tiles = tiles_of(&s, &[doc("Call", 0, &text)]);
    let next = tiles.iter().find(|t| t.id == "next").unwrap();
    assert_eq!(next.data["day"]["title"], "Book the room");
    assert_eq!(next.data["promises"][0]["title"], "Send the plan");
    assert_eq!(
        glance(&s, &tiles)[0]["text"],
        "Due in 3 days: Book the room"
    );
    // Not told when the doc comes from outside.
    let told = told_of(&next.data, &|_| true);
    assert_eq!(
        (&told["day"], &told["promises"]),
        (&json!(null), &json!([]))
    );
    // Put away, it is gone.
    s.put_away = vec![next.data["day"]["id"].as_str().unwrap().to_owned()];
    let tiles = tiles_of(&s, &[doc("Call", 0, &text)]);
    let next = tiles.iter().find(|t| t.id == "next").unwrap();
    assert_eq!(next.data["day"]["title"], "Send the plan");
}

/// What nobody said was done is late, and its card goes with it.
#[test]
fn a_promise_passes_and_is_put_away() {
    let on = |n: i64| date(at(n)).format("%-d %B").to_string();
    let text = format!("Send Nour two colour ideas before {}.", on(-2));
    let s = snapshot("Launch");
    let files = [doc("Call", 0, &text)];
    let tiles = tiles_of(&s, &files);
    let next = tiles.iter().find(|t| t.id == "next").unwrap();
    assert_eq!(
        (next.why.as_str(), &next.data["day"]["days"]),
        ("Late", &json!(-2))
    );
    assert_eq!(
        glance(&s, &tiles)[0],
        json!({"text": "“Send Nour two colour ideas” was due 2 days ago", "tone": "bad", "tile": "next"})
    );
    let id = next.data["day"]["id"].as_str().unwrap().to_owned();

    let card = json!({"title": "Nour", "value": "Two colour ideas"});
    assert!(card_about(&card, "Send Nour two colour ideas"));
    assert!(!card_about(&card, "Book the removal van"));
    let mut board = Board::default();
    let about = vec![id.clone()];
    board.now.cards.insert(
        "c1".into(),
        Card {
            by: None,
            name: "Nour".into(),
            size: BlockSize::Small,
            card,
            about,
        },
    );
    let has_card = |s: &Snapshot| {
        compose(tiles_of(s, &files), &board, &Tokens::new())
            .iter()
            .any(|t| t.id == "card:c1")
    };
    assert!(has_card(&s));
    let mut s = s;
    s.put_away = vec![id];
    assert!(!has_card(&s));
}

/// "Before 29 December" written on 10 January was for the December before.
#[test]
fn a_day_without_a_year_is_the_one_near_the_writing() {
    let mut s = snapshot("Launch");
    let day = |y, m, d| noon(NaiveDate::from_ymd_opt(y, m, d).unwrap()).unwrap() as u64;
    let mut file = doc("Call", 0, "Send the plan before 29 December.");
    file.modified_ms = day(2027, 1, 10);
    s.now = day(2027, 11, 20);
    assert!(promised(&s, &[file]).is_empty());
    let mut file = doc("Call", 0, "Send the plan before 29 December.");
    file.modified_ms = day(2027, 10, 10);
    assert_eq!(promised(&s, &[file])[0].0.to_string(), "2027-12-29");
}

mod in_the_core {
    use super::*;
    use crate::audit::AuditLog;
    use crate::identity::Peer;
    use crate::policy::Policy;
    use hubio_protocol::protocol::Request;
    use std::path::Path;

    fn call(core: &mut Core, method: &str, params: Value) -> Value {
        let req: Request =
            serde_json::from_value(json!({"method": method, "params": params})).unwrap();
        let r = core.handle_as(&Peer::User, req);
        assert!(r.ok, "{method}: {:?}", r.error);
        r.result.unwrap()
    }

    /// "Remind me" takes the words and the day from the doc, with what the
    /// doc is; "Undo" takes both back. A hub kept on this machine says
    /// nothing to the Home's pass.
    #[test]
    fn a_promise_goes_into_the_agenda_and_back() {
        let dir = tempfile::tempdir().unwrap();
        let (home, state) = (dir.path().join("home"), dir.path().join("state"));
        std::fs::create_dir_all(home.join("Documents/Docs")).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        let day = date(at(5)).format("%-d %B").to_string();
        std::fs::write(
            home.join("Documents/Docs/Call.md"),
            format!("Send Nour two colour ideas before {day}.\n"),
        )
        .unwrap();
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.set_home(&home).unwrap();
        core.open_state(&state, crate::journal::DEFAULT_RETENTION)
            .unwrap();
        let hub = call(&mut core, "create_hub", json!({"name": "Launch"}))["id"].clone();
        let member = json!({"kind": "doc", "target": "~/Documents/Docs/Call.md"});
        call(
            &mut core,
            "add_to_hub",
            json!({"id": hub, "member": member}),
        );

        let promise = |core: &mut Core| {
            let board = call(core, "hub_board", json!({"id": hub}));
            let tiles = board["tiles"].as_array().unwrap().clone();
            tiles
                .iter()
                .find(|t| t["id"] == "next")
                .and_then(|t| first_promise(&t["data"]).cloned())
        };
        let mark = promise(&mut core).unwrap()["id"].clone();
        let act = |core: &mut Core, action: &str| {
            let params = json!({"id": hub, "action": action, "tile": mark});
            call(core, "hub_board_act", params)
        };
        let made = act(&mut core, "remind")["item"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(act(&mut core, "remind")["item"], made, "only once");
        let item = core.agenda.item(&made).unwrap().clone();
        assert_eq!(item.title, "Send Nour two colour ideas");
        assert_eq!(item.hub.as_deref(), hub.as_str());
        assert!(item.all_day && item.labels.private);
        assert_eq!(date(item.at_ms.unwrap()), date(at(5)));
        // It is said once: by the agenda, not by the doc any more.
        assert!(promise(&mut core).is_none());

        act(&mut core, "show");
        assert!(core.agenda.item(&made).is_none());
        assert_eq!(promise(&mut core).unwrap()["id"], mark);

        call(
            &mut core,
            "set_safety",
            json!({"overrides": {"model.private": "cloud"}}),
        );
        call(&mut core, "hub_glances", Value::Null);
        let id = hub.as_str().unwrap();
        assert!(core.hub_glance_told(id).is_some());
        let (in_days, fact) = core.hub_presses(id, now_ms()).unwrap();
        assert_eq!(in_days, 5);
        assert!(
            fact.starts_with("By ") && fact.ends_with("for “Launch”: Send Nour two colour ideas"),
            "{fact}"
        );
        core.policy
            .exceptions
            .model_sources
            .push(crate::safety::ModelSource {
                scope: format!("hub:{id}"),
                model: crate::safety::Choice::LocalOnly,
            });
        assert!(core.hub_glance_told(id).is_none());
        assert!(core.hub_presses(id, now_ms()).is_none());
    }
}

#[test]
fn a_widget_that_says_nothing_new_or_leaves_its_place_empty() {
    let hub = "Piano Learn Clair de lune by summer";
    let card = |texts: &[&str], more: Value| {
        let mut children: Vec<Value> = texts
            .iter()
            .map(|t| json!({"type": "text", "text": t}))
            .collect();
        children.push(more);
        json!({"title": "Goal", "view": {"type": "stack", "children": children}})
    };
    let art = json!({"type": "art", "name": "moon"});
    let space = json!({"type": "spacer"});
    let little = |c: &Value, size| says_little(c, hub, size).unwrap_or_default();
    let same = card(&["Clair de lune", "by Summer 2027"], art.clone());
    assert!(little(&same, BlockSize::Wide).contains("only repeats"));
    let bars = ["Bars 15 to 26", "left hand alone"];
    let bare = card(&bars, space.clone());
    assert!(little(&bare, BlockSize::Wide).contains("empty"));
    assert_eq!(little(&bare, BlockSize::Small), "");
    assert_eq!(little(&card(&bars, art), BlockSize::Wide), "");
    assert_eq!(little(&card(&["{days}"], space), BlockSize::Small), "");

    assert!(repeats_a_tile("{steps.left} tasks remain for the party"));
    for line in [
        "{answers.waiting} still to answer, first {answers.first}",
        "{steps.a_week} steps a week will do",
        "The caterer asks for a deposit",
    ] {
        assert!(!repeats_a_tile(line), "{line}");
    }
    let promised = ["Rappeler tante Odile".to_owned()];
    assert!(repeats_a_promise(
        "Call tante Odile by January 4th.",
        &promised
    ));
    for line in [
        "The caterer asks for a deposit",
        "Tante Odile wants to know before Monday who brings the cake",
    ] {
        assert!(!repeats_a_promise(line, &promised), "{line}");
    }
}

#[test]
fn a_step_with_its_day_is_there_once() {
    let mut s = snapshot("Baby");
    s.days = vec![day("e1", "Doctor", 11, true, true)];
    let by = date(s.now) + Days::new(5);
    let list = format!(
        "- [ ] Send the certificate before {}\n- [ ] Find a nursery\n- [x] Rest\n\nCall Ann before {}.\n",
        by.format("%-d %B"),
        by.format("%-d %B")
    );
    let tiles = tiles_of(&s, &[doc("List", 1, &list)]);
    let promises = |t: &[Tile]| {
        let next = t.iter().find(|t| t.id == "next").unwrap();
        next.data["promises"].as_array().unwrap().len()
    };
    assert_eq!(promises(&tiles), 2);
    let tokens = Tokens::new();
    assert_eq!(promises(&compose(tiles, &Board::default(), &tokens)), 1);
}

#[test]
fn days_written_by_hand_stay_true() {
    let mut t = Tokens::new();
    t.insert("days".into(), ("22".into(), 22.0));
    assert_eq!(
        live_days("22 days before it: 122 days, 22 days ago", &t),
        "{days} days before it: 122 days, 22 days ago"
    );
    assert_eq!(live_days("Dans 22 jours", &t), "Dans {days} jours");
    let mut card = json!({"view": {"type": "stack", "children": [
        {"type": "text", "text": "22 days", "size": 48}, {"type": "bar", "value": 0.3}]}});
    live_card(&mut card, &t);
    assert_eq!(hero(&card).as_deref(), Some("days"));
    assert!(made_up_level(&card));
    assert!(!made_up_level(
        &json!({"type": "bar", "value": "{steps.share}"})
    ));
}

#[test]
fn an_offer_is_named_in_whole_words() {
    assert!(names_it("call atelier rivet today", "Atelier Rivet"));
    assert!(!names_it("a widget about boxes", "A"));
    assert!(!names_it("martinique in may", "Martin"));
}

#[test]
fn how_a_widget_looks_goes_back_to_its_maker() {
    let run = || ToolRun {
        output: json!({"ok": true}).to_string(),
        labels: Labels::default(),
        undo: None,
    };
    let said = |seen: hubio_tools::board::Seen| -> Value {
        serde_json::from_str(&with_seen(run(), &seen).output).unwrap()
    };
    // Nobody drew it: nothing is claimed.
    assert!(said(Default::default())["next"].is_null());
    let fine = hubio_tools::board::Seen {
        drawn: 1,
        ..Default::default()
    };
    assert!(
        said(fine.clone())["next"]
            .as_str()
            .unwrap()
            .contains("nothing is cut")
    );
    let cut = hubio_tools::board::Seen {
        facts: vec!["“Pace”: the text \"12\" is cut".into()],
        pictured: Some(("Pace".into(), "M".into())),
        ..fine
    };
    let v = said(cut);
    assert!(v["seen"][0].as_str().unwrap().contains("cut"));
    let next = v["next"].as_str().unwrap();
    assert!(
        next.contains("the second") && next.contains("once more"),
        "{next}"
    );
}

#[test]
fn what_is_late_in_a_table_goes_first_with_its_amount() {
    let cells = |rows: &[[&str; 4]]| -> insight::Cells {
        rows.iter()
            .map(|r| {
                r.iter()
                    .map(|c| ((*c).to_owned(), c.parse().ok()))
                    .collect()
            })
            .collect()
    };
    let read = insight::of_table(&cells(&[
        ["Client", "Amount", "Due", "Status"],
        ["Alma Studio", "1800", "30 Nov", "Late"],
        ["Café Nour", "950", "15 Jan", "Sent"],
        ["Tom Berger", "1200", "10 Dec", "Paid"],
        ["Ferryline", "640", "20 Dec", "Late"],
    ]));
    let d = json!(read.states.unwrap());
    assert_eq!(d["states"][0]["name"], "Late");
    assert_eq!(late_names(&d), ["Alma Studio", "Ferryline"]);
    assert_eq!(amount_of(&d, "late"), Some(2440.0));
    assert_eq!(said_of(&d, "Ferryline"), Some("Late"));
    // Sent, not asked: nobody owes an answer.
    assert_eq!(waiting_names(&d), ["Café Nour"]);
    assert!(unanswered(&d).is_empty());

    // Quotes are for Hubio to read: no total, no answer to wait for.
    let quotes = insight::of_table(&cells(&[
        ["Contractor", "Price", "Start", "City"],
        ["Bois et Fils", "8400", "March", "Nantes"],
        ["Atelier Rivet", "7200", "May", "Rezé"],
    ]));
    assert!(quotes.states.is_none() && quotes.figures.is_none());
    let offers = quotes.offers.unwrap();
    assert_eq!(offers.prices[0].name, "Atelier Rivet");
    assert_eq!(offers.prices[0].also, "May");
    let doc = insight::of_doc("# What we want\n\nOak worktop. Budget: 8,500 euros all in.\n");
    assert_eq!(doc.budget, Some((8500.0, "€".to_owned())));
    for none in [
        "Talk about the budget on 12 May.",
        "Budget: €900\n\nBudget for food: €80",
    ] {
        assert_eq!(insight::of_doc(none).budget, None, "{none}");
    }
    let v = offers_data(&offers, doc.budget.as_ref().map(|b| (b, "~/a.md")));
    assert_eq!(v["limit"], 8500.0);
    assert_eq!(v["unit"], "€");
    // Not of this size: a budget for something else.
    assert!(offers_data(&offers, Some((&(300.0, String::new()), "~/a.md")))["limit"].is_null());
    assert!(
        quotes
            .start
            .contains("| Atelier Rivet | 7200 | May | Rezé |")
    );
}
