//! Lire et modifier un document par morceaux : `doc_read` et `doc_edit`.
//!
//! Jusqu'ici un agent ne pouvait pas modifier un doc existante :
//! `fs_write` refuse d'écraser un fichier, et `fs_save` est réservé aux
//! apps. Réécrire tout le fichier serait dangereux (ce que l'utilisateur a
//! tapé entre la lecture et l'écriture serait perdu). Ces deux outils font
//! comme les apps « agent-native » (Claude Docs, Notion) :
//!
//! - **Lire un plan avec des identifiants.** Le document Markdown est
//!   découpé en blocs (titre, paragraphe, élément de liste, tableau, bloc de
//!   code, citation…). Chaque bloc a un identifiant court, calculé d'après
//!   son contenu (`b` + 6 chiffres hexadécimaux).
//! - **Écrire par petites opérations** : remplacer, insérer, supprimer un
//!   bloc, ou remplacer des mots cités exactement. Tout ou rien.
//! - **L'utilisateur gagne.** L'identifiant d'un bloc vient de son contenu :
//!   si l'utilisateur a touché ce bloc depuis la lecture, l'identifiant
//!   n'existe plus et l'écriture est refusée (l'agent relit). Ce qu'il a
//!   changé ailleurs reste en place, puisque seuls les blocs visés bougent.
//! - **Toujours défaisable.** Le contenu d'avant est gardé dans
//!   [`EDITS`] (nommé par son empreinte) ; `changes_undo` et le bouton
//!   « Undo changes » le remettent, seulement si le fichier n'a pas changé
//!   depuis l'écriture de l'agent ([`UndoEntry::Revert`]).
//!
//! Avec la base des documents du cœur ([`crate::doc_store`], décision 50),
//! les identifiants sont stables : un bloc modifié garde le sien, et la
//! garde « l'utilisateur gagne » vient de ce que la tâche a lu (un bloc
//! changé depuis sa lecture est refusé). Sans base (essais de ce crate),
//! l'identifiant est l'empreinte du texte du bloc.

use std::collections::BTreeMap;
use std::sync::Arc;

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    HomePath, Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, UndoEntry, parse,
    schema_of,
};

pub const READ_TOOL: &str = "doc_read";
pub const EDIT_TOOL: &str = "doc_edit";

/// Où `doc_edit` garde le contenu d'avant chaque écriture, nommé par son
/// empreinte (`<empreinte>.md`) : de quoi la défaire.
pub const EDITS: &str = "~/.hubio/versions/edits";

/// Un document plus gros n'est pas modifié par morceaux.
const MAX_DOC: usize = 1024 * 1024;
/// Ce que `doc_read` rend au plus d'un coup ; la suite avec `from`.
const READ_BUDGET: usize = 12 * 1024;
/// Opérations au plus par appel.
const MAX_EDITS: usize = 50;

pub(crate) fn tools() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(DocRead), Arc::new(DocEdit), Arc::new(DocExport)]
}

// ---- Empreintes -------------------------------------------------------------

/// FNV-1a sur 64 bits : une empreinte courte et stable, pas un secret.
fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// L'empreinte d'un contenu entier (16 chiffres hexadécimaux).
pub fn digest(text: &str) -> String {
    digest_bytes(text.as_bytes())
}

pub(crate) fn digest_bytes(bytes: &[u8]) -> String {
    format!("{:016x}", fnv(bytes))
}

/// The fingerprint of a file under `~`, the one an undo entry carries.
/// `None` when it can't be read, or is larger than a doc or a table.
pub fn file_digest(ctx: &ToolContext, path: &str) -> Option<String> {
    const MAX: u64 = 5 * 1024 * 1024;
    let path = HomePath::parse(path).ok()?;
    let meta = ctx.home().symlink_metadata(path.relative()).ok()?;
    if !meta.is_file() || meta.len() > MAX {
        return None;
    }
    Some(digest_bytes(&ctx.home().read(path.relative()).ok()?))
}

// ---- Blocs ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    FrontMatter,
    Heading(u8),
    Paragraph,
    Item,
    Quote,
    Table,
    Code,
    Math,
    Rule,
}

impl Kind {
    fn name(self) -> String {
        match self {
            Kind::FrontMatter => "front matter".into(),
            Kind::Heading(n) => format!("h{n}"),
            Kind::Paragraph => "paragraph".into(),
            Kind::Item => "item".into(),
            Kind::Quote => "quote".into(),
            Kind::Table => "table".into(),
            Kind::Code => "code".into(),
            Kind::Math => "math".into(),
            Kind::Rule => "rule".into(),
        }
    }
}

/// Un bloc : son texte tel qu'il est dans le fichier (lignes entières, fin
/// de ligne comprise) et les lignes vides qui le suivent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Block {
    pub kind: Kind,
    pub raw: String,
    pub sep: String,
    pub id: String,
    /// Pendant un `doc_edit` : sa place dans le document lu (`None` pour un
    /// bloc neuf ou modifié).
    pub orig: Option<usize>,
    /// The edit of the call that made it.
    pub edit: Option<usize>,
}

/// Un document découpé : `lead` (lignes vides du début) puis les blocs.
/// `lead` + chaque `raw` + `sep` redonne exactement le texte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Doc {
    pub lead: String,
    pub blocks: Vec<Block>,
}

fn blank(line: &str) -> bool {
    line.trim().is_empty()
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn heading_level(line: &str) -> Option<u8> {
    let t = line.trim_start_matches(' ');
    if indent(line) > 3 {
        return None;
    }
    let hashes = t.len() - t.trim_start_matches('#').len();
    let rest = &t[hashes..];
    ((1..=6).contains(&hashes) && (rest.trim().is_empty() || rest.starts_with([' ', '\t'])))
        .then_some(hashes as u8)
}

fn is_rule(line: &str) -> bool {
    if indent(line) > 3 {
        return false;
    }
    let t: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && ['-', '*', '_'].iter().any(|m| t.chars().all(|c| c == *m))
}

/// Un marqueur d'élément de liste (`- `, `* `, `+ `, `1. `, `2) `), à
/// n'importe quelle profondeur.
fn is_item(line: &str) -> bool {
    let t = line.trim_start_matches(' ');
    let rest = if let Some(r) = t.strip_prefix(['-', '*', '+']) {
        r
    } else {
        let digits = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits == 0 || digits > 9 {
            return false;
        }
        match t[digits..].strip_prefix(['.', ')']) {
            Some(r) => r,
            None => return false,
        }
    };
    rest.is_empty() || rest == "\n" || rest.starts_with([' ', '\t'])
}

fn fence(line: &str) -> Option<(char, usize)> {
    if indent(line) > 3 {
        return None;
    }
    let t = line.trim_start_matches(' ');
    for c in ['`', '~'] {
        let n = t.len() - t.trim_start_matches(c).len();
        if n >= 3 {
            return Some((c, n));
        }
    }
    None
}

/// Le soulignement d'un titre : `===` (niveau 1) ou `---` (niveau 2).
fn setext(line: &str) -> Option<u8> {
    if indent(line) > 3 {
        return None;
    }
    let t = line.trim();
    if !t.is_empty() && t.chars().all(|c| c == '=') {
        Some(1)
    } else if !t.is_empty() && t.chars().all(|c| c == '-') {
        Some(2)
    } else {
        None
    }
}

fn is_math(line: &str) -> bool {
    line.trim() == "$$"
}

fn is_table(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

fn is_quote(line: &str) -> bool {
    indent(line) <= 3 && line.trim_start().starts_with('>')
}

/// Une ligne qui commence un autre bloc (et donc termine un paragraphe).
fn starts_block(line: &str) -> bool {
    heading_level(line).is_some()
        || fence(line).is_some()
        || is_math(line)
        || is_quote(line)
        || is_table(line)
        || is_item(line)
        || is_rule(line)
}

impl Doc {
    pub(crate) fn parse(text: &str) -> Doc {
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let mut lead = String::new();
        let mut blocks: Vec<Block> = Vec::new();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            if blank(line) {
                match blocks.last_mut() {
                    Some(b) => b.sep.push_str(line),
                    None => lead.push_str(line),
                }
                i += 1;
                continue;
            }
            let start = i;
            let kind;
            if i == 0 && line.trim_end() == "---" {
                // Un en-tête YAML, s'il se ferme.
                match lines[1..]
                    .iter()
                    .position(|l| matches!(l.trim_end(), "---" | "..."))
                {
                    Some(end) => {
                        i = end + 2;
                        kind = Kind::FrontMatter;
                    }
                    None => {
                        i += 1;
                        kind = Kind::Rule;
                    }
                }
            } else if let Some(level) = heading_level(line) {
                i += 1;
                kind = Kind::Heading(level);
            } else if let Some((c, n)) = fence(line) {
                i += 1;
                while i < lines.len() {
                    let closing = fence(lines[i]).is_some_and(|(c2, n2)| {
                        c2 == c && n2 >= n && lines[i].trim().chars().all(|x| x == c)
                    });
                    i += 1;
                    if closing {
                        break;
                    }
                }
                kind = Kind::Code;
            } else if is_math(line) {
                i += 1;
                while i < lines.len() {
                    let closing = is_math(lines[i]);
                    i += 1;
                    if closing {
                        break;
                    }
                }
                kind = Kind::Math;
            } else if is_rule(line) && !is_item(line) {
                i += 1;
                kind = Kind::Rule;
            } else if is_table(line) {
                while i < lines.len() && is_table(lines[i]) {
                    i += 1;
                }
                kind = Kind::Table;
            } else if is_quote(line) {
                while i < lines.len() && is_quote(lines[i]) {
                    i += 1;
                }
                kind = Kind::Quote;
            } else if is_item(line) {
                // L'élément et ses lignes de suite : plus indentées que son
                // marqueur, ou collées sans ouvrir un autre bloc. Un élément
                // imbriqué est un bloc à lui.
                let base = indent(line);
                i += 1;
                while i < lines.len() {
                    let l = lines[i];
                    if blank(l) {
                        // Une ligne vide suivie d'une suite indentée (liste
                        // lâche) : la suite reste dans l'élément.
                        let mut j = i;
                        while j < lines.len() && blank(lines[j]) {
                            j += 1;
                        }
                        if j < lines.len() && indent(lines[j]) > base && !is_item(lines[j]) {
                            i = j + 1;
                            continue;
                        }
                        break;
                    }
                    if is_item(l) || (indent(l) <= base && starts_block(l)) {
                        break;
                    }
                    i += 1;
                }
                kind = Kind::Item;
            } else {
                i += 1;
                let mut k = Kind::Paragraph;
                while i < lines.len() && !blank(lines[i]) {
                    // Un titre souligné (`Titre` puis `====` ou `----`) :
                    // un seul bloc, jamais un paragraphe suivi d'un filet.
                    if let Some(level) = setext(lines[i]) {
                        i += 1;
                        k = Kind::Heading(level);
                        break;
                    }
                    if starts_block(lines[i]) {
                        break;
                    }
                    i += 1;
                }
                kind = k;
            }
            blocks.push(Block {
                kind,
                raw: lines[start..i].concat(),
                sep: String::new(),
                id: String::new(),
                orig: None,
                edit: None,
            });
        }
        let mut doc = Doc { lead, blocks };
        doc.number();
        doc
    }

    /// Donne à chaque bloc son identifiant : l'empreinte de son texte, puis
    /// `-2`, `-3`… pour un même texte répété.
    fn number(&mut self) {
        let mut seen = std::collections::BTreeMap::<String, usize>::new();
        for b in &mut self.blocks {
            let base = format!("b{:06x}", fnv(b.raw.trim_end().as_bytes()) & 0xff_ffff);
            let n = seen.entry(base.clone()).or_default();
            *n += 1;
            b.id = if *n == 1 { base } else { format!("{base}-{n}") };
        }
    }

    pub(crate) fn text(&self) -> String {
        let mut out = self.lead.clone();
        for b in &self.blocks {
            out.push_str(&b.raw);
            out.push_str(&b.sep);
        }
        out
    }

    /// Pose des identifiants venus de la base des documents.
    fn assign(&mut self, ids: Vec<String>) {
        for (b, id) in self.blocks.iter_mut().zip(ids) {
            b.id = id;
        }
    }

    /// La place, dans le document en cours de modification, du bloc que
    /// l'agent nomme : les identifiants sont ceux du document lu (`ids`),
    /// avant l'appel, même après d'autres opérations du même appel.
    fn slot(&self, ids: &[String], id: &str) -> Result<usize, ToolError> {
        let Some(at) = ids.iter().position(|i| i == id) else {
            return self.find(id);
        };
        self.blocks.iter().position(|b| b.orig == Some(at)).ok_or_else(|| {
            ToolError::Invalid(format!(
                "block {id} was already replaced, changed or deleted by an earlier edit in this call: edit each block once per call (ids are those of the document before the call). Nothing was written."
            ))
        })
    }

    fn find(&self, id: &str) -> Result<usize, ToolError> {
        self.blocks.iter().position(|b| b.id == id).ok_or_else(|| {
            ToolError::Invalid(format!(
                "block {id} is not in the document: it was changed since you read it, or the id is wrong. Read the document again (doc_read) and redo the edit on what stands now. Nothing was written."
            ))
        })
    }
}

/// Les lignes vides entre deux blocs : aucune entre deux éléments de liste
/// (sinon la liste devient lâche), une ailleurs.
fn gap(before: Kind, after: Kind) -> &'static str {
    if before == Kind::Item && after == Kind::Item {
        ""
    } else {
        "\n"
    }
}

