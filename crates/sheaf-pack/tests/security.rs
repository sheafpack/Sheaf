//! Regression tests for pack integrity: every way of altering a signed pack
//! must be refused, and nothing must be installed.

use std::path::{Path, PathBuf};

use sheaf_core::{LayerDef, LayerKind, Writer};
use sheaf_pack::{Error, InstallOptions, SecretKey, TrustStore};
use sheaf_refs::parse_verse;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sheaf-pack-sec-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sample(path: &Path) {
    let mut w = Writer::create(path).unwrap();
    for (k, v) in [
        ("resource.id", "test.security"),
        ("resource.version", "1"),
        ("resource.title", "Security sample"),
        ("resource.profile", "bible"),
        ("resource.language", "en"),
        ("resource.versification", "bible.kjv"),
        ("license.spdx", "CC0-1.0"),
        ("license.permitted_uses", "display"),
        ("provenance.source", "test"),
        ("provenance.converter", "test"),
    ] {
        w.set_meta(k, v).unwrap();
    }
    w.add_scheme("bible.kjv", "bible", "KJV").unwrap();
    w.add_stream("main", "", "text").unwrap();
    w.add_layer(&LayerDef { id: "strongs", kind: LayerKind::TokenCol, search: true, value_scheme: None, description: "", license: None, attribution: None }).unwrap();
    let words = ["In", "the", "beginning", "God", "created", "the", "heaven", "and", "the", "earth."];
    let mut first = 0;
    let mut last = 0;
    for (i, wd) in words.iter().enumerate() {
        let p = w.push_token("main", wd, " ").unwrap();
        if i == 0 {
            first = p;
        }
        last = p;
        if *wd == "God" {
            w.add_token_value("strongs", p, 0, "H430").unwrap();
        }
    }
    w.add_verse("bible.kjv", &parse_verse("Gen 1:1").unwrap(), first, last).unwrap();
    w.finish().unwrap();
}

struct Fixture {
    d: PathBuf,
    pack: PathBuf,
    publisher: SecretKey,
    trust: TrustStore,
}

fn fixture(tag: &str) -> Fixture {
    let d = dir(tag);
    let src = d.join("src.sheaf");
    sample(&src);
    let publisher = SecretKey::generate("Publisher").unwrap();
    let pack = d.join("p.sheafpack");
    sheaf_pack::pack(&src, &pack, 3, 1, &[&publisher]).unwrap();
    let trust = TrustStore::parse(&publisher.public().to_line()).unwrap();
    Fixture { d, pack, publisher, trust }
}

fn install(f: &Fixture, pack: &Path, name: &str) -> Result<sheaf_pack::Installed, Error> {
    sheaf_pack::install(pack, &f.d.join(name), &InstallOptions { trust: &f.trust, allow_unsigned: false, replace: false })
}

/// Byte offsets of the envelope parts.
fn layout(bytes: &[u8]) -> (usize, usize, usize, usize) {
    let ml = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let man_start = 12;
    let pl_at = man_start + ml;
    let pl = u64::from_le_bytes(bytes[pl_at..pl_at + 8].try_into().unwrap()) as usize;
    (man_start, ml, pl_at + 8, pl)
}

#[test]
fn genuine_pack_installs_and_reads() {
    let f = fixture("ok");
    let r = install(&f, &f.pack, "ok.sheaf").unwrap();
    assert_eq!(r.verified.trusted_signers, vec!["Publisher"]);
    let res = sheaf_core::Resource::open(f.d.join("ok.sheaf")).unwrap();
    assert_eq!(res.verses("bible.kjv", &parse_verse("Gen 1:1").unwrap()).unwrap()[0].text(), "In the beginning God created the heaven and the earth.");
    assert!(f.d.join("ok.sheaf.manifest.json").exists());
}

