//! STEPBible brief lexicons as Sheaf lexicons (SPEC.md §11).
//!
//! - **TBESG** (Greek): headword, transliteration, part of speech, gloss
//!   and definition (Abbott-Smith, public domain, edited by STEPBible;
//!   CC BY 4.0).
//! - **TBESH** (Hebrew): headword, transliteration, part of speech and
//!   gloss only. TBESH's definitions are based on an abridged BDB by Online
//!   Bible, and the file asks for Online Bible's permission before they are
//!   used, so they are **not imported**. Definitions come instead from
//!   Strong's Hebrew Dictionary (public domain) as corrected by the Open
//!   Scriptures Hebrew Bible project (`HebrewStrong.xml`, CC BY 4.0).
//!
//! Entries are keyed by STEPBible's disambiguated Strong's number without
//! zero padding (`G26`, `G2264G`, `H1254A`).

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use quick_xml::events::Event;
use quick_xml::reader::Reader;
use sheaf_core::{LayerDef, LayerKind, Writer};

use crate::{ATTRIBUTION, Error, Result};

pub const SCHEME: &str = "lexicon.strongs";
const OSHB_ATTRIBUTION: &str = "Strong's Hebrew Dictionary as corrected by the Open Scriptures Hebrew Bible Project (CC BY 4.0), https://github.com/openscriptures/HebrewLexicon";

#[derive(Debug, Default)]
pub struct LexiconStats {
    pub entries: usize,
    pub tokens: usize,
    pub refs: usize,
    /// Cross-references whose target could not be parsed; their text is
    /// kept without a link.
    pub unresolved_refs: Vec<String>,
    /// Entries with no definition (their gloss is used as the text).
    pub gloss_only: usize,
}

