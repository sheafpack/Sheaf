//! Matthew Poole's *Annotations upon the Holy Bible* (vol. I, 1683, by
//! Poole; vol. II, 1685, by the divines who finished it), as the Text
//! Creation Partnership transcribed them from Early English Books Online
//! (TEI P5, released under CC0 1.0; A55363 and A55368).
//!
//! The book prints each verse of the King James Version with its
//! annotations at the foot of the page, keyed by letters set in the verse
//! (`<note place="bottom">`), and the KJV's own margin (other readings,
//! the Hebrew, parallel places) beside it (`<note place="margin">`). Each
//! verse becomes an entry: the verse as printed (the margin's notes as
//! footnotes, the letters as superscripts; not a `passage` block, which
//! readers may hide, since the margin is part of the book), then each
//! annotation in a paragraph of its own: its letter, the verse's words it
//! explains (from the letter before to its own, in bold) and the note,
//! with the references in it linked. A book's argument is an entry on the
//! book, a chapter's argument, a psalm's title and its notes an entry on
//! the chapter; the prefaces and title pages are entries without a
//! passage.
//!
//! Every paragraph is checked against the KJV: a numbered one must read
//! like its verse more than like any other in the chapter, and one without
//! a number (the first verse of most chapters) is the verse it reads like,
//! or, reading like none, the chapter's own note. Problems are collected
//! and fail the import.
//!
//! The markup is read strictly: every element, attribute, glyph and gap is
//! named here. The text keeps the printers' spelling and italics; words
//! broken at a line's end are joined, words the transcribers couldn't read
//! are `〈…〉` and letters `•`, unless the corrections (a TSV of the entry,
//! the text as read and as printed, exactly once in the entry) fill them
//! from other printings.

use std::collections::{BTreeMap, HashMap};

use sheaf_core::text::latin_norm;

use crate::xml::{El, Node};
use crate::{Entry, Error, NoteBuilder, Result, RunBuilder};

pub type Counts = BTreeMap<String, usize>;

pub(crate) fn count(c: &mut Counts, what: &str, n: usize) {
    if n > 0 {
        *c.entry(what.to_string()).or_default() += n;
    }
}

pub(crate) fn bad<T>(s: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(s.into()))
}

/// The TCP's ids of the volumes.
pub const TCP: [&str; 2] = ["A55363", "A55368"];

/// The resource's metadata; `revisions` are the TCP repositories' commits,
/// by volume.
pub fn meta(id: &str, abbrev: &str, revisions: &[String]) -> Vec<(String, String)> {
    let short: Vec<&str> = revisions.iter().map(|r| &r[..r.len().min(12)]).collect();
    [
        ("resource.id", id.to_string()),
        ("resource.version", short.join("+")),
        ("resource.title", "Annotations upon the Holy Bible".into()),
        ("resource.abbreviation", abbrev.into()),
        ("resource.language", "en".into()),
        ("license.spdx", "CC0-1.0".into()),
        ("license.permitted_uses", "display,redistribute,modify,commercial,ai-ingest".into()),
        (
            "license.notes",
            "The text, printed in 1683 and 1685, is in the public domain. This transcription is the Text Creation Partnership's (EEBO-TCP A55363 and A55368), keyed from the page images of Early English Books Online, which the Partnership has made available for reuse under Creative Commons 0 1.0 Universal. Words broken at a line's end are joined; words the transcribers couldn't read are 〈…〉 and letters •, except where two other printings agree on them.".into(),
        ),
        ("provenance.source", TCP.iter().map(|t| format!("https://github.com/textcreationpartnership/{t}")).collect::<Vec<_>>().join(" ")),
        ("provenance.revision", TCP.iter().zip(revisions).map(|(t, r)| format!("{t}@{r}")).collect::<Vec<_>>().join(" ")),
        ("provenance.converter", concat!("sheaf-import-commentary ", env!("CARGO_PKG_VERSION")).into()),
        ("book.author", "Matthew Poole; continued by certain judicious and learned divines".into()),
        ("book.published", "London: John Richardson for Thomas Parkhurst and others, 1683 (vol. I) and 1685 (vol. II)".into()),
        (
            "book.description",
            "Matthew Poole's English annotations on the whole Bible, drawn from his Latin Synopsis Criticorum: each verse of the King James Version with the KJV's margin, and annotations on its words. Poole wrote the first volume (Genesis to Isaiah 58) before his death in 1679; the rest was finished by divines of his acquaintance and printed as the second volume.".into(),
        ),
        ("text.direction", "ltr".into()),
        ("text.normalization", "source".into()),
    ]
    .map(|(a, b)| (a.to_string(), b))
    .to_vec()
}

/// Paragraphs the transcription puts in the chapter before theirs, where
/// pages are missing from the scan: (book, the division's chapter, the
/// first such verse, their chapter).
const MOVED: &[(&str, u32, u32, u32)] = &[
    // Leviticus 10:12 to 11:24 are missing (A55363 "2+ pages missing"); 11:25–47 follow in chapter 10's division
    ("Lev", 10, 25, 11),
];

/// A chapter's number from its printed heading: `CHAP. XII.`, `PSAL. XLV.`.
pub(crate) fn chapter_head(s: &str) -> Option<usize> {
    let mut w = s.split_whitespace();
    let first = w.next()?.trim_end_matches('.').to_ascii_uppercase();
    if !matches!(first.as_str(), "CHAP" | "CHAPTER" | "PSAL" | "PSALM") {
        return None;
    }
    let r = w.next()?.trim_end_matches(['.', ',']);
    if r.is_empty() || !r.chars().all(|c| "IVXLC".contains(c)) {
        return None;
    }
    let v = |c: char| -> i64 {
        match c {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            _ => 100,
        }
    };
    let cs: Vec<i64> = r.chars().map(v).collect();
    let n: i64 = cs.iter().enumerate().map(|(i, c)| if cs.get(i + 1).is_some_and(|d| d > c) { -c } else { *c }).sum();
    usize::try_from(n).ok().filter(|n| *n > 0)
}

/// The books of each volume, in order.
pub const VOLUMES: [&[&str]; 2] = [
    &["Gen", "Exod", "Lev", "Num", "Deut", "Josh", "Judg", "Ruth", "1Sam", "2Sam", "1Kgs", "2Kgs", "1Chr", "2Chr", "Ezra", "Neh", "Esth", "Job", "Ps", "Prov", "Eccl", "Song", "Isa"],
    &[
        "Jer", "Lam", "Ezek", "Dan", "Hos", "Joel", "Amos", "Obad", "Jonah", "Mic", "Nah", "Hab", "Zeph", "Hag", "Zech", "Mal", "Matt", "Mark", "Luke", "John", "Acts", "Rom", "1Cor", "2Cor", "Gal", "Eph", "Phil", "Col", "1Thess", "2Thess", "1Tim",
        "2Tim", "Titus", "Phlm", "Heb", "Jas", "1Pet", "2Pet", "1John", "2John", "3John", "Jude", "Rev",
    ],
];

