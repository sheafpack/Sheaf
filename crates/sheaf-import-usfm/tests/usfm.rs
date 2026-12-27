//! USFM import against small hand-written books: markup, notes, headings,
//! verse ranges, and the versification decision.

use std::path::{Path, PathBuf};

use sheaf_core::Resource;
use sheaf_import_usfm::{Meta, import};

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sheaf-usfm-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn meta() -> Meta {
    Meta {
        id: "test.usfm".into(),
        title: "Test Bible".into(),
        abbreviation: "TB".into(),
        language: "en".into(),
        license_spdx: "CC0-1.0".into(),
        license_notes: None,
        attribution: None,
        permitted_uses: "display,redistribute".into(),
        source: "test".into(),
        revision: "1".into(),
        scheme_slug: "tb".into(),
        ref_map: vec![],
        drop_strongs: None,
    }
}

fn write(d: &Path, name: &str, body: &str) -> PathBuf {
    let p = d.join(name);
    std::fs::write(&p, body).unwrap();
    p
}

/// Obadiah has one chapter of 21 verses in the KJV; Jude one of 25.
fn obadiah(last: u32) -> String {
    let mut s = String::from("\\id OBA Test\n\\h Obadiah\n\\mt1 Obadiah\n\\ip An introduction that is not verse text.\n\\c 1\n\\ms1 BOOK 1\n\\s1 The Vision\\f + \\fr 1:0 \\ft The word for “vision” is “\\+wh חֲזוֹן\\+wh*”.\\f*\n\\rq Isa 1:1\\rq*\n\\p\n");
    s.push_str("\\v 1 The \\w vision|strong=\"H2377\"\\w* of \\w Obadiah|strong=\"H5662\"\\w*.\\f + \\fr 1:1 \\ft Or \\fqa servant of Yahweh\\f*\n");
    s.push_str("\\v 2 \\add Behold,\\add* I made you small.\\x - \\xo 1:2 \\xt Jer 49:15\\x*\n\\q1\n\\v 3 ¶ The pride of your heart.\n");
    s.push_str("\\v 4 Thus says the \\nd Lord\\nd* \\qs Selah\\qs*\n");
    for v in 5..=last {
        s.push_str(&format!("\\v {v} Verse {v}.\n"));
    }
    s
}

