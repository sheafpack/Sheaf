//! Bible references for Sheaf.
//!
//! Canonical form is OSIS (`Gen.1.1`). The parser also accepts common human
//! forms (`Gen 1:1`, `Genesis 1:1`, `1 Sam 3:4`). Parsing never guesses: an
//! unknown book or malformed reference is an error.

use std::fmt;

/// A Bible book: OSIS ID, display name, extra accepted aliases (lowercase,
/// spaces removed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Book {
    pub osis: &'static str,
    pub name: &'static str,
    pub aliases: &'static [&'static str],
}

macro_rules! books {
    ($( $osis:literal, $name:literal, [$($alias:literal),*] );* $(;)?) => {
        /// The 66-book Protestant canon in canonical order, then the
        /// deuterocanonical and other books some Bibles include
        /// ([`PROTESTANT_BOOKS`] marks the boundary, so positions of the 66
        /// never change).
        pub const BOOKS: &[Book] = &[ $( Book { osis: $osis, name: $name, aliases: &[$($alias),*] } ),* ];
    };
}

books! {
    "Gen", "Genesis", ["ge", "gn"];
    "Exod", "Exodus", ["ex", "exo"];
    "Lev", "Leviticus", ["le", "lv"];
    "Num", "Numbers", ["nu", "nm"];
    "Deut", "Deuteronomy", ["dt", "deu"];
    "Josh", "Joshua", ["jos"];
    "Judg", "Judges", ["jdg", "jg"];
    "Ruth", "Ruth", ["ru", "rth", "rut"];
    "1Sam", "1 Samuel", ["1sa", "1sm"];
    "2Sam", "2 Samuel", ["2sa", "2sm"];
    "1Kgs", "1 Kings", ["1ki", "1kg", "1kings"];
    "2Kgs", "2 Kings", ["2ki", "2kg", "2kings"];
    "1Chr", "1 Chronicles", ["1ch", "1chron"];
    "2Chr", "2 Chronicles", ["2ch", "2chron"];
    "Ezra", "Ezra", ["ezr"];
    "Neh", "Nehemiah", ["ne"];
    "Esth", "Esther", ["est", "es"];
    "Job", "Job", ["jb"];
    "Ps", "Psalms", ["psalm", "psa", "pss"];
    "Prov", "Proverbs", ["pr", "prv", "pro"];
    "Eccl", "Ecclesiastes", ["ecc", "ec", "qoh"];
    "Song", "Song of Songs", ["songofsolomon", "sos", "canticles", "sng"];
    "Isa", "Isaiah", ["is", "esaias", "esa", "esay"];
    "Jer", "Jeremiah", ["je", "jr"];
    "Lam", "Lamentations", ["la"];
    "Ezek", "Ezekiel", ["eze", "ezk", "ezechiel", "ezech"];
    "Dan", "Daniel", ["da", "dn"];
    "Hos", "Hosea", ["ho"];
    "Joel", "Joel", ["jl", "jol"];
    "Amos", "Amos", ["am", "amo"];
    "Obad", "Obadiah", ["ob", "oba"];
    "Jonah", "Jonah", ["jon", "jnh"];
    "Mic", "Micah", ["mi"];
    "Nah", "Nahum", ["na", "nam"];
    "Hab", "Habakkuk", ["hb"];
    "Zeph", "Zephaniah", ["zep", "zp"];
    "Hag", "Haggai", ["hg"];
    "Zech", "Zechariah", ["zec", "zc"];
    "Mal", "Malachi", ["ml"];
    "Matt", "Matthew", ["mt", "mat"];
    "Mark", "Mark", ["mk", "mrk", "mr"];
    "Luke", "Luke", ["lk", "luk"];
    "John", "John", ["jn", "jhn", "joh"];
    "Acts", "Acts", ["ac", "act"];
    "Rom", "Romans", ["ro", "rm"];
    "1Cor", "1 Corinthians", ["1co"];
    "2Cor", "2 Corinthians", ["2co"];
    "Gal", "Galatians", ["ga"];
    "Eph", "Ephesians", ["ep"];
    "Phil", "Philippians", ["php", "pp"];
    "Col", "Colossians", ["co"];
    "1Thess", "1 Thessalonians", ["1th", "1thes"];
    "2Thess", "2 Thessalonians", ["2th", "2thes"];
    "1Tim", "1 Timothy", ["1ti", "1tm"];
    "2Tim", "2 Timothy", ["2ti", "2tm"];
    "Titus", "Titus", ["tit", "ti"];
    "Phlm", "Philemon", ["phm", "philem"];
    "Heb", "Hebrews", ["he"];
    "Jas", "James", ["jm", "jam"];
    "1Pet", "1 Peter", ["1pe", "1pt"];
    "2Pet", "2 Peter", ["2pe", "2pt"];
    "1John", "1 John", ["1jn", "1jo", "1jhn"];
    "2John", "2 John", ["2jn", "2jo", "2jhn"];
    "3John", "3 John", ["3jn", "3jo", "3jhn"];
    "Jude", "Jude", ["jud", "jd"];
    "Rev", "Revelation", ["re", "rv", "apocalypse"];
    "Tob", "Tobit", ["tb"];
    "Jdt", "Judith", ["jth"];
    "EsthGr", "Esther (Greek)", ["esg"];
    "AddEsth", "Additions to Esther", ["ade"];
    "Wis", "Wisdom of Solomon", ["wisdom", "ws"];
    "Sir", "Sirach", ["ecclesiasticus", "ecclus"];
    "Bar", "Baruch", [];
    "EpJer", "Letter of Jeremiah", ["lje", "epistleofjeremiah"];
    "PrAzar", "Prayer of Azariah", ["s3y", "songofthethree"];
    "Sus", "Susanna", [];
    "Bel", "Bel and the Dragon", [];
    "DanGr", "Daniel (Greek)", ["dag"];
    "1Macc", "1 Maccabees", ["1ma", "1mac"];
    "2Macc", "2 Maccabees", ["2ma", "2mac"];
    "3Macc", "3 Maccabees", ["3ma", "3mac"];
    "4Macc", "4 Maccabees", ["4ma", "4mac"];
    "1Esd", "1 Esdras", ["1es"];
    "2Esd", "2 Esdras", ["2es"];
    "PrMan", "Prayer of Manasseh", ["man"];
    "AddPs", "Psalm 151", ["ps151"];
    "Odes", "Odes", ["oda"];
    "PssSol", "Psalms of Solomon", ["pss"];
    "EpLao", "Laodiceans", ["lao"];
    "1En", "1 Enoch", ["eno", "enoch"];
    "Jub", "Jubilees", ["jub"];
}

