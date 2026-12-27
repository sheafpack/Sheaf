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
//! - Every column is kept (D44): glosses, variants, sub-meanings, conjoined
//!   words, Strong's instances and alternatives, variant notes. The verse
//!   lines (`# Mat.1.1`, `#_Translation`, `#_Word=Grammar`, `#_Significant
//!   variant`) are matched to the words, and kept where they say more. The
//!   Spanish glosses only with `TagntSource::spanish`: their licence through
//!   OpenGNT isn't stated.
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
pub const CHANGES_NOTE: &str = "Changes by the Sheaf importer: each word split into text and trailing punctuation; the paragraph sign (¶) recorded as a paragraph layer; Strong's numbers also given without zero padding or disambiguation letters (layer 'strongs'), with the original dStrong in 'strongs.step'; edition markers such as 'TR»1' recorded as edition 'TR' plus the raw marker; the verse lines' Word=Grammar and translation kept only for words where they differ from the word's own line ('tagnt.word_grammar', 'tagnt.translation'); a conjoined-word link kept only where it points to another word; each verse line's significant variants kept on the first word of its line ('tagnt.significant_variants').";
pub(crate) const OPENGNT_ATTRIBUTION: &str = "Context-sensitive glosses (and Spanish glosses) based on the Open Greek New Testament Project by Eliran Wong, https://github.com/eliranwong/OpenGNT (CC BY-SA 4.0), as adapted by STEPBible.org; data created by www.STEPBible.org based on work at Tyndale House Cambridge, https://STEPBible.github.io/STEPBible-Data";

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
    /// words whose verse line gives a Word=Grammar other than their column 3
    pub word_grammar_differs: usize,
    /// words whose verse line gives a translation other than their column 2
    pub translation_differs: usize,
    /// verses whose verse-line words are in another order than their word lines
    pub verse_lines_reordered: usize,
    /// words a verse line gives twice, to split their translation
    pub verse_line_repeats: usize,
    /// Spanish glosses read but left out (`TagntSource::spanish` off)
    pub spanish_left_out: usize,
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
    /// Keep the Spanish glosses (column 8, `gloss.es`). Off by default: they
    /// come through OpenGNT from E. Barrientos's Spanish interlinear, whose own
    /// licence isn't stated (D15), so they aren't published until it is.
    pub spanish: bool,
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
    /// the word's own number in its verse, as in `Mat.1.1#03`
    number: String,
    /// column 3 as published, compared with the verse line's Word=Grammar
    strongs_grammar: String,
    /// the gloss of column 4, after the dictionary form
    lemma_gloss: String,
    meaning_variants: String,
    spelling_variants: String,
    spanish: String,
    sub_meaning: String,
    conjoin: String,
    instance: String,
    alt_strongs: String,
    variant_note: String,
}

/// One word of a verse line: `# Mat.1.1` (the Greek), `#_Translation` and
/// `#_Word=Grammar`, in the same column.
#[derive(Debug, Default, Clone)]
struct VerseWord {
    greek: String,
    translation: String,
    word_grammar: String,
    /// on a group's first word: the group's significant variants
    significant: Vec<String>,
}

