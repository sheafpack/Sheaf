//! Conformance checks of Sheaf resources against independent data.
//!
//! `sheaf-conformance tahot <wlc.sheaf> <TAHOT files...>` compares an OSHB
//! import with STEPBible's TAHOT (Translators Amalgamated Hebrew OT, Tyndale
//! House / STEPBible.org, CC BY 4.0). Both derive from the Leningrad Codex
//! but were tagged independently, so agreement is real evidence and
//! disagreement is worth reading.
//!
//! TAHOT follows the qere, so it is compared with the Sheaf "as read" text:
//! the main stream with each ketiv span replaced by its qere tokens.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use sheaf_core::Resource;
use sheaf_import_oshb::hebrew_norm;

#[derive(Default, Clone)]
struct Word {
    norm: String,
    strongs: Vec<String>,
}

/// Normalise a STEPBible dStrong ("H0430G", "H1254A", "H7225") to "H430".
fn norm_strongs(s: &str) -> Option<String> {
    let s = s.trim();
    let rest = s.strip_prefix('H')?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let n: u32 = digits.parse().ok()?;
    // H9001+ are STEPBible extensions (prefixes, pronominal suffixes), not Strong's
    if n >= 9000 {
        return None;
    }
    Some(format!("H{n}"))
}

struct Tahot {
    verses: BTreeMap<String, Vec<Word>>,
    /// word types skipped (restored text R, LXX-based additions X)
    skipped: BTreeMap<String, usize>,
    /// verses where TAHOT itself marks a manuscript variant: any word type
    /// other than plain `L` or `Q(K)`, or a qere that omits a written word
    variant_marked: BTreeSet<String>,
}

/// Parse TAHOT word lines into Hebrew-numbered verses.
fn read_tahot(files: &[PathBuf]) -> Result<Tahot> {
    let mut verses: BTreeMap<String, Vec<Word>> = BTreeMap::new();
    let mut variant_marked = BTreeSet::new();
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    for f in files {
        let text = std::fs::read_to_string(f).with_context(|| format!("reading {}", f.display()))?;
        for line in text.lines() {
            // e.g. "Gen.31.55(32.1)#01=L\tוַ/יַּשְׁכֵּ֨ם\t...\tH9001/{H7925}\t..."
            let Some((head, rest)) = line.split_once('\t') else { continue };
            let Some((r, ty)) = head.split_once('=') else { continue };
            let Some((r, _word_no)) = r.split_once('#') else { continue };
            let mut parts = r.splitn(2, '.');
            let (Some(book), Some(cv)) = (parts.next(), parts.next()) else { continue };
            let Some(book) = sheaf_refs::book(book).map(|b| b.osis) else { continue };
            if !cv.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            // Hebrew numbering is in parentheses when it differs from English.
            let heb_cv = match (cv.find('('), cv.find(')')) {
                (Some(a), Some(b)) => &cv[a + 1..b],
                _ => cv,
            };
            let heb_ref = format!("{book}.{heb_cv}");
            // Leningrad text (L*), its qere (Q*), and variant word divisions (V)
            if !(ty.starts_with('L') || ty.starts_with('Q') || ty.starts_with('V')) {
                *skipped.entry(ty.to_string()).or_default() += 1;
                continue;
            }
            let cols: Vec<&str> = rest.split('\t').collect();
            // the word itself is before the first '\'; after it come maqaf,
            // sof pasuq and paragraph marks (פ/ס)
            let hebrew = cols.first().copied().unwrap_or_default();
            // drop trailing segments that are only punctuation (maqaf, sof
            // pasuq) or a lone paragraph mark; keep maqaf-joined word parts
            let hebrew: String = hebrew
                .split('\\')
                .enumerate()
                .filter(|(i, seg)| *i == 0 || !matches!(hebrew_norm(seg).as_str(), "" | "פ" | "ס"))
                .map(|(_, seg)| seg)
                .collect();
            let dstrongs = cols.get(3).copied().unwrap_or_default();
            let mut strongs = Vec::new();
            let mut s = dstrongs;
            while let Some(a) = s.find('{') {
                let Some(b) = s[a..].find('}') else { break };
                if let Some(n) = norm_strongs(&s[a + 1..a + b]) {
                    strongs.push(n);
                }
                s = &s[a + b + 1..];
            }
            let norm = hebrew_norm(&hebrew);
            if !(ty == "L" || ty == "Q(K)") || norm.is_empty() {
                variant_marked.insert(heb_ref.clone());
            }
            verses.entry(heb_ref).or_default().push(Word { norm, strongs });
        }
    }
    if verses.is_empty() {
        bail!("no TAHOT word lines found");
    }
    Ok(Tahot { verses, skipped, variant_marked })
}

/// Read the Sheaf resource as read: main stream with ketiv spans replaced by
/// their qere tokens. Strong's numbers exclude prefix-only lemmas.
fn read_sheaf_as_read(r: &Resource) -> Result<BTreeMap<String, Vec<Word>>> {
    let db = r.sql();
    let strongs = r.layer_values("strongs")?;
    // ketiv base start -> (base_last, qere positions)
    let mut replace: HashMap<i64, (i64, Vec<i64>)> = HashMap::new();
    let mut qere_only: HashMap<i64, Vec<i64>> = HashMap::new(); // insert after main pos
    {
        let mut st = db.prepare("SELECT base_first, base_last, alt_first, alt_last FROM sheaf_reading WHERE kind = 'qere'")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<i64>>(3)?)))?;
        for row in rows {
            let (bf, bl, af, al) = row?;
            let alt: Vec<i64> = match (af, al) {
                (Some(a), Some(b)) => (a..=b).collect(),
                _ => vec![],
            };
            match (bf, bl) {
                (Some(f), Some(l)) => {
                    replace.insert(f, (l, alt));
                }
                // qere without ketiv: the qere tokens sit right after the preceding main token
                _ => {
                    if let Some(&first) = alt.first() {
                        qere_only.entry(first - 1).or_default().extend(alt);
                    }
                }
            }
        }
    }
    let mut norms: HashMap<i64, (String, String)> = HashMap::new();
    {
        let mut st = db.prepare("SELECT pos, COALESCE(stream, 'main'), text FROM sheaf_token")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
        for row in rows {
            let (pos, stream, text) = row?;
            norms.insert(pos, (stream, hebrew_norm(&text)));
        }
    }
    let word = |pos: i64| Word { norm: norms[&pos].1.clone(), strongs: strongs.get(&pos).cloned().unwrap_or_default() };
    let own = r.versification()?;
    let mut out = BTreeMap::new();
    let mut st = db.prepare("SELECT ref, first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND chapter > 0")?;
    let rows = st.query_map([&own], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?;
    for row in rows {
        let (vref, first, last) = row?;
        let mut words = Vec::new();
        let mut pos = first;
        while pos <= last {
            if norms[&pos].0 != "main" {
                pos += 1;
                continue;
            }
            if let Some((base_last, alt)) = replace.get(&pos) {
                words.extend(alt.iter().map(|&q| word(q)));
                pos = base_last + 1;
                continue;
            }
            words.push(word(pos));
            if let Some(q) = qere_only.get(&pos) {
                words.extend(q.iter().map(|&q| word(q)));
            }
            pos += 1;
        }
        out.insert(vref, words);
    }
    Ok(out)
}

