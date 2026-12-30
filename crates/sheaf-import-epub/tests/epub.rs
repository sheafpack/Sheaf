//! Whole conversions of small EPUBs made here.

use std::io::Write;
use std::path::{Path, PathBuf};

use sheaf_import_epub::{Error, Licence, Naming, Options};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sheaf-epub-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn epub(dir: &Path, files: &[(&str, &str)]) -> PathBuf {
    epub_with(dir, files, &[])
}

/// An EPUB with binary files too (pictures).
fn epub_with(dir: &Path, files: &[(&str, &str)], binary: &[(&str, &[u8])]) -> PathBuf {
    let p = dir.join("book.epub");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("mimetype", o).unwrap();
    z.write_all(b"application/epub+zip").unwrap();
    z.start_file("META-INF/container.xml", o).unwrap();
    z.write_all(br#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#).unwrap();
    for (name, body) in files {
        z.start_file(*name, o).unwrap();
        z.write_all(body.as_bytes()).unwrap();
    }
    for (name, body) in binary {
        z.start_file(*name, o).unwrap();
        z.write_all(body).unwrap();
    }
    z.finish().unwrap();
    p
}

const OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">https://example.org/ebooks/a-writer/sermons</dc:identifier>
    <dc:title id="t">Sermons on Hope</dc:title>
    <meta property="title-type" refines='#t'>main</meta>
    <dc:creator id="a">A. Writer</dc:creator>
    <dc:contributor id="tr">B. Translator</dc:contributor>
    <meta property="role" refines='#tr' scheme="marc:relators">trl</meta>
    <dc:language>en-GB</dc:language>
    <dc:rights>Public domain.</dc:rights>
    <dc:description>&lt;p&gt;Two &lt;i&gt;sermons&lt;/i&gt;.&lt;/p&gt;</dc:description>
    <meta property="dcterms:modified">2024-01-02T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="title" href="text/title.xhtml" media-type="application/xhtml+xml"/>
    <item id="s1" href="text/one.xhtml" media-type="application/xhtml+xml"/>
    <item id="s2" href="text/two.xhtml" media-type="application/xhtml+xml"/>
    <item id="notes" href="text/notes.xhtml" media-type="application/xhtml+xml"/>
    <item id="img" href="images/a.png" media-type="image/png"/>
  </manifest>
  <spine><itemref idref="title"/><itemref idref="s1"/><itemref idref="s2"/><itemref idref="notes"/></spine>
</package>"#;

const NAV: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head><body>
<nav epub:type="toc"><h2>Contents</h2><ol>
  <li><a href="text/title.xhtml">Titlepage</a></li>
  <li><span>Part I</span><ol>
    <li><a href="text/one.xhtml">The First Sermon</a></li>
    <li><a href="text/one.xhtml#second-half">Its Application</a></li>
  </ol></li>
  <li><a href="text/two.xhtml">The Second Sermon</a></li>
  <li><a href="text/notes.xhtml">Endnotes</a></li>
</ol></nav>
<nav epub:type="landmarks"><ol><li><a href="text/one.xhtml">Start</a></li></ol></nav>
</body></html>"#;

fn page(body: &str) -> String {
    format!(r#"<?xml version="1.0" encoding="utf-8"?><!DOCTYPE html><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>x</title><style>p {{ color: red }}</style></head><body>{body}</body></html>"#)
}

fn files() -> Vec<(&'static str, String)> {
    vec![
        ("OEBPS/content.opf", OPF.to_string()),
        ("OEBPS/nav.xhtml", NAV.to_string()),
        ("OEBPS/text/title.xhtml", page(r#"<section epub:type="titlepage"><img src="../images/a.png" alt="Sermons on Hope"/></section>"#)),
        (
            "OEBPS/text/one.xhtml",
            page(
                r#"<section id="one"><h2 epub:type="title">The First Sermon</h2>
<p>Hope comes by hearing (Rom. x. 17)<a href="notes.xhtml#note-1" id="noteref-1" epub:type="noteref">1</a> and <i>waits</i>&#160;on God; see <a href="two.xhtml#two">the next sermon</a> and <a href="https://example.org/">a web page</a>.<span epub:type="pagebreak" id="page-12" title="12">12</span></p>
<blockquote epub:type="z3998:poem"><p><span>The Lord is my light,</span><br/><span class="i1">whom then shall I fear?</span></p></blockquote>
<blockquote><p>A quotation.</p></blockquote>
<p id="second-half">Therefore, brethren, Psalm 27 and John 3:16, 18.</p>
<div id="drop-me"><p>Printer’s advertisement.</p></div></section>"#,
            ),
        ),
        ("OEBPS/text/two.xhtml", page(r#"<section id="two"><h2>The Second Sermon</h2><p>Faith<a href="notes.xhtml#note-2" epub:type="noteref">2</a> is the substance.</p><p><span class="smcap">The Lord</span> reigns.</p></section>"#)),
        (
            "OEBPS/text/notes.xhtml",
            page(r#"<section epub:type="endnotes"><h2>Endnotes</h2><ol><li id="note-1"><p>Romans 10:17. <a href="one.xhtml#noteref-1" epub:type="backlink">↩</a></p></li><li id="note-2"><p>Hebrews 11:1.</p><p>A second paragraph.</p></li></ol></section>"#),
        ),
    ]
}

fn make(name: &str, edit: impl Fn(&mut Vec<(&'static str, String)>)) -> (PathBuf, PathBuf) {
    let d = tmp(name);
    let mut f = files();
    edit(&mut f);
    let refs: Vec<(&str, &str)> = f.iter().map(|(a, b)| (*a, b.as_str())).collect();
    (epub(&d, &refs), d)
}

fn pd() -> Licence {
    Licence { spdx: "LicenseRef-public-domain".into(), permitted_uses: "display,redistribute".into(), notes: None, attribution: None }
}

#[test]
fn a_book_with_parts_notes_poetry_and_scripture() {
    let (p, d) = make("full", |_| {});
    let b = sheaf_import_epub::read(&p, &Options { skip_ids: vec!["drop-me".into()], ..Options::default() }).unwrap();
    let titles: Vec<(usize, &str)> = b.sections.iter().map(|s| (s.depth, s.title.as_str())).collect();
    // the title page (an image) and the endnotes (now in the text) are left out
    assert_eq!(titles, [(0, "Part I"), (1, "The First Sermon"), (1, "Its Application"), (0, "The Second Sermon")]);
    assert_eq!(b.stats.empty_sections, ["Titlepage", "Endnotes"]);
    assert_eq!(b.stats.notes, 2);
    assert_eq!(b.stats.images, 0);
    assert_eq!(b.stats.furniture_pictures, 1, "the drawn title page");
    assert_eq!(b.meta.authors, ["A. Writer"]);
    assert_eq!(b.meta.translators, ["B. Translator"]);
    assert_eq!(b.meta.description.as_deref(), Some("Two sermons."));

    let first = &b.sections[1].runs;
    let text: Vec<&str> = first.iter().map(|r| r.text.as_str()).collect();
    let all = text.join(" ");
    assert!(!all.contains("12"), "page numbers are left out: {all}");
    assert!(!all.contains("1 and"), "note numbers are left out: {all}");
    assert!(!all.contains("color"), "styles are left out");
    let rom = first.iter().find(|r| r.text == "Rom. x. 17").expect("the reference is its own run");
    assert_eq!(rom.refs, ["Rom.10.17"]);
    let noted = first.iter().find(|r| !r.footnotes.is_empty()).unwrap();
    assert_eq!(noted.footnotes, ["Romans 10:17."]);
    assert!(first.iter().any(|r| r.text == "waits" && r.styles == ["i"]));
    let link = first.iter().find(|r| r.text == "the next sermon").unwrap();
    assert_eq!(link.refs, ["section:3"]);
    let web = first.iter().find(|r| r.text.contains("a web page")).unwrap();
    assert!(web.refs.is_empty());
    let poem: Vec<(&str, Option<&str>)> = first.iter().filter(|r| r.block == Some("verse")).map(|r| (r.text.as_str(), r.break_before)).collect();
    assert_eq!(poem, [("The Lord is my light,", Some("par")), ("whom then shall I fear?", Some("line"))]);
    assert!(first.iter().any(|r| r.text == "A quotation." && r.block == Some("quote")));
    assert!(first.iter().any(|r| r.text == "The First Sermon" && r.block == Some("heading")));

    let second = &b.sections[2].runs;
    assert!(second[0].text.starts_with("Therefore"));
    let refs: Vec<&str> = second.iter().flat_map(|r| r.refs.iter().map(String::as_str)).collect();
    assert_eq!(refs, ["Ps.27", "John.3.16", "John.3.18"]);
    assert!(!second.iter().any(|r| r.text.contains("advertisement")), "skipped by id");

    let two = &b.sections[3].runs;
    assert_eq!(two.iter().find(|r| !r.footnotes.is_empty()).unwrap().footnotes, ["Hebrews 11:1. A second paragraph."]);
    assert!(two.iter().any(|r| r.text == "The Lord" && r.styles == ["sc"]));

    // written and read back
    let out = d.join("book.sheaf");
    let naming = Naming { abbrev: Some("Hope".into()), ..Naming::default() };
    let w = sheaf_import_epub::write(&b, &pd(), &naming, &out).unwrap();
    assert_eq!(w.entries, 4);
    let r = sheaf_core::Resource::open(&out).unwrap();
    assert!(r.validate().unwrap().is_empty());
    assert_eq!(r.meta("resource.profile").unwrap().as_deref(), Some("book"));
    assert_eq!(r.meta("resource.id").unwrap().as_deref(), Some("org.example.a-writer.sermons"));
    assert_eq!(r.meta("resource.language").unwrap().as_deref(), Some("en"));
    assert_eq!(r.meta("book.translator").unwrap().as_deref(), Some("B. Translator"));
    assert_eq!(r.versification().unwrap(), "book.sermons");
    let keys: Vec<String> = r.sql().prepare("SELECT ref FROM sheaf_verse ORDER BY verse").unwrap().query_map([], |x| x.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(keys, ["1", "1.1", "1.2", "2"]);
    // the part has no text of its own: its title is its heading
    let part: String = r.sql().query_row("SELECT t.text FROM sheaf_verse v JOIN sheaf_token t ON t.pos = v.first_pos WHERE v.ref = '1'", [], |x| x.get(0)).unwrap();
    assert_eq!(part, "Part I");
    let link: String = r
        .sql()
        .query_row("SELECT s.value FROM sheaf_span_attr s JOIN sheaf_layer l USING (lid) JOIN sheaf_token t ON t.pos = s.first_pos WHERE l.id = 'ref' AND t.text = 'the next sermon'", [], |x| x.get(0))
        .unwrap();
    assert_eq!(link, "book.sermons:2");
}

#[test]
fn locked_books_are_refused() {
    let (p, _) = make("drm", |f| {
        f.push((
            "META-INF/encryption.xml",
            r#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#"><enc:EncryptedData><enc:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes128-cbc"/><enc:CipherData><enc:CipherReference URI="OEBPS/text/one.xhtml"/></enc:CipherData></enc:EncryptedData></encryption>"#.into(),
        ))
    });
    assert!(matches!(sheaf_import_epub::read(&p, &Options::default()), Err(Error::Locked)));
    // obfuscated fonts are not DRM
    let (p, _) = make("fonts", |f| {
        f.push((
            "META-INF/encryption.xml",
            r#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#"><enc:EncryptedData><enc:EncryptionMethod Algorithm="http://www.idpf.org/2008/embedding"/></enc:EncryptedData></encryption>"#.into(),
        ))
    });
    assert!(sheaf_import_epub::read(&p, &Options::default()).is_ok());
}

#[test]
fn epub2_contents_and_loud_failures() {
    let ncx = r#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><navMap>
<navPoint id="a"><navLabel><text>The First Sermon</text></navLabel><content src="text/one.xhtml"/>
  <navPoint id="b"><navLabel><text>Its Application</text></navLabel><content src="text/one.xhtml#second-half"/></navPoint></navPoint>
<navPoint id="c"><navLabel><text>The Second Sermon</text></navLabel><content src="text/two.xhtml"/></navPoint>
</navMap></ncx>"#;
    let (p, _) = make("ncx", |f| {
        let opf = OPF.replace(r#"<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>"#, r#"<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>"#).replace("<spine>", r#"<spine toc="ncx">"#);
        f[0].1 = opf;
        f.push(("OEBPS/toc.ncx", ncx.into()));
    });
    let b = sheaf_import_epub::read(&p, &Options::default()).unwrap();
    let titles: Vec<(usize, &str)> = b.sections.iter().map(|s| (s.depth, s.title.as_str())).collect();
    // the title page's text comes before the contents: it has none, and is left out
    assert_eq!(titles, [(0, "The First Sermon"), (1, "Its Application"), (0, "The Second Sermon")]);

    // a contents entry pointing at an id that isn't there
    let (p, _) = make("missing", |f| f[1].1 = NAV.replace("#second-half", "#nowhere"));
    let e = sheaf_import_epub::read(&p, &Options::default()).unwrap_err().to_string();
    assert!(e.contains("Its Application"), "{e}");
    // not a zip
    let d = tmp("notzip");
    std::fs::write(d.join("x.epub"), "hello").unwrap();
    assert!(sheaf_import_epub::read(&d.join("x.epub"), &Options::default()).is_err());
}

#[test]
fn gutenberg_notes_pages_and_licence() {
    let (p, _d) = make("gutenberg", |f| {
        f[3].1 = page(
            r#"<h2>The First Sermon</h2>
<p>Faith<a href="notes.xhtml#f1" id="r1" class="pginternal">[1]</a> works.</p>
<p>Hope<a href="notes.xhtml#link2note-2" id="link2noteref-2"><small>2</small></a> waits<span class="tei tei-pb" id="page047">[pg 047]</span> long.</p>
<p>Love<a href="notes.xhtml#note_3" id="noteref_3"><span class="tei tei-noteref">3</span></a> is patient.</p>
<p id="second-half">Love <a id="Page_3"></a>never fails, and <a id="mid"></a>abides.</p>"#,
        );
        f[4].1 = page(r#"<h2>The Second Sermon</h2><p class="index">Love, <a href="one.xhtml#Page_3">3</a>; abiding, <a href="one.xhtml#mid">4</a></p>"#);
        f[5].1 = page(
            r#"<p><strong>Footnotes:</strong></p>
<p><a href="one.xhtml#r1" id="f1">[1]</a> Edwards’s note.</p>
<p><a id="link2note-2"><!-- Note --></a></p>
<p class="foot">2 (<a href="one.xhtml#link2noteref-2">return</a>)<br/> Whiston’s note.</p>
<dl><dt class="tei tei-notelabel"><a href="one.xhtml#noteref_3" id="note_3">3.</a></dt><dd class="tei tei-notetext">Gen. i. 1.</dd></dl>
<footer class="pg-boilerplate" id="pg-footer"><h2>THE FULL LICENSE</h2><p>Licence text.</p></footer>"#,
        );
    });
    let b = sheaf_import_epub::read(&p, &Options::default()).unwrap();
    let text = |i: usize| b.sections[i].runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(" ");
    let notes: Vec<&str> = b.sections.iter().flat_map(|s| s.runs.iter()).flat_map(|r| r.footnotes.iter().map(String::as_str)).collect();
    // a label in the note's paragraph, an anchor before it, and a TEI list of notes
    assert_eq!(notes, ["Edwards’s note.", "Whiston’s note.", "Gen. i. 1."]);
    let first = text(1);
    assert!(!first.contains("pg 047") && !first.contains('[') && !first.contains('3'), "labels and page numbers are left out: {first}");
    // index entries lead to pages and places, not notes: the text stays
    assert!(text(2).contains("never fails") && text(2).contains("abides"), "{}", text(2));
    let all: String = (0..b.sections.len()).map(text).collect();
    assert!(!all.contains("Licence text") && !all.contains("Whiston"), "{all}");
    // the page number is kept as one, on the word that begins the page
    let long = b.sections[1].runs.iter().find(|r| r.text.starts_with("long")).unwrap();
    assert_eq!(long.pages, ["047"]);
    assert_eq!(b.stats.pages, 1);
}

/// A real 2×3 PNG.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 3, 8, 2, 0, 0, 0, 54, 136, 73, 214, 0, 0, 0, 16, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 0, 68,
    12, 40, 20, 0, 68, 208, 5, 251, 164, 207, 222, 128, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

#[test]
fn pictures_captions_drop_caps_and_the_cover() {
    let d = tmp("pictures");
    let opf = OPF
        .replace(r#"<item id="img" href="images/a.png" media-type="image/png"/>"#, r#"<item id="img" href="images/a.png" media-type="image/png"/><item id="cov" href="images/cover.png" media-type="image/png" properties="cover-image"/>"#);
    let one = page(
        r#"<section id="one"><h2 epub:type="title">The First Sermon</h2>
<div class="figcenter"><img src="../images/map.png" alt="map"/><p class="caption">The land of Canaan.</p></div>
<div class="ddropcapbox"><img alt="G" class="idropcap" src="../images/g.png"/></div><p>reat numbers of persons.</p>
<p>A picture alone: <img src="../images/map.png" alt="The same map"/> and on.</p>
<p id="second-half">A note<a href="notes.xhtml#note-1" epub:type="noteref">1</a>.</p>
<a href="large.xhtml" title="linked image"><img src="../images/small.png" alt="A small copy"/></a>
</section>"#,
    );
    let files = [
        ("OEBPS/content.opf", opf.as_str()),
        ("OEBPS/nav.xhtml", NAV),
        ("OEBPS/text/title.xhtml", &page(r#"<section epub:type="titlepage"><img src="../images/a.png" alt=""/></section>"#)),
        ("OEBPS/text/one.xhtml", &one),
        ("OEBPS/text/two.xhtml", &page(r#"<section id="two"><h2>The Second Sermon</h2><p>Faith.</p></section>"#)),
        ("OEBPS/text/notes.xhtml", &page(r#"<section epub:type="endnotes"><h2>Endnotes</h2><ol><li id="note-1"><p>See this: <img src="../images/a.png" alt="A drawing"/></p></li></ol></section>"#)),
        ("OEBPS/text/large.xhtml", &page(r#"<div><img src="../images/large.png" alt="" class="x-ebookmaker-wrapper"/></div>"#)),
    ];
    let binary: Vec<(&str, &[u8])> = ["a", "map", "g", "small", "large", "cover"].iter().map(|n| (Box::leak(format!("OEBPS/images/{n}.png").into_boxed_str()) as &str, PNG)).collect();
    let p = epub_with(&d, &files, &binary);
    let b = sheaf_import_epub::read(&p, &Options::default()).unwrap();
    let ids: Vec<&str> = b.pictures.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["map", "small", "cover"], "one picture each, the larger copy in the small one's place");
    assert_eq!(b.cover.as_deref(), Some("cover"));
    assert_eq!((b.stats.pictures, b.stats.initials, b.stats.initials_restored, b.stats.pictures_in_notes, b.stats.furniture_pictures), (3, 1, 1, 1, 1));
    let runs: Vec<(&str, Option<&str>)> = b.sections.iter().flat_map(|s| &s.runs).map(|r| (r.text.as_str(), r.figure.as_deref())).collect();
    assert!(runs.contains(&("The land of Canaan.", Some("map"))), "a figure's caption: {runs:?}");
    assert!(runs.contains(&("The same map", Some("map"))), "a picture alone gets its alt text");
    assert!(runs.iter().any(|r| r.0.starts_with("Great numbers")), "the drop cap's letter is put back: {runs:?}");
    let notes: Vec<&String> = b.sections.iter().flat_map(|s| &s.runs).flat_map(|r| &r.footnotes).collect();
    assert!(notes.iter().any(|n| n.contains("[Picture: A drawing]")), "{notes:?}");
    let out = d.join("book.sheaf");
    sheaf_import_epub::write(&b, &pd(), &Naming::default(), &out).unwrap();
    let r = sheaf_core::Resource::open(&out).unwrap();
    assert_eq!(r.meta("resource.cover").unwrap().as_deref(), Some("cover"));
    assert_eq!(r.media("map").unwrap().unwrap().data, PNG);
    assert!(r.validate().unwrap().is_empty());
}

#[test]
fn list_numbers_and_what_is_left_out_are_counted() {
    let (p, _) = make("lists", |f| {
        f[3].1 = page(
            r#"<section id="one"><h2>The First Sermon</h2>
<p>To others, it is thus discovered:</p>
<ol class="inline"><li><p>By a confession of faith.</p></li><li><p>By a life answerable.</p></li></ol>
<ol start="3" type="a"><li>Third, lettered.</li><li value="9"><p>Ninth.</p></li></ol>
<ul><li><p>Not numbered.</p></li></ul>
<p>An area <math alttext="\pi r^2"><mi>π</mi></math> and <math><mi>x</mi></math>.</p>
<audio src="a.mp3"/><video src="v.mp4"/><p id="second-half">Therefore.</p></section>"#,
        );
    });
    let b = sheaf_import_epub::read(&p, &Options::default()).unwrap();
    let all: String = b.sections.iter().flat_map(|s| s.runs.iter().map(|r| r.text.clone())).collect::<Vec<_>>().join(" ");
    for want in ["1. By a confession of faith.", "2. By a life answerable.", "c. Third, lettered.", "i. Ninth."] {
        assert!(all.contains(want), "{want:?} in {all}");
    }
    assert!(all.contains("Ninth. Not numbered."), "an unordered list has no numbers: {all}");
    assert!(all.contains(r"\pi r^2"), "a formula's text form is kept: {all}");
    assert_eq!(b.stats.list_numbers, 5, "and the endnotes list, whose notes no link places now");
    assert_eq!(b.stats.formulas, 1);
    let left: Vec<(&str, usize)> = b.stats.left_out.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(left, [("<audio>", 1), ("<video>", 1), ("a formula (MathML) without a text form", 1)]);
}

#[test]
fn styles_and_transcribers_corrections() {
    let (p, _) = make("styles", |f| {
        f[3].1 = page(
            r#"<section id="one"><h2>A Letter</h2>
<p>It is not yo<sup>r</sup> mind; H<sub>2</sub>O; <u>under</u>, <s>struck</s>; the <ins title="Transcriber's Note: original reads 'Vallie's'">valleys</ins> below.</p><p id="second-half">Therefore.</p></section>"#,
        );
    });
    let b = sheaf_import_epub::read(&p, &Options::default()).unwrap();
    let runs: Vec<_> = b.sections.iter().flat_map(|s| s.runs.iter()).collect();
    let styled = |t: &str| runs.iter().find(|r| r.text.trim() == t).map(|r| r.styles.clone()).unwrap_or_else(|| panic!("no run {t:?}"));
    assert_eq!((styled("r"), styled("2"), styled("under"), styled("struck")), (vec!["sup"], vec!["sub"], vec!["u"], vec!["strike"]));
    let corrected = runs.iter().find(|r| r.text.contains("valleys")).unwrap();
    assert_eq!(corrected.footnotes, ["Transcriber's Note: original reads 'Vallie's'"], "the original reading is kept");
    assert_eq!(b.stats.corrections, 1);
}

#[test]
fn tables_and_page_numbers() {
    let (p, d) = make("tables", |f| {
        f[3].1 = page(
            r#"<section id="one"><h2>The First Sermon</h2>
<p>The kings, <span epub:type="pagebreak" id="page-xii" title="xii"/>in order:</p>
<table><caption>The Kings of Judah</caption>
<thead><tr><th>King</th><th>Years</th></tr></thead>
<tbody><tr><td>Asa</td><td>41</td></tr>
<tr><td></td><td>Jehoshaphat, <i>twenty-five</i></td></tr>
<tr><td colspan="2">All <span class="pagenum"><a id="Page_13">[Pg 13]</a></span>good<span class="x-ebookmaker-pageno" title="[14]" id="pgepubid00002"><a id="Page_14" title="[14]"></a></span> kings.</td></tr>
<tr><td rowspan="2"><p>Two</p><p>paragraphs</p></td><td><table><tr><td>inner</td><td>table</td></tr></table></td></tr></tbody></table>
<p id="second-half">After the table.</p></section>"#,
        );
    });
    let b = sheaf_import_epub::read(&p, &Options::default()).unwrap();
    assert_eq!((b.stats.tables, b.stats.pages), (1, 3));
    let runs = &b.sections[1].runs;
    let run = |t: &str| runs.iter().find(|r| r.text.starts_with(t)).unwrap_or_else(|| panic!("{t}"));
    assert_eq!(run("in order").pages, ["xii"]);
    assert_eq!(run("The Kings").table, None, "the caption is outside the table");
    assert!(run("King").cell.as_ref().unwrap().row && run("King").cell_head);
    assert!(!run("Years").cell.as_ref().unwrap().row && run("Years").cell_head);
    assert!(!run("Asa").cell_head && run("Asa").table.is_some());
    let j = run("Jehoshaphat").cell.clone().unwrap();
    assert!(j.row && j.empty_before == 1, "an empty first cell: {j:?}");
    assert_eq!(run("twenty-five").cell, None);
    assert_eq!(run("All").cell.as_ref().unwrap().span.as_deref(), Some("2"));
    assert_eq!(run("good").pages, ["13"]);
    assert_eq!(run("kings.").pages, ["14"], "Gutenberg's newer page marks");
    assert_eq!(run("Two").cell.as_ref().unwrap().span.as_deref(), Some("1x2"));
    assert_eq!(run("paragraphs").break_before, Some("par"), "a paragraph in a cell");
    assert_eq!(run("table").break_before, Some("line"), "a table in a cell: a line for each of its cells");
    // the next section, where the contents point
    assert!(b.sections[2].runs.iter().all(|r| r.table.is_none()));

    let out = d.join("book.sheaf");
    sheaf_import_epub::write(&b, &pd(), &Naming::default(), &out).unwrap();
    let r = sheaf_core::Resource::open(&out).unwrap();
    assert!(r.validate().unwrap().is_empty());
    let pos = |t: &str| -> i64 { r.sql().query_row("SELECT pos FROM sheaf_token WHERE text = ?1", [t], |x| x.get(0)).unwrap() };
    assert_eq!(r.token_values("break.before", pos("King")).unwrap(), ["row"]);
    assert_eq!(r.token_values("break.before", pos("Years")).unwrap(), ["cell"]);
    assert_eq!(r.token_values("break.before", pos("Jehoshaphat,")).unwrap(), ["row", "cell"]);
    assert_eq!(r.token_values("cell.span", pos("All")).unwrap(), ["2"]);
    assert_eq!(r.token_values("page.before", pos("good")).unwrap(), ["13"]);
    let span = |layer: &str, t: &str| -> Option<String> {
        r.sql()
            .query_row(
                "SELECT s.value FROM sheaf_span_attr s JOIN sheaf_layer l USING (lid) WHERE l.id = ?1 AND ?2 BETWEEN s.first_pos AND s.last_pos",
                (layer, pos(t)),
                |x| x.get(0),
            )
            .ok()
    };
    assert_eq!(span("table", "Asa").as_deref(), Some("1"));
    assert_eq!(span("table", "After the table."), None);
    assert_eq!(span("table", "The Kings of Judah"), None);
    assert_eq!(span("cell.head", "Years").as_deref(), Some("1"));
    assert_eq!(span("cell.head", "Asa"), None);
}

#[test]
fn a_heading_with_nothing_under_it_is_kept_as_text() {
    // a credit under the title page, with an entry of its own in the contents,
    // and a link to it from the second sermon
    let (p, d) = make("credit", |f| {
        for (name, body) in f.iter_mut() {
            match *name {
                "OEBPS/nav.xhtml" => *body = body.replace(
                    r#"<li><span>Part I</span>"#,
                    r#"<li><a href="text/title.xhtml#credit">The Title-page Credit</a></li><li><span>Part I</span>"#,
                ),
                "OEBPS/text/title.xhtml" => *body = body.replace("</section>", r#"<h4 id="credit">The title page is from a design by C. Artist.</h4></section>"#),
                "OEBPS/text/two.xhtml" => *body = body.replace("is the substance.", r#"is the substance (<a href="title.xhtml#credit">the credit</a>)."#),
                _ => {}
            }
        }
    });
    let b = sheaf_import_epub::read(&p, &Options::default()).unwrap();
    let titles: Vec<&str> = b.sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Part I", "The First Sermon", "Its Application", "The Second Sermon"]);
    assert_eq!(b.stats.empty_sections, ["Titlepage", "Endnotes"]);
    assert_eq!(b.stats.headings_kept, ["The Title-page Credit"]);
    // its line opens the next section, as a heading
    let first = &b.sections[0].runs[0];
    assert_eq!((first.text.as_str(), first.block), ("The title page is from a design by C. Artist.", Some("heading")));
    // and a link to it leads there
    let link = b.sections[3].runs.iter().find(|r| r.text == "the credit").unwrap();
    assert_eq!(link.refs, ["section:0"]);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn lettered_notes_references_across_styles_and_contents_lines() {
    let (p, d) = make("across", |f| {
        for (name, body) in f.iter_mut() {
            match *name {
                "OEBPS/nav.xhtml" => *body = body.replace(
                    r#"<li><a href="text/notes.xhtml">Endnotes</a></li>"#,
                    r#"<li><a href="text/two.xhtml#line">Margin Notes</a></li><li><a href="text/notes.xhtml#x">Margin Notes</a></li>"#,
                ),
                "OEBPS/text/two.xhtml" => *body = page(
                    r#"<section id="two"><h2>The Second Sermon</h2>
<h3 id="line"><a href="notes.xhtml#x">Margin Notes</a></h3>
<p>"The ploughman."—<span class="smcap">Isaiah</span> 28:24.</p>
<p>Marry not, Deut. 7. 4, 5. <a id="citation80a"/><a class="citation pginternal" href="notes.xhtml#footnote80a">[80a]</a> 2. In the New Testament.</p>
<p>From <span class="smcap">Psalm</span> 1 it is plain (<i>Ps.</i> 2:1 too).</p></section>"#,
                ),
                "OEBPS/text/notes.xhtml" => *body = page(r#"<h2 id="x">Margin Notes</h2><p><a id="footnote80a"/><a class="footnote pginternal" href="two.xhtml#citation80a">[80a]</a> Rules for those that are to marry.</p>"#),
                _ => {}
            }
        }
    });
    // the contents line set as a heading must be named: it isn't guessed, and
    // the sermon's text would be a section of margin notes
    let plain = sheaf_import_epub::read(&p, &Options::default()).unwrap();
    assert!(plain.sections.iter().any(|s| s.title == "Margin Notes"));
    assert!(sheaf_import_epub::read(&p, &Options { not_sections: vec!["nowhere".into()], ..Options::default() }).is_err());
    let o = Options { not_sections: vec!["line".into()], ..Options::default() };
    let b = sheaf_import_epub::read(&p, &o).unwrap();
    assert_eq!(b.stats.contents_lines, ["Margin Notes"]);
    let titles: Vec<&str> = b.sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Part I", "The First Sermon", "Its Application", "The Second Sermon"]);
    let two: Vec<&sheaf_import_commentary::Run> = b.sections[3].runs.iter().collect();
    // the line stays, as a heading
    assert!(two.iter().any(|r| (r.text.as_str(), r.block) == ("Margin Notes", Some("heading"))), "{two:?}");
    // a page's note lettered after its number
    let noted = two.iter().find(|r| !r.footnotes.is_empty()).unwrap();
    assert_eq!(noted.footnotes, ["Rules for those that are to marry."]);
    // a book's name in small capitals: the reference is linked across the
    // style, the full stop after it left out
    let isa: Vec<(&str, &[String])> = two.iter().filter(|r| r.refs == ["Isa.28.24"]).map(|r| (r.text.as_str(), r.refs.as_slice())).collect();
    assert_eq!(isa.iter().map(|x| x.0).collect::<Vec<_>>(), ["Isaiah", "28:24"]);
    let after = two.iter().position(|r| r.text == "28:24").unwrap();
    assert_eq!((two[after + 1].text.as_str(), two[after + 1].refs.is_empty()), (".", true));
    assert!(!two[after].space, "no space comes in before the full stop");
    // a list goes on across no note: "2." after it is a point, not a verse
    assert!(two.iter().all(|r| r.refs != ["Deut.7.2"]), "{two:?}");
    assert!(two.iter().any(|r| r.refs == ["Deut.7.4"]));
    assert_eq!(two.iter().filter(|r| r.refs == ["Ps.1"]).map(|r| r.text.as_str()).collect::<Vec<_>>(), ["Psalm", "1"]);
    assert_eq!(two.iter().filter(|r| r.refs == ["Ps.2.1"]).map(|r| r.text.as_str()).collect::<Vec<_>>(), ["Ps.", "2:1"]);
    let _ = std::fs::remove_dir_all(d);
}
