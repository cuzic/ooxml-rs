//! Typed keyed ops (ADR-0024 §4.1 part A, cells), their origins, the keys
//! they write (§4.2, §4.3) and the one sequential call that applies an op.

use super::ids::{Axis, ColId, Epoch, RowId, Run, SheetId, StepKind, StepMap};
use crate::edit::{CellOp, Extra};
use crate::error::Result;
use crate::reference::CellIndex;
use crate::registry::styles::{BaseStyleCounts, StyleRequest, XfContent};
use crate::setters::error_value;
use crate::workbook::Workbook;
use crate::worksheet::{format_number, plan_inline_write};
use crate::{
    Anchor, Chart, Border, CellRange, CellWrite, DateKind, DxfFormat, ExcelDateTime, Fill, Font, Format, Image, Link,
    LinkOptions, Note, Rule, SheetProtection, SheetState, SparklineGroup, Table, TableStyle,
    Validation, WorkbookProtection,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Api {
    Native,
    Python,
    SheetJs,
    ExcelJs,
}

/// Where an op came from. `Base` is never stored: the absence of an op means Base (§4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Session { seq: u64, api: Api },
}

/// An op as the caller gives it, in the caller's coordinates.
#[derive(Clone, Debug)]
pub struct OpInput {
    pub(crate) sheet: usize,
    pub(crate) kind: OpKind,
}

#[derive(Clone, Debug)]
pub enum OpKind {
    Cell {
        at: CellIndex,
        call: CellCall,
    },
    /// `write_cells`. `groups` (U4b-2) applies the batch with a clearing set of
    /// the shared groups it covers whole (as `write_changed_cells` and
    /// `clear_range` do); `false` is plain `write_cells`.
    WriteCells {
        cells: Vec<(CellIndex, WriteValue)>,
        groups: bool,
    },
    /// A row property (`row` 0-based). Targets no cell (§4.4), takes no
    /// snapshot, is never restored; its key is per property (§4.3).
    Row { row: u32, call: RowCall },
    /// A column property over `first..=last` (0-based, inclusive); one key
    /// per column of the range. Like [`OpKind::Row`], no cell is a target.
    Cols {
        first: u32,
        last: u32,
        call: ColCall,
    },
    /// A barrier op (§4.1): ordered by `seq`, never restored by R2. `range` is
    /// the range or `sqref` text as the caller gave it; `None` for the calls
    /// that name none ([`BarrierCall::RemoveAutofilter`], [`BarrierCall::AddDxf`]).
    /// [`BarrierCall::AddDxf`] is workbook-scoped: `OpInput::sheet` is ignored.
    Barrier {
        range: Option<String>,
        call: BarrierCall,
    },
    /// `insert_rows`, `delete_rows`, `insert_cols` or `delete_cols` of the
    /// op's sheet (§4.1 structural; 0-based `at`, in today's coordinates).
    Structural {
        axis: Axis,
        kind: StepKind,
        at: u32,
        count: u32,
    },
    /// A sheet op (§4.1 structural, J2c): `add_sheet`, `add_chart_sheet`,
    /// `add_worksheet`, `delete_sheet*`, `rename_sheet`, `move_sheet`. Workbook
    /// scoped except for `Move`, whose `OpInput::sheet` is the sheet moved.
    Sheet(SheetCall),
    /// A splice (§8.2, Q2 (A)): `delete(at, delete)` if `delete > 0`, then
    /// `insert(at, values.len())` if any, then the new lines' cell writes
    /// (values only). `values[i]` is the new line `i`'s `(index on the other
    /// axis, value)` pairs. One call, one `seq`, atomic (§4.5).
    Splice {
        axis: Axis,
        at: u32,
        delete: u32,
        values: Vec<Vec<(u32, WriteValue)>>,
    },
    /// A defined-name edit or a print-reference list (ADR-0031 §3, unit N):
    /// epoch-closing, logged by sheet id. `Set` is workbook-scoped;
    /// `PrintRefs` is on `OpInput::sheet`.
    Names(NameCall),
    /// A table or table column rename (ADR-0031 §5, unit R): epoch-closing, workbook-scoped.
    /// Tables are named by name (ops replay in order), so the call is logged as given.
    Table(TableCall),
    /// `Worksheet::move_range` of the op's sheet (ADR-0041 § 3, 0-based `range`): epoch-closing.
    MoveRange { range: CellRange, rows: i32, cols: i32, translate: bool },
}

/// A table rename (ADR-0031 §5): `rename_table(old, new)` or
/// `rename_table_column(table, old, new)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableCall {
    Rename { old: String, new: String },
    RenameColumn { table: String, old: String, new: String },
}

/// One edit of `set_defined_names`: the scope is a sheet position as the
/// caller gives it (`S = usize`) or a sheet id as logged (`S = SheetId`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameEdit<S> {
    pub(crate) name: String,
    pub(crate) formula: String,
    pub(crate) scope: Option<S>,
    pub(crate) comment: Option<String>,
    /// The `hidden` attribute to set (`None`: leave it, or write none on a new name).
    pub(crate) hidden: Option<bool>,
    /// Remove the `comment` attribute of an existing name when `comment` is `None`.
    pub(crate) clear_comment: bool,
}

/// A name call as the caller gives it (ADR-0031 §3).
#[derive(Clone, Debug)]
pub enum NameCall {
    /// `set_defined_names` (and its one-edit and global forms): one atomic batch.
    Set { edits: Vec<NameEdit<usize>> },
    /// `Worksheet::set_print_references` on `OpInput::sheet`.
    PrintRefs { titles: bool, formulas: Vec<String> },
}

/// A name call as logged: sheets by id (ADR-0031 §2.3).
#[derive(Clone, Debug)]
pub enum NameLogged {
    Set { edits: Vec<NameEdit<SheetId>> },
    PrintRefs { sheet: SheetId, titles: bool, formulas: Vec<String> },
}

/// The cell writes of a splice, row-major over its new lines, in today's
/// coordinates after the delete and the insert.
pub(crate) fn splice_cells(axis: Axis, at: u32, values: &[Vec<(u32, WriteValue)>]) -> Vec<(CellIndex, WriteValue)> {
    let mut out = Vec::new();
    for (i, line) in values.iter().enumerate() {
        let main = at.saturating_add(u32::try_from(i).unwrap_or(u32::MAX));
        for (cross, v) in line {
            let ix = match axis {
                Axis::Row => CellIndex { row: main, col: *cross },
                Axis::Col => CellIndex { row: *cross, col: main },
            };
            out.push((ix, v.clone()));
        }
    }
    out
}

