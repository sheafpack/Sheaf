//! Books from the Text Creation Partnership's TEI transcriptions of early
//! printed books (EEBO-TCP, CC0; `sheaf import tcp-book`), as books (SPEC.md
//! §14): each division a section, titled by its heading (or, with none, by
//! the TCP's name for it: `to the reader`), nested as the file nests them.
//! Paragraphs, headings, lines of verse, lists and quotations are read as
//! Trapp's commentaries are ([`crate::trapp::Blocks`]): printed in their own
//! spelling (long s as s), words broken at a line's end joined, the
//! transcribers' unread words 〈…〉 and letters •, margin notes as footnotes,
//! printed page numbers kept, Latin marked, references linked. Strict: an
//! element or attribute not known yet fails the import, and so does a file
//! whose header doesn't give the TCP's CC0 dedication or names another text.

use crate::poole::{Counts, Kind, Par, Piece, Reader, bad, check_attrs, count, emit, plain, short};
use crate::trapp::{Blocks, wrap};
use crate::xml::{El, Node};
use crate::{Error, Result, RunBuilder, Section};

/// What the file's header says.
#[derive(Debug, Clone, Default)]
pub struct Head {
    /// The TCP's id (`A53715`).
    pub idno: String,
    /// The printed book's title, as the catalogue gives it.
    pub title: String,
    pub authors: Vec<String>,
    /// The imprint: place, printer and year, as the catalogue gives them.
    pub published: String,
}

#[derive(Debug, Clone, Default)]
pub struct Book {
    pub head: Head,
    pub sections: Vec<Section>,
    /// What was read, kept and left out.
    pub counts: Counts,
}

/// The two wordings of the TCP's dedication to the public domain.
const CC0: [&str; 2] = [
    "This Phase I text is available for reuse, according to the terms of Creative Commons 0 1.0 Universal.",
    "the Text Creation Partnership has waived all copyright and related or neighboring rights to this keyboarded and encoded edition of the work described above, according to the terms of the CC0 1.0 Public Domain Dedication",
];

/// The text of every `name` element under `e`, joined, white space collapsed.
fn all(e: &El, name: &str) -> Vec<String> {
    fn walk(e: &El, n: &str, out: &mut Vec<String>) {
        if e.name == n {
            out.push(e.plain().split_whitespace().collect::<Vec<_>>().join(" "));
        }
        for c in e.els() {
            walk(c, n, out);
        }
    }
    let mut x = Vec::new();
    walk(e, name, &mut x);
    x
}

fn child<'a>(e: &'a El, name: &str) -> Option<&'a El> {
    e.els().find(|c| c.name == name)
}

/// The header: the dedication checked, the book described.
fn head(tei: &El, tcp: &str, name: &str) -> Result<Head> {
    let header = child(tei, "teiHeader").ok_or_else(|| Error::Invalid(format!("{name}: no TEI header")))?;
    let ids = all(header, "idno").join(" ");
    if !ids.split(' ').any(|i| i == tcp) {
        return bad(format!("{name}: this file isn't the TCP's {tcp} (its ids: {ids})"));
    }
    let avail = all(header, "availability").join(" ");
    if !CC0.iter().any(|w| avail.contains(w)) {
        return bad(format!("{name}: the file doesn't give the TCP's CC0 dedication: refused"));
    }
    // the printed book, as the source description gives it
    let source = child(header, "fileDesc").and_then(|f| child(f, "sourceDesc")).ok_or_else(|| Error::Invalid(format!("{name}: no source description")))?;
    let bibl = all(source, "title");
    let title = bibl.first().cloned().unwrap_or_default();
    let authors = all(source, "author");
    let imprint: Vec<String> = ["pubPlace", "publisher", "date"].iter().filter_map(|n| all(source, n).into_iter().next()).collect();
    if title.is_empty() {
        return bad(format!("{name}: the source description gives no title"));
    }
    if year(&imprint.join(" ")).is_none() {
        return bad(format!("{name}: the source description gives no year: {:?}", imprint.join(" ")));
    }
    Ok(Head { idno: tcp.to_string(), title, authors, published: imprint.join(" ") })
}

/// A heading as a title: white space collapsed, closing punctuation left
/// out, a long one shortened.
fn title_text(t: &str) -> String {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim().trim_end_matches([',', ';', ':']).trim();
    if t.chars().count() > 120 {
        return t.chars().take(117).collect::<String>().trim_end().to_string() + "…";
    }
    t.to_string()
}