// ----------------------------------------------------------------------
// Text as read

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Look {
    pub(crate) i: bool,
    pub(crate) sup: bool,
    pub(crate) lat: bool,
    /// Bold: the words a note explains (Trapp's).
    pub(crate) b: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Piece {
    Text(String, Look),
    /// A note in the margin: the KJV's other readings and parallels.
    Margin(Vec<Piece>),
    /// An annotation, by its letter.
    Bottom(String, Vec<Piece>),
    Par,
    Line,
    /// A printed page begins (its number as printed).
    Page(String),
    /// A table (a book's: Flavel's braces), its rows and cells (with the
    /// columns and rows a cell spans, `2`, `1x3`, when more than one), and
    /// its end.
    Table,
    Row,
    Cell(Option<String>),
    EndTable,
}

pub(crate) fn plain(pieces: &[Piece]) -> String {
    let mut s = String::new();
    for p in pieces {
        if let Piece::Text(t, _) = p {
            s.push_str(t);
        }
    }
    s
}

pub(crate) fn check_attrs(e: &El, allowed: &[&str]) -> Result<()> {
    for (k, v) in &e.attrs {
        if !allowed.contains(&k.as_str()) {
            return bad(format!("byte {}: <{}> has the attribute {k}={v:?}, not known yet", e.at, e.name));
        }
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Reader {
    pub(crate) counts: Counts,
    /// The next text's leading space is dropped: a word broken at a line's end.
    join: bool,
    /// Notes with a letter are annotations (Poole's), not the margin's.
    pub(crate) letters: bool,
    /// A book (`tcp_book`): a stroke over a letter kept as printed (a
    /// combining macron: `me̅t`, ment), and the printed sermon numbers the
    /// transcribers mark as milestones in a contents list kept as headings.
    /// Poole's and Trapp's readers leave both out.
    pub(crate) book: bool,
}

impl Reader {
    pub(crate) fn text(&mut self, raw: &str, look: Look, out: &mut Vec<Piece>) {
        count(&mut self.counts, "long s printed as s", raw.matches('ſ').count());
        let raw = raw.replace('ſ', "s");
        // the transcription's round capital V (U), as long s is s
        count(&mut self.counts, "round capitals V printed as U", raw.matches('Ʋ').count());
        let raw = raw.replace('Ʋ', "U");
        let mut s = String::with_capacity(raw.len());
        let mut sp = false;
        for c in raw.chars() {
            if c.is_whitespace() {
                sp = true;
            } else {
                if sp {
                    s.push(' ');
                }
                sp = false;
                s.push(c);
            }
        }
        if sp {
            s.push(' ');
        }
        if self.join {
            s = s.trim_start().to_string();
            if !s.is_empty() {
                self.join = false;
            }
        }
        if s.is_empty() {
            return;
        }
        match out.last_mut() {
            Some(Piece::Text(p, l)) if *l == look => p.push_str(&s),
            _ => out.push(Piece::Text(s, look)),
        }
    }

    /// Inline content into pieces. `note` is set inside a note, where
    /// another note may only be the margin's.
    pub(crate) fn inline(&mut self, e: &El, look: Look, out: &mut Vec<Piece>, note: bool) -> Result<()> {
        for k in &e.kids {
            let c = match k {
                Node::Text(t) => {
                    self.text(t, look, out);
                    continue;
                }
                Node::El(c) => c,
            };
            match c.name.as_str() {
                "hi" => {
                    check_attrs(c, &["rend"])?;
                    let l = match c.attr("rend") {
                        None => Look { i: true, ..look },
                        Some("sup") => Look { sup: true, ..look },
                        // quotation marks printed down the margin beside a quotation
                        Some("margQuotes") if !self.letters => {
                            count(&mut self.counts, "quotation marks down the margin, left out", 1);
                            look
                        }
                        Some(r) => return bad(format!("byte {}: <hi rend={r:?}> isn't known yet", c.at)),
                    };
                    self.inline(c, l, out, note)?;
                }
                "g" => {
                    check_attrs(c, &["ref"])?;
                    match c.attr("ref") {
                        Some("char:EOLhyphen") => {
                            self.join = true;
                            count(&mut self.counts, "words broken at a line's end, joined", 1);
                        }
                        Some("char:EOLunhyphen") => {
                            self.join = true;
                            count(&mut self.counts, "words broken at a line's end without a hyphen, joined", 1);
                        }
                        // a stroke over a letter, as the transcribers saw it ("Fri̅end")
                        Some("char:cmbAbbrStroke") if self.book => {
                            count(&mut self.counts, "strokes over a letter, kept (a combining macron)", 1);
                            match out.last_mut() {
                                Some(Piece::Text(t, _)) if !t.ends_with(' ') && !t.is_empty() => t.push('\u{304}'),
                                _ => return bad(format!("byte {}: a stroke over no letter", c.at)),
                            }
                        }
                        Some("char:cmbAbbrStroke") => count(&mut self.counts, "strokes over a letter, left out", 1),
                        Some("char:V") => {
                            count(&mut self.counts, "round capitals V printed as U", 1);
                            self.text("U", look, out);
                        }
                        Some("char:leaf") => self.text("❧", look, out),
                        Some("char:punc") => {
                            self.text("▪", look, out);
                            count(&mut self.counts, "punctuation the transcribers couldn't name (▪)", 1);
                        }
                        r => return bad(format!("byte {}: the glyph {r:?} isn't known yet", c.at)),
                    }
                }
                "expan" => {
                    // an abbreviation's mark (<am>) and the letters it stands for (<ex>)
                    check_attrs(c, &[])?;
                    for x in c.els() {
                        check_attrs(x, &[])?;
                        match x.name.as_str() {
                            "am" => count(&mut self.counts, "abbreviation marks, written out", 1),
                            "ex" => self.inline(x, look, out, note)?,
                            other => return bad(format!("byte {}: <{other}> in <expan>", x.at)),
                        }
                    }
                }
                "gap" => {
                    check_attrs(c, &["reason", "resp", "extent"])?;
                    let desc = c.els().find(|d| d.name == "desc").map(|d| d.plain()).unwrap_or_default();
                    let desc = desc.trim();
                    match (c.attr("reason"), desc) {
                        (Some("illegible" | "illegible: missing"), d) if !d.is_empty() && d.chars().all(|ch| ch == '•') => {
                            count(&mut self.counts, "letters the transcribers couldn't read (•)", d.chars().count());
                            self.text(d, look, out);
                        }
                        (Some("illegible"), "•…") => {
                            count(&mut self.counts, "one or more letters the transcribers couldn't read (•…)", 1);
                            self.text("•…", look, out);
                        }
                        (Some("illegible"), "〈◊〉" | "〈…〉") | (Some("illegible: faint"), "〈…〉") => {
                            count(&mut self.counts, "words the transcribers couldn't read (〈…〉)", 1);
                            self.text("〈…〉", look, out);
                        }
                        (Some("illegible"), "〈1 paragraph〉") => {
                            count(&mut self.counts, "paragraphs the transcribers couldn't read (〈a paragraph unread〉)", 1);
                            self.text("〈a paragraph unread〉", Look { i: false, ..look }, out);
                        }
                        (Some("foreign"), "〈 in non-Latin alphabet 〉") => {
                            count(&mut self.counts, "words in Greek or Hebrew the transcribers left out (〈in Greek or Hebrew〉)", 1);
                            self.text("〈in Greek or Hebrew〉", Look { i: false, ..look }, out);
                        }
                        (Some("missing"), "〈2… pages missing〉") => {
                            count(&mut self.counts, "pages missing from the scan the transcribers read (〈two or more pages missing〉)", 1);
                            self.text(" 〈two or more pages missing〉 ", Look::default(), out);
                        }
                        (Some("duplicate"), "〈1 page duplicate〉") => count(&mut self.counts, "the scan's duplicate pages, left out", 1),
                        (Some(r), d) if !self.letters && r.starts_with("illegible") && !d.is_empty() && d.chars().all(|ch| ch == '•') => {
                            count(&mut self.counts, "letters the transcribers couldn't read (•)", d.chars().count());
                            self.text(d, look, out);
                        }
                        (Some(r), d) if !self.letters && r.starts_with("illegible") && d.starts_with('〈') && d.ends_with('〉') && d.chars().filter(|ch| *ch == '◊').count() + 2 == d.chars().count() => {
                            let n = d.chars().count() - 2;
                            count(&mut self.counts, "words the transcribers couldn't read (〈…〉)", n);
                            self.text(&vec!["〈…〉"; n].join(" "), look, out);
                        }
                        (Some("illegible"), d) if !self.letters && d.starts_with('〈') && d.ends_with(" words〉") => {
                            let n: usize = d.trim_start_matches('〈').trim_end_matches(" words〉").parse().map_err(|_| Error::Invalid(format!("byte {}: a gap {d:?}", c.at)))?;
                            count(&mut self.counts, "words the transcribers couldn't read (〈…〉)", n);
                            self.text(&format!("〈{n} words unread〉"), Look { i: false, ..look }, out);
                        }
                        (Some(r), "〈1 line〉") if !self.letters && r.starts_with("illegible") => {
                            count(&mut self.counts, "lines the transcribers couldn't read (〈a line unread〉)", 1);
                            self.text("〈a line unread〉", Look { i: false, ..look }, out);
                        }
                        (Some("missing"), "〈2 pages missing〉") if !self.letters => {
                            count(&mut self.counts, "pages missing from the scan the transcribers read (〈two pages missing〉)", 1);
                            self.text(" 〈two pages missing〉 ", Look::default(), out);
                        }
                        (Some("blank"), "_____") if !self.letters => {
                            count(&mut self.counts, "blanks the printer left (_____)", 1);
                            self.text("_____", look, out);
                        }
                        // the books' (tcp_book): letters, then more unread
                        (Some(r), d) if self.book && r.starts_with("illegible") && d.ends_with('…') && d.len() > '…'.len_utf8() && d.trim_end_matches('…').chars().all(|ch| ch == '•') => {
                            count(&mut self.counts, "one or more letters the transcribers couldn't read (•…)", 1);
                            self.text(d, look, out);
                        }
                        // words, then more unread
                        (Some(r), d) if self.book && r.starts_with("illegible") && d.starts_with('〈') && d.ends_with("…〉") && d.chars().filter(|ch| *ch == '◊').count() + 3 == d.chars().count() => {
                            let n = d.chars().count() - 3;
                            count(&mut self.counts, "words the transcribers couldn't read (〈…〉)", n);
                            self.text(&(vec!["〈…〉"; n].join(" ") + " …"), look, out);
                        }
                        (Some(r), "〈…〉") if self.book && r.starts_with("illegible") => {
                            count(&mut self.counts, "words the transcribers couldn't read (〈…〉)", 1);
                            self.text("〈…〉", look, out);
                        }
                        (Some("missing"), d) if self.book && d.ends_with(" missing〉") => {
                            let said = match d {
                                "〈1 page missing〉" => "a page missing",
                                "〈1… pages missing〉" => "one or more pages missing",
                                "〈2 pages missing〉" => "two pages missing",
                                "〈2… pages missing〉" => "two or more pages missing",
                                "〈3 pages missing〉" => "three pages missing",
                                "〈4 pages missing〉" => "four pages missing",
                                _ => return bad(format!("byte {}: a gap (missing, {d:?}) isn't known yet", c.at)),
                            };
                            count(&mut self.counts, &format!("pages missing from the scan the transcribers read (〈{said}〉)"), 1);
                            self.text(&format!(" 〈{said}〉 "), Look::default(), out);
                        }
                        (r, d) => return bad(format!("byte {}: a gap ({r:?}, {d:?}) isn't known yet", c.at)),
                    }
                }
                "note" => {
                    check_attrs(c, &["n", "place", "rend"])?;
                    match (c.attr("rend"), c.attr("place")) {
                        (None, _) => {}
                        // written between the lines (Owen's references, A53715)
                        (Some("inter"), None) if !self.letters => count(&mut self.counts, "notes between the lines, as the margin's", 1),
                        (r, pl) => return bad(format!("byte {}: a note rend={r:?} place={pl:?} isn't known yet", c.at)),
                    }
                    let join = std::mem::replace(&mut self.join, false);
                    let mut p = Vec::new();
                    self.inline(c, Look::default(), &mut p, true)?;
                    self.join = join;
                    // an annotation's letter, as printed without the stop the transcribers kept
                    let n = c.attr("n").unwrap_or("");
                    let letter = n.trim_end_matches(['.', ',', ';', ':']);
                    let lettered = self.letters && !letter.is_empty() && letter.chars().all(|ch| ch.is_ascii_alphabetic());
                    match c.attr("place") {
                        // (a note with no place is the margin's too: A63067 has eight)
                        Some("margin" | "bottom") | None if !self.letters => {
                            // a note keyed inside another (the transcription's): it follows it
                            let inner: Vec<Piece> = p.iter().filter(|x| matches!(x, Piece::Margin(_))).cloned().collect();
                            p.retain(|x| !matches!(x, Piece::Margin(_)));
                            count(&mut self.counts, "notes in the margin (footnotes)", 1);
                            out.push(Piece::Margin(p));
                            count(&mut self.counts, "notes inside a note (put after it)", inner.len());
                            out.extend(inner);
                        }
                        Some("margin") if !lettered => {
                            if p.iter().any(|x| matches!(x, Piece::Margin(_) | Piece::Bottom(..))) {
                                return bad(format!("byte {}: a note inside a note in the margin", c.at));
                            }
                            count(&mut self.counts, "notes in the margin (footnotes)", 1);
                            out.push(Piece::Margin(p));
                        }
                        Some("margin" | "bottom") => {
                            if c.attr("place") == Some("margin") {
                                count(&mut self.counts, "annotations by a letter printed in the margin", 1);
                            }
                            if note {
                                count(&mut self.counts, "annotations inside an annotation (written after it)", 1);
                            }
                            count(&mut self.counts, "annotations", 1);
                            out.push(Piece::Bottom(if lettered { letter.to_string() } else { n.to_string() }, p));
                        }
                        other => return bad(format!("byte {}: a note placed {other:?}", c.at)),
                    }
                }
                "p" if note => {
                    // numbered paragraphs of a long note (the number is printed too)
                    check_attrs(c, &["n"])?;
                    out.push(Piece::Par);
                    self.inline(c, look, out, note)?;
                }
                "list" => {
                    check_attrs(c, &[])?;
                    for it in c.els() {
                        if it.name == "pb" && !self.letters {
                            self.inline(&El { name: "x".into(), attrs: vec![], kids: vec![Node::El(it.clone())], at: it.at }, look, out, note)?;
                            continue;
                        }
                        // the printed number of the sermon the items after it are in (a book's contents)
                        if self.book && it.name == "milestone" && it.attr("type") == Some("tcpmilestone") && it.attr("unit").is_some_and(|u| u != "unspecified") {
                            check_attrs(it, &["type", "n", "unit"])?;
                            count(&mut self.counts, "the transcribers' milestones in a list, as headings", 1);
                            out.push(Piece::Line);
                            self.text(&format!("{} {}", it.attr("unit").unwrap_or(""), it.attr("n").unwrap_or("")), Look { i: false, ..look }, out);
                            continue;
                        }
                        if self.book && it.name == "gap" {
                            self.inline(&El { name: "x".into(), attrs: vec![], kids: vec![Node::El(it.clone())], at: it.at }, look, out, note)?;
                            continue;
                        }
                        if !(it.name == "item" || (!self.letters && matches!(it.name.as_str(), "label" | "head"))) {
                            return bad(format!("byte {}: <{}> in a list", it.at, it.name));
                        }
                        check_attrs(it, if self.book { &["type", "n"] } else { &[] })?;
                        out.push(Piece::Line);
                        self.inline(it, look, out, note)?;
                    }
                    out.push(Piece::Line);
                    count(&mut self.counts, "lists, kept as lines", 1);
                }
                "q" => {
                    check_attrs(c, &[])?;
                    count(&mut self.counts, "quotations", 1);
                    self.inline(c, look, out, note)?;
                }
                "figure" => {
                    check_attrs(c, &[])?;
                    count(&mut self.counts, "pictures, not in the transcription (their captions kept)", 1);
                    for x in c.els() {
                        if x.name == "figDesc" && !self.letters {
                            // the transcribers' description of the picture
                            check_attrs(x, &[])?;
                            out.push(Piece::Par);
                            self.text("[A picture: ", Look::default(), out);
                            self.inline(x, Look::default(), out, note)?;
                            self.text("]", Look::default(), out);
                            continue;
                        }
                        if self.book && x.name != "head" {
                            // a book's engraved title page or portrait: the words on it
                            self.inline(&El { name: "x".into(), attrs: vec![], kids: vec![Node::El(x.clone())], at: x.at }, look, out, note)?;
                            continue;
                        }
                        if x.name != "head" {
                            return bad(format!("byte {}: <{}> in a figure", x.at, x.name));
                        }
                        check_attrs(x, if self.book { &["type"] } else { &[] })?;
                        out.push(Piece::Par);
                        self.inline(x, look, out, note)?;
                    }
                }
                "pb" => {
                    check_attrs(c, &["facs", "rendition", "n"])?;
                    match c.attr("n") {
                        // the printed page's number
                        Some(n) if c.attr("rendition").is_none() => {
                            count(&mut self.counts, "printed page numbers", 1);
                            out.push(Piece::Page(n.to_string()));
                        }
                        Some(_) => count(&mut self.counts, "page numbers the transcribers added, left out", 1),
                        None if c.attr("rendition").is_none() => count(&mut self.counts, "page breaks (the transcription gives no printed page numbers)", 1),
                        None => {}
                    }
                }
                "abbr" => {
                    check_attrs(c, &[])?;
                    self.inline(c, look, out, note)?;
                }
                // a large first letter, and the transcribers' markers of a paragraph's numbering
                "seg" | "label" | "bibl" | "date" if !self.letters => {
                    check_attrs(c, &["rend", "type"])?;
                    if c.attr("rend") == Some("decorInit") {
                        count(&mut self.counts, "large first letters (kept as letters)", 1);
                    }
                    self.inline(c, look, out, note)?;
                }
                "p" | "l" | "salute" | "signed" | "dateline" | "opener" | "closer" | "head" if !self.letters => {
                    check_attrs(c, &["n", "type"])?;
                    out.push(if c.name == "p" { Piece::Par } else { Piece::Line });
                    self.inline(c, look, out, note)?;
                }
                "lg" if !self.letters => {
                    check_attrs(c, &[])?;
                    self.inline(c, look, out, note)?;
                    out.push(Piece::Line);
                }
                "milestone" if !self.letters => {
                    check_attrs(c, &["n", "type", "unit"])?;
                    count(&mut self.counts, "the transcribers' milestones, left out", 1);
                }
                // a book's (tcp_book): a text set inside a paragraph (a letter,
                // Owen's rules), its paragraphs as paragraphs
                "floatingText" | "body" | "div" | "front" | "back" if self.book => {
                    check_attrs(c, &["type", "n", "lang"])?;
                    if c.name == "floatingText" {
                        count(&mut self.counts, "texts set inside a paragraph, as paragraphs", 1);
                    }
                    self.inline(c, look, out, note)?;
                    out.push(Piece::Par);
                }
                "table" if self.book => {
                    check_attrs(c, &[])?;
                    count(&mut self.counts, "tables", 1);
                    out.push(Piece::Table);
                    for r in c.els() {
                        if r.name != "row" {
                            return bad(format!("byte {}: <{}> in a table", r.at, r.name));
                        }
                        check_attrs(r, &[])?;
                        out.push(Piece::Row);
                        for x in r.els() {
                            if x.name != "cell" {
                                return bad(format!("byte {}: <{}> in a table's row", x.at, x.name));
                            }
                            check_attrs(x, &["rows", "cols"])?;
                            let n = |a: &str| -> Result<u32> {
                                match x.attr(a) {
                                    None => Ok(1),
                                    Some(v) => v.trim().parse::<u32>().ok().filter(|n| (1..=100).contains(n)).ok_or_else(|| Error::Invalid(format!("byte {}: a cell's {a}={v:?}", x.at))),
                                }
                            };
                            let span = match (n("cols")?, n("rows")?) {
                                (1, 1) => None,
                                (c, 1) => Some(c.to_string()),
                                (c, r) => Some(format!("{c}x{r}")),
                            };
                            out.push(Piece::Cell(span));
                            let join = std::mem::replace(&mut self.join, false);
                            self.inline(x, look, out, note)?;
                            self.join = join;
                        }
                    }
                    out.push(Piece::EndTable);
                }
                // words the transcribers weren't sure of, kept
                "unclear" if self.book => {
                    check_attrs(c, &[])?;
                    count(&mut self.counts, "words the transcribers weren't sure of, kept", 1);
                    self.inline(c, look, out, note)?;
                }
                "byline" | "trailer" | "argument" if self.book => {
                    check_attrs(c, &["n", "type"])?;
                    out.push(Piece::Par);
                    self.inline(c, look, out, note)?;
                }
                other => return bad(format!("byte {}: <{other}> inside text isn't known yet", c.at)),
            }
        }
        Ok(())
    }

    pub(crate) fn pieces(&mut self, e: &El, look: Look) -> Result<Vec<Piece>> {
        let mut out = Vec::new();
        self.join = false;
        self.inline(e, look, &mut out, false)?;
        Ok(out)
    }
}

// ----------------------------------------------------------------------
// Entries as read

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Heading,
    /// The KJV's text, with the annotations on it.
    Passage,
    Plain,
    Line,
}

#[derive(Debug, Clone)]
pub(crate) struct Par {
    pub(crate) kind: Kind,
    pub(crate) pieces: Vec<Piece>,
}

#[derive(Debug, Clone)]
pub(crate) struct Raw {
    pub(crate) passage: Option<String>,
    pub(crate) label: String,
    pub(crate) pars: Vec<Par>,
}

impl Raw {
    pub(crate) fn key(&self) -> &str {
        self.passage.as_deref().unwrap_or(&self.label)
    }
}

/// Words of a verse for comparing it with others: search forms of more
/// than three letters, u/v and i/j as one, by their first six letters.
pub(crate) fn bag(s: &str) -> HashMap<String, i64> {
    let mut b = HashMap::new();
    for w in s.split(|c: char| c.is_whitespace() || c == '-' || c == '—') {
        let w: String = latin_norm(w).chars().map(|c| match c {
            'v' => 'u',
            'j' => 'i',
            c => c,
        }).collect();
        // the first six letters: "Amramite" and "Amramites" are one word
        if w.chars().count() > 3 && w.chars().all(|c| c.is_ascii_alphabetic()) {
            *b.entry(w.chars().take(6).collect()).or_default() += 1;
        }
    }
    b
}

pub(crate) fn fit(x: &HashMap<String, i64>, y: &HashMap<String, i64>) -> f64 {
    let size = |b: &HashMap<String, i64>| b.values().sum::<i64>();
    x.iter().map(|(w, n)| *n.min(y.get(w).unwrap_or(&0))).sum::<i64>() as f64 / size(x).max(size(y)).max(1) as f64
}

/// Take a verse number printed before the text (`2.`, `13,`, `¶ 21`).
fn take_number(pieces: &mut [Piece]) -> Option<u32> {
    let Some(Piece::Text(t, _)) = pieces.iter_mut().find(|p| matches!(p, Piece::Text(..))) else { return None };
    let s = t.trim_start();
    let (pil, rest) = match s.strip_prefix('¶') {
        Some(r) => (true, r.trim_start()),
        None => (false, s),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let after = &rest[digits.len()..];
    let after = after.strip_prefix(['.', ',', ':']).unwrap_or(after);
    if !(after.is_empty() || after.starts_with(' ')) {
        return None;
    }
    let n = digits.parse().ok()?;
    *t = format!("{}{}", if pil { "¶ " } else { "" }, after.trim_start());
    Some(n)
}

struct Book<'a> {
    osis: &'static str,
    kjv: &'a HashMap<String, String>,
    raws: Vec<Raw>,
}

pub struct Poole {
    pub entries: Vec<Entry>,
    pub counts: Counts,
    /// Everything wrong; any fails the import.
    pub problems: Vec<String>,
    /// What the transcription lacks: chapters and verses with no paragraph.
    pub missing: Vec<String>,
    /// Paragraphs placed by their text, not their number.
    pub placed: Vec<String>,
    /// Each entry's text as read, after corrections, for finding what other
    /// printings fill: (entry, where, the text pieces joined by `¦`).
    pub dump: Vec<(String, String, String)>,
}

struct Out<'a> {
    rd: Reader,
    kjv: &'a HashMap<String, String>,
    raws: Vec<Raw>,
    problems: Vec<String>,
    missing: Vec<String>,
    /// Paragraphs placed by their text, not their number.
    placed: Vec<String>,
}

impl Out<'_> {
    fn front(&mut self, d: &El, label: String) -> Result<()> {
        let mut raw = Raw { passage: None, label, pars: Vec::new() };
        self.blocks(d, &mut raw.pars)?;
        self.raws.push(raw);
        Ok(())
    }

    /// Headings, paragraphs and the like, in order.
    fn blocks(&mut self, d: &El, pars: &mut Vec<Par>) -> Result<()> {
        for c in d.els() {
            match c.name.as_str() {
                "head" => {
                    check_attrs(c, &[])?;
                    let p = self.rd.pieces(c, Look::default())?;
                    pars.push(Par { kind: Kind::Heading, pieces: p });
                }
                "p" | "trailer" | "closer" | "bibl" => {
                    check_attrs(c, &["n"])?;
                    let p = self.rd.pieces(c, Look::default())?;
                    let kind = if c.name == "bibl" { Kind::Line } else { Kind::Plain };
                    pars.push(Par { kind, pieces: p });
                }
                "l" => {
                    check_attrs(c, &[])?;
                    let p = self.rd.pieces(c, Look::default())?;
                    pars.push(Par { kind: Kind::Line, pieces: p });
                }
                "argument" | "q" => {
                    check_attrs(c, &[])?;
                    self.blocks(c, pars)?;
                }
                "figure" => {
                    check_attrs(c, &[])?;
                    count(&mut self.rd.counts, "pictures, not in the transcription (their captions kept)", 1);
                    for x in c.els() {
                        check_attrs(x, &[])?;
                        // the portrait's caption is in Latin
                        let p = self.rd.pieces(x, Look { lat: true, ..Look::default() })?;
                        pars.push(Par { kind: Kind::Plain, pieces: p });
                    }
                }
                "pb" => {
                    let mut x = Vec::new();
                    self.rd.inline(&El { name: "x".into(), attrs: vec![], kids: vec![Node::El(c.clone())], at: c.at }, Look::default(), &mut x, false)?;
                }
                other => return bad(format!("byte {}: <{other}> in a division of front matter isn't known yet", c.at)),
            }
        }
        Ok(())
    }

    fn book(&mut self, d: &El, osis: &'static str) -> Result<()> {
        let mut bk = Book { osis, kjv: self.kjv, raws: Vec::new() };
        let mut intro = Raw { passage: Some(osis.to_string()), label: String::new(), pars: Vec::new() };
        let mut chapters: usize = 0;
        // a book of one chapter has its verses in the book itself: they are
        // read as a chapter (its closing lines stay the book's)
        let kids: Vec<&El> = d.els().collect();
        let first_p = kids.iter().position(|c| c.name == "p");
        let one: El;
        let mut items: Vec<&El> = kids.clone();
        if let Some(i) = first_p {
            let end = kids.iter().rposition(|c| !matches!(c.name.as_str(), "trailer" | "closer")).map_or(kids.len(), |x| x + 1);
            one = El { name: "div".into(), attrs: vec![("n".into(), "1".into()), ("type".into(), "chapter".into())], kids: kids[i..end].iter().map(|c| Node::El((*c).clone())).collect(), at: kids[i].at };
            items = kids[..i].to_vec();
            items.push(&one);
            items.extend(&kids[end..]);
            count(&mut self.rd.counts, "books of one chapter, their verses read as a chapter", 1);
        }
        for c in items {
            match (c.name.as_str(), c.attr("type")) {
                ("head", _) | ("argument", _) => {
                    let mut ps = Vec::new();
                    self.blocks(&El { name: "x".into(), attrs: vec![], kids: vec![Node::El(c.clone())], at: c.at }, &mut ps)?;
                    intro.pars.extend(ps);
                }
                ("pb", _) => self.blocks(&El { name: "x".into(), attrs: vec![], kids: vec![Node::El(c.clone())], at: c.at }, &mut Vec::new())?,
                // Revelation's preface, before its chapters
                ("div", Some("preface")) if chapters == 0 => {
                    check_attrs(c, &["type"])?;
                    self.blocks(c, &mut intro.pars)?;
                }
                ("div", Some("chapter" | "Psalm")) => {
                    check_attrs(c, &["n", "type"])?;
                    // a chapter's number: its printed heading's (CHAP. XII.) or the
                    // transcribers' n, whichever goes on from the chapter before
                    let prev = chapters;
                    let head_n = c.els().find(|h| h.name == "head").and_then(|h| chapter_head(&h.plain()));
                    let n_attr: Option<usize> = c.attr("n").and_then(|n| n.parse().ok());
                    let n = if head_n == Some(prev + 1) || n_attr == Some(prev + 1) {
                        prev + 1
                    } else if self.reads_as(c, osis, prev + 1) >= 0.5 && self.reads_as(c, osis, prev + 1) > self.reads_as(c, osis, head_n.or(n_attr).unwrap_or(0)) {
                        // misnumbered in the printing (Psalm 45 is headed PSAL. LXV.) or the transcription
                        count(&mut self.rd.counts, "chapters misnumbered in the printing or the transcription, placed by their text", 1);
                        self.placed.push(format!("{osis}: the chapter headed {head_n:?}, numbered {n_attr:?}, is chapter {}", prev + 1));
                        prev + 1
                    } else if let Some(h) = head_n.filter(|h| *h > prev) {
                        h
                    } else if let Some(a) = n_attr.filter(|a| *a > prev) {
                        a
                    } else {
                        return bad(format!("byte {}: {osis}: a chapter after {prev} headed {head_n:?}, numbered {n_attr:?}", c.at));
                    };
                    if head_n.is_some() && n_attr.is_some() && head_n != n_attr {
                        count(&mut self.rd.counts, "chapters the transcribers numbered otherwise than their printed heading (the heading followed)", 1);
                    }
                    if n > prev + 1 {
                        self.missing.push(format!("{osis}: chapters {}–{} (pages missing from the scan)", prev + 1, n - 1));
                    }
                    chapters = n;
                    if prev == 0 {
                        bk.raws.push(std::mem::replace(&mut intro, Raw { passage: None, label: String::new(), pars: Vec::new() }));
                    }
                    // a chapter's last verses in the division of the chapter before
                    // (the pages between are missing from the scan)
                    match MOVED.iter().find(|m| m.0 == osis && m.1 as usize == n) {
                        Some(&(_, _, from, to)) => {
                            let at = c.els().position(|x| x.name == "p" && x.attr("n").and_then(|v| v.parse::<u32>().ok()).is_some_and(|v| v >= from)).ok_or_else(|| Error::Invalid(format!("{osis}.{n}: no verse {from} to move")))?;
                            let kids: Vec<Node> = c.els().map(|x| Node::El(x.clone())).collect();
                            let before = El { kids: kids[..at].to_vec(), ..c.clone() };
                            let after = El { name: "div".into(), attrs: vec![("n".into(), to.to_string()), ("type".into(), "chapter".into())], kids: kids[at..].to_vec(), at: c.at };
                            self.chapter(&mut bk, &before, n as u32)?;
                            count(&mut self.rd.counts, "verses in the division of the chapter before theirs (pages missing between), moved", kids.len() - at);
                            chapters = to as usize;
                            self.chapter(&mut bk, &after, to)?;
                        }
                        None => self.chapter(&mut bk, c, n as u32)?,
                    }
                }
                ("trailer" | "closer", _) => {
                    check_attrs(c, &[])?;
                    let p = self.rd.pieces(c, Look::default())?;
                    count(&mut self.rd.counts, "closing lines (with the last entry)", 1);
                    match bk.raws.last_mut() {
                        Some(r) => r.pars.push(Par { kind: Kind::Plain, pieces: p }),
                        None => return bad(format!("{osis}: a closing line before the chapters")),
                    }
                }
                (other, t) => return bad(format!("byte {}: <{other} type={t:?}> in a book isn't known yet", c.at)),
            }
        }
        let want = sheaf_refs::v11n::KJV.books().find(|b| b.osis == osis).and_then(|b| sheaf_refs::v11n::KJV.chapters(b)).map_or(0, |c| c.len());
        if chapters != want {
            self.problems.push(format!("{osis}: {chapters} chapters, the KJV has {want}"));
        }
        self.raws.extend(bk.raws.into_iter().filter(|r| !r.pars.is_empty()));
        Ok(())
    }

    /// How well a chapter's first numbered paragraphs read as chapter `ch`'s
    /// verses of the same numbers (0 to 1).
    fn reads_as(&self, d: &El, osis: &str, ch: usize) -> f64 {
        fn text(e: &El, out: &mut String) {
            for k in &e.kids {
                match k {
                    Node::Text(t) => out.push_str(t),
                    Node::El(c) if c.name != "note" => text(c, out),
                    Node::El(_) => {}
                }
            }
        }
        let fits: Vec<f64> = d
            .els()
            .filter(|p| p.name == "p")
            .filter_map(|p| {
                let v = p.attr("n")?;
                let k = self.kjv.get(&format!("{osis}.{ch}.{v}"))?;
                let mut t = String::new();
                text(p, &mut t);
                Some(fit(&bag(&t), &bag(k)))
            })
            .take(5)
            .collect();
        if fits.is_empty() { 0.0 } else { fits.iter().sum::<f64>() / fits.len() as f64 }
    }

    fn chapter(&mut self, bk: &mut Book<'_>, d: &El, ch: u32) -> Result<()> {
        let osis = bk.osis;
        let cid = format!("{osis}.{ch}");
        // the KJV's verses of this chapter, as bags of words
        let mut kjv: Vec<HashMap<String, i64>> = Vec::new();
        while let Some(t) = bk.kjv.get(&format!("{cid}.{}", kjv.len() + 1)) {
            kjv.push(bag(t));
        }
        if kjv.is_empty() {
            return bad(format!("{cid}: not in the KJV given"));
        }
        let mut head = Raw { passage: Some(cid.clone()), label: String::new(), pars: Vec::new() };
        let mut heads = 0;
        let mut verses: Vec<Raw> = Vec::new();
        let mut last = 0u32;
        let mut heading: Vec<Par> = Vec::new();
        // a chapter's own items, and a part's (Psalm 119's letters) after their heading
        let mut items: Vec<(&El, bool)> = Vec::new();
        for c in d.els() {
            if c.name == "div" {
                check_attrs(c, &["type"])?;
                if c.attr("type") != Some("part") {
                    return bad(format!("byte {}: <div type={:?}> in a chapter", c.at, c.attr("type")));
                }
                for x in c.els() {
                    items.push((x, true));
                }
            } else {
                items.push((c, false));
            }
        }
        let mut subscription = false;
        for (c, in_part) in items {
            match c.name.as_str() {
                "head" if in_part => {
                    check_attrs(c, &[])?;
                    let p = self.rd.pieces(c, Look::default())?;
                    if plain(&p).trim_start().starts_with('¶') {
                        // a KJV subscription (Romans, …), with the annotation on it
                        subscription = true;
                        count(&mut self.rd.counts, "subscriptions to epistles (with the last verse)", 1);
                        match verses.last_mut() {
                            Some(v) => v.pars.push(Par { kind: Kind::Passage, pieces: p }),
                            None => return bad(format!("{cid}: a subscription before the verses")),
                        }
                    } else {
                        heading.push(Par { kind: Kind::Heading, pieces: p });
                    }
                }
                "head" => {
                    check_attrs(c, &[])?;
                    heads += 1;
                    let p = self.rd.pieces(c, Look::default())?;
                    // the first head is CHAP. I. or PSAL. I.; more are a psalm's title
                    let kind = if heads == 1 { Kind::Heading } else { Kind::Passage };
                    head.pars.push(Par { kind, pieces: p });
                }
                "argument" => {
                    check_attrs(c, &[])?;
                    self.blocks(c, &mut head.pars)?;
                }
                "note" => {
                    // the chapter's own note, outside its verses
                    check_attrs(c, &["n", "place"])?;
                    let p = self.rd.pieces(c, Look::default())?;
                    count(&mut self.rd.counts, "notes on a whole chapter", 1);
                    head.pars.push(Par { kind: Kind::Plain, pieces: p });
                }
                "pb" | "gap" => {
                    let mut x = Vec::new();
                    self.rd.inline(&El { name: "x".into(), attrs: vec![], kids: vec![Node::El(c.clone())], at: c.at }, Look::default(), &mut x, false)?;
                    if !x.is_empty() {
                        return bad(format!("byte {}: a gap between paragraphs that isn't a duplicate page", c.at));
                    }
                }
                "closer" | "trailer" => {
                    check_attrs(c, &[])?;
                    let p = self.rd.pieces(c, Look::default())?;
                    count(&mut self.rd.counts, "closing lines (with the last entry)", 1);
                    verses.last_mut().ok_or_else(|| Error::Invalid(format!("{cid}: a closing line before the verses")))?.pars.push(Par { kind: Kind::Plain, pieces: p });
                }
                "p" if subscription => {
                    check_attrs(c, &[])?;
                    let p = self.rd.pieces(c, Look::default())?;
                    verses.last_mut().expect("a subscription follows a verse").pars.push(Par { kind: Kind::Plain, pieces: p });
                }
                "p" => {
                    check_attrs(c, &["n"])?;
                    let mut p = self.rd.pieces(c, Look::default())?;
                    let printed = take_number(&mut p);
                    let n: Option<u32> = match c.attr("n") {
                        Some(n) => Some(n.parse().map_err(|_| Error::Invalid(format!("{cid}: a paragraph numbered {n:?}")))?),
                        None => None,
                    };
                    if let (Some(a), Some(b)) = (n, printed)
                        && a != b
                    {
                        self.problems.push(format!("{cid}: a paragraph numbered {a} printed {b}"));
                    }
                    let b = bag(&plain(&p));
                    let fits: Vec<f64> = kjv.iter().map(|k| fit(&b, k)).collect();
                    let best = (0..fits.len()).max_by(|x, y| fits[*x].total_cmp(&fits[*y])).map_or(0, |i| i as u32 + 1);
                    let bestfit = fits[best as usize - 1];
                    let v = match n.or(printed) {
                        Some(v) => {
                            let own = fits.get(v as usize - 1).copied().unwrap_or(-1.0);
                            if bestfit >= 0.6 && own <= 0.3 && best > last {
                                // the transcription's number is wrong (or the printer's): the text says which verse
                                count(&mut self.rd.counts, "paragraphs numbered as another verse than they are, placed by their text", 1);
                                self.placed.push(format!("{cid}.{v} is {cid}.{best} ({bestfit:.2} against {own:.2})"));
                                Some(best)
                            } else {
                                if own < 0.0 {
                                    self.problems.push(format!("{cid}.{v}: the KJV has no such verse"));
                                } else if bestfit > own + 0.15 {
                                    self.problems.push(format!("{cid}.{v}: reads like verse {best} ({bestfit:.2} against {own:.2}): {}", short(&plain(&p))));
                                } else if own < 0.2 && b.values().sum::<i64>() >= 3 {
                                    self.problems.push(format!("{cid}.{v}: reads like no verse of the chapter ({own:.2}): {}", short(&plain(&p))));
                                }
                                Some(v)
                            }
                        }
                        None if bestfit >= 0.35 => {
                            count(&mut self.rd.counts, "paragraphs without a verse number, placed by their text (most are a chapter's first verse)", 1);
                            Some(best)
                        }
                        None => None,
                    };
                    match v {
                        Some(v) => {
                            if v <= last {
                                if v == last {
                                    // a verse's paragraph broken in two (a page missing between)
                                    count(&mut self.rd.counts, "a verse's text in two paragraphs", 1);
                                    verses.last_mut().expect("there is a last verse").pars.push(Par { kind: Kind::Passage, pieces: p });
                                    continue;
                                }
                                self.problems.push(format!("{cid}.{v}: after verse {last}"));
                            } else if v > last + 1 {
                                self.missing.push(format!("{cid}: verses {}–{} before {v}", last + 1, v - 1));
                            }
                            last = v;
                            let mut pars = std::mem::take(&mut heading);
                            pars.push(Par { kind: Kind::Passage, pieces: p });
                            verses.push(Raw { passage: Some(format!("{cid}.{v}")), label: String::new(), pars });
                        }
                        None if verses.is_empty() => {
                            count(&mut self.rd.counts, "paragraphs on a whole chapter, before its verses", 1);
                            head.pars.push(Par { kind: Kind::Plain, pieces: p });
                        }
                        None if last as usize == kjv.len() && !bk.kjv.contains_key(&format!("{osis}.{}.1", ch + 1)) => {
                            // after a book's last verse: the KJV's subscription (1 Corinthians, Hebrews)
                            subscription = true;
                            count(&mut self.rd.counts, "subscriptions to epistles (with the last verse)", 1);
                            verses.last_mut().expect("checked").pars.push(Par { kind: Kind::Passage, pieces: p });
                        }
                        None => {
                            self.problems.push(format!("{cid}: after verse {last}, a paragraph reading like no verse ({bestfit:.2}, best {best}): {}", short(&plain(&p))));
                            verses.last_mut().expect("checked").pars.push(Par { kind: Kind::Plain, pieces: p });
                        }
                    }
                }
                other => return bad(format!("byte {}: <{other}> in a chapter isn't known yet", c.at)),
            }
        }
        if !heading.is_empty() {
            return bad(format!("{cid}: a heading with no verse after it"));
        }
        if (last as usize) < kjv.len() {
            self.missing.push(format!("{cid}: verses {}–{} at the end", last + 1, kjv.len()));
        }
        // a chapter's heading alone (CHAP. I.) says only what the entry's passage says
        if head.pars.iter().all(|p| p.kind == Kind::Heading) {
            count(&mut self.rd.counts, "chapter headings with nothing else (the entry's passage names the chapter)", head.pars.len());
        } else {
            bk.raws.push(head);
        }
        bk.raws.extend(verses);
        Ok(())
    }
}

