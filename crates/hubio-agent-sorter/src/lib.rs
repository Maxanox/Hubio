//! L'agent de rangement (`org.hubio.file-sorter`).
//!
//! Il attend qu'on lui confie une tâche, puis range les fichiers de
//! `~/Downloads` dans `~/Documents/<catégorie>`. **Il ne touche à aucun
//! fichier** : il demande au cœur d'appeler des outils, et c'est le cœur qui
//! vérifie les droits et agit (le courtier) :
//!
//! 1. `fs_list {"dir": "~/Downloads"}` : lister (autorisé par défaut) ;
//! 2. pour chaque fichier, `fs_move {"from": …, "to_dir": "~/Documents/<cat>"}`,
//!    qui exige `fs:<fichier>:move` et `fs:~/Documents/<cat>:write` (par
//!    défaut l'utilisateur approuve) ;
//! 3. terminer la tâche avec un bilan.
//!
//! Chaque appel porte une clé d'idempotence (`op`) déterministe : si l'agent
//! redémarre au milieu d'une tâche, il refait les mêmes appels et le cœur
//! rend les résultats déjà obtenus sans refaire les déplacements.
//!
//! Une tâche arrêtée par l'utilisateur arrête l'agent au fichier suivant.
//! Une tâche en pause, ou suspendue faute de budget, le fait attendre que
//! l'utilisateur la relance (reprise ou budget prolongé). L'agent n'interroge
//! pas le cœur en boucle : il dort sur `wait_events` (attente longue).
//!
//! C'est l'agent de démonstration « en code », sans modèle de langage.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use hubio_manifest::ComponentId;
use hubio_protocol::client::CoreClient;
use hubio_protocol::protocol::{Request, Seq, TaskId};
use serde_json::{Value, json};

pub const COMPONENT_ID: &str = "org.hubio.file-sorter";

pub struct Config {
    pub component: ComponentId,
    /// Dossier à ranger, sous `~`.
    pub source: String,
    /// Dossier de destination, sous `~`.
    pub destination: String,
    /// Durée maximale d'une attente longue (`wait_events`) avant de rappeler.
    pub poll: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            component: COMPONENT_ID.parse().expect("identifiant valide"),
            source: "~/Downloads".into(),
            destination: "~/Documents".into(),
            poll: Duration::from_secs(30),
        }
    }
}

/// Catégorie (nom du sous-dossier de destination) selon l'extension.
pub fn category(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => "PDF",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "bmp" => "Images",
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" => "Musique",
        "mp4" | "mkv" | "webm" | "mov" | "avi" => "Vidéos",
        "zip" | "tar" | "gz" | "tgz" | "xz" | "7z" | "rar" | "zst" => "Archives",
        "txt" | "md" | "odt" | "doc" | "docx" | "rtf" | "csv" | "ods" | "xls" | "xlsx" | "odp"
        | "ppt" | "pptx" => "Textes",
        _ => "Divers",
    }
}

/// Bilan d'une tâche.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Summary {
    pub moved: Vec<String>,
    pub refused: Vec<String>,
    pub failed: Vec<String>,
    /// Pourquoi l'agent s'est arrêté avant la fin, s'il s'est arrêté.
    pub stopped: Option<String>,
}

impl Summary {
    pub fn text(&self) -> String {
        let mut s = format!(
            "{} fichier(s) rangé(s), {} refusé(s), {} en échec",
            self.moved.len(),
            self.refused.len(),
            self.failed.len()
        );
        if let Some(why) = &self.stopped {
            s.push_str(&format!(" ; arrêt : {why}"));
        }
        s
    }
}

/// Issue d'un appel d'outil, une fois l'utilisateur passé par là.
enum Outcome {
    /// Exécuté : le contenu rendu par l'outil, ou son erreur.
    Done(Result<Value, String>),
    Denied(String),
}

pub struct Agent {
    client: CoreClient,
    config: Config,
    /// Dernier événement vu, pour l'attente longue.
    cursor: Seq,
}

impl Agent {
    pub fn new(client: CoreClient, config: Config) -> Self {
        Self {
            client,
            config,
            cursor: 0,
        }
    }

    fn call(&mut self, request: Request) -> anyhow::Result<Value> {
        let response = self.client.call(&request)?;
        if response.ok {
            Ok(response.result.unwrap_or(Value::Null))
        } else {
            anyhow::bail!(response.error.unwrap_or_else(|| "erreur inconnue".into()))
        }
    }

    fn me(&self) -> Option<ComponentId> {
        Some(self.config.component.clone())
    }

    /// Attend un événement de ses tâches (ou l'expiration de `poll`).
    fn wait(&mut self) -> anyhow::Result<Vec<Value>> {
        let events = self.call(Request::WaitEvents {
            component: self.me(),
            after: self.cursor,
            timeout_ms: u32::try_from(self.config.poll.as_millis()).unwrap_or(u32::MAX),
        })?;
        let events = events.as_array().cloned().unwrap_or_default();
        if let Some(last) = events.iter().filter_map(|e| e["seq"].as_u64()).max() {
            self.cursor = self.cursor.max(last);
        }
        Ok(events)
    }

    /// Vrai si la tâche attend l'utilisateur pour repartir (pause, budget).
    fn held(&mut self, task: TaskId) -> anyhow::Result<bool> {
        let tasks = self.call(Request::MyTasks {
            component: self.me(),
        })?;
        Ok(tasks
            .as_array()
            .into_iter()
            .flatten()
            .any(|t| t["id"] == task && (t["suspended"] == "paused" || t["suspended"] == "budget")))
    }

