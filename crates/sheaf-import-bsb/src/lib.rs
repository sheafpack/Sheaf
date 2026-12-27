//! Import the Berean Standard Bible (BSB) from its official translation
//! tables (<https://bereanbible.com/bsb_tables.tsv>), aligned word-for-word
//! to Sheaf Hebrew and Greek resources.
//!
//! The BSB text and tables were dedicated to the public domain (CC0) on
//! 2023-04-30. Attribution is appreciated, not required.
//!
//! Each table row is one Hebrew/Greek word with the English chunk that
//! translates it, in English order. The importer:
//! - writes the English as tokens (`main` stream, KJV verse numbering, which
//!   the BSB follows);
//! - aligns each original-language row to a token in the given WLC and GNT
//!   Sheaf files, by sequence alignment of normalised word forms, and stores
//!   the target token IDs in `align.wlc` / `align.gnt`;
//!
//! The **Majority Standard Bible** (MSB) comes from the same publisher in the
//! same layout: its Old Testament is the BSB's, word for word, and
//! `msb_nt_tables.tsv` holds its New Testament ([`Source::msb_nt`]).
//!
//! The importer also
//! - keeps Strong's numbers, supplied words ([brackets]), paragraph
//!   classes, headings, cross-references and footnotes;
//! - keeps every other column (D44): each word's transliteration and parsing
//!   (`bsb.translit`, `bsb.parsing`; the long forms as the codes' meanings in
//!   meta `layer.bsb.parsing.value.<code>`), the BSB's edition marks
//!   (`bsb.editions`) and the MSB's word numbers on the word's first English
//!   word; the Hebrew/Greek where no target word was found (`bsb.original`);
//!   and words with no English word of their own (`bsb.other_words`). The
//!   header must match exactly, so a new column fails the import.

use std::collections::HashMap;
use std::path::Path;

use sheaf_core::text::{greek_norm, hebrew_norm, strip_html};
use sheaf_core::{LayerDef, LayerKind, Resource, Writer};
use sheaf_refs::{VerseRef, parse_verse};

pub const SCHEME: &str = "bible.kjv";
const MSB_ATTRIBUTION: &str = "The Holy Bible, Majority Standard Bible, MSB is produced in cooperation with Bible Hub, Discovery Bible, unfoldingWord, Bible Aquifer, OpenBible.com, and the Berean Bible Translation Committee.";
const ATTRIBUTION: &str = "The Holy Bible, Berean Standard Bible, BSB is produced in cooperation with Bible Hub, Discovery Bible, OpenBible.com, and the Berean Bible Translation Committee.";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Core(#[from] sheaf_core::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("bsb tables line {line}: {msg}")]
    Data { line: usize, msg: String },
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Default)]
pub struct AlignStats {
    pub source_words: usize,
    pub exact: usize,
    pub tolerant: usize,
    pub substituted: usize,
    pub source_unmatched: usize,
    pub target_skipped: usize,
}

#[derive(Debug, Default)]
pub struct Stats {
    pub verses: usize,
    pub empty_verses: usize,
    pub tokens: usize,
    pub supplied_tokens: usize,
    /// English words printed from the tables' "End text" column
    pub end_text_words: usize,
    pub hebrew: AlignStats,
    pub greek: AlignStats,
    pub aligned_tokens: usize,
    /// words with their transliteration and parsing on their first English word
    pub words_kept: usize,
    /// words with no English word of their own (untranslated "-", translated with
    /// another ". . .", "vvv"), kept on a neighbouring English word (`bsb.other_words`)
    pub other_words: usize,
    /// rows whose long parsing isn't their code's meaning (`bsb.parsing.long`)
    pub parsing_exceptions: usize,
    /// parsing codes, with their meanings in meta (`layer.bsb.parsing.value.<code>`)
    pub parsing_codes: usize,
    /// words no target token was found for, whose Hebrew or Greek is kept (`bsb.original`)
    pub originals_kept: usize,
}

pub struct Source<'a> {
    pub tables: &'a Path,
    /// Download date or checksum of the tables file, recorded as provenance.
    pub revision: &'a str,
    /// The MSB's New Testament tables: the result is then the MSB, with the
    /// Old Testament rows of `tables`.
    pub msb_nt: Option<&'a Path>,
    /// Sheaf WLC resource to align Hebrew/Aramaic words to (optional).
    pub wlc: Option<&'a Path>,
    /// Sheaf Greek NT resource to align Greek words to (optional).
    pub gnt: Option<&'a Path>,
}

/// Column indexes of bsb_tables.tsv (header checked at load).
mod col {
    pub const HEB_SORT: usize = 0;
    pub const GRK_SORT: usize = 1;
    pub const VERSE: usize = 3;
    pub const LANG: usize = 4;
    pub const ORIG: usize = 5;
    /// the word with its editions marked (BSB); the Greek (MSB, whose column 5 is a word number)
    pub const MARKED: usize = 6;
    pub const TRANSLIT: usize = 7;
    pub const PARSING: usize = 8;
    pub const PARSING_LONG: usize = 9;
    pub const SPACE: usize = 16;
    /// added by the importer: the MSB's word number, from its column 5
    pub const WORD_NUMBER: usize = 23;
    pub const STR_HEB: usize = 10;
    pub const STR_GRK: usize = 11;
    pub const VERSE_ID: usize = 12;
    pub const HDG: usize = 13;
    pub const CROSSREF: usize = 14;
    pub const PAR: usize = 15;
    pub const BEG_Q: usize = 17;
    pub const ENGLISH: usize = 18;
    pub const PNC: usize = 19;
    pub const END_Q: usize = 20;
    pub const FOOTNOTE: usize = 21;
    pub const END_TEXT: usize = 22;
}

struct Row {
    line: usize,
    cols: Vec<String>,
}

impl Row {
    fn get(&self, i: usize) -> &str {
        self.cols.get(i).map(String::as_str).unwrap_or("")
    }
    fn lang(&self) -> &str {
        self.get(col::LANG)
    }
    fn is_hebrew(&self) -> bool {
        matches!(self.lang(), "Hebrew" | "Aramaic")
    }
    fn has_orig(&self) -> bool {
        !self.get(col::ORIG).trim().is_empty()
    }
    /// A row about a Hebrew or Greek word (two rows in the BSB carry only a parsing)
    fn is_word(&self) -> bool {
        (col::ORIG..=col::STR_GRK).any(|i| !self.get(i).trim().is_empty())
    }
}

