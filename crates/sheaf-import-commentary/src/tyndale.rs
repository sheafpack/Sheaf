//! Tyndale Open Resources (tyndaleopenresources.com, CC BY-SA 4.0): the
//! Tyndale Open Study Notes as a commentary (§12) and the Tyndale Open Bible
//! Dictionary as a dictionary (§13).
//!
//! Both packages are XML: `<item>`s with a `<refs>` passage (study notes) or a
//! `<title>` (articles), and a `<body>` of `<p class>` paragraphs, `<span
//! class>` styles and `<a href="?bref=OSIS">` references. The licence is
//! read from the package's own `_README.txt`, never assumed.
//!
//! References are written for the NLT, whose numbering is the KJV's except
//! for 3 John 1:15 and Revelation 12:18 (the KJV's 3 John 1:14 and
//! Revelation 13:1); those two are moved. Typing slips that leave no doubt
//! (dashes, `:` for `.`, spaces, verse parts such as `16b`, Tyndale's own
//! book codes) are mended. Any other reference that doesn't fit the KJV's
//! verses is an error, unless the corrections file says what it should be,
//! or `-` to keep its text without a link.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::{DictEntry, Entry, Error, Picture, Result, RunBuilder, check_passage};

/// What the package's README must say.
const LICENCE: &str = "Creative Commons Attribution-ShareAlike 4.0 International License";
pub const SOURCE: &str = "https://tyndaleopenresources.com/";

/// A corrected reference: (as in the source, the link's text or `*`, what it should be or `-`).
/// For an item's own passage the first column is `refs:<value>`.
pub type Corrections = [(String, String, String)];

#[derive(Debug, Default)]
pub struct Stats {
    /// Items read, by kind.
    pub items: BTreeMap<String, usize>,
    /// References linked.
    pub links: usize,
    /// Mended without a correction: what kind of slip, how many.
    pub mended: BTreeMap<&'static str, usize>,
    /// Corrections used, and those never used (an error).
    pub corrected: usize,
    pub unused_corrections: Vec<String>,
    /// References kept as text by a correction.
    pub unlinked: Vec<String>,
    /// References to the Apocrypha, kept as text (no numbering for them here).
    pub apocrypha: usize,
    /// References moved from the NLT's numbering to the KJV's.
    pub renumbered: usize,
    /// Links to items that don't exist, kept as text.
    pub dead_items: Vec<String>,
    /// Links within an article (`#section`), kept as text.
    pub anchors: usize,
    /// Charts, laid out as tables.
    pub tables: usize,
    /// What is left out: the pictures, which aren't in the package.
    pub left_out: BTreeMap<String, usize>,
    /// Classes this reader doesn't know (their text is kept).
    pub unknown: BTreeMap<String, usize>,
    /// What the README says.
    pub rights: String,
    /// The package's release (`<items release>`).
    pub release: String,
}

// ---------------------------------------------------------------- XML tree

#[derive(Debug, Clone)]
enum Node {
    El { name: String, attrs: Vec<(String, String)>, kids: Vec<Node> },
    Text(String),
}

impl Node {
    fn attr(&self, k: &str) -> Option<&str> {
        match self {
            Node::El { attrs, .. } => attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str()),
            Node::Text(_) => None,
        }
    }
    fn name(&self) -> &str {
        match self {
            Node::El { name, .. } => name,
            Node::Text(_) => "",
        }
    }
    fn kids(&self) -> &[Node] {
        match self {
            Node::El { kids, .. } => kids,
            Node::Text(_) => &[],
        }
    }
    fn child(&self, name: &str) -> Option<&Node> {
        self.kids().iter().find(|k| k.name() == name)
    }
    fn text(&self) -> String {
        match self {
            Node::Text(t) => t.clone(),
            Node::El { kids, .. } => kids.iter().map(Node::text).collect(),
        }
    }
}

fn parse(path: &Path) -> Result<Node> {
    let at = path.display().to_string();
    let xml = std::fs::read_to_string(path)?;
    let mut r = Reader::from_str(&xml);
    let bad = |x: &dyn std::fmt::Display| Error::Invalid(format!("{at}: {x}"));
    let mut stack: Vec<Node> = vec![Node::El { name: String::new(), attrs: vec![], kids: vec![] }];
    let push = |stack: &mut Vec<Node>, n: Node| {
        if let Some(Node::El { kids, .. }) = stack.last_mut() {
            kids.push(n);
        }
    };
    loop {
        let ev = r.read_event().map_err(|x| bad(&x))?;
        match ev {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let mut attrs = Vec::new();
                for a in e.attributes() {
                    let a = a.map_err(|x| bad(&x))?;
                    let raw = std::str::from_utf8(&a.value).map_err(|x| bad(&x))?;
                    let v = quick_xml::escape::unescape(raw).map_err(|x| bad(&x))?.into_owned();
                    attrs.push((String::from_utf8_lossy(a.key.as_ref()).into_owned(), v));
                }
                let n = Node::El { name, attrs, kids: vec![] };
                if matches!(ev, Event::Empty(_)) {
                    push(&mut stack, n);
                } else {
                    stack.push(n);
                }
            }
            Event::End(_) => {
                let n = stack.pop().ok_or_else(|| bad(&"unbalanced"))?;
                push(&mut stack, n);
            }
            Event::Text(t) => push(&mut stack, Node::Text(t.decode().map_err(|x| bad(&x))?.into_owned())),
            Event::CData(t) => push(&mut stack, Node::Text(t.decode().map_err(|x| bad(&x))?.into_owned())),
            Event::GeneralRef(g) => {
                let n = g.decode().map_err(|x| bad(&x))?;
                let s = quick_xml::escape::unescape(&format!("&{n};")).map_err(|x| bad(&x))?.into_owned();
                push(&mut stack, Node::Text(s));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return Err(bad(&"unclosed elements"));
    }
    let root = stack.pop().expect("one");
    root.child("items").cloned().ok_or_else(|| bad(&"no <items>"))
}

fn items(root: &Node) -> impl Iterator<Item = &Node> {
    root.kids().iter().filter(|k| k.name() == "item")
}

fn read_rights(dir: &Path) -> Result<String> {
    let p = dir.join("_README.txt");
    let s = std::fs::read_to_string(&p).map_err(|e| Error::Invalid(format!("{}: {e} (the licence is read from it)", p.display())))?;
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if !flat.contains(LICENCE) {
        return Err(Error::Invalid(format!("{} doesn't grant the {LICENCE}: refusing an unknown licence", p.display())));
    }
    Ok(flat)
}

// ------------------------------------------------------------- references

/// Tyndale's own book codes that aren't OSIS.
const BOOK_CODES: [(&str, &str); 8] = [("1Jn", "1John"), ("2Jn", "2John"), ("3Jn", "3John"), ("1Thes", "1Thess"), ("2Thes", "2Thess"), ("Hagg", "Hag"), ("Jon", "Jonah"), ("Pr", "Prov")];
/// The Apocrypha's books, which have no numbering here.
const APOCRYPHA: [&str; 16] = ["Tob", "Jdt", "AddEsth", "EsthGr", "Wis", "Sir", "Bar", "EpJer", "PrAzar", "Sus", "Bel", "1Macc", "2Macc", "3Macc", "4Macc", "1Esd"];

fn book_of(code: &str) -> Option<&'static str> {
    // item names number books in Roman numerals: IIKgs, ICor, IIIJn
    let roman = ["III", "II", "I"].iter().zip(["3", "2", "1"]).find_map(|(r, d)| code.strip_prefix(r).filter(|x| x.starts_with(|c: char| c.is_ascii_uppercase())).map(|x| format!("{d}{x}")));
    let code = roman.as_deref().unwrap_or(code);
    let code = BOOK_CODES.iter().find(|(a, _)| *a == code).map_or(code, |(_, b)| b);
    sheaf_refs::book_index(code).map(|i| sheaf_refs::BOOKS[i].osis)
}

