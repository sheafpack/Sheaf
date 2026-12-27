//! Philip Schaff's *The Creeds of Christendom* (Harper, 1877; fourth
//! edition revised by David S. Schaff, 1905 and 1919), as the Christian
//! Classics Ethereal Library transcribed it in ThML: the documents in
//! English, each a resource of its own (SPEC.md §14.1).
//!
//! The markup is read strictly: every element, attribute and style
//! property is named here, and one not known yet fails the import, so
//! nothing is dropped unseen. Schaff prints most documents in columns,
//! the original beside the English; a document's reader takes the English
//! column and leaves the others to the volume itself.

use std::collections::BTreeMap;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use sheaf_import_commentary::{RunBuilder, Section};

use crate::{Error, Result, bad};

// ----------------------------------------------------------------------
// The markup, as a tree

#[derive(Debug, Clone)]
pub enum Node {
    El(El),
    Text(String),
}

#[derive(Debug, Clone)]
pub struct El {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub kids: Vec<Node>,
    /// Where it starts in the file, for messages.
    pub at: u64,
}

impl El {
    pub fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }

    /// The element with this `id`.
    pub fn by_id(&self, id: &str) -> Option<&El> {
        if self.attr("id") == Some(id) {
            return Some(self);
        }
        self.els().find_map(|e| e.by_id(id))
    }

    pub fn els(&self) -> impl Iterator<Item = &El> {
        self.kids.iter().filter_map(|k| match k {
            Node::El(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// Its text, markup left out.
    pub fn plain(&self) -> String {
        let mut s = String::new();
        for k in &self.kids {
            match k {
                Node::Text(t) => s.push_str(t),
                Node::El(e) => s.push_str(&e.plain()),
            }
        }
        s
    }
}

fn attrs_of(e: &BytesStart<'_>, at: &str) -> Result<Vec<(String, String)>> {
    let mut v = Vec::new();
    for a in e.attributes() {
        let a = a.map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        let k = String::from_utf8_lossy(a.key.local_name().as_ref()).into_owned();
        let raw = std::str::from_utf8(&a.value).map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        let val = quick_xml::escape::unescape(raw).map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        v.push((k, val.into_owned()));
    }
    Ok(v)
}

/// Read a ThML file into a tree (the document type and comments left out).
pub fn parse(text: &str, name: &str) -> Result<El> {
    let mut rd = Reader::from_str(text);
    let mut stack = vec![El { name: String::new(), attrs: vec![], kids: vec![], at: 0 }];
    let push_text = |stack: &mut Vec<El>, s: &str| {
        let top = stack.last_mut().expect("the root stays");
        if let Some(Node::Text(t)) = top.kids.last_mut() {
            t.push_str(s);
        } else {
            top.kids.push(Node::Text(s.to_string()));
        }
    };
    loop {
        let pos = rd.buffer_position();
        let at = format!("{name} byte {pos}");
        let ev = rd.read_event().map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        match ev {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let el = El { name: String::from_utf8_lossy(e.local_name().as_ref()).into_owned(), attrs: attrs_of(e, &at)?, kids: vec![], at: pos };
                if matches!(ev, Event::Empty(_)) {
                    stack.last_mut().expect("the root stays").kids.push(Node::El(el));
                } else {
                    stack.push(el);
                }
            }
            Event::End(ref e) => {
                let n = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                let el = stack.pop().filter(|el| el.name == n && !el.name.is_empty()).ok_or_else(|| Error::Invalid(format!("{at}: </{n}> closes nothing open")))?;
                stack.last_mut().ok_or_else(|| Error::Invalid(format!("{at}: unbalanced markup")))?.kids.push(Node::El(el));
            }
            Event::Text(t) => push_text(&mut stack, &t.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?),
            Event::CData(t) => push_text(&mut stack, &t.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?),
            Event::GeneralRef(r) => {
                let n = r.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
                let entity = format!("&{n};");
                let s = quick_xml::escape::unescape(&entity).map_err(|x| Error::Invalid(format!("{at}: the entity {entity} isn't known: {x}")))?.into_owned();
                push_text(&mut stack, &s);
            }
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::DocType(_) | Event::PI(_) => {}
        }
    }
    let root = stack.pop().filter(|_| stack.is_empty()).ok_or_else(|| Error::Invalid(format!("{name}: ends inside an element")))?;
    Ok(root)
}

/// CCEL's links that point elsewhere than their printed text, each
/// corrected only from what the text itself says: (the `scripRef`'s id,
/// its `osisRef`, the passage the text names).
const LINKS: &[(&str, &str, &str)] = &[
    // Canons of Dort, Latin, Rejection of errors V.9: "ver. 15" after John 17:11
    ("iv.xvi-p309.4", "John.27.15", "John.17.15"),
];

/// The transcription's slips, each checked against the printed page (the
/// 1877 scan, archive.org `creedsofchriste03scha`): (the element's id, as
/// transcribed, as printed).
const TEXT: &[(&str, &str, &str)] = &[
    // the Belgic Confession's article titles
    ("iv.viii-p7.885", "PERSON OP CHRIST", "PERSON OF CHRIST"),
    ("iv.viii-p7.951", "OP THE SATISFACTION", "OF THE SATISFACTION"),
    ("iv.viii-p7.1260", "OF CHRIST' INTERCESSION", "OF CHRIST'S INTERCESSION"),
    ("iv.viii-p7.1475", "DIFFERS PROM THE", "DIFFERS FROM THE"),
    // and its text
    ("iv.viii-p5", "German editlons", "German editions"),
    ("iv.viii-p2", "évanigelique", "évangélique"),
    ("iv.viii-p7.1743", "our sonls", "our souls"),
    ("iv.viii-p7.1479", "world assumer to", "world assume to"),
    ("iv.viii-p7.1496", "the truer Church", "the true Church"),
    ("iv.viii-p7.1581", "according to tbeir", "according to their"),
    // the Thirty-Nine Articles of 1571
    ("iv.xi-p31.111", "iustiflcation", "iustification"),
    ("iv.xi-p31.159", "vnprofltable", "vnprofitable"),
    ("iv.xi-p31.212", "rnankynd", "mankynd"),
    // and of 1801, Article VI's books
    ("iv.xi-p30", "Macabees", "Maccabees"),
    ("iv.xi-p31", "Macabees", "Maccabees"),
    // the Thirty-Nine Articles, the American revision's number of Article IX
    ("iv.xi-p31.45", "IV.", "IX."),
    ("iv.xi-p20.92", "Saltation", "Salvation"),
    // and of Article XXXIII ("Of excommunicate Persons")
    ("iv.xi-p45.31", "XXXII.", "XXXIII."),
    // the Canons of Dort in English: both editions print "Art. XII."
    ("iv.xvi-p373", "Aet. XII.", "Art. XII."),
    ("iv.xvi-p429", "genius and. neces", "genius and neces"),
];

// ----------------------------------------------------------------------
// Looks: style properties, classes and languages

/// How a block or a run of text is printed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Look {
    pub i: bool,
    pub b: bool,
    pub sc: bool,
    pub sup: bool,
    pub u: bool,
    /// Letters spaced out (emphasis in German and Latin type).
    pub spaced: bool,
    /// `text-indent` more than nothing: a paragraph's first line.
    pub indent: bool,
    /// A hanging indent (`text-indent` below nothing).
    pub hanging: bool,
    pub center: bool,
    /// Below the body size (`smaller`, `x-small` …) or above it.
    pub smaller: bool,
    pub larger: bool,
    /// Printed in red (the rubrics of a liturgy).
    pub red: bool,
    pub lang: Option<&'static str>,
}

impl Look {
    /// The `style` layer values (SPEC.md §12) for text so printed.
    pub fn styles(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        for (on, s) in [(self.b, "b"), (self.i, "i"), (self.sc, "sc"), (self.sup, "sup"), (self.u, "u")] {
            if on {
                v.push(s);
            }
        }
        v
    }
}

/// ISO 639-3 for the source's language codes; English is `None`.
fn lang_code(v: &str, at: &str) -> Result<Option<&'static str>> {
    Ok(Some(match v {
        "LA" | "la" | "latin" | "Latin" => "lat",
        "EL" | "el" | "Greek" | "greek" => "grc",
        "DE" | "de" => "deu",
        "FR" | "fr" => "fra",
        "NL" | "nl" => "nld",
        "HE" | "he" | "Hebrew" => "hbo",
        "IT" | "it" => "ita",
        "en" | "en-us" | "EN" => return Ok(None),
        _ => return bad(format!("{at}: the language {v:?} isn't known")),
    }))
}

