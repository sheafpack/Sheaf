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
//! Not yet imported (tracked in PLAN.md): the text of editorial notes,
//! accent/`n` attributes, and `seg` typography (large/small/suspended letters
//! are kept as text, but their typographic type is not recorded).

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
    w.set_meta("resource.version", &format!("4.20+oshb.{}", short(src.revision)))?;
    w.set_meta("provenance.revision", src.revision)?;

    w.add_scheme(SCHEME, "bible", "Westminster Leningrad Codex (Hebrew/MT) versification")?;
    w.add_scheme(KJV, "bible", "King James Version versification")?;
    w.add_stream("main", "", "Running text as written (ketiv where ketiv/qere differ)")?;
    w.add_stream("qere", "q", "Qere readings (as read), linked to the ketiv via sheaf_reading")?;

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
        ("oshb.note", LayerKind::TokenAttr, false, None, "WLC editorial note code(s) attached after this token", None),
    ];
    for (id, kind, search, vs, desc, lic) in layers {
        let attribution = lic.map(|_| ATTRIBUTION);
        w.add_layer(&LayerDef { id, kind, search, value_scheme: vs, description: desc, license: lic, attribution })?;
    }

    let mut stats = Stats::default();
    let mut lang = LangRuns::default();
    for osis in ot_books() {
        let file = src.wlc_dir.join(format!("{osis}.xml"));
        if !file.exists() {
            return Err(Error::MissingFile(file));
        }
        import_book(&mut w, &file, &mut stats, &mut lang)?;
        stats.books += 1;
    }
    lang.flush(&mut w)?;
    let map_file = src.wlc_dir.join("VerseMap.xml");
    if !map_file.exists() {
        return Err(Error::MissingFile(map_file));
    }
    stats.ref_map_rows = import_verse_map(&mut w, &map_file)?;
    w.finish()?;
    Ok(stats)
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

