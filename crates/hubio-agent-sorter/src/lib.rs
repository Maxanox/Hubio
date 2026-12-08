//! L'agent de rangement (`org.hubio.file-sorter`).
//!
//! Il attend qu'on lui confie une tâche, puis range les fichiers de
//! `~/Downloads` dans `~/Documents/<catégorie>`. Il ne touche à rien sans
//! passer par le cœur :
//!
//! 1. lire un fichier : `fs:~/Downloads/<nom>:read` (autorisé par défaut) ;
//! 2. écrire dans une catégorie : `fs:~/Documents/<catégorie>:write`, demandé
//!    une fois par catégorie (l'utilisateur approuve par défaut) ;
//! 3. déplacer le fichier : `fs:~/Downloads/<nom>:move`, demandé pour chaque
//!    fichier (l'utilisateur approuve par défaut) ;
//! 4. rendre compte de chaque déplacement, puis terminer la tâche.
//!
//! Une tâche arrêtée par l'utilisateur arrête l'agent au fichier suivant.
//! Une tâche en pause, ou suspendue faute de budget, le fait attendre que
//! l'utilisateur la relance (reprise ou budget prolongé).
//!
//! L'agent n'interroge pas le cœur en boucle : il dort sur `wait_events`
//! (attente longue) jusqu'à ce qu'un événement de ses tâches arrive
//! (réponse de l'utilisateur, pause, reprise, arrêt, nouvelle tâche).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use hubio_manifest::{Capability, ComponentId};
use hubio_protocol::client::CoreClient;
use hubio_protocol::protocol::{Outcome, Request, RequestId, Seq, TaskId};
use serde_json::Value;

pub const COMPONENT_ID: &str = "org.hubio.file-sorter";

pub struct Config {
    pub component: ComponentId,
    /// Le dossier personnel ; `~` dans les capabilities le désigne.
    pub home: PathBuf,
    /// Relatif à `home`.
    pub source: PathBuf,
    /// Relatif à `home`.
    pub destination: PathBuf,
    /// Durée maximale d'une attente longue (`wait_events`) avant de rappeler.
    pub poll: Duration,
}

