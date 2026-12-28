//! The Book of Concord in the English of the *Triglot Concordia* (St.
//! Louis: Concordia Publishing House, 1921; F. Bente and W. H. T. Dau),
//! as bookofconcord.org gives it: one resource, its documents cited by
//! the usual short names (`AC 4.2`, `Ap 4b.12`, `SA 3.3.1`, `LC 1.50`,
//! `SD 7.35`; SPEC.md §14.1).
//!
//! The site's text is the Triglot's translation edited: its Scripture
//! references are written as chapter and verse (`Rom. 5:1`, printed `Rom.
//! 5, 1`), sometimes with the book named or the verse corrected, and its
//! punctuation is its own. Those edits are kept, and said so in the
//! licence notes. What it changed in the words is put back as printed,
//! read from the scans of the 1921 printing (`TEXT`): its slips, its
//! modernised words, its headings (`PARTS`, `HEADINGS`), and the Greek
//! it lost. What it added that isn't the Triglot's is left out
//! (`LEAVE_OUT`): editors' notes, a modern translation of the Christian
//! Questions, its own cross-references.
//!
//! The pages are read strictly: every element, class and entity is named
//! here, and one not known yet fails the import.

use std::collections::BTreeMap;
use std::path::Path;

use sheaf_import_commentary::{RunBuilder, Section};

use crate::schaff::{El, Node, parse, roman};
use crate::{Doc, Error, Naming, Result, bad};

type Counts = BTreeMap<String, usize>;

fn count(c: &mut Counts, what: &str, n: usize) {
    if n > 0 {
        *c.entry(what.to_string()).or_default() += n;
    }
}

// ----------------------------------------------------------------------
// The documents

pub struct DocDef {
    pub key: &'static str,
    /// The site's pages it is read from, in order (folders under the
    /// site's root, each with its `index.html`).
    pub pages: &'static [&'static str],
    /// The short name its parts are cited with, before their numbers.
    pub cited: &'static str,
    /// Its section's title.
    pub name: &'static str,
    /// Its title as printed above it, line by line; a line beginning
    /// `|` is a paragraph of it, not a heading (a motto, an imprint).
    pub title: &'static [&'static str],
}

pub const DOCS: &[DocDef] = &[
    DocDef {
        key: "title",
        pages: &[],
        cited: "",
        name: "Concordia",
        title: &[
            "CONCORDIA.",
            "The Pious Confession of Faith and Doctrine,",
            "Reiterated by Unanimous Consent of the Electors, Princes, and Estates of the Empire, and of Their Theologians,",
            "who Embrace the Augsburg Confession.",
            "Whereunto there has been added from Holy Scripture, that Only Norm and Rule of Doctrine,",
            "A Thorough Explanation of Certain Articles,",
            "which after Dr. Martin Luther’s happy departure from this life were being controverted.",
            "Published by the joint resolution and order of the said Electors, Princes, and Estates of the Empire for the Instruction and Admonition of their Subjects, Churches, and Schools,",
            "as a",
            "MEMORIAL TO POSTERITY.",
            "|Issued for the second time at Leipzig, 1584. With the gracious privilege of the Elector of Saxony.",
        ],
    },
    DocDef { key: "preface", pages: &["preface"], cited: "Preface", name: "Preface to the Christian Book of Concord", title: &[] },
    DocDef { key: "creeds", pages: &["ecumenical-creeds"], cited: "", name: "The Three Universal or Ecumenical Creeds", title: &["THE THREE UNIVERSAL OR ECUMENICAL CREEDS."] },
    DocDef {
        key: "ac",
        pages: &["augsburg-confession"],
        cited: "AC",
        name: "The Augsburg Confession",
        title: &[
            "THE CONFESSION OF FAITH",
            "which was submitted to",
            "His Imperial Majesty Charles V at the Diet of Augsburg in the year 1530",
            "[by certain princes and cities].",
            "|Ps. 119, 46: I will speak of Thy testimonies also before kings, and will not be ashamed.",
        ],
    },
    DocDef { key: "ap", pages: &["defense"], cited: "Ap", name: "The Apology of the Augsburg Confession", title: &["THE APOLOGY OF THE CONFESSION."] },
    DocDef {
        key: "sa",
        pages: &["smalcald-articles", "smalcald-articles/i", "smalcald-articles/ii", "smalcald-articles/iii"],
        cited: "SA",
        name: "The Smalcald Articles",
        title: &[
            "[THE SMALCALD ARTICLES.]",
            "Articles of Christian Doctrine,",
            "which were to have been presented on our part to the Council, if any had been assembled at Mantua or elsewhere, indicating what we could accept or yield, and what we could not,",
            "Written by Dr. Martin Luther",
            "in the Year 1537.",
        ],
    },
    DocDef { key: "tr", pages: &["power-and-primacy"], cited: "Tr", name: "Of the Power and Primacy of the Pope", title: &["OF THE POWER AND PRIMACY OF THE POPE."] },
    DocDef { key: "sc", pages: &["small-catechism"], cited: "SC", name: "The Small Catechism", title: &["THE SMALL CATECHISM", "of Dr. Martin Luther", "for Ordinary Pastors and Preachers,"] },
    DocDef { key: "lc", pages: &["large-catechism"], cited: "LC", name: "The Large Catechism", title: &["THE LARGE CATECHISM,", "German.", "D. Martin Luther."] },
    DocDef {
        key: "ep",
        pages: &["epitome"],
        cited: "Ep",
        name: "The Formula of Concord: Epitome",
        title: &[
            "THE FORMULA OF CONCORD.",
            "[PART FIRST.]",
            "SUMMARY CONTENT [EPITOME]",
            "of the",
            "Articles in Controversy",
            "among the Theologians of the Augsburg Confession, Set Forth and Reconciled in a Christian Way, according to the Direction of God’s Word, in the Following Recapitulation.",
        ],
    },
    DocDef {
        key: "sd",
        pages: &["solid-declaration"],
        cited: "SD",
        name: "The Formula of Concord: Thorough Declaration",
        title: &[
            "[PART SECOND.]",
            "Thorough, Pure, Correct, and Final [Solid, Plain, and Clear]",
            "REPETITION AND DECLARATION",
            "of Some Articles of the Augsburg Confession",
            "concerning which, for Some Time, there has been Controversy among Some Theologians who Subscribe Thereto, Decided and Settled according to the Analogy of God’s Word and the Summary Contents of Our Christian Doctrine.",
        ],
    },
    DocDef {
        key: "cat",
        pages: &["testimonies"],
        cited: "Cat",
        name: "Catalogue of Testimonies",
        title: &[
            "CATALOGUE OF TESTIMONIES,",
            "Both of Scripture and Orthodox Antiquity,",
            "Which Show not only what Either has Taught concerning the Person and the Divine Majesty of the Human Nature of Our Lord Jesus Christ, Exalted to the Right Hand of God’s Omnipotence, but also what Forms of Speech Either has Used.",
        ],
    },
];

