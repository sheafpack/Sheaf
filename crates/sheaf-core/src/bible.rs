//! Writing a Bible from importer output (books → chapters → verses of
//! [`BuiltToken`]s), with the versification decided from the text.
//!
//! **Versification is never assumed** (D6): if every chapter of the 66
//! books present ends at exactly the KJV's verse count, the resource uses
//! `bible.kjv` (deuterocanonical books then keep their own numbering under
//! the same scheme). Otherwise it gets its own scheme, and a **book** is
//! mapped verse for verse only if all its chapters match. One matching
//! chapter proves nothing: the Douay-Rheims numbers most psalms one lower
//! than the KJV, and seven of them have the same verse count as the wrong
//! KJV psalm. Other books need explicit rows ([`parse_ref_map`]); without
//! them they stay unmapped ([`Written::unmapped_chapters`]). Books with no
//! text at all are left out.

use std::collections::BTreeMap;
use std::path::Path;

use sheaf_refs::{Book, VerseRef, v11n};

use crate::tokens::BuiltToken;
use crate::{LayerDef, LayerKind, Resource, Result, Writer};

#[derive(Debug, Default, Clone)]
pub struct VerseText {
    pub tokens: Vec<BuiltToken>,
    /// The last verse number when the source combined verses (`15-16`):
    /// the later ones are written as empty verses.
    pub range_to: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct BookText {
    pub book: &'static Book,
    pub chapters: BTreeMap<u32, BTreeMap<u32, VerseText>>,
}

impl BookText {
    fn has_text(&self) -> bool {
        self.chapters.values().flat_map(|c| c.values()).any(|v| !v.tokens.is_empty())
    }
}

#[derive(Debug, Default)]
pub struct Written {
    pub books: usize,
    pub chapters: usize,
    pub verses: usize,
    pub empty_verses: usize,
    pub tokens: usize,
    pub strongs: usize,
    /// Books dropped because they had no text (e.g. the Old Testament of a
    /// New Testament module).
    pub books_without_text: usize,
    /// `bible.kjv`, or the resource's own scheme.
    pub versification: String,
    pub unmapped_chapters: Vec<String>,
    pub mapped_verses: usize,
}

/// What [`write_bible`] needs besides the text.
pub struct BibleOptions<'a> {
    /// Metadata to write (everything except `resource.versification` and
    /// `text.versification_note`, which are decided here).
    pub meta: Vec<(String, String)>,
    /// Own scheme id when the numbering isn't the KJV's: `bible.<slug>`.
    pub scheme_slug: &'a str,
    pub title: &'a str,
    /// Declaration of each layer the tokens use; `None` for an unexpected
    /// layer is an error.
    pub layer: &'a dyn Fn(&str) -> Option<LayerDef<'static>>,
    /// Explicit mapping rows to `bible.kjv`. A book named here is mapped by
    /// these rows alone.
    pub ref_map: &'a [(VerseRef, VerseRef)],
}

/// Explicit mappings: one `own<TAB>kjv` pair per line, each a verse or a
/// range within a chapter (`Rom.14.24-26<TAB>Rom.16.25-27`) of equal length.
/// `#` starts a comment. Every row states an exact (`full`) correspondence.
pub fn parse_ref_map(text: &str) -> Result<Vec<(VerseRef, VerseRef)>> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let bad = |why: &str| crate::Error::Invalid(format!("mapping line {}: {why}: {line:?}", n + 1));
        let range = |s: &str| -> Result<(VerseRef, u32)> {
            let (a, to) = s.trim().split_once('-').map_or((s.trim(), None), |(a, b)| (a, Some(b)));
            let r = sheaf_refs::parse_verse(a)?;
            let to = match to {
                Some(t) => t.trim().parse().ok().filter(|t| *t >= r.verse).ok_or_else(|| bad("bad range"))?,
                None => r.verse,
            };
            Ok((r, to))
        };
        let (a, b) = line.split_once('\t').ok_or_else(|| bad("expected two columns separated by a tab"))?;
        let ((a, a_to), (b, b_to)) = (range(a)?, range(b)?);
        if a_to - a.verse != b_to - b.verse {
            return Err(bad("the two ranges differ in length"));
        }
        for i in 0..=(a_to - a.verse) {
            out.push((VerseRef { verse: a.verse + i, ..a }, VerseRef { verse: b.verse + i, ..b }));
        }
    }
    Ok(out)
}

/// The decision: does every chapter of the 66 books end at the KJV's count?
fn last_verse(vs: &BTreeMap<u32, VerseText>) -> u32 {
    vs.iter().map(|(n, v)| v.range_to.unwrap_or(*n)).max().unwrap_or(0)
}

