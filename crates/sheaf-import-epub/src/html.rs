//! Book text from the EPUB's XHTML: sections cut where the contents point,
//! notes attached as footnotes, Scripture references linked.

use std::collections::{HashMap, HashSet};

use quick_xml::events::{BytesStart, Event};
use sheaf_import_commentary::{NoteBuilder, NoteMark, RunBuilder, Section};

use crate::package::{Target, TocEntry, Zip, attr, local, reader, resolve, text_of, tokens};
use crate::{Error, Result, Stats};

/// Elements whose text is never part of the book.
const SKIP: &[&str] = &["head", "script", "style", "svg", "math", "nav", "img", "image", "audio", "video", "object", "iframe", "button", "input", "select", "textarea", "template"];

/// Elements that start a new paragraph.
const BLOCK: &[&str] = &[
    "p", "div", "section", "article", "header", "footer", "aside", "main", "blockquote", "figure", "figcaption", "li", "ul", "ol", "dl", "dt", "dd", "table", "tr", "caption", "h1", "h2", "h3", "h4", "h5", "h6", "hgroup", "pre", "address", "hr", "body",
];

fn is_note(types: &[String], classes: &[String]) -> bool {
    types.iter().any(|t| matches!(t.as_str(), "footnote" | "endnote" | "rearnote" | "note"))
        || classes.iter().any(|c| matches!(c.as_str(), "footnote" | "endnote" | "tei-notetext"))
}

/// The label of a note in a list of notes (`<dt class="tei-notelabel">` before
/// its `<dd class="tei-notetext">`, as in Project Gutenberg's TEI books): links
/// lead to its id, and the note is the text after it.
fn is_note_label(classes: &[String]) -> bool {
    classes.iter().any(|c| c == "tei-notelabel")
}

fn is_poem(types: &[String], classes: &[String]) -> bool {
    types.iter().any(|t| matches!(t.as_str(), "z3998:poem" | "z3998:verse" | "z3998:song" | "z3998:hymn" | "z3998:lyrics"))
        || classes.iter().any(|c| matches!(c.as_str(), "poem" | "poetry" | "verse" | "stanza" | "hymn"))
}

/// Printed page numbers and similar furniture.
fn is_furniture(types: &[String], classes: &[String]) -> bool {
    // page numbers, and Project Gutenberg's header and licence (`pg-boilerplate`):
    // with them gone the text is a plain public-domain book
    types.iter().any(|t| t == "pagebreak")
        || classes.iter().any(|c| matches!(c.as_str(), "pagenum" | "pageno" | "page-number" | "pagenumber" | "tei-pb" | "x-ebookmaker-pageno" | "pg-boilerplate" | "tei-notelabel"))
}

/// A printed page number (SPEC.md §12.2): Standard Ebooks'
/// `epub:type="pagebreak"`, Project Gutenberg's `pagenum` spans (made
/// `x-ebookmaker-pageno`, the number in its `title`, in its newer EPUBs).
fn is_page(types: &[String], classes: &[String]) -> bool {
    types.iter().any(|t| t == "pagebreak") || classes.iter().any(|c| matches!(c.as_str(), "pagenum" | "pageno" | "page-number" | "pagenumber" | "tei-pb" | "x-ebookmaker-pageno"))
}

/// A page's label as printed: "[Pg 12]" → "12", "Page xiv" → "xiv".
fn page_label(raw: &str) -> String {
    let t = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim().trim_start_matches(['[', '(', '{']).trim_end_matches([']', ')', '}', '.']).trim();
    let lower = t.to_lowercase();
    let rest = ["page ", "page", "pg. ", "pg ", "pg.", "pg", "p. ", "p."].iter().find(|p| lower.starts_with(**p)).map_or(t, |p| &t[p.len()..]).trim();
    if rest.is_empty() || !rest.chars().any(|c| c.is_alphanumeric()) {
        return String::new();
    }
    rest.to_string()
}

/// Columns and rows a table cell spans, when more than one: `2`, `1x3`.
fn cell_span(e: &BytesStart<'_>) -> Option<String> {
    let n = |a: &str| attr(e, a).and_then(|v| v.trim().parse::<u32>().ok()).filter(|n| (1..=1000).contains(n)).unwrap_or(1);
    match (n("colspan"), n("rowspan")) {
        (1, 1) => None,
        (c, 1) => Some(c.to_string()),
        (c, r) => Some(format!("{c}x{r}")),
    }
}

/// Notes found in the book: every id inside a note → that note's text.
#[derive(Default)]
pub(crate) struct Notes {
    texts: Vec<String>,
    /// The marks in each note's text (SPEC.md §12.3): styles and references.
    note_marks: Vec<Vec<NoteMark>>,
    /// While collecting: each note's pieces of text and their styles.
    pieces: Vec<Vec<(String, Vec<&'static str>)>>,
    of: HashMap<Target, usize>,
    /// Each file's notes, in order.
    by_doc: HashMap<String, Vec<usize>>,
    /// Where note references lead.
    marks: Marks,
    /// Notes some link in the running text points to.
    referenced: HashSet<usize>,
    /// Pictures in notes, given by their description; and those without one.
    pub(crate) pictures_described: usize,
    pub(crate) pictures_lost: usize,
}

/// Where note references lead, found before the notes are read.
#[derive(Default)]
pub(crate) struct Marks {
    /// Elements that note references (`epub:type="noteref"`) lead to: those
    /// elements are notes, however they are marked themselves.
    targets: HashSet<Target>,
    /// Blocks that are notes because a note marker ("1", "[1]", "*") links to a
    /// bare anchor in them, or just before them: (file, element number).
    blocks: HashSet<(String, usize)>,
    /// The anchors that lead to each such block.
    block_anchors: HashMap<(String, usize), Vec<Target>>,
}

/// Link text that marks a note: "1", "[12]", "(3)", "4.", "*", "†", and a
/// page's notes lettered after its number ("[79a]", as in Gutenberg's Bunyan).
fn is_marker(t: &str) -> bool {
    marker_core(t).is_some()
}

fn marker_core(t: &str) -> Option<&str> {
    let core = t.trim().trim_start_matches(['[', '(']).trim_end_matches([']', ')', '.', ':']);
    let num = core.strip_suffix(|c: char| c.is_ascii_lowercase()).unwrap_or(core);
    let digits = !num.is_empty() && num.len() <= 3 && num.chars().all(|c| c.is_ascii_digit());
    (digits || matches!(core, "*" | "†" | "‡" | "§")).then_some(core)
}

/// An id that marks a page of the printed book ("Page_267", "pg047", "p12").
fn is_page_id(id: &str) -> bool {
    let l = id.to_ascii_lowercase();
    let rest = l.trim_start_matches("page").trim_start_matches("pg").trim_start_matches('p').trim_start_matches(['_', '-']);
    rest.len() < l.len() && !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric())
        && rest.chars().any(|c| c.is_ascii_digit())
}