/// The parts of each document as the site's pages head them, in the
/// printing's order: (document, the site's heading, the printed heading,
/// the title in the contents, the part's number). The printed heading's
/// lines are split by `\n`; empty, the part has none printed; `-` leaves
/// the part out (the site's own, or given twice); `+` adds the part to
/// the one before (the site divides what the printing doesn't). The
/// title is the printed heading's last line when empty. The number is
/// what the part is cited by after the document's short name.
const PARTS: &[(&str, &str, &str, &str, &str)] = &[
    ("preface", "Preface", "Preface to the Christian Book of Concord.", "", ""),
    ("creeds", "The Apostles' Creed", "The Apostles’ Creed.", "", ""),
    ("creeds", "The Nicene Creed", "The Nicene Creed.", "", ""),
    ("creeds", "The Athanasian Creed", "The Creed of Athanasius.", "", ""),
    ("ac", "Preface to Emperor Charles V.", "Preface to the Emperor Charles V.", "", "Preface"),
    ("ac", "Article I. Of God.", "CHIEF ARTICLES OF FAITH.\nArticle I: Of God.", "", "1"),
    ("ac", "Article II. Of Original Sin.", "Article II: Of Original Sin.", "", "2"),
    ("ac", "Article III. Of the Son of God.", "Article III: Of the Son of God.", "", "3"),
    ("ac", "Article IV. Of Justification.", "Article IV: Of Justification.", "", "4"),
    ("ac", "Article V. Of the Ministry.", "Article V: Of the Ministry.", "", "5"),
    ("ac", "Article VI. Of New Obedience.", "Article VI: Of New Obedience.", "", "6"),
    ("ac", "Article VII. Of the Church.", "Article VII: Of the Church.", "", "7"),
    ("ac", "Article VIII. What the Church Is.", "Article VIII: What the Church Is.", "", "8"),
    ("ac", "Article IX. Of Baptism.", "Article IX: Of Baptism.", "", "9"),
    ("ac", "Article X. Of the Lord's Supper.", "Article X: Of the Lord’s Supper.", "", "10"),
    ("ac", "Article XI. Of Confession.", "Article XI: Of Confession.", "", "11"),
    ("ac", "Article XII. Of Repentance.", "Article XII: Of Repentance.", "", "12"),
    ("ac", "Article XIII. Of the Use of the Sacraments.", "Article XIII: Of the Use of the Sacraments.", "", "13"),
    ("ac", "Article XIV - Of Ecclesiastical Order.", "Article XIV: Of Ecclesiastical Order.", "", "14"),
    ("ac", "Article XV. Of Ecclesiastical Usages.", "Article XV: Of Ecclesiastical Usages.", "", "15"),
    ("ac", "Article XVI. Of Civil Affairs.", "Article XVI: Of Civil Affairs.", "", "16"),
    ("ac", "Article XVII. Of Christ's Return to Judgment.", "Article XVII: Of Christ’s Return to Judgment.", "", "17"),
    ("ac", "Article XVIII. Of Free Will.", "Article XVIII: Of Free Will.", "", "18"),
    ("ac", "Article XIX. Of the Cause of Sin.", "Article XIX: Of the Cause of Sin.", "", "19"),
    ("ac", "Article XX. Of Good Works.", "Article XX: Of Good Works.", "", "20"),
    ("ac", "Article XXI. Of the Worship of the Saints.", "Article XXI: Of the Worship of the Saints.", "", "21"),
    ("ac", "Article XXII. Of Both Kinds in the Sacrament.", "Article XXII: Of Both Kinds in the Sacrament.", "", "22"),
    ("ac", "Article XXIII. Of the Marriage of Priests.", "Article XXIII: Of the Marriage of Priests.", "", "23"),
    ("ac", "Article XXIV. Of the Mass.", "Article XXIV: Of the Mass.", "", "24"),
    ("ac", "Article XXV. Of Confession.", "Article XXV: Of Confession.", "", "25"),
    ("ac", "Article XXVI. Of the Distinction of Meats.", "Article XXVI: Of the Distinction of Meats.", "", "26"),
    ("ac", "Article XXVII. Of Monastic Vows.", "Article XXVII: Of Monastic Vows.", "", "27"),
    ("ac", "Article XXVIII. Of Ecclesiastical Power.", "Article XXVIII: Of Ecclesiastical Power.", "", "28"),
    ("ac", "Conclusion.", "Conclusion.", "", "Conclusion"),
    // the site puts Melanchthon's preface last
    ("ap", "Philip Melanchthon Presents His Greetings to the Reader", "Philip Melanchthon Presents His Greeting to the Reader.", "", "Preface"),
    ("ap", "Article I. Of God.", "Article I: Of God.", "", "1"),
    ("ap", "Article II (I). Of Original Sin.", "Article II (I): Of Original Sin.", "", "2"),
    ("ap", "Article III. Of Christ.", "Article III: Of Christ.", "", "3"),
    ("ap", "Article IV (II). Of Justification.", "Article IV (II): Of Justification.", "", "4"),
    // printed "Article III", as in the first edition; cited as the site does
    ("ap", "Article IV-b. Of Love and the Fulfilling of the Law.", "Article III: Of Love and the Fulfilling of the Law.", "", "4b"),
    ("ap", "Article VII and VIII. Of the Church.", "Articles VII and VIII: Of the Church.", "", "7/8"),
    ("ap", "Article IX. Of Baptism.", "Article IX: Of Baptism.", "", "9"),
    ("ap", "Article X. Of the Holy Supper.", "Article X: Of the Holy Supper.", "", "10"),
    ("ap", "Article XI. Of Confession.", "Article XI: Of Confession.", "", "11"),
    ("ap", "Article XII (V). Of Repentance.", "Article XII (V): Of Repentance.", "", "12"),
    ("ap", "Article VI. Of Confession and Satisfaction.", "Article VI: Of Confession and Satisfaction.", "", "6"),
    ("ap", "Article XIII (VII). Of the Number and Use of the Sacraments..", "Article XIII (VII): Of the Number and Use of the Sacraments.", "", "13"),
    ("ap", "Article XIV. Of Ecclesiastical Order.", "Article XIV: Of Ecclesiastical Order.", "", "14"),
    ("ap", "Article XV. Of Human Traditions in the Church", "Article XV (VIII): Of Human Traditions in the Church.", "", "15"),
    ("ap", "Article XVI. Of Political Order.", "Article XVI: Of Political Order.", "", "16"),
    ("ap", "Article XVII. Of Christ's Return to Judgment.", "Article XVII: Of Christ’s Return to Judgment.", "", "17"),
    ("ap", "Article XVIII. Of Free Will.", "Article XVIII: Of Free Will.", "", "18"),
    ("ap", "Article XIX. Of the Cause of Sin.", "Article XIX: Of the Cause of Sin.", "", "19"),
    ("ap", "Article XX. Of Good Works.", "Article XX: Of Good Works.", "", "20"),
    ("ap", "Article XXI. Of the Invocation of Saints.", "Article XXI (IX): Of the Invocation of Saints.", "", "21"),
    ("ap", "Article XXII. Of Both Kinds in the Lord's Supper.", "Article XXII (X): Of Both Kinds in the Lord’s Supper.", "", "22"),
    ("ap", "Article XXIII. Of the Marriage of Priests.", "Article XXIII (XI): Of the Marriage of Priests.", "", "23"),
    ("ap", "Article XXIV. Of the Mass.", "Article XXIV (XII): Of the Mass.", "", "24"),
    ("ap", "Article XXVII. Of Monastic Vows.", "Article XXVII (XIII): Of Monastic Vows.", "", "27"),
    ("ap", "Article XXVIII. Of Ecclesiastical Power.", "Article XXVIII (XIV): Of Ecclesiastical Power.", "", "28"),
    ("sa", "Preface", "Preface of Dr. Martin Luther.", "", "Preface"),
    // the index page's parts, given again on their own pages
    ("sa", "Part I - The Divine Majesty", "-", "", ""),
    ("sa", "Part II - Office and Work of Jesus", "-", "", ""),
    ("sa", "Part III", "-", "", ""),
    ("sa", "(smalcald-articles/i)", "THE FIRST PART", "The First Part", "1"),
    // printed without headings, each begun by its number
    ("sa", "Article I - The Nature of God", "+", "", ""),
    ("sa", "Article II - The Father", "+", "", ""),
    ("sa", "Article III - The Son", "+", "", ""),
    ("sa", "Article IV - The Work of Salvation", "+", "", ""),
    ("sa", "(smalcald-articles/ii)", "THE SECOND PART", "The Second Part", "2"),
    ("sa", "Article I - First and Chief Article", "The first and chief article is this,", "Article I", "2.1"),
    ("sa", "Article II - Of the Mass.", "Article II: Of the Mass.", "", "2.2"),
    ("sa", "Article III - Of Chapters and Cloisters.", "Article III: Of Chapters and Cloisters.", "", "2.3"),
    ("sa", "Article IV - Of the Papacy.", "Article IV: Of the Papacy.", "", "2.4"),
    ("sa", "(smalcald-articles/iii)", "THE THIRD PART OF THE ARTICLES.", "The Third Part", "3"),
    ("sa", "Article I - Of Sin.", "I. Of Sin.", "", "3.1"),
    ("sa", "Article II - Of the Law.", "II. Of the Law.", "", "3.2"),
    ("sa", "Article III - Of Repentance.", "III. Of Repentance.", "", "3.3"),
    ("sa", "Article IV - Of the Gospel.", "IV. Of the Gospel.", "", "3.4"),
    ("sa", "Article V - Of Baptism.", "V. Of Baptism.", "", "3.5"),
    ("sa", "Article VI - Of the Sacrament of the Altar.", "VI. Of the Sacrament of the Altar.", "", "3.6"),
    ("sa", "Article VII - Of the Keys.", "VII. Of the Keys.", "", "3.7"),
    ("sa", "Article VIII - Of Confession.", "VIII. Of Confession.", "", "3.8"),
    ("sa", "Article IX - Of Excommunication.", "IX. Of Excommunication.", "", "3.9"),
    ("sa", "Article X - Of Ordination.", "X. Of Ordination and the Call.", "", "3.10"),
    ("sa", "Article XI - Of the Marriage of Priests.", "XI. Of the Marriage of Priests.", "", "3.11"),
    ("sa", "Article XII - Of the Church.", "XII. Of the Church.", "", "3.12"),
    ("sa", "Article XIII - Of Good Works.", "XIII. How One is Justified before God, and of Good Works.", "", "3.13"),
    ("sa", "Article XIV - Of Monastic Vows .", "XIV. Of Monastic Vows.", "", "3.14"),
    ("sa", "Article XV - Of Human Tradition.", "XV. Of Human Traditions.", "", "3.15"),
    ("sa", "Signatures.", "", "Signatures", "Signatures"),
    ("tr", "Treatise Compiled by the Theologians Assembled at Smalcald - 1537", "Treatise Compiled by the Theologians Assembled at Smalcald, in the Year 1537.", "", ""),
    ("tr", "Of the Power and Jurisdiction of Bishops", "Of the Power and Jurisdiction of Bishops.", "", ""),
    ("tr", "Doctors and Preachers (signatories to the AC/AP)", "", "Doctors and Preachers", "Signatures"),
    ("sc", "Prefaratory Notes", "-", "", ""),
    ("sc", "Luther's Preface to the Small Catechism", "Preface of Dr. Martin Luther.", "", "Preface"),
    ("sc", "The Ten Commandments", "I. THE TEN COMMANDMENTS,\nas the Head of the Family Should Teach Them in a Simple Way to His Household.", "I. The Ten Commandments", "1"),
    ("sc", "II. The Creed", "II. THE CREED,\nas the Head of the Family Should Teach It in the Simplest Way to His Household.", "II. The Creed", "2"),
    ("sc", "III. The Lord's Prayer", "III. THE LORD’S PRAYER,\nas the Head of the Family Should Teach It in the Simplest Way to His Household.", "III. The Lord’s Prayer", "3"),
    ("sc", "The Sacrament of Holy Baptism", "IV. THE SACRAMENT OF HOLY BAPTISM,\nas the Head of the Family Should Teach It in a Simple Way to His Household.", "IV. The Sacrament of Holy Baptism", "4"),
    ("sc", "How Christians should be taught to Confess", "V. HOW THE UNLEARNED SHOULD BE TAUGHT TO CONFESS.", "V. How the Unlearned Should Be Taught to Confess", "5"),
    ("sc", "The Sacrament of the Altar", "VI. THE SACRAMENT OF THE ALTAR,\nas the Head of a Family Should Teach It in a Simple Way to His Household.", "VI. The Sacrament of the Altar", "6"),
    ("sc", "Daily Prayers", "[Appendix I.]\nHOW THE HEAD OF THE FAMILY Should Teach His Household to Bless Themselves in the Morning and in the Evening.", "Appendix I: Morning and Evening Prayers, and at Table", "Appendix 1"),
    ("sc", "Table of Duties", "[Appendix II.]\nTABLE OF DUTIES,\nConsisting of Certain Passages of Scripture for Various Holy Orders and Stations, Whereby These are to be Admonished, as by a Special Lesson, Regarding Their Office and Service.", "Appendix II: Table of Duties", "Appendix 2"),
    // not in the Triglot: a modern translation, and the site's own page
    ("sc", "Christian Questions and their Answers", "-", "", ""),
    ("sc", "The Small Catechism in PDF", "-", "", ""),
    ("lc", "The Large Catechism - Introduction", "", "Preface", "Preface"),
    ("lc", "Short Preface of Dr. Martin Luther", "SHORT PREFACE OF DR. MARTIN LUTHER.", "Short Preface", "Short Preface"),
    ("lc", "The Ten Commandments", "Part First.", "Part First: The Ten Commandments", "1"),
    ("lc", "The Apostles' Creed", "Part Second.\nOF THE CREED.", "Part Second: Of the Creed", "2"),
    ("lc", "The Lord's Prayer", "Part Third.\nOF PRAYER.\nThe Lord’s Prayer.", "Part Third: Of Prayer", "3"),
    ("lc", "Holy Baptism", "Part Fourth.\nOF BAPTISM.", "Part Fourth: Of Baptism", "4"),
    ("lc", "The Sacrament of the Altar", "[Part Fifth.]\nOF THE SACRAMENT OF THE ALTAR.", "Part Fifth: Of the Sacrament of the Altar", "5"),
    ("ep", "Comprehensive Summary, Rule and Norm", "", "Of the Summary Content, Rule, and Standard", "RN"),
    ("ep", "I. Original Sin.", "I.\nOF ORIGINAL SIN.", "I. Of Original Sin", "1"),
    ("ep", "II. Free Will.", "II.\nOF FREE WILL.", "II. Of Free Will", "2"),
    ("ep", "III. The Righteousness of Faith Before God.", "III.\nOF THE RIGHTEOUSNESS OF FAITH BEFORE GOD.", "III. Of the Righteousness of Faith before God", "3"),
    ("ep", "IV. Good Works.", "IV.\nOF GOOD WORKS.", "IV. Of Good Works", "4"),
    ("ep", "V. Law and Gospel.", "V.\nOF THE LAW AND THE GOSPEL.", "V. Of the Law and the Gospel", "5"),
    ("ep", "VI. The Third Use of the Law.", "VI.\nOF THE THIRD USE OF THE LAW.", "VI. Of the Third Use of the Law", "6"),
    ("ep", "VII. The Lord's Supper.", "VII.\nOF THE LORD’S SUPPER.", "VII. Of the Lord’s Supper", "7"),
    ("ep", "VIII. The Person of Christ.", "VIII.\nOF THE PERSON OF CHRIST.", "VIII. Of the Person of Christ", "8"),
    ("ep", "IX. The Descent of Christ into Hell.", "IX.\nOF THE DESCENT OF CHRIST TO HELL.", "IX. Of the Descent of Christ to Hell", "9"),
    ("ep", "X. Church Rites.", "X.\nOF CHURCH RITES", "X. Of Church Rites", "10"),
    ("ep", "XI. Election.", "XI.\nOF GOD’S ETERNAL FOREKNOWLEDGE [PREDESTINATION] AND ELECTION.", "XI. Of God’s Eternal Foreknowledge [Predestination] and Election", "11"),
    ("ep", "XII. Other Sects.", "XII.\nOF OTHER FACTIONS [HERESIES] AND SECTS,\nWhich Never Embraced the Augsburg Confession.", "XII. Of Other Factions [Heresies] and Sects", "12"),
    ("sd", "Preface", "", "Preface", "Preface"),
    ("sd", "Comprehensive Summary, Foundation, Rule and Norm", "", "Of the Comprehensive Summary, Foundation, Rule, and Standard", "RN"),
    ("sd", "I. Original Sin", "I.\nOF ORIGINAL SIN.", "I. Of Original Sin", "1"),
    ("sd", "II. Free Will", "II.\nOF FREE WILL, OR HUMAN POWERS.", "II. Of Free Will, or Human Powers", "2"),
    ("sd", "III. The Righteousness of Faith", "III.\nOF THE RIGHTEOUSNESS OF FAITH BEFORE GOD.", "III. Of the Righteousness of Faith before God", "3"),
    ("sd", "IV. Good Works", "IV.\nOF GOOD WORKS.", "IV. Of Good Works", "4"),
    ("sd", "V. Law and Gospel", "V.\nOF THE LAW AND THE GOSPEL.", "V. Of the Law and the Gospel", "5"),
    ("sd", "VI. The Third Use of the Law", "VI.\nOF THE THIRD USE OF GOD’S LAW.", "VI. Of the Third Use of God’s Law", "6"),
    ("sd", "VII. The Holy Supper", "VII.\nOF THE HOLY SUPPER.", "VII. Of the Holy Supper", "7"),
    ("sd", "VIII. The Person of Christ", "VIII.\nOF THE PERSON OF CHRIST.", "VIII. Of the Person of Christ", "8"),
    ("sd", "IX. Christ's Descent into Hell", "IX.\nOF THE DESCENT OF CHRIST TO HELL.", "IX. Of the Descent of Christ to Hell", "9"),
    ("sd", "X. Church Rites, Commonly Called Adiaphora", "X.\nOF CHURCH RITES,\nWhich are [Commonly] Called Adiaphora, or Matters of Indifference.", "X. Of Church Rites", "10"),
    ("sd", "XI. Election", "XI.\nOF GOD’S ETERNAL FOREKNOWLEDGE [PREDESTINATION] AND ELECTION.", "XI. Of God’s Eternal Foreknowledge [Predestination] and Election", "11"),
    ("sd", "XII. Other Sects", "XII.\nOF OTHER FACTIONS [HERETICS] AND SECTS,", "XII. Of Other Factions [Heretics] and Sects", "12"),
    // the site's heading for the whole page
    ("cat", "Catalog Of Testimonies", "-", "", ""),
    // the site's introduction, the printed title (above) and its credits
    ("cat", "Introduction", "-", "", ""),
    ("cat", "To the Christian Reader", "TO THE CHRISTIAN READER.", "To the Christian Reader", ""),
    ("cat", "CONCLUSION", "Conclusion.", "", "Conclusion"),
];