/// A division's title when it has no heading: the TCP's name for its kind
/// (`to_the_Christian_reader` → `To the Christian reader`).
fn kind_title(d: &El) -> String {
    let mut s = d.attr("type").unwrap_or("").replace('_', " ");
    if let Some(n) = d.attr("n") {
        s = format!("{s} {n}").trim().to_string();
    }
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => "Part".into(),
    }
}

struct Out {
    rd: Reader,
    /// Reading the `<body>`, not the front or back.
    in_body: bool,
    pages: Vec<Piece>,
    sections: Vec<Section>,
}

impl Out {
    fn blocks(&mut self) -> Blocks<'_> {
        Blocks { rd: &mut self.rd, pages: &mut self.pages }
    }

    /// The paragraphs as runs.
    fn runs(&mut self, pars: &[Par]) -> Result<Vec<crate::Run>> {
        let mut b = RunBuilder::default();
        for p in pars {
            b.brk(if p.kind == Kind::Line { "line" } else { "par" });
            let block = if p.kind == Kind::Heading { Some("heading") } else { None };
            let mut inner = Vec::new();
            emit(&mut b, &p.pieces, block, false, false, &mut self.rd.counts, &mut inner);
            if !inner.is_empty() {
                // lettered notes are Poole's; the reader here makes none
                return bad(format!("{} notes with a letter, not known in a book", inner.len()));
            }
        }
        Ok(b.take())
    }

    /// A division: a section of its own, its text before the divisions in
    /// it, and those as sections under it. Text after them ends the last.
    fn division(&mut self, d: &El, depth: usize) -> Result<()> {
        check_attrs(d, &["type", "n", "lang"])?;
        let mut titled = false;
        let mut pars: Vec<Par> = Vec::new();
        let mut started = false;
        let mut after = false;
        let own = self.sections.len();
        let mut i = own;
        self.sections.push(Section { title: kind_title(d), depth, ..Section::default() });
        // the division's own blocks, read a child at a time so the
        // divisions in it can be taken out
        for k in &d.kids {
            match k {
                Node::Text(t) if !t.trim().is_empty() => return bad(format!("byte {}: text in <div> outside a paragraph: {:?}", d.at, short(t))),
                Node::Text(_) => {}
                // a table's or an index's parts (letters, books of the Bible)
                // stay in it: the contents would be full of them
                Node::El(c) if c.name == "div" && matches!(d.attr("type"), Some("table" | "index" | "table_of_contents" | "errata" | "advertisement")) => {
                    count(&mut self.rd.counts, "parts of tables and indexes, kept in them", 1);
                    self.blocks().blocks(&wrap(c), &mut pars)?;
                }
                Node::El(c) if c.name == "div" => {
                    let runs = self.runs(&pars)?;
                    self.sections[i].runs.extend(runs);
                    pars.clear();
                    started = true;
                    self.division(c, depth + 1)?;
                }
                Node::El(c) => {
                    if started && !after && !matches!(c.name.as_str(), "pb" | "milestone") {
                        // text after the divisions in it ends the last of them
                        // (`FINIS.`), as it follows it in the printing
                        after = true;
                        count(&mut self.rd.counts, "text after a division's parts, at the end of the last", 1);
                        i = self.sections.len() - 1;
                    }
                    let before = pars.len();
                    self.blocks().blocks(&wrap(c), &mut pars)?;
                    if c.name == "head" && !titled && !after {
                        titled = true;
                        let t = pars[before..].iter().find(|p| p.kind == Kind::Heading).map(|p| title_text(&plain(&p.pieces))).unwrap_or_default();
                        if !t.is_empty() {
                            self.sections[i].title = t;
                        }
                    }
                }
            }
        }
        let runs = self.runs(&pars)?;
        self.sections[i].runs.extend(runs);
        // no heading in the body: its opening words (the front's and back's
        // keep the TCP's name for them: title page, to the reader)
        if !titled && self.in_body {
            let s = &mut self.sections[own];
            let mut t = String::new();
            for (k, r) in s.runs.iter().enumerate().take(24) {
                if k > 0 && r.break_before.is_some() {
                    break;
                }
                t.push_str(&r.text);
                if r.space {
                    t.push(' ');
                }
            }
            if !t.trim().is_empty() {
                s.title = title_text(t.trim_end());
                count(&mut self.rd.counts, "divisions without a heading, titled by their opening words", 1);
            }
        }
        Ok(())
    }

    /// `<front>`, `<body>`, `<back>`, or a `<group>` of texts.
    fn part(&mut self, p: &El, depth: usize) -> Result<()> {
        check_attrs(p, &["lang"])?;
        for c in p.els() {
            match c.name.as_str() {
                "div" => self.division(c, depth)?,
                "pb" => self.blocks().page(c)?,
                "group" => self.part(c, depth)?,
                "text" => {
                    // a work bound in the volume: its parts one level down
                    check_attrs(c, &["lang"])?;
                    count(&mut self.rd.counts, "other works in the volume, a section each", 1);
                    let at = self.sections.len();
                    self.sections.push(Section { title: "Another work".into(), depth, ..Section::default() });
                    let mut body_at = None;
                    for x in c.els() {
                        if x.name == "body" {
                            body_at = Some(self.sections.len());
                        }
                        match x.name.as_str() {
                            "front" | "body" | "back" => {
                                let was = std::mem::replace(&mut self.in_body, x.name == "body");
                                self.part(x, depth + 1)?;
                                self.in_body = was;
                            }
                            other => return bad(format!("byte {}: <{other}> in <text>", x.at)),
                        }
                    }
                    // titled by its body's first part
                    if let Some(t) = body_at.and_then(|b| self.sections.get(b)).map(|s| s.title.clone()) {
                        self.sections[at].title = t;
                    }
                }
                "front" | "body" | "back" => {
                    let was = std::mem::replace(&mut self.in_body, c.name == "body");
                    self.part(c, depth)?;
                    self.in_body = was;
                }
                other => return bad(format!("byte {}: <{other}> in <{}>", c.at, p.name)),
            }
        }
        Ok(())
    }
}