fn import_book(w: &mut Writer, file: &Path, stats: &mut Stats, lang_runs: &mut LangRuns) -> Result<()> {
    let xml_err = |e: quick_xml::Error| Error::Xml { file: file.into(), msg: e.to_string() };
    let data_err = |msg: String| Error::Data { file: file.into(), msg };

    let mut reader = Reader::from_file(file).map_err(xml_err)?;
    let mut buf = Vec::new();

    let mut verse = VerseState::default();
    // last main-stream token and its current `after`
    let mut last_main: Option<(i64, String)> = None;
    // ketiv tokens waiting for their variant note
    let mut pending_ketiv: Vec<i64> = Vec::new();
    // inside <w>
    let mut word: Option<(WordAttrs, String)> = None;
    // note handling
    let mut note_depth = 0u32;
    let mut in_variant = false;
    let mut in_qere = false;
    let mut in_catchword = false;
    let mut qere_tokens: Vec<i64> = Vec::new();
    // seg outside <w>: (type, text)
    let mut seg: Option<(String, String)> = None;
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
                }
                b"note" => {
                    note_depth += 1;
                    let ty = attr(e, "type", file)?;
                    if note_depth == 1 && ty.as_deref() == Some("variant") {
                        in_variant = true;
                    } else if note_depth == 1 {
                        // editorial note: record its code on the preceding token
                        stats.notes += 1;
                        if let Some((pos, _)) = &last_main {
                            let code = attr(e, "n", file)?.unwrap_or_else(|| "?".into());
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
                        }
                    }
                }
                b"catchWord" if in_variant => in_catchword = true,
                b"rdg" if in_variant => {
                    if attr(e, "type", file)?.as_deref() == Some("x-qere") {
                        in_qere = true;
                    }
                }
                b"w" if note_depth == 0 || in_qere => {
                    if word.is_some() {
                        return Err(data_err("nested <w>".into()));
                    }
                    let ketiv = attr(e, "type", file)?.as_deref() == Some("x-ketiv");
                    word = Some((
                        WordAttrs { lemma: attr(e, "lemma", file)?, morph: attr(e, "morph", file)?, id: attr(e, "id", file)?, ketiv },
                        String::new(),
                    ));
                }
                b"seg" if word.is_none() && note_depth == 0 => {
                    let ty = attr(e, "type", file)?.unwrap_or_default();
                    seg = Some((ty, String::new()));
                }
                _ => {}
            },
            Event::Text(ref t) => {
                if in_catchword || (note_depth > 0 && !in_qere) {
                    // catchword duplicates the ketiv; note prose is not imported yet
                } else if let Some((_, text)) = word.as_mut() {
                    text.push_str(&t.decode().map_err(|e| data_err(e.to_string()))?);
                } else if let Some((_, text)) = seg.as_mut() {
                    text.push_str(&t.decode().map_err(|e| data_err(e.to_string()))?);
                }
            }
            Event::GeneralRef(ref r) => {
                if word.is_some() || seg.is_some() {
                    return Err(data_err(format!("unexpected entity reference &{};", String::from_utf8_lossy(r))));
                }
            }
            Event::End(ref e) => match e.local_name().as_ref() {
                b"w" if word.is_some() => {
                    let (a, raw) = word.take().unwrap();
                    let r = verse.r.ok_or_else(|| data_err("<w> outside a verse".into()))?;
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
                        stats.qere_tokens += 1;
                        pos
                    } else {
                        verse.n += 1;
                        let pos = w.push_token("main", &surface, " ")?;
                        verse.first.get_or_insert(pos);
                        verse.last = Some(pos);
                        last_main = Some((pos, " ".into()));
                        if a.ketiv {
                            pending_ketiv.push(pos);
                            w.add_token_value("oshb.ketiv", pos, 0, "1")?;
                        } else {
                            pending_ketiv.clear();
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
                    }
                    if let Some(id) = &a.id {
                        w.add_token_value("source.id", pos, 0, id)?;
                    }
                    if raw.contains('/') {
                        w.add_token_value("morpheme.text", pos, 0, &raw)?;
                    }
                }
                b"seg" if seg.is_some() => {
                    let (ty, text) = seg.take().unwrap();
                    let (pos, after) = last_main.as_mut().ok_or_else(|| data_err(format!("<seg type={ty:?}> before any word")))?;
                    let base = after.trim_end().to_string();
                    let new_after = match ty.as_str() {
                        "x-maqqef" => format!("{base}{text}"),
                        "x-sof-pasuq" => format!("{base}{text} "),
                        "x-pe" | "x-samekh" => {
                            let kind = if ty == "x-pe" { "petuha" } else { "setuma" };
                            w.add_token_value("oshb.paragraph", *pos, 0, kind)?;
                            format!("{base} {text} ")
                        }
                        _ => format!("{base} {text} "),
                    };
                    *after = new_after.clone();
                    w.set_after(*pos, &new_after)?;
                }
                b"catchWord" => in_catchword = false,
                b"rdg" => in_qere = false,
                b"note" if note_depth > 0 => {
                    note_depth -= 1;
                    if note_depth == 0 && in_variant {
                        in_variant = false;
                        let base = range(&pending_ketiv);
                        let alt = range(&qere_tokens);
                        if base.is_none() && alt.is_none() {
                            return Err(data_err(format!("variant note with neither ketiv nor qere in {:?}", verse.r.map(|r| r.osis()))));
                        }
                        w.add_reading("qere", base, alt)?;
                        stats.readings += 1;
                        pending_ketiv.clear();
                        qere_tokens.clear();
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

    #[test]
    fn hebrew_norm_strips_points_and_accents() {
        assert_eq!(hebrew_norm("בְּרֵאשִׁ֖ית"), "בראשית");
        assert_eq!(hebrew_norm("אֱלֹהִ֑ים"), "אלהים");
    }
}