#[test]
fn altered_payload_is_refused() {
    let f = fixture("payload");
    let mut b = std::fs::read(&f.pack).unwrap();
    let (_, _, p0, pl) = layout(&b);
    b[p0 + pl / 2] ^= 0x01;
    let bad = f.d.join("bad.sheafpack");
    std::fs::write(&bad, &b).unwrap();
    assert!(matches!(install(&f, &bad, "x.sheaf"), Err(Error::PayloadMismatch)));
    assert!(!f.d.join("x.sheaf").exists());
}

#[test]
fn altered_manifest_is_refused() {
    let f = fixture("manifest");
    let b = std::fs::read(&f.pack).unwrap();
    let text = String::from_utf8_lossy(&b).to_string();
    // same-length edit inside the JSON manifest
    let edited = text.replacen("\"Security sample\"", "\"Security sampl3\"", 1);
    assert_ne!(edited, text);
    let bad = f.d.join("bad.sheafpack");
    // replace only the manifest bytes to keep binary parts intact
    let (m0, ml, _, _) = layout(&b);
    let mut out = b.clone();
    let m = String::from_utf8(b[m0..m0 + ml].to_vec()).unwrap().replacen("Security sample", "Security sampl3", 1);
    out[m0..m0 + ml].copy_from_slice(m.as_bytes());
    std::fs::write(&bad, &out).unwrap();
    assert!(matches!(install(&f, &bad, "x.sheaf"), Err(Error::BadSignature(_))));
}

#[test]
fn untrusted_or_unsigned_is_refused() {
    let f = fixture("untrusted");
    let other = SecretKey::generate("Someone else").unwrap();
    let only_other = TrustStore::parse(&other.public().to_line()).unwrap();
    let r = sheaf_pack::install(&f.pack, &f.d.join("x.sheaf"), &InstallOptions { trust: &only_other, allow_unsigned: false, replace: false });
    assert!(matches!(r, Err(Error::Untrusted(_))));
    let src = f.d.join("src.sheaf");
    let unsigned = f.d.join("u.sheafpack");
    sheaf_pack::pack(&src, &unsigned, 3, 1, &[]).unwrap();
    assert!(matches!(install(&f, &unsigned, "u.sheaf"), Err(Error::Untrusted(_))));
}

#[test]
fn revoked_key_is_refused_and_downgrade_blocked() {
    let f = fixture("revoke");
    let line = f.publisher.public().to_line();
    let b64 = line.split(' ').nth(2).unwrap();
    let revoked = TrustStore::parse(&format!("{line}\nrevoked ed25519 {b64} compromised\n")).unwrap();
    let r = sheaf_pack::install(&f.pack, &f.d.join("r.sheaf"), &InstallOptions { trust: &revoked, allow_unsigned: false, replace: false });
    assert!(matches!(r, Err(Error::Untrusted(_))));

    let v2 = f.d.join("v2.sheafpack");
    sheaf_pack::pack(&f.d.join("src.sheaf"), &v2, 3, 2, &[&f.publisher]).unwrap();
    install(&f, &v2, "inst.sheaf").unwrap();
    let r = sheaf_pack::install(&f.pack, &f.d.join("inst.sheaf"), &InstallOptions { trust: &f.trust, allow_unsigned: false, replace: true });
    assert!(matches!(r, Err(Error::Downgrade { installed: 2, new: 1, .. })));
}

#[test]
fn packing_is_reproducible() {
    let f = fixture("repro");
    let again = f.d.join("again.sheafpack");
    sheaf_pack::pack(&f.d.join("src.sheaf"), &again, 3, 1, &[&f.publisher]).unwrap();
    let a = sheaf_pack::read_envelope(&f.pack).unwrap();
    let b = sheaf_pack::read_envelope(&again).unwrap();
    assert_eq!(a.manifest, b.manifest);
    assert_eq!(a.payload, b.payload);
    // ed25519 signatures are deterministic too
    assert_eq!(a.signatures, b.signatures);
}

// ---- unsigned .sheaf files the user chose themselves ----