/// One sheet-op call with its arguments, as the caller gives it. A sheet is
/// named as the sequential call names it (`Delete`, `Rename`) or is the
/// op's `sheet` index (`Move`); the logged form ([`SheetLogged`]) has its id.
#[derive(Clone, Debug)]
pub enum SheetCall {
    /// `add_sheet` / `add_sheet_with_id`.
    Add {
        name: String,
        position: usize,
        id: Option<u32>,
    },
    /// `add_chart_sheet`.
    AddChart {
        name: String,
        chart: Box<Chart>,
        position: usize,
    },
    /// `add_worksheet`: refused on every opened file (ADR-0001 R2-B1), so it
    /// is never logged; it is here so the refusal is the sequential call's.
    AddWorksheet,
    Delete { name: String, mode: DeleteMode },
    Rename { name: String, new_name: String },
    /// `move_sheet(input.sheet, to)`.
    Move { to: usize },
    /// `copy_sheet(SheetRef::Index(source), new_name, position)` (ADR-0031 §6).
    Copy { source: usize, new_name: String, position: usize },
}

/// Which `delete_sheet*` call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteMode {
    /// `delete_sheet`.
    Lenient,
    /// `delete_sheet_strict`.
    Strict,
    /// `delete_sheet_allow_empty`.
    AllowEmpty,
}

/// A sheet op as logged: the sheet by id (§5.6). The `New` ids an add drew are
/// in the op's `fresh` (sheet, rows, columns), which a replay reuses.
#[derive(Clone, Debug)]
pub enum SheetLogged {
    Add {
        id: SheetId,
        name: String,
        position: usize,
        req_id: Option<u32>,
    },
    AddChart {
        id: SheetId,
        name: String,
        chart: Box<Chart>,
        position: usize,
    },
    Delete { sheet: SheetId, mode: DeleteMode },
    Rename { sheet: SheetId, new_name: String },
    Move { sheet: SheetId, to: usize },
    /// A copy (ADR-0031 §6.1): the source by id, the copy's id (also `fresh[0]`), and the
    /// GUIDs the call drew, in order, which a replay takes back (§6.3).
    Copy {
        source: SheetId,
        id: SheetId,
        new_name: String,
        position: usize,
        guids: Vec<String>,
    },
}

/// Where a conditional format goes among the sheet's rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CfMode {
    /// `add_conditional_format`: a new block, lowest priority.
    Add,
    /// `add_conditional_format_first`: priority 1.
    First,
    /// `append_conditional_format_rule`: into the last block on the range.
    Append,
}

/// One barrier-op call with its non-range arguments (§4.1 part A, first half
/// of the barrier class: J1c1).
#[derive(Clone, Debug)]
pub enum BarrierCall {
    Merge,
    MergeClearing,
    Unmerge,
    SetHyperlink(Link, LinkOptions),
    RemoveHyperlink,
    AddValidation(Validation),
    RemoveValidation,
    AddConditionalFormat(Rule, CfMode),
    SetAutofilter,
    RemoveAutofilter,
    /// Workbook-scoped; the logged op returns its index only on the sequential side.
    AddDxf(DxfFormat),
    // ---- J1c2: the second half of the barrier class ----
    /// `add_sparklines`.
    AddSparklines(SparklineGroup),
    /// `add_note`; the range text is the note's cell.
    AddNote(Note),
    /// `set_note_text`; the range text is the note's cell.
    SetNoteText(String),
    /// `remove_note`; the range text is the note's cell.
    RemoveNote,
    /// `remove_comment_thread`; the range text is the thread's cell.
    RemoveCommentThread,
    /// `insert_image` (the sequential call returns the image id).
    InsertImage(Anchor, Image),
    /// `remove_image` by the id `insert_image` returned.
    RemoveImage(u32),
    /// `add_table`: writes header, totals and calculated-column cells.
    AddTable(Table),
    RemoveTable(String),
    /// `set_table_style(name, theme, [first col, last col, row stripes, col stripes])`.
    SetTableStyle(String, Option<TableStyle>, [bool; 4]),
    SetTableFilterButton(String, u32, bool),
    /// `add_row_break` (0-based row the break comes before).
    AddRowBreak(u32),
    AddRowBreakSpan(u32, u32, u32),
    AddColBreak(u32),
    FreezePanes(u32, u32),
    SplitPanes(f64, f64),
    Unfreeze,
    /// `set_view_selection(top_left, active_cell, active_pane)`.
    ViewSelection(Option<String>, Option<String>, Option<String>),
    Zoom(u32),
    /// `set_view_display(normal_zoom, ruler, headings, selected, style)`.
    ViewDisplay(Option<u32>, Option<bool>, Option<bool>, Option<bool>, Option<String>),
    ShowGridlines(bool),
    RightToLeft(bool),
    /// `set_sheet_state` of the op's sheet.
    SetSheetState(SheetState),
    /// ADR-0039 G-W7: `set_active_sheet` of the op's sheet.
    SetActiveSheet,
    /// `set_tab_color_attributes` of the op's sheet: the `(key, value)` pairs it takes
    /// (`set_tab_color(sheet, rgb)` is its one-attribute form; the empty list removes the colour).
    /// A call that would set the attributes the tab colour holds is not logged (ADR-0031 §4).
    SetTabColor(Vec<(String, String)>),
    ProtectSheet(SheetProtection),
    UnprotectSheet,
    /// Workbook-scoped.
    ProtectWorkbook(WorkbookProtection),
    /// Workbook-scoped.
    UnprotectWorkbook,
    /// ADR-0039 M2 L: `set_page_setup` of the op's sheet.
    PageSetup(crate::PageSetup),
    /// ADR-0039 N: workbook-scoped; a barrier, ordered and never folded.
    AddNamedStyle(crate::NamedStyleSpec),
    /// A call the Journal does not take (J1c2): `append` refuses it with
    /// [`super::JournalError::Unsupported`] before anything is touched. It is
    /// never logged. The name is one of [`UNSUPPORTED`].
    Unsupported(&'static str),
}

/// The calls the Journal refuses, with the reason (ADR-0024 §4.1 part B and
/// J1 owner decisions).
pub const UNSUPPORTED: &[(&str, &str)] = &[
    ("set_calc_policy", "the shadow's calc policy is the Journal's (R3); the Base's calcPr decides at the save"),
    ("add_comment", "draws a random comment id and a clock timestamp: a replay would not rebuild the same bytes"),
    ("reply", "draws a random comment id and a clock timestamp: a replay would not rebuild the same bytes"),
    ("protect_sheet_salted_by_os", "a SHA-512 password without a salt draws an OS salt: a replay would differ (give one with `with_salt`)"),
    ("protect_workbook_salted_by_os", "a SHA-512 password without a salt draws an OS salt: a replay would differ (give one with `with_salt`)"),
    ("set_table_column_total", "writes the totals cell of an existing table (targets need the table's range); not in J1c2"),
    ("append_table_rows", "moves cells below the table: not taken by the Journal (owner decision, J2)"),
    ("insert_table_rows", "moves cells below the table: not taken by the Journal (owner decision, J2)"),
    ("remove_table_rows", "moves cells below the table: not taken by the Journal (owner decision, J2)"),
    ("append_table_column", "moves cells right of the table: not taken by the Journal (owner decision, J2)"),
    ("insert_table_column", "moves cells right of the table: not taken by the Journal (owner decision, J2)"),
    ("remove_table_columns", "moves cells right of the table: not taken by the Journal (owner decision, J2)"),
    ("replace_table_columns", "writes whole columns and moves cells: not taken by the Journal (owner decision, J2)"),
    ("with_result", "supplies a formula cache: Unsupported in J1 (owner decision 1)"),
];

/// Why `op` is [`UNSUPPORTED`].
pub(crate) fn unsupported_reason(op: &str) -> &'static str {
    UNSUPPORTED
        .iter()
        .find(|(o, _)| *o == op)
        .map_or("not supported", |(_, why)| why)
}