/// Apply an element's `style`, `class` and `lang` to the look it inherits.
fn look_of(e: &El, base: Look, at: &str) -> Result<Look> {
    let mut l = base;
    if let Some(v) = e.attr("lang") {
        l.lang = lang_code(v, at)?;
    }
    if let Some(c) = e.attr("class") {
        for c in c.split_whitespace() {
            match c {
                "sc" | "smallcaps" => l.sc = true,
                "Greek" => l.lang = Some("grc"),
                "Hebrew" => l.lang = Some("hbo"),
                "Latin" | "latin" => l.lang = Some("lat"),
                "center" | "Center" => l.center = true,
                // paragraph kinds of the transcription, printed alike
                "Continue" | "Normal" | "footnote" | "unclear" | "Note" | "Verse" | "List5" | "TOC" | "Index" | "index" | "Index1" | "bbook" | "bref" | "pages" | "blackletter" | "W30" => {}
                _ => return bad(format!("{at}: the class {c:?} isn't known")),
            }
        }
    }
    if let Some(st) = e.attr("style") {
        for decl in st.split(';').map(str::trim).filter(|d| !d.is_empty()) {
            let (k, v) = decl.split_once(':').ok_or_else(|| Error::Invalid(format!("{at}: style {decl:?}")))?;
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase());
            match k.as_str() {
                // the page's layout, not the text's
                "width" | "height" | "vertical-align" | "overflow" | "line-height" | "margin" | "margin-left" | "margin-right" | "margin-top" | "margin-bottom" | "padding" | "padding-left" | "padding-right" | "padding-top" | "padding-bottom" | "border" | "border-top" | "border-bottom" | "border-left" | "border-right" | "border-collapse" | "white-space" | "display" | "float" | "clear" | "position" | "top" | "left" | "word-spacing" => {}
                "text-indent" => {
                    let n = v.trim_start_matches('-');
                    let zero = n.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%').trim_start_matches('.').chars().all(|c| c == '0');
                    l.indent = !v.starts_with('-') && !zero;
                    l.hanging = v.starts_with('-') && !zero;
                }
                "text-align" => match v.as_str() {
                    "center" => l.center = true,
                    "left" | "right" | "justify" => l.center = false,
                    _ => return bad(format!("{at}: text-align {v:?}")),
                },
                "font-size" => match v.as_str() {
                    "smaller" | "small" | "x-small" | "xx-small" | "80%" | "90%" | "85%" | "75%" | "70%" | "9pt" | "8pt" | "10pt" => (l.smaller, l.larger) = (true, false),
                    "medium" | "100%" | "12pt" => (l.smaller, l.larger) = (false, false),
                    "larger" | "large" | "x-large" | "xx-large" | "120%" | "14pt" | "16pt" | "18pt" => (l.smaller, l.larger) = (false, true),
                    _ => return bad(format!("{at}: font-size {v:?}")),
                },
                "font-weight" => match v.as_str() {
                    "bold" | "bolder" | "600" | "700" | "800" | "900" => l.b = true,
                    "normal" | "400" => l.b = false,
                    _ => return bad(format!("{at}: font-weight {v:?}")),
                },
                "font-style" => match v.as_str() {
                    "italic" | "oblique" => l.i = true,
                    "normal" => l.i = false,
                    _ => return bad(format!("{at}: font-style {v:?}")),
                },
                "font-variant" => match v.as_str() {
                    "small-caps" => l.sc = true,
                    "normal" => l.sc = false,
                    _ => return bad(format!("{at}: font-variant {v:?}")),
                },
                "text-decoration" => match v.as_str() {
                    "underline" => l.u = true,
                    "none" => l.u = false,
                    _ => return bad(format!("{at}: text-decoration {v:?}")),
                },
                "letter-spacing" => l.spaced = v != "normal" && v != "0",
                "color" => match v.as_str() {
                    "red" | "#ff0000" | "#f00" => l.red = true,
                    "black" | "#000000" | "#000" => l.red = false,
                    _ => return bad(format!("{at}: color {v:?}")),
                },
                _ => return bad(format!("{at}: the style property {k:?} isn't known")),
            }
        }
    }
    Ok(l)
}

/// The attributes each element may have; any other fails the import.
fn check_attrs(e: &El, at: &str) -> Result<()> {
    let allowed: &[&str] = match e.name.as_str() {
        "div1" | "div2" | "div3" | "div4" => &["id", "title", "shorttitle", "type", "progress", "prev", "next"],
        "div" | "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "span" | "td" | "th" | "tr" | "li" | "ul" | "blockquote" | "small" | "big" | "i" | "b" | "sup" | "cite" | "hr" => &["id", "class", "style", "lang", "colspan", "rowspan", "dir"],
        "table" => &["id", "style", "border", "cellpadding", "cellspacing", "width"],
        "col" => &["id", "span", "valign", "width"],
        "note" => &["id", "n", "place"],
        "scripRef" => &["id", "passage", "parsed", "osisRef", "version"],
        "pb" => &["id", "n", "href"],
        "a" => &["id", "class", "href"],
        "name" => &["id", "title"],
        "img" => &["id", "src", "alt", "style"],
        "br" => &["id"],
        "insertIndex" => &["id", "type", "lang"],
        _ => return bad(format!("{at}: the element <{}> isn't known", e.name)),
    };
    if let Some((k, _)) = e.attrs.iter().find(|(k, _)| !allowed.contains(&k.as_str())) {
        return bad(format!("{at}: <{}> has an attribute {k:?} that isn't known", e.name));
    }
    Ok(())
}

// ----------------------------------------------------------------------
// Blocks: the text as a stream of paragraphs and cells

/// A footnote as printed: plain text, and the references it links.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Note {
    pub text: String,
    pub refs: Vec<String>,
    /// Nothing but references and punctuation: a proof.
    pub only_refs: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Text { s: String, look: Look, refs: Vec<String> },
    Note(Note),
    /// A line break.
    Br,
    /// A printed page begins (SPEC.md §12.2).
    Page(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Para,
    Heading(u8),
    Item,
    /// A rule across the page.
    Rule,
    /// A picture (the facsimiles of title pages).
    Image,
    /// A table cell: which table, row and column, of how many cells in
    /// the row, and the columns and rows it spans (`2`, `1x3`) when more
    /// than one.
    Cell { table: usize, row: usize, col: usize, cols: usize, head: bool, span: Option<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub kind: Kind,
    pub look: Look,
    pub pieces: Vec<Piece>,
    /// Printed pages that begin before it.
    pub pages: Vec<String>,
    /// The `id` of the element it comes from, for messages and choosing.
    pub id: String,
    /// The `div1`–`div4` it is in, innermost last.
    pub divs: Vec<String>,
    /// References its links name that the KJV doesn't have: (where, osisRef).
    /// The text keeps them, unlinked; a reader of the block decides.
    pub bad_refs: Vec<(String, String)>,
}

impl Block {
    /// The text as printed, notes left out, spaces squashed.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for p in &self.pieces {
            match p {
                Piece::Text { s: t, .. } => s.push_str(t),
                Piece::Br => s.push(' '),
                Piece::Note(_) | Piece::Page(_) => {}
            }
        }
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn notes(&self) -> impl Iterator<Item = &Note> {
        self.pieces.iter().filter_map(|p| match p {
            Piece::Note(n) => Some(n),
            _ => None,
        })
    }
}

/// What the flattening met that the text doesn't keep, by kind.
pub type Counts = BTreeMap<String, usize>;

struct Flat<'a> {
    file: &'a str,
    out: Vec<Block>,
    pages: Vec<String>,
    tables: usize,
    divs: Vec<String>,
    counts: Counts,
    /// References the source links that the KJV doesn't have, as (where,
    /// osisRef), for the block being read.
    bad_refs: Vec<(String, String)>,
    /// The [`LINKS`] corrections used, by id.
    fixed: Vec<String>,
    /// [`TEXT`] corrections whose element is here but whose text isn't.
    unused: Vec<String>,
    /// The ids of the elements inside the block being read.
    inner: Vec<String>,
}

