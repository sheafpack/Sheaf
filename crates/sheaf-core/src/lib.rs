//! Read and write Sheaf resources (`.sheaf` files).
//!
//! A Sheaf resource is a SQLite database following the schema in
//! `spec/schema/sheaf-0.3.sql`. This crate is one implementation of that
//! spec; any SQLite reader can read the format directly.

pub mod bible;
pub mod data_span;
pub mod media;
pub mod text;
pub mod tokens;

/// Re-export so tools using [`Resource::sql`] can name the error type.
pub use rusqlite::Error as RusqliteError;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, params, params_from_iter};
use sheaf_refs::VerseRef;

/// `PRAGMA application_id` of every Sheaf file: ASCII "SHEF".
pub const APPLICATION_ID: i32 = 0x5348_4546;
/// `PRAGMA user_version` for schema 0.3 (draft).
pub const SCHEMA_VERSION: i32 = 3;
/// Human-readable schema version stored in `sheaf_meta['sheaf.schema']`.
pub const SCHEMA_NAME: &str = "0.3-draft";
/// Normative DDL for this schema version.
pub const SCHEMA_SQL: &str = include_str!("../../../spec/schema/sheaf-0.3.sql");

/// The reference schema's optional tables (name, DDL): created only in
/// resources that use them, and by installers only when a pack has them
/// (SPEC.md §9.3). Pictures (§15) and marks in footnotes (§12.3).
pub const OPTIONAL_TABLES: &[(&str, &str)] = &[(media::MEDIA_TABLE, media::MEDIA_SQL), (data_span::DATA_SPAN_TABLE, data_span::DATA_SPAN_SQL)];

/// Metadata keys every resource must carry (SPEC.md §3).
pub const REQUIRED_META: &[&str] = &[
    "sheaf.schema",
    "resource.id",
    "resource.version",
    "resource.title",
    "resource.profile",
    "resource.language",
    "resource.versification",
    "license.spdx",
    "license.permitted_uses",
    "provenance.source",
    "provenance.converter",
];

/// Prefix of optional indexes built by apps (SPEC.md §8).
pub const INDEX_PREFIX: &str = "sheaf_idx_";
/// Name of the optional verse-level full-text index.
pub const FTS_TABLE: &str = "sheaf_fts";

/// A word to look for in its search form (SPEC.md §5.3), the start of one
/// (`lov*` finds love, loved, lovingkindness), or a word spelt nearly so
/// (`recieve~` finds receive; see [`SearchTerm::fuzzy_distance`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchTerm {
    pub word: String,
    pub prefix: bool,
    pub fuzzy: bool,
}

impl SearchTerm {
    /// `word`, `word*` for a prefix or `word~` for a near spelling. None if
    /// nothing is left once normalised.
    pub fn parse(s: &str) -> Option<SearchTerm> {
        let (w, prefix, fuzzy) = if let Some(w) = s.strip_suffix('*') {
            (w, true, false)
        } else if let Some(w) = s.strip_suffix('~') {
            (w, false, true)
        } else {
            (s, false, false)
        };
        let word = text::search_norm(w);
        (!word.is_empty()).then_some(SearchTerm { word, prefix, fuzzy })
    }

    /// The whole word only (a `*` is just a character to normalise away).
    pub fn exact(s: &str) -> Option<SearchTerm> {
        let word = text::search_norm(s);
        (!word.is_empty()).then_some(SearchTerm { word, prefix: false, fuzzy: false })
    }

    /// How many letters a near spelling may differ by (a letter added,
    /// dropped, changed, or two side by side swapped): none for words of
    /// up to three letters, one up to six, two beyond.
    pub fn fuzzy_distance(word: &str) -> usize {
        match word.chars().count() {
            0..=3 => 0,
            4..=6 => 1,
            _ => 2,
        }
    }

    /// Does a word in search form match?
    pub fn matches(&self, norm: &str) -> bool {
        if self.prefix {
            norm.starts_with(&self.word)
        } else if self.fuzzy {
            within_edits(&self.word, norm, SearchTerm::fuzzy_distance(&self.word))
        } else {
            norm == self.word
        }
    }
}

/// Are `a` and `b` at most `max` edits apart (insertions, deletions,
/// substitutions and swaps of neighbouring letters)?
fn within_edits(a: &str, b: &str, max: usize) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return false;
    }
    // optimal string alignment distance, three rows
    let mut before = vec![0usize; b.len() + 1];
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cur[j] = cur[j].min(before[j - 2] + 1);
            }
        }
        if cur.iter().min().copied().unwrap_or(0) > max {
            return false;
        }
        std::mem::swap(&mut before, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()] <= max
}

/// Words that must all stand within `within` words of one another
/// (`"God light"~10`: from the first of them to the last is at most 10
/// words on).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Near {
    pub terms: Vec<SearchTerm>,
    pub within: usize,
}

/// What [`Resource::search_verses`] looks for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerseQuery {
    /// Every one of these.
    pub all: Vec<SearchTerm>,
    /// At least one of these, if any are given.
    pub any: Vec<SearchTerm>,
    /// Each of these as consecutive words.
    pub phrases: Vec<Vec<SearchTerm>>,
    /// None of these.
    pub none: Vec<SearchTerm>,
    /// Each group of words close together.
    pub near: Vec<Near>,
}

impl VerseQuery {
    /// Is there a word to look for (not only words to leave out)?
    pub fn looks_for_something(&self) -> bool {
        !self.all.is_empty() || !self.any.is_empty() || self.phrases.iter().any(|p| !p.is_empty()) || self.near.iter().any(|n| !n.terms.is_empty())
    }

    /// Does a verse with these words (search forms, in order) match?
    pub fn matches(&self, words: &[String]) -> bool {
        let has = |t: &SearchTerm| words.iter().any(|w| t.matches(w));
        self.all.iter().all(has)
            && (self.any.is_empty() || self.any.iter().any(has))
            && !self.none.iter().any(has)
            && self.phrases.iter().filter(|p| !p.is_empty()).all(|p| words.windows(p.len()).any(|w| w.iter().zip(p).all(|(w, t)| t.matches(w))))
            && self.near.iter().filter(|n| !n.terms.is_empty()).all(|n| {
                (0..words.len()).filter(|&i| n.terms.iter().any(|t| t.matches(&words[i]))).any(|i| {
                    let window = &words[i..(i + n.within + 1).min(words.len())];
                    n.terms.iter().all(|t| window.iter().any(|w| t.matches(w)))
                })
            })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Ref(#[from] sheaf_refs::RefError),
    #[error("not a Sheaf file (application_id = {0:#x}, expected {APPLICATION_ID:#x})")]
    NotSheaf(i32),
    #[error("unsupported Sheaf schema version {0} (this reader supports {SCHEMA_VERSION})")]
    UnsupportedVersion(i32),
    #[error("required metadata key {0:?} is missing")]
    MissingMeta(String),
    #[error("{ref_} does not exist in scheme {scheme:?} in this resource")]
    VerseNotFound { scheme: String, ref_: String },
    #[error("no versification mapping from {from:?} to {to:?} for {ref_}")]
    NoMapping { from: String, to: String, ref_: String },
    #[error("output file already exists: {0}")]
    Exists(PathBuf),
    #[error("layer {0:?} is not declared")]
    UnknownLayer(String),
    #[error("layer {layer:?} is a {actual} layer, not {expected}")]
    WrongLayerKind { layer: String, expected: &'static str, actual: &'static str },
    #[error("stream {0:?} is not declared")]
    UnknownStream(String),
    #[error("token id {0:?} does not exist in this resource")]
    TidNotFound(String),
    #[error("token {pos} already has a value in layer {layer:?}")]
    DuplicateValue { layer: String, pos: i64 },
    #[error("layer {layer:?} declares an invalid column name {col:?} (must match l_[a-z0-9_]+)")]
    BadLayerColumn { layer: String, col: String },
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Declaration of an annotation layer.
#[derive(Debug, Clone)]
pub struct LayerDef<'a> {
    pub id: &'a str,
    pub kind: LayerKind,
    /// Users search by this layer's values; apps build an index when needed.
    pub search: bool,
    pub value_scheme: Option<&'a str>,
    pub description: &'a str,
    pub license: Option<&'a str>,
    pub attribution: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    /// Dense per-token values stored as a column of `sheaf_token`.
    TokenCol,
    /// Sparse per-token values, searchable.
    TokenAttr,
    /// Sparse per-token values, not searched.
    TokenData,
    /// Values over token ranges.
    SpanAttr,
}

impl LayerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            LayerKind::TokenCol => "token-col",
            LayerKind::TokenAttr => "token-attr",
            LayerKind::TokenData => "token-data",
            LayerKind::SpanAttr => "span-attr",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "token-col" => Some(LayerKind::TokenCol),
            "token-attr" => Some(LayerKind::TokenAttr),
            "token-data" => Some(LayerKind::TokenData),
            "span-attr" => Some(LayerKind::SpanAttr),
            _ => None,
        }
    }
}

/// A declared layer as read from `sheaf_layer`.
#[derive(Debug, Clone)]
pub struct LayerInfo {
    pub lid: i64,
    pub id: String,
    pub kind: LayerKind,
    /// Column in `sheaf_token` for `token-col` layers.
    pub col: Option<String>,
    pub search: bool,
    pub value_scheme: Option<String>,
    pub description: String,
}

/// Column name for a token-col layer: `l_` + id with non-alphanumerics as `_`.
pub fn column_name(layer_id: &str) -> String {
    let mut s = String::from("l_");
    s.extend(layer_id.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }));
    s
}