/// The first 66 entries of [`BOOKS`] are the Protestant canon.
pub const PROTESTANT_BOOKS: usize = 66;

/// USFM book codes (USFM 3) with the OSIS IDs they correspond to.
const USFM_CODES: &[(&str, &str)] = &[
    ("GEN", "Gen"), ("EXO", "Exod"), ("LEV", "Lev"), ("NUM", "Num"), ("DEU", "Deut"), ("JOS", "Josh"), ("JDG", "Judg"), ("RUT", "Ruth"),
    ("1SA", "1Sam"), ("2SA", "2Sam"), ("1KI", "1Kgs"), ("2KI", "2Kgs"), ("1CH", "1Chr"), ("2CH", "2Chr"), ("EZR", "Ezra"), ("NEH", "Neh"),
    ("EST", "Esth"), ("JOB", "Job"), ("PSA", "Ps"), ("PRO", "Prov"), ("ECC", "Eccl"), ("SNG", "Song"), ("ISA", "Isa"), ("JER", "Jer"),
    ("LAM", "Lam"), ("EZK", "Ezek"), ("DAN", "Dan"), ("HOS", "Hos"), ("JOL", "Joel"), ("AMO", "Amos"), ("OBA", "Obad"), ("JON", "Jonah"),
    ("MIC", "Mic"), ("NAM", "Nah"), ("HAB", "Hab"), ("ZEP", "Zeph"), ("HAG", "Hag"), ("ZEC", "Zech"), ("MAL", "Mal"),
    ("MAT", "Matt"), ("MRK", "Mark"), ("LUK", "Luke"), ("JHN", "John"), ("ACT", "Acts"), ("ROM", "Rom"), ("1CO", "1Cor"), ("2CO", "2Cor"),
    ("GAL", "Gal"), ("EPH", "Eph"), ("PHP", "Phil"), ("COL", "Col"), ("1TH", "1Thess"), ("2TH", "2Thess"), ("1TI", "1Tim"), ("2TI", "2Tim"),
    ("TIT", "Titus"), ("PHM", "Phlm"), ("HEB", "Heb"), ("JAS", "Jas"), ("1PE", "1Pet"), ("2PE", "2Pet"), ("1JN", "1John"), ("2JN", "2John"),
    ("3JN", "3John"), ("JUD", "Jude"), ("REV", "Rev"),
    ("TOB", "Tob"), ("JDT", "Jdt"), ("ESG", "EsthGr"), ("ADE", "AddEsth"), ("WIS", "Wis"), ("SIR", "Sir"), ("BAR", "Bar"), ("LJE", "EpJer"),
    ("S3Y", "PrAzar"), ("SUS", "Sus"), ("BEL", "Bel"), ("DAG", "DanGr"), ("1MA", "1Macc"), ("2MA", "2Macc"), ("3MA", "3Macc"), ("4MA", "4Macc"),
    ("1ES", "1Esd"), ("2ES", "2Esd"), ("MAN", "PrMan"), ("PS2", "AddPs"), ("ODA", "Odes"), ("PSS", "PssSol"), ("LAO", "EpLao"), ("ENO", "1En"),
    ("JUB", "Jub"),
];