impl Flat<'_> {
    fn at(&self, e: &El) -> String {
        format!("{} byte {}", self.file, e.at)
    }

    fn block(&mut self, kind: Kind, look: Look, mut pieces: Vec<Piece>, id: &str) {
        let inner = std::mem::take(&mut self.inner);
        for (_, wrong, right) in TEXT.iter().filter(|t| t.0 == id || inner.iter().any(|i| i == t.0)) {
            let hit = pieces.iter_mut().find_map(|p| match p {
                Piece::Text { s, .. } if s.contains(wrong) => Some(s),
                _ => None,
            });
            match hit {
                Some(s) => {
                    *s = s.replacen(wrong, right, 1);
                    *self.counts.entry("transcription slips corrected from the scan".into()).or_default() += 1;
                }
                None => self.unused.push(format!("{id}: {wrong:?}")),
            }
        }
        self.out.push(Block { kind, look, pieces, pages: std::mem::take(&mut self.pages), id: id.to_string(), divs: self.divs.clone(), bad_refs: std::mem::take(&mut self.bad_refs) });
    }

    fn refs_of(&mut self, e: &El) -> Vec<String> {
        let mut v = Vec::new();
        for r in e.attr("osisRef").unwrap_or_default().split_whitespace() {
            let r = r.strip_prefix("Bible:").unwrap_or(r);
            let id = e.attr("id").unwrap_or_default();
            let r = match LINKS.iter().find(|(i, given, _)| *i == id && *given == r) {
                Some((_, _, right)) => {
                    self.fixed.push(id.to_string());
                    *right
                }
                None => r,
            };
            match sheaf_import_commentary::check_passage(r) {
                Ok(()) => v.push(r.to_string()),
                Err(_) => self.bad_refs.push((format!("{} ({:?})", self.at(e), e.plain().trim()), r.to_string())),
            }
        }
        v
    }

    /// Text without the transcription's soft hyphens (U+00AD, hints for
    /// breaking a line, never printed in the middle of one).
    fn unhyphen(&mut self, t: &str) -> String {
        let n = t.matches('\u{ad}').count();
        if n > 0 {
            *self.counts.entry("soft hyphens taken out of words".into()).or_default() += n;
        }
        t.replace('\u{ad}', "")
    }

    /// The text inside a paragraph or cell.
    fn inline(&mut self, e: &El, look: Look, refs: &[String], out: &mut Vec<Piece>) -> Result<()> {
        for k in &e.kids {
            match k {
                Node::Text(t) => out.push(Piece::Text { s: self.unhyphen(t), look, refs: refs.to_vec() }),
                Node::El(c) => {
                    let at = self.at(c);
                    check_attrs(c, &at)?;
                    if let Some(i) = c.attr("id") {
                        self.inner.push(i.to_string());
                    }
                    match c.name.as_str() {
                        "i" | "cite" => self.inline(c, Look { i: true, ..look_of(c, look, &at)? }, refs, out)?,
                        "b" => self.inline(c, Look { b: true, ..look_of(c, look, &at)? }, refs, out)?,
                        "sup" => self.inline(c, Look { sup: true, ..look_of(c, look, &at)? }, refs, out)?,
                        "small" => self.inline(c, Look { smaller: true, ..look_of(c, look, &at)? }, refs, out)?,
                        "big" => self.inline(c, Look { larger: true, ..look_of(c, look, &at)? }, refs, out)?,
                        "span" | "a" | "name" => self.inline(c, look_of(c, look, &at)?, refs, out)?,
                        "scripRef" => {
                            let r = self.refs_of(c);
                            self.inline(c, look, &r, out)?;
                        }
                        "note" => {
                            let n = self.note(c)?;
                            out.push(Piece::Note(n));
                        }
                        "br" => out.push(Piece::Br),
                        "pb" => {
                            if let Some(n) = c.attr("n").map(str::trim).filter(|n| !n.is_empty()) {
                                out.push(Piece::Page(n.to_string()));
                            }
                        }
                        "insertIndex" => *self.counts.entry("indexes made by CCEL (not printed text)".into()).or_default() += 1,
                        // a paragraph in a cell or list item: a line of it
                        "p" | "div" => {
                            if out.iter().any(|p| matches!(p, Piece::Text { s, .. } if !s.trim().is_empty())) {
                                out.push(Piece::Br);
                            }
                            self.inline(c, look_of(c, look, &at)?, refs, out)?;
                        }
                        _ => return bad(format!("{at}: <{}> inside text isn't read yet", c.name)),
                    }
                }
            }
        }
        Ok(())
    }

    fn note(&mut self, e: &El) -> Result<Note> {
        let mut text = String::new();
        let mut refs = Vec::new();
        let mut rest = String::new();
        self.note_text(e, &mut text, &mut refs, &mut rest)?;
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let only_refs = !refs.is_empty() && rest.chars().all(|c| c.is_whitespace() || ",.;:–-".contains(c));
        Ok(Note { text, refs, only_refs })
    }

    fn note_text(&mut self, e: &El, text: &mut String, refs: &mut Vec<String>, rest: &mut String) -> Result<()> {
        for k in &e.kids {
            match k {
                Node::Text(t) => {
                    let t = self.unhyphen(t);
                    text.push_str(&t);
                    rest.push_str(&t);
                }
                Node::El(c) => {
                    let at = self.at(c);
                    check_attrs(c, &at)?;
                    match c.name.as_str() {
                        "scripRef" => {
                            refs.extend(self.refs_of(c));
                            text.push_str(&c.plain());
                        }
                        "i" | "b" | "span" | "sup" | "small" | "big" | "cite" | "a" | "name" | "p" => {
                            if c.name == "p" && !text.trim().is_empty() {
                                text.push(' ');
                            }
                            self.note_text(c, text, refs, rest)?;
                        }
                        "br" => text.push(' '),
                        "pb" => *self.counts.entry("page breaks inside notes".into()).or_default() += 1,
                        _ => return bad(format!("{at}: <{}> inside a note isn't read yet", c.name)),
                    }
                }
            }
        }
        Ok(())
    }

    /// A block-level element and what it holds.
    fn walk(&mut self, e: &El, look: Look) -> Result<()> {
        for k in &e.kids {
            let c = match k {
                Node::Text(t) if t.trim().is_empty() => continue,
                Node::Text(t) => return bad(format!("{}: text {:?} outside any paragraph", self.at(e), t.trim())),
                Node::El(c) => c,
            };
            let at = self.at(c);
            check_attrs(c, &at)?;
            let id = c.attr("id").unwrap_or_default().to_string();
            match c.name.as_str() {
                "div1" | "div2" | "div3" | "div4" => {
                    self.divs.push(id);
                    self.walk(c, look)?;
                    self.divs.pop();
                }
                "div" | "blockquote" | "ul" => self.walk(c, look_of(c, look, &at)?)?,
                "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" => {
                    let l = look_of(c, look, &at)?;
                    let mut pieces = Vec::new();
                    self.inline(c, l, &[], &mut pieces)?;
                    let kind = match c.name.as_bytes() {
                        [b'h', n] => Kind::Heading(n - b'0'),
                        b"li" => Kind::Item,
                        _ => Kind::Para,
                    };
                    self.block(kind, l, pieces, &id);
                }
                "pb" => {
                    if let Some(n) = c.attr("n").map(str::trim).filter(|n| !n.is_empty()) {
                        self.pages.push(n.to_string());
                    }
                }
                "hr" => self.block(Kind::Rule, look, vec![], &id),
                "img" => {
                    *self.counts.entry("pictures (facsimiles)".into()).or_default() += 1;
                    let alt = c.attr("alt").unwrap_or_default().to_string();
                    self.block(Kind::Image, look, vec![Piece::Text { s: alt, look, refs: vec![] }], &id);
                }
                "table" => {
                    self.tables += 1;
                    let t = self.tables;
                    let tl = look_of(c, look, &at)?;
                    let mut rows = Vec::new();
                    for r in c.els() {
                        check_attrs(r, &self.at(r))?;
                        match r.name.as_str() {
                            "tr" => rows.push(r),
                            "col" => {}
                            _ => return bad(format!("{}: <{}> in a table isn't read yet", self.at(r), r.name)),
                        }
                    }
                    for (ri, r) in rows.into_iter().enumerate() {
                        let rl = look_of(r, tl, &self.at(r))?;
                        let cells: Vec<&El> = r.els().collect();
                        if let Some(x) = cells.iter().find(|x| !matches!(x.name.as_str(), "td" | "th")) {
                            return bad(format!("{}: <{}> in a row isn't read yet", self.at(x), x.name));
                        }
                        let n = cells.len();
                        for (ci, cell) in cells.into_iter().enumerate() {
                            let cat = self.at(cell);
                            check_attrs(cell, &cat)?;
                            if cell.els().any(|x| x.name == "table") {
                                return bad(format!("{cat}: a table inside a cell isn't read yet"));
                            }
                            let l = look_of(cell, rl, &cat)?;
                            let mut pieces = Vec::new();
                            // a page break at a cell's start belongs before the cell
                            self.inline(cell, l, &[], &mut pieces)?;
                            let id = cell.attr("id").unwrap_or_default().to_string();
                            let n_of = |a: &str| -> Result<u32> {
                                match cell.attr(a) {
                                    None => Ok(1),
                                    Some(v) => v.trim().parse::<u32>().ok().filter(|n| (1..=100).contains(n)).ok_or_else(|| Error::Invalid(format!("{cat}: {a}={v:?}"))),
                                }
                            };
                            let span = match (n_of("colspan")?, n_of("rowspan")?) {
                                (1, 1) => None,
                                (c, 1) => Some(c.to_string()),
                                (c, r) => Some(format!("{c}x{r}")),
                            };
                            self.block(Kind::Cell { table: t, row: ri, col: ci, cols: n, head: cell.name == "th", span }, l, pieces, &id);
                        }
                    }
                }
                "insertIndex" => *self.counts.entry("indexes made by CCEL (not printed text)".into()).or_default() += 1,
                _ => return bad(format!("{at}: <{}> between paragraphs isn't read yet", c.name)),
            }
        }
        Ok(())
    }
}

