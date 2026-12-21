//! Sheaf repositories (SPEC.md §9.6): a folder that can be served as a
//! static website, copied to a mirror, or carried on a USB stick.
//!
//! ```text
//! <repo>/index.sheafindex          signed catalogue
//! <repo>/packs/<sha256>.sheafpack  packs, named by the SHA-256 of the file
//! ```
//!
//! `index.sheafindex`:
//! ```text
//! "SHEAFIX" 0x01 | u32 LE JSON length (<= 4 MiB) | JSON index |
//! u32 LE signature count (<= 16) | [8-byte key id | 64-byte ed25519 sig]*
//! ```
//! Signatures cover `"sheafindex-signature-v1\0" || JSON bytes`.
//!
//! Trust is layered:
//! - the index is signed by a repository key, so a mirror can't add, remove
//!   or swap files;
//! - each pack still carries its publisher's signature, checked again at
//!   install, so a compromised repository can't alter text either;
//! - the index `sequence` lets clients refuse an older index (a mirror
//!   hiding a correction).
//!
//! Clients download the whole index and choose locally, so a server never
//! learns which resources a user looked at.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::keys::{self, KeyId, SecretKey, TrustStore, key_id_hex};
use crate::{Error, InstallOptions, Installed, Result};

pub const INDEX_MAGIC: &[u8; 8] = b"SHEAFIX\x01";
pub const INDEX_FILE: &str = "index.sheafindex";
pub const PACK_DIR: &str = "packs";
const SIG_CONTEXT: &[u8] = b"sheafindex-signature-v1\0";
const MAX_INDEX: u32 = 4 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    /// Path relative to the repository root: `packs/<pack_sha256>.sheafpack`.
    pub file: String,
    pub pack_sha256: String,
    pub pack_bytes: u64,
    pub resource_id: String,
    pub resource_version: String,
    pub resource_title: String,
    pub license_spdx: String,
    pub sequence: u64,
    pub content_sha256: String,
    /// Key ids (hex) of the pack's signatures, for display before download.
    pub pack_signers: Vec<String>,
    /// The resource's `resource.profile` (bible, commentary, book, ...), so
    /// clients can group what is offered. Absent in older catalogues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_profile: Option<String>,
    /// The resource's `resource.language` (BCP 47). Absent in older catalogues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_language: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Index {
    pub index_format: u32,
    pub repo_name: String,
    /// Increases with every published index; clients refuse to go back.
    pub sequence: u64,
    pub packs: Vec<IndexEntry>,
    /// Certificates (`sheaf-cert` lines) for the repository's signing keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub certificates: Vec<String>,
}

/// A verified index and who signed it.
#[derive(Debug, Clone)]
pub struct VerifiedIndex {
    pub index: Index,
    pub trusted_signers: Vec<String>,
    /// The index's certificates, parsed: for its own signing keys and for
    /// the publishers of the packs it lists.
    pub certificates: Vec<keys::Certificate>,
}

impl VerifiedIndex {
    /// Who signed a listed pack, as the catalogue states it: (trusted signer
    /// names, other key ids). Lets an app show whether a pack is from a
    /// trusted (or root-certified) publisher before downloading it. The
    /// pack's own signatures are what count, at install.
    pub fn pack_signers(&self, e: &IndexEntry, trust: &TrustStore) -> Result<(Vec<String>, Vec<String>)> {
        let mut known = Vec::new();
        let mut unknown = Vec::new();
        for hex in &e.pack_signers {
            let id = parse_key_id(hex);
            match id {
                Some(id) if trust.is_revoked(&id) => unknown.push(format!("REVOKED {hex}")),
                Some(id) => match trust.resolve(&id, keys::ROLE_PUBLISHER, &self.certificates)? {
                    Some(k) => known.push(k.name),
                    None => unknown.push(hex.clone()),
                },
                None => unknown.push(hex.clone()),
            }
        }
        Ok((known, unknown))
    }
}

