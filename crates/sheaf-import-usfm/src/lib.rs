//! USFM Bibles into Sheaf.
//!
//! Reads one USFM file per book (as eBible.org, Paratext and Door43 publish
//! them) and writes a `bible` resource:
//! - words as tokens, with punctuation in `after` ([`sheaf_core::tokens`]);
//! - `\w word|strong="H0430"\w*` as the `strongs` layer (no zero padding;
//!   a letter suffix also goes to `strongs.extended`), `lemma` and `x-morph`
//!   attributes as `lemma.usfm` and `morph.usfm`;
//! - `\add` as `supplied`, `\wj` as `wj` (words of Jesus);
//! - `\f` footnotes as `footnote`, `\x` cross-references as `crossref`;
//! - `\s`, `\ms`, `\d`, `\sp`, `\qa` as `heading.before`, `\r` and `\mr` as
//!   `crossref.before`, paragraph markers (and the KJV's ¶) as
//!   `paragraph.before` with the marker as the value.
//!
//! Introductions, titles and figures are not verse text and are skipped,
//! counted in [`Stats`].
//!
//! **Versification** is decided from the text, never assumed (D6): if every
//! chapter of the 66 books ends at exactly the KJV's verse count, the Bible
//! uses `bible.kjv`. Otherwise it gets its own scheme, and only books whose
//! every chapter matches are mapped automatically (`sheaf_core::bible` says
//! why one chapter isn't enough); others need explicit rows
//! ([`Meta::ref_map`]) or are listed in [`Stats::unmapped_chapters`].