use sheaf_pack::unsigned::{install_unsigned, read_meta};

/// Change a copy of the sample with raw SQL, as an attacker would.
fn crafted(tag: &str, sql: &str) -> (PathBuf, PathBuf) {
    let d = dir(tag);
    let f = d.join("a.sheaf");
    sample(&f);
    let c = rusqlite::Connection::open(&f).unwrap();
    c.execute_batch(&format!("PRAGMA foreign_keys = OFF; {sql}")).unwrap();
    (f, d.join("out.sheaf"))
}

#[test]
fn an_unsigned_file_is_rebuilt_without_its_own_sql() {
    let (f, out) = crafted(
        "unsigned-ok",
        "CREATE TABLE extra(x); INSERT INTO extra VALUES (1);
         CREATE TRIGGER t AFTER INSERT ON sheaf_meta BEGIN DELETE FROM sheaf_token; END;
         CREATE VIEW v AS SELECT 1;
         CREATE TRIGGER t2 INSTEAD OF INSERT ON v BEGIN DELETE FROM sheaf_token; END;",
    );
    assert!(read_meta(&f).unwrap().contains_key("resource.id"));
    install_unsigned(&f, &out).unwrap();
    let c = rusqlite::Connection::open(&out).unwrap();
    let left: i64 = c.query_row("SELECT count(*) FROM sqlite_master WHERE name IN ('extra', 't', 't2', 'v')", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0, "nothing but the reference schema survives");
    let (a, b) = (sheaf_core::Resource::open(&f).unwrap(), sheaf_core::Resource::open(&out).unwrap());
    assert_eq!(a.stream_counts().unwrap(), b.stream_counts().unwrap());
    assert!(!out.with_extension("sheaf.manifest.json").exists(), "no install record: it is not verified");
    assert!(install_unsigned(&f, &out).is_err(), "never overwrites");
}

#[test]
fn an_unsigned_file_with_tricks_in_its_schema_is_refused() {
    // a view that never ends, in place of a table
    let (f, out) = crafted(
        "unsigned-view",
        "ALTER TABLE sheaf_reading RENAME TO hidden_reading;
         CREATE VIEW sheaf_reading AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i FROM n) SELECT i FROM n;",
    );
    let e = install_unsigned(&f, &out).unwrap_err().to_string();
    assert!(e.contains("not an ordinary table"), "{e}");
    assert!(read_meta(&f).is_err(), "not even listed");
    // a computed column
    let (f, out) = crafted("unsigned-gen", "ALTER TABLE sheaf_stream ADD COLUMN g TEXT GENERATED ALWAYS AS (hex(zeroblob(1000))) VIRTUAL;");
    let e = install_unsigned(&f, &out).unwrap_err().to_string();
    assert!(e.contains("computed column"), "{e}");
    // a virtual table in place of a table
    let (f, out) = crafted("unsigned-virt", "DROP TABLE sheaf_reading; CREATE VIRTUAL TABLE sheaf_reading USING fts5(x);");
    let e = install_unsigned(&f, &out).unwrap_err().to_string();
    assert!(e.contains("not an ordinary table"), "{e}");
    // content that doesn't validate
    let (f, out) = crafted("unsigned-bad", "UPDATE sheaf_verse SET last_pos = 99999;");
    assert!(install_unsigned(&f, &out).is_err());
    assert!(!out.exists());
    // other databases and other files
    let d = dir("unsigned-other");
    let db = d.join("x.sheaf");
    rusqlite::Connection::open(&db).unwrap().execute_batch("CREATE TABLE a(b);").unwrap();
    assert!(install_unsigned(&db, &d.join("o")).is_err());
    std::fs::write(d.join("t.sheaf"), "hello").unwrap();
    assert!(install_unsigned(&d.join("t.sheaf"), &d.join("o")).is_err());
}

// ---- packs nobody signed, chosen by the user ----

