//! eBible.org's catalogue (`translations.csv`): title, licence and dates for
//! each translation, so imports record where a text came from and under
//! what terms. A translation eBible marks as not redistributable is refused.

use crate::{Error, Meta, Result};

/// One row of `translations.csv`, the fields we use.
#[derive(Debug, Clone, Default)]
pub struct Entry {
    pub language_code: String,
    pub id: String,
    pub title: String,
    pub short_title: String,
    pub sword_name: String,
    pub copyright: String,
    pub redistributable: bool,
    pub update_date: String,
    pub text_direction: String,
}

/// Split one CSV record (RFC 4180 quoting).
fn fields(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// Find a translation in the catalogue text.
pub fn find(csv: &str, id: &str) -> Result<Entry> {
    let mut lines = csv.trim_start_matches('\u{feff}').lines();
    let header = fields(lines.next().unwrap_or(""));
    let col = |name: &str| header.iter().position(|h| h == name).ok_or_else(|| Error::Invalid(format!("translations.csv has no {name} column")));
    let (lc, tid, title, short, sword, copy, redist, date, dir) = (
        col("languageCode")?,
        col("translationId")?,
        col("title")?,
        col("shortTitle")?,
        col("swordName")?,
        col("Copyright")?,
        col("Redistributable")?,
        col("UpdateDate")?,
        col("textDirection")?,
    );
    for l in lines {
        let f = fields(l);
        if f.get(tid).map(String::as_str) == Some(id) {
            let g = |i: usize| f.get(i).cloned().unwrap_or_default();
            return Ok(Entry {
                language_code: g(lc),
                id: g(tid),
                title: g(title),
                short_title: g(short),
                sword_name: g(sword),
                copyright: g(copy),
                redistributable: g(redist).eq_ignore_ascii_case("true"),
                update_date: g(date),
                text_direction: g(dir),
            });
        }
    }
    Err(Error::Invalid(format!("{id} is not in the eBible catalogue")))
}

/// ISO 639-3 codes eBible uses, as the shortest BCP 47 tag.
fn language(code: &str) -> String {
    match code {
        "eng" => "en".into(),
        other => other.into(),
    }
}

/// Metadata for an eBible translation. The licence comes from `license`
/// when given; otherwise only a public-domain statement in the catalogue is
/// accepted, and anything else is refused until a licence is stated.
pub fn meta(e: &Entry, license: Option<&str>) -> Result<Meta> {
    if !e.redistributable {
        return Err(Error::Invalid(format!("eBible marks {} as not redistributable ({})", e.id, e.copyright)));
    }
    let pd = e.copyright.to_lowercase().contains("public domain");
    let spdx = match (license, pd) {
        (Some(l), _) => l.to_string(),
        (None, true) => "LicenseRef-public-domain".to_string(),
        (None, false) => {
            return Err(Error::Invalid(format!(
                "{}: the catalogue says {:?}; check its copyright page and pass the SPDX licence (e.g. --license CC-BY-SA-4.0)",
                e.id, e.copyright
            )));
        }
    };
    // eBible's ids are the clearest short labels: eng-web → WEB, engylt → YLT
    let code = e.id.strip_prefix(e.language_code.as_str()).unwrap_or(&e.id).trim_start_matches('-');
    let abbreviation = if code.is_empty() { e.id.to_uppercase() } else { code.to_uppercase() };
    Ok(Meta {
        id: format!("org.ebible.{}", e.id),
        title: e.title.clone(),
        abbreviation,
        language: language(&e.language_code),
        permitted_uses: "display,redistribute,modify,commercial,ai-ingest".into(),
        license_notes: Some(format!("{} (eBible.org catalogue)", e.copyright)),
        license_spdx: spdx,
        attribution: None,
        source: format!("https://ebible.org/find/details.php?id={}", e.id),
        revision: e.update_date.clone(),
        scheme_slug: e.id.to_lowercase(),
        ref_map: vec![],
        drop_strongs: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "\u{feff}\"languageCode\",\"translationId\",\"title\",\"Redistributable\",\"Copyright\",\"UpdateDate\",\"swordName\",\"shortTitle\",\"textDirection\"\n\
\"eng\",\"eng-web\",\"World English Bible, Classic\",\"True\",\"public domain\",\"2025-01-01\",\"\",\"WEB\",\"ltr\"\n\
\"eng\",\"engnasb\",\"NASB\",\"False\",\"© Lockman\",\"2025-01-01\",\"\",\"\",\"ltr\"\n\
\"eng\",\"englsv\",\"Literal Standard Version\",\"True\",\"© 2020 Covenant Press\",\"2025-01-01\",\"\",\"\",\"ltr\"\n";

    #[test]
    fn licences_are_never_assumed() {
        let web = find(CSV, "eng-web").unwrap();
        assert_eq!(web.title, "World English Bible, Classic");
        let m = meta(&web, None).unwrap();
        assert_eq!((m.id.as_str(), m.license_spdx.as_str(), m.language.as_str(), m.abbreviation.as_str()), ("org.ebible.eng-web", "LicenseRef-public-domain", "en", "WEB"));
        assert!(meta(&find(CSV, "engnasb").unwrap(), Some("CC0-1.0")).is_err(), "not redistributable: refused whatever is claimed");
        let lsv = find(CSV, "englsv").unwrap();
        assert!(meta(&lsv, None).is_err(), "copyrighted: a licence must be stated");
        assert_eq!(meta(&lsv, Some("CC-BY-SA-4.0")).unwrap().license_spdx, "CC-BY-SA-4.0");
        assert!(find(CSV, "nope").is_err());
    }
}
