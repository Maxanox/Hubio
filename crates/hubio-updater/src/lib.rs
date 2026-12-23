//! `hubio-updaterd`: updates the whole system with bootc.
//!
//! A separate root service: the core has neither network nor privileges, and
//! only bootc may change the system. It serves the core's account only
//! (`SO_PEERCRED`) and takes only [`UpdateAction`], a closed list: what to
//! install is the image the system already follows, and bootc checks its
//! signature (`/etc/containers/policy.json`).
//!
//! It never restarts the machine by itself. See docs/mises-a-jour.md.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hubio_protocol::updates::{AutomaticUpdates, UpdateAction};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// How often Hubio looks for a new version on its own.
const EVERY: Duration = Duration::from_secs(24 * 3600);
/// How long it waits after a check that failed.
const RETRY: Duration = Duration::from_secs(3600);
/// A status older than this is read again.
const FRESH: Duration = Duration::from_secs(15);

/// The transient units bootc runs in: reading the status goes on during a
/// download, and changes nothing.
const READ_UNIT: &str = "hubio-bootc-status";
const CHANGE_UNIT: &str = "hubio-bootc";

/// How bootc and systemctl are run.
#[derive(Debug, Clone)]
pub enum Runner {
    /// In a transient unit: bootc needs to mount and write the system, this
    /// service doesn't. `PathBuf`: a folder for its output (passing file
    /// descriptors over the bus fails on Fedora).
    Systemd(PathBuf),
    /// Directly, by this program in place of bootc and systemctl (tests).
    Direct(PathBuf),
}

impl Runner {
    fn bootc(&self, args: &[&str]) -> anyhow::Result<String> {
        match self {
            Self::Systemd(dir) => {
                // Stopped past that time: a stuck connection must not block
                // updates for good. Below the core's own timeout for a read.
                let (unit, seconds) = match args {
                    ["status", ..] => (READ_UNIT, 25),
                    ["upgrade", "--check"] => (CHANGE_UNIT, 300),
                    _ => (CHANGE_UNIT, 2 * 3600),
                };
                let out = dir.join(format!("{unit}.out"));
                let err = dir.join(format!("{unit}.err"));
                let _ = std::fs::remove_file(&out);
                let _ = std::fs::remove_file(&err);
                let status = Command::new("systemd-run")
                    .args(["--quiet", "--wait", "--collect", "--service-type=exec"])
                    .arg(format!("--unit={unit}"))
                    .arg("--description=Hubio: system update")
                    .arg("-p")
                    .arg(format!("RuntimeMaxSec={seconds}"))
                    .arg("-p")
                    .arg(format!("StandardOutput=truncate:{}", out.display()))
                    .arg("-p")
                    .arg(format!("StandardError=truncate:{}", err.display()))
                    .args(["--", "/usr/bin/bootc"])
                    .args(args)
                    .stdin(Stdio::null())
                    .status()?;
                let read = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
                finish(status.success(), read(&out), &read(&err))
            }
            Self::Direct(program) => {
                let o = Command::new(program)
                    .args(args)
                    .stdin(Stdio::null())
                    .output()?;
                finish(
                    o.status.success(),
                    String::from_utf8_lossy(&o.stdout).into_owned(),
                    &String::from_utf8_lossy(&o.stderr),
                )
            }
        }
    }

    /// Stops what a previous run of this service left behind: bootc would
    /// refuse to start twice. An interrupted download changes nothing.
    fn stop_leftovers(&self) {
        if let Self::Systemd(_) = self {
            let _ = Command::new("systemctl")
                .args(["stop", "--quiet", READ_UNIT, CHANGE_UNIT])
                .stderr(Stdio::null())
                .status();
        }
    }

    fn restart(&self) -> anyhow::Result<()> {
        let status = match self {
            Self::Systemd(_) => Command::new("systemctl").arg("reboot").status()?,
            Self::Direct(program) => Command::new(program).arg("reboot").status()?,
        };
        anyhow::ensure!(status.success(), "the system refused to restart");
        Ok(())
    }
}

