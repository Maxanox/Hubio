//! The user's files, for the Files page.
//!
//! Only the user reaches these methods (the agents have the `fs_*` tools and
//! the policy). The core does the work rather than the interface, for three
//! reasons:
//!
//! - every change can be undone ([`Core::files_undo`]), and nothing is lost:
//!   what the user throws away goes to Hubio's trash, the one the agents use,
//!   with the place it came from ([`TRASHED_FILE`]);
//! - what points to a file follows it: the hubs it is in ([`Core::repoint`]);
//! - a file that came from outside stays marked so when it is moved away from
//!   `~/Downloads` ([`LABELS_FILE`]): moving a file is not vouching for it.

use std::collections::{BTreeMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use cap_std::fs::{Dir, MetadataExt};
use hubio_protocol::protocol::{FileChange, Labels, MemberKind, Response};
use hubio_tools::{HomePath, TRASH, ToolError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, now_ms};
use crate::hubs::is_doc_path;

/// Entries of a folder shown at most.
const MAX_ENTRIES: usize = 5_000;
/// Files shown at most among the latest.
const MAX_RECENT: usize = 100;
/// The largest file read whole for a preview (a picture, a PDF).
const MAX_DATA: u64 = 48 * 1024 * 1024;
/// The start of a text shown in a preview.
const TEXT_BYTES: usize = 256 * 1024;
/// The longest text written from the Files page.
const MAX_TEXT: usize = 1024 * 1024;
/// Where quick notes go: a doc like the others.
const QUICK_NOTES: &str = "~/Documents/Docs/Quick notes.md";

/// The quick notes with one more, under the heading of its day.
fn noted(before: &str, text: &str, day: &str) -> String {
    let before = before.trim_end();
    let heading = format!("## {day}");
    let last = before.lines().rev().find(|l| l.starts_with("## "));
    if last.is_some_and(|l| l.trim_end() == heading) {
        // After a paragraph written there by hand, a list starts anew.
        let list = before.lines().last().is_some_and(|l| l.starts_with("- "));
        let gap = if list { "\n" } else { "\n\n" };
        format!("{before}{gap}- {text}\n")
    } else if before.is_empty() {
        format!("# Quick notes\n\n{heading}\n\n- {text}\n")
    } else {
        format!("{before}\n\n{heading}\n\n- {text}\n")
    }
}

/// Where the box of a to-do starts in this line, and what is said after it.
pub(crate) fn box_of(line: &str) -> Option<(usize, &str)> {
    let item = line.trim_start();
    let digits = item.bytes().take_while(u8::is_ascii_digit).count();
    let mark = match item.as_bytes().get(digits)? {
        b'-' | b'*' | b'+' if digits == 0 => 1,
        b'.' | b')' if digits > 0 => digits + 1,
        _ => return None,
    };
    let rest = item[mark..].trim_start();
    let said = ["[ ]", "[x]", "[X]"]
        .iter()
        .find_map(|b| rest.strip_prefix(b))?;
    let boxed = rest.len() < item.len() - mark && said.starts_with([' ', '\t']);
    boxed.then(|| (line.len() - rest.len(), said.trim()))
}

/// The doc with its `nth` box ticked or not; `None` if it is not there, or
/// says something else now.
fn ticked(doc: &str, nth: usize, text: &str, done: bool) -> Option<String> {
    let mut fence: Option<&str> = None;
    let mut seen = 0;
    let mut at = 0;
    for line in doc.split_inclusive('\n') {
        let start = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| start.starts_with(m));
        match (fence, mark) {
            (None, Some(m)) => fence = Some(m),
            (Some(open), Some(m)) if open == m => fence = None,
            (None, None) => {
                if let Some((column, said)) = box_of(line) {
                    if seen == nth {
                        let sign = at + column + 1;
                        return (said == text.trim()).then(|| {
                            let mark = if done { "x" } else { " " };
                            format!("{}{mark}{}", &doc[..sign], &doc[sign + 1..])
                        });
                    }
                    seen += 1;
                }
            }
            _ => {}
        }
        at += line.len();
    }
    None
}

/// A copy is made while the core waits: it stays small.
const MAX_COPY_BYTES: u64 = 512 * 1024 * 1024;
const MAX_COPY_ENTRIES: usize = 2_000;
/// Things changed in one go at most.
const MAX_PATHS: usize = 1_000;
/// Changes the user can still undo.
const MAX_UNDO: usize = 50;

const TRASHED_FILE: &str = "trashed.json";
const LABELS_FILE: &str = "moved-labels.json";

/// Folders Hubio itself relies on: they keep their name and place.
const KEPT: &[&str] = &["~", "~/Documents", "~/Documents/Docs", "~/Downloads"];

/// Where a file of the trash was.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Trashed {
    from: String,
    at_ms: u64,
}

