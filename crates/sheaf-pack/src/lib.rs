//! Sheaf packs (`.sheafpack`): the signed download form of a `.sheaf`
//! resource (SPEC.md §9).
//!
//! ```text
//! "SHEAFPK" 0x02                8-byte magic, pack format 2
//! u32 LE  manifest length       (<= 64 KiB)
//! JSON    manifest              resource id/version, sequence, sizes, hashes
//! u64 LE  payload length
//! payload zstd frame of:  u32 LE header length | JSON header | body
//! u32 LE  signature count       (<= 16)
//! [8-byte key id | 64-byte ed25519 signature] * count
//! ```
//!
//! Each signature covers `"sheafpack-signature-v1\0" || manifest bytes`. The
//! manifest holds the payload's SHA-256, so the signature covers every byte
//! of content.
//!
//! **Installing** ([`install`]) is ordered so that nothing from an untrusted
//! file is parsed beyond the small manifest until a trusted signature checks
//! out:
//! 1. parse the bounded manifest;
//! 2. check signatures against the trust store;
//! 3. hash the payload;
//! 4. decompress with hard size limits;
//! 5. rebuild the database from the reference schema, never from SQL in
//!    the pack;
//! 6. re-serialise and compare the content hash.
//!
//! Sheaf content is data only: no scripts, no executable code.
//!
//! The body is the content serialised column by column:
//! - for each table in header order, for each column, one value per row
//!   in primary-key order;
//! - `0x00` NULL;
//! - `0x01` + zigzag varint delta from the previous integer in the column;
//! - `0x02` + varint length + UTF-8 text;
//! - `0x03` + 8-byte LE real;
//! - `0x04` + varint length + blob bytes.

pub mod keys;
pub mod repo;
pub mod trust_update;
pub mod unsigned;

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub use keys::{Certificate, KeyId, PublicKey, ROLE_PUBLISHER, ROLE_RELEASE, ROLE_REPOSITORY, SecretKey, TrustStore, key_id_hex};

pub const MAGIC: &[u8; 8] = b"SHEAFPK\x02";
pub const EXTENSION: &str = "sheafpack";
const SIG_CONTEXT: &[u8] = b"sheafpack-signature-v1\0";

/// Hard limits applied before trusting anything in a pack.
pub const MAX_MANIFEST: u32 = 64 * 1024;
pub const MAX_SIGNATURES: u32 = 16;
pub const MAX_PAYLOAD: u64 = 512 * 1024 * 1024;
pub const MAX_UNPACKED: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_INNER_HEADER: usize = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Core(#[from] sheaf_core::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("not a Sheaf pack (bad magic or unsupported pack format)")]
    BadMagic,
    #[error("corrupt or malformed pack: {0}")]
    Corrupt(String),
    #[error("SIGNATURE CHECK FAILED for key {0}: the pack was altered after signing, or the signature is forged")]
    BadSignature(String),
    #[error("not signed by any trusted key (signers: {0}); refusing to install")]
    Untrusted(String),
    #[error("payload does not match the signed manifest: the content was altered")]
    PayloadMismatch,
    #[error("unsafe pack rejected: {0}")]
    Unsafe(String),
    #[error("rebuilt content differs from the packed content")]
    DigestMismatch,
    #[error("output file already exists: {0}")]
    Exists(PathBuf),
    #[error("key error: {0}")]
    Key(String),
    #[error("refusing to replace {installed_id} sequence {installed} with older or equal sequence {new}")]
    Downgrade { installed_id: String, installed: u64, new: u64 },
    #[error("this build cannot create packs (built without the `encode` feature)")]
    NoEncoder,
}

pub type Result<T> = std::result::Result<T, Error>;

/// The signed, uncompressed description of a pack.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub pack_format: u32,
    pub resource_id: String,
    pub resource_version: String,
    pub resource_title: String,
    pub license_spdx: String,
    pub schema_version: i32,
    /// Publisher-chosen, increasing per resource; installs refuse to go back.
    pub sequence: u64,
    /// SHA-256 of the serialised content (reproducible: same content, same hash).
    pub content_sha256: String,
    /// SHA-256 and length of the compressed payload as stored in the pack.
    pub payload_sha256: String,
    pub payload_len: u64,
    /// Exact decompressed size of the payload.
    pub unpacked_len: u64,
    /// Certificates (`sheaf-cert` lines) for the signing keys, so devices
    /// that only trust a root can trust them. Omitted when empty, so packs
    /// without certificates are unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub certificates: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TableHeader {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: u64,
}

