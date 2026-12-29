//! Adding a `.sheaf` file or a pack that nobody signed, because the user
//! chose it themselves (SPEC.md §9.3.1): a Bible they converted, for example.
//!
//! A pack must carry no signature at all: one signed by a key that isn't
//! trusted is refused here as at install, and never added as the user's own.
//! Its content goes through the same checks and rebuild as a signed pack's,
//! without an install record.
//!
//! Unlike a pack, such a file is a whole SQLite database, so its *schema* is
//! untrusted too. Nothing in it is executed: only the reference schema's
//! tables are read, each must be an ordinary table with ordinary columns
//! (no view, virtual table or generated column can stand in for one), and
//! the content goes through the same rebuild as a pack's. Everything else
//! in the file (views, triggers, indexes, unknown tables) is left behind.
//! The optional picture table (SPEC.md §15) is read, and checked the same
//! way, when the file has one.
//!
//! This says nothing about who made the file. Callers must ask the user and
//! must never present the result as verified.

use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags, OptionalExtension};

use crate::{Envelope, Error, InnerHeader, MAGIC, Result, TableHeader, check_payload, decompress, put_value, read_envelope, rebuild, sha256_hex, split_payload};

/// Larger files are refused.
pub const MAX_FILE: u64 = 1024 * 1024 * 1024;

