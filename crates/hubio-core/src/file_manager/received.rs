//! Files that come from the Web (`file_receive`): the shell has the bytes,
//! the core has the user's folders. They arrive piece by piece in a hidden
//! file of `~/Downloads`, and take their name once whole. What is in that
//! folder counts as coming from outside (`labels.rs`), like the rest there.

use super::*;
use hubio_protocol::protocol::FileReceive;
use std::io::Write as _;
use std::time::{Duration, Instant};

const DOWNLOADS: &str = "~/Downloads";
/// The pictures of the screen the user took: theirs, not from outside.
const SCREENSHOTS: &str = "~/Pictures/Screenshots";
/// The pictures the user put in their docs.
const DOC_PICTURES: &str = "~/Documents/Docs/Pictures";
const PART: &str = ".hubio-receiving-";
/// Several at once, not hundreds: a page could ask for them.
const MAX_AT_ONCE: usize = 12;
const MAX_NAME: usize = 180;
/// Nothing came for this long: whoever was sending is gone.
const IDLE: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Default)]
pub(crate) struct Received {
    next: u64,
    open: BTreeMap<u64, Incoming>,
    /// The leftovers of an earlier run are gone.
    cleaned: bool,
}

type Place = (&'static str, &'static str);

#[derive(Debug)]
struct Incoming {
    name: String,
    from: String,
    /// The folder it is for, and what the audit calls it.
    place: Place,
    part: PathBuf,
    file: cap_std::fs::File,
    /// When the last piece came.
    last: Instant,
}

/// A name a site chose, made safe: one visible segment, without the marks
/// that would show it backwards.
pub(crate) fn clean_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let name: String = last
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
        })
        .collect();
    let name = name.trim().trim_start_matches('.').trim();
    if name.is_empty() {
        return "download".into();
    }
    if name.len() <= MAX_NAME {
        return name.to_owned();
    }
    // The ending says what it is: it stays.
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if ext.len() <= 12 => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    let mut end = MAX_NAME - ext.len();
    while !stem.is_char_boundary(end.min(stem.len())) {
        end -= 1;
    }
    format!("{}{ext}", &stem[..end.min(stem.len())])
}

impl Core {
    pub(crate) fn file_receive(
        &mut self,
        receive: FileReceive,
    ) -> anyhow::Result<crate::core::Step> {
        let answer = match receive {
            FileReceive::Start {
                name,
                from,
                screenshot,
                in_doc,
            } => {
                let place = match (screenshot, in_doc) {
                    (true, _) => (SCREENSHOTS, "screenshot"),
                    (_, true) => (DOC_PICTURES, "doc_picture"),
                    _ => (DOWNLOADS, "download"),
                };
                self.receive_start(&name, from, place)?
            }
            FileReceive::Data { id, data } => {
                let bytes = base64::engine::general_purpose::STANDARD.decode(data)?;
                let incoming = self.incoming(id)?;
                incoming.file.write_all(&bytes)?;
                incoming.last = Instant::now();
                json!({})
            }
            FileReceive::End { id } => return self.receive_end(id),
            FileReceive::Cancel { id } => {
                if let Some(i) = self.file_manager.received.open.remove(&id) {
                    self.user_home()?.remove_file(&i.part)?;
                }
                json!({})
            }
        };
        Ok(crate::core::Step::Reply(Response::ok(answer)))
    }

    fn incoming(&mut self, id: u64) -> anyhow::Result<&mut Incoming> {
        let open = &mut self.file_manager.received.open;
        open.get_mut(&id)
            .ok_or_else(|| anyhow::anyhow!("no such download"))
    }

    fn receive_start(&mut self, name: &str, from: String, place: Place) -> anyhow::Result<Value> {
        let home = self.user_home()?;
        let dir = parse(DOWNLOADS)?;
        home.create_dir_all(dir.relative())?;
        let received = &mut self.file_manager.received;
        if !std::mem::replace(&mut received.cleaned, true) {
            for entry in home.read_dir(dir.relative())?.flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().starts_with(PART) {
                    let _ = home.remove_file(dir.relative().join(name));
                }
            }
        }
        received.open.retain(|_, i| {
            let there = i.last.elapsed() < IDLE;
            if !there {
                let _ = home.remove_file(&i.part);
            }
            there
        });
        anyhow::ensure!(
            received.open.len() < MAX_AT_ONCE,
            "{MAX_AT_ONCE} files are already on their way"
        );
        received.next += 1;
        let id = received.next;
        let part = dir.relative().join(format!("{PART}{id}"));
        let file = home.create(&part)?;
        let name = clean_name(name);
        received.open.insert(
            id,
            Incoming {
                name: name.clone(),
                from,
                place,
                part,
                file,
                last: Instant::now(),
            },
        );
        Ok(json!({"id": id, "name": name}))
    }

    fn receive_end(&mut self, id: u64) -> anyhow::Result<crate::core::Step> {
        let Incoming {
            name,
            from,
            place,
            part,
            file,
            ..
        } = self
            .file_manager
            .received
            .open
            .remove(&id)
            .ok_or_else(|| anyhow::anyhow!("no such download"))?;
        // A large file takes a while to reach the disk: nobody waits for it.
        Ok(crate::core::Step::Work(crate::core::Work::new(move || {
            let whole = file.sync_all();
            drop(file);
            Box::new(move |core| {
                whole
                    .map_err(anyhow::Error::from)
                    .and_then(|()| core.received(&name, &from, place, &part))
                    .map_or_else(Response::err, Response::ok)
            })
        })))
    }

    /// The file is whole: it takes its name.
    fn received(
        &mut self,
        name: &str,
        from: &str,
        (dir, action): Place,
        part: &Path,
    ) -> anyhow::Result<Value> {
        let home = self.user_home()?;
        let dir = parse(dir)?;
        home.create_dir_all(dir.relative())?;
        let path = free_name(&home, &dir, name)?;
        home.rename(part, &home, path.relative())?;
        let path = path.tilde();
        self.audit(
            "user",
            json!({"type": "files_changed", "action": action, "before": [], "after": [path], "from": from}),
        )?;
        Ok(json!({"path": path}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_from_a_site_is_made_safe() {
        for (given, name) in [
            ("report.pdf", "report.pdf"),
            ("../../.ssh/authorized_keys", "authorized_keys"),
            ("..\\..\\run.exe", "run.exe"),
            (".bashrc", "bashrc"),
            ("  a\nb\0.txt ", "ab.txt"),
            // Shown « invoiceexe.pdf », with the mark that turns it round.
            ("invoice\u{202e}fdp.exe", "invoicefdp.exe"),
            ("", "download"),
            ("...", "download"),
        ] {
            assert_eq!(clean_name(given), name, "{given:?}");
        }
        let long = clean_name(&format!("{}.pdf", "é".repeat(300)));
        assert!(long.len() <= MAX_NAME && long.ends_with("é.pdf"), "{long}");
    }
}