/// A volume, read.
pub struct Volume {
    pub file: String,
    pub root: El,
}

impl Volume {
    pub fn read(path: &std::path::Path) -> Result<Volume> {
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let text = std::fs::read_to_string(path)?;
        let root = parse(&text, &file)?;
        Ok(Volume { file, root })
    }

    /// The rights statement in the file's head.
    pub fn rights(&self) -> Option<String> {
        fn find<'a>(e: &'a El, n: &str) -> Option<&'a El> {
            if e.name == n {
                return Some(e);
            }
            e.els().find_map(|c| find(c, n))
        }
        find(&self.root, "DC.Rights").map(|e| e.plain().trim().to_string())
    }

    /// The `div` with this id as a stream of blocks, with what it met
    /// that it doesn't keep.
    pub fn blocks(&self, id: &str) -> Result<(Vec<Block>, Counts)> {
        let div = self.root.by_id(id).ok_or_else(|| Error::Invalid(format!("{}: no part with the id {id:?}", self.file)))?;
        let mut f = Flat { file: &self.file, out: vec![], pages: vec![], tables: 0, divs: vec![id.to_string()], counts: Counts::new(), bad_refs: vec![], fixed: vec![], unused: vec![], inner: vec![] };
        f.walk(div, Look::default())?;
        if let Some(u) = f.unused.first() {
            return bad(format!("{}: the correction {u} doesn't match the text", self.file));
        }
        if !f.fixed.is_empty() {
            *f.counts.entry("links corrected from their printed text".into()).or_default() += f.fixed.len();
        }
        if !f.pages.is_empty() {
            // pages that begin after the part's text: nothing of it is on them
            *f.counts.entry("page breaks after the text".into()).or_default() += f.pages.len();
        }
        Ok((f.out, f.counts))
    }
}

// ----------------------------------------------------------------------
// From blocks to a book

/// Keep the blocks of one column (`col` of `cols` cells in a row), cells
/// spanning the whole row, and everything outside tables. Page breaks in
/// cells left out go to the next block kept.
pub fn column(blocks: Vec<Block>, col: usize, cols: usize, report: &mut Counts) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut carry: Vec<String> = Vec::new();
    for mut b in blocks {
        let empty = b.text().is_empty() && b.notes().next().is_none();
        let keep = match &b.kind {
            Kind::Cell { col: c, cols: n, span, .. } => !empty && ((*c == col && *n == cols) || (*n == 1 && span.is_some())),
            _ => true,
        };
        if keep {
            if !carry.is_empty() {
                let mut p = std::mem::take(&mut carry);
                p.append(&mut b.pages);
                b.pages = p;
            }
            out.push(b);
        } else {
            carry.append(&mut b.pages);
            carry.extend(b.pieces.iter().filter_map(|p| match p {
                Piece::Page(l) => Some(l.clone()),
                _ => None,
            }));
            if !empty {
                *report.entry("cells of the other columns (the original text, in the volume)".into()).or_default() += 1;
            }
        }
    }
    if !carry.is_empty() {
        *report.entry("page breaks after the text".into()).or_default() += carry.len();
    }
    out
}

/// Write a block's text: styles, languages, references, notes, line
/// breaks and pages. A note whose printed references a reader of prose
/// would read differently is written out as references when it is only
/// references (a proof, SPEC.md §14.1); otherwise it is kept as printed
/// and counted.
pub fn emit(b: &mut RunBuilder, blk: &Block, block: Option<&'static str>, report: &mut Counts) -> Result<()> {
    if let Some((at, r)) = blk.bad_refs.first() {
        return bad(format!("{at}: the link {r:?} isn't a passage the KJV has (add it to LINKS if the text says what it should be)"));
    }
    for p in &blk.pages {
        b.page(p);
    }
    for p in &blk.pieces {
        match p {
            Piece::Text { s, look, refs } => {
                if let Some(l) = look.lang {
                    b.begin_span("lang", l);
                }
                b.text(s, &look.styles(), refs, block);
                if look.lang.is_some() {
                    b.end_span("lang");
                }
                if look.spaced && !s.trim().is_empty() {
                    *report.entry("letter-spaced words (emphasis), kept as plain text".into()).or_default() += 1;
                }
                if look.red && !s.trim().is_empty() {
                    *report.entry("words printed in red, kept as plain text".into()).or_default() += 1;
                }
            }
            Piece::Note(n) => {
                let found: Vec<String> = sheaf_refs::prose::find(&n.text).into_iter().map(|f| f.osis).collect();
                let text = if found == n.refs {
                    n.text.clone()
                } else if n.only_refs {
                    *report.entry("proof notes written out as references (their printed form reads otherwise)".into()).or_default() += 1;
                    crate::proof_note(&n.refs)?
                } else {
                    *report.entry(format!("a note whose references read otherwise, kept as printed: {:?} links {:?}, reads as {found:?}", n.text, n.refs)).or_default() += 1;
                    n.text.clone()
                };
                b.footnote(&text);
                *report.entry("notes".into()).or_default() += 1;
            }
            Piece::Br => b.brk("line"),
            Piece::Page(l) => b.page(l),
        }
    }
    Ok(())
}

/// A Roman numeral, all one case, with or without a full stop.
pub fn roman(s: &str) -> Option<u32> {
    let s = s.trim().trim_end_matches('.');
    if s.is_empty() || !(s.chars().all(|c| "IVXLC".contains(c)) || s.chars().all(|c| "ivxlc".contains(c))) {
        return None;
    }
    let v = |c: char| match c.to_ascii_uppercase() {
        'I' => 1,
        'V' => 5,
        'X' => 10,
        'L' => 50,
        _ => 100,
    };
    let cs: Vec<u32> = s.chars().map(v).collect();
    let mut n = 0;
    for (i, c) in cs.iter().enumerate() {
        if cs.get(i + 1).is_some_and(|d| d > c) {
            n -= *c as i64;
        } else {
            n += *c as i64;
        }
    }
    u32::try_from(n).ok().filter(|n| *n > 0)
}

/// Words that keep their capital in a title written in capitals.
const PROPER: &[&str] = &[
    "God", "God's", "Christ", "Christ's", "Jesus", "Holy", "Ghost", "Spirit", "Scripture", "Scriptures", "Trinity", "Son", "Father", "Word", "Church", "Lord", "Lord's", "Supper", "Adam", "Apostles", "Virgin", "Mary", "Mediator", "Testament", "Testaments", "Old", "New", "Sacraments", "Baptism", "Gospel", "Law", "Moses", "Creeds", "Councils", "Christian", "Christians", "Rome", "Bishop", "Pope", "Purgatory", "Mass",
];

/// A title printed in capitals, in sentence case: `THERE IS ONE ONLY
/// GOD.` → `There is one only God`. Titles in mixed case are kept.
pub fn sentence(t: &str) -> String {
    let t = t.trim().trim_end_matches('.').trim();
    if t.chars().any(char::is_lowercase) {
        return t.to_string();
    }
    let mut out = Vec::new();
    for (i, w) in t.split_whitespace().enumerate() {
        let lower = w.to_lowercase();
        let core: String = lower.chars().filter(|c| c.is_alphabetic() || *c == '\'').collect();
        let keep = PROPER.iter().find(|p| p.to_lowercase() == core);
        let word = if keep.is_some() || i == 0 {
            let mut cs = lower.chars();
            match cs.next() {
                Some(f) => f.to_uppercase().chain(cs).collect(),
                None => lower,
            }
        } else {
            lower
        };
        out.push(word);
    }
    out.join(" ")
}

