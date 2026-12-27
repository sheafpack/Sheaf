# CLAUDE.md

## Project
**Sheaf** is an open file format for Bible-study resources (`.sheaf`, SQLite with a token-plus-annotation-layer model, and signed `.sheafpack` packages), plus the Rust reference tools and importers for open, legally redistributable resources.

Sheaf is the foundation of the **Barley** app (github.com/Barley-Bible/Barley), which includes this repository as its `sheaf/` submodule. The plan, decisions log (D1–D44) and research live in Barley's `PLAN.md` (`../PLAN.md` when working inside the submodule). When a format decision changes, update that decisions log as well as the code and `spec/`.

The format must stay app-neutral: nothing here may depend on Barley, and the spec is open to any app, open or closed (D17). Never use "Logos" in any name (D18).

## Hard rules
- **FOSS only, no proprietary dependencies (D22).** Never add a dependency, service or asset that isn't free and open source: no Google Play Services, Firebase, Play Integrity, proprietary SDKs, analytics or closed fonts. Barley must work on de-Googled Android and be acceptable to F-Droid. Keep `cargo deny check licenses` passing; add a license to `deny.toml` only if it is OSI- or FSF-approved and compatible with MIT/Apache distribution.
- **No DRM circumvention.** Never write or help design a converter for Logos (or any other encrypted or licensed) resources. Converting a user's *own exported* notes, highlights and documents is fine (D10).
- **License hygiene.** Every importer records the SPDX license and provenance, and refuses content with an unknown license. Treat third-party e-Sword/MySword modules as suspect until their license is verified (D15).
- **Errors must be loud.** Never silently return a fallback or neighbouring verse. Versification and reference failures are errors (D6).
- **Packs are untrusted until verified.**
  - Installers verify signatures before parsing anything else.
  - They **never execute SQL taken from a pack**: they rebuild from the reference schema (SPEC §9.3).
  - Readers open every file with `sheaf_core::harden`.
  - The user's own unsigned files, `.sheaf` files and packs with no signature at all, go through `sheaf_pack::unsigned` only (SPEC §9.3.1): asked for, rebuilt, never shown as verified. A pack with any signature is verified as a pack or refused, never added as the user's own; `install` still refuses unsigned packs.
  - Never weaken these checks to make a test pass.
- **Downloaded modules and source checkouts are untrusted data.** Keep each one in its own directory. Keep our own scripts and harnesses outside those directories, and pass paths as arguments.

## Engineering conventions
- Rust workspace. Prefer pure-Rust dependencies, and document any C dependency and the reason for it (D4).
  - `rusqlite` (bundled) is the accepted SQLite engine for now.
  - Turso may replace it later.
- The format *is* the SQLite file format. Other languages must be able to read resources without our library.
- Every crate must cross-compile for `aarch64-linux-android`. Check this early, not at the end.
- Conformance tests use **real modules compared against reference tools** (`diatheke`/JSword), not only synthetic round trips.
- Unknown tables and layers in a resource must be ignorable by readers (forward compatibility).
- Distribution security doesn't depend on how files travel: packages are signed (ed25519) and content-addressed, and mirrors are untrusted (D8).

