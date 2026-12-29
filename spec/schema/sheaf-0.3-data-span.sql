-- Sheaf marks inside token-data values, schema version 0.3 (DRAFT): an optional table
-- SPDX-License-Identifier: CC0-1.0
--
-- Present only in resources whose footnotes (or other token-data values) carry
-- styles, languages or references (SPEC.md §12.3), so resources without them
-- are unchanged. Readers that don't know it show each value as plain text.
-- Installers create it from this DDL only when a pack carries the table.

CREATE TABLE sheaf_data_span (
    lid      INTEGER NOT NULL REFERENCES sheaf_layer(lid),  -- the token-data layer of the value: footnote, heading.footnote
    pos      INTEGER NOT NULL REFERENCES sheaf_token(pos),
    seq      INTEGER NOT NULL DEFAULT 0,                    -- with lid and pos, the value marked (sheaf_token_data)
    span_lid INTEGER NOT NULL REFERENCES sheaf_layer(lid),  -- a span-attr layer: style, lang, ref
    start    INTEGER NOT NULL,                              -- characters (Unicode scalar values) before the span
    len      INTEGER NOT NULL,                              -- characters in the span
    value    TEXT NOT NULL,                                 -- as in the span layer: i, grc, bible.kjv:John.3.16
    PRIMARY KEY (lid, pos, seq, span_lid, start, len, value),
    CHECK (start >= 0 AND len >= 1)
) WITHOUT ROWID;
