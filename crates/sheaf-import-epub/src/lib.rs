//! Convert EPUB books into Sheaf books (SPEC.md §14).
//!
//! The book's contents become its sections, its notes become footnotes on the
//! words they belong to, and Bible references written in the text
//! (`Rom. viii. 28`, `John 3:16`) become links, but only when they exist in
//! the KJV's numbering ([`sheaf_refs::prose`]). Images, fonts, styling and
//! scripts are left out. Books locked with DRM are refused: this tool never
//! unlocks anything.

mod html;
mod package;

use std::collections::{HashMap, HashSet};
use std::path::Path;

pub use sheaf_import_commentary::{Picture, Section, Written};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Write(#[from] sheaf_import_commentary::Error),
    #[error("this EPUB is locked with DRM (copy protection), so it can't be converted")]
    Locked,
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// What the EPUB says about itself.
#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub title: String,
    pub authors: Vec<String>,
    pub translators: Vec<String>,
    pub editors: Vec<String>,
    /// BCP 47, as the EPUB gives it (`en-GB`).
    pub language: String,
    pub rights: Option<String>,
    pub identifier: Option<String>,
    pub sources: Vec<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub modified: Option<String>,
    pub rtl: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub files: usize,
    /// Bible references found in the text.
    pub scripture: usize,
    /// Of them, references found only in a paragraph's text as a whole: across
    /// a change of style (`<span class="smcap">Psalm</span> 147:16`).
    pub scripture_across: usize,
    /// Notes attached to the text.
    pub notes: usize,
    /// Notes whose link came before any text of its section: left out.
    pub notes_lost: usize,
    /// Transcribers' corrections (`<ins title="…">`): their notes, kept as
    /// footnotes on the corrected words.
    pub corrections: usize,
    /// Pictures left out: drawings in SVG markup, pictures on the web, and
    /// pictures in notes without a description.
    pub images: usize,
    /// Pictures placed in the text (each time one is placed).
    pub pictures: usize,
    /// Pictures in notes, which are text: given by their description.
    pub pictures_in_notes: usize,
    /// Decorative capitals (drop caps), left out as pictures; and how many
    /// of their letters the text lacked and got back.
    pub initials: usize,
    pub initials_restored: usize,
    /// Publishers' logos and drawn title pages, left out.
    pub furniture_pictures: usize,
    /// The cover's own page in the text, left out (it is the cover).
    pub cover_in_text: usize,
    /// Pages holding the larger copy of a picture in the text (Project
    /// Gutenberg): the larger copy is used there instead.
    pub larger_copies: usize,
    pub web_links: usize,
    /// Ordered list items given their number ("3.", "b.").
    pub list_numbers: usize,
    /// Formulas given by their text form (MathML `alttext`).
    pub formulas: usize,
    /// Tables kept as tables, and printed page numbers placed in the text.
    pub tables: usize,
    pub pages: usize,
    /// What was left out and isn't counted above, by kind: sound, video,
    /// embedded objects and formulas without a text form.
    pub left_out: std::collections::BTreeMap<String, usize>,
    /// Contents entries left out: sections with no text of their own and no
    /// subsections (outside `--start-at`/`--end-at`, a title page that was only
    /// a picture), and endnotes or footnotes pages whose notes now sit in the text.
    pub empty_sections: Vec<String>,
    /// Sections with only a heading and no subsections (a title page's lines,
    /// a credit, a publisher's list): no longer sections of their own, their
    /// headings kept as text at the start of the next section (the last ones
    /// at the end of the book).
    pub headings_kept: Vec<String>,
    /// Contents entries `--not-a-section` names: no sections, their text kept
    /// where it stands.
    pub contents_lines: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Leave out elements with these ids (and what they contain).
    pub skip_ids: Vec<String>,
    /// Don't look for Bible references in the text.
    pub no_scripture: bool,
    /// Leave out the text before the element with this id (a title page's scraps).
    pub start_at: Option<String>,
    /// Leave out the text from the element with this id on (publishers' lists).
    pub end_at: Option<String>,
    /// Contents entries leading to these ids start no section: their headings
    /// are no headings of the printed book (a contents line set as one).
    pub not_sections: Vec<String>,
}

