//! T7 (ADR-0007 §9): the find/replace differential oracle.
//!
//! For every paragraph of every story of the writable fixtures, three needle
//! sets (the ≤6-character span centred on each run boundary, every `\w{2,}`
//! word, placeholder-shaped tokens) are classified by
//!
//! - (a) the production code, [`Document::find`];
//! - (b) the reference classifier in `tests/reference/` (written by a
//!   different agent from the ADR text only, over `roxmltree`).
//!
//! Both must agree on every match, for each [`RunFormatting`]. Each accepted
//! match (default rule) is then applied and must satisfy (i) the string
//! oracle, (ii) per-character run identity (each character keeps its run,
//! the replacement is in r₀), (iii) T2 locality (the part changes only
//! inside the spans of r₀ … rₖ; other parts unchanged), (iv) byte identity
//! outside the match: in each of r₀ … rₖ the start tag and `w:rPr` are
//! byte-identical and the child sequence equals the original with the
//! affected children replaced by one marker, in order (n3), and no new
//! `w:tab`/`w:br` appears outside the replacement (n1).
//!
//! The needle sets and the application step are sampled on the largest
//! fixture unless `OOXML_T7_FULL=1` (every needle and every accepted match;
//! run with `--release`).

mod common;
mod reference;

use std::collections::BTreeSet;
use std::ops::Range;

use common::*;
use ooxml_docx::{Document, ParaRef, Paragraph, ReplaceOptions, RunFormatting, Scope};

/// Character-boundary-safe slice of `n` characters around byte `b`.
fn around(text: &str, b: usize, n: usize) -> &str {
    let mut s = b;
    for _ in 0..n {
        if s == 0 {
            break;
        }
        s = text.floor_char_boundary(s - 1);
    }
    let mut e = b;
    for _ in 0..n {
        if e >= text.len() {
            break;
        }
        e = text.ceil_char_boundary(e + 1);
    }
    &text[s..e]
}

fn needles(p: &Paragraph<'_>) -> Vec<String> {
    let text = p.text();
    let mut out = Vec::new();
    // (1) boundary needles: between each two text-holding runs
    let mut pos = 0usize;
    let mut boundaries = Vec::new();
    for r in p.runs() {
        let t = r.text();
        if !r.is_removed() && !t.is_empty() {
            if pos > 0 {
                boundaries.push(pos);
            }
            pos += t.len();
        }
    }
    for b in boundaries {
        if b <= text.len() && text.is_char_boundary(b) {
            out.push(around(&text, b, 3).to_owned());
        }
    }
    // (2) words
    let mut word = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            if word.chars().count() >= 2 {
                out.push(std::mem::take(&mut word));
            }
            word.clear();
        }
    }
    // (3) placeholder-shaped tokens
    for (open, close) in [("{{", "}}"), ("«", "»"), ("[", "]"), ("${", "}"), ("{", "}")] {
        let mut from = 0;
        while let Some(i) = text[from..].find(open) {
            let s = from + i;
            match text[s + open.len()..].find(close) {
                Some(j) if j < 64 => {
                    out.push(text[s..s + open.len() + j + close.len()].to_owned());
                    from = s + open.len();
                }
                _ => break,
            }
        }
    }
    out.retain(|n| !n.is_empty());
    out
}

#[derive(Default, Debug)]
struct Stats {
    needles: usize,
    matches: usize,
    accepted: usize,
    applied: usize,
}

fn kind(status: &Result<(), ooxml_docx::Refusal>) -> Result<(), &'static str> {
    status.as_ref().map_err(|r| r.reason.kind()).copied()
}