pub mod ebible;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sheaf_core::bible::{BibleOptions, BookText, VerseText, write_bible_with};
use sheaf_core::tokens::TokenBuilder;
use sheaf_core::{LayerDef, LayerKind};
use sheaf_refs::Book;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Sheaf(#[from] sheaf_core::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{file}:{line}: {msg}")]
    Data { file: String, line: usize, msg: String },
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Who made it, under what licence, and where it came from.
#[derive(Debug, Clone)]
pub struct Meta {
    /// `resource.id`, e.g. `org.ebible.eng-web`.
    pub id: String,
    pub title: String,
    /// Short label, e.g. `WEB`.
    pub abbreviation: String,
    /// BCP 47 / ISO 639 language, e.g. `en`.
    pub language: String,
    pub license_spdx: String,
    pub license_notes: Option<String>,
    pub attribution: Option<String>,
    /// `license.permitted_uses`.
    pub permitted_uses: String,
    pub source: String,
    pub revision: String,
    /// Used for the resource's own scheme (`bible.<slug>`) when its
    /// numbering isn't the KJV's.
    pub scheme_slug: String,
    /// Explicit mapping rows to the KJV ([`sheaf_core::bible::parse_ref_map`]).
    pub ref_map: Vec<(sheaf_refs::VerseRef, sheaf_refs::VerseRef)>,
    /// Leave out the source's Strong's numbers, with the reason (recorded as
    /// `text.strongs_note`). eBible's WEB and ASV tags are machine-made and
    /// often wrong.
    pub drop_strongs: Option<String>,
}

#[derive(Debug, Default)]
pub struct Stats {
    pub books: usize,
    pub chapters: usize,
    pub verses: usize,
    /// Verses with no text (the second part of a `\v 15-16` range, or a
    /// verse number with nothing after it).
    pub empty_verses: usize,
    pub tokens: usize,
    pub strongs: usize,
    pub footnotes: usize,
    pub crossrefs: usize,
    pub headings: usize,
    /// `bible.kjv`, or the resource's own scheme.
    pub versification: String,
    /// Chapters left without a mapping to `bible.kjv` (own scheme only).
    pub unmapped_chapters: Vec<String>,
    pub mapped_verses: usize,
    /// Files not read: not a book (front matter, glossary), with the reason.
    pub skipped_files: Vec<String>,
    /// Lines left out, by marker (remarks, encoding, chapter labels, and
    /// titles or introductions found after chapter 1).
    pub skipped_lines: BTreeMap<String, usize>,
    /// Books with a title or introduction kept (`<Book>.0.0`), and front
    /// and back matter kept (`FRT.0.0`…).
    pub intros: usize,
    pub parts: Vec<String>,
    /// Chapter summaries kept (`\cd`, as `chapter.intro`).
    pub chapter_intros: usize,
    /// Character styles whose text was left out (`\fig`, `\rq`, `\va`,
    /// `\vp`, `\ca`, `\cat`, `\ref`), by marker.
    pub skipped_spans: BTreeMap<String, usize>,
    /// Footnotes and cross-references in headings (psalm titles), kept with
    /// their heading (`heading.footnote`, `crossref.before`).
    pub heading_notes: usize,
    /// Markers this importer doesn't know (their text is kept).
    pub unknown_markers: BTreeMap<String, usize>,
    /// Text found outside any verse (e.g. before `\v 1`), by location.
    pub text_outside_verses: Vec<String>,
}

type ParsedVerse = VerseText;

#[derive(Debug)]
struct ParsedBook {
    book: &'static Book,
    chapters: BTreeMap<u32, BTreeMap<u32, ParsedVerse>>,
}

// ---- markers ---------------------------------------------------------------

const PARAGRAPH: &[&str] = &[
    "p", "m", "po", "pr", "cls", "pmo", "pm", "pmc", "pmr", "pi", "pi1", "pi2", "pi3", "mi", "nb", "pc", "ph", "ph1", "ph2", "ph3", "q", "q1", "q2", "q3",
    "q4", "qr", "qc", "qm", "qm1", "qm2", "qm3", "qd", "b", "li", "li1", "li2", "li3", "li4", "lh", "lf", "lim", "lim1", "lim2", "tr", "pb",
];
/// Lines that hold no text to read: identification, encoding, remarks,
/// status, and chapter labels. Left out and counted by marker.
const SKIP_LINE: &[&str] = &["ide", "rem", "usfm", "sts", "cl", "cp", "sd", "sd1", "sd2", "sd3", "sd4", "lit", "toca1", "toca2", "toca3"];
/// A book's names (SPEC.md §6): running header, long and short names,
/// abbreviation, kept on the first word of its introduction.
const NAME_LINE: &[(&str, &str)] = &[
    ("h", "book.name.header"),
    ("h1", "book.name.header"),
    ("h2", "book.name.header"),
    ("h3", "book.name.header"),
    ("toc1", "book.name.long"),
    ("toc2", "book.name.short"),
    ("toc3", "book.name.abbr"),
];
/// Titles and introductions: before chapter 1 they are the book's
/// introduction (`<Book>.0.0`), and in front and back matter its text, as
/// paragraphs named by their marker.
const INTRO_LINE: &[&str] = &[
    "mt", "mt1", "mt2", "mt3", "mt4", "mte", "mte1", "mte2", "imt", "imt1", "imt2", "imt3", "imt4", "imte", "imte1", "imte2", "is", "is1", "is2", "is3", "ip",
    "ipi", "im", "imi", "ipq", "imq", "ipr", "ipc", "iq", "iq1", "iq2", "iq3", "ili", "ili1", "ili2", "ib", "ie", "iex", "iot", "io", "io1", "io2", "io3", "io4",
    "periph",
];
/// Front and back matter: a file whose `\id` is one of these is kept as its
/// own part of the Bible (`FRT.0.0`), not a book.
const PARTS: &[(&str, bool)] = &[("FRT", true), ("INT", true), ("BAK", false), ("OTH", false), ("GLO", false), ("CNC", false), ("TDX", false), ("NDX", false)];
const HEADING_LINE: &[&str] = &["s", "s1", "s2", "s3", "s4", "ms", "ms1", "ms2", "ms3", "d", "sp", "qa", "sr"];
const CROSSREF_LINE: &[&str] = &["r", "mr"];
/// Character styles whose text is not part of the verse.
const SKIP_SPAN: &[&str] = &["fig", "rq", "va", "vp", "ca", "cat", "ref"];
/// Known character styles (text kept).
const CHAR: &[&str] = &[
    "add", "nd", "wj", "k", "bk", "tl", "sc", "it", "bd", "bdit", "em", "no", "pn", "png", "addpn", "qs", "qt", "qac", "sig", "sls", "ord", "sup", "dc",
    "w", "rb", "pro", "wg", "wh", "wa", "jmp", "xt", "fv", "litl", "lik", "liv", "liv1", "liv2", "th1", "th2", "th3", "th4", "tc1", "tc2", "tc3", "tc4",
    "thr1", "thr2", "tcr1", "tcr2", "tcr3", "tcr4", "ior", "iqt",
];

/// Strong's number without zero padding; letter suffixes are returned apart.
fn norm_strongs(s: &str) -> Option<(String, Option<String>)> {
    let s = s.trim().trim_start_matches("strong:");
    let mut chars = s.chars();
    let prefix = chars.next()?.to_ascii_uppercase();
    if prefix != 'H' && prefix != 'G' {
        return None;
    }
    let rest: String = chars.collect();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let suffix: String = rest[digits.len()..].to_string();
    if digits.is_empty() || !suffix.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let n: u32 = digits.parse().ok()?;
    let plain = format!("{prefix}{n}");
    let ext = (!suffix.is_empty()).then(|| format!("{plain}{}", suffix.to_ascii_lowercase()));
    Some((plain, ext))
}

/// `strong="H0430" x-morph="…"`, or a bare default attribute (the lemma).
fn parse_attrs(s: &str) -> Vec<(String, String)> {
    let s = s.trim();
    if !s.contains('=') {
        return if s.is_empty() { vec![] } else { vec![("lemma".into(), s.into())] };
    }
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim().to_string();
        let after = rest[eq + 1..].trim_start();
        let Some(body) = after.strip_prefix('"') else { break };
        let Some(end) = body.find('"') else { break };
        out.push((key, body[..end].to_string()));
        rest = &body[end + 1..];
    }
    out
}