fn parse_key_id(hex: &str) -> Option<KeyId> {
    if hex.len() != 16 {
        return None;
    }
    let mut id: KeyId = [0; 8];
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(id)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn message(json: &[u8]) -> Vec<u8> {
    let mut m = SIG_CONTEXT.to_vec();
    m.extend_from_slice(json);
    m
}

/// Build a repository in `out_dir` from pack files, signed with `keys`.
/// Packs are checked (manifest/payload consistency) and copied under their
/// content hash. Entries are sorted, so the same inputs give the same index.
pub fn build(packs: &[PathBuf], out_dir: &Path, repo_name: &str, sequence: u64, keys: &[&SecretKey]) -> Result<Index> {
    build_with_certs(packs, out_dir, repo_name, sequence, keys, &[])
}

/// [`build`], carrying certificates for the repository's signing keys.
pub fn build_with_certs(packs: &[PathBuf], out_dir: &Path, repo_name: &str, sequence: u64, keys: &[&SecretKey], certs: &[keys::Certificate]) -> Result<Index> {
    if keys.is_empty() {
        return Err(Error::Key("a repository index must be signed".into()));
    }
    let pack_dir = out_dir.join(PACK_DIR);
    std::fs::create_dir_all(&pack_dir)?;
    let index_path = out_dir.join(INDEX_FILE);
    if index_path.exists() {
        return Err(Error::Exists(index_path));
    }
    let mut entries = Vec::new();
    // the repository keys' certificates, then the packs' (deduplicated), so
    // clients can see who vouches for a pack before downloading it
    let mut cert_lines: Vec<String> = certs.iter().map(keys::Certificate::to_line).collect();
    for p in packs {
        let env = crate::read_envelope(p)?;
        if Sha256::digest(&env.payload).iter().map(|b| format!("{b:02x}")).collect::<String>() != env.manifest.payload_sha256 {
            return Err(Error::PayloadMismatch);
        }
        let bytes = std::fs::read(p)?;
        let sha = sha256_hex(&bytes);
        let rel = format!("{PACK_DIR}/{sha}.sheafpack");
        let dest = out_dir.join(&rel);
        if !dest.exists() {
            std::fs::write(&dest, &bytes)?;
        }
        for c in &env.manifest.certificates {
            if !cert_lines.contains(c) {
                cert_lines.push(c.clone());
            }
        }
        // what kind of resource it is, from its own metadata
        let meta = crate::pack_meta(&env)?;
        let m = env.manifest;
        entries.push(IndexEntry {
            file: rel,
            pack_sha256: sha,
            pack_bytes: bytes.len() as u64,
            resource_id: m.resource_id,
            resource_version: m.resource_version,
            resource_title: m.resource_title,
            license_spdx: m.license_spdx,
            sequence: m.sequence,
            content_sha256: m.content_sha256,
            pack_signers: env.signatures.iter().map(|(id, _)| key_id_hex(id)).collect(),
            resource_profile: meta.get("resource.profile").cloned(),
            resource_language: meta.get("resource.language").cloned(),
        });
    }
    entries.sort_by(|a, b| (&a.resource_id, a.sequence, &a.pack_sha256).cmp(&(&b.resource_id, b.sequence, &b.pack_sha256)));
    entries.dedup_by(|a, b| a.pack_sha256 == b.pack_sha256);
    let index = Index {
        index_format: 1,
        repo_name: repo_name.to_string(),
        sequence,
        packs: entries,
        certificates: cert_lines,
    };
    crate::parse_certificates(&index.certificates)?;
    let json = serde_json::to_vec_pretty(&index)?;
    let msg = message(&json);
    let mut f = std::fs::File::create(&index_path)?;
    f.write_all(INDEX_MAGIC)?;
    f.write_all(&(json.len() as u32).to_le_bytes())?;
    f.write_all(&json)?;
    f.write_all(&(keys.len() as u32).to_le_bytes())?;
    for k in keys {
        f.write_all(&k.public().id())?;
        f.write_all(&k.sign(&msg).to_bytes())?;
    }
    f.sync_all()?;
    Ok(index)
}

/// Read and verify an index. Requires a valid signature by a trusted,
/// non-revoked key; a failing signature by a trusted key is an error.
/// `min_sequence`: refuse indexes older than one already seen.
pub fn read_index(repo: &Path, trust: &TrustStore, min_sequence: u64) -> Result<VerifiedIndex> {
    let path = repo.join(INDEX_FILE);
    let mut f = std::io::BufReader::new(std::fs::File::open(&path)?);
    let mut magic = [0u8; 8];
    f.read_exact(&mut magic).map_err(|_| Error::Corrupt("truncated index".into()))?;
    if &magic != INDEX_MAGIC {
        return Err(Error::BadMagic);
    }
    let mut n4 = [0u8; 4];
    f.read_exact(&mut n4).map_err(|_| Error::Corrupt("truncated index".into()))?;
    let len = u32::from_le_bytes(n4);
    if len == 0 || len > MAX_INDEX {
        return Err(Error::Corrupt(format!("index length {len} out of range")));
    }
    let mut json = vec![0u8; len as usize];
    f.read_exact(&mut json).map_err(|_| Error::Corrupt("truncated index".into()))?;
    f.read_exact(&mut n4).map_err(|_| Error::Corrupt("truncated index".into()))?;
    let n = u32::from_le_bytes(n4);
    if n > crate::MAX_SIGNATURES {
        return Err(Error::Corrupt("too many index signatures".into()));
    }
    let msg = message(&json);
    // certificates for the signing keys travel inside the signed JSON; read
    // only that field now, everything else after the signatures check out
    #[derive(Deserialize)]
    struct CertsOnly {
        #[serde(default)]
        certificates: Vec<String>,
    }
    let certs_only: CertsOnly = serde_json::from_slice(&json).map_err(|e| Error::Corrupt(format!("index: {e}")))?;
    let certs = crate::parse_certificates(&certs_only.certificates)?;
    let mut trusted_signers = Vec::new();
    let mut others = Vec::new();
    for _ in 0..n {
        let mut id: KeyId = [0; 8];
        let mut sig = [0u8; 64];
        f.read_exact(&mut id).map_err(|_| Error::Corrupt("truncated signature".into()))?;
        f.read_exact(&mut sig).map_err(|_| Error::Corrupt("truncated signature".into()))?;
        if trust.is_revoked(&id) {
            others.push(format!("REVOKED key {}", key_id_hex(&id)));
        } else if let Some(k) = trust.resolve(&id, keys::ROLE_REPOSITORY, &certs)? {
            if !keys::verify(&k.key, &msg, &sig) {
                return Err(Error::BadSignature(format!("index, {} ({})", k.name, key_id_hex(&id))));
            }
            trusted_signers.push(k.name.clone());
        } else {
            others.push(format!("unknown key {}", key_id_hex(&id)));
        }
    }
    let mut rest = [0u8; 1];
    if f.read(&mut rest)? != 0 {
        return Err(Error::Corrupt("trailing data after index signatures".into()));
    }
    if trusted_signers.is_empty() {
        return Err(Error::Untrusted(if others.is_empty() { "none".into() } else { others.join(", ") }));
    }
    let index: Index = serde_json::from_slice(&json).map_err(|e| Error::Corrupt(format!("index: {e}")))?;
    if index.index_format != 1 {
        return Err(Error::BadMagic);
    }
    if index.sequence < min_sequence {
        return Err(Error::Downgrade { installed_id: format!("index of {}", index.repo_name), installed: min_sequence, new: index.sequence });
    }
    for e in &index.packs {
        // entries may only name files inside packs/, by their own hash
        if e.file != format!("{PACK_DIR}/{}.sheafpack", e.pack_sha256) || e.pack_sha256.len() != 64 || !e.pack_sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::Unsafe(format!("index entry with unexpected file path {:?}", e.file)));
        }
    }
    Ok(VerifiedIndex { index, trusted_signers, certificates: certs })
}

