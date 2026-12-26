//! The United Bible Societies' open-licence dictionaries as Sheaf lexicons
//! (SPEC.md §11): the **UBS Dictionary of the Greek New Testament** (from the
//! Semantic Dictionary of Biblical Greek, itself from Louw and Nida's
//! *Greek-English Lexicon of the New Testament Based on Semantic Domains*)
//! and the **UBS Dictionary of Biblical Hebrew** (from the Semantic
//! Dictionary of Biblical Hebrew). Both are CC BY-SA 4.0, published at
//! <https://github.com/ubsicap/ubs-open-license> as JSON.
//!
//! ## Mapping
//! - One entry per UBS headword (`MainId`), keyed by that id. Entries are
//!   found from a Bible's words through the `strongs` layer (plain numbers;
//!   UBS's Aramaic `A` numbers become `H`, as Strong's has them; UBS's own
//!   letter suffixes are dropped, since they are not OSHB's or STEPBible's).
//! - The text lists each meaning: its glosses, semantic domain (and Louw–Nida
//!   number for Greek), definition, comments, forms, collocations, synonyms,
//!   antonyms, coordinates, and every verse it occurs in, linked. Notes,
//!   related words and meanings of names follow.
//! - References are `bible.na28` (Greek) or `bible.wlc` (Hebrew) verses. Each
//!   can be checked against a Bible that has that numbering; any that is
//!   missing there is an error, never dropped quietly.
//! - Per-meaning `span-attr` layers `domain` (domain codes) and, for Greek,
//!   `ln` (the Louw–Nida entry number) cover the meaning's text.
//! - Not imported, and said so in `license.notes`: inflection tables and
//!   constructs, valencies, links to UBS realia articles and images, and the
//!   word position within the verse that UBS gives for each reference.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sheaf_core::{LayerDef, LayerKind, Resource, Writer};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Core(#[from] sheaf_core::Error),
    #[error("{file}: {source}")]
    Io { file: PathBuf, source: std::io::Error },
    #[error("{file}: not UBS dictionary JSON: {source}")]
    Json { file: PathBuf, source: serde_json::Error },
    #[error("{0}")]
    Data(String),
}

pub type Result<T> = std::result::Result<T, Error>;

// ---- the UBS JSON (only the fields used) --------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UbsEntry {
    main_id: String,
    lemma: String,
    #[serde(default)]
    strong_codes: Option<Vec<String>>,
    #[serde(default)]
    notes: Option<Vec<UbsNote>>,
    #[serde(default)]
    base_forms: Option<Vec<UbsBaseForm>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UbsNote {
    caller: serde_json::Value,
    language_code: String,
    #[serde(default)]
    references: Option<Vec<String>>,
    content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UbsBaseForm {
    #[serde(default)]
    parts_of_speech: Option<Vec<String>>,
    #[serde(default)]
    related_lemmas: Option<Vec<UbsRelated>>,
    #[serde(default)]
    meanings_of_name: Option<Vec<UbsLocalized>>,
    #[serde(rename = "LEXMeanings", default)]
    lex_meanings: Option<Vec<UbsMeaning>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UbsRelated {
    word: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UbsLocalized {
    language_code: String,
    meaning: String,
}

#[derive(Deserialize)]
struct UbsMeaning {
    #[serde(rename = "LEXEntryCode", default)]
    entry_code: Option<String>,
    #[serde(rename = "LEXDomains", default)]
    domains: Option<Vec<UbsDomain>>,
    #[serde(rename = "LEXSubDomains", default)]
    sub_domains: Option<Vec<UbsDomain>>,
    #[serde(rename = "LEXForms", default)]
    forms: Option<Vec<String>>,
    #[serde(rename = "LEXCollocations", default)]
    collocations: Option<Vec<String>>,
    #[serde(rename = "LEXSynonyms", default)]
    synonyms: Option<Vec<String>>,
    #[serde(rename = "LEXAntonyms", default)]
    antonyms: Option<Vec<String>>,
    #[serde(rename = "LEXCoordinates", default)]
    coordinates: Option<Vec<String>>,
    #[serde(rename = "LEXSenses", default)]
    senses: Option<Vec<UbsSense>>,
    #[serde(rename = "LEXReferences", default)]
    references: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UbsDomain {
    domain_code: String,
    domain: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UbsSense {
    language_code: String,
    #[serde(default)]
    definition_long: String,
    #[serde(default)]
    definition_short: String,
    #[serde(default)]
    glosses: Vec<String>,
    #[serde(default)]
    comments: String,
    #[serde(rename = "AIGenerated", default)]
    ai_generated: Option<bool>,
}

// ---- which dictionary ---------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dictionary {
    Greek,
    Hebrew,
}

impl Dictionary {
    /// From the file name UBS uses (`UBSGreekNTDic-v1.1-en.JSON`,
    /// `UBSHebrewDic-v0.9.4-en.JSON`): the dictionary, its version and the
    /// language of its definitions.
    pub fn from_file_name(name: &str) -> Option<(Dictionary, String, String)> {
        let stem = name.strip_suffix(".JSON").or_else(|| name.strip_suffix(".json"))?;
        let (dict, rest) = match stem.strip_prefix("UBSGreekNTDic-v") {
            Some(r) => (Dictionary::Greek, r),
            None => (Dictionary::Hebrew, stem.strip_prefix("UBSHebrewDic-v")?),
        };
        let (version, lang) = rest.split_once('-')?;
        Some((dict, version.to_string(), lang.to_string()))
    }

    /// The numbering of this dictionary's references to a book (1-66): the
    /// Hebrew dictionary cites the Old Testament as the Hebrew Bible numbers
    /// it; the Greek dictionary cites the New Testament as NA28 numbers it
    /// and the Old Testament in English numbering (Ps 69:25 for the verse
    /// Acts 1:20 quotes).
    pub fn bible_scheme(self, book: usize) -> &'static str {
        match (self, book <= 39) {
            (Dictionary::Hebrew, true) => "bible.wlc",
            (Dictionary::Greek, true) => "bible.kjv",
            (_, false) => "bible.na28",
        }
    }

    fn scheme(self) -> &'static str {
        match self {
            Dictionary::Greek => "lexicon.ubs-greek-nt",
            Dictionary::Hebrew => "lexicon.ubs-hebrew",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Dictionary::Greek => "org.ubs.dictionary.greek-nt",
            Dictionary::Hebrew => "org.ubs.dictionary.hebrew",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Dictionary::Greek => "UBS Dictionary of the Greek New Testament (semantic domains, after Louw and Nida)",
            Dictionary::Hebrew => "UBS Dictionary of Biblical Hebrew (Semantic Dictionary of Biblical Hebrew)",
        }
    }

    fn abbrev(self) -> &'static str {
        match self {
            Dictionary::Greek => "UBSG",
            Dictionary::Hebrew => "UBSH",
        }
    }

    fn attribution(self) -> &'static str {
        match self {
            Dictionary::Greek => "UBS Dictionary of New Testament Greek, © United Bible Societies, 2023. Adapted from Semantic Dictionary of Biblical Greek: © United Bible Societies 2018-2023, which is adapted from Greek-English Lexicon of the New Testament: Based on Semantic Domains, Eds. J P Louw, Eugene Albert Nida © United Bible Societies 1988, 1989. Scripture references for each meaning made available by SIL. Licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/); source: https://github.com/ubsicap/ubs-open-license",
            Dictionary::Hebrew => "UBS Dictionary of Biblical Hebrew © United Bible Societies. Adapted from Semantic Dictionary of Biblical Hebrew © 2000-2026 United Bible Societies. Licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/); source: https://github.com/ubsicap/ubs-open-license",
        }
    }

    fn language(self) -> &'static str {
        match self {
            Dictionary::Greek => "grc",
            Dictionary::Hebrew => "hbo",
        }
    }
}

