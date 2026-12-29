//! The Creeds.json collection (github.com/NonlinearFruit/Creeds.json):
//! creeds, confessions and catechisms with their Scripture proofs as OSIS
//! references.
//!
//! The collection is not licensed as a whole, and its documents say "Public
//! Domain" even where the translation is a modern, copyrighted one. So only
//! documents checked here are imported ([`CHECKED`]), each with the reason it
//! is public domain; any other is refused. Every field is named: an unknown
//! one fails the import (D44), as do a proof mark without its proof, a proof
//! no mark uses, text that differs between the plain and the marked copy,
//! and a reference that isn't in the KJV's numbering.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use sheaf_import_commentary::{NoteBuilder, RunBuilder, Section};

use crate::{ALL_USES, Doc, Error, Naming, Result, bad, proof_note};

/// Documents checked to be public domain: (title, year, why).
pub const CHECKED: &[(&str, &str, &str)] = &[
    ("Westminster Confession of Faith", "1647", "The Westminster Assembly's own English text of 1646–1647, with the Scripture proofs it added in 1647."),
    ("Westminster Larger Catechism", "1647", "The Westminster Assembly's own English text of 1647, with its Scripture proofs of 1648."),
    ("Westminster Shorter Catechism", "1647", "The Westminster Assembly's own English text of 1647."),
];