fn finish(ok: bool, out: String, err: &str) -> anyhow::Result<String> {
    if ok {
        return Ok(out);
    }
    // bootc says why on its last lines.
    let last = err
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("bootc failed or took too long, without saying why");
    let short: String = last
        .trim_start_matches("error: ")
        .chars()
        .take(400)
        .collect();
    anyhow::bail!("{short}")
}

/// One version of the system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Version {
    pub digest: String,
    pub version: Option<String>,
    /// When the image was made (RFC 3339).
    pub timestamp: Option<String>,
}

/// What `bootc status` says, reduced to what matters here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Status {
    /// The image followed, `ghcr.io/maxanox/hubio:dev`.
    pub follows: Option<String>,
    pub booted: Option<Version>,
    /// Downloaded, runs at the next restart.
    pub ready: Option<Version>,
    pub previous: Option<Version>,
    /// Found by the last check, not downloaded.
    pub available: Option<Version>,
    /// The next restart goes back to `previous`.
    pub going_back: bool,
}

impl Status {
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let v: Value = serde_json::from_str(text)?;
        let version = |v: &Value| {
            Some(Version {
                digest: v["imageDigest"].as_str()?.to_owned(),
                version: v["version"].as_str().map(str::to_owned),
                timestamp: v["timestamp"].as_str().map(str::to_owned),
            })
        };
        let status = &v["status"];
        let booted = version(&status["booted"]["image"]);
        let ready = version(&status["staged"]["image"]);
        let known = |a: &Version| {
            [&booted, &ready]
                .into_iter()
                .flatten()
                .any(|b| b.digest == a.digest)
        };
        let available = [&status["staged"], &status["booted"]]
            .into_iter()
            .find_map(|d| version(&d["cachedUpdate"]))
            .filter(|a| !known(a));
        Ok(Self {
            follows: v["spec"]["image"]["image"].as_str().map(str::to_owned),
            previous: version(&status["rollback"]["image"]),
            going_back: status["rollbackQueued"].as_bool().unwrap_or(false),
            available,
            booted,
            ready,
        })
    }
}

/// Kept across restarts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    automatic: AutomaticUpdates,
    /// The last check that worked, and the last one tried.
    checked_ms: Option<u64>,
    tried_ms: Option<u64>,
}

#[derive(Default)]
struct State {
    kept: Kept,
    status: Status,
    read_ms: u64,
    /// `checking`, `downloading` or `going_back`.
    busy: Option<&'static str>,
    /// Why the last action failed.
    error: Option<String>,
    /// Why the status can't be read.
    unreadable: Option<String>,
}

#[derive(Clone)]
pub struct Updater {
    runner: Runner,
    file: PathBuf,
    state: Arc<Mutex<State>>,
    /// Held while the status is read: whoever asks meanwhile waits for it.
    reading: Arc<Mutex<()>>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Updater {
    /// `dir`: where the choices are kept.
    pub fn open(runner: Runner, dir: &Path) -> Self {
        runner.stop_leftovers();
        let file = dir.join("updates.json");
        let kept = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            runner,
            file,
            state: Arc::new(Mutex::new(State {
                kept,
                ..State::default()
            })),
            reading: Arc::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, kept: &Kept) -> anyhow::Result<()> {
        let tmp = self.file.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(kept)?)?;
        std::fs::rename(tmp, &self.file)?;
        Ok(())
    }

    /// Reads the status again, unless something runs or it is recent.
    fn refresh(&self, max_age: Duration) {
        let reading = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
        {
            let s = self.lock();
            if s.busy.is_some() || now_ms().saturating_sub(s.read_ms) < max_age.as_millis() as u64 {
                return;
            }
        }
        self.read_status(&reading);
    }

    /// `_reading`: the guard of `reading`.
    fn read_status(&self, _reading: &MutexGuard<'_, ()>) {
        let read = self
            .runner
            .bootc(&["status", "--format", "json"])
            .and_then(|t| Status::parse(&t));
        let mut s = self.lock();
        s.read_ms = now_ms();
        match read {
            Ok(status) => {
                s.status = status;
                s.unreadable = None;
            }
            Err(e) => s.unreadable = Some(e.to_string()),
        }
    }

