# Conformance

Sheaf files are checked against **independent data**, not just round trips of our own output.

## WLC (OSHB import) against STEPBible TAHOT

TAHOT (Translators Amalgamated Hebrew OT, Tyndale House / STEPBible.org, CC BY 4.0) was tagged independently of OSHB. TAHOT follows the qere, so the checker compares it with the Sheaf "as read" text: the main stream with each ketiv span replaced by its qere tokens.

```sh
git clone --depth 1 https://github.com/openscriptures/morphhb data/sources/oshb   # tested at db6c5c9
# TAHOT: the four "TAHOT *.txt" files from STEPBible-Data "Translators Amalgamated OT+NT/"
#        tested at commit 5de0a47f35f0fc13dfe1430d104e5db8a4285f9c, saved in data/sources/stepbible/
cargo build --release
./target/release/sheaf import oshb data/sources/oshb/wlc -o data/out/wlc.sheaf --revision <commit>
./target/release/sheaf-conformance tahot data/out/wlc.sheaf data/sources/stepbible/TAHOT*.txt
```

The STEPBible license asks that its raw files are not re-posted. They are downloaded locally and are not committed.

### Pass criteria
- Every TAHOT verse exists in Sheaf. The only extra Sheaf verses allowed are Josh 21:36–37, which are absent from the Leningrad Codex; TAHOT marks them as restored text (type R).
- Every verse with differing consonantal text must be explained, either by:
  - a WLC editorial note `q` or `k` (where L differs from BHS, which TAHOT follows), or
  - a TAHOT manuscript-variant marking (a word type other than `L` or `Q(K)`, or a qere that omits a written word).

### Result (2026-11-29)

| Measure | Result |
|---|---|
| Verses in both | 23,211. Sheaf has 2 more (Josh 21:36–37, expected) |
| Identical consonantal text | 23,159 (99.78%) |
| Differences explained by a WLC note | 46 |
| Differences explained by a TAHOT variant marking | 6 |
| Unexplained differences | **0** |
| Identical word count | 99.77% |
| Identical Strong's multiset per verse | 89.44% |
| **Result** | **PASS** |

Strong's numbers are compared after excluding STEPBible's H9001+ extension codes (prefixes and pronominal suffixes). The remaining Strong's differences are lexical choices between the two tagging teams, for example H3212 versus H1980 for וַיֵּלֶךְ, or H376 versus H582 for אֲנָשִׁים. They are not errors.

Totals as read (TAHOT / Sheaf):

| Strong's | TAHOT | Sheaf |
|---|---|---|
| H430 | 2,601 | 2,599 |
| H3068 | 6,522 | 6,521 |
| H559 | 5,308 | 5,308 |
| H776 | 2,504 | 2,504 |
| H853 | 10,928 | 10,969 |

## BSB (English) against the publisher's plain text

The Berean Standard Bible is built from the official translation tables (`bsb_tables.tsv`). Its rendered text is compared, verse by verse, with the publisher's own `bsb.txt`. Both files are public domain (CC0) and were downloaded 2026-11-30; the tables' sha256 starts with `aa2a9a0f004d`.

```sh
curl -LO https://bereanbible.com/bsb_tables.tsv && curl -LO https://bereanbible.com/bsb.txt   # into data/sources/bsb/
./target/release/sheaf import bsb data/sources/bsb/bsb_tables.tsv -o data/out/bsb.sheaf \
    --wlc data/out/wlc.sheaf --gnt data/out/gnt-na28.sheaf --revision 2026-11-30.aa2a9a0f004d
./target/release/sheaf-conformance bsb-text data/out/bsb.sheaf data/sources/bsb/bsb.txt
./target/release/sheaf-conformance align-strongs data/out/bsb.sheaf align.wlc data/out/wlc.sheaf 98
./target/release/sheaf-conformance align-strongs data/out/bsb.sheaf align.gnt data/out/gnt-na28.sheaf 95
```

### Result (2026-11-30)

| Check | Result |
|---|---|
| Text identical to `bsb.txt`, ignoring whitespace | 31,101 of 31,102 verses (99.997%). **PASS** |
| Known difference | Eph 3:14: the official text prints a leading "…", which the tables use as an internal marker |
| `align.wlc` Strong's agreement | 99.05% (532,351 of 537,432). 0 alignments point to missing tokens. **PASS** |
| `align.gnt` Strong's agreement | 96.32% (150,116 of 155,848). 0 alignments point to missing tokens. **PASS** |

Alignment of the BSB's original-language words to Sheaf tokens:

| | Exact | Tolerant | Same slot, different spelling | Unmatched |
|---|---|---|---|---|
| Hebrew (305,494 words) | 304,887 | 589 | 16 | 2 |
| Greek (138,131 words) | 137,172 | – | 688 | 271 |

"Tolerant" means a paragraph mark was glued onto the word in the tables.

The Strong's disagreements in aligned pairs are tagging conventions, not misalignment:
- Hebrew: H3212 versus H1980 for "went".
- Greek: G3165 versus G1473 for "me".
- Greek: STEPBible's extended numbers such as G6063, which TAGNT uses for about 370 words. Mapping these to standard Strong's via STEPBible's lexicon is a follow-up.

## Schema 0.3 and packs (2026-11-30)

After the schema 0.3 size work, all checks above give **identical numbers**, both on the freshly imported files and on files that went through `sheaf pack` and then `sheaf unpack`:
- TAHOT: 23,159 identical, 0 unexplained.
- BSB text: 31,101 of 31,102.
- Alignments: 99.05% and 96.32% Strong's agreement, 0 dangling.

Each unpack also checks a SHA-256 of the re-serialised content.

## Lexicons (2026-11-30)

Sources, pinned:
- STEPBible-Data `5de0a47f35f0` `Lexicons/TBESG …` (sha256 `734a5b64a1152f67…`) and `Lexicons/TBESH …` (sha256 `848eef2ac16753a4…`), in `data/sources/stepbible/Lexicons/`.
- OpenScriptures HebrewLexicon `21c9add13bc7` `HebrewStrong.xml` (sha256 `a628f4f89f8bdaf2…`), in `data/sources/oshb-lexicon/`.

```sh
./target/release/sheaf import lexicon "data/sources/stepbible/Lexicons/TBESG - Translators Brief lexicon of Extended Strongs for Greek - STEPBible.org CC BY.txt" \
    -o data/out/tbesg.sheaf --revision $(cat data/sources/stepbible/COMMIT)
./target/release/sheaf import lexicon "data/sources/stepbible/Lexicons/TBESH - Translators Brief lexicon of Extended Strongs for Hebrew - STEPBible.org CC BY.txt" \
    -o data/out/tbesh.sheaf --revision $(cat data/sources/stepbible/COMMIT) \
    --hebrew-strongs data/sources/oshb-lexicon/HebrewStrong.xml --hebrew-strongs-revision $(cat data/sources/oshb-lexicon/COMMIT)
./target/release/sheaf-conformance lexicon-coverage data/out/gnt-na28.sheaf strongs.step data/out/tbesg.sheaf 99.9
./target/release/sheaf-conformance lexicon-coverage data/out/wlc.sheaf lemma.oshb data/out/tbesh.sheaf 99.9
```

| Check | Result |
|---|---|
| Greek NT words (`strongs.step`) finding a TBESG entry | **100%** (142,354 of 142,354). **PASS** |
| WLC lexical morphemes (`lemma.oshb`) finding a TBESH entry | **100%** (300,007 of 300,007). **PASS** |
| BSB Strong's numbers finding an entry in TBESH or TBESG | 537,437 + 156,152 = **all 693,589** |

Import results:
- TBESG: 11,035 entries. 39,041 cross-references are linked.
- The other 2,438 references are kept as text without a link. They point to books outside the 66-book canon (Sirach, Maccabees, Wisdom, Tobit…), or use Septuagint-only book numbering (3–4 Kingdoms), or don't parse. Old Testament references are stored as `bible.lxx:…` because Abbott-Smith cites Septuagint numbering.
- TBESH: 11,682 entries. 49 have no Strong's definition (prefixes, suffixes) and carry their gloss. TBESH's own definitions are deliberately not imported (licence; PLAN.md D23).
- Sizes: TBESG 1.29 MB pack and 18.4 MB installed; TBESH 0.61 MB pack and 13.1 MB installed.

## UBS dictionaries (ubs-open-license, downloaded 2026-12-26)

- Source: ubsicap/ubs-open-license at commit `cead258c2b143966d9890bbe8e38d375b5fff6a7` (2026-12-22), only `dictionaries/` (a sparse clone), in `data/sources/ubs/repo`. `UBSGreekNTDic-v1.1-en.JSON` sha256 `514427b044e7af3c…`, `UBSHebrewDic-v0.9.4-en.JSON` sha256 `1ab5188709000299…`. Licence CC BY-SA 4.0 (`dictionaries/*/LICENSE.md`).

```
R=$(git -C data/sources/ubs/repo rev-parse HEAD)
./target/release/sheaf import ubs data/sources/ubs/repo/dictionaries/greek/JSON/UBSGreekNTDic-v1.1-en.JSON -o data/out/ubs/ubsg.sheaf --revision $R \
    --check-bible data/out/gnt-na28.sheaf --check-bible data/out/library/kjv.sheaf
./target/release/sheaf import ubs data/sources/ubs/repo/dictionaries/hebrew/JSON/UBSHebrewDic-v0.9.4-en.JSON -o data/out/ubs/ubsh.sheaf --revision $R \
    --check-bible data/out/wlc.sheaf
./target/release/sheaf-conformance lexicon-refs data/out/ubs/ubsg.sheaf data/out/gnt-na28.sheaf strongs 90
./target/release/sheaf-conformance lexicon-refs data/out/ubs/ubsh.sheaf data/out/wlc.sheaf strongs 90
```

- The import itself refuses any cited verse that isn't in the given Bibles under the scheme the importer gives it: `bible.wlc` for the Hebrew dictionary, `bible.na28` for the Greek New Testament, `bible.kjv` for the Greek dictionary's Old Testament citations (it cites Ps 69:25 where Acts 1:20 quotes it, the English number). All cited verses were found.
- `lexicon-refs` is the independent check: for every listed reference, does the cited verse of the tagged Bible (TAGNT, OSHB) hold a word with the entry's Strong's number? It also compares, in verses the Bible numbers differently from the KJV, reading the reference in the Bible's own numbering against reading it as a KJV number, which shows the numbering was guessed right. Pass: at least 90%, no verse missing, own numbering more than twice as good as the KJV's. In the samples looked at, the rest weren't wrong verses. Some are verses cited for contrast (the agapaō entry cites John 21:17, where Peter's answer uses phileō). Others are numbering differences: the angellō entry carries G518, the number of the Textus Receptus reading ἀπαγγέλλουσα in John 20:18, where NA28 has ἀγγέλλουσα (G32), and the ἄγγος entry carries G30, the number of the Textus Receptus's ἀγγεῖα in Matt 13:48, where TAGNT tags NA28's ἄγγη as G6001.

### Result (2026-12-26)

| | Entries | Meanings | References (verses) | lexicon-refs | Renumbered verses: own / KJV reading | Pack | Installed |
|---|---|---|---|---|---|---|---|
| UBSG, against TAGNT | 5,507 | 9,161 | 106,024 (7,973) | 92.78% of 106,573, 0 missing | 93.8% / 10.5% (910) | 1.75 MB | 37.6 MB |
| UBSH, against WLC | 7,943 | 16,645 | 260,787 (23,213) | 93.44% of 260,092, 0 missing | 92.7% / 9.6% (19,315) | 2.84 MB | 67.4 MB |

- Every field of UBS's files is kept (2026-12-26; before then about a dozen were left out): inflections (3,695 Greek entries), word formation (712), other spellings (475 Greek, 1,030 Hebrew), links to UBS's handbooks and SAHD (428, 1,053), sub-meanings numbered as UBS indents them (620 Hebrew), derived domains (5,447), valencies (76), related names (797), the Septuagint and Aramaic marks, authors, contributors' notes, editing dates, meaning ids, and the positions of the cited words in each verse (`ubs.ref.words`, 106,022 and 260,784 references). That made the packs about a fifth larger. Unknown fields are refused, and fields that have always been empty fail the import if UBS fills them. One indent is corrected in code (עמד, meaning 005491001035000, `INDENT_CORRECTIONS`); 342 glosses of related words in Chinese, which belong to UBS's Chinese editions, are counted and left to them.
- The Greek dictionary's three listed Old Testament references (Gen 1:26, 1:30, 1 Kgs 8:11) aren't in TAGNT and are counted apart; the import found them in the KJV.
- Eleven Greek references are to a book's title (verse 0) and are shown without a link; one reference string is empty and is skipped. Neither dictionary has machine-generated English definitions (`AIGenerated`).

