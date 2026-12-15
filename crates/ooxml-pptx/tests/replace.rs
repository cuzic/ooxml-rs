//! Cross-run find/replace (ADR-0008 §4): the spike's invariants
//! (`spikes/pptx-phase1/findreplace.py`) as Rust tests, named rule tests,
//! refusals with byte-identical packages, and an opt-in corpus sweep.
//!
//! Invariants, for every paragraph of the slide after `replace_all`:
//! - **T** its text equals the old text with exactly the reported matches
//!   replaced (`str::replace` restricted to the accepted matches);
//! - **F** every kept character keeps its old `a:rPr` (canonical subtree),
//!   every inserted character before the first `\v` has the start run's
//!   `a:rPr`, each inserted `\v` is an `a:br` without `a:rPr`, and every
//!   inserted character after it has the start run's `a:rPr` without links;
//! - paragraphs without an accepted match are unchanged, and every part
//!   but the slide is byte-identical.

#[path = "oracle/cases.rs"]
mod cases;

use std::assert_matches;
use std::collections::BTreeMap;

use ooxml_core::{Package, RawItem, RawNode};
use ooxml_pptx::{
    Error, FindOptions, MixedFormat, OnRefusal, Presentation, ReplaceOptions, Scope, ShapeKind, TextItem,
    TextLocation,
};

const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

// ---------------------------------------------------------------------------
// Paragraph model: one (char, format) pair per character of the text.

fn canon(n: &RawNode, skip_links: bool) -> String {
    let mut attrs: Vec<String> = n.attrs().iter().map(|a| format!("{{{}}}{}={:?}", a.name().ns(), a.name().local(), a.value())).collect();
    attrs.sort();
    let mut s = format!("<{{{}}}{} {}>", n.name().ns(), n.name().local(), attrs.join(" "));
    for c in n.children() {
        match c {
            RawItem::Element(e) => {
                if skip_links && e.name().ns() == A_NS && matches!(e.name().local(), "hlinkClick" | "hlinkMouseOver") {
                    continue;
                }
                s.push_str(&canon(e, false));
            }
            // whitespace between child elements is not content (a:rPr has
            // element-only content; pretty-printed files indent it)
            RawItem::Text(t) if t.value().trim().is_empty() => {}
            RawItem::Text(t) => s.push_str(&format!("{:?}", t.value())),
            RawItem::Markup(_) => {}
        }
    }
    s
}

fn rpr(n: &RawNode, skip_links: bool) -> String {
    n.elements().find(|c| c.name().ns() == A_NS && c.name().local() == "rPr").map(|r| canon(r, skip_links)).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq)]
struct Model {
    chars: Vec<(char, String)>,
    /// Per character: the run's `a:rPr` without links (for `\v` copies).
    nolink: Vec<String>,
    /// Runs (`a:r`) with empty text, and all runs (rule 3/4 structure).
    empty_runs: usize,
    runs: usize,
}

fn model(p: ooxml_pptx::ParagraphRef<'_>) -> Model {
    let mut m = Model { chars: Vec::new(), nolink: Vec::new(), empty_runs: 0, runs: 0 };
    for it in p.items() {
        match it {
            TextItem::Run(r) => {
                m.runs += 1;
                if r.text().is_empty() {
                    m.empty_runs += 1;
                }
                for c in r.text().chars() {
                    m.chars.push((c, rpr(r.raw(), false)));
                    m.nolink.push(rpr(r.raw(), true));
                }
            }
            TextItem::Break => {
                m.chars.push(('\u{b}', "BR".into()));
                m.nolink.push(String::new());
            }
            TextItem::Field(f) => {
                for c in f.text().chars() {
                    m.chars.push((c, format!("FLD{}", rpr(f.raw(), false))));
                    m.nolink.push(String::new());
                }
            }
            TextItem::Other(_) => {}
        }
    }
    m
}

fn text_of(m: &Model) -> String {
    m.chars.iter().map(|(c, _)| *c).collect()
}

/// Expected model after replacing `ranges` (byte ranges of the old text).
fn expected(old: &Model, ranges: &[std::ops::Range<usize>], replacement: &str) -> Model {
    let text = text_of(old);
    let byte_to_char: BTreeMap<usize, usize> = text.char_indices().enumerate().map(|(ci, (b, _))| (b, ci)).chain([(text.len(), old.chars.len())]).collect();
    let mut out = Model { chars: Vec::new(), nolink: Vec::new(), empty_runs: 0, runs: 0 };
    let mut pos = 0;
    for r in ranges {
        let (s, e) = (byte_to_char[&r.start], byte_to_char[&r.end]);
        out.chars.extend_from_slice(&old.chars[pos..s]);
        out.nolink.extend_from_slice(&old.nolink[pos..s]);
        let (start_fmt, start_nolink) = (old.chars[s].1.clone(), old.nolink[s].clone());
        let mut after_break = false;
        for c in replacement.chars() {
            if c == '\u{b}' {
                after_break = true;
                out.chars.push(('\u{b}', "BR".into()));
                out.nolink.push(String::new());
            } else {
                out.chars.push((c, if after_break { start_nolink.clone() } else { start_fmt.clone() }));
                out.nolink.push(start_nolink.clone());
            }
        }
        pos = e;
    }
    out.chars.extend_from_slice(&old.chars[pos..]);
    out.nolink.extend_from_slice(&old.nolink[pos..]);
    out
}

