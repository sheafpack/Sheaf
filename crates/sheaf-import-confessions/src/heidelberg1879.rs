//! The Heidelberg Catechism in the Reformed Church in America's translation,
//! "specially arranged and adapted for use in Sunday Schools" (Tiffin, Ohio:
//! E. R. Good & Bro., 1879), as proofread on Wikisource from the Internet
//! Archive's scan (`heidelbergcatech00refo`).
//!
//! Input: the Wikisource API's replies (`action=query&prop=revisions`,
//! `rvprop=ids|content`) for the transcribed pages; the newest revision id
//! is the book's version. Every page must be there and be
//! proofread. Every template, tag and kind of paragraph is named: anything
//! new fails the import (D44).
//!
//! The book: the title page and preface; Lord's Day 1; the three parts, each
//! with its Lord's Days. Each Lord's Day is a section (`article` `LD n`), and
//! each question an `article` span (`n`) over the question, its answer and
//! its proofs. The answer's references in parentheses are links. The proofs
//! printed under each answer (a verse quoted, then more references) are
//! `proof` paragraphs; the edition's asterisk on the 52 questions of its
//! first course is `hc1879.first_course`. Printed page numbers come from the
//! running heads.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;
use sheaf_core::{LayerDef, LayerKind};
use sheaf_import_commentary::{RunBuilder, Section};

use crate::{ALL_USES, Doc, Error, Naming, Result, bad};

/// The pages of the scan that hold the book, as Wikisource numbers them.
const FIRST_PAGE: u32 = 5;
const LAST_PAGE: u32 = 84;

/// Pages whose last word is broken with a hyphen and goes on overleaf.
const HYPHENATED: &[u32] = &[62];

/// Slips in the Wikisource transcription, checked against the scan (and its
/// OCR text on the Internet Archive): (page, as transcribed, as printed).
/// Each must match exactly once.
const TRANSCRIPTION: &[(u32, &str, &str)] = &[
    (15, "'''5. LORD’S DAY.'''", "'''6. LORD’S DAY.'''"),
    (20, "'''5. LORD’S DAY.'''", "'''9. LORD’S DAY.'''"),
    (49, "73. ''Are infants also to be baptized?''", "74. ''Are infants also to be baptized?''"),
    (78, "Ps. 50;53.", "Ps. 50;23."),
    (34, "Job 3;13.—And no man", "John 3;13.—And no man"),
];

/// Questions that begin a Lord's Day whose heading the edition doesn't
/// print: (question, Lord's Day).
const UNHEADED: &[(u32, u32)] = &[(20, 7)];

/// Pages whose last template Wikisource leaves open (its text runs on
/// overleaf in a template opened again): it is closed at the page's end.
const LEFT_OPEN: &[u32] = &[44];

/// References printed in a way the rules below don't read: (the text
/// they are found in, the reference as printed in it, OSIS, one per
/// reference). Each text must occur exactly as many times as given. With no
/// OSIS, a misprinted reference: it stays plain text, never linked to a
/// guess.
const PRINTED: &[(&str, &str, &[&str], usize)] = &[
    // the second verse printed after a semicolon
    ("Matt. 10;29; 30", "Matt. 10;29; 30", &["Matt.10.29", "Matt.10.30"], 1),
    // 2 John has one chapter: verses 10 and 11, printed as chapter and verse
    ("2 John 10;11", "2 John 10;11", &["2John.1.10", "2John.1.11"], 1),
    // misprints, as the scan shows: Matthew has 28 chapters, Acts 22 has 30
    // verses, Ezra 10 chapters, Mark 16 20 verses
    ("Matt. 29;41", "Matt. 29;41", &[], 1),
    ("Acts 22;38", "Acts 22;38", &[], 1),
    ("Ezra 18;13", "Ezra 18;13", &[], 1),
    ("Mark 16;46", "Mark 16;46", &[], 2),
    // misprints of verses that exist, found by `sheaf-conformance
    // proof-quotes`: the words quoted are Mark 12:29, Heb. 10:14, 2 Cor.
    // 1:21, Luke 21:28 and Ps. 31:3; the answer cites them as misprinted too
    ("(Matt. 12;29)", "Matt. 12;29", &[], 1),
    ("Matt. 12;29.—The first of all", "Matt. 12;29", &[], 1),
    ("(Heb. 9;26)", "Heb. 9;26", &[], 1),
    ("Heb. 9;26.—For by one offering", "Heb. 9;26", &[], 1),
    ("(1 Cor. 1;21)", "1 Cor. 1;21", &[], 1),
    ("1 Cor. 1;21.—Now he which", "1 Cor. 1;21", &[], 1),
    ("Luke 21;18.—And when these things", "Luke 21;18", &[], 1),
    ("(Ps. 31;4)", "Ps. 31;4", &[], 1),
    ("Ps. 31;4.—For thy name", "Ps. 31;4", &[], 1),
    // answers citing otherwise than the proof printed under them, which the
    // quotation confirms: Mark 16:15–16, Rom. 10:17, 1 Pet. 3:15
    ("(Matt. 16;15, 16.)", "Matt. 16;15, 16", &[], 1),
    ("(Rom. 10;7)", "Rom. 10;7", &[], 1),
    ("(1 Pet. 3;18)", "1 Pet. 3;18", &[], 1),
];

#[derive(Deserialize)]
struct Reply {
    query: Query,
}

#[derive(Deserialize)]
struct Query {
    pages: BTreeMap<String, Page>,
}