/// Le Markdown d'un agent, découpé en blocs à insérer (fin de ligne finale
/// assurée, lignes vides du début et de la fin retirées).
fn new_blocks(markdown: &str) -> Result<Vec<Block>, ToolError> {
    // Le texte de l'agent en `\n`, comme le document en cours.
    let markdown = markdown.replace("\r\n", "\n");
    let trimmed = markdown.trim_matches('\n').trim_end();
    if trimmed.trim().is_empty() {
        return Err(ToolError::Invalid(
            "markdown is empty: to remove a block, use the delete op".into(),
        ));
    }
    // Les repères `<!-- id -->` de doc_read ne font pas partie du texte.
    let cleaned: String = format!("{trimmed}\n")
        .split_inclusive('\n')
        .filter(|l| !is_marker(l))
        .collect();
    if cleaned.trim().is_empty() {
        return Err(ToolError::Invalid(
            "markdown is empty once the <!-- id --> lines are removed".into(),
        ));
    }
    let mut doc = Doc::parse(&cleaned);
    if let Some(last) = doc.blocks.last()
        && !closed(last)
    {
        return Err(ToolError::Invalid(
                "markdown ends inside a code block or a $$ formula: close it (``` or $$), or it would swallow the rest of the document. Nothing was written.".into(),
            ));
    }
    if let Some(last) = doc.blocks.last_mut() {
        last.sep.clear();
    }
    Ok(doc.blocks)
}

/// Une ligne `<!-- b1a2b3c -->` (ou `-2`) telle que doc_read les écrit.
fn is_marker(line: &str) -> bool {
    let t = line.trim();
    let Some(inner) = t
        .strip_prefix("<!-- b")
        .and_then(|r| r.strip_suffix(" -->"))
    else {
        return false;
    };
    let (hex, dup) = inner.split_once('-').unwrap_or((inner, "2"));
    hex.len() == 6
        && hex.chars().all(|c| c.is_ascii_hexdigit())
        && !dup.is_empty()
        && dup.chars().all(|c| c.is_ascii_digit())
}

/// Un bloc de code ou une formule se ferme-t-il ?
fn closed(block: &Block) -> bool {
    let lines: Vec<&str> = block.raw.lines().collect();
    match block.kind {
        Kind::Code => {
            let Some((c, n)) = fence(lines[0]) else {
                return true;
            };
            lines.len() >= 2
                && fence(lines[lines.len() - 1]).is_some_and(|(c2, n2)| c2 == c && n2 >= n)
                && lines[lines.len() - 1].trim().chars().all(|x| x == c)
        }
        Kind::Math => lines.len() >= 2 && is_math(lines[lines.len() - 1]),
        _ => true,
    }
}

/// Place `new` entre les blocs `at - 1` et `at` (avant le bloc d'indice
/// `at`), en réglant les lignes vides de part et d'autre.
fn splice(doc: &mut Doc, at: usize, mut new: Vec<Block>) {
    let first = new[0].kind;
    let last = new[new.len() - 1].kind;
    let tail = (at == doc.blocks.len() && at > 0).then(|| doc.blocks[at - 1].sep.clone());
    if at > 0 {
        let prev = &mut doc.blocks[at - 1];
        if prev.sep.is_empty() || gap(prev.kind, first).is_empty() {
            prev.sep = gap(prev.kind, first).to_owned();
        }
    }
    if let Some(next) = doc.blocks.get(at) {
        new.last_mut().unwrap().sep = gap(last, next.kind).to_owned();
    } else if tail.is_some() {
        // À la fin : une ligne vide entre l'ancien dernier bloc et le
        // nouveau, rien après (les lignes vides de fin ne comptent pas).
        let prev = &mut doc.blocks[at - 1];
        prev.sep = gap(prev.kind, first).to_owned();
        new.last_mut().unwrap().sep = String::new();
    }
    doc.blocks.splice(at..at, new);
}

// ---- doc_read ---------------------------------------------------------------

/// Lit un document par blocs.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    /// The document, for example "~/Documents/Docs/Trip.md".
    path: String,
    /// "outline": one line per block (id, kind, first words), to find your
    /// way in a long document. "full" (default): every block in full, each
    /// after a line `<!-- id -->`.
    #[serde(default)]
    view: Option<String>,
    /// Start at this block id (from `next` of an earlier read).
    #[serde(default)]
    from: Option<String>,
}

fn preview(raw: &str) -> String {
    let flat = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut end = flat.len().min(90);
    while !flat.is_char_boundary(end) {
        end -= 1;
    }
    if end < flat.len() {
        format!("{}…", &flat[..end])
    } else {
        flat
    }
}

fn check_path(path: &HomePath) -> Result<(), ToolError> {
    let t = path.tilde();
    if t.starts_with("~/.hubio") {
        return Err(ToolError::Invalid(format!("{t}: forbidden")));
    }
    let ext = path
        .file_name()
        .and_then(|n| n.rsplit_once('.'))
        .map(|(_, e)| e.to_ascii_lowercase());
    if !matches!(ext.as_deref(), Some("md" | "markdown" | "txt")) {
        return Err(ToolError::Invalid(format!(
            "{t}: doc_read and doc_edit work on Markdown or text documents (.md, .markdown, .txt)"
        )));
    }
    Ok(())
}

/// Lit le document (un fichier ordinaire, pas un lien), en texte.
pub(crate) fn load(ctx: &ToolContext, path: &HomePath) -> Result<String, ToolError> {
    let meta = ctx.home().symlink_metadata(path.relative()).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ToolError::Failed(format!("{} does not exist", path.tilde()))
        } else {
            e.into()
        }
    })?;
    if !meta.is_file() {
        return Err(ToolError::Failed(format!("{} is not a file", path.tilde())));
    }
    if meta.len() as usize > MAX_DOC {
        return Err(ToolError::Failed(format!(
            "{} is too large to edit by blocks (over 1 MB)",
            path.tilde()
        )));
    }
    let bytes = ctx.home().read(path.relative())?;
    String::from_utf8(bytes)
        .map_err(|_| ToolError::Failed(format!("{} is not UTF-8 text", path.tilde())))
}

pub(crate) fn ok(output: Value) -> ToolRun {
    ToolRun {
        output: output.to_string(),
        labels: Labels::default(),
        undo: None,
    }
}

/// Le texte sur lequel on travaille : fins de ligne `\n`, et une fin de
/// ligne après la dernière (un bloc ajouté ne s'y colle pas).
pub(crate) fn normalize(text: &str) -> String {
    let mut work = text.replace("\r\n", "\n");
    if !work.is_empty() && !work.ends_with('\n') {
        work.push('\n');
    }
    work
}

pub(crate) fn store_error(e: anyhow::Error) -> ToolError {
    ToolError::Failed(format!("document store: {e:#}"))
}

/// Donne aux blocs leurs identifiants stables, si le cœur a une base des
/// documents (le fichier y est rapproché, ou y entre).
fn sync_ids(
    ctx: &ToolContext,
    path: &HomePath,
    work: &str,
    doc: &mut Doc,
) -> Result<bool, ToolError> {
    let Some(store) = ctx.docs() else {
        return Ok(false);
    };
    let blocks: Vec<(&str, &str)> = doc
        .blocks
        .iter()
        .map(|b| (b.raw.as_str(), b.sep.as_str()))
        .collect();
    match store.sync(
        &path.tilde(),
        work,
        &doc.lead,
        &blocks,
        crate::doc_store::Author::Import,
    ) {
        Ok(ids) => {
            doc.assign(ids);
            Ok(true)
        }
        // La base en panne (disque plein…) : on garde les identifiants
        // d'empreinte plutôt que de ne plus rien lire.
        Err(e) => {
            eprintln!("hubio-tools: {}", store_error(e));
            Ok(false)
        }
    }
}

/// Fait entrer un document dans la base des documents (ou l'y rapproche) :
/// l'import des docs au démarrage du cœur.
pub fn import(ctx: &ToolContext, path: &str) -> Result<(), ToolError> {
    let path = HomePath::parse(path)?;
    check_path(&path)?;
    let _held = ctx.docs().map(|s| s.hold(&path.tilde()));
    let work = normalize(&load(ctx, &path)?);
    let mut doc = Doc::parse(&work);
    sync_ids(ctx, &path, &work, &mut doc)?;
    Ok(())
}

struct DocRead;

impl Tool for DocRead {
    fn name(&self) -> &'static str {
        READ_TOOL
    }
    fn description(&self) -> &'static str {
        "Reads a Markdown document as blocks, each with a short id (headings, paragraphs, list items, tables, code). Use it before doc_edit: you can replace or delete only blocks you have read as they stand now. For a long document, start with view \"outline\"."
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
        doc_read(ctx, None, args)
    }
    fn run_for_task(
        &self,
        ctx: &ToolContext,
        task: u64,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        doc_read(ctx, Some(task), args)
    }
}

fn doc_read(ctx: &ToolContext, task: Option<u64>, args: &Value) -> Result<ToolRun, ToolError> {
    {
        let a: ReadArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        check_path(&path)?;
        let held = ctx.docs().map(|s| s.hold(&path.tilde()));
        let text = load(ctx, &path)?;
        let work = normalize(&text);
        let mut doc = Doc::parse(&work);
        let stable = sync_ids(ctx, &path, &work, &mut doc)?;
        drop(held);
        let outline = match a.view.as_deref() {
            None | Some("full") => false,
            Some("outline") => true,
            Some(other) => {
                return Err(ToolError::Invalid(format!(
                    "unknown view: {other}; \"full\" or \"outline\""
                )));
            }
        };
        let start = match &a.from {
            Some(id) => doc.find(id)?,
            None => 0,
        };
        let mut out = String::new();
        let mut next = None;
        let mut shown = 0;
        for b in &doc.blocks[start..] {
            let piece = if outline {
                format!("{}  {}  {}\n", b.id, b.kind.name(), preview(&b.raw))
            } else {
                format!("<!-- {} -->\n{}\n", b.id, b.raw.trim_end())
            };
            if !out.is_empty() && out.len() + piece.len() > READ_BUDGET {
                next = Some(b.id.clone());
                break;
            }
            out.push_str(&piece);
            shown += 1;
        }
        // Ce que la tâche a lu : elle pourra le remplacer ou le supprimer.
        if let (Some(store), Some(task), true) = (ctx.docs(), task, stable) {
            store.see(
                task,
                &path.tilde(),
                doc.blocks[start..start + shown]
                    .iter()
                    .map(|b| (b.id.as_str(), b.raw.as_str())),
            );
        }
        let mut result = json!({
            "path": path.tilde(),
            "rev": &digest(&text)[..8],
            "blocks": doc.blocks.len(),
            "view": if outline { "outline" } else { "full" },
            "content": out,
        });
        if let Some(n) = next {
            result["next"] = json!(n);
            result["note"] = json!("more blocks follow: call doc_read again with from = next");
        }
        Ok(ok(result))
    }
}

// ---- doc_edit ---------------------------------------------------------------

/// Une opération de `doc_edit`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Edit {
    /// Replace the block `id` with new Markdown (one block or several).
    Replace { id: String, markdown: String },
    /// Insert new Markdown after the block `after`, before the block
    /// `before`, or at `at` ("start" or "end"). Give one of them; none
    /// means the end. After a list item, the new block comes before that
    /// item's nested items.
    Insert {
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        before: Option<String>,
        #[serde(default)]
        at: Option<String>,
        markdown: String,
    },
    /// Remove the block `id`.
    Delete { id: String },
    /// Replace words: `find` must appear exactly once in the document, as
    /// it stands (quote enough words to be unique). For a small fix inside
    /// a block.
    ReplaceText {
        find: String,
        #[serde(rename = "with")]
        with_text: String,
    },
    /// Put a placeholder where you will write a long section (after,
    /// before or at, like insert): the user sees "Hubio is writing: <intent>"
    /// there while you work. Then replace it (its id is in `written`) with
    /// the section.
    Pending {
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        before: Option<String>,
        #[serde(default)]
        at: Option<String>,
        intent: String,
    },
}

/// Le début d'un bloc « en attente » : `<!-- hubio:pending intention -->`.
pub const PENDING: &str = "<!-- hubio:pending ";