/// A converted book, before it is written.
#[derive(Debug, Clone)]
pub struct Book {
    pub meta: Meta,
    pub sections: Vec<Section>,
    pub stats: Stats,
    /// Pictures the text places, converted (SPEC.md §15), and the cover.
    pub pictures: Vec<Picture>,
    /// The id of the cover among `pictures`.
    pub cover: Option<String>,
}

/// Read an EPUB.
pub fn read(path: &Path, opts: &Options) -> Result<Book> {
    let mut z = package::Zip::open(path)?;
    package::check_not_locked(&mut z)?;
    let p = package::package(&mut z)?;
    let mut toc = package::toc(&mut z, &p)?;
    // contents entries that are no heading of the printed book (Project
    // Gutenberg's contents lines set as headings): no sections, their text
    // kept where it stands
    let mut contents_lines = Vec::new();
    for id in &opts.not_sections {
        let found: Vec<usize> = (0..toc.len()).filter(|&i| toc[i].target.as_ref().is_some_and(|t| t.1.as_deref() == Some(id.as_str()))).collect();
        if found.is_empty() {
            return Err(Error::Invalid(format!("--not-a-section {id}: no contents entry leads there")));
        }
        for &i in found.iter().rev() {
            contents_lines.push(toc.remove(i).title);
        }
    }
    let skip: HashSet<String> = opts.skip_ids.iter().cloned().collect();
    let mut stats = Stats { files: p.spine.len(), contents_lines, ..Stats::default() };
    if p.spine.is_empty() {
        return Err(Error::Invalid("the EPUB's reading order (spine) is empty".into()));
    }
    let notes = html::notes(&mut z, &p.spine, &skip)?;
    stats.pictures_in_notes = notes.pictures_described;
    stats.images += notes.pictures_lost;
    let laid = html::lay_out(
        &mut z,
        &p.spine,
        &toc,
        &notes,
        &skip,
        html::Cut { start_at: opts.start_at.as_deref(), end_at: opts.end_at.as_deref() },
        !opts.no_scripture,
        p.cover.as_deref(),
        &mut stats,
    )?;
    let mut pictures = Vec::new();
    for pl in &laid.pictures {
        let path = pl.larger.as_deref().unwrap_or(&pl.path);
        let data = z.read(path).map_err(|e| Error::Invalid(format!("picture {}: {e}", pl.path)))?;
        let data = sheaf_import_commentary::picture::convert(&data).map_err(|e| Error::Invalid(format!("picture {path}: {e}")))?;
        let alt = if pl.alt.is_empty() { "A picture in the book".to_string() } else { pl.alt.clone() };
        pictures.push(Picture { id: pl.id.clone(), alt, data, ..Picture::default() });
    }
    let mut cover = None;
    if let Some(c) = &p.cover {
        let data = z.read(c).map_err(|e| Error::Invalid(format!("the cover {c}: {e}")))?;
        match sheaf_import_commentary::picture::convert_cover(&data) {
            Ok(data) => {
                let id = if pictures.iter().any(|p| p.id == "cover") { "cover-image" } else { "cover" };
                pictures.push(Picture { id: id.into(), alt: format!("The cover of {}", if p.meta.title.is_empty() { "the book" } else { &p.meta.title }), data, ..Picture::default() });
                cover = Some(id.to_string());
            }
            Err(e) => return Err(Error::Invalid(format!("the cover {c}: {e}"))),
        }
    }
    let mut meta = p.meta;
    meta.rtl = p.rtl;
    let _ = &p.manifest;
    let mut sections = finish(laid, &meta.title, &mut stats);
    if !opts.no_scripture {
        for s in &mut sections {
            stats.scripture_across += link_across(&mut s.runs);
        }
    }
    if sections.is_empty() {
        return Err(Error::Invalid("the book has no text".into()));
    }
    Ok(Book { meta, sections, stats, pictures, cover })
}

