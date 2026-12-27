//! Import the Open Scriptures Hebrew Bible (OSHB, <https://github.com/openscriptures/morphhb>)
//! into a Sheaf resource.
//!
//! Source licensing: WLC text is public domain; OSHB lemma and morphology
//! are CC BY 4.0 ("Original work of the Open Scriptures Hebrew Bible
//! available at https://github.com/openscriptures/morphhb").
//!
//! What is imported:
//! - every `<w>` in a `<verse>` as a token in the `main` stream (ketiv words
//!   included, flagged in layer `oshb.ketiv`);
//! - qere readings as tokens in the `qere` stream, linked to their ketiv by a
//!   `sheaf_reading` row;
//! - layers: `strongs` (normalised, e.g. `H430`), `lemma.oshb` (raw),
//!   `morph.oshb` (raw), `lang` span runs (`hbo`/`arc`), `source.id` (OSHB word id),
//!   `morpheme.text` (surface with `/` morpheme breaks, when segmented),
//!   `oshb.paragraph` (petuha/setuma after a token), `oshb.note` (WLC
//!   editorial note codes attached to the preceding token);
//! - `VerseMap.xml` as `bible.wlc` -> `bible.kjv` mapping rows, with an
//!   identity default for all other verses.
//!
//! - everything else the files hold (D44): the cantillation structure (`n`,
//!   `oshb.structure`), where KJV verses begin (`oshb.kjv`), other
//!   accentuations as tokens of the `accent` stream linked by `sheaf_reading`
//!   (kind `accent`), exegesis notes, the meanings of the note codes (meta
//!   `layer.oshb.note.value.<code>`), letters in special forms
//!   (`oshb.letter`), marks in qere readings, catchwords that differ from
//!   their words, and the headers' credits and revisions (`resource.credits`,
//!   `provenance.history`). A note, mark, word type or header element of a
//!   kind not known yet fails the import.

use std::path::{Path, PathBuf};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use sheaf_core::{LayerDef, LayerKind, Writer};
use sheaf_refs::{BOOKS, VerseRef, parse_verse};

pub const SCHEME: &str = "bible.wlc";
pub const KJV: &str = "bible.kjv";
const ATTRIBUTION: &str = "Original work of the Open Scriptures Hebrew Bible available at https://github.com/openscriptures/morphhb";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Core(#[from] sheaf_core::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{file}: XML error: {msg}")]
    Xml { file: PathBuf, msg: String },
    #[error("{file}: {msg}")]
    Data { file: PathBuf, msg: String },
    #[error("missing source file {0}")]
    MissingFile(PathBuf),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Statistics reported after an import.
#[derive(Debug, Default)]
pub struct Stats {
    pub books: usize,
    pub verses: usize,
    pub main_tokens: usize,
    pub qere_tokens: usize,
    pub readings: usize,
    pub notes: usize,
    pub ref_map_rows: usize,
    /// places where a KJV verse begins (the OSHB's `KJV:` notes)
    pub kjv_marks: usize,
    /// other accentuations (`x-accent`) and their words
    pub accent_readings: usize,
    pub accent_tokens: usize,
    /// exegesis notes
    pub exegesis: usize,
    /// letters in special forms (large, small, suspended)
    pub letters: usize,
    /// maqqefs and paseqs in qere readings
    pub qere_marks: usize,
    /// catchwords kept because they differ from the words they mark
    pub catchwords: usize,
    /// note codes and their meanings (`layer.oshb.note.value.<code>`), and notes whose text isn't their code's meaning
    pub note_codes: usize,
    pub note_texts: usize,
}

/// Options describing the source checkout (recorded as provenance).
pub struct Source<'a> {
    /// Path to the `wlc/` directory of a morphhb checkout.
    pub wlc_dir: &'a Path,
    /// Source revision, e.g. the git commit of the checkout.
    pub revision: &'a str,
}

/// The 39 OT books in canonical order (OSHB file names are OSIS IDs).
fn ot_books() -> impl Iterator<Item = &'static str> {
    BOOKS.iter().take(39).map(|b| b.osis)
}

pub fn import(src: &Source<'_>, out: &Path) -> Result<Stats> {
    let mut w = Writer::create(out)?;
    begin(&mut w, src.revision)?;
    let mut stats = Stats::default();
    let mut lang = LangRuns::default();
    let mut coded = CodedNotes::new();
    let mut headers: Vec<(&str, Header)> = Vec::new();
    for osis in ot_books() {
        let file = src.wlc_dir.join(format!("{osis}.xml"));
        if !file.exists() {
            return Err(Error::MissingFile(file));
        }
        headers.push((osis, read_header(&file)?));
        import_book(&mut w, &file, &mut stats, &mut lang, &mut coded)?;
        stats.books += 1;
    }
    lang.flush(&mut w)?;
    note_meanings(&mut w, &coded, &mut stats)?;
    let (credits, history) = credits_and_history(&headers).map_err(|msg| Error::Data { file: src.wlc_dir.into(), msg })?;
    w.set_meta("resource.credits", &credits)?;
    w.set_meta("provenance.history", &history)?;
    let map_file = src.wlc_dir.join("VerseMap.xml");
    if !map_file.exists() {
        return Err(Error::MissingFile(map_file));
    }
    stats.ref_map_rows = import_verse_map(&mut w, &map_file)?;
    w.finish()?;
    Ok(stats)
}