/// (book, chapter, verse); verse 0 for a whole chapter.
type Point = (&'static str, u32, u32);

/// The KJV's place for a verse numbered as in the NLT.
fn from_nlt(p: Point, n: &mut usize) -> Point {
    match p {
        ("3John", 1, 15) => {
            *n += 1;
            ("3John", 1, 14)
        }
        ("Rev", 12, 18) => {
            *n += 1;
            ("Rev", 13, 1)
        }
        _ => p,
    }
}

fn osis(p: Point) -> String {
    if p.2 == 0 { format!("{}.{}", p.0, p.1) } else { format!("{}.{}.{}", p.0, p.1, p.2) }
}

/// Mend slips that leave no doubt. Each kind is counted.
fn clean(raw: &str, mended: &mut BTreeMap<&'static str, usize>) -> String {
    let mut s = raw.trim().trim_start_matches('\\').to_string();
    let mut fix = |s: &mut String, from: &str, to: &str, what: &'static str| {
        if s.contains(from) {
            *s = s.replace(from, to);
            *mended.entry(what).or_default() += 1;
        }
    };
    fix(&mut s, "\u{2013}", "-", "en dash for a hyphen");
    fix(&mut s, "\u{2014}", "-", "em dash for a hyphen");
    fix(&mut s, "--", "-", "two hyphens");
    fix(&mut s, ":", ".", "a colon between chapter and verse");
    fix(&mut s, " ", "", "spaces");
    if let Some(x) = s.strip_suffix("_StudyNote_Filament") {
        s = x.to_string();
        *mended.entry("a study note's id for its verse").or_default() += 1;
    }
    s
}

/// A verse number, without a part letter (`16b`).
fn verse_num(s: &str, mended: &mut BTreeMap<&'static str, usize>) -> Option<u32> {
    let digits = s.trim_end_matches(['a', 'b', 'c']);
    if digits.len() != s.len() {
        *mended.entry("a part letter (16b)").or_default() += 1;
    }
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// What a reference names.
#[derive(Debug, PartialEq)]
enum Refd {
    /// OSIS passages in KJV numbering, one for each part of a list.
    Bible(Vec<String>),
    Apocrypha,
}

/// Read a cleaned reference: `Gen.1.1`, `Gen.1.1-5`, `Gen.1.1-2.3`,
/// `Gen.1.1-Deut.34.12`, `Gen.1`, `Gen.1-3`, and lists of these after commas,
/// where a bare number is a verse of the chapter before it (or a chapter, in
/// a list of chapters).
fn read_ref(s: &str, mended: &mut BTreeMap<&'static str, usize>, renumbered: &mut usize) -> std::result::Result<Refd, String> {
    let bad = || format!("{s:?} is not a reference this reader knows");
    let mut out = Vec::new();
    let mut cur: Option<Point> = None;
    for part in s.split(',') {
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (a, Some(b)),
            None => (part, None),
        };
        // the start
        let fields: Vec<&str> = a.split('.').collect();
        let start: Point = match (fields.as_slice(), cur) {
            ([bk, c, v], _) if bk.starts_with(|c: char| c.is_ascii_alphabetic() || c.is_ascii_digit()) && !bk.bytes().all(|b| b.is_ascii_digit()) => {
                if APOCRYPHA.contains(bk) {
                    return Ok(Refd::Apocrypha);
                }
                (book_of(bk).ok_or_else(bad)?, c.parse().map_err(|_| bad())?, verse_num(v, mended).ok_or_else(bad)?)
            }
            ([bk, c], _) if !bk.bytes().all(|b| b.is_ascii_digit()) => {
                if APOCRYPHA.contains(bk) {
                    return Ok(Refd::Apocrypha);
                }
                (book_of(bk).ok_or_else(bad)?, c.parse().map_err(|_| bad())?, 0)
            }
            ([c, v], Some(p)) => (p.0, c.parse().map_err(|_| bad())?, verse_num(v, mended).ok_or_else(bad)?),
            ([n], Some(p)) if p.2 == 0 => (p.0, n.parse().map_err(|_| bad())?, 0),
            ([n], Some(p)) => (p.0, p.1, verse_num(n, mended).ok_or_else(bad)?),
            _ => return Err(bad()),
        };
        // the end, in the same terms as the start
        let end: Option<Point> = match b {
            None => None,
            Some(b) => {
                let f: Vec<&str> = b.split('.').collect();
                Some(match f.as_slice() {
                    [bk, c, v] => (book_of(bk).ok_or_else(bad)?, c.parse().map_err(|_| bad())?, verse_num(v, mended).ok_or_else(bad)?),
                    [bk, c] if !bk.bytes().all(|b| b.is_ascii_digit()) => (book_of(bk).ok_or_else(bad)?, c.parse().map_err(|_| bad())?, 0),
                    [c, v] if start.2 != 0 => (start.0, c.parse().map_err(|_| bad())?, verse_num(v, mended).ok_or_else(bad)?),
                    [n] if start.2 == 0 => (start.0, n.parse().map_err(|_| bad())?, 0),
                    [n] => (start.0, start.1, verse_num(n, mended).ok_or_else(bad)?),
                    _ => return Err(bad()),
                })
            }
        };
        let start = from_nlt(start, renumbered);
        let end = end.map(|e| from_nlt(e, renumbered));
        let p = match end {
            Some(e) if e != start => {
                if (e.2 == 0) != (start.2 == 0) {
                    return Err(bad());
                }
                format!("{}-{}", osis(start), osis(e))
            }
            _ => osis(start),
        };
        check_passage(&p).map_err(|e| format!("{s:?}: {e}"))?;
        out.push(p);
        cur = Some(end.unwrap_or(start));
    }
    Ok(Refd::Bible(out))
}