// ---- references -----------------------------------------------------------

/// A UBS reference: `BBBCCCVVV` (book 1-66, chapter, verse) and the
/// position of the word or words in the verse (usually `WWWWW`), optionally
/// followed by note markers (`{N:001}`). Verse 0 is the book's title (the
/// titles of the letters: "πρὸς Κορινθίους α").
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct UbsRef {
    pub book: usize,
    pub chapter: u32,
    pub verse: u32,
    pub note: Option<u32>,
}

impl UbsRef {
    pub fn parse(raw: &str) -> Option<UbsRef> {
        let raw = raw.trim().trim_start_matches('(').trim_end_matches(')');
        let (code, mut marks) = match raw.find('{') {
            Some(i) => (&raw[..i], &raw[i..]),
            None => (raw, ""),
        };
        let code = code.trim_end_matches(['!', '(']);
        // the first positive note number, if any
        let mut note = None;
        while let Some(rest) = marks.strip_prefix("{N:") {
            let j = rest.find('}')?;
            if note.is_none() {
                note = rest[..j].parse::<u32>().ok();
            }
            marks = rest[j + 1..].trim_start_matches(')');
        }
        if !marks.is_empty() || !(9..=17).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let book: usize = code[0..3].parse().ok()?;
        let chapter: u32 = code[3..6].parse().ok()?;
        let verse: u32 = code[6..9].parse().ok()?;
        if !(1..=sheaf_refs::PROTESTANT_BOOKS).contains(&book) || chapter == 0 {
            return None;
        }
        Some(UbsRef { book, chapter, verse, note })
    }

    fn book(&self) -> &'static sheaf_refs::Book {
        &sheaf_refs::BOOKS[self.book - 1]
    }

    /// The book's title rather than a verse.
    pub fn is_title(&self) -> bool {
        self.verse == 0
    }

    pub fn osis(&self) -> String {
        format!("{}.{}.{}", self.book().osis, self.chapter, self.verse)
    }

    fn same_place(&self, o: &UbsRef) -> bool {
        (self.book, self.chapter, self.verse) == (o.book, o.chapter, o.verse)
    }
}

// ---- statistics ---------------------------------------------------------

#[derive(Debug, Default)]
pub struct Stats {
    pub dictionary: Option<Dictionary>,
    pub entries: usize,
    pub meanings: usize,
    pub tokens: usize,
    /// References written as links (verse occurrences, after merging
    /// several words of one verse).
    pub refs: usize,
    /// Empty strings in UBS's reference lists (skipped).
    pub empty_refs: usize,
    /// References to a book's title (verse 0): shown without a link.
    pub titles: usize,
    /// Distinct verses referred to.
    pub verses: usize,
    /// Entries with no Strong's number: reachable only by their key.
    pub without_strongs: usize,
    /// Meanings with no definition in the chosen language.
    pub without_sense: usize,
    /// Definitions UBS marks as machine-generated (labelled as such).
    pub ai_generated: usize,
    /// Inline markup this importer doesn't know: kept as text.
    pub unknown_markup: BTreeMap<String, usize>,
    /// Whether the references were checked against a Bible.
    pub checked_against: Option<String>,
}

