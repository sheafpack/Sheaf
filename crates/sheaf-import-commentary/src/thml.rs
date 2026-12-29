//! CCEL ThML commentaries laid out like Matthew Henry's: `div1` is a book
//! (or a preface), `div2` its introduction or a chapter, and
//! `div class="Commentary"` a section on the verses named by the `scripCom`
//! just before it.
//!
//! A second layout (Barnes' New Testament Notes) has one `div3` per verse,
//! titled `Matthew 1:2` or `… - Chapter 1 - Verse 2`; that title must agree
//! with its `scripCom`. Headings that only repeat the title are left out.
//!
//! Each passage is checked three ways: against the enclosing chapter, the
//! KJV's numbering, and the verse numbers in the Bible text that the section
//! quotes. Anything that doesn't fit
//! is an error, unless the caller gives an explicit correction.

use std::collections::BTreeMap;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::{Entry, Error, Picture, Result, RunBuilder, check_passage};

#[derive(Debug, Default)]
pub struct Stats {
    pub sections: usize,
    /// Cited references left without a link, with their reason.
    pub bad_refs: Vec<String>,
    /// Elements passed over (their text is kept).
    pub unknown: BTreeMap<String, usize>,
    /// Parts that are no book of the Bible, kept without a passage.
    pub front_matter: Vec<String>,
    /// Sections left out by a correction.
    pub left_out: Vec<String>,
    /// Rights statements found in the files.
    pub rights: Vec<String>,
    /// Pictures placed in the text.
    pub pictures: usize,
    /// Tables, and printed page numbers placed (only some volumes have them).
    pub tables: usize,
    pub pages: usize,
    /// Pictures the text shows whose files weren't given or found: their
    /// file name and alt text.
    pub pictures_missing: Vec<String>,
}

/// Corrections to section ids: (as in the file, what it should be). In the
/// one-section-per-verse layout, `-` leaves a verse's section out.
pub type Corrections = [(String, String)];

fn attr(e: &BytesStart<'_>, name: &str, at: &str) -> Result<Option<String>> {
    for a in e.attributes() {
        let a = a.map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        if a.key.local_name().as_ref() == name.as_bytes() {
            let raw = std::str::from_utf8(&a.value).map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
            let v = quick_xml::escape::unescape(raw).map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
            return Ok(Some(v.into_owned()));
        }
    }
    Ok(None)
}

fn roman(s: &str) -> Option<u32> {
    let val = |c| Some(match c { 'I' => 1, 'V' => 5, 'X' => 10, 'L' => 50, 'C' => 100, _ => return None });
    let v: Vec<u32> = s.trim().trim_end_matches('.').chars().map(val).collect::<Option<_>>()?;
    let n = v.iter().enumerate().map(|(i, x)| if v.get(i + 1).is_some_and(|y| y > x) { -(*x as i64) } else { *x as i64 }).sum::<i64>();
    u32::try_from(n).ok().filter(|n| *n > 0)
}

fn book(title: &str) -> Option<&'static sheaf_refs::Book> {
    let t = title.trim();
    let t = ["First ", "Second ", "Third "].iter().zip(["1 ", "2 ", "3 "]).find_map(|(w, n)| t.strip_prefix(w).map(|r| format!("{n}{r}"))).unwrap_or_else(|| t.to_string());
    sheaf_refs::book(&t)
}

/// First and last verse number in quoted Bible text (`17 For … 18 And …`).
/// A verse may be split (`17a`, `17b—`), and a split one may open with a dash.
fn quoted_verses(text: &str) -> Option<(u32, u32)> {
    let mut found = Vec::new();
    for w in text.split_whitespace() {
        let w = w.trim_start_matches('—');
        let digits: String = w.chars().take_while(char::is_ascii_digit).collect();
        let rest = w[digits.len()..].trim_start_matches(['a', 'b']);
        if (1..=3).contains(&digits.len()) && (rest.is_empty() || rest.starts_with('—')) {
            found.extend(digits.parse::<u32>().ok());
        }
    }
    Some((*found.first()?, *found.last()?))
}

/// The verses of a one-chapter passage (`Gen.1.3-Gen.1.5` → 3, 5).
fn verses_of(p: &str) -> Option<(u32, u32)> {
    let last = |s: &str| s.rsplit('.').next()?.parse().ok();
    let (a, b) = p.split_once('-').unwrap_or((p, p));
    Some((last(a)?, last(b)?))
}

