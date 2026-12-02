use std::assert_matches;

use ooxml_core::{Package, QName, RawNode, XmlDocument};
use ooxml_pptx::{Advance, Error, Presentation};

const SLIDE1: &str = "ppt/slides/slide1.xml";
const SLIDE2: &str = "ppt/slides/slide2.xml";
const LAYOUT: &str = "ppt/slideLayouts/slideLayout1.xml";
const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
const SLIDE_RELS: &str = "ppt/slides/_rels/slide1.xml.rels";
const LAYOUT_RELS: &str = "ppt/slideLayouts/_rels/slideLayout1.xml.rels";
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const TRANSITION: QName = QName::new(P, "transition");
const DEFAULT: Advance = Advance {
    on_click: true,
    after_ms: None,
};
const TIMER: Advance = Advance {
    on_click: false,
    after_ms: Some(1250),
};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../reference/fixtures/pptx")
            .join(name),
    )
    .unwrap()
}

fn animation() -> Vec<u8> {
    fixture("open-xml-sdk/animation.pptx")
}

fn patch(input: Vec<u8>, part: &str, change: impl FnOnce(String) -> String) -> Vec<u8> {
    let mut package = Package::from_bytes(input).unwrap();
    let xml = String::from_utf8(package.read_part(part).unwrap()).unwrap();
    package.set_part(part, change(xml).into_bytes()).unwrap();
    package.to_bytes().unwrap()
}

fn own(content: &str) -> Vec<u8> {
    patch(animation(), SLIDE1, |xml| {
        assert!(xml.contains("<p:timing>"));
        xml.replacen("<p:timing>", &format!("{content}<p:timing>"), 1)
    })
}

fn xml(bytes: &[u8], part: &str) -> String {
    String::from_utf8(
        Package::from_bytes(bytes.to_vec())
            .unwrap()
            .read_part(part)
            .unwrap(),
    )
    .unwrap()
}

fn edit(input: &[u8], index: usize, pair: Advance) -> Vec<u8> {
    let mut deck = Presentation::from_bytes(input.to_vec()).unwrap();
    deck.slide_mut(index).unwrap().set_advance(pair).unwrap();
    deck.to_bytes().unwrap()
}

fn reject(input: Vec<u8>, index: usize, pair: Advance, kind: &str) {
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let err = deck
        .slide_mut(index)
        .unwrap()
        .set_advance(pair)
        .unwrap_err();
    assert_eq!(err.kind(), kind, "{err:?}");
    assert!(err.cell().is_none());
    assert!(
        deck.to_bytes().unwrap() == input,
        "{err:?} changed package bytes"
    );
}

fn wrapper(children: &str) -> String {
    format!(
        r#"<m:AlternateContent xmlns:m="{MC}" xmlns:feature="urn:future">{children}</m:AlternateContent>"#
    )
}

