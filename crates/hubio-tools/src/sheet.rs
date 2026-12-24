//! Des classeurs comme un tableur : feuilles, cellules A1, formules Excel,
//! mise en forme. Les agents les lisent (`sheet_read`) et les modifient
//! par une liste d'éditions (`sheet_edit`), gardée par la révision lue ;
//! l'app Tables les montre (`sheet_view`) et les modifie pour
//! l'utilisateur (`sheet_save`). Voir docs/tables.md.
//!
//! - **Le moteur** : IronCalc (Rust, MIT/Apache), qui calcule les formules
//!   et lit et écrit le .xlsx. Le fichier reste la vérité ; le cœur l'ouvre
//!   à chaque appel.
//! - **Un .xlsx** sous `~/` (`~/Documents/Tables/<nom>.xlsx` pour l'app).
//!   Un .csv s'ouvre aussi, en une feuille de valeurs (sans formule ni
//!   mise en forme, que le format ne garde pas).
//! - **Les révisions** : la base des documents ([`crate::doc_store`]) garde
//!   le contenu des cellules de chaque version (texte canonique), son
//!   auteur et sa révision. Une écriture donne la révision qu'elle a lue
//!   (`base`) : si quelqu'un a modifié le classeur depuis, elle est
//!   refusée. L'app dit ainsi ce qu'un agent a changé depuis une version.
//! - **Défaisable** : la version d'avant est gardée comme pour `doc_edit`
//!   ([`UndoEntry::Revert`]) ; un classeur créé se supprime
//!   ([`UndoEntry::Remove`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use hubio_manifest::Capability;
use ironcalc::base::cell::CellValue;
use ironcalc::base::expressions::types::Area;
use ironcalc::base::types::{CellType, HorizontalAlignment};
use ironcalc::base::{Model, UserModel};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::doc::{digest_bytes, keep_bytes, ok, replace_bytes, store_error};
use crate::doc_store::{Author, DocStore};
use crate::{
    HomePath, Tool, ToolContext, ToolEffect, ToolError, ToolRun, UndoEntry, parse, schema_of,
};

pub const CREATE_TOOL: &str = "sheet_create";
pub const READ_TOOL: &str = "sheet_read";
pub const EDIT_TOOL: &str = "sheet_edit";
pub const VIEW_TOOL: &str = "sheet_view";
pub const SAVE_TOOL: &str = "sheet_save";

/// Un classeur : 5 Mo au plus sur le disque.
const MAX_FILE: usize = 5 * 1024 * 1024;
/// Cellules remplies dans un classeur.
const MAX_CELLS: usize = 200_000;
/// Cellules d'une lecture d'agent, et d'une vue de l'app.
const MAX_READ: usize = 5_000;
const MAX_VIEW: usize = 200_000;
/// Éditions d'un appel, et cellules qu'elles écrivent.
const MAX_EDITS: usize = 64;
const MAX_WRITE: usize = 10_000;
/// Les dernières lignes et colonnes d'une feuille (comme Excel).
const LAST_ROW: i32 = 1_048_576;
const LAST_COLUMN: i32 = 16_384;
const LANGUAGE: &str = "en";
const LOCALE: &str = "en";
const TIMEZONE: &str = "UTC";

pub(crate) fn tools() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(SheetCreate),
        Arc::new(SheetRead),
        Arc::new(SheetEdit),
    ]
}

pub(crate) fn app_tools() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(SheetCreate),
        Arc::new(SheetView),
        Arc::new(SheetSave),
    ]
}

fn invalid(msg: impl Into<String>) -> ToolError {
    ToolError::Invalid(msg.into())
}

fn store(ctx: &ToolContext) -> Result<&DocStore, ToolError> {
    ctx.docs().map(|s| s.as_ref()).ok_or_else(|| {
        ToolError::Failed("sheets need the document store, which is not open".into())
    })
}

// ---- Adresses ---------------------------------------------------------------

/// `B` → 2, `AA` → 27.
fn column_number(s: &str) -> Option<i32> {
    if s.is_empty() || s.len() > 3 || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut n: i32 = 0;
    for b in s.bytes() {
        n = n * 26 + i32::from(b.to_ascii_uppercase() - b'A' + 1);
    }
    (n <= LAST_COLUMN).then_some(n)
}

/// 2 → `B`, 27 → `AA`.
pub(crate) fn column_name(mut n: i32) -> String {
    let mut out = Vec::new();
    while n > 0 {
        let r = (n - 1) % 26;
        out.push(b'A' + r as u8);
        n = (n - 1) / 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn address(row: i32, column: i32) -> String {
    format!("{}{row}", column_name(column))
}

/// `B12` → (12, 2).
fn cell(s: &str) -> Result<(i32, i32), ToolError> {
    let s = s.trim();
    let split = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    let (letters, digits) = s.split_at(split);
    let column = column_number(letters);
    let row = digits
        .parse::<i32>()
        .ok()
        .filter(|r| (1..=LAST_ROW).contains(r));
    match (row, column) {
        (Some(r), Some(c)) => Ok((r, c)),
        _ => Err(invalid(format!(
            "\"{s}\" is not a cell (write it like B12, with no $ and no sheet name)"
        ))),
    }
}

/// Une plage `A1:C4` (ou une cellule) : (ligne, colonne) du haut à gauche
/// et du bas à droite.
type Corners = ((i32, i32), (i32, i32));

fn range(s: &str) -> Result<Corners, ToolError> {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    let (r1, c1) = cell(a)?;
    let (r2, c2) = cell(b)?;
    Ok(((r1.min(r2), c1.min(c2)), (r1.max(r2), c1.max(c2))))
}

/// Des lignes `3:4` ou `3`.
fn rows_span(s: &str) -> Result<(i32, i32), ToolError> {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    let p = |x: &str| {
        x.trim()
            .parse::<i32>()
            .ok()
            .filter(|r| (1..=LAST_ROW).contains(r))
            .ok_or_else(|| invalid(format!("\"{s}\" is not a row span (like 3:4)")))
    };
    let (a, b) = (p(a)?, p(b)?);
    Ok((a.min(b), a.max(b)))
}

/// Des colonnes `B:C` ou `B`.
fn columns_span(s: &str) -> Result<(i32, i32), ToolError> {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    let p = |x: &str| {
        column_number(x.trim())
            .ok_or_else(|| invalid(format!("\"{s}\" is not a column span (like B:C)")))
    };
    let (a, b) = (p(a)?, p(b)?);
    Ok((a.min(b), a.max(b)))
}

// ---- Le classeur --------------------------------------------------------------

/// The width of a column nobody sized, in pixels.
const DEFAULT_WIDTH: f64 = 90.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Xlsx,
    Csv,
}

fn kind_of(path: &HomePath) -> Result<Kind, ToolError> {
    let t = path.tilde();
    if t.starts_with("~/.hubio") {
        return Err(invalid(format!("{t}: forbidden")));
    }
    let ext = path
        .file_name()
        .and_then(|n| n.rsplit_once('.'))
        .map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("xlsx") => Ok(Kind::Xlsx),
        Some("csv") => Ok(Kind::Csv),
        _ => Err(invalid(format!(
            "{t}: a workbook is an .xlsx file (or a .csv)"
        ))),
    }
}

struct Book {
    model: UserModel<'static>,
    kind: Kind,
    /// Les octets lus sur le disque (pour la copie d'avant).
    bytes: Vec<u8>,
    /// Ce que le fichier contient et qu'IronCalc ne garderait pas en
    /// l'enregistrant (graphiques, commentaires…) : le classeur se lit, mais
    /// ne s'écrit pas ici.
    lost: Vec<&'static str>,
}

/// Au plus 100 Mo une fois décompressé (une bombe zip ne passe pas).
const MAX_UNZIPPED: u64 = 100 * 1024 * 1024;

/// A sheet without the type of its cells that hold nothing: the engine reads
/// `<c r="B10" s="4" t="n"/>`, as many programs write a cell that only has a
/// format, as a 0. `None`: there is none.
fn without_empty_types(xml: &str) -> Option<String> {
    let mut out = String::new();
    let mut done = 0;
    let mut at = 0;
    while let Some(found) = xml[at..].find("<c ") {
        let start = at + found;
        let end = start + xml[start..].find('>')?;
        at = end;
        let (tag, after) = (&xml[start..end], &xml[end + 1..]);
        let empty = tag.ends_with('/')
            || ["</c>", "<v/></c>", "<v></v></c>", "<v /></c>"]
                .iter()
                .any(|e| after.starts_with(e));
        if empty && let Some(t) = tag.find(" t=\"n\"") {
            out.push_str(&xml[done..start + t]);
            done = start + t + " t=\"n\"".len();
        }
    }
    if done == 0 {
        return None;
    }
    out.push_str(&xml[done..]);
    Some(out)
}

/// The same workbook, with these files of it in place of its own.
fn with_files(bytes: &[u8], files: &[(usize, String)]) -> zip::result::ZipResult<Vec<u8>> {
    use std::io::{Cursor, Write};
    let mut from = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::with_capacity(bytes.len())));
    for i in 0..from.len() {
        let file = from.by_index_raw(i)?;
        let Some((_, text)) = files.iter().find(|(n, _)| *n == i) else {
            out.raw_copy_file(file)?;
            continue;
        };
        let name = file.name()?.into_owned();
        drop(file);
        out.start_file(name, zip::write::SimpleFileOptions::default())?;
        out.write_all(text.as_bytes())?;
    }
    Ok(out.finish()?.into_inner())
}

/// What an .xlsx holds and Tables would lose when it saves it, and the bytes
/// to read it from if they need a change ([`without_empty_types`]).
#[allow(clippy::type_complexity)]
fn kept_out(bytes: &[u8]) -> Result<(Vec<&'static str>, Option<Vec<u8>>), String> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut total = 0u64;
    let mut lost = std::collections::BTreeSet::new();
    let mut sheets = Vec::new();
    let mut changed = Vec::new();
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(|e| e.to_string())?;
        total = total.saturating_add(f.size());
        let name = f.name().map_err(|e| e.to_string())?.to_lowercase();
        if name.starts_with("xl/charts/") || name.starts_with("xl/chartsheets/") {
            lost.insert("charts");
        } else if name.starts_with("xl/drawings/") || name.starts_with("xl/media/") {
            lost.insert("drawings or pictures");
        } else if name.starts_with("xl/comments") || name.starts_with("xl/threadedcomments") {
            lost.insert("comments");
        } else if name.starts_with("xl/pivot") {
            lost.insert("pivot tables");
        } else if name.starts_with("xl/vbaproject") {
            lost.insert("macros");
        } else if name.starts_with("xl/worksheets/sheet") && name.ends_with(".xml") {
            sheets.push(i);
        }
    }
    if total > MAX_UNZIPPED {
        return Err("it is over 100 MB once unzipped".into());
    }
    for i in sheets {
        let mut xml = String::new();
        z.by_index(i)
            .map_err(|e| e.to_string())?
            .take(MAX_UNZIPPED)
            .read_to_string(&mut xml)
            .map_err(|e| e.to_string())?;
        for (tag, what) in [
            ("<dataValidations", "data validation"),
            ("<autoFilter", "filters"),
            ("<sheetProtection", "sheet protection"),
        ] {
            if xml.contains(tag) {
                lost.insert(what);
            }
        }
        if let Some(text) = without_empty_types(&xml) {
            changed.push((i, text));
        }
    }
    let read = (!changed.is_empty())
        .then(|| with_files(bytes, &changed).map_err(|e| e.to_string()))
        .transpose()?;
    Ok((lost.into_iter().collect(), read))
}

fn read_file(ctx: &ToolContext, path: &HomePath) -> Result<Vec<u8>, ToolError> {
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
    if meta.len() as usize > MAX_FILE {
        return Err(ToolError::Failed(format!(
            "{} is over 5 MB: too large to open here",
            path.tilde()
        )));
    }
    Ok(ctx.home().read(path.relative())?)
}

fn sheet_name_of(path: &HomePath) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.rsplit_once('.').map(|(s, _)| s.to_owned()))
        .unwrap_or_default();
    let clean: String = name
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | '*' | '?' | '/' | '\\' | ':'))
        .take(31)
        .collect();
    if clean.trim().is_empty() {
        "Sheet1".into()
    } else {
        clean.trim().to_owned()
    }
}

fn open(ctx: &ToolContext, path: &HomePath) -> Result<Book, ToolError> {
    let kind = kind_of(path)?;
    let bytes = read_file(ctx, path)?;
    open_bytes(path, kind, bytes)
}