/// Every searchable paragraph of a slide, keyed by location (no AC: its
/// matches are always refused).
fn paragraphs(pres: &mut Presentation, slide: usize) -> BTreeMap<String, Model> {
    let s = pres.slide(slide).unwrap();
    let mut out = BTreeMap::new();
    for sh in s.shapes() {
        let key = |cell: Option<(usize, usize)>, k: usize| format!("{:?}/{cell:?}/{k}", sh.path().as_slice());
        if let Some(b) = sh.text_body() {
            for (k, p) in b.paragraphs().into_iter().enumerate() {
                out.insert(key(None, k), model(p));
            }
        }
        if let Some(t) = sh.table() {
            for (r, row) in t.rows().into_iter().enumerate() {
                for (c, cell) in row.into_iter().enumerate() {
                    if let Some(b) = cell.text_body() {
                        for (k, p) in b.paragraphs().into_iter().enumerate() {
                            out.insert(key(Some((r, c)), k), model(p));
                        }
                    }
                }
            }
        }
    }
    out
}

fn loc_key(l: &TextLocation) -> String {
    format!("{:?}/{:?}/{}", l.shape.as_slice(), l.cell, l.paragraph)
}

fn opts(slide: usize) -> ReplaceOptions {
    ReplaceOptions::default().find(FindOptions::default().scope(Scope::Slide(slide)))
}

#[derive(Default, Debug)]
struct Stats {
    calls: usize,
    replaced: usize,
    skipped: BTreeMap<String, usize>,
}

/// Runs one replacement on a fresh copy and checks T, F, unchanged
/// paragraphs and untouched parts.
fn check(bytes: &[u8], slide: usize, pattern: &str, replacement: &str, o: &ReplaceOptions, st: &mut Stats) {
    let mut pres = Presentation::from_bytes(bytes.to_vec()).unwrap();
    let before = paragraphs(&mut pres, slide);
    let part = pres.slides().nth(slide).unwrap().unwrap().part_name;
    let report = pres.replace_all(pattern, replacement, o).unwrap();
    st.calls += 1;
    st.replaced += report.replaced.len();
    for (_, e) in &report.skipped {
        *st.skipped.entry(format!("{e:?}").split([' ', '(', '{']).next().unwrap().to_owned()).or_default() += 1;
    }
    let out = pres.to_bytes().unwrap();
    let mut after_pres = Presentation::from_bytes(out.clone()).unwrap();
    let after = paragraphs(&mut after_pres, slide);
    let mut accepted: BTreeMap<String, Vec<std::ops::Range<usize>>> = BTreeMap::new();
    for m in &report.replaced {
        assert_eq!(m.location.slide, slide);
        accepted.entry(loc_key(&m.location)).or_default().push(m.range.clone());
    }
    assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>(), "{pattern:?}: paragraph set changed");
    for (k, old) in &before {
        let mut ranges = accepted.get(k).cloned().unwrap_or_default();
        ranges.sort_by_key(|r| r.start);
        let exp = expected(old, &ranges, replacement);
        let got = &after[k];
        assert_eq!(text_of(got), text_of(&exp), "T: {k} {pattern:?} -> {replacement:?}");
        assert_eq!(got.chars, exp.chars, "F: {k} {pattern:?} -> {replacement:?}");
        // Rules 3/4 (review #48 m3): an edit leaves no new empty run, except
        // one run when nothing else remains in the paragraph.
        if !ranges.is_empty() {
            let allowance = usize::from(got.runs == got.empty_runs);
            assert!(got.empty_runs <= old.empty_runs + allowance, "empty run left: {k} {pattern:?} -> {replacement:?} ({} -> {})", old.empty_runs, got.empty_runs);
        }
    }
    // Only the slide part may differ.
    let (a, b) = (Package::from_bytes(bytes.to_vec()).unwrap(), Package::from_bytes(out).unwrap());
    for name in a.part_names() {
        if name != part {
            assert_eq!(a.read_part(name).unwrap(), b.read_part(name).unwrap(), "{name} changed");
        }
    }
    if report.replaced.is_empty() {
        assert_eq!(a.read_part(&part).unwrap(), b.read_part(&part).unwrap(), "nothing replaced but {part} changed");
    }
}

/// Probes for a paragraph: up to `max` 2–3-word phrases that cross a run
/// boundary, plus its first word.
fn probes(m: &Model, max: usize) -> Vec<String> {
    let text = text_of(m);
    let mut out = Vec::new();
    let words: Vec<(usize, &str)> = text.split_whitespace().map(|w| (w.as_ptr() as usize - text.as_ptr() as usize, w)).collect();
    if let Some((_, w)) = words.first() {
        out.push((*w).to_owned());
    }
    let fmt_at = |byte: usize| text[..byte].chars().count();
    for n in [2, 3] {
        for win in words.windows(n) {
            let (s, e) = (win[0].0, win[n - 1].0 + win[n - 1].1.len());
            let pat = &text[s..e];
            let (cs, ce) = (fmt_at(s), fmt_at(e));
            let crosses = m.chars[cs..ce].windows(2).any(|w| w[0].1 != w[1].1);
            if crosses && !pat.contains(['\n', '\r', '\u{b}']) && out.len() <= max {
                out.push(pat.to_owned());
            }
        }
    }
    out
}