/// Per-meaning span layers and their values.
type Fields = Vec<(&'static str, String)>;

// ---- text emitter ---------------------------------------------------------

struct Tok {
    pos: i64,
    bold: bool,
    italic: bool,
    reference: Option<(String, u32)>,
}

struct Em<'w> {
    w: &'w mut Writer,
    bold: bool,
    italic: bool,
    reference: Option<(String, u32)>,
    ref_runs: u32,
    pending_break: Option<&'static str>,
    word: String,
    toks: Vec<Tok>,
    last_after_empty: bool,
}

impl<'w> Em<'w> {
    fn new(w: &'w mut Writer) -> Self {
        Em { w, bold: false, italic: false, reference: None, ref_runs: 0, pending_break: None, word: String::new(), toks: Vec::new(), last_after_empty: false }
    }

    fn flush(&mut self, after: &str) -> Result<()> {
        if self.word.is_empty() {
            if !after.is_empty()
                && self.last_after_empty
                && let Some(t) = self.toks.last()
            {
                self.w.set_after(t.pos, " ")?;
                self.last_after_empty = false;
            }
            return Ok(());
        }
        let text = std::mem::take(&mut self.word);
        let pos = self.w.push_token("main", &text, after)?;
        if let Some(b) = self.pending_break.take()
            && !self.toks.is_empty()
        {
            self.w.add_token_value("break.before", pos, 0, b)?;
        }
        self.toks.push(Tok { pos, bold: self.bold, italic: self.italic, reference: self.reference.clone() });
        self.last_after_empty = after.is_empty();
        Ok(())
    }

    fn text(&mut self, s: &str) -> Result<()> {
        for c in s.chars() {
            if c.is_whitespace() {
                self.flush(" ")?;
            } else {
                self.word.push(c);
            }
        }
        Ok(())
    }

    fn bold(&mut self, on: bool) -> Result<()> {
        self.flush("")?;
        self.bold = on;
        Ok(())
    }

    fn italic(&mut self, on: bool) -> Result<()> {
        self.flush("")?;
        self.italic = on;
        Ok(())
    }

    fn link(&mut self, value: Option<String>) -> Result<()> {
        self.flush("")?;
        self.reference = value.map(|v| {
            self.ref_runs += 1;
            (v, self.ref_runs)
        });
        Ok(())
    }

    /// Start a new line (`line`) or a new indented line (`indent`).
    fn line(&mut self, kind: &'static str) -> Result<()> {
        self.flush(" ")?;
        self.pending_break = Some(kind);
        Ok(())
    }

    /// The position the next token will get, and how many tokens so far.
    fn mark(&mut self) -> Result<usize> {
        self.flush("")?;
        Ok(self.toks.len())
    }

    fn range_since(&self, mark: usize) -> Option<(i64, i64)> {
        let t = &self.toks[mark.min(self.toks.len())..];
        Some((t.first()?.pos, t.last()?.pos))
    }

    fn finish_entry(&mut self) -> Result<Option<(i64, i64)>> {
        self.flush("")?;
        let toks = std::mem::take(&mut self.toks);
        self.bold = false;
        self.italic = false;
        self.reference = None;
        self.pending_break = None;
        self.last_after_empty = false;
        let Some(last) = toks.last() else { return Ok(None) };
        self.w.set_after(last.pos, "")?;
        type Run = (i64, i64, String);
        let runs = |f: &dyn Fn(&Tok) -> Option<String>| -> Vec<Run> {
            let mut out: Vec<Run> = Vec::new();
            let mut cur: Option<Run> = None;
            for t in &toks {
                match (f(t), cur.as_mut()) {
                    (Some(v), Some(c)) if c.2 == v && c.1 + 1 == t.pos => c.1 = t.pos,
                    (Some(v), _) => {
                        out.extend(cur.take());
                        cur = Some((t.pos, t.pos, v));
                    }
                    (None, _) => out.extend(cur.take()),
                }
            }
            out.extend(cur);
            out
        };
        for (f, l, v) in runs(&|t| t.bold.then(|| "b".to_string())) {
            self.w.add_span_attr("style", f, l, &v)?;
        }
        for (f, l, v) in runs(&|t| t.italic.then(|| "i".to_string())) {
            self.w.add_span_attr("style", f, l, &v)?;
        }
        for (f, l, v) in runs(&|t| t.reference.as_ref().map(|(r, id)| format!("{id}\u{0}{r}"))) {
            self.w.add_span_attr("ref", f, l, v.split_once('\u{0}').map_or(v.as_str(), |(_, r)| r))?;
        }
        Ok(Some((toks[0].pos, toks.last().map_or(toks[0].pos, |t| t.pos))))
    }
}

// ---- inline markup ------------------------------------------------------