#[test]
fn markup_notes_headings_and_kjv_numbering() {
    let d = dir("kjv");
    let files = [
        write(&d, "31-OBA.usfm", &obadiah(21)),
        write(&d, "00-FRT.usfm", "\\id FRT front matter\n\\p Preface.\n"),
        write(
            &d,
            "66-JUD.usfm",
            "\\id JUD\n\\h Jude\n\\toc1 The Letter of Jude\n\\c 1\n\\cd A letter against \\bd false\\bd* teachers.\n\\p\n\\v 1 \\wj “Come,” \\+w said|strong=\"G3004\"\\+w* Jesus.\\wj*\n\\v 2-3 Two verses in one.\n\\v 4 \\zaln-s |x-strong=\"G1\"\\*Aligned\\zaln-e\\* word.\n\\v 5 \\f + \\fr 1:5 \\ft Some manuscripts add verse 5 here.\\f*\n\\v 6 Six.\n",
        ),
    ];
    let mut jude = std::fs::read_to_string(&files[2]).unwrap();
    for v in 7..=25 {
        jude.push_str(&format!("\\v {v} V{v}.\n"));
    }
    std::fs::write(&files[2], jude).unwrap();
    let out = d.join("tb.sheaf");
    let st = import(&files, &meta(), &out).unwrap();
    assert_eq!(st.versification, "bible.kjv");
    assert_eq!((st.books, st.chapters, st.verses), (2, 2, 46));
    assert!(st.skipped_files.is_empty(), "{:?}", st.skipped_files);
    assert_eq!(st.parts, ["FRT"], "front matter is kept as a part of its own");
    assert_eq!(st.intros, 1, "Obadiah's title and introduction");
    assert_eq!(st.unknown_markers.get("zaln-s (milestone)"), Some(&1));

    let r = Resource::open(&out).unwrap();
    assert!(r.validate().unwrap().is_empty());
    let text = |re: &str| r.verse_exact("bible.kjv", re).unwrap().text();
    assert_eq!(text("Obad.1.1"), "The vision of Obadiah.");
    assert_eq!(text("Obad.1.3"), "The pride of your heart.", "the ¶ is a paragraph mark, not a word");
    assert_eq!(text("Jude.1.1"), "“Come,” said Jesus.");
    assert_eq!(text("Jude.1.4"), "Aligned word.", "milestone attributes never become text");
    assert_eq!(text("Jude.1.2"), "Two verses in one.");
    assert!(r.verse_exact("bible.kjv", "Jude.1.3").unwrap().tokens.is_empty(), "the second verse of a range is empty");

    // the title and introduction, before chapter 1, with the book's names
    let intro = r.intro("Obad").unwrap().expect("an introduction");
    assert_eq!(intro.text(), "Obadiah An introduction that is not verse text.");
    assert_eq!(r.token_values("paragraph.before", intro.first_pos).unwrap(), ["mt1"]);
    assert_eq!(r.token_values("book.name.header", intro.first_pos).unwrap(), ["Obadiah"]);
    assert_eq!(r.token_values("paragraph.before", intro.first_pos + 1).unwrap(), ["ip"]);
    assert!(r.intro("Jude").unwrap().is_none());
    // a book with names but no introduction: they are on its first word, as is a chapter's summary
    let j1 = r.verse_exact("bible.kjv", "Jude.1.1").unwrap().first_pos;
    assert_eq!(r.token_values("book.name.long", j1).unwrap(), ["The Letter of Jude"]);
    assert_eq!(r.token_values("chapter.intro", j1).unwrap(), ["A letter against false teachers."]);
    assert_eq!(st.chapter_intros, 1);
    let parts = r.parts().unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!((parts[0].0.as_str(), parts[0].1.text().as_str()), ("FRT", "Preface."));
    assert!(intro.first_pos > parts[0].1.last_pos, "front matter comes first");
    let v1 = r.verse_exact("bible.kjv", "Obad.1.1").unwrap();
    assert!(v1.first_pos > intro.last_pos, "the introduction comes before chapter 1");
    let p = v1.first_pos;
    assert_eq!(r.token_values("heading.before", p).unwrap(), ["BOOK 1", "The Vision"], "the heading's note is not part of its text");
    assert_eq!(r.token_values("heading.footnote", p).unwrap(), ["The word for “vision” is “חֲזוֹן”."], "kept with its heading, a nested style without a space");
    assert_eq!(st.heading_notes, 1);
    assert_eq!(st.skipped_spans.get("rq"), Some(&1), "left-out text is counted");
    assert_eq!(r.token_values("strongs", p + 1).unwrap(), ["H2377"], "zero padding is removed");
    assert_eq!(r.token_values("footnote", p + 3).unwrap(), ["Or servant of Yahweh"], "the note sits on the word before it");
    let v2 = r.verse_exact("bible.kjv", "Obad.1.2").unwrap().first_pos;
    assert_eq!(r.token_values("supplied", v2).unwrap(), ["1"]);
    assert!(r.token_values("supplied", v2 + 1).unwrap().is_empty());
    assert_eq!(r.token_values("crossref", v2 + 4).unwrap(), ["Jer 49:15"]);
    let v4 = r.verse_exact("bible.kjv", "Obad.1.4").unwrap();
    assert_eq!(v4.text(), "Thus says the Lord Selah");
    assert_eq!(r.token_values("style", v4.first_pos + 3).unwrap(), ["nd"], "the divine name keeps its style");
    assert_eq!(r.token_values("style", v4.first_pos + 4).unwrap(), ["qs"]);
    assert!(r.token_values("style", v4.first_pos).unwrap().is_empty());
    let v3 = r.verse_exact("bible.kjv", "Obad.1.3").unwrap().first_pos;
    let pars = r.token_values("paragraph.before", v3).unwrap();
    assert!(pars.contains(&"q1".to_string()) && pars.contains(&"¶".to_string()), "{pars:?}");
    let j1 = r.verse_exact("bible.kjv", "Jude.1.1").unwrap().first_pos;
    assert_eq!(r.token_values("wj", j1).unwrap(), ["1"]);
    assert_eq!(r.token_values("strongs", j1 + 1).unwrap(), ["G3004"], "nested \\+w inside \\wj");
    // the note on empty verse 5 stays in its chapter, on the last word of verse 4
    let j4 = r.verse_exact("bible.kjv", "Jude.1.4").unwrap();
    assert_eq!(r.token_values("footnote", j4.last_pos).unwrap(), ["Some manuscripts add verse 5 here."]);
    assert!(r.token_values("footnote", r.verse_exact("bible.kjv", "Jude.1.6").unwrap().first_pos).unwrap().is_empty());
}