fn sweep(bytes: &[u8], probes_per_para: usize, st: &mut Stats) {
    let Ok(mut pres) = Presentation::from_bytes(bytes.to_vec()) else { return };
    for slide in 0..pres.slide_count() {
        if pres.slide(slide).is_err() {
            continue;
        }
        let paras = paragraphs(&mut pres, slide);
        let mut pats: Vec<String> = paras.values().flat_map(|m| probes(m, probes_per_para)).collect();
        pats.sort();
        pats.dedup();
        for (n, p) in pats.iter().enumerate() {
            for r in ["\u{1E8C}", "", "Q\u{b}Z", "\u{b}"] {
                check(bytes, slide, p, r, &opts(slide), st);
            }
            // a few non-default option sets (review #48 m3)
            if n == 0 {
                check(bytes, slide, p, "Q\u{b}Z", &opts(slide).mixed_format(MixedFormat::Refuse), st);
                check(bytes, slide, &p.to_ascii_uppercase(), "\u{1E8C}", &ReplaceOptions::default().find(FindOptions::default().scope(Scope::Slide(slide)).ascii_case_insensitive(true)), st);
                check(bytes, slide, p, "Q\u{b}Z", &opts(slide).on_refusal(OnRefusal::Abort), st);
            }
        }
    }
}

#[test]
fn invariants_on_every_fixture() {
    let mut st = Stats::default();
    for f in cases::FIXTURES {
        sweep(&cases::read_fixture(f), 2, &mut st);
    }
    eprintln!("{st:?}");
    assert!(st.calls > 500 && st.replaced > 500, "{st:?}");
    // The fixtures exercise every refusal class the rules define.
    // (BreakInMatch is defensive: a pattern cannot contain `\v`, so a
    // match never covers an `a:br`; AC text is tested on a synthetic deck.)
    for k in ["FieldInMatch", "LinkSplitByBreak"] {
        assert!(st.skipped.contains_key(k), "no {k} in the sweep: {st:?}");
    }
}

/// Opt-in: `OOXML_PPTX_CORPUS=dir1:dir2 cargo test -p ooxml-pptx --test replace -- --ignored`
/// runs the same invariants over a third-party corpus (untrusted files are
/// only parsed). Prints the counts.
#[test]
#[ignore = "needs OOXML_PPTX_CORPUS"]
fn invariants_on_a_corpus() {
    let Ok(dirs) = std::env::var("OOXML_PPTX_CORPUS") else { return };
    let mut st = Stats::default();
    let mut files = 0;
    for d in dirs.split(':') {
        let mut entries: Vec<_> = std::fs::read_dir(d).unwrap().filter_map(|e| e.ok().map(|e| e.path())).collect();
        entries.sort();
        for p in entries.into_iter().filter(|p| p.extension().is_some_and(|e| e == "pptx")) {
            files += 1;
            sweep(&std::fs::read(&p).unwrap(), 2, &mut st);
        }
    }
    eprintln!("{files} files: {st:?}");
}

// ---------------------------------------------------------------------------
// Rule tests on synthetic paragraphs (SYNTHETIC: the subtitle paragraph of
// poi/sample.pptx slide 1 replaced by the given XML, in memory).

const SUBTITLE: &str = "<a:r><a:rPr lang=\"en-US\"><a:sym typeface=\"Wingdings\" pitchFamily=\"2\" charset=\"2\"/></a:rPr><a:t>Nunc at risus vel erat tempus posuere. Aenean non ante.</a:t></a:r>";

