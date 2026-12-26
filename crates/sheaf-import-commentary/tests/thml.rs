//! A small ThML volume laid out like CCEL's Matthew Henry.

use std::path::PathBuf;

use sheaf_core::Resource;
use sheaf_import_commentary::{DictEntry, RunBuilder, thml, write, write_dictionary};

fn volume(tag: &str, section: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sheaf-thml-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("v.xml");
    std::fs::write(
        &f,
        format!(
            r#"<?xml version="1.0"?><ThML><ThML.head><DC.Rights>Public domain.</DC.Rights></ThML.head><ThML.body>
<div1 title="Title Page"><h1>Not imported</h1></div1>
<div1 title="Preface: All"><p>To the reader.</p></div1>
<div1 title="Jude"><div2 title="Introduction"><p>About Jude, &amp;c.</p></div2>
<div2 title="Chapter I"><p>In this chapter.</p>
<scripCom osisRef="{section}"/><div class="Commentary" id="{section}"><h4>Greeting. (<span class="smallcaps">a. d.</span> 66.)</h4>
<p class="passage">1 Jude, the servant 2 Mercy unto you</p><p>See <scripRef osisRef="Bible:Gen.1.1 Bible:Gen.99.1"><i>v.</i> 1</scripRef>.<note n="1">A note.</note> Then</p></div></div2></div1>
<div1 title="Indexes"><p><a>x</a></p></div1></ThML.body></ThML>"#
        ),
    )
    .unwrap();
    f
}

#[test]
fn sections_know_their_passages() {
    let f = volume("ok", "Bible:Jude.1.1-Jude.1.2");
    let (e, st) = thml::read(&[&f], &[]).unwrap();
    let p: Vec<(Option<&str>, &str)> = e.iter().map(|e| (e.passage.as_deref(), e.runs[0].text.as_str())).collect();
    assert_eq!(p, [(None, "To the reader."), (Some("Jude"), "About Jude, &c."), (Some("Jude.1"), "In this chapter."), (Some("Jude.1.1-Jude.1.2"), "Greeting. (")]);
    assert_eq!(st.rights, ["Public domain."]);
    assert_eq!(st.bad_refs.len(), 1, "a reference the KJV lacks gets no link");
    let out = f.with_file_name("o.sheaf");
    let meta: Vec<(String, String)> = [
        ("resource.id", "test.c"), ("resource.version", "1"), ("resource.title", "T"), ("resource.language", "en"), ("license.spdx", "CC0-1.0"),
        ("license.permitted_uses", "display"), ("provenance.source", "t"), ("provenance.converter", "t"),
    ].map(|(a, b)| (a.to_string(), b.to_string())).to_vec();
    let w = write(&e, &meta, "test", &out).unwrap();
    assert_eq!((w.entries, w.footnotes), (4, 1));
    assert_eq!(w.uncovered.len(), 23, "verses 3-25 have no section");
    let r = Resource::open(&out).unwrap();
    let n: i64 = r.sql().query_row("SELECT count(*) FROM sheaf_span_attr s JOIN sheaf_layer l USING (lid) WHERE l.id = 'passage' AND s.value = 'bible.kjv:Jude.1.1-Jude.1.2'", [], |x| x.get(0)).unwrap();
    assert_eq!(n, 1);
    drop(r);
    // words are found inside runs, with and without the full-text index
    for indexed in [false, true] {
        if indexed {
            sheaf_core::build_indexes(&out, &sheaf_core::IndexPlan { search_layers: false, layers: vec![], fts: true }).unwrap();
        }
        let r = Resource::open(&out).unwrap();
        assert_eq!(r.search_words(&["reader"]).unwrap(), ["Preface"], "indexed: {indexed}");
        assert_eq!(r.search_words(&["greeting", "then"]).unwrap(), ["Jude.1.1-Jude.1.2"]);
        assert!(r.search_words(&["greet"]).unwrap().is_empty(), "whole words only");
    }
}

#[test]
fn run_words_are_split_at_dashes() {
    assert_eq!(sheaf_core::text::run_words("The effect—the heaven--and only-begotten/son, &c."), ["the", "effect", "the", "heaven", "and", "onlybegotten", "son", "c"]);
}

#[test]
fn a_section_that_names_another_chapter_needs_a_correction() {
    let f = volume("bad", "Bible:Gen.1.1-Gen.1.2");
    let e = thml::read(&[&f], &[]).unwrap_err().to_string();
    assert!(e.contains("names another chapter"), "{e}");
    let fix = [("Jude.1. Gen.1.1-Gen.1.2".to_string(), "Jude.1.1-Jude.1.2".to_string())];
    assert_eq!(thml::read(&[&f], &fix).unwrap().0[3].passage.as_deref(), Some("Jude.1.1-Jude.1.2"));
    let f = volume("range", "Bible:Jude.1.1-Jude.1.4");
    assert!(thml::read(&[&f], &[]).unwrap_err().to_string().contains("quotes verses 1-2"), "the label must agree with the quoted text");
    let f = volume("unused", "Bible:Jude.1.1-Jude.1.2");
    assert!(thml::read(&[&f], &fix).is_err(), "a correction that isn't needed is reported");
}

