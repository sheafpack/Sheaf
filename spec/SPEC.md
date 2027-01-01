# Sheaf Resource Format, version 0.3 (DRAFT)

*Status: working draft. Breaking changes are expected before 1.0.*

**Changes in 0.3** (size; the full WLC went from 72 MB to 22.5 MB installed and 3.1 MB to download):
- New `token-col` layer kind: dense per-token layers are columns of `sheaf_token`.
- Token ids are derived from verse and position instead of stored (§5.2).
- The stored search form (`norm`) is gone; it is computed from the text (§5.3).
- `stream` is NULL for the main stream.
- Alignment values may be relative to the token's own verse (`!3`, §6.1).
- Indexes for searching are optional and built by apps on demand (§8).
- New transport format, Sheaf packs, signed with ed25519, with a normative safe-install procedure (§9).

**Changes in 0.2:** layers have integer `lid`s; new `token-data` kind (unindexed) and the `sheaf_token_value` view; `lang` became a span layer. For the full WLC this cut the file from 116 MB to 72 MB.
*License: this specification is CC BY 4.0. The schema files in `spec/schema/` are CC0 1.0. A royalty-free patent commitment (e.g. OWFa 1.0) will accompany the first non-draft release.*

Sheaf is an open file format for Bible-study resources: Bibles, original-language texts, and eventually commentaries, lexicons, books and datasets. Any application, open or proprietary, may read and write it.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. Design principles

1. **One resource, one file.** A resource is a single SQLite 3 database. Any SQLite library can read it, with no Sheaf-specific code.
2. **Text is a sequence of tokens with stable IDs. Everything else is a layer.** Strong's numbers, morphology, structure, readings and (later) syntax, senses and alignments are separate, optional layers that point at tokens.
3. **References are explicit.** A verse exists only if it is listed. Versification mapping is data, not guesswork. Readers MUST NOT substitute a neighbouring verse when a reference is missing.
4. **Forward compatible.** Readers MUST ignore tables, layers, streams and metadata keys they don't recognise.

## 2. Container

- The file MUST be a SQLite 3 database.
- `PRAGMA application_id` MUST be `0x53484546` (ASCII `SHEF`).
- `PRAGMA user_version` holds the schema version. It is `3` for this draft (0.3). Readers MUST refuse versions they don't support.
- The recommended file extension is `.sheaf`.
- Tables defined by this spec use the `sheaf_` prefix. Extensions MUST use `x_<vendor>_`.
- The normative DDL is in `schema/sheaf-0.3.sql`.

## 3. Metadata (`sheaf_meta`)

**Required keys:**

| Key | Meaning |
|---|---|
| `sheaf.schema` | Schema version string, e.g. `0.3-draft` |
| `resource.id` | Globally unique, stable ID in reverse-DNS style, under a domain of whoever builds and publishes the file, e.g. `org.example.wlc`. A file converted from someone else's source names that source in `provenance.*`, not in its id, so two publishers' conversions of one source never share an id. |
| `resource.version` | Version of this resource's content |
| `resource.title` | Human-readable title |
| `resource.profile` | `bible`, `lexicon` (§11), `commentary` (§12), `dictionary` (§13) or `book` (§14); others to follow: `dataset`, … |
| `resource.language` | BCP 47 / ISO 639-3 language of the main text |
| `resource.versification` | ID of the reference scheme the verses (or, in other profiles, the units) are numbered in |
| `license.spdx` | SPDX license expression for the resource |
| `license.permitted_uses` | Comma-separated list from: `display`, `redistribute`, `modify`, `commercial`, `ai-ingest` |
| `provenance.source` | Where the content came from (URL or description) |
| `provenance.converter` | Tool and version that produced the file |

**Optional keys** include:
- `license.attribution` and `license.notes`
- `provenance.revision`
- `text.direction` (`ltr` or `rtl`)
- `text.normalization` (`NFC`, `NFD` or `source`)
- `refmap.<from>.<to>.default` (see §4.3)
- `resource.cover`: the id of a picture (§15) that shows the resource, such as a book's cover
- `resource.credits`: the works and people the source names (editors, contributors, its own sources), as text, one per line
- `provenance.history`: the source's dated revisions, as text, one per line, newest first
- `layer.<layer id>.value.<value>`: what a coded value of that layer means, e.g. `layer.oshb.note.value.c` = "We read one or more accents in L differently than BHS". Readers MAY show it beside the value.

Packaging metadata (a Scripture Burrito manifest, signatures, checksums) lives outside the database, in the package. That will be specified separately.

## 4. References

### 4.1 Schemes
Each reference scheme the file uses MUST be declared in `sheaf_ref_scheme`. Bible schemes are named `bible.<id>`, for example `bible.kjv` or `bible.wlc` (the Hebrew/Masoretic numbering used by the Westminster Leningrad Codex).