impl Config {
    pub fn new(home: impl Into<PathBuf>) -> Self {
        Self {
            component: COMPONENT_ID.parse().expect("identifiant valide"),
            home: home.into(),
            source: "Downloads".into(),
            destination: "Documents".into(),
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

enum Answer {
    Allowed(RequestId),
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

    /// Attend un événement de ses tâches (ou l'expiration de `poll`).
    fn wait(&mut self) -> anyhow::Result<Vec<Value>> {
        let events = self.call(Request::WaitEvents {
            component: Some(self.config.component.clone()),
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
            component: Some(self.config.component.clone()),
        })?;
        Ok(tasks
            .as_array()
            .into_iter()
            .flatten()
            .any(|t| t["id"] == task && (t["suspended"] == "paused" || t["suspended"] == "budget")))
    }

    fn call(&mut self, request: Request) -> anyhow::Result<Value> {
        let response = self.client.call(&request)?;
        if response.ok {
            Ok(response.result.unwrap_or(Value::Null))
        } else {
            anyhow::bail!(response.error.unwrap_or_else(|| "erreur inconnue".into()))
        }
    }

    /// Écrit un chemin sous le dossier personnel avec `~`, comme dans les manifestes.
    fn tilde(&self, relative: &Path) -> String {
        format!("~/{}", relative.display())
    }

    fn capability(&self, scope: String, action: &str) -> anyhow::Result<Capability> {
        Ok(Capability::new("fs", &scope, action)?)
    }

    /// Demande une capability et attend la réponse de l'utilisateur s'il le
    /// faut. Si la tâche est en pause ou à court de budget, attend qu'elle
    /// reparte, puis redemande.
    fn ask(
        &mut self,
        task: TaskId,
        capability: Capability,
        reason: String,
    ) -> anyhow::Result<Answer> {
        loop {
            let mut state = self.call(Request::RequestCapability {
                component: Some(self.config.component.clone()),
                task,
                capability: capability.clone(),
                reason: reason.clone(),
            })?;
            loop {
                let request = state["request"].as_u64().unwrap_or_default();
                match state["status"].as_str() {
                    Some("allowed") => return Ok(Answer::Allowed(request)),
                    Some("denied") if is_hold(state["reason"].as_str().unwrap_or("")) => break,
                    Some("denied") => {
                        return Ok(Answer::Denied(
                            state["reason"].as_str().unwrap_or("refusée").to_owned(),
                        ));
                    }
                    _ => {
                        self.wait()?;
                        state = self.call(Request::RequestStatus { request })?;
                    }
                }
            }
            // Dormir jusqu'à la reprise (ou l'arrêt, que la demande suivante
            // révélera).
            while self.held(task)? {
                self.wait()?;
            }
        }
    }

    fn report(
        &mut self,
        request: RequestId,
        outcome: Outcome,
        detail: String,
    ) -> anyhow::Result<()> {
        self.call(Request::Report {
            component: Some(self.config.component.clone()),
            request,
            outcome,
            detail,
        })?;
        Ok(())
    }

    /// Les tâches en cours confiées à cet agent.
    pub fn assigned_tasks(&mut self) -> anyhow::Result<Vec<TaskId>> {
        let tasks = self.call(Request::MyTasks {
            component: Some(self.config.component.clone()),
        })?;
        Ok(tasks
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["state"] == "running")
            .filter_map(|t| t["id"].as_u64())
            .collect())
    }

    /// Range les fichiers pour une tâche, puis la termine (sauf si elle a été arrêtée).
    pub fn run_task(&mut self, task: TaskId) -> anyhow::Result<Summary> {
        let source_dir = self.config.home.join(&self.config.source);
        let mut files: Vec<PathBuf> = std::fs::read_dir(&source_dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file())
            .filter(|p| {
                !p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with('.'))
            })
            .collect();
        files.sort();

        let mut summary = Summary::default();
        // Catégorie -> autorisée ou non (on ne redemande pas une catégorie refusée).
        let mut categories: HashMap<&'static str, bool> = HashMap::new();
        let mut seen = HashSet::new();

        for file in files {
            let name = file
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_owned();
            if !seen.insert(name.clone()) {
                continue;
            }
            let source_rel = self.config.source.join(&name);
            let cat = category(&file);
            let dest_rel = self.config.destination.join(cat);

            let read = self.capability(self.tilde(&source_rel), "read")?;
            if let Answer::Denied(why) = self.ask(task, read, format!("regarder {name}"))? {
                summary.stopped = Some(why);
                break;
            }

            let allowed = match categories.get(cat) {
                Some(allowed) => *allowed,
                None => {
                    let write = self.capability(self.tilde(&dest_rel), "write")?;
                    let reason = format!("ranger des fichiers dans {}", self.tilde(&dest_rel));
                    let answer = self.ask(task, write, reason)?;
                    if let Answer::Denied(why) = &answer
                        && is_stop(why)
                    {
                        summary.stopped = Some(why.clone());
                        break;
                    }
                    let allowed = matches!(answer, Answer::Allowed(_));
                    categories.insert(cat, allowed);
                    allowed
                }
            };
            if !allowed {
                summary.refused.push(name);
                continue;
            }

            let mv = self.capability(self.tilde(&source_rel), "move")?;
            let reason = format!("déplacer {name} vers {}/", self.tilde(&dest_rel));
            match self.ask(task, mv, reason)? {
                Answer::Denied(why) if is_stop(&why) => {
                    summary.stopped = Some(why);
                    break;
                }
                Answer::Denied(_) => summary.refused.push(name),
                Answer::Allowed(request) => {
                    let dest_dir = self.config.home.join(&dest_rel);
                    match move_file(&file, &dest_dir) {
                        Ok(target) => {
                            let detail = format!(
                                "{} → {}",
                                self.tilde(&source_rel),
                                self.tilde(
                                    target.strip_prefix(&self.config.home).unwrap_or(&target)
                                )
                            );
                            self.report(request, Outcome::Done, detail)?;
                            summary.moved.push(name);
                        }
                        Err(e) => {
                            self.report(request, Outcome::Failed, e.to_string())?;
                            summary.failed.push(name);
                        }
                    }
                }
            }
        }

        let cancelled = summary.stopped.as_deref() == Some("tâche arrêtée");
        if !cancelled {
            self.call(Request::CompleteTask {
                component: Some(self.config.component.clone()),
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

/// Déplace `file` dans `dir` (créé si besoin) sans écraser : `a.pdf` devient
/// `a (1).pdf` si le nom est pris.
fn move_file(file: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = file.file_name().unwrap_or_default();
    let mut target = dir.join(name);
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("fichier");
    let ext = file.extension().and_then(|e| e.to_str());
    let mut n = 1;
    while target.exists() {
        let candidate = match ext {
            Some(ext) => format!("{stem} ({n}).{ext}"),
            None => format!("{stem} ({n})"),
        };
        target = dir.join(candidate);
        n += 1;
    }
    if std::fs::rename(file, &target).is_err() {
        // Autre système de fichiers : copier puis supprimer.
        std::fs::copy(file, &target)?;
        std::fs::remove_file(file)?;
    }
    Ok(target)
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

    #[test]
    fn move_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.pdf");
        let dest = dir.path().join("PDF");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("a.pdf"), "ancien").unwrap();
        std::fs::write(&src, "nouveau").unwrap();
        let target = move_file(&src, &dest).unwrap();
        assert_eq!(target, dest.join("a (1).pdf"));
        assert_eq!(
            std::fs::read_to_string(dest.join("a.pdf")).unwrap(),
            "ancien"
        );
        assert!(!src.exists());
    }
}
