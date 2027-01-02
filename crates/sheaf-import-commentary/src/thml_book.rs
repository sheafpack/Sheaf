//! Books in CCEL's ThML (SPEC.md §14): every `div1` … `div6` is a section,
//! titled as CCEL's contents title it, at the depth of its level; the text
//! keeps its printed headings, paragraphs, block quotations, poetry lines,
//! tables, footnotes (`note`), printed page numbers (`pb`), pictures and
//! styles. CCEL's `scripRef` tags become links where their `osisRef` is a
//! passage the KJV has; other references written in the text are found by
//! [`sheaf_refs::prose`] (unless turned off).
//!
//! The reader is strict: an element it doesn't know, a style property it
//! doesn't know, or text outside the sections fails the import, so nothing
//! is dropped quietly. CCEL's generated indexes (the `div1` titled
//! "Indexes", or any part holding an `insertIndex`) are left out and
//! reported, as is every part named in [`Options::skip`].

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::{Error, Picture, Result, RunBuilder, Section, check_passage};

#[derive(Debug, Default, Clone)]
pub struct Options {
    /// Parts (`div` ids, e.g. `xi`) to leave out with everything in them.
    pub skip: Vec<String>,
    /// The folder the pictures' `src` paths are found in: a `src` is taken
    /// as a path inside it, after its leading `/ccel/<author>/<book>/`
    /// (CCEL's `files/…`).
    pub pictures: Option<std::path::PathBuf>,
    /// Don't look for references in the text outside `scripRef` tags.
    pub no_prose: bool,
    /// How the text writes its references (`Rom. 3, 20`: [`sheaf_refs::prose::Style`]).
    pub refs: sheaf_refs::prose::Style,
    /// Words the prose finder would take for a reference that are not one,
    /// left unlinked (`Revelation 7—9`, revelation on pages 7–9 in an index);
    /// each must be found exactly once, or the import fails.
    pub not_refs: Vec<String>,
    /// The transcription's slips mended from the printing
    /// ([`crate::corrections`]), applied before the file is read.
    pub corrections: Vec<crate::corrections::Correction>,
}

/// What the file's header says about the book.
#[derive(Debug, Default, Clone)]
pub struct Head {
    pub title: String,
    /// `DC.Creator sub="Author"`, as CCEL writes the names (`short-form`).
    pub authors: Vec<String>,
    /// `printSourceInfo/published`.
    pub published: String,
    pub rights: String,
    pub description: String,
}

#[derive(Debug, Default)]
pub struct Stats {
    pub sections: usize,
    /// Elements given a style by their class in the head's stylesheet.
    pub class_styles: usize,
    /// Classes CCEL wrote as a style (`style="First"`), read as classes.
    pub class_as_style: usize,
    /// CCEL's empty `<scripture/>` marks (a quotation's passage, not printed), left out.
    pub scripture_marks: usize,
    /// `scripRef` tags linked, and references found in the text by prose.
    pub tagged: usize,
    pub found: usize,
    /// References found in the text but named in `not_refs`, left unlinked.
    pub not_refs: usize,
    /// `scripRef` tags left without a link, with the reason.
    pub bad_refs: Vec<String>,
    pub notes: usize,
    pub pages: usize,
    /// Page breaks that repeat the one before them (CCEL marks a chapter's
    /// first page again at its heading): left out.
    pub pages_repeated: usize,
    pub tables: usize,
    pub pictures: usize,
    /// Pictures whose files weren't given or found: `src (alt)`.
    pub pictures_missing: Vec<String>,
    /// Parts left out: CCEL's indexes and those named in `skip`.
    pub left_out: Vec<String>,
    /// Classes the reader gives no meaning to (their text is kept).
    pub classes: BTreeMap<String, usize>,
    /// `scripCom` tags (CCEL's index of the passages a part comments on).
    pub scripcom: usize,
    /// Places mended by the corrections.
    pub corrected: usize,
    /// Text in another language (`span lang`).
    pub langs: usize,
    /// Text in another language inside footnotes (marked in the note's
    /// text, SPEC.md §12.3).
    pub langs_in_notes: usize,
}

#[derive(Debug, Default)]
pub struct Book {
    pub head: Head,
    pub sections: Vec<Section>,
    pub pictures: Vec<Picture>,
    pub stats: Stats,
}

fn attr(e: &BytesStart<'_>, name: &str, at: &str) -> Result<Option<String>> {
    for a in e.attributes() {
        let a = a.map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        if a.key.local_name().as_ref() == name.as_bytes() {
            let raw = std::str::from_utf8(&a.value).map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
            let v = quick_xml::escape::unescape(raw).map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
            return Ok(Some(v.into_owned()));
        }
    }
    Ok(None)
}

