# Sheaf

**Sheaf** is an open file format for Bible-study resources, and this repository holds its Rust reference tools.

**Website: [sheafpack.org](https://sheafpack.org)** · [Specification](spec/SPEC.md) · [Tools](https://sheafpack.org/tools/) · [News](https://sheafpack.org/news/)

- **One SQLite file per resource**: readable from any language with no special library.
- **Words as tokens, with annotation layers**: Strong's numbers, morphology, lemmas, word alignments between texts, editions, footnotes and more.
- **Explicit versification mappings**: never guesses a verse.
- **Profiles** for Bibles, lexicons, commentaries, dictionaries and books (including confessions and catechisms, cited by their own numbers), and pictures stored in the file.
- **Signed, compact packages** (`.sheafpack`) and **static repositories** that can be copied to a website, a mirror or a USB stick. Integrity is checked whatever route a file took.
- **Licences travel with the content**: every resource records its SPDX licence, permitted uses and provenance.

It is the foundation of [**Barley**](https://barleybible.org), a free Bible study app for Android, Linux and Windows, but the format is open to any app, open or closed.

- Format specification: [`spec/SPEC.md`](spec/SPEC.md). Normative schema: [`spec/schema/sheaf-0.3.sql`](spec/schema/sheaf-0.3.sql), and [`sheaf-0.3-media.sql`](spec/schema/sheaf-0.3-media.sql) for pictures.
- To convert your own DRM-free books, Bibles and commentaries in a window instead of on the command line: [Sheaf Converter](https://github.com/sheafpack/sheaf-convert).
- A public repository built with these tools: the [Barley library](https://barley-bible.github.io/library/), about a hundred resources signed with the project's keys.
- Plan, decisions and research: Barley's [`PLAN.md`](https://github.com/Barley-Bible/Barley/blob/main/PLAN.md).
- The website's source is in [sheafpack/website](https://github.com/sheafpack/website).

## Status
Draft 0.3. Breaking changes are expected before 1.0; a royalty-free patent commitment will accompany the first non-draft release.

## Quick start

```sh
# get the Open Scriptures Hebrew Bible (WLC + morphology)
git clone --depth 1 https://github.com/openscriptures/morphhb data/sources/oshb

# build and import
cargo build --release
./target/release/sheaf import oshb data/sources/oshb/wlc -o data/out/wlc.sheaf \
    --revision "$(git -C data/sources/oshb rev-parse HEAD)"

# query
./target/release/sheaf validate data/out/wlc.sheaf
./target/release/sheaf verse data/out/wlc.sheaf "Gen 1:1" --words
./target/release/sheaf find data/out/wlc.sheaf H430
./target/release/sheaf verse data/out/wlc.sheaf "Mal 4:1" --scheme bible.kjv   # KJV numbering -> WLC Mal 3:19
```

Signed packs and repositories:

```sh
./target/release/sheaf keygen --name "My Publisher" -o publisher       # publisher.key stays secret
./target/release/sheaf pack data/out/wlc.sheaf -o wlc.sheafpack --key publisher.key --sequence 1
./target/release/sheaf verify wlc.sheafpack --trust trust.keys
./target/release/sheaf repo build *.sheafpack -o site --name "My library" --key repo.key --sequence 1
./target/release/sheaf repo install site org.openscriptures.oshb.wlc -o wlc.sheaf --trust trust.keys
```

Checks against independent data are in [`conformance/`](conformance/README.md).

## Crates

| Crate | Purpose |
|---|---|
| `sheaf-refs` | Bible books and reference parsing (pure Rust) |
| `sheaf-core` | Read and write `.sheaf` files, versification mapping, validation |
| `sheaf-import-oshb` | Importer for the Open Scriptures Hebrew Bible |
| `sheaf-import-stepbible` | Importer for STEPBible TAGNT (Greek NT with all major editions) |
| `sheaf-import-bsb` | Importer for the Berean Standard Bible, aligned word-for-word to the Hebrew and Greek |
| `sheaf-import-usfm` | Importer for USFM Bibles, such as those from eBible.org |
| `sheaf-import-commentary` | Importer for commentaries in CCEL's ThML |
| `sheaf-import-confessions` | Importer for confessions, catechisms and creeds, cited by their own numbers, with Scripture proofs |
| `sheaf-import-ubs` | Importer for the United Bible Societies' open-licence Greek and Hebrew dictionaries, as lexicons |
| `sheaf-import-epub` | Converts EPUB books into Sheaf books |
| `sheaf-fetch` | Downloads repositories and packs over HTTPS, optionally through Tor |
| `sheaf-pack` | Signed packs (WLC 3.1 MB, Greek NT 1.7 MB, BSB 2.3 MB) and repositories |
| `sheaf-conformance` | Checks imports against independent data (see `conformance/`) |
| `sheaf-cli` | The `sheaf` command-line tool |

## License
- Code: MIT OR Apache-2.0, at your option.
- Specification: CC BY 4.0.
- Schema files: CC0 1.0.

Imported content keeps its own license, which is recorded in each file's metadata. For example, the OSHB morphology is CC BY 4.0 and the WLC text is public domain.