fn deck(runs: &str) -> Vec<u8> {
    let mut pkg = Package::from_bytes(cases::read_fixture("poi/sample.pptx")).unwrap();
    let xml = String::from_utf8(pkg.read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    assert!(xml.contains(SUBTITLE));
    pkg.set_part("ppt/slides/slide1.xml", xml.replacen(SUBTITLE, runs, 1).into_bytes()).unwrap();
    pkg.to_bytes().unwrap()
}

fn subtitle(pres: &mut Presentation) -> (Vec<String>, String) {
    let s = pres.slide(0).unwrap();
    let sh = s.shapes().into_iter().find(|x| x.name() == Some("Rectangle 3")).unwrap();
    let p = sh.text_body().unwrap().paragraphs()[0];
    let items = p
        .items()
        .into_iter()
        .map(|it| match it {
            TextItem::Run(r) => format!("r[{}]{}", rpr(r.raw(), false).len(), r.text()),
            TextItem::Break => "br".into(),
            TextItem::Field(f) => format!("fld:{}", f.text()),
            TextItem::Other(_) => "other".into(),
        })
        .collect();
    (items, p.text())
}

fn replaced(runs: &str, pat: &str, rep: &str, o: &ReplaceOptions) -> (Presentation, ooxml_pptx::ReplaceReport) {
    let mut pres = Presentation::from_bytes(deck(runs)).unwrap();
    let r = pres.replace_all(pat, rep, o).unwrap();
    (pres, r)
}

fn r(attrs: &str, children: &str, t: &str) -> String {
    format!("<a:r><a:rPr lang=\"en-US\"{attrs}>{children}</a:rPr><a:t>{t}</a:t></a:r>")
}

#[test]
fn rules_2_to_4_start_run_keeps_its_format() {
    let runs = format!("{}{}{}", r("", "", "Hello wo"), r(" b=\"1\"", "", "rld and "), r(" i=\"1\"", "", "more"));
    // across three runs: start run gets the replacement, middle removed, last trimmed
    let (mut p, rep) = replaced(&runs, "wo", "WO", &opts(0));
    assert_eq!(rep.replaced.len(), 1);
    assert_eq!(subtitle(&mut p).1, "Hello WOrld and more");
    let (mut p, _) = replaced(&runs, "world and mo", "X", &opts(0));
    let (items, text) = subtitle(&mut p);
    assert_eq!(text, "Hello Xre");
    assert_eq!(items.len(), 2, "{items:?}"); // middle run removed, last trimmed to "re"
    assert!(items[1].ends_with("re"));
    // a deletion that empties a touched run removes it; the last run stays
    let (mut p, _) = replaced(&runs, "rld and ", "", &opts(0));
    assert_eq!(subtitle(&mut p).1, "Hello womore");
    assert_eq!(subtitle(&mut p).0.len(), 2);
    // deleting everything keeps one empty run (rule 4)
    let (mut p, _) = replaced(&runs, "Hello world and more", "", &opts(0));
    let (items, text) = subtitle(&mut p);
    assert_eq!(text, "");
    assert!(items.len() == 1 && items[0].starts_with("r[") && items[0].ends_with(']'), "{items:?}");
}

#[test]
fn rule_4_keeps_one_run_when_every_touched_run_empties() {
    // two matches empty both runs: one (the first) stays with an empty a:t
    let runs = format!("{}{}", r("", "", "x"), r(" b=\"1\"", "", "x"));
    let (mut p, rep) = replaced(&runs, "x", "", &opts(0));
    assert_eq!(rep.replaced.len(), 2);
    let (items, text) = subtitle(&mut p);
    assert_eq!(text, "");
    assert_eq!(items.len(), 1, "{items:?}");
}

/// Review #48 r2-m2: when every run empties, the one that stays is the
/// first (start) run, with its own format (the format of the next typing).
#[test]
fn rule_4_keeps_the_first_run_with_its_format() {
    for (first, second, kept_bold) in [(" b=\"1\"", "", true), ("", " b=\"1\"", false)] {
        let runs = format!("{}{}", r(first, "", "ab"), r(second, "", "ab"));
        let (mut p, rep) = replaced(&runs, "ab", "", &opts(0));
        assert_eq!(rep.replaced.len(), 2);
        let s = p.slide(0).unwrap();
        let sh = s.shapes().into_iter().find(|x| x.name() == Some("Rectangle 3")).unwrap();
        let runs = sh.text_body().unwrap().paragraphs()[0].runs();
        assert_eq!(runs.len(), 1);
        let bold = runs[0].raw().elements().next().and_then(|rpr| rpr.attr(ooxml_core::QName::new("", "b"))) == Some("1");
        assert_eq!(bold, kept_bold, "the first run stays");
    }
}

#[test]
fn unsupported_paragraph_content_is_refused() {
    let math = r#"<a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"/>"#;
    let ac = format!(r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="a"><a:r/></mc:Choice></mc:AlternateContent>"#,
                     ooxml_core::name::MC_NS);
    for member in [math, &ac] {
        let runs = format!("{}{member}{}", r("", "", "left"), r("", "", "right"));
        let input = deck(&runs);
        let mut pres = Presentation::from_bytes(input.clone()).unwrap();
        let rep = pres.replace_all("left", "L\u{b}R", &opts(0)).unwrap();
        assert_matches!(rep.skipped[..], [(_, Error::UnsupportedContent(_))]);
        assert_eq!(pres.to_bytes().unwrap(), input);
    }
}

#[test]
fn rule_1_fields_and_breaks_are_refused_byte_identical() {
    let runs = format!("{}<a:br/>{}<a:fld id=\"{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}\" type=\"slidenum\"><a:rPr lang=\"en-US\"/><a:t>7</a:t></a:fld>{}", r("", "", "one"), r("", "", "two "), r("", "", " three"));
    let input = deck(&runs);
    for (pat, err) in [("one\u{b}two", None), ("e", None), ("two 7", Some("FieldInMatch")), ("7 t", Some("FieldInMatch"))] {
        let mut pres = Presentation::from_bytes(input.clone()).unwrap();
        let res = pres.replace_all(pat, "X", &opts(0));
        match err {
            None if pat.contains('\u{b}') => assert_matches!(res, Err(Error::InvalidPattern)),
            None => assert!(res.unwrap().skipped.is_empty()),
            Some(_) => {
                let rep = res.unwrap();
                assert_matches!(rep.skipped[..], [(_, Error::FieldInMatch)]);
                assert!(rep.replaced.is_empty());
                assert_eq!(pres.to_bytes().unwrap(), input, "refused match changed the package");
            }
        }
    }
    // a match covering a break: the break is "\v", so only a pattern with
    // \v could cover it, which is InvalidPattern; BreakInMatch is reached
    // through find's view of the text and checked in the sweep.
}

#[test]
fn rule_5_line_break_in_replacement() {
    let runs = format!("{}{}", r(" b=\"1\"", "", "alpha beta"), r(" i=\"1\"", "", " gamma"));
    let (mut p, _) = replaced(&runs, "beta", "B1\u{b}B2", &opts(0));
    let (items, text) = subtitle(&mut p);
    assert_eq!(text, "alpha B1\u{b}B2 gamma");
    // start run "alpha B1", br, new run "B2" (copy of the start format), the italic run
    assert_eq!(items.len(), 4, "{items:?}");
    assert_eq!(items[1], "br");
    assert_eq!(items[0][..items[0].find(']').unwrap()], items[2][..items[2].find(']').unwrap()]);
    // the suffix inside the start run goes to the last new run
    let (mut p, _) = replaced(&runs, "alpha", "A\u{b}", &opts(0));
    let (items, text) = subtitle(&mut p);
    assert_eq!(text, "A\u{b} beta gamma");
    assert_eq!(items.len(), 4, "{items:?}");
    // an a:rPr with child elements is copied as a subtree (Phase 0.1):
    // the new run after the break is red too
    let runs = r("", "<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>", "red text");
    let (mut p, rep) = replaced(&runs, "red", "R\u{b}D", &opts(0));
    assert!(rep.skipped.is_empty(), "{rep:?}");
    let (items, text) = subtitle(&mut p);
    assert_eq!(text, "R\u{b}D text");
    assert_eq!(items[0][..items[0].find(']').unwrap()], items[2][..items[2].find(']').unwrap()], "{items:?}");
    // a relationship reference in the copied subtree is not copyable
    // (ADR-0005 §9): refused, byte-identical
    let runs = r("", "<a:blipFill><a:blip r:embed=\"rId99\"/></a:blipFill>", "pic text");
    let input = deck(&runs);
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    let rep = pres.replace_all("pic", "P\u{b}C", &opts(0)).unwrap();
    assert_matches!(rep.skipped[..], [(_, Error::FormatNotCopyable("a:rPr"))]);
    assert_eq!(pres.to_bytes().unwrap(), input);
}

#[test]
fn rule_5_link_split_by_break() {
    let link = "<a:hlinkClick r:id=\"rId99\"/>";
    let runs = format!("{}{}", r("", link, "click here now"), r("", "", " after"));
    let input = deck(&runs);
    // ends inside the linked run, with a \v: refused, byte-identical
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    let rep = pres.replace_all("here", "H\u{b}", &opts(0)).unwrap();
    assert_matches!(rep.skipped[..], [(_, Error::LinkSplitByBreak)]);
    assert_eq!(pres.to_bytes().unwrap(), input);
    // a mouse-over link alone counts as a link too (ADR-0008 rev 3, r2-m3)
    let hover = "<a:hlinkMouseOver r:id=\"rId98\"/>";
    let runs_h = format!("{}{}", r("", hover, "hover here now"), r("", "", " after"));
    let input_h = deck(&runs_h);
    let mut pres = Presentation::from_bytes(input_h.clone()).unwrap();
    let rep = pres.replace_all("here", "H\u{b}", &opts(0)).unwrap();
    assert_matches!(rep.skipped[..], [(_, Error::LinkSplitByBreak)]);
    assert_eq!(pres.to_bytes().unwrap(), input_h);
    // ending at the end of the linked run is fine; the new run has no link
    let (mut p, rep) = replaced(&runs, "now", "N\u{b}W", &opts(0));
    assert!(rep.skipped.is_empty(), "{rep:?}");
    let s = p.slide(0).unwrap();
    let sh = s.shapes().into_iter().find(|x| x.name() == Some("Rectangle 3")).unwrap();
    let para = sh.text_body().unwrap().paragraphs()[0];
    let runs_after = para.runs();
    assert!(rpr(runs_after[0].raw(), false).contains("hlinkClick"));
    assert!(!rpr(runs_after[1].raw(), false).contains("hlinkClick"), "the copy skips the link");
    drop(s);
    // without \v: the link stays on the whole start run
    let (mut p, _) = replaced(&runs, "here", "THERE", &opts(0));
    assert_eq!(subtitle(&mut p).1, "click THERE now after");
    // Abort: nothing changes even though another match would be fine
    let runs2 = format!("{}{}", r("", link, "here"), r("", "", " x here y"));
    let input2 = deck(&runs2);
    let mut pres = Presentation::from_bytes(input2.clone()).unwrap();
    let o = opts(0).on_refusal(OnRefusal::Abort);
    let rep = pres.replace_all("her", "H\u{b}", &o).unwrap();
    assert!(rep.aborted && rep.replaced.is_empty() && rep.skipped.len() == 1, "{rep:?}");
    assert_eq!(pres.to_bytes().unwrap(), input2);
    // Skip: the other match is applied
    let mut pres = Presentation::from_bytes(input2).unwrap();
    let rep = pres.replace_all("her", "H\u{b}", &opts(0)).unwrap();
    assert_eq!((rep.replaced.len(), rep.skipped.len()), (1, 1));
}

#[test]
fn rule_6_mixed_format() {
    let runs = format!("{}{}{}", r("", "", "ab"), r(" err=\"1\"", "", "cd"), r(" b=\"1\"", "", "ef"));
    let o = opts(0).mixed_format(MixedFormat::Refuse);
    // proofing-only difference: allowed
    let (mut p, rep) = replaced(&runs, "bc", "X", &o);
    assert!(rep.skipped.is_empty());
    assert_eq!(subtitle(&mut p).1, "aXdef");
    // visible difference: refused under Refuse, allowed by default
    let (_, rep) = replaced(&runs, "de", "X", &o);
    assert_matches!(rep.skipped[..], [(_, Error::MixedFormatInMatch)]);
    let (mut p, rep) = replaced(&runs, "de", "X", &opts(0));
    assert!(rep.skipped.is_empty());
    assert_eq!(subtitle(&mut p).1, "abcXf");
    // different links count as a visible difference
    let runs = format!("{}{}", r("", "<a:hlinkClick r:id=\"rId1\"/>", "ab"), r("", "<a:hlinkClick r:id=\"rId2\"/>", "cd"));
    let (_, rep) = replaced(&runs, "bc", "X", &o);
    assert_matches!(rep.skipped[..], [(_, Error::MixedFormatInMatch)]);
}

#[test]
fn arguments_and_scope() {
    let mut pres = Presentation::from_bytes(cases::read_fixture("poi/sample.pptx")).unwrap();
    let before = pres.to_bytes().unwrap();
    for (pat, rep) in [("", "x"), ("a\nb", "x"), ("a\u{b}", "x")] {
        assert_matches!(pres.replace_all(pat, rep, &ReplaceOptions::default()), Err(Error::InvalidPattern));
    }
    assert_matches!(pres.replace_all("Lorem", "a\nb", &ReplaceOptions::default()), Err(Error::LineBreakInParagraph));
    assert_matches!(pres.replace_all("Lorem", "a\u{1}", &ReplaceOptions::default()), Err(Error::InvalidXmlChar { .. }));
    let o = ReplaceOptions::default().find(FindOptions::default().scope(Scope::Slide(9)));
    assert_matches!(pres.replace_all("Lorem", "x", &o), Err(Error::SlideIndexOutOfRange { .. }));
    assert_eq!(pres.to_bytes().unwrap(), before);
    // find: case folding is ASCII only and never dirties
    let found = pres.find("lorem", &FindOptions::default().ascii_case_insensitive(true)).unwrap();
    assert_eq!(found.len(), pres.find("Lorem", &FindOptions::default()).unwrap().len());
    assert!(!found.is_empty());
    assert!(pres.find("lorem", &FindOptions::default()).unwrap().is_empty());
    assert_eq!(pres.to_bytes().unwrap(), before);
}

/// Refusals that come from ADR-0005 §6 locks and shape kinds.
#[test]
fn locks_and_containers_are_refused() {
    // SYNTHETIC: the title p:sp of poi/sample.pptx slide 1 wrapped in
    // mc:AlternateContent (Choice + Fallback): found, never replaced.
    let mut pkg = Package::from_bytes(cases::read_fixture("poi/sample.pptx")).unwrap();
    let xml = String::from_utf8(pkg.read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    let (a0, a1) = (xml.find("<p:sp>").unwrap(), xml.find("</p:sp>").unwrap() + "</p:sp>".len());
    let sp = &xml[a0..a1];
    let ac = format!(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" Requires="p14">{sp}</mc:Choice><mc:Fallback>{sp}</mc:Fallback></mc:AlternateContent>"#
    );
    pkg.set_part("ppt/slides/slide1.xml", format!("{}{ac}{}", &xml[..a0], &xml[a1..]).into_bytes()).unwrap();
    let input = pkg.to_bytes().unwrap();
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    let found = pres.find("Lorem", &FindOptions::default().scope(Scope::Slide(0))).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(pres.slide(0).unwrap().shapes().into_iter().find(|x| x.path() == found[0].location.shape).unwrap().kind(), &ShapeKind::AlternateContent);
    let rep = pres.replace_all("Lorem", "X", &opts(0)).unwrap();
    assert_matches!(rep.skipped[..], [(_, Error::InsideAlternateContent)]);
    assert_eq!(pres.to_bytes().unwrap(), input);
    // merged table cells (table_test2): refused with MergedCell
    let mut pres = Presentation::from_bytes(cases::read_fixture("poi/table_test2.pptx")).unwrap();
    let rep = pres.replace_all("e", "E", &ReplaceOptions::default()).unwrap();
    let merged = rep.skipped.iter().filter(|(_, e)| matches!(e, Error::MergedCell { .. })).count();
    let found_in_merged = rep.skipped.iter().filter(|(m, _)| m.location.cell.is_some()).count();
    assert_eq!(merged, found_in_merged);
    // SYNTHETIC: p:pRg → p:charRg in 45545_Comment slide 1 locks the shape's characters
    let mut pkg = Package::from_bytes(cases::read_fixture("poi/45545_Comment.pptx")).unwrap();
    let part = "ppt/slides/slide1.xml";
    let xml = String::from_utf8(pkg.read_part(part).unwrap()).unwrap();
    assert!(xml.contains("<p:pRg "));
    pkg.set_part(part, xml.replace("<p:pRg ", "<p:charRg ").into_bytes()).unwrap();
    let input = pkg.to_bytes().unwrap();
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    let idx = pres.slides().position(|i| i.unwrap().part_name == part).unwrap();
    let o = opts(idx).on_refusal(OnRefusal::Abort);
    // (shape 584707's only text is three tabs)
    let rep = pres.replace_all("\t", " ", &o).unwrap();
    assert!(rep.aborted && rep.skipped.iter().any(|(_, e)| matches!(e, Error::AnimatedCharacters { .. })), "{rep:?}");
    let locked_shape = rep.skipped.iter().find(|(_, e)| matches!(e, Error::AnimatedCharacters { shape_id: 584707 })).unwrap().0.location.shape.clone();
    assert_eq!(pres.to_bytes().unwrap(), input, "aborted replace changed the package");
    // without the char lock (real file, paragraph lock only): replacing is allowed
    let mut pres = Presentation::from_bytes(cases::read_fixture("poi/45545_Comment.pptx")).unwrap();
    let rep = pres.replace_all("\t", " ", &opts(idx)).unwrap();
    assert!(rep.replaced.iter().any(|m| m.location.shape == locked_shape), "the paragraph-locked shape is edited");
    assert!(!rep.skipped.iter().any(|(_, e)| matches!(e, Error::AnimatedParagraphs { .. })));
}

/// Locality: only the touched paragraph's bytes change.
#[test]
fn replacement_is_local_to_the_paragraph() {
    let input = cases::read_fixture("poi/sample.pptx");
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    pres.replace_all("ipsum", "IPSUM", &ReplaceOptions::default()).unwrap();
    let a = String::from_utf8(Package::from_bytes(input).unwrap().read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    let b = String::from_utf8(Package::from_bytes(pres.to_bytes().unwrap()).unwrap().read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    let pre = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    let post = a.bytes().rev().zip(b.bytes().rev()).take_while(|(x, y)| x == y).count();
    assert_eq!(&a[pre..a.len() - post], "ipsum");
    assert_eq!(&b[pre..b.len() - post], "IPSUM");
}

// ---------------------------------------------------------------------------
// Review #48 round 1 (m1–m3).

/// m1: a run without `a:t` outside every match stays byte-identical.
#[test]
fn runs_outside_matches_are_untouched() {
    let runs = "<a:r><a:rPr lang=\"en-US\"/><a:t>abc</a:t></a:r><a:r><a:rPr lang=\"en-US\" b=\"1\"/></a:r>";
    let input = deck(runs);
    let mut pres = Presentation::from_bytes(input).unwrap();
    pres.replace_all("b", "X", &opts(0)).unwrap();
    let out = String::from_utf8(Package::from_bytes(pres.to_bytes().unwrap()).unwrap().read_part("ppt/slides/slide1.xml").unwrap()).unwrap();
    assert!(out.contains("<a:t>aXc</a:t></a:r><a:r><a:rPr lang=\"en-US\" b=\"1\"/></a:r>"), "{out}");
}

/// m2: rule 6 compares formats, not markup: a missing `a:rPr` equals a
/// proofing-only one, and pretty-printing whitespace is not content.
#[test]
fn rule_6_ignores_invisible_differences() {
    let o = opts(0).mixed_format(MixedFormat::Refuse);
    let runs = "<a:r><a:t>ab</a:t></a:r><a:r><a:rPr lang=\"en-US\" dirty=\"0\"/><a:t>cd</a:t></a:r>";
    let (mut p, rep) = replaced(runs, "bc", "X", &o);
    assert!(rep.skipped.is_empty(), "{rep:?}");
    assert_eq!(subtitle(&mut p).1, "aXd");
    let pretty = "<a:r><a:rPr lang=\"en-US\">\n  <a:solidFill>\n    <a:srgbClr val=\"FF0000\"/>\n  </a:solidFill>\n</a:rPr><a:t>ab</a:t></a:r>";
    let compact = "<a:r><a:rPr lang=\"en-US\"><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></a:rPr><a:t>cd</a:t></a:r>";
    let (mut p, rep) = replaced(&format!("{pretty}{compact}"), "bc", "X", &o);
    assert!(rep.skipped.is_empty(), "{rep:?}");
    assert_eq!(subtitle(&mut p).1, "aXd");
}

/// m3: rule 6 compares every adjacent pair, not just the ends.
#[test]
fn rule_6_three_runs() {
    let runs = format!("{}{}{}", r("", "", "ab"), r(" b=\"1\"", "", "cd"), r("", "", "ef"));
    let (_, rep) = replaced(&runs, "bcde", "X", &opts(0).mixed_format(MixedFormat::Refuse));
    assert_matches!(rep.skipped[..], [(_, Error::MixedFormatInMatch)]);
}

/// m3: a partly covered last run whose rest is empty is removed (rule 3).
#[test]
fn rule_3_last_run_fully_consumed() {
    let runs = format!("{}{}", r("", "", "ab"), r(" b=\"1\"", "", "cd"));
    let (mut p, _) = replaced(&runs, "bcd", "X", &opts(0));
    let (items, text) = subtitle(&mut p);
    assert_eq!(text, "aX");
    assert_eq!(items.len(), 1, "{items:?}");
}

/// m3: text anchored by a modern comment is refused (ADR-0005 §6).
#[test]
fn comment_anchored_text_is_refused() {
    // SYNTHETIC: modern-comments.pptx with its anchor turned into a text range
    // (as tests/refusals.rs)
    const PART: &str = "ppt/comments/modernComment_100_68C49C6.xml";
    let mut pkg = Package::from_bytes(cases::read_fixture("libreoffice/modern-comments.pptx")).unwrap();
    let x = String::from_utf8(pkg.read_part(PART).unwrap()).unwrap();
    let y = x.replacen("<ac:deMkLst ", "<ac:txMkLst ", 1).replacen("</ac:deMkLst>", "<ac:txMk cp=\"0\" len=\"5\"/></ac:txMkLst>", 1);
    assert_ne!(x, y);
    pkg.set_part(PART, y.into_bytes()).unwrap();
    let input = pkg.to_bytes().unwrap();
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    let text = {
        let s = pres.slide(0).unwrap();
        s.shape_by_id(2).unwrap().unwrap().text_body().unwrap().text()
    };
    let pat: String = text.chars().take(2).collect();
    let rep = pres.replace_all(&pat, "Z", &opts(0).on_refusal(OnRefusal::Abort)).unwrap();
    assert!(rep.aborted && rep.skipped.iter().any(|(_, e)| matches!(e, Error::CommentAnchoredText { shape_id: 2 })), "{rep:?}");
    assert_eq!(pres.to_bytes().unwrap(), input);
}

fn set_subtitle_run(pres: &mut Presentation, text: &str) -> Result<(), Error> {
    let slide = pres.slide(0)?;
    let shape = slide.shapes().into_iter().find(|shape| shape.name() == Some("Rectangle 3")).unwrap();
    let path = shape.path().clone();
    pres.slide_mut(0)?.shape_mut(&path)?.text_body_mut()?.paragraph_mut(0)?.run_mut(0)?.set_text(text)
}

#[test]
fn setting_equal_run_text_preserves_character_data_and_markup() {
    let raw = r#"<a:r><!--outside--><?keep parent?><a:rPr lang="en-US"/><a:t>&#x41;<!--middle--><![CDATA[B]]><?keep text?>C</a:t></a:r>"#;
    let input = deck(raw);
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    set_subtitle_run(&mut pres, "ABC").unwrap();
    assert!(pres.to_bytes().unwrap() == input);

    set_subtitle_run(&mut pres, "XYZ").unwrap();
    let mut reopened = Presentation::from_bytes(pres.to_bytes().unwrap()).unwrap();
    assert_eq!(subtitle(&mut reopened).1, "XYZ");
    let slide_name = "ppt/slides/slide1.xml";
    let before = String::from_utf8(Package::from_bytes(input).unwrap().read_part(slide_name).unwrap()).unwrap();
    let after = String::from_utf8(reopened.package().read_part(slide_name).unwrap()).unwrap();
    assert_eq!(after, before.replacen(
        "&#x41;<!--middle--><![CDATA[B]]><?keep text?>C",
        "XYZ<!--middle--><?keep text?>",
        1,
    ));
}

#[test]
fn setting_run_text_keeps_validation_and_missing_text_insertion() {
    let input = deck("<a:r><a:t>A<!-- keep -->B</a:t><a:rPr/></a:r>");
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    assert_matches!(set_subtitle_run(&mut pres, "AB"), Err(Error::UnsupportedContent(_)));
    assert!(pres.to_bytes().unwrap() == input);

    let input = deck("<a:r><a:t>A\n<!-- keep -->B</a:t></a:r>");
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    assert_matches!(set_subtitle_run(&mut pres, "A\nB"), Err(Error::LineBreakInRun));
    assert!(pres.to_bytes().unwrap() == input);

    let input = deck(r#"<a:r><a:rPr lang="en-US"/></a:r>"#);
    let mut pres = Presentation::from_bytes(input).unwrap();
    set_subtitle_run(&mut pres, "").unwrap();
    let slide = pres.package().read_part("ppt/slides/slide1.xml").unwrap();
    assert!(String::from_utf8(slide).unwrap().contains(r#"<a:r><a:rPr lang="en-US"/><a:t/></a:r>"#));
}

#[test]
fn setting_equal_animated_run_text_is_still_refused() {
    let mut pkg = Package::from_bytes(cases::read_fixture("poi/45545_Comment.pptx")).unwrap();
    let slide_name = "ppt/slides/slide1.xml";
    let xml = String::from_utf8(pkg.read_part(slide_name).unwrap()).unwrap();
    pkg.set_part(slide_name, xml.replace("<p:pRg ", "<p:charRg ").into_bytes()).unwrap();
    let input = pkg.to_bytes().unwrap();
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    let slide = pres.slide(0).unwrap();
    let shape = slide.shapes().into_iter().find(|shape| shape.id().ok() == Some(584_707)).unwrap();
    let (paragraph, text) = shape.text_body().unwrap().paragraphs().iter().enumerate().find_map(|(i, p)| {
        p.items().into_iter().find_map(|item| match item {
            TextItem::Run(run) => Some((i, run.text().into_owned())),
            _ => None,
        })
    }).unwrap();
    let mut slide = pres.slide_mut(0).unwrap();
    let mut shape = slide.shape_mut_by_id(584_707).unwrap();
    let mut body = shape.text_body_mut().unwrap();
    let mut paragraph = body.paragraph_mut(paragraph).unwrap();
    assert_matches!(
        paragraph.run_mut(0).unwrap().set_text(&text),
        Err(Error::AnimatedCharacters { shape_id: 584_707 })
    );
    assert!(pres.to_bytes().unwrap() == input);
}

#[test]
fn setting_equal_run_text_with_an_element_child_keeps_existing_setter_path() {
    let raw = r#"<a:t>A<x:marker xmlns:x="urn:example"/>B</a:t>"#;
    let input = deck(&format!("<a:r>{raw}</a:r>"));
    let slide_name = "ppt/slides/slide1.xml";
    let before = String::from_utf8(Package::from_bytes(input.clone()).unwrap().read_part(slide_name).unwrap()).unwrap();
    let mut pres = Presentation::from_bytes(input).unwrap();
    set_subtitle_run(&mut pres, "AB").unwrap();
    let after = String::from_utf8(pres.package().read_part(slide_name).unwrap()).unwrap();
    assert_eq!(after, before.replacen(raw, r#"<a:t>AB<x:marker xmlns:x="urn:example"/></a:t>"#, 1));
}