impl BarrierCall {
    /// Does the call take no sheet (workbook scope)?
    pub fn workbook_scoped(&self) -> bool {
        matches!(
            self,
            BarrierCall::AddDxf(_) | BarrierCall::ProtectWorkbook(_) | BarrierCall::UnprotectWorkbook | BarrierCall::AddNamedStyle(_)
        )
    }

    /// Does the call take a range text?
    pub(crate) fn takes_range(&self) -> bool {
        use BarrierCall::*;
        matches!(
            self,
            Merge
                | MergeClearing
                | Unmerge
                | SetHyperlink(..)
                | RemoveHyperlink
                | AddValidation(_)
                | RemoveValidation
                | AddConditionalFormat(..)
                | SetAutofilter
                | AddNote(_)
                | SetNoteText(_)
                | RemoveNote
                | RemoveCommentThread
        )
    }

    /// Is the call one the Journal refuses?
    pub(crate) fn unsupported(&self) -> Option<&'static str> {
        match self {
            BarrierCall::Unsupported(op) => Some(op),
            BarrierCall::ProtectSheet(p) if !p.replayable() => Some("protect_sheet_salted_by_os"),
            BarrierCall::ProtectWorkbook(p) if !p.replayable() => Some("protect_workbook_salted_by_os"),
            _ => None,
        }
    }
}

/// A range corner by ids (§5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IdRange {
    pub(crate) first: (RowId, ColId),
    pub(crate) last: (RowId, ColId),
}

/// The ranges a barrier op names, anchored by corner ids (§5.4), with the
/// text as given. `ranges` is `None` when the text does not parse as ranges
/// (a call such as `remove_validation` compares text and may accept it); the
/// text is then all replay has.
#[derive(Clone, Debug)]
pub struct RangeSpec {
    pub(crate) text: String,
    pub(crate) ranges: Option<Vec<IdRange>>,
}

/// The ranges of a space-separated list (`sqref`), or of one range text,
/// if every item parses.
pub(crate) fn parse_ranges(text: &str) -> Option<Vec<CellRange>> {
    let v: Option<Vec<CellRange>> = text
        .split_ascii_whitespace()
        .map(|t| CellRange::parse(t).ok())
        .collect();
    v.filter(|v| !v.is_empty())
}

/// One row-property setter with its argument.
#[derive(Clone, Debug)]
pub enum RowCall {
    Height(f64),
    Hidden(bool),
    Outline(u8),
    /// ADR-0039 D: a style patch for the row's default format, logged by content.
    Style(Box<crate::LineStyle>),
}

