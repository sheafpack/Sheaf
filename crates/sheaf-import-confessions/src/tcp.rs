//! Confessions transcribed by the Text Creation Partnership from Early
//! English Books Online (TEI P5, released under CC0 1.0), each a
//! resource of its own: the Second London Baptist Confession (1677), the
//! First London Baptist Confession (1646) and the Savoy Declaration
//! (1658, printed 1659).
//!
//! The markup is read strictly, as in [`crate::schaff`]: every element,
//! attribute, glyph and gap is named here, and one not known yet fails
//! the import. The text keeps the printers' spelling, capitals and
//! italics; the long s is printed as `s` (counted), words broken at a
//! line's end are joined, and letters the transcribers couldn't read are
//! `•` unless another printing shows them (`TEXT`).
//!
//! Proofs printed in the margin, by a letter in the text, are footnotes
//! on the word before the letter. A proof is kept as printed when its
//! references are found in it as in running prose (`sheaf_refs::prose`,
//! which reads the printers' `Rom. 1. 19, 20`) and every number in it is
//! read; otherwise it is read through its margin's conventions
//! ([`margin_reading`]) or `READINGS`, and written out as references.

use std::collections::BTreeMap;

use sheaf_import_commentary::{NoteBuilder, RunBuilder, Section};

use crate::schaff::{El, Node, parse};
use crate::{Doc, Error, Naming, Result, bad};

type Counts = BTreeMap<String, usize>;

fn count(c: &mut Counts, what: &str, n: usize) {
    if n > 0 {
        *c.entry(what.to_string()).or_default() += n;
    }
}

// ----------------------------------------------------------------------
// The documents

/// How a division of the body is cited.
pub struct Cited {
    /// The division's `type` and, among divisions of that type, which one
    /// (0 for the first).
    pub div: &'static str,
    pub index: usize,
    /// What its numbers are cited with (`P.` for `P.3`), empty for none.
    pub label: &'static str,
    /// How many numbered parts it has: chapters, articles or paragraphs.
    pub count: u32,
}

pub struct DocDef {
    pub key: &'static str,
    /// The TCP's id (`A34255`): the file's name and its repository's.
    pub tcp: &'static str,
    pub title: &'static str,
    pub year: &'static str,
    pub description: &'static str,
    /// The divisions with numbered parts.
    pub cited: &'static [Cited],
    /// Table columns printed in Latin: (the division's type, the column).
    pub latin: &'static [(&'static str, usize)],
    /// The other printing or keying slips and unread letters are mended
    /// from (`TEXT`), and readings checked against (`READINGS`).
    pub witness: &'static str,
}

pub const DOCS: &[DocDef] = &[
    DocDef {
        key: "second-london-1677",
        tcp: "A34255",
        title: "The Second London Baptist Confession of Faith (1677)",
        year: "1677",
        description: "The confession put forth in 1677 by the elders and brethren of many congregations of Christians baptized upon profession of their faith, in London and the country: the Westminster Confession revised by Particular Baptists, and the confession their General Assembly owned in 1689 (\"the 1689\"). With its preface to the reader, its Scripture proofs in the margin, and its Appendix concerning Baptism. Chapters are cited by their number (10), paragraphs by chapter and number (10.1).",
        cited: &[Cited { div: "chapter", index: 0, label: "", count: 32 }],
        latin: &[("appendix", 0)],
        witness: "the printing of 1688 (Underhill's reprint, 1854)",
    },
    DocDef {
        key: "first-london-1646",
        tcp: "A80328",
        title: "The First London Baptist Confession of Faith (1646)",
        year: "1646",
        description: "The confession of seven congregations or churches of Christ in London, commonly though unjustly called Anabaptists, first printed in 1644; this is its second impression, corrected and enlarged, of 1646, with its dedication to Parliament, its preface and its Scripture proofs in the margin. Its 52 articles are cited by their number (25).",
        cited: &[Cited { div: "article", index: 0, label: "", count: 52 }],
        latin: &[],
        witness: "Underhill's reprint (1854)",
    },
    DocDef {
        key: "savoy",
        tcp: "A89790",
        title: "The Savoy Declaration of Faith and Order (1658)",
        year: "1658",
        description: "A declaration of the faith and order owned and practised in the Congregational churches in England, agreed upon by their elders and messengers at the Savoy, 12 October 1658: its preface, the Westminster Confession as the Congregationalists revised it, and the order appointed by Christ for his churches (\"the Platform\"). Chapters are cited by their number (20) and paragraphs by chapter and number (20.1); the Platform's paragraphs by P. and theirs (P.3).",
        cited: &[Cited { div: "chapter", index: 0, label: "", count: 32 }, Cited { div: "platform", index: 0, label: "P.", count: 30 }],
        latin: &[],
        witness: "John Field's printing of 1659 and the printing of 1688 (TCP A52591, A52593)",
    },
];

/// Transcription slips and unread letters mended from another printing:
/// (document, as transcribed, as printed). Each must match exactly once.
const TEXT: &[(&str, &str, &str)] = &[
    // a letter the transcribers couldn't read; the printing of 1688
    // (Underhill's reprint, 1854) has "Luke i. 74, 75"
    ("second-london-1677", "Luk. •. 74", "Luk. 1. 74"),
    // "Kom." for "Rom." (Underhill: "Rom. vi. 5, 6")
    ("second-london-1677", "Kom. 6. 5 6.", "Rom. 6. 5 6."),
    // letters misread, dropped or doubled and words run together, found
    // by `scan-words` against the printing of 1688 (Underhill's reprint).
    // Its modern spellings aren't followed (`perswaded`, `vertue`,
    // `som`, `administed`, `superrogate` are kept), nor words joined at a
    // line's end that it prints with a hyphen (`coworking`).
    ("second-london-1677", "deceitsulness", "deceitfulness"),
    ("second-london-1677", "them sit unto", "them fit unto"),
    ("second-london-1677", "com. mon", "common"),
    ("second-london-1677", "withou sin", "without sin"),
    ("second-london-1677", "Righteousnnss", "Righteousness"),
    ("second-london-1677", "decreeto", "decree to"),
    ("second-london-1677", "New Tement", "New Testament"),
    ("second-london-1677", "abare", "a bare"),
    ("second-london-1677", "for eever", "for ever"),
    ("second-london-1677", "wihtout", "without"),
    ("second-london-1677", "wordly", "worldly"),
    ("second-london-1677", "Aqraham", "Abraham"),
    ("second-london-1677", "maies", "males"),
    ("second-london-1677", "withthee", "with thee"),
    ("second-london-1677", "ther fathers", "their fathers"),
    ("second-london-1677", "instaruct", "instruct"),
    // article 43 headed "LXIII." (the printer's slip or the transcribers');
    // Underhill's reprint (1854) has "XLIII."
    ("first-london-1646", "LXIII.", "XLIII."),
    // Underhill: "1 Cor. ii. 12" (for "Acts … & 18. •" he has "xviii."
    // alone, so that one stays unread)
    ("first-london-1646", "1 Cor. 2. 1•.", "1 Cor. 2. 12."),
    // found by `scan-words` against Underhill (whose modern spellings
    // aren't followed)
    ("first-london-1646", "barmlesse", "harmlesse"),
    ("first-london-1646", "sedtious", "seditious"),
    ("first-london-1646", "satisfact on", "satisfaction"),
    // John Field's printing of 1659 (TCP A52591) has "CHAP. XX."
    ("savoy", "CHAP. XXs", "CHAP. XX."),
    // letters the transcribers couldn't read, and punctuation they
    // couldn't name (▪), as John Field's printing has them; where his
    // spelling differs, the letters this printing's gap leaves room for
    // ("glorifyed", one letter). Left as they are: "th•" (Field: "that",
    // a word longer than the gap), and ▪ where Field prints no mark.
    ("savoy", "by Preaching▪ refused", "by Preaching, refused"),
    ("savoy", "salvation▪", "salvation,"),
    ("savoy", "other Chur•hes and Assembli•s,", "other Churches and Assemblies,"),
    ("savoy", "uttered 〈…〉 Us", "uttered by Us"),
    ("savoy", "three met▪ do", "three met, do"),
    ("savoy", "both, 〈…〉 the more", "both, to either the more"),
    ("savoy", "he drive• not", "he drives not"),
    ("savoy", "l•k•", "like"),
    ("savoy", "freeness sh•ne", "freeness shone"),
    ("savoy", "People, i• to be", "People, is to be"),
    ("savoy", "one gl••y of", "one glory of"),
    ("savoy", "that fi•st Ch•rch i• said", "that first Church is said"),
    ("savoy", "free▪ when", "free, when"),
    ("savoy", "have sa•led", "have sailed"),
    ("savoy", "vend •heir", "vend their"),
    ("savoy", "Delusi•ns,", "Delusions,"),
    ("savoy", "least t• doubt", "least to doubt"),
    ("savoy", "speciousl• presented", "speciously presented"),
    ("savoy", "aff•ct•onate", "affectionate"),
    ("savoy", "bring•ng home", "bringing home"),
    ("savoy", "heart w•th", "heart with"),
    ("savoy", "the who•e Community", "the whole Community"),
    ("savoy", "reason▪ pre", "reason, pre"),
    ("savoy", "av•rsness", "aversness"),
    ("savoy", "b•nging forth", "bringing forth"),
    ("savoy", "ca•e", "case"),
    ("savoy", "truth▪ he makes", "truth, he makes"),
    ("savoy", "perfected▪ till", "perfected, till"),
    ("savoy", "piecemeal▪ will", "piecemeal, will"),
    ("savoy", "as f•lly", "as fully"),
    ("savoy", "first t•mes:", "first times:"),
    ("savoy", "some▪", "some,"),
    ("savoy", "p•imitive", "primitive"),
    ("savoy", "come▪", "come,"),
    ("savoy", "to Christ▪ and the purity", "to Christ, and the purity"),
    ("savoy", "of hi• Ordinances", "of his Ordinances"),
    ("savoy", "Magistrate▪ Also", "Magistrate. Also"),
    ("savoy", "conformists▪", "conformists,"),
    ("savoy", "Perfection▪ a most", "Perfection, a most"),
    ("savoy", "the wo•ld▪ and", "the world, and"),
    ("savoy", "whe•eby", "whereby"),
    ("savoy", "themselves▪ even", "themselves, even"),
    ("savoy", "sancti••ed, and glori•yed.", "sanctified, and glorifyed."),
    ("savoy", "fulness o• time", "fulness of time"),
    ("savoy", "common In•irmities", "common Infirmities"),
    ("savoy", "hath end•ed", "hath endued"),
    ("savoy", "predestin•ted", "predestinated"),
    ("savoy", "Instructions o• Moral", "Instructions of Moral"),
    ("savoy", "foundation▪ or", "foundation, or"),
    ("savoy", "Jesus Christ▪ to whom", "Jesus Christ, to whom"),
    ("savoy", "CHURCHES▪ And", "CHURCHES, And"),
    ("savoy", "from himsel•", "from himself"),
    ("savoy", "of GOD▪ are", "of GOD, are"),
    // letters misread or run together (`boly`, `Sabhath`, `to sweat`,
    // `exercisesof`), and spaces typed for letters the transcribers
    // couldn't make out (`fi st`), as Field or the printing of 1688 (TCP
    // A52593) has them. Their spellings are this printing's own and kept
    // (`honour`, `dayes`, `superogate`, `Parallel` where Field has
    // `Parable`), and so is `their tlse, Kinds` (Field's page is wanting;
    // probably `use`).
    ("savoy", "Glery", "Glory"),
    ("savoy", "Declarat on", "Declaration"),
    ("savoy", "boly Profession", "holy Profession"),
    ("savoy", "Perfecution", "Persecution"),
    ("savoy", "warcht", "watcht"),
    ("savoy", "thansgiving", "thanksgiving"),
    ("savoy", "utteteth", "uttereth"),
    ("savoy", "commonstream", "common stream"),
    ("savoy", "bufie", "busie"),
    ("savoy", "prophefieth", "prophesieth"),
    ("savoy", "Churchorder", "Church-order"),
    ("savoy", "Powet", "Power"),
    ("savoy", "Eccleasistical", "Ecclesiastical"),
    ("savoy", "estalish", "establish"),
    ("savoy", "satified", "satisfied"),
    ("savoy", "sore-sight", "fore-sight"),
    ("savoy", "sandry", "sundry"),
    ("savoy", "coness", "confess"),
    ("savoy", "unto Cod.", "unto God."),
    ("savoy", "freeeth", "freeth"),
    ("savoy", "Sabhath", "Sabbath"),
    ("savoy", "exercisesof", "exercises of"),
    ("savoy", "afferteth", "asserteth"),
    ("savoy", "to sweat", "to swear"),
    ("savoy", "coroupt", "corrupt"),
    ("savoy", "Synagognes", "Synagogues"),
    ("savoy", "Graee", "Grace"),
    ("savoy", "Deaed", "Dead"),
    ("savoy", "sterngth", "strength"),
    ("savoy", "butto wait", "but to wait"),
    ("savoy", "being seating", "being seated"),
    ("savoy", "glo y", "glory"),
    ("savoy", "fi st admonish", "first admonish"),
    ("savoy", "Ca holique", "Catholique"),
    ("savoy", "Excommun cation", "Excommunication"),
    ("savoy", "Administrat on", "Administration"),
    ("savoy", "inform ng", "informing"),
    // "o•" alone between italics (Field: "the suddenness or length");
    // last, so the other "o•"s are mended first
    ("savoy", " o• ", " or "),
];