#[test]
fn an_unsigned_pack_is_the_users_own_file() {
    let f = fixture("unsigned-pack");
    let src = f.d.join("src.sheaf");
    let unsigned = f.d.join("u.sheafpack");
    sheaf_pack::pack(&src, &unsigned, 3, 1, &[]).unwrap();
    assert_eq!(sheaf_pack::signature_count(&unsigned).unwrap(), 0);
    assert_eq!(sheaf_pack::signature_count(&f.pack).unwrap(), 1);
    assert!(sheaf_pack::unsigned::is_pack(&unsigned) && !sheaf_pack::unsigned::is_pack(&src));
    assert_eq!(read_meta(&unsigned).unwrap().get("resource.id").map(String::as_str), Some("test.security"));
    let out = f.d.join("u.sheaf");
    install_unsigned(&unsigned, &out).unwrap();
    let (a, b) = (sheaf_core::Resource::open(&src).unwrap(), sheaf_core::Resource::open(&out).unwrap());
    assert_eq!(a.stream_counts().unwrap(), b.stream_counts().unwrap());
    assert!(!f.d.join("u.sheaf.manifest.json").exists(), "no install record: it is not verified");
    assert!(install_unsigned(&unsigned, &out).is_err(), "never overwrites");
    // still refused as a pack
    assert!(matches!(install(&f, &unsigned, "u2.sheaf"), Err(Error::Untrusted(_))));
}

#[test]
fn a_signed_or_altered_pack_is_never_the_users_own() {
    let f = fixture("unsigned-pack-bad");
    // signed, even by a key nobody trusts: verified as a pack or refused, never added unverified
    let e = install_unsigned(&f.pack, &f.d.join("x.sheaf")).unwrap_err().to_string();
    assert!(e.contains("signed"), "{e}");
    assert!(read_meta(&f.pack).is_err());
    // an unsigned pack whose payload was changed
    let unsigned = f.d.join("u.sheafpack");
    sheaf_pack::pack(&f.d.join("src.sheaf"), &unsigned, 3, 1, &[]).unwrap();
    let mut b = std::fs::read(&unsigned).unwrap();
    let (_, _, p0, pl) = layout(&b);
    b[p0 + pl / 2] ^= 0x01;
    let bad = f.d.join("bad.sheafpack");
    std::fs::write(&bad, &b).unwrap();
    assert!(matches!(install_unsigned(&bad, &f.d.join("y.sheaf")), Err(Error::PayloadMismatch)));
    assert!(!f.d.join("y.sheaf").exists());
    // a manifest that lies about the size (the payload untouched, so its hash still matches)
    let mut b = std::fs::read(&unsigned).unwrap();
    let (m0, ml, _, _) = layout(&b);
    let m = String::from_utf8(b[m0..m0 + ml].to_vec()).unwrap();
    let at = m.find("\"unpacked_len\": ").unwrap() + 16;
    let digits = m[at..].chars().take_while(char::is_ascii_digit).count();
    let n: u64 = m[at..at + digits].parse().unwrap();
    let smaller = format!("{:0width$}", n - 1, width = digits);
    b[m0 + at..m0 + at + digits].copy_from_slice(smaller.as_bytes());
    let lying = f.d.join("lying.sheafpack");
    std::fs::write(&lying, &b).unwrap();
    assert!(install_unsigned(&lying, &f.d.join("z.sheaf")).is_err());
    assert!(!f.d.join("z.sheaf").exists());
}

// ---- pictures (SPEC.md §15): an optional table ----

/// A real 2×3 PNG.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 3, 8, 2, 0, 0, 0, 54, 136, 73, 214, 0, 0, 0, 16, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192,
    0, 68, 12, 40, 20, 0, 68, 208, 5, 251, 164, 207, 222, 128, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// The sample with a picture placed on its first word.