## Tyndale Open Resources (tyndaleopenresources.com, downloaded 2026-12-26)

- Sources: `tyndale_open-studynotes.zip` (release 1.25, sha256 `7b4d5ae088449d5a…`) and `TyndaleOpenBibleDictionary.zip` (release 1.6, sha256 `10758ea00dbea754…`), each unpacked in its own folder under `data/sources/tyndale-open/`. Both READMEs grant CC BY-SA 4.0; the importer reads the licence from them and refuses a package whose README doesn't. The dictionary's pictures aren't in the package (Tyndale holds no right to share them); its 80 maps are PDF files and are left out.

```
T=data/sources/tyndale-open
./target/release/sheaf import tyndale "$T/notes/Tyndale Open Study Notes" -o data/out/tyndale/tosn.sheaf \
    --revision $(sha256sum $T/notes-zip/*.zip | cut -c1-12) --corrections mappings/tyndale-open-notes.tsv
./target/release/sheaf import tyndale $T/dict -o data/out/tyndale/tobd.sheaf \
    --revision $(sha256sum $T/dict-zip/*.zip | cut -c1-12) --corrections mappings/tyndale-open-dictionary.tsv
./target/release/sheaf-conformance commentary-quotes data/out/bsb.sheaf data/out/tyndale/tosn.sheaf b 1
```

- References are written for the NLT. Its numbering is the KJV's except for 3 John 1:15 and Revelation 12:18, which are moved to 3 John 1:14 and Revelation 13:1 (19 in the notes, 3 in the dictionary). Every other reference must be a verse, range or chapter the KJV has, or the import fails.
- Typing slips that leave no doubt are mended in code and counted: dashes, `:` for `.`, spaces, a verse part (`16b`), a study note's id for its verse, Tyndale's own book codes (`Pr`, `1Thes`, `IIKgs`). The rest go through the corrections files: 17 in the notes and 32 in the dictionary, each corrected only from what the link's own text says. Where the text has the same slip ("Acts 8:32-25", "Rv 6:12-24"), the link is left out and the text kept: 1 in the notes, 12 in the dictionary. An unused correction is an error too.
- Kept as text: 649 references to the Apocrypha (no numbering for those books here), 975 links to a section of the same article, a link to a theme article that isn't in the package (TheMessiahsBanquet) and one to a map.
- `commentary-quotes` is the independent check that each note sits on the verse it explains. Study notes quote the NLT text they explain in bold. For every note on a single verse, it measures what share of the quoted words (more than three letters, at least six of them) are in that verse of the BSB, and in the verses on either side. A note fails if a neighbour holds 30 points more of them.

### Result (2026-12-26)

| | Entries | Links | Corrected / kept as text | Pack | Installed |
|---|---|---|---|---|---|
| Study notes (TOSN) | 17,412: 16,923 notes, 66 book entries (summary and introduction), 125 profiles, 298 theme articles | 73,810 | 17 / 1 | 2.30 MB | 21.6 MB |
| Dictionary (TOBD) | 6,011: 6,010 articles and the introduction; 110 text boxes and 21 charts placed in their articles | 51,901 | 32 / 12 | 2.78 MB | 18.5 MB |

- `commentary-quotes`: 1,683 single-verse notes quote six or more words; on average 55.0% of those words are in their own BSB verse (the NLT's wording isn't the BSB's). One fits a neighbour better, Job 21:28. It is on the right verse: the NLT's "houses have vanished because of their sins" shares only "their" with the BSB's 21:29, and nothing with the BSB's wording of 21:28 ("tents in which the wicked dwell"). Hence `max` 1. PASS.

## Confessions and catechisms (2026-12-27)

- Creeds.json (github.com/NonlinearFruit/Creeds.json), commit `2ae21a4c5387ecc91f474c9d3d67c826d2a6b9d5`, cloned into `data/sources/creeds-json/repo`. Only the Westminster Confession, Larger and Shorter Catechisms are taken (the Assembly's 1647 text); its Heidelberg (1976) and Belgic (1985) are modern translations, though labelled "Public Domain", and are refused.
- The Heidelberg Catechism, 1879 translation (Reformed Church in America; Tiffin, Ohio: E. R. Good & Bro.): Wikisource's transcription (`Page:` namespace, all 80 pages proofread), fetched from the API in batches with `rvprop=ids|content` into `data/sources/wikisource-heidelberg/pages2/`; newest page revision 16416954. The Internet Archive scan `heidelbergcatech00refo` and its OCR were used to check numbers and references.

```
R=2ae21a4c5387ecc91f474c9d3d67c826d2a6b9d5; C=data/sources/creeds-json/repo/creeds; O=data/out/confessions
./target/release/sheaf import creeds $C/westminster_confession_of_faith.json -o $O/wcf.sheaf --id com.github.nonlinearfruit.creeds.wcf --abbrev WCF --revision $R
./target/release/sheaf import creeds $C/westminster_larger_catechism.json -o $O/lc.sheaf --id com.github.nonlinearfruit.creeds.lc --abbrev LC --revision $R
./target/release/sheaf import creeds $C/westminster_shorter_catechism.json -o $O/sc.sheaf --id com.github.nonlinearfruit.creeds.sc --abbrev SC --revision $R
./target/release/sheaf import heidelberg1879 data/sources/wikisource-heidelberg/pages2/*.json -o $O/hc.sheaf --id org.wikisource.heidelberg-catechism-1879
./target/release/sheaf-conformance proof-quotes data/out/library/kjv.sheaf $O/hc.sheaf 0
```

- Creeds.json: every mark in an answer must have its proof and every proof its mark (one mark repeated in the Larger Catechism, Q32, is allowed by name); the text with marks must be the plain text; every reference must be a KJV verse. The Shorter Catechism has no proofs there.
- The Heidelberg prints its proof texts in full. Its references are read with the edition's own grammar (`Matt. 10;29, 30`, `chap.`, books with one chapter); one it can't read fails the import. Five transcription slips are mended from the scan (two Lord's Day headings, a question number, `Ps. 50;53` for `50;23`, `Job 3;13` for `John 3;13`); 17 references misprinted in the book itself (Matt. 29:41, Acts 22:38, Ezra 18:13 …, each looked up in the scan) are kept as text without a link.
- `proof-quotes` is the independent check that each printed proof text is the verse it names: for each proof paragraph that quotes four or more words (more than three letters), the share of them in the verses cited, in the KJV. One below 50% fails, and is listed with the verse of its chapter that fits best (that is how `Job 3;13` was found).

### Result (2026-12-27)

| | Parts | Proofs | References | Pack | Installed |
|---|---|---|---|---|---|
| Westminster Confession (WCF) | 33 chapters, 172 paragraphs | 582 | 1,850 | 36 KB | 0.30 MB |
| Larger Catechism (LC) | 196 questions | 1,304 | 2,637 | 47 KB | 0.42 MB |
| Shorter Catechism (SC) | 107 questions | 0 | 0 | 11 KB | 0.23 MB |
| Heidelberg 1879 (HC) | 129 questions, 52 Lord's Days, 3 parts | 367 paragraphs | 1,995 links, 17 misprints unlinked | 54 KB | 0.61 MB |

- `proof-quotes` (HC): 299 proofs quote four or more words; on average 98.1% of them are in the verses cited; none below 50%. PASS.

## Schaff's *Creeds of Christendom* (2026-12-27)

- Philip Schaff, *The Creeds of Christendom* (Harper & Brothers, 1877; fourth edition revised by David S. Schaff, 1905 and 1919): public domain. CCEL's ThML, whose `DC.Rights` says "Public Domain", downloaded into `data/sources/ccel-schaff-creeds/`: `creeds2.xml` (SHA-256 `412c952ff096…`) from `https://ccel.org/ccel/s/schaff/creeds2.xml`, `creeds3.xml` (`756adf1ddd46…`) likewise. The 1931 printing's additions (vol. III Part Fourth, vol. II Appendix VII) are left out until they are public domain everywhere we publish. Each file's licence notes say so, and which edition first printed the document (the Second Helvetic in English: the third).
- Each document is its own English resource; the other languages Schaff prints with it, his tables and notes on it are left to the volumes (to come as books of their own). The reader (`schaff` module) refuses any element, attribute, class, style property or language it doesn't know, and any CCEL link that isn't a KJV passage unless it is mended from its printed text (`LINKS`).
- The scans: the Internet Archive's `creedsofchriste03scha` (1877) and `TheCreedsOfChristendomV3` (the printing of 1931, whose contents list its additions; the one CCEL transcribed) for vol. III, `creedschristendo02scha` for vol. II, their OCR text (`…_djvu.txt`) in `data/sources/ia-schaff/`. Transcription slips are mended only where the scans print otherwise (`TEXT` in `schaff.rs`, each a whole phrase; one that doesn't match fails the import).

```
S=data/sources/ccel-schaff-creeds; O=data/out/confessions; V3="data/sources/ia-schaff/creedsofchriste03scha.txt data/sources/ia-schaff/TheCreedsOfChristendomV3.txt"
./target/release/sheaf import schaff $S/creeds3.xml --document belgic -o $O/belgic.sheaf --id org.ccel.schaff.creeds.belgic --abbrev BC --revision 756adf1ddd46
./target/release/sheaf import schaff $S/creeds3.xml --document thirty-nine-articles -o $O/thirty-nine-articles.sheaf --id org.ccel.schaff.creeds.thirty-nine-articles --abbrev 39A --revision 756adf1ddd46
./target/release/sheaf import schaff $S/creeds3.xml --document articles-of-religion-1801 -o $O/articles-of-religion-1801.sheaf --id org.ccel.schaff.creeds.articles-of-religion-1801 --abbrev AR1801 --revision 756adf1ddd46
./target/release/sheaf import schaff $S/creeds3.xml --document canons-of-dort -o $O/canons-of-dort.sheaf --id org.ccel.schaff.creeds.canons-of-dort --abbrev CD --revision 756adf1ddd46
./target/release/sheaf import schaff $S/creeds2.xml --document ecumenical-creeds -o $O/ecumenical-creeds.sheaf --id org.ccel.schaff.creeds.ecumenical --abbrev EC --revision 412c952ff096
./target/release/sheaf-conformance scan-words $O/belgic.sheaf 2 $V3
./target/release/sheaf-conformance scan-words $O/thirty-nine-articles.sheaf 18 $V3
./target/release/sheaf-conformance scan-words $O/articles-of-religion-1801.sheaf 4 $V3
./target/release/sheaf-conformance scan-words $O/canons-of-dort.sheaf 0 $V3
./target/release/sheaf-conformance scan-words $O/ecumenical-creeds.sheaf 4 data/sources/ia-schaff/creedschristendo02scha.txt
./target/release/sheaf import schaff $S/creeds3.xml --document augsburg -o $O/augsburg.sheaf --id org.ccel.schaff.creeds.augsburg --abbrev AC --revision 756adf1ddd46
./target/release/sheaf import schaff $S/creeds3.xml --document small-catechism -o $O/small-catechism.sheaf --id org.ccel.schaff.creeds.small-catechism --abbrev LSC --revision 756adf1ddd46
./target/release/sheaf import schaff $S/creeds3.xml --document scots-confession -o $O/scots-confession.sheaf --id org.ccel.schaff.creeds.scots-confession --abbrev SCF --revision 756adf1ddd46
./target/release/sheaf import schaff $S/creeds3.xml --document second-helvetic -o $O/second-helvetic.sheaf --id org.ccel.schaff.creeds.second-helvetic --abbrev 2HC --revision 756adf1ddd46
./target/release/sheaf import schaff $S/creeds3.xml --document methodist-articles -o $O/methodist-articles.sheaf --id org.ccel.schaff.creeds.methodist-articles --abbrev MA --revision 756adf1ddd46
./target/release/sheaf import schaff $S/creeds3.xml --document new-hampshire -o $O/new-hampshire.sheaf --id org.ccel.schaff.creeds.new-hampshire --abbrev NHC --revision 756adf1ddd46
./target/release/sheaf-conformance scan-words $O/augsburg.sheaf 7 $V3
./target/release/sheaf-conformance scan-words $O/small-catechism.sheaf 0 $V3
./target/release/sheaf-conformance scan-words $O/scots-confession.sheaf 30 $V3
./target/release/sheaf-conformance scan-words $O/second-helvetic.sheaf 26 $V3
./target/release/sheaf-conformance scan-words $O/methodist-articles.sheaf 1 $V3
./target/release/sheaf-conformance scan-words $O/new-hampshire.sheaf 1 $V3
```

- `scan-words` is the independent check of the transcription: each word of the English text that the scans' OCR never has, with what the scans have between the same neighbours. Every one listed was read; the limits are those cases, and a new one fails. It found the misspelt words among the 20 slips mended (`OP`/`PROM` for `OF`/`FROM`, `tbeir`, `editlons`, `iustiflcation`, `Saltation`, `sonls` for `souls`, `évanigelique` …); a wrong word (`the truer Church`) was found by reading beside the scan, the numbers `IV.`/`XXXII.` for `IX.`/`XXXIII.` and `Aet. XII.` were caught by the importer's numbering checks, and a stray full stop (`genius and. necessary`) by reading.
  - Belgic (2): `Guy` (scan `Gcy`), `Belge` (scan `Beige`).
  - 1571 Articles (18): the Latin title `ECCLESIÆ ANGLICANÆ` and the names `Waterland`, `Perry` in Schaff's introduction, and 14 old spellings the OCR garbles (`Iob`, `turne`, `consyderation`, `speakyng` (scan `speaJci/ng`, `speahyng`), `worthie` (`Oftheworthiereceauing`), `parteynyng` (split by the OCR's columns) …).
  - 1801 Articles (4): the same Latin title and names.
  - Ecumenical Creeds (4): Chalcedon's italic `inconfusedly … inseparably` (scan `inconfusedhj, unchanfjeahly, indivisihly, insejoarahJij`) and `infinites` (`intinites`).
  - Augsburg (7): Latin and names in Schaff's introduction and notes (`Reformatorum`, `Krauth`, `Summists`, `Irenæus`, `Quæst`) and `Cæsar` twice, which the OCR garbles.
  - Scots (30): its own spellings the OCR garbles (`professit`, `creatioun`, `punischment`, `lichtlie`, `aucht`, `lauchful`, `bauldnesse`, `Zeiris` …).
  - Second Helvetic (26): in the 1931 scan only (the 1877 printing hasn't it), names and words the OCR garbles.
  - Methodist (1): `Harris` (scan `iiabbis`). New Hampshire (1): `helplessness`, printed `help-` at a line's end.
- Links the book itself misprints (the Scots' `Luke xvii. 4, 75`, `1 Col. i. 20`; New Hampshire's `Jude iii. 5`, `Heb. … viii. 25` and six more) are left out (`-` in `LINKS`), and their notes kept as printed (`Note::misprinted`); a misprint the scan shows otherwise is mended in the text (`Psa. 1. 15` → `Psa. l. 15`, `Eph. i. ll` → `Eph. i. 11`).
- Savoy (1658) and the Baptist Confession of 1688 are not taken from Schaff: he prints only their chapters that differ from Westminster's. Whole printings of both come from the Text Creation Partnership (next section).
- CCEL's soft hyphens (U+00AD, 21 in vol. III) are taken out of words; a note whose printed references the reader of prose would read otherwise is written as references if it is only references, or kept as printed and reported (the Belgic's `Apocal. xxii. 20`, read as Rev. 22:20, is the one).