#[derive(Deserialize)]
struct Page {
    title: String,
    #[serde(default)]
    revisions: Vec<Revision>,
}

#[derive(Deserialize)]
struct Revision {
    /// Asked for with `rvprop=ids|content`: the newest is the book's revision.
    revid: Option<u64>,
    slots: BTreeMap<String, Slot>,
}

#[derive(Deserialize)]
struct Slot {
    #[serde(rename = "*")]
    content: String,
}

/// Wikitext, parsed.
#[derive(Debug, Clone, PartialEq)]
enum Node {
    Text(String),
    /// A template and its arguments.
    Tpl(String, Vec<Vec<Node>>),
    /// `''` and `'''`.
    Italic,
    Bold,
    /// `<br>`.
    Br,
    /// A blank line.
    Par,
    /// A printed page begins (its number, when the running head prints one).
    Page(Option<String>),
}

fn parse(s: &str, page: u32) -> Result<Vec<Node>> {
    let mut p = Parser { s, i: 0, page };
    let out = p.nodes(false)?;
    if p.i < s.len() {
        return bad(format!("page {page}: unexpected {:?}", &s[p.i..s.len().min(p.i + 20)]));
    }
    Ok(out)
}

/// `&amp;`, `&#160;`: an HTML entity, which isn't read yet. A bare `&` is text.
fn is_entity(r: &str) -> bool {
    r.strip_prefix('&').is_some_and(|x| {
        let name: String = x.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '#').collect();
        !name.is_empty() && x[name.len()..].starts_with(';')
    })
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
    page: u32,
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.s[self.i..]
    }

    /// Nodes up to the end, or, in a template, up to its `|` or `}}`.
    fn nodes(&mut self, in_tpl: bool) -> Result<Vec<Node>> {
        let mut out = Vec::new();
        let mut text = String::new();
        let flush = |text: &mut String, out: &mut Vec<Node>| {
            if !text.is_empty() {
                out.push(Node::Text(std::mem::take(text)));
            }
        };
        while self.i < self.s.len() {
            let r = self.rest();
            if in_tpl && (r.starts_with('|') || r.starts_with("}}")) {
                break;
            }
            if r.starts_with("{{") {
                flush(&mut text, &mut out);
                self.i += 2;
                out.push(self.template()?);
            } else if r.starts_with("'''") {
                flush(&mut text, &mut out);
                self.i += 3;
                out.push(Node::Bold);
            } else if r.starts_with("''") {
                flush(&mut text, &mut out);
                self.i += 2;
                out.push(Node::Italic);
            } else if r.starts_with("<br>") || r.starts_with("<br/>") || r.starts_with("<br />") {
                flush(&mut text, &mut out);
                self.i += r.find('>').expect("matched") + 1;
                out.push(Node::Br);
            } else if r.starts_with('<') || r.starts_with("[[") || r.starts_with("}}") || is_entity(r) {
                return bad(format!("page {}: markup not read yet: {:?}", self.page, &r[..r.len().min(30)]));
            } else if r.starts_with('\n') {
                // a blank line ends a paragraph; one line break is a space
                let blank = r.trim_start_matches([' ', '\t']).len();
                let nl = r.len() - r.trim_start().len();
                let lines = r[..nl].matches('\n').count();
                let _ = blank;
                self.i += nl;
                if lines >= 2 {
                    flush(&mut text, &mut out);
                    out.push(Node::Par);
                } else {
                    text.push(' ');
                }
            } else {
                let c = r.chars().next().expect("not at end");
                text.push(c);
                self.i += c.len_utf8();
            }
        }
        flush(&mut text, &mut out);
        Ok(out)
    }

    /// After `{{`: name and arguments, through `}}`.
    fn template(&mut self) -> Result<Node> {
        let end = self.rest().find(['|', '}']).ok_or_else(|| Error::Invalid(format!("page {}: an unclosed template", self.page)))?;
        let name = self.rest()[..end].trim().to_string();
        self.i += end;
        let mut args = Vec::new();
        loop {
            if self.rest().starts_with("}}") {
                self.i += 2;
                return Ok(Node::Tpl(name, args));
            }
            if self.rest().starts_with('|') {
                self.i += 1;
                args.push(self.nodes(true)?);
                continue;
            }
            return bad(format!("page {}: template {name:?} is not closed", self.page));
        }
    }
}