#[test]
fn other_numbering_gets_its_own_scheme_with_partial_mapping() {
    let d = dir("own");
    // Obadiah with an extra verse, Jude as in the KJV, and Tobit
    let mut jude = String::from("\\id JUD\n\\c 1\n");
    for v in 1..=25 {
        jude.push_str(&format!("\\v {v} V{v}.\n"));
    }
    let files = [
        write(&d, "a.usfm", &obadiah(22)),
        write(&d, "b.usfm", &jude),
        write(&d, "c.usfm", "\\id TOB\n\\c 1\n\\v 1 The book of Tobit.\n"),
    ];
    let out = d.join("tb.sheaf");
    let st = import(&files, &meta(), &out).unwrap();
    assert_eq!(st.versification, "bible.tb");
    assert_eq!(st.unmapped_chapters, ["Obad 1", "Tob 1"]);
    assert_eq!(st.mapped_verses, 25);
    let r = Resource::open(&out).unwrap();
    assert_eq!(r.map_ref("bible.tb", "bible.kjv", "Jude.1.3").unwrap()[0].ref_, "Jude.1.3");
    assert!(r.map_ref("bible.tb", "bible.kjv", "Obad.1.2").is_err(), "a chapter that differs is not guessed");
    assert_eq!(r.verse_exact("bible.tb", "Tob.1.1").unwrap().text(), "The book of Tobit.");
}

#[test]
fn one_matching_chapter_is_not_enough_but_explicit_rows_are() {
    let d = dir("rows");
    // Haggai: chapter 1 has the KJV's 15 verses, chapter 2 one too many
    let mut s = String::from("\\id HAG\n");
    for (c, n) in [(1, 15), (2, 24)] {
        s.push_str(&format!("\\c {c}\n"));
        for v in 1..=n {
            s.push_str(&format!("\\v {v} C{c}V{v}.\n"));
        }
    }
    let f = write(&d, "a.usfm", &s);
    let st = import(std::slice::from_ref(&f), &meta(), &d.join("a.sheaf")).unwrap();
    assert_eq!((st.mapped_verses, st.unmapped_chapters.len()), (0, 2), "a lone matching chapter is not mapped");

    let mut m = meta();
    m.ref_map = sheaf_core::bible::parse_ref_map("# comment\nHag.1.1-15\tHag.1.1-15\nHag.2.2-24\tHag.2.1-23\n").unwrap();
    let out = d.join("b.sheaf");
    let st = import(std::slice::from_ref(&f), &m, &out).unwrap();
    assert_eq!((st.mapped_verses, st.unmapped_chapters.len()), (38, 0));
    let r = Resource::open(&out).unwrap();
    assert_eq!(r.map_ref("bible.kjv", "bible.tb", "Hag.2.1").unwrap()[0].ref_, "Hag.2.2");
    assert!(r.map_ref("bible.tb", "bible.kjv", "Hag.2.1").is_err());

    // rows that name verses that don't exist, or uneven ranges, are refused
    m.ref_map = sheaf_core::bible::parse_ref_map("Hag.2.25\tHag.2.23").unwrap();
    assert!(import(std::slice::from_ref(&f), &m, &d.join("c.sheaf")).is_err());
    m.ref_map = sheaf_core::bible::parse_ref_map("Hag.2.24\tHag.2.24").unwrap();
    assert!(import(&[f], &m, &d.join("d.sheaf")).is_err());
    assert!(sheaf_core::bible::parse_ref_map("Hag.1.1-3\tHag.1.1-2").is_err());
}

#[test]
fn strongs_can_be_left_out_with_a_reason() {
    let d = dir("nostrongs");
    let mut m = meta();
    m.drop_strongs = Some("machine-made and wrong".into());
    let out = d.join("a.sheaf");
    let st = import(&[write(&d, "a.usfm", &obadiah(21))], &m, &out).unwrap();
    assert_eq!(st.strongs, 0);
    let r = Resource::open(&out).unwrap();
    assert!(r.layer("strongs").unwrap().is_none());
    assert!(r.meta("text.strongs_note").unwrap().unwrap().contains("machine-made"));
    assert_eq!(r.verse_exact("bible.kjv", "Obad.1.1").unwrap().text(), "The vision of Obadiah.");
}

