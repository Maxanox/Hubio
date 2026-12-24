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
            name: "Packed".into(),
            size: BlockSize::Small,
            card: json!({"title": "Packed", "value": "{steps.done} of {steps.all}", "progress": "{steps.share}"}),
        },
    );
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
    ] {
        t.insert(name.into(), (said.into(), n));
    }
    let mut seen = 0;
    for example in guide.split("```json\n").skip(1) {
        let text = example.split("```").next().unwrap();
        let (card, _) = crate::user_widgets::lenient(&json!(text), 0);
        let filled = fill_card(&card, &t).unwrap();
        assert!(!hero(&card).is_some_and(|t| in_a_tile(&t)), "{text}");
        crate::user_widgets::parse_card(&filled).unwrap_or_else(|e| panic!("{e:#}: {text}"));
        seen += 1;
    }
    assert_eq!(seen, 3);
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
    ] {
        assert!(of(none).is_empty(), "{none}");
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
