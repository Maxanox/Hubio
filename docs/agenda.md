# Agenda: what you have to do, and what Hubio does for you

The agenda (`#/agenda`) holds three kinds of things:

- **to do**: with a time, it reminds you and stays in Pulse until it is done,
  put off or dismissed; without one, it waits in the list;
- **event**: something planned; Pulse says it ten minutes before;
- **routine**: a request to Hubio, sent at its time ("every day at 8:00, tell
  me what is in my agenda"). The answer comes in Hubio's conversation, or its
  hub's, and Pulse says so.

## Adding something

- In Super+K, type it: "call mum tomorrow at 5pm" offers *Add to the agenda*,
  "remind me to…" puts it first. No model is asked: `ui/src/lib/when.ts` reads
  the date, in English and in French.
- "timer 10 min tea" (`ui/src/lib/timer.ts`) is something to do with `timer`:
  Pulse counts down to it, rings, and offers five minutes more. It is not listed
  in the agenda, and leaves nothing once stopped. Typed in the logo's menu, it
  starts from there too.
- What is due makes a sound (`machine_chime` of the shell, by `pw-play`,
  `paplay` or `aplay`): once for a reminder, up to four times for a timer nobody
  stops. Settings › Pulse chooses what is heard; in Calm, only the timers are.
- On the page, or in the Agenda block of Home, in the same field.
- Ask Hubio, which has `agenda_list`, `agenda_add` and `agenda_change`.

## The calendars you already have

*Your calendars*, on the page, takes the iCal address of a calendar (Google,
Apple, Outlook, a club, a school) or an `.ics` file. Its events join the list,
the month, Home and Super+K in its colour, and Pulse says them ten minutes
before. Each calendar can be renamed, coloured, hidden, kept quiet or taken
off (with Undo).

- **Read only.** Hubio never writes there: you change an event where it lives.
- **Every half hour**, through `hubio-webd`, which refuses this machine and
  the local network. The last reading is kept: no network, still an agenda.
- **The address is a secret**: whoever has it reads the calendar. It stays in
  the core's state; the interface shows the site only, agents and the audit
  log nothing.
- **The events are the words of others**: anyone can send an invitation. When
  Hubio looks at your agenda, it first gets their number only; when it reads
  them, its task is marked private and untrusted (Settings › Safety).
- Repeats, moved and cancelled times, time zones (Outlook's names too) are
  understood (`crates/hubio-core/src/ical.rs`). Rules by the hour or by the
  week of the year are not: such an event shows once, at its first time.
- Not here: an account to sign in to (CalDAV), or answering an invitation.

## The rules

- **A routine asks once.** Hubio can add a reminder or an event on its own; a
  routine makes it work by itself later, so it needs your approval, which
  shows when and what. When it runs, it has the rights of any request of
  yours, and the same approvals.
- **Labels stay.** What Hubio wrote after reading something untrusted keeps
  that mark: read again, or sent as a routine, it brings it back.
- **The clock is yours.** Repeats are computed on the local clock: 8:00 stays
  8:00 when clocks change.
- **The machine was off?** A reminder rings when it is back. A routine late by
  more than 6 hours waits for its next time.
- **Every change can be undone**, yours and Hubio's.

The core keeps it all in `<state>/agenda.json`
(`crates/hubio-core/src/agenda.rs`); Pulse rings
(`crates/hubio-core/src/pulse.rs`).

## Quand deux choses tombent en même temps

Un événement que Hubio écrit (ou déplace) à une heure déjà prise est gardé,
mais la réponse de l'outil le dit (`same_time`) : les événements de l'agenda
avec leur titre, ceux des calendriers reliés avec leurs heures seulement (leurs
mots viennent de dehors). Hubio le signale et propose un autre moment.