/// True if `c` is an acceptable `token-col` column name: `l_[a-z0-9_]+`,
/// at most 64 bytes. Column names are read from files and used in SQL, so
/// readers and installers accept nothing else (SPEC.md §6, §9.3).
pub fn valid_layer_column(c: &str) -> bool {
    c.len() > 2 && c.len() <= 64 && c.starts_with("l_") && c[2..].chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

/// Split a derived token id `<ref>!<prefix><n>` into (ref, prefix, n).
pub fn parse_tid(tid: &str) -> Option<(&str, &str, u32)> {
    let (r, rest) = tid.rsplit_once('!')?;
    let split = rest.find(|c: char| c.is_ascii_digit())?;
    let (prefix, n) = rest.split_at(split);
    Some((r, prefix, n.parse().ok()?))
}

/// Resolve an alignment value relative to the aligned token's own verse:
/// `!3` means `<own ref>!3` (SPEC.md §6.1).
pub fn resolve_tid(value: &str, own_ref: &str) -> String {
    if value.starts_with('!') { format!("{own_ref}{value}") } else { value.to_string() }
}

// ---------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------

struct PendingToken {
    pos: i64,
    stream: Option<String>,
    tid: Option<String>,
    text: String,
    after: String,
    cols: Vec<(String, String)>,
}

/// Builds a new Sheaf file. Data is written to `<path>.partial` inside one
/// transaction and renamed into place by [`Writer::finish`], so a failed
/// import never leaves a half-written resource behind.
pub struct Writer {
    conn: Connection,
    tmp: PathBuf,
    dest: PathBuf,
    next_pos: i64,
    layers: HashMap<String, (i64, LayerKind, Option<String>)>,
    streams: Vec<String>,
    pending: Option<PendingToken>,
}

impl Writer {
    pub fn create(path: impl AsRef<Path>) -> Result<Self> {
        let dest = path.as_ref().to_path_buf();
        if dest.exists() {
            return Err(Error::Exists(dest));
        }
        let mut tmp = dest.clone().into_os_string();
        tmp.push(".partial");
        let tmp = PathBuf::from(tmp);
        if tmp.exists() {
            std::fs::remove_file(&tmp)?;
        }
        let conn = Connection::open(&tmp)?;
        conn.execute_batch("PRAGMA page_size = 8192; PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF;")?;
        conn.execute_batch(SCHEMA_SQL)?;
        conn.execute_batch("BEGIN")?;
        let mut w = Writer { conn, tmp, dest, next_pos: 1, layers: HashMap::new(), streams: Vec::new(), pending: None };
        w.set_meta("sheaf.schema", SCHEMA_NAME)?;
        Ok(w)
    }

    pub fn set_meta(&mut self, key: &str, value: &str) -> Result<()> {
        self.conn
            .prepare_cached("INSERT OR REPLACE INTO sheaf_meta(key, value) VALUES (?1, ?2)")?
            .execute(params![key, value])?;
        Ok(())
    }

    pub fn add_scheme(&mut self, id: &str, kind: &str, title: &str) -> Result<()> {
        self.conn
            .prepare_cached("INSERT INTO sheaf_ref_scheme(id, kind, title) VALUES (?1, ?2, ?3)")?
            .execute(params![id, kind, title])?;
        Ok(())
    }

    /// Declare a token stream. `tid_prefix` is '' for `main`, and a short
    /// distinct prefix for others (e.g. 'q' for qere); SPEC.md §5.2.
    pub fn add_stream(&mut self, id: &str, tid_prefix: &str, description: &str) -> Result<()> {
        self.conn
            .prepare_cached("INSERT INTO sheaf_stream(id, tid_prefix, description) VALUES (?1, ?2, ?3)")?
            .execute(params![id, tid_prefix, description])?;
        self.streams.push(id.to_string());
        Ok(())
    }

    /// Declare a layer; returns its internal `lid`. A `token-col` layer
    /// becomes a column of `sheaf_token`.
    pub fn add_layer(&mut self, l: &LayerDef<'_>) -> Result<i64> {
        let col = (l.kind == LayerKind::TokenCol).then(|| column_name(l.id));
        if let Some(c) = &col {
            self.conn.execute_batch(&format!("ALTER TABLE sheaf_token ADD COLUMN {c} TEXT"))?;
        }
        self.conn
            .prepare_cached(
                "INSERT INTO sheaf_layer(id, kind, col, search, value_scheme, description, license, attribution)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?
            .execute(params![l.id, l.kind.as_str(), col, l.search as i64, l.value_scheme, l.description, l.license, l.attribution])?;
        let lid = self.conn.last_insert_rowid();
        self.layers.insert(l.id.to_string(), (lid, l.kind, col));
        Ok(lid)
    }

    fn layer(&self, id: &str) -> Result<(i64, LayerKind, Option<String>)> {
        self.layers.get(id).cloned().ok_or_else(|| Error::UnknownLayer(id.into()))
    }

    fn flush(&mut self) -> Result<()> {
        let Some(p) = self.pending.take() else { return Ok(()) };
        let mut cols = String::from("pos, stream, tid, text, after");
        let mut marks = String::from("?1, ?2, ?3, ?4, ?5");
        for (i, (c, _)) in p.cols.iter().enumerate() {
            cols.push_str(", ");
            cols.push_str(c);
            marks.push_str(&format!(", ?{}", i + 6));
        }
        let sql = format!("INSERT INTO sheaf_token({cols}) VALUES ({marks})");
        let mut values: Vec<rusqlite::types::Value> = vec![
            p.pos.into(),
            p.stream.map(Into::into).unwrap_or(rusqlite::types::Value::Null),
            p.tid.map(Into::into).unwrap_or(rusqlite::types::Value::Null),
            p.text.into(),
            p.after.into(),
        ];
        values.extend(p.cols.into_iter().map(|(_, v)| v.into()));
        self.conn.prepare_cached(&sql)?.execute(params_from_iter(values))?;
        Ok(())
    }

    /// Side tables reference the token row, so insert it first.
    fn flush_if_pending(&mut self, pos: i64) -> Result<()> {
        if self.pending.as_ref().is_some_and(|p| p.pos == pos) {
            self.flush()?;
        }
        Ok(())
    }

    /// Append a token; returns its `pos`. Its `tid` is derived from its
    /// verse and position (SPEC.md §5.2).
    pub fn push_token(&mut self, stream: &str, text: &str, after: &str) -> Result<i64> {
        self.push_token_inner(stream, None, text, after)
    }

    /// Append a token whose `tid` cannot be derived (non-verse resources).
    pub fn push_token_with_tid(&mut self, stream: &str, tid: &str, text: &str, after: &str) -> Result<i64> {
        self.push_token_inner(stream, Some(tid), text, after)
    }

    fn push_token_inner(&mut self, stream: &str, tid: Option<&str>, text: &str, after: &str) -> Result<i64> {
        if !self.streams.iter().any(|s| s == stream) {
            return Err(Error::UnknownStream(stream.into()));
        }
        self.flush()?;
        let pos = self.next_pos;
        self.pending = Some(PendingToken {
            pos,
            stream: (stream != "main").then(|| stream.to_string()),
            tid: tid.map(str::to_string),
            text: text.to_string(),
            after: after.to_string(),
            cols: Vec::new(),
        });
        self.next_pos += 1;
        Ok(pos)
    }

    pub fn set_after(&mut self, pos: i64, after: &str) -> Result<()> {
        if let Some(p) = self.pending.as_mut().filter(|p| p.pos == pos) {
            p.after = after.to_string();
            return Ok(());
        }
        self.conn.prepare_cached("UPDATE sheaf_token SET after = ?2 WHERE pos = ?1")?.execute(params![pos, after])?;
        Ok(())
    }

    /// Add a per-token value. For `token-col` layers the first value
    /// (`seq` 0) goes to the column and further values to
    /// `sheaf_token_attr`.
    pub fn add_token_value(&mut self, layer: &str, pos: i64, seq: i64, value: &str) -> Result<()> {
        let (lid, kind, col) = self.layer(layer)?;
        match kind {
            LayerKind::TokenCol if seq == 0 => {
                let col = col.expect("token-col layer has a column");
                if let Some(p) = self.pending.as_mut().filter(|p| p.pos == pos) {
                    if p.cols.iter().any(|(c, _)| *c == col) {
                        return Err(Error::DuplicateValue { layer: layer.into(), pos });
                    }
                    p.cols.push((col, value.to_string()));
                } else {
                    self.conn.prepare_cached(&format!("UPDATE sheaf_token SET {col} = ?2 WHERE pos = ?1"))?.execute(params![pos, value])?;
                }
            }
            LayerKind::TokenCol | LayerKind::TokenAttr => {
                self.flush_if_pending(pos)?;
                self.conn
                    .prepare_cached("INSERT INTO sheaf_token_attr(lid, pos, seq, value) VALUES (?1, ?2, ?3, ?4)")?
                    .execute(params![lid, pos, seq, value])?;
            }
            LayerKind::TokenData => {
                self.flush_if_pending(pos)?;
                self.conn
                    .prepare_cached("INSERT INTO sheaf_token_data(lid, pos, seq, value) VALUES (?1, ?2, ?3, ?4)")?
                    .execute(params![lid, pos, seq, value])?;
            }
            LayerKind::SpanAttr => {
                return Err(Error::WrongLayerKind { layer: layer.into(), expected: "a token layer", actual: "span-attr" });
            }
        }
        Ok(())
    }

    pub fn add_span_attr(&mut self, layer: &str, first: i64, last: i64, value: &str) -> Result<()> {
        self.flush()?;
        let (lid, kind, _) = self.layer(layer)?;
        if kind != LayerKind::SpanAttr {
            return Err(Error::WrongLayerKind { layer: layer.into(), expected: "span-attr", actual: kind.as_str() });
        }
        self.conn
            .prepare_cached("INSERT INTO sheaf_span_attr(lid, first_pos, last_pos, value) VALUES (?1, ?2, ?3, ?4)")?
            .execute(params![lid, first, last, value])?;
        Ok(())
    }

    /// Declare a verse that exists in the numbering but has no text in this
    /// resource (e.g. a verse the translation omits). SPEC.md §4.2.
    pub fn add_empty_verse(&mut self, scheme: &str, r: &VerseRef) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO sheaf_verse(scheme, ref, book, chapter, verse, first_pos, last_pos)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL)",
            )?
            .execute(params![scheme, r.osis(), r.book.osis, r.chapter, r.verse])?;
        Ok(())
    }

    pub fn add_verse(&mut self, scheme: &str, r: &VerseRef, first: i64, last: i64) -> Result<()> {
        self.flush()?;
        self.conn
            .prepare_cached(
                "INSERT INTO sheaf_verse(scheme, ref, book, chapter, verse, first_pos, last_pos)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![scheme, r.osis(), r.book.osis, r.chapter, r.verse, first, last])?;
        Ok(())
    }

    /// A unit that is not a Bible verse (a lexicon entry, SPEC.md §11):
    /// `key` is its ref, `order` its 1-based position in the source.
    pub fn add_unit(&mut self, scheme: &str, key: &str, order: u32, first: i64, last: i64) -> Result<()> {
        self.flush()?;
        self.conn
            .prepare_cached(
                "INSERT INTO sheaf_verse(scheme, ref, book, chapter, verse, first_pos, last_pos)
                 VALUES (?1, ?2, '', 0, ?3, ?4, ?5)",
            )?
            .execute(params![scheme, key, order, first, last])?;
        Ok(())
    }

    /// A Bible's front or back matter (SPEC.md §4.2): the unit
    /// `<PART>.0.0`, whose book is `part` (`FRT`, `INT`, `GLO`, …), never an
    /// OSIS book.
    pub fn add_part(&mut self, scheme: &str, part: &str, first: i64, last: i64) -> Result<()> {
        if !is_part_id(part) {
            return Err(Error::Invalid(format!("{part:?} can't name front or back matter: upper-case letters and digits, not a Bible book")));
        }
        self.flush()?;
        self.conn
            .prepare_cached(
                "INSERT INTO sheaf_verse(scheme, ref, book, chapter, verse, first_pos, last_pos)
                 VALUES (?1, ?2 || '.0.0', ?2, 0, 0, ?3, ?4)",
            )?
            .execute(params![scheme, part, first, last])?;
        Ok(())
    }

    /// A unit with no text.
    pub fn add_empty_unit(&mut self, scheme: &str, key: &str, order: u32) -> Result<()> {
        self.flush()?;
        self.conn
            .prepare_cached(
                "INSERT INTO sheaf_verse(scheme, ref, book, chapter, verse, first_pos, last_pos)
                 VALUES (?1, ?2, '', 0, ?3, NULL, NULL)",
            )?
            .execute(params![scheme, key, order])?;
        Ok(())
    }

    pub fn add_ref_map(&mut self, from_scheme: &str, from_ref: &str, to_scheme: &str, to_ref: &str, kind: &str) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT OR IGNORE INTO sheaf_ref_map(from_scheme, from_ref, to_scheme, to_ref, kind)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?
            .execute(params![from_scheme, from_ref, to_scheme, to_ref, kind])?;
        Ok(())
    }

    pub fn add_reading(&mut self, kind: &str, base: Option<(i64, i64)>, alt: Option<(i64, i64)>) -> Result<()> {
        self.flush()?;
        self.conn
            .prepare_cached("INSERT INTO sheaf_reading(kind, base_first, base_last, alt_first, alt_last) VALUES (?1, ?2, ?3, ?4, ?5)")?
            .execute(params![kind, base.map(|b| b.0), base.map(|b| b.1), alt.map(|a| a.0), alt.map(|a| a.1)])?;
        Ok(())
    }

    /// Check required metadata, create the convenience views, commit,
    /// compact and move the file into place. No optional indexes are built.
    pub fn finish(mut self) -> Result<PathBuf> {
        self.flush()?;
        for key in REQUIRED_META {
            let present: Option<String> = self
                .conn
                .query_row("SELECT value FROM sheaf_meta WHERE key = ?1", [key], |r| r.get(0))
                .optional()?;
            if present.is_none() {
                return Err(Error::MissingMeta((*key).to_string()));
            }
        }
        create_views(&self.conn)?;
        self.conn.execute_batch("COMMIT; VACUUM; PRAGMA journal_mode = DELETE;")?;
        drop(self.conn);
        std::fs::rename(&self.tmp, &self.dest)?;
        Ok(self.dest)
    }
}