/// A piece of formatted text, from either source.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Text(String),
    Bold(bool),
    Italic(bool),
    /// Start of a cross-reference (raw target as written), or its end.
    Ref(Option<String>),
    Line,
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if let Some(j) = tail.find(';').filter(|&j| j <= 10) {
            let ent = &tail[1..j];
            let ch = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
                e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(c) = ch {
                out.push(c);
                rest = &tail[j + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

/// STEPBible's definition HTML: b/i, line breaks, refs; other tags (source
/// notes such as `<a title=…>`, `<date>`, `<author>`) keep their text only.
fn html_pieces(s: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        if i > 0 {
            out.push(Piece::Text(decode_entities(&rest[..i])));
        }
        let Some(j) = rest[i..].find('>') else {
            out.push(Piece::Text(decode_entities(&rest[i..])));
            return out;
        };
        let tag = &rest[i + 1..i + j];
        rest = &rest[i + j + 1..];
        let closing = tag.starts_with('/');
        let body = tag.trim_start_matches('/');
        let name: String = body.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        match name.as_str() {
            "b" | "strong" | "def" => out.push(Piece::Bold(!closing)),
            "i" | "em" => out.push(Piece::Italic(!closing)),
            "br" | "lb" => out.push(Piece::Line),
            "ref" if closing => out.push(Piece::Ref(None)),
            "ref" => {
                let target = body[3..].trim_start_matches(['=', ' ']).trim_matches(['\'', '"', ' ']);
                out.push(Piece::Ref(Some(decode_entities(target))));
            }
            _ => {}
        }
    }
    if !rest.is_empty() {
        out.push(Piece::Text(decode_entities(rest)));
    }
    out
}

/// Books with one chapter, cited as `Book.Verse` (`3Jn.11`, `Jude.24`).
const ONE_CHAPTER: &[&str] = &["Obad", "Phlm", "2John", "3John", "Jude"];

fn parse_start(s: &str) -> Option<sheaf_refs::VerseRef> {
    if let Ok(r) = sheaf_refs::parse_verse(s) {
        return Some(r);
    }
    // a one-chapter book cited without its chapter
    let (b, v) = s.split_once('.')?;
    let book = sheaf_refs::book(b).filter(|b| ONE_CHAPTER.contains(&b.osis))?;
    Some(sheaf_refs::VerseRef { book, chapter: 1, verse: v.parse().ok().filter(|v: &u32| *v > 0)? })
}

/// The first reference in a STEPBible ref target, in OSIS: `Mat.2.1-23`
/// → `Matt.2.1-Matt.2.23`; `Luk.1.5; 3.1` → `Luke.1.5`. `None` if it can't
/// be parsed (the text is then kept without a link).
pub fn ref_target(raw: &str) -> Option<String> {
    let first = raw.split([';', ',', '(', ' ']).find(|p| !p.trim().is_empty())?.trim().trim_end_matches('.');
    let (start, end) = match first.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (first, None),
    };
    let s = parse_start(start)?;
    match end {
        None => Some(s.osis()),
        Some(e) => {
            let parts: Vec<&str> = e.split(['.', ':']).collect();
            let (c, v) = match parts.as_slice() {
                [v] => (s.chapter, v.parse().ok()?),
                [c, v] => (c.parse().ok()?, v.parse().ok()?),
                [b, c, v] => {
                    let r = sheaf_refs::parse_verse(&format!("{b}.{c}.{v}")).ok()?;
                    return Some(format!("{}-{}", s.osis(), r.osis()));
                }
                _ => return None,
            };
            let e = sheaf_refs::VerseRef { book: s.book, chapter: c, verse: v };
            Some(format!("{}-{}", s.osis(), e.osis()))
        }
    }
}

/// A `ref` layer value: `<scheme>:<OSIS>` (SPEC.md §11). Abbott-Smith
/// cites the New Testament in the standard critical-text numbering and the
/// Old Testament in the Septuagint's (Psa.88 is the Hebrew/English Ps 89),
/// so the scheme is stated rather than assumed.
pub fn ref_value(raw: &str) -> Option<String> {
    let osis = ref_target(raw)?;
    let book = osis.split('.').next()?;
    let nt = sheaf_refs::book_index(book).is_some_and(|i| (39..sheaf_refs::PROTESTANT_BOOKS).contains(&i));
    Some(format!("{}:{osis}", if nt { "bible.na28" } else { "bible.lxx" }))
}

/// An emitted token: (pos, bold, italic, ref value and run id).
type Tok = (i64, bool, bool, Option<(String, u32)>);

/// Writes formatted pieces as tokens plus `style`, `ref` and
/// `break.before` layers.
struct Emitter<'w> {
    w: &'w mut Writer,
    bold: u32,
    italic: u32,
    /// (ref value, run id) while inside a resolved ref
    reference: Option<(String, u32)>,
    ref_runs: u32,
    pending_break: Option<&'static str>,
    word: String,
    /// tokens of the current entry: (pos, bold, italic, ref)
    toks: Vec<Tok>,
    last_after_empty: bool,
}

impl<'w> Emitter<'w> {
    fn new(w: &'w mut Writer) -> Self {
        Emitter { w, bold: 0, italic: 0, reference: None, ref_runs: 0, pending_break: None, word: String::new(), toks: Vec::new(), last_after_empty: false }
    }

    fn flush_word(&mut self, after: &str) -> Result<()> {
        if self.word.is_empty() {
            // whitespace after a token that ended at a tag
            if !after.is_empty()
                && self.last_after_empty
                && let Some((pos, ..)) = self.toks.last()
            {
                self.w.set_after(*pos, " ")?;
                self.last_after_empty = false;
            }
            return Ok(());
        }
        let mut text = std::mem::take(&mut self.word);
        // "__" opens an indented line in STEPBible's layout
        if text.starts_with("__") {
            text = text.trim_start_matches('_').to_string();
            self.pending_break = Some("indent");
            if text.is_empty() {
                return Ok(());
            }
        }
        let pos = self.w.push_token("main", &text, after)?;
        if let Some(b) = self.pending_break.take()
            && !self.toks.is_empty()
        {
            self.w.add_token_value("break.before", pos, 0, b)?;
        }
        self.toks.push((pos, self.bold > 0, self.italic > 0, self.reference.clone()));
        self.last_after_empty = after.is_empty();
        Ok(())
    }

