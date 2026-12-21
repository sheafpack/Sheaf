//! Publisher keys and trust stores (SPEC.md §9.2).
//!
//! - Secret key file: one line `sheaf-secret-key ed25519 <base64 seed> <name>`.
//!   Keep it offline. It is written with mode 0600 on Unix.
//! - Public key / trust line: `sheaf-key ed25519 <base64 public key> <name>`.
//! - Trust store: a text file of trust lines, plus `revoked ed25519 <base64>
//!   <reason>` lines. A revoked key is never trusted, even if listed.
//! - Root line: `sheaf-root ed25519 <base64 public key> <name>`. A root is
//!   kept offline and only vouches for other keys (certificates) and signs
//!   trust updates; it does not sign content itself.
//! - Certificate line: `sheaf-cert ed25519 <base64 subject key> <roles>
//!   <issuer key id> <base64 signature> <subject name>`, where roles is a
//!   comma list of `publisher` and `repository`, or `release` alone (an
//!   application's own releases; see [`ROLE_RELEASE`]). The issuer root signs
//!   `"sheaf-cert-v1\0" || "ed25519 <subject> <roles> <issuer> <name>"`.
//!   Certificates travel inside packs and catalogues, so a new or rotated
//!   signing key is trusted on devices that only know the root.
//! - Key id: the first 8 bytes of SHA-256(public key), shown as 16 hex digits.

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::{Error, Result};

pub type KeyId = [u8; 8];

pub fn key_id(public: &VerifyingKey) -> KeyId {
    let d = Sha256::digest(public.to_bytes());
    d[..8].try_into().expect("8 bytes")
}

pub fn key_id_hex(id: &KeyId) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

/// A publisher's signing key.
pub struct SecretKey {
    pub name: String,
    key: SigningKey,
}

impl SecretKey {
    /// Generate a new key from the operating system's random source.
    pub fn generate(name: &str) -> Result<Self> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|e| Error::Key(format!("no OS randomness: {e}")))?;
        let key = SigningKey::from_bytes(&seed);
        seed.fill(0);
        Ok(SecretKey { name: name.to_string(), key })
    }

    pub fn public(&self) -> PublicKey {
        PublicKey { name: self.name.clone(), key: self.key.verifying_key() }
    }

    pub fn sign(&self, message: &[u8]) -> Signature {
        self.key.sign(message)
    }

    pub fn to_line(&self) -> String {
        format!("sheaf-secret-key ed25519 {} {}", B64.encode(self.key.to_bytes()), self.name)
    }

    pub fn from_line(line: &str) -> Result<Self> {
        let mut it = line.trim().splitn(4, ' ');
        match (it.next(), it.next(), it.next(), it.next()) {
            (Some("sheaf-secret-key"), Some("ed25519"), Some(b64), name) => {
                let bytes: [u8; 32] = B64
                    .decode(b64)
                    .ok()
                    .and_then(|b| b.try_into().ok())
                    .ok_or_else(|| Error::Key("bad secret key encoding".into()))?;
                Ok(SecretKey { name: name.unwrap_or("").trim().to_string(), key: SigningKey::from_bytes(&bytes) })
            }
            _ => Err(Error::Key("not a sheaf-secret-key line".into())),
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        let line = text.lines().find(|l| l.starts_with("sheaf-secret-key")).ok_or_else(|| Error::Key(format!("no secret key in {}", path.display())))?;
        Self::from_line(line)
    }

    /// Write the secret key (mode 0600 on Unix). Refuses to overwrite.
    pub fn save(&self, path: &Path) -> Result<()> {
        if path.exists() {
            return Err(Error::Exists(path.into()));
        }
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        use std::io::Write;
        let mut f = opts.open(path)?;
        writeln!(f, "# Sheaf publisher SECRET key. Keep offline; anyone with this file can sign packages as you.")?;
        writeln!(f, "{}", self.to_line())?;
        Ok(())
    }
}

/// A publisher's public key, with a display name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey {
    pub name: String,
    pub key: VerifyingKey,
}

impl PublicKey {
    pub fn id(&self) -> KeyId {
        key_id(&self.key)
    }

    /// For people to compare over another channel: the first 16 bytes of
    /// SHA-256(public key) in groups of four hex digits. It starts with the
    /// key id, which alone is too short to rule out a look-alike key.
    pub fn fingerprint(&self) -> String {
        let d = Sha256::digest(self.key.to_bytes());
        d[..16].chunks(2).map(|c| format!("{:02x}{:02x}", c[0], c[1])).collect::<Vec<_>>().join(" ")
    }

    pub fn to_line(&self) -> String {
        format!("sheaf-key ed25519 {} {}", B64.encode(self.key.to_bytes()), self.name)
    }

    pub fn to_root_line(&self) -> String {
        format!("sheaf-root ed25519 {} {}", B64.encode(self.key.to_bytes()), self.name)
    }