#[test]
fn production_and_reference_agree_and_accepted_matches_satisfy_the_oracles() {
    let full = std::env::var_os("OOXML_T7_FULL").is_some();
    let mut total = Stats::default();
    // OOXML_T7_ONLY=<stem>[,<stem>…] limits the run to those fixtures, so the
    // full mode can run per fixture (review of PR #52, n4)
    let mut only: Option<Vec<String>> = std::env::var("OOXML_T7_ONLY").ok().map(|v| v.split(',').map(str::to_owned).collect());
    // #739 step 7: a pull request leaves out the one fixture that takes 300 s of the 310 s (the
    // other 19 take 6 s together; `dt12_t7_classifier_table` holds the classifier's decision table);
    // a push to main (`OOXML_FULL_ORACLES=1`) runs it, sampled as above.
    if only.is_none() && !full_run() {
        eprintln!("T7: poi-bug59058 skipped (OOXML_FULL_ORACLES is not 1)");
        only = Some(writable().filter(|s| *s != "poi-bug59058").map(str::to_owned).collect());
    }
    for stem in writable().filter(|s| only.as_ref().is_none_or(|o| o.iter().any(|x| x == s))) {
        let t0 = std::time::Instant::now();
        let input = fixture(stem);
        let doc = Document::from_bytes(input.clone()).unwrap();
        let mut stats = Stats::default();
        let mut accepted = Vec::new();
        for story in doc.stories() {
            let part = story.id().part().to_owned();
            let xml = String::from_utf8(doc.package().read_part(&part).unwrap()).unwrap();
            let prod_texts: Vec<String> = story.paragraphs().map(|p| p.text()).collect();
            assert_eq!(prod_texts, reference::paragraph_texts(&xml), "{stem} {part}: paragraph texts");
            let set: BTreeSet<String> = story.paragraphs().flat_map(|p| needles(&p)).collect();
            // Every needle with OOXML_T7_FULL; else at most ~1,500 per story, evenly sampled
            // (the largest fixture has 6,045).
            let step = if full || set.len() <= 1500 { 1 } else { set.len().div_ceil(1500) };
            let list: Vec<&str> = set.iter().step_by(step).map(String::as_str).collect();
            stats.needles += list.len();
            for (fmt, rf) in [
                (RunFormatting::IgnoreInvisible, reference::Formatting::IgnoreInvisible),
                (RunFormatting::Identical, reference::Formatting::Identical),
                (RunFormatting::FirstRun, reference::Formatting::FirstRun),
            ] {
                let refs = reference::classify_many(&xml, &list, rf);
                for (needle, refm) in list.iter().zip(refs) {
                    // only paragraphs holding the needle can match (find over the
                    // whole story per needle would be quadratic)
                    let mut prod = Vec::new();
                    for (i, t) in prod_texts.iter().enumerate() {
                        if t.contains(needle) {
                            let opts = ReplaceOptions::with_scope(Scope::Paragraph(ParaRef::new(story.index(), i))).formatting(fmt);
                            prod.extend(doc.find(needle, &opts).unwrap());
                        }
                    }
                    let a: Vec<(usize, Range<usize>, Result<(), &str>)> =
                        prod.iter().map(|m| (m.para.index(), m.range.clone(), kind(&m.status))).collect();
                    let b: Vec<(usize, Range<usize>, Result<(), &str>)> =
                        refm.into_iter().map(|m| (m.para, m.range, m.outcome)).collect();
                    assert_eq!(a, b, "{stem} {part} {fmt:?} needle {needle:?}");
                    if fmt == RunFormatting::IgnoreInvisible {
                        stats.matches += prod.len();
                        accepted.extend(prod.into_iter().filter(|m| m.status.is_ok()));
                    }
                }
            }
        }
        stats.accepted = accepted.len();
        // Apply accepted matches: one per paragraph per round on one document
        // (generations are per paragraph, so other matches stay valid).
        let step = if full || accepted.len() <= 600 { 1 } else { accepted.len() / 600 };
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        let mut done = BTreeSet::new();
        // (iii) for other parts: at the end of each document, only edited
        // story parts differ from the input.
        let check_parts = |doc: &Document, edited: &BTreeSet<String>| {
            for (a, b) in entries(&doc.to_bytes().unwrap()).iter().zip(entries(&input)) {
                assert_eq!(a.0, b.0);
                if *a != b {
                    assert!(edited.contains(&a.0), "{stem}: (iii) part {} changed", a.0);
                }
            }
        };
        let mut edited = BTreeSet::new();
        for (k, m) in accepted.iter().enumerate().filter(|(k, _)| k % step == 0) {
            if !done.insert(m.para) {
                // a second match in an already edited paragraph: fresh document
                check_parts(&doc, &edited);
                edited.clear();
                doc = Document::from_bytes(input.clone()).unwrap();
                done.clear();
                done.insert(m.para);
            }
            let replacement = ["Z", "", "a\tb\nc", " sp  ", "長い置換"][k % 5];
            edited.insert(doc.story_at(m.para.story()).unwrap().id().part().to_owned());
            apply_and_check(stem, &mut doc, m, replacement);
            stats.applied += 1;
        }
        check_parts(&doc, &edited);
        eprintln!("T7 {stem}: {stats:?} in {:.1?}", t0.elapsed());
        total.needles += stats.needles;
        total.matches += stats.matches;
        total.accepted += stats.accepted;
        total.applied += stats.applied;
    }
    eprintln!("T7 total: {total:?}");
    if std::env::var_os("OOXML_T7_ONLY").is_none() {
        assert!(total.applied > 500, "{total:?}");
    }
}

