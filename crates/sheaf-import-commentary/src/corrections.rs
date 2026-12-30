//! A book's transcription slips mended from its printing: a TSV whose rows
//! say where a text is, what it says and what the printing says. A row
//! that doesn't match as it says fails the import, so the file can't drift
//! from the source quietly.
//!
//! - `p.N<TAB>text<TAB>printed`: on printed page `N` (from its `pb` to the
//!   next), the text, markup included, must occur exactly once;
//! - `ID<TAB>text<TAB>printed`: likewise in the part `ID`'s own text, from
//!   its `div` to the next part's beginning or end; or, when `ID` is
//!   another element's (a paragraph, heading or line: CCEL gives each one
//!   an id), in that element, to its own end tag;
//! - `*<TAB>word<TAB>printed word<TAB>count`: the whole word, outside
//!   markup and with its case as given, exactly `count` times in the body.
//!
//! In a plain-text file ([`apply_text`]) a row's place names the file (its
//! name without `.txt`) and its text must occur exactly once in it.
//!
//! A space in a row's text matches any run of white space in the source (a
//! transcription wraps its lines anywhere); `\n` in the printed text is a
//! line break. `#` begins a comment line.

use std::path::Path;

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    /// `*`, `p.N`, or a part's or other element's id.
    pub place: String,
    pub wrong: String,
    pub right: String,
    /// For `*` rows: how many times the word must be found.
    pub count: usize,
    /// The row's line in its file, for messages.
    pub line: usize,
}

pub fn read(path: &Path) -> Result<Vec<Correction>> {
    let text = std::fs::read_to_string(path)?;
    let name = path.display();
    let mut out = Vec::new();
    for (i, l) in text.lines().enumerate() {
        if l.trim().is_empty() || l.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = l.split('\t').collect();
        let bad = || Error::Invalid(format!("{name}:{}: {l:?}: want place, text, printed (and a count for *)", i + 1));
        let c = match f.as_slice() {
            ["*", w, r, n] => {
                if w.contains(char::is_whitespace) || w.is_empty() {
                    return Err(Error::Invalid(format!("{name}:{}: a * row's text must be one word", i + 1)));
                }
                Correction { place: "*".into(), wrong: w.to_string(), right: r.to_string(), count: n.parse().map_err(|_| bad())?, line: i + 1 }
            }
            [p, w, r] if *p != "*" && !p.is_empty() && !w.trim().is_empty() => {
                Correction { place: p.to_string(), wrong: w.to_string(), right: r.replace("\\n", "\n"), count: 1, line: i + 1 }
            }
            _ => return Err(bad()),
        };
        if c.wrong == c.right {
            return Err(Error::Invalid(format!("{name}:{}: the printed text is the same", i + 1)));
        }
        out.push(c);
    }
    Ok(out)
}