    fn view(&self) -> Value {
        let s = self.lock();
        let mut v = serde_json::to_value(&s.status).unwrap_or_default();
        v["supported"] = json!(s.status.booted.is_some());
        v["automatic"] = json!(s.kept.automatic);
        v["checked_ms"] = json!(s.kept.checked_ms);
        v["busy"] = json!(s.busy);
        v["error"] = json!(s.error.as_ref().or(s.unreadable.as_ref()));
        v
    }

    /// Runs `args` in the background; `busy` says what until it ends.
    fn start(&self, busy: &'static str, args: &'static [&'static str]) -> anyhow::Result<()> {
        {
            let mut s = self.lock();
            if let Some(b) = s.busy {
                anyhow::bail!("Hubio is already {}", b.replace('_', " "));
            }
            s.busy = Some(busy);
            s.error = None;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let result = me.runner.bootc(args);
            me.read_status(&me.reading.lock().unwrap_or_else(PoisonError::into_inner));
            let mut s = me.lock();
            let now = now_ms();
            if busy != "going_back" {
                s.kept.tried_ms = Some(now);
            }
            match result {
                Ok(_) if busy == "going_back" => {
                    // Otherwise the version just left would come right back.
                    if s.kept.automatic == AutomaticUpdates::Download {
                        s.kept.automatic = AutomaticUpdates::Check;
                    }
                }
                Ok(_) => s.kept.checked_ms = Some(now),
                Err(e) => {
                    eprintln!("hubio-updaterd: {busy}: {e:#}");
                    s.error = Some(e.to_string());
                }
            }
            if let Err(e) = me.save(&s.kept) {
                eprintln!("hubio-updaterd: {}: {e:#}", me.file.display());
            }
            s.busy = None;
        });
        Ok(())
    }

    pub fn handle(&self, action: UpdateAction) -> anyhow::Result<Value> {
        self.refresh(FRESH);
        let supported = self.lock().status.booted.is_some();
        if action != UpdateAction::Get {
            anyhow::ensure!(supported, "this system isn't a Hubio image");
        }
        match action {
            UpdateAction::Get => {}
            UpdateAction::Check => self.start("checking", &["upgrade", "--check"])?,
            UpdateAction::Download => {
                // It would cancel the return without a word.
                anyhow::ensure!(
                    !self.lock().status.going_back,
                    "the previous version runs at the next restart: restart first"
                );
                self.start("downloading", &["upgrade", "--quiet"])?;
            }
            UpdateAction::Rollback => {
                {
                    let s = self.lock();
                    anyhow::ensure!(s.status.previous.is_some(), "there is no previous version");
                    // bootc would swap the two again, and cancel it.
                    anyhow::ensure!(!s.status.going_back, "already going back");
                }
                self.start("going_back", &["rollback"])?;
            }
            UpdateAction::Restart => {
                {
                    let s = self.lock();
                    anyhow::ensure!(s.busy.is_none(), "wait for the download to end");
                    anyhow::ensure!(
                        s.status.ready.is_some() || s.status.going_back,
                        "nothing to restart into"
                    );
                }
                self.runner.restart()?;
            }
            UpdateAction::SetAutomatic { automatic } => {
                let mut s = self.lock();
                let mut kept = s.kept.clone();
                kept.automatic = automatic;
                self.save(&kept)?;
                s.kept = kept;
            }
        }
        Ok(self.view())
    }

    /// What to do on its own now, if anything.
    fn due(&self, now: u64) -> Option<UpdateAction> {
        let s = self.lock();
        // A download would cancel a return to the previous version.
        if s.busy.is_some() || s.status.going_back || s.status.booted.is_none() {
            return None;
        }
        let since = |t: Option<u64>| t.map_or(u64::MAX, |t| now.saturating_sub(t));
        if since(s.kept.checked_ms) < EVERY.as_millis() as u64
            || since(s.kept.tried_ms) < RETRY.as_millis() as u64
        {
            return None;
        }
        match s.kept.automatic {
            AutomaticUpdates::Off => None,
            AutomaticUpdates::Check => Some(UpdateAction::Check),
            AutomaticUpdates::Download => Some(UpdateAction::Download),
        }
    }

