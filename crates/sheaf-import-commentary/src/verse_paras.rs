//! A commentary read as a book ([`crate::thml_book`]) whose chapters are
//! divided by the verse numbers that open their paragraphs, as McGarvey's
//! *Commentary on Acts* prints them: `III. 1–10. Thus far…`, then `11–15.`,
//! `16.`, `5, 6.` (SPEC.md §12).
//!
//! A section titled as a chapter (`Acts III`: the given title, then the
//! chapter in Roman numerals) is cut into entries, one at each paragraph
//! whose first words are verse numbers. Text before the first one (the
//! chapter's printed heading) opens the first entry, and the numbers stay in
//! the text as printed. Every other section is an entry without a passage
//! (title pages, the introduction).
//!
//! Strict: the chapters must come in order, each once; a chapter's first
//! numbers must carry its Roman numeral and every later one must not; the
//! verses must be the KJV's and go forward (an entry may begin on the verse
//! the one before ends on, which some printings do with a verse they divide).
//! Verses no entry covers, and entries that begin on the verse before them
//! ends on, are reported.

use crate::{Entry, Error, Result, Run, Section, check_passage};

#[derive(Debug, Default)]
pub struct Stats {
    pub chapters: usize,
    /// Entries at verses, and entries without a passage.
    pub verses: usize,
    pub front: usize,
    /// Entries that begin on the verse the one before ends on: `Acts.9.19`.
    pub shared: Vec<String>,
    /// Verses no entry covers: `Acts.3.4`.
    pub uncovered: Vec<String>,
}

/// A Roman numeral's value (`I` … `CL`), in capitals, written the usual way.
fn roman(s: &str) -> Option<u32> {
    let val = |c| match c {
        'I' => Some(1),
        'V' => Some(5),
        'X' => Some(10),
        'L' => Some(50),
        'C' => Some(100),
        _ => None,
    };
    let v: Vec<u32> = s.chars().map(val).collect::<Option<_>>()?;
    let mut n = 0;
    for (i, &x) in v.iter().enumerate() {
        if v.get(i + 1).is_some_and(|&y| y > x) { n -= x as i64 } else { n += x as i64 }
    }
    let n = u32::try_from(n).ok().filter(|&n| n > 0)?;
    (to_roman(n) == s).then_some(n)
}