/// Remove markers (and `|attributes`) from a short piece of USFM, keeping text.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    let mut in_attrs = false;
    while let Some(c) = chars.next() {
        if c == '\\' {
            let mut name = String::new();
            while let Some(&n) = chars.peek() {
                if n.is_ascii_alphanumeric() || n == '+' {
                    name.push(n);
                    chars.next();
                } else {
                    break;
                }
            }
            if chars.peek() == Some(&'*') {
                chars.next();
                in_attrs = false;
            } else if chars.peek() == Some(&' ') {
                chars.next();
            }
        } else if c == '|' {
            in_attrs = true;
        } else if !in_attrs {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A heading line's text and the notes in it: `\d A Prayer of Moses\f + \fr
/// 90:0 \ft …\f*` is the heading "A Prayer of Moses" and a footnote.
/// Returns the text without its notes, the footnotes and the
/// cross-references, each as [`note_text`].
fn split_notes(line: &str) -> std::result::Result<(String, Vec<String>, Vec<String>), String> {
    let mut text = String::new();
    let (mut notes, mut xrefs) = (Vec::new(), Vec::new());
    let mut rest = line;
    loop {
        let found = ["\\f ", "\\fe ", "\\ef ", "\\x ", "\\ex "].iter().filter_map(|m| rest.find(m).map(|i| (i, *m))).min();
        let Some((i, m)) = found else {
            text.push_str(rest);
            break;
        };
        text.push_str(&rest[..i]);
        let name = m[1..].trim_end();
        let body = &rest[i + m.len()..];
        let end = body.find(&format!("\\{name}*")).ok_or_else(|| format!("\\{name} without \\{name}* in a heading"))?;
        let t = note_text(&body[..end]);
        if !t.is_empty() {
            if name.contains('x') { xrefs.push(t) } else { notes.push(t) }
        }
        rest = &body[end + name.len() + 2..];
    }
    Ok((text, notes, xrefs))
}

/// [`plain`], keeping a leading or trailing space (word boundaries).
fn plain_keep_edges(s: &str) -> String {
    let p = plain(s);
    let lead = if s.starts_with(char::is_whitespace) { " " } else { "" };
    let trail = if s.ends_with(char::is_whitespace) { " " } else { "" };
    format!("{lead}{p}{trail}")
}

/// The text of a footnote or cross-reference body (`+ \fr 1.4 \ft …`),
/// without the caller, the origin reference and verse numbers.
fn note_text(body: &str) -> String {
    let body = body.trim_start();
    // the caller: one character (or `+`/`-`) before the first space
    let body = match body.split_once(char::is_whitespace) {
        Some((caller, rest)) if caller.chars().count() == 1 => rest,
        _ => body,
    };
    let mut out = String::new();
    let mut skip = false;
    let mut i = 0;
    let b = body.as_bytes();
    while i < body.len() {
        if b[i] == b'\\' {
            let start = i + 1;
            let mut j = start;
            while j < body.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'+') {
                j += 1;
            }
            let name = body[start..j].trim_start_matches('+');
            let end = j < body.len() && b[j] == b'*';
            if end {
                j += 1;
                if matches!(name, "fr" | "xo" | "fv") {
                    skip = false;
                }
            } else {
                skip = matches!(name, "fr" | "xo" | "fv");
                if j < body.len() && b[j] == b' ' {
                    j += 1;
                }
                // a new field (\\ft, \\fq) starts after a space; a character style
                // inside the note (\\+wh, \\+add) is part of the text around it
                let style = body[start..j].starts_with('+') || CHAR.contains(&name);
                if !style && !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            i = j;
        } else {
            let next = body[i..].find('\\').map_or(body.len(), |k| i + k);
            if !skip {
                out.push_str(&body[i..next]);
            }
            i = next;
        }
    }
    plain(&out)
}

struct Parser<'a> {
    file: &'a str,
    text: &'a str,
    i: usize,
    book: Option<&'static Book>,
    chapter: Option<u32>,
    verse: Option<(u32, Option<u32>)>,
    chapters: BTreeMap<u32, BTreeMap<u32, ParsedVerse>>,
    tb: TokenBuilder,
    /// Character styles open, innermost last.
    styles: Vec<String>,
    /// Text after `\c` before the first `\v`.
    pre_verse: String,
    /// Front or back matter (`FRT`, `GLO`…) rather than a book.
    part: Option<(String, bool)>,
    /// The book's names, for the first word of its introduction.
    names: Vec<(String, String)>,
    stats: &'a mut Stats,
}

/// What a file holds: a book, or front or back matter.
enum Parsed {
    Book(ParsedBook),
    Matter(sheaf_core::bible::Matter),
}

impl<'a> Parser<'a> {
    fn err(&self, msg: impl Into<String>) -> Error {
        let line = self.text[..self.i.min(self.text.len())].matches('\n').count() + 1;
        Error::Data { file: self.file.to_string(), line, msg: msg.into() }
    }

    fn rest_of_line(&mut self) -> &'a str {
        let end = self.text[self.i..].find('\n').map_or(self.text.len(), |k| self.i + k);
        let s = &self.text[self.i..end];
        self.i = end;
        s
    }

    /// The next whitespace-delimited word (a chapter or verse number).
    fn word(&mut self) -> &'a str {
        let rest = &self.text[self.i..];
        let start = rest.len() - rest.trim_start().len();
        let len = rest[start..].find(char::is_whitespace).unwrap_or(rest.len() - start);
        self.i += start + len;
        if self.text[self.i..].starts_with(' ') {
            self.i += 1;
        }
        &rest[start..start + len]
    }

    /// Up to the end marker `\name*` (or `\+name*`); returns the inner text.
    fn until_end(&mut self, name: &str) -> Result<&'a str> {
        let rest = &self.text[self.i..];
        let a = rest.find(&format!("\\{name}*"));
        // only look for the nested form before the plain one (not to the end of the file)
        let b = rest[..a.unwrap_or(rest.len())].find(&format!("\\+{name}*"));
        let (at, len) = match (a, b) {
            (Some(x), Some(y)) if y < x => (y, name.len() + 3),
            (Some(x), _) => (x, name.len() + 2),
            (None, Some(y)) => (y, name.len() + 3),
            (None, None) => return Err(self.err(format!("\\{name} without \\{name}*"))),
        };
        self.i += at + len;
        Ok(&rest[..at])
    }

    fn style_values(&self) -> Vec<(&'static str, &'static str)> {
        let mut v = Vec::new();
        if self.styles.iter().any(|s| s == "add") {
            v.push(("supplied", "1"));
        }
        if self.styles.iter().any(|s| s == "wj") {
            v.push(("wj", "1"));
        }
        // other character styles, named by their marker: \nd (LORD in small
        // capitals), \bd, \it, \qs (Selah), \k, \bk, \tl…
        for st in &self.styles {
            if let Some(name) = CHAR.iter().find(|c| **c == st.as_str() && !matches!(**c, "add" | "wj" | "w"))
                && !v.contains(&("style", *name))
            {
                v.push(("style", *name));
            }
        }
        v
    }

    fn text_piece(&mut self, s: &str, extra: &[(String, String)]) {
        if s.is_empty() {
            return;
        }
        // the KJV's paragraph sign is a paragraph mark, not a word
        let s = if s.contains('¶') {
            self.tb.before_next("paragraph.before", "¶");
            std::borrow::Cow::Owned(s.replace('¶', ""))
        } else {
            std::borrow::Cow::Borrowed(s)
        };
        if self.in_intro() {
            let values: Vec<(&str, &str)> = self.style_values();
            let mut values = values;
            values.extend(extra.iter().map(|(a, b)| (a.as_str(), b.as_str())));
            self.tb.text(&s, &values);
            return;
        }
        if self.verse.is_none() && self.chapter.is_some() {
            // text between \c and the first \v (a psalm section title written
            // as a paragraph): a heading for the first verse
            self.pre_verse.push_str(&s);
            return;
        }
        if self.verse.is_none() {
            if !s.trim().is_empty() {
                let at = format!("{} {}", self.book.map_or("?", |b| b.osis), self.chapter.map_or("intro".into(), |c| c.to_string()));
                self.stats.text_outside_verses.push(format!("{at}: {}", s.trim().chars().take(40).collect::<String>()));
            }
            return;
        }
        let mut values: Vec<(&str, &str)> = self.style_values();
        values.extend(extra.iter().map(|(a, b)| (a.as_str(), b.as_str())));
        self.tb.text(&s, &values);
    }

    /// Before chapter 1 of a book (its title and introduction), or in front
    /// or back matter.
    fn in_intro(&self) -> bool {
        self.chapter.is_none() && (self.book.is_some() || self.part.is_some())
    }

    /// The introduction's words, with the book's names on the first.
    fn finish_intro(&mut self) -> Vec<sheaf_core::tokens::BuiltToken> {
        let mut toks = self.tb.finish_unit();
        // a blank line or footnote waiting at its end stays with it
        let pending = self.tb.take_pending();
        let orphans = self.tb.take_orphans();
        if let Some(last) = toks.last_mut() {
            last.values.extend(orphans.into_iter().filter(|(l, _)| l != "paragraph.before"));
        }
        match toks.first_mut() {
            Some(t) => t.values.extend(std::mem::take(&mut self.names)),
            // without an introduction, the names go on the first verse's first word (SPEC §6)
            None if !pending.is_empty() => {
                *self.stats.skipped_lines.entry("text before the first chapter that is no introduction".into()).or_default() += pending.len();
            }
            None => {}
        }
        toks
    }

    fn flush_pre_verse(&mut self) {
        let t = std::mem::take(&mut self.pre_verse);
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() {
            self.tb.before_next("heading.before", &t);
            self.stats.headings += 1;
        }
    }

    fn end_verse(&mut self) -> Result<()> {
        let mut tokens = self.tb.finish_unit();
        if let Some(first) = tokens.first_mut().filter(|_| self.verse.is_some()) {
            first.values.extend(std::mem::take(&mut self.names));
        }
        let orphans = if self.verse.is_some() && tokens.is_empty() { self.tb.take_orphans() } else { vec![] };
        if let Some((v, range_to)) = self.verse.take() {
            let ch = self.chapter.ok_or_else(|| self.err("verse before any chapter"))?;
            let verses = self.chapters.entry(ch).or_default();
            if verses.contains_key(&v) {
                return Err(self.err(format!("verse {ch}:{v} appears twice")));
            }
            // a note on a verse with no text (e.g. "verse 25 is at 14:24") stays
            // in its chapter, on the last word before it
            if !orphans.is_empty() {
                match verses.values_mut().rev().find_map(|pv| pv.tokens.last_mut()) {
                    Some(t) => t.values.extend(orphans),
                    None => {
                        for (l, val) in orphans {
                            self.tb.on_current(&l, &val);
                        }
                    }
                }
            }
            verses.insert(v, ParsedVerse { tokens, range_to });
        }
        Ok(())
    }

    fn run(mut self) -> Result<Option<Parsed>> {
        let text = self.text;
        while self.i < text.len() {
            let rest = &text[self.i..];
            if !rest.starts_with('\\') {
                let next = rest.find('\\').unwrap_or(rest.len());
                let piece = &rest[..next];
                self.i += next;
                self.text_piece(piece, &[]);
                continue;
            }
            // a marker: \name, \+name, \name*
            let bytes = rest.as_bytes();
            let mut j = 1;
            while j < rest.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'+' || bytes[j] == b'-') {
                j += 1;
            }
            let raw = &rest[1..j];
            let name = raw.trim_start_matches('+').to_string();
            let is_end = j < rest.len() && bytes[j] == b'*';
            self.i += j + usize::from(is_end);
            if !is_end && text[self.i..].starts_with([' ', '\t', '\n', '\r']) && !text[self.i..].starts_with("\r\n") {
                self.i += 1;
            } else if !is_end && text[self.i..].starts_with("\r\n") {
                self.i += 2;
            }
            if name.is_empty() {
                return Err(self.err("a backslash that starts no marker"));
            }
            // milestones (`\zaln-s |…\*`, `\qt-e\*`): attributes only, no text
            if name.ends_with("-s") || name.ends_with("-e") {
                if !is_end {
                    let rest = &text[self.i..];
                    let end = rest.find("\\*").ok_or_else(|| self.err(format!("\\{name} milestone without \\*")))?;
                    self.i += end + 2;
                }
                *self.stats.unknown_markers.entry(format!("{name} (milestone)")).or_default() += 1;
                continue;
            }
            if is_end {
                if let Some(k) = self.styles.iter().rposition(|s| *s == name) {
                    self.styles.truncate(k);
                }
                continue;
            }
            match name.as_str() {
                "id" => {
                    let code = self.word().to_string();
                    let _ = self.rest_of_line();
                    match (sheaf_refs::book_by_usfm(&code), PARTS.iter().find(|(p, _)| *p == code)) {
                        (Some(b), _) => self.book = Some(b),
                        (None, Some((p, front))) => self.part = Some((p.to_string(), *front)),
                        (None, None) => {
                            self.stats.skipped_files.push(format!("{}: \\id {code} is not a Bible book or a known part (front matter, glossary…)", self.file));
                            return Ok(None);
                        }
                    }
                }
                "c" => {
                    if self.part.is_some() {
                        return Err(self.err("a chapter in front or back matter"));
                    }
                    if self.chapter.is_none() {
                        let toks = self.finish_intro();
                        if !toks.is_empty() {
                            self.chapters.entry(0).or_default().insert(0, ParsedVerse { tokens: toks, range_to: None });
                            self.stats.intros += 1;
                        }
                    }
                    self.end_verse()?;
                    self.flush_pre_verse();
                    let n = self.word();
                    let n: u32 = n.parse().map_err(|_| self.err(format!("bad chapter number {n:?}")))?;
                    if n == 0 || self.chapters.contains_key(&n) {
                        return Err(self.err(format!("chapter {n} is zero or appears twice")));
                    }
                    self.chapters.insert(n, BTreeMap::new());
                    self.chapter = Some(n);
                }
                "v" => {
                    self.end_verse()?;
                    if self.chapter.is_none() {
                        return Err(self.err("\\v before any \\c"));
                    }
                    self.flush_pre_verse();
                    let n = self.word().to_string();
                    let (a, b) = match n.split_once(['-', '–']) {
                        Some((a, b)) => (a, Some(b)),
                        None => (n.as_str(), None),
                    };
                    let digits = |s: &str| s.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<u32>().ok().filter(|&x| x > 0);
                    let v = digits(a).ok_or_else(|| self.err(format!("bad verse number {n:?}")))?;
                    let to = match b {
                        Some(b) => Some(digits(b).filter(|&t| t > v).ok_or_else(|| self.err(format!("bad verse range {n:?}")))?),
                        None => None,
                    };
                    let ch = self.chapter.unwrap_or(0);
                    if self.chapters.get(&ch).is_some_and(|vs| vs.contains_key(&v)) {
                        return Err(self.err(format!("verse {ch}:{v} appears twice")));
                    }
                    self.verse = Some((v, to));
                }
                "w" => {
                    let body = self.until_end("w")?;
                    let (words, attrs) = body.rsplit_once('|').unwrap_or((body, ""));
                    let mut extra: Vec<(String, String)> = Vec::new();
                    for (k, v) in parse_attrs(attrs) {
                        match k.as_str() {
                            "strong" => {
                                for s in v.split([',', ' ']).filter(|s| !s.is_empty()) {
                                    if let Some((plain, ext)) = norm_strongs(s) {
                                        extra.push(("strongs".into(), plain));
                                        if let Some(e) = ext {
                                            extra.push(("strongs.extended".into(), e));
                                        }
                                    } else {
                                        return Err(self.err(format!("bad Strong's number {s:?}")));
                                    }
                                }
                            }
                            "lemma" => extra.push(("lemma.usfm".into(), v)),
                            "x-morph" => extra.push(("morph.usfm".into(), v)),
                            other => *self.stats.unknown_markers.entry(format!("w@{other} (attribute left out)")).or_default() += 1,
                        }
                    }
                    // spacing comes from the source around the marker
                    let words = plain_keep_edges(words);
                    self.text_piece(&words, &extra);
                }
                "f" | "fe" | "ef" | "x" | "ex" => {
                    let body = self.until_end(&name)?;
                    let t = note_text(body);
                    let foot = !name.contains('x');
                    if t.is_empty() {
                    } else if self.in_intro() || self.verse.is_some() {
                        self.tb.on_current(if foot { "footnote" } else { "crossref" }, &t);
                        if foot { self.stats.footnotes += 1 } else { self.stats.crossrefs += 1 }
                    } else if self.chapter.is_some() {
                        // after \c, before \v 1: on the title written as text, or the first word
                        if !self.pre_verse.trim().is_empty() {
                            self.tb.before_next(if foot { "heading.footnote" } else { "crossref.before" }, &t);
                            self.stats.heading_notes += 1;
                        } else {
                            self.tb.before_next(if foot { "footnote" } else { "crossref" }, &t);
                            if foot { self.stats.footnotes += 1 } else { self.stats.crossrefs += 1 }
                        }
                    } else {
                        let at = self.book.map_or("?", |b| b.osis);
                        self.stats.text_outside_verses.push(format!("{at} intro: a note: {}", t.chars().take(40).collect::<String>()));
                    }
                }
                n if SKIP_SPAN.contains(&n) => {
                    let body = self.until_end(n)?;
                    if !body.trim().is_empty() {
                        *self.stats.skipped_spans.entry(n.to_string()).or_default() += 1;
                    }
                }
                "cd" => {
                    // a chapter's summary, printed before its first verse
                    let t = plain(self.rest_of_line());
                    if !t.is_empty() {
                        self.tb.before_next("chapter.intro", &t);
                        self.stats.chapter_intros += 1;
                    }
                }
                n if SKIP_LINE.contains(&n) => {
                    let _ = self.rest_of_line();
                    *self.stats.skipped_lines.entry(n.to_string()).or_default() += 1;
                }
                n if NAME_LINE.iter().any(|(m, _)| *m == n) => {
                    let layer = NAME_LINE.iter().find(|(m, _)| *m == n).map(|(_, l)| *l).unwrap_or_default();
                    let v = plain(self.rest_of_line());
                    if !v.is_empty() && !self.names.iter().any(|(l, x)| l == layer && *x == v) {
                        self.names.push((layer.to_string(), v));
                    }
                }
                n if INTRO_LINE.contains(&n) => {
                    if self.in_intro() {
                        // its text follows on the line, read as any other
                        self.tb.before_next("paragraph.before", n);
                        if n == "periph" {
                            // `\periph Title Page|id="title"`: the title, without its attributes
                            let line = self.rest_of_line();
                            let title = line.split('|').next().unwrap_or("").trim().to_string();
                            self.text_piece(&title, &[]);
                        }
                    } else {
                        let _ = self.rest_of_line();
                        *self.stats.skipped_lines.entry(format!("{n} (after chapter 1)")).or_default() += 1;
                    }
                }
                n if HEADING_LINE.contains(&n) || CROSSREF_LINE.contains(&n) => {
                    let line = self.rest_of_line();
                    let (text, notes, xrefs) = split_notes(line).map_err(|m| self.err(m))?;
                    let t = plain(&text);
                    let layer = if HEADING_LINE.contains(&n) { "heading.before" } else { "crossref.before" };
                    if !t.is_empty() {
                        self.tb.before_next(layer, &t);
                        if layer == "heading.before" {
                            self.stats.headings += 1;
                        }
                    } else if !notes.is_empty() || !xrefs.is_empty() {
                        return Err(self.err(format!("notes on an empty \\{n} line")));
                    }
                    // a heading's notes go with it: the last heading before the word
                    for note in notes {
                        self.tb.before_next("heading.footnote", &note);
                        self.stats.heading_notes += 1;
                    }
                    for x in xrefs {
                        self.tb.before_next("crossref.before", &x);
                        self.stats.heading_notes += 1;
                    }
                }
                n if PARAGRAPH.contains(&n) => {
                    self.tb.before_next("paragraph.before", n);
                }
                n if CHAR.contains(&n) => self.styles.push(n.to_string()),
                n => {
                    *self.stats.unknown_markers.entry(n.to_string()).or_default() += 1;
                    // a character style if it is closed later on this line
                    let line_end = text[self.i..].find('\n').map_or(text.len(), |k| self.i + k);
                    if text[self.i..line_end].contains(&format!("\\{n}*")) {
                        self.styles.push(n.to_string());
                    }
                }
            }
        }
        if let Some((part, front)) = self.part.clone() {
            let tokens = self.finish_intro();
            if tokens.is_empty() {
                self.stats.skipped_files.push(format!("{}: {part} has no text", self.file));
                return Ok(None);
            }
            return Ok(Some(Parsed::Matter(sheaf_core::bible::Matter { part, text: VerseText { tokens, range_to: None }, front })));
        }
        if self.chapter.is_none() {
            return Err(self.err("a book with no chapters"));
        }
        self.end_verse()?;
        let book = self.book.ok_or_else(|| self.err("no \\id line"))?;
        Ok(Some(Parsed::Book(ParsedBook { book, chapters: self.chapters })))
    }
}

