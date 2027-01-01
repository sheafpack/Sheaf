//! Commentaries (SPEC.md §12): entries that state exactly which passage they
//! comment on, with prose stored as runs of text rather than single words;
//! and dictionaries (§13), whose entries are found by headword.
//!
//! [`thml`] reads CCEL's ThML volumes. [`write`], [`write_dictionary`] and
//! [`write_book`] (books, §14) are shared by importers.

pub mod corrections;
pub mod picture;
pub mod poole;
pub mod sermons;
pub mod thml;
pub mod trapp;
pub mod tcp_book;
pub mod thml_book;
pub mod tyndale;
pub mod verse_paras;
pub mod xml;

use std::collections::BTreeMap;
use std::path::Path;

use sheaf_core::{LayerDef, LayerKind, Resource, Writer};
use sheaf_refs::v11n;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Core(#[from] sheaf_core::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Text with one set of formatting and links.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run {
    pub text: String,
    /// Whether a space follows.
    pub space: bool,
    /// `b`, `i`, `sc` (small capitals).
    pub styles: Vec<&'static str>,
    /// References this text cites: OSIS, KJV numbering. In a dictionary also
    /// `entry:HEADWORD` for a link to another entry.
    pub refs: Vec<String>,
    /// `heading`, `passage` (the Bible text being explained) or `verse` (poetry).
    pub block: Option<&'static str>,
    /// `par` or `line`: what starts before this run.
    pub break_before: Option<&'static str>,
    pub footnotes: Vec<String>,
    /// The marks in each footnote's text (SPEC.md §12.3), by footnote; a
    /// footnote past the end of this list has none.
    pub note_marks: Vec<Vec<NoteMark>>,
    /// The id of the picture this run is the caption (or alt text) of
    /// (SPEC.md §15): readers draw the picture before it.
    pub figure: Option<String>,
    /// The table this run is in (SPEC.md §12.1), numbered through the
    /// builder so that neighbouring tables stay apart.
    pub table: Option<u32>,
    /// Set on the first run of a table cell.
    pub cell: Option<Cell>,
    /// In a header cell.
    pub cell_head: bool,
    /// Printed pages that begin before this run (SPEC.md §12.2), by label.
    pub pages: Vec<String>,
    /// Other `span-attr` values covering this run: `article` (SPEC.md
    /// §14.1), `lang` (§6), or a source's own layer, declared by the
    /// writer's caller.
    /// Neighbouring runs with the same value share one span.
    pub spans: Vec<(&'static str, String)>,
}

/// A mark in a footnote's text (SPEC.md §12.3): characters `start..start +
/// len` carry a value of the span layer `layer` (`style`, `lang`, `ref`; a
/// `ref` value is written as in [`Run::refs`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteMark {
    pub layer: &'static str,
    pub start: usize,
    pub len: usize,
    pub value: String,
}

/// A footnote built from pieces of text, each with its styles, references
/// and language. White space is collapsed and trimmed as
/// [`RunBuilder::footnote`] does, so the note's text is the same whether its
/// marks are kept or not.
#[derive(Debug, Default)]
pub struct NoteBuilder {
    text: String,
    chars: usize,
    space: bool,
    marks: Vec<NoteMark>,
}

impl NoteBuilder {
    pub fn text(&mut self, s: &str, styles: &[&'static str], refs: &[String], lang: Option<&'static str>) {
        let values: Vec<(&'static str, &str)> = styles.iter().map(|x| ("style", *x)).chain(refs.iter().map(|r| ("ref", r.as_str()))).chain(lang.map(|l| ("lang", l))).collect();
        for word in s.split_inclusive(char::is_whitespace) {
            let w = word.trim_end_matches(char::is_whitespace);
            if !w.is_empty() {
                // a space between words: the same mark on both goes on across it
                let gap = usize::from(self.space && self.chars > 0);
                if gap == 1 {
                    self.text.push(' ');
                    self.chars += 1;
                }
                self.space = false;
                let start = self.chars;
                let len = w.chars().count();
                self.text.push_str(w);
                self.chars += len;
                for (layer, value) in &values {
                    match self.marks.iter_mut().rev().find(|m| m.layer == *layer && m.value == *value && m.start + m.len + gap == start) {
                        Some(m) => m.len = start + len - m.start,
                        None => self.marks.push(NoteMark { layer, start, len, value: value.to_string() }),
                    }
                }
            }
            if word.len() > w.len() {
                self.space = true;
            }
        }
    }

    /// A plain note with the references in it linked, as running text's are
    /// (`sheaf_refs::prose`).
    pub fn linked(note: &str) -> (String, Vec<NoteMark>) {
        let mut b = NoteBuilder::default();
        let mut from = 0;
        for f in sheaf_refs::prose::find(note) {
            b.text(&note[from..f.start], &[], &[], None);
            b.text(&note[f.start..f.end], &[], &[f.osis], None);
            from = f.end;
        }
        b.text(&note[from..], &[], &[], None);
        b.finish()
    }

    /// The note's text and its marks, by start.
    pub fn finish(mut self) -> (String, Vec<NoteMark>) {
        self.marks.sort_by(|a, b| (a.start, std::cmp::Reverse(a.len), a.layer).cmp(&(b.start, std::cmp::Reverse(b.len), b.layer)));
        (self.text, self.marks)
    }
}

/// Where a table cell starts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cell {
    /// It starts a row.
    pub row: bool,
    /// Empty cells before it in its row.
    pub empty_before: u32,
    /// Columns and rows it spans, when more than one: `2`, `1x3`, `2x2`.
    pub span: Option<String>,
}

/// A picture to store (SPEC.md §15). Its type and size are read from its
/// bytes, which must be a PNG or JPEG: convert anything else first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Picture {
    pub id: String,
    /// What it shows, in words.
    pub alt: String,
    /// SPDX, when not the resource's own.
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    /// OSIS passage in KJV numbering: a verse, a range, a chapter or a book.
    /// `None` for front matter.
    pub passage: Option<String>,
    /// Key when there is no passage, e.g. `Preface`.
    pub label: String,
    pub runs: Vec<Run>,
}

/// A dictionary entry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DictEntry {
    pub headword: String,
    pub runs: Vec<Run>,
}

/// A section of a book (SPEC.md §14), in reading order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Section {
    /// The title the contents give it.
    pub title: String,
    /// 0 for a top-level section, 1 for its children, …
    pub depth: usize,
    pub runs: Vec<Run>,
    /// The day of the year it is read on, `--MM-DD` (a devotional).
    pub day: Option<String>,
    /// Its part of that day, as the book says (`morning`, `evening`).
    pub day_part: Option<String>,
    /// The number the section is cited by (SPEC.md §14.1): `1`, `21`, `LD 7`.
    pub article: Option<String>,
}