/// One column-property setter with its argument.
#[derive(Clone, Debug)]
pub enum ColCall {
    Width(f64),
    Hidden(bool),
    Outline(u8),
    /// ADR-0039 D: as [`RowCall::Style`], for the columns.
    Style(Box<crate::LineStyle>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowProp {
    Height,
    Hidden,
    Outline,
    Style(StyleGroup),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColProp {
    Width,
    Hidden,
    Outline,
    Style(StyleGroup),
}

pub(crate) fn row_prop(c: &RowCall) -> RowProp {
    match c {
        RowCall::Height(_) => RowProp::Height,
        RowCall::Hidden(_) => RowProp::Hidden,
        RowCall::Outline(_) => RowProp::Outline,
        RowCall::Style(l) => RowProp::Style(line_group(l)),
    }
}

pub(crate) fn col_prop(c: &ColCall) -> ColProp {
    match c {
        ColCall::Width(_) => ColProp::Width,
        ColCall::Hidden(_) => ColProp::Hidden,
        ColCall::Outline(_) => ColProp::Outline,
        ColCall::Style(l) => ColProp::Style(line_group(l)),
    }
}

/// ADR-0039 D: the one group a line style patch sets.
fn line_group(l: &crate::LineStyle) -> StyleGroup {
    use crate::LineStyle as L;
    match l {
        L::NumFormat(_) => StyleGroup::NumFmt,
        L::Font(_) | L::DeclaredFont(_) => StyleGroup::Font,
        L::Fill(_) => StyleGroup::Fill,
        L::Border(_) => StyleGroup::Border,
        L::Alignment(_) => StyleGroup::Alignment,
        L::Protection(_) => StyleGroup::Protection,
    }
}

/// One `CellMut` setter with its arguments.
#[derive(Clone, Debug)]
pub enum CellCall {
    Number(f64),
    String(String),
    StringInline(String),
    RichString(Vec<(Font, String)>),
    /// `CellMut::set_rich_string_declared` (ADR-0039 RT): run fonts declare only some fields.
    RichStringDeclared(Vec<(Option<crate::DeclaredFont>, String)>),
    Bool(bool),
    Error(String),
    DateTime(ExcelDateTime),
    IsoDate(String),
    DateTimeKind(ExcelDateTime, DateKind),
    Duration(f64),
    Formula(String),
    RemoveFormula,
    /// P1: `CellMut::clear_value` (a conditional content op).
    ClearValue,
    /// `CellMut::set_dynamic_formula`.
    DynamicFormula(String),
    /// ADR-0039 A-write: `CellMut::set_array_formula` (static). `rows`/`cols`
    /// are the range's extent past the anchor (last minus first), so a replay
    /// on the same prefix rebuilds the logged range from the anchor id.
    ArrayFormula { text: String, rows: u32, cols: u32 },
    NumberWithFormat(f64, Format),
    StringWithFormat(String, Format),
    FormulaWithFormat(String, Format),
    DateTimeWithFormat(ExcelDateTime, Format),
    Format(Format),
    NumFormat(String),
    Font(Font),
    /// `CellMut::set_declared_font` (ADR-0039 G-W5).
    DeclaredFont(crate::DeclaredFont),
    Fill(Fill),
    Border(Border),
    /// ADR-0039 G-W1b: `CellMut::set_alignment`.
    Alignment(crate::Alignment),
    /// ADR-0039 P: `CellMut::set_protection`.
    Protection(crate::Protection),
    /// ADR-0039 G-W6: a date/time serial with a number format only.
    DateTimeNumFormat(ExcelDateTime, String),
    /// ADR-0039 G-W6: an elapsed time (days) with a number format only.
    DurationNumFormat(f64, String),
    StyleIndex(u32),
    /// A session `xf` by content, with the Base counts it was captured
    /// against. Never given by a caller: `append` turns `StyleIndex(i)` for a
    /// session `xf` into this (P2, F12), and the log, the live shadow and
    /// replay all apply it by content.
    StyleXf(Box<XfContent>, BaseStyleCounts),
    NamedStyle(String),
}

#[derive(Clone, Debug)]
pub enum WriteValue {
    Number(f64),
    String(String),
    IsoDate(String),
    DateTime(ExcelDateTime, DateKind),
    Duration(f64),
    Error(String),
    Bool(bool),
    Clear,
    Formula(String),
    RemoveFormula,
    ClearValue,
}

/// An op as logged: positions by id.
#[derive(Clone, Debug)]
pub enum Op {
    Cell {
        sheet: SheetId,
        row: RowId,
        col: ColId,
        call: CellCall,
    },
    WriteCells {
        sheet: SheetId,
        cells: Vec<(RowId, ColId, WriteValue)>,
        /// See [`OpKind::WriteCells`].
        groups: bool,
    },
    Row {
        sheet: SheetId,
        id: RowId,
        call: RowCall,
    },
    /// `first..=last` is contiguous when logged.
    Cols {
        sheet: SheetId,
        first: ColId,
        last: ColId,
        call: ColCall,
    },
    /// A barrier op; `sheet` is `None` for a workbook-scoped call, `range`
    /// for a call that names none.
    Barrier {
        sheet: Option<SheetId>,
        range: Option<RangeSpec>,
        call: BarrierCall,
    },
    /// A row or column insert or delete: the step map (§5.3, in the
    /// coordinates of the epoch it ran in) and the `New` ids it allocated,
    /// which a replay reuses and never draws again (§3.2, §5.1).
    Structural {
        sheet: SheetId,
        step: StepMap,
        fresh: Vec<Run>,
        /// The op's calc record, strips by id (§4.2 `calc`).
        calc: IdCalc,
    },
    /// A splice: its sub-steps in order, under one `seq` (§8.2, Q2 (A)).
    Splice {
        sheet: SheetId,
        steps: Vec<SpliceStep>,
    },
    /// A sheet op (J2c): by sheet id, with the `New` ids an add drew
    /// (`[sheet, rows, columns]`; empty for the other calls).
    Sheet {
        call: SheetLogged,
        fresh: Vec<Run>,
    },
    /// A name op (ADR-0031 §3): its record is in `Journal::calcs`, by seq.
    Names(NameLogged),
    /// A table rename (ADR-0031 §5): its record is in `Journal::calcs`, by seq.
    Table(TableCall),
    /// A move within a sheet (ADR-0041 § 3): the block's corners by id (row and column ids do not
    /// change); its record is in `Journal::calcs`, by seq.
    MoveRange { sheet: SheetId, first: (RowId, ColId), last: (RowId, ColId), rows: i32, cols: i32, translate: bool },
}

/// One sub-step of a logged splice. The structural steps are in the
/// coordinates of the epoch each runs in (the insert after the delete); the
/// write is by id.
#[derive(Clone, Debug)]
pub enum SpliceStep {
    Structural { step: StepMap, fresh: Run, calc: IdCalc },
    /// The new lines' writes; `applied` is R1's verdict on them.
    Write {
        cells: Vec<(RowId, ColId, WriteValue)>,
        applied: bool,
    },
}

/// A structural op's [`crate::sheet_ops::StructuralCalc`] with its strips
/// mapped to ids by the vectors from before the op (§4.2 `calc`, J2b).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdCalc {
    /// The cells the op's ADR strips, by id.
    pub(crate) strips: Vec<(SheetId, RowId, ColId)>,
    pub(crate) removes_calc_chain: bool,
    pub(crate) needs_full_calc: bool,
    /// `t="s"` cells the op deleted (R4's cross-check).
    pub(crate) sst_cells_removed: u64,
}

#[derive(Clone, Debug)]
pub struct LoggedOp {
    pub(crate) seq: u64,
    pub(crate) origin: Origin,
    pub(crate) born: Epoch,
    /// False when R1 skipped the op (logged but not applied).
    pub(crate) applied: bool,
    /// What `truncate_fast` needs (judged at append, §10.3).
    pub(crate) fast: super::Fast,
    pub(crate) op: Op,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StyleGroup {
    NumFmt,
    Font,
    Fill,
    Border,
    Alignment,
    Protection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Content,
    Style(StyleGroup),
}

/// What an op writes. Row and column ops have no fields: they target no
/// cell, so R2 never restores them; their keys are per property (§4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Cell {
        sheet: SheetId,
        row: RowId,
        col: ColId,
        field: Field,
    },
    Row {
        sheet: SheetId,
        id: RowId,
        prop: RowProp,
    },
    Col {
        sheet: SheetId,
        id: ColId,
        prop: ColProp,
    },
    /// A barrier op's own key: its `seq` (ordered, never folded; §4.1).
    Barrier(u64),
}

const ALL_STYLE: [Field; 6] = [
    Field::Style(StyleGroup::NumFmt),
    Field::Style(StyleGroup::Font),
    Field::Style(StyleGroup::Fill),
    Field::Style(StyleGroup::Border),
    Field::Style(StyleGroup::Alignment),
    Field::Style(StyleGroup::Protection),
];
const CONTENT_AND_STYLE: [Field; 7] = [
    Field::Content,
    Field::Style(StyleGroup::NumFmt),
    Field::Style(StyleGroup::Font),
    Field::Style(StyleGroup::Fill),
    Field::Style(StyleGroup::Border),
    Field::Style(StyleGroup::Alignment),
    Field::Style(StyleGroup::Protection),
];
const CONTENT: [Field; 1] = [Field::Content];
const DATE: [Field; 2] = [Field::Content, Field::Style(StyleGroup::NumFmt)];
const NUM: [Field; 1] = [Field::Style(StyleGroup::NumFmt)];
const FONT: [Field; 1] = [Field::Style(StyleGroup::Font)];
const FILL: [Field; 1] = [Field::Style(StyleGroup::Fill)];
const BORDER: [Field; 1] = [Field::Style(StyleGroup::Border)];
const ALIGNMENT: [Field; 1] = [Field::Style(StyleGroup::Alignment)];
const PROTECTION: [Field; 1] = [Field::Style(StyleGroup::Protection)];

/// The fields a call writes (§4.3; `*_with_format` and the full style calls
/// write every style group, decision A5).
pub(crate) fn fields(call: &CellCall) -> &'static [Field] {
    use CellCall::*;
    match call {
        Number(_) | String(_) | StringInline(_) | RichString(_) | RichStringDeclared(_) | Bool(_) | Error(_)
        | IsoDate(_) | Formula(_) | RemoveFormula | ClearValue | DynamicFormula(_) | ArrayFormula { .. } => &CONTENT,
        DateTime(_) | DateTimeKind(..) | Duration(_) | DateTimeNumFormat(..) | DurationNumFormat(..) => &DATE,
        NumberWithFormat(..)
        | StringWithFormat(..)
        | FormulaWithFormat(..)
        | DateTimeWithFormat(..) => &CONTENT_AND_STYLE,
        Format(_) | StyleIndex(_) | StyleXf(..) | NamedStyle(_) => &ALL_STYLE,
        NumFormat(_) => &NUM,
        Font(_) | DeclaredFont(_) => &FONT,
        Fill(_) => &FILL,
        Border(_) => &BORDER,
        Alignment(_) => &ALIGNMENT,
        Protection(_) => &PROTECTION,
    }
}

