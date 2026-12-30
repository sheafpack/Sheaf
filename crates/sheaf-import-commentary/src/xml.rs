//! An XML file read into a tree, for the strict readers of TEI and ThML
//! (Poole's *Annotations*, and Sheaf's confessions): every element keeps
//! its attributes, children and where it starts, so a reader can name what
//! it knows and refuse the rest. The document type and comments are left
//! out; entities are XML's own.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::{Error, Result};

#[derive(Debug, Clone)]
pub enum Node {
    El(El),
    Text(String),
}

#[derive(Debug, Clone)]
pub struct El {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub kids: Vec<Node>,
    /// Where it starts in the file, for messages.
    pub at: u64,
}

impl El {
    pub fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }

    /// The element with this `id`.
    pub fn by_id(&self, id: &str) -> Option<&El> {
        if self.attr("id") == Some(id) {
            return Some(self);
        }
        self.els().find_map(|e| e.by_id(id))
    }

    pub fn els(&self) -> impl Iterator<Item = &El> {
        self.kids.iter().filter_map(|k| match k {
            Node::El(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// Its text, markup left out.
    pub fn plain(&self) -> String {
        let mut s = String::new();
        for k in &self.kids {
            match k {
                Node::Text(t) => s.push_str(t),
                Node::El(e) => s.push_str(&e.plain()),
            }
        }
        s
    }
}

fn attrs_of(e: &BytesStart<'_>, at: &str) -> Result<Vec<(String, String)>> {
    let mut v = Vec::new();
    for a in e.attributes() {
        let a = a.map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        let k = String::from_utf8_lossy(a.key.local_name().as_ref()).into_owned();
        let raw = std::str::from_utf8(&a.value).map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        let val = quick_xml::escape::unescape(raw).map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        v.push((k, val.into_owned()));
    }
    Ok(v)
}

/// Read an XML file into a tree (the document type and comments left out).
pub fn parse(text: &str, name: &str) -> Result<El> {
    let mut rd = Reader::from_str(text);
    let mut stack = vec![El { name: String::new(), attrs: vec![], kids: vec![], at: 0 }];
    let push_text = |stack: &mut Vec<El>, s: &str| {
        let top = stack.last_mut().expect("the root stays");
        if let Some(Node::Text(t)) = top.kids.last_mut() {
            t.push_str(s);
        } else {
            top.kids.push(Node::Text(s.to_string()));
        }
    };
    loop {
        let pos = rd.buffer_position();
        let at = format!("{name} byte {pos}");
        let ev = rd.read_event().map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
        match ev {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let el = El { name: String::from_utf8_lossy(e.local_name().as_ref()).into_owned(), attrs: attrs_of(e, &at)?, kids: vec![], at: pos };
                if matches!(ev, Event::Empty(_)) {
                    stack.last_mut().expect("the root stays").kids.push(Node::El(el));
                } else {
                    stack.push(el);
                }
            }
            Event::End(ref e) => {
                let n = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                let el = stack.pop().filter(|el| el.name == n && !el.name.is_empty()).ok_or_else(|| Error::Invalid(format!("{at}: </{n}> closes nothing open")))?;
                stack.last_mut().ok_or_else(|| Error::Invalid(format!("{at}: unbalanced markup")))?.kids.push(Node::El(el));
            }
            Event::Text(t) => push_text(&mut stack, &t.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?),
            Event::CData(t) => push_text(&mut stack, &t.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?),
            Event::GeneralRef(r) => {
                let n = r.decode().map_err(|x| Error::Invalid(format!("{at}: {x}")))?;
                let entity = format!("&{n};");
                let s = quick_xml::escape::unescape(&entity).map_err(|x| Error::Invalid(format!("{at}: the entity {entity} isn't known: {x}")))?.into_owned();
                push_text(&mut stack, &s);
            }
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::DocType(_) | Event::PI(_) => {}
        }
    }
    let root = stack.pop().filter(|_| stack.is_empty()).ok_or_else(|| Error::Invalid(format!("{name}: ends inside an element")))?;
    Ok(root)
}
