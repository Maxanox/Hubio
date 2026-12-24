//! The machine itself: sound, screen brightness, Wi-Fi, what is busy, sleep
//! and shutdown (docs/machine.md).
//!
//! Hubio asks the programs Linux already has for it (`wpctl`, `nmcli`,
//! `busctl`, `systemctl`) and reads the kernel's files for the rest. What the
//! machine doesn't have is simply absent: no slider that does nothing.
//!
//! Only the home page may ask (see [`crate::bridge`]): never an app, never an
//! agent.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

/// The variable the system image sets for the shell: this machine is
/// Hubio's, it may put it to sleep. In the demo it is someone's desk.
const OWN_MACHINE: &str = "HUBIO_OWN_MACHINE";
/// A screen is never turned down to black: there would be nothing to click.
const DIMMEST: u32 = 5;
const SINK: &str = "@DEFAULT_AUDIO_SINK@";
const QUICK: Duration = Duration::from_secs(3);
const JOINING: Duration = Duration::from_secs(45);

#[derive(Debug, Serialize, PartialEq)]
pub struct MachineInfo {
    pub sound: Option<Sound>,
    /// The screen's brightness, in percent.
    pub brightness: Option<u32>,
    pub wifi: Option<Wifi>,
    /// Sleep, restart and shut down are Hubio's to do.
    pub power: bool,
}

#[derive(Debug, Serialize, PartialEq, Clone, Copy)]
pub struct Sound {
    pub percent: u32,
    pub muted: bool,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Wifi {
    pub on: bool,
    /// The network it is on.
    pub name: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct WifiNetwork {
    pub name: String,
    pub signal: u32,
    /// It asks for a password.
    pub secured: bool,
    pub connected: bool,
    /// Joined before: its password is kept by the system.
    pub known: bool,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Load {
    /// Percent of the whole processor.
    pub processor: f64,
    pub memory: (u64, u64),
    /// The disk of the user's files: used, whole.
    pub disk: Option<(u64, u64)>,
    /// What uses the most, first.
    pub busiest: Vec<Busy>,
}

#[derive(Debug, Serialize, PartialEq, Clone)]
pub struct Busy {
    pub name: String,
    pub processor: f64,
    pub memory: u64,
}

/// The processor's time at one moment.
#[derive(Clone)]
struct Sample {
    at: Instant,
    busy: u64,
    total: u64,
    /// By process: its time so far.
    processes: HashMap<u32, u64>,
}

pub struct Machine {
    /// `/`, or a folder in a test.
    root: PathBuf,
    /// Where the programs are; `None`: found as usual.
    programs: Option<PathBuf>,
    power: bool,
    last: Mutex<Option<Sample>>,
}

impl Default for Machine {
    fn default() -> Self {
        Self {
            root: "/".into(),
            programs: None,
            power: std::env::var_os(OWN_MACHINE).is_some_and(|v| v == "1"),
            last: Mutex::new(None),
        }
    }
}

impl Machine {
    pub fn read(&self) -> MachineInfo {
        MachineInfo {
            sound: self.sound(),
            brightness: self.backlight().map(|b| b.percent()),
            wifi: self.wifi(),
            power: self.power,
        }
    }

    /// Runs a program and gives what it said; an error in its own words.
    fn run(
        &self,
        program: &str,
        args: &[&str],
        input: &str,
        for_: Duration,
    ) -> Result<String, String> {
        let path = match &self.programs {
            Some(dir) => dir.join(program),
            None => program.into(),
        };
        let mut child = Command::new(path)
            .args(args)
            // Read by us: always the same words.
            .env("LC_ALL", "C.UTF-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| format!("{program} is not on this machine"))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(input.as_bytes());
        }
        // Read aside: a full pipe would hold the program for ever.
        let reader = |from: Option<Box<dyn Read + Send>>| {
            std::thread::spawn(move || {
                let mut text = Vec::new();
                if let Some(from) = from {
                    let _ = from.take(256 * 1024).read_to_end(&mut text);
                }
                String::from_utf8_lossy(&text).into_owned()
            })
        };
        let out = reader(
            child
                .stdout
                .take()
                .map(|o| Box::new(o) as Box<dyn Read + Send>),
        );
        let err = reader(
            child
                .stderr
                .take()
                .map(|e| Box::new(e) as Box<dyn Read + Send>),
        );
        let end = Instant::now() + for_;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{program} did not answer"));
                }
            }
        };
        let (out, err) = (
            out.join().unwrap_or_default(),
            err.join().unwrap_or_default(),
        );
        if status.success() {
            return Ok(out);
        }
        let said = err.lines().chain(out.lines()).map(str::trim);
        Err(said.filter(|l| !l.is_empty()).next_back().map_or_else(
            || format!("{program} failed"),
            |l| l.trim_start_matches("Error: ").to_owned(),
        ))
    }