### 4.2 Verses
- `sheaf_verse` lists every verse in the resource. Each row gives the inclusive token range (`first_pos`..`last_pos`) of the verse.
- `ref` is the canonical OSIS form: `Book.Chapter.Verse`, using OSIS book IDs.
- Within a scheme, verses MUST NOT overlap.
- Every token, in any stream, MUST belong to exactly one verse of the resource's own versification. A verse's range MAY begin or end on a non-`main` token. A verse MAY contain no `main` tokens at all, for example a verse the main edition omits but other editions include. A verse MAY also have no tokens at all (`first_pos` and `last_pos` both NULL), for example a verse number a translation keeps but leaves empty, such as Matthew 17:21 in many modern translations. Readers MUST then show it as present but empty in the main text, not as missing.
- **Introductions and other matter.** A Bible's text outside its chapters is in units of its own scheme with chapter 0 and verse 0:
  - A book's introduction (its titles, introduction and outline) is `<Book>.0.0`, before the first verse of its chapter 1.
  - Matter outside the books (a preface, a glossary, a concordance) is `<PART>.0.0`, whose `book` is PART: an ID of upper-case ASCII letters and digits, starting with a letter, that is not an OSIS book. These are USFM's: `FRT` (front matter), `INT` (introductions), `BAK` (back matter), `GLO` (glossary), `CNC` (concordance), `TDX` and `NDX` (indexes), `OTH` (other). Front matter comes before the first book, back matter after the last.
  - Their order is that of `first_pos`. They are not verses: they are never mapped (§4.3), verse lookup and reading by chapter skip them, and readers name them for what they are (Genesis's introduction, the glossary), never as chapter 0. Readers that don't know them may ignore them.

### 4.3 Versification mapping
`sheaf_ref_map` rows state that a verse in one scheme corresponds to a verse in another. `kind` is `full` only when the two verses correspond **exactly**: the whole of each is the whole of the other. Otherwise it MUST be `partial`. For example, NRSV 3 John 15 lies wholly inside KJV 3 John 14, but KJV 14 also contains NRSV 14, so the row is `partial`. A row ref MAY carry a part suffix (`!a`, `!b`) to say which part of a verse is meant. In that case `kind` MUST be `partial`.

When a correspondence is partial, the identity default (rule 2) still applies, so the same-numbered verse is also returned.

To map reference *R* from scheme *S* to scheme *T*, a reader MUST apply these rules:
1. **Explicit rows.** Rows for the pair (S, T), in either direction, whose S-side ref is *R* or *R* with a part suffix, give results. A match through a part suffix is `partial`.
2. **Identity default.** If `refmap.<S>.<T>.default` or `refmap.<T>.<S>.default` is `identity`, then *R* in *T* is also a result. The exception is when a `full` row for the pair has *R* in either column; in that case the identity default does not apply.
3. **No mapping.** If neither rule produces a result, the mapping fails. Readers MUST report the failure and MUST NOT guess.

## 5. Tokens

### 5.1 Streams
Every token belongs to a stream declared in `sheaf_stream`. Stream `main` is the running text, and its tokens are stored with `stream` NULL (a `main` value is invalid). Other streams hold text that is not part of the running text but is anchored to it. For example, stream `qere` holds Hebrew qere readings. Each stream has a distinct `tid_prefix`: `''` for `main`, e.g. `q` for qere.

### 5.2 Identity and order
- `pos` is the token's order in the document. It is only meaningful inside this file.
- The token id (`tid`) is the stable public ID. Notes, alignments and other resources anchor to it. It MUST NOT change between versions of a resource unless the text itself changes.
- **Derived tids.** When `sheaf_token.tid` is NULL, the tid is derived as `<verse ref>!<stream tid_prefix><n>`. Here `<verse ref>` is the containing verse in the resource's own versification, and `<n>` is the token's 1-based position among tokens *of its stream* in that verse, in `pos` order. Examples: `Gen.1.1!3` (third main word), `Gen.24.33!q1` (first qere word), `John.3.16!a1` (first word found only in other editions).
- **Explicit tids** (`sheaf_token.tid` not NULL) are for tokens whose ids can't be derived, e.g. in resources without verses. They MUST be unique.
- Writers SHOULD create the view `sheaf_token_tid` (pos, tid), which gives every token's tid in plain SQL.

### 5.3 Text
- `text` is the surface form.
- `after` is the punctuation and whitespace that follows the token. Concatenating `text` and `after` over the main stream of a verse, then trimming, gives the display text of the verse.
- The **search form** of a token is computed from `text`; it is not stored. It is defined by script:
  - Hebrew: the consonants only (U+05D0–U+05EA).
  - Greek: NFD, combining marks U+0300–U+036F removed, lowercased, final ς as σ.
  - Otherwise: NFD, combining marks removed, lowercased, letters and digits only.

## 6. Layers

- Every annotation belongs to a layer declared in `sheaf_layer`. Each layer has:
  - a public `id`;
  - an internal integer `lid`, which value tables use to refer to the layer;
  - a `kind`;
  - a `search` flag: 1 means users search by this layer's values, so apps should build an index for it (§8);
  - optionally a `value_scheme` (the vocabulary of values), and a `license` and `attribution` when these differ from the resource.
- The four kinds are:

| Kind | Storage | Use |
|---|---|---|
| `token-col` | Column `sheaf_token.<col>` (named in `sheaf_layer.col`, conventionally `l_` + the id with `.` as `_`). Further values of a token (`seq` ≥ 1) go to `sheaf_token_attr` | Dense layers with a value on most tokens: Strong's, lemma, morphology, glosses, alignments |
| `token-attr` | `sheaf_token_attr` | Sparse per-token values that may be searched: notes, flags, paragraph marks |
| `token-data` | `sheaf_token_data` | Sparse per-token values that are displayed, not searched: footnotes, headings |
| `span-attr` | `sheaf_span_attr` | Values over an inclusive token range: language runs, edition membership, structure |

- A `token-col` column name MUST match `l_[a-z0-9_]+` and be at most 64 bytes. Readers use it in SQL, so a reader MUST refuse a file whose `sheaf_layer.col` is anything else, wherever the file came from.
- Writers choose the kind by density; readers MUST support all four. Storing a dense layer as a column avoids a row per value, which is most of the size difference between schemas 0.2 and 0.3.
- A token may have several values in one layer, ordered by `seq`. For example, a Greek crasis form has two Strong's numbers.
- Writers SHOULD create the view `sheaf_token_value` (layer, pos, seq, value), which combines all per-token values with layer names for simple SQL readers. It is a convenience only, not storage.

**Registered layer IDs (initial):**

| Layer | Values |
|---|---|
| `strongs` | Strong's number: `H` or `G` prefix, no zero padding, e.g. `H430` |
| `lang` (span-attr) | ISO 639-3 code of the language of a run of tokens, e.g. `hbo`, `arc`, `grc` |
| `source.id` | The token's ID in the source edition |
| `morpheme.text` | Surface text with `/` between morphemes |
| `<name>.<source>` | Source-specific layers, e.g. `morph.oshb`, `lemma.oshb`. Values are as published by that source. |

**Structure and notes** (any resource):

| Layer | Values |
|---|---|
| `paragraph.before` (token-attr) | A paragraph starts before this token. The value is a paragraph class, e.g. `reg`, `indent1`, `red` |
| `heading.before` (token-data) | Section heading text before this token |
| `crossref.before` (token-data) | Parallel-passage references printed with that heading |
| `heading.footnote` (token-data) | A footnote on the token's last `heading.before` (a psalm title's note), shown with that heading |
| `footnote` (token-data) | Footnote attached after this token; its text may carry marks (§12.3) |
| `style` (token-attr) | In a Bible (`value_scheme` `usfm-char`): a character style, as a USFM marker: `nd` (the divine name, in small capitals), `bd` (bold), `it` (italic), `sc` (small capitals), `qs` (Selah), `k` (a keyword), `bk` (a book's name), `tl` (transliterated words), `sup` (superscript) and so on. Styles USFM has no marker for are named as in §12: `u` (underline), `sub` (subscript), `strike` (line-through), `overline`. A token may have several. In text profiles, see §12 |
| `book.name.header`, `book.name.long`, `book.name.short`, `book.name.abbr` (token-attr) | The names a book gives itself (USFM `\h`, `\toc1`, `\toc2`, `\toc3`): for running heads, contents (long and short) and its abbreviation. On the first token of its introduction (§4.2), or, when the book has no introduction, on the first token of its first verse |
| `chapter.intro` (token-data) | A chapter's own summary or introduction, printed after its number and before its first verse (USFM `\cd`, a SWORD module's chapter entry): on the first token of that verse |