/// Defensive settings for opening files that may come from untrusted
/// sources (SPEC.md §9.3): no writes to the schema or SQLite internals, no
/// functions with side effects from inside the schema, and cell checks.
pub fn harden(conn: &Connection) -> Result<()> {
    use rusqlite::config::DbConfig;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    conn.execute_batch("PRAGMA cell_size_check = ON;")?;
    Ok(())
}

/// (Re)create the convenience views `sheaf_token_value` and
/// `sheaf_token_tid` (SPEC.md §6). They depend on the token-col layers.
pub fn create_views(conn: &Connection) -> Result<()> {
    let mut parts = vec![
        "SELECT l.id AS layer, a.pos, a.seq, a.value FROM sheaf_token_attr a JOIN sheaf_layer l ON l.lid = a.lid".to_string(),
        "SELECT l.id AS layer, d.pos, d.seq, d.value FROM sheaf_token_data d JOIN sheaf_layer l ON l.lid = d.lid".to_string(),
    ];
    let mut st = conn.prepare("SELECT id, col FROM sheaf_layer WHERE kind = 'token-col' ORDER BY lid")?;
    let cols: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
    for (id, col) in cols {
        parts.push(format!("SELECT '{}' AS layer, pos, 0 AS seq, {col} AS value FROM sheaf_token WHERE {col} IS NOT NULL", id.replace('\'', "''")));
    }
    conn.execute_batch(&format!(
        "DROP VIEW IF EXISTS sheaf_token_value;
         CREATE VIEW sheaf_token_value AS {};
         DROP VIEW IF EXISTS sheaf_token_tid;
         CREATE VIEW sheaf_token_tid AS
           SELECT t.pos AS pos,
                  COALESCE(t.tid, v.ref || '!' || s.tid_prefix ||
                           row_number() OVER (PARTITION BY v.ref, COALESCE(t.stream, 'main') ORDER BY t.pos)) AS tid
             FROM sheaf_verse v
             JOIN sheaf_token t ON t.pos BETWEEN v.first_pos AND v.last_pos
             JOIN sheaf_stream s ON s.id = COALESCE(t.stream, 'main')
            WHERE v.scheme = (SELECT value FROM sheaf_meta WHERE key = 'resource.versification');",
        parts.join(" UNION ALL ")
    ))?;
    Ok(())
}

/// Can this name a Bible's front or back matter (`FRT`, `INT`, `GLO`)?
/// Upper-case ASCII letters and digits, starting with a letter, and not an
/// OSIS book id.
pub fn is_part_id(part: &str) -> bool {
    part.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && part.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && sheaf_refs::book_index(part).is_none()
}

// ---------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Token {
    pub pos: i64,
    pub tid: String,
    pub stream: String,
    pub text: String,
    pub after: String,
}

#[derive(Debug, Clone)]
pub struct Verse {
    pub scheme: String,
    pub ref_: String,
    /// Token range; both 0 for a verse with no text in this resource.
    pub first_pos: i64,
    pub last_pos: i64,
    /// All tokens in the verse range, every stream, in document order.
    pub tokens: Vec<Token>,
}

impl Verse {
    /// Running text of the `main` stream.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for t in self.tokens.iter().filter(|t| t.stream == "main") {
            s.push_str(&t.text);
            s.push_str(&t.after);
        }
        s.trim().to_string()
    }
}

#[derive(Debug, Clone)]
pub struct Hit {
    pub ref_: String,
    pub tid: String,
    pub stream: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Reading {
    pub kind: String,
    pub base: Vec<Token>,
    pub alt: Vec<Token>,
}

/// One target of a versification mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapped {
    pub scheme: String,
    pub ref_: String,
    /// 'full', 'partial', or 'identity' (implied by the scheme pair default).
    pub kind: String,
}

/// An open Sheaf resource. Opened read-only unless [`Resource::open_rw`].
pub struct Resource {
    conn: Connection,
}

