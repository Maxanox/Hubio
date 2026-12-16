//! Les données propres de chaque app : un clé-valeur et une base SQLite,
//! gardés par le cœur (docs/stockage.md, décision 35).
//!
//! - **Où** : `<state>/appdata/<id>/kv.db` et `app.db` (sans `--state`, en
//!   mémoire). Hors du dossier personnel : aucun outil de fichiers, donc
//!   aucun agent, n'y touche. Les documents de l'utilisateur restent des
//!   fichiers sous `~` ; ici vit l'état de l'app (réglages, index, cache,
//!   données structurées).
//! - **Droits** : `storage:kv:readwrite` et `storage:db:readwrite`, déclarés
//!   dans le `hubio.toml` de l'app (approuvés pour une app générée). Ils ne
//!   portent que sur l'espace de l'app, d'où pas de question à l'utilisateur.
//!   Aucun agent n'y accède : seules les apps passent par `app_tool`.
//! - **Clé-valeur** (`storage_*`) : une table `kv(key, value)` ; valeurs
//!   JSON, 64 Kio au plus, 10 Mio en tout.
//! - **SQL** (`db_query`, `db_exec`, `db_batch`) : une instruction par
//!   appel (`db_batch` : plusieurs, dans une transaction). L'authorizer de
//!   SQLite refuse `ATTACH`, les transactions écrites par l'app, les
//!   `PRAGMA` hors d'une courte liste et les tables virtuelles autres que
//!   FTS5 ; la base est bornée à 200 Mio (`max_page_count`), une requête à
//!   une seconde.
//! - **Sauvegarde** : une copie par jour de chaque base (API de sauvegarde
//!   de SQLite), prise avant la première écriture du jour, 7 gardées.
//!   L'utilisateur voit l'espace utilisé, restaure une copie ou efface tout
//!   (`app_data`, `app_data_restore`, `app_data_clear`).
//! - **Audit** : pas une ligne par écriture (c'est l'état de l'app, pas un
//!   document de l'utilisateur), mais les refus, les dépassements de
//!   quota, les restaurations et les effacements.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hubio_manifest::{Capability, ComponentId};
use rusqlite::config::DbConfig;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::{Value as SqlValue, ValueRef};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

use crate::core::Core;
use crate::identity::Peer;
use crate::protocol::Response;

/// Les deux droits, tels qu'une app les déclare.
pub const KV_RIGHT: &str = "storage:kv:readwrite";
pub const DB_RIGHT: &str = "storage:db:readwrite";

/// Une clé : 256 octets au plus. Une valeur : 64 Kio (JSON).
pub const MAX_KEY: usize = 256;
pub const MAX_VALUE: usize = 64 * 1024;
/// Le clé-valeur d'une app : 10 Mio en tout (clés et valeurs).
pub const KV_QUOTA: u64 = 10 * 1024 * 1024;
/// La base d'une app : 200 Mio (en pages de 4 Kio).
pub const DB_QUOTA: u64 = 200 * 1024 * 1024;
const PAGE_SIZE: u64 = 4096;
/// Une requête rend au plus 1000 lignes ; `storage_list`, 1000 clés.
pub const MAX_ROWS: usize = 1000;
/// Et au plus 4 Mio de valeurs (le reste est coupé, `truncated`).
pub const MAX_RESULT: usize = 4 * 1024 * 1024;
/// Au plus 100 instructions par `db_batch`.
pub const MAX_BATCH: usize = 100;
/// Une requête s'arrête au bout d'une seconde.
const QUERY_TIME: Duration = Duration::from_secs(1);
/// Copies quotidiennes gardées.
pub const SNAPSHOTS_KEPT: usize = 7;
/// La copie de l'état d'avant la dernière restauration.
pub const BEFORE_RESTORE: &str = "before-restore";

/// Les outils que les apps appellent par `hubio://api/<nom>`.
pub const KV_TOOLS: &[&str] = &[
    "storage_get",
    "storage_set",
    "storage_delete",
    "storage_list",
    "storage_usage",
];
pub const DB_TOOLS: &[&str] = &["db_query", "db_exec", "db_batch"];

/// Vrai si `name` est un outil de données d'app (géré ici, pas par le
/// registre des outils).
pub fn is_storage_tool(name: &str) -> bool {
    KV_TOOLS.contains(&name) || DB_TOOLS.contains(&name)
}

/// Les PRAGMA qu'une app peut lancer (lecture de schéma, version de schéma
/// pour ses migrations, clés étrangères).
const PRAGMAS: &[&str] = &[
    "user_version",
    // FTS5 le lit à chaque écriture et recherche.
    "data_version",
    "table_info",
    "table_xinfo",
    "table_list",
    "index_list",
    "index_info",
    "foreign_keys",
    "foreign_key_list",
    "foreign_key_check",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Store {
    Kv,
    Db,
}

impl Store {
    fn file(self) -> &'static str {
        match self {
            Store::Kv => "kv.db",
            Store::Db => "app.db",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Store::Kv => "kv",
            Store::Db => "app",
        }
    }

    fn right(self) -> Capability {
        match self {
            Store::Kv => KV_RIGHT,
            Store::Db => DB_RIGHT,
        }
        .parse()
        .expect("valide")
    }
}

/// Les bases ouvertes, par app.
#[derive(Default)]
pub struct AppData {
    /// `<state>/appdata` ; `None` : tout en mémoire.
    dir: Option<PathBuf>,
    open: BTreeMap<(ComponentId, Store), Connection>,
}

impl std::fmt::Debug for AppData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppData")
            .field("dir", &self.dir)
            .field("open", &self.open.len())
            .finish()
    }
}

/// Le jour courant (jours depuis 1970, UTC).
fn today() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0)
}