/// Marks the source repeats, each checked against the document: (title,
/// question or section, proof number). Both marks get that proof.
const REPEATED_MARKS: &[(&str, &str, u32)] = &[
    // "with all other saving graces;[5] and to enable them unto all holy obedience,[5]"
    ("Westminster Larger Catechism", "32", 5),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
struct File {
    metadata: Metadata,
    data: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
struct Metadata {
    title: String,
    alternative_titles: Vec<String>,
    year: String,
    authors: Vec<String>,
    location: Option<String>,
    original_language: Option<String>,
    origin_story: Option<String>,
    source_url: String,
    source_attribution: String,
    creed_format: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
struct Chapter {
    chapter: String,
    title: String,
    sections: Vec<Paragraph>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
struct Paragraph {
    section: String,
    content: String,
    content_with_proofs: Option<String>,
    proofs: Option<Vec<Proof>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
struct Question {
    number: u32,
    question: String,
    answer: String,
    answer_with_proofs: Option<String>,
    proofs: Option<Vec<Proof>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
struct Proof {
    id: u32,
    references: Vec<String>,
}

/// Text split at its proof marks `[n]`: (text before the mark, the mark).
/// The last piece has no mark.
fn marks(s: &str) -> Result<Vec<(String, Option<u32>)>> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(at) = rest.find('[') {
        let end = rest[at..].find(']').map(|e| at + e).ok_or_else(|| Error::Invalid(format!("an unclosed [ in {s:?}")))?;
        let n: u32 = rest[at + 1..end].parse().map_err(|_| Error::Invalid(format!("{:?} is not a proof mark", &rest[at..=end])))?;
        out.push((rest[..at].to_string(), Some(n)));
        rest = &rest[end + 1..];
    }
    out.push((rest.to_string(), None));
    Ok(out)
}

/// One run of white space, so the plain and marked copies compare.
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Add text with its proofs as footnotes on the text before each mark.
/// `what` names the place for errors (`32`, `1.6`).
/// A text as Creeds.json gives it: plain, and marked with its proofs.
struct Proofed<'a> {
    plain: &'a str,
    marked: Option<&'a str>,
    proofs: Option<&'a [Proof]>,
}

fn with_proofs(b: &mut RunBuilder, title: &str, what: &str, t: Proofed<'_>, block: Option<&'static str>, report: &mut BTreeMap<String, usize>) -> Result<()> {
    let Proofed { plain, marked, proofs } = t;
    let (Some(marked), Some(proofs)) = (marked, proofs) else {
        if marked.is_some() || proofs.is_some() {
            return bad(format!("{title} {what}: proofs without marks, or marks without proofs"));
        }
        b.text(plain, &[], &[], block);
        return Ok(());
    };
    let pieces = marks(marked)?;
    let unmarked: String = pieces.iter().map(|p| p.0.as_str()).collect();
    if squash(&unmarked) != squash(plain) {
        return bad(format!("{title} {what}: the text with proofs differs from the text without them"));
    }
    let mut by_id: BTreeMap<u32, &Proof> = BTreeMap::new();
    for p in proofs {
        if by_id.insert(p.id, p).is_some() {
            return bad(format!("{title} {what}: two proofs numbered {}", p.id));
        }
    }
    let mut used: BTreeMap<u32, usize> = BTreeMap::new();
    for (text, mark) in &pieces {
        b.text(text, &[], &[], block);
        let Some(n) = mark else { continue };
        let p = by_id.get(n).ok_or_else(|| Error::Invalid(format!("{title} {what}: mark [{n}] has no proof")))?;
        let times = used.entry(*n).or_default();
        *times += 1;
        if *times == 2 {
            if !REPEATED_MARKS.contains(&(title, what, *n)) {
                return bad(format!("{title} {what}: mark [{n}] is used twice"));
            }
            *report.entry("proof marks repeated in the source (both kept)".into()).or_default() += 1;
        }
        let refs: Vec<String> = p.references.iter().flat_map(|r| r.split(',')).map(|r| r.trim().to_string()).collect();
        let note = proof_note(&refs).map_err(|e| Error::Invalid(format!("{title} {what}, proof {n}: {e}")))?;
        b.footnote_marked(NoteBuilder::linked(&note));
        *report.entry("proofs".into()).or_default() += 1;
        *report.entry("references".into()).or_default() += refs.len();
    }
    if let Some(n) = by_id.keys().find(|n| !used.contains_key(n)) {
        return bad(format!("{title} {what}: proof {n} has no mark"));
    }
    Ok(())
}

/// Read a Creeds.json document. Only [`CHECKED`] documents are taken.
pub fn read(path: &Path, naming: &Naming) -> Result<Doc> {
    let text = std::fs::read_to_string(path)?;
    let f: File = serde_json::from_str(&text).map_err(|e| Error::Json(path.display().to_string(), e))?;
    let m = &f.metadata;
    let Some((_, _, why)) = CHECKED.iter().find(|(t, y, _)| *t == m.title && *y == m.year) else {
        return bad(format!("{:?} ({}) hasn't been checked to be public domain; Creeds.json labels modern translations \"Public Domain\" too", m.title, m.year));
    };
    if m.source_attribution != "Public Domain" {
        return bad(format!("{:?} says its source is {:?}", m.title, m.source_attribution));
    }
    let mut report: BTreeMap<String, usize> = BTreeMap::new();
    let mut sections = Vec::new();
    let title = m.title.as_str();
    match m.creed_format.as_str() {
        "Confession" => {
            let chapters: Vec<Chapter> = serde_json::from_value(f.data).map_err(|e| Error::Json(path.display().to_string(), e))?;
            for (i, c) in chapters.iter().enumerate() {
                if c.chapter != (i + 1).to_string() {
                    return bad(format!("{title}: chapter {:?} follows chapter {i}", c.chapter));
                }
                let mut b = RunBuilder::default();
                b.brk("par");
                b.text(&format!("Chapter {}", c.chapter), &[], &[], Some("heading"));
                b.brk("line");
                b.text(&c.title, &[], &[], Some("heading"));
                for (j, p) in c.sections.iter().enumerate() {
                    if p.section != (j + 1).to_string() {
                        return bad(format!("{title} {}: section {:?} follows section {j}", c.chapter, p.section));
                    }
                    let what = format!("{}.{}", c.chapter, p.section);
                    b.brk("par");
                    b.begin_span("article", &what);
                    b.text(&format!("{}.", p.section), &["b"], &[], None);
                    b.text(" ", &[], &[], None);
                    with_proofs(&mut b, title, &what, Proofed { plain: &p.content, marked: p.content_with_proofs.as_deref(), proofs: p.proofs.as_deref() }, None, &mut report)?;
                    b.end_span("article");
                    *report.entry("paragraphs".into()).or_default() += 1;
                }
                sections.push(Section { title: format!("{}. {}", c.chapter, c.title), depth: 0, runs: b.take(), article: Some(c.chapter.clone()), ..Default::default() });
            }
            report.insert("chapters".into(), chapters.len());
        }
        "Catechism" => {
            let qs: Vec<Question> = serde_json::from_value(f.data).map_err(|e| Error::Json(path.display().to_string(), e))?;
            for (i, q) in qs.iter().enumerate() {
                if q.number as usize != i + 1 {
                    return bad(format!("{title}: question {} follows question {i}", q.number));
                }
                let n = q.number.to_string();
                let mut b = RunBuilder::default();
                b.brk("par");
                b.text(&format!("{n}. {}", q.question.trim()), &[], &[], Some("question"));
                b.brk("par");
                with_proofs(&mut b, title, &n, Proofed { plain: &q.answer, marked: q.answer_with_proofs.as_deref(), proofs: q.proofs.as_deref() }, Some("answer"), &mut report)?;
                sections.push(Section { title: format!("{n}. {}", q.question.trim()), depth: 0, runs: b.take(), article: Some(n), ..Default::default() });
            }
            report.insert("questions".into(), qs.len());
        }
        other => return bad(format!("{title}: the {other:?} layout isn't read yet")),
    }
    let source = format!("https://github.com/NonlinearFruit/Creeds.json/blob/{}/creeds/{}", naming.revision, path.file_name().and_then(|n| n.to_str()).unwrap_or_default());
    let mut meta: Vec<(String, String)> = vec![
        ("resource.id".into(), naming.id.clone()),
        ("resource.version".into(), naming.revision.clone()),
        ("resource.title".into(), naming.title.clone().unwrap_or_else(|| m.title.clone())),
        ("resource.abbreviation".into(), naming.abbrev.clone()),
        ("resource.language".into(), "en".into()),
        ("license.spdx".into(), "LicenseRef-public-domain".into()),
        ("license.permitted_uses".into(), ALL_USES.into()),
        (
            "license.notes".into(),
            if report.contains_key("proofs") {
                format!("{why} Its arrangement and proof references come from Creeds.json (NonlinearFruit/Creeds.json), whose own work is under the Unlicense; the text is taken from the printing at {}.", m.source_url)
            } else {
                // (the Assembly's proofs were printed later, and Creeds.json leaves them out)
                format!("{why} Its arrangement comes from Creeds.json (NonlinearFruit/Creeds.json), whose own work is under the Unlicense; the text is taken from the printing at {}. Creeds.json gives it without Scripture proofs, so this copy has none.", m.source_url)
            },
        ),
        ("provenance.source".into(), m.source_url.clone()),
        ("provenance.text_source".into(), source),
        ("provenance.revision".into(), naming.revision.clone()),
        ("provenance.converter".into(), concat!("sheaf-import-confessions ", env!("CARGO_PKG_VERSION")).into()),
        ("book.published".into(), m.year.clone()),
    ];
    if !m.authors.is_empty() {
        meta.push(("book.author".into(), m.authors.join("; ")));
    }
    let mut desc = Vec::new();
    match m.alternative_titles.as_slice() {
        [] => {}
        [t] => desc.push(format!("Also called {t}.")),
        ts => desc.push(format!("Also called {}.", ts.join("; "))),
    }
    if let Some(s) = m.origin_story.as_deref().filter(|s| !s.trim().is_empty()) {
        desc.push(s.trim().to_string());
    }
    if let Some(l) = &m.location {
        desc.push(format!("Written in {l}{}.", m.original_language.as_deref().map(|o| format!(", in {o}")).unwrap_or_default()));
    }
    if !desc.is_empty() {
        meta.push(("book.description".into(), desc.join(" ")));
    }
    Ok(Doc { sections, layers: vec![], meta, report: report.into_iter().collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const META: &str = r#""Metadata": {"Title": "Westminster Confession of Faith", "AlternativeTitles": ["The humble advice"], "Year": "1647", "Authors": ["Westminster Assembly"], "Location": "London, England", "OriginalLanguage": "English", "OriginStory": "", "SourceUrl": "https://archive.org/details/x", "SourceAttribution": "Public Domain", "CreedFormat": "Confession"}"#;

    fn doc(dir: &Path, name: &str, data: &str, meta: &str) -> Result<Doc> {
        let p = dir.join(name);
        std::fs::write(&p, format!("{{{meta}, \"Data\": {data}}}")).unwrap();
        read(&p, &Naming { id: "t.wcf".into(), title: None, abbrev: "WCF".into(), revision: "abc".into() })
    }

    #[test]
    fn proofs_become_footnotes_and_parts_articles() {
        let dir = std::env::temp_dir().join(format!("sheaf-creeds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ok = r#"[{"Chapter": "1", "Title": "Of the Holy Scripture", "Sections": [
            {"Section": "1", "Content": "Although the light of nature; yet not.", "ContentWithProofs": "Although the light of nature;[1] yet not.[2]",
             "Proofs": [{"Id": 2, "References": ["1Cor.1.21,1Cor.2.13-1Cor.2.14"]}, {"Id": 1, "References": ["Ps.19.1-Ps.19.3"]}]},
            {"Section": "2", "Content": "Under the name.", "ContentWithProofs": null, "Proofs": null}]}]"#;
        let d = doc(&dir, "ok.json", ok, META).unwrap();
        let out = dir.join("wcf.sheaf");
        let w = d.write("wcf", &out).unwrap();
        assert_eq!((w.entries, w.footnotes), (1, 2));
        let r = sheaf_core::Resource::open(&out).unwrap();
        let notes: Vec<String> = r.sql().prepare("SELECT d.value FROM sheaf_token_data d JOIN sheaf_layer l USING (lid) WHERE l.id = 'footnote' ORDER BY d.pos").unwrap().query_map([], |x| x.get(0)).unwrap().map(|x| x.unwrap()).collect();
        assert_eq!(notes, ["Psalm 19:1–3", "1 Corinthians 1:21; 1 Corinthians 2:13–14"]);
        let arts: Vec<String> = r.sql().prepare("SELECT s.value FROM sheaf_span_attr s JOIN sheaf_layer l USING (lid) WHERE l.id = 'article' ORDER BY s.first_pos, s.last_pos DESC").unwrap().query_map([], |x| x.get(0)).unwrap().map(|x| x.unwrap()).collect();
        assert_eq!(arts, ["1", "1.1", "1.2"]);
        drop(r);

        let bad = |name: &str, data: &str| doc(&dir, name, data, META).map(|_| ()).unwrap_err().to_string();
        let one = |content: &str, proofs: &str| format!(r#"[{{"Chapter": "1", "Title": "T", "Sections": [{{"Section": "1", "Content": "A b.", "ContentWithProofs": "{content}", "Proofs": {proofs}}}]}}]"#);
        assert!(bad("nomark.json", &one("A b.[1]", "[]")).contains("has no proof"));
        assert!(bad("unused.json", &one("A b.", r#"[{"Id": 1, "References": ["Gen.1.1"]}]"#)).contains("no mark"));
        assert!(bad("differs.json", &one("A c.[1]", r#"[{"Id": 1, "References": ["Gen.1.1"]}]"#)).contains("differs"));
        assert!(bad("twice.json", &one("A[1] b.[1]", r#"[{"Id": 1, "References": ["Gen.1.1"]}]"#)).contains("twice"));
        assert!(bad("verse.json", &one("A b.[1]", r#"[{"Id": 1, "References": ["Gen.1.99"]}]"#)).contains("KJV"));
        assert!(bad("field.json", r#"[{"Chapter": "1", "Title": "T", "Sections": [], "Extra": 1}]"#).contains("unknown field"));
        let other = META.replace("Westminster Confession of Faith", "Heidelberg Catechism");
        assert!(doc(&dir, "other.json", ok, &other).map(|_| ()).unwrap_err().to_string().contains("hasn't been checked"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