    /// Looks for new versions on its own, for as long as the service runs.
    pub fn watch(&self) {
        loop {
            std::thread::sleep(Duration::from_secs(300));
            self.refresh(FRESH);
            if let Some(action) = self.due(now_ms())
                && let Err(e) = self.handle(action)
            {
                eprintln!("hubio-updaterd: {}: {e:#}", action.name());
            }
        }
    }
}

/// Serves one JSON request per line, to `allowed_uid` only.
pub fn serve(listener: &UnixListener, updater: &Updater, allowed_uid: u32) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let updater = updater.clone();
        std::thread::spawn(move || {
            let reply = match answer(&stream, &updater, allowed_uid) {
                Ok(v) => json!({"ok": true, "result": v}),
                Err(e) => json!({"ok": false, "error": e.to_string()}),
            };
            let _ = (&stream).write_all(format!("{reply}\n").as_bytes());
        });
    }
}

fn answer(stream: &UnixStream, updater: &Updater, allowed_uid: u32) -> anyhow::Result<Value> {
    let uid = rustix::net::sockopt::socket_peercred(stream)?.uid.as_raw();
    anyhow::ensure!(uid == allowed_uid, "caller refused (uid {uid})");
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut line = String::new();
    BufReader::new(stream.take(4096)).read_line(&mut line)?;
    let action: UpdateAction = serde_json::from_str(&line)?;
    if action != UpdateAction::Get {
        eprintln!("hubio-updaterd: {}", action.name());
    }
    updater.handle(action)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A bootc that keeps its state in files next to it.
    const FAKE: &str = r#"#!/bin/sh
d=$(dirname "$0"); echo "$*" >> "$d/calls"
v() { echo "{\"image\":{\"image\":{\"image\":\"ghcr.io/maxanox/hubio:dev\"},\"version\":\"$1\",\"timestamp\":null,\"imageDigest\":\"sha256:$1\"},\"cachedUpdate\":$2}"; }
case "$1" in
status)
  c=null; [ -e "$d/found" ] && c='{"version":"2","timestamp":null,"imageDigest":"sha256:2"}'
  s=null; [ -e "$d/staged" ] && s=$(v 2 null)
  q=false; [ -e "$d/back" ] && q=true
  echo "{\"spec\":{\"image\":{\"image\":\"ghcr.io/maxanox/hubio:dev\"}},\"status\":{\"booted\":$(v 1 "$c"),\"staged\":$s,\"rollback\":$(v 0 null),\"rollbackQueued\":$q}}";;
upgrade)
  [ -e "$d/fail" ] && { echo "pulling" >&2; echo "error: A signature was required, but no signature exists" >&2; exit 1; }
  touch "$d/found"; [ "$2" = --check ] || touch "$d/staged";;