/// Page `n`'s text and the page number its running head prints. What is
/// between `<noinclude>` tags isn't part of the text: the proofreading
/// status, the running head, and templates opened again from the page before.
fn page_body(n: u32, wikitext: &str) -> Result<(String, Option<String>)> {
    let mut body = String::new();
    let mut label = None;
    let mut rest = wikitext;
    let mut quality = None;
    while let Some(at) = rest.find("<noinclude>") {
        body.push_str(&rest[..at]);
        let end = rest[at..].find("</noinclude>").map(|e| at + e).ok_or_else(|| Error::Invalid(format!("page {n}: an unclosed noinclude")))?;
        let inner = &rest[at + "<noinclude>".len()..end];
        let mut s = inner;
        if let Some(q) = s.find("<pagequality") {
            let qe = s[q..].find("/>").map(|e| q + e + 2).ok_or_else(|| Error::Invalid(format!("page {n}: a bad pagequality tag")))?;
            let tag = &s[q..qe];
            quality = tag.split("level=\"").nth(1).and_then(|x| x.split('"').next()).and_then(|x| x.parse::<u32>().ok());
            s = &s[qe..];
        }
        for node in parse(s.trim(), n)? {
            match node {
                Node::Tpl(name, args) if name == "rh" => {
                    // {{rh|left|centre|right}}: the number is on the outer side
                    let plain = |a: &Vec<Node>| a.iter().filter_map(|x| if let Node::Text(t) = x { Some(t.trim().to_string()) } else { None }).collect::<String>();
                    let nums: Vec<String> = [args.first(), args.get(2)].into_iter().flatten().map(plain).filter(|t| !t.is_empty()).collect();
                    match nums.as_slice() {
                        [] => {}
                        [x] if x.chars().all(|c| c.is_ascii_digit()) => label = Some(x.clone()),
                        _ => return bad(format!("page {n}: a running head with {nums:?} at its sides")),
                    }
                }
                // templates opened again for the text overleaf: the text has them already
                Node::Tpl(name, _) if matches!(name.as_str(), "smaller" | "smaller block/s" | "smaller block/e" | "sc") => {}
                Node::Text(t) if t.trim().is_empty() => {}
                Node::Par => {}
                other => return bad(format!("page {n}: {other:?} outside the text")),
            }
        }
        rest = &rest[end + "</noinclude>".len()..];
    }
    body.push_str(rest);
    if quality.is_none_or(|q| q < 3) {
        return bad(format!("page {n} isn't proofread (quality {quality:?})"));
    }
    Ok((body, label))
}

/// Text with its formatting.
#[derive(Debug, Clone, Default)]
struct Piece {
    text: String,
    styles: Vec<&'static str>,
}

/// Where a paragraph's text stood.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Place {
    centred: bool,
    smaller: bool,
    larger: bool,
}

#[derive(Debug, Default)]
struct Para {
    place: Place,
    pieces: Vec<Piece>,
    /// Pages beginning before byte `.0` of the text.
    pages: Vec<(usize, String)>,
    star: bool,
    /// A `{{rule}}` and nothing else.
    rule: bool,
    /// Lines broken with `<br>` or `{{spaces}}`: before byte `n`.
    breaks: Vec<usize>,
    /// The `{{c}}` it was centred in, counted from 1 (0: not centred).
    group: usize,
}

impl Para {
    fn text(&self) -> String {
        self.pieces.iter().map(|p| p.text.as_str()).collect()
    }
    fn is_empty(&self) -> bool {
        self.text().trim().is_empty() && !self.star && !self.rule
    }
}

/// Paragraphs from the nodes of the whole book.
struct Flow {
    paras: Vec<Para>,
    cur: Para,
    italic: bool,
    bold: bool,
    sc: bool,
    smaller_block: bool,
    /// Pages begun with no text yet.
    pending_pages: Vec<String>,
    /// `{{c}}` templates so far, and the one being read.
    groups: usize,
    group: usize,
}

impl Flow {
    fn end_par(&mut self) {
        let p = std::mem::take(&mut self.cur);
        if !p.is_empty() {
            self.paras.push(p);
        }
    }

    fn push_text(&mut self, t: &str, place: Place) -> Result<()> {
        if t.is_empty() {
            return Ok(());
        }
        if !t.trim().is_empty() {
            if self.cur.text().trim().is_empty() {
                self.cur.place = place;
                self.cur.group = if place.centred { self.group } else { 0 };
            } else if self.cur.place != place {
                // a heading or a proof that runs on into text placed otherwise
                if self.cur.place.centred != place.centred {
                    return bad(format!("centred and other text in one paragraph: {:?} / {t:?}", self.cur.text()));
                }
                self.cur.place.smaller &= place.smaller;
                self.cur.place.larger |= place.larger;
            }
            let at = self.cur.text().len();
            for p in self.pending_pages.drain(..) {
                self.cur.pages.push((at, p));
            }
        }
        let mut styles = Vec::new();
        if self.italic {
            styles.push("i");
        }
        if self.bold {
            styles.push("b");
        }
        if self.sc {
            styles.push("sc");
        }
        match self.cur.pieces.last_mut() {
            Some(last) if last.styles == styles => last.text.push_str(t),
            _ => self.cur.pieces.push(Piece { text: t.to_string(), styles }),
        }
        Ok(())
    }

    fn nodes(&mut self, nodes: &[Node], place: Place) -> Result<()> {
        for n in nodes {
            let place = Place { smaller: place.smaller || self.smaller_block, ..place };
            match n {
                Node::Text(t) => self.push_text(t, place)?,
                Node::Italic => self.italic = !self.italic,
                Node::Bold => self.bold = !self.bold,
                Node::Br => {
                    let at = self.cur.text().len();
                    self.cur.breaks.push(at);
                }
                Node::Par => self.end_par(),
                Node::Page(label) => {
                    if let Some(l) = label {
                        self.pending_pages.push(l.clone());
                    }
                }
                Node::Tpl(name, args) => {
                    let one = |args: &Vec<Vec<Node>>| -> Result<Vec<Node>> {
                        match args.as_slice() {
                            [a] => Ok(a.clone()),
                            _ => bad(format!("{{{{{name}}}}} with {} arguments", args.len())),
                        }
                    };
                    match name.as_str() {
                        "c" => {
                            self.end_par();
                            self.groups += 1;
                            let outer = std::mem::replace(&mut self.group, self.groups);
                            self.nodes(&one(args)?, Place { centred: true, ..place })?;
                            self.end_par();
                            self.group = outer;
                        }
                        "smaller" => self.nodes(&one(args)?, Place { smaller: true, ..place })?,
                        "larger" | "x-larger" | "xx-larger" => self.nodes(&one(args)?, Place { larger: true, ..place })?,
                        "sc" => {
                            self.sc = true;
                            self.nodes(&one(args)?, place)?;
                            self.sc = false;
                        }
                        "smaller block/s" => {
                            self.end_par();
                            self.smaller_block = true;
                        }
                        "smaller block/e" => {
                            self.end_par();
                            self.smaller_block = false;
                        }
                        "*" => {
                            if !self.cur.text().trim().is_empty() {
                                return bad("an asterisk inside a paragraph");
                            }
                            self.cur.star = true;
                        }
                        "rule" => {
                            self.end_par();
                            self.cur.rule = true;
                            self.end_par();
                        }
                        // the signature set off at the end of a line
                        "spaces" => {
                            let at = self.cur.text().len();
                            self.cur.breaks.push(at);
                        }
                        "nop" => self.end_par(),
                        other => return bad(format!("the template {{{{{other}}}}} isn't read yet")),
                    }
                }
            }
        }
        Ok(())
    }
}