pub(crate) fn short(s: &str) -> String {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > 90 { format!("{}…", s.chars().take(90).collect::<String>()) } else { s }
}

// ----------------------------------------------------------------------
// Corrections

/// A correction: (entry, the text as read, as printed).
pub type Mend = (String, String, String);

/// Read the corrections' TSV: entry, the text as read, the text as printed.
pub fn read_corrections(text: &str, name: &str) -> Result<Vec<Mend>> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 3 || f.iter().any(|x| x.is_empty()) || f[1] == f[2] {
            return bad(format!("{name}:{}: expected entry, the text as read and as printed", i + 1));
        }
        out.push((f[0].to_string(), f[1].to_string(), f[2].to_string()));
    }
    Ok(out)
}

pub(crate) fn texts_mut<'a>(pieces: &'a mut [Piece], out: &mut Vec<&'a mut String>) {
    for p in pieces {
        match p {
            Piece::Text(t, _) => out.push(t),
            Piece::Margin(x) | Piece::Bottom(_, x) => texts_mut(x, out),
            Piece::Par | Piece::Line | Piece::Page(_) | Piece::Table | Piece::Row | Piece::Cell(_) | Piece::EndTable => {}
        }
    }
}

pub(crate) fn mend(raws: &mut [Raw], mends: &[Mend], counts: &mut Counts, problems: &mut Vec<String>) {
    let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, r) in raws.iter().enumerate() {
        by_key.entry(r.key().to_string()).or_default().push(i);
    }
    let mut used = vec![false; mends.len()];
    for (k, (key, wrong, right)) in mends.iter().enumerate() {
        let Some(at) = by_key.get(key) else {
            problems.push(format!("correction {}: no entry {key}", k + 1));
            continue;
        };
        let mut texts = Vec::new();
        for (i, r) in raws.iter_mut().enumerate() {
            if at.contains(&i) {
                for p in &mut r.pars {
                    texts_mut(&mut p.pieces, &mut texts);
                }
            }
        }
        let n: usize = texts.iter().map(|t| t.matches(wrong.as_str()).count()).sum();
        if n != 1 {
            problems.push(format!("correction {} ({key}): {wrong:?} is there {n} times, not once (within one run of text)", k + 1));
            continue;
        }
        let t = texts.into_iter().find(|t| t.contains(wrong.as_str())).expect("counted");
        *t = t.replacen(wrong.as_str(), right, 1);
        used[k] = true;
    }
    count(counts, "corrections from other printings", used.iter().filter(|u| **u).count());
}

