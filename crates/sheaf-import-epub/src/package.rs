//! The EPUB container: the zip file, the package document (metadata,
//! manifest, spine) and the table of contents.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use crate::{Error, Meta, Result};

/// Limits on what a file may unpack to: EPUBs are untrusted input.
const MAX_ENTRY: u64 = 64 << 20;
const MAX_TOTAL: u64 = 512 << 20;

pub(crate) struct Zip {
    archive: zip::ZipArchive<std::fs::File>,
    total: u64,
}

impl Zip {
    pub(crate) fn open(path: &Path) -> Result<Zip> {
        let f = std::fs::File::open(path)?;
        let archive = zip::ZipArchive::new(f).map_err(|e| Error::Invalid(format!("{} is not an EPUB (not a zip file: {e})", path.display())))?;
        Ok(Zip { archive, total: 0 })
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.archive.index_for_name(name).is_some()
    }

    pub(crate) fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        let mut f = self.archive.by_name(name).map_err(|_| Error::Invalid(format!("the EPUB has no file {name:?}")))?;
        if f.size() > MAX_ENTRY {
            return Err(Error::Invalid(format!("{name} is too large ({} MB)", f.size() >> 20)));
        }
        let mut buf = Vec::new();
        (&mut f).take(MAX_ENTRY + 1).read_to_end(&mut buf)?;
        if buf.len() as u64 > MAX_ENTRY {
            return Err(Error::Invalid(format!("{name} unpacks to more than {} MB", MAX_ENTRY >> 20)));
        }
        self.total += buf.len() as u64;
        if self.total > MAX_TOTAL {
            return Err(Error::Invalid(format!("the EPUB unpacks to more than {} MB", MAX_TOTAL >> 20)));
        }
        Ok(buf)
    }

    pub(crate) fn text(&mut self, name: &str) -> Result<String> {
        let b = self.read(name)?;
        let s = String::from_utf8(b).map_err(|_| Error::Invalid(format!("{name} is not UTF-8 text")))?;
        Ok(s.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(s))
    }
}

/// Where a link points inside the EPUB: a file and maybe an element id.
pub(crate) type Target = (String, Option<String>);

/// Resolve `href` relative to the file `from`. `None` for links out of the
/// book (web addresses, mail).
pub(crate) fn resolve(from: &str, href: &str) -> Option<Target> {
    if href.contains("://") || href.starts_with("mailto:") || href.starts_with("data:") {
        return None;
    }
    let (path, frag) = match href.split_once('#') {
        Some((p, f)) => (p, Some(percent_decode(f)).filter(|f| !f.is_empty())),
        None => (href, None),
    };
    let path = percent_decode(path.split('?').next().unwrap_or(""));
    if path.is_empty() {
        return Some((from.to_string(), frag));
    }
    let mut parts: Vec<&str> = if path.starts_with('/') { vec![] } else { from.split('/').collect() };
    if !path.starts_with('/') {
        parts.pop(); // the file name
    }
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(p),
        }
    }
    Some((parts.join("/"), frag))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn attr(e: &BytesStart<'_>, name: &str) -> Option<String> {
    e.attributes().flatten().find(|a| a.key.as_ref() == name.as_bytes()).map(|a| {
        let raw = String::from_utf8_lossy(&a.value).into_owned();
        quick_xml::escape::unescape(&raw).map(|c| c.into_owned()).unwrap_or(raw)
    })
}

/// Space-separated tokens of an attribute (`class`, `epub:type`).
pub(crate) fn tokens(e: &BytesStart<'_>, name: &str) -> Vec<String> {
    attr(e, name).map(|v| v.split_whitespace().map(str::to_string).collect()).unwrap_or_default()
}

pub(crate) fn local(e: &BytesStart<'_>) -> String {
    String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase()
}

/// Text of a text or entity event.
pub(crate) fn text_of(ev: &Event<'_>) -> Option<String> {
    match ev {
        Event::Text(t) => Some(t.decode().map(|c| c.into_owned()).unwrap_or_default()),
        Event::CData(t) => Some(t.decode().map(|c| c.into_owned()).unwrap_or_default()),
        Event::GeneralRef(r) => {
            let n = r.decode().map(|c| c.into_owned()).unwrap_or_default();
            Some(sheaf_core::text::decode_char_refs(&format!("&{n};")))
        }
        _ => None,
    }
}

pub(crate) fn reader(s: &str) -> Reader<&[u8]> {
    let mut rd = Reader::from_str(s);
    rd.config_mut().trim_text(false);
    rd
}

