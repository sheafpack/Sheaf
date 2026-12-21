//! Repository security: what a hostile mirror or a compromised repository
//! key can and cannot do.

use std::io::Write;
use std::path::{Path, PathBuf};

use sheaf_core::{LayerDef, LayerKind, Writer};
use sheaf_pack::repo::{self, INDEX_FILE, Index, IndexEntry};
use sheaf_pack::{Error, InstallOptions, SecretKey, TrustStore};
use sheaf_refs::parse_verse;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sheaf-repo-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sample(path: &Path, id: &str, text: &str) {
    let mut w = Writer::create(path).unwrap();
    for (k, v) in [
        ("resource.id", id),
        ("resource.version", "1"),
        ("resource.title", "Sample"),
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
    let mut first = 0;
    let mut last = 0;
    for (i, wd) in text.split(' ').enumerate() {
        let p = w.push_token("main", wd, " ").unwrap();
        if i == 0 {
            first = p;
        }
        last = p;
    }
    w.add_verse("bible.kjv", &parse_verse("Gen 1:1").unwrap(), first, last).unwrap();
    w.finish().unwrap();
}

struct Fx {
    d: PathBuf,
    site: PathBuf,
    publisher: SecretKey,
    repo_key: SecretKey,
    trust: TrustStore,
}

fn fixture(tag: &str) -> Fx {
    let d = dir(tag);
    let publisher = SecretKey::generate("Publisher").unwrap();
    let repo_key = SecretKey::generate("Repository").unwrap();
    let mut packs = Vec::new();
    for (id, text) in [("test.a", "In the beginning God created"), ("test.b", "For God so loved the world")] {
        let s = d.join(format!("{id}.sheaf"));
        sample(&s, id, text);
        let p = d.join(format!("{id}.sheafpack"));
        sheaf_pack::pack(&s, &p, 3, 1, &[&publisher]).unwrap();
        packs.push(p);
    }
    let site = d.join("site");
    repo::build(&packs, &site, "Test library", 5, &[&repo_key]).unwrap();
    let trust = TrustStore::parse(&format!("{}\n{}\n", publisher.public().to_line(), repo_key.public().to_line())).unwrap();
    Fx { d, site, publisher, repo_key, trust }
}

fn opts(t: &TrustStore) -> InstallOptions<'_> {
    InstallOptions { trust: t, allow_unsigned: false, replace: false }
}

/// Write an index signed with `key` (as a compromised repository key could).
fn write_index(site: &Path, index: &Index, key: &SecretKey) {
    let json = serde_json::to_vec_pretty(index).unwrap();
    let mut msg = b"sheafindex-signature-v1\0".to_vec();
    msg.extend_from_slice(&json);
    let mut f = std::fs::File::create(site.join(INDEX_FILE)).unwrap();
    f.write_all(repo::INDEX_MAGIC).unwrap();
    f.write_all(&(json.len() as u32).to_le_bytes()).unwrap();
    f.write_all(&json).unwrap();
    f.write_all(&1u32.to_le_bytes()).unwrap();
    f.write_all(&key.public().id()).unwrap();
    f.write_all(&key.sign(&msg).to_bytes()).unwrap();
}

#[test]
fn verify_and_install_from_a_copied_repository() {
    let fx = fixture("ok");
    let usb = fx.d.join("usb");
    std::fs::create_dir_all(usb.join("packs")).unwrap();
    for e in std::fs::read_dir(fx.site.join("packs")).unwrap() {
        let e = e.unwrap();
        std::fs::copy(e.path(), usb.join("packs").join(e.file_name())).unwrap();
    }
    std::fs::copy(fx.site.join(INDEX_FILE), usb.join(INDEX_FILE)).unwrap();
    let r = repo::verify_repo(&usb, &fx.trust, 0).unwrap();
    assert_eq!(r.ok.len(), 2);
    assert!(r.problems.is_empty());
    // the catalogue says what kind of resource each pack holds
    for e in &r.index.index.packs {
        assert_eq!((e.resource_profile.as_deref(), e.resource_language.as_deref()), (Some("bible"), Some("en")), "{}", e.resource_id);
    }
    let out = fx.d.join("b.sheaf");
    repo::install_from_repo(&usb, "test.b", &out, &opts(&fx.trust), 0).unwrap();
    let res = sheaf_core::Resource::open(&out).unwrap();
    assert_eq!(res.verse_exact("bible.kjv", "Gen.1.1").unwrap().text(), "For God so loved the world");
}