/// Split a link's text between the parts of a list (`Pss 115:10, 12`).
fn split_text(text: &str, n: usize) -> Option<Vec<String>> {
    if n == 1 {
        return Some(vec![text.to_string()]);
    }
    let mut parts: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find([',', ';']) {
        parts.push(rest[..=i].to_string());
        rest = &rest[i + 1..];
    }
    parts.push(rest.to_string());
    (parts.len() == n && parts.iter().all(|p| p.chars().any(|c| c.is_ascii_digit()))).then_some(parts)
}

// ------------------------------------------------------------- the reader

/// How an `?item=` link is resolved.
enum Target {
    /// A passage (a study note's, a theme article's).
    Passage(String),
    /// A dictionary entry by headword.
    Entry(String),
}

struct Reader2<'a> {
    st: Stats,
    fixes: &'a Corrections,
    used: Vec<bool>,
    items: HashMap<String, Target>,
    /// Textboxes and charts by name (dictionary).
    inserts: HashMap<String, Node>,
    /// References that need a correction.
    problems: Vec<String>,
    /// Inserts placed in an article.
    placed: std::collections::HashSet<String>,
    /// The dictionary's folder, where the maps' PDF files are.
    dir: Option<std::path::PathBuf>,
    /// Maps drawn so far, and the id of each file's.
    pictures: Vec<Picture>,
    picture_of: HashMap<String, String>,
}

const HEADINGS: [&str; 22] = [
    "h1", "h2", "h3", "h4", "h5", "intro-title", "intro-h1", "intro-sidebar-h1", "profile-title", "profile-h1", "profile-refs-title", "theme-title", "theme-h2", "theme-refs-title", "box-h2", "box-h2-poetic", "h2-list", "h2-preview", "caption-head", "list-0", "sn-ref-title", "contributor-head",
];
const PARAGRAPHS: [&str; 46] = [
    "", "fl", "sp", "list", "list-space", "list-1", "list-text", "list-text-fl", "extract", "extract-fl", "extract-fl-space", "preview-text", "preview-list", "preview-list-first", "preview-list-1", "td", "td-indent", "box-extract", "box-first", "caption-text", "contributor", "sn-text", "sn-list-1", "sn-list-2", "sn-list-3", "intro-body", "intro-body-fl", "intro-body-fl-sp", "intro-extract", "intro-list", "intro-list-sp", "intro-overview", "intro-sidebar-body-fl", "profile-body", "profile-body-fl", "profile-body-fl-sp", "profile-refs", "theme-body", "theme-body-fl", "theme-body-fl-sp", "theme-body-sp", "theme-list", "theme-list-sp", "theme-refs", "artfile", "toc",
];

fn styles_of(class: &str) -> Option<&'static [&'static str]> {
    Some(match class {
        "ital" => &["i"],
        "bold" | "sn-ref" | "sn-excerpt" | "intro-h2" => &["b"],
        "ital-bold" => &["b", "i"],
        "sc" | "era" | "divine-name" | "sn-sc" => &["sc"],
        "sc-ital" | "divine-name-ital" => &["i", "sc"],
        "bold-sc" | "bold-era" | "sn-ref-sc" | "sn-excerpt-sc" | "sn-excerpt-divine-name" | "intro-h2-sc" | "intro-h2-era" => &["b", "sc"],
        "ital-bold-sc" => &["b", "i", "sc"],
        // transliterations in Latin letters are italic; Hebrew and Greek letters aren't
        "hebrew" | "greek" | "aramaic" | "latin" => &["i"],
        "sup" => &["sup"],
        "sub" => &["sub"],
        "ital-super" => &["i", "sup"],
        // the line over the nomina sacra of manuscripts
        "overbar" => &["overline"],
        "sn-excerpt-roman" | "sn-hebrew-chars" | "right-arrow" | "lc" | "vn" => &[],
        _ => return None,
    })
}

fn is_hebrew_or_greek(s: &str) -> bool {
    s.chars().any(|c| ('\u{0590}'..='\u{05FF}').contains(&c) || ('\u{0370}'..='\u{03FF}').contains(&c) || ('\u{1F00}'..='\u{1FFF}').contains(&c))
}

impl<'a> Reader2<'a> {
    fn new(fixes: &'a Corrections) -> Self {
        Reader2 {
            st: Stats::default(),
            fixes,
            used: vec![false; fixes.len()],
            items: HashMap::new(),
            inserts: HashMap::new(),
            problems: vec![],
            placed: Default::default(),
            dir: None,
            pictures: vec![],
            picture_of: HashMap::new(),
        }
    }

    /// The key of an insert (`Textboxes/AbrahamsBosom`). The articles write an
    /// apostrophe-s as a capital S (AbrahamSBosom): a name that differs only
    /// in case is taken, if just one does.
    fn insert_key(&mut self, kind: &str, name: &str, count: bool) -> String {
        let key = format!("{kind}/{name}");
        if self.inserts.contains_key(&key) {
            return key;
        }
        let lower = key.to_lowercase();
        let same: Vec<&String> = self.inserts.keys().filter(|k| k.to_lowercase() == lower).collect();
        match same.as_slice() {
            [one] => {
                let one = (*one).clone();
                if count {
                    *self.st.mended.entry("a box or chart's name in other letter case").or_default() += 1;
                }
                one
            }
            _ => key,
        }
    }