#[test]
fn bad_input_is_refused() {
    let d = dir("bad");
    let out = d.join("x.sheaf");
    let dup = write(&d, "dup.usfm", "\\id OBA\n\\c 1\n\\v 1 One.\n\\v 1 Again.\n");
    let e = import(std::slice::from_ref(&dup), &meta(), &out).unwrap_err().to_string();
    assert!(e.contains("appears twice") && e.contains("dup.usfm:4"), "{e}");
    let strongs = write(&d, "s.usfm", "\\id OBA\n\\c 1\n\\v 1 \\w One|strong=\"X99\"\\w*.\n");
    assert!(import(&[strongs], &meta(), &d.join("y.sheaf")).unwrap_err().to_string().contains("Strong"));
    let unclosed = write(&d, "u.usfm", "\\id OBA\n\\c 1\n\\v 1 \\f + note without end\n");
    assert!(import(&[unclosed], &meta(), &d.join("z.sheaf")).is_err());
    let none = write(&d, "n.usfm", "\\id FRT\n\\p Front matter only.\n");
    assert!(import(&[none], &meta(), &d.join("w.sheaf")).is_err(), "no Bible books");
    let mut m = meta();
    m.license_spdx = String::new();
    assert!(import(&[dup], &m, &d.join("v.sheaf")).is_err(), "a licence is required");
}

/// `sheaf_core::bible::verse_shift` finds verses whose text belongs to a
/// neighbouring verse, though every verse count matches.
#[test]
fn verse_shift_finds_text_one_verse_off() {
    let d = dir("shift");
    // a different, distinctive sentence for each verse of Jude
    let words = ["apple", "barley", "cedar", "olive", "myrtle", "almond", "fig", "lentil", "hyssop", "willow"];
    let line = |v: usize| format!("{v} Concerning the {a} harvest, the {b} gathering, and the {c} threshing floor.", a = words[v % 10], b = words[(v * 3) % 10], c = words[(v * 7) % 10]);
    let book = |order: &dyn Fn(usize) -> usize| {
        let mut s = String::from("\\id JUD\n\\c 1\n\\p\n");
        for v in 1..=25 {
            s.push_str(&format!("\\v {v} {}\n", line(order(v))));
        }
        s
    };
    let rd = dir("shift-ref");
    let reference = rd.join("ref.sheaf");
    import(&[write(&rd, "jud.usfm", &book(&|v| v))], &meta(), &reference).unwrap();
    // verses 11 and 12 swapped: the counts still match the KJV
    let out = d.join("shifted.sheaf");
    import(&[write(&d, "jud.usfm", &book(&|v| match v { 11 => 12, 12 => 11, v => v }))], &meta(), &out).unwrap();
    let (r, b) = (Resource::open(&reference).unwrap(), Resource::open(&out).unwrap());
    let same = sheaf_core::bible::verse_shift(&r, &r).unwrap();
    assert_eq!((same.checked, same.shifts.len()), (25, 0));
    let found = sheaf_core::bible::verse_shift(&r, &b).unwrap();
    assert_eq!(found.checked, 25);
    let verses: Vec<(&str, &str)> = found.shifts.iter().map(|s| (s.verse.as_str(), s.neighbour.as_str())).collect();
    assert_eq!(verses, [("Jude.1.11", "Jude.1.12"), ("Jude.1.12", "Jude.1.11")]);
    assert!(found.shifts[0].fit_neighbour > found.shifts[0].fit_own + 0.3);
}