/// Blocks that can hold a note.
const NOTE_BLOCKS: [&str; 7] = ["p", "div", "li", "dd", "td", "blockquote", "aside"];

/// Find the notes the text links to. Links marked `noteref` lead to notes. So
/// do note markers leading to a bare anchor (as in older Project Gutenberg
/// books): the note is the block the anchor is in, or, when that block has no
/// other text, the next block if it starts with the same marker.
fn note_marks(z: &mut Zip, docs: &[String]) -> Result<Marks> {
    let mut marks = Marks::default();
    // the marker text of each link that looks like a note reference
    let mut markers: HashMap<Target, String> = HashMap::new();
    for doc in docs {
        let xml = z.text(doc)?;
        let mut rd = reader(&xml);
        // inside navigation or a page list: those links are not notes
        let mut nav = 0usize;
        let mut link: Option<(Target, String)> = None;
        loop {
            let ev = rd.read_event().map_err(|e| Error::Invalid(format!("{doc}: {e}")))?;
            match &ev {
                Event::Start(e) | Event::Empty(e) => {
                    let name = local(e);
                    let types = tokens(e, "epub:type");
                    if matches!(ev, Event::Start(_))
                        && (name == "nav" || types.iter().any(|t| t == "page-list") || tokens(e, "class").iter().any(|c| c == "pagelist"))
                    {
                        nav += 1;
                    }
                    if name == "a"
                        && let Some(t) = attr(e, "href").and_then(|h| resolve(doc, &h))
                    {
                        if types.iter().any(|t| t == "noteref") {
                            marks.targets.insert(t.clone());
                        }
                        if matches!(ev, Event::Start(_)) && nav == 0 {
                            link = Some((t, String::new()));
                        }
                    }
                }
                Event::End(e) => {
                    let name = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
                    if name == "a"
                        && let Some((t, text)) = link.take()
                        && is_marker(&text)
                    {
                        markers.insert(t, text);
                    } else if (name == "nav" || name == "ol") && nav > 0 {
                        nav -= 1;
                    }
                }
                Event::Eof => break,
                _ => {
                    if let (Some((_, text)), Some(t)) = (&mut link, text_of(&ev)) {
                        text.push_str(&t);
                    }
                }
            }
        }
    }
    if markers.is_empty() {
        return Ok(marks);
    }
    // a bare anchor a marker leads to, waiting for its block to end
    struct Open {
        anchors: Vec<Target>,
        marker: String,
        /// (element number, depth) of the block it is in
        block: (usize, usize),
        /// text in the block, apart from the anchor's own
        text: String,
    }
    for doc in docs {
        let xml = z.text(doc)?;
        let mut rd = reader(&xml);
        // open elements: (name, element number, whether text has come in it)
        let mut stack: Vec<(String, usize, bool)> = Vec::new();
        let mut k = 0usize;
        let mut open: Option<Open> = None;
        // anchors whose block was empty, waiting for the next block
        let mut waiting: Option<(Vec<Target>, String)> = None;
        let mut next: Option<(usize, usize, String)> = None;
        // depth of an anchor whose own text is not the note's
        let mut in_anchor: Option<usize> = None;
        loop {
            let ev = rd.read_event().map_err(|e| Error::Invalid(format!("{doc}: {e}")))?;
            match &ev {
                Event::Start(e) | Event::Empty(e) => {
                    let ord = k;
                    k += 1;
                    let name = local(e);
                    let t = attr(e, "id").map(|i| (doc.clone(), Some(i)));
                    let bare = matches!(name.as_str(), "a" | "span")
                        && !marks.targets.contains(t.as_ref().unwrap_or(&(String::new(), None)))
                        && !t.as_ref().and_then(|t| t.1.as_deref()).is_some_and(is_page_id);
                    if let Some(t) = t.filter(|t| bare && markers.contains_key(t)) {
                        let marker = markers[&t].clone();
                        match &mut open {
                            Some(o) => o.anchors.push(t),
                            None => {
                                // a note's anchor starts its block; one in the middle
                                // of a paragraph is a page or a place, not a note
                                if let Some(depth) = stack.iter().rposition(|(n, _, _)| NOTE_BLOCKS.contains(&n.as_str()))
                                    && !stack[depth].2
                                {
                                    open = Some(Open { anchors: vec![t], marker, block: (stack[depth].1, depth), text: String::new() });
                                }
                            }
                        }
                        if matches!(ev, Event::Start(_)) {
                            in_anchor = Some(stack.len());
                        }
                    } else if waiting.is_some() && next.is_none() && NOTE_BLOCKS.contains(&name.as_str()) && matches!(ev, Event::Start(_)) {
                        next = Some((ord, stack.len(), String::new()));
                    }
                    if matches!(ev, Event::Start(_)) {
                        stack.push((name, ord, false));
                    }
                }
                Event::End(_) => {
                    stack.pop();
                    if in_anchor == Some(stack.len()) {
                        in_anchor = None;
                    }
                    if let Some(o) = open.take_if(|o| stack.len() == o.block.1) {
                        if o.text.trim().is_empty() {
                            waiting = Some((o.anchors, o.marker));
                        } else {
                            marks.blocks.insert((doc.clone(), o.block.0));
                            marks.block_anchors.insert((doc.clone(), o.block.0), o.anchors);
                        }
                    }
                    if let Some((ord, _, text)) = next.take_if(|n| stack.len() == n.1) {
                        let (anchors, marker) = waiting.take().expect("next is only set while waiting");
                        let core = marker_core(&marker).unwrap_or_default();
                        if text.trim_start().trim_start_matches(['[', '(']).starts_with(core) {
                            marks.blocks.insert((doc.clone(), ord));
                            marks.block_anchors.insert((doc.clone(), ord), anchors);
                        }
                    }
                }
                Event::Eof => break,
                _ => {
                    if let Some(t) = text_of(&ev) {
                        if !t.trim().is_empty() {
                            for s in &mut stack {
                                s.2 = true;
                            }
                        }
                        if let Some(o) = &mut open
                            && in_anchor.is_none()
                        {
                            o.text.push_str(&t);
                        }
                        if let Some((_, _, text)) = &mut next {
                            text.push_str(&t);
                        }
                    }
                }
            }
        }
    }
    Ok(marks)
}

