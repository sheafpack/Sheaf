//! John Trapp's commentaries (1646–1660), as the Text Creation Partnership
//! transcribed them from Early English Books Online (TEI P5, released under
//! CC0 1.0): the Pentateuch (*A Clavis to the Bible*, A94797), Ezra to the
//! Psalms (A63066), Proverbs to Daniel (A63069), the minor prophets
//! (A63068), the first three Gospels (A63067), John (A94796), and the
//! Epistles and Revelation (A63065). Joshua to 2 Chronicles, first printed
//! in the collected *Annotations* of 1662, and Acts, in a part of the 1647
//! volume the TCP didn't transcribe, are not among them.
//!
//! Trapp quotes a verse's words and comments on them: `Vers. 2. Vanity of
//! Vanities] Or, most vain vanity…`, then more of the verse's words in
//! paragraphs of their own (`And hasteth to the place] Heb. panteth…`).
//! Each verse becomes an entry of those paragraphs, the words quoted in
//! bold (the bracket kept, as printed), the margin's notes as footnotes,
//! the references linked and the printed page numbers kept; the verse's
//! number, which the entry's passage names, is left out. What comes before
//! a chapter's first verse is an entry on the chapter, a book's title and
//! argument one on the book; title pages, dedications, prefaces, verses to
//! the author, tables, errata and the other works bound in the volumes are
//! entries without a passage.
//!
//! Every quotation is checked against a KJV: a numbered one is placed by
//! its text where its number is clearly wrong (and listed), an unnumbered
//! one that is clearly a later verse's goes there; numbers must go up.
//! Problems are collected and fail the import.
//!
//! The markup is read strictly, as Poole's is ([`crate::poole`]): every
//! element, attribute, glyph and gap is named. Words the transcribers
//! couldn't read are `〈…〉` and letters `•`, unless the corrections fill
//! them.

use std::collections::HashMap;

use crate::poole::{Counts, Kind, Look, Mend, Par, Piece, Raw, Reader, bad, check_attrs, chapter_head, count, dump_of, mend, plain, short, write_raw};
use crate::xml::{El, Node};
use crate::{Entry, Error, Result};

/// One of the TCP's transcriptions.
pub struct Volume {
    pub tcp: &'static str,
    /// How entries without a passage name it.
    pub label: &'static str,
    pub printed: &'static str,
    pub books: &'static [&'static str],
    /// Another of Trapp's works bound in the volume.
    pub other: Option<&'static str>,
}

/// The volumes, in the Bible's order.
pub const VOLUMES: [Volume; 7] = [
    Volume { tcp: "A94797", label: "On the Pentateuch", printed: "A Clavis to the Bible, or, A New Comment upon the Pentateuch (London: Timothy Garthwait, 1649)", books: &["Gen", "Exod", "Lev", "Num", "Deut"], other: None },
    Volume { tcp: "A63066", label: "On Ezra to the Psalms", printed: "A Commentary or Exposition upon the Books of Ezra, Nehemiah, Esther, Job and Psalms (London: T. R. and E. M. for Thomas Newberry, 1657)", books: &["Ezra", "Neh", "Esth", "Job", "Ps"], other: None },
    Volume { tcp: "A63069", label: "On Proverbs to Daniel", printed: "A Commentary or Exposition upon these following Books of Holy Scripture: Proverbs of Solomon, Ecclesiastes, the Song of Songs, Isaiah, Jeremiah, Lamentations, Ezekiel & Daniel (London: Robert White for Nevil Simmons, 1660)", books: &["Prov", "Eccl", "Song", "Isa", "Jer", "Lam", "Ezek", "Dan"], other: None },
    Volume { tcp: "A63068", label: "On the minor prophets", printed: "A Commentary or Exposition upon the XII Minor Prophets (London: Thomas Newcomb for Philemon Stephens, 1654)", books: &["Hos", "Joel", "Amos", "Obad", "Jonah", "Mic", "Nah", "Hab", "Zeph", "Hag", "Zech", "Mal"], other: Some("The Righteous Man's Recompence") },
    Volume { tcp: "A63067", label: "On the Gospels", printed: "A Commentary or Exposition upon the Four Evangelists, and the Acts of the Apostles (London: A. M. for John Bellamie, 1647)", books: &["Matt", "Mark", "Luke"], other: None },
    Volume { tcp: "A94796", label: "On John", printed: "A Brief Commentary or Exposition upon the Gospel according to St John (London: A. M. for John Bellamie, 1646)", books: &["John"], other: None },
    Volume { tcp: "A63065", label: "On the Epistles and Revelation", printed: "A Commentary or Exposition upon all the Epistles, and the Revelation of John the Divine (London: A. M. for John Bellamy, 1647)", books: &["Rom", "1Cor", "2Cor", "Gal", "Eph", "Phil", "Col", "1Thess", "2Thess", "1Tim", "2Tim", "Titus", "Phlm", "Heb", "Jas", "1Pet", "2Pet", "1John", "2John", "3John", "Jude", "Rev"], other: Some("The Marrow of Many Good Authours") },
];

/// The resource's metadata; `revisions` are the TCP repositories' commits,
/// by volume.
pub fn meta(id: &str, abbrev: &str, revisions: &[String]) -> Vec<(String, String)> {
    let short: Vec<&str> = revisions.iter().map(|r| &r[..r.len().min(7)]).collect();
    let ids: Vec<&str> = VOLUMES.iter().map(|v| v.tcp).collect();
    [
        ("resource.id", id.to_string()),
        ("resource.version", short.join("+")),
        ("resource.title", "Trapp's Commentary".into()),
        ("resource.abbreviation", abbrev.into()),
        ("resource.language", "en".into()),
        ("license.spdx", "CC0-1.0".into()),
        ("license.permitted_uses", "display,redistribute,modify,commercial,ai-ingest".into()),
        (
            "license.notes",
            format!(
                "The text, printed from 1646 to 1660, is in the public domain. This transcription is the Text Creation Partnership's (EEBO-TCP {}), keyed from the page images of Early English Books Online, which the Partnership has made available for reuse under Creative Commons 0 1.0 Universal. Words broken at a line's end are joined; words the transcribers couldn't read are 〈…〉 and letters •, except where other printings agree on them.",
                ids.join(", ")
            ),
        ),
        ("provenance.source", ids.iter().map(|t| format!("https://github.com/textcreationpartnership/{t}")).collect::<Vec<_>>().join(" ")),
        ("provenance.revision", ids.iter().zip(revisions).map(|(t, r)| format!("{t}@{r}")).collect::<Vec<_>>().join(" ")),
        ("provenance.converter", concat!("sheaf-import-commentary ", env!("CARGO_PKG_VERSION")).into()),
        ("book.author", "John Trapp".into()),
        ("book.published", VOLUMES.iter().map(|v| v.printed).collect::<Vec<_>>().join("; ")),
        (
            "book.description",
            "John Trapp's commentaries on the books of the Bible, as first printed (1646–1660): the verses' words, each with his notes, full of other places of Scripture, sayings of the fathers and stories. Joshua to 2 Chronicles (first printed in 1662) and Acts are not in the transcriptions this comes from.".into(),
        ),
        ("text.direction", "ltr".into()),
        ("text.normalization", "source".into()),
    ]
    .map(|(a, b)| (a.to_string(), b))
    .to_vec()
}

