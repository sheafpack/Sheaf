//! Pictures for import (SPEC.md §15): checked, and converted to PNG or
//! JPEG when they are something else.
//!
//! Source pictures are untrusted: each is decoded here with limits, so a
//! picture that is damaged, or that claims a huge size, fails the import
//! instead of reaching a reader. PNG and JPEG files within the limits are
//! kept as they are (their own compression, no loss); anything else is
//! drawn and encoded again.

use std::io::Cursor;

use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use sheaf_core::media::{MAX_BYTES, MAX_PIXELS, MAX_SIDE, MediaType, check_header, sniff};

/// A converted picture's longest side, when the source has no size of its
/// own (SVG) or is larger than the format allows.
pub const DRAW_SIDE: u32 = 2400;
/// A PDF's longest side (a map): its text is sharp at this size, and the
/// shading in maps is coarser.
pub const PDF_SIDE: u32 = 1600;
/// JPEG quality for pictures encoded again.
const QUALITY: u8 = 88;

fn limits() -> Limits {
    let mut l = Limits::default();
    l.max_image_width = Some(MAX_SIDE * 4);
    l.max_image_height = Some(MAX_SIDE * 4);
    l.max_alloc = Some(512 * 1024 * 1024);
    l
}

/// What a source picture is, from its bytes (never its name).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
    Gif,
    Svg,
    Pdf,
}

pub fn kind_of(data: &[u8]) -> Option<Kind> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(Kind::Png);
    }
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(Kind::Jpeg);
    }
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        return Some(Kind::Gif);
    }
    if data.starts_with(b"%PDF-") {
        return Some(Kind::Pdf);
    }
    let head = String::from_utf8_lossy(&data[..data.len().min(4096)]);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    if (head.starts_with("<?xml") || head.starts_with("<svg") || head.starts_with("<!--") || head.starts_with("<!DOCTYPE svg")) && head.contains("<svg") {
        return Some(Kind::Svg);
    }
    None
}

/// The picture as PNG or JPEG bytes that [`sheaf_core`] accepts.
pub fn convert(data: &[u8]) -> Result<Vec<u8>, String> {
    convert_within(data, DRAW_SIDE, false)
}

/// The longest side of a cover: it is shown small, and at most a screen's size.
pub const COVER_SIDE: u32 = 1200;

/// A cover, made no larger than [`COVER_SIDE`].
pub fn convert_cover(data: &[u8]) -> Result<Vec<u8>, String> {
    convert_within(data, COVER_SIDE, true)
}

/// `side`: the longest side an SVG is drawn at; with `shrink`, also the
/// longest side of any picture (larger ones are made smaller).
fn convert_within(data: &[u8], side: u32, shrink: bool) -> Result<Vec<u8>, String> {
    match kind_of(data).ok_or("not a PNG, JPEG, GIF, SVG or PDF picture")? {
        Kind::Png | Kind::Jpeg => {
            let img = decode(data)?;
            let (t, w, h) = sniff(data).ok_or("its header can't be read")?;
            let small = !shrink || w.max(h) <= side;
            if small && check_header(t.as_str(), i64::from(w), i64::from(h), data).is_ok() && (img.width(), img.height()) == (w, h) {
                return Ok(data.to_vec());
            }
            let sound = check_header(t.as_str(), i64::from(w), i64::from(h), data).is_ok() && (img.width(), img.height()) == (w, h);
            let out = encode(fit(img, side, shrink), t == MediaType::Jpeg)?;
            // made smaller but no lighter (a plain generated cover): keep the original
            Ok(if sound && out.len() >= data.len() { data.to_vec() } else { out })
        }
        Kind::Gif => encode(fit(decode(data)?, side, shrink), false),
        Kind::Svg => svg(data, side),
        Kind::Pdf => pdf(data, side.min(PDF_SIDE)),
    }
}