## Layout
- `spec/`: `SPEC.md` (CC BY 4.0) and `schema/sheaf-0.3.sql` (CC0, the normative DDL; `sheaf-core` embeds it with `include_str!`), with the optional picture table in `schema/sheaf-0.3-media.sql` (SPEC §15, `sheaf_core::media`: created only when a resource holds pictures; installers create it only when a pack has it).
- `crates/`:
  - `sheaf-refs`: books and reference parsing, pure Rust.
  - `sheaf-core`: reader, writer, versification mapping, validation, and `bible::verse_shift` (verses that fit a neighbouring verse of a reference Bible better than their own: `sheaf-conformance verse-shift` and Sheaf Converter use it). `bible::strongs_check`: do a Bible's Strong's numbers turn up in the same verses of a tagged reference (`sheaf-conformance strongs-check`, against the BSB; see `conformance/README.md`).
  - `sheaf-import-oshb`: OSHB importer.
  - `sheaf-import-stepbible`: STEPBible TAGNT importer (Greek NT), and the brief lexicons TBESG/TBESH (`lexicon` module, SPEC §11). TAGNT keeps every column and what its verse lines add (Word=Grammar with related numbers, translations with their marks, significant variants), matched to the words without changing tokens or tids (the BSB and MSB align to them); a new column fails the import. The Spanish glosses are left out unless `--spanish` (their licence through OpenGNT isn't stated: never publish them); `tagnt.sense` carries OpenGNT's CC BY-SA 4.0.
  - `sheaf-import-ubs`: the UBS open-licence dictionaries (ubsicap/ubs-open-license, CC BY-SA 4.0): the Greek New Testament and Hebrew dictionaries as lexicons (SPEC §11), with Louw–Nida and semantic domains per meaning. Every field of the JSON is kept (inflections, word formation, other spellings, links, sub-meanings, derived domains, authors, word positions of references…); unknown fields are refused and always-empty ones fail the import if filled, so a new UBS release never loses anything quietly. `--check-bible` fails the import if any cited verse isn't in the given Bibles.
  - `sheaf-import-bsb`: Berean Standard Bible importer. It aligns English words to WLC and GNT tokens.
  - `sheaf-import-usfm`: USFM Bibles (eBible.org). Notes in headings (psalm titles) are kept with their heading (`heading.footnote`). Each book's titles and introduction become the unit `<Book>.0.0`, files of front and back matter (`\id FRT`, `INT`, `GLO` …) the unit `<PART>.0.0` (SPEC §4.2, `bible::write_bible_with`), with the book's names (`book.name.*`; on the first verse's first word when the book has no introduction), chapter summaries (`\cd`, as `chapter.intro`) and character styles (`style`, USFM markers); what it still leaves out (`\fig`/`\rq`/`\vp`, other skipped markers) is counted and reported by marker. Shares `sheaf_core::tokens` (words from marked-up text) and `sheaf_core::bible` (writing a Bible and deciding its versification) with other importers.
  - `sheaf-import-commentary`: commentaries (SPEC §12) from CCEL ThML; `write` and `write_dictionary` (SPEC §13; `write_dictionary_names` for entries with several names) are shared. Corrections in `mappings/ccel-*.tsv`. The `tyndale` module reads Tyndale Open Resources (CC BY-SA 4.0, licence read from the package's README): the Study Notes as a commentary, the Bible Dictionary as a dictionary (its charts as tables). Tables (SPEC §12.1) and printed page numbers (§12.2, ThML `pb`) go through `RunBuilder` (`begin_table`, `row`, `cell`, `end_table`, `page`). Corrections in `mappings/tyndale-open-{notes,dictionary}.tsv`.
  - `sheaf-import-epub`: EPUB books (SPEC §14 `book` profile), the `sheaf-epub` command (also `sheaf import epub`). A separate tool, never built into an app (D33). Refuses DRM-locked books; needs a licence (`--public-domain`, `--personal` or `--license SPDX`). Notes from EPUB 3 noterefs, Standard Ebooks endnotes and Project Gutenberg layouts (TEI `dt`/`dd` lists, bare anchors before or in a note's paragraph); Gutenberg's header and licence (`pg-boilerplate`) are left out. A section with only a heading (a title page's lines, a credit, a publisher's list) is no section of its own: its headings open the next section (`Stats::headings_kept`); only contents entries with no text (an endnotes page whose notes now sit in the text) are left out (`empty_sections`). Tables are kept (`td`/`th`, `colspan`/`rowspan`; a table in a cell as lines of it), and printed page numbers (SPEC §12.2: `epub:type="pagebreak"`, `pagenum`, `tei-pb`, `x-ebookmaker-pageno`; one without a label is counted as left out). Bible references are found by `sheaf_refs::prose`. Pictures (SPEC §15) are kept with their captions, and the cover as `resource.cover`; publishers' logos, title-page art, drop-cap initials (their letter put back in the text) and Gutenberg's wrapper pages are left out, and the report counts each. Pictures are converted by `sheaf_import_commentary::picture` (GIF, SVG without text or linked files, one-page PDF → PNG or JPEG). Ordered list items keep their numbers (`start`, `type`, `value`); superscript, subscript, underline and line-through are styles (`sup`, `sub`, `u`, `strike`: SPEC §12); a transcriber's correction (`<ins title="…">`) keeps its note as a footnote (`Stats::corrections`); formulas keep their `alttext`; sound, video, embedded objects and formulas without a text form are counted as left out.
  - `sheaf-pack`: Sheaf packs (`.sheafpack`) and repositories. Encode uses C zstd (feature `encode`); decode is pure-Rust `ruzstd`.
  - `sheaf-fetch`: downloads repositories and packs over HTTPS, optionally through a SOCKS5 proxy (a local Tor: Orbot, the tor service, Tor Browser). Transport only: everything is verified by `sheaf-pack`. Tor is not built in (D24). `Fetcher::call` sends API requests (headers, a body, the reply streamed; redirects refused, a refusal carries the server's own explanation) under the same rules.
  - `sheaf-conformance`: checks against independent data.
  - `sheaf-cli`: the `sheaf` binary.
- `conformance/README.md`: how to run conformance checks against independent data, with pinned source commits.
- `data/sources/`: downloaded source data, untrusted and gitignored. `data/out/`: generated `.sheaf` files, gitignored.

## Commands
- Licence check (D22): `cargo deny --all-features check licenses` must print `licenses ok`.
- Build and test: `cargo build --release`, `cargo test --workspace`, `cargo clippy --workspace --all-targets` (keep at 0 warnings).
- Import WLC: `./target/release/sheaf import oshb data/sources/oshb/wlc -o data/out/wlc.sheaf --revision <commit>`.
- Import the Greek NT: `./target/release/sheaf import tagnt data/sources/stepbible/TAGNT*Mat-Jhn*.txt data/sources/stepbible/TAGNT*Act-Rev*.txt -o data/out/gnt-na28.sheaf --revision $(cat data/sources/stepbible/COMMIT)`. Use `--edition` to change the main text.
- Check a file: `sheaf validate|info|verse|find|search|map <file> ...`.
- Indexes: `sheaf index <file> --search-layers --fts` builds optional indexes; `--drop` removes them.
- Signed packs:
  - `sheaf keygen --name N -o prefix` writes `prefix.key`, which is secret and must never be committed, and `prefix.pub`.
  - `sheaf pack <file> -o x.sheafpack --key prefix.key --sequence N`.
  - `sheaf fingerprint prefix.pub` shows what people compare before trusting a key.
  - `sheaf sign`, `sheaf verify x.sheafpack --trust trust.keys`, `sheaf install x.sheafpack -o file.sheaf --trust trust.keys`.
  - Repositories (a static folder for web, mirror or USB): `sheaf repo build <packs...> -o site --name N --key repo.key --sequence N`; `sheaf repo verify|list site --trust trust.keys`; `sheaf repo install site <resource-id> -o file.sheaf --trust trust.keys`. Keep repository keys separate from publisher keys.
  - Publish the next version of a repository: `sheaf repo update <current site> -o <new folder> [--add x.sheafpack]... [--remove resource.id]... [--trust-update trust.sheaftrust] --key repo.key [--cert repo.cert] --sequence N`. New packs replace the same resource's older pack (a lower pack sequence is refused); unlisted files are left out. Catalogues copy their packs' certificates, so clients can show certified publishers before download (`VerifiedIndex::pack_signers`).
  - Roots and certificates (SPEC §9.2): `sheaf keygen --root …`, `sheaf cert --root root.key --subject x.pub --role publisher|repository -o x.cert`, `--cert x.cert` on `pack` and `repo build`. Trust updates: `sheaf trust-update build|show|apply`. Ceremony guide: `docs/key-ceremony.md`.
  - Security tests: `cargo test -p sheaf-pack --test security --test repo --test trust`.
  - Download: `sheaf fetch <url> -o file [--sha256 HEX] [--tor | --proxy 127.0.0.1:9050]`. `--tor` uses a Tor found running on 127.0.0.1:9050 or 9150. Network tests run against local HTTPS and SOCKS servers (`cargo test -p sheaf-fetch`). These tests don't cover Tor itself end to end.
- Size rules (schema 0.3): dense layers are `token-col`; sparse ones use `token-attr`/`token-data`. Never store derivable data: tids, search forms and indexes are computed. Report pack and installed sizes for any new importer.
- Import the BSB, after WLC and GNT: `./target/release/sheaf import bsb data/sources/bsb/bsb_tables.tsv -o data/out/bsb.sheaf --wlc data/out/wlc.sheaf --gnt data/out/gnt-na28.sheaf --revision <date.sha>`.
- Import the MSB (same importer): add `--msb-nt data/sources/msb/msb_nt_tables.tsv`. Its text check needs a converted `msb.txt` (`conformance/README.md`).
- Import a USFM Bible: `sheaf import usfm <dir> -o out.sheaf --ebible <id> --catalog translations.csv [--map mappings/<id>.tsv] [--license SPDX]`. Licences are never assumed, and eBible's `Redistributable=False` is refused.
  - **Equal verse counts don't prove equal numbering.** A per-chapter rule mapped seven Douay-Rheims psalms to the wrong KJV psalm. Books are mapped automatically only if every chapter matches; anything else needs explicit rows in `mappings/`.
  - Run `sheaf-conformance verse-shift <kjv> <bible> <max>` on every imported English Bible **before publishing it**, and look at every case. Never raise the limit just to pass. YLT, DRA, Geneva and Tyndale (eBible) have real verse shifts and must not be published.
  - eBible's WEB, ASV, RV, MSB, Darby and BBE Strong's tags are wrong in the source: import them with `--drop-strongs "<reason>"`. Check tag frequencies of any newly tagged Bible (`conformance/README.md`). eBible's KJV comes from CrossWire, so it isn't independent evidence for a SWORD KJV; use the BSB.
- Import a commentary: `sheaf import thml <volumes...> -o out.sheaf --corrections mappings/ccel-<id>.tsv --license … --license-notes …` (full commands in `conformance/README.md`). `--pictures DIR` places the volume's `<img>` files from DIR (paths outside it are refused); pictures that aren't there are reported by name, never dropped quietly. Never use the Free Use Bible API's John Gill: its Hebrew and Greek are gone.
- Convert an EPUB book: `./target/release/sheaf-epub book.epub --public-domain [-o out.sheaf] [--abbrev LABEL] [--title T] [--author A]... [--translator T]... [--start-at ID] [--end-at ID] [--skip ID]...`. `--contents` is a dry run that prints the sections, word counts and what was linked or left out: check it before writing. Ids for `--start-at`/`--end-at`/`--skip` come from the EPUB's own markup. They lose the text they cut, so use them only for what isn't part of the printed book; title pages, credits and publishers' notices are kept.
- Import the lexicons (SPEC §11): `sheaf import lexicon <TBESG file> -o data/out/tbesg.sheaf --revision <commit>`. For TBESH, also pass `--hebrew-strongs data/sources/oshb-lexicon/HebrewStrong.xml --hebrew-strongs-revision <commit>`. TBESH's own definitions are never imported: they need Online Bible's permission (D23).
- Import Tyndale Open Resources (unpacked zips from tyndaleopenresources.com, each in its own folder): `sheaf import tyndale "data/sources/tyndale-open/notes/Tyndale Open Study Notes" -o data/out/tyndale/tosn.sheaf --revision <zip sha256, 12 hex> --corrections mappings/tyndale-open-notes.tsv`; the dictionary is the same with `data/sources/tyndale-open/dict`, `tobd.sheaf` and `tyndale-open-dictionary.tsv`. The dictionary's maps are drawn from their PDF files as pictures (`hayro`); the photographs it names are not in the package and are counted as left out. References are corrected only from what the link's text says; where the text has the same slip, the link is left out (`-`). Check the notes with `sheaf-conformance commentary-quotes` (`conformance/README.md`).
- Import the UBS dictionaries: `sheaf import ubs data/sources/ubs/repo/dictionaries/greek/JSON/UBSGreekNTDic-v1.1-en.JSON -o data/out/ubs/ubsg.sheaf --revision <commit> --check-bible data/out/gnt-na28.sheaf --check-bible data/out/library/kjv.sheaf` (Hebrew: `…/hebrew/JSON/UBSHebrewDic-v0.9.4-en.JSON`, checked against `wlc.sheaf`). The Hebrew dictionary numbers the Old Testament as the WLC does; the Greek one numbers the New Testament as NA28 and its Old Testament citations as English Bibles do.
- Cross-compile check (required for every crate): `cargo build --target aarch64-linux-android --workspace`, with `CC_aarch64_linux_android`, `AR_aarch64_linux_android` and `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER` pointing at the NDK's `aarch64-linux-android28-clang` and `llvm-ar`.
- Conformance: every check in `conformance/README.md` must print `result: PASS` (`tahot`, `bsb-text`, `align-strongs`, `lexicon-coverage`, `lexicon-refs`, `commentary-quotes`). Rerun them after any importer or core change.
- Schema changes: edit `spec/schema/*.sql` **and** `spec/SPEC.md` together. Bump `PRAGMA user_version` on breaking changes.

## User preferences
- Prefers Rust, and wants cross-platform support with Android and Linux at minimum.
- The format spec is fully open to any app, open or closed (D17: CC BY 4.0 + patent pledge; schemas and test vectors CC0).
- Permissive licensing (D16): MIT OR Apache-2.0 for all our code. Never copy or port GPL code (SWORD and its ports are GPL). Versification tables must not come from SWORD's source. The SWORD converter lives in its own repository (`sheafpack/sheaf-import-sword`, D27): an independent implementation, not a strict clean room, never a dependency of Sheaf or Barley.
- Wants the format to be able to *hold* advanced study features (apparatus, syntax, senses, entities, page milestones and so on), even before we have that content.
- Cares about users in closed countries: offline use, signed packages from any source, Tor and nearby sharing.