/// Letters left out where no other keying has the page (Field's copy
/// of Savoy wants leaves of the Preface; Underhill leaves out the
/// 1646's dedication) and the word can't be another:
/// (document, as transcribed, as mended). Reported apart from `TEXT`.
const SENSE: &[(&str, &str, &str)] = &[
    // the dedication, which Underhill doesn't reprint
    ("first-london-1646", "an thoritie", "authoritie"),
    ("savoy", "d squisition", "disquisition"),
    ("savoy", "est blish", "establish"),
    ("savoy", "the r forther", "their forther"),
    ("savoy", "backwards ess", "backwardness"),
    ("savoy", "untoit", "unto it"),
    ("savoy", "utmo&;st", "utmost"),
    ("savoy", "our d ffering", "our differing"),
    ("savoy", "our d fferences", "our differences"),
    ("savoy", "our s lves", "our selves"),
];

/// Proofs whose printed form neither prose nor the margins' conventions
/// read, with their references, each checked against the document's
/// witness (`DocDef::witness`): (document, the note as printed, its
/// references). Where the print names a verse that exists it is kept;
/// the witness is followed only where a letter couldn't be read or the
/// verse doesn't exist. An empty list keeps the note as printed,
/// unlinked, where the book itself misprints the reference.
const READINGS: &[(&str, &str, &[&str])] = &[
    // a comma for the full stop after the chapter; Underhill: "1 Cor. xi.
    // 13, 14 and ch. xiv. 26 and 40", "1 Cor. xiv. 6, 9, …", "Gal. iii. 9, 14"
    ("second-london-1677", "1 Cor. 11, 13, 14. & ch. 14. 26. & 40.", &["1Cor.11.13", "1Cor.11.14", "1Cor.14.26", "1Cor.14.40"]),
    ("second-london-1677", "1 Cor. 14, 6, 9. 11, 12. 24 28.", &["1Cor.14.6", "1Cor.14.9", "1Cor.14.11", "1Cor.14.12", "1Cor.14.24", "1Cor.14.28"]),
    ("second-london-1677", "Gal. 3, 9: 14.", &["Gal.3.9", "Gal.3.14"]),
    // the full stop after the number of 1 Peter; Underhill: "Isa. xlii. 1 ; 1 Pet. i. 19, 20"
    ("second-london-1677", "Is. 42. 1. 1. Pet. 1. 19, 20.", &["Isa.42.1", "1Pet.1.19", "1Pet.1.20"]),
    // a verse after a semicolon; Underhill: "Col. i. 21, 22"
    ("second-london-1677", "Col. 1. 21; 22. Tit. 3. 4, 5, 6, 7.", &["Col.1.21", "Col.1.22", "Titus.3.4", "Titus.3.5", "Titus.3.6", "Titus.3.7"]),
    // `Phi.` for Philippians; Underhill: "Phil. i. 6"
    ("second-london-1677", "Joh. 10. 28. 29. Phi. 1. 6. 2 Tim. 2. 19. 1 Joh. 2. 19.", &["John.10.28", "John.10.29", "Phil.1.6", "2Tim.2.19", "1John.2.19"]),
    // `Cro.` for Chronicles; Underhill: "2 Chron. vi. 22, 23"
    ("second-london-1677", "2 Cro. 6 22, 23.", &["2Chr.6.22", "2Chr.6.23"]),
    // chapters only: "Rev. ii. and ch. iii."
    ("second-london-1677", "1 Cor. 15. Rev. 2. & ch. 3.", &["1Cor.15", "Rev.2", "Rev.3"]),
    // Jude has one chapter; Underhill: "Jude 6, 7"
    ("second-london-1677", "Jud. 6 7. 1 Pet. 3. 19. Luk. 16. 23, 24.", &["Jude.1.6", "Jude.1.7", "1Pet.3.19", "Luke.16.23", "Luke.16.24"]),
    // the book's own misprints, in 1688 too: Acts 12 has 25 verses, Luke
    // 13 has 35 ("Acts xii. 29, 30"; "Luke xiii. 35, 36")
    ("second-london-1677", "Act. 12. 29. 30.", &[]),
    ("second-london-1677", "Mar. 13. 35, 36, 37 Luk. 13. 35, 36.", &[]),
    // The 1646's margins, against Underhill's reprint (1854), which
    // brackets them into the text. Where the 1646 prints a verse that
    // exists it is kept, though Underhill reads otherwise; where it
    // prints one that doesn't (John 27, 1 Tim. 8, Mark 18, Gal. 2. 29,
    // 2 Pet. 8, 2 Thess. 5, 1 Thess. 10) or a letter couldn't be read
    // (•, ▪), Underhill's reading is taken; 2 Thess. 1. 15 is in both and
    // left out. A lone letter (`a`, `c`, `d`) is the note's own mark.
    ("first-london-1646", "1 Cor. 1. 33", &["1Cor.1.3"]),
    ("first-london-1646", "Chap. 15. 26", &["John.15.26"]),
    ("first-london-1646", "Psal. 33. 15. 1 Sam. 10. 9. 26. Pro. 21. 6. Exod. 21. 13. Pro. 16. 33. Psal. 144. Esa. 45. 7. Jer. 14. 22. Mat. 6. 28. 30. Col. 1. 16, 17. Nu. 23. 19, 20 Rom. 3. 4. Jer. 10. 10. Eph. 1. 4, 5. Jud. 4. 6. Pro. 16. 4.", &["Ps.33.15", "1Sam.10.9", "1Sam.10.26", "Prov.21.6", "Exod.21.13", "Prov.16.33", "Ps.144", "Isa.45.7", "Jer.14.22", "Matt.6.28", "Matt.6.30", "Col.1.16", "Col.1.17", "Num.23.19", "Num.23.20", "Rom.3.4", "Jer.10.10", "Eph.1.4", "Eph.1.5", "Jude.1.4", "Jude.1.6", "Prov.16.4"]),
    ("first-london-1646", "Ephes. 1. 3. 7. Chap. 2. 4. 9. 2. Thes. 5. 9.", &["Eph.1.3", "Eph.1.7", "Eph.2.4", "Eph.2.9", "1Thess.5.9"]),
    ("first-london-1646", "1 Tim. 8. 5. Heb. 9. 15. Iohn 14. 6", &["1Tim.2.5", "Heb.9.15", "John.14.6"]),
    ("first-london-1646", "1 Tim 2. 5. Heb. 7. 24. Dan 7, 14. Acts 4. 12. Luke 1. 33. Iohn 14. 6.", &["1Tim.2.5", "Heb.7.24", "Dan.7.14", "Acts.4.12", "Luke.1.33", "John.14.6"]),
    ("first-london-1646", "Heb. 9. 14. & 13. 10, 12, 25. Mat. 23. 17. Iohn 27. 19.", &["Heb.9.14", "Heb.13.10", "Heb.13.12", "Heb.13.25", "Matt.23.17", "John.17.19"]),
    ("first-london-1646", "1 Cor. 15. 4. 1 Pet. 3, 21, 22. Mat. 28. 18, 19, 20. Luke 24. 51, Acts 1. 1. & 5. 30, 31. Iohn 19. 36. Rom. 14. 9. Iohn 5. 26, 27. Rom. 5. 6, 7, 8. & 14. 17. Gal. 5. 22, 23. Mark 1. 27. Heb. 1. 14. Iohn 16. 15. Iob. 1. 8. Rom. 1. 21, 27 18. Eph. 4 17, 18. 2 Pet. 8.", &["1Cor.15.4", "1Pet.3.21", "1Pet.3.22", "Matt.28.18", "Matt.28.19", "Matt.28.20", "Luke.24.51", "Acts.1.1", "Acts.5.30", "Acts.5.31", "John.19.36", "Rom.14.9", "John.5.26", "John.5.27", "Rom.5.6", "Rom.5.7", "Rom.5.8", "Rom.14.17", "Gal.5.22", "Gal.5.23", "Mark.1.27", "Heb.1.14", "John.16.15", "Job.1.8", "Rom.1.21", "Rom.1.27", "Rom.1.18", "Eph.4.17", "Eph.4.18", "2Pet.2"]),
    ("first-london-1646", "1 Tim. 1. 15. Rom. 4. 5. & 5. 8. Acts 5. •0, 31. & 2. 36. 1 Cor. 1. 22. 24.", &["1Tim.1.15", "Rom.4.5", "Rom.5.8", "Acts.5.30", "Acts.5.31", "Acts.2.36", "1Cor.1.22", "1Cor.1.24"]),
    ("first-london-1646", "c Phil. 2. 12, 13. Ioh. 13. 5. • Gal. 2. 19, 29.", &["Phil.2.12", "Phil.2.13", "John.13.5", "Gal.2.19", "Gal.2.20"]),
    ("first-london-1646", "Rom. 7. 23, 2•. Eph. 6, 10, 11, 12. 13.", &["Rom.7.23", "Rom.7.24", "Eph.6.10", "Eph.6.11", "Eph.6.12", "Eph.6.13"]),
    ("first-london-1646", "d • Tim. 4. 18.", &["2Tim.4.18"]),
    ("first-london-1646", "a Matth. 11. 1•, 2 Thess. 1. 15. & 1 Cor. 1. 2. Eph. 1. 1", &["Matt.11.11", "1Cor.1.2", "Eph.1.1"]),
    ("first-london-1646", "Acts 2. 37. with 10 37.", &["Acts.2.37", "Acts.10.37"]),
    ("first-london-1646", "Ma• 28. 18, 19, 20.", &["Matt.28.18", "Matt.28.19", "Matt.28.20"]),
    ("first-london-1646", "Act. 1. 23. 26. • 6. 3. with 15. 22, 25.", &["Acts.1.23", "Acts.1.26", "Acts.6.3", "Acts.15.22", "Acts.15.25"]),
    ("first-london-1646", "Isa 8. 16. Ephes. 3 7. Mar 18. 19. Joh. 4. 2. Acts 20. 7. Chap. 11. 10. 1 Cor. 11. 24. with 1 Cor. 10 16, 17.", &["Isa.8.16", "Eph.3.7", "Matt.28.19", "John.4.2", "Acts.20.7", "Acts.11.10", "1Cor.11.24", "1Cor.10.16", "1Cor.10.17"]),
    ("first-london-1646", "1 Cor. 5. 4. • ▪ 13. with 12. 6 2, •", &["1Cor.5.4", "1Cor.5.11", "1Cor.5.13", "1Cor.12.6", "1Cor.12.2", "1Cor.12.3"]),
    ("first-london-1646", "Act. 20, 27, 2• Heb. 13. 17. 2• Mat. 24. 45. 1 Thes. 5. 2. 1▪ Jude 3. 20. Heb. 10. 34, 35 & 12. 15.", &["Acts.20.27", "Acts.20.28", "Heb.13.17", "Heb.13.24", "Matt.24.45", "1Thess.5.2", "1Thess.5.14", "Jude.1.3", "Jude.1.20", "Heb.10.34", "Heb.10.35", "Heb.12.15"]),
    ("first-london-1646", "Rom. 12. 6. 1 Pet. 4. 10, 11 1 Cor. 12. 7. • 1 Thes. 10 19, 20, 21", &["Rom.12.6", "1Pet.4.10", "1Pet.4.11", "1Cor.12.7", "1Thess.5.19", "1Thess.5.20", "1Thess.5.21"]),
    ("first-london-1646", "Rev. 2. & 3. Chap. Acts 15. 12. 1 Cor. 1. 10 Heb. 10 25 Iude 19. Rev. 2. 20, 21. 22. Acts 15. 1, 2. Rom. 14, 1. & 15. 1, 2, 3", &["Rev.2", "Rev.3", "Acts.15.12", "1Cor.1.10", "Heb.10.25", "Jude.1.19", "Rev.2.20", "Rev.2.21", "Rev.2.22", "Acts.15.1", "Acts.15.2", "Rom.14.1", "Rom.15.1", "Rom.15.2", "Rom.15.3"]),
];