/// The Small Catechism's numbers as printed (in the Latin column of the
/// scans; the site numbers otherwise): (part, how the paragraph that
/// begins the number begins, the number), in order; `^` is the part's
/// heading. A Lord's Prayer petition, a commandment and the like begins
/// at its heading, a question's answer at the question.
const SC_NUMBERS: &[(&str, &str, u32)] = &[
    ("1", "The First Commandment.", 1),
    ("1", "What does this mean?", 2),
    ("1", "The Second Commandment.", 3),
    ("1", "What does this mean?", 4),
    ("1", "The Third Commandment.", 5),
    ("1", "What does this mean?", 6),
    ("1", "The Fourth Commandment.", 7),
    ("1", "What does this mean?", 8),
    ("1", "The Fifth Commandment.", 9),
    ("1", "What does this mean?", 10),
    ("1", "The Sixth Commandment.", 11),
    ("1", "What does this mean?", 12),
    ("1", "The Seventh Commandment.", 13),
    ("1", "What does this mean?", 14),
    ("1", "The Eighth Commandment.", 15),
    ("1", "What does this mean?", 16),
    ("1", "The Ninth Commandment.", 17),
    ("1", "What does this mean?", 18),
    ("1", "The Tenth Commandment.", 19),
    ("1", "What does this mean?", 20),
    ("1", "What Does God Say of All These Commandments?", 21),
    ("1", "What does this mean?", 22),
    ("2", "The First Article.", 1),
    ("2", "What does this mean?", 2),
    ("2", "The Second Article.", 3),
    ("2", "What does this mean?", 4),
    ("2", "The Third Article.", 5),
    ("2", "What does this mean?", 6),
    ("3", "Our Father who art in heaven.", 1),
    ("3", "What does this mean?", 2),
    ("3", "The First Petition.", 3),
    ("3", "What does this mean?", 4),
    ("3", "How is this done?", 5),
    ("3", "The Second Petition.", 6),
    ("3", "What does this mean?", 7),
    ("3", "How is this done?", 8),
    ("3", "The Third Petition.", 9),
    ("3", "What does this mean?", 10),
    ("3", "How is this done?", 11),
    ("3", "The Fourth Petition.", 12),
    ("3", "What does this mean?", 13),
    ("3", "What is meant by daily bread?", 14),
    ("3", "The Fifth Petition.", 15),
    ("3", "What does this mean?", 16),
    ("3", "The Sixth Petition.", 17),
    ("3", "What does this mean?", 18),
    ("3", "The Seventh Petition.", 19),
    ("3", "What does this mean?", 20),
    ("3", "Amen.", 21),
    ("4", "What is Baptism?", 1),
    ("4", "–Answer: Baptism is not", 2),
    ("4", "Which is that word of God?", 3),
    ("4", "–Answer: Christ, our Lord, says in the last chapter of Matthew", 4),
    ("4", "What does Baptism give", 5),
    ("4", "–Answer: It works", 6),
    ("4", "Which are such words", 7),
    ("4", "–Answer: Christ, our Lord, says in the last chapter of Mark", 8),
    ("4", "How can water", 9),
    ("4", "–Answer: It is not the water", 10),
    ("4", "Fourthly.", 11),
    ("4", "–Answer: It signifies", 12),
    ("4", "Where is this written?", 13),
    ("4", "–Answer: St. Paul", 14),
    ("5", "^", 15),
    ("5", "What is Confession", 16),
    ("5", "What sins should we confess?", 17),
    ("5", "–Answer: Before God", 18),
    ("5", "Which are these?", 19),
    ("5", "–Answer: Here consider", 20),
    ("5", "Pray, Propose", 21),
    ("5", "I, a poor sinner", 22),
    ("5", "A master or mistress", 23),
    ("5", "But if any one does not find", 24),
    ("5", "But if you know of none", 25),
    ("5", "Then shall the confessor say", 26),
    ("5", "Furthermore", 27),
    ("5", "As thou believest", 28),
    ("5", "But those who have great burdens", 29),
    ("6", "What is the Sacrament of the Altar?", 1),
    ("6", "–Answer: It is the true body", 2),
    ("6", "Where is this written?", 3),
    ("6", "–Answer: The holy Evangelists", 4),
    ("6", "What is the benefit", 5),
    ("6", "–Answer: That is shown", 6),
    ("6", "How can bodily", 7),
    ("6", "–Answer: It is not the eating", 8),
    ("6", "Who, then, receives", 9),
    ("6", "–Answer: Fasting", 10),
    ("Appendix 1", "In the morning, when you rise", 1),
    ("Appendix 1", "Then, kneeling or standing", 2),
    ("Appendix 1", "Then go to your work", 3),
    ("Appendix 1", "In the evening, when you go to bed", 4),
    ("Appendix 1", "Then, kneeling or standing", 5),
    ("Appendix 1", "How the Head of the Family Should Teach His Household to Ask", 6),
    ("Appendix 1", "Asking a Blessing", 7),
    ("Appendix 1", "Note: To satisfy", 8),
    ("Appendix 1", "Then the Lord’s Prayer, and the prayer here following", 9),
    ("Appendix 1", "Returning Thanks.", 10),
    ("Appendix 1", "Then the Lord’s Prayer and the prayer here following", 11),
    ("Appendix 2", "^", 1),
    ("Appendix 2", "A bishop must be blameless", 2),
    ("Appendix 2", "Even so hath the Lord", 3),
    ("Appendix 2", "Let every soul be subject", 4),
    ("Appendix 2", "Render unto Caesar", 5),
    ("Appendix 2", "Ye husbands", 6),
    ("Appendix 2", "Wives, submit", 7),
    ("Appendix 2", "Ye fathers", 8),
    ("Appendix 2", "Children, obey", 9),
    ("Appendix 2", "Servants, be obedient", 10),
    ("Appendix 2", "Ye masters", 11),
    ("Appendix 2", "Likewise, ye younger", 12),
    ("Appendix 2", "She that is a widow", 13),
    ("Appendix 2", "Thou shalt love thy neighbor", 14),
    ("Appendix 2", "Let each his lesson", 15),
];

/// Questions in the Small Catechism printed otherwise than "… — Answer.":
/// (the site's question, as printed; `\n` breaks the line).
const SC_QUESTIONS: &[(&str, &str)] = &[
    ("What Does God Say of All These Commandments?", "What Does God Say of All These Commandments?\nAnswer."),
    ("Which are such words and promises of God?", "Which are such words and promises of God?\nAnswer."),
    ("What does such baptizing with water signify?", "What does such baptizing with water signify?\nAnswer."),
    ("What is Confession ?*", "[What is Confession? — Answer.]"),
    ("What sins should we confess?", "What sins should we confess? — [Answer.]"),
    ("Which are these?", "Which are these? — [Answer.]"),
    ("Pray, Propose to Me a Brief Form of Confession.", "Pray, Propose to Me a Brief Form of Confession.\nAnswer."),
    ("Dost thou believe that my forgiveness is God’s forgiveness?", "Dost thou believe that my forgiveness is God’s forgiveness?\nAnswer."),
    ("What is the benefit of such eating and drinking?", "What is the benefit of such eating and drinking?\nAnswer."),
    ("Who, then, receives such Sacrament worthily?", "Who, then, receives such Sacrament worthily?\nAnswer."),
];

/// The Small Catechism's own words, which the site sets as headings (a
/// commandment, an article of the Creed, a petition, what is said in
/// confession): how they begin.
const SC_TEXT_HEADS: &[&str] = &["Thou shalt", "I believe in", "And in Jesus Christ", "Our Father who art", "Hallowed be", "Thy kingdom", "Thy will be", "Give us this day", "And forgive us", "And lead us", "But deliver us", "Amen.", "God be merciful", "As thou believest"];