/// How to take one step back.
#[derive(Debug, Clone)]
enum Step {
    /// Put `now` back at `before`.
    Back { now: String, before: String },
    /// Take away what a copy made: to the trash, like the rest.
    Discard { path: String },
    /// Write a text back, if nobody wrote there since (`modified_ms`).
    Text {
        path: String,
        before: Vec<u8>,
        modified_ms: u64,
    },
    /// Remove a new folder, if nothing was put in it.
    Empty { path: String },
}

#[derive(Debug, Default)]
pub struct FileManager {
    dir: Option<PathBuf>,
    /// The name in the trash → where it was.
    trashed: BTreeMap<String, Trashed>,
    undo: VecDeque<(u64, Vec<Step>)>,
    next: u64,
    received: received::Received,
}

fn plain(e: ToolError) -> anyhow::Error {
    anyhow::anyhow!("{e}")
}

fn parse(path: &str) -> anyhow::Result<HomePath> {
    HomePath::parse(path.trim()).map_err(plain)
}

/// `true` if `base` is `path` or one of its parents.
pub(crate) fn covers(base: &str, path: &str) -> bool {
    path == base
        || path
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn modified(m: &cap_std::fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.into_std().duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

/// A name the user typed: one segment, visible, that every tool can handle.
fn check_name(name: &str) -> anyhow::Result<&str> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "give it a name");
    anyhow::ensure!(
        name != "." && name != ".." && !name.contains(['/', '\\', '\0', '\n', '\r']),
        "a name can't contain / or \\"
    );
    anyhow::ensure!(name.len() <= 240, "this name is too long");
    Ok(name)
}

fn exists(home: &Dir, path: &HomePath) -> bool {
    home.symlink_metadata(path.relative()).is_ok()
}

/// `dir/name`, or `dir/name (n).ext` if it is taken.
fn free_name(home: &Dir, dir: &HomePath, name: &str) -> anyhow::Result<HomePath> {
    let is_dir = home
        .metadata(dir.join(name).map_err(plain)?.relative())
        .is_ok_and(|m| m.is_dir());
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !is_dir => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    let mut candidate = dir.join(name).map_err(plain)?;
    let mut n = 1;
    while exists(home, &candidate) {
        candidate = dir.join(&format!("{stem} ({n}){ext}")).map_err(plain)?;
        n += 1;
    }
    Ok(candidate)
}

/// Copies a file or a folder; links are left out (they could lead anywhere).
fn copy_tree(
    home: &Dir,
    from: &Path,
    to: &Path,
    bytes: &mut u64,
    entries: &mut usize,
) -> anyhow::Result<()> {
    *entries += 1;
    anyhow::ensure!(
        *entries <= MAX_COPY_ENTRIES,
        "more than {MAX_COPY_ENTRIES} files to copy: copy smaller parts"
    );
    let meta = home.symlink_metadata(from)?;
    if meta.is_dir() {
        // The first one is already there: its name was taken.
        if *entries > 1 {
            home.create_dir(to)?;
        }
        for entry in home.read_dir(from)? {
            let name = entry?.file_name();
            copy_tree(home, &from.join(&name), &to.join(&name), bytes, entries)?;
        }
    } else if meta.is_file() {
        *bytes += meta.len();
        anyhow::ensure!(
            *bytes <= MAX_COPY_BYTES,
            "more than {} MB to copy: copy smaller parts",
            MAX_COPY_BYTES / 1024 / 1024
        );
        home.copy(from, home, to)?;
    }
    Ok(())
}

/// Writes a text beside, then puts it in place: never a half-written file.
/// Its rights (executable…) stay.
fn write_text(home: &Dir, path: &HomePath, text: &[u8]) -> anyhow::Result<()> {
    // Through a link, to the file itself.
    let target = home
        .canonicalize(path.relative())
        .unwrap_or_else(|_| path.relative().to_owned());
    let mut beside = target.as_os_str().to_owned();
    beside.push(".hubio-new");
    let beside = PathBuf::from(beside);
    home.write(&beside, text)?;
    if let Ok(meta) = home.metadata(&target) {
        home.set_permissions(&beside, meta.permissions())?;
    }
    home.rename(&beside, home, &target)?;
    Ok(())
}

/// Removes for good what is at `path` in the trash.
fn erase(home: &Dir, path: &Path) -> std::io::Result<()> {
    if home.symlink_metadata(path)?.is_dir() {
        home.remove_dir_all(path)
    } else {
        home.remove_file(path)
    }
}

/// What stands for a file in a request to Hubio when its name comes from
/// outside: its opaque id in the catalogue.
fn item_of(path: &str) -> String {
    let kind = if crate::hubs::is_doc_path(path) {
        "doc"
    } else {
        "file"
    };
    crate::catalog::handle_of(&format!("{kind}:{path}"))
}

