//! Bible references written in running prose, for importers of books that
//! cite Scripture as plain text: `John 3:16`, `Rom. viii. 28`, `1 Cor.
//! 13:4–7; 14:1`, `Matt. 5:3, 5, 7`, `Psalm 23`, `St. John vi. 37`.
//!
//! Finding never guesses: a reference is returned only if its book is named
//! unambiguously and its chapter and verses exist in the KJV's numbering.
//! Everything else stays plain text. Book names must be capitalised, and a
//! chapter on its own (`Romans 8`) counts only after a full book name or an
//! abbreviation with a full stop, so `Act 3` of a play is not Acts 3.

use crate::v11n::KJV;
use crate::{BOOKS, Book, PROTESTANT_BOOKS};

/// A reference found in text: its byte range and its OSIS form in KJV
/// numbering (`Rom.8.28`, `Rom.8.28-Rom.8.30`, `Ps.23`, `Rom.9-Rom.11`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub osis: String,
}

/// How a book writes its references, where that is not the usual way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    /// A comma between chapter and verse, as German printings and their
    /// translations have it: `Rom. 3, 20`, `Mark 16, 15. 16` (verses of one
    /// chapter after full stops), `2 Cor. 3, 5—8; 4, 6` (another chapter
    /// after a semicolon). A comma after a verse then ends the reference.
    pub comma_verse: bool,
}

/// Every reference in `text`, in order. A list (`Matt. 5:3, 5, 7`) gives one
/// [`Found`] per item, each covering its own numbers.
pub fn find(text: &str) -> Vec<Found> {
    find_with(text, Style::default())
}

/// [`find`] for a book that writes its references in another [`Style`].
pub fn find_with(text: &str, style: Style) -> Vec<Found> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let starts_word = text[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        // `Hist. Eccl. iii. 15`: Eusebius's Church History, not Ecclesiastes
        let history = text[i..].starts_with("Eccl") && text[..i].trim_end().ends_with("Hist.");
        if starts_word && !history && let Some((found, end)) = reference_at(text, i, style) {
            out.extend(found);
            i = end;
            continue;
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// White space inside references: spaces, no-break and thin spaces, and the
/// word joiner some publishers put between a number and a name.
fn is_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{a0}' | '\u{2009}' | '\u{202f}' | '\u{2060}' | '\u{200b}')
}

struct Cur<'a> {
    s: &'a str,
    i: usize,
}

impl<'a> Cur<'a> {
    fn peek(&self) -> Option<char> {
        self.s[self.i..].chars().next()
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.i += c.len_utf8();
            true
        } else {
            false
        }
    }
    fn spaces(&mut self) -> usize {
        let start = self.i;
        while let Some(c) = self.peek().filter(|c| is_space(*c)) {
            self.i += c.len_utf8();
        }
        self.i - start
    }
    fn take_while(&mut self, f: impl Fn(char) -> bool) -> &'a str {
        let start = self.i;
        while let Some(c) = self.peek().filter(|c| f(*c)) {
            self.i += c.len_utf8();
        }
        &self.s[start..self.i]
    }
    /// A number of 1–3 digits that isn't part of a longer word or number.
    fn number(&mut self) -> Option<u32> {
        let save = self.i;
        let d = self.take_while(|c| c.is_ascii_digit());
        if d.is_empty() || d.len() > 3 || self.peek().is_some_and(|c| c.is_alphanumeric() && !matches!(c, 'a' | 'b')) {
            self.i = save;
            return None;
        }
        // a verse part (`28a`) counts as the verse
        if matches!(self.peek(), Some('a' | 'b')) && !self.s[self.i + 1..].chars().next().is_some_and(char::is_alphanumeric) {
            self.i += 1;
        }
        d.parse().ok().filter(|n| *n > 0)
    }
    /// A Roman numeral chapter (`viii`, `XXIII`), all one case.
    fn roman(&mut self) -> Option<u32> {
        let save = self.i;
        let w = self.take_while(|c| c.is_ascii_alphabetic());
        let n = roman_value(w).filter(|_| !w.is_empty());
        if n.is_none() {
            self.i = save;
        }
        n
    }
    fn dash(&mut self) -> bool {
        let save = self.i;
        self.spaces();
        if self.eat('-') || self.eat('–') || self.eat('—') || self.eat('‐') || self.eat('‑') {
            self.spaces();
            true
        } else {
            self.i = save;
            false
        }
    }
}

