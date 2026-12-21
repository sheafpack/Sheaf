//! Importers for STEPBible data (<https://github.com/STEPBible/STEPBible-Data>,
//! Tyndale House Cambridge / STEPBible.org, CC BY 4.0).
//!
//! Currently: TAGNT (Translators Amalgamated Greek NT).
//!
//! ## TAGNT mapping
//! - The main stream is the text of one chosen edition (default `SBL`, the SBL
//!   Greek New Testament). Words found only in other editions go to the `alt`
//!   stream at their position in the text.
//! - Every word carries the editions that contain it in the `editions` layer,
//!   so an app can reconstruct e.g. the Textus Receptus word list.
//! - Verses are numbered as in TAGNT (NRSV versification, scheme
//!   `bible.nrsv`). KJV (`[..]`) and NA (`(..)`) numbers become mapping rows.
//!   TAGNT's `{..}` "other editions" placements (e.g. the Romans doxology at
//!   14:24 in TR/Byz) are kept as raw data, not mapped.
//! - A verse that the chosen edition omits (e.g. Mat 17:21 in SBL) still
//!   exists. It has no main-stream tokens, only `alt` tokens.
//!
//! STEPBible asks for a visible note of changes made to their data. Ours:
//! words are split into text and trailing punctuation; ¶ becomes a paragraph
//! mark; Strong's numbers are additionally normalised (`G0976` -> `G976`).

pub mod lexicon;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sheaf_core::{LayerDef, LayerKind, Writer};
use sheaf_refs::{VerseRef, book};

pub const SCHEME: &str = "bible.nrsv";
pub const KJV: &str = "bible.kjv";
pub const NA: &str = "bible.na28";
pub(crate) const ATTRIBUTION: &str = "Data created by www.STEPBible.org based on work at Tyndale House Cambridge (CC BY 4.0), https://STEPBible.github.io/STEPBible-Data";
pub const CHANGES_NOTE: &str = "Changes by the Sheaf importer: each word split into text and trailing punctuation; the paragraph sign (¶) recorded as a paragraph layer; Strong's numbers also given without zero padding or disambiguation letters (layer 'strongs'), with the original dStrong in 'strongs.step'; edition markers such as 'TR»1' recorded as edition 'TR' plus the raw marker.";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Core(#[from] sheaf_core::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{file}:{line}: {msg}")]
    Data { file: PathBuf, line: usize, msg: String },
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Default)]
pub struct Stats {
    pub books: usize,
    pub verses: usize,
    pub main_tokens: usize,
    pub alt_tokens: usize,
    pub verses_without_main: usize,
    pub ref_map_rows: usize,
}

pub struct TagntSource<'a> {
    /// The TAGNT files, in canonical order (Mat-Jhn, then Act-Rev).
    pub files: &'a [PathBuf],
    /// STEPBible-Data commit the files come from.
    pub revision: &'a str,
    /// Edition code whose words form the main stream, e.g. "NA28".
    ///
    /// Caution: TAGNT omits `SBL` from double-bracketed passages that the
    /// SBLGNT prints (Mark 16:9-20, John 7:53-8:11, Rom 16:25-27), so `SBL`
    /// as the main edition leaves those verses empty.
    pub main_edition: &'a str,
}

pub use sheaf_core::text::greek_norm;

/// "G0976" / "G2424G" -> "G976" / "G2424".
pub fn norm_strongs(s: &str) -> Option<String> {
    let s = s.trim();
    let (prefix, rest) = s.split_at_checked(1)?;
    if prefix != "G" && prefix != "H" {
        return None;
    }
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let n: u32 = digits.parse().ok()?;
    Some(format!("{prefix}{n}"))
}

/// Split "λόγος," into ("λόγος", ",") and "Ἐν" into ("Ἐν", "").
/// Trailing characters that are neither letters nor combining marks are
/// punctuation.
pub fn split_punct(word: &str) -> (&str, &str) {
    let is_word_char = |c: char| c.is_alphabetic() || ('\u{0300}'..='\u{036F}').contains(&c) || c == '\u{2019}' || c == '\'';
    let end = word.char_indices().rev().find(|(_, c)| is_word_char(*c)).map(|(i, c)| i + c.len_utf8()).unwrap_or(0);
    (&word[..end], &word[end..])
}

