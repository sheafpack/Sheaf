//! Pictures (SPEC.md §15): the optional `sheaf_media` table, and the
//! `figure` layer that places a picture in text.
//!
//! Pictures are untrusted data. Only PNG and JPEG are allowed; a picture's
//! bytes must start with its type's signature, and the width and height in
//! its own header must be the ones recorded. Readers check this
//! ([`check_header`]) before handing the bytes to a decoder, and decode with
//! the size limits below.

use rusqlite::{OptionalExtension, params};

use crate::{Error, Resource, Result, Writer};

/// The optional table's DDL.
pub const MEDIA_SQL: &str = include_str!("../../../spec/schema/sheaf-0.3-media.sql");
pub const MEDIA_TABLE: &str = "sheaf_media";
/// Largest width or height, in pixels.
pub const MAX_SIDE: u32 = 8192;
/// Most pixels in one picture (32 Mi: 8192 × 4096).
pub const MAX_PIXELS: u64 = 33_554_432;
/// Largest file, in bytes (16 MiB).
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
/// The layer that places a picture: its value is a `sheaf_media` id.
pub const FIGURE_LAYER: &str = "figure";
/// Metadata key naming the resource's cover picture.
pub const COVER_META: &str = "resource.cover";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaType {
    Png,
    Jpeg,
}

impl MediaType {
    pub fn as_str(self) -> &'static str {
        match self {
            MediaType::Png => "image/png",
            MediaType::Jpeg => "image/jpeg",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "image/png" => Some(MediaType::Png),
            "image/jpeg" => Some(MediaType::Jpeg),
            _ => None,
        }
    }
}

/// A picture's type, width and height from its own header, without decoding
/// it. `None` if the bytes aren't a PNG or JPEG this format accepts.
pub fn sniff(data: &[u8]) -> Option<(MediaType, u32, u32)> {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if data.len() >= 24 && data.starts_with(PNG) {
        // the first chunk must be IHDR, 13 bytes long
        if &data[8..16] != b"\x00\x00\x00\x0dIHDR" {
            return None;
        }
        let w = u32::from_be_bytes(data[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(data[20..24].try_into().ok()?);
        return Some((MediaType::Png, w, h));
    }
    if data.len() >= 4 && data[0] == 0xFF && data[1] == 0xD8 {
        let mut i = 2;
        while i + 4 <= data.len() {
            if data[i] != 0xFF {
                return None;
            }
            let m = data[i + 1];
            // fill bytes, and markers without a length
            if m == 0xFF {
                i += 1;
                continue;
            }
            if m == 0x01 || (0xD0..=0xD7).contains(&m) {
                i += 2;
                continue;
            }
            let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
            if len < 2 {
                return None;
            }
            // start of frame (not DHT C4, JPG C8 or DAC CC)
            if (0xC0..=0xCF).contains(&m) && ![0xC4, 0xC8, 0xCC].contains(&m) {
                let f = data.get(i + 4..i + 9)?;
                let h = u16::from_be_bytes([f[1], f[2]]) as u32;
                let w = u16::from_be_bytes([f[3], f[4]]) as u32;
                return Some((MediaType::Jpeg, w, h));
            }
            if m == 0xDA || m == 0xD9 {
                return None; // image data or the end before any frame header
            }
            i += 2 + len;
        }
    }
    None
}

/// Is this picture one a reader may decode: the type and size recorded, and
/// within the limits?
pub fn check_header(kind: &str, width: i64, height: i64, data: &[u8]) -> std::result::Result<(), String> {
    let want = MediaType::parse(kind).ok_or_else(|| format!("type {kind:?} is not image/png or image/jpeg"))?;
    if data.len() > MAX_BYTES {
        return Err(format!("{} bytes, more than {MAX_BYTES}", data.len()));
    }
    let (t, w, h) = sniff(data).ok_or("the bytes are not a PNG or JPEG")?;
    if t != want {
        return Err(format!("recorded as {kind} but the bytes are {}", t.as_str()));
    }
    if i64::from(w) != width || i64::from(h) != height {
        return Err(format!("recorded as {width}×{height} but its header says {w}×{h}"));
    }
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(format!("{w}×{h} is outside the limits ({MAX_SIDE} a side, {MAX_PIXELS} pixels)"));
    }
    Ok(())
}

/// One picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    pub id: String,
    pub kind: MediaType,
    pub width: u32,
    pub height: u32,
    pub alt: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub data: Vec<u8>,
}

/// What [`Writer::add_media`] is given; width, height and type come from the bytes.
#[derive(Debug, Clone, Default)]
pub struct NewMedia<'a> {
    pub id: &'a str,
    pub alt: &'a str,
    pub license: Option<&'a str>,
    pub attribution: Option<&'a str>,
    pub data: &'a [u8],
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