/// How a headed document prints its articles.
pub struct Headed {
    /// The column with the English, and how many there are.
    pub col: usize,
    pub cols: usize,
    /// The number of articles; a different count fails the import.
    pub articles: u32,
    /// The printed heading of an article: `Art. I.` or `I.`.
    pub number: fn(&str) -> Option<u32>,
    /// A cell without its first-line indent that doesn't follow a page
    /// break is a line of the paragraph before (a list of books), not a
    /// mistake.
    pub lines: bool,
    /// Articles printed with their title only (omitted in this edition).
    pub omitted: &'static [u32],
    /// Every article's title follows its number, centred or not.
    pub titled: bool,
}

/// `Art. I.` → 1.
pub fn art_number(t: &str) -> Option<u32> {
    let t = t.trim();
    let rest = t.strip_prefix("Art.").or_else(|| t.strip_prefix("Article"))?;
    roman(rest)
}

/// `I.` → 1.
pub fn bare_number(t: &str) -> Option<u32> {
    roman(t)
}

/// A document whose articles are each a centred number, a centred title,
/// then paragraphs (the Belgic Confession, the Thirty-Nine Articles).
/// What comes before the first article is Schaff's introduction and the
/// document's own title lines; what follows the last, outside its text,
/// is kept after it.
pub fn headed(blocks: Vec<Block>, how: &Headed, report: &mut Counts) -> Result<Vec<Section>> {
    let en = column(blocks, how.col, how.cols, report);
    let is_number = |b: &Block| (b.look.center || matches!(b.kind, Kind::Cell { head: true, .. })) && (how.number)(&b.text()).is_some();
    let mut sections = Vec::new();
    let mut b = RunBuilder::default();
    let mut i = 0;
    // the introduction
    while i < en.len() && !is_number(&en[i]) {
        let blk = &en[i];
        b.brk("par");
        let as_heading = matches!(blk.kind, Kind::Heading(_)) || matches!(blk.kind, Kind::Cell { .. }) && blk.look.center;
        emit(&mut b, blk, if as_heading { Some("heading") } else { None }, report)?;
        i += 1;
    }
    sections.push(Section { title: "Introduction".into(), depth: 0, runs: b.take(), ..Default::default() });
    let mut n = 0;
    while i < en.len() && n < how.articles {
        let head = &en[i];
        let num = (how.number)(&head.text()).filter(|_| is_number(head)).ok_or_else(|| Error::Invalid(format!("{}: expected an article's number, found {:?}", head.id, head.text())))?;
        if num != n + 1 {
            return bad(format!("{}: article {num} follows article {n}", head.id));
        }
        n = num;
        let a = n.to_string();
        let mut b = RunBuilder::default();
        b.begin_span("article", &a);
        b.brk("par");
        emit(&mut b, head, Some("heading"), report)?;
        i += 1;
        let title = match en.get(i) {
            Some(t) if (t.look.center || how.titled) && !is_number(t) && !matches!(t.kind, Kind::Cell { cols: 1, .. }) => {
                b.brk("line");
                emit(&mut b, t, Some("heading"), report)?;
                i += 1;
                Some(t.text())
            }
            _ => None,
        };
        if how.titled && title.is_none() {
            return bad(format!("{}: article {n} has no title", head.id));
        }
        let mut paras = 0;
        while let Some(p) = en.get(i) {
            let spans_row = matches!(p.kind, Kind::Cell { cols: 1, span: Some(_), .. });
            if is_number(p) || matches!(p.kind, Kind::Heading(_)) || spans_row || p.look.center && n == how.articles {
                break;
            }
            // a heading inside the article (a list's title)
            if p.look.center {
                b.brk("par");
                emit(&mut b, p, Some("heading"), report)?;
                *report.entry("headings inside articles".into()).or_default() += 1;
                i += 1;
                continue;
            }
            let after_page = !p.pages.is_empty() || p.pieces.first().is_some_and(|x| matches!(x, Piece::Page(_)));
            if p.look.indent || paras == 0 {
                b.brk("par");
                paras += 1;
            } else if after_page {
                // the page break falls between words: keep the space
                if en[i - 1].text().ends_with('-') {
                    return bad(format!("{}: a word broken across the page ({:?}) isn't read yet", p.id, en[i - 1].text()));
                }
                b.text(" ", &[], &[], None);
                *report.entry("paragraphs continued across a page".into()).or_default() += 1;
            } else if how.lines {
                b.brk("line");
            } else {
                return bad(format!("{}: a paragraph without its first-line indent, not after a page break: {:?}", p.id, p.text()));
            }
            emit(&mut b, p, None, report)?;
            i += 1;
        }
        match (paras, how.omitted.contains(&n)) {
            (0, true) => *report.entry("articles printed with their title only (omitted in this edition)".into()).or_default() += 1,
            (0, false) => return bad(format!("{}: article {n} has no text", head.id)),
            (_, true) => return bad(format!("{}: article {n} is listed as omitted but has text", head.id)),
            (_, false) => {}
        }
        b.end_span("article");
        let title = match title {
            Some(t) => format!("{n}. {}", sentence(&t)),
            None => format!("Article {n}"),
        };
        sections.push(Section { title, depth: 0, runs: b.take(), article: None, ..Default::default() });
        *report.entry("articles".into()).or_default() += 1;
    }
    if n != how.articles {
        return bad(format!("{n} articles, not {}", how.articles));
    }
    // after the last article: the document's own close, under its own
    // heading when it has one, or else with the last article
    while i < en.len() {
        let mut b = RunBuilder::default();
        let spans_row = matches!(en[i].kind, Kind::Cell { cols: 1, span: Some(_), .. });
        let title = (en[i].look.center && !spans_row).then(|| en[i].text()).filter(|t| !t.is_empty());
        let start = i;
        while let Some(p) = en.get(i) {
            if i > start && p.look.center && title.is_some() && is_number(p) {
                break;
            }
            b.brk("par");
            emit(&mut b, p, (i == start && title.is_some()).then_some("heading"), report)?;
            *report.entry("paragraphs after the last article".into()).or_default() += 1;
            i += 1;
        }
        let runs = b.take();
        match title {
            Some(t) => sections.push(Section { title: sentence(&t), depth: 0, runs, ..Default::default() }),
            None => sections.last_mut().expect("the articles are there").runs.extend(runs),
        }
    }
    Ok(sections)
}

/// One document of several in a resource, taken from a run of the
/// volume's blocks: the English column of its tables and the paragraphs
/// between them.
pub struct Part {
    /// The section's title.
    pub title: &'static str,
    pub div: &'static str,
    /// The first and last blocks, by id.
    pub from: &'static str,
    pub to: &'static str,
    pub col: usize,
    pub cols: usize,
    /// Blocks that are headings though not printed centred.
    pub heads: &'static [&'static str],
    /// Cells that go on with the sentence of the cell before, across a
    /// page.
    pub joins: &'static [&'static str],
    /// The part's numbered paragraphs (`1. Whosoever …`) are cited with
    /// this label before the number (`Ath 1`), and there are this many.
    pub numbered: Option<(&'static str, u32)>,
}

/// A paragraph's printed number: `12. And yet …` → 12.
fn par_number(t: &str) -> Option<u32> {
    let (n, rest) = t.split_once(". ")?;
    (!rest.is_empty() && n.len() <= 3 && n.chars().all(|c| c.is_ascii_digit())).then(|| n.parse().ok()).flatten()
}