/// Drop empty leaves, name the text before the contents, and turn links to
/// anchors into links to sections.
/// A title in capitals only ("BOOK I. OF THE KNOWLEDGE OF GOD") is shown in
/// title case in the contents; roman numerals stay as they are.
fn tidy_title(t: &str) -> String {
    let letters = || t.chars().filter(|c| c.is_alphabetic());
    if letters().count() < 2 || letters().any(|c| c.is_lowercase()) {
        return t.to_string();
    }
    const SMALL: [&str; 14] = ["a", "an", "and", "as", "at", "by", "for", "from", "in", "of", "on", "or", "the", "to"];
    let mut out = Vec::new();
    for (i, w) in t.split(' ').enumerate() {
        let core: String = w.chars().filter(|c| c.is_alphabetic()).collect();
        let roman = is_roman(&core);
        let small = i > 0 && SMALL.contains(&core.to_lowercase().as_str());
        out.push(if roman {
            w.to_string()
        } else if small {
            w.to_lowercase()
        } else {
            let mut s = String::new();
            let mut first = true;
            for ch in w.chars() {
                if first && ch.is_alphabetic() {
                    s.push(ch);
                    first = false;
                } else {
                    s.extend(ch.to_lowercase());
                }
            }
            s
        });
    }
    out.join(" ")
}

/// Sections longer than this are split at their own headings, when the
/// contents leave out the chapters inside them.
const SPLIT_WORDS: usize = 12_000;

/// Split long sections at the headings in their text (at least three), into
/// subsections titled by those headings, placed before any subsections the
/// section already has. Returns the new
/// sections and where each old one went.
fn split_long(sections: Vec<Section>) -> (Vec<Section>, Vec<usize>) {
    let mut out = Vec::with_capacity(sections.len());
    let mut moved = Vec::with_capacity(sections.len());
    for mut s in sections {
        moved.push(out.len());
        let words: usize = s.runs.iter().map(|r| r.text.split_whitespace().count()).sum();
        let heading = |r: &sheaf_import_commentary::Run| r.block == Some("heading");
        let starts: Vec<usize> = (1..s.runs.len())
            .filter(|&j| heading(&s.runs[j]) && s.runs[j].break_before == Some("par") && !heading(&s.runs[j - 1]))
            .collect();
        if words <= SPLIT_WORDS || starts.len() < 3 {
            out.push(s);
            continue;
        }
        let mut rest = s.runs.split_off(starts[0]);
        let depth = s.depth + 1;
        out.push(s);
        for k in 0..starts.len() {
            let len = starts.get(k + 1).map(|&e| e - starts[k]);
            let tail = match len {
                Some(n) => rest.split_off(n),
                None => Vec::new(),
            };
            let runs = std::mem::replace(&mut rest, tail);
            let title: Vec<&str> = runs.iter().take_while(|r| heading(r)).map(|r| r.text.as_str()).collect();
            let mut title = title.join(" ");
            if title.chars().count() > 120 {
                title = title.chars().take(119).collect::<String>() + "…";
            }
            out.push(Section { title, depth, runs, ..Default::default() });
        }
    }
    (out, moved)
}

/// A label that only numbers what follows: "II", "3.", "Chapter IV", "Part 2".
fn is_number_label(t: &str) -> bool {
    let words: Vec<&str> = t.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).filter(|w| !w.is_empty()).collect();
    let number = |w: &str| w.chars().all(|c| c.is_ascii_digit()) || is_roman(&w.to_ascii_uppercase());
    match words.as_slice() {
        [n] => number(n),
        [kind, n] => {
            matches!(kind.to_lowercase().as_str(), "chapter" | "chap" | "part" | "book" | "section" | "lesson" | "letter" | "sermon" | "canto" | "article")
                && number(n)
        }
        _ => false,
    }
}

/// A well-formed roman numeral (so "CIVIL" and "DID" are words).
fn is_roman(w: &str) -> bool {
    let value = |c| match c {
        'I' => Some(1),
        'V' => Some(5),
        'X' => Some(10),
        'L' => Some(50),
        'C' => Some(100),
        'D' => Some(500),
        'M' => Some(1000),
        _ => None,
    };
    let Some(v) = w.chars().map(value).collect::<Option<Vec<u32>>>() else { return false };
    let n: i64 = v.iter().enumerate().map(|(i, &x)| if v.get(i + 1).is_some_and(|&y| y > x) { -(x as i64) } else { x as i64 }).sum();
    if !(1..4000).contains(&n) {
        return false;
    }
    let mut n = n as u32;
    let mut back = String::new();
    for (k, r) in [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while n >= k {
            back.push_str(r);
            n -= k;
        }
    }
    back == w
}