/// Where `wrong` occurs in `hay[from..to]`, a space in it matching any white space.
fn find_all(hay: &str, from: usize, to: usize, wrong: &str) -> Vec<(usize, usize)> {
    let parts: Vec<&str> = wrong.split_whitespace().collect();
    let lead = wrong.starts_with(char::is_whitespace);
    let trail = wrong.ends_with(char::is_whitespace);
    let b = hay.as_bytes();
    let ws = |mut k: usize| {
        let s = k;
        while k < to && b[k].is_ascii_whitespace() {
            k += 1;
        }
        (k > s).then_some(k)
    };
    let mut out = Vec::new();
    let mut start = from;
    while let Some(off) = hay[start..to].find(parts[0]) {
        let s = start + off;
        // on to the next character (a row may begin with a letter of several bytes)
        start = s + hay[s..].chars().next().map_or(1, char::len_utf8);
        let mut k = s + parts[0].len();
        let mut ok = true;
        for p in &parts[1..] {
            match ws(k) {
                Some(n) if hay[n..to].starts_with(p) => k = n + p.len(),
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        let mut s0 = s;
        if ok && lead {
            let mut j = s;
            while j > from && b[j - 1].is_ascii_whitespace() {
                j -= 1;
            }
            ok = j < s;
            s0 = j;
        }
        if ok && trail {
            match ws(k) {
                Some(n) => k = n,
                None => ok = false,
            }
        }
        if ok {
            out.push((s0, k));
        }
    }
    out
}

/// The number of the `<pb n="…"` at `at`.
fn pb_n(text: &str, at: usize) -> Option<&str> {
    let r = text[at..].strip_prefix("<pb n=\"")?;
    r.split('"').next()
}

/// The region a place names: a page's text or a part's own text. A page
/// break that repeats the one before it (CCEL marks a page again at a
/// chapter's heading) belongs to the same page.
fn region(text: &str, place: &str) -> Result<(usize, usize)> {
    let starts: Vec<usize> = if let Some(n) = place.strip_prefix("p.") {
        let pat = format!("<pb n=\"{n}\"");
        text.match_indices(&pat)
            .map(|(i, _)| i)
            .filter(|&i| text[..i].rfind("<pb n=\"").and_then(|j| pb_n(text, j)) != Some(n))
            .collect()
    } else {
        let pat = format!(" id=\"{place}\"");
        text.match_indices(&pat)
            .filter(|(i, _)| {
                let open = text[..*i].rfind('<').unwrap_or(0);
                !text[open..].starts_with("</") && !text[open..*i].contains('>')
            })
            .map(|(i, _)| i)
            .collect()
    };
    let what = if place.starts_with("p.") { "page" } else { "part" };
    let s = match starts.as_slice() {
        [s] => *s,
        [] => return Err(Error::Invalid(format!("corrections: no {what} {place}"))),
        _ => return Err(Error::Invalid(format!("corrections: {what} {place} is there {} times", starts.len()))),
    };
    let s = s + text[s..].find('>').ok_or_else(|| Error::Invalid(format!("corrections: {place}: tag not closed")))? + 1;
    let open = text[..s].rfind('<').unwrap_or(0);
    let name: String = text[open + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '.').collect();
    let end = if let Some(n) = place.strip_prefix("p.") {
        text[s..].match_indices("<pb n=\"").map(|(e, _)| s + e).find(|&e| pb_n(text, e) != Some(n))
    } else if !name.starts_with("div") {
        if text[..s].ends_with("/>") {
            return Err(Error::Invalid(format!("corrections: {place} is an empty element")));
        }
        Some(element_end(text, s, &name).ok_or_else(|| Error::Invalid(format!("corrections: {place}: <{name}> not closed")))?)
    } else {
        [text[s..].find("<div"), text[s..].find("</div")].into_iter().flatten().min().map(|e| s + e)
    };
    Ok((s, end.unwrap_or(text.len())))
}

/// Where the element `name` whose content begins at `from` ends: its own
/// end tag, past any of the same name inside it.
fn element_end(text: &str, from: usize, name: &str) -> Option<usize> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut depth = 0usize;
    let mut at = from;
    loop {
        let c = at + text[at..].find(&close)?;
        // tags of the same name opened before it (not `<name2`, nor empty ones)
        let opened = text[at..c]
            .match_indices(&open)
            .filter(|(i, _)| {
                let r = &text[at + i + open.len()..c];
                r.starts_with([' ', '>', '\n', '\t']) && !r[..r.find('>').unwrap_or(r.len())].ends_with('/')
            })
            .count();
        depth += opened;
        if depth == 0 {
            return Some(c);
        }
        depth -= 1;
        at = c + close.len();
    }
}

/// Whole words `w` in `text[from..]` outside markup.
fn words(text: &str, from: usize, w: &str, markup: bool) -> Vec<(usize, usize)> {
    let b = text.as_bytes();
    let is_word = |c: char| c.is_alphanumeric() || c == '\'';
    let mut out = Vec::new();
    let mut in_tag = false;
    let mut k = from;
    while k < text.len() {
        let c = text[k..].chars().next().unwrap_or(' ');
        if c == '<' && markup {
            in_tag = true;
        } else if c == '>' && markup {
            in_tag = false;
        } else if !in_tag && text[k..].starts_with(w) {
            let before = text[..k].chars().next_back().is_some_and(is_word);
            let after = text[k + w.len()..].chars().next().is_some_and(is_word);
            if !before && !after && (k == 0 || b[k - 1] != b'&') {
                out.push((k, k + w.len()));
                k += w.len();
                continue;
            }
        }
        k += c.len_utf8();
    }
    out
}

/// The printed text for `found` (which matched `wrong`): only the words
/// that differ are replaced, so the file's own white space around them
/// (its line ends, its paragraphs) stays as it was. A printed text with a
/// line break of its own replaces the whole match.
fn mend(found: &str, wrong: &str, right: &str) -> String {
    let ww: Vec<&str> = wrong.split_whitespace().collect();
    let rw: Vec<&str> = right.split_whitespace().collect();
    let mut fw: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (i, c) in found.char_indices() {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                fw.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        fw.push((s, found.len()));
    }
    if right.contains('\n') || fw.len() != ww.len() || fw.is_empty() {
        return right.to_string();
    }
    let n = ww.len();
    let p = ww.iter().zip(&rw).take_while(|(a, b)| a == b).count();
    let s = ww[p..].iter().rev().zip(rw[p..].iter().rev()).take_while(|(a, b)| a == b).count();
    let middle = rw[p..rw.len() - s].join(" ");
    let (from, to, with) = if p < n - s {
        // words replaced (or left out, with the space after them)
        let (a, z) = (fw[p].0, fw[n - s - 1].1);
        if middle.is_empty() {
            match (fw.get(n - s), p.checked_sub(1)) {
                (Some(next), _) => (a, next.0, String::new()),
                (None, Some(prev)) => (fw[prev].1, z, String::new()),
                (None, None) => (a, z, String::new()),
            }
        } else {
            (a, z, middle)
        }
    } else if p < n {
        // words added before the next one
        (fw[p].0, fw[p].0, format!("{middle} "))
    } else {
        (fw[n - 1].1, fw[n - 1].1, format!(" {middle}"))
    };
    format!("{}{with}{}", &found[..from], &found[to..])
}

/// Apply the corrections to a file's text: the mended text and how many
/// places were mended.
pub fn apply(text: &str, cs: &[Correction]) -> Result<(String, usize)> {
    apply_in(text, cs, true)
}

/// [`apply`] for a plain-text file: every row's place is the whole file
/// (the caller picks the rows for it), and `*` rows count words anywhere.
pub fn apply_text(text: &str, cs: &[&Correction]) -> Result<(String, usize)> {
    let cs: Vec<Correction> = cs.iter().map(|&c| c.clone()).collect();
    apply_in(text, &cs, false)
}

fn apply_in(text: &str, cs: &[Correction], markup: bool) -> Result<(String, usize)> {
    let body = if markup { text.find("<ThML.body").unwrap_or(0) } else { 0 };
    let mut edits: Vec<(usize, usize, String, usize)> = Vec::new();
    let mut problems = Vec::new();
    for c in cs {
        let found = if c.place == "*" {
            words(text, body, &c.wrong, markup)
        } else if !markup {
            find_all(text, 0, text.len(), &c.wrong)
        } else {
            let (s, e) = region(text, &c.place).map_err(|e| Error::Invalid(format!("correction line {}: {e}", c.line)))?;
            find_all(text, s, e, &c.wrong)
        };
        if found.len() != c.count {
            problems.push(format!("line {} ({} {:?}): found {} times, not {}", c.line, c.place, c.wrong, found.len(), c.count));
            continue;
        }
        edits.extend(found.into_iter().map(|(s, e)| (s, e, mend(&text[s..e], &c.wrong, &c.right), c.line)));
    }
    if !problems.is_empty() {
        return Err(Error::Invalid(format!("corrections that don't match as they say:\n  {}", problems.join("\n  "))));
    }
    edits.sort();
    let overlaps: Vec<String> = edits.windows(2).filter(|w| w[1].0 < w[0].1).map(|w| format!("lines {} and {}", w[0].3, w[1].3)).collect();
    if !overlaps.is_empty() {
        return Err(Error::Invalid(format!("corrections that overlap: {}", overlaps.join("; "))));
    }
    let n = edits.len();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (s, e, r, _) in edits {
        out.push_str(&text[at..s]);
        out.push_str(&r);
        at = e;
    }
    out.push_str(&text[at..]);
    Ok((out, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(place: &str, w: &str, r: &str, n: usize) -> Correction {
        Correction { place: place.into(), wrong: w.into(), right: r.into(), count: n, line: 1 }
    }

    const T: &str = "<ThML><ThML.body><div1 title=\"A\" id=\"a\"><p>one\ntwo <b>three</b></p>\n<pb n=\"2\" id=\"a-Page_2\" />four five five</p><div2 id=\"b\"><p>five six</p></div2></div1></ThML.body></ThML>";

    #[test]
    fn rows_match_once_where_they_say() {
        let (t, n) = apply(T, &[c("a", "one two", "one, two", 1), c("p.2", "four", "Four", 1)]).unwrap();
        assert_eq!(n, 2);
        assert!(t.contains("<p>one,\ntwo <b>") && t.contains("/>Four five"));
        // twice on page 2 (part b's text is on it too)
        assert!(apply(T, &[c("p.2", "five", "5", 1)]).unwrap_err().to_string().contains("found 3 times"));
        // a page marked again (at a heading) is the same page
        let t2 = T.replace("<div2 id=\"b\">", "<div2 id=\"b\"><pb n=\"2\" />");
        assert_eq!(apply(&t2, &[c("p.2", "six", "6", 1)]).unwrap().0.matches("five 6").count(), 1);
        // part a's own text stops where part b begins
        assert!(apply(T, &[c("a", "six", "6", 1)]).unwrap_err().to_string().contains("found 0 times"));
        assert!(apply(T, &[c("p.9", "four", "4", 1)]).unwrap_err().to_string().contains("no page p.9"));
        assert!(apply(T, &[c("a", "one", "1", 1), c("a", "one two", "x", 1)]).unwrap_err().to_string().contains("overlap"));
    }

    #[test]
    fn rows_may_name_a_paragraph() {
        let t = "<ThML><ThML.body><div1 id=\"a\"><p id=\"a-p1\">one <i id=\"a-p1.1\">two</i> one</p><div style=\"x\" id=\"a-p2\"><l>one</l></div><p id=\"a-p3\">one two</p><p id=\"a-p4\">three <p id=\"x\">three</p> four</p> four</div1></ThML.body></ThML>";
        // a paragraph's own text, after a block that ended the part's
        let (m, n) = apply(t, &[c("a-p3", "one two", "1 2", 1), c("a-p1.1", "two", "2", 1)]).unwrap();
        assert_eq!((m.contains(">1 2</p>"), m.contains(">2</i>"), n), (true, true, 2));
        assert!(apply(t, &[c("a-p1", "one", "1", 1)]).unwrap_err().to_string().contains("found 2 times"));
        assert!(apply(t, &[c("a", "four", "4", 1)]).unwrap_err().to_string().contains("found 0 times"));
        // to its own end tag, past one of the same name inside it
        assert!(apply(t, &[c("a-p4", "three", "3", 1)]).unwrap_err().to_string().contains("found 2 times"));
        assert!(apply(t, &[c("a-p4", "four", "4", 1)]).unwrap().0.contains("</p> 4</p> four"));
    }

    #[test]
    fn rows_may_begin_with_letters_of_several_bytes() {
        let t = "<ThML><ThML.body><div1 id=\"a\"><p>Βͺλος ΒΒͺλος</p></div1></ThML.body></ThML>";
        let (m, n) = apply(t, &[c("a", "ΒΒͺλος", "Βίβλος", 1)]).unwrap();
        assert_eq!((m.contains("Βͺλος Βίβλος"), n), (true, 1));
        assert!(apply(t, &[c("a", "Βͺλος", "x", 1)]).unwrap_err().to_string().contains("found 2 times"));
    }

    #[test]
    fn plain_text_rows_match_once_in_the_file() {
        let t = "One <two> three\nthree four";
        let a = c("f", "two> three", "two three", 1);
        let (m, n) = apply_text(t, &[&a]).unwrap();
        assert_eq!((m.as_str(), n), ("One <two three\nthree four", 1));
        assert!(apply_text(t, &[&c("f", "three", "3", 1)]).unwrap_err().to_string().contains("found 2 times"));
        // no markup in plain text: words inside <…> count
        assert_eq!(apply_text(t, &[&c("*", "two", "2", 1)]).unwrap().0, "One <2> three\nthree four");
    }

    #[test]
    fn only_the_words_that_differ_are_replaced() {
        assert_eq!(mend("crises.\n\n\nUNFAILING STABS AND", "crises. UNFAILING STABS AND", "crises. UNFAILING STARS AND"), "crises.\n\n\nUNFAILING STARS AND");
        assert_eq!(mend("name.' Oh I\nif that", "name.' Oh I if that", "name.' Oh! if that"), "name.' Oh!\nif that");
        assert_eq!(mend("notion of\nprivileged", "notion of privileged", "notion of the unity, of\nprivileged"), "notion of the unity, of\nprivileged");
        assert_eq!(mend("notion of\nprivileged", "notion of privileged", "notion of the unity of privileged"), "notion of\nthe unity of privileged");
        assert_eq!(mend("of the of\n'secret'", "of the of 'secret'", "of the 'secret'"), "of the 'secret'");
    }

    #[test]
    fn star_rows_count_whole_words_outside_markup() {
        let (t, n) = apply(T, &[c("*", "five", "5", 3)]).unwrap();
        assert_eq!(n, 3);
        assert!(t.contains("four 5 5") && t.contains("5 six"));
        assert!(apply(T, &[c("*", "fiv", "5", 3)]).unwrap_err().to_string().contains("found 0 times"));
        assert!(apply(T, &[c("*", "p", "q", 1)]).unwrap_err().to_string().contains("found 0 times"));
    }
}