### Result (2026-12-27)

| | Parts | Notes | Printed pages | Pack | Installed |
|---|---|---|---|---|---|
| Belgic Confession (BC) | 37 articles | 3 | 54 | 24 KB | 0.29 MB |
| Thirty-Nine Articles, 1571 (39A) | 39 articles | 4 | 31 | 16 KB | 0.26 MB |
| Articles of Religion, 1801 (AR1801) | 39 articles (XXI by its title only, as printed) | 1 | 29 | 15 KB | 0.26 MB |
| Canons of Dort (CD) | 4 heads, 59 articles (`1.7`, `3/4.1`) and the Conclusion | 5 | 17 | 18 KB | 0.26 MB |
| Ecumenical Creeds (EC) | Apostles', Nicene, Chalcedon, Athanasian (`Ath 1`–`Ath 44`) | 9 | 10 | 11 KB | 0.23 MB |
| Augsburg Confession (AC) | Part First, 22 articles (the 22nd, untitled, is its close, as the 1531 Latin numbers it); Part Second, 7 (`II.1`–`II.7`); the Conclusion | 4 | 71 | 32 KB | 0.32 MB |
| Luther's Small Catechism (LSC) | 5 parts, 24 sections (`I.1`, `II.3`, `IV.2`), 43 questions | 8 | 19 | 10 KB | 0.23 MB |
| Scots Confession (SCF) | 25 articles, in its own Scots | 177 (52 written as references) | 43 | 23 KB | 0.27 MB |
| Second Helvetic Confession (2HC) | 30 chapters | 10 | 81 | 65 KB | 0.49 MB |
| Methodist Articles of Religion (MA) | 25 articles | 1 | 7 | 8 KB | 0.20 MB |
| New Hampshire Confession (NHC) | 18 articles | 97 | 7 | 9 KB | 0.22 MB |

- `scan-words`: PASS for all eleven (2, 18, 4, 0, 4, 7, 0, 30, 26, 1 and 1 words, each read). `proof-quotes` has nothing to check in them (no proof texts printed in full; the Small Catechism quotes Scripture in its answers).
- The Canons in this English have no Rejection of Errors; Schaff gives those only in the Latin, which goes with the volume.

## The Text Creation Partnership's transcriptions (EEBO-TCP, 2026-12-27)

- The TCP's TEI transcriptions of early printed books, each in its own repository, `github.com/textcreationpartnership/<id>`, under CC0 (Phase II: "has waived all copyright and related or neighboring rights to this keyboarded and encoded edition … CC0 1.0 Public Domain Dedication"; Phase I: "available for reuse, according to the terms of Creative Commons 0 1.0 Universal"). The importer refuses a file whose header has neither wording or whose `idno` isn't the document's. Each file is downloaded at a pinned commit into `data/sources/tcp/<id>/<id>.xml`, the commit in `COMMIT` beside it; the catalogue (`Texts/TCP.csv`) in `data/sources/tcp/catalogue/`.

| Document | TCP id (commit) | What it is | Checked against |
|---|---|---|---|
| Second London Baptist Confession (`second-london-1677`, LBCF) | A34255 (`327b766aed8c`) | *A Confession of Faith put forth by the Elders and Brethren…*, London 1677 (Wing C5794): To the Reader, 32 chapters with proofs in the margin, the Appendix on baptism | the printing of 1688 in Underhill, *Confessions of Faith … of the Baptist Churches of England* (1854), IA `confessionsoffai00unde`, `confessionsfaith00undeuoft` |
| First London Baptist Confession (`first-london-1646`, FLBC) | A80328 (`671cd45f5f86`) | the second impression, corrected and enlarged, 1646 (Wing C5780): dedication to Parliament, preface, 52 articles with proofs in the margin, the Conclusion | Underhill's reprint of 1646 (modern spelling; proofs bracketed into the text) |
| Savoy Declaration (`savoy`, SD) | A89790 (`4d036bbcccbd`) | *A Declaration of the Faith and Order…*, London: for D. L., 1659 (Thomason): the Preface, the Declaration's 32 chapters, the Platform's 30 paragraphs | John Field's printing of 1659 (A52591, `8f2411539f38`; some leaves wanting) and the printing of 1688 (A52593, `8e411728bc68`; no Preface), each keyed separately |

```
T=data/sources/tcp; O=data/out/confessions
./target/release/sheaf import tcp $T/A34255/A34255.xml --document second-london-1677 -o $O/second-london-1677.sheaf --id org.textcreationpartnership.second-london-1677 --abbrev LBCF --revision $(cat $T/A34255/COMMIT)
./target/release/sheaf import tcp $T/A80328/A80328.xml --document first-london-1646 -o $O/first-london-1646.sheaf --id org.textcreationpartnership.first-london-1646 --abbrev FLBC --revision $(cat $T/A80328/COMMIT)
./target/release/sheaf import tcp $T/A89790/A89790.xml --document savoy -o $O/savoy.sheaf --id org.textcreationpartnership.savoy --abbrev SD --revision $(cat $T/A89790/COMMIT)
U="data/sources/ia-baptist/confessionsoffai00unde.txt data/sources/ia-baptist/confessionsfaith00undeuoft.txt"
./target/release/sheaf-conformance scan-words $O/second-london-1677.sheaf 263 $U
./target/release/sheaf-conformance scan-words $O/first-london-1646.sheaf 310 $U
# the other Savoy keyings as plain text: tags out, long s as s, line-end hyphens joined
for id in A52591 A52593; do python3 -I -c '
import re, sys
t = open(sys.argv[1], encoding="utf-8").read(); t = t[t.index("<text"):]
t = re.sub(r"<gap[^>]*>\s*<desc>([^<]*)</desc>\s*</gap>", lambda m: "•" if m.group(1) == "•" else "〈…〉", t)
t = re.sub(r"<g ref=\"char:EOLhyphen\"/>(\s|<pb[^>]*/>|<lb[^>]*/>)*", "", t)
t = re.sub(r"<[^>]+>", " ", t).replace("ſ", "s").replace("&amp;", "&")
print(" ".join(t.split()))' $T/$id/$id.xml > /tmp/savoy-$id.txt; done
./target/release/sheaf-conformance scan-words $O/savoy.sheaf 127 /tmp/savoy-A52591.txt /tmp/savoy-A52593.txt
```

- The reader (`tcp` module) is strict as the Schaff one is: an element, attribute, division type, glyph or kind of gap it doesn't know fails the import. The text is kept as printed, in its own spelling: the long s as s (counted), words broken at a line's end joined, the printer's `❧` kept, a letter the transcribers couldn't read as `•`, a word as `〈…〉`, a mark they couldn't name as `▪`, Greek or Hebrew they left out as `〈in Greek or Hebrew〉`. Printed page numbers are page marks (SPEC §12.2); pages printed without a number are counted and left out (the 1646 numbers none). Margin notes are footnotes on the word before them. Headings in capitals become sentence-case titles in the contents (`TO THE Judicious and Impartial READER` → `To the judicious and impartial reader`); the text keeps them as printed.
- Proofs in the margin: a note is kept as printed where prose reading (`sheaf_refs::prose`) reads every number in it. That reader now knows the old printers' form, `Rom. 1. 19, 20. &c. ch. 2. 14. Psal. 19. 1.` (chapter and verse with a full stop, `and`/`&`/`ch.` for a new chapter, a number before a book's name being that book's, `Iohn`/`Ier.` as John/Jeremiah). A note it doesn't read whole is read again through the margins' own conventions (`margin_reading`: `Job, 22. 2` → `Job. 22. 2`, `Mat. 15. 9:`, `4 6` for `4, 6`, `v.` for the verse), and if that reads every number it is written out as references (`Romans 1:19–21, 23; 2:14–15`), checked to read back as the same verses. The rest are in `READINGS`: each note as printed with its references, looked up in the witness; where the print names a verse that exists it is kept, the witness followed only where a letter is unread or the verse doesn't exist (the 1646's `Iohn 27. 19` → John 17:19, `Mar 18. 19` → Matthew 28:19); misprints in the book itself (the 1677's `Act. 12. 29. 30.`, in 1688 too) are kept as printed, unlinked. Notes in words (three or more words of four letters or more) are the book's own notes, kept as printed.
- Transcription slips are mended only from the witness (`TEXT`, each matching exactly once): letters misread (`boly`, `Sabhath`, `to sweat` for `to swear`, `deceitsulness`, `Aqraham`), words run together (`withthee`, `exercisesof`), spaces typed for letters the transcribers couldn't make out (`fi st`, `Excommun cation`), and `•`/`▪` the witness prints (`Chur•hes`, `wo•ld▪`). Where no other keying has the page (Field's copy wants leaves of the Savoy Preface; Underhill leaves out the 1646's dedication), a left-out letter is put back only where the word can't be another (`est blish`, `d squisition`; `SENSE`, counted apart). The witnesses' own spellings are never followed (`honour`, `dayes`, `perswaded`, `superrogate` and the 1646's spelling throughout are kept).
- `scan-words` against the witness is the independent check of the transcription. Every word it lists was read; the limits are those cases. Most are the witness's other spelling: Underhill modernises (`perswaded` → `persuaded`, `vertue`, `publick`, `baptised`, `priviledge`), and the two other Savoy printings spell their own way (`minde`, `onely`, `Governors`). The rest: words joined at a line's end that a witness prints with a hyphen (`coworking`, `fellowmembers`), names and abbreviations (`Parl.`, `Min. of the Pr. of Lon.`), the title pages and pages no witness has (the 1646's dedication and preface, the end of the Platform in Field's copy), and what is left unmended: Savoy's `their tlse, Kinds` (probably `use`; no witness has the page), `th• Psalm` (Field has `that`, longer than the gap) and five `▪` where Field prints no mark; the 1646's `Hussites•` and `Acts … & 18. •` (Underhill: `xviii.` alone).
- Changes to prose reading are checked against everything it reads: the eleven Schaff files, the Westminster Standards and the Heidelberg rebuilt identical, every table compared; the 36 library books gained 22 links (`Acts x. 43; xiii. 38`, `Cant. iv. 9; vi. 10; vii. 5, 7`), each read, and lost none.