/// A child element of a run in the paragraph-text model.
#[derive(Clone, Debug)]
struct ChildBytes {
    bytes: String,
    name: String,
    range: Range<usize>,
}

/// The run elements (roxmltree, document order) of a part.
fn runs_of<'a>(doc: &'a roxmltree::Document<'a>) -> Vec<roxmltree::Node<'a, 'a>> {
    doc.descendants().filter(|n| n.is_element() && n.tag_name().namespace() == Some(W_NS) && n.tag_name().name() == "r").collect()
}

/// Children of a run (elements, `w:rPr` excluded) with their text width
/// starting at `start`.
fn children(xml: &str, run: roxmltree::Node<'_, '_>, start: usize) -> (String, Vec<ChildBytes>) {
    let mut rpr = String::new();
    let mut out = Vec::new();
    let mut pos = start;
    for c in run.children().filter(|c| c.is_element()) {
        let name = c.tag_name().name().to_owned();
        let bytes = xml[c.range()].to_owned();
        if name == "rPr" && c.tag_name().namespace() == Some(W_NS) {
            rpr = bytes;
            continue;
        }
        let w = match name.as_str() {
            "t" => c.text().unwrap_or("").len(),
            "tab" | "br" | "cr" => 1,
            "noBreakHyphen" => 3,
            "softHyphen" => 2,
            _ => 0,
        };
        out.push(ChildBytes { bytes, name, range: pos..pos + w });
        pos += w;
    }
    (rpr, out)
}