    /// A map: its picture, drawn from its PDF, captioned by the rest of its body.
    fn map(&mut self, b: &mut RunBuilder, ins: &Node, styles: &mut Vec<&'static str>, block: Option<&'static str>, at: &str) {
        let title = ins.child("title").map(Node::text).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        let Some(body) = ins.child("body") else {
            self.problems.push(format!("{at}: map {title:?} has no body"));
            return;
        };
        let src = body.kids().iter().filter(|k| k.attr("class") == Some("artfile")).flat_map(|k| k.kids()).find(|k| k.name() == "img").and_then(|i| i.attr("src")).map(String::from);
        let Some(src) = src else {
            self.problems.push(format!("{at}: map {title:?} names no picture"));
            return;
        };
        let id = match self.picture_of.get(&src) {
            Some(id) => id.clone(),
            None => {
                let rel = Path::new(&src);
                if rel.is_absolute() || rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
                    self.problems.push(format!("{at}: map {src:?} is not a path inside Maps/"));
                    return;
                }
                // the articles write some file names in other letter case (1sam14.pdf for 1Sam14.pdf)
                let path = self.dir.as_ref().map(|d| d.join("Maps").join(rel)).map(|p| {
                    if p.is_file() {
                        return p;
                    }
                    let (Some(parent), Some(name)) = (p.parent(), p.file_name()) else { return p };
                    let want = name.to_string_lossy().to_lowercase();
                    let same: Vec<std::path::PathBuf> = std::fs::read_dir(parent)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path())
                        .filter(|q| q.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == want))
                        .collect();
                    match same.as_slice() {
                        [one] => {
                            *self.st.mended.entry("a map's file name in other letter case").or_default() += 1;
                            one.clone()
                        }
                        _ => p,
                    }
                });
                let data = match path.as_ref().map(std::fs::read) {
                    Some(Ok(d)) => d,
                    _ => {
                        self.problems.push(format!("{at}: map file {src} is not in the package"));
                        return;
                    }
                };
                let data = match crate::picture::convert(&data) {
                    Ok(d) => d,
                    Err(e) => {
                        self.problems.push(format!("{at}: map {src}: {e}"));
                        return;
                    }
                };
                let stem = rel.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let mut id: String = format!("map-{}", stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect::<String>());
                if self.pictures.iter().any(|p| p.id == id) {
                    id = format!("{id}-{}", self.pictures.len() + 1);
                }
                self.pictures.push(Picture { id: id.clone(), alt: format!("Map: {title}"), data, ..Picture::default() });
                self.picture_of.insert(src.clone(), id.clone());
                id
            }
        };
        *self.st.items.entry("Map placed".into()).or_default() += 1;
        b.begin_figure(&id);
        for k in body.kids() {
            if k.attr("class") != Some("artfile") {
                self.body(b, k, styles, block, at);
            }
        }
        b.end_figure(&title);
    }

    fn correction(&mut self, key: &str, text: &str) -> Option<String> {
        // white space compared as plain spaces (the source has no-break spaces)
        let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = flat(text);
        let i = self.fixes.iter().position(|(k, t, _)| k == key && (t == "*" || flat(t) == text))?;
        self.used[i] = true;
        self.st.corrected += 1;
        Some(self.fixes[i].2.clone())
    }

    /// The passages a reference names, or none (kept as text).
    fn resolve(&mut self, raw: &str, text: &str, at: &str) -> Vec<String> {
        let fixed = self.correction(raw, text);
        if fixed.as_deref() == Some("-") {
            self.st.unlinked.push(format!("{at}: {raw:?} ({text})"));
            return vec![];
        }
        let s = clean(fixed.as_deref().unwrap_or(raw), &mut self.st.mended);
        match read_ref(&s, &mut self.st.mended, &mut self.st.renumbered) {
            Ok(Refd::Bible(v)) => v,
            Ok(Refd::Apocrypha) => {
                self.st.apocrypha += 1;
                vec![]
            }
            Err(e) => {
                self.problems.push(format!("{at}: link {raw:?} ({text}): {e}"));
                vec![]
            }
        }
    }

    /// An item's own passage.
    fn passage(&mut self, raw: &str, at: &str) -> Option<String> {
        let key = format!("refs:{raw}");
        let fixed = self.correction(&key, "*");
        let s = clean(fixed.as_deref().unwrap_or(raw), &mut self.st.mended);
        match read_ref(&s, &mut self.st.mended, &mut self.st.renumbered) {
            Ok(Refd::Bible(v)) if v.len() == 1 => Some(v[0].clone()),
            Ok(_) => {
                self.problems.push(format!("{at}: passage {raw:?} is not one Bible passage"));
                None
            }
            Err(e) => {
                self.problems.push(format!("{at}: passage {raw:?}: {e}"));
                None
            }
        }
    }

    fn body(&mut self, b: &mut RunBuilder, n: &Node, styles: &mut Vec<&'static str>, block: Option<&'static str>, at: &str) {
        match n {
            Node::Text(t) => {
                let st = styles.clone();
                b.text(t, &st, &[], block);
            }
            Node::El { name, kids, .. } => match name.as_str() {
                "p" => {
                    let class = n.attr("class").unwrap_or("");
                    if class == "artfile" {
                        *self.st.left_out.entry("image".into()).or_default() += 1;
                        return;
                    }
                    let (brk, blk) = if HEADINGS.contains(&class) {
                        ("par", Some("heading"))
                    } else if class.starts_with("poetry") || class.starts_with("intro-poetry") {
                        (if class.ends_with("-sp") || class == "poetry-1" { "par" } else { "line" }, Some("verse"))
                    } else {
                        if !PARAGRAPHS.contains(&class) {
                            *self.st.unknown.entry(format!("p.{class}")).or_default() += 1;
                        }
                        ("par", block)
                    };
                    b.brk(brk);
                    // a tab at the start of a paragraph is only an indent
                    let skip = usize::from(kids.first().is_some_and(|k| k.name() == "tab"));
                    for k in &kids[skip..] {
                        self.body(b, k, styles, blk, at);
                    }
                }
                "span" => {
                    let class = n.attr("class").unwrap_or("");
                    let add: &[&str] = match styles_of(class) {
                        Some(_) if matches!(class, "hebrew" | "greek" | "aramaic") && is_hebrew_or_greek(&n.text()) => &[],
                        Some(s) => s,
                        None => {
                            *self.st.unknown.entry(format!("span.{class}")).or_default() += 1;
                            &[]
                        }
                    };
                    let before = styles.len();
                    for s in add {
                        if !styles.contains(s) {
                            styles.push(s);
                        }
                    }
                    for k in kids {
                        self.body(b, k, styles, block, at);
                    }
                    styles.truncate(before);
                }
                "a" => self.link(b, n, styles, block, at),
                "include_items" => {
                    let src = n.attr("src").unwrap_or("");
                    let name = n.attr("name").unwrap_or("");
                    let kind = src.rsplit('/').next().unwrap_or(src).trim_end_matches(".xml").to_string();
                    // the articles write an apostrophe-s as a capital S (AbrahamSBosom for
                    // AbrahamsBosom): a name that differs only in case, if just one does
                    let key = self.insert_key(&kind, name, true);
                    self.placed.insert(key.clone());
                    match self.inserts.get(&key).cloned() {
                        Some(ins) if kind == "Maps" => self.map(b, &ins, styles, block, at),
                        Some(ins) => {
                            if let Some(body) = ins.child("body") {
                                for k in body.kids() {
                                    self.body(b, k, styles, block, at);
                                }
                            }
                        }
                        None if kind == "Pictures" => *self.st.left_out.entry("pictures (not in the package)".into()).or_default() += 1,
                        None => self.problems.push(format!("{at}: {kind} {name:?} is not in the package")),
                    }
                }
                "table" => {
                    // a table in a table's cell: a line to a row
                    let nested = b.in_table();
                    if nested {
                        b.brk("line");
                    } else {
                        b.begin_table();
                        self.st.tables += 1;
                    }
                    for tr in kids.iter().filter(|k| k.name() == "tr") {
                        if nested {
                            b.brk("line");
                        } else {
                            b.row();
                        }
                        for (i, td) in tr.kids().iter().filter(|k| k.name() == "td").enumerate() {
                            if !nested {
                                b.cell(false, None);
                            } else if i > 0 {
                                let st = styles.clone();
                                b.text(" · ", &st, &[], block);
                            }
                            // a cell's paragraphs are lines of it
                            for (j, p) in td.kids().iter().enumerate() {
                                if j > 0 && p.name() == "p" {
                                    b.brk("line");
                                }
                                for k in p.kids() {
                                    self.body(b, k, styles, block, at);
                                }
                            }
                        }
                    }
                    if !nested {
                        b.end_table();
                    }
                }
                "img" => *self.st.left_out.entry("image".into()).or_default() += 1,
                "br" => b.brk("line"),
                // between an abbreviation and what it stands for
                "tab" => {
                    let st = styles.clone();
                    b.text(" \u{2013} ", &st, &[], block);
                }
                // an en space (U+2002) written as an element
                "x2002" => {
                    let st = styles.clone();
                    b.text(" ", &st, &[], block);
                }
                "tr" | "td" | "body" => {
                    for k in kids {
                        self.body(b, k, styles, block, at);
                    }
                }
                other => {
                    *self.st.unknown.entry(other.to_string()).or_default() += 1;
                    for k in kids {
                        self.body(b, k, styles, block, at);
                    }
                }
            },
        }
    }

    fn link(&mut self, b: &mut RunBuilder, n: &Node, styles: &mut Vec<&'static str>, block: Option<&'static str>, at: &str) {
        let href = n.attr("href").unwrap_or("").to_string();
        let text = n.text();
        let plain = |me: &mut Self, b: &mut RunBuilder, styles: &mut Vec<&'static str>| {
            for k in n.kids() {
                me.body(b, k, styles, block, at);
            }
        };
        if n.attr("class") == Some("apocrypha") {
            self.st.apocrypha += 1;
            return plain(self, b, styles);
        }
        if href.starts_with('#') {
            self.st.anchors += 1;
            return plain(self, b, styles);
        }
        let refs: Vec<String> = if let Some(item) = href.strip_prefix("?item=") {
            match self.items.get(item) {
                Some(Target::Passage(p)) => vec![p.clone()],
                Some(Target::Entry(h)) => vec![format!("entry:{h}")],
                None => {
                    // a study note stands for its verse
                    match item.strip_suffix("_StudyNote_Filament") {
                        Some(v) => self.resolve(v, &text, at),
                        None => {
                            self.st.dead_items.push(format!("{at}: {item}"));
                            vec![]
                        }
                    }
                }
            }
        } else {
            let raw = href.trim_start().trim_start_matches('\\').trim_start();
            if raw.len() != href.len() {
                *self.st.mended.entry("spaces or a backslash before it").or_default() += 1;
            }
            let raw = raw.strip_prefix("?bref=").unwrap_or(raw);
            self.resolve(raw, &text, at)
        };
        if refs.is_empty() {
            return plain(self, b, styles);
        }
        let only_text = n.kids().iter().all(|k| matches!(k, Node::Text(_)));
        match split_text(&text, refs.len()) {
            Some(parts) if only_text || refs.len() == 1 => {
                if refs.len() == 1 && !only_text {
                    // styled text inside one link: each piece keeps the link
                    self.styled_link(b, n, styles, block, &refs, at);
                } else {
                    for (t, r) in parts.iter().zip(&refs) {
                        let st = styles.clone();
                        b.text(t, &st, std::slice::from_ref(r), block);
                    }
                }
                self.st.links += refs.len();
            }
            _ => {
                self.problems.push(format!("{at}: link {href:?} names {} passages but its text {text:?} doesn't split into as many", refs.len()));
                plain(self, b, styles);
            }
        }
    }

    fn styled_link(&mut self, b: &mut RunBuilder, n: &Node, styles: &mut Vec<&'static str>, block: Option<&'static str>, refs: &[String], at: &str) {
        for k in n.kids() {
            match k {
                Node::Text(t) => {
                    let st = styles.clone();
                    b.text(t, &st, refs, block);
                }
                Node::El { name, kids, .. } if name == "span" => {
                    let before = styles.len();
                    for s in styles_of(k.attr("class").unwrap_or("")).unwrap_or(&[]) {
                        if !styles.contains(s) {
                            styles.push(s);
                        }
                    }
                    for kk in kids {
                        if let Node::Text(t) = kk {
                            let st = styles.clone();
                            b.text(t, &st, refs, block);
                        } else {
                            self.body(b, kk, styles, block, at);
                        }
                    }
                    styles.truncate(before);
                }
                other => self.body(b, other, styles, block, at),
            }
        }
    }

    fn runs(&mut self, item: &Node, at: &str) -> Vec<crate::Run> {
        let mut b = RunBuilder::default();
        if let Some(body) = item.child("body") {
            let mut styles = Vec::new();
            for k in body.kids() {
                self.body(&mut b, k, &mut styles, None, at);
            }
        }
        b.take()
    }

    fn finish(mut self) -> Result<Stats> {
        for (i, used) in self.used.iter().enumerate() {
            if !used {
                let (a, t, _) = &self.fixes[i];
                self.st.unused_corrections.push(format!("{a}\t{t}"));
            }
        }
        if !self.problems.is_empty() || !self.st.unused_corrections.is_empty() {
            let mut msg = format!("{} references need a correction (mappings/tyndale-open-notes.tsv or -dictionary.tsv)", self.problems.len());
            for p in self.problems.iter().take(200) {
                msg.push_str("\n  ");
                msg.push_str(p);
            }
            if !self.st.unused_corrections.is_empty() {
                msg.push_str(&format!("\n{} corrections were never used:", self.st.unused_corrections.len()));
                for u in &self.st.unused_corrections {
                    msg.push_str("\n  ");
                    msg.push_str(u);
                }
            }
            return Err(Error::Invalid(msg));
        }
        Ok(self.st)
    }
}