/// Chapter and verse at the end of a `div3` title.
fn title_verse(t: &str) -> Option<(u32, u32)> {
    if let Some((c, v)) = t.rsplit_once(" - Verse ") {
        return Some((c.rsplit_once(" - Chapter ")?.1.trim().parse().ok()?, v.trim().parse().ok()?));
    }
    let (c, v) = t.rsplit_once(' ')?.1.split_once(':')?;
    Some((c.parse().ok()?, v.parse().ok()?))
}

/// What the current text belongs to.
#[derive(Default)]
struct Place {
    /// Inside a title page or an index: text is left out.
    skip: bool,
    book: Option<&'static sheaf_refs::Book>,
    chapter: Option<u32>,
    label: String,
}

pub fn read(files: &[&Path], corrections: &Corrections) -> Result<(Vec<Entry>, Stats)> {
    let (entries, _, stats) = read_with_pictures(files, corrections, None)?;
    Ok((entries, stats))
}

/// [`read`], with the pictures the text shows (`<img src>`) taken from
/// `pictures`: the folder their `src` paths are relative to (CCEL's
/// `files/…`). Pictures not found there are listed in
/// [`Stats::pictures_missing`].
pub fn read_with_pictures(files: &[&Path], corrections: &Corrections, pictures: Option<&Path>) -> Result<(Vec<Entry>, Vec<Picture>, Stats)> {
    let mut entries = Vec::new();
    let mut stats = Stats::default();
    let mut used = vec![false; corrections.len()];
    let mut problems = Vec::new();
    let mut pics = Pics { dir: pictures, list: Vec::new(), of: BTreeMap::new() };
    for f in files {
        read_file(f, corrections, &mut used, &mut entries, &mut stats, &mut problems, &mut pics)?;
    }
    for (c, _) in corrections.iter().zip(&used).filter(|(_, u)| !**u) {
        problems.push(format!("the correction for {} was not needed", c.0));
    }
    if !problems.is_empty() {
        return Err(Error::Invalid(format!("{} sections don't fit:\n  {}", problems.len(), problems.join("\n  "))));
    }
    Ok((entries, pics.list, stats))
}

/// The pictures found so far.
pub(crate) struct Pics<'a> {
    dir: Option<&'a Path>,
    pub(crate) list: Vec<Picture>,
    /// `src` → index in `list`.
    of: BTreeMap<String, usize>,
}

impl<'a> Pics<'a> {
    pub(crate) fn new(dir: Option<&'a Path>) -> Self {
        Pics { dir, list: Vec::new(), of: BTreeMap::new() }
    }

    /// The id of the picture `src`, read and converted the first time;
    /// `None` if there is no folder or no such file there.
    pub(crate) fn get(&mut self, src: &str, alt: &str) -> Result<Option<String>> {
        if let Some(&i) = self.of.get(src) {
            return Ok(Some(self.list[i].id.clone()));
        }
        let Some(dir) = self.dir else { return Ok(None) };
        // a path inside the folder, never outside it
        let rel = Path::new(src);
        if rel.is_absolute() || rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            return Err(Error::Invalid(format!("picture {src:?}: not a path inside the pictures folder")));
        }
        let path = dir.join(rel);
        if !path.is_file() {
            return Ok(None);
        }
        let data = std::fs::read(&path)?;
        let data = crate::picture::convert(&data).map_err(|e| Error::Invalid(format!("picture {src}: {e}")))?;
        let stem = rel.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut id: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
        if id.is_empty() || self.list.iter().any(|p| p.id == id) {
            id = format!("picture-{}", self.list.len() + 1);
        }
        let alt = if alt.trim().is_empty() { "A picture in the commentary".to_string() } else { alt.to_string() };
        self.list.push(Picture { id: id.clone(), alt, data, ..Picture::default() });
        self.of.insert(src.to_string(), self.list.len() - 1);
        Ok(Some(id))
    }
}