/// `AAAA-MM-JJ` d'un jour compté depuis 1970 (algorithme de H. Hinnant).
pub fn day_to_date(day: u64) -> String {
    let z = day as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

impl AppData {
    pub(crate) fn set_dir(&mut self, dir: PathBuf) {
        self.open.clear();
        self.dir = Some(dir);
    }

    fn app_dir(&self, app: &ComponentId) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(app.as_str()))
    }

    /// La base `store` de l'app, ouverte au besoin (et préparée : schéma,
    /// limites, authorizer).
    fn conn(&mut self, app: &ComponentId, store: Store) -> anyhow::Result<&mut Connection> {
        let key = (app.clone(), store);
        if !self.open.contains_key(&key) {
            let conn = match self.app_dir(app) {
                Some(dir) => {
                    std::fs::create_dir_all(&dir)?;
                    Connection::open_with_flags(
                        dir.join(store.file()),
                        OpenFlags::SQLITE_OPEN_READ_WRITE
                            | OpenFlags::SQLITE_OPEN_CREATE
                            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                    )?
                }
                None => Connection::open_in_memory()?,
            };
            prepare(&conn, store)?;
            self.open.insert(key.clone(), conn);
        }
        Ok(self.open.get_mut(&key).expect("ouverte"))
    }

    /// Ferme les bases d'une app (avant d'effacer ou de restaurer).
    fn close(&mut self, app: &ComponentId) {
        self.open.retain(|(a, _), _| a != app);
    }

    /// Une copie du jour, avant la première écriture du jour.
    fn snapshot_if_due(&mut self, app: &ComponentId, store: Store) -> anyhow::Result<()> {
        let Some(dir) = self.app_dir(app) else {
            return Ok(());
        };
        let snaps = dir.join("snapshots");
        let day = today();
        let target = snaps.join(format!("{}-{day}.db", store.prefix()));
        if target.exists() || !dir.join(store.file()).exists() {
            return Ok(());
        }
        std::fs::create_dir_all(&snaps)?;
        let tmp = snaps.join(format!(".{}-{day}.tmp", store.prefix()));
        let _ = std::fs::remove_file(&tmp);
        self.conn(app, store)?
            .backup(rusqlite::MAIN_DB, &tmp, None)?;
        std::fs::rename(&tmp, &target)?;
        // Les plus vieilles s'en vont.
        let mut days = snapshot_days(&snaps, store);
        days.sort_unstable();
        while days.len() > SNAPSHOTS_KEPT {
            let old = days.remove(0);
            let _ = std::fs::remove_file(snaps.join(format!("{}-{old}.db", store.prefix())));
        }
        Ok(())
    }
}

fn snapshot_days(snaps: &Path, store: Store) -> Vec<u64> {
    let Ok(entries) = std::fs::read_dir(snaps) else {
        return Vec::new();
    };
    let prefix = format!("{}-", store.prefix());
    entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_prefix(&prefix)?
                .strip_suffix(".db")?
                .parse()
                .ok()
        })
        .collect()
}

/// Schéma, limites et garde-fous d'une base qui vient d'être ouverte.
fn prepare(conn: &Connection, store: Store) -> anyhow::Result<()> {
    conn.busy_timeout(Duration::from_millis(500))?;
    match store {
        Store::Kv => {
            conn.execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = NORMAL;
                 CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL) WITHOUT ROWID;",
            )?;
        }
        Store::Db => {
            conn.execute_batch(&format!(
                "PRAGMA page_size = {PAGE_SIZE};
                 PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = NORMAL;
                 PRAGMA foreign_keys = ON;
                 PRAGMA max_page_count = {};",
                DB_QUOTA / PAGE_SIZE
            ))?;
            conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, 1024 * 1024)?;
            conn.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, 100 * 1024)?;
            conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
            conn.set_limit(Limit::SQLITE_LIMIT_COLUMN, 200)?;
            // Le SQL vient de l'app : pas d'écriture du schéma ni des tables
            // internes (FTS5, statistiques), pas de fonctions « non sûres »
            // dans le schéma.
            conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
            conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
            conn.authorizer(Some(authorize))?;
        }
    }
    Ok(())
}

/// Ce qu'une instruction écrite par une app peut faire.
fn authorize(ctx: AuthContext<'_>) -> Authorization {
    use Authorization::{Allow, Deny};
    match ctx.action {
        AuthAction::Attach { .. } | AuthAction::Detach { .. } => Deny,
        // Les tables temporaires échapperaient au quota (`max_page_count`
        // ne borne que `main`) ; ANALYZE écrit des tables de statistiques.
        AuthAction::CreateTempTable { .. }
        | AuthAction::CreateTempIndex { .. }
        | AuthAction::CreateTempTrigger { .. }
        | AuthAction::CreateTempView { .. }
        | AuthAction::DropTempTable { .. }
        | AuthAction::DropTempIndex { .. }
        | AuthAction::DropTempTrigger { .. }
        | AuthAction::DropTempView { .. }
        | AuthAction::Analyze { .. } => Deny,
        // Les transactions sont celles de `db_batch`, jamais celles de l'app :
        // une transaction laissée ouverte bloquerait la base.
        AuthAction::Transaction { .. } | AuthAction::Savepoint { .. } => Deny,
        AuthAction::Pragma { pragma_name, .. } => {
            if PRAGMAS.contains(&pragma_name.to_ascii_lowercase().as_str()) {
                Allow
            } else {
                Deny
            }
        }
        AuthAction::CreateVtable { module_name, .. }
        | AuthAction::DropVtable { module_name, .. } => {
            if module_name.eq_ignore_ascii_case("fts5") {
                Allow
            } else {
                Deny
            }
        }
        AuthAction::Function { function_name } => {
            if function_name.eq_ignore_ascii_case("load_extension")
                || function_name.eq_ignore_ascii_case("fts3_tokenizer")
            {
                Deny
            } else {
                Allow
            }
        }
        AuthAction::Unknown { .. } => Deny,
        _ => Allow,
    }
}

/// Un paramètre JSON vers SQLite : objets et tableaux en texte JSON.
fn to_sql(v: &Value) -> SqlValue {
    match v {
        Value::Null => SqlValue::Null,
        Value::Bool(b) => SqlValue::Integer(i64::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) => SqlValue::Integer(i),
            None => SqlValue::Real(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => SqlValue::Text(s.clone()),
        other => SqlValue::Text(other.to_string()),
    }
}

/// Une colonne SQLite vers JSON ; un BLOB en hexadécimal.
fn to_json(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
        ValueRef::Blob(b) => json!({"$hex": hex::encode(b)}),
    }
}