/// Refuse a book locked with DRM. Font obfuscation (which only scrambles
/// embedded fonts, and which we leave out anyway) is not DRM.
pub(crate) fn check_not_locked(z: &mut Zip) -> Result<()> {
    if z.has("META-INF/rights.xml") {
        return Err(Error::Locked);
    }
    if !z.has("META-INF/encryption.xml") {
        return Ok(());
    }
    let xml = z.text("META-INF/encryption.xml")?;
    let mut rd = reader(&xml);
    let fonts_only = ["http://www.idpf.org/2008/embedding", "http://ns.adobe.com/pdf/enc#RC"];
    loop {
        match rd.read_event().map_err(|e| Error::Invalid(format!("META-INF/encryption.xml: {e}")))? {
            Event::Start(e) | Event::Empty(e) if local(&e) == "encryptionmethod" => {
                let alg = attr(&e, "Algorithm").unwrap_or_default();
                if !fonts_only.contains(&alg.as_str()) {
                    return Err(Error::Locked);
                }
            }
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

pub(crate) struct Item {
    pub href: String,
    pub media_type: String,
    pub properties: Vec<String>,
}

pub(crate) struct Package {
    pub meta: Meta,
    pub manifest: HashMap<String, Item>,
    /// Content documents in reading order.
    pub spine: Vec<String>,
    pub nav: Option<String>,
    pub ncx: Option<String>,
    pub rtl: bool,
    /// The cover picture's path: EPUB 3's `cover-image` item, or EPUB 2's
    /// `<meta name="cover">`.
    pub cover: Option<String>,
}

pub(crate) fn package(z: &mut Zip) -> Result<Package> {
    let container = z.text("META-INF/container.xml")?;
    let mut rd = reader(&container);
    let mut opf = None;
    loop {
        match rd.read_event().map_err(|e| Error::Invalid(format!("META-INF/container.xml: {e}")))? {
            Event::Start(e) | Event::Empty(e) if local(&e) == "rootfile" && opf.is_none() => opf = attr(&e, "full-path"),
            Event::Eof => break,
            _ => {}
        }
    }
    let opf = opf.ok_or_else(|| Error::Invalid("META-INF/container.xml names no package document".into()))?;
    let xml = z.text(&opf)?;
    let at = |e: quick_xml::Error| Error::Invalid(format!("{opf}: {e}"));
    let mut rd = reader(&xml);
    // metadata elements: (name, id, text, opf:role)
    let mut fields: Vec<(String, Option<String>, String, Option<String>)> = Vec::new();
    // refinements: (#id, property, value)
    let mut refines: Vec<(String, String, String)> = Vec::new();
    // the metadata element being read: (name, id, refines, property, role)
    type Open = (String, Option<String>, Option<String>, Option<String>, Option<String>);
    let mut open: Option<Open> = None;
    let mut buf = String::new();
    let mut in_meta = false;
    let mut manifest = HashMap::new();
    let mut spine_ids = Vec::new();
    let mut ncx_id = None;
    let mut rtl = false;
    let mut cover_id = None;
    loop {
        let ev = rd.read_event().map_err(at)?;
        match &ev {
            Event::Start(e) | Event::Empty(e) => {
                let name = local(e);
                let empty = matches!(ev, Event::Empty(_));
                match name.as_str() {
                    "metadata" => in_meta = true,
                    "meta" if in_meta && attr(e, "name").as_deref() == Some("cover") => cover_id = attr(e, "content"),
                    "item" => {
                        if let (Some(id), Some(href)) = (attr(e, "id"), attr(e, "href")) {
                            let href = resolve(&opf, &href).map(|t| t.0).unwrap_or(href);
                            manifest.insert(id, Item { href, media_type: attr(e, "media-type").unwrap_or_default(), properties: tokens(e, "properties") });
                        }
                    }
                    "spine" => {
                        ncx_id = attr(e, "toc");
                        rtl = attr(e, "page-progression-direction").as_deref() == Some("rtl");
                    }
                    "itemref" => {
                        if let Some(id) = attr(e, "idref") {
                            spine_ids.push(id);
                        }
                    }
                    _ if in_meta && !empty => {
                        let prefixed = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                        let key = if prefixed.starts_with("dc:") || name != "meta" { format!("dc:{name}") } else { "meta".into() };
                        open = Some((key, attr(e, "id"), attr(e, "refines"), attr(e, "property"), attr(e, "opf:role").or_else(|| attr(e, "role"))));
                        buf.clear();
                    }
                    _ => {}
                }
            }
            Event::End(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
                if name == "metadata" {
                    in_meta = false;
                } else if let Some((key, id, refine, property, role)) = open.take() {
                    let text = buf.split_whitespace().collect::<Vec<_>>().join(" ");
                    if key == "meta" {
                        match (refine, property) {
                            (Some(r), Some(p)) => refines.push((r.trim_start_matches('#').to_string(), p, text)),
                            (None, Some(p)) => fields.push((format!("meta:{p}"), id, text, None)),
                            _ => {}
                        }
                    } else {
                        fields.push((key, id, text, role));
                    }
                }
            }
            Event::Eof => break,
            _ => {
                if open.is_some()
                    && let Some(t) = text_of(&ev)
                {
                    buf.push_str(&t);
                }
            }
        }
    }
    let refined = |id: &Option<String>, prop: &str| -> Vec<String> {
        id.as_ref().map(|id| refines.iter().filter(|(r, p, _)| r == id && p == prop).map(|x| x.2.clone()).collect()).unwrap_or_default()
    };
    let values = |k: &str| fields.iter().filter(|f| f.0 == k).collect::<Vec<_>>();
    let titles = values("dc:title");
    let title = titles.iter().find(|f| refined(&f.1, "title-type").iter().any(|t| t == "main")).or(titles.first()).map(|f| f.2.clone()).unwrap_or_default();
    let mut meta = Meta { title, ..Meta::default() };
    for f in values("dc:creator").into_iter().chain(values("dc:contributor")) {
        let mut roles = refined(&f.1, "role");
        roles.extend(f.3.clone());
        let creator = f.0 == "dc:creator";
        if roles.iter().any(|r| r == "trl") {
            meta.translators.push(f.2.clone());
        } else if roles.iter().any(|r| r == "edt") {
            meta.editors.push(f.2.clone());
        } else if creator && (roles.is_empty() || roles.iter().any(|r| r == "aut")) {
            meta.authors.push(f.2.clone());
        }
    }
    meta.language = values("dc:language").first().map(|f| f.2.clone()).unwrap_or_default();
    meta.rights = values("dc:rights").first().map(|f| f.2.clone());
    meta.identifier = values("dc:identifier").first().map(|f| f.2.clone());
    meta.sources = values("dc:source").iter().map(|f| f.2.clone()).collect();
    meta.publisher = values("dc:publisher").first().map(|f| f.2.clone());
    meta.description = values("dc:description").first().map(|f| plain(&f.2)).filter(|d| !d.is_empty());
    meta.modified = values("meta:dcterms:modified").first().map(|f| f.2.clone());
    let spine = spine_ids.iter().filter_map(|id| manifest.get(id)).filter(|i| i.media_type.contains("html")).map(|i| i.href.clone()).collect();
    let nav = manifest.values().find(|i| i.properties.iter().any(|p| p == "nav")).map(|i| i.href.clone());
    let ncx = ncx_id
        .and_then(|id| manifest.get(&id))
        .or_else(|| manifest.values().find(|i| i.media_type == "application/x-dtbncx+xml"))
        .map(|i| i.href.clone());
    let is_picture = |i: &&Item| i.media_type.starts_with("image/");
    let cover = manifest
        .values()
        .find(|i| i.properties.iter().any(|p| p == "cover-image"))
        .or_else(|| cover_id.and_then(|id| manifest.get(&id)))
        .filter(is_picture)
        .map(|i| i.href.clone());
    Ok(Package { meta, manifest, spine, nav, ncx, rtl, cover })
}

/// Plain text of an HTML fragment (a description): block tags become
/// spaces, inline ones nothing.
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('>') else {
            rest = &rest[i..];
            break;
        };
        let tag = rest[i + 1..i + j].trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_ascii_lowercase();
        if matches!(tag.as_str(), "p" | "br" | "div" | "li" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
            out.push(' ');
        }
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    sheaf_core::text::decode_char_refs(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// An entry of the table of contents.
#[derive(Debug, Clone)]
pub(crate) struct TocEntry {
    pub title: String,
    pub depth: usize,
    pub target: Option<Target>,
}

/// The table of contents: the EPUB 3 navigation document, else the EPUB 2
/// NCX. Entries without a link start where their first child starts.
pub(crate) fn toc(z: &mut Zip, p: &Package) -> Result<Vec<TocEntry>> {
    let mut out = match (&p.nav, &p.ncx) {
        (Some(nav), _) => nav_toc(z, nav)?,
        (None, Some(ncx)) => ncx_toc(z, ncx)?,
        (None, None) => return Err(Error::Invalid("the EPUB has no table of contents".into())),
    };
    for i in (0..out.len()).rev() {
        if out[i].target.is_none() {
            out[i].target = out.get(i + 1).filter(|n| n.depth > out[i].depth).and_then(|n| n.target.clone());
        }
    }
    let missing: Vec<String> = out.iter().filter(|e| e.target.is_none()).map(|e| e.title.clone()).collect();
    if !missing.is_empty() {
        return Err(Error::Invalid(format!("contents entries that lead nowhere: {}", missing.join("; "))));
    }
    if out.is_empty() {
        return Err(Error::Invalid("the table of contents is empty".into()));
    }
    Ok(out)
}

fn nav_toc(z: &mut Zip, nav: &str) -> Result<Vec<TocEntry>> {
    let xml = z.text(nav)?;
    let mut rd = reader(&xml);
    let mut out: Vec<TocEntry> = Vec::new();
    let (mut in_toc, mut nav_depth, mut ol) = (false, 0usize, 0usize);
    // the entry whose title is being read
    let mut reading: Option<usize> = None;
    // open `a` and `span` elements inside the entry being read: a label ends with
    // its outermost one, so `<a><span>II</span>: The Maniac</a>` reads whole
    let mut inner = 0usize;
    loop {
        let ev = rd.read_event().map_err(|e| Error::Invalid(format!("{nav}: {e}")))?;
        match &ev {
            Event::Start(e) => {
                let name = local(e);
                if name == "nav" {
                    if in_toc {
                        nav_depth += 1;
                    } else if tokens(e, "epub:type").iter().any(|t| t == "toc") {
                        in_toc = true;
                    }
                } else if in_toc {
                    match name.as_str() {
                        "ol" => ol += 1,
                        "li" => {
                            out.push(TocEntry { title: String::new(), depth: ol.saturating_sub(1), target: None });
                            reading = Some(out.len() - 1);
                            inner = 0;
                        }
                        "span" if reading.is_some() => inner += 1,
                        "a" => {
                            if reading.is_some() {
                                inner += 1;
                            }
                            if let (Some(i), Some(h)) = (reading, attr(e, "href"))
                                && out[i].target.is_none()
                            {
                                out[i].target = resolve(nav, &h);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::End(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
                match name.as_str() {
                    "nav" if in_toc => {
                        if nav_depth == 0 {
                            break;
                        }
                        nav_depth -= 1;
                    }
                    "ol" if in_toc => ol = ol.saturating_sub(1),
                    "a" | "span" if reading.is_some() => {
                        inner = inner.saturating_sub(1);
                        if inner == 0 {
                            reading = None;
                        }
                    }
                    _ => {}
                }
            }
            Event::Empty(_) => {}
            Event::Eof => break,
            _ => {
                if let (Some(i), Some(t)) = (reading, text_of(&ev)) {
                    out[i].title.push_str(&t);
                }
            }
        }
    }
    for e in &mut out {
        e.title = e.title.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    Ok(out)
}

fn ncx_toc(z: &mut Zip, ncx: &str) -> Result<Vec<TocEntry>> {
    let xml = z.text(ncx)?;
    let mut rd = reader(&xml);
    let mut out: Vec<TocEntry> = Vec::new();
    let mut depth = 0usize;
    let mut stack: Vec<usize> = Vec::new();
    let mut in_text = false;
    loop {
        let ev = rd.read_event().map_err(|e| Error::Invalid(format!("{ncx}: {e}")))?;
        match &ev {
            Event::Start(e) | Event::Empty(e) => match local(e).as_str() {
                "navpoint" => {
                    out.push(TocEntry { title: String::new(), depth, target: None });
                    stack.push(out.len() - 1);
                    depth += 1;
                }
                "text" => in_text = !stack.is_empty(),
                "content" => {
                    if let (Some(&i), Some(src)) = (stack.last(), attr(e, "src")) {
                        out[i].target = resolve(ncx, &src);
                    }
                }
                "navlist" | "pagelist" => break,
                _ => {}
            },
            Event::End(e) => match String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase().as_str() {
                "navpoint" => {
                    stack.pop();
                    depth = depth.saturating_sub(1);
                }
                "text" => in_text = false,
                _ => {}
            },
            Event::Eof => break,
            _ => {
                if in_text
                    && let (Some(&i), Some(t)) = (stack.last(), text_of(&ev))
                    && out[i].title.is_empty()
                {
                    out[i].title = t.split_whitespace().collect::<Vec<_>>().join(" ");
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_resolve_against_their_file() {
        assert_eq!(resolve("epub/toc.xhtml", "text/a.xhtml#x"), Some(("epub/text/a.xhtml".into(), Some("x".into()))));
        assert_eq!(resolve("epub/text/a.xhtml", "b.xhtml"), Some(("epub/text/b.xhtml".into(), None)));
        assert_eq!(resolve("epub/text/a.xhtml", "../c%20d.xhtml#n%2D1"), Some(("epub/c d.xhtml".into(), Some("n-1".into()))));
        assert_eq!(resolve("epub/text/a.xhtml", "#n"), Some(("epub/text/a.xhtml".into(), Some("n".into()))));
        assert_eq!(resolve("a.xhtml", "https://example.org/"), None);
    }

    #[test]
    fn descriptions_lose_their_tags() {
        assert_eq!(plain("<p>by <a href=\"x\">John Bunyan</a>, a Puritan.</p><p>Next&amp;more</p>"), "by John Bunyan, a Puritan. Next&more");
    }
}