/// Is it a day of the year as `--MM-DD` (`--02-29` included)?
pub fn is_day(s: &str) -> bool {
    let Some(md) = s.strip_prefix("--") else { return false };
    let Some((m, d)) = md.split_once('-') else { return false };
    if m.len() != 2 || d.len() != 2 {
        return false;
    }
    let (Ok(m), Ok(d)) = (m.parse::<u32>(), d.parse::<u32>()) else { return false };
    let days = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    (1..=12).contains(&m) && d >= 1 && d <= days[m as usize - 1]
}

/// Collects text into [`Run`]s, collapsing white space.
#[derive(Debug, Default)]
pub struct RunBuilder {
    pub runs: Vec<Run>,
    space: bool,
    brk: Option<&'static str>,
    fresh: bool,
    figure: Option<String>,
    figure_from: usize,
    /// The table being built, and how many have been begun.
    table: Option<u32>,
    tables: u32,
    /// A cell begun with no text yet, and whether the current cell is a header.
    cell: Option<Cell>,
    head: bool,
    /// [`RunBuilder::row`] was called and no cell has begun since.
    row_open: bool,
    pages: Vec<String>,
    /// `span-attr` values given to the text from here on (`article`, …).
    spans: Vec<(&'static str, String)>,
}

impl RunBuilder {
    /// Give the text that follows a `span-attr` value (an `article`, a
    /// source's own mark), until [`RunBuilder::end_span`]. Text with other
    /// values is never joined into one run.
    pub fn begin_span(&mut self, layer: &'static str, value: &str) {
        self.spans.push((layer, value.to_string()));
    }

    /// End the last value of `layer` begun by [`RunBuilder::begin_span`].
    /// The text before keeps it; ending one that wasn't begun is a mistake
    /// in the importer, so it panics.
    pub fn end_span(&mut self, layer: &'static str) {
        let at = self.spans.iter().rposition(|s| s.0 == layer).unwrap_or_else(|| panic!("no {layer} span is open"));
        self.spans.remove(at);
    }

    /// Start a new paragraph or line before the next text.
    pub fn brk(&mut self, kind: &'static str) {
        self.space = false;
        self.fresh = true;
        // a line set in may open a poem's stanza after its heading, which parts it from the text before
        if self.brk != Some("par") || (kind == "indent" && self.runs.last().is_some_and(|r| r.block == Some("heading"))) {
            self.brk = Some(kind);
        }
    }

    pub fn text(&mut self, s: &str, styles: &[&'static str], refs: &[String], block: Option<&'static str>) {
        for part in s.split_inclusive(char::is_whitespace) {
            let word = part.trim_end();
            if !word.is_empty() {
                // a page begun goes on a run of its own
                let same = !self.fresh
                    && self.pages.is_empty()
                    && self.runs.last().is_some_and(|r| r.styles == styles && r.refs == refs && r.block == block && r.footnotes.is_empty() && r.figure == self.figure && r.table == self.table && r.cell_head == self.head && r.spans == self.spans);
                if same {
                    let r = self.runs.last_mut().expect("checked");
                    if self.space {
                        r.text.push(' ');
                    }
                    r.text.push_str(word);
                } else {
                    if self.space
                        && let Some(r) = self.runs.last_mut()
                    {
                        r.space = true;
                    }
                    let cell = self.cell.take();
                    // a cell's start is its own break
                    let brk = if cell.is_some() { self.brk = None; None } else { self.brk.take() };
                    self.runs.push(Run {
                        text: word.into(),
                        styles: styles.to_vec(),
                        refs: refs.to_vec(),
                        block,
                        break_before: brk,
                        figure: self.figure.clone(),
                        table: self.table,
                        cell,
                        cell_head: self.head && self.table.is_some(),
                        pages: std::mem::take(&mut self.pages),
                        spans: self.spans.clone(),
                        ..Run::default()
                    });
                    self.fresh = false;
                }
                self.space = false;
            }
            if part.len() != word.len() && !self.fresh && !self.runs.is_empty() {
                self.space = true;
            }
        }
    }

    /// Attach a footnote to the text so far.
    pub fn footnote(&mut self, note: &str) {
        let note = note.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some(r) = self.runs.last_mut().filter(|_| !note.is_empty()) {
            r.footnotes.push(note);
        }
    }

    /// Attach a footnote with marks in its text (SPEC.md §12.3), as
    /// [`NoteBuilder::finish`] gives them.
    pub fn footnote_marked(&mut self, (note, marks): (String, Vec<NoteMark>)) {
        if let Some(r) = self.runs.last_mut().filter(|_| !note.is_empty()) {
            if !marks.is_empty() {
                r.note_marks.resize(r.footnotes.len(), Vec::new());
                r.note_marks.push(marks);
            }
            r.footnotes.push(note);
        }
    }

    /// Place picture `id` here, in a paragraph of its own: text until
    /// [`RunBuilder::end_figure`] is its caption.
    pub fn begin_figure(&mut self, id: &str) {
        self.end_figure("");
        self.brk("par");
        self.figure = Some(id.to_string());
        self.figure_from = self.runs.len();
    }

    /// End the caption begun by [`RunBuilder::begin_figure`]. A picture
    /// without one gets `alt` as its text, so text-only readers still show
    /// something; with neither, the picture is placed on the word "Picture".
    pub fn end_figure(&mut self, alt: &str) {
        if self.figure.is_none() {
            return;
        }
        if self.runs.len() == self.figure_from {
            let alt = if alt.trim().is_empty() { "Picture" } else { alt };
            self.text(alt, &["i"], &[], None);
        }
        self.figure = None;
        self.brk("par");
    }

    /// Begin a table (SPEC.md §12.1), in a paragraph of its own.
    pub fn begin_table(&mut self) {
        self.end_table();
        self.brk("par");
        self.tables += 1;
        self.table = Some(self.tables);
    }

    /// Begin a row; its first cell follows with [`RunBuilder::cell`].
    pub fn row(&mut self) {
        if self.table.is_some() {
            self.cell = Some(Cell { row: true, empty_before: 0, span: None });
            self.head = false;
            self.row_open = true;
        }
    }

    /// Begin a cell: a header cell or not, and the columns and rows it
    /// spans (`2`, `1x3`) when more than one.
    pub fn cell(&mut self, head: bool, span: Option<String>) {
        if self.table.is_none() {
            return;
        }
        self.cell = Some(match self.cell.take() {
            // the row's first cell
            Some(c) if c.row && self.row_open => Cell { span, ..c },
            // the cell before had no text
            Some(c) => Cell { empty_before: c.empty_before + 1, span, ..c },
            None => Cell { row: false, empty_before: 0, span },
        });
        self.row_open = false;
        self.head = head;
        self.fresh = true;
        self.space = false;
    }

    /// End the table begun by [`RunBuilder::begin_table`].
    pub fn end_table(&mut self) {
        if self.table.take().is_some() {
            self.cell = None;
            self.head = false;
            self.brk("par");
        }
    }

    /// A printed page begins here (SPEC.md §12.2): `label` as printed
    /// (`12`, `xiv`). It goes on the next run. White space around it is
    /// kept: `religion<pb/> in` is two words.
    pub fn page(&mut self, label: &str) {
        let label = label.trim();
        if !label.is_empty() {
            self.pages.push(label.to_string());
        }
    }

    /// In a table begun by [`RunBuilder::begin_table`].
    pub fn in_table(&self) -> bool {
        self.table.is_some()
    }

    /// The runs so far. Pages begun after the last of them stay, for the
    /// text that follows (the next section's).
    pub fn take(&mut self) -> Vec<Run> {
        self.end_figure("");
        self.end_table();
        let pages = std::mem::take(&mut self.pages);
        let runs = std::mem::take(self).runs;
        self.pages = pages;
        runs
    }
}

/// Is this an OSIS book, chapter, verse or range that the KJV has?
pub fn check_passage(p: &str) -> std::result::Result<(), String> {
    let one = |s: &str| -> std::result::Result<(usize, u32, u32), String> {
        let bad = || format!("{s:?} is not in the KJV's numbering");
        let mut it = s.split('.');
        let bi = it.next().and_then(sheaf_refs::book_index).ok_or_else(bad)?;
        let book = &sheaf_refs::BOOKS[bi];
        let num = |x: Option<&str>| x.map(|x| x.parse::<u32>().map_err(|_| bad())).transpose();
        let (c, v) = (num(it.next())?, num(it.next())?);
        if it.next().is_some() {
            return Err(bad());
        }
        if let Some(c) = c {
            let last = v11n::KJV.verses(book, c).ok_or_else(bad)?;
            if v.is_some_and(|v| v == 0 || v > last) {
                return Err(bad());
            }
        } else if v11n::KJV.chapters(book).is_none() {
            return Err(bad());
        }
        Ok((bi, c.unwrap_or(0), v.unwrap_or(0)))
    };
    match p.split_once('-') {
        None => one(p).map(|_| ()),
        Some((a, b)) => {
            let (x, y) = (one(a)?, one(b)?);
            if x >= y || a.matches('.').count() != b.matches('.').count() { Err(format!("{p:?} is not a range")) } else { Ok(()) }
        }
    }
}

#[derive(Debug, Default)]
pub struct Written {
    pub entries: usize,
    pub runs: usize,
    pub words: usize,
    pub refs: usize,
    pub footnotes: usize,
    /// Marks in footnotes' text (SPEC.md §12.3).
    pub note_marks: usize,
    /// KJV verses inside no verse-level entry.
    pub uncovered: Vec<String>,
    /// Links to dictionary entries that don't exist: kept as plain text.
    pub dead_links: usize,
    /// Tables, and printed page numbers placed.
    pub tables: usize,
    pub pages: usize,
}

/// One unit to write: its key, the layer value covering it, and its text.
struct Unit<'a> {
    key: String,
    cover: Vec<(&'static str, String)>,
    runs: &'a [Run],
}

fn span(id: &'static str, search: bool, description: &'static str) -> LayerDef<'static> {
    LayerDef { id, kind: LayerKind::SpanAttr, search, value_scheme: None, description, license: None, attribution: None }
}

/// Keys must be unique: repeats get `~2`, `~3`.
fn unique(keys: &mut BTreeMap<String, usize>, base: String) -> String {
    let n = keys.entry(base.clone()).or_default();
    *n += 1;
    if *n == 1 { base } else { format!("{base}~{n}") }
}

/// Declare the table and page layers the runs use (SPEC.md §12.1, §12.2).
fn table_page_layers<'a>(w: &mut Writer, runs: impl Iterator<Item = &'a Run>) -> Result<()> {
    let (mut tables, mut spans, mut heads, mut pages) = (false, false, false, false);
    for r in runs {
        tables |= r.table.is_some();
        spans |= r.cell.as_ref().is_some_and(|c| c.span.is_some());
        heads |= r.cell_head;
        pages |= !r.pages.is_empty();
    }
    let attr = |id: &'static str, description: &'static str| LayerDef { id, kind: LayerKind::TokenAttr, search: false, value_scheme: None, description, license: None, attribution: None };
    if tables {
        w.add_layer(&span("table", false, "A table: covers its cells' text; the value tells neighbouring tables apart (1, 2, … in the unit)"))?;
    }
    if heads {
        w.add_layer(&span("cell.head", false, "1: a header cell's text"))?;
    }
    if spans {
        w.add_layer(&attr("cell.span", "Columns and rows a cell spans, on its first token: 2, 1x3, 2x2"))?;
    }
    if pages {
        w.add_layer(&attr("page.before", "A printed page begins before this token: its number or label as printed"))?;
    }
    Ok(())
}