pub(crate) fn dump_of(raws: &[Raw]) -> Vec<(String, String, String)> {
    fn texts(pieces: &[Piece]) -> String {
        pieces.iter().filter_map(|p| if let Piece::Text(t, _) = p { Some(t.as_str()) } else { None }).collect::<Vec<_>>().join("¦")
    }
    let mut out = Vec::new();
    for r in raws {
        for (pi, p) in r.pars.iter().enumerate() {
            out.push((r.key().to_string(), format!("par {pi}"), texts(&p.pieces)));
            let mut notes = Vec::new();
            fn walk<'a>(ps: &'a [Piece], out: &mut Vec<(String, &'a [Piece])>) {
                for p in ps {
                    match p {
                        Piece::Margin(x) => {
                            out.push(("margin".into(), x));
                            walk(x, out);
                        }
                        Piece::Bottom(n, x) => {
                            out.push((format!("note {n}"), x));
                            walk(x, out);
                        }
                        _ => {}
                    }
                }
            }
            walk(&p.pieces, &mut notes);
            for (w, x) in notes {
                out.push((r.key().to_string(), format!("par {pi} {w}"), texts(x)));
            }
        }
    }
    out
}

// ----------------------------------------------------------------------
// Writing

/// Each text piece cut at the references found across them all.
pub(crate) fn linked(texts: &[&str]) -> Vec<Vec<(String, Vec<String>)>> {
    let whole: String = texts.concat();
    let found = sheaf_refs::prose::find(&whole);
    let mut out = Vec::new();
    let mut start = 0;
    for t in texts {
        let mut cuts = vec![0, t.len()];
        for f in &found {
            for x in [f.start, f.end] {
                if x > start && x < start + t.len() {
                    cuts.push(x - start);
                }
            }
        }
        cuts.sort_unstable();
        cuts.dedup();
        out.push(
            cuts.windows(2)
                .map(|w| {
                    let at = start + w[0];
                    (t[w[0]..w[1]].to_string(), found.iter().filter(|f| f.start <= at && at < f.end).map(|f| f.osis.clone()).collect())
                })
                .collect(),
        );
        start += t.len();
    }
    out
}