/// The style an element gives its text (as the running text reads it).
fn style_of(name: &str, classes: &[String]) -> Option<&'static str> {
    if classes.iter().any(|c| matches!(c.as_str(), "small-caps" | "smallcaps" | "smcap" | "sc")) {
        return Some("sc");
    }
    match name {
        "i" | "em" | "cite" | "var" | "dfn" => Some("i"),
        "b" | "strong" => Some("b"),
        "u" => Some("u"),
        "sup" => Some("sup"),
        "sub" => Some("sub"),
        "s" | "strike" | "del" => Some("strike"),
        _ => None,
    }
}

/// Marks after the first `cut` characters are left out, moved back by them
/// and kept inside `len` characters.
fn shift(marks: Vec<NoteMark>, cut: usize, len: usize) -> Vec<NoteMark> {
    marks
        .into_iter()
        .filter_map(|m| {
            let start = m.start.max(cut) - cut;
            let end = (m.start + m.len).saturating_sub(cut).min(len);
            (end > start).then(|| NoteMark { start, len: end - start, ..m })
        })
        .collect()
}

/// First pass: collect notes, and which of them the text links to.
pub(crate) fn notes(z: &mut Zip, docs: &[String], skip_ids: &HashSet<String>) -> Result<Notes> {
    let marks = note_marks(z, docs)?;
    let marked = &marks.targets;
    let mut n = Notes::default();
    let mut links: Vec<Target> = Vec::new();
    let mut inner_links: Vec<(usize, Target)> = Vec::new();
    for doc in docs {
        let xml = z.text(doc)?;
        let mut rd = reader(&xml);
        // per open element: (the note it starts, whether its text is left out,
        // whether it is a note's label)
        let mut stack: Vec<(Option<usize>, bool, bool)> = Vec::new();
        // the style each open element gives, beside `stack`
        let mut styles: Vec<Option<&'static str>> = Vec::new();
        // ids in a note label, for the note after it
        let mut label_ids: Vec<String> = Vec::new();
        // element number, as in `note_marks`
        let mut k = 0usize;
        loop {
            let ev = rd.read_event().map_err(|e| Error::Invalid(format!("{doc}: {e}")))?;
            let inside = stack.iter().rev().find_map(|s| s.0);
            let quiet = stack.iter().any(|s| s.1);
            let in_label = stack.iter().any(|s| s.2);
            match &ev {
                Event::Start(e) | Event::Empty(e) => {
                    let ord = k;
                    k += 1;
                    let name = local(e);
                    let (types, classes) = (tokens(e, "epub:type"), tokens(e, "class"));
                    let id = attr(e, "id");
                    let target = id.as_ref().is_some_and(|i| marked.contains(&(doc.clone(), Some(i.clone()))));
                    let block = marks.blocks.contains(&(doc.clone(), ord));
                    let starts = (inside.is_none() && (is_note(&types, &classes) || target || block)).then(|| {
                        n.texts.push(String::new());
                        n.pieces.push(Vec::new());
                        n.by_doc.entry(doc.clone()).or_default().push(n.texts.len() - 1);
                        n.texts.len() - 1
                    });
                    let label = is_note_label(&classes);
                    // a note is plain text: a picture in it is given by its description
                    if name == "img"
                        && let (Some(i), false) = (inside, quiet)
                    {
                        match attr(e, "alt").map(|a| a.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|a| !a.is_empty()) {
                            Some(alt) => {
                                n.texts[i].push_str(&format!(" [Picture: {alt}] "));
                                n.pieces[i].push((format!(" [Picture: {alt}] "), Vec::new()));
                                n.pictures_described += 1;
                            }
                            None => n.pictures_lost += 1,
                        }
                    }
                    if let Some(id) = &id
                        && (label || in_label)
                    {
                        label_ids.push(id.clone());
                    }
                    if let Some(i) = starts {
                        for l in label_ids.drain(..) {
                            n.of.insert((doc.clone(), Some(l)), i);
                        }
                        for t in marks.block_anchors.get(&(doc.clone(), ord)).into_iter().flatten() {
                            n.of.insert(t.clone(), i);
                        }
                    }
                    if let (Some(i), Some(id)) = (starts.or(inside), &id) {
                        n.of.insert((doc.clone(), Some(id.clone())), i);
                    }
                    let href = (name == "a").then(|| attr(e, "href")).flatten();
                    if inside.is_none()
                        && starts.is_none()
                        && let Some(t) = href.as_deref().and_then(|h| resolve(doc, h))
                        && !id.as_ref().is_some_and(|i| skip_ids.contains(i))
                    {
                        links.push(t);
                    } else if let (Some(i), Some(t)) = (inside, href.as_deref().and_then(|h| resolve(doc, h))) {
                        // a note on a note
                        if marked.contains(&t) {
                            inner_links.push((i, t));
                        }
                    }
                    // inside a note: its backlinks and number labels
                    let backlink = inside.is_some() && (types.iter().any(|t| t == "backlink") || href.as_deref().is_some_and(|h| h.contains('#')));
                    if matches!(ev, Event::Start(_)) {
                        stack.push((starts, backlink || SKIP.contains(&name.as_str()) || is_furniture(&types, &classes), label));
                        styles.push(style_of(&name, &classes));
                        if BLOCK.contains(&name.as_str())
                            && let Some(i) = inside
                        {
                            n.texts[i].push(' ');
                            n.pieces[i].push((" ".into(), Vec::new()));
                        }
                    } else if name == "br"
                        && let Some(i) = inside
                    {
                        n.texts[i].push(' ');
                        n.pieces[i].push((" ".into(), Vec::new()));
                    }
                }
                Event::End(_) => {
                    stack.pop();
                    styles.pop();
                }
                Event::Eof => break,
                _ => {
                    if let (Some(i), false, Some(t)) = (inside, quiet, text_of(&ev)) {
                        n.texts[i].push_str(&t);
                        // the styles opened inside the note
                        let from = stack.iter().rposition(|s| s.0.is_some()).unwrap_or(0);
                        let mut st: Vec<&'static str> = styles[from.min(styles.len())..].iter().flatten().copied().collect();
                        st.sort_unstable();
                        st.dedup();
                        n.pieces[i].push((t.to_string(), st));
                    }
                }
            }
        }
    }
    for (i, t) in n.texts.iter_mut().enumerate() {
        *t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        let full = t.clone();
        // a note's own number, left before its text ("1 ()", "[2]", "3:"), or
        // the punctuation after a number that was a link (". Jer. xvii. 9.")
        if let Some((first, rest)) = t.split_once(' ')
            && is_marker(first)
        {
            *t = rest.to_string();
        }
        let tidy = t.trim_start_matches(['.', ':', ' ']).trim_start_matches("()").trim_start();
        if tidy.len() != t.len() {
            *t = tidy.to_string();
        }
        // the marks, cut as the text was
        let mut b = NoteBuilder::default();
        for (piece, st) in std::mem::take(&mut n.pieces[i]) {
            b.text(&piece, &st, &[], None);
        }
        let (built, marks) = b.finish();
        if built != full || !full.ends_with(t.as_str()) {
            return Err(Error::Invalid(format!("a note's marks don't match its text: {full:?}")));
        }
        let cut = full.chars().count() - t.chars().count();
        let mut marks = shift(marks, cut, t.chars().count());
        // references in it, linked as in the running text
        for f in sheaf_refs::prose::find(t) {
            let start = t[..f.start].chars().count();
            marks.push(NoteMark { layer: "ref", start, len: t[f.start..f.end].chars().count(), value: f.osis });
        }
        n.note_marks.push(marks);
    }
    n.marks = marks;
    for l in links {
        if let Some(&i) = n.of.get(&l) {
            n.referenced.insert(i);
        }
    }
    // a note on a note is added to the end of the note that links to it
    // (one level: the added text is as first collected)
    let first = n.texts.clone();
    let first_marks = n.note_marks.clone();
    for (parent, l) in inner_links {
        if let Some(&i) = n.of.get(&l)
            && i != parent
            && !first[i].is_empty()
        {
            let t = &mut n.texts[parent];
            let at = t.chars().count() + 2;
            t.push_str(" [");
            t.push_str(&first[i]);
            t.push(']');
            let inner: Vec<NoteMark> = first_marks[i].iter().map(|m| NoteMark { start: m.start + at, ..m.clone() }).collect();
            n.note_marks[parent].extend(inner);
            n.referenced.insert(i);
        }
    }
    Ok(n)
}