fn enough(paths: &[String]) -> anyhow::Result<()> {
    anyhow::ensure!(!paths.is_empty(), "nothing to change");
    anyhow::ensure!(
        paths.len() <= MAX_PATHS,
        "{MAX_PATHS} files at a time at most"
    );
    Ok(())
}

impl Core {
    pub(crate) fn load_file_manager(&mut self, dir: &Path) {
        fn read<T: Default + serde::de::DeserializeOwned>(path: PathBuf) -> T {
            match std::fs::read_to_string(&path) {
                Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                    eprintln!("hubiod: {} not readable ({e}): put aside", path.display());
                    let _ = crate::files::set_aside(&path);
                    T::default()
                }),
                Err(_) => T::default(),
            }
        }
        self.file_manager.trashed = read(dir.join(TRASHED_FILE));
        self.labels.set_moved(read(dir.join(LABELS_FILE)));
        self.file_manager.dir = Some(dir.to_owned());
    }

    fn save_trashed(&self) -> anyhow::Result<()> {
        if let Some(dir) = &self.file_manager.dir {
            crate::files::write_atomic(
                &dir.join(TRASHED_FILE),
                &serde_json::to_vec(&self.file_manager.trashed)?,
            )?;
        }
        Ok(())
    }

    pub(crate) fn save_moved_labels(&self) -> anyhow::Result<()> {
        if let Some(dir) = &self.file_manager.dir {
            crate::files::write_atomic(
                &dir.join(LABELS_FILE),
                &serde_json::to_vec(self.labels.moved())?,
            )?;
        }
        Ok(())
    }

    pub(crate) fn user_home(&self) -> anyhow::Result<Dir> {
        let ctx = self
            .broker
            .ctx
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("no data root (hubiod --home)"))?;
        Ok(ctx.home().try_clone()?)
    }

    /// The hubs a file or a folder is in, by its own path.
    fn hubs_with(&self, path: &str) -> Vec<&str> {
        self.hubs
            .hubs
            .values()
            .filter(|h| {
                h.docs.iter().any(|d| d.path == path)
                    || h.members
                        .iter()
                        .any(|m| m.kind == MemberKind::File && m.target == path)
            })
            .map(|h| h.id.as_str())
            .collect()
    }

    /// One file or folder, as the Files page shows it.
    fn file_entry(&self, home: &Dir, path: &HomePath) -> Option<Value> {
        let own = home.symlink_metadata(path.relative()).ok()?;
        let link = own.file_type().is_symlink();
        // A link that leads nowhere, or out of the home folder, is still
        // shown: it is there.
        let meta = if link {
            home.metadata(path.relative()).unwrap_or(own)
        } else {
            own
        };
        let tilde = path.tilde();
        let labels = self.labels.of_path(&tilde);
        let mut v = json!({
            "path": tilde,
            "name": path.file_name().unwrap_or("Home"),
            "dir": meta.is_dir(),
            "size": meta.len(),
            "modified_ms": modified(&meta),
            "id": format!("{:x}-{:x}", meta.dev(), meta.ino()),
        });
        if link {
            v["link"] = json!(true);
        }
        if labels.untrusted {
            v["untrusted"] = json!(true);
            v["item"] = json!(item_of(&tilde));
        }
        let hubs = self.hubs_with(&tilde);
        if !hubs.is_empty() {
            v["hubs"] = json!(hubs);
        }
        Some(v)
    }

    /// A folder and what is in it. `hidden`: with the hidden files.
    pub(crate) fn files_list(&self, dir: &str, hidden: bool) -> anyhow::Result<Value> {
        let dir = parse(dir)?;
        let home = self.user_home()?;
        let meta = home
            .metadata(dir.relative())
            .map_err(|e| anyhow::anyhow!("{}: {e}", dir.tilde()))?;
        anyhow::ensure!(meta.is_dir(), "{} is not a folder", dir.tilde());
        let mut entries = Vec::new();
        let mut more = false;
        for entry in home.read_dir(dir.relative())? {
            let Ok(entry) = entry else { continue };
            // A name that is not text can't be asked for: it isn't shown.
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') && !hidden {
                continue;
            }
            if entries.len() >= MAX_ENTRIES {
                more = true;
                break;
            }
            if let Some(e) = dir
                .join(&name)
                .ok()
                .and_then(|p| self.file_entry(&home, &p))
            {
                entries.push(e);
            }
        }
        let tilde = dir.tilde();
        let mut v = json!({"dir": tilde, "modified_ms": modified(&meta), "entries": entries,
                  "more": more});
        if self.labels.of_path(&tilde).untrusted {
            v["item"] = json!(item_of(&tilde));
        }
        Ok(v)
    }

    /// A file for the preview: what it is, and the start of its text.
    pub(crate) fn file_preview(&self, path: &str) -> anyhow::Result<crate::core::Step> {
        let path = parse(path)?;
        let home = self.user_home()?;
        let ctx = self.broker.ctx.clone();
        let mut v = self
            .file_entry(&home, &path)
            .ok_or_else(|| anyhow::anyhow!("{} is no longer there", path.tilde()))?;
        Ok(crate::core::work(move || {
            if v["dir"] == false && !path.tilde().split('/').any(|s| s.starts_with('.')) {
                let p = crate::hubs::read_preview(&home, &path, TEXT_BYTES)?;
                v["text"] = p["text"].clone();
                v["truncated"] = p["truncated"].clone();
                for key in ["extracted", "note"] {
                    if let Some(x) = p.get(key) {
                        v[key] = x.clone();
                    }
                }
                crate::hubs::add_cells(&mut v, ctx.as_deref(), &path);
            }
            Ok(v)
        }))
    }

    /// A whole file, for a preview the interface draws (picture, PDF).
    pub(crate) fn file_data(&self, path: &str) -> anyhow::Result<crate::core::Step> {
        let path = parse(path)?;
        let home = self.user_home()?;
        let mut opts = cap_std::fs::OpenOptions::new();
        opts.read(true);
        {
            use cap_std::fs::OpenOptionsExt;
            use rustix::fs::OFlags;
            // Never wait on a named pipe.
            opts.custom_flags((OFlags::NONBLOCK | OFlags::NOCTTY).bits() as i32);
        }
        let file = home
            .open_with(path.relative(), &opts)
            .map_err(|e| anyhow::anyhow!("{}: {e}", path.tilde()))?;
        let meta = file.metadata()?;
        anyhow::ensure!(meta.is_file(), "{} is not a file", path.tilde());
        anyhow::ensure!(
            meta.len() <= MAX_DATA,
            "too large to be shown here ({} MB at most)",
            MAX_DATA / 1024 / 1024
        );
        Ok(crate::core::work(move || {
            let mut bytes = Vec::with_capacity(meta.len() as usize);
            file.take(MAX_DATA).read_to_end(&mut bytes)?;
            Ok(json!({"path": path.tilde(), "size": bytes.len(),
                      "data": base64::engine::general_purpose::STANDARD.encode(&bytes)}))
        }))
    }

    /// The files changed last, wherever they are: the index knows them all,
    /// the disk says what is still there.
    pub(crate) fn files_recent(&mut self) -> anyhow::Result<Value> {
        let paths: Vec<String> = self
            .index
            .conn()?
            .prepare("SELECT path FROM doc ORDER BY mtime_ms DESC, path LIMIT ?1")?
            .query_map([MAX_RECENT as i64 * 2], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let home = self.user_home()?;
        let mut entries: Vec<Value> = paths
            .iter()
            .filter_map(|p| self.file_entry(&home, &parse(p).ok()?))
            .filter(|e| e["dir"] != json!(true))
            .take(MAX_RECENT)
            .collect();
        // Written since the last look at the disk.
        entries.sort_by_key(|e| std::cmp::Reverse(e["modified_ms"].as_u64()));
        Ok(json!({"entries": entries}))
    }

    /// What is in the trash, the latest first.
    pub(crate) fn files_trashed(&self) -> anyhow::Result<Value> {
        let home = self.user_home()?;
        let trash = parse(TRASH)?;
        let mut entries = Vec::new();
        if let Ok(dir) = home.read_dir(trash.relative()) {
            for entry in dir.flatten() {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let Some(mut e) = trash
                    .join(&name)
                    .ok()
                    .and_then(|p| self.file_entry(&home, &p))
                else {
                    continue;
                };
                if let Some(t) = self.file_manager.trashed.get(&name) {
                    e["from"] = json!(t.from);
                    e["at_ms"] = json!(t.at_ms);
                    e["name"] = json!(t.from.rsplit('/').next().unwrap_or(&name));
                }
                e["trashed"] = json!(name);
                entries.push(e);
            }
        }
        entries.sort_by_key(|e| std::cmp::Reverse(e["at_ms"].as_u64()));
        Ok(json!({"entries": entries}))
    }

    /// An agent put a file in the trash: the trash says where it was too.
    pub(crate) fn note_trashed(&mut self, now: &str, before: &str) {
        let Some(name) = now
            .strip_prefix(TRASH)
            .and_then(|rest| rest.strip_prefix('/'))
        else {
            return;
        };
        self.file_manager.trashed.insert(
            name.to_owned(),
            Trashed {
                from: before.to_owned(),
                at_ms: now_ms(),
            },
        );
        if let Err(e) = self.save_trashed() {
            eprintln!("hubiod: {TRASHED_FILE} not written: {e:#}");
        }
    }

    /// A path the user may move, rename or throw away.
    fn changeable(home: &Dir, path: &str) -> anyhow::Result<HomePath> {
        let path = parse(path)?;
        let tilde = path.tilde();
        anyhow::ensure!(
            !KEPT.contains(&tilde.as_str()),
            "Hubio needs {tilde}: it keeps its name and its place"
        );
        anyhow::ensure!(
            !covers("~/.hubio", &tilde),
            "{tilde} belongs to Hubio: it can't be changed here"
        );
        anyhow::ensure!(exists(home, &path), "{tilde} is no longer there");
        Ok(path)
    }

    /// A folder the user puts something in.
    fn destination(home: &Dir, dir: &str) -> anyhow::Result<HomePath> {
        let dir = parse(dir)?;
        anyhow::ensure!(
            !covers("~/.hubio", &dir.tilde()),
            "{} belongs to Hubio: nothing can be put there",
            dir.tilde()
        );
        anyhow::ensure!(
            home.metadata(dir.relative()).is_ok_and(|m| m.is_dir()),
            "{} is not a folder",
            dir.tilde()
        );
        Ok(dir)
    }

    /// Moves `from` to `to`, with what points to it. The labels first: a file
    /// from outside is never seen without its mark, even if we stop halfway.
    fn relocate(&mut self, home: &Dir, from: &HomePath, to: &HomePath) -> anyhow::Result<()> {
        let (before, now) = (from.tilde(), to.tilde());
        let kept = self.labels.moved().clone();
        if self.labels.copy(&before, &now) {
            self.save_moved_labels()?;
        }
        if let Err(e) = home.rename(from.relative(), home, to.relative()) {
            // Still there: with its mark, and nothing said of the new place.
            self.labels.set_moved(kept);
            self.save_moved_labels()?;
            anyhow::bail!("{before} not moved: {e}");
        }
        if self.labels.forget(&before) {
            self.save_moved_labels()?;
        }
        if !covers(TRASH, &now) && !covers(TRASH, &before) {
            self.repoint(&before, &now)?;
        }
        Ok(())
    }

    /// The hubs follow a file or a folder that moved.
    fn repoint(&mut self, before: &str, now: &str) -> anyhow::Result<()> {
        let new =
            |path: &str| covers(before, path).then(|| format!("{now}{}", &path[before.len()..]));
        let mut changed = false;
        for hub in self.hubs.hubs.values_mut() {
            let mut left = Vec::new();
            hub.docs.retain_mut(|d| {
                let Some(path) = new(&d.path) else {
                    return true;
                };
                changed = true;
                let stays = is_doc_path(&path);
                d.path = path;
                if !stays {
                    left.push(d.clone());
                }
                stays
            });
            // No longer in the Docs folder: it stays in the hub as a file.
            for d in left {
                hub.members.push(crate::hubs::Member {
                    kind: MemberKind::File,
                    target: d.path,
                    added_ms: d.added_ms,
                    added_by: d.added_by,
                });
            }
            for m in &mut hub.members {
                if m.kind == MemberKind::File
                    && let Some(path) = new(&m.target)
                {
                    m.target = path;
                    changed = true;
                }
            }
            for m in hub
                .blocks
                .iter_mut()
                .flatten()
                .filter_map(|b| b.member.as_mut())
            {
                if matches!(m.kind, MemberKind::File | MemberKind::Doc)
                    && let Some(path) = new(&m.target)
                {
                    if m.kind == MemberKind::Doc && !is_doc_path(&path) {
                        m.kind = MemberKind::File;
                    }
                    m.target = path;
                    changed = true;
                }
            }
        }
        if changed {
            self.save_hubs()?;
        }
        Ok(())
    }

    fn throw_away(&mut self, home: &Dir, path: &HomePath) -> anyhow::Result<Step> {
        let trash = parse(TRASH)?;
        home.create_dir_all(trash.relative())?;
        let name = path.file_name().unwrap_or("file").to_owned();
        let target = free_name(home, &trash, &name)?;
        self.relocate(home, path, &target)?;
        self.note_trashed(&target.tilde(), &path.tilde());
        Ok(Step::Back {
            now: target.tilde(),
            before: path.tilde(),
        })
    }

    /// Puts something of the trash back where it was (in the home folder if
    /// nobody knows), beside what took its place meanwhile.
    fn put_back(&mut self, home: &Dir, name: &str) -> anyhow::Result<(String, Step)> {
        let name = check_name(name)?;
        let current = parse(TRASH)?.join(name).map_err(plain)?;
        anyhow::ensure!(exists(home, &current), "{name} is no longer in the trash");
        let from = self
            .file_manager
            .trashed
            .get(name)
            .map_or_else(|| format!("~/{name}"), |t| t.from.clone());
        let original = parse(&from)?;
        let parent = parse(from.rsplit_once('/').map_or("~", |(dir, _)| dir))?;
        home.create_dir_all(parent.relative())?;
        let target = free_name(home, &parent, original.file_name().unwrap_or(name))?;
        self.relocate(home, &current, &target)?;
        self.file_manager.trashed.remove(name);
        self.save_trashed()?;
        Ok((
            target.tilde(),
            Step::Back {
                now: target.tilde(),
                before: current.tilde(),
            },
        ))
    }

    /// The user changes their files. The answer gives the `paths` as they are
    /// now, and `undo`, what [`Core::files_undo`] takes. When something fails
    /// halfway, what was done stays, can be undone, and `error` says the rest.
    pub(crate) fn files_change(&mut self, change: FileChange) -> anyhow::Result<crate::core::Step> {
        if let FileChange::Copy { paths, to } = &change {
            return self.files_copy(paths, to);
        }
        let changed = self.files_change_now(change)?;
        Ok(crate::core::Step::Reply(Response::ok(changed)))
    }

    /// Copies are made without the lock: they may be large. Where they go and
    /// their labels are settled first.
    fn files_copy(&mut self, paths: &[String], to: &str) -> anyhow::Result<crate::core::Step> {
        let home = self.user_home()?;
        enough(paths)?;
        let to = Self::destination(&home, to)?;
        let paths: Vec<HomePath> = paths.iter().map(|p| parse(p)).collect::<Result<_, _>>()?;
        for path in &paths {
            let tilde = path.tilde();
            anyhow::ensure!(
                !covers(&tilde, &to.tilde()) || !home.metadata(path.relative())?.is_dir(),
                "{tilde} can't be copied inside itself"
            );
            anyhow::ensure!(exists(&home, path), "{tilde} is no longer there");
        }
        let mut copies: Vec<(HomePath, HomePath)> = Vec::new();
        for path in paths {
            let tilde = path.tilde();
            // The name is taken at once: no other change gets the same.
            let target = free_name(&home, &to, path.file_name().unwrap_or("file"))?;
            if home.symlink_metadata(path.relative())?.is_dir() {
                home.create_dir(target.relative())?;
            } else {
                home.write(target.relative(), b"")?;
            }
            if self.labels.copy(&tilde, &target.tilde()) {
                self.save_moved_labels()?;
            }
            copies.push((path, target));
        }
        Ok(crate::core::Step::Work(crate::core::Work::new(move || {
            let (mut bytes, mut entries) = (0, 0);
            let done = copies.iter().try_for_each(|(from, to)| {
                let (from, to) = (from.relative(), to.relative());
                copy_tree(&home, from, to, &mut bytes, &mut entries)
            });
            Box::new(move |core| {
                let now: Vec<String> = copies.iter().map(|(_, to)| to.tilde()).collect();
                let steps = now
                    .iter()
                    .map(|path| Step::Discard { path: path.clone() })
                    .collect();
                core.files_changed("copy", &[], &now, steps, done)
                    .map_or_else(Response::err, Response::ok)
            })
        })))
    }

    fn files_change_now(&mut self, change: FileChange) -> anyhow::Result<Value> {
        let home = self.user_home()?;
        let mut steps = Vec::new();
        let mut now = Vec::new();
        let mut before: Vec<String> = Vec::new();
        let action = change.action();
        let done = (|| -> anyhow::Result<()> {
            match change {
                FileChange::Rename { path, name } => {
                    let path = Self::changeable(&home, &path)?;
                    let name = check_name(&name)?;
                    if path.file_name() == Some(name) {
                        now.push(path.tilde());
                        return Ok(());
                    }
                    let tilde = path.tilde();
                    let parent = parse(tilde.rsplit_once('/').map_or("~", |(dir, _)| dir))?;
                    let target = parent.join(name).map_err(plain)?;
                    anyhow::ensure!(!exists(&home, &target), "“{name}” is already taken here");
                    self.relocate(&home, &path, &target)?;
                    before.push(tilde.clone());
                    now.push(target.tilde());
                    steps.push(Step::Back {
                        now: target.tilde(),
                        before: tilde,
                    });
                }
                FileChange::Move { paths, to } => {
                    enough(&paths)?;
                    let to = Self::destination(&home, &to)?;
                    for path in paths {
                        let path = Self::changeable(&home, &path)?;
                        let tilde = path.tilde();
                        anyhow::ensure!(
                            !covers(&tilde, &to.tilde()),
                            "{tilde} can't go inside itself"
                        );
                        let name = path.file_name().unwrap_or("file");
                        if to.join(name).map_err(plain)?.tilde() == tilde {
                            now.push(tilde);
                            continue;
                        }
                        let target = free_name(&home, &to, name)?;
                        self.relocate(&home, &path, &target)?;
                        before.push(tilde.clone());
                        now.push(target.tilde());
                        steps.push(Step::Back {
                            now: target.tilde(),
                            before: tilde,
                        });
                    }
                }
                FileChange::Copy { .. } => unreachable!("see `files_copy`"),
                FileChange::NewFolder { dir, name } => {
                    let dir = Self::destination(&home, &dir)?;
                    let target = free_name(&home, &dir, check_name(&name)?)?;
                    home.create_dir(target.relative())?;
                    now.push(target.tilde());
                    steps.push(Step::Empty {
                        path: target.tilde(),
                    });
                }
                FileChange::Write {
                    path,
                    text,
                    modified_ms,
                } => {
                    anyhow::ensure!(text.len() <= MAX_TEXT, "this text is too long");
                    anyhow::ensure!(
                        hubio_documents::kind(&path).is_none(),
                        "only the text of this document can be read here: writing it would break it"
                    );
                    let path = parse(&path)?;
                    let tilde = path.tilde();
                    anyhow::ensure!(
                        !covers("~/.hubio", &tilde),
                        "{tilde} belongs to Hubio: it can't be changed here"
                    );
                    if modified_ms == 0 {
                        let parent = parse(tilde.rsplit_once('/').map_or("~", |(dir, _)| dir))?;
                        let name = check_name(path.file_name().unwrap_or_default())?;
                        let target = free_name(&home, &parent, name)?;
                        write_text(&home, &target, text.as_bytes())?;
                        now.push(target.tilde());
                        steps.push(Step::Discard {
                            path: target.tilde(),
                        });
                    } else {
                        let meta = home
                            .metadata(path.relative())
                            .map_err(|_| anyhow::anyhow!("{tilde} is no longer there"))?;
                        anyhow::ensure!(
                            meta.is_file() && meta.len() as usize <= MAX_TEXT,
                            "{tilde} can't be written here"
                        );
                        anyhow::ensure!(
                            modified(&meta) == modified_ms,
                            "{tilde} changed meanwhile: open it again to see what is in it"
                        );
                        let old = home.read(path.relative())?;
                        write_text(&home, &path, text.as_bytes())?;
                        let modified_ms = modified(&home.metadata(path.relative())?);
                        now.push(tilde.clone());
                        steps.push(Step::Text {
                            path: tilde,
                            before: old,
                            modified_ms,
                        });
                    }
                }
                FileChange::Note { text, day } => {
                    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let day = day.split_whitespace().collect::<Vec<_>>().join(" ");
                    anyhow::ensure!(!text.is_empty() && !day.is_empty(), "nothing to note");
                    anyhow::ensure!(
                        text.len() <= 4000 && day.len() <= 100,
                        "this is too long for a quick note"
                    );
                    let path = parse(QUICK_NOTES)?;
                    let dir = parse(QUICK_NOTES.rsplit_once('/').map_or("~", |(dir, _)| dir))?;
                    if !exists(&home, &path) {
                        home.create_dir_all(dir.relative())?;
                        write_text(&home, &path, noted("", &text, &day).as_bytes())?;
                        steps.push(Step::Discard { path: path.tilde() });
                    } else {
                        let old = home.read(path.relative())?;
                        let before = std::str::from_utf8(&old)
                            .ok()
                            .filter(|t| t.len() + text.len() < MAX_TEXT)
                            .ok_or_else(|| {
                                anyhow::anyhow!("{QUICK_NOTES} can't be written here")
                            })?;
                        write_text(&home, &path, noted(before, &text, &day).as_bytes())?;
                        let modified_ms = modified(&home.metadata(path.relative())?);
                        steps.push(Step::Text {
                            path: path.tilde(),
                            before: old,
                            modified_ms,
                        });
                    }
                    now.push(path.tilde());
                }
                FileChange::Tick {
                    path,
                    nth,
                    text,
                    done,
                } => {
                    let path = Self::changeable(&home, &path)?;
                    let tilde = path.tilde();
                    anyhow::ensure!(
                        [".md", ".markdown"].iter().any(|e| tilde.ends_with(e)),
                        "{tilde} is not a doc"
                    );
                    let meta = home.metadata(path.relative())?;
                    anyhow::ensure!(
                        meta.is_file() && meta.len() as usize <= MAX_TEXT,
                        "{tilde} can't be written here"
                    );
                    let old = home.read(path.relative())?;
                    let next = std::str::from_utf8(&old)
                        .ok()
                        .and_then(|doc| ticked(doc, nth, &text, done))
                        .ok_or_else(|| anyhow::anyhow!("{tilde} changed meanwhile"))?;
                    write_text(&home, &path, next.as_bytes())?;
                    let modified_ms = modified(&home.metadata(path.relative())?);
                    now.push(tilde.clone());
                    steps.push(Step::Text {
                        path: tilde,
                        before: old,
                        modified_ms,
                    });
                }
                FileChange::Trash { paths } => {
                    enough(&paths)?;
                    for path in paths {
                        let path = Self::changeable(&home, &path)?;
                        before.push(path.tilde());
                        steps.push(self.throw_away(&home, &path)?);
                    }
                }
                FileChange::Restore { names } => {
                    enough(&names)?;
                    for name in names {
                        let (path, step) = self.put_back(&home, &name)?;
                        now.push(path);
                        steps.push(step);
                    }
                }
                FileChange::Erase { names } => {
                    let trash = parse(TRASH)?;
                    for name in names {
                        let path = trash.join(check_name(&name)?).map_err(plain)?;
                        erase(&home, path.relative())?;
                        before.push(name.clone());
                        self.file_manager.trashed.remove(name.trim());
                    }
                    self.save_trashed()?;
                }
            }
            Ok(())
        })();
        if steps.is_empty() && before.is_empty() {
            done?;
            return Ok(json!({"paths": now}));
        }
        self.files_changed(action, &before, &now, steps, done)
    }

    /// Says what was done, and keeps how to take it back.
    fn files_changed(
        &mut self,
        action: &str,
        before: &[String],
        now: &[String],
        steps: Vec<Step>,
        done: anyhow::Result<()>,
    ) -> anyhow::Result<Value> {
        self.audit(
            "user",
            json!({"type": "files_changed", "action": action, "before": before, "after": now}),
        )?;
        let mut out = json!({"paths": now, "count": steps.len().max(before.len())});
        if !steps.is_empty() {
            out["undo"] = json!(self.keep_undo(steps));
        }
        if let Err(e) = done {
            out["error"] = json!(format!("{e:#}"));
        }
        Ok(out)
    }

    fn keep_undo(&mut self, steps: Vec<Step>) -> u64 {
        let m = &mut self.file_manager;
        m.next += 1;
        m.undo.push_back((m.next, steps));
        if m.undo.len() > MAX_UNDO {
            m.undo.pop_front();
        }
        m.next
    }

    /// Takes back a change the user made. Nothing is overwritten: something
    /// new at the old place makes it fail, with what could not be done.
    pub(crate) fn files_undo(&mut self, id: u64) -> anyhow::Result<Value> {
        let at = self
            .file_manager
            .undo
            .iter()
            .position(|(n, _)| *n == id)
            .ok_or_else(|| anyhow::anyhow!("this change can no longer be undone"))?;
        let (_, steps) = self.file_manager.undo.remove(at).expect("found above");
        let home = self.user_home()?;
        let mut paths = Vec::new();
        let mut failed = Vec::new();
        for step in steps.into_iter().rev() {
            if let Err(e) = self.step_back(&home, &step, &mut paths) {
                failed.push(format!("{e:#}"));
            }
        }
        self.audit(
            "user",
            json!({"type": "files_changed", "action": "undo", "before": [], "after": paths}),
        )?;
        anyhow::ensure!(failed.is_empty(), "{}", failed.join("; "));
        Ok(json!({"paths": paths}))
    }

    fn step_back(
        &mut self,
        home: &Dir,
        step: &Step,
        paths: &mut Vec<String>,
    ) -> anyhow::Result<()> {
        match step {
            Step::Back { now, before } => {
                let (from, to) = (parse(now)?, parse(before)?);
                anyhow::ensure!(exists(home, &from), "{now} is no longer there");
                anyhow::ensure!(
                    !exists(home, &to),
                    "something new is at {before}: nothing was replaced"
                );
                if let Some((dir, _)) = before.rsplit_once('/') {
                    home.create_dir_all(parse(dir)?.relative())?;
                }
                self.relocate(home, &from, &to)?;
                if covers(TRASH, now) {
                    let name = now.rsplit('/').next().unwrap_or_default();
                    self.file_manager.trashed.remove(name);
                    self.save_trashed()?;
                } else if covers(TRASH, before) {
                    self.note_trashed(before, now);
                }
                paths.push(before.clone());
            }
            Step::Discard { path } => {
                let p = parse(path)?;
                if exists(home, &p) {
                    self.throw_away(home, &p)?;
                }
            }
            Step::Text {
                path,
                before,
                modified_ms,
            } => {
                let p = parse(path)?;
                anyhow::ensure!(
                    home.metadata(p.relative())
                        .is_ok_and(|m| modified(&m) == *modified_ms),
                    "{path} changed since: it stays as it is"
                );
                write_text(home, &p, before)?;
                paths.push(path.clone());
            }
            Step::Empty { path } => {
                home.remove_dir(parse(path)?.relative()).map_err(|_| {
                    anyhow::anyhow!("{path} is no longer empty: it stays where it is")
                })?;
            }
        }
        Ok(())
    }
}

/// The labels of files the user moved, by path (a folder: all it holds).
pub(crate) type MovedLabels = BTreeMap<String, Labels>;

mod received;
#[cfg(test)]
mod tests;