fn open_bytes(path: &HomePath, kind: Kind, bytes: Vec<u8>) -> Result<Book, ToolError> {
    let mut lost = Vec::new();
    let model = match kind {
        Kind::Xlsx => {
            let (kept_out, changed) = kept_out(&bytes).map_err(|e| {
                ToolError::Failed(format!("{} can't be read as a workbook: {e}", path.tilde()))
            })?;
            lost = kept_out;
            let from = changed.as_deref().unwrap_or(&bytes);
            let name = sheet_name_of(path);
            let wb = ironcalc::import::load_from_xlsx_bytes(from, &name, LOCALE, TIMEZONE)
                .map_err(|e| {
                    ToolError::Failed(format!("{} can't be read as a workbook: {e}", path.tilde()))
                })?;
            let model = Model::from_workbook(wb, LANGUAGE).map_err(|e| {
                ToolError::Failed(format!("{} can't be read as a workbook: {e}", path.tilde()))
            })?;
            let mut um = UserModel::from_model(model);
            um.evaluate();
            um
        }
        Kind::Csv => {
            let text = String::from_utf8(bytes.clone())
                .map_err(|_| ToolError::Failed(format!("{} is not UTF-8 text", path.tilde())))?;
            let text = text.replace("\r\n", "\n");
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            let mut um = UserModel::new_empty("Workbook", LOCALE, TIMEZONE, LANGUAGE)
                .map_err(ToolError::Failed)?;
            um.rename_sheet(0, &sheet_name_of(path)).ok();
            um.pause_evaluation();
            let mut n = 0usize;
            for (r, rec) in crate::csv::records(text).iter().enumerate() {
                for (c, field) in crate::csv::fields(rec).iter().enumerate() {
                    if field.is_empty() {
                        continue;
                    }
                    n += 1;
                    if n > MAX_CELLS {
                        return Err(ToolError::Failed(format!(
                            "{} has over {MAX_CELLS} cells",
                            path.tilde()
                        )));
                    }
                    um.set_user_input(0, r as i32 + 1, c as i32 + 1, &csv_input(field))
                        .map_err(ToolError::Failed)?;
                }
            }
            um.resume_evaluation();
            um.evaluate();
            um
        }
    };
    let book = Book {
        model,
        kind,
        bytes,
        lost,
    };
    if book.cell_count() > MAX_CELLS {
        return Err(ToolError::Failed(format!(
            "{} has over {MAX_CELLS} cells",
            path.tilde()
        )));
    }
    Ok(book)
}

/// Une valeur lue d'un .csv entre comme du texte, sauf un nombre écrit
/// tel que le tableur le réécrirait (`12`, `-3.5`) : `50%`, `1,000`,
/// `true`, une date, `01234`, une formule venue d'ailleurs restent le texte
/// du fichier, et se réécrivent à l'identique.
fn csv_input(field: &str) -> String {
    if let Ok(n) = field.parse::<f64>()
        && n.is_finite()
        // The workbook writes the very small and very large ones as 1e-6.
        && (n == 0.0 || (1e-4..1e15).contains(&n.abs()))
    {
        let canonical = if n.fract() == 0.0 && n.abs() < 1e15 {
            format!("{}", n as i64)
        } else {
            format!("{n}")
        };
        let digits = field.chars().filter(char::is_ascii_digit).count();
        if canonical == field && digits <= 15 {
            return field.to_owned();
        }
    }
    format!("'{field}")
}

/// Un texte qui, retapé dans un classeur, pourrait devenir autre chose : un
/// nombre, un montant, une date (« 02139 », « 5 Jan 2026 »), un booléen. Une
/// adresse (« 12 main street ») reste ce qu'elle est.
fn would_change(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    if t == "true" || t == "false" {
        return true;
    }
    const WORDS: [&str; 15] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec", "am",
        "pm", "e",
    ];
    t.contains(|c: char| c.is_ascii_digit())
        && t.split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty())
            .all(|w| {
                WORDS
                    .iter()
                    .any(|m| w == *m || (m.len() == 3 && w.starts_with(m)))
            })
}

impl Book {
    fn sheets(&self) -> Vec<String> {
        self.model
            .get_worksheets_properties()
            .into_iter()
            .map(|p| p.name)
            .collect()
    }

    fn sheet(&self, name: &str) -> Result<u32, ToolError> {
        let names = self.sheets();
        names
            .iter()
            .position(|n| n == name)
            .or_else(|| names.iter().position(|n| n.eq_ignore_ascii_case(name)))
            .map(|i| i as u32)
            .ok_or_else(|| {
                invalid(format!(
                    "no sheet named \"{name}\" (the sheets are: {})",
                    names.join(", ")
                ))
            })
    }

    fn model(&self) -> &Model<'_> {
        self.model.get_model()
    }

    /// Les cellules remplies d'une feuille, triées par ligne puis colonne.
    fn filled(&self, sheet: u32) -> Vec<(i32, i32)> {
        let mut out: Vec<(i32, i32)> = self
            .model()
            .get_all_cells()
            .into_iter()
            .filter(|c| c.index == sheet)
            .map(|c| (c.row, c.column))
            .filter(|(r, c)| self.input(sheet, *r, *c).is_some())
            .collect();
        out.sort_unstable();
        out
    }

    fn cell_count(&self) -> usize {
        self.model().get_all_cells().len()
    }

    /// Ce que la cellule contient, tel qu'on le taperait (une formule avec
    /// son `=`), ou `None` si elle est vide.
    fn input(&self, sheet: u32, row: i32, column: i32) -> Option<String> {
        let model = self.model();
        if let Ok(Some(f)) = model.get_cell_formula(sheet, row, column) {
            return Some(f);
        }
        if model.is_empty_cell(sheet, row, column).unwrap_or(true) {
            return None;
        }
        // Avec son « ' » de tête quand le texte est forcé.
        let text = self.model.get_cell_content(sheet, row, column).ok()?;
        // Un texte qui, retapé, deviendrait un nombre ou une date (« 02139 »
        // venu d'un autre logiciel) : avec un « ' », pour rester lui-même
        // quand on le copie, qu'on défait ou qu'un agent le réécrit.
        let is_text = matches!(
            model.get_cell_value_by_index(sheet, row, column),
            Ok(CellValue::String(_))
        );
        if is_text && !text.starts_with('\'') && would_change(&text) {
            return Some(format!("'{text}"));
        }
        Some(text)
    }

    /// La plus petite plage qui contient toutes les cellules remplies.
    fn filled_range(&self, sheet: u32) -> Option<((i32, i32), (i32, i32))> {
        let cells = self.filled(sheet);
        let (r1, r2) = (cells.first()?.0, cells.last()?.0);
        let c1 = cells.iter().map(|c| c.1).min()?;
        let c2 = cells.iter().map(|c| c.1).max()?;
        Some(((r1, c1), (r2, c2)))
    }

    /// Room for what an agent just wrote: the columns nobody sized grow to
    /// their texts, up to a limit. The user sees whole words, here and in any
    /// other spreadsheet app. A title alone on its row does not count: it goes
    /// on over the empty cells after it.
    fn fit(&mut self, sheet: u32, columns: std::ops::RangeInclusive<i32>) {
        let cells = self.filled(sheet);
        let mut per_row: BTreeMap<i32, usize> = BTreeMap::new();
        for (r, _) in &cells {
            *per_row.entry(*r).or_default() += 1;
        }
        // One column of words: a list, not titles.
        let list = per_row.values().all(|n| *n == 1);
        let mut widest: BTreeMap<i32, usize> = BTreeMap::new();
        for (r, c) in cells {
            if !columns.contains(&c) || (per_row[&r] < 2 && !list) {
                continue;
            }
            let shown = self
                .model()
                .get_formatted_cell_value(sheet, r, c)
                .unwrap_or_default();
            let long = shown.lines().map(|l| l.chars().count()).max().unwrap_or(0);
            let known = widest.entry(c).or_default();
            *known = long.max(*known);
        }
        for (c, long) in widest {
            let width = (long as f64 * 7.4 + 22.0).min(320.0).round();
            let own = self.model().get_column_width(sheet, c).unwrap_or(width);
            if (own - DEFAULT_WIDTH).abs() < 0.5 && width > own {
                // Only a comfort: the cells are written whatever happens.
                let _ = self.model.set_columns_width(sheet, c, c, width);
            }
        }
    }

    /// The first row of a table an agent makes, when it reads as headings.
    fn has_headings(&self, sheet: u32) -> Option<i32> {
        let ((r1, c1), (r2, c2)) = self.filled_range(sheet)?;
        let texts = (c1..=c2).all(|c| {
            matches!(
                self.model().get_cell_value_by_index(sheet, 1, c),
                Ok(CellValue::String(t)) if !t.trim().is_empty()
            )
        });
        (r1 == 1 && c1 == 1 && c2 > 1 && r2 > 1 && texts).then_some(c2)
    }

    /// La valeur d'une cellule, pour un agent : comme Claude Sheets.
    fn value(&self, sheet: u32, row: i32, column: i32) -> Value {
        let model = self.model();
        let shown = model
            .get_formatted_cell_value(sheet, row, column)
            .unwrap_or_default();
        let raw = match model.get_cell_type(sheet, row, column) {
            Ok(CellType::ErrorValue) => json!({"error": shown}),
            _ => match model.get_cell_value_by_index(sheet, row, column) {
                Ok(CellValue::Number(n)) => {
                    let general = self
                        .model
                        .get_cell_style(sheet, row, column)
                        .map(|s| s.num_fmt.eq_ignore_ascii_case("general"))
                        .unwrap_or(true);
                    let plain = number_json(n);
                    if general || shown == format!("{plain}") {
                        plain
                    } else {
                        json!({"number": plain, "shown": shown})
                    }
                }
                Ok(CellValue::Boolean(b)) => json!(b),
                Ok(CellValue::String(s)) => json!(s),
                _ => Value::Null,
            },
        };
        match model.get_cell_formula(sheet, row, column) {
            Ok(Some(f)) => json!({"formula": f, "value": raw}),
            _ => raw,
        }
    }

    /// Le texte canonique des cellules : ce que la base des documents
    /// garde de chaque version.
    fn canonical(&self) -> String {
        let mut out = String::new();
        for (i, name) in self.sheets().iter().enumerate() {
            out.push_str("S\t");
            out.push_str(&escape(name));
            out.push('\n');
            for (r, c) in self.filled(i as u32) {
                if let Some(v) = self.input(i as u32, r, c) {
                    out.push_str(&address(r, c));
                    out.push('\t');
                    out.push_str(&escape(&v));
                    out.push('\n');
                }
            }
        }
        out
    }

    /// Ce qu'une cellule écrit dans un .csv : le texte tel qu'il est, un
    /// nombre mis en forme tel qu'il s'affiche (`50%` reste `50%`).
    fn csv_field(&self, sheet: u32, r: i32, c: i32, path: &HomePath) -> Result<String, ToolError> {
        let v = self.input(sheet, r, c).unwrap_or_default();
        if v.starts_with('=') {
            return Err(invalid(format!(
                "{} is a .csv, which keeps values only, not formulas ({} holds one): make an .xlsx workbook for formulas",
                path.tilde(),
                address(r, c)
            )));
        }
        if let Some(text) = v.strip_prefix('\'') {
            return Ok(text.to_owned());
        }
        let general = self
            .model
            .get_cell_style(sheet, r, c)
            .map(|s| s.num_fmt.eq_ignore_ascii_case("general"))
            .unwrap_or(true);
        if !general
            && matches!(
                self.model().get_cell_type(sheet, r, c),
                Ok(CellType::Number)
            )
        {
            return Ok(self
                .model()
                .get_formatted_cell_value(sheet, r, c)
                .unwrap_or(v));
        }
        Ok(v)
    }

    fn to_bytes(&self, path: &HomePath) -> Result<Vec<u8>, ToolError> {
        match self.kind {
            Kind::Xlsx => {
                let cursor = std::io::Cursor::new(Vec::new());
                let cursor = ironcalc::export::save_xlsx_to_writer(self.model(), cursor)
                    .map_err(|e| ToolError::Failed(format!("the workbook can't be saved: {e}")))?;
                Ok(cursor.into_inner())
            }
            Kind::Csv => {
                if self.sheets().len() > 1 {
                    return Err(invalid(format!(
                        "{} is a .csv, which holds one sheet: make an .xlsx workbook for several",
                        path.tilde()
                    )));
                }
                let cells = self.filled(0);
                let rows = cells.last().map_or(0, |c| c.0);
                let cols = cells.iter().map(|c| c.1).max().unwrap_or(0);
                if i64::from(rows) * i64::from(cols) > 5_000_000 {
                    return Err(invalid(format!(
                        "{} is a .csv: its cells would span {} (too large for a .csv); make an .xlsx workbook",
                        path.tilde(),
                        address(rows, cols)
                    )));
                }
                // Comme le fichier lu : sa marque d'ordre, ses fins de ligne.
                let crlf = self.bytes.windows(2).any(|w| w == b"\r\n");
                let mut out = String::new();
                if self.bytes.starts_with("\u{feff}".as_bytes()) {
                    out.push('\u{feff}');
                }
                let mut next = 0;
                for r in 1..=rows {
                    let start = next;
                    while next < cells.len() && cells[next].0 == r {
                        next += 1;
                    }
                    let mut record = if start == next {
                        // Une ligne sans rien : une ligne blanche.
                        "\n".to_owned()
                    } else {
                        let mut line = vec![String::new(); cols as usize];
                        for &(_, c) in &cells[start..next] {
                            line[c as usize - 1] = self.csv_field(0, r, c, path)?;
                        }
                        crate::csv::record(&line)
                    };
                    if crlf {
                        record = format!("{}\r\n", record.strip_suffix('\n').unwrap_or(&record));
                    }
                    out.push_str(&record);
                }
                Ok(out.into_bytes())
            }
        }
    }
}

