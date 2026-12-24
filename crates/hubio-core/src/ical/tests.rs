use super::*;

fn at(text: &str) -> u64 {
    moment(text, None).unwrap().ms() as u64
}

fn file(events: &str) -> Calendar {
    Calendar::read(&format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Work\r\n{events}\r\nEND:VCALENDAR\r\n"
    ))
    .unwrap()
}

/// The times of one event, as UTC, within 2026 and 2027.
fn times(lines: &str) -> Vec<String> {
    file(&format!(
        "BEGIN:VEVENT\nUID:a\nSUMMARY:Thing\n{lines}\nEND:VEVENT"
    ))
    .times(at("20260101T000000Z"), at("20280101T000000Z"))
    .iter()
    .map(|t| {
        DateTime::from_timestamp_millis(t.at_ms as i64)
            .unwrap()
            .format("%Y-%m-%d %H:%M")
            .to_string()
    })
    .collect()
}

#[test]
fn an_event_is_read_with_its_words() {
    let c = file(
        "BEGIN:VEVENT\nUID:1\nDTSTART;TZID=\"Europe/Paris\":20260701T093000\nDTEND;TZID=Europe/Paris:20260701T100000\n\
         SUMMARY:Point\\, equipe\nLOCATION:https://meet.google.com/abc-defg-hij\n\
         DESCRIPTION:<p>Notes &amp\\; idees</p><ul><li>un</li><li>deux</li></ul><a href=\"https://x.example\">ici</a>\\nfin\n  de ligne\n\
         BEGIN:VALARM\nDESCRIPTION:not this\nEND:VALARM\nEND:VEVENT",
    );
    assert_eq!(c.name.as_deref(), Some("Work"));
    let t = &c.times(at("20260701T000000Z"), at("20260702T000000Z"))[0];
    assert_eq!(t.title, "Point, equipe");
    assert_eq!(t.note, "Notes & idees\n\n• un\n• deux\nici\nfin de ligne");
    assert_eq!(t.place, "");
    assert_eq!(
        t.join.as_deref(),
        Some("https://meet.google.com/abc-defg-hij")
    );
    assert_eq!(
        (t.at_ms, t.end_ms),
        (at("20260701T073000Z"), at("20260701T080000Z"))
    );
}

#[test]
fn only_the_link_of_a_call_is_joined() {
    assert_eq!(
        call_in("see https://evil.example/zoom.us and http://zoom.us/j/1"),
        None
    );
    assert_eq!(call_in("https://evilzoom.us/j/1"), None);
    assert_eq!(
        call_in("Join (https://us02web.zoom.us/j/1?pwd=a). Bye").as_deref(),
        Some("https://us02web.zoom.us/j/1?pwd=a")
    );
}

#[test]
fn a_page_is_not_a_calendar() {
    assert!(Calendar::read("<!doctype html><title>é</title>").is_err());
    assert!(Calendar::read("").is_err());
    assert!(Calendar::read("BEGIN:VCALENDAR").is_ok());
}

/// Nine o'clock in Paris stays nine o'clock when the clocks change.
#[test]
fn a_series_keeps_its_hour() {
    assert_eq!(
        times("DTSTART;TZID=Europe/Paris:20260322T090000\nRRULE:FREQ=WEEKLY;COUNT=2"),
        ["2026-03-22 08:00", "2026-03-29 07:00"]
    );
    // The name Outlook gives the same place.
    assert_eq!(
        times("DTSTART;TZID=Romance Standard Time:20260701T090000"),
        ["2026-07-01 07:00"]
    );
}

#[test]
fn series_follow_their_rule() {
    let start = "DTSTART:20260105T090000Z\nRRULE:";
    let of = |rule: &str| times(&format!("{start}{rule}"));
    assert_eq!(
        of("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;UNTIL=20260121T090000Z"),
        [
            "2026-01-05 09:00",
            "2026-01-07 09:00",
            "2026-01-19 09:00",
            "2026-01-21 09:00"
        ]
    );
    assert_eq!(of("FREQ=DAILY;UNTIL=20260107").len(), 3);
    assert_eq!(
        of("FREQ=MONTHLY;BYDAY=-1FR;COUNT=2"),
        ["2026-01-30 09:00", "2026-02-27 09:00"]
    );
    assert_eq!(
        of("FREQ=MONTHLY;BYDAY=2TU;COUNT=2"),
        ["2026-01-13 09:00", "2026-02-10 09:00"]
    );
    // The last working day of the month.
    assert_eq!(
        of("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=2"),
        ["2026-01-30 09:00", "2026-02-27 09:00"]
    );
    assert_eq!(
        of("FREQ=MONTHLY;BYMONTHDAY=31;COUNT=2"),
        ["2026-01-31 09:00", "2026-03-31 09:00"]
    );
    assert_eq!(
        of("FREQ=YEARLY;BYMONTH=11;BYDAY=4TH;COUNT=2"),
        ["2026-11-26 09:00", "2027-11-25 09:00"]
    );
    // Unknown: once, rather than wrong.
    assert_eq!(of("FREQ=HOURLY"), ["2026-01-05 09:00"]);
}