/// `sheaf_core::bible::strongs_check` finds numbers moved to another verse
/// or another word, wrong numbers, and numbers from the other lexicon.
#[test]
fn strongs_check_finds_misplaced_numbers() {
    use sheaf_core::bible::{strongs_check, strongs_key};
    assert_eq!(strongs_key("H0430"), Some("H430".into()));
    assert_eq!(strongs_key("g3588a"), Some("G3588".into()));
    assert_eq!(strongs_key("strong:H7225"), Some("H7225".into()));
    assert_eq!(strongs_key("X12"), None);
    assert_eq!(strongs_key("H0"), None);

    // Jude, each verse with four tagged words of its own: verse v's numbers
    // are G(100v + 1..4)
    let words = ["apple", "barley", "cedar", "olive", "myrtle", "almond", "fennel", "lentil", "hyssop", "willow"];
    let book = |number: &dyn Fn(usize, usize) -> String, word_of: &dyn Fn(usize, usize) -> usize| {
        let mut s = String::from("\\id JUD\n\\c 1\n\\p\n");
        for v in 1..=25 {
            s.push_str(&format!("\\v {v}"));
            for i in 1..=4 {
                let w = words[(v + word_of(v, i)) % 10];
                s.push_str(&format!(" \\w {w}|strong=\"{}\"\\w*", number(v, i)));
            }
            s.push_str(" harvest.\n");
        }
        s
    };
    let d = dir("strongs-check");
    let make = |name: &str, usfm: String| {
        let p = d.join(format!("{name}.sheaf"));
        import(&[write(&d, &format!("{name}.usfm"), &usfm)], &meta(), &p).unwrap();
        Resource::open(&p).unwrap()
    };
    let g = |v: usize, i: usize| format!("G{}", 100 * v + i);
    let same = |_: usize, i: usize| i;
    let reference = make("ref", book(&g, &same));

    let c = strongs_check(&reference, &reference).unwrap();
    assert_eq!((c.compared, c.numbers, c.found, c.poor.len(), c.other_lexicon), (25, 100, 100, 0, 0));
    assert_eq!((c.words, c.words_found), (100, 100));

    // the numbers of the verse before: every verse after the first agrees poorly
    let shifted = make("verse", book(&|v, i| g(v.max(2) - 1, i), &same));
    let c = strongs_check(&reference, &shifted).unwrap();
    assert_eq!((c.compared, c.poor.len()), (25, 24));
    assert_eq!(c.poor[0], "Jude.1.2");

    // each number on the next word: verses agree, words don't
    let next_word = make("word", book(&|v, i| g(v, if i == 4 { 1 } else { i + 1 }), &same));
    let c = strongs_check(&reference, &next_word).unwrap();
    assert_eq!((c.found, c.poor.len()), (100, 0));
    assert_eq!(c.words_found, 0);

    // Hebrew numbers in a New Testament book
    let hebrew = make("hebrew", book(&|v, i| if v == 7 { format!("H{}", 100 * v + i) } else { g(v, i) }, &same));
    let c = strongs_check(&reference, &hebrew).unwrap();
    assert_eq!((c.other_lexicon, c.other_lexicon_verses.as_slice(), c.poor.as_slice()), (4, &["Jude.1.7".to_string()][..], &["Jude.1.7".to_string()][..]));

    // the same words in other numbering habits agree: an inflected form's
    // own number (G5209 "you") and the dictionary form's (G4771); a numeral
    // as several number words or as one
    let habits = |v: usize, i: usize| match (v, i) {
        (1, 1) => "G5209".to_string(),
        (2, 1) => "H505".to_string(),
        (2, 2) => "H2568".to_string(),
        (2, 3) => "H3967".to_string(),
        _ => g(v, i),
    };
    let r2 = make("habits-ref", book(&|v, i| match (v, i) {
        (1, 1) => "G4771".to_string(),
        (2, 1..=3) => "H8337".to_string(),
        _ => g(v, i),
    }, &same));
    let c = strongs_check(&r2, &make("habits", book(&habits, &same))).unwrap();
    assert_eq!((c.found, c.poor.len()), (c.numbers, 0), "{c:?}");

    // a Bible without numbers has nothing to compare; a reference without them is an error
    let plain_dir = dir("strongs-plain");
    let plain = plain_dir.join("plain.sheaf");
    let mut m = meta();
    m.drop_strongs = Some("for the test".into());
    import(&[write(&plain_dir, "a.usfm", &book(&g, &same))], &m, &plain).unwrap();
    let plain = Resource::open(&plain).unwrap();
    assert_eq!(strongs_check(&reference, &plain).unwrap().compared, 0);
    assert!(strongs_check(&plain, &reference).unwrap_err().to_string().contains("no Strong's numbers"));
}
