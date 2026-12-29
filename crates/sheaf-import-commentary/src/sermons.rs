//! Sermons in Project Gutenberg's plain text as a commentary (SPEC.md §12),
//! laid out as Alexander Maclaren's *Expositions of Holy Scripture* are:
//! each volume a title page, then `CONTENTS` listing every sermon as
//! `TITLE (passage)` (wrapped over lines or not, a page number after it or
//! not, under the books' or parts' names or not), then the sermons in that
//! order, each headed by its title in capitals and opened by its text, a
//! paragraph ending `--Mark i. 1`.
//!
//! Every sermon becomes an entry at the passages its contents line names
//! (the first in [`Entry::passage`], the rest in [`Book::also`]), its title
//! a `heading`, its text a `passage` block. Each volume's title page and
//! contents (as printed, page numbers too) are entries without a passage,
//! and so are transcribers' notes. A book's name printed over its first
//! sermon is a heading in that sermon.
//!
//! The reader is strict and reports every problem together: a contents line
//! it can't read, a passage that isn't a reference, a title not found as a
//! heading in its order, an underscore (italics) or a note marker left
//! unpaired, three hyphens, or Gutenberg's markup for Greek. Mend the
//! transcription from the printing with [`Options::corrections`] (rows
//! whose place is the file's name without `.txt`); where the printing's
//! contents name a sermon otherwise than its heading, say so in
//! [`Options::headings`].
//!
//! Gutenberg's header and licence are left out; its producers' credit is
//! kept in [`Book::credits`]. Transcribers' separators (`*  *  *` before a
//! title page, a note or the contents) and their `END OF VOL.` lines are
//! left out and counted. `--` is written `—`, and `----` `⸺`.

use std::path::Path;

use crate::corrections::{self, Correction};
use crate::{Entry, Error, Result, RunBuilder};

#[derive(Debug, Default, Clone)]
pub struct Options {
    pub corrections: Vec<Correction>,
    pub headings: Vec<Heading>,
    pub misprints: Vec<Misprint>,
    /// Don't link references found in the text.
    pub no_prose: bool,
}

/// A sermon the printing's contents name otherwise than its heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// The file's name without `.txt`.
    pub file: String,
    pub contents: String,
    pub heading: String,
    /// The row's line in its file, for messages.
    pub line: usize,
}

/// Read a TSV of `file`, the title in the contents, the heading as printed.
pub fn read_headings(path: &Path) -> Result<Vec<Heading>> {
    let text = std::fs::read_to_string(path)?;
    let mut out = Vec::new();
    for (i, l) in text.lines().enumerate() {
        if l.trim().is_empty() || l.starts_with('#') {
            continue;
        }
        match l.split('\t').collect::<Vec<_>>().as_slice() {
            [f, c, h] if !f.is_empty() && key(c) != key(h) && !key(c).is_empty() && !key(h).is_empty() => {
                out.push(Heading { file: f.to_string(), contents: c.to_string(), heading: h.to_string(), line: i + 1 })
            }
            _ => return Err(Error::Invalid(format!("{}:{}: want file, contents title, heading (and they must differ)", path.display(), i + 1))),
        }
    }
    Ok(out)
}

/// A reference the printing itself misprints (its contents' `Isaiah xlv.
/// 12, 13` for a sermon on xlvi. 12, 13): kept as printed, never linked and
/// never a passage of its sermon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misprint {
    /// The file's name without `.txt`.
    pub file: String,
    /// Words around it as the file has them (`--` for a dash), found in
    /// exactly one paragraph of the file.
    pub text: String,
    /// The passage the misprint reads as (`Isa.45.12-Isa.45.13`).
    pub reads: String,
    pub line: usize,
}

/// Read a TSV of `file`, the text as the file has it, the passage it
/// reads as, and a note saying what the printing should have had.
pub fn read_misprints(path: &Path) -> Result<Vec<Misprint>> {
    let text = std::fs::read_to_string(path)?;
    let mut out = Vec::new();
    for (i, l) in text.lines().enumerate() {
        if l.trim().is_empty() || l.starts_with('#') {
            continue;
        }
        match l.split('\t').collect::<Vec<_>>().as_slice() {
            [f, t, r, note] if !f.is_empty() && !t.trim().is_empty() && r.contains('.') && !note.trim().is_empty() => {
                out.push(Misprint { file: f.to_string(), text: printed(t), reads: r.to_string(), line: i + 1 })
            }
            _ => return Err(Error::Invalid(format!("{}:{}: want file, text, the passage it reads as, a note", path.display(), i + 1))),
        }
    }
    Ok(out)
}