    fn parse_b64(b64: &str) -> Result<VerifyingKey> {
        let bytes: [u8; 32] = B64.decode(b64).ok().and_then(|b| b.try_into().ok()).ok_or_else(|| Error::Key("bad public key encoding".into()))?;
        VerifyingKey::from_bytes(&bytes).map_err(|e| Error::Key(format!("invalid public key: {e}")))
    }
}

/// Certificates may grant these roles.
pub const ROLE_PUBLISHER: &str = "publisher";
pub const ROLE_REPOSITORY: &str = "repository";
/// May sign an application's own releases (what a release file holds is the
/// application's business). Whoever holds such a key can put code on
/// people's devices, so it is stricter than the others: only a root's
/// certificate grants it, never a `sheaf-key` line, and that certificate
/// grants nothing else.
pub const ROLE_RELEASE: &str = "release";
const CERT_CONTEXT: &[u8] = b"sheaf-cert-v1\0";

/// A root's statement that a key may act in the given roles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificate {
    pub subject: PublicKey,
    pub roles: Vec<String>,
    pub issuer: KeyId,
    sig: [u8; 64],
}

impl Certificate {
    fn body(subject: &PublicKey, roles: &[String], issuer: &KeyId) -> String {
        format!("ed25519 {} {} {} {}", B64.encode(subject.key.to_bytes()), roles.join(","), key_id_hex(issuer), subject.name)
    }

    fn message(&self) -> Vec<u8> {
        let mut m = CERT_CONTEXT.to_vec();
        m.extend_from_slice(Self::body(&self.subject, &self.roles, &self.issuer).as_bytes());
        m
    }

    /// Certify `subject` for `roles` with a root key.
    pub fn issue(root: &SecretKey, subject: &PublicKey, roles: &[&str]) -> Result<Certificate> {
        if roles != [ROLE_RELEASE] && (roles.is_empty() || roles.iter().any(|r| *r != ROLE_PUBLISHER && *r != ROLE_REPOSITORY)) {
            return Err(Error::Key(format!("roles must be {ROLE_PUBLISHER} and/or {ROLE_REPOSITORY}, or {ROLE_RELEASE} alone")));
        }
        if subject.name.trim().is_empty() {
            return Err(Error::Key("a certified key needs a name".into()));
        }
        let mut c = Certificate { subject: subject.clone(), roles: roles.iter().map(|r| r.to_string()).collect(), issuer: root.public().id(), sig: [0; 64] };
        c.sig = root.sign(&c.message()).to_bytes();
        Ok(c)
    }

    pub fn to_line(&self) -> String {
        format!(
            "sheaf-cert ed25519 {} {} {} {} {}",
            B64.encode(self.subject.key.to_bytes()),
            self.roles.join(","),
            key_id_hex(&self.issuer),
            B64.encode(self.sig),
            self.subject.name
        )
    }

    pub fn from_line(line: &str) -> Result<Certificate> {
        let bad = || Error::Key(format!("not a valid sheaf-cert line: {line:?}"));
        let mut it = line.trim().splitn(7, ' ');
        let (Some("sheaf-cert"), Some("ed25519"), Some(subject), Some(roles), Some(issuer), Some(sig), Some(name)) =
            (it.next(), it.next(), it.next(), it.next(), it.next(), it.next(), it.next())
        else {
            return Err(bad());
        };
        let issuer: KeyId = (0..8)
            .map(|i| issuer.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
            .collect::<Option<Vec<u8>>>()
            .filter(|_| issuer.len() == 16)
            .and_then(|v| v.try_into().ok())
            .ok_or_else(bad)?;
        let sig: [u8; 64] = B64.decode(sig).ok().and_then(|b| b.try_into().ok()).ok_or_else(bad)?;
        Ok(Certificate {
            subject: PublicKey { name: name.trim().to_string(), key: PublicKey::parse_b64(subject)? },
            roles: roles.split(',').map(str::to_string).collect(),
            issuer,
            sig,
        })
    }

    pub fn load(path: &Path) -> Result<Certificate> {
        let text = std::fs::read_to_string(path)?;
        let line = text.lines().find(|l| l.starts_with("sheaf-cert")).ok_or_else(|| Error::Key(format!("no certificate in {}", path.display())))?;
        Self::from_line(line)
    }
}

/// Keys a user (or an app, by default) trusts to sign packages.
#[derive(Default, Debug, Clone)]
pub struct TrustStore {
    trusted: Vec<PublicKey>,
    roots: Vec<PublicKey>,
    revoked: Vec<(KeyId, String)>,
}

impl TrustStore {
    pub fn parse(text: &str) -> Result<Self> {
        let mut t = TrustStore::default();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut it = line.splitn(4, ' ');
            match (it.next(), it.next(), it.next(), it.next()) {
                (Some("sheaf-key"), Some("ed25519"), Some(b64), name) => {
                    t.trusted.push(PublicKey { name: name.unwrap_or("").trim().to_string(), key: PublicKey::parse_b64(b64)? });
                }
                (Some("sheaf-root"), Some("ed25519"), Some(b64), name) => {
                    t.roots.push(PublicKey { name: name.unwrap_or("").trim().to_string(), key: PublicKey::parse_b64(b64)? });
                }
                (Some("revoked"), Some("ed25519"), Some(b64), reason) => {
                    t.revoked.push((key_id(&PublicKey::parse_b64(b64)?), reason.unwrap_or("").trim().to_string()));
                }
                _ => return Err(Error::Key(format!("trust store line {}: unrecognised: {line:?}", i + 1))),
            }
        }
        Ok(t)
    }