fn number_json(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        json!(n as i64)
    } else {
        serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Le texte canonique relu : (feuille, adresse) → contenu.
fn cells_of(text: &str) -> BTreeMap<(String, String), String> {
    let mut out = BTreeMap::new();
    let mut sheet = String::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("S\t") {
            sheet = unescape(name);
        } else if let Some((a, v)) = line.split_once('\t') {
            out.insert((sheet.clone(), a.to_owned()), unescape(v));
        }
    }
    out
}

/// Le classeur ouvert et rapproché de la base : sa révision.
fn sync(store: &DocStore, tilde: &str, book: &Book) -> Result<i64, ToolError> {
    store
        .sync(tilde, &book.canonical(), "", &[], Author::Import)
        .map_err(store_error)?;
    revision(store, tilde)
}

fn revision(store: &DocStore, tilde: &str) -> Result<i64, ToolError> {
    Ok(store
        .blocks(tilde)
        .map_err(store_error)?
        .map_or(0, |(rev, _)| rev))
}

// ---- sheet_create -------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewSheet {
    /// The sheet's name, 1 to 31 characters.
    name: String,
    /// First cells, from A1: rows of values, as in writeCells.
    #[serde(default)]
    rows: Vec<Vec<Value>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateArgs {
    /// The new workbook, an .xlsx file, for example "~/Documents/Tables/Budget.xlsx".
    path: String,
    /// Its sheets, in order (default: one blank sheet, "Sheet1").
    #[serde(default)]
    sheets: Vec<NewSheet>,
}

struct SheetCreate;

impl Tool for SheetCreate {
    fn name(&self) -> &'static str {
        CREATE_TOOL
    }
    fn description(&self) -> &'static str {
        "Creates a workbook (an .xlsx file, like a spreadsheet) with its sheets and optional first cells from A1: values, or formulas such as \"=SUM(B2:B9)\". The user sees it in the Tables app (~/Documents/Tables/). Refuses to overwrite a file. Undoable."
    }
    fn input_schema(&self) -> Value {
        schema_of::<CreateArgs>()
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
        let a: CreateArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.path)?.capability("write")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        create(ctx, None, args)
    }
    fn run_for_task(
        &self,
        ctx: &ToolContext,
        task: u64,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        create(ctx, Some(task), args)
    }
}

fn create(ctx: &ToolContext, task: Option<u64>, args: &Value) -> Result<ToolRun, ToolError> {
    let a: CreateArgs = parse(args)?;
    let path = HomePath::parse(&a.path)?;
    if kind_of(&path)? != Kind::Xlsx {
        return Err(invalid("a new workbook is an .xlsx file"));
    }
    if a.sheets.len() > 50 {
        return Err(invalid("50 sheets at most at creation"));
    }
    let store = store(ctx)?;
    let tilde = path.tilde();
    let _held = store.hold(&tilde);
    let mut um =
        UserModel::new_empty("Workbook", LOCALE, TIMEZONE, LANGUAGE).map_err(ToolError::Failed)?;
    let mut book = {
        let sheets: Vec<NewSheet> = if a.sheets.is_empty() {
            vec![NewSheet {
                name: "Sheet1".into(),
                rows: Vec::new(),
            }]
        } else {
            a.sheets
        };
        for (i, s) in sheets.iter().enumerate() {
            check_sheet_name(&s.name)?;
            if i > 0 {
                um.new_sheet().map_err(ToolError::Failed)?;
            }
            um.rename_sheet(i as u32, &s.name)
                .map_err(|e| invalid(format!("sheet {i}: {e}")))?;
        }
        let mut book = Book {
            model: um,
            kind: Kind::Xlsx,
            bytes: Vec::new(),
            lost: Vec::new(),
        };
        let mut edits = Vec::new();
        for s in sheets {
            if !s.rows.is_empty() {
                edits.push(Edit::WriteCells {
                    sheet: s.name,
                    top_left: "A1".into(),
                    rows: s.rows,
                });
            }
        }
        apply_all(&mut book, &edits)?;
        book
    };
    book.model.evaluate();
    if task.is_some() {
        for i in 0..book.sheets().len() as u32 {
            if let Some(columns) = book.has_headings(i) {
                let area = Area {
                    sheet: i,
                    row: 1,
                    column: 1,
                    width: columns,
                    height: 1,
                };
                book.model
                    .update_range_style(&area, "font.b", "true")
                    .map_err(ToolError::Failed)?;
            }
            book.fit(i, 1..=LAST_COLUMN);
        }
    }
    let bytes = book.to_bytes(&path)?;
    if bytes.len() > MAX_FILE {
        return Err(invalid("the workbook would be over 5 MB"));
    }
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
                ToolError::Failed(format!(
                    "{tilde} already exists: pick another name, or change it with sheet_edit"
                ))
            } else {
                e.into()
            }
        })?;
    std::io::Write::write_all(&mut file, &bytes)?;
    drop(file);
    book.bytes = bytes;
    let canonical = book.canonical();
    // Un chemin que la base connaît encore (classeur défait, mis à la
    // corbeille) : une version neuve, à l'auteur de la création.
    let saved = (|| -> anyhow::Result<i64> {
        if store.blocks(&tilde)?.is_some() {
            let author = task.map_or(Author::User, Author::Task);
            store.commit(&tilde, &canonical, "", &[], Vec::new(), author)?;
        } else {
            let first = task.map_or(Author::Import, Author::Task);
            store.sync(&tilde, &canonical, "", &[], first)?;
        }
        Ok(store.blocks(&tilde)?.map_or(0, |(rev, _)| rev))
    })();
    let rev = match saved {
        Ok(rev) => rev,
        Err(e) => {
            let _ = ctx.home().remove_file(path.relative());
            return Err(store_error(e));
        }
    };
    let mut done = ok(json!({"path": tilde, "revision": rev, "sheets": book.sheets()}));
    done.undo = Some(UndoEntry::Remove { path: tilde });
    Ok(done)
}

fn check_sheet_name(name: &str) -> Result<(), ToolError> {
    let n = name.chars().count();
    if n == 0
        || n > 31
        || name.trim() != name
        || name
            .chars()
            .any(|c| matches!(c, '[' | ']' | '*' | '?' | '/' | '\\' | ':') || c.is_control())
    {
        return Err(invalid(format!(
            "sheet name \"{name}\": 1 to 31 characters, none of [ ] * ? / \\ :"
        )));
    }
    Ok(())
}

// ---- sheet_read ---------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    /// The workbook (.xlsx or .csv).
    path: String,
    /// A sheet's name. Without it: the list of sheets and the revision.
    #[serde(default)]
    sheet: Option<String>,
    /// Cells to read, like "A1:D20" (default: the sheet's filled range).
    #[serde(default)]
    range: Option<String>,
}

struct SheetRead;

impl Tool for SheetRead {
    fn name(&self) -> &'static str {
        READ_TOOL
    }
    fn description(&self) -> &'static str {
        "Reads a workbook (.xlsx, or a .csv). Without `sheet`: its revision and its sheets, each with filledRange (the smallest range holding every filled cell). With `sheet` (and `range` like \"A1:D20\", default its filledRange): the cells, row by row, keyed by row number; a formula reads as {\"formula\", \"value\"}, an error as {\"error\"}, a formatted number as {\"number\", \"shown\"}. At most 5000 cells per read."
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
        let store = store(ctx)?;
        let tilde = path.tilde();
        let held = store.hold(&tilde);
        let book = open(ctx, &path)?;
        let rev = sync(store, &tilde, &book)?;
        drop(held);
        let Some(sheet) = a.sheet else {
            let sheets: Vec<Value> = book
                .sheets()
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let i = i as u32;
                    let mut v = json!({"name": name});
                    if let Some(((r1, c1), (r2, c2))) = book.filled_range(i) {
                        v["filledRange"] =
                            json!(format!("{}:{}", address(r1, c1), address(r2, c2)));
                    }
                    let frozen_rows = book.model.get_frozen_rows_count(i).unwrap_or(0);
                    let frozen_cols = book.model.get_frozen_columns_count(i).unwrap_or(0);
                    if frozen_rows > 0 {
                        v["lastFrozenRow"] = json!(frozen_rows);
                    }
                    if frozen_cols > 0 {
                        v["lastFrozenColumn"] = json!(column_name(frozen_cols));
                    }
                    v
                })
                .collect();
            let mut out = json!({"path": tilde, "revision": rev, "sheets": sheets});
            if !book.lost.is_empty() {
                // Lisible, pas modifiable ici (sheet_edit le refuse).
                out["readOnly"] = json!(format!(
                    "has {} that Tables can't keep: it can't be changed here",
                    book.lost.join(", ")
                ));
            }
            return Ok(ok(out));
        };
        let i = book.sheet(&sheet)?;
        let Some(((r1, c1), (r2, c2))) = (match &a.range {
            Some(r) => Some(range(r)?),
            None => book.filled_range(i),
        }) else {
            return Ok(ok(
                json!({"path": tilde, "revision": rev, "sheet": sheet, "range": null, "rows": {}}),
            ));
        };
        let count = i64::from(r2 - r1 + 1) * i64::from(c2 - c1 + 1);
        if count > MAX_READ as i64 {
            return Err(invalid(format!(
                "{count} cells: read at most {MAX_READ} at a time (fewer rows)"
            )));
        }
        let mut rows = Map::new();
        let (mut last_r, mut last_c) = (0, 0);
        for r in r1..=r2 {
            let mut line = Vec::new();
            for c in c1..=c2 {
                let v = book.value(i, r, c);
                if !v.is_null() {
                    last_c = last_c.max(c);
                    last_r = r;
                }
                line.push(v);
            }
            rows.insert(r.to_string(), Value::Array(line));
        }
        // Les lignes et colonnes vides de la fin ne sont pas rendues.
        let rows: Map<String, Value> = if last_r == 0 {
            Map::new()
        } else {
            rows.into_iter()
                .filter(|(k, _)| k.parse::<i32>().is_ok_and(|r| r <= last_r))
                .map(|(k, v)| {
                    let mut cells = v.as_array().cloned().unwrap_or_default();
                    cells.truncate((last_c - c1 + 1) as usize);
                    (k, Value::Array(cells))
                })
                .collect()
        };
        let shown = if last_r == 0 {
            Value::Null
        } else {
            json!(format!("{}:{}", address(r1, c1), address(last_r, last_c)))
        };
        Ok(ok(json!({
            "path": tilde,
            "revision": rev,
            "sheet": book.sheets()[i as usize],
            "range": shown,
            "rows": rows,
        })))
    }
}