/// Does any run, or any footnote's mark, give a language?
fn uses_lang<'a>(mut runs: impl Iterator<Item = &'a Run>) -> bool {
    runs.any(|r| r.spans.iter().any(|(l, _)| *l == "lang") || r.note_marks.iter().flatten().any(|m| m.layer == "lang"))
}

/// Marks in footnotes are styles, links and languages only, each inside its note.
fn note_marks_known<'a>(runs: impl Iterator<Item = &'a Run>) -> Result<()> {
    for r in runs {
        if r.note_marks.len() > r.footnotes.len() {
            return Err(Error::Invalid(format!("marks for {} footnotes on a run with {}", r.note_marks.len(), r.footnotes.len())));
        }
        for (n, ms) in r.footnotes.iter().zip(&r.note_marks) {
            let chars = n.chars().count();
            for m in ms {
                if !matches!(m.layer, "style" | "ref" | "lang") {
                    return Err(Error::Invalid(format!("a footnote's mark on the layer {}, which notes don't carry", m.layer)));
                }
                if m.len == 0 || m.start + m.len > chars {
                    return Err(Error::Invalid(format!("a footnote's {} mark outside its text ({n:?})", m.layer)));
                }
            }
        }
    }
    Ok(())
}

fn layers(w: &mut Writer) -> Result<()> {
    w.add_layer(&span("block", false, "heading; passage (the Bible text being explained); verse (poetry); quote; in a book also question, answer and proof (Scripture proofs printed in the text)"))?;
    w.add_layer(&span("style", false, "b, i or sc (small capitals)"))?;
    w.add_layer(&span("ref", false, "The reference this text cites, as <scheme>:<OSIS> or <scheme>:<entry key>"))?;
    w.add_layer(&LayerDef {
        id: "break.before",
        kind: LayerKind::TokenAttr,
        search: false,
        value_scheme: None,
        description: "par or line: what starts before this token; in a table, row (a row's first cell) or cell (the next cell; repeated for empty cells before it)",
        license: None,
        attribution: None,
    })?;
    w.add_layer(&LayerDef { id: "footnote", kind: LayerKind::TokenData, search: false, value_scheme: None, description: "Footnote attached after this token", license: None, attribution: None })?;
    Ok(())
}