/// Read a listed pack from the repository and check it against its entry.
fn checked_pack_path(repo: &Path, e: &IndexEntry) -> Result<PathBuf> {
    let path = repo.join(&e.file);
    let meta = std::fs::metadata(&path)?;
    if meta.len() != e.pack_bytes {
        return Err(Error::Unsafe(format!("{}: size {} differs from the signed index ({})", e.file, meta.len(), e.pack_bytes)));
    }
    if sha256_hex(&std::fs::read(&path)?) != e.pack_sha256 {
        return Err(Error::Unsafe(format!("{}: contents differ from the signed index", e.file)));
    }
    Ok(path)
}

/// Result of checking a whole repository.
#[derive(Debug)]
pub struct RepoReport {
    pub index: VerifiedIndex,
    /// (resource id, version, trusted pack signers)
    pub ok: Vec<(String, String, Vec<String>)>,
    /// (file, problem)
    pub problems: Vec<(String, String)>,
}

/// Verify the index and every pack it lists (file hash, and the pack's own
/// signatures against the trust store).
pub fn verify_repo(repo: &Path, trust: &TrustStore, min_sequence: u64) -> Result<RepoReport> {
    let index = read_index(repo, trust, min_sequence)?;
    let mut ok = Vec::new();
    let mut problems = Vec::new();
    for e in &index.index.packs {
        match checked_pack_path(repo, e).and_then(|p| crate::verify(&p, trust)) {
            Ok(v) if v.manifest.resource_id == e.resource_id && v.manifest.content_sha256 == e.content_sha256 => {
                ok.push((e.resource_id.clone(), e.resource_version.clone(), v.trusted_signers))
            }
            Ok(_) => problems.push((e.file.clone(), "pack manifest does not match its index entry".into())),
            Err(err) => problems.push((e.file.clone(), err.to_string())),
        }
    }
    Ok(RepoReport { index, ok, problems })
}