/// Write UBS text with its inline markup: `{S:ref}` a Bible reference,
/// `{L:word<target>}` another headword, `{D:93.405}` a Louw–Nida number,
/// `{A:MT}` a source or translation, `{N:001}` a note marker.
fn inline(em: &mut Em<'_>, s: &str, dict: Dictionary, refs: &mut BTreeSet<(&'static str, String)>, stats: &mut Stats) -> Result<()> {
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        em.text(&rest[..i])?;
        let tail = &rest[i..];
        let Some(j) = tail.find('}') else {
            em.text(tail)?;
            return Ok(());
        };
        let body = &tail[1..j];
        let (code, value) = body.split_once(':').unwrap_or((body, ""));
        match code {
            "S" => {
                if !inline_refs(em, value, dict, refs)? {
                    *stats.unknown_markup.entry(format!("S:{value}")).or_default() += 1;
                    em.text(&tail[..=j])?;
                }
            }
            "L" => {
                let word = value.split_once('<').map_or(value, |(w, _)| w);
                em.italic(true)?;
                em.text(word)?;
                em.italic(false)?;
            }
            "D" => em.text(&format!("LN {value}"))?,
            "A" => em.text(value)?,
            "N" => match value.parse::<u32>() {
                Ok(n) => em.text(&format!("[{n}]"))?,
                Err(_) => {
                    *stats.unknown_markup.entry(format!("N:{value}")).or_default() += 1;
                    em.text(&tail[..=j])?;
                }
            },
            _ => {
                *stats.unknown_markup.entry(code.to_string()).or_default() += 1;
                em.text(&tail[..=j])?;
            }
        }
        rest = &tail[j + 1..];
    }
    em.text(rest)
}

/// Write a list of references, grouped by book: `Luke 1:5; Acts 7:40;
/// Hebrews 5:4; 7:11`. Several words in one verse are one reference.
fn reference_list(em: &mut Em<'_>, raw: &[String], dict: Dictionary, refs: &mut BTreeSet<(&'static str, String)>, stats: &mut Stats) -> Result<()> {
    let mut parsed: Vec<UbsRef> = Vec::new();
    for r in raw {
        if r.trim().is_empty() {
            stats.empty_refs += 1;
            continue;
        }
        let p = UbsRef::parse(r).ok_or_else(|| Error::Data(format!("a reference UBS gives can't be read: {r:?}")))?;
        match parsed.last_mut() {
            Some(l) if l.same_place(&p) => {
                if l.note.is_none() {
                    l.note = p.note;
                }
            }
            _ => parsed.push(p),
        }
    }
    let mut last_book = 0;
    for (i, r) in parsed.iter().enumerate() {
        let end = if i + 1 == parsed.len() { "." } else if parsed[i + 1].book != r.book { ";" } else { "," };
        if r.book != last_book {
            em.text(&format!("{} ", r.book().name))?;
            last_book = r.book;
        }
        let note = r.note.map(|n| format!("[{n}]")).unwrap_or_default();
        if r.is_title() {
            // a book's title has no verse to link to
            em.text(&format!("title{note}{end} "))?;
            stats.titles += 1;
            continue;
        }
        refs.insert((dict.bible_scheme(r.book), r.osis()));
        em.link(Some(format!("{}:{}", dict.bible_scheme(r.book), r.osis())))?;
        em.text(&format!("{}:{}{note}{end}", r.chapter, r.verse))?;
        em.link(None)?;
        em.text(" ")?;
        stats.refs += 1;
    }
    Ok(())
}

/// How many places a reference list names once several words of one verse
/// are merged (as [`reference_list`] shows them).
fn distinct_places(raw: &[String]) -> usize {
    let mut n = 0;
    let mut last: Option<UbsRef> = None;
    for r in raw.iter().filter_map(|r| UbsRef::parse(r)) {
        if !last.as_ref().is_some_and(|l| l.same_place(&r)) {
            n += 1;
        }
        last = Some(r);
    }
    n
}

/// An inline `{S:…}`: one or more references separated by spaces, or a
/// range `A-B`. False if any part can't be read (the caller keeps the text).
fn inline_refs(em: &mut Em<'_>, value: &str, dict: Dictionary, refs: &mut BTreeSet<(&'static str, String)>) -> Result<bool> {
    let mut items: Vec<(UbsRef, Option<UbsRef>)> = Vec::new();
    for part in value.split_whitespace() {
        let (a, b) = match part.split_once('-') {
            Some((a, b)) if !b.starts_with('0') || b.len() >= 9 => (a, Some(b)),
            _ => (part, None),
        };
        let Some(a) = UbsRef::parse(a) else { return Ok(false) };
        let b = match b {
            Some(b) => match UbsRef::parse(b) {
                Some(b) if !b.is_title() && !a.is_title() => Some(b),
                _ => return Ok(false),
            },
            None => None,
        };
        // several words of one verse are one reference
        if b.is_none() && items.last().is_some_and(|(l, lb)| lb.is_none() && l.same_place(&a)) {
            continue;
        }
        items.push((a, b));
    }
    if items.is_empty() {
        return Ok(false);
    }
    for (k, (a, b)) in items.iter().enumerate() {
        if k > 0 {
            em.text(", ")?;
        }
        // the book is named once for a run of references to it
        let same_book = k > 0 && items[k - 1].1.is_none() && items[k - 1].0.book == a.book && !items[k - 1].0.is_title();
        if a.is_title() {
            em.text(&format!("{} (title)", a.book().name))?;
            continue;
        }
        let (value, shown) = match b {
            Some(b) => {
                if dict.bible_scheme(a.book) != dict.bible_scheme(b.book) {
                    return Ok(false);
                }
                refs.insert((dict.bible_scheme(a.book), a.osis()));
                refs.insert((dict.bible_scheme(b.book), b.osis()));
                let shown = if a.book == b.book {
                    format!("{} {}:{}–{}:{}", a.book().name, a.chapter, a.verse, b.chapter, b.verse)
                } else {
                    format!("{} {}:{}–{} {}:{}", a.book().name, a.chapter, a.verse, b.book().name, b.chapter, b.verse)
                };
                (format!("{}:{}-{}", dict.bible_scheme(a.book), a.osis(), b.osis()), shown)
            }
            None => {
                refs.insert((dict.bible_scheme(a.book), a.osis()));
                let shown = if same_book { format!("{}:{}", a.chapter, a.verse) } else { format!("{} {}:{}", a.book().name, a.chapter, a.verse) };
                (format!("{}:{}", dict.bible_scheme(a.book), a.osis()), shown)
            }
        };
        em.link(Some(value))?;
        em.text(&shown)?;
        em.link(None)?;
    }
    Ok(true)
}

