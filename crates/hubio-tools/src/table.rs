//! Des tables que les agents et l'utilisateur modifient ligne par ligne :
//! `table_create`, `table_read`, `table_edit` (agents) et `table_rows`,
//! `table_save` (l'app Tables). Voir docs/tables.md.
//!
//! - **Un fichier CSV** sous `~/` (`~/Documents/Tables/<nom>.csv` pour
//!   l'app) : une première ligne d'en-têtes, une ligne par enregistrement.
//!   Lisible par tout tableur ; c'est lui qu'on range dans un hub, qu'on
//!   cherche, qu'on met à la corbeille.
//! - **Des lignes à identifiant stable**, gardées par la base des documents
//!   du cœur ([`crate::doc_store`], comme les blocs de Docs) : chaque ligne
//!   y est une « unité », avec qui l'a changée en dernier et les versions.
//! - **Des colonnes typées** : texte, nombre, date (AAAA-MM-JJ), oui/non,
//!   choix dans une liste. Le schéma est gardé avec le document dans la
//!   base (`meta`) ; sans lui (fichier venu d'ailleurs), les types sont
//!   déduits des valeurs. Une valeur qui ne va pas au type est refusée.
//! - **L'utilisateur gagne** : un agent ne modifie ou ne supprime qu'une
//!   ligne qu'il a lue telle qu'elle est ; supprimer une colonne demande
//!   d'avoir lu toute la table. Une app écrit avec l'empreinte de chaque
//!   ligne qu'elle a montrée (`base`).
//! - **Défaisable** : la version d'avant est gardée comme pour `doc_edit`
//!   ([`UndoEntry::Revert`]) ; une table créée se supprime ([`UndoEntry::Remove`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::doc::{keep, load, normalize, ok, replace_file, store_error};
use crate::doc_store::{Author, DocStore, block_digest};
use crate::{
    HomePath, Tool, ToolContext, ToolEffect, ToolError, ToolRun, UndoEntry, parse, schema_of,
};

pub const CREATE_TOOL: &str = "table_create";
pub const READ_TOOL: &str = "table_read";
pub const EDIT_TOOL: &str = "table_edit";
pub const ROWS_TOOL: &str = "table_rows";
pub const SAVE_TOOL: &str = "table_save";

/// La clé du schéma dans la base des documents.
const SCHEMA_KEY: &str = "table.columns";
/// Colonnes au plus.
const MAX_COLUMNS: usize = 64;
/// Lignes rendues au plus par `table_read`.
const MAX_READ: usize = 500;
const DEFAULT_READ: usize = 200;
/// Opérations au plus par appel.
const MAX_EDITS: usize = 200;
/// Une cellule plus longue est refusée.
const MAX_CELL: usize = 10_000;

pub(crate) fn tools() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(TableCreate),
        Arc::new(TableRead),
        Arc::new(TableEdit),
    ]
}

pub(crate) fn app_tools() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(TableCreate),
        Arc::new(TableRows),
        Arc::new(TableSave),
    ]
}