/// A series begun long ago is found where one looks, in no time.
#[test]
fn an_old_series_is_still_there() {
    let t = times("DTSTART;VALUE=DATE:19520229\nRRULE:FREQ=YEARLY");
    assert!(t.is_empty(), "29 February only: {t:?}");
    assert_eq!(
        times("DTSTART:19520310T080000Z\nRRULE:FREQ=YEARLY"),
        ["2026-03-10 08:00", "2027-03-10 08:00"]
    );
    assert_eq!(
        times("DTSTART:19000101T080000Z\nRRULE:FREQ=DAILY").len(),
        730
    );
    assert_eq!(
        times("DTSTART:20200101T080000Z\nRRULE:FREQ=DAILY;COUNT=3").len(),
        0
    );
}

#[test]
fn a_time_of_a_series_is_moved_or_taken_off() {
    let c = file(
        "BEGIN:VEVENT\nUID:s\nSUMMARY:Stand-up\nDTSTART:20260601T080000Z\nDTEND:20260601T081500Z\n\
         RRULE:FREQ=DAILY;COUNT=5\nEXDATE:20260602T080000Z\nEND:VEVENT\n\
         BEGIN:VEVENT\nUID:s\nSUMMARY:Stand-up later\nDTSTART:20260603T150000Z\nRECURRENCE-ID:20260603T080000Z\nEND:VEVENT\n\
         BEGIN:VEVENT\nUID:s\nSTATUS:CANCELLED\nSUMMARY:x\nDTSTART:20260604T080000Z\nRECURRENCE-ID:20260604T080000Z\nEND:VEVENT",
    );
    let t = c.times(at("20260601T000000Z"), at("20260701T000000Z"));
    let seen: Vec<_> = t.iter().map(|t| (t.title.as_str(), t.at_ms)).collect();
    assert_eq!(
        seen,
        [
            ("Stand-up", at("20260601T080000Z")),
            ("Stand-up later", at("20260603T150000Z")),
            ("Stand-up", at("20260605T080000Z")),
        ]
    );
}

#[test]
fn whole_days_last_what_they_say() {
    let c = file(
        "BEGIN:VEVENT\nUID:h\nDTSTART;VALUE=DATE:20260810\nDTEND;VALUE=DATE:20260815\nEND:VEVENT",
    );
    // Begun before what is looked at, and not over.
    let t = &c.times(at("20260812"), at("20260813"))[0];
    assert!(t.all_day);
    assert_eq!((t.at_ms, t.end_ms), (at("20260810"), at("20260815")));
    assert_eq!(t.title, "(No title)");
    assert!(c.times(at("20260815"), at("20260816")).is_empty());
}

/// A file made to keep the core busy does not.
#[test]
fn a_hostile_file_costs_little() {
    let mut events = String::new();
    for i in 0..3_000 {
        events.push_str(&format!("BEGIN:VEVENT\nUID:{i}\nDTSTART:19010101T000000Z\nRRULE:FREQ=DAILY;COUNT=4000000000;BYMONTH=13\nEND:VEVENT\n"));
    }
    let began = std::time::Instant::now();
    assert!(
        file(&events)
            .times(at("20260101"), at("20270101"))
            .is_empty()
    );
    assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
    for bad in [
        "DTSTART:99999999T999999Z",
        "DTSTART:20260101T000000Z\nDURATION:P99999999999999999999D",
        "DTSTART:20260101T000000Z\nDURATION:P999999999999D",
        "DTSTART:20260101T000000Z\nRRULE:FREQ=MONTHLY;BYDAY=é",
        "DTSTART:20260101T000000Z\nRRULE:FREQ=YEARLY;INTERVAL=4294967295",
        "DTSTART;VALUE=DATE:20260101\nDTEND;VALUE=DATE:19990101",
    ] {
        let _ = times(bad);
    }
}

/// Millions of times, lists without end and unfinished tags: read within a
/// moment, and never more than the agenda shows.
#[test]
fn a_file_made_to_be_long_is_cut() {
    let every_day: String = (0..2_000)
        .map(|i| {
            format!(
                "BEGIN:VEVENT\nUID:{i}\nSUMMARY:{}\nDTSTART:19800101T000000Z\n\
                 DTEND:20990101T000000Z\nRRULE:FREQ=DAILY\nEND:VEVENT\n",
                "x".repeat(150)
            )
        })
        .collect();
    let days = vec!["MO,-1TU"; 100_000].join(",");
    let months = vec!["1,2"; 100_000].join(",");
    let lists = format!(
        "BEGIN:VEVENT\nUID:l\nDTSTART:19010101T000000Z\nRRULE:FREQ=YEARLY;BYDAY={days};BYMONTH={months}\nEND:VEVENT\n"
    );
    let tags = format!(
        "BEGIN:VEVENT\nUID:t\nDTSTART:20260601T080000Z\nDESCRIPTION:>{}\nEND:VEVENT\n",
        "<a ".repeat(2_000_000)
    );
    let began = std::time::Instant::now();
    let (from, to) = (at("20260101"), at("20270101"));
    assert_eq!(file(&every_day).times(from, to).len(), MAX_TIMES);
    // The Mondays of two months, and their last Tuesdays.
    assert_eq!(file(&lists).times(from, to).len(), 10);
    assert_eq!(file(&tags).times(from, to).len(), 1);
    assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
}

/// Two events that bear no name are two events.
#[test]
fn events_without_a_name_are_all_there() {
    let c = file(
        "BEGIN:VEVENT\nSUMMARY:A\nDTSTART:20260601T080000Z\nEND:VEVENT\n\
         BEGIN:VEVENT\nSUMMARY:B\nDTSTART:20260601T080000Z\nEND:VEVENT",
    );
    assert_eq!(
        c.times(at("20260601T000000Z"), at("20260602T000000Z"))
            .len(),
        2
    );
}