/// Items of a list. Hebrew words are kept apart by a free-standing " · ":
/// a comma attached to a right-to-left word would show on its far side in
/// a left-to-right line.
fn word_list(items: &[&str]) -> String {
    let rtl = items.iter().any(|i| i.chars().any(|c| ('\u{0590}'..='\u{08FF}').contains(&c)));
    items.join(if rtl { " · " } else { ", " })
}

/// A plain Strong's number from a UBS code. A code that is only digits (two
/// Hebrew entries have one, beside an H code) takes the dictionary's prefix.
fn plain_strongs(code: &str, dict: Dictionary) -> Result<Option<String>> {
    let code = code.trim();
    if code.is_empty() {
        return Ok(None);
    }
    let bare = code.chars().all(|c| c.is_ascii_digit());
    let mut chars = code.chars();
    let prefix = match (bare, chars.next()) {
        (true, _) => match dict {
            Dictionary::Greek => 'G',
            Dictionary::Hebrew => 'H',
        },
        (false, Some('G')) => 'G',
        (false, Some('H') | Some('A')) => 'H',
        _ => return Err(Error::Data(format!("unexpected Strong's code {code:?}"))),
    };
    if bare {
        chars = code.chars();
    }
    let digits: String = chars.as_str().chars().take_while(|c| c.is_ascii_digit()).collect();
    let suffix = &chars.as_str()[digits.len()..];
    if digits.is_empty() || !suffix.chars().all(|c| c.is_ascii_lowercase()) {
        return Err(Error::Data(format!("unexpected Strong's code {code:?}")));
    }
    let n = digits.trim_start_matches('0');
    if n.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!("{prefix}{n}")))
}

// ---- import ---------------------------------------------------------------

pub struct Source<'a> {
    /// `UBSGreekNTDic-v….JSON` or `UBSHebrewDic-v….JSON`.
    pub json: &'a Path,
    /// The ubs-open-license commit.
    pub revision: &'a str,
    /// Bibles to check every reference against: each reference must be in
    /// one that has its numbering (`bible.na28`, `bible.wlc`, `bible.kjv`).
    pub check_bibles: &'a [PathBuf],
}

