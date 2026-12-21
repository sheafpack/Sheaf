//! Roots, certificates and signed trust updates (SPEC.md §9.2): what a
//! device that only knows a root key accepts, and everything it refuses.

use std::path::{Path, PathBuf};

use sheaf_core::{LayerDef, LayerKind, Writer};
use sheaf_pack::trust_update::{self, TrustUpdate};
use sheaf_pack::{Certificate, Error, InstallOptions, ROLE_PUBLISHER, ROLE_RELEASE, ROLE_REPOSITORY, SecretKey, TrustStore, repo};
use sheaf_refs::parse_verse;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sheaf-trust-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sample(path: &Path) {
    let mut w = Writer::create(path).unwrap();
    for (k, v) in [
        ("resource.id", "test.a"),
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
    let a = w.push_token("main", "In", " ").unwrap();
    let b = w.push_token("main", "beginning", "").unwrap();
    w.add_verse("bible.kjv", &parse_verse("Gen 1:1").unwrap(), a, b).unwrap();
    w.finish().unwrap();
}

struct Fx {
    d: PathBuf,
    sheaf: PathBuf,
    root: SecretKey,
    publisher: SecretKey,
}

impl Fx {
    fn new(tag: &str) -> Fx {
        let d = dir(tag);
        let sheaf = d.join("a.sheaf");
        sample(&sheaf);
        Fx { d, sheaf, root: SecretKey::generate("Project Root").unwrap(), publisher: SecretKey::generate("Publisher 2027").unwrap() }
    }

    /// A device that trusts only the root.
    fn root_only(&self) -> TrustStore {
        TrustStore::parse(&self.root.public().to_root_line()).unwrap()
    }

    fn pack(&self, name: &str, key: &SecretKey, certs: &[Certificate]) -> PathBuf {
        let p = self.d.join(name);
        sheaf_pack::pack_with_certs(&self.sheaf, &p, 3, 1, &[key], certs).unwrap();
        p
    }

    fn install(&self, pack: &Path, trust: &TrustStore) -> sheaf_pack::Result<sheaf_pack::Installed> {
        let out = self.d.join(format!("{}.sheaf", pack.file_stem().unwrap().to_string_lossy()));
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(format!("{}.manifest.json", out.display()));
        sheaf_pack::install(pack, &out, &InstallOptions { trust, allow_unsigned: false, replace: false })
    }
}

#[test]
fn a_certified_key_is_trusted_through_the_root_only_for_its_role() {
    let fx = Fx::new("cert");
    let trust = fx.root_only();
    let cert = Certificate::issue(&fx.root, &fx.publisher.public(), &[ROLE_PUBLISHER]).unwrap();
    assert_eq!(Certificate::from_line(&cert.to_line()).unwrap(), cert);

    let good = fx.pack("good.sheafpack", &fx.publisher, std::slice::from_ref(&cert));
    let inst = fx.install(&good, &trust).unwrap();
    assert_eq!(inst.verified.trusted_signers, ["Publisher 2027 (certified by Project Root)"]);

    // no certificate: the root alone doesn't make a stranger's key trusted
    let bare = fx.pack("bare.sheafpack", &fx.publisher, &[]);
    assert!(matches!(fx.install(&bare, &trust), Err(Error::Untrusted(_))));

    // a repository-only certificate does not allow signing content
    let repo_cert = Certificate::issue(&fx.root, &fx.publisher.public(), &[ROLE_REPOSITORY]).unwrap();
    let wrong_role = fx.pack("wrongrole.sheafpack", &fx.publisher, &[repo_cert]);
    assert!(matches!(fx.install(&wrong_role, &trust), Err(Error::Untrusted(_))));

    // a certificate from a root the device doesn't trust
    let other_root = SecretKey::generate("Someone Else").unwrap();
    let foreign = Certificate::issue(&other_root, &fx.publisher.public(), &[ROLE_PUBLISHER]).unwrap();
    let p = fx.pack("foreign.sheafpack", &fx.publisher, &[foreign]);
    assert!(matches!(fx.install(&p, &trust), Err(Error::Untrusted(_))));

    // the root itself doesn't sign content
    let by_root = fx.pack("byroot.sheafpack", &fx.root, &[]);
    assert!(matches!(fx.install(&by_root, &trust), Err(Error::Untrusted(_))));
}

#[test]
fn release_keys_need_a_certificate_for_that_alone() {
    let fx = Fx::new("release");
    let key = SecretKey::generate("Releases 2027").unwrap();
    let id = key.public().id();
    let cert = Certificate::issue(&fx.root, &key.public(), &[ROLE_RELEASE]).unwrap();
    let certs = std::slice::from_ref(&cert);
    let trust = fx.root_only();
    assert_eq!(trust.resolve(&id, ROLE_RELEASE, certs).unwrap().unwrap().name, "Releases 2027 (certified by Project Root)");
    // it signs neither packs nor catalogues
    assert!(trust.resolve(&id, ROLE_PUBLISHER, certs).unwrap().is_none());
    assert!(trust.resolve(&id, ROLE_REPOSITORY, certs).unwrap().is_none());
    let p = fx.pack("release.sheafpack", &key, certs);
    assert!(matches!(fx.install(&p, &trust), Err(Error::Untrusted(_))));

    // a key the user trusts directly may sign packs, but not the application
    let direct = TrustStore::parse(&key.public().to_line()).unwrap();
    assert!(direct.resolve(&id, ROLE_PUBLISHER, &[]).unwrap().is_some());
    assert!(direct.resolve(&id, ROLE_RELEASE, &[]).unwrap().is_none());
    // and other roles' certificates don't stretch to it
    let both = Certificate::issue(&fx.root, &key.public(), &[ROLE_PUBLISHER, ROLE_REPOSITORY]).unwrap();
    assert!(trust.resolve(&id, ROLE_RELEASE, &[both]).unwrap().is_none());
    assert!(Certificate::issue(&fx.root, &key.public(), &[ROLE_PUBLISHER, ROLE_RELEASE]).is_err());
    assert!(Certificate::issue(&fx.root, &key.public(), &[ROLE_RELEASE, ROLE_RELEASE]).is_err());

    // an application checks against its own root: one the user added can't
    // certify a release key, and the device's revocations still count
    let other = SecretKey::generate("Someone's library").unwrap();
    let foreign = Certificate::issue(&other, &key.public(), &[ROLE_RELEASE]).unwrap();
    let device = TrustStore::parse(&format!("{}\n{}", fx.root.public().to_root_line(), other.public().to_root_line())).unwrap();
    assert!(device.resolve(&id, ROLE_RELEASE, std::slice::from_ref(&foreign)).unwrap().is_some());
    let shipped = device.with_only_roots([fx.root.public()]);
    assert!(shipped.resolve(&id, ROLE_RELEASE, &[foreign]).unwrap().is_none());
    assert!(shipped.resolve(&id, ROLE_RELEASE, certs).unwrap().is_some());
    let revoked = TrustStore::parse(&format!("revoked ed25519 {} stolen", key.public().to_line().split(' ').nth(2).unwrap())).unwrap();
    assert!(revoked.with_only_roots([fx.root.public()]).resolve(&id, ROLE_RELEASE, certs).unwrap().is_none());
}

#[test]
fn a_forged_certificate_is_an_error_not_a_shrug() {
    let fx = Fx::new("forged");
    let attacker = SecretKey::generate("Attacker").unwrap();
    let real = Certificate::issue(&fx.root, &fx.publisher.public(), &[ROLE_PUBLISHER]).unwrap();
    // reuse the root's signature over a different key (and name)
    let attacker_b64 = attacker.public().to_line().split(' ').nth(2).unwrap().to_string();
    let real_line = real.to_line();
    let parts: Vec<&str> = real_line.splitn(7, ' ').collect();
    let forged_line = format!("sheaf-cert ed25519 {attacker_b64} {} {} {} Publisher 2027", parts[3], parts[4], parts[5]);
    let forged = Certificate::from_line(&forged_line).unwrap();
    let p = fx.pack("forged.sheafpack", &attacker, &[forged]);
    assert!(matches!(fx.install(&p, &fx.root_only()), Err(Error::BadSignature(_))));
}

#[test]
fn revoking_a_key_or_its_root_withdraws_trust() {
    let fx = Fx::new("revoke");
    let cert = Certificate::issue(&fx.root, &fx.publisher.public(), &[ROLE_PUBLISHER]).unwrap();
    let p = fx.pack("p.sheafpack", &fx.publisher, &[cert]);
    let revoke_key = format!("{}\nrevoked ed25519 {} lost laptop\n", fx.root.public().to_root_line(), fx.publisher.public().to_line().split(' ').nth(2).unwrap());
    assert!(fx.install(&p, &TrustStore::parse(&revoke_key).unwrap()).is_err());
    let revoke_root = format!("{}\nrevoked ed25519 {} root compromised\n", fx.root.public().to_root_line(), fx.root.public().to_line().split(' ').nth(2).unwrap());
    assert!(fx.install(&p, &TrustStore::parse(&revoke_root).unwrap()).is_err(), "a revoked root's certificates no longer count");
}

#[test]
fn repository_keys_are_certified_for_catalogues() {
    let fx = Fx::new("repo");
    let repo_key = SecretKey::generate("Mirror 2027").unwrap();
    let pub_cert = Certificate::issue(&fx.root, &fx.publisher.public(), &[ROLE_PUBLISHER]).unwrap();
    let pack = fx.pack("p.sheafpack", &fx.publisher, std::slice::from_ref(&pub_cert));
    let trust = fx.root_only();

    let site = fx.d.join("site");
    let repo_cert = Certificate::issue(&fx.root, &repo_key.public(), &[ROLE_REPOSITORY]).unwrap();
    repo::build_with_certs(std::slice::from_ref(&pack), &site, "Library", 1, &[&repo_key], &[repo_cert]).unwrap();
    let v = repo::read_index(&site, &trust, 0).unwrap();
    assert_eq!(v.trusted_signers, ["Mirror 2027 (certified by Project Root)"]);

    // a publisher certificate doesn't make a key a repository key
    let site2 = fx.d.join("site2");
    let wrong = Certificate::issue(&fx.root, &repo_key.public(), &[ROLE_PUBLISHER]).unwrap();
    repo::build_with_certs(&[pack], &site2, "Library", 1, &[&repo_key], &[wrong]).unwrap();
    assert!(matches!(repo::read_index(&site2, &trust, 0), Err(Error::Untrusted(_))));
}

#[test]
fn trust_updates_carry_revocations_and_root_rotation() {
    let fx = Fx::new("update");
    let trust_text = fx.root.public().to_root_line() + "\n";
    let trust = TrustStore::parse(&trust_text).unwrap();
    let cert = Certificate::issue(&fx.root, &fx.publisher.public(), &[ROLE_PUBLISHER]).unwrap();
    let p = fx.pack("p.sheafpack", &fx.publisher, &[cert]);
    assert!(fx.install(&p, &trust).is_ok());

    // the root revokes the publisher key and introduces a new root
    let new_root = SecretKey::generate("Project Root 2030").unwrap();
    let publisher_b64 = fx.publisher.public().to_line().split(' ').nth(2).unwrap().to_string();
    let update = TrustUpdate {
        update_format: 1,
        sequence: 1,
        note: "Revoke Publisher 2027 (lost laptop); add the 2030 root".into(),
        lines: vec![format!("revoked ed25519 {publisher_b64} lost laptop"), new_root.public().to_root_line()],
    };
    let file = fx.d.join("trust.sheaftrust");
    trust_update::build(&update, &[&fx.root], &file).unwrap();
    let v = trust_update::read(&file, &trust).unwrap();
    assert_eq!(v.update, update);
    assert_eq!(v.signers[0].1, "Project Root");
    let updated_text = trust_update::apply(&trust_text, &v);
    assert_eq!(trust_update::apply(&updated_text, &v), updated_text, "applying twice changes nothing");
    let updated = TrustStore::parse(&updated_text).unwrap();
    assert!(fx.install(&p, &updated).is_err(), "the revocation took effect");

    // the new root's certificates are now trusted
    let publisher2 = SecretKey::generate("Publisher 2030").unwrap();
    let cert2 = Certificate::issue(&new_root, &publisher2.public(), &[ROLE_PUBLISHER]).unwrap();
    let p2 = fx.pack("p2.sheafpack", &publisher2, &[cert2]);
    assert!(fx.install(&p2, &updated).is_ok());
    assert!(fx.install(&p2, &trust).is_err(), "not before the update");
}

#[test]
fn trust_updates_need_a_trusted_root_and_intact_bytes() {
    let fx = Fx::new("update-bad");
    let update = TrustUpdate { update_format: 1, sequence: 1, note: "x".into(), lines: vec![fx.publisher.public().to_line()] };

    // signed by a key that is trusted, but only as a publisher, not a root
    let trust = TrustStore::parse(&format!("{}\n{}\n", fx.root.public().to_root_line(), fx.publisher.public().to_line())).unwrap();
    let by_publisher = fx.d.join("by-publisher.sheaftrust");
    trust_update::build(&update, &[&fx.publisher], &by_publisher).unwrap();
    assert!(matches!(trust_update::read(&by_publisher, &trust), Err(Error::Untrusted(_))));

    // signed by the root, then altered: a revocation can't be smuggled out
    let good = fx.d.join("good.sheaftrust");
    trust_update::build(&update, &[&fx.root], &good).unwrap();
    let mut bytes = std::fs::read(&good).unwrap();
    let i = bytes.windows(9).position(|w| w == b"sheaf-key").unwrap();
    bytes[i] = b'X';
    std::fs::write(&good, &bytes).unwrap();
    assert!(matches!(trust_update::read(&good, &trust), Err(Error::BadSignature(_))));

    // malformed lines are refused when building
    let bad = TrustUpdate { lines: vec!["sheaf-key not-base64 x".into()], ..update };
    assert!(trust_update::build(&bad, &[&fx.root], &fx.d.join("bad.sheaftrust")).is_err());
}

#[test]
fn a_catalogue_shows_certified_publishers_before_download() {
    let fx = Fx::new("catalogue-signers");
    let repo_key = SecretKey::generate("Mirror 2027").unwrap();
    let pub_cert = Certificate::issue(&fx.root, &fx.publisher.public(), &[ROLE_PUBLISHER]).unwrap();
    let repo_cert = Certificate::issue(&fx.root, &repo_key.public(), &[ROLE_REPOSITORY]).unwrap();
    let pack = fx.pack("p.sheafpack", &fx.publisher, std::slice::from_ref(&pub_cert));
    let stranger = SecretKey::generate("Stranger").unwrap();
    let other = fx.pack("other.sheafpack", &stranger, &[]);
    let site = fx.d.join("site");
    // two packs of the same resource, so both appear
    repo::build_with_certs(&[pack, other], &site, "Library", 1, &[&repo_key], &[repo_cert]).unwrap();
    // as a client sees it before downloading: the catalogue only
    std::fs::remove_dir_all(site.join("packs")).unwrap();
    let v = repo::read_index(&site, &fx.root_only(), 0).unwrap();
    assert_eq!(v.index.certificates.len(), 2, "the repository's certificate and the publisher's, once each");
    let mut seen = Vec::new();
    for e in &v.index.packs {
        seen.push(v.pack_signers(e, &fx.root_only()).unwrap());
    }
    seen.sort();
    let stranger_id = sheaf_pack::key_id_hex(&stranger.public().id());
    assert_eq!(seen, [(vec![], vec![stranger_id]), (vec!["Publisher 2027 (certified by Project Root)".to_string()], vec![])]);

    // revoking the publisher shows at once
    let revoked = format!("{}\nrevoked ed25519 {} lost\n", fx.root.public().to_root_line(), fx.publisher.public().to_line().split(' ').nth(2).unwrap());
    let t = TrustStore::parse(&revoked).unwrap();
    let e = v.index.packs.iter().find(|e| e.pack_signers[0] == sheaf_pack::key_id_hex(&fx.publisher.public().id())).unwrap();
    let (known, unknown) = v.pack_signers(e, &t).unwrap();
    assert!(known.is_empty() && unknown[0].starts_with("REVOKED"));
}