fn choice(children: &str) -> String {
    format!(r#"<m:Choice Requires="feature">{children}</m:Choice>"#)
}

fn fallback(children: &str) -> String {
    format!("<m:Fallback>{children}</m:Fallback>")
}

fn element_count(text: &str, qname: QName) -> usize {
    fn count(node: &RawNode, qname: QName) -> usize {
        usize::from(node.is(qname))
            + node
                .elements()
                .map(|child| count(child, qname))
                .sum::<usize>()
    }
    count(XmlDocument::parse(text.as_bytes()).unwrap().root(), qname)
}

fn without_transition_openings(text: &str) -> (String, usize) {
    fn spans(node: &RawNode, output: &mut Vec<(usize, usize)>) {
        if node.is(TRANSITION) {
            let span = node.span().unwrap();
            output.push((span.start, span.open_end));
        }
        for child in node.elements() {
            spans(child, output);
        }
    }
    let mut positions = Vec::new();
    spans(
        XmlDocument::parse(text.as_bytes()).unwrap().root(),
        &mut positions,
    );
    let mut masked = text.to_owned();
    for &(start, end) in positions.iter().rev() {
        masked.replace_range(start..end, "<transition-opening>");
    }
    (masked, positions.len())
}

fn unchanged_other_parts(input: &[u8], output: &[u8], changed: &str) {
    use std::io::{Cursor, Read};

    let mut before = zip::ZipArchive::new(Cursor::new(input)).unwrap();
    let mut after = zip::ZipArchive::new(Cursor::new(output)).unwrap();
    assert_eq!(before.len(), after.len());
    for index in 0..before.len() {
        let mut old = before.by_index_raw(index).unwrap();
        let mut new = after.by_index_raw(index).unwrap();
        let name = old.name().unwrap().into_owned();
        assert_eq!(name, new.name().unwrap());
        if name == changed {
            continue;
        }
        assert_eq!(old.crc32(), new.crc32(), "{name}");
        assert_eq!(old.compression(), new.compression(), "{name}");
        let mut previous = Vec::new();
        let mut current = Vec::new();
        old.read_to_end(&mut previous).unwrap();
        new.read_to_end(&mut current).unwrap();
        assert!(previous == current, "{name} changed");
    }
}

#[test]
fn fixtures_keep_effects_and_other_parts() {
    for (name, index, part, count) in [
        ("project/powerpoint-legacy-deck-comment.pptx", 0, SLIDE1, 1),
        ("poi/bug68703.pptx", 0, SLIDE1, 2),
        ("libreoffice/airplane-transition.pptx", 0, SLIDE2, 2),
        ("open-xml-sdk/animation.pptx", 1, SLIDE2, 2),
    ] {
        let input = fixture(name);
        let next = Advance {
            after_ms: Some(450),
            ..TIMER
        };
        let output = edit(&input, index, next);
        unchanged_other_parts(&input, &output, part);
        let before = xml(&input, part);
        let after = xml(&output, part);
        assert_eq!(
            without_transition_openings(&before),
            without_transition_openings(&after)
        );
        assert_eq!(after.matches("advTm=\"450\"").count(), count);
        assert_eq!(after.matches("advClick=\"0\"").count(), count);
        let mut deck = Presentation::from_bytes(output.clone()).unwrap();
        let read = deck.deck().unwrap();
        let slide = read.slide(index).unwrap();
        let branches = slide.transition_branches();
        assert_eq!(branches.len(), count);
        assert!(
            branches
                .iter()
                .all(|branch| !branch.advance_on_click && branch.advance_after_ms == Some(450))
        );
        assert_eq!(edit(&output, index, next), output);
    }
}

#[test]
fn lexical_changes_are_per_attribute() {
    let carrier = "<p:transition  advClick='true' advTm='001250' spd='slow'><p:sndAc/><!--x--></p:transition>";
    let input = own(carrier);
    let original = xml(&input, SLIDE1);
    assert_eq!(
        edit(
            &input,
            0,
            Advance {
                on_click: true,
                ..TIMER
            }
        ),
        input
    );
    let click_changed = edit(&input, 0, TIMER);
    assert_eq!(
        xml(&click_changed, SLIDE1),
        original.replace("  advClick='true'", r#" advClick="0""#)
    );
    let timer_changed = edit(
        &input,
        0,
        Advance {
            on_click: true,
            after_ms: Some(0),
        },
    );
    assert_eq!(
        xml(&timer_changed, SLIDE1),
        original.replace("advTm='001250'", r#"advTm="0""#)
    );
    let cleared = edit(&click_changed, 0, DEFAULT);
    let cleared_xml = xml(&cleared, SLIDE1);
    assert!(!cleared_xml.contains("advClick"));
    assert!(!cleared_xml.contains("advTm"));
    assert!(cleared_xml.contains("<p:sndAc/><!--x--></p:transition>"));
}

#[test]
fn all_choices_and_fallback_are_updated() {
    let first = choice("<p:transition advClick='1'/>");
    let second = r#"<m:Choice xmlns:local="urn:other" Requires="feature local"><p:transition advClick="true"/></m:Choice>"#;
    let fallback = fallback("<!--before--><p:transition/><?probe keep?>");
    let input = own(&wrapper(&format!("{first}{second}{fallback}")));
    let output = edit(&input, 0, TIMER);
    let before = xml(&input, SLIDE1);
    let after = xml(&output, SLIDE1);
    assert_eq!(
        without_transition_openings(&before),
        without_transition_openings(&after)
    );
    assert_eq!(after.matches("advTm=\"1250\"").count(), 3);
    assert_eq!(edit(&output, 0, TIMER), output);
}

#[test]
fn inserts_at_ranked_slot_only_when_needed() {
    let input = Package::from_bytes(animation())
        .unwrap()
        .to_bytes()
        .unwrap();
    assert!(
        edit(&input, 0, DEFAULT) == input,
        "default must not edit the package"
    );
    let input = patch(input, SLIDE1, |text| {
        text.replace("</p:sld>", "<p:extLst/></p:sld>")
    });
    let output = edit(&input, 0, TIMER);
    let before = xml(&input, SLIDE1);
    let after = xml(&output, SLIDE1);
    let position = after.find("<p:transition").unwrap();
    assert!(after.find("<p:clrMapOvr").unwrap() < position);
    assert!(position < after.find("<p:timing").unwrap());
    assert!(position < after.rfind("<p:extLst").unwrap());
    assert_eq!(element_count(&after, TRANSITION), 1);
    let inserted = r#"<p:transition advClick="0" advTm="1250"/>"#;
    assert!(after.contains(inserted), "{after}");
    assert_eq!(after.replacen(inserted, "", 1), before);
    unchanged_other_parts(&input, &output, SLIDE1);
}

#[test]
fn rejects_malformed_triggers_and_out_of_range_requests_byte_identically() {
    for token in [
        "",
        " 1250",
        "+1250",
        "-0",
        "1250 ",
        "4294967296",
        "１２５０",
    ] {
        reject(
            own(&format!(r#"<p:transition advTm="{token}"/>"#)),
            0,
            TIMER,
            "UnsupportedContent",
        );
    }
    for token in ["", " 0", "TRUE", "+1", "yes"] {
        reject(
            own(&format!(r#"<p:transition advClick="{token}"/>"#)),
            0,
            TIMER,
            "UnsupportedContent",
        );
    }
    let input = own(r#"<p:transition advTm="4294967295"/>"#);
    let max = Advance {
        after_ms: Some(2_147_483_646),
        ..DEFAULT
    };
    assert!(xml(&edit(&input, 0, max), SLIDE1).contains(r#"advTm="2147483646""#));
    reject(
        input,
        0,
        Advance {
            after_ms: Some(2_147_483_647),
            ..DEFAULT
        },
        "ValueOutOfRange",
    );
}

#[test]
fn rejects_ambiguous_and_incomplete_carriers_before_noop_or_edit() {
    let transition = "<p:transition/>";
    let selected = choice(transition);
    let fallback = fallback(transition);
    let complete = wrapper(&format!("{selected}{fallback}"));
    let malformed = [
        format!("{transition}{transition}"),
        format!("{transition}{complete}"),
        format!("{complete}{complete}"),
        wrapper(&selected),
        wrapper(&format!("{fallback}{selected}")),
        wrapper(&format!("{selected}{fallback}{fallback}")),
        wrapper(&format!("{selected}<m:Fallback/>")),
        wrapper(&format!(
            "{selected}<m:Fallback>junk{transition}</m:Fallback>"
        )),
        wrapper(&format!(
            "{selected}<m:Fallback>{transition}<p:timing/></m:Fallback>"
        )),
        wrapper(&format!(
            r#"<m:Choice Requires="feature missing">{transition}</m:Choice>{fallback}"#
        )),
        wrapper(&format!(
            r#"<m:Choice Requires=" ">{transition}</m:Choice>{fallback}"#
        )),
        wrapper(&format!("{selected}<m:Fallback>{complete}</m:Fallback>")),
        wrapper(&format!(
            "{selected}<m:Fallback><p:timing>{transition}</p:timing></m:Fallback>"
        )),
        wrapper(&format!(
            r#"{selected}<m:Fallback><p:transition advTm="0"/></m:Fallback>"#
        )),
        wrapper(&format!(
            r#"{selected}<m:Fallback><p:transition advTm="+1250"/></m:Fallback>"#
        )),
    ];
    for content in malformed {
        let input = own(&content);
        for request in [TIMER, DEFAULT] {
            reject(input.clone(), 0, request, "UnsupportedContent");
        }
    }
}

#[test]
fn rejects_unproven_ancestors_for_both_requests() {
    let reject_both = |input: Vec<u8>| {
        reject(input.clone(), 0, TIMER, "UnsupportedContent");
        reject(input, 0, DEFAULT, "UnsupportedContent");
    };
    for (part, root) in [(LAYOUT, "sldLayout"), (MASTER, "sldMaster")] {
        let end = format!("</p:{root}>");
        let wrapped = wrapper(&choice("<p:transition/>"));
        let malformed = wrapper("<m:Fallback/>");
        for element in ["<p:transition/>", &wrapped, &malformed] {
            reject_both(patch(animation(), part, |text| {
                text.replace(&end, &format!("{element}{end}"))
            }));
        }
        reject_both(patch(animation(), part, |text| {
            text.replace(&format!("p:{root}"), "p:unexpectedRoot")
        }));
        reject_both(patch(animation(), part, |_| "<unclosed".into()));
    }

    for (part, expected, target) in [
        (
            SLIDE_RELS,
            "slideLayout",
            "../slideLayouts/slideLayout1.xml",
        ),
        (
            LAYOUT_RELS,
            "slideMaster",
            "../slideMasters/slideMaster1.xml",
        ),
    ] {
        let relationship = format!(
            r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{expected}" Target="{target}"/>"#
        );
        let duplicate = relationship.replace("rId1", "rId42");
        for replacement in [
            String::new(),
            format!("{relationship}{duplicate}"),
            relationship.replace(target, "../missing.xml"),
            relationship.replace("/>", r#" TargetMode="External"/>"#),
            relationship.replace("/>", r#" TargetMode="not-internal"/>"#),
        ] {
            reject_both(patch(animation(), part, |text| {
                assert!(text.contains(&relationship));
                text.replace(&relationship, &replacement)
            }));
        }
    }

    reject_both(patch(animation(), LAYOUT_RELS, |_| "<unclosed".into()));
}

#[test]
fn core_insertion_error_leaves_bytes_unchanged() {
    let input = own(&wrapper("<m:Fallback/>"));
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let result = deck.slide_mut(0).unwrap().set_advance(TIMER);
    assert_matches!(
        result,
        Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_)))
    );
    assert!(deck.to_bytes().unwrap() == input);
}

/// ADR-0026 corpus verification. Supply a path list of the ADR-0019 pinned
/// inputs in PPTX_ADVANCE_CORPUS. Committed fixtures are also included.
#[test]
#[ignore = "requires the pinned PPTX corpora in PPTX_ADVANCE_CORPUS"]
fn pinned_corpus_advance() {
    use sha2::{Digest, Sha256};
    use std::collections::{BTreeMap, HashSet};
    use std::path::{Path, PathBuf};

    fn collect(path: &Path, output: &mut Vec<PathBuf>) {
        for item in std::fs::read_dir(path).unwrap() {
            let item = item.unwrap();
            let kind = item.file_type().unwrap();
            if kind.is_dir() {
                collect(&item.path(), output);
            } else if kind.is_file() && item.path().extension().is_some_and(|s| s == "pptx") {
                output.push(item.path());
            }
        }
    }

    let roots = std::env::var_os("PPTX_ADVANCE_CORPUS").expect("set PPTX_ADVANCE_CORPUS");
    let mut paths = Vec::new();
    for path in std::env::split_paths(&roots) {
        collect(&path, &mut paths);
    }
    collect(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/fixtures/pptx"),
        &mut paths,
    );
    paths.sort();
    let mut seen = HashSet::new();
    let (mut readable, mut slides, mut changed, mut refused) = (0, 0, 0, 0);
    let mut outcomes = BTreeMap::new();
    for path in paths {
        let input = std::fs::read(&path).unwrap();
        if !seen.insert(Sha256::digest(&input)) {
            continue;
        }
        let Ok(pres) = Presentation::from_bytes(input.clone()) else {
            continue;
        };
        readable += 1;
        let baseline = pres.to_bytes().unwrap();
        for index in 0..pres.slide_count() {
            let mut edited = Presentation::from_bytes(baseline.clone()).unwrap();
            let Ok(mut slide) = edited.slide_mut(index) else {
                continue;
            };
            slides += 1;
            let name = slide.info().part_name.clone();
            let result = slide.set_advance(TIMER);
            let output = edited.to_bytes().unwrap();
            match result {
                Ok(()) => {
                    changed += usize::from(output != baseline);
                    let mut reopened = Presentation::from_bytes(output.clone()).unwrap();
                    let deck = reopened.deck().unwrap();
                    let branches = deck.slide(index).unwrap().transition_branches();
                    assert!(!branches.is_empty(), "{} slide {index}", path.display());
                    assert!(
                        branches.iter().all(|branch| !branch.advance_on_click
                            && branch.advance_after_ms == Some(1250)),
                        "{} slide {index}",
                        path.display()
                    );
                    if output != baseline {
                        unchanged_other_parts(&baseline, &output, &name);
                        let before = xml(&baseline, &name);
                        let after = xml(&output, &name);
                        let (before_masked, carriers) = without_transition_openings(&before);
                        let (after_masked, _) = without_transition_openings(&after);
                        if carriers == 0 {
                            assert_eq!(after_masked.replace("<transition-opening>", ""), before);
                        } else {
                            assert_eq!(after_masked, before_masked);
                        }
                    }
                }
                Err(error) => {
                    refused += 1;
                    assert!(
                        output == baseline,
                        "{} slide {index}: {error:?}",
                        path.display()
                    );
                    assert_matches!(
                        error,
                        Error::UnsupportedContent(_)
                            | Error::Core(
                                ooxml_core::Error::UnresolvedSibling(_)
                                    | ooxml_core::Error::AlreadyPresent(_)
                            )
                    );
                    *outcomes.entry(error.to_string()).or_insert(0) += 1;
                }
            }
        }
    }
    assert!(readable > 0 && changed > 0);
    eprintln!(
        "advance sweep: {} distinct files, {readable} readable decks, {slides} editable slides, {changed} changed, {refused} refusals: {outcomes:?}",
        seen.len()
    );
}
