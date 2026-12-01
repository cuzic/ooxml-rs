//! ADR-0014 §2's allowed changes per call, as data: shared by
//! `tests/allowed_diff.rs` and the Journal's oracle 4 (ADR-0024, §9.1).

use super::p4::{Allowed, Kind, Part, Val, sheet, sheet_rels, workbook};

pub const MERGE: &[Allowed] = &[sheet("mergeCells", Kind::Container), sheet("mergeCells/mergeCell", Kind::Create)];
pub const MERGE_CLEARING: &[Allowed] = &[
    sheet("mergeCells", Kind::Container),
    sheet("mergeCells/mergeCell", Kind::Create),
    // composed with ADR-0003 §7's allowed diff for each cleared cell
    sheet("sheetData", Kind::Cells),
    // Phase1's write path grows an understated dimension (ADR-0003 §7's T2
    // region); found by the corpus sweep (64508.xlsx)
    sheet("dimension", Kind::EditAttrs(&["ref"])),
    Allowed { part: Part::OtherSheetCells, path: "sheetData", kind: Kind::Cells, only: &[] },
    // ADR-0003 §7: calcPr is created, or gains fullCalcOnLoad; nothing else
    workbook("calcPr", Kind::Create),
    workbook("calcPr", Kind::EditAttrs(&["fullCalcOnLoad"])),
    Allowed { part: Part::CalcChainRemoval, path: "", kind: Kind::Subtree, only: &[] },
];
pub const UNMERGE: &[Allowed] = &[sheet("mergeCells", Kind::Container), sheet("mergeCells/mergeCell", Kind::Remove)];
pub const FILTER_DB: &[(&str, Val)] = &[("name", Val::Is("_xlnm._FilterDatabase")), ("localSheetId", Val::ThisSheet)];
pub const SET_AUTOFILTER: &[Allowed] = &[
    sheet("autoFilter", Kind::EditAttrs(&["ref"])),
    sheet("autoFilter", Kind::Create),
    workbook("definedNames", Kind::Container),
    // only this sheet's _xlnm._FilterDatabase
    workbook("definedNames/definedName", Kind::Create).only(FILTER_DB),
    workbook("definedNames/definedName", Kind::EditAttrs(&["hidden"])).only(FILTER_DB),
    workbook("definedNames/definedName", Kind::Content).only(FILTER_DB),
];
pub const REMOVE_AUTOFILTER: &[Allowed] = &[sheet("autoFilter", Kind::Remove), sheet("sheetPr", Kind::EditAttrs(&["filterMode"]))];
pub const PROTECT_SHEET: &[Allowed] = &[
    sheet("sheetProtection", Kind::Create),
    sheet(
        "sheetProtection",
        Kind::EditAttrs(&[
            "password", "algorithmName", "hashValue", "saltValue", "spinCount", "sheet", "objects", "scenarios", "formatCells",
            "formatColumns", "formatRows", "insertColumns", "insertRows", "insertHyperlinks", "deleteColumns", "deleteRows",
            "selectLockedCells", "sort", "autoFilter", "pivotTables", "selectUnlockedCells",
        ]),
    ),
];
pub const UNPROTECT_SHEET: &[Allowed] = &[sheet("sheetProtection", Kind::Remove)];

// ---- part 2 ----