/// Text as a marked paragraph has it: dashes read, spaces single.
fn printed(t: &str) -> String {
    t.replace("----", "⸺").replace("--", "—").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where the misprints of `stem` are in `text`: (start, end, row).
fn misprints_in(text: &str, stem: &str, opt: &Options) -> Vec<(usize, usize, usize)> {
    let text = text.to_string();
    let mut out = Vec::new();
    for (k, m) in opt.misprints.iter().enumerate().filter(|(_, m)| m.file == stem) {
        for (at, _) in text.match_indices(m.text.as_str()) {
            out.push((at, at + m.text.len(), k));
        }
    }
    out
}

/// A passage's book, and its first and last (chapter, verse).
type Ends = (String, (u32, u32), (u32, u32));

/// Is `p` within one of `ranges` (`Book.C.V` or `Book.C`, or ranges of them)?
fn covered(ranges: &[String], p: &str) -> bool {
    fn ends(s: &str) -> Option<Ends> {
        let (a, z) = s.split_once('-').unwrap_or((s, s));
        let one = |x: &str, last: bool| -> Option<(String, (u32, u32))> {
            let mut it = x.split('.');
            let (b, c) = (it.next()?.to_string(), it.next()?.parse().ok()?);
            let v = match it.next() {
                Some(v) => v.parse().ok()?,
                None if last => u32::MAX,
                None => 0,
            };
            Some((b, (c, v)))
        };
        let ((b, a), (b2, z)) = (one(a, false)?, one(z, true)?);
        (b == b2).then_some((b, a, z))
    }
    let Some((b, a, z)) = ends(p) else { return false };
    ranges.iter().filter_map(|r| ends(r)).any(|(rb, ra, rz)| rb == b && ra <= a && z <= rz)
}

#[derive(Debug, Default)]
pub struct Stats {
    pub files: usize,
    pub volumes: usize,
    pub sermons: usize,
    /// Title pages, contents and transcribers' notes.
    pub front: usize,
    /// Books' names printed over sermons, kept as headings.
    pub groups: usize,
    /// Sermons opened by their text (`--Mark i. 1`).
    pub mottos: usize,
    /// Sermons with no such text: where, and their titles.
    pub no_motto: Vec<String>,
    /// Sermons whose opening text cites other verses than the contents.
    pub motto_differs: Vec<String>,
    /// References left unlinked as the printing's misprints.
    pub misprints: usize,
    pub footnotes: usize,
    /// References found in the text and linked.
    pub found: usize,
    /// Paragraphs whose lines were kept (poetry, lists).
    pub lines_kept: usize,
    /// `--` written as `—`, and `----` as `⸺`.
    pub dashes: usize,
    pub long_dashes: usize,
    pub italics: usize,
    /// Greek words (put back from the printing), as `lang` `grc`.
    pub greek: usize,
    pub corrected: usize,
    /// Sermons whose contents title differs from their heading ([`Options::headings`]).
    pub headings: usize,
    /// Transcribers' separators and `END OF VOL.` lines left out.
    pub left_out: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Book {
    pub entries: Vec<Entry>,
    /// Each entry's passages after its first.
    pub also: Vec<Vec<String>>,
    /// Gutenberg's producers, as credited at the top of each file.
    pub credits: Vec<String>,
    pub stats: Stats,
    /// What failed, all of it, reported together.
    problems: Vec<String>,
    /// How often each misprint row was found.
    misprints_used: Vec<usize>,
}

/// A paragraph: lines between blank lines, as the file has them.
#[derive(Debug, Clone)]
struct Para {
    lines: Vec<String>,
    /// Its first line's number in the file.
    line: usize,
    /// Blank lines before it.
    gap: usize,
}

impl Para {
    /// Its text on one line: lines trimmed and joined by a space (none
    /// next to a dash).
    fn text(&self) -> String {
        let mut s = String::new();
        for l in &self.lines {
            let l = l.trim();
            if !s.is_empty() && !s.ends_with("--") && !l.starts_with("--") {
                s.push(' ');
            }
            s.push_str(l);
        }
        s
    }

    fn key(&self) -> String {
        key(&self.text())
    }

    fn indented(&self) -> bool {
        self.lines.iter().all(|l| l.starts_with(' '))
    }

    fn is_break(&self) -> bool {
        let t = self.text();
        t.contains('*') && t.chars().all(|c| c == '*' || c.is_whitespace())
    }

    /// One line, in capitals.
    fn is_caps_line(&self) -> bool {
        let t = self.text();
        self.lines.len() == 1 && t.chars().any(char::is_alphabetic) && t == t.to_uppercase()
    }

    fn end_of_volume(&self) -> bool {
        self.key().starts_with("ENDOFVOL")
    }
}

/// What a title is compared by: its letters and digits, in capitals, with
/// notes and their markers left out.
fn key(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        push_key(&mut out, &rest[..i]);
        match rest[i..].find(']') {
            Some(j) => rest = &rest[i + j + 1..],
            None => {
                rest = &rest[i..];
                break;
            }
        }
    }
    push_key(&mut out, rest);
    out
}

fn push_key(out: &mut String, s: &str) {
    out.extend(s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase));
}

/// A sermon as the contents list it.
#[derive(Debug, Clone)]
struct Item {
    title: String,
    /// The passage as printed.
    printed: String,
    passages: Vec<String>,
    /// Its page number, when the contents give one.
    page: Option<String>,
    /// The books' or parts' names printed over it in the contents.
    groups: Vec<String>,
    line: usize,
}

fn paragraphs(text: &str, first_line: usize) -> Vec<Para> {
    let mut out: Vec<Para> = Vec::new();
    let mut cur: Option<Para> = None;
    let mut gap = 0;
    for (i, l) in text.split('\n').enumerate() {
        if l.trim().is_empty() {
            out.extend(cur.take());
            gap += 1;
        } else {
            cur.get_or_insert_with(|| Para { lines: Vec::new(), line: first_line + i, gap: std::mem::take(&mut gap) }).lines.push(l.trim_end().to_string());
        }
    }
    out.extend(cur);
    out
}

/// The passages a contents line names: every reference in it, verses next
/// to each other joined into ranges. Maclaren's own forms are read too:
/// verses of the same chapter after a semicolon (`xix. 20-22; 28-37`, `5
/// and 6`) and a range into another chapter (`i. 26--ii. 3`). Anything else
/// but punctuation and the versions quoted (`R.V.`) fails.
pub fn passages(s: &str) -> std::result::Result<Vec<String>, String> {
    let loose = loosen(s);
    let s = loose.as_str();
    let found = sheaf_refs::prose::find(s);
    let Some(first) = found.first() else {
        return Err(format!("no reference in {s:?}"));
    };
    if s[..first.start].chars().any(|c| !c.is_whitespace()) {
        return Err(format!("{s:?}: not read as references: {:?}", s[..first.start].trim()));
    }
    let mut out: Vec<String> = Vec::new();
    let mut at = first.start;
    for (i, f) in found.iter().enumerate() {
        if i > 0 {
            gap(&mut out, &s[at..f.start]).map_err(|e| format!("{s:?}: {e}"))?;
        }
        push(&mut out, f.osis.clone());
        at = f.end;
    }
    gap(&mut out, &s[at..]).map_err(|e| format!("{s:?}: {e}"))?;
    Ok(out)
}

/// The printings' own slips in references, read as meant: a chapter with
/// no point after it (`xxxi 10-31`, `xxvi, 1-2`) and a book's name with a
/// comma after it (`MATT, xviii. 8`). Only references are read with it; the
/// text keeps what was printed.
fn loosen(s: &str) -> String {
    let words: Vec<&str> = s.split(' ').collect();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    for (i, w) in words.iter().enumerate() {
        let next = words.get(i + 1).copied().unwrap_or("");
        let bare = w.trim_end_matches(',');
        let chapter_next = roman(next.trim_end_matches(['.', ','])).is_some();
        if w.ends_with(',') && bare.len() >= 3 && bare.chars().all(char::is_alphabetic) && roman(bare).is_none() && chapter_next {
            out.push(bare.to_string());
        } else if roman(bare).is_some() && !w.ends_with('.') && next.starts_with(|c: char| c.is_ascii_digit()) && i > 0 {
            out.push(format!("{bare}."));
        } else {
            out.push((*w).to_string());
        }
    }
    out.join(" ")
}

fn push(out: &mut Vec<String>, osis: String) {
    if let Some(prev) = out.last_mut()
        && let Some(joined) = join(prev, &osis)
    {
        *prev = joined;
        return;
    }
    out.push(osis);
}

/// `Mark.1.5` and `Mark.1.6` (or `Mark.1.6-Mark.1.9`) as one range.
fn join(a: &str, b: &str) -> Option<String> {
    let (a0, a1) = a.split_once('-').unwrap_or((a, a));
    let (b0, b1) = b.split_once('-').unwrap_or((b, b));
    let verse = |s: &str| -> Option<(String, u32)> {
        let (head, v) = s.rsplit_once('.')?;
        head.contains('.').then_some(())?;
        Some((head.to_string(), v.parse().ok()?))
    };
    let ((ha, va), (hb, vb)) = (verse(a1)?, verse(b0)?);
    (ha == hb && vb == va + 1).then(|| format!("{a0}-{b1}"))
}