fn sample_with_picture(path: &Path) {
    let mut w = Writer::create(path).unwrap();
    for (k, v) in [
        ("resource.id", "test.pictures"),
        ("resource.version", "1"),
        ("resource.title", "Pictures"),
        ("resource.profile", "bible"),
        ("resource.language", "en"),
        ("resource.versification", "bible.kjv"),
        ("license.spdx", "CC0-1.0"),
        ("license.permitted_uses", "display"),
        ("provenance.source", "test"),
        ("provenance.converter", "test"),
        ("resource.cover", "cover"),
    ] {
        w.set_meta(k, v).unwrap();
    }
    w.add_scheme("bible.kjv", "bible", "KJV").unwrap();
    w.add_stream("main", "", "text").unwrap();
    w.add_layer(&LayerDef { id: "figure", kind: LayerKind::SpanAttr, search: false, value_scheme: None, description: "", license: None, attribution: None }).unwrap();
    w.add_media(&sheaf_core::media::NewMedia { id: "cover", alt: "A red square", data: PNG, ..Default::default() }).unwrap();
    let a = w.push_token("main", "Eden", " ").unwrap();
    let b = w.push_token("main", "map.", "").unwrap();
    w.add_span_attr("figure", a, b, "cover").unwrap();
    w.add_verse("bible.kjv", &parse_verse("Gen 2:8").unwrap(), a, b).unwrap();
    w.finish().unwrap();
}

#[test]
fn a_pack_with_pictures_installs_and_one_without_gets_no_picture_table() {
    let d = dir("media");
    let key = SecretKey::generate("Publisher").unwrap();
    let trust = TrustStore::parse(&key.public().to_line()).unwrap();
    let opts = InstallOptions { trust: &trust, allow_unsigned: false, replace: false };
    let src = d.join("m.sheaf");
    sample_with_picture(&src);
    sheaf_pack::pack(&src, &d.join("m.sheafpack"), 3, 1, &[&key]).unwrap();
    sheaf_pack::install(&d.join("m.sheafpack"), &d.join("out.sheaf"), &opts).unwrap();
    let r = sheaf_core::Resource::open(d.join("out.sheaf")).unwrap();
    assert_eq!(r.media("cover").unwrap().unwrap().data, PNG);
    // the user's own file and pack, unsigned
    install_unsigned(&src, &d.join("own.sheaf")).unwrap();
    assert_eq!(sheaf_core::Resource::open(d.join("own.sheaf")).unwrap().media("cover").unwrap().unwrap().data, PNG);
    sheaf_pack::pack(&src, &d.join("u.sheafpack"), 3, 1, &[]).unwrap();
    install_unsigned(&d.join("u.sheafpack"), &d.join("own2.sheaf")).unwrap();
    // without pictures, no table
    let f = fixture("media-none");
    install(&f, &f.pack, "plain.sheaf").unwrap();
    let c = rusqlite::Connection::open(f.d.join("plain.sheaf")).unwrap();
    let n: i64 = c.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'sheaf_media'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
}

/// A copy of the picture sample changed with raw SQL, then signed: the
/// publisher's key is trusted, but the content is still checked.
fn crafted_picture_pack(tag: &str, sql: &str) -> Result<sheaf_pack::Installed, Error> {
    let d = dir(tag);
    let src = d.join("m.sheaf");
    sample_with_picture(&src);
    rusqlite::Connection::open(&src).unwrap().execute_batch(sql).unwrap();
    let key = SecretKey::generate("Publisher").unwrap();
    let trust = TrustStore::parse(&key.public().to_line()).unwrap();
    sheaf_pack::pack(&src, &d.join("m.sheafpack"), 3, 1, &[&key]).unwrap();
    let r = sheaf_pack::install(&d.join("m.sheafpack"), &d.join("out.sheaf"), &InstallOptions { trust: &trust, allow_unsigned: false, replace: false });
    assert!(r.is_err() || d.join("out.sheaf").exists());
    if r.is_err() {
        assert!(!d.join("out.sheaf").exists(), "nothing installed");
    }
    r
}