/// Install the newest listed pack of `resource_id` from a repository.
pub fn install_from_repo(repo: &Path, resource_id: &str, out: &Path, opts: &InstallOptions<'_>, min_index_sequence: u64) -> Result<Installed> {
    let index = read_index(repo, opts.trust, min_index_sequence)?;
    let entry = index
        .index
        .packs
        .iter()
        .filter(|e| e.resource_id == resource_id)
        .max_by_key(|e| e.sequence)
        .ok_or_else(|| Error::Corrupt(format!("{resource_id} is not in this repository")))?;
    let path = checked_pack_path(repo, entry)?;
    let installed = crate::install(&path, out, opts)?;
    if installed.verified.manifest.content_sha256 != entry.content_sha256 {
        return Err(Error::Unsafe("installed content differs from the index entry".into()));
    }
    Ok(installed)
}

/// What to change when publishing a new version of a repository.
#[derive(Debug, Default)]
pub struct Update<'a> {
    /// New packs. Each replaces the listed pack of the same resource, and
    /// must have a higher pack sequence than it.
    pub add: &'a [PathBuf],
    /// Resource ids to drop from the catalogue.
    pub remove: &'a [String],
    /// A new name, or keep the current one.
    pub name: Option<&'a str>,
    /// A signed trust update to publish (`trust.sheaftrust`), replacing any
    /// current one. The current one is otherwise kept.
    pub trust_update: Option<&'a Path>,
}

/// Publish the next version of a repository: read the current one at
/// `current` (which must be signed by one of `keys`, with an older
/// sequence), apply `change`, and write a complete new repository to
/// `out_dir`. Files no longer listed are left behind, so `out_dir` can
/// replace the published folder as a whole.
pub fn update(current: &Path, out_dir: &Path, change: &Update<'_>, sequence: u64, keys: &[&SecretKey], certs: &[keys::Certificate]) -> Result<Index> {
    if keys.is_empty() {
        return Err(Error::Key("a repository index must be signed".into()));
    }
    // the current repository is only accepted if our own keys signed it
    let own = TrustStore::parse(&keys.iter().map(|k| k.public().to_line()).collect::<Vec<_>>().join("\n"))?;
    let old = read_index(current, &own, 0)?.index;
    if sequence <= old.sequence {
        return Err(Error::Downgrade { installed_id: format!("index of {}", old.repo_name), installed: old.sequence, new: sequence });
    }
    for id in change.remove {
        if !old.packs.iter().any(|e| &e.resource_id == id) {
            return Err(Error::Corrupt(format!("{id} is not in this repository")));
        }
    }
    let mut keep: Vec<IndexEntry> = old.packs.iter().filter(|e| !change.remove.contains(&e.resource_id)).cloned().collect();
    let mut packs = Vec::new();
    for p in change.add {
        let m = crate::read_envelope(p)?.manifest;
        if let Some(prev) = keep.iter().filter(|e| e.resource_id == m.resource_id).max_by_key(|e| e.sequence)
            && m.sequence <= prev.sequence
        {
            return Err(Error::Downgrade { installed_id: m.resource_id, installed: prev.sequence, new: m.sequence });
        }
        if packs.iter().any(|(id, _): &(String, &PathBuf)| *id == m.resource_id) {
            return Err(Error::Corrupt(format!("{} is added twice", m.resource_id)));
        }
        keep.retain(|e| e.resource_id != m.resource_id);
        packs.push((m.resource_id, p));
    }
    // kept packs are copied from the current repository, checked against its index
    let mut all: Vec<PathBuf> = keep.iter().map(|e| checked_pack_path(current, e)).collect::<Result<_>>()?;
    all.extend(packs.into_iter().map(|(_, p)| p.clone()));
    let name = change.name.unwrap_or(&old.repo_name);
    let index = build_with_certs(&all, out_dir, name, sequence, keys, certs)?;
    let tu = crate::trust_update::FILE_NAME;
    match change.trust_update {
        Some(t) => {
            std::fs::copy(t, out_dir.join(tu))?;
        }
        None if current.join(tu).exists() => {
            std::fs::copy(current.join(tu), out_dir.join(tu))?;
        }
        None => {}
    }
    Ok(index)
}