pub const SET_HYPERLINK: &[Allowed] = &[
    sheet("hyperlinks", Kind::Create),
    sheet("hyperlinks/hyperlink", Kind::Create),
    sheet_rels("Relationship", Kind::Create),
    // with `opts.text`: the anchor cell's string write, composed with ADR-0003 §7
    sheet("sheetData", Kind::Cells),
    sheet("dimension", Kind::EditAttrs(&["ref"])),
    Allowed { part: Part::OtherSheetCells, path: "sheetData", kind: Kind::Cells, only: &[] },
    workbook("calcPr", Kind::Create),
    workbook("calcPr", Kind::EditAttrs(&["fullCalcOnLoad"])),
    Allowed { part: Part::CalcChainRemoval, path: "", kind: Kind::Subtree, only: &[] },
];
pub const REMOVE_HYPERLINK: &[Allowed] = &[sheet("hyperlinks", Kind::Remove), sheet("hyperlinks/hyperlink", Kind::Remove)];
pub const ADD_VALIDATION: &[Allowed] = &[
    sheet("dataValidations", Kind::Create),
    sheet("dataValidations", Kind::EditAttrs(&["count"])),
    sheet("dataValidations/dataValidation", Kind::Create),
];
pub const URI_DV: &[(&str, Val)] = &[("uri", Val::Is("{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}"))];
pub const URI_CF: &[(&str, Val)] = &[("uri", Val::Is("{78C0D931-6437-407d-A8EE-F0AAD7539E65}"))];
pub const REMOVE_VALIDATION: &[Allowed] = &[
    sheet("dataValidations", Kind::Remove),
    sheet("dataValidations", Kind::EditAttrs(&["count"])),
    sheet("dataValidations/dataValidation", Kind::Remove),
    sheet("extLst/ext", Kind::Remove).only(URI_DV),
    sheet("extLst/ext/dataValidations", Kind::EditAttrs(&["count"])),
    sheet("extLst/ext/dataValidations/dataValidation", Kind::Remove),
];
pub const ADD_CF: &[Allowed] = &[sheet("conditionalFormatting", Kind::Create)];
pub const ADD_CF_FIRST: &[Allowed] = &[
    sheet("conditionalFormatting", Kind::Create),
    sheet("conditionalFormatting/cfRule", Kind::EditAttrs(&["priority"])),
    sheet("extLst/ext/conditionalFormattings/conditionalFormatting/cfRule", Kind::EditAttrs(&["priority"])),
];
pub const REMOVE_CF: &[Allowed] = &[
    sheet("conditionalFormatting", Kind::Remove),
    sheet("conditionalFormatting/cfRule", Kind::Remove),
    sheet("extLst/ext", Kind::Remove).only(URI_CF),
    sheet("extLst/ext/conditionalFormattings", Kind::Remove),
    sheet("extLst/ext/conditionalFormattings/conditionalFormatting", Kind::Remove),
    sheet("extLst/ext/conditionalFormattings/conditionalFormatting/cfRule", Kind::Remove),
];
pub const VIEW0: &[(&str, Val)] = &[("workbookViewId", Val::Is("0"))];
pub const PANES: &[Allowed] = &[
    sheet("sheetViews", Kind::Create),
    sheet("sheetViews/sheetView", Kind::Create).only(VIEW0),
    sheet("sheetViews/sheetView/pane", Kind::Subtree),
    sheet("sheetViews/sheetView/selection", Kind::Subtree),
];
pub const VIEW_ATTRS: &[Allowed] = &[
    sheet("sheetViews", Kind::Create),
    sheet("sheetViews/sheetView", Kind::Create).only(VIEW0),
    sheet("sheetViews/sheetView", Kind::EditAttrs(&["zoomScale", "showGridLines", "rightToLeft"])).only(VIEW0),
];
pub const COLUMNS: &[Allowed] = &[
    sheet("cols", Kind::Create),
    sheet("cols/col", Kind::Create),
    sheet("cols/col", Kind::EditAttrs(&["min", "max", "width", "customWidth", "hidden", "outlineLevel"])),
    sheet("sheetFormatPr", Kind::Create),
    sheet("sheetFormatPr", Kind::EditAttrs(&["outlineLevelCol"])),
];
pub const ROWS_SETTERS: &[Allowed] = &[
    sheet("sheetData/row", Kind::Create),
    sheet("sheetData/row", Kind::EditAttrs(&["ht", "customHeight", "hidden", "outlineLevel"])),
    sheet("sheetFormatPr", Kind::Create),
    sheet("sheetFormatPr", Kind::EditAttrs(&["outlineLevelRow"])),
];
pub const PAGE_SETUP: &[Allowed] = &[
    sheet("pageSetup", Kind::Create),
    sheet("pageSetup", Kind::EditAttrs(&["paperSize", "scale", "fitToWidth", "fitToHeight", "orientation"])),
    sheet("sheetPr", Kind::Create),
    sheet("sheetPr/pageSetUpPr", Kind::Create),
    sheet("sheetPr/pageSetUpPr", Kind::EditAttrs(&["fitToPage"])),
];
pub const PRINT_PARTS: &[Allowed] = &[sheet("pageMargins", Kind::Subtree), sheet("printOptions", Kind::Subtree), sheet("headerFooter", Kind::Subtree)];
pub const BREAKS: &[Allowed] = &[
    sheet("rowBreaks", Kind::Create),
    sheet("rowBreaks", Kind::EditAttrs(&["count", "manualBreakCount"])),
    sheet("rowBreaks/brk", Kind::Create),
    sheet("colBreaks", Kind::Create),
    sheet("colBreaks", Kind::EditAttrs(&["count", "manualBreakCount"])),
    sheet("colBreaks/brk", Kind::Create),
];
pub const PROTECT_WORKBOOK: &[Allowed] = &[
    workbook("workbookProtection", Kind::Create),
    workbook(
        "workbookProtection",
        Kind::EditAttrs(&[
            "workbookPassword", "workbookPasswordCharacterSet", "workbookAlgorithmName", "workbookHashValue", "workbookSaltValue",
            "workbookSpinCount", "lockStructure", "lockWindows",
        ]),
    ),
];