/// BSB Hebrew words sometimes carry paragraph marks (פ/ס) and the inverted
/// nun; strip them before comparing.
fn bsb_hebrew_norm(s: &str) -> String {
    // A trailing פ/ס (after sof pasuq, a space, or glued on) is a paragraph
    // mark. If this trims a genuine final letter, `same` tolerates it.
    let trimmed = s.trim().trim_end_matches([' ', 'פ', 'ס']);
    let n = hebrew_norm(trimmed);
    if n.is_empty() { hebrew_norm(s) } else { n }
}

/// Is `a` (from the BSB) the same word as `b` (from the target)? Exact, or
/// equal once a paragraph mark glued onto the BSB word is ignored.
fn same(a: &str, b: &str) -> Option<bool> {
    if a == b {
        return Some(true);
    }
    // paragraph mark glued to the end of the word in the BSB
    if a.len() > b.len() && a.starts_with(b) && matches!(&a[b.len()..], "פ" | "ס") {
        return Some(false);
    }
    // our trim removed a genuine final פ/ס
    if b.len() > a.len() && b.starts_with(a) && matches!(&b[a.len()..], "פ" | "ס") {
        return Some(false);
    }
    None
}

/// Greedy sequence alignment with resynchronisation. `src` are (key, norm)
/// in source order; `dst` are (tid, norm, is_main). Returns key -> tid.
fn align(src: &[(usize, String)], dst: &[(String, String, bool)], window: usize, stats: &mut AlignStats) -> HashMap<usize, String> {
    let mut out = HashMap::new();
    let (mut i, mut j) = (0, 0);
    stats.source_words = src.len();
    while i < src.len() && j < dst.len() {
        let (key, a) = &src[i];
        let (tid, b, main) = &dst[j];
        if let Some(exact) = same(a, b) {
            out.insert(*key, tid.clone());
            if exact { stats.exact += 1 } else { stats.tolerant += 1 }
            i += 1;
            j += 1;
            continue;
        }
        // words only in other editions are skipped freely
        if !main {
            stats.target_skipped += 1;
            j += 1;
            continue;
        }
        let mut resolved = false;
        for k in 1..=window {
            if j + k < dst.len() && same(a, &dst[j + k].1).is_some() {
                stats.target_skipped += k;
                j += k;
                resolved = true;
                break;
            }
            if i + k < src.len() && same(&src[i + k].1, b).is_some() {
                stats.source_unmatched += k;
                i += k;
                resolved = true;
                break;
            }
        }
        if !resolved {
            // same slot, different spelling: align and move on
            out.insert(*key, tid.clone());
            stats.substituted += 1;
            i += 1;
            j += 1;
        }
    }
    stats.source_unmatched += src.len() - i;
    out
}

/// A word to align or to align to, within one verse.
#[derive(Debug, Clone)]
struct VerseWord {
    /// Row index (source) or index into the target's token IDs.
    key: usize,
    norm: String,
    strongs: String,
}

/// Align the words of one verse. Equal forms count most, then equal Strong's
/// numbers (another spelling or form of the same word); first in order, then
/// for words that moved, only equal forms that are unambiguous. Words with
/// no counterpart stay unlinked: nothing is paired by position alone.
/// Returns (source key, target key, forms equal).
fn align_verse(src: &[VerseWord], dst: &[VerseWord]) -> Vec<(usize, usize, bool)> {
    let score = |a: &VerseWord, b: &VerseWord| match (a.norm == b.norm, !a.strongs.is_empty() && a.strongs == b.strongs) {
        (true, true) => 5,
        (true, false) => 3,
        (false, true) => 2,
        _ => 0,
    };
    let (n, m) = (src.len(), dst.len());
    let mut best = vec![vec![0i32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let s = score(&src[i], &dst[j]);
            let pair = if s > 0 { s + best[i + 1][j + 1] } else { 0 };
            best[i][j] = pair.max(best[i + 1][j]).max(best[i][j + 1]);
        }
    }
    let mut out = Vec::new();
    let (mut used_s, mut used_d) = (vec![false; n], vec![false; m]);
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        let s = score(&src[i], &dst[j]);
        if s > 0 && best[i][j] == s + best[i + 1][j + 1] {
            out.push((src[i].key, dst[j].key, src[i].norm == dst[j].norm));
            (used_s[i], used_d[j]) = (true, true);
            i += 1;
            j += 1;
        } else if best[i][j] == best[i + 1][j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    // moved words: the form must be left over exactly once on both sides
    for i in 0..n {
        if used_s[i] {
            continue;
        }
        let left = (0..n).filter(|&k| !used_s[k] && src[k].norm == src[i].norm).count();
        let there: Vec<usize> = (0..m).filter(|&k| !used_d[k] && dst[k].norm == src[i].norm).collect();
        if let (1, [k]) = (left, there.as_slice()) {
            out.push((src[i].key, dst[*k].key, true));
            (used_s[i], used_d[*k]) = (true, true);
        }
    }
    out
}

/// Share of the words of `a` whose form also stands in `b` (as a multiset).
fn shared(a: &[VerseWord], b: &[VerseWord]) -> f64 {
    let mut have: HashMap<&str, i32> = HashMap::new();
    for w in b {
        *have.entry(w.norm.as_str()).or_default() += 1;
    }
    let hits = a.iter().filter(|w| have.get_mut(w.norm.as_str()).is_some_and(|n| { *n -= 1; *n >= 0 })).count();
    hits as f64 / a.len().max(b.len()).max(1) as f64
}

/// Align Greek rows to a Greek NT verse by verse, for a text whose wording
/// and word order differ from the target's main text (the MSB). Verses are
/// matched through the target's own mapping. A neighbouring verse is used
/// only if it clearly fits better (Matt 23:13-14 stand in the other order).
fn align_by_verse(rows: &[Row], path: &Path, stats: &mut AlignStats) -> Result<(String, String, HashMap<usize, String>)> {
    let r = Resource::open(path)?;
    let own = r.versification()?;
    let (id, version, tokens) = load_target(path, false)?;
    let strongs = r.layer_values("strongs")?;
    let pos: HashMap<String, i64> = r.tid_map()?;
    let mut order: Vec<String> = Vec::new();
    let mut verses: HashMap<String, Vec<VerseWord>> = HashMap::new();
    for (k, (tid, norm, _)) in tokens.iter().enumerate() {
        let Some((verse, _)) = tid.rsplit_once('!') else { continue };
        let st = pos.get(tid).and_then(|p| strongs.get(p)).and_then(|v| v.first()).cloned().unwrap_or_default();
        verses.entry(verse.to_string()).or_insert_with(|| { order.push(verse.to_string()); Vec::new() }).push(VerseWord { key: k, norm: norm.clone(), strongs: st });
    }
    let place: HashMap<&str, usize> = order.iter().enumerate().map(|(i, v)| (v.as_str(), i)).collect();

    let mut src: Vec<(String, Vec<(f64, VerseWord)>)> = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let vid = row.get(col::VERSE_ID).trim();
        if !vid.is_empty() {
            let v = parse_verse(vid).map_err(|e| Error::Data { line: row.line, msg: format!("verse {vid:?}: {e}") })?;
            src.push((v.osis(), Vec::new()));
        }
        if row.lang() != "Greek" || !row.has_orig() {
            continue;
        }
        let (Some(k), Some((_, words))) = (sort_key(row.get(col::GRK_SORT)), src.last_mut()) else { continue };
        let st = row.get(col::STR_GRK).trim().parse::<u32>().map(|n| format!("G{n}")).unwrap_or_default();
        words.push((k, VerseWord { key: i, norm: greek_norm(row.get(col::ORIG)), strongs: st }));
    }
    let mut out = HashMap::new();
    for (verse, mut words) in src {
        if words.is_empty() {
            continue;
        }
        words.sort_by(|a, b| a.0.total_cmp(&b.0));
        let words: Vec<VerseWord> = words.into_iter().map(|w| w.1).collect();
        stats.source_words += words.len();
        let mut at: Vec<usize> = match r.map_ref(SCHEME, &own, &verse) {
            Ok(m) => m.iter().filter_map(|m| place.get(m.ref_.as_str()).copied()).collect(),
            Err(sheaf_core::Error::NoMapping { .. }) => vec![],
            Err(e) => return Err(e.into()),
        };
        at.sort_unstable();
        let mut dst: Vec<VerseWord> = at.iter().flat_map(|&i| verses[&order[i]].iter().cloned()).collect();
        if let [i] = at[..] {
            let fit = shared(&words, &dst);
            let near = [i.checked_sub(1), Some(i + 1)].into_iter().flatten().filter_map(|k| order.get(k)).map(|v| &verses[v]);
            if let Some(better) = near.max_by(|a, b| shared(&words, a).total_cmp(&shared(&words, b)))
                && shared(&words, better) > fit + 0.3
            {
                dst = better.clone();
            }
        }
        let pairs = align_verse(&words, &dst);
        stats.source_unmatched += words.len() - pairs.len();
        for (s, d, equal) in pairs {
            if equal { stats.exact += 1 } else { stats.tolerant += 1 }
            out.insert(s, tokens[d].0.clone());
        }
    }
    let linked: std::collections::HashSet<&String> = out.values().collect();
    stats.target_skipped = tokens.len() - linked.len();
    Ok((id, version, out))
}

