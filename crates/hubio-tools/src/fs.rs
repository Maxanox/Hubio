//! Outils de fichiers. Chacun fait une seule chose courte, et toutes les
//! écritures sont réversibles (rien n'est jamais écrasé ni supprimé).

use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    HomePath, Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, UndoEntry, parse,
    schema_of,
};

pub(crate) fn tools() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(FsList),
        Arc::new(FsStat),
        Arc::new(FsRead),
        Arc::new(FsSearch),
        Arc::new(FsMove),
        Arc::new(FsWrite),
        Arc::new(FsMkdir),
        Arc::new(FsTrash),
    ]
}

/// La corbeille de Hubio, dans la racine des données (cachée : `fs_list`
/// ne la montre pas). Une suppression y déplace le fichier.
pub const TRASH: &str = "~/.hubio/corbeille";

fn run(output: Value) -> ToolRun {
    ToolRun {
        output: output.to_string(),
        labels: Labels::default(),
        undo: None,
    }
}

fn kind(file_type: cap_std::fs::FileType) -> &'static str {
    if file_type.is_dir() {
        "dossier"
    } else if file_type.is_file() {
        "fichier"
    } else if file_type.is_symlink() {
        "lien"
    } else {
        "autre"
    }
}

// ---- fs_list ------------------------------------------------------------------

/// Liste le contenu d'un dossier (sans les fichiers cachés).
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    /// Folder to list, for example "~/Downloads".
    dir: String,
}

struct FsList;

impl Tool for FsList {
    fn name(&self) -> &'static str {
        "fs_list"
    }
    fn description(&self) -> &'static str {
        "Lists the files and folders in a folder, with their type and size. Hidden files (name starting with a dot) are left out."
    }
    fn input_schema(&self) -> Value {
        schema_of::<ListArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["list"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: ListArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.dir)?.capability("list")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: ListArgs = parse(args)?;
        let dir = HomePath::parse(&a.dir)?;
        let mut entries = Vec::new();
        for entry in ctx.home().read_dir(dir.relative())? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let meta = entry.metadata()?;
            entries.push(json!({"name": name, "kind": kind(meta.file_type()), "size": meta.len(), "modified_ms": modified_ms(&meta)}));
        }
        entries.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        Ok(run(json!({"dir": dir.tilde(), "entries": entries})))
    }
}

// ---- fs_stat ------------------------------------------------------------------

/// Donne le type et la taille d'un fichier ou d'un dossier.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StatArgs {
    /// File or folder, for example "~/Downloads/a.pdf".
    path: String,
}

struct FsStat;

impl Tool for FsStat {
    fn name(&self) -> &'static str {
        "fs_stat"
    }
    fn description(&self) -> &'static str {
        "Tells whether a path exists, its type (fichier for a file, dossier for a folder) and its size in bytes."
    }
    fn input_schema(&self) -> Value {
        schema_of::<StatArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["read"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: StatArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.path)?.capability("read")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: StatArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        Ok(run(match ctx.home().symlink_metadata(path.relative()) {
            Ok(meta) => {
                json!({"path": path.tilde(), "exists": true, "kind": kind(meta.file_type()), "size": meta.len(), "modified_ms": modified_ms(&meta)})
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                json!({"path": path.tilde(), "exists": false})
            }
            Err(e) => return Err(e.into()),
        }))
    }
}

// ---- fs_read ------------------------------------------------------------------

/// Lit un fichier texte, par morceaux.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    /// File to read, for example "~/Documents/notes.md".
    path: String,
    /// Start position, in bytes (0 by default).
    #[serde(default)]
    offset: u64,
    /// Number of bytes to read (8192 by default, 16384 at most).
    #[serde(default)]
    limit: Option<u64>,
}

struct FsRead;