fn finish(laid: html::Laid, title: &str, stats: &mut Stats) -> Vec<Section> {
    let (mut sections, moved) = split_long(laid.sections);
    let laid_anchors: HashMap<_, usize> = laid.anchors.into_iter().map(|(t, i)| (t, moved[i])).collect();
    sections[0].title = if title.is_empty() { "Beginning".into() } else { title.to_string() };
    for s in &mut sections {
        s.title = tidy_title(&s.title);
    }
    let empty = |s: &Section| s.runs.iter().all(|r| r.block == Some("heading"));
    let n = sections.len();
    // a short label with nothing under it ("II", then "SELF-EXERTION") joins the
    // section after it: "II Self-Exertion"
    let mut merged = vec![false; n];
    for i in 1..n.saturating_sub(1) {
        let (a, b) = (&sections[i], &sections[i + 1]);
        if empty(a) && b.depth == a.depth && !empty(b) && is_number_label(&a.title) {
            let runs = std::mem::take(&mut sections[i].runs);
            let label = sections[i].title.clone();
            let b = &mut sections[i + 1];
            b.runs.splice(0..0, runs);
            if !b.title.starts_with(&label) {
                b.title = format!("{label} {}", b.title);
            }
            merged[i] = true;
        }
    }
    // a section with only a heading is kept when a subsection under it has text
    let mut text_under = vec![false; n];
    for i in (0..n).rev() {
        let mut j = i + 1;
        while j < n && sections[j].depth > sections[i].depth {
            if !empty(&sections[j]) {
                text_under[i] = true;
                break;
            }
            j += 1;
        }
    }
    let keep: Vec<bool> = (0..n).map(|i| !merged[i] && (!empty(&sections[i]) || text_under[i])).collect();
    // an endnotes page whose notes now sit in the text, or Gutenberg's licence
    // heading (its text is left out as boilerplate)
    let furniture = |s: &Section| {
        let t = s.title.trim_end_matches([':', '.']).to_lowercase();
        matches!(t.as_str(), "endnotes" | "footnotes" | "notes") || t.starts_with("the full project gutenberg")
    };
    let mut new_index = vec![None; n];
    let mut k = 0;
    // a section with only a heading: its heading lines go to the next section
    // kept, so no text is lost
    let mut carried: Vec<sheaf_import_commentary::Run> = Vec::new();
    let mut carried_from: Vec<usize> = Vec::new();
    for i in 0..n {
        if keep[i] {
            if !carried.is_empty() {
                sections[i].runs.splice(0..0, std::mem::take(&mut carried));
            }
            for j in carried_from.drain(..) {
                new_index[j] = Some(k);
            }
            new_index[i] = Some(k);
            k += 1;
        } else if merged[i] {
        } else if !sections[i].runs.is_empty() && !furniture(&sections[i]) {
            stats.headings_kept.push(sections[i].title.clone());
            carried.extend(std::mem::take(&mut sections[i].runs));
            carried_from.push(i);
        } else if i > 0 || !sections[i].runs.is_empty() {
            stats.empty_sections.push(sections[i].title.clone());
        }
    }
    // the last ones join the end of the book
    if !carried.is_empty() {
        match (0..n).rev().find(|&i| keep[i]) {
            Some(last) => {
                if let Some(first) = carried.first_mut() {
                    first.break_before.get_or_insert("par");
                }
                sections[last].runs.extend(carried);
                for j in carried_from {
                    new_index[j] = new_index[last];
                }
            }
            None => return Vec::new(),
        }
    }
    // links to a merged label lead to the section it joined
    for i in (0..n).rev() {
        if merged[i] {
            new_index[i] = new_index[i + 1];
        }
    }
    // a link to a dropped section goes nowhere: its text stays, unlinked
    let anchor_to: HashMap<String, usize> = laid_anchors
        .iter()
        .filter_map(|((doc, id), &s)| new_index[s].map(|ni| (format!("anchor:{doc}#{}", id.clone().unwrap_or_default()), ni)))
        .collect();
    let mut out: Vec<Section> = sections.into_iter().zip(keep).filter(|(_, k)| *k).map(|(s, _)| s).collect();
    for s in &mut out {
        for r in &mut s.runs {
            r.refs = r
                .refs
                .iter()
                .filter_map(|x| match x.strip_prefix("anchor:") {
                    Some(_) => anchor_to.get(x).map(|i| format!("section:{i}")),
                    None => Some(x.clone()),
                })
                .collect();
        }
    }
    // after dropping, a first section may now sit deeper than the top
    if let Some(first) = out.first_mut() {
        first.depth = 0;
    }
    let mut prev = 0;
    for s in &mut out {
        s.depth = s.depth.min(prev + 1);
        prev = s.depth;
    }
    out
}