/// Target tokens in document order: (tid, norm, is_main).
type TargetTokens = Vec<(String, String, bool)>;

fn load_target(path: &Path, main_only: bool) -> Result<(String, String, TargetTokens)> {
    let r = Resource::open(path)?;
    let id = r.meta("resource.id")?.unwrap_or_default();
    let version = r.meta("resource.version")?.unwrap_or_default();
    let sql = |e: sheaf_core::RusqliteError| Error::Core(sheaf_core::Error::from(e));
    let mut st = r
        .sql()
        .prepare("SELECT v.tid, t.text, COALESCE(t.stream, 'main') FROM sheaf_token t JOIN sheaf_token_tid v USING (pos) ORDER BY t.pos")
        .map_err(sql)?;
    let rows = st
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)))
        .map_err(sql)?;
    let mut out = Vec::new();
    for row in rows {
        let (tid, text, stream) = row.map_err(sql)?;
        let norm = sheaf_core::text::search_norm(&text);
        let main = stream == "main";
        if main || !main_only {
            out.push((tid, norm, main));
        }
    }
    Ok((id, version, out))
}

fn sort_key(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|k| *k > 0.0 && *k < 999_999.0)
}

fn read_rows(path: &Path, version_col: &str) -> Result<Vec<Row>> {
    let text = std::fs::read_to_string(path)?;
    let mut lines = text.lines();
    let header = lines.next().unwrap_or("");
    let hcols: Vec<&str> = header.split('\t').map(str::trim).collect();
    // every column, so that a new one fails the import rather than being left out (D44)
    let msb = version_col == "MSB version";
    let (sort, word, marked) = if msb { ("MSB Sort", "MT Greek", "MT Greek") } else { ("BSB Sort", "WLC / Nestle Base TR RP WH NE NA SBL", "WLC / Nestle Base {TR} ⧼RP⧽ (WH) 〈NE〉 [NA] ‹SBL› [[ECM]]") };
    let want = [
        "Heb Sort", "Greek Sort", sort, "Verse", "Language", word, marked, "Translit", "Parsing", "Parsing", "Str Heb", "Str Grk", "VerseId", "Hdg", "Crossref", "Par", "Space", "begQ", version_col, "pnc", "endQ", "footnotes", "End text",
    ];
    if hcols != want {
        return Err(Error::Data { line: 1, msg: format!("unexpected header {hcols:?}, expected {want:?}") });
    }
    let rows: Vec<Row> = lines.enumerate().map(|(i, l)| Row { line: i + 2, cols: l.trim_end_matches('\r').split('\t').map(str::to_string).collect() }).collect();
    for r in &rows {
        if r.cols.len() > want.len() && r.cols[want.len()..].iter().any(|c| !c.trim().is_empty()) {
            return Err(Error::Data { line: r.line, msg: "text after the last column".into() });
        }
        if !r.get(col::SPACE).trim().is_empty() {
            return Err(Error::Data { line: r.line, msg: format!("the Space column holds {:?}, not known yet", r.get(col::SPACE)) });
        }
    }
    Ok(rows)
}

/// The MSB's tables number the doxology Romans 14:24-26; the publisher's
/// USFM edition prints the same words as 16:25-27, the KJV's numbers. Move
/// and renumber those rows so the resource keeps one numbering.
fn move_doxology(rows: &mut Vec<Row>) -> Result<()> {
    let at = |rows: &[Row], id: &str| {
        rows.iter().position(|r| r.get(col::VERSE_ID).trim() == id).ok_or_else(|| Error::Data { line: 0, msg: format!("the MSB tables have no {id}") })
    };
    let (from, to) = (at(rows, "Romans 14:24")?, at(rows, "Romans 15:1")?);
    if rows.iter().any(|r| r.get(col::VERSE_ID).trim() == "Romans 16:25") {
        return Err(Error::Data { line: 0, msg: "the MSB tables now have Romans 16:25; check where the doxology stands".into() });
    }
    let mut moved: Vec<Row> = rows.drain(from..to).collect();
    let next = at(rows, "1 Corinthians 1:1")?;
    let last = rows[..next].iter().filter_map(|r| sort_key(r.get(col::GRK_SORT))).fold(0.0, f64::max);
    let mut verses = 0;
    for r in &mut moved {
        if let Some(k) = sort_key(r.get(col::GRK_SORT)) {
            // stays in order, between the end of 16:24 and 1 Corinthians
            r.cols[col::GRK_SORT] = format!("{}", last + k / 1e7);
        }
        let new = match r.get(col::VERSE_ID).trim() {
            "" => continue,
            "Romans 14:24" => "Romans 16:25",
            "Romans 14:25" => "Romans 16:26",
            "Romans 14:26" => "Romans 16:27",
            other => return Err(Error::Data { line: r.line, msg: format!("{other} stands between Romans 14:24 and 15:1") }),
        };
        r.cols[col::VERSE_ID] = new.into();
        verses += 1;
    }
    if verses != 3 {
        return Err(Error::Data { line: 0, msg: format!("the MSB doxology has {verses} verses, expected 3") });
    }
    rows.splice(next..next, moved);
    Ok(())
}