/// Read one TCP transcription (`tcp`, its id, as the file must say).
pub fn read(text: &str, name: &str, tcp: &str) -> Result<Book> {
    let root = crate::xml::parse(text, name)?;
    let tei = root.els().find(|e| e.name == "TEI").ok_or_else(|| Error::Invalid(format!("{name}: no <TEI>")))?;
    let head = head(tei, tcp, name)?;
    let txt = child(tei, "text").ok_or_else(|| Error::Invalid(format!("{name}: no <text>")))?;
    let mut rd = Reader::default();
    rd.book = true;
    let mut out = Out { rd, in_body: false, pages: Vec::new(), sections: Vec::new() };
    out.part(txt, 0).map_err(|e| Error::Invalid(format!("{name}: {e}")))?;
    if !out.pages.is_empty() {
        count(&mut out.rd.counts, "page numbers after the last paragraph, left out", out.pages.len());
    }
    // a section with no text of its own and nothing under it is no section
    let n = out.sections.len();
    let mut keep = vec![true; n];
    for i in 0..n {
        let has_under = out.sections.get(i + 1).is_some_and(|s| s.depth > out.sections[i].depth);
        if out.sections[i].runs.is_empty() && !has_under {
            keep[i] = false;
            count(&mut out.rd.counts, "divisions with no text, left out", 1);
        }
    }
    let mut sections: Vec<Section> = out.sections.into_iter().zip(keep).filter(|(_, k)| *k).map(|(s, _)| s).collect();
    if sections.is_empty() {
        return bad(format!("{name}: no text"));
    }
    // depths go down one at a time
    sections[0].depth = 0;
    let mut prev = 0;
    for s in &mut sections {
        s.depth = s.depth.min(prev + 1);
        prev = s.depth;
    }
    Ok(Book { head, sections, counts: out.rd.counts })
}

/// The year the imprint gives: its last four figures (`MDCLXXVIII [1678]`;
/// the catalogue's `l674` is 1674).
pub fn year(published: &str) -> Option<String> {
    let c: Vec<char> = published.chars().collect();
    (0..c.len().saturating_sub(3)).rev().find_map(|i| {
        let w: String = c[i..i + 4].iter().map(|&ch| if ch == 'l' { '1' } else { ch }).collect();
        let edge = |j: Option<&char>| j.is_none_or(|ch| !ch.is_alphanumeric());
        (w.starts_with('1') && w.chars().all(|ch| ch.is_ascii_digit()) && edge(i.checked_sub(1).and_then(|j| c.get(j))) && edge(c.get(i + 4))).then_some(w)
    })
}