fn roman_value(w: &str) -> Option<u32> {
    let lower = w.chars().all(|c| "ivxlc".contains(c));
    let upper = w.chars().all(|c| "IVXLC".contains(c));
    if !(lower || upper) || w.len() > 8 {
        return None;
    }
    let v = |c: char| match c.to_ascii_lowercase() {
        'i' => 1,
        'v' => 5,
        'x' => 10,
        'l' => 50,
        _ => 100,
    };
    let cs: Vec<u32> = w.chars().map(v).collect();
    let mut n = 0;
    for (k, &x) in cs.iter().enumerate() {
        if cs.get(k + 1).is_some_and(|&y| y > x) { n -= x as i32 } else { n += x as i32 }
    }
    // only the canonical spelling (`iv`, not `iiii`)
    let n = u32::try_from(n).ok().filter(|n| *n > 0)?;
    (to_roman(n) == w.to_ascii_lowercase()).then_some(n)
}

fn to_roman(mut n: u32) -> String {
    let mut s = String::new();
    for (v, r) in [(100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

/// A book named in prose: (book, whether the name is a full name). The
/// old printers' I for J (`Iohn`, `Ier.`, `Iude`) is read where the word
/// names no book with its I, and has three letters or more: `Ib.` is
/// *ibidem*, not Job.
fn resolve(num: Option<u32>, word: &str, dotted: bool) -> Option<(&'static Book, bool)> {
    resolve_as(num, word, dotted).or_else(|| {
        let j = word.strip_prefix('I').filter(|r| r.chars().count() >= 2 && r.chars().next().is_some_and(char::is_lowercase))?;
        resolve_as(num, &format!("J{j}"), dotted)
    })
}

fn resolve_as(num: Option<u32>, word: &str, dotted: bool) -> Option<(&'static Book, bool)> {
    // two capitals that are a roman numeral (`LV. 2`, 1 Enoch's chapter 55)
    if num.is_none() && word.chars().count() == 2 && word.chars().all(|c| "IVXLCDM".contains(c)) {
        return None;
    }
    let w = word.to_lowercase();
    let key = match num {
        Some(n) => format!("{n}{w}"),
        None => w.clone(),
    };
    let books = &BOOKS[..PROTESTANT_BOOKS];
    let by_osis = |o: &str| books.iter().find(|b| b.osis == o);
    let special = match key.as_str() {
        "psalm" | "psalms" => Some(("Ps", true)),
        "phil" => Some(("Phil", false)),
        "cant" => Some(("Song", false)),
        "canticles" => Some(("Song", true)),
        "revelations" => Some(("Rev", true)),
        "apoc" => Some(("Rev", false)),
        _ => None,
    };
    if let Some((o, full)) = special {
        return by_osis(o).map(|b| (b, full));
    }
    let compact = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    for b in books {
        if compact(b.name) == key {
            return Some((b, true));
        }
    }
    // two-letter abbreviations are common words: only with a full stop
    if w.chars().count() < 3 && !dotted {
        return None;
    }
    for b in books {
        if b.osis.to_lowercase() == key || b.aliases.contains(&key.as_str()) {
            return Some((b, false));
        }
    }
    if w.chars().count() < 3 {
        return None;
    }
    let mut hits = books.iter().filter(|b| compact(b.name).starts_with(&key) || b.aliases.iter().any(|a| a.starts_with(&key)));
    match (hits.next(), hits.next()) {
        (Some(b), None) => Some((b, false)),
        _ => None,
    }
}

/// The book named at the cursor, after an optional `St.` and number.
fn book_at(c: &mut Cur<'_>) -> Option<(&'static Book, bool, bool)> {
    let save = c.i;
    // `St. John`, `S. Matthew`
    let saint = {
        let w = c.take_while(|ch| ch.is_alphabetic());
        if (w == "St" || w == "S") && c.eat('.') && c.spaces() > 0 {
            true
        } else {
            c.i = save;
            false
        }
    };
    let at = c.i;
    let num = {
        let d = c.take_while(|ch| ch.is_ascii_digit());
        match d {
            "1" | "2" | "3" => {
                let n = d.parse::<u32>().ok();
                let suffix = c.take_while(|ch| ch.is_ascii_lowercase());
                if !matches!(suffix, "" | "st" | "nd" | "rd") {
                    c.i = at;
                    None
                } else {
                    c.eat('.');
                    c.spaces();
                    n
                }
            }
            "" => {
                let w = c.take_while(|ch| ch.is_alphabetic());
                let n = match w {
                    "I" | "First" => Some(1),
                    "II" | "Second" => Some(2),
                    "III" | "Third" => Some(3),
                    _ => None,
                };
                if n.is_some() && c.spaces() > 0 {
                    n
                } else {
                    c.i = at;
                    None
                }
            }
            _ => {
                c.i = at;
                None
            }
        }
    };
    let mut word = c.take_while(|ch| ch.is_alphabetic());
    // `1 St. John`, `1 S. Pet.`: the saint after the epistle's number
    let mut saint_epistle = false;
    if num.is_some() && !saint && matches!(word, "St" | "S") {
        let after = c.i;
        if c.eat('.') && c.spaces() > 0 {
            word = c.take_while(|ch| ch.is_alphabetic());
            saint_epistle = true;
        } else {
            c.i = after;
        }
    }
    if !word.chars().next().is_some_and(char::is_uppercase) {
        c.i = save;
        return None;
    }
    // `Song of Solomon`, `Song of Songs`
    if word == "Song" {
        let after = c.i;
        c.spaces();
        if c.take_while(|ch| ch.is_alphabetic()) == "of" && c.spaces() > 0 && matches!(c.take_while(|ch| ch.is_alphabetic()), "Solomon" | "Songs") {
            return by_name("Song").map(|b| (b, true, false));
        }
        c.i = after;
    }
    let dotted = c.eat('.');
    let (b, full) = resolve(num, word, dotted)?;
    // `St.` goes only with the gospels, and after a number with the
    // epistles of St. John and St. Peter
    if (saint && !matches!(b.osis, "Matt" | "Mark" | "Luke" | "John")) || (saint_epistle && !matches!(b.osis, "1John" | "2John" | "3John" | "1Pet" | "2Pet")) {
        c.i = save;
        return None;
    }
    Some((b, full, dotted))
}

fn by_name(osis: &str) -> Option<&'static Book> {
    BOOKS.iter().find(|b| b.osis == osis)
}

/// A reference starting at byte `i`, with its items and where it ends.
fn reference_at(s: &str, i: usize, style: Style) -> Option<(Vec<Found>, usize)> {
    let comma = style.comma_verse;
    let mut c = Cur { s, i };
    let (book, full, dotted) = book_at(&mut c)?;
    let gap = c.spaces();
    if gap == 0 && !dotted {
        return None;
    }
    let one_chapter = KJV.chapters(book).is_some_and(|ch| ch.len() == 1);
    let mut out = Vec::new();
    let first_start = i;
    // the first item: chapter, then verse(s)
    let (chapter, roman) = match c.number() {
        Some(n) => (n, false),
        None => (c.roman()?, true),
    };
    // `Rom. 1. 19, 20. Isa. 8. 20`: the old printers' form, a full stop
    // and a space between chapter and verse, and between verses
    let mut old_form = false;
    let item = |c: &mut Cur<'_>, chapter: u32, roman: bool, first: bool, old_form: &mut bool| -> Option<(u32, String)> {
        let save = c.i;
        // `3:16`, `3.16`; after a Roman chapter `viii. 28`, `viii, 28`;
        // the old form `1. 19`
        let verse = {
            let dot = c.peek() == Some('.');
            let comma_sep = comma && !roman && c.peek() == Some(',');
            let sep = c.eat(':') || c.eat('.') || ((roman || comma_sep) && c.eat(','));
            let spaced = c.spaces() > 0;
            match sep {
                true if !spaced || roman || comma_sep => c.number(),
                true if dot && !roman => {
                    let at = c.i;
                    let v = c.number();
                    // `1 Cor. 11. 1 Pet. 2. 9`: a 1–3 before a book's name
                    // is its number, not a verse
                    let book_follows = {
                        let after = c.i;
                        let spaced = c.peek().is_some_and(is_space);
                        c.i = at;
                        let named = spaced && book_at(c).is_some();
                        c.i = after;
                        named
                    };
                    if v.is_some_and(|v| v <= 3) && book_follows {
                        c.i = at;
                        None
                    } else {
                        if v.is_some() {
                            *old_form = true;
                        }
                        v
                    }
                }
                _ => None,
            }
        };
        let Some(v) = verse else {
            c.i = save;
            if one_chapter && !roman {
                // `Jude 3`: the only chapter's verse
                let v2 = if c.dash() { c.number() } else { None };
                return osis_verses(book, 1, chapter, v2.map(|v| (1, v))).map(|o| (1, o));
            }
            if !first || !(full || dotted) {
                return None;
            }
            // a whole chapter, or chapters `9–11`
            let after = c.i;
            let to = if !roman && c.dash() { c.number() } else { None };
            if to.is_none() {
                c.i = after;
            }
            // `Mark 12 men`: a number before more words is usually not a
            // chapter (`Psalm 23 says` is)
            let end = c.i;
            c.spaces();
            let word_follows = c.peek().is_some_and(char::is_alphabetic);
            c.i = end;
            if word_follows && book.osis != "Ps" {
                return None;
            }
            return osis_chapters(book, chapter, to).map(|o| (chapter, o));
        };
        let after = c.i;
        let end = if c.dash() {
            match c.number() {
                // in the comma style a colon after the range brings the
                // words quoted: `Luke 12, 42—44: Who then`
                Some(n) if comma && c.peek() == Some(':') && !c.s[c.i + 1..].starts_with(|d: char| d.is_ascii_digit()) => Some((chapter, n)),
                Some(n) if c.eat(':') => c.number().map(|v2| (n, v2)),
                Some(n) => Some((chapter, n)),
                None => None,
            }
        } else {
            None
        };
        if end.is_none() {
            c.i = after;
        }
        osis_verses(book, chapter, v, end).map(|o| (chapter, o))
    };
    let (mut chapter, osis) = item(&mut c, chapter, roman, true, &mut old_form)?;
    out.push(Found { start: first_start, end: c.i, osis });
    // more items: `, 5`, `, 7–9`, `; 14:1`, `, 9:1`
    loop {
        let save = c.i;
        // in the comma style a comma after a verse is the sentence's, and
        // verses of the chapter follow full stops
        let semi = if !comma && c.eat(',') {
            false
        } else if c.eat(';') {
            true
        } else if (old_form || comma) && c.eat('.') {
            false
        } else {
            break;
        };
        c.spaces();
        // the old form: `&c.` ends a list without ending the reference,
        // and `and`, `&` or `ch.` bring another chapter of the same book
        let mut new_chapter = semi;
        if old_form {
            let at = c.i;
            if c.eat('&') && c.eat('c') && c.eat('.') {
                c.spaces();
            } else {
                c.i = at;
            }
            let at = c.i;
            let w = c.take_while(|ch| ch.is_alphabetic() || ch == '&');
            match w {
                "and" | "&" if c.spaces() > 0 => {
                    new_chapter = true;
                    // `& ch. 5. 12`
                    let at = c.i;
                    if !(matches!(c.take_while(|ch| ch.is_alphabetic()), "ch" | "chap" | "Ch" | "Chap") && c.eat('.') && c.spaces() > 0) {
                        c.i = at;
                    }
                }
                "ch" | "chap" | "Ch" | "Chap" if c.eat('.') && c.spaces() > 0 => new_chapter = true,
                _ => c.i = at,
            }
        }
        let start = c.i;
        // `Matt. xi. 23; xvi. 18`: after a Roman chapter, the next one
        // with its verse
        if semi
            && roman
            && let Some(r) = c.roman()
        {
            match item(&mut c, r, true, false, &mut old_form) {
                Some((ch, osis)) => {
                    chapter = ch;
                    out.push(Found { start, end: c.i, osis });
                    continue;
                }
                None => {
                    c.i = save;
                    break;
                }
            }
        }
        let Some(n) = c.number() else {
            c.i = save;
            break;
        };
        // `, 1 John 4:8` starts another reference (only 1–3 can)
        let look = c.i;
        c.spaces();
        // (in the comma style only a book's name: `1 John 2, 1. 2 the apostle says`)
        let another = if comma {
            let at = c.i;
            let named = n <= 3 && c.peek().is_some_and(char::is_alphabetic) && book_at(&mut Cur { s: c.s, i: save_num(c.s, save) }).is_some();
            c.i = at;
            named
        } else {
            n <= 3 && c.peek().is_some_and(char::is_alphabetic)
        };
        if another {
            c.i = save;
            break;
        }
        c.i = look;
        let dotted_pair = {
            let at = c.i;
            let ok = c.eat('.') && c.spaces() > 0 && c.number().is_some();
            c.i = at;
            ok
        };
        // in the comma style a colon after a verse brings the words quoted (`Rom. 16, 25. 26: To him`)
        let colon_verse = comma && !semi && c.peek() == Some(':') && !c.s[c.i + 1..].starts_with(|d: char| d.is_ascii_digit());
        let next = if (c.peek() == Some(':') && !colon_verse) || (old_form && new_chapter && dotted_pair) || (comma && semi && c.peek() == Some(',')) {
            item(&mut c, n, false, false, &mut old_form)
        } else if old_form && new_chapter && !one_chapter {
            // `ch. 2` alone: a whole chapter
            osis_chapters(book, n, None).map(|o| (n, o))
        } else if semi && !one_chapter {
            // `; 14` alone is too uncertain
            None
        } else {
            let ch = if one_chapter { 1 } else { chapter };
            let end = if c.dash() { c.number() } else { None };
            osis_verses(book, ch, n, end.map(|v| (ch, v))).map(|o| (ch, o))
        };
        match next {
            Some((ch, osis)) => {
                chapter = ch;
                out.push(Found { start, end: c.i, osis });
            }
            None => {
                c.i = save;
                break;
            }
        }
    }
    let end = c.i;
    Some((out, end))
}

/// Where the number after a list's separator begins (`save` is just before
/// the separator), for reading it as a book's number.
fn save_num(s: &str, save: usize) -> usize {
    let mut i = save;
    while let Some(ch) = s[i..].chars().next().filter(|c| !c.is_ascii_digit()) {
        i += ch.len_utf8();
    }
    i
}

fn osis_verses(book: &Book, chapter: u32, verse: u32, end: Option<(u32, u32)>) -> Option<String> {
    let ok = |c: u32, v: u32| KJV.verses(book, c).is_some_and(|n| v >= 1 && v <= n);
    if !ok(chapter, verse) {
        return None;
    }
    let one = format!("{}.{chapter}.{verse}", book.osis);
    match end {
        None => Some(one),
        Some((c2, v2)) if (c2, v2) > (chapter, verse) && ok(c2, v2) => Some(format!("{one}-{}.{c2}.{v2}", book.osis)),
        Some(_) => None,
    }
}

fn osis_chapters(book: &Book, chapter: u32, to: Option<u32>) -> Option<String> {
    let ok = |c: u32| KJV.verses(book, c).is_some();
    if !ok(chapter) {
        return None;
    }
    match to {
        None => Some(format!("{}.{chapter}", book.osis)),
        Some(t) if t > chapter && ok(t) => Some(format!("{0}.{chapter}-{0}.{t}", book.osis)),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs(s: &str) -> Vec<String> {
        find(s).into_iter().map(|f| f.osis).collect()
    }

    fn spans(s: &str) -> Vec<&str> {
        find(s).into_iter().map(|f| &s[f.start..f.end]).collect()
    }

    #[test]
    fn roman_capitals_and_church_history() {
        assert!(find("LIV. 7-LV. 2").is_empty());
        assert!(find("Euseb. Hist. Eccl. iii. 15").is_empty());
        assert_eq!(find("Eccl. iii. 15").len(), 1);
        assert_eq!(find("Lv. 2. 3").len(), 1);
    }

    #[test]
    fn modern_forms() {
        assert_eq!(refs("For God so loved (John 3:16) the world."), ["John.3.16"]);
        assert_eq!(refs("Isaiah 64:6; Luke 14:33; Psalms 38:4; Habakkuk 2:2; Acts 16:31."), ["Isa.64.6", "Luke.14.33", "Ps.38.4", "Hab.2.2", "Acts.16.31"]);
        assert_eq!(refs("see 1 Cor. 13:4–7; 14:1 and 2\u{a0}Peter 1:19"), ["1Cor.13.4-1Cor.13.7", "1Cor.14.1", "2Pet.1.19"]);
        assert_eq!(refs("Matt. 5:3, 5, 7–9."), ["Matt.5.3", "Matt.5.5", "Matt.5.7-Matt.5.9"]);
        assert_eq!(refs("Rom 8:28, 9:1"), ["Rom.8.28", "Rom.9.1"]);
        assert_eq!(refs("Gen. 1:31–2:3"), ["Gen.1.31-Gen.2.3"]);
        assert_eq!(refs("John 3.16"), ["John.3.16"]);
        assert_eq!(refs("Song of Solomon 2:4, Song 2:5"), ["Song.2.4", "Song.2.5"]);
        assert_eq!(refs("1John 4:8 and II Tim. 3:16 and First Corinthians 13:13"), ["1John.4.8", "2Tim.3.16", "1Cor.13.13"]);
        assert_eq!(refs("Rom. 8:28a"), ["Rom.8.28"]);
    }

    #[test]
    fn old_forms() {
        assert_eq!(refs("Rom. viii. 28; Matt. v. 3"), ["Rom.8.28", "Matt.5.3"]);
        assert_eq!(refs("St. John vi. 37, 40"), ["John.6.37", "John.6.40"]);
        assert_eq!(refs("Ps. cxix. 105"), ["Ps.119.105"]);
        assert_eq!(refs("Isa. liii."), ["Isa.53"]);
        // the old spellings (the KJV's Esaias; Esa., Ezech. in older books)
        assert_eq!(refs("Esa. vii. 14; Ezech. xxii. 13; Esaias liii. 4; Esay 44. 6"), ["Isa.7.14", "Ezek.22.13", "Isa.53.4", "Isa.44.6"]);
        assert_eq!(refs("Heb. XI. 6"), ["Heb.11.6"]);
        // the old printers' I for J, and their `Rom. 1. 19, 20` form
        assert_eq!(refs("Iohn 3. 16. Ier. 9. 23, 24. Iude 3."), ["John.3.16", "Jer.9.23", "Jer.9.24", "Jude.1.3"]);
        assert_eq!(refs("Iob 3. 8. Ib. 9."), ["Job.3.8"]);
        // the saint after an epistle's number
        assert_eq!(refs("1 St. John iii. 2; 1 S. Pet. v. 9; 1 St. Cor. 2"), ["1John.3.2", "1Pet.5.9"]);
        assert_eq!(refs("Rom. 1. 19, 20, 21. &c. ch. 2. 14, 15. Psal. 19. 1."), ["Rom.1.19", "Rom.1.20", "Rom.1.21", "Rom.2.14", "Rom.2.15", "Ps.19.1"]);
        assert_eq!(refs("Rom. 14. 4. 10. 12. 23. Ps. 19. 7. and 119. 130."), ["Rom.14.4", "Rom.14.10", "Rom.14.12", "Rom.14.23", "Ps.19.7", "Ps.119.130"]);
        assert_eq!(refs("Col. 2. 14, 16, 17 Eph. 2. 14."), ["Col.2.14", "Col.2.16", "Col.2.17", "Eph.2.14"]);
        assert_eq!(refs("1 Cor. 11. 1 Pet. 2. 9."), ["1Cor.11", "1Pet.2.9"]);
        assert_eq!(refs("1 Joh. 1. 3. Joh. 1. 16."), ["1John.1.3", "John.1.16"]);
        // a chapter's full stop and a space before a number is the old form
        // only when the verse is there: `Psalm 151. 3` stays plain
        assert_eq!(refs("Psalm 151. 3 more"), Vec::<String>::new());
        // chapters after semicolons, in Roman numerals
        assert_eq!(refs("Matt. xi. 23; xvi. 18; Luke x. 15"), ["Matt.11.23", "Matt.16.18", "Luke.10.15"]);
        assert_eq!(refs("Rev. i. 18; vi. 8; xx. 13, 14"), ["Rev.1.18", "Rev.6.8", "Rev.20.13", "Rev.20.14"]);
        assert_eq!(refs("1 Pet. iii. 18, 19; iv.6; comp. Eph. iv. 8"), ["1Pet.3.18", "1Pet.3.19", "1Pet.4.6", "Eph.4.8"]);
        assert_eq!(spans("Matt. xi. 23; xvi. 18"), ["Matt. xi. 23", "xvi. 18"]);
        // a Roman numeral that isn't a chapter with its verse ends the list
        assert_eq!(refs("Rom. viii. 28; i. e. the elect"), ["Rom.8.28"]);
        assert_eq!(refs("Rom. viii. 28; vi and more"), ["Rom.8.28"]);
    }

    #[test]
    fn comma_style() {
        let style = Style { comma_verse: true };
        let refs = |s: &str| find_with(s, style).into_iter().map(|f| f.osis).collect::<Vec<_>>();
        let spans = |s: &str| find_with(s, style).into_iter().map(|f| s[f.start..f.end].to_string()).collect::<Vec<_>>();
        assert_eq!(refs("Rom. 3, 20 says."), ["Rom.3.20"]);
        assert_eq!(refs("Mark 16, 15. 16 we read: Go ye"), ["Mark.16.15", "Mark.16.16"]);
        assert_eq!(spans("Mark 16, 15. 16 we read"), ["Mark 16, 15", "16"]);
        assert_eq!(refs("2 Cor. 3,5.6 Paul writes"), ["2Cor.3.5", "2Cor.3.6"]);
        assert_eq!(refs("Ezek. 13, 18—22. Luke 12, 42-44: Who"), ["Ezek.13.18-Ezek.13.22", "Luke.12.42-Luke.12.44"]);
        assert_eq!(refs("1 Cor. 15, 3 Paul writes; Ps. 68, 18: “Thou"), ["1Cor.15.3", "Ps.68.18"]);
        // a comma after the verse is the sentence's
        assert_eq!(refs("Gal. 3, 19, Luther says (St. L. Ed. IX, 161)"), ["Gal.3.19"]);
        assert_eq!(refs("Rom. 3, 20; 4, 5. 6 and Ps. 51"), ["Rom.3.20", "Rom.4.5", "Rom.4.6", "Ps.51"]);
        // a sentence's full stop, and another book's number, end the list
        assert_eq!(refs("Matt. 5, 3. In the"), ["Matt.5.3"]);
        assert_eq!(refs("John 3, 16. 1 John 4, 8."), ["John.3.16", "1John.4.8"]);
        assert_eq!(refs("For in 1 John 2, 1. 2 the apostle says"), ["1John.2.1", "1John.2.2"]);
        assert_eq!(refs("Rom. 16, 25. 26: To him that is of power"), ["Rom.16.25", "Rom.16.26"]);
        // the usual forms still read
        assert_eq!(refs("John 3:16 and Rom. viii. 28"), ["John.3.16", "Rom.8.28"]);
        // without the style, `3, 20` is not chapter and verse
        assert_ne!(find("1 Cor. 15, 3 Paul").into_iter().map(|f| f.osis).collect::<Vec<_>>(), ["1Cor.15.3"]);
    }

    #[test]
    fn chapters_and_one_chapter_books() {
        assert_eq!(refs("Psalm 23 and Romans 9–11."), ["Ps.23", "Rom.9-Rom.11"]);
        assert_eq!(refs("(Romans 8), Psalm 23 says"), ["Rom.8", "Ps.23"]);
        assert_eq!(refs("Jude 3 and Philem. 10–12"), ["Jude.1.3", "Phlm.1.10-Phlm.1.12"]);
        assert_eq!(refs("Jude 1:3"), ["Jude.1.3"]);
    }

    #[test]
    fn spans_cover_each_item() {
        assert_eq!(spans("(Matt. 5:3, 5.)"), ["Matt. 5:3", "5"]);
        assert_eq!(spans("Isaiah 64:6; Luke 14:33"), ["Isaiah 64:6", "Luke 14:33"]);
    }

    #[test]
    fn not_references() {
        // a chapter alone after an unpunctuated abbreviation, a play's act,
        // lower case, numbers that are not in the KJV, unknown books
        for s in [
            "Act 3 of the play",
            "the john 3:16 sign",
            "Genesis 51:1",
            "John 3:37",
            "Is 5:30 too late?",
            "Phil 4",
            "In 1650 Mark 12 men went",
            "Smith 3:16",
            "Jud. 5:1",
            "Ezra 11",
            "Ps. iiii. 1",
            "St. Paul 3:16",
        ] {
            assert_eq!(refs(s), Vec::<String>::new(), "{s}");
        }
    }

    #[test]
    fn lists_stop_before_another_book() {
        assert_eq!(refs("John 3:16, 1 John 4:8"), ["John.3.16", "1John.4.8"]);
        assert_eq!(spans("John 3:16, 1 John 4:8"), ["John 3:16", "1 John 4:8"]);
    }
}
