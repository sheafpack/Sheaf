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
//! - Before the meanings: other spellings (`lemma.alt`), inflections
//!   (`inflection`: principal parts, endings, "indeclinable") and word
//!   formation ("Formed from: ἀγαθός + ποιέω"). Meanings are numbered as UBS
//!   indents them (2, 2.1, 2.1.1).
//! - Per-meaning `span-attr` layers `domain` (domain codes), `meaning.id`
//!   (LEXID), `domain.source` (SDBH's derived domains), `ubs.link`,
//!   `ubs.edited` and, for Greek, `ln` (the Louw–Nida entry number) cover
//!   the meaning's text. Entry fields: `ubs.version`, `ubs.lxx` (Greek),
//!   `ubs.aramaic`, `author` and `contributor` (Hebrew).
//! - Each reference keeps the positions of its words in the verse
//!   (`ubs.ref.words`).
//! - Every field of the JSON is named, and any other is refused; fields that
//!   have always been empty fail the import if UBS fills them. Nothing is
//!   left out except values that follow from others (AlphaPos, base form
//!   ids), which are checked instead.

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

// ---- the UBS JSON ---------------------------------------------------------
//
// Every field UBS writes is named here, and any other is refused
// (`deny_unknown_fields`), so nothing in a new release is dropped quietly.
// Fields that are always empty so far are read as `Unused`: a value in one
// fails the import until this importer learns to place it.

/// A field UBS has so far always left empty (null, "", [] or {}).
type Unused = Option<serde_json::Value>;

fn is_empty_value(v: &Unused) -> bool {
    match v {
        None | Some(serde_json::Value::Null) => true,
        Some(serde_json::Value::String(s)) => s.is_empty(),
        Some(serde_json::Value::Array(a)) => a.is_empty(),
        Some(serde_json::Value::Object(o)) => o.is_empty(),
        Some(_) => false,
    }
}

