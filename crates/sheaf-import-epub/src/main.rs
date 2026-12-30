//! `sheaf-epub`: convert an EPUB book into a Sheaf book.
//!
//!     sheaf-epub "Abide in Christ.epub" --public-domain
//!
//! writes `Abide in Christ.sheaf` beside it, ready to add to Barley
//! (Library › Add my own file…) or any other Sheaf reader.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use sheaf_import_epub::{Licence, Naming, Options};

const ALL_USES: &str = "display,redistribute,modify,commercial,ai-ingest";

/// Convert an EPUB book into a Sheaf book (.sheaf).
///
/// Say what licence the book has: --public-domain for books free of
/// copyright, --personal for your own copy of a book you may not share, or
/// --license with its SPDX identifier. Books locked with DRM are refused.
#[derive(Parser)]
#[command(name = "sheaf-epub", version)]
struct Args {
    /// The EPUB file
    epub: PathBuf,
    /// Where to write the book (default: beside the EPUB, ending in .sheaf)
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// The book is in the public domain (anyone may use and share it)
    #[arg(long, conflicts_with_all = ["personal", "license"])]
    public_domain: bool,
    /// Your own copy, for reading yourself: not to be shared
    #[arg(long, conflicts_with = "license")]
    personal: bool,
    /// The book's licence as an SPDX identifier, e.g. CC-BY-SA-4.0
    #[arg(long)]
    license: Option<String>,
    /// What the licence allows, from display, redistribute, modify,
    /// commercial, ai-ingest (with --license; default display)
    #[arg(long, requires = "license")]
    permitted_uses: Option<String>,
    /// More about the licence, kept with the book
    #[arg(long)]
    license_notes: Option<String>,
    /// Credit the licence asks for
    #[arg(long)]
    attribution: Option<String>,
    /// Resource id (default: from the EPUB's own identifier)
    #[arg(long)]
    id: Option<String>,
    /// Title (default: the EPUB's)
    #[arg(long)]
    title: Option<String>,
    /// Short label for tabs (default: the title's initials)
    #[arg(long)]
    abbrev: Option<String>,
    /// Where the book came from (default: the EPUB's identifier)
    #[arg(long)]
    source: Option<String>,
    /// Version of this conversion (default: the EPUB's modification date)
    #[arg(long)]
    version: Option<String>,
    /// Author, in place of the EPUB's (repeatable)
    #[arg(long = "author", value_name = "NAME")]
    authors: Vec<String>,
    /// Translator, in place of the EPUB's (repeatable)
    #[arg(long = "translator", value_name = "NAME")]
    translators: Vec<String>,
    /// Year of the printed edition the text comes from
    #[arg(long)]
    published: Option<String>,
    /// Leave out the element with this id, and everything in it (repeatable)
    #[arg(long = "skip", value_name = "ID")]
    skip: Vec<String>,
    /// A contents entry leading to the element with this id is no section:
    /// its heading is none of the printed book's (a contents line set as a
    /// heading); its text stays where it is. Repeatable.
    #[arg(long = "not-a-section", value_name = "ID")]
    not_sections: Vec<String>,
    /// Leave out the text before the element with this id
    #[arg(long, value_name = "ID")]
    start_at: Option<String>,
    /// Leave out the text from the element with this id on
    #[arg(long, value_name = "ID")]
    end_at: Option<String>,
    /// Don't link Bible references found in the text
    #[arg(long)]
    no_scripture: bool,
    /// Only show the contents and what would be converted; write nothing
    #[arg(long)]
    contents: bool,
}