### Result (2026-12-27)

| | Parts | Notes | Printed pages | Pack | Installed |
|---|---|---|---|---|---|
| Second London Baptist Confession, 1677 (LBCF) | 32 chapters (`10`, paragraphs `10.1`), the Appendix | 496 (495 proofs: 394 as printed, 99 written as references, 2 misprints kept as printed) | 142 | 52 KB | 0.44 MB |
| First London Baptist Confession, 1646 (FLBC) | 52 articles, the Conclusion | 190 (159 proofs: 127 as printed, 32 written as references) | none printed | 24 KB | 0.28 MB |
| Savoy Declaration (SD) | 32 chapters (`20`, `20.1`; a chapter's first paragraph, unnumbered, is `.1`), the Platform's 30 paragraphs (`P.3`) | 17 | 26 | 48 KB | 0.41 MB |

- Mended: 18 slips in the 1677, 5 in the 1646 (and 1 letter put back), 92 in Savoy (and 9). `scan-words`: PASS (263, 310 and 127 words, each read). `proof-quotes` has nothing to check (no proof texts printed in full).

## The Book of Concord (bookofconcord.org, the Triglot's English, 2026-12-28)

- The text is bookofconcord.org's edition of the English of the *Triglot Concordia* (1921; F. Bente and W. H. T. Dau; public domain, and the site says "These texts are in the public domain and may be freely copied"). Every page in the site's `sitemap.xml` was downloaded on 2026-12-28 into `data/sources/bookofconcord-org/pages/<path>/index.html` (the time in `FETCHED`). Concordia Publishing House's later translations are copyrighted and never used.
- It is checked against the 1921 printing: the Internet Archive's scans `concordiatriglot00unse` and `concordiatriglot0000facu` (their OCR in `data/sources/ia-triglot/`), and for the Greek and Hebrew the page images of the first (`data/sources/ia-triglot-pages/`, fetched with the scan's `page_numbers.json` and `hocr_pageindex.json.gz`; a hit in the search text at index *k* is image `n`*k−1*).

```sh
./target/release/sheaf import boc data/sources/bookofconcord-org/pages -o data/out/confessions/boc.sheaf --id org.bookofconcord.triglot --abbrev BOC --revision 2026-12-28
./target/release/sheaf-conformance scan-words data/out/confessions/boc.sheaf 14 data/sources/ia-triglot/concordiatriglot00unse.txt data/sources/ia-triglot/concordiatriglot0000facu.txt
```