/// What an open element changes, undone when it closes.
#[derive(Default)]
struct Frame {
    style: Option<&'static str>,
    block: Option<&'static str>,
    link: Option<String>,
    quiet: bool,
    breaks: bool,
    note: bool,
    /// An `<svg>`, quiet except for the pictures inside it.
    svg: bool,
    /// Pictures found inside this `<svg>`.
    svg_pictures: usize,
    /// A figure: a `<figure>`, or a box PG's books mark as one
    /// (`figcenter`, `figleft`, `role="figure"`). Its text is the caption of
    /// a picture inside it.
    figure: bool,
    /// The alt text of the picture whose caption this figure holds.
    caption_of: Option<String>,
    /// A title page (`epub:type="titlepage"`): its pictures are lettering.
    titlepage: bool,
    /// A list: `Some(None)` unnumbered (`<ul>`), `Some(Some(_))` numbered
    /// (`<ol>`), with the next number and its kind (`1`, `a`, `A`, `i`, `I`).
    list: Option<Option<(i64, char)>>,
    /// A list item.
    li: bool,
    /// A printed page number: its text so far (or its `title`).
    page: Option<String>,
    /// A `<table>`: `Some(true)` laid out as a table, `Some(false)` one in
    /// another's cell, read as paragraphs of that cell.
    table: Option<bool>,
    /// A transcriber's correction (`<ins title="…">`): the note, kept as a
    /// footnote on the corrected words.
    correction: Option<String>,
}