/// The resource's metadata, schemes, streams and layers.
fn begin(w: &mut Writer, revision: &str) -> Result<()> {
    let meta: &[(&str, &str)] = &[
        ("resource.id", "org.openscriptures.oshb.wlc"),
        ("resource.title", "Westminster Leningrad Codex with OSHB morphology"),
        ("resource.profile", "bible"),
        ("resource.language", "hbo"),
        ("resource.versification", SCHEME),
        ("license.spdx", "CC-BY-4.0"),
        ("license.attribution", ATTRIBUTION),
        ("license.notes", "WLC text: public domain. OSHB lemma and morphology: CC BY 4.0."),
        ("license.permitted_uses", "display,redistribute,modify,commercial,ai-ingest"),
        ("provenance.source", "https://github.com/openscriptures/morphhb"),
        ("provenance.converter", concat!("sheaf-import-oshb ", env!("CARGO_PKG_VERSION"))),
        ("text.direction", "rtl"),
        ("text.normalization", "source"),
        ("refmap.bible.wlc.bible.kjv.default", "identity"),
    ];
    for (k, v) in meta {
        w.set_meta(k, v)?;
    }
    w.set_meta("resource.version", &format!("4.20+oshb.{}", short(revision)))?;
    w.set_meta("provenance.revision", revision)?;

    w.add_scheme(SCHEME, "bible", "Westminster Leningrad Codex (Hebrew/MT) versification")?;
    w.add_scheme(KJV, "bible", "King James Version versification")?;
    w.add_stream("main", "", "Running text as written (ketiv where ketiv/qere differ)")?;
    w.add_stream("qere", "q", "Qere readings (as read), linked to the ketiv via sheaf_reading")?;
    w.add_stream("accent", "c", "Other accentuations of words (the WLC's x-accent readings), linked to the words via sheaf_reading (kind 'accent')")?;

    let layers = [
        // dense layers are token columns; sparse ones stay in side tables
        ("strongs", LayerKind::TokenCol, true, Some("strongs"), "Strong's numbers (H prefix, no zero padding), one per lexical morpheme", None),
        ("lemma.oshb", LayerKind::TokenCol, false, Some("oshb-lemma"), "OSHB lemma attribute as published (prefix letters, Strong's, disambiguation letters)", Some("CC-BY-4.0")),
        ("morph.oshb", LayerKind::TokenCol, true, Some("oshb-morph"), "OSHB morphology code as published", Some("CC-BY-4.0")),
        ("lang", LayerKind::SpanAttr, false, Some("iso639-3"), "Language runs: hbo (Hebrew) or arc (Aramaic)", None),
        ("source.id", LayerKind::TokenCol, false, None, "OSHB word id", None),
        ("morpheme.text", LayerKind::TokenCol, false, None, "Surface text with '/' between morphemes (only when segmented)", Some("CC-BY-4.0")),
        ("oshb.ketiv", LayerKind::TokenAttr, false, None, "'1' when the word is a ketiv with a qere reading", None),
        ("oshb.paragraph", LayerKind::TokenAttr, false, None, "Paragraph break after this token: 'petuha' or 'setuma'", None),
        ("oshb.note", LayerKind::TokenAttr, false, None, "WLC editorial note code(s) attached after this token; their meanings in meta layer.oshb.note.value.<code>", None),
        ("oshb.note.text", LayerKind::TokenData, false, None, "The text of a WLC note (same seq as its code) where it isn't its code's usual meaning", None),
        ("oshb.structure", LayerKind::TokenCol, false, Some("oshb-structure"), "Cantillation structure as published (the n attribute): on words with disjunctive accents, the verse's major divisions as whole numbers, lower divisions after decimals", Some("CC-BY-4.0")),
        ("oshb.kjv", LayerKind::TokenAttr, false, None, "A KJV verse begins at this word (the OSHB's KJV notes): its reference", Some("CC-BY-4.0")),
        ("oshb.exegesis", LayerKind::TokenData, false, None, "Exegesis note on the word before it, as published: a word divided for exegesis, and how the WLC divides it", Some("CC-BY-4.0")),
        ("oshb.catchword", LayerKind::TokenData, false, None, "A note's catchword where it differs from the words it marks (the ketiv written as one word; an accentuation of its own where the text has two)", None),
        ("oshb.letter", LayerKind::TokenAttr, false, None, "A letter in a special form, as published: its kind (x-large, x-small, x-suspended), its place in the word in characters, the letter(s)", None),
        ("oshb.seg.subtype", LayerKind::TokenAttr, false, None, "The mark after the word and its subtype, as published (x-maqqef x-ketiv: a maqqef of the ketiv)", None),
    ];
    for (id, kind, search, vs, desc, lic) in layers {
        let attribution = lic.map(|_| ATTRIBUTION);
        w.add_layer(&LayerDef { id, kind, search, value_scheme: vs, description: desc, license: lic, attribution })?;
    }

    Ok(())
}

/// Each code's meaning is the text its notes have most (meta `layer.oshb.note.value.<code>`); other texts stay with their note.
fn note_meanings(w: &mut Writer, coded: &CodedNotes, stats: &mut Stats) -> Result<()> {
    let mut texts: std::collections::BTreeMap<&str, std::collections::BTreeMap<&str, usize>> = Default::default();
    for (_, _, code, text) in coded {
        *texts.entry(code).or_default().entry(text).or_default() += 1;
    }
    let meaning: std::collections::BTreeMap<&str, &str> =
        texts.iter().map(|(c, t)| (*c, t.iter().max_by_key(|(text, n)| (**n, std::cmp::Reverse(**text))).map(|(text, _)| *text).unwrap_or(""))).collect();
    for (c, m) in &meaning {
        w.set_meta(&format!("layer.oshb.note.value.{c}"), m)?;
        stats.note_codes += 1;
    }
    for (pos, seq, code, text) in coded {
        if meaning.get(code.as_str()) != Some(&text.as_str()) {
            w.add_token_value("oshb.note.text", *pos, *seq, text)?;
            stats.note_texts += 1;
        }
    }
    Ok(())
}

