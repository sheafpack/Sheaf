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

/// A book's text. Chapter 0, verse 0 is its title and introduction (SPEC.md
/// §4.2), written before chapter 1 as the unit `<Book>.0.0`; it is never
/// mapped and takes no part in deciding the versification.
#[derive(Debug, Clone)]
pub struct BookText {
    pub book: &'static Book,
    pub chapters: BTreeMap<u32, BTreeMap<u32, VerseText>>,
}

impl BookText {
    fn has_text(&self) -> bool {
        self.chapters.iter().filter(|(c, _)| **c > 0).flat_map(|(_, c)| c.values()).any(|v| !v.tokens.is_empty())
    }

    /// The numbered chapters, without the introduction.
    fn numbered(&self) -> impl Iterator<Item = (&u32, &BTreeMap<u32, VerseText>)> {
        self.chapters.iter().filter(|(c, _)| **c > 0)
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
    /// Books with a title or introduction (`<Book>.0.0`).
    pub intros: usize,
    /// Books dropped for having no verse text whose introduction went with them.
    pub intros_without_text: usize,
    /// Front and back matter written (`FRT.0.0`, `GLO.0.0`…).
    pub parts: usize,
}

/// A Bible's front or back matter (SPEC.md §4.2): a preface, an
/// introduction to the whole Bible, a glossary. `part` names it (the USFM
/// id: `FRT`, `INT`, `GLO`, `BAK`, `CNC`, `TDX`, `OTH`).
#[derive(Debug, Clone)]
pub struct Matter {
    pub part: String,
    pub text: VerseText,
    /// Before the first book (`true`) or after the last.
    pub front: bool,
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
    write_bible_with(books_in, &[], opt, out)
}

/// [`write_bible`] with front and back matter.
pub fn write_bible_with(books_in: &[BookText], matter: &[Matter], opt: &BibleOptions<'_>, out: &Path) -> Result<Written> {
    let kjv = &v11n::KJV;
    let mut w_stats = Written::default();
    let mut books: Vec<&BookText> = books_in.iter().filter(|b| b.has_text()).collect();
    w_stats.books_without_text = books_in.len() - books.len();
    w_stats.intros_without_text = books_in.iter().filter(|b| !b.has_text() && b.chapters.get(&0).is_some_and(|c| c.values().any(|v| !v.tokens.is_empty()))).count();
    for b in &books {
        if let Some(c) = b.chapters.get(&0)
            && c.keys().any(|v| *v != 0)
        {
            return Err(crate::Error::Invalid(format!("{} has verses in chapter 0: only verse 0, the introduction, may be there", b.book.osis)));
        }
    }
    books.sort_by_key(|b| sheaf_refs::book_index(b.book.osis));
    let chapter_matches = |b: &BookText, c: u32, vs: &BTreeMap<u32, VerseText>| kjv.verses(b.book, c).is_some_and(|n| n == last_verse(vs));
    let in_kjv = |b: &BookText| kjv.chapters(b.book).is_some();
    let is_kjv = books.iter().filter(|b| in_kjv(b)).all(|b| b.numbered().all(|(c, vs)| chapter_matches(b, *c, vs)));
    let scheme = if is_kjv { kjv.scheme.to_string() } else { format!("bible.{}", opt.scheme_slug) };
    w_stats.versification = scheme.clone();

    // explicit rows must name verses that exist on both sides
    for (own, to) in opt.ref_map {
        if own.chapter == 0 || to.chapter == 0 {
            return Err(crate::Error::Invalid(format!("the mapping names an introduction ({} → {}); introductions are not mapped", own.osis(), to.osis())));
        }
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

    let mut parts = std::collections::BTreeSet::new();
    for m in matter {
        if !crate::is_part_id(&m.part) || !parts.insert(m.part.as_str()) {
            return Err(crate::Error::Invalid(format!("front or back matter named {:?}: a name of its own is needed (FRT, INT, GLO…), not a Bible book", m.part)));
        }
    }
    let mut used: Vec<LayerDef<'static>> = Vec::new();
    for b in &books {
        for t in b.chapters.values().flat_map(|c| c.values()).flat_map(|v| v.tokens.iter()).chain(matter.iter().flat_map(|m| m.text.tokens.iter())) {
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
    let write_matter = |w: &mut Writer, front: bool, st: &mut Written| -> Result<()> {
        for m in matter.iter().filter(|m| m.front == front) {
            let mut range = None;
            for t in &m.text.tokens {
                let pos = write_token(w, t, &col_layer, st)?;
                range = Some((range.map_or(pos, |(f, _)| f), pos));
            }
            if let Some((f, l)) = range {
                w.add_part(&scheme, &m.part, f, l)?;
                st.parts += 1;
            }
        }
        Ok(())
    };
    write_matter(&mut w, true, &mut w_stats)?;
    for b in &books {
        w_stats.books += 1;
        let explicit = opt.ref_map.iter().any(|(own, _)| own.book.osis == b.book.osis);
        let mapped = !is_kjv && !explicit && in_kjv(b) && b.numbered().all(|(c, vs)| chapter_matches(b, *c, vs));
        for (c, vs) in &b.chapters {
            if *c == 0 {
                // the title and introduction: before chapter 1, never mapped
                let Some(intro) = vs.get(&0).filter(|v| !v.tokens.is_empty()) else { continue };
                let mut range = None;
                for t in &intro.tokens {
                    let pos = write_token(&mut w, t, &col_layer, &mut w_stats)?;
                    range = Some((range.map_or(pos, |(f, _)| f), pos));
                }
                if let Some((f, l)) = range {
                    w.add_verse(&scheme, &VerseRef { book: b.book, chapter: 0, verse: 0 }, f, l)?;
                    w_stats.intros += 1;
                }
                continue;
            }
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
                    let pos = write_token(&mut w, t, &col_layer, &mut w_stats)?;
                    first.get_or_insert(pos);
                    last_pos = pos;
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
    write_matter(&mut w, false, &mut w_stats)?;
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

/// Write one token and its values.
fn write_token(w: &mut Writer, t: &BuiltToken, col_layer: &dyn Fn(&str) -> bool, st: &mut Written) -> Result<i64> {
    let pos = w.push_token("main", &t.text, &t.after)?;
    st.tokens += 1;
    // column values first, while the writer still buffers the token
    let mut values: Vec<&(String, String)> = t.values.iter().collect();
    values.sort_by_key(|(l, _)| !col_layer(l));
    let mut seq: BTreeMap<&str, i64> = BTreeMap::new();
    for (l, val) in values {
        let s = seq.entry(l.as_str()).or_default();
        w.add_token_value(l, pos, *s, val)?;
        *s += 1;
        if l == "strongs" {
            st.strongs += 1;
        }
    }
    Ok(pos)
}

/// A verse that fits a neighbouring verse of the reference better than its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Shift {
    /// The verse, in the Bible's own scheme.
    pub verse: String,
    /// The reference verse it maps to.
    pub own: String,
    /// The neighbouring reference verse it fits better.
    pub neighbour: String,
    /// Share of words shared with the neighbour, and with its own verse (0 to 1).
    pub fit_neighbour: f64,
    pub fit_own: f64,
}

/// What [`verse_shift`] found.
#[derive(Debug, Clone, Default)]
pub struct VerseShift {
    /// Verses compared with their counterpart in the reference.
    pub checked: usize,
    /// Verses with no counterpart (not mapped, or not in the reference).
    pub unmapped: usize,
    /// Verses that fit a neighbour clearly better, in verse order of the
    /// Bible's scheme as text (`Gen.1.1` < `Gen.1.10`).
    pub shifts: Vec<Shift>,
}

/// Does any verse of `bible` fit a *neighbouring* verse of `reference`
/// clearly better than its own (30 points more of its longer words)? Equal
/// verse counts don't prove equal numbering: a verse can be split early in
/// a chapter and merged later. Uses the Bible's mapping to the reference's
/// scheme, so the reference should be a text in the same language. A few
/// cases can be real differences between translations; each needs a look.
pub fn verse_shift(reference: &crate::Resource, bible: &crate::Resource) -> crate::Result<VerseShift> {
    use std::collections::HashMap;

    use crate::text::search_norm;
    type Bag = HashMap<String, i64>;
    let (ks, bs) = (reference.versification()?, bible.versification()?);
    let bags = |r: &crate::Resource, scheme: &str| -> crate::Result<HashMap<String, Bag>> {
        let mut st = r.sql().prepare("SELECT ref, first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND chapter > 0 AND first_pos IS NOT NULL")?;
        let rows: Vec<(String, i64, i64)> = st.query_map([scheme], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?.collect::<std::result::Result<_, _>>()?;
        let mut out = HashMap::new();
        for (v, f, l) in rows {
            let mut bag = Bag::new();
            for w in r.tokens(f, l)?.iter().map(|t| search_norm(&t.text)).filter(|w| w.chars().count() > 3) {
                *bag.entry(w).or_default() += 1;
            }
            out.insert(v, bag);
        }
        Ok(out)
    };
    let (kb, bb) = (bags(reference, &ks)?, bags(bible, &bs)?);
    let size = |x: &Bag| x.values().sum::<i64>();
    let fit = |x: &Bag, y: &Bag| x.iter().map(|(w, n)| n.min(y.get(w).unwrap_or(&0))).sum::<i64>() as f64 / size(x).max(size(y)).max(1) as f64;
    let mut out = VerseShift::default();
    let mut bad: BTreeMap<String, Shift> = BTreeMap::new();
    for (v, bag) in &bb {
        let to = if bs == ks { vec![v.clone()] } else { bible.map_ref(&bs, &ks, v).map(|m| m.into_iter().map(|m| m.ref_).collect()).unwrap_or_default() };
        let Some((own_ref, own)) = to.first().and_then(|t| kb.get(t).map(|x| (t, x))) else {
            out.unmapped += 1;
            continue;
        };
        out.checked += 1;
        let (chapter, n) = own_ref.rsplit_once('.').ok_or_else(|| crate::Error::Invalid(format!("verse reference {own_ref:?} has no verse number")))?;
        let n: i64 = n.parse().map_err(|_| crate::Error::Invalid(format!("verse reference {own_ref:?} has no verse number")))?;
        for d in [-1, 1] {
            let near_ref = format!("{chapter}.{}", n + d);
            if let Some(near) = kb.get(&near_ref)
                && size(bag) >= 4
                && fit(bag, near) > fit(bag, own) + 0.3
            {
                bad.insert(v.clone(), Shift { verse: v.clone(), own: own_ref.clone(), neighbour: near_ref, fit_neighbour: fit(bag, near), fit_own: fit(bag, own) });
            }
        }
    }
    out.shifts = bad.into_values().collect();
    Ok(out)
}

/// What [`strongs_check`] found.
#[derive(Debug, Clone, Default)]
pub struct StrongsCheck {
    /// Verses with Strong's numbers in both Bibles.
    pub compared: usize,
    /// The Bible's distinct numbers in those verses (counted verse by
    /// verse), and how many of them the reference's counterpart has too.
    pub numbers: usize,
    pub found: usize,
    /// Verses with at least 3 numbers, fewer than half of them in the
    /// reference's counterpart, in the Bible's order.
    pub poor: Vec<String>,
    /// Numbers from the other lexicon (Hebrew where the reference's verse
    /// has only Greek ones, or the reverse), and the verses holding them.
    pub other_lexicon: usize,
    pub other_lexicon_verses: Vec<String>,
    /// Numbered words longer than 3 letters, and how many of them the
    /// reference's counterpart has with the same number on the same word.
    /// Only telling when the reference is in the same language.
    pub words: usize,
    pub words_found: usize,
}

/// `H0430`, `h430a` and `strong:H430` are `H430`. `None` for what isn't a
/// Strong's number.
pub fn strongs_key(value: &str) -> Option<String> {
    let s = value.trim();
    let s = s.strip_prefix("strong:").unwrap_or(s);
    let mut chars = s.chars();
    let p = chars.next()?.to_ascii_uppercase();
    if p != 'H' && p != 'G' {
        return None;
    }
    let digits: String = chars.take_while(char::is_ascii_digit).collect();
    let n: u32 = digits.parse().ok().filter(|n| *n > 0)?;
    Some(format!("{p}{n}"))
}

/// Numbers that name the same word in different numbering habits, as one
/// key for comparing: classic Strong's gives inflected forms their own
/// numbers (G5209 "you", accusative plural), lemma-based tagging such as
/// the BSB's uses the dictionary form (G4771); and a numeral such as
/// "45,650" is several number words in one tagging and one number in
/// another, so the number words of each language are one class.
pub fn strongs_family(n: &str) -> &str {
    const FAMILIES: &[(&str, &[&str])] = &[
        // ἐγώ, ἡμεῖς: με, μοι, μου, ἐμέ, ἐμοί, ἐμοῦ, ἡμᾶς, ἡμῖν, ἡμῶν, ἡμεῖς
        ("G1473", &["G3165", "G3427", "G3450", "G1691", "G1698", "G1700", "G2248", "G2254", "G2257", "G2249"]),
        // σύ, ὑμεῖς: σε, σοι, σου, ὑμᾶς, ὑμῖν, ὑμῶν, ὑμεῖς
        ("G4771", &["G4571", "G4671", "G4675", "G5209", "G5213", "G5216", "G5210"]),
        // εἰμί: εἶ, εἴην, εἶναι, εἰσί, ἐσμέν, ἔσομαι, ἐστέ, ἐστί, ἦν, ἦσαν, ὦ, ὤν, ἦμεν, ἤμην, ἦς, ἴσθι
        ("G1510", &["G1488", "G1498", "G1511", "G1526", "G2070", "G2071", "G2075", "G2076", "G2258", "G2468", "G5600", "G5607", "G2250", "G2252", "G2277"]),
        // λέγω and its other tenses: εἶπον, ἐρῶ, ῥέω
        ("G3004", &["G2036", "G2046", "G4483"]),
        // ἄρχω / ἄρχομαι, προλέγω / προερῶ, ὁράω / εἶδον, ἵνα μή
        ("G756", &["G757"]),
        ("G4302", &["G4280"]),
        ("G3708", &["G1492", "G3700"]),
        ("G2443", &["G3363"]),
        // Hebrew number words: one, two … ten, -teen, twenty … ninety, hundred, thousand, ten thousand
        ("H#", &["H259", "H8147", "H7969", "H702", "H2568", "H8337", "H7651", "H8083", "H8672", "H6235", "H6240", "H6242", "H7970", "H705", "H2572", "H8346", "H7657", "H8084", "H8673", "H3967", "H505", "H7239", "H7240", "H8648", "H7243", "H8803"]),
        // Greek number words
        ("G#", &["G1520", "G1417", "G5140", "G5064", "G4002", "G1803", "G2033", "G3638", "G1767", "G1176", "G1427", "G1501", "G5144", "G5062", "G4004", "G1835", "G1440", "G3589", "G1768", "G1540", "G5507", "G3461", "G1367", "G5153", "G5070", "G4000", "G2035", "G1812", "G5145"]),
    ];
    FAMILIES.iter().find(|(_, members)| members.contains(&n)).map_or(n, |(key, _)| key)
}

/// Compare a Bible's Strong's numbers with a reference's, verse by verse:
/// do the numbers in each verse turn up in the same verse of the reference?
/// They name the original words, so any translation can be the reference,
/// in any language. Numbers moved by a verse, wrong numbers and numbers
/// from the other lexicon show up as verses that agree poorly. Numbers
/// moved to a neighbouring *word* show only in [`StrongsCheck::words_found`],
/// with a reference in the same language. A correct Bible typically has
/// about nine in ten of its numbers found, and a few verses in a thousand
/// that agree poorly (translations differ).
pub fn strongs_check(reference: &crate::Resource, bible: &crate::Resource) -> crate::Result<StrongsCheck> {
    use std::collections::{HashMap, HashSet};

    use crate::text::search_norm;
    type Words = Vec<(String, Vec<String>)>;
    if reference.layer("strongs")?.is_none() {
        return Err(crate::Error::Invalid("the reference has no Strong's numbers".into()));
    }
    let mut out = StrongsCheck::default();
    if bible.layer("strongs")?.is_none() {
        return Ok(out);
    }
    let (ks, bs) = (reference.versification()?, bible.versification()?);
    let verses = |r: &crate::Resource, scheme: &str| -> crate::Result<Vec<(String, Words)>> {
        let numbers = r.layer_values("strongs")?;
        let mut st = r.sql().prepare("SELECT ref, first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND chapter > 0 AND first_pos IS NOT NULL ORDER BY first_pos")?;
        let rows: Vec<(String, i64, i64)> = st.query_map([scheme], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?.collect::<std::result::Result<_, _>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for (v, f, l) in rows {
            let words = r
                .tokens(f, l)?
                .iter()
                .map(|t| (search_norm(&t.text), numbers.get(&t.pos).map(|n| n.iter().flat_map(|s| s.split_whitespace()).filter_map(strongs_key).map(|k| strongs_family(&k).to_string()).collect()).unwrap_or_default()))
                .collect();
            out.push((v, words));
        }
        Ok(out)
    };
    let kv: HashMap<String, Words> = verses(reference, &ks)?.into_iter().collect();
    for (v, words) in verses(bible, &bs)? {
        let to = if bs == ks { vec![v.clone()] } else { bible.map_ref(&bs, &ks, &v).map(|m| m.into_iter().map(|m| m.ref_).collect()).unwrap_or_default() };
        let Some(theirs) = to.first().and_then(|t| kv.get(t)) else { continue };
        let mine: HashSet<&String> = words.iter().flat_map(|w| &w.1).collect();
        let their_numbers: HashSet<&String> = theirs.iter().flat_map(|w| &w.1).collect();
        if mine.is_empty() || their_numbers.is_empty() {
            continue;
        }
        out.compared += 1;
        let found = mine.iter().filter(|n| their_numbers.contains(*n)).count();
        out.numbers += mine.len();
        out.found += found;
        if mine.len() >= 3 && found * 2 < mine.len() {
            out.poor.push(v.clone());
        }
        let lexicons: HashSet<&str> = their_numbers.iter().map(|n| &n[..1]).collect();
        let other = mine.iter().filter(|n| !lexicons.contains(&n[..1])).count();
        if other > 0 {
            out.other_lexicon += other;
            out.other_lexicon_verses.push(v.clone());
        }
        let pairs: HashSet<(&String, &String)> = theirs.iter().flat_map(|(w, ns)| ns.iter().map(move |n| (w, n))).collect();
        for (w, ns) in words.iter().filter(|(w, _)| w.chars().count() > 3) {
            for n in ns {
                out.words += 1;
                out.words_found += usize::from(pairs.contains(&(w, n)));
            }
        }
    }
    Ok(out)
}