fn release(root: &Node, st: &mut Stats) {
    if let Some(r) = root.attr("release")
        && st.release.is_empty()
    {
        st.release = r.to_string();
    }
}

/// The book a book introduction is about, from its link name (`Gen`,
/// `AmosIntro`, `ICor`, `IIPet`).
fn intro_book(name: &str) -> Option<&'static str> {
    book_of(name.strip_suffix("Intro").unwrap_or(name))
}

// ------------------------------------------------------------ study notes

/// Read the Tyndale Open Study Notes from the unpacked folder. Entries come
/// in this order: for each book one entry on the whole book (its summary,
/// then its introduction), its study notes; then the profiles and theme articles, on their
/// passages.
pub fn read_notes(dir: &Path, fixes: &Corrections) -> Result<(Vec<Entry>, Stats)> {
    let mut r = Reader2::new(fixes);
    r.st.rights = read_rights(dir)?;
    let load = |f: &str| parse(&dir.join(f));
    let (summaries, intros, notes, profiles, themes) = (load("BookIntroSummaries.xml")?, load("BookIntros.xml")?, load("StudyNotes.xml")?, load("Profiles.xml")?, load("ThemeNotes.xml")?);
    for root in [&summaries, &intros, &notes, &profiles, &themes] {
        release(root, &mut r.st);
    }
    // links to items: profiles and themes by name, introductions by book
    let mut book_passage: HashMap<&'static str, String> = HashMap::new();
    for it in items(&intros) {
        let raw = it.child("refs").map(Node::text).unwrap_or_default();
        let name = it.attr("name").unwrap_or("");
        let p = r.passage(&raw, name).ok_or_else(|| Error::Invalid(format!("{name}: no passage")))?;
        let book = p.split('.').next().and_then(book_of).ok_or_else(|| Error::Invalid(format!("{name}: {p}")))?;
        book_passage.insert(book, p);
    }
    for root in [&profiles, &themes] {
        for it in items(root) {
            let (name, kind) = (it.attr("name").unwrap_or(""), it.attr("typename").unwrap_or(""));
            let raw = it.child("refs").map(Node::text).unwrap_or_default();
            if let Some(p) = r.passage(&raw, name) {
                r.items.insert(format!("{name}_{kind}_Filament"), Target::Passage(p.clone()));
                // the theme articles' links name them as either kind
                r.items.insert(format!("{name}_ThemeNote_Filament"), Target::Passage(p.clone()));
                r.items.insert(format!("{name}_Profile_Filament"), Target::Passage(p));
            }
        }
    }
    let links: Vec<String> = [&summaries, &intros, &notes, &profiles, &themes]
        .iter()
        .flat_map(|root| items(root).flat_map(collect_hrefs))
        .filter_map(|h| h.strip_prefix("?item=").map(String::from))
        .filter(|h| h.contains("_BookIntro_"))
        .collect();
    for l in links {
        let name = l.split("_BookIntro_").next().unwrap_or("");
        if let Some(p) = intro_book(name).and_then(|b| book_passage.get(b)) {
            r.items.insert(l.clone(), Target::Passage(p.clone()));
        }
    }

    let mut entries = Vec::new();
    // the books in the study notes' order
    let mut by_book: Vec<(&'static str, Vec<&Node>)> = Vec::new();
    for it in items(&notes) {
        let raw = it.child("refs").map(Node::text).unwrap_or_default();
        let book = raw.split('.').next().and_then(book_of).ok_or_else(|| Error::Invalid(format!("study note {raw:?}: unknown book")))?;
        match by_book.last_mut() {
            Some((b, v)) if *b == book => v.push(it),
            _ => by_book.push((book, vec![it])),
        }
    }
    let whole_book = |root: &Node, book: &str| -> Option<Node> {
        items(root).find(|it| it.child("refs").map(Node::text).unwrap_or_default().split('.').next().and_then(book_of) == Some(book)).cloned()
    };
    for (book, notes) in &by_book {
        // the summary (purpose, author, date, setting) and the introduction make one entry on the book
        let mut book_runs = Vec::new();
        for (root, kind) in [(&summaries, "BookIntroSummary"), (&intros, "BookIntro")] {
            let it = whole_book(root, book).ok_or_else(|| Error::Invalid(format!("{book}: no {kind}")))?;
            let at = it.attr("name").unwrap_or(kind).to_string();
            // an introduction must be on the whole book
            let raw = it.child("refs").map(Node::text).unwrap_or_default();
            let p = r.passage(&raw, &at);
            let whole = p.as_deref().is_some_and(|p| covers_book(p, book));
            if !whole {
                return Err(Error::Invalid(format!("{at}: {raw:?} is not the whole of {book}")));
            }
            *r.st.items.entry(kind.into()).or_default() += 1;
            book_runs.extend(r.runs(&it, &at));
        }
        entries.push(Entry { passage: Some(book.to_string()), label: String::new(), runs: book_runs });
        for it in notes {
            let raw = it.child("refs").map(Node::text).unwrap_or_default();
            let at = it.attr("name").unwrap_or(&raw).to_string();
            let p = r.passage(&raw, &at);
            *r.st.items.entry("StudyNote".into()).or_default() += 1;
            let runs = r.runs(it, &at);
            if let Some(p) = p {
                entries.push(Entry { passage: Some(p), label: String::new(), runs });
            }
        }
    }
    for root in [&profiles, &themes] {
        for it in items(root) {
            let raw = it.child("refs").map(Node::text).unwrap_or_default();
            let at = it.attr("name").unwrap_or(&raw).to_string();
            let p = r.passage(&raw, &at);
            *r.st.items.entry(it.attr("typename").unwrap_or("?").into()).or_default() += 1;
            let runs = r.runs(it, &at);
            if let Some(p) = p {
                entries.push(Entry { passage: Some(p), label: String::new(), runs });
            }
        }
    }
    let n_summaries = items(&summaries).count();
    if n_summaries != by_book.len() {
        return Err(Error::Invalid(format!("{n_summaries} book summaries for {} books with notes", by_book.len())));
    }
    Ok((entries, r.finish()?))
}

fn collect_hrefs(n: &Node) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(h) = n.attr("href").filter(|_| n.name() == "a") {
        out.push(h.to_string());
    }
    for k in n.kids() {
        out.extend(collect_hrefs(k));
    }
    out
}