fn to_roman(mut n: u32) -> String {
    let mut s = String::new();
    for (v, r) in [(100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

/// The verse numbers opening a paragraph's first run: the chapter's Roman
/// numeral if printed (`III.` or `I:`), the verses (`1–10.` → 1, 10;
/// `5, 6.` → 5, 6) and the words they are printed as. `None` if the text
/// doesn't open so.
fn marker(text: &str) -> Option<(Option<u32>, Vec<u32>, String)> {
    let mut words = text.split(' ').peekable();
    let mut chapter = None;
    let mut printed = Vec::new();
    let first = *words.peek()?;
    if let Some(r) = first.strip_suffix('.').or_else(|| first.strip_suffix(':'))
        && let Some(c) = roman(r)
    {
        chapter = Some(c);
        printed.push(first);
        words.next();
    }
    // the numbers: `N.`, `N–N.`, `N,` … `N.`
    let mut nums = Vec::new();
    for w in words {
        printed.push(w);
        let (body, last) = match w.strip_suffix('.') {
            Some(b) => (b, true),
            None => (w.strip_suffix(',')?, false),
        };
        let mut parts = body.split(['–', '-']);
        let a = parts.next()?;
        let b = parts.next();
        if parts.next().is_some() {
            return None;
        }
        for p in std::iter::once(a).chain(b) {
            if p.is_empty() || !p.bytes().all(|c| c.is_ascii_digit()) || p.len() > 3 {
                return None;
            }
            nums.push(p.parse().ok()?);
        }
        if b.is_some() && !last {
            return None;
        }
        if last {
            return Some((chapter, nums, printed.join(" ")));
        }
    }
    None
}

/// The passages of a chapter's verses `nums` (in printed order, ranges as
/// their two ends): one range where they run on, else each.
fn passages(book: &str, c: u32, nums: &[u32], text: &str) -> Result<Vec<String>> {
    let bad = || Error::Invalid(format!("{book} {c}: {text:?}: verses out of order"));
    if nums.windows(2).any(|w| w[1] <= w[0]) {
        return Err(bad());
    }
    let v = |n: u32| format!("{book}.{c}.{n}");
    let range = text.split(' ').any(|w| w.contains(['–', '-']));
    let on = nums.windows(2).all(|w| w[1] == w[0] + 1);
    let out = if nums.len() == 1 {
        vec![v(nums[0])]
    } else if range && nums.len() == 2 || on {
        vec![format!("{}-{}", v(nums[0]), v(*nums.last().expect("two")))]
    } else if range {
        return Err(Error::Invalid(format!("{book} {c}: {text:?}: a range in a list")));
    } else {
        nums.iter().map(|&n| v(n)).collect()
    };
    for p in &out {
        check_passage(p).map_err(|e| Error::Invalid(format!("{book} {c}: {text:?}: {e}")))?;
    }
    Ok(out)
}

/// Cut the chapters of `book` (OSIS, e.g. `Acts`), the sections titled
/// `title` and a Roman numeral, into entries. Returns the entries and each
/// one's passages after its first (for [`crate::write_passages`]).
pub fn split(sections: &[Section], book: &str, title: &str) -> Result<(Vec<Entry>, Vec<Vec<String>>, Stats)> {
    let bi = sheaf_refs::book_index(book).ok_or_else(|| Error::Invalid(format!("{book:?} is not an OSIS book")))?;
    let kjv = sheaf_refs::v11n::KJV;
    let chapters = kjv.chapters(&sheaf_refs::BOOKS[bi]).ok_or_else(|| Error::Invalid(format!("{book}: not in the KJV")))?.len() as u32;
    let mut st = Stats::default();
    let mut entries = Vec::new();
    let mut also = Vec::new();
    let mut seen = 0u32;
    for s in sections {
        let c = s.title.strip_prefix(title).and_then(|r| r.strip_prefix(' ')).and_then(|r| roman(r.trim_end_matches('.')));
        let Some(c) = c else {
            if seen > 0 && seen < chapters {
                return Err(Error::Invalid(format!("{:?} comes between the chapters", s.title)));
            }
            entries.push(Entry { passage: None, label: s.title.clone(), runs: s.runs.clone() });
            also.push(Vec::new());
            st.front += 1;
            continue;
        };
        if c != seen + 1 || c > chapters {
            return Err(Error::Invalid(format!("{:?}: chapter {c} after chapter {seen}", s.title)));
        }
        seen = c;
        st.chapters += 1;
        let last = kjv.verses(&sheaf_refs::BOOKS[bi], c).expect("a chapter of the book");
        // entries begun in this chapter: (first passage, more, runs)
        let mut here: Vec<(Vec<String>, Vec<Run>)> = Vec::new();
        let mut before: Vec<Run> = Vec::new();
        let mut upto = 0u32;
        let mut covered = vec![false; last as usize + 1];
        for r in &s.runs {
            let m = if r.break_before == Some("par") && r.block.is_none() && r.table.is_none() { marker(&r.text) } else { None };
            if let Some((roman_c, nums, printed)) = m {
                match (here.is_empty(), roman_c) {
                    (true, Some(x)) if x == c => {}
                    (true, _) => return Err(Error::Invalid(format!("{book} {c}: the first verses, {printed:?}, don't print the chapter"))),
                    (false, Some(_)) => return Err(Error::Invalid(format!("{book} {c}: {printed:?}: a chapter's numeral after its first verses"))),
                    (false, None) => {}
                }
                if let Some(b) = before.iter().find(|b| b.block != Some("heading")) {
                    return Err(Error::Invalid(format!("{book} {c}: text before the first verses: {:?}", b.text.chars().take(40).collect::<String>())));
                }
                let first = nums[0];
                if first < upto {
                    return Err(Error::Invalid(format!("{book} {c}: {printed:?} goes back to verse {first} after verse {upto}")));
                }
                if first == upto {
                    st.shared.push(format!("{book}.{c}.{first}"));
                }
                let ps = passages(book, c, &nums, &printed)?;
                let end = *nums.last().expect("numbers");
                if end > last {
                    return Err(Error::Invalid(format!("{book} {c}: {printed:?}: the KJV's chapter has {last} verses")));
                }
                let is_range = ps.len() == 1 && ps[0].contains('-');
                for n in nums.iter().copied() {
                    covered[n as usize] = true;
                }
                if is_range {
                    for n in first..=end {
                        covered[n as usize] = true;
                    }
                }
                upto = end;
                here.push((ps, Vec::new()));
            }
            match here.last_mut() {
                Some((_, runs)) => runs.push(r.clone()),
                None => before.push(r.clone()),
            }
        }
        if here.is_empty() {
            return Err(Error::Invalid(format!("{book} {c}: no verses")));
        }
        here[0].1.splice(0..0, before);
        for n in 1..=last {
            if !covered[n as usize] {
                st.uncovered.push(format!("{book}.{c}.{n}"));
            }
        }
        for (mut ps, runs) in here {
            let first = ps.remove(0);
            entries.push(Entry { passage: Some(first), label: String::new(), runs });
            also.push(ps);
            st.verses += 1;
        }
    }
    if seen != chapters {
        return Err(Error::Invalid(format!("{book}: chapters 1 to {seen} of {chapters}")));
    }
    Ok((entries, also, st))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, brk: Option<&'static str>, block: Option<&'static str>) -> Run {
        Run { text: text.into(), break_before: brk, block, ..Run::default() }
    }

    #[test]
    fn markers() {
        let m = marker;
        assert_eq!(m("III. 1–10. Thus far"), Some((Some(3), vec![1, 10], "III. 1–10.".into())));
        assert_eq!(m("I: 1, 2. A"), Some((Some(1), vec![1, 2], "I: 1, 2.".into())));
        assert_eq!(m("11–15. The"), Some((None, vec![11, 15], "11–15.".into())));
        assert_eq!(m("16."), Some((None, vec![16], "16.".into())));
        assert_eq!(m("5, 6, 7. Then"), Some((None, vec![5, 6, 7], "5, 6, 7.".into())));
        for no in ["2d. From", "(1) “Now", "In 1872. x", "III. Then", "1,2 x", "1–2–3. x", "1–2, 4. x"] {
            assert_eq!(marker(no), None, "{no}");
        }
        assert_eq!((roman("XXVIII"), roman("IIII"), roman("IC"), roman("")), (Some(28), None, None, None));
    }

    fn chapter(title: &str, runs: Vec<Run>) -> Section {
        Section { title: title.into(), runs, ..Section::default() }
    }

    #[test]
    fn splits_chapters() {
        let ch1 = vec![
            run("Acts I", Some("par"), Some("heading")),
            run("I: 1, 2. A", Some("par"), None),
            run("NARRATIVE", None, None),
            run("More on it.", Some("par"), None),
            run("3–25. On.", Some("par"), None),
            run("25, 26. Last.", Some("par"), None),
        ];
        let mut sections = vec![chapter("Introduction", vec![run("Intro.", Some("par"), None)]), chapter("Acts I", ch1)];
        for c in 2..=28 {
            sections.push(chapter(&format!("Acts {}", to_roman(c)), vec![run(&format!("{}. 1–2. x", to_roman(c)), Some("par"), None)]));
        }
        let (e, also, st) = split(&sections, "Acts", "Acts").unwrap();
        assert_eq!((e[0].passage.as_deref(), e[0].label.as_str()), (None, "Introduction"));
        assert_eq!(e[1].passage.as_deref(), Some("Acts.1.1-Acts.1.2"));
        assert_eq!(e[1].runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["Acts I", "I: 1, 2. A", "NARRATIVE", "More on it."]);
        assert_eq!((e[2].passage.as_deref(), e[3].passage.as_deref()), (Some("Acts.1.3-Acts.1.25"), Some("Acts.1.25-Acts.1.26")));
        assert!(also.iter().all(Vec::is_empty));
        assert_eq!((st.chapters, st.verses, st.front), (28, 30, 1));
        assert_eq!(st.shared, ["Acts.1.25"]);
        let acts = &sheaf_refs::BOOKS[sheaf_refs::book_index("Acts").unwrap()];
        let left: u32 = (2..=28).map(|c| sheaf_refs::v11n::KJV.verses(acts, c).unwrap() - 2).sum();
        assert_eq!((st.uncovered.len(), st.uncovered[0].as_str()), (left as usize, "Acts.2.3"));
    }

    #[test]
    fn what_doesnt_fit_fails() {
        let one = |runs: Vec<Run>| split(&[chapter("Acts I", runs)], "Acts", "Acts").unwrap_err().to_string();
        assert!(one(vec![run("1, 2. x", Some("par"), None)]).contains("don't print the chapter"));
        assert!(one(vec![run("II. 1. x", Some("par"), None)]).contains("don't print the chapter"));
        assert!(one(vec![run("I. 3. x", Some("par"), None), run("2. y", Some("par"), None)]).contains("goes back"));
        assert!(one(vec![run("I. 3. x", Some("par"), None), run("I. 4. y", Some("par"), None)]).contains("numeral after"));
        assert!(one(vec![run("I. 27. x", Some("par"), None)]).contains("KJV"));
        assert!(one(vec![run("Loose.", Some("par"), None)]).contains("no verses"));
        assert!(one(vec![run("Loose.", Some("par"), None), run("I. 1. x", Some("par"), None)]).contains("text before the first verses"));
        assert!(one(vec![run("I. 1–2, 4. x", Some("par"), None)]).contains("no verses"));
        assert!(one(vec![run("I. 1. x", Some("par"), None)]).contains("chapters 1 to 1 of 28"));
        let e = split(&[chapter("Acts II", vec![run("II. 1. x", Some("par"), None)])], "Acts", "Acts").unwrap_err().to_string();
        assert!(e.contains("chapter 2 after chapter 0"), "{e}");
    }
}