/// The style a `style` attribute gives text, if any. Layout properties are
/// passed over; any other property is an error.
fn style_of(css: &str, at: &str) -> Result<Option<&'static str>> {
    let mut out = None;
    for decl in css.split(';').map(str::trim).filter(|d| !d.is_empty()) {
        // a margin with its value left out (CCEL's slip): layout all the same
        if decl.starts_with("margin") && !decl.contains(':') {
            continue;
        }
        let (k, v) = decl.split_once(':').ok_or_else(|| Error::Invalid(format!("{at}: style {css:?}")))?;
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase());
        match (k.as_str(), v.as_str()) {
            ("text-transform", "small-caps") | ("font-variant", "small-caps") => out = Some("sc"),
            ("font-style", "italic") => out = Some("i"),
            ("font-weight", "bold") => out = Some("b"),
            ("text-decoration", "underline") => out = Some("u"),
            ("font-style" | "font-weight" | "font-variant" | "text-transform" | "text-decoration", "normal" | "none") => {}
            (k, _) if k.starts_with("margin") || k.starts_with("padding") || k.starts_with("page-break") || matches!(k, "text-align" | "text-indent" | "line-height" | "font-size" | "width" | "vertical-align" | "tab-stops" | "letter-spacing" | "float" | "clear") => {}
            // capitals the text is already set in (CCEL's titles): nothing to add
            ("text-transform", "uppercase") => {}
            // the body's own face: another family may mark a script (a Greek font) and fails
            ("font-family", "times" | "times new roman") => {}
            _ => return Err(Error::Invalid(format!("{at}: unknown style {decl:?}"))),
        }
    }
    Ok(out)
}

/// The styles the head's stylesheet gives classes (`.ital`, `p.Quote`),
/// by (element or "", class); a class whose rules are only layout gives
/// none. A rule on elements alone (`p { … }`) is the book's layout, passed
/// over; a selector it can't read fails.
fn css_classes(css: &str, name: &str) -> Result<HashMap<(String, String), Option<&'static str>>> {
    let mut out = HashMap::new();
    let mut css = css.to_string();
    while let Some(a) = css.find("/*") {
        let b = css[a..].find("*/").map_or(css.len(), |b| a + b + 2);
        css.replace_range(a..b, " ");
    }
    for rule in css.split('}') {
        let Some((sel, decls)) = rule.split_once('{') else {
            if rule.trim().is_empty() {
                continue;
            }
            return Err(Error::Invalid(format!("{name}: a stylesheet rule without a body: {:?}", rule.trim())));
        };
        for sel in sel.split(',').map(str::trim).filter(|x| !x.is_empty()) {
            if !sel.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) || sel.matches('.').count() > 1 {
                return Err(Error::Invalid(format!("{name}: a selector not known yet: {sel:?}")));
            }
            let Some((tag, class)) = sel.split_once('.') else { continue };
            // the body's typefaces and CCEL's screen colours are layout here, as Times is
            let decls: Vec<&str> = decls.split(';').filter(|d| !d.trim().to_ascii_lowercase().starts_with("font-family") && !d.trim().to_ascii_lowercase().starts_with("color")).collect();
            let st = style_of(&decls.join(";"), &format!("{name}: the stylesheet's {sel}"))?;
            out.insert((tag.to_ascii_lowercase(), class.to_string()), st);
        }
    }
    Ok(out)
}

/// The ISO 639-3 code of a `lang` attribute. CCEL's `semitica` marks a
/// transliteration set in its font, not a language: the printing's own
/// letters must be put back (corrections) before the book is read.
fn lang_of(v: &str, at: &str) -> Result<&'static str> {
    Ok(match v.to_ascii_lowercase().as_str() {
        "el" | "grc" => "grc",
        "la" | "lat" => "lat",
        "he" | "heb" => "heb",
        "de" | "deu" => "deu",
        "fr" | "fra" => "fra",
        "es" | "spa" => "spa",
        "semitica" => return Err(Error::Invalid(format!("{at}: a transliteration (lang=\"semitica\"): put back the printing's letters"))),
        _ => return Err(Error::Invalid(format!("{at}: unknown lang {v:?}"))),
    })
}

/// One per open element: what to undo when it closes.
#[derive(Default)]
struct Open {
    lang: bool,
    /// Styles pushed: the element's own (`<i>`), its `style`, its class's.
    style: usize,
    refs: bool,
    block: bool,
    breaks: bool,
    /// A poem's line: the next line follows it with a line break, not a paragraph.
    line: bool,
    note: bool,
    table: bool,
    skip: bool,
    head_field: bool,
    note_lang: bool,
}