/// Read what lies between two references (or after the last).
fn gap(out: &mut Vec<String>, g: &str) -> std::result::Result<(), String> {
    let mut g = g.to_string();
    for v in ["R.V. margin", "R.V.", "A.V.", "R. V.", "A. V."] {
        g = g.replace(v, " ");
    }
    // a version in brackets: `(R.V.)`
    while let Some(a) = g.find('(') {
        let Some(z) = g[a..].find(')').map(|z| a + z) else { break };
        if !g[a + 1..z].trim().is_empty() {
            break;
        }
        g.replace_range(a..=z, " ");
    }
    let b = g.as_bytes();
    let mut i = 0;
    let num = |i: &mut usize| -> Option<u32> {
        let s = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        g[s..*i].parse().ok()
    };
    let bad = |i: usize| format!("not read as references: {:?}", g[i..].trim());
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() || matches!(c, b',' | b';' | b'.') {
            i += 1;
        } else if g[i..].starts_with("and") && g[i + 3..].starts_with(char::is_whitespace) {
            i += 3;
        } else if c == b'-' {
            // a range into another chapter: `--ii. 3`
            let s = i;
            while i < b.len() && b[i] == b'-' {
                i += 1;
            }
            let r = i;
            while i < b.len() && b[i].is_ascii_alphabetic() {
                i += 1;
            }
            let ch = roman(&g[r..i]).ok_or_else(|| bad(s))?;
            if !g[i..].starts_with(". ") {
                return Err(bad(s));
            }
            i += 2;
            let v = num(&mut i).ok_or_else(|| bad(s))?;
            let last = out.last_mut().ok_or_else(|| bad(s))?;
            let start = last.split('-').next().unwrap_or_default().to_string();
            if start.matches('.').count() != 2 {
                return Err(bad(s));
            }
            let book = start.split('.').next().unwrap_or_default().to_string();
            *last = format!("{start}-{book}.{ch}.{v}");
        } else if c.is_ascii_digit() {
            // verses of the same chapter
            let s = i;
            let a = num(&mut i).ok_or_else(|| bad(s))?;
            let ch = out
                .last()
                .and_then(|l| l.rsplit('-').next())
                .and_then(|e| e.rsplit_once('.'))
                .map(|(h, _)| h.to_string())
                .filter(|h| h.contains('.'))
                .ok_or_else(|| bad(s))?;
            let z = if g[i..].starts_with('-') && g[i + 1..].starts_with(|c: char| c.is_ascii_digit()) {
                i += 1;
                num(&mut i).ok_or_else(|| bad(s))?
            } else {
                a
            };
            if z < a {
                return Err(bad(s));
            }
            push(out, if z == a { format!("{ch}.{a}") } else { format!("{ch}.{a}-{ch}.{z}") });
        } else {
            return Err(bad(i));
        }
    }
    Ok(())
}

/// A chapter in Roman numerals, all one case.
fn roman(w: &str) -> Option<u32> {
    if w.is_empty() || !(w.chars().all(|c| "ivxlc".contains(c)) || w.chars().all(|c| "IVXLC".contains(c))) {
        return None;
    }
    let val = |c: char| match c.to_ascii_lowercase() {
        'i' => 1,
        'v' => 5,
        'x' => 10,
        'l' => 50,
        _ => 100,
    };
    let v: Vec<i64> = w.chars().map(val).collect();
    let n: i64 = v.iter().enumerate().map(|(k, &x)| if v.get(k + 1).is_some_and(|&y| y > x) { -x } else { x }).sum();
    u32::try_from(n).ok().filter(|n| (1..=150).contains(n))
}

/// Read a contents list from `paras`: the items, and how many paragraphs
/// it took (it ends where the first item's title begins as a heading, or
/// the books' names printed over it). Items are read from each
/// paragraph's text, so a list reflowed into one paragraph reads too.
fn contents(paras: &[Para], name: &str, book: &mut Book) -> Result<(Vec<Item>, usize)> {
    let mut items: Vec<Item> = Vec::new();
    let mut groups: Vec<String> = Vec::new();
    // paragraphs read as names since the last item
    let mut named = 0;
    for (n, p) in paras.iter().enumerate() {
        if let Some(first) = items.first()
            && p.key() == key(&first.title)
        {
            if !groups.is_empty() && !paras[n - named..n].iter().all(Para::is_caps_line) {
                return Err(Error::Invalid(format!("{name}:{}: contents end with {groups:?}, which isn't a heading", p.line)));
            }
            return Ok((items, n - named));
        }
        if p.is_break() {
            book.stats.left_out.push(format!("{name}:{} {:?}", p.line, p.text()));
            continue;
        }
        let text = p.lines.iter().map(|l| l.trim()).filter(|l| *l != "PAGE").collect::<Vec<_>>().join(" ");
        let mut at = 0;
        let mut had = false;
        while let Some(open) = text[at..].find('(').map(|o| at + o) {
            let Some(close) = closing(&text, open) else {
                book.problems.push(format!("{name}:{}: contents: a parenthesis not closed: {:?}", p.line, &text[open..]));
                break;
            };
            let mut title = text[at..open].trim();
            // the page number of the item before
            if had
                && let Some((num, rest)) = title.split_once(' ')
                && num.chars().all(|c| c.is_ascii_digit())
                && let Some(prev) = items.last_mut()
            {
                prev.page = Some(num.to_string());
                title = rest.trim();
            }
            let refs = &text[open + 1..close];
            let ps = passages(refs).unwrap_or_else(|e| {
                book.problems.push(format!("{name}:{}: contents: {e}", p.line));
                Vec::new()
            });
            if title.is_empty() {
                book.problems.push(format!("{name}:{}: contents: no title before ({refs})", p.line));
            }
            items.push(Item { title: title.to_string(), printed: refs.to_string(), passages: ps, page: None, groups: std::mem::take(&mut groups), line: p.line });
            named = 0;
            at = close + 1;
            had = true;
        }
        let rest = text[at..].trim();
        if had {
            let rest = rest.strip_prefix('.').unwrap_or(rest).trim();
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                items.last_mut().expect("had").page = Some(rest.to_string());
            } else if !rest.is_empty() {
                book.problems.push(format!("{name}:{}: contents: {rest:?} has no passage", p.line));
            }
        } else {
            groups.push(rest.to_string());
            named += 1;
        }
    }
    Err(Error::Invalid(format!("{name}: the contents' first sermon {:?} is never found as a heading", items.first().map_or("(none)", |i| i.title.as_str()))))
}