// ---- Les éditions -------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Edit {
    /// Writes a rectangle of cells from topLeft: each value a number, true/false, text as typed ("50%", "2026-03-15", "'02139" for text), a formula ("=SUM(B2:B9)"), or null to clear. A shorter row leaves the cells after it as they are.
    #[serde(rename_all = "camelCase")]
    WriteCells {
        sheet: String,
        top_left: String,
        rows: Vec<Vec<Value>>,
    },
    /// Clears what cells hold (values and formulas), keeping their format.
    ClearCells {
        sheet: String,
        range: String,
    },
    #[serde(rename_all = "camelCase")]
    InsertRows {
        sheet: String,
        beside_row: i32,
        side: RowSide,
        count: i32,
    },
    /// Deletes rows, like "3:4".
    DeleteRows {
        sheet: String,
        rows: String,
    },
    #[serde(rename_all = "camelCase")]
    InsertColumns {
        sheet: String,
        beside_column: String,
        side: ColumnSide,
        count: i32,
    },
    /// Deletes columns, like "B:C".
    DeleteColumns {
        sheet: String,
        columns: String,
    },
    AddSheet {
        name: String,
    },
    RenameSheet {
        sheet: String,
        name: String,
    },
    DeleteSheet {
        sheet: String,
    },
    /// Formats cells: bold, italic, underline, strike, textColor and fillColor ("#RRGGBB", "" to remove), horizontal (left, center, right, general), wrap, numberFormat (an Excel pattern such as "0.00", "#,##0", "0%", "$#,##0.00", "yyyy-mm-dd").
    FormatCells {
        sheet: String,
        ranges: Vec<String>,
        format: Format,
    },
    #[serde(rename_all = "camelCase")]
    SetColumnWidths {
        sheet: String,
        columns: String,
        width_in_pixels: f64,
    },
    /// Freezes the rows down to lastFrozenRow and the columns up to lastFrozenColumn (0 or "" unfreezes).
    #[serde(rename_all = "camelCase")]
    SetSheetSettings {
        sheet: String,
        #[serde(default)]
        last_frozen_row: Option<i32>,
        #[serde(default)]
        last_frozen_column: Option<String>,
    },
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum RowSide {
    Above,
    Below,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum ColumnSide {
    Left,
    Right,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Format {
    #[serde(default)]
    bold: Option<bool>,
    #[serde(default)]
    italic: Option<bool>,
    #[serde(default)]
    underline: Option<bool>,
    #[serde(default)]
    strike: Option<bool>,
    #[serde(default)]
    text_color: Option<String>,
    #[serde(default)]
    fill_color: Option<String>,
    #[serde(default)]
    horizontal: Option<String>,
    #[serde(default)]
    wrap: Option<bool>,
    #[serde(default)]
    number_format: Option<String>,
}

/// Une valeur à écrire, comme si on la tapait.
fn typed(v: &Value) -> Result<Option<String>, String> {
    Ok(match v {
        Value::Null => None,
        Value::Bool(b) => Some(if *b { "TRUE" } else { "FALSE" }.into()),
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => {
            if s.chars().count() > 32_767 {
                return Err("a text holds 32767 characters at most".into());
            }
            if s.starts_with('=') && s.len() > 8_192 {
                return Err("a formula holds 8192 bytes at most".into());
            }
            if s.is_empty() {
                None
            } else if (s.starts_with('+') || s.starts_with('-')) && !signed_number(s) {
                // « +33 6 12 », « - item » : du texte, pas une formule.
                Some(format!("'{s}"))
            } else {
                Some(s.clone())
            }
        }
        _ => return Err("a cell takes a number, true/false, text, a formula or null".into()),
    })
}

/// Un nombre signé que le tableur lit comme tel : « -12 », « +3.5 »,
/// « -15% », « -$1,200.50 ». Le reste, après un signe, serait une formule.
fn signed_number(s: &str) -> bool {
    let rest = &s[1..];
    rest.chars().any(|c| c.is_ascii_digit())
        && rest
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '%' | '$' | '€' | '£'))
}

fn hex_color(s: &str) -> Result<String, String> {
    if s.is_empty() {
        return Ok(String::new());
    }
    let ok = s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit());
    if ok {
        Ok(s.to_uppercase())
    } else {
        Err(format!("\"{s}\" is not a color like #FFAA00"))
    }
}

/// Applique les éditions dans l'ordre ; tout ou rien (le classeur n'est
/// enregistré que si toutes passent). Rend le nombre de cellules écrites.
fn apply_all(book: &mut Book, edits: &[Edit]) -> Result<usize, ToolError> {
    if edits.len() > MAX_EDITS {
        return Err(invalid(format!("{MAX_EDITS} edits at most per call")));
    }
    // La mise en forme touche chaque cellule de ses plages : 200 000 au
    // plus par appel, toutes éditions comprises.
    let mut styled = 0i64;
    for e in edits {
        if let Edit::FormatCells { ranges, .. } = e {
            for r in ranges {
                if let Ok(((r1, c1), (r2, c2))) = range(r) {
                    styled += i64::from(r2 - r1 + 1) * i64::from(c2 - c1 + 1);
                }
            }
        }
    }
    if styled > 200_000 {
        return Err(invalid(
            "format at most 200000 cells per call (a whole column is 1048576): give smaller ranges",
        ));
    }
    let mut written = 0usize;
    for (n, e) in edits.iter().enumerate() {
        apply(book, e, &mut written).map_err(|m| invalid(format!("edit {n}: {m}")))?;
        if written > MAX_WRITE {
            return Err(invalid(format!(
                "{MAX_WRITE} cells at most per call: send the rest in another"
            )));
        }
    }
    book.model.evaluate();
    if book.cell_count() > MAX_CELLS {
        return Err(invalid(format!(
            "a workbook holds {MAX_CELLS} cells at most"
        )));
    }
    Ok(written)
}

/// Où va une ligne (ou colonne) `n` quand on retire `a..=b` : nulle part si
/// elle est dedans.
fn shifted(n: i32, a: i32, b: i32) -> Option<i32> {
    if n < a {
        Some(n)
    } else if n > b {
        Some(n - (b - a + 1))
    } else {
        None
    }
}

/// IronCalc déplace les cellules en les retapant : un texte qui ressemble à
/// un nombre ou à une formule (« 02139 », « =x ») changerait de nature en
/// insérant ou retirant des lignes. On note les textes avant, et on remet
/// ceux qui ont changé, à leur nouvelle place, en texte.
fn keep_texts(
    book: &mut Book,
    sheet: u32,
    moved: impl Fn(i32, i32) -> Option<(i32, i32)>,
    op: impl FnOnce(&mut UserModel<'static>) -> Result<(), String>,
) -> Result<(), String> {
    let texts: Vec<((i32, i32), String)> = book
        .model()
        .get_all_cells()
        .into_iter()
        .filter(|c| c.index == sheet)
        .filter_map(|c| {
            let model = book.model();
            if let Ok(Some(_)) = model.get_cell_formula(sheet, c.row, c.column) {
                return None;
            }
            match model.get_cell_value_by_index(sheet, c.row, c.column) {
                Ok(CellValue::String(s)) => Some(((c.row, c.column), s)),
                _ => None,
            }
        })
        .collect();
    op(&mut book.model)?;
    for ((r, c), text) in texts {
        let Some((r, c)) = moved(r, c) else { continue };
        let same = book
            .model()
            .get_cell_formula(sheet, r, c)
            .ok()
            .flatten()
            .is_none()
            && matches!(
                book.model().get_cell_value_by_index(sheet, r, c),
                Ok(CellValue::String(ref s)) if *s == text
            );
        if !same {
            book.model
                .set_user_input(sheet, r, c, &format!("'{text}"))?;
        }
    }
    Ok(())
}

fn apply(book: &mut Book, e: &Edit, written: &mut usize) -> Result<(), String> {
    let sheet = |book: &Book, name: &str| book.sheet(name).map_err(|e| e.to_string());
    match e {
        Edit::WriteCells {
            sheet: s,
            top_left,
            rows,
        } => {
            let i = sheet(book, s)?;
            let (r0, c0) = cell(top_left).map_err(|e| e.to_string())?;
            // Une ligne plus courte laisse les cellules d'après comme elles sont.
            let width = rows.iter().map(Vec::len).max().unwrap_or(0);
            if i64::from(r0) + rows.len() as i64 - 1 > i64::from(LAST_ROW)
                || i64::from(c0) + width as i64 - 1 > i64::from(LAST_COLUMN)
            {
                return Err("the cells go past the sheet's last row or column".into());
            }
            let csv = book.kind == Kind::Csv;
            let m = &mut book.model;
            m.pause_evaluation();
            for (dr, line) in rows.iter().enumerate() {
                for (dc, v) in line.iter().enumerate() {
                    let (r, c) = (r0 + dr as i32, c0 + dc as i32);
                    let cell_name = address(r, c);
                    match typed(v).map_err(|e| format!("{cell_name}: {e}"))? {
                        // The file keeps what was typed: 01234 is not 1234.
                        Some(text) if csv && !text.starts_with(['=', '\'']) => m
                            .set_user_input(i, r, c, &csv_input(&text))
                            .map_err(|e| format!("{cell_name}: {e}"))?,
                        Some(text) => m
                            .set_user_input(i, r, c, &text)
                            .map_err(|e| format!("{cell_name}: {e}"))?,
                        None => {
                            let area = Area {
                                sheet: i,
                                row: r,
                                column: c,
                                width: 1,
                                height: 1,
                            };
                            // Une cellule déjà vide reste absente du fichier.
                            if !m.get_model().is_empty_cell(i, r, c).unwrap_or(true) {
                                m.range_clear_contents(&area)
                                    .map_err(|e| format!("{cell_name}: {e}"))?;
                            }
                        }
                    }
                    *written += 1;
                }
            }
            m.resume_evaluation();
        }
        Edit::ClearCells { sheet: s, range: r } => {
            let i = sheet(book, s)?;
            let ((r1, c1), (r2, c2)) = range(r).map_err(|e| e.to_string())?;
            // Seulement les cellules remplies : une grande plage vide ne
            // coûte rien et ne crée pas de cellules vides.
            let filled: Vec<(i32, i32)> = book
                .filled(i)
                .into_iter()
                .filter(|(r, c)| (r1..=r2).contains(r) && (c1..=c2).contains(c))
                .collect();
            for (r, c) in filled {
                let area = Area {
                    sheet: i,
                    row: r,
                    column: c,
                    width: 1,
                    height: 1,
                };
                book.model.range_clear_contents(&area)?;
                *written += 1;
            }
        }
        Edit::InsertRows {
            sheet: s,
            beside_row,
            side,
            count,
        } => {
            let i = sheet(book, s)?;
            if !(1..=1000).contains(count) || !(1..=LAST_ROW).contains(beside_row) {
                return Err("count is 1 to 1000, besideRow a row number".into());
            }
            let at = match side {
                RowSide::Above => *beside_row,
                RowSide::Below => beside_row + 1,
            };
            keep_texts(
                book,
                i,
                |r, c| Some((if r >= at { r + count } else { r }, c)),
                |m| m.insert_rows(i, at, *count),
            )?;
        }
        Edit::DeleteRows { sheet: s, rows } => {
            let i = sheet(book, s)?;
            let (a, b) = rows_span(rows).map_err(|e| e.to_string())?;
            keep_texts(
                book,
                i,
                |r, c| shifted(r, a, b).map(|r| (r, c)),
                |m| m.delete_rows(i, a, b - a + 1),
            )?;
        }
        Edit::InsertColumns {
            sheet: s,
            beside_column,
            side,
            count,
        } => {
            let i = sheet(book, s)?;
            let c = column_number(beside_column)
                .ok_or_else(|| format!("\"{beside_column}\" is not a column"))?;
            if !(1..=100).contains(count) {
                return Err("count is 1 to 100".into());
            }
            let at = match side {
                ColumnSide::Left => c,
                ColumnSide::Right => c + 1,
            };
            keep_texts(
                book,
                i,
                |r, c| Some((r, if c >= at { c + count } else { c })),
                |m| m.insert_columns(i, at, *count),
            )?;
        }
        Edit::DeleteColumns { sheet: s, columns } => {
            let i = sheet(book, s)?;
            let (a, b) = columns_span(columns).map_err(|e| e.to_string())?;
            keep_texts(
                book,
                i,
                |r, c| shifted(c, a, b).map(|c| (r, c)),
                |m| m.delete_columns(i, a, b - a + 1),
            )?;
        }
        Edit::AddSheet { name } => {
            check_sheet_name(name).map_err(|e| e.to_string())?;
            if book.sheets().iter().any(|n| n.eq_ignore_ascii_case(name)) {
                return Err(format!("a sheet is already named \"{name}\""));
            }
            if book.sheets().len() >= 200 {
                return Err("200 sheets at most".into());
            }
            book.model.new_sheet()?;
            let last = (book.sheets().len() - 1) as u32;
            book.model.rename_sheet(last, name)?;
        }
        Edit::RenameSheet { sheet: s, name } => {
            let i = sheet(book, s)?;
            check_sheet_name(name).map_err(|e| e.to_string())?;
            if book
                .sheets()
                .iter()
                .enumerate()
                .any(|(j, n)| j as u32 != i && n.eq_ignore_ascii_case(name))
            {
                return Err(format!("a sheet is already named \"{name}\""));
            }
            book.model.rename_sheet(i, name)?;
        }
        Edit::DeleteSheet { sheet: s } => {
            let i = sheet(book, s)?;
            if book.sheets().len() == 1 {
                return Err("a workbook keeps at least one sheet".into());
            }
            book.model.delete_sheet(i)?;
        }
        Edit::FormatCells {
            sheet: s,
            ranges,
            format,
        } => {
            let i = sheet(book, s)?;
            let mut paths: Vec<(&str, String)> = Vec::new();
            let flag = |b: bool| if b { "true" } else { "false" }.to_owned();
            if let Some(b) = format.bold {
                paths.push(("font.b", flag(b)));
            }
            if let Some(b) = format.italic {
                paths.push(("font.i", flag(b)));
            }
            if let Some(b) = format.underline {
                paths.push(("font.u", flag(b)));
            }
            if let Some(b) = format.strike {
                paths.push(("font.strike", flag(b)));
            }
            if let Some(c) = &format.text_color {
                paths.push(("font.color", hex_color(c)?));
            }
            if let Some(c) = &format.fill_color {
                paths.push(("fill.color", hex_color(c)?));
            }
            if let Some(h) = &format.horizontal {
                if !matches!(h.as_str(), "left" | "center" | "right" | "general") {
                    return Err("horizontal is left, center, right or general".into());
                }
                paths.push(("alignment.horizontal", h.clone()));
            }
            if let Some(w) = format.wrap {
                paths.push(("alignment.wrap_text", flag(w)));
            }
            if let Some(p) = &format.number_format {
                if p.is_empty() || p.len() > 255 {
                    return Err("numberFormat is a pattern like \"0.00\"".into());
                }
                paths.push(("num_fmt", p.clone()));
            }
            if paths.is_empty() {
                return Err("format names nothing to change".into());
            }
            for r in ranges {
                let ((r1, c1), (r2, c2)) = range(r).map_err(|e| e.to_string())?;
                if i64::from(r2 - r1 + 1) * i64::from(c2 - c1 + 1) > 100_000 {
                    return Err(format!("{r}: format at most 100000 cells at once"));
                }
                let area = Area {
                    sheet: i,
                    row: r1,
                    column: c1,
                    width: c2 - c1 + 1,
                    height: r2 - r1 + 1,
                };
                for (p, v) in &paths {
                    book.model.update_range_style(&area, p, v)?;
                }
            }
        }
        Edit::SetColumnWidths {
            sheet: s,
            columns,
            width_in_pixels,
        } => {
            let i = sheet(book, s)?;
            let (a, b) = columns_span(columns).map_err(|e| e.to_string())?;
            if !(8.0..=2000.0).contains(width_in_pixels) {
                return Err("widthInPixels is 8 to 2000".into());
            }
            book.model.set_columns_width(i, a, b, *width_in_pixels)?;
        }
        Edit::SetSheetSettings {
            sheet: s,
            last_frozen_row,
            last_frozen_column,
        } => {
            let i = sheet(book, s)?;
            if let Some(r) = last_frozen_row {
                if !(0..=1000).contains(r) {
                    return Err("lastFrozenRow is 0 to 1000".into());
                }
                book.model.set_frozen_rows_count(i, *r)?;
            }
            if let Some(c) = last_frozen_column {
                let n = if c.is_empty() {
                    0
                } else {
                    column_number(c).ok_or_else(|| format!("\"{c}\" is not a column"))?
                };
                if n > 100 {
                    return Err("lastFrozenColumn is A to CV".into());
                }
                book.model.set_frozen_columns_count(i, n)?;
            }
        }
    }
    Ok(())
}

// ---- sheet_edit / sheet_save -------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditArgs {
    /// The workbook (.xlsx, or a .csv for values only).
    path: String,
    /// The revision you last read (sheet_read) or wrote: refused if anyone changed the workbook since.
    base: i64,
    /// The edits, made in order: all land or none does.
    edits: Vec<Edit>,
}