impl Tool for FsRead {
    fn name(&self) -> &'static str {
        "fs_read"
    }
    fn description(&self) -> &'static str {
        "Reads the text content of a file, from offset and over limit bytes at most. For a long file, call again with a larger offset. PDF, Word (.docx), PowerPoint (.pptx) and LibreOffice files give their text. A picture (.png, .jpg, .gif, .webp, .bmp) is shown to you."
    }
    fn input_schema(&self) -> Value {
        schema_of::<ReadArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["read"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: ReadArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.path)?.capability("read")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: ReadArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        let limit = a.limit.unwrap_or(8192).min(crate::MAX_OUTPUT as u64);
        let mut file = ctx.home().open(path.relative())?;
        let size = file.metadata()?.len();
        if let Some(kind) = hubio_documents::kind(path.relative().to_str().unwrap_or_default()) {
            return read_document(file, kind, &path, a.offset, limit);
        }
        if hubio_documents::picture::is_picture(&path.tilde()) {
            // The core shows it with the next call to the model.
            return Ok(run(
                json!({"path": path.tilde(), "size": size, "picture": path.tilde()}),
            ));
        }
        file.seek(SeekFrom::Start(a.offset))?;
        let mut buf = Vec::new();
        file.take(limit).read_to_end(&mut buf)?;
        // Ne pas couper un caractère UTF-8 en deux : la suite le relira.
        if a.offset + (buf.len() as u64) < size
            && let Err(e) = std::str::from_utf8(&buf)
            && e.error_len().is_none()
            && e.valid_up_to() > 0
        {
            buf.truncate(e.valid_up_to());
        }
        let end = a.offset + buf.len() as u64;
        Ok(run(json!({
            "path": path.tilde(),
            "size": size,
            "offset": a.offset,
            "content": String::from_utf8_lossy(&buf),
            "next_offset": if end < size { Some(end) } else { None },
        })))
    }
}

/// The text of a PDF or an office document, by pieces like a text file:
/// `size` and the offsets are those of its text.
fn read_document(
    file: cap_std::fs::File,
    kind: hubio_documents::Kind,
    path: &HomePath,
    offset: u64,
    limit: u64,
) -> Result<ToolRun, ToolError> {
    let unread = |why: String| ToolError::Invalid(format!("{}: {why}", path.tilde()));
    let bytes = file.metadata()?.len();
    if bytes > hubio_documents::MAX_BYTES {
        return Err(unread("too large to be read".into()));
    }
    let mut buf = Vec::with_capacity(bytes as usize);
    file.take(hubio_documents::MAX_BYTES)
        .read_to_end(&mut buf)?;
    let text = hubio_documents::text(kind, buf, hubio_documents::MAX_TEXT)
        .map_err(|e| unread(e.to_string()))?;
    let start = text.ceil_char_boundary(usize::try_from(offset).unwrap_or(usize::MAX));
    let mut end = text.floor_char_boundary(start.saturating_add(limit as usize));
    if end <= start {
        // Always a character at least: reading on never stays in place.
        end = text.ceil_char_boundary(start + 1);
    }
    let mut out = json!({
        "path": path.tilde(),
        "size": text.len(),
        "offset": start,
        "content": text[start..end],
        "next_offset": (end < text.len()).then_some(end),
    });
    if text.trim().is_empty() {
        out["note"] = json!(
            "This document has no text of its own: it is probably made of pictures (a scan). \
             Say so: you have not read what it says."
        );
    }
    Ok(run(out))
}

// ---- fs_search ----------------------------------------------------------------

/// Cherche des fichiers par leur nom sous un dossier.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    /// Folder to search in, for example "~/Documents".
    dir: String,
    /// Text to find in the file name (case-insensitive).
    pattern: String,
}

struct FsSearch;

const SEARCH_DEPTH: usize = 4;
const SEARCH_RESULTS: usize = 200;