/// Link the references a paragraph's text holds across its runs (a book's
/// name in small capitals, its numbers not): the text is read a run at a
/// time, so they aren't found there. A reference is linked only where none of
/// its runs links anything yet and no note is marked inside it; the runs are
/// cut at its ends. Returns how many were linked.
fn link_across(runs: &mut Vec<sheaf_import_commentary::Run>) -> usize {
    let mut out = Vec::with_capacity(runs.len());
    let mut linked = 0;
    let mut i = 0;
    while i < runs.len() {
        let mut j = i + 1;
        while j < runs.len() && runs[j].break_before.is_none() && runs[j].block == runs[i].block && runs[j].table == runs[i].table && runs[j].cell.is_none() {
            j += 1;
        }
        let para = &runs[i..j];
        let mut text = String::new();
        let mut at = Vec::with_capacity(para.len());
        for (k, r) in para.iter().enumerate() {
            at.push(text.len());
            text.push_str(&r.text);
            if r.space && k + 1 < para.len() {
                text.push(' ');
            }
        }
        let mut links: Vec<(usize, usize, String)> = Vec::new();
        // where the reference a list's item belongs to starts (its book's name)
        let mut named = 0;
        for f in sheaf_refs::prose::find(&text) {
            if !text[f.start..].starts_with(|c: char| c.is_ascii_digit()) {
                named = f.start;
            }
            let run = |b: usize| at.partition_point(|&a| a <= b) - 1;
            let (first, last) = (run(f.start), at.partition_point(|&a| a < f.end) - 1);
            // nothing linked in it yet, and no note marked inside it, nor
            // between it and its book's name (`Deut. 7. 4, 5.[note] 2. In the New…`)
            let free = para[first..=last].iter().all(|r| r.refs.is_empty()) && para[run(named.min(f.start))..last].iter().all(|r| r.footnotes.is_empty());
            if free {
                links.push((f.start, f.end, f.osis));
            }
        }
        if links.is_empty() {
            out.extend_from_slice(para);
        } else {
            linked += links.len();
            for (k, r) in para.iter().enumerate() {
                let (a, b) = (at[k], at[k] + r.text.len());
                // where this run is cut, in its own text
                let mut cuts: Vec<usize> = links.iter().flat_map(|l| [l.0, l.1]).filter(|&c| c > a && c < b).map(|c| c - a).collect();
                cuts.sort_unstable();
                cuts.dedup();
                let mut from = 0;
                let n = cuts.len();
                for (m, to) in cuts.into_iter().chain([r.text.len()]).enumerate() {
                    let mut piece = r.clone();
                    piece.text = r.text[from..to].to_string();
                    if m > 0 {
                        piece.break_before = None;
                        piece.pages.clear();
                        piece.cell = None;
                    }
                    if m < n {
                        piece.space = false;
                        piece.footnotes.clear();
                        piece.note_marks.clear();
                    }
                    let (pa, pb) = (a + from, a + to);
                    if let Some(l) = links.iter().find(|l| l.0 <= pa && pb <= l.1) {
                        piece.refs = vec![l.2.clone()];
                    }
                    // a cut at a space: the space goes with the piece before
                    if piece.text.ends_with(' ') {
                        piece.text.pop();
                        piece.space = true;
                    }
                    if piece.text.starts_with(' ') {
                        piece.text.remove(0);
                        if let Some(prev) = out.last_mut() {
                            let prev: &mut sheaf_import_commentary::Run = prev;
                            prev.space = true;
                        }
                    }
                    if !piece.text.is_empty() {
                        out.push(piece);
                    }
                    from = to;
                }
            }
        }
        i = j;
    }
    *runs = out;
    linked
}

