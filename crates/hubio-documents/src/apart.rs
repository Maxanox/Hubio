//! Documents are read in a process of their own.
//!
//! A small file can unfold into gigabytes, or keep a reader busy for ever:
//! the reader dies then, not the core nor the shell. The process is this same
//! program, started again with one argument and nothing of its environment;
//! its memory and its time are limited before it gets the first byte.
//!
//! A program that calls [`work_if_asked`] first thing gets this; one that
//! doesn't (a test) reads in its own process.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{anyhow, bail};
use rustix::process::{Pid, Resource, Rlimit, prlimit};

use crate::Kind;

const ARGUMENT: &str = "--hubio-read-a-document";
/// Address space, the program itself included.
const MAX_MEMORY: u64 = 2 * 1024 * 1024 * 1024;
const MAX_SECONDS: u64 = 20;
/// The most a reader gives back (a drawn page).
const MAX_ANSWER: u64 = 64 * 1024 * 1024;

static APART: AtomicBool = AtomicBool::new(false);

/// What is asked of the reader.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Job {
    Text(Kind, usize),
    Pages,
    Picture(u32),
    #[cfg(feature = "draw")]
    Draw(usize, u32),
}

impl Job {
    fn words(self) -> Vec<String> {
        match self {
            Job::Text(kind, max) => vec!["text".into(), kind.name().into(), max.to_string()],
            Job::Pages => vec!["pages".into()],
            Job::Picture(side) => vec!["picture".into(), side.to_string()],
            #[cfg(feature = "draw")]
            Job::Draw(page, width) => vec!["draw".into(), page.to_string(), width.to_string()],
        }
    }

    fn parse(words: &[String]) -> Option<Self> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        Some(match words[..] {
            ["text", kind, max] => Job::Text(Kind::named(kind)?, max.parse().ok()?),
            ["pages"] => Job::Pages,
            ["picture", side] => Job::Picture(side.parse().ok()?),
            #[cfg(feature = "draw")]
            ["draw", page, width] => Job::Draw(page.parse().ok()?, width.parse().ok()?),
            _ => return None,
        })
    }

    fn work(self, bytes: Vec<u8>) -> anyhow::Result<Vec<u8>> {
        match self {
            Job::Text(kind, max) => crate::read(kind, bytes, max).map(String::into_bytes),
            Job::Pages => crate::pdf::read_pages(bytes).map(|pages| {
                let sizes = pages.iter().map(|(w, h)| format!("{w} {h}\n"));
                sizes.collect::<String>().into_bytes()
            }),
            Job::Picture(side) => crate::guarded(|| crate::picture::read_small(bytes, side)),
            #[cfg(feature = "draw")]
            Job::Draw(page, width) => crate::pdf::read_draw(bytes, page, width),
        }
    }
}

/// To call before anything else in `main`: `true` if this process was only
/// started to read a document. It has done so, and has to end.
pub fn work_if_asked() -> bool {
    let words: Vec<String> = std::env::args().skip(1).collect();
    if words.first().map(String::as_str) != Some(ARGUMENT) {
        APART.store(true, Ordering::Relaxed);
        return false;
    }
    let mut bytes = Vec::new();
    let answer = match (
        Job::parse(&words[1..]),
        std::io::stdin().read_to_end(&mut bytes),
    ) {
        (Some(job), Ok(_)) => job.work(bytes),
        _ => Err(anyhow!("this document can't be read")),
    };
    // One byte says if what follows is the answer or the reason.
    let (mark, body) = match answer {
        Ok(body) => (b"+", body),
        Err(e) => (b"-", e.to_string().into_bytes()),
    };
    let mut out = std::io::stdout();
    let _ = out.write_all(mark).and_then(|()| out.write_all(&body));
    let _ = out.flush();
    true
}

/// Has `job` done on `bytes`, apart when this program can.
pub(crate) fn run(job: Job, bytes: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    if !APART.load(Ordering::Relaxed) {
        return job.work(bytes);
    }
    // Not `current_exe`: rebuilt meanwhile, it has another file's name.
    let mut child = Command::new("/proc/self/exe")
        .arg(ARGUMENT)
        .args(job.words())
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let answer = (|| {
        let pid = Pid::from_child(&child);
        let at_most = |n| Rlimit {
            current: Some(n),
            maximum: Some(n),
        };
        prlimit(Some(pid), Resource::As, at_most(MAX_MEMORY))?;
        prlimit(Some(pid), Resource::Cpu, at_most(MAX_SECONDS))?;
        prlimit(Some(pid), Resource::Core, at_most(0))?;
        // It answers once it has everything: neither waits for the other.
        let mut to = child.stdin.take().ok_or_else(|| anyhow!("no way in"))?;
        to.write_all(&bytes)?;
        drop(to);
        drop(bytes);
        let mut answer = Vec::new();
        let from = child.stdout.take().ok_or_else(|| anyhow!("no way out"))?;
        from.take(MAX_ANSWER).read_to_end(&mut answer)?;
        anyhow::Ok(answer)
    })();
    // Whatever happened, nothing is left behind.
    let _ = child.kill();
    child.wait()?;
    let answer = answer.unwrap_or_default();
    match answer.split_first() {
        Some((b'+', body)) => Ok(body.to_vec()),
        Some((b'-', why)) => bail!("{}", String::from_utf8_lossy(why)),
        _ => bail!("this document can't be read: it asks for too much memory or time"),
    }
}