pub(crate) fn styles(l: Look, bold: bool) -> Vec<&'static str> {
    let mut s = Vec::new();
    if bold || l.b {
        s.push("b");
    }
    if l.i {
        s.push("i");
    }
    if l.sup {
        s.push("sup");
    }
    s
}

/// A note's text with its styles and references marked (SPEC.md §12.3).
pub(crate) fn footnote(pieces: &[Piece], counts: &mut Counts) -> (String, Vec<crate::NoteMark>) {
    let texts: Vec<&str> = pieces.iter().filter_map(|p| if let Piece::Text(t, _) = p { Some(t.as_str()) } else { None }).collect();
    let segs = linked(&texts);
    count(counts, "references in the margin's notes, linked", segs.iter().flatten().filter(|s| !s.1.is_empty()).count());
    let mut nb = NoteBuilder::default();
    let mut ti = 0;
    for p in pieces {
        match p {
            Piece::Text(_, l) => {
                for (s, refs) in &segs[ti] {
                    nb.text(s, &styles(*l, false), refs, l.lat.then_some("lat"));
                }
                ti += 1;
            }
            Piece::Par | Piece::Line => nb.text(" ", &[], &[], None),
            Piece::Page(_) => count(counts, "page breaks inside a note in the margin, left out", 1),
            // a table in a margin's note: its cells as running text
            Piece::Table => count(counts, "tables inside a note in the margin, as running text", 1),
            Piece::Row | Piece::Cell(_) | Piece::EndTable => nb.text(" ", &[], &[], None),
            Piece::Margin(_) | Piece::Bottom(..) => unreachable!("refused when read"),
        }
    }
    nb.finish()
}