/// What a book's title must name (upper case, `U` as `V`, `J` as `I`).
const NAMES: &[(&str, &[&str])] = &[
    ("Gen", &["GENESIS"]),
    ("Exod", &["EXOD"]),
    ("Lev", &["LEVIT"]),
    ("Num", &["NVMBER"]),
    ("Deut", &["DEVTER"]),
    ("Ezra", &["EZRA"]),
    ("Neh", &["NEHEMIAH"]),
    ("Esth", &["ESTHER"]),
    ("Job", &["IOB"]),
    ("Ps", &["PSALM"]),
    ("Prov", &["PROVERB"]),
    ("Eccl", &["ECCLESIAST"]),
    ("Song", &["CANTICLES"]),
    ("Isa", &["ISAIAH"]),
    ("Jer", &["IEREMIAH"]),
    ("Lam", &["LAMENTATIONS"]),
    ("Ezek", &["EZEKIEL"]),
    ("Dan", &["DANIEL"]),
    ("Hos", &["HOSEA"]),
    ("Joel", &["IOEL"]),
    ("Amos", &["AMOS"]),
    ("Obad", &["OBADIAH"]),
    ("Jonah", &["IONAH"]),
    ("Mic", &["MICAH"]),
    ("Nah", &["NAHVM"]),
    ("Hab", &["HABAKKVK"]),
    ("Zeph", &["ZEPHANIAH"]),
    ("Hag", &["HAGGAI"]),
    ("Zech", &["ZACHARIAH"]),
    ("Mal", &["MALACHI"]),
    ("Matt", &["MATTHEW"]),
    ("Mark", &["MARKE"]),
    ("Luke", &["LVKE"]),
    ("John", &["IOHN"]),
    ("Rom", &["ROMANES"]),
    ("1Cor", &["FIRST", "CORINTHIANS"]),
    ("2Cor", &["SECOND", "CORINTHIANS"]),
    ("Gal", &["GALATIANS"]),
    ("Eph", &["EPHESIANS"]),
    ("Phil", &["PHILIPPIANS"]),
    ("Col", &["COLOSSIANS"]),
    ("1Thess", &["FIRST", "THESSALONIANS"]),
    ("2Thess", &["SECOND", "THESSALONIANS"]),
    ("1Tim", &["FIRST", "TIMOTHY"]),
    ("2Tim", &["SECOND", "TIMOTHY"]),
    ("Titus", &["TITVS"]),
    ("Phlm", &["PHILEMON"]),
    ("Heb", &["HEBREWS"]),
    ("Jas", &["IAMES"]),
    ("1Pet", &["FIRST", "PETER"]),
    ("2Pet", &["SECOND", "PETER"]),
    ("1John", &["FIRST", "IOHN"]),
    ("2John", &["SECOND", "IOHN"]),
    ("3John", &["THIRD", "IOHN"]),
    ("Jude", &["IVDE"]),
    ("Rev", &["REVELATION"]),
];

fn upper(s: &str) -> String {
    s.to_uppercase().replace('U', "V").replace('J', "I").replace('Ʋ', "V")
}

/// Matter outside the commentary: the TCP's division types, as named here.
fn matter(typ: &str) -> Option<&'static str> {
    Some(match typ {
        "title_page" => "title page",
        "second_title_page" => "second title page",
        "frontispiece" => "frontispiece",
        "dedication" => "dedication",
        "encomium" | "encomia" => "verses to the author",
        "to_the_reader" => "to the reader",
        "to_the_book" => "to the book",
        "preface" => "preface",
        "errata" | "erratum" => "errata",
        "table_of_contents" => "table of contents",
        "Scripture_index" | "list_of_works_cited" => "table of texts of Scripture",
        "index" => "table of things",
        "publishers_advertisement" => "books sold by the publisher",
        "by_the_same_author" => "books by the same author",
        "imprimatur" => "imprimatur",
        _ => return None,
    })
}

// ----------------------------------------------------------------------
// Verse numbers and quoted words

/// A verse number printed before a paragraph (`Vers. 2.`, `Verse 14, 15.`,
/// `VERSE 1.`, the printers' and keyers' slips `Vese 7.`, `V. 11.`): the
/// verses (none if the number is unread, `Verse 1•.`), and how many bytes
/// it takes.
fn verse_prefix(s: &str) -> Option<(Option<(u32, u32)>, usize)> {
    let t = s.trim_start();
    let word = ["VERSE", "Verse", "Verso", "Veese", "Ve•se", "Vers", "Vese", "Ver", "Ner", "V"].iter().find(|w| t.starts_with(**w))?;
    let mut rest = &t[word.len()..];
    if rest.starts_with(char::is_alphabetic) {
        return None;
    }
    let stop = rest.starts_with(['.', ':', ',']);
    if (*word == "V" || *word == "Ner") && !stop {
        return None;
    }
    rest = if stop { &rest[1..] } else { rest }.trim_start();
    let digits = |r: &str| -> Option<(u32, usize)> {
        let d: String = r.chars().take_while(char::is_ascii_digit).collect();
        if d.is_empty() { None } else { Some((d.parse().ok()?, d.len())) }
    };
    let verses = match digits(rest) {
        // a stray stop in a number: `Vers. 1.3.` (13); the words will say which verse
        Some((_, n)) if rest[n..].starts_with('.') && digits(&rest[n + 1..]).is_some_and(|(x, m)| rest[n + 1 + m..].starts_with('.') && rest[..n].parse::<u32>().is_ok_and(|a| x != a + 1)) => {
            let (_, m) = digits(&rest[n + 1..]).expect("checked");
            rest = &rest[n + 1 + m..];
            None
        }
        // a digit the keyers couldn't read: `1•.`
        Some((_, n)) if rest[n..].starts_with('•') => {
            rest = &rest[n + '•'.len_utf8()..];
            None
        }
        Some((a, n)) => {
            rest = &rest[n..];
            let mut b = a;
            // more verses: `14, 15.`, `14 & 15.`, `19.20, 21, 22, 23.`
            loop {
                let r2 = rest.trim_start_matches([',', '&', '-', '.', ' ']);
                match digits(r2) {
                    Some((x, m)) if r2.len() < rest.len() && x == b + 1 => {
                        b = x;
                        rest = &r2[m..];
                    }
                    _ => break,
                }
            }
            Some((a, b))
        }
        // `Vers. i.`: the printer's roman one
        None if rest.starts_with(['i', 'I']) && rest[1..].starts_with('.') => {
            rest = &rest[1..];
            Some((1, 1))
        }
        None if rest.starts_with('•') => {
            rest = rest.trim_start_matches('•');
            None
        }
        None if rest.starts_with("〈…〉") => {
            rest = &rest["〈…〉".len()..];
            None
        }
        // no number at all: `Ver. Six daies…`
        None if stop && rest.starts_with(char::is_uppercase) => None,
        None => return None,
    };
    rest = rest.strip_prefix(['.', ',', ':']).unwrap_or(rest);
    // `Vers. 8.For lo`: no space after the stop
    if !(rest.is_empty() || rest.starts_with(' ') || rest.starts_with(char::is_uppercase)) {
        return None;
    }
    let rest = rest.trim_start();
    Some((verses, s.len() - rest.len()))
}

/// Words too common to say which verse a quotation is.
const COMMON: &[&str] = &[
    "the", "and", "for", "but", "his", "him", "her", "she", "not", "you", "our", "was", "all", "are", "has", "had", "who", "why", "how", "now", "out", "one", "may", "let", "did", "say", "see", "can", "nor", "yet", "any", "own", "its", "thy", "hee", "shee", "mee",
    "wee", "yee", "bee", "thou", "thee", "thine", "shalt", "shall", "unto", "vnto", "that", "with", "haue", "have", "hath", "will", "them", "they", "their", "from", "this", "these", "those", "which", "when", "then", "there", "were", "what", "your", "upon", "vpon",
    "said", "saith", "also", "into", "been", "euen", "even", "doth", "doeth", "neither", "euer", "ever", "every", "euery", "whom", "whose", "should", "would", "could", "because", "becaus",
];

/// Words of a verse or a quotation, for finding one in the other, spelled
/// as nearly as they are now spelled: u and v, i, j and y as one, doubled
/// letters single, a final e left out, then the first letter and the
/// consonants (`grasse` and `grass` are `grs`, `cloathing` and `clothing`
/// `clthng`); words of three letters or more so spelled, and not too
/// common to tell verses apart. A hyphen joins (`sheep-folds`).
fn words(s: &str) -> HashMap<String, i64> {
    let mut b = HashMap::new();
    for w in s.split(|c: char| c.is_whitespace() || c == '—') {
        let w = sheaf_core::text::latin_norm(&w.replace('-', ""));
        if w.len() < 3 || !w.chars().all(|c| c.is_ascii_alphabetic()) || COMMON.contains(&w.as_str()) {
            continue;
        }
        let mut k = String::new();
        for c in w.chars().map(|c| match c {
            'u' => 'v',
            'j' | 'y' => 'i',
            c => c,
        }) {
            if !k.ends_with(c) {
                k.push(c);
            }
        }
        if k.len() > 3 && k.ends_with('e') {
            k.pop();
        }
        if k.len() < 3 {
            continue;
        }
        let mut sk = String::new();
        for (i, c) in k.chars().enumerate() {
            if (i == 0 || !"aeio".contains(c)) && !sk.ends_with(c) {
                sk.push(c);
            }
        }
        *b.entry(sk).or_default() += 1;
    }
    b
}