fn params_of(args: &Value) -> anyhow::Result<Vec<SqlValue>> {
    match args.get("params") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(a)) => Ok(a.iter().map(to_sql).collect()),
        Some(_) => anyhow::bail!("params must be an array"),
    }
}

fn sql_of(args: &Value) -> anyhow::Result<&str> {
    args.get("sql")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| anyhow::anyhow!("sql (text) is required"))
}

fn key_of(args: &Value) -> anyhow::Result<&str> {
    let key = args
        .get("key")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("key (text) is required"))?;
    anyhow::ensure!(
        !key.is_empty() && key.len() <= MAX_KEY,
        "a key is 1 to {MAX_KEY} bytes"
    );
    Ok(key)
}

/// Arrête une requête qui dure (appelé par SQLite toutes les N étapes).
fn with_deadline<T>(
    conn: &Connection,
    run: impl FnOnce(&Connection) -> rusqlite::Result<T>,
) -> anyhow::Result<T> {
    let start = Instant::now();
    conn.progress_handler(10_000, Some(move || start.elapsed() > QUERY_TIME))?;
    let out = run(conn);
    conn.progress_handler(0, None::<fn() -> bool>)?;
    out.map_err(|e| match e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::OperationInterrupted => {
            anyhow::anyhow!("the query took more than {} s and was stopped", QUERY_TIME.as_secs())
        }
        rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::DiskFull => {
            anyhow::anyhow!("the app's database is full ({} MiB)", DB_QUOTA / (1024 * 1024))
        }
        rusqlite::Error::SqliteFailure(f, m) if f.code == rusqlite::ErrorCode::AuthorizationForStatementDenied => {
            anyhow::anyhow!(
                "not allowed in an app's database ({}): no ATTACH, no BEGIN/COMMIT (use db_batch), only a few PRAGMA, FTS5 as the only virtual table",
                m.unwrap_or_default()
            )
        }
        other => anyhow::anyhow!(other),
    })
}

/// Une instruction qui lit : colonnes et lignes (1000 lignes, 4 Mio au
/// plus).
fn query(conn: &Connection, sql: &str, params: &[SqlValue]) -> rusqlite::Result<Value> {
    let mut stmt = conn.prepare(sql)?;
    rows_of(&mut stmt, params)
}

fn rows_of(stmt: &mut rusqlite::Statement<'_>, params: &[SqlValue]) -> rusqlite::Result<Value> {
    let columns: Vec<String> = stmt.column_names().iter().map(|c| c.to_string()).collect();
    let n = columns.len();
    let mut rows = stmt.query(rusqlite::params_from_iter(params.iter()))?;
    let mut out = Vec::new();
    let mut truncated = false;
    let mut size = 0usize;
    'rows: while let Some(row) = rows.next()? {
        if out.len() == MAX_ROWS {
            truncated = true;
            break;
        }
        let mut line = Vec::with_capacity(n);
        for i in 0..n {
            let cell = row.get_ref(i)?;
            size += match cell {
                ValueRef::Text(t) | ValueRef::Blob(t) => t.len() * 2,
                _ => 8,
            };
            if size > MAX_RESULT {
                truncated = true;
                break 'rows;
            }
            line.push(to_json(cell));
        }
        out.push(Value::Array(line));
    }
    Ok(json!({"columns": columns, "rows": out, "truncated": truncated}))
}

/// Une instruction qui écrit : lignes touchées, dernier rowid ; avec
/// `RETURNING`, aussi les lignes rendues.
fn exec(conn: &Connection, sql: &str, params: &[SqlValue]) -> rusqlite::Result<Value> {
    let mut stmt = conn.prepare(sql)?;
    if stmt.column_count() > 0 {
        let readonly = stmt.readonly();
        let mut out = rows_of(&mut stmt, params)?;
        drop(stmt);
        if !readonly {
            out["changes"] = json!(conn.changes());
            out["last_insert_id"] = json!(conn.last_insert_rowid());
        }
        return Ok(out);
    }
    let changes = stmt.execute(rusqlite::params_from_iter(params.iter()))?;
    Ok(json!({"changes": changes, "last_insert_id": conn.last_insert_rowid()}))
}

fn kv_bytes(conn: &Connection) -> rusqlite::Result<(u64, u64)> {
    conn.query_row(
        "SELECT COALESCE(SUM(length(CAST(key AS BLOB)) + length(CAST(value AS BLOB))), 0), COUNT(*) FROM kv",
        [],
        |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)),
    )
}

/// La taille de la base : nos propres PRAGMA, hors authorizer.
fn db_bytes(conn: &Connection) -> rusqlite::Result<u64> {
    conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    let size = conn.query_row(
        "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
        [],
        |r| r.get::<_, i64>(0),
    );
    conn.authorizer(Some(authorize))?;
    Ok(size? as u64)
}

impl Core {
    /// Ouvre l'espace des données d'apps sous `<state>/appdata` (appelé par
    /// `open_state`).
    pub(crate) fn load_appdata(&mut self, state: &Path) {
        self.appdata.set_dir(state.join("appdata"));
    }

    /// Un outil de données (`storage_*`, `db_*`) appelé par une app. Les
    /// droits ont la même source que ceux des outils de fichiers
    /// ([`Core::app_granted`]).
    pub(crate) fn app_storage(
        &mut self,
        app: &ComponentId,
        name: &str,
        args: Value,
    ) -> anyhow::Result<Response> {
        let store = if KV_TOOLS.contains(&name) {
            Store::Kv
        } else {
            Store::Db
        };
        let right = store.right();
        if !self.app_granted(app).iter().any(|g| g.covers(&right)) {
            let declared = self
                .components
                .get(app)
                .is_some_and(|m| m.capabilities.iter().any(|c| c.covers(&right)));
            let error = if declared && self.is_user_app(app) {
                format!(
                    "{app}: right {right} not approved yet; approve the app's rights from the home screen"
                )
            } else {
                format!("{app} didn't declare {right} in its hubio.toml")
            };
            self.audit(
                app.as_str(),
                json!({"type": "app_storage", "tool": name, "ok": false, "error": error}),
            )?;
            anyhow::bail!(error);
        }
        if let Err(e) = self.app_rules_allow(std::slice::from_ref(&right)) {
            self.audit(
                app.as_str(),
                json!({"type": "app_storage", "tool": name, "ok": false, "error": e.to_string()}),
            )?;
            return Err(e);
        }
        let writes = matches!(
            name,
            "storage_set" | "storage_delete" | "db_exec" | "db_batch"
        );
        if writes && let Err(e) = self.appdata.snapshot_if_due(app, store) {
            eprintln!("hubiod: snapshot of {app}'s {} failed: {e:#}", store.file());
        }
        let result = match store {
            Store::Kv => self.kv_call(app, name, &args),
            Store::Db => self.db_call(app, name, &args),
        };
        match result {
            Ok(v) => Ok(Response::ok(v)),
            Err(e) => {
                let text = e.to_string();
                if text.contains("is full") || text.contains("quota") {
                    self.audit(
                        app.as_str(),
                        json!({"type": "app_storage", "tool": name, "ok": false, "error": text}),
                    )?;
                }
                Ok(Response::err(e))
            }
        }
    }