#[test]
fn pictures_that_are_not_what_they_say_are_refused() {
    // a header whose size isn't the recorded one
    let e = crafted_picture_pack("media-size", "UPDATE sheaf_media SET width = 3, height = 2").unwrap_err().to_string();
    assert!(e.contains("header says 2×3"), "{e}");
    // another kind of file under a picture's type
    let e = crafted_picture_pack("media-svg", "UPDATE sheaf_media SET data = CAST('<svg xmlns=\"http://www.w3.org/2000/svg\"><script/></svg>' AS BLOB)").unwrap_err().to_string();
    assert!(e.contains("not a PNG or JPEG"), "{e}");
    // text in place of the bytes
    // text in place of the bytes, in a file made without the table's checks
    let e = crafted_picture_pack("media-text", "PRAGMA ignore_check_constraints = 1; UPDATE sheaf_media SET data = 'xxxxxxxxxx'").unwrap_err().to_string();
    assert!(e.contains("CHECK constraint failed"), "{e}");
    let e = crafted_picture_pack("media-huge", "PRAGMA ignore_check_constraints = 1; UPDATE sheaf_media SET width = 100000").unwrap_err().to_string();
    assert!(e.contains("CHECK constraint failed"), "{e}");
    // a figure naming nothing
    let e = crafted_picture_pack("media-dangling", "UPDATE sheaf_span_attr SET value = 'gone'").unwrap_err().to_string();
    assert!(e.contains("figure naming"), "{e}");
    // a picture table that isn't the reference one: the table's own SQL never runs
    let e = crafted_picture_pack(
        "media-cols",
        "ALTER TABLE sheaf_media ADD COLUMN extra TEXT; UPDATE sheaf_media SET extra = 'x'",
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("unexpected column"), "{e}");
}

#[test]
fn an_unsigned_file_with_a_picture_view_is_refused() {
    let (f, out) = crafted("unsigned-media-view", "CREATE VIEW sheaf_media AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i FROM n) SELECT i FROM n;");
    let e = install_unsigned(&f, &out).unwrap_err().to_string();
    assert!(e.contains("not an ordinary table"), "{e}");
}

/// The sample with a footnote whose text carries marks (SPEC §12.3).
fn sample_with_marked_note(path: &Path) {
    let mut w = Writer::create(path).unwrap();
    for (k, v) in [
        ("resource.id", "test.notes"),
        ("resource.version", "1"),
        ("resource.title", "Notes"),
        ("resource.profile", "bible"),
        ("resource.language", "en"),
        ("resource.versification", "bible.kjv"),
        ("license.spdx", "CC0-1.0"),
        ("license.permitted_uses", "display"),
        ("provenance.source", "test"),
        ("provenance.converter", "test"),
    ] {
        w.set_meta(k, v).unwrap();
    }
    w.add_scheme("bible.kjv", "bible", "KJV").unwrap();
    w.add_stream("main", "", "text").unwrap();
    for (id, kind) in [("footnote", LayerKind::TokenData), ("lang", LayerKind::SpanAttr), ("style", LayerKind::SpanAttr)] {
        w.add_layer(&LayerDef { id, kind, search: false, value_scheme: None, description: "", license: None, attribution: None }).unwrap();
    }
    let a = w.push_token("main", "Repent", "").unwrap();
    w.add_token_value("footnote", a, 0, "Greek μετανοεῖτε, change your minds").unwrap();
    w.add_data_span("footnote", a, 0, "lang", 6, 10, "grc").unwrap();
    w.add_data_span("footnote", a, 0, "style", 18, 17, "i").unwrap();
    w.add_verse("bible.kjv", &parse_verse("Matt 3:2").unwrap(), a, a).unwrap();
    w.finish().unwrap();
}

