-- Sheaf resource schema, version 0.3 (DRAFT)
-- SPDX-License-Identifier: CC0-1.0
--
-- A Sheaf resource is a single SQLite database file. This DDL is normative
-- for schema version 0.3. Readers MUST check `PRAGMA application_id` and
-- `PRAGMA user_version` before reading, and MUST ignore tables whose names
-- they do not recognise (forward compatibility). All Sheaf-defined tables use
-- the `sheaf_` prefix; extensions MUST use their own prefix (`x_<vendor>_`).

PRAGMA application_id = 1397245254;  -- 0x53484546, ASCII "SHEF"
PRAGMA user_version  = 3;            -- schema 0.3 (draft); bumps on breaking changes

-- Resource metadata. Required keys are listed in SPEC.md §3.
CREATE TABLE sheaf_meta (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) WITHOUT ROWID;

-- Reference schemes used by this resource (e.g. 'bible.wlc', 'bible.kjv').
CREATE TABLE sheaf_ref_scheme (
    id    TEXT PRIMARY KEY NOT NULL,
    kind  TEXT NOT NULL,            -- 'bible' for now; later 'page', 'josephus', ...
    title TEXT
) WITHOUT ROWID;

-- Token streams. 'main' is the running text; other streams hold tokens that
-- are not part of the running text, e.g. qere readings ('qere').
CREATE TABLE sheaf_stream (
    id          TEXT PRIMARY KEY NOT NULL,
    tid_prefix  TEXT NOT NULL DEFAULT '',       -- '' for main, e.g. 'q' for qere (SPEC.md §5.2)
    description TEXT
) WITHOUT ROWID;

-- Tokens (words) in document order. `pos` is the order key and is only
-- meaningful inside this file. The stable public identifier (`tid`) is
-- normally derived from the verse and position (SPEC.md §5.2); `tid` is set
-- only when it can't be derived. Dense single-valued layers are stored as
-- extra columns of this table (`token-col` layers, named in sheaf_layer.col);
-- writers add them with ALTER TABLE.
CREATE TABLE sheaf_token (
    pos    INTEGER PRIMARY KEY,                 -- document order, 1-based
    stream TEXT REFERENCES sheaf_stream(id),    -- NULL means 'main'
    tid    TEXT,                                -- NULL: derived (SPEC.md §5.2)
    text   TEXT NOT NULL,                       -- surface form (normalization: meta text.normalization)
    after  TEXT NOT NULL DEFAULT ''             -- punctuation/whitespace that follows
);
CREATE UNIQUE INDEX sheaf_token_tid_unique ON sheaf_token(tid) WHERE tid IS NOT NULL;

-- Verses: explicit reference -> token range. A verse that is not listed here
-- does not exist in this resource; readers MUST NOT fall back to a
-- neighbouring verse.
CREATE TABLE sheaf_verse (
    scheme    TEXT NOT NULL REFERENCES sheaf_ref_scheme(id),
    ref       TEXT NOT NULL,                    -- canonical OSIS form, e.g. 'Gen.1.1'
    book      TEXT NOT NULL,                    -- OSIS book ID
    chapter   INTEGER NOT NULL,
    verse     INTEGER NOT NULL,
    first_pos INTEGER REFERENCES sheaf_token(pos),  -- both NULL: verse present but
    last_pos  INTEGER REFERENCES sheaf_token(pos),  -- without text in this resource
    PRIMARY KEY (scheme, ref),
    CHECK ((first_pos IS NULL) = (last_pos IS NULL)),
    CHECK (first_pos <= last_pos)
) WITHOUT ROWID;
CREATE INDEX sheaf_verse_pos ON sheaf_verse(first_pos);

-- Explicit versification mapping between schemes. If `default_identity` is
-- declared in sheaf_meta ('refmap.<from>.<to>.default' = 'identity'), refs
-- not listed here map to the same ref, unless that ref is itself the source
-- or target of a listed mapping (SPEC.md §4.3).
CREATE TABLE sheaf_ref_map (
    from_scheme TEXT NOT NULL,
    from_ref    TEXT NOT NULL,
    to_scheme   TEXT NOT NULL,
    to_ref      TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('full', 'partial')),
    PRIMARY KEY (from_scheme, from_ref, to_scheme, to_ref)
) WITHOUT ROWID;
CREATE INDEX sheaf_ref_map_rev ON sheaf_ref_map(to_scheme, to_ref);