// ----------------------------------------------------------------------
// The text, flattened

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Look {
    i: bool,
    sup: bool,
    lang: Option<&'static str>,
}

#[derive(Debug, Clone)]
enum Piece {
    Text(String, Look),
    /// A margin note, as printed (the long s as `s`).
    Note(String),
    Page(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Head,
    Para,
    /// A line of a list, of a signature, of a title page's motto.
    Line,
    Cell { row: usize, col: usize, span: Option<String> },
}

#[derive(Debug, Clone)]
struct Block {
    kind: Kind,
    pieces: Vec<Piece>,
    /// The table the cell is in, counted through the document.
    table: Option<usize>,
}

impl Block {
    fn text(&self) -> String {
        let mut s = String::new();
        for p in &self.pieces {
            if let Piece::Text(t, _) = p {
                s.push_str(t);
            }
        }
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

#[derive(Debug, Clone)]
enum Item {
    Block(Block),
    Div(Div),
}

#[derive(Debug, Clone)]
struct Div {
    typ: String,
    n: Option<String>,
    items: Vec<Item>,
}

impl Div {
    fn heads(&self) -> impl Iterator<Item = &Block> {
        self.items.iter().filter_map(|i| match i {
            Item::Block(b) if b.kind == Kind::Head => Some(b),
            _ => None,
        })
    }
    fn head_text(&self) -> String {
        self.heads().map(|h| h.text()).collect::<Vec<_>>().join(" ")
    }
}

struct Reader<'a> {
    counts: Counts,
    tables: usize,
    /// The next text's leading space is dropped: a word broken at a line's end.
    join: bool,
    latin: &'a [(&'static str, usize)],
}

const DIV_TYPES: &[&str] = &[
    "title_page",
    "to_the_reader",
    "table_of_contents",
    "confession_of_faith",
    "chapter",
    "part",
    "appendix",
    "dedication",
    "article",
    "conclusion",
    "preface",
    "license",
];

fn check_attrs(e: &El, allowed: &[&str]) -> Result<()> {
    for (k, v) in &e.attrs {
        if !allowed.contains(&k.as_str()) {
            return bad(format!("byte {}: <{}> has the attribute {k}={v:?}, not known yet", e.at, e.name));
        }
    }
    Ok(())
}