#[test]
fn mirror_swapping_pack_files_is_detected() {
    let fx = fixture("swap");
    let idx = repo::read_index(&fx.site, &fx.trust, 0).unwrap().index;
    let a = fx.site.join(&idx.packs[0].file);
    let b = fx.site.join(&idx.packs[1].file);
    // swap the two files (both genuinely signed packs)
    let (ba, bb) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    std::fs::write(&a, &bb).unwrap();
    std::fs::write(&b, &ba).unwrap();
    let r = repo::verify_repo(&fx.site, &fx.trust, 0).unwrap();
    assert_eq!(r.problems.len(), 2);
    let res = repo::install_from_repo(&fx.site, "test.a", &fx.d.join("x.sheaf"), &opts(&fx.trust), 0);
    assert!(matches!(res, Err(Error::Unsafe(_))));
}

#[test]
fn tampered_index_and_rollback_are_refused() {
    let fx = fixture("index");
    let p = fx.site.join(INDEX_FILE);
    let mut bytes = std::fs::read(&p).unwrap();
    let pos = bytes.windows(12).position(|w| w == b"Test library").unwrap();
    bytes[pos] = b'X';
    std::fs::write(&p, &bytes).unwrap();
    assert!(matches!(repo::read_index(&fx.site, &fx.trust, 0), Err(Error::BadSignature(_))));

    let fx = fixture("rollback");
    // client has already seen index sequence 6; this mirror serves 5
    assert!(matches!(repo::read_index(&fx.site, &fx.trust, 6), Err(Error::Downgrade { .. })));
    // an index signed by an unknown key is refused
    let stranger = SecretKey::generate("Stranger").unwrap();
    let idx = repo::read_index(&fx.site, &fx.trust, 0).unwrap().index;
    write_index(&fx.site, &idx, &stranger);
    assert!(matches!(repo::read_index(&fx.site, &fx.trust, 0), Err(Error::Untrusted(_))));
    let _ = &fx.publisher;
}

#[test]
fn compromised_repository_key_still_cannot_alter_text_or_escape_the_folder() {
    let fx = fixture("compromised");
    let mut idx = repo::read_index(&fx.site, &fx.trust, 0).unwrap().index;

    // 1. path traversal in a validly signed index
    let mut evil = idx.clone();
    evil.packs[0].file = "../../etc/passwd".into();
    write_index(&fx.site, &evil, &fx.repo_key);
    assert!(matches!(repo::read_index(&fx.site, &fx.trust, 0), Err(Error::Unsafe(_))));

    // 2. the repository key lists a pack with altered text, signed by an
    //    attacker (the publisher key is not compromised)
    let attacker = SecretKey::generate("Attacker").unwrap();
    let s = fx.d.join("evil.sheaf");
    sample(&s, "test.a", "In the beginning someone else created");
    let p = fx.d.join("evil.sheafpack");
    sheaf_pack::pack(&s, &p, 3, 9, &[&attacker]).unwrap();
    let env = sheaf_pack::read_envelope(&p).unwrap();
    let bytes = std::fs::read(&p).unwrap();
    use sha2::Digest;
    let sha: String = sha2::Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    std::fs::write(fx.site.join(format!("packs/{sha}.sheafpack")), &bytes).unwrap();
    idx.packs.push(IndexEntry {
        file: format!("packs/{sha}.sheafpack"),
        pack_sha256: sha,
        pack_bytes: bytes.len() as u64,
        resource_id: "test.a".into(),
        resource_version: "1".into(),
        resource_title: "Sample".into(),
        license_spdx: "CC0-1.0".into(),
        sequence: 9,
        content_sha256: env.manifest.content_sha256.clone(),
        pack_signers: vec![],
        // as in a catalogue made before these were listed
        resource_profile: None,
        resource_language: None,
    });
    write_index(&fx.site, &idx, &fx.repo_key);
    let res = repo::install_from_repo(&fx.site, "test.a", &fx.d.join("x.sheaf"), &opts(&fx.trust), 0);
    assert!(matches!(res, Err(Error::Untrusted(_))), "{res:?}");
    assert!(!fx.d.join("x.sheaf").exists());
}