    /// Fait exécuter un outil par le cœur. Attend la réponse de l'utilisateur
    /// s'il le faut (puis rappelle avec le même `op`), et attend la relance
    /// d'une tâche en pause ou à court de budget.
    fn tool(
        &mut self,
        task: TaskId,
        op: String,
        name: &str,
        arguments: Value,
        reason: String,
    ) -> anyhow::Result<Outcome> {
        loop {
            let state = self.call(Request::CallTool {
                component: self.me(),
                task,
                op: op.clone(),
                name: name.into(),
                arguments: arguments.clone(),
                reason: reason.clone(),
            })?;
            let text = |key: &str| state[key].as_str().unwrap_or_default().to_owned();
            match state["status"].as_str() {
                Some("done") => {
                    let output = &state["output"];
                    let content = output["content"].as_str().unwrap_or_default();
                    return Ok(Outcome::Done(if output["is_error"] == true {
                        Err(content.to_owned())
                    } else {
                        Ok(serde_json::from_str(content).unwrap_or(Value::Null))
                    }));
                }
                Some("pending") => {
                    self.wait()?;
                }
                Some("denied") if is_hold(&text("reason")) => {
                    // Dormir jusqu'à la relance (ou l'arrêt, que l'appel
                    // suivant révélera).
                    while self.held(task)? {
                        self.wait()?;
                    }
                }
                Some("denied") => return Ok(Outcome::Denied(text("reason"))),
                Some("invalid") | Some("indeterminate") => {
                    return Ok(Outcome::Done(Err(text("message"))));
                }
                other => anyhow::bail!("réponse inattendue du cœur : {other:?}"),
            }
        }
    }

    /// Les tâches en cours confiées à cet agent.
    pub fn assigned_tasks(&mut self) -> anyhow::Result<Vec<TaskId>> {
        let tasks = self.call(Request::MyTasks {
            component: self.me(),
        })?;
        Ok(tasks
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["state"] == "running" || t["state"] == "suspended")
            .filter_map(|t| t["id"].as_u64())
            .collect())
    }

    /// Range les fichiers pour une tâche, puis la termine (sauf si elle a été arrêtée).
    pub fn run_task(&mut self, task: TaskId) -> anyhow::Result<Summary> {
        let mut summary = Summary::default();
        let source = self.config.source.clone();
        let listing = self.tool(
            task,
            format!("{task}.list"),
            "fs_list",
            json!({"dir": source}),
            format!("voir ce qu'il y a dans {source}"),
        )?;
        let files: Vec<String> = match listing {
            Outcome::Done(Ok(content)) => content["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|e| e["kind"] == "fichier")
                .filter_map(|e| e["name"].as_str().map(str::to_owned))
                .collect(),
            Outcome::Done(Err(e)) => anyhow::bail!("impossible de lister {source} : {e}"),
            Outcome::Denied(why) => {
                summary.stopped = Some(why);
                Vec::new()
            }
        };

        let mut seen = HashSet::new();
        for name in files {
            if !seen.insert(name.clone()) {
                continue;
            }
            let to_dir = format!("{}/{}", self.config.destination, category(Path::new(&name)));
            let outcome = self.tool(
                task,
                format!("{task}.move.{name}"),
                "fs_move",
                json!({"from": format!("{source}/{name}"), "to_dir": to_dir}),
                format!("ranger {name} dans {to_dir}/"),
            )?;
            match outcome {
                Outcome::Done(Ok(_)) => summary.moved.push(name),
                Outcome::Done(Err(_)) => summary.failed.push(name),
                Outcome::Denied(why) if is_stop(&why) => {
                    summary.stopped = Some(why);
                    break;
                }
                Outcome::Denied(_) => summary.refused.push(name),
            }
        }

        let cancelled = summary.stopped.as_deref() == Some("tâche arrêtée");
        if !cancelled {
            self.call(Request::CompleteTask {
                component: self.me(),
                task,
                summary: summary.text(),
            })?;
        }
        Ok(summary)
    }

    /// Boucle principale : traite les tâches confiées, une à la fois.
    pub fn serve(&mut self) -> anyhow::Result<()> {
        let mut handled = HashSet::new();
        loop {
            for task in self.assigned_tasks()? {
                if handled.insert(task) {
                    eprintln!("file-sorter : tâche {task}");
                    match self.run_task(task) {
                        Ok(summary) => eprintln!("file-sorter : tâche {task} : {}", summary.text()),
                        Err(e) => eprintln!("file-sorter : tâche {task} en erreur : {e}"),
                    }
                }
            }
            // Dort jusqu'à un événement : une nouvelle tâche, par exemple.
            self.wait()?;
        }
    }
}

/// Refus qui doivent arrêter la tâche plutôt que passer au fichier suivant.
fn is_stop(reason: &str) -> bool {
    reason == "tâche arrêtée"
}

/// Refus temporaires : la tâche attend l'utilisateur pour repartir.
fn is_hold(reason: &str) -> bool {
    reason == "tâche en pause" || reason.starts_with("budget de la tâche épuisé")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories() {
        assert_eq!(category(Path::new("a.PDF")), "PDF");
        assert_eq!(category(Path::new("photo.jpeg")), "Images");
        assert_eq!(category(Path::new("notes.md")), "Textes");
        assert_eq!(category(Path::new("sans-extension")), "Divers");
    }
}