/// Le bloc « en attente » d'une intention (une ligne, sans `--`).
fn pending_markdown(intent: &str) -> Result<String, ToolError> {
    let clean: String = intent
        .replace("--", "-")
        .replace(['\n', '\r', '<', '>'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let clean: String = clean.chars().take(120).collect();
    if clean.is_empty() {
        return Err(ToolError::Invalid("pending: intent is empty".into()));
    }
    Ok(format!("{PENDING}{clean} -->"))
}

/// L'intention d'un bloc « en attente », s'il en est un.
pub fn pending_intent(raw: &str) -> Option<&str> {
    raw.trim()
        .strip_prefix(PENDING)?
        .strip_suffix("-->")
        .map(str::trim)
}

/// Modifie un document par opérations, tout ou rien.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditArgs {
    /// The document, for example "~/Documents/Docs/Trip.md".
    path: String,
    /// The edits, applied in order. Block ids are those of your last
    /// doc_read, i.e. of the document before this call; edit each block
    /// once per call. New blocks get ids (the result lists them in
    /// `written`). Don't copy the `<!-- id -->` lines into markdown.
    edits: Vec<Edit>,
}

/// Applique une opération. `stable` : identifiants de la base des
/// documents (un bloc remplacé garde le sien, un bloc neuf n'en a pas
/// encore) ; sinon, empreintes du texte.
fn apply(doc: &mut Doc, ids: &[String], edit: &Edit, stable: bool) -> Result<(), ToolError> {
    let fresh = |mut blocks: Vec<Block>| {
        if stable {
            for b in &mut blocks {
                b.id.clear();
            }
        }
        blocks
    };
    match edit {
        Edit::Replace { id, markdown } => {
            let at = doc.slot(ids, id)?;
            let mut new = fresh(new_blocks(markdown)?);
            let old = doc.blocks.remove(at);
            if stable {
                new[0].id = old.id.clone();
            }
            let last = new.len() - 1;
            new[last].sep = match doc.blocks.get(at) {
                // Les lignes vides d'après restent, sauf entre deux éléments
                // de liste qui doivent rester collés.
                Some(next) => {
                    let wanted = gap(new[last].kind, next.kind);
                    if old.sep.is_empty() || wanted.is_empty() {
                        wanted.to_owned()
                    } else {
                        old.sep
                    }
                }
                None => old.sep,
            };
            if at > 0 {
                let prev = &mut doc.blocks[at - 1];
                if prev.sep.is_empty() && !gap(prev.kind, new[0].kind).is_empty() {
                    prev.sep = "\n".into();
                }
            }
            doc.blocks.splice(at..at, new);
        }
        Edit::Insert {
            after,
            before,
            at,
            markdown,
        } => {
            let given = [after.is_some(), before.is_some(), at.is_some()]
                .iter()
                .filter(|x| **x)
                .count();
            if given > 1 {
                return Err(ToolError::Invalid(
                    "insert: give only one of after, before or at".into(),
                ));
            }
            let index = match (after, before, at.as_deref()) {
                (Some(id), _, _) => doc.slot(ids, id)? + 1,
                (_, Some(id), _) => doc.slot(ids, id)?,
                (_, _, Some("start")) => 0,
                (_, _, None | Some("end")) => doc.blocks.len(),
                (_, _, Some(other)) => {
                    return Err(ToolError::Invalid(format!(
                        "insert: at is \"start\" or \"end\", not {other}"
                    )));
                }
            };
            // Après un en-tête YAML seulement, jamais avant.
            let index = if index == 0
                && doc
                    .blocks
                    .first()
                    .is_some_and(|b| b.kind == Kind::FrontMatter)
            {
                1
            } else {
                index
            };
            let new = fresh(new_blocks(markdown)?);
            if doc.blocks.is_empty() {
                doc.blocks = new;
                if let Some(last) = doc.blocks.last_mut() {
                    last.sep.clear();
                }
            } else {
                splice(doc, index, new);
            }
        }
        Edit::Delete { id } => {
            let at = doc.slot(ids, id)?;
            let old = doc.blocks.remove(at);
            if at > 0 {
                let next = doc.blocks.get(at).map(|b| b.kind);
                let prev = &mut doc.blocks[at - 1];
                prev.sep = match next {
                    Some(k) => {
                        if prev.sep.is_empty() && !gap(prev.kind, k).is_empty() {
                            old.sep
                        } else if gap(prev.kind, k).is_empty() {
                            String::new()
                        } else {
                            prev.sep.clone()
                        }
                    }
                    // Dernier bloc retiré : le précédent prend sa fin.
                    None => old.sep,
                };
                // Jamais deux blocs collés qui fusionneraient.
                if let Some(k) = next
                    && prev.sep.is_empty()
                    && !gap(prev.kind, k).is_empty()
                {
                    prev.sep = "\n".into();
                }
            }
        }
        Edit::Pending {
            after,
            before,
            at,
            intent,
        } => {
            let insert = Edit::Insert {
                after: after.clone(),
                before: before.clone(),
                at: at.clone(),
                markdown: pending_markdown(intent)?,
            };
            return apply(doc, ids, &insert, stable);
        }
        Edit::ReplaceText { find, with_text } => {
            if find.is_empty() {
                return Err(ToolError::Invalid("replace_text: find is empty".into()));
            }
            let text = doc.text();
            let count = text.matches(find.as_str()).count();
            if count == 0 {
                return Err(ToolError::Invalid(format!(
                    "replace_text: \"{}\" is not in the document as it stands (it may have changed since you read it). Read it again. Nothing was written.",
                    preview(find)
                )));
            }
            if count > 1 {
                return Err(ToolError::Invalid(format!(
                    "replace_text: \"{}\" appears {count} times: quote more words so it is unique. Nothing was written.",
                    preview(find)
                )));
            }
            // Les mots cités restent dans un seul bloc, qui devient neuf.
            let Some(at) = doc
                .blocks
                .iter()
                .position(|b| b.raw.contains(find.as_str()))
            else {
                return Err(ToolError::Invalid(
                    "replace_text: quote words inside one block, not across two. Nothing was written.".into(),
                ));
            };
            let block = &mut doc.blocks[at];
            let with_text = with_text.replace("\r\n", "\n");
            block.raw = block.raw.replacen(find.as_str(), &with_text, 1);
            if !block.raw.ends_with('\n') {
                block.raw.push('\n');
            }
            block.orig = None;
        }
    }
    Ok(())
}
/// Écrit `content` à la place du fichier, de façon atomique.
pub(crate) fn replace_file(
    ctx: &ToolContext,
    path: &HomePath,
    content: &str,
) -> Result<(), ToolError> {
    replace_bytes(ctx, path, content.as_bytes())
}

/// Remplace un fichier d'un coup (fichier temporaire puis renommage).
pub(crate) fn replace_bytes(
    ctx: &ToolContext,
    path: &HomePath,
    content: &[u8],
) -> Result<(), ToolError> {
    let home = ctx.home();
    let name = path
        .file_name()
        .ok_or_else(|| ToolError::Invalid("path without a file name".into()))?;
    let parent = path.relative().parent().unwrap_or(std::path::Path::new(""));
    let temp = parent.join(format!(".{name}.hubio-tmp"));
    {
        let mut options = cap_std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        let mut file = home.open_with(&temp, &options)?;
        std::io::Write::write_all(&mut file, content)?;
        file.sync_all()?;
    }
    home.rename(&temp, home, path.relative())?;
    Ok(())
}

/// Garde `content` dans [`EDITS`], nommé par son empreinte.
pub(crate) fn keep(ctx: &ToolContext, content: &str) -> Result<String, ToolError> {
    keep_bytes(ctx, content.as_bytes())
}

/// Comme [`keep`], pour un fichier qui n'est pas du texte (un classeur).
pub(crate) fn keep_bytes(ctx: &ToolContext, content: &[u8]) -> Result<String, ToolError> {
    let hash = digest_bytes(content);
    let backup = HomePath::parse(EDITS)?.join(&format!("{hash}.md"))?;
    let home = ctx.home();
    let same = home.read(backup.relative()).is_ok_and(|old| old == content);
    if !same {
        if let Some(dir) = backup.relative().parent() {
            home.create_dir_all(dir)?;
        }
        replace_bytes(ctx, &backup, content)?;
    } else if let Ok(f) = home.open_with(
        backup.relative(),
        cap_std::fs::OpenOptions::new().append(true),
    ) {
        // Copie déjà là : on la date d'aujourd'hui, pour que le nettoyage
        // (prune_edits) ne retire pas la copie d'un changement récent.
        let _ = f.into_std().set_modified(std::time::SystemTime::now());
    }
    Ok(hash)
}

struct DocEdit;

impl Tool for DocEdit {
    fn name(&self) -> &'static str {
        EDIT_TOOL
    }
    fn description(&self) -> &'static str {
        "Edits an existing Markdown document in place, by blocks: replace, insert or delete blocks (ids from doc_read), or replace exact words (replace_text). All edits land or none does. A block the user changed since your read is refused: read again and redo it on what stands. Only the blocks you name change; the user's other changes stay. A changed block keeps its id. Undoable."
    }
    fn input_schema(&self) -> Value {
        schema_of::<EditArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn reversible(&self) -> bool {
        true
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["read", "write"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: EditArgs = parse(args)?;
        // Lire aussi : le résultat (blocs écrits, refus d'une citation) dit
        // quelque chose de ce que le document contenait, et la tâche doit en
        // porter les étiquettes, comme après un doc_read.
        let path = HomePath::parse(&a.path)?;
        Ok(vec![path.capability("read")?, path.capability("write")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        doc_edit(ctx, None, args)
    }
    fn run_for_task(
        &self,
        ctx: &ToolContext,
        task: u64,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        doc_edit(ctx, Some(task), args)
    }
}

/// Une opération qui remplace ou supprime un bloc : la tâche doit l'avoir lu
/// tel qu'il est maintenant (la base des documents le sait).
fn targets(edit: &Edit) -> Option<&str> {
    match edit {
        Edit::Replace { id, .. } | Edit::Delete { id } => Some(id),
        _ => None,
    }
}

fn doc_edit(ctx: &ToolContext, task: Option<u64>, args: &Value) -> Result<ToolRun, ToolError> {
    let a: EditArgs = parse(args)?;
    edit_doc(ctx, &a.path, &a.edits, Mode::Agent(task), false)
}

/// Qui écrit : l'agent d'une tâche (garde : ce que la tâche a lu), ou une
/// app pour l'utilisateur (garde : l'empreinte de chaque bloc tel que l'app
/// l'a montré, `base`).
enum Mode {
    Agent(Option<u64>),
    App {
        bases: std::collections::BTreeMap<String, String>,
        /// Line by line, while the user writes.
        typing: bool,
    },
}

/// Why this `doc_edit` would be refused as things stand: said before the user
/// is asked to allow it, not after. Writes nothing.
pub fn edit_refused(ctx: &ToolContext, task: u64, args: &Value) -> Option<String> {
    let a: EditArgs = parse(args).ok()?;
    edit_doc(ctx, &a.path, &a.edits, Mode::Agent(Some(task)), true)
        .err()
        .map(|e| e.to_string())
}

fn edit_doc(
    ctx: &ToolContext,
    path: &str,
    edits: &[Edit],
    mode: Mode,
    dry: bool,
) -> Result<ToolRun, ToolError> {
    let task = match &mode {
        Mode::Agent(t) => *t,
        Mode::App { .. } => None,
    };
    let path = HomePath::parse(path)?;
    check_path(&path)?;
    if edits.is_empty() {
        return Err(ToolError::Invalid("edits is empty".into()));
    }
    if edits.len() > MAX_EDITS {
        return Err(ToolError::Invalid(format!(
            "at most {MAX_EDITS} edits per call"
        )));
    }
    // Relecture, écriture du fichier et base : d'un seul tenant.
    let _held = ctx.docs().map(|s| s.hold(&path.tilde()));
    let before = load(ctx, &path)?;
    // Les fins de ligne Windows : on travaille en `\n`, on les remet.
    let crlf = before.contains("\r\n");
    let work = normalize(&before);
    let mut doc = Doc::parse(&work);
    let stable = sync_ids(ctx, &path, &work, &mut doc)?;
    let tilde = path.tilde();
    // L'utilisateur gagne : un bloc que la tâche n'a pas lu tel qu'il est
    // maintenant n'est ni remplacé ni supprimé.
    let seen = match (ctx.docs(), task) {
        _ if let Mode::App { bases, .. } = &mode => Some(bases.clone()),
        (Some(store), Some(t)) if stable => Some(store.seen(t, &tilde).unwrap_or_default()),
        // Sans tâche, rien n'a été lu : ni remplacement ni suppression.
        (Some(_), None) if stable => Some(Default::default()),
        _ => None,
    };
    if let Some(seen) = &seen {
        for (n, edit) in edits.iter().enumerate() {
            let Some(id) = targets(edit) else { continue };
            let Some(block) = doc.blocks.iter().find(|b| b.id == id) else {
                continue; // `slot` le dira.
            };
            match seen.get(id) {
                None => {
                    return Err(ToolError::Invalid(format!(
                        "edit {n}: you have not read block {id} in this thread: read the document first (doc_read). Nothing was written."
                    )));
                }
                Some(d) if *d != crate::doc_store::block_digest(&block.raw) => {
                    return Err(ToolError::Invalid(format!(
                        "edit {n}: block {id} was changed since you read it (now: \"{}\"). Read the document again (doc_read) and redo the edit on what stands now. Nothing was written.",
                        preview(&block.raw)
                    )));
                }
                Some(_) => {}
            }
        }
    }
    // Les identifiants nommés dans l'appel sont ceux du document lu.
    let ids: Vec<String> = doc.blocks.iter().map(|b| b.id.clone()).collect();
    let before_raws: std::collections::BTreeMap<String, String> = doc
        .blocks
        .iter()
        .map(|b| (b.id.clone(), b.raw.clone()))
        .collect();
    for (i, b) in doc.blocks.iter_mut().enumerate() {
        b.orig = Some(i);
    }
    for (n, edit) in edits.iter().enumerate() {
        apply(&mut doc, &ids, edit, stable).map_err(|e| match e {
            ToolError::Invalid(m) => ToolError::Invalid(format!("edit {n}: {m}")),
            other => other,
        })?;
        for b in doc.blocks.iter_mut().filter(|b| b.orig.is_none()) {
            b.edit.get_or_insert(n);
        }
    }
    let mut after = doc.text();
    if !after.is_empty() && !after.ends_with('\n') {
        after.push('\n');
    }
    if after == work {
        return Ok(ok(
            json!({"path": tilde, "changed": false, "rev": &digest(&before)[..8]}),
        ));
    }
    // Garde-fou : chaque bloc que l'agent n'a pas nommé doit se
    // retrouver tel quel, dans le même ordre. Sinon une écriture le
    // fusionnerait avec un voisin ou l'avalerait (bloc de code ouvert).
    let mut reparsed = Doc::parse(&after);
    {
        let mut rest = reparsed.blocks.iter();
        for kept in doc.blocks.iter().filter(|b| b.orig.is_some()) {
            if !rest.any(|b| b.raw.trim_end() == kept.raw.trim_end()) {
                return Err(ToolError::Invalid(format!(
                    "this edit would merge into or swallow the block \"{}\" that you did not name (check blank lines and closed code blocks in your markdown). Nothing was written.",
                    preview(&kept.raw)
                )));
            }
        }
    }
    let lf = after.clone();
    if crlf {
        after = after.replace('\n', "\r\n");
    }
    if after.len() > MAX_DOC {
        return Err(ToolError::Invalid("the document would be over 1 MB".into()));
    }
    // Relire juste avant d'écrire : si l'utilisateur a enregistré entre
    // la lecture et maintenant, on ne l'écrase pas.
    if load(ctx, &path)? != before {
        return Err(ToolError::Failed(
            "the document changed while editing: read it again and redo the edit".into(),
        ));
    }
    if dry {
        return Ok(ok(json!({"path": tilde, "changed": true})));
    }
    // La version d'avant, pour défaire : seulement pour un agent (une app
    // défait elle-même ; la base garde ses versions).
    let before_hash = match &mode {
        Mode::Agent(_) => Some(keep(ctx, &before)?),
        Mode::App { .. } => None,
    };
    replace_file(ctx, &path, &after)?;
    // Les identifiants du texte écrit : ceux des blocs tels que les
    // opérations les ont laissés, rapprochés du texte relu.
    if let (Some(store), true) = (ctx.docs(), stable) {
        let old: Vec<(String, String)> = doc
            .blocks
            .iter()
            .map(|b| (b.id.clone(), b.raw.clone()))
            .collect();
        let raws: Vec<&str> = reparsed.blocks.iter().map(|b| b.raw.as_str()).collect();
        let kept: Vec<Option<String>> = crate::doc_store::reconcile(&old, &raws)
            .into_iter()
            .map(|k| k.filter(|id| !id.is_empty()))
            .collect();
        let pairs: Vec<(&str, &str)> = reparsed
            .blocks
            .iter()
            .map(|b| (b.raw.as_str(), b.sep.as_str()))
            .collect();
        let author = match &mode {
            Mode::App { typing: true, .. } => crate::doc_store::Author::Writing,
            Mode::App { .. } => crate::doc_store::Author::User,
            Mode::Agent(t) => crate::doc_store::Author::Task(t.unwrap_or_default()),
        };
        match store.commit(&tilde, &lf, &reparsed.lead, &pairs, kept, author) {
            Ok(ids) => reparsed.assign(ids),
            // Le fichier est écrit : la prochaine lecture le rapprochera.
            // Les identifiants rendus ne vaudraient rien : la tâche relira.
            Err(e) => {
                eprintln!("hubio-tools: document store not updated for {tilde}: {e:#}");
                if let Some(t) = task {
                    store.set_seen(t, &tilde, Default::default());
                }
                let mut done = ok(json!({
                    "path": tilde,
                    "changed": true,
                    "rev": &digest(&after)[..8],
                    "note": "written, but the block ids could not be saved: read the document again before other edits",
                }));
                done.undo = before_hash.map(|before| UndoEntry::Revert {
                    path: path.tilde(),
                    before,
                    after: digest(&after),
                });
                return Ok(done);
            }
        }
    }
    let new = reparsed;
    let written: Vec<&Block> = new
        .blocks
        .iter()
        .filter(|b| {
            before_raws
                .get(&b.id)
                .is_none_or(|raw| raw.trim_end() != b.raw.trim_end())
        })
        .collect();
    // La tâche connaît ce qu'elle vient d'écrire, et garde ce qu'elle avait
    // lu et qui n'a pas bougé.
    let created: std::collections::BTreeSet<&str> = doc
        .blocks
        .iter()
        .filter(|b| stable && b.id.is_empty())
        .map(|b| b.raw.trim_end())
        .collect();
    if let (Some(store), Some(t), Some(seen), true) = (ctx.docs(), task, &seen, stable) {
        let mut known = std::collections::BTreeMap::new();
        for b in &new.blocks {
            let d = crate::doc_store::block_digest(&b.raw);
            // Un bloc écrit compte comme lu s'il est neuf, ou si la tâche
            // l'avait lu tel qu'il était : un replace_text sur un bloc
            // jamais lu, ou changé depuis, ne vaut pas lecture.
            // Un bloc sans ancien identifiant n'est « neuf » que si les
            // opérations l'ont créé (pas la moitié d'un bloc coupé en deux).
            let read_before = match before_raws.get(&b.id) {
                Some(raw) => seen.get(&b.id) == Some(&crate::doc_store::block_digest(raw)),
                None => created.contains(b.raw.trim_end()),
            };
            let is_written = written.iter().any(|w| w.id == b.id);
            if (is_written && read_before) || (!is_written && seen.get(&b.id) == Some(&d)) {
                known.insert(b.id.clone(), d);
            }
        }
        store.set_seen(t, &tilde, known);
    }
    let written: Vec<Value> = written
        .iter()
        .map(|b| json!({"id": b.id, "kind": b.kind.name(), "text": preview(&b.raw)}))
        .collect();
    let mut result = json!({
        "path": tilde,
        "changed": true,
        "rev": &digest(&after)[..8],
        "blocks": new.blocks.len(),
        "written": written,
    });
    if let Mode::App { .. } = &mode {
        result["edits"] = json!(made_by(&doc, &new, edits.len()));
    }
    let mut done = ok(result);
    done.undo = before_hash.map(|before| UndoEntry::Revert {
        path: path.tilde(),
        before,
        after: digest(&after),
    });
    Ok(done)
}

/// The blocks that each edit left, in order, with their fingerprint: what an
/// app needs to go on from what it wrote, and from nothing another wrote since.
/// Empty for all when the text didn't parse back to the same blocks.
fn made_by(doc: &Doc, new: &Doc, edits: usize) -> Vec<Vec<Value>> {
    let mut made = vec![Vec::new(); edits];
    let same = doc.blocks.len() == new.blocks.len()
        && doc
            .blocks
            .iter()
            .zip(&new.blocks)
            .all(|(a, b)| a.raw.trim_end() == b.raw.trim_end());
    if same {
        for (a, b) in doc.blocks.iter().zip(&new.blocks) {
            if let Some(blocks) = a.edit.and_then(|n| made.get_mut(n)) {
                blocks.push(json!({"id": b.id, "base": crate::doc_store::block_digest(&b.raw)}));
            }
        }
    }
    made
}

// ---- Pour les apps : doc_blocks et doc_save ---------------------------------

pub const BLOCKS_TOOL: &str = "doc_blocks";
pub const SAVE_TOOL: &str = "doc_save";
pub const VERSIONS_TOOL: &str = "doc_versions";

/// Les outils de documents des apps (Docs) : lire les blocs avec qui les a
/// changés, écrire par blocs pour l'utilisateur.
pub(crate) fn app_tools() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(DocBlocks),
        Arc::new(DocSave),
        Arc::new(DocVersions),
        Arc::new(DocExport),
    ]
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BlocksArgs {
    path: String,
    /// The version the user last saw: blocks an agent changed since then
    /// come with their text at that version (`before`), and the blocks an
    /// agent removed since come in `removed`.
    #[serde(default)]
    since: Option<i64>,
}

struct DocBlocks;

impl Tool for DocBlocks {
    fn name(&self) -> &'static str {
        BLOCKS_TOOL
    }
    fn description(&self) -> &'static str {
        "For apps: the document's blocks with their stable ids, Markdown, fingerprint (base for doc_save), and who changed each last."
    }
    fn input_schema(&self) -> Value {
        schema_of::<BlocksArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["read"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: BlocksArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.path)?.capability("read")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: BlocksArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        check_path(&path)?;
        let tilde = path.tilde();
        let held = ctx.docs().map(|s| s.hold(&tilde));
        let work = normalize(&load(ctx, &path)?);
        let mut doc = Doc::parse(&work);
        let stable = sync_ids(ctx, &path, &work, &mut doc)?;
        // Qui a changé chaque bloc en dernier (sans base : on ne sait pas),
        // lu sous la même réserve que les blocs.
        let by = match (ctx.docs(), stable) {
            (Some(store), true) => store.blocks(&tilde).map_err(store_error)?,
            _ => None,
        };
        let rev = by.as_ref().map_or(0, |(rev, _)| *rev);
        // Ce que l'utilisateur avait vu, si un agent a écrit depuis.
        let past = match (ctx.docs(), &by, a.since) {
            (Some(store), Some(_), Some(since)) if since >= 0 && since < rev => store
                .since(&tilde, since)
                .map_err(store_error)?
                .filter(|p| p.later.iter().any(|v| v.author == "agent")),
            _ => None,
        };
        drop(held);
        let changes = past.as_ref().map(|p| changes_since(&doc, p));
        let times: BTreeMap<i64, u64> = past
            .as_ref()
            .map(|p| p.later.iter().map(|v| (v.rev, v.ts_ms)).collect())
            .unwrap_or_default();
        let blocks: Vec<Value> = doc
            .blocks
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let mut v = json!({
                    "id": b.id,
                    "kind": b.kind.name(),
                    "markdown": b.raw.trim_end(),
                    "base": crate::doc_store::block_digest(&b.raw),
                });
                if let Some(stored) = by.as_ref().and_then(|(_, list)| list.get(i))
                    && stored.id == b.id
                {
                    v["rev"] = json!(stored.rev);
                    v["by"] = json!(stored.author);
                    if let Some(t) = stored.task {
                        v["task"] = json!(t);
                    }
                    if let Some(at) = times.get(&stored.rev) {
                        v["at"] = json!(at);
                    }
                    if stored.author == "agent" {
                        match changes.as_ref().and_then(|c| c.blocks.get(&b.id)) {
                            Some(Some(before)) => {
                                v["change"] = json!("edited");
                                v["before"] = json!(before);
                            }
                            Some(None) => v["change"] = json!("added"),
                            None => {}
                        }
                    }
                }
                if let Some(intent) = pending_intent(&b.raw) {
                    v["pending"] = json!(intent);
                }
                v
            })
            .collect();
        let mut out = json!({"path": tilde, "rev": rev, "stable": stable, "blocks": blocks});
        if let Some(c) = changes {
            out["removed"] = json!(c.removed);
        }
        Ok(ok(out))
    }
}