/// Word-level versification correspondences, reduced to verse mapping rows.
///
/// A row is `full` only when the two verses correspond exactly: every word of
/// the source verse goes to the target, and the target receives words from
/// no other source verse. Otherwise `partial`. Identity correspondences that
/// are complete are left to the scheme's identity default.
#[derive(Default)]
struct RefMaps {
    /// (scheme, source osis) -> target osis -> word count
    words: BTreeMap<(&'static str, String), BTreeMap<String, usize>>,
}

impl RefMaps {
    fn add(&mut self, scheme: &'static str, src: VerseRef, dst: VerseRef) {
        *self.words.entry((scheme, src.osis())).or_default().entry(dst.osis()).or_default() += 1;
    }

    fn write(&self, w: &mut Writer) -> Result<usize> {
        // how many distinct source verses feed each target
        let mut sources_per_target: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        for ((scheme, _), targets) in &self.words {
            for t in targets.keys() {
                *sources_per_target.entry((scheme, t.as_str())).or_default() += 1;
            }
        }
        let mut n = 0;
        for ((scheme, src), targets) in &self.words {
            let exact = |t: &str| targets.len() == 1 && sources_per_target[&(*scheme, t)] == 1;
            for t in targets.keys() {
                if t == src && exact(t) {
                    continue; // plain identity: covered by the identity default
                }
                let kind = if exact(t) { "full" } else { "partial" };
                w.add_ref_map(SCHEME, src, scheme, t, kind)?;
                n += 1;
            }
        }
        Ok(n)
    }
}

/// Contiguous runs of tokens per edition, written as `editions` spans.
#[derive(Default)]
struct EditionRuns {
    open: BTreeMap<String, (i64, i64)>,
}

impl EditionRuns {
    fn push(&mut self, w: &mut Writer, pos: i64, editions: &[String]) -> Result<()> {
        // close runs of editions that don't contain this token
        let closed: Vec<String> = self.open.keys().filter(|e| !editions.contains(e)).cloned().collect();
        for e in closed {
            let (first, last) = self.open.remove(&e).unwrap();
            w.add_span_attr("editions", first, last, &e)?;
        }
        for e in editions {
            self.open.entry(e.clone()).and_modify(|r| r.1 = pos).or_insert((pos, pos));
        }
        Ok(())
    }