/// Header inside the payload.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct InnerHeader {
    pub application_id: i32,
    pub user_version: i32,
    pub page_size: i64,
    pub tables: Vec<TableHeader>,
    pub body_sha256: String,
}

/// A pack's parts, read with size limits but not yet trusted.
pub struct Envelope {
    pub manifest: Manifest,
    pub manifest_bytes: Vec<u8>,
    pub payload: Vec<u8>,
    pub signatures: Vec<(KeyId, [u8; 64])>,
}

/// Outcome of checking signatures.
#[derive(Debug, Clone)]
pub struct Verified {
    pub manifest: Manifest,
    /// Names of trusted keys whose signatures verified.
    pub trusted_signers: Vec<String>,
    /// Key ids of signatures from keys not in the trust store.
    pub unknown_signers: Vec<String>,
    /// Key ids of signatures from revoked keys.
    pub revoked_signers: Vec<String>,
}

// ---------------------------------------------------------------------------
// encoding helpers
// ---------------------------------------------------------------------------

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn get_varint(buf: &[u8], at: &mut usize) -> Result<u64> {
    let mut v = 0u64;
    let mut shift = 0;
    loop {
        let b = *buf.get(*at).ok_or_else(|| Error::Corrupt("truncated varint".into()))?;
        *at += 1;
        v |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Ok(v);
        }
        shift += 7;
        if shift > 63 {
            return Err(Error::Corrupt("varint too long".into()));
        }
    }
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn unzigzag(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Append one value (see the module docs). `prev` is the column's previous integer.
fn put_value(body: &mut Vec<u8>, v: &Value, prev: &mut i64) {
    match v {
        Value::Null => body.push(0),
        Value::Integer(i) => {
            body.push(1);
            put_varint(body, zigzag(i.wrapping_sub(*prev)));
            *prev = *i;
        }
        Value::Text(t) => {
            body.push(2);
            put_varint(body, t.len() as u64);
            body.extend_from_slice(t.as_bytes());
        }
        Value::Real(f) => {
            body.push(3);
            body.extend_from_slice(&f.to_le_bytes());
        }
        Value::Blob(b) => {
            body.push(4);
            put_varint(body, b.len() as u64);
            body.extend_from_slice(b);
        }
    }
}

/// Tables and indexes that are optional or SQLite-internal and never packed.
fn is_optional(name: &str) -> bool {
    name.starts_with("sqlite_")
        || name.starts_with(sheaf_core::INDEX_PREFIX)
        || name == sheaf_core::FTS_TABLE
        || name.starts_with(&format!("{}_", sheaf_core::FTS_TABLE))
}

// ---------------------------------------------------------------------------
// serialisation (deterministic)
// ---------------------------------------------------------------------------

/// Serialise all content tables column by column. Deterministic: the same
/// content always gives the same bytes.
fn serialise(conn: &Connection) -> Result<(Vec<TableHeader>, Vec<u8>)> {
    let names: Vec<(String, String)> = {
        let mut st = conn.prepare("SELECT name, sql FROM sqlite_master WHERE type = 'table' ORDER BY rowid")?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?
    };
    let mut tables = Vec::new();
    let mut body = Vec::new();
    for (name, sql) in names.into_iter().filter(|(n, _)| !is_optional(n)) {
        let columns: Vec<String> = {
            let mut st = conn.prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")?;
            st.query_map([&name], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?
        };
        // one query per table in explicit key order, so all columns share a
        // row order (per-column queries may use different indexes)
        let order = if sql.to_ascii_uppercase().contains("WITHOUT ROWID") {
            let mut st = conn.prepare("SELECT name FROM pragma_table_info(?1) WHERE pk > 0 ORDER BY pk")?;
            let pk: Vec<String> = st.query_map([&name], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
            pk.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ")
        } else {
            "rowid".to_string()
        };
        let select = columns.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ");
        let mut st = conn.prepare(&format!("SELECT {select} FROM \"{name}\" ORDER BY {order}"))?;
        let mut data: Vec<Vec<Value>> = vec![Vec::new(); columns.len()];
        let mut it = st.query([])?;
        while let Some(row) = it.next()? {
            for (i, col) in data.iter_mut().enumerate() {
                col.push(row.get::<_, Value>(i)?);
            }
        }
        let rows = data.first().map_or(0, |c| c.len()) as u64;
        for col in &data {
            let mut prev: i64 = 0;
            for v in col {
                put_value(&mut body, v, &mut prev);
            }
        }
        tables.push(TableHeader { name, columns, rows });
    }
    Ok((tables, body))
}

// ---------------------------------------------------------------------------
// writing packs
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct PackStats {
    pub manifest: Manifest,
    pub tables: usize,
    pub rows: u64,
    pub pack_bytes: u64,
    pub signers: Vec<String>,
}

fn signing_message(manifest_bytes: &[u8]) -> Vec<u8> {
    let mut m = SIG_CONTEXT.to_vec();
    m.extend_from_slice(manifest_bytes);
    m
}

fn write_envelope(out: &Path, manifest_bytes: &[u8], payload: &[u8], sigs: &[(KeyId, [u8; 64])]) -> Result<()> {
    let mut tmp = out.as_os_str().to_owned();
    tmp.push(".partial");
    let tmp = PathBuf::from(tmp);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(MAGIC)?;
        f.write_all(&(manifest_bytes.len() as u32).to_le_bytes())?;
        f.write_all(manifest_bytes)?;
        f.write_all(&(payload.len() as u64).to_le_bytes())?;
        f.write_all(payload)?;
        f.write_all(&(sigs.len() as u32).to_le_bytes())?;
        for (id, sig) in sigs {
            f.write_all(id)?;
            f.write_all(sig)?;
        }
        f.sync_all()?;
    }
    std::fs::rename(&tmp, out)?;
    Ok(())
}

/// Pack a `.sheaf` file, signing with each given key. Optional indexes are
/// never packed. The payload is deterministic for given content and level.
#[cfg(feature = "encode")]
pub fn pack(sheaf: &Path, out: &Path, level: i32, sequence: u64, keys: &[&SecretKey]) -> Result<PackStats> {
    pack_with_certs(sheaf, out, level, sequence, keys, &[])
}

/// [`pack`], carrying certificates for the signing keys in the manifest.
#[cfg(feature = "encode")]
pub fn pack_with_certs(sheaf: &Path, out: &Path, level: i32, sequence: u64, keys: &[&SecretKey], certs: &[Certificate]) -> Result<PackStats> {
    if out.exists() {
        return Err(Error::Exists(out.into()));
    }
    let r = sheaf_core::Resource::open(sheaf)?;
    let conn = r.sql();
    let (tables, body) = serialise(conn)?;
    let inner = InnerHeader {
        application_id: conn.pragma_query_value(None, "application_id", |x| x.get(0))?,
        user_version: conn.pragma_query_value(None, "user_version", |x| x.get(0))?,
        page_size: conn.pragma_query_value(None, "page_size", |x| x.get(0))?,
        body_sha256: sha256_hex(&body),
        tables,
    };
    let json = serde_json::to_vec(&inner)?;
    let mut plain = Vec::with_capacity(4 + json.len() + body.len());
    plain.extend_from_slice(&(json.len() as u32).to_le_bytes());
    plain.extend_from_slice(&json);
    plain.extend_from_slice(&body);
    let payload = zstd::stream::encode_all(&plain[..], level)?;
    let meta = |k: &str| -> Result<String> { Ok(r.meta(k)?.unwrap_or_default()) };
    let manifest = Manifest {
        pack_format: 2,
        resource_id: meta("resource.id")?,
        resource_version: meta("resource.version")?,
        resource_title: meta("resource.title")?,
        license_spdx: meta("license.spdx")?,
        schema_version: inner.user_version,
        sequence,
        content_sha256: inner.body_sha256.clone(),
        payload_sha256: sha256_hex(&payload),
        payload_len: payload.len() as u64,
        unpacked_len: plain.len() as u64,
        certificates: certs.iter().map(Certificate::to_line).collect(),
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    let msg = signing_message(&manifest_bytes);
    let sigs: Vec<(KeyId, [u8; 64])> = keys.iter().map(|k| (k.public().id(), k.sign(&msg).to_bytes())).collect();
    write_envelope(out, &manifest_bytes, &payload, &sigs)?;
    Ok(PackStats {
        tables: inner.tables.len(),
        rows: inner.tables.iter().map(|t| t.rows).sum(),
        pack_bytes: std::fs::metadata(out)?.len(),
        signers: keys.iter().map(|k| k.name.clone()).collect(),
        manifest,
    })
}

#[cfg(not(feature = "encode"))]
pub fn pack(_sheaf: &Path, _out: &Path, _level: i32, _sequence: u64, _keys: &[&SecretKey]) -> Result<PackStats> {
    Err(Error::NoEncoder)
}

#[cfg(not(feature = "encode"))]
pub fn pack_with_certs(_sheaf: &Path, _out: &Path, _level: i32, _sequence: u64, _keys: &[&SecretKey], _certs: &[Certificate]) -> Result<PackStats> {
    Err(Error::NoEncoder)
}

/// Add a signature (e.g. an endorsement by a second publisher) to a pack.
/// The payload is checked against the manifest first: never sign content
/// that doesn't match what the manifest claims.
pub fn add_signature(pack_path: &Path, out: &Path, key: &SecretKey) -> Result<()> {
    if out.exists() && out != pack_path {
        return Err(Error::Exists(out.into()));
    }
    let mut env = read_envelope(pack_path)?;
    check_payload(&env)?;
    let id = key.public().id();
    if env.signatures.iter().any(|(k, _)| *k == id) {
        return Err(Error::Key(format!("already signed by key {}", key_id_hex(&id))));
    }
    if env.signatures.len() as u32 >= MAX_SIGNATURES {
        return Err(Error::Key("too many signatures".into()));
    }
    env.signatures.push((id, key.sign(&signing_message(&env.manifest_bytes)).to_bytes()));
    write_envelope(out, &env.manifest_bytes, &env.payload, &env.signatures)
}

// ---------------------------------------------------------------------------
// reading and verifying
// ---------------------------------------------------------------------------

fn read_exact_vec(f: &mut impl Read, n: usize) -> Result<Vec<u8>> {
    let mut v = vec![0u8; n];
    f.read_exact(&mut v).map_err(|_| Error::Corrupt("truncated pack".into()))?;
    Ok(v)
}

/// Read a pack's parts with strict size limits. Nothing is trusted yet.
pub fn read_envelope(path: &Path) -> Result<Envelope> {
    let file_len = std::fs::metadata(path)?.len();
    let mut f = std::io::BufReader::new(std::fs::File::open(path)?);
    let magic = read_exact_vec(&mut f, 8)?;
    if magic != MAGIC {
        return Err(Error::BadMagic);
    }
    let mlen = u32::from_le_bytes(read_exact_vec(&mut f, 4)?.try_into().unwrap());
    if mlen == 0 || mlen > MAX_MANIFEST {
        return Err(Error::Corrupt(format!("manifest length {mlen} out of range")));
    }
    let manifest_bytes = read_exact_vec(&mut f, mlen as usize)?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes).map_err(|e| Error::Corrupt(format!("manifest: {e}")))?;
    if manifest.pack_format != 2 {
        return Err(Error::BadMagic);
    }
    let plen = u64::from_le_bytes(read_exact_vec(&mut f, 8)?.try_into().unwrap());
    if plen > MAX_PAYLOAD || plen != manifest.payload_len || plen > file_len {
        return Err(Error::Corrupt(format!("payload length {plen} invalid")));
    }
    let payload = read_exact_vec(&mut f, plen as usize)?;
    let n = u32::from_le_bytes(read_exact_vec(&mut f, 4)?.try_into().unwrap());
    if n > MAX_SIGNATURES {
        return Err(Error::Corrupt(format!("{n} signatures (max {MAX_SIGNATURES})")));
    }
    let mut signatures = Vec::new();
    for _ in 0..n {
        let id: KeyId = read_exact_vec(&mut f, 8)?.try_into().unwrap();
        let sig: [u8; 64] = read_exact_vec(&mut f, 64)?.try_into().unwrap();
        signatures.push((id, sig));
    }
    let mut rest = [0u8; 1];
    if f.read(&mut rest)? != 0 {
        return Err(Error::Corrupt("trailing data after signatures".into()));
    }
    Ok(Envelope { manifest, manifest_bytes, payload, signatures })
}

/// How many signatures a pack carries, read without loading its payload:
/// enough to tell a pack nobody signed (the user's own, [`unsigned`]) from
/// one to verify. Nothing about the pack is checked here.
pub fn signature_count(path: &Path) -> Result<u32> {
    use std::io::{Seek, SeekFrom};
    let file_len = std::fs::metadata(path)?.len();
    let mut f = std::io::BufReader::new(std::fs::File::open(path)?);
    if read_exact_vec(&mut f, 8)? != MAGIC {
        return Err(Error::BadMagic);
    }
    let mlen = u32::from_le_bytes(read_exact_vec(&mut f, 4)?.try_into().unwrap());
    if mlen == 0 || mlen > MAX_MANIFEST {
        return Err(Error::Corrupt(format!("manifest length {mlen} out of range")));
    }
    f.seek_relative(mlen as i64)?;
    let plen = u64::from_le_bytes(read_exact_vec(&mut f, 8)?.try_into().unwrap());
    if plen > MAX_PAYLOAD || 12 + mlen as u64 + 8 + plen + 4 > file_len {
        return Err(Error::Corrupt(format!("payload length {plen} invalid")));
    }
    f.seek(SeekFrom::Start(12 + mlen as u64 + 8 + plen))?;
    let n = u32::from_le_bytes(read_exact_vec(&mut f, 4)?.try_into().unwrap());
    if n > MAX_SIGNATURES {
        return Err(Error::Corrupt(format!("{n} signatures (max {MAX_SIGNATURES})")));
    }
    Ok(n)
}

/// Check every signature against the trust store. A signature by a
/// trusted key that fails to verify is an error: the pack was altered.
pub fn check_signatures(env: &Envelope, trust: &TrustStore) -> Result<Verified> {
    let msg = signing_message(&env.manifest_bytes);
    let certs = parse_certificates(&env.manifest.certificates)?;
    let mut v = Verified { manifest: env.manifest.clone(), trusted_signers: vec![], unknown_signers: vec![], revoked_signers: vec![] };
    for (id, sig) in &env.signatures {
        if trust.is_revoked(id) {
            v.revoked_signers.push(key_id_hex(id));
        } else if let Some(k) = trust.resolve(id, keys::ROLE_PUBLISHER, &certs)? {
            if !keys::verify(&k.key, &msg, sig) {
                return Err(Error::BadSignature(format!("{} ({})", k.name, key_id_hex(id))));
            }
            v.trusted_signers.push(k.name.clone());
        } else {
            v.unknown_signers.push(key_id_hex(id));
        }
    }
    Ok(v)
}

/// Parse certificate lines; a malformed one is an error.
pub(crate) fn parse_certificates(lines: &[String]) -> Result<Vec<Certificate>> {
    if lines.len() > 32 {
        return Err(Error::Corrupt("too many certificates".into()));
    }
    lines.iter().map(|l| Certificate::from_line(l)).collect()
}

fn check_payload(env: &Envelope) -> Result<()> {
    if sha256_hex(&env.payload) != env.manifest.payload_sha256 {
        return Err(Error::PayloadMismatch);
    }
    Ok(())
}

/// Verify a pack: signatures, then that the payload matches the signed
/// manifest. Requires at least one trusted signature.
pub fn verify(pack_path: &Path, trust: &TrustStore) -> Result<Verified> {
    let env = read_envelope(pack_path)?;
    let v = check_signatures(&env, trust)?;
    if v.trusted_signers.is_empty() {
        return Err(untrusted(&v));
    }
    check_payload(&env)?;
    Ok(v)
}

fn untrusted(v: &Verified) -> Error {
    let mut who: Vec<String> = v.unknown_signers.iter().map(|k| format!("unknown key {k}")).collect();
    who.extend(v.revoked_signers.iter().map(|k| format!("REVOKED key {k}")));
    if who.is_empty() {
        who.push("none".into());
    }
    Error::Untrusted(who.join(", "))
}

/// Decompress with hard limits (pure-Rust ruzstd).
fn decompress(env: &Envelope) -> Result<Vec<u8>> {
    let want = env.manifest.unpacked_len;
    if want > MAX_UNPACKED {
        return Err(Error::Unsafe(format!("declared unpacked size {want} exceeds limit")));
    }
    let mut src = &env.payload[..];
    let dec = ruzstd::decoding::StreamingDecoder::new(&mut src).map_err(|e| Error::Corrupt(e.to_string()))?;
    let mut plain = Vec::with_capacity(want.min(256 * 1024 * 1024) as usize);
    // read at most one byte more than declared, to detect a lying manifest
    dec.take(want + 1).read_to_end(&mut plain).map_err(|e| Error::Corrupt(format!("decompression: {e}")))?;
    if plain.len() as u64 != want {
        return Err(Error::Unsafe(format!("payload decompresses to {} bytes, manifest says {want}", plain.len())));
    }
    Ok(plain)
}

// ---------------------------------------------------------------------------
// installing
// ---------------------------------------------------------------------------

/// What an install did.
#[derive(Debug)]
pub struct Installed {
    pub verified: Verified,
    pub tables: usize,
    pub rows: u64,
}

/// Installation policy.
pub struct InstallOptions<'a> {
    pub trust: &'a TrustStore,
    /// Accept packs with no trusted signature (development only).
    pub allow_unsigned: bool,
    /// Replace an existing installed file (only with a higher sequence).
    pub replace: bool,
}

/// Sidecar written next to an installed file: the manifest and who signed it.
fn sidecar(out: &Path) -> PathBuf {
    let mut s = out.as_os_str().to_owned();
    s.push(".manifest.json");
    PathBuf::from(s)
}

#[derive(Serialize, Deserialize)]
struct InstallRecord {
    manifest: Manifest,
    trusted_signers: Vec<String>,
}

/// Verify and install a pack as a `.sheaf` file. See the module docs for
/// the order of checks.
pub fn install(pack_path: &Path, out: &Path, opts: &InstallOptions<'_>) -> Result<Installed> {
    let env = read_envelope(pack_path)?;
    let verified = check_signatures(&env, opts.trust)?;
    if verified.trusted_signers.is_empty() && !opts.allow_unsigned {
        return Err(untrusted(&verified));
    }
    check_payload(&env)?;
    if out.exists() {
        if !opts.replace {
            return Err(Error::Exists(out.into()));
        }
        let rec: InstallRecord = serde_json::from_slice(&std::fs::read(sidecar(out))?)
            .map_err(|e| Error::Corrupt(format!("installed manifest record: {e}")))?;
        if rec.manifest.resource_id != env.manifest.resource_id {
            return Err(Error::Unsafe(format!("{} is {}, not {}", out.display(), rec.manifest.resource_id, env.manifest.resource_id)));
        }
        if env.manifest.sequence <= rec.manifest.sequence {
            return Err(Error::Downgrade { installed_id: rec.manifest.resource_id, installed: rec.manifest.sequence, new: env.manifest.sequence });
        }
    }
    let plain = decompress(&env)?;
    let (header, body) = split_payload(&plain, &env.manifest)?;
    let mut tmp = out.as_os_str().to_owned();
    tmp.push(".partial");
    let tmp = PathBuf::from(tmp);
    if tmp.exists() {
        std::fs::remove_file(&tmp)?;
    }
    let result = rebuild(&header, body, &tmp);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, out)?;
    let rec = InstallRecord { manifest: env.manifest.clone(), trusted_signers: verified.trusted_signers.clone() };
    std::fs::write(sidecar(out), serde_json::to_vec_pretty(&rec)?)?;
    Ok(Installed { tables: header.tables.len(), rows: header.tables.iter().map(|t| t.rows).sum(), verified })
}