    fn piece(&mut self, p: &Piece, stats: &mut LexiconStats) -> Result<()> {
        match p {
            Piece::Text(t) => {
                for c in t.chars() {
                    if c.is_whitespace() {
                        self.flush_word(" ")?;
                    } else {
                        self.word.push(c);
                    }
                }
            }
            other => {
                self.flush_word("")?;
                match other {
                    Piece::Bold(on) => self.bold = if *on { self.bold + 1 } else { self.bold.saturating_sub(1) },
                    Piece::Italic(on) => self.italic = if *on { self.italic + 1 } else { self.italic.saturating_sub(1) },
                    Piece::Line => self.pending_break = Some("line"),
                    Piece::Ref(Some(raw)) => match ref_value(raw) {
                        Some(r) => {
                            self.ref_runs += 1;
                            stats.refs += 1;
                            self.reference = Some((r, self.ref_runs));
                        }
                        None => {
                            stats.unresolved_refs.push(raw.clone());
                            self.reference = None;
                        }
                    },
                    Piece::Ref(None) => self.reference = None,
                    Piece::Text(_) => unreachable!(),
                }
            }
        }
        Ok(())
    }

    /// Finish an entry: write style and ref spans; returns its token range.
    fn finish_entry(&mut self) -> Result<Option<(i64, i64)>> {
        self.flush_word("")?;
        let toks = std::mem::take(&mut self.toks);
        self.bold = 0;
        self.italic = 0;
        self.reference = None;
        self.pending_break = None;
        self.last_after_empty = false;
        if let Some((last, ..)) = toks.last() {
            self.w.set_after(*last, "")?;
        }
        // runs of consecutive tokens sharing a property
        let runs = |f: &dyn Fn(&Tok) -> Option<String>| -> Vec<(i64, i64, String)> {
            let mut out: Vec<(i64, i64, String)> = Vec::new();
            let mut cur: Option<(i64, i64, String)> = None;
            for t in &toks {
                match (f(t), cur.as_mut()) {
                    (Some(v), Some(c)) if c.2 == v && c.1 + 1 == t.0 => c.1 = t.0,
                    (Some(v), _) => {
                        out.extend(cur.take());
                        cur = Some((t.0, t.0, v));
                    }
                    (None, _) => out.extend(cur.take()),
                }
            }
            out.extend(cur);
            out
        };
        for (f, l, v) in runs(&|t| t.1.then(|| "b".to_string())) {
            self.w.add_span_attr("style", f, l, &v)?;
        }
        for (f, l, v) in runs(&|t| t.2.then(|| "i".to_string())) {
            self.w.add_span_attr("style", f, l, &v)?;
        }
        // a ref run is identified by value and run id, so adjacent refs stay apart
        for (f, l, v) in runs(&|t| t.3.as_ref().map(|(r, id)| format!("{id}\u{0}{r}"))) {
            self.w.add_span_attr("ref", f, l, v.split_once('\u{0}').map_or(v.as_str(), |(_, r)| r))?;
        }
        Ok(toks.first().map(|f| (f.0, toks.last().unwrap().0)))
    }
}

/// One TBES row.
struct Row {
    estrong: String,
    dstrong: String,
    ustrong: String,
    lemma: String,
    translit: String,
    morph: String,
    gloss: String,
    meaning: String,
}