    fn sound(&self) -> Option<Sound> {
        read_volume(&self.run("wpctl", &["get-volume", SINK], "", QUICK).ok()?)
    }

    pub fn set_volume(&self, percent: u32) -> Result<(), String> {
        let level = format!("{}%", percent.min(100));
        self.run("wpctl", &["set-volume", SINK, &level], "", QUICK)?;
        // Moving the slider is wanting to hear.
        self.set_muted(percent == 0)
    }

    /// The sound of a timer or a reminder, by whichever player is there.
    pub fn chime(&self) -> Result<(), String> {
        let mut file = tempfile::Builder::new()
            .suffix(".wav")
            .tempfile()
            .map_err(|e| e.to_string())?;
        file.write_all(&chime_wav()).map_err(|e| e.to_string())?;
        let path = file.path().to_string_lossy();
        let players: [(&str, &[&str]); 3] = [
            ("pw-play", &[&path]),
            ("paplay", &[&path]),
            ("aplay", &["-q", &path]),
        ];
        let mut last = Err("no sound".to_owned());
        for (program, args) in players {
            last = self
                .run(program, args, "", Duration::from_secs(5))
                .map(drop);
            if last.is_ok() {
                break;
            }
        }
        last
    }

    pub fn set_muted(&self, muted: bool) -> Result<(), String> {
        let v = if muted { "1" } else { "0" };
        self.run("wpctl", &["set-mute", SINK, v], "", QUICK)
            .map(drop)
    }

    fn backlight(&self) -> Option<Backlight> {
        let mut found: Vec<Backlight> = std::fs::read_dir(self.root.join("sys/class/backlight"))
            .ok()?
            .filter_map(|e| {
                let path = e.ok()?.path();
                let number = |f: &str| {
                    std::fs::read_to_string(path.join(f))
                        .ok()?
                        .trim()
                        .parse()
                        .ok()
                };
                Some(Backlight {
                    name: path.file_name()?.to_str()?.to_owned(),
                    now: number("brightness")?,
                    max: number("max_brightness").filter(|m| *m > 0)?,
                })
            })
            .collect();
        // Two graphics cards, two entries: the finest scale is the panel's.
        found.sort_by(|a, b| b.max.cmp(&a.max).then(a.name.cmp(&b.name)));
        found.into_iter().next()
    }

    pub fn set_brightness(&self, percent: u32) -> Result<(), String> {
        let light = self.backlight().ok_or("no screen to dim here")?;
        let value = (light.max * u64::from(percent.clamp(DIMMEST, 100))).div_ceil(100);
        // logind lets the session in front do it, without being root.
        self.run(
            "busctl",
            &[
                "call",
                "org.freedesktop.login1",
                "/org/freedesktop/login1/session/auto",
                "org.freedesktop.login1.Session",
                "SetBrightness",
                "ssu",
                "backlight",
                &light.name,
                &value.to_string(),
            ],
            "",
            QUICK,
        )
        .map(drop)
    }

    fn nmcli(&self, args: &[&str], for_: Duration) -> Result<String, String> {
        self.run("nmcli", args, "", for_)
    }

    fn wifi(&self) -> Option<Wifi> {
        let devices = self
            .nmcli(&["-t", "-f", "TYPE,STATE,CONNECTION", "device"], QUICK)
            .ok()?;
        let device = devices
            .lines()
            .map(fields)
            .find(|f| f.first().is_some_and(|t| t == "wifi"))?;
        let on = self.nmcli(&["-t", "radio", "wifi"], QUICK).ok()?.trim() == "enabled";
        let connected = device.get(1).is_some_and(|s| s.starts_with("connected"));
        Some(Wifi {
            on,
            name: device
                .get(2)
                .filter(|n| connected && !n.is_empty())
                .cloned(),
        })
    }