/// Store the pictures, and declare `figure` if any run places one. A run
/// naming a picture that isn't given is an error.
fn pictures<'a>(w: &mut Writer, pics: &[Picture], runs: impl Iterator<Item = &'a Run>) -> Result<()> {
    let ids: std::collections::BTreeSet<&str> = pics.iter().map(|p| p.id.as_str()).collect();
    if ids.len() != pics.len() {
        return Err(Error::Invalid("two pictures share an id".into()));
    }
    let mut placed = false;
    for f in runs.filter_map(|r| r.figure.as_deref()) {
        if !ids.contains(f) {
            return Err(Error::Invalid(format!("the text places picture {f:?}, which isn't given")));
        }
        placed = true;
    }
    if placed {
        w.add_layer(&span(sheaf_core::media::FIGURE_LAYER, false, "The picture (sheaf_media id) drawn before this text, which is its caption"))?;
    }
    for p in pics {
        w.add_media(&sheaf_core::media::NewMedia { id: &p.id, alt: &p.alt, license: p.license.as_deref(), attribution: p.attribution.as_deref(), data: &p.data })?;
    }
    Ok(())
}

/// Write units in order. `link` turns a run's reference into a `ref` value.
fn write_units(w: &mut Writer, scheme: &str, units: &[Unit<'_>], link: &dyn Fn(&str) -> Option<String>) -> Result<Written> {
    let mut st = Written::default();
    for (i, u) in units.iter().enumerate() {
        let (mut first, mut last) = (None, 0);
        // tables numbered within their unit: 1, 2, …
        let mut tables: BTreeMap<u32, usize> = BTreeMap::new();
        let mut spans: Vec<(&str, i64, i64, String)> = Vec::new();
        // neighbouring runs with the same value share one span
        let mut add = |layer: &'static str, pos: i64, v: String| match spans.iter_mut().rev().find(|s| s.0 == layer && s.2 == pos - 1 && s.3 == v) {
            Some(s) => s.2 = pos,
            None => spans.push((layer, pos, pos, v)),
        };
        for r in u.runs {
            let pos = w.push_token("main", &r.text, if r.space { " " } else { "" })?;
            first.get_or_insert(pos);
            last = pos;
            st.runs += 1;
            st.words += r.text.split_whitespace().count();
            let mut seq = 0;
            if let Some(c) = &r.cell {
                // `row` starts a row's first cell; each `cell` a further one (empty ones included)
                let cells = if c.row { c.empty_before } else { c.empty_before + 1 };
                for b in std::iter::once("row").filter(|_| c.row).chain(std::iter::repeat_n("cell", cells as usize)) {
                    w.add_token_value("break.before", pos, seq, b)?;
                    seq += 1;
                }
                if let Some(s) = &c.span {
                    w.add_token_value("cell.span", pos, 0, s)?;
                }
            } else if let Some(b) = r.break_before {
                w.add_token_value("break.before", pos, seq, b)?;
            }
            for (i, p) in r.pages.iter().enumerate() {
                w.add_token_value("page.before", pos, i as i64, p)?;
                st.pages += 1;
            }
            if let Some(t) = r.table {
                let n = tables.len() + 1;
                let k = *tables.entry(t).or_insert(n);
                add("table", pos, k.to_string());
                if r.cell_head {
                    add("cell.head", pos, "1".into());
                }
            }
            for (i, n) in r.footnotes.iter().enumerate() {
                w.add_token_value("footnote", pos, i as i64, n)?;
                st.footnotes += 1;
                for m in r.note_marks.get(i).into_iter().flatten() {
                    let v = if m.layer == "ref" {
                        match link(&m.value) {
                            Some(v) => v,
                            None => {
                                st.dead_links += 1;
                                continue;
                            }
                        }
                    } else {
                        m.value.clone()
                    };
                    w.add_data_span("footnote", pos, i as i64, m.layer, m.start, m.len, &v)?;
                    st.note_marks += 1;
                }
            }
            if let Some(b) = r.block {
                add("block", pos, b.into());
            }
            for s in &r.styles {
                add("style", pos, (*s).into());
            }
            if let Some(f) = &r.figure {
                add("figure", pos, f.clone());
            }
            for (layer, v) in &r.spans {
                add(layer, pos, v.clone());
            }
            for x in &r.refs {
                match link(x) {
                    Some(v) => add("ref", pos, v),
                    None => st.dead_links += 1,
                }
            }
        }
        let first = first.ok_or_else(|| Error::Invalid(format!("entry {} has no text", u.key)))?;
        for (layer, v) in &u.cover {
            w.add_span_attr(layer, first, last, v)?;
        }
        st.tables += tables.len();
        for (layer, a, b, v) in spans {
            st.refs += usize::from(layer == "ref");
            w.add_span_attr(layer, a, b, &v)?;
        }
        w.add_unit(scheme, &u.key, i as u32 + 1, first, last)?;
        st.entries += 1;
    }
    Ok(st)
}

fn check(out: &Path) -> Result<()> {
    let problems = Resource::open(out)?.validate()?;
    if problems.is_empty() { Ok(()) } else { Err(Error::Invalid(format!("the result does not validate: {}", problems.join("; ")))) }
}

/// Write a dictionary. `slug` names its entry scheme, `dictionary.<slug>`.
/// `meta` as for [`write`].
pub fn write_dictionary(entries: &[DictEntry], meta: &[(String, String)], slug: &str, out: &Path) -> Result<Written> {
    write_dictionary_names(entries, &[], meta, slug, out)
}

/// [`write_dictionary`], where `also[i]` holds entry `i`'s other names
/// (`Kadesh-Barnea` beside `Kadesh`): each gets a `headword` span of its own,
/// so the entry is found by any of them. `also` may be shorter than `entries`.
pub fn write_dictionary_names(entries: &[DictEntry], also: &[Vec<String>], meta: &[(String, String)], slug: &str, out: &Path) -> Result<Written> {
    write_dictionary_with(entries, also, &[], meta, slug, out)
}

/// [`write_dictionary_names`] with pictures (SPEC.md §15).
pub fn write_dictionary_with(entries: &[DictEntry], also: &[Vec<String>], pics: &[Picture], meta: &[(String, String)], slug: &str, out: &Path) -> Result<Written> {
    let scheme = format!("dictionary.{slug}");
    let mut w = Writer::create(out)?;
    for (k, v) in meta {
        w.set_meta(k, v)?;
    }
    w.set_meta("resource.profile", "dictionary")?;
    w.set_meta("resource.versification", &scheme)?;
    w.set_meta("text.tokens", "run")?;
    w.add_scheme(&scheme, "dictionary", "Entries of this dictionary")?;
    w.add_scheme(v11n::KJV.scheme, "bible", "King James Version numbering (used by the references)")?;
    w.add_stream("main", "", "Dictionary text")?;
    w.add_layer(&span("headword", true, "The word or name this entry explains (covers the whole entry)"))?;
    layers(&mut w)?;
    table_page_layers(&mut w, entries.iter().flat_map(|e| &e.runs))?;
    pictures(&mut w, pics, entries.iter().flat_map(|e| &e.runs))?;
    let mut keys = BTreeMap::new();
    let units: Vec<Unit<'_>> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.runs.is_empty())
        .map(|(i, e)| {
            let mut cover = vec![("headword", e.headword.clone())];
            cover.extend(also.get(i).into_iter().flatten().map(|n| ("headword", n.clone())));
            Unit { key: unique(&mut keys, e.headword.to_uppercase()), cover, runs: &e.runs }
        })
        .collect();
    let link = |x: &str| match x.strip_prefix("entry:") {
        Some(h) => {
            let h = h.trim().to_uppercase();
            keys.contains_key(&h).then(|| format!("{scheme}:{h}"))
        }
        None => Some(format!("{}:{x}", v11n::KJV.scheme)),
    };
    let st = write_units(&mut w, &scheme, &units, &link)?;
    w.finish()?;
    check(out)?;
    Ok(st)
}