/// Emit text pieces: references linked unless it is the Bible's text;
/// annotations' letters as superscripts, their notes collected with the
/// words since the letter before.
pub(crate) fn emit(b: &mut RunBuilder, pieces: &[Piece], block: Option<&'static str>, bible: bool, bold: bool, counts: &mut Counts, notes: &mut Vec<(String, Vec<Piece>, Vec<Piece>)>) {
    let texts: Vec<&str> = pieces.iter().filter_map(|p| if let Piece::Text(t, _) = p { Some(t.as_str()) } else { None }).collect();
    let segs = if bible { texts.iter().map(|t| vec![(t.to_string(), Vec::new())]).collect() } else { linked(&texts) };
    count(counts, "references in the annotations, linked", segs.iter().flatten().filter(|s| !s.1.is_empty()).count());
    let mut lemma: Vec<Piece> = Vec::new();
    let mut ti = 0;
    // margin notes before the paragraph's first word go on that word
    let mut pending: Vec<(String, Vec<crate::NoteMark>)> = Vec::new();
    let mut started = false;
    for p in pieces {
        match p {
            Piece::Text(t, l) => {
                for (s, refs) in &segs[ti] {
                    if l.lat {
                        b.begin_span("lang", "lat");
                    }
                    let st = styles(*l, bold);
                    if !pending.is_empty() && !s.trim().is_empty() {
                        let s = s.trim_start();
                        let cut = s.find(char::is_whitespace).unwrap_or(s.len());
                        b.text(&s[..cut], &st, refs, block);
                        for n in pending.drain(..) {
                            count(counts, "notes in the margin before a paragraph's first word, put on that word", 1);
                            b.footnote_marked(n);
                        }
                        b.text(&s[cut..], &st, refs, block);
                    } else {
                        b.text(s, &st, refs, block);
                    }
                    if l.lat {
                        b.end_span("lang");
                    }
                    started |= !s.trim().is_empty();
                }
                ti += 1;
                lemma.push(Piece::Text(t.clone(), *l));
            }
            Piece::Margin(x) => {
                let n = footnote(x, counts);
                if n.0.is_empty() {
                    count(counts, "notes in the margin with no text, left out", 1);
                } else if started {
                    b.footnote_marked(n);
                } else {
                    pending.push(n);
                }
            }
            Piece::Bottom(n, x) => {
                if !n.is_empty() {
                    b.text(n, &["sup"], &[], block);
                    started = true;
                    for n in pending.drain(..) {
                        count(counts, "notes in the margin before a paragraph's first word, put on that word", 1);
                        b.footnote_marked(n);
                    }
                }
                notes.push((n.clone(), std::mem::take(&mut lemma), x.clone()));
            }
            Piece::Par => {
                b.brk("par");
                lemma.clear();
                started = false;
            }
            Piece::Line => b.brk("line"),
            Piece::Page(n) => b.page(n),
            Piece::Table => {
                b.begin_table();
                lemma.clear();
                started = false;
            }
            Piece::Row => b.row(),
            Piece::Cell(span) => b.cell(false, span.clone()),
            Piece::EndTable => {
                b.end_table();
                started = false;
            }
        }
    }
    if !pending.is_empty() {
        // a paragraph of margin notes alone: they stay, on a mark of their own
        b.text("*", &[], &[], block);
        for n in pending.drain(..) {
            count(counts, "notes in the margin with no word after them, put on a *", 1);
            b.footnote_marked(n);
        }
    }
}