- One resource, the documents in the Triglot's order (the title page, the Preface, the three creeds, Augsburg, the Apology, Smalcald and the Treatise, the two catechisms, the Formula's Epitome and Solid Declaration, the Catalog of Testimonies), each cited by its usual short name before the Triglot's margin numbers: `BOC AC 4.2`, `Ap 4b.12` (Article IV's second part, as the Triglot numbers it), `Ap 7/8.1` (articles printed as one), `SA 3.3.1`, `Tr 60`, `Tr Signatures 5`, `SC 4.3`, `SC Appendix 1.5`, `LC 1.50`, `LC Short Preface 2.5` (the print numbers it again from 1 at the list of the chief parts), `Ep RN 5`, `SD 7.35`, `Cat 147`, `Preface 3`. 4000 numbers, each label checked to be given once.
- The reader is strict: every element, class and entity of the pages is named, and one not known fails the import.
- What the site changed is put back as printed, from the scans; every table entry must match (`TEXT` exactly once, `GREEK` as many times as it says), or the import fails:
  - the parts' headings and titles (`PARTS`, 131 worded as printed) and headings within them (`HEADINGS`: 43 reworded, 19 the site added or repeats left out);
  - 75 words (`TEXT`): the site's slips (`censur`, `sufflcient`, `terrifled`, `crucfied`, `reconcile d`, `for give`), its modernisings (`practice`/`practise`, `spoke`/`spake`, `hungered`/`hungred`, `thoroughly`/`throughly`, `uncreated`/`uncreate`, `fullness`/`fulness` throughout), wrong words (`even sweating` for `swearing`, `unto He` for `Me`, `Desciptio`, `Eugubium` and `Wendal` for the print's `Hugubium` and `Wendel`), a title it translated (Pertinax's *De Iure Immunitatis, l. Semper*), and references it ran into the text (`the GospelMatt 5:24ff, …`);
  - the Greek and Hebrew (`GREEK` and `TEXT`): written in the codes of a Greek font (`latreiva`, `duvo fuvsei" ajkoinwnhvtou"`), transliterated (`asham`, `midzbeah`, `logike latreia`) or lost (`((greek))`, eight passages, among them Demosthenes, Pertinax's rescript and two sentences of the Greek liturgy), each read from the page image: 33 Greek passages and 3 Hebrew words (set upright, as printed; the site italicises them), with their language marked;
  - the Small Catechism's numbers, which the site gives otherwise, from the print (`SC_NUMBERS`), and its questions as printed (`What does this mean? — Answer.`).
- Kept as the site has them, and said so in the licence notes: its Scripture references in chapter and verse (`Rom. 5:1`, printed `Rom. 5, 1`), with the book it names or the verse it corrects, its punctuation, and its spelling of compounds (`today`, `anyone`, `Godfearing`, printed `to-day`, `any one`, `God-fearing`); its corrections of the print's own misprints (`Curii`, `unkown`). Left out: what it added (`LEAVE_OUT`: its editors' notes, a modern translation of the Christian Questions, a note on another edition, Project Wittenberg's credit), its subtitles, and its links between pages. The Saxon Visitation Articles (1592), which the Triglot prints after the Catalog, are not on the site and not here.
- `scan-words`: each English word that neither scan's OCR has, read case by case. It found 9 slips mended above (`Lueneberg`, `fulfill`, `sharers`, `paradoxes`, `Adelp.` …) and a subtitle the site added; 14 are left, all read: the site's compounds (`anyone` ×2, `today` ×2, `godfearing`, `faintheartedness`, `carrion pit`, `bread basket`, `beer cellars`, `weather witch`, `matres-familiae`), its correction `Curii`, and two words the OCR breaks (`will-o’-the-wisps`, `allure-ments` across a page).

### Result (2026-12-28)

| | Parts | Margin numbers | References linked | Pack | Installed |
|---|---|---|---|---|---|
| The Book of Concord, Triglot English (BOC) | 143 sections: 11 documents and their articles, parts and chief parts | 4000 | 1411 | 0.48 MB | 2.81 MB |

- `scan-words`: PASS (14 words, each read). `proof-quotes` has nothing to check (no proofs printed apart from the text).

## The Fourfold Gospel (CCEL ThML, a book, 2026-12-28)

- *The Fourfold Gospel; or, A Harmony of the Four Gospels* by J. W. McGarvey and Philip Y. Pendleton (Cincinnati: Standard Publishing, 1914), from CCEL's ThML (`https://www.ccel.org/ccel/m/mcgarvey/gospels.xml`, sha256 `7fadd2e48ab2…`, in `data/sources/ccel-mcgarvey/`), itself from Ernie Stefanik's electronic edition (1997–98), which he put in the public domain. It is a book (SPEC §14), not a commentary: its sections are harmony sections that cover several parallel passages each, and the comments are set into the Scripture text in brackets.
- CrossWire's TFG module is not used: it is Stefanik's earlier Online Bible arrangement, with the spelling changed and the notes re-sorted by Gospel.
- It is checked against two scans of the 1914 printing: the Internet Archive's `fourfoldgospelor0000jwmc_m2n6` and `fourfoldgospelor0000unse` (their OCR in `data/sources/ia-fourfold/` and `ia-fourfold2/`, different copies read by the same OCR engine), and a page image for the ligatures. Stefanik's apparatus (`FFG000F.HTM`, in `data/sources/ccel-mcgarvey-ffg/`) lists the printing's misprints he corrected (173, mostly Scripture references).

```sh
./target/release/sheaf import thml-book data/sources/ccel-mcgarvey/gospels.xml -o data/out/books/ffg.sheaf --id org.ccel.mcgarvey.gospels \
    --title "The Fourfold Gospel" --abbrev FFG --author "J. W. McGarvey" --author "Philip Y. Pendleton" \
    --published "Cincinnati: The Standard Publishing Company, 1914" --source https://ccel.org/ccel/m/mcgarvey/gospels.xml --revision 7fadd2e48ab2 \
    --license LicenseRef-public-domain --license-notes "$(cat data/out/books/ffg.license-notes.txt)" --permitted-uses display,redistribute,modify,commercial,ai-ingest \
    --corrections mappings/ccel-mcgarvey-gospels.tsv
./target/release/sheaf-conformance scan-words data/out/books/ffg.sheaf 330 data/sources/ia-fourfold/*.txt data/sources/ia-fourfold2/*.txt
```

- The transcription differs from the printing far more than its editor says: words dropped and added, the King James wording in place of the American Standard's that the book prints (`to be taxed` for `to enroll himself`, `raiment was` for `garments became`, `There was a man` for `There came a man`), British spellings the book doesn't use, words repeated before and after a comment, and slips (`In his was life`, `peopple`, `necause`, `far more conclusive` for `far from conclusive`). The text was collated word by word with both scans' OCR (chunks aligned by three-word runs). Every difference both scans share against the transcription, with three agreeing words on each side, was sorted and read, and the real ones became rows of `mappings/ccel-mcgarvey-gospels.tsv`: 1,210 places in all (the collation run three times over the mended text, the third finding two more, and `scan-words` nine). Rows with a page are checked by the importer to match exactly once on that printed page.
- Left as CCEL has them: Stefanik's corrections of the printing's misprints (his apparatus); the æ of the comments (the printing sets `Judæa`, `Cæsar` in the comments and `Judaea` in its bold Scripture type; the OCR reads the ligature as `e` or `z`); Scripture references where the scans differ only in numerals (the OCR's misreadings, `Ixiii` for `lxiii`, or Stefanik's corrections); the Gospels' small source letters, which the OCR drops; and, where the scans' readings weren't certain, the transcription. Left out: CCEL's line "[This text is in the public domain.]" and its portrait, which the printing doesn't have; the title page as printed (`The Fourfold Gospel`, `A Harmony of the Four Gospels`, `comments interjected`).
- `scan-words`: 327 words no scan has, read: 266 hold `æ`; the rest are Greek words (`naos`, `pneuma`, `epitropos`), words the OCR breaks or misreads (`conserva tive`, `piactitioners`, `hzevon`), and the printing's own forms the transcription keeps (`architectural`, printed `architectual`).

### Result (2026-12-28)

| | Sections | Printed pages | References linked | Mended from the printing | Pack | Installed |
|---|---|---|---|---|---|---|
| The Fourfold Gospel (FFG) | 202 | 752 | 2,377 (from 1,985 tagged and 424 found in the text) | 1,210 | 0.51 MB | 2.68 MB |

- Four tagged references are left without a link: two verse numbers CCEL took for John (`John. 61`), 1 Maccabees and Pliny's letters.

## McGarvey on Acts (CCEL ThML, a commentary, 2026-12-28)

- J. W. McGarvey, *A Commentary on Acts of Apostles, with a Revised Version of the Text* (Lexington, Ky.: Transylvania Printing and Publishing Co., 1872, the seventh edition; first published Cincinnati, 1863), from CCEL's ThML (`https://ccel.org/ccel/m/mcgarvey/acts.xml`, sha256 `422742bfe657…`, in `data/sources/ccel-mcgarvey-acts/`), itself from Ernie Stefanik's electronic edition (1997–98) of the seventh edition, which he put in the public domain. Stefanik's original pages (`data/sources/ccel-mcgarvey-oca/`) have no apparatus.
- It is read as a book (`thml-book`) and cut into a commentary (`--commentary-on Acts`, `verse_paras`): each chapter is the section titled `Acts <roman>`, and each paragraph opening with verse numbers (`III. 1–10.`, `11.`, `19, 20.`) begins an entry at those verses. The chapters must come in order, the first marker must carry its chapter's numeral and no later one may, verses must not go back, only headings may come before the first verses, and every chapter of the book must be there, or the import fails. The introduction is an entry without a passage.
- Scans at the Internet Archive of two printings from the same plates (their pages break at the same words as the 1872): `commentaryonacts00mcga` (Cincinnati, 1863) and `commentaryonacts0000jwmc` (St. Louis, 1887), their OCR and page images each in its own folder (`data/sources/ia-commentaryonacts00mcga/`, `ia-commentaryonacts0000jwmc/`).

```sh
./target/release/sheaf import thml-book data/sources/ccel-mcgarvey-acts/acts.xml -o data/out/commentaries/mcgarvey-acts.sheaf --id org.ccel.mcgarvey.acts \
    --title "A Commentary on Acts of Apostles" --abbrev McGarvey --author "J. W. McGarvey" \
    --published "Lexington, Ky.: Transylvania Printing and Publishing Co., 1872 (seventh edition)" --source https://ccel.org/ccel/m/mcgarvey/acts.xml --revision 422742bfe657 \
    --license LicenseRef-public-domain --license-notes "$(cat data/out/commentaries/mcgarvey-acts.license-notes.txt)" \
    --permitted-uses display,redistribute,modify,commercial,ai-ingest --skip iii --commentary-on Acts --corrections mappings/ccel-mcgarvey-acts.tsv
./target/release/sheaf-conformance scan-words data/out/commentaries/mcgarvey-acts.sheaf 82 data/sources/ia-commentaryonacts00mcga/*.txt data/sources/ia-commentaryonacts0000jwmc/*.txt
```

- The text was collated word by word with both scans' OCR, as for the Fourfold Gospel (chunks aligned by three-word runs, the running heads and the footnotes left out of the alignment); every difference both scans share against the transcription, with three agreeing words on each side, was sorted and read. 491 became rows of `mappings/ccel-mcgarvey-acts.tsv`: words dropped, added and changed (`This scene occurred just at that period` for `The scene occurred just at the period`, `the Christ should suffer`), slips (`had peach throughout`, `to the the advent`), joined words and the printing's own spellings (`hight`, `subtile`, `Lybia`, `quarternion`, `incontestible`, `any thing`, `intrusted`, `worshiped`). The collation was run again over the mended text until it found nothing new.
- The Greek: the printing sets it in Greek type; the transcription writes it in Latin letters (`<span lang="semitica"><i>metanoia</i></span>`, 92 places), which the importer refuses. Each was cropped from the page images (located by the words around it in the OCR's coordinates) and read, and is written back in Greek as printed, accents and breathings included, and its slips too (`δεισεδαιμονεστίρους`, `καταβάινω`): 91 rows (one covers two). The scans are 2,095 pixels high at most, so a few marks are the best reading the images allow (`εἰς ἄφεσιν ἁμαρτιων`, `καταβάινω`, `ὅσοι ἦσαν τεταγμένοι`, `ἔταξαν ἑαυτους`, `ἔταξαν`, `ἀγνίζω`, `πυλωνας`). In the text they carry the `lang` layer (`grc`, 84 places); 7 are in footnotes, which are plain text: their letters are kept, their language isn't marked (the report counts them).
- Kept: Stefanik's corrections of the printing's misprints (verse numbers printed `(21)` for 26, `36-43.` before `43.`, James quoted `without faith is dead`, letters dropped: `anwer`, `statetement`); punctuation outside the Greek as transcribed; references as transcribed (`iii. 17`, where the printing has `iii: 17`); CCEL's `Acts I` heading at each chapter (the printing has `CHAPTER I.`); Acts 9:19 in two entries, as printed (`17-19.` and `19-22.`). Left out: "About the Electronic Edition" (`--skip iii`, with its editor's address) and CCEL's indexes. CCEL marks each chapter's first page again at its heading: the repeat is left out (25).
- `scan-words`: 82 words no scan has, read: 72 hold `æ` (`Cæsar`, `Cæsarea`, `Irenæus`, `Ægean`, `Æneas`, `Ænon`; the OCR reads the ligature otherwise), 5 the 1872 title page (`Transylvania Printing … Lexington, Ky.`, which the other printings don't have) and 5 the OCR misreads (`theologicum`, `uninflated`, `Candace`, `Cyrenian`, `blocked`). Greek words aren't counted (`lang`). PASS.

### Result (2026-12-28)

| | Entries | Printed pages | References linked | Mended from the printing | Pack | Installed |
|---|---|---|---|---|---|---|
| McGarvey on Acts (McGarvey) | 386: 384 at verses (all of Acts), the introduction and the title page | 294 | 88 in the text (60 tagged, 28 found); 493 tagged in the footnotes, plain text there (readers find them as in prose) | 491, and the Greek in 91 places | 0.30 MB | 1.97 MB |

## The Life and Times of Jesus the Messiah (CCEL ThML, a book, 2026-12-29)

- Alfred Edersheim, *The Life and Times of Jesus the Messiah* (London: Longmans, Green, 1883; the revised text of the third and later editions, with the prefaces to the first and to the second and third editions), from CCEL's ThML (`https://ccel.org/ccel/edersheim/lifetimes.xml`, sha256 `aa20f33d57f0…`, in `data/sources/ccel-edersheim-lifetimes/`, DC.Rights "Public Domain"; its printed source is given as Eerdmans, 1953). Its seven pictures (among them the family trees of Appendix VI) are CCEL's files beside it (`files/`). Its status says "Hebrew text has not been entered": 537 places read `{hebrew}`, and the Greek lost letters to `ͺ` in 522 spans.
- Scans at the Internet Archive of two printings from the same typesetting (the same pages): the New American Edition (New York: E. R. Herrick, undated; its preface is dated March 1886), `lifetimesofjesus01eder` and `lifetimesofjesus02eder` (OCR, `djvu.xml` with word positions and page images, each volume in its own folder), and the eighth edition, revised (New York: Longmans, Green, 1899), `lifetimesofjesus01ederuoft` and `lifetimesofjesus02ederuoft` (OCR; single page images fetched as needed into `data/sources/ia-uoft-pages/`).

```sh
./target/release/sheaf import thml-book data/sources/ccel-edersheim-lifetimes/lifetimes.xml -o data/out/books/ltjm.sheaf --id org.ccel.edersheim.lifetimes \
    --title "The Life and Times of Jesus the Messiah" --abbrev LTJM --author "Alfred Edersheim" \
    --published "London: Longmans, Green, 1883; third and later editions" --source https://ccel.org/ccel/edersheim/lifetimes.xml --revision aa20f33d57f0 \
    --license LicenseRef-public-domain --license-notes "$(cat data/out/books/ltjm.license-notes.txt)" \
    --permitted-uses display,redistribute,modify,commercial,ai-ingest --pictures data/sources/ccel-edersheim-lifetimes --corrections mappings/ccel-edersheim-lifetimes.tsv
./target/release/sheaf-conformance scan-words data/out/books/ltjm.sheaf 1110 data/sources/ia-lifetimesofjesus0{1,2}eder/djvu.txt data/sources/ia-lifetimesofjesus0{1,2}ederuoft/djvu.txt
```

- The Hebrew and Greek (1,025 rows of `mappings/ccel-edersheim-lifetimes.tsv`, 1,049 places). Each place was found on its page by the words around it in the OCR's coordinates, cropped from the page image (2126×3364) and read; where the crop was doubtful, the same page of the 1899 printing was read too. The Hebrew is written as printed, right to left, with geresh and gershayim as printed and the printing's slips kept (`פייטרם` for `פייטרס`, `קמנים` for `קטנים`); vowel points are given only where the scan shows them clearly. 109 readings stay uncertain in a letter or a point (most of them points too small to read, a few letters that the two printings both leave open, such as ד or ר); none is missing. One note with a Hebrew mnemonic (Book IV, ch. viii) isn't in the 1899 printing, so it rests on the earlier scan alone. The Greek is put back with its accents and breathings (`ἐν ἀληθείᾳ`), keeping the printing's own forms (`γερουσσία`, `ἀντγίον` for `ἀντλίον`). Hebrew is marked `lang="he"` (`heb`), Aramaic included, as CCEL has no way to tell them apart; in footnotes the marks go in the note (SPEC §12.3). Two letters with macrons CCEL lost (`Eugenēs`) are put back.
- The English (1,178 rows). The text was collated word by word with both scans' OCR, the body and the footnotes separately (the printing sets its notes at the foot of the page in two columns, CCEL sets them in the text), in chunks aligned by three-word runs; every difference both scans share against the transcription, with three agreeing words on each side, was sorted and read, and the collation was run again over the mended text twice. Words no scan has (`scan-words`) whose nearest word in the scans is a dictionary word were read too. Among them: words dropped, added and changed (`the modern men` for `the moderate men`, `the Parade` for `the Parable`, `soul` for `soil`, `moral sin` for `mortal sin`, `inward direction` for `inward application`, `be study` for `be a study`), slips (`Monothsiem`, `Jerasulem`, `witht`, `Aristole`, `ribric`), words run together (`thevineyard`, `foreknowledgeand`), the printing's British spellings (`fulfilment`, `judgment`, `organisation`, `defence`), and references with their links: `Ps. 1xxvi. 8` (linked to Psalm 1) is `Ps. lxxvi. 8`, `Ps. xlvii. 13` is `xlviii. 13` (Psalm 47 has 9 verses), `Zech. xi. 9` is `ix. 9`, `Deut. vii. 13` is `Dan. vii. 13`, and `Jer. vii. 2`, tagged as Jeremiah, is `Jer. Ber. vii. 2`, the Jerusalem Talmud (no link). Beside a Hebrew quotation read from the page, `Yoma vii. 6` is `Yoma viii. 6`. Two words the OCR reads otherwise are kept: `Bem.` (Bemidbar, the OCR's `Bern.`) and `Mal.`/`Macc.` (`mai`, `mace`).
- Left as CCEL has them: punctuation, where the scans' OCR isn't reliable; the margin notes (`Comp.`, `Jer.`, numbers), which CCEL sets as footnotes; CCEL's generated indexes (`xiv`); and references where the scans differ only in numerals (the OCR reads `l` as `i`, `lx` as `ix`). CCEL marks printed pages only at the chapters (125).
- Tagged references without a link: 116, of which 85 are to the Apocrypha (not in the KJV); the rest are CCEL's own slips (`Rev. 2.34`, `Phil. 100`) and Hebrew verse numbers (`Mal. 3.23`, `Deut. 28.69`). They stay unlinked, reported by the importer.
- `scan-words`: 1,110 words no scan has: 636 hold `æ` or `œ` (`Judæa`, `Peræa`, `Cæsarea`; the OCR reads the ligature otherwise), 80 are words the OCR reads as other words, and the rest are mostly German, Latin and Rabbinic titles and names in the List of Authorities and the notes, where the OCR drops umlauts and breaks words (`Proselytentaufe`, `Zeitgeschichte`, `Talmudis`). PASS.

### Result (2026-12-29)

| | Sections | Printed pages | References linked | Mended from the printing | Pack | Installed |
|---|---|---|---|---|---|---|
| The Life and Times of Jesus the Messiah (LTJM) | 129 | 125 (CCEL marks only the chapters' first pages) | 1,365 in the text (from 4,017 tagged and 170 found) and 2,983 in the footnotes | 2,203 rows: the Hebrew and Greek in 1,049 places and 1,178 in the English | 1.57 MB | 6.40 MB |

## Poole's *Annotations upon the Holy Bible* (EEBO-TCP, a commentary, 2026-12-29)

The Text Creation Partnership's two volumes, A55363 (1683) and A55368 (1685), CC0. Each paragraph is checked against a KJV (every verse must read like itself more than like any other verse of its chapter), and the import fails on any problem.

```
T=data/sources/tcp
./target/release/sheaf import poole $T/A55363/A55363.xml $T/A55368/A55368.xml -o data/out/commentaries/poole.sheaf \
  --id <your id> --revision $(cat $T/A55363/COMMIT) --revision $(cat $T/A55368/COMMIT) \
  --kjv data/out/library/kjv.sheaf --corrections mappings/tcp-poole-annotations.tsv
S=data/sources
./target/release/sheaf-conformance scan-words data/out/commentaries/poole.sheaf 59791 \
  $S/ia-poole-1683/djvu.txt $S/ia-poole-1685/djvu.txt $S/ia-poole-1688_1/djvu.txt $S/ia-poole-1688_2/djvu.txt \
  $S/ia-poole-1696/djvu.txt $S/ia-poole-1696_1/djvu.txt $S/ia-poole-1696_2/djvu.txt $S/ia-poole-1700/djvu.txt \
  $S/ia-poole-1700_1/djvu.txt $S/ia-poole-1700_1_0/djvu.txt $S/ia-poole-1700_2/djvu.txt $S/ia-poole-1861-v1/v1_djvu.txt
```

The scans are the Internet Archive's OCR of other copies and printings (1683, 1685, 1688, 1696, 1700, and the 1861 edition's first volume). `--dump` writes each entry's text as read; the corrections were made from it by collating the scans: a gap is filled where at least two scans agree on it, with two words of the transcription agreeing on each side, and no other reading has as many.

| | |
|---|---|
| entries | 31,310 (31,273 KJV verses; book and chapter arguments, psalm titles, prefaces and title pages) |
| annotations | 58,625, each with its letter and the verse's words it explains |
| notes in the margin (the KJV's) | 20,931, footnotes |
| references linked | 86,818 in the annotations, 13,088 in the margin's notes |
| paragraphs placed by their text, not their number | 22 (the transcription's or the printer's numbers), and Psalm 45, headed PSAL. LXV. |
| gaps filled from the scans | 4,922 corrections (5,258 gaps) |
| still unread | 7,555 words (〈…〉; 5,951 of them in the margin's notes, mostly references), 9,078 letters (•) and 5,046 runs of letters (•…), 202 paragraphs of the margin, 1,002 words of Greek and Hebrew; 5,863 marks the transcribers couldn't name (▪) |
| missing from the transcription | Leviticus 10:12–11:24 (pages missing from the scan), Josh 6:27, 2 Chr 27:4, Ezek 23:27, Matt 27:38 |
| scan-words | 59,791 of 4.5 million words not in the scans' OCR (mostly the OCR's: the long s read as f and the like); the baseline |
| pack / installed | 7.62 MB / 67.1 MB |

Not yet: the 1,002 words in Greek and Hebrew the transcribers left out (〈in Greek or Hebrew〉), and the gaps no two scans agree on, which need the page images.

## Trapp's commentaries (EEBO-TCP, a commentary, 2026-12-29)

John Trapp's commentaries as first printed, the Text Creation Partnership's seven transcriptions (CC0), each downloaded into `data/sources/tcp/<id>/<id>.xml` with its commit in `COMMIT`. In Bible order: A94797 (the Pentateuch, 1649), A63066 (Ezra–Psalms, 1657), A63069 (Proverbs–Daniel, 1660), A63068 (the minor prophets, 1654, with the treatise *The Righteous Man's Recompence*), A63067 (Matthew–Luke, 1647), A94796 (John, 1646) and A63065 (the Epistles and Revelation, 1647, with *The Marrow of Many Good Authours*). Joshua to 2 Chronicles were first printed in the collected *Annotations* of 1662, and Acts (Thomason E.376[2]) isn't transcribed: neither is in the TCP. The two availability statements the TCP uses (Phase I's, and Phase II's CC0 dedication) are the only ones accepted.

```
T=data/sources/tcp
F=$(for t in A94797 A63066 A63069 A63068 A63067 A94796 A63065; do echo $T/$t/$t.xml; done)
R=$(for t in A94797 A63066 A63069 A63068 A63067 A94796 A63065; do echo --revision $(cat $T/$t/COMMIT); done)
./target/release/sheaf import trapp $F $R -o data/out/commentaries/trapp.sheaf --id <your id> \
  --kjv data/out/library/kjv.sheaf --verses mappings/tcp-trapp-verses.tsv
```

Each verse Trapp writes on is an entry, its notes as printed: the verse's words he quotes in bold with his bracket (`In the beginning]`), the verse number left out (the entry's passage says it), the margin's notes as footnotes, printed page numbers kept (SPEC §12.2), references linked. What comes before a chapter's first verse is an entry on the chapter, a book's title and argument on the book; the volumes' front matter and the two works bound in are entries without a passage. Every paragraph is checked against a KJV: a numbered paragraph stays at its number when the verse holds the words it quotes, goes to a verse that clearly holds them better, and a number that can't be right (past the chapter's end, or going back) is placed by its words; unnumbered paragraphs may go to a later verse, at most three on. Chapters numbered out of order in the printing or the transcription are placed by the words they quote. The seven paragraphs whose words don't decide it are in `mappings/tcp-trapp-verses.tsv`, each with its reason. Every placement the importer makes is listed by `--contents` (a dry run); all 150 were read against the KJV. Any other problem fails the import.

| | |
|---|---|
| entries | 20,042 |
| paragraphs placed by their words, not their number | 150, among them 73 numbered as another verse, 48 unnumbered quoting a later verse, 8 numbered as no verse that could follow and 7 from the table; and 9 chapters misnumbered, and 55 unnumbered first paragraphs |
| notes in the margin | 21,487, footnotes |
| references linked | 66,895 in the notes, 7,444 in the margin's notes |
| printed page numbers | 5,054 |
| still unread | 18,208 words (〈…〉), 13,815 letters (•), 84 lines, 5,369 words of Greek and Hebrew (〈in Greek or Hebrew〉), 255 marks the transcribers couldn't name (▪) |
| missing from the transcriptions | Joshua–2 Chronicles and Acts (above); Exodus 38–39, which A94797 doesn't have |
| KJV verses with no entry | 4,116 (the books above, and verses Trapp passes over) |
| pack / installed | 6.07 MB / 43.4 MB |

Not yet: the gaps, which could be filled by collating other scans (the 1656 New Testament, the 1662 *Annotations*, the 1865 New Testament for Acts, at the Internet Archive), and a `scan-words` baseline.

## Books from the Text Creation Partnership (EEBO-TCP, books, 2026-12-30)

Twenty-four Puritan books as printed in the seventeenth century, from the Text Creation Partnership's transcriptions (CC0), each fetched by `tools/fetch-tcp.sh ID` (Barley's) into `data/sources/tcp/<id>/<id>.xml` with its commit in `COMMIT`. The first printing wherever the TCP has it; Owen's *Mortification* (1668; first 1656), *Indwelling Sin* (1675; first 1667) and *Glory of Christ* (1691; first 1684) are later printings, the only ones transcribed. Barley's `tools/library-books.sh` lists them (`tcp` lines) with their titles and authors.

```
T=data/sources/tcp/A53715
./target/release/sheaf import tcp-book $T/A53715.xml -o data/out/books/mortification.sheaf --id <your id> \
  --abbrev Mortification --title "Of the Mortification of Sin in Believers" --author "John Owen" --revision $(cat $T/COMMIT)
```

Each division of the transcription is a section, titled by its heading; one without a heading is titled by the TCP's name for it in the front and back matter (`Title page`, `To the reader`) and by its opening words in the body. Tables' and indexes' parts (the letters of an index, the books of a table of Scriptures) stay in them. Text is read as Trapp's is (the shared TEI reader, `Reader { book: true }`): in its own spelling (long s as s), words broken at a line's end joined, margin notes and notes between the lines as footnotes, printed page numbers kept, references linked; and, for books, strokes over a letter kept as printed (a combining macron, `me̅t`), tables kept as tables (Flavel's braces, with the rows a cell spans), the words on engraved title pages and portraits, texts set inside a paragraph (Owen's rules, a letter quoted) as paragraphs, dialogues in verse with their speakers, and the sermon numbers the transcribers mark in a contents list as headings. The header must give the TCP's CC0 dedication and the file's own id, and the imprint a year (the licence notes give it), or the import fails; so does any element, attribute or gap not known yet.

| | |
|---|---|
| books | Owen 7 (*Mortification*, *Temptation*, *Indwelling Sin*, *Communion*, *Glory of Christ*, *Spiritually Minded*, Psalm 130), Sibbes 4 (*Bruised Reed*, *Soul's Conflict*, *Bowels Opened*, *A Fountain Sealed*), Burroughs 3 (*Rare Jewel*, *Evil of Evils*, *Gospel Worship*), Flavel 6 (*A Saint Indeed*, *Divine Conduct*, *Fountain of Life*, *Method of Grace*, *A Token for Mourners*, *Husbandry Spiritualized*), Goodwin 4 (*Encouragements to Faith*, *Aggravation of Sin*, *Vanity of Thoughts*, *Return of Prayers*) |
| words | 2,197,000 in 1,671 sections |
| notes in the margin | 6,358, footnotes |
| printed page numbers | 7,384 |
| still unread | 927 words (〈…〉), about 5,000 letters (•) and 1,738 places of one or more letters (•…), 902 words of Greek and Hebrew (〈in Greek or Hebrew〉); pages missing from the scans the transcribers read: four in *Fountain of Life*, one in *Aggravation*, one or more in *Bowels Opened* |
| pack / installed | 4.15 MB / 25.1 MB |

Not yet: the gaps, which could be filled by collating other copies' scans as Poole's were (most in *Soul's Conflict*, *Bowels Opened*, *Divine Conduct* and *Fountain of Life*), and links for an index's lines that give only chapter and verse under a book's heading.

## CCEL books checked against scans (CCEL ThML, books, 2026-12-30)

Four of CCEL's books whose texts are modernised, retyped or read by OCR, each put back as printed by collating it word by word with the Internet Archive's scans (their OCR, each in its own folder `data/sources/ia-<id>/`). A change is taken where two or more scans agree against the transcription and none reads with it (three or more for *Systematic Theology*, whose scans come in pairs that share their OCR's slips). Left out: the OCR's splits and broken type, running heads, large first letters, the printing's own misprints that the transcription mends (doubled words, misspellings), and Scripture references, which keep CCEL's form (its links). The rows (`mappings/ccel-*.tsv`) are made by diffing the transcription against the mended copy, so no two overlap; a row's place is a printed page (`p.N`), a part's id, or another element's id (a paragraph, heading or note: the row's region is that element, to its own end tag). Each book's licence notes say which printing, what was undone and what was left.

```sh
./target/release/sheaf import thml-book data/sources/ccel-b2/john_cross-canticle/canticle.xml -o data/out/books/canticle.sheaf --id org.ccel.john_cross.canticle \
    --title "A Spiritual Canticle of the Soul and the Bridegroom Christ" --abbrev SpiritualCanticle --author "St. John of the Cross" \
    --published "London: Thomas Baker, 1909 (translated by David Lewis, with corrections and an introduction by Benedict Zimmerman)" \
    --source https://ccel.org/ccel/john_cross/canticle.xml --revision 8a6179f77510 --license LicenseRef-public-domain --license-notes "$(cat data/out/books/canticle.license-notes.txt)" \
    --permitted-uses display,redistribute,modify,commercial,ai-ingest --corrections mappings/ccel-john_cross-canticle.tsv
./target/release/sheaf import thml-book data/sources/ccel-b2/spurgeon-checkbook/checkbook.xml -o data/out/books/chequebook.sheaf --id org.ccel.spurgeon.checkbook \
    --title "The Cheque Book of the Bank of Faith" --abbrev ChequeBook --author "C. H. Spurgeon" \
    --published "London: Passmore & Alabaster, 1888; New York: A. C. Armstrong & Son, 1889" --source https://ccel.org/ccel/spurgeon/checkbook.xml --revision 1ccea86d9afe \
    --description "A promise of Scripture for each day of the year, with a short comment on it: Spurgeon's \"precious promises arranged for daily use, with brief experimental comments\"." \
    --license LicenseRef-public-domain --license-notes "$(cat data/out/books/chequebook.license-notes.txt)" --permitted-uses display,redistribute,modify,commercial,ai-ingest \
    --skip ii --corrections mappings/ccel-spurgeon-checkbook.tsv
./target/release/sheaf import thml-book data/sources/ccel-b2/finney-revivals/revivals.xml -o data/out/books/revivals.sheaf --id org.ccel.finney.revivals \
    --title "Lectures on Revivals of Religion" --abbrev FinneyRevivals --author "Charles G. Finney" --published "Oberlin: E. J. Goodrich, 1868; New York: Fleming H. Revell" \
    --source https://ccel.org/ccel/finney/revivals.xml --revision 71f8d0b30cb5 --license LicenseRef-public-domain --license-notes "$(cat data/out/books/revivals.license-notes.txt)" \
    --permitted-uses display,redistribute,modify,commercial,ai-ingest --skip iv --corrections mappings/ccel-finney-revivals.tsv
./target/release/sheaf import thml-book data/sources/ccel-b2/finney-theology/theology.xml -o data/out/books/theology.sheaf --id org.ccel.finney.theology \
    --title "Lectures on Systematic Theology" --abbrev FinneyTheology --author "Charles G. Finney" --published "Oberlin, Ohio: E. J. Goodrich, 1878 (edited by J. H. Fairchild)" \
    --source https://ccel.org/ccel/finney/theology.xml --revision bfcc322104b1 --license LicenseRef-public-domain --license-notes "$(cat data/out/books/theology.license-notes.txt)" \
    --permitted-uses display,redistribute,modify,commercial,ai-ingest --skip v --skip iv.lii --corrections mappings/ccel-finney-theology.tsv
./target/release/sheaf-conformance scan-words data/out/books/revivals.sheaf 30 data/sources/ia-lecturesonreviva00finn/*_djvu.txt data/sources/ia-lecturesonreviv00finn/*_djvu.txt data/sources/ia-bwb_S0-DRH-370/*_djvu.txt
```

| | CCEL's text | Printing put back | Scans | Rows | `scan-words` | Pack / file |
|---|---|---|---|---|---|---|
| John of the Cross, *A Spiritual Canticle* | Plantinga's modernisation (1995) of Lewis's translation | London, 1909 (Zimmerman's revision), its misprints mended from the 1919 reprint | `spiritualcanticl09john`, `spiritualcanticl00john`, `spiritualcanticl0000john` (1909), `aspiritualcantic00zimmuoft` (1919) | 1,187 | PASS, 7 (at most 7) | 0.11 / 0.67 MB |
| Spurgeon, *The Cheque Book of the Bank of Faith* | "Faith's Checkbook", modernised: American spelling, pronouns for God capitalised, phrases changed, a title added to each day | London 1888 / New York 1889; American Tract Society 1893 | `chequebookofbank00spur`, `thechequebookoft00purguoft`, `bwb_T2-CSF-335` | 2,112 | PASS, 14 (at most 30) | 0.15 / 0.77 MB |
| Finney, *Lectures on Revivals of Religion* | retyped, with words dropped, added and changed (`your converted husband` for `your unconverted husband`) | Goodrich 1868, Revell's reprint | `lecturesonreviva00finn`, `lecturesonreviv00finn`, `bwb_S0-DRH-370` | 218 | PASS, 9 (at most 30) | 0.30 / 1.45 MB |
| Finney, *Lectures on Systematic Theology* | from a 1946 reprint, read by OCR and left uncorrected (`be` for `he`, `arid`, `shiner` for `sinner`) | Goodrich 1878; title page put back | `lecturesonsystem00finn`, `_2` (1878), `_3`, `cu31924010376030` (Doran) | 112 | PASS, 11 (at most 30) | 0.42 / 2.30 MB |

- CCEL's description of the Cheque Book is of its modernised "Faith's Checkbook", so the book is given its own (`--description`).
- Left out: the reprinters' additions (the 1946 *Systematic Theology*'s "Publisher's Epilogue" and imprint, the Cheque Book's day titles), CCEL's indexes. The notes of *Revivals* and *Systematic Theology* were read against the scans one by one.
- Not taken from CCEL: Edwards's *Religious Affections* (a later edition, modernised, whose readings differ from the 1821 printing, which has edits of its own) and *Freedom of the Will* (Part IV stops at section VII: sections VIII–XIII, the conclusion, the preface and the notes are missing). Both come from the Evans-TCP's transcriptions of their first printings instead (Boston, 1746, N04635; Boston, 1754, N05663; CC0), read by `tcp-book` as the Puritans are (`tcp` lines in Barley's `tools/library-books.sh`): *Affections* has 1,050 words and 778 letters the transcribers couldn't read, *Freedom of the Will* 67 words; packs 0.29 and 0.20 MB.
- Held: Ryle's *Holiness* (CCEL's is James Clarke's 1952 reset, with changes; the only free scan is the 1887 edition, so no second reading to agree with) and *Expository Thoughts on Matthew* (no free scan).

## Maclaren's *Expositions of Holy Scripture* (Project Gutenberg, a commentary, 2026-12-28)

- Alexander Maclaren (1826–1910), *Expositions of Holy Scripture* (London: Hodder and Stoughton, 1904–10): Project Gutenberg's fifteen plain-text transcriptions (Distributed Proofreaders, 2004–08), downloaded into `data/sources/pg-maclaren/` as `pg<number>.txt`. In Bible order: 7069 (Genesis–Numbers), 8068 (Deuteronomy–2 Kings vii), 7883 (2 Kings viii–Ecclesiastes), 7925 (Psalms), 8069 (Isaiah, Jeremiah), 15836 (Ezekiel–Malachi, Matthew i–viii), 7351 (Matthew ix–xxviii), 8071 (Mark), 8200 (Luke), 8070 (John i–xiv), 8381 (John xv–xxi), 8397 (Acts), 13601 (Romans–2 Corinthians v), 21190 (2 Corinthians–1 Timothy) and 24674 (Ephesians, 1 and 2 Peter, 1 John). Gutenberg has no transcription of the volumes on 2 Timothy to Revelation. The revision is the first 12 hex digits of the sha256 of the files' `sha256sum` lines, in that order (`818586b5e4f1`).
- Scans at the Internet Archive, their OCR (`_djvu.txt`, and `_djvu.xml` for page images) each in its own folder of `data/sources/ia-maclaren/`: the Scranton (Hartford) set `expositionsofhol{11macl_0,31,41,51,61,71,81,111,121,141,161}macl`, the 1959 Eerdmans reprint `expositionsofhol{01macl_0,02,03macl_0,04…09,10macl_0,11macl_1}macl`, and Hodder and Stoughton's volumes (`expositionsofhol01macl`, `…03macl`, `…10macl`, `…14macl` and others).

```sh
S=data/sources/pg-maclaren
F=$(for n in 7069 8068 7883 7925 8069 15836 7351 8071 8200 8070 8381 8397 13601 21190 24674; do echo $S/pg$n.txt; done)
./target/release/sheaf import pg-sermons $F -o data/out/commentaries/maclaren.sheaf --id org.gutenberg.maclaren.expositions \
    --title "Maclaren's Expositions of Holy Scripture" --abbrev Maclaren --author "Alexander Maclaren" \
    --published "London: Hodder and Stoughton, 1904-1910" --source https://www.gutenberg.org/ebooks/7069 --revision 818586b5e4f1 \
    --license LicenseRef-public-domain --license-notes "$(cat data/out/commentaries/maclaren.license-notes.txt)" \
    --permitted-uses display,redistribute,modify,commercial,ai-ingest --corrections mappings/pg-maclaren-expositions.tsv \
    --headings mappings/pg-maclaren-expositions-headings.tsv --misprints mappings/pg-maclaren-expositions-misprints.tsv
./target/release/sheaf-conformance opening-texts data/out/library/kjv.sheaf data/out/commentaries/maclaren.sheaf 2
./target/release/sheaf-conformance scan-words data/out/commentaries/maclaren.sheaf 219 data/sources/ia-maclaren/*/*_djvu.txt
```

- Each file was collated word by word with the OCR of its printings (chunks aligned by three-word runs). For eleven files, two printings: every difference both share against the transcription, with three agreeing words on each side, was sorted (words, references, joined words, OCR junk) and read. For four files (8068, 8070, 8200, 13601) only one printing could be had; its differences are mostly OCR noise, so only those where the transcription's word appears in none of the eleven other files and the printing's is a common word were read. Rows that undo a transcriber's listed emendation (`immovable`, `recourse`) and the OCR's misreadings of the type (GOD in small capitals as `Gop`, c as e, E as H, 3 as 8, 5 as 6, an `a` dropped at a line's edge) were not taken; uncertain ones were read on the page images.
- Then the structure: every contents title must be found as a heading in order and every sermon must open with a text ending in its reference, or the import fails or reports it. That found the headings Gutenberg left out or joined to the text (`A CALL TO FAITH`, `SAUL`, `LOVE MAKES SUNS`), headings and contents misread (`OP`, `BENT`, `CUBE`, `FOB`, `GETHSEMANY`; 44 rows), and 53 opening texts' references misread (`GENESIS xxiv. 7` for xxxiv, `ISAIAH iii. 3` for lii, `JOHN xv. 14` for 1-4, `MATT. viii. 14` for 1-4, chapters without their full stop). Each was read in the printings; where the printing itself misprints a reference (its contents' `Isaiah xlv. 12, 13` for a sermon on xlvi, `Amos iii. 8` for the verse quoted, iii. 3), it is kept as printed and not linked (`mappings/pg-maclaren-expositions-misprints.tsv`, 4 rows). Four sermons the contents title otherwise than their heading are named in `mappings/pg-maclaren-expositions-headings.tsv`.
- In all, 433 places are mended (`mappings/pg-maclaren-expositions.tsv`). A few that no scan reads are mended by sense or by the Bible's own name (`Munnah` for Manoah, `Shechera` for Shechem), as their notes say.
- `opening-texts`: for each sermon, the share of its opening text's words (more than three letters) that are in the KJV at its passages; under half, or a single verse whose neighbour holds 30 points more, is listed. 1,288 sermons open with six or more such words; on average 91.2% are in their passages. The two under half quote the Revised Version (2 Corinthians i. 20, Romans xii. 17, 18, both marked R.V.). Hence `max` 2. PASS.
- `scan-words`: 219 words no scan has, read: æ written `ae` by the transcription (`Zacchaeus`, `anaesthetic`; left as it has them, the OCR reads the ligature as `z` or `s`), names and words the OCR misreads or breaks (`Beroea` as `bercea`, `foot paths`), the transcribers' notes, and words whose place the OCR doesn't align. PASS.
- Left out: Gutenberg's header, licence and closing line (`End of Project Gutenberg's …`), the transcribers' separators (`*  *  *`) and their `END OF VOL.` lines (13 in all). Kept: each volume's title page and contents as printed (with page numbers), the transcribers' notes (entries without a passage, their underscores as text), the producers' credits (`resource.credits`), footnotes (17), italics, poetry's lines and the Greek.

### Result (2026-12-28)

| | Sermons | Entries | References linked | Mended from the printing | Pack | Installed |
|---|---|---|---|---|---|---|
| Maclaren's Expositions (Maclaren) | 1,396 (26 volumes) | 1,450: the sermons, 54 title pages and transcribers' notes | 2,163 found in the text, and the contents' | 433 | 5.13 MB | 23.7 MB |

## USFM Bibles (eBible.org, downloaded 2026-12-02)

`verse-shift` compares each verse with the KJV verse it maps to and with that verse's neighbours.

```sh
./target/release/sheaf-conformance verse-shift data/out/usfm/kjv.sheaf data/out/usfm/eng-web.sheaf 2
./target/release/sheaf-conformance verse-shift data/out/usfm/kjv.sheaf data/out/usfm/eng-asv.sheaf 2
./target/release/sheaf-conformance verse-shift data/out/usfm/kjv.sheaf data/out/usfm/engjps.sheaf 0
```

| Bible | Pack | Installed | Numbering | `verse-shift` |
|---|---|---|---|---|
| KJV (eng-kjv2006) | 1.82 MB | 20.8 MB | `bible.kjv` | reference |
| WEB (eng-web, `mappings/eng-web.tsv`) | 2.17 MB | 28.7 MB | own; 66 books mapped, deuterocanon not | 2: Matt 23:13-14, printed in the other order. **PASS** |
| ASV (eng-asv) | 1.90 MB | 20.8 MB | `bible.kjv` | 2: Phil 1:16-17, printed in the other order. **PASS** |
| JPS 1917 (engjps) | 0.87 MB | 12.4 MB | `bible.kjv` | 0. **PASS** |
| YLT (engylt) | 1.15 MB | 15.9 MB | `bible.kjv` by counts | 5: Gen 8 and 18 run one verse off in places; Ps 73:3 not examined. **FAIL, do not publish** |
| Douay-Rheims (engDRA) | 2.01 MB | 23.3 MB | own; 324 chapters mapped, no psalms | 4, not all examined. **FAIL, do not publish**; needs a Vulgate table |
| Darby (engDBY) | 1.14 MB | 15.9 MB | `bible.kjv` by counts; Matt 23:14, Acts 8:37 and 15:34 absent | 4, each read beside the KJV and BSB: Phil 1:16-17 (printed in the other order), Num 33:27 and 33:45 (same verse; near-identical neighbours). **FAIL at 2, reviewed: numbering is right.** Against the BSB: 1 (Mark 14:57, same verse), PASS |
| Webster (engwebster) | 1.15 MB | 16.6 MB | `bible.kjv` | 0. **PASS**. Against the BSB: 3 (Phil 1:16-17 and Mark 14:57) |
| Basic English (engBBE) | 1.07 MB | 16.6 MB | `bible.kjv`; 35 verses have no text in the source (`...`, `***` or `[]`) | 0. **PASS**. Against the BSB: 5, all read: same verses, with clauses divided differently. Not published: public domain in the US, unclear elsewhere |
| Geneva 1599 (enggnv) | not built | not built | own; 39 chapters differ in verse count, 620 chapters unmapped | 1: Heb 13:7, a real one-verse shift (13:6-8) in a book whose counts all match. The old spelling also makes this check weak. **Do not publish**; needs explicit rows |
| Revised Version (eng-rv) | not measured | 19.4 MB | `bible.kjv` | 2: Phil 1:16-17. **PASS**. Against the BSB: 0 |
| Leeser (englee) | not measured | 12.8 MB | `bible.kjv`; Josh 21:36-37 have no text; Hebrew numbers like "(3:2)" stand in the text of some psalms | 4, each read: Num 33:27, 31, 33, 45 (same verse; near-identical neighbours). **FAIL at 2, reviewed: numbering is right.** Against the BSB: 1 (2 Sam 6:4, same verse), PASS |
| Majority Standard (engmsb) | not used | 15.7 MB | `bible.kjv` | 1: Matt 23:13-14, printed in the other order. **PASS**. Replaced by the publisher's own tables, next section |
| Tyndale NT (engtnt) | not built | not built | `bible.kjv` by counts | 36: John 8 and 18 really run one verse off. **FAIL, do not publish** |
| Literal Standard Version (englsv, 2026-12-25, `mappings/englsv.tsv`) | not measured | 19.1 MB | own; 3 John and Revelation mapped by rows (1:15 and 12:18 are numbers with no text) | 2, each read: Gen 8:15-17 (the LSV puts "Go out from the Ark…" in 8:15, YLT-style) and Ps 73:3-4 (a line divided differently). **PASS**, both real division differences inside one passage. Against the BSB: 2 (Gen 8:15, Ps 12:4 same verse), PASS. Strong's: 4.07% of verses agree poorly with the BSB, FAIL: imported with `--drop-strongs` |
| Open English Bible, US (engoebus, 2026-12-25, `mappings/engoebus.tsv`) | not built for the library | 11.2 MB | own; 44 books (17 of the Old Testament); 3 John 1:15 and Rev 12:18 unmapped | 4: 1 Cor 1:1-2 (the two verses' contents swapped), Gen 26:13-15, Gen 40:2-3 (text moved across verses), Gen 22:14-15. **FAIL, do not publish**: the translation moves text across verse boundaries; it needs explicit rows or a many-to-one mapping. Strong's: 5.72% poor, FAIL |

**What is and isn't independent here.** eBible's KJV says it comes from CrossWire, so its agreement with CrossWire's SWORD KJV (`same-text`) only shows that both readers work, not that the text, tags or verse counts are right. The independent check is against the BSB, which isn't from CrossWire:

```sh
./target/release/sheaf-conformance verse-shift data/out/bsb.sheaf data/out/usfm/kjv.sheaf 2
```

Result: 2, Phil 1:16-17 (the same transposition as in the ASV). **PASS**. JPS 1917 against the BSB: 0.

**Strong's numbers.** eBible's WEB and ASV tags are wrong in the source: H3068 is on 47,717 and 51,513 words (KJV: 6,518), and H430 and G26 on none. ASV Gen 1:1 tags "God" as H8064. Import both with `--drop-strongs`. Darby and BBE have the same fault (H3068 on 29,471 and 34,704 words, on "the" and "and"; KJV: 6,512): drop them too. CrossWire's SWORD modules of the ASV and Darby have the same bad tags (99% of "the", "of" and "and" are tagged; KJV 10%). CrossWire's RWebster has sound tags (98.4% overlap with the KJV's, 7% of those words tagged), but faults in its text (see sheaf-import-sword's README). (The share of tagged small words proves little by itself: the BSB tags whole phrases, 95%. What counts is whether the number belongs to the word's own phrase: in the KJV, BSB, RWebster and the publisher's MSB, 2,390-3,162 of "the/of/and" carry a number from elsewhere; in the ASV, Darby, RV and eBible's MSB, 78,232-104,160.) RV and MSB: drop eBible's tags too. Check tag frequencies like this for every new tagged Bible before publishing it.

## Majority Standard Bible (publisher's tables, downloaded 2026-12-02)

Same publisher and layout as the BSB. The MSB's Old Testament is the BSB's: all 23,145 verses of `msb.txt` equal `bsb.txt`. Its New Testament comes from `msb_nt_tables.tsv` (sha256 `3a59f5633d28...`); the Greek stands in column 6 there, not 5. The Greek is aligned **verse by verse** to the Greek NT, not as one running text: the Majority Text differs too much, and the running alignment matched only 77% of the words and drifted. Words with no counterpart stay unlinked. The importer stops if fewer than 90% of the words match.

```sh
./target/release/sheaf import bsb data/sources/bsb/bsb_tables.tsv --msb-nt data/sources/msb/msb_nt_tables.tsv -o data/out/msb.sheaf \
    --wlc data/out/wlc.sheaf --gnt data/out/gnt-na28.sheaf --revision <date.sha>
iconv -f CP1252 -t UTF-8 data/sources/msb/msb.txt | sed -E 's/^Romans 14:24\t/Romans 16:25\t/; s/^Romans 14:25\t/Romans 16:26\t/; s/^Romans 14:26\t/Romans 16:27\t/' > data/sources/msb/msb-utf8.txt
./target/release/sheaf-conformance bsb-text data/out/msb.sheaf data/sources/msb/msb-utf8.txt Matt.15.30
./target/release/sheaf-conformance align-strongs data/out/msb.sheaf align.wlc data/out/wlc.sheaf 98
./target/release/sheaf-conformance align-strongs data/out/msb.sheaf align.gnt data/out/gnt-na28.sheaf 95
```

| Check | Result |
|---|---|
| Text against `msb.txt` | 31,100 of 31,102 verses identical. Known: Eph 3:14 (as in the BSB) and Matt 15:30 (straight against curly apostrophe). **PASS** |
| Greek words linked to the Greek NT | 138,358 of 140,147 (98.7%); the rest unlinked |
| `align-strongs` | Hebrew 99.05%, Greek 96.04%. **PASS** |
| `verse-shift` | KJV 1 (Matt 23:13), BSB 2 (Phil 1:16-17). **PASS** |
| Size | 2.28 MB pack, 25.2 MB installed |

Numbering: the publisher's tables and plain text number the doxology Romans 14:24-26; its USFM edition prints it as 16:25-27. We use 16:25-27 (the KJV's numbers) and the file says so. The eBible MSB text agrees in 99.3% of verses (at least 90% the same words); the four verses under 50% (Num 31:33, 34, 44, 45) are numbers such as "72,000" split into words differently.

## Strong's numbers against the BSB (2026-12-23)

`strongs-check` asks of each verse whether the Bible's Strong's numbers turn up in the same verse of a reference tagged Bible (`sheaf_core::bible::strongs_check`). The numbers name the original words, so the reference can be in any language. A verse "agrees poorly" when it has at least 3 numbers and fewer than half are found. It passes with at most 1% of verses agreeing poorly and no Hebrew number where the reference's verse has only Greek ones (or the reverse).

Numbers are compared by family (`strongs_family`), because taggings follow different numbering habits for the same word. Classic Strong's gives inflected forms their own numbers ("you" is G5209, G5213, G5216 or G5210; "to be" is G1511, G1526 and others), and the BSB uses the dictionary form (G4771, G1510). The BSB tags a numeral such as "45,650" with one number, and others tag each Hebrew number word, so the number words of each language form one class. Without families, a SWORD ESV tagged from STEPBible's TTESV had 63 verses agreeing poorly; with them it has 14. Each of those 14 was looked at: 12 are the two translations' wording (the BSB freer or shorter, or a clause in the neighbouring verse, as in Gen 17:25 and 1 Kgs 18:33), and 2 are the module's own (numbers from Textus Receptus words the ESV doesn't have: Acts 24:6, Mark 13:18).

The BSB is the better reference: it tags nearly every word. The KJV tags about half of them, so fewer of a Bible's numbers are found there, though it agrees as well on which verses are poor.

```sh
./target/release/sheaf-conformance strongs-check data/out/library/bsb.sheaf data/out/library/kjv.sheaf
```

| Bible (against the BSB) | Numbers found | Verses agreeing poorly | Same number on the same word |
|---|---|---|---|
| KJV (eBible, library) | 92.8% | 35 (0.11%) **PASS** | 56.7% |
| MSB (library) | 99.2% | 8 (0.03%) **PASS** | 99.3% |
| WLC (library) | 91.4% | 6 (0.03%) **PASS** | (Hebrew) |
| Greek NT, NA28 (library) | 86.1% | 51 (0.64%) **PASS** | (Greek) |
| RWebster (CrossWire) | 92.2% | 38 (0.12%) **PASS** | 58.9% |
| ESV with TTESV tags (a SWORD module) | 92.0% | 14 (0.05%) **PASS** | 67.4% |
| ASV (CrossWire) | 89.9% | 1,170 (3.78%) FAIL | 50.3% |
| Darby (CrossWire) | 89.8% | 1,178 (3.81%) FAIL | 49.4% |
| WEB (eBible) | 89.8% | 1,184 (3.83%) FAIL | 47.5% |
| DRA (eBible; 8,627 verses map to the KJV's) | 89.9% | 159 (1.84%) FAIL | 39.9% |

The failures are in the sources. In eBible's ASV, Psalm 55:17 tags "and", "at", "will", "I", "he" and "my" with H3068 (LORD), which belongs to verse 16. CrossWire's ASV and Darby have verse 16's numbers on that verse's small words. Most of the poor verses are in the Psalms. The library leaves out the Strong's numbers of these Bibles (`text.strongs_note`).

Broken tagging made from the KJV's numbers, against the BSB:

| Simulated | Numbers found | Verses agreeing poorly | Same number on the same word |
|---|---|---|---|
| none | 92.8% | 0.11% | 56.7% |
| each verse given the numbers of the one before | 17.4% | 92.5% | 1.7% |
| each number moved to the next word | 92.7% | 0.10% | 4.7% |
| numbers one too high | 1.8% | 99.8% | 1.0% |
| random numbers | 0.2% | 99.9% | 0.0% |

Numbers moved to the next word show only in the last column, which needs a reference in the same language. Sound English Bibles are at 40–70% there against the BSB (a different wording).

## Commentaries (CCEL ThML, downloaded 2026-12-02)

```sh
D=data/sources/ccel-henry     # mhc1.xml to mhc6.xml from https://ccel.org/ccel/h/henry/
./target/release/sheaf import thml $D/mhc{1,2,3,4,5,6}.xml -o data/out/library/henry.sheaf --corrections mappings/ccel-mhc.tsv \
    --id org.ccel.henry.mhc --title "Matthew Henry's Commentary on the Whole Bible" --abbrev MHC --source <url> --revision <date.sha> \
    --license LicenseRef-public-domain --license-notes <what the file and CCEL's policy say> --attribution <CCEL>
# Barnes: https://ccel.org/ccel/b/barnes/ntnotes.xml, --corrections mappings/ccel-barnes.tsv, --id org.ccel.barnes.ntnotes
```

| Check | Matthew Henry | Barnes (New Testament) |
|---|---|---|
| Sections | 4,263 | 7,947, one left out |
| Label against the section's own text | The verse numbers in the quoted Bible text agree with every label, after 17 corrections (each read). The importer enforces this. | Title and marker agree (enforced). The entry's own "Verse N" excludes the label in 7 sections, each read: 5 are typos or empty, Eph 1:2 continues verse 1, and Acts 13:43 was a copy of 13:42 (left out). |
| KJV verses in no section | 0 of 66 books | 11 (Luke 1:11-14, 14:9; John 6:34; Acts 8:10-11, 13:43, 15:30; Eph 1:12) |
| Text against a separate extraction (Python, white space ignored) | identical, 31,809,307 characters | not done |
| Cited references without a link | 322 (not in the KJV's numbering) | 71 |
| Size | 10.57 MB pack, 64.2 MB installed | 4.19 MB pack, 27.2 MB installed |

**Licence:** the files say "Public domain. May be copied and distributed freely." (Henry, with Logos, Inc. named as the source of the electronic text) and "Public Domain" (Barnes). CCEL's site-wide policy (ccel.org/about/copyright.html) allows personal, educational and non-profit use and asks to be contacted before its works are republished. The project owner decided on 2026-12-02 to publish both as public domain; they are in the public library and in `data/out/library/`.

**Barnes' source** writes Greek in an old ASCII spelling (`klhtoiv`), prints HEBREW where Hebrew words were lost (154 places), and says "No Barnes text on this verse" where it has none.

**Not imported:** John Gill from the Free Use Bible API (bible.helloao.org). Six sampled chapters (75,683 words) hold no Hebrew or Greek at all, with visible gaps where the words stood, and no text source is named.

CrossWire's commentaries are converted by `sheaf-import-sword`; its README has their checks.
