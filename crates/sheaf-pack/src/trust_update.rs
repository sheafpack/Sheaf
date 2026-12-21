//! Signed trust updates (SPEC.md §9.2): how revocations, new roots and new
//! keys reach devices, including ones that are never online. An update
//! travels like a pack (website, mirror, USB, phone to phone) and is
//! accepted only if a root the device already trusts signed it.
//!
//! ```text
//! "SHEAFTU" 0x01 | u32 LE JSON length (<= 1 MiB) | JSON update |
//! u32 LE signature count (<= 16) | [8-byte key id | 64-byte ed25519 sig]*
//! ```
//! Signatures cover `"sheaftrust-signature-v1\0" || JSON bytes`.
//!
//! Applying an update appends its lines to the trust store. Trust can only
//! be withdrawn by `revoked` lines (which always win), never by deleting
//! lines, so a revocation can't be undone by a later or replayed update.
//! Clients keep the highest sequence applied per root and refuse older
//! updates.

use std::io::{Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::keys::{self, KeyId, SecretKey, TrustStore, key_id_hex};
use crate::{Error, Result};

pub const MAGIC: &[u8; 8] = b"SHEAFTU\x01";
pub const FILE_NAME: &str = "trust.sheaftrust";
const SIG_CONTEXT: &[u8] = b"sheaftrust-signature-v1\0";
const MAX_JSON: u32 = 1024 * 1024;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct TrustUpdate {
    pub update_format: u32,
    /// Increases with every update from a root; older ones are refused.
    pub sequence: u64,
    /// Why, for people: "Revoke the 2027 publisher key (lost laptop)".
    pub note: String,
    /// Trust store lines to add: `sheaf-key`, `sheaf-root`, `revoked`.
    pub lines: Vec<String>,
}

/// An update whose signature checked out, and who signed it.
#[derive(Debug, Clone)]
pub struct VerifiedUpdate {
    pub update: TrustUpdate,
    /// Signing roots: (key id hex, name).
    pub signers: Vec<(String, String)>,
}

fn message(json: &[u8]) -> Vec<u8> {
    let mut m = SIG_CONTEXT.to_vec();
    m.extend_from_slice(json);
    m
}

/// Write a trust update signed by the given root keys.
pub fn build(update: &TrustUpdate, roots: &[&SecretKey], out: &Path) -> Result<()> {
    if roots.is_empty() {
        return Err(Error::Key("a trust update must be signed by a root".into()));
    }
    if out.exists() {
        return Err(Error::Exists(out.into()));
    }
    // the lines must be valid trust store lines
    TrustStore::parse(&update.lines.join("\n"))?;
    let json = serde_json::to_vec_pretty(update)?;
    let msg = message(&json);
    let mut f = std::fs::File::create(out)?;
    f.write_all(MAGIC)?;
    f.write_all(&(json.len() as u32).to_le_bytes())?;
    f.write_all(&json)?;
    f.write_all(&(roots.len() as u32).to_le_bytes())?;
    for r in roots {
        f.write_all(&r.public().id())?;
        f.write_all(&r.sign(&msg).to_bytes())?;
    }
    f.sync_all()?;
    Ok(())
}

/// Read and verify an update: at least one valid signature by a trusted,
/// unrevoked root; any failing signature by a trusted root is an error.
pub fn read(path: &Path, trust: &TrustStore) -> Result<VerifiedUpdate> {
    let mut f = std::io::BufReader::new(std::fs::File::open(path)?);
    let short = |_| Error::Corrupt("truncated trust update".into());
    let mut magic = [0u8; 8];
    f.read_exact(&mut magic).map_err(short)?;
    if &magic != MAGIC {
        return Err(Error::BadMagic);
    }
    let mut n4 = [0u8; 4];
    f.read_exact(&mut n4).map_err(short)?;
    let len = u32::from_le_bytes(n4);
    if len == 0 || len > MAX_JSON {
        return Err(Error::Corrupt(format!("trust update length {len} out of range")));
    }
    let mut json = vec![0u8; len as usize];
    f.read_exact(&mut json).map_err(short)?;
    f.read_exact(&mut n4).map_err(short)?;
    let n = u32::from_le_bytes(n4);
    if n > crate::MAX_SIGNATURES {
        return Err(Error::Corrupt("too many signatures".into()));
    }
    let msg = message(&json);
    let mut signers = Vec::new();
    let mut others = Vec::new();
    for _ in 0..n {
        let mut id: KeyId = [0; 8];
        let mut sig = [0u8; 64];
        f.read_exact(&mut id).map_err(short)?;
        f.read_exact(&mut sig).map_err(short)?;
        match trust.roots().find(|r| r.id() == id) {
            Some(root) => {
                if !keys::verify(&root.key, &msg, &sig) {
                    return Err(Error::BadSignature(format!("trust update, root {} ({})", root.name, key_id_hex(&id))));
                }
                signers.push((key_id_hex(&id), root.name.clone()));
            }
            None if trust.is_revoked(&id) => others.push(format!("REVOKED key {}", key_id_hex(&id))),
            // a publisher or repository key can't change trust, even if trusted
            None => others.push(format!("key {} is not a trusted root", key_id_hex(&id))),
        }
    }
    let mut rest = [0u8; 1];
    if f.read(&mut rest)? != 0 {
        return Err(Error::Corrupt("trailing data after signatures".into()));
    }
    if signers.is_empty() {
        return Err(Error::Untrusted(if others.is_empty() { "none".into() } else { others.join(", ") }));
    }
    let update: TrustUpdate = serde_json::from_slice(&json).map_err(|e| Error::Corrupt(format!("trust update: {e}")))?;
    if update.update_format != 1 {
        return Err(Error::BadMagic);
    }
    TrustStore::parse(&update.lines.join("\n"))?;
    Ok(VerifiedUpdate { update, signers })
}

/// The trust store text with an update applied: its lines appended (each
/// once), under a comment saying where they came from.
pub fn apply(trust_text: &str, v: &VerifiedUpdate) -> String {
    let have: std::collections::HashSet<&str> = trust_text.lines().map(str::trim).collect();
    let new: Vec<&String> = v.update.lines.iter().filter(|l| !have.contains(l.trim())).collect();
    let mut out = trust_text.to_string();
    if new.is_empty() {
        return out;
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    let who = v.signers.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ");
    out.push_str(&format!("# trust update {} from {who}: {}\n", v.update.sequence, v.update.note.replace('\n', " ")));
    for l in new {
        out.push_str(l.trim());
        out.push('\n');
    }
    out
}