impl Tool for FsSearch {
    fn name(&self) -> &'static str {
        "fs_search"
    }
    fn description(&self) -> &'static str {
        "Searches, under a folder and 4 levels deep, for files whose name contains a text. Returns 200 results at most."
    }
    fn input_schema(&self) -> Value {
        schema_of::<SearchArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["read"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: SearchArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.dir)?.capability("read")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: SearchArgs = parse(args)?;
        let root = HomePath::parse(&a.dir)?;
        let needle = a.pattern.to_lowercase();
        let mut found = Vec::new();
        let mut stack = vec![(root.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            for entry in ctx.home().read_dir(dir.relative())? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let path = dir.join(&name)?;
                let file_type = entry.file_type()?;
                if file_type.is_dir() && depth + 1 < SEARCH_DEPTH {
                    stack.push((path.clone(), depth + 1));
                }
                if name.to_lowercase().contains(&needle) && found.len() < SEARCH_RESULTS {
                    found.push(json!({"path": path.tilde(), "kind": kind(file_type)}));
                }
            }
        }
        found.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        Ok(run(json!({"dir": root.tilde(), "matches": found})))
    }
}

// ---- fs_move ------------------------------------------------------------------

/// Déplace un fichier dans un dossier, sans jamais écraser.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MoveArgs {
    /// File to move, for example "~/Downloads/a.pdf".
    from: String,
    /// Destination folder, for example "~/Documents/PDF" (created if missing).
    to_dir: String,
}

struct FsMove;

impl FsMove {
    fn paths(args: &Value) -> Result<(HomePath, HomePath, String), ToolError> {
        let a: MoveArgs = parse(args)?;
        let from = HomePath::parse(&a.from)?;
        let to_dir = HomePath::parse(&a.to_dir)?;
        let name = from
            .file_name()
            .ok_or_else(|| ToolError::Invalid("from must point to a file".into()))?
            .to_owned();
        Ok((from, to_dir, name))
    }
}

impl Tool for FsMove {
    fn name(&self) -> &'static str {
        "fs_move"
    }
    fn description(&self) -> &'static str {
        "Moves a file into a folder (created if missing). Never overwrites: if the name is taken, the file becomes “name (1).ext”."
    }
    fn input_schema(&self) -> Value {
        schema_of::<MoveArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn reversible(&self) -> bool {
        true
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["move", "write"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let (from, to_dir, _) = Self::paths(args)?;
        Ok(vec![from.capability("move")?, to_dir.capability("write")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let (from, to_dir, name) = Self::paths(args)?;
        let home = ctx.home();
        if !home.symlink_metadata(from.relative())?.is_file() {
            return Err(ToolError::Failed(format!("{} is not a file", from.tilde())));
        }
        home.create_dir_all(to_dir.relative())?;
        let target = free_name(ctx, &to_dir, &name)?;
        home.rename(from.relative(), home, target.relative())?;
        let mut done = run(json!({"from": from.tilde(), "to": target.tilde()}));
        done.undo = Some(UndoEntry::MoveBack {
            from: target.tilde(),
            to: from.tilde(),
        });
        Ok(done)
    }
    fn already_done(&self, ctx: &ToolContext, args: &Value) -> Option<ToolRun> {
        // Source disparue : le déplacement a eu lieu avant le plantage.
        let (from, _, _) = Self::paths(args).ok()?;
        match ctx.home().symlink_metadata(from.relative()) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(run(
                json!({"from": from.tilde(), "to": null, "resumed": true}),
            )),
            _ => None,
        }
    }
}

/// `dir/name`, ou `dir/stem (n).ext` si le nom est pris.
fn free_name(ctx: &ToolContext, dir: &HomePath, name: &str) -> Result<HomePath, ToolError> {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, Some(ext)),
        _ => (name, None),
    };
    let mut candidate = dir.join(name)?;
    let mut n = 1;
    while ctx.home().symlink_metadata(candidate.relative()).is_ok() {
        let next = match ext {
            Some(ext) => format!("{stem} ({n}).{ext}"),
            None => format!("{stem} ({n})"),
        };
        candidate = dir.join(&next)?;
        n += 1;
    }
    Ok(candidate)
}