/// A list item's number as the list's `type` writes it.
fn list_number(n: i64, kind: char) -> String {
    let letters = |upper: bool| {
        let mut s = String::new();
        let mut k = n;
        while k > 0 {
            k -= 1;
            let c = (b'a' + (k % 26) as u8) as char;
            s.insert(0, if upper { c.to_ascii_uppercase() } else { c });
            k /= 26;
        }
        s
    };
    let roman = |upper: bool| {
        let mut s = String::new();
        let mut k = n;
        for (v, r) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
            while k >= v {
                s.push_str(r);
                k -= v;
            }
        }
        if upper { s.to_uppercase() } else { s }
    };
    match kind {
        _ if n <= 0 => n.to_string(),
        'a' => letters(false),
        'A' => letters(true),
        'i' => roman(false),
        'I' => roman(true),
        _ => n.to_string(),
    }
}

/// A picture the text places: its id, its file in the EPUB, the page a
/// link around it leads to (Project Gutenberg links a small picture to a
/// page with the larger one), and its alt text.
#[derive(Debug, Clone)]
pub(crate) struct Placed {
    pub id: String,
    pub path: String,
    pub larger: Option<String>,
    pub alt: String,
}

/// The class Project Gutenberg gives the picture on a page of its own that
/// holds the larger copy of a picture in the text.
const WRAPPER: &str = "x-ebookmaker-wrapper";

/// A decorative capital letter (a drop cap), whose letter the text may
/// lack: marked as one, or with a letter for its alt text (`W`, or `w2` for
/// a second design). Returns its letter, if it says.
fn initial(classes: &[String], alt: &str) -> Option<Option<String>> {
    let mut cs = alt.chars();
    let letter = cs.next().filter(|c| c.is_alphabetic() && cs.all(|d| d.is_ascii_digit()));
    let marked = classes.iter().any(|c| c.contains("dropcap") || c.contains("drop-cap") || c.contains("initial"));
    match letter {
        Some(l) => Some(Some(l.to_uppercase().collect())),
        None if marked => Some((!alt.is_empty()).then(|| alt.to_string())),
        None => None,
    }
}

/// An id for a picture from its file name: `i004.jpg` → `i004`.
fn picture_id(path: &str, taken: &HashSet<String>) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.rsplit_once('.').map_or(name, |(a, _)| a);
    // Project Gutenberg's files start with a long number: `6427543781795011828_i004`
    let stem = match stem.split_once('_') {
        Some((n, rest)) if n.len() > 8 && n.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() => rest,
        _ => stem,
    };
    let mut base: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(80).collect();
    if base.is_empty() {
        base = "picture".into();
    }
    let mut id = base.clone();
    let mut k = 2;
    while taken.contains(&id) {
        id = format!("{base}-{k}");
        k += 1;
    }
    id
}

pub(crate) struct Laid {
    pub sections: Vec<Section>,
    pub pictures: Vec<Placed>,
    /// For each section, the anchors (file, id) inside it.
    pub anchors: HashMap<Target, usize>,
}

struct Layout<'a> {
    toc: &'a [TocEntry],
    at: HashMap<&'a Target, Vec<usize>>,
    notes: &'a Notes,
    skip_ids: &'a HashSet<String>,
    /// Text before the element with this id is left out.
    start_at: Option<&'a str>,
    /// Text from the element with this id on is left out.
    end_at: Option<&'a str>,
    before_start: bool,
    ended: bool,
    scripture: bool,
    stats: &'a mut Stats,
    /// Section 0 holds any text before the first contents entry.
    sections: Vec<Section>,
    b: RunBuilder,
    started: HashSet<usize>,
    anchors: HashMap<Target, usize>,
    pending: String,
    frames: Vec<Frame>,
    /// Notes met so far in this file.
    doc_notes: usize,
    /// The book's cover, shown as its cover and not in the text.
    cover: Option<&'a str>,
    pictures: Vec<Placed>,
    picture_of: HashMap<String, usize>,
    /// The letter of a drop cap, for the text after it if that lacks it.
    initial: Option<String>,
    /// An ordered list item's number ("3.", "b."), put before its first text.
    marker: Option<String>,
    /// The text before was a drop cap's letter alone: the next text joins it.
    glue: bool,
}