    fn finish(&mut self, w: &mut Writer) -> Result<()> {
        for (e, (first, last)) in std::mem::take(&mut self.open) {
            w.add_span_attr("editions", first, last, &e)?;
        }
        Ok(())
    }
}

/// One parsed TAGNT word line.
#[derive(Debug, Clone)]
struct Line {
    source_id: String,
    verse: VerseRef,
    kjv: Option<(u32, u32)>,
    na: Option<(u32, u32)>,
    other: Option<String>,
    word_type: String,
    greek: String,
    translit: String,
    gloss: String,
    /// (dStrong, grammar) pairs; several for crasis forms
    parts: Vec<(String, String)>,
    lemma: String,
    editions: Vec<String>,
    edition_markers: Vec<String>,
}

fn parse_cv(s: &str) -> Option<(u32, u32)> {
    let (c, v) = s.split_once('.')?;
    Some((c.parse().ok()?, v.parse().ok()?))
}

fn parse_line(raw: &str, file: &Path, lineno: usize) -> Result<Option<Line>> {
    let err = |msg: String| Error::Data { file: file.into(), line: lineno, msg };
    let cols: Vec<&str> = raw.split('\t').collect();
    let Some((head, word_type)) = cols[0].split_once('=') else { return Ok(None) };
    let Some((r, _)) = head.split_once('#') else { return Ok(None) };
    let Some((b, rest)) = r.split_once('.') else { return Ok(None) };
    let Some(bk) = book(b) else { return Ok(None) };
    if !rest.starts_with(|c: char| c.is_ascii_digit()) {
        return Ok(None);
    }
    // "2.11[2.10](..){..}": NRSV c.v followed by optional bracketed alternatives
    let base_end = rest.find(['[', '(', '{']).unwrap_or(rest.len());
    let (c, v) = parse_cv(&rest[..base_end]).ok_or_else(|| err(format!("bad reference {r:?}")))?;
    let between = |open: char, close: char| -> Option<&str> {
        let a = rest.find(open)?;
        let b = rest[a..].find(close)?;
        Some(&rest[a + 1..a + b])
    };
    let kjv = between('[', ']').map(|s| parse_cv(s).ok_or_else(|| err(format!("bad KJV ref in {r:?}")))).transpose()?;
    let na = between('(', ')').map(|s| parse_cv(s).ok_or_else(|| err(format!("bad NA ref in {r:?}")))).transpose()?;
    let other = between('{', '}').map(str::to_string);
    let get = |i: usize| cols.get(i).copied().unwrap_or("").trim();

    let greek_col = get(1);
    let (greek, translit) = match greek_col.split_once(" (") {
        Some((g, t)) => (g.trim(), t.trim().trim_end_matches(')')),
        None => (greek_col, ""),
    };
    if greek.is_empty() {
        return Err(err("empty Greek word".into()));
    }
    let parts: Vec<(String, String)> = get(3)
        .split(" + ")
        .filter(|p| !p.trim().is_empty())
        .map(|p| match p.split_once('=') {
            Some((s, g)) => (s.trim().to_string(), g.trim().to_string()),
            None => (p.trim().to_string(), String::new()),
        })
        .collect();
    if parts.is_empty() {
        return Err(err("no Strong's/grammar".into()));
    }
    let lemma = get(4).split_once('=').map(|(l, _)| l.trim()).unwrap_or("").to_string();
    let mut editions = Vec::new();
    let mut edition_markers = Vec::new();
    for e in get(5).split('+').map(str::trim).filter(|e| !e.is_empty()) {
        let code: String = e.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        if code.is_empty() {
            return Err(err(format!("bad edition entry {e:?}")));
        }
        if code != e {
            edition_markers.push(e.to_string());
        }
        if !editions.contains(&code) {
            editions.push(code);
        }
    }
    if editions.is_empty() {
        return Err(err("word with no editions".into()));
    }
    Ok(Some(Line {
        source_id: r.to_string() + "#" + head.split_once('#').map(|(_, n)| n).unwrap_or(""),
        verse: VerseRef { book: bk, chapter: c, verse: v },
        kjv,
        na,
        other,
        word_type: word_type.trim().to_string(),
        greek: greek.to_string(),
        translit: translit.to_string(),
        gloss: get(2).to_string(),
        parts,
        lemma,
        editions,
        edition_markers,
    }))
}

pub fn import_tagnt(src: &TagntSource<'_>, out: &Path) -> Result<Stats> {
    let mut w = Writer::create(out)?;
    let title = format!("Greek New Testament ({} text) with all major editions, STEPBible TAGNT", src.main_edition);
    let meta: Vec<(&str, String)> = vec![
        ("resource.id", format!("org.stepbible.tagnt.{}", src.main_edition.to_lowercase())),
        ("resource.version", format!("stepbible.{}", &src.revision[..src.revision.len().min(12)])),
        ("resource.title", title),
        ("resource.profile", "bible".into()),
        ("resource.language", "grc".into()),
        ("resource.versification", SCHEME.into()),
        ("license.spdx", "CC-BY-4.0".into()),
        ("license.attribution", ATTRIBUTION.into()),
        ("license.changes", CHANGES_NOTE.into()),
        ("license.notes", "English glosses based on the Berean Study Bible (public domain since 2023). Spellings follow NA28 where available, as published by STEPBible; review before commercial redistribution (PLAN.md open questions).".into()),
        ("license.permitted_uses", "display,redistribute,modify,commercial,ai-ingest".into()),
        ("provenance.source", "https://github.com/STEPBible/STEPBible-Data (Translators Amalgamated OT+NT/TAGNT)".into()),
        ("provenance.revision", src.revision.into()),
        ("provenance.converter", concat!("sheaf-import-stepbible ", env!("CARGO_PKG_VERSION")).into()),
        ("text.direction", "ltr".into()),
        ("text.normalization", "source".into()),
        ("text.main_edition", src.main_edition.into()),
        ("refmap.bible.nrsv.bible.kjv.default", "identity".into()),
        ("refmap.bible.nrsv.bible.na28.default", "identity".into()),
    ];
    for (k, v) in &meta {
        w.set_meta(k, v)?;
    }
    w.add_scheme(SCHEME, "bible", "NRSV versification (as used by TAGNT)")?;
    w.add_scheme(KJV, "bible", "King James Version versification")?;
    w.add_scheme(NA, "bible", "Nestle-Aland 28 versification")?;
    w.add_stream("main", "", &format!("Running text of the {} edition", src.main_edition))?;
    w.add_stream("alt", "a", "Words found only in other editions, at their position in the text")?;
    let step = Some("CC-BY-4.0");
    type Decl<'a> = (&'a str, LayerKind, bool, Option<&'a str>, &'a str, Option<&'a str>);
    let layers: &[Decl<'_>] = &[
        ("strongs", LayerKind::TokenCol, true, Some("strongs"), "Strong's numbers (G/H prefix, no padding), one per part of a crasis form", None),
        ("strongs.step", LayerKind::TokenCol, false, Some("step-dstrong"), "STEPBible disambiguated Strong's (dStrong) as published", step),
        ("morph.tagnt", LayerKind::TokenCol, true, Some("robinson-tagnt"), "Grammar code as published (Robinson-style, Tauber + Tyndale)", step),
        ("lemma", LayerKind::TokenCol, true, Some("greek-lemma"), "Dictionary form", step),
        ("editions", LayerKind::SpanAttr, true, Some("tagnt-edition"), "Runs of tokens contained in an edition: NA28 NA27 Tyn SBL WH Treg TR Byz (and KJV-only markers); one span per run per edition", step),
        ("tagnt.type", LayerKind::TokenCol, false, None, "TAGNT word type, e.g. NKO, K, N(k)O", step),
        ("paragraph", LayerKind::TokenAttr, false, None, "Paragraph break after this token ('p')", None),
        ("gloss.en", LayerKind::TokenCol, false, None, "English gloss in context (based on the Berean Study Bible)", step),
        ("translit", LayerKind::TokenCol, false, None, "Transliteration", step),
        ("editions.markers", LayerKind::TokenData, false, None, "Raw edition markers for word-order differences, e.g. TR»1", step),
        ("source.id", LayerKind::TokenCol, false, None, "TAGNT reference#word", step),
        ("tagnt.other_ref", LayerKind::TokenData, false, None, "TAGNT {..} reference used by other editions", step),
        ("lang", LayerKind::SpanAttr, false, Some("iso639-3"), "Language runs", None),
    ];
    for (id, kind, search, vs, desc, lic) in layers {
        w.add_layer(&LayerDef { id, kind: *kind, search: *search, value_scheme: *vs, description: desc, license: *lic, attribution: lic.map(|_| ATTRIBUTION) })?;
    }

    let mut stats = Stats::default();
    let mut books_seen: Vec<&'static str> = Vec::new();
    let mut cur: Option<(VerseRef, Vec<Line>)> = None;

    let mut runs = EditionRuns::default();
    let mut maps = RefMaps::default();
    let flush = |w: &mut Writer, verse: VerseRef, lines: Vec<Line>, stats: &mut Stats, runs: &mut EditionRuns, maps: &mut RefMaps| -> Result<()> {
        let mut n_main = 0u32;
        let (mut vfirst, mut vlast) = (None, None);
        for l in &lines {
            let in_main = l.editions.iter().any(|e| e == src.main_edition);
            let (text, punct) = split_punct(&l.greek);
            let paragraph = punct.contains('¶');
            let punct: String = punct.chars().filter(|c| *c != '¶').collect::<String>().trim().to_string();
            let after = format!("{punct} ");
            let stream = if in_main {
                n_main += 1;
                "main"
            } else {
                "alt"
            };
            let text = if text.is_empty() { l.greek.as_str() } else { text };
            let pos = w.push_token(stream, text, &after)?;
            vfirst.get_or_insert(pos);
            vlast = Some(pos);
            if in_main {
                stats.main_tokens += 1;
            } else {
                stats.alt_tokens += 1;
            }
            let mut seq = 0;
            for (i, (ds, gram)) in l.parts.iter().enumerate() {
                if let Some(s) = norm_strongs(ds) {
                    w.add_token_value("strongs", pos, seq, &s)?;
                    seq += 1;
                }
                w.add_token_value("strongs.step", pos, i as i64, ds)?;
                if !gram.is_empty() {
                    w.add_token_value("morph.tagnt", pos, i as i64, gram)?;
                }
            }
            if !l.lemma.is_empty() {
                w.add_token_value("lemma", pos, 0, &l.lemma)?;
            }
            runs.push(w, pos, &l.editions)?;
            for (i, m) in l.edition_markers.iter().enumerate() {
                w.add_token_value("editions.markers", pos, i as i64, m)?;
            }
            w.add_token_value("tagnt.type", pos, 0, &l.word_type)?;
            if paragraph {
                w.add_token_value("paragraph", pos, 0, "p")?;
            }
            if !l.gloss.is_empty() {
                w.add_token_value("gloss.en", pos, 0, &l.gloss)?;
            }
            if !l.translit.is_empty() {
                w.add_token_value("translit", pos, 0, &l.translit)?;
            }
            w.add_token_value("source.id", pos, 0, &l.source_id)?;
            if let Some(o) = &l.other {
                w.add_token_value("tagnt.other_ref", pos, 0, o)?;
            }
        }
        let (Some(f), Some(la)) = (vfirst, vlast) else {
            return Err(Error::Invalid(format!("verse {} has no words", verse.osis())));
        };
        w.add_verse(SCHEME, &verse, f, la)?;
        stats.verses += 1;
        if n_main == 0 {
            stats.verses_without_main += 1;
        }
        // versification: record which target verses this verse's words go to
        for (scheme, pick) in [(KJV, (|l: &Line| l.kjv) as fn(&Line) -> Option<(u32, u32)>), (NA, |l: &Line| l.na)] {
            for l in &lines {
                let (c, v) = pick(l).unwrap_or((verse.chapter, verse.verse));
                maps.add(scheme, verse, VerseRef { book: verse.book, chapter: c, verse: v });
            }
        }
        Ok(())
    };

    for file in src.files {
        let text = std::fs::read_to_string(file)?;
        for (i, raw) in text.lines().enumerate() {
            let Some(line) = parse_line(raw, file, i + 1)? else { continue };
            if !books_seen.contains(&line.verse.book.osis) {
                books_seen.push(line.verse.book.osis);
            }
            match &mut cur {
                Some((v, lines)) if *v == line.verse => lines.push(line),
                _ => {
                    if let Some((v, lines)) = cur.take() {
                        flush(&mut w, v, lines, &mut stats, &mut runs, &mut maps)?;
                    }
                    cur = Some((line.verse, vec![line]));
                }
            }
        }
    }
    if let Some((v, lines)) = cur.take() {
        flush(&mut w, v, lines, &mut stats, &mut runs, &mut maps)?;
    }
    runs.finish(&mut w)?;
    stats.ref_map_rows = maps.write(&mut w)?;
    stats.books = books_seen.len();
    let expected: Vec<&str> = sheaf_refs::BOOKS[39..sheaf_refs::PROTESTANT_BOOKS].iter().map(|b| b.osis).collect();
    if books_seen != expected {
        return Err(Error::Invalid(format!("expected the 27 NT books in order, found {books_seen:?}")));
    }
    // the whole NT is Greek: one language run over all tokens (pos starts at 1)
    let total = (stats.main_tokens + stats.alt_tokens) as i64;
    w.add_span_attr("lang", 1, total, "grc")?;
    w.finish()?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greek_normalisation() {
        assert_eq!(greek_norm("Λόγος"), "λογοσ");
        assert_eq!(greek_norm("ἀρχῇ"), "αρχη");
        assert_eq!(greek_norm("Ἰησοῦ"), "ιησου");
    }

    #[test]
    fn punctuation_split() {
        assert_eq!(split_punct("λόγος,"), ("λόγος", ","));
        assert_eq!(split_punct("ἐγείρεται.¶"), ("ἐγείρεται", ".¶"));
        assert_eq!(split_punct("Ἐν"), ("Ἐν", ""));
        assert_eq!(split_punct("δ’"), ("δ’", ""));
    }

    #[test]
    fn strongs() {
        assert_eq!(norm_strongs("G0976").as_deref(), Some("G976"));
        assert_eq!(norm_strongs("G2424G").as_deref(), Some("G2424"));
        assert_eq!(norm_strongs("H1732").as_deref(), Some("H1732"));
        assert_eq!(norm_strongs("X1"), None);
    }

    #[test]
    fn parses_word_line() {
        let raw = "Rom.16.25{14.24}#01=NKO\tΤῷ (Tō)\tTo [the One]\tG3588=T-DSM\tὁ=the/this/who\tNA28+NA27+Tyn+WH+Treg+TR+Byz«14.24\t";
        let l = parse_line(raw, Path::new("t"), 1).unwrap().unwrap();
        assert_eq!(l.verse.osis(), "Rom.16.25");
        assert_eq!(l.other.as_deref(), Some("14.24"));
        assert!(l.editions.contains(&"Byz".to_string()));
        assert!(!l.editions.contains(&"SBL".to_string()));
        assert_eq!(l.edition_markers, vec!["Byz«14.24"]);
        let raw = "Act.2.11[2.10]#03=NKO\tκἀγὼ (kagō)\tand I\tG2532=CONJ + G1473=P-1NS\tκἀγώ=and I\tNA28+SBL\t";
        let l = parse_line(raw, Path::new("t"), 1).unwrap().unwrap();
        assert_eq!(l.kjv, Some((2, 10)));
        assert_eq!(l.parts.len(), 2);
    }
}