/// The verse lines, keyed by the verse (NRSV numbering) their groups belong to,
/// each verse's groups joined in order.
fn read_verse_lines(text: &str, file: &Path) -> Result<BTreeMap<String, Vec<VerseWord>>> {
    let mut out: BTreeMap<String, Vec<VerseWord>> = BTreeMap::new();
    // the verse and the first word of the group being read
    let mut cur: Option<(String, usize, usize)> = None;
    for (i, raw) in text.lines().enumerate() {
        let err = |msg: String| Error::Data { file: file.into(), line: i + 1, msg };
        let cols: Vec<&str> = raw.split('\t').collect();
        let head = cols[0];
        let cells = || cols[1..].iter().map(|c| c.trim());
        if let Some(rest) = head.strip_prefix("#_Translation") {
            if !rest.trim().is_empty() {
                return Err(err(format!("unexpected {head:?}")));
            }
            let Some((v, first, n)) = &cur else { return Err(err("a translation line with no verse line before it".into())) };
            let words = out.get_mut(v).expect("group's verse");
            for (k, c) in cells().take(*n).enumerate() {
                words[first + k].translation = c.to_string();
            }
        } else if head.starts_with("#_Word=Grammar") {
            let Some((v, first, n)) = &cur else { return Err(err("a Word=Grammar line with no verse line before it".into())) };
            let words = out.get_mut(v).expect("group's verse");
            for (k, c) in cells().take(*n).enumerate() {
                words[first + k].word_grammar = c.to_string();
            }
        } else if head.starts_with("#_Significant variant") {
            let Some((v, first, _)) = &cur else { return Err(err("a significant-variant line with no verse line before it".into())) };
            let words = out.get_mut(v).expect("group's verse");
            words[*first].significant = cells().filter(|c| !c.is_empty()).map(str::to_string).collect();
        } else if let Some(r) = head.strip_prefix("# ").or_else(|| head.strip_prefix("#_")) {
            let r = r.trim();
            let end = r.find(['[', '(', '{', ' ']).unwrap_or(r.len());
            let base = &r[..end];
            let Some((b, cv)) = base.split_once('.') else { continue };
            let (Some(bk), Some((c, v))) = (book(b), parse_cv(cv)) else { continue };
            let key = VerseRef { book: bk, chapter: c, verse: v }.osis();
            let greek: Vec<&str> = cells().take_while(|c| !c.is_empty()).collect();
            if greek.is_empty() {
                return Err(err(format!("verse line {r:?} with no words")));
            }
            let words = out.entry(key.clone()).or_default();
            let first = words.len();
            words.extend(greek.iter().map(|g| VerseWord { greek: g.to_string(), ..Default::default() }));
            cur = Some((key, first, greek.len()));
        }
    }
    Ok(out)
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
    if let Some(extra) = cols.iter().skip(14).find(|c| !c.trim().is_empty()) {
        return Err(err(format!("a column after Variant notes is filled ({extra:?}): a newer TAGNT; teach the importer what it holds")));
    }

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
    let (lemma, lemma_gloss) = match get(4).split_once('=') {
        Some((l, g)) => (l.trim().to_string(), g.trim().to_string()),
        None => (String::new(), String::new()),
    };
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
        number: head.split_once('#').map(|(_, n)| n).unwrap_or("").to_string(),
        strongs_grammar: get(3).to_string(),
        lemma_gloss,
        meaning_variants: get(6).to_string(),
        spelling_variants: get(7).to_string(),
        spanish: get(8).to_string(),
        sub_meaning: get(9).to_string(),
        conjoin: get(10).to_string(),
        instance: get(11).to_string(),
        alt_strongs: get(12).to_string(),
        variant_note: get(13).to_string(),
    }))
}