/// The words an annotation explains, cleaned at the edges.
fn lemma_of(pieces: &[Piece]) -> Vec<Piece> {
    let mut out: Vec<Piece> = pieces.to_vec();
    let edge = |c: char| c.is_whitespace() || ",.;:?!".contains(c);
    while let Some(Piece::Text(t, _)) = out.first_mut() {
        let s = t.trim_start_matches(edge).to_string();
        if s.is_empty() {
            out.remove(0);
        } else {
            *t = s;
            break;
        }
    }
    while let Some(Piece::Text(t, _)) = out.last_mut() {
        let s = t.trim_end().to_string();
        if s.is_empty() {
            out.pop();
        } else {
            *t = s;
            break;
        }
    }
    out
}

/// Each annotation in a paragraph of its own: its letter, the words it
/// explains in bold, and its note; one inside it follows it.
fn annotations(b: &mut RunBuilder, notes: Vec<(String, Vec<Piece>, Vec<Piece>)>, counts: &mut Counts) {
    for (n, lemma, body) in notes {
        b.brk("par");
        if !n.is_empty() {
            b.text(&n, &["sup"], &[], None);
            b.text(" ", &[], &[], None);
        }
        let lemma = lemma_of(&lemma);
        if lemma.is_empty() {
            count(counts, "annotations with no words before their letter", 1);
        } else {
            emit(b, &lemma, None, true, true, counts, &mut Vec::new());
            b.text(" ", &[], &[], None);
        }
        let mut inner = Vec::new();
        emit(b, &body, None, false, false, counts, &mut inner);
        annotations(b, inner, counts);
    }
}

pub(crate) fn write_raw(r: &Raw, counts: &mut Counts) -> Entry {
    let mut b = RunBuilder::default();
    for p in &r.pars {
        b.brk(if p.kind == Kind::Line { "line" } else { "par" });
        // the KJV's text as Poole prints it is no `passage` block, which readers
        // may hide: its margin's notes are part of the book
        let block = if p.kind == Kind::Heading { Some("heading") } else { None };
        let mut notes = Vec::new();
        emit(&mut b, &p.pieces, block, p.kind == Kind::Passage, false, counts, &mut notes);
        annotations(&mut b, notes, counts);
    }
    Entry { passage: r.passage.clone(), label: r.label.clone(), runs: b.take() }
}

/// The text of each verse of a Bible numbered as the KJV (`Gen.1.1` →
/// its words), to check the paragraphs against.
pub fn bible_texts(r: &sheaf_core::Resource) -> Result<HashMap<String, String>> {
    let scheme = r.versification()?;
    let mut st = r.sql().prepare("SELECT ref, first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND chapter > 0 AND first_pos IS NOT NULL").map_err(sheaf_core::Error::from)?;
    let rows: Vec<(String, i64, i64)> = st.query_map([&scheme], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?))).map_err(sheaf_core::Error::from)?.collect::<std::result::Result<_, _>>().map_err(sheaf_core::Error::from)?;
    let mut out = HashMap::new();
    for (v, f, l) in rows {
        let t: Vec<String> = r.tokens(f, l)?.into_iter().filter(|t| t.stream == "main").map(|t| t.text).collect();
        out.insert(v, t.join(" "));
    }
    Ok(out)
}

