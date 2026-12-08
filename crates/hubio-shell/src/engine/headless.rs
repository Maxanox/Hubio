//! Moteur sans écran : lit des URL `hubio://` sur l'entrée standard et écrit
//! les réponses. Sert à exercer le pont et le cœur sans moteur Web, en CI ou
//! dans la VM avant que l'affichage marche.

use std::io::{BufRead, Write};
use std::sync::Arc;

use super::UiEngine;
use crate::bridge::Bridge;

pub struct Headless;

impl UiEngine for Headless {
    fn name(&self) -> &'static str {
        "headless"
    }

    fn run(self: Box<Self>, start_url: &str, bridge: Arc<Bridge>) -> anyhow::Result<()> {
        let stdout = std::io::stdout();
        let mut out = stdout.lock();
        let first = bridge.handle(start_url);
        writeln!(
            out,
            "{} {} ({} octets)",
            first.status,
            start_url,
            first.body.len()
        )?;
        for line in std::io::stdin().lock().lines() {
            let url = line?;
            let url = url.trim();
            if url.is_empty() {
                continue;
            }
            let r = bridge.handle(url);
            writeln!(out, "{} {}", r.status, String::from_utf8_lossy(&r.body))?;
        }
        Ok(())
    }
}