// ---- fs_write -----------------------------------------------------------------

/// Écrit un fichier texte neuf.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    /// File to create, for example "~/Documents/summary.md".
    path: String,
    /// Text content of the file.
    content: String,
}

struct FsWrite;

impl Tool for FsWrite {
    fn name(&self) -> &'static str {
        "fs_write"
    }
    fn description(&self) -> &'static str {
        "Creates a text file with the given content (and its folder if missing). Refuses to overwrite an existing file: pick another name."
    }
    fn input_schema(&self) -> Value {
        schema_of::<WriteArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn reversible(&self) -> bool {
        true
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["write"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: WriteArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.path)?.capability("write")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: WriteArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        // Le dossier est créé s'il manque (il reste en place à l'annulation).
        if let Some(parent) = path.relative().parent()
            && !parent.as_os_str().is_empty()
        {
            ctx.home().create_dir_all(parent)?;
        }
        let mut options = cap_std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        let mut file = ctx
            .home()
            .open_with(path.relative(), &options)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    ToolError::Failed(format!("{} already exists", path.tilde()))
                } else {
                    e.into()
                }
            })?;
        std::io::Write::write_all(&mut file, a.content.as_bytes())?;
        let mut done = run(json!({"path": path.tilde(), "size": a.content.len()}));
        done.undo = Some(UndoEntry::Remove { path: path.tilde() });
        Ok(done)
    }
}

// ---- fs_save (apps seulement) ---------------------------------------------------

/// Où `fs_save` garde la version précédente d'un fichier (une seule).
pub const VERSIONS: &str = "~/.hubio/versions";

/// Enregistre un fichier texte, en remplaçant son contenu s'il existe.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveArgs {
    /// File to save, for example "~/Documents/Docs/groceries.md".
    path: String,
    /// New text content of the file.
    content: String,
}

/// Le seul outil qui remplace un fichier existant. Il n'est **jamais** donné
/// aux agents (absent de [`crate::Registry::standard`]) : c'est l'outil d'une
/// app, qui enregistre ce que l'utilisateur vient de taper. La version
/// précédente est gardée dans [`VERSIONS`], et le remplacement est atomique
/// (fichier temporaire puis renommage).
pub(crate) struct FsSave;

impl Tool for FsSave {
    fn name(&self) -> &'static str {
        "fs_save"
    }
    fn description(&self) -> &'static str {
        "Saves a text file (creates it or replaces its content). The previous version is kept in ~/.hubio/versions. Apps only."
    }
    fn input_schema(&self) -> Value {
        schema_of::<SaveArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["write"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: SaveArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.path)?.capability("write")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: SaveArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        let name = path
            .file_name()
            .ok_or_else(|| ToolError::Invalid("path without a file name".into()))?;
        if path.tilde().starts_with("~/.hubio") {
            return Err(ToolError::Invalid(format!("{}: forbidden", path.tilde())));
        }
        let home = ctx.home();
        let parent = path.relative().parent().unwrap_or(std::path::Path::new(""));
        if !parent.as_os_str().is_empty() {
            home.create_dir_all(parent)?;
        }
        // La version précédente, s'il y en a une (un fichier, pas un lien).
        match home.symlink_metadata(path.relative()) {
            Ok(meta) if meta.is_file() => {
                let backup = HomePath::parse(VERSIONS)?.join(&path.tilde()[2..])?;
                if let Some(dir) = backup.relative().parent() {
                    home.create_dir_all(dir)?;
                }
                home.copy(path.relative(), home, backup.relative())?;
            }
            Ok(_) => {
                return Err(ToolError::Failed(format!("{} is not a file", path.tilde())));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let temp = parent.join(format!(".{name}.hubio-tmp"));
        {
            let mut options = cap_std::fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            let mut file = home.open_with(&temp, &options)?;
            std::io::Write::write_all(&mut file, a.content.as_bytes())?;
            file.sync_all()?;
        }
        home.rename(&temp, home, path.relative())?;
        Ok(run(json!({"path": path.tilde(), "size": a.content.len()})))
    }
}

// ---- fs_mkdir -----------------------------------------------------------------

/// Crée un dossier (et ses parents).
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MkdirArgs {
    /// Folder to create, for example "~/Documents/Invoices".
    path: String,
}

struct FsMkdir;

impl Tool for FsMkdir {
    fn name(&self) -> &'static str {
        "fs_mkdir"
    }
    fn description(&self) -> &'static str {
        "Creates a folder, and its parent folders if missing. No effect if it already exists."
    }
    fn input_schema(&self) -> Value {
        schema_of::<MkdirArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn reversible(&self) -> bool {
        true
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["write"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: MkdirArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.path)?.capability("write")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: MkdirArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        let existed = ctx.home().try_exists(path.relative())?;
        ctx.home().create_dir_all(path.relative())?;
        let mut done = run(json!({"path": path.tilde(), "created": !existed}));
        if !existed {
            done.undo = Some(UndoEntry::Remove { path: path.tilde() });
        }
        Ok(done)
    }
}