/// Draw a one-page PDF (a map) with its longest side `side`, on white.
/// Several pages are refused: which one is the picture?
fn pdf(data: &[u8], side: u32) -> Result<Vec<u8>, String> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf;
    use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
    let pdf = Pdf::new(data.to_vec()).map_err(|e| format!("the PDF can't be read: {e:?}"))?;
    let pages = pdf.pages();
    if pages.len() != 1 {
        return Err(format!("the PDF has {} pages, not one picture", pages.len()));
    }
    let page = &pages[0];
    let (w, h) = page.render_dimensions();
    if !(w > 0.0 && h > 0.0) {
        return Err("the PDF page has no size".into());
    }
    let scale = (side as f32 / w.max(h)).min(16.0);
    let settings = PixmapSettings { x_scale: scale, y_scale: scale, ..Default::default() };
    let pix = render(page, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &settings);
    let (pw, ph) = (u32::from(pix.width()), u32::from(pix.height()));
    let rgba = image::RgbaImage::from_raw(pw, ph, demultiply(pix.data_as_u8_slice())).ok_or("drawing failed")?;
    // flattened on white: a map's white is paper, not transparency
    let mut rgb = image::RgbImage::new(pw, ph);
    for (o, p) in rgb.pixels_mut().zip(rgba.pixels()) {
        let a = u16::from(p.0[3]);
        let mix = |c: u8| ((u16::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
        *o = image::Rgb([mix(p.0[0]), mix(p.0[1]), mix(p.0[2])]);
    }
    encode(DynamicImage::ImageRgb8(rgb), true)
}

fn fit(img: DynamicImage, side: u32, shrink: bool) -> DynamicImage {
    if shrink && img.width().max(img.height()) > side { img.resize(side, side, image::imageops::FilterType::Lanczos3) } else { img }
}

fn decode(data: &[u8]) -> Result<DynamicImage, String> {
    let mut r = ImageReader::new(Cursor::new(data)).with_guessed_format().map_err(|e| e.to_string())?;
    r.limits(limits());
    r.decode().map_err(|e| format!("it can't be decoded: {e}"))
}

/// Encode, made smaller first if it is larger than the format allows: as
/// JPEG for photographs and paintings, PNG for anything with transparency
/// or few colours.
fn encode(img: DynamicImage, photo: bool) -> Result<Vec<u8>, String> {
    let (w, h) = (img.width(), img.height());
    let img = if w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS {
        img.resize(DRAW_SIDE.max(1), DRAW_SIDE.max(1), image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let mut out = Vec::new();
    let opaque = !img.color().has_alpha() || img.to_rgba8().pixels().all(|p| p.0[3] == 255);
    if photo && opaque {
        let rgb = img.to_rgb8();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY);
        // a picture in shades of grey (most maps, whose printers' colours leave a
        // trace of a tint) is stored as one
        let grey = |p: &image::Rgb<u8>| p.0.iter().max().unwrap_or(&0) - p.0.iter().min().unwrap_or(&0) <= 12;
        if rgb.pixels().all(grey) {
            enc.encode_image(&DynamicImage::ImageRgb8(rgb).to_luma8()).map_err(|e| e.to_string())?;
        } else {
            enc.encode_image(&rgb).map_err(|e| e.to_string())?;
        }
    } else {
        img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).map_err(|e| e.to_string())?;
    }
    if out.len() > MAX_BYTES {
        return Err(format!("{} bytes once converted, more than {MAX_BYTES}", out.len()));
    }
    Ok(out)
}

/// Draw an SVG with its longest side `side` (at most 4 times its own size).
/// SVGs with text are refused: text needs fonts, which aren't bundled, and
/// would otherwise be left out without a word.
fn svg(data: &[u8], side: u32) -> Result<Vec<u8>, String> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    // usvg's own resolver reads any file an `href` names: never. Only
    // pictures inside the SVG (data: URLs) are drawn, and a link to anything
    // else fails the import rather than leaving a hole in the picture.
    let linked = Arc::new(AtomicBool::new(false));
    let seen = linked.clone();
    let resolvers = resvg::usvg::Resolvers {
        image_href: resvg::usvg::ImageHrefResolver {
            resolve_data: resvg::usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(move |_, _, _| {
                seen.store(true, Ordering::Relaxed);
                None
            }),
        },
    };
    let opts = resvg::usvg::Options { resources_dir: None, ..Default::default() };
    let tree = resvg::usvg::Tree::from_data(data, &opts, &resolvers).map_err(|e| format!("the SVG can't be read: {e}"))?;
    if linked.load(Ordering::Relaxed) {
        return Err("the SVG links to a picture outside itself".into());
    }
    if has_text(tree.root()) || String::from_utf8_lossy(data).contains("<text") {
        return Err("the SVG has text, which can't be drawn without fonts".into());
    }
    let size = tree.size();
    let (sw, sh) = (size.width(), size.height());
    if !(sw > 0.0 && sh > 0.0) {
        return Err("the SVG has no size".into());
    }
    let scale = (side as f32 / sw.max(sh)).min(4.0);
    let (w, h) = (((sw * scale).round() as u32).max(1), ((sh * scale).round() as u32).max(1));
    let mut pix = resvg::tiny_skia::Pixmap::new(w, h).ok_or("the SVG is too large to draw")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(w as f32 / sw, h as f32 / sh), &mut pix.as_mut());
    let rgba = image::RgbaImage::from_raw(w, h, demultiply(pix.data())).ok_or("drawing failed")?;
    let img = DynamicImage::ImageRgba8(rgba);
    // a painting in an SVG (a cover) is a photograph; line art stays PNG
    let photo = tree_has_image(tree.root());
    encode(img, photo)
}

