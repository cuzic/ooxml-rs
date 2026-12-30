// Imports of the library module these tests used to sit in (unused ones are removed by cargo fix).
use std::collections::{BTreeMap, HashMap, HashSet};
use ooxml_core::{QName, RawItem, RawNode};
use crate::cell_state::{FormulaState, RichRun, StringState};
use crate::formula::translate::translate;
use crate::error::Result;
use crate::reference::CellIndex;
use crate::workbook::{REL_SHARED_STRINGS, Workbook};

use crate::lib_journal::state::*;

fn node(xml: &str) -> RawNode {
    ooxml_core::XmlDocument::parse(xml.as_bytes())
        .unwrap()
        .root()
        .clone()
}

#[test]
fn tree_ignores_attribute_order_and_inter_element_whitespace() {
    let a = tree(&node(r#"<si a="1" b="2"> <r><t>x</t></r> </si>"#));
    let b = tree(&node(r#"<si b="2" a="1"><r><t>x</t></r></si>"#));
    assert_eq!(a, b);
    assert_ne!(a, tree(&node(r#"<si b="2" a="1"><r><t>y</t></r></si>"#)));
    // whitespace-only text is data when it is the content
    assert_ne!(tree(&node("<t> </t>")), tree(&node("<t></t>")));
}

fn state(c: &str) -> CellState {
    let mut wb = crate::workbook::Workbook::new().unwrap();
    let node = node(c);
    state_of(&mut wb, 0, CellIndex { row: 0, col: 0 }, Some(&node)).unwrap()
}

#[test]
fn cm_is_part_of_a_formula_state() {
    let a = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1" cm="1"><f t="array" ref="A1">1+1</f><v>2</v></c>"#);
    let b = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1"><f t="array" ref="A1">1+1</f><v>2</v></c>"#);
    assert_ne!(a, b);
    // value equality of booleans, the cache is not compared
    let c = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1"><f ca="true">1+1</f><v>2</v></c>"#);
    let d = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1"><f ca="1">1+1</f><v>3</v></c>"#);
    assert_eq!(c, d);
    assert_ne!(c, state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1"><f>1+1</f></c>"#));
}

#[test]
fn a_string_state_is_its_text_runs_and_kind() {
    let plain = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1" t="inlineStr"><is><t>ab</t></is></c>"#);
    let rich = state(r#"<c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="A1" t="inlineStr"><is><r><t>a</t></r><r><t>b</t></r></is></c>"#);
    assert_ne!(plain, rich, "runs");
    let Content::Str { text, .. } = &rich.ts_content() else {
        panic!("{rich:?}")
    };
    assert_eq!(text, "ab");
}

#[test]
fn calc_xfs_resolve_equivalent_styles_with_different_component_indices() {
    let doc = style_document(r#"<fonts><font><b/></font><font><b/></font><font><i/></font></fonts><cellXfs><xf fontId="0"/><xf fontId="1"/><xf fontId="2"/></cellXfs>"#);
    let [a, b, c, missing] = classify(doc.root(), [0, 1, 2, 3]);
    assert!(a.is_some());
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert!(missing.is_none());
}

#[test]
fn calc_xfs_resolve_number_format_codes_and_named_styles() {
    let doc = style_document(r#"<numFmts><numFmt numFmtId="164" formatCode="0.0"/><numFmt numFmtId="165" formatCode="0.0"/></numFmts><cellStyleXfs><xf/><xf/></cellStyleXfs><cellXfs><xf numFmtId="164"/><xf numFmtId="165"/><xf numFmtId="165" xfId="1"/></cellXfs><cellStyles><cellStyle xfId="0" name="One"/><cellStyle xfId="1" name="Two"/></cellStyles>"#);
    let [a, b, c] = classify(doc.root(), [0, 1, 2]);
    assert!(a.is_some());
    assert_eq!(a, b);
    assert_ne!(b, c);
}

#[test]
fn calc_xfs_do_not_equate_unresolved_references() {
    for xml in [
        "",
        r#"<cellXfs><xf fontId="1"/></cellXfs>"#,
        r#"<cellXfs><xf xfId="1"/></cellXfs>"#,
        r#"<cellXfs><xf fontId="bad"/></cellXfs>"#,
        r#"<cellXfs><xf numFmtId="164"/></cellXfs>"#,
        r#"<cellXfs><xf/><mc:AlternateContent/></cellXfs>"#,
    ] {
        let doc = style_document(xml);
        assert_eq!(classify(doc.root(), [0]), [None], "{xml}");
    }
}

fn classify<const N: usize>(root: &RawNode, indices: [u32; N]) -> [Option<usize>; N] {
    let lookup = StyleLookup::new(root);
    let mut cache = StyleComparison::default();
    indices.map(|index| cache.class(lookup.as_ref(), index))
}

#[test]
fn style_comparison_drops_old_resolutions_when_fonts_appear() {
    use crate::journal::fixtures::{custom_styles, package};

    let mut styles = custom_styles(false).replace("fontId=\"1\"", "fontId=\"0\"");
    let font_start = styles.find("<fonts").unwrap();
    let font_end = styles.find("</fonts>").unwrap() + "</fonts>".len();
    styles.replace_range(font_start..font_end, "");
    let mut workbook = Workbook::from_bytes(package(
        &[("Sheet1", r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#.into())],
        &[],
        None,
        &styles,
    )).unwrap();
    let compare = |cache: &mut StyleComparison, workbook: &Workbook| {
        let mut seeds = Vec::new();
        cache.append_changed_seeds(
            workbook,
            vec![StyleSeedCandidate::ts_new((0, CellIndex { row: 0, col: 0 }, 1), Some(0), Some(1))],
            &mut seeds,
        );
        seeds
    };

    let mut cache = StyleComparison::default();
    assert_eq!(compare(&mut cache, &workbook).len(), 1);
    assert_eq!(cache.ts_classes().len(), 2);
    assert!(cache.ts_classes().keys().all(|xf| xf.ts_cell().ts_components()[0].is_none()));
    let font = crate::Font { name: "New benchmark font".into(), ..crate::Font::default() };
    workbook.worksheet().unwrap().cell_mut(0, 0).unwrap().set_font(&font).unwrap();
    let mut uncached = StyleComparison::default();
    assert_eq!(compare(&mut cache, &workbook), compare(&mut uncached, &workbook));
    assert!(cache.ts_classes().keys().all(|xf| xf.ts_cell().ts_components()[0].is_some()));
    assert!(cache.ts_classes() == uncached.ts_classes());
}

fn style_journal_fixture() -> Vec<u8> {
    use crate::journal::fixtures::{custom_styles, package};
    let sheet = r#"<sheetData><row r="1"><c r="A1" s="1"><v>1</v></c><c r="B1"><f>CELL("color",A1)</f><v>0</v></c><c r="C1"><v>3</v></c></row><row r="2"><c r="A2"><v>2</v></c></row></sheetData>"#;
    package(
        &[("Sheet1", sheet.into()), ("Other", "<sheetData/>".into())],
        &[],
        None,
        &custom_styles(true),
    )
}

#[test]
fn style_comparison_refreshes_after_registry_growth_and_sheet_rebuild() {
    use crate::lib_journal::Journal;
    use crate::lib_journal::op::{Api, BarrierCall, CellCall, OpInput, OpKind, SheetCall};
    use crate::journal::fixtures::{custom_styles, package};
    use crate::journal::{at, c1, red};

    let ren = |name: &str, new_name: &str| OpInput::ts_new(0, OpKind::Sheet(SheetCall::Rename { name: name.into(), new_name: new_name.into() }));

    let mut styles = custom_styles(true).replace(
        r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/>"#,
        r#"<xf numFmtId="0" fontId="1" fillId="1" borderId="0" xfId="0" applyFont="1"/>"#,
    );
    let fills_start = styles.find("<fills").unwrap();
    let fills_end = styles.find("</fills>").unwrap() + "</fills>".len();
    styles.replace_range(fills_start..fills_end, "");
    let fixture = package(
        &[
            ("Sheet1", r#"<sheetData><row r="1"><c r="A1" s="1"><v>1</v></c><c r="B1"><f>CELL("format",A1)</f><v>0</v></c><c r="C1"><v>3</v></c></row></sheetData>"#.into()),
            ("Other", "<sheetData/>".into()),
        ],
        &[],
        None,
        &styles,
    );

    let boundaries = [
        ren("First", "Second"),
        OpInput::ts_new(1, OpKind::Barrier {
            range: None, call: BarrierCall::SetSheetState(crate::SheetState::Hidden),
        }),
    ];
    // A structural op either deactivates the styles registry (the hook) or
    // keeps it across the rebuild (ADR-0024, PR #554); the cache must
    // refresh either way.
    for drops in [true, false] {
        crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(drops));
        for boundary in boundaries.clone() {
            let mut journal = Journal::open(fixture.clone()).unwrap();
            journal.append(Api::Native, c1("A1", CellCall::StyleIndex(4))).unwrap();
            journal.append(Api::Native, ren("Other", "First")).unwrap();
            assert_eq!(journal.shadow().cached_style_growth_mark().is_none(), drops);
            let touches_a1 = |j: &mut Journal| j.calc_inputs().unwrap().ts_style_seeds().iter()
                .any(|&(sheet, cell, _)| sheet == 0 && cell == at("A1"));
            assert!(touches_a1(&mut journal));
            journal.append(Api::Native, c1("C1", CellCall::Fill(red()))).unwrap();
            assert!(journal.shadow().cached_style_growth_mark().is_some());
            journal.append(Api::Native, boundary).unwrap();
            assert_eq!(journal.shadow().cached_style_growth_mark().is_none(), drops);

            let cached = touches_a1(&mut journal);
            journal.ts_style_comparison_mut().reset();
            let uncached = touches_a1(&mut journal);
            assert!(!uncached, "style registry filled the formerly absent reserved fill (drops {drops})");
            assert!(!cached, "the carried style change no longer needs to seed A1 (drops {drops})");
        }
    }
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(false));
}

#[test]
fn style_comparison_reports_earlier_lookup_error_before_content_error() {
    use crate::lib_journal::Journal;
    use crate::lib_journal::op::{Api, CellCall};
    use crate::journal::{c1, num};

    let mut journal = Journal::open(style_journal_fixture()).unwrap();
    journal.append(Api::Native, c1("A1", CellCall::StyleIndex(4))).unwrap();
    journal.append(Api::Native, num("A2", 5.0)).unwrap();

    // Inject distinct failures after the successful writes, which
    // normally preflight every cell they would make a seed.
    let shadow = journal.shadow_mut();
    let part = shadow.ts_sheets()[0].ts_part().clone().unwrap();
    let xml = concat!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" "#,
        r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">"#,
        r#"<sheetData><row r="1"><c r="A1"><mc:AlternateContent><mc:Fallback/></mc:AlternateContent></c></row>"#,
        r#"<row r="2"><mc:AlternateContent><mc:Fallback/></mc:AlternateContent><c r="A2"/></row></sheetData>"#,
        r#"</worksheet>"#,
    );
    *shadow.ts_pkg_mut().xml_part_mut(&part).unwrap() = ooxml_core::XmlDocument::parse(xml.as_bytes()).unwrap();
    shadow.ts_indexes_mut().clear();
    std::assert_matches!(
        journal.calc_inputs(),
        Err(crate::Error::Core(ooxml_core::Error::UnresolvedSibling(name)))
            if name == QName::new("http://schemas.openxmlformats.org/spreadsheetml/2006/main", "c")
    );
}

#[test]
fn style_comparison_reuses_equivalence_and_rebuilds_with_the_shadow() {
    use crate::lib_journal::Journal;
    use crate::lib_journal::op::{Api, CellCall};
    use crate::journal::{c1, num};

    let fixture = style_journal_fixture();
    let mut journal = Journal::open(fixture.clone()).unwrap();
    journal.append(Api::Native, c1("A1", CellCall::StyleIndex(4))).unwrap();
    assert!(journal.calc_inputs().unwrap().ts_style_seeds().is_empty());
    assert_eq!(journal.ts_style_comparison().ts_by_index().len(), 2);
    let cached = journal.ts_style_comparison().ts_by_index().clone();
    let resolutions = journal.ts_style_comparison().ts_resolutions();
    journal.append(Api::Native, num("C1", 5.0)).unwrap();
    assert!(journal.calc_inputs().unwrap().ts_style_seeds().is_empty());
    assert_eq!(*journal.ts_style_comparison().ts_by_index(), cached);
    assert_eq!(journal.ts_style_comparison().ts_resolutions(), resolutions);
    journal.rebuild().unwrap();
    assert!(journal.ts_style_comparison().ts_by_index().is_empty());
    assert!(journal.calc_inputs().unwrap().ts_style_seeds().is_empty());
}

#[test]
fn style_comparison_retains_chart_prefixes_and_resets_after_r4() {
    use crate::lib_journal::Journal;
    use crate::lib_journal::op::{Api, CellCall, OpInput, OpKind, SheetCall};
    use crate::journal::c1;

    let font = crate::Font { name: "Following font".into(), ..crate::Font::default() };
    let chart = crate::Chart::new(crate::ChartType::Column)
        .series(crate::Series::values("Sheet1!$B$1:$B$1"));
    let operations = [
        c1("A1", CellCall::StyleIndex(4)),
        OpInput::ts_new(0, OpKind::Sheet(SheetCall::AddChart {
            name: "Plot".into(), chart: Box::new(chart), position: 2,
        })),
        c1("A2", CellCall::Font(font)),
    ];
    let fixture = style_journal_fixture();
    let mut journal = Journal::open(fixture.clone()).unwrap();
    let mut reference = Journal::open(fixture).unwrap();
    for input in operations {
        reference.ts_style_comparison_mut().reset();
        reference.append(Api::Native, input.clone()).unwrap();
        journal.append(Api::Native, input).unwrap();
    }
    assert_eq!(
        journal.calc_inputs().unwrap().ts_style_seeds(),
        reference.calc_inputs().unwrap().ts_style_seeds(),
    );
    journal.rebuild().unwrap();
    assert_eq!(journal.shadow().to_bytes().unwrap(), reference.shadow().to_bytes().unwrap());

    // A failed save rebuilds the accepted prefix (including AddChart)
    // and must clear even the cache filled during that recovery.
    #[cfg(feature = "fault-injection")]
    {
        use crate::lib_journal::JournalError;
        use crate::lib_journal::commit::SaveStep;

        *journal.ts_save_fault_mut() = Some((SaveStep::Compact, false));
        std::assert_matches!(journal.save(), Err(JournalError::Internal { .. }));
        assert_eq!(journal.shadow().to_bytes().unwrap(), reference.shadow().to_bytes().unwrap());
        assert!(journal.ts_style_comparison().ts_by_index().is_empty());
    }

    reference.ts_style_comparison_mut().reset();
    assert_eq!(journal.save().unwrap(), reference.save().unwrap());
    assert!(journal.ts_style_comparison().ts_by_index().is_empty());
}

/// With the registries kept across a structural rebuild (PR #554) and across
/// a Rebase save (C6), R3's cached comparison must answer as a cold one
/// does. The reference resets the cache before every read.
#[test]
fn style_comparison_matches_cold_answers_across_kept_registries_and_rebase_save() {
    use crate::lib_journal::ids::{Axis, StepKind};
    use crate::lib_journal::op::{Api, CellCall, OpInput, OpKind, SheetCall};
    use crate::journal::c1;
    use crate::lib_journal::Journal;

    let font = |name: &str| crate::Font { name: name.into(), ..crate::Font::default() };
    let rows = OpInput::ts_new(0, OpKind::Structural { axis: Axis::Row, kind: StepKind::Insert, at: 5, count: 1 });
    let fixture = style_journal_fixture();
    let mut journal = Journal::open(fixture.clone()).unwrap();
    let mut reference = Journal::open(fixture).unwrap();
    let seeds = |j: &mut Journal, cold: bool| {
        if cold {
            j.ts_style_comparison_mut().reset();
        }
        j.calc_inputs().unwrap().ts_style_seeds().clone()
    };
    let both = |journal: &mut Journal, reference: &mut Journal, input: OpInput| {
        journal.append(Api::Native, input.clone()).unwrap();
        reference.append(Api::Native, input).unwrap();
        assert_eq!(seeds(journal, false), seeds(reference, true));
    };

    both(&mut journal, &mut reference, c1("A1", CellCall::StyleIndex(4)));
    assert!(!journal.ts_style_comparison().ts_by_index().is_empty(), "the cache is filled");
    let revision = journal.shadow().ts_style_registry_revision();
    let add = OpInput::ts_new(0, OpKind::Sheet(SheetCall::Add { name: "Sx".into(), position: 2, id: None }));
    for structural in [add, rows] {
        both(&mut journal, &mut reference, structural);
        assert!(journal.shadow().cached_style_growth_mark().is_some(), "the structural op kept the registry");
        both(&mut journal, &mut reference, c1("A2", CellCall::Font(font("Grown"))));
    }
    assert!(journal.shadow().ts_style_registry_revision() != revision);

    // a save that renumbers fonts (same counts), then more style writes:
    // every pair of target indices, so a comparison cached from the old
    // numbering cannot match the cold answer by luck
    let mut differing = 0;
    for first in 0..7 {
        for second in 0..7 {
            let fixture = style_journal_fixture();
            let mut journal = Journal::open(fixture.clone()).unwrap();
            let mut reference = Journal::open(fixture).unwrap();
            both(&mut journal, &mut reference, c1("A2", CellCall::Font(font("Earlier"))));
            both(&mut journal, &mut reference, c1("A1", CellCall::Font(font("Later"))));
            both(&mut journal, &mut reference, c1("C1", CellCall::StyleIndex(4)));
            assert_eq!(journal.save().unwrap(), reference.save().unwrap());
            both(&mut journal, &mut reference, c1("A1", CellCall::StyleIndex(first)));
            both(&mut journal, &mut reference, c1("A2", CellCall::StyleIndex(second)));
            differing += usize::from(!seeds(&mut journal, false).is_empty());
            assert_eq!(journal.save().unwrap(), reference.save().unwrap());
        }
    }
    assert!(differing > 0);
}

/// Review round 8 (m1): a Rebase save that renumbers styles at equal counts
/// changes neither the registry revision nor the growth mark, so only the
/// reset at the end of `save()` keeps R3's cached comparison from going
/// stale. The output of the second session must equal a reopened Journal's.
#[test]
fn save_exit_reset_keeps_r3_style_comparison_fresh_after_same_count_renumbering() {
    use crate::lib_journal::op::{Api, CellCall};
    use crate::journal::c1;
    use std::io::Read;
    use crate::journal::fixtures::package;
    use crate::lib_journal::Journal;

    // Two fonts that equal the canonical form of `Font { name, .. }` as
    // trees but differ from it as bytes (the whitespace), so the registry
    // appends fresh fonts for the writes below and R4 renumbers them.
    let spaced = |name: &str| format!(
        r#"<font> <sz val="11"/><color theme="1"/><name val="{name}"/><family val="2"/><scheme val="minor"/> </font>"#
    );
    let calibri = r#"<font><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>"#;
    let styles = format!(
        r#"<fonts count="3">{calibri}{}{}</fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="0" fontId="2" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles><dxfs count="0"/>"#,
        spaced("Probe"), spaced("Other"),
    );
    let sheet = r#"<sheetData><row r="1"><c r="A1" s="2"><v>1</v></c><c r="B1"><f>CELL("color",E1)</f><v>0</v></c><c r="D1" s="1"><v>4</v></c><c r="E1" s="1"><v>5</v></c></row></sheetData>"#;
    let fixture = package(&[("Sheet1", sheet.into())], &[], None, &styles);
    let font = |name: &str| crate::Font { name: name.into(), ..crate::Font::default() };

    let mut warm = Journal::open(fixture).unwrap();
    warm.append(Api::Native, c1("D1", CellCall::Font(font("Probe")))).unwrap();
    warm.append(Api::Native, c1("A1", CellCall::Font(font("Other")))).unwrap();
    let first = warm.save().unwrap();
    let revision = warm.shadow().ts_style_registry_revision();

    // Reopening the first output gives the cold answer for the same edit.
    let mut cold = Journal::open(first).unwrap();
    let edit = c1("E1", CellCall::StyleIndex(3));
    warm.append(Api::Native, edit.clone()).unwrap();
    cold.append(Api::Native, edit).unwrap();
    assert_eq!(warm.shadow().ts_style_registry_revision(), revision, "no rebuild between the sessions");
    let warm_out = warm.save().unwrap();
    let cold_out = cold.save().unwrap();

    let text = |name: &str| {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&warm_out)).unwrap();
        let mut body = String::new();
        z.by_name(name).unwrap().read_to_string(&mut body).unwrap();
        body
    };
    let sheet = text("xl/worksheets/sheet1.xml");
    assert!(!sheet.contains(r#"<c r="B1"><f>CELL("color",E1)</f><v>"#), "B1 cache dropped: {sheet}");
    assert!(text("xl/workbook.xml").contains("fullCalcOnLoad"), "the flag");
    assert_eq!(warm_out, cold_out);
}

#[test]
fn style_comparison_reset_covers_same_count_r4_remap() {
    use crate::lib_journal::Journal;
    use crate::lib_journal::op::{Api, CellCall};
    use crate::journal::c1;

    let mut journal = Journal::open(style_journal_fixture()).unwrap();
    for (address, name) in [("A2", "Earlier font"), ("A1", "Later font")] {
        let font = crate::Font { name: name.into(), ..crate::Font::default() };
        journal.append(Api::Native, c1(address, CellCall::Font(font))).unwrap();
    }
    assert_eq!(journal.calc_inputs().unwrap().ts_style_seeds().len(), 2);
    assert!(!journal.ts_style_comparison().ts_different_pairs().is_empty());
    let prior_growth = journal.shadow().cached_style_growth_mark().unwrap();
    let a1_before = journal.shadow_mut().worksheet().unwrap().effective_cell_style_index(0, 0).unwrap();
    // The rebase keeps the compacted document, so the shadow alone is not
    // what invalidates comparisons when R4 reuses the existing counts.
    journal.save().unwrap();
    let a1_after = journal.shadow_mut().worksheet().unwrap().effective_cell_style_index(0, 0).unwrap();
    assert_ne!(a1_before, a1_after);
    assert_eq!(journal.shadow().cached_style_growth_mark(), Some(prior_growth));
    assert!(journal.ts_style_comparison().ts_by_index().is_empty());
    assert!(journal.ts_style_comparison().ts_different_pairs().is_empty());
}

#[test]
fn component_prefilter_leaves_attribute_order_and_text_to_resolved_equality() {
    let first = node(r#"<font a="1" b="2"><name val="A"/>x</font>"#);
    let reordered = node(r#"<font b="2" a="1"><name val="A"/>x</font>"#);
    let different_text = node(r#"<font a="1" b="2"><name val="A"/>y</font>"#);
    let different_element = node(r#"<font a="1" b="2"><name val="B"/>x</font>"#);
    assert!(!component_elements_differ(&first, &reordered));
    assert!(!component_elements_differ(&first, &different_text));
    assert_eq!(tree(&first), tree(&reordered));
    assert_ne!(tree(&first), tree(&different_text));
    assert!(component_elements_differ(&first, &different_element));
}

#[test]
fn style_comparison_fast_path_preserves_equal_duplicate_components() {
    use crate::journal::fixtures::package;

    let styles = concat!(
        r#"<fonts count="3"><font><name val="A"/></font><font><name val="A"/></font><font><name val="B"/></font></fonts>"#,
        r#"<cellXfs count="3"><xf fontId="0"/><xf fontId="1"/><xf fontId="2"/></cellXfs>"#,
    );
    let workbook = Workbook::from_bytes(package(
        &[("Sheet1", "<sheetData/>".into())],
        &[],
        None,
        styles,
    )).unwrap();
    let a = CellIndex { row: 0, col: 0 };
    let b = CellIndex { row: 1, col: 0 };
    let candidates = vec![
        StyleSeedCandidate::ts_new((0, a, 1), Some(0), Some(1)),
        StyleSeedCandidate::ts_new((0, b, 2), Some(0), Some(2)),
    ];
    let mut cache = StyleComparison::default();
    let mut seeds = Vec::new();
    cache.append_changed_seeds(&workbook, candidates, &mut seeds);
    assert_eq!(seeds, [(0, b, 2)]);
    assert_eq!(*cache.ts_different_pairs(), [(0, 2)].into());
}

fn style_document(content: &str) -> ooxml_core::XmlDocument {
    let xml = format!(
        r#"<styleSheet xmlns="{}" xmlns:mc="{}">{content}</styleSheet>"#,
        crate::SML_NS, ooxml_core::name::MC_NS,
    );
    ooxml_core::XmlDocument::parse(xml.as_bytes()).unwrap()
}