/// Is `p` (`Gen.1.1-Gen.50.26`) the whole of the book in the KJV?
fn covers_book(p: &str, book: &str) -> bool {
    let Some(b) = sheaf_refs::book_index(book).map(|i| &sheaf_refs::BOOKS[i]) else { return false };
    let v = sheaf_refs::v11n::KJV;
    let Some(chapters) = v.chapters(b) else { return false };
    let last_c = chapters.len() as u32;
    let last_v = v.verses(b, last_c).unwrap_or(0);
    p == format!("{book}.1.1-{book}.{last_c}.{last_v}")
}

// ------------------------------------------------------------- dictionary

/// A dictionary article's names, from its title: `Abdon (Person)` →
/// `Abdon`; `Kadesh, Kadesh-Barnea` → both; `Daniel, Book of` → `Daniel`
/// (a later part is another name only if it starts with the same three
/// letters). Asterisks (terms not in the NLT) are dropped.
pub fn names(title: &str) -> Vec<String> {
    let t = title.replace('*', "");
    let t = match t.find(" (") {
        Some(i) if t.trim_end().ends_with(')') => t[..i].to_string(),
        _ => t,
    };
    let parts: Vec<&str> = t.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    let Some(first) = parts.first() else { return vec![] };
    let stem: String = first.chars().take(3).collect::<String>().to_lowercase();
    let mut out = vec![first.to_string()];
    for p in &parts[1..] {
        if p.chars().take(3).collect::<String>().to_lowercase() == stem && !out.iter().any(|o| o == p) {
            out.push(p.to_string());
        }
    }
    out
}

/// A dictionary entry and its other names.
pub type NamedEntry = (DictEntry, Vec<String>);