impl Reader<'_> {
    fn text(&mut self, raw: &str, look: Look, out: &mut Vec<Piece>) {
        let longs = raw.matches('ſ').count();
        count(&mut self.counts, "long s printed as s", longs);
        let mut t: String = raw.replace('ſ', "s");
        // white space as one space
        let mut s = String::with_capacity(t.len());
        let mut sp = false;
        for c in t.drain(..) {
            if c.is_whitespace() {
                sp = true;
            } else {
                if sp {
                    s.push(' ');
                }
                sp = false;
                s.push(c);
            }
        }
        if sp {
            s.push(' ');
        }
        if self.join {
            s = s.trim_start().to_string();
            if !s.is_empty() {
                self.join = false;
            }
        }
        if s.is_empty() {
            return;
        }
        match out.last_mut() {
            Some(Piece::Text(p, l)) if *l == look => p.push_str(&s),
            _ => out.push(Piece::Text(s, look)),
        }
    }

    /// Inline content into pieces.
    fn inline(&mut self, e: &El, look: Look, out: &mut Vec<Piece>) -> Result<()> {
        for k in &e.kids {
            match k {
                Node::Text(t) => self.text(t, look, out),
                Node::El(c) => match c.name.as_str() {
                    "hi" => {
                        check_attrs(c, &["rend"])?;
                        let l = match c.attr("rend") {
                            None => Look { i: true, ..look },
                            Some("sup") => Look { sup: true, ..look },
                            Some(r) => return bad(format!("byte {}: <hi rend={r:?}> isn't known yet", c.at)),
                        };
                        self.inline(c, l, out)?;
                    }
                    "g" => {
                        check_attrs(c, &["ref"])?;
                        match c.attr("ref") {
                            Some("char:EOLhyphen") => {
                                self.join = true;
                                count(&mut self.counts, "words broken at a line's end, joined", 1);
                            }
                            Some("char:V") => self.text("V", look, out),
                            Some("char:leaf") => self.text("❧", look, out),
                            // a mark the transcribers couldn't name
                            Some("char:punc") => {
                                self.text("▪", look, out);
                                count(&mut self.counts, "punctuation the transcribers couldn't name (▪)", 1);
                            }
                            r => return bad(format!("byte {}: the glyph {r:?} isn't known yet", c.at)),
                        }
                    }
                    "gap" => {
                        check_attrs(c, &["reason", "resp", "extent"])?;
                        let desc = c.els().find(|d| d.name == "desc").map(|d| d.plain()).unwrap_or_default();
                        match (c.attr("reason"), desc.trim()) {
                            (Some("illegible"), d) if !d.is_empty() && d.chars().all(|ch| ch == '•') => {
                                count(&mut self.counts, "letters the transcribers couldn't read (•)", d.chars().count());
                                self.text(d, look, out);
                            }
                            (Some("illegible"), "〈◊〉" | "〈…〉") => {
                                count(&mut self.counts, "words the transcribers couldn't read (〈…〉)", 1);
                                self.text("〈…〉", look, out);
                            }
                            (Some("foreign"), "〈 in non-Latin alphabet 〉") => {
                                count(&mut self.counts, "words in Greek or Hebrew the transcribers left out, marked 〈in Greek or Hebrew〉", 1);
                                self.text("〈in Greek or Hebrew〉", Look { i: false, ..look }, out);
                            }
                            (r, d) => return bad(format!("byte {}: a gap ({r:?}, {d:?}) isn't known yet", c.at)),
                        }
                    }
                    "note" => {
                        check_attrs(c, &["n", "place"])?;
                        if c.attr("place") != Some("margin") {
                            return bad(format!("byte {}: a note not in the margin", c.at));
                        }
                        let mut p = Vec::new();
                        let join = std::mem::replace(&mut self.join, false);
                        if c.els().any(|x| x.name == "p") {
                            // a note of paragraphs
                            for x in &c.kids {
                                match x {
                                    Node::El(x) if x.name == "p" => {
                                        check_attrs(x, &[])?;
                                        self.inline(x, Look::default(), &mut p)?;
                                        p.push(Piece::Text(" ".into(), Look::default()));
                                    }
                                    Node::Text(t) if t.trim().is_empty() => {}
                                    other => return bad(format!("byte {}: {other:?} beside a note's paragraphs", c.at)),
                                }
                            }
                        } else {
                            self.inline(c, Look::default(), &mut p)?;
                        }
                        self.join = join;
                        let t: String = p.iter().filter_map(|x| if let Piece::Text(t, _) = x { Some(t.as_str()) } else { None }).collect();
                        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
                        // a note's own letter, printed before it
                        out.push(Piece::Note(t));
                    }
                    "pb" => self.page(c, out)?,
                    "abbr" | "bibl" | "label" => {
                        check_attrs(c, &[])?;
                        self.inline(c, look, out)?;
                    }
                    "seg" => {
                        check_attrs(c, &["rend"])?;
                        if c.attr("rend") != Some("decorInit") {
                            return bad(format!("byte {}: <seg rend={:?}>", c.at, c.attr("rend")));
                        }
                        count(&mut self.counts, "decorated initials, kept as their letter", 1);
                        self.inline(c, look, out)?;
                    }
                    "q" => {
                        check_attrs(c, &["rend"])?;
                        self.inline(c, look, out)?;
                    }
                    other => return bad(format!("byte {}: <{other}> inside text isn't known yet", c.at)),
                },
            }
        }
        Ok(())
    }

    fn page(&mut self, c: &El, out: &mut Vec<Piece>) -> Result<()> {
        check_attrs(c, &["n", "facs", "rendition"])?;
        if c.attr("rendition") == Some("simple:additions") {
            // the transcribers' extra image of a page
            count(&mut self.counts, "the transcribers' extra images of a page, not page breaks", 1);
            return Ok(());
        }
        match c.attr("n") {
            Some(n) => out.push(Piece::Page(n.to_string())),
            None => count(&mut self.counts, "pages printed without a number, their breaks left out (a page mark needs its label)", 1),
        }
        Ok(())
    }

    fn block(&mut self, e: &El, kind: Kind, look: Look) -> Result<Block> {
        let mut pieces = Vec::new();
        self.inline(e, look, &mut pieces)?;
        Ok(Block { kind, pieces, table: None })
    }

    /// The blocks and divisions inside a division (or `front`, `body`).
    fn div(&mut self, e: &El, typ: &str) -> Result<Div> {
        let mut items = Vec::new();
        self.items(e, typ, &mut items)?;
        Ok(Div { typ: typ.to_string(), n: e.attr("n").map(String::from), items })
    }

    fn items(&mut self, e: &El, typ: &str, items: &mut Vec<Item>) -> Result<()> {
        for k in &e.kids {
            let c = match k {
                Node::Text(t) if t.trim().is_empty() => continue,
                Node::Text(t) => return bad(format!("byte {}: text {:?} outside a paragraph", e.at, t.trim())),
                Node::El(c) => c,
            };
            match c.name.as_str() {
                "div" => {
                    check_attrs(c, &["type", "n"])?;
                    let t = c.attr("type").unwrap_or_default();
                    if !DIV_TYPES.contains(&t) {
                        return bad(format!("byte {}: a division of the type {t:?} isn't known yet", c.at));
                    }
                    // a part of the body that isn't a chapter's subdivision
                    items.push(Item::Div(self.div(c, t)?));
                }
                "head" => {
                    check_attrs(c, &[])?;
                    items.push(Item::Block(self.block(c, Kind::Head, Look::default())?));
                }
                "p" | "trailer" | "salute" | "signed" => {
                    check_attrs(c, &["n"])?;
                    // a paragraph split by a list (a signature's names), a
                    // table or a notice inside it: its text before and after
                    let mut own = c.clone();
                    own.kids.clear();
                    let mut first = true;
                    for k in &c.kids {
                        match k {
                            Node::El(x) if matches!(x.name.as_str(), "list" | "table" | "floatingText") => {
                                if own.kids.iter().any(|k| !matches!(k, Node::Text(t) if t.trim().is_empty())) {
                                    let kind = if first { Kind::Para } else { Kind::Line };
                                    items.push(Item::Block(self.block(&own, kind, Look::default())?));
                                    first = false;
                                }
                                own.kids.clear();
                                let mut one = c.clone();
                                one.name = "div".into();
                                one.attrs.clear();
                                one.kids = vec![k.clone()];
                                self.items(&one, typ, items)?;
                            }
                            k => own.kids.push(k.clone()),
                        }
                    }
                    if own.kids.iter().any(|k| !matches!(k, Node::Text(t) if t.trim().is_empty())) || first {
                        let kind = if first { Kind::Para } else { Kind::Line };
                        items.push(Item::Block(self.block(&own, kind, Look::default())?));
                    }
                }
                "q" | "opener" | "closer" | "epigraph" => {
                    check_attrs(c, &["rend"])?;
                    // a motto, a salutation: lines; their own paragraphs kept
                    if c.els().any(|x| matches!(x.name.as_str(), "p" | "salute" | "signed" | "q" | "bibl" | "list")) {
                        for x in &c.kids {
                            match x {
                                Node::El(x) if x.name == "bibl" => {
                                    check_attrs(x, &[])?;
                                    items.push(Item::Block(self.block(x, Kind::Line, Look::default())?));
                                }
                                Node::El(x) if x.name == "list" => self.list(x, items)?,
                                Node::El(x) if matches!(x.name.as_str(), "hi" | "pb" | "g") => {
                                    let mut own = c.clone();
                                    own.kids = vec![Node::El(x.clone())];
                                    items.push(Item::Block(self.block(&own, Kind::Line, Look::default())?));
                                }
                                Node::El(_) => {
                                    let mut one = c.clone();
                                    one.name = "div".into();
                                    one.attrs.clear();
                                    one.kids = vec![x.clone()];
                                    self.items(&one, typ, items)?;
                                }
                                Node::Text(t) if t.trim().is_empty() => {}
                                Node::Text(t) => {
                                    let mut b = Vec::new();
                                    self.text(t, Look::default(), &mut b);
                                    items.push(Item::Block(Block { kind: Kind::Line, pieces: b, table: None }));
                                }
                            }
                        }
                    } else {
                        items.push(Item::Block(self.block(c, Kind::Para, Look::default())?));
                    }
                }
                "floatingText" => {
                    check_attrs(c, &["lang", "type"])?;
                    for b in c.els() {
                        if b.name != "body" {
                            return bad(format!("byte {}: <{}> in a floating text", b.at, b.name));
                        }
                        self.items(b, typ, items)?;
                    }
                }
                "list" => self.list(c, items)?,
                "table" => self.table(c, typ, items)?,
                "pb" => {
                    let mut p = Vec::new();
                    self.page(c, &mut p)?;
                    if !p.is_empty() {
                        items.push(Item::Block(Block { kind: Kind::Line, pieces: p, table: None }));
                    }
                }
                other => return bad(format!("byte {}: <{other}> in a division isn't known yet", c.at)),
            }
        }
        Ok(())
    }

    fn list(&mut self, l: &El, items: &mut Vec<Item>) -> Result<()> {
        check_attrs(l, &[])?;
        for it in &l.kids {
            match it {
                Node::Text(t) if t.trim().is_empty() => {}
                Node::El(x) if x.name == "item" || x.name == "label" => {
                    check_attrs(x, &[])?;
                    let mut own = x.clone();
                    own.kids.retain(|k| !matches!(k, Node::El(y) if y.name == "list"));
                    let b = self.block(&own, Kind::Line, Look::default())?;
                    // an item that is only a full stop: a brace in print
                    if b.text() == "." && b.pieces.iter().all(|p| matches!(p, Piece::Text(..))) {
                        count(&mut self.counts, "list items printed as a brace, left out", 1);
                    } else {
                        items.push(Item::Block(b));
                    }
                    for y in x.els().filter(|y| y.name == "list") {
                        self.list(y, items)?;
                    }
                }
                Node::El(x) if x.name == "pb" => {
                    let mut p = Vec::new();
                    self.page(x, &mut p)?;
                    if !p.is_empty() {
                        items.push(Item::Block(Block { kind: Kind::Line, pieces: p, table: None }));
                    }
                }
                other => return bad(format!("byte {}: {other:?} in a list", l.at)),
            }
        }
        Ok(())
    }

    fn table(&mut self, t: &El, typ: &str, items: &mut Vec<Item>) -> Result<()> {
        check_attrs(t, &[])?;
        self.tables += 1;
        let table = self.tables;
        let mut row = 0;
        let mut pending: Vec<Piece> = Vec::new();
        for r in &t.kids {
            match r {
                Node::Text(s) if s.trim().is_empty() => {}
                Node::El(r) if r.name == "pb" => self.page(r, &mut pending)?,
                Node::El(r) if r.name == "row" => {
                    check_attrs(r, &[])?;
                    for (col, c) in r.els().enumerate() {
                        if c.name != "cell" {
                            return bad(format!("byte {}: <{}> in a row", c.at, c.name));
                        }
                        check_attrs(c, &["cols", "rows"])?;
                        let span = match (c.attr("cols"), c.attr("rows")) {
                            (None, None) => None,
                            (Some(cs), None) => Some(cs.to_string()),
                            (cs, Some(rs)) => Some(format!("{}x{rs}", cs.unwrap_or("1"))),
                        };
                        let lang = self.latin.iter().any(|(d, k)| *d == typ && *k == col).then_some("lat");
                        // a cell's paragraphs, as lines of it
                        let mut pieces = std::mem::take(&mut pending);
                        let mut first = true;
                        for k in &c.kids {
                            match k {
                                Node::El(p) if p.name == "p" => {
                                    check_attrs(p, &[])?;
                                    if !first {
                                        pieces.push(Piece::Text(" ".into(), Look::default()));
                                    }
                                    self.inline(p, Look { lang, ..Look::default() }, &mut pieces)?;
                                }
                                _ => {
                                    let mut one = c.clone();
                                    one.attrs.clear();
                                    one.kids = vec![k.clone()];
                                    self.inline(&one, Look { lang, ..Look::default() }, &mut pieces)?;
                                }
                            }
                            first = false;
                        }
                        if lang.is_some() {
                            count(&mut self.counts, "table cells printed in Latin", 1);
                        }
                        items.push(Item::Block(Block { kind: Kind::Cell { row, col, span }, pieces, table: Some(table) }));
                    }
                    row += 1;
                }
                other => return bad(format!("byte {}: {other:?} in a table", t.at)),
            }
        }
        if !pending.is_empty() {
            items.push(Item::Block(Block { kind: Kind::Line, pieces: pending, table: None }));
        }
        Ok(())
    }
}

