//! Turning running text into tokens, for importers.
//!
//! Sources such as USFM and OSIS deliver text in pieces, each with
//! attributes (a Strong's number on a `\w` word, "supplied" on an `\add`
//! span). [`TokenBuilder`] splits the pieces into word tokens with their
//! trailing punctuation and spacing in `after` (SPEC.md §5.3), and attaches
//! the attributes as layer values. Leading punctuation (an opening quote)
//! stays on the word it opens.
//!
//! Values meant for the *next* word (a heading, a paragraph start) and for
//! the *current* word (a footnote) are kept until there is a word to carry
//! them, even across verse boundaries, so nothing is silently dropped.

/// A finished token: text, the punctuation and spacing after it, and its
/// layer values as (layer id, value), in the order they were added.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuiltToken {
    pub text: String,
    pub after: String,
    pub values: Vec<(String, String)>,
}

impl BuiltToken {
    pub fn get(&self, layer: &str) -> Option<&str> {
        self.values.iter().find(|(l, _)| l == layer).map(|(_, v)| v.as_str())
    }
    pub fn all<'a>(&'a self, layer: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.values.iter().filter(move |(l, _)| l == layer).map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Default)]
pub struct TokenBuilder {
    /// The token being built (not yet finished: more punctuation may follow).
    cur: Option<BuiltToken>,
    /// Whether `cur` has reached its trailing part (punctuation or space seen).
    in_after: bool,
    /// Finished tokens of the current unit (verse).
    done: Vec<BuiltToken>,
    /// Punctuation waiting to open the next word.
    prefix: String,
    /// Values for the next word (headings, paragraph marks).
    next_values: Vec<(String, String)>,
    /// Values for the current word that arrived before any word (a note at
    /// the start of a verse): given to the next word.
    orphan_values: Vec<(String, String)>,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || is_mark(c)
}

/// Combining marks (accents, Hebrew points) belong to the letter before them.
fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05C7 | 0x0610..=0x061A | 0x064B..=0x065F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Characters that stay inside a word when a letter follows them on the
/// same word: apostrophes ("Lord’s") and hyphens ("well-pleased").
fn is_joiner(c: char) -> bool {
    // the en dash too: some editions write "Beth–peor"
    matches!(c, '\'' | '’' | '-' | '\u{2010}' | '\u{2011}' | '\u{2013}' | '\u{05BE}')
}