fn unused(fields: &[(&str, &Unused)], lemma: &str) -> Result<()> {
    for (name, v) in fields {
        if !is_empty_value(v) {
            return Err(Error::Data(format!("{lemma}: UBS now gives {name}, which this importer doesn't place yet (refused rather than left out)")));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct UbsEntry {
    main_id: String,
    lemma: String,
    /// The entry's own revision.
    #[serde(default)]
    version: String,
    #[serde(default)]
    has_aramaic: bool,
    #[serde(rename = "InLXX", default)]
    in_lxx: bool,
    /// The headword's first letter (its place in the alphabet).
    #[serde(default)]
    alpha_pos: String,
    #[serde(default)]
    strong_codes: Option<Vec<String>>,
    #[serde(default)]
    authors: Option<Vec<String>>,
    #[serde(default)]
    contributors: Option<Vec<String>>,
    #[serde(default)]
    contributor_note: Option<String>,
    #[serde(default)]
    alternate_lemmas: Option<Vec<String>>,
    #[serde(default)]
    main_links: Option<Vec<String>>,
    #[serde(default)]
    notes: Option<Vec<UbsNote>>,
    #[serde(default)]
    localizations: Unused,
    #[serde(default)]
    dates: Unused,
    #[serde(default)]
    base_forms: Option<Vec<UbsBaseForm>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct UbsNote {
    caller: serde_json::Value,
    language_code: String,
    #[serde(default)]
    last_edited: String,
    #[serde(default)]
    last_edited_by: String,
    #[serde(default)]
    references: Option<Vec<String>>,
    content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct UbsBaseForm {
    #[serde(rename = "BaseFormID", default)]
    base_form_id: String,
    #[serde(default)]
    parts_of_speech: Option<Vec<String>>,
    #[serde(default)]
    inflections: Option<Vec<UbsInflection>>,
    #[serde(default)]
    constructs: Option<Vec<UbsConstruct>>,
    #[serde(default)]
    etymologies: Unused,
    #[serde(default)]
    related_lemmas: Option<Vec<UbsRelated>>,
    #[serde(default)]
    related_names: Option<Vec<UbsRelated>>,
    #[serde(default)]
    meanings_of_name: Option<Vec<UbsLocalized>>,
    #[serde(default)]
    cross_references: Option<Vec<String>>,
    #[serde(default)]
    base_form_links: Option<Vec<String>>,
    #[serde(rename = "LEXMeanings", default)]
    lex_meanings: Option<Vec<UbsMeaning>>,
}

/// Principal parts, endings and remarks on a form ("aor. ἤγαγον", "-ου",
/// "indeclinable").
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct UbsInflection {
    #[serde(default)]
    lemma: String,
    #[serde(default)]
    base_form_index: u32,
    #[serde(default)]
    form: String,
    #[serde(default)]
    realizations: Vec<String>,
    #[serde(default)]
    comments: Vec<UbsLocalized>,
}

/// How a word is formed: ἀγαθοποιός from ἀγαθός and ποιέω.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct UbsConstruct {
    #[serde(default)]
    lemma: String,
    #[serde(default)]
    base_form_index: u32,
    #[serde(default)]
    word_meaning_sets: Vec<UbsRelated>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct UbsRelated {
    #[serde(default)]
    word: String,
    #[serde(default)]
    word_senses: Vec<UbsLocalized>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct UbsLocalized {
    language_code: String,
    #[serde(default)]
    meaning: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UbsMeaning {
    #[serde(rename = "LEXID", default)]
    id: String,
    #[serde(rename = "LEXIsBiblicalTerm", default)]
    is_biblical_term: Unused,
    #[serde(rename = "LEXEntryCode", default)]
    entry_code: Option<String>,
    /// Depth under the meaning before it: 0 for a meaning of its own.
    #[serde(rename = "LEXIndent", default)]
    indent: u32,
    #[serde(rename = "LEXDomains", default)]
    domains: Option<Vec<UbsDomain>>,
    #[serde(rename = "LEXSubDomains", default)]
    sub_domains: Option<Vec<UbsDomain>>,
    #[serde(rename = "LEXForms", default)]
    forms: Option<Vec<String>>,
    #[serde(rename = "LEXValencies", default)]
    valencies: Option<Vec<String>>,
    #[serde(rename = "LEXCollocations", default)]
    collocations: Option<Vec<String>>,
    #[serde(rename = "LEXSynonyms", default)]
    synonyms: Option<Vec<String>>,
    #[serde(rename = "LEXAntonyms", default)]
    antonyms: Option<Vec<String>>,
    #[serde(rename = "LEXCrossReferences", default)]
    cross_references: Unused,
    #[serde(rename = "LEXSenses", default)]
    senses: Option<Vec<UbsSense>>,
    #[serde(rename = "LEXIllustrations", default)]
    illustrations: Unused,
    #[serde(rename = "LEXReferences", default)]
    references: Option<Vec<String>>,
    /// Articles of UBS's handbooks ("Flora:5.1.3", "realia:5.18") and other
    /// works ("SAHD@https://…").
    #[serde(rename = "LEXLinks", default)]
    links: Option<Vec<String>>,
    #[serde(rename = "LEXImages", default)]
    images: Unused,
    #[serde(rename = "LEXVideos", default)]
    videos: Unused,
    #[serde(rename = "LEXCoordinates", default)]
    coordinates: Option<Vec<String>>,
    #[serde(rename = "LEXParallels", default)]
    parallels: Unused,
    #[serde(rename = "LEXCoreDomains", default)]
    core_domains: Unused,
    #[serde(rename = "CONMeanings", default)]
    con_meanings: Unused,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct UbsDomain {
    domain_code: String,
    domain: String,
    /// SDBH's contextual domain, beside the lexical one.
    #[serde(default)]
    domain_source: String,
    #[serde(default)]
    domain_source_code: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct UbsSense {
    language_code: String,
    #[serde(default)]
    last_edited: String,
    #[serde(default)]
    last_edited_by: String,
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
    #[serde(rename = "AIGeneratedDate", default)]
    ai_generated_date: String,
    #[serde(default)]
    human_check_recommended: Option<bool>,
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
    /// The position of the cited word or words within the verse, in UBS's
    /// own numbering of the text, as given (`00044`, `01020304`); empty when
    /// UBS gives none or zeros.
    pub words: String,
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
        // all zeros: no particular word
        let words = if code[9..].bytes().all(|b| b == b'0') { String::new() } else { code[9..].to_string() };
        Some(UbsRef { book, chapter, verse, note, words })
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
    /// References with the positions of their words in the verse (kept in
    /// `ubs.ref.words`).
    pub word_positions: usize,
    /// Headwords' other spellings, inflections (principal parts, endings,
    /// remarks) and word formations kept.
    pub alternate_lemmas: usize,
    pub inflections: usize,
    pub constructs: usize,
    /// Meanings with a valency; domains derived from another domain
    /// (SDBH: "Fruits (from Vegetation)"); links to UBS's handbooks and
    /// other works.
    pub valencies: usize,
    pub domain_sources: usize,
    pub links: usize,
    /// Base forms with related names or cross references; entries in the
    /// Septuagint (Greek) or with Aramaic (Hebrew); contributors' notes.
    pub related_names: usize,
    pub cross_references: usize,
    pub in_lxx: usize,
    pub aramaic: usize,
    pub contributor_notes: usize,
    /// Meanings whose indent was corrected (`INDENT_CORRECTIONS`).
    pub corrections: usize,
    /// Notes and glosses in another language than the one imported: they
    /// belong to UBS's edition in that language.
    pub other_language: usize,
    /// Sub-meanings (UBS's `LEXIndent` above 0).
    pub sub_meanings: usize,
    /// Definitions UBS recommends a person checks.
    pub human_check: usize,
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
    words: Option<String>,
}

struct Em<'w> {
    w: &'w mut Writer,
    bold: bool,
    italic: bool,
    reference: Option<(String, u32)>,
    ref_words: Option<String>,
    ref_runs: u32,
    pending_break: Option<&'static str>,
    word: String,
    toks: Vec<Tok>,
    last_after_empty: bool,
}

impl<'w> Em<'w> {
    fn new(w: &'w mut Writer) -> Self {
        Em { w, bold: false, italic: false, reference: None, ref_words: None, ref_runs: 0, pending_break: None, word: String::new(), toks: Vec::new(), last_after_empty: false }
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
        self.toks.push(Tok { pos, bold: self.bold, italic: self.italic, reference: self.reference.clone(), words: self.ref_words.clone() });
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

    /// Start (`Some`) or end (`None`) a reference, with the positions of
    /// the cited words in the verse when UBS gives them.
    fn link(&mut self, value: Option<String>, words: Option<String>) -> Result<()> {
        self.flush("")?;
        self.reference = value.map(|v| {
            self.ref_runs += 1;
            (v, self.ref_runs)
        });
        self.ref_words = words.filter(|w| !w.is_empty() && self.reference.is_some());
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

    /// The first and last positions of the tokens between two marks.
    fn range(&self, from: usize, to: usize) -> Option<(i64, i64)> {
        let t = self.toks.get(from..to.min(self.toks.len()))?;
        Some((t.first()?.pos, t.last()?.pos))
    }

    fn finish_entry(&mut self) -> Result<Option<(i64, i64)>> {
        self.flush("")?;
        let toks = std::mem::take(&mut self.toks);
        self.bold = false;
        self.italic = false;
        self.reference = None;
        self.ref_words = None;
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
        for (f, l, v) in runs(&|t| t.reference.as_ref().zip(t.words.as_ref()).map(|((_, id), w)| format!("{id}\u{0}{w}"))) {
            self.w.add_span_attr("ubs.ref.words", f, l, v.split_once('\u{0}').map_or(v.as_str(), |(_, w)| w))?;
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
                if !p.words.is_empty() {
                    l.words = if l.words.is_empty() { p.words } else { format!("{} {}", l.words, p.words) };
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
        em.link(Some(format!("{}:{}", dict.bible_scheme(r.book), r.osis())), Some(r.words.clone()))?;
        em.text(&format!("{}:{}{note}{end}", r.chapter, r.verse))?;
        em.link(None, None)?;
        if !r.words.is_empty() {
            stats.word_positions += 1;
        }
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
        if b.is_none()
            && let Some((l, None)) = items.last_mut()
            && l.same_place(&a)
        {
            if !a.words.is_empty() {
                l.words = if l.words.is_empty() { a.words } else { format!("{} {}", l.words, a.words) };
            }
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
        let words = match b {
            Some(b) => format!("{}-{}", a.words, b.words).trim_matches('-').to_string(),
            None => a.words.clone(),
        };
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
        em.link(Some(value), Some(words))?;
        em.text(&shown)?;
        em.link(None, None)?;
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

// ---- fields of an entry ---------------------------------------------------

/// Meanings UBS indents wrongly: (LEXID, indent given, indent meant, why).
/// A correction whose given indent no longer matches fails the import, so
/// it is looked at again when UBS mends its file.
const INDENT_CORRECTIONS: &[(&str, u32, u32, &str)] = &[(
    "005491001035000",
    0,
    2,
    "עמד \"to keep (one's) face expressionless\" is \"literally: to make (one's) face stand firm\", from meaning 005491001034000 \"to stand firm\" (indent 1), and comes before that meaning's other sub-meaning at indent 2",
)];

fn indent_of(m: &UbsMeaning, lemma: &str, stats: &mut Stats) -> Result<u32> {
    match INDENT_CORRECTIONS.iter().find(|c| c.0 == m.id) {
        Some(&(_, given, meant, _)) if given == m.indent => {
            stats.corrections += 1;
            Ok(meant)
        }
        Some(&(_, given, _, _)) => Err(Error::Data(format!("{lemma}: meaning {} is now indented {} (corrected from {given} before): look at INDENT_CORRECTIONS again", m.id, m.indent))),
        None => Ok(m.indent),
    }
}

/// Refuse what UBS gives that this importer doesn't place, and check the
/// values it leaves out because they can be worked out: `AlphaPos` (the
/// headword's first letter, without accents, in lower case) and the ids
/// of base forms and meanings, which begin with their entry's.
fn check_entry(e: &UbsEntry, dict: Dictionary) -> Result<()> {
    use unicode_normalization::UnicodeNormalization;
    unused(&[("Localizations", &e.localizations), ("Dates", &e.dates)], &e.lemma)?;
    let first: String = e.lemma.nfd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).take(1).flat_map(char::to_lowercase).collect();
    let alpha = match (dict, first.as_str()) {
        // final sigma is never first, but be exact
        (Dictionary::Greek, "ς") => "σ".to_string(),
        _ => first,
    };
    if !e.alpha_pos.is_empty() && e.alpha_pos != alpha {
        return Err(Error::Data(format!("{}: AlphaPos {:?} isn't the headword's first letter ({alpha:?})", e.lemma, e.alpha_pos)));
    }
    for (k, bf) in e.base_forms.iter().flatten().enumerate() {
        unused(&[("Etymologies", &bf.etymologies)], &e.lemma)?;
        if !bf.base_form_id.is_empty() && bf.base_form_id.get(..6) != e.main_id.get(..6) {
            return Err(Error::Data(format!("{}: base form {} ({}) isn't in entry {}", e.lemma, k + 1, bf.base_form_id, e.main_id)));
        }
        for m in bf.lex_meanings.iter().flatten() {
            unused(
                &[
                    ("LEXIsBiblicalTerm", &m.is_biblical_term),
                    ("LEXCrossReferences", &m.cross_references),
                    ("LEXIllustrations", &m.illustrations),
                    ("LEXImages", &m.images),
                    ("LEXVideos", &m.videos),
                    ("LEXParallels", &m.parallels),
                    ("LEXCoreDomains", &m.core_domains),
                    ("CONMeanings", &m.con_meanings),
                ],
                &e.lemma,
            )?;
            if !m.id.is_empty() && m.id.get(..9) != bf.base_form_id.get(..9) {
                return Err(Error::Data(format!("{}: meaning {} isn't in base form {}", e.lemma, m.id, bf.base_form_id)));
            }
        }
    }
    Ok(())
}

/// An inflection or construct belongs to the base form it is listed under,
/// of this headword.
fn same_form(lemma: &str, index: u32, e: &UbsEntry, bi: usize) -> Result<()> {
    if (!lemma.is_empty() && lemma != e.lemma) || index as usize != bi + 1 {
        return Err(Error::Data(format!("{}: base form {} lists an inflection or construct of {lemma:?}, base form {index}", e.lemma, bi + 1)));
    }
    Ok(())
}

/// "aor. ἤγαγον", "-ου", "indeclinable", "fut. ἀπολέσω, ἀπολῶ (rare)".
fn inflection_text(x: &UbsInflection, lang: &str, stats: &mut Stats) -> Option<String> {
    let comments: Vec<&str> = x.comments.iter().filter(|c| c.language_code == lang).map(|c| c.meaning.trim()).filter(|c| !c.is_empty()).collect();
    stats.other_language += x.comments.iter().filter(|c| c.language_code != lang && !c.meaning.trim().is_empty()).count();
    let form = [x.form.trim().to_string(), x.realizations.iter().map(|r| r.trim()).filter(|r| !r.is_empty()).collect::<Vec<_>>().join(", ")]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    match (form.is_empty(), comments.is_empty()) {
        (true, true) => None,
        (true, false) => Some(comments.join("; ")),
        (false, true) => Some(form),
        (false, false) => Some(format!("{form} ({})", comments.join("; "))),
    }
}

/// A related word with its meanings: "ἁδρός (ripeness, abundance)".
fn related_text(r: &UbsRelated, lang: &str, stats: &mut Stats) -> Option<String> {
    let word = r.word.trim();
    let senses: Vec<&str> = r.word_senses.iter().filter(|s| s.language_code == lang).map(|s| s.meaning.trim()).filter(|s| !s.is_empty()).collect();
    stats.other_language += r.word_senses.iter().filter(|s| s.language_code != lang && !s.meaning.trim().is_empty()).count();
    match (word.is_empty(), senses.is_empty()) {
        (true, true) => None,
        (true, false) => Some(format!("({})", senses.join("; "))),
        (false, true) => Some(word.to_string()),
        (false, false) => Some(format!("{word} ({})", senses.join("; "))),
    }
}

/// When a definition or note was last edited, and by whom.
fn edited(when: &str, by: &str) -> Option<String> {
    match (when.trim(), by.trim()) {
        ("", "") => None,
        (w, "") => Some(w.to_string()),
        ("", b) => Some(format!("by {b}")),
        (w, b) => Some(format!("{w} by {b}")),
    }
}

/// UBS's links to articles of its handbooks ("Flora:5.1.3", "realia:5.18",
/// "Nature") and to other works ("SAHD@https://…"), as text.
fn link_text(l: &str) -> Result<String> {
    let cap = |s: &str| {
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
    };
    if let Some((work, url)) = l.split_once('@') {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err(Error::Data(format!("a link to {work} that isn't a web address: {l}")));
        }
        return Ok(format!("{work}: {url}"));
    }
    let (book, place) = l.split_once(':').unwrap_or((l, ""));
    let known = ["flora", "fauna", "realia", "nature"];
    if !known.contains(&book.to_lowercase().as_str()) || !place.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Err(Error::Data(format!("an unknown kind of link: {l}")));
    }
    Ok(format!("UBS {} {place}", cap(&book.to_lowercase())).trim_end().to_string())
}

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
    let changes = "Changes by the Sheaf importer: one entry per UBS headword (MainId); other spellings, inflections and word formation first; each meaning, numbered as UBS indents it, with its glosses, domains, definition, comments, forms, valency, collocations, synonyms, antonyms, coordinates, links and Scripture references laid out as text with style, ref and break layers; references to several words of one verse merged into one; inline markup converted ({S:} to linked references, {L:} to italic headwords, {D:} to \"LN\" numbers, {A:} to plain abbreviations, {N:} to [n] note markers); Strong's numbers given without zero padding, UBS's letter suffixes dropped and its Aramaic A numbers given as H, as Strong's numbers them; related words and names, notes, links and credits after the meanings; the positions of cited words within their verses, editing dates, entry revisions and meaning ids kept as layers; AlphaPos and the ids of base forms left out, since they follow from the headword and the meaning ids.";
    let corrections: Vec<String> = INDENT_CORRECTIONS.iter().map(|(id, given, meant, why)| format!("meaning {id} numbered at depth {meant}, not {given}: {why}")).collect();
    let changes = format!("{changes} Corrected: {}.", corrections.join("; "));
    let notes = format!(
        "CC BY-SA 4.0: this converted edition is shared under the same licence. Every field of UBS's file is kept, except glosses of related words in other languages than {lang}, which belong to UBS's editions in those languages; links to articles of UBS's handbooks (Flora, Fauna, Realia) are given by name and number, since those handbooks are not part of this edition. "
    );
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
        ("license.changes", changes.as_str()),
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
    for l in [
        span("lemma.alt", true, None, "Another spelling of the headword"),
        span("inflection", true, None, "A principal part, ending or remark on inflection, as UBS gives it (aor. ἤγαγον; -ου; indeclinable)"),
        span("meaning.id", false, Some("ubs.lexid"), "UBS's id of the meaning this text covers (LEXID)"),
        span("ubs.link", false, None, "A link UBS gives: an article of its handbooks (Flora:5.1.3, Realia:5.18) or another work (SAHD@https://…)"),
        span("ubs.edited", false, None, "When the definition or note this text covers was last edited, as UBS gives it"),
        span("ubs.version", false, None, "The entry's own revision, as UBS numbers it"),
        span("ubs.ref.words", false, None, "The positions of the cited words in the verse this reference covers, in UBS's numbering of the text (5 digits for one word, 2 for each of several)"),
    ] {
        w.add_layer(&l)?;
    }
    match dict {
        Dictionary::Greek => {
            w.add_layer(&span("ln", true, Some("louw-nida"), "Louw–Nida entry number of the meaning this text covers (e.g. 25.43)"))?;
            w.add_layer(&span("ubs.lxx", false, None, "1: the word is also in the Septuagint"))?;
        }
        Dictionary::Hebrew => {
            w.add_layer(&span("domain.source", false, Some(domain_scheme), "A domain of the meaning this text covers and the domain it is derived from, as two codes separated by a space"))?;
            w.add_layer(&span("ubs.aramaic", false, None, "1: the word is also in the Aramaic parts of the Old Testament"))?;
            w.add_layer(&span("author", true, None, "Who wrote the entry"))?;
            w.add_layer(&span("contributor", true, None, "Who contributed to the entry"))?;
        }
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
        check_entry(e, dict)?;
        // spans inside the entry (meanings, base forms, notes) and the entry's own fields
        let mut spans: Vec<(usize, usize, Fields)> = Vec::new();
        let mut entry_fields: Fields = Vec::new();
        let mut first_gloss: Option<String> = None;
        let mut first_pos: Option<String> = None;
        let base_forms = e.base_forms.as_deref().unwrap_or_default();
        let several_forms = base_forms.len() > 1;

        let alts: Vec<&str> = e.alternate_lemmas.iter().flatten().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if !alts.is_empty() {
            stats.alternate_lemmas += 1;
            em.line("line")?;
            em.text("Also written: ")?;
            em.italic(true)?;
            em.text(&word_list(&alts))?;
            em.italic(false)?;
            entry_fields.extend(alts.iter().map(|a| ("lemma.alt", a.to_string())));
        }
        // meaning numbers: 1, 2, 2.1, 2.1.1 as UBS indents them
        let mut counts: Vec<u32> = Vec::new();
        for (bi, bf) in base_forms.iter().enumerate() {
            let bf_start = em.mark()?;
            let mut bf_fields: Fields = Vec::new();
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
            let mut infl = Vec::new();
            for x in bf.inflections.iter().flatten() {
                same_form(&x.lemma, x.base_form_index, e, bi)?;
                if let Some(s) = inflection_text(x, &lang, &mut stats) {
                    infl.push(s);
                }
            }
            if !infl.is_empty() {
                stats.inflections += 1;
                em.line("line")?;
                em.text(&format!("Inflection: {}", infl.join("; ")))?;
                bf_fields.extend(infl.into_iter().map(|s| ("inflection", s)));
            }
            for c in bf.constructs.iter().flatten() {
                same_form(&c.lemma, c.base_form_index, e, bi)?;
                let parts: Vec<String> = c.word_meaning_sets.iter().filter_map(|r| related_text(r, &lang, &mut stats)).collect();
                if !parts.is_empty() {
                    stats.constructs += 1;
                    em.line("line")?;
                    em.text("Formed from: ")?;
                    em.italic(true)?;
                    em.text(&parts.join(" + "))?;
                    em.italic(false)?;
                }
            }
            for m in bf.lex_meanings.as_deref().unwrap_or_default() {
                stats.meanings += 1;
                let d = indent_of(m, &e.lemma, &mut stats)? as usize;
                counts.truncate(d + 1);
                match counts.len() {
                    l if l == d + 1 => {
                        if let Some(c) = counts.last_mut() {
                            *c += 1;
                        }
                    }
                    l if l == d => counts.push(1),
                    _ => return Err(Error::Data(format!("{}: meaning {} is indented {d} levels, under no meaning one level up", e.lemma, m.id))),
                }
                if d > 0 {
                    stats.sub_meanings += 1;
                }
                let number = counts.iter().map(u32::to_string).collect::<Vec<_>>().join(".");
                let mark = em.mark()?;
                let sense = m.senses.as_deref().unwrap_or_default().iter().find(|s| s.language_code == lang);
                em.line("line")?;
                em.bold(true)?;
                em.text(&format!("{number}."))?;
                let glosses = sense.map(|s| s.glosses.join(", ")).unwrap_or_default();
                if !glosses.is_empty() {
                    em.text(" ")?;
                    inline(&mut em, &glosses, dict, &mut refs, &mut stats)?;
                    if first_gloss.is_none() {
                        first_gloss = Some(sense.map(|s| s.glosses.iter().take(3).cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default());
                    }
                }
                em.bold(false)?;
                let mut fields: Fields = Vec::new();
                if !m.id.is_empty() {
                    fields.push(("meaning.id", m.id.clone()));
                }
                let domains: Vec<&UbsDomain> = m.domains.iter().flatten().chain(m.sub_domains.iter().flatten()).collect();
                let names: Vec<String> = domains
                    .iter()
                    .filter(|d| !d.domain.trim().is_empty())
                    .map(|d| match d.domain_source.trim() {
                        "" => d.domain.trim().to_string(),
                        from => format!("{} (from {from})", d.domain.trim()),
                    })
                    .collect();
                if !names.is_empty() {
                    em.text(" — ")?;
                    em.italic(true)?;
                    em.text(&names.join(" › "))?;
                    em.italic(false)?;
                }
                for d in &domains {
                    fields.push(("domain", d.domain_code.clone()));
                    if d.domain_source.trim().is_empty() != d.domain_source_code.trim().is_empty() {
                        return Err(Error::Data(format!("{}: meaning {}: a domain's source has a name or a code but not both", e.lemma, m.id)));
                    }
                    if !d.domain_source_code.trim().is_empty() {
                        stats.domain_sources += 1;
                        fields.push(("domain.source", format!("{} {}", d.domain_code, d.domain_source_code.trim())));
                    }
                }
                let entry_code = m.entry_code.as_deref().unwrap_or("").trim();
                if !entry_code.is_empty() {
                    if dict != Dictionary::Greek {
                        return Err(Error::Data(format!("{}: meaning {} has an entry code ({entry_code}), which only the Greek dictionary has had", e.lemma, m.id)));
                    }
                    em.text(&format!(" (LN {entry_code})"))?;
                    fields.push(("ln", entry_code.to_string()));
                }
                match sense {
                    Some(s) => {
                        if s.ai_generated == Some(true) {
                            stats.ai_generated += 1;
                            em.line("indent")?;
                            em.italic(true)?;
                            match s.ai_generated_date.trim() {
                                "" => em.text("(UBS marks this definition as machine-generated)")?,
                                date => em.text(&format!("(UBS marks this definition as machine-generated, {date})"))?,
                            }
                            em.italic(false)?;
                        } else if !s.ai_generated_date.trim().is_empty() {
                            return Err(Error::Data(format!("{}: meaning {} has a machine-generation date but isn't marked machine-generated", e.lemma, m.id)));
                        }
                        if s.human_check_recommended == Some(true) {
                            stats.human_check += 1;
                            em.line("indent")?;
                            em.italic(true)?;
                            em.text("(UBS recommends that a person check this definition)")?;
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
                        if let Some(v) = edited(&s.last_edited, &s.last_edited_by) {
                            fields.push(("ubs.edited", v));
                        }
                    }
                    None => stats.without_sense += 1,
                }
                let forms_label = if dict == Dictionary::Hebrew { "Stems and forms:" } else { "Forms:" };
                for (label, list) in [
                    (forms_label, &m.forms),
                    ("Valency:", &m.valencies),
                    ("Collocations:", &m.collocations),
                    ("Synonyms:", &m.synonyms),
                    ("Antonyms:", &m.antonyms),
                ] {
                    let items: Vec<&str> = list.iter().flatten().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                    if !items.is_empty() {
                        if label == "Valency:" {
                            stats.valencies += 1;
                        }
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
                let links: Vec<&str> = m.links.iter().flatten().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                if !links.is_empty() {
                    stats.links += links.len();
                    em.line("indent")?;
                    em.text(&format!("See: {}", links.iter().map(|l| link_text(l)).collect::<Result<Vec<_>>>()?.join("; ")))?;
                    fields.extend(links.iter().map(|l| ("ubs.link", l.to_string())));
                }
                let rs = m.references.as_deref().unwrap_or_default();
                let places = distinct_places(rs);
                if places > 0 {
                    em.line("indent")?;
                    em.text(&format!("{} ({places}): ", if places == 1 { "Reference" } else { "References" }))?;
                    reference_list(&mut em, rs, dict, &mut refs, &mut stats)?;
                }
                spans.push((mark, em.mark()?, fields));
            }
            let related: Vec<String> = bf.related_lemmas.iter().flatten().filter_map(|r| related_text(r, &lang, &mut stats)).collect();
            if !related.is_empty() {
                em.line("line")?;
                em.text("Related words: ")?;
                em.italic(true)?;
                em.text(&word_list(&related.iter().map(String::as_str).collect::<Vec<_>>()))?;
                em.italic(false)?;
            }
            let related_names: Vec<String> = bf.related_names.iter().flatten().filter_map(|r| related_text(r, &lang, &mut stats)).collect();
            if !related_names.is_empty() {
                stats.related_names += 1;
                em.line("line")?;
                em.text("Related names: ")?;
                em.italic(true)?;
                em.text(&word_list(&related_names.iter().map(String::as_str).collect::<Vec<_>>()))?;
                em.italic(false)?;
            }
            let see: Vec<&str> = bf.cross_references.iter().flatten().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
            if !see.is_empty() {
                stats.cross_references += 1;
                em.line("line")?;
                em.text("See also: ")?;
                em.italic(true)?;
                em.text(&word_list(&see))?;
                em.italic(false)?;
            }
            let names: Vec<&str> = bf.meanings_of_name.iter().flatten().filter(|m| m.language_code == lang).map(|m| m.meaning.trim()).filter(|m| !m.is_empty()).collect();
            if !names.is_empty() {
                em.line("line")?;
                em.text(&format!("Meaning of the name: {}", names.join("; ")))?;
            }
            let online: Vec<&str> = bf.base_form_links.iter().flatten().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
            if !online.is_empty() {
                stats.links += online.len();
                em.line("line")?;
                em.text(&format!("Online: {}", online.join(" ")))?;
                bf_fields.extend(online.iter().map(|l| ("ubs.link", l.to_string())));
            }
            spans.push((bf_start, em.mark()?, bf_fields));
        }
        let notes: Vec<&UbsNote> = e.notes.iter().flatten().filter(|n| n.language_code == lang && !n.content.trim().is_empty()).collect();
        stats.other_language += e.notes.iter().flatten().filter(|n| n.language_code != lang && !n.content.trim().is_empty()).count();
        if !notes.is_empty() {
            em.line("line")?;
            em.bold(true)?;
            em.text("Notes")?;
            em.bold(false)?;
            for note in notes {
                let mark = em.mark()?;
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
                spans.push((mark, em.mark()?, edited(&note.last_edited, &note.last_edited_by).map(|v| ("ubs.edited", v)).into_iter().collect()));
            }
        }
        let online: Vec<&str> = e.main_links.iter().flatten().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if !online.is_empty() {
            stats.links += online.len();
            em.line("line")?;
            em.text(&format!("Online: {}", online.join(" ")))?;
            entry_fields.extend(online.iter().map(|l| ("ubs.link", l.to_string())));
        }
        if e.in_lxx {
            stats.in_lxx += 1;
            em.line("line")?;
            em.text("Also in the Septuagint.")?;
            entry_fields.push(("ubs.lxx", "1".into()));
        }
        if e.has_aramaic {
            stats.aramaic += 1;
            em.line("line")?;
            em.text("Also in the Aramaic of the Old Testament.")?;
            entry_fields.push(("ubs.aramaic", "1".into()));
        }
        let note = e.contributor_note.as_deref().unwrap_or("").trim();
        if !note.is_empty() {
            stats.contributor_notes += 1;
            em.line("line")?;
            em.text(&format!("Contributor's note: {note}"))?;
        }
        for (label, layer, list) in [("Written by", "author", &e.authors), ("Contributors", "contributor", &e.contributors)] {
            let names: Vec<&str> = list.iter().flatten().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
            if !names.is_empty() {
                em.line("line")?;
                em.italic(true)?;
                em.text(&format!("{label}: {}", names.join("; ")))?;
                em.italic(false)?;
                entry_fields.extend(names.iter().map(|n| (layer, n.to_string())));
            }
        }
        if !e.version.trim().is_empty() {
            entry_fields.push(("ubs.version", e.version.trim().to_string()));
        }
        if em.mark()? == 0 {
            // nothing but a headword: the headword is the text
            em.text(&e.lemma)?;
        }
        let ranges: Vec<(i64, i64, Fields)> = spans.into_iter().filter_map(|(a, b, f)| em.range(a, b).map(|(x, y)| (x, y, f))).collect();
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
                let mut done = BTreeSet::new();
                for (layer, v) in entry_fields {
                    if done.insert((layer, v.clone())) {
                        em.w.add_span_attr(layer, f, l, &v)?;
                    }
                }
                for (sf, sl, fields) in ranges {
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
        let r = UbsRef::parse("02200200501020304").unwrap();
        assert_eq!((r.osis().as_str(), r.words.as_str()), ("Song.2.5", "01020304"), "several word positions");
        assert_eq!(UbsRef::parse("04200400100000").unwrap().words, "", "zeros: no particular word");
        assert_eq!(UbsRef::parse("042004001").unwrap().words, "");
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
    fn field_texts() {
        let mut st = Stats::default();
        let loc = |l: &str, m: &str| UbsLocalized { language_code: l.into(), meaning: m.into() };
        let infl = |form: &str, real: &[&str], comments: Vec<UbsLocalized>| UbsInflection {
            lemma: String::new(),
            base_form_index: 1,
            form: form.into(),
            realizations: real.iter().map(|s| s.to_string()).collect(),
            comments,
        };
        assert_eq!(inflection_text(&infl("aor.", &["ἤγαγον"], vec![]), "en", &mut st).as_deref(), Some("aor. ἤγαγον"));
        assert_eq!(inflection_text(&infl("", &["-ου"], vec![]), "en", &mut st).as_deref(), Some("-ου"));
        assert_eq!(inflection_text(&infl("", &[], vec![loc("en", "indeclinable")]), "en", &mut st).as_deref(), Some("indeclinable"));
        assert_eq!(inflection_text(&infl("fut.", &["ἀπολέσω", "ἀπολῶ"], vec![loc("en", "rare")]), "en", &mut st).as_deref(), Some("fut. ἀπολέσω, ἀπολῶ (rare)"));
        assert_eq!(inflection_text(&infl("", &[], vec![]), "en", &mut st), None);
        let rel = UbsRelated { word: "ἁδρός".into(), word_senses: vec![loc("en", "ripeness, abundance"), loc("zh-Hant", "成熟")] };
        assert_eq!(related_text(&rel, "en", &mut st).as_deref(), Some("ἁδρός (ripeness, abundance)"));
        assert_eq!(st.other_language, 1, "the Chinese gloss is counted, not dropped quietly");
        assert_eq!(edited("2021-05-24 13:06:09", ""), Some("2021-05-24 13:06:09".into()));
        assert_eq!(edited("2021-05-24", "RdB"), Some("2021-05-24 by RdB".into()));
        assert_eq!(edited(" ", ""), None);
        assert_eq!(link_text("Flora:5.1.3").unwrap(), "UBS Flora 5.1.3");
        assert_eq!(link_text("realia:5.18").unwrap(), "UBS Realia 5.18");
        assert_eq!(link_text("Nature").unwrap(), "UBS Nature");
        assert_eq!(link_text("SAHD@https://example.org/x.pdf").unwrap(), "SAHD: https://example.org/x.pdf");
        assert!(link_text("Maps:3").is_err(), "an unknown handbook is refused");
        assert!(link_text("SAHD@javascript:x").is_err());
    }

    /// A tiny dictionary in UBS's shape, written where UBS's file names it.
    fn import_json(json: &str) -> Result<(Stats, PathBuf)> {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("sheaf-ubs-test-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("UBSHebrewDic-v0.9.4-en.JSON");
        std::fs::write(&file, json).unwrap();
        let out = dir.join("out.sheaf");
        let stats = import(&Source { json: &file, revision: "0123456789abcdef", check_bibles: &[] }, &out)?;
        Ok((stats, out))
    }

    fn entry(extra: &str, meaning_extra: &str) -> String {
        entry_with("א", extra, meaning_extra)
    }

    fn entry_with(alpha: &str, extra: &str, meaning_extra: &str) -> String {
        format!(
            r#"[{{"MainId":"000001000000000","Lemma":"אֵב","Version":"5","HasAramaic":true,"AlphaPos":"{alpha}","StrongCodes":["H0003"],
               "Authors":["A. Writer",""],"AlternateLemmas":["אֶב"],"MainLinks":["https://example.org/ab"],{extra}
               "BaseForms":[{{"BaseFormID":"000001001000000","PartsOfSpeech":["noun m"],
                 "LEXMeanings":[
                   {{"LEXID":"000001001001000","LEXIndent":0,"LEXDomains":[{{"DomainCode":"001002008","Domain":"Vegetation","DomainSource":"","DomainSourceCode":""}}],
                     "LEXValencies":["v X"],"LEXLinks":["Flora:5.1.3"],
                     "LEXSenses":[{{"LanguageCode":"en","LastEdited":"2020-05-18","Glosses":["blossom"],"DefinitionShort":"= part of a plant"}}],
                     "LEXReferences":["022006011000016"]{meaning_extra}}},
                   {{"LEXID":"000001001002000","LEXIndent":1,"LEXDomains":[{{"DomainCode":"001003001003004","Domain":"Fruits","DomainSource":"Vegetation","DomainSourceCode":"001002008"}}],
                     "LEXSenses":[{{"LanguageCode":"en","Glosses":["fruit"]}}]}}]}}]}}]"#
        )
    }

    #[test]
    fn every_field_is_placed() {
        let (st, out) = import_json(&entry("", "")).unwrap();
        assert_eq!((st.alternate_lemmas, st.valencies, st.domain_sources, st.links, st.aramaic, st.sub_meanings, st.word_positions), (1, 1, 1, 2, 1, 1, 1));
        let res = Resource::open(&out).unwrap();
        let text = res.verse_exact("lexicon.ubs-hebrew", "000001000000000").unwrap().text();
        for want in ["Also written: אֶב", "1. blossom — Vegetation", "Valency: v X", "See: UBS Flora 5.1.3", "1.1. fruit — Fruits (from Vegetation)", "Online: https://example.org/ab", "Also in the Aramaic", "Written by: A. Writer"] {
            assert!(text.contains(want), "{want:?} missing from {text:?}");
        }
        assert!(!text.contains("A. Writer;"), "empty author names are left out");
    }

    #[test]
    fn unknown_and_newly_filled_fields_are_refused() {
        let Err(e) = import_json(&entry(r#""Etymology":"x","#, "")) else { panic!("an unknown field was accepted") };
        assert!(e.to_string().contains("Etymology"), "{e}");
        let Err(e) = import_json(&entry(r#""Dates":["2020"],"#, "")) else { panic!("a filled Dates was accepted") };
        assert!(e.to_string().contains("Dates"), "{e}");
        let Err(e) = import_json(&entry("", r#","LEXImages":["a.jpg"]"#)) else { panic!("a filled LEXImages was accepted") };
        assert!(e.to_string().contains("LEXImages"), "{e}");
        let Err(e) = import_json(&entry_with("ב", "", "")) else { panic!("a wrong AlphaPos was accepted") };
        assert!(e.to_string().contains("AlphaPos"), "{e}");
    }

    #[test]
    fn indent_corrections_are_checked() {
        let m: UbsMeaning = serde_json::from_str(r#"{"LEXID":"005491001035000","LEXIndent":1}"#).unwrap();
        let mut st = Stats::default();
        assert!(indent_of(&m, "עמד", &mut st).is_err(), "a correction that no longer fits fails");
        let m: UbsMeaning = serde_json::from_str(r#"{"LEXID":"005491001035000","LEXIndent":0}"#).unwrap();
        assert_eq!(indent_of(&m, "עמד", &mut st).unwrap(), 2);
    }

    #[test]
    fn file_names() {
        assert_eq!(Dictionary::from_file_name("UBSGreekNTDic-v1.1-en.JSON"), Some((Dictionary::Greek, "1.1".into(), "en".into())));
        assert_eq!(Dictionary::from_file_name("UBSHebrewDic-v0.9.4-zh-hant.JSON"), Some((Dictionary::Hebrew, "0.9.4".into(), "zh-hant".into())));
        assert_eq!(Dictionary::from_file_name("UBSHebrewDicLexicalDomains-v0.9.4-en.JSON"), None);
    }
}