/// How a converted book may be used: never guessed.
#[derive(Debug, Clone)]
pub struct Licence {
    /// SPDX expression, e.g. `LicenseRef-public-domain`, `CC0-1.0`.
    pub spdx: String,
    /// `license.permitted_uses`, e.g. `display` or
    /// `display,redistribute,modify,commercial,ai-ingest`.
    pub permitted_uses: String,
    pub notes: Option<String>,
    pub attribution: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Naming {
    /// Resource id; derived from the EPUB's identifier when not given.
    pub id: Option<String>,
    pub title: Option<String>,
    /// Short label for tabs.
    pub abbrev: Option<String>,
    /// `provenance.source`; the EPUB's identifier when not given.
    pub source: Option<String>,
    /// `resource.version`; the EPUB's modification date when not given.
    pub version: Option<String>,
    /// `book.published`: the year of the edition the text comes from.
    pub published: Option<String>,
}

/// A resource id from the EPUB's identifier: `org.standardebooks.<author>.<title>`
/// for an address, `local.epub.<title>` otherwise.
pub fn default_id(m: &Meta) -> String {
    let slug = |s: &str| {
        let s: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
    };
    if let Some(url) = m.identifier.as_deref().and_then(|i| i.strip_prefix("https://").or_else(|| i.strip_prefix("http://"))) {
        let (host, path) = url.split_once('/').unwrap_or((url, ""));
        let mut parts: Vec<String> = host.trim_start_matches("www.").split('.').rev().map(slug).collect();
        parts.extend(path.split('/').filter(|p| !p.is_empty() && *p != "ebooks").map(slug));
        if parts.len() > 2 {
            return parts.join(".");
        }
    }
    format!("local.epub.{}", slug(&m.title))
}

/// A short label: the initials of the title's main words (`The Pilgrim's
/// Progress` → `PP`).
pub fn default_abbrev(title: &str) -> String {
    const SMALL: &[&str] = &["the", "a", "an", "of", "and", "in", "on", "to", "for", "or", "from", "with", "by", "at"];
    let a: String = title
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|w| !SMALL.contains(&w.to_lowercase().as_str()))
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .flat_map(char::to_uppercase)
        .take(6)
        .collect();
    if a.is_empty() { "BOOK".into() } else { a }
}