// ---- fs_trash -----------------------------------------------------------------

/// Met un fichier à la corbeille.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TrashArgs {
    /// File to move to the trash, for example "~/Downloads/old.zip".
    path: String,
}

struct FsTrash;

impl Tool for FsTrash {
    fn name(&self) -> &'static str {
        "fs_trash"
    }
    fn description(&self) -> &'static str {
        "Moves a file to Hubio's trash. Nothing is erased: the user can put everything back."
    }
    fn input_schema(&self) -> Value {
        schema_of::<TrashArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn reversible(&self) -> bool {
        true
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["delete"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: TrashArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.path)?.capability("delete")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: TrashArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        let trash = HomePath::parse(TRASH)?;
        if path.tilde() == "~" || path.tilde().starts_with("~/.hubio") {
            return Err(ToolError::Invalid(format!("{}: forbidden", path.tilde())));
        }
        let home = ctx.home();
        if !home.symlink_metadata(path.relative())?.is_file() {
            return Err(ToolError::Failed(format!("{} is not a file", path.tilde())));
        }
        home.create_dir_all(trash.relative())?;
        let name = path
            .file_name()
            .ok_or_else(|| ToolError::Invalid("path without a file name".into()))?;
        let target = free_name(ctx, &trash, name)?;
        home.rename(path.relative(), home, target.relative())?;
        let mut done = run(json!({"path": path.tilde(), "trashed": true}));
        done.undo = Some(UndoEntry::MoveBack {
            from: target.tilde(),
            to: path.tilde(),
        });
        Ok(done)
    }
    fn already_done(&self, ctx: &ToolContext, args: &Value) -> Option<ToolRun> {
        let a: TrashArgs = parse(args).ok()?;
        let path = HomePath::parse(&a.path).ok()?;
        match ctx.home().symlink_metadata(path.relative()) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(run(
                json!({"path": path.tilde(), "trashed": true, "resumed": true}),
            )),
            _ => None,
        }
    }
}