/// One table to read: name, columns and row order, from the reference schema.
struct Plan {
    name: String,
    columns: Vec<String>,
    order: String,
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// The reference schema's tables, with those optional ones the file has
/// something by the name of (`optional`: their names).
fn reference_plan(optional: &[&str]) -> Result<Vec<Plan>> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(sheaf_core::SCHEMA_SQL)?;
    for (name, ddl) in sheaf_core::OPTIONAL_TABLES {
        if optional.contains(name) {
            conn.execute_batch(ddl)?;
        }
    }
    let mut st = conn.prepare("SELECT name, sql FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY rowid")?;
    let tables: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
    let mut out = Vec::new();
    for (name, sql) in tables {
        let mut st = conn.prepare("SELECT name, pk FROM pragma_table_info(?1) ORDER BY cid")?;
        let cols: Vec<(String, i64)> = st.query_map([&name], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
        let order = if sql.to_ascii_uppercase().contains("WITHOUT ROWID") {
            let mut pk: Vec<&(String, i64)> = cols.iter().filter(|c| c.1 > 0).collect();
            pk.sort_by_key(|c| c.1);
            pk.iter().map(|c| quote(&c.0)).collect::<Vec<_>>().join(", ")
        } else {
            "rowid".into()
        };
        out.push(Plan { name, columns: cols.into_iter().map(|c| c.0).collect(), order });
    }
    Ok(out)
}

/// Open the file and check that the tables to be read are what they claim.
fn open_checked(path: &Path) -> Result<(Connection, u64, Vec<Plan>)> {
    let md = std::fs::metadata(path)?;
    if !md.is_file() {
        return Err(Error::Unsafe(format!("{} is not a file", path.display())));
    }
    if md.len() > MAX_FILE {
        return Err(Error::Unsafe("the file is larger than 1 GiB".into()));
    }
    let mut magic = [0u8; 16];
    if std::fs::File::open(path)?.read_exact(&mut magic).is_err() || &magic != b"SQLite format 3\0" {
        return Err(Error::Unsafe("this is not a .sheaf file".into()));
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    sheaf_core::harden(&conn)?;
    let app: i32 = conn.pragma_query_value(None, "application_id", |r| r.get(0))?;
    if app != sheaf_core::APPLICATION_ID {
        return Err(Error::Unsafe("this is a database, but not a .sheaf file".into()));
    }
    let ver: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if ver != sheaf_core::SCHEMA_VERSION {
        return Err(Error::Unsafe(format!("schema version {ver} is not supported (expected {})", sheaf_core::SCHEMA_VERSION)));
    }
    // the optional tables are read when the file has something by their names
    let mut optional = Vec::new();
    for (name, _) in sheaf_core::OPTIONAL_TABLES {
        if conn.query_row("SELECT count(*) FROM sqlite_master WHERE name = ?1 COLLATE NOCASE", [name], |r| r.get::<_, i64>(0))? > 0 {
            optional.push(*name);
        }
    }
    let mut plan = reference_plan(&optional)?;
    for t in &plan {
        let found: Option<(String, Option<String>)> =
            conn.query_row("SELECT type, sql FROM sqlite_master WHERE name = ?1 COLLATE NOCASE", [&t.name], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let Some((kind, sql)) = found else {
            return Err(Error::Unsafe(format!("table {} is missing", t.name)));
        };
        let words: Vec<String> = sql.unwrap_or_default().split_whitespace().take(2).map(str::to_ascii_uppercase).collect();
        if kind != "table" || words != ["CREATE", "TABLE"] {
            return Err(Error::Unsafe(format!("{} is not an ordinary table", t.name)));
        }
        // hidden: 1 = virtual table column, 2 and 3 = generated
        let mut st = conn.prepare("SELECT name, hidden FROM pragma_table_xinfo(?1)")?;
        let cols: Vec<(String, i64)> = st.query_map([&t.name], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
        if let Some(c) = cols.iter().find(|c| c.1 != 0) {
            return Err(Error::Unsafe(format!("{}.{} is a computed column", t.name, c.0)));
        }
        let have: HashSet<&str> = cols.iter().map(|c| c.0.as_str()).collect();
        if let Some(c) = t.columns.iter().find(|c| !have.contains(c.as_str())) {
            return Err(Error::Unsafe(format!("column {}.{c} is missing", t.name)));
        }
    }
    // token-col layers add declared columns to sheaf_token
    let declared: Vec<String> = {
        let mut st = conn.prepare("SELECT col FROM sheaf_layer WHERE kind = 'token-col' ORDER BY lid")?;
        st.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?
    };
    if let Some(t) = plan.iter_mut().find(|t| t.name == "sheaf_token") {
        for c in declared {
            if !sheaf_core::valid_layer_column(&c) {
                return Err(Error::Unsafe(format!("bad layer column name {c:?}")));
            }
            if !t.columns.contains(&c) {
                t.columns.push(c);
            }
        }
    }
    Ok((conn, md.len(), plan))
}

/// Whether the file starts like a pack (`.sheafpack`) rather than a
/// `.sheaf` file.
pub fn is_pack(path: &Path) -> bool {
    let mut magic = [0u8; 8];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok() && &magic == MAGIC
}

/// A pack nobody signed, with its payload checked against its manifest.
fn open_pack(path: &Path) -> Result<Envelope> {
    let env = read_envelope(path)?;
    if !env.signatures.is_empty() {
        return Err(Error::Unsafe("this pack is signed, so it is installed as a pack, with its signatures checked; it isn't added as your own file".into()));
    }
    check_payload(&env)?;
    Ok(env)
}

/// The file's `sheaf_meta`, read with the same checks as [`install_unsigned`].
/// For showing the user what they chose; nothing about it is proven.
pub fn read_meta(path: &Path) -> Result<BTreeMap<String, String>> {
    if is_pack(path) {
        return crate::pack_meta(&open_pack(path)?);
    }
    let (conn, _, _) = open_checked(path)?;
    let mut st = conn.prepare("SELECT key, value FROM sheaf_meta LIMIT 1000")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Copy an unsigned `.sheaf` file, or a pack with no signature, to `out` by
/// rebuilding it from the reference schema, then validate the copy. `out`
/// must not exist, and no install record is written: the result is not
/// verified.
pub fn install_unsigned(path: &Path, out: &Path) -> Result<()> {
    if out.exists() {
        return Err(Error::Exists(out.into()));
    }
    if is_pack(path) {
        let env = open_pack(path)?;
        let plain = decompress(&env)?;
        let (header, body) = split_payload(&plain, &env.manifest)?;
        return rebuild_to(&header, body, out);
    }
    let (conn, file_len, plan) = open_checked(path)?;
    // A damaged or crafted file can make SQLite return the same pages again
    // and again. Real content is never much larger than its file.
    let mut budget = file_len.saturating_mul(8).saturating_add(1024 * 1024);
    let mut tables = Vec::new();
    let mut body = Vec::new();
    for t in &plan {
        let select = t.columns.iter().map(|c| quote(c)).collect::<Vec<_>>().join(", ");
        let mut st = conn.prepare(&format!("SELECT {select} FROM {} ORDER BY {}", quote(&t.name), t.order))?;
        let mut data: Vec<Vec<Value>> = vec![Vec::new(); t.columns.len()];
        let mut it = st.query([])?;
        while let Some(row) = it.next()? {
            for (i, col) in data.iter_mut().enumerate() {
                let v = row.get::<_, Value>(i)?;
                let size = match &v {
                    Value::Text(s) => s.len() as u64 + 1,
                    Value::Blob(b) => b.len() as u64 + 1,
                    _ => 1,
                };
                budget = budget.checked_sub(size).ok_or_else(|| Error::Unsafe("the file claims more content than it can hold".into()))?;
                col.push(v);
            }
        }
        let rows = data.first().map_or(0, |c| c.len()) as u64;
        for col in &data {
            let mut prev = 0i64;
            for v in col {
                put_value(&mut body, v, &mut prev);
            }
        }
        tables.push(TableHeader { name: t.name.clone(), columns: t.columns.clone(), rows });
    }
    drop(conn);
    let header = InnerHeader {
        application_id: sheaf_core::APPLICATION_ID,
        user_version: sheaf_core::SCHEMA_VERSION,
        page_size: 8192,
        body_sha256: sha256_hex(&body),
        tables,
    };
    rebuild_to(&header, &body, out)
}

/// Rebuild under a temporary name, then give the file its name.
fn rebuild_to(header: &InnerHeader, body: &[u8], out: &Path) -> Result<()> {
    let mut tmp = out.as_os_str().to_owned();
    tmp.push(".partial");
    let tmp = std::path::PathBuf::from(tmp);
    if tmp.exists() {
        std::fs::remove_file(&tmp)?;
    }
    if let Err(e) = rebuild(header, body, &tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, out)?;
    Ok(())
}
