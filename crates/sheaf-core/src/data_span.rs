//! Marks inside token-data values (SPEC.md §12.3): the styles, languages
//! and references of a footnote's text, in the optional table
//! `sheaf_data_span`. The value itself stays plain text in
//! `sheaf_token_data`, so readers that don't know the table lose only the
//! marks.

use rusqlite::{OptionalExtension, params};

use crate::{Error, LayerKind, Resource, Result, Writer};

pub const DATA_SPAN_SQL: &str = include_str!("../../../spec/schema/sheaf-0.3-data-span.sql");
pub const DATA_SPAN_TABLE: &str = "sheaf_data_span";

/// A mark inside a token-data value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataSpan {
    /// Which value of the token (its `seq`).
    pub seq: i64,
    /// The span layer's id: `style`, `lang`, `ref`.
    pub layer: String,
    /// Characters (Unicode scalar values) before the span, and in it.
    pub start: usize,
    pub len: usize,
    pub value: String,
}

impl Writer {
    /// Mark characters `start..start + len` of the value `seq` of the
    /// token-data layer `data_layer` at `pos` with a value of the span layer
    /// `span_layer` (creating `sheaf_data_span` the first time). The value
    /// must already be written, and the span must lie inside it.
    #[allow(clippy::too_many_arguments)]
    pub fn add_data_span(&mut self, data_layer: &str, pos: i64, seq: i64, span_layer: &str, start: usize, len: usize, value: &str) -> Result<()> {
        let (lid, kind, _) = self.layer(data_layer)?;
        if kind != LayerKind::TokenData {
            return Err(Error::Invalid(format!("{data_layer} isn't a token-data layer: its values can't hold marks")));
        }
        let (span_lid, span_kind, _) = self.layer(span_layer)?;
        if span_kind != LayerKind::SpanAttr {
            return Err(Error::Invalid(format!("{span_layer} isn't a span layer")));
        }
        if len == 0 {
            return Err(Error::Invalid(format!("an empty {span_layer} mark in {data_layer} at {pos}")));
        }
        self.flush_if_pending(pos)?;
        let text: Option<String> =
            self.conn.prepare_cached("SELECT value FROM sheaf_token_data WHERE lid = ?1 AND pos = ?2 AND seq = ?3")?.query_row(params![lid, pos, seq], |r| r.get(0)).optional()?;
        let Some(text) = text else {
            return Err(Error::Invalid(format!("no {data_layer} value {seq} at {pos} to mark")));
        };
        let chars = text.chars().count();
        if start + len > chars {
            return Err(Error::Invalid(format!("a {span_layer} mark at {start}+{len} past the end of {data_layer} at {pos} ({chars} characters)")));
        }
        let exists: bool = self.conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [DATA_SPAN_TABLE], |r| r.get::<_, i64>(0))? > 0;
        if !exists {
            self.conn.execute_batch(DATA_SPAN_SQL)?;
        }
        self.conn.prepare_cached("INSERT OR IGNORE INTO sheaf_data_span (lid, pos, seq, span_lid, start, len, value) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?.execute(params![
            lid,
            pos,
            seq,
            span_lid,
            start as i64,
            len as i64,
            value
        ])?;
        Ok(())
    }
}