/// Headings inside a part, as printed where the site words them
/// otherwise, and the site's paragraphs that are printed as headings:
/// (document, or document and part, the site's text, the printed
/// heading). Lines are split by `\n`; a line beginning `|` is a paragraph
/// (`|` alone: the site's words as a paragraph); `-` leaves it out (the
/// site's own, or a part's heading given again).
const HEADINGS: &[(&str, &str, &str)] = &[
    ("preface", "Preface to the Christian Book of Concord", "-"),
    ("preface", "The Issues", "-"),
    ("preface", "The Naumburg Conference of 1561", "-"),
    ("preface", "The Naumburg Conference Failed", "-"),
    ("preface", "The Torgau Conference of 1576", "-"),
    ("preface", "The Role of the Augsburg Confession", "-"),
    ("preface", "The Second Edition of the Augsburg Confession", "-"),
    ("preface", "The Book of Concord", "-"),
    ("preface", "Conclusion", "-"),
    ("sa", "Concerning the following articles we may [will be able to] treat with learned and reasonable men, or among ourselves. The Pope and his [the Papal] government do not care much about these. For with them conscience is nothing, but money, [glory] honors, power are [to them] everything.", "|"),
    ("sc", "As the head of the family should teach them in a simple way to his household.", "-"),
    ("sc", "As the head of the family should teach it in a simple way to his household.", "-"),
    ("sc", "How the head of the family should teach his household to pray morning and evening", "-"),
    ("sc", "Certain passages of scripture for various holy orders and positions, admonishing them about their duties and responsibilities", "-"),
    ("sc 3", "Introduction", "-"),
    ("sc 3", "Conclusion", "-"),
    ("sc", "Of Sanctification", "Of Sanctification."),
    ("sc", "Proceed", "|Proceed!"),
    ("sc", "Martin Luther, to All Faithful and Godly Pastors and Preachers:", "|Martin Luther to All Faithful and Godly Pastors and Preachers:"),
    ("sc", "Asking a Blessing", "[Asking a Blessing.]"),
    ("sc", "How the Head of the Family Should Teach His Household to Ask a Blessing and Return Thanks.", "HOW THE HEAD OF THE FAMILY\nShould Teach His Household to Ask a Blessing and Return Thanks."),
    ("lc", "Introduction", "-"),
    ("lc", "First - THE TEN COMMANDMENTS OF GOD.", "First.\nTHE TEN COMMANDMENTS OF GOD."),
    ("lc", "Secondly - THE CHIEF ARTICLES OF OUR FAITH.", "Secondly.\nTHE CHIEF ARTICLES OF OUR FAITH."),
    ("lc", "Thirdly - THE PRAYER, OR “OUR FATHER,” WHICH CHRIST TAUGHT.", "Thirdly.\nTHE PRAYER, OR “OUR FATHER,” WHICH CHRIST TAUGHT."),
    ("ep", "Comprehensive Summary, Rule and Norm According to which all dogmas should be judged, and the erroneous teachings [controversies]that have occurred should be decided and explained in a Christian way.", "OF THE SUMMARY CONTENT, RULE, AND STANDARD\naccording to which all dogmas should be judged, and the erroneous teachings [controversies] that have occurred should be decided and explained in a Christian way."),
    ("ep", "STATUS CONTROVERSIAE: The Principal Question in This Controversy.", "STATUS CONTROVERSIAE.\nThe Principal Question in This Controversy."),
    ("ep", "STATUS CONTROVERSIAE. The Principal Question in This Controversy.", "STATUS CONTROVERSIAE.\nThe Principal Question in This Controversy."),
    ("ep", "STATUS CONTROVERSIAE: The Principal Question In This Controversy.", "STATUS CONTROVERSIAE.\nThe Principal Question in This Controversy."),
    ("ep", "STATUS CONTROVERSIAE: The Principal Question In the Controversy concerning Good Works.", "STATUS CONTROVERSIAE.\nThe Principal Question in the Controversy concerning Good Works."),
    ("ep", "STATUS CONTROVERSIAE: Chief Controversy between Our Doctrine and That of the Sacramentarians regarding This Article.", "STATUS CONTROVERSIAE.\nChief Controversy between Our Doctrine and That of the Sacramentarians regarding This Article."),
    ("ep", "STATUS CONTROVERSIAE: Chief Controversy In This Dissension.", "STATUS CONTROVERSIAE.\nChief Controversy in This Dissension."),
    ("ep", "STATUS CONTROVERSIAE: Chief Controversy concerning This Article.**", "STATUS CONTROVERSIAE.\nChief Controversy concerning This Article."),
    ("ep", "STATUS CONTROVERSIAE: Chief Controversy concerning This Article.", "STATUS CONTROVERSIAE.\nChief Controversy concerning This Article."),
    ("ep", "AFFIRMATIVE THESES: The Pure Doctrine, Faith, and Confession according to the Aforesaid Standard and Summary Declaration.", "AFFIRMATIVA.\nThe Pure Doctrine, Faith, and Confession according to the Aforesaid Standard and Summary Declaration."),
    ("ep", "AFFIRMATIVE THESES: The Pure Doctrine concerning This Article, according to God’s Word.", "AFFIRMATIVA.\nThe Pure Doctrine concerning This Article, according to God’s Word."),
    ("ep", "AFFIRMATIVE THESES: Pure Doctrine of the Christian Churches against Both Errors Just Mentioned.", "AFFIRMATIVA.\nPure Doctrine of the Christian Churches against Both Errors Just Mentioned."),
    ("ep", "AFFIRMITIVE THESES: Pure Doctrine of the Christian Churches concerning This Controversy.", "AFFIRMATIVA.\nPure Doctrine of the Christian Churches concerning This Controversy."),
    ("ep", "**AFFIRMATIVE THESES: Pure Doctrine of God’s Word.", "AFFIRMATIVA.\nPure Doctrine of God’s Word."),
    ("ep", "Affirmative Theses: The True Christian Doctrine concerning This Controversy.", "AFFIRMATIVA.\nThe True Christian Doctrine concerning This Controversy."),
    ("ep", "AFFIRMATIVE THESES: Confession of the Pure Doctrine concerning the Holy Supper against the Sacramentarians.", "AFFIRMATIVA.\nConfession of the Pure Doctrine concerning the Holy Supper against the Sacramentarians."),
    ("ep", "Affirmative Theses: Pure Doctrine of the Christian Church concerning the Person of Christ.", "AFFIRMATIVA.\nPure Doctrine of the Christian Church concerning the Person of Christ."),
    ("ep", "AFFIRMATIVE THESES: The Correct and True Doctrine and Confession concerning This Article.", "AFFIRMATIVA.\nThe Correct and True Doctrine and Confession concerning This Article."),
    ("ep", "AFFIRMATIVE THESES: The Pure and True Doctrine concerning This Article.", "AFFIRMATIVA.\nThe Pure and True Doctrine concerning This Article."),
    ("ep", "NEGATIVE THESES: Rejection of the False Opposite Dogmas.", "NEGATIVA.\nRejection of the False Opposite Dogmas."),
    ("ep 3", "NEGATIVE THESES: Rejection of the False Opposite Dogmas.", "ANTITHESIS or NEGATIVA.\nContrary Doctrine Rejected."),
    ("ep 4", "NEGATIVE THESES: Rejection of the False Opposite Dogmas.", "NEGATIVA.\nFalse Contrary Doctrine."),
    ("ep", "NEGATIVE THESES: Contrary False Doctrine.", "NEGATIVA.\nContrary False Doctrine."),
    ("ep", "NEGATIVE THESES: Contrary Doctrine which is Rejected.**", "NEGATIVA.\nContrary Doctrine which is Rejected."),
    ("ep", "Negative Theses. False Contrary Doctrine.", "NEGATIVA.\nFalse Contrary Doctrine."),
    ("ep", "Negative Theses: Contrary, Condemned Doctrines of the Sacramentarians.", "NEGATIVA.\nContrary, Condemned Doctrines of the Sacramentarians."),
    ("ep", "NEGATIVE THESES: Contrary False Doctrine concerning the Person of Christ.", "NEGATIVA.\nContrary False Doctrine concerning the Person of Christ."),
    ("ep", "NEGATIVE THESES: False Doctrine concerning This Article.", "NEGATIVA.\nFalse Doctrine concerning This Article."),
    ("ep", "Negative Theses: False Doctrine concerning This Article.", "ANTITHESIS or NEGATIVA.\nFalse Doctrine concerning This Article."),
    ("sd", "Whereby All Dogmas should be Judged according to God’s Word, and the Controversies that have Occurred should be Explained and Decided in a Christian Manner.", "OF THE COMPREHENSIVE SUMMARY, FOUNDATION, RULE, AND STANDARD\nWhereby All Dogmas should be Judged according to God’s Word, and the Controversies that have Occurred should be Explained and Decided in a Christian Manner."),
    ("sd", "Articles in Controversy with Respect to the Antithesis, or Opposite Doctrine.", "Of Articles in Controversy with Respect to the Antithesis, or Opposite Doctrine."),
    ("sd", "**STATUS CONTROVERSIAE.", "STATUS CONTROVERSIAE."),
    ("sd", "The Chief Controversy between Our Doctrine and that of the Sacramentarians In This Article.**", "The Chief Controversy between Our Doctrine and that of the Sacramentarians in This Article."),
];

/// Paragraphs the site added: (document, how it begins, what it is).
const LEAVE_OUT: &[(&str, &str, &str)] = &[
    ("creeds", "* catholic means", "a note on the word"),
    ("creeds", "Biblical references for the Apostles", "a link to the site's own page"),
    ("ap", "Shouldn’t this be V", "an editor's note on the numbering"),
    ("ap", "The following, through paragraph 213,", "a note on another edition"),
    ("sc", "* These questions", "a note on the questions it adds"),
    ("cat", "This text was converted to ASCII text for Project Wittenberg", "Project Wittenberg's credit"),
];

/// The site's spellings that the print has otherwise throughout: (the
/// site's word, the printed one), every time.
const SPELLINGS: &[(&str, &str)] = &[("fullness", "fulness")];

/// The Greek and Hebrew the site writes in Latin letters (the codes of a
/// Greek font, or a transliteration), as printed: (document, the site's
/// words, the print's, how many times). Read from the scans; where the
/// print has another form of the word than the site, it's in `TEXT`.
const GREEK: &[(&str, &str, &str, usize)] = &[
    ("ap", "latreiva", "λατρεία", 4),
    ("ap", "ejpieikeiva", "ἐπιεικείας", 1),
    ("ap", "ajpievnai pro; tw’n musthrivwn", "ἀπιέναι πρὸ τῶν μυστηρίων", 1),
    ("ap", "kakoi mavgeiroi", "κακοὶ μάγειροι", 1),
    ("ap", "asham", "אשם", 2),
    ("ap", "kaqavrmata", "καθάρματα", 1),
    ("ap", "periyhvmata", "περιψήματα", 1),
    ("ap", "Leitourgiva", "Λειτουργία", 1),
    ("ap", "leitourgia", "λειτουργία", 3),
    ("ap", "lite", "λιτή", 1),
    ("ap", "leita", "λεῖτα", 1),
    ("ap", "leitourgeo", "λειτουργέω", 1),
    ("ap", "midzbeah", "מזבח", 1),
    ("ap", "agape", "ἀγάπη", 1),
    ("ap", "logike latreia", "λογικὴ λατρεία", 1),
    ("lc", "ajkhdia", "ἀκηδία", 1),
    ("sd", "Sunergou’te\" parakalou’men", "Συνεργοῦντες παρακαλοῦμεν", 1),
    ("sd", "duvo fuvsei\" ajkoinwnhvtou\" prov\" eJauta;\" pantavpasin", "δύο φύσεις ἀκοινωνήτους πρὸς ἑαυτὰς παντάπασιν", 1),
    ("sd", "koinwniva", "κοινωνία", 1),
    ("sd", "e{nwsi\"", "ἕνωσις", 1),
    ("sd", "eujtaxiva", "εὐταξία", 1),
];

/// Numbers the site took for margin numbers: verse numbers in brackets
/// (their bracket dropped) and the numbers of its own cross-links:
/// (document, the site's id, the text before ends with, the printed
/// text, which follows the text before without the spaces at its end).
const NOT_NUMBERS: &[(&str, &str, &str, &str)] = &[
    ("ap", "ap-ivib-0009", "Is. 58:7 [", "9]"),
    ("ap", "ap-ivib-0027", "Dan. 4:24 [", "27]"),
    ("ap", "ap-xviii-0001", "(see [AP IV", " 1"),
    ("ap", "ap-xviii-0106", "and [AP IV", " 106"),
    ("sa", "sa-iii-iii-0010", "St. John [Rev.", " 10]"),
    ("ep", "ep-vii-0028", "[Matt. 9:12; 11:5.", " 28]"),
    ("sd", "sd-viii-0021", "[Eph. 1:", "21]"),
    ("sd", "sd-x-0007", "[Matt. 18:6,", " 7]"),
    ("sd", "sd-xi-0016", "And again [John 3:", "16]"),
    ("cat", "0605", "fols. 184.", " 605]"),
    ("cat", "0196", "Orient., t. 6, fol.", " 196]"),
    ("cat", "0246", "[Ep. 25, fol.", " 246]"),
    ("cat", "0330", "p. 333 [al.", " 330]"),
    ("cat", "1638", "p. 167 [t. 5, ed. Paris,", " 1638]"),
    ("cat", "1638", "p. 134 [t. 4, ed. Paris,", " 1638]"),
    ("cat", "1686", "[f. 389, ed. Colon.,", " 1686]"),
    ("cat", "1019", "the Book of Concord [p.", " 1019]"),
];