    pub fn set_wifi(&self, on: bool) -> Result<(), String> {
        self.nmcli(&["radio", "wifi", if on { "on" } else { "off" }], QUICK)
            .map(drop)
    }

    /// The networks around, the best first; `scan` looks again.
    pub fn wifi_networks(&self, scan: bool) -> Result<Vec<WifiNetwork>, String> {
        let rescan = if scan { "yes" } else { "auto" };
        let list = self.nmcli(
            &[
                "-t",
                "-f",
                "IN-USE,SIGNAL,SECURITY,SSID",
                "device",
                "wifi",
                "list",
                "--rescan",
                rescan,
            ],
            Duration::from_secs(20),
        )?;
        let known: Vec<String> = self
            .nmcli(&["-t", "-f", "TYPE,NAME", "connection", "show"], QUICK)
            .unwrap_or_default()
            .lines()
            .map(fields)
            .filter(|f| f.first().is_some_and(|t| t.ends_with("wireless")))
            .filter_map(|f| f.get(1).cloned())
            .collect();
        Ok(networks(&list, &known))
    }

    /// Joins a network. The password goes through the program's input: on
    /// its command line, every program of the machine could read it.
    pub fn join_wifi(&self, name: &str, password: Option<&str>) -> Result<(), String> {
        if name.is_empty() || name.starts_with('-') || name.chars().any(char::is_control) {
            return Err("this network's name cannot be used".into());
        }
        if password.is_some_and(|p| p.chars().any(char::is_control)) {
            return Err("this password cannot be used".into());
        }
        let mut args = vec!["--wait", "40", "device", "wifi", "connect", name];
        // Kept for this session's user: that needs no administrator.
        args.extend(["private", "yes"]);
        if password.is_some() {
            args.insert(0, "--ask");
        }
        let input = password.map(|p| format!("{p}\n")).unwrap_or_default();
        self.run("nmcli", &args, &input, JOINING)
            .map(drop)
            .map_err(|e| match e.contains("ecrets were required") {
                true => format!("{name} did not take this password."),
                false => e,
            })
    }

    pub fn sleep_or_stop(&self, what: &str) -> Result<(), String> {
        let action = match what {
            "sleep" => "suspend",
            "restart" => "reboot",
            "shutdown" => "poweroff",
            _ => return Err("sleep, restart or shutdown".into()),
        };
        if !self.power {
            return Err("this machine is not Hubio's to turn off".into());
        }
        self.run("systemctl", &[action], "", Duration::from_secs(20))
            .map(drop)
    }

    /// What the machine is doing, since the last time it was asked.
    pub fn load(&self) -> Load {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let before = last.take().filter(|s| {
            (Duration::from_millis(400)..Duration::from_secs(15)).contains(&s.at.elapsed())
        });
        let before = before.unwrap_or_else(|| {
            let s = self.sample();
            std::thread::sleep(Duration::from_millis(250));
            s
        });
        let now = self.sample();
        let total = now.total.saturating_sub(before.total).max(1) as f64;
        let share = |time: u64| (time as f64 / total * 1000.0).round() / 10.0;
        let mut by_name: HashMap<String, (u64, u64)> = HashMap::new();
        for (pid, time) in &now.processes {
            let Some((name, memory)) = self.process(*pid) else {
                continue;
            };
            let spent = time.saturating_sub(before.processes.get(pid).copied().unwrap_or(*time));
            let of = by_name.entry(name).or_default();
            of.0 += spent;
            of.1 += memory;
        }
        let load = Load {
            processor: share(now.busy.saturating_sub(before.busy)).min(100.0),
            memory: self.memory(),
            disk: self.disk(),
            busiest: busiest(
                by_name
                    .into_iter()
                    .map(|(name, (time, memory))| Busy {
                        name,
                        processor: share(time).min(100.0),
                        memory,
                    })
                    .collect(),
            ),
        };
        *last = Some(now);
        load
    }