/// The inner header and body of a decompressed payload, checked against the
/// manifest's content address.
fn split_payload<'a>(plain: &'a [u8], manifest: &Manifest) -> Result<(InnerHeader, &'a [u8])> {
    if plain.len() < 4 {
        return Err(Error::Corrupt("missing header".into()));
    }
    let hlen = u32::from_le_bytes(plain[..4].try_into().unwrap()) as usize;
    if hlen > MAX_INNER_HEADER || 4 + hlen > plain.len() {
        return Err(Error::Corrupt("bad inner header length".into()));
    }
    let header: InnerHeader = serde_json::from_slice(&plain[4..4 + hlen]).map_err(|e| Error::Corrupt(format!("inner header: {e}")))?;
    let body = &plain[4 + hlen..];
    if sha256_hex(body) != header.body_sha256 || header.body_sha256 != manifest.content_sha256 {
        return Err(Error::PayloadMismatch);
    }
    Ok((header, body))
}

/// A pack's `sheaf_meta` rows (key → value), read from its payload without
/// installing it: repositories list each resource's profile and language in
/// their catalogue from these. The pack is not verified here, and nothing is
/// written or executed.
pub fn pack_meta(env: &Envelope) -> Result<std::collections::BTreeMap<String, String>> {
    check_payload(env)?;
    let plain = decompress(env)?;
    let (header, body) = split_payload(&plain, &env.manifest)?;
    let mut out = std::collections::BTreeMap::new();
    for (t, cols) in decode_tables(&header, body)? {
        if t.name != "sheaf_meta" {
            continue;
        }
        let (Some(k), Some(v)) = (t.columns.iter().position(|c| c == "key"), t.columns.iter().position(|c| c == "value")) else {
            return Err(Error::Corrupt("sheaf_meta has no key and value columns".into()));
        };
        for i in 0..t.rows as usize {
            if let (Value::Text(k), Value::Text(v)) = (&cols[k][i], &cols[v][i]) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    Ok(out)
}

use sheaf_core::valid_layer_column;

/// Decode a payload body into each table's columns, with allocation bounded
/// by the body size.
fn decode_tables(header: &InnerHeader, body: &[u8]) -> Result<Vec<(TableHeader, Vec<Vec<Value>>)>> {
    let mut at = 0usize;
    let mut decoded: Vec<(TableHeader, Vec<Vec<Value>>)> = Vec::new();
    for t in &header.tables {
        let cells = (t.rows as u128) * (t.columns.len() as u128);
        if cells > (body.len() - at) as u128 {
            return Err(Error::Corrupt(format!("table {} claims more values than the body holds", t.name)));
        }
        let n = t.rows as usize;
        let mut cols: Vec<Vec<Value>> = Vec::with_capacity(t.columns.len());
        for _ in &t.columns {
            let mut vals = Vec::with_capacity(n);
            let mut prev: i64 = 0;
            for _ in 0..n {
                let tag = *body.get(at).ok_or_else(|| Error::Corrupt(format!("truncated data in {}", t.name)))?;
                at += 1;
                vals.push(match tag {
                    0 => Value::Null,
                    1 => {
                        let i = prev.wrapping_add(unzigzag(get_varint(body, &mut at)?));
                        prev = i;
                        Value::Integer(i)
                    }
                    2 | 4 => {
                        let len = get_varint(body, &mut at)? as usize;
                        let end = at.checked_add(len).filter(|e| *e <= body.len()).ok_or_else(|| Error::Corrupt("truncated value".into()))?;
                        let bytes = body[at..end].to_vec();
                        at = end;
                        if tag == 2 {
                            Value::Text(String::from_utf8(bytes).map_err(|_| Error::Corrupt("invalid UTF-8".into()))?)
                        } else {
                            Value::Blob(bytes)
                        }
                    }
                    3 => {
                        let b: [u8; 8] = body.get(at..at + 8).ok_or_else(|| Error::Corrupt("truncated real".into()))?.try_into().unwrap();
                        at += 8;
                        Value::Real(f64::from_le_bytes(b))
                    }
                    x => return Err(Error::Corrupt(format!("unknown value tag {x}"))),
                });
            }
            cols.push(vals);
        }
        decoded.push((t.clone(), cols));
    }
    if at != body.len() {
        return Err(Error::Corrupt(format!("{} trailing bytes", body.len() - at)));
    }
    Ok(decoded)
}

/// Rebuild a database from decoded content using only the reference schema.
/// No SQL from the pack is ever executed.
fn rebuild(header: &InnerHeader, body: &[u8], path: &Path) -> Result<()> {
    if header.application_id != sheaf_core::APPLICATION_ID {
        return Err(Error::Unsafe(format!("application_id {:#x} is not Sheaf", header.application_id)));
    }
    if header.user_version != sheaf_core::SCHEMA_VERSION {
        return Err(Error::Unsafe(format!("schema version {} not supported by this installer", header.user_version)));
    }
    let page_size = if [1024, 2048, 4096, 8192, 16384, 32768, 65536].contains(&header.page_size) { header.page_size } else { 8192 };

    let decoded = decode_tables(header, body)?;

    // the reference schema only
    let conn = Connection::open(path)?;
    conn.execute_batch(&format!("PRAGMA page_size = {page_size}; PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF;"))?;
    conn.execute_batch(sheaf_core::SCHEMA_SQL)?;
    // optional tables of the reference schema, created only when the pack
    // has them, so packs without them rebuild to the same bytes as before
    for (name, ddl) in sheaf_core::OPTIONAL_TABLES {
        if decoded.iter().any(|(t, _)| t.name == *name) {
            conn.execute_batch(ddl)?;
        }
    }
    let known: HashMap<String, HashSet<String>> = {
        let mut st = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
        let names: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        let mut m = HashMap::new();
        for n in names {
            let mut st = conn.prepare("SELECT name FROM pragma_table_info(?1)")?;
            let cols: HashSet<String> = st.query_map([&n], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
            m.insert(n, cols);
        }
        m
    };
    // columns of token-col layers, as declared in the pack's sheaf_layer data
    let declared_cols: HashSet<String> = decoded
        .iter()
        .find(|(t, _)| t.name == "sheaf_layer")
        .map(|(t, cols)| {
            let kind = t.columns.iter().position(|c| c == "kind");
            let col = t.columns.iter().position(|c| c == "col");
            match (kind, col) {
                (Some(k), Some(c)) => (0..t.rows as usize)
                    .filter(|&i| matches!(&cols[k][i], Value::Text(s) if s == "token-col"))
                    .filter_map(|i| match &cols[c][i] {
                        Value::Text(s) => Some(s.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => HashSet::new(),
            }
        })
        .unwrap_or_default();
    let mut seen = HashSet::new();
    for (t, _) in &decoded {
        if !seen.insert(t.name.clone()) {
            return Err(Error::Unsafe(format!("table {} appears twice", t.name)));
        }
        let Some(cols) = known.get(&t.name) else {
            return Err(Error::Unsafe(format!("unknown table {:?}", t.name)));
        };
        for c in &t.columns {
            if cols.contains(c) {
                continue;
            }
            if t.name == "sheaf_token" && valid_layer_column(c) && declared_cols.contains(c) {
                conn.execute_batch(&format!("ALTER TABLE sheaf_token ADD COLUMN {c} TEXT"))?;
            } else {
                return Err(Error::Unsafe(format!("unexpected column {:?} in {}", c, t.name)));
            }
        }
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; BEGIN")?;
    for (t, cols) in &decoded {
        let names = t.columns.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ");
        let marks = (1..=t.columns.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
        let mut ins = conn.prepare(&format!("INSERT INTO \"{}\" ({names}) VALUES ({marks})", t.name))?;
        for i in 0..t.rows as usize {
            ins.execute(params_from_iter(cols.iter().map(|c| &c[i])))?;
        }
    }
    sheaf_core::create_views(&conn)?;
    conn.execute_batch("COMMIT; PRAGMA journal_mode = DELETE;")?;
    // prove the round trip
    let (_, again) = serialise(&conn)?;
    if sha256_hex(&again) != header.body_sha256 {
        return Err(Error::DigestMismatch);
    }
    // and that the result is a valid Sheaf file
    drop(conn);
    let problems = sheaf_core::Resource::open(path)?.validate()?;
    if !problems.is_empty() {
        return Err(Error::Unsafe(format!("installed file fails validation: {}", problems.join("; "))));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_and_zigzag() {
        for v in [0i64, 1, -1, 63, -64, 1 << 40, i64::MIN, i64::MAX] {
            let mut b = Vec::new();
            put_varint(&mut b, zigzag(v));
            let mut at = 0;
            assert_eq!(unzigzag(get_varint(&b, &mut at).unwrap()), v);
            assert_eq!(at, b.len());
        }
    }

    #[test]
    fn layer_column_names() {
        assert!(valid_layer_column("l_strongs"));
        assert!(valid_layer_column("l_morph_oshb"));
        assert!(!valid_layer_column("l_"));
        assert!(!valid_layer_column("text"));
        assert!(!valid_layer_column("l_x; DROP TABLE t"));
        assert!(!valid_layer_column("L_X"));
    }
}