/// The `sheaf_meta` rows for a book.
pub fn meta_rows(b: &Book, licence: &Licence, naming: &Naming) -> Result<Vec<(String, String)>> {
    let m = &b.meta;
    let title = naming.title.clone().unwrap_or_else(|| m.title.clone());
    if title.is_empty() {
        return Err(Error::Invalid("the EPUB has no title: give one with --title".into()));
    }
    let id = naming.id.clone().unwrap_or_else(|| default_id(m));
    let language = m.language.split('-').next().unwrap_or("").to_lowercase();
    if language.is_empty() {
        return Err(Error::Invalid("the EPUB doesn't say its language".into()));
    }
    let source = naming.source.clone().or_else(|| m.identifier.clone()).unwrap_or_else(|| "an EPUB file".into());
    let version = naming.version.clone().or_else(|| m.modified.clone()).unwrap_or_else(|| "1".into());
    let mut rows: Vec<(String, String)> = vec![
        ("resource.id".into(), id),
        ("resource.version".into(), version.clone()),
        ("resource.title".into(), title.clone()),
        ("resource.abbreviation".into(), naming.abbrev.clone().unwrap_or_else(|| default_abbrev(&title))),
        ("resource.language".into(), language),
        ("license.spdx".into(), licence.spdx.clone()),
        ("license.permitted_uses".into(), licence.permitted_uses.clone()),
        ("provenance.source".into(), source),
        ("provenance.revision".into(), version),
        ("provenance.converter".into(), concat!("sheaf-import-epub ", env!("CARGO_PKG_VERSION")).into()),
        ("text.direction".into(), if m.rtl { "rtl" } else { "ltr" }.into()),
        ("text.normalization".into(), "source".into()),
    ];
    let mut notes: Vec<String> = licence.notes.iter().cloned().collect();
    if let Some(r) = &m.rights {
        notes.push(format!("The EPUB says: {r}"));
    }
    if !notes.is_empty() {
        rows.push(("license.notes".into(), notes.join("\n\n")));
    }
    let mut add = |k: &str, v: Option<String>| {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            rows.push((k.into(), v));
        }
    };
    add("license.attribution", licence.attribution.clone());
    add("book.author", Some(m.authors.join("; ")));
    add("book.translator", Some(m.translators.join("; ")));
    add("book.editor", Some(m.editors.join("; ")));
    add("book.description", m.description.clone());
    add("book.published", naming.published.clone());
    add("provenance.publisher", m.publisher.clone());
    add("provenance.text_source", Some(m.sources.join(" ")));
    add("resource.cover", b.cover.clone());
    Ok(rows)
}

/// Write a converted book. The section scheme is `book.<last part of the id>`.
pub fn write(b: &Book, licence: &Licence, naming: &Naming, out: &Path) -> Result<Written> {
    let rows = meta_rows(b, licence, naming)?;
    let id = &rows[0].1;
    let slug: String = id.rsplit('.').next().unwrap_or(id).chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    if out.exists() {
        std::fs::remove_file(out)?;
    }
    // the first section is named after the book: use the title given
    if let Some(t) = &naming.title
        && b.sections.first().is_some_and(|s| s.title == b.meta.title)
    {
        let mut sections = b.sections.clone();
        sections[0].title = t.clone();
        return Ok(sheaf_import_commentary::write_book_with(&sections, &b.pictures, &rows, &slug, out)?);
    }
    Ok(sheaf_import_commentary::write_book_with(&b.sections, &b.pictures, &rows, &slug, out)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capital_titles_become_title_case() {
        assert_eq!(tidy_title("BOOK I"), "Book I");
        assert_eq!(tidy_title("THE CONFESSIONS OF SAINT AUGUSTINE"), "The Confessions of Saint Augustine");
        assert_eq!(tidy_title("CHAPTER XIV. OF THE CREATION"), "Chapter XIV. of the Creation");
        assert_eq!(tidy_title("“I AM” AND GOD’S WILL"), "“I Am” and God’s Will");
        assert_eq!(tidy_title("Book I: Of God"), "Book I: Of God");
        assert_eq!(tidy_title("I"), "I");
        assert_eq!(tidy_title("CIVIL AND LIVID"), "Civil and Livid");
        assert_eq!(tidy_title("PART XLIV"), "Part XLIV");
    }

    #[test]
    fn number_labels() {
        for t in ["II", "3.", "Chapter IV", "PART 2", "xii"] {
            assert!(is_number_label(t), "{t}");
        }
        for t in ["Endnotes", "Or", "Preface", "Chapter One", "The End"] {
            assert!(!is_number_label(t), "{t}");
        }
    }

    #[test]
    fn ids_and_labels() {
        let m = Meta { identifier: Some("https://standardebooks.org/ebooks/john-bunyan/the-pilgrims-progress".into()), title: "The Pilgrim’s Progress".into(), ..Meta::default() };
        assert_eq!(default_id(&m), "org.standardebooks.john-bunyan.the-pilgrims-progress");
        let m = Meta { identifier: Some("urn:uuid:1234".into()), title: "Abide in Christ".into(), ..Meta::default() };
        assert_eq!(default_id(&m), "local.epub.abide-in-christ");
        assert_eq!(default_abbrev("The Pilgrim’s Progress"), "PP");
        assert_eq!(default_abbrev("Institutes of the Christian Religion"), "ICR");
    }
}
