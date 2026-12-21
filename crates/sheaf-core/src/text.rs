//! Text normalisation shared by importers and readers (SPEC.md §5.3).

use unicode_normalization::UnicodeNormalization;

/// Hebrew search form: consonants only (U+05D0..U+05EA).
pub fn hebrew_norm(s: &str) -> String {
    s.chars().filter(|c| ('\u{05D0}'..='\u{05EA}').contains(c)).collect()
}

/// Greek search form: lowercase, no diacritics, final sigma -> σ, letters only.
pub fn greek_norm(s: &str) -> String {
    s.nfd()
        .filter(|c| !('\u{0300}'..='\u{036F}').contains(c))
        .flat_map(char::to_lowercase)
        .map(|c| if c == 'ς' { 'σ' } else { c })
        .filter(|c| c.is_alphabetic())
        .collect()
}

/// Latin-script search form: lowercase letters and digits only.
pub fn latin_norm(s: &str) -> String {
    s.nfd()
        .filter(|c| !('\u{0300}'..='\u{036F}').contains(c))
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Search form of any token (SPEC.md §5.3), chosen by script: Hebrew
/// consonants, Greek without diacritics, otherwise Latin-style lowercase.
pub fn search_norm(s: &str) -> String {
    if s.chars().any(|c| ('\u{05D0}'..='\u{05EA}').contains(&c)) {
        hebrew_norm(s)
    } else if s.chars().any(|c| ('\u{0370}'..='\u{03FF}').contains(&c) || ('\u{1F00}'..='\u{1FFF}').contains(&c)) {
        greek_norm(s)
    } else {
        latin_norm(s)
    }
}

/// The search forms of the words in a run of text (SPEC.md §12): words are
/// separated by white space, dashes (–, —, --) and slashes.
pub fn run_words(s: &str) -> Vec<String> {
    s.split(|c: char| c.is_whitespace() || matches!(c, '–' | '—' | '/'))
        .flat_map(|w| w.split("--"))
        .map(search_norm)
        .filter(|w| !w.is_empty())
        .collect()
}

/// Strip HTML tags and collapse whitespace (for notes and headings).
pub fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    decode_char_refs(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Decode HTML character references in text: numeric ones (`&#1488;`,
/// `&#x5D0;`) and the common named ones. Anything else, including a bare `&`,
/// is left as it is.
pub fn decode_char_refs(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let decoded = rest[1..].find(';').filter(|&end| end <= 10).and_then(|end| {
            let name = &rest[1..1 + end];
            let c = if let Some(num) = name.strip_prefix('#') {
                let n = match num.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => num.parse::<u32>().ok(),
                };
                n.and_then(char::from_u32).filter(|c| *c != '\0')
            } else {
                match name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some('\u{a0}'),
                    "hellip" => Some('\u{2026}'),
                    "ndash" => Some('\u{2013}'),
                    "mdash" => Some('\u{2014}'),
                    "lsquo" => Some('\u{2018}'),
                    "rsquo" => Some('\u{2019}'),
                    "ldquo" => Some('\u{201c}'),
                    "rdquo" => Some('\u{201d}'),
                    _ => None,
                }
            };
            c.map(|c| (c, end + 2))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn norms() {
        assert_eq!(hebrew_norm("בְּרֵאשִׁ֖ית"), "בראשית");
        assert_eq!(greek_norm("Λόγος"), "λογοσ");
        assert_eq!(latin_norm("“Let"), "let");
        assert_eq!(latin_norm("LORD’s"), "lords");
        assert_eq!(search_norm("אֱלֹהִ֑ים"), "אלהים");
        assert_eq!(search_norm("Λόγος,"), "λογοσ");
        assert_eq!(search_norm("God,"), "god");
        assert_eq!(strip_html("<p class=|hdg|>The  Creation"), "The Creation");
        assert_eq!(strip_html("Or <i>a canopy</i>"), "Or a canopy");
        // character references are text (the BSB's acrostic headings, transliterations)
        assert_eq!(strip_html("<p class=|acrostic|>&#1492;<br> HE"), "ה HE");
        assert_eq!(strip_html("Hebrew <i>&#x5D0;</i> &amp; m&#275;&#333;n&hellip;"), "Hebrew א & mēōn…");
        assert_eq!(decode_char_refs("Smith & Sons &unknown; &#0; &#xZZ; &"), "Smith & Sons &unknown; &#0; &#xZZ; &");
    }
}