/// The USFM files in a folder (`*.usfm`, `*.sfm`), in name order.
pub fn usfm_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("usfm") || x.eq_ignore_ascii_case("sfm")))
        .collect();
    v.sort();
    if v.is_empty() {
        return Err(Error::Invalid(format!("no .usfm or .sfm files in {}", dir.display())));
    }
    Ok(v)
}

/// Declarations of the layers this importer writes.
pub fn layer(id: &str) -> Option<LayerDef<'static>> {
    let (id, kind, search, scheme, desc): (&'static str, LayerKind, bool, Option<&'static str>, &'static str) = match id {
        "strongs" => ("strongs", LayerKind::TokenCol, true, Some("strongs"), "Strong's number of the original word this word translates"),
        "strongs.extended" => ("strongs.extended", LayerKind::TokenAttr, true, Some("strongs"), "Strong's number with its letter suffix, as given"),
        "lemma.usfm" => ("lemma.usfm", LayerKind::TokenCol, true, None, "The lemma attribute of \\w, as given"),
        "morph.usfm" => ("morph.usfm", LayerKind::TokenCol, false, None, "The x-morph attribute of \\w, as given"),
        "supplied" => ("supplied", LayerKind::TokenAttr, false, None, "'1' for words the translators supplied (usually printed in italics)"),
        "style" => ("style", LayerKind::TokenAttr, false, Some("usfm-char"), "A character style of this word, named by its USFM marker (nd: the divine name in small capitals; bd, it, em, sc, sup; qs: Selah; k: a keyword; bk: a book's title; tl: transliterated…)"),
        "wj" => ("wj", LayerKind::TokenAttr, false, None, "'1' for the words of Jesus (red letters)"),
        "paragraph.before" => ("paragraph.before", LayerKind::TokenAttr, false, Some("usfm-paragraph"), "A paragraph starts before this word; the value is the USFM marker (p, q1, m, …) or ¶"),
        "heading.before" => ("heading.before", LayerKind::TokenData, false, None, "Section heading or psalm title before this word"),
        "crossref.before" => ("crossref.before", LayerKind::TokenData, false, None, "Parallel-passage references printed under the heading before this word"),
        "footnote" => ("footnote", LayerKind::TokenData, false, None, "Translator's footnote attached after this word"),
        "book.name.header" => ("book.name.header", LayerKind::TokenAttr, true, None, "The book's running header (USFM \\h), on the first word of its introduction (or of its first verse)"),
        "book.name.long" => ("book.name.long", LayerKind::TokenAttr, true, None, "The book's long name (USFM \\toc1), on the first word of its introduction (or of its first verse)"),
        "book.name.short" => ("book.name.short", LayerKind::TokenAttr, true, None, "The book's short name (USFM \\toc2), on the first word of its introduction (or of its first verse)"),
        "book.name.abbr" => ("book.name.abbr", LayerKind::TokenAttr, true, None, "The book's abbreviation (USFM \\toc3), on the first word of its introduction (or of its first verse)"),
        "heading.footnote" => ("heading.footnote", LayerKind::TokenData, false, None, "Translator's footnote on the last heading before this word (a psalm title's note)"),
        "chapter.intro" => ("chapter.intro", LayerKind::TokenData, false, None, "A chapter's summary (USFM \\cd), printed after its number and before this, its first verse's first word"),
        "crossref" => ("crossref", LayerKind::TokenData, false, None, "Cross-references attached after this word"),
        _ => return None,
    };
    Some(LayerDef { id, kind, search, value_scheme: scheme, description: desc, license: None, attribution: None })
}