// ---- Colonnes et valeurs ----------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ColType {
    #[default]
    Text,
    Number,
    /// AAAA-MM-JJ.
    Date,
    /// true / false.
    Bool,
    /// Une valeur de `options`.
    Select,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Column {
    /// Column name, unique in the table.
    pub name: String,
    /// text (default), number, date (YYYY-MM-DD), bool, select.
    #[serde(rename = "type", default)]
    pub kind: ColType,
    /// For select: the allowed values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

fn invalid(msg: impl Into<String>) -> ToolError {
    ToolError::Invalid(msg.into())
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let num = |r: std::ops::Range<usize>| s[r].parse::<u32>().ok();
    let (Some(y), Some(m), Some(d)) = (num(0..4), num(5..7), num(8..10)) else {
        return false;
    };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    s[0..4].bytes().all(|c| c.is_ascii_digit()) && (1..=days).contains(&d)
}

fn number_text(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// Un nombre qui se relit et se réécrit tel quel (pas `01234`, ni un
/// identifiant de 17 chiffres que f64 arrondirait).
fn exact_number(s: &str) -> Option<f64> {
    let n = parse_number(s)?;
    let digits = s.chars().filter(char::is_ascii_digit).count();
    (number_text(n) == s.trim() && digits <= 15).then_some(n)
}

fn parse_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() || t.len() > 40 {
        return None;
    }
    t.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// La valeur d'une cellule pour un agent ou l'app : nulle si vide, un nombre
/// ou un booléen si la colonne l'est et que le texte s'y prête, sinon le
/// texte tel qu'il est (un fichier modifié ailleurs peut ne pas respecter
/// le type).
fn to_json(col: &Column, cell: &str) -> Value {
    if cell.is_empty() {
        return Value::Null;
    }
    match col.kind {
        ColType::Number => match exact_number(cell) {
            Some(n) if n.fract() == 0.0 && n.abs() < 1e15 => json!(n as i64),
            Some(n) => serde_json::Number::from_f64(n).map_or_else(|| json!(cell), Value::Number),
            None => json!(cell),
        },
        ColType::Bool => match cell {
            "true" => json!(true),
            "false" => json!(false),
            _ => json!(cell),
        },
        _ => json!(cell),
    }
}

/// Le texte d'une cellule à partir d'une valeur, vérifié contre le type.
fn from_json(col: &Column, v: &Value) -> Result<String, ToolError> {
    let name = &col.name;
    let text = match v {
        Value::Null => return Ok(String::new()),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => {
            return Err(invalid(format!(
                "column \"{name}\": a value must be text, a number, true/false or null"
            )));
        }
    };
    if text.chars().count() > MAX_CELL {
        return Err(invalid(format!(
            "column \"{name}\": {MAX_CELL} characters at most"
        )));
    }
    if text.is_empty() {
        return Ok(text);
    }
    match col.kind {
        ColType::Text => Ok(text),
        ColType::Number => parse_number(&text).map(number_text).ok_or_else(|| {
            invalid(format!(
                "column \"{name}\" holds numbers: \"{text}\" is not one"
            ))
        }),
        ColType::Date => {
            let t = text.trim();
            if is_date(t) {
                Ok(t.to_owned())
            } else {
                Err(invalid(format!(
                    "column \"{name}\" holds dates as YYYY-MM-DD: \"{text}\" is not one"
                )))
            }
        }
        ColType::Bool => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" => Ok("true".into()),
            "false" | "no" => Ok("false".into()),
            _ => Err(invalid(format!(
                "column \"{name}\" holds true or false: \"{text}\" is not one"
            ))),
        },
        ColType::Select => {
            if col.options.is_empty() || col.options.contains(&text) {
                Ok(text)
            } else {
                Err(invalid(format!(
                    "column \"{name}\" holds one of {}: \"{text}\" is not one",
                    serde_json::to_string(&col.options).unwrap_or_default()
                )))
            }
        }
    }
}

/// Le type que les valeurs d'une colonne suggèrent (fichier sans schéma).
fn infer(cells: &[&str]) -> ColType {
    let full: Vec<&str> = cells.iter().copied().filter(|c| !c.is_empty()).collect();
    if full.is_empty() {
        return ColType::Text;
    }
    if full.iter().all(|c| exact_number(c).is_some()) {
        ColType::Number
    } else if full.iter().all(|c| is_date(c)) {
        ColType::Date
    } else if full.iter().all(|c| matches!(*c, "true" | "false")) {
        ColType::Bool
    } else {
        ColType::Text
    }
}

fn check_columns(columns: &[Column]) -> Result<(), ToolError> {
    if columns.is_empty() {
        return Err(invalid("a table needs at least one column"));
    }
    if columns.len() > MAX_COLUMNS {
        return Err(invalid(format!("{MAX_COLUMNS} columns at most")));
    }
    let mut names = BTreeSet::new();
    for c in columns {
        check_name(&c.name)?;
        if !names.insert(c.name.to_lowercase()) {
            return Err(invalid(format!("two columns named \"{}\"", c.name)));
        }
        if c.kind == ColType::Select
            && c.options
                .iter()
                .any(|o| o.is_empty() || o.chars().count() > 100)
        {
            return Err(invalid(format!(
                "column \"{}\": options are 1 to 100 characters",
                c.name
            )));
        }
        if c.kind != ColType::Select && !c.options.is_empty() {
            return Err(invalid(format!(
                "column \"{}\": options only go with type select",
                c.name
            )));
        }
    }
    Ok(())
}

fn check_name(name: &str) -> Result<(), ToolError> {
    if name.trim().is_empty()
        || name.trim() != name
        || name.chars().count() > 80
        || name.chars().any(char::is_control)
    {
        return Err(invalid(format!(
            "column name \"{name}\": 1 to 80 characters, no leading or trailing space"
        )));
    }
    Ok(())
}

// ---- CSV --------------------------------------------------------------------

/// Les enregistrements d'un texte CSV (fins de ligne `\n`), chacun avec sa
/// fin de ligne ; une ligne vide n'en est pas un.
fn records(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    // Comme `fields` : un guillemet n'ouvre qu'au début d'un champ ; dedans,
    // `""` est un guillemet. Ailleurs (`5" nail`), c'est un caractère.
    let mut quoted = false;
    let mut start = true;
    let mut closed = false;
    for c in text.chars() {
        cur.push(c);
        let was_closed = std::mem::take(&mut closed);
        if quoted {
            if c == '"' {
                quoted = false;
                closed = true;
            }
            continue;
        }
        if c == '"' && (start || was_closed) {
            quoted = true;
            start = false;
            continue;
        }
        start = c == ',' || c == '\n';
        if c == '\n' {
            if cur.trim().is_empty() {
                cur.clear();
            } else {
                out.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.trim().is_empty() {
        cur.push('\n');
        out.push(cur);
    }
    out
}

/// Les champs d'un enregistrement.
fn fields(record: &str) -> Vec<String> {
    let rec = record.strip_suffix('\n').unwrap_or(record);
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = rec.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted => {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            }
            '"' if cur.is_empty() => quoted = true,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// Un enregistrement CSV, avec sa fin de ligne.
fn record(cells: &[String]) -> String {
    let mut out = String::new();
    for (i, c) in cells.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        // Une ligne d'une seule cellule vide s'écrit `""` : une ligne blanche
        // ne serait pas relue comme une ligne.
        let needs = c.contains([',', '"', '\n', '\r'])
            || c.trim() != c
            || (cells.len() == 1 && c.is_empty());
        if needs {
            out.push('"');
            out.push_str(&c.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(c);
        }
    }
    out.push('\n');
    out
}

// ---- La table ---------------------------------------------------------------

#[derive(Debug, Clone)]
struct Row {
    /// Vide pour une ligne neuve.
    id: String,
    cells: Vec<String>,
}

#[derive(Debug, Clone)]
struct Table {
    columns: Vec<Column>,
    rows: Vec<Row>,
}

impl Table {
    /// Lit le texte (normalisé) avec le schéma connu, s'il y en a un.
    fn parse(text: &str, schema: Option<&[Column]>) -> Table {
        // Un export d'Excel commence par une marque d'ordre (U+FEFF).
        let recs = records(text.strip_prefix('\u{feff}').unwrap_or(text));
        let mut iter = recs.iter();
        let header = iter.next().map(|h| fields(h)).unwrap_or_default();
        let rows: Vec<Vec<String>> = iter.map(|r| fields(r)).collect();
        let width = rows
            .iter()
            .map(Vec::len)
            .chain([header.len()])
            .max()
            .unwrap_or(0);
        let mut taken = BTreeSet::new();
        let mut columns = Vec::with_capacity(width);
        for i in 0..width {
            let raw = header
                .get(i)
                .map(|h| h.trim().to_owned())
                .unwrap_or_default();
            let mut name = if raw.is_empty()
                || raw.chars().count() > 80
                || raw.chars().any(char::is_control)
            {
                format!("Column {}", i + 1)
            } else {
                raw
            };
            while !taken.insert(name.to_lowercase()) {
                name = format!("{name} ({})", i + 1);
            }
            let known = schema
                .and_then(|s| s.iter().find(|c| c.name == name))
                .cloned();
            columns.push(known.unwrap_or_else(|| {
                let cells: Vec<&str> = rows
                    .iter()
                    .map(|r| r.get(i).map_or("", String::as_str))
                    .collect();
                Column {
                    name,
                    kind: infer(&cells),
                    options: Vec::new(),
                }
            }));
        }
        let rows = rows
            .into_iter()
            .map(|mut cells| {
                cells.resize(width, String::new());
                Row {
                    id: String::new(),
                    cells,
                }
            })
            .collect();
        Table { columns, rows }
    }

    fn header(&self) -> String {
        record(
            &self
                .columns
                .iter()
                .map(|c| c.name.clone())
                .collect::<Vec<_>>(),
        )
    }

    fn row_raw(row: &Row) -> String {
        record(&row.cells)
    }

    fn text(&self) -> String {
        let mut out = self.header();
        for r in &self.rows {
            out.push_str(&Self::row_raw(r));
        }
        out
    }

    fn col(&self, name: &str) -> Result<usize, ToolError> {
        self.columns
            .iter()
            .position(|c| c.name == name)
            .or_else(|| {
                self.columns
                    .iter()
                    .position(|c| c.name.eq_ignore_ascii_case(name))
            })
            .ok_or_else(|| {
                invalid(format!(
                    "no column \"{name}\"; the columns are {}",
                    serde_json::to_string(
                        &self.columns.iter().map(|c| &c.name).collect::<Vec<_>>()
                    )
                    .unwrap_or_default()
                ))
            })
    }

    fn row(&self, id: &str) -> Result<usize, ToolError> {
        self.rows.iter().position(|r| r.id == id).ok_or_else(|| {
            invalid(format!(
                "no row {id}: it was deleted, or the id is wrong. Read the table again."
            ))
        })
    }

    fn values(&self, row: &Row) -> Map<String, Value> {
        self.columns
            .iter()
            .zip(&row.cells)
            .map(|(c, v)| (c.name.clone(), to_json(c, v)))
            .collect()
    }

    /// Les cellules d'une ligne à partir de valeurs nommées (`base` : la
    /// ligne d'avant, pour une mise à jour partielle).
    fn cells(
        &self,
        values: &Map<String, Value>,
        base: Option<&[String]>,
    ) -> Result<Vec<String>, ToolError> {
        let mut cells = base
            .map(<[String]>::to_vec)
            .unwrap_or_else(|| vec![String::new(); self.columns.len()]);
        for (name, v) in values {
            let i = self.col(name)?;
            cells[i] = from_json(&self.columns[i], v)?;
        }
        Ok(cells)
    }

    fn columns_json(&self) -> Value {
        json!(self.columns)
    }
}

fn check_path(path: &HomePath) -> Result<(), ToolError> {
    let t = path.tilde();
    if t.starts_with("~/.hubio") {
        return Err(invalid(format!("{t}: forbidden")));
    }
    let csv = path
        .file_name()
        .and_then(|n| n.rsplit_once('.'))
        .is_some_and(|(_, e)| e.eq_ignore_ascii_case("csv"));
    if !csv {
        return Err(invalid(format!("{t}: tables are .csv files")));
    }
    Ok(())
}

fn store(ctx: &ToolContext) -> Result<&DocStore, ToolError> {
    ctx.docs().map(|s| s.as_ref()).ok_or_else(|| {
        ToolError::Failed("tables need the document store, which is not open".into())
    })
}

/// Le schéma gardé pour ce fichier.
fn schema(store: &DocStore, tilde: &str) -> Option<Vec<Column>> {
    store
        .meta(tilde, SCHEMA_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
}

/// La table du fichier, avec les identifiants stables de ses lignes (le
/// fichier est rapproché de la base, ou y entre) et son schéma (gardé).
fn open(ctx: &ToolContext, path: &HomePath, work: &str) -> Result<Table, ToolError> {
    let store = store(ctx)?;
    let tilde = path.tilde();
    let known = schema(store, &tilde);
    let mut table = Table::parse(work, known.as_deref());
    let header = records(work).into_iter().next().unwrap_or_default();
    let raws: Vec<String> = records(work).into_iter().skip(1).collect();
    let blocks: Vec<(&str, &str)> = raws.iter().map(|r| (r.as_str(), "")).collect();
    let ids = store
        .sync(&tilde, work, &header, &blocks, Author::Import)
        .map_err(store_error)?;
    for (row, id) in table.rows.iter_mut().zip(ids) {
        row.id = id;
    }
    if known.as_deref() != Some(&table.columns[..]) {
        store
            .set_meta(
                &tilde,
                SCHEMA_KEY,
                &serde_json::to_string(&table.columns).unwrap_or_default(),
            )
            .map_err(store_error)?;
    }
    Ok(table)
}

// ---- table_create -----------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateArgs {
    /// The new table, a .csv file, for example "~/Documents/Tables/Budget.csv".
    path: String,
    /// The columns, in order.
    columns: Vec<Column>,
    /// First rows, each an object of column name → value.
    #[serde(default)]
    rows: Vec<Map<String, Value>>,
}

struct TableCreate;

impl Tool for TableCreate {
    fn name(&self) -> &'static str {
        CREATE_TOOL
    }
    fn description(&self) -> &'static str {
        "Creates a table: a .csv file with typed columns (text, number, date YYYY-MM-DD, bool, select with options) and optional first rows. The user sees it in the Tables app (~/Documents/Tables/). Refuses to overwrite a file. Undoable."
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
    check_path(&path)?;
    check_columns(&a.columns)?;
    if a.rows.len() > MAX_EDITS {
        return Err(invalid(format!(
            "{MAX_EDITS} rows at most at creation: add the rest with table_edit"
        )));
    }
    let store = store(ctx)?;
    let tilde = path.tilde();
    let _held = store.hold(&tilde);
    let mut table = Table {
        columns: a.columns.clone(),
        rows: Vec::new(),
    };
    for (n, values) in a.rows.iter().enumerate() {
        let cells = table.cells(values, None).map_err(|e| prefix(n, "row", e))?;
        table.rows.push(Row {
            id: String::new(),
            cells,
        });
    }
    let text = table.text();
    if text.len() > 1024 * 1024 {
        return Err(invalid("the table would be over 1 MB"));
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
                    "{tilde} already exists: pick another name, or edit it with table_edit"
                ))
            } else {
                e.into()
            }
        })?;
    std::io::Write::write_all(&mut file, text.as_bytes())?;
    drop(file);
    let raws: Vec<String> = table.rows.iter().map(Table::row_raw).collect();
    let blocks: Vec<(&str, &str)> = raws.iter().map(|r| (r.as_str(), "")).collect();
    // Un chemin que la base connaît encore (tableau défait ou mis à la
    // corbeille, base purgée au démarrage seulement) : une version neuve, à
    // l'auteur de la création, pas une lecture « venue d'ailleurs ».
    let saved = (|| -> anyhow::Result<Vec<String>> {
        let ids = if store.blocks(&tilde)?.is_some() {
            let author = task.map_or(Author::User, Author::Task);
            let kept = vec![None; blocks.len()];
            store.commit(&tilde, &text, &table.header(), &blocks, kept, author)?
        } else {
            let first = task.map_or(Author::Import, Author::Task);
            store.sync(&tilde, &text, &table.header(), &blocks, first)?
        };
        store.set_meta(
            &tilde,
            SCHEMA_KEY,
            &serde_json::to_string(&table.columns).unwrap_or_default(),
        )?;
        Ok(ids)
    })();
    let ids = match saved {
        Ok(ids) => ids,
        Err(e) => {
            // Sans ses lignes dans la base, le tableau ne s'éditerait pas :
            // on retire le fichier tout juste écrit.
            let _ = ctx.home().remove_file(path.relative());
            return Err(store_error(e));
        }
    };
    if let Some(t) = task {
        store.set_seen(
            t,
            &tilde,
            ids.iter()
                .cloned()
                .zip(raws.iter().map(|r| block_digest(r)))
                .collect(),
        );
    }
    let mut done = ok(json!({"path": tilde, "columns": table.columns_json(), "rows": ids}));
    done.undo = Some(UndoEntry::Remove { path: tilde });
    Ok(done)
}