/// Défait une écriture. Ne détruit jamais rien : un emplacement repris
/// entre-temps fait échouer l'annulation, et un dossier n'est retiré que
/// s'il est vide.
pub fn undo(ctx: &ToolContext, entry: &UndoEntry) -> Result<String, ToolError> {
    let home = ctx.home();
    match entry {
        UndoEntry::MoveBack { from, to } => {
            let current = HomePath::parse(from)?;
            let original = HomePath::parse(to)?;
            if home.symlink_metadata(original.relative()).is_ok() {
                return Err(ToolError::Failed(format!(
                    "{to} exists again: {from} stays where it is"
                )));
            }
            if let Some(parent) = original.relative().parent()
                && !parent.as_os_str().is_empty()
            {
                home.create_dir_all(parent)?;
            }
            home.rename(current.relative(), home, original.relative())?;
            Ok(format!("{from} put back at {to}"))
        }
        UndoEntry::Remove { path } => {
            let p = HomePath::parse(path)?;
            let meta = match home.symlink_metadata(p.relative()) {
                Ok(meta) => meta,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(format!("{path} no longer exists"));
                }
                Err(e) => return Err(e.into()),
            };
            if meta.is_dir() {
                home.remove_dir(p.relative()).map_err(|e| {
                    ToolError::Failed(format!("{path} is not empty, left in place ({e})"))
                })?;
            } else {
                home.remove_file(p.relative())?;
            }
            Ok(format!("{path} removed"))
        }
        UndoEntry::Revert {
            path,
            before,
            after,
        } => crate::doc::revert(ctx, path, before, after),
        other => Err(ToolError::Failed(format!(
            "not a change to files: the core undoes it ({other:?})"
        ))),
    }
}

/// Le fichier qu'une écriture a créé a-t-il changé depuis `since_ms` ?
/// (l'utilisateur l'a modifié après l'agent). Un agent qui défait ses
/// changements le laisse alors en place. `false` si on ne peut pas le dire.
pub fn changed_since(ctx: &ToolContext, entry: &UndoEntry, since_ms: u64) -> bool {
    if matches!(entry, UndoEntry::Revert { .. }) {
        // Gardé par l'empreinte : `doc::revert` refuse de lui-même.
        return false;
    }
    let Some(path) = entry.created() else {
        return false;
    };
    let Ok(p) = HomePath::parse(path) else {
        return false;
    };
    let Ok(meta) = ctx.home().symlink_metadata(p.relative()) else {
        return false;
    };
    if meta.is_dir() {
        return false;
    }
    // Marge : l'heure de l'événement suit de peu l'écriture.
    modified_ms(&meta) > since_ms + 2_000
}