    fn kv_call(&mut self, app: &ComponentId, name: &str, args: &Value) -> anyhow::Result<Value> {
        let conn = self.appdata.conn(app, Store::Kv)?;
        match name {
            "storage_get" => {
                let key = key_of(args)?;
                let raw: Option<String> = conn
                    .query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0))
                    .map(Some)
                    .or_else(|e| match e {
                        rusqlite::Error::QueryReturnedNoRows => Ok(None),
                        e => Err(e),
                    })?;
                let value = match raw {
                    Some(text) => serde_json::from_str(&text)?,
                    None => Value::Null,
                };
                Ok(json!({"key": key, "value": value, "found": value != Value::Null}))
            }
            "storage_set" => {
                let key = key_of(args)?;
                let value = args
                    .get("value")
                    .ok_or_else(|| anyhow::anyhow!("value is required (null deletes the key)"))?;
                if value.is_null() {
                    conn.execute("DELETE FROM kv WHERE key = ?1", [key])?;
                    return Ok(json!({"key": key, "deleted": true}));
                }
                let text = value.to_string();
                anyhow::ensure!(
                    text.len() <= MAX_VALUE,
                    "a value is {MAX_VALUE} bytes at most once in JSON ({} here)",
                    text.len()
                );
                let tx = conn.transaction()?;
                tx.execute(
                    "INSERT INTO kv (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [key, text.as_str()],
                )?;
                let (bytes, _) = kv_bytes(&tx)?;
                anyhow::ensure!(
                    bytes <= KV_QUOTA,
                    "the app's key-value quota is full ({} MiB)",
                    KV_QUOTA / (1024 * 1024)
                );
                tx.commit()?;
                Ok(json!({"key": key, "saved": true}))
            }
            "storage_delete" => {
                let key = key_of(args)?;
                let n = conn.execute("DELETE FROM kv WHERE key = ?1", [key])?;
                Ok(json!({"key": key, "deleted": n > 0}))
            }
            "storage_list" => {
                let prefix = args.get("prefix").and_then(Value::as_str).unwrap_or("");
                let values = args.get("values").and_then(Value::as_bool).unwrap_or(false);
                // Les clés qui commencent par `prefix` : un intervalle, sans
                // LIKE (pas de jokers à échapper).
                let mut stmt = conn.prepare(
                    "SELECT key, value FROM kv WHERE key >= ?1 AND substr(key, 1, length(?1)) = ?1 ORDER BY key LIMIT ?2",
                )?;
                let mut rows = stmt.query(rusqlite::params![prefix, (MAX_ROWS + 1) as i64])?;
                let mut entries = Vec::new();
                let mut truncated = false;
                while let Some(row) = rows.next()? {
                    if entries.len() == MAX_ROWS {
                        truncated = true;
                        break;
                    }
                    let key: String = row.get(0)?;
                    if values {
                        let text: String = row.get(1)?;
                        let value: Value = serde_json::from_str(&text)?;
                        entries.push(json!({"key": key, "value": value}));
                    } else {
                        entries.push(json!(key));
                    }
                }
                Ok(if values {
                    json!({"entries": entries, "truncated": truncated})
                } else {
                    json!({"keys": entries, "truncated": truncated})
                })
            }
            "storage_usage" => {
                let (bytes, keys) = kv_bytes(conn)?;
                Ok(json!({"bytes": bytes, "keys": keys, "quota": KV_QUOTA}))
            }
            _ => anyhow::bail!("unknown storage tool {name}"),
        }
    }

    fn db_call(&mut self, app: &ComponentId, name: &str, args: &Value) -> anyhow::Result<Value> {
        let conn = self.appdata.conn(app, Store::Db)?;
        match name {
            "db_query" => {
                let sql = sql_of(args)?;
                let params = params_of(args)?;
                with_deadline(conn, |c| {
                    let stmt = c.prepare(sql)?;
                    if !stmt.readonly() {
                        return Err(rusqlite::Error::InvalidQuery);
                    }
                    drop(stmt);
                    query(c, sql, &params)
                })
                .map_err(|e| {
                    if e.to_string().contains("Query is not read-only") {
                        anyhow::anyhow!("db_query only reads; use db_exec to write")
                    } else {
                        e
                    }
                })
            }
            "db_exec" => {
                let sql = sql_of(args)?;
                let params = params_of(args)?;
                with_deadline(conn, |c| exec(c, sql, &params))
            }
            "db_batch" => {
                let list = args
                    .get("statements")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        anyhow::anyhow!("statements (an array of {{sql, params}}) is required")
                    })?;
                anyhow::ensure!(
                    !list.is_empty() && list.len() <= MAX_BATCH,
                    "1 to {MAX_BATCH} statements per batch"
                );
                let mut parsed = Vec::with_capacity(list.len());
                for s in list {
                    parsed.push((sql_of(s)?.to_owned(), params_of(s)?));
                }
                // La transaction est la nôtre : l'authorizer refuse celles de
                // l'app, on le retire le temps de BEGIN et de COMMIT.
                conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
                let begun = conn.execute_batch("BEGIN IMMEDIATE");
                conn.authorizer(Some(authorize))?;
                begun?;
                let ran = with_deadline(conn, |c| {
                    let mut results = Vec::with_capacity(parsed.len());
                    for (sql, params) in &parsed {
                        results.push(exec(c, sql, params)?);
                    }
                    Ok(results)
                });
                conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
                // Une interruption a déjà tout annulé : on ne défait que ce
                // qui reste ouvert, et c'est l'erreur de l'instruction qui
                // compte.
                let end = match &ran {
                    Ok(_) => conn.execute_batch("COMMIT"),
                    Err(_) if !conn.is_autocommit() => conn.execute_batch("ROLLBACK"),
                    Err(_) => Ok(()),
                };
                if end.is_err() && !conn.is_autocommit() {
                    let _ = conn.execute_batch("ROLLBACK");
                }
                conn.authorizer(Some(authorize))?;
                let results = ran?;
                end?;
                Ok(json!({"results": results}))
            }
            _ => anyhow::bail!("unknown database tool {name}"),
        }
    }

    /// `app_data` : l'espace utilisé par une app et ses copies quotidiennes.
    pub(crate) fn app_data(&mut self, app: &ComponentId) -> anyhow::Result<Value> {
        anyhow::ensure!(self.components.contains_key(app), "unknown component {app}");
        let mut out = json!({"app": app});
        for store in [Store::Kv, Store::Db] {
            let exists = match self.appdata.app_dir(app) {
                Some(dir) => dir.join(store.file()).exists(),
                None => self.appdata.open.contains_key(&(app.clone(), store)),
            };
            let view = if exists {
                let conn = self.appdata.conn(app, store)?;
                match store {
                    Store::Kv => {
                        let (bytes, keys) = kv_bytes(conn)?;
                        json!({"bytes": bytes, "keys": keys, "quota": KV_QUOTA})
                    }
                    Store::Db => json!({"bytes": db_bytes(conn)?, "quota": DB_QUOTA}),
                }
            } else {
                json!({"bytes": 0, "quota": match store { Store::Kv => KV_QUOTA, Store::Db => DB_QUOTA }})
            };
            out[match store {
                Store::Kv => "kv",
                Store::Db => "db",
            }] = view;
        }
        let mut days: Vec<u64> = Vec::new();
        if let Some(dir) = self.appdata.app_dir(app) {
            for store in [Store::Kv, Store::Db] {
                days.extend(snapshot_days(&dir.join("snapshots"), store));
            }
        }
        days.sort_unstable();
        days.dedup();
        days.reverse();
        out["snapshots"] = json!(
            days.iter()
                .map(|d| json!({"id": d.to_string(), "date": day_to_date(*d)}))
                .collect::<Vec<_>>()
        );
        out["before_restore"] = json!(self.appdata.app_dir(app).is_some_and(|d| {
            [Store::Kv, Store::Db].iter().any(|s| {
                d.join("snapshots")
                    .join(format!("{}-{BEFORE_RESTORE}.db", s.prefix()))
                    .exists()
            })
        }));
        Ok(out)
    }

    /// `app_data_clear` : efface les données d'une app (copies comprises).
    pub(crate) fn app_data_clear(
        &mut self,
        peer: &Peer,
        app: &ComponentId,
    ) -> anyhow::Result<Value> {
        anyhow::ensure!(self.components.contains_key(app), "unknown component {app}");
        self.appdata.close(app);
        if let Some(dir) = self.appdata.app_dir(app)
            && dir.exists()
        {
            std::fs::remove_dir_all(&dir)?;
        }
        self.audit(
            Self::actor(peer),
            json!({"type": "app_data_cleared", "app": app}),
        )?;
        self.app_data(app)
    }

    /// `app_data_restore` : remet les bases d'une app telles qu'au début
    /// d'un jour gardé (`snapshot` : l'id d'une copie quotidienne), ou
    /// telles qu'avant la dernière restauration (`before-restore`). L'état
    /// présent est toujours gardé avant (`before-restore`).
    pub(crate) fn app_data_restore(
        &mut self,
        peer: &Peer,
        app: &ComponentId,
        snapshot: &str,
    ) -> anyhow::Result<Value> {
        anyhow::ensure!(self.components.contains_key(app), "unknown component {app}");
        let dir = self
            .appdata
            .app_dir(app)
            .ok_or_else(|| anyhow::anyhow!("no saved copies without hubiod --state"))?;
        let snaps = dir.join("snapshots");
        let label = if snapshot == BEFORE_RESTORE {
            BEFORE_RESTORE.to_owned()
        } else {
            let day: u64 = snapshot
                .parse()
                .map_err(|_| anyhow::anyhow!("unknown snapshot {snapshot}"))?;
            day.to_string()
        };
        let sources: Vec<(Store, PathBuf)> = [Store::Kv, Store::Db]
            .into_iter()
            .map(|store| (store, snaps.join(format!("{}-{label}.db", store.prefix()))))
            .filter(|(_, src)| src.exists())
            .collect();
        anyhow::ensure!(!sources.is_empty(), "unknown snapshot {snapshot}");
        // L'état présent, gardé à part (dans un fichier temporaire d'abord :
        // on peut restaurer justement `before-restore`).
        let mut kept = Vec::new();
        for (store, _) in &sources {
            if !dir.join(store.file()).exists() {
                continue;
            }
            let tmp = snaps.join(format!(".{}-{BEFORE_RESTORE}.tmp", store.prefix()));
            let _ = std::fs::remove_file(&tmp);
            self.appdata
                .conn(app, *store)?
                .backup(rusqlite::MAIN_DB, &tmp, None)?;
            kept.push((*store, tmp));
        }
        // La copie passe par l'API de sauvegarde, que l'authorizer ne
        // regarde pas ; la connexion est refermée quoi qu'il arrive.
        let mut result = Ok(());
        for (store, src) in &sources {
            let r = self.appdata.conn(app, *store).and_then(|c| {
                c.restore(
                    rusqlite::MAIN_DB,
                    src,
                    None::<fn(rusqlite::backup::Progress)>,
                )
                .map_err(anyhow::Error::from)
            });
            if let Err(e) = r {
                result = Err(e);
                break;
            }
        }
        self.appdata.close(app);
        for (store, tmp) in kept {
            if result.is_ok() {
                std::fs::rename(
                    &tmp,
                    snaps.join(format!("{}-{BEFORE_RESTORE}.db", store.prefix())),
                )?;
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        }
        result?;
        let date = if snapshot == BEFORE_RESTORE {
            label
        } else {
            day_to_date(label.parse().unwrap_or(0))
        };
        self.audit(
            Self::actor(peer),
            json!({"type": "app_data_restored", "app": app, "date": date}),
        )?;
        self.app_data(app)
    }

    /// Les données d'une app supprimée s'en vont avec elle.
    pub(crate) fn forget_app_data(&mut self, app: &ComponentId) {
        self.appdata.close(app);
        if let Some(dir) = self.appdata.app_dir(app)
            && dir.exists()
            && let Err(e) = std::fs::remove_dir_all(&dir)
        {
            eprintln!("hubiod: {app}'s data not removed: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::policy::Policy;
    use hubio_protocol::protocol::Request;

    /// Un cœur avec deux apps : `org.example.counter` (clé-valeur et base)
    /// et `org.example.plain` (rien), état sur disque dans `state`.
    fn core_with_apps(state: &Path) -> (Core, tempfile::TempDir) {
        let comps = tempfile::tempdir().unwrap();
        for (id, caps) in [
            (
                "org.example.counter",
                r#""ui:window:open", "storage:kv:readwrite", "storage:db:readwrite""#,
            ),
            ("org.example.plain", r#""ui:window:open""#),
            (
                "org.example.water",
                r#""ui:window:open", "storage:kv:readwrite"]
[widget]
label = "Water today"
#"#,
            ),
        ] {
            let d = comps.path().join(id);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(
                d.join("hubio.toml"),
                format!("id = \"{id}\"\nname = \"T\"\nversion = \"0.1.0\"\nkind = \"app\"\nentry = \"index.html\"\ncapabilities = [{caps}]\n"),
            )
            .unwrap();
            std::fs::write(d.join("index.html"), "<p>").unwrap();
        }
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(comps.path()).unwrap();
        core.open_state(state, crate::journal::DEFAULT_RETENTION)
            .unwrap();
        (core, comps)
    }

    fn call(core: &mut Core, method: &str, params: Value) -> Response {
        let req: Request =
            serde_json::from_value(json!({"method": method, "params": params})).unwrap();
        core.handle_as(&Peer::User, req)
    }

    fn tool(core: &mut Core, app: &str, name: &str, args: Value) -> Response {
        call(
            core,
            "app_tool",
            json!({"app": app, "name": name, "arguments": args}),
        )
    }

    fn ok(r: Response) -> Value {
        assert!(r.ok, "{:?}", r.error);
        r.result.unwrap()
    }

    const APP: &str = "org.example.counter";

    /// W3 : les actions d'un widget jouées par le cœur, au nom de l'app et
    /// avec ses droits, sans l'app ; la carte montre aussitôt `then`.
    #[test]
    fn widget_actions_run_without_the_app() {
        let state = tempfile::tempdir().unwrap();
        let (mut core, _c) = core_with_apps(state.path());
        let w = "org.example.water";
        let card = json!({"value": "3 glasses",
            "items": [{"label": "Morning", "item": "day/2026-12-16"}],
            "actions": [
              {"id": "drink", "label": "+1 glass", "icon": "plus", "do": "add", "key": "glasses",
               "then": {"caption": "Logged"}},
              {"id": "reset", "label": "Reset", "do": "set", "key": "glasses", "value": 0, "confirm": true},
              {"id": "log", "label": "Open log", "do": "open", "item": "log"}],
            "view": {"type": "stack", "children": [
              {"type": "text", "text": "3", "action": "drink"},
              {"type": "text", "text": "Log", "item": "log"}]}});
        ok(tool(&mut core, w, "widget_set", card.clone()));
        // Deux fois +1 : le compteur de l'app vaut 2, la carte dit « Logged ».
        for want in [1, 2] {
            let r = ok(call(
                &mut core,
                "widget_action",
                json!({"app": w, "action": "drink"}),
            ));
            assert_eq!(r["value"], json!(want));
        }
        let got = ok(tool(&mut core, w, "storage_get", json!({"key": "glasses"})));
        assert_eq!(got["value"], json!(2));
        // Une valeur qui n'est pas un nombre : add refusé, rien d'écrasé.
        ok(tool(
            &mut core,
            w,
            "storage_set",
            json!({"key": "glasses", "value": "two"}),
        ));
        assert!(
            !call(
                &mut core,
                "widget_action",
                json!({"app": w, "action": "drink"})
            )
            .ok
        );
        ok(tool(
            &mut core,
            w,
            "storage_set",
            json!({"key": "glasses", "value": 2}),
        ));
        let id: ComponentId = w.parse().unwrap();
        assert_eq!(
            core.app_previews.0[&id].card.caption.as_deref(),
            Some("Logged")
        );
        // Ouvrir : rien n'est écrit, l'interface ouvre l'app sur le repère.
        let r = ok(call(
            &mut core,
            "widget_action",
            json!({"app": w, "action": "log"}),
        ));
        assert_eq!(r, json!({"open": true, "item": "log"}));
        // Une action inconnue, ou une app sans le droit : refusé.
        assert!(
            !call(
                &mut core,
                "widget_action",
                json!({"app": w, "action": "nope"})
            )
            .ok
        );
        // Une brique qui nomme une action absente : refusé.
        let mut bad = card.clone();
        bad["view"]["children"][0]["action"] = json!("missing");
        let r = tool(&mut core, w, "widget_set", bad);
        assert!(!r.ok && r.error.unwrap().contains("missing"));
        // Une action sur tout le widget : refusée (son verbe ne se lirait pas).
        let mut bad = card.clone();
        bad["view"]["action"] = json!("drink");
        assert!(!tool(&mut core, w, "widget_set", bad).ok);
        // Une action incomplète : refusée.
        for (a, want) in [
            (
                json!({"id": "x", "label": "X", "do": "set", "key": "k"}),
                "value",
            ),
            (json!({"id": "x", "label": "X", "do": "add"}), "key"),
            (
                json!({"id": "x", "label": "X", "do": "open", "key": "k"}),
                "only item",
            ),
            (json!({"id": "x y", "label": "X", "do": "open"}), "id"),
            (
                json!({"id": "x", "label": "X", "do": "add", "key": "k", "then": {"expires_ms": 1}}),
                "then",
            ),
        ] {
            let r = tool(
                &mut core,
                w,
                "widget_set",
                json!({"value": "1", "actions": [a]}),
            );
            let e = r.error.unwrap_or_default();
            assert!(!r.ok && e.contains(want), "{want}: {e}");
        }
    }

    #[test]
    fn key_value_round_trip_and_persistence() {
        let state = tempfile::tempdir().unwrap();
        {
            let (mut core, _c) = core_with_apps(state.path());
            ok(tool(
                &mut core,
                APP,
                "storage_set",
                json!({"key": "prefs/theme", "value": {"dark": true}}),
            ));
            ok(tool(
                &mut core,
                APP,
                "storage_set",
                json!({"key": "prefs/width", "value": 320}),
            ));
            ok(tool(
                &mut core,
                APP,
                "storage_set",
                json!({"key": "last", "value": "a.md"}),
            ));
            let got = ok(tool(
                &mut core,
                APP,
                "storage_get",
                json!({"key": "prefs/theme"}),
            ));
            assert_eq!(got["value"], json!({"dark": true}));
            let list = ok(tool(
                &mut core,
                APP,
                "storage_list",
                json!({"prefix": "prefs/"}),
            ));
            assert_eq!(list["keys"], json!(["prefs/theme", "prefs/width"]));
            ok(tool(
                &mut core,
                APP,
                "storage_delete",
                json!({"key": "prefs/width"}),
            ));
            // null efface aussi.
            ok(tool(
                &mut core,
                APP,
                "storage_set",
                json!({"key": "last", "value": null}),
            ));
        }
        // Après un redémarrage du cœur.
        let (mut core, _c) = core_with_apps(state.path());
        let list = ok(tool(
            &mut core,
            APP,
            "storage_list",
            json!({"values": true}),
        ));
        assert_eq!(
            list["entries"],
            json!([{"key": "prefs/theme", "value": {"dark": true}}])
        );
        let missing = ok(tool(&mut core, APP, "storage_get", json!({"key": "nope"})));
        assert_eq!(missing["found"], false);
        assert!(
            state
                .path()
                .join("appdata")
                .join(APP)
                .join("kv.db")
                .is_file()
        );
    }

    #[test]
    fn an_app_without_the_right_gets_nothing_and_apps_are_isolated() {
        let state = tempfile::tempdir().unwrap();
        let (mut core, _c) = core_with_apps(state.path());
        let r = tool(
            &mut core,
            "org.example.plain",
            "storage_set",
            json!({"key": "k", "value": 1}),
        );
        assert!(!r.ok && r.error.unwrap().contains("storage:kv:readwrite"));
        let r = tool(
            &mut core,
            "org.example.plain",
            "db_query",
            json!({"sql": "SELECT 1"}),
        );
        assert!(!r.ok);
        ok(tool(
            &mut core,
            APP,
            "storage_set",
            json!({"key": "k", "value": 1}),
        ));
        assert!(!state.path().join("appdata/org.example.plain").exists());
    }

    #[test]
    fn limits_on_keys_and_values() {
        let state = tempfile::tempdir().unwrap();
        let (mut core, _c) = core_with_apps(state.path());
        assert!(
            !tool(
                &mut core,
                APP,
                "storage_set",
                json!({"key": "", "value": 1})
            )
            .ok
        );
        let long = "x".repeat(MAX_KEY + 1);
        assert!(
            !tool(
                &mut core,
                APP,
                "storage_set",
                json!({"key": long, "value": 1})
            )
            .ok
        );
        let big = "y".repeat(MAX_VALUE);
        assert!(
            !tool(
                &mut core,
                APP,
                "storage_set",
                json!({"key": "big", "value": big})
            )
            .ok
        );
    }

    #[test]
    fn database_queries_batches_and_rights() {
        let state = tempfile::tempdir().unwrap();
        let (mut core, _c) = core_with_apps(state.path());
        ok(tool(
            &mut core,
            APP,
            "db_exec",
            json!({"sql": "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL, done INTEGER)"}),
        ));
        let r = ok(tool(
            &mut core,
            APP,
            "db_exec",
            json!({"sql": "INSERT INTO items (name, done) VALUES (?1, ?2)", "params": ["milk", false]}),
        ));
        assert_eq!(r["changes"], 1);
        assert_eq!(r["last_insert_id"], 1);
        // Une erreur dans un lot annule tout le lot.
        let r = tool(
            &mut core,
            APP,
            "db_batch",
            json!({"statements": [
                {"sql": "INSERT INTO items (name) VALUES ('bread')"},
                {"sql": "INSERT INTO items (name) VALUES (NULL)"}
            ]}),
        );
        assert!(!r.ok);
        ok(tool(
            &mut core,
            APP,
            "db_batch",
            json!({"statements": [
                {"sql": "INSERT INTO items (name) VALUES (?1)", "params": ["eggs"]},
                {"sql": "UPDATE items SET done = 1 WHERE name = 'milk'"}
            ]}),
        ));
        let q = ok(tool(
            &mut core,
            APP,
            "db_query",
            json!({"sql": "SELECT name, done FROM items ORDER BY id"}),
        ));
        assert_eq!(q["columns"], json!(["name", "done"]));
        assert_eq!(q["rows"], json!([["milk", 1], ["eggs", null]]));
        // db_query ne fait que lire ; une instruction à la fois.
        assert!(
            !tool(
                &mut core,
                APP,
                "db_query",
                json!({"sql": "DELETE FROM items"})
            )
            .ok
        );
        assert!(
            !tool(
                &mut core,
                APP,
                "db_exec",
                json!({"sql": "DELETE FROM items; DROP TABLE items"})
            )
            .ok
        );
        assert!(
            !tool(
                &mut core,
                APP,
                "db_exec",
                json!({"sql": "ATTACH DATABASE 'x.db' AS x"})
            )
            .ok
        );
        // La base de l'app ne voit pas le clé-valeur.
        assert!(
            !tool(
                &mut core,
                APP,
                "db_query",
                json!({"sql": "SELECT * FROM kv"})
            )
            .ok
        );
        // Les migrations du SDK : user_version dans un lot.
        ok(tool(
            &mut core,
            APP,
            "db_batch",
            json!({"statements": [
                {"sql": "CREATE INDEX items_name ON items (name)"},
                {"sql": "PRAGMA user_version = 1"}
            ]}),
        ));
        let v = ok(tool(
            &mut core,
            APP,
            "db_query",
            json!({"sql": "PRAGMA user_version"}),
        ));
        assert_eq!(v["rows"], json!([[1]]));
        let usage = ok(call(&mut core, "app_data", json!({"app": APP})));
        assert!(usage["db"]["bytes"].as_u64().unwrap() > 0);
    }

    #[test]
    fn snapshots_restore_and_clear() {
        let state = tempfile::tempdir().unwrap();
        let (mut core, _c) = core_with_apps(state.path());
        ok(tool(
            &mut core,
            APP,
            "storage_set",
            json!({"key": "n", "value": 1}),
        ));
        // Une copie d'un jour passé, faite à la main.
        let snaps = state.path().join("appdata").join(APP).join("snapshots");
        std::fs::create_dir_all(&snaps).unwrap();
        let yesterday = today() - 1;
        core.appdata
            .conn(&APP.parse().unwrap(), Store::Kv)
            .unwrap()
            .backup(
                rusqlite::MAIN_DB,
                snaps.join(format!("kv-{yesterday}.db")),
                None,
            )
            .unwrap();
        // L'écriture du jour fait la copie du jour avant d'écrire.
        ok(tool(
            &mut core,
            APP,
            "storage_set",
            json!({"key": "n", "value": 2}),
        ));
        assert!(snaps.join(format!("kv-{}.db", today())).is_file());
        let data = ok(call(&mut core, "app_data", json!({"app": APP})));
        assert_eq!(data["snapshots"].as_array().unwrap().len(), 2);
        ok(tool(
            &mut core,
            APP,
            "storage_set",
            json!({"key": "n", "value": 3}),
        ));
        ok(call(
            &mut core,
            "app_data_restore",
            json!({"app": APP, "snapshot": yesterday.to_string()}),
        ));
        let got = ok(tool(&mut core, APP, "storage_get", json!({"key": "n"})));
        assert_eq!(got["value"], 1);
        // L'état d'avant (écrit après la copie du jour) n'est pas perdu.
        let data = ok(call(&mut core, "app_data", json!({"app": APP})));
        assert_eq!(data["before_restore"], true);
        ok(call(
            &mut core,
            "app_data_restore",
            json!({"app": APP, "snapshot": BEFORE_RESTORE}),
        ));
        let got = ok(tool(&mut core, APP, "storage_get", json!({"key": "n"})));
        assert_eq!(got["value"], 3);
        // Et l'authorizer est toujours là après une restauration.
        assert!(!tool(&mut core, APP, "db_exec", json!({"sql": "BEGIN"})).ok);
        assert!(
            !call(
                &mut core,
                "app_data_restore",
                json!({"app": APP, "snapshot": "12"})
            )
            .ok
        );
        // Effacer : tout s'en va, l'app repart de zéro.
        ok(call(&mut core, "app_data_clear", json!({"app": APP})));
        assert!(!state.path().join("appdata").join(APP).exists());
        let got = ok(tool(&mut core, APP, "storage_get", json!({"key": "n"})));
        assert_eq!(got["found"], false);
    }

    #[test]
    fn dates() {
        assert_eq!(day_to_date(0), "1970-01-01");
        assert_eq!(day_to_date(20_434), "2025-12-12");
        assert_eq!(day_to_date(11_016), "2000-02-29");
    }

    #[test]
    fn authorizer_blocks_escapes() {
        let conn = Connection::open_in_memory().unwrap();
        prepare(&conn, Store::Db).unwrap();
        let run = |sql: &str| with_deadline(&conn, |c| exec(c, sql, &[]));
        assert!(run("CREATE TABLE t (a INTEGER)").is_ok());
        assert!(run("INSERT INTO t VALUES (1)").is_ok());
        assert!(run("PRAGMA user_version = 3").is_ok());
        assert!(run("CREATE VIRTUAL TABLE f USING fts5(body)").is_ok());
        assert!(run("INSERT INTO f (body) VALUES ('hello world')").is_ok());
        let hit = with_deadline(&conn, |c| {
            query(c, "SELECT body FROM f WHERE f MATCH 'hello'", &[])
        })
        .unwrap();
        assert_eq!(hit["rows"], json!([["hello world"]]));
        // RETURNING : l'écriture et ses lignes.
        let r = run("INSERT INTO t VALUES (7) RETURNING a").unwrap();
        assert_eq!(r["rows"], json!([[7]]));
        assert_eq!(r["changes"], 1);
        // Les réponses sont bornées en taille.
        let big = with_deadline(&conn, |c| {
            query(c, "WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM r LIMIT 50) SELECT zeroblob(500000) FROM r", &[])
        })
        .unwrap();
        assert_eq!(big["truncated"], true);
        assert!(big["rows"].as_array().unwrap().len() < 10);
        for bad in [
            "ATTACH DATABASE '/etc/passwd' AS x",
            "BEGIN",
            "COMMIT",
            "SAVEPOINT s",
            "PRAGMA writable_schema = 1",
            "PRAGMA max_page_count = 999999999",
            "PRAGMA journal_mode = DELETE",
            "SELECT load_extension('x')",
            "CREATE TEMP TABLE big (x)",
            "UPDATE f_data SET block = x'00'",
            "ANALYZE",
            "VACUUM INTO '/tmp/x.db'",
        ] {
            let e = run(bad).expect_err(bad).to_string();
            assert!(!e.is_empty(), "{bad}");
        }
        // Le temps est borné.
        let slow = "WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM r) SELECT count(*) FROM r";
        let e = with_deadline(&conn, |c| query(c, slow, &[])).unwrap_err();
        assert!(e.to_string().contains("stopped"), "{e}");
    }
}