impl Layout<'_> {
    fn current(&self) -> usize {
        self.sections.len() - 1
    }

    fn styles(&self) -> Vec<&'static str> {
        let mut s: Vec<&'static str> = self.frames.iter().filter_map(|f| f.style).collect();
        s.sort_unstable();
        s.dedup();
        s
    }

    fn quiet(&self) -> bool {
        self.before_start || self.ended || self.frames.iter().any(|f| f.quiet)
    }

    /// Lay out the text read since the last element.
    fn flush_text(&mut self) {
        let mut text = std::mem::take(&mut self.pending);
        if let Some(p) = self.frames.iter_mut().rev().find_map(|f| f.page.as_mut()) {
            p.push_str(&text);
            return;
        }
        if text.is_empty() || self.quiet() {
            return;
        }
        if self.glue && !text.trim().is_empty() {
            // the rest of the word whose first letter was set apart ("W", "ELL-BELOVED")
            text = text.trim_start().to_string();
            self.glue = false;
        }
        if !text.trim().is_empty()
            && let Some(m) = self.marker.take()
        {
            text = format!("{m} {}", text.trim_start());
            self.stats.list_numbers += 1;
        }
        if !text.trim().is_empty()
            && let Some(letter) = self.initial.take()
        {
            let starts = text.trim_start().trim_start_matches(|c: char| !c.is_alphanumeric());
            if starts.to_lowercase().starts_with(&letter.to_lowercase()) {
                // the text has the letter, maybe on its own (a hidden copy for readers without pictures)
                self.glue = starts.trim_end().chars().count() == letter.chars().count();
                if self.glue {
                    text = text.trim_end().to_string();
                }
            } else {
                text = format!("{letter}{}", text.trim_start());
                self.stats.initials_restored += 1;
            }
        }
        let styles = self.styles();
        let block = self.frames.iter().rev().find_map(|f| f.block);
        let link = self.frames.iter().rev().find_map(|f| f.link.clone());
        if let Some(l) = link {
            self.b.text(&text, &styles, &[l], block);
            return;
        }
        let mut from = 0;
        if self.scripture {
            for f in sheaf_refs::prose::find(&text) {
                self.b.text(&text[from..f.start], &styles, &[], block);
                self.b.text(&text[f.start..f.end], &styles, &[f.osis], block);
                self.stats.scripture += 1;
                from = f.end;
            }
        }
        self.b.text(&text[from..], &styles, &[], block);
    }

    fn end_section(&mut self) {
        let runs = self.b.take();
        let i = self.current();
        self.sections[i].runs.extend(runs);
    }

    /// Start the sections the contents place here.
    fn arrive(&mut self, t: &Target) {
        let Some(entries) = self.at.get(t).cloned() else { return };
        for e in entries {
            if !self.started.insert(e) {
                continue;
            }
            self.end_section();
            let prev = self.sections.last().map_or(0, |s| s.depth);
            let depth = if self.sections.len() == 1 { 0 } else { self.toc[e].depth.min(prev + 1) };
            self.sections.push(Section { title: self.toc[e].title.clone(), depth, ..Default::default() });
        }
    }

    /// `ord`: the element's number in its file, as in `note_marks`.
    fn start(&mut self, doc: &str, e: &BytesStart<'_>, empty: bool, ord: usize) {
        self.flush_text();
        let name = local(e);
        let (types, classes) = (tokens(e, "epub:type"), tokens(e, "class"));
        let id = attr(e, "id");
        if let Some(id) = &id {
            if self.start_at == Some(id.as_str()) {
                self.before_start = false;
            }
            if self.end_at == Some(id.as_str()) {
                self.ended = true;
            }
            let t = (doc.to_string(), Some(id.clone()));
            self.arrive(&t);
            let here = self.current();
            self.anchors.entry(t).or_insert(here);
        }
        let mut f = Frame::default();
        let skipped = id.as_ref().is_some_and(|i| self.skip_ids.contains(i));
        let furniture = is_furniture(&types, &classes);
        // a picture: `<img>`, or `<image>` in an `<svg>` (Project Gutenberg's cover page)
        let in_svg_only = self.frames.iter().any(|f| f.svg) && self.frames.iter().all(|f| !f.quiet || f.svg) && !self.before_start && !self.ended;
        let src = match name.as_str() {
            "img" if !self.quiet() => attr(e, "src"),
            "image" if in_svg_only => attr(e, "xlink:href").or_else(|| attr(e, "href")),
            _ => None,
        };
        if let Some(src) = src.filter(|_| !skipped && !furniture) {
            if let Some(svg) = self.frames.iter_mut().rev().find(|f| f.svg) {
                svg.svg_pictures += 1;
            }
            self.picture(doc, &src, e, &types, &classes);
        }
        if name == "svg" {
            f.svg = true;
        }
        f.titlepage = types.iter().any(|t| t == "titlepage");
        // the link back from Project Gutenberg's page with a larger picture
        let back = name == "a" && attr(e, "title").as_deref() == Some("back");
        if !skipped && !furniture && !self.quiet() && !self.before_start && !self.ended {
            match name.as_str() {
                // a formula: its text form, where the book gives one
                "math" => match attr(e, "alttext").filter(|a| !a.trim().is_empty()) {
                    Some(alt) => {
                        self.pending = alt.split_whitespace().collect::<Vec<_>>().join(" ");
                        self.flush_text();
                        self.stats.formulas += 1;
                    }
                    None => *self.stats.left_out.entry("a formula (MathML) without a text form".into()).or_default() += 1,
                },
                "audio" | "video" | "object" | "iframe" => *self.stats.left_out.entry(format!("<{name}>")).or_default() += 1,
                _ => {}
            }
        }
        if is_page(&types, &classes) && !skipped && !self.quiet() && !self.before_start && !self.ended {
            let title = attr(e, "title").or_else(|| attr(e, "aria-label")).unwrap_or_default();
            if empty {
                self.place_page(&title);
            } else {
                f.page = Some(title);
            }
        }
        if skipped || SKIP.contains(&name.as_str()) || furniture || back {
            f.quiet = true;
        }
        match name.as_str() {
            "ol" => {
                let start = attr(e, "start").and_then(|s| s.trim().parse().ok()).unwrap_or(1);
                let kind = attr(e, "type").and_then(|t| t.chars().next()).filter(|c| matches!(c, 'a' | 'A' | 'i' | 'I')).unwrap_or('1');
                f.list = Some(Some((start, kind)));
            }
            "ul" | "menu" | "dl" => f.list = Some(None),
            "table" => f.table = Some(self.table_depth() == 0),
            "tr" if self.table_depth() == 1 => {
                if !self.b.in_table() {
                    self.b.begin_table();
                    self.stats.tables += 1;
                }
                self.b.row();
            }
            "td" | "th" if self.table_depth() == 1 && self.b.in_table() => self.b.cell(name == "th", cell_span(e)),
            // cells of a table in a cell: one line each
            "td" | "th" => self.b.brk("line"),
            // a caption before the rows stays outside the table
            "caption" if self.b.in_table() => self.b.end_table(),
            "li" => {
                f.li = true;
                let value = attr(e, "value").and_then(|v| v.trim().parse::<i64>().ok());
                if let Some(Some((next, kind))) = self.frames.iter_mut().rev().find_map(|f| f.list.as_mut()) {
                    let n = value.unwrap_or(*next);
                    *next = n + 1;
                    self.marker = Some(format!("{}.", list_number(n, *kind)));
                }
            }
            _ => {}
        }
        if name == "figure" || attr(e, "role").as_deref() == Some("figure") || classes.iter().any(|c| c.starts_with("fig")) {
            f.figure = true;
        }
        // a note the text links to is shown with its link instead
        let target = id.as_ref().is_some_and(|i| self.notes.marks.targets.contains(&(doc.to_string(), Some(i.clone()))));
        let block = self.notes.marks.blocks.contains(&(doc.to_string(), ord));
        if (is_note(&types, &classes) || target || block) && !self.frames.iter().any(|f| f.note) {
            f.note = true;
            let n = self.notes.by_doc.get(doc).and_then(|v| v.get(self.doc_notes)).copied();
            self.doc_notes += 1;
            if n.is_some_and(|n| self.notes.referenced.contains(&n)) {
                f.quiet = true;
            }
        }
        if name == "a"
            && !self.quiet()
            && let Some(h) = attr(e, "href")
        {
            match resolve(doc, &h) {
                Some(t) => match self.notes.of.get(&t) {
                    Some(&n) => {
                        let text = &self.notes.texts[n];
                        if !text.is_empty() {
                            if self.b.runs.is_empty() {
                                self.stats.notes_lost += 1;
                            } else {
                                let marks = self.notes.note_marks.get(n).cloned().unwrap_or_default();
                                self.b.footnote_marked((text.clone(), marks));
                                self.stats.notes += 1;
                            }
                        }
                        f.quiet = true;
                    }
                    None => f.link = Some(format!("anchor:{}#{}", t.0, t.1.unwrap_or_default())),
                },
                None => self.stats.web_links += 1,
            }
        }
        if BLOCK.contains(&name.as_str()) {
            self.b.brk("par");
            f.breaks = true;
        }
        match name.as_str() {
            "br" => self.b.brk("line"),
            "i" | "em" | "cite" | "var" | "dfn" => f.style = Some("i"),
            "b" | "strong" => f.style = Some("b"),
            "u" => f.style = Some("u"),
            "sup" => f.style = Some("sup"),
            "sub" => f.style = Some("sub"),
            "s" | "strike" | "del" => f.style = Some("strike"),
            "ins" => f.correction = attr(e, "title").filter(|t| !t.trim().is_empty()),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => f.block = Some("heading"),
            _ => {}
        }
        if classes.iter().any(|c| matches!(c.as_str(), "small-caps" | "smallcaps" | "smcap" | "sc")) {
            f.style = Some("sc");
        }
        if is_poem(&types, &classes) {
            f.block = Some("verse");
        } else if name == "blockquote" {
            f.block = Some("quote");
        }
        // titles in a section's header read as headings
        if (types.iter().any(|t| t == "title" || t == "subtitle") || name == "hgroup") && f.block.is_none() {
            f.block = Some("heading");
        }
        if !empty {
            self.frames.push(f);
        } else if f.breaks {
            self.b.brk("par");
        }
    }

    fn end(&mut self) {
        self.flush_text();
        let Some(f) = self.frames.pop() else { return };
        if f.li {
            // an item with no text keeps its number to itself
            self.marker = None;
        }
        if let Some(alt) = &f.caption_of {
            self.b.end_figure(alt);
        }
        if let Some(p) = &f.page {
            self.place_page(p);
        }
        if let Some(n) = &f.correction
            && !self.quiet()
        {
            self.b.footnote(n.trim());
            self.stats.corrections += 1;
        }
        if f.table == Some(true) {
            self.b.end_table();
        }
        if f.svg && f.svg_pictures == 0 && !self.quiet() {
            // a drawing made in SVG itself: not converted yet
            self.stats.images += 1;
        }
        if f.breaks {
            self.b.brk("par");
        }
    }

    /// Tables open here: 1 in a table, 2 in a table in one of its cells.
    fn table_depth(&self) -> usize {
        self.frames.iter().filter(|f| f.table.is_some()).count()
    }

    /// A printed page begins here, `raw` its number as the book gives it.
    fn place_page(&mut self, raw: &str) {
        let label = page_label(raw);
        if label.is_empty() {
            *self.stats.left_out.entry("a page number with no label".into()).or_default() += 1;
        } else {
            self.b.page(&label);
            self.stats.pages += 1;
        }
    }

    /// Place a picture here, its caption being the rest of the figure it is
    /// in (or its alt text).
    fn picture(&mut self, doc: &str, src: &str, e: &BytesStart<'_>, types: &[String], classes: &[String]) {
        let alt = attr(e, "alt").or_else(|| attr(e, "title")).map(|a| a.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        let Some((path, _)) = resolve(doc, src) else {
            self.stats.images += 1; // a picture on the web
            return;
        };
        if self.cover == Some(path.as_str()) {
            self.stats.cover_in_text += 1;
            return;
        }
        // publishers' logos and Standard Ebooks' drawn title pages
        if types.iter().any(|t| t == "z3998:publisher-logo") || self.frames.iter().any(|f| f.titlepage) {
            self.stats.furniture_pictures += 1;
            return;
        }
        // Project Gutenberg's page with the larger copy of a picture placed before
        if classes.iter().any(|c| c == WRAPPER) {
            self.stats.larger_copies += 1;
            return;
        }
        if let Some(letter) = initial(classes, &alt) {
            self.stats.initials += 1;
            self.initial = letter;
            return;
        }
        // a link around it may lead to the larger picture
        let larger = self.frames.iter().rev().find_map(|f| f.link.clone()).and_then(|l| l.strip_prefix("anchor:").map(|t| t.split('#').next().unwrap_or("").to_string()));
        let i = match self.picture_of.get(&path) {
            Some(&i) => i,
            None => {
                let taken: HashSet<String> = self.pictures.iter().map(|p| p.id.clone()).collect();
                let id = picture_id(&path, &taken);
                self.pictures.push(Placed { id, path: path.clone(), larger, alt: alt.clone() });
                self.picture_of.insert(path, self.pictures.len() - 1);
                self.pictures.len() - 1
            }
        };
        let id = self.pictures[i].id.clone();
        self.stats.pictures += 1;
        // a figure takes the first picture's caption; a second picture in it,
        // or one in no figure, gets its alt text
        let fig = self.frames.iter().rposition(|f| f.figure);
        match fig {
            Some(k) if self.frames[k].caption_of.is_none() => {
                self.b.begin_figure(&id);
                self.frames[k].caption_of = Some(alt);
            }
            _ => {
                if let Some(open) = self.frames.iter_mut().rev().find_map(|f| f.caption_of.take()) {
                    self.b.end_figure(&open);
                }
                self.b.begin_figure(&id);
                self.b.end_figure(&alt);
            }
        }
    }
}