    fn sample(&self) -> Sample {
        let stat = std::fs::read_to_string(self.root.join("proc/stat")).unwrap_or_default();
        // user nice system idle iowait irq softirq steal
        let times: Vec<u64> = stat
            .lines()
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .skip(1)
            .take(8)
            .filter_map(|n| n.parse().ok())
            .collect();
        let total = times.iter().sum();
        let idle: u64 = times.iter().skip(3).take(2).sum();
        let processes = std::fs::read_dir(self.root.join("proc"))
            .into_iter()
            .flatten()
            .filter_map(|e| {
                let pid: u32 = e.ok()?.file_name().to_str()?.parse().ok()?;
                let stat =
                    std::fs::read_to_string(self.root.join(format!("proc/{pid}/stat"))).ok()?;
                Some((pid, process_time(&stat)?))
            })
            .collect();
        Sample {
            at: Instant::now(),
            busy: total - idle,
            total,
            processes,
        }
    }

    /// A process's name for people, and the memory only it uses.
    fn process(&self, pid: u32) -> Option<(String, u64)> {
        let dir = self.root.join(format!("proc/{pid}"));
        let statm = std::fs::read_to_string(dir.join("statm")).ok()?;
        let pages: Vec<u64> = statm
            .split(' ')
            .filter_map(|n| n.trim().parse().ok())
            .collect();
        let own = pages.get(1)?.saturating_sub(*pages.get(2)?);
        // The kernel's own threads have no memory of their own.
        if *pages.first()? == 0 {
            return None;
        }
        // `comm` stops at 15 letters: the program's own path says more.
        let command = std::fs::read(dir.join("cmdline")).unwrap_or_default();
        let first = command.split(|b| *b == 0).next().unwrap_or_default();
        let program = String::from_utf8_lossy(first);
        let program = Path::new(program.split(' ').next().unwrap_or_default())
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty());
        let name = match program {
            Some(name) => name,
            None => std::fs::read_to_string(dir.join("comm"))
                .ok()?
                .trim()
                .to_owned(),
        };
        Some((for_people(&name), own * rustix::param::page_size() as u64))
    }

    fn memory(&self) -> (u64, u64) {
        let info = std::fs::read_to_string(self.root.join("proc/meminfo")).unwrap_or_default();
        let of = |key: &str| {
            info.lines()
                .find_map(|l| {
                    l.strip_prefix(key)?
                        .split_whitespace()
                        .next()?
                        .parse::<u64>()
                        .ok()
                })
                .unwrap_or(0)
                * 1024
        };
        let total = of("MemTotal:");
        (total.saturating_sub(of("MemAvailable:")), total)
    }

    fn disk(&self) -> Option<(u64, u64)> {
        let home = std::env::var_os("HOME").map_or_else(|| "/".into(), PathBuf::from);
        let (free, total) = crate::steam::disk_space(&home);
        let total = total.filter(|t| *t > 0)?;
        Some((total.saturating_sub(free?), total))
    }
}

struct Backlight {
    name: String,
    now: u64,
    max: u64,
}

impl Backlight {
    fn percent(&self) -> u32 {
        (self.now * 100 / self.max).min(100) as u32
    }
}

/// `Volume: 0.45 [MUTED]`
/// Three soft bells going up, as a WAV file (16 bits, one channel).
fn chime_wav() -> Vec<u8> {
    const RATE: u32 = 44_100;
    // When each bell starts (seconds), and its note (hertz).
    const BELLS: [(f64, f64); 3] = [(0.0, 659.26), (0.16, 830.61), (0.32, 987.77)];
    let samples = (0..RATE * 17 / 10).map(|n| {
        let now = f64::from(n) / f64::from(RATE);
        let sum: f64 = BELLS
            .iter()
            .filter(|(start, _)| now >= *start)
            .map(|(start, note)| {
                let t = now - start;
                let wave = |times: f64, fade: f64| {
                    (std::f64::consts::TAU * note * times * t).sin() * (-t * fade).exp()
                };
                // A few milliseconds to come in: no click.
                (t / 0.004).min(1.0)
                    * (wave(1.0, 3.5) + 0.3 * wave(2.0, 6.0) + 0.1 * wave(3.0, 9.0))
            })
            .sum();
        ((sum * 0.22).clamp(-1.0, 1.0) * f64::from(i16::MAX)) as i16
    });
    let data: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
    let size = data.len() as u32;
    let mut wav = Vec::with_capacity(data.len() + 44);
    wav.extend(b"RIFF");
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    wav.extend(data);
    wav
}