fn prefix(n: usize, what: &str, e: ToolError) -> ToolError {
    match e {
        ToolError::Invalid(m) => ToolError::Invalid(format!("{what} {n}: {m}")),
        other => other,
    }
}

// ---- table_read -------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    /// The table, a .csv file.
    path: String,
    /// Only rows whose cells contain this text (any column, case ignored).
    #[serde(default)]
    search: Option<String>,
    /// Only rows where each named column equals the value.
    #[serde(default, rename = "where")]
    filter: Option<Map<String, Value>>,
    /// Start after this row id (the `next` of a previous read).
    #[serde(default)]
    after: Option<String>,
    /// Rows to return, 200 by default, 500 at most.
    #[serde(default)]
    limit: Option<usize>,
}

struct TableRead;

impl Tool for TableRead {
    fn name(&self) -> &'static str {
        READ_TOOL
    }
    fn description(&self) -> &'static str {
        "Reads a table (.csv): its typed columns and its rows, each with a stable id and its values by column name. Filter with search (text anywhere) or where (column equals value). Read rows before changing or deleting them with table_edit."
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
        read(ctx, None, args)
    }
    fn run_for_task(
        &self,
        ctx: &ToolContext,
        task: u64,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        read(ctx, Some(task), args)
    }
}

fn read(ctx: &ToolContext, task: Option<u64>, args: &Value) -> Result<ToolRun, ToolError> {
    let a: ReadArgs = parse(args)?;
    let path = HomePath::parse(&a.path)?;
    check_path(&path)?;
    let store = store(ctx)?;
    let tilde = path.tilde();
    let held = store.hold(&tilde);
    let work = normalize(&load(ctx, &path)?);
    let table = open(ctx, &path, &work)?;
    drop(held);
    let limit = a.limit.unwrap_or(DEFAULT_READ).clamp(1, MAX_READ);
    let search = a
        .search
        .as_deref()
        .map(str::to_lowercase)
        .filter(|s| !s.is_empty());
    let mut filter = Vec::new();
    for (name, v) in a.filter.iter().flatten() {
        let i = table.col(name)?;
        filter.push((i, from_json(&table.columns[i], v)?));
    }
    let start = match &a.after {
        Some(id) => table.row(id)? + 1,
        None => 0,
    };
    let mut rows = Vec::new();
    let mut shown = Vec::new();
    let mut next = None;
    let mut matched = 0usize;
    for r in &table.rows[start..] {
        if let Some(s) = &search
            && !r.cells.iter().any(|c| c.to_lowercase().contains(s))
        {
            continue;
        }
        if !filter.iter().all(|(i, v)| r.cells[*i] == *v) {
            continue;
        }
        matched += 1;
        if rows.len() == limit {
            if next.is_none() {
                next = shown.last().cloned();
            }
            continue;
        }
        rows.push(json!({"id": r.id, "values": table.values(r)}));
        shown.push(r.id.clone());
    }
    if let Some(t) = task {
        // Ce que la tâche a lu : elle pourra le modifier ou le supprimer.
        let wanted: BTreeSet<&str> = shown.iter().map(String::as_str).collect();
        let mut known = store.seen(t, &tilde).unwrap_or_default();
        for r in table.rows.iter().filter(|r| wanted.contains(r.id.as_str())) {
            known.insert(r.id.clone(), block_digest(&Table::row_raw(r)));
        }
        store.set_seen(t, &tilde, known);
    }
    let mut out = json!({
        "path": tilde,
        "columns": table.columns_json(),
        "total": table.rows.len(),
        "rows": rows,
    });
    if a.search.is_some() || a.filter.is_some() {
        out["matched"] = json!(matched);
    }
    if let Some(n) = next {
        out["next"] = json!(n);
        out["note"] = json!("more rows follow: call table_read again with after = next");
    }
    Ok(ok(out))
}