/// Read both volumes (the TCP's XML, in order) into entries.
pub fn read(volumes: &[(&str, &str)], kjv: &HashMap<String, String>, mends: &[Mend]) -> Result<Poole> {
    if volumes.len() != VOLUMES.len() {
        return bad(format!("give both volumes, {} files", VOLUMES.len()));
    }
    let mut out = Out { rd: Reader { letters: true, ..Reader::default() }, kjv, raws: Vec::new(), problems: Vec::new(), missing: Vec::new(), placed: Vec::new() };
    for (vi, (text, name)) in volumes.iter().enumerate() {
        let vol = if vi == 0 { "I" } else { "II" };
        let root = crate::xml::parse(text, name)?;
        let tei = root.els().find(|e| e.name == "TEI").ok_or_else(|| Error::Invalid(format!("{name}: no <TEI>")))?;
        // the TCP's id and its waiver, read from the header (a test's file has none)
        if let Some(header) = tei.els().find(|e| e.name == "teiHeader") {
            let all = |n: &str| -> String {
                fn walk(e: &El, n: &str, out: &mut Vec<String>) {
                    if e.name == n {
                        out.push(e.plain());
                    }
                    for c in e.els() {
                        walk(c, n, out);
                    }
                }
                let mut v = Vec::new();
                walk(header, n, &mut v);
                v.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
            };
            if !all("idno").split(' ').any(|i| i == TCP[vi]) {
                return bad(format!("{name}: this file isn't the TCP's {}", TCP[vi]));
            }
            if !all("availability").contains("This Phase I text is available for reuse, according to the terms of Creative Commons 0 1.0 Universal.") {
                return bad(format!("{name}: the file doesn't say the CC0 waiver: refused"));
            }
        } else if !cfg!(test) {
            return bad(format!("{name}: no TEI header"));
        }
        let txt = tei.els().find(|e| e.name == "text").ok_or_else(|| Error::Invalid(format!("{name}: no <text>")))?;
        let mut books = VOLUMES[vi].iter();
        for part in txt.els() {
            check_attrs(part, &[])?;
            for d in part.els() {
                if d.name != "div" {
                    return bad(format!("byte {}: <{}> in <{}>", d.at, d.name, part.name));
                }
                check_attrs(d, &["type"])?;
                let typ = d.attr("type").unwrap_or("");
                match (part.name.as_str(), typ) {
                    ("front" | "back", "illustration" | "title_page" | "preface" | "to_the_reader" | "note") => {
                        let what = match typ {
                            "illustration" => "portrait",
                            "title_page" => "title page",
                            "preface" => "preface",
                            "to_the_reader" => "preface to the reader",
                            _ => "note at the end",
                        };
                        out.front(d, format!("Vol. {vol}, {what}"))?;
                    }
                    // vol. I: the work's title, over its books
                    ("body", "text") => {
                        let mut title = Raw { passage: None, label: format!("Vol. {vol}, title"), pars: Vec::new() };
                        for c in d.els() {
                            match (c.name.as_str(), c.attr("type")) {
                                ("head", _) => {
                                    check_attrs(c, &[])?;
                                    let p = out.rd.pieces(c, Look::default())?;
                                    title.pars.push(Par { kind: Kind::Heading, pieces: p });
                                }
                                ("pb", _) => {}
                                ("div", Some("book")) => {
                                    if !title.pars.is_empty() {
                                        out.raws.push(std::mem::replace(&mut title, Raw { passage: None, label: String::new(), pars: Vec::new() }));
                                    }
                                    let osis = books.next().ok_or_else(|| Error::Invalid(format!("byte {}: more books than vol. {vol} has", c.at)))?;
                                    out.book(c, osis)?;
                                }
                                (other, t) => return bad(format!("byte {}: <{other} type={t:?}> over the books", c.at)),
                            }
                        }
                    }
                    ("body", "biblical_commentary") => {
                        let osis = books.next().ok_or_else(|| Error::Invalid(format!("byte {}: more books than vol. {vol} has", d.at)))?;
                        out.book(d, osis)?;
                    }
                    (p, t) => return bad(format!("byte {}: <div type={t:?}> in <{p}> isn't known yet", d.at)),
                }
            }
        }
        let left: Vec<&str> = books.copied().collect();
        if !left.is_empty() {
            out.problems.push(format!("vol. {vol}: no book for {}", left.join(" ")));
        }
    }
    let Out { mut rd, mut raws, mut problems, missing, placed, .. } = out;
    mend(&mut raws, mends, &mut rd.counts, &mut problems);
    let dump = dump_of(&raws);
    let entries = raws.iter().map(|r| write_raw(r, &mut rd.counts)).collect();
    Ok(Poole { entries, counts: rd.counts, problems, missing, placed, dump })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verse_numbers_taken() {
        let mut p = vec![Piece::Text("¶ 21 Then they".into(), Look::default())];
        assert_eq!(take_number(&mut p), Some(21));
        assert_eq!(p[0], Piece::Text("¶ Then they".into(), Look::default()));
        let mut p = vec![Piece::Text("13, And".into(), Look::default())];
        assert_eq!(take_number(&mut p), Some(13));
        let mut p = vec![Piece::Text("1683 years".into(), Look::default())];
        assert_eq!(take_number(&mut p), Some(1683), "a bare number is a verse number; the KJV check catches the rest");
        let mut p = vec![Piece::Text("IN the beginning".into(), Look::default())];
        assert_eq!(take_number(&mut p), None);
    }

    #[test]
    fn words_compared_as_spelled_then() {
        let a = bag("And the children of Israel took all the Women of Midian Captives, and their cattel");
        let b = bag("And the children of Israel took all the women of Midian captives, and their little ones, and took the spoil of all their cattle");
        assert!(fit(&a, &b) > 0.4);
        assert!(fit(&bag("Ioshua"), &bag("Joshua")) > 0.99);
    }

    fn kjv() -> HashMap<String, String> {
        [("Gen.1.1", "In the beginning God created the heaven and the earth."), ("Gen.1.2", "And the earth was without form, and void; and darkness was upon the face of the deep. And the Spirit of God moved upon the face of the waters.")]
            .into_iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    fn one_book(body: &str) -> String {
        format!(
            "<TEI><text><front><div type=\"title_page\"><p>ANNOTATIONS</p></div></front><body><div type=\"text\"><head>Synopsis</head><div type=\"book\"><head>GENESIS.</head><argument><head>The ARGUMENT.</head><p>This Book</p></argument>{body}</div></div></body></text></TEI>"
        )
    }

    #[test]
    fn a_verse_its_margin_and_its_annotations() {
        let xml = one_book(
            "<div n=\"1\" type=\"chapter\"><head>CHAP. I.</head><p>IN <note n=\"*\" place=\"margin\">Psal. 33. 6.</note> the begin<g ref=\"char:EOLhyphen\"/>\nning <note n=\"a\" place=\"bottom\"><hi>To wit,</hi> Of Time, as <hi>Iob</hi> 38. 4.</note> God Created the Heaven and the Earth <note n=\"c\" place=\"bottom\">Either <gap reason=\"illegible\" resp=\"#APEX\" extent=\"1 word\"><desc>〈◊〉</desc></gap>.</note>.</p>\
             <p n=\"2\">2. And the Earth was without form and void, and darkness <hi>was</hi> upon the face of the deep: and the Spirit of God moved upon the face of the waters.</p></div>",
        );
        let mends = vec![("Gen.1.1".to_string(), "Either 〈…〉.".to_string(), "Either 1.".to_string())];
        let mut vols = vec![(xml.as_str(), "v1")];
        let empty = "<TEI><text><body></body></text></TEI>";
        vols.push((empty, "v2"));
        let r = read(&vols, &kjv(), &mends);
        let p = match r {
            Err(Error::Invalid(m)) => panic!("{m}"),
            Err(e) => panic!("{e}"),
            Ok(p) => p,
        };
        let keys: Vec<String> = p.entries.iter().map(|e| e.passage.clone().unwrap_or(e.label.clone())).collect();
        assert_eq!(keys, ["Vol. I, title page", "Vol. I, title", "Gen", "Gen.1.1", "Gen.1.2"]);
        let v1 = &p.entries[3].runs;
        let text: Vec<(&str, Option<&str>, &[&str])> = v1.iter().map(|r| (r.text.as_str(), r.block, r.styles.as_slice())).collect();
        assert_eq!(
            text,
            [
                ("IN", None, &[][..]),
                ("the beginning", None, &[]),
                ("a", None, &["sup"]),
                ("God Created the Heaven and the Earth", None, &[]),
                ("c", None, &["sup"]),
                (".", None, &[]),
                ("a", None, &["sup"]),
                ("IN the beginning", None, &["b"]),
                ("To wit,", None, &["i"]),
                ("Of Time, as", None, &[]),
                ("Iob", None, &["i"]),
                ("38. 4", None, &[]),
                (".", None, &[]),
                ("c", None, &["sup"]),
                ("God Created the Heaven and the Earth", None, &["b"]),
                ("Either 1.", None, &[]),
            ]
        );
        assert_eq!(v1[0].footnotes, ["Psal. 33. 6."]);
        assert_eq!(v1[10].refs, ["Job.38.4"], "a reference across the italics");
        assert_eq!(v1[11].refs, ["Job.38.4"]);
        assert_eq!(v1[12].refs, Vec::<String>::new(), "the stop after it is not the reference");
        assert_eq!(v1[0].note_marks[0][0].value, "Ps.33.6");
        // the KJV check: Gen.1 has two verses, and both are here; the last
        // two Genesis chapters are not, which is a problem
        assert!(p.problems.iter().any(|x| x.contains("Gen: 1 chapters, the KJV has 50")), "{:?}", p.problems);
        assert!(p.problems.iter().any(|x| x.starts_with("vol. I: no book for Exod")), "{:?}", p.problems);
        assert!(!p.problems.iter().any(|x| x.starts_with("Gen.1")), "{:?}", p.problems);
        assert_eq!(p.counts.get("corrections from other printings"), Some(&1));
    }

    #[test]
    fn misnumbered_verses_and_unknown_markup_fail() {
        let xml = one_book(
            "<div n=\"1\" type=\"chapter\"><head>CHAP. I.</head><p n=\"2\">IN the beginning God Created the Heaven and the Earth.</p><p n=\"1\">And the Earth was without form and void, and darkness was upon the face of the deep, and the Spirit of God moved upon the waters.</p></div>",
        );
        let empty = "<TEI><text><body></body></text></TEI>";
        let p = read(&[(xml.as_str(), "v1"), (empty, "v2")], &kjv(), &[]).unwrap();
        assert!(!p.problems.iter().any(|x| x.starts_with("Gen.1")), "placed by their text: {:?}", p.problems);
        assert_eq!(p.placed, ["Gen.1.2 is Gen.1.1 (1.00 against 0.08)", "Gen.1.1 is Gen.1.2 (0.92 against 0.08)"]);
        // a paragraph reading like a verse already placed can't be placed
        let xml = one_book(
            "<div n=\"1\" type=\"chapter\"><head>CHAP. I.</head><p>IN the beginning God Created the Heaven and the Earth.</p><p n=\"2\">In the beginning God created the heaven and the earth.</p></div>",
        );
        let p = read(&[(xml.as_str(), "v1"), (empty, "v2")], &kjv(), &[]).unwrap();
        assert!(p.problems.iter().any(|x| x.starts_with("Gen.1.2: reads like verse 1")), "{:?}", p.problems);
        let xml = one_book("<div n=\"1\" type=\"chapter\"><p>IN the beginning<seg>x</seg></p></div>");
        assert!(read(&[(xml.as_str(), "v1"), (empty, "v2")], &kjv(), &[]).is_err());
        let bad_mend = vec![("Gen.1.1".to_string(), "nowhere".to_string(), "x".to_string())];
        let xml = one_book("<div n=\"1\" type=\"chapter\"><p>IN the beginning God Created the Heaven and the Earth.</p></div>");
        let p = read(&[(xml.as_str(), "v1"), (empty, "v2")], &kjv(), &bad_mend).unwrap();
        assert!(p.problems.iter().any(|x| x.contains("is there 0 times")), "{:?}", p.problems);
    }
}