pub fn import(src: &Source<'_>, out: &Path) -> Result<Stats> {
    // ---- read the tables ----------------------------------------------------
    let mut rows = read_rows(src.tables, "BSB version")?;
    if let Some(nt) = src.msb_nt {
        let first = rows
            .iter()
            .position(|r| r.get(col::VERSE_ID).trim() == "Matthew 1:1")
            .ok_or_else(|| Error::Data { line: 0, msg: "the BSB tables have no Matthew 1:1".into() })?;
        rows.truncate(first);
        let mut nt = read_rows(nt, "MSB version")?;
        if nt.first().map(|r| r.get(col::VERSE_ID).trim()) != Some("Matthew 1:1") {
            return Err(Error::Data { line: 2, msg: "the MSB tables do not start at Matthew 1:1".into() });
        }
        for r in &mut nt {
            // column 5 is a word number here (kept in WORD_NUMBER); the Greek stands in column 6
            let greek = r.get(col::MARKED).to_string();
            let number = r.get(col::ORIG).trim().to_string();
            r.cols.resize(col::WORD_NUMBER, String::new());
            r.cols.push(number);
            r.cols[col::ORIG] = greek;
        }
        move_doxology(&mut nt)?;
        rows.extend(nt);
    }
    let rows = rows;

    // ---- alignment ------------------------------------------------------------
    let mut stats = Stats::default();
    let mut align_heb: HashMap<usize, String> = HashMap::new();
    let mut align_grk: HashMap<usize, String> = HashMap::new();
    let mut targets: Vec<(&str, String, String)> = Vec::new();
    if let Some(p) = src.wlc {
        let (id, ver, dst) = load_target(p, true)?;
        let mut srcw: Vec<(f64, usize, String)> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.is_hebrew() && r.has_orig())
            .filter_map(|(i, r)| sort_key(r.get(col::HEB_SORT)).map(|k| (k, i, bsb_hebrew_norm(r.get(col::ORIG)))))
            .collect();
        srcw.sort_by(|a, b| a.0.total_cmp(&b.0));
        let srcw: Vec<(usize, String)> = srcw.into_iter().map(|(_, i, n)| (i, n)).collect();
        align_heb = align(&srcw, &dst, 8, &mut stats.hebrew);
        targets.push(("align.wlc", id, ver));
    }
    if let (Some(p), true) = (src.gnt, src.msb_nt.is_some()) {
        let (id, ver, map) = align_by_verse(&rows, p, &mut stats.greek)?;
        align_grk = map;
        targets.push(("align.gnt", id, ver));
    } else if let Some(p) = src.gnt {
        let (id, ver, dst) = load_target(p, false)?;
        let mut srcw: Vec<(f64, usize, String)> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.lang() == "Greek" && r.has_orig())
            .filter_map(|(i, r)| sort_key(r.get(col::GRK_SORT)).map(|k| (k, i, greek_norm(r.get(col::ORIG)))))
            .collect();
        srcw.sort_by(|a, b| a.0.total_cmp(&b.0));
        let srcw: Vec<(usize, String)> = srcw.into_iter().map(|(_, i, n)| (i, n)).collect();
        align_grk = align(&srcw, &dst, 8, &mut stats.greek);
        targets.push(("align.gnt", id, ver));
    }

    for (what, st) in [("Hebrew", &stats.hebrew), ("Greek", &stats.greek)] {
        if st.source_words > 0 && (st.exact + st.tolerant) * 10 < st.source_words * 9 {
            return Err(Error::Data { line: 0, msg: format!("only {} of {} {what} words match the target text: wrong target or table layout", st.exact + st.tolerant, st.source_words) });
        }
    }

    // each parsing code's meaning is the long form its rows have most; other long forms stay with their row
    let mut long_forms: std::collections::BTreeMap<&str, std::collections::BTreeMap<&str, usize>> = Default::default();
    for r in rows.iter().filter(|r| r.is_word()) {
        *long_forms.entry(r.get(col::PARSING).trim()).or_default().entry(r.get(col::PARSING_LONG).trim()).or_default() += 1;
    }
    let meaning: std::collections::BTreeMap<&str, &str> =
        long_forms.iter().map(|(c, t)| (*c, t.iter().max_by_key(|(text, n)| (**n, std::cmp::Reverse(**text))).map(|(text, _)| *text).unwrap_or(""))).collect();

    // ---- write ----------------------------------------------------------------
    let msb = src.msb_nt.is_some();
    let mut w = Writer::create(out)?;
    for (k, v) in [
        ("resource.id", if msb { "com.majoritybible.msb" } else { "com.bereanbible.bsb" }),
        ("resource.title", if msb { "Majority Standard Bible" } else { "Berean Standard Bible" }),
        ("resource.profile", "bible"),
        ("resource.language", "en"),
        ("resource.versification", SCHEME),
        ("license.spdx", "CC0-1.0"),
        ("license.attribution", if msb { MSB_ATTRIBUTION } else { ATTRIBUTION }),
        ("license.notes", if msb { "Dedicated to the public domain on 2023-04-30 (berean.bible/licensing.htm: the Berean Bible and Majority Bible texts); attribution appreciated, not required. The words are unchanged from the official tables." } else { "Dedicated to the public domain on 2023-04-30 (berean.bible/terms.htm); attribution appreciated, not required. Text unchanged from the official tables; the publisher asks that texts which vary from the official text not use the Berean name." }),
        ("license.permitted_uses", "display,redistribute,modify,commercial,ai-ingest"),
        ("provenance.source", if msb { "https://majoritybible.com/msb_nt_tables.tsv (New Testament); https://bereanbible.com/bsb_tables.tsv (Old Testament, the same text)" } else { "https://bereanbible.com/bsb_tables.tsv" }),
        ("provenance.converter", concat!("sheaf-import-bsb ", env!("CARGO_PKG_VERSION"))),
        ("text.direction", "ltr"),
        ("text.normalization", "source"),
        (
            "text.versification_note",
            if msb {
                "KJV verse numbering; psalm titles are part of verse 1. The doxology is Romans 16:25-27, as in the publisher's USFM edition; the publisher's tables and plain text number the same words 14:24-26."
            } else {
                "The BSB follows KJV verse numbering; psalm titles are part of verse 1."
            },
        ),
    ] {
        w.set_meta(k, v)?;
    }
    w.set_meta("resource.version", &format!("{}-tables.{}", if msb { "msb" } else { "bsb" }, src.revision))?;
    w.set_meta("provenance.revision", src.revision)?;
    for (layer, id, ver) in &targets {
        w.set_meta(&format!("layer.{layer}.target"), id)?;
        w.set_meta(&format!("layer.{layer}.target_version"), ver)?;
    }
    for (code, m) in &meaning {
        if !code.is_empty() && !m.is_empty() {
            w.set_meta(&format!("layer.bsb.parsing.value.{code}"), m)?;
            stats.parsing_codes += 1;
        }
    }
    w.add_scheme(SCHEME, "bible", "King James Version versification (used by the BSB)")?;
    w.add_stream("main", "", if msb { "MSB English text" } else { "BSB English text" })?;
    let tid_target = |l: &str| targets.iter().find(|t| t.0 == l).map(|t| format!("tid@{}", t.1));
    let wlc_vs = tid_target("align.wlc");
    let gnt_vs = tid_target("align.gnt");
    let mut layers: Vec<LayerDef<'_>> = vec![
        LayerDef { id: "strongs", kind: LayerKind::TokenCol, search: true, value_scheme: Some("strongs"), description: "Strong's number of the Hebrew/Greek word this English word translates", license: None, attribution: None },
        LayerDef { id: "bsb.supplied", kind: LayerKind::TokenAttr, search: false, value_scheme: None, description: "'1' for words supplied in English with no direct Hebrew/Greek counterpart ([brackets] in the tables)", license: None, attribution: None },
        LayerDef { id: "paragraph.before", kind: LayerKind::TokenAttr, search: false, value_scheme: Some("bsb-par"), description: "Paragraph starts before this token; value is the BSB paragraph class (reg, indent1, indent2, red, selah, ...)", license: None, attribution: None },
        LayerDef { id: "heading.before", kind: LayerKind::TokenData, search: false, value_scheme: None, description: "Section heading before this token", license: None, attribution: None },
        LayerDef { id: "crossref.before", kind: LayerKind::TokenData, search: false, value_scheme: None, description: "Parallel-passage references under the heading before this token", license: None, attribution: None },
        LayerDef { id: "footnote", kind: LayerKind::TokenData, search: false, value_scheme: None, description: "Translator's footnote attached after this token", license: None, attribution: None },
        LayerDef { id: "lang", kind: LayerKind::SpanAttr, search: false, value_scheme: Some("iso639-3"), description: "Language runs", license: None, attribution: None },
        LayerDef { id: "bsb.translit", kind: LayerKind::TokenCol, search: false, value_scheme: None, description: "The tables' transliteration of the Hebrew/Greek word, on the first English word that translates it", license: None, attribution: None },
        LayerDef { id: "bsb.parsing", kind: LayerKind::TokenCol, search: false, value_scheme: Some("bsb-parsing"), description: "The tables' parsing code of the Hebrew/Greek word, on the first English word that translates it; meanings in meta layer.bsb.parsing.value.<code>", license: None, attribution: None },
        LayerDef { id: "bsb.parsing.long", kind: LayerKind::TokenData, search: false, value_scheme: None, description: "The tables' long parsing where it isn't the code's usual meaning", license: None, attribution: None },
        LayerDef { id: "bsb.original", kind: LayerKind::TokenData, search: false, value_scheme: None, description: "The Hebrew/Greek word as in the tables, where no word of the aligned resource was found for it", license: None, attribution: None },
        LayerDef { id: "bsb.other_words", kind: LayerKind::TokenData, search: false, value_scheme: None, description: "A Hebrew/Greek word with no English word of its own, on the English word before it in the verse (or the verse's first): tab-separated, the tables' mark (- untranslated, . . . translated with another word, vvv translated in a neighbouring word), the word (editions marked), transliteration, parsing, Strong's, the aligned token (\"!3\": in the same verse), the MSB word number, and the long parsing when it isn't the code's meaning", license: None, attribution: None },
    ];
    if !msb {
        layers.push(LayerDef { id: "bsb.editions", kind: LayerKind::TokenAttr, search: false, value_scheme: None, description: "The Greek word with the editions that have it marked, as in the tables: {TR} ⧼RP⧽ (WH) 〈NE〉 [NA] ‹SBL› [[ECM]]; only where some edition lacks it", license: None, attribution: None });
    }
    if msb {
        layers.push(LayerDef { id: "bsb.word_number", kind: LayerKind::TokenCol, search: false, value_scheme: None, description: "The MSB tables' word number (their column 5), on the first English word of the word", license: None, attribution: None });
    }
    if let Some(vs) = wlc_vs.as_deref() {
        layers.push(LayerDef { id: "align.wlc", kind: LayerKind::TokenCol, search: true, value_scheme: Some(vs), description: "Token ID of the Hebrew/Aramaic word (in the target WLC resource) this English word translates", license: None, attribution: None });
    }
    if let Some(vs) = gnt_vs.as_deref() {
        layers.push(LayerDef { id: "align.gnt", kind: LayerKind::TokenCol, search: true, value_scheme: Some(vs), description: "Token ID of the Greek word (in the target GNT resource) this English word translates", license: None, attribution: None });
    }
    for l in &layers {
        w.add_layer(l)?;
    }

    // verse id (numeric column) -> ref, from the first row of each verse
    let mut cur_verse: Option<(String, VerseRef)> = None;
    let mut vfirst: Option<i64> = None;
    let mut vlast: Option<i64> = None;
    let mut last_tok: Option<(i64, String)> = None; // pos, current after
    let mut pending_before: Vec<(&str, String)> = Vec::new();
    let mut footnote_seq: HashMap<i64, i64> = HashMap::new();
    // an opening quote on a row without English words belongs to the next word
    let mut pending_quote = String::new();
    // words with no English word before any English word of their verse, for its first
    let mut pending_other: Vec<String> = Vec::new();
    let mut other_seq: HashMap<i64, i64> = HashMap::new();

    let finish_verse = |w: &mut Writer, v: &VerseRef, first: Option<i64>, last: Option<i64>, stats: &mut Stats| -> Result<()> {
        match (first, last) {
            (Some(f), Some(l)) => w.add_verse(SCHEME, v, f, l)?,
            _ => {
                w.add_empty_verse(SCHEME, v)?;
                stats.empty_verses += 1;
            }
        }
        stats.verses += 1;
        Ok(())
    };

    for (ri, row) in rows.iter().enumerate() {
        let vnum = row.get(col::VERSE).trim();
        if vnum.is_empty() {
            continue;
        }
        let vid = row.get(col::VERSE_ID).trim();
        if !vid.is_empty() {
            let vref = parse_verse(vid).map_err(|e| Error::Data { line: row.line, msg: format!("verse {vid:?}: {e}") })?;
            if let Some((_, prev)) = cur_verse.take() {
                if !pending_other.is_empty() {
                    return Err(Error::Data { line: row.line, msg: format!("{} has Hebrew/Greek words but no English word to keep them on", prev.osis()) });
                }
                finish_verse(&mut w, &prev, vfirst, vlast, &mut stats)?;
            }
            cur_verse = Some((vnum.to_string(), vref));
            vfirst = None;
            vlast = None;
        }
        let Some((cur_num, vref)) = &cur_verse else {
            return Err(Error::Data { line: row.line, msg: "row before any verse id".into() });
        };
        if cur_num != vnum {
            return Err(Error::Data { line: row.line, msg: format!("verse number {vnum} without a VerseId row") });
        }
        // structure that attaches before the next token
        let hdg = strip_html(row.get(col::HDG));
        if !hdg.is_empty() {
            pending_before.push(("heading.before", hdg));
            let xr = strip_html(row.get(col::CROSSREF));
            if !xr.is_empty() {
                pending_before.push(("crossref.before", xr));
            }
        }
        let par = row.get(col::PAR);
        if let Some(a) = par.find("class=|") {
            let rest = &par[a + 7..];
            let class = rest.split('|').next().unwrap_or("");
            if !class.is_empty() && class != "hdg" && class != "subhdg" {
                pending_before.push(("paragraph.before", class.to_string()));
            }
        }

        // English chunk. It may contain inline paragraph markup
        // (<p class=|indent2|>), which becomes a paragraph mark, and the
        // table markers "-" (untranslated), "vvv" and ". . ." (merged).
        let chunk_raw = row.get(col::ENGLISH);
        let mut inline_par: Option<String> = None;
        if let Some(a) = chunk_raw.find("<p class=|") {
            inline_par = chunk_raw[a + 10..].split('|').next().map(str::to_string);
        }
        let chunk = strip_html(chunk_raw).replace("vvv", "");
        let words: Vec<&str> = chunk.split_whitespace().filter(|w| !matches!(*w, "-" | "vvv")).collect();
        // the begQ column sometimes holds an HTML verse-number marker
        // (class reftext) for poetry layout; that is not text
        let beg_q_raw = row.get(col::BEG_Q);
        let beg_q = if beg_q_raw.contains("reftext") { String::new() } else { strip_html(beg_q_raw).replace(['[', ']'], "") };
        // punctuation columns may carry red-letter HTML (</span>)
        let tail = format!("{}{}", strip_html(row.get(col::PNC)), strip_html(row.get(col::END_Q)));
        let strongs = if row.is_hebrew() {
            row.get(col::STR_HEB).trim().parse::<u32>().ok().map(|n| format!("H{n}"))
        } else {
            row.get(col::STR_GRK).trim().parse::<u32>().ok().map(|n| format!("G{n}"))
        };
        let target = if row.is_hebrew() { align_heb.get(&ri) } else { align_grk.get(&ri) };
        // [..] and {..} mark words supplied in English; braces may stand alone
        let mut depth = 0i32;
        let mut cleaned: Vec<(String, bool)> = Vec::new();
        let mut word_prefix = String::new();
        for word in &words {
            let opens = word.matches(['[', '{']).count() as i32;
            let closes = word.matches([']', '}']).count() as i32;
            let supplied = depth > 0 || opens > 0;
            depth += opens - closes;
            let clean: String = word.chars().filter(|c| !matches!(c, '[' | ']' | '{' | '}')).collect();
            if clean.is_empty() || clean.chars().all(|c| c == '.') {
                continue; // brace on its own, or the ". . ." merged-words marker
            }
            if !clean.chars().any(char::is_alphanumeric) {
                if clean.chars().all(|c| matches!(c, '(' | '“' | '‘')) {
                    // an opening bracket/quote standing alone opens the next word
                    word_prefix.push_str(&clean);
                    continue;
                }
                // other punctuation standing alone (e.g. a dash) joins the previous word
                if let Some((prev, _)) = cleaned.last_mut() {
                    prev.push_str(&clean);
                    continue;
                }
            }
            let clean = format!("{}{clean}", std::mem::take(&mut word_prefix));
            cleaned.push((clean, supplied));
        }
        let n_words = cleaned.len();
        if n_words == 0 && !beg_q.trim().is_empty() {
            pending_quote.push_str(beg_q.trim());
        }
        pending_quote.push_str(&word_prefix);
        // inline paragraph markup sits between words; attach it to the word
        // that follows it in the raw chunk
        let par_at: Option<usize> = inline_par.as_ref().and_then(|_| {
            let a = chunk_raw.find("<p class=|")?;
            let before = strip_html(&chunk_raw[..a]);
            Some(before.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count())
        });
        // the row's first English word that translates it (the first word, if all are supplied)
        let mut row_first: Option<i64> = None;
        let mut first_supplied = false;
        for (k, (clean, supplied)) in cleaned.into_iter().enumerate() {
            // trailing punctuation inside the chunk ("Abel,") goes to `after`
            let end = clean.char_indices().rev().find(|(_, c)| c.is_alphanumeric()).map(|(i, c)| i + c.len_utf8()).unwrap_or(clean.len());
            let (body, punct) = clean.split_at(end);
            let mut text = body.to_string();
            if k == 0 {
                let q = format!("{}{}", std::mem::take(&mut pending_quote), beg_q.trim());
                text.insert_str(0, &q);
            }
            if text.is_empty() {
                continue;
            }
            let after = if k + 1 == n_words { format!("{punct}{tail} ") } else { format!("{punct} ") };
            let pos = w.push_token("main", &text, &after)?;
            stats.tokens += 1;
            vfirst.get_or_insert(pos);
            vlast = Some(pos);
            last_tok = Some((pos, after));
            if !supplied || row_first.is_none() {
                row_first = row_first.filter(|_| !first_supplied).or(Some(pos));
                first_supplied = supplied;
            }
            for v in pending_other.drain(..) {
                let seq = *other_seq.entry(pos).and_modify(|n| *n += 1).or_insert(0);
                w.add_token_value("bsb.other_words", pos, seq, &v)?;
            }
            if par_at == Some(k)
                && let Some(class) = &inline_par
            {
                pending_before.push(("paragraph.before", class.clone()));
            }
            // column values first (they ride along with the token row),
            // then sparse values in side tables
            if !supplied {
                if let Some(s) = &strongs {
                    w.add_token_value("strongs", pos, 0, s)?;
                }
                if let Some(t) = target {
                    let layer = if row.is_hebrew() { "align.wlc" } else { "align.gnt" };
                    // same verse reference: store relative ("!3"), SPEC.md §6.1
                    let own = vref.osis();
                    let value = match t.strip_prefix(own.as_str()) {
                        Some(rest) if rest.starts_with('!') => rest,
                        _ => t.as_str(),
                    };
                    w.add_token_value(layer, pos, 0, value)?;
                    stats.aligned_tokens += 1;
                }
            }
            let mut seqs: HashMap<&str, i64> = HashMap::new();
            for (layer, value) in pending_before.drain(..) {
                let seq = seqs.entry(layer).or_insert(0);
                w.add_token_value(layer, pos, *seq, &value)?;
                *seq += 1;
            }
            if supplied {
                w.add_token_value("bsb.supplied", pos, 0, "1")?;
                stats.supplied_tokens += 1;
            }
        }
        // the word's own data: on its first English word, or, with none, on the English word before it
        if row.is_word() {
            let code = row.get(col::PARSING).trim();
            let long = row.get(col::PARSING_LONG).trim();
            let exception = meaning.get(code).copied().unwrap_or("") != long;
            if let Some(pos) = row_first {
                for (layer, value) in [("bsb.translit", row.get(col::TRANSLIT).trim()), ("bsb.parsing", code), ("bsb.word_number", row.get(col::WORD_NUMBER).trim())] {
                    if !value.is_empty() {
                        w.add_token_value(layer, pos, 0, value)?;
                    }
                }
                if exception {
                    w.add_token_value("bsb.parsing.long", pos, 0, long)?;
                    stats.parsing_exceptions += 1;
                }
                let (word, marked) = (row.get(col::ORIG).trim(), row.get(col::MARKED).trim());
                if word != marked {
                    w.add_token_value("bsb.editions", pos, 0, marked)?;
                }
                if target.is_none() && !word.is_empty() {
                    w.add_token_value("bsb.original", pos, 0, word)?;
                    stats.originals_kept += 1;
                }
                stats.words_kept += 1;
            } else {
                let fields = [
                    strip_html(row.get(col::ENGLISH)).trim().to_string(),
                    row.get(col::MARKED).trim().to_string(),
                    row.get(col::TRANSLIT).trim().to_string(),
                    code.to_string(),
                    strongs.clone().unwrap_or_default(),
                    // relative within the verse ("!3"), as the alignments are (SPEC §6.1)
                    target.map(|t| t.strip_prefix(vref.osis().as_str()).filter(|r| r.starts_with('!')).unwrap_or(t).to_string()).unwrap_or_default(),
                    row.get(col::WORD_NUMBER).trim().to_string(),
                    if exception { long.to_string() } else { String::new() },
                ];
                if exception {
                    stats.parsing_exceptions += 1;
                }
                let value = fields.join("\t");
                stats.other_words += 1;
                match vlast {
                    Some(pos) => {
                        let seq = *other_seq.entry(pos).and_modify(|n| *n += 1).or_insert(0);
                        w.add_token_value("bsb.other_words", pos, seq, &value)?;
                    }
                    None => pending_other.push(value),
                }
            }
        }
        // footnotes, the punctuation of rows without English words, and
        // end-of-verse text attach to the last token so far
        let note = strip_html(row.get(col::FOOTNOTE));
        // End text: brackets holding only punctuation (e.g. "[’’]") are
        // editorial markers and not printed; brackets holding words are
        // supplied English words, printed like the rest.
        let end_text: String = {
            let raw = strip_html(row.get(col::END_TEXT));
            let mut out = String::new();
            let mut rest = raw.as_str();
            while let Some(a) = rest.find('[') {
                out.push_str(&rest[..a]);
                let Some(b) = rest[a..].find(']') else { break };
                let inner = &rest[a + 1..a + b];
                if inner.chars().any(char::is_alphanumeric) {
                    out.push('[');
                    out.push_str(inner);
                    out.push(']');
                }
                rest = &rest[a + b + 1..];
            }
            out.push_str(rest);
            out.trim().to_string()
        };
        let end_has_words = end_text.chars().any(char::is_alphanumeric);
        if let Some((pos, after)) = &mut last_tok {
            if n_words == 0 && !tail.trim().is_empty() {
                *after = format!("{}{} ", after.trim_end(), tail.trim());
                w.set_after(*pos, after)?;
            }
            if !note.is_empty() {
                let seq = *footnote_seq.entry(*pos).and_modify(|n| *n += 1).or_insert(0);
                w.add_token_value("footnote", *pos, seq, &note)?;
            }
            if !end_text.is_empty() && !end_has_words {
                *after = format!("{}{end_text} ", after.trim_end());
                w.set_after(*pos, after)?;
            }
        }
        // End text with words: English printed after this row with no
        // Hebrew/Greek counterpart of its own (all supplied)
        if end_has_words {
            let ws: Vec<&str> = end_text.split_whitespace().collect();
            for word in &ws {
                let clean: String = word.chars().filter(|c| !matches!(c, '[' | ']')).collect();
                let end = clean.char_indices().rev().find(|(_, c)| c.is_alphanumeric()).map(|(i, c)| i + c.len_utf8()).unwrap_or(clean.len());
                let (body, punct) = clean.split_at(end);
                if body.is_empty() {
                    continue;
                }
                let after = format!("{punct} ");
                let pos = w.push_token("main", body, &after)?;
                w.add_token_value("bsb.supplied", pos, 0, "1")?;
                for v in pending_other.drain(..) {
                    let seq = *other_seq.entry(pos).and_modify(|n| *n += 1).or_insert(0);
                    w.add_token_value("bsb.other_words", pos, seq, &v)?;
                }
                stats.tokens += 1;
                stats.supplied_tokens += 1;
                stats.end_text_words += 1;
                vfirst.get_or_insert(pos);
                vlast = Some(pos);
                last_tok = Some((pos, after));
            }
        }
    }
    if let Some((_, v)) = cur_verse.take() {
        if !pending_other.is_empty() {
            return Err(Error::Data { line: 0, msg: format!("{} has Hebrew/Greek words but no English word to keep them on", v.osis()) });
        }
        finish_verse(&mut w, &v, vfirst, vlast, &mut stats)?;
    }

    if stats.tokens > 0 {
        w.add_span_attr("lang", 1, stats.tokens as i64, "eng")?;
    }
    w.finish()?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hebrew_paragraph_marks() {
        assert_eq!(bsb_hebrew_norm("אֶחָֽד׃פ"), "אחד");
        assert_eq!(bsb_hebrew_norm("הַמְּגֵפָ֑ה פ"), "המגפה");
        assert_eq!(same("גברס", "גבר"), Some(false));
        assert_eq!(same("סוס", "סוס"), Some(true));
        assert_eq!(same("סו", "סוס"), Some(false)); // trimmed a real final ס
        assert_eq!(same("אמות", "אמת"), None);
    }

    #[test]
    fn verse_alignment_never_guesses() {
        let words = |v: &[(&str, &str)]| -> Vec<VerseWord> { v.iter().enumerate().map(|(key, (n, s))| VerseWord { key, norm: n.to_string(), strongs: s.to_string() }).collect() };
        // another form of the same word; a word only in the source; a moved word
        let src = words(&[("a", "G1"), ("bx", "G2"), ("new", "G9"), ("c", "G3"), ("d", "G4")]);
        let dst = words(&[("d", "G4"), ("a", "G1"), ("by", "G2"), ("c", "G3"), ("other", "G8")]);
        let mut got = align_verse(&src, &dst);
        got.sort();
        assert_eq!(got, [(0, 1, true), (1, 2, false), (3, 3, true), (4, 0, true)]);
        // left over twice: not paired
        let got = align_verse(&words(&[("x", "G1"), ("k", "G2"), ("k", "G2")]), &words(&[("k", "G2"), ("k", "G2"), ("k", "G2"), ("x", "G1")]));
        assert!(got.iter().all(|(s, d, _)| (*s == 0) == (*d == 3)), "{got:?}");
        assert!(shared(&src, &dst) > 0.5);
    }

    /// Each word's transliteration and parsing go on its first English word; a word with
    /// none goes on the English word before it, or the verse's first.
    #[test]
    fn keeps_each_words_own_data() {
        let dir = std::env::temp_dir().join(format!("sheaf-bsb-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tables = dir.join("bsb_tables.tsv");
        let header = "Heb Sort\tGreek Sort\tBSB Sort\tVerse\tLanguage\tWLC / Nestle Base TR RP WH NE NA SBL\tWLC / Nestle Base {TR} ⧼RP⧽ (WH) \u{2329}NE\u{232a} [NA] ‹SBL› [[ECM]]\tTranslit\tParsing\tParsing\tStr Heb\tStr Grk\tVerseId\tHdg\tCrossref\tPar\tSpace\tbegQ\t BSB version \tpnc\tendQ\tfootnotes\tEnd text";
        let row = |c: &[&str]| -> String {
            let mut v: Vec<&str> = vec![""; 23];
            for (i, x) in c.iter().enumerate() {
                v[i] = x;
            }
            v.join("\t")
        };
        let rows = [
            row(&["2", "0", "1", "1", "Hebrew", "אֵ֥ת", "אֵ֥ת", "’êṯ", "DirObjM", "Direct object marker", "853", "", "Genesis 1:1", "", "", "", "", "", " - "]),
            row(&["1", "0", "2", "1", "Hebrew", "בְּרֵאשִׁ֖ית", "בְּרֵאשִׁ֖ית", "bə·rê·šîṯ", "Prep-b | N-fs", "Preposition-b | Noun - feminine singular", "7225", "", "", "", "", "", "", "", " [In] the beginning "]),
            row(&["3", "0", "3", "1", "Hebrew", "אֱלֹהִ֑ים", "אֱלֹהִ֑ים", "’ĕ·lō·hîm", "N-mp", "Noun - masculine plural", "430", "", "", "", "", "", "", "", " God "]),
            row(&["4", "0", "4", "1", "Hebrew", "בָּרָ֣א", "בָּרָ֣א", "bā·rā", "N-mp", "a slip", "1254", "", "", "", "", "", "", "", " vvv "]),
        ];
        std::fs::write(&tables, format!("{header}\n{}\n", rows.join("\n"))).unwrap();
        let out = dir.join("t.sheaf");
        let _ = std::fs::remove_file(&out);
        let st = import(&Source { tables: &tables, revision: "t", msb_nt: None, wlc: None, gnt: None }, &out).unwrap();
        assert_eq!((st.words_kept, st.other_words, st.parsing_exceptions), (2, 2, 1));
        let r = Resource::open(&out).unwrap();
        let tok = |tid: &str| r.pos_of_tid(tid).unwrap();
        let vals = |layer: &str, tid: &str| r.token_values(layer, tok(tid)).unwrap();
        // "[In]" is supplied: the word's data is on "the", its first word that translates it
        assert!(vals("bsb.translit", "Gen.1.1!1").is_empty());
        assert_eq!(vals("bsb.translit", "Gen.1.1!2"), ["bə·rê·šîṯ"]);
        assert_eq!(vals("bsb.parsing", "Gen.1.1!2"), ["Prep-b | N-fs"]);
        assert_eq!(r.meta("layer.bsb.parsing.value.N-mp").unwrap().as_deref(), Some("Noun - masculine plural"));
        // with no aligned resource, the Hebrew itself is kept
        assert_eq!(vals("bsb.original", "Gen.1.1!4"), ["אֱלֹהִ֑ים"]);
        // the untranslated word before any English goes on the verse's first word; "vvv" on the word before it
        assert_eq!(vals("bsb.other_words", "Gen.1.1!1"), ["-\tאֵ֥ת\t’êṯ\tDirObjM\tH853\t\t\t"]);
        assert_eq!(vals("bsb.other_words", "Gen.1.1!4"), ["vvv\tבָּרָ֣א\tbā·rā\tN-mp\tH1254\t\t\ta slip"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn alignment_resyncs() {
        let src: Vec<(usize, String)> = ["a", "b", "x", "c", "d"].iter().enumerate().map(|(i, s)| (i, s.to_string())).collect();
        let dst: Vec<(String, String, bool)> =
            [("t1", "a", true), ("alt", "q", false), ("t2", "b", true), ("t3", "c", true), ("t4", "d", true)].iter().map(|(t, n, m)| (t.to_string(), n.to_string(), *m)).collect();
        let mut st = AlignStats::default();
        let m = align(&src, &dst, 4, &mut st);
        assert_eq!(m.get(&0).map(String::as_str), Some("t1"));
        assert_eq!(m.get(&1).map(String::as_str), Some("t2"));
        assert_eq!(m.get(&3).map(String::as_str), Some("t3"));
        assert_eq!(m.get(&4).map(String::as_str), Some("t4"));
        assert!(!m.contains_key(&2));
    }
}
