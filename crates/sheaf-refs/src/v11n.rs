//! Versification tables: how many chapters each book has and how many
//! verses each chapter has, in a given scheme.
//!
//! Needed wherever text is stored by position rather than by reference
//! (SWORD modules), and to check whether a Bible's numbering matches a scheme.
//! Tables are facts gathered from openly licensed texts and checked against
//! other data; none is taken from SWORD's (GPL) source (PLAN.md D16).

use crate::{BOOKS, Book};

/// A versification: for each book it covers, the verse count of each chapter.
#[derive(Debug, Clone, Copy)]
pub struct Versification {
    /// Scheme id, e.g. `bible.kjv`.
    pub scheme: &'static str,
    books: &'static [(&'static str, &'static [u16])],
}

#[path = "kjv_table.rs"]
mod kjv_table;

/// The King James Version (1769) numbering of the 66 books: 1,189 chapters,
/// 31,102 verses. Derived from eBible.org's KJV text and cross-checked
/// against the slot counts of CrossWire's KJV module.
pub const KJV: Versification = Versification { scheme: "bible.kjv", books: kjv_table::KJV };

impl Versification {
    /// Books in this versification's order.
    pub fn books(&self) -> impl Iterator<Item = &'static Book> + '_ {
        self.books.iter().map(|(osis, _)| BOOKS.iter().find(|b| b.osis == *osis).expect("versification names a known book"))
    }

    /// Verse counts per chapter of a book, if the book is in this scheme.
    pub fn chapters(&self, book: &Book) -> Option<&'static [u16]> {
        self.books.iter().find(|(o, _)| *o == book.osis).map(|(_, c)| *c)
    }

    /// Number of verses in a chapter (None if the book or chapter isn't in the scheme).
    pub fn verses(&self, book: &Book, chapter: u32) -> Option<u32> {
        let c = self.chapters(book)?;
        c.get((chapter as usize).checked_sub(1)?).map(|&n| n as u32)
    }

    pub fn verse_count(&self) -> u32 {
        self.books.iter().flat_map(|(_, c)| c.iter()).map(|&n| n as u32).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kjv_totals() {
        assert_eq!(KJV.books().count(), 66);
        assert_eq!(KJV.books.iter().map(|(_, c)| c.len()).sum::<usize>(), 1189);
        assert_eq!(KJV.verse_count(), 31102);
        let ot: u32 = KJV.books.iter().take(39).flat_map(|(_, c)| c.iter()).map(|&n| n as u32).sum();
        assert_eq!(ot, 23145);
        let ps = crate::book("Ps").unwrap();
        assert_eq!(KJV.verses(ps, 119), Some(176));
        assert_eq!(KJV.verses(ps, 151), None);
        assert_eq!(KJV.verses(crate::book("3John").unwrap(), 1), Some(14));
        assert_eq!(KJV.verses(crate::book("Mal").unwrap(), 4), Some(6));
        assert!(KJV.chapters(crate::book("Tob").unwrap()).is_none());
        // in canonical order
        assert!(KJV.books().zip(BOOKS.iter()).all(|(a, b)| a.osis == b.osis));
    }
}