impl Writer {
    /// Add a picture (creating `sheaf_media` the first time). Its type, width
    /// and height are read from its header; anything outside the limits, or
    /// not a PNG or JPEG, is refused. Ids are ASCII letters, digits, `-`, `_`
    /// and `.`.
    pub fn add_media(&mut self, m: &NewMedia<'_>) -> Result<()> {
        if !valid_id(m.id) {
            return Err(Error::Invalid(format!("picture id {:?}: use ASCII letters, digits, '-', '_' and '.'", m.id)));
        }
        if m.alt.trim().is_empty() {
            return Err(Error::Invalid(format!("picture {}: no alt text", m.id)));
        }
        let (t, w, h) = sniff(m.data).ok_or_else(|| Error::Invalid(format!("picture {}: not a PNG or JPEG", m.id)))?;
        check_header(t.as_str(), i64::from(w), i64::from(h), m.data).map_err(|e| Error::Invalid(format!("picture {}: {e}", m.id)))?;
        let exists: bool = self.conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [MEDIA_TABLE], |r| r.get::<_, i64>(0))? > 0;
        if !exists {
            self.conn.execute_batch(MEDIA_SQL)?;
        }
        self.conn.execute(
            "INSERT INTO sheaf_media (id, type, width, height, alt, license, attribution, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![m.id, t.as_str(), w, h, m.alt, m.license, m.attribution, m.data],
        )?;
        Ok(())
    }
}