pub fn write_bible(books_in: &[BookText], opt: &BibleOptions<'_>, out: &Path) -> Result<Written> {
    let kjv = &v11n::KJV;
    let mut w_stats = Written::default();
    let mut books: Vec<&BookText> = books_in.iter().filter(|b| b.has_text()).collect();
    w_stats.books_without_text = books_in.len() - books.len();
    books.sort_by_key(|b| sheaf_refs::book_index(b.book.osis));
    let chapter_matches = |b: &BookText, c: u32, vs: &BTreeMap<u32, VerseText>| kjv.verses(b.book, c).is_some_and(|n| n == last_verse(vs));
    let in_kjv = |b: &BookText| kjv.chapters(b.book).is_some();
    let is_kjv = books.iter().filter(|b| in_kjv(b)).all(|b| b.chapters.iter().all(|(c, vs)| chapter_matches(b, *c, vs)));
    let scheme = if is_kjv { kjv.scheme.to_string() } else { format!("bible.{}", opt.scheme_slug) };
    w_stats.versification = scheme.clone();

    // explicit rows must name verses that exist on both sides
    for (own, to) in opt.ref_map {
        let here = books.iter().find(|b| b.book.osis == own.book.osis).and_then(|b| b.chapters.get(&own.chapter)).is_some_and(|vs| vs.contains_key(&own.verse));
        if !here {
            return Err(crate::Error::Invalid(format!("the mapping names {}, which this text does not have", own.osis())));
        }
        if kjv.verses(to.book, to.chapter).is_none_or(|n| to.verse > n) {
            return Err(crate::Error::Invalid(format!("the mapping points to {}, which the KJV does not have", to.osis())));
        }
    }
    if is_kjv && !opt.ref_map.is_empty() {
        return Err(crate::Error::Invalid("a mapping was given, but the numbering already matches the KJV".into()));
    }

    let mut used: Vec<LayerDef<'static>> = Vec::new();
    for b in &books {
        for t in b.chapters.values().flat_map(|c| c.values()).flat_map(|v| v.tokens.iter()) {
            for (l, _) in &t.values {
                if !used.iter().any(|d| d.id == l) {
                    let d = (opt.layer)(l).ok_or_else(|| crate::Error::UnknownLayer(l.clone()))?;
                    used.push(d);
                }
            }
        }
    }
    used.sort_by(|a, b| a.id.cmp(b.id));

    let mut w = Writer::create(out)?;
    for (k, v) in &opt.meta {
        w.set_meta(k, v)?;
    }
    w.set_meta("resource.versification", &scheme)?;
    w.set_meta(
        "text.versification_note",
        if is_kjv {
            "Verse numbering matches the KJV in every chapter of the 66 books."
        } else {
            "Verse numbering differs from the KJV in some chapters. Books whose every chapter has the KJV's verse count are mapped verse for verse, others only where explicit rows say so."
        },
    )?;
    w.add_scheme(kjv.scheme, "bible", "King James Version numbering")?;
    if !is_kjv {
        w.add_scheme(&scheme, "bible", &format!("{} numbering", opt.title))?;
    }
    w.add_stream("main", "", "Bible text")?;
    for d in &used {
        w.add_layer(d)?;
    }
    let col_layer = |l: &str| used.iter().any(|d| d.id == l && d.kind == LayerKind::TokenCol);
    for b in &books {
        w_stats.books += 1;
        let explicit = opt.ref_map.iter().any(|(own, _)| own.book.osis == b.book.osis);
        let mapped = !is_kjv && !explicit && in_kjv(b) && b.chapters.iter().all(|(c, vs)| chapter_matches(b, *c, vs));
        for (c, vs) in &b.chapters {
            w_stats.chapters += 1;
            let by_rows = opt.ref_map.iter().any(|(own, _)| own.book.osis == b.book.osis && own.chapter == *c);
            if !is_kjv && !mapped && !by_rows {
                w_stats.unmapped_chapters.push(format!("{} {c}", b.book.osis));
            }
            for (v, pv) in vs {
                let r = VerseRef { book: b.book, chapter: *c, verse: *v };
                let mut first = None;
                let mut last_pos = 0;
                for t in &pv.tokens {
                    let pos = w.push_token("main", &t.text, &t.after)?;
                    first.get_or_insert(pos);
                    last_pos = pos;
                    w_stats.tokens += 1;
                    // column values first, while the writer still buffers the token
                    let mut values: Vec<&(String, String)> = t.values.iter().collect();
                    values.sort_by_key(|(l, _)| !col_layer(l));
                    let mut seq: BTreeMap<&str, i64> = BTreeMap::new();
                    for (l, val) in values {
                        let s = seq.entry(l.as_str()).or_default();
                        w.add_token_value(l, pos, *s, val)?;
                        *s += 1;
                        if l == "strongs" {
                            w_stats.strongs += 1;
                        }
                    }
                }
                match first {
                    Some(f) => w.add_verse(&scheme, &r, f, last_pos)?,
                    None => {
                        w.add_empty_verse(&scheme, &r)?;
                        w_stats.empty_verses += 1;
                    }
                }
                w_stats.verses += 1;
                let mut refs = vec![r];
                for extra in (*v + 1)..=pv.range_to.unwrap_or(*v) {
                    let r2 = VerseRef { book: b.book, chapter: *c, verse: extra };
                    w.add_empty_verse(&scheme, &r2)?;
                    w_stats.verses += 1;
                    w_stats.empty_verses += 1;
                    refs.push(r2);
                }
                if mapped {
                    for r in refs {
                        w.add_ref_map(&scheme, &r.osis(), kjv.scheme, &r.osis(), "full")?;
                        w_stats.mapped_verses += 1;
                    }
                }
            }
        }
    }
    for (own, to) in opt.ref_map {
        w.add_ref_map(&scheme, &own.osis(), kjv.scheme, &to.osis(), "full")?;
        w_stats.mapped_verses += 1;
    }
    w.finish()?;
    let problems = Resource::open(out)?.validate()?;
    if !problems.is_empty() {
        return Err(crate::Error::Invalid(format!("the result does not validate: {}", problems.join("; "))));
    }
    Ok(w_stats)
}