/// Ce que les agents ont changé depuis une version : chaque bloc qu'un
/// agent a écrit (`None`) ou retouché (son texte d'avant, `Some`) ; et les
/// blocs qu'un agent a retirés, dans l'ordre du document, avec le bloc
/// d'aujourd'hui après lequel ils étaient. Les versions sont suivies une à
/// une : ce que l'utilisateur a changé lui-même entre-temps n'est jamais
/// montré comme le fait d'un agent (son texte devient le point de départ).
struct Changes {
    blocks: BTreeMap<String, Option<String>>,
    removed: Vec<Value>,
}

fn changes_since(doc: &Doc, past: &crate::doc_store::Since) -> Changes {
    let now: Vec<(String, String)> = doc
        .blocks
        .iter()
        .map(|b| (b.id.clone(), b.raw.clone()))
        .collect();
    let (blocks, gone) = crate::doc_store::changes_since(&now, past, |text| {
        Doc::parse(&normalize(text))
            .blocks
            .into_iter()
            .map(|b| b.raw)
            .collect()
    });
    let removed = gone
        .into_iter()
        .map(|(after, raw)| json!({"after": after, "markdown": raw}))
        .collect();
    Changes { blocks, removed }
}

/// Une opération d'une app : comme `doc_edit`, avec l'empreinte (`base`)
/// du bloc tel que l'app l'a montré, pour ne pas écraser un changement
/// arrivé entre-temps (un agent, une autre fenêtre).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum AppEdit {
    Replace {
        id: String,
        base: String,
        markdown: String,
    },
    Insert {
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        before: Option<String>,
        #[serde(default)]
        at: Option<String>,
        markdown: String,
    },
    Delete {
        id: String,
        base: String,
    },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveArgs {
    path: String,
    edits: Vec<AppEdit>,
    /// The user is writing, and this is one of many saves: those of a few
    /// minutes count as one version in the history.
    #[serde(default)]
    typing: bool,
}