// ----------------------------------------------------------------------
// Proofs in the margin

/// A margin's conventions, made readable as prose (never shown): `cha.`
/// and `with ch.` for `ch.`; `and v. 34` for another verse; `8.-13` for
/// `8-13`; `32: 5` for `32. 5`; `Job, 22.` for `Job. 22.`; a chapter and
/// verse without their full stop (`Rom. 11 36`), verses without their
/// comma (`4 6`), and `19 & 5. 29`.
pub fn margin_reading(s: &str) -> String {
    #[derive(Debug, Clone, PartialEq)]
    enum T {
        W(String),
        N(String),
        P(char),
        S,
    }
    let mut toks: Vec<T> = Vec::new();
    for c in s.chars() {
        let last = toks.last_mut();
        match (c, last) {
            (c, Some(T::W(w))) if c.is_alphabetic() => w.push(c),
            (c, Some(T::N(n))) if c.is_ascii_digit() => n.push(c),
            (c, Some(T::S)) if c.is_whitespace() => {}
            (c, _) if c.is_whitespace() => toks.push(T::S),
            (c, _) if c.is_alphabetic() || c == '&' => toks.push(T::W(c.to_string())),
            (c, _) if c.is_ascii_digit() => toks.push(T::N(c.to_string())),
            (c, _) => toks.push(T::P(c)),
        }
    }
    let w = |t: &T, x: &str| matches!(t, T::W(y) if y == x);
    let book = |t: &T| matches!(t, T::W(y) if y.chars().next().is_some_and(char::is_uppercase));
    let num = |t: &T| matches!(t, T::N(_));
    let mut out: Vec<T> = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let at = |k: usize| toks.get(i + k);
        // `cha.`, `chap.` → `ch.`; `with ch.` → `ch.`
        if at(0).is_some_and(|t| w(t, "cha") || w(t, "chap")) && at(1) == Some(&T::P('.')) {
            out.push(T::W("ch".into()));
            i += 1;
            continue;
        }
        if at(0).is_some_and(|t| w(t, "with")) && at(1) == Some(&T::S) && at(2).is_some_and(|t| w(t, "ch")) {
            i += 2;
            continue;
        }
        // `N. and v. M`, `N, & v. M`, `N with v. M` → `N. M`
        if at(0).is_some_and(num) {
            let mut k = 1;
            if matches!(at(k), Some(T::P('.' | ','))) {
                k += 1;
            }
            if at(k) == Some(&T::S) && at(k + 1).is_some_and(|t| w(t, "and") || w(t, "&") || w(t, "with")) && at(k + 2) == Some(&T::S) && at(k + 3).is_some_and(|t| w(t, "v")) && at(k + 4) == Some(&T::P('.')) && at(k + 5) == Some(&T::S) {
                out.push(at(0).cloned().expect("checked"));
                out.extend([T::P('.'), T::S]);
                i += k + 6;
                continue;
            }
            // `8.-13`, `8. -13` → `8-13`
            let mut k = 1;
            if at(k) == Some(&T::P('.')) {
                k += 1;
                if at(k) == Some(&T::S) {
                    k += 1;
                }
                if at(k) == Some(&T::P('-')) && at(k + 1).is_some_and(num) {
                    out.extend([at(0).cloned().expect("checked"), T::P('-')]);
                    i += k + 1;
                    continue;
                }
            }
            // `32: 5` → `32. 5`
            if at(1) == Some(&T::P(':')) && at(2) == Some(&T::S) && at(3).is_some_and(num) {
                out.extend([at(0).cloned().expect("checked"), T::P('.'), T::S]);
                i += 3;
                continue;
            }
            // `19 & 5` → `19. & 5`
            if at(1) == Some(&T::S) && at(2).is_some_and(|t| w(t, "&")) && at(3) == Some(&T::S) && at(4).is_some_and(num) {
                out.extend([at(0).cloned().expect("checked"), T::P('.')]);
                i += 1;
                continue;
            }
            // `4 6` → `4, 6`; after a book, `11 36` → `11. 36`
            if at(1) == Some(&T::S) && at(2).is_some_and(num) {
                let after_book = matches!(out.as_slice(), [.., b, T::P('.'), T::S] | [.., b, T::S] if book(b));
                out.extend([at(0).cloned().expect("checked"), T::P(if after_book { '.' } else { ',' }), T::S]);
                i += 2;
                continue;
            }
        }
        // `Job, 22.`, `Col: 2.` → `Job. 22.`
        if at(0).is_some_and(book) && matches!(at(1), Some(T::P(',' | ':'))) && at(2) == Some(&T::S) && at(3).is_some_and(num) && !out.last().is_some_and(num) {
            out.extend([at(0).cloned().expect("checked"), T::P('.'), T::S]);
            i += 3;
            continue;
        }
        out.push(toks[i].clone());
        i += 1;
    }
    // a colon at the end
    while matches!(out.last(), Some(T::P(':')) | Some(T::S)) {
        out.pop();
    }
    out.iter()
        .map(|t| match t {
            T::W(s) | T::N(s) => s.clone(),
            T::P(c) => c.to_string(),
            T::S => " ".into(),
        })
        .collect()
}

/// The references in a text, and whether every number in it is part of one.
fn read_refs(s: &str) -> (Vec<String>, bool) {
    let found = sheaf_refs::prose::find(s);
    let all = s.char_indices().filter(|(_, c)| c.is_ascii_digit()).all(|(i, _)| found.iter().any(|f| f.start <= i && i < f.end));
    (found.into_iter().map(|f| f.osis).collect(), all)
}

/// One verse or chapter: (book, chapter, verse); a range as given.
fn verse_of(r: &str) -> Option<(&str, u32, Option<u32>)> {
    if r.contains('-') {
        return None;
    }
    let mut it = r.split('.');
    let b = it.next()?;
    let c = it.next()?.parse().ok()?;
    let v = match it.next() {
        Some(v) => Some(v.parse().ok()?),
        None => None,
    };
    Some((b, c, v))
}

/// Verses one by one, ranges within a chapter opened out, for comparing.
fn opened(refs: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for r in refs {
        match r.split_once('-') {
            Some((a, z)) => match (verse_of(a), verse_of(z)) {
                (Some((b, c, Some(v1))), Some((b2, c2, Some(v2)))) if b == b2 && c == c2 => out.extend((v1..=v2).map(|v| format!("{b}.{c}.{v}"))),
                _ => out.push(r.clone()),
            },
            None => out.push(r.clone()),
        }
    }
    out
}

/// References written as people write them, verses of a chapter
/// together: `Romans 1:19–21, 23; 2:14–15; Psalm 19:1–3`. Checked to be
/// read back as the same verses.
pub fn written_compact(refs: &[String]) -> Result<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    let mut last_book: Option<&str> = None;
    while i < refs.len() {
        let Some((b, c, Some(v))) = verse_of(&refs[i]) else {
            parts.push(crate::written(&refs[i])?);
            last_book = None;
            i += 1;
            continue;
        };
        // this chapter's verses that follow, as runs
        let mut verses = vec![v];
        let mut j = i + 1;
        while let Some((b2, c2, Some(v2))) = refs.get(j).and_then(|r| verse_of(r)) {
            if b2 != b || c2 != c {
                break;
            }
            verses.push(v2);
            j += 1;
        }
        let mut runs: Vec<String> = Vec::new();
        let mut k = 0;
        while k < verses.len() {
            let mut e = k;
            while e + 1 < verses.len() && verses[e + 1] == verses[e] + 1 {
                e += 1;
            }
            runs.push(if e > k { format!("{}–{}", verses[k], verses[e]) } else { verses[k].to_string() });
            k = e + 1;
        }
        let book = sheaf_refs::book(b).ok_or_else(|| Error::Invalid(format!("no book {b}")))?;
        let one = sheaf_refs::v11n::KJV.chapters(book).is_some_and(|ch| ch.len() == 1);
        let name = if book.osis == "Ps" { "Psalm" } else { book.name };
        let text = if last_book == Some(b) && !one { format!("{c}:{}", runs.join(", ")) } else { format!("{name} {c}:{}", runs.join(", ")) };
        parts.push(text);
        last_book = Some(b);
        i = j;
    }
    let text = parts.join("; ");
    let found: Vec<String> = sheaf_refs::prose::find(&text).into_iter().map(|f| f.osis).collect();
    if opened(&found) != opened(refs) {
        return bad(format!("the note {text:?} would be read as {found:?}, not {refs:?}"));
    }
    Ok(text)
}