/// The verse-line word for each word line of a verse: in order, or, where a
/// verse's lines are in another order (a verse the KJV divides elsewhere), by
/// the Greek. Every word must have exactly one.
fn match_verse_words(verse: &VerseRef, lines: &[Line], mut words: Vec<VerseWord>, stats: &mut Stats) -> Result<Vec<VerseWord>> {
    let bad = |msg: String| Error::Invalid(format!("{}: {msg}", verse.osis()));
    // A verse line may give a word twice, to split its translation (Rev 19:10
    // ἐχόντων "are" "holding"): one word, its translations joined.
    while words.len() > lines.len() {
        let count = |g: &str| lines.iter().filter(|l| l.greek == g).count();
        let Some(i) = (0..words.len() - 1).find(|&i| {
            let (a, b) = (&words[i], &words[i + 1]);
            a.greek == b.greek && a.word_grammar == b.word_grammar && words.iter().filter(|w| w.greek == a.greek).count() > count(&a.greek)
        }) else {
            break;
        };
        let next = words.remove(i + 1);
        let w = &mut words[i];
        w.translation = format!("{} {}", w.translation, next.translation).trim().to_string();
        stats.verse_line_repeats += 1;
    }
    if words.len() != lines.len() {
        return Err(bad(format!("{} words in the verse lines, {} word lines", words.len(), lines.len())));
    }
    if lines.iter().zip(&words).all(|(l, w)| l.greek == w.greek) {
        return Ok(words);
    }
    stats.verse_lines_reordered += 1;
    let mut words: Vec<Option<VerseWord>> = words.into_iter().map(Some).collect();
    lines
        .iter()
        .map(|l| {
            let k = words.iter().position(|w| w.as_ref().is_some_and(|w| w.greek == l.greek)).ok_or_else(|| bad(format!("word {} ({}) is in no verse line", l.number, l.greek)))?;
            Ok(words[k].take().expect("found"))
        })
        .collect()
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
        ("license.notes", format!("English glosses based on the Berean Study Bible (public domain since 2023). Spellings follow NA28 where available, as published by STEPBible; review before commercial redistribution (PLAN.md open questions). The sub-meanings (layer 'tagnt.sense') are based on OpenGNT's context-sensitive glosses and carry its licence, CC BY-SA 4.0. {}", if src.spanish { "The Spanish glosses ('gloss.es') come through OpenGNT from E. Barrientos's Spanish interlinear; their own licence isn't stated." } else { "TAGNT's Spanish glosses are left out: they come through OpenGNT from E. Barrientos's Spanish interlinear, whose own licence isn't stated." })),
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
        ("lemma.gloss", LayerKind::TokenCol, false, None, "Gloss of the dictionary form, as published with it (from TBESG)", step),
        ("tagnt.meaning_variants", LayerKind::TokenData, false, None, "Variants that change the meaning, as published: editions or manuscripts, their reading and its translation", step),
        ("tagnt.spelling_variants", LayerKind::TokenData, false, None, "Spelling variants, as published: editions and their spelling", step),
        ("tagnt.sense", LayerKind::TokenCol, false, None, "Sub-meaning in context, as published: a context-sensitive gloss, then (after ») the meaning it belongs to, and (after |) for people and places their TIPNR name, name@first reference", Some("CC-BY-SA-4.0")),
        ("tagnt.conjoin", LayerKind::TokenData, false, None, "Conjoined word, as published: the word this one is grammatically joined to, before it («) or after it (»), e.g. #01»04:G3056; only where it isn't the word itself", step),
        ("strongs.instance", LayerKind::TokenCol, false, None, "Simple Strong's number and instance in the verse, as published (G5207_A for the first, _B the second; lower case: a word some tagged Bibles may not have)", step),
        ("strongs.alt", LayerKind::TokenAttr, false, None, "Other ways to tag the word with Strong's numbers, as published", step),
        ("tagnt.variant_note", LayerKind::TokenData, false, None, "Variant note, as published: v a variant, ^ extra text (traditional, older, a few), on the last word it concerns", step),
        ("tagnt.word_grammar", LayerKind::TokenAttr, false, None, "The verse line's Word=Grammar entry, where it differs from the word's own (it adds related numbers, e.g. H1732|G1138«G1138=N-GSM-P)", step),
        ("tagnt.significant_variants", LayerKind::TokenData, false, None, "A verse line's significant variants, as published (Greek, its translation with its marks, grammar), on the first word of that line", step),
        ("tagnt.translation", LayerKind::TokenData, false, None, "The verse line's translation of the word, where it differs from 'gloss.en' (with its marks ₊ ˍ ₓ for words joined, moved or left out in translation)", step),
    ];
    let spanish: Decl<'_> = ("gloss.es", LayerKind::TokenCol, false, None, "Spanish gloss in context (OpenGNT, from E. Barrientos's Spanish interlinear)", Some("CC-BY-SA-4.0"));
    for (id, kind, search, vs, desc, lic) in layers.iter().chain(src.spanish.then_some(&spanish)) {
        let attribution = lic.map(|l| if l == "CC-BY-SA-4.0" { OPENGNT_ATTRIBUTION } else { ATTRIBUTION });
        w.add_layer(&LayerDef { id, kind: *kind, search: *search, value_scheme: *vs, description: desc, license: *lic, attribution })?;
    }

    let mut stats = Stats::default();
    let mut books_seen: Vec<&'static str> = Vec::new();
    let mut cur: Option<(VerseRef, Vec<Line>)> = None;

    let mut runs = EditionRuns::default();
    let mut maps = RefMaps::default();
    let mut verse_lines = BTreeMap::new();
    let texts: Vec<String> = src.files.iter().map(std::fs::read_to_string).collect::<std::io::Result<_>>()?;
    for (file, text) in src.files.iter().zip(&texts) {
        for (k, v) in read_verse_lines(text, file)? {
            if verse_lines.insert(k.clone(), v).is_some() {
                return Err(Error::Invalid(format!("verse lines for {k} in two files")));
            }
        }
    }
    let flush = |w: &mut Writer, verse: VerseRef, lines: Vec<Line>, stats: &mut Stats, runs: &mut EditionRuns, maps: &mut RefMaps, verse_lines: &mut BTreeMap<String, Vec<VerseWord>>| -> Result<()> {
        let mut n_main = 0u32;
        let (mut vfirst, mut vlast) = (None, None);
        let words = verse_lines.remove(&verse.osis()).ok_or_else(|| Error::Invalid(format!("{} has no verse line", verse.osis())))?;
        let words = match_verse_words(&verse, &lines, words, stats)?;
        for (l, vw) in lines.iter().zip(&words) {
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
            let own = format!("#{}", l.number);
            for (layer, value) in [
                ("lemma.gloss", l.lemma_gloss.as_str()),
                ("tagnt.meaning_variants", l.meaning_variants.as_str()),
                ("tagnt.spelling_variants", l.spelling_variants.as_str()),
                ("tagnt.sense", l.sub_meaning.as_str()),
                ("tagnt.conjoin", if l.conjoin == own { "" } else { l.conjoin.as_str() }),
                ("strongs.instance", l.instance.as_str()),
                ("strongs.alt", l.alt_strongs.as_str()),
                ("tagnt.variant_note", l.variant_note.as_str()),
            ] {
                if !value.is_empty() {
                    w.add_token_value(layer, pos, 0, value)?;
                }
            }
            if !l.spanish.is_empty() {
                if src.spanish {
                    w.add_token_value("gloss.es", pos, 0, &l.spanish)?;
                } else {
                    stats.spanish_left_out += 1;
                }
            }
            for (i, v) in vw.significant.iter().enumerate() {
                w.add_token_value("tagnt.significant_variants", pos, i as i64, v)?;
            }
            if vw.word_grammar != l.strongs_grammar {
                w.add_token_value("tagnt.word_grammar", pos, 0, &vw.word_grammar)?;
                stats.word_grammar_differs += 1;
            }
            if vw.translation != l.gloss {
                w.add_token_value("tagnt.translation", pos, 0, &vw.translation)?;
                stats.translation_differs += 1;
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

    for (file, text) in src.files.iter().zip(&texts) {
        for (i, raw) in text.lines().enumerate() {
            let Some(line) = parse_line(raw, file, i + 1)? else { continue };
            if !books_seen.contains(&line.verse.book.osis) {
                books_seen.push(line.verse.book.osis);
            }
            match &mut cur {
                Some((v, lines)) if *v == line.verse => lines.push(line),
                _ => {
                    if let Some((v, lines)) = cur.take() {
                        flush(&mut w, v, lines, &mut stats, &mut runs, &mut maps, &mut verse_lines)?;
                    }
                    cur = Some((line.verse, vec![line]));
                }
            }
        }
    }
    if let Some((v, lines)) = cur.take() {
        flush(&mut w, v, lines, &mut stats, &mut runs, &mut maps, &mut verse_lines)?;
    }
    if let Some(k) = verse_lines.keys().next() {
        return Err(Error::Invalid(format!("verse lines for {k} (and {} more) with no words", verse_lines.len() - 1)));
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
    fn verse_lines_join_and_match_their_words() {
        let text = "# Rev.19.10\tτῶν \tἐχόντων \tἐχόντων \t\t\n\
#_Translation\twho\tare \tholding\t\t\n\
#_Word=Grammar\tG3588=T-GPM\tG2192=V-PAP-GPM\tG2192=V-PAP-GPM\t\n\
#_Significant variant\tτῶν (ˍˍwho) - G3588=T-GPM\t\t\n\
#_Rev.19.10\tμαρτυρίαν \t\n\
#_Translation\ttestimony\t\n\
#_Word=Grammar\tH0001|G3141«G3141=N-ASF\t\n";
        let mut vl = read_verse_lines(text, Path::new("t")).unwrap();
        let words = vl.remove("Rev.19.10").unwrap();
        assert_eq!(words.len(), 4);
        assert_eq!(words[0].significant, vec!["τῶν (ˍˍwho) - G3588=T-GPM"]);
        assert_eq!(words[3].word_grammar, "H0001|G3141«G3141=N-ASF");
        let line = |raw: &str| parse_line(raw, Path::new("t"), 1).unwrap().unwrap();
        let lines = vec![
            line("Rev.19.10#21=NKO\tτῶν (tōn)\twho\tG3588=T-GPM\tὁ=the/this/who\tNA28\t\t\t\tthe\t#21\tG3588_C"),
            line("Rev.19.10#22=NKO\tἐχόντων (echontōn)\tare having\tG2192=V-PAP-GPM\tἔχω=to have/be\tNA28\t\t\tteniendo\thave\t#22\tG2192"),
            line("Rev.19.10#24=NKO\tμαρτυρίαν (marturian)\ttestimony\tG3141=N-ASF\tμαρτυρία=testimony\tNA28\t\t\t\ttestimony\t#24\tG3141"),
        ];
        let mut stats = Stats::default();
        let verse = lines[0].verse;
        let m = match_verse_words(&verse, &lines, words, &mut stats).unwrap();
        // the repeated word is one word, with both halves of its translation
        assert_eq!(stats.verse_line_repeats, 1);
        assert_eq!(m[1].translation, "are holding");
        assert_eq!(lines[1].spanish, "teniendo");
        assert_eq!(lines[1].lemma_gloss, "to have/be");
        assert_eq!(lines[0].instance, "G3588_C");
        // a word no verse line has is an error, never skipped
        let mut vl = read_verse_lines("# Rev.19.10\tτῶν \tἄλλων \tμαρτυρίαν \t\n", Path::new("t")).unwrap();
        assert!(match_verse_words(&verse, &lines, vl.remove("Rev.19.10").unwrap(), &mut stats).is_err());
        // and so is a column TAGNT doesn't have yet
        assert!(parse_line("Rev.19.10#24=NKO\tμαρτυρίαν (marturian)\ttestimony\tG3141=N-ASF\tμαρτυρία=testimony\tNA28\t\t\t\t\t\t\t\t\tnew", Path::new("t"), 1).is_err());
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