fn has_text(g: &resvg::usvg::Group) -> bool {
    g.children().iter().any(|n| match n {
        resvg::usvg::Node::Text(_) => true,
        resvg::usvg::Node::Group(g) => has_text(g),
        _ => false,
    })
}

fn tree_has_image(g: &resvg::usvg::Group) -> bool {
    g.children().iter().any(|n| match n {
        resvg::usvg::Node::Image(_) => true,
        resvg::usvg::Node::Group(g) => tree_has_image(g),
        _ => false,
    })
}

/// tiny-skia keeps colours premultiplied by alpha.
fn demultiply(p: &[u8]) -> Vec<u8> {
    p.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|c| {
            let a = c[3];
            if a == 0 || a == 255 {
                [c[0], c[1], c[2], a]
            } else {
                let f = |x: u8| ((u16::from(x) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8;
                [f(c[0]), f(c[1]), f(c[2]), a]
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gif() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 200, 30, 255]));
        let mut out = Vec::new();
        DynamicImage::ImageRgba8(img).write_to(&mut Cursor::new(&mut out), ImageFormat::Gif).unwrap();
        out
    }

    #[test]
    fn converted_or_kept() {
        let g = gif();
        assert_eq!(kind_of(&g), Some(Kind::Gif));
        let p = convert(&g).unwrap();
        assert_eq!(sniff(&p).map(|s| (s.0, s.1, s.2)), Some((MediaType::Png, 3, 2)));
        assert_eq!(convert(&p).unwrap(), p, "a sound PNG is kept as it is");
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 20"><rect width="30" height="20" fill="#c00"/></svg>"##;
        let s = convert(svg).unwrap();
        let (t, w, h) = sniff(&s).unwrap();
        assert_eq!((t, w, h), (MediaType::Png, 120, 80), "line art drawn larger, as PNG");
        let text = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 20"><text x="1" y="10">Jerusalem</text></svg>"#;
        assert!(convert(text).unwrap_err().contains("text"));
        assert!(convert(b"<html>no</html>").is_err());
        let linked = br#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 30 20"><image width="30" height="20" xlink:href="/etc/hostname"/></svg>"#;
        assert!(convert(linked).unwrap_err().contains("outside"), "files on this computer are never read");
        assert!(convert(&g[..g.len() / 2]).is_err(), "a damaged picture fails the import");
    }

    #[test]
    fn a_picture_claiming_a_huge_size_is_refused() {
        // a PNG header claiming 100000 × 100000 pixels, with no data
        let mut v = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        v.extend(100_000u32.to_be_bytes());
        v.extend(100_000u32.to_be_bytes());
        v.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        assert!(convert(&v).is_err());
    }
}