/// Read a ThML book.
pub fn read(path: &Path, opt: &Options) -> Result<Book> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let text = std::fs::read_to_string(path)?;
    let (text, corrected) = crate::corrections::apply(&text, &opt.corrections).map_err(|e| Error::Invalid(format!("{name}: {e}")))?;
    let mut book = Book::default();
    book.stats.corrected = corrected;
    let mut rd = Reader::from_str(&text);
    let mut b = RunBuilder::default();
    let mut open: Vec<Open> = Vec::new();
    let mut styles: Vec<&'static str> = Vec::new();
    // the head's stylesheet, and the styles its classes give text
    let mut css = String::new();
    let mut classes: HashMap<(String, String), Option<&'static str>> = HashMap::new();
    let mut refs: Vec<Vec<String>> = Vec::new();
    let mut not_refs_used = vec![0usize; opt.not_refs.len()];
    let mut blocks: Vec<&'static str> = Vec::new();
    let mut note: Option<crate::NoteBuilder> = None;
    // languages open inside the note being read
    let mut note_langs: Vec<&'static str> = Vec::new();
    // the styles and links open where the note began belong to the text around it
    let mut note_base = (0usize, 0usize);
    let mut tables = 0;
    let mut last_page: Option<String> = None;
    let mut skipping = 0usize;
    let mut in_body = false;
    // the header field being read
    let mut field: Option<(String, String)> = None;
    let mut pics = crate::thml::Pics::new(opt.pictures.as_deref());
    let index_parts = index_parts(&text);
    macro_rules! flush {
        () => {{
            let runs = b.take();
            if !runs.is_empty() {
                let s = book.sections.last_mut().ok_or_else(|| Error::Invalid(format!("{name}: text before the first part")))?;
                s.runs.extend(runs);
            }
        }};
    }
    loop {
        let at = format!("{name} byte {}", rd.buffer_position());
        let ev = rd.read_event().map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        let empty = matches!(ev, Event::Empty(_));
        match ev {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                let class = attr(e, "class", &at)?.unwrap_or_default();
                let mut o = Open::default();
                if !in_body {
                    match tag.as_str() {
                        "ThML.body" => {
                            in_body = true;
                            classes = css_classes(&css, &name)?;
                        }
                        "style" if attr(e, "type", &at)?.as_deref() == Some("text/css") && !empty => {
                            field = Some(("css".into(), String::new()));
                            o.head_field = true;
                        }
                        // an empty field (`<published />`, `<DC.Rights />`) says nothing:
                        // a field opened by it would never close, and take the book's text
                        "DC.Title" | "DC.Creator" | "DC.Rights" | "published" | "description" if empty => {}
                        // a line break in a head field (CCEL's description) parts its words
                        "br" => {
                            if let Some((_, v)) = &mut field {
                                v.push(' ');
                            }
                        }
                        "DC.Title" if attr(e, "sub", &at)?.is_none() => {
                            field = Some(("title".into(), String::new()));
                            o.head_field = true;
                        }
                        "DC.Creator" if attr(e, "sub", &at)?.as_deref() == Some("Author") && attr(e, "scheme", &at)?.as_deref() == Some("short-form") => {
                            field = Some(("author".into(), String::new()));
                            o.head_field = true;
                        }
                        "DC.Rights" | "published" | "description" => {
                            field = Some((tag.clone(), String::new()));
                            o.head_field = true;
                        }
                        _ => {}
                    }
                    if !empty {
                        open.push(o);
                    }
                    continue;
                }
                if skipping > 0 {
                    if tag.starts_with("div") && !empty {
                        o.skip = true;
                        skipping += 1;
                    }
                    if !empty {
                        open.push(o);
                    }
                    continue;
                }
                if !class.is_empty() && !matches!(class.as_str(), "Centered" | "footnote" | "Commentary" | "BlockQte" | "sc" | "ital") && !(tag == "l" && class == "indent") && !classes.contains_key(&(tag.clone(), class.clone())) && !classes.contains_key(&(String::new(), class.clone())) {
                    *book.stats.classes.entry(format!("{tag}.{class}")).or_default() += 1;
                }
                let mut css = attr(e, "style", &at)?;
                let mut class = class;
                // CCEL's slip: a class written as a style (`style="sc"`, `"BlockQte"`, `"First"`)
                if let Some(c) = css.as_deref().map(str::trim).filter(|c| !c.is_empty() && !c.contains(':') && c.chars().all(|ch| ch.is_ascii_alphanumeric()))
                    && class.is_empty()
                {
                    class = c.to_string();
                    css = None;
                    book.stats.class_as_style += 1;
                }
                let quote = tag == "div" && class == "BlockQte";
                // CCEL's Greek set in Gentium, with no lang (Edwards's Affections)
                let gentium = css.as_deref().is_some_and(|c| c.split(';').any(|d| d.trim().eq_ignore_ascii_case("font-family:Gentium")));
                let css = css.map(|c| c.split(';').filter(|d| !d.trim().eq_ignore_ascii_case("font-family:Gentium")).collect::<Vec<_>>().join(";"));
                let st = match css {
                    Some(css) => style_of(&css, &at)?,
                    None => None,
                };
                match tag.as_str() {
                    "div1" | "div2" | "div3" | "div4" | "div5" | "div6" => {
                        flush!();
                        let id = attr(e, "id", &at)?.unwrap_or_default();
                        let title = attr(e, "title", &at)?.unwrap_or_default();
                        let level: usize = tag[3..].parse().expect("matched");
                        if (level == 1 && title == "Indexes") || index_parts.contains(&id) || opt.skip.contains(&id) {
                            book.stats.left_out.push(format!("{id} {title:?}"));
                            skipping = 1;
                            o.skip = true;
                        } else {
                            let prev = book.sections.last().map_or(0, |s| s.depth);
                            let depth = if book.sections.is_empty() { 0 } else { (level - 1).min(prev + 1) };
                            book.sections.push(Section { title: title.trim().to_string(), depth, ..Section::default() });
                            book.stats.sections += 1;
                            o.breaks = true;
                        }
                    }
                    "div" | "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "li" | "ol" | "ul" | "verse" | "l" | "pre" => {
                        // a poem's line, or one it sets in (`<l class="indent">`)
                        b.brk(match tag.as_str() {
                            "l" if class == "indent" => "indent",
                            "l" => "line",
                            _ => "par",
                        });
                        o.breaks = true;
                        o.line = tag == "l";
                        let block = match tag.as_str() {
                            t if t.starts_with('h') => Some("heading"),
                            "blockquote" => Some("quote"),
                            "div" if quote => Some("quote"),
                            "verse" => Some("verse"),
                            _ => None,
                        };
                        if let Some(x) = block {
                            o.block = true;
                            blocks.push(x);
                        }
                    }
                    "b" | "i" | "u" | "sup" | "sub" | "em" | "strong" => {
                        o.style += 1;
                        styles.push(match tag.as_str() {
                            "b" | "strong" => "b",
                            "i" | "em" => "i",
                            "u" => "u",
                            "sup" => "sup",
                            _ => "sub",
                        });
                    }
                    "span" | "a" => {
                        if gentium {
                            if note.is_some() {
                                return Err(Error::Invalid(format!("{at}: Greek set in Gentium inside a note")));
                            }
                            b.begin_span("lang", "grc");
                            o.lang = true;
                            book.stats.langs += 1;
                        }
                        if let Some(l) = attr(e, "lang", &at)? {
                            if gentium {
                                return Err(Error::Invalid(format!("{at}: a lang and Greek's font together")));
                            }
                            let code = lang_of(&l, &at)?;
                            if note.is_some() {
                                // a footnote's marks (SPEC §12.3)
                                note_langs.push(code);
                                o.note_lang = true;
                                book.stats.langs_in_notes += 1;
                            } else {
                                b.begin_span("lang", code);
                                o.lang = true;
                                book.stats.langs += 1;
                            }
                        }
                    }
                    "scripRef" => {
                        let mut v = Vec::new();
                        let osis = attr(e, "osisRef", &at)?.unwrap_or_default();
                        for r in osis.split_whitespace() {
                            let r = r.strip_prefix("Bible:").unwrap_or(r);
                            match check_passage(r) {
                                Ok(()) => v.push(r.to_string()),
                                Err(x) => book.stats.bad_refs.push(format!("{at}: {x}")),
                            }
                        }
                        if osis.trim().is_empty() {
                            book.stats.bad_refs.push(format!("{at}: no osisRef ({:?})", attr(e, "passage", &at)?.unwrap_or_default()));
                        }
                        if !v.is_empty() {
                            book.stats.tagged += 1;
                        }
                        o.refs = true;
                        refs.push(v);
                    }
                    "scripCom" => book.stats.scripcom += 1,
                    "note" => {
                        if note.is_some() {
                            return Err(Error::Invalid(format!("{at}: a note inside a note")));
                        }
                        o.note = true;
                        note = Some(crate::NoteBuilder::default());
                        note_base = (styles.len(), refs.len());
                    }
                    "pb" => {
                        if let Some(n) = attr(e, "n", &at)?.filter(|n| !n.trim().is_empty())
                            && note.is_none()
                        {
                            if last_page.as_deref() == Some(n.as_str()) {
                                book.stats.pages_repeated += 1;
                            } else {
                                b.page(&n);
                                book.stats.pages += 1;
                                last_page = Some(n);
                            }
                        }
                    }
                    "br" => {
                        b.brk("line");
                    }
                    "hr" => b.brk("par"),
                    "table" => {
                        tables += 1;
                        o.table = true;
                        if tables == 1 {
                            b.begin_table();
                            book.stats.tables += 1;
                        } else {
                            b.brk("par");
                            o.breaks = true;
                        }
                    }
                    "tr" if tables == 1 => b.row(),
                    "td" | "th" if tables == 1 => {
                        let n = |a: &str| -> Result<u32> { Ok(attr(e, a, &at)?.and_then(|v| v.trim().parse::<u32>().ok()).filter(|n| (1..=1000).contains(n)).unwrap_or(1)) };
                        let span = match (n("colspan")?, n("rowspan")?) {
                            (1, 1) => None,
                            (c, 1) => Some(c.to_string()),
                            (c, r) => Some(format!("{c}x{r}")),
                        };
                        b.cell(tag == "th", span);
                    }
                    "tr" | "td" | "th" => {
                        b.brk("line");
                        o.breaks = true;
                    }
                    "img" => {
                        let src = attr(e, "src", &at)?.unwrap_or_default();
                        let alt = attr(e, "alt", &at)?.unwrap_or_default();
                        // CCEL writes `/ccel/<author>/<book>/files/x.jpg`
                        let rel: String = src.trim_start_matches('/').split('/').skip_while(|p| *p != "files").collect::<Vec<_>>().join("/");
                        let rel = if rel.is_empty() { src.clone() } else { rel };
                        match pics.get(&rel, &alt)? {
                            Some(id) => {
                                b.begin_figure(&id);
                                b.end_figure(&alt);
                                book.stats.pictures += 1;
                            }
                            None => book.stats.pictures_missing.push(format!("{src} ({alt})")),
                        }
                    }
                    // a table's columns' widths and alignment: layout
                    "colgroup" | "col" => {}
                    // CCEL's mark of the passage a quotation is from: not printed, no text
                    "scripture" if empty => book.stats.scripture_marks += 1,
                    // CCEL's additions to the book (the cover's credit): left out
                    "added" => {
                        book.stats.left_out.push(format!("<added> {}", attr(e, "id", &at)?.unwrap_or_default()));
                        skipping = 1;
                        o.skip = true;
                    }
                    // a person's name (CCEL's markup): its text as it stands
                    "name" => {}
                    "insertIndex" => return Err(Error::Invalid(format!("{at}: an index outside the parts left out"))),
                    _ => return Err(Error::Invalid(format!("{at}: unknown element <{tag}>"))),
                }
                // the element's `style` and its class's, on any element: a
                // paragraph or a block set in italics keeps them
                let by_class = if class.is_empty() {
                    None
                } else {
                    // CCEL's own class for small capitals, when the stylesheet doesn't say
                    classes.get(&(tag.clone(), class.clone())).or_else(|| classes.get(&(String::new(), class.clone()))).copied().unwrap_or(match class.as_str() {
                        "sc" => Some("sc"),
                        "ital" => Some("i"),
                        _ => None,
                    })
                };
                for x in [st, by_class].into_iter().flatten() {
                    o.style += 1;
                    styles.push(x);
                }
                if by_class.is_some() {
                    book.stats.class_styles += 1;
                }
                if !empty {
                    open.push(o);
                } else {
                    // an empty element (`<h2/>`) holds no text: undo what it began
                    if o.lang {
                        b.end_span("lang");
                    }
                    if o.note_lang {
                        note_langs.pop();
                    }
                    for _ in 0..o.style {
                        styles.pop();
                    }
                    if o.refs {
                        refs.pop();
                    }
                    if o.block {
                        blocks.pop();
                    }
                    if o.note {
                        note = None;
                    }
                    if o.table {
                        tables -= 1;
                        if tables == 0 {
                            b.end_table();
                        }
                    }
                }
            }
            Event::End(_) => {
                let o = open.pop().ok_or_else(|| Error::Invalid(format!("{at}: unbalanced markup")))?;
                if o.head_field
                    && let Some((k, v)) = field.take()
                {
                    let v = v.split_whitespace().collect::<Vec<_>>().join(" ");
                    match k.as_str() {
                        "title" => book.head.title = v,
                        "author" => book.head.authors.push(v),
                        "DC.Rights" => book.head.rights = v,
                        "published" => book.head.published = v,
                        "css" => {
                            css.push_str(&v);
                            css.push('\n');
                        }
                        _ => book.head.description = v,
                    }
                }
                if o.skip {
                    skipping -= 1;
                    continue;
                }
                if skipping > 0 {
                    continue;
                }
                if o.table {
                    tables -= 1;
                    if tables == 0 {
                        b.end_table();
                    }
                }
                if o.lang {
                    b.end_span("lang");
                }
                if o.note_lang {
                    note_langs.pop();
                }
                for _ in 0..o.style {
                    styles.pop();
                }
                if o.refs {
                    refs.pop();
                }
                if o.block {
                    blocks.pop();
                }
                if o.note
                    && let Some(n) = note.take()
                {
                    b.footnote_marked(n.finish());
                    book.stats.notes += 1;
                }
                if o.breaks {
                    b.brk(if o.line { "line" } else { "par" });
                }
            }
            Event::Text(_) | Event::GeneralRef(_) | Event::CData(_) => {
                let s = match &ev {
                    Event::Text(t) => t.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?.into_owned(),
                    Event::CData(t) => t.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?.into_owned(),
                    Event::GeneralRef(r) => {
                        let n = r.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
                        quick_xml::escape::unescape(&format!("&{n};")).map_err(|x| Error::Invalid(format!("{at}: {x}")))?.into_owned()
                    }
                    _ => unreachable!("matched above"),
                };
                if let Some((_, v)) = &mut field {
                    v.push_str(&s);
                    continue;
                }
                if !in_body || skipping > 0 {
                    continue;
                }
                if let Some(n) = &mut note {
                    let mut st = styles[note_base.0.min(styles.len())..].to_vec();
                    st.sort_unstable();
                    st.dedup();
                    let lang = note_langs.last().copied();
                    match refs[note_base.1.min(refs.len())..].last() {
                        Some(r) => n.text(&s, &st, r, lang),
                        None if opt.no_prose => n.text(&s, &st, &[], lang),
                        None => {
                            let mut from = 0;
                            for f in sheaf_refs::prose::find_with(&s, opt.refs) {
                                if let Some(k) = opt.not_refs.iter().position(|w| *w == s[f.start..f.end]) {
                                    not_refs_used[k] += 1;
                                    book.stats.not_refs += 1;
                                    continue;
                                }
                                n.text(&s[from..f.start], &st, &[], lang);
                                n.text(&s[f.start..f.end], &st, &[f.osis], lang);
                                book.stats.found += 1;
                                from = f.end;
                            }
                            n.text(&s[from..], &st, &[], lang);
                        }
                    }
                    continue;
                }
                if s.trim().is_empty() {
                    if !s.is_empty() {
                        b.text(" ", &[], &[], None);
                    }
                    continue;
                }
                if book.sections.is_empty() {
                    return Err(Error::Invalid(format!("{at}: text before the first part: {:?}", s.trim())));
                }
                let mut st = styles.clone();
                st.sort_unstable();
                st.dedup();
                let block = blocks.last().copied();
                match refs.last() {
                    Some(r) => b.text(&s, &st, r, block),
                    None if opt.no_prose => b.text(&s, &st, &[], block),
                    None => {
                        let mut from = 0;
                        for f in sheaf_refs::prose::find_with(&s, opt.refs) {
                            if let Some(k) = opt.not_refs.iter().position(|w| *w == s[f.start..f.end]) {
                                not_refs_used[k] += 1;
                                book.stats.not_refs += 1;
                                continue;
                            }
                            b.text(&s[from..f.start], &st, &[], block);
                            b.text(&s[f.start..f.end], &st, &[f.osis], block);
                            book.stats.found += 1;
                            from = f.end;
                        }
                        b.text(&s[from..], &st, &[], block);
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    flush!();
    if !open.is_empty() {
        return Err(Error::Invalid(format!("{name}: ends inside an element")));
    }
    if book.sections.is_empty() {
        return Err(Error::Invalid(format!("{name}: no parts")));
    }
    for (w, n) in opt.not_refs.iter().zip(&not_refs_used) {
        if *n != 1 {
            return Err(Error::Invalid(format!("--not-ref {w:?}: found {n} times, not once")));
        }
    }
    for s in &opt.skip {
        if !book.stats.left_out.iter().any(|l| l.split(' ').next() == Some(s.as_str())) {
            return Err(Error::Invalid(format!("--skip {s}: no such part")));
        }
    }
    book.pictures = pics.list;
    Ok(book)
}

/// Ids of the parts that hold an `insertIndex` (CCEL's generated indexes).
fn index_parts(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rd = Reader::from_str(text);
    let mut ids: Vec<Option<String>> = Vec::new();
    while let Ok(ev) = rd.read_event() {
        match ev {
            Event::Start(e) if e.local_name().as_ref().starts_with(b"div") => {
                ids.push(attr(&e, "id", "").ok().flatten());
            }
            Event::End(e) if e.local_name().as_ref().starts_with(b"div") => {
                ids.pop();
            }
            Event::Empty(e) if e.local_name().as_ref() == b"insertIndex" => {
                out.extend(ids.iter().rev().flatten().next().cloned());
            }
            Event::Eof => break,
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(body: &str, opt: &Options) -> Result<Book> {
        let dir = std::env::temp_dir().join(format!("thml-book-{}-{}", std::process::id(), body.len()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("b.xml");
        std::fs::write(
            &f,
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><ThML><ThML.head><printSourceInfo><published>Cincinnati, 1914</published></printSourceInfo><generalInfo><description>A harmony.<br /><br />A Writer</description></generalInfo><electronicEdInfo><DC><DC.Title>A Book</DC.Title><DC.Creator sub="Author" scheme="short-form">J. W. McGarvey</DC.Creator><DC.Creator sub="Author" scheme="file-as">McGarvey, J. W.</DC.Creator><DC.Rights>Public Domain</DC.Rights></DC></electronicEdInfo></ThML.head><ThML.body>{body}</ThML.body></ThML>"#
            ),
        )
        .unwrap();
        read(&f, opt)
    }

    fn text(s: &Section) -> String {
        s.runs.iter().map(|r| format!("{}{}", r.text, if r.space { " " } else { "" })).collect()
    }

    #[test]
    fn parts_text_and_links() {
        let b = book(
            r#"<div1 title="Introduction." id="i"><h1>INTRODUCTION.</h1><p>We feel <pb n="3"/>that, <span style="text-transform:small-caps; margin-top:2pt">b.c.</span> 4 <scripRef osisRef="Bible:Josh.19.15">Josh. xix. 15</scripRef>; see Matt. ii. 1.<note n="1"><p>A note on <i>it</i>.</p></note></p>
            <div2 title="Matt. II. 1-12." id="i.i"><scripCom osisRef="Bible:Matt.2.1-Matt.2.12"/><blockquote><p><sup>a</sup> 1 Now when</p></blockquote><table><tr><td>x</td><td>y</td></tr></table></div2></div1>
            <div1 title="Indexes" id="xi"><div2 title="Index" id="xi.i"><insertIndex type="scripRef"/><p>1:2</p></div2></div1>"#,
            &Options::default(),
        )
        .unwrap();
        assert_eq!((b.head.title.as_str(), b.head.authors.as_slice(), b.head.published.as_str(), b.head.rights.as_str()), ("A Book", &["J. W. McGarvey".to_string()][..], "Cincinnati, 1914", "Public Domain"));
        assert_eq!(b.head.description, "A harmony. A Writer");
        assert_eq!(b.sections.iter().map(|s| (s.title.as_str(), s.depth)).collect::<Vec<_>>(), [("Introduction.", 0), ("Matt. II. 1-12.", 1)]);
        assert_eq!(text(&b.sections[0]), "INTRODUCTION.We feel that, b.c. 4 Josh. xix. 15; see Matt. ii. 1.");
        let r = &b.sections[0].runs;
        assert_eq!(r[0].block, Some("heading"));
        assert!(r.iter().any(|r| r.text == "that," && r.pages == ["3"]));
        assert!(r.iter().any(|r| r.text == "b.c." && r.styles == ["sc"]));
        assert!(r.iter().any(|r| r.text == "Josh. xix. 15" && r.refs == ["Josh.19.15"]));
        assert!(r.iter().any(|r| r.text == "Matt. ii. 1" && r.refs == ["Matt.2.1"]));
        assert_eq!(r.last().unwrap().footnotes, ["A note on it."]);
        assert_eq!((b.stats.tagged, b.stats.found, b.stats.notes, b.stats.pages, b.stats.tables, b.stats.scripcom), (1, 1, 1, 1, 1, 1));
        let q = &b.sections[1].runs;
        assert!(q.iter().any(|r| r.text == "a" && r.styles == ["sup"] && r.block == Some("quote")));
        assert_eq!(b.stats.left_out, ["xi \"Indexes\""]);
    }

    #[test]
    fn a_poems_indented_lines() {
        let b = book(
            r#"<div1 title="A" id="a"><verse><l>Upon a gloomy night,</l><l class="indent">With all my cares to loving ardours flushed,</l><l>O venture of delight!</l></verse><h4>II</h4><verse><l class="indent">Which to enjoy</l></verse><p>After.</p></div1>"#,
            &Options::default(),
        )
        .unwrap();
        let r = &b.sections[0].runs;
        let at = |w: &str| r.iter().find(|r| r.text.starts_with(w)).unwrap();
        assert_eq!((at("Upon").break_before, at("With").break_before, at("O venture").break_before), (Some("par"), Some("indent"), Some("line")));
        // after its heading, a stanza may open with a line set in
        assert_eq!((at("II").break_before, at("Which").break_before, at("After").break_before), (Some("par"), Some("indent"), Some("par")));
        assert!(r.iter().filter(|r| r.text != "II" && r.text != "After.").all(|r| r.block == Some("verse")));
        assert!(b.stats.classes.is_empty(), "{:?}", b.stats.classes);
    }

    #[test]
    fn empty_head_fields_say_nothing() {
        // CCEL's Freedom of the Will: `<published />` and `<DC.Rights />` once took the whole text
        let dir = std::env::temp_dir().join(format!("thml-book-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("b.xml");
        std::fs::write(&f, r#"<?xml version="1.0"?><ThML><ThML.head><printSourceInfo><published /></printSourceInfo><electronicEdInfo><DC><DC.Title>A Book</DC.Title><DC.Rights /></DC></electronicEdInfo></ThML.head><ThML.body><div1 title="A" id="a"><p>The text itself.</p></div1></ThML.body></ThML>"#).unwrap();
        let b = read(&f, &Options::default()).unwrap();
        assert_eq!(text(&b.sections[0]).trim(), "The text itself.");
        assert_eq!((b.head.published.as_str(), b.head.rights.as_str()), ("", ""));
    }

    #[test]
    fn styles_on_blocks_and_from_the_stylesheet() {
        let dir = std::env::temp_dir().join(format!("thml-book-css-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("b.xml");
        std::fs::write(&f, r#"<?xml version="1.0"?><ThML><ThML.head><style type="text/css">
p.Quote { margin-left:.25in; font-style:italic; color:blue } p { font-family:Helvetica } .Plain { text-indent:0in }
</style><electronicEdInfo><DC><DC.Title>A Book</DC.Title></DC></electronicEdInfo></ThML.head><ThML.body><div1 title="A" id="a">
<p class="Quote">Quoted.</p><div style="font-style:italic"><p>Set apart.</p></div><p style="First">Plain.</p><p class="Plain">Too.</p>
<div style="BlockQte"><p>A block.</p></div><p><span class="ital">are</span> <span style="font-family:Gentium">αγαπη</span><scripture osisRef="Bible:John.1.1"/></p>
<added date="2010"><p>The cover's credit.</p></added></div1></ThML.body></ThML>"#).unwrap();
        let b = read(&f, &Options::default()).unwrap();
        let r = &b.sections[0].runs;
        let style = |w: &str| r.iter().find(|x| x.text.starts_with(w)).map(|x| x.styles.clone()).unwrap();
        assert_eq!(style("Quoted"), ["i"]);
        assert_eq!(style("Set"), ["i"]);
        assert_eq!(style("Plain"), Vec::<&str>::new());
        assert_eq!(style("are"), ["i"]);
        assert_eq!(r.iter().find(|x| x.text.starts_with("A")).unwrap().block, Some("quote"));
        assert!(!text(&b.sections[0]).contains("cover"));
        assert_eq!((b.stats.class_as_style, b.stats.scripture_marks, b.stats.langs), (2, 1, 1));
        assert!(b.stats.classes.is_empty(), "{:?}", b.stats.classes);
    }

    #[test]
    fn what_isnt_known_fails() {
        for (body, why) in [
            (r#"<div1 title="A" id="a"><p><foo>x</foo></p></div1>"#, "unknown element <foo>"),
            (r#"<div1 title="A" id="a"><p><span style="color:red">x</span></p></div1>"#, "unknown style"),
            (r#"<p>loose</p><div1 title="A" id="a"></div1>"#, "text before the first part"),
            (r#"<div1 title="A" id="a"><p><note>a<note>b</note></note></p></div1>"#, "a note inside a note"),
            (r#"<div1 title="A" id="a"><p><span lang="semitica"><i>logos</i></span></p></div1>"#, "a transliteration"),
            (r#"<div1 title="A" id="a"><p><span lang="xx">x</span></p></div1>"#, "unknown lang"),
        ] {
            let e = book(body, &Options::default()).unwrap_err().to_string();
            assert!(e.contains(why), "{body}: {e}");
        }
        let skip = Options { skip: vec!["zz".into()], ..Options::default() };
        assert!(book(r#"<div1 title="A" id="a"><p>x</p></div1>"#, &skip).unwrap_err().to_string().contains("--skip zz"));
        let skip = Options { skip: vec!["b".into()], ..Options::default() };
        let b = book(r#"<div1 title="A" id="a"><p>x</p></div1><div1 title="B" id="b"><p>y</p></div1>"#, &skip).unwrap();
        assert_eq!((b.sections.len(), b.stats.left_out.as_slice()), (1, &["b \"B\"".to_string()][..]));
    }

    #[test]
    fn languages() {
        let b = book(r#"<div1 title="A" id="a"><p>the term <span lang="grc">μετάνοια,</span> <i>a change</i></p></div1>"#, &Options::default()).unwrap();
        let r = &b.sections[0].runs;
        assert!(r.iter().any(|r| r.text == "μετάνοια," && r.spans == [("lang", "grc".to_string())]));
        assert!(r.iter().any(|r| r.text == "a change" && r.spans.is_empty()));
        assert_eq!(b.stats.langs, 1);
        let b = book(r#"<div1 title="A" id="a"><p>x<note n="1"><p>from <span lang="grc">μετανοέω</span></p></note> y</p></div1>"#, &Options::default()).unwrap();
        let r = &b.sections[0].runs;
        assert!(r.iter().all(|r| r.spans.is_empty()), "{r:?}");
        let n = r.iter().find(|r| r.footnotes == ["from μετανοέω"]).expect("the note");
        assert_eq!(n.note_marks, [vec![crate::NoteMark { layer: "lang", start: 5, len: 8, value: "grc".into() }]]);
        assert_eq!((b.stats.langs, b.stats.langs_in_notes), (0, 1));
        // a note keeps its own italics and links, not those of the text around it
        let b = book(r#"<div1 title="A" id="a"><p><i>x<note n="1"><p>See <i>Ant.</i> and John iii. 16.</p></note></i> y</p></div1>"#, &Options::default()).unwrap();
        let n = b.sections[0].runs.iter().find(|r| !r.footnotes.is_empty()).expect("the note");
        assert_eq!(n.footnotes, ["See Ant. and John iii. 16."]);
        let marks: Vec<(&str, usize, usize, &str)> = n.note_marks[0].iter().map(|m| (m.layer, m.start, m.len, m.value.as_str())).collect();
        assert_eq!(marks, [("style", 4, 4, "i"), ("ref", 13, 12, "John.3.16")]);
    }

    #[test]
    fn comma_verses_and_words_that_are_not_references() {
        let body = r#"<div1 title="A" id="a"><p>Rom. 3, 20; Mark 16, 15. 16; Rev. 3, 20.</p><p>Made known by the Holy Spirit. Revelation 7—9.</p></div1>"#;
        let refs = |b: &Book| -> Vec<(String, Vec<String>)> { b.sections[0].runs.iter().filter(|r| !r.refs.is_empty()).map(|r| (r.text.clone(), r.refs.clone())).collect() };
        // the usual style: a comma after a chapter ends it, and the second verse is lost
        let b = book(body, &Options::default()).unwrap();
        let r = refs(&b);
        assert!(r.iter().any(|(t, r)| t == "Rom. 3" && r == &["Rom.3"]), "{r:?}");
        assert!(!r.iter().any(|(_, r)| r.iter().any(|r| r == "Mark.16.16")), "{r:?}");
        let opt = Options { refs: sheaf_refs::prose::Style { comma_verse: true }, not_refs: vec!["Revelation 7—9".into()], ..Options::default() };
        let b = book(body, &opt).unwrap();
        let r = refs(&b);
        assert!(r.iter().any(|(t, r)| t == "Rom. 3, 20" && r == &["Rom.3.20"]), "{r:?}");
        assert!(r.iter().any(|(t, r)| t == "Mark 16, 15" && r == &["Mark.16.15"]) && r.iter().any(|(t, r)| t == "16" && r == &["Mark.16.16"]), "{r:?}");
        assert!(r.iter().any(|(t, r)| t == "Rev. 3, 20" && r == &["Rev.3.20"]), "{r:?}");
        assert!(!r.iter().any(|(t, _)| t.starts_with("Revelation")), "{r:?}");
        assert_eq!(b.stats.not_refs, 1);
        // a word named that isn't found once fails the import
        let opt = Options { refs: sheaf_refs::prose::Style { comma_verse: true }, not_refs: vec!["Revelation 8".into()], ..Options::default() };
        assert!(book(body, &opt).is_err());
    }

    #[test]
    fn a_page_marked_again_is_one_page() {
        let b = book(r#"<div1 title="A" id="a"><p>one <pb n="5"/>two</p></div1><div1 title="B" id="b"><h1>B<pb n="5"/></h1><p>three <pb n="6"/>four</p></div1>"#, &Options::default()).unwrap();
        assert_eq!((b.stats.pages, b.stats.pages_repeated), (2, 1));
        let pages: Vec<&str> = b.sections.iter().flat_map(|s| &s.runs).flat_map(|r| r.pages.iter().map(String::as_str)).collect();
        assert_eq!(pages, ["5", "6"]);
    }

    #[test]
    fn styles_from_css() {
        assert_eq!(style_of("text-transform:small-caps", "").unwrap(), Some("sc"));
        assert_eq!(style_of("margin-top:12pt;text-align:right", "").unwrap(), None);
        assert_eq!(style_of("font-style: italic;", "").unwrap(), Some("i"));
        assert!(style_of("font-family:Symbol", "").is_err());
        assert_eq!(style_of("float: left", "").unwrap(), None);
        assert!(style_of("color:red", "").is_err());
    }
}