/// A proof's footnote: as printed when it reads as printed, else its
/// references written out.
fn proof(doc: &str, printed: &str, used: &mut Vec<usize>, counts: &mut Counts) -> Result<String> {
    if let Some((k, (_, _, refs))) = READINGS.iter().enumerate().find(|(_, (d, p, _))| *d == doc && *p == printed) {
        used.push(k);
        if refs.is_empty() {
            count(counts, "proofs the book misprints, kept as printed (what can be read is linked)", 1);
            return Ok(printed.to_string());
        }
        let refs: Vec<String> = refs.iter().map(|r| r.to_string()).collect();
        for r in &refs {
            sheaf_import_commentary::check_passage(r).map_err(Error::Invalid)?;
        }
        count(counts, "proofs printed irregularly, written out from READINGS", 1);
        return written_compact(&refs);
    }
    let (as_printed, all) = read_refs(printed);
    if all && !as_printed.is_empty() {
        count(counts, "proofs kept as printed", 1);
        return Ok(printed.to_string());
    }
    let reading = margin_reading(printed);
    let (refs, all) = read_refs(&reading);
    // a note in words (more than book names and joining words) is the
    // book's own note: kept as printed, its unread numbers listed
    let words = printed.split(|c: char| !c.is_alphabetic()).filter(|w| w.len() > 3 && w.chars().next().is_some_and(char::is_lowercase)).count();
    if words >= 3 {
        if !all {
            count(counts, &format!("a note in words with numbers prose doesn't read, kept as printed: {printed:?}"), 1);
        }
        count(counts, "the book's own notes in words, kept as printed", 1);
        return Ok(printed.to_string());
    }
    if !all || refs.is_empty() {
        return bad(format!("{doc}: the proof {printed:?} can't be read (read as {reading:?}: {refs:?}); add it to READINGS"));
    }
    count(counts, "proofs printed with the margin's conventions, written out as references", 1);
    written_compact(&refs)
}

// ----------------------------------------------------------------------
// Sections

struct Out<'a> {
    doc: &'a DocDef,
    counts: Counts,
    text_used: Vec<usize>,
    readings_used: Vec<usize>,
    sections: Vec<Section>,
    /// Footnotes are proofs (in the confession itself), or the book's own
    /// notes (in a preface).
    proofs: bool,
    /// Proofs that couldn't be read, all reported together.
    failed: Vec<String>,
}

/// Apply `TEXT` to a text, counting what was used.
fn mend(doc: &str, s: &str, used: &mut Vec<usize>) -> String {
    let mut s = s.to_string();
    for (k, (d, wrong, right)) in TEXT.iter().chain(SENSE).enumerate() {
        if *d == doc && s.contains(wrong) {
            s = s.replacen(wrong, right, 1);
            used.push(k);
        }
    }
    s
}

impl Out<'_> {
    /// Emit a block's pieces, with the references in its text linked.
    fn emit(&mut self, b: &mut RunBuilder, blk: &Block, block: Option<&'static str>) -> Result<()> {
        // the whole block's text, for references across markup
        let mut texts: Vec<(usize, String, Look)> = Vec::new();
        let mut whole = String::new();
        let mut pieces = Vec::new();
        for p in &blk.pieces {
            match p {
                Piece::Text(t, l) => {
                    let t = mend(self.doc.key, t, &mut self.text_used);
                    texts.push((whole.len(), t.clone(), *l));
                    whole.push_str(&t);
                    pieces.push(None);
                }
                other => pieces.push(Some(other.clone())),
            }
        }
        let found = sheaf_refs::prose::find(&whole);
        count(&mut self.counts, "references in the text, linked", found.len());
        let mut ti = 0;
        for p in pieces {
            match p {
                None => {
                    let (start, t, l) = &texts[ti];
                    ti += 1;
                    // split at the references' edges
                    let mut cuts = vec![0, t.len()];
                    for f in &found {
                        for x in [f.start, f.end] {
                            if x > *start && x < start + t.len() {
                                cuts.push(x - start);
                            }
                        }
                    }
                    cuts.sort_unstable();
                    cuts.dedup();
                    for w in cuts.windows(2) {
                        let seg = &t[w[0]..w[1]];
                        let at = start + w[0];
                        let refs: Vec<String> = found.iter().filter(|f| f.start <= at && at < f.end).map(|f| f.osis.clone()).collect();
                        let mut styles = Vec::new();
                        if l.i {
                            styles.push("i");
                        }
                        if l.sup {
                            styles.push("sup");
                        }
                        if let Some(lang) = l.lang {
                            b.begin_span("lang", lang);
                        }
                        b.text(seg, &styles, &refs, block);
                        if l.lang.is_some() {
                            b.end_span("lang");
                        }
                    }
                }
                Some(Piece::Note(n)) => {
                    let n = mend(self.doc.key, &n, &mut self.text_used);
                    let text = if self.proofs {
                        match proof(self.doc.key, &n, &mut self.readings_used, &mut self.counts) {
                            Ok(t) => t,
                            Err(e) => {
                                self.failed.push(e.to_string());
                                n
                            }
                        }
                    } else {
                        count(&mut self.counts, "the book's own notes in the margin, kept as printed", 1);
                        n
                    };
                    b.footnote_marked(NoteBuilder::linked(&text));
                    count(&mut self.counts, "notes", 1);
                }
                Some(Piece::Page(l)) => b.page(&l),
                Some(Piece::Text(..)) => unreachable!("texts are taken above"),
            }
        }
        Ok(())
    }

    /// The blocks of a division, in order; tables as tables.
    fn blocks(&mut self, b: &mut RunBuilder, items: &[Item], mut paragraph: impl FnMut(&mut Self, &mut RunBuilder, &Block) -> Result<Option<&'static str>>) -> Result<()> {
        let mut table: Option<usize> = None;
        let mut row = None;
        for it in items {
            let Item::Block(blk) = it else { return bad("a division inside a part of the text that has none") };
            if blk.table != table {
                b.end_table();
                if blk.table.is_some() {
                    b.begin_table();
                }
                table = blk.table;
                row = None;
            }
            match &blk.kind {
                Kind::Cell { row: r, span, .. } => {
                    if row != Some(*r) {
                        b.row();
                        row = Some(*r);
                    }
                    b.cell(false, span.clone());
                    self.emit(b, blk, None)?;
                }
                Kind::Head => {
                    b.brk("par");
                    self.emit(b, blk, Some("heading"))?;
                }
                Kind::Line => {
                    b.brk("line");
                    self.emit(b, blk, None)?;
                }
                Kind::Para => {
                    let block = paragraph(self, b, blk)?;
                    self.emit(b, blk, block)?;
                }
            }
        }
        b.end_table();
        Ok(())
    }

    /// A division that is one section: its heads, then its text.
    fn plain(&mut self, d: &Div, title: String, depth: usize) -> Result<()> {
        let mut b = RunBuilder::default();
        let mut items = Vec::new();
        flatten(&d.items, &mut items);
        self.blocks(&mut b, &items, |_, b, _| {
            b.brk("par");
            Ok(None)
        })?;
        self.sections.push(Section { title, depth, runs: b.take(), ..Default::default() });
        Ok(())
    }
}

/// Divisions inside a division (a chapter's `Of the Old Testament`), as
/// its own blocks.
fn flatten(items: &[Item], out: &mut Vec<Item>) {
    for it in items {
        match it {
            Item::Div(d) => flatten(&d.items, out),
            b => out.push(b.clone()),
        }
    }
}

/// `CHAP. I. Of the Holy Scriptures.` → 1 and `Of the Holy Scriptures`;
/// `CHAP. 20.` as printed, `I.` alone.
fn chapter_head(t: &str) -> Option<(u32, Option<String>)> {
    let t = t.trim();
    let rest = t.strip_prefix("CHAP.").map(str::trim_start).unwrap_or(t);
    let (n, title) = match rest.split_once(". ") {
        Some((n, title)) => (n, Some(title.trim().trim_end_matches('.').to_string())),
        None => (rest.trim_end_matches('.'), None),
    };
    let n = n.parse().ok().or_else(|| crate::schaff::roman(n))?;
    Some((n, title.filter(|t| !t.is_empty())))
}

/// A paragraph's printed number: `1. THe Holy …` → 1, `IV. To each …` → 4.
fn par_number(t: &str) -> Option<u32> {
    let (n, rest) = t.split_once(". ")?;
    if rest.is_empty() {
        return None;
    }
    n.parse().ok().filter(|_| n.len() <= 2).or_else(|| crate::schaff::roman(n).filter(|_| n.chars().all(|c| c.is_ascii_uppercase())))
}

/// Names kept capitalised in titles, besides Schaff's.
const NAMES: &[&str] = &["England", "London", "Anabaptists", "Parliament", "Congregational", "Savoy", "Baptism", "Baptists"];