impl Resource {
    /// Does this resource mark text inside token-data values?
    pub fn has_data_spans(&self) -> Result<bool> {
        Ok(self.conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [DATA_SPAN_TABLE], |r| r.get::<_, i64>(0))? > 0)
    }

    /// The marks in the values of the token-data layer `lid` on tokens
    /// `first..=last`: `(pos, mark)`, by position, value and start. Marks
    /// that don't fit their value are left out (`validate` reports them).
    pub fn data_spans(&self, lid: i64, first: i64, last: i64) -> Result<Vec<(i64, DataSpan)>> {
        if !self.has_data_spans()? {
            return Ok(vec![]);
        }
        let mut st = self.conn.prepare_cached(
            "SELECT s.pos, s.seq, l.id, s.start, s.len, s.value FROM sheaf_data_span s
               JOIN sheaf_layer l ON l.lid = s.span_lid AND l.kind = 'span-attr'
               JOIN sheaf_token_data d ON d.lid = s.lid AND d.pos = s.pos AND d.seq = s.seq
              WHERE s.lid = ?1 AND s.pos BETWEEN ?2 AND ?3 AND s.start >= 0 AND s.len >= 1 AND s.start + s.len <= length(d.value)
              ORDER BY s.pos, s.seq, s.start, s.len DESC",
        )?;
        let rows = st
            .query_map(params![lid, first, last], |r| {
                Ok((r.get::<_, i64>(0)?, DataSpan { seq: r.get(1)?, layer: r.get(2)?, start: r.get::<_, i64>(3)? as usize, len: r.get::<_, i64>(4)? as usize, value: r.get(5)? }))
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// The problems [`Resource::validate`] reports in `sheaf_data_span`.
    pub(crate) fn data_span_problems(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        if !self.has_data_spans()? {
            return Ok(out);
        }
        let cols: Vec<String> = self.conn.prepare("SELECT name FROM pragma_table_info('sheaf_data_span') ORDER BY cid")?.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        if cols != ["lid", "pos", "seq", "span_lid", "start", "len", "value"] {
            out.push(format!("sheaf_data_span has columns {cols:?}, not the reference ones"));
            return Ok(out);
        }
        let checks: &[(&str, &str)] = &[
            ("mark in a value of a layer that isn't token-data", "SELECT count(*) FROM sheaf_data_span s LEFT JOIN sheaf_layer l ON l.lid = s.lid WHERE l.kind IS NOT 'token-data'"),
            ("mark of a layer that isn't a span layer", "SELECT count(*) FROM sheaf_data_span s LEFT JOIN sheaf_layer l ON l.lid = s.span_lid WHERE l.kind IS NOT 'span-attr'"),
            ("mark in a value that isn't there", "SELECT count(*) FROM sheaf_data_span s WHERE NOT EXISTS (SELECT 1 FROM sheaf_token_data d WHERE d.lid = s.lid AND d.pos = s.pos AND d.seq = s.seq)"),
            (
                "mark outside its value",
                "SELECT count(*) FROM sheaf_data_span s JOIN sheaf_token_data d ON d.lid = s.lid AND d.pos = s.pos AND d.seq = s.seq
                  WHERE typeof(s.start) <> 'integer' OR typeof(s.len) <> 'integer' OR s.start < 0 OR s.len < 1 OR s.start + s.len > length(d.value)",
            ),
        ];
        for (what, sql) in checks {
            let n: i64 = self.conn.query_row(sql, [], |r| r.get(0))?;
            if n > 0 {
                out.push(format!("{n} × {what}"));
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LayerDef, LayerKind};

    fn layer(id: &'static str, kind: LayerKind) -> LayerDef<'static> {
        LayerDef { id, kind, search: false, value_scheme: None, description: "x", license: None, attribution: None }
    }

    fn start(name: &str) -> (std::path::PathBuf, Writer) {
        let dir = std::env::temp_dir().join(format!("sheaf-data-span-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.sheaf");
        let mut w = Writer::create(&p).unwrap();
        for (k, v) in [
            ("resource.id", "t.n"),
            ("resource.version", "1"),
            ("resource.title", "T"),
            ("resource.language", "en"),
            ("resource.profile", "book"),
            ("resource.versification", "book.t"),
            ("license.spdx", "CC0-1.0"),
            ("license.permitted_uses", "display"),
            ("provenance.source", "t"),
            ("provenance.converter", "t"),
        ] {
            w.set_meta(k, v).unwrap();
        }
        w.add_scheme("book.t", "book", "").unwrap();
        w.add_stream("main", "", "").unwrap();
        (p, w)
    }

    #[test]
    fn written_read_and_validated() {
        let (p, mut w) = start("marks");
        w.add_layer(&layer("footnote", LayerKind::TokenData)).unwrap();
        w.add_layer(&layer("style", LayerKind::SpanAttr)).unwrap();
        w.add_layer(&layer("lang", LayerKind::SpanAttr)).unwrap();
        let a = w.push_token("main", "word", " ").unwrap();
        w.add_unit("book.t", "1", 1, a, a).unwrap();
        w.add_token_value("footnote", a, 0, "from μετανοέω, to repent").unwrap();
        // characters, not bytes: the Greek takes 8 of them
        w.add_data_span("footnote", a, 0, "lang", 5, 8, "grc").unwrap();
        w.add_data_span("footnote", a, 0, "style", 10, 14, "i").unwrap();
        assert!(w.add_data_span("footnote", a, 0, "style", 20, 9, "i").unwrap_err().to_string().contains("past the end"));
        assert!(w.add_data_span("footnote", a, 1, "style", 0, 1, "i").unwrap_err().to_string().contains("no footnote value 1"));
        assert!(w.add_data_span("style", a, 0, "lang", 0, 1, "grc").unwrap_err().to_string().contains("isn't a token-data layer"));
        assert!(w.add_data_span("footnote", a, 0, "footnote", 0, 1, "x").unwrap_err().to_string().contains("isn't a span layer"));
        w.finish().unwrap();

        let r = Resource::open(&p).unwrap();
        assert!(r.has_data_spans().unwrap());
        let lid = r.layer("footnote").unwrap().unwrap().lid;
        let s = r.data_spans(lid, a, a).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].1.layer.as_str(), s[0].1.start, s[0].1.len, s[0].1.value.as_str()), ("lang", 5, 8, "grc"));
        let text: String = "from μετανοέω, to repent".chars().skip(5).take(8).collect();
        assert_eq!(text, "μετανοέω");
        assert!(r.validate().unwrap().is_empty(), "{:?}", r.validate().unwrap());
        drop(r);

        // a mark past its value is reported, and left out when read
        let c = rusqlite::Connection::open(&p).unwrap();
        c.execute("UPDATE sheaf_data_span SET len = 99 WHERE value = 'i'", []).unwrap();
        drop(c);
        let r = Resource::open(&p).unwrap();
        assert!(r.validate().unwrap().iter().any(|e| e.contains("mark outside its value")));
        assert_eq!(r.data_spans(lid, a, a).unwrap().len(), 1);
    }

    #[test]
    fn resources_without_marks_have_no_table() {
        let (p, mut w) = start("none");
        let a = w.push_token("main", "word", " ").unwrap();
        w.add_unit("book.t", "1", 1, a, a).unwrap();
        w.finish().unwrap();
        let r = Resource::open(&p).unwrap();
        assert!(!r.has_data_spans().unwrap());
        assert!(r.data_spans(1, 0, 10).unwrap().is_empty());
    }
}