/// Read the Tyndale Open Bible Dictionary from the unpacked folder: its
/// introduction, then the articles in order, each with its text boxes and
/// charts where the article places them, and its maps drawn from their PDF
/// files. Pictures (not in the package) are left out.
pub fn read_dictionary(dir: &Path, fixes: &Corrections) -> Result<(Vec<NamedEntry>, Vec<Picture>, Stats)> {
    let mut r = Reader2::new(fixes);
    r.dir = Some(dir.to_path_buf());
    r.st.rights = read_rights(dir)?;
    let intro = parse(&dir.join("_INTRODUCTION.xml"))?;
    let mut letters = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(dir.join("Articles"))?.collect::<std::io::Result<Vec<_>>>()?.into_iter().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "xml")).collect();
    files.sort();
    for f in &files {
        letters.push(parse(f)?);
    }
    for (kind, file) in [("Textboxes", "Textboxes/Textboxes.xml"), ("Charts", "Charts/Charts.xml"), ("Maps", "Maps/Maps.xml")] {
        let root = parse(&dir.join(file))?;
        release(&root, &mut r.st);
        for it in items(&root) {
            r.inserts.insert(format!("{kind}/{}", it.attr("name").unwrap_or("")), it.clone());
        }
    }
    for root in &letters {
        release(root, &mut r.st);
    }
    // article names for links; a text box's link leads to the article it is in
    for root in &letters {
        for it in items(root).filter(|it| it.attr("typename") == Some("Article")) {
            let name = it.attr("name").unwrap_or("");
            let title = it.child("title").map(Node::text).unwrap_or_default();
            if let Some(h) = names(&title).into_iter().next() {
                r.items.insert(format!("{name}_Article_TyndaleOpenBibleDictionary"), Target::Entry(h.clone()));
                for inc in includes(it) {
                    let key = r.insert_key("Textboxes", &inc, false);
                    let real = key.strip_prefix("Textboxes/").unwrap_or(&inc).to_string();
                    r.items.insert(format!("{real}_Textbox_TyndaleOpenBibleDictionary"), Target::Entry(h.clone()));
                }
            }
        }
    }
    let mut out = Vec::new();
    for it in items(&intro) {
        let title = it.child("title").map(Node::text).unwrap_or_default();
        *r.st.items.entry("Introduction".into()).or_default() += 1;
        let runs = r.runs(it, "introduction");
        out.push((DictEntry { headword: title.trim().to_string(), runs }, vec![]));
    }
    for root in &letters {
        for it in items(root) {
            let kind = it.attr("typename").unwrap_or("");
            if kind == "DictionaryLetter" {
                continue; // the list of a letter's articles
            }
            if kind != "Article" {
                return Err(Error::Invalid(format!("unexpected {kind} item in the articles")));
            }
            let title = it.child("title").map(Node::text).unwrap_or_default();
            let mut ns = names(&title);
            if ns.is_empty() {
                return Err(Error::Invalid(format!("article {:?} has no title", it.attr("name"))));
            }
            let headword = ns.remove(0);
            *r.st.items.entry("Article".into()).or_default() += 1;
            let at = it.attr("name").unwrap_or(&headword).to_string();
            let runs = r.runs(it, &at);
            out.push((DictEntry { headword, runs }, ns));
        }
    }
    let mut unplaced: Vec<&String> = r.inserts.keys().filter(|k| !r.placed.contains(*k)).collect();
    unplaced.sort();
    for k in unplaced {
        r.problems.push(format!("{k} is in no article"));
    }
    let pictures = std::mem::take(&mut r.pictures);
    Ok((out, pictures, r.finish()?))
}

fn includes(n: &Node) -> Vec<String> {
    let mut out = Vec::new();
    if n.name() == "include_items" && n.attr("src").is_some_and(|s| s.contains("Textboxes")) {
        out.extend(n.attr("name").map(String::from));
    }
    for k in n.kids() {
        out.extend(includes(k));
    }
    out
}

// ----------------------------------------------------------------- import

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Package {
    StudyNotes,
    Dictionary,
}

impl Package {
    /// Which package an unpacked folder holds.
    pub fn of(dir: &Path) -> Result<Package> {
        match (dir.join("StudyNotes.xml").is_file(), dir.join("Articles").is_dir()) {
            (true, false) => Ok(Package::StudyNotes),
            (false, true) => Ok(Package::Dictionary),
            _ => Err(Error::Invalid(format!("{}: neither the Tyndale Open Study Notes (StudyNotes.xml) nor the Bible Dictionary (Articles/)", dir.display()))),
        }
    }
    fn names(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Package::StudyNotes => ("com.tyndale.open-study-notes", "Tyndale Open Study Notes", "TOSN", "tyndale_open-studynotes.zip"),
            Package::Dictionary => ("com.tyndale.open-bible-dictionary", "Tyndale Open Bible Dictionary", "TOBD", "TyndaleOpenBibleDictionary.zip"),
        }
    }
}

/// The year in the README's `Copyright (C) 2022 by Tyndale House Publishers`.
fn copyright_year(rights: &str) -> Result<&str> {
    let after = rights.split_once("Copyright (C) ").map(|x| x.1).ok_or_else(|| Error::Invalid("the README states no copyright".into()))?;
    let (year, rest) = after.split_once(' ').unwrap_or((after, ""));
    if year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit()) && rest.starts_with("by Tyndale House Publishers") {
        Ok(year)
    } else {
        Err(Error::Invalid(format!("unexpected copyright statement: {:?}", &after[..after.len().min(60)])))
    }
}