/// The fields a `write_cells` item writes: as the [`CellCall`] of the same
/// kind (a date or duration sets the number format too).
pub(crate) fn write_fields(w: &WriteValue) -> &'static [Field] {
    match w {
        WriteValue::DateTime(..) | WriteValue::Duration(_) => &DATE,
        _ => &CONTENT,
    }
}

/// Does a `write_cells` op write a style field (R3 (c))?
pub fn writes_style(kind: &OpKind) -> bool {
    match kind {
        OpKind::Cell { call, .. } => fields(call).iter().any(|f| matches!(f, Field::Style(_))),
        OpKind::WriteCells { cells, .. } => cells.iter().any(|(_, w)| write_fields(w).len() > 1),
        _ => false,
    }
}

/// Does the call write the cell's content (a hand-off candidate)?
pub fn writes_content(call: &CellCall) -> bool {
    fields(call).contains(&Field::Content)
}

/// A `write_cells` item as the sequential call: [`WriteValue`] is the
/// Journal's mirror of [`CellWrite`], translated here (single source for
/// `apply_seq` and the plan input).
pub fn cell_write(v: &WriteValue) -> CellWrite<'_> {
    match v {
        WriteValue::Number(v) => CellWrite::Number(*v),
        WriteValue::String(s) => CellWrite::String(s),
        WriteValue::IsoDate(s) => CellWrite::IsoDate(s),
        WriteValue::DateTime(d, kind) => CellWrite::DateTime(*d, *kind),
        WriteValue::Duration(days) => CellWrite::Duration(*days),
        WriteValue::Error(e) => CellWrite::Error(e),
        WriteValue::Bool(b) => CellWrite::Bool(*b),
        WriteValue::Clear => CellWrite::Clear,
        WriteValue::Formula(t) => CellWrite::Formula(t),
        WriteValue::RemoveFormula => CellWrite::RemoveFormula,
        WriteValue::ClearValue => CellWrite::ClearValue,
    }
}

fn temporal_write(call: &CellCall) -> Option<CellWrite<'_>> {
    match call {
        CellCall::IsoDate(value) => Some(CellWrite::IsoDate(value)),
        CellCall::DateTimeKind(value, kind) => Some(CellWrite::DateTime(*value, *kind)),
        CellCall::Duration(days) => Some(CellWrite::Duration(*days)),
        _ => None,
    }
}

/// The pipeline input of a single-cell call: the `(op, extra)` the
/// sequential setter passes to `edit_cell_ext`, built with the same prep
/// fns (not copies). `DynamicFormula` never reaches here (the dynamic
/// path plans separately). String reservation may activate the registry;
/// the caller forgets a fresh activation on `Err` and on an R1 skip, as
/// the sequential setters do.
pub fn plan_call(wb: &mut Workbook, at: CellIndex, call: &CellCall) -> Result<(CellOp, Extra)> {
    use CellCall::*;
    // `cell_mut`'s range check first, as sequentially
    CellIndex::new(at.row, at.col)?;
    let style = |style| Extra {
        string: None,
        style: Some(style),
    };
    let num_format_only = |code: &str| {
        style(StyleRequest::NumFormatOnly(crate::registry::format::NumFormat::Code(code.to_owned())))
    };
    let format = |f: &crate::Format| style(StyleRequest::Format(Box::new(f.clone())));
    Ok(match call {
        Number(v) => {
            if !v.is_finite() {
                return Err(crate::error::Error::InvalidNumber(*v));
            }
            (CellOp::Number(format_number(*v)), Extra::default())
        }
        String(s) => wb.plan_string_write(s)?,
        StringInline(s) => (plan_inline_write(s)?, Extra::default()),
        RichString(runs) => {
            let rs: Vec<(&crate::Font, &str)> = runs.iter().map(|(f, t)| (f, t.as_str())).collect();
            wb.plan_rich_write(at, &rs)?
        }
        RichStringDeclared(runs) => {
            let rs: Vec<(Option<&crate::DeclaredFont>, &str)> = runs.iter().map(|(f, t)| (f.as_ref(), t.as_str())).collect();
            wb.plan_declared_rich_write(at, &rs)?
        }
        Bool(b) => (CellOp::Bool(*b), Extra::default()),
        Error(e) => (CellOp::Error(error_value(at, e)?), Extra::default()),
        DateTime(d) => {
            let serial = d.serial(wb.date1904()?).ok_or(crate::error::Error::DateOutOfRange)?;
            (
                CellOp::Number(format_number(serial)),
                style(StyleRequest::EnsureDate(None)),
            )
        }
        IsoDate(_) | DateTimeKind(..) | Duration(_) => {
            return wb.plan_write_value(at, temporal_write(call).unwrap());
        }
        Formula(t) => (
            CellOp::Formula(t.strip_prefix('=').unwrap_or(t).to_owned(), None),
            Extra::default(),
        ),
        RemoveFormula => (CellOp::RemoveFormula, Extra::default()),
        ClearValue => (CellOp::ClearValue, Extra::default()),
        DynamicFormula(_) | ArrayFormula { .. } => unreachable!("the dynamic and array paths plan separately"),
        NumberWithFormat(v, f) => {
            if !v.is_finite() {
                return Err(crate::error::Error::InvalidNumber(*v));
            }
            (CellOp::Number(format_number(*v)), format(f))
        }
        StringWithFormat(s, f) => {
            let (op, mut extra) = wb.plan_string_write(s)?;
            extra.style = Some(StyleRequest::Format(Box::new(f.clone())));
            (op, extra)
        }
        FormulaWithFormat(t, f) => (
            CellOp::Formula(t.strip_prefix('=').unwrap_or(t).to_owned(), None),
            format(f),
        ),
        DateTimeWithFormat(d, f) => {
            let serial = d.serial(wb.date1904()?).ok_or(crate::error::Error::DateOutOfRange)?;
            (CellOp::Number(format_number(serial)), format(f))
        }
        Format(f) => (CellOp::StyleOnly, format(f)),
        NumFormat(code) => (
            CellOp::StyleOnly,
            style(StyleRequest::NumFormatOnly(crate::registry::format::NumFormat::Code(code.clone()))),
        ),
        Font(f) => (
            CellOp::StyleOnly,
            style(StyleRequest::FontOnly(Box::new(f.clone()))),
        ),
        DeclaredFont(f) => (CellOp::StyleOnly, style(StyleRequest::DeclaredFontOnly(Box::new(f.clone())))),
        Fill(f) => (CellOp::StyleOnly, style(StyleRequest::FillOnly(f.clone()))),
        Border(b) => (
            CellOp::StyleOnly,
            style(StyleRequest::BorderOnly(Box::new(b.clone()))),
        ),
        Alignment(a) => (CellOp::StyleOnly, style(StyleRequest::AlignmentOnly(a.clone()))),
        Protection(p) => (CellOp::StyleOnly, style(StyleRequest::ProtectionOnly(*p))),
        DateTimeNumFormat(d, code) => {
            let serial = d.serial(wb.date1904()?).ok_or(crate::error::Error::DateOutOfRange)?;
            (CellOp::Number(format_number(serial)), num_format_only(code))
        }
        DurationNumFormat(days, code) => {
            if !days.is_finite() || *days < 0.0 {
                return Err(crate::error::Error::invalid_argument(Some(at.to_string()), "duration must be finite and nonnegative".into()));
            }
            (CellOp::Number(format_number(*days)), num_format_only(code))
        }
        StyleIndex(i) => (CellOp::StyleOnly, style(StyleRequest::Index(*i))),
        StyleXf(x, base) => (CellOp::StyleOnly, style(StyleRequest::Xf(x.clone(), *base))),
        NamedStyle(n) => (CellOp::StyleOnly, style(StyleRequest::Named(n.clone()))),
    })
}

