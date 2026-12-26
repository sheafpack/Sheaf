-- Sheaf pictures, schema version 0.3 (DRAFT): an optional table
-- SPDX-License-Identifier: CC0-1.0
--
-- Present only in resources that hold pictures (SPEC.md §15), so resources
-- without them are unchanged. Readers that don't show pictures ignore it and
-- show each figure's caption tokens instead. Installers create it from this
-- DDL only when a pack carries the table.

CREATE TABLE sheaf_media (
    id          TEXT PRIMARY KEY,   -- the name the `figure` layer and `resource.cover` use
    type        TEXT NOT NULL CHECK (type IN ('image/png', 'image/jpeg')),
    width       INTEGER NOT NULL CHECK (width BETWEEN 1 AND 8192),
    height      INTEGER NOT NULL CHECK (height BETWEEN 1 AND 8192),
    alt         TEXT NOT NULL,      -- what the picture shows, in words
    license     TEXT,               -- SPDX, when it isn't the resource's own
    attribution TEXT,               -- credit, when it isn't the resource's own
    data        BLOB NOT NULL CHECK (typeof(data) = 'blob'),
    CHECK (width * height <= 33554432),
    CHECK (length(data) BETWEEN 8 AND 16777216)
);