/// `G0026` → `G26`, `H1254a` → `H1254a`, `G2264G` → `G2264G`.
pub fn unpad(s: &str) -> String {
    let s = s.trim();
    let mut chars = s.chars();
    let Some(p) = chars.next() else { return String::new() };
    let rest = chars.as_str();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let suffix = &rest[digits.len()..];
    let n = digits.trim_start_matches('0');
    format!("{p}{}{suffix}", if n.is_empty() { "0" } else { n })
}

/// Plain Strong's number: `H1254a` → `H1254`.
fn plain(s: &str) -> String {
    let u = unpad(s);
    u.trim_end_matches(|c: char| c.is_ascii_alphabetic()).to_string()
}

fn read_rows(path: &Path, prefix: char) -> Result<Vec<Row>> {
    let text = std::fs::read_to_string(path)?;
    let mut rows = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let mut c = line.chars();
        if c.next() != Some(prefix) || !c.next().is_some_and(|d| d.is_ascii_digit()) {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 7 {
            return Err(Error::Data { file: path.into(), line: i + 1, msg: format!("expected 8 fields, found {}", f.len()) });
        }
        rows.push(Row {
            estrong: f[0].trim().to_string(),
            // "H0430G = a Name of" → "H0430G"
            dstrong: f[1].split_whitespace().next().unwrap_or("").to_string(),
            ustrong: f[2].split([',', ' ']).find(|x| !x.is_empty()).unwrap_or("").to_string(),
            lemma: f[3].trim().to_string(),
            translit: f[4].trim().to_string(),
            morph: f[5].trim().to_string(),
            gloss: f[6].trim().to_string(),
            meaning: f.get(7).map(|m| m.trim().to_string()).unwrap_or_default(),
        });
    }
    Ok(rows)
}