/// A verse's number alone before a paragraph's quotation (`4. I will lay
/// thy Cities waste] …`): the number and the bytes it takes.
fn bare_number(s: &str) -> Option<(u32, usize)> {
    let t = s.trim_start();
    let d: String = t.chars().take_while(char::is_ascii_digit).collect();
    let rest = t[d.len()..].strip_prefix(". ")?;
    let close = s.find(']')?;
    if d.is_empty() || !rest.starts_with(char::is_uppercase) || close > 400 || s[..close].contains('[') {
        return None;
    }
    Some((d.parse().ok()?, s.len() - rest.len()))
}

/// Leave out the first `n` bytes of the pieces' text (notes kept).
fn drop_front(pieces: &mut Vec<Piece>, mut n: usize) {
    let mut i = 0;
    while n > 0 && i < pieces.len() {
        if let Piece::Text(t, _) = &mut pieces[i] {
            if t.len() <= n {
                n -= t.len();
                pieces.remove(i);
                continue;
            }
            *t = t[n..].to_string();
            n = 0;
        }
        i += 1;
    }
}

/// The words quoted before a paragraph's `]`, made bold; `None` if the
/// paragraph quotes nothing.
fn embolden(pieces: &mut Vec<Piece>, limit: usize) -> Option<String> {
    let text = plain(pieces);
    let end = text.find(']')? + 1;
    if text[..end].chars().count() > limit || text[..end].contains('[') {
        return None;
    }
    let mut left = end;
    let mut out = Vec::new();
    for p in pieces.drain(..) {
        match p {
            Piece::Text(t, l) if left > 0 => {
                if t.len() <= left {
                    left -= t.len();
                    out.push(Piece::Text(t, Look { b: true, ..l }));
                } else {
                    out.push(Piece::Text(t[..left].to_string(), Look { b: true, ..l }));
                    out.push(Piece::Text(t[left..].to_string(), l));
                    left = 0;
                }
            }
            p => out.push(p),
        }
    }
    *pieces = out;
    Some(text[..end].to_string())
}

/// How much of a quotation's words a verse has (0 to 1), a word and its
/// longer forms as one (`know`, `known`); `None` if it has none to compare.
fn within(q: &HashMap<String, i64>, v: &HashMap<String, i64>) -> Option<f64> {
    let n: i64 = q.values().sum();
    if n == 0 {
        return None;
    }
    let found: i64 = q
        .iter()
        .map(|(w, k)| {
            let there: i64 = v.iter().filter(|(x, _)| x == &w || (w.len() >= 4 && x.len() >= 4 && (x.starts_with(w.as_str()) || w.starts_with(x.as_str())))).map(|(_, c)| c).sum();
            *k.min(&there)
        })
        .sum();
    Some(found as f64 / n as f64)
}

// ----------------------------------------------------------------------
// Reading

/// A paragraph of a chapter, before it is placed.
struct Item {
    /// The verses its printed number names.
    verses: Option<(u32, u32)>,
    /// A number printed alone (`4. I will lay…]`, its bytes): Trapp numbers
    /// his points so too, so it is a verse's only if the words are.
    bare: Option<usize>,
    /// Marked as a verse, its number unread (`Verse 1•.`, `Vers. 1.3.`).
    marked: bool,
    /// The words it quotes, if any.
    quote: Option<String>,
    par: Par,
}

pub struct Trapp {
    pub entries: Vec<Entry>,
    pub counts: Counts,
    /// Everything wrong; any fails the import.
    pub problems: Vec<String>,
    /// Chapters with no notes.
    pub missing: Vec<String>,
    /// Paragraphs placed by their text, not their number.
    pub placed: Vec<String>,
    /// Each entry's text as read, after corrections: (entry, where, text).
    pub dump: Vec<(String, String, String)>,
}

struct Out<'a> {
    rd: Reader,
    kjv: &'a HashMap<String, String>,
    raws: Vec<Raw>,
    problems: Vec<String>,
    missing: Vec<String>,
    placed: Vec<String>,
    /// Printed pages begun between paragraphs: they open the next one.
    pages: Vec<Piece>,
    labels: HashMap<String, usize>,
    /// Misnumbered paragraphs the words can't place: (chapter, the words
    /// quoted as printed) → the verses, and whether it was used.
    numbers: HashMap<(String, String), ((u32, u32), bool)>,
}

pub(crate) fn wrap(c: &El) -> El {
    El { name: "x".into(), attrs: vec![], kids: vec![Node::El(c.clone())], at: c.at }
}

