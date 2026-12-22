//! Writing the state so that a power cut, a full disk or a damaged file
//! neither stops the core from starting nor loses a decision.
//!
//! - A **whole file** ([`write_atomic`]) is written beside, synced, then
//!   renamed: a reader sees the old one or the new one, never a half.
//! - A **log** (one JSON line per event) only grows by whole lines:
//!   [`append_line`] takes a failed line back, and [`repair_tail`] removes,
//!   at the next start, a last line cut short. Without that, the next event
//!   would be glued to the cut line, and both would be unreadable.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// Replaces `path` with `bytes` in one go, durably. Readable by the core's
/// account only.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    // A leftover could have other permissions.
    let _ = std::fs::remove_file(&tmp);
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)?;
    // The new file is in place: a folder that can't be synced is no failure.
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        let _ = File::open(dir).and_then(|d| d.sync_all());
    }
    Ok(())
}

/// Moves an unreadable file aside (`<name>.unreadable`, then
/// `<name>.unreadable.1`…), so that the next write doesn't destroy it.
pub(crate) fn set_aside(path: &Path) -> std::io::Result<PathBuf> {
    let aside = aside_name(path);
    std::fs::rename(path, &aside)?;
    Ok(aside)
}

/// Replaces an unreadable file with `bytes`, keeping a copy of it aside. On
/// failure (disk full) the unreadable file stays in place, so the next start
/// still knows that something was lost.
pub(crate) fn replace_unreadable(path: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let aside = aside_name(path);
    if let Err(e) = std::fs::copy(path, &aside) {
        let _ = std::fs::remove_file(&aside);
        return Err(e);
    }
    write_atomic(path, bytes)?;
    Ok(aside)
}

fn aside_name(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".unreadable");
    let mut aside = PathBuf::from(&name);
    let mut n = 0;
    while aside.exists() {
        n += 1;
        let mut next = name.clone();
        next.push(format!(".{n}"));
        aside = next.into();
    }
    aside
}

/// Appends a whole line (`line` ends with `\n`), or nothing: what a failed
/// write (disk full) left behind is taken back.
pub(crate) fn append_line(file: &mut File, line: &[u8], sync: bool) -> std::io::Result<()> {
    let before = file.metadata()?.len();
    let written = file
        .write_all(line)
        .and_then(|()| if sync { file.sync_data() } else { Ok(()) });
    if written.is_err() {
        let _ = file.set_len(before);
    }
    written
}

/// Makes a log end with a whole line again. A last line without its `\n` is
/// kept if `complete` accepts it (only the `\n` was missing), otherwise it is
/// removed: it was never confirmed to anyone. Returns what was removed.
pub(crate) fn repair_tail(
    path: &Path,
    complete: impl Fn(&[u8]) -> bool,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let len = file.metadata()?.len();
    if len == 0 {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(len - 1))?;
    let mut last = [0u8];
    file.read_exact(&mut last)?;
    if last == *b"\n" {
        return Ok(None);
    }
    let mut all = Vec::new();
    file.seek(SeekFrom::Start(0))?;
    file.read_to_end(&mut all)?;
    let start = all.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    let tail = all.split_off(start);
    if complete(&tail) {
        file.seek(SeekFrom::End(0))?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        return Ok(None);
    }
    file.set_len(start as u64)?;
    file.sync_all()?;
    Ok(Some(tail))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_last_line_goes_and_a_whole_one_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        let json = |b: &[u8]| serde_json::from_slice::<serde_json::Value>(b).is_ok();
        for (before, after, cut) in [
            ("", "", None),
            ("{}\n{}\n", "{}\n{}\n", None),
            ("{}\n{\"a", "{}\n", Some("{\"a")),
            ("{\"a", "", Some("{\"a")),
            ("{}\n{}", "{}\n{}\n", None),
        ] {
            std::fs::write(&path, before).unwrap();
            let got = repair_tail(&path, json).unwrap();
            assert_eq!(got.as_deref(), cut.map(str::as_bytes), "{before:?}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), after, "{before:?}");
        }
    }

    #[test]
    fn a_file_is_replaced_whole_and_an_unreadable_one_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        write_atomic(&path, b"1").unwrap();
        write_atomic(&path, b"2").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"2");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        let first = set_aside(&path).unwrap();
        write_atomic(&path, b"3").unwrap();
        let second = set_aside(&path).unwrap();
        assert_eq!(std::fs::read(first).unwrap(), b"2");
        assert_eq!(std::fs::read(second).unwrap(), b"3");
    }
}
