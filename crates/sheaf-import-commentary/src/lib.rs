//! Commentaries (SPEC.md §12): entries that state exactly which passage they
//! comment on, with prose stored as runs of text rather than single words;
//! and dictionaries (§13), whose entries are found by headword.
//!
//! [`thml`] reads CCEL's ThML volumes. [`write`], [`write_dictionary`] and
//! [`write_book`] (books, §14) are shared by importers.

pub mod thml;
pub mod tyndale;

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
}

impl RunBuilder {
    /// Start a new paragraph or line before the next text.
    pub fn brk(&mut self, kind: &'static str) {
        self.space = false;
        self.fresh = true;
        if self.brk != Some("par") {
            self.brk = Some(kind);
        }
    }

    pub fn text(&mut self, s: &str, styles: &[&'static str], refs: &[String], block: Option<&'static str>) {
        for part in s.split_inclusive(char::is_whitespace) {
            let word = part.trim_end();
            if !word.is_empty() {
                let same = !self.fresh && self.runs.last().is_some_and(|r| r.styles == styles && r.refs == refs && r.block == block && r.footnotes.is_empty());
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
                    self.runs.push(Run { text: word.into(), styles: styles.to_vec(), refs: refs.to_vec(), block, break_before: self.brk.take(), ..Run::default() });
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

    pub fn take(&mut self) -> Vec<Run> {
        std::mem::take(self).runs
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
    /// KJV verses inside no verse-level entry.
    pub uncovered: Vec<String>,
    /// Links to dictionary entries that don't exist: kept as plain text.
    pub dead_links: usize,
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

fn layers(w: &mut Writer) -> Result<()> {
    w.add_layer(&span("block", false, "heading; passage (the Bible text being explained); verse (poetry)"))?;
    w.add_layer(&span("style", false, "b, i or sc (small capitals)"))?;
    w.add_layer(&span("ref", false, "The reference this text cites, as <scheme>:<OSIS> or <scheme>:<entry key>"))?;
    w.add_layer(&LayerDef { id: "break.before", kind: LayerKind::TokenAttr, search: false, value_scheme: None, description: "par or line: what starts before this token", license: None, attribution: None })?;
    w.add_layer(&LayerDef { id: "footnote", kind: LayerKind::TokenData, search: false, value_scheme: None, description: "Footnote attached after this token", license: None, attribution: None })?;
    Ok(())
}

/// Write units in order. `link` turns a run's reference into a `ref` value.
fn write_units(w: &mut Writer, scheme: &str, units: &[Unit<'_>], link: &dyn Fn(&str) -> Option<String>) -> Result<Written> {
    let mut st = Written::default();
    for (i, u) in units.iter().enumerate() {
        let (mut first, mut last) = (None, 0);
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
            if let Some(b) = r.break_before {
                w.add_token_value("break.before", pos, 0, b)?;
            }
            for (i, n) in r.footnotes.iter().enumerate() {
                w.add_token_value("footnote", pos, i as i64, n)?;
                st.footnotes += 1;
            }
            if let Some(b) = r.block {
                add("block", pos, b.into());
            }
            for s in &r.styles {
                add("style", pos, (*s).into());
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
    let scheme = format!("book.{slug}");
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
    layers(&mut w)?;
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
    for e in entries {
        if let Some(p) = &e.passage {
            check_passage(p).map_err(Error::Invalid)?;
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
    layers(&mut w)?;
    let mut keys = BTreeMap::new();
    let units: Vec<Unit<'_>> = entries
        .iter()
        .filter(|e| !e.runs.is_empty())
        .map(|e| Unit {
            key: unique(&mut keys, e.passage.clone().unwrap_or_else(|| e.label.clone())),
            cover: e.passage.iter().map(|p| ("passage", format!("{}:{p}", v11n::KJV.scheme))).collect(),
            runs: &e.runs,
        })
        .collect();
    let mut st = write_units(&mut w, &scheme, &units, &|x| Some(format!("{}:{x}", v11n::KJV.scheme)))?;
    w.finish()?;
    check(out)?;
    st.uncovered = uncovered(entries);
    Ok(st)
}

/// KJV verses (of the books this commentary covers) in no verse-level entry.
fn uncovered(entries: &[Entry]) -> Vec<String> {
    let key = |s: &str| -> Option<(usize, u32, u32)> {
        let v = sheaf_refs::parse_verse(s).ok()?;
        Some((sheaf_refs::book_index(v.book.osis)?, v.chapter, v.verse))
    };
    let mut ranges = Vec::new();
    for p in entries.iter().filter_map(|e| e.passage.as_deref()) {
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
    fn passages() {
        for ok in ["Gen", "Gen.1", "Gen.1.1", "Gen.1.1-Gen.1.2", "Gen.1.31-Gen.2.3", "Jude.1"] {
            assert!(check_passage(ok).is_ok(), "{ok}");
        }
        for bad in ["Gen.51", "Gen.1.32", "Gen.1.0", "Foo.1", "Gen.1.2-Gen.1.1", "Gen.1-Gen.2.3", "Gen.1.1.1"] {
            assert!(check_passage(bad).is_err(), "{bad}");
        }
    }
}