/// The `)` closing the `(` at `open`.
fn closing(t: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in t[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// The reference a sermon's opening text ends with: after a dash
/// (`…--Mark i. 1.`, `…'-GENESIS xxii. 14.`), or after the quotation's end
/// (`…' PSALM xix. 12.`), or a reference printed in capitals after the
/// text's last words (`…of salvation. ISAIAH xii. 3.`). The error says why
/// the last paragraph tried isn't one.
fn motto_ref(text: &str) -> std::result::Result<Vec<String>, String> {
    let t = text.trim_end();
    let tail = |at: usize| -> std::result::Result<Vec<String>, String> {
        // a quotation mark printed after the reference (`1-10.'`) is no part of it
        let tail = t[at..].trim_start_matches(['-', '—']).trim().trim_end_matches('\'');
        let tail = tail.strip_prefix("ST. ").unwrap_or(tail);
        if tail.is_empty() || tail.len() > 80 {
            return Err(format!("no reference at the end: {:?}", &t[t.floor_char_boundary(t.len().saturating_sub(60))..]));
        }
        passages(tail)
    };
    let mut tried: Option<String> = None;
    let mut attempt = |at: usize| match tail(at) {
        Ok(v) => Some(v),
        Err(e) => {
            tried.get_or_insert(e);
            None
        }
    };
    // after a dash: `--`, `—`, or one hyphen after the quotation (`'-`)
    let single = t
        .match_indices('-')
        .map(|(i, _)| i)
        .rfind(|&i| t[..i].trim_end().ends_with(['\'', '.', ',', '!', '?']) && t[i + 1..].starts_with(|c: char| c.is_alphanumeric()));
    for at in [t.rfind("--"), t.rfind('—'), single].into_iter().flatten() {
        if let Some(v) = attempt(at) {
            return Ok(v);
        }
    }
    // after the quotation's end
    if t.starts_with(['\'', '.'])
        && let Some(at) = t.rfind("' ")
        && let Some(v) = attempt(at + 1)
    {
        return Ok(v);
    }
    // a reference in capitals after the text's last words
    let found = sheaf_refs::prose::find(t);
    let caps = found.iter().rev().find(|f| {
        let w: String = t[f.start..].chars().skip_while(|c| c.is_ascii_digit() || *c == ' ').take_while(|c| c.is_alphabetic()).collect();
        w.chars().count() >= 3 && w.chars().all(char::is_uppercase) && t[..f.start].trim_end().ends_with(['.', '!', '?', ',', '\''])
    });
    if let Some(f) = caps
        && let Some(v) = attempt(f.start)
    {
        return Ok(v);
    }
    Err(tried.unwrap_or_else(|| format!("no reference at the end: {:?}", &t[t.floor_char_boundary(t.len().saturating_sub(60))..])))
}

/// A paragraph's text with its marks read: italics, notes, line breaks.
struct Marked {
    text: String,
    italic: Vec<(usize, usize)>,
    /// A note after the text up to here.
    notes: Vec<(usize, String)>,
    /// Numbered note markers (`[1]`) after the text up to here.
    markers: Vec<(usize, String)>,
    /// Where a kept line break is (a space in `text`).
    lines: Vec<usize>,
}

fn marks(p: &Para, keep_lines: bool, name: &str, st: &mut Stats) -> Result<Marked> {
    marks_with(p, keep_lines, true, name, st)
}

/// [`marks`]; with `italics` false an underscore is text (a transcriber's
/// note quoting the transcription's own marks).
fn marks_with(p: &Para, keep_lines: bool, italics: bool, name: &str, st: &mut Stats) -> Result<Marked> {
    let src = if keep_lines { p.lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join("\n") } else { p.text() };
    let at = |i: usize| format!("{name}:{}", p.line + src[..i].matches('\n').count());
    if let Some(i) = src.find("[Greek") {
        return Err(Error::Invalid(format!("{}: Gutenberg's transliterated Greek: put back the Greek as printed (--corrections)", at(i))));
    }
    let mut m = Marked { text: String::new(), italic: Vec::new(), notes: Vec::new(), markers: Vec::new(), lines: Vec::new() };
    let mut italic: Option<usize> = None;
    let mut pos = 0;
    while let Some(c) = src[pos..].chars().next() {
        let rest = &src[pos..];
        if rest.starts_with("[Footnote:") {
            let end = rest.find(']').ok_or_else(|| Error::Invalid(format!("{}: a [Footnote: not closed in its paragraph", at(pos))))?;
            let note = rest["[Footnote:".len()..end].trim();
            if note.contains('[') || note.contains('_') {
                return Err(Error::Invalid(format!("{}: marks inside a note: {note:?}", at(pos))));
            }
            let t = m.text.trim_end().len();
            m.text.truncate(t);
            m.notes.push((m.text.len(), note.split_whitespace().collect::<Vec<_>>().join(" ")));
            st.footnotes += 1;
            pos += end + 1;
            continue;
        }
        if c == '['
            && let Some(end) = rest.find(']')
            && end > 1
            && rest[1..end].chars().all(|c| c.is_ascii_digit())
        {
            m.markers.push((m.text.len(), rest[1..end].to_string()));
            pos += end + 1;
            continue;
        }
        if c == '_' && italics {
            match italic.take() {
                None => italic = Some(m.text.len()),
                Some(s) => {
                    m.italic.push((s, m.text.len()));
                    st.italics += 1;
                }
            }
        } else if c == '\n' {
            m.lines.push(m.text.len());
            m.text.push(' ');
        } else if rest.starts_with("----") && !rest.starts_with("-----") {
            m.text.push('⸺');
            st.long_dashes += 1;
            pos += 4;
            continue;
        } else if rest.starts_with("---") {
            return Err(Error::Invalid(format!("{}: three or more hyphens: say what the printing has (--corrections)", at(pos))));
        } else if rest.starts_with("--") {
            m.text.push('—');
            st.dashes += 1;
            pos += 2;
            continue;
        } else {
            m.text.push(c);
        }
        pos += c.len_utf8();
    }
    if let Some(s) = italic {
        return Err(Error::Invalid(format!("{name}:{}: an underscore (italics) not closed in its paragraph: {:?}", p.line, &m.text[s..m.text.len().min(s + 60)])));
    }
    Ok(m)
}

/// Emit a marked paragraph into `b`, with references found and linked.
fn emit(b: &mut RunBuilder, m: &Marked, block: Option<&'static str>, notes: &[(usize, String)], prose: bool, st: &mut Stats) {
    emit_with(b, m, block, notes, prose, &[], st);
}

/// [`emit`], with the references misprinted at `skip` (start, end, the
/// passage they read as) not linked. Says which of `skip` left one out.
fn emit_with(b: &mut RunBuilder, m: &Marked, block: Option<&'static str>, notes: &[(usize, String)], prose: bool, skip: &[(usize, usize, &str)], st: &mut Stats) -> Vec<bool> {
    let mut refs: Vec<sheaf_refs::prose::Found> = if prose { sheaf_refs::prose::find(&m.text) } else { Vec::new() };
    let mut skipped = vec![false; skip.len()];
    refs.retain(|f| {
        let k = skip.iter().position(|&(a, z, o)| a <= f.start && f.end <= z && covered(&[o.to_string()], &f.osis));
        if let Some(k) = k {
            skipped[k] = true;
            st.misprints += 1;
        }
        k.is_none()
    });
    let mut cuts: Vec<usize> = vec![0, m.text.len()];
    cuts.extend(m.italic.iter().flat_map(|&(a, z)| [a, z]));
    cuts.extend(refs.iter().flat_map(|f| [f.start, f.end]));
    cuts.extend(notes.iter().map(|n| n.0));
    cuts.extend(m.lines.iter().flat_map(|&l| [l, l + 1]));
    let greek = greek_runs(&m.text);
    cuts.extend(greek.iter().flat_map(|&(a, z)| [a, z]));
    cuts.sort_unstable();
    cuts.dedup();
    st.found += refs.len();
    for w in cuts.windows(2) {
        let (a, z) = (w[0], w[1]);
        if m.lines.contains(&a) {
            b.brk("line");
        } else {
            let styles: &[&'static str] = if m.italic.iter().any(|&(s, e)| s <= a && z <= e) { &["i"] } else { &[] };
            let r: Vec<String> = refs.iter().filter(|f| f.start <= a && z <= f.end).map(|f| f.osis.clone()).collect();
            let gk = greek.iter().any(|&(s, e)| s <= a && z <= e);
            if gk {
                b.begin_span("lang", "grc");
                st.greek += 1;
            }
            b.text(&m.text[a..z], styles, &r, block);
            if gk {
                b.end_span("lang");
            }
        }
        for n in notes.iter().filter(|n| n.0 == z) {
            b.footnote_marked(crate::NoteBuilder::linked(&n.1));
        }
    }
    skipped
}

/// [`emit_with`] with the misprints of the file `name` found in `m`'s
/// text; one found where no reference was left out is a problem.
#[allow(clippy::too_many_arguments)]
fn emit_checked(book: &mut Book, b: &mut RunBuilder, m: &Marked, block: Option<&'static str>, notes: &[(usize, String)], prose: bool, name: &str, line: usize, opt: &Options, stats: bool) {
    let stem = name.strip_suffix(".txt").unwrap_or(name);
    let found = misprints_in(&m.text, stem, opt);
    let skip: Vec<(usize, usize, &str)> = found.iter().map(|&(a, z, k)| (a, z, opt.misprints[k].reads.as_str())).collect();
    let mut scratch = Stats::default();
    let st = if stats { &mut book.stats } else { &mut scratch };
    let skipped = emit_with(b, m, block, notes, prose, &skip, st);
    book.stats.misprints += scratch.misprints;
    for (&(_, _, k), ok) in found.iter().zip(skipped) {
        book.misprints_used[k] += 1;
        if !ok {
            let r = &opt.misprints[k];
            book.problems.push(format!("{name}:{line}: misprints line {}: no reference read as {} in {:?}", r.line, r.reads, r.text));
        }
    }
}

/// Runs of Greek letters (and their accents) in `t`.
fn greek_runs(t: &str) -> Vec<(usize, usize)> {
    let is = |c: char| matches!(c, '\u{370}'..='\u{3ff}' | '\u{1f00}'..='\u{1fff}');
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, c) in t.char_indices() {
        if is(c) {
            match out.last_mut() {
                Some(l) if l.1 == i => l.1 = i + c.len_utf8(),
                _ => out.push((i, i + c.len_utf8())),
            }
        }
    }
    out
}

/// Does a paragraph keep its lines? Poetry is indented; a list or a
/// table has lines shorter than wrapped prose's.
fn keeps_lines(p: &Para) -> bool {
    p.lines.len() > 1 && (p.indented() || p.lines[..p.lines.len() - 1].iter().any(|l| l.trim().len() < 45))
}

fn is_note_start(p: &Para) -> bool {
    p.text().to_ascii_lowercase().starts_with("transcriber's note")
}

/// Read the files, in order, as one commentary.
pub fn read(paths: &[&Path], opt: &Options) -> Result<Book> {
    let mut book = Book { misprints_used: vec![0; opt.misprints.len()], ..Book::default() };
    let mut used = vec![false; opt.corrections.len()];
    let mut headings_used = vec![false; opt.headings.len()];
    for path in paths {
        read_file(path, opt, &mut used, &mut headings_used, &mut book)?;
    }
    for (c, _) in opt.corrections.iter().zip(&used).filter(|(_, u)| !**u) {
        book.problems.push(format!("correction line {}: no file {} given", c.line, c.place));
    }
    for (m, n) in opt.misprints.iter().zip(&book.misprints_used.clone()) {
        if *n != 1 {
            book.problems.push(format!("misprints line {}: {:?} found {n} times in {}, not once", m.line, m.text, m.file));
        }
    }
    for (h, _) in opt.headings.iter().zip(&headings_used).filter(|(_, u)| !**u) {
        book.problems.push(format!("headings line {}: {:?} in {} not used", h.line, h.contents, h.file));
    }
    if !book.problems.is_empty() {
        let n = book.problems.len();
        return Err(Error::Invalid(format!("{n} problems:\n  {}", book.problems.join("\n  "))));
    }
    Ok(book)
}

fn read_file(path: &Path, opt: &Options, used: &mut [bool], headings_used: &mut [bool], book: &mut Book) -> Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = name.strip_suffix(".txt").unwrap_or(&name).to_string();
    let raw = std::fs::read_to_string(path)?;
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw).replace("\r\n", "\n");
    if raw.contains('\r') {
        return Err(Error::Invalid(format!("{name}: a carriage return outside a line end")));
    }
    let mut mine: Vec<&Correction> = Vec::new();
    for (i, c) in opt.corrections.iter().enumerate() {
        if c.place == stem {
            used[i] = true;
            mine.push(c);
        }
    }
    let (text, n) = corrections::apply_text(&raw, &mine).map_err(|e| Error::Invalid(format!("{name}: {e}")))?;
    book.stats.corrected += n;
    book.stats.files += 1;
    let line_of = |i: usize| text[..i].matches('\n').count() + 1;
    let start = text.find("\n*** START OF").ok_or_else(|| Error::Invalid(format!("{name}: no *** START OF line")))? + 1;
    let start = start + text[start..].find('\n').ok_or_else(|| Error::Invalid(format!("{name}: nothing after *** START")))? + 1;
    let end = text.find("\n*** END OF").ok_or_else(|| Error::Invalid(format!("{name}: no *** END OF line")))?;
    let mut paras = paragraphs(&text[start..end], line_of(start));
    // Gutenberg's own closing line, before its licence
    if let Some(p) = paras.last()
        && (p.text().starts_with("End of Project Gutenberg") || p.text().starts_with("End of the Project Gutenberg"))
    {
        book.stats.left_out.push(format!("{name}:{} {:?}", p.line, p.text()));
        paras.pop();
    }
    // the producers' credit
    if let Some(p) = paras.first()
        && (p.text().starts_with("Produced by") || p.text().starts_with("E-text prepared by"))
    {
        book.credits.push(p.text());
        paras.remove(0);
    }
    let marks_at: Vec<usize> = paras.iter().enumerate().filter(|(_, p)| p.lines.len() == 1 && p.key() == "CONTENTS").map(|(i, _)| i).collect();
    let Some(&first) = marks_at.first() else {
        return Err(Error::Invalid(format!("{name}: no CONTENTS")));
    };
    // the first title page's lines, which begin every volume's title page
    let title_keys: Vec<String> = paras[..first].iter().filter(|p| !is_note_start(p) && !p.indented() && !p.is_break()).map(Para::key).collect();
    let mut front: Vec<Para> = paras[..first].to_vec();
    let mine: Vec<(usize, &Heading)> = opt.headings.iter().enumerate().filter(|(_, h)| h.file == stem).collect();
    for (v, &c) in marks_at.iter().enumerate() {
        let to = marks_at.get(v + 1).copied().unwrap_or(paras.len());
        let region = &paras[c + 1..to];
        let (mut items, took) = contents(region, &name, book)?;
        // the contents' misprinted references are no passages of their sermons
        for it in &mut items {
            let line = printed(&format!("{} ({})", it.title, it.printed));
            for (_, _, k) in misprints_in(&line, &stem, opt) {
                let r = &opt.misprints[k];
                let before = it.passages.len();
                it.passages.retain(|p| *p != r.reads);
                if it.passages.len() == before {
                    book.problems.push(format!("{name}:{}: misprints line {}: {} isn't a passage of {:?}", it.line, r.line, r.reads, it.title));
                }
            }
        }
        book.stats.volumes += 1;
        let mut body: Vec<Para> = region[took..].to_vec();
        // the next volume's title page, from the end of this one
        let mut next_front = Vec::new();
        if v + 1 < marks_at.len() {
            let back = body.len().saturating_sub(8);
            let at = (back..body.len())
                .find(|&i| title_keys.contains(&body[i].key()) || body[i].end_of_volume())
                .or_else(|| (back..body.len()).rev().find(|&i| body[i].is_break()))
                .ok_or_else(|| Error::Invalid(format!("{name}:{}: no title page found before the CONTENTS here", paras[to].line)))?;
            next_front = body.split_off(at);
        }
        // a transcriber's note at the end
        let back_note = body.iter().position(is_note_start).map(|i| body.split_off(i)).unwrap_or_default();
        // separators and END OF VOL. lines after the sermons
        while let Some(p) = body.last().filter(|p| p.is_break() || p.end_of_volume()) {
            book.stats.left_out.push(format!("{name}:{} {:?}", p.line, p.text()));
            body.pop();
        }
        add_front(book, std::mem::take(&mut front), &name, opt)?;
        add_contents(book, &paras[c], &items, &name, opt);
        sermons(book, &items, &body, &name, opt, &mine, headings_used);
        if !back_note.is_empty() {
            add_front(book, back_note, &name, opt)?;
        }
        front = next_front;
    }
    Ok(())
}