fn apply_and_check(stem: &str, doc: &mut Document, m: &ooxml_docx::Match, replacement: &str) {
    let ctx = format!("{stem} {:?} {:?} {:?}", m.para, m.range, m.text);
    let part = doc.story_at(m.para.story()).unwrap().id().part().to_owned();
    let before_part = String::from_utf8(doc.package().read_part(&part).unwrap()).unwrap();
    let p = doc.paragraph_at(m.para).unwrap();
    let before_text = p.text();
    // per run: (index, text range, ordinal among the part's w:r elements)
    let root = doc.story_at(m.para.story()).unwrap().raw();
    let mut all_runs = Vec::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.name().ns() == W_NS && n.name().local() == "r" {
            all_runs.push(n as *const ooxml_core::RawNode);
        }
        let kids: Vec<_> = n.elements().collect();
        stack.extend(kids.into_iter().rev());
    }
    let mut runs = Vec::new();
    let mut pos = 0usize;
    for r in p.runs() {
        let len = if r.is_removed() { 0 } else { r.text().len() };
        let ord = all_runs.iter().position(|&q| std::ptr::eq(q, r.raw())).expect("run in its part");
        runs.push((r.index(), pos..pos + len, ord));
        pos += len;
    }
    let held: Vec<_> = runs.iter().filter(|(_, rg, ..)| !rg.is_empty() && rg.start < m.range.end && rg.end > m.range.start).cloned().collect();
    let r0 = held[0].0;
    let before_doc = roxmltree::Document::parse(&before_part).unwrap();
    let before_runs = runs_of(&before_doc);
    let held_ords: Vec<usize> = held.iter().map(|h| h.2).collect();
    assert_eq!(before_runs.len(), all_runs.len(), "{ctx}: roxmltree and ooxml-core agree on w:r count");

    // the match was found in another (identical) Document
    let m = &ooxml_docx::Match { doc: doc.id(), generation: doc.generation(m.para), ..m.clone() };
    doc.replace_at(m, replacement, &ReplaceOptions::default()).unwrap_or_else(|e| panic!("{ctx}: {e}"));

    // (i) string oracle
    let after_text = doc.paragraph_at(m.para).unwrap().text();
    let expected = format!("{}{}{}", &before_text[..m.range.start], replacement, &before_text[m.range.end..]);
    assert_eq!(after_text, expected, "{ctx}: (i)");
    // (ii) per-character run identity
    let p = doc.paragraph_at(m.para).unwrap();
    let mut owner_after = Vec::new();
    for r in p.runs() {
        if !r.is_removed() {
            owner_after.extend(std::iter::repeat_n(r.index(), r.text().len()));
        }
    }
    let mut owner_before = Vec::new();
    for (i, rg, ..) in &runs {
        owner_before.extend(std::iter::repeat_n(*i, rg.len()));
    }
    let shift = replacement.len() as isize - m.range.len() as isize;
    for (b, &o) in owner_after.iter().enumerate() {
        let want = if b < m.range.start {
            owner_before[b]
        } else if b < m.range.start + replacement.len() {
            r0
        } else {
            owner_before[(b as isize - shift) as usize]
        };
        assert_eq!(o, want, "{ctx}: (ii) byte {b}");
    }
    // (iii) locality: only this part, only inside r₀ … rₖ
    let after_part = String::from_utf8(doc.package().read_part(&part).unwrap()).unwrap();
    let first = before_runs[held_ords[0]].range().start;
    let last_end = before_runs[*held_ords.last().unwrap()].range().end;
    if let Some((s, e, _)) = diff_range(before_part.as_bytes(), after_part.as_bytes()) {
        assert!(s >= first && e <= last_end, "{ctx}: (iii) diff {s}..{e} outside {first}..{last_end}");
    }
    // (iv) byte identity outside the match, order and position
    let after_doc = roxmltree::Document::parse(&after_part).unwrap();
    let after_runs = runs_of(&after_doc);
    for (h, &o) in held.iter().zip(&held_ords) {
        let (rb, ra) = (before_runs[o], after_runs[o]);
        let open = &before_part[rb.range().start..rb.first_child().expect("held runs have children").range().start];
        assert_eq!(&after_part[ra.range().start..ra.range().start + open.len()], open, "{ctx}: (iv) start tag");
        let (rpr_b, cb) = children(&before_part, rb, h.1.start);
        let (rpr_a, ca) = children(&after_part, ra, 0);
        assert_eq!(rpr_a, rpr_b, "{ctx}: (iv) rPr");
        let affected = |c: &ChildBytes| {
            if c.range.is_empty() {
                m.range.start < c.range.start && c.range.start < m.range.end
            } else {
                c.range.start < m.range.end && m.range.start < c.range.end
            }
        };
        let lo = cb.iter().position(affected).unwrap_or_else(|| panic!("{ctx}: a held run has affected children"));
        let hi = cb.iter().rposition(affected).unwrap() + 1;
        assert!(cb[lo..hi].iter().all(affected), "{ctx}: affected children are contiguous");
        let (l, r) = (&cb[..lo], &cb[hi..]);
        assert!(ca.len() >= l.len() + r.len(), "{ctx}: (iv) length");
        let bytes = |v: &[ChildBytes]| v.iter().map(|c| c.bytes.clone()).collect::<Vec<_>>();
        assert_eq!(bytes(&ca[..l.len()]), bytes(l), "{ctx}: (iv) children before the affected ones");
        assert_eq!(bytes(&ca[ca.len() - r.len()..]), bytes(r), "{ctx}: (iv) children after the affected ones");
        let mid = &ca[l.len()..ca.len() - r.len()];
        assert!(mid.iter().all(|c| matches!(c.name.as_str(), "t" | "tab" | "br")), "{ctx}: (iv) only written pieces in the middle");
        let breaks = mid.iter().filter(|c| c.name != "t").count();
        let want = if h.0 == r0 { replacement.chars().filter(|c| matches!(c, '\t' | '\n')).count() } else { 0 };
        assert_eq!(breaks, want, "{ctx}: (n1) no w:tab/w:br outside the replacement");
    }
}