/// The book for a USFM book code (`GEN`, `1SA`, `TOB`).
pub fn book_by_usfm(code: &str) -> Option<&'static Book> {
    let osis = USFM_CODES.iter().find(|(u, _)| u.eq_ignore_ascii_case(code))?.1;
    BOOKS.iter().find(|b| b.osis == osis)
}

/// The USFM code of a book.
pub fn usfm_code(book: &Book) -> Option<&'static str> {
    USFM_CODES.iter().find(|(_, o)| *o == book.osis).map(|(u, _)| *u)
}

pub mod prose;
pub mod v11n;

/// Look up a book by OSIS ID (exact) or by name/alias (case- and
/// space-insensitive).
pub fn book(s: &str) -> Option<&'static Book> {
    if let Some(b) = BOOKS.iter().find(|b| b.osis == s) {
        return Some(b);
    }
    let key: String = s.chars().filter(|c| !c.is_whitespace() && *c != '.').collect::<String>().to_lowercase();
    if key.is_empty() {
        return None;
    }
    BOOKS.iter().find(|b| {
        b.osis.to_lowercase() == key
            || b.name.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase() == key
            || b.aliases.contains(&key.as_str())
    })
}

/// Position of a book in canonical order (0-based).
pub fn book_index(osis: &str) -> Option<usize> {
    BOOKS.iter().position(|b| b.osis == osis)
}

/// A single verse reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VerseRef {
    pub book: &'static Book,
    pub chapter: u32,
    pub verse: u32,
}

impl VerseRef {
    /// Canonical OSIS form, e.g. `Gen.1.1`.
    pub fn osis(&self) -> String {
        format!("{}.{}.{}", self.book.osis, self.chapter, self.verse)
    }
}

impl fmt::Display for VerseRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}:{}", self.book.name, self.chapter, self.verse)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RefError {
    #[error("unknown book {0:?}")]
    UnknownBook(String),
    #[error("malformed reference {0:?}: expected e.g. 'Gen.1.1' or 'Gen 1:1'")]
    Malformed(String),
    #[error("chapter and verse must be >= 1 in {0:?}")]
    Zero(String),
}