/// The parts of a picked document, each a section.
pub fn picked(vol: &Volume, parts: &[Part], report: &mut Counts) -> Result<Vec<Section>> {
    let mut sections = Vec::new();
    for part in parts {
        let (blocks, counts) = vol.blocks(part.div)?;
        for (k, v) in counts {
            *report.entry(k).or_default() += v;
        }
        let at = |id: &str| blocks.iter().position(|b| b.id == id).ok_or_else(|| Error::Invalid(format!("{}: no block {id:?} in {}", part.title, part.div)));
        let (from, to) = (at(part.from)?, at(part.to)?);
        if to < from {
            return bad(format!("{}: {} comes before {}", part.title, part.to, part.from));
        }
        for id in part.heads.iter().chain(part.joins) {
            if !blocks[from..=to].iter().any(|b| b.id == *id) {
                return bad(format!("{}: {id} isn't one of its blocks", part.title));
            }
        }
        // the page the part begins on
        let page = blocks[..from].iter().flat_map(|b| b.pages.iter().cloned().chain(b.pieces.iter().filter_map(|p| if let Piece::Page(l) = p { Some(l.clone()) } else { None }))).last();
        let mut en: Vec<Block> = column(blocks[from..=to].to_vec(), part.col, part.cols, report).into_iter().filter(|b| !b.text().is_empty() || b.notes().next().is_some()).collect();
        if let (Some(p), Some(first)) = (page, en.first_mut())
            && first.pages.is_empty()
            && !first.pieces.iter().any(|x| matches!(x, Piece::Page(_)))
        {
            first.pages.insert(0, p);
        }
        let mut b = RunBuilder::default();
        let mut n = 0;
        for (i, blk) in en.iter().enumerate() {
            let text = blk.text();
            let after_page = !blk.pages.is_empty() || blk.pieces.first().is_some_and(|x| matches!(x, Piece::Page(_)));
            if part.joins.contains(&blk.id.as_str()) {
                if !after_page || i == 0 {
                    return bad(format!("{}: {} is listed as going on across a page, but doesn't follow one", part.title, blk.id));
                }
                b.text(" ", &[], &[], None);
                emit(&mut b, blk, None, report)?;
                *report.entry("paragraphs continued across a page".into()).or_default() += 1;
                continue;
            }
            if after_page && i > 0 && !en[i - 1].text().trim_end().ends_with(['.', ';', ':', '?', '!', ']', ')']) {
                return bad(format!("{}: {} follows a page break and the sentence before it isn't finished: {:?} (list it in `joins` if it goes on)", part.title, blk.id, en[i - 1].text()));
            }
            let rule = text.chars().all(|c| c == '—' || c == '-');
            let heading = !rule && (matches!(blk.kind, Kind::Heading(_)) || blk.look.center && !blk.look.smaller || part.heads.contains(&blk.id.as_str()));
            if let Some((label, _)) = part.numbered {
                if let Some(num) = par_number(&text).filter(|_| !heading) {
                    if num != n + 1 {
                        return bad(format!("{}: {} is numbered {num} after {n}", part.title, blk.id));
                    }
                    if n > 0 {
                        b.end_span("article");
                    }
                    n = num;
                    b.begin_span("article", &format!("{label} {n}"));
                    *report.entry("articles".into()).or_default() += 1;
                } else if n > 0 && !rule {
                    return bad(format!("{}: {} isn't numbered, among numbered paragraphs: {text:?}", part.title, blk.id));
                }
            }
            b.brk("par");
            emit(&mut b, blk, heading.then_some("heading"), report)?;
        }
        if let Some((label, count)) = part.numbered {
            if n != count {
                return bad(format!("{}: {n} paragraphs numbered, not {count} ({label})", part.title));
            }
            b.end_span("article");
        }
        sections.push(Section { title: part.title.into(), depth: 0, runs: b.take(), ..Default::default() });
    }
    Ok(sections)
}

/// A document in heads (the Canons of Dort): each head a centred
/// heading and its centred title, then paragraphs `Art. I. …`, the
/// paragraphs that don't begin so going with the article before; then
/// the document's close under its centred title. What comes before the
/// first head is Schaff's introduction.
pub struct Divided {
    /// The block the document begins with (its part of the `div`).
    pub from: &'static str,
    /// Each head's number as it is cited (`1`, `3/4`) and its articles.
    pub heads: &'static [(&'static str, u32)],
    /// The title of the close.
    pub close: &'static str,
}

/// `Art. VII. Election …` → 7.
fn art_prefix(t: &str) -> Option<u32> {
    let rest = t.strip_prefix("Art.")?.trim_start();
    let (n, _) = rest.split_once('.')?;
    roman(n)
}

pub fn divided(blocks: Vec<Block>, how: &Divided, report: &mut Counts) -> Result<Vec<Section>> {
    let from = blocks.iter().position(|b| b.id == how.from).ok_or_else(|| Error::Invalid(format!("no block {:?}", how.from)))?;
    for b in &blocks[..from] {
        if matches!(b.kind, Kind::Cell { .. }) || b.text().is_empty() {
            continue;
        }
        *report.entry("paragraphs before the English (the original text, in the volume)".into()).or_default() += 1;
    }
    let en: Vec<Block> = blocks.into_iter().skip(from).filter(|b| !b.text().is_empty() || b.notes().next().is_some()).collect();
    if let Some(c) = en.iter().find(|b| matches!(b.kind, Kind::Cell { .. })) {
        return bad(format!("{}: a table in a document read as paragraphs", c.id));
    }
    let is_head = |b: &Block| b.look.center && b.look.smaller;
    let mut sections = Vec::new();
    let mut i = 0;
    let mut b = RunBuilder::default();
    while i < en.len() && !is_head(&en[i]) {
        b.brk("par");
        let heading = matches!(en[i].kind, Kind::Heading(_)) || en[i].look.center;
        emit(&mut b, &en[i], heading.then_some("heading"), report)?;
        i += 1;
    }
    sections.push(Section { title: "Introduction".into(), depth: 0, runs: b.take(), ..Default::default() });
    for (label, count) in how.heads {
        let head = en.get(i).filter(|h| is_head(h)).ok_or_else(|| Error::Invalid(format!("head {label}: expected its heading, found {:?}", en.get(i).map(|b| b.text()))))?;
        let title = en.get(i + 1).filter(|t| t.look.center && !is_head(t)).ok_or_else(|| Error::Invalid(format!("{}: head {label} has no title", head.id)))?;
        let mut b = RunBuilder::default();
        b.begin_span("article", label);
        for h in [head, title] {
            b.brk("par");
            emit(&mut b, h, Some("heading"), report)?;
        }
        i += 2;
        let mut n = 0;
        while let Some(p) = en.get(i) {
            if p.look.center {
                break;
            }
            let text = p.text();
            match art_prefix(&text) {
                Some(num) if num == n + 1 => {
                    if n > 0 {
                        b.end_span("article");
                    }
                    n = num;
                    b.begin_span("article", &format!("{label}.{n}"));
                    *report.entry("articles".into()).or_default() += 1;
                }
                Some(num) => return bad(format!("{}: article {num} follows article {n} in head {label}", p.id)),
                None if n == 0 => return bad(format!("{}: head {label} begins without an article: {text:?}", p.id)),
                None => *report.entry("articles of more than one paragraph".into()).or_default() += 1,
            }
            b.brk("par");
            emit(&mut b, p, None, report)?;
            i += 1;
        }
        if n != *count {
            return bad(format!("head {label}: {n} articles, not {count}"));
        }
        b.end_span("article");
        b.end_span("article");
        let name = |t: &Block| sentence(&t.text());
        sections.push(Section { title: format!("{}: {}", name(head), title.text().trim_end_matches('.')), depth: 0, runs: b.take(), ..Default::default() });
    }
    match en.get(i) {
        Some(c) if c.look.center && c.text() == how.close => {}
        other => return bad(format!("expected {:?} after the last head, found {:?}", how.close, other.map(|b| b.text()))),
    }
    let mut b = RunBuilder::default();
    for (k, p) in en[i..].iter().enumerate() {
        if k > 0 && p.look.center {
            return bad(format!("{}: a heading after {:?}: {:?}", p.id, how.close, p.text()));
        }
        b.brk("par");
        emit(&mut b, p, (k == 0).then_some("heading"), report)?;
    }
    sections.push(Section { title: how.close.trim_end_matches('.').into(), depth: 0, runs: b.take(), ..Default::default() });
    Ok(sections)
}

// ----------------------------------------------------------------------
// The documents