fn main() -> ExitCode {
    let a = Args::parse();
    match run(a) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sheaf-epub: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(a: Args) -> Result<(), String> {
    let opts = Options { skip_ids: a.skip.clone(), no_scripture: a.no_scripture, start_at: a.start_at.clone(), end_at: a.end_at.clone(), not_sections: a.not_sections.clone() };
    let mut book = sheaf_import_epub::read(&a.epub, &opts).map_err(|e| e.to_string())?;
    if !a.authors.is_empty() {
        book.meta.authors = a.authors.clone();
    }
    if !a.translators.is_empty() {
        book.meta.translators = a.translators.clone();
    }
    let m = &book.meta;
    println!("{}{}", m.title, if m.authors.is_empty() { String::new() } else { format!(", by {}", m.authors.join(", ")) });
    if a.contents {
        for s in &book.sections {
            let words: usize = s.runs.iter().map(|r| r.text.split_whitespace().count()).sum();
            println!("{}{}  ({words} words)", "  ".repeat(s.depth + 1), s.title);
        }
        report(&book);
        return Ok(());
    }
    let licence = if a.public_domain {
        Licence { spdx: "LicenseRef-public-domain".into(), permitted_uses: ALL_USES.into(), notes: a.license_notes.clone(), attribution: a.attribution.clone() }
    } else if a.personal {
        Licence {
            spdx: "LicenseRef-personal-copy".into(),
            permitted_uses: "display".into(),
            notes: Some(a.license_notes.clone().unwrap_or_else(|| "Converted from the owner's own copy for their personal reading. Not to be shared.".into())),
            attribution: a.attribution.clone(),
        }
    } else if let Some(l) = &a.license {
        Licence { spdx: l.clone(), permitted_uses: a.permitted_uses.clone().unwrap_or_else(|| "display".into()), notes: a.license_notes.clone(), attribution: a.attribution.clone() }
    } else {
        return Err("say what licence the book has: --public-domain, --personal (your own copy, not to be shared) or --license <SPDX id>".into());
    };
    let naming = Naming { id: a.id, title: a.title, abbrev: a.abbrev, source: a.source, version: a.version, published: a.published };
    let out = a.output.unwrap_or_else(|| a.epub.with_extension("sheaf"));
    let w = sheaf_import_epub::write(&book, &licence, &naming, &out).map_err(|e| e.to_string())?;
    let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    println!("wrote {} ({:.1} MB): {} sections, {} words", out.display(), size as f64 / 1e6, w.entries, w.words);
    report(&book);
    if w.dead_links > 0 {
        println!("links left as plain text: {}", w.dead_links);
    }
    Ok(())
}

fn report(b: &sheaf_import_epub::Book) {
    let s = &b.stats;
    println!("Bible references linked: {}", s.scripture + s.scripture_across);
    if s.scripture_across > 0 {
        println!("  of them across a change of style (a book's name in small capitals): {}", s.scripture_across);
    }
    println!("notes attached to the text: {}", s.notes);
    if s.corrections > 0 {
        println!("transcribers' corrections, their notes kept as footnotes: {}", s.corrections);
    }
    if s.notes_lost > 0 {
        println!("notes left out (nothing before them to attach to): {}", s.notes_lost);
    }
    if s.pictures > 0 {
        println!("pictures placed in the text: {} ({} files)", s.pictures, b.pictures.len() - usize::from(b.cover.is_some()));
    }
    if let Some(c) = &b.cover {
        println!("cover: {c}");
    }
    if s.pictures_in_notes > 0 {
        println!("pictures in notes, given by their description: {}", s.pictures_in_notes);
    }
    if s.initials > 0 {
        println!("decorative capitals left out as pictures: {} ({} of their letters put back in the text)", s.initials, s.initials_restored);
    }
    if s.furniture_pictures > 0 {
        println!("publishers' logos and drawn title pages left out: {}", s.furniture_pictures);
    }
    if s.larger_copies > 0 {
        println!("pages with a larger copy of a picture (used in its place): {}", s.larger_copies);
    }
    if s.cover_in_text > 0 {
        println!("the cover's own page left out of the text: {}", s.cover_in_text);
    }
    if s.images > 0 {
        println!("pictures left out (drawn in SVG markup, on the web, or in notes without a description): {}", s.images);
    }
    if !s.empty_sections.is_empty() {
        println!("contents entries left out (no text of their own): {}", s.empty_sections.join("; "));
    }
    if !s.headings_kept.is_empty() {
        println!("headings with nothing under them, kept as text in the next section: {}", s.headings_kept.join("; "));
    }
    if !s.contents_lines.is_empty() {
        println!("contents entries that are no sections (--not-a-section), their text kept in place: {}", s.contents_lines.join("; "));
    }
    if s.list_numbers + s.formulas > 0 {
        println!("numbered list items: {}  formulas given in text: {}", s.list_numbers, s.formulas);
    }
    if s.tables + s.pages > 0 {
        println!("tables: {}  printed page numbers: {}", s.tables, s.pages);
    }
    for (what, n) in &s.left_out {
        println!("LEFT OUT: {what} ×{n}");
    }
}