impl Out<'_> {
    fn par(&mut self, kind: Kind, pieces: Vec<Piece>) -> Par {
        Blocks { rd: &mut self.rd, pages: &mut self.pages }.par(kind, pieces)
    }

    fn pieces(&mut self, c: &El) -> Result<Vec<Piece>> {
        self.rd.pieces(c, Look::default())
    }

    /// A page break between paragraphs.
    fn page(&mut self, c: &El) -> Result<()> {
        Blocks { rd: &mut self.rd, pages: &mut self.pages }.page(c)
    }

    /// A unique label for an entry without a passage.
    fn label(&mut self, l: String) -> String {
        let n = self.labels.entry(l.clone()).or_default();
        *n += 1;
        if *n == 1 { l } else { format!("{l} ({n})") }
    }

    /// Headings, paragraphs, verses and the like, in order.
    fn blocks(&mut self, d: &El, pars: &mut Vec<Par>) -> Result<()> {
        Blocks { rd: &mut self.rd, pages: &mut self.pages }.blocks(d, pars)
    }

    fn front(&mut self, d: &El, label: String) -> Result<()> {
        let mut raw = Raw { passage: None, label: self.label(label), pars: Vec::new() };
        self.blocks(d, &mut raw.pars)?;
        if raw.pars.is_empty() {
            count(&mut self.rd.counts, "divisions with no text (left out)", 1);
        } else {
            self.raws.push(raw);
        }
        Ok(())
    }

    /// Another of Trapp's works bound in the volume: its title, then an
    /// entry for each of its divisions.
    fn other(&mut self, d: &El, work: &str) -> Result<()> {
        let mut title = Raw { passage: None, label: self.label(format!("{work}, title")), pars: Vec::new() };
        for c in d.els() {
            if c.name == "div" {
                check_attrs(c, &["type", "n"])?;
                let head = c.els().find(|h| h.name == "head").map(|h| short(&h.plain().replace('ſ', "s"))).unwrap_or_default();
                let head: String = head.chars().take(60).collect();
                self.front(c, format!("{work}, {}", head.trim_end_matches(['.', ',', ' '])))?;
            } else {
                self.blocks(&wrap(c), &mut title.pars)?;
            }
        }
        if !title.pars.is_empty() {
            self.raws.push(title);
        }
        count(&mut self.rd.counts, "other works bound in the volumes", 1);
        Ok(())
    }

    fn book(&mut self, d: &El, osis: &'static str) -> Result<()> {
        // the title, and its paragraphs before the chapters (`Vpon the Epistle … to the EPHESIANS.`)
        let head = upper(&d.els().take_while(|c| c.name != "div").filter(|c| matches!(c.name.as_str(), "head" | "p")).map(El::plain).collect::<Vec<_>>().join(" ").replace('ſ', "s"));
        let names = NAMES.iter().find(|n| n.0 == osis).map_or(&[][..], |n| n.1);
        if names.is_empty() || !names.iter().all(|n| head.contains(n)) {
            self.problems.push(format!("{osis}: the book's title doesn't name it: {}", short(&head)));
        }
        let mut intro = Raw { passage: Some(osis.to_string()), label: String::new(), pars: Vec::new() };
        let mut chapters = 0usize;
        let kids: Vec<&El> = d.els().collect();
        // a book of one chapter has its notes in the book itself
        let one: El;
        let mut items: Vec<&El> = kids.clone();
        let want = sheaf_refs::v11n::KJV.books().find(|b| b.osis == osis).and_then(|b| sheaf_refs::v11n::KJV.chapters(b)).map_or(0, |c| c.len());
        if want == 1 && !kids.iter().any(|c| c.name == "div") {
            let first = kids.iter().position(|c| c.name != "head" && c.name != "pb").unwrap_or(kids.len());
            let end = kids.iter().rposition(|c| !matches!(c.name.as_str(), "trailer" | "closer")).map_or(kids.len(), |x| x + 1);
            one = El { name: "div".into(), attrs: vec![("n".into(), "1".into()), ("type".into(), "chapter".into())], kids: kids[first..end].iter().map(|c| Node::El((*c).clone())).collect(), at: d.at };
            items = kids[..first].to_vec();
            items.push(&one);
            items.extend(&kids[end..]);
            count(&mut self.rd.counts, "books of one chapter, their notes read as a chapter", 1);
        }
        // a first chapter with no division of its own (Psalm 1, before PSAL. II.): its verses' paragraphs
        let first_div = kids.iter().position(|c| c.name == "div");
        let numbered = |c: &El| c.name == "p" && verse_prefix(&c.plain().replace('ſ', "s")).is_some_and(|(v, _)| v.is_some());
        let lead: El;
        if let Some(fd) = first_div
            && want > 1
            && (kids[fd].els().find(|h| h.name == "head").and_then(|h| chapter_number(&h.plain().replace('ſ', "s"))) == Some(2) || kids[fd].attr("n") == Some("2"))
            && let Some(vi) = kids[..fd].iter().position(|c| numbered(c))
        {
            lead = El { name: "div".into(), attrs: vec![("n".into(), "1".into()), ("type".into(), "chapter".into())], kids: kids[vi..fd].iter().map(|c| Node::El((*c).clone())).collect(), at: kids[vi].at };
            items = kids[..vi].to_vec();
            items.push(&lead);
            items.extend(&kids[fd..]);
            count(&mut self.rd.counts, "first chapters with no division of their own (Psalm 1), read as chapter 1", 1);
        }
        for c in items {
            match (c.name.as_str(), c.attr("type")) {
                ("head", _) | ("p", _) | ("argument", _) | ("q", _) | ("lg", _) if chapters == 0 => {
                    let mut ps = Vec::new();
                    self.blocks(&wrap(c), &mut ps)?;
                    intro.pars.extend(ps);
                }
                ("pb", _) => self.page(c)?,
                ("div", Some("chapter" | "Psalm")) => {
                    check_attrs(c, &["n", "type"])?;
                    let prev = chapters;
                    let head_n = c.els().find(|h| h.name == "head").and_then(|h| chapter_number(&h.plain().replace('ſ', "s")));
                    let n_attr: Option<usize> = c.attr("n").and_then(|n| n.parse().ok());
                    let n = if head_n == Some(prev + 1) || n_attr == Some(prev + 1) {
                        prev + 1
                    } else if self.reads_as(c, osis, prev + 1) >= 0.5 && self.reads_as(c, osis, prev + 1) > self.reads_as(c, osis, head_n.or(n_attr).unwrap_or(0)) {
                        // misnumbered in the printing or the transcription (chapter 15 keyed XXV)
                        count(&mut self.rd.counts, "chapters misnumbered in the printing or the transcription, placed by the words they quote", 1);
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
                        count(&mut self.rd.counts, "chapters the transcribers numbered otherwise than their printed heading", 1);
                    }
                    if n > prev + 1 {
                        self.missing.push(format!("{osis}: chapters {}–{}", prev + 1, n - 1));
                    }
                    if prev == 0 && !intro.pars.is_empty() {
                        self.raws.push(std::mem::replace(&mut intro, Raw { passage: None, label: String::new(), pars: Vec::new() }));
                    }
                    // a division over more chapters (`CHAP. XXXVI. and CHAP. XXXVII.`)
                    let last = c.els().find(|h| h.name == "head").and_then(|h| chapter_last(&h.plain().replace('ſ', "s"))).filter(|l| *l > n).unwrap_or(n);
                    if last > n {
                        count(&mut self.rd.counts, "divisions over more than one chapter", 1);
                    }
                    chapters = last;
                    self.chapter(osis, c, n as u32, last as u32)?;
                }
                ("trailer" | "closer", _) => {
                    check_attrs(c, &[])?;
                    let p = self.pieces(c)?;
                    count(&mut self.rd.counts, "closing lines (with the last entry)", 1);
                    let par = self.par(Kind::Plain, p);
                    match self.raws.last_mut() {
                        Some(r) if chapters > 0 => r.pars.push(par),
                        _ => return bad(format!("{osis}: a closing line before the chapters")),
                    }
                }
                (other, t) => return bad(format!("byte {}: <{other} type={t:?}> in a book isn't known yet", c.at)),
            }
        }
        if chapters == 0 && !intro.pars.is_empty() {
            self.raws.push(intro);
        }
        if chapters != want {
            self.missing.push(format!("{osis}: notes on {chapters} chapters, the KJV has {want}"));
        }
        Ok(())
    }

    /// How much of the words a chapter's first numbered paragraphs quote
    /// are in chapter `ch`'s verses of those numbers (0 to 1).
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
        fn quotes(e: &El, out: &mut Vec<String>) {
            for c in e.els() {
                match c.name.as_str() {
                    "head" | "p" => {
                        let mut t = String::new();
                        text(c, &mut t);
                        out.push(t.replace('ſ', "s").split_whitespace().collect::<Vec<_>>().join(" "));
                    }
                    "div" => quotes(c, out),
                    _ => {}
                }
            }
        }
        let mut ts = Vec::new();
        quotes(d, &mut ts);
        let fits: Vec<f64> = ts
            .iter()
            .filter_map(|t| {
                let t = match chapter_cut(t) {
                    Some(n) => &t[n..],
                    None => t,
                };
                let (Some((v, _)), n) = verse_prefix(t)? else { return None };
                let q = &t[n..];
                let q = &q[..q.find(']').unwrap_or(q.len()).min(400.min(q.len()))];
                let k = self.kjv.get(&format!("{osis}.{ch}.{v}"))?;
                let b = words(q);
                if b.values().sum::<i64>() < 2 {
                    return None;
                }
                within(&b, &words(k))
            })
            .take(6)
            .collect();
        if fits.is_empty() { 0.0 } else { fits.iter().sum::<f64>() / fits.len() as f64 }
    }

    fn chapter(&mut self, osis: &str, d: &El, ch: u32, last: u32) -> Result<()> {
        let cid = format!("{osis}.{ch}");
        let whole = if last > ch { format!("{osis}.{ch}-{osis}.{last}") } else { cid.clone() };
        let mut kjv: Vec<HashMap<String, i64>> = Vec::new();
        while let Some(t) = self.kjv.get(&format!("{cid}.{}", kjv.len() + 1)) {
            kjv.push(words(t));
        }
        if kjv.is_empty() {
            return bad(format!("{cid}: not in the KJV given"));
        }
        let mut items: Vec<Item> = Vec::new();
        self.items(d, &cid, true, &mut items)?;
        self.place(&cid, &whole, &kjv, items);
        Ok(())
    }

    /// A chapter's (or a verse's) paragraphs, read into items.
    fn items(&mut self, d: &El, cid: &str, chapter: bool, items: &mut Vec<Item>) -> Result<()> {
        let mut heads = 0;
        // a heading quoting words: the paragraph after it is their note
        let mut open: Option<Item> = None;
        let close = |open: &mut Option<Item>, items: &mut Vec<Item>| {
            if let Some(it) = open.take() {
                items.push(it);
            }
        };
        for c in d.els() {
            match c.name.as_str() {
                "head" => {
                    check_attrs(c, &["type"])?;
                    close(&mut open, items);
                    heads += 1;
                    let mut p = self.pieces(c)?;
                    let text = plain(&p);
                    if chapter && heads == 1 {
                        // CHAP. I. Verse 1. In the beginning]
                        let cut = match chapter_cut(&text) {
                            Some(cut) => cut,
                            // a book of one chapter: its first verse's heading
                            None if verse_prefix(&text).is_some() => 0,
                            None => return bad(format!("{cid}: the chapter's heading {:?} names no chapter", short(&text))),
                        };
                        drop_front(&mut p, cut);
                        if plain(&p).trim().is_empty() {
                            count(&mut self.rd.counts, "chapter headings (the entry's passage names the chapter)", 1);
                            self.pages.extend(p.into_iter().filter(|x| matches!(x, Piece::Page(_))));
                            continue;
                        }
                        count(&mut self.rd.counts, "chapter headings quoting the first verse (the chapter's number left out)", 1);
                    }
                    let verses = verse_prefix(&plain(&p)).and_then(|(v, n)| {
                        drop_front(&mut p, n);
                        v
                    });
                    // a heading is the words quoted, bracket or not
                    let q = plain(&p);
                    let quote = q.trim().to_string();
                    let mut b = Vec::new();
                    for x in p {
                        b.push(match x {
                            Piece::Text(t, l) => Piece::Text(t, Look { b: true, ..l }),
                            x => x,
                        });
                    }
                    let par = self.par(Kind::Plain, b);
                    open = Some(Item { verses, bare: None, marked: false, quote: Some(quote), par });
                }
                "div" => {
                    check_attrs(c, &["type", "n"])?;
                    close(&mut open, items);
                    match c.attr("type") {
                        // the Gospels: a verse's division, the words quoted in its heading
                        Some("verse" | "phrase") => {
                            let mut sub = Vec::new();
                            self.items(c, cid, false, &mut sub)?;
                            if c.attr("type") == Some("verse") {
                                let n: Option<u32> = c.attr("n").and_then(|n| n.parse().ok());
                                match (sub.first_mut(), n) {
                                    (Some(first), Some(n)) if first.verses.is_none() => first.verses = Some((n, n)),
                                    (Some(first), Some(n)) if first.verses.is_some_and(|v| v.0 != n) => {
                                        count(&mut self.rd.counts, "verse divisions the transcribers numbered otherwise than printed (the printing followed)", 1)
                                    }
                                    _ => {}
                                }
                            }
                            items.extend(sub);
                        }
                        // Deuteronomy's treatises on the commandments, in a chapter
                        Some("section") => {
                            let mut pars = Vec::new();
                            self.blocks(c, &mut pars)?;
                            count(&mut self.rd.counts, "sections within a chapter's notes", 1);
                            items.extend(pars.into_iter().map(|par| Item { verses: None, bare: None, marked: false, quote: None, par }));
                        }
                        // Psalm 119's parts
                        Some("part") => self.items(c, cid, false, items)?,
                        t => return bad(format!("byte {}: <div type={t:?}> in a chapter", c.at)),
                    }
                }
                "p" => {
                    check_attrs(c, &["n"])?;
                    let mut p = self.pieces(c)?;
                    if let Some(mut it) = open.take() {
                        // the note on the words in the heading
                        it.par.pieces.push(Piece::Text(" ".into(), Look::default()));
                        it.par.pieces.append(&mut p);
                        items.push(it);
                        continue;
                    }
                    let mut marked = false;
                    let mut verses = verse_prefix(&plain(&p)).and_then(|(v, n)| {
                        drop_front(&mut p, n);
                        marked = v.is_none();
                        v
                    });
                    // a number alone before words quoted: `4. I will lay thy Cities waste]`
                    let mut bare = None;
                    if verses.is_none()
                        && let Some((v, n)) = bare_number(&plain(&p))
                    {
                        verses = Some((v, v));
                        bare = Some(n);
                    }
                    let quote = embolden(&mut p, 400);
                    if verses.is_some() && quote.is_none() {
                        count(&mut self.rd.counts, "numbered paragraphs quoting no words", 1);
                    }
                    let par = self.par(Kind::Plain, p);
                    items.push(Item { verses, bare, marked, quote, par });
                }
                "q" | "lg" | "list" | "l" | "epigraph" | "closer" | "trailer" | "bibl" | "label" | "figure" | "note" | "gap" => {
                    close(&mut open, items);
                    let mut pars = Vec::new();
                    self.blocks(&wrap(c), &mut pars)?;
                    items.extend(pars.into_iter().map(|par| Item { verses: None, bare: None, marked: false, quote: None, par }));
                }
                "pb" | "milestone" => {
                    if let Some(o) = &mut open {
                        // between the heading and its note
                        let mut x = Vec::new();
                        self.rd.inline(&wrap(c), Look::default(), &mut x, false)?;
                        o.par.pieces.extend(x);
                    } else {
                        self.blocks(&wrap(c), &mut Vec::new())?;
                    }
                }
                other => return bad(format!("byte {}: <{other}> in a chapter isn't known yet", c.at)),
            }
        }
        close(&mut open, items);
        Ok(())
    }

    /// Put a chapter's items in entries by verse, checking them against the KJV.
    fn place(&mut self, cid: &str, whole: &str, kjv: &[HashMap<String, i64>], items: Vec<Item>) {
        let mut head = Raw { passage: Some(whole.to_string()), label: String::new(), pars: Vec::new() };
        let mut verses: Vec<Raw> = Vec::new();
        let mut cur: (u32, u32) = (0, 0);
        let nv = kjv.len() as u32;
        let range = |(a, b): (u32, u32)| if a == b { format!("{cid}.{a}") } else { format!("{cid}.{a}-{cid}.{b}") };
        for mut it in items {
            let q = it.quote.as_deref().map(words).unwrap_or_default();
            let words: i64 = q.values().sum();
            let fits: Vec<f64> = kjv.iter().map(|v| within(&q, v).unwrap_or(0.0)).collect();
            // the verse after the current one that has most of the words, the nearest of equals
            let mut best = cur.1 + 1;
            for v in cur.1 + 1..=nv {
                if fits[v as usize - 1] > fits.get(best as usize - 1).copied().unwrap_or(-1.0) {
                    best = v;
                }
            }
            let bestfit = fits.get(best as usize - 1).copied().unwrap_or(0.0);
            // and in the whole chapter, for the report
            let anywhere = (0..fits.len()).max_by(|x, y| fits[*x].total_cmp(&fits[*y]).then(y.cmp(x))).map_or(1, |i| i as u32 + 1);
            let own = |(a, b): (u32, u32)| (a..=b).filter_map(|v| fits.get(v as usize - 1).copied()).fold(-1.0f64, f64::max);
            // a number alone is the verse's only if its words are there, more than in the verse before
            if let (Some(n), Some(v)) = (it.bare, it.verses) {
                let here = if cur.0 > 0 { own(cur) } else { -1.0 };
                if own(v) >= 0.5 && own(v) > here && v.0 > cur.1 {
                    drop_front(&mut it.par.pieces, n);
                    count(&mut self.rd.counts, "verse numbers printed without Vers. (their words the verse's)", 1);
                } else {
                    it.verses = None;
                }
            }
            let at = match it.verses {
                // a verse of the passage the entry before covers (`Vers. 10, 11, 12.`, then `Vers. 12.`)
                Some(v) if cur.0 > 0 && v.0 >= cur.0 && v.1 <= cur.1 => Some(cur),
                Some(v) => {
                    let o = own(v);
                    let key = (cid.to_string(), it.quote.clone().unwrap_or_default());
                    // a number that can't be right here: past the chapter's end, or back before the verse before
                    let impossible = v.1 > nv || (cur.0 > 0 && v.0 <= cur.1);
                    // past the chapter's end half the words will do; going back, most
                    let enough = if v.1 > nv { 0.5 } else { 0.75 };
                    let near = (cur.1 + 1..=nv.min(cur.1 + 5)).find(|n| fits[*n as usize - 1] >= enough);
                    let here = if cur.0 > 0 { own(cur) } else { -1.0 };
                    if let Some(&(n, used)) = self.numbers.get(&key) {
                        if used {
                            self.problems.push(format!("{cid}: the table's verse for {:?} matches twice", key.1));
                        }
                        self.numbers.insert(key, (n, true));
                        count(&mut self.rd.counts, "paragraphs placed by the table of misnumbered verses", 1);
                        self.placed.push(format!("{} is {} (the table): {}", range(v), range(n), short(it.quote.as_deref().unwrap_or(""))));
                        Some(n)
                    } else if here >= 0.75 && words >= 1 && {
                        // past the chapter's end, or a number that doesn't fit going on: the verse before
                        // has the words; going back, only if the next verses have fewer of them
                        let back = cur.0 > 0 && v.0 <= cur.1 && v.1 <= nv;
                        if back { here > bestfit } else { here >= bestfit && (v.1 > nv || (o < 0.5 && words >= 2)) }
                    } {
                        // more of the verse before: its words are there (`Verse 38. There the Eagles` after 37)
                        count(&mut self.rd.counts, "paragraphs numbered as another verse, quoting the verse before (kept with it)", 1);
                        self.placed.push(format!("{} is {} ({here:.2}): {}", range(v), range(cur), short(it.quote.as_deref().unwrap_or(""))));
                        Some(cur)
                    } else if words >= 2 && bestfit >= 0.75 && bestfit * words as f64 >= 1.99 && bestfit - o.max(0.0) >= 0.5 && best > cur.1 && here < bestfit {
                        count(&mut self.rd.counts, "paragraphs numbered as another verse than they quote, placed by their words", 1);
                        self.placed.push(format!("{} is {cid}.{best} ({bestfit:.2} against {o:.2}): {}", range(v), short(it.quote.as_deref().unwrap_or(""))));
                        Some((best, best))
                    } else if impossible && words >= 1 && let Some(n) = near {
                        count(&mut self.rd.counts, "paragraphs numbered as no verse that could follow, placed by their words", 1);
                        self.placed.push(format!("{} is {cid}.{n} ({:.2}, after {}): {}", range(v), fits[n as usize - 1], range(cur), short(it.quote.as_deref().unwrap_or(""))));
                        Some((n, n))
                    } else {
                        if v.1 > nv {
                            self.problems.push(format!("{}: the KJV has no such verse: {}", range(v), short(&plain(&it.par.pieces))));
                        } else if words >= 2 && o < 0.5 && fits[anywhere as usize - 1] >= 0.75 && fits[anywhere as usize - 1] - o.max(0.0) >= 0.5 {
                            self.problems.push(format!("{}: quotes verse {anywhere} ({:.2} against {o:.2}): {}", range(v), fits[anywhere as usize - 1], short(it.quote.as_deref().unwrap_or(""))));
                        }
                        Some(v)
                    }
                }
                None if it.quote.is_some() && words >= 2 => {
                    let o = if cur.0 == 0 { 0.0 } else { own(cur) };
                    // (a chapter's first paragraphs, a psalm's title, go no further than its third verse)
                    // (marked as a new verse, its number unread: one clearly better will do)
                    let clear = if it.marked { bestfit - o.max(0.0) >= 0.4 } else { o < 0.5 };
                    if bestfit >= 0.8 && clear && bestfit * words as f64 >= 1.99 && best > cur.1 && best <= cur.1 + 3 {
                        if cur.0 > 0 {
                            count(&mut self.rd.counts, "unnumbered paragraphs quoting a later verse, placed by their words", 1);
                            self.placed.push(format!("{cid}: after verse {}, unnumbered, is {cid}.{best} ({bestfit:.2}): {}", cur.1, short(it.quote.as_deref().unwrap_or(""))));
                        } else {
                            count(&mut self.rd.counts, "a chapter's first paragraphs, unnumbered, placed by their words", 1);
                        }
                        Some((best, best))
                    } else {
                        if cur.0 > 0 && o < 0.5 {
                            count(&mut self.rd.counts, "unnumbered paragraphs whose words aren't their verse's (kept there)", 1);
                        }
                        None
                    }
                }
                None => None,
            };
            match at {
                Some(v) if v == cur => verses.last_mut().expect("a verse").pars.push(it.par),
                Some(v) => {
                    if cur.0 > 0 && v.0 <= cur.1 {
                        self.problems.push(format!("{}: after {}: {}", range(v), range(cur), short(&plain(&it.par.pieces))));
                    }
                    cur = v;
                    verses.push(Raw { passage: Some(range(v)), label: String::new(), pars: vec![it.par] });
                }
                None if cur.0 == 0 => head.pars.push(it.par),
                None => verses.last_mut().expect("a verse").pars.push(it.par),
            }
        }
        if !head.pars.is_empty() {
            self.raws.push(head);
        }
        // a verse numbered again after a verse between: one entry per passage
        let mut seen: HashMap<String, usize> = HashMap::new();
        for v in verses {
            let key = v.passage.clone().expect("a passage");
            match seen.get(&key) {
                Some(&i) => {
                    let r: &mut Raw = &mut self.raws[i];
                    r.pars.extend(v.pars);
                }
                None => {
                    seen.insert(key, self.raws.len());
                    self.raws.push(v);
                }
            }
        }
    }
}