fn read_file(path: &Path, corrections: &Corrections, used: &mut [bool], out: &mut Vec<Entry>, stats: &mut Stats, problems: &mut Vec<String>, pics: &mut Pics<'_>) -> Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let text = std::fs::read_to_string(path)?;
    let mut rd = Reader::from_str(&text);
    let mut place = Place { skip: true, ..Place::default() };
    let mut b = RunBuilder::default();
    let mut passage: Option<String> = None;
    // the verse-level scripCom waiting for its section
    let mut announced: Option<String> = None;
    let mut verse_title: Option<(u32, u32)> = None;
    let mut drop_section = false;
    // inside a heading that may only repeat the section's title
    let mut title_text: Option<String> = None;
    let mut in_body = false;
    let mut rights: Option<String> = None;
    // one entry per open element: what to undo when it closes
    #[derive(Default)]
    struct Open {
        style: bool,
        refs: bool,
        block: bool,
        section: bool,
        note: bool,
        div: bool,
        verse: bool,
        title: bool,
        breaks: bool,
        table: bool,
    }
    let mut open: Vec<Open> = Vec::new();
    // tables open here: cells of a table inside a cell are lines of that cell
    let mut tables = 0;
    let mut styles: Vec<&'static str> = Vec::new();
    let mut refs: Vec<Vec<String>> = Vec::new();
    let mut blocks: Vec<&'static str> = Vec::new();
    let mut note: Option<crate::NoteBuilder> = None;
    // the styles and links open where the note began belong to the text around it
    let mut note_base = (0usize, 0usize);
    macro_rules! flush {
        () => {{
            let runs = b.take();
            let quoted: Vec<&str> = runs.iter().filter(|r| r.block == Some("passage")).map(|r| r.text.as_str()).collect();
            if let (Some(p), Some(q)) = (&passage, quoted_verses(&quoted.join(" ")))
                && !place.skip
                && verses_of(p) != Some(q)
            {
                problems.push(format!("{name}: section {p} quotes verses {}-{}", q.0, q.1));
            }
            if !runs.is_empty() && !place.skip {
                out.push(Entry { passage: passage.clone(), label: place.label.clone(), runs });
            }
        }};
    }
    loop {
        let at = format!("{name} byte {}", rd.buffer_position());
        let ev = rd.read_event().map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        let empty = matches!(ev, Event::Empty(_));
        match ev {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                let class = attr(e, "class", &at)?.unwrap_or_default();
                let mut o = Open::default();
                match tag.as_str() {
                    "DC.Rights" => rights = Some(String::new()),
                    "ThML.body" => in_body = true,
                    _ if !in_body => {}
                    "div1" => {
                        flush!();
                        let title = attr(e, "title", &at)?.unwrap_or_default();
                        place = Place { skip: matches!(title.as_str(), "Title Page" | "Indexes" | "Acknowledgements"), book: book(&title), chapter: None, label: title.split(':').next().unwrap_or("").trim().to_string() };
                        if place.book.is_none() && !place.skip {
                            stats.front_matter.push(title);
                        }
                        passage = place.book.map(|b| b.osis.to_string());
                        o.div = true;
                    }
                    "div2" => {
                        flush!();
                        let title = attr(e, "title", &at)?.unwrap_or_default();
                        if let Some(bk) = place.book.filter(|_| title == "Introduction" || title.starts_with("Chapter ")) {
                            place.chapter = match title.strip_prefix("Chapter ") {
                                Some(n) => Some(roman(n).ok_or_else(|| Error::Invalid(format!("{at}: chapter {title:?}")))?),
                                None => None,
                            };
                            passage = Some(place.chapter.map_or(bk.osis.to_string(), |c| format!("{}.{c}", bk.osis)));
                        }
                        o.div = true;
                    }
                    "div3" => {
                        flush!();
                        let title = attr(e, "title", &at)?.unwrap_or_default();
                        verse_title = Some(title_verse(&title).ok_or_else(|| Error::Invalid(format!("{at}: unknown section {title:?}")))?);
                        passage = None;
                        stats.sections += 1;
                        o.verse = true;
                        o.div = true;
                    }
                    "div" if class == "Commentary" => {
                        flush!();
                        let id = announced.take().ok_or_else(|| Error::Invalid(format!("{at}: a section without a scripCom before it")))?;
                        if let Some(own) = attr(e, "id", &at)?.as_deref().and_then(|i| i.strip_prefix("Bible:"))
                            && own != id
                        {
                            problems.push(format!("{name}: section {own:?} follows a scripCom for {id:?}"));
                        }
                        let here = format!("{}.{}.", place.book.map_or("?", |b| b.osis), place.chapter.unwrap_or(0));
                        let key = format!("{here} {id}");
                        let id = match corrections.iter().position(|c| c.0 == key) {
                            Some(i) => {
                                used[i] = true;
                                corrections[i].1.clone()
                            }
                            None => id,
                        };
                        if let Err(x) = check_passage(&id) {
                            problems.push(format!("{name} in {here} section {id:?}: {x}"));
                        } else if !id.starts_with(&here) {
                            problems.push(format!("{name} in {here} section {id:?} names another chapter"));
                        }
                        passage = Some(id);
                        stats.sections += 1;
                        o.section = true;
                    }
                    "i" | "b" => {
                        o.style = true;
                        styles.push(if tag == "i" { "i" } else { "b" });
                    }
                    "span" if class == "smallcaps" => {
                        o.style = true;
                        styles.push("sc");
                    }
                    "scripRef" => {
                        let mut v = Vec::new();
                        for r in attr(e, "osisRef", &at)?.unwrap_or_default().split_whitespace() {
                            let r = r.strip_prefix("Bible:").unwrap_or(r);
                            match check_passage(r) {
                                Ok(()) => v.push(r.to_string()),
                                Err(x) => stats.bad_refs.push(format!("{}: {x}", passage.as_deref().unwrap_or(&place.label))),
                            }
                        }
                        o.refs = true;
                        refs.push(v);
                    }
                    "note" => {
                        o.note = true;
                        note = Some(crate::NoteBuilder::default());
                        note_base = (styles.len(), refs.len());
                    }
                    "h2" | "h3" if verse_title.is_some() || place.book.is_none() && tag == "h2" => {
                        b.brk("par");
                        title_text = Some(String::new());
                        o.title = true;
                    }
                    "table" => {
                        tables += 1;
                        o.table = true;
                        if tables == 1 && !place.skip {
                            b.begin_table();
                            stats.tables += 1;
                        } else {
                            b.brk("par");
                            o.breaks = true;
                        }
                    }
                    "tr" if tables == 1 => b.row(),
                    "td" | "th" if tables == 1 => {
                        let n = |a: &str| -> Result<u32> { Ok(attr(e, a, &at)?.and_then(|v| v.trim().parse::<u32>().ok()).filter(|n| (1..=1000).contains(n)).unwrap_or(1)) };
                        let span = match (n("colspan")?, n("rowspan")?) {
                            (1, 1) => None,
                            (c, 1) => Some(c.to_string()),
                            (c, r) => Some(format!("{c}x{r}")),
                        };
                        b.cell(tag == "th", span);
                    }
                    "td" | "th" => b.brk("line"),
                    "pb" => {
                        if let Some(n) = attr(e, "n", &at)?.filter(|n| !n.trim().is_empty() && !place.skip && note.is_none()) {
                            b.page(&n);
                            stats.pages += 1;
                        }
                    }
                    "p" | "pre" | "h1" | "h2" | "h3" | "h4" | "h5" | "li" | "verse" | "div" | "tr" => {
                        b.brk("par");
                        o.breaks = true;
                        let block = match tag.as_str() {
                            "p" if class == "passage" => Some("passage"),
                            "verse" => Some("verse"),
                            t if t.starts_with('h') => Some("heading"),
                            _ => None,
                        };
                        if let Some(x) = block {
                            o.block = true;
                            blocks.push(x);
                        }
                    }
                    "l" | "br" | "attr" => {
                        b.brk("line");
                        o.breaks = true;
                    }
                    "scripCom" => {
                        let r = attr(e, "osisRef", &at)?.unwrap_or_default();
                        let r = r.strip_prefix("Bible:").unwrap_or(&r);
                        if r.split('-').next().is_some_and(|a| a.matches('.').count() == 2) {
                            announced = Some(r.to_string());
                            if let Some(t) = verse_title {
                                let mut it = r.split('.').skip(1).map(str::parse::<u32>);
                                let own = (it.next(), it.next());
                                if own != (Some(Ok(t.0)), Some(Ok(t.1))) || passage.as_deref().is_some_and(|p| p != r) {
                                    problems.push(format!("{name}: the section titled {}:{} is marked {r}", t.0, t.1));
                                }
                                if let Err(x) = check_passage(r) {
                                    problems.push(format!("{name}: {x}"));
                                }
                                passage = Some(r.to_string());
                                if let Some(i) = corrections.iter().position(|c| c.0 == r && c.1 == "-") {
                                    used[i] = true;
                                    drop_section = true;
                                }
                            }
                        }
                    }
                    "img" if !place.skip => {
                        let src = attr(e, "src", &at)?.unwrap_or_default();
                        let alt = attr(e, "alt", &at)?.unwrap_or_default();
                        match pics.get(&src, &alt)? {
                            Some(id) => {
                                b.begin_figure(&id);
                                b.end_figure(&alt);
                                stats.pictures += 1;
                            }
                            None => stats.pictures_missing.push(format!("{src} ({alt})")),
                        }
                    }
                    "hr" | "insertIndex" | "img" | "ol" | "span" | "sic" => {}
                    "a" if place.skip => {}
                    _ => *stats.unknown.entry(tag.clone()).or_default() += 1,
                }
                if !empty {
                    open.push(o);
                } else if o.style || o.refs || o.block || o.note || o.section || o.div {
                    return Err(Error::Invalid(format!("{at}: unexpected empty <{tag}/>")));
                }
            }
            Event::End(_) => {
                let o = open.pop().ok_or_else(|| Error::Invalid(format!("{at}: unbalanced markup")))?;
                if o.table {
                    tables -= 1;
                    if tables == 0 {
                        b.end_table();
                    }
                }
                if o.style {
                    styles.pop();
                }
                if o.refs {
                    refs.pop();
                }
                if o.block {
                    blocks.pop();
                }
                if o.breaks {
                    b.brk("par");
                }
                if o.title
                    && let Some(t) = title_text.take()
                    && !(t.contains(" - Chapter ") || title_verse(t.trim()).is_some())
                {
                    b.text(&t, &[], &[], Some("heading"));
                    b.brk("par");
                }
                if o.note
                    && let Some(n) = note.take()
                {
                    b.footnote_marked(n.finish());
                }
                if o.section || o.div {
                    if o.verse && passage.is_none() {
                        problems.push(format!("{name}: section {verse_title:?} has no scripCom"));
                    }
                    if o.verse && std::mem::take(&mut drop_section) {
                        b.take();
                        stats.left_out.extend(passage.clone());
                    }
                    flush!();
                }
                if o.verse {
                    verse_title = None;
                    passage = None;
                }
                if o.section {
                    // text after a section belongs to the chapter again
                    passage = place.book.map(|bk| place.chapter.map_or(bk.osis.to_string(), |c| format!("{}.{c}", bk.osis)));
                }
                if let Some(r) = rights.take() {
                    stats.rights.push(r);
                }
            }
            Event::Text(_) | Event::GeneralRef(_) | Event::CData(_) => {
                let s = match &ev {
                    Event::Text(t) => t.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?.into_owned(),
                    Event::CData(t) => t.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?.into_owned(),
                    Event::GeneralRef(r) => {
                        let n = r.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
                        quick_xml::escape::unescape(&format!("&{n};")).map_err(|x| Error::Invalid(format!("{at}: {x}")))?.into_owned()
                    }
                    _ => unreachable!("matched above"),
                };
                if let Some(r) = &mut rights {
                    r.push_str(&s);
                } else if let Some(t) = &mut title_text {
                    t.push_str(&s);
                } else if let Some(n) = &mut note {
                    let mut st = styles[note_base.0.min(styles.len())..].to_vec();
                    st.sort_unstable();
                    st.dedup();
                    n.text(&s, &st, refs[note_base.1.min(refs.len())..].last().map_or(&[], Vec::as_slice), None);
                } else if in_body && !place.skip {
                    let mut st = styles.clone();
                    st.sort_unstable();
                    st.dedup();
                    b.text(&s, &st, refs.last().map_or(&[], Vec::as_slice), blocks.last().copied());
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !open.is_empty() {
        return Err(Error::Invalid(format!("{name}: ends inside an element")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verse_numbers_in_quoted_text() {
        assert_eq!(quoted_verses("1 In the beginning 2 And the earth"), Some((1, 2)));
        assert_eq!(quoted_verses("9 Cometh this 17a (As it is written)"), Some((9, 17)));
        assert_eq!(quoted_verses("17b—Before him 18 Who"), Some((17, 18)));
        assert_eq!(quoted_verses("—3 Whose judgment 4 For"), Some((3, 4)));
        assert_eq!(quoted_verses("no numbers"), None);
    }

    #[test]
    fn numerals_and_titles() {
        assert_eq!((roman("IV"), roman("CXIX"), roman("XL"), roman("Q")), (Some(4), Some(119), Some(40), None));
        for (t, o) in [("First Samuel", "1Sam"), ("Song of Solomon", "Song"), ("Third John", "3John"), ("Psalms", "Ps")] {
            assert_eq!(book(t).map(|b| b.osis), Some(o));
        }
        assert_eq!(title_verse("1 Corinthians 13:4"), Some((13, 4)));
        assert_eq!(title_verse("THE FIRST EPISTLE TO THE THESSALONIANS - Chapter 1 - Verse 2"), Some((1, 2)));
        assert_eq!(title_verse("Romans 9"), None);
        assert!(book("Preface: Genesis to Deuteronomy").is_none());
    }
}