struct SheetEdit;

impl Tool for SheetEdit {
    fn name(&self) -> &'static str {
        EDIT_TOOL
    }
    fn description(&self) -> &'static str {
        "Changes a workbook by a list of edits, made in order, all or none: writeCells (values, text as typed, formulas like \"=SUM(B2:B9)\", null clears), clearCells, insertRows, deleteRows, insertColumns, deleteColumns, addSheet, renameSheet, deleteSheet, formatCells, setColumnWidths, setSheetSettings (freeze). `base` is the revision you last read: if anyone changed the workbook since, nothing is written; read again. A wrong formula is not refused: it shows an error, listed in `errors`. Undoable."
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
        let path = HomePath::parse(&a.path)?;
        Ok(vec![path.capability("read")?, path.capability("write")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        edit(ctx, args, Author::Task(0))
    }
    fn run_for_task(
        &self,
        ctx: &ToolContext,
        task: u64,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        edit(ctx, args, Author::Task(task))
    }
}

struct SheetSave;

impl Tool for SheetSave {
    fn name(&self) -> &'static str {
        SAVE_TOOL
    }
    fn description(&self) -> &'static str {
        "For apps: changes a workbook for the user, with the same edits as sheet_edit, guarded by the revision the app showed (`base`)."
    }
    fn input_schema(&self) -> Value {
        schema_of::<EditArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["read", "write"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: EditArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        Ok(vec![path.capability("read")?, path.capability("write")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let mut done = edit(ctx, args, Author::User)?;
        done.undo = None;
        Ok(done)
    }
}

/// Why this `sheet_edit` would be refused as things stand: said before the
/// user is asked to allow it. Only the revision, which costs nothing to know.
pub fn edit_refused(ctx: &ToolContext, args: &Value) -> Option<String> {
    let a: EditArgs = parse(args).ok()?;
    let rev = revision(store(ctx).ok()?, &HomePath::parse(&a.path).ok()?.tilde()).ok()?;
    (rev != 0 && a.base != rev).then(|| {
        format!(
            "baseIsNotTheRevision: the workbook is at revision {rev} (you gave {}). Read the cells again (sheet_read), then send the edits with base {rev}. Nothing was written.",
            a.base
        )
    })
}

fn edit(ctx: &ToolContext, args: &Value, author: Author) -> Result<ToolRun, ToolError> {
    let a: EditArgs = parse(args)?;
    if a.edits.is_empty() {
        return Err(invalid("no edits"));
    }
    let path = HomePath::parse(&a.path)?;
    let store = store(ctx)?;
    let tilde = path.tilde();
    let _held = store.hold(&tilde);
    let mut book = open(ctx, &path)?;
    let rev = sync(store, &tilde, &book)?;
    if a.base != rev {
        return Err(invalid(format!(
            "baseIsNotTheRevision: the workbook is at revision {rev} (you gave {}): someone changed it since. Read the cells again, then send the edits with base {rev}. Nothing was written.",
            a.base
        )));
    }
    if !book.lost.is_empty() {
        return Err(invalid(format!(
            "{} has {} that Tables can't keep yet: saving it here would lose them, so it is read-only. Make a new workbook with sheet_create for changes.",
            tilde,
            book.lost.join(", ")
        )));
    }
    let before_canonical = book.canonical();
    let written = apply_all(&mut book, &a.edits)?;
    if matches!(author, Author::Task(_)) && book.kind == Kind::Xlsx {
        for e in &a.edits {
            if let Edit::WriteCells {
                sheet,
                top_left,
                rows,
            } = e
                && let Ok(i) = book.sheet(sheet)
                && let Ok((_, c)) = cell(top_left)
            {
                let wide = rows.iter().map(Vec::len).max().unwrap_or(0) as i32;
                book.fit(i, c..=c + wide - 1);
            }
        }
    }
    let after = book.to_bytes(&path)?;
    if after.len() > MAX_FILE {
        return Err(invalid("the workbook would be over 5 MB"));
    }
    // Le contenu tel qu'il se relira du fichier écrit (la prochaine lecture
    // le compare à celui-ci) : relu des octets, pas du modèle en mémoire.
    let canonical = open_bytes(&path, book.kind, after.clone())?.canonical();
    // Les formules écrites qui donnent une erreur : l'agent les voit.
    let mut errors = Vec::new();
    for e in &a.edits {
        if let Edit::WriteCells {
            sheet,
            top_left,
            rows,
        } = e
            && let Ok(i) = book.sheet(sheet)
            && let Ok((r0, c0)) = cell(top_left)
        {
            for (dr, line) in rows.iter().enumerate() {
                for (dc, v) in line.iter().enumerate() {
                    let (r, c) = (r0 + dr as i32, c0 + dc as i32);
                    if v.as_str().is_some_and(|s| s.starts_with('='))
                        && let Value::Object(o) = book.value(i, r, c)
                        && let Some(Value::Object(err)) = o.get("value")
                        && err.contains_key("error")
                        && errors.len() < 20
                    {
                        errors.push(json!({
                            "cell": format!("{}!{}", book.sheets()[i as usize], address(r, c)),
                            "error": err.get("error"),
                        }));
                    }
                }
            }
        }
    }
    if read_file(ctx, &path)? != book.bytes {
        return Err(ToolError::Failed(
            "the workbook changed while editing: read it again and redo the edits".into(),
        ));
    }
    let undo = match author {
        Author::Task(_) => {
            let before = keep_bytes(ctx, &book.bytes)?;
            Some(UndoEntry::Revert {
                path: tilde.clone(),
                before,
                after: digest_bytes(&after),
            })
        }
        _ => None,
    };
    replace_bytes(ctx, &path, &after)?;
    let new_rev = if canonical == before_canonical {
        // Seulement des formats, des largeurs : même contenu, même révision
        // (la base suit les cellules).
        rev
    } else {
        match store.commit(&tilde, &canonical, "", &[], Vec::new(), author) {
            Ok(_) => revision(store, &tilde)?,
            Err(e) => {
                eprintln!("hubio-tools: document store not updated for {tilde}: {e:#}");
                rev + 1
            }
        }
    };
    let mut out = json!({"path": tilde, "revision": new_rev, "cellsWritten": written});
    if !errors.is_empty() {
        out["errors"] = json!(errors);
    }
    let mut done = ok(out);
    done.undo = undo;
    Ok(done)
}

// ---- sheet_view : ce que montre l'app -------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ViewArgs {
    path: String,
    /// The sheet to show (default: the first).
    #[serde(default)]
    sheet: Option<String>,
    /// Cells to show (default: the filled range, plus a margin).
    #[serde(default)]
    range: Option<String>,
    /// The revision the user last saw: the cells an agent changed since come in `changes`.
    #[serde(default)]
    since: Option<i64>,
    /// The `stamp` of the last answer to these same arguments: when the file has not changed since, the answer is only {"same": true}.
    #[serde(default)]
    known: Option<String>,
}

/// What tells that a file is not the one read before: its inode (a save makes
/// a new one), its time and its size.
fn stamp_of(ctx: &ToolContext, path: &HomePath) -> Option<String> {
    use cap_std::fs::MetadataExt;
    let m = ctx.home().symlink_metadata(path.relative()).ok()?;
    Some(format!(
        "{}-{}-{}-{}",
        m.ino(),
        m.mtime(),
        m.mtime_nsec(),
        m.len()
    ))
}

/// The corner of a table, for a preview: its first cells as they are shown.
const PEEK_ROWS: usize = 24;
const PEEK_COLUMNS: i32 = 8;
/// A larger file would take too long to read for a preview.
const PEEK_BYTES: u64 = 1024 * 1024;
/// How many previews are kept: a hub reads its own again every few seconds.
const PEEKS: usize = 32;

/// `path` is a workbook or a .csv.
pub fn is_table(path: &HomePath) -> bool {
    kind_of(path).is_ok()
}

/// The first rows of the first sheet: `rows` of cells (`v` as shown, `n` for
/// a number, `b` for bold), the empty rows left out, and how many rows and
/// columns are not there. `None`: not a table, or not one that can be read.
pub fn peek(ctx: &ToolContext, path: &HomePath) -> Option<Value> {
    use std::sync::Mutex;
    // What can't be read is kept too: it would be tried again each time.
    static KEPT: Mutex<Vec<(String, Option<Value>)>> = Mutex::new(Vec::new());

    kind_of(path).ok()?;
    let meta = ctx.home().symlink_metadata(path.relative()).ok()?;
    if !meta.is_file() || meta.len() > PEEK_BYTES {
        return None;
    }
    let key = format!("{} {}", path.tilde(), stamp_of(ctx, path)?);
    let kept = || KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, v)) = kept().iter().find(|(k, _)| *k == key) {
        return v.clone();
    }
    let corner = open(ctx, path).ok().and_then(|book| corner_of(&book));
    let mut kept = kept();
    let same = format!("{} ", path.tilde());
    kept.retain(|(k, _)| !k.starts_with(&same));
    if kept.len() >= PEEKS {
        kept.remove(0);
    }
    kept.push((key, corner.clone()));
    corner
}

/// The rows and columns of a table read to understand it.
const GRID_ROWS: usize = 400;
const GRID_COLUMNS: i32 = 16;

/// A cell to understand rather than to show: what one reads, and its number.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GridCell {
    pub shown: String,
    pub number: Option<f64>,
}

/// The first sheet of a table as cells, the empty rows left out. `None`: not
/// a table, too large, or not one that can be read. Not kept: it is to the
/// caller to keep what it makes of it.
pub fn grid(ctx: &ToolContext, path: &HomePath) -> Option<Vec<Vec<GridCell>>> {
    kind_of(path).ok()?;
    let meta = ctx.home().symlink_metadata(path.relative()).ok()?;
    if !meta.is_file() || meta.len() > PEEK_BYTES {
        return None;
    }
    let book = open(ctx, path).ok()?;
    let ((_, c1), (_, c2)) = book.filled_range(0)?;
    let last = c2.min(c1 + GRID_COLUMNS - 1);
    let mut lines: Vec<i32> = book.filled(0).iter().map(|(r, _)| *r).collect();
    lines.dedup();
    let cell = |r: i32, c: i32| GridCell {
        shown: book
            .model()
            .get_formatted_cell_value(0, r, c)
            .unwrap_or_default(),
        number: match book.model().get_cell_value_by_index(0, r, c) {
            Ok(CellValue::Number(n)) => Some(n),
            _ => None,
        },
    };
    Some(
        lines
            .into_iter()
            .take(GRID_ROWS)
            .map(|r| (c1..=last).map(|c| cell(r, c)).collect())
            .collect(),
    )
}