// ---- table_edit -------------------------------------------------------------

/// Une opération sur une table.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Edit {
    /// Adds a row (values by column name; missing columns stay empty),
    /// at the end, or after / before a row id.
    AddRow {
        values: Map<String, Value>,
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        before: Option<String>,
    },
    /// Changes the named cells of a row you have read.
    UpdateRow {
        id: String,
        values: Map<String, Value>,
    },
    /// Deletes a row you have read.
    DeleteRow { id: String },
    /// Adds an empty column, at the end or after a column.
    AddColumn {
        column: Column,
        #[serde(default)]
        after: Option<String>,
    },
    /// Renames a column.
    RenameColumn { name: String, to: String },
    /// Deletes a column and its values (read the whole table first).
    DeleteColumn { name: String },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditArgs {
    /// The table, a .csv file.
    path: String,
    /// The operations, applied in order; all land or none does.
    edits: Vec<Edit>,
}

struct TableEdit;

impl Tool for TableEdit {
    fn name(&self) -> &'static str {
        EDIT_TOOL
    }
    fn description(&self) -> &'static str {
        "Edits a table (.csv) in place: add_row, update_row (only the named cells), delete_row (ids from table_read), add_column, rename_column, delete_column. Values are checked against the column types. A row the user changed since your read is refused: read again. All edits land or none does. Undoable."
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
        let a: EditArgs = parse(args)?;
        edit_table(ctx, &a.path, &a.edits, Mode::Agent(None))
    }
    fn run_for_task(
        &self,
        ctx: &ToolContext,
        task: u64,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let a: EditArgs = parse(args)?;
        edit_table(ctx, &a.path, &a.edits, Mode::Agent(Some(task)))
    }
}

/// Qui écrit : l'agent d'une tâche (garde : ce qu'elle a lu), ou l'app pour
/// l'utilisateur (garde : l'empreinte de chaque ligne montrée).
enum Mode {
    Agent(Option<u64>),
    App(BTreeMap<String, String>),
}