/// Convert an unpacked package (the folder holding `_README.txt`) to `out`.
/// `revision` is recorded with the package's release, e.g. the zip's SHA-256.
pub fn import(dir: &Path, out: &Path, revision: &str, fixes: &Corrections) -> Result<(Package, Stats, crate::Written)> {
    let pkg = Package::of(dir)?;
    let (id, title, abbrev, zip) = pkg.names();
    let (notes, dict, pictures, st) = match pkg {
        Package::StudyNotes => {
            let (e, st) = read_notes(dir, fixes)?;
            (e, vec![], vec![], st)
        }
        Package::Dictionary => {
            let (d, p, st) = read_dictionary(dir, fixes)?;
            (vec![], d, p, st)
        }
    };
    let year = copyright_year(&st.rights)?;
    let attribution = format!(
        "{title}, copyright © {year} Tyndale House Publishers, CC BY-SA 4.0. Adapted from {title}. The original work by Tyndale House Publishers is available for free at http://www.tyndaleopenresources.com."
    );
    let mut changes = String::from(
        "Converted to Sheaf. References in the NLT's numbering are moved to the KJV's (3 John 1:15 to 1:14, Revelation 12:18 to 13:1); typing slips in references are mended, and wrong ones corrected or kept as text without a link (sheaf mappings/tyndale-open-notes.tsv and -dictionary.tsv); references to the Apocrypha are kept as text.",
    );
    if pkg == Package::Dictionary {
        changes.push_str(" Text boxes, charts and maps are placed in their articles, charts as tables, maps drawn from their PDF files as pictures. The photographs the articles name are not in the package and are left out.");
    } else {
        changes.push_str(" Each book's summary and introduction make one entry on the whole book; profiles and theme articles are entries on their passages.");
    }
    let version = format!("{}.{revision}", st.release);
    let source = format!("{SOURCE}wp-content/themes/tyndale-openresources/files/{zip}");
    let notes_text = format!("Licensed under CC BY-SA 4.0, as the package's README says: {}", st.rights);
    let meta: Vec<(String, String)> = [
        ("resource.id", id),
        ("resource.version", &version),
        ("resource.title", title),
        ("resource.abbreviation", abbrev),
        ("resource.language", "en"),
        ("license.spdx", "CC-BY-SA-4.0"),
        ("license.permitted_uses", "display,redistribute,modify,commercial,ai-ingest"),
        ("license.attribution", &attribution),
        ("license.notes", &notes_text),
        ("license.changes", &changes),
        ("provenance.source", &source),
        ("provenance.revision", &version),
        ("provenance.converter", concat!("sheaf-import-commentary ", env!("CARGO_PKG_VERSION"))),
        ("text.direction", "ltr"),
        ("text.normalization", "source"),
    ]
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .to_vec();
    let slug = match pkg {
        Package::StudyNotes => "tyndale-open-notes",
        Package::Dictionary => "tyndale-open-dictionary",
    };
    let written = match pkg {
        Package::StudyNotes => crate::write(&notes, &meta, slug, out)?,
        Package::Dictionary => {
            let (entries, also): (Vec<DictEntry>, Vec<Vec<String>>) = dict.into_iter().unzip();
            crate::write_dictionary_with(&entries, &also, &pictures, &meta, slug, out)?
        }
    };
    Ok((pkg, st, written))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> std::result::Result<Refd, String> {
        let mut m = BTreeMap::new();
        let mut n = 0;
        read_ref(&clean(s, &mut m), &mut m, &mut n)
    }
    fn bible(v: &[&str]) -> std::result::Result<Refd, String> {
        Ok(Refd::Bible(v.iter().map(|s| s.to_string()).collect()))
    }

    #[test]
    fn references() {
        assert_eq!(r("Gen.1.1"), bible(&["Gen.1.1"]));
        assert_eq!(r("Gen.1.1-2.3"), bible(&["Gen.1.1-Gen.2.3"]));
        assert_eq!(r("Gen.1.22-25"), bible(&["Gen.1.22-Gen.1.25"]));
        assert_eq!(r("Gen.1.1-Deut.34.12"), bible(&["Gen.1.1-Deut.34.12"]));
        assert_eq!(r("Ps.115.10,12"), bible(&["Ps.115.10", "Ps.115.12"]));
        assert_eq!(r("Exod.28.5-8,15,33"), bible(&["Exod.28.5-Exod.28.8", "Exod.28.15", "Exod.28.33"]));
        assert_eq!(r("Rom.16.3-5,14-15"), bible(&["Rom.16.3-Rom.16.5", "Rom.16.14-Rom.16.15"]));
        assert_eq!(r("Pr.8.22-31"), bible(&["Prov.8.22-Prov.8.31"]));
        assert_eq!(r("1Thes.4.13"), bible(&["1Thess.4.13"]));
        assert_eq!(r("Gen.49.33\u{2013}50.13"), bible(&["Gen.49.33-Gen.50.13"]));
        assert_eq!(r("Neh.11.1--13.31"), bible(&["Neh.11.1-Neh.13.31"]));
        assert_eq!(r("Exod.3.1-4:17"), bible(&["Exod.3.1-Exod.4.17"]));
        assert_eq!(r("1Kgs.15.17, 21"), bible(&["1Kgs.15.17", "1Kgs.15.21"]));
        assert_eq!(r("1Cor.10.16b-17"), bible(&["1Cor.10.16-1Cor.10.17"]));
        assert_eq!(r("2Chr.28.12_StudyNote_Filament"), bible(&["2Chr.28.12"]));
        assert_eq!(r("IIKgs.23.29"), bible(&["2Kgs.23.29"]));
        assert_eq!(r("IJn.1.8"), bible(&["1John.1.8"]));
        // the NLT's two verses the KJV numbers otherwise
        assert_eq!(r("3Jn.1.13-15"), bible(&["3John.1.13-3John.1.14"]));
        assert_eq!(r("3Jn.1.15"), bible(&["3John.1.14"]));
        assert_eq!(r("Rev.12.18-13.18"), bible(&["Rev.13.1-Rev.13.18"]));
        assert_eq!(r("Rev.12.1-18"), bible(&["Rev.12.1-Rev.13.1"]));
        assert_eq!(r("2Macc.2.4-8"), Ok(Refd::Apocrypha));
        // never a guess
        for bad in ["Gen.1.3-2", "Acts.8.32-25", "Rev.6.12-24", "Mt.26.55", "Esther.2.7", "", "Gen.51.1", "Ps.135.5,136"] {
            assert!(r(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn text_split_for_lists() {
        assert_eq!(split_text("Pss 115:10, 12", 2), Some(vec!["Pss 115:10,".into(), " 12".into()]));
        assert_eq!(split_text("1:3", 1), Some(vec!["1:3".into()]));
        assert_eq!(split_text("Proverbs 5", 2), None);
    }

    #[test]
    fn copyright() {
        assert_eq!(copyright_year("README.txt Tyndale Open Study Notes Copyright (C) 2022 by Tyndale House Publishers. License: …").unwrap(), "2022");
        assert!(copyright_year("Copyright (C) 2022 by Someone Else").is_err());
    }

    #[test]
    fn article_names() {
        assert_eq!(names("Abdon (Person)"), ["Abdon"]);
        assert_eq!(names("Aaronites*"), ["Aaronites"]);
        assert_eq!(names("Kadesh, Kadesh-Barnea"), ["Kadesh", "Kadesh-Barnea"]);
        assert_eq!(names("Fast, Fasting"), ["Fast", "Fasting"]);
        assert_eq!(names("Daniel, Book of"), ["Daniel"]);
        assert_eq!(names("Sun, City of the"), ["Sun"]);
        assert_eq!(names("Abel-Beth-Maacah (Maachah*)"), ["Abel-Beth-Maacah"]);
        assert_eq!(names("Kingdom of God, Kingdom of Heaven"), ["Kingdom of God", "Kingdom of Heaven"]);
    }

    #[test]
    fn introductions_name_their_book() {
        assert_eq!(intro_book("Gen"), Some("Gen"));
        assert_eq!(intro_book("AmosIntro"), Some("Amos"));
        assert_eq!(intro_book("ICor"), Some("1Cor"));
        assert_eq!(intro_book("IIPet"), Some("2Pet"));
        assert_eq!(intro_book("IIIJn"), Some("3John"));
        assert_eq!(intro_book("IChrIntro"), Some("1Chr"));
        assert_eq!(intro_book("Isa"), Some("Isa"));
    }
}