/// A reference found in text: its byte range and OSIS (empty for a
/// misprint, which isn't linked).
#[derive(Debug, Clone, PartialEq)]
struct Found {
    start: usize,
    end: usize,
    osis: String,
}

/// The references in a paragraph's text, as this edition prints them:
/// `Rom. 3;20`, `John 10;28, 29`, `1 Cor. 11;23-25`, `Rom. 14:7, 8`, `Ex.
/// 20` (a chapter), `Heb. 11 chap.`, `Jude 22, 23`, `Isa. 59.21`. A book's
/// name followed by a number that doesn't make a reference in the KJV's
/// numbering is an error.
fn references(text: &str, counts: &mut BTreeMap<&'static str, usize>) -> Result<Vec<Found>> {
    let mut out = Vec::new();
    // references printed in their own way, taken first
    let mut taken: Vec<(usize, usize)> = Vec::new();
    for (context, printed, osis, _) in PRINTED {
        let within = context.find(printed).expect("the printed reference is in its text");
        for (at, _) in text.match_indices(context) {
            let at = at + within;
            *counts.entry(context).or_default() += 1;
            if osis.is_empty() {
                // found, so the paragraph is still a proof, but not linked
                *counts.entry("misprinted references, not linked").or_default() += 1;
                out.push(Found { start: at, end: at + printed.len(), osis: String::new() });
            }
            for o in *osis {
                sheaf_import_commentary::check_passage(o).map_err(Error::Invalid)?;
                out.push(Found { start: at, end: at + printed.len(), osis: o.to_string() });
            }
            taken.push((at, at + printed.len()));
        }
    }
    let b = text.as_bytes();
    let mut i = 0;
    while i < text.len() {
        if taken.iter().any(|(a, z)| (*a..*z).contains(&i)) || !text.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let starts_word = i == 0 || !(b[i - 1] as char).is_alphanumeric();
        if starts_word && let Some((found, end)) = reference_at(text, i)? {
            out.extend(found);
            i = end;
            continue;
        }
        i += 1;
    }
    out.sort_by_key(|f| f.start);
    Ok(out)
}

/// A digit run at `i`: its value and end.
fn number(text: &str, i: usize) -> Option<(u32, usize)> {
    let d: String = text[i..].chars().take_while(char::is_ascii_digit).collect();
    if d.is_empty() || d.len() > 3 {
        return None;
    }
    let end = i + d.len();
    if text[end..].chars().next().is_some_and(char::is_alphanumeric) {
        return None;
    }
    Some((d.parse().ok()?, end))
}

fn spaces(text: &str, i: usize) -> usize {
    i + text[i..].len() - text[i..].trim_start_matches(' ').len()
}