/// A chapter's number from its heading: `CHAP. XII.`, `CHAPTER 1.`, `PSAL. II.`
fn chapter_number(s: &str) -> Option<usize> {
    let roman = |w: &str| !w.is_empty() && w.chars().all(|c| "IVXLC".contains(c));
    let mut w = s.split_whitespace();
    let first = w.next()?.trim_end_matches(['.', ',']).to_ascii_uppercase();
    // a numeral alone: `XXVI. Vers. 1.`
    if first.len() > 1 && roman(&first) {
        return chapter_head(&format!("CHAP. {first}."));
    }
    // `CAAP.` is a slip for CHAP., `CHAPT.` another short form
    if !matches!(first.as_str(), "CHAP" | "CHAPT" | "CHAPTER" | "CAAP" | "PSAL" | "PSALM") {
        return None;
    }
    let n = w.next()?.trim_end_matches(['.', ',']).to_string();
    if roman(&n) { chapter_head(&format!("CHAP. {n}.")) } else { n.parse().ok().filter(|n| *n > 0) }
}

/// The last chapter a heading names, if more than one (`CHAP. XXXVI. and
/// CHAP. XXXVII.`, `CHAP. XXXVI, XXXVII, &c.`).
fn chapter_last(s: &str) -> Option<usize> {
    let cut = chapter_cut(s)?;
    let ns: Vec<usize> = s[..cut]
        .split_whitespace()
        .filter_map(|w| {
            let w = w.trim_end_matches(['.', ',']);
            if !w.is_empty() && w.chars().all(|c| "IVXLC".contains(c)) { chapter_head(&format!("CHAP. {w}.")) } else { None }
        })
        .collect();
    if ns.len() < 2 { None } else { ns.into_iter().max() }
}

