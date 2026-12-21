//! Lexicon import on small samples in the real file formats.

use std::path::PathBuf;

use sheaf_core::Resource;
use sheaf_import_stepbible::lexicon::{LexiconSource, import_lexicon};

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sheaf-lex-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const HEADER: &str = "header line\n\neStrong\tdStrong\tuStrong\tWord\tTransliteration\tMorph\tGloss\tMeaning\n";

#[test]
fn greek_entries_formatting_and_references() {
    let d = dir("g");
    let f = d.join("TBESG - sample.txt");
    std::fs::write(
        &f,
        format!(
            "{HEADER}G0026\tG0026 =\tG0026\tἀγάπη\tagapē\tG:N-F\tlove\t<b>ἀγάπη</b>, -ης <BR />__1. <b>love</b>, <ref='Jhn.13.35'>Jhn.13:35;</ref> LXX <ref='Psa.88.12'>Ps 88:12</ref>, <ref='Sir.1.1'>Sir 1:1</ref>, <ref='Xyz.1.1'>Xyz 1:1</ref>.\n\
G2264\tG2264G =\tG2264G\tἩρώδης\tHērōdēs\tN:N-M-P\tHerod\tHerod the Great\n"
        ),
    )
    .unwrap();
    let out = d.join("tbesg.sheaf");
    let st = import_lexicon(&LexiconSource { tbes: &f, revision: "test", hebrew_strongs: None }, &out).unwrap();
    assert_eq!(st.entries, 2);
    assert_eq!(st.refs, 3, "Sirach is a known (deuterocanonical) book");
    assert_eq!(st.unresolved_refs, ["Xyz.1.1"], "unknown books: kept as text, never linked");
    let r = Resource::open(&out).unwrap();
    assert!(r.validate().unwrap().is_empty());
    assert_eq!(r.meta("resource.profile").unwrap().as_deref(), Some("lexicon"));
    let v = r.verse_exact("lexicon.strongs", "G26").unwrap();
    assert_eq!(v.text(), "ἀγάπη, -ης 1. love, Jhn.13:35; LXX Ps 88:12, Sir 1:1, Xyz 1:1.");
    let lemma = r.token_values("lemma", v.first_pos).unwrap();
    assert_eq!(lemma, ["ἀγάπη"]);
    // the NT ref is in NA28 numbering, the LXX one says so
    let jn = v.tokens.iter().find(|t| t.text == "Jhn.13:35;").unwrap();
    assert_eq!(r.token_values("ref", jn.pos).unwrap(), ["bible.na28:John.13.35"]);
    let ps = v.tokens.iter().find(|t| t.text == "88:12").unwrap();
    assert_eq!(r.token_values("ref", ps.pos).unwrap(), ["bible.lxx:Ps.88.12"]);
    let one = v.tokens.iter().find(|t| t.text == "1.").unwrap();
    assert_eq!(r.token_values("break.before", one.pos).unwrap(), ["indent"]);
    assert!(r.verse_exact("lexicon.strongs", "G2264G").is_ok());
}

#[test]
fn hebrew_uses_oshb_definitions_never_tbesh_meanings() {
    let d = dir("h");
    let f = d.join("TBESH - sample.txt");
    std::fs::write(
        &f,
        format!("{HEADER}H1254a\tH1254A =\tH1254A\tבָּרָא\tba.ra\tH:V\tto create\tTBESH-ONLY-DEFINITION shaped, created\nH9001\tH9001 =\tH9001\tוְ\tve\tH:Conj\tand\tTBESH-ONLY-DEFINITION and\n"),
    )
    .unwrap();
    let x = d.join("HebrewStrong.xml");
    std::fs::write(
        &x,
        r#"<?xml version="1.0" encoding="utf-8"?>
<lexicon xmlns="http://openscriptures.github.com/morphhb/namespace">
  <entry id="H1254"><w pos="v" xlit="bârâʼ" xml:lang="heb">בָּרָא</w>
    <source>a primitive root; compare <w src="H1262">1262</w>;</source>
    <meaning>(absolutely) to <def>create</def> &amp; make</meaning>
    <usage>choose, create (creator).</usage></entry>
</lexicon>"#,
    )
    .unwrap();
    // TBESH without the OSHB definitions is refused rather than imported with TBESH's own
    assert!(import_lexicon(&LexiconSource { tbes: &f, revision: "t", hebrew_strongs: None }, &d.join("refused.sheaf")).is_err());
    let out = d.join("tbesh.sheaf");
    let st = import_lexicon(&LexiconSource { tbes: &f, revision: "t", hebrew_strongs: Some((&x, "x")) }, &out).unwrap();
    assert_eq!((st.entries, st.gloss_only), (2, 1));
    let r = Resource::open(&out).unwrap();
    assert!(r.validate().unwrap().is_empty());
    let bara = r.verse_exact("lexicon.strongs", "H1254A").unwrap().text();
    assert_eq!(bara, "(absolutely) to create & makeKJV usage: choose, create (creator).Origin: a primitive root; compare H1262;");
    // an entry with no Strong's definition carries its gloss, never TBESH's text
    assert_eq!(r.verse_exact("lexicon.strongs", "H9001").unwrap().text(), "and");
    let all: String = r.sql().query_row("SELECT group_concat(text, ' ') FROM sheaf_token", [], |row| row.get(0)).unwrap();
    assert!(!all.contains("TBESH-ONLY"), "TBESH meanings must not be imported");
    assert!(r.meta("license.notes").unwrap().unwrap().contains("NOT included"));
}