/// Applies `input` by its one sequential API call: the shadow's engine and
/// the sequential reference of oracle 1.
pub fn apply_seq(wb: &mut Workbook, input: &OpInput) -> Result<()> {
    match &input.kind {
        OpKind::WriteCells { cells, groups } => {
            let writes: Vec<(CellIndex, CellWrite<'_>)> =
                cells.iter().map(|(at, w)| (*at, cell_write(w))).collect();
            let mut ws = wb.worksheet_by_index(input.sheet)?;
            if *groups { ws.write_cells_clearing(&writes) } else { ws.write_cells(&writes) }
        }
        OpKind::Row { row, call } => {
            let mut ws = wb.worksheet_by_index(input.sheet)?;
            match call {
                RowCall::Height(h) => ws.set_row_height(*row, *h),
                RowCall::Hidden(b) => ws.set_row_hidden(*row, *b),
                RowCall::Outline(l) => ws.set_row_outline(*row, *l),
                RowCall::Style(l) => ws.set_row_style(*row, l),
            }
        }
        OpKind::Cols { first, last, call } => {
            let mut ws = wb.worksheet_by_index(input.sheet)?;
            match call {
                ColCall::Width(w) => ws.set_column_width(*first, *last, *w),
                ColCall::Hidden(b) => ws.set_column_hidden(*first, *last, *b),
                ColCall::Outline(l) => ws.set_column_outline(*first, *last, *l),
                ColCall::Style(l) => ws.set_column_style(*first, *last, l),
            }
        }
        OpKind::Barrier { range, call } => apply_barrier(wb, input.sheet, range.as_deref(), call),
        OpKind::Sheet(call) => match call {
            SheetCall::Add { name, position, id } => wb.add_sheet_with_id(name, *position, *id),
            SheetCall::AddChart { name, chart, position } => wb.add_chart_sheet(name, chart, *position),
            SheetCall::AddWorksheet => wb.add_worksheet().map(drop),
            SheetCall::Delete { name, mode } => match mode {
                DeleteMode::Lenient => wb.delete_sheet(name),
                DeleteMode::Strict => wb.delete_sheet_strict(name),
                DeleteMode::AllowEmpty => wb.delete_sheet_allow_empty(name),
            }
            .map(drop),
            SheetCall::Rename { name, new_name } => wb.rename_sheet(name, new_name).map(drop),
            SheetCall::Move { to } => wb.move_sheet(input.sheet, *to),
            SheetCall::Copy { source, new_name, position } => {
                wb.copy_sheet(crate::SheetRef::Index(*source), new_name, *position).map(drop)
            }
        },
        OpKind::Structural {
            axis,
            kind,
            at,
            count,
        } => {
            let mut ws = wb.worksheet_by_index(input.sheet)?;
            match (axis, kind) {
                (Axis::Row, StepKind::Insert) => ws.insert_rows(*at, *count),
                (Axis::Row, StepKind::Delete) => ws.delete_rows(*at, *count),
                (Axis::Col, StepKind::Insert) => ws.insert_cols(*at, *count),
                (Axis::Col, StepKind::Delete) => ws.delete_cols(*at, *count),
            }
            .map(drop)
        }
        OpKind::Splice { axis, at, delete, values } => {
            // the sequential reference: the same three calls
            if *delete > 0 {
                let mut ws = wb.worksheet_by_index(input.sheet)?;
                match axis {
                    Axis::Row => ws.delete_rows(*at, *delete),
                    Axis::Col => ws.delete_cols(*at, *delete),
                }
                .map(drop)?;
            }
            if !values.is_empty() {
                let n = u32::try_from(values.len()).unwrap_or(u32::MAX);
                let mut ws = wb.worksheet_by_index(input.sheet)?;
                match axis {
                    Axis::Row => ws.insert_rows(*at, n),
                    Axis::Col => ws.insert_cols(*at, n),
                }
                .map(drop)?;
            }
            let cells = splice_cells(*axis, *at, values);
            let writes: Vec<(CellIndex, CellWrite<'_>)> =
                cells.iter().map(|(at, w)| (*at, cell_write(w))).collect();
            if writes.is_empty() {
                return Ok(());
            }
            wb.worksheet_by_index(input.sheet)?.write_cells(&writes)
        }
        OpKind::Names(NameCall::Set { edits }) => wb
            .set_defined_names_staged(edits.iter().map(|e| {
                (e.name.as_str(), e.formula.as_str(), e.scope.map(|s| u32::try_from(s).unwrap_or(u32::MAX)), e.comment.as_deref(), e.hidden, e.clear_comment)
            }))
            .map(drop),
        OpKind::Names(NameCall::PrintRefs { titles, formulas }) => {
            wb.worksheet_by_index(input.sheet)?.set_print_references(*titles, formulas)
        }
        OpKind::MoveRange { range, rows, cols, translate } => {
            wb.worksheet_by_index(input.sheet)?.move_range(*range, *rows, *cols, *translate).map(drop)
        }
        OpKind::Table(TableCall::Rename { old, new }) => wb.rename_table(old, new).map(drop),
        OpKind::Table(TableCall::RenameColumn { table, old, new }) => wb.rename_table_column(table, old, new).map(drop),
        OpKind::Cell { at, call } => {
            if let CellCall::StyleXf(x, base) = call {
                // by content, crate-private (T5b): the one non-public call
                wb.worksheet_by_index(input.sheet)?;
                return wb.set_cell_xf(input.sheet, *at, x, base);
            }
            let mut ws = wb.worksheet_by_index(input.sheet)?;
            if let Some(value) = temporal_write(call) {
                return ws.write_cells(&[(*at, value)]);
            }
            let c = ws.cell_mut(at.row, at.col)?;
            match call {
                CellCall::Number(v) => c.set_number(*v),
                CellCall::String(s) => c.set_string(s),
                CellCall::StringInline(s) => c.set_string_inline(s),
                CellCall::RichString(runs) => {
                    let runs: Vec<(&Font, &str)> =
                        runs.iter().map(|(f, t)| (f, t.as_str())).collect();
                    c.set_rich_string(&runs)
                }
                CellCall::RichStringDeclared(runs) => {
                    let runs: Vec<(Option<&crate::DeclaredFont>, &str)> = runs.iter().map(|(f, t)| (f.as_ref(), t.as_str())).collect();
                    c.set_rich_string_declared(&runs)
                }
                CellCall::Bool(b) => c.set_bool(*b),
                CellCall::Error(e) => c.set_error(e),
                CellCall::DateTime(d) => c.set_datetime(*d),
                CellCall::IsoDate(_) | CellCall::DateTimeKind(..) | CellCall::Duration(_) => {
                    unreachable!("handled above")
                }
                CellCall::Formula(t) => c.set_formula(t),
                CellCall::RemoveFormula => c.remove_formula(),
                CellCall::ClearValue => c.clear_value(),
                CellCall::DynamicFormula(t) => c.set_dynamic_formula(t),
                CellCall::ArrayFormula { text, rows, cols } => c.set_array_formula(text, array_range(*at, *rows, *cols), false),
                CellCall::NumberWithFormat(v, f) => c.set_number_with_format(*v, f),
                CellCall::StringWithFormat(s, f) => c.set_string_with_format(s, f),
                CellCall::FormulaWithFormat(t, f) => c.set_formula_with_format(t, f),
                CellCall::DateTimeWithFormat(d, f) => c.set_datetime_with_format(*d, f),
                CellCall::Format(f) => c.set_format(f),
                CellCall::NumFormat(code) => c.set_num_format(code),
                CellCall::Font(f) => c.set_font(f),
                CellCall::DeclaredFont(f) => c.set_declared_font(f),
                CellCall::Fill(f) => c.set_fill(f),
                CellCall::Border(b) => c.set_border(b),
                CellCall::Alignment(a) => c.set_alignment(a.clone()),
                CellCall::Protection(p) => c.set_protection(*p),
                CellCall::DateTimeNumFormat(d, code) => c.set_datetime_num_format(*d, code),
                CellCall::DurationNumFormat(days, code) => c.set_duration_num_format(*days, code),
                CellCall::StyleIndex(i) => c.set_style_index(*i),
                CellCall::StyleXf(..) => unreachable!("handled above"),
                CellCall::NamedStyle(n) => c.set_named_style(n),
            }
        }
    }
}

/// The attributes of [`BarrierCall::SetTabColor`] as `set_tab_color_attributes` takes them.
pub(crate) fn tab_color_args(attributes: &[(String, String)]) -> Vec<(&str, String)> {
    attributes.iter().map(|(k, v)| (k.as_str(), v.clone())).collect()
}

/// One barrier call by its sequential API. `range` is `Some` exactly when
/// [`BarrierCall::takes_range`] (the constructors and `input_of` keep it so).
fn apply_barrier(
    wb: &mut Workbook,
    sheet: usize,
    range: Option<&str>,
    call: &BarrierCall,
) -> Result<()> {
    match call {
        BarrierCall::AddDxf(d) => return wb.add_differential_format(d).map(drop),
        BarrierCall::AddNamedStyle(spec) => return wb.add_named_style(spec), // ADR-0039 N
        BarrierCall::ProtectWorkbook(p) => return wb.protect_workbook(p),
        BarrierCall::UnprotectWorkbook => return wb.unprotect_workbook().map(drop),
        BarrierCall::SetSheetState(state) => {
            let name = wb.worksheet_by_index(sheet)?.name().to_owned();
            return wb.set_sheet_state(&name, *state);
        }
        BarrierCall::SetActiveSheet => {
            let name = wb.worksheet_by_index(sheet)?.name().to_owned();
            return wb.set_active_sheet(&name);
        }
        BarrierCall::SetTabColor(attributes) => {
            let name = wb.worksheet_by_index(sheet)?.name().to_owned();
            return wb.set_tab_color_attributes(&name, &tab_color_args(attributes));
        }
        BarrierCall::Unsupported(op) => unreachable!("{op}: refused before it is applied"),
        _ => {}
    }
    let mut ws = wb.worksheet_by_index(sheet)?;
    match call {
        BarrierCall::RemoveAutofilter => return ws.remove_autofilter().map(drop),
        BarrierCall::AddSparklines(g) => return ws.add_sparklines(g.clone()),
        BarrierCall::InsertImage(a, i) => return ws.insert_image(*a, i).map(drop),
        BarrierCall::RemoveImage(id) => return ws.remove_image(*id),
        BarrierCall::AddTable(t) => return ws.add_table(t.clone()).map(drop),
        BarrierCall::RemoveTable(n) => return ws.remove_table(n),
        BarrierCall::SetTableStyle(n, theme, flags) => return ws.set_table_style(n, *theme, *flags),
        BarrierCall::SetTableFilterButton(n, col, on) => {
            return ws.set_table_filter_button(n, *col, *on);
        }
        BarrierCall::AddRowBreak(r) => return ws.add_row_break(*r).map(drop),
        BarrierCall::AddRowBreakSpan(r, a, b) => return ws.add_row_break_span(*r, *a, *b).map(drop),
        BarrierCall::AddColBreak(c) => return ws.add_col_break(*c).map(drop),
        BarrierCall::FreezePanes(r, c) => return ws.freeze_panes(*r, *c),
        BarrierCall::SplitPanes(x, y) => return ws.split_panes_at(*x, *y),
        BarrierCall::Unfreeze => return ws.unfreeze().map(drop),
        BarrierCall::ViewSelection(t, a, p) => {
            return ws.set_view_selection(t.as_deref(), a.as_deref(), p.as_deref());
        }
        BarrierCall::Zoom(z) => return ws.set_zoom(*z),
        BarrierCall::ViewDisplay(z, ru, h, sel, st) => {
            return ws.set_view_display(*z, *ru, *h, *sel, st.as_deref());
        }
        BarrierCall::ShowGridlines(b) => return ws.set_show_gridlines(*b),
        BarrierCall::RightToLeft(b) => return ws.set_right_to_left(*b),
        BarrierCall::PageSetup(p) => return ws.set_page_setup(p), // ADR-0039 M2 L
        BarrierCall::ProtectSheet(p) => return ws.protect_sheet(p),
        BarrierCall::UnprotectSheet => return ws.unprotect_sheet().map(drop),
        _ => {}
    }
    let r = range.expect("a ranged barrier call carries its range");
    // the cell of a note call
    let cell = || CellIndex::parse(r.trim());
    match call {
        BarrierCall::AddNote(n) => return ws.add_note(cell()?, n.clone()),
        BarrierCall::SetNoteText(t) => return ws.set_note_text(cell()?, t),
        BarrierCall::RemoveNote => return ws.remove_note(cell()?),
        BarrierCall::RemoveCommentThread => return ws.remove_comment_thread(cell()?),
        _ => {}
    }
    match call {
        BarrierCall::Merge => ws.merge(r),
        BarrierCall::MergeClearing => ws.merge_clearing(r),
        BarrierCall::Unmerge => ws.unmerge(r),
        BarrierCall::SetHyperlink(link, opts) => ws.set_hyperlink(r, link, opts),
        BarrierCall::RemoveHyperlink => ws.remove_hyperlink(r),
        BarrierCall::AddValidation(v) => ws.add_validation(r, v),
        BarrierCall::RemoveValidation => ws.remove_validation(r),
        BarrierCall::AddConditionalFormat(rule, CfMode::Add) => ws.add_conditional_format(r, rule),
        BarrierCall::AddConditionalFormat(rule, CfMode::First) => {
            ws.add_conditional_format_first(r, rule)
        }
        BarrierCall::AddConditionalFormat(rule, CfMode::Append) => {
            ws.append_conditional_format_rule(r, rule)
        }
        BarrierCall::SetAutofilter => ws.set_autofilter(r),
        _ => unreachable!("handled above"),
    }
}

// ADR-0039 A-write
/// The range of a logged [`CellCall::ArrayFormula`]: the anchor plus the extent.
/// Saturating, so an extent past the grid reaches `CellIndex::new`'s refusal.
pub fn array_range(at: CellIndex, rows: u32, cols: u32) -> crate::CellRange {
    crate::CellRange {
        first: at,
        last: CellIndex { row: at.row.saturating_add(rows), col: at.col.saturating_add(cols) },
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl OpInput {
    #[doc(hidden)]
    pub fn ts_kind(&self) -> &OpKind {
        &self.kind
    }
    #[doc(hidden)]
    pub fn ts_kind_mut(&mut self) -> &mut OpKind {
        &mut self.kind
    }

    #[doc(hidden)]
    pub fn ts_sheet(&self) -> usize {
        self.sheet
    }
    #[doc(hidden)]
    pub fn ts_sheet_mut(&mut self) -> &mut usize {
        &mut self.sheet
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl LoggedOp {
    #[doc(hidden)]
    pub fn ts_applied(&self) -> bool {
        self.applied
    }
    #[doc(hidden)]
    pub fn ts_applied_mut(&mut self) -> &mut bool {
        &mut self.applied
    }

    #[doc(hidden)]
    pub fn ts_born(&self) -> Epoch {
        self.born
    }
    #[doc(hidden)]
    pub fn ts_born_mut(&mut self) -> &mut Epoch {
        &mut self.born
    }

    #[doc(hidden)]
    pub fn ts_fast(&self) -> &super::Fast {
        &self.fast
    }
    #[doc(hidden)]
    pub fn ts_fast_mut(&mut self) -> &mut super::Fast {
        &mut self.fast
    }

    #[doc(hidden)]
    pub fn ts_op(&self) -> &Op {
        &self.op
    }
    #[doc(hidden)]
    pub fn ts_op_mut(&mut self) -> &mut Op {
        &mut self.op
    }

    #[doc(hidden)]
    pub fn ts_origin(&self) -> Origin {
        self.origin
    }
    #[doc(hidden)]
    pub fn ts_origin_mut(&mut self) -> &mut Origin {
        &mut self.origin
    }

    #[doc(hidden)]
    pub fn ts_seq(&self) -> u64 {
        self.seq
    }
    #[doc(hidden)]
    pub fn ts_seq_mut(&mut self) -> &mut u64 {
        &mut self.seq
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl IdCalc {
    #[doc(hidden)]
    pub fn ts_needs_full_calc(&self) -> bool {
        self.needs_full_calc
    }
    #[doc(hidden)]
    pub fn ts_needs_full_calc_mut(&mut self) -> &mut bool {
        &mut self.needs_full_calc
    }

    #[doc(hidden)]
    pub fn ts_removes_calc_chain(&self) -> bool {
        self.removes_calc_chain
    }
    #[doc(hidden)]
    pub fn ts_removes_calc_chain_mut(&mut self) -> &mut bool {
        &mut self.removes_calc_chain
    }

    #[doc(hidden)]
    pub fn ts_strips(&self) -> &Vec<(SheetId, RowId, ColId)> {
        &self.strips
    }
    #[doc(hidden)]
    pub fn ts_strips_mut(&mut self) -> &mut Vec<(SheetId, RowId, ColId)> {
        &mut self.strips
    }
}

// ADR-0040 D3.3: constructor for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl OpInput {
    #[doc(hidden)]
    pub fn ts_new(sheet: usize, kind: OpKind) -> Self {
        Self { sheet, kind }
    }
}

// ADR-0040 D3.3: constructor for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl<S> NameEdit<S> {
    #[doc(hidden)]
    pub fn ts_new(name: String, formula: String, scope: Option<S>, comment: Option<String>, hidden: Option<bool>, clear_comment: bool) -> Self {
        Self { name, formula, scope, comment, hidden, clear_comment }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_temporal_calls_write_content_and_number_format_fields() {
        let date = ExcelDateTime::from_ymd(2026, 12, 1).unwrap();
        for call in [
            CellCall::DateTimeKind(date, DateKind::Date),
            CellCall::Duration(25.0 / 24.0),
        ] {
            assert_eq!(fields(&call), &[Field::Content, Field::Style(StyleGroup::NumFmt)]);
        }
    }
}