/// `HebrewStrong.xml` → plain number (`H1`) → definition pieces:
/// meaning, then KJV usage, then origin, then notes.
fn hebrew_strongs(path: &Path) -> Result<BTreeMap<String, Vec<Piece>>> {
    let xml_err = |msg: String| Error::Data { file: path.into(), line: 0, msg };
    let mut reader = Reader::from_file(path).map_err(|e| xml_err(e.to_string()))?;
    let mut buf = Vec::new();
    let mut out = BTreeMap::new();
    let mut id: Option<String> = None;
    let mut section: Option<&'static str> = None;
    let mut parts: BTreeMap<&'static str, Vec<Piece>> = BTreeMap::new();
    // inside <w src="Hnn"> within a section: replace the number text with "Hnn"
    let mut w_src: Option<String> = None;
    loop {
        match reader.read_event_into(&mut buf).map_err(|e| xml_err(e.to_string()))? {
            Event::Start(e) => match e.local_name().as_ref() {
                b"entry" => {
                    id = e
                        .try_get_attribute("id")
                        .map_err(|x| xml_err(x.to_string()))?
                        .map(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map(|v| v.into_owned()))
                        .transpose()
                        .map_err(|x| xml_err(x.to_string()))?;
                    parts.clear();
                }
                b"meaning" => section = Some("meaning"),
                b"usage" => section = Some("usage"),
                b"source" => section = Some("source"),
                b"note" => section = Some("note"),
                b"def" if section.is_some() => parts.entry(section.unwrap()).or_default().push(Piece::Bold(true)),
                b"w" if section.is_some() => {
                    w_src = e
                        .try_get_attribute("src")
                        .map_err(|x| xml_err(x.to_string()))?
                        .map(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map(|v| v.into_owned()))
                        .transpose()
                        .map_err(|x| xml_err(x.to_string()))?;
                    if let Some(src) = &w_src {
                        parts.entry(section.unwrap()).or_default().push(Piece::Text(src.clone()));
                    }
                }
                _ => {}
            },
            Event::Text(t) => {
                if let Some(s) = section
                    && w_src.is_none()
                {
                    let text = t.decode().map_err(|e| xml_err(e.to_string()))?;
                    parts.entry(s).or_default().push(Piece::Text(text.into_owned()));
                }
            }
            Event::GeneralRef(r) => {
                if let Some(s) = section
                    && w_src.is_none()
                {
                    let name = String::from_utf8_lossy(&r).into_owned();
                    let raw = format!("&{name};");
                    let t = decode_entities(&raw);
                    if t == raw {
                        return Err(xml_err(format!("unknown entity {raw}")));
                    }
                    parts.entry(s).or_default().push(Piece::Text(t));
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                b"meaning" | b"usage" | b"source" | b"note" => section = None,
                b"def" if section.is_some() => parts.entry(section.unwrap()).or_default().push(Piece::Bold(false)),
                b"w" => w_src = None,
                b"entry" => {
                    if let Some(id) = id.take() {
                        let mut p = Vec::new();
                        for (key, label) in [("meaning", None), ("usage", Some("KJV usage:")), ("source", Some("Origin:")), ("note", Some("Note:"))] {
                            let Some(body) = parts.get(key) else { continue };
                            if body.iter().all(|x| matches!(x, Piece::Text(t) if t.trim().is_empty())) {
                                continue;
                            }
                            if !p.is_empty() {
                                p.push(Piece::Line);
                            }
                            if let Some(l) = label {
                                p.extend([Piece::Italic(true), Piece::Text(l.into()), Piece::Italic(false), Piece::Text(" ".into())]);
                            }
                            p.extend(body.iter().cloned());
                        }
                        out.insert(unpad(&id), p);
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

pub struct LexiconSource<'a> {
    /// The TBESG or TBESH file.
    pub tbes: &'a Path,
    /// STEPBible-Data commit.
    pub revision: &'a str,
    /// Hebrew only: OSHB `HebrewStrong.xml` and its commit.
    pub hebrew_strongs: Option<(&'a Path, &'a str)>,
}

/// Import TBESG (Greek) or TBESH (Hebrew, with OSHB Strong's definitions).
pub fn import_lexicon(src: &LexiconSource<'_>, out: &Path) -> Result<LexiconStats> {
    let name = src.tbes.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let hebrew = if name.starts_with("TBESH") {
        true
    } else if name.starts_with("TBESG") {
        false
    } else {
        return Err(Error::Data { file: src.tbes.into(), line: 0, msg: "expected a TBESG or TBESH file".into() });
    };
    let defs = match (hebrew, src.hebrew_strongs) {
        (true, Some((p, _))) => Some(hebrew_strongs(p)?),
        (true, None) => {
            return Err(Error::Data {
                file: src.tbes.into(),
                line: 0,
                msg: "TBESH needs OSHB HebrewStrong.xml for definitions (TBESH's own are not imported; see the module docs)".into(),
            });
        }
        _ => None,
    };
    let rows = read_rows(src.tbes, if hebrew { 'H' } else { 'G' })?;
    let short = |r: &str| r[..r.len().min(12)].to_string();

    let mut w = Writer::create(out)?;
    let (id, title, abbrev) = if hebrew {
        ("org.stepbible.tbesh", "Hebrew lexicon: STEPBible TBESH headwords with Strong's Hebrew Dictionary (OSHB)", "TBESH")
    } else {
        ("org.stepbible.tbesg", "Greek lexicon: STEPBible TBESG (Abbott-Smith)", "TBESG")
    };
    let version = match src.hebrew_strongs {
        Some((_, rev)) if hebrew => format!("stepbible.{}+oshb.{}", short(src.revision), short(rev)),
        _ => format!("stepbible.{}", short(src.revision)),
    };
    let attribution = if hebrew { format!("{ATTRIBUTION}. Definitions: {OSHB_ATTRIBUTION}.") } else { ATTRIBUTION.to_string() };
    let notes = if hebrew {
        "TBESH headwords, transliterations, parts of speech and glosses: STEPBible (CC BY 4.0). TBESH's own definitions are NOT included: they are based on an abridged BDB by Online Bible, and the file asks for Online Bible's permission before use. Definitions are Strong's Hebrew Dictionary (public domain) as corrected by OSHB (CC BY 4.0), keyed by plain Strong's number, so senses that share a number share its definition."
    } else {
        "Definitions based on Abbott-Smith, A Manual Greek Lexicon of the New Testament (1922, public domain), edited by STEPBible, with some gaps filled from Middle Liddell (CC BY 4.0 as published by STEPBible)."
    };
    let changes = "Changes by the Sheaf importer: entries keyed by disambiguated Strong's number without zero padding; definition HTML converted to tokens with style, ref and break layers (other tags dropped, their text kept); cross-references linked to their first verse as <scheme>:<OSIS> (New Testament in NA28 numbering, Old Testament in Septuagint numbering as cited); references to books outside the 66-book canon, or that could not be parsed, are kept as text without a link.";
    let source = if hebrew {
        "https://github.com/STEPBible/STEPBible-Data (Lexicons/TBESH) + https://github.com/openscriptures/HebrewLexicon (HebrewStrong.xml)"
    } else {
        "https://github.com/STEPBible/STEPBible-Data (Lexicons/TBESG)"
    };
    for (k, v) in [
        ("resource.id", id),
        ("resource.version", version.as_str()),
        ("resource.title", title),
        ("resource.abbreviation", abbrev),
        ("resource.profile", "lexicon"),
        ("resource.language", "en"),
        ("resource.versification", SCHEME),
        ("lexicon.language", if hebrew { "hbo" } else { "grc" }),
        ("license.spdx", "CC-BY-4.0"),
        ("license.permitted_uses", "display,redistribute,modify,commercial,ai-ingest"),
        ("license.attribution", attribution.as_str()),
        ("license.notes", notes),
        ("license.changes", changes),
        ("provenance.source", source),
        ("provenance.converter", concat!("sheaf-import-stepbible ", env!("CARGO_PKG_VERSION"))),
        ("provenance.revision", src.revision),
        ("text.direction", "ltr"),
        ("text.normalization", "source"),
    ] {
        w.set_meta(k, v)?;
    }
    if let Some((_, rev)) = src.hebrew_strongs {
        w.set_meta("provenance.revision.oshb_lexicon", rev)?;
    }
    w.add_scheme(SCHEME, "lexicon", "Strong's numbers, extended and disambiguated by STEPBible")?;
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
    for l in [
        span("lemma", true, None, "Headword"),
        span("translit", false, None, "Transliteration"),
        span("gloss", true, None, "Short gloss"),
        span("morph", false, Some("stepbible.morph"), "Part of speech (STEPBible, e.g. H:N-M, G:V)"),
        span("strongs", true, Some("strongs"), "Plain Strong's number"),
        span("strongs.extended", true, Some("strongs.extended"), "Extended Strong's number (OpenScriptures/STEPBible)"),
        span("strongs.unified", true, Some("strongs.unified"), "STEPBible unified Strong's: one number for variant forms of a word"),
        span("style", false, None, "Text style: b or i"),
        span("ref", false, Some("scheme:osis"), "Cross-reference: the first verse or range it cites, as <scheme>:<OSIS> (bible.na28 for the NT, bible.lxx for the OT as cited by Abbott-Smith)"),
    ] {
        w.add_layer(&l)?;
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

    let mut stats = LexiconStats::default();
    let mut seen = HashSet::new();
    let mut em = Emitter::new(&mut w);
    for (i, r) in rows.iter().enumerate() {
        let key = unpad(&r.dstrong);
        if key.len() < 2 || !seen.insert(key.clone()) {
            return Err(Error::Data { file: src.tbes.into(), line: 0, msg: format!("missing or duplicate entry key {:?} ({})", r.dstrong, r.estrong) });
        }
        let pieces: Vec<Piece> = match &defs {
            Some(d) => d.get(&plain(&r.estrong)).cloned().unwrap_or_default(),
            None => html_pieces(&r.meaning),
        };
        let has_text = pieces.iter().any(|p| matches!(p, Piece::Text(t) if !t.trim().is_empty()));
        if has_text {
            for p in &pieces {
                em.piece(p, &mut stats)?;
            }
        } else {
            // no definition: the gloss is the text, so the entry still has its fields
            stats.gloss_only += 1;
            em.piece(&Piece::Text(if r.gloss.is_empty() { r.lemma.clone() } else { r.gloss.clone() }), &mut stats)?;
        }
        let order = u32::try_from(i + 1).unwrap_or(u32::MAX);
        match em.finish_entry()? {
            Some((f, l)) => {
                stats.tokens += (l - f + 1) as usize;
                em.w.add_unit(SCHEME, &key, order, f, l)?;
                for (layer, v) in [
                    ("lemma", r.lemma.clone()),
                    ("translit", r.translit.clone()),
                    ("gloss", r.gloss.clone()),
                    ("morph", r.morph.clone()),
                    ("strongs", plain(&r.estrong)),
                    ("strongs.extended", unpad(&r.estrong)),
                    ("strongs.unified", unpad(&r.ustrong)),
                ] {
                    if !v.is_empty() && v != "0" {
                        em.w.add_span_attr(layer, f, l, &v)?;
                    }
                }
            }
            None => em.w.add_empty_unit(SCHEME, &key, order)?,
        }
        stats.entries += 1;
    }
    w.finish()?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(unpad("G0026"), "G26");
        assert_eq!(unpad("H1254a"), "H1254a");
        assert_eq!(unpad("G2264G"), "G2264G");
        assert_eq!(plain("H1254a"), "H1254");
        assert_eq!(plain("H0430"), "H430");
    }

    #[test]
    fn refs() {
        assert_eq!(ref_target("Jhn.13.35").as_deref(), Some("John.13.35"));
        assert_eq!(ref_target("Mat.2.1-23").as_deref(), Some("Matt.2.1-Matt.2.23"));
        assert_eq!(ref_target("Luk.1.5; 3.1, 19").as_deref(), Some("Luke.1.5"));
        assert_eq!(ref_target("1Jn.2.5.").as_deref(), Some("1John.2.5"));
        assert_eq!(ref_target("Act.12.21-13.2").as_deref(), Some("Acts.12.21-Acts.13.2"));
        assert_eq!(ref_target("7].20.4"), None);
        assert_eq!(ref_target("3Jn.11").as_deref(), Some("3John.1.11"));
        assert_eq!(ref_target("Sir.42.14").as_deref(), Some("Sir.42.14"), "deuterocanonical books are known books");
        assert_eq!(ref_value("Sir.42.14").as_deref(), Some("bible.lxx:Sir.42.14"));
        assert_eq!(ref_target("Xyz.1.1"), None, "unknown books: no link, never a guess");
        assert_eq!(ref_value("Psa.88.12").as_deref(), Some("bible.lxx:Ps.88.12"));
        assert_eq!(ref_value("Jhn.13.35").as_deref(), Some("bible.na28:John.13.35"));
    }

    #[test]
    fn html() {
        let p = html_pieces("<b>love</b>, goodwill<BR />__1. see <ref='Jhn.13.35'>Jhn.13:35;</ref> &amp; <a href=\"x\" title=\"y\">Refs</a>");
        assert_eq!(
            p,
            vec![
                Piece::Bold(true),
                Piece::Text("love".into()),
                Piece::Bold(false),
                Piece::Text(", goodwill".into()),
                Piece::Line,
                Piece::Text("__1. see ".into()),
                Piece::Ref(Some("Jhn.13.35".into())),
                Piece::Text("Jhn.13:35;".into()),
                Piece::Ref(None),
                Piece::Text(" & ".into()),
                Piece::Text("Refs".into()),
            ]
        );
    }
}