/// A heading as the contents' title: mended as the text is, without the
/// printer's leaf, and in sentence case where it prints words in
/// capitals (`TO THE Judicious and Impartial READER` → `To the judicious
/// and impartial reader`); a V in a capitalised word is a u before a
/// consonant (`INSTITVTION`). Headings without capitalised words are
/// kept as printed.
fn title_of(doc: &str, h: &str) -> String {
    let h = mend(doc, h, &mut Vec::new());
    let h = h.trim().trim_start_matches('❧').trim().trim_end_matches('.').trim();
    let caps = |w: &str| {
        let letters: Vec<char> = w.chars().filter(|c| c.is_alphabetic()).collect();
        letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase())
    };
    if !h.split_whitespace().any(caps) {
        return h.to_string();
    }
    let mut out = Vec::new();
    for (i, w) in h.split_whitespace().enumerate() {
        let mut lower = String::new();
        let cs: Vec<char> = w.chars().collect();
        for (k, c) in cs.iter().enumerate() {
            let next_consonant = cs.get(k + 1).is_some_and(|n| n.is_alphabetic() && !"AEIOUaeiou".contains(*n));
            if *c == 'V' && caps(w) && next_consonant {
                lower.push('u');
            } else {
                lower.extend(c.to_lowercase());
            }
        }
        let core: String = lower.chars().filter(|c| c.is_alphabetic() || *c == '\'').collect();
        let proper = crate::schaff::PROPER.iter().chain(NAMES).any(|p| p.to_lowercase() == core);
        out.push(if proper || i == 0 {
            let mut cs = lower.chars();
            cs.next().map(|f| f.to_uppercase().chain(cs).collect()).unwrap_or_default()
        } else {
            lower
        });
    }
    out.join(" ")
}

/// The contents' title for a division of the front or back.
fn front_title(doc: &str, d: &Div) -> Result<String> {
    let h = d.head_text();
    let h = title_of(doc, &h);
    Ok(match d.typ.as_str() {
        "title_page" => "Title page".into(),
        "table_of_contents" => "The contents".into(),
        _ if !h.is_empty() => h,
        "license" => "Licence".into(),
        t => return bad(format!("a {t} without a heading")),
    })
}

pub fn read(file: &std::path::Path, key: &str, naming: &Naming) -> Result<Doc> {
    let doc = DOCS.iter().find(|d| d.key == key).ok_or_else(|| Error::Invalid(format!("no document {key:?}; known: {}", DOCS.iter().map(|d| d.key).collect::<Vec<_>>().join(", "))))?;
    let name = file.display().to_string();
    let text = std::fs::read_to_string(file)?;
    let root = parse(&text, &name)?;
    let tei = root.els().find(|e| e.name == "TEI").ok_or_else(|| Error::Invalid(format!("{name}: not a TEI file")))?;
    // the TCP's id and its waiver, read from the header
    let header = tei.els().find(|e| e.name == "teiHeader").ok_or_else(|| Error::Invalid(format!("{name}: no TEI header")))?;
    let idnos: Vec<String> = find_all(header, "idno").iter().map(|e| e.plain().trim().to_string()).collect();
    if !idnos.iter().any(|i| i == doc.tcp) {
        return bad(format!("{name}: this file isn't the TCP's {} (its ids: {idnos:?})", doc.tcp));
    }
    let availability: String = find_all(header, "availability").iter().map(|e| e.plain()).collect::<Vec<_>>().join(" ");
    let availability = availability.split_whitespace().collect::<Vec<_>>().join(" ");
    // the waiver as Phase II texts word it, and as Phase I texts do
    let waived = availability.contains("has waived all copyright and related or neighboring rights to this keyboarded and encoded edition") && availability.contains("CC0 1.0 Public Domain Dedication");
    let phase_one = availability.contains("This Phase I text is available for reuse, according to the terms of Creative Commons 0 1.0 Universal.");
    if !waived && !phase_one {
        return bad(format!("{name}: the file doesn't say the CC0 waiver ({availability:?}): refused"));
    }
    let body_el = tei.els().find(|e| e.name == "text").ok_or_else(|| Error::Invalid(format!("{name}: no <text>")))?;
    check_attrs(body_el, &["lang"])?;
    let mut rd = Reader { counts: Counts::new(), tables: 0, join: false, latin: doc.latin };
    let mut parts = Vec::new();
    for e in body_el.els() {
        match e.name.as_str() {
            "front" | "body" | "back" => {
                check_attrs(e, &[])?;
                parts.push(rd.div(e, &e.name)?);
            }
            other => return bad(format!("{name}: <{other}> in <text>")),
        }
    }
    let mut out = Out { doc, counts: std::mem::take(&mut rd.counts), text_used: vec![], readings_used: vec![], sections: vec![], proofs: false, failed: vec![] };
    for part in &parts {
        for it in &part.items {
            match it {
                Item::Div(d) if d.typ == "confession_of_faith" || (d.typ == "part" && part.typ == "body") => {
                    body_div(&mut out, d)?;
                }
                Item::Div(d) => {
                    let title = front_title(out.doc.key, d)?;
                    out.plain(d, title, 0)?;
                }
                Item::Block(b) if b.text().trim() == "FINIS." && out.sections.last().is_some() => {
                    // the printer's "FINIS." after the last division: the
                    // last section's closing paragraph
                    let mut rb = RunBuilder::default();
                    rb.brk("par");
                    out.emit(&mut rb, b, None)?;
                    out.sections.last_mut().expect("checked").runs.extend(rb.take());
                    count(&mut out.counts, "\"FINIS.\" after the last division, kept as its last paragraph", 1);
                }
                Item::Block(b) => {
                    // a body's own heading before its parts (Savoy's 1659 printing has none)
                    return bad(format!("{name}: text outside a division: {:?}", b.text()));
                }
            }
        }
    }
    if !out.failed.is_empty() {
        return bad(format!("{} proofs can't be read:\n{}", out.failed.len(), out.failed.join("\n")));
    }
    // every mending used once, all reported together
    let unmatched: Vec<String> = TEXT
        .iter()
        .chain(SENSE)
        .enumerate()
        .filter(|(k, (d, _, _))| *d == doc.key && out.text_used.iter().filter(|x| *x == k).count() != 1)
        .map(|(k, (_, w, _))| format!("{w:?} matched {} times, not once", out.text_used.iter().filter(|x| **x == k).count()))
        .collect();
    if !unmatched.is_empty() {
        return bad(format!("{key}: corrections that didn't match once:\n{}", unmatched.join("\n")));
    }
    for (k, (d, p, _)) in READINGS.iter().enumerate() {
        if *d == doc.key && out.readings_used.iter().filter(|x| **x == k).count() != 1 {
            return bad(format!("{key}: the reading of {p:?} was used {} times, not once", out.readings_used.iter().filter(|x| **x == k).count()));
        }
    }
    count(&mut out.counts, &format!("transcription slips and unread letters mended from {}", doc.witness), out.text_used.iter().filter(|k| **k < TEXT.len()).count());
    count(&mut out.counts, "letters the transcribers left out, put back where no other keying has the page and the word is certain", out.text_used.iter().filter(|k| **k >= TEXT.len()).count());
    // what is still unread once mended, in the text and its notes
    let mut still = [0usize; 3];
    for r in out.sections.iter().flat_map(|s| &s.runs) {
        for t in std::iter::once(&r.text).chain(&r.footnotes) {
            still[0] += t.matches('•').count();
            still[1] += t.matches('▪').count();
            still[2] += t.matches("〈…〉").count();
        }
    }
    count(&mut out.counts, "letters still unread once mended, kept as •", still[0]);
    count(&mut out.counts, "punctuation still unnamed once mended, kept as ▪", still[1]);
    count(&mut out.counts, "words still unread once mended, kept as 〈…〉", still[2]);
    let revision = naming.revision.clone();
    let meta: Vec<(String, String)> = vec![
        ("resource.id".into(), naming.id.clone()),
        ("resource.version".into(), revision.clone()),
        ("resource.title".into(), naming.title.clone().unwrap_or_else(|| doc.title.to_string())),
        ("resource.abbreviation".into(), naming.abbrev.clone()),
        ("resource.language".into(), "en".into()),
        ("license.spdx".into(), "CC0-1.0".into()),
        ("license.permitted_uses".into(), crate::ALL_USES.into()),
        (
            "license.notes".into(),
            format!(
                "The text, printed in {}, is in the public domain. This transcription is the Text Creation Partnership's (EEBO-TCP {}), keyed from the page images of Early English Books Online, whose \"keyboarded and encoded edition\" the Partnership has dedicated to the public domain under CC0 1.0. The long s is printed as s, and words broken at a line's end are joined.",
                doc.year, doc.tcp
            ),
        ),
        ("provenance.source".into(), format!("https://github.com/textcreationpartnership/{}", doc.tcp)),
        ("provenance.text_source".into(), format!("https://raw.githubusercontent.com/textcreationpartnership/{0}/{revision}/{0}.xml", doc.tcp)),
        ("provenance.revision".into(), revision),
        ("provenance.converter".into(), concat!("sheaf-import-confessions ", env!("CARGO_PKG_VERSION")).into()),
        ("book.published".into(), doc.year.into()),
        ("book.description".into(), doc.description.into()),
    ];
    Ok(Doc { sections: out.sections, layers: vec![], meta, report: out.counts.into_iter().collect() })
}

fn find_all<'a>(e: &'a El, name: &str) -> Vec<&'a El> {
    let mut v = Vec::new();
    for c in e.els() {
        if c.name == name {
            v.push(c);
        }
        v.extend(find_all(c, name));
    }
    v
}