/// Parse a single-verse reference. Accepts `Gen.1.1`, `Gen 1:1`,
/// `Genesis 1:1`, `1 Sam 3:4`, `1Sam.3.4`.
pub fn parse_verse(input: &str) -> Result<VerseRef, RefError> {
    let s = input.trim();
    let malformed = || RefError::Malformed(input.to_string());

    // OSIS form: Book.C.V (book itself has no dots)
    let parts: Vec<&str> = s.split('.').collect();
    let (book_part, ch, vs) = if parts.len() == 3 && !parts[0].contains(' ') && !parts[2].contains(':') {
        (parts[0].to_string(), parts[1], parts[2])
    } else {
        // Human form: <book words> <C>:<V>
        let (head, cv) = s.rsplit_once(char::is_whitespace).ok_or_else(malformed)?;
        let (c, v) = cv.split_once(':').ok_or_else(malformed)?;
        (head.trim().to_string(), c, v)
    };
    let book = book(&book_part).ok_or_else(|| RefError::UnknownBook(book_part.clone()))?;
    let chapter: u32 = ch.trim().parse().map_err(|_| malformed())?;
    let verse: u32 = vs.trim().parse().map_err(|_| malformed())?;
    if chapter == 0 || verse == 0 {
        return Err(RefError::Zero(input.to_string()));
    }
    Ok(VerseRef { book, chapter, verse })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn books_unique_and_coded() {
        assert_eq!(BOOKS[PROTESTANT_BOOKS - 1].osis, "Rev");
        let mut ids: Vec<_> = BOOKS.iter().map(|b| b.osis).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), BOOKS.len());
        for b in BOOKS {
            let code = usfm_code(b).unwrap_or_else(|| panic!("no USFM code for {}", b.osis));
            assert_eq!(book_by_usfm(code).map(|x| x.osis), Some(b.osis));
            assert_eq!(book(b.osis).map(|x| x.osis), Some(b.osis), "{} must find itself", b.osis);
            assert_eq!(book(b.name).map(|x| x.osis), Some(b.osis), "{} by name", b.name);
        }
        assert_eq!(book_by_usfm("tob").unwrap().name, "Tobit");
        assert!(book_by_usfm("XXA").is_none());
    }

    #[test]
    fn parses_forms() {
        for s in ["Gen.1.1", "Gen 1:1", "Genesis 1:1", "gen 1:1", "Ge 1:1"] {
            assert_eq!(parse_verse(s).unwrap().osis(), "Gen.1.1", "{s}");
        }
        assert_eq!(parse_verse("1 Sam 3:4").unwrap().osis(), "1Sam.3.4");
        assert_eq!(parse_verse("1Sam.3.4").unwrap().osis(), "1Sam.3.4");
        assert_eq!(parse_verse("Song of Songs 2:1").unwrap().osis(), "Song.2.1");
        assert_eq!(parse_verse("Psalm 119:176").unwrap().osis(), "Ps.119.176");
        assert_eq!(parse_verse("Mal 4:1").unwrap().to_string(), "Malachi 4:1");
    }

    #[test]
    fn stepbible_book_codes() {
        let codes = "Gen Exo Lev Num Deu Jos Jdg Rut 1Sa 2Sa 1Ki 2Ki 1Ch 2Ch Ezr Neh Est Job Psa Pro Ecc Sng Isa Jer Lam Ezk Dan Hos Jol Amo Oba Jon Mic Nam Hab Zep Hag Zec Mal \
                     Mat Mrk Luk Jhn Act Rom 1Co 2Co Gal Eph Php Col 1Th 2Th 1Ti 2Ti Tit Phm Heb Jas 1Pe 2Pe 1Jn 2Jn 3Jn Jud Rev";
        let found: Vec<&str> = codes.split_whitespace().map(|c| book(c).unwrap_or_else(|| panic!("{c}")).osis).collect();
        assert_eq!(found.len(), 66);
        assert_eq!(found, BOOKS[..PROTESTANT_BOOKS].iter().map(|b| b.osis).collect::<Vec<_>>());
    }

    #[test]
    fn rejects_bad_input() {
        assert!(matches!(parse_verse("Foo 1:1"), Err(RefError::UnknownBook(_))));
        assert!(matches!(parse_verse("Gen 1"), Err(RefError::Malformed(_))));
        assert!(matches!(parse_verse("Gen 0:1"), Err(RefError::Zero(_))));
        assert!(matches!(parse_verse("Gen.x.1"), Err(RefError::Malformed(_))));
    }
}