impl Resource {
    /// Does this resource hold pictures?
    pub fn has_media(&self) -> Result<bool> {
        Ok(self.conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [MEDIA_TABLE], |r| r.get::<_, i64>(0))? > 0)
    }

    /// A picture by id, checked ([`check_header`]) before it is returned.
    /// `Ok(None)` if there is no such picture.
    pub fn media(&self, id: &str) -> Result<Option<Media>> {
        if !self.has_media()? {
            return Ok(None);
        }
        type Row = (String, i64, i64, String, Option<String>, Option<String>, Vec<u8>);
        let row: Option<Row> = self
            .conn
            .query_row("SELECT type, width, height, alt, license, attribution, data FROM sheaf_media WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
            })
            .optional()?;
        let Some((kind, w, h, alt, license, attribution, data)) = row else { return Ok(None) };
        check_header(&kind, w, h, &data).map_err(|e| Error::Invalid(format!("picture {id}: {e}")))?;
        let kind = MediaType::parse(&kind).expect("checked");
        Ok(Some(Media { id: id.to_string(), kind, width: w as u32, height: h as u32, alt, license, attribution, data }))
    }

    /// Every picture's id, width and height, without the bytes.
    pub fn media_list(&self) -> Result<Vec<(String, u32, u32)>> {
        if !self.has_media()? {
            return Ok(vec![]);
        }
        let mut st = self.conn.prepare("SELECT id, width, height FROM sheaf_media ORDER BY id")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// The picture problems [`Resource::validate`] reports.
    pub(crate) fn media_problems(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        let figure_lid: Option<i64> = self.conn.query_row("SELECT lid FROM sheaf_layer WHERE id = ?1", [FIGURE_LAYER], |r| r.get(0)).optional()?;
        let cover = self.meta(COVER_META)?;
        if !self.has_media()? {
            if figure_lid.is_some_and(|l| self.conn.query_row("SELECT count(*) FROM sheaf_span_attr WHERE lid = ?1", [l], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0) {
                out.push("figures but no sheaf_media table".into());
            }
            if cover.is_some() {
                out.push("resource.cover but no sheaf_media table".into());
            }
            return Ok(out);
        }
        // the table must be the reference one
        let cols: Vec<String> = self.conn.prepare("SELECT name FROM pragma_table_info('sheaf_media') ORDER BY cid")?.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        if cols != ["id", "type", "width", "height", "alt", "license", "attribution", "data"] {
            out.push(format!("sheaf_media has columns {cols:?}, not the reference ones"));
            return Ok(out);
        }
        let mut st = self.conn.prepare("SELECT id, type, width, height, typeof(data), data FROM sheaf_media")?;
        let mut rows = st.query([])?;
        let mut bad = 0;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            let (kind, w, h): (String, i64, i64) = (r.get(1)?, r.get(2)?, r.get(3)?);
            let blob: String = r.get(4)?;
            let problem = if blob != "blob" {
                Some(format!("its data is {blob}, not a blob"))
            } else if !valid_id(&id) {
                Some("its id has characters other than ASCII letters, digits, '-', '_' and '.'".to_string())
            } else {
                let data: Vec<u8> = r.get(5)?;
                check_header(&kind, w, h, &data).err()
            };
            if let Some(p) = problem {
                bad += 1;
                if bad <= 20 {
                    out.push(format!("picture {id:?}: {p}"));
                }
            }
        }
        if let Some(l) = figure_lid {
            let missing: i64 = self.conn.query_row("SELECT count(*) FROM sheaf_span_attr WHERE lid = ?1 AND value NOT IN (SELECT id FROM sheaf_media)", [l], |r| r.get(0))?;
            if missing > 0 {
                out.push(format!("{missing} × figure naming a picture that isn't in sheaf_media"));
            }
        }
        if let Some(c) = cover
            && self.conn.query_row("SELECT count(*) FROM sheaf_media WHERE id = ?1", [&c], |r| r.get::<_, i64>(0))? == 0
        {
            out.push(format!("resource.cover {c:?} isn't in sheaf_media"));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A valid 2×3 PNG (one IHDR, IDAT, IEND).
    pub(crate) fn png(w: u32, h: u32) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        v.extend(w.to_be_bytes());
        v.extend(h.to_be_bytes());
        v.extend([8, 2, 0, 0, 0, 0, 0, 0, 0]);
        v
    }

    fn jpeg(w: u16, h: u16) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46, 0xFF, 0xC0, 0x00, 0x0B, 0x08];
        v.extend(h.to_be_bytes());
        v.extend(w.to_be_bytes());
        v.extend([1, 1, 0x11, 0]);
        v
    }

    #[test]
    fn headers() {
        assert_eq!(sniff(&png(2, 3)), Some((MediaType::Png, 2, 3)));
        assert_eq!(sniff(&jpeg(640, 480)), Some((MediaType::Jpeg, 640, 480)));
        assert_eq!(sniff(b"GIF89a\x01\x00\x01\x00"), None);
        assert_eq!(sniff(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), None);
        assert_eq!(sniff(&png(2, 3)[..20]), None);
        assert!(check_header("image/png", 2, 3, &png(2, 3)).is_ok());
        assert!(check_header("image/png", 3, 3, &png(2, 3)).is_err(), "size must be the header's");
        assert!(check_header("image/jpeg", 2, 3, &png(2, 3)).is_err(), "type must be the bytes'");
        assert!(check_header("image/svg+xml", 2, 3, &png(2, 3)).is_err());
        assert!(check_header("image/png", 9000, 1, &png(9000, 1)).is_err(), "too wide");
        assert!(check_header("image/png", 8192, 8192, &png(8192, 8192)).is_err(), "too many pixels");
        assert!(check_header("image/png", 0, 3, &png(0, 3)).is_err());
    }

    #[test]
    fn written_read_and_validated() {
        let dir = std::env::temp_dir().join(format!("sheaf-media-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("m.sheaf");
        let mut w = Writer::create(&out).unwrap();
        for (k, v) in [("resource.id", "t.m"), ("resource.version", "1"), ("resource.title", "T"), ("resource.language", "en"), ("resource.profile", "book"), ("resource.versification", "book.t"), ("license.spdx", "CC0-1.0"), ("license.permitted_uses", "display"), ("provenance.source", "t"), ("provenance.converter", "t")] {
            w.set_meta(k, v).unwrap();
        }
        w.add_scheme("book.t", "book", "").unwrap();
        w.add_stream("main", "", "").unwrap();
        w.add_layer(&crate::LayerDef { id: FIGURE_LAYER, kind: crate::LayerKind::SpanAttr, search: false, value_scheme: None, description: "picture", license: None, attribution: None }).unwrap();
        assert!(w.add_media(&NewMedia { id: "bad id", alt: "x", data: &png(2, 3), ..Default::default() }).is_err());
        assert!(w.add_media(&NewMedia { id: "gif", alt: "x", data: b"GIF89a\x01\x00\x01\x00\x00\x00", ..Default::default() }).is_err());
        assert!(w.add_media(&NewMedia { id: "noalt", alt: " ", data: &png(2, 3), ..Default::default() }).is_err());
        w.add_media(&NewMedia { id: "map-1", alt: "A map", data: &png(2, 3), attribution: Some("Someone"), ..Default::default() }).unwrap();
        let t = w.push_token("main", "A map of Canaan", "").unwrap();
        w.add_span_attr(FIGURE_LAYER, t, t, "map-1").unwrap();
        w.add_unit("book.t", "1", 1, t, t).unwrap();
        w.set_meta(COVER_META, "map-1").unwrap();
        w.finish().unwrap();
        let r = Resource::open(&out).unwrap();
        assert_eq!(r.validate().unwrap(), Vec::<String>::new());
        let m = r.media("map-1").unwrap().unwrap();
        assert_eq!((m.kind, m.width, m.height, m.alt.as_str(), m.attribution.as_deref()), (MediaType::Png, 2, 3, "A map", Some("Someone")));
        assert_eq!(r.media("nothing").unwrap(), None);
        assert_eq!(r.media_list().unwrap(), [("map-1".to_string(), 2, 3)]);
        drop(r);
        // a file changed afterwards is caught
        let c = rusqlite::Connection::open(&out).unwrap();
        c.execute("UPDATE sheaf_media SET width = 5, height = 1", []).unwrap();
        c.execute("UPDATE sheaf_meta SET value = 'gone' WHERE key = 'resource.cover'", []).unwrap();
        c.execute("UPDATE sheaf_span_attr SET value = 'other'", []).unwrap();
        drop(c);
        let r = Resource::open(&out).unwrap();
        let p = r.validate().unwrap().join("; ");
        assert!(p.contains("recorded as 5×1") && p.contains("figure naming") && p.contains("resource.cover"), "{p}");
        assert!(r.media("map-1").is_err(), "a picture whose header disagrees is never returned");
        drop(r);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