/// The site's words mended from the scans of the 1921 printing:
/// (document, the site's text, the printed text).
const TEXT: &[(&str, &str, &str)] = &[
    ("preface", "on the other hard,", "on the other hand,"),
    // the site's mark for its note, left out
    ("creeds", "catholic*", "catholic"),
    ("creeds", "The Father uncreated, the Son uncreated, and the Holy Ghost uncreated.", "The Father uncreate, the Son uncreate, and the Holy Ghost uncreate."),
    ("ac", "charity be practiced in", "charity be practised in"),
    ("ac", "to learn diverse useful arts", "to learn divers useful arts"),
    ("ac", "not of your selves;", "not of yourselves;"),
    ("ac", "the body of he Lord;", "the body of the Lord;"),
    ("ac", "like those hither to in use", "like those hitherto in use"),
    ("ap", "quickly censur, and criticize", "quickly censure, and criticize"),
    ("ap", "is not sufflcient,", "is not sufficient,"),
    ("ap", "by God. AIthough, therefore,", "by God. Although, therefore,"),
    ("ap", "conscience is terrifled,", "conscience is terrified,"),
    ("ap", "my days, I shalt go", "my days, I shall go"),
    ("ap", "While Peter yet spoke these words", "While Peter yet spake these words"),
    ("ap", "even sweating. Saying,", "even swearing. Saying,"),
    ("ap", "judge it to he right", "judge it to be right"),
    ("ap", "God is reconcile d to us", "God is reconciled to us"),
    ("ap", "I was an hungered and", "I was an hungred and"),
    ("ap", "He will thoroughly purge", "He will throughly purge"),
    ("ap", "True worshipers shalt worship", "True worshipers shall worship"),
    ("ap", "For I spoke not unto your fathers", "For I spake not unto your fathers"),
    ("ap", "and specialty for those", "and specially for those"),
    ("sa", "or at last Gods wrath", "or at last God’s wrath"),
    ("sa", "which we teach and practice in opposition", "which we teach and practise in opposition"),
    ("sa", "establish these practices,", "establish these practises,"),
    ("tr", "apostolic practice, you must diligently keep and practice what", "apostolic practise, you must diligently keep and practise what"),
    ("tr", "celebrating ordination properly, whatsoever bishops", "celebrating ordinations properly, whatever bishops"),
    ("tr", "defend [and practice] godless", "defend [and practise] godless"),
    ("tr", "confirmed tho one elected", "confirmed the one elected"),
    ("tr", "Simon Schneweis,", "Simon Schnevveis,"),
    ("lc", "as we for give those", "as we forgive those"),
    ("lc", "Likewise the practice of children", "Likewise the practise of children"),
    ("lc", "which we hear every where", "which we hear everywhere"),
    ("lc", "Summary and, Epitome", "Summary and Epitome"),
    ("ep", "(local) for circumscribed]", "(local) [or circumscribed]"),
    ("ep", "They have crucfied the Lord", "They have crucified the Lord"),
    ("ep", "is given unto He in heaven", "is given unto Me in heaven"),
    ("sd", "Desciptio peccati", "Descriptio peccati"),
    ("sd", "capacitatem liberatatis", "capacitatem libertatis"),
    ("sd", "or for operating of itself.", "or for cooperating of itself."),
    ("sd", "can fulfill the Law by", "can fulfil the Law by"),
    ("sd", "Likewise joy shalt be", "Likewise joy shall be"),
    ("sd", "when it shalt turn to the Lord, the veil shalt be", "when it shall turn to the Lord, the veil shall be"),
    ("sd", "call it sacramentatem unionem", "call it sacramentalem unionem"),
    ("sd", "Heaven and earth shalt pass", "Heaven and earth shall pass"),
    ("sd", "Christ Himself prepared this table", "Christ Himself prepares this table"),
    ("sd", "omni modo incommunicables esse", "omni modo incommunicabiles esse"),
    ("sd", "heavenly prerogativas", "heavenly praerogativas"),
    ("sd", "rebuke the errors of baptists;", "rebuke the errors of the Anabaptists;"),
    ("cat", "the Word [Son of God]", "the Word [the Son of God]"),
    ("cat", "But know we see not yet all thing put", "But now we see not yet all things put"),
    ("cat", "when Christ call His", "when Christ calls His"),
    ("cat", "I, preciously the", "I, previously the"),
    // found by `scan-words`
    ("ac", "Ernest, Duke of Lueneberg.", "Ernest, Duke of Lueneburg."),
    ("ap", "He will certainly fulfill.", "He will certainly fulfil."),
    ("sa", "Wendal Faber", "Wendel Faber"),
    ("tr", "or Eugubium,", "or Hugubium,"),
    // the site's own references, run into the word before
    ("lc", "the GospelMatt 5:24ff, James 5:12; Matt 5:33-37;26:29; Acts 21:20-26, and yet", "the Gospel, and yet"),
    ("cat", "became sharers of flesh", "became sharer of flesh"),
    ("cat", "unheard-of paradoxes and", "unheard-of paradoxa and"),
    ("cat", "Epist. ad Adelp. c.", "Epist. ad Adelph. c."),
    // the Greek and Hebrew the site lost, or has in another form
    ("ap", "philosophers call ejpieivkeian,", "philosophers call ἐπιείκεια,"),
    ("ap", "able to fix ejpieivkeian [", "able to fix ἐπιείκειαν ["),
    ("ap", "praised ((greek)), i.e.,", "praised διὰ τὴν ἐγκράτειαν καὶ διὰ τὴν πολιτείαν, i.e.,"),
    ("ap", " (greek),signifies", ", signifies"),
    ("ap", "immunities: ((greek)), i.e.:", "immunities: Φήσει δὲ ἀναξίους τινὰς ἀνθρώπους εὐρομένους ἀτέλειαν ἐκδεδυκέναι τὰς λειτουργίας, i.e.:"),
    ("ap", "On the Law of Exemption", "De Iure Immunitatis, l. Semper"),
    ("ap", ", shows: ((greek), ", ", shows: Εἰ καὶ μὴ πασῶν λειτουργιῶν τοὺς πατέρας ὁ τῶν τέκνων ἀριθμὸς ἀνεῖται, "),
    ("ap", "Epaphroditus a ((greek)),", "Epaphroditus a λειτουργός,"),
    ("ap", "called from an altar (", "called from "),
    ("ap", "). What need is there of an etymology", ", an altar. What need is there of an etymology"),
    ("ap", " ((greek)), which also means", " (λαοῖς ἄφεσις), which also means"),
    ("ap", "For it says thus: ((greek)).", "For it says thus: Καὶ ποίησον ἡμᾶς ἀξίους γενέσθαι τοῦ προσφέρειν σοι δεήσεις καὶ ἱκεσίας καὶ θυσίας ἀναιμάκτους ὑπὲρ παντὸς λαοῦ."),
    ("ap", "afterward: [((greek)), ", "afterward: Ἔτι προσφέρομέν σοι τὴν λογικὴν ταύτην καὶ ἀναίμακτον λατρείαν, "),
    // the site's cross-link for the printed page numbers
    ("ap", ". (see [AP IV 1(http://bocl.org?AP+IV+1) and [AP IV 106(http://bocl.org?AP+IV+106))", ". (See p. 119 and 153.)"),
];

// ----------------------------------------------------------------------
// Reading a page

/// The site's entities, as characters (the XML ones are left for the
/// reader).
const ENTITIES: &[(&str, &str)] = &[
    ("&rsquo;", "\u{2019}"),
    ("&lsquo;", "\u{2018}"),
    ("&ldquo;", "\u{201c}"),
    ("&rdquo;", "\u{201d}"),
    ("&ndash;", "\u{2013}"),
    ("&mdash;", "\u{2014}"),
    ("&nbsp;", "\u{a0}"),
    ("&hellip;", "\u{2026}"),
    ("&middot;", "\u{b7}"),
];