/// Where a chapter's heading's number ends (`CHAP. I. ` of `CHAP. I. Verse 1. …`).
fn chapter_cut(s: &str) -> Option<usize> {
    chapter_number(s)?;
    let t = s.trim_start();
    let mut end = s.len() - t.len();
    let bare_first = t.split_whitespace().next().is_some_and(|f| f.trim_end_matches('.').chars().all(|c| "IVXLC".contains(c)));
    for (i, w) in t.split_inclusive(char::is_whitespace).enumerate() {
        let i = if bare_first { i + 1 } else { i };
        let bare = w.trim().trim_end_matches(['.', ',']);
        // the word, its numeral, and more chapters it covers (`XXXVI, XXXVII, &c.`)
        let more = i >= 2 && (matches!(bare, "&c" | "and" | "CHAP") || (!bare.is_empty() && bare.chars().all(|c| "IVXLC".contains(c))));
        if i >= 2 && !more {
            break;
        }
        end += w.len();
    }
    Some(end)
}

/// The text of each verse of a Bible numbered as the KJV.
pub use crate::poole::bible_texts;

/// A misnumbered paragraph the words it quotes can't place: the chapter
/// (`Job.34`), the words quoted as printed (bracket included), the verses.
pub type Number = (String, String, (u32, u32));

/// Read the table of misnumbered verses: chapter, the words quoted, the
/// verse (`10` or `10-11`), and why (not read).
pub fn read_numbers(text: &str, name: &str) -> Result<Vec<Number>> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let v = f.get(2).and_then(|v| {
            let (a, b) = v.split_once('-').unwrap_or((v, v));
            Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?))
        });
        match (f.len(), v) {
            (4, Some(v)) if !f[1].is_empty() && !f[3].is_empty() => out.push((f[0].to_string(), f[1].to_string(), v)),
            _ => return bad(format!("{name}:{}: expected chapter, the words quoted, the verse, and why", i + 1)),
        }
    }
    Ok(out)
}