/// What tells one state of a file from another, to keep what was made of it.
pub fn stamp(ctx: &ToolContext, path: &HomePath) -> Option<String> {
    stamp_of(ctx, path)
}

fn corner_of(book: &Book) -> Option<Value> {
    let sheet = 0;
    let filled = book.filled(sheet);
    let ((_, c1), (_, c2)) = book.filled_range(sheet)?;
    let last = c2.min(c1 + PEEK_COLUMNS - 1);
    let mut lines: Vec<i32> = filled.iter().map(|(r, _)| *r).collect();
    lines.dedup();
    let rows: Vec<Vec<Value>> = lines
        .iter()
        .take(PEEK_ROWS)
        .map(|r| {
            (c1..=last)
                .map(|c| {
                    let shown = book
                        .model()
                        .get_formatted_cell_value(sheet, *r, c)
                        .unwrap_or_default();
                    let mut cell = json!({"v": shown});
                    if matches!(
                        book.model().get_cell_type(sheet, *r, c),
                        Ok(CellType::Number)
                    ) && !shown.is_empty()
                    {
                        cell["n"] = json!(true);
                    }
                    if book
                        .model
                        .get_cell_style(sheet, *r, c)
                        .is_ok_and(|s| s.font.b)
                    {
                        cell["b"] = json!(true);
                    }
                    cell
                })
                .collect()
        })
        .collect();
    Some(json!({
        "rows": rows,
        "more_rows": lines.len().saturating_sub(PEEK_ROWS),
        "more_columns": c2 - last,
    }))
}

struct SheetView;

impl Tool for SheetView {
    fn name(&self) -> &'static str {
        VIEW_TOOL
    }
    fn description(&self) -> &'static str {
        "For apps: a sheet's cells as shown (`v`; `in` what was typed when it differs, `n` the number when `v` does not read as it; look), its sheets, column widths, frozen panes, and the cells an agent changed since a revision."
    }
    fn input_schema(&self) -> Value {
        schema_of::<ViewArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["read"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: ViewArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.path)?.capability("read")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: ViewArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        let store = store(ctx)?;
        let tilde = path.tilde();
        let held = store.hold(&tilde);
        // Read before the file: at worst one reads it once more.
        let stamp = stamp_of(ctx, &path);
        if a.known.is_some() && a.known == stamp {
            return Ok(ok(json!({"same": true})));
        }
        let book = open(ctx, &path)?;
        let rev = sync(store, &tilde, &book)?;
        let past = match a.since {
            Some(since) if since >= 0 && since < rev => store
                .since(&tilde, since)
                .map_err(store_error)?
                .filter(|p| p.later.iter().any(|v| v.author == "agent")),
            _ => None,
        };
        drop(held);
        let names = book.sheets();
        let i = match &a.sheet {
            Some(s) => book.sheet(s).unwrap_or(0),
            None => 0,
        };
        let filled = book.filled_range(i);
        let ((r1, c1), (r2, c2)) = match &a.range {
            Some(r) => range(r)?,
            None => {
                let (er, ec) = filled.map_or((1, 1), |(_, end)| end);
                ((1, 1), ((er + 30).max(60), (ec + 4).max(12)))
            }
        };
        let (mut r2, mut c2) = (r2.min(LAST_ROW), c2.min(LAST_COLUMN));
        if a.range.is_none() {
            // Par défaut, jamais plus que ce qui se montre : 200 colonnes, et
            // assez de lignes pour rester sous MAX_VIEW cellules.
            c2 = c2.min(c1 + 199);
            r2 = r2.min(r1 + (MAX_VIEW as i32 / (c2 - c1 + 1)) - 1);
        }
        let count = i64::from(r2 - r1 + 1) * i64::from(c2 - c1 + 1);
        if count > MAX_VIEW as i64 {
            return Err(invalid(format!(
                "{count} cells: show at most {MAX_VIEW} at a time"
            )));
        }
        let mut styles: Vec<Value> = Vec::new();
        let mut style_ids: BTreeMap<String, usize> = BTreeMap::new();
        let mut cells = Vec::new();
        let model = book.model();
        let sheet_cells: Vec<(i32, i32)> = model
            .get_all_cells()
            .into_iter()
            .filter(|c| c.index == i && (r1..=r2).contains(&c.row) && (c1..=c2).contains(&c.column))
            .map(|c| (c.row, c.column))
            .collect();
        for (r, c) in sheet_cells {
            let input = book.input(i, r, c);
            let style = book.model.get_cell_style(i, r, c).ok();
            let look = style.as_ref().map(look_of).unwrap_or_default();
            if input.is_none() && look.is_empty() {
                continue;
            }
            let mut v = json!({"a": address(r, c)});
            if let Some(input) = &input {
                let shown = model.get_formatted_cell_value(i, r, c).unwrap_or_default();
                // Tens of thousands of cells: what says nothing more is left out.
                if *input != shown {
                    v["in"] = json!(input);
                }
                v["t"] = json!(match model.get_cell_type(i, r, c) {
                    Ok(CellType::Number) => "n",
                    Ok(CellType::LogicalValue) => "b",
                    Ok(CellType::ErrorValue) => "e",
                    _ => "s",
                });
                // Le nombre lui-même (pour la somme d'une sélection).
                if let Ok(CellValue::Number(n)) = model.get_cell_value_by_index(i, r, c)
                    && number_json(n) != shown
                {
                    v["n"] = json!(n);
                }
                v["v"] = json!(shown);
            }
            if !look.is_empty() {
                let key = Value::Object(look.clone()).to_string();
                let id = *style_ids.entry(key).or_insert_with(|| {
                    styles.push(Value::Object(look));
                    styles.len() - 1
                });
                v["s"] = json!(id);
            }
            cells.push(v);
        }
        let widths: Map<String, Value> = (c1..=c2)
            .filter_map(|c| {
                let w = book.model.get_column_width(i, c).ok()?;
                ((w - DEFAULT_WIDTH).abs() > 0.5).then(|| (column_name(c), json!(w.round())))
            })
            .collect();
        let mut out = json!({
            "path": tilde,
            "revision": rev,
            "stamp": stamp,
            "sheets": names,
            "sheet": names[i as usize],
            "range": format!("{}:{}", address(r1, c1), address(r2, c2)),
            "filledRange": filled.map(|((a, b), (c, d))| format!("{}:{}", address(a, b), address(c, d))),
            "frozenRows": book.model.get_frozen_rows_count(i).unwrap_or(0),
            "frozenColumns": book.model.get_frozen_columns_count(i).unwrap_or(0),
            "widths": widths,
            "styles": styles,
            "cells": cells,
            "kind": if book.kind == Kind::Csv { "csv" } else { "xlsx" },
        });
        if !book.lost.is_empty() {
            out["readOnly"] = json!(book.lost);
        }
        if let Some(p) = past {
            out["changes"] = json!(agent_changes(&book, &p));
        }
        Ok(ok(out))
    }
}

/// L'apparence d'une cellule, seulement ce qui n'est pas par défaut.
fn look_of(s: &ironcalc::base::types::Style) -> Map<String, Value> {
    use ironcalc::base::types::Color;
    let mut m = Map::new();
    let color = |c: &Color| match c {
        Color::Rgb(h) => Some(h.clone()),
        _ => None,
    };
    if s.font.b {
        m.insert("b".into(), json!(true));
    }
    if s.font.i {
        m.insert("i".into(), json!(true));
    }
    if s.font.u {
        m.insert("u".into(), json!(true));
    }
    if s.font.strike {
        m.insert("x".into(), json!(true));
    }
    if let Some(c) = color(&s.font.color) {
        m.insert("color".into(), json!(c));
    }
    if let Some(c) = color(&s.fill.color) {
        m.insert("fill".into(), json!(c));
    }
    if let Some(a) = &s.alignment {
        let h = match a.horizontal {
            HorizontalAlignment::Left => Some("left"),
            HorizontalAlignment::Center | HorizontalAlignment::CenterContinuous => Some("center"),
            HorizontalAlignment::Right => Some("right"),
            _ => None,
        };
        if let Some(h) = h {
            m.insert("h".into(), json!(h));
        }
        if a.wrap_text {
            m.insert("wrap".into(), json!(true));
        }
    }
    if !s.num_fmt.eq_ignore_ascii_case("general") {
        m.insert("fmt".into(), json!(s.num_fmt));
    }
    m
}

/// Les cellules qu'un agent a changées depuis la version vue : leur contenu
/// d'avant (`null` : vide), le moment et la tâche. Une retouche de
/// l'utilisateur après l'agent rend la cellule à l'utilisateur.
/// Une feuille rangée par ligne : numéro → (colonne → contenu).
type Rows = BTreeMap<i32, BTreeMap<i32, String>>;

fn rows_of(cells: &BTreeMap<(String, String), String>) -> BTreeMap<String, Rows> {
    let mut out: BTreeMap<String, Rows> = BTreeMap::new();
    for ((sheet, a), v) in cells {
        if let Ok((r, c)) = cell(a) {
            out.entry(sheet.clone())
                .or_default()
                .entry(r)
                .or_default()
                .insert(c, v.clone());
        }
    }
    out
}