/// The page's text (its first `<main>`), as a tree.
fn page_tree(file: &Path) -> Result<El> {
    let name = file.display().to_string();
    let text = std::fs::read_to_string(file)?;
    let start = text.find("<main>").ok_or_else(|| Error::Invalid(format!("{name}: no <main>")))?;
    let end = text[start..].find("</main>").map(|e| start + e + "</main>".len()).ok_or_else(|| Error::Invalid(format!("{name}: <main> isn't closed")))?;
    let mut m = text[start..end].to_string();
    for (e, c) in ENTITIES {
        m = m.replace(e, c);
    }
    // the one void element the pages use
    m = m.replace("<hr>", "<hr/>");
    let mut rest = m.as_str();
    while let Some(i) = rest.find('&') {
        let after = &rest[i..];
        let ok = ["&amp;", "&lt;", "&gt;", "&quot;", "&#39;", "&#43;"].iter().any(|e| after.starts_with(e));
        if !ok {
            return bad(format!("{name}: the entity {:?} isn't known", after.chars().take(10).collect::<String>()));
        }
        rest = &after[1..];
    }
    for void in ["<br", "<img", "<input", "<meta", "<link"] {
        if m.contains(void) {
            return bad(format!("{name}: {void}> isn't known in the text"));
        }
    }
    let root = parse(&m, &name)?;
    root.els().find(|e| e.name == "main").cloned().ok_or_else(|| Error::Invalid(format!("{name}: no <main>")))
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Look {
    i: bool,
    b: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Text(String, Look),
    /// A margin number begins here: the site's id and its number.
    Number(String, String),
    /// A link elsewhere than the site's own citations (only in what is left out).
    SiteLink(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Para,
    /// A heading, by its level.
    Head(u8),
    /// A paragraph in a `blockquote`.
    Quote,
}

#[derive(Debug, Clone)]
struct Block {
    kind: Kind,
    pieces: Vec<Piece>,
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

/// A part as a page has it: its heading and its blocks.
#[derive(Debug, Clone)]
struct SitePart {
    page: String,
    head: String,
    blocks: Vec<Block>,
}

fn ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn check_attrs(e: &El, allowed: &[&str], at: &str) -> Result<()> {
    for (k, _) in &e.attrs {
        if !allowed.contains(&k.as_str()) {
            return bad(format!("{at}: <{} {k}> isn't known", e.name));
        }
    }
    Ok(())
}

struct Reader {
    counts: Counts,
}

impl Reader {
    /// A page's parts. A part is a linked `h3` and the section after it;
    /// on pages without them (the Preface, the Catalog) an `h2` in the page
    /// itself begins one.
    fn page(&mut self, main: &El, page: &str) -> Result<Vec<SitePart>> {
        let mut parts: Vec<SitePart> = Vec::new();
        for e in main.els() {
            let at = format!("{page} byte {}", e.at);
            match (e.name.as_str(), e.attr("class")) {
                ("div", Some("w-full p-5 lg:w-1/2 text-lg text-gray-500")) => {
                    // a page's introduction (the heading of a part of the
                    // Smalcald Articles): a part named after its page
                    if !e.plain().trim().is_empty() {
                        let blocks = self.blocks(e, page)?;
                        parts.push(SitePart { page: page.to_string(), head: format!("({page})"), blocks });
                    }
                }
                ("div", Some("next-previous-box")) => count(&mut self.counts, "the site's links to the next and previous pages, left out", 1),
                ("section", None) => {
                    check_attrs(e, &[], &at)?;
                    for k in &e.kids {
                        match k {
                            Node::Text(t) if t.trim().is_empty() => {}
                            Node::Text(t) => return bad(format!("{at}: text {t:?} outside the part's text")),
                            Node::El(x) if x.name == "a" => {
                                let h = x.els().find(|h| h.name == "h3").ok_or_else(|| Error::Invalid(format!("{at}: a part's link without its heading")))?;
                                parts.push(SitePart { page: page.to_string(), head: ws(&h.plain()), blocks: vec![] });
                            }
                            Node::El(x) if x.name == "section" => {
                                let blocks = self.blocks(x, page)?;
                                parts.last_mut().ok_or_else(|| Error::Invalid(format!("{at}: a part's text before its heading")))?.blocks.extend(blocks);
                            }
                            Node::El(x) => return bad(format!("{at}: <{}> in a part", x.name)),
                        }
                    }
                }
                ("h2", None) => {
                    check_attrs(e, &["id"], &at)?;
                    parts.push(SitePart { page: page.to_string(), head: ws(&e.plain()), blocks: vec![] });
                }
                ("p" | "h1" | "h4" | "h5" | "blockquote" | "hr", None) => {
                    let blocks = self.block(e, page)?;
                    parts.last_mut().ok_or_else(|| Error::Invalid(format!("{at}: text before the page's first heading")))?.blocks.extend(blocks);
                }
                (n, c) => return bad(format!("{at}: <{n} class={c:?}> in <main>")),
            }
        }
        Ok(parts)
    }

    /// The blocks of a part's text.
    fn blocks(&mut self, sec: &El, page: &str) -> Result<Vec<Block>> {
        let mut out = Vec::new();
        for k in &sec.kids {
            match k {
                Node::Text(t) if t.trim().is_empty() => continue,
                Node::Text(t) => return bad(format!("{page}: text {:?} outside a paragraph", t.trim())),
                Node::El(e) => out.extend(self.block(e, page)?),
            }
        }
        Ok(out)
    }

    /// An element of a part's text, as blocks.
    fn block(&mut self, e: &El, page: &str) -> Result<Vec<Block>> {
        let at = format!("{page} byte {}", e.at);
        let kind = match e.name.as_str() {
            "p" => Kind::Para,
            "h1" | "h2" | "h3" | "h4" | "h5" => Kind::Head(e.name[1..].parse().expect("a digit")),
            "blockquote" => {
                check_attrs(e, &[], &at)?;
                for q in e.els() {
                    if q.name != "p" {
                        return bad(format!("{at}: <{}> in a quotation", q.name));
                    }
                }
                return Ok(self.blocks(e, page)?.into_iter().map(|b| Block { kind: Kind::Quote, ..b }).collect());
            }
            "hr" => {
                count(&mut self.counts, "the site's rules between paragraphs, left out", 1);
                return Ok(vec![]);
            }
            "div" if e.attr("class") == Some("note note-border") => {
                count(&mut self.counts, "the site's own notes, left out", 1);
                return Ok(vec![]);
            }
            other => return bad(format!("{at}: <{other}> in a part's text")),
        };
        check_attrs(e, &["id"], &at)?;
        let mut pieces = Vec::new();
        self.inline(e, Look::default(), &mut pieces, &at)?;
        let blk = Block { kind, pieces };
        if blk.text().is_empty() && !blk.pieces.iter().any(|p| matches!(p, Piece::Number(..))) {
            count(&mut self.counts, "empty paragraphs, left out", 1);
            return Ok(vec![]);
        }
        Ok(vec![blk])
    }

    fn inline(&mut self, e: &El, look: Look, out: &mut Vec<Piece>, at: &str) -> Result<()> {
        for k in &e.kids {
            match k {
                Node::Text(t) => match out.last_mut() {
                    Some(Piece::Text(s, l)) if *l == look => s.push_str(t),
                    _ => out.push(Piece::Text(t.clone(), look)),
                },
                Node::El(x) => match (x.name.as_str(), x.attr("class")) {
                    ("em", None) => self.inline(x, Look { i: true, ..look }, out, at)?,
                    ("strong", None) => self.inline(x, Look { b: true, ..look }, out, at)?,
                    ("span", Some("forcespan")) => self.inline(x, look, out, at)?,
                    // a margin number: an empty anchor, then the number
                    ("span", Some("bocanchor" | "")) if x.els().next().is_none() => {
                        if !x.plain().trim().is_empty() {
                            return bad(format!("{at}: an anchor with text {:?}", x.plain()));
                        }
                    }
                    // the Preface's and the Catalog's numbers, inside an anchor
                    ("span", Some("")) => self.inline(x, look, out, at)?,
                    ("span", Some("bocanchor")) => {
                        let id = x.attr("id").ok_or_else(|| Error::Invalid(format!("{at}: a number without an id")))?;
                        let n = x.els().find(|n| n.attr("class") == Some("bocanchor-content")).ok_or_else(|| Error::Invalid(format!("{at}: the anchor {id} without its number")))?;
                        out.push(Piece::Number(id.to_string(), n.plain().trim().to_string()));
                    }
                    ("span", Some("-content")) => {
                        let id = x.attr("id").ok_or_else(|| Error::Invalid(format!("{at}: a number without an id")))?;
                        out.push(Piece::Number(id.trim_end_matches("-acontent").to_string(), x.plain().trim().to_string()));
                    }
                    ("a", None) => {
                        let href = x.attr("href").unwrap_or_default();
                        if !href.starts_with("http://bocl.org?") {
                            out.push(Piece::SiteLink(href.to_string()));
                            self.inline(x, look, out, at)?;
                        } else {
                            count(&mut self.counts, "the site's links to its own pages, their text kept", 1);
                            self.inline(x, look, out, at)?;
                        }
                    }
                    (n, c) => return bad(format!("{at}: <{n} class={c:?}> in a paragraph")),
                },
            }
        }
        Ok(())
    }
}

// ----------------------------------------------------------------------
// Writing

struct Out<'a> {
    doc: &'a DocDef,
    counts: Counts,
    text_used: Vec<usize>,
    heads_used: Vec<usize>,
    left_used: Vec<usize>,
    sections: Vec<Section>,
    /// The article span open now.
    open: Option<String>,
    /// The part's own citation.
    article: Option<String>,
    /// Every citation given, for doubles.
    labels: Vec<String>,
    not_numbers_used: Vec<usize>,
    /// A number was just written before its paragraph: no break.
    held: bool,
    spelled: Vec<usize>,
    greek: Vec<usize>,
}

fn mend(doc: &str, s: &str, used: &mut Vec<usize>, spelled: &mut Vec<usize>, greek: &mut Vec<usize>) -> String {
    let mut s = s.to_string();
    for (k, (site, printed)) in SPELLINGS.iter().enumerate() {
        let n = whole_words(&s, site);
        if n > 0 {
            s = replace_words(&s, site, printed);
            spelled.extend(std::iter::repeat_n(k, n));
        }
    }
    for (k, (d, site, printed, _)) in GREEK.iter().enumerate() {
        let n = if *d == doc { whole_words(&s, site) } else { 0 };
        if n > 0 {
            s = replace_words(&s, site, printed);
            greek.extend(std::iter::repeat_n(k, n));
        }
    }
    for (k, (d, wrong, right)) in TEXT.iter().enumerate() {
        if *d == doc && s.contains(wrong) {
            s = s.replacen(wrong, right, 1);
            used.push(k);
        }
    }
    s
}

/// Drop a space after `[` or `(` and before `,.:;?!)]` (when it follows a
/// word): (the text, how many). `prev` and `next` are the letters of the
/// pieces either side.
fn tidy_spaces(t: &str, prev: Option<char>, next: Option<char>) -> (String, usize) {
    let c: Vec<char> = t.chars().collect();
    let mut out = String::with_capacity(t.len());
    let mut n = 0;
    for (i, &ch) in c.iter().enumerate() {
        if ch.is_whitespace() {
            let before = i.checked_sub(1).map(|j| c[j]).or(prev);
            let after = c.get(i + 1).copied().or(next);
            let opens = matches!(before, Some('[' | '('));
            let closes = matches!(after, Some(',' | '.' | ':' | ';' | '?' | '!' | ')' | ']')) && before.is_some_and(|b| b.is_alphanumeric() || matches!(b, ')' | ']' | '.' | '’' | '”'));
            // an ellipsis or a full stop standing alone is the print's
            let dots = after == Some('.') && c.get(i + 2) == Some(&'.');
            if (opens || closes) && !dots {
                n += 1;
                continue;
            }
        }
        out.push(ch);
    }
    (out, n)
}

/// An answer in the Small Catechism (`–Answer: …`), without its mark.
fn answer(blk: &Block) -> Option<Block> {
    let mut pieces = blk.pieces.clone();
    let k = pieces.iter().position(|p| matches!(p, Piece::Text(..)))?;
    let Piece::Text(t, l) = &pieces[k] else { return None };
    let rest = ["–Answer:", "– Answer:"].iter().find_map(|m| t.trim_start().strip_prefix(m))?;
    pieces[k] = Piece::Text(rest.trim_start().to_string(), *l);
    Some(Block { kind: Kind::Para, pieces })
}

/// How many times `w` stands as a whole word in `s`.
fn whole_words(s: &str, w: &str) -> usize {
    s.match_indices(w).filter(|(i, _)| is_whole(s, *i, w.len())).count()
}

fn is_whole(s: &str, i: usize, len: usize) -> bool {
    !s[..i].chars().next_back().is_some_and(char::is_alphanumeric) && !s[i + len..].chars().next().is_some_and(char::is_alphanumeric)
}

fn replace_words(s: &str, w: &str, by: &str) -> String {
    let mut out = String::new();
    let mut last = 0;
    for (i, _) in s.match_indices(w) {
        if is_whole(s, i, w.len()) {
            out.push_str(&s[last..i]);
            out.push_str(by);
            last = i + w.len();
        }
    }
    out.push_str(&s[last..]);
    out
}

/// The script of a character that isn't Latin: Greek, Hebrew.
fn script(c: char) -> Option<&'static str> {
    match c {
        '\u{0370}'..='\u{03ff}' | '\u{1f00}'..='\u{1fff}' => Some("grc"),
        '\u{0590}'..='\u{05ff}' => Some("hbo"),
        _ => None,
    }
}

/// A margin number's citation: the site's id (`ac-iv-0002`) and number
/// (`2`) → `AC 4.2`.
fn number_label(doc: &DocDef, section: Option<&str>, id: &str, n: &str) -> Result<Option<String>> {
    let digits: String = n.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        // the Small Catechism's `*`: the site's, not a number
        return Ok(None);
    }
    if doc.key == "sc" {
        // the site's own numbering (`1`, `1b`, …): the print's is in `SC_NUMBERS`
        return Ok(None);
    }
    let num: u32 = digits.parse().map_err(|_| Error::Invalid(format!("{id}: the number {n:?}")))?;
    let stem = id.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-');
    let stem = stem.split("-%!d").next().unwrap_or(stem);
    let mut it = stem.split('-');
    let p = it.next().unwrap_or_default();
    let rest: Vec<&str> = it.collect();
    let label = |part: &str| -> Option<String> {
        if let Some(r) = roman(part).filter(|_| part.chars().all(|c| c.is_ascii_lowercase())) {
            return Some(r.to_string());
        }
        match part {
            "preface" => Some("Preface".into()),
            "conclusion" => Some("Conclusion".into()),
            "ivib" => Some("4b".into()),
            "post" => Some("Preface".into()),
            "ruleandnorm" | "rule-and-norm" => Some("RN".into()),
            "signatories" => Some("Signatures".into()),
            _ => None,
        }
    };
    let cited = match (doc.key, p, rest.as_slice()) {
        // a bare number: the part's own
        (_, "", []) => section.map(String::from).or_else(|| (!doc.cited.is_empty()).then(|| doc.cited.to_string())).ok_or_else(|| Error::Invalid(format!("{}: the number {id:?} in a part not cited", doc.key)))?,
        ("lc", "lc", ["preface"]) => "LC Short Preface".into(),
        // articles printed as one keep their joined number (SPEC §14.1)
        ("ap", "ap", ["vii"]) => "Ap 7/8".into(),
        ("ac", "ac", [a]) | ("ap", "ap", [a]) | ("lc", "lc", [a]) | ("ep", "ep", [a]) | ("sd", "sd", [a]) => format!("{} {}", doc.cited, label(a).ok_or_else(|| Error::Invalid(format!("the id {id:?} isn't known")))?),
        ("ep", "ep", ["rule", "and", "norm"]) => format!("{} RN", doc.cited),
        ("sa", "sa", [a, b]) => format!("SA {}.{}", label(a).unwrap_or_default(), label(b).ok_or_else(|| Error::Invalid(format!("the id {id:?} isn't known")))?),
        ("sc", "sc", part) => match part.join("-").as_str() {
            "ten-commandments" => "SC 1",
            "creed" => "SC 2",
            "lords-prayer" => "SC 3",
            "baptism" => "SC 4",
            "christian-confession" => "SC 5",
            "sacrament-altar" => "SC 6",
            "daily-prayers" => "SC Appendix 1",
            "table-duties" => "SC Appendix 2",
            _ => return bad(format!("the margin number {id:?} isn't known in sc")),
        }
        .into(),
        ("tr", "tr", ["i"]) => "Tr".into(),
        ("tr", "tr", ["ii"]) => "Tr".into(),
        ("tr", "tr", ["signatories"]) => "Tr Signatures".into(),
        _ => return bad(format!("the margin number {id:?} isn't known in {}", doc.key)),
    };
    // `AC 4.2`, `Ap 4b.12`, `Ap 7/8.1`, `SA 3.3.1`; `AC Preface 3`
    let sep = if cited.ends_with(|c: char| c.is_ascii_digit() || c == 'b') && cited.contains(' ') { "." } else { " " };
    Ok(Some(format!("{cited}{sep}{num}")))
}

