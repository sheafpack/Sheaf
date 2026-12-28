//! Confessions, catechisms and creeds (SPEC.md §14.1): books whose parts are
//! cited by number, with Scripture proofs.
//!
//! [`creeds_json`] reads the documents of the Creeds.json collection that
//! have been checked to be public domain; [`heidelberg1879`] reads the
//! Reformed Church in America's 1879 Heidelberg Catechism as transcribed on
//! Wikisource; [`schaff`] documents of Schaff's *Creeds of Christendom*;
//! [`tcp`] confessions the Text Creation Partnership transcribed from
//! Early English Books Online; [`boc`] the Book of Concord in the Triglot's
//! English, as bookofconcord.org gives it. All write through [`sheaf_import_commentary::write_book_layers`].

pub mod boc;
pub mod creeds_json;
pub mod heidelberg1879;
pub mod schaff;
pub mod tcp;

use std::path::Path;

use sheaf_core::LayerDef;
use sheaf_import_commentary::{Section, Written};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Book(#[from] sheaf_import_commentary::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0}: {1}")]
    Json(String, serde_json::Error),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn bad<T>(s: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(s.into()))
}

/// All uses, for public-domain texts.
pub const ALL_USES: &str = "display,redistribute,modify,commercial,ai-ingest";

/// What the caller says about the resource: never read from the source.
#[derive(Debug, Clone, Default)]
pub struct Naming {
    pub id: String,
    pub title: Option<String>,
    /// The short name parts are cited with (`WCF`, `HC`): also the tab label.
    pub abbrev: String,
    /// The source's revision (a commit, a date).
    pub revision: String,
}

/// A document ready to write.
#[derive(Debug, Default)]
pub struct Doc {
    pub sections: Vec<Section>,
    /// The source's own `span-attr` layers the sections use.
    pub layers: Vec<LayerDef<'static>>,
    pub meta: Vec<(String, String)>,
    /// What the import found, for the report: (what, how many).
    pub report: Vec<(String, usize)>,
}

impl Doc {
    /// Write the book; `slug` names its section scheme, `book.<slug>`.
    pub fn write(&self, slug: &str, out: &Path) -> Result<Written> {
        Ok(sheaf_import_commentary::write_book_layers(&self.sections, &[], &self.layers, &self.meta, slug, out)?)
    }
}

/// An OSIS reference as people write it: `Rom.1.19-Rom.1.20` → `Romans
/// 1:19–20`, `Ps.88` → `Psalm 88`, `Rom.1.32-Rom.2.1` → `Romans 1:32–2:1`.
pub fn written(osis: &str) -> Result<String> {
    sheaf_import_commentary::check_passage(osis).map_err(Error::Invalid)?;
    let parts = |s: &str| -> (&'static sheaf_refs::Book, Option<String>, Option<String>) {
        let mut it = s.split('.');
        let b = sheaf_refs::book(it.next().unwrap_or_default()).expect("checked");
        (b, it.next().map(String::from), it.next().map(String::from))
    };
    let name = |b: &sheaf_refs::Book, single: bool| if b.osis == "Ps" && single { "Psalm" } else { b.name };
    Ok(match osis.split_once('-') {
        None => {
            let (b, c, v) = parts(osis);
            match (c, v) {
                (None, _) => b.name.to_string(),
                (Some(c), None) => format!("{} {c}", name(b, true)),
                (Some(c), Some(v)) => format!("{} {c}:{v}", name(b, true)),
            }
        }
        Some((a, z)) => {
            let ((b, c1, v1), (b2, c2, v2)) = (parts(a), parts(z));
            if b.osis != b2.osis {
                return bad(format!("{osis:?} runs across books"));
            }
            match (c1, v1, c2, v2) {
                (Some(c1), None, Some(c2), None) => format!("{} {c1}–{c2}", name(b, false)),
                (Some(c1), Some(v1), Some(c2), Some(v2)) if c1 == c2 => format!("{} {c1}:{v1}–{v2}", name(b, true)),
                (Some(c1), Some(v1), Some(c2), Some(v2)) => format!("{} {c1}:{v1}–{c2}:{v2}", name(b, false)),
                _ => return bad(format!("{osis:?} mixes chapters and verses")),
            }
        }
    })
}

/// A proof's footnote: its references written out and separated by `; `,
/// checked to be found again, exactly, as references in running prose
/// (SPEC.md §14.1), so readers that link notes link each one.
pub fn proof_note(refs: &[String]) -> Result<String> {
    let text = refs.iter().map(|r| written(r)).collect::<Result<Vec<_>>>()?.join("; ");
    let found: Vec<String> = sheaf_refs::prose::find(&text).into_iter().map(|f| f.osis).collect();
    if found != refs {
        return bad(format!("the note {text:?} would be read as {found:?}, not {refs:?}"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proofs_are_written_as_people_write_them_and_read_back() {
        let refs: Vec<String> = ["Ps.19.1-Ps.19.3", "Rom.1.32-Rom.2.1", "Ps.88", "2Chr.29-2Chr.30", "1John.5.11-1John.5.12", "Jude.1.6"].iter().map(|s| s.to_string()).collect();
        assert_eq!(proof_note(&refs).unwrap(), "Psalm 19:1–3; Romans 1:32–2:1; Psalm 88; 2 Chronicles 29–30; 1 John 5:11–12; Jude 1:6");
        assert!(proof_note(&["Rom.17.1".to_string()]).is_err());
    }
}