-- Annotation layers. Layers are referenced internally by the small integer
-- `lid`; `id` is the public name. Kinds:
--   token-col   dense per-token values, one per token, stored in column
--               sheaf_token.<col>; further values of a token (seq >= 1) go
--               to sheaf_token_attr
--   token-attr  sparse per-token values, searchable (notes, flags)
--   token-data  sparse per-token values, not searched (footnotes, headings)
--   span-attr   values over inclusive token ranges (language runs, editions)
-- `search` = 1 tells apps that users search by this layer's values; apps
-- build an index for it when needed (SPEC.md §8). Indexes are never
-- required content.
CREATE TABLE sheaf_layer (
    lid          INTEGER PRIMARY KEY,
    id           TEXT NOT NULL UNIQUE,          -- e.g. 'strongs', 'morph.oshb'
    kind         TEXT NOT NULL CHECK (kind IN ('token-col', 'token-attr', 'token-data', 'span-attr')),
    col          TEXT UNIQUE,                   -- column in sheaf_token, for token-col layers
    search       INTEGER NOT NULL DEFAULT 0,    -- 1: apps should be able to search by value
    value_scheme TEXT,                          -- vocabulary of values, e.g. 'strongs'
    description  TEXT,
    license      TEXT,                          -- SPDX ID if it differs from the resource
    attribution  TEXT
);

-- Sparse per-token values (and seq >= 1 values of token-col layers).
-- Multi-valued attributes use `seq` for order.
CREATE TABLE sheaf_token_attr (
    lid   INTEGER NOT NULL REFERENCES sheaf_layer(lid),
    pos   INTEGER NOT NULL REFERENCES sheaf_token(pos),
    seq   INTEGER NOT NULL DEFAULT 0,
    value TEXT NOT NULL,
    PRIMARY KEY (lid, pos, seq)
) WITHOUT ROWID;
CREATE INDEX sheaf_token_attr_value ON sheaf_token_attr(lid, value);

-- Sparse non-searchable per-token values (same shape, no value index).
CREATE TABLE sheaf_token_data (
    lid   INTEGER NOT NULL REFERENCES sheaf_layer(lid),
    pos   INTEGER NOT NULL REFERENCES sheaf_token(pos),
    seq   INTEGER NOT NULL DEFAULT 0,
    value TEXT NOT NULL,
    PRIMARY KEY (lid, pos, seq)
) WITHOUT ROWID;

-- Span values over inclusive token ranges.
CREATE TABLE sheaf_span_attr (
    id        INTEGER PRIMARY KEY,
    lid       INTEGER NOT NULL REFERENCES sheaf_layer(lid),
    first_pos INTEGER NOT NULL REFERENCES sheaf_token(pos),
    last_pos  INTEGER NOT NULL REFERENCES sheaf_token(pos),
    value     TEXT NOT NULL,
    CHECK (first_pos <= last_pos)
);
CREATE INDEX sheaf_span_attr_layer ON sheaf_span_attr(lid, first_pos);
CREATE INDEX sheaf_span_attr_value ON sheaf_span_attr(lid, value);

-- Views sheaf_token_value (every per-token value with its layer name) and
-- sheaf_token_tid (pos -> derived tid) are generated by writers, because
-- they depend on the token-col layers present (SPEC.md §6).

-- Alternative readings (a minimal precursor of the full apparatus profile).
-- A base span in the main stream is paired with an alternative span in another
-- stream. Either side may be empty (NULL): e.g. qere without ketiv.
CREATE TABLE sheaf_reading (
    id         INTEGER PRIMARY KEY,
    kind       TEXT NOT NULL,                   -- e.g. 'qere'
    base_first INTEGER REFERENCES sheaf_token(pos),
    base_last  INTEGER REFERENCES sheaf_token(pos),
    alt_first  INTEGER REFERENCES sheaf_token(pos),
    alt_last   INTEGER REFERENCES sheaf_token(pos),
    CHECK ((base_first IS NULL) = (base_last IS NULL)),
    CHECK ((alt_first IS NULL) = (alt_last IS NULL)),
    CHECK (base_first IS NOT NULL OR alt_first IS NOT NULL)
);