struct DocSave;

impl Tool for DocSave {
    fn name(&self) -> &'static str {
        SAVE_TOOL
    }
    fn description(&self) -> &'static str {
        "For apps: edits a document by blocks for the user (replace, insert, delete), each replaced or deleted block guarded by its fingerprint from doc_blocks."
    }
    fn input_schema(&self) -> Value {
        schema_of::<SaveArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["read", "write"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: SaveArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        Ok(vec![path.capability("read")?, path.capability("write")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: SaveArgs = parse(args)?;
        let mut bases = std::collections::BTreeMap::new();
        let edits: Vec<Edit> = a
            .edits
            .into_iter()
            .map(|e| match e {
                AppEdit::Replace { id, base, markdown } => {
                    bases.insert(id.clone(), base);
                    Edit::Replace { id, markdown }
                }
                AppEdit::Insert {
                    after,
                    before,
                    at,
                    markdown,
                } => Edit::Insert {
                    after,
                    before,
                    at,
                    markdown,
                },
                AppEdit::Delete { id, base } => {
                    bases.insert(id.clone(), base);
                    Edit::Delete { id }
                }
            })
            .collect();
        let mut run = edit_doc(
            ctx,
            &a.path,
            &edits,
            Mode::App {
                bases,
                typing: a.typing,
            },
            false,
        )?;
        // L'utilisateur défait dans son app, pas par « Undo changes ».
        run.undo = None;
        Ok(run)
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct VersionsArgs {
    path: String,
    /// A version to read (its text comes back), or to restore with `restore`.
    #[serde(default)]
    rev: Option<i64>,
    /// Restore version `rev`: it becomes the document again, as a new version.
    #[serde(default)]
    restore: bool,
    /// For `restore`: the version the app shows (from doc_blocks): if the
    /// document changed since, nothing is written.
    #[serde(default)]
    current: Option<i64>,
}

/// L'historique d'un document pour l'app Docs : les versions que la base
/// garde (qui, quand), le texte de l'une, ou la remettre.
struct DocVersions;

impl Tool for DocVersions {
    fn name(&self) -> &'static str {
        VERSIONS_TOOL
    }
    fn description(&self) -> &'static str {
        "For apps: a document's versions (who wrote each and when), the text of one (`rev`), or restore one (`rev`, `restore`, `current`)."
    }
    fn input_schema(&self) -> Value {
        schema_of::<VersionsArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["read", "write"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: VersionsArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        let mut caps = vec![path.capability("read")?];
        if a.restore {
            caps.push(path.capability("write")?);
        }
        Ok(caps)
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: VersionsArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        check_path(&path)?;
        let tilde = path.tilde();
        let store = ctx
            .docs()
            .ok_or_else(|| ToolError::Failed("no version history here".into()))?;
        let _held = store.hold(&tilde);
        // Rapprocher d'abord : une retouche faite ailleurs devient une version.
        let before = load(ctx, &path)?;
        let work = normalize(&before);
        let mut doc = Doc::parse(&work);
        sync_ids(ctx, &path, &work, &mut doc)?;
        let versions = store.versions(&tilde).map_err(store_error)?;
        let Some(rev) = a.rev else {
            let shown = store.history(&tilde).map_err(store_error)?;
            let list: Vec<Value> = shown
                .iter()
                .map(|v| {
                    json!({
                        "rev": v.rev,
                        "at": v.ts_ms,
                        "author": v.author,
                        "task": v.task,
                        "chars": v.text.chars().count(),
                        "excerpt": excerpt(&v.text),
                    })
                })
                .collect();
            return Ok(ok(json!({"path": tilde, "versions": list})));
        };
        let Some(v) = versions.iter().find(|v| v.rev == rev) else {
            return Err(ToolError::Invalid(format!(
                "version {rev} of {tilde} is not kept anymore"
            )));
        };
        if !a.restore {
            return Ok(ok(json!({"path": tilde, "rev": v.rev, "text": v.text})));
        }
        let now = versions.first().map_or(0, |v| v.rev);
        if a.current != Some(now) {
            return Err(ToolError::Invalid(format!(
                "{tilde} changed since (now at version {now}): look again before restoring. Nothing was written."
            )));
        }
        if v.text == work {
            return Ok(ok(json!({"path": tilde, "rev": now, "changed": false})));
        }
        let mut after = v.text.clone();
        if before.contains("\r\n") {
            after = after.replace('\n', "\r\n");
        }
        if after.len() > MAX_DOC {
            return Err(ToolError::Invalid(format!(
                "{tilde}: this version is too big to restore here. Nothing was written."
            )));
        }
        replace_file(ctx, &path, &after)?;
        let reparsed = Doc::parse(&v.text);
        let old: Vec<(String, String)> = doc
            .blocks
            .iter()
            .map(|b| (b.id.clone(), b.raw.clone()))
            .collect();
        let raws: Vec<&str> = reparsed.blocks.iter().map(|b| b.raw.as_str()).collect();
        let kept: Vec<Option<String>> = crate::doc_store::reconcile(&old, &raws)
            .into_iter()
            .map(|k| k.filter(|id| !id.is_empty()))
            .collect();
        let pairs: Vec<(&str, &str)> = reparsed
            .blocks
            .iter()
            .map(|b| (b.raw.as_str(), b.sep.as_str()))
            .collect();
        store
            .commit(
                &tilde,
                &v.text,
                &reparsed.lead,
                &pairs,
                kept,
                crate::doc_store::Author::User,
            )
            .map_err(store_error)?;
        let new = store
            .blocks(&tilde)
            .map_err(store_error)?
            .map_or(0, |b| b.0);
        Ok(ok(
            json!({"path": tilde, "rev": new, "changed": true, "restored": rev}),
        ))
    }
}

/// Le début d'une version, pour la reconnaître dans une liste.
fn excerpt(text: &str) -> String {
    // Texte lisible : sans marques de titre, de liste ni séparateurs de tableau.
    let flat: String = text
        .lines()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty()
                && !l
                    .chars()
                    .all(|c| matches!(c, '-' | '|' | ':' | ' ' | '*' | '='))
        })
        .map(|l| {
            let l = l.trim_start_matches(['#', '>', ' ']);
            let l = l
                .strip_prefix("- ")
                .or_else(|| l.strip_prefix("* "))
                .unwrap_or(l);
            l.trim_matches('|')
                .split('|')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .collect::<Vec<_>>()
        .join("  ");
    flat.chars().take(140).collect()
}

/// Défait un `doc_edit` : remet le contenu d'avant, seulement si le fichier
/// est encore tel que l'agent l'a laissé.
pub(crate) fn revert(
    ctx: &ToolContext,
    path: &str,
    before: &str,
    after: &str,
) -> Result<String, ToolError> {
    let p = HomePath::parse(path)?;
    let _held = ctx.docs().map(|s| s.hold(&p.tilde()));
    let current = match ctx.home().read(p.relative()) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ToolError::Failed(format!(
                "{path} no longer exists: nothing to put back"
            )));
        }
        Err(e) => return Err(e.into()),
    };
    if digest_bytes(&current) != after {
        return Err(ToolError::Failed(format!(
            "{path} was changed after the edit: left as it is"
        )));
    }
    if before.len() != 16 || !before.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(ToolError::Invalid("bad version".into()));
    }
    let backup = HomePath::parse(EDITS)?.join(&format!("{before}.md"))?;
    let old = ctx
        .home()
        .read(backup.relative())
        .map_err(|_| ToolError::Failed(format!("the version of {path} before the edit is gone")))?;
    if digest_bytes(&old) != before {
        return Err(ToolError::Failed(format!(
            "the version of {path} before the edit is damaged"
        )));
    }
    replace_bytes(ctx, &p, &old)?;
    Ok(format!("{path} put back as it was before the edit"))
}

/// Au plus ce que les copies d'avant (`~/.hubio/versions/edits`) gardent
/// sur le disque ; au-delà, les plus vieilles partent.
pub const EDITS_MAX_BYTES: u64 = 500 * 1024 * 1024;

/// Fait le ménage dans les copies d'avant des agents : celles de plus de
/// `keep_days` jours (0 : sans limite de durée, Settings › Privacy), puis
/// les plus vieilles tant que le dossier dépasse `max_bytes`. Un undo plus
/// vieux que sa copie dit alors que la version d'avant est partie. Rend le
/// nombre de copies retirées.
pub fn prune_edits(
    home: &std::path::Path,
    keep_days: u32,
    max_bytes: u64,
    now: std::time::SystemTime,
) -> std::io::Result<usize> {
    let dir = home.join(EDITS.trim_start_matches("~/"));
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    // Seulement nos copies : <16 chiffres hexadécimaux>.md, des fichiers.
    let mut copies: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let ours = name
            .strip_suffix(".md")
            .is_some_and(|h| h.len() == 16 && h.chars().all(|c| c.is_ascii_hexdigit()));
        let Ok(meta) = entry.metadata() else { continue };
        if !ours || !meta.is_file() {
            continue;
        }
        copies.push((meta.modified().unwrap_or(now), meta.len(), entry.path()));
    }
    copies.sort_by_key(|c| c.0);
    let limit =
        (keep_days > 0).then(|| std::time::Duration::from_secs(u64::from(keep_days) * 86_400));
    let mut total: u64 = copies.iter().map(|c| c.1).sum();
    let mut gone = 0;
    for (modified, len, path) in copies {
        let old = limit.is_some_and(|l| now.duration_since(modified).is_ok_and(|age| age > l));
        if !old && total <= max_bytes {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
            gone += 1;
        }
    }
    Ok(gone)
}

// ---- doc_export -------------------------------------------------------------

pub const EXPORT_TOOL: &str = "doc_export";
/// Where the pictures of the docs are kept, and where the user keeps theirs.
const DOCS: &str = "~/Documents/Docs/";
const PICTURES: &str = "~/Pictures/";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportArgs {
    /// The document, for example "~/Documents/Docs/Trip.md".
    path: String,
}

/// Writes a document as a Word file beside it. Nothing is ever replaced: a
/// second time gives « Trip (1).docx ».
struct DocExport;