fn left_out(book: &mut Book, name: &str, p: &Para) {
    book.stats.left_out.push(format!("{name}:{} {:?}", p.line, p.text()));
}

/// Title pages and transcribers' notes, as entries without a passage. A
/// note is its first paragraph and the indented ones after it, or at the
/// end of the file everything after it.
fn add_front(book: &mut Book, paras: Vec<Para>, name: &str, opt: &Options) -> Result<()> {
    let mut parts: Vec<(&str, Vec<Para>)> = Vec::new();
    let mut in_note = false;
    let at_end = paras.first().is_some_and(is_note_start);
    for p in paras {
        if p.end_of_volume() {
            left_out(book, name, &p);
            continue;
        }
        if is_note_start(&p) {
            in_note = true;
            parts.push(("Transcriber's note", vec![p]));
            continue;
        }
        if in_note && !at_end && !p.indented() {
            in_note = false;
        }
        if !in_note && parts.last().is_none_or(|l| l.0 != "Title page") {
            parts.push(("Title page", Vec::new()));
        }
        parts.last_mut().expect("pushed").1.push(p);
    }
    for (label, mut ps) in parts {
        // separators at a title page's ends belong to the transcription
        while ps.last().is_some_and(Para::is_break) {
            let p = ps.pop().expect("checked");
            left_out(book, name, &p);
        }
        while ps.first().is_some_and(Para::is_break) {
            let p = ps.remove(0);
            left_out(book, name, &p);
        }
        if ps.is_empty() {
            continue;
        }
        let mut b = RunBuilder::default();
        for p in &ps {
            let m = match marks_with(p, p.lines.len() > 1, label == "Title page", name, &mut book.stats) {
                Ok(m) => m,
                Err(e) => {
                    book.problems.push(e.to_string());
                    continue;
                }
            };
            if !m.markers.is_empty() {
                book.problems.push(format!("{name}:{}: a note marker in a title page or note", p.line));
            }
            b.brk("par");
            let notes = m.notes.clone();
            emit(&mut b, &m, None, &notes, !opt.no_prose && label != "Title page", &mut book.stats);
        }
        book.stats.front += 1;
        book.entries.push(Entry { passage: None, label: label.to_string(), runs: b.take() });
        book.also.push(Vec::new());
    }
    Ok(())
}