fn crafted_note_pack(tag: &str, sql: &str) -> Result<sheaf_pack::Installed, Error> {
    let d = dir(tag);
    let src = d.join("n.sheaf");
    sample_with_marked_note(&src);
    rusqlite::Connection::open(&src).unwrap().execute_batch(sql).unwrap();
    let key = SecretKey::generate("Publisher").unwrap();
    let trust = TrustStore::parse(&key.public().to_line()).unwrap();
    sheaf_pack::pack(&src, &d.join("n.sheafpack"), 3, 1, &[&key]).unwrap();
    let r = sheaf_pack::install(&d.join("n.sheafpack"), &d.join("out.sheaf"), &InstallOptions { trust: &trust, allow_unsigned: false, replace: false });
    if r.is_err() {
        assert!(!d.join("out.sheaf").exists(), "nothing installed");
    }
    r
}

#[test]
fn a_pack_with_marked_footnotes_installs_and_one_without_gets_no_table() {
    let d = dir("marks");
    let key = SecretKey::generate("Publisher").unwrap();
    let trust = TrustStore::parse(&key.public().to_line()).unwrap();
    let src = d.join("n.sheaf");
    sample_with_marked_note(&src);
    sheaf_pack::pack(&src, &d.join("n.sheafpack"), 3, 1, &[&key]).unwrap();
    sheaf_pack::install(&d.join("n.sheafpack"), &d.join("out.sheaf"), &InstallOptions { trust: &trust, allow_unsigned: false, replace: false }).unwrap();
    let r = sheaf_core::Resource::open(d.join("out.sheaf")).unwrap();
    let lid = r.layer("footnote").unwrap().unwrap().lid;
    let marks = r.data_spans(lid, 0, 10).unwrap();
    assert_eq!(marks.iter().map(|(_, m)| (m.layer.as_str(), m.start, m.len)).collect::<Vec<_>>(), [("lang", 6, 10), ("style", 18, 17)]);
    install_unsigned(&src, &d.join("own.sheaf")).unwrap();
    assert_eq!(sheaf_core::Resource::open(d.join("own.sheaf")).unwrap().data_spans(lid, 0, 10).unwrap().len(), 2);
    let f = fixture("marks-none");
    install(&f, &f.pack, "plain.sheaf").unwrap();
    let c = rusqlite::Connection::open(f.d.join("plain.sheaf")).unwrap();
    let n: i64 = c.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'sheaf_data_span'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
}

#[test]
fn marks_that_dont_fit_are_refused() {
    let e = crafted_note_pack("marks-past", "UPDATE sheaf_data_span SET len = 99 WHERE value = 'i'").unwrap_err().to_string();
    assert!(e.contains("mark outside its value"), "{e}");
    let e = crafted_note_pack("marks-orphan", "UPDATE sheaf_data_span SET seq = 5").unwrap_err().to_string();
    assert!(e.contains("mark in a value that isn't there"), "{e}");
    let e = crafted_note_pack("marks-kind", "UPDATE sheaf_data_span SET span_lid = (SELECT lid FROM sheaf_layer WHERE id = 'footnote')").unwrap_err().to_string();
    assert!(e.contains("isn't a span layer"), "{e}");
    let e = crafted_note_pack("marks-neg", "PRAGMA ignore_check_constraints = 1; UPDATE sheaf_data_span SET start = -1").unwrap_err().to_string();
    assert!(e.contains("CHECK constraint failed"), "{e}");
    let e = crafted_note_pack("marks-cols", "ALTER TABLE sheaf_data_span ADD COLUMN extra TEXT; UPDATE sheaf_data_span SET extra = 'x'").unwrap_err().to_string();
    assert!(e.contains("unexpected column"), "{e}");
}

#[test]
fn an_unsigned_file_with_a_marks_view_is_refused() {
    let (f, out) = crafted("unsigned-marks-view", "CREATE VIEW sheaf_data_span AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i FROM n) SELECT i FROM n;");
    let e = install_unsigned(&f, &out).unwrap_err().to_string();
    assert!(e.contains("not an ordinary table"), "{e}");
}