impl TokenBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed text. `values` apply to every word that has a letter in this piece.
    pub fn text(&mut self, s: &str, values: &[(&str, &str)]) {
        let chars: Vec<char> = s.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            if c.is_whitespace() {
                if !self.prefix.is_empty() {
                    // punctuation standing alone: it ends the previous word
                    self.prefix_to_previous();
                }
                if let Some(cur) = &mut self.cur {
                    self.in_after = true;
                    if !cur.after.ends_with(' ') {
                        cur.after.push(' ');
                    }
                }
            } else if is_word_char(c) {
                let continues = self.cur.is_some() && !self.in_after;
                if !continues {
                    self.start_word();
                }
                let cur = self.cur.as_mut().expect("a word is open");
                cur.text.push(c);
                for (l, v) in values {
                    if !cur.values.iter().any(|(a, b)| a == l && b == v) {
                        cur.values.push((l.to_string(), v.to_string()));
                    }
                }
            } else if is_joiner(c)
                && !self.in_after
                && chars.get(i + 1).is_some_and(|n| is_word_char(*n))
                && let Some(cur) = &mut self.cur
            {
                cur.text.push(c);
            } else {
                match &mut self.cur {
                    // after a space, punctuation opens the next word
                    Some(cur) if self.in_after && cur.after.ends_with(' ') => self.prefix.push(c),
                    Some(cur) => {
                        cur.after.push(c);
                        self.in_after = true;
                    }
                    None => self.prefix.push(c),
                }
            }
        }
    }

    fn start_word(&mut self) {
        if let Some(prev) = self.cur.take() {
            self.done.push(prev);
        }
        let mut t = BuiltToken { text: std::mem::take(&mut self.prefix), ..Default::default() };
        t.values.append(&mut self.next_values);
        t.values.append(&mut self.orphan_values);
        self.cur = Some(t);
        self.in_after = false;
    }

    fn prefix_to_previous(&mut self) {
        let p = std::mem::take(&mut self.prefix);
        if let Some(t) = self.cur.as_mut().or(self.done.last_mut()) {
            // keep the space before it: "word — next"
            t.after = format!("{}{p} ", t.after);
        } else {
            // nothing before it in this unit: it stays to open the next word
            self.prefix = p;
        }
    }

    /// A value for the next word (e.g. `heading.before`, `paragraph.before`).
    pub fn before_next(&mut self, layer: &str, value: &str) {
        self.next_values.push((layer.to_string(), value.to_string()));
    }

    /// A value for the word just written (e.g. a `footnote`). With no word
    /// yet in this unit, it goes to the next word.
    pub fn on_current(&mut self, layer: &str, value: &str) {
        match &mut self.cur {
            Some(t) => t.values.push((layer.to_string(), value.to_string())),
            None => self.orphan_values.push((layer.to_string(), value.to_string())),
        }
    }

    /// Whether the current unit has any word yet.
    pub fn is_empty(&self) -> bool {
        self.cur.is_none() && self.done.is_empty()
    }

    /// Finish the current unit (verse) and return its tokens. Values waiting
    /// for a next word are kept for the next unit.
    pub fn finish_unit(&mut self) -> Vec<BuiltToken> {
        if !self.prefix.is_empty() && (self.cur.is_some() || !self.done.is_empty()) {
            self.prefix_to_previous();
        }
        if let Some(t) = self.cur.take() {
            self.done.push(t);
        }
        self.in_after = false;
        let mut out = std::mem::take(&mut self.done);
        for t in &mut out {
            // runs of whitespace become one space; words always have a separator
            let mut a = String::with_capacity(t.after.len());
            for c in t.after.chars() {
                if c.is_whitespace() {
                    if !a.ends_with(' ') {
                        a.push(' ');
                    }
                } else {
                    a.push(c);
                }
            }
            t.after = if a.is_empty() { " ".into() } else { a };
        }
        // no word ends without a separator except at the end of the unit
        if let Some(last) = out.last_mut() {
            last.after = last.after.trim_end().to_string();
        }
        out
    }

    /// Take the values still waiting for the next word ([`Self::before_next`]),
    /// e.g. a blank line at the end of an introduction, which must not go
    /// to the first verse.
    pub fn take_pending(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.next_values)
    }

    /// Take the values meant for "the current word" that arrived when the
    /// unit had no word (e.g. a footnote on a verse with no text), so the
    /// caller can place them; otherwise they would go to the next word,
    /// wherever that is.
    pub fn take_orphans(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.orphan_values)
    }

    /// Values still waiting for a word (reported by importers at the end,
    /// so nothing is lost silently), and any stray leading punctuation.
    pub fn leftovers(&self) -> (Vec<(String, String)>, &str) {
        let mut v = self.next_values.clone();
        v.extend(self.orphan_values.iter().cloned());
        (v, &self.prefix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(ts: &[BuiltToken]) -> Vec<(String, String)> {
        ts.iter().map(|t| (t.text.clone(), t.after.clone())).collect()
    }

    #[test]
    fn punctuation_quotes_and_joiners() {
        let mut b = TokenBuilder::new();
        b.text("And God said, “Let there be light,” and there was light—the Lord’s well-pleased day. ", &[]);
        let t = b.finish_unit();
        let w = words(&t);
        assert_eq!(w[2], ("said".into(), ", ".into()));
        assert_eq!(w[3], ("“Let".into(), " ".into()));
        assert_eq!(w[6], ("light".into(), ",” ".into()));
        assert_eq!(w[10], ("light".into(), "—".into()));
        assert_eq!(w[11].0, "the");
        assert_eq!(w[12].0, "Lord’s");
        assert_eq!(w[13].0, "well-pleased");
        assert_eq!(t.last().unwrap().after, ".", "the unit's end is trimmed");
        let shown: String = t.iter().map(|t| format!("{}{}", t.text, t.after)).collect();
        assert_eq!(shown, "And God said, “Let there be light,” and there was light—the Lord’s well-pleased day.");
    }

    #[test]
    fn attributes_pieces_and_notes() {
        let mut b = TokenBuilder::new();
        b.before_next("heading.before", "The Creation");
        b.on_current("footnote", "a note before any word");
        b.text("In ", &[]);
        b.text("the beginning", &[("strongs", "H7225")]);
        b.text(" ", &[]);
        b.text("God", &[("strongs", "H430")]);
        b.on_current("footnote", "Heb. Elohim");
        b.text(" created.", &[]);
        b.before_next("heading.before", "Next section");
        let t = b.finish_unit();
        assert_eq!(t[0].get("heading.before"), Some("The Creation"));
        assert_eq!(t[0].get("footnote"), Some("a note before any word"));
        assert_eq!(t[1].get("strongs"), Some("H7225"));
        assert_eq!(t[2].get("strongs"), Some("H7225"), "a phrase's number goes on each word");
        assert_eq!(t[3].get("strongs"), Some("H430"));
        assert_eq!(t[3].get("footnote"), Some("Heb. Elohim"));
        assert!(t[4].values.is_empty());
        // the heading waits for the next verse's first word
        b.text("Next.", &[]);
        assert_eq!(b.finish_unit()[0].get("heading.before"), Some("Next section"));
        assert!(b.leftovers().0.is_empty());
    }

    #[test]
    fn stray_punctuation_joins_the_previous_word() {
        let mut b = TokenBuilder::new();
        b.text("word — next ", &[]);
        let t = b.finish_unit();
        assert_eq!(words(&t), [("word".into(), " — ".into()), ("next".into(), "".into())]);
        b.text("“", &[]);
        b.text("Hello", &[]);
        assert_eq!(b.finish_unit()[0].text, "“Hello");
    }
}