    pub fn load(path: &Path) -> Result<Self> {
        Self::parse(&std::fs::read_to_string(path)?)
    }

    pub fn add(&mut self, key: PublicKey) {
        self.trusted.push(key);
    }

    /// The trusted, non-revoked key with this id.
    pub fn get(&self, id: &KeyId) -> Option<&PublicKey> {
        if self.is_revoked(id) {
            return None;
        }
        self.trusted.iter().find(|k| k.id() == *id)
    }

    pub fn add_root(&mut self, key: PublicKey) {
        self.roots.push(key);
    }

    /// Trusted roots that are not revoked.
    pub fn roots(&self) -> impl Iterator<Item = &PublicKey> {
        self.roots.iter().filter(|k| !self.is_revoked(&k.id()))
    }

    /// The key behind a signature, if trusted for `role`: listed directly,
    /// or certified for that role by a trusted, unrevoked root. A
    /// certificate whose root signature fails is an error (it was forged
    /// or altered), never silently ignored.
    ///
    /// [`ROLE_RELEASE`] comes only from a certificate for that role alone: a
    /// key listed directly (someone whose books the user reads) must not be
    /// able to replace the application.
    pub fn resolve(&self, id: &KeyId, role: &str, certs: &[Certificate]) -> Result<Option<PublicKey>> {
        if self.is_revoked(id) {
            return Ok(None);
        }
        let release = role == ROLE_RELEASE;
        if !release && let Some(k) = self.get(id) {
            return Ok(Some(k.clone()));
        }
        for c in certs.iter().filter(|c| c.subject.id() == *id && c.roles.iter().any(|r| r == role) && (!release || c.roles.len() == 1)) {
            let Some(root) = self.roots().find(|r| r.id() == c.issuer) else { continue };
            if !verify(&root.key, &c.message(), &c.sig) {
                return Err(Error::BadSignature(format!("certificate for {} claiming to be from {}", c.subject.name, root.name)));
            }
            return Ok(Some(PublicKey { name: format!("{} (certified by {})", c.subject.name, root.name), key: c.subject.key }));
        }
        Ok(None)
    }

    /// This store's revocations with only the given roots and no keys: what
    /// an application checks its own releases against. The roots are those it
    /// was shipped with, so a root the user added for someone's library can't
    /// certify a release key.
    pub fn with_only_roots(&self, roots: impl IntoIterator<Item = PublicKey>) -> TrustStore {
        TrustStore { trusted: Vec::new(), roots: roots.into_iter().collect(), revoked: self.revoked.clone() }
    }

    /// Trusted keys that are not revoked, for showing users whom they trust.
    pub fn trusted_keys(&self) -> impl Iterator<Item = &PublicKey> {
        self.trusted.iter().filter(|k| !self.is_revoked(&k.id()))
    }

    pub fn is_revoked(&self, id: &KeyId) -> bool {
        self.revoked.iter().any(|(r, _)| r == id)
    }

    pub fn revocation_reason(&self, id: &KeyId) -> Option<&str> {
        self.revoked.iter().find(|(r, _)| r == id).map(|(_, why)| why.as_str())
    }
}

/// Verify an ed25519 signature strictly (rejects malleable/weak forms).
pub fn verify(key: &VerifyingKey, message: &[u8], sig: &[u8; 64]) -> bool {
    key.verify_strict(message, &Signature::from_bytes(sig)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_lines_roundtrip_and_trust() {
        let k = SecretKey::generate("Test Publisher").unwrap();
        let k2 = SecretKey::from_line(&k.to_line()).unwrap();
        assert_eq!(k2.name, "Test Publisher");
        assert_eq!(k.public().id(), k2.public().id());
        let sig = k.sign(b"hello").to_bytes();
        assert!(verify(&k.public().key, b"hello", &sig));
        assert!(!verify(&k.public().key, b"hellp", &sig));

        let store = TrustStore::parse(&format!("# comment\n{}\n", k.public().to_line())).unwrap();
        assert!(store.get(&k.public().id()).is_some());
        let pubk = k.public().to_line();
        let b64 = pubk.split(' ').nth(2).unwrap();
        let store = TrustStore::parse(&format!("{pubk}\nrevoked ed25519 {b64} key lost\n")).unwrap();
        assert!(store.get(&k.public().id()).is_none());
        assert_eq!(store.revocation_reason(&k.public().id()), Some("key lost"));
        assert!(TrustStore::parse("garbage line").is_err());
    }
}