/// Keys of book sections from their depths: `1`, `1.1`, `1.2`, `2`, …
pub fn section_keys(depths: &[usize]) -> Result<Vec<String>> {
    let mut path: Vec<usize> = Vec::new();
    let mut out = Vec::new();
    for (i, &d) in depths.iter().enumerate() {
        if d > path.len() {
            return Err(Error::Invalid(format!("section {} is nested deeper than the one before it", i + 1)));
        }
        path.truncate(d + 1);
        if path.len() == d {
            path.push(0);
        }
        path[d] += 1;
        out.push(path.iter().map(ToString::to_string).collect::<Vec<_>>().join("."));
    }
    Ok(out)
}

/// Write a book. `slug` names its section scheme, `book.<slug>`. A run's
/// reference is OSIS (KJV numbering), or `section:<n>` for a link to the
/// section at index `n`. A section without text gets its title as a
/// heading. `meta` as for [`write`].
pub fn write_book(sections: &[Section], meta: &[(String, String)], slug: &str, out: &Path) -> Result<Written> {
    write_book_with(sections, &[], meta, slug, out)
}

/// [`write_book`] with pictures (SPEC.md §15). A cover is named in `meta`
/// as `resource.cover`.
pub fn write_book_with(sections: &[Section], pics: &[Picture], meta: &[(String, String)], slug: &str, out: &Path) -> Result<Written> {
    write_book_layers(sections, pics, &[], meta, slug, out)
}