/// When it was last changed; 0 when the disk doesn't say.
fn modified_ms(meta: &cap_std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.into_std().duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Registry;

    fn setup() -> (tempfile::TempDir, ToolContext, Registry) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Downloads")).unwrap();
        std::fs::write(dir.path().join("Downloads/a.pdf"), "a").unwrap();
        std::fs::write(dir.path().join("Downloads/.cache"), "x").unwrap();
        let ctx = ToolContext::open(dir.path()).unwrap();
        (dir, ctx, Registry::standard())
    }

    fn call(r: &Registry, ctx: &ToolContext, name: &str, args: Value) -> Result<Value, ToolError> {
        r.validate(name, &args).map_err(ToolError::Invalid)?;
        let out = r.get(name).unwrap().run(ctx, &args)?;
        Ok(serde_json::from_str(&out.output).unwrap())
    }

    #[test]
    fn a_document_gives_its_words_by_pieces() {
        let (dir, ctx, r) = setup();
        let files =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../hubio-documents/tests/files");
        for name in ["invoice.pdf", "trip.docx"] {
            std::fs::copy(files.join(name), dir.path().join(name)).unwrap();
        }
        let out = call(&r, &ctx, "fs_read", json!({"path": "~/trip.docx"})).unwrap();
        assert!(out["content"].as_str().unwrap().contains("Été à Belém"));
        assert_eq!(out["next_offset"], Value::Null);
        // Put back together, the pieces are the whole text.
        let whole = call(&r, &ctx, "fs_read", json!({"path": "~/invoice.pdf"})).unwrap();
        let (mut at, mut text) = (0, String::new());
        loop {
            let v = call(
                &r,
                &ctx,
                "fs_read",
                json!({"path": "~/invoice.pdf", "offset": at, "limit": 50}),
            )
            .unwrap();
            text.push_str(v["content"].as_str().unwrap());
            match v["next_offset"].as_u64() {
                Some(next) => at = next,
                None => break,
            }
        }
        assert_eq!(whole["content"], text);
        assert!(text.contains("Total to pay before January 15: 1,045 EUR"));
        // Broken: an error, never made-up words.
        assert!(call(&r, &ctx, "fs_read", json!({"path": "~/Downloads/a.pdf"})).is_err());
    }

    #[test]
    fn save_is_for_apps_only_and_keeps_the_previous_version() {
        let (d, ctx, _) = setup();
        assert!(Registry::standard().get("fs_save").is_none());
        let r = Registry::for_apps();
        assert!(r.get("shell_exec").is_none() && r.get("task_delegate").is_none());
        let args = json!({"path": "~/Documents/Docs/a.md", "content": "un"});
        call(&r, &ctx, "fs_save", args).unwrap();
        let args = json!({"path": "~/Documents/Docs/a.md", "content": "deux"});
        call(&r, &ctx, "fs_save", args).unwrap();
        let read = |p: &str| std::fs::read_to_string(d.path().join(p)).unwrap();
        assert_eq!(read("Documents/Docs/a.md"), "deux");
        assert_eq!(read(".hubio/versions/Documents/Docs/a.md"), "un");
        // Pas de fichier temporaire oublié, et rien dans ~/.hubio.
        assert!(!d.path().join("Documents/Docs/.a.md.hubio-tmp").exists());
        let args = json!({"path": "~/.hubio/x", "content": ""});
        assert!(call(&r, &ctx, "fs_save", args).is_err());
    }

    #[test]
    fn read_never_splits_a_character() {
        let (d, ctx, r) = setup();
        std::fs::write(d.path().join("Downloads/e.txt"), "aé").unwrap();
        let args = json!({"path": "~/Downloads/e.txt", "limit": 2});
        let out = call(&r, &ctx, "fs_read", args).unwrap();
        assert_eq!(
            (out["content"].as_str(), out["next_offset"].as_u64()),
            (Some("a"), Some(1))
        );
        let args = json!({"path": "~/Downloads/e.txt", "offset": 1});
        let out = call(&r, &ctx, "fs_read", args).unwrap();
        assert_eq!(out["content"], "é");
    }

    #[test]
    fn list_hides_dotfiles() {
        let (_d, ctx, r) = setup();
        let out = call(&r, &ctx, "fs_list", json!({"dir": "~/Downloads"})).unwrap();
        let when = &out["entries"][0]["modified_ms"];
        assert!(when.as_u64().unwrap() > 1_600_000_000_000, "{out}");
        assert_eq!(
            out["entries"],
            json!([{"name": "a.pdf", "kind": "fichier", "size": 1, "modified_ms": when}])
        );
    }

    #[test]
    fn move_never_overwrites_and_can_be_undone() {
        let (d, ctx, r) = setup();
        std::fs::create_dir_all(d.path().join("Documents/PDF")).unwrap();
        std::fs::write(d.path().join("Documents/PDF/a.pdf"), "ancien").unwrap();
        let args = json!({"from": "~/Downloads/a.pdf", "to_dir": "~/Documents/PDF"});
        let tool = r.get("fs_move").unwrap();
        assert_eq!(
            tool.required(&args)
                .unwrap()
                .iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>(),
            ["fs:~/Downloads/a.pdf:move", "fs:~/Documents/PDF:write"]
        );
        let out = tool.run(&ctx, &args).unwrap();
        assert_eq!(
            out.undo,
            Some(UndoEntry::MoveBack {
                from: "~/Documents/PDF/a (1).pdf".into(),
                to: "~/Downloads/a.pdf".into()
            })
        );
        assert_eq!(
            std::fs::read_to_string(d.path().join("Documents/PDF/a.pdf")).unwrap(),
            "ancien"
        );
        assert!(d.path().join("Documents/PDF/a (1).pdf").is_file());
        // Rejouer après coup : le cœur sait que c'est fait.
        assert!(tool.already_done(&ctx, &args).is_some());
        assert!(tool.run(&ctx, &args).is_err());
    }

    #[test]
    fn cannot_escape_the_root() {
        let (d, ctx, r) = setup();
        // Un lien symbolique qui sort de la racine ne mène nulle part.
        std::os::unix::fs::symlink("/etc", d.path().join("Downloads/etc")).unwrap();
        assert!(
            call(
                &r,
                &ctx,
                "fs_read",
                json!({"path": "~/Downloads/etc/hostname"})
            )
            .is_err()
        );
        assert!(call(&r, &ctx, "fs_list", json!({"dir": "~/Downloads/etc"})).is_err());
        assert!(call(&r, &ctx, "fs_read", json!({"path": "~/../etc/hostname"})).is_err());
        assert!(call(&r, &ctx, "fs_read", json!({"path": "/etc/hostname"})).is_err());
    }

    #[test]
    fn write_read_search_mkdir() {
        let (_d, ctx, r) = setup();
        call(&r, &ctx, "fs_mkdir", json!({"path": "~/Documents/Docs"})).unwrap();
        call(
            &r,
            &ctx,
            "fs_write",
            json!({"path": "~/Documents/Docs/n.md", "content": "bonjour le monde"}),
        )
        .unwrap();
        assert!(
            call(
                &r,
                &ctx,
                "fs_write",
                json!({"path": "~/Documents/Docs/n.md", "content": "x"})
            )
            .is_err()
        );
        let out = call(
            &r,
            &ctx,
            "fs_read",
            json!({"path": "~/Documents/Docs/n.md", "offset": 8, "limit": 2}),
        )
        .unwrap();
        assert_eq!(out["content"], "le");
        assert_eq!(out["next_offset"], 10);
        let found = call(&r, &ctx, "fs_search", json!({"dir": "~", "pattern": "N.M"})).unwrap();
        assert_eq!(found["matches"][0]["path"], "~/Documents/Docs/n.md");
        let stat = call(&r, &ctx, "fs_stat", json!({"path": "~/nope"})).unwrap();
        assert_eq!(stat["exists"], false);
    }

    #[test]
    fn trash_then_undo_everything() {
        let (d, ctx, r) = setup();
        let moved = r
            .get("fs_move")
            .unwrap()
            .run(
                &ctx,
                &json!({"from": "~/Downloads/a.pdf", "to_dir": "~/Documents/PDF"}),
            )
            .unwrap();
        std::fs::write(d.path().join("Downloads/b.zip"), "b").unwrap();
        let trash = r.get("fs_trash").unwrap();
        assert_eq!(
            trash
                .required(&json!({"path": "~/Downloads/b.zip"}))
                .unwrap()[0]
                .to_string(),
            "fs:~/Downloads/b.zip:delete"
        );
        let trashed = trash
            .run(&ctx, &json!({"path": "~/Downloads/b.zip"}))
            .unwrap();
        assert!(d.path().join(".hubio/corbeille/b.zip").is_file());
        assert!(
            trash
                .run(&ctx, &json!({"path": "~/.hubio/corbeille/b.zip"}))
                .is_err()
        );
        // Dans l'ordre inverse.
        assert_eq!(
            undo(&ctx, trashed.undo.as_ref().unwrap()).unwrap(),
            "~/.hubio/corbeille/b.zip put back at ~/Downloads/b.zip"
        );
        undo(&ctx, moved.undo.as_ref().unwrap()).unwrap();
        assert!(d.path().join("Downloads/a.pdf").is_file());
        assert!(d.path().join("Downloads/b.zip").is_file());
        // Un dossier non vide n'est jamais retiré.
        std::fs::write(d.path().join("Documents/PDF/autre.pdf"), "x").unwrap();
        assert!(
            undo(
                &ctx,
                &UndoEntry::Remove {
                    path: "~/Documents/PDF".into()
                }
            )
            .is_err()
        );
    }
}
