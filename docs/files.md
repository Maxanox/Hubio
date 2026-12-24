# Files: your folders, inside the OS

Files (`#/files`, or "files" in Super+K) shows the home folder: browse,
preview, rename, move, write, throw away, and ask Hubio about any of it. It
is a page of the OS, not an app: it needs no right to ask for, and Hubio is
one click from every file.

## Who does what

- **The core** (`crates/hubio-core/src/file_manager.rs`) does everything to
  files. Only the user reaches these methods (`files`, `file_preview`,
  `file_data`, `files_recent`, `files_trashed`, `files_change`, `files_undo`); agents keep
  their `fs_*` tools and their approvals.
- **`hubio-documents`** (`crates/hubio-documents`) reads documents: the words
  of PDF, Word (.docx), PowerPoint (.pptx) and LibreOffice files, and, for the
  shell, the pages of a PDF as pictures.
- **The shell** serves `hubio://file/<path>` to the home page only
  (`crates/hubio-shell/src/pictures.rs`): a picture, a smaller one
  (`?thumb=240`), the pages of a PDF (`?pages=1`, `?page=0&width=1200`).
- **The interface**: `ui/src/lib/pages/Files.svelte`, the store
  `ui/src/lib/files.svelte.ts`, pure helpers in `ui/src/lib/files.ts`.

## Recent

The first place on the left lists the hundred files changed last, whoever
changed them and wherever they are, with their folder. It reads the index the
core keeps up to date, then the disk, so a file that is gone never shows. It is
a view, not a folder: nothing can be put in it, and "Show in its folder" goes
to the real place. When a page or an app asks for a file, the chooser starts
there too, with only the files that fit.

## What is promised

- **Everything can be undone** (the last 50 changes, until the core stops):
  the message at the bottom has an Undo, and so does Ctrl+Z. Emptying the
  trash is the only exception, and it asks first.
- **Nothing is lost.** Throwing away goes to Hubio's trash, the one agents
  use, which remembers where each file was. Saving a text that changed
  meanwhile is refused. A document whose words only are shown can't be
  overwritten by them.
- **Hubs follow.** A file moved or renamed stays in its hubs, and keeps its
  untrusted mark (a download stays a download wherever it goes).
- **Some folders stay**: `~`, `~/Documents`, `~/Documents/Docs`,
  `~/Downloads`; nothing changes in `~/.hubio`.
- **A file never becomes a page.** Pictures are sent with their type, a PDF is
  drawn by the shell and only pictures of it reach the interface: no script in
  a file can run where the OS is drawn.

## Documents, for you and for agents

The words of a document are read in three places, by the same code:

- `fs_read` and `os_open` give them to agents (offsets are those of the text).
  A scan has none: the tool says so, and asks the agent to say so;
- Super+K finds a document by what is inside;
- Files shows them for Word, PowerPoint and LibreOffice files.

The readers are written in safe Rust, bounded (48 MB in, 2 MB of text out),
and a broken document gives an error, never a crash. A PDF is drawn by
[hayro](https://github.com/LaurenzV/hayro), chosen over pdf.js because the
interface has every right on the OS: a document from anywhere must not be
handled there.

## Pictures, seen by the models

`fs_read` and `os_open` on a picture (PNG, JPEG, WebP, GIF, BMP) answer
`{"path", "size", "picture"}`: the picture itself goes with the next calls of
the model, next to that result.

- **Only a picture a tool really opened** for this thread is shown, whatever
  the messages say, and only while it is the same file: moved, changed or
  replaced since, it has to be opened again, and its labels are read again.
- It is read when the model is called, off the core's lock, made small
  (1568 px at most, JPEG) in the process that reads documents, and never put in
  the journal. The last four of a conversation are shown; the model is told
  about the others.
- Claude and OpenAI get it inside the result, Gemini and OpenRouter in a message
  after it. A model that can't look at pictures (Mistral, a local model, a
  service Hubio doesn't know) is told so, and must say so.

Print, or Ctrl+Shift+S, takes a picture of the screen
(`crates/hubio-shell/src/captures.rs`, `asks/Capture.svelte`). It is held in
memory for the home page only, until the user copies a part, saves it in
`~/Pictures/Screenshots`, asks Hubio about it, or leaves. What a screen shows may
come from anyone: that folder is `untrusted`. Only what the shell draws is in
it, not a Linux app in front.

## Keys

| Key | Does |
| --- | --- |
| Arrows, Home, End, first letters | Move |
| Enter / Space | Open / look at it |
| Backspace, Alt+↑, Alt+←, Alt+→ | Parent folder, back, forward |
| F2 | Rename |
| Delete | To the trash |
| Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D | Copy, cut, paste, duplicate |
| Ctrl+Shift+N | New folder |
| Ctrl+Z | Undo |
| Ctrl+F, Ctrl+H | Find here, show hidden files |