/// The licence notes for a TCP book.
pub fn license_notes(head: &Head) -> String {
    format!(
        "The text, printed in {}, is in the public domain. This transcription is the Text Creation Partnership's (EEBO-TCP {}), keyed from the page images of Early English Books Online, which the Partnership has dedicated to the public domain under Creative Commons 0 1.0 Universal. Words broken at a line's end are joined; words the transcribers couldn't read are 〈…〉 and letters •.",
        year(&head.published).unwrap_or_default(),
        head.idno
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = r#"<teiHeader><fileDesc><titleStmt><title>t</title></titleStmt><publicationStmt><idno type="DLPS">A00001</idno><availability><p>This keyboarded and encoded edition of the work described above is co-owned by the institutions providing financial support to the Early English Books Online Text Creation Partnership. This Phase I text is available for reuse, according to the terms of Creative Commons 0 1.0 Universal. The text can be copied, modified, distributed and performed, even for commercial purposes, all without asking permission.</p></availability></publicationStmt><sourceDesc><biblFull><titleStmt><title>Of the mortification of sin in believers.</title><author>Owen, John, 1616-1683.</author></titleStmt><publicationStmt><pubPlace>London :</pubPlace><publisher>Printed by T.C. for Nathaniel Ponder,</publisher><date>1668.</date></publicationStmt></biblFull></sourceDesc></fileDesc></teiHeader>"#;

    fn tei(text: &str) -> String {
        format!(r#"<?xml version="1.0"?><TEI xmlns="http://www.tei-c.org/ns/1.0">{HEADER}<text xml:lang="eng"><front><div type="title_page"><p>OF THE MORTIFICATION OF SINNE</p></div><div type="to_the_reader"><pb n="1"/><p>Reader, ſee.</p></div></front><body>{text}</body></text></TEI>"#)
    }

    #[test]
    fn divisions_are_sections() {
        let b = read(&tei(r#"<div type="chapter" n="1"><head>CHAP. I.</head><p>Mortifie therefore your members, <hi>Col.</hi> 3. 5.<note place="margin">Rom. 8. 13.</note> which are upon the earth.</p><div type="part"><head>The first part</head><p>In parts.</p></div><p>After the parts.</p></div><div type="chapter" n="2"/>"#), "t.xml", "A00001").unwrap();
        let titles: Vec<(&str, usize)> = b.sections.iter().map(|s| (s.title.as_str(), s.depth)).collect();
        assert_eq!(titles, [("Title page", 0), ("To the reader", 0), ("CHAP. I.", 0), ("The first part", 1)]);
        assert_eq!(b.sections[3].runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(" "), "The first part In parts. After the parts.");
        assert_eq!(b.head.published, "London : Printed by T.C. for Nathaniel Ponder, 1668.");
        assert_eq!(b.head.authors, ["Owen, John, 1616-1683."]);
        // long s; the page number kept on the paragraph's first word
        let reader = &b.sections[1].runs;
        assert_eq!(reader.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(" "), "Reader, see.");
        assert_eq!(reader[0].pages, ["1"]);
        // the margin's note as a footnote, the reference in the text linked
        let ch = &b.sections[2].runs;
        assert!(ch.iter().any(|r| r.refs == ["Col.3.5"]), "{ch:?}");
        assert!(ch.iter().any(|r| r.footnotes == ["Rom. 8. 13."]), "{ch:?}");
        assert_eq!(b.counts.get("divisions with no text, left out"), Some(&1));
        assert!(license_notes(&b.head).contains("printed in 1668"));
        assert_eq!(year("London : Printed by R.W. for Francis Tyton ..., MDCLXXVIII [1678]").as_deref(), Some("1678"));
        assert_eq!(year("London : Printed and are to be sold by Robert Boulter, l674.").as_deref(), Some("1674"));
        assert_eq!(year("London, 1650 and 1651, for 12 shillings").as_deref(), Some("1651"));
        assert_eq!(year("no date"), None);
    }

    #[test]
    fn refused_without_the_dedication_or_as_another_text() {
        let t = tei("<div><p>x</p></div>");
        assert!(read(&t, "t.xml", "A00002").unwrap_err().to_string().contains("isn't the TCP's A00002"));
        let no = t.replace("This Phase I text is available for reuse", "This text is available");
        assert!(read(&no, "t.xml", "A00001").unwrap_err().to_string().contains("refused"));
        let odd = tei(r#"<div><p>x</p><castList/></div>"#);
        assert!(read(&odd, "t.xml", "A00001").is_err());
    }
}
