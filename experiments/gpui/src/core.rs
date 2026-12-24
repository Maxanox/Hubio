//! Talks to Hubio's core and to the compositor: one JSON line each way.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};

fn ask(path: PathBuf, request: Value) -> Result<Value> {
    let mut stream =
        UnixStream::connect(&path).with_context(|| format!("connecting to {}", path.display()))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    writeln!(stream, "{request}")?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    let answer: Value = serde_json::from_str(&line)?;
    if answer["ok"] != true {
        bail!("{}", answer["error"].as_str().unwrap_or("refused"));
    }
    Ok(answer)
}

/// A method of the core.
pub fn call(method: &str, params: Value) -> Result<Value> {
    let path = std::env::var_os("HUBIO_SOCKET").context("HUBIO_SOCKET is not set")?;
    let answer = ask(path.into(), json!({ "method": method, "params": params }))?;
    Ok(answer["result"].clone())
}

/// A request to the compositor's control socket.
pub fn compositor(request: Value) -> Result<Value> {
    let path = std::env::var_os("HUBIO_COMPOSITOR_SOCKET").context("not in Hubio's compositor")?;
    ask(path.into(), request)
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Part {
    pub text: String,
    /// Written by a source (an app, a file name), not by Hubio.
    pub data: bool,
}

/// One line of Pulse (docs/pulse.md): an event or a live activity.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub key: String,
    pub seq: Option<u64>,
    pub class: String,
    pub rank: u32,
    pub takes_bar: bool,
    pub icon: String,
    pub tone: String,
    pub parts: Vec<Part>,
    pub progress: Option<f32>,
    pub playing: Option<bool>,
    pub ends_at: Option<u64>,
    pub duration_ms: u64,
    #[serde(deserialize_with = "list_or_null")]
    pub actions: Vec<Value>,
}

/// The core writes `null` for an event without buttons.
fn list_or_null<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<Value>, D::Error> {
    Ok(Option::deserialize(from)?.unwrap_or_default())
}

impl Entry {
    pub fn text(&self) -> String {
        self.parts.iter().map(|p| p.text.as_str()).collect()
    }

    pub fn is_question(&self) -> bool {
        self.class == "question"
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Work {
    pub key: String,
    pub parts: Vec<Part>,
    pub step: Option<(u32, u32)>,
    pub waiting: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PulseView {
    pub seq: u64,
    pub live: Vec<Entry>,
    pub working: Vec<Work>,
    pub events: Vec<Entry>,
}

pub fn pulse_view() -> Result<PulseView> {
    Ok(serde_json::from_value(call("pulse_view", json!({}))?)?)
}

/// Runs a button of Pulse: the core's usual method behind it.
pub fn act(action: &Value) -> Result<()> {
    match action["do"].as_str().unwrap_or_default() {
        "resolve" => call(
            "resolve",
            json!({ "request": action["request"], "decision": action["decision"] }),
        )?,
        "undo_task" => call("undo_task", json!({ "task": action["task"] }))?,
        "control" => call(
            "pulse_control",
            json!({ "app": action["app"], "control": action["control"] }),
        )?,
        // What opens a page or an app is the shell's: bring it to the front.
        _ => compositor(json!({ "op": "home" }))?,
    };
    Ok(())
}