#[test]
fn one_section_per_verse() {
    let f = volume("verses", "Bible:Jude.1.1-Jude.1.2").with_file_name("w.xml");
    let vol = |marker: &str| {
        format!(
            r#"<ThML><ThML.head/><ThML.body><div1 title="THE GENERAL EPISTLE OF JUDE"><div2 title="Jude 1"><h2>JUDE - Chapter 1</h2>
<div3 title="Jude 1:3"><h3>JUDE - Chapter 1 - Verse 3</h3><scripCom osisRef="Bible:{marker}"/><p>Verse 3. <i>Beloved.</i></p></div3></div2></div1></ThML.body></ThML>"#
        )
    };
    std::fs::write(&f, vol("Jude.1.3")).unwrap();
    let (e, st) = thml::read(&[&f], &[]).unwrap();
    assert_eq!((e.len(), st.sections), (1, 1));
    assert_eq!((e[0].passage.as_deref(), e[0].runs[0].text.as_str()), (Some("Jude.1.3"), "Verse 3."), "the repeated title is left out");
    std::fs::write(&f, vol("Jude.1.4")).unwrap();
    assert!(thml::read(&[&f], &[]).is_err(), "title and marker must agree");
    std::fs::write(&f, vol("Jude.1.3")).unwrap();
    let (e, st) = thml::read(&[&f], &[("Jude.1.3".into(), "-".into())]).unwrap();
    assert_eq!((e.len(), st.left_out), (0, vec!["Jude.1.3".to_string()]));
}

#[test]
fn dictionary_entries_and_links() {
    let f = volume("dict", "Bible:Jude.1.1-Jude.1.2");
    let entry = |h: &str, refs: &[&str]| {
        let mut b = RunBuilder::default();
        b.text("See ", &[], &[], None);
        b.text("there", &[], &refs.iter().map(|r| r.to_string()).collect::<Vec<_>>(), None);
        DictEntry { headword: h.into(), runs: b.take() }
    };
    let e = [entry("Aaron", &["entry:Moses", "Exod.4.14"]), entry("Moses", &["entry:Nobody"]), entry("Moses", &[]), DictEntry { headword: "Empty".into(), runs: vec![] }];
    let meta: Vec<(String, String)> = [
        ("resource.id", "test.d"), ("resource.version", "1"), ("resource.title", "T"), ("resource.language", "en"), ("license.spdx", "CC0-1.0"),
        ("license.permitted_uses", "display"), ("provenance.source", "t"), ("provenance.converter", "t"),
    ].map(|(a, b)| (a.to_string(), b.to_string())).to_vec();
    let out = f.with_file_name("d.sheaf");
    let w = write_dictionary(&e, &meta, "test", &out).unwrap();
    assert_eq!((w.entries, w.refs, w.dead_links), (3, 2, 1));
    let r = Resource::open(&out).unwrap();
    let col = |sql: &str| -> Vec<String> { r.sql().prepare(sql).unwrap().query_map([], |x| x.get(0)).unwrap().collect::<Result<_, _>>().unwrap() };
    assert_eq!(col("SELECT ref FROM sheaf_verse ORDER BY verse"), ["AARON", "MOSES", "MOSES~2"]);
    assert_eq!(col("SELECT value FROM sheaf_span_attr s JOIN sheaf_layer l USING (lid) WHERE l.id = 'ref' ORDER BY s.id"), ["dictionary.test:MOSES", "bible.kjv:Exod.4.14"]);
    assert_eq!(col("SELECT value FROM sheaf_span_attr s JOIN sheaf_layer l USING (lid) WHERE l.id = 'headword' ORDER BY s.id"), ["Aaron", "Moses", "Moses"]);
}

#[test]
fn page_breaks_and_tables() {
    let d = std::env::temp_dir().join(format!("sheaf-thml-pages-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("v.xml");
    std::fs::write(
        &f,
        r#"<?xml version="1.0"?><ThML><ThML.head><DC.Rights>Public domain.</DC.Rights></ThML.head><ThML.body>
<div1 title="Title Page"><pb n="i"/><h1>Not imported</h1></div1>
<div1 title="Jude"><div2 title="Introduction"><pb n="1" id="Jude.i-Page_1"/><p>About Jude.</p>
<table border="0"><tr><td colspan="1" rowspan="1">Name</td><td colspan="2">Meaning</td></tr><tr><td>Jude</td><td/><td>praise<pb n="2"/> him</td></tr></table>
<p>After.</p></div2></div1></ThML.body></ThML>"#,
    )
    .unwrap();
    let (e, st) = thml::read(&[&f], &[]).unwrap();
    assert_eq!((st.tables, st.pages), (1, 2), "the title page's page is left with it");
    let runs = &e[0].runs;
    let run = |t: &str| runs.iter().find(|r| r.text.starts_with(t)).unwrap_or_else(|| panic!("{t}"));
    assert_eq!(run("About").pages, ["1"]);
    assert_eq!(run("him").pages, ["2"]);
    assert!(run("Name").cell.as_ref().unwrap().row);
    assert_eq!(run("Meaning").cell.as_ref().unwrap().span.as_deref(), Some("2"));
    assert_eq!(run("praise").cell.as_ref().unwrap().empty_before, 1);
    assert_eq!(run("After").table, None);
    assert!(run("Jude").table.is_some());
}