/// A reference beginning at `i`, with the references of its verse list.
fn reference_at(text: &str, i: usize) -> Result<Option<(Vec<Found>, usize)>> {
    // the book: an optional 1–3 (with or without a full stop), a capitalised name
    let mut j = i;
    let mut prefix = String::new();
    if let Some((n, e)) = number(text, j).filter(|(n, _)| (1..=3).contains(n)) {
        let mut e2 = e;
        if text[e2..].starts_with('.') {
            e2 += 1;
        }
        let e3 = spaces(text, e2);
        if e3 > e2 || e2 > e {
            prefix = n.to_string();
            j = e3;
        }
    }
    let name: String = text[j..].chars().take_while(|c| c.is_alphabetic()).collect();
    if name.is_empty() || !name.chars().next().is_some_and(char::is_uppercase) {
        return Ok(None);
    }
    let mut k = j + name.len();
    if text[k..].starts_with('.') {
        k += 1;
    }
    let Some(book) = sheaf_refs::book(&format!("{prefix}{name}")) else { return Ok(None) };
    let k2 = spaces(text, k);
    let Some((first, mut k)) = (if k2 > k { number(text, k2) } else { None }) else {
        // a book's name and no number: not a reference
        return Ok(None);
    };
    let at = |k: usize| text[k..].chars().next();
    let single = sheaf_refs::v11n::KJV.chapters(book).is_some_and(|c| c.len() == 1);
    let mut verses: Vec<(u32, Option<u32>, usize, usize)> = Vec::new();
    let chapter;
    let sep = at(k);
    let after_sep = |k: usize| spaces(text, k + 1);
    if matches!(sep, Some(';' | ':' | '.')) && number(text, after_sep(k)).is_some() {
        chapter = first;
        k = after_sep(k);
    } else if single && !matches!(sep, Some(';' | ':')) {
        // Jude 22, 23: verses of the one chapter
        chapter = 1;
        k = k2;
    } else {
        // a chapter: Ex. 20, Heb. 11 chap.
        let mut end = k;
        if text[end..].starts_with(" chap.") {
            end += " chap.".len();
        }
        let osis = format!("{}.{first}", book.osis);
        sheaf_import_commentary::check_passage(&osis).map_err(|e| Error::Invalid(format!("{:?}: {e}", &text[i..end])))?;
        return Ok(Some((vec![Found { start: i, end, osis }], end)));
    }
    // verses: 20; 28, 29; 23-25; 3, 14-16
    loop {
        let start = k;
        let Some((v, e)) = number(text, k) else { break };
        let mut end = e;
        let mut last = None;
        if let Some(d @ ('-' | '–')) = at(end)
            && let Some((w, e2)) = number(text, spaces(text, end + d.len_utf8()))
        {
            last = Some(w);
            end = e2;
        }
        verses.push((v, last, start, end));
        k = end;
        let next = if at(k) == Some(',') { spaces(text, k + 1) } else { k };
        if at(k) == Some(',') && number(text, next).is_some_and(|(_, e)| !matches!(at(spaces(text, e)), Some(';' | ':')) && !text[spaces(text, e)..].starts_with(|c: char| c.is_uppercase())) {
            k = next;
            continue;
        }
        break;
    }
    let mut out = Vec::new();
    for (n, (v, last, start, end)) in verses.iter().enumerate() {
        let osis = match last {
            Some(w) => format!("{b}.{chapter}.{v}-{b}.{chapter}.{w}", b = book.osis),
            None => format!("{}.{chapter}.{v}", book.osis),
        };
        let span = &text[if n == 0 { i } else { *start }..*end];
        sheaf_import_commentary::check_passage(&osis).map_err(|e| Error::Invalid(format!("{span:?}: {e}")))?;
        out.push(Found { start: if n == 0 { i } else { *start }, end: *end, osis });
    }
    Ok(Some((out, k)))
}