fn apply(table: &mut Table, edit: &Edit) -> Result<(), ToolError> {
    match edit {
        Edit::AddRow {
            values,
            after,
            before,
        } => {
            let cells = table.cells(values, None)?;
            let at = match (after, before) {
                (Some(_), Some(_)) => return Err(invalid("give after or before, not both")),
                (Some(id), None) => table.row(id)? + 1,
                (None, Some(id)) => table.row(id)?,
                (None, None) => table.rows.len(),
            };
            table.rows.insert(
                at,
                Row {
                    id: String::new(),
                    cells,
                },
            );
        }
        Edit::UpdateRow { id, values } => {
            let i = table.row(id)?;
            let cells = table.cells(values, Some(&table.rows[i].cells))?;
            table.rows[i].cells = cells;
        }
        Edit::DeleteRow { id } => {
            let i = table.row(id)?;
            table.rows.remove(i);
        }
        Edit::AddColumn { column, after } => {
            if table.columns.len() >= MAX_COLUMNS {
                return Err(invalid(format!("{MAX_COLUMNS} columns at most")));
            }
            let at = match after {
                Some(name) => table.col(name)? + 1,
                None => table.columns.len(),
            };
            let mut columns = table.columns.clone();
            columns.insert(at, column.clone());
            check_columns(&columns)?;
            table.columns = columns;
            for r in &mut table.rows {
                r.cells.insert(at, String::new());
            }
        }
        Edit::RenameColumn { name, to } => {
            let i = table.col(name)?;
            let mut columns = table.columns.clone();
            columns[i].name = to.clone();
            check_columns(&columns)?;
            table.columns = columns;
        }
        Edit::DeleteColumn { name } => {
            let i = table.col(name)?;
            if table.columns.len() == 1 {
                return Err(invalid("a table keeps at least one column"));
            }
            table.columns.remove(i);
            for r in &mut table.rows {
                r.cells.remove(i);
            }
        }
    }
    Ok(())
}

fn edit_table(
    ctx: &ToolContext,
    path: &str,
    edits: &[Edit],
    mode: Mode,
) -> Result<ToolRun, ToolError> {
    let task = match &mode {
        Mode::Agent(t) => *t,
        Mode::App(_) => None,
    };
    let path = HomePath::parse(path)?;
    check_path(&path)?;
    if edits.is_empty() {
        return Err(invalid("edits is empty"));
    }
    if edits.len() > MAX_EDITS {
        return Err(invalid(format!("at most {MAX_EDITS} edits per call")));
    }
    let store = store(ctx)?;
    let tilde = path.tilde();
    let _held = store.hold(&tilde);
    let before = load(ctx, &path)?;
    let crlf = before.contains("\r\n");
    let work = normalize(&before);
    let mut table = open(ctx, &path, &work)?;
    let digests: BTreeMap<String, String> = table
        .rows
        .iter()
        .map(|r| (r.id.clone(), block_digest(&Table::row_raw(r))))
        .collect();
    // L'utilisateur gagne : une ligne que l'auteur n'a pas vue telle
    // qu'elle est n'est ni modifiée ni supprimée.
    let seen = match &mode {
        Mode::App(bases) => bases.clone(),
        Mode::Agent(Some(t)) => store.seen(*t, &tilde).unwrap_or_default(),
        Mode::Agent(None) => BTreeMap::new(),
    };
    let read_as_is = |id: &str| digests.get(id).is_some_and(|d| seen.get(id) == Some(d));
    for (n, edit) in edits.iter().enumerate() {
        match edit {
            Edit::UpdateRow { id, .. } | Edit::DeleteRow { id }
                if digests.contains_key(id) && !read_as_is(id) =>
            {
                let msg = match &mode {
                    Mode::App(_) => {
                        format!("edit {n}: row {id} changed since you saw it. Nothing was written.")
                    }
                    Mode::Agent(_) if !seen.contains_key(id) => format!(
                        "edit {n}: you have not read row {id} in this thread: read the table first (table_read). Nothing was written."
                    ),
                    Mode::Agent(_) => format!(
                        "edit {n}: row {id} was changed since you read it. Read the table again (table_read) and redo the edit on what stands now. Nothing was written."
                    ),
                };
                return Err(invalid(msg));
            }
            Edit::DeleteColumn { .. }
                if matches!(mode, Mode::Agent(_)) && !digests.keys().all(|id| read_as_is(id)) =>
            {
                return Err(invalid(format!(
                    "edit {n}: deleting a column deletes a value in every row: read the whole table as it stands first (table_read). Nothing was written."
                )));
            }
            _ => {}
        }
    }
    let old_ids: BTreeSet<String> = table.rows.iter().map(|r| r.id.clone()).collect();
    for (n, edit) in edits.iter().enumerate() {
        apply(&mut table, edit).map_err(|e| prefix(n, "edit", e))?;
    }
    let lf = table.text();
    if lf == work {
        return Ok(ok(json!({"path": tilde, "changed": false})));
    }
    let mut after = lf.clone();
    if crlf {
        after = after.replace('\n', "\r\n");
    }
    if after.len() > 1024 * 1024 {
        return Err(invalid("the table would be over 1 MB"));
    }
    if load(ctx, &path)? != before {
        return Err(ToolError::Failed(
            "the table changed while editing: read it again and redo the edit".into(),
        ));
    }
    let before_hash = match &mode {
        Mode::Agent(_) => Some(keep(ctx, &before)?),
        Mode::App(_) => None,
    };
    replace_file(ctx, &path, &after)?;
    let raws: Vec<String> = table.rows.iter().map(Table::row_raw).collect();
    let blocks: Vec<(&str, &str)> = raws.iter().map(|r| (r.as_str(), "")).collect();
    let kept: Vec<Option<String>> = table
        .rows
        .iter()
        .map(|r| (!r.id.is_empty()).then(|| r.id.clone()))
        .collect();
    let author = match &mode {
        Mode::App(_) => Author::User,
        Mode::Agent(t) => Author::Task(t.unwrap_or_default()),
    };
    let undo = before_hash.map(|before| UndoEntry::Revert {
        path: tilde.clone(),
        before,
        after: crate::doc::digest(&after),
    });
    let ids = match store.commit(&tilde, &lf, &table.header(), &blocks, kept, author) {
        Ok(ids) => ids,
        Err(e) => {
            eprintln!("hubio-tools: document store not updated for {tilde}: {e:#}");
            if let Some(t) = task {
                store.set_seen(t, &tilde, BTreeMap::new());
            }
            let mut done = ok(json!({
                "path": tilde,
                "changed": true,
                "note": "written, but the row ids could not be saved: read the table again before other edits",
            }));
            done.undo = undo;
            return Ok(done);
        }
    };
    let _ = store.set_meta(
        &tilde,
        SCHEMA_KEY,
        &serde_json::to_string(&table.columns).unwrap_or_default(),
    );
    let mut written = Vec::new();
    let mut known = BTreeMap::new();
    for ((row, id), raw) in table.rows.iter().zip(&ids).zip(&raws) {
        let d = block_digest(raw);
        let changed = digests.get(id) != Some(&d);
        let new = !old_ids.contains(id);
        // Ce que la tâche a écrit (ou lu et qui n'a pas bougé) compte comme lu.
        if new || read_as_is(id) {
            known.insert(id.clone(), d);
        }
        if (changed || new) && written.len() < 20 {
            written.push(json!({"id": id, "values": table.values(row)}));
        }
    }
    if let Some(t) = task {
        store.set_seen(t, &tilde, known);
    }
    let mut done = ok(json!({
        "path": tilde,
        "changed": true,
        "columns": table.columns_json(),
        "rows": table.rows.len(),
        "written": written,
    }));
    done.undo = undo;
    Ok(done)
}