/// The confession itself: its heading, then its chapters or articles,
/// or the Platform's numbered paragraphs.
fn body_div(out: &mut Out<'_>, d: &Div) -> Result<()> {
    let subs: Vec<&Div> = d.items.iter().filter_map(|i| if let Item::Div(x) = i { Some(x) } else { None }).collect();
    let numbered = subs.iter().filter(|s| s.typ == "chapter" || s.typ == "article").count();
    let title = title_of(out.doc.key, &d.head_text());
    if numbered == 0 {
        // the Platform: numbered paragraphs
        let cited = out.doc.cited.iter().find(|c| c.div == "platform").ok_or_else(|| Error::Invalid(format!("{}: a part without chapters: {title:?}", out.doc.key)))?;
        return numbered_pars(out, &d.items, cited.label, cited.count, title, None, 0);
    }
    // the heading and what comes before the first chapter
    let mut b = RunBuilder::default();
    let before: Vec<Item> = d.items.iter().take_while(|i| matches!(i, Item::Block(_))).cloned().collect();
    out.blocks(&mut b, &before, |_, b, _| {
        b.brk("par");
        Ok(None)
    })?;
    out.sections.push(Section { title, depth: 0, runs: b.take(), ..Default::default() });
    let cited = out.doc.cited.iter().find(|c| c.div == subs[0].typ).ok_or_else(|| Error::Invalid(format!("{}: {} isn't cited", out.doc.key, subs[0].typ)))?;
    let mut n = 0;
    out.proofs = true;
    for it in d.items.iter().skip(before.len()) {
        let s = match it {
            Item::Div(s) if s.typ == cited.div => s,
            Item::Div(s) if s.typ == "conclusion" => {
                out.proofs = true;
                let t = front_title(out.doc.key, s)?;
                out.plain(s, t, 0)?;
                continue;
            }
            other => return bad(format!("{}: after the chapters, {:?}", out.doc.key, other)),
        };
        let head = mend(out.doc.key, &s.head_text(), &mut Vec::new());
        let (num, title) = chapter_head(&head).ok_or_else(|| Error::Invalid(format!("{}: the heading {head:?} has no number", out.doc.key)))?;
        if num != n + 1 || s.n.as_deref() != Some(&num.to_string()) {
            return bad(format!("{}: {head:?} (n={:?}) follows {n}", out.doc.key, s.n));
        }
        n = num;
        let a = format!("{}{n}", cited.label);
        let title = match title {
            Some(t) => format!("{a}. {}", title_of(out.doc.key, &t)),
            None => format!("Article {a}"),
        };
        if s.typ == "article" {
            // one article: its paragraphs, cited by its number
            let mut b = RunBuilder::default();
            let mut items = Vec::new();
            flatten(&s.items, &mut items);
            out.blocks(&mut b, &items, |_, b, _| {
                b.brk("par");
                Ok(None)
            })?;
            out.sections.push(Section { title, depth: 1, runs: b.take(), article: Some(a), ..Default::default() });
        } else {
            let mut items = Vec::new();
            flatten(&s.items, &mut items);
            numbered_pars(out, &items, &format!("{a}."), 0, title, Some(a), 1)?;
        }
    }
    out.proofs = false;
    if n != cited.count {
        return bad(format!("{}: {n} {}s, not {}", out.doc.key, cited.div, cited.count));
    }
    Ok(())
}

/// A section whose paragraphs are numbered (`1. …`, `IV. …`), each cited
/// as `label` and its number; a paragraph without a number goes on with
/// the one before. `count` 0 takes any number of them.
fn numbered_pars(out: &mut Out<'_>, items: &[Item], label: &str, count_: u32, title: String, article: Option<String>, depth: usize) -> Result<()> {
    let article_sub = article.is_some();
    let mut b = RunBuilder::default();
    let mut n = 0;
    let mut open = false;
    let label = label.to_string();
    let key = out.doc.key;
    let mut err = None;
    out.blocks(&mut b, items, |_, b, blk| {
        let t = blk.text();
        // a chapter's first paragraph may go without its number
        let num = par_number(&t).filter(|num| *num == n + 1).or_else(|| (n == 0 && par_number(&t).is_none() && !label.is_empty() && label.ends_with('.') && article_sub).then_some(1));
        if let Some(num) = num {
            if open {
                b.end_span("article");
            }
            n = num;
            b.begin_span("article", &format!("{label}{n}"));
            open = true;
        } else if n == 0 && par_number(&t).is_some() {
            err.get_or_insert(format!("{key}: {t:?} doesn't begin with the number 1"));
        }
        b.brk("par");
        Ok(None)
    })?;
    if let Some(e) = err {
        return bad(e);
    }
    if open {
        b.end_span("article");
    }
    if count_ > 0 && n != count_ {
        return bad(format!("{key}: {title:?} has {n} numbered paragraphs, not {count_}"));
    }
    if n == 0 && count_ > 0 {
        return bad(format!("{key}: {title:?} has no numbered paragraphs"));
    }
    out.sections.push(Section { title, depth, runs: b.take(), article, ..Default::default() });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn margins_read_through_their_conventions() {
        assert_eq!(margin_reading("2 Tim. 3 15, 16, 17. Isa. 8. 20."), "2 Tim. 3. 15, 16, 17. Isa. 8. 20.");
        assert_eq!(margin_reading("Dan. 4. 25. and v. 34, 35."), "Dan. 4. 25. 34, 35.");
        assert_eq!(margin_reading("Rom. 6. 14. cha. 10. 4."), "Rom. 6. 14. ch. 10. 4.");
        assert_eq!(margin_reading("Psal. 32: 5. & 51."), "Psal. 32. 5. & 51.");
        assert_eq!(margin_reading("1 Pet. 3. 8.-13."), "1 Pet. 3. 8-13.");
        assert_eq!(margin_reading("Job, 22. 2, 3."), "Job. 22. 2, 3.");
        assert_eq!(margin_reading("1 Cor. 8. 4 6."), "1 Cor. 8. 4, 6.");
        assert_eq!(margin_reading("Act. 4. 19 & 5. 29."), "Act. 4. 19. & 5. 29.");
        assert_eq!(margin_reading("Mat. 15. 9:"), "Mat. 15. 9");
        let (refs, all) = read_refs(&margin_reading("Dan. 4. 25. and v. 34, 35."));
        assert!(all && refs == ["Dan.4.25", "Dan.4.34", "Dan.4.35"], "{refs:?}");
    }

    #[test]
    fn written_compactly_and_read_back() {
        let refs: Vec<String> = ["Rom.1.19", "Rom.1.20", "Rom.1.21", "Rom.1.23", "Rom.2.14", "Rom.2.15", "Ps.19.1", "Jude.1.6", "Jude.1.7", "Ps.144", "Matt.28.19"].iter().map(|s| s.to_string()).collect();
        assert_eq!(written_compact(&refs).unwrap(), "Romans 1:19–21, 23; 2:14–15; Psalm 19:1; Jude 1:6–7; Psalm 144; Matthew 28:19");
    }

    fn read_body(xml: &str) -> Result<(Div, Counts)> {
        let root = crate::schaff::parse(xml, "test")?;
        let body = root.els().find(|e| e.name == "body").expect("a body");
        let mut rd = Reader { counts: Counts::new(), tables: 0, join: false, latin: &[] };
        let d = rd.div(body, "body")?;
        Ok((d, rd.counts))
    }

    #[test]
    fn the_transcription_read_as_printed() {
        let xml = "<body><div type=\"chapter\" n=\"1\"><head>CHAP. I. Of God.</head>\
            <p>THe Lord our God is but one onely liv<g ref=\"char:EOLhyphen\"/>\n   ing, and true God; \
            whoſe ſubſiſtence is in and of him<gap reason=\"illegible\" resp=\"#OXF\" extent=\"1 letter\"><desc>•</desc></gap>elf<g ref=\"char:punc\">▪</g> \
            <hi>infinite</hi><note place=\"margin\">1 Cor. 8. 4. 6.</note> in being<pb n=\"2\"/> and perfection.</p></div></body>";
        let (d, counts) = read_body(xml).unwrap();
        let Item::Div(ch) = &d.items[0] else { panic!("{:?}", d.items) };
        assert_eq!((ch.typ.as_str(), ch.n.as_deref()), ("chapter", Some("1")));
        assert_eq!(ch.head_text(), "CHAP. I. Of God.");
        let Item::Block(p) = &ch.items[1] else { panic!() };
        assert_eq!(p.text(), "THe Lord our God is but one onely living, and true God; whose subsistence is in and of him•elf▪ infinite in being and perfection.");
        assert!(p.pieces.iter().any(|x| matches!(x, Piece::Note(n) if n == "1 Cor. 8. 4. 6.")));
        assert!(p.pieces.iter().any(|x| matches!(x, Piece::Page(n) if n == "2")));
        assert!(p.pieces.iter().any(|x| matches!(x, Piece::Text(t, l) if t == "infinite" && l.i)));
        assert_eq!(counts["long s printed as s"], 4);
        assert_eq!(counts["words broken at a line's end, joined"], 1);
        assert_eq!(counts["letters the transcribers couldn't read (•)"], 1);
    }

    #[test]
    fn what_isnt_known_is_refused() {
        for xml in [
            "<body><div type=\"chapter\"><p>a <foo>b</foo></p></div></body>",
            "<body><div type=\"chapter\"><p rend=\"x\">a</p></div></body>",
            "<body><div type=\"sermon\"><p>a</p></div></body>",
            "<body><div type=\"chapter\"><p>a<g ref=\"char:new\">x</g></p></div></body>",
            "<body><div type=\"chapter\"><p>a<gap reason=\"cancelled\"/></p></div></body>",
        ] {
            assert!(read_body(xml).is_err(), "{xml}");
        }
    }

    #[test]
    fn titles_in_sentence_case() {
        assert_eq!(title_of("x", "TO THE Judicious and Impartial READER."), "To the judicious and impartial reader");
        assert_eq!(title_of("x", "OF THE INSTITVTION OF CHURCHES, And the ORDER Appointed in them by Jesus Christ."), "Of the institution of churches, and the order appointed in them by Jesus Christ");
        assert_eq!(title_of("x", "❧ An Appendix."), "An Appendix");
    }

    #[test]
    fn heads_and_numbers() {
        assert_eq!(chapter_head("CHAP. I. Of the Holy Scriptures."), Some((1, Some("Of the Holy Scriptures".into()))));
        assert_eq!(chapter_head("CHAP. 20. Of the Gospel."), Some((20, Some("Of the Gospel".into()))));
        assert_eq!(chapter_head("XIII."), Some((13, None)));
        assert_eq!(par_number("1. THe Holy Scripture"), Some(1));
        assert_eq!(par_number("IV. To each of these"), Some(4));
        assert_eq!(par_number("Nevertheless we"), None);
    }
}