/// A volume's contents, as printed: its heading, the names over its
/// items, and each item with its passage and page.
fn add_contents(book: &mut Book, heading: &Para, items: &[Item], name: &str, opt: &Options) {
    let mut b = RunBuilder::default();
    b.brk("par");
    b.text(&heading.text(), &[], &[], Some("heading"));
    for it in items {
        for g in &it.groups {
            b.brk("par");
            b.text(g, &[], &[], Some("heading"));
        }
        b.brk("par");
        let line = Para { lines: vec![format!("{} ({})", it.title, it.printed)], line: it.line, gap: 0 };
        match marks(&line, false, "", &mut Stats::default()) {
            Ok(m) => emit_checked(book, &mut b, &m, None, &[], !opt.no_prose, name, it.line, opt, false),
            // the sermon's own heading reports it
            Err(_) => b.text(&line.text(), &[], &[], None),
        }
        if let Some(p) = &it.page {
            b.text(&format!(" {p}"), &[], &[], None);
        }
    }
    book.stats.front += 1;
    book.entries.push(Entry { passage: None, label: "Contents".into(), runs: b.take() });
    book.also.push(Vec::new());
}

fn sermons(book: &mut Book, items: &[Item], body: &[Para], name: &str, opt: &Options, headings: &[(usize, &Heading)], headings_used: &mut [bool]) {
    // where each sermon's heading is, in order, and the names over it
    let mut found: Vec<(&Item, usize, usize)> = Vec::new();
    let mut from = 0;
    for it in items {
        let alias = headings.iter().find(|(_, h)| key(&h.contents) == key(&it.title));
        let k = alias.map_or_else(|| key(&it.title), |(_, h)| key(&h.heading));
        let Some(i) = (from..body.len()).find(|&i| body[i].key() == k) else {
            let near: Vec<String> = (from..body.len())
                .filter(|&i| body[i].lines.len() <= 2 && body[i].text() == body[i].text().to_uppercase() && body[i].key().len() > 3)
                .take(3)
                .map(|i| format!("{}: {:?}", body[i].line, body[i].text()))
                .collect();
            book.problems.push(format!("{name}:{}: the contents' {:?} is not found as a heading after line {}; headings next: {}", it.line, it.title, body.get(from).map_or(0, |p| p.line), near.join("; ")));
            continue;
        };
        if let Some((n, _)) = alias {
            headings_used[*n] = true;
            book.stats.headings += 1;
        }
        // names printed over it: lines in capitals right before it, set
        // apart, or named over it in the contents
        let mut g = i;
        while g > from
            && body[g - 1].is_caps_line()
            && (body[g - 1].gap >= 3 || it.groups.iter().any(|x| key(x) == body[g - 1].key()))
            && found.last().is_none_or(|l| l.1 + 1 < g - 1)
        {
            g -= 1;
        }
        if found.is_empty() && g > from {
            book.problems.push(format!("{name}:{}: text after the contents before the first sermon", body[from].line));
        }
        found.push((it, g, i));
        from = i + 1;
    }
    for (n, &(it, g, h)) in found.iter().enumerate() {
        let end = found.get(n + 1).map_or(body.len(), |x| x.1);
        let mut b = RunBuilder::default();
        for p in &body[g..h] {
            if let Ok(m) = marks(p, false, name, &mut book.stats) {
                b.brk("par");
                emit(&mut b, &m, Some("heading"), &[], false, &mut book.stats);
                book.stats.groups += 1;
            }
        }
        // numbered notes: `[1]` in the text, `[1] …` a paragraph after
        let mut numbered: Vec<(String, String, usize)> = Vec::new();
        let mut paras: Vec<&Para> = Vec::new();
        for p in &body[h..end] {
            let t = p.text();
            if let Some(r) = t.strip_prefix('[')
                && let Some((num, note)) = r.split_once(']')
                && !num.is_empty()
                && num.chars().all(|c| c.is_ascii_digit())
            {
                numbered.push((num.to_string(), note.trim().to_string(), p.line));
                continue;
            }
            // `[Footnote 1: …]`
            if let Some(r) = t.strip_prefix("[Footnote ")
                && let Some(note) = r.strip_suffix(']')
                && let Some((num, note)) = note.split_once(':')
                && !num.is_empty()
                && num.chars().all(|c| c.is_ascii_digit())
            {
                numbered.push((num.to_string(), note.trim().to_string(), p.line));
                continue;
            }
            paras.push(p);
        }
        // the opening text: paragraphs up to one ending with its reference
        let first = paras.iter().skip(1).take(3).position(|p| motto_ref(&p.text()).is_ok());
        let mut extra: Vec<String> = Vec::new();
        // a second text printed under the first
        let motto = first.map(|k| k + paras.iter().skip(2 + k).take(2).take_while(|p| motto_ref(&p.text()).is_ok()).count());
        match (first, motto) {
            (Some(f), Some(k)) => {
                book.stats.mottos += 1;
                let stem = name.strip_suffix(".txt").unwrap_or(name);
                let cited: Vec<String> = (f..=k)
                    .flat_map(|j| {
                        let t = paras[1 + j].text();
                        let wrong: Vec<&str> = misprints_in(&printed(&t), stem, opt).iter().map(|&(_, _, r)| opt.misprints[r].reads.as_str()).collect();
                        motto_ref(&t).unwrap_or_default().into_iter().filter(move |p| !wrong.contains(&p.as_str()))
                    })
                    .collect();
                let added: Vec<String> = cited.iter().filter(|p| !covered(&it.passages, p)).cloned().collect();
                if !added.is_empty() {
                    book.stats.motto_differs.push(format!("{name}:{} {:?}: contents {:?}, text adds {:?}", paras[0].line, it.title, it.passages, added));
                }
                extra = added;
            }
            _ => {
                let why = paras.get(1).map(|p| motto_ref(&p.text()).err().unwrap_or_default()).unwrap_or_default();
                book.stats.no_motto.push(format!("{name}:{} {:?}: {why}", paras[0].line, it.title));
            }
        }
        let mut used_notes = vec![false; numbered.len()];
        for (j, p) in paras.iter().enumerate() {
            let heading = j == 0;
            let passage = motto.is_some_and(|k| j >= 1 && j <= k + 1);
            let lines = !heading && keeps_lines(p);
            let m = match marks(p, lines, name, &mut book.stats) {
                Ok(m) => m,
                Err(e) => {
                    book.problems.push(e.to_string());
                    continue;
                }
            };
            if lines {
                book.stats.lines_kept += 1;
            }
            let mut notes = m.notes.clone();
            for (pos, num) in &m.markers {
                let Some(k) = numbered.iter().position(|x| &x.0 == num) else {
                    book.problems.push(format!("{name}:{}: note [{num}] not found in its sermon", p.line));
                    continue;
                };
                if used_notes[k] {
                    book.problems.push(format!("{name}:{}: note [{num}] marked twice", p.line));
                    continue;
                }
                used_notes[k] = true;
                notes.push((*pos, numbered[k].1.clone()));
                book.stats.footnotes += 1;
            }
            notes.sort_by_key(|n| n.0);
            let block = if heading {
                Some("heading")
            } else if passage {
                Some("passage")
            } else if lines && p.indented() {
                Some("verse")
            } else {
                None
            };
            // a note on a paragraph of its own (after its heading) belongs to the one before
            if m.text.trim().is_empty() && !notes.is_empty() && j > 0 {
                for n in &notes {
                    b.footnote_marked(crate::NoteBuilder::linked(&n.1));
                }
                continue;
            }
            b.brk("par");
            emit_checked(book, &mut b, &m, block, &notes, !opt.no_prose && !heading, name, p.line, opt, true);
        }
        if let Some(k) = used_notes.iter().position(|u| !u) {
            book.problems.push(format!("{name}:{}: note [{}] marked nowhere in its sermon", numbered[k].2, numbered[k].0));
        }
        let mut ps = it.passages.clone();
        ps.extend(extra);
        if ps.is_empty() {
            continue;
        }
        let first = ps.remove(0);
        book.stats.sermons += 1;
        book.entries.push(Entry { passage: Some(first), label: it.title.clone(), runs: b.take() });
        book.also.push(ps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contents_passages() {
        assert_eq!(passages("Mark xvi. 5, 6").unwrap(), ["Mark.16.5-Mark.16.6"]);
        assert_eq!(passages("Psalm lix. 9, 17").unwrap(), ["Ps.59.9", "Ps.59.17"]);
        assert_eq!(passages("Hosea v. 13, R.V.").unwrap(), ["Hos.5.13"]);
        assert_eq!(passages("Deut. xxxii. 9; TITUS ii. 14").unwrap(), ["Deut.32.9", "Titus.2.14"]);
        assert_eq!(passages("Joshua xxi. 43-45; xxii. 1-9").unwrap(), ["Josh.21.43-Josh.21.45", "Josh.22.1-Josh.22.9"]);
        assert_eq!(passages("2 Kings xix. 20-22; 28-37").unwrap(), ["2Kgs.19.20-2Kgs.19.22", "2Kgs.19.28-2Kgs.19.37"]);
        assert_eq!(passages("Genesis i. 26--ii. 3").unwrap(), ["Gen.1.26-Gen.2.3"]);
        assert_eq!(passages("2 Cor. x. 5 and 6, R.V.").unwrap(), ["2Cor.10.5-2Cor.10.6"]);
        assert_eq!(passages("Psalm lxviii. 19, A.V. and R.V.").unwrap(), ["Ps.68.19"]);
        assert!(passages("John xii. 1-1l").is_err());
        assert!(passages("see the note").is_err());
        assert_eq!(passages("1 Chron. vi. 32, R.V. margin").unwrap(), ["1Chr.6.32"]);
        assert_eq!(passages("Psalm xlv. 2-7 (R.V.)").unwrap(), ["Ps.45.2-Ps.45.7"]);
        assert!(passages("Psalm xlv. 2-7 (see above)").is_err());
        assert_eq!(passages("PROVERBS xxxi, 10-31").unwrap(), ["Prov.31.10-Prov.31.31"]);
        assert_eq!(passages("ISAIAH xxxv 9, 10").unwrap(), ["Isa.35.9-Isa.35.10"]);
        assert_eq!(passages("MATT, xviii. 8, R.V.").unwrap(), ["Matt.18.8"]);
    }

    #[test]
    fn opening_texts() {
        assert_eq!(motto_ref("'The beginning.'--Mark i. 1.").unwrap(), ["Mark.1.1"]);
        assert_eq!(motto_ref("'Jehovah-jireh.'-GENESIS xxii. 14.").unwrap(), ["Gen.22.14"]);
        assert_eq!(motto_ref("'Cleanse Thou me from secret faults.' PSALM xix. 12.").unwrap(), ["Ps.19.12"]);
        assert_eq!(motto_ref("'Out of the wells of salvation. ISAIAH xii. 3.").unwrap(), ["Isa.12.3"]);
        assert_eq!(motto_ref("'He delivered Him.'--ST. MATT. xxvii. 11-26.").unwrap(), ["Matt.27.11-Matt.27.26"]);
        assert_eq!(motto_ref("'In a new tomb.'--JOHN xix. 41 (R.V.).").unwrap(), ["John.19.41"]);
        assert_eq!(motto_ref("'Thy name.'--JER. x. 16, R.V.").unwrap(), ["Jer.10.16"]);
        assert_eq!(motto_ref("'The majesty of the Lord.'--ISAIAH xxvi. 1-10.'").unwrap(), ["Isa.26.1-Isa.26.10"]);
        assert!(motto_ref("And so we read in Isaiah xii. 3.").is_err());
        assert!(motto_ref("Then--as John iii. 16 says--we live.").is_err());
    }

    #[test]
    fn keys_leave_out_notes() {
        assert_eq!(key("PAUL'S LONGING[1]"), "PAULSLONGING");
        assert_eq!(key("THE YOUNG SAUL [Footnote: To the young.]"), "THEYOUNGSAUL");
    }

    const PG: &str = "Title: X\n\n*** START OF THE PROJECT GUTENBERG EBOOK X ***\n\nProduced by Someone.\n\n\nSERMONS\n\nA. PREACHER\n\n\nCONTENTS\n\n\nTHE GOSPEL (Mark i. 1)\nTHE LONG\nTITLE (Mark i. 2, 3; 5)\n\n\n\n\nTHE GOSPEL\n\n[Footnote: Preached at a gathering.]\n\n    'The beginning of the gospel.'--Mark i. 1.\n\nIt is _good_ news--see John iii. 16.[1]\n\n[1] A note.\n\n\n\n\nTHE LONG TITLE [Footnote: Preached at\nhome.]\n\nNo text here.\n\n    A line of verse,\n    and another.\n\n*** END OF THE PROJECT GUTENBERG EBOOK X ***\n";

    fn read_str(text: &str, opt: &Options) -> Result<Book> {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("sheaf-sermons-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let f = dir.join("pg1.txt");
        std::fs::write(&f, text)?;
        let out = read(&[f.as_path()], opt);
        std::fs::remove_dir_all(&dir)?;
        out
    }

    #[test]
    fn reads_a_volume() {
        let b = read_str(PG, &Options::default()).unwrap();
        let labels: Vec<&str> = b.entries.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(labels, ["Title page", "Contents", "THE GOSPEL", "THE LONG TITLE"]);
        assert_eq!(b.credits, ["Produced by Someone."]);
        assert_eq!(b.entries[2].passage.as_deref(), Some("Mark.1.1"));
        assert_eq!(b.entries[3].passage.as_deref(), Some("Mark.1.2-Mark.1.3"));
        assert_eq!(b.also[3], ["Mark.1.5"]);
        let g = &b.entries[2].runs;
        assert_eq!(g[0].block, Some("heading"));
        assert!(g.iter().any(|r| r.block == Some("passage") && r.text.contains("beginning")));
        assert!(g.iter().any(|r| r.styles == ["i"] && r.text == "good"));
        assert!(g.iter().any(|r| r.refs == ["John.3.16"]));
        assert!(g.iter().any(|r| r.footnotes == ["A note."]));
        assert!(g.iter().any(|r| r.text.contains("news—see")));
        let l = &b.entries[3].runs;
        assert_eq!(l[0].footnotes, ["Preached at home."]);
        assert!(l.iter().any(|r| r.block == Some("verse") && r.break_before == Some("line") && r.text == "and another."));
        assert_eq!(b.stats.mottos, 1);
        assert_eq!(b.stats.no_motto.len(), 1);
        // a note on a paragraph of its own goes with its heading; none is lost
        assert_eq!(g[0].footnotes, ["Preached at a gathering."]);
        let notes: usize = b.entries.iter().flat_map(|e| &e.runs).map(|r| r.footnotes.len()).sum();
        assert_eq!(notes, b.stats.footnotes);
    }

    #[test]
    fn mistakes_are_reported_together() {
        let bad = PG.replace("THE LONG TITLE [Footnote", "THE LONGER TITLE [Footnote").replace("_good_", "_good");
        let e = read_str(&bad, &Options::default()).unwrap_err().to_string();
        assert!(e.contains("3 problems") && e.contains("\"THE LONG TITLE\" is not found") && e.contains("underscore"), "{e}");
        // the printing's contents may name a sermon otherwise
        let h = Heading { file: "pg1".into(), contents: "THE LONG TITLE".into(), heading: "THE LONGER TITLE".into(), line: 1 };
        let e = read_str(&bad, &Options { headings: vec![h], ..Options::default() }).unwrap_err().to_string();
        assert!(e.contains("2 problems") && e.contains("underscore"), "{e}");
    }
}