// ---- Pour l'app Tables : table_rows et table_save ---------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RowsArgs {
    path: String,
    /// The version the user last saw: rows an agent changed since come with
    /// their values before (`before`), and rows an agent removed in `removed`.
    #[serde(default)]
    since: Option<i64>,
}

struct TableRows;

impl Tool for TableRows {
    fn name(&self) -> &'static str {
        ROWS_TOOL
    }
    fn description(&self) -> &'static str {
        "For apps: a table's columns and rows with stable ids, fingerprints (base for table_save), who changed each last, and what an agent changed since a version."
    }
    fn input_schema(&self) -> Value {
        schema_of::<RowsArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("fs", &["read"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a: RowsArgs = parse(args)?;
        Ok(vec![HomePath::parse(&a.path)?.capability("read")?])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a: RowsArgs = parse(args)?;
        let path = HomePath::parse(&a.path)?;
        check_path(&path)?;
        let store = store(ctx)?;
        let tilde = path.tilde();
        let held = store.hold(&tilde);
        let work = normalize(&load(ctx, &path)?);
        let table = open(ctx, &path, &work)?;
        let stored = store.blocks(&tilde).map_err(store_error)?;
        let rev = stored.as_ref().map_or(0, |(rev, _)| *rev);
        let past = match a.since {
            Some(since) if since >= 0 && since < rev => store
                .since(&tilde, since)
                .map_err(store_error)?
                .filter(|p| p.later.iter().any(|v| v.author == "agent")),
            _ => None,
        };
        drop(held);
        let times: BTreeMap<i64, u64> = past
            .as_ref()
            .map(|p| p.later.iter().map(|v| (v.rev, v.ts_ms)).collect())
            .unwrap_or_default();
        // Chaque ligne, comparée par ses valeurs nommées, lues avec l'en-tête
        // de sa propre version : une colonne ajoutée, retirée ou déplacée
        // entre deux versions ne décale pas les valeurs d'avant.
        let header_now: Vec<String> = table.columns.iter().map(|c| c.name.clone()).collect();
        let now: Vec<(String, String)> = table
            .rows
            .iter()
            .map(|r| (r.id.clone(), named(&header_now, &r.cells)))
            .collect();
        let changes = past.as_ref().map(|p| {
            crate::doc_store::changes_since(&now, p, |text| {
                let recs = records(text.strip_prefix('\u{feff}').unwrap_or(text));
                let header: Vec<String> = recs
                    .first()
                    .map(|h| fields(h).into_iter().map(|n| n.trim().to_owned()).collect())
                    .unwrap_or_default();
                recs.iter()
                    .skip(1)
                    .map(|r| named(&header, &fields(r)))
                    .collect()
            })
        });
        let old_values = |unit: &str| -> Value {
            let cells: BTreeMap<String, String> = serde_json::from_str(unit).unwrap_or_default();
            let mut out = Map::new();
            for (name, cell) in cells {
                let col = table
                    .columns
                    .iter()
                    .find(|c| c.name == name)
                    .cloned()
                    .unwrap_or(Column {
                        name: name.clone(),
                        kind: ColType::Text,
                        options: Vec::new(),
                    });
                out.insert(name, to_json(&col, &cell));
            }
            Value::Object(out)
        };
        let rows: Vec<Value> = table
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut v = json!({
                    "id": r.id,
                    "values": table.values(r),
                    "base": block_digest(&Table::row_raw(r)),
                });
                if let Some(s) = stored.as_ref().and_then(|(_, list)| list.get(i))
                    && s.id == r.id
                {
                    v["rev"] = json!(s.rev);
                    v["by"] = json!(s.author);
                    if let Some(t) = s.task {
                        v["task"] = json!(t);
                    }
                    if let Some(at) = times.get(&s.rev) {
                        v["at"] = json!(at);
                    }
                    if s.author == "agent"
                        && let Some((changed, _)) = &changes
                    {
                        match changed.get(&r.id) {
                            Some(Some(before)) => {
                                // Une colonne ajoutée ou retirée change le
                                // texte de chaque ligne, pas ses valeurs.
                                let old = old_values(before);
                                let now = table.values(r);
                                let same = now
                                    .iter()
                                    .all(|(k, v)| old.get(k).unwrap_or(&Value::Null) == v);
                                if !same {
                                    v["change"] = json!("edited");
                                    v["before"] = old;
                                }
                            }
                            Some(None) => v["change"] = json!("added"),
                            None => {}
                        }
                    }
                }
                v
            })
            .collect();
        let mut out = json!({
            "path": tilde,
            "rev": rev,
            "columns": table.columns_json(),
            "rows": rows,
        });
        if let Some((_, gone)) = &changes {
            out["removed"] = json!(
                gone.iter()
                    .map(|(after, raw)| json!({"after": after, "values": old_values(raw)}))
                    .collect::<Vec<_>>()
            );
        }
        Ok(ok(out))
    }
}

/// Une ligne comme unité de comparaison : ses valeurs nommées (JSON, clés
/// triées), indépendantes de l'ordre des colonnes.
fn named(header: &[String], cells: &[String]) -> String {
    let map: BTreeMap<&str, &str> = header
        .iter()
        .map(String::as_str)
        .zip(
            cells
                .iter()
                .map(String::as_str)
                .chain(std::iter::repeat("")),
        )
        .collect();
    serde_json::to_string(&map).unwrap_or_default()
}