impl Tool for DocExport {
    fn name(&self) -> &'static str {
        EXPORT_TOOL
    }
    fn description(&self) -> &'static str {
        "Makes a Word file (.docx) of a Markdown document, beside it, with its pictures, lists and tables: to send it to someone. The document stays as it is. Undoable."
    }
    fn input_schema(&self) -> Value {
        schema_of::<ExportArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn reversible(&self) -> bool {
        true
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["read", "write"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: ExportArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        Ok(vec![
            path.capability("read")?,
            folder_of(&path)?.capability("write")?,
        ])
    }
    /// Its pictures have their own rights and labels.
    fn also_reads(
        &self,
        ctx: &ToolContext,
        args: &Value,
        app: bool,
    ) -> Result<Vec<Capability>, ToolError> {
        let a: ExportArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        check_path(&path)?;
        ctx.refuse_links(&[path.capability("read")?], false)?;
        let dir = folder_of(&path)?;
        let folders: &[&str] = if app { &[DOCS, PICTURES] } else { &[DOCS] };
        let mut found = Vec::new();
        for to in hubio_documents::word::pictures(&load(ctx, &path)?) {
            if let Some(at) = picture_at(ctx, &dir, &to, folders) {
                let right = at.capability("read")?;
                if !found.contains(&right) {
                    found.push(right);
                }
            }
        }
        Ok(found)
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        doc_export(ctx, args, &[DOCS, PICTURES])
    }
    /// An agent only had the document in its rights: a picture elsewhere is
    /// left out, and said.
    fn run_for_task(
        &self,
        ctx: &ToolContext,
        _task: u64,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        doc_export(ctx, args, &[DOCS])
    }
}

fn folder_of(path: &HomePath) -> Result<HomePath, ToolError> {
    let tilde = path.tilde();
    HomePath::parse(tilde.rsplit_once('/').map_or("~", |(dir, _)| dir))
}

/// Where a picture of a document in `dir` is, when it may go along: a file
/// of `folders`, not a link to somewhere else.
fn picture_at(ctx: &ToolContext, dir: &HomePath, to: &str, folders: &[&str]) -> Option<HomePath> {
    // Its name as the document writes it: only `%20` and the like mean
    // something else.
    let plain = to.replace('&', "%26").replace('+', "%2B");
    let to = url::form_urlencoded::parse(format!("p={plain}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .filter(|v| !v.contains('\u{fffd}'))
        .unwrap_or_else(|| to.to_owned());
    let at = if to.starts_with("~/") {
        HomePath::parse(&to)
    } else {
        HomePath::parse(&format!("{}/{}", dir.tilde(), to.trim_start_matches("./")))
    }
    .ok()?;
    (folders.iter().any(|f| at.tilde().starts_with(f))
        && crate::refuse_links(ctx.home(), &at, false).is_ok()
        && ctx.home().is_file(at.relative()))
    .then_some(at)
}

fn doc_export(ctx: &ToolContext, args: &Value, folders: &[&str]) -> Result<ToolRun, ToolError> {
    const MAX_PICTURE: u64 = 48 * 1024 * 1024;
    let a: ExportArgs = parse(args)?;
    let path = HomePath::parse(&a.path)?;
    check_path(&path)?;
    let text = load(ctx, &path)?;
    let dir = folder_of(&path)?;
    let name = path.file_name().unwrap_or("Document");
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let mut picture = |to: &str| {
        let at = picture_at(ctx, &dir, to, folders)?;
        let meta = ctx.home().metadata(at.relative()).ok()?;
        (meta.is_file() && meta.len() <= MAX_PICTURE)
            .then(|| ctx.home().read(at.relative()).ok())
            .flatten()
    };
    let word = hubio_documents::word::write(&text, stem, &mut picture)
        .map_err(|e| ToolError::Failed(format!("{}: {e}", path.tilde())))?;
    let mut options = cap_std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    for n in 0..1000 {
        let target = dir.join(&match n {
            0 => format!("{stem}.docx"),
            n => format!("{stem} ({n}).docx"),
        })?;
        let mut file = match ctx.home().open_with(target.relative(), &options) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        };
        if let Err(e) = std::io::Write::write_all(&mut file, &word.bytes) {
            let _ = ctx.home().remove_file(target.relative());
            return Err(e.into());
        }
        let mut out = json!({"path": target.tilde(), "size": word.bytes.len()});
        if word.left_out > 0 {
            out["pictures_left_out"] = json!(word.left_out);
        }
        let mut done = ok(out);
        done.undo = Some(crate::UndoEntry::Remove {
            path: target.tilde(),
        });
        return Ok(done);
    }
    Err(ToolError::Failed(format!(
        "{stem}.docx: too many files with this name"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Registry;

    #[test]
    fn a_word_file_takes_the_pictures_it_may_read() {
        const DOT: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 2, 0, 0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 248, 207,
            192, 0, 0, 3, 1, 1, 0, 201, 254, 146, 239, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
            130,
        ];
        let home = tempfile::tempdir().unwrap();
        let docs = home.path().join("Documents/Docs");
        std::fs::create_dir_all(docs.join("Pictures")).unwrap();
        std::fs::write(docs.join("Pictures/R&D 100%.png"), DOT).unwrap();
        std::fs::write(home.path().join("secret.png"), DOT).unwrap();
        std::os::unix::fs::symlink("../../secret.png", docs.join("link.png")).unwrap();
        std::fs::write(
            docs.join("A.md"),
            "![a](<Pictures/R&D 100%25.png>)\n\n![b](link.png)\n\n![c](~/secret.png)\n",
        )
        .unwrap();
        let ctx = ToolContext::open(home.path()).unwrap();
        let args = json!({"path": "~/Documents/Docs/A.md"});
        let also = DocExport.also_reads(&ctx, &args, true).unwrap();
        let also: Vec<_> = also.iter().map(|c| c.scope()).collect();
        assert_eq!(also, ["~/Documents/Docs/Pictures/R&D 100%.png"]);
        let out = DocExport.run(&ctx, &args).unwrap().output;
        let out: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(out["pictures_left_out"], 2, "{out}");
    }

    #[test]
    fn old_and_extra_copies_are_pruned() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join(".hubio/versions/edits");
        std::fs::create_dir_all(&dir).unwrap();
        for (i, n) in ["aaaaaaaaaaaaaaaa", "bbbbbbbbbbbbbbbb", "cccccccccccccccc"]
            .iter()
            .enumerate()
        {
            std::fs::write(dir.join(format!("{n}.md")), vec![b'x'; 10 * (i + 1)]).unwrap();
        }
        std::fs::write(dir.join("notes.txt"), "not ours").unwrap();
        let now = std::time::SystemTime::now();
        // Rien de vieux, assez de place : rien ne part.
        assert_eq!(prune_edits(d.path(), 30, 1000, now).unwrap(), 0);
        // Trop gros : les plus vieilles partent jusqu'à tenir.
        let gone = prune_edits(d.path(), 0, 35, now).unwrap();
        let left: u64 = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name() != "notes.txt")
            .map(|e| e.metadata().unwrap().len())
            .sum();
        assert!(gone >= 1 && left <= 35);
        // Tout est vieux dans 40 jours ; le fichier étranger reste.
        let later = now + std::time::Duration::from_secs(40 * 86_400);
        assert_eq!(prune_edits(d.path(), 30, 1000, later).unwrap(), 3 - gone);
        assert!(dir.join("notes.txt").exists());
    }

    const NOTE: &str = "---\ntitle: Trip\n---\n\n# Lisbon trip\n\nWe leave on **May 3**.\nBack on May 10.\n\n## To do\n\n- Book flights\n- Find a hotel\n  near Alfama\n  - with a view\n1. First\n2. Second\n\n| Day | Plan |\n| --- | --- |\n| 1 | Belém |\n\n```js\nlet a = 1;\n\nlet b = 2;\n```\n\n$$\nx^2\n$$\n\n> A quote\n> on two lines\n\n---\n\nThe end.\n";

    /// Avec la base des documents : identifiants stables, et la tâche ne
    /// remplace que ce qu'elle a lu tel qu'il est.
    #[test]
    fn with_the_store_ids_stay_and_the_user_still_wins() {
        let (d, ctx, r) = setup("# Trip\n\nWe leave on May 3.\n\n- Book flights\n");
        ctx.set_docs(Arc::new(
            crate::doc_store::DocStore::open(None, Some(d.path().to_path_buf())).unwrap(),
        ));
        let p = "~/Documents/Docs/a.md";
        let tool = |name: &str, task: u64, args: Value| -> Result<Value, ToolError> {
            r.validate(name, &args).map_err(ToolError::Invalid)?;
            let out = r.get(name).unwrap().run_for_task(&ctx, task, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let ids = |v: &Value| -> Vec<String> {
            v["content"]
                .as_str()
                .unwrap()
                .lines()
                .filter_map(|l| {
                    l.strip_prefix("<!-- ")?
                        .strip_suffix(" -->")
                        .map(str::to_owned)
                })
                .collect()
        };
        let first = ids(&tool("doc_read", 1, json!({"path": p})).unwrap());
        assert_eq!(first.len(), 3);
        // Une autre tâche n'a rien lu : elle ne remplace rien.
        let e = tool(
            "doc_edit",
            2,
            json!({"path": p, "edits": [{"op": "delete", "id": first[2]}]}),
        )
        .unwrap_err();
        assert!(e.to_string().contains("not read"), "{e}");
        // Remplacer garde l'identifiant.
        let v = tool(
            "doc_edit",
            1,
            json!({"path": p, "edits": [{"op": "replace", "id": first[1], "markdown": "We leave on May 4."}]}),
        )
        .unwrap();
        assert_eq!(v["written"][0]["id"], first[1]);
        assert_eq!(read(&d), "# Trip\n\nWe leave on May 4.\n\n- Book flights\n");
        // La tâche peut retoucher ce qu'elle vient d'écrire sans relire.
        tool(
            "doc_edit",
            1,
            json!({"path": p, "edits": [{"op": "replace", "id": first[1], "markdown": "We leave on May 5."}]}),
        )
        .unwrap();
        // L'utilisateur change le titre dans son éditeur : l'identifiant reste,
        // mais la tâche qui ne l'a pas relu est refusée.
        std::fs::write(
            d.path().join("Documents/Docs/a.md"),
            "# Lisbon trip\n\nWe leave on May 5.\n\n- Book flights\n",
        )
        .unwrap();
        let e = tool(
            "doc_edit",
            1,
            json!({"path": p, "edits": [{"op": "replace", "id": first[0], "markdown": "# Porto trip"}]}),
        )
        .unwrap_err();
        assert!(e.to_string().contains("changed since you read it"), "{e}");
        assert!(read(&d).starts_with("# Lisbon trip"));
        let again = ids(&tool("doc_read", 1, json!({"path": p})).unwrap());
        assert_eq!(
            again, first,
            "ids survive edits by the agent and by the user"
        );
        // Un bloc ajouté reçoit un identifiant neuf ; les autres gardent le leur.
        let v = tool(
            "doc_edit",
            1,
            json!({"path": p, "edits": [{"op": "insert", "after": first[2], "markdown": "- Find a hotel"}]}),
        )
        .unwrap();
        let new_id = v["written"][0]["id"].as_str().unwrap().to_owned();
        assert!(!first.contains(&new_id));
        let last = ids(&tool("doc_read", 1, json!({"path": p})).unwrap());
        assert_eq!(last[..3], first[..]);
        assert_eq!(last[3], new_id);
        // replace_text ne vaut pas lecture : le titre changé par
        // l'utilisateur n'a pas été relu par la tâche 3, qui n'a rien lu.
        tool(
            "doc_edit",
            3,
            json!({"path": p, "edits": [{"op": "replace_text", "find": "Lisbon", "with": "Lisboa"}]}),
        )
        .unwrap();
        let e = tool(
            "doc_edit",
            3,
            json!({"path": p, "edits": [{"op": "delete", "id": first[0]}]}),
        )
        .unwrap_err();
        assert!(e.to_string().contains("not read"), "{e}");
        assert!(read(&d).starts_with("# Lisboa trip"));
        // Ni en coupant un bloc en deux : la seconde moitié porte la fin
        // que la tâche n'a pas lue.
        tool(
            "doc_edit",
            4,
            json!({"path": p, "edits": [{"op": "replace_text", "find": "We leave", "with": "Soon.\n\nWe leave"}]}),
        )
        .unwrap();
        let tail = tool("doc_read", 1, json!({"path": p})).unwrap();
        let tail_id = ids(&tail)[2].clone();
        let e = tool(
            "doc_edit",
            4,
            json!({"path": p, "edits": [{"op": "delete", "id": tail_id}]}),
        )
        .unwrap_err();
        assert!(e.to_string().contains("not read"), "{e}");
        tool("doc_read", 1, json!({"path": p})).unwrap();
        // Les versions : import, agent, agent, l'utilisateur, agent.
        let versions = ctx.docs().unwrap().versions(p).unwrap();
        let authors: Vec<&str> = versions.iter().rev().map(|v| v.author.as_str()).collect();
        assert_eq!(
            authors,
            [
                "import", "agent", "agent", "outside", "agent", "agent", "agent"
            ]
        );
    }

    /// L'app Docs : blocs avec leur auteur, écriture gardée par `base`,
    /// sections « en attente » d'un agent.
    #[test]
    fn docs_app_writes_by_blocks_and_sees_agent_changes() {
        let (d, ctx, _) = setup("# Trip\n\nWe leave on May 3.\n");
        ctx.set_docs(Arc::new(
            crate::doc_store::DocStore::open(None, Some(d.path().to_path_buf())).unwrap(),
        ));
        let apps = Registry::for_apps();
        let agents = Registry::standard();
        let p = "~/Documents/Docs/a.md";
        let app = |name: &str, args: Value| -> Result<Value, ToolError> {
            apps.validate(name, &args).map_err(ToolError::Invalid)?;
            let out = apps.get(name).unwrap().run(&ctx, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let agent = |name: &str, args: Value| -> Result<Value, ToolError> {
            agents.validate(name, &args).map_err(ToolError::Invalid)?;
            let out = agents.get(name).unwrap().run_for_task(&ctx, 7, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        assert!(apps.get("doc_edit").is_none(), "apps write with doc_save");
        let b = app("doc_blocks", json!({"path": p})).unwrap();
        let para = b["blocks"][1].clone();
        assert_eq!(para["by"], "import");
        // L'agent pose une section en attente, puis la remplit.
        let r = agent("doc_read", json!({"path": p})).unwrap();
        assert!(r["content"].as_str().unwrap().contains("May 3"));
        let w = agent(
            "doc_edit",
            json!({"path": p, "edits": [{"op": "pending", "at": "end", "intent": "Budget -- summary"}]}),
        )
        .unwrap();
        let pending = w["written"][0]["id"].as_str().unwrap().to_owned();
        let b = app("doc_blocks", json!({"path": p})).unwrap();
        assert_eq!(b["blocks"][2]["pending"], "Budget - summary");
        assert_eq!(b["blocks"][2]["by"], "agent");
        assert_eq!(b["blocks"][2]["task"], 7);
        agent(
            "doc_edit",
            json!({"path": p, "edits": [{"op": "replace", "id": pending, "markdown": "## Budget\n\n900 € in all."}]}),
        )
        .unwrap();
        assert_eq!(
            read(&d),
            "# Trip\n\nWe leave on May 3.\n\n## Budget\n\n900 € in all.\n"
        );
        // L'utilisateur corrige un bloc dans Docs : gardé par base.
        let w = app(
            "doc_save",
            json!({"path": p, "edits": [{"op": "replace", "id": para["id"], "base": para["base"], "markdown": "We leave on May 4."}]}),
        )
        .unwrap();
        assert_eq!(w["written"][0]["id"], para["id"]);
        // Une base périmée est refusée : rien n'est écrit.
        let e = app(
            "doc_save",
            json!({"path": p, "edits": [{"op": "delete", "id": para["id"], "base": para["base"]}]}),
        )
        .unwrap_err();
        assert!(e.to_string().contains("changed since"), "{e}");
        let b = app("doc_blocks", json!({"path": p})).unwrap();
        assert_eq!(b["blocks"][1]["by"], "user");
        assert_eq!(b["blocks"][2]["by"], "agent");
        assert_eq!(b["blocks"][1]["markdown"], "We leave on May 4.");
    }

    /// L'historique de Docs : les versions, le texte de l'une, la remettre
    /// (gardé par la version montrée).
    #[test]
    fn docs_app_lists_and_restores_versions() {
        let (d, ctx, _) = setup("# Trip\n\nWe leave on May 3.\n");
        ctx.set_docs(Arc::new(
            crate::doc_store::DocStore::open(None, Some(d.path().to_path_buf())).unwrap(),
        ));
        let apps = Registry::for_apps();
        let p = "~/Documents/Docs/a.md";
        let app = |name: &str, args: Value| -> Result<Value, ToolError> {
            apps.validate(name, &args).map_err(ToolError::Invalid)?;
            let out = apps.get(name).unwrap().run(&ctx, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let b = app("doc_blocks", json!({"path": p})).unwrap();
        let para = b["blocks"][1].clone();
        app(
            "doc_save",
            json!({"path": p, "edits": [{"op": "replace", "id": para["id"], "base": para["base"], "markdown": "We leave on May 4."}]}),
        )
        .unwrap();
        let v = app("doc_versions", json!({"path": p})).unwrap();
        let list = v["versions"].as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["author"], "user");
        let first = list[1]["rev"].as_i64().unwrap();
        let now = list[0]["rev"].as_i64().unwrap();
        let t = app("doc_versions", json!({"path": p, "rev": first})).unwrap();
        assert!(t["text"].as_str().unwrap().contains("May 3"));
        // Une version montrée périmée : rien n'est écrit.
        let e = app(
            "doc_versions",
            json!({"path": p, "rev": first, "restore": true, "current": first}),
        )
        .unwrap_err();
        assert!(e.to_string().contains("changed since"));
        let r = app(
            "doc_versions",
            json!({"path": p, "rev": first, "restore": true, "current": now}),
        )
        .unwrap();
        assert_eq!(r["changed"], true);
        assert_eq!(read(&d), "# Trip\n\nWe leave on May 3.\n");
        let b = app("doc_blocks", json!({"path": p})).unwrap();
        assert_eq!(b["blocks"][1]["id"], para["id"], "the block keeps its id");
        assert_eq!(
            app("doc_versions", json!({"path": p})).unwrap()["versions"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }

    /// Docs montre ce qu'un agent a changé depuis la dernière visite : le
    /// texte d'avant d'un bloc retouché, les blocs partis.
    #[test]
    fn docs_app_gets_what_an_agent_changed_since_a_version() {
        let (d, ctx, _) = setup("# Trip\n\nWe leave on May 3.\n\nOld idea.\n\nEnd.\n");
        ctx.set_docs(Arc::new(
            crate::doc_store::DocStore::open(None, Some(d.path().to_path_buf())).unwrap(),
        ));
        let apps = Registry::for_apps();
        let agents = Registry::standard();
        let p = "~/Documents/Docs/a.md";
        let app = |args: Value| -> Value {
            let out = apps.get("doc_blocks").unwrap().run(&ctx, &args).unwrap();
            serde_json::from_str(&out.output).unwrap()
        };
        let seen = app(json!({"path": p}));
        let rev = seen["rev"].as_i64().unwrap();
        let ids: Vec<String> = seen["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["id"].as_str().unwrap().to_owned())
            .collect();
        let edit = |args: Value| {
            agents
                .get("doc_edit")
                .unwrap()
                .run_for_task(&ctx, 7, &args)
                .unwrap();
        };
        agents
            .get("doc_read")
            .unwrap()
            .run_for_task(&ctx, 7, &json!({"path": p}))
            .unwrap();
        edit(json!({"path": p, "edits": [
            {"op": "replace", "id": ids[1], "markdown": "We leave on May 4, early."},
            {"op": "delete", "id": ids[2]},
            {"op": "insert", "after": ids[3], "markdown": "New line."}
        ]}));
        let b = app(json!({"path": p, "since": rev}));
        let blocks = b["blocks"].as_array().unwrap();
        assert_eq!(blocks[1]["before"], "We leave on May 3.");
        assert_eq!(blocks[1]["change"], "edited");
        assert_eq!(blocks[3]["change"], "added");
        assert!(blocks[1]["at"].as_u64().is_some());
        assert!(
            blocks[3].get("before").is_none(),
            "a new block has no before"
        );
        assert_eq!(blocks[3]["markdown"], "New line.");
        assert!(blocks[0].get("before").is_none());
        assert_eq!(
            b["removed"],
            json!([{"after": ids[1], "markdown": "Old idea."}])
        );
        // L'utilisateur retire « End. » lui-même, puis remet « Old idea. » :
        // ni l'un ni l'autre n'est montré comme le fait d'un agent.
        let save = |edits: Value| {
            apps.get("doc_save")
                .unwrap()
                .run(&ctx, &json!({"path": p, "edits": edits}))
                .unwrap();
        };
        let end = blocks[2].clone();
        save(json!([{"op": "delete", "id": end["id"], "base": end["base"]}]));
        let b = app(json!({"path": p, "since": rev}));
        assert_eq!(
            b["removed"],
            json!([{"after": ids[1], "markdown": "Old idea."}])
        );
        assert_eq!(b["blocks"][1]["before"], "We leave on May 3.");
        save(json!([{"op": "insert", "after": ids[1], "markdown": "Old idea."}]));
        let b = app(json!({"path": p, "since": rev}));
        assert_eq!(b["removed"], json!([]));
        // Sans `since`, ou à jour : rien de plus.
        assert!(app(json!({"path": p})).get("removed").is_none());
        let now = b["rev"].as_i64().unwrap();
        assert!(
            app(json!({"path": p, "since": now}))
                .get("removed")
                .is_none()
        );
        // Jamais vu (0) : depuis la plus ancienne version gardée.
        let b = app(json!({"path": p, "since": 0}));
        assert_eq!(b["blocks"][1]["change"], "edited");
        assert_eq!(b["blocks"][1]["before"], "We leave on May 3.");
    }

    /// Agent, puis utilisateur, puis agent sur le même bloc : la retouche de
    /// l'utilisateur reste la sienne ; deux blocs retirés reviennent dans
    /// l'ordre ; un `---` retiré parmi deux se voit.
    #[test]
    fn an_app_learns_what_each_of_its_edits_became() {
        let (d, ctx, _) = setup("# T\n\nOne.\n\nTwo.\n\nSame.\n\nSame.\n");
        ctx.set_docs(Arc::new(
            crate::doc_store::DocStore::open(None, Some(d.path().to_path_buf())).unwrap(),
        ));
        let apps = Registry::for_apps();
        let p = "~/Documents/Docs/a.md";
        let call = |tool: &str, args: Value| -> Value {
            let out = apps.get(tool).unwrap().run(&ctx, &args).unwrap();
            serde_json::from_str(&out.output).unwrap()
        };
        let b = call("doc_blocks", json!({"path": p}));
        let at = |k: usize, op: &str| json!({"op": op, "id": b["blocks"][k]["id"], "base": b["blocks"][k]["base"]});
        let mut replace = at(1, "replace");
        // The first of the three stays as it was: it counts all the same.
        replace["markdown"] = "One.\n\nOne and a half.\n\n- x".into();
        let insert = json!({"op": "insert", "after": b["blocks"][3]["id"], "markdown": "Same."});
        let done = call(
            "doc_save",
            json!({"path": p, "edits": [replace, at(2, "delete"), insert], "typing": true}),
        );
        let now = call("doc_blocks", json!({"path": p}));
        let block =
            |k: usize| json!({"id": now["blocks"][k]["id"], "base": now["blocks"][k]["base"]});
        assert_eq!(
            done["edits"],
            json!([[block(1), block(2), block(3)], [], [block(5)]])
        );
    }

    #[test]
    fn docs_app_never_shows_the_users_changes_as_an_agents() {
        let (d, ctx, _) = setup("# T\n\nPara one.\n\nKeep.\n\nB1.\n\nB2.\n\n---\n\nEnd.\n\n---\n");
        ctx.set_docs(Arc::new(
            crate::doc_store::DocStore::open(None, Some(d.path().to_path_buf())).unwrap(),
        ));
        let apps = Registry::for_apps();
        let agents = Registry::standard();
        let p = "~/Documents/Docs/a.md";
        let app = |args: Value| -> Value {
            let out = apps.get("doc_blocks").unwrap().run(&ctx, &args).unwrap();
            serde_json::from_str(&out.output).unwrap()
        };
        let save = |edits: Value| {
            apps.get("doc_save")
                .unwrap()
                .run(&ctx, &json!({"path": p, "edits": edits}))
                .unwrap();
        };
        let agent = |edits: Value| {
            agents
                .get("doc_read")
                .unwrap()
                .run_for_task(&ctx, 7, &json!({"path": p}))
                .unwrap();
            agents
                .get("doc_edit")
                .unwrap()
                .run_for_task(&ctx, 7, &json!({"path": p, "edits": edits}))
                .unwrap();
        };
        let seen = app(json!({"path": p}));
        let rev = seen["rev"].as_i64().unwrap();
        let id = |b: &Value, k: usize| b["blocks"][k]["id"].as_str().unwrap().to_owned();
        agent(json!([{"op": "replace", "id": id(&seen, 1), "markdown": "Para one, two."}]));
        let b = app(json!({"path": p}));
        save(
            json!([{"op": "replace", "id": id(&b, 1), "base": b["blocks"][1]["base"], "markdown": "Para one, two. USER."}]),
        );
        agent(json!([
            {"op": "replace", "id": id(&seen, 1), "markdown": "Para one, two. USER. Agent tail."},
            {"op": "delete", "id": id(&seen, 3)},
            {"op": "delete", "id": id(&seen, 4)},
            {"op": "delete", "id": id(&seen, 5)}
        ]));
        let b = app(json!({"path": p, "since": rev}));
        assert_eq!(b["blocks"][1]["before"], "Para one, two. USER.");
        let anchor = id(&seen, 2);
        assert_eq!(
            b["removed"],
            json!([
                {"after": anchor, "markdown": "B1."},
                {"after": anchor, "markdown": "B2."},
                {"after": anchor, "markdown": "---"}
            ])
        );
        // Un `---` retiré parmi deux se voit aussi.
        let c = app(json!({"path": p}));
        let last = c["blocks"].as_array().unwrap().len() - 1;
        agent(json!([{"op": "delete", "id": id(&c, last)}]));
        let b = app(json!({"path": p, "since": rev}));
        assert_eq!(b["removed"].as_array().unwrap().len(), 4);
        assert_eq!(b["removed"][3]["markdown"], "---");
        let end = id(&c, last - 1);
        save(json!([{"op": "insert", "after": end, "markdown": "---"}]));
        // « Undo all » : remettre après un bloc, puis le retoucher, d'un coup.
        let c = app(json!({"path": p}));
        apps.get("doc_save")
            .unwrap()
            .run(
                &ctx,
                &json!({"path": p, "edits": [
                    {"op": "insert", "after": id(&c, 1), "markdown": "Tmp."},
                    {"op": "replace", "id": id(&c, 1), "base": c["blocks"][1]["base"], "markdown": "Para one, two. USER. Agent tail."}
                ]}),
            )
            .unwrap();
        let c = app(json!({"path": p}));
        assert_eq!(c["blocks"][2]["markdown"], "Tmp.");
        save(json!([{"op": "delete", "id": id(&c, 2), "base": c["blocks"][2]["base"]}]));
        // B1 remis seul : B2 et le --- le suivent, toujours retirés.
        save(json!([{"op": "insert", "after": anchor, "markdown": "B1."}]));
        let b = app(json!({"path": p, "since": rev}));
        let b1 = id(&b, 3);
        assert_eq!(b["blocks"][3]["markdown"], "B1.");
        assert_eq!(
            b["removed"],
            json!([{"after": b1, "markdown": "B2."}, {"after": b1, "markdown": "---"}])
        );
        // Une retouche de B1 ne le fait pas revenir comme « retiré ».
        save(
            json!([{"op": "replace", "id": b1, "base": b["blocks"][3]["base"], "markdown": "B1 changed."}]),
        );
        let b = app(json!({"path": p, "since": rev}));
        assert_eq!(b["removed"].as_array().unwrap().len(), 2);
        assert!(b["blocks"][3].get("change").is_none());
        assert!(
            b["blocks"]
                .as_array()
                .unwrap()
                .iter()
                .all(|x| x["markdown"] != "---" || x.get("change").is_none())
        );
    }

    #[test]
    fn parse_round_trips_exactly() {
        for text in [
            NOTE,
            "",
            "\n\n",
            "one line",
            "\n\nPara\n\n\n\n- a\n\n- b\n",
            "# T\nno blank after heading\n- item\ntext\n",
            "```\nunclosed\n",
            "- a\n\n  continued loose\n- b\n",
        ] {
            assert_eq!(Doc::parse(text).text(), text, "{text:?}");
        }
    }

    #[test]
    fn blocks_have_kinds_and_stable_ids() {
        let doc = Doc::parse(NOTE);
        let kinds: Vec<String> = doc.blocks.iter().map(|b| b.kind.name()).collect();
        assert_eq!(
            kinds,
            [
                "front matter",
                "h1",
                "paragraph",
                "h2",
                "item",
                "item",
                "item",
                "item",
                "item",
                "table",
                "code",
                "math",
                "quote",
                "rule",
                "paragraph"
            ]
        );
        // L'élément et sa ligne de suite ; l'élément imbriqué à part.
        assert_eq!(doc.blocks[5].raw, "- Find a hotel\n  near Alfama\n");
        assert_eq!(doc.blocks[6].raw, "  - with a view\n");
        // Même contenu, même identifiant ; un autre bloc changé n'y touche pas.
        let other = Doc::parse(&NOTE.replace("The end.", "The end!"));
        assert_eq!(doc.blocks[2].id, other.blocks[2].id);
        assert_ne!(doc.blocks[14].id, other.blocks[14].id);
        // Un texte répété : identifiants distincts.
        let twice = Doc::parse("Same\n\nSame\n");
        assert_ne!(twice.blocks[0].id, twice.blocks[1].id);
    }

    fn setup(text: &str) -> (tempfile::TempDir, ToolContext, Registry) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Documents/Docs")).unwrap();
        std::fs::write(dir.path().join("Documents/Docs/a.md"), text).unwrap();
        let ctx = ToolContext::open(dir.path()).unwrap();
        (dir, ctx, Registry::standard())
    }

    fn call(
        r: &Registry,
        ctx: &ToolContext,
        name: &str,
        args: Value,
    ) -> Result<(Value, ToolRun), ToolError> {
        r.validate(name, &args).map_err(ToolError::Invalid)?;
        let out = r.get(name).unwrap().run(ctx, &args)?;
        Ok((serde_json::from_str(&out.output).unwrap(), out))
    }

    fn id_of(ctx: &ToolContext, r: &Registry, starts: &str) -> String {
        let (v, _) = call(
            r,
            ctx,
            "doc_read",
            json!({"path": "~/Documents/Docs/a.md", "view": "outline"}),
        )
        .unwrap();
        let content = v["content"].as_str().unwrap();
        let line = content
            .lines()
            .find(|l| l.split("  ").nth(2).is_some_and(|t| t.starts_with(starts)))
            .unwrap_or_else(|| panic!("{starts} not in {content}"));
        line.split("  ").next().unwrap().to_owned()
    }

    fn read(d: &tempfile::TempDir) -> String {
        std::fs::read_to_string(d.path().join("Documents/Docs/a.md")).unwrap()
    }

    #[test]
    fn read_shows_ids_and_full_blocks() {
        let (_d, ctx, r) = setup(NOTE);
        let (v, _) = call(
            &r,
            &ctx,
            "doc_read",
            json!({"path": "~/Documents/Docs/a.md"}),
        )
        .unwrap();
        let content = v["content"].as_str().unwrap();
        assert!(content.contains("-->\n# Lisbon trip\n"));
        assert_eq!(v["blocks"], 15);
        assert!(v.get("next").is_none());
        // Pas sur autre chose que du texte, ni dans ~/.hubio.
        assert!(call(&r, &ctx, "doc_read", json!({"path": "~/Documents/a.pdf"})).is_err());
        assert!(call(&r, &ctx, "doc_read", json!({"path": "~/.hubio/x.md"})).is_err());
    }

    #[test]
    fn edits_touch_only_the_named_blocks_and_undo() {
        let (d, ctx, r) = setup(NOTE);
        let hotel = id_of(&ctx, &r, "- Find a hotel");
        let flights = id_of(&ctx, &r, "- Book flights");
        let todo = id_of(&ctx, &r, "## To do");
        let end = id_of(&ctx, &r, "The end.");
        let (v, run) = call(
            &r,
            &ctx,
            "doc_edit",
            json!({"path": "~/Documents/Docs/a.md", "edits": [
                {"op": "replace", "id": hotel, "markdown": "- Find a hotel in Alfama"},
                {"op": "insert", "after": flights, "markdown": "- Buy a guide"},
                {"op": "insert", "before": todo, "markdown": "Budget: 900 €."},
                {"op": "delete", "id": end},
                {"op": "replace_text", "find": "**May 3**", "with": "**May 4**"}
            ]}),
        )
        .unwrap();
        assert_eq!(v["changed"], true);
        let after = read(&d);
        assert!(
            after.contains(
                "We leave on **May 4**.\nBack on May 10.\n\nBudget: 900 €.\n\n## To do\n"
            )
        );
        // L'élément remplacé perd son imbriqué ? Non : seul le bloc visé change.
        assert!(
            after.contains(
                "- Book flights\n- Buy a guide\n- Find a hotel in Alfama\n  - with a view\n"
            ),
            "{after}"
        );
        assert!(!after.contains("The end."));
        assert!(after.ends_with("---\n"), "{after:?}");
        assert!(after.starts_with("---\ntitle: Trip\n---\n"));
        // Défaire remet tout.
        let Some(UndoEntry::Revert {
            path,
            before,
            after: a,
        }) = run.undo
        else {
            panic!()
        };
        revert(&ctx, &path, &before, &a).unwrap();
        assert_eq!(read(&d), NOTE);
    }

    #[test]
    fn a_block_the_user_changed_is_refused_and_nothing_is_written() {
        let (d, ctx, r) = setup(NOTE);
        let flights = id_of(&ctx, &r, "- Book flights");
        let end = id_of(&ctx, &r, "The end.");
        // L'utilisateur tape entre la lecture et l'écriture.
        let user = NOTE.replace("- Book flights", "- Book flights (done)");
        std::fs::write(d.path().join("Documents/Docs/a.md"), &user).unwrap();
        let err = call(
            &r,
            &ctx,
            "doc_edit",
            json!({"path": "~/Documents/Docs/a.md", "edits": [
                {"op": "delete", "id": end},
                {"op": "replace", "id": flights, "markdown": "- Flights booked"}
            ]}),
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("changed since you read it"),
            "{err}"
        );
        assert_eq!(read(&d), user);
        // Un autre bloc, lui, se modifie : le changement de l'utilisateur reste.
        call(
            &r,
            &ctx,
            "doc_edit",
            json!({"path": "~/Documents/Docs/a.md", "edits": [{"op": "delete", "id": end}]}),
        )
        .unwrap();
        assert!(read(&d).contains("- Book flights (done)"));
    }

    #[test]
    fn undo_refuses_when_the_user_edited_after() {
        let (d, ctx, r) = setup("Hello\n");
        let (_, run) = call(&r, &ctx, "doc_edit", json!({"path": "~/Documents/Docs/a.md", "edits": [{"op": "insert", "at": "end", "markdown": "World"}]})).unwrap();
        assert_eq!(read(&d), "Hello\n\nWorld\n");
        std::fs::write(d.path().join("Documents/Docs/a.md"), "Hello\n\nWorld!\n").unwrap();
        let Some(UndoEntry::Revert {
            path,
            before,
            after,
        }) = run.undo
        else {
            panic!()
        };
        assert!(revert(&ctx, &path, &before, &after).is_err());
        assert_eq!(read(&d), "Hello\n\nWorld!\n");
    }

    #[test]
    fn quotes_must_be_unique_and_inserts_keep_lists_tight() {
        let (d, ctx, r) = setup("- a\n- b\n\nx and x\n");
        let err = call(&r, &ctx, "doc_edit", json!({"path": "~/Documents/Docs/a.md", "edits": [{"op": "replace_text", "find": "x", "with": "y"}]})).unwrap_err();
        assert!(err.to_string().contains("2 times"));
        let a = id_of(&ctx, &r, "- a");
        let b = id_of(&ctx, &r, "- b");
        call(
            &r,
            &ctx,
            "doc_edit",
            json!({"path": "~/Documents/Docs/a.md", "edits": [
                {"op": "insert", "after": a, "markdown": "- a2"},
                {"op": "insert", "after": b, "markdown": "Para"},
                {"op": "insert", "at": "start", "markdown": "# Title"}
            ]}),
        )
        .unwrap();
        assert_eq!(read(&d), "# Title\n\n- a\n- a2\n- b\n\nPara\n\nx and x\n");
    }

    fn edit(text: &str, edits: Value) -> Result<String, ToolError> {
        let (d, ctx, r) = setup(text);
        call(
            &r,
            &ctx,
            "doc_edit",
            json!({"path": "~/Documents/Docs/a.md", "edits": edits}),
        )?;
        Ok(read(&d))
    }

    fn ids(text: &str) -> Vec<String> {
        Doc::parse(text).blocks.into_iter().map(|b| b.id).collect()
    }

    #[test]
    fn deleting_never_merges_the_neighbours() {
        for (text, at, want) in [
            ("Para1\n# H\nPara2\n", 1, "Para1\n\nPara2\n"),
            ("- item\n# H\npara\n", 1, "- item\n\npara\n"),
            ("Para1\n```\ncode\n```\nPara2\n", 1, "Para1\n\nPara2\n"),
        ] {
            let id = ids(text)[at].clone();
            assert_eq!(
                edit(text, json!([{"op": "delete", "id": id}])).unwrap(),
                want,
                "{text:?}"
            );
        }
    }

    #[test]
    fn an_unclosed_code_block_is_refused() {
        let text = "A\n\nB\n\nC\n";
        let a = ids(text)[0].clone();
        let err = edit(
            text,
            json!([{"op": "replace", "id": a, "markdown": "```\ncode"}]),
        )
        .unwrap_err();
        assert!(err.to_string().contains("close it"), "{err}");
    }

    #[test]
    fn setext_headings_stay_one_block() {
        let text = "Title\n-----\n\nBody\n";
        let doc = Doc::parse(text);
        assert_eq!(doc.blocks[0].kind, Kind::Heading(2));
        let t = doc.blocks[0].id.clone();
        let out = edit(
            text,
            json!([{"op": "insert", "after": t, "markdown": "Hello"}]),
        )
        .unwrap();
        assert_eq!(out, "Title\n-----\n\nHello\n\nBody\n");
    }

    #[test]
    fn ids_are_those_of_the_document_before_the_call() {
        let text = "A\n\n---\n\nB\n\n---\n\nC\n\n---\n\nD\n";
        let i = ids(text);
        let (r1, r2) = (i[1].clone(), i[3].clone());
        assert_eq!(r2, format!("{r1}-2"));
        let out = edit(
            text,
            json!([{"op": "delete", "id": r1}, {"op": "delete", "id": r2}]),
        )
        .unwrap();
        assert_eq!(out, "A\n\nB\n\nC\n\n---\n\nD\n");
        // Viser deux fois le même bloc : refusé, rien n'est écrit.
        let a = i[0].clone();
        let err = edit(
            text,
            json!([{"op": "replace", "id": a, "markdown": "A2"}, {"op": "delete", "id": a}]),
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("earlier edit in this call"),
            "{err}"
        );
    }

    #[test]
    fn crlf_files_stay_crlf_and_markers_are_dropped() {
        let text = "- x\r\n- y\r\n";
        let x = ids("- x\n- y\n")[0].clone();
        let md = format!("<!-- {x} -->\n- new");
        let out = edit(text, json!([{"op": "insert", "after": x, "markdown": md}])).unwrap();
        assert_eq!(out, "- x\r\n- new\r\n- y\r\n");
    }

    #[test]
    fn doc_tools_are_for_agents_and_need_file_rights() {
        let r = Registry::standard();
        let edit = r.get("doc_edit").unwrap();
        let caps = edit
            .required(&json!({"path": "~/Documents/Docs/a.md", "edits": []}))
            .unwrap();
        assert_eq!(caps[0].to_string(), "fs:~/Documents/Docs/a.md:read");
        assert_eq!(caps[1].to_string(), "fs:~/Documents/Docs/a.md:write");
        assert!(edit.reversible());
        let read = r.get("doc_read").unwrap();
        assert_eq!(read.effect(), ToolEffect::Read);
    }
}
