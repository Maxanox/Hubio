# Connected agents

Let an agent that runs elsewhere, like Claude Code or Claude Desktop, drive
Hubio for you. You ask it in its own app; it searches, reads, writes, makes
hubs, docs or apps in Hubio, with the same tools as Hubio's own agents, the
same approvals, the same audit log and the same undo.

It speaks [MCP](https://modelcontextprotocol.io), so any MCP client works.

## Connect Claude

1. In Hubio, open **Settings › Connected agents**, give a name, choose the
   access and press **Add**. The token is shown once, inside what you have to
   paste.
2. Paste it where your agent wants it:

   - **Claude Code**: the command, in a terminal.
     `claude mcp add --scope user --transport http hubio http://localhost:7411/mcp --header "Authorization: Bearer …"`
   - **Claude Desktop**: Settings › Developer › Edit Config, then quit and
     reopen Claude.
   - **Another agent**: the address and the header.

3. Ask it something: "In Hubio, make a hub for my trip to Lisbon with a doc
   for the packing list."

What it does shows up as a thread. When something needs your approval, the
card is in Hubio as usual, and the agent waits for your answer.

### Hubio in WSL, Claude in Windows

`cargo dev demo` starts the server with the rest. WSL 2 passes `localhost`
from Windows on to Linux, so the Claude Code command is the same on both
sides. Claude Desktop starts its servers itself: Settings gives it a command
that goes through `wsl.exe`, with the name of your distribution. The demo must
be running for either to work.

## What it may do

| Access | What it gets |
|---|---|
| **Read only** | Search, open and read: files, docs, tables, hubs, your agenda and calendars, what the overview of a hub shows, what you asked Hubio and its threads, and the Web pages you have open. It can't go on the Web, and changes nothing. |
| **Full control** | Also write, move, trash, undo, make and arrange hubs, compose their overview, make apps, widgets and agents, add to and change your agenda, run commands in the isolated shell, go on the Web, and offer to fill a Web form with your profile (it gets neither the fields nor the values). |

What is Hubio's own has a setting for each thing, per agent, **off** unless you
turn it on. **Open everything** sets Full control and all of them at once: the
agent can then do all that Hubio can.

| Setting | See | Change (needs Full control) |
|---|---|---|
| **Home** | Your Home, its brief, your threads and hubs | Write the brief, arrange, resize, add and hide blocks. Pinned blocks don't move. |
| **Memory** | What Hubio remembers about you | Add, correct and forget memories |
| **Profile** | Your name, email, address…, except the fields set to "Never" in Settings › Profile | Fill, correct and empty those fields |
| **Threads** | Hubio's agents, and their threads | Start threads, write in them, write to Hubio in one of your hubs, and prepare a routine, which you approve |
| **Timeline** | What you, Hubio and the other agents did, and when | Nobody writes it |
| **Appearance** | How Hubio looks | Theme, colours, font, corners, with Undo in Settings › Appearance |

The Home says which agent wrote the brief, and which one just moved a block,
with Undo. What it did to your memory or profile is undone from its thread.

**Check what it writes about you** is on by default: Hubio doesn't use a memory
that this agent wrote or corrected until you confirm it in Settings › Memory,
and a change to your profile asks you first. Nobody here knows what that
agent had read elsewhere. Turn it off, per agent, and Hubio uses all of it
like what it notes itself; we don't recommend it. Whatever the setting, a work that has read
untrusted content here can't change your profile, and Hubio doesn't recall
what it saves.

With **Full control** it composes the overview of a hub like Hubio does: the
brief, the tiles in order, and up to three widgets of its own, checked by the
same rules and drawn before they are shown ([overview.md](overview.md)). The
page says who wrote the brief, and Undo brings back the one before. When the
hub changes, Hubio writes the brief again and keeps those widgets as long as
what they are made of is there. This works with "Let Hubio compose the
overview of my hubs" turned off: that is about what Hubio does by itself.

Hubio's own agents don't read a brief or a widget written from outside.

**Handing work over.** A thread it starts runs in Hubio, on the model you set
there, within your limits (Settings › Limits), and shows up like any other.
The agent isn't woken when it ends: it calls `wait` with `thread-12`, or
`message-15` for a message to a hub, and gets the result through the same
checks as anything else it reads. You read each message to a hub before it
leaves, unless you choose "Always" for that agent and that hub, or Settings ›
Safety lets such messages through (the Open profile does). While Hubio's
agents work for it, your memory, profile, Home and timeline are out of their
reach, the look too unless you opened it to that agent, and so is what the
agent itself never gets. The exceptions you made for that agent hold for them
as well. So the settings above can't be got around by asking Hubio. What it
asked is later treated like the rest of its words: not trusted. Remove the agent, and what it had started
stops, except a thread you went on with yourself.
A routine it writes, or has Hubio write, runs for it: without your memory, your
profile, your Home or the timeline.

On top of that, everything that governs an agent governs it: the profile and
the cells of Settings › Safety, and exceptions for this agent only. With the
Balanced profile most changes ask first; with Open most don't.

Whatever the settings, a connected agent never gets:

- hidden files and folders (`~/.ssh`, `~/.config`…), nor an agent or an app
  made with a right on them;
- a hub you keep on the local model (Settings › Safety › Model sources), what
  is in it and its threads;
- your settings, including its own access: only you can add, change, turn off
  or remove a connection. Hubio can't change them either, apart from the look.

## What leaves this computer

What a connected agent reads goes to its provider. So before a result leaves,
its labels go through the same cells of Settings › Safety as a call to the
cloud model, read as they are when there is no local model:

- "cloud": the result is sent;
- "local first" or "local only", on private content: one card asks you, for
  the rest of this work;
- "local only" on untrusted content, or "never" on content that is both: the
  result is withheld, and the agent is told so.

The names of your hubs, threads and open pages count as private, and so do
your agenda, the overview of a hub, what you asked Hubio, your Home, its memories, your profile and the timeline. What the isolated shell prints counts as all the work
has read.

Hubio cannot see what the agent read elsewhere, nor what it does with what it
got here. So the title and the summary of its work are untrusted for Hubio's
own agents. The files it writes are not: with Balanced you approve each one,
with Open you don't. Connect agents you trust.

## How it works

```
Claude ── MCP (HTTP on 127.0.0.1:7411, or stdio) ── hubio-mcpd ── hubio.sock ── hubiod
```

- **`hubio-mcpd`** (`crates/hubio-mcp`) only translates. It has no right of
  its own: every request carries the token, and the core checks it every time.
  It listens on the loopback only, and refuses any request that comes from a
  Web page (an `Origin` header) or that names another host.
- **The connection** is an agent component, `connected.<name>`, held in memory
  and in `<state>/connections.json`, with the SHA-256 of its token.
- **Works.** The agent opens one per request with `work_start`, passes its
  number with every tool, and ends with `work_finish`. Up to 8 can be open.
  One that goes quiet is closed after 30 minutes, or 24 hours when it still
  waits for you. A new work starts with the labels of what this agent touched
  in the last hour, but consent to send private content starts over.
- **Approvals.** A call that waits for you holds the request for a while, then
  returns a call id. The agent calls `wait` with it; the action only runs once
  you agreed, and once. If you paused the work or reduced its access in the
  meantime, it doesn't run. A tool that runs for long is found again the same
  way, never started twice.

Code: `crates/hubio-core/src/connections.rs`.

## Not there yet

claude.ai in the browser, the phone app and cloud sessions reach their servers
from the Internet: they cannot see one that listens on this computer only.
That needs a public HTTPS address and a sign-in (OAuth), which is a decision of
its own.