// ---------------------------------------------------------------------
// DT-12: the classifier decision table (#739)
// ---------------------------------------------------------------------
//
// One row = one paragraph body, one needle (it occurs once), one
// `RunFormatting`, and the expected outcome by the precedence in
// `RefusalReason`: a matched run's own refusal (R1-R4, tracked rPr change)
// -> MatchCrossesBoundary -> MarkerInsideMatch -> MixedFormatting ->
// UnpreservedWhitespace -> Ok. Production (`Document::find`) and
// `reference::classify` must both give that kind; Ok rows are applied and
// checked by `apply_and_check`.
//
// Axes: run context {plain, field (simple / complex), ins, del, rPrChange,
// AlternateContent, smartTag, hyperlink, non-text child (tab, br, drawing)}
// x match shape {inside one run, across a run boundary, piercing the
// boundary of a failing run} x anchors {none, at the edge, strictly inside:
// bookmark / commentRange} x rPr {same, different, only invisible
// (noProof)} x RunFormatting {IgnoreInvisible, Identical, FirstRun} x
// whitespace {preserved, unpreserved leading / trailing edge}.
// The two main axes (rPr x RunFormatting; anchors x rPr for the
// crossing shape) are covered in full; the others are chosen pairwise by
// hand so that each value of an axis meets at least two values of each other
// axis where they can co-occur (anchors cannot sit inside one run; failing
// contexts end at the first refusal). Rows that test precedence combine a
// refusing condition with every lower-priority one.

use RunFormatting::{FirstRun, Identical, IgnoreInvisible};

const OK: Result<(), &str> = Ok(());
const FIELD: Result<(), &str> = Err("InsideField");
const REV: Result<(), &str> = Err("InsideRevision");
const UNSUP: Result<(), &str> = Err("UnsupportedContext");
const NOTEXT: Result<(), &str> = Err("RunNotTextOnly");
const CROSS: Result<(), &str> = Err("MatchCrossesBoundary");
const MARK: Result<(), &str> = Err("MarkerInsideMatch");
const MIXED: Result<(), &str> = Err("MixedFormatting");
const WS: Result<(), &str> = Err("UnpreservedWhitespace");

macro_rules! run {
    ($t:literal) => { concat!("<w:r><w:t>", $t, "</w:t></w:r>") };
    ($rpr:literal, $t:literal) => { concat!("<w:r><w:rPr>", $rpr, "</w:rPr><w:t>", $t, "</w:t></w:r>") };
}
macro_rules! sp {
    ($t:literal) => { concat!("<w:r><w:t xml:space=\"preserve\">", $t, "</w:t></w:r>") };
}

struct Row {
    id: &'static str,
    xml: &'static str,
    needle: &'static str,
    fmt: RunFormatting,
    want: Result<(), &'static str>,
}

const fn row(id: &'static str, xml: &'static str, needle: &'static str, fmt: RunFormatting, want: Result<(), &'static str>) -> Row {
    Row { id, xml, needle, fmt, want }
}


/// Ok rows that are applied (all Ok rows except the FirstRun-only and field rows).
const APPLIED_ROWS: usize = 23;