/// Où va chaque ligne d'avant dans la feuille d'après : les lignes égales se
/// suivent (début et fin communs, puis plus longue suite commune au milieu),
/// celles d'entre deux vont ensemble dans l'ordre ; une ligne d'avant sans
/// place a été retirée. Ainsi, une ligne insérée ne fait pas paraître
/// changées toutes celles qu'elle pousse.
fn row_moves(before: &Rows, after: &Rows) -> BTreeMap<i32, i32> {
    let last = |r: &Rows| r.keys().next_back().copied().unwrap_or(0);
    let (n, m) = (last(before), last(after));
    let key = |rows: &Rows, r: i32| rows.get(&r).cloned().unwrap_or_default();
    let mut moves = BTreeMap::new();
    // Début commun.
    let mut p = 0;
    while p < n.min(m) && key(before, p + 1) == key(after, p + 1) {
        p += 1;
        moves.insert(p, p);
    }
    // Fin commune.
    let mut q = 0;
    while q < (n - p).min(m - p) && key(before, n - q) == key(after, m - q) {
        moves.insert(n - q, m - q);
        q += 1;
    }
    let (a0, a1, b0, b1) = (p + 1, n - q, p + 1, m - q);
    let (la, lb) = ((a1 - a0 + 1).max(0) as usize, (b1 - b0 + 1).max(0) as usize);
    let mut anchors: Vec<(i32, i32)> = Vec::new();
    if la > 0 && lb > 0 && la * lb <= 4_000_000 {
        let ka: Vec<_> = (a0..=a1).map(|r| key(before, r)).collect();
        let kb: Vec<_> = (b0..=b1).map(|r| key(after, r)).collect();
        let mut l = vec![vec![0u16; lb + 1]; la + 1];
        for i in (0..la).rev() {
            for j in (0..lb).rev() {
                l[i][j] = if ka[i] == kb[j] && !ka[i].is_empty() {
                    l[i + 1][j + 1] + 1
                } else {
                    l[i + 1][j].max(l[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < la && j < lb {
            if ka[i] == kb[j] && !ka[i].is_empty() {
                anchors.push((a0 + i as i32, b0 + j as i32));
                i += 1;
                j += 1;
            } else if l[i + 1][j] >= l[i][j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    anchors.push((a1 + 1, b1 + 1));
    let (mut pa, mut pb) = (a0, b0);
    for (ra, rb) in anchors {
        // Entre deux lignes gardées : dans l'ordre.
        let gap = (ra - pa).min(rb - pb);
        for k in 0..gap {
            moves.insert(pa + k, pb + k);
        }
        if ra <= a1 {
            moves.insert(ra, rb);
        }
        pa = ra + 1;
        pb = rb + 1;
    }
    moves
}

fn agent_changes(book: &Book, past: &crate::doc_store::Since) -> Vec<Value> {
    let mut prev = cells_of(&past.text);
    // (feuille, ligne, colonne) → (contenu d'avant, moment, tâche)
    type Origin = (Option<String>, u64, Option<u64>);
    let mut origin: BTreeMap<(String, i32, i32), Origin> = BTreeMap::new();
    for v in &past.later {
        let next = cells_of(&v.text);
        let agent = v.author == "agent";
        let (before_rows, after_rows) = (rows_of(&prev), rows_of(&next));
        let empty = Rows::new();
        let mut moved: BTreeMap<(String, i32, i32), Origin> = BTreeMap::new();
        let sheets: std::collections::BTreeSet<&String> =
            before_rows.keys().chain(after_rows.keys()).collect();
        for sheet in sheets {
            let br = before_rows.get(sheet).unwrap_or(&empty);
            let ar = after_rows.get(sheet).unwrap_or(&empty);
            let mut moves = row_moves(br, ar);
            // Une ligne d'avant sans place, dont le numéro est libre après
            // (lignes vidées en fin de feuille, feuille vidée, marques sur
            // des cases vidées) : elle reste où elle est, pour que la revue
            // montre ce qui a été vidé. Sinon elle a vraiment été retirée.
            let taken: std::collections::BTreeSet<i32> = moves.values().copied().collect();
            let marked = origin
                .keys()
                .filter(|(s, _, _)| s == sheet)
                .map(|(_, r, _)| *r);
            let rows: std::collections::BTreeSet<i32> = br.keys().copied().chain(marked).collect();
            for r in rows {
                if !moves.contains_key(&r) && !taken.contains(&r) {
                    moves.insert(r, r);
                }
            }
            // Les marques suivent leurs lignes ; une ligne retirée les perd.
            for ((s, r, c), o) in &origin {
                if s == sheet
                    && let Some(nr) = moves.get(r)
                {
                    moved.insert((s.clone(), *nr, *c), o.clone());
                }
            }
            let from: BTreeMap<i32, i32> = moves.iter().map(|(a, b)| (*b, *a)).collect();
            // Chaque case d'après, comparée à celle d'avant de la même ligne.
            let mut cells: Vec<(i32, i32, Option<String>, Option<String>)> = Vec::new();
            for (r, cols) in ar {
                let old = from.get(r).and_then(|o| br.get(o));
                let mut seen = std::collections::BTreeSet::new();
                for (c, v) in cols {
                    seen.insert(*c);
                    cells.push((*r, *c, old.and_then(|o| o.get(c)).cloned(), Some(v.clone())));
                }
                for (c, v) in old.into_iter().flatten() {
                    if !seen.contains(c) {
                        cells.push((*r, *c, Some(v.clone()), None));
                    }
                }
            }
            for (r, old) in br {
                if let Some(nr) = moves.get(r)
                    && !ar.contains_key(nr)
                {
                    // Une ligne vidée.
                    for (c, v) in old {
                        cells.push((*nr, *c, Some(v.clone()), None));
                    }
                }
            }
            for (r, c, before, after) in cells {
                if before == after {
                    continue;
                }
                let k = (sheet.clone(), r, c);
                if agent {
                    let entry = moved.entry(k).or_insert((before, v.ts_ms, v.task));
                    entry.1 = v.ts_ms;
                    entry.2 = v.task;
                } else {
                    moved.remove(&k);
                }
            }
        }
        origin = moved;
        prev = next;
    }
    let now = cells_of(&book.canonical());
    origin
        .into_iter()
        .map(|((sheet, r, c), o)| ((sheet, address(r, c)), o))
        .filter(|(k, (before, _, _))| now.get(k) != before.as_ref())
        .take(2_000)
        .map(|((sheet, cell), (before, at, task))| {
            json!({"sheet": sheet, "cell": cell, "before": before, "at": at, "task": task})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Registry;

    fn setup() -> (tempfile::TempDir, ToolContext) {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("Documents/Tables")).unwrap();
        let ctx = ToolContext::open(d.path()).unwrap();
        ctx.set_docs(Arc::new(
            DocStore::open(None, Some(d.path().to_path_buf())).unwrap(),
        ));
        (d, ctx)
    }

    #[test]
    fn addresses() {
        assert_eq!(column_name(1), "A");
        assert_eq!(column_name(27), "AA");
        assert_eq!(column_number("az"), Some(52));
        assert_eq!(cell("C12").unwrap(), (12, 3));
        assert!(cell("$C$12").is_err() && cell("12").is_err() && cell("C0").is_err());
        assert_eq!(range("C4:A1").unwrap(), ((1, 1), (4, 3)));
        assert_eq!(rows_span("4:3").unwrap(), (3, 4));
        assert_eq!(columns_span("B").unwrap(), (2, 2));
        assert_eq!(csv_input("01234"), "'01234");
        assert_eq!(csv_input("=cmd()"), "'=cmd()");
        assert_eq!(csv_input("12.5"), "12.5");
        assert_eq!(csv_input("0.000001"), "'0.000001");
        for t in [
            "02139",
            "1,000",
            "50%",
            "2026-01-05",
            "5 Jan 2026",
            "10:30 pm",
            "True",
        ] {
            assert!(would_change(t), "{t}");
        }
        for t in ["Week 1", "12 main street", "plain", "B2", "- item"] {
            assert!(!would_change(t), "{t}");
        }
    }

    #[test]
    fn agents_build_a_workbook_with_formulas_guarded_by_the_revision() {
        let (d, ctx) = setup();
        let agents = Registry::standard();
        let apps = Registry::for_apps();
        let p = "~/Documents/Tables/Budget.xlsx";
        let agent = |name: &str, args: Value| -> Result<Value, ToolError> {
            agents.validate(name, &args).map_err(ToolError::Invalid)?;
            let out = agents.get(name).unwrap().run_for_task(&ctx, 4, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let app = |name: &str, args: Value| -> Result<Value, ToolError> {
            apps.validate(name, &args).map_err(ToolError::Invalid)?;
            let out = apps.get(name).unwrap().run(&ctx, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let c = agent(
            "sheet_create",
            json!({"path": p, "sheets": [{"name": "Budget", "rows": [
                ["Item", "Cost"], ["Rent", 1200], ["Zip", "'02139"], ["Total", "=SUM(B2:B3)"]
            ]}]}),
        )
        .unwrap();
        let rev = c["revision"].as_i64().unwrap();
        assert!(d.path().join("Documents/Tables/Budget.xlsx").exists());
        let list = agent("sheet_read", json!({"path": p})).unwrap();
        assert_eq!(list["sheets"][0]["filledRange"], "A1:B4");
        let r = agent("sheet_read", json!({"path": p, "sheet": "Budget"})).unwrap();
        assert_eq!(r["rows"]["2"][1], 1200);
        assert_eq!(r["rows"]["3"][1], "02139");
        assert_eq!(r["rows"]["4"][1]["formula"], "=SUM(B2:B3)");
        assert_eq!(r["rows"]["4"][1]["value"], 1200);
        // Une écriture sur une vieille révision est refusée.
        let e = agent(
            "sheet_edit",
            json!({"path": p, "base": rev + 5, "edits": [{"kind": "writeCells", "sheet": "Budget", "topLeft": "B2", "rows": [[1300]]}]}),
        )
        .unwrap_err();
        assert!(e.to_string().contains("baseIsNotTheRevision"));
        let w = agent(
            "sheet_edit",
            json!({"path": p, "base": rev, "edits": [
                {"kind": "insertRows", "sheet": "Budget", "besideRow": 2, "side": "below", "count": 1},
                {"kind": "writeCells", "sheet": "Budget", "topLeft": "A3", "rows": [["Power", 80.5]]},
                {"kind": "writeCells", "sheet": "Budget", "topLeft": "C1", "rows": [["Share"], ["=B2/B5"], ["=1/0"]]},
                {"kind": "formatCells", "sheet": "Budget", "ranges": ["A1:C1"], "format": {"bold": true, "fillColor": "#f3f3f3"}},
                {"kind": "formatCells", "sheet": "Budget", "ranges": ["C2"], "format": {"numberFormat": "0%"}},
                {"kind": "addSheet", "name": "Notes"}
            ]}),
        )
        .unwrap();
        assert_eq!(w["errors"][0]["cell"], "Budget!C3");
        assert_eq!(w["errors"][0]["error"], "#DIV/0!");
        let rev2 = w["revision"].as_i64().unwrap();
        assert!(rev2 > rev);
        let r = agent(
            "sheet_read",
            json!({"path": p, "sheet": "Budget", "range": "A1:C5"}),
        )
        .unwrap();
        // La somme a suivi la ligne insérée.
        assert_eq!(r["rows"]["5"][1]["formula"], "=SUM(B2:B4)");
        assert_eq!(r["rows"]["5"][1]["value"], 1280.5);
        // Le texte « 02139 » est resté du texte en descendant d'une ligne.
        assert_eq!(r["rows"]["4"][1], "02139");
        assert_eq!(r["rows"]["2"][2]["value"]["shown"], "94%");
        // L'app voit ce que l'agent a changé depuis la création.
        let v = app("sheet_view", json!({"path": p, "since": rev})).unwrap();
        assert_eq!(v["sheets"], json!(["Budget", "Notes"]));
        let changes = v["changes"].as_array().unwrap();
        // La ligne insérée est marquée, pas celle qu'elle a poussée.
        assert!(
            changes
                .iter()
                .any(|c| c["cell"] == "A3" && c["before"].is_null())
        );
        assert!(!changes.iter().any(|c| c["cell"] == "A4"));
        assert!(
            changes
                .iter()
                .any(|c| c["cell"] == "C1" && c["before"].is_null())
        );
        let a1 = v["cells"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["a"] == "A1")
            .unwrap();
        assert_eq!(v["styles"][a1["s"].as_u64().unwrap() as usize]["b"], true);
        // L'utilisateur retouche C1 : elle n'est plus à l'agent.
        app("sheet_save", json!({"path": p, "base": rev2, "edits": [{"kind": "writeCells", "sheet": "Budget", "topLeft": "C1", "rows": [["Part"]]}]})).unwrap();
        let v = app("sheet_view", json!({"path": p, "since": rev})).unwrap();
        assert!(
            !v["changes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["cell"] == "C1")
        );
        // Défaire l'écriture de l'agent : refusé, l'utilisateur a écrit après.
        let ws = agent("sheet_read", json!({"path": p})).unwrap();
        assert!(ws["revision"].as_i64().unwrap() > rev2);
    }

    #[test]
    fn inserted_rows_do_not_mark_the_rows_they_push() {
        let (_d, ctx) = setup();
        let agents = Registry::standard();
        let apps = Registry::for_apps();
        let call = |name: &str, args: Value| -> Value {
            let out = agents
                .get(name)
                .unwrap()
                .run_for_task(&ctx, 3, &args)
                .unwrap();
            serde_json::from_str(&out.output).unwrap()
        };
        let p = "~/Documents/Tables/R.xlsx";
        let rows: Vec<Value> = (1..=8)
            .map(|i| json!([format!("Item {i}"), i * 10]))
            .collect();
        let rev = call(
            "sheet_create",
            json!({"path": p, "sheets": [{"name": "S", "rows": rows}]}),
        )["revision"]
            .as_i64()
            .unwrap();
        // L'agent insère une ligne en 3 et la remplit, puis change B8 (ex-B7).
        let w = call(
            "sheet_edit",
            json!({"path": p, "base": rev, "edits": [
                {"kind": "insertRows", "sheet": "S", "besideRow": 3, "side": "above", "count": 1},
                {"kind": "writeCells", "sheet": "S", "topLeft": "A3", "rows": [["New", 5]]},
                {"kind": "writeCells", "sheet": "S", "topLeft": "B8", "rows": [[71]]}
            ]}),
        );
        assert!(w["revision"].as_i64().unwrap() > rev);
        let v = apps
            .get("sheet_view")
            .unwrap()
            .run(&ctx, &json!({"path": p, "since": rev}))
            .unwrap();
        let v: Value = serde_json::from_str(&v.output).unwrap();
        let mut cells: Vec<String> = v["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| format!("{}={}", c["cell"].as_str().unwrap(), c["before"]))
            .collect();
        cells.sort();
        assert_eq!(cells, ["A3=null", "B3=null", "B8=\"70\""]);
    }

    #[test]
    fn a_table_an_agent_makes_reads_well_at_once() {
        let (_d, ctx) = setup();
        let json = |done: ToolRun| serde_json::from_str::<Value>(&done.output).unwrap();
        let made = json(
            SheetCreate
                .run_for_task(
                    &ctx,
                    1,
                    &json!({"path": "~/Move.xlsx", "sheets": [{"name": "Budget", "rows": [
                        ["Expense", "Planned (€)"],
                        ["Deposit for the new flat", 1000],
                        [],
                        ["A long remark alone on its row, that goes on over the empty cells"]
                    ]}]}),
                )
                .unwrap(),
        );
        let view = json(
            SheetView
                .run(&ctx, &json!({"path": "~/Move.xlsx"}))
                .unwrap(),
        );
        let wide = view["widths"]["A"].as_f64().unwrap();
        assert!((180.0..230.0).contains(&wide), "{wide}");
        let style = |cell: &str| {
            let c = view["cells"].as_array().unwrap();
            let c = c.iter().find(|c| c["a"] == cell).unwrap();
            c["s"]
                .as_u64()
                .map(|i| view["styles"][i as usize]["b"] == true)
        };
        assert_eq!(style("B1"), Some(true));
        assert_ne!(style("A2"), Some(true));

        // A column the user sized keeps its width.
        let edit = |base: &Value, edits: Value| {
            json(
                SheetEdit
                    .run_for_task(
                        &ctx,
                        1,
                        &json!({"path": "~/Move.xlsx", "base": base, "edits": edits}),
                    )
                    .unwrap(),
            )["revision"]
                .clone()
        };
        let rev = edit(
            &made["revision"],
            json!([{"kind": "setColumnWidths", "sheet": "Budget", "columns": "C", "widthInPixels": 60}]),
        );
        edit(
            &rev,
            json!([{"kind": "writeCells", "sheet": "Budget", "topLeft": "C1", "rows": [["Left to pay on the day", "Who takes care of it"]]}]),
        );
        let view = json(
            SheetView
                .run(&ctx, &json!({"path": "~/Move.xlsx"}))
                .unwrap(),
        );
        assert_eq!(view["widths"]["C"], 60.0);
        assert!(view["widths"]["D"].as_f64().unwrap() > 140.0);
    }

    #[test]
    fn a_table_shows_its_first_cells() {
        let (_d, ctx) = setup();
        let agents = Registry::standard();
        let p = "~/Documents/Tables/Peek.xlsx";
        let mut rows = vec![json!(["Item", "Cost"])];
        rows.extend((1..=30).map(|i| json!([format!("Thing {i}"), i])));
        rows[2] = json!(["Total", "=1+1"]);
        let args = json!({"path": p, "sheets": [{"name": "S", "rows": rows}]});
        agents
            .get("sheet_create")
            .unwrap()
            .run_for_task(&ctx, 3, &args)
            .unwrap();
        let path = HomePath::parse(p).unwrap();
        let v = peek(&ctx, &path).unwrap();
        assert_eq!(v["rows"][0][0]["v"], "Item", "{v}");
        assert_eq!(v["rows"][2][1]["v"], "2", "{v}");
        assert_eq!(v["rows"][2][1]["n"], true, "{v}");
        assert_eq!(v["more_rows"], 31 - PEEK_ROWS, "{v}");
        assert_eq!(v["more_columns"], 0, "{v}");
        // The same file, read once; another kind of file has no cells.
        assert_eq!(peek(&ctx, &path).unwrap(), v);
        assert!(peek(&ctx, &HomePath::parse("~/Documents/a.md").unwrap()).is_none());
    }

    #[test]
    fn cleared_rows_stay_in_the_review() {
        let (_d, ctx) = setup();
        let agents = Registry::standard();
        let apps = Registry::for_apps();
        let call = |name: &str, args: Value| -> Value {
            let out = agents
                .get(name)
                .unwrap()
                .run_for_task(&ctx, 3, &args)
                .unwrap();
            serde_json::from_str(&out.output).unwrap()
        };
        let view = |since: i64| -> Vec<String> {
            let v = apps
                .get("sheet_view")
                .unwrap()
                .run(
                    &ctx,
                    &json!({"path": "~/Documents/Tables/C.xlsx", "since": since}),
                )
                .unwrap();
            let v: Value = serde_json::from_str(&v.output).unwrap();
            let mut c: Vec<String> = v["changes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| format!("{}={}", c["cell"].as_str().unwrap(), c["before"]))
                .collect();
            c.sort();
            c
        };
        let p = "~/Documents/Tables/C.xlsx";
        let rows: Vec<Value> = (1..=4).map(|i| json!([format!("R{i}"), i])).collect();
        let rev = call(
            "sheet_create",
            json!({"path": p, "sheets": [{"name": "S", "rows": rows}]}),
        )["revision"]
            .as_i64()
            .unwrap();
        // La dernière ligne vidée, puis toute la feuille.
        let r2 = call(
            "sheet_edit",
            json!({"path": p, "base": rev, "edits": [
                {"kind": "clearCells", "sheet": "S", "range": "A4:B4"}
            ]}),
        )["revision"]
            .as_i64()
            .unwrap();
        assert_eq!(view(rev), ["A4=\"R4\"", "B4=\"4\""]);
        call(
            "sheet_edit",
            json!({"path": p, "base": r2, "edits": [
                {"kind": "clearCells", "sheet": "S", "range": "A1:B3"}
            ]}),
        );
        assert_eq!(view(rev).len(), 8);
    }

    #[test]
    fn a_csv_opens_as_values_and_refuses_formulas() {
        let (d, ctx) = setup();
        let f = d.path().join("Documents/Tables/People.csv");
        std::fs::write(&f, "Name,Zip\nAnn,01234\n\"Smith, Jo\",75001\n").unwrap();
        let agents = Registry::standard();
        let call = |name: &str, args: Value| -> Result<Value, ToolError> {
            let out = agents.get(name).unwrap().run_for_task(&ctx, 2, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let p = "~/Documents/Tables/People.csv";
        let r = call("sheet_read", json!({"path": p, "sheet": "People"})).unwrap();
        assert_eq!(r["rows"]["2"][1], "01234");
        assert_eq!(r["rows"]["3"][1], 75001);
        let rev = r["revision"].as_i64().unwrap();
        let e = call("sheet_edit", json!({"path": p, "base": rev, "edits": [{"kind": "writeCells", "sheet": "People", "topLeft": "C1", "rows": [["=1+1"]]}]})).unwrap_err();
        assert!(e.to_string().contains("keeps values only"));
        call("sheet_edit", json!({"path": p, "base": rev, "edits": [{"kind": "writeCells", "sheet": "People", "topLeft": "A4", "rows": [["Bo", "'007"]]}]})).unwrap();
        assert_eq!(
            std::fs::read_to_string(&f).unwrap(),
            "Name,Zip\nAnn,01234\n\"Smith, Jo\",75001\nBo,007\n"
        );
    }

    #[test]
    fn undo_puts_the_workbook_back() {
        let (d, ctx) = setup();
        let agents = Registry::standard();
        let p = "~/Documents/Tables/U.xlsx";
        let run = |name: &str, args: Value| {
            agents
                .get(name)
                .unwrap()
                .run_for_task(&ctx, 1, &args)
                .unwrap()
        };
        run(
            "sheet_create",
            json!({"path": p, "sheets": [{"name": "S", "rows": [["a"]]}]}),
        );
        let before = std::fs::read(d.path().join("Documents/Tables/U.xlsx")).unwrap();
        let out = run(
            "sheet_edit",
            json!({"path": p, "base": 1, "edits": [{"kind": "writeCells", "sheet": "S", "topLeft": "A1", "rows": [["b"]]}]}),
        );
        let undo = out.undo.unwrap();
        crate::fs::undo(&ctx, &undo).unwrap();
        assert_eq!(
            std::fs::read(d.path().join("Documents/Tables/U.xlsx")).unwrap(),
            before
        );
    }

    #[test]
    fn a_csv_is_rewritten_as_it_was_except_what_changed() {
        let (d, ctx) = setup();
        let f = d.path().join("Documents/Tables/Mix.csv");
        let text = "\u{feff}Item,Share,Cost,Ok\r\nA,50%,\"1,000\",true\r\n\r\nB,1.50€,12,- x\r\n";
        std::fs::write(&f, text).unwrap();
        let agents = Registry::standard();
        let call = |name: &str, args: Value| -> Result<Value, ToolError> {
            let out = agents.get(name).unwrap().run_for_task(&ctx, 2, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let p = "~/Documents/Tables/Mix.csv";
        let r = call("sheet_read", json!({"path": p})).unwrap();
        let rev = r["revision"].as_i64().unwrap();
        call(
            "sheet_edit",
            json!({"path": p, "base": rev, "edits": [
                {"kind": "writeCells", "sheet": "Mix", "topLeft": "E4", "rows": [["+33 6 12"]]},
                {"kind": "writeCells", "sheet": "Mix", "topLeft": "A3", "rows": [["01234", "2026-01-05"]]}
            ]}),
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(&f).unwrap(),
            "\u{feff}Item,Share,Cost,Ok,\r\nA,50%,\"1,000\",true,\r\n01234,2026-01-05,,,\r\nB,1.50€,12,- x,+33 6 12\r\n"
        );
    }

    #[test]
    fn big_ranges_and_stray_cells_stay_cheap() {
        let (_d, ctx) = setup();
        let agents = Registry::standard();
        let apps = Registry::for_apps();
        let call = |name: &str, args: Value| -> Result<Value, ToolError> {
            let out = agents.get(name).unwrap().run_for_task(&ctx, 2, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let p = "~/Documents/Tables/Big.xlsx";
        let rev = call("sheet_create", json!({"path": p})).unwrap()["revision"]
            .as_i64()
            .unwrap();
        let w = call("sheet_edit", json!({"path": p, "base": rev, "edits": [
            {"kind": "clearCells", "sheet": "Sheet1", "range": "A1:XFD1048576"},
            {"kind": "writeCells", "sheet": "Sheet1", "topLeft": "XFD1048576", "rows": [["far"]]},
            {"kind": "writeCells", "sheet": "Sheet1", "topLeft": "A1", "rows": [["+33 6 12", "-12%", "- item"]]}
        ]}))
        .unwrap();
        let r = call(
            "sheet_read",
            json!({"path": p, "sheet": "Sheet1", "range": "A1:C1"}),
        )
        .unwrap();
        assert_eq!(
            r["rows"]["1"],
            json!(["+33 6 12", {"number": -0.12, "shown": "-12%"}, "- item"])
        );
        let e = call(
            "sheet_edit",
            json!({"path": p, "base": w["revision"], "edits": [
                {"kind": "formatCells", "sheet": "Sheet1", "ranges": ["A:A"], "format": {"bold": true}}
            ]}),
        );
        assert!(e.is_err());
        let v = apps
            .get("sheet_view")
            .unwrap()
            .run(&ctx, &json!({"path": p}))
            .unwrap();
        let v: Value = serde_json::from_str(&v.output).unwrap();
        assert_eq!(v["range"], "A1:GR1000");
    }

    #[test]
    fn a_workbook_with_comments_is_read_only() {
        use std::io::Write;
        let (d, ctx) = setup();
        let agents = Registry::standard();
        let call = |name: &str, args: Value| -> Result<Value, ToolError> {
            let out = agents.get(name).unwrap().run_for_task(&ctx, 2, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let p = "~/Documents/Tables/C.xlsx";
        call(
            "sheet_create",
            json!({"path": p, "sheets": [{"name": "S", "rows": [[1]]}]}),
        )
        .unwrap();
        // Le même classeur, avec un commentaire qu'IronCalc ne garde pas.
        let f = d.path().join("Documents/Tables/C.xlsx");
        let bytes = std::fs::read(&f).unwrap();
        let mut src = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for i in 0..src.len() {
            out.raw_copy_file(src.by_index_raw(i).unwrap()).unwrap();
        }
        out.start_file("xl/comments1.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(b"<comments/>").unwrap();
        std::fs::write(&f, out.finish().unwrap().into_inner()).unwrap();
        let r = call("sheet_read", json!({"path": p})).unwrap();
        assert!(r["readOnly"].as_str().unwrap().contains("comments"));
        let e = call(
            "sheet_edit",
            json!({"path": p, "base": r["revision"], "edits": [
                {"kind": "writeCells", "sheet": "S", "topLeft": "A2", "rows": [[2]]}
            ]}),
        )
        .unwrap_err();
        assert!(e.to_string().contains("read-only"));
    }

    #[test]
    fn a_cell_with_only_a_format_is_empty() {
        let sheet = r#"<row><c r="A1" s="4" t="n"/><c r="B1" t="n" s="4"></c><c r="C1" t="n"><v/></c><c r="D1" t="n"><v>0</v></c><c r="E1" t="s"><v>0</v></c></row><cols/>"#;
        assert_eq!(
            without_empty_types(sheet).unwrap(),
            r#"<row><c r="A1" s="4"/><c r="B1" s="4"></c><c r="C1"><v/></c><c r="D1" t="n"><v>0</v></c><c r="E1" t="s"><v>0</v></c></row><cols/>"#
        );
        assert!(without_empty_types(r#"<c r="A1" s="4"/><c r="B1" t="n"><v>1</v></c>"#).is_none());
        // Read as such, through the whole file.
        let (d, ctx) = setup();
        let call = |tool: &str, args: Value| -> Value {
            let agents = Registry::standard();
            let out = agents.get(tool).unwrap().run_for_task(&ctx, 2, &args);
            serde_json::from_str(&out.unwrap().output).unwrap()
        };
        let p = "~/Documents/Tables/E.xlsx";
        let sheets = json!([{"name": "S", "rows": [["a", 2, 3]]}]);
        call("sheet_create", json!({"path": p, "sheets": sheets}));
        let f = d.path().join("Documents/Tables/E.xlsx");
        let bytes = std::fs::read(&f).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        let at = z.index_for_name("xl/worksheets/sheet1.xml").unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut z.by_index(at).unwrap(), &mut xml).unwrap();
        let start = xml.find("<c r=\"B1\"").unwrap();
        let end = start + xml[start..].find("</c>").unwrap() + 4;
        xml.replace_range(start..end, "<c r=\"B1\" t=\"n\"></c>");
        std::fs::write(&f, with_files(&bytes, &[(at, xml)]).unwrap()).unwrap();
        let read = call(
            "sheet_read",
            json!({"path": p, "sheet": "S", "range": "A1:C1"}),
        )
        .to_string();
        assert!(read.contains("[\"a\",null,3]"), "{read}");
    }
}