fn read_volume(said: &str) -> Option<Sound> {
    let rest = said.trim().strip_prefix("Volume:")?.trim();
    let level: f64 = rest.split_whitespace().next()?.parse().ok()?;
    Some(Sound {
        percent: (level * 100.0).round().clamp(0.0, 150.0) as u32,
        muted: rest.contains("[MUTED]"),
    })
}

/// The fields of a line of `nmcli -t`: `:` between them, `\:` inside.
fn fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out
                .last_mut()
                .into_iter()
                .for_each(|f| f.extend(chars.next())),
            ':' => out.push(String::new()),
            c => out.last_mut().into_iter().for_each(|f| f.push(c)),
        }
    }
    out
}

/// One line by network: a house has several points with the same name.
fn networks(list: &str, known: &[String]) -> Vec<WifiNetwork> {
    let mut found: Vec<WifiNetwork> = Vec::new();
    for f in list.lines().map(fields) {
        let [used, signal, security, name] = f.as_slice() else {
            continue;
        };
        if name.trim().is_empty() {
            continue;
        }
        let signal = signal.parse().unwrap_or(0);
        let connected = used == "*";
        if let Some(n) = found.iter_mut().find(|n| n.name == *name) {
            n.signal = n.signal.max(signal);
            n.connected |= connected;
            continue;
        }
        found.push(WifiNetwork {
            name: name.clone(),
            signal,
            secured: !security.is_empty() && security != "--",
            connected,
            known: known.contains(name),
        });
    }
    found.sort_by_key(|n| (!n.connected, !n.known, std::cmp::Reverse(n.signal)));
    found
}

/// The time a process took, from its `stat` (its name may hold anything,
/// parentheses included: what counts comes after the last one).
fn process_time(stat: &str) -> Option<u64> {
    let mut after = stat.rsplit_once(')')?.1.split_whitespace().skip(11);
    let user: u64 = after.next()?.parse().ok()?;
    let system: u64 = after.next()?.parse().ok()?;
    Some(user + system)
}

fn for_people(program: &str) -> String {
    match program {
        "hubio-shell" => "Hubio and its apps",
        "hubiod" => "Hubio's core",
        "hubio-modeld" => "Models",
        "hubio-webd" => "Web search",
        "hubio-compositor" => "Screen",
        "llama-server" => "Local model",
        "steam" | "steamwebhelper" => "Steam",
        name if name.starts_with("hubio-agent") => "Agents",
        name => name,
    }
    .to_owned()
}