impl Resource {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
    }

    /// Open for writing optional indexes (SPEC.md §8). Content is never
    /// changed through this API.
    pub fn open_rw(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)
    }

    fn open_flags(path: impl AsRef<Path>, flags: OpenFlags) -> Result<Self> {
        let conn = Connection::open_with_flags(path, flags)?;
        harden(&conn)?;
        let app: i32 = conn.pragma_query_value(None, "application_id", |r| r.get(0))?;
        if app != APPLICATION_ID {
            return Err(Error::NotSheaf(app));
        }
        let ver: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if ver != SCHEMA_VERSION {
            return Err(Error::UnsupportedVersion(ver));
        }
        let r = Resource { conn };
        for key in REQUIRED_META {
            if r.meta(key)?.is_none() {
                return Err(Error::MissingMeta((*key).to_string()));
            }
        }
        Ok(r)
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM sheaf_meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn all_meta(&self) -> Result<Vec<(String, String)>> {
        let mut st = self.conn.prepare("SELECT key, value FROM sheaf_meta ORDER BY key")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// The scheme the resource's verses are numbered in.
    pub fn versification(&self) -> Result<String> {
        self.meta("resource.versification")?.ok_or_else(|| Error::MissingMeta("resource.versification".into()))
    }

    /// The underlying SQLite connection, for tools that need bulk queries
    /// the typed API doesn't cover. The file is plain SQL by design.
    pub fn sql(&self) -> &Connection {
        &self.conn
    }

    pub fn verse_count(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT count(*) FROM sheaf_verse", [], |r| r.get(0))?)
    }

    /// All declared layers.
    pub fn layer_infos(&self) -> Result<Vec<LayerInfo>> {
        let mut st = self.conn.prepare(
            "SELECT lid, id, kind, col, search, value_scheme, COALESCE(description, '') FROM sheaf_layer ORDER BY id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, i64>(4)?, r.get(5)?, r.get(6)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (lid, id, kind, col, search, value_scheme, description) = row?;
            if let Some(kind) = LayerKind::parse(&kind) {
                // the column name is used in SQL: never trust it
                if let Some(c) = &col
                    && !valid_layer_column(c)
                {
                    return Err(Error::BadLayerColumn { layer: id, col: c.clone() });
                }
                out.push(LayerInfo { lid, id, kind, col, search: search != 0, value_scheme, description });
            }
        }
        Ok(out)
    }

    /// Look up a declared layer. Unknown layers are `None`.
    pub fn layer(&self, id: &str) -> Result<Option<LayerInfo>> {
        Ok(self.layer_infos()?.into_iter().find(|l| l.id == id))
    }

    /// (layer id, kind, description, number of values)
    pub fn layers(&self) -> Result<Vec<(String, String, String, i64)>> {
        let mut out = Vec::new();
        for l in self.layer_infos()? {
            let mut n: i64 = self.conn.query_row(
                "SELECT (SELECT count(*) FROM sheaf_token_attr WHERE lid = ?1)
                      + (SELECT count(*) FROM sheaf_token_data WHERE lid = ?1)
                      + (SELECT count(*) FROM sheaf_span_attr WHERE lid = ?1)",
                [l.lid],
                |r| r.get(0),
            )?;
            if let Some(c) = &l.col {
                n += self.conn.query_row(&format!("SELECT count({c}) FROM sheaf_token"), [], |r| r.get::<_, i64>(0))?;
            }
            out.push((l.id, l.kind.as_str().to_string(), l.description, n));
        }
        Ok(out)
    }

    /// (stream, token count)
    pub fn stream_counts(&self) -> Result<Vec<(String, i64)>> {
        let mut st = self.conn.prepare("SELECT COALESCE(stream, 'main'), count(*) FROM sheaf_token GROUP BY 1 ORDER BY 1")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Map a verse reference from one scheme to another. Never guesses.
    ///
    /// Rules (SPEC.md §4.3):
    /// 1. Explicit rows for the scheme pair, in either direction, are used.
    ///    A row ref may carry a part suffix (`Gen.32.1!a`); it matches the
    ///    whole-verse query and yields a `partial` result.
    /// 2. If the pair declares an identity default, the same ref is also a
    ///    result, unless a `full` row claims that ref on either side.
    /// 3. If nothing applies, [`Error::NoMapping`].
    pub fn map_ref(&self, from: &str, to: &str, ref_: &str) -> Result<Vec<Mapped>> {
        if from == to {
            return Ok(vec![Mapped { scheme: to.into(), ref_: ref_.into(), kind: "identity".into() }]);
        }
        let mut out: Vec<Mapped> = Vec::new();
        let mut push = |r: &str, kind: &str| {
            let (base, part) = match r.split_once('!') {
                Some((b, _)) => (b, true),
                None => (r, false),
            };
            let kind = if part { "partial" } else { kind };
            if let Some(m) = out.iter_mut().find(|m| m.ref_ == base) {
                if kind == "partial" {
                    m.kind = "partial".into();
                }
            } else {
                out.push(Mapped { scheme: to.into(), ref_: base.into(), kind: kind.into() });
            }
        };
        let mut st = self.conn.prepare_cached(
            "SELECT to_ref, kind, from_ref FROM sheaf_ref_map
              WHERE from_scheme = ?1 AND to_scheme = ?3
                AND (from_ref = ?2 OR substr(from_ref, 1, length(?2) + 1) = ?2 || '!')
             UNION ALL
             SELECT from_ref, kind, to_ref FROM sheaf_ref_map
              WHERE to_scheme = ?1 AND from_scheme = ?3
                AND (to_ref = ?2 OR substr(to_ref, 1, length(?2) + 1) = ?2 || '!')",
        )?;
        let rows: Vec<(String, String, String)> = st
            .query_map(params![from, ref_, to], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<std::result::Result<_, _>>()?;
        for (target, kind, matched) in &rows {
            // a query matched through a part suffix only covers part of the verse
            let kind = if matched.contains('!') { "partial" } else { kind.as_str() };
            push(target, kind);
        }
        let declared = self.meta(&format!("refmap.{from}.{to}.default"))?.as_deref() == Some("identity")
            || self.meta(&format!("refmap.{to}.{from}.default"))?.as_deref() == Some("identity");
        if declared {
            let claimed: i64 = self.conn.query_row(
                "SELECT count(*) FROM sheaf_ref_map
                  WHERE kind = 'full'
                    AND ((from_scheme = ?1 AND to_scheme = ?2) OR (from_scheme = ?2 AND to_scheme = ?1))
                    AND (from_ref = ?3 OR to_ref = ?3)",
                params![from, to, ref_],
                |r| r.get(0),
            )?;
            if claimed == 0 {
                push(ref_, "identity");
            }
        }
        if out.is_empty() {
            return Err(Error::NoMapping { from: from.into(), to: to.into(), ref_: ref_.into() });
        }
        Ok(out)
    }

    /// Fetch a verse by reference in the given scheme. If `scheme` differs
    /// from the resource's own versification the reference is mapped first;
    /// a mapping may yield several verses.
    pub fn verses(&self, scheme: &str, r: &VerseRef) -> Result<Vec<Verse>> {
        let own = self.versification()?;
        let targets = self.map_ref(scheme, &own, &r.osis())?;
        targets.iter().map(|m| self.verse_exact(&own, &m.ref_)).collect()
    }

    fn verse_range(&self, scheme: &str, ref_: &str) -> Result<Option<(Option<i64>, Option<i64>)>> {
        Ok(self
            .conn
            .prepare_cached("SELECT first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND ref = ?2")?
            .query_row(params![scheme, ref_], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    }

    /// Fetch a verse in the given scheme with no mapping.
    pub fn verse_exact(&self, scheme: &str, ref_: &str) -> Result<Verse> {
        let range = self.verse_range(scheme, ref_)?.ok_or_else(|| Error::VerseNotFound { scheme: scheme.into(), ref_: ref_.into() })?;
        let (first, last, tokens) = match range {
            (Some(f), Some(l)) => (f, l, self.tokens(f, l)?),
            _ => (0, 0, Vec::new()),
        };
        Ok(Verse { scheme: scheme.into(), ref_: ref_.into(), first_pos: first, last_pos: last, tokens })
    }

    /// A Bible's front and back matter, in text order: (part, unit), e.g.
    /// `("FRT", …)` for a preface, `("GLO", …)` for a glossary.
    pub fn parts(&self) -> Result<Vec<(String, Verse)>> {
        let own = self.versification()?;
        let ids: Vec<String> = {
            let mut st = self.conn.prepare("SELECT book FROM sheaf_verse WHERE scheme = ?1 AND chapter = 0 AND verse = 0 AND first_pos IS NOT NULL ORDER BY first_pos")?;
            st.query_map([&own], |r| r.get::<_, String>(0))?.collect::<std::result::Result<_, _>>()?
        };
        ids.into_iter().filter(|b| is_part_id(b)).map(|b| Ok((b.clone(), self.verse_exact(&own, &format!("{b}.0.0"))?))).collect()
    }

    /// A Bible book's title and introduction (SPEC.md §4.2): the unit
    /// `<Book>.0.0` of the resource's own scheme, if it has one.
    pub fn intro(&self, book: &str) -> Result<Option<Verse>> {
        let own = self.versification()?;
        let r = format!("{book}.0.0");
        match self.verse_range(&own, &r)? {
            Some((Some(_), Some(_))) => self.verse_exact(&own, &r).map(Some),
            _ => Ok(None),
        }
    }

    /// The verse (own versification) containing a token: (ref, first, last).
    pub fn verse_of(&self, pos: i64) -> Result<Option<(String, i64, i64)>> {
        Ok(self
            .conn
            .prepare_cached(
                // `+scheme` keeps the planner on the first_pos index; via the
                // primary key it would sort every verse of the scheme
                "SELECT ref, first_pos, last_pos FROM sheaf_verse
                  WHERE +scheme = (SELECT value FROM sheaf_meta WHERE key = 'resource.versification')
                    AND first_pos <= ?1 ORDER BY first_pos DESC LIMIT 1",
            )?
            .query_row([pos], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?
            .filter(|(_, _, last): &(String, i64, i64)| *last >= pos))
    }

    fn stream_prefixes(&self) -> Result<HashMap<String, String>> {
        let mut st = self.conn.prepare_cached("SELECT id, tid_prefix FROM sheaf_stream")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Tokens in a pos range, with derived tids.
    pub fn tokens(&self, first: i64, last: i64) -> Result<Vec<Token>> {
        let mut st = self.conn.prepare_cached(
            "SELECT pos, tid, COALESCE(stream, 'main'), text, after FROM sheaf_token WHERE pos BETWEEN ?1 AND ?2 ORDER BY pos",
        )?;
        let rows: Vec<(i64, Option<String>, String, String, String)> = st
            .query_map(params![first, last], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
            .collect::<std::result::Result<_, _>>()?;
        let prefixes = self.stream_prefixes()?;
        // derive tids verse by verse: ordinal of the token among tokens of
        // its stream from the start of its verse
        let mut out = Vec::with_capacity(rows.len());
        let mut verse: Option<(String, i64, i64)> = None;
        let mut counts: HashMap<String, u32> = HashMap::new();
        for (pos, tid, stream, text, after) in rows {
            let tid = match tid {
                Some(t) => t,
                None => {
                    if verse.as_ref().is_none_or(|(_, _, l)| pos > *l) {
                        verse = self.verse_of(pos)?;
                        counts.clear();
                        if let Some((_, vf, _)) = &verse {
                            // tokens of each stream between verse start and `first`
                            let mut st = self.conn.prepare_cached(
                                "SELECT COALESCE(stream, 'main'), count(*) FROM sheaf_token WHERE pos >= ?1 AND pos < ?2 GROUP BY 1",
                            )?;
                            for row in st.query_map(params![vf, pos], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))? {
                                let (s, n) = row?;
                                counts.insert(s, n);
                            }
                        }
                    }
                    match &verse {
                        Some((vref, _, _)) => {
                            let n = counts.entry(stream.clone()).or_insert(0);
                            *n += 1;
                            format!("{vref}!{}{n}", prefixes.get(&stream).map(String::as_str).unwrap_or(""))
                        }
                        None => String::new(),
                    }
                }
            };
            out.push(Token { pos, tid, stream, text, after });
        }
        Ok(out)
    }

    /// The derived (or explicit) tid of one token.
    pub fn tid_of(&self, pos: i64) -> Result<String> {
        Ok(self.tokens(pos, pos)?.pop().map(|t| t.tid).unwrap_or_default())
    }

    /// Find a token by tid (explicit or derived).
    pub fn pos_of_tid(&self, tid: &str) -> Result<i64> {
        if let Some(p) = self
            .conn
            .prepare_cached("SELECT pos FROM sheaf_token WHERE tid = ?1")?
            .query_row([tid], |r| r.get(0))
            .optional()?
        {
            return Ok(p);
        }
        let not_found = || Error::TidNotFound(tid.into());
        let (vref, prefix, n) = parse_tid(tid).ok_or_else(not_found)?;
        let own = self.versification()?;
        let (Some(f), Some(l)) = self.verse_range(&own, vref)?.ok_or_else(not_found)? else { return Err(not_found()) };
        let stream: String = self
            .conn
            .prepare_cached("SELECT id FROM sheaf_stream WHERE tid_prefix = ?1")?
            .query_row([prefix], |r| r.get(0))
            .optional()?
            .ok_or_else(not_found)?;
        self.conn
            .prepare_cached(
                "SELECT pos FROM sheaf_token WHERE pos BETWEEN ?1 AND ?2 AND COALESCE(stream, 'main') = ?3 ORDER BY pos LIMIT 1 OFFSET ?4",
            )?
            .query_row(params![f, l, stream, n.saturating_sub(1)], |r| r.get(0))
            .optional()?
            .ok_or_else(not_found)
    }

    /// Map of every token's tid to its pos (bulk; for tools).
    pub fn tid_map(&self) -> Result<HashMap<String, i64>> {
        let mut st = self.conn.prepare("SELECT tid, pos FROM sheaf_token_tid")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Values of a layer for one token, in `seq` order. For a span layer,
    /// the values of spans covering the token. An undeclared layer yields no
    /// values (readers ignore what they don't know).
    pub fn token_values(&self, layer: &str, pos: i64) -> Result<Vec<String>> {
        let Some(l) = self.layer(layer)? else { return Ok(vec![]) };
        let mut out: Vec<String> = Vec::new();
        let sql = match l.kind {
            LayerKind::TokenCol => {
                let col = l.col.as_deref().unwrap_or("NULL");
                let v: Option<String> = self.conn.query_row(&format!("SELECT {col} FROM sheaf_token WHERE pos = ?1"), [pos], |r| r.get(0)).optional()?.flatten();
                out.extend(v);
                "SELECT value FROM sheaf_token_attr WHERE lid = ?1 AND pos = ?2 ORDER BY seq"
            }
            LayerKind::TokenAttr => "SELECT value FROM sheaf_token_attr WHERE lid = ?1 AND pos = ?2 ORDER BY seq",
            LayerKind::TokenData => "SELECT value FROM sheaf_token_data WHERE lid = ?1 AND pos = ?2 ORDER BY seq",
            LayerKind::SpanAttr => "SELECT value FROM sheaf_span_attr WHERE lid = ?1 AND ?2 BETWEEN first_pos AND last_pos ORDER BY first_pos",
        };
        let mut st = self.conn.prepare_cached(sql)?;
        for v in st.query_map(params![l.lid, pos], |r| r.get(0))? {
            out.push(v?);
        }
        Ok(out)
    }

    /// Every value of a token layer, by pos (bulk; for tools).
    pub fn layer_values(&self, layer: &str) -> Result<HashMap<i64, Vec<String>>> {
        let l = self.layer(layer)?.ok_or_else(|| Error::UnknownLayer(layer.into()))?;
        let mut out: HashMap<i64, Vec<String>> = HashMap::new();
        if let Some(col) = &l.col {
            let mut st = self.conn.prepare(&format!("SELECT pos, {col} FROM sheaf_token WHERE {col} IS NOT NULL"))?;
            for row in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
                let (p, v) = row?;
                out.entry(p).or_default().push(v);
            }
        }
        let table = if l.kind == LayerKind::TokenData { "sheaf_token_data" } else { "sheaf_token_attr" };
        let mut st = self.conn.prepare(&format!("SELECT pos, value FROM {table} WHERE lid = ?1 ORDER BY pos, seq"))?;
        for row in st.query_map([l.lid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (p, v) = row?;
            out.entry(p).or_default().push(v);
        }
        Ok(out)
    }

    /// Alternative readings overlapping a token range.
    pub fn readings(&self, first: i64, last: i64) -> Result<Vec<Reading>> {
        let mut st = self.conn.prepare_cached(
            "SELECT kind, base_first, base_last, alt_first, alt_last FROM sheaf_reading
              WHERE (base_first BETWEEN ?1 AND ?2) OR (alt_first BETWEEN ?1 AND ?2) ORDER BY id",
        )?;
        type Row = (String, Option<i64>, Option<i64>, Option<i64>, Option<i64>);
        let rows: Vec<Row> = st
            .query_map(params![first, last], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
            .collect::<std::result::Result<_, _>>()?;
        rows.into_iter()
            .map(|(kind, bf, bl, af, al)| {
                let base = match (bf, bl) { (Some(f), Some(l)) => self.tokens(f, l)?, _ => vec![] };
                let alt = match (af, al) { (Some(f), Some(l)) => self.tokens(f, l)?, _ => vec![] };
                Ok(Reading { kind, base, alt })
            })
            .collect()
    }

    fn hits(&self, positions: &[i64]) -> Result<Vec<Hit>> {
        let mut out = Vec::with_capacity(positions.len());
        for &p in positions {
            if let Some(t) = self.tokens(p, p)?.pop() {
                let ref_ = t.tid.rsplit_once('!').map(|(r, _)| r.to_string()).unwrap_or_default();
                out.push(Hit { ref_, tid: t.tid, stream: t.stream, text: t.text });
            }
        }
        Ok(out)
    }

    /// All tokens carrying `value` in a token layer. Uses an index if the
    /// app built one ([`build_indexes`]); otherwise scans.
    pub fn find_token_attr(&self, layer: &str, value: &str) -> Result<Vec<Hit>> {
        let l = self.layer(layer)?.ok_or_else(|| Error::UnknownLayer(layer.into()))?;
        let mut positions: Vec<i64> = Vec::new();
        match l.kind {
            LayerKind::TokenCol | LayerKind::TokenAttr => {
                if let Some(col) = &l.col {
                    let mut st = self.conn.prepare(&format!("SELECT pos FROM sheaf_token WHERE {col} = ?1"))?;
                    for p in st.query_map([value], |r| r.get(0))? {
                        positions.push(p?);
                    }
                }
                let mut st = self.conn.prepare("SELECT pos FROM sheaf_token_attr WHERE lid = ?1 AND value = ?2")?;
                for p in st.query_map(params![l.lid, value], |r| r.get(0))? {
                    positions.push(p?);
                }
            }
            k => return Err(Error::WrongLayerKind { layer: layer.into(), expected: "token-col or token-attr", actual: k.as_str() }),
        }
        positions.sort_unstable();
        positions.dedup();
        self.hits(&positions)
    }

    /// Does a token hold a run of words (SPEC.md §12) rather than one word?
    pub fn tokens_are_runs(&self) -> Result<bool> {
        Ok(self.meta("text.tokens")?.as_deref() == Some("run"))
    }

    /// Verses containing all the given words (search form, SPEC.md §5.3).
    /// Uses the full-text index when present, otherwise scans.
    pub fn search_words(&self, words: &[&str]) -> Result<Vec<String>> {
        let all: Vec<SearchTerm> = words.iter().filter_map(|w| SearchTerm::exact(w)).collect();
        self.search_verses(&VerseQuery { all, ..Default::default() })
    }

    /// The full-text query narrowing a search: None without the index,
    /// Some(None) when a word that must be there is in no verse (a near
    /// spelling found nowhere). A near spelling stands for the indexed
    /// words it matches.
    fn fts_match(&self, q: &VerseQuery) -> Result<Option<Option<String>>> {
        let has_fts: bool = self.conn.query_row("SELECT count(*) FROM sqlite_master WHERE name = ?1", [FTS_TABLE], |r| r.get::<_, i64>(0))? > 0;
        if !has_fts {
            return Ok(None);
        }
        let quoted = |w: &str| format!("\"{}\"", w.replace('"', ""));
        let vocab: Vec<String> = if q.all.iter().chain(&q.any).chain(q.phrases.iter().flatten()).chain(q.near.iter().flat_map(|n| &n.terms)).any(|t| t.fuzzy) {
            self.conn.execute_batch(&format!("CREATE VIRTUAL TABLE IF NOT EXISTS temp.sheaf_fts_vocab USING fts5vocab(main, {FTS_TABLE}, 'row')"))?;
            let mut st = self.conn.prepare("SELECT term FROM temp.sheaf_fts_vocab")?;
            st.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?
        } else {
            vec![]
        };
        // None: the term is in no verse
        let fts = |t: &SearchTerm| -> Option<String> {
            if t.fuzzy {
                let found: Vec<String> = vocab.iter().filter(|v| t.matches(v)).map(|v| quoted(v)).collect();
                (!found.is_empty()).then(|| format!("({})", found.join(" OR ")))
            } else {
                Some(format!("{}{}", quoted(&t.word), if t.prefix { "*" } else { "" }))
            }
        };
        let mut parts: Vec<String> = Vec::new();
        for t in q.all.iter().chain(q.phrases.iter().flatten()).chain(q.near.iter().flat_map(|n| &n.terms)) {
            match fts(t) {
                Some(p) => parts.push(p),
                None => return Ok(Some(None)),
            }
        }
        if !q.any.is_empty() {
            let any: Vec<String> = q.any.iter().filter_map(fts).collect();
            if any.is_empty() {
                return Ok(Some(None));
            }
            parts.push(format!("({})", any.join(" OR ")));
        }
        Ok(Some(Some(parts.join(" AND "))))
    }

    /// Verses (or entries) matching a query: every `all` word, one of the
    /// `any` words if there are some, every phrase as consecutive words, and
    /// none of the `none` words, and each `near` group's words close
    /// together. A query with nothing to look for finds
    /// nothing. Uses the full-text index to narrow the candidates when
    /// present; each candidate is then checked on its words.
    pub fn search_verses(&self, q: &VerseQuery) -> Result<Vec<String>> {
        if !q.looks_for_something() {
            return Ok(vec![]);
        }
        let own = self.versification()?;
        let has_fts: bool = self.conn.query_row("SELECT count(*) FROM sqlite_master WHERE name = ?1", [FTS_TABLE], |r| r.get::<_, i64>(0))? > 0;
        let candidates: Vec<(String, i64, i64)> = match self.fts_match(q)? {
            Some(None) => return Ok(vec![]),
            Some(Some(m)) => {
                let mut st = self.conn.prepare(&format!(
                    "SELECT v.ref, v.first_pos, v.last_pos FROM {FTS_TABLE} f JOIN sheaf_verse v ON v.first_pos = f.rowid AND v.scheme = ?2 WHERE {FTS_TABLE} MATCH ?1 ORDER BY v.first_pos"
                ))?;
                st.query_map(params![m, own], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?
            }
            None => {
                let mut st = self.conn.prepare("SELECT ref, first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND first_pos IS NOT NULL ORDER BY first_pos")?;
                st.query_map([&own], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?
            }
        };
        let runs = self.tokens_are_runs()?;
        // whole words are exact in the index; entries of prose are long, so
        // reading them all again is left to queries the index can't settle
        if runs && has_fts && q.phrases.is_empty() && q.none.is_empty() && q.near.is_empty() {
            return Ok(candidates.into_iter().map(|c| c.0).collect());
        }
        // confirm on the tokens themselves (FTS detail=none has no positions)
        let mut out = Vec::new();
        let mut st = self.conn.prepare_cached("SELECT text FROM sheaf_token WHERE pos BETWEEN ?1 AND ?2 AND stream IS NULL ORDER BY pos")?;
        for (r, f, l) in candidates {
            let texts: Vec<String> = st.query_map(params![f, l], |row| row.get::<_, String>(0))?.collect::<std::result::Result<_, _>>()?;
            let norms: Vec<String> = if runs { texts.iter().flat_map(|t| text::run_words(t)).collect() } else { texts.iter().map(|t| text::search_norm(t)).filter(|t| !t.is_empty()).collect() };
            if q.matches(&norms) {
                out.push(r);
            }
        }
        Ok(out)
    }

    /// Structural checks beyond what SQLite constraints enforce. Returns a
    /// list of problems; empty means valid.
    pub fn validate(&self) -> Result<Vec<String>> {
        let mut problems = Vec::new();
        let integrity: String = self.conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if integrity != "ok" {
            problems.push(format!("integrity_check: {integrity}"));
        }
        let mut st = self.conn.prepare("PRAGMA foreign_key_check")?;
        let fk: Vec<String> = st
            .query_map([], |r| Ok(format!("foreign key violation in {} (rowid {:?})", r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        problems.extend(fk.into_iter().take(20));
        let checks: &[(&str, &str)] = &[
            ("verse with a token range outside the token table",
             "SELECT count(*) FROM sheaf_verse WHERE first_pos NOT IN (SELECT pos FROM sheaf_token) OR last_pos NOT IN (SELECT pos FROM sheaf_token)"),
            ("verse whose scheme is not declared",
             "SELECT count(*) FROM sheaf_verse WHERE scheme NOT IN (SELECT id FROM sheaf_ref_scheme)"),
            ("overlapping verses",
             "SELECT count(*) FROM (SELECT first_pos, lag(last_pos) OVER (PARTITION BY scheme ORDER BY first_pos) AS prev_last FROM sheaf_verse) WHERE first_pos <= prev_last"),
            // valid only when verses don't overlap (checked above): all tokens minus tokens covered by verses
            ("token (any stream) not inside any verse",
             "SELECT (SELECT count(*) FROM sheaf_token)
                   - (SELECT COALESCE(sum(last_pos - first_pos + 1), 0)
                        FROM sheaf_verse WHERE scheme = (SELECT value FROM sheaf_meta WHERE key = 'resource.versification'))"),
            ("value on an undeclared layer",
             "SELECT (SELECT count(*) FROM sheaf_token_attr WHERE lid NOT IN (SELECT lid FROM sheaf_layer))
                   + (SELECT count(*) FROM sheaf_token_data WHERE lid NOT IN (SELECT lid FROM sheaf_layer))
                   + (SELECT count(*) FROM sheaf_span_attr WHERE lid NOT IN (SELECT lid FROM sheaf_layer))"),
            ("value stored in a table that doesn't match its layer kind",
             "SELECT (SELECT count(*) FROM sheaf_token_attr a JOIN sheaf_layer l USING (lid) WHERE l.kind NOT IN ('token-attr', 'token-col'))
                   + (SELECT count(*) FROM sheaf_token_attr a JOIN sheaf_layer l USING (lid) WHERE l.kind = 'token-col' AND a.seq = 0)
                   + (SELECT count(*) FROM sheaf_token_data d JOIN sheaf_layer l USING (lid) WHERE l.kind <> 'token-data')
                   + (SELECT count(*) FROM sheaf_span_attr s JOIN sheaf_layer l USING (lid) WHERE l.kind <> 'span-attr')"),
            ("token-col layer without a column",
             "SELECT count(*) FROM sheaf_layer WHERE kind = 'token-col'
                AND (col IS NULL OR col NOT IN (SELECT name FROM pragma_table_info('sheaf_token')))"),
            ("token with undeclared stream",
             "SELECT count(*) FROM sheaf_token WHERE stream IS NOT NULL AND stream NOT IN (SELECT id FROM sheaf_stream)"),
            ("main-stream token stored with an explicit 'main' stream (must be NULL)",
             "SELECT count(*) FROM sheaf_token WHERE stream = 'main'"),
            ("streams sharing a tid prefix",
             "SELECT count(*) - count(DISTINCT tid_prefix) FROM sheaf_stream"),
        ];
        for (what, sql) in checks {
            let n: i64 = self.conn.query_row(sql, [], |r| r.get(0))?;
            if n > 0 {
                problems.push(format!("{n} × {what}"));
            }
        }
        problems.extend(self.media_problems()?);
        problems.extend(self.data_span_problems()?);
        Ok(problems)
    }
}

/// Which optional indexes to build (SPEC.md §8).
#[derive(Debug, Clone, Default)]
pub struct IndexPlan {
    /// Index every layer marked `search = 1`.
    pub search_layers: bool,
    /// Index these layers too (by id).
    pub layers: Vec<String>,
    /// Build the verse-level full-text index.
    pub fts: bool,
}

/// Build optional indexes in an installed resource. Idempotent. Returns
/// the names of the indexes that were created.
pub fn build_indexes(path: impl AsRef<Path>, plan: &IndexPlan) -> Result<Vec<String>> {
    let r = Resource::open_rw(path)?;
    let mut built = Vec::new();
    let layers = r.layer_infos()?;
    r.conn.execute_batch("BEGIN")?;
    for l in &layers {
        let wanted = (plan.search_layers && l.search) || plan.layers.contains(&l.id);
        if !wanted {
            continue;
        }
        if let Some(col) = &l.col {
            let name = format!("{INDEX_PREFIX}{col}");
            r.conn.execute_batch(&format!("CREATE INDEX IF NOT EXISTS {name} ON sheaf_token({col}) WHERE {col} IS NOT NULL"))?;
            built.push(name);
        }
    }
    if plan.fts {
        let exists: i64 = r.conn.query_row("SELECT count(*) FROM sqlite_master WHERE name = ?1", [FTS_TABLE], |x| x.get(0))?;
        if exists == 0 {
            r.conn.execute_batch(&format!(
                "CREATE VIRTUAL TABLE {FTS_TABLE} USING fts5(body, content='', detail=none, tokenize='unicode61 remove_diacritics 0')"
            ))?;
            let own = r.versification()?;
            let runs = r.tokens_are_runs()?;
            let verses: Vec<(i64, i64, i64)> = {
                // the FTS rowid is the verse's first_pos (unique per verse with text)
                let mut st = r.conn.prepare("SELECT first_pos, first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND first_pos IS NOT NULL")?;
                st.query_map([&own], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?.collect::<std::result::Result<_, _>>()?
            };
            let mut tok = r.conn.prepare("SELECT text FROM sheaf_token WHERE pos BETWEEN ?1 AND ?2 AND stream IS NULL ORDER BY pos")?;
            let mut ins = r.conn.prepare(&format!("INSERT INTO {FTS_TABLE}(rowid, body) VALUES (?1, ?2)"))?;
            for (rowid, f, l) in verses {
                let body: Vec<String> = tok.query_map(params![f, l], |x| x.get::<_, String>(0))?.map(|t| t.map(|t| if runs { text::run_words(&t).join(" ") } else { text::search_norm(&t) })).collect::<std::result::Result<_, _>>()?;
                ins.execute(params![rowid, body.join(" ")])?;
            }
            built.push(FTS_TABLE.to_string());
        }
    }
    r.conn.execute_batch("COMMIT")?;
    Ok(built)
}

/// Drop all optional indexes (e.g. before packing for distribution).
/// What [`with_new_id`] changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renamed {
    /// The file's `resource.id` before.
    pub old_id: String,
    /// Each alignment target renamed (old id, new id), with the number of
    /// `layer.*.target` keys and `tid@` layers that named it.
    pub targets: Vec<(String, String, usize)>,
}

/// Write a copy of `src` at `dst` with another `resource.id`, and with the
/// resources its alignment layers point at (SPEC.md §6.1: `tid@<id>` and
/// `layer.<id>.target`) renamed by `targets` (old id, new id). For a
/// publisher that gives the files it builds ids of its own (§3). `dst` must
/// not exist; on any error it is removed. Only those values change: the text,
/// its token ids and the resource's version stay as they were.
pub fn with_new_id(src: impl AsRef<Path>, dst: impl AsRef<Path>, id: &str, targets: &[(String, String)]) -> Result<Renamed> {
    let dst = dst.as_ref();
    if dst.exists() {
        return Err(Error::Exists(dst.to_path_buf()));
    }
    if id.is_empty() || id.chars().any(|c| c.is_whitespace() || c == '@') {
        return Err(Error::Invalid(format!("{id:?} is not a resource id")));
    }
    // read through the hardened reader first, so the copy is of a Sheaf file
    let old_id = Resource::open(src.as_ref())?.meta("resource.id")?.ok_or_else(|| Error::MissingMeta("resource.id".into()))?;
    std::fs::copy(src.as_ref(), dst)?;
    let done = (|| {
        let mut r = Resource::open_flags(dst, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        let tx = r.conn.transaction()?;
        tx.execute("UPDATE sheaf_meta SET value = ?1 WHERE key = 'resource.id'", [id])?;
        let mut renamed = Vec::new();
        for (old, new) in targets {
            if old == new || new.is_empty() || new.chars().any(|c| c.is_whitespace() || c == '@') {
                return Err(Error::Invalid(format!("can't rename alignment target {old:?} to {new:?}")));
            }
            let keys = tx.execute("UPDATE sheaf_meta SET value = ?2 WHERE key LIKE 'layer.%.target' AND value = ?1", [old, new])?;
            let layers = tx.execute("UPDATE sheaf_layer SET value_scheme = ?2 WHERE value_scheme = ?1", [format!("tid@{old}"), format!("tid@{new}")])?;
            if keys + layers > 0 {
                renamed.push((old.clone(), new.clone(), keys + layers));
            }
        }
        tx.commit()?;
        r.conn.execute_batch("VACUUM")?;
        Ok(Renamed { old_id, targets: renamed })
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    done
}

pub fn drop_indexes(path: impl AsRef<Path>) -> Result<Vec<String>> {
    let r = Resource::open_rw(path)?;
    let names: Vec<String> = {
        let mut st = r.conn.prepare("SELECT name FROM sqlite_master WHERE (type = 'index' AND name LIKE 'sheaf\\_idx\\_%' ESCAPE '\\') OR name = ?1")?;
        st.query_map([FTS_TABLE], |x| x.get(0))?.collect::<std::result::Result<_, _>>()?
    };
    for n in &names {
        if n == FTS_TABLE {
            r.conn.execute_batch(&format!("DROP TABLE {FTS_TABLE}"))?;
        } else {
            r.conn.execute_batch(&format!("DROP INDEX {n}"))?;
        }
    }
    r.conn.execute_batch("VACUUM")?;
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheaf_refs::parse_verse;

    fn sample(path: &Path) -> PathBuf {
        let mut w = Writer::create(path).unwrap();
        for (k, v) in [
            ("resource.id", "test.sample"),
            ("resource.version", "0.0.1"),
            ("resource.title", "Sample"),
            ("resource.profile", "bible"),
            ("resource.language", "en"),
            ("resource.versification", "bible.a"),
            ("license.spdx", "CC0-1.0"),
            ("license.permitted_uses", "display,redistribute,ai-ingest"),
            ("provenance.source", "unit test"),
            ("provenance.converter", "sheaf-core tests"),
            ("refmap.bible.a.bible.b.default", "identity"),
        ] {
            w.set_meta(k, v).unwrap();
        }
        w.add_scheme("bible.a", "bible", "A").unwrap();
        w.add_scheme("bible.b", "bible", "B").unwrap();
        w.add_stream("main", "", "running text").unwrap();
        w.add_stream("alt", "a", "other").unwrap();
        w.add_layer(&LayerDef { id: "strongs", kind: LayerKind::TokenCol, search: true, value_scheme: Some("strongs"), description: "", license: None, attribution: None }).unwrap();
        w.add_layer(&LayerDef { id: "note", kind: LayerKind::TokenData, search: false, value_scheme: None, description: "", license: None, attribution: None }).unwrap();
        // Gen.1.1 "In beginning" (+ alt "the") ; Gen.1.2 "God" ; a.Gen.1.3 == b.Gen.2.1
        let a = w.push_token("main", "In", " ").unwrap();
        let b = w.push_token("main", "beginning", " ").unwrap();
        w.add_token_value("strongs", b, 0, "H7225").unwrap();
        w.add_token_value("strongs", b, 1, "H9999").unwrap();
        w.add_token_value("note", b, 0, "a note").unwrap();
        let x = w.push_token("alt", "the", " ").unwrap();
        w.add_verse("bible.a", &parse_verse("Gen.1.1").unwrap(), a, x).unwrap();
        let c = w.push_token("main", "God", "").unwrap();
        w.add_token_value("strongs", c, 0, "H430").unwrap();
        w.add_verse("bible.a", &parse_verse("Gen.1.2").unwrap(), c, c).unwrap();
        let d = w.push_token("main", "Light", "").unwrap();
        w.add_verse("bible.a", &parse_verse("Gen.1.3").unwrap(), d, d).unwrap();
        w.add_ref_map("bible.a", "Gen.1.3", "bible.b", "Gen.2.1", "full").unwrap();
        // the first half of a.Gen.1.2 is the second half of b.Gen.1.1
        w.add_ref_map("bible.a", "Gen.1.2!a", "bible.b", "Gen.1.1!b", "partial").unwrap();
        w.finish().unwrap()
    }

    fn tmpdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sheaf-core-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_copy_takes_a_new_id_and_its_alignment_targets_follow() {
        let dir = tmpdir("newid");
        let src = dir.join("s.sheaf");
        sample(&src);
        {
            // as an aligned Bible names its target (SPEC §6.1)
            let c = Connection::open(&src).unwrap();
            c.execute("INSERT INTO sheaf_meta(key, value) VALUES ('layer.note.target', 'their.wlc'), ('layer.note.target_version', '4.20')", []).unwrap();
            c.execute("UPDATE sheaf_layer SET value_scheme = 'tid@their.wlc' WHERE id = 'note'", []).unwrap();
        }
        let dst = dir.join("t.sheaf");
        let targets = [("their.wlc".to_string(), "our.wlc".to_string()), ("not.there".to_string(), "our.other".to_string())];
        let done = with_new_id(&src, &dst, "our.sample", &targets).unwrap();
        assert_eq!(done, Renamed { old_id: "test.sample".into(), targets: vec![("their.wlc".into(), "our.wlc".into(), 2)] });
        let r = Resource::open(&dst).unwrap();
        assert_eq!(r.meta("resource.id").unwrap().as_deref(), Some("our.sample"));
        assert_eq!(r.meta("layer.note.target").unwrap().as_deref(), Some("our.wlc"));
        assert_eq!(r.meta("layer.note.target_version").unwrap().as_deref(), Some("4.20"), "the target's version stays");
        assert_eq!(r.meta("resource.version").unwrap().as_deref(), Some("0.0.1"));
        let schemes: Vec<Option<String>> = r.conn.prepare("SELECT value_scheme FROM sheaf_layer ORDER BY id").unwrap().query_map([], |x| x.get(0)).unwrap().map(|x| x.unwrap()).collect();
        assert_eq!(schemes, [Some("tid@our.wlc".to_string()), Some("strongs".to_string())]);
        assert!(r.validate().unwrap().is_empty());
        // the original is untouched
        assert_eq!(Resource::open(&src).unwrap().meta("resource.id").unwrap().as_deref(), Some("test.sample"));
        // an existing file is never overwritten
        assert!(matches!(with_new_id(&src, &dst, "x.y", &[]), Err(Error::Exists(_))));
        assert_eq!(Resource::open(&dst).unwrap().meta("resource.id").unwrap().as_deref(), Some("our.sample"));
        // a bad id leaves nothing behind
        let bad = dir.join("u.sheaf");
        assert!(matches!(with_new_id(&src, &bad, "two words", &[]), Err(Error::Invalid(_))));
        assert!(matches!(with_new_id(&src, &bad, "ok.id", &[("their.wlc".into(), "tid@x".into())]), Err(Error::Invalid(_))));
        assert!(!bad.exists());
    }

    #[test]
    fn hostile_layer_column_is_refused() {
        let dir = tmpdir("col");
        let path = dir.join("s.sheaf");
        sample(&path);
        {
            // as if the file had been edited by hand, not installed from a pack
            let c = Connection::open(&path).unwrap();
            c.execute("UPDATE sheaf_layer SET col = 'l_strongs FROM sheaf_meta --' WHERE id = 'strongs'", []).unwrap();
        }
        let r = Resource::open(&path).unwrap();
        assert!(matches!(r.layer_infos(), Err(Error::BadLayerColumn { .. })));
        assert!(matches!(r.token_values("strongs", 1), Err(Error::BadLayerColumn { .. })));
        assert!(valid_layer_column("l_align_wlc") && !valid_layer_column("l_") && !valid_layer_column("L_x") && !valid_layer_column("l_a b"));
    }

    #[test]
    fn roundtrip_and_mapping() {
        let dir = tmpdir("rt");
        let path = dir.join("s.sheaf");
        sample(&path);
        let r = Resource::open(&path).unwrap();
        assert_eq!(r.validate().unwrap(), Vec::<String>::new());
        let v = r.verses("bible.a", &parse_verse("Gen 1:1").unwrap()).unwrap();
        assert_eq!(v[0].text(), "In beginning");
        // derived tids, per stream
        let tids: Vec<_> = v[0].tokens.iter().map(|t| t.tid.as_str()).collect();
        assert_eq!(tids, vec!["Gen.1.1!1", "Gen.1.1!2", "Gen.1.1!a1"]);
        assert_eq!(r.pos_of_tid("Gen.1.1!a1").unwrap(), 3);
        assert_eq!(r.pos_of_tid("Gen.1.2!1").unwrap(), 4);
        assert!(matches!(r.pos_of_tid("Gen.1.2!2"), Err(Error::TidNotFound(_))));
        assert_eq!(r.tid_map().unwrap().get("Gen.1.1!2"), Some(&2));
        // column layer with an overflow value, and a data layer
        assert_eq!(r.token_values("strongs", 2).unwrap(), vec!["H7225", "H9999"]);
        assert_eq!(r.token_values("note", 2).unwrap(), vec!["a note"]);
        // identity through the declared default
        assert_eq!(r.verses("bible.b", &parse_verse("Gen 1:2").unwrap()).unwrap()[0].text(), "God");
        // b.Gen.1.1 = a.Gen.1.1 (identity) + first half of a.Gen.1.2 (partial)
        let m = r.map_ref("bible.b", "bible.a", "Gen.1.1").unwrap();
        assert_eq!(m.iter().map(|m| (m.ref_.as_str(), m.kind.as_str())).collect::<Vec<_>>(),
                   vec![("Gen.1.2", "partial"), ("Gen.1.1", "identity")]);
        assert_eq!(r.verses("bible.b", &parse_verse("Gen 2:1").unwrap()).unwrap()[0].ref_, "Gen.1.3");
        // b.Gen.1.3 must NOT silently map to a.Gen.1.3: a.Gen.1.3 is mapped elsewhere
        assert!(matches!(r.verses("bible.b", &parse_verse("Gen 1:3").unwrap()), Err(Error::NoMapping { .. })));
        // a missing verse is an error, never a neighbour
        assert!(matches!(r.verses("bible.a", &parse_verse("Gen 1:4").unwrap()), Err(Error::VerseNotFound { .. })));
        let hits = r.find_token_attr("strongs", "H430").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].ref_, "Gen.1.2");
        assert_eq!(r.find_token_attr("strongs", "H9999").unwrap()[0].tid, "Gen.1.1!2");
        // text search without and with the FTS index
        assert_eq!(r.search_words(&["god"]).unwrap(), vec!["Gen.1.2"]);
        let phrase = |p: &[&str]| VerseQuery { phrases: vec![p.iter().filter_map(|w| SearchTerm::parse(w)).collect()], ..Default::default() };
        assert_eq!(r.search_verses(&phrase(&["in", "beginning"])).unwrap(), vec!["Gen.1.1"], "without the index");
        assert!(r.search_verses(&phrase(&["beginning", "in"])).unwrap().is_empty());
        let near_spelling = VerseQuery { all: vec![SearchTerm::parse("begining~").unwrap()], ..Default::default() };
        assert_eq!(r.search_verses(&near_spelling).unwrap(), vec!["Gen.1.1"], "a near spelling without the index");
        drop(r);
        let built = build_indexes(&path, &IndexPlan { search_layers: true, layers: vec![], fts: true }).unwrap();
        assert_eq!(built, vec!["sheaf_idx_l_strongs".to_string(), FTS_TABLE.to_string()]);
        let r = Resource::open(&path).unwrap();
        assert_eq!(r.search_words(&["In", "beginning"]).unwrap(), vec!["Gen.1.1"]);
        let t = |w: &str| SearchTerm::parse(w).unwrap();
        let q = |all: &[&str], any: &[&str], phrases: &[&[&str]], none: &[&str]| VerseQuery {
            all: all.iter().map(|w| t(w)).collect(),
            any: any.iter().map(|w| t(w)).collect(),
            phrases: phrases.iter().map(|p| p.iter().map(|w| t(w)).collect()).collect(),
            none: none.iter().map(|w| t(w)).collect(),
            near: vec![],
        };
        assert_eq!(r.search_verses(&q(&[], &[], &[&["in", "beginning"]], &[])).unwrap(), vec!["Gen.1.1"]);
        assert!(r.search_verses(&q(&[], &[], &[&["beginning", "in"]], &[])).unwrap().is_empty(), "a phrase keeps its order");
        assert_eq!(r.search_verses(&q(&[], &["god", "beginning"], &[], &[])).unwrap(), vec!["Gen.1.1", "Gen.1.2"]);
        assert_eq!(r.search_verses(&q(&[], &["god", "beginning"], &[], &["in"])).unwrap(), vec!["Gen.1.2"]);
        assert_eq!(r.search_verses(&q(&["begin*"], &[], &[], &[])).unwrap(), vec!["Gen.1.1"], "a prefix");
        assert!(r.search_verses(&q(&[], &[], &[], &["god"])).unwrap().is_empty(), "only words to leave out finds nothing");
        assert_eq!(r.search_verses(&q(&["begining~"], &[], &[], &[])).unwrap(), vec!["Gen.1.1"], "a near spelling, through the index's words");
        assert_eq!(r.search_verses(&q(&[], &["gods~", "nowhereword~"], &[], &[])).unwrap(), vec!["Gen.1.2"]);
        assert!(r.search_verses(&q(&["nowhereword~"], &[], &[], &[])).unwrap().is_empty());
        let near = |w: &[&str], within| VerseQuery { near: vec![Near { terms: w.iter().map(|w| t(w)).collect(), within }], ..Default::default() };
        assert_eq!(r.search_verses(&near(&["beginning", "in"], 1)).unwrap(), vec!["Gen.1.1"], "near words in either order");
        assert!(r.search_verses(&near(&["in", "god"], 5)).unwrap().is_empty(), "near words in one verse");
        assert_eq!(r.find_token_attr("strongs", "H430").unwrap().len(), 1);
        assert!(r.validate().unwrap().is_empty());
        drop(r);
        assert_eq!(drop_indexes(&path).unwrap().len(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn near_spellings_and_near_words() {
        let t = |w: &str| SearchTerm::parse(w).unwrap();
        assert!(t("recieve~").matches("receive"), "two letters swapped");
        assert!(t("beleive~").matches("believe") && t("jerusalem~").matches("jerusalam"));
        assert!(t("faith~").matches("faith") && t("faith~").matches("faiths") && !t("faith~").matches("fate"));
        assert!(t("god~").matches("god") && !t("god~").matches("good"), "short words must be spelt right");
        assert!(!t("love~").matches("lovingkindness"));
        assert_eq!(SearchTerm::parse("love~").map(|t| (t.word, t.prefix, t.fuzzy)), Some(("love".into(), false, true)));
        assert!(SearchTerm::parse("~").is_none());
        let words: Vec<String> = "god said let there be light and there was light".split(' ').map(String::from).collect();
        let near = |w: &[&str], within| VerseQuery { near: vec![Near { terms: w.iter().map(|w| t(w)).collect(), within }], ..Default::default() };
        assert!(near(&["god", "light"], 5).matches(&words), "god … light: five words on");
        assert!(!near(&["god", "light"], 4).matches(&words));
        assert!(near(&["light", "was"], 1).matches(&words), "either order");
        assert!(!near(&["god", "darkness"], 20).matches(&words));
        assert!(near(&["god", "light"], 5).looks_for_something() && !near(&[], 5).looks_for_something());
    }

    #[test]
    fn refuses_existing_output_and_missing_meta() {
        let dir = tmpdir("meta");
        let path = dir.join("m.sheaf");
        let w = Writer::create(&path).unwrap();
        assert!(matches!(w.finish(), Err(Error::MissingMeta(_))));
        assert!(!path.exists());
        std::fs::write(&path, b"x").unwrap();
        assert!(matches!(Writer::create(&path), Err(Error::Exists(_))));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tid_helpers() {
        assert_eq!(parse_tid("Gen.1.1!3"), Some(("Gen.1.1", "", 3)));
        assert_eq!(parse_tid("Gen.24.33!q1"), Some(("Gen.24.33", "q", 1)));
        assert_eq!(resolve_tid("!3", "Gen.1.1"), "Gen.1.1!3");
        assert_eq!(resolve_tid("Mal.3.19!2", "Mal.4.1"), "Mal.3.19!2");
        assert_eq!(column_name("morph.oshb"), "l_morph_oshb");
    }
}