pub fn import(src: &Source<'_>, out: &Path) -> Result<Stats> {
    let name = src.json.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (dict, version, lang) = Dictionary::from_file_name(&name)
        .ok_or_else(|| Error::Data(format!("{name}: expected a UBSGreekNTDic-v….JSON or UBSHebrewDic-v….JSON file")))?;
    let bytes = std::fs::read(src.json).map_err(|e| Error::Io { file: src.json.into(), source: e })?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let entries: Vec<UbsEntry> = serde_json::from_slice(bytes).map_err(|e| Error::Json { file: src.json.into(), source: e })?;

    let mut stats = Stats { dictionary: Some(dict), ..Stats::default() };
    let mut w = Writer::create(out)?;
    let short_rev = &src.revision[..src.revision.len().min(12)];
    let res_version = format!("{version}.{short_rev}");
    let changes = "Changes by the Sheaf importer: one entry per UBS headword (MainId); each meaning's glosses, domains, definition, comments, forms, collocations, synonyms, antonyms, coordinates and Scripture references laid out as text with style, ref and break layers; references to several words of one verse merged into one; inline markup converted ({S:} to linked references, {L:} to italic headwords, {D:} to \"LN\" numbers, {A:} to plain abbreviations, {N:} to [n] note markers); Strong's numbers given without zero padding, UBS's letter suffixes dropped and its Aramaic A numbers given as H, as Strong's numbers them.";
    let notes = "CC BY-SA 4.0: this converted edition is shared under the same licence. Not included: inflection tables and constructs, valencies, links to UBS realia articles and images, and the position of each reference's word within its verse. ";
    let notes = format!(
        "{notes}{}",
        match dict {
            Dictionary::Greek => "Meanings are numbered as Louw and Nida's entries (LN), within their semantic domains.",
            Dictionary::Hebrew => "SDBH is unfinished: about 90% of the Old Testament's words have entries. In its definitions = marks the lexical meaning, ► the context and ≈ connotations.",
        }
    );
    let source = format!("https://github.com/ubsicap/ubs-open-license (dictionaries/{}/JSON/{name})", if dict == Dictionary::Greek { "greek" } else { "hebrew" });
    for (k, v) in [
        ("resource.id", dict.id()),
        ("resource.version", res_version.as_str()),
        ("resource.title", dict.title()),
        ("resource.abbreviation", dict.abbrev()),
        ("resource.profile", "lexicon"),
        ("resource.language", lang.as_str()),
        ("resource.versification", dict.scheme()),
        ("lexicon.language", dict.language()),
        ("license.spdx", "CC-BY-SA-4.0"),
        ("license.permitted_uses", "display,redistribute,modify,commercial,ai-ingest"),
        ("license.attribution", dict.attribution()),
        ("license.notes", notes.as_str()),
        ("license.changes", changes),
        ("provenance.source", source.as_str()),
        ("provenance.converter", concat!("sheaf-import-ubs ", env!("CARGO_PKG_VERSION"))),
        ("provenance.revision", src.revision),
        ("text.direction", "ltr"),
        ("text.normalization", "source"),
    ] {
        w.set_meta(k, v)?;
    }
    w.add_scheme(dict.scheme(), "lexicon", "UBS headword ids (MainId)")?;
    w.add_stream("main", "", "definition text")?;
    let span = |id: &'static str, search: bool, scheme: Option<&'static str>, desc: &'static str| LayerDef {
        id,
        kind: LayerKind::SpanAttr,
        search,
        value_scheme: scheme,
        description: desc,
        license: None,
        attribution: None,
    };
    let (domain_scheme, domain_desc) = match dict {
        Dictionary::Greek => ("ubs.sdbg.domain", "Semantic domain and subdomain codes of the meaning this text covers (UBS, after Louw and Nida)"),
        Dictionary::Hebrew => ("ubs.sdbh.domain", "Lexical semantic domain codes of the meaning this text covers (SDBH)"),
    };
    for l in [
        span("lemma", true, None, "Headword"),
        span("gloss", true, None, "Short gloss: the first meaning's glosses"),
        span("morph", false, Some("ubs.pos"), "Part of speech, as UBS gives it (e.g. noun m, verb)"),
        span("strongs", true, Some("strongs"), "Plain Strong's number"),
        span("domain", true, Some(domain_scheme), domain_desc),
        span("style", false, None, "Text style: b or i"),
        span("ref", false, Some("scheme:osis"), "A Bible reference, as <scheme>:<OSIS>"),
    ] {
        w.add_layer(&l)?;
    }
    if dict == Dictionary::Greek {
        w.add_layer(&span("ln", true, Some("louw-nida"), "Louw–Nida entry number of the meaning this text covers (e.g. 25.43)"))?;
    }
    w.add_layer(&LayerDef {
        id: "break.before",
        kind: LayerKind::TokenAttr,
        search: false,
        value_scheme: None,
        description: "Line break before this token: line or indent",
        license: None,
        attribution: None,
    })?;

    let mut refs: BTreeSet<(&'static str, String)> = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut em = Em::new(&mut w);
    for (i, e) in entries.iter().enumerate() {
        if e.main_id.is_empty() || !seen.insert(e.main_id.clone()) {
            return Err(Error::Data(format!("missing or duplicate MainId {:?} ({})", e.main_id, e.lemma)));
        }
        let mut sense_spans: Vec<(usize, Fields)> = Vec::new();
        let mut first_gloss: Option<String> = None;
        let mut first_pos: Option<String> = None;
        let base_forms = e.base_forms.as_deref().unwrap_or_default();
        let several_forms = base_forms.len() > 1;
        let mut n = 0;
        for bf in base_forms {
            let pos = bf.parts_of_speech.as_deref().unwrap_or_default().join("; ");
            if first_pos.is_none() && !pos.is_empty() {
                first_pos = Some(pos.clone());
            }
            // one form's part of speech is the entry's `morph`; several are told apart here
            if several_forms && !pos.is_empty() {
                em.line("line")?;
                em.italic(true)?;
                em.text(&format!("{} ({pos})", e.lemma))?;
                em.italic(false)?;
            }
            for m in bf.lex_meanings.as_deref().unwrap_or_default() {
                n += 1;
                stats.meanings += 1;
                let mark = em.mark()?;
                let sense = m.senses.as_deref().unwrap_or_default().iter().find(|s| s.language_code == lang);
                em.line("line")?;
                em.bold(true)?;
                em.text(&format!("{n}."))?;
                let glosses = sense.map(|s| s.glosses.join(", ")).unwrap_or_default();
                if !glosses.is_empty() {
                    em.text(" ")?;
                    inline(&mut em, &glosses, dict, &mut refs, &mut stats)?;
                    if first_gloss.is_none() {
                        first_gloss = Some(sense.map(|s| s.glosses.iter().take(3).cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default());
                    }
                }
                em.bold(false)?;
                let mut fields: Vec<(&'static str, String)> = Vec::new();
                let domains: Vec<&UbsDomain> = m.domains.iter().flatten().chain(m.sub_domains.iter().flatten()).collect();
                let names: Vec<&str> = domains.iter().map(|d| d.domain.trim()).filter(|d| !d.is_empty()).collect();
                if !names.is_empty() {
                    em.text(" — ")?;
                    em.italic(true)?;
                    em.text(&names.join(" › "))?;
                    em.italic(false)?;
                }
                for d in &domains {
                    fields.push(("domain", d.domain_code.clone()));
                }
                let entry_code = m.entry_code.as_deref().unwrap_or("").trim();
                if dict == Dictionary::Greek && !entry_code.is_empty() {
                    em.text(&format!(" (LN {entry_code})"))?;
                    fields.push(("ln", entry_code.to_string()));
                }
                match sense {
                    Some(s) => {
                        if s.ai_generated == Some(true) {
                            stats.ai_generated += 1;
                            em.line("indent")?;
                            em.italic(true)?;
                            em.text("(UBS marks this definition as machine-generated)")?;
                            em.italic(false)?;
                        }
                        for d in [&s.definition_short, &s.definition_long] {
                            if !d.trim().is_empty() {
                                em.line("indent")?;
                                inline(&mut em, d.trim(), dict, &mut refs, &mut stats)?;
                            }
                        }
                        if !s.comments.trim().is_empty() {
                            em.line("indent")?;
                            inline(&mut em, s.comments.trim(), dict, &mut refs, &mut stats)?;
                        }
                    }
                    None => stats.without_sense += 1,
                }
                let forms_label = if dict == Dictionary::Hebrew { "Stems and forms:" } else { "Forms:" };
                for (label, list) in [
                    (forms_label, &m.forms),
                    ("Collocations:", &m.collocations),
                    ("Synonyms:", &m.synonyms),
                    ("Antonyms:", &m.antonyms),
                ] {
                    let items: Vec<&str> = list.iter().flatten().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                    if !items.is_empty() {
                        em.line("indent")?;
                        em.text(&format!("{label} "))?;
                        em.italic(true)?;
                        em.text(&word_list(&items))?;
                        em.italic(false)?;
                    }
                }
                let coords: Vec<&str> = m.coordinates.iter().flatten().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                if !coords.is_empty() {
                    em.line("indent")?;
                    em.text(&format!("Location (latitude, longitude): {}", coords.iter().map(|c| c.replace(',', ", ")).collect::<Vec<_>>().join("; ")))?;
                }
                let rs = m.references.as_deref().unwrap_or_default();
                let places = distinct_places(rs);
                if places > 0 {
                    em.line("indent")?;
                    em.text(&format!("{} ({places}): ", if places == 1 { "Reference" } else { "References" }))?;
                    reference_list(&mut em, rs, dict, &mut refs, &mut stats)?;
                }
                sense_spans.push((mark, fields));
            }
        }
        let related: Vec<&str> = base_forms.iter().flat_map(|b| b.related_lemmas.iter().flatten()).map(|r| r.word.trim()).filter(|w| !w.is_empty()).collect();
        if !related.is_empty() {
            em.line("line")?;
            em.text("Related words: ")?;
            em.italic(true)?;
            em.text(&word_list(&related))?;
            em.italic(false)?;
        }
        let names: Vec<&str> = base_forms
            .iter()
            .flat_map(|b| b.meanings_of_name.iter().flatten())
            .filter(|m| m.language_code == lang)
            .map(|m| m.meaning.trim())
            .filter(|m| !m.is_empty())
            .collect();
        if !names.is_empty() {
            em.line("line")?;
            em.text(&format!("Meaning of the name: {}", names.join("; ")))?;
        }
        let notes: Vec<&UbsNote> = e.notes.iter().flatten().filter(|n| n.language_code == lang && !n.content.trim().is_empty()).collect();
        if !notes.is_empty() {
            em.line("line")?;
            em.bold(true)?;
            em.text("Notes")?;
            em.bold(false)?;
            for note in notes {
                em.line("indent")?;
                let caller = match &note.caller {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(s) => s.trim_start_matches('0').to_string(),
                    _ => String::new(),
                };
                if !caller.is_empty() {
                    em.text(&format!("[{caller}] "))?;
                }
                let nrefs = note.references.as_deref().unwrap_or_default();
                if !nrefs.is_empty() {
                    reference_list(&mut em, nrefs, dict, &mut refs, &mut stats)?;
                }
                inline(&mut em, note.content.trim(), dict, &mut refs, &mut stats)?;
            }
        }
        if n == 0 && first_pos.is_none() {
            // nothing but a headword: the headword is the text
            em.text(&e.lemma)?;
        }
        let ranges: Vec<(Option<(i64, i64)>, Fields)> = sense_spans.into_iter().map(|(m, f)| (em.range_since(m), f)).collect();
        // a meaning runs to the next one's start
        let mut sense_ranges = Vec::new();
        for (k, (r, f)) in ranges.iter().enumerate() {
            let Some((first, _)) = r else { continue };
            let last = match ranges.get(k + 1).and_then(|(r, _)| *r) {
                Some((next, _)) => next - 1,
                None => em.toks.last().map_or(*first, |t| t.pos),
            };
            sense_ranges.push((*first, last, f.clone()));
        }
        let order = u32::try_from(i + 1).unwrap_or(u32::MAX);
        match em.finish_entry()? {
            Some((f, l)) => {
                stats.tokens += (l - f + 1) as usize;
                em.w.add_unit(dict.scheme(), &e.main_id, order, f, l)?;
                em.w.add_span_attr("lemma", f, l, &e.lemma)?;
                if let Some(g) = first_gloss.filter(|g| !g.is_empty()) {
                    em.w.add_span_attr("gloss", f, l, &g)?;
                }
                if let Some(p) = first_pos {
                    em.w.add_span_attr("morph", f, l, &p)?;
                }
                let mut numbers = BTreeSet::new();
                // a compound name has several numbers: "H0410+H1285"
                for c in e.strong_codes.iter().flatten().flat_map(|c| c.split('+')) {
                    if let Some(s) = plain_strongs(c, dict)? {
                        numbers.insert(s);
                    }
                }
                if numbers.is_empty() {
                    stats.without_strongs += 1;
                }
                for s in numbers {
                    em.w.add_span_attr("strongs", f, l, &s)?;
                }
                for (sf, sl, fields) in sense_ranges {
                    let mut done = BTreeSet::new();
                    for (layer, v) in fields {
                        if done.insert((layer, v.clone())) {
                            em.w.add_span_attr(layer, sf, sl, &v)?;
                        }
                    }
                }
            }
            None => em.w.add_empty_unit(dict.scheme(), &e.main_id, order)?,
        }
        stats.entries += 1;
    }
    stats.verses = refs.len();

    if !src.check_bibles.is_empty() {
        let bibles = src.check_bibles.iter().map(|p| Ok((Resource::open(p)?, p))).collect::<Result<Vec<_>>>()?;
        let mut missing = Vec::new();
        for (scheme, r) in &refs {
            let mut found = false;
            for (res, _) in &bibles {
                let own = res.versification()?;
                found = if own == *scheme {
                    res.verse_exact(&own, r).is_ok()
                } else {
                    match res.map_ref(scheme, &own, r) {
                        Ok(m) if !m.is_empty() => m.iter().all(|m| res.verse_exact(&own, &m.ref_).is_ok()),
                        _ => false,
                    }
                };
                if found {
                    break;
                }
            }
            if !found {
                missing.push(format!("{scheme}:{r}"));
            }
        }
        let names = bibles.iter().map(|(_, p)| p.display().to_string()).collect::<Vec<_>>().join(", ");
        if !missing.is_empty() {
            drop(w);
            return Err(Error::Data(format!(
                "{} of {} verses the dictionary cites are in none of {names}: {}{}",
                missing.len(),
                refs.len(),
                missing.iter().take(30).cloned().collect::<Vec<_>>().join(", "),
                if missing.len() > 30 { ", …" } else { "" }
            )));
        }
        stats.checked_against = Some(names);
    }
    w.finish()?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs() {
        let r = UbsRef::parse("04200100500044").unwrap();
        assert_eq!(r.osis(), "Luke.1.5");
        assert_eq!(r.note, None);
        let r = UbsRef::parse("04002001500038{N:001}").unwrap();
        assert_eq!((r.osis(), r.note), ("Matt.20.15".to_string(), Some(1)));
        assert_eq!(UbsRef::parse("02700500200032").unwrap().osis(), "Dan.5.2");
        assert_eq!(UbsRef::parse("06700100100002"), None, "no 67th book");
        assert_eq!(UbsRef::parse("04200100"), None, "8 digits");
        assert_eq!(UbsRef::parse("04200000500044"), None, "chapter 0");
        assert!(UbsRef::parse("04600100000000").unwrap().is_title(), "verse 0 is the title");
        let r = UbsRef::parse("01300202400022!{N:001}").unwrap();
        assert_eq!((r.osis(), r.note), ("1Chr.2.24".to_string(), Some(1)));
        assert_eq!(UbsRef::parse("02200200501020304").unwrap().osis(), "Song.2.5", "several word positions");
        assert_eq!(UbsRef::parse("01804100700002{N:002}{N:003}").unwrap().note, Some(2));
        assert_eq!(UbsRef::parse("01100400700050{N:-033}").unwrap().note, None);
        assert_eq!(UbsRef::parse("06300100300004({N:003})").unwrap().note, Some(3));
        assert_eq!(UbsRef::parse("04200100500044{X:1}"), None, "unknown marks are not dropped quietly");
    }

    #[test]
    fn strongs() {
        let g = Dictionary::Greek;
        let h = Dictionary::Hebrew;
        assert_eq!(plain_strongs("G0002", g).unwrap().as_deref(), Some("G2"));
        assert_eq!(plain_strongs("G0518a", g).unwrap().as_deref(), Some("G518"));
        assert_eq!(plain_strongs("A0002", h).unwrap().as_deref(), Some("H2"));
        assert_eq!(plain_strongs("H0430", h).unwrap().as_deref(), Some("H430"));
        assert_eq!(plain_strongs("2062", h).unwrap().as_deref(), Some("H2062"));
        assert_eq!(plain_strongs("", h).unwrap(), None);
        assert!(plain_strongs("X12", g).is_err());
        assert!(plain_strongs("G12B", g).is_err());
    }

    #[test]
    fn lists() {
        assert_eq!(word_list(&["verb qal", "verb nif"]), "verb qal, verb nif");
        assert_eq!(word_list(&["עשׂה", "יצר"]), "עשׂה · יצר");
    }

    #[test]
    fn file_names() {
        assert_eq!(Dictionary::from_file_name("UBSGreekNTDic-v1.1-en.JSON"), Some((Dictionary::Greek, "1.1".into(), "en".into())));
        assert_eq!(Dictionary::from_file_name("UBSHebrewDic-v0.9.4-zh-hant.JSON"), Some((Dictionary::Hebrew, "0.9.4".into(), "zh-hant".into())));
        assert_eq!(Dictionary::from_file_name("UBSHebrewDicLexicalDomains-v0.9.4-en.JSON"), None);
    }
}