/// How a document is laid out in the volume.
pub enum Layout {
    Headed(Headed),
    Picked(&'static [Part]),
    Divided(Divided),
}

/// A document of the volumes, and what is known of it beyond the volume's
/// own words.
pub struct DocDef {
    /// The name given on the command line.
    pub key: &'static str,
    /// The volume (2 or 3) and the `div` the document is.
    pub volume: u8,
    pub div: &'static str,
    pub title: &'static str,
    pub layout: Layout,
    pub author: &'static str,
    /// Who made the English, as Schaff says.
    pub translator: Option<&'static str>,
    pub year: &'static str,
    pub description: &'static str,
}

pub const DOCS: &[DocDef] = &[
    DocDef {
        key: "belgic",
        volume: 3,
        div: "iv.viii",
        title: "The Belgic Confession",
        layout: Layout::Headed(Headed { col: 1, cols: 2, articles: 37, number: art_number, lines: false, omitted: &[], titled: false }),
        author: "Guy de Brès",
        translator: Some("the Reformed (Dutch) Church in America (from the Latin)"),
        year: "1561",
        description: "The confession of the Reformed churches of the Netherlands, written in French by Guy de Brès in 1561 and revised by the Synod of Dort in 1619, in the English authorized by the Reformed (Dutch) Church in America. Schaff prints it beside the French text, which carries the Scripture proofs.",
    },
    DocDef {
        key: "thirty-nine-articles",
        volume: 3,
        div: "iv.xi",
        title: "The Thirty-Nine Articles of Religion (1571)",
        layout: Layout::Headed(Headed { col: 1, cols: 3, articles: 39, number: bare_number, lines: true, omitted: &[], titled: true }),
        author: "the Church of England",
        translator: None,
        year: "1571",
        description: "The Articles of Religion of the Church of England in the English edition of 1571, in its own spelling. Schaff prints it beside the Latin of 1563 and the American revision of 1801.",
    },
    DocDef {
        key: "articles-of-religion-1801",
        volume: 3,
        div: "iv.xi",
        title: "The Articles of Religion (Protestant Episcopal Church, 1801)",
        layout: Layout::Headed(Headed { col: 2, cols: 3, articles: 39, number: bare_number, lines: true, omitted: &[21], titled: true }),
        author: "the Protestant Episcopal Church in the United States of America",
        translator: None,
        year: "1801",
        description: "The Thirty-Nine Articles as revised by the Protestant Episcopal Church in the United States of America in 1801. Schaff prints it beside the Latin of 1563 and the English of 1571.",
    },
    DocDef {
        key: "ecumenical-creeds",
        volume: 2,
        div: "iv.i",
        title: "The Ecumenical Creeds",
        layout: Layout::Picked(&[
            Part { title: "The Apostles' Creed", div: "iv.i.i", from: "iv.i.i.i-p11.3", to: "iv.i.i.i-p16", col: 1, cols: 2, heads: &[], joins: &[], numbered: None },
            Part { title: "The Nicene Creed", div: "iv.i.ii", from: "iv.i.ii.ii-p4.2", to: "iv.i.ii.ii-p12", col: 1, cols: 2, heads: &["iv.i.ii.ii-p4.2"], joins: &["iv.i.ii.ii-p10.6"], numbered: None },
            Part { title: "The Creed of Chalcedon", div: "iv.i.iii", from: "iv.i.iii-p1", to: "iv.i.iii-p21.8", col: 1, cols: 2, heads: &[], joins: &["iv.i.iii-p21.8"], numbered: None },
            Part { title: "The Athanasian Creed", div: "iv.i.iv", from: "iv.i.iv-p1", to: "iv.i.iv-p88.2", col: 1, cols: 2, heads: &[], joins: &[], numbered: Some(("Ath", 44)) },
        ]),
        author: "the early Church",
        translator: None,
        year: "451",
        description: "The creeds received by the Church East and West, in the English Schaff gives: the Apostles' Creed in its received form; the Nicene Creed in the received text of the Protestant churches, with the Western additions in brackets; the Creed of Chalcedon (451); and the Athanasian Creed in the old translation of 1548, revised, with its verses numbered (cited as Ath 1 to Ath 44). Schaff prints them beside their Latin and Greek, with the older forms of the creeds and his notes.",
    },
    DocDef {
        key: "canons-of-dort",
        volume: 3,
        div: "iv.xvi",
        title: "The Canons of the Synod of Dort",
        layout: Layout::Divided(Divided { from: "iv.xvi-p355.1", heads: &[("1", 18), ("2", 9), ("3/4", 17), ("5", 15)], close: "Conclusion." }),
        author: "the Synod of Dort",
        translator: Some("the Reformed (Dutch) Church in America (from the Latin)"),
        year: "1619",
        description: "The judgment of the Synod of Dort (1618–1619) on the five points of doctrine in dispute with the Remonstrants, in the English of the Constitution of the Reformed (Dutch) Church in America: the heads of doctrine and their articles (cited by head and article: 1.7, 3/4.1) and the Conclusion. This English, as Schaff gives it, leaves out the Rejection of Errors, which his volume has in the Latin.",
    },
];

/// What the volumes' heads say, by volume, exactly (CCEL gives vol. II
/// the subtitle of vol. I).
const VOLUMES: &[(u8, &str, &str)] = &[
    (2, "Creeds of Christendom, with a History and Critical notes. Volume II. The History of Creeds.", "creeds2"),
    (3, "Creeds of Christendom, Volume III. The Creeds of the Evangelical Protestant Churches.", "creeds3"),
];

/// Read one document from its volume.
pub fn read(vol: &Volume, key: &str, naming: &crate::Naming) -> Result<crate::Doc> {
    let d = DOCS.iter().find(|d| d.key == key).ok_or_else(|| Error::Invalid(format!("{key:?} isn't a document read yet; known: {}", DOCS.iter().map(|d| d.key).collect::<Vec<_>>().join(", "))))?;
    let (_, want, slug) = VOLUMES.iter().find(|v| v.0 == d.volume).expect("every document's volume is listed");
    let title = {
        fn find<'a>(e: &'a El, n: &str) -> Option<&'a El> {
            if e.name == n {
                return Some(e);
            }
            e.els().find_map(|c| find(c, n))
        }
        find(&vol.root, "DC.Title").map(|e| e.plain().trim().to_string()).unwrap_or_default()
    };
    if title != *want {
        return bad(format!("{}: is {title:?}, not {want:?}", vol.file));
    }
    if vol.rights().as_deref() != Some("Public Domain") {
        return bad(format!("{}: its rights statement is {:?}, not \"Public Domain\"", vol.file, vol.rights()));
    }
    let (sections, report) = match &d.layout {
        Layout::Headed(h) => {
            let (blocks, mut report) = vol.blocks(d.div)?;
            (headed(blocks, h, &mut report)?, report)
        }
        Layout::Divided(h) => {
            let (blocks, mut report) = vol.blocks(d.div)?;
            (divided(blocks, h, &mut report)?, report)
        }
        Layout::Picked(parts) => {
            let mut report = Counts::new();
            (picked(vol, parts, &mut report)?, report)
        }
    };
    let roman_vol = if d.volume == 2 { "II" } else { "III" };
    let mut meta: Vec<(String, String)> = vec![
        ("resource.id".into(), naming.id.clone()),
        ("resource.version".into(), naming.revision.clone()),
        ("resource.title".into(), naming.title.clone().unwrap_or_else(|| d.title.to_string())),
        ("resource.abbreviation".into(), naming.abbrev.clone()),
        ("resource.language".into(), "en".into()),
        ("license.spdx".into(), "LicenseRef-public-domain".into()),
        ("license.permitted_uses".into(), crate::ALL_USES.into()),
        (
            "license.notes".into(),
            format!("From Philip Schaff, The Creeds of Christendom, vol. {roman_vol} (New York: Harper & Brothers, 1877; fourth edition, revised and enlarged by David S. Schaff, 1905 and 1919): public domain. Transcribed by the Christian Classics Ethereal Library, whose file says \"Public Domain\". The text in other languages that Schaff prints with it, and his tables and notes on it, are left to the volume."),
        ),
        ("provenance.source".into(), format!("https://ccel.org/ccel/schaff/{slug}")),
        ("provenance.text_source".into(), format!("https://ccel.org/ccel/s/schaff/{slug}.xml")),
        ("provenance.revision".into(), naming.revision.clone()),
        ("provenance.converter".into(), concat!("sheaf-import-confessions ", env!("CARGO_PKG_VERSION")).into()),
        ("book.author".into(), d.author.into()),
        ("book.editor".into(), "Philip Schaff".into()),
        ("book.published".into(), d.year.into()),
        ("book.description".into(), d.description.into()),
    ];
    if let Some(t) = d.translator {
        meta.push(("book.translator".into(), t.into()));
    }
    Ok(crate::Doc { sections, layers: vec![], meta, report: report.into_iter().collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0"?><!DOCTYPE ThML PUBLIC "x" "y"><ThML><ThML.body>
<div2 title="Doc" id="d"><h3 id="h">CONFESSIO.</h3>
<p id="p1">[An introduction &amp; notes.]</p>
<table border="0" cellpadding="5" style="width:90%" id="t"><tr id="r1">
<td style="width:50%; vertical-align:top; text-align:center" id="c1"><span lang="fr" id="s">A<span class="sc" id="s2">rt.</span> I</span></td>
<td style="width:50%; vertical-align:top; text-align:center" id="c2">A<span class="sc" id="s3">rt.</span> I.</td></tr>
<tr id="r2"><td style="width:50%; vertical-align:top; text-indent:1em" id="c3"><span lang="fr" id="s4">Nous croyons<note n="1" id="n1"><scripRef passage="Eph. iv. 5" id="x" parsed="|Eph|4|5|0|0" osisRef="Bible:Eph.4.5">Eph. iv. 5</scripRef>.</note></span></td>
<td style="width:50%; vertical-align:top; text-indent:1em" id="c4">We <i id="i">all</i> believe<note n="2" id="n2">Or, <i id="i2">confess</i>.</note></td></tr></table>
<pb n="384" href="x" id="pb"/>
<table border="0" cellpadding="5" style="width:90%" id="t2"><tr id="r3"><td style="width:50%" id="c5">et</td><td style="width:50%" id="c6">and more.</td></tr></table>
</div2></ThML.body></ThML>"#;

    #[test]
    fn markup_becomes_blocks_with_their_looks() {
        let v = Volume { file: "t.xml".into(), root: parse(SAMPLE, "t.xml").unwrap() };
        let (b, _) = v.blocks("d").unwrap();
        assert!(b.iter().all(|b| b.bad_refs.is_empty()));
        assert_eq!(b[0].kind, Kind::Heading(3));
        assert_eq!(b[1].text(), "[An introduction & notes.]");
        assert_eq!(b[3].text(), "Art. I.");
        assert!(b[3].look.center && b[3].kind == Kind::Cell { table: 1, row: 0, col: 1, cols: 2, head: false, span: None });
        assert!(b[2].pieces.iter().any(|p| matches!(p, Piece::Text { look, .. } if look.lang == Some("fra"))));
        let fr = b[4].notes().next().unwrap();
        assert!(fr.only_refs && fr.refs == ["Eph.4.5"]);
        let en = b[5].notes().next().unwrap();
        assert!(!en.only_refs && en.text == "Or, confess.");
        assert!(b[5].look.indent);
        assert!(b[5].pieces.iter().any(|p| matches!(p, Piece::Text { s, look, .. } if s == "all" && look.i)));
        // the page break goes before the next table's cells; the cell after it isn't indented
        assert_eq!(b[6].pages, ["384"]);
        assert!(!b[7].look.indent && b[7].text() == "and more.");
    }

    const CREEDS: &str = r#"<?xml version="1.0"?><ThML><ThML.body><div2 title="Creeds" id="c">
<h3 id="h">SYMBOLUM.</h3>
<table id="t"><tr id="r0"><td style="width:50%" id="c0">Credo.</td><td style="width:50%; text-align:center" id="c1">The Creed.</td></tr>
<tr id="r1"><td style="width:50%" id="c2">1. Quicunque</td><td style="width:50%" id="c3">1. Whosoever will be</td></tr></table>
<pb n="9" href="x" id="pb"/>
<table id="t2"><tr id="r2"><td style="width:50%" id="c4">vult</td><td style="width:50%" id="c5">saved.</td></tr>
<tr id="r3"><td style="width:50%" id="c6">2. Quae</td><td style="width:50%" id="c7">2. Which Faith&#173;fully kept.</td></tr></table>
<p style="text-align:center; font-size:smaller" id="n">[A note.]</p>
<p id="after">Notes.</p>
</div2></ThML.body></ThML>"#;

    fn creeds(to: &'static str, joins: &'static [&'static str], count: u32) -> Result<(Vec<Section>, Counts)> {
        let v = Volume { file: "t.xml".into(), root: parse(CREEDS, "t.xml").unwrap() };
        let parts: &'static [Part] = Box::leak(Box::new([Part { title: "The Creed", div: "c", from: "c1", to, col: 1, cols: 2, heads: &[], joins, numbered: Some(("Ath", count)) }]));
        let mut report = Counts::new();
        picked(&v, parts, &mut report).map(|s| (s, report))
    }

    #[test]
    fn picked_parts_keep_their_english_and_numbers() {
        let (s, report) = creeds("c7", &["c5"], 2).unwrap();
        assert_eq!(s.len(), 1);
        let runs = &s[0].runs;
        let text: String = runs.iter().map(|r| format!("{}{}{}", if r.break_before.is_some() { " " } else { "" }, r.text, if r.space { " " } else { "" })).collect();
        assert_eq!(text.split_whitespace().collect::<Vec<_>>().join(" "), "The Creed. 1. Whosoever will be saved. 2. Which Faithfully kept.");
        assert_eq!(runs[0].block, Some("heading"));
        assert!(runs.iter().any(|r| r.spans.contains(&("article", "Ath 2".into())) && r.text.contains("Which")));
        assert!(runs.iter().any(|r| r.pages == ["9"] && r.text.contains("saved.")));
        assert_eq!(report["soft hyphens taken out of words"], 1);
        assert_eq!(report["paragraphs continued across a page"], 1);
        // a sentence going on across a page must be listed, the count must
        // be right, and nothing unnumbered may follow the numbered verses
        assert!(creeds("c7", &[], 2).is_err());
        assert!(creeds("c7", &["c5"], 3).is_err());
        assert!(creeds("c7", &["c5", "c7"], 2).is_err());
        assert!(creeds("n", &["c5"], 2).is_err());
    }

    const DORT: &str = r#"<?xml version="1.0"?><ThML><ThML.body><div2 title="Dort" id="d">
<p id="la">Caput primum.</p>
<h4 id="e">The Canons.</h4>
<p style="font-size:smaller" id="i">[Introduced.]</p>
<p style="text-align:center; font-size:smaller" id="h1">FIRST HEAD OF DOCTRINE.</p>
<p style="text-align:center" id="t1">Of Predestination.</p>
<p id="a1">Art. I. As all men.</p>
<p id="a1b">This elect number.</p>
<p id="a2">Art. II. But God.</p>
<p style="text-align:center; font-size:smaller" id="h3">THIRD AND FOURTH HEADS OF DOCTRINE.</p>
<p style="text-align:center" id="t3">Of Corruption.</p>
<p id="b1">Art. I. Man was.</p>
<p style="text-align:center" id="cl">Conclusion.</p>
<p id="end">And this is.</p>
</div2></ThML.body></ThML>"#;

    fn dort(doc: &str, heads: &'static [(&'static str, u32)]) -> Result<Vec<Section>> {
        let v = Volume { file: "t.xml".into(), root: parse(doc, "t.xml").unwrap() };
        let (blocks, mut report) = v.blocks("d")?;
        divided(blocks, &Divided { from: "e", heads, close: "Conclusion." }, &mut report)
    }

    #[test]
    fn divided_documents_number_head_and_article() {
        let s = dort(DORT, &[("1", 2), ("3/4", 1)]).unwrap();
        let titles: Vec<&str> = s.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Introduction", "First head of doctrine: Of Predestination", "Third and fourth heads of doctrine: Of Corruption", "Conclusion"]);
        assert!(!s[0].runs.iter().any(|r| r.text == "Caput"));
        let art = |sec: &Section, word: &str| sec.runs.iter().find(|r| r.text.contains(word)).map(|r| r.spans.iter().filter(|s| s.0 == "article").map(|s| s.1.clone()).collect::<Vec<_>>());
        assert_eq!(art(&s[1], "elect").unwrap(), ["1", "1.1"]);
        assert_eq!(art(&s[1], "God.").unwrap(), ["1", "1.2"]);
        assert_eq!(art(&s[2], "Man").unwrap(), ["3/4", "3/4.1"]);
        assert_eq!(art(&s[3], "this").unwrap(), Vec::<String>::new());
        // a count that differs, a number out of order, a close not found
        assert!(dort(DORT, &[("1", 3), ("3/4", 1)]).is_err());
        assert!(dort(&DORT.replace("Art. II.", "Art. III."), &[("1", 2), ("3/4", 1)]).is_err());
        assert!(dort(&DORT.replace(">Conclusion.<", ">Close.<"), &[("1", 2), ("3/4", 1)]).is_err());
    }

    #[test]
    fn what_isnt_known_fails() {
        for (from, to) in [("<i id=\"i\">all</i>", "<u id=\"i\">all</u>"), ("text-indent:1em\" id=\"c4\"", "text-indent:1em; color:green\" id=\"c4\""), ("lang=\"fr\" id=\"s\"", "lang=\"xx\" id=\"s\""), ("id=\"p1\"", "id=\"p1\" align=\"left\"")] {
            let s = SAMPLE.replacen(from, to, 1);
            let v = Volume { file: "t.xml".into(), root: parse(&s, "t.xml").unwrap() };
            assert!(v.blocks("d").is_err(), "{to}");
        }
    }
}