/// [`write_book_with`], with the source's own `span-attr` layers that runs
/// name in [`Run::spans`] (`article` needs no declaring). A run naming a
/// layer that isn't declared, or an `article` value given twice, is an error.
pub fn write_book_layers(sections: &[Section], pics: &[Picture], extra: &[LayerDef<'static>], meta: &[(String, String)], slug: &str, out: &Path) -> Result<Written> {
    let scheme = format!("book.{slug}");
    let mut articles = std::collections::BTreeSet::new();
    for s in sections {
        let mut seen: Vec<(&str, &str)> = Vec::new();
        let mut last: Option<&[(&'static str, String)]> = None;
        let mut values: Vec<&str> = s.article.iter().map(String::as_str).collect();
        for r in &s.runs {
            for (l, v) in &r.spans {
                if !matches!(*l, "article" | "lang") && !extra.iter().any(|d| d.id == *l) {
                    return Err(Error::Invalid(format!("section {:?} uses the layer {l}, which isn't declared", s.title)));
                }
                // a value begins again only where the run before lacked it
                if *l == "article" && !last.is_some_and(|p| p.iter().any(|(pl, pv)| pl == l && pv == v)) {
                    if seen.contains(&(*l, v.as_str())) {
                        return Err(Error::Invalid(format!("the article {v:?} is in two places in section {:?}", s.title)));
                    }
                    seen.push((l, v));
                    values.push(v);
                }
            }
            last = Some(&r.spans);
        }
        for v in values {
            if v.trim().is_empty() || !articles.insert(v.to_string()) {
                return Err(Error::Invalid(format!("the article {v:?} is empty or given twice")));
            }
        }
    }
    let keys = section_keys(&sections.iter().map(|s| s.depth).collect::<Vec<_>>())?;
    let mut w = Writer::create(out)?;
    for (k, v) in meta {
        w.set_meta(k, v)?;
    }
    w.set_meta("resource.profile", "book")?;
    w.set_meta("resource.versification", &scheme)?;
    w.set_meta("text.tokens", "run")?;
    w.add_scheme(&scheme, "book", "Sections of this book, by their place in the contents")?;
    w.add_scheme(v11n::KJV.scheme, "bible", "King James Version numbering (used by the references)")?;
    w.add_stream("main", "", "Book text")?;
    w.add_layer(&span("title", true, "The section's title as the contents give it (covers the whole section)"))?;
    if let Some(bad) = sections.iter().filter_map(|s| s.day.as_deref()).find(|d| !is_day(d)) {
        return Err(Error::Invalid(format!("{bad:?} is not a day of the year (--MM-DD)")));
    }
    if sections.iter().any(|s| s.day.is_some()) {
        w.add_layer(&span("day", true, "The day of the year the section is read on, --MM-DD (covers the whole section)"))?;
    }
    if sections.iter().any(|s| s.day_part.is_some()) {
        w.add_layer(&span("day.part", false, "The section's part of its day, as the book names it (covers the whole section)"))?;
    }
    if !articles.is_empty() {
        w.add_layer(&span("article", true, "The number this part is cited by, without the document's name: 1, 1.6, 21, LD 7"))?;
    }
    note_marks_known(sections.iter().flat_map(|s| &s.runs))?;
    if uses_lang(sections.iter().flat_map(|s| &s.runs)) {
        w.add_layer(&span("lang", false, "ISO 639-3 code of the language of a run of text where it isn't the book's: lat, grc, deu"))?;
    }
    for d in extra {
        w.add_layer(d)?;
    }
    layers(&mut w)?;
    table_page_layers(&mut w, sections.iter().flat_map(|s| &s.runs))?;
    pictures(&mut w, pics, sections.iter().flat_map(|s| &s.runs))?;
    let filled: Vec<Vec<Run>> = sections
        .iter()
        .map(|s| {
            if s.runs.is_empty() {
                vec![Run { text: s.title.clone(), block: Some("heading"), break_before: Some("par"), ..Run::default() }]
            } else {
                s.runs.clone()
            }
        })
        .collect();
    let units: Vec<Unit<'_>> = sections
        .iter()
        .zip(&keys)
        .zip(&filled)
        .map(|((s, k), runs)| {
            let mut cover = vec![("title", s.title.clone())];
            cover.extend(s.day.clone().map(|d| ("day", d)));
            cover.extend(s.day_part.clone().map(|p| ("day.part", p)));
            cover.extend(s.article.clone().map(|a| ("article", a)));
            Unit { key: k.clone(), cover, runs }
        })
        .collect();
    let link = |x: &str| match x.strip_prefix("section:") {
        Some(n) => n.parse::<usize>().ok().and_then(|n| keys.get(n)).map(|k| format!("{scheme}:{k}")),
        None => check_passage(x).is_ok().then(|| format!("{}:{x}", v11n::KJV.scheme)),
    };
    let st = write_units(&mut w, &scheme, &units, &link)?;
    w.finish()?;
    check(out)?;
    Ok(st)
}

/// Write a commentary. `slug` names its entry scheme, `commentary.<slug>`.
/// `meta` holds everything except `resource.profile`, `.versification` and
/// `text.tokens`.
pub fn write(entries: &[Entry], meta: &[(String, String)], slug: &str, out: &Path) -> Result<Written> {
    write_with(entries, &[], meta, slug, out)
}

/// [`write`] with pictures (SPEC.md §15).
pub fn write_with(entries: &[Entry], pics: &[Picture], meta: &[(String, String)], slug: &str, out: &Path) -> Result<Written> {
    write_passages(entries, &[], pics, meta, slug, out)
}

/// [`write_with`] for entries on several passages (SPEC.md §12): `also[i]`
/// holds entry `i`'s passages after its first (`also` may be shorter than
/// `entries`). Each is a `passage` span over the whole entry.
pub fn write_passages(entries: &[Entry], also: &[Vec<String>], pics: &[Picture], meta: &[(String, String)], slug: &str, out: &Path) -> Result<Written> {
    if also.len() > entries.len() {
        return Err(Error::Invalid("more lists of passages than entries".into()));
    }
    for (i, e) in entries.iter().enumerate() {
        if let Some(p) = &e.passage {
            check_passage(p).map_err(Error::Invalid)?;
        }
        let more = also.get(i).map_or(&[][..], Vec::as_slice);
        if !more.is_empty() && e.passage.is_none() {
            return Err(Error::Invalid(format!("{}: more passages but no first one", e.label)));
        }
        for p in more {
            check_passage(p).map_err(|x| Error::Invalid(format!("{}: {x}", e.label)))?;
        }
    }
    let scheme = format!("commentary.{slug}");
    let mut w = Writer::create(out)?;
    for (k, v) in meta {
        w.set_meta(k, v)?;
    }
    w.set_meta("resource.profile", "commentary")?;
    w.set_meta("resource.versification", &scheme)?;
    w.set_meta("text.tokens", "run")?;
    w.add_scheme(&scheme, "commentary", "Entries of this commentary")?;
    w.add_scheme(v11n::KJV.scheme, "bible", "King James Version numbering (used by the passages)")?;
    w.add_stream("main", "", "Commentary text")?;
    w.add_layer(&span("passage", true, "The passage this entry comments on, as <scheme>:<OSIS> (covers the whole entry)"))?;
    if let Some((l, _)) = entries.iter().flat_map(|e| &e.runs).flat_map(|r| &r.spans).find(|(l, _)| *l != "lang") {
        return Err(Error::Invalid(format!("a run uses the layer {l}, which a commentary doesn't declare")));
    }
    note_marks_known(entries.iter().flat_map(|e| &e.runs))?;
    if uses_lang(entries.iter().flat_map(|e| &e.runs)) {
        w.add_layer(&span("lang", false, "ISO 639-3 code of the language of a run of text where it isn't the commentary's: lat, grc, heb"))?;
    }
    layers(&mut w)?;
    table_page_layers(&mut w, entries.iter().flat_map(|e| &e.runs))?;
    pictures(&mut w, pics, entries.iter().flat_map(|e| &e.runs))?;
    let mut keys = BTreeMap::new();
    let units: Vec<Unit<'_>> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.runs.is_empty())
        .map(|(i, e)| Unit {
            key: unique(&mut keys, e.passage.clone().unwrap_or_else(|| e.label.clone())),
            cover: e.passage.iter().chain(also.get(i).into_iter().flatten()).map(|p| ("passage", format!("{}:{p}", v11n::KJV.scheme))).collect(),
            runs: &e.runs,
        })
        .collect();
    let mut st = write_units(&mut w, &scheme, &units, &|x| Some(format!("{}:{x}", v11n::KJV.scheme)))?;
    w.finish()?;
    check(out)?;
    let all: Vec<&str> = entries.iter().filter_map(|e| e.passage.as_deref()).chain(also.iter().flatten().map(String::as_str)).collect();
    st.uncovered = uncovered(&all);
    Ok(st)
}

/// KJV verses (of the books this commentary covers) in no verse-level entry.
fn uncovered(passages: &[&str]) -> Vec<String> {
    let key = |s: &str| -> Option<(usize, u32, u32)> {
        let v = sheaf_refs::parse_verse(s).ok()?;
        Some((sheaf_refs::book_index(v.book.osis)?, v.chapter, v.verse))
    };
    let mut ranges = Vec::new();
    for &p in passages {
        let (a, b) = p.split_once('-').unwrap_or((p, p));
        if a.matches('.').count() == 2
            && let (Some(a), Some(b)) = (key(a), key(b))
        {
            ranges.push((a, b));
        }
    }
    ranges.sort_unstable();
    let mut out = Vec::new();
    for book in v11n::KJV.books() {
        let Some(bi) = sheaf_refs::book_index(book.osis) else { continue };
        if !ranges.iter().any(|r| r.0.0 == bi) {
            continue;
        }
        for (c, n) in v11n::KJV.chapters(book).unwrap_or_default().iter().enumerate() {
            for v in 1..=u32::from(*n) {
                let k = (bi, c as u32 + 1, v);
                if !ranges.iter().any(|(a, b)| *a <= k && k <= *b) {
                    out.push(format!("{}.{}.{v}", book.osis, c + 1));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_split_only_where_formatting_changes() {
        let mut b = RunBuilder::default();
        b.brk("par");
        b.text("  In these\n verses, ", &[], &[], None);
        b.text("v.", &["i"], &["Gen.1.1".into()], None);
        b.text(" 1,", &[], &["Gen.1.1".into()], None);
        b.footnote(" a  note ");
        b.text(" we ", &[], &[], None);
        b.brk("par");
        b.text(" Next", &[], &[], None);
        let r = b.take();
        let t: Vec<(&str, bool, Option<&str>)> = r.iter().map(|r| (r.text.as_str(), r.space, r.break_before)).collect();
        assert_eq!(t, [("In these verses,", true, Some("par")), ("v.", true, None), ("1,", true, None), ("we", false, None), ("Next", false, Some("par"))]);
        assert_eq!(r[2].footnotes, ["a note"]);
    }

    #[test]
    fn a_page_break_keeps_the_space_after_it() {
        let mut b = RunBuilder::default();
        b.brk("par");
        b.text("signs of religion", &[], &[], None);
        b.page("2");
        b.text("\nin the land; exam", &[], &[], None);
        b.page("3");
        b.text("ple ", &[], &[], None);
        b.page("4");
        b.text(" end", &[], &[], None);
        let r = b.take();
        let t: Vec<(&str, bool, &[String])> = r.iter().map(|r| (r.text.as_str(), r.space, r.pages.as_slice())).collect();
        assert_eq!(t, [("signs of religion", true, &[][..]), ("in the land; exam", false, &["2".to_string()][..]), ("ple", true, &["3".to_string()][..]), ("end", false, &["4".to_string()][..])]);
    }

    #[test]
    fn an_entry_found_by_each_of_its_names() {
        let dir = std::env::temp_dir().join(format!("sheaf-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let text = |t: &str| vec![Run { text: t.into(), ..Run::default() }];
        let entries = [DictEntry { headword: "Empty".into(), runs: vec![] }, DictEntry { headword: "Kadesh".into(), runs: text("KADESH, KADESH-BARNEA") }, DictEntry { headword: "Moses".into(), runs: text("MOSES") }];
        let also = [vec![], vec!["Kadesh-Barnea".to_string()]];
        let meta: Vec<(String, String)> = [("resource.id", "t.d"), ("resource.version", "1"), ("resource.title", "T"), ("resource.language", "en"), ("license.spdx", "CC0-1.0"), ("license.permitted_uses", "display"), ("provenance.source", "t"), ("provenance.converter", "t")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let out = dir.join("d.sheaf");
        write_dictionary_names(&entries, &also, &meta, "d", &out).unwrap();
        let r = sheaf_core::Resource::open(&out).unwrap();
        let mut st = r.sql().prepare("SELECT v.ref, s.value FROM sheaf_span_attr s JOIN sheaf_layer l USING (lid) JOIN sheaf_verse v ON v.first_pos = s.first_pos WHERE l.id = 'headword' ORDER BY s.first_pos, s.value").unwrap();
        let got: Vec<(String, String)> = st.query_map([], |x| Ok((x.get(0)?, x.get(1)?))).unwrap().map(|x| x.unwrap()).collect();
        let want = [("KADESH", "Kadesh"), ("KADESH", "Kadesh-Barnea"), ("MOSES", "Moses")];
        assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())), "names stay with their entry when an empty one is skipped");
        drop(st);
        drop(r);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_footnote_with_marks() {
        let mut n = NoteBuilder::default();
        n.text("  See ", &[], &[], None);
        n.text("Dan. vii. 13", &["i"], &["Dan.7.13".into()], None);
        n.text(";  the Greek\n", &[], &[], None);
        n.text("υἱὸς ἀνθρώπου", &[], &[], Some("grc"));
        n.text(" ", &[], &[], None);
        n.text("(son of man)", &["i"], &[], None);
        n.text(" ", &[], &[], None);
        let (text, marks) = n.finish();
        assert_eq!(text, "See Dan. vii. 13; the Greek υἱὸς ἀνθρώπου (son of man)");
        let at = |m: &NoteMark| (m.layer, text.chars().skip(m.start).take(m.len).collect::<String>(), m.value.clone());
        let got: Vec<_> = marks.iter().map(at).collect();
        assert_eq!(
            got,
            [
                ("ref", "Dan. vii. 13".to_string(), "Dan.7.13".to_string()),
                ("style", "Dan. vii. 13".into(), "i".into()),
                ("lang", "υἱὸς ἀνθρώπου".into(), "grc".into()),
                ("style", "(son of man)".into(), "i".into())
            ]
        );
        // the plain text is what footnote() would have kept
        let mut b = RunBuilder::default();
        b.text("Son of man", &[], &[], None);
        b.footnote_marked((text.clone(), marks.clone()));
        b.footnote("a plain one");
        let r = b.take();
        assert_eq!(r[0].footnotes, [text.clone(), "a plain one".into()]);
        assert_eq!((r[0].note_marks.len(), r[0].note_marks[0].len()), (1, 4));

        // written: the marks land in sheaf_data_span, references linked
        let dir = std::env::temp_dir().join(format!("sheaf-note-marks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let meta: Vec<(String, String)> = [
            ("resource.id", "t.nm"),
            ("resource.version", "1"),
            ("resource.title", "T"),
            ("resource.language", "en"),
            ("license.spdx", "CC0-1.0"),
            ("license.permitted_uses", "display"),
            ("provenance.source", "t"),
            ("provenance.converter", "t"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let out = dir.join("nm.sheaf");
        let w = write_book(&[Section { title: "One".into(), runs: r, ..Default::default() }], &meta, "nm", &out).unwrap();
        assert_eq!((w.footnotes, w.note_marks), (2, 4));
        let res = sheaf_core::Resource::open(&out).unwrap();
        assert!(res.validate().unwrap().is_empty(), "{:?}", res.validate().unwrap());
        let lid = res.layer("footnote").unwrap().unwrap().lid;
        let got: Vec<(String, String)> = res.data_spans(lid, 0, 99).unwrap().into_iter().map(|(_, m)| (m.layer, m.value)).collect();
        assert!(got.contains(&("ref".into(), "bible.kjv:Dan.7.13".into())) && got.contains(&("lang".into(), "grc".into())), "{got:?}");
        assert!(res.layer("lang").unwrap().is_some(), "lang declared for a note's mark alone");
        drop(res);
        // a mark outside its note fails the import
        let bad = Run { text: "x".into(), footnotes: vec!["ab".into()], note_marks: vec![vec![NoteMark { layer: "style", start: 1, len: 5, value: "i".into() }]], ..Run::default() };
        assert!(write_book(&[Section { title: "B".into(), runs: vec![bad], ..Default::default() }], &meta, "nb", &dir.join("nb.sheaf")).unwrap_err().to_string().contains("outside its text"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keys_follow_the_contents() {
        assert_eq!(section_keys(&[0, 1, 1, 2, 0, 1]).unwrap(), ["1", "1.1", "1.2", "1.2.1", "2", "2.1"]);
        assert_eq!(section_keys(&[0, 0, 1, 2, 1, 0]).unwrap(), ["1", "2", "2.1", "2.1.1", "2.2", "3"]);
        assert!(section_keys(&[0, 2]).is_err());
        assert!(section_keys(&[1]).is_err());
    }

    #[test]
    fn a_book_by_the_calendar() {
        assert!(is_day("--01-01") && is_day("--02-29") && is_day("--12-31"));
        for bad in ["01-01", "--13-01", "--04-31", "--1-01", "--01-00", "--01-1x"] {
            assert!(!is_day(bad), "{bad}");
        }
        let dir = std::env::temp_dir().join(format!("sheaf-day-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let text = |t: &str| vec![Run { text: t.into(), ..Run::default() }];
        let day = |title: &str, d: &str, part: Option<&str>| Section { title: title.into(), runs: text(title), day: Some(d.into()), day_part: part.map(String::from), ..Default::default() };
        let sections = [day("January 1, morning", "--01-01", Some("morning")), day("January 1, evening", "--01-01", Some("evening")), day("January 2", "--01-02", None)];
        let meta: Vec<(String, String)> = [("resource.id", "t.dev"), ("resource.version", "1"), ("resource.title", "T"), ("resource.language", "en"), ("license.spdx", "CC0-1.0"), ("license.permitted_uses", "display"), ("provenance.source", "t"), ("provenance.converter", "t")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let out = dir.join("dev.sheaf");
        write_book(&sections, &meta, "dev", &out).unwrap();
        let r = sheaf_core::Resource::open(&out).unwrap();
        let mut st = r.sql().prepare("SELECT l.id, s.value FROM sheaf_span_attr s JOIN sheaf_layer l USING (lid) WHERE l.id LIKE 'day%' ORDER BY s.first_pos, l.id").unwrap();
        let got: Vec<(String, String)> = st.query_map([], |x| Ok((x.get(0)?, x.get(1)?))).unwrap().map(|x| x.unwrap()).collect();
        let want = [("day", "--01-01"), ("day.part", "morning"), ("day", "--01-01"), ("day.part", "evening"), ("day", "--01-02")];
        assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())));
        drop(st);
        drop(r);
        let bad = [day("Nowhere", "--02-30", None)];
        assert!(write_book(&bad, &meta, "bad", &dir.join("bad.sheaf")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn articles_and_a_sources_own_marks() {
        let dir = std::env::temp_dir().join(format!("sheaf-article-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let meta: Vec<(String, String)> = [("resource.id", "t.cat"), ("resource.version", "1"), ("resource.title", "T"), ("resource.language", "en"), ("license.spdx", "CC0-1.0"), ("license.permitted_uses", "display"), ("provenance.source", "t"), ("provenance.converter", "t")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let mark = LayerDef { id: "src.mark", kind: LayerKind::SpanAttr, search: false, value_scheme: None, description: "a mark", license: None, attribution: None };
        let mut b = RunBuilder::default();
        b.begin_span("article", "1");
        b.begin_span("src.mark", "1");
        b.text("What is", &[], &[], Some("question"));
        b.text(" first?", &["i"], &[], Some("question"));
        b.end_span("src.mark");
        b.brk("par");
        b.text("This.", &[], &[], Some("answer"));
        b.end_span("article");
        b.brk("par");
        b.begin_span("article", "2");
        b.text("What next?", &[], &[], Some("question"));
        b.end_span("article");
        let runs = b.take();
        assert_eq!((runs[0].text.as_str(), runs[0].space), ("What is", true), "the space before a new style stays");
        let sections = [Section { title: "Lord's Day 1".into(), runs, article: Some("LD 1".into()), ..Default::default() }];
        let out = dir.join("cat.sheaf");
        write_book_layers(&sections, &[], std::slice::from_ref(&mark), &meta, "cat", &out).unwrap();
        let r = sheaf_core::Resource::open(&out).unwrap();
        let mut st = r.sql().prepare("SELECT l.id, s.first_pos, s.last_pos, s.value FROM sheaf_span_attr s JOIN sheaf_layer l USING (lid) WHERE l.id IN ('article', 'src.mark') ORDER BY s.first_pos, s.last_pos DESC").unwrap();
        let got: Vec<(String, i64, i64, String)> = st.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))).unwrap().map(|x| x.unwrap()).collect();
        let want = [("article", 1, 4, "LD 1"), ("article", 1, 3, "1"), ("src.mark", 1, 2, "1"), ("article", 4, 4, "2")];
        assert_eq!(got, want.map(|(a, f, l, v)| (a.to_string(), f as i64, l as i64, v.to_string())));
        drop(st);
        drop(r);
        // an article given twice, and a layer not declared
        let again = [sections[0].clone(), Section { title: "Two".into(), article: Some("2".into()), ..sections[0].clone() }];
        assert!(write_book_layers(&again, &[], std::slice::from_ref(&mark), &meta, "cat", &dir.join("twice.sheaf")).is_err());
        assert!(write_book_layers(&sections, &[], &[], &meta, "cat", &dir.join("undeclared.sheaf")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A real 2×3 PNG.
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 3, 8, 2, 0, 0, 0, 54, 136, 73, 214, 0, 0, 0, 16, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192,
        0, 68, 12, 40, 20, 0, 68, 208, 5, 251, 164, 207, 222, 128, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    #[test]
    fn a_book_with_pictures() {
        let mut b = RunBuilder::default();
        b.text("Before the map.", &[], &[], None);
        b.begin_figure("map");
        b.text("The land of", &[], &[], None);
        b.text("Canaan", &["i"], &[], None);
        b.end_figure("A map of Canaan");
        b.text("After it.", &[], &[], None);
        b.begin_figure("tree");
        b.end_figure("A family tree");
        let runs = b.take();
        let shown: Vec<(&str, Option<&str>, Option<&str>)> = runs.iter().map(|r| (r.text.as_str(), r.figure.as_deref(), r.break_before)).collect();
        assert_eq!(
            shown,
            [("Before the map.", None, None), ("The land of", Some("map"), Some("par")), ("Canaan", Some("map"), None), ("After it.", None, Some("par")), ("A family tree", Some("tree"), Some("par"))]
        );
        let dir = std::env::temp_dir().join(format!("sheaf-pics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut meta: Vec<(String, String)> = [("resource.id", "t.pics"), ("resource.version", "1"), ("resource.title", "T"), ("resource.language", "en"), ("license.spdx", "CC0-1.0"), ("license.permitted_uses", "display"), ("provenance.source", "t"), ("provenance.converter", "t")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        meta.push(("resource.cover".into(), "cover".into()));
        let sections = [Section { title: "One".into(), runs, ..Default::default() }];
        let pic = |id: &str| Picture { id: id.into(), alt: format!("{id} picture"), data: PNG.to_vec(), ..Default::default() };
        let out = dir.join("p.sheaf");
        write_book_with(&sections, &[pic("map"), pic("tree"), pic("cover")], &meta, "p", &out).unwrap();
        let r = sheaf_core::Resource::open(&out).unwrap();
        assert_eq!(r.media_list().unwrap().len(), 3);
        let n: i64 = r.sql().query_row("SELECT count(*) FROM sheaf_span_attr s JOIN sheaf_layer l USING (lid) WHERE l.id = 'figure'", [], |x| x.get(0)).unwrap();
        assert_eq!(n, 2, "one span per picture, over its caption's runs");
        drop(r);
        // a picture the text places but nobody gave
        assert!(write_book_with(&sections, &[pic("map")], &meta, "p", &dir.join("missing.sheaf")).is_err());
        // a cover that isn't there
        assert!(write_book_with(&sections, &[pic("map"), pic("tree")], &meta, "p", &dir.join("nocover.sheaf")).is_err());
        // without pictures nothing changes: no table, no layer
        meta.pop();
        let plain = [Section { title: "One".into(), runs: vec![Run { text: "Text".into(), ..Run::default() }], ..Default::default() }];
        write_book(&plain, &meta, "p", &dir.join("plain.sheaf")).unwrap();
        let r = sheaf_core::Resource::open(dir.join("plain.sheaf")).unwrap();
        assert!(!r.has_media().unwrap() && r.layer("figure").unwrap().is_none());
        drop(r);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn passages() {
        for ok in ["Gen", "Gen.1", "Gen.1.1", "Gen.1.1-Gen.1.2", "Gen.1.31-Gen.2.3", "Jude.1"] {
            assert!(check_passage(ok).is_ok(), "{ok}");
        }
        for bad in ["Gen.51", "Gen.1.32", "Gen.1.0", "Foo.1", "Gen.1.2-Gen.1.1", "Gen.1-Gen.2.3", "Gen.1.1.1"] {
            assert!(check_passage(bad).is_err(), "{bad}");
        }
    }
}