/// Add a paragraph's text, with its references linked and its pages placed.
fn emit(b: &mut RunBuilder, p: &Para, block: Option<&'static str>, refs: &[Found]) {
    // the cuts: where styles, links, pages and line breaks change
    let text = p.text();
    let mut cuts: Vec<usize> = vec![0, text.len()];
    let mut at = 0;
    let mut style_at: Vec<(usize, &Vec<&'static str>)> = Vec::new();
    for piece in &p.pieces {
        style_at.push((at, &piece.styles));
        at += piece.text.len();
        cuts.push(at);
    }
    for f in refs {
        cuts.push(f.start);
        cuts.push(f.end);
    }
    cuts.extend(p.pages.iter().map(|(a, _)| *a));
    cuts.extend(p.breaks.iter().copied());
    cuts.sort_unstable();
    cuts.dedup();
    for w in cuts.windows(2) {
        let (a, z) = (w[0], w[1]);
        for (_, label) in p.pages.iter().filter(|(x, _)| *x == a) {
            b.page(label);
        }
        if p.breaks.contains(&a) && a > 0 {
            b.brk("line");
        }
        let styles = style_at.iter().rev().find(|(s, _)| *s <= a).map(|(_, st)| st.as_slice()).unwrap_or(&[]);
        let links: Vec<String> = refs.iter().filter(|f| f.start <= a && z <= f.end && !f.osis.is_empty()).map(|f| f.osis.clone()).collect();
        b.text(&text[a..z], styles, &links, block);
    }
}

/// Plain text of a paragraph, its white space as one space.
fn plain(p: &Para) -> String {
    p.text().split_whitespace().collect::<Vec<_>>().join(" ")
}

const FIRST_COURSE: &str = "hc1879.first_course";

/// Read the book from the API's replies.
pub fn read(files: &[PathBuf], naming: &Naming) -> Result<Doc> {
    let mut pages: BTreeMap<u32, String> = BTreeMap::new();
    let mut newest = 0u64;
    for f in files {
        let text = std::fs::read_to_string(f)?;
        let r: Reply = serde_json::from_str(&text).map_err(|e| Error::Json(f.display().to_string(), e))?;
        for p in r.query.pages.values() {
            let n: u32 = p.title.rsplit_once('/').and_then(|(_, n)| n.parse().ok()).ok_or_else(|| Error::Invalid(format!("{:?} is not a page of the scan", p.title)))?;
            if !p.title.starts_with("Page:The Heidelberg catechism.. (IA heidelbergcatech00refo).pdf/") {
                return bad(format!("{:?} is from another scan", p.title));
            }
            let rev = p.revisions.first().ok_or_else(|| Error::Invalid(format!("page {n} has no text in the reply")))?;
            let content = rev.slots.get("main").map(|s| s.content.clone()).ok_or_else(|| Error::Invalid(format!("page {n} has no text in the reply")))?;
            newest = newest.max(rev.revid.ok_or_else(|| Error::Invalid(format!("page {n} has no revision id: ask the API for rvprop=ids|content")))?);
            if pages.insert(n, content).is_some() {
                return bad(format!("page {n} is given twice"));
            }
        }
    }
    let want: Vec<u32> = (FIRST_PAGE..=LAST_PAGE).collect();
    if pages.keys().copied().collect::<Vec<_>>() != want {
        return bad(format!("pages {FIRST_PAGE}–{LAST_PAGE} are needed; given {:?}", pages.keys().collect::<Vec<_>>()));
    }
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    // the pages as one text: a page that doesn't end its paragraph ({{nop}}) runs on
    let mut nodes = Vec::new();
    for (page, from, to) in TRANSCRIPTION {
        let w = pages.get_mut(page).expect("all pages are there");
        if w.matches(from).count() != 1 {
            return bad(format!("page {page}: {from:?} isn't there once"));
        }
        *w = w.replace(from, to);
        *counts.entry("transcription slips corrected from the scan").or_default() += 1;
    }
    for (n, wikitext) in &pages {
        let (body, label) = page_body(*n, wikitext)?;
        if label.is_none() {
            *counts.entry("pages without a printed number (title page, preface, first page)").or_default() += 1;
        }
        nodes.push(Node::Page(label));
        let mut body = body.trim().to_string();
        let ends = body.ends_with("{{nop}}");
        if ends {
            body.truncate(body.len() - "{{nop}}".len());
        }
        let mut body = body.trim_end().to_string();
        if LEFT_OPEN.contains(n) {
            body.push_str("}}");
        }
        let mut parsed = parse(&body, *n)?;
        if ends {
            parsed.push(Node::Par);
        } else if HYPHENATED.contains(n) {
            match parsed.last_mut() {
                Some(Node::Text(t)) if t.ends_with('-') => {
                    t.pop();
                }
                _ => return bad(format!("page {n} doesn't end with a broken word")),
            }
        } else {
            if let Some(Node::Text(t)) = parsed.last()
                && t.ends_with('-')
            {
                return bad(format!("page {n} ends with a hyphen: a broken word, or a dash?"));
            }
            parsed.push(Node::Text(" ".into()));
        }
        nodes.extend(parsed);
    }
    let mut flow = Flow { paras: Vec::new(), cur: Para::default(), italic: false, bold: false, sc: false, smaller_block: false, pending_pages: Vec::new(), groups: 0, group: 0 };
    flow.nodes(&nodes, Place::default())?;
    flow.end_par();
    if flow.italic || flow.bold || flow.smaller_block {
        return bad("italic, bold or a smaller block is left open at the end");
    }
    *counts.entry("running heads (page furniture, not kept)").or_default() += pages.values().filter(|w| w.contains("{{rh|")).count();

    // the book's structure
    let mut sections: Vec<Section> = Vec::new();
    let mut b = RunBuilder::default();
    // (title, depth, article) of the section being built
    let mut open: Option<(String, usize, Option<String>)> = None;
    let mut headings: Vec<&Para> = Vec::new();
    let mut in_part = false;
    let mut lords_day = 0u32;
    let mut question = 0u32;
    let mut in_question = false;
    let mut star_open = false;
    let mut after_answer = false;
    let parts = [("THE FIRST PART.", "The First Part: The Misery of Man"), ("THE SECOND PART.", "The Second Part: Of Man’s Deliverance"), ("THE THIRD PART.", "The Third Part: Of Thankfulness")];
    let mut part_seen = 0usize;

    let close_question = |b: &mut RunBuilder, in_question: &mut bool, star_open: &mut bool| {
        if *star_open {
            b.end_span(FIRST_COURSE);
            *star_open = false;
        }
        if *in_question {
            b.end_span("article");
            *in_question = false;
        }
    };
    let finish = |b: &mut RunBuilder, open: &mut Option<(String, usize, Option<String>)>, sections: &mut Vec<Section>| {
        if let Some((title, depth, article)) = open.take() {
            sections.push(Section { title, depth, runs: b.take(), article, ..Default::default() });
        }
    };
    let flush_headings = |b: &mut RunBuilder, headings: &mut Vec<&Para>, counts: &mut BTreeMap<&'static str, usize>| -> Result<()> {
        for h in headings.drain(..) {
            b.brk("par");
            emit(b, h, Some("heading"), &references(&h.text(), counts)?);
        }
        Ok(())
    };

    // headings centred apart from the Lord's Day or part that follows (the
    // copyright notice under the preface) end the section before it
    let keep_before = |b: &mut RunBuilder, headings: &mut Vec<&Para>, group: usize, counts: &mut BTreeMap<&'static str, usize>| -> Result<()> {
        let at = headings.iter().position(|h| h.group == group).unwrap_or(headings.len());
        let mut before: Vec<&Para> = headings.drain(..at).collect();
        flush_headings(b, &mut before, counts)
    };
    let paras = flow.paras;
    let mut idx = 0;
    while idx < paras.len() {
        let p = &paras[idx];
        idx += 1;
        if p.rule {
            *counts.entry("rules (decoration, not kept)").or_default() += 1;
            continue;
        }
        let t = plain(p);
        if p.place.centred && !p.place.smaller {
            // a Lord's Day, a part, or a heading
            if let Some(n) = t.strip_suffix(". LORD’S DAY.").and_then(|n| n.parse::<u32>().ok()) {
                if n != lords_day + 1 {
                    return bad(format!("Lord's Day {n} follows {lords_day}"));
                }
                lords_day = n;
                close_question(&mut b, &mut in_question, &mut star_open);
                keep_before(&mut b, &mut headings, p.group, &mut counts)?;
                finish(&mut b, &mut open, &mut sections);
                open = Some((format!("Lord’s Day {n}"), usize::from(in_part), Some(format!("LD {n}"))));
                flush_headings(&mut b, &mut headings, &mut counts)?;
                b.brk("par");
                emit(&mut b, p, Some("heading"), &[]);
                after_answer = false;
                continue;
            }
            if let Some(at) = parts.iter().position(|(printed, _)| *printed == t) {
                if at != part_seen {
                    return bad(format!("{t:?} out of order"));
                }
                part_seen += 1;
                close_question(&mut b, &mut in_question, &mut star_open);
                keep_before(&mut b, &mut headings, p.group, &mut counts)?;
                finish(&mut b, &mut open, &mut sections);
                in_part = true;
                open = Some((parts[at].1.to_string(), 0, None));
                flush_headings(&mut b, &mut headings, &mut counts)?;
                b.brk("par");
                emit(&mut b, p, Some("heading"), &[]);
                // the part's name follows
                let name = paras.get(idx).filter(|q| q.place.centred && !q.rule).ok_or_else(|| Error::Invalid(format!("{t:?} has no name after it")))?;
                b.brk("line");
                emit(&mut b, name, Some("heading"), &[]);
                idx += 1;
                // its first Lord's Day is a section of its own, under it
                finish(&mut b, &mut open, &mut sections);
                continue;
            }
            headings.push(p);
            continue;
        }
        // a question: [*] 12. ''…?''  (the first: [*] ''Question'' 1.—''…?'')
        let qnum = t.strip_prefix("Question ").unwrap_or(&t).split(['.', ' ']).next().and_then(|n| n.parse::<u32>().ok());
        let is_question = !p.place.smaller && qnum.is_some_and(|n| n == question + 1) && t.contains('?') && p.pieces.iter().any(|x| x.styles.contains(&"i"));
        if is_question {
            let n = qnum.expect("checked");
            if open.is_none() || lords_day == 0 {
                return bad(format!("question {n} before any Lord's Day"));
            }
            close_question(&mut b, &mut in_question, &mut star_open);
            if let Some((_, day)) = UNHEADED.iter().find(|(q, _)| *q == n) {
                if *day != lords_day + 1 {
                    return bad(format!("question {n} was to begin Lord's Day {day}, after {lords_day}"));
                }
                lords_day = *day;
                finish(&mut b, &mut open, &mut sections);
                open = Some((format!("Lord’s Day {day}"), usize::from(in_part), Some(format!("LD {day}"))));
                *counts.entry("Lord's Days without a printed heading").or_default() += 1;
            }
            if !headings.is_empty() {
                flush_headings(&mut b, &mut headings, &mut counts)?;
            }
            question = n;
            b.brk("par");
            b.begin_span("article", &n.to_string());
            in_question = true;
            if p.star {
                b.begin_span(FIRST_COURSE, "1");
                star_open = true;
                *counts.entry("questions of the first course (*)").or_default() += 1;
            }
            emit(&mut b, p, Some("question"), &references(&p.text(), &mut counts)?);
            *counts.entry("questions").or_default() += 1;
            after_answer = false;
            continue;
        }
        if p.star {
            return bad(format!("an asterisk on {t:?}, which is no question"));
        }
        let refs = references(&p.text(), &mut counts)?;
        if !in_question {
            // the title page and the preface
            if open.is_none() {
                if !sections.is_empty() || lords_day > 0 {
                    return bad(format!("text outside any question: {t:?}"));
                }
                open = Some(("Preface".into(), 0, None));
            }
            flush_headings(&mut b, &mut headings, &mut counts)?;
            b.brk("par");
            emit(&mut b, p, None, &refs);
            continue;
        }
        // in a question: answers, and the proofs printed smaller, which begin with a reference
        let proof = p.place.smaller && refs.first().is_some_and(|f| f.start == p.text().len() - p.text().trim_start().len());
        if !headings.is_empty() {
            // a heading inside an answer (the commandments)
            flush_headings(&mut b, &mut headings, &mut counts)?;
        }
        b.brk("par");
        if proof {
            emit(&mut b, p, Some("proof"), &refs);
            *counts.entry("proof paragraphs").or_default() += 1;
            after_answer = true;
        } else {
            if after_answer && !p.place.smaller {
                return bad(format!("answer text after the proofs of question {question}: {t:?}"));
            }
            emit(&mut b, p, Some("answer"), &refs);
        }
        *counts.entry("references linked").or_default() += refs.iter().filter(|f| !f.osis.is_empty()).count();
    }
    close_question(&mut b, &mut in_question, &mut star_open);
    if !headings.is_empty() {
        return bad("headings at the end of the book");
    }
    finish(&mut b, &mut open, &mut sections);
    if question != 129 || lords_day != 52 || part_seen != 3 {
        return bad(format!("the book ends at question {question}, Lord's Day {lords_day}, part {part_seen}"));
    }
    for (context, _, _, want) in PRINTED {
        if counts.get(context).copied().unwrap_or(0) != *want {
            return bad(format!("{context:?} was expected {want} times"));
        }
    }
    let mut report: Vec<(String, usize)> = counts.into_iter().filter(|(k, _)| !PRINTED.iter().any(|p| p.0 == *k)).map(|(k, v)| (k.to_string(), v)).collect();
    report.push(("sections".into(), sections.len()));

    let layers = vec![LayerDef {
        id: FIRST_COURSE,
        kind: LayerKind::SpanAttr,
        search: false,
        value_scheme: None,
        description: "1: a question marked * in this edition, one of the 52 of its first course",
        license: None,
        attribution: None,
    }];
    let meta: Vec<(String, String)> = vec![
        ("resource.id".into(), naming.id.clone()),
        ("resource.version".into(), newest.to_string()),
        ("resource.title".into(), naming.title.clone().unwrap_or_else(|| "The Heidelberg Catechism (1879)".into())),
        ("resource.abbreviation".into(), naming.abbrev.clone()),
        ("resource.language".into(), "en".into()),
        ("license.spdx".into(), "LicenseRef-public-domain".into()),
        ("license.permitted_uses".into(), ALL_USES.into()),
        (
            "license.notes".into(),
            "Printed in 1879 (Tiffin, Ohio: E. R. Good & Bro.); public domain. Transcribed and proofread on Wikisource (\"The Heidelberg Catechism\", marked {{PD-old}}) from the Internet Archive's scan heidelbergcatech00refo. The running heads and the printed rules are left out.".into(),
        ),
        ("provenance.source".into(), "https://archive.org/details/heidelbergcatech00refo".into()),
        ("provenance.text_source".into(), "https://en.wikisource.org/wiki/The_Heidelberg_Catechism".into()),
        ("provenance.revision".into(), format!("Wikisource page revisions up to {newest}")),
        ("provenance.converter".into(), concat!("sheaf-import-confessions ", env!("CARGO_PKG_VERSION")).into()),
        ("provenance.publisher".into(), "E. R. Good & Bro., Tiffin, Ohio".into()),
        ("book.author".into(), "Zacharias Ursinus; Caspar Olevianus".into()),
        ("book.translator".into(), "the Reformed Church in America".into()),
        ("book.editor".into(), "J. H. G.".into()),
        ("book.published".into(), "1879".into()),
        (
            "book.description".into(),
            "The Heidelberg Catechism (1563), \"specially arranged and adapted for use in Sunday schools and catechetical classes\": its 129 questions in 52 Lord's Days, with the answers' references in parentheses and the Scripture proofs printed in full. The 52 questions marked * make the edition's first course.".into(),
        ),
        (format!("layer.{FIRST_COURSE}.value.1"), "Marked * in this edition: one of the 52 questions, one for each Sunday of the year, of its first course (Preface)".into()),
    ];
    Ok(Doc { sections, layers, meta, report })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs(s: &str) -> Vec<String> {
        references(s, &mut BTreeMap::new()).unwrap().into_iter().map(|f| f.osis).collect()
    }

    #[test]
    fn references_as_the_edition_prints_them() {
        assert_eq!(refs("(1 Cor. 6;20)"), ["1Cor.6.20"]);
        assert_eq!(refs("John 10;28, 29.—Luke 21;18.—John 6:39."), ["John.10.28", "John.10.29", "Luke.21.18", "John.6.39"]);
        assert_eq!(refs("Rom. 3;23; Rom. 6;23."), ["Rom.3.23", "Rom.6.23"]);
        assert_eq!(refs("1 Cor. 11;23-25.—1 Tim. 2;5,—John 1;1, 14"), ["1Cor.11.23-1Cor.11.25", "1Tim.2.5", "John.1.1", "John.1.14"]);
        assert_eq!(refs("(Ex. 20.—Deut. 5)"), ["Exod.20", "Deut.5"]);
        assert_eq!(refs("Heb. 11 chap.—Jude 22, 23.—Isa. 59.21.—2 Cor. 2; 6-7"), ["Heb.11", "Jude.1.22", "Jude.1.23", "Isa.59.21", "2Cor.2.6-2Cor.2.7"]);
        assert_eq!(refs("1. Cor. 15;21.—Matt. 10;29; 30."), ["1Cor.15.21", "Matt.10.29", "Matt.10.30"]);
        assert_eq!(refs("Christ (David’s) Pilate"), Vec::<String>::new());
        assert!(references("Rom. 17;3", &mut BTreeMap::new()).is_err());
    }

    #[test]
    fn pages_need_proofreading_and_give_their_numbers() {
        let page = |q: u32, head: &str| format!("<noinclude><pagequality level=\"{q}\" user=\"x\" />{head}</noinclude>Text.<noinclude></noinclude>");
        assert_eq!(page_body(9, &page(3, "{{rh||{{smaller|THE MISERY OF MAN.}}|5}}")).unwrap(), ("Text.".to_string(), Some("5".to_string())));
        assert_eq!(page_body(8, &page(4, "{{rh|4|{{sc|'''THE TRUE COMFORT.'''}}}}")).unwrap().1.as_deref(), Some("4"));
        assert!(page_body(9, &page(1, "")).is_err(), "not proofread");
        assert!(page_body(9, &page(3, "{{rh|iv|x|5}}")).is_err(), "a number on each side");
        assert!(page_body(9, &page(3, "Stray words")).is_err(), "text outside the page's text");
    }

    #[test]
    fn wikitext_paragraphs_and_templates() {
        let n = parse("{{c|'''2. LORD’S DAY.'''}}\n\n{{*}}3. ''Whence?''\nOut", 9).unwrap();
        assert!(matches!(&n[0], Node::Tpl(c, a) if c == "c" && a[0].len() == 3));
        assert_eq!(n[1], Node::Par);
        assert!(matches!(&n[2], Node::Tpl(c, a) if c == "*" && a.is_empty()));
        assert_eq!(n[3..], [Node::Text("3. ".into()), Node::Italic, Node::Text("Whence?".into()), Node::Italic, Node::Text(" Out".into())]);
        assert!(parse("{{c|unclosed", 1).is_err());
        assert!(parse("<ref>x</ref>", 1).is_err());
    }
}