#[test]
fn update_publishes_the_next_version_and_refuses_going_back() {
    let fx = fixture("update");
    // a new version of test.a
    let s = fx.d.join("a2.sheaf");
    sample(&s, "test.a", "In the beginning was the Word");
    let a2 = fx.d.join("a2.sheafpack");
    sheaf_pack::pack(&s, &a2, 3, 2, &[&fx.publisher]).unwrap();
    let tu = fx.d.join("trust.sheaftrust");
    std::fs::write(&tu, b"pretend trust update").unwrap();

    let next = fx.d.join("next");
    let change = repo::Update { add: std::slice::from_ref(&a2), remove: &["test.b".into()], name: Some("Renamed"), trust_update: Some(&tu) };
    let idx = repo::update(&fx.site, &next, &change, 6, &[&fx.repo_key], &[]).unwrap();
    assert_eq!(idx.repo_name, "Renamed");
    assert_eq!(idx.packs.iter().map(|e| (e.resource_id.as_str(), e.sequence)).collect::<Vec<_>>(), [("test.a", 2)]);
    let report = repo::verify_repo(&next, &fx.trust, 6).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(std::fs::read_dir(next.join("packs")).unwrap().count(), 1, "replaced and removed packs are left out");
    assert!(next.join("trust.sheaftrust").exists());

    // the next update keeps the trust update and the remaining pack
    let next2 = fx.d.join("next2");
    let idx = repo::update(&next, &next2, &repo::Update::default(), 7, &[&fx.repo_key], &[]).unwrap();
    assert_eq!(idx.packs.len(), 1);
    assert!(next2.join("trust.sheaftrust").exists());

    let fresh = |t: &str| fx.d.join(t);
    // not a newer index
    assert!(matches!(repo::update(&next2, &fresh("x1"), &repo::Update::default(), 7, &[&fx.repo_key], &[]), Err(Error::Downgrade { .. })));
    // an older pack of a listed resource
    let old_a = fx.d.join("test.a.sheafpack");
    let back = repo::Update { add: std::slice::from_ref(&old_a), ..Default::default() };
    assert!(matches!(repo::update(&next2, &fresh("x2"), &back, 8, &[&fx.repo_key], &[]), Err(Error::Downgrade { .. })));
    // a repository someone else signed is not taken as the current version
    let other = SecretKey::generate("Other").unwrap();
    assert!(matches!(repo::update(&next2, &fresh("x3"), &repo::Update::default(), 8, &[&other], &[]), Err(Error::Untrusted(_))));
    // removing what isn't there
    let gone = repo::Update { remove: &["test.zzz".into()], ..Default::default() };
    assert!(repo::update(&next2, &fresh("x4"), &gone, 8, &[&fx.repo_key], &[]).is_err());
    // a pack file in the current repository that was swapped is caught
    let f = std::fs::read_dir(next2.join("packs")).unwrap().next().unwrap().unwrap().path();
    std::fs::copy(&old_a, &f).unwrap();
    assert!(matches!(repo::update(&next2, &fresh("x5"), &repo::Update::default(), 8, &[&fx.repo_key], &[]), Err(Error::Unsafe(_))));
}