/// Verses where the WLC carries an editorial note with the given code.
fn verses_with_note(r: &Resource, code: &str) -> Result<BTreeSet<String>> {
    let mut st = r.sql().prepare(
        "SELECT DISTINCT v.ref FROM sheaf_token_attr a
           JOIN sheaf_layer l ON l.lid = a.lid AND l.id = 'oshb.note'
           JOIN sheaf_verse v ON a.pos BETWEEN v.first_pos AND v.last_pos
          WHERE a.value = ?1",
    )?;
    let rows = st.query_map([code], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn tahot(sheaf: PathBuf, files: Vec<PathBuf>) -> Result<bool> {
    let r = Resource::open(&sheaf)?;
    // WLC notes: 'q' = ketiv/qere decision relative to BHS, 'k' = consonants
    // read differently from BHS. TAHOT follows BHS in these places.
    let mut q_notes = verses_with_note(&r, "q")?;
    q_notes.extend(verses_with_note(&r, "k")?);
    let Tahot { verses: tahot, skipped, variant_marked } = read_tahot(&files)?;
    let ours = read_sheaf_as_read(&r)?;

    let t_refs: BTreeSet<_> = tahot.keys().collect();
    let o_refs: BTreeSet<_> = ours.keys().collect();
    let only_t: Vec<_> = t_refs.difference(&o_refs).collect();
    let only_o: Vec<_> = o_refs.difference(&t_refs).collect();

    let (mut same_text, mut same_count, mut same_strongs, mut both) = (0, 0, 0, 0);
    let mut text_diffs = Vec::new();
    let mut strongs_diffs = Vec::new();
    let mut totals_t: HashMap<String, usize> = HashMap::new();
    let mut totals_o: HashMap<String, usize> = HashMap::new();
    for (vref, tw) in &tahot {
        let Some(ow) = ours.get(vref) else { continue };
        both += 1;
        let tn: Vec<&str> = tw.iter().map(|w| w.norm.as_str()).collect();
        let on: Vec<&str> = ow.iter().map(|w| w.norm.as_str()).collect();
        // compare consonants of the whole verse (word division can legitimately differ)
        if tn.concat() == on.concat() {
            same_text += 1;
        } else {
            text_diffs.push((vref.clone(), tn.join(" "), on.join(" ")));
        }
        if tw.len() == ow.len() {
            same_count += 1;
        }
        let mut ts: Vec<&str> = tw.iter().flat_map(|w| w.strongs.iter().map(String::as_str)).collect();
        let mut os: Vec<&str> = ow.iter().flat_map(|w| w.strongs.iter().map(String::as_str)).collect();
        for s in &ts {
            *totals_t.entry((*s).into()).or_default() += 1;
        }
        for s in &os {
            *totals_o.entry((*s).into()).or_default() += 1;
        }
        ts.sort_unstable();
        os.sort_unstable();
        if ts == os {
            same_strongs += 1;
        } else {
            strongs_diffs.push(vref.clone());
        }
    }
    let pct = |n: usize| 100.0 * n as f64 / both.max(1) as f64;
    println!("TAHOT verses: {}   Sheaf verses: {}   in both: {both}", tahot.len(), ours.len());
    println!("TAHOT word lines skipped (not in Leningrad/qere): {skipped:?}");
    println!("verses only in TAHOT: {} {:?}", only_t.len(), only_t.iter().take(10).collect::<Vec<_>>());
    println!("verses only in Sheaf: {} {:?}", only_o.len(), only_o.iter().take(10).collect::<Vec<_>>());
    let by_wlc_note = text_diffs.iter().filter(|(v, _, _)| q_notes.contains(v)).count();
    let by_tahot_variant = text_diffs.iter().filter(|(v, _, _)| !q_notes.contains(v) && variant_marked.contains(v)).count();
    let unexplained: Vec<_> = text_diffs.iter().filter(|(v, _, _)| !q_notes.contains(v) && !variant_marked.contains(v)).collect();
    println!("identical consonantal text: {same_text} ({:.2}%)", pct(same_text));
    println!(
        "  differing verses: {} — {by_wlc_note} explained by a WLC note (q/k: L differs from BHS), {by_tahot_variant} by a TAHOT manuscript-variant marking, {} unexplained",
        text_diffs.len(),
        unexplained.len()
    );
    println!("identical word count:       {same_count} ({:.2}%)", pct(same_count));
    println!("identical Strong's multiset: {same_strongs} ({:.2}%)", pct(same_strongs));
    println!("\nStrong's totals (as read)        TAHOT   Sheaf");
    for s in ["H430", "H3068", "H1697", "H559", "H776", "H8064", "H7225", "H853"] {
        println!("  {s:8}                    {:>8} {:>7}", totals_t.get(s).copied().unwrap_or(0), totals_o.get(s).copied().unwrap_or(0));
    }
    println!("\nunexplained text differences:");
    for (v, t, o) in unexplained.iter().take(12) {
        println!("  {v}\n    TAHOT: {t}\n    Sheaf: {o}");
    }
    println!("\nfirst Strong's differences:");
    for v in strongs_diffs.iter().take(6) {
        let fmt = |ws: &Vec<Word>| ws.iter().map(|w| format!("{}[{}]", w.norm, w.strongs.join("+"))).collect::<Vec<_>>().join(" ");
        println!("  {v}\n    TAHOT: {}\n    Sheaf: {}", fmt(&tahot[v]), fmt(&ours[v]));
    }
    // Gate: structure must match exactly; text near-exactly.
    // Josh 21:36-37 are absent from the Leningrad codex (TAHOT marks them restored, type R)
    let only_o_unexpected: Vec<_> = only_o.iter().filter(|v| !matches!(v.as_str(), "Josh.21.36" | "Josh.21.37")).collect();
    let ok = only_t.is_empty() && only_o_unexpected.is_empty() && unexplained.is_empty();
    println!("\nresult: {}", if ok { "PASS" } else { "FAIL" });
    Ok(ok)
}

/// Compare the rendered text of a Sheaf BSB with the publisher's bsb.txt.
fn bsb_text(sheaf: PathBuf, txt: PathBuf, more_known: &[String]) -> Result<bool> {
    let r = Resource::open(&sheaf)?;
    let own = r.versification()?;
    let text = std::fs::read_to_string(&txt)?;
    let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    // Known, documented differences (conformance/README.md)
    let mut known = vec!["Eph.3.14"];
    known.extend(more_known.iter().map(String::as_str));
    let (mut total, mut same, mut unexpected) = (0, 0, Vec::new());
    for line in text.lines() {
        let Some((head, body)) = line.trim_start_matches('\u{feff}').split_once('\t') else { continue };
        let Ok(v) = sheaf_refs::parse_verse(head) else { continue };
        total += 1;
        let ours = match r.verse_exact(&own, &v.osis()) {
            Ok(verse) => verse.text(),
            Err(_) => String::from("<missing>"),
        };
        if squash(&ours) == squash(body) {
            same += 1;
        } else if !known.contains(&v.osis().as_str()) {
            unexpected.push((v.osis(), ours, body.trim().to_string()));
        }
    }
    println!("official verses: {total}; identical (ignoring whitespace): {same} ({:.3}%)", 100.0 * same as f64 / total.max(1) as f64);
    println!("known differences: {:?}", known);
    for (v, o, t) in unexpected.iter().take(10) {
        println!("  {v}\n    Sheaf:    {o}\n    official: {t}");
    }
    let ok = total == 31_102 && unexpected.is_empty();
    println!("result: {}", if ok { "PASS" } else { "FAIL" });
    Ok(ok)
}

/// For an alignment layer, how often does the Strong's number on the
/// aligned token agree with the target token's? Disagreement beyond a few
/// percent means misalignment; small disagreement is tagging convention.
fn align_strongs(sheaf: PathBuf, layer: String, target: PathBuf, min_pct: f64) -> Result<bool> {
    let r = Resource::open(&sheaf)?;
    let t = Resource::open(&target)?;
    let tgt_tids = t.tid_map()?;
    let tgt_strongs = t.layer_values("strongs")?;
    let src_strongs = r.layer_values("strongs")?;
    let src_tids: HashMap<i64, String> = r.tid_map()?.into_iter().map(|(tid, pos)| (pos, tid)).collect();
    let aligned = r.layer_values(&layer)?;
    let (mut both, mut agree, mut dangling) = (0usize, 0usize, 0usize);
    for (pos, values) in &aligned {
        let own_ref = src_tids.get(pos).and_then(|t| t.rsplit_once('!')).map(|(r, _)| r).unwrap_or("");
        for v in values {
            let tid = sheaf_core::resolve_tid(v, own_ref);
            let Some(tpos) = tgt_tids.get(&tid) else {
                dangling += 1;
                continue;
            };
            if let (Some(s), Some(ts)) = (src_strongs.get(pos).and_then(|v| v.first()), tgt_strongs.get(tpos)) {
                both += 1;
                if ts.contains(s) {
                    agree += 1;
                }
            }
        }
    }
    let pct = 100.0 * agree as f64 / both.max(1) as f64;
    println!("{layer}: {} aligned tokens; {both} with Strong's on both sides; {agree} agree ({pct:.2}%); {dangling} point to missing target tokens", aligned.len());
    let ok = dangling == 0 && pct >= min_pct;
    println!("result: {} (threshold {min_pct}%)", if ok { "PASS" } else { "FAIL" });
    Ok(ok)
}

/// Every Strong's-tagged word in a Bible should find its lexicon entry
/// (SPEC.md §11 lookup order: entry key, extended number, plain number).
fn lexicon_coverage(bible: PathBuf, layer: String, lexicon: PathBuf, min_pct: f64) -> Result<bool> {
    use sheaf_import_stepbible::lexicon::unpad;
    let b = Resource::open(&bible)?;
    let l = Resource::open(&lexicon)?;
    let scheme = l.versification()?;
    let keys: HashSet<String> = {
        let mut st = l.sql().prepare("SELECT ref FROM sheaf_verse WHERE scheme = ?1")?;
        st.query_map([&scheme], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?
    };
    let span_values = |id: &str| -> Result<HashSet<String>> {
        let info = l.layer(id)?.with_context(|| format!("lexicon has no {id} layer"))?;
        let mut st = l.sql().prepare("SELECT DISTINCT value FROM sheaf_span_attr WHERE lid = ?1")?;
        Ok(st.query_map([info.lid], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?)
    };
    let extended = span_values("strongs.extended")?;
    let plain = span_values("strongs")?;
    let mut total = 0usize;
    let mut found = 0usize;
    let mut missing: BTreeMap<String, usize> = BTreeMap::new();
    for values in b.layer_values(&layer)?.values() {
        for v in values {
            // OSHB lemma: the lexical part is the last segment, "1254 a" = H1254a
            let v = if layer == "lemma.oshb" {
                let last = v.rsplit('/').next().unwrap_or("").trim();
                let (num, letter) = last.split_once(' ').unwrap_or((last, ""));
                if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                format!("H{}{letter}", num.trim_start_matches('0'))
            } else {
                unpad(v)
            };
            let p = v.trim_end_matches(|c: char| c.is_ascii_alphabetic()).to_string();
            total += 1;
            if keys.contains(&v) || extended.contains(&v) || plain.contains(&p) {
                found += 1;
            } else {
                *missing.entry(v).or_default() += 1;
            }
        }
    }
    let pct = 100.0 * found as f64 / total.max(1) as f64;
    println!("{layer}: {total} Strong's values; {found} find a lexicon entry ({pct:.3}%); {} distinct values missing", missing.len());
    let mut top: Vec<_> = missing.into_iter().collect();
    top.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (v, n) in top.iter().take(10) {
        println!("  missing {v}: {n}");
    }
    let ok = pct >= min_pct;
    println!("result: {} (threshold {min_pct}%)", if ok { "PASS" } else { "FAIL" });
    Ok(ok)
}

/// Two editions of the same text (e.g. one imported from USFM, one from a
/// SWORD module) compared verse by verse: a reader that put a verse in the
/// wrong place shows up as verses that barely agree.
fn same_text(a: PathBuf, b: PathBuf, min_pct: f64) -> Result<bool> {
    use sheaf_core::text::search_norm;
    let ra = Resource::open(&a)?;
    let rb = Resource::open(&b)?;
    let scheme = ra.versification()?;
    if rb.versification()? != scheme {
        bail!("the two files use different versifications ({scheme} and {})", rb.versification()?);
    }
    let verses = |r: &Resource| -> Result<BTreeMap<String, (i64, i64)>> {
        let mut st = r.sql().prepare("SELECT ref, first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND chapter > 0 AND first_pos IS NOT NULL")?;
        Ok(st.query_map([&scheme], |x| Ok((x.get::<_, String>(0)?, (x.get(1)?, x.get(2)?))))?.collect::<std::result::Result<_, _>>()?)
    };
    let (va, vb) = (verses(&ra)?, verses(&rb)?);
    let words = |r: &Resource, (f, l): (i64, i64)| -> Result<Vec<String>> {
        Ok(r.tokens(f, l)?.into_iter().filter(|t| t.stream == "main").map(|t| search_norm(&t.text)).filter(|w| !w.is_empty()).collect())
    };
    let strongs = |r: &Resource, (f, l): (i64, i64)| -> Result<Vec<String>> {
        let mut v = Vec::new();
        for p in f..=l {
            v.extend(r.token_values("strongs", p).unwrap_or_default());
        }
        // distinct numbers: editions differ in whether a phrase's number is repeated on each word
        v.sort();
        v.dedup();
        Ok(v)
    };
    let overlap = |x: &[String], y: &[String]| -> f64 {
        let mut count: HashMap<&str, i64> = HashMap::new();
        for w in x {
            *count.entry(w).or_default() += 1;
        }
        let mut common = 0;
        for w in y {
            if let Some(c) = count.get_mut(w.as_str())
                && *c > 0
            {
                *c -= 1;
                common += 1;
            }
        }
        common as f64 / x.len().max(y.len()).max(1) as f64
    };
    let (mut both, mut identical, mut high, mut s_both, mut s_agree) = (0usize, 0usize, 0usize, 0usize, 0f64);
    let mut low: Vec<(String, f64)> = Vec::new();
    for (r, &pa) in &va {
        let Some(&pb) = vb.get(r) else { continue };
        both += 1;
        let (wa, wb) = (words(&ra, pa)?, words(&rb, pb)?);
        let o = overlap(&wa, &wb);
        if wa == wb {
            identical += 1;
        }
        if o >= 0.9 {
            high += 1;
        }
        if o < 0.5 {
            low.push((r.clone(), o));
        }
        let (sa, sb) = (strongs(&ra, pa)?, strongs(&rb, pb)?);
        if !sa.is_empty() && !sb.is_empty() {
            s_both += 1;
            s_agree += overlap(&sa, &sb);
        }
    }
    let only_a = va.keys().filter(|k| !vb.contains_key(*k)).count();
    let only_b = vb.keys().filter(|k| !va.contains_key(*k)).count();
    let pct = 100.0 * high as f64 / both.max(1) as f64;
    println!("{both} verses with text in both ({only_a} only in the first, {only_b} only in the second)");
    println!("identical words: {identical} ({:.2}%); at least 90% the same words: {high} ({pct:.2}%); under 50%: {}", 100.0 * identical as f64 / both.max(1) as f64, low.len());
    for (r, o) in low.iter().take(10) {
        println!("  {r}: {:.0}% of words shared", o * 100.0);
    }
    if s_both > 0 {
        println!("Strong's tags: {s_both} verses tagged in both; {:.2}% of distinct numbers agree on average", 100.0 * s_agree / s_both as f64);
    }
    let ok = low.is_empty() && pct >= min_pct && both > 0;
    println!("result: {} (no verse under 50%; at least {min_pct}% of verses 90% the same)", if ok { "PASS" } else { "FAIL" });
    Ok(ok)
}

/// Does any verse of a Bible fit a *neighbouring* verse of a reference text
/// in the same language clearly better than its own? See
/// [`sheaf_core::bible::verse_shift`].
fn verse_shift(reference: PathBuf, bible: PathBuf, max: usize) -> Result<bool> {
    let (k, b) = (Resource::open(&reference)?, Resource::open(&bible)?);
    let r = sheaf_core::bible::verse_shift(&k, &b)?;
    println!("{} verses compared ({} without a counterpart); {} fit a neighbour better", r.checked, r.unmapped, r.shifts.len());
    for s in r.shifts.iter().take(20) {
        println!("  {} fits {} better ({:.0}% against {:.0}%)", s.verse, s.neighbour, 100.0 * s.fit_neighbour, 100.0 * s.fit_own);
    }
    let ok = r.checked > 0 && r.shifts.len() <= max;
    println!("result: {} (at most {max}; every case needs a look)", if ok { "PASS" } else { "FAIL" });
    Ok(ok)
}

/// Do a Bible's Strong's numbers turn up in the same verses of a reference
/// tagged Bible? See [`sheaf_core::bible::strongs_check`]. Passes with at
/// most 1% of verses agreeing poorly and no number from the other lexicon.
fn strongs_check(reference: PathBuf, bible: PathBuf) -> Result<bool> {
    let (k, b) = (Resource::open(&reference)?, Resource::open(&bible)?);
    let c = sheaf_core::bible::strongs_check(&k, &b)?;
    let pct = |a: usize, n: usize| 100.0 * a as f64 / n.max(1) as f64;
    println!("{} verses with numbers in both; {:.1}% of their numbers found in the same verse", c.compared, pct(c.found, c.numbers));
    println!("verses agreeing poorly (under half): {} ({:.2}%)", c.poor.len(), pct(c.poor.len(), c.compared));
    for v in c.poor.iter().take(20) {
        println!("  {v}");
    }
    println!("numbers from the other lexicon: {} in {} verses", c.other_lexicon, c.other_lexicon_verses.len());
    println!("numbered words with the same number on the same word: {:.1}% (telling only in the same language)", pct(c.words_found, c.words));
    let ok = c.compared > 0 && c.poor.len() * 100 <= c.compared && c.other_lexicon == 0;
    println!("result: {} (at most 1% of verses agreeing poorly, no number from the other lexicon)", if ok { "PASS" } else { "FAIL" });
    Ok(ok)
}

/// Do a lexicon's references point at verses that hold its word? For each
/// entry, each linked verse in its reference lists (`ref` runs that start
/// with a chapter number, as `1:21,`) in the Bible's numbering is looked up
/// in the Bible, and counts as agreeing when a word there carries one of the
/// entry's Strong's numbers. Where the Bible maps verses to `bible.kjv` with
/// other numbers (WLC: Hebrew against English numbering), the references are
/// also read as if they were KJV numbers: the right numbering must agree
/// clearly more often.
fn lexicon_refs(lexicon: PathBuf, bible: PathBuf, layer: String, min_pct: f64) -> Result<bool> {
    let l = Resource::open(&lexicon)?;
    let b = Resource::open(&bible)?;
    let own = b.versification()?;
    let lscheme = l.versification()?;
    let plain = |v: &str| v.trim_end_matches(|c: char| c.is_ascii_alphabetic()).to_string();
    let values = b.layer_values(&layer)?;
    let mut verse_cache: HashMap<String, Option<HashSet<String>>> = HashMap::new();
    let mut words_of = |osis: &str| -> Result<Option<HashSet<String>>> {
        if let Some(v) = verse_cache.get(osis) {
            return Ok(v.clone());
        }
        let set = match b.sql().query_row(
            "SELECT first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND ref = ?2",
            [&own, osis],
            |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?)),
        ) {
            Ok((Some(f), Some(t))) => Some((f..=t).flat_map(|p| values.get(&p).into_iter().flatten()).map(|v| plain(v)).collect()),
            Ok(_) => Some(HashSet::new()),
            Err(_) => None,
        };
        verse_cache.insert(osis.to_string(), set.clone());
        Ok(set)
    };
    // verses the Bible numbers differently from the KJV, both ways
    let mut moved: HashMap<String, String> = HashMap::new();
    let mut kjv_to_own: HashMap<String, String> = HashMap::new();
    {
        let mut st = b.sql().prepare("SELECT from_ref, to_ref FROM sheaf_ref_map WHERE from_scheme = ?1 AND to_scheme = 'bible.kjv'")?;
        for row in st.query_map([&own], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (f, t) = row?;
            let (f, t) = (f.split('!').next().unwrap_or("").to_string(), t.split('!').next().unwrap_or("").to_string());
            if f != t {
                moved.entry(f.clone()).or_insert_with(|| t.clone());
                kjv_to_own.entry(t).or_insert(f);
            }
        }
    }
    let lid = |id: &str| -> Result<i64> { Ok(l.layer(id)?.with_context(|| format!("lexicon has no {id} layer"))?.lid) };
    let (strongs_lid, ref_lid) = (lid("strongs")?, lid("ref")?);
    let bible_schemes: HashSet<String> = {
        let mut st = b.sql().prepare("SELECT id FROM sheaf_ref_scheme")?;
        st.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?
    };
    // the books the Bible holds: references to others (the Old Testament a Greek dictionary cites,
    // checked against a New Testament) are counted apart, not looked up
    let bible_books: HashSet<String> = {
        let mut st = b.sql().prepare("SELECT ref FROM sheaf_verse WHERE scheme = ?1")?;
        st.query_map([&own], |r| r.get::<_, String>(0))?
            .map(|r| r.map(|o| o.split('.').next().unwrap_or("").to_string()))
            .collect::<std::result::Result<_, _>>()?
    };
    let mut other_books: HashMap<String, usize> = HashMap::new();
    let mut entries = l.sql().prepare("SELECT ref, first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND first_pos IS NOT NULL")?;
    let rows: Vec<(String, i64, i64)> = entries.query_map([&lscheme], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?;
    let (mut total, mut agree, mut renum, mut renum_agree, mut renum_alt) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut missing = 0usize;
    let mut samples: Vec<String> = Vec::new();
    for (key, f, t) in rows {
        let numbers: HashSet<String> = l
            .sql()
            .prepare_cached("SELECT value FROM sheaf_span_attr WHERE lid = ?1 AND first_pos = ?2 AND last_pos = ?3")?
            .query_map([strongs_lid, f, t], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<_, _>>()?;
        if numbers.is_empty() {
            continue;
        }
        let refs: Vec<String> = l
            .sql()
            .prepare_cached(
                "SELECT s.value FROM sheaf_span_attr s JOIN sheaf_token k ON k.pos = s.first_pos
                  WHERE s.lid = ?1 AND s.first_pos BETWEEN ?2 AND ?3 AND substr(k.text, 1, 1) BETWEEN '0' AND '9'",
            )?
            .query_map([ref_lid, f, t], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<_, _>>()?;
        for r in refs {
            // a reference in another numbering the Bible maps (NA28 to TAGNT's NRSV)
            let Some((scheme, theirs)) = r.split_once(':') else { continue };
            let book = theirs.split('.').next().unwrap_or("");
            if !bible_books.contains(book) {
                *other_books.entry(book.to_string()).or_default() += 1;
                continue;
            }
            let mapped;
            let osis = if scheme == own {
                theirs
            } else if bible_schemes.contains(scheme) {
                mapped = match b.map_ref(scheme, &own, theirs) {
                    Ok(m) if !m.is_empty() => m[0].ref_.clone(),
                    _ => theirs.to_string(),
                };
                mapped.as_str()
            } else {
                continue;
            };
            let Some(words) = words_of(osis)? else {
                missing += 1;
                println!("  not in the Bible: {r} (looked up as {own}:{osis})");
                continue;
            };
            total += 1;
            let hit = !words.is_disjoint(&numbers);
            if hit {
                agree += 1;
            } else if samples.len() < 10 {
                samples.push(format!("{key} {numbers:?} {osis}"));
            }
            if moved.contains_key(osis) || kjv_to_own.contains_key(osis) {
                renum += 1;
                renum_agree += usize::from(hit);
                if let Some(alt) = kjv_to_own.get(osis).cloned()
                    && let Some(w) = words_of(&alt)?
                    && !w.is_disjoint(&numbers)
                {
                    renum_alt += 1;
                }
            }
        }
    }
    let pct = 100.0 * agree as f64 / total.max(1) as f64;
    println!("{total} listed references in {own}: {agree} ({pct:.2}%) are verses holding a word with the entry's Strong's number; {missing} not in the Bible");
    if !other_books.is_empty() {
        let mut v: Vec<_> = other_books.into_iter().collect();
        v.sort();
        let list: Vec<String> = v.iter().map(|(b, n)| format!("{b} {n}")).collect();
        println!("references to books this Bible doesn't hold, not checked here: {}", list.join(", "));
    }
    for s in &samples {
        println!("  not found: {s}");
    }
    let mut ok = pct >= min_pct && missing == 0;
    if renum > 0 {
        let (a, b2) = (100.0 * renum_agree as f64 / renum as f64, 100.0 * renum_alt as f64 / renum as f64);
        println!("{renum} of them are in verses numbered differently from the KJV: agree {a:.1}% read in {own}, {b2:.1}% read as KJV numbers");
        ok &= a > 2.0 * b2;
    }
    println!("result: {} (at least {min_pct}%, none missing{})", if ok { "PASS" } else { "FAIL" }, if renum > 0 { ", own numbering at least twice as good as the KJV's" } else { "" });
    Ok(ok)
}

/// Does each single-verse entry of a commentary quote its own verse? The
/// words of more than three letters in its `style` runs (at least six of
/// them, or one chance word decides it) (a study Bible's bold
/// excerpts) are looked for in the reference Bible's verse and in the
/// verses next to it. An entry fails if a neighbour holds 30 points more of
/// them than its own verse (as `verse-shift`). Passes with at most `max`.
fn commentary_quotes(bible: PathBuf, commentary: PathBuf, style: String, max: usize) -> Result<bool> {
    use sheaf_core::text::search_norm;
    let (b, c) = (Resource::open(&bible)?, Resource::open(&commentary)?);
    let own = b.versification()?;
    let words = |r: &Resource, f: i64, l: i64| -> Result<Vec<String>> {
        Ok(r.tokens(f, l)?.iter().flat_map(|t| t.text.split(|ch: char| !ch.is_alphanumeric() && ch != '\u{2019}' && ch != '\'').map(search_norm).collect::<Vec<_>>()).filter(|w| w.chars().count() > 3 && !w.chars().all(|c| c.is_ascii_digit())).collect())
    };
    let mut verse: HashMap<String, HashSet<String>> = HashMap::new();
    {
        let mut st = b.sql().prepare("SELECT ref, first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND chapter > 0 AND first_pos IS NOT NULL")?;
        let rows: Vec<(String, i64, i64)> = st.query_map([&own], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?;
        for (v, f, l) in rows {
            verse.insert(v, words(&b, f, l)?.into_iter().collect());
        }
    }
    let lid = |id: &str| -> Result<i64> { Ok(c.layer(id)?.with_context(|| format!("commentary has no {id} layer"))?.lid) };
    let (passage, styles) = (lid("passage")?, lid("style")?);
    let entries: Vec<(String, i64, i64)> = c
        .sql()
        .prepare("SELECT value, first_pos, last_pos FROM sheaf_span_attr WHERE lid = ?1")?
        .query_map([passage], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let (mut checked, mut no_quote, mut not_in_bible, mut sum) = (0usize, 0usize, 0usize, 0.0f64);
    let mut bad: Vec<String> = Vec::new();
    for (value, f, l) in entries {
        let Some((scheme, osis)) = value.split_once(':') else { continue };
        if scheme != own || osis.contains('-') || osis.matches('.').count() != 2 {
            continue; // ranges, chapters and books
        }
        let runs: Vec<(i64, i64)> = c
            .sql()
            .prepare_cached("SELECT first_pos, last_pos FROM sheaf_span_attr WHERE lid = ?1 AND value = ?2 AND first_pos BETWEEN ?3 AND ?4")?
            .query_map((styles, style.as_str(), f, l), |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        let mut quoted: HashSet<String> = HashSet::new();
        for (a, z) in runs {
            quoted.extend(words(&c, a, z)?);
        }
        if quoted.len() < 6 {
            no_quote += 1;
            continue;
        }
        let Some(here) = verse.get(osis) else {
            not_in_bible += 1;
            continue;
        };
        checked += 1;
        let share = |v: &HashSet<String>| quoted.iter().filter(|w| v.contains(*w)).count() as f64 / quoted.len() as f64;
        let mine = share(here);
        sum += mine;
        let (chapter, n) = osis.rsplit_once('.').context("verse")?;
        let n: i64 = n.parse()?;
        for d in [-1, 1] {
            let near = format!("{chapter}.{}", n + d);
            if let Some(v) = verse.get(&near)
                && share(v) > mine + 0.3
            {
                bad.push(format!("{osis}: {:.0}% of its quoted words are in {near}, {:.0}% in its own verse", 100.0 * share(v), 100.0 * mine));
            }
        }
    }
    println!(
        "{checked} single-verse entries quoting 6 or more words: on average {:.1}% of the quoted words are in their own verse; {no_quote} quote fewer; {not_in_bible} on verses the Bible lacks",
        100.0 * sum / checked.max(1) as f64
    );
    for x in &bad {
        println!("  {x}");
    }
    let ok = bad.len() <= max && not_in_bible == 0;
    println!("result: {} ({} fit a neighbour better; at most {max}, none on a verse the Bible lacks)", if ok { "PASS" } else { "FAIL" }, bad.len());
    Ok(ok)
}

/// Sermons that open with the text they preach on (SPEC.md §12: `block`
/// `passage` at the start of an entry), checked against the passages the
/// entry is at: what share of the opening text's words (more than three
/// letters) are in those verses of the Bible. An opening text with six or
/// more such words and under half of them there is listed: its reference
/// or the entry's passage is wrong, or it quotes another translation. So is
/// one on a single verse whose neighbour holds 30 points more of them.
fn opening_texts(bible: PathBuf, commentary: PathBuf, max: usize) -> Result<bool> {
    use sheaf_core::text::search_norm;
    let (b, c) = (Resource::open(&bible)?, Resource::open(&commentary)?);
    let own = b.versification()?;
    let words = |r: &Resource, f: i64, l: i64| -> Result<Vec<String>> {
        Ok(r.tokens(f, l)?.iter().flat_map(|t| t.text.split(|ch: char| !ch.is_alphanumeric() && ch != '\u{2019}' && ch != '\'').map(search_norm).collect::<Vec<_>>()).filter(|w| w.chars().count() > 3 && !w.chars().all(|c| c.is_ascii_digit())).collect())
    };
    // each verse's place in the Bible, and each chapter's last verse
    let mut at: HashMap<String, (i64, i64)> = HashMap::new();
    let mut last: HashMap<String, (i64, i64)> = HashMap::new();
    {
        let mut st = b.sql().prepare("SELECT ref, first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND chapter > 0 AND first_pos IS NOT NULL ORDER BY first_pos")?;
        let rows: Vec<(String, i64, i64)> = st.query_map([&own], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?;
        for (v, f, l) in rows {
            if let Some((ch, _)) = v.rsplit_once('.') {
                last.insert(ch.to_string(), (f, l));
            }
            at.insert(v, (f, l));
        }
    }
    let span = |osis: &str| -> Option<(i64, i64)> {
        let (a, z) = osis.split_once('-').unwrap_or((osis, osis));
        let start = if a.matches('.').count() == 1 { at.get(&format!("{a}.1"))?.0 } else { at.get(a)?.0 };
        let end = if z.matches('.').count() == 1 { last.get(z)?.1 } else { at.get(z)?.1 };
        Some((start, end))
    };
    let lid = |id: &str| -> Result<i64> { Ok(c.layer(id)?.with_context(|| format!("commentary has no {id} layer"))?.lid) };
    let (passage, block) = (lid("passage")?, lid("block")?);
    let mut entries: BTreeMap<(i64, i64), Vec<String>> = BTreeMap::new();
    for row in c.sql().prepare("SELECT value, first_pos, last_pos FROM sheaf_span_attr WHERE lid = ?1")?.query_map([passage], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?)))? {
        let (value, f, l) = row?;
        if let Some((scheme, osis)) = value.split_once(':')
            && scheme == own
        {
            entries.entry((f, l)).or_default().push(osis.to_string());
        }
    }
    let (mut checked, mut short, mut missing, mut sum) = (0usize, 0usize, 0usize, 0.0f64);
    let mut bad: Vec<String> = Vec::new();
    for ((f, l), osis) in &entries {
        let quoted: Vec<(i64, i64)> = c
            .sql()
            .prepare_cached("SELECT first_pos, last_pos FROM sheaf_span_attr WHERE lid = ?1 AND value = 'passage' AND first_pos BETWEEN ?2 AND ?3")?
            .query_map((block, f, l), |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        let mut q: HashSet<String> = HashSet::new();
        for (a, z) in quoted {
            q.extend(words(&c, a, z)?);
        }
        if q.len() < 6 {
            short += 1;
            continue;
        }
        let mut here: HashSet<String> = HashSet::new();
        for o in osis {
            match span(o) {
                Some((a, z)) => here.extend(words(&b, a, z)?),
                None => missing += 1,
            }
        }
        checked += 1;
        let share = q.iter().filter(|w| here.contains(*w)).count() as f64 / q.len() as f64;
        sum += share;
        if share < 0.5 {
            bad.push(format!("{}: {:.0}% of its opening text's words are there", osis.join(" "), 100.0 * share));
        }
        // one verse: does a verse beside it fit better?
        if let [one] = osis.as_slice()
            && !one.contains('-')
            && one.matches('.').count() == 2
            && let Some((chapter, n)) = one.rsplit_once('.')
            && let Ok(n) = n.parse::<i64>()
        {
            for d in [-1, 1] {
                let near = format!("{chapter}.{}", n + d);
                if let Some(&(a, z)) = at.get(&near) {
                    let v: HashSet<String> = words(&b, a, z)?.into_iter().collect();
                    let s2 = q.iter().filter(|w| v.contains(*w)).count() as f64 / q.len() as f64;
                    if s2 > share + 0.3 {
                        bad.push(format!("{one}: {:.0}% of its opening text's words are in {near}, {:.0}% in its own verse", 100.0 * s2, 100.0 * share));
                    }
                }
            }
        }
    }
    println!(
        "{checked} entries opened by a text of 6 or more words: on average {:.1}% of the words are in their passages; {short} with a shorter one or none; {missing} passages the Bible lacks",
        100.0 * sum / checked.max(1) as f64
    );
    for x in &bad {
        println!("  {x}");
    }
    let ok = bad.len() <= max && missing == 0;
    println!("result: {} ({} under half or fitting a neighbour better; at most {max}, none on a passage the Bible lacks)", if ok { "PASS" } else { "FAIL" }, bad.len());
    Ok(ok)
}

/// Scripture proofs that quote the verse they cite (SPEC.md §14.1: `block`
/// `proof`, a `ref` and then the verse's words): do the words fit the
/// verse? For each proof whose first reference is a verse or a range in one
/// chapter, and whose quotation (the text up to the next reference) has four
/// or more words of more than three letters, the share of them found in the
/// cited verses of the Bible. Below 50% is a misprinted or mistyped
/// reference, listed with the verse nearby the words fit best.
fn proof_quotes(bible: PathBuf, book: PathBuf, max: usize) -> Result<bool> {
    use sheaf_core::text::search_norm;
    let (b, c) = (Resource::open(&bible)?, Resource::open(&book)?);
    let own = b.versification()?;
    let words = |r: &Resource, f: i64, l: i64| -> Result<Vec<String>> {
        Ok(r.tokens(f, l)?.iter().flat_map(|t| t.text.split(|ch: char| !ch.is_alphanumeric() && ch != '\u{2019}' && ch != '\'').map(search_norm).collect::<Vec<_>>()).filter(|w| w.chars().count() > 3 && !w.chars().all(|c| c.is_ascii_digit())).collect())
    };
    let mut verse: HashMap<String, HashSet<String>> = HashMap::new();
    {
        let mut st = b.sql().prepare("SELECT ref, first_pos, last_pos FROM sheaf_verse WHERE scheme = ?1 AND chapter > 0 AND first_pos IS NOT NULL")?;
        let rows: Vec<(String, i64, i64)> = st.query_map([&own], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?;
        for (v, f, l) in rows {
            verse.insert(v, words(&b, f, l)?.into_iter().collect());
        }
    }
    let lid = |id: &str| -> Result<i64> { Ok(c.layer(id)?.with_context(|| format!("the book has no {id} layer"))?.lid) };
    let (block, refl) = (lid("block")?, lid("ref")?);
    let spans: Vec<(i64, i64)> = c.sql().prepare("SELECT first_pos, last_pos FROM sheaf_span_attr WHERE lid = ?1 AND value = 'proof' ORDER BY first_pos")?.query_map([block], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
    // neighbouring proofs share a span: each paragraph is one proof
    let pars: HashSet<i64> = c
        .sql()
        .prepare("SELECT pos FROM sheaf_token_attr WHERE lid = ?1 AND value = 'par'")?
        .query_map([lid("break.before")?], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let mut proofs: Vec<(i64, i64)> = Vec::new();
    for (f, l) in spans {
        let mut start = f;
        for p in f + 1..=l {
            if pars.contains(&p) {
                proofs.push((start, p - 1));
                start = p;
            }
        }
        proofs.push((start, l));
    }
    let (mut checked, mut no_quote, mut other, mut sum) = (0usize, 0usize, 0usize, 0.0f64);
    let mut bad: Vec<String> = Vec::new();
    for (f, l) in proofs {
        let refs: Vec<(i64, i64, String)> = c
            .sql()
            .prepare_cached("SELECT first_pos, last_pos, value FROM sheaf_span_attr WHERE lid = ?1 AND first_pos BETWEEN ?2 AND ?3 ORDER BY first_pos")?
            .query_map((refl, f, l), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<std::result::Result<_, _>>()?;
        // the first reference, with the items of its list (`John 10;28, 29`): spans that touch
        let mut group = 0;
        while group + 1 < refs.len() && refs[group + 1].0 <= refs[group].1 + 1 {
            group += 1;
        }
        let Some((_, z, _)) = refs.get(group) else { continue };
        let next = refs.get(group + 1).map(|r| r.0 - 1).unwrap_or(l);
        let mut cited: HashSet<String> = HashSet::new();
        let mut osis = String::new();
        let mut whole = false;
        for (_, _, value) in &refs[..=group] {
            let (scheme, o) = value.split_once(':').context("a ref without its scheme")?;
            if scheme != own {
                bail!("the book cites {scheme}, the Bible is numbered as {own}");
            }
            if osis.is_empty() {
                osis = o.to_string();
            }
            // the verses: one, or a range in one chapter
            let (first, last) = o.split_once('-').unwrap_or((o, o));
            let (Some((ch, v1)), Some((ch2, v2))) = (first.rsplit_once('.'), last.rsplit_once('.')) else { whole = true; continue };
            let (Ok(v1), Ok(v2)) = (v1.parse::<i64>(), v2.parse::<i64>()) else { whole = true; continue };
            if ch != ch2 || ch.matches('.').count() != 1 {
                whole = true;
                continue;
            }
            for v in v1..=v2 {
                cited.extend(verse.get(&format!("{ch}.{v}")).into_iter().flatten().cloned());
            }
        }
        if whole {
            other += 1;
            continue;
        }
        let ch = osis.rsplit_once('.').map(|x| x.0.to_string()).unwrap_or_default();
        let osis = osis.as_str();
        let quoted: HashSet<String> = if *z < next { words(&c, z + 1, next)?.into_iter().collect() } else { HashSet::new() };
        if quoted.len() < 4 {
            no_quote += 1;
            continue;
        }
        let share = |v: &HashSet<String>| quoted.iter().filter(|w| v.contains(*w)).count() as f64 / quoted.len() as f64;
        let mine = share(&cited);
        checked += 1;
        sum += mine;
        if mine < 0.5 {
            let best = (1..=200).filter_map(|n| verse.get(&format!("{ch}.{n}")).map(|w| (n, share(w)))).max_by(|a, b| a.1.total_cmp(&b.1));
            let best = best.map(|(n, s)| format!("; best in the chapter: {ch}.{n}, {:.0}%", 100.0 * s)).unwrap_or_default();
            bad.push(format!("{osis}: {:.0}% of its {} quoted words are in it{best}", 100.0 * mine, quoted.len()));
        }
    }
    println!("{checked} proofs quote four or more words: on average {:.1}% of them are in the verses cited; {no_quote} quote fewer; {other} cite whole chapters or across chapters", 100.0 * sum / checked.max(1) as f64);
    for x in &bad {
        println!("  {x}");
    }
    let ok = bad.len() <= max;
    println!("result: {} ({} below 50%; at most {max})", if ok { "PASS" } else { "FAIL" }, bad.len());
    Ok(ok)
}

/// A transcription compared with the OCR text of a scan of the same
/// printing: words of the book's main text (outside `lang` spans, the
/// other languages a book quotes) that the scan's text never has. OCR
/// garbles words, so a word missing from the scan is only a question;
/// each is listed with its neighbours and what the scan has between the
/// same neighbours, for a reader to settle. A transcription slip shows up
/// as a word the scan prints otherwise (`tbeir`, scan `their`).
fn scan_words(book: PathBuf, max: usize, scans: Vec<PathBuf>) -> Result<bool> {
    use sheaf_core::text::latin_norm;
    let words = |t: &str| -> Vec<String> { t.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '\u{2019}').map(latin_norm).filter(|w| !w.is_empty()).collect() };
    // the scans' words, with words broken at a line's end joined; an empty
    // word between files
    let mut seq: Vec<String> = Vec::new();
    for f in &scans {
        let t = String::from_utf8_lossy(&std::fs::read(f).with_context(|| format!("{}", f.display()))?).into_owned();
        let mut joined = String::with_capacity(t.len());
        let mut lines = t.lines().peekable();
        while let Some(l) = lines.next() {
            match l.trim_end().strip_suffix('-') {
                Some(head) if lines.peek().is_some() => joined.push_str(head.trim_end()),
                _ => {
                    joined.push_str(l);
                    joined.push('\n');
                }
            }
        }
        seq.extend(words(&joined));
        seq.push(String::new());
    }
    let mut at: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, w) in seq.iter().enumerate() {
        at.entry(w.as_str()).or_default().push(i);
    }
    // the book's text
    let r = Resource::open(&book)?;
    let mut skip: HashSet<i64> = HashSet::new();
    if let Some(l) = r.layer("lang")? {
        let spans: Vec<(i64, i64)> = r.sql().prepare("SELECT first_pos, last_pos FROM sheaf_span_attr WHERE lid = ?1")?.query_map([l.lid], |x| Ok((x.get(0)?, x.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
        for (f, l) in spans {
            skip.extend(f..=l);
        }
    }
    let breaks: HashSet<i64> = match r.layer("break.before")? {
        Some(l) => r.sql().prepare("SELECT pos FROM sheaf_token_attr WHERE lid = ?1")?.query_map([l.lid], |x| x.get(0))?.collect::<std::result::Result<_, _>>()?,
        None => HashSet::new(),
    };
    let mut text = String::new();
    {
        let mut st = r.sql().prepare("SELECT pos, text, after FROM sheaf_token WHERE stream IS NULL OR stream = 'main' ORDER BY pos")?;
        let mut rows = st.query([])?;
        while let Some(row) = rows.next()? {
            let (pos, t, after): (i64, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
            if breaks.contains(&pos) {
                text.push('\n');
            }
            if skip.contains(&pos) {
                text.push('\n');
                continue;
            }
            text.push_str(&t);
            text.push_str(&after);
        }
    }
    let mine = words(&text);
    let mut missing = 0;
    for (i, w) in mine.iter().enumerate() {
        if at.contains_key(w.as_str()) {
            continue;
        }
        missing += 1;
        let before = &mine[i.saturating_sub(3)..i];
        let after = &mine[i + 1..(i + 4).min(mine.len())];
        // the scan's words between the same neighbours
        let mut scan = None;
        if let Some(last) = before.last() {
            'found: for &b in at.get(last.as_str()).into_iter().flatten() {
                if b + 1 < before.len() || seq[b + 1 - before.len()..=b] != *before {
                    continue;
                }
                for k in b + 1..(b + 6).min(seq.len()) {
                    if seq.len() >= k + after.len() && seq[k..k + after.len()] == *after {
                        scan = Some(seq[b + 1..k].join(" "));
                        break 'found;
                    }
                }
            }
        }
        println!("  {w}: {} [{w}] {}; scan: {}", before.join(" "), after.join(" "), scan.map(|s| format!("{s:?}")).unwrap_or_else(|| "not found".into()));
    }
    println!("{} words, {missing} not in the scan's text", mine.len());
    let ok = missing <= max;
    println!("result: {} ({missing} words not in the scan; at most {max})", if ok { "PASS" } else { "FAIL" });
    Ok(ok)
}

fn main() -> Result<std::process::ExitCode> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("tahot") => {
            let sheaf = PathBuf::from(args.next().context("usage: sheaf-conformance tahot <wlc.sheaf> <TAHOT files...>")?);
            let files: Vec<PathBuf> = args.map(PathBuf::from).collect();
            if files.is_empty() {
                bail!("no TAHOT files given");
            }
            let ok = tahot(sheaf, files)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        Some("bsb-text") => {
            let usage = "usage: sheaf-conformance bsb-text <bsb.sheaf> <bsb.txt> [known difference, e.g. Matt.15.30]...";
            let sheaf = PathBuf::from(args.next().context(usage)?);
            let txt = PathBuf::from(args.next().context(usage)?);
            let known: Vec<String> = args.collect();
            let ok = bsb_text(sheaf, txt, &known)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        Some("align-strongs") => {
            let usage = "usage: sheaf-conformance align-strongs <sheaf> <layer> <target.sheaf> <min-agree-pct>";
            let sheaf = PathBuf::from(args.next().context(usage)?);
            let layer = args.next().context(usage)?;
            let target = PathBuf::from(args.next().context(usage)?);
            let min: f64 = args.next().context(usage)?.parse().context(usage)?;
            let ok = align_strongs(sheaf, layer, target, min)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        Some("lexicon-coverage") => {
            let usage = "usage: sheaf-conformance lexicon-coverage <bible.sheaf> <layer> <lexicon.sheaf> <min-pct>";
            let bible = PathBuf::from(args.next().context(usage)?);
            let layer = args.next().context(usage)?;
            let lexicon = PathBuf::from(args.next().context(usage)?);
            let min: f64 = args.next().context(usage)?.parse().context(usage)?;
            let ok = lexicon_coverage(bible, layer, lexicon, min)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        Some("proof-quotes") => {
            let usage = "usage: sheaf-conformance proof-quotes <kjv.sheaf> <book.sheaf> <max>";
            let bible = PathBuf::from(args.next().context(usage)?);
            let book = PathBuf::from(args.next().context(usage)?);
            let max: usize = args.next().context(usage)?.parse().context(usage)?;
            let ok = proof_quotes(bible, book, max)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        Some("same-text") => {
            let usage = "usage: sheaf-conformance same-text <a.sheaf> <b.sheaf> <min-pct>";
            let a = PathBuf::from(args.next().context(usage)?);
            let b = PathBuf::from(args.next().context(usage)?);
            let min: f64 = args.next().context(usage)?.parse().context(usage)?;
            let ok = same_text(a, b, min)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        Some("verse-shift") => {
            let usage = "usage: sheaf-conformance verse-shift <reference.sheaf> <bible.sheaf> <max>";
            let a = PathBuf::from(args.next().context(usage)?);
            let b = PathBuf::from(args.next().context(usage)?);
            let max: usize = args.next().context(usage)?.parse().context(usage)?;
            let ok = verse_shift(a, b, max)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        Some("strongs-check") => {
            let usage = "usage: sheaf-conformance strongs-check <reference.sheaf> <bible.sheaf>";
            let a = PathBuf::from(args.next().context(usage)?);
            let b = PathBuf::from(args.next().context(usage)?);
            let ok = strongs_check(a, b)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        Some("lexicon-refs") => {
            let usage = "usage: sheaf-conformance lexicon-refs <lexicon.sheaf> <bible.sheaf> <strongs layer> <min-pct>";
            let lexicon = PathBuf::from(args.next().context(usage)?);
            let bible = PathBuf::from(args.next().context(usage)?);
            let layer = args.next().context(usage)?;
            let min: f64 = args.next().context(usage)?.parse().context(usage)?;
            let ok = lexicon_refs(lexicon, bible, layer, min)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        Some("commentary-quotes") => {
            let usage = "usage: sheaf-conformance commentary-quotes <bible.sheaf> <commentary.sheaf> <style, e.g. b> <max>";
            let bible = PathBuf::from(args.next().context(usage)?);
            let commentary = PathBuf::from(args.next().context(usage)?);
            let style = args.next().context(usage)?;
            let max: usize = args.next().context(usage)?.parse().context(usage)?;
            let ok = commentary_quotes(bible, commentary, style, max)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        Some("scan-words") => {
            let usage = "usage: sheaf-conformance scan-words <book.sheaf> <max> <scan OCR text>...";
            let book = PathBuf::from(args.next().context(usage)?);
            let max: usize = args.next().context(usage)?.parse().context(usage)?;
            let scans: Vec<PathBuf> = args.map(PathBuf::from).collect();
            if scans.is_empty() {
                bail!("{usage}");
            }
            let ok = scan_words(book, max, scans)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        Some("opening-texts") => {
            let usage = "usage: sheaf-conformance opening-texts <bible.sheaf> <commentary.sheaf> <max>";
            let bible = PathBuf::from(args.next().context(usage)?);
            let commentary = PathBuf::from(args.next().context(usage)?);
            let max: usize = args.next().context(usage)?.parse().context(usage)?;
            let ok = opening_texts(bible, commentary, max)?;
            Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
        }
        _ => bail!("usage: sheaf-conformance <tahot|bsb-text|align-strongs|lexicon-coverage|lexicon-refs|commentary-quotes|opening-texts|proof-quotes|scan-words|same-text|verse-shift|strongs-check> ..."),
    }
}