/// Import USFM files (one book each) into a new Sheaf file.
pub fn import(files: &[PathBuf], meta: &Meta, out: &Path) -> Result<Stats> {
    if meta.license_spdx.trim().is_empty() {
        return Err(Error::Invalid("a licence (SPDX) is required".into()));
    }
    let mut stats = Stats::default();
    let mut books: Vec<ParsedBook> = Vec::new();
    let mut matter: Vec<sheaf_core::bible::Matter> = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(f).map_err(|e| Error::Invalid(format!("{}: {e}", f.display())))?;
        let text = text.trim_start_matches('\u{feff}');
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let p = Parser {
            file: &name,
            text,
            i: 0,
            book: None,
            chapter: None,
            verse: None,
            chapters: BTreeMap::new(),
            tb: TokenBuilder::new(),
            styles: Vec::new(),
            pre_verse: String::new(),
            part: None,
            names: Vec::new(),
            stats: &mut stats,
        };
        match p.run()? {
            Some(Parsed::Book(b)) => {
                if books.iter().any(|x| x.book.osis == b.book.osis) {
                    return Err(Error::Invalid(format!("{name}: {} appears in two files", b.book.name)));
                }
                books.push(b);
            }
            Some(Parsed::Matter(m)) => {
                if matter.iter().any(|x: &sheaf_core::bible::Matter| x.part == m.part) {
                    return Err(Error::Invalid(format!("{name}: {} appears in two files", m.part)));
                }
                matter.push(m);
            }
            None => {}
        }
    }
    if books.is_empty() {
        return Err(Error::Invalid("no Bible books found".into()));
    }

    if meta.drop_strongs.is_some() {
        for t in books.iter_mut().flat_map(|b| b.chapters.values_mut()).flat_map(|c| c.values_mut()).flat_map(|v| v.tokens.iter_mut()).chain(matter.iter_mut().flat_map(|m| m.text.tokens.iter_mut())) {
            t.values.retain(|(l, _)| l != "strongs" && l != "strongs.extended");
        }
    }
    let texts: Vec<BookText> = books.into_iter().map(|b| BookText { book: b.book, chapters: b.chapters }).collect();
    let mut m: Vec<(String, String)> = [
        ("resource.id", meta.id.as_str()),
        ("resource.version", meta.revision.as_str()),
        ("resource.title", meta.title.as_str()),
        ("resource.abbreviation", meta.abbreviation.as_str()),
        ("resource.profile", "bible"),
        ("resource.language", meta.language.as_str()),
        ("license.spdx", meta.license_spdx.as_str()),
        ("license.permitted_uses", meta.permitted_uses.as_str()),
        ("provenance.source", meta.source.as_str()),
        ("provenance.revision", meta.revision.as_str()),
        ("provenance.converter", concat!("sheaf-import-usfm ", env!("CARGO_PKG_VERSION"))),
        ("text.direction", "ltr"),
        ("text.normalization", "source"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    if let Some(n) = &meta.license_notes {
        m.push(("license.notes".into(), n.clone()));
    }
    if let Some(n) = &meta.drop_strongs {
        m.push(("text.strongs_note".into(), format!("The source's Strong's numbers were left out: {n}")));
    }
    if let Some(a) = &meta.attribution {
        m.push(("license.attribution".into(), a.clone()));
    }
    let opt = BibleOptions { meta: m, scheme_slug: &meta.scheme_slug, title: &meta.title, layer: &layer, ref_map: &meta.ref_map };
    // front matter first in its files' order (FRT before INT), back matter likewise
    stats.parts = matter.iter().map(|m| m.part.clone()).collect();
    let wr = write_bible_with(&texts, &matter, &opt, out)?;
    stats.books = wr.books;
    stats.chapters = wr.chapters;
    stats.verses = wr.verses;
    stats.empty_verses = wr.empty_verses;
    stats.tokens = wr.tokens;
    stats.strongs = wr.strongs;
    stats.versification = wr.versification;
    stats.unmapped_chapters = wr.unmapped_chapters;
    stats.mapped_verses = wr.mapped_verses;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strongs_and_attrs() {
        assert_eq!(norm_strongs("H0430"), Some(("H430".into(), None)));
        assert_eq!(norm_strongs("G2316"), Some(("G2316".into(), None)));
        assert_eq!(norm_strongs("H1254A"), Some(("H1254".into(), Some("H1254a".into()))));
        assert_eq!(norm_strongs("X12"), None);
        assert_eq!(parse_attrs(r#"strong="H0430" x-morph="He,Ncmpa""#), [("strong".into(), "H0430".into()), ("x-morph".into(), "He,Ncmpa".into())]);
        assert_eq!(parse_attrs("grace"), [("lemma".into(), "grace".into())]);
    }

    #[test]
    fn notes() {
        assert_eq!(note_text(r"+ \fr 1.4 \ft the light from…: Heb. between the light"), "the light from…: Heb. between the light");
        assert_eq!(note_text(r"- \xo 1:1 \xt John 1:1; Heb 11:3"), "John 1:1; Heb 11:3");
        assert_eq!(note_text(r"+ \fr 3:16 \ft Or \fqa only begotten\fqa* Son"), "Or only begotten Son");
    }
}