impl Out<'_> {
    /// A new paragraph, unless a number was just written for it.
    fn par(&mut self, b: &mut RunBuilder) {
        if !std::mem::take(&mut self.held) {
            b.brk("par");
        }
    }

    /// A margin number: its article span begins, and the number is shown
    /// as the site and modern printings show it, raised.
    fn begin_article(&mut self, b: &mut RunBuilder, label: String, n: &str, block: Option<&'static str>) -> Result<()> {
        if self.labels.contains(&label) {
            return bad(format!("{}: {label:?} twice", self.doc.key));
        }
        self.labels.push(label.clone());
        if self.open.is_some() {
            b.end_span("article");
        }
        b.begin_span("article", &label);
        self.open = Some(label);
        b.text(&format!("{n} "), &["sup"], &[], block);
        // the paragraph it begins goes on after it
        self.held = true;
        count(&mut self.counts, "margin numbers (the Triglot's paragraph numbers)", 1);
        Ok(())
    }

    fn emit(&mut self, b: &mut RunBuilder, blk: &Block, block: Option<&'static str>) -> Result<()> {
        // verse numbers the site took for margin numbers
        let mut pieces = blk.pieces.clone();
        for i in 1..pieces.len() {
            if let (Piece::Text(before, _), Piece::Number(id, _)) = (&pieces[i - 1], &pieces[i])
                && let Some(k) = NOT_NUMBERS.iter().position(|(d, nid, end, _)| *d == self.doc.key && nid == id && before.trim_end().ends_with(end))
            {
                self.not_numbers_used.push(k);
                count(&mut self.counts, "verse numbers the site made margin numbers, put back", 1);
                let look = if let Piece::Text(_, l) = &pieces[i - 1] { *l } else { Look::default() };
                if let Piece::Text(before, _) = &mut pieces[i - 1] {
                    before.truncate(before.trim_end().len());
                }
                pieces[i] = Piece::Text(NOT_NUMBERS[k].3.to_string(), look);
            }
        }
        // the text in one piece where its look is one, for the mending
        let mut joined: Vec<Piece> = Vec::new();
        for p in pieces {
            match (joined.last_mut(), p) {
                (Some(Piece::Text(a, la)), Piece::Text(b, lb)) if *la == lb => a.push_str(&b),
                (_, p) => joined.push(p),
            }
        }
        // the site's Markdown italics left in its text (`_Given_`)
        let mut pieces = Vec::new();
        for p in joined {
            match p {
                Piece::Text(t, l) if t.contains('_') => {
                    if t.matches('_').count() % 2 == 1 {
                        return bad(format!("{}: an odd `_` in {t:?}", self.doc.key));
                    }
                    for (k, part) in t.split('_').enumerate() {
                        if !part.is_empty() {
                            pieces.push(Piece::Text(part.to_string(), Look { i: l.i || k % 2 == 1, ..l }));
                        }
                    }
                    count(&mut self.counts, "the site's Markdown italics, as italics", t.matches('_').count() / 2);
                }
                p => pieces.push(p),
            }
        }
        // the site's spaces inside brackets and before punctuation, from
        // its links (`[ Ps. 147:11 ]`, `Matt. 23:13f , who`)
        let mut spaces = 0;
        for k in 0..pieces.len() {
            let next = match pieces.get(k + 1) {
                Some(Piece::Text(t, _)) => t.chars().next(),
                _ => None,
            };
            let prev = match k.checked_sub(1).map(|j| &pieces[j]) {
                Some(Piece::Text(t, _)) => t.chars().last(),
                _ => None,
            };
            if let Piece::Text(t, _) = &mut pieces[k] {
                let (s, n) = tidy_spaces(t, prev, next);
                // the page's line ends are spaces
                *t = s.split('\n').collect::<Vec<_>>().join(" ");
                while t.contains("  ") {
                    *t = t.replace("  ", " ");
                }
                spaces += n;
            }
        }
        if spaces > 0 {
            count(&mut self.counts, "the site's spaces inside brackets and before punctuation, left out", spaces);
        }
        let blk = &Block { kind: blk.kind, pieces };
        // the text, mended, for references across markup
        let mut texts: Vec<(usize, String, Look)> = Vec::new();
        let mut whole = String::new();
        for p in &blk.pieces {
            if let Piece::Text(t, l) = p {
                let t = mend(self.doc.key, t, &mut self.text_used, &mut self.spelled, &mut self.greek);
                // the print's Hebrew is upright, where the site's letters for it are italic
                let mut l = *l;
                if l.i && t.chars().any(|c| script(c) == Some("hbo")) && t.chars().all(|c| script(c) == Some("hbo") || !c.is_alphabetic()) {
                    l.i = false;
                    count(&mut self.counts, "Hebrew the site sets in italics, upright as printed", 1);
                }
                texts.push((whole.len(), t.clone(), l));
                whole.push_str(&t);
            }
        }
        let found = sheaf_refs::prose::find(&whole);
        count(&mut self.counts, "references in the text, linked", found.len());
        let mut ti = 0;
        for p in &blk.pieces {
            match p {
                Piece::SiteLink(href) => return bad(format!("{}: a paragraph kept links to the site's page {href}: {:?}", self.doc.key, blk.text())),
                Piece::Number(id, n) => {
                    let label = number_label(self.doc, self.article.as_deref(), id, n)?;
                    if let Some(mut label) = label {
                        // the Short Preface's numbers start again at its list of the chief parts
                        if let Some(k) = label.strip_prefix("LC Short Preface ") {
                            let run = if self.labels.iter().any(|l| l == "LC Short Preface 1.1") && (k == "1" || self.labels.iter().any(|l| l.starts_with("LC Short Preface 2."))) { 2 } else { 1 };
                            label = format!("LC Short Preface {run}.{k}");
                        }
                        self.begin_article(b, label, n, block).map_err(|e| Error::Invalid(format!("{e} ({id}, {:?})", blk.text().chars().take(60).collect::<String>())))?;
                    } else if self.doc.key == "sc" && n != "*" {
                        count(&mut self.counts, "the site's own numbers in the Small Catechism, left out (the print's are put in)", 1);
                    } else {
                        count(&mut self.counts, "the site's marks that aren't numbers, left out", 1);
                    }
                }
                Piece::Text(..) => {
                    let (start, t, l) = &texts[ti];
                    ti += 1;
                    let mut cuts = vec![0, t.len()];
                    for f in &found {
                        for x in [f.start, f.end] {
                            if x > *start && x < start + t.len() {
                                cuts.push(x - start);
                            }
                        }
                    }
                    // Greek and Hebrew in their own spans
                    let mut prev = None;
                    for (i, c) in t.char_indices() {
                        let s = script(c).or(if c.is_alphabetic() { None } else { prev });
                        if s != prev && (c.is_alphabetic() || s.is_none()) {
                            cuts.push(i);
                        }
                        if c.is_alphabetic() {
                            prev = s;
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
                        if l.b {
                            styles.push("b");
                        }
                        let lang = seg.chars().find(|c| c.is_alphabetic()).and_then(script);
                        if let Some(lang) = lang {
                            b.begin_span("lang", lang);
                            count(&mut self.counts, if lang == "grc" { "Greek words and phrases" } else { "Hebrew words" }, 1);
                        }
                        b.text(seg, &styles, &refs, block);
                        if lang.is_some() {
                            b.end_span("lang");
                        }
                    }
                }
            }
        }
        // a number inside the paragraph doesn't hold the next one
        self.held = false;
        Ok(())
    }
}

/// Read the document's pages from the site's folder.
fn site_parts(root: &Path, doc: &DocDef, counts: &mut Counts) -> Result<Vec<SitePart>> {
    let mut rd = Reader { counts: std::mem::take(counts) };
    let mut parts = Vec::new();
    for p in doc.pages {
        let file = root.join(p).join("index.html");
        let main = page_tree(&file)?;
        parts.extend(rd.page(&main, p)?);
    }
    *counts = rd.counts;
    Ok(parts)
}

