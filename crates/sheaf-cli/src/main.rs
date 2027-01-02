//! `sheaf`: command-line tool for Sheaf resources.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use sheaf_core::Resource;
use sheaf_refs::parse_verse;

#[derive(Parser)]
#[command(name = "sheaf", version, about = "Create, inspect and query Sheaf (.sheaf) resources")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
// Parsed once per run: the size of its largest variant costs nothing, and boxing
// it would mean unboxing in every import arm.
#[allow(clippy::large_enum_variant)]
enum Cmd {
    /// Download a file (e.g. a repository catalogue or pack) over HTTPS, optionally through Tor
    Fetch {
        url: String,
        #[arg(short, long)]
        output: PathBuf,
        /// Go through a running Tor (Orbot, the tor service or Tor Browser), found on 127.0.0.1:9050 or 9150
        #[arg(long, conflicts_with = "proxy")]
        tor: bool,
        /// Go through this SOCKS5 proxy, e.g. 127.0.0.1:9050
        #[arg(long)]
        proxy: Option<std::net::SocketAddr>,
        /// Refuse downloads larger than this many MB
        #[arg(long, default_value_t = 600)]
        max_mb: u64,
        /// Expected SHA-256 (hex); the download is refused if it differs
        #[arg(long)]
        sha256: Option<String>,
    },
    /// Import a source into a new .sheaf file
    Import {
        #[command(subcommand)]
        source: ImportSource,
    },
    /// Show metadata, layers and counts
    Info { file: PathBuf },
    /// Print a verse (e.g. "Gen 1:1" or Gen.1.1)
    Verse {
        file: PathBuf,
        reference: String,
        /// Scheme the reference is numbered in (default: the resource's own)
        #[arg(long)]
        scheme: Option<String>,
        /// Show one line per word with its annotations
        #[arg(long)]
        words: bool,
    },
    /// Find tokens by an annotation value (e.g. --layer strongs H430)
    Find {
        file: PathBuf,
        value: String,
        #[arg(long, default_value = "strongs")]
        layer: String,
        /// How many hits to list (counts are always complete)
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Map a reference between versification schemes
    Map {
        file: PathBuf,
        reference: String,
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
    },
    /// Check a file against the Sheaf schema rules
    Validate { file: PathBuf },
    /// Write a copy of a file with another resource id (a publisher's own), renaming the resources its alignments point at with it
    SetId {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// The new resource id
        #[arg(long)]
        id: String,
        /// An alignment target to rename, OLD=NEW (repeatable)
        #[arg(long = "target", value_parser = parse_rename)]
        targets: Vec<(String, String)>,
    },
    /// Build optional indexes in an installed file (search layers and/or full-text)
    Index {
        file: PathBuf,
        /// Index every layer the resource marks as searchable
        #[arg(long)]
        search_layers: bool,
        /// Also index these layers
        #[arg(long, value_delimiter = ',')]
        layers: Vec<String>,
        /// Build the verse-level full-text index
        #[arg(long)]
        fts: bool,
        /// Remove all optional indexes instead (e.g. before packing)
        #[arg(long, conflicts_with_all = ["search_layers", "layers", "fts"])]
        drop: bool,
    },
    /// Pack a .sheaf file into a compact .sheafpack for distribution
    Pack {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// Secret key file(s) to sign with (repeatable)
        #[arg(long = "key")]
        keys: Vec<PathBuf>,
        /// Increasing number per resource; installs refuse to go back to a lower one
        #[arg(long)]
        sequence: u64,
        /// zstd level (1-22)
        #[arg(long, default_value_t = 19)]
        level: i32,
        /// Certificate(s) for the signing key(s), from `sheaf cert` (repeatable)
        #[arg(long = "cert")]
        certs: Vec<PathBuf>,
    },
    /// Generate a signing key: writes <prefix>.key (secret) and <prefix>.pub
    Keygen {
        /// Name shown to users, e.g. "Barley reference builds"
        #[arg(long)]
        name: String,
        #[arg(short, long)]
        output: PathBuf,
        /// A root key: kept offline, it only certifies other keys and signs
        /// trust updates (its .pub is a sheaf-root line)
        #[arg(long)]
        root: bool,
    },
    /// Show the fingerprint of the key in a .pub file, for people to compare
    Fingerprint { public: PathBuf },
    /// Certify a key with a root key, for the given roles
    Cert {
        /// The root's secret key file
        #[arg(long)]
        root: PathBuf,
        /// The .pub file of the key to certify
        #[arg(long)]
        subject: PathBuf,
        /// publisher and/or repository (repeatable), or release alone (an
        /// application's own releases)
        #[arg(long = "role", required = true)]
        roles: Vec<String>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Signed trust updates: carry revocations, new roots and keys to devices
    #[command(subcommand, name = "trust-update")]
    TrustUpdate(TrustUpdateCmd),
    /// Add a signature (e.g. an endorsement) to an existing pack
    Sign {
        pack: PathBuf,
        #[arg(long)]
        key: PathBuf,
        /// Write to this file instead of replacing the pack
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Check a pack's signatures and integrity against a trust store
    Verify {
        pack: PathBuf,
        /// Trust store: lines `sheaf-key ed25519 <base64> <name>` / `revoked ed25519 <base64> <reason>`
        #[arg(long)]
        trust: PathBuf,
    },
    /// Verify and install a pack as a .sheaf file
    Install {
        pack: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        trust: Option<PathBuf>,
        /// Install even without a trusted signature (development only)
        #[arg(long)]
        allow_unsigned: bool,
        /// Replace an installed copy (only with a higher sequence)
        #[arg(long)]
        replace: bool,
    },
    /// Signed repositories: a folder servable as a static site, mirror or USB copy
    Repo {
        #[command(subcommand)]
        cmd: RepoCmd,
    },
    /// Find verses containing all the given words
    Search {
        file: PathBuf,
        #[arg(required = true)]
        words: Vec<String>,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
}

#[derive(Subcommand)]
enum TrustUpdateCmd {
    /// Write a trust update signed by root key(s)
    Build {
        /// Root secret key file(s)
        #[arg(long = "root", required = true)]
        roots: Vec<PathBuf>,
        /// Increasing number per update from these roots
        #[arg(long)]
        sequence: u64,
        /// Why, for people
        #[arg(long)]
        note: String,
        /// Trust lines to add (sheaf-key, sheaf-root, revoked); repeatable
        #[arg(long = "line")]
        lines: Vec<String>,
        /// Also take trust lines from these files (e.g. a .pub file)
        #[arg(long = "lines-from")]
        lines_from: Vec<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Verify a trust update against a trust store and show it
    Show {
        file: PathBuf,
        #[arg(long)]
        trust: PathBuf,
    },
    /// Verify a trust update and add its lines to a trust store file
    Apply {
        file: PathBuf,
        #[arg(long)]
        trust: PathBuf,
    },
}

#[derive(Subcommand)]
enum RepoCmd {
    /// Build a repository folder from packs and sign its index
    Build {
        #[arg(required = true)]
        packs: Vec<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        name: String,
        /// Repository signing key(s)
        #[arg(long = "key", required = true)]
        keys: Vec<PathBuf>,
        /// Increasing number per published index
        #[arg(long)]
        sequence: u64,
        /// Certificate(s) for the repository key(s), from `sheaf cert` (repeatable)
        #[arg(long = "cert")]
        certs: Vec<PathBuf>,
    },
    /// Publish the next version of a repository: replace, add or remove
    /// packs and re-sign. Writes a complete new repository folder; files no
    /// longer listed are left out.
    Update {
        /// The current repository (signed by --key)
        current: PathBuf,
        /// A new, empty folder for the next version
        #[arg(short, long)]
        output: PathBuf,
        /// New packs; each replaces the listed pack of the same resource (repeatable)
        #[arg(long = "add")]
        add: Vec<PathBuf>,
        /// Resource ids to drop (repeatable)
        #[arg(long = "remove")]
        remove: Vec<String>,
        /// Rename the repository
        #[arg(long)]
        name: Option<String>,
        /// Publish this signed trust update (else the current one is kept)
        #[arg(long)]
        trust_update: Option<PathBuf>,
        /// Repository signing key(s)
        #[arg(long = "key", required = true)]
        keys: Vec<PathBuf>,
        /// Higher than the current index's sequence
        #[arg(long)]
        sequence: u64,
        /// Certificate(s) for the repository key(s) (repeatable)
        #[arg(long = "cert")]
        certs: Vec<PathBuf>,
    },
    /// List a repository's resources (verifies the index signature)
    List {
        repo: PathBuf,
        #[arg(long)]
        trust: PathBuf,
    },
    /// Verify the index and every pack in a repository
    Verify {
        repo: PathBuf,
        #[arg(long)]
        trust: PathBuf,
        /// Refuse an index older than this sequence (last one seen)
        #[arg(long, default_value_t = 0)]
        min_sequence: u64,
    },
    /// Verify and install a resource from a repository
    Install {
        repo: PathBuf,
        resource_id: String,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        trust: PathBuf,
        #[arg(long)]
        replace: bool,
        #[arg(long, default_value_t = 0)]
        min_sequence: u64,
    },
}

#[derive(Subcommand)]
#[allow(clippy::large_enum_variant)] // parsed once per run
enum ImportSource {
    /// Open Scriptures Hebrew Bible: path to the `wlc/` directory of a morphhb checkout
    Oshb {
        wlc_dir: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// Source revision (git commit) to record as provenance
        #[arg(long, default_value = "unknown")]
        revision: String,
    },
    /// STEPBible TAGNT (Greek NT): the TAGNT .txt files in canonical order
    Tagnt {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
        /// STEPBible-Data commit to record as provenance
        #[arg(long, default_value = "unknown")]
        revision: String,
        /// Edition whose words form the main text (NA28 NA27 Tyn SBL WH Treg TR Byz)
        #[arg(long, default_value = "NA28")]
        edition: String,
        /// Keep the Spanish glosses (their licence through OpenGNT isn't stated: not for publishing)
        #[arg(long)]
        spanish: bool,
    },
    /// Berean Standard Bible from bsb_tables.tsv, aligned to Sheaf Hebrew/Greek
    /// resources; with --msb-nt, the Majority Standard Bible
    Bsb {
        tables: PathBuf,
        /// msb_nt_tables.tsv: write the MSB, with the Old Testament of the BSB tables (the same text)
        #[arg(long)]
        msb_nt: Option<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
        /// Sheaf WLC resource to align Hebrew/Aramaic words to
        #[arg(long)]
        wlc: Option<PathBuf>,
        /// Sheaf Greek NT resource to align Greek words to
        #[arg(long)]
        gnt: Option<PathBuf>,
        /// Tables revision (e.g. download date or checksum) to record as provenance
        #[arg(long, default_value = "unknown")]
        revision: String,
    },
    /// A confession or catechism from Creeds.json (SPEC §14.1); only documents checked to be public domain
    Creeds {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// Resource id, e.g. org.sheafpack.wcf
        #[arg(long)]
        id: String,
        /// The short name its parts are cited with, e.g. WCF
        #[arg(long)]
        abbrev: String,
        #[arg(long)]
        title: Option<String>,
        /// Creeds.json commit
        #[arg(long)]
        revision: String,
    },
    /// The 1879 Heidelberg Catechism (Reformed Church in America) from Wikisource: the API's page replies (rvprop=ids|content)
    Heidelberg1879 {
        #[arg(required = true)]
        pages: Vec<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        id: String,
        #[arg(long, default_value = "HC")]
        abbrev: String,
    },
    /// A confession transcribed by the Text Creation Partnership (EEBO-TCP's TEI, CC0)
    Tcp {
        /// The TCP's file (A34255.xml, …)
        file: PathBuf,
        /// Which document: second-london-1677, first-london-1646, savoy
        #[arg(long)]
        document: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        id: String,
        /// The short name its parts are cited with, e.g. LBCF
        #[arg(long)]
        abbrev: String,
        #[arg(long)]
        title: Option<String>,
        /// The TCP repository's commit
        #[arg(long)]
        revision: String,
        /// Print the sections and the report only
        #[arg(long)]
        contents: bool,
    },
    /// The Book of Concord in the Triglot Concordia's English (1921), from bookofconcord.org's pages
    Boc {
        /// The folder of the site's pages (each document's folder with its index.html)
        site: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        id: String,
        /// The short name its parts are cited with after (BOC: "BOC AC 4.2")
        #[arg(long)]
        abbrev: String,
        #[arg(long)]
        title: Option<String>,
        /// When the pages were fetched, or their files' hash
        #[arg(long)]
        revision: String,
        /// Print the sections and the report only
        #[arg(long)]
        contents: bool,
    },
    /// A confession, catechism or creed from Schaff's Creeds of Christendom (CCEL's ThML of vol. II or III), in English
    Schaff {
        /// The volume's file (creeds2.xml or creeds3.xml)
        volume: PathBuf,
        /// Which document: belgic, thirty-nine-articles, …
        #[arg(long)]
        document: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        id: String,
        /// The short name its parts are cited with, e.g. BC
        #[arg(long)]
        abbrev: String,
        #[arg(long)]
        title: Option<String>,
        /// The volume file's SHA-256 (12 hex)
        #[arg(long)]
        revision: String,
        /// Print the sections and the report only
        #[arg(long)]
        contents: bool,
    },
    /// A book from an EPUB file (SPEC §14); `sheaf-epub` is the same converter on its own
    Epub {
        epub: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// SPDX licence; never assumed (LicenseRef-public-domain for public-domain texts)
        #[arg(long)]
        license: String,
        /// license.permitted_uses (comma list)
        #[arg(long, default_value = "display")]
        permitted_uses: String,
        #[arg(long)]
        license_notes: Option<String>,
        #[arg(long)]
        attribution: Option<String>,
        /// Resource id (default: from the EPUB's identifier)
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        title: Option<String>,
        /// Short label for tabs
        #[arg(long)]
        abbrev: Option<String>,
        /// Where the book came from (default: the EPUB's identifier)
        #[arg(long)]
        source: Option<String>,
        /// resource.version (default: the EPUB's modification date)
        #[arg(long)]
        revision: Option<String>,
        /// Year of the printed edition
        #[arg(long)]
        published: Option<String>,
        /// Leave out the element with this id (repeatable)
        #[arg(long = "skip", value_name = "ID")]
        skip: Vec<String>,
        /// Don't link Bible references found in the text
        #[arg(long)]
        no_scripture: bool,
    },
    /// A book from the Text Creation Partnership's TEI (EEBO-TCP, CC0; SPEC §14): each division a section
    TcpBook {
        /// The TCP's file, e.g. data/sources/tcp/A53715/A53715.xml
        file: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// The TCP's id, as the file's header must give it (default: the file's name)
        #[arg(long)]
        tcp: Option<String>,
        /// Resource id, e.g. org.barleybible.owen-mortification
        #[arg(long)]
        id: String,
        /// Title (default: the catalogue's title of the printed book)
        #[arg(long)]
        title: Option<String>,
        /// Short label for tabs
        #[arg(long)]
        abbrev: String,
        /// Author as printed (repeatable; default: the catalogue's)
        #[arg(long = "author")]
        authors: Vec<String>,
        /// The TCP repository's commit
        #[arg(long)]
        revision: String,
        #[arg(long)]
        description: Option<String>,
        /// Print the sections and the report only
        #[arg(long)]
        contents: bool,
    },
    /// A book in CCEL's ThML (SPEC §14): each part a section, CCEL's indexes left out
    ThmlBook {
        file: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Resource id, e.g. org.ccel.mcgarvey.gospels
        #[arg(long)]
        id: String,
        /// Title (default: the file's DC.Title)
        #[arg(long)]
        title: Option<String>,
        /// Short label for tabs
        #[arg(long)]
        abbrev: String,
        /// Author as printed (repeatable; default: the file's authors)
        #[arg(long = "author")]
        authors: Vec<String>,
        /// The printed edition, e.g. "Cincinnati: Standard Publishing, 1914" (default: the file's printSourceInfo)
        #[arg(long)]
        published: Option<String>,
        /// The book's description, in place of the file's (CCEL's describes its own edition)
        #[arg(long)]
        description: Option<String>,
        /// Where the text came from (URL)
        #[arg(long)]
        source: String,
        /// The file's SHA-256 (12 hex)
        #[arg(long)]
        revision: String,
        /// SPDX licence; never assumed
        #[arg(long)]
        license: String,
        #[arg(long)]
        license_notes: String,
        #[arg(long)]
        attribution: Option<String>,
        /// license.permitted_uses (comma list)
        #[arg(long, default_value = "display")]
        permitted_uses: String,
        /// Leave out the part with this id and everything in it (repeatable)
        #[arg(long = "skip", value_name = "ID")]
        skip: Vec<String>,
        /// The folder holding CCEL's `files/…` pictures
        #[arg(long)]
        pictures: Option<PathBuf>,
        /// Link only CCEL's tagged references, not those found in the text
        #[arg(long)]
        no_prose: bool,
        /// The text's references have a comma between chapter and verse, as
        /// German printings and their translations do (`Rom. 3, 20`, `Mark 16, 15. 16`)
        #[arg(long, conflicts_with = "no_prose")]
        comma_verse: bool,
        /// Words found as a reference that are not one, left unlinked (repeatable; each must be found once)
        #[arg(long = "not-ref", value_name = "TEXT", conflicts_with = "no_prose")]
        not_refs: Vec<String>,
        /// The transcription's slips mended from the printing: a TSV of
        /// `p.N|ID|*`, text, printed (and a count for `*`); each row must match as it says
        #[arg(long)]
        corrections: Option<PathBuf>,
        /// Write a commentary on this book (OSIS, e.g. Acts) instead: its
        /// chapters (the parts titled `--chapter-title` and a Roman numeral)
        /// cut into entries at the paragraphs opening with verse numbers
        #[arg(long, value_name = "OSIS")]
        commentary_on: Option<String>,
        /// How the chapters' parts are titled before their numeral (default: the OSIS book)
        #[arg(long, requires = "commentary_on")]
        chapter_title: Option<String>,
        /// Print the sections and the report only
        #[arg(long)]
        contents: bool,
    },
    /// Sermons in Project Gutenberg's plain text as a commentary, each at
    /// the passages its contents line names (laid out as Maclaren's Expositions)
    PgSermons {
        /// The files (`pg<N>.txt`), in order
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        id: String,
        #[arg(long)]
        title: String,
        /// Short label for tabs
        #[arg(long)]
        abbrev: String,
        /// Author as printed (repeatable)
        #[arg(long = "author")]
        authors: Vec<String>,
        /// The printed edition
        #[arg(long)]
        published: Option<String>,
        /// Where the text came from (URL)
        #[arg(long)]
        source: String,
        #[arg(long)]
        revision: String,
        /// SPDX licence; never assumed
        #[arg(long)]
        license: String,
        #[arg(long)]
        license_notes: String,
        #[arg(long)]
        attribution: Option<String>,
        #[arg(long, default_value = "display")]
        permitted_uses: String,
        /// Don't link references found in the text
        #[arg(long)]
        no_prose: bool,
        /// The transcription's slips mended from the printing: a TSV of the
        /// file's name (without .txt) or *, text, printed (and a count for *)
        #[arg(long)]
        corrections: Option<PathBuf>,
        /// Sermons the printing's contents name otherwise than their
        /// headings: a TSV of the file's name, the contents' title, the heading
        #[arg(long)]
        headings: Option<PathBuf>,
        /// References the printing itself misprints, kept as printed and not
        /// linked: a TSV of the file's name, the text, the passage it reads
        /// as, and a note
        #[arg(long)]
        misprints: Option<PathBuf>,
        /// Print the sermons and the report only
        #[arg(long)]
        contents: bool,
    },
    /// Matthew Poole's Annotations upon the Holy Bible, from the Text Creation Partnership's two volumes
    Poole {
        /// A55363.xml and A55368.xml, in order
        #[arg(num_args = 2, required = true)]
        files: Vec<PathBuf>,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        id: String,
        #[arg(long, default_value = "Poole")]
        abbrev: String,
        /// The TCP repositories' commits, by volume
        #[arg(long = "revision", num_args = 1, required = true)]
        revisions: Vec<String>,
        /// A Bible numbered as the KJV, to check each verse's paragraph against
        #[arg(long)]
        kjv: PathBuf,
        /// What other printings fill: a TSV of the entry, the text as read, as printed
        #[arg(long)]
        corrections: Option<PathBuf>,
        /// Write each entry's text as read (after corrections) to this TSV
        #[arg(long)]
        dump: Option<PathBuf>,
        /// Print the report only
        #[arg(long)]
        contents: bool,
    },
    /// John Trapp's commentaries, from the Text Creation Partnership's seven transcriptions
    Trapp {
        /// A94797, A63066, A63069, A63068, A63067, A94796 and A63065 (.xml), in order
        #[arg(num_args = 7, required = true)]
        files: Vec<PathBuf>,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        id: String,
        #[arg(long, default_value = "Trapp")]
        abbrev: String,
        /// The TCP repositories' commits, by volume
        #[arg(long = "revision", num_args = 1, required = true)]
        revisions: Vec<String>,
        /// A Bible numbered as the KJV, to check the words quoted against
        #[arg(long)]
        kjv: PathBuf,
        /// What other printings fill: a TSV of the entry, the text as read, as printed
        #[arg(long)]
        corrections: Option<PathBuf>,
        /// Misnumbered paragraphs the words can't place: a TSV of the chapter, the words quoted, the verse, and why
        #[arg(long)]
        verses: Option<PathBuf>,
        /// Write each entry's text as read (after corrections) to this TSV
        #[arg(long)]
        dump: Option<PathBuf>,
        /// Print the report only
        #[arg(long)]
        contents: bool,
    },
    /// A commentary in CCEL's ThML (volumes laid out like Matthew Henry's)
    Thml {
        /// The volumes, in order
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
        /// Resource id, e.g. org.ccel.henry.mhc
        #[arg(long)]
        id: String,
        #[arg(long)]
        title: String,
        /// Short label, e.g. MHC
        #[arg(long)]
        abbrev: String,
        /// Where the text came from (URL)
        #[arg(long)]
        source: String,
        #[arg(long)]
        revision: String,
        /// SPDX licence; never assumed
        #[arg(long)]
        license: String,
        #[arg(long)]
        license_notes: String,
        #[arg(long)]
        attribution: Option<String>,
        /// license.permitted_uses (comma list)
        #[arg(long, default_value = "display")]
        permitted_uses: String,
        /// Corrected sections, tab-separated: `<Book.Chapter.> <id in the file>`, then the right passage
        #[arg(long)]
        corrections: Option<PathBuf>,
        /// The folder the pictures' `src` paths are relative to (CCEL's `files/…` beside the volume)
        #[arg(long)]
        pictures: Option<PathBuf>,
    },
    /// A USFM Bible: a folder of book files (e.g. an eBible.org USFM zip, unpacked)
    Usfm {
        /// Folder of .usfm/.sfm files
        dir: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// eBible.org translation id (e.g. eng-web): title, licence and dates come from --catalog
        #[arg(long, requires = "catalog")]
        ebible: Option<String>,
        /// eBible.org's translations.csv
        #[arg(long)]
        catalog: Option<PathBuf>,
        /// SPDX licence; required unless the eBible catalogue says public domain
        #[arg(long)]
        license: Option<String>,
        /// Without --ebible: resource id, e.g. org.example.mybible
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        title: Option<String>,
        /// Short label, e.g. WEB
        #[arg(long)]
        abbrev: Option<String>,
        #[arg(long, default_value = "en")]
        language: String,
        /// Where the text came from (URL)
        #[arg(long)]
        source: Option<String>,
        #[arg(long, default_value = "unknown")]
        revision: String,
        #[arg(long)]
        attribution: Option<String>,
        #[arg(long)]
        license_notes: Option<String>,
        /// license.permitted_uses (comma list)
        #[arg(long, default_value = "display,redistribute,modify,commercial,ai-ingest")]
        permitted_uses: String,
        /// Explicit mapping to the KJV's numbering (tab-separated; see mappings/)
        #[arg(long)]
        map: Option<PathBuf>,
        /// Leave out the source's Strong's numbers, giving the reason (recorded)
        #[arg(long, value_name = "REASON")]
        drop_strongs: Option<String>,
    },
    /// STEPBible brief lexicon: TBESG (Greek), or TBESH (Hebrew) with OSHB HebrewStrong.xml definitions
    Lexicon {
        /// The TBESG or TBESH .txt file
        tbes: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// STEPBible-Data commit to record as provenance
        #[arg(long, default_value = "unknown")]
        revision: String,
        /// Hebrew only: OSHB HebrewLexicon's HebrewStrong.xml (definitions)
        #[arg(long)]
        hebrew_strongs: Option<PathBuf>,
        /// Hebrew only: HebrewLexicon commit to record as provenance
        #[arg(long, default_value = "unknown")]
        hebrew_strongs_revision: String,
    },
    /// Tyndale Open Study Notes or Tyndale Open Bible Dictionary (CC BY-SA 4.0, read from the package's README)
    Tyndale {
        /// The unpacked package: the folder holding _README.txt
        dir: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// Recorded with the package's release, e.g. the start of the zip's SHA-256
        #[arg(long)]
        revision: String,
        /// Corrected references, tab-separated: as in the source (or refs:<passage>), the link's
        /// text (or *), what it should be (or - for no link), why
        #[arg(long)]
        corrections: Option<PathBuf>,
    },
    /// UBS open-licence dictionary (CC BY-SA 4.0): UBSGreekNTDic-v….JSON or UBSHebrewDic-v….JSON
    Ubs {
        /// The dictionary's JSON file, from ubs-open-license/dictionaries/*/JSON
        json: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// ubs-open-license commit to record as provenance
        #[arg(long)]
        revision: String,
        /// Bibles to check the references against (repeatable): the Greek NT (bible.na28), WLC
        /// (bible.wlc), the KJV (bible.kjv). Every cited verse must be in one with its numbering
        #[arg(long = "check-bible")]
        check_bibles: Vec<PathBuf>,
    },
}

/// `println!` that returns an error instead of panicking (e.g. on a closed pipe).
macro_rules! out {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        writeln!(std::io::stdout(), $($t)*)?
    }};
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        // output piped into e.g. `head` that exited early: not an error
        Err(e) if e.downcast_ref::<std::io::Error>().is_some_and(|io| io.kind() == std::io::ErrorKind::BrokenPipe) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.cmd {
        Cmd::Import { source: ImportSource::Oshb { wlc_dir, output, revision } } => {
            let t = std::time::Instant::now();
            let stats = sheaf_import_oshb::import(&sheaf_import_oshb::Source { wlc_dir: &wlc_dir, revision: &revision }, &output)
                .context("OSHB import failed")?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!("{stats:#?}");
        }
        Cmd::Import { source: ImportSource::Tagnt { files, output, revision, edition, spanish } } => {
            let t = std::time::Instant::now();
            let src = sheaf_import_stepbible::TagntSource { files: &files, revision: &revision, main_edition: &edition, spanish };
            let stats = sheaf_import_stepbible::import_tagnt(&src, &output).context("TAGNT import failed")?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!("{stats:#?}");
        }
        Cmd::Import { source: ImportSource::Bsb { tables, msb_nt, output, wlc, gnt, revision } } => {
            let t = std::time::Instant::now();
            let src = sheaf_import_bsb::Source { tables: &tables, msb_nt: msb_nt.as_deref(), revision: &revision, wlc: wlc.as_deref(), gnt: gnt.as_deref() };
            let stats = sheaf_import_bsb::import(&src, &output).context("BSB import failed")?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!("{stats:#?}");
        }
        Cmd::Import { source: ImportSource::Creeds { file, output, id, abbrev, title, revision } } => {
            let naming = sheaf_import_confessions::Naming { id, title, abbrev, revision };
            let doc = sheaf_import_confessions::creeds_json::read(&file, &naming)?;
            let slug = naming.abbrev.to_lowercase();
            confession(&doc, &slug, &output)?;
        }
        Cmd::Import { source: ImportSource::Heidelberg1879 { pages, output, id, abbrev } } => {
            let naming = sheaf_import_confessions::Naming { id, title: None, abbrev, revision: String::new() };
            let doc = sheaf_import_confessions::heidelberg1879::read(&pages, &naming)?;
            let slug = naming.abbrev.to_lowercase();
            confession(&doc, &slug, &output)?;
        }
        Cmd::Import { source: ImportSource::Tcp { file, document, output, id, abbrev, title, revision, contents } } => {
            let naming = sheaf_import_confessions::Naming { id, title, abbrev, revision };
            let doc = sheaf_import_confessions::tcp::read(&file, &document, &naming)?;
            if contents {
                for s in &doc.sections {
                    let words: usize = s.runs.iter().map(|r| r.text.split_whitespace().count()).sum();
                    println!("{:>6}  {}{}", words, "  ".repeat(s.depth), s.title);
                }
                for (what, n) in &doc.report {
                    println!("  {what}: {n}");
                }
            } else {
                let output = output.context("--output is needed unless --contents")?;
                confession(&doc, &document, &output)?;
            }
        }
        Cmd::Import { source: ImportSource::Boc { site, output, id, abbrev, title, revision, contents } } => {
            let naming = sheaf_import_confessions::Naming { id, title, abbrev, revision };
            let doc = sheaf_import_confessions::boc::read(&site, &naming)?;
            if contents {
                for s in &doc.sections {
                    let words: usize = s.runs.iter().map(|r| r.text.split_whitespace().count()).sum();
                    println!("{:>6}  {}{}{}", words, "  ".repeat(s.depth), s.title, s.article.as_ref().map(|a| format!("  [{a}]")).unwrap_or_default());
                }
                for (what, n) in &doc.report {
                    println!("  {what}: {n}");
                }
            } else {
                let output = output.context("--output is needed unless --contents")?;
                confession(&doc, "boc", &output)?;
            }
        }
        Cmd::Import { source: ImportSource::Schaff { volume, document, output, id, abbrev, title, revision, contents } } => {
            let vol = sheaf_import_confessions::schaff::Volume::read(&volume)?;
            let naming = sheaf_import_confessions::Naming { id, title, abbrev, revision };
            let doc = sheaf_import_confessions::schaff::read(&vol, &document, &naming)?;
            if contents {
                for s in &doc.sections {
                    let words: usize = s.runs.iter().map(|r| r.text.split_whitespace().count()).sum();
                    println!("{:>6}  {}{}", words, "  ".repeat(s.depth), s.title);
                }
                for (what, n) in &doc.report {
                    println!("  {what}: {n}");
                }
            } else {
                let output = output.context("--output is needed unless --contents")?;
                confession(&doc, &document, &output)?;
            }
        }
        Cmd::Import {
            source: ImportSource::Epub { epub, output, license, permitted_uses, license_notes, attribution, id, title, abbrev, source, revision, published, skip, no_scripture },
        } => {
            let t = std::time::Instant::now();
            let book = sheaf_import_epub::read(&epub, &sheaf_import_epub::Options { skip_ids: skip, no_scripture, ..Default::default() })?;
            let licence = sheaf_import_epub::Licence { spdx: license, permitted_uses, notes: license_notes, attribution };
            let naming = sheaf_import_epub::Naming { id, title, abbrev, source, version: revision, published };
            let w = sheaf_import_epub::write(&book, &licence, &naming, &output)?;
            let size = std::fs::metadata(&output)?.len();
            let st = &book.stats;
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!("sections {}  runs {}  words {}  links {}  footnotes {} (marks in them {})", w.entries, w.runs, w.words, w.refs, w.footnotes, w.note_marks);
            out!("Bible references {}  notes {} (left out {})  images left out {}  links left plain {}", st.scripture, st.notes, st.notes_lost, st.images, w.dead_links);
            if st.corrections > 0 {
                out!("transcribers' corrections, their notes kept as footnotes: {}", st.corrections);
            }
            if !st.empty_sections.is_empty() {
                out!("contents entries left out (no text of their own): {}", st.empty_sections.join("; "));
            }
            if !st.headings_kept.is_empty() {
                out!("headings with nothing under them, kept as text in the next section: {}", st.headings_kept.join("; "));
            }
            for (what, n) in &st.left_out {
                out!("LEFT OUT: {what} ×{n}");
            }
        }
        Cmd::Import {
            source: ImportSource::TcpBook { file, output, tcp, id, title, abbrev, authors, revision, description, contents },
        } => {
            use sheaf_import_commentary::tcp_book;
            let t = std::time::Instant::now();
            let tcp = match tcp {
                Some(x) => x,
                None => file.file_stem().and_then(|x| x.to_str()).context("give --tcp")?.to_string(),
            };
            let text = std::fs::read_to_string(&file).with_context(|| format!("reading {}", file.display()))?;
            let book = tcp_book::read(&text, &file.display().to_string(), &tcp)?;
            let report = || -> Result<()> {
                out!("the file says: title {:?}, authors {:?}, published {:?}", book.head.title, book.head.authors, book.head.published);
                for (k, v) in &book.counts {
                    out!("  {k}: {v}");
                }
                Ok(())
            };
            if contents {
                for s in &book.sections {
                    let words: usize = s.runs.iter().map(|r| r.text.split_whitespace().count()).sum();
                    println!("{:>7}  {}{}", words, "  ".repeat(s.depth), s.title);
                }
                report()?;
                return Ok(ExitCode::SUCCESS);
            }
            let output = output.context("--output is needed unless --contents")?;
            let title = title.unwrap_or_else(|| book.head.title.clone());
            let authors = if authors.is_empty() { book.head.authors.clone() } else { authors };
            let source = format!("https://github.com/textcreationpartnership/{tcp}");
            let notes = tcp_book::license_notes(&book.head);
            let mut meta: Vec<(String, String)> = [
                ("resource.id", id.as_str()),
                ("resource.version", &revision),
                ("resource.title", &title),
                ("resource.abbreviation", &abbrev),
                ("resource.language", "en"),
                ("license.spdx", "CC0-1.0"),
                ("license.notes", &notes),
                ("license.permitted_uses", "display,redistribute,modify,commercial,ai-ingest"),
                ("provenance.source", &source),
                ("provenance.revision", &revision),
                ("provenance.converter", concat!("sheaf-import-commentary ", env!("CARGO_PKG_VERSION"))),
                ("text.direction", "ltr"),
                ("text.normalization", "source"),
            ]
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .to_vec();
            for (k, v) in [("book.author", authors.join("; ")), ("book.published", book.head.published.clone()), ("book.description", description.unwrap_or_default())] {
                if !v.trim().is_empty() {
                    meta.push((k.into(), v));
                }
            }
            if output.exists() {
                std::fs::remove_file(&output)?;
            }
            let slug = id.rsplit('.').next().unwrap_or(&id).to_ascii_lowercase();
            let w = sheaf_import_commentary::write_book_with(&book.sections, &[], &meta, &slug, &output)?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!("sections {}  runs {}  words {}  links {}  footnotes {} (marks in them {})", w.entries, w.runs, w.words, w.refs, w.footnotes, w.note_marks);
            report()?;
        }
        Cmd::Import {
            source:
                ImportSource::ThmlBook { file, output, id, title, abbrev, authors, published, description, source, revision, license, license_notes, attribution, permitted_uses, skip, pictures, no_prose, comma_verse, not_refs, corrections, commentary_on, chapter_title, contents },
        } => {
            let t = std::time::Instant::now();
            let corrections = match &corrections {
                Some(p) => sheaf_import_commentary::corrections::read(p)?,
                None => Vec::new(),
            };
            let opt = sheaf_import_commentary::thml_book::Options { skip, pictures, no_prose, refs: sheaf_refs::prose::Style { comma_verse }, not_refs, corrections };
            let mut book = sheaf_import_commentary::thml_book::read(&file, &opt)?;
            if let Some(d) = description {
                book.head.description = d;
            }
            let st = &book.stats;
            let report = || -> Result<()> {
                out!("parts {}  links: tagged {}, found in the text {} (not references: {})  footnotes {}  printed pages {} (marked again after themselves, left out: {})  tables {}  pictures {}  other languages {} (in footnotes, marked in the note: {})", st.sections, st.tagged, st.found, st.not_refs, st.notes, st.pages, st.pages_repeated, st.tables, st.pictures, st.langs, st.langs_in_notes);
                out!("the file says: title {:?}, authors {:?}, published {:?}, rights {:?}", book.head.title, book.head.authors, book.head.published, book.head.rights);
                out!("the transcription's slips mended from the printing (--corrections): {}", st.corrected);
                out!("left out: {}", if st.left_out.is_empty() { "nothing".to_string() } else { st.left_out.join("; ") });
                if !st.pictures_missing.is_empty() {
                    out!("pictures left out, their files not given or not found (--pictures): {}", st.pictures_missing.join("; "));
                }
                out!("tagged references without a link: {}", st.bad_refs.len());
                for r in st.bad_refs.iter().take(8) {
                    out!("  {r}");
                }
                out!("styles from the stylesheet's classes: {}  classes written as a style, read as classes: {}  CCEL's <scripture/> marks, left out: {}", st.class_styles, st.class_as_style, st.scripture_marks);
                if !st.classes.is_empty() {
                    out!("classes given no meaning (text kept): {:?}", st.classes);
                }
                Ok(())
            };
            let split = match &commentary_on {
                Some(b) => Some(sheaf_import_commentary::verse_paras::split(&book.sections, b, chapter_title.as_deref().unwrap_or(b))?),
                None => None,
            };
            let report_split = || -> Result<()> {
                if let Some((_, _, vs)) = &split {
                    out!("commentary: chapters {}  entries at verses {}  without a passage {}", vs.chapters, vs.verses, vs.front);
                    out!("entries beginning on the verse the one before ends on: {}", if vs.shared.is_empty() { "none".to_string() } else { vs.shared.join(", ") });
                    out!("verses no entry covers: {}", if vs.uncovered.is_empty() { "none".to_string() } else { vs.uncovered.join(", ") });
                }
                Ok(())
            };
            if contents {
                match &split {
                    Some((entries, also, _)) => {
                        for (e, a) in entries.iter().zip(also) {
                            let words: usize = e.runs.iter().map(|r| r.text.split_whitespace().count()).sum();
                            let at = e.passage.clone().unwrap_or_else(|| e.label.clone());
                            println!("{:>7}  {at}{}", words, a.iter().map(|p| format!(" +{p}")).collect::<String>());
                        }
                    }
                    None => {
                        for s in &book.sections {
                            let words: usize = s.runs.iter().map(|r| r.text.split_whitespace().count()).sum();
                            println!("{:>7}  {}{}", words, "  ".repeat(s.depth), s.title);
                        }
                    }
                }
                report()?;
                report_split()?;
                return Ok(ExitCode::SUCCESS);
            }
            let output = output.context("--output is needed unless --contents")?;
            let title = title.unwrap_or_else(|| book.head.title.clone());
            let authors = if authors.is_empty() { book.head.authors.clone() } else { authors };
            let published = published.unwrap_or_else(|| book.head.published.clone());
            let mut meta: Vec<(String, String)> = [
                ("resource.id", id.as_str()),
                ("resource.version", &revision),
                ("resource.title", &title),
                ("resource.abbreviation", &abbrev),
                ("resource.language", "en"),
                ("license.spdx", &license),
                ("license.notes", &license_notes),
                ("license.permitted_uses", &permitted_uses),
                ("provenance.source", &source),
                ("provenance.revision", &revision),
                ("provenance.converter", concat!("sheaf-import-commentary ", env!("CARGO_PKG_VERSION"))),
                ("text.direction", "ltr"),
                ("text.normalization", "source"),
            ]
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .to_vec();
            for (k, v) in [("book.author", authors.join("; ")), ("book.published", published), ("book.description", book.head.description.clone())] {
                if !v.trim().is_empty() {
                    meta.push((k.into(), v));
                }
            }
            if let Some(a) = attribution {
                meta.push(("license.attribution".into(), a));
            }
            if output.exists() {
                std::fs::remove_file(&output)?;
            }
            let slug = id.rsplit('.').next().unwrap_or(&id).to_ascii_lowercase();
            let w = match &split {
                Some((entries, also, _)) => sheaf_import_commentary::write_passages(entries, also, &book.pictures, &meta, &slug, &output)?,
                None => sheaf_import_commentary::write_book_with(&book.sections, &book.pictures, &meta, &slug, &output)?,
            };
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!("{} {}  runs {}  words {}  links {}  footnotes {} (marks in them {})", if split.is_some() { "entries" } else { "sections" }, w.entries, w.runs, w.words, w.refs, w.footnotes, w.note_marks);
            report()?;
            report_split()?;
        }
        Cmd::Import {
            source: ImportSource::PgSermons { files, output, id, title, abbrev, authors, published, source, revision, license, license_notes, attribution, permitted_uses, no_prose, corrections, headings, misprints, contents },
        } => {
            let t = std::time::Instant::now();
            let corrections = match &corrections {
                Some(p) => sheaf_import_commentary::corrections::read(p)?,
                None => Vec::new(),
            };
            if let Some(c) = corrections.iter().find(|c| c.place == "*") {
                anyhow::bail!("corrections line {}: * rows are for ThML; name the file", c.line);
            }
            let headings = match &headings {
                Some(p) => sheaf_import_commentary::sermons::read_headings(p)?,
                None => Vec::new(),
            };
            let misprints = match &misprints {
                Some(p) => sheaf_import_commentary::sermons::read_misprints(p)?,
                None => Vec::new(),
            };
            let opt = sheaf_import_commentary::sermons::Options { corrections, headings, misprints, no_prose };
            let paths: Vec<&std::path::Path> = files.iter().map(PathBuf::as_path).collect();
            let book = sheaf_import_commentary::sermons::read(&paths, &opt)?;
            let st = &book.stats;
            let report = || -> Result<()> {
                out!("files {}  volumes {}  sermons {}  title pages and notes {}  books' names {}", st.files, st.volumes, st.sermons, st.front, st.groups);
                out!("opened by their text {}  footnotes {}  links found in the text {}  italics {}  dashes {} (long {})  paragraphs with their lines kept {}", st.mottos, st.footnotes, st.found, st.italics, st.dashes, st.long_dashes, st.lines_kept);
                out!("the transcription's slips mended from the printing (--corrections): {}", st.corrected);
                out!("sermons the contents name otherwise than their headings (--headings): {}", st.headings);
                out!("the printing's misprinted references, not linked (--misprints): {}", st.misprints);
                out!("credits: {:?}", book.credits);
                out!("left out (transcribers' separators and END OF VOL.): {}", st.left_out.len());
                for l in &st.left_out {
                    out!("  {l}");
                }
                out!("sermons not opened by their text: {}", st.no_motto.len());
                for l in &st.no_motto {
                    out!("  {l}");
                }
                out!("sermons whose opening text adds passages to the contents': {}", st.motto_differs.len());
                for l in &st.motto_differs {
                    out!("  {l}");
                }
                Ok(())
            };
            if contents {
                for (e, also) in book.entries.iter().zip(&book.also) {
                    let words: usize = e.runs.iter().map(|r| r.text.split_whitespace().count()).sum();
                    let ps: Vec<&str> = e.passage.iter().chain(also).map(String::as_str).collect();
                    println!("{:>7}  {:<40} {}", words, ps.join(" "), e.label);
                }
                report()?;
                return Ok(ExitCode::SUCCESS);
            }
            let output = output.context("--output is needed unless --contents")?;
            let mut meta: Vec<(String, String)> = [
                ("resource.id", id.as_str()),
                ("resource.version", &revision),
                ("resource.title", &title),
                ("resource.abbreviation", &abbrev),
                ("resource.language", "en"),
                ("license.spdx", &license),
                ("license.notes", &license_notes),
                ("license.permitted_uses", &permitted_uses),
                ("provenance.source", &source),
                ("provenance.revision", &revision),
                ("provenance.converter", concat!("sheaf-import-commentary ", env!("CARGO_PKG_VERSION"))),
                ("text.direction", "ltr"),
                ("text.normalization", "source"),
            ]
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .to_vec();
            if !authors.is_empty() {
                meta.push(("book.author".into(), authors.join("; ")));
            }
            if let Some(p) = published {
                meta.push(("book.published".into(), p));
            }
            if !book.credits.is_empty() {
                meta.push(("resource.credits".into(), book.credits.join("\n")));
            }
            if let Some(a) = attribution {
                meta.push(("license.attribution".into(), a));
            }
            if output.exists() {
                std::fs::remove_file(&output)?;
            }
            let slug = id.rsplit('.').next().unwrap_or(&id).to_ascii_lowercase();
            let w = sheaf_import_commentary::write_passages(&book.entries, &book.also, &[], &meta, &slug, &output)?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!("entries {}  runs {}  words {}  links {}  footnotes {} (marks in them {})", w.entries, w.runs, w.words, w.refs, w.footnotes, w.note_marks);
            report()?;
        }
        Cmd::Import {
            source: ImportSource::Poole { files, output, id, abbrev, revisions, kjv, corrections, dump, contents },
        } => {
            use sheaf_import_commentary::poole;
            let t = std::time::Instant::now();
            if revisions.len() != files.len() {
                anyhow::bail!("give a --revision for each volume");
            }
            let mends = match &corrections {
                Some(p) => poole::read_corrections(&std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?, &p.display().to_string())?,
                None => Vec::new(),
            };
            let bible = poole::bible_texts(&Resource::open(&kjv)?)?;
            let texts: Vec<String> = files.iter().map(|f| std::fs::read_to_string(f).with_context(|| format!("reading {}", f.display()))).collect::<Result<_>>()?;
            let names: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
            let vols: Vec<(&str, &str)> = texts.iter().map(String::as_str).zip(names.iter().map(String::as_str)).collect();
            let book = poole::read(&vols, &bible, &mends)?;
            if let Some(d) = &dump {
                let mut s = String::new();
                for (k, w, x) in &book.dump {
                    s.push_str(&format!("{k}\t{w}\t{x}\n"));
                }
                std::fs::write(d, s)?;
                out!("wrote {}", d.display());
            }
            out!("entries {}", book.entries.len());
            out!("missing from the transcription: {}", book.missing.len());
            for m in &book.missing {
                out!("  {m}");
            }
            out!("paragraphs numbered as another verse, placed by their text: {}", book.placed.len());
            for m in &book.placed {
                out!("  {m}");
            }
            for (k, n) in &book.counts {
                out!("  {k}: {n}");
            }
            if !book.problems.is_empty() {
                for p in &book.problems {
                    out!("problem: {p}");
                }
                anyhow::bail!("{} problem(s); nothing written", book.problems.len());
            }
            if contents {
                return Ok(ExitCode::SUCCESS);
            }
            let output = output.context("--output is needed unless --contents")?;
            if output.exists() {
                std::fs::remove_file(&output)?;
            }
            let meta = poole::meta(&id, &abbrev, &revisions);
            let w = sheaf_import_commentary::write(&book.entries, &meta, "poole", &output)?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!("entries {}  runs {}  words {}  links {}  footnotes {} (marks in them {})", w.entries, w.runs, w.words, w.refs, w.footnotes, w.note_marks);
            if !w.uncovered.is_empty() {
                out!("KJV verses with no entry: {}", w.uncovered.len());
            }
        }
        Cmd::Import {
            source: ImportSource::Trapp { files, output, id, abbrev, revisions, kjv, corrections, verses, dump, contents },
        } => {
            use sheaf_import_commentary::{poole, trapp};
            let t = std::time::Instant::now();
            if revisions.len() != files.len() {
                anyhow::bail!("give a --revision for each volume");
            }
            let mends = match &corrections {
                Some(p) => poole::read_corrections(&std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?, &p.display().to_string())?,
                None => Vec::new(),
            };
            let bible = trapp::bible_texts(&Resource::open(&kjv)?)?;
            let texts: Vec<String> = files.iter().map(|f| std::fs::read_to_string(f).with_context(|| format!("reading {}", f.display()))).collect::<Result<_>>()?;
            let names: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
            let vols: Vec<(&str, &str)> = texts.iter().map(String::as_str).zip(names.iter().map(String::as_str)).collect();
            let numbers = match &verses {
                Some(p) => trapp::read_numbers(&std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?, &p.display().to_string())?,
                None => Vec::new(),
            };
            let book = trapp::read(&vols, &bible, &mends, &numbers)?;
            if let Some(d) = &dump {
                let mut s = String::new();
                for (k, w, x) in &book.dump {
                    s.push_str(&format!("{k}\t{w}\t{x}\n"));
                }
                std::fs::write(d, s)?;
                out!("wrote {}", d.display());
            }
            out!("entries {}", book.entries.len());
            out!("not in the transcriptions: {}", book.missing.len());
            for m in &book.missing {
                out!("  {m}");
            }
            out!("paragraphs placed by the words they quote: {}", book.placed.len());
            for m in &book.placed {
                out!("  {m}");
            }
            for (k, n) in &book.counts {
                out!("  {k}: {n}");
            }
            if !book.problems.is_empty() {
                for p in &book.problems {
                    out!("problem: {p}");
                }
                anyhow::bail!("{} problem(s); nothing written", book.problems.len());
            }
            if contents {
                return Ok(ExitCode::SUCCESS);
            }
            let output = output.context("--output is needed unless --contents")?;
            if output.exists() {
                std::fs::remove_file(&output)?;
            }
            let meta = trapp::meta(&id, &abbrev, &revisions);
            let w = sheaf_import_commentary::write(&book.entries, &meta, "trapp", &output)?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!("entries {}  runs {}  words {}  links {}  footnotes {} (marks in them {})", w.entries, w.runs, w.words, w.refs, w.footnotes, w.note_marks);
            if !w.uncovered.is_empty() {
                out!("KJV verses with no entry: {}", w.uncovered.len());
            }
        }
        Cmd::Import {
            source: ImportSource::Thml { files, output, id, title, abbrev, source, revision, license, license_notes, attribution, permitted_uses, corrections, pictures },
        } => {
            let t = std::time::Instant::now();
            let fixes: Vec<(String, String)> = match &corrections {
                None => vec![],
                Some(p) => std::fs::read_to_string(p)
                    .with_context(|| format!("reading {}", p.display()))?
                    .lines()
                    .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
                    .map(|l| l.split_once('\t').map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).with_context(|| format!("corrections: no tab in {l:?}")))
                    .collect::<Result<_>>()?,
            };
            let paths: Vec<&std::path::Path> = files.iter().map(PathBuf::as_path).collect();
            let (entries, pics, st) = sheaf_import_commentary::thml::read_with_pictures(&paths, &fixes, pictures.as_deref())?;
            let mut meta: Vec<(String, String)> = [
                ("resource.id", id.as_str()),
                ("resource.version", &revision),
                ("resource.title", &title),
                ("resource.abbreviation", &abbrev),
                ("resource.language", "en"),
                ("license.spdx", &license),
                ("license.notes", &license_notes),
                ("license.permitted_uses", &permitted_uses),
                ("provenance.source", &source),
                ("provenance.revision", &revision),
                ("provenance.converter", concat!("sheaf-import-commentary ", env!("CARGO_PKG_VERSION"))),
                ("text.direction", "ltr"),
                ("text.normalization", "source"),
            ]
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .to_vec();
            if let Some(a) = attribution {
                meta.push(("license.attribution".into(), a));
            }
            let slug = id.rsplit('.').next().unwrap_or(&id).to_ascii_lowercase();
            let w = sheaf_import_commentary::write_with(&entries, &pics, &meta, &slug, &output)?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!("sections {}  entries {}  runs {}  words {}  refs {}  footnotes {} (marks in them {})", st.sections, w.entries, w.runs, w.words, w.refs, w.footnotes, w.note_marks);
            out!("rights stated in the files: {:?}", st.rights);
            out!("sections left out by a correction: {:?}", st.left_out);
            out!("parts without a passage: {:?}", st.front_matter);
            if st.pictures > 0 {
                out!("pictures placed: {} ({} files)", st.pictures, pics.len());
            }
            if !st.pictures_missing.is_empty() {
                out!("pictures left out, their files not given or not found (--pictures): {}", st.pictures_missing.join("; "));
            }
            if w.tables + w.pages > 0 {
                out!("tables: {}  printed page numbers: {}", w.tables, w.pages);
            }
            out!("cited references without a link: {}", st.bad_refs.len());
            for r in st.bad_refs.iter().take(8) {
                out!("  {r}");
            }
            out!("verses in no section: {} {}", w.uncovered.len(), w.uncovered.iter().take(40).cloned().collect::<Vec<_>>().join(" "));
            if !st.unknown.is_empty() {
                out!("elements passed over: {:?}", st.unknown);
            }
        }
        Cmd::Import {
            source: ImportSource::Usfm { dir, output, ebible, catalog, license, id, title, abbrev, language, source, revision, attribution, license_notes, permitted_uses, map, drop_strongs },
        } => {
            let t = std::time::Instant::now();
            let mut meta = match (&ebible, &catalog) {
                (Some(eid), Some(cat)) => {
                    let csv = std::fs::read_to_string(cat).with_context(|| format!("reading {}", cat.display()))?;
                    let e = sheaf_import_usfm::ebible::find(&csv, eid)?;
                    sheaf_import_usfm::ebible::meta(&e, license.as_deref())?
                }
                _ => {
                    let need = |o: &Option<String>, what: &str| o.clone().ok_or_else(|| anyhow::anyhow!("--{what} is required without --ebible"));
                    let id = need(&id, "id")?;
                    sheaf_import_usfm::Meta {
                        scheme_slug: id.rsplit('.').next().unwrap_or(&id).to_lowercase(),
                        title: need(&title, "title")?,
                        abbreviation: need(&abbrev, "abbrev")?,
                        license_spdx: need(&license, "license")?,
                        source: need(&source, "source")?,
                        id,
                        language: language.clone(),
                        license_notes: None,
                        attribution: None,
                        permitted_uses: permitted_uses.clone(),
                        revision: revision.clone(),
                        ref_map: vec![],
                        drop_strongs: None,
                    }
                }
            };
            if let Some(a) = attribution {
                meta.attribution = Some(a);
            }
            if let Some(n) = license_notes {
                meta.license_notes = Some(n);
            }
            if let Some(a) = abbrev {
                meta.abbreviation = a;
            }
            meta.drop_strongs = drop_strongs;
            if let Some(p) = &map {
                meta.ref_map = sheaf_core::bible::parse_ref_map(&std::fs::read_to_string(p)?)?;
            }
            let files = sheaf_import_usfm::usfm_files(&dir)?;
            let stats = sheaf_import_usfm::import(&files, &meta, &output).context("USFM import failed")?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}: {} ({}), {}", output.display(), size as f64 / 1e6, t.elapsed(), meta.title, meta.abbreviation, meta.license_spdx);
            out!(
                "books {}  chapters {}  verses {} ({} empty)  words {}  strongs {}  footnotes {}  crossrefs {}  headings {}",
                stats.books, stats.chapters, stats.verses, stats.empty_verses, stats.tokens, stats.strongs, stats.footnotes, stats.crossrefs, stats.headings
            );
            out!("versification: {}", stats.versification);
            if !stats.unmapped_chapters.is_empty() {
                out!("  {} verses mapped to bible.kjv; {} chapters not mapped: {}", stats.mapped_verses, stats.unmapped_chapters.len(), stats.unmapped_chapters.iter().take(30).cloned().collect::<Vec<_>>().join(", "));
            }
            for f in &stats.skipped_files {
                out!("  skipped {f}");
            }
            if stats.heading_notes > 0 {
                out!("  notes in headings, kept with them: {}", stats.heading_notes);
            }
            if !stats.skipped_spans.is_empty() {
                out!("  LEFT OUT, text of character styles: {:?}", stats.skipped_spans);
            }
            if stats.intros > 0 || !stats.parts.is_empty() {
                out!("  titles and introductions: {} books  front and back matter: {}", stats.intros, if stats.parts.is_empty() { "none".to_string() } else { stats.parts.join(", ") });
            }
            if stats.chapter_intros > 0 {
                out!("  chapter summaries: {}", stats.chapter_intros);
            }
            if !stats.skipped_lines.is_empty() {
                out!("  lines left out (no text to read), by marker: {:?}", stats.skipped_lines);
            }
            if !stats.unknown_markers.is_empty() {
                out!("  unknown markers (text kept): {:?}", stats.unknown_markers);
            }
            for x in stats.text_outside_verses.iter().take(10) {
                out!("  text outside any verse: {x}");
            }
            if stats.text_outside_verses.len() > 10 {
                out!("  … {} more pieces of text outside verses", stats.text_outside_verses.len() - 10);
            }
        }
        Cmd::Import { source: ImportSource::Lexicon { tbes, output, revision, hebrew_strongs, hebrew_strongs_revision } } => {
            let t = std::time::Instant::now();
            let src = sheaf_import_stepbible::lexicon::LexiconSource {
                tbes: &tbes,
                revision: &revision,
                hebrew_strongs: hebrew_strongs.as_deref().map(|p| (p, hebrew_strongs_revision.as_str())),
            };
            let stats = sheaf_import_stepbible::lexicon::import_lexicon(&src, &output).context("lexicon import failed")?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!(
                "entries: {}  tokens: {}  refs: {}  gloss-only entries: {}  unresolved refs: {}",
                stats.entries,
                stats.tokens,
                stats.refs,
                stats.gloss_only,
                stats.unresolved_refs.len()
            );
            for r in stats.unresolved_refs.iter().take(10) {
                out!("  unresolved ref: {r:?}");
            }
        }
        Cmd::Import { source: ImportSource::Tyndale { dir, output, revision, corrections } } => {
            let t = std::time::Instant::now();
            let fixes: Vec<(String, String, String)> = match &corrections {
                None => vec![],
                Some(p) => std::fs::read_to_string(p)
                    .with_context(|| format!("reading {}", p.display()))?
                    .lines()
                    .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
                    .map(|l| {
                        let f: Vec<&str> = l.split('\t').collect();
                        match f.as_slice() {
                            [a, b, c, ..] => Ok((a.to_string(), b.to_string(), c.trim().to_string())),
                            _ => Err(anyhow::anyhow!("corrections: {l:?} needs three tab-separated columns")),
                        }
                    })
                    .collect::<Result<_>>()?,
            };
            let (pkg, st, w) = sheaf_import_commentary::tyndale::import(&dir, &output, &revision, &fixes).context("Tyndale Open import failed")?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}: {pkg:?}, release {}", output.display(), size as f64 / 1e6, t.elapsed(), st.release);
            out!("items: {:?}", st.items);
            out!("entries {}  runs {}  words {}  refs {}  links {}", w.entries, w.runs, w.words, w.refs, st.links);
            out!("mended: {:?}", st.mended);
            out!("corrected: {}  kept as text by a correction: {}", st.corrected, st.unlinked.len());
            for u in &st.unlinked {
                out!("  {u}");
            }
            out!("moved from the NLT's numbering: {}  Apocrypha (kept as text): {}  links within an article (kept as text): {}", st.renumbered, st.apocrypha, st.anchors);
            if st.tables > 0 {
                out!("charts laid out as tables: {}", st.tables);
            }
            out!("links to items not in the package (kept as text): {}", st.dead_items.len());
            for d in &st.dead_items {
                out!("  {d}");
            }
            out!("left out: {:?}", st.left_out);
            if w.dead_links > 0 {
                out!("links to entries that don't exist (kept as text): {}", w.dead_links);
            }
            if !st.unknown.is_empty() {
                out!("markup not known (text kept): {:?}", st.unknown);
            }
            if pkg == sheaf_import_commentary::tyndale::Package::StudyNotes {
                out!("verses in no entry: {}", w.uncovered.len());
            }
        }
        Cmd::Import { source: ImportSource::Ubs { json, output, revision, check_bibles } } => {
            let t = std::time::Instant::now();
            let src = sheaf_import_ubs::Source { json: &json, revision: &revision, check_bibles: &check_bibles };
            let stats = sheaf_import_ubs::import(&src, &output).context("UBS dictionary import failed")?;
            let size = std::fs::metadata(&output)?.len();
            out!("wrote {} ({:.1} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
            out!(
                "entries: {}  meanings: {}  tokens: {}  references: {} ({} verses)  without Strong's: {}  meanings without a definition: {}  machine-generated: {}",
                stats.entries,
                stats.meanings,
                stats.tokens,
                stats.refs,
                stats.verses,
                stats.without_strongs,
                stats.without_sense,
                stats.ai_generated
            );
            out!(
                "kept: other spellings {}  inflections {}  word formations {}  sub-meanings {}  valencies {}  derived domains {}  links {}  related names {}  see-also {}  in the LXX {}  with Aramaic {}  contributors' notes {}  references with word positions {}  to check by a person {}  indents corrected {}",
                stats.alternate_lemmas,
                stats.inflections,
                stats.constructs,
                stats.sub_meanings,
                stats.valencies,
                stats.domain_sources,
                stats.links,
                stats.related_names,
                stats.cross_references,
                stats.in_lxx,
                stats.aramaic,
                stats.contributor_notes,
                stats.word_positions,
                stats.human_check,
                stats.corrections
            );
            if stats.other_language > 0 {
                out!("notes and glosses in other languages, left for UBS's editions in them: {}", stats.other_language);
            }
            if stats.titles + stats.empty_refs > 0 {
                out!("references to a book's title (no link): {}  empty references skipped: {}", stats.titles, stats.empty_refs);
            }
            match &stats.checked_against {
                Some(b) => out!("every cited verse exists in {b}"),
                None => out!("references NOT checked against a Bible (--check-bible)"),
            }
            for (m, n) in &stats.unknown_markup {
                out!("  markup kept as text: {m:?} ×{n}");
            }
        }
        Cmd::Fetch { url, output, tor, proxy, max_mb, sha256 } => {
            let proxy = if tor {
                Some(sheaf_fetch::detect_tor().context("no Tor found on 127.0.0.1:9050 or 9150: start Orbot, the tor service or Tor Browser")?)
            } else {
                proxy
            };
            if let Some(p) = proxy {
                out!("using the SOCKS proxy at {p}");
            }
            let f = sheaf_fetch::Fetcher::new(sheaf_fetch::Options { proxy, ..Default::default() }).context("could not start the fetcher")?;
            let t = std::time::Instant::now();
            let n = match sha256 {
                Some(h) => {
                    let bytes = f.fetch_bytes(&url, max_mb << 20).context("download failed")?;
                    use sha2::Digest as _;
                    let got = sha2::Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect::<String>();
                    if got != h.to_lowercase() {
                        bail!("SHA-256 mismatch: expected {h}, got {got}");
                    }
                    std::fs::write(&output, &bytes)?;
                    bytes.len() as u64
                }
                None => f.fetch_to_file(&url, &output, max_mb << 20, None).context("download failed")?,
            };
            out!("fetched {n} bytes to {} in {:.1?}", output.display(), t.elapsed());
        }
        Cmd::Info { file } => {
            let r = Resource::open(&file)?;
            for (k, v) in r.all_meta()? {
                out!("{k:32} {v}");
            }
            out!("\nverses: {}", r.verse_count()?);
            for (s, n) in r.stream_counts()? {
                out!("tokens[{s}]: {n}");
            }
            out!("\nlayers:");
            for (id, kind, desc, n) in r.layers()? {
                out!("  {id:16} {kind:10} {n:>8}  {desc}");
            }
            let pictures = r.media_list()?;
            if !pictures.is_empty() {
                let bytes: i64 = r.sql().query_row("SELECT sum(length(data)) FROM sheaf_media", [], |x| x.get(0))?;
                out!("\npictures: {} ({:.1} MB)", pictures.len(), bytes as f64 / 1e6);
            }
        }
        Cmd::Verse { file, reference, scheme, words } => {
            let r = Resource::open(&file)?;
            let own = r.versification()?;
            let scheme = scheme.unwrap_or(own.clone());
            let vref = parse_verse(&reference)?;
            let verses = r.verses(&scheme, &vref)?;
            for v in &verses {
                let label = if v.ref_ == vref.osis() && scheme == own { v.ref_.clone() } else { format!("{} ({own}; asked {} in {scheme})", v.ref_, vref.osis()) };
                out!("{label}\n{}", v.text());
                if v.tokens.is_empty() {
                    out!("  (this verse number has no text in this resource)");
                }
                let alt: Vec<_> = v.tokens.iter().filter(|t| t.stream == "alt").collect();
                if v.text().is_empty() && !alt.is_empty() {
                    out!("  (not in the main edition's text)");
                }
                if !alt.is_empty() {
                    let mut by_editions: Vec<(String, Vec<&str>)> = Vec::new();
                    for t in &alt {
                        let eds = r.token_values("editions", t.pos)?.join("+");
                        match by_editions.last_mut() {
                            Some((e, ws)) if *e == eds => ws.push(&t.text),
                            _ => by_editions.push((eds, vec![&t.text])),
                        }
                    }
                    for (eds, ws) in by_editions {
                        out!("  [other editions: {eds}] {}", ws.join(" "));
                    }
                }
                if words {
                    let layer_ids: Vec<String> = r.layers()?.into_iter().map(|l| l.0).filter(|l| l != "lang").collect();
                    for t in &v.tokens {
                        let mut parts = Vec::new();
                        for l in &layer_ids {
                            let vals = r.token_values(l, t.pos)?;
                            if !vals.is_empty() {
                                let joined = vals.join(",");
                                let short: String = joined.chars().take(60).collect();
                                parts.push(format!("{l}={short}"));
                            }
                        }
                        out!("  {:16} {:5} {:14} {}", t.tid, t.stream, t.text, parts.join("  "));
                    }
                }
                for rd in r.readings(v.first_pos, v.last_pos)? {
                    let join = |ts: &[sheaf_core::Token]| ts.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
                    out!("  [{}] written: {}  read: {}", rd.kind, or_dash(&join(&rd.base)), or_dash(&join(&rd.alt)));
                }
            }
        }
        Cmd::Find { file, value, layer, limit } => {
            let r = Resource::open(&file)?;
            let hits = r.find_token_attr(&layer, &value)?;
            let main = hits.iter().filter(|h| h.stream == "main").count();
            let verses: std::collections::BTreeSet<_> = hits.iter().filter(|h| h.stream == "main").map(|h| h.ref_.as_str()).collect();
            out!("{layer}={value}: {main} tokens in main text ({} verses); {} in other streams", verses.len(), hits.len() - main);
            for h in hits.iter().take(limit) {
                out!("  {:12} {:5} {:16} {}", h.ref_, h.stream, h.tid, h.text);
            }
            if hits.len() > limit {
                out!("  … {} more", hits.len() - limit);
            }
        }
        Cmd::Map { file, reference, from, to } => {
            let r = Resource::open(&file)?;
            let vref = parse_verse(&reference)?;
            for m in r.map_ref(&from, &to, &vref.osis())? {
                out!("{} {} -> {} {} ({})", from, vref.osis(), m.scheme, m.ref_, m.kind);
            }
        }
        Cmd::Index { file, search_layers, layers, fts, drop } => {
            let t = std::time::Instant::now();
            let before = std::fs::metadata(&file)?.len();
            let names = if drop {
                sheaf_core::drop_indexes(&file)?
            } else {
                sheaf_core::build_indexes(&file, &sheaf_core::IndexPlan { search_layers, layers, fts })?
            };
            let after = std::fs::metadata(&file)?.len();
            out!("{} {:?} in {:.1?}; file {:.1} MB -> {:.1} MB", if drop { "dropped" } else { "built" }, names, t.elapsed(), before as f64 / 1e6, after as f64 / 1e6);
        }
        Cmd::Pack { file, output, keys, sequence, level, certs } => {
            let t = std::time::Instant::now();
            let secrets: Vec<sheaf_pack::SecretKey> = keys.iter().map(|k| sheaf_pack::SecretKey::load(k)).collect::<Result<_, _>>()?;
            let refs: Vec<&sheaf_pack::SecretKey> = secrets.iter().collect();
            let certs: Vec<sheaf_pack::Certificate> = certs.iter().map(|c| sheaf_pack::Certificate::load(c)).collect::<Result<_, _>>()?;
            let st = sheaf_pack::pack_with_certs(&file, &output, level, sequence, &refs, &certs)?;
            let src = std::fs::metadata(&file)?.len();
            out!(
                "packed {} ({:.1} MB) -> {} ({:.2} MB) in {:.1?}: {} tables, {} rows",
                file.display(), src as f64 / 1e6, output.display(), st.pack_bytes as f64 / 1e6, t.elapsed(), st.tables, st.rows
            );
            out!("content sha256 {}", st.manifest.content_sha256);
            if st.signers.is_empty() {
                out!("unsigned pack: readers add it only as the user's own file, not verified (SPEC §9.3.1); installs refuse it");
            } else {
                out!("signed by: {}", st.signers.join(", "));
            }
        }
        Cmd::Keygen { name, output, root } => {
            let k = sheaf_pack::SecretKey::generate(&name)?;
            let secret = output.with_extension("key");
            let public = output.with_extension("pub");
            if public.exists() {
                anyhow::bail!("{} already exists", public.display());
            }
            k.save(&secret)?;
            let line = if root { k.public().to_root_line() } else { k.public().to_line() };
            std::fs::write(&public, format!("{line}\n"))?;
            out!("secret key: {} (keep offline; mode 0600)", secret.display());
            out!("public key: {} (key id {})", public.display(), sheaf_pack::key_id_hex(&k.public().id()));
            out!("fingerprint: {}", k.public().fingerprint());
            if root {
                out!("a root: certify signing keys with `sheaf cert --root`, and ship the .pub line in apps' trust stores");
            } else {
                out!("add the .pub line to a trust store, or certify it with a root (`sheaf cert`)");
            }
        }
        Cmd::Fingerprint { public } => {
            let store = sheaf_pack::TrustStore::load(&public)?;
            for k in store.trusted_keys().chain(store.roots()) {
                out!("{}  {}", k.fingerprint(), k.name);
            }
        }
        Cmd::Cert { root, subject, roles, output } => {
            let root = sheaf_pack::SecretKey::load(&root)?;
            let text = std::fs::read_to_string(&subject)?;
            let line = text.lines().find(|l| l.starts_with("sheaf-key ")).with_context(|| format!("no sheaf-key line in {}", subject.display()))?;
            let store = sheaf_pack::TrustStore::parse(line)?;
            let key = store.trusted_keys().next().context("no key")?.clone();
            let roles: Vec<&str> = roles.iter().map(String::as_str).collect();
            let cert = sheaf_pack::Certificate::issue(&root, &key, &roles)?;
            if output.exists() {
                anyhow::bail!("{} already exists", output.display());
            }
            std::fs::write(&output, format!("{}\n", cert.to_line()))?;
            out!("certified {} ({}) for {} by {}: {}", key.name, sheaf_pack::key_id_hex(&key.id()), roles.join(", "), root.name, output.display());
        }
        Cmd::TrustUpdate(TrustUpdateCmd::Build { roots, sequence, note, mut lines, lines_from, output }) => {
            for f in lines_from {
                lines.extend(std::fs::read_to_string(&f)?.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string));
            }
            let secrets: Vec<sheaf_pack::SecretKey> = roots.iter().map(|k| sheaf_pack::SecretKey::load(k)).collect::<Result<_, _>>()?;
            let refs: Vec<&sheaf_pack::SecretKey> = secrets.iter().collect();
            let u = sheaf_pack::trust_update::TrustUpdate { update_format: 1, sequence, note, lines };
            sheaf_pack::trust_update::build(&u, &refs, &output)?;
            out!("wrote trust update {} ({} lines) to {}", u.sequence, u.lines.len(), output.display());
        }
        Cmd::TrustUpdate(TrustUpdateCmd::Show { file, trust }) => {
            let store = sheaf_pack::TrustStore::load(&trust)?;
            let v = sheaf_pack::trust_update::read(&file, &store)?;
            out!("trust update {} signed by {}: {}", v.update.sequence, v.signers.iter().map(|(id, n)| format!("{n} ({id})")).collect::<Vec<_>>().join(", "), v.update.note);
            for l in &v.update.lines {
                out!("  {l}");
            }
        }
        Cmd::TrustUpdate(TrustUpdateCmd::Apply { file, trust }) => {
            let text = std::fs::read_to_string(&trust)?;
            let store = sheaf_pack::TrustStore::parse(&text)?;
            let v = sheaf_pack::trust_update::read(&file, &store)?;
            let new = sheaf_pack::trust_update::apply(&text, &v);
            let added = new.lines().count().saturating_sub(text.lines().count());
            let tmp = trust.with_extension("new");
            std::fs::write(&tmp, &new)?;
            std::fs::rename(&tmp, &trust)?;
            out!("applied trust update {} to {} ({} lines added). Note: this tool does not track sequence numbers; apps should refuse older updates.", v.update.sequence, trust.display(), added);
        }
        Cmd::Sign { pack, key, output } => {
            let k = sheaf_pack::SecretKey::load(&key)?;
            let out = output.unwrap_or_else(|| pack.clone());
            sheaf_pack::add_signature(&pack, &out, &k)?;
            out!("added signature by {} ({}) -> {}", k.name, sheaf_pack::key_id_hex(&k.public().id()), out.display());
        }
        Cmd::Verify { pack, trust } => {
            let store = sheaf_pack::TrustStore::load(&trust)?;
            let v = sheaf_pack::verify(&pack, &store)?;
            let m = &v.manifest;
            out!("OK: {} {} (sequence {}) — {}", m.resource_id, m.resource_version, m.sequence, m.resource_title);
            out!("  signed by trusted: {}", v.trusted_signers.join(", "));
            if !v.unknown_signers.is_empty() {
                out!("  also signed by unknown keys: {}", v.unknown_signers.join(", "));
            }
            if !v.revoked_signers.is_empty() {
                out!("  also signed by REVOKED keys: {}", v.revoked_signers.join(", "));
            }
            out!("  license {}; content sha256 {}", m.license_spdx, m.content_sha256);
        }
        Cmd::Install { pack, output, trust, allow_unsigned, replace } => {
            let t = std::time::Instant::now();
            let store = match &trust {
                Some(p) => sheaf_pack::TrustStore::load(p)?,
                None if allow_unsigned => sheaf_pack::TrustStore::default(),
                None => anyhow::bail!("--trust is required (or --allow-unsigned for development)"),
            };
            let r = sheaf_pack::install(&pack, &output, &sheaf_pack::InstallOptions { trust: &store, allow_unsigned, replace })?;
            let m = &r.verified.manifest;
            let size = std::fs::metadata(&output)?.len();
            out!("installed {} {} -> {} ({:.1} MB) in {:.1?}", m.resource_id, m.resource_version, output.display(), size as f64 / 1e6, t.elapsed());
            if r.verified.trusted_signers.is_empty() {
                out!("  WARNING: no trusted signature (installed because of --allow-unsigned)");
            } else {
                out!("  signed by: {}", r.verified.trusted_signers.join(", "));
            }
            out!("  content verified: sha256 {}", m.content_sha256);
        }
        Cmd::Repo { cmd } => match cmd {
            RepoCmd::Build { packs, output, name, keys, sequence, certs } => {
                let secrets: Vec<sheaf_pack::SecretKey> = keys.iter().map(|k| sheaf_pack::SecretKey::load(k)).collect::<Result<_, _>>()?;
                let refs: Vec<&sheaf_pack::SecretKey> = secrets.iter().collect();
                let certs: Vec<sheaf_pack::Certificate> = certs.iter().map(|c| sheaf_pack::Certificate::load(c)).collect::<Result<_, _>>()?;
                let idx = sheaf_pack::repo::build_with_certs(&packs, &output, &name, sequence, &refs, &certs)?;
                out!("built repository {} (index sequence {}) in {}: {} packs", idx.repo_name, idx.sequence, output.display(), idx.packs.len());
                for e in &idx.packs {
                    out!("  {:40} {:24} {:>8.2} MB  {}", e.resource_id, e.resource_version, e.pack_bytes as f64 / 1e6, e.file);
                }
            }
            RepoCmd::Update { current, output, add, remove, name, trust_update, keys, sequence, certs } => {
                let secrets: Vec<sheaf_pack::SecretKey> = keys.iter().map(|k| sheaf_pack::SecretKey::load(k)).collect::<Result<_, _>>()?;
                let refs: Vec<&sheaf_pack::SecretKey> = secrets.iter().collect();
                let certs: Vec<sheaf_pack::Certificate> = certs.iter().map(|c| sheaf_pack::Certificate::load(c)).collect::<Result<_, _>>()?;
                let change = sheaf_pack::repo::Update { add: &add, remove: &remove, name: name.as_deref(), trust_update: trust_update.as_deref() };
                let idx = sheaf_pack::repo::update(&current, &output, &change, sequence, &refs, &certs)?;
                out!("updated repository {} to index sequence {} in {}: {} packs", idx.repo_name, idx.sequence, output.display(), idx.packs.len());
                for e in &idx.packs {
                    out!("  {:40} {:24} {:>8.2} MB  {}", e.resource_id, e.resource_version, e.pack_bytes as f64 / 1e6, e.file);
                }
            }
            RepoCmd::List { repo, trust } => {
                let store = sheaf_pack::TrustStore::load(&trust)?;
                let v = sheaf_pack::repo::read_index(&repo, &store, 0)?;
                out!("{} (index sequence {}), signed by {}", v.index.repo_name, v.index.sequence, v.trusted_signers.join(", "));
                for e in &v.index.packs {
                    out!("  {:40} {:24} {:>8.2} MB  {}  [{}]", e.resource_id, e.resource_version, e.pack_bytes as f64 / 1e6, e.license_spdx, e.resource_title);
                }
            }
            RepoCmd::Verify { repo, trust, min_sequence } => {
                let store = sheaf_pack::TrustStore::load(&trust)?;
                let r = sheaf_pack::repo::verify_repo(&repo, &store, min_sequence)?;
                out!("index OK: {} (sequence {}), signed by {}", r.index.index.repo_name, r.index.index.sequence, r.index.trusted_signers.join(", "));
                for (id, ver, signers) in &r.ok {
                    out!("  OK   {id} {ver} — signed by {}", signers.join(", "));
                }
                for (file, why) in &r.problems {
                    out!("  FAIL {file}: {why}");
                }
                if !r.problems.is_empty() {
                    anyhow::bail!("{} pack(s) failed verification", r.problems.len());
                }
            }
            RepoCmd::Install { repo, resource_id, output, trust, replace, min_sequence } => {
                let store = sheaf_pack::TrustStore::load(&trust)?;
                let r = sheaf_pack::repo::install_from_repo(&repo, &resource_id, &output, &sheaf_pack::InstallOptions { trust: &store, allow_unsigned: false, replace }, min_sequence)?;
                let m = &r.verified.manifest;
                out!("installed {} {} -> {}; signed by {}", m.resource_id, m.resource_version, output.display(), r.verified.trusted_signers.join(", "));
            }
        },
        Cmd::Search { file, words, limit } => {
            let r = Resource::open(&file)?;
            let t = std::time::Instant::now();
            let ws: Vec<&str> = words.iter().map(String::as_str).collect();
            let refs = r.search_words(&ws)?;
            out!("{} verses in {:.1?}", refs.len(), t.elapsed());
            for vref in refs.iter().take(limit) {
                let v = r.verse_exact(&r.versification()?, vref)?;
                out!("  {vref:12} {}", v.text());
            }
        }
        Cmd::SetId { file, output, id, targets } => {
            let done = sheaf_core::with_new_id(&file, &output, &id, &targets)?;
            let problems = Resource::open(&output)?.validate()?;
            if !problems.is_empty() {
                let _ = std::fs::remove_file(&output);
                for p in &problems {
                    out!("problem: {p}");
                }
                bail!("{} problem(s) found; {} not written", problems.len(), output.display());
            }
            out!("{} -> {}: {} is now {id}", file.display(), output.display(), done.old_id);
            for (old, new, n) in &done.targets {
                out!("  alignment target {old} -> {new} ({n} places)");
            }
        }
        Cmd::Validate { file } => {
            let r = Resource::open(&file)?;
            let problems = r.validate()?;
            if problems.is_empty() {
                out!("{}: valid", file.display());
            } else {
                for p in &problems {
                    out!("problem: {p}");
                }
                bail!("{} problem(s) found", problems.len());
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn parse_rename(s: &str) -> std::result::Result<(String, String), String> {
    match s.split_once('=') {
        Some((old, new)) if !old.is_empty() && !new.is_empty() => Ok((old.to_string(), new.to_string())),
        _ => Err(format!("{s:?}: expected OLD=NEW")),
    }
}

fn or_dash(s: &str) -> &str {
    if s.is_empty() { "—" } else { s }
}

/// Write a confession or catechism and say what it holds.
fn confession(doc: &sheaf_import_confessions::Doc, slug: &str, output: &std::path::Path) -> Result<()> {
    let t = std::time::Instant::now();
    let w = doc.write(slug, output)?;
    let size = std::fs::metadata(output)?.len();
    out!("wrote {} ({:.2} MB) in {:.1?}", output.display(), size as f64 / 1e6, t.elapsed());
    out!("sections {}  runs {}  words {}  links {}  footnotes {} (marks in them {})  pages {}", w.entries, w.runs, w.words, w.refs, w.footnotes, w.note_marks, w.pages);
    for (what, n) in &doc.report {
        out!("  {what}: {n}");
    }
    if w.dead_links > 0 {
        std::fs::remove_file(output)?;
        anyhow::bail!("{} references could not be linked; nothing written", w.dead_links);
    }
    Ok(())
}