/// Where the text starts and ends: element ids (`--start-at`, `--end-at`).
#[derive(Default, Clone, Copy)]
pub(crate) struct Cut<'a> {
    pub start_at: Option<&'a str>,
    pub end_at: Option<&'a str>,
}

/// Second pass: the sections, in reading order.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lay_out(
    z: &mut Zip,
    docs: &[String],
    toc: &[TocEntry],
    notes: &Notes,
    skip_ids: &HashSet<String>,
    cut: Cut<'_>,
    scripture: bool,
    cover: Option<&str>,
    stats: &mut Stats,
) -> Result<Laid> {
    let mut at: HashMap<&Target, Vec<usize>> = HashMap::new();
    for (i, e) in toc.iter().enumerate() {
        if let Some(t) = &e.target {
            at.entry(t).or_default().push(i);
        }
    }
    let mut l = Layout {
        toc,
        at,
        notes,
        skip_ids,
        start_at: cut.start_at,
        end_at: cut.end_at,
        before_start: cut.start_at.is_some(),
        ended: false,
        scripture,
        stats,
        sections: vec![Section::default()],
        b: RunBuilder::default(),
        started: HashSet::new(),
        anchors: HashMap::new(),
        pending: String::new(),
        frames: Vec::new(),
        doc_notes: 0,
        cover,
        pictures: Vec::new(),
        picture_of: HashMap::new(),
        initial: None,
        marker: None,
        glue: false,
    };
    for doc in docs {
        let xml = z.text(doc)?;
        let mut rd = reader(&xml);
        l.frames.clear();
        l.doc_notes = 0;
        l.arrive(&(doc.clone(), None));
        let here = l.current();
        l.anchors.entry((doc.clone(), None)).or_insert(here);
        let mut in_body = false;
        // element number, as in `note_marks`
        let mut k = 0usize;
        loop {
            let ev = rd.read_event().map_err(|e| Error::Invalid(format!("{doc}: {e}")))?;
            if matches!(ev, Event::Start(_) | Event::Empty(_)) {
                k += 1;
            }
            let ord = k.wrapping_sub(1);
            match &ev {
                Event::Start(e) if !in_body => in_body = local(e) == "body",
                Event::Start(e) => l.start(doc, e, false, ord),
                Event::Empty(e) if in_body => l.start(doc, e, true, ord),
                Event::End(e) if in_body => {
                    if local_end(e) == "body" {
                        l.flush_text();
                        in_body = false;
                    } else {
                        l.end();
                    }
                }
                Event::Eof => break,
                _ if in_body => {
                    if let Some(t) = text_of(&ev) {
                        l.pending.push_str(&t);
                    }
                }
                _ => {}
            }
        }
        l.flush_text();
        l.b.brk("par");
    }
    l.end_section();
    let missing: Vec<&str> = (0..toc.len()).filter(|i| !l.started.contains(i)).map(|i| toc[i].title.as_str()).collect();
    if !missing.is_empty() {
        return Err(Error::Invalid(format!("contents entries whose place was not found in the text: {}", missing.join("; "))));
    }
    if l.before_start {
        return Err(Error::Invalid(format!("no element with the id {} to start at", cut.start_at.unwrap_or_default())));
    }
    if let Some(end) = cut.end_at
        && !l.ended
    {
        return Err(Error::Invalid(format!("no element with the id {end} to end at")));
    }
    if let Some(letter) = l.initial.take() {
        return Err(Error::Invalid(format!("a drop cap ({letter}) with no text after it")));
    }
    let spine: HashSet<&String> = docs.iter().collect();
    let mut pictures = l.pictures;
    for p in &mut pictures {
        // the page a link around the picture leads to, if it holds just one picture
        if let Some(page) = p.larger.take().filter(|d| z.has(d)) {
            let srcs = page_pictures(z, &page)?;
            // Project Gutenberg's page for the larger picture, in the reading order or not
            if let [(one, wrapper)] = srcs.as_slice()
                && (*wrapper || !spine.contains(&page))
                && z.has(one)
            {
                p.larger = Some(one.clone());
            }
        }
    }
    Ok(Laid { sections: l.sections, anchors: l.anchors, pictures })
}

/// The pictures (`<img src>`) a page shows, as paths in the EPUB, and
/// whether each is Project Gutenberg's larger copy of a picture.
fn page_pictures(z: &mut Zip, page: &str) -> Result<Vec<(String, bool)>> {
    let xml = z.text(page)?;
    let mut rd = reader(&xml);
    let mut out = Vec::new();
    loop {
        match rd.read_event().map_err(|e| Error::Invalid(format!("{page}: {e}")))? {
            Event::Start(e) | Event::Empty(e) if local(&e) == "img" => {
                if let Some(t) = attr(&e, "src").and_then(|s| resolve(page, &s)) {
                    out.push((t.0, tokens(&e, "class").iter().any(|c| c == WRAPPER)));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

fn local_end(e: &quick_xml::events::BytesEnd<'_>) -> String {
    String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase()
}