/// Une opération de l'app : comme `table_edit`, avec l'empreinte (`base`)
/// de la ligne telle que l'app l'a montrée.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum AppEdit {
    AddRow {
        values: Map<String, Value>,
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        before: Option<String>,
    },
    UpdateRow {
        id: String,
        base: String,
        values: Map<String, Value>,
    },
    DeleteRow {
        id: String,
        base: String,
    },
    AddColumn {
        column: Column,
        #[serde(default)]
        after: Option<String>,
    },
    RenameColumn {
        name: String,
        to: String,
    },
    DeleteColumn {
        name: String,
    },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveArgs {
    path: String,
    edits: Vec<AppEdit>,
}

struct TableSave;

impl Tool for TableSave {
    fn name(&self) -> &'static str {
        SAVE_TOOL
    }
    fn description(&self) -> &'static str {
        "For apps: edits a table for the user (rows and columns), each changed or deleted row guarded by its fingerprint from table_rows."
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
        let mut bases = BTreeMap::new();
        let edits: Vec<Edit> = a
            .edits
            .into_iter()
            .map(|e| match e {
                AppEdit::AddRow {
                    values,
                    after,
                    before,
                } => Edit::AddRow {
                    values,
                    after,
                    before,
                },
                AppEdit::UpdateRow { id, base, values } => {
                    bases.insert(id.clone(), base);
                    Edit::UpdateRow { id, values }
                }
                AppEdit::DeleteRow { id, base } => {
                    bases.insert(id.clone(), base);
                    Edit::DeleteRow { id }
                }
                AppEdit::AddColumn { column, after } => Edit::AddColumn { column, after },
                AppEdit::RenameColumn { name, to } => Edit::RenameColumn { name, to },
                AppEdit::DeleteColumn { name } => Edit::DeleteColumn { name },
            })
            .collect();
        let mut done = edit_table(ctx, &a.path, &edits, Mode::App(bases))?;
        done.undo = None;
        Ok(done)
    }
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
    fn csv_round_trips() {
        let text = "Name,Note\n\"Smith, Jo\",\"said \"\"hi\"\"\nthen left\"\nA, b\n";
        let recs = records(text);
        assert_eq!(recs.len(), 3);
        assert_eq!(
            fields(&recs[1]),
            vec!["Smith, Jo", "said \"hi\"\nthen left"]
        );
        let t = Table::parse(text, None);
        assert_eq!(
            t.text(),
            "Name,Note\n\"Smith, Jo\",\"said \"\"hi\"\"\nthen left\"\nA,\" b\"\n"
        );
        let blank = Table::parse("A\n\"\"\n", None);
        assert_eq!(blank.rows.len(), 1);
        assert_eq!(blank.text(), "A\n\"\"\n");
        // Un guillemet au milieu d'un champ est un caractère : pas de fusion.
        let inch = Table::parse("Item,N\n5\" nail,3\nbolt,4\nscrew 2\" long,9\n", None);
        assert_eq!(inch.rows.len(), 3);
        assert_eq!(inch.rows[2].cells, vec!["screw 2\" long", "9"]);
        // Des identifiants restent du texte, tels quels.
        let ids = Table::parse("\u{feff}Zip,Id,P\n01234,12345678901234567,1.50\n", None);
        assert_eq!(ids.columns[0].name, "Zip");
        assert!(ids.columns.iter().all(|c| c.kind == ColType::Text));
        assert_eq!(infer(&["12", "3.5"]), ColType::Number);
        assert_eq!(record(&["\t".to_owned()]), "\"\t\"\n");
        assert!(is_date("2024-02-29") && !is_date("2023-02-29") && !is_date("2024-13-01"));
        assert_eq!(infer(&["1", "2.5", ""]), ColType::Number);
        assert_eq!(infer(&["2024-01-01"]), ColType::Date);
    }

    #[test]
    fn before_values_follow_their_own_header_and_ids_stay_apart() {
        let (d, ctx) = setup();
        let agents = Registry::standard();
        let apps = Registry::for_apps();
        let p = "~/Documents/Tables/T.csv";
        let agent = |name: &str, args: Value| -> Result<Value, ToolError> {
            agents.validate(name, &args).map_err(ToolError::Invalid)?;
            let out = agents.get(name).unwrap().run_for_task(&ctx, 3, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let app = |name: &str, args: Value| -> Result<Value, ToolError> {
            apps.validate(name, &args).map_err(ToolError::Invalid)?;
            let out = apps.get(name).unwrap().run(&ctx, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        // Une colonne « id » ne cache pas l'identifiant de la ligne.
        let c = agent(
            "table_create",
            json!({"path": p, "columns": [{"name": "id"}, {"name": "A"}, {"name": "B"}],
            "rows": [{"id": "x1", "A": "a1", "B": "b1"}]}),
        )
        .unwrap();
        let row = c["rows"][0].as_str().unwrap().to_owned();
        let r = agent("table_read", json!({"path": p})).unwrap();
        assert_eq!(r["rows"][0]["id"], row.as_str());
        assert_eq!(r["rows"][0]["values"]["id"], "x1");
        let seen = app("table_rows", json!({"path": p})).unwrap();
        let rev = seen["rev"].as_i64().unwrap();
        // L'utilisateur ajoute une colonne M après A, puis l'agent change B.
        app("table_save", json!({"path": p, "edits": [{"op": "add_column", "column": {"name": "M"}, "after": "A"}]})).unwrap();
        let base = app("table_rows", json!({"path": p})).unwrap()["rows"][0]["base"].clone();
        app("table_save", json!({"path": p, "edits": [{"op": "update_row", "id": row, "base": base, "values": {"M": "m1"}}]})).unwrap();
        agent("table_read", json!({"path": p})).unwrap();
        agent(
            "table_edit",
            json!({"path": p, "edits": [{"op": "update_row", "id": row, "values": {"B": "b2"}}]}),
        )
        .unwrap();
        let out = app("table_rows", json!({"path": p, "since": rev})).unwrap();
        assert_eq!(out["rows"][0]["change"], "edited");
        assert_eq!(out["rows"][0]["before"]["B"], "b1");
        assert_eq!(out["rows"][0]["before"]["M"], "m1");
        // Recréé au même chemin : les lignes sont de l'agent qui l'a créé.
        std::fs::remove_file(d.path().join("Documents/Tables/T.csv")).unwrap();
        agent(
            "table_create",
            json!({"path": p, "columns": [{"name": "A"}], "rows": [{"A": "z"}]}),
        )
        .unwrap();
        let again = app("table_rows", json!({"path": p})).unwrap();
        assert_eq!(again["rows"][0]["by"], "agent");
    }

    #[test]
    fn agents_create_read_and_edit_typed_rows_and_the_user_wins() {
        let (d, ctx) = setup();
        let agents = Registry::standard();
        let apps = Registry::for_apps();
        let p = "~/Documents/Tables/Budget.csv";
        let agent = |name: &str, task: u64, args: Value| -> Result<Value, ToolError> {
            agents.validate(name, &args).map_err(ToolError::Invalid)?;
            let out = agents.get(name).unwrap().run_for_task(&ctx, task, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let app = |name: &str, args: Value| -> Result<Value, ToolError> {
            apps.validate(name, &args).map_err(ToolError::Invalid)?;
            let out = apps.get(name).unwrap().run(&ctx, &args)?;
            Ok(serde_json::from_str(&out.output).unwrap())
        };
        let c = agent(
            "table_create",
            7,
            json!({"path": p, "columns": [
                {"name": "Item"}, {"name": "Amount", "type": "number"},
                {"name": "Due", "type": "date"}, {"name": "Paid", "type": "bool"},
                {"name": "Kind", "type": "select", "options": ["Home", "Fun"]}
            ], "rows": [
                {"Item": "Rent", "Amount": 1200, "Due": "2026-01-01", "Paid": false, "Kind": "Home"},
                {"Item": "Cinema, with Jo", "Amount": "12.5", "Kind": "Fun"}
            ]}),
        )
        .unwrap();
        assert_eq!(c["rows"].as_array().unwrap().len(), 2);
        let file = std::fs::read_to_string(d.path().join("Documents/Tables/Budget.csv")).unwrap();
        assert_eq!(
            file,
            "Item,Amount,Due,Paid,Kind\nRent,1200,2026-01-01,false,Home\n\"Cinema, with Jo\",12.5,,,Fun\n"
        );
        // Refusé : type, option, colonne inconnue, fichier existant.
        for bad in [
            json!({"op": "add_row", "values": {"Amount": "lots"}}),
            json!({"op": "add_row", "values": {"Kind": "Work"}}),
            json!({"op": "add_row", "values": {"Due": "01/02/2026"}}),
            json!({"op": "add_row", "values": {"Nope": 1}}),
        ] {
            assert!(agent("table_edit", 7, json!({"path": p, "edits": [bad]})).is_err());
        }
        assert!(
            agent(
                "table_create",
                7,
                json!({"path": p, "columns": [{"name": "A"}]})
            )
            .is_err()
        );
        // Une autre tâche n'a rien lu : pas de mise à jour.
        let r = agent("table_read", 8, json!({"path": p, "search": "rent"})).unwrap();
        assert_eq!(r["rows"].as_array().unwrap().len(), 1);
        assert_eq!(r["rows"][0]["values"]["Amount"], 1200);
        assert_eq!(r["rows"][0]["values"]["Paid"], false);
        let rent = r["rows"][0]["id"].as_str().unwrap().to_owned();
        let all = agent("table_read", 9, json!({"path": p})).unwrap();
        let cinema = all["rows"][1]["id"].as_str().unwrap().to_owned();
        assert!(
            agent(
                "table_edit",
                8,
                json!({"path": p, "edits": [{"op": "delete_row", "id": cinema}]})
            )
            .is_err()
        );
        // L'utilisateur change le loyer dans l'app : la tâche 8 doit relire.
        let rows = app("table_rows", json!({"path": p})).unwrap();
        let base = rows["rows"][0]["base"].as_str().unwrap().to_owned();
        app("table_save", json!({"path": p, "edits": [{"op": "update_row", "id": rent, "base": base, "values": {"Amount": 1250}}]})).unwrap();
        assert!(
            app(
                "table_save",
                json!({"path": p, "edits": [{"op": "delete_row", "id": rent, "base": base}]})
            )
            .is_err()
        );
        let e = agent("table_edit", 8, json!({"path": p, "edits": [{"op": "update_row", "id": rent, "values": {"Paid": true}}]})).unwrap_err();
        assert!(e.to_string().contains("changed since you read it"), "{e}");
        agent("table_read", 8, json!({"path": p})).unwrap();
        let w = agent(
            "table_edit",
            8,
            json!({"path": p, "edits": [
                {"op": "update_row", "id": rent, "values": {"Paid": "yes"}},
                {"op": "add_column", "column": {"name": "Note"}, "after": "Item"},
                {"op": "add_row", "values": {"Item": "Gift", "Amount": 30}, "after": rent}
            ]}),
        )
        .unwrap();
        assert_eq!(w["rows"], 3);
        let file = std::fs::read_to_string(d.path().join("Documents/Tables/Budget.csv")).unwrap();
        assert_eq!(
            file,
            "Item,Note,Amount,Due,Paid,Kind\nRent,,1250,2026-01-01,true,Home\nGift,,30,,,\n\"Cinema, with Jo\",,12.5,,,Fun\n"
        );
        // Les ids restent ; une colonne se supprime après lecture de tout.
        let r = agent("table_read", 8, json!({"path": p})).unwrap();
        assert_eq!(r["rows"][0]["id"], rent.as_str());
        assert_eq!(r["rows"][2]["id"], cinema.as_str());
        assert!(
            agent(
                "table_edit",
                9,
                json!({"path": p, "edits": [{"op": "delete_column", "name": "Note"}]})
            )
            .is_err()
        );
        agent(
            "table_edit",
            8,
            json!({"path": p, "edits": [{"op": "delete_column", "name": "note"}]}),
        )
        .unwrap();
        // L'app voit ce que l'agent a changé depuis sa version.
        let since = rows["rev"].as_i64().unwrap();
        let seen = app("table_rows", json!({"path": p, "since": since + 1})).unwrap();
        assert_eq!(seen["rows"][0]["change"], "edited");
        assert_eq!(seen["rows"][0]["before"]["Paid"], false);
        assert_eq!(seen["rows"][0]["before"]["Amount"], 1250);
        assert_eq!(seen["rows"][1]["change"], "added");
        assert!(seen["rows"][2].get("change").is_none());
    }

    #[test]
    fn a_file_from_elsewhere_gets_inferred_types() {
        let (d, ctx) = setup();
        std::fs::write(
            d.path().join("Documents/Tables/x.csv"),
            "a,b,,c\r\n1,2024-01-01,z\r\n2,,,true\r\n",
        )
        .unwrap();
        let r = Registry::standard();
        let out = r
            .get("table_read")
            .unwrap()
            .run_for_task(&ctx, 1, &json!({"path": "~/Documents/Tables/x.csv"}))
            .unwrap();
        let v: Value = serde_json::from_str(&out.output).unwrap();
        let types: Vec<&str> = v["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["type"].as_str().unwrap())
            .collect();
        assert_eq!(types, ["number", "date", "text", "bool"]);
        assert_eq!(v["columns"][2]["name"], "Column 3");
        assert_eq!(v["rows"][1]["values"]["c"], true);
    }
}