pub fn read(root: &Path, naming: &Naming) -> Result<Doc> {
    let mut counts = Counts::new();
    let mut sections = Vec::new();
    let mut text_used = Vec::new();
    let mut heads_used = Vec::new();
    let mut left_used = Vec::new();
    let mut not_numbers_used = Vec::new();
    let mut sc_questions_used = Vec::new();
    let mut spelled = Vec::new();
    let mut greek = Vec::new();
    let mut sc_at = 0;
    let mut parts_used = Vec::new();
    let mut unknown = Vec::new();
    for doc in DOCS {
        let site = site_parts(root, doc, &mut counts)?;
        let mut out = Out { doc, counts: std::mem::take(&mut counts), text_used: vec![], heads_used: vec![], left_used: vec![], sections: vec![], open: None, article: None, labels: vec![], not_numbers_used: vec![], held: false, spelled: vec![], greek: vec![] };
        // the document's own section, its printed title, when it has parts
        if !doc.title.is_empty() {
            let mut b = RunBuilder::default();
            for l in doc.title {
                b.brk("par");
                match l.strip_prefix('|') {
                    Some(l) => b.text(l, &[], &[], None),
                    None => b.text(l, &[], &[], Some("heading")),
                }
            }
            out.sections.push(Section { title: doc.name.to_string(), depth: 0, runs: b.take(), article: None, ..Default::default() });
        }
        let depth = usize::from(!doc.title.is_empty());
        // the parts, in the printing's order
        let mut known = Vec::new();
        for part in &site {
            match PARTS.iter().position(|(d, h, ..)| *d == doc.key && *h == part.head) {
                Some(k) => known.push((k, part)),
                None => unknown.push(format!("{} {}: {:?} ({} blocks; first {:?})", doc.key, part.page, part.head, part.blocks.len(), part.blocks.first().map(|b| b.text().chars().take(60).collect::<String>()))),
            }
        }
        known.sort_by_key(|(k, _)| *k);
        let mut b = RunBuilder::default();
        let mut current: Option<Section> = None;
        for (k, part) in known {
            parts_used.push(k);
            let (_, _, printed, title, cited) = PARTS[k];
            if printed == "-" {
                count(&mut out.counts, "parts left out: the site's own, or given twice", 1);
                continue;
            }
            if printed != "+" {
                // a new section: the one before ends
                if let Some(mut sec) = current.take() {
                    if out.open.take().is_some() {
                        b.end_span("article");
                    }
                    sec.runs = b.take();
                    out.sections.push(sec);
                }
                let article = (!cited.is_empty()).then(|| if doc.cited.is_empty() { cited.to_string() } else { format!("{} {cited}", doc.cited) });
                out.article = article.clone();
                // a number the print sets at the part's heading
                if let Some((c, "^", n)) = SC_NUMBERS.get(sc_at)
                    && doc.key == "sc"
                    && *c == cited
                {
                    sc_at += 1;
                    b.brk("par");
                    out.begin_article(&mut b, format!("SC {cited}.{n}"), &n.to_string(), Some("heading"))?;
                }
                let held = std::mem::take(&mut out.held);
                let lines: Vec<&str> = printed.split('\n').filter(|l| !l.is_empty()).collect();
                if lines.is_empty() {
                    count(&mut out.counts, "parts printed without a heading", 1);
                }
                for (i, l) in lines.iter().enumerate() {
                    if i > 0 || !held {
                        b.brk("par");
                    }
                    b.text(l, &[], &[], Some("heading"));
                }
                if printed != part.head {
                    count(&mut out.counts, "parts' headings as printed (the site's differ)", 1);
                }
                let title = if !title.is_empty() { title.to_string() } else { lines.last().map(|l| l.to_string()).unwrap_or_else(|| part.head.clone()) };
                current = Some(Section { title, depth, runs: vec![], article, ..Default::default() });
            } else {
                count(&mut out.counts, "parts the site divides that the printing doesn't, joined", 1);
            }
            let cited = PARTS[k].4;
            for (i, blk) in part.blocks.iter().enumerate() {
                let t = blk.text();
                if let Some(j) = LEAVE_OUT.iter().position(|(d, start, _)| *d == doc.key && t.starts_with(start)) {
                    out.left_used.push(j);
                    count(&mut out.counts, "paragraphs the site added, left out", 1);
                    continue;
                }
                let mut blk = blk.clone();
                let mut block: Option<&'static str> = None;
                if doc.key == "sc" {
                    // the print's numbers
                    if let Some((c, start, n)) = SC_NUMBERS.get(sc_at)
                        && *c == cited
                        && *start != "^"
                        && t.starts_with(start)
                    {
                        sc_at += 1;
                        out.par(&mut b);
                        // the number goes with what it begins: a question, an answer, a heading
                        let block = if answer(&blk).is_some() {
                            Some("answer")
                        } else if part.blocks.get(i + 1).is_some_and(|n| answer(n).is_some()) {
                            Some("question")
                        } else if matches!(blk.kind, Kind::Head(_)) && !SC_TEXT_HEADS.iter().any(|h| t.starts_with(h)) {
                            Some("heading")
                        } else {
                            None
                        };
                        out.begin_article(&mut b, format!("SC {cited}.{n}"), &n.to_string(), block)?;
                    }
                    // questions and answers, as the print sets them
                    if let Some(a) = answer(&blk) {
                        blk = a;
                        block = Some("answer");
                        count(&mut out.counts, "answers", 1);
                    } else if part.blocks.get(i + 1).is_some_and(|n| answer(n).is_some()) {
                        let printed = match SC_QUESTIONS.iter().position(|(q, _)| *q == t) {
                            Some(j) => {
                                sc_questions_used.push(j);
                                SC_QUESTIONS[j].1.to_string()
                            }
                            None => format!("{} — Answer.", t.trim_end()),
                        };
                        out.par(&mut b);
                        for (i, l) in printed.split('\n').enumerate() {
                            if i > 0 {
                                b.brk("line");
                            }
                            out.emit(&mut b, &Block { kind: Kind::Para, pieces: vec![Piece::Text(l.to_string(), Look::default())] }, Some("question"))?;
                        }
                        count(&mut out.counts, "questions", 1);
                        continue;
                    }
                }
                // headings worded as printed; paragraphs the site makes headings
                let key = format!("{} {cited}", doc.key);
                let head = HEADINGS.iter().position(|(d, s, _)| *d == key && *s == t).or_else(|| HEADINGS.iter().position(|(d, s, _)| *d == doc.key && *s == t));
                if let Some(j) = head {
                    out.heads_used.push(j);
                    let p = HEADINGS[j].2;
                    let numbers: Vec<Piece> = blk.pieces.iter().filter(|p| matches!(p, Piece::Number(..))).cloned().collect();
                    if p == "-" {
                        if !numbers.is_empty() && doc.key != "sc" {
                            return bad(format!("{}: the heading {t:?} left out has a number", doc.key));
                        }
                        count(&mut out.counts, "headings the site added or gave twice, left out", 1);
                        continue;
                    }
                    if p == "|" {
                        count(&mut out.counts, "the site's headings that are printed as paragraphs", 1);
                        out.par(&mut b);
                        out.emit(&mut b, &blk, block)?;
                        continue;
                    }
                    count(&mut out.counts, "headings worded as printed (the site's differ)", 1);
                    for (i, l) in p.split('\n').enumerate() {
                        let mut pieces = if i == 0 { numbers.clone() } else { vec![] };
                        let (l, block) = match l.strip_prefix('|') {
                            Some(l) => (l, None),
                            None => (l, Some("heading")),
                        };
                        pieces.push(Piece::Text(l.to_string(), Look::default()));
                        out.par(&mut b);
                        out.emit(&mut b, &Block { kind: Kind::Head(4), pieces }, block)?;
                    }
                    continue;
                }
                if doc.key == "sc" && matches!(blk.kind, Kind::Head(_)) && SC_TEXT_HEADS.iter().any(|h| t.starts_with(h)) {
                    blk.kind = Kind::Para;
                    count(&mut out.counts, "the catechism's words, which the site sets as headings, as text", 1);
                }
                match blk.kind {
                    Kind::Head(_) => {
                        out.par(&mut b);
                        out.emit(&mut b, &blk, Some("heading"))?;
                    }
                    Kind::Para | Kind::Quote => {
                        out.par(&mut b);
                        if blk.kind == Kind::Quote {
                            count(&mut out.counts, "paragraphs quoted (the site's blockquote)", 1);
                        }
                        out.emit(&mut b, &blk, block)?;
                    }
                }
            }
        }
        if let Some(mut sec) = current.take() {
            if out.open.take().is_some() {
                b.end_span("article");
            }
            sec.runs = b.take();
            out.sections.push(sec);
        }
        text_used.extend(out.text_used.iter().copied());
        heads_used.extend(out.heads_used.iter().copied());
        left_used.extend(out.left_used.iter().copied());
        not_numbers_used.extend(out.not_numbers_used.iter().copied());
        spelled.extend(out.spelled.iter().copied());
        greek.extend(out.greek.iter().copied());
        counts = out.counts;
        sections.extend(out.sections);
    }
    if let Some((c, start, n)) = SC_NUMBERS.get(sc_at) {
        return bad(format!("sc: the print's number {n} (SC {c}, at {start:?}) wasn't placed"));
    }
    if !unknown.is_empty() {
        return bad(format!("{} parts not in PARTS:\n{}", unknown.len(), unknown.join("\n")));
    }
    let once = |used: &[usize], n: usize, what: &str, show: &dyn Fn(usize) -> String| -> Vec<String> {
        (0..n).filter(|k| used.iter().filter(|x| *x == k).count() != 1).map(|k| format!("{what} {} matched {} times, not once", show(k), used.iter().filter(|x| **x == k).count())).collect()
    };
    let mut wrong = once(&parts_used, PARTS.len(), "the part", &|k| format!("{:?}", PARTS[k].1));
    // a heading the site repeats is worded once here
    wrong.extend((0..HEADINGS.len()).filter(|k| !heads_used.contains(k)).map(|k| format!("the heading {:?} matched nothing", HEADINGS[k].1)));
    wrong.extend(once(&sc_questions_used, SC_QUESTIONS.len(), "the question", &|k| format!("{:?}", SC_QUESTIONS[k].0)));
    wrong.extend(once(&left_used, LEAVE_OUT.len(), "the paragraph left out", &|k| format!("{:?}", LEAVE_OUT[k].1)));
    wrong.extend(once(&not_numbers_used, NOT_NUMBERS.len(), "the verse number", &|k| format!("{:?}", NOT_NUMBERS[k].1)));
    wrong.extend(once(&text_used, TEXT.len(), "the correction", &|k| format!("{:?}", TEXT[k].1)));
    if !wrong.is_empty() {
        return bad(format!("tables that didn't match:\n{}", wrong.join("\n")));
    }
    wrong.extend((0..GREEK.len()).filter(|&k| greek.iter().filter(|x| **x == k).count() != GREEK[k].3).map(|k| format!("the Greek {:?} matched {} times, not {}", GREEK[k].1, greek.iter().filter(|x| **x == k).count(), GREEK[k].3)));
    wrong.extend((0..SPELLINGS.len()).filter(|k| !spelled.contains(k)).map(|k| format!("the spelling {:?} matched nothing", SPELLINGS[k].0)));
    if !wrong.is_empty() {
        return bad(format!("tables that didn't match:\n{}", wrong.join("\n")));
    }
    count(&mut counts, "the site's words mended from the scans", text_used.len());
    count(&mut counts, "the site's spellings, as printed (fullness: fulness)", spelled.len());
    count(&mut counts, "the Greek and Hebrew the site writes in Latin letters, as printed", greek.len());
    let revision = naming.revision.clone();
    let meta: Vec<(String, String)> = vec![
        ("resource.id".into(), naming.id.clone()),
        ("resource.version".into(), revision.clone()),
        ("resource.title".into(), naming.title.clone().unwrap_or_else(|| "The Book of Concord (Triglot Concordia, 1921)".into())),
        ("resource.abbreviation".into(), naming.abbrev.clone()),
        ("resource.language".into(), "en".into()),
        ("license.spdx".into(), "LicenseRef-public-domain".into()),
        ("license.permitted_uses".into(), crate::ALL_USES.into()),
        (
            "license.notes".into(),
            "The English translation of the Triglot Concordia (St. Louis: Concordia Publishing House, 1921), by F. Bente and W. H. T. Dau, is in the public domain. The text is bookofconcord.org's, which says of it: \"These texts are in the public domain and may be freely copied.\" The site edits the printing: its Scripture references are written as chapter and verse (printed \"Rom. 5, 1\"), at times with the book named or the verse corrected, and its punctuation and its spelling of compounds (\"today\", \"anyone\", printed \"to-day\", \"any one\") are its own; those edits are kept. Its other changes to the words, its headings and the Greek and Hebrew it lost are put back as printed, from the scans of the 1921 printing, and what it added is left out. The margin numbers are the Triglot's, the Small Catechism's read from the printing (the site numbers it otherwise). The Saxon Visitation Articles (1592), which the Triglot prints after the Catalog of Testimonies, are not on the site and not in this resource.".into(),
        ),
        ("provenance.source".into(), "https://bookofconcord.org/".into()),
        ("provenance.revision".into(), revision),
        ("provenance.converter".into(), concat!("sheaf-import-confessions ", env!("CARGO_PKG_VERSION")).into()),
        ("book.translator".into(), "F. Bente".into()),
        ("book.translator".into(), "W. H. T. Dau".into()),
        ("book.published".into(), "1921".into()),
        ("book.description".into(), "The confessions of the Lutheran Church gathered in the Book of Concord (1580): the three creeds, the Augsburg Confession and its Apology, the Smalcald Articles and the Treatise on the Power and Primacy of the Pope, Luther's Small and Large Catechisms, and the Formula of Concord, with the Catalog of Testimonies, in the English of the Triglot Concordia.".into()),
    ];
    Ok(Doc { sections, layers: vec![], meta, report: counts.into_iter().collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(key: &str) -> &'static DocDef {
        DOCS.iter().find(|d| d.key == key).expect("a document")
    }

    fn read_page(html: &str) -> Result<(Vec<SitePart>, Counts)> {
        let root = parse(html, "test")?;
        let main = root.els().find(|e| e.name == "main").expect("a main");
        let mut rd = Reader { counts: Counts::new() };
        let parts = rd.page(main, "test")?;
        Ok((parts, rd.counts))
    }

    #[test]
    fn a_page_read_into_parts_and_pieces() {
        let html = "<main><h2 id=\"x\">Article IV</h2>\
            <p><span id=\"ap-xxiv-0079\" class=\"bocanchor\"><span id=\"ap-xxiv-0079-acontent\" class=\"bocanchor-content\">79</span></span> \
            <em>Leitourgiva</em>, they say, <a href=\"http://bocl.org?AP+IV+1\">AP IV 1</a>.</p>\
            <p> </p><hr/></main>";
        let (parts, counts) = read_page(html).unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].head, "Article IV");
        let p = &parts[0].blocks[0];
        assert_eq!(p.pieces[0], Piece::Number("ap-xxiv-0079".into(), "79".into()));
        assert!(p.pieces.contains(&Piece::Text("Leitourgiva".into(), Look { i: true, b: false })));
        assert_eq!(p.text(), "Leitourgiva, they say, AP IV 1.");
        assert_eq!(counts["empty paragraphs, left out"], 1);
        assert_eq!(counts["the site's rules between paragraphs, left out"], 1);
        assert_eq!(counts["the site's links to its own pages, their text kept"], 1);
    }

    #[test]
    fn what_isnt_known_is_refused() {
        for html in [
            "<main><h2>A</h2><p>a <i>b</i></p></main>",
            "<main><h2>A</h2><p class=\"x\">a</p></main>",
            "<main><h2>A</h2><p>a <span class=\"new\">b</span></p></main>",
            "<main><h2>A</h2><table></table></main>",
            "<main><p>text before a heading</p></main>",
            "<main><h2>A</h2><blockquote><h4>b</h4></blockquote></main>",
        ] {
            assert!(read_page(html).is_err(), "{html}");
        }
    }

    #[test]
    fn margin_numbers_cited_by_the_usual_names() {
        let l = |d: &str, section: Option<&str>, id: &str, n: &str| number_label(doc(d), section, id, n).unwrap();
        assert_eq!(l("ac", None, "ac-iv-0002", "2").as_deref(), Some("AC 4.2"));
        assert_eq!(l("ap", None, "ap-ivib-0012", "12").as_deref(), Some("Ap 4b.12"));
        assert_eq!(l("ap", None, "ap-vii-0001", "1").as_deref(), Some("Ap 7/8.1"));
        assert_eq!(l("sa", None, "sa-iii-iii-0001", "1").as_deref(), Some("SA 3.3.1"));
        assert_eq!(l("tr", None, "tr-signatories-0005", "5").as_deref(), Some("Tr Signatures 5"));
        assert_eq!(l("lc", None, "lc-i-0050", "50").as_deref(), Some("LC 1.50"));
        assert_eq!(l("sd", None, "sd-vii-0035", "35").as_deref(), Some("SD 7.35"));
        assert_eq!(l("ep", None, "ep-ruleandnorm-0005", "5").as_deref(), Some("Ep RN 5"));
        // a bare number is the part's
        assert_eq!(l("ac", Some("AC Preface"), "0003", "3").as_deref(), Some("AC Preface 3"));
        // the Small Catechism's numbers are the print's, not the site's
        assert_eq!(l("sc", None, "sc-creed-0001", "1"), None);
        assert_eq!(l("ac", None, "ac-iv-0002", "*"), None);
        assert!(number_label(doc("ac"), None, "ac-new-0001", "1").is_err());
    }

    #[test]
    fn the_greek_put_back_by_whole_words() {
        let (mut used, mut spelled, mut greek) = (vec![], vec![], vec![]);
        let s = mend("ap", "this latreiva, and latreivas, and the fullness", &mut used, &mut spelled, &mut greek);
        assert_eq!(s, "this λατρεία, and latreivas, and the fulness");
        assert_eq!(greek, [0]);
        assert_eq!(spelled, [0]);
        // only in its own document
        let (mut used, mut spelled, mut greek) = (vec![], vec![], vec![]);
        assert_eq!(mend("sd", "latreiva", &mut used, &mut spelled, &mut greek), "latreiva");
        assert!(greek.is_empty());
    }

    #[test]
    fn spaces_tidied_inside_brackets_and_before_punctuation() {
        assert_eq!(tidy_spaces("[ the Son ] , and ( so )", None, None), ("[the Son], and (so)".to_string(), 5));
        // so does a space before `..`
        assert_eq!(tidy_spaces("and so ..", None, None).0, "and so ..");
    }

    #[test]
    fn answers_lose_their_mark() {
        let blk = Block { kind: Kind::Para, pieces: vec![Piece::Text("– Answer: I believe".into(), Look::default())] };
        assert_eq!(answer(&blk).unwrap().text(), "I believe");
        let blk = Block { kind: Kind::Para, pieces: vec![Piece::Text("What is this?".into(), Look::default())] };
        assert!(answer(&blk).is_none());
    }

    #[test]
    fn the_tables_name_known_documents() {
        let known = |d: &str| DOCS.iter().any(|x| x.key == d);
        for (d, ..) in PARTS {
            assert!(known(d), "{d}");
        }
        for (d, ..) in TEXT {
            assert!(known(d), "{d}");
        }
        for (d, ..) in GREEK {
            assert!(known(d), "{d}");
        }
        for (d, ..) in LEAVE_OUT {
            assert!(known(d), "{d}");
        }
        for (_, _, printed, _) in GREEK {
            assert!(printed.chars().any(|c| script(c).is_some()), "{printed}");
        }
    }
}