static TABLE: &[Row] = &[
    // plain context, inside one run
    row("plain-one-run", run!("hello world"), "world", IgnoreInvisible, OK),
    row("plain-one-run-identical", run!("<w:b/>", "hello world"), "lo wo", Identical, OK),
    row("plain-one-run-firstrun", run!("<w:i/>", "hello world"), "hello", FirstRun, OK),
    // whitespace, inside one run
    row("ws-leading-unpreserved", run!(" ab"), "ab", IgnoreInvisible, WS),
    row("ws-trailing-unpreserved", run!("ab "), "ab", Identical, WS),
    row("ws-leading-whole-t-matched", run!(" ab"), " ab", FirstRun, OK),
    row("ws-leading-preserved", sp!(" ab"), "ab", IgnoreInvisible, OK),
    row("ws-inner-only", run!("a b"), "b", Identical, OK),
    // plain, across a run boundary: rPr x RunFormatting in full
    row("cross-same-ignore", concat!(run!("<w:b/>", "ab"), run!("<w:b/>", "cd")), "bc", IgnoreInvisible, OK),
    row("cross-same-identical", concat!(run!("<w:b/>", "ab"), run!("<w:b/>", "cd")), "bc", Identical, OK),
    row("cross-same-firstrun", concat!(run!("<w:b/>", "ab"), run!("<w:b/>", "cd")), "bc", FirstRun, OK),
    row("cross-diff-ignore", concat!(run!("<w:b/>", "ab"), run!("<w:i/>", "cd")), "bc", IgnoreInvisible, MIXED),
    row("cross-diff-identical", concat!(run!("<w:b/>", "ab"), run!("<w:i/>", "cd")), "bc", Identical, MIXED),
    row("cross-diff-firstrun", concat!(run!("<w:b/>", "ab"), run!("<w:i/>", "cd")), "bc", FirstRun, OK),
    row("cross-invisible-ignore", concat!(run!("<w:noProof/>", "ab"), run!("cd")), "bc", IgnoreInvisible, OK),
    row("cross-invisible-identical", concat!(run!("<w:noProof/>", "ab"), run!("cd")), "bc", Identical, MIXED),
    row("cross-invisible-firstrun", concat!(run!("<w:noProof/>", "ab"), run!("cd")), "bc", FirstRun, OK),
    // the differing rPr is outside the matched characters: the match lies in one run
    row("diff-rpr-but-match-in-first", concat!(run!("<w:b/>", "ab"), run!("<w:i/>", "cd")), "ab", Identical, OK),
    // anchors x rPr, crossing
    row("anchor-none-same", concat!(run!("ab"), run!("cd")), "bc", Identical, OK),
    row("anchor-inside-bookmark", concat!(run!("ab"), "<w:bookmarkStart w:id=\"1\" w:name=\"x\"/>", run!("cd")), "bc", IgnoreInvisible, MARK),
    row("anchor-inside-bookmarkend-firstrun", concat!(run!("ab"), "<w:bookmarkEnd w:id=\"1\"/>", run!("cd")), "bc", FirstRun, MARK),
    row("anchor-inside-comment", concat!(run!("ab"), "<w:commentRangeStart w:id=\"2\"/>", run!("cd")), "bc", Identical, MARK),
    row("anchor-edge-start", concat!(run!("ab"), "<w:bookmarkStart w:id=\"1\" w:name=\"x\"/>", run!("cd")), "cd", IgnoreInvisible, OK),
    row("anchor-edge-end", concat!(run!("ab"), "<w:commentRangeEnd w:id=\"2\"/>", run!("cd")), "ab", Identical, OK),
    row("anchor-inside-and-diff-rpr", concat!(run!("<w:b/>", "ab"), "<w:bookmarkStart w:id=\"1\" w:name=\"x\"/>", run!("<w:i/>", "cd")), "bc", Identical, MARK),
    row("anchor-edge-and-diff-rpr", concat!("<w:bookmarkStart w:id=\"1\" w:name=\"x\"/>", run!("<w:b/>", "ab"), run!("<w:i/>", "cd")), "bc", Identical, MIXED),
    // m1: anchors x invisible-only rPr difference, crossing
    row("anchor-inside-invisible", concat!(run!("<w:noProof/>", "ab"), "<w:bookmarkStart w:id=\"1\" w:name=\"x\"/>", run!("cd")), "bc", Identical, MARK),
    row("anchor-edge-invisible-identical", concat!("<w:bookmarkStart w:id=\"1\" w:name=\"x\"/>", run!("<w:noProof/>", "ab"), run!("cd")), "bc", Identical, MIXED),
    row("anchor-edge-invisible-ignore", concat!("<w:bookmarkStart w:id=\"1\" w:name=\"x\"/>", run!("<w:noProof/>", "ab"), run!("cd")), "bc", IgnoreInvisible, OK),
    row("anchor-edge-same-crossing", concat!("<w:bookmarkStart w:id=\"1\" w:name=\"x\"/>", run!("ab"), run!("cd"), "<w:commentRangeEnd w:id=\"2\"/>"), "bc", Identical, OK),
    // m2: only w:rFonts w:hint differs (the IgnoreInvisible hint branch)
    row("hint-only-neutral-chars", concat!(run!("<w:rFonts w:hint=\"eastAsia\"/>", "ab"), run!("cd")), "bc", IgnoreInvisible, OK),
    row("hint-only-non-neutral-chars", concat!(run!("<w:rFonts w:hint=\"eastAsia\"/>", "ab"), run!("\u{e9}d")), "b\u{e9}", IgnoreInvisible, MIXED),
    // noProof differs over non-hint-neutral chars: accepted by the first comparison alone
    row("invisible-non-neutral-chars", concat!(run!("<w:noProof/>", "ab"), run!("\u{e9}d")), "b\u{e9}", IgnoreInvisible, OK),
    row("hint-only-identical", concat!(run!("<w:rFonts w:hint=\"eastAsia\"/>", "ab"), run!("cd")), "bc", Identical, MIXED),
    // whitespace x rPr / anchors, crossing
    row("cross-ws-unpreserved", concat!(run!(" ab"), run!("cd")), "bc", IgnoreInvisible, WS),
    row("cross-ws-preserved", concat!(sp!(" ab"), run!("cd")), "bc", IgnoreInvisible, OK),
    row("cross-ws-and-diff-rpr", concat!(run!("<w:b/>", " ab"), run!("<w:i/>", "cd")), "bc", Identical, MIXED),
    row("cross-ws-and-anchor", concat!(run!(" ab"), "<w:bookmarkStart w:id=\"1\" w:name=\"x\"/>", run!("cd")), "bc", FirstRun, MARK),
    // run context: field
    row("simple-field", r#"<w:fldSimple w:instr="X"><w:r><w:t>abc</w:t></w:r></w:fldSimple>"#, "bc", IgnoreInvisible, FIELD),
    row("complex-field-result", concat!(r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>X</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#, run!("abc"), r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#), "bc", Identical, FIELD),
    // piercing a failing run: the match starts in a plain run, ends in the field run
    row("pierce-field", concat!(run!("xx"), r#"<w:fldSimple w:instr="X"><w:r><w:t>ab</w:t></w:r></w:fldSimple>"#), "xa", FirstRun, FIELD),
    row("pierce-field-over-anchor-and-rpr", concat!(run!("<w:b/>", "xx"), "<w:bookmarkStart w:id=\"1\" w:name=\"x\"/>", r#"<w:fldSimple w:instr="X"><w:r><w:rPr><w:i/></w:rPr><w:t>ab</w:t></w:r></w:fldSimple>"#), "xa", Identical, FIELD),
    row("beside-field-ok", concat!(run!("pre"), r#"<w:fldSimple w:instr="X"><w:r><w:t>abc</w:t></w:r></w:fldSimple>"#), "re", IgnoreInvisible, OK),
    // run context: ins / del / rPrChange
    row("inside-ins", r#"<w:ins w:id="5" w:author="a"><w:r><w:t>abc</w:t></w:r></w:ins>"#, "bc", IgnoreInvisible, REV),
    row("pierce-ins", concat!(run!("xx"), r#"<w:ins w:id="5" w:author="a"><w:r><w:t>ab</w:t></w:r></w:ins>"#), "xa", Identical, REV),
    row("inside-rprchange", r#"<w:r><w:rPr><w:b/><w:rPrChange w:id="6" w:author="a"><w:rPr/></w:rPrChange></w:rPr><w:t>abc</w:t></w:r>"#, "bc", FirstRun, REV),
    row("del-between-crosses", concat!(run!("ab"), r#"<w:del w:id="7" w:author="a"><w:r><w:delText>XX</w:delText></w:r></w:del>"#, run!("cd")), "bc", IgnoreInvisible, CROSS),
    // run context: unsupported ancestors
    row("alternate-content-between", concat!(run!("ab"), r#"<mc:AlternateContent><mc:Choice Requires="w14"><w:r><w:t>XX</w:t></w:r></mc:Choice><mc:Fallback/></mc:AlternateContent>"#, run!("cd")), "bc", Identical, CROSS),
    row("smart-tag", r#"<w:smartTag w:uri="u" w:element="e"><w:r><w:t>abc</w:t></w:r></w:smartTag>"#, "bc", FirstRun, UNSUP),
    // non-text children
    row("run-with-tab-ok", r#"<w:r><w:t>ab</w:t><w:tab/><w:t>cd</w:t></w:r>"#, "b\tc", IgnoreInvisible, OK),
    row("run-with-br-cross-ok", concat!(r#"<w:r><w:t>ab</w:t><w:br/></w:r>"#, run!("cd")), "b\nc", Identical, OK),
    row("run-with-drawing", r#"<w:r><w:t>ab</w:t><w:drawing/></w:r>"#, "ab", IgnoreInvisible, NOTEXT),
    row("textless-drawing-run-between", concat!(run!("ab"), r#"<w:r><w:drawing/></w:r>"#, run!("cd")), "bc", Identical, CROSS),
    // boundaries x lower-priority conditions
    row("hyperlink-edge", concat!(run!("ab"), r#"<w:hyperlink w:anchor="a"><w:r><w:t>cd</w:t></w:r></w:hyperlink>"#), "bc", IgnoreInvisible, CROSS),
    row("hyperlink-over-anchor-rpr-ws", concat!(run!("<w:b/>", " ab"), "<w:bookmarkStart w:id=\"1\" w:name=\"x\"/>", r#"<w:hyperlink w:anchor="a"><w:r><w:rPr><w:i/></w:rPr><w:t>cd</w:t></w:r></w:hyperlink>"#), "bc", Identical, CROSS),
    row("hyperlink-whole-inside-ok", r#"<w:hyperlink w:anchor="a"><w:r><w:t>abc</w:t></w:r></w:hyperlink>"#, "bc", FirstRun, OK),
];

#[test]
fn dt12_t7_classifier_table() {
    let mut bad = Vec::new();
    let mut applied = 0;
    for r in TABLE {
        let xml = format!("<w:p>{}</w:p>", r.xml);
        let bytes = docx(&xml, None, None);
        let mut doc = Document::from_bytes(bytes).unwrap_or_else(|e| panic!("{}: {e}", r.id));
        let opts = ReplaceOptions::default().formatting(r.fmt);
        let found = doc.find(r.needle, &opts).unwrap();
        let rf = match r.fmt {
            IgnoreInvisible => reference::Formatting::IgnoreInvisible,
            Identical => reference::Formatting::Identical,
            FirstRun => reference::Formatting::FirstRun,
            _ => unreachable!("new RunFormatting variant: extend the table"),
        };
        let part = String::from_utf8(doc.package().read_part("word/document.xml").unwrap()).unwrap();
        let refs = reference::classify(&part, r.needle, rf);
        let prod: Vec<_> = found.iter().map(|m| kind(&m.status)).collect();
        let reff: Vec<_> = refs.iter().map(|m| m.outcome).collect();
        if prod != [r.want] || reff != [r.want] {
            bad.push(format!("{}: want {:?}, production {prod:?}, reference {reff:?}", r.id, r.want));
            continue;
        }
        // documents with fields are refused by the document-level gate, whatever the match
        if r.want.is_ok() && !r.xml.contains("fld") {
            // replace_at applies the default rule (IgnoreInvisible): a FirstRun-only
            // acceptance has nothing to apply.
            if let Some(m) = doc.find(r.needle, &ReplaceOptions::default()).unwrap().into_iter().find(|m| m.status.is_ok()) {
                apply_and_check(r.id, &mut doc, &m, "Z");
                applied += 1;
            }
        }
    }
    // n1: a row that stops being applied must be noticed
    assert_eq!(applied, APPLIED_ROWS, "applied Ok rows");
    assert!(bad.is_empty(), "{} rows differ:\n{}", bad.len(), bad.join("\n"));
}