/// The five that use the most, by the larger share of either.
fn busiest(mut all: Vec<Busy>) -> Vec<Busy> {
    let most = all.iter().map(|b| b.memory).max().unwrap_or(1).max(1) as f64;
    let weight = |b: &Busy| b.processor.max(b.memory as f64 / most * 25.0);
    all.sort_by(|a, b| weight(b).total_cmp(&weight(a)).then(a.name.cmp(&b.name)));
    all.truncate(5);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A machine in a folder: its programs write down what they were asked.
    fn machine(root: &Path, programs: &[(&str, &str)]) -> Machine {
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        for (name, body) in programs {
            let path = bin.join(name);
            let log = root.join("asked");
            let script = format!(
                "#!/bin/sh\necho \"{name} $*\" >> {}\n{body}\n",
                log.display()
            );
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Machine {
            root: root.into(),
            programs: Some(bin),
            power: false,
            last: Mutex::new(None),
        }
    }

    fn asked(root: &Path) -> String {
        std::fs::read_to_string(root.join("asked")).unwrap_or_default()
    }

    #[test]
    fn what_the_machine_lacks_is_absent() {
        let dir = tempfile::tempdir().unwrap();
        let m = machine(dir.path(), &[]);
        assert_eq!(
            m.read(),
            MachineInfo {
                sound: None,
                brightness: None,
                wifi: None,
                power: false
            }
        );
        assert!(m.set_brightness(50).is_err());
        assert!(m.sleep_or_stop("shutdown").is_err());
    }

    #[test]
    fn the_chime_goes_to_the_first_player_that_works() {
        let dir = tempfile::tempdir().unwrap();
        let kept = dir.path().join("heard.wav");
        let play = format!("cp \"$1\" {}", kept.display());
        let m = machine(dir.path(), &[("pw-play", "exit 1"), ("paplay", &play)]);
        m.chime().unwrap();
        assert!(!asked(dir.path()).contains("aplay -q"));
        let wav = std::fs::read(&kept).unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(wav.len(), chime_wav().len());
        // Heard, never saturated.
        let loudest = wav[44..]
            .chunks_exact(2)
            .map(|b| i32::from(i16::from_le_bytes([b[0], b[1]])).abs())
            .max();
        assert!((6_000..32_000).contains(&loudest.unwrap()));
        assert!(machine(&dir.path().join("none"), &[]).chime().is_err());
    }

    #[test]
    fn sound_and_brightness() {
        let dir = tempfile::tempdir().unwrap();
        let m = machine(
            dir.path(),
            &[
                (
                    "wpctl",
                    "[ $1 = get-volume ] && echo 'Volume: 0.45 [MUTED]'; exit 0",
                ),
                ("busctl", ""),
            ],
        );
        let light = dir.path().join("sys/class/backlight/intel_backlight");
        std::fs::create_dir_all(&light).unwrap();
        std::fs::write(light.join("brightness"), "240\n").unwrap();
        std::fs::write(light.join("max_brightness"), "400\n").unwrap();
        let info = m.read();
        assert_eq!(
            info.sound,
            Some(Sound {
                percent: 45,
                muted: true
            })
        );
        assert_eq!(info.brightness, Some(60));
        m.set_volume(300).unwrap();
        m.set_brightness(0).unwrap();
        let asked = asked(dir.path());
        assert!(asked.contains("set-volume @DEFAULT_AUDIO_SINK@ 100%"));
        assert!(asked.contains("set-mute @DEFAULT_AUDIO_SINK@ 0"));
        // Never black.
        assert!(asked.contains("SetBrightness ssu backlight intel_backlight 20"));
    }

    #[test]
    fn joining_a_network_hides_its_password() {
        let dir = tempfile::tempdir().unwrap();
        let m = machine(
            dir.path(),
            &[("nmcli", &format!("cat > {}/typed", dir.path().display()))],
        );
        m.join_wifi("Café: the 2nd", Some("a secret")).unwrap();
        assert!(
            asked(dir.path())
                .contains("--ask --wait 40 device wifi connect Café: the 2nd private yes")
        );
        assert!(!asked(dir.path()).contains("a secret"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("typed")).unwrap(),
            "a secret\n"
        );
        assert!(m.join_wifi("--help", None).is_err());
        assert!(m.join_wifi("Home", Some("a\nb")).is_err());
        let m = machine(
            dir.path(),
            &[("nmcli", "echo 'Error: Secrets were required.' >&2; exit 4")],
        );
        assert_eq!(
            m.join_wifi("Home", Some("x")).unwrap_err(),
            "Home did not take this password."
        );
    }

    #[test]
    fn networks_are_listed_once() {
        let list = " :40:WPA2:Home\n*:80:WPA2:Home\n :90::Caf\\: \\\\o/\n :70:WPA3:Next door\n :50:WPA2:\n";
        let found = networks(list, &["Next door".into()]);
        let names: Vec<_> = found.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Home", "Next door", "Caf: \\o/"]);
        assert!(found[0].connected && found[0].signal == 80 && found[0].secured);
        assert!(found[1].known && !found[2].secured);
    }

    #[test]
    fn this_machine_can_be_read() {
        let m = Machine {
            root: "/".into(),
            programs: None,
            power: false,
            last: Mutex::new(None),
        };
        let load = m.load();
        assert!((0.0..=100.0).contains(&load.processor));
        assert!(load.memory.0 > 0 && load.memory.0 < load.memory.1);
        assert!(!load.busiest.is_empty() && load.busiest.len() <= 5);
        assert_eq!(
            process_time("7 (a) b) S 1 2 3 4 5 6 7 8 9 10 30 12 0"),
            Some(42)
        );
    }
}