rollback) rm -f "$d/staged"; touch "$d/back";;
esac
"#;

    fn updater() -> (tempfile::TempDir, Updater) {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("bootc");
        std::fs::write(&program, FAKE).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let u = Updater::open(Runner::Direct(program), dir.path());
        (dir, u)
    }

    fn settle(u: &Updater) -> Value {
        for _ in 0..500 {
            let v = u.view();
            if v["busy"].is_null() {
                return v;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("still busy");
    }

    fn calls(dir: &tempfile::TempDir, what: &str) -> usize {
        std::fs::read_to_string(dir.path().join("calls"))
            .unwrap()
            .lines()
            .filter(|l| *l == what)
            .count()
    }

    #[test]
    fn checks_downloads_and_restarts() {
        let (dir, u) = updater();
        let v = u.handle(UpdateAction::Get).unwrap();
        assert_eq!(v["supported"], true);
        assert_eq!(v["booted"]["version"], "1");
        assert_eq!(v["follows"], "ghcr.io/maxanox/hubio:dev");
        assert!(v["available"].is_null() && v["ready"].is_null());
        // Nothing is ready: no restart.
        assert!(u.handle(UpdateAction::Restart).is_err());

        u.handle(UpdateAction::Check).unwrap();
        let v = settle(&u);
        assert_eq!(v["available"]["version"], "2");
        assert!(v["checked_ms"].is_u64());

        u.handle(UpdateAction::Download).unwrap();
        let v = settle(&u);
        assert_eq!(v["ready"]["version"], "2");
        assert!(v["available"].is_null(), "ready, no longer to download");
        assert_eq!(calls(&dir, "reboot"), 0, "never restarts alone");
        u.handle(UpdateAction::Restart).unwrap();
        assert_eq!(calls(&dir, "reboot"), 1);
    }

    #[test]
    fn a_refused_image_says_why() {
        let (dir, u) = updater();
        std::fs::write(dir.path().join("fail"), "").unwrap();
        u.handle(UpdateAction::Download).unwrap();
        let v = settle(&u);
        assert_eq!(
            v["error"],
            "A signature was required, but no signature exists"
        );
        assert!(v["ready"].is_null() && v["checked_ms"].is_null());
        // Not tried again right away.
        assert_eq!(u.due(now_ms()), None);
        assert_eq!(
            u.due(now_ms() + RETRY.as_millis() as u64 + 1000),
            Some(UpdateAction::Check)
        );
    }

    #[test]
    fn going_back_stops_automatic_downloads() {
        let (dir, u) = updater();
        let automatic = AutomaticUpdates::Download;
        u.handle(UpdateAction::SetAutomatic { automatic }).unwrap();
        assert_eq!(u.due(now_ms()), Some(UpdateAction::Download));
        u.handle(UpdateAction::Rollback).unwrap();
        let v = settle(&u);
        assert_eq!(v["going_back"], true);
        assert_eq!(v["automatic"], "check");
        assert_eq!(u.due(now_ms()), None);
        assert!(u.handle(UpdateAction::Rollback).is_err());
        assert!(u.handle(UpdateAction::Download).is_err());
        u.handle(UpdateAction::Restart).unwrap();
        // Kept for the next start.
        let again = Updater::open(u.runner.clone(), dir.path());
        assert_eq!(again.view()["automatic"], "check");
    }

    #[test]
    fn looks_once_a_day_unless_off() {
        let (_dir, u) = updater();
        u.handle(UpdateAction::Get).unwrap();
        assert_eq!(u.due(now_ms()), Some(UpdateAction::Check));
        u.handle(UpdateAction::Check).unwrap();
        settle(&u);
        assert_eq!(u.due(now_ms()), None);
        let tomorrow = now_ms() + EVERY.as_millis() as u64 + 1000;
        assert_eq!(u.due(tomorrow), Some(UpdateAction::Check));
        let automatic = AutomaticUpdates::Off;
        u.handle(UpdateAction::SetAutomatic { automatic }).unwrap();
        assert_eq!(u.due(tomorrow), None);
    }

    #[test]
    fn a_request_waits_for_the_status_being_read() {
        let (dir, u) = updater();
        let program = dir.path().join("bootc");
        std::fs::write(&program, FAKE.replacen('\n', "\nsleep 0.3\n", 1)).unwrap();
        let first = u.clone();
        let reader = std::thread::spawn(move || first.refresh(FRESH));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(u.handle(UpdateAction::Get).unwrap()["supported"], true);
        reader.join().unwrap();
        assert_eq!(calls(&dir, "status --format json"), 1);
    }

    #[test]
    fn serves_only_the_core() {
        let (dir, u) = updater();
        let socket = dir.path().join("s.sock");
        let ask = |allowed: u32, line: &str| {
            let _ = std::fs::remove_file(&socket);
            let listener = UnixListener::bind(&socket).unwrap();
            let u = u.clone();
            std::thread::spawn(move || serve(&listener, &u, allowed));
            let mut s = UnixStream::connect(&socket).unwrap();
            s.write_all(line.as_bytes()).unwrap();
            let mut out = String::new();
            BufReader::new(s).read_line(&mut out).unwrap();
            serde_json::from_str::<Value>(&out).unwrap()
        };
        let me = rustix::process::getuid().as_raw();
        let v = ask(me, "{\"action\":\"get\"}\n");
        assert_eq!(v["result"]["booted"]["version"], "1", "{v}");
        assert_eq!(ask(me + 1, "{\"action\":\"get\"}\n")["ok"], false);
        // No way to name another image.
        assert_eq!(
            ask(me, "{\"action\":\"switch\",\"image\":\"x\"}\n")["ok"],
            false
        );
    }
}