/// Read the volumes (the TCP's XML, in [`VOLUMES`]' order) into entries.
pub fn read(volumes: &[(&str, &str)], kjv: &HashMap<String, String>, mends: &[Mend], numbers: &[Number]) -> Result<Trapp> {
    if volumes.len() != VOLUMES.len() {
        return bad(format!("give all {} volumes, in order", VOLUMES.len()));
    }
    let numbers = numbers.iter().map(|(c, q, v)| ((c.clone(), q.clone()), (*v, false))).collect();
    let mut out = Out { rd: Reader::default(), kjv, raws: Vec::new(), problems: Vec::new(), missing: Vec::new(), placed: Vec::new(), pages: Vec::new(), labels: HashMap::new(), numbers };
    for (v, (text, name)) in VOLUMES.iter().zip(volumes) {
        let root = crate::xml::parse(text, name)?;
        let tei = root.els().find(|e| e.name == "TEI").ok_or_else(|| Error::Invalid(format!("{name}: no <TEI>")))?;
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
                let mut x = Vec::new();
                walk(header, n, &mut x);
                x.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
            };
            if !all("idno").split(' ').any(|i| i == v.tcp) {
                return bad(format!("{name}: this file isn't the TCP's {}", v.tcp));
            }
            let a = all("availability");
            if !(a.contains("This Phase I text is available for reuse, according to the terms of Creative Commons 0 1.0 Universal.")
                || a.contains("the Text Creation Partnership has waived all copyright and related or neighboring rights to this keyboarded and encoded edition of the work described above, according to the terms of the CC0 1.0 Public Domain Dedication"))
            {
                return bad(format!("{name}: the file doesn't say the CC0 waiver: refused"));
            }
        } else if !cfg!(test) {
            return bad(format!("{name}: no TEI header"));
        }
        let txt = tei.els().find(|e| e.name == "text").ok_or_else(|| Error::Invalid(format!("{name}: no <text>")))?;
        let mut books = v.books.iter();
        let mut work: Option<&str> = None;
        volume(&mut out, txt, v, &mut books, &mut work).map_err(|e| Error::Invalid(format!("{name}: {e}")))?;
        let left: Vec<&str> = books.copied().collect();
        if !left.is_empty() {
            out.problems.push(format!("{}: no book for {}", v.tcp, left.join(" ")));
        }
    }
    if !out.pages.is_empty() {
        count(&mut out.rd.counts, "page numbers after the last paragraph, left out", out.pages.len());
    }
    for ((c, q), (_, used)) in &out.numbers {
        if !used {
            out.problems.push(format!("the table of misnumbered verses: no paragraph in {c} quotes {q:?} with a number"));
        }
    }
    let Out { mut rd, mut raws, mut problems, missing, placed, .. } = out;
    mend(&mut raws, mends, &mut rd.counts, &mut problems);
    let dump = dump_of(&raws);
    let entries = raws.iter().map(|r| write_raw(r, &mut rd.counts)).collect();
    Ok(Trapp { entries, counts: rd.counts, problems, missing, placed, dump })
}

/// A `<text>` (or `<group>`) of a volume: its front matter, books and back
/// matter. A second `<text>` is another work bound in the volume.
fn volume<'v>(out: &mut Out<'_>, txt: &El, v: &'v Volume, books: &mut std::slice::Iter<'v, &'static str>, work: &mut Option<&'v str>) -> Result<()> {
    for part in txt.els() {
        check_attrs(part, &[])?;
        match part.name.as_str() {
            "group" => {
                for (i, t) in part.els().enumerate() {
                    if t.name != "text" {
                        return bad(format!("byte {}: <{}> in a group", t.at, t.name));
                    }
                    if i > 0 {
                        *work = Some(v.other.ok_or_else(|| Error::Invalid(format!("{}: another work in the volume, not named here", v.tcp)))?);
                    }
                    volume(out, t, v, books, work)?;
                }
                continue;
            }
            "front" | "body" | "back" => {}
            other => return bad(format!("byte {}: <{other}> in <text>", part.at)),
        }
        for d in part.els() {
            if d.name == "pb" {
                out.page(d)?;
                continue;
            }
            if d.name != "div" {
                return bad(format!("byte {}: <{}> in <{}>", d.at, d.name, part.name));
            }
            check_attrs(d, &["type", "n", "lang"])?;
            let typ = d.attr("type").unwrap_or("");
            let title = upper(&d.els().find(|h| h.name == "head").map(El::plain).unwrap_or_default());
            let label = work.unwrap_or(v.label);
            if let Some(what) = matter(typ) {
                out.front(d, format!("{label}, {what}"))?;
            } else if part.name == "front" && typ == "text" {
                // John's title page
                out.front(d, format!("{label}, title page"))?;
            } else if (typ == "commentary" || typ == "text") && work.is_none() && (title.contains("COMMENT") || d.els().any(|c| c.attr("type") == Some("chapter"))) && books.len() > 0 {
                let osis = books.next().expect("checked");
                out.book(d, osis)?;
            } else if matches!(typ, "treatise" | "text") {
                let name = work.or(v.other).ok_or_else(|| Error::Invalid(format!("byte {}: {}: another work, not named here", d.at, v.tcp)))?;
                out.other(d, name)?;
            } else {
                return bad(format!("byte {}: <div type={typ:?}> in <{}> isn't known yet", d.at, part.name));
            }
        }
    }
    Ok(())
}

/// The TEI's blocks read into paragraphs (shared with `tcp_book`): the
/// reader, and the page numbers waiting for the next paragraph.
pub(crate) struct Blocks<'a> {
    pub(crate) rd: &'a mut Reader,
    pub(crate) pages: &'a mut Vec<Piece>,
}