In a book's introduction, `paragraph.before` values are USFM's paragraph markers: `mt1`–`mt4` (titles), `imt1` (an introduction's title), `is1` (a section heading), `ip`, `ipi`, `im` (paragraphs), `ili1` (list items), `io1`–`io4` (outline entries), `ib` (a blank line), `periph` (a part of front or back matter, its title following) and so on.

### 6.1 Alignment layers

An alignment layer links tokens of this resource to tokens of **another** resource. It is a `token-col` (or `token-attr`) layer with `search` = 1:
- Its ID is `align.<name>`, e.g. `align.wlc`.
- Its `value_scheme` is `tid@<target resource.id>`.
- Its values are target token IDs (`tid`). A token aligned to several target tokens has several values, ordered by `seq`.
- A value starting with `!` is **relative**: it means `<the aligned token's own verse ref>` followed by the value. For example, `!3` on a token in `Gen.1.1` means `Gen.1.1!3`. Writers SHOULD use relative values when the target verse has the same reference. This shrinks the BSB's alignments several-fold.
- The resource SHOULD record `layer.<id>.target` and `layer.<id>.target_version` in `sheaf_meta`.

Because target `tid`s are stable (§5.2), alignments survive new versions of the target resource. With the layer indexed (§8), the reverse lookup is a single indexed query: every English word that translates `Gen.1.1!3`. A reader that doesn't have the target resource simply ignores the layer.

Lemma IDs other than Strong's, cross-walks between morphology code systems, syntax trees and word senses are planned for later drafts.

## 7. Readings

`sheaf_reading` pairs a base span in the main stream with an alternative span in another stream. Either side may be empty; for example, a qere with no ketiv has no base. Kinds so far: `qere` (what is read for a written ketiv, stream `qere`) and `accent` (the same words with other accents, such as the Decalogue's two accentuations; stream `accent`, prefix `c`). Readers that don't know a kind ignore it; its stream's tokens are never part of the running text. This is a minimal precursor of the full textual-apparatus profile planned in PLAN.md §4.4.

## 8. Optional indexes

Indexes for searching are **not content**. A conforming file needs only the indexes in the normative DDL. Apps build the others on the device when a feature needs them, and may drop them to save space:
- **Layer indexes:** `CREATE INDEX sheaf_idx_<col> ON sheaf_token(<col>) WHERE <col> IS NOT NULL` for `token-col` layers with `search` = 1.
- **Full-text index:** the FTS5 table `sheaf_fts(body)`, contentless (`content=''`, `detail=none`). It has one row per verse with text, whose `rowid` is the verse's `first_pos` and whose body is the search forms of its main-stream tokens separated by spaces. It is about 1–2 MB for a whole Bible.

Names starting with `sheaf_idx_` and the table `sheaf_fts` are reserved for these. Readers MUST work, more slowly, when they are absent.

## 9. Transport: Sheaf packs

A **Sheaf pack** (`.sheafpack`) is the signed download form of a resource. It holds the same content, serialised column by column and compressed with Zstandard. That is several times smaller than compressing the SQLite file, because similar values sit together. A pack can travel any way, including web, mirror, USB, SD card or phone-to-phone. Its safety comes from the signatures, not from the route it took.

### 9.1 Layout (pack format 2)

```text
"SHEAFPK" 0x02                  8-byte magic
u32 LE   manifest length        1 .. 65536
JSON     manifest               see below
u64 LE   payload length         must equal manifest.payload_len
payload  one zstd frame of:     u32 LE header length | JSON header | body
u32 LE   signature count        0 .. 16
repeat:  8-byte key id | 64-byte ed25519 signature
(end of file: no trailing bytes)
```

**Manifest** (signed):
- `pack_format` (2);
- `resource_id`, `resource_version`, `resource_title`, `license_spdx`;
- `schema_version`;
- `sequence`: increases per resource; installers refuse to replace with a lower or equal one;
- `content_sha256`: SHA-256 of the body, the reproducible content address;
- `payload_sha256` and `payload_len`: the compressed payload as stored;
- `unpacked_len`: the exact decompressed size.

**Header** (inside the payload):
- `application_id`, `user_version`, `page_size`;
- `tables[{name, columns, rows}]`;
- `body_sha256`, which must equal `content_sha256`.

**Body:** for each table in header order, and for each column, one value per row in primary-key order:

```text
0x00                    NULL
0x01 zigzag varint      INTEGER, as a delta from the previous INTEGER in the same column
0x02 varint len + UTF-8 TEXT
0x03 8 bytes LE         REAL
0x04 varint len + bytes BLOB
```

Optional indexes (§8) and `sqlite_*` tables are never packed.

### 9.2 Signatures and trust

- Each signature is ed25519 over `"sheafpack-signature-v1\0" || manifest bytes`. The manifest carries `payload_sha256`, so a signature covers every byte of content.
- A pack may carry several signatures: a publisher, plus endorsers such as a Bible society. Adding one doesn't change the manifest.
- Key id = the first 8 bytes of SHA-256(public key).
- A **trust store** is a text file with these line types:
  - `sheaf-key ed25519 <base64 public key> <name>`: a key trusted directly, for the `publisher` and `repository` roles;
  - `sheaf-root ed25519 <base64 public key> <name>`: a **root**. A root is kept offline. It certifies other keys and signs trust updates, but its own signature on content or catalogues does not count;
  - `revoked ed25519 <base64 public key> <reason>`: never trusted, even if also listed or certified. A revoked root's certificates and updates no longer count;
  - `#` comments.
- A **certificate** is the line `sheaf-cert ed25519 <base64 subject key> <roles> <issuer key id hex> <base64 signature> <subject name>`.
  - `<roles>` is a comma list of `publisher` (may sign packs) and `repository` (may sign catalogues), or `release` alone (may sign an application's own releases).
  - `release` keys can put code on people's devices, so they are stricter. Only a certificate grants the role, never a `sheaf-key` line, and a certificate naming `release` with any other role does not grant it. An application SHOULD accept such a certificate only from a root it was shipped with, not from one the user added. What a release file holds, and how it is signed, is up to the application and outside this format. Readers of packs and catalogues ignore these certificates.
  - The issuing root signs `"sheaf-cert-v1\0" || "ed25519 <subject> <roles> <issuer> <name>"`.
  - Certificates travel with what they authorise: in the pack manifest's optional `certificates` array, or in the index's. When the array is empty it is omitted, so manifests without certificates are unchanged.
  - An index's `certificates` hold those for its own signing keys and, copied from the packs' manifests (once each), those for the packs' signers. A client can then show whether a listed pack comes from a certified publisher before downloading it. That is for display: at install, only the pack's own signatures and certificates count.
- A signature is trusted if its key is listed with `sheaf-key`, or if the same file carries a certificate for that key with the needed role, issued by a listed, unrevoked root. A certificate whose root signature fails MUST be treated as an error, not merely ignored.
- Certificates and trust carry **no dates**. Devices offline for years, or with wrong clocks, must still verify. Trust is withdrawn only by revocation.
- A **trust update** (`trust.sheaftrust`) carries revocations, new roots and new keys to devices, including ones that are never online:
  - Layout: `"SHEAFTU" 0x01`, then the u32 LE length and the JSON `{update_format: 1, sequence, note, lines}`, then the u32 LE signature count and the `[key id | sig]` entries, like an index. Signatures are over `"sheaftrust-signature-v1\0" || JSON`.
  - Clients MUST accept an update only if a listed, unrevoked root signed it, and only if its `sequence` is higher than any they have applied from that root.
  - Applying an update appends its lines. Updates never delete lines, so a revocation can't be undone by a later or replayed update.
  - Updates may be published in a repository folder (`<repo>/trust.sheaftrust`), or travel on their own.
- **Fingerprint:** to let people compare keys over another channel, show the first 16 bytes of SHA-256(public key) as 32 hex digits in groups of four. The key id alone is too short for that.
- Apps ship a default trust store, ideally a single root line; users may add or remove lines. Secret keys belong offline.

### 9.3 Installing safely (normative)

An installer MUST do the following, in order:
1. Read the envelope with the size limits above. Parse only the manifest.
2. Verify signatures. A signature by a trusted key that does not verify is a hard error (the pack was altered). Unless the user explicitly allows unsigned content, there MUST be at least one valid signature by a trusted, non-revoked key.
3. Check `payload_sha256` before decompressing.
4. Decompress with a hard limit of `unpacked_len` (itself capped by the installer). Output beyond the declared length is an error.
5. Check that `body_sha256` equals the manifest's `content_sha256` and the body's actual hash.
6. **Rebuild the database from the reference schema of the declared `user_version`. An installer MUST NOT execute SQL taken from a pack.** Tables not in that schema, or unknown columns, MUST be rejected. The schema's optional tables (`sheaf_media`, §15; `sheaf_data_span`, §12.3) are created from their reference DDL only when the pack holds them, so a pack without them rebuilds exactly as before. The only exception to the columns rule is `token-col` columns that are declared in the pack's own `sheaf_layer` rows and match `l_[a-z0-9_]+`, which the installer adds itself.
7. Re-serialise the rebuilt database and compare with `content_sha256`, then validate it (§10).
8. Refuse to replace an installed copy of the same resource with a lower or equal `sequence`.

Sheaf content is data only. It contains no scripts or executable code. Readers SHOULD open every Sheaf file with SQLite's defensive settings (`SQLITE_DBCONFIG_DEFENSIVE` on, `SQLITE_DBCONFIG_TRUSTED_SCHEMA` off, `cell_size_check` on).

#### 9.3.1 Unsigned files the user chose

A reader MAY let a user add a file of their own that nobody signed, for example a text they converted: a bare `.sheaf` file, or a pack that carries **no signature at all** (the smaller form of the same thing). Such a file proves nothing about who made it. The reader MUST:
1. Open only files the user chose, ask first, and say that nobody signed the file.
2. For a `.sheaf` file, whose SQL schema is as untrusted as its content: read only the tables of the reference schema, and refuse the file if one of them is missing or is not an ordinary table, or has generated columns. The same applies to `sheaf_media` (§15) and `sheaf_data_span` (§12.3) when the file has anything by those names. Views, triggers, indexes and other tables are ignored and not copied.
3. For a pack: refuse it if it carries any signature, and otherwise do steps 1 and 3 to 5 of §9.3.
4. Rebuild the content from the reference schema and validate it, as in steps 6 and 7 above, with a limit on how much content is read.
5. Never show the result as verified, and never let it replace a verified resource.

A pack with signatures is always handled as in §9.3. One whose signers aren't trusted, or are revoked, is refused, never added as the user's own: otherwise anyone could pass off a pack signed by a key the user removed or never trusted. Packs found by browsing (repositories, mirrors, removable media) are never added this way, only files the user chose.

### 9.4 Reproducibility

Serialisation is deterministic, and the reference importers are deterministic. So anyone can rebuild a resource from its public source and compare `content_sha256`. The WLC built twice, independently, from OSHB commit `db6c5c9` gives byte-identical packs (`content_sha256` `00f65269…`). This lets readers check that nobody, including the publisher, altered the text.

### 9.5 Repositories

A **repository** is a folder that can be served as a static website, copied to a mirror, or carried on a USB stick or SD card:

```text
<repo>/index.sheafindex            signed catalogue
<repo>/packs/<sha256>.sheafpack    packs named by the SHA-256 of the whole file
```

`index.sheafindex` = `"SHEAFIX" 0x01 | u32 LE length | JSON index | u32 LE signature count (<= 16) | [8-byte key id | 64-byte ed25519 signature]*`. Signatures cover `"sheafindex-signature-v1\0" || JSON`.

The JSON index has:
- `index_format` (1), `repo_name`;
- `sequence`, which increases with every published index;
- `packs[]`, each with `file`, `pack_sha256`, `pack_bytes`, `resource_id`, `resource_version`, `resource_title`, `license_spdx`, `sequence`, `content_sha256` and `pack_signers` (key ids, for display). Entries MAY also have `resource_profile` and `resource_language`, copied from the pack's `resource.profile` and `resource.language` when the catalogue is built, so clients can group and filter what is offered before downloading. They are for display only: what is installed is checked from the pack itself. Clients MUST accept entries without them (older catalogues).

Clients MUST:
1. Verify the index signature against keys trusted *as repository keys*.
2. Refuse an index whose `sequence` is lower than the last one seen from that repository (a rollback, e.g. a mirror hiding a correction).
3. Refuse entries whose `file` is not exactly `packs/<pack_sha256>.sheafpack`.
4. Check each downloaded pack's size and SHA-256 against its entry.
5. Then install the pack with the full procedure of §9.3, including its own publisher signatures.

**Repository keys and publisher keys SHOULD be different.** Then a stolen repository key can reorder or withhold packs but cannot get altered text installed, because every pack still needs a trusted publisher signature.

Clients SHOULD download the whole index and choose locally, so servers never learn which resources a user looked at.

Over a network, a repository is any base URL serving the same layout (`<base>/index.sheafindex`, `<base>/packs/<sha256>.sheafpack`) as static files. Clients:
- MUST apply exactly the checks above to whatever they download. The transport adds no trust.
- SHOULD check each pack's size and SHA-256 against its index entry while it downloads, and stop at the first excess.
- SHOULD download a pack only when the user installs it.
- SHOULD use HTTPS. Plain HTTP is reasonable only for `.onion` addresses, which Tor encrypts and authenticates.
- MAY use a SOCKS5 proxy such as a local Tor. They SHOULD then send host names to the proxy unresolved, so lookups don't leak and `.onion` addresses work.

A three-Bible library (WLC, Greek NT, BSB) is 6.8 MB as a repository folder.

### 9.6 Sizes

Measured with the reference tools (2026-11-30):

| Resource | Pack | Installed, no optional indexes |
|---|---|---|
| WLC with OSHB morphology | 3.1 MB | 22.5 MB |
| Greek NT (TAGNT, 8 editions, every column; 2026-12-26) | 2.6 MB | 20.3 MB |
| BSB with Hebrew/Greek alignments, every column (2026-12-26) | 4.3 MB | 39.0 MB |

Possible future extensions, not planned unless needed: **layer packs** (text first, about 1 MB, study layers later) and **patch packs** (updates as binary deltas; a 20-word correction to the WLC is about 2.4 KB).

## 10. Conformance

- A **conforming reader** checks `application_id` and `user_version`, requires the keys in §3, applies §4.3 exactly, derives tids as in §5.2, and ignores anything it doesn't recognise.
- A **conforming file** passes `sheaf validate`. That command checks:
  - SQLite integrity and foreign keys;
  - declared schemes, streams and layers;
  - verse ranges, overlap and coverage;
  - layer storage matching its kind;
  - pictures (§15): the reference columns, each picture's type and size matching its own header and within the limits, and every `figure` and `resource.cover` naming a picture that is there.

## 11. The `lexicon` profile

A lexicon uses the same tables as a Bible. Readers need no new code paths, and packs, signatures and repositories work unchanged.

- **Entries are units.** `resource.versification` names a scheme of `kind` = `lexicon` (e.g. `lexicon.strongs`). Each entry is one `sheaf_verse` row in that scheme. Its `ref` is the entry key: the most specific stable identifier the source has, without zero padding (`G26`, `H1254A`, `G2264G`). For units that are not Bible verses, `book` is the empty string, `chapter` is 0 and `verse` is the unit's 1-based order in the source. §4.2's rules (no overlap, every token in a unit) apply unchanged.
- **The definition is tokens.** Its words are main-stream tokens with `after` spacing, like any text, so search, AI chunking and alignment work the same way. Presentation uses layers:
  - `style` (`span-attr`): `b` or `i`;
  - `ref` (`span-attr`): the reference the covered text cites, as `<scheme>:<OSIS>` (`bible.na28:John.13.35`, `bible.lxx:Ps.88.12`, `bible.na28:Matt.2.1-Matt.2.23`). The scheme is always stated, because lexicons often cite the Septuagint's numbering. Readers resolve it through the mappings they have, and show the text without a link when they can't;
  - `break.before` (`token-attr`): `line` (a line break) or `indent` (a new indented line) before the token;
  - `lang` (`span-attr`): language runs where they matter.
- **Entry fields are `span-attr` layers covering the whole entry.** Readers must accept an entry with any subset of them:

| Layer | Value |
|---|---|
| `lemma` | Headword in the original script |
| `lemma.alt` | Another spelling of the headword; one value each — `search` = 1, so the entry is found by any of them |
| `translit` | Transliteration |
| `gloss` | Short gloss |
| `morph` | Part of speech, in the scheme named by the layer's `value_scheme` |
| `strongs` | Plain Strong's number (`H1254`, `G26`) — `search` = 1, so Bibles' `strongs` layers can find entries |
| `strongs.extended` | Extended Strong's (`H1254a`), where the source has it |
| `strongs.unified` | A number grouping variant forms of one word, where the source has it |
| `inflection` | A principal part, ending or remark on inflection, as the source gives it (`aor. ἤγαγον`, `-ου`, `indeclinable`); one value each, in the source's order |
| `author`, `contributor` | Who wrote, or contributed to, the entry, where the source names them; one value each |

An entry field may instead cover only part of the entry, such as one of several base forms with their meanings; it then describes that part.

- **Meanings.** A lexicon whose entries have several numbered meanings may mark each one with `span-attr` layers covering that meaning's tokens, inside the entry. Readers that don't know them ignore them:

| Layer | Value |
|---|---|
| `domain` | A semantic domain code for the meaning, as the source numbers its domains; one value per domain |
| `ln` | The meaning's Louw–Nida entry number (`25.43`), where the source has it |
| `meaning.id` | The source's own stable id for the meaning, so other resources can cite it |
| `domain.source` | A domain of the meaning and the domain it is derived from (a meaning in *Fruits* extended from *Vegetation*), as the two codes separated by a space |

Layers a source has of its own are named with its prefix (`ubs.link`) and, like every unknown layer, ignored by readers that don't know them.

- **Finding the entry for a word in a Bible:**
  1. look up the word's most specific number as an entry key;
  2. otherwise find entries whose `strongs.extended` equals it;
  3. otherwise find entries whose `strongs` equals the plain number.

  Several entries may match (one word, several senses or several people). Readers show them all, not a guess.
- When parts of a lexicon come from sources under different licences, each layer's `license` and `attribution` say so, and `license.notes` explains anything left out.

## 12. The `commentary` profile

A commentary uses the same tables as a lexicon (§11): entries are units in a scheme of `kind` = `commentary` (`commentary.<name>`), with their order in the source.

- **Entry keys** are the passage in OSIS form (`Gen.1.3-Gen.1.5`); repeats get `~2`, `~3`. Front matter uses a word (`Preface`). Keys identify entries and are not used for lookup.
- **Passages.** The `span-attr` layer `passage` (`search` = 1) covers the whole entry. Its value is `<scheme>:<OSIS>`, where the OSIS part is a verse, a range of verses, a chapter or a book (`bible.kjv:Gen.1.3-Gen.1.5`, `bible.kjv:Gen.1`, `bible.kjv:Gen`). An entry may have several passages, or none.
- **Lookup.** An entry is about a verse only if one of its passages contains that verse, after mapping the verse to the passage's scheme (§4.3). Readers MUST NOT fall back to the nearest earlier entry. They SHOULD show entries on verses before those on the chapter and the book.
- **Text is stored in runs.** `text.tokens` = `run` in `sheaf_meta` says that a token holds one or more words with the same formatting and links, including their punctuation. (Its absence, or `word`, means one word per token.) Prose needs no per-word annotation, and this makes it several times smaller. The search form of such a token is the search forms (§5.3) of its words, joined by spaces; words are separated by white space, dashes (`–`, `—`, `--`) and slashes.
- **Layers:** `style` (`b`, `i`, `sc` for small capitals, `u` for underline, `sup` and `sub` for superscript and subscript (a fraction is `1` in `sup`, `/`, `3` in `sub`), `strike` for line-through, `overline` for a line over the letters (the nomina sacra of manuscripts); readers that cannot draw one show the text plainly), `ref`, `lang` and `footnote` as in §6 and §11; `break.before` (`par` for a paragraph, `line` for a line, `indent` for a line set in, as poetry prints some of its lines, which may also open a `verse` block straight after a heading; readers that don't set lines in treat `indent` as `line`; in tables, §12.1); and `block` (`span-attr`): `heading`, `passage` (the Bible text quoted before it is explained, which readers may hide) or `verse` (poetry). In `ref`, the OSIS part may also be a whole chapter. Tables (§12.1) and printed page numbers (§12.2) may be in any entry.

### 12.1 Tables

A table is a run of tokens covered by the `span-attr` layer `table`, whose value tells neighbouring tables apart (`1`, `2`, … within an entry). Its rows and cells are marked with `break.before`:
- `row` starts a row with its first cell; `cell` starts the next cell of the row.
- A cell with no text has no tokens: each `cell` value starts one more cell, so a token's values `cell`, `cell` (seq 0 and 1) mean one empty cell before it, and `row`, `cell` mean the row starts with an empty cell.
- Inside a cell, `par` and `line` are breaks within the cell.
- `cell.span` (token-attr), on a cell's first token, gives the columns and rows it spans when more than one: `2` (two columns), `1x3` (three rows), `2x2`. Cells covered by a cell from a row above are skipped, as in HTML.
- The `span-attr` layer `cell.head` (value `1`) covers the text of header cells.
- A caption is text before the table, outside it. A table inside a cell is laid out as lines of that cell.

Readers that don't know tables show each cell as a paragraph, so nothing is lost.

### 12.2 Printed pages

`page.before` (token-attr) says that a page of a printed edition begins before the token. Its value is the page's number or label as printed (`12`, `xiv`, `A3`). A token may begin several pages (blank pages before it), in `seq` order. Readers may show the numbers in the margin, and SHOULD NOT show them in the running text.

### 12.3 Marks in footnotes

A footnote's text (a `footnote` or `heading.footnote` value, or any other `token-data` value) MAY carry the marks running text does: styles, languages and references. They are kept in the optional table `sheaf_data_span` (DDL in `schema/sheaf-0.3-data-span.sql`, CC0), present only in resources that use it:

- A row marks part of one value: the value is `lid`, `pos` and `seq` as in `sheaf_token_data`; `span_lid` is a `span-attr` layer (`style`, `lang`, `ref`, or any other span layer the resource declares); `start` and `len` count characters (Unicode scalar values, as SQLite's `substr()` does) from the value's start; `value` is what the span layer holds (`i`, `grc`, `bible.kjv:John.3.16`).
- Marks of the same layer may nest or overlap, as spans do in running text. A mark MUST lie inside its value, on a value that exists, and its layer MUST be a span layer.
- The value itself stays plain text, so readers that don't know the table show every footnote as before and lose only its marks. Writers leave the table out when no footnote has marks.
- References in a footnote's text that carry no `ref` mark are still found as in running prose.

## 13. The `dictionary` profile

A dictionary, encyclopedia or topical index: entries found by a word or name in the reader's language. (A lexicon, §11, is found by the original-language word.) It uses the commentary's tables and layers (§12), with text in runs, and:

- Entries are units in a scheme of `kind` = `dictionary` (`dictionary.<name>`). The key is the headword in upper case; repeats get `~2`, `~3`.
- The `span-attr` layer `headword` (`search` = 1) covers the whole entry and holds the headword as printed. An entry with several names (`Kadesh`, `Kadesh-Barnea`) has a `headword` span for each, and is found by any of them; its key comes from the first. Readers look entries up by comparing search forms (§5.3) of whole headwords, and show every entry that matches. They MUST NOT offer a different headword as if it were the one asked for.
- A `ref` value may name another entry of the same resource, as `<scheme>:<key>` (`dictionary.easton:MOSES`). Writers leave out links to entries that don't exist. A link to a key means every entry with that headword.

## 14. The `book` profile

A general book (a treatise, sermons, devotions, a history, poetry), read in order and found through its table of contents. It uses the commentary's tables and layers (§12), with text in runs.

- **Sections are units** in a scheme of `kind` = `book` (`book.<name>`), in reading order. All of the book's text is in sections.
- **Keys are places in the contents:** dotted positive numbers (`1`, `2`, `2.1`, `2.1.3`). Top-level sections are numbered from 1 in order; a section's children continue its key with their own number from 1. Units are in the contents' order (each section before its children), so the keys say both the order and the nesting. Every section has text: one with none of its own in the source (a part whose chapters hold all of its text) gets its title as a heading.
- **Titles.** Every section's title, as the contents print it, is the `span-attr` layer `title` (`search` = 1) covering the whole section. Readers show the contents from the keys and titles.
- **Layers:** as in §12 (`style`, `ref`, `lang`, `footnote`, `break.before`), with `block` values `heading`, `verse` (poetry, one line per `line` break) and `quote` (a block quotation). A `ref` value is a Bible reference (`bible.kjv:Rom.8.28`) or a section of the same book (`book.<name>:<key>`).
- **Optional metadata:** `book.author` (as printed; several separated by `; `), `book.translator`, `book.editor`, `book.published` (the year or date of the edition the text comes from), and `book.description` (plain text).
- **Days of the year (devotionals).** A book read by the calendar marks the sections for each day with the `span-attr` layer `day` (`search` = 1) covering the whole section. Its value is the month and day as `--MM-DD` (the XML Schema `gMonthDay` form: `--01-01`, `--12-25`; `--02-29` for a leap day). Several sections may share a day (a morning and an evening reading), and the optional `span-attr` layer `day.part` names each one's part of the day as the book does (`morning`, `evening`). Readers offer the sections for today's date in the reader's own calendar; in years without 29 February they show that day's sections with 28 February's, never instead of them.
- Pictures (illustrations, maps, a cover) are placed as in §15; tables and printed page numbers as in §12.1 and §12.2. Indexes keyed by page are not yet specified: writers leave them out and say so in `license.notes` or `provenance.source` when it matters.

### 14.1 Confessions, catechisms and creeds

A confession, catechism or creed is a book whose parts are cited by number (*Westminster Confession 1.6*, *Heidelberg Catechism question 21*, *Lord's Day 7*). It uses this profile unchanged, with a few optional layers. Readers that don't know them show an ordinary book, so nothing is lost.

- **Sections** follow the document's own divisions: a confession's chapters or articles, a catechism's questions or the groups it prints them in (the Heidelberg's parts and Lord's Days). Smaller numbered parts inside a section (a chapter's paragraphs) are marked with `article`, not made sections of their own.
- **`article`** (`span-attr`, `search` = 1) covers the text of one numbered part. Its value is the number the part is cited by, without the document's name. It is unique within the resource, and is written as the document numbers it: a chapter `1`, a chapter's paragraph `1.6`, a question `21`. A grouping whose numbers repeat others' takes the short label its readers use, before the number and a space: `LD 7` (a Lord's Day), `R 1.3` (a rejection of errors in the Canons of Dort); so does one document of several in a resource (`Ath 1`, the first verse of the Athanasian Creed in a book of the creeds). Parts printed as one keep their joined number: `3/4.1`, the first article of the Canons of Dort's third and fourth heads. Parts may nest: a chapter's `article` span covers its paragraphs' spans. A reader that takes typed citations (`WCF 1.6`, `HC 21`) splits off the resource's `resource.abbreviation`, then compares the rest with the values, ignoring case, spaces, a leading `Q` and full stops other than those between numbers (`1.6` is never `16`). It shows the part that matches exactly, or says that there is none. It never shows a neighbouring part instead.
- **`block`** may also be `question`, `answer` or `proof`. `proof` marks Scripture proofs printed in the text, such as verses quoted under an answer or a list of references after a paragraph. Readers may show proofs smaller, or hide them. A proof that the source attaches to a mark in the text (a letter or number by a clause) is a `footnote` on the text before the mark. The footnote's text is the references, written so that they can be found as in running prose (`Ps. 19:1–3; Rom. 1:19–20`).
- A source's own marks, such as a printed edition's asterisk for questions taught first, are `span-attr` layers with the source's prefix (§11). Their codes' meanings are given in metadata (§3, `layer.<id>.value.<value>`).

## 15. Pictures

Any resource may hold pictures: illustrations, maps, charts, facsimiles and covers. They are stored in the resource itself, so it stays one file that works offline.

- **Storage.** Pictures are rows of the optional table `sheaf_media` (`spec/schema/sheaf-0.3-media.sql`), which a file has only when it holds pictures. Each row has:
  - `id`: the name text uses, of ASCII letters, digits, `-`, `_` and `.`;
  - `type`: `image/png` or `image/jpeg`;
  - `width` and `height` in pixels, at most 8192 a side and 33,554,432 pixels in all;
  - `alt`: what the picture shows, in words, for readers that can't show it and for people who can't see it;
  - `license` (SPDX) and `attribution`, when they differ from the resource's;
  - `data`: the file's bytes, a blob of at most 16 MiB.
- **Only PNG and JPEG.** Writers convert other kinds (GIF, SVG, PDF and so on) when they import. SVG and PDF can hold scripts and links; a raster picture holds only pixels. A file whose bytes don't start with its type's signature, or whose own header gives another size than `width` and `height`, is invalid, and readers MUST NOT decode it. Readers decode with these limits.
- **Placing a picture.** The `span-attr` layer `figure` places a picture in text. Its value is a picture's `id`, and its tokens are the picture's caption; a picture without a caption covers a run holding its `alt`. Readers that show pictures draw the picture before its tokens, fitted to the width of the text, and SHOULD let the user open it larger. Readers that don't show pictures show the tokens, so nothing is silently lost. Several `figure` spans may name the same picture.
- **A picture in no text**, such as a cover, is named by the metadata key `resource.cover` (§3), or stands alone. Readers may list a resource's pictures (a book's maps, for example) from the table.
- Old readers ignore the table (§10). Installers older than this section refuse packs that hold it, as an unknown table (§9.3), rather than install them without their pictures.

## 16. Not yet specified

- Scripture Burrito metadata export.
- Profiles other than `bible`, `lexicon`, `commentary`, `dictionary` and `book`.
- Morpheme-level tokens.
- Full apparatus.
- Rich text (USJ).
- Citing pages, and other non-Bible reference schemes (page labels themselves are §12.2).
- Tables in Bibles (USFM `\tr`).
- Encryption.
- User data.