/// A revision in a header: date, by whom, what.
type Revision = (String, String, String);

/// An element being read: its name, attributes and text.
type Element = (String, Vec<(String, String)>, String);

/// A book's OSIS header: the works it names (as lines, in order) and its revisions.
#[derive(Default)]
struct Header {
    works: Vec<String>,
    revisions: Vec<Revision>,
}

/// Read a book's `<header>`: its `<work>`s and `<revisionDesc>`s. Anything else in it fails the import.
fn read_header(file: &Path) -> Result<Header> {
    let xml_err = |e: quick_xml::Error| Error::Xml { file: file.into(), msg: e.to_string() };
    let data_err = |msg: String| Error::Data { file: file.into(), msg };
    let mut reader = Reader::from_file(file).map_err(xml_err)?;
    let mut buf = Vec::new();
    let mut h = Header::default();
    let mut path: Vec<String> = Vec::new();
    // the element being read and its attributes
    let mut el: Option<Element> = None;
    let mut work: Vec<String> = Vec::new();
    let mut rev = (String::new(), String::new(), String::new());
    loop {
        match reader.read_event_into(&mut buf).map_err(xml_err)? {
            ref ev @ (Event::Start(ref e) | Event::Empty(ref e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                let empty = matches!(ev, Event::Empty(_));
                let mut attrs: Vec<(String, String)> = Vec::new();
                for a in e.attributes() {
                    let a = a.map_err(|err| data_err(err.to_string()))?;
                    let v = a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map_err(|err| data_err(err.to_string()))?;
                    attrs.push((String::from_utf8_lossy(a.key.as_ref()).to_string(), v.into_owned()));
                }
                if name == "div" {
                    break;
                }
                let inside = path.last().map(String::as_str);
                match (inside, name.as_str()) {
                    (Some("header"), "work") => {
                        let a: Vec<String> = attrs.iter().map(|(k, v)| format!("{k}={v}")).collect();
                        work = vec![format!("work {}", a.join(" "))];
                    }
                    (Some("header"), "revisionDesc") => rev = (String::new(), attrs.iter().find(|(k, _)| k == "resp").map(|(_, v)| v.clone()).unwrap_or_default(), String::new()),
                    (Some("header"), "workPrefix") => {
                        let a: Vec<String> = attrs.iter().map(|(k, v)| format!("{k}={v}")).collect();
                        h.works.push(format!("workPrefix {}", a.join(" ")));
                    }
                    (Some("work") | Some("revisionDesc"), _) => el = Some((name.clone(), attrs, String::new())),
                    (Some("osis") | Some("osisText") | None, _) | (Some("header"), _) if ["osis", "osisText", "header"].contains(&name.as_str()) => {}
                    _ => return Err(data_err(format!("<{name}> in a book's header, not known yet"))),
                }
                if empty {
                    if name != "workPrefix" {
                        return Err(data_err(format!("an empty <{name}> in a book's header, not known yet")));
                    }
                } else {
                    path.push(name);
                }
            }
            Event::Text(ref t) => {
                if let Some((_, _, text)) = el.as_mut() {
                    text.push_str(&t.decode().map_err(|e| data_err(e.to_string()))?);
                }
            }
            Event::End(ref e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                path.pop();
                match name.as_str() {
                    "work" => h.works.push(work.join("; ")),
                    "revisionDesc" => h.revisions.push(std::mem::take(&mut rev)),
                    "header" => break,
                    _ => {
                        if let Some((n, attrs, text)) = el.take() {
                            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                            match (path.last().map(String::as_str), n.as_str()) {
                                (Some("revisionDesc"), "date") => rev.0 = text,
                                (Some("revisionDesc"), "p") => rev.2 = text,
                                (Some("revisionDesc"), _) => return Err(data_err(format!("<{n}> in a revisionDesc, not known yet"))),
                                _ => {
                                    let a: Vec<String> = attrs.iter().map(|(k, v)| format!("{k}={v}")).collect();
                                    work.push(if a.is_empty() { format!("{n}: {text}") } else { format!("{n} ({}): {text}", a.join(" ")) });
                                }
                            }
                        }
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(h)
}

/// The books' headers as `resource.credits` (the works and the people named, the same in every
/// book) and `provenance.history` (the revisions, each with the books it names when not all).
fn credits_and_history(headers: &[(&str, Header)]) -> std::result::Result<(String, String), String> {
    let first = &headers.first().ok_or("no books")?.1;
    if first.works.is_empty() {
        return Err("the books' headers name no works".into());
    }
    if let Some((b, _)) = headers.iter().find(|(_, h)| h.works != first.works) {
        return Err(format!("{b}'s header names other works or people than {}'s: keep each book's", headers[0].0));
    }
    let credits = first.works.join("\n");
    let mut revs: Vec<(&Revision, Vec<&str>)> = Vec::new();
    for (b, h) in headers {
        for r in &h.revisions {
            match revs.iter_mut().find(|(x, _)| *x == r) {
                Some((_, books)) => books.push(b),
                None => revs.push((r, vec![b])),
            }
        }
    }
    // newest first, by the date's numbers (2018.12.15 after 2018.4.23)
    let date = |d: &str| d.split('.').map(|n| n.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    revs.sort_by_key(|r| std::cmp::Reverse(date(&r.0.0)));
    let history = revs
        .iter()
        .map(|((date, resp, what), books)| {
            let on = if books.len() == headers.len() { String::new() } else { format!(" ({})", books.join(", ")) };
            format!("{date} {resp}: {what}{on}")
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok((credits, history))
}

fn short(rev: &str) -> &str {
    &rev[..rev.len().min(12)]
}

fn attr(e: &BytesStart<'_>, name: &str, file: &Path) -> Result<Option<String>> {
    match e.try_get_attribute(name) {
        Ok(Some(a)) => a
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map(|v| Some(v.into_owned()))
            .map_err(|err| Error::Xml { file: file.into(), msg: err.to_string() }),
        Ok(None) => Ok(None),
        Err(err) => Err(Error::Xml { file: file.into(), msg: err.to_string() }),
    }
}

pub use sheaf_core::text::hebrew_norm;

/// Normalise an OSHB lemma attribute into Strong's numbers:
/// `"b/7225"` -> `["H7225"]`, `"1254 a"` -> `["H1254"]`, `"c/d/430"` -> `["H430"]`,
/// `"1130+"` -> `["H1130"]`. Prefix letters carry no Strong's number.
pub fn strongs_from_lemma(lemma: &str) -> Vec<String> {
    lemma
        .split('/')
        .filter_map(|part| {
            let digits: String = part.trim().chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                return None;
            }
            let n: u32 = digits.parse().ok()?;
            Some(format!("H{n}"))
        })
        .collect()
}

struct WordAttrs {
    lemma: Option<String>,
    morph: Option<String>,
    id: Option<String>,
    /// the cantillation structure
    n: Option<String>,
    ketiv: bool,
}

#[derive(Default)]
struct VerseState {
    r: Option<VerseRef>,
    first: Option<i64>,
    last: Option<i64>,
    n: u32,
    qn: u32,
}

/// Accumulates contiguous runs of tokens in the same language, written as
/// `lang` span values.
#[derive(Default)]
struct LangRuns {
    run: Option<(i64, i64, &'static str)>,
}

impl LangRuns {
    fn push(&mut self, w: &mut Writer, pos: i64, lang: &'static str) -> Result<()> {
        match &mut self.run {
            Some((_, last, l)) if *l == lang && *last + 1 == pos => *last = pos,
            _ => {
                self.flush(w)?;
                self.run = Some((pos, pos, lang));
            }
        }
        Ok(())
    }

    fn flush(&mut self, w: &mut Writer) -> Result<()> {
        if let Some((first, last, l)) = self.run.take() {
            w.add_span_attr("lang", first, last, l)?;
        }
        Ok(())
    }
}

/// A note in a verse, by what it holds.
#[derive(Clone, Copy, PartialEq)]
enum NoteKind {
    /// ketiv and qere (`type="variant"`)
    Variant,
    /// another accentuation of the words before it (`type="alternative"`, `x-accent`)
    Alternative,
    /// how a word is divided (`type="exegesis"`)
    Exegesis,
    /// a WLC note with its code (`n`)
    Coded,
    /// `KJV:<ref>`: where a KJV verse begins
    Kjv,
}

/// A main-stream token of the current verse: its position and its text with `/` between morphemes.
struct MainWord {
    pos: i64,
    raw: String,
    after: String,
    lang: Option<&'static str>,
}

/// Coded WLC notes: (token, seq, code, text), their meanings decided at the end.
pub(crate) type CodedNotes = Vec<(i64, i64, String, String)>;

/// The words a catchword or reading is made of (split at spaces and maqqefs).
fn word_count(s: &str) -> usize {
    s.split(|c: char| c.is_whitespace() || c == '\u{05be}').filter(|p| !p.is_empty()).count()
}

/// Tokens as `text` and `after`, joined as they are shown, for comparing with a catchword (`same_words`).
fn shown(words: &[&MainWord]) -> String {
    words.iter().map(|m| format!("{}{}", m.raw, m.after)).collect()
}

/// Is a catchword the words it marks? Morpheme marks (`/`, the OSHB's own) and the marks after the last word don't count.
fn same_words(catch: &str, words: &str) -> bool {
    let norm = |s: &str| {
        let s: String = s.chars().filter(|c| *c != '/').collect();
        s.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['\u{05be}', '\u{05c3}', '\u{05c0}', ' ']).to_string()
    };
    norm(catch) == norm(words)
}

fn import_book(w: &mut Writer, file: &Path, stats: &mut Stats, lang_runs: &mut LangRuns, coded: &mut CodedNotes) -> Result<()> {
    let xml_err = |e: quick_xml::Error| Error::Xml { file: file.into(), msg: e.to_string() };
    let data_err = |msg: String| Error::Data { file: file.into(), msg };

    let mut reader = Reader::from_file(file).map_err(xml_err)?;
    let mut buf = Vec::new();

    let mut verse = VerseState::default();
    // last main-stream token and its current `after`; the last qere token and its `after`
    let mut last_main: Option<(i64, String)> = None;
    let mut last_qere: Option<(i64, String)> = None;
    // the verse's main-stream words so far
    let mut verse_words: Vec<MainWord> = Vec::new();
    // ketiv tokens waiting for their variant note
    let mut pending_ketiv: Vec<i64> = Vec::new();
    // a KJV verse that begins at the next word
    let mut pending_kjv: Option<String> = None;
    // inside <w>: its attributes, its text, and letters in special forms (kind, start, end in the text)
    let mut word: Option<(WordAttrs, String)> = None;
    let mut letters: Vec<(String, usize, Option<usize>)> = Vec::new();
    // note handling
    let mut note_depth = 0u32;
    let mut note: Option<(NoteKind, Option<String>)> = None;
    let mut note_text = String::new();
    let mut catch_text = String::new();
    let mut in_qere = false;
    let mut in_catchword = false;
    let mut qere_tokens: Vec<i64> = Vec::new();
    // seg outside <w>: (type, subType, text)
    let mut seg: Option<(String, Option<String>, String)> = None;
    // (token pos, last seq) for multi-valued note codes
    let mut note_seq: Option<(i64, i64)> = None;

    loop {
        let ev = reader.read_event_into(&mut buf).map_err(xml_err)?;
        match ev {
            Event::Start(ref e) => match e.local_name().as_ref() {
                b"verse" => {
                    let id = attr(e, "osisID", file)?.ok_or_else(|| data_err("verse without osisID".into()))?;
                    let r = parse_verse(&id).map_err(|err| data_err(format!("bad verse osisID {id:?}: {err}")))?;
                    verse = VerseState { r: Some(r), ..Default::default() };
                    verse_words.clear();
                }
                b"note" => {
                    note_depth += 1;
                    if note_depth == 1 {
                        let ty = attr(e, "type", file)?;
                        let code = attr(e, "n", file)?;
                        let kind = match (ty.as_deref(), &code) {
                            (Some("variant"), None) => NoteKind::Variant,
                            (Some("alternative"), None) => NoteKind::Alternative,
                            (Some("exegesis"), None) => NoteKind::Exegesis,
                            (None, Some(_)) => NoteKind::Coded,
                            (None, None) => NoteKind::Kjv,
                            _ => return Err(data_err(format!("a note of a kind not known yet (type {ty:?}, n {code:?}) in {:?}", verse.r.map(|r| r.osis())))),
                        };
                        note = Some((kind, code));
                        note_text.clear();
                        catch_text.clear();
                    }
                }
                b"catchWord" if note_depth > 0 => in_catchword = true,
                b"rdg" if note.as_ref().is_some_and(|(k, _)| *k == NoteKind::Variant) => {
                    if attr(e, "type", file)?.as_deref() == Some("x-qere") {
                        in_qere = true;
                    }
                }
                b"rdg" if note.as_ref().is_some_and(|(k, _)| *k == NoteKind::Alternative) => {
                    let ty = attr(e, "type", file)?;
                    if ty.as_deref() != Some("x-accent") {
                        return Err(data_err(format!("an alternative reading of type {ty:?} in {:?}", verse.r.map(|r| r.osis()))));
                    }
                }
                b"w" if note_depth == 0 || in_qere => {
                    if word.is_some() {
                        return Err(data_err("nested <w>".into()));
                    }
                    let ketiv = match attr(e, "type", file)?.as_deref() {
                        Some("x-ketiv") => true,
                        None => false,
                        Some(t) => return Err(data_err(format!("a word of type {t:?}, not known yet"))),
                    };
                    word = Some((
                        WordAttrs { lemma: attr(e, "lemma", file)?, morph: attr(e, "morph", file)?, id: attr(e, "id", file)?, n: attr(e, "n", file)?, ketiv },
                        String::new(),
                    ));
                    letters.clear();
                }
                b"seg" if word.is_some() => {
                    let ty = attr(e, "type", file)?.unwrap_or_default();
                    let at = word.as_ref().map_or(0, |(_, t)| t.len());
                    letters.push((ty, at, None));
                }
                b"seg" if note_depth == 0 || in_qere => {
                    let ty = attr(e, "type", file)?.unwrap_or_default();
                    seg = Some((ty, attr(e, "subType", file)?, String::new()));
                }
                _ => {}
            },
            Event::Text(ref t) => {
                let text = t.decode().map_err(|e| data_err(e.to_string()))?;
                if in_catchword {
                    catch_text.push_str(&text);
                } else if let Some((_, wt)) = word.as_mut() {
                    wt.push_str(&text);
                } else if let Some((_, _, st)) = seg.as_mut() {
                    st.push_str(&text);
                } else if note_depth > 0 {
                    note_text.push_str(&text);
                }
            }
            Event::GeneralRef(ref r) => {
                if word.is_some() || seg.is_some() || note_depth > 0 {
                    return Err(data_err(format!("unexpected entity reference &{};", String::from_utf8_lossy(r))));
                }
            }
            Event::End(ref e) => match e.local_name().as_ref() {
                b"seg" if word.is_some() => {
                    let end = word.as_ref().map_or(0, |(_, t)| t.len());
                    let open = letters.iter_mut().rev().find(|l| l.2.is_none()).ok_or_else(|| data_err("</seg> without <seg>".into()))?;
                    open.2 = Some(end);
                }
                b"w" if word.is_some() => {
                    let (a, raw) = word.take().unwrap();
                    let r = verse.r.ok_or_else(|| data_err("<w> outside a verse".into()))?;
                    // letters in special forms, by their place in the word as shown (without '/')
                    let lead = raw.len() - raw.trim_start().len();
                    let marks: Vec<String> = letters
                        .drain(..)
                        .map(|(ty, start, end)| {
                            let end = end.unwrap_or(raw.len());
                            let before = raw[..start].get(lead.min(start)..).unwrap_or("");
                            let at = before.chars().filter(|c| *c != '/').count();
                            format!("{ty} {at} {}", &raw[start..end])
                        })
                        .collect();
                    let raw = raw.trim().to_string();
                    if raw.is_empty() {
                        return Err(data_err(format!("empty word in {}", r.osis())));
                    }
                    let surface: String = raw.chars().filter(|c| *c != '/').collect();
                    let pos = if in_qere {
                        verse.qn += 1;
                        let pos = w.push_token("qere", &surface, " ")?;
                        qere_tokens.push(pos);
                        verse.first.get_or_insert(pos);
                        verse.last = Some(pos);
                        last_qere = Some((pos, " ".into()));
                        stats.qere_tokens += 1;
                        pos
                    } else {
                        verse.n += 1;
                        let pos = w.push_token("main", &surface, " ")?;
                        verse.first.get_or_insert(pos);
                        verse.last = Some(pos);
                        last_main = Some((pos, " ".into()));
                        verse_words.push(MainWord { pos, raw: raw.clone(), after: " ".into(), lang: None });
                        if a.ketiv {
                            pending_ketiv.push(pos);
                            w.add_token_value("oshb.ketiv", pos, 0, "1")?;
                        } else {
                            pending_ketiv.clear();
                        }
                        if let Some(k) = pending_kjv.take() {
                            w.add_token_value("oshb.kjv", pos, 0, &k)?;
                            stats.kjv_marks += 1;
                        }
                        stats.main_tokens += 1;
                        pos
                    };
                    if let Some(lemma) = &a.lemma {
                        w.add_token_value("lemma.oshb", pos, 0, lemma)?;
                        for (i, s) in strongs_from_lemma(lemma).iter().enumerate() {
                            w.add_token_value("strongs", pos, i as i64, s)?;
                        }
                    }
                    if let Some(m) = &a.morph {
                        w.add_token_value("morph.oshb", pos, 0, m)?;
                        let lang = match m.chars().next() {
                            Some('H') => "hbo",
                            Some('A') => "arc",
                            _ => return Err(data_err(format!("unknown language prefix in morph {m:?} at {}", r.osis()))),
                        };
                        lang_runs.push(w, pos, lang)?;
                        if let Some(m) = verse_words.last_mut().filter(|m| m.pos == pos) {
                            m.lang = Some(lang);
                        }
                    }
                    if let Some(id) = &a.id {
                        w.add_token_value("source.id", pos, 0, id)?;
                    }
                    if let Some(n) = &a.n {
                        w.add_token_value("oshb.structure", pos, 0, n)?;
                    }
                    for (i, m) in marks.iter().enumerate() {
                        w.add_token_value("oshb.letter", pos, i as i64, m)?;
                        stats.letters += 1;
                    }
                    if raw.contains('/') {
                        w.add_token_value("morpheme.text", pos, 0, &raw)?;
                    }
                }
                b"seg" if seg.is_some() => {
                    let (ty, subtype, text) = seg.take().unwrap();
                    let target = if in_qere { last_qere.as_mut() } else { last_main.as_mut() };
                    let (pos, after) = target.ok_or_else(|| data_err(format!("<seg type={ty:?}> before any word")))?;
                    let base = after.trim_end().to_string();
                    let new_after = match ty.as_str() {
                        "x-maqqef" => format!("{base}{text}"),
                        "x-sof-pasuq" => format!("{base}{text} "),
                        "x-pe" | "x-samekh" => {
                            let kind = if ty == "x-pe" { "petuha" } else { "setuma" };
                            w.add_token_value("oshb.paragraph", *pos, 0, kind)?;
                            format!("{base} {text} ")
                        }
                        "x-paseq" | "x-reversednun" => format!("{base} {text} "),
                        _ => return Err(data_err(format!("a mark of type {ty:?}, not known yet"))),
                    };
                    if let Some(s) = subtype {
                        w.add_token_value("oshb.seg.subtype", *pos, 0, &format!("{ty} {s}"))?;
                    }
                    if in_qere {
                        stats.qere_marks += 1;
                    }
                    if !in_qere && let Some(m) = verse_words.iter_mut().rev().find(|m| m.pos == *pos) {
                        m.after = new_after.clone();
                    }
                    *after = new_after.clone();
                    w.set_after(*pos, &new_after)?;
                }
                b"catchWord" => in_catchword = false,
                b"rdg" => in_qere = false,
                b"note" if note_depth > 0 => {
                    note_depth -= 1;
                    if note_depth > 0 {
                        continue;
                    }
                    let (kind, code) = note.take().expect("a note was opened");
                    let osis = verse.r.map(|r| r.osis()).unwrap_or_default();
                    let text = note_text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let catch = catch_text.split_whitespace().collect::<Vec<_>>().join(" ");
                    match kind {
                        NoteKind::Variant => {
                            if !text.is_empty() {
                                return Err(data_err(format!("text {text:?} in a ketiv/qere note in {osis}")));
                            }
                            let base = range(&pending_ketiv);
                            let alt = range(&qere_tokens);
                            if base.is_none() && alt.is_none() {
                                return Err(data_err(format!("variant note with neither ketiv nor qere in {osis}")));
                            }
                            if !catch.is_empty() {
                                let ketiv: Vec<&MainWord> = verse_words.iter().filter(|m| pending_ketiv.contains(&m.pos)).collect();
                                if ketiv.is_empty() {
                                    return Err(data_err(format!("a catchword {catch:?} with no ketiv in {osis}")));
                                }
                                if !same_words(&catch, &shown(&ketiv)) {
                                    w.add_token_value("oshb.catchword", ketiv[0].pos, 0, &catch)?;
                                    stats.catchwords += 1;
                                }
                            }
                            w.add_reading("qere", base, alt)?;
                            stats.readings += 1;
                            pending_ketiv.clear();
                            qere_tokens.clear();
                            last_qere = None;
                        }
                        NoteKind::Alternative => {
                            // the words it reads differently: as many as the catchword has, before the note
                            let k = word_count(&catch);
                            if k == 0 || k > verse_words.len() {
                                return Err(data_err(format!("an alternative reading whose catchword {catch:?} isn't the words before it in {osis}")));
                            }
                            let base: Vec<&MainWord> = verse_words[verse_words.len() - k..].iter().collect();
                            let consonants = |s: &str| hebrew_norm(s);
                            let base_text: String = base.iter().map(|m| m.raw.as_str()).collect();
                            if consonants(&base_text) != consonants(&catch) {
                                return Err(data_err(format!("an alternative reading's catchword {catch:?} isn't the words before it ({base_text:?}) in {osis}")));
                            }
                            if !same_words(&catch, &shown(&base)) {
                                w.add_token_value("oshb.catchword", base[0].pos, 0, &catch)?;
                                stats.catchwords += 1;
                            }
                            if text.is_empty() {
                                return Err(data_err(format!("an empty alternative reading in {osis}")));
                            }
                            let mut alt = Vec::new();
                            for piece in text.split(' ') {
                                let parts: Vec<&str> = piece.split('\u{05be}').collect();
                                for (i, raw) in parts.iter().enumerate() {
                                    let after = if i + 1 < parts.len() { "\u{05be}" } else { " " };
                                    let surface: String = raw.chars().filter(|c| *c != '/').collect();
                                    let pos = w.push_token("accent", &surface, after)?;
                                    if raw.contains('/') {
                                        w.add_token_value("morpheme.text", pos, 0, raw)?;
                                    }
                                    verse.last = Some(pos);
                                    // the language of the words it reads
                                    let lang = base[base.len() - 1].lang.ok_or_else(|| data_err(format!("an alternative reading of words of no language in {osis}")))?;
                                    lang_runs.push(w, pos, lang)?;
                                    alt.push(pos);
                                    stats.accent_tokens += 1;
                                }
                            }
                            w.add_reading("accent", Some((base[0].pos, base[base.len() - 1].pos)), range(&alt))?;
                            stats.accent_readings += 1;
                        }
                        NoteKind::Exegesis => {
                            let (pos, _) = last_main.as_ref().ok_or_else(|| data_err(format!("an exegesis note before any word in {osis}")))?;
                            w.add_token_value("oshb.exegesis", *pos, 0, &text)?;
                            stats.exegesis += 1;
                        }
                        NoteKind::Coded => {
                            stats.notes += 1;
                            let code = code.expect("coded note");
                            let (pos, _) = last_main.as_ref().ok_or_else(|| data_err(format!("note {code:?} before any word in {osis}")))?;
                            let seq = match &mut note_seq {
                                Some((p, n)) if p == pos => {
                                    *n += 1;
                                    *n
                                }
                                _ => {
                                    note_seq = Some((*pos, 0));
                                    0
                                }
                            };
                            w.add_token_value("oshb.note", *pos, seq, &code)?;
                            coded.push((*pos, seq, code, text));
                        }
                        NoteKind::Kjv => {
                            let Some(r) = text.strip_prefix("KJV:") else {
                                return Err(data_err(format!("a note {text:?} of no known kind in {osis}")));
                            };
                            // a part of a verse may be meant (`1Kgs.22.43!b`), as in VerseMap.xml
                            let base = r.split_once('!').map_or(r, |(b, part)| if ["a", "b", "c"].contains(&part) { b } else { r });
                            parse_verse(base).map_err(|e| data_err(format!("bad KJV reference {r:?} in {osis}: {e}")))?;
                            if pending_kjv.replace(r.to_string()).is_some() {
                                return Err(data_err(format!("two KJV verses begin at one word in {osis}")));
                            }
                        }
                    }
                }
                b"verse" => {
                    let r = verse.r.take().ok_or_else(|| data_err("</verse> without <verse>".into()))?;
                    let (Some(first), Some(last)) = (verse.first, verse.last) else {
                        return Err(data_err(format!("verse {} has no words", r.osis())));
                    };
                    w.add_verse(SCHEME, &r, first, last)?;
                    stats.verses += 1;
                    if !pending_ketiv.is_empty() {
                        return Err(data_err(format!("ketiv without qere note at end of {}", r.osis())));
                    }
                    if let Some(k) = pending_kjv.take() {
                        return Err(data_err(format!("KJV {k} begins after the last word of {}", r.osis())));
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    if word.is_some() || verse.r.is_some() || note_depth != 0 {
        return Err(data_err("unexpected end of file".into()));
    }
    Ok(())
}

fn range(v: &[i64]) -> Option<(i64, i64)> {
    Some((*v.first()?, *v.last()?))
}

fn import_verse_map(w: &mut Writer, file: &Path) -> Result<usize> {
    let xml_err = |e: quick_xml::Error| Error::Xml { file: file.into(), msg: e.to_string() };
    let mut reader = Reader::from_file(file).map_err(xml_err)?;
    let mut buf = Vec::new();
    let mut n = 0;
    loop {
        match reader.read_event_into(&mut buf).map_err(xml_err)? {
            Event::Empty(ref e) | Event::Start(ref e) if e.local_name().as_ref() == b"verse" => {
                let get = |k: &str| -> Result<String> {
                    attr(e, k, file)?.ok_or_else(|| Error::Data { file: file.into(), msg: format!("verse map entry without {k}") })
                };
                let (wlc, kjv, ty) = (get("wlc")?, get("kjv")?, get("type")?);
                for r in [&wlc, &kjv] {
                    let base = r.split_once('!').map_or(r.as_str(), |(b, _)| b);
                    parse_verse(base).map_err(|e| Error::Data { file: file.into(), msg: format!("bad ref {r:?}: {e}") })?;
                }
                if ty != "full" && ty != "partial" {
                    return Err(Error::Data { file: file.into(), msg: format!("unknown mapping type {ty:?}") });
                }
                w.add_ref_map(SCHEME, &wlc, KJV, &kjv, &ty)?;
                n += 1;
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strongs_normalisation() {
        assert_eq!(strongs_from_lemma("b/7225"), vec!["H7225"]);
        assert_eq!(strongs_from_lemma("1254 a"), vec!["H1254"]);
        assert_eq!(strongs_from_lemma("c/d/430"), vec!["H430"]);
        assert_eq!(strongs_from_lemma("1130+"), vec!["H1130"]);
        assert_eq!(strongs_from_lemma("0853"), vec!["H853"]);
        assert!(strongs_from_lemma("c").is_empty());
    }

    /// A small book with each kind of thing the OSHB files hold.
    #[test]
    fn keeps_structure_notes_readings_and_letter_forms() {
        let dir = std::env::temp_dir().join(format!("sheaf-oshb-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let book = dir.join("Gen.xml");
        std::fs::write(
            &book,
            r#"<osis xmlns="http://www.bibletechnologies.net/2003/OSIS/namespace"><osisText><header>
<revisionDesc resp="dt"><date>2018.4.23</date><p>Release</p></revisionDesc>
<work osisWork="OSHB"><title>Open Scriptures Hebrew Bible</title><contributor role="edt">An Editor</contributor></work>
<workPrefix path="//w/@lemma" osisWork="Strong"/></header>
<div type="book" osisID="Gen"><chapter osisID="Gen.1">
<verse osisID="Gen.1.1"><note>KJV:Gen.1.1</note><w lemma="b/7225" n="0.0" morph="HR/Ncfsa" id="01xeN">בְּ/רֵאשִׁ֖י<seg type="x-large">ת</seg></w>
<w lemma="1254 a" n="0" morph="HVqp3ms" id="01Nvk">בָּרָ֣א</w><note type="alternative"><catchWord>בָּרָ֣א</catchWord><rdg type="x-accent">בָּרָ֖א</rdg></note>
<w lemma="430" morph="HNcmpa" id="01TyA">אֱלֹהִ֑ים</w><note n="c">We read one or more accents in L differently than BHS.</note><note type="exegesis">WLC has this word divided as <rdg>אֱלֹ/הִים</rdg>.</note><note>KJV:Gen.1.2</note>
<w type="x-ketiv" lemma="853" morph="HTo" id="01aaa">את</w><seg type="x-maqqef" subType="x-ketiv">־</seg><note type="variant"><catchWord>את</catchWord><rdg type="x-qere"><w lemma="853" n="1" morph="HTo" id="01bbb">אֵ֥ת</w><seg type="x-maqqef">־</seg></rdg></note>
<seg type="x-sof-pasuq">׃</seg></verse></chapter></div></osisText></osis>"#,
        )
        .unwrap();
        let out = dir.join("t.sheaf");
        let _ = std::fs::remove_file(&out);
        let mut w = Writer::create(&out).unwrap();
        begin(&mut w, "test").unwrap();
        let (mut stats, mut lang, mut coded) = (Stats::default(), LangRuns::default(), CodedNotes::new());
        let header = read_header(&book).unwrap();
        import_book(&mut w, &book, &mut stats, &mut lang, &mut coded).unwrap();
        lang.flush(&mut w).unwrap();
        note_meanings(&mut w, &coded, &mut stats).unwrap();
        let (credits, history) = credits_and_history(&[("Gen", header)]).unwrap();
        assert!(credits.contains("contributor (role=edt): An Editor") && credits.contains("workPrefix path=//w/@lemma osisWork=Strong"), "{credits}");
        assert_eq!(history, "2018.4.23 dt: Release");
        w.finish().unwrap();

        let r = sheaf_core::Resource::open(&out).unwrap();
        let tok = |tid: &str| r.pos_of_tid(tid).unwrap();
        let vals = |layer: &str, tid: &str| r.token_values(layer, tok(tid)).unwrap();
        // the verse's words keep their ids; the other accentuation is a token of its own
        assert_eq!(r.tokens(tok("Gen.1.1!1"), tok("Gen.1.1!4")).unwrap().iter().filter(|t| t.stream == "main").count(), 4);
        assert_eq!(vals("oshb.structure", "Gen.1.1!1"), ["0.0"]);
        assert_eq!(vals("oshb.letter", "Gen.1.1!1"), ["x-large 11 ת"]);
        assert_eq!(vals("oshb.kjv", "Gen.1.1!1"), ["Gen.1.1"]);
        assert_eq!(vals("oshb.kjv", "Gen.1.1!4"), ["Gen.1.2"], "a KJV verse begins at the word after its note");
        assert_eq!(vals("oshb.note", "Gen.1.1!3"), ["c"]);
        assert_eq!(r.meta("layer.oshb.note.value.c").unwrap().as_deref(), Some("We read one or more accents in L differently than BHS."));
        assert_eq!(vals("oshb.exegesis", "Gen.1.1!3"), ["WLC has this word divided as אֱלֹ/הִים."]);
        assert_eq!(vals("oshb.seg.subtype", "Gen.1.1!4"), ["x-maqqef x-ketiv"]);
        let readings = r.readings(tok("Gen.1.1!1"), tok("Gen.1.1!q1")).unwrap();
        let accent = readings.iter().find(|x| x.kind == "accent").expect("the other accentuation");
        assert_eq!((accent.base[0].tid.as_str(), accent.alt[0].text.as_str(), accent.alt[0].tid.as_str()), ("Gen.1.1!2", "בָּרָ֖א", "Gen.1.1!c1"));
        let qere = readings.iter().find(|x| x.kind == "qere").expect("the qere");
        assert_eq!(qere.alt[0].after, "־", "a maqqef in a qere reading is kept");
        assert!(r.token_values("oshb.catchword", tok("Gen.1.1!4")).unwrap().is_empty(), "a catchword that is its ketiv isn't kept twice");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hebrew_norm_strips_points_and_accents() {
        assert_eq!(hebrew_norm("בְּרֵאשִׁ֖ית"), "בראשית");
        assert_eq!(hebrew_norm("אֱלֹהִ֑ים"), "אלהים");
    }
}