impl Blocks<'_> {
    fn par(&mut self, kind: Kind, mut pieces: Vec<Piece>) -> Par {
        if !self.pages.is_empty() {
            let mut p = std::mem::take(self.pages);
            p.append(&mut pieces);
            pieces = p;
        }
        Par { kind, pieces }
    }

    fn pieces(&mut self, c: &El) -> Result<Vec<Piece>> {
        self.rd.pieces(c, Look::default())
    }

    /// A page break between paragraphs.
    pub(crate) fn page(&mut self, c: &El) -> Result<()> {
        let mut x = Vec::new();
        self.rd.inline(&wrap(c), Look::default(), &mut x, false)?;
        self.pages.extend(x);
        Ok(())
    }

    /// Headings, paragraphs, verses and the like, in order.
    pub(crate) fn blocks(&mut self, d: &El, pars: &mut Vec<Par>) -> Result<()> {
        for k in &d.kids {
            if let Node::Text(t) = k
                && !t.trim().is_empty()
            {
                return bad(format!("byte {}: text in <{}> outside a paragraph: {:?}", d.at, d.name, short(t)));
            }
        }
        for c in d.els() {
            match c.name.as_str() {
                "head" => {
                    check_attrs(c, &["type"])?;
                    let p = self.pieces(c)?;
                    pars.push(self.par(Kind::Heading, p));
                }
                "p" | "trailer" | "closer" | "opener" | "salute" | "signed" | "dateline" | "byline" | "argument" => {
                    check_attrs(c, &["n"])?;
                    if c.els().any(|x| matches!(x.name.as_str(), "p" | "lg")) {
                        self.blocks(c, pars)?;
                    } else {
                        let p = self.pieces(c)?;
                        pars.push(self.par(Kind::Plain, p));
                    }
                }
                // a book's table between paragraphs
                "table" if self.rd.book => {
                    let p = self.pieces(&wrap(c))?;
                    pars.push(self.par(Kind::Plain, p));
                }
                // a book's dialogue in verse (Flavel's): who speaks, and the lines
                "sp" if self.rd.book => {
                    check_attrs(c, &[])?;
                    self.blocks(c, pars)?;
                }
                "l" | "bibl" | "label" | "speaker" => {
                    check_attrs(c, if self.rd.book { &["type", "n"] } else { &["type"] })?;
                    let p = self.pieces(c)?;
                    pars.push(self.par(Kind::Line, p));
                }
                // a quotation of running text, not of paragraphs or lines
                "q" | "epigraph" if c.kids.iter().any(|k| match k {
                    Node::Text(t) => !t.trim().is_empty(),
                    Node::El(x) => matches!(x.name.as_str(), "hi" | "g" | "gap" | "note" | "expan" | "seg" | "abbr" | "bibl"),
                }) =>
                {
                    check_attrs(c, &[])?;
                    count(&mut self.rd.counts, "quotations set apart, as paragraphs", 1);
                    let p = self.pieces(c)?;
                    pars.push(self.par(Kind::Plain, p));
                }
                "lg" | "q" | "epigraph" | "div" | "floatingText" | "body" | "front" | "back" => {
                    check_attrs(c, &["type", "n", "lang"])?;
                    self.blocks(c, pars)?;
                }
                "list" => {
                    check_attrs(c, &[])?;
                    for it in c.els() {
                        match (it.name.as_str(), self.rd.book) {
                            ("pb", _) => {}
                            ("head" | "milestone" | "trailer" | "item", true) => check_attrs(it, &["type", "n", "unit"])?,
                            ("gap", true) => {}
                            _ => check_attrs(it, &[])?,
                        }
                        match it.name.as_str() {
                            "item" | "label" => {
                                // paragraphs in an item are breaks in its text
                                let p = self.pieces(it)?;
                                pars.push(self.par(Kind::Line, p));
                            }
                            "head" => {
                                let p = self.pieces(it)?;
                                pars.push(self.par(Kind::Heading, p));
                            }
                            "pb" => self.page(it)?,
                            "gap" if self.rd.book => {
                                let p = self.pieces(&wrap(it))?;
                                if !p.is_empty() {
                                    pars.push(self.par(Kind::Line, p));
                                }
                            }
                            "trailer" if self.rd.book => {
                                let p = self.pieces(it)?;
                                pars.push(self.par(Kind::Plain, p));
                            }
                            // the printed number of the sermon the items after it are in
                            "milestone" if self.rd.book && it.attr("type") == Some("tcpmilestone") && it.attr("unit").is_some_and(|u| u != "unspecified") => {
                                let p = vec![Piece::Text(format!("{} {}", it.attr("unit").unwrap_or(""), it.attr("n").unwrap_or("")).trim().to_string(), Look::default())];
                                count(&mut self.rd.counts, "the transcribers' milestones in a list, as headings", 1);
                                pars.push(self.par(Kind::Heading, p));
                            }
                            other => return bad(format!("byte {}: <{other}> in a list", it.at)),
                        }
                    }
                }
                "figure" => {
                    check_attrs(c, &[])?;
                    count(&mut self.rd.counts, "pictures, not in the transcription (their descriptions kept)", 1);
                    for x in c.els() {
                        if self.rd.book && x.name != "figDesc" {
                            // a book's engraved title page or portrait: the words on it
                            self.blocks(&wrap(x), pars)?;
                            continue;
                        }
                        check_attrs(x, &[])?;
                        let p = self.pieces(x)?;
                        if x.name == "figDesc" {
                            // the transcribers' description of the picture
                            let mut p2 = vec![Piece::Text("[A picture: ".into(), Look::default())];
                            p2.extend(p);
                            p2.push(Piece::Text("]".into(), Look::default()));
                            pars.push(self.par(Kind::Plain, p2));
                        } else {
                            pars.push(self.par(Kind::Plain, p));
                        }
                    }
                }
                "pb" | "milestone" => {
                    if c.name == "milestone" {
                        check_attrs(c, &["n", "type", "unit"])?;
                        count(&mut self.rd.counts, "the transcribers' milestones, left out", 1);
                    } else {
                        self.page(c)?;
                    }
                }
                "note" | "gap" => {
                    let p = self.pieces(&wrap(c))?;
                    if !p.is_empty() {
                        pars.push(self.par(Kind::Plain, p));
                    }
                }
                other => return bad(format!("byte {}: <{other}> isn't known yet", c.at)),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verse_numbers_read() {
        assert_eq!(verse_prefix("Vers. 2. Vanity] x"), Some((Some((2, 2)), 9)));
        assert_eq!(verse_prefix("Verse 14, 15. And] x"), Some((Some((14, 15)), 14)));
        assert_eq!(verse_prefix(" Ver 6. As he] x"), Some((Some((6, 6)), 8)));
        assert_eq!(verse_prefix("VERSE 1. The Book]"), Some((Some((1, 1)), 9)));
        assert_eq!(verse_prefix("Ver. 19.20, 21, 22, 23. And the chains"), Some((Some((19, 23)), 24)));
        assert_eq!(verse_prefix("V. 11. Where"), Some((Some((11, 11)), 7)));
        assert_eq!(verse_prefix("Verse 1•. He"), Some((None, 12)));
        assert_eq!(verse_prefix("Vers. 8.For lo"), Some((Some((8, 8)), 8)));
        assert_eq!(verse_prefix("Vers. 1.3. Said to"), Some((None, 11)));
        assert_eq!(verse_prefix("Ver. Six daies"), Some((None, 5)));
        assert_eq!(bare_number("4. I will lay] x"), Some((4, 3)));
        assert_eq!(bare_number("4. I will lay x"), None);
        assert_eq!(verse_prefix("Verses are"), None);
        assert_eq!(verse_prefix("Very well"), None);
        assert_eq!(verse_prefix("Vanity of"), None);
        assert_eq!(words("the tender grasse"), words("tender grass"));
        assert_eq!(words("thy cloathing"), words("thy clothing"));
        assert_eq!(chapter_cut("CHAP. I. Verse 1. In"), Some(9));
        assert_eq!(chapter_cut("CHAPTER 1."), Some(10));
        assert_eq!(chapter_cut("CHAP. XXXVI, XXXVII, &c. Ver. 2. And"), Some(25));
        assert_eq!(verse_prefix("Vers. i. They"), Some((Some((1, 1)), 9)));
        assert_eq!(chapter_number("PSAL. II."), Some(2));
        assert_eq!(chapter_last("CHAP. XXXVI. and CHAP. XXXVII."), Some(37));
        assert_eq!(chapter_cut("CHAP. XXXVI. and CHAP. XXXVII."), Some(30));
        assert_eq!(chapter_last("CHAP. XXV. Vers. 1. Fear"), None);
    }

    fn kjv() -> HashMap<String, String> {
        [
            ("John.1.1", "In the beginning was the Word, and the Word was with God, and the Word was God."),
            ("John.1.2", "The same was in the beginning with God."),
            ("John.1.3", "All things were made by him; and without him was not any thing made that was made."),
            ("John.1.4", "In him was life; and the life was the light of men."),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
    }

    /// The volumes, John's with `body`, the others empty.
    fn vols(body: &str) -> Vec<String> {
        let mut v: Vec<String> = VOLUMES.iter().map(|_| "<TEI><text><body></body></text></TEI>".to_string()).collect();
        v[5] = format!("<TEI><text><body>{body}</body></text></TEI>");
        v
    }

    #[test]
    fn quoted_words_bold_and_verses_placed() {
        let body = r#"<div type="commentary"><head>A COMMENTARY VPON THE GOSPEL according to St. JOHN.</head>
<div n="1" type="chapter"><head>CHAP. I. Verſe 1. In the beginning]</head><p>Before all time.<note place="margin">Aug.</note></p>
<p>Verſe 2. The ſame was in the beginning] As before, Rom. 8.20.</p><p>Arius denied it.</p>
<p>Verſe 4. All things were made by him] Mis-numbered.</p>
<p>The life was the light] Unnumbered, and verse 4's.</p></div></div>"#;
        let v = vols(body);
        let named: Vec<(&str, &str)> = v.iter().map(|s| (s.as_str(), "t.xml")).collect();
        let t = read(&named, &kjv(), &[], &[]).unwrap();
        let ps: Vec<_> = t.entries.iter().map(|e| e.passage.clone().unwrap_or_default()).collect();
        assert_eq!(ps, ["John", "John.1.1", "John.1.2", "John.1.3", "John.1.4"], "{:?}", t.problems);
        assert_eq!(t.placed.len(), 2, "{:?}", t.placed);
        let e = &t.entries[2];
        let bold: String = e.runs.iter().filter(|r| r.styles.contains(&"b")).map(|r| format!("{}{}", r.text, if r.space { " " } else { "" })).collect();
        assert_eq!(bold.trim(), "The same was in the beginning]");
        assert!(e.runs.iter().any(|r| !r.refs.is_empty()), "Rom. 8.20 linked");
        assert!(t.entries[1].runs.iter().any(|r| !r.footnotes.is_empty()));
        // the other volumes have no books: they are problems
        assert!(t.problems.iter().all(|p| p.contains("no book for")), "{:?}", t.problems);
    }

    #[test]
    fn verses_going_back_fail() {
        let body = r#"<div type="commentary"><head>A COMMENTARY VPON St. JOHN.</head>
<div n="1" type="chapter"><head>CHAP. I.</head><p>Verſe 3. All things] x</p><p>Verſe 2. The ſame] y</p></div></div>"#;
        let v = vols(body);
        let named: Vec<(&str, &str)> = v.iter().map(|s| (s.as_str(), "t.xml")).collect();
        let t = read(&named, &kjv(), &[], &[]).unwrap();
        assert!(t.problems.iter().any(|p| p.contains("John.1.2: after John.1.3")), "{:?}", t.problems);
    }
}
