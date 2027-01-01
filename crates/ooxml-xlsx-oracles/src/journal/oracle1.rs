//! Oracle 1 before save (ADR-0024 "Test oracles" 1 (i) and (iii), the task's
//! §5): a random sequence of keyed ops applied by the sequential API and
//! through the Journal's shadow gives equal projections, with equal
//! refusals and a Journal that a refusal leaves untouched.

use std::collections::HashMap;

use proptest::prelude::*;

use super::fixtures::{
    group_workbook, oracle_workbook, out_of_order_dependent_workbook, position_workbook_flat,
};
use super::model::{Axis, StructOp};
use super::*;
use super::{barrier, barrier2};
use crate::lib_journal::op::{BarrierCall, CfMode, ColCall, OpKind, RowCall, WriteValue};
use crate::{CfOperator, Link, LinkOptions, Rule, RuleKind, Validation};
use crate::workbook::ApplyStep;
use crate::lib_journal::project::{self, BaseCell, Val as PVal};

mod moves;
mod table;
mod mutants;
mod dt79;
mod spill;

#[derive(Clone, Copy, Debug)]
pub(super) enum Fx {
    Oracle(&'static str),
    Group,
    /// `Sheet2` depends on `Sheet1!A1` and has its rows out of order.
    OutOfOrder,
    /// The oracle workbook plus a style-sensitive `E1 = CELL("format",A1)`
    /// with a cache (J1f).
    Sensitive,
    /// Position-dependent formulas, whole-column and whole-row references,
    /// a named range and a 3-D range (J2h, round 8 M6).
    Position,
    /// `Oracle("A1:C5")` with a threaded comment on `B2` (oracle 11's `Thread`): a copy of
    /// `Sheet1` draws GUIDs (ADR-0031 C1).
    Thread,
    /// ADR-0041: a block with references to it (F, X, U and E ones, a shared group, names, a CF and a DV
    /// formula, hyperlinks), `move_range.rs`'s [`super::move_range::move_workbook`].
    Move,
}

impl Fx {
    pub(super) fn bytes(self) -> Vec<u8> {
        match self {
            Fx::Oracle(dim) => oracle_workbook(dim),
            Fx::Group => group_workbook("A1:H6"),
            Fx::OutOfOrder => out_of_order_dependent_workbook(),
            Fx::Sensitive => super::normalized::sensitive_workbook(),
            Fx::Position => position_workbook_flat(),
            Fx::Thread => super::barrier2::thread_base(),
            Fx::Move => super::move_range::move_workbook(),
        }
    }

    /// Cells that keys repeat on, `Sheet1`.
    fn hot(self) -> &'static [&'static str] {
        match self {
            Fx::Oracle(_) | Fx::Thread => &["B5", "C3", "C1", "A3", "D7", "B6", "C4", "D1", "D2"],
            Fx::Group => &["C2", "D2", "E3", "C3", "G2", "G3", "A2"],
            Fx::OutOfOrder => &["A1", "A1", "B1", "A2"],
            Fx::Sensitive => &["A1", "C1", "E1", "A3", "A5", "C3", "D1", "B5", "C2"],
            Fx::Position => &["A1", "A2", "A8", "B1", "C1", "B5", "C2", "A4"],
            Fx::Move => &["B2", "C3", "E1", "A2", "F3", "B3", "C2", "H1"],
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum Where {
    Hot(usize),
    Grid(u32, u32),
    Sheet2(u32, u32),
    /// The sheet at a position: [`copy_writes_s`]'s source (#826).
    Sheet(usize, u32, u32),
    /// The sheet at a position: [`copy_writes_s`]'s copy (#817, #826).
    Copy(usize, u32, u32),
    Earlier(usize),
}

#[derive(Clone, Debug)]
pub(super) enum Lit {
    Number(f64),
    Str(&'static str),
    Inline(&'static str),
    Rich(bool),
    /// ADR-0039 RT: `CellCall::RichStringDeclared`.
    RichDecl(bool),
    Bool(bool),
    Error(&'static str),
    DateTime,
    Formula(&'static str),
    OwnFormula,
    RemoveFormula,
    ClearValue,
    Dynamic(&'static str),
    /// ADR-0039 A-write: a static array over `rows x cols` more cells than the anchor.
    Array(&'static str, u32, u32),
}

#[derive(Clone, Debug)]
pub(super) enum Value {
    Revert,
    Repeat,
    Lit(Lit),
}

#[derive(Clone, Debug)]
pub(super) enum StyleK {
    Font(bool),
    Fill(bool),
    Border,
    Align(bool),
    NumFmt(bool),
    Format,
    Index(u32),
    /// An `xf` created earlier in the case: `base_xf_count + k` (P2).
    Session(u32),
    Named(bool),
    /// ADR-0039 G-W5: `true` a bold font with no name/size, `false` an italic one declaring only `sz`.
    DeclaredFont(bool),
    /// ADR-0039 N: the named style `Gen{k}` that `BGen::NamedStyle(k)` adds (a refusal when it does not exist yet).
    NamedGen(u8),
}

#[derive(Clone, Debug)]
pub(super) enum WVal {
    Number(f64),
    Str(&'static str),
    Formula(&'static str),
    Remove,
    ClearValue,
    // the rest of `CellWrite` (U4b-2)
    Iso(&'static str),
    DateTime,
    Duration(f64),
    Error(&'static str),
    Bool(bool),
    Clear,
}

#[derive(Clone, Debug)]
pub(super) enum GenOp {
    Content(Where, Value),
    Write(Vec<(Where, WVal)>, bool),
    /// `write_cells` with `groups` (U4b-2): the post-drop batch of a
    /// `write_changed_cells`, which replaces whole shared groups.
    Groups(Vec<(Where, WVal)>),
    /// A `groups` batch over a block of the group fixture (`C2:E3` is its
    /// shared group): `kind` picks the whole group, a row of it, the group
    /// and a neighbour, or two cells of it; `write` writes numbers, else
    /// `ClearValue` (a `clear_range` batch).
    Block { kind: u8, write: bool },
    Style(Where, StyleK),
    TwoHalf(Where, u8),
    Bait(u8),
    /// A shared-string round trip on a fixed cell: odd occurrences write
    /// the cell away to a shared string, even ones write the Base value
    /// back, so a case with two fires a full write-back restore on
    /// `shared` (Oracle) or `value` (Group).
    SharedBait,
    RowCol(Rc),
    /// A barrier op (J1c1): the call and the indices into the tables of
    /// `Resolver::barrier`.
    Barrier(BGen),
    /// A row or column insert or delete (J2h; drawn only under
    /// `STRUCTURAL_OPS`).
    Structural(SGen),
    /// A sheet op (J2e): add, delete an appended sheet, or rename. The
    /// dedicated Move generator tracks Base sheet identity without additions.
    SheetOp(SheetG),
    /// A defined-name edit or a print-reference list (ADR-0031 §3, unit N).
    Names(NameG),
    /// A table rename, or what one needs around it (ADR-0031 §5, unit R).
    Table(TableG),
    /// A move of a block of cells within a sheet (ADR-0041 § 3).
    Move(MoveG),
}

/// One `move_range`, drawn by kind, a block and an offset: the blocks and offsets hit each refusal
/// of ADR-0041 1.4 on the fixtures (merges, shared groups, threaded comments, tables) and `D`
/// overlapping `S` in every direction (a small offset on a block of up to 4 x 4 cells).
#[derive(Clone, Debug)]
pub(super) struct MoveG {
    sheet: u8,
    kind: u8,
    r: u8,
    c: u8,
    h: u8,
    w: u8,
    dr: i8,
    dc: i8,
    translate: bool,
}

impl MoveG {
    pub(super) fn input(&self) -> OpInput {
        let (r, c) = (u32::from(self.r % 9), u32::from(self.c % 9));
        let (mut first, mut last) = (CellIndex { row: r, col: c }, CellIndex { row: r + u32::from(self.h % 4), col: c + u32::from(self.w % 4) });
        let (mut rows, mut cols) = (i32::from(self.dr % 5), i32::from(self.dc % 5));
        match self.kind % 8 {
            // a block moved to the sheet's last row (kept on it), or one past it (`OutOfSheet`)
            4 => rows = 1_048_575 - last.row as i32 + i32::from(self.dr % 2 == 0),
            // above or left of the sheet
            5 => {
                if self.dr % 2 == 0 {
                    rows = -(first.row as i32) - 1;
                } else {
                    cols = -(first.col as i32) - 1;
                }
            }
            // a whole column, a whole row (the exception of rule 2.1)
            6 => {
                (first.row, last.row) = (0, 1_048_575);
                (rows, cols) = (0, i32::from(self.dc % 3) + 1);
            }
            7 => {
                (first.col, last.col) = (0, 16_383);
                (rows, cols) = (i32::from(self.dr % 3) + 1, 0);
            }
            _ => {}
        }
        OpInput::ts_new(usize::from(self.sheet % 2), OpKind::MoveRange { range: crate::CellRange { first, last }, rows, cols, translate: self.translate })
    }
}

pub(super) fn move_g_s() -> impl Strategy<Value = MoveG> {
    (any::<u8>(), any::<u8>(), any::<u8>(), any::<u8>(), any::<u8>(), any::<u8>(), any::<i8>(), any::<i8>(), any::<bool>())
        .prop_map(|(sheet, kind, r, c, h, w, dr, dc, translate)| MoveG { sheet: u8::from(sheet % 4 == 0), kind, r, c, h, w, dr, dc, translate })
}

/// A table rename (ADR-0031 §5, unit R), or the table and the structured-reference formula
/// one needs around it, drawn by kind and indices into the tables of [`TableG::input`].
#[derive(Clone, Debug)]
pub(super) struct TableG {
    kind: u8,
    which: u8,
    new: u8,
}

/// The tables a rename names: the two this generator adds (`Tq0` with headers, `Tq1` without),
/// `Tq0` renamed, `bgen`'s first table, and one that does not exist.
const TABLE_TABLES: [&str; 7] = ["Tq0", "Tq0", "Tq0", "Tr", "Tq1", "Table1", "Nope"];
/// New table names: fresh ones, a case change, the same name, a defined name, an invalid one.
const TABLE_NEW: [&str; 7] = ["Tr", "Ts", "TQ0", "Tq0", "Tr", "MyRange", "1bad"];
/// Old column names: the defaults `add_table` gives, a renamed one, a case change, a missing one.
const TABLE_OLD_COLS: [&str; 6] = ["Column1", "Column2", "Qty", "Column1", "column2", "Nope"];
/// New column names: fresh, a case change, the same, a taken one, an empty one (refused).
const TABLE_COLS: [&str; 6] = ["Qty", "Rate", "COLUMN1", "Column2", "Column1", ""];

impl TableG {
    /// The op that adds `Tq0` (first in a case with a table op).
    pub(super) fn adding() -> Self {
        TableG { kind: 0, which: 0, new: 0 }
    }

    pub(super) fn input(&self) -> OpInput {
        use crate::lib_journal::op::TableCall;
        let table = TABLE_TABLES[usize::from(self.which) % TABLE_TABLES.len()].to_owned();
        let col = |k: u8| TABLE_COLS[usize::from(k) % TABLE_COLS.len()].to_owned();
        match self.kind % 8 {
            // `Tq0` (headers `Column1`..) beside the fixtures' cells, `Tq1` without a header row
            // (a case with a table op starts with adding `Tq0`, see `with_table`)
            0 => {
                let headers = self.which.is_multiple_of(2);
                let range = if headers { "J1:K3" } else { "J7:K8" };
                let t = crate::Table::new(crate::CellRange::parse(range).unwrap()).name(if headers { "Tq0" } else { "Tq1" }).header_row(headers);
                barrier::barrier(0, None, BarrierCall::AddTable(t))
            }
            1..=3 => OpInput::ts_new(0, OpKind::Table(TableCall::Rename { old: table, new: TABLE_NEW[usize::from(self.new) % TABLE_NEW.len()].to_owned() })),
            4..=6 => OpInput::ts_new(0, OpKind::Table(TableCall::RenameColumn { table, old: TABLE_OLD_COLS[usize::from(self.which / 7) % TABLE_OLD_COLS.len()].to_owned(), new: col(self.new) })),
            // a formula the renames rewrite (and an `Everything` one they strip)
            _ => {
                let text = ["SUM(Tq0[Column1])", "ROWS(INDIRECT(\"Tq0[Column1]\"))", "Tq0[[#Headers],[Column2]]&\"x\""][usize::from(self.new) % 3];
                c1(["G1", "G2", "D10"][usize::from(self.which) % 3], CellCall::Formula(text.into()))
            }
        }
    }
}

/// A case that draws a table op starts with adding `Tq0`, so its renames find a table.
fn with_table(mut ops: Vec<GenOp>) -> Vec<GenOp> {
    if ops.iter().any(|op| matches!(op, GenOp::Table(_))) {
        ops.insert(0, GenOp::Table(TableG::adding()));
    }
    ops
}

pub(super) fn table_g_s() -> impl Strategy<Value = TableG> {
    (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(kind, which, new)| TableG { kind, which, new })
}

/// One name op, drawn by kind and indices into the tables of [`NameG::input`].
#[derive(Clone, Debug)]
pub(super) struct NameG {
    kind: u8,
    which: u8,
    scope: u8,
}

/// Name texts: the position fixture's `MyRange`, new names (`NewN` is the one a
/// test fixture's formula already uses), and one that is not a valid name.
const NAME_NAMES: [&str; 5] = ["MyRange", "Nn", "NewN", "myrange", "1bad"];
/// Definitions: ranges of both sheets, a constant, a removal, one naming another name.
const NAME_FORMULAS: [&str; 6] = ["Sheet1!$A$1:$A$2", "Sheet1!$A$2:$A$5", "Sheet2!$A$1", "7", "", "MyRange"];
/// Print references (the first is an empty list: a removal).
const PRINT_REFS: [&[&str]; 4] = [&[], &["Sheet1!$A$1:$C$4"], &["Sheet1!$A$1:$B$2", "Sheet1!$D$1:$D$3"], &["Sheet1!$1:$1"]];

impl NameG {
    pub(super) fn input(&self) -> OpInput {
        use crate::lib_journal::op::{NameCall, NameEdit};
        let w = usize::from(self.which);
        // scope 2 is out of range on the two-sheet fixtures (the setter's refusal)
        let scope = match self.scope % 4 {
            0 | 1 => None,
            2 => Some(0),
            _ => Some(1 + usize::from(self.scope / 4 % 2)),
        };
        let edit = |k: usize| NameEdit::ts_new(NAME_NAMES[k % NAME_NAMES.len()].to_owned(), NAME_FORMULAS[(k / 5) % NAME_FORMULAS.len()].to_owned(), scope, (k % 7 == 3).then(|| "c".to_owned()), match k % 11 {
                4 => Some(true),
                8 => Some(false),
                _ => None,
            }, k % 13 == 5);
        match self.kind % 6 {
            0..=2 => OpInput::ts_new(0, OpKind::Names(NameCall::Set { edits: vec![edit(w)] })),
            // a batch of two
            3 => OpInput::ts_new(0, OpKind::Names(NameCall::Set { edits: vec![edit(w), edit(w / 3 + 1)] })),
            _ => OpInput::ts_new(usize::from(self.scope % 3 == 2), OpKind::Names(NameCall::PrintRefs {
                    titles: self.kind % 6 == 5,
                    formulas: PRINT_REFS[w % PRINT_REFS.len()].iter().map(|&f| f.to_owned()).collect(),
                })),
        }
    }
}

pub(super) fn name_g_s() -> impl Strategy<Value = NameG> {
    (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(kind, which, scope)| NameG { kind, which, scope })
}

/// One sheet op, drawn by kind and a name index.
#[derive(Clone, Debug)]
pub(super) struct SheetG {
    kind: u8,
    which: u8,
    name: u8,
}

const SHEET_NAMES: [&str; 5] = ["Extra", "Renamed", "A B", "Sheet2", "Extra2"];

/// The names a copy takes (ADR-0031 C1): fresh ones, and a taken one (refused).
const COPY_NAMES: [&str; 4] = ["Cp", "Cq", "Cr", "sheet1"];

/// The kind of [`copy_writes_s`]'s copy (a copy, `% 10 == 8`), which takes the name "Cb" that no
/// other copy takes, so an earlier copy never makes it refused (PR #831 m1). `sheet_g_s` never
/// draws it (it draws 238 for it, the same call).
const BLOCK_COPY: u8 = 248;

impl SheetG {
    /// The call against the Journal's sheets now (`None`: nothing to do). Only a sheet the
    /// session made (an add or a copy: a `New` id) is deleted.
    pub(super) fn input(&self, j: &Journal) -> Option<OpInput> {
        use crate::lib_journal::op::{DeleteMode, SheetCall};
        let names: Vec<String> = j.shadow().sheet_names().map(str::to_owned).collect();
        let n = names.len();
        let name = SHEET_NAMES[usize::from(self.name) % SHEET_NAMES.len()].to_owned();
        let call = match self.kind % 10 {
            // a copy of any sheet (a Base sheet, an added one, an earlier copy; a chart sheet is
            // refused) to any position (ADR-0031 C1)
            8 | 9 => SheetCall::Copy {
                source: usize::from(self.which) % n,
                new_name: if self.kind == BLOCK_COPY { "Cb" } else { COPY_NAMES[usize::from(self.name / 5) % COPY_NAMES.len()] }.to_owned(),
                position: usize::from(self.name) % (n + 1),
            },
            0..=2 => SheetCall::Add { name, position: n, id: None },
            // a chart sheet over `Sheet1!A1:A3` (J3e-a: owner decisions 4 and 5 of 2026-12-03; the
            // comparison allows the net-zero cache difference and judges the chart against
            // `save(prefix)`, see `Pair::check_chart_over_saved_prefix`)
            3 => {
                // constants, formulas with caches (`A1*2`, `SUM(A1:A3)`), an array's results
                let src = ["Sheet1!$A$1:$A$3", "Sheet1!$C$1:$C$3", "Sheet1!$G$2:$G$3"][usize::from(self.which) % 3];
                let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values(src));
                SheetCall::AddChart { name, chart: Box::new(chart), position: n }
            }
            // a sheet the session made only
            4 | 5 if n > 2 && matches!(j.sheet_id(n - 1), crate::lib_journal::ids::SheetId::New(_)) => SheetCall::Delete {
                name: names[n - 1].clone(),
                mode: [DeleteMode::Lenient, DeleteMode::Strict, DeleteMode::AllowEmpty][usize::from(self.which) % 3],
            },
            4 | 5 => return None,
            _ => SheetCall::Rename { name: names[usize::from(self.which) % n].clone(), new_name: name },
        };
        Some(OpInput::ts_new(0, OpKind::Sheet(call)))
    }
}

fn sheet_g_s() -> impl Strategy<Value = SheetG> {
    (any::<u8>(), any::<u8>(), any::<u8>())
        .prop_map(|(kind, which, name)| SheetG { kind: if kind == BLOCK_COPY { kind - 10 } else { kind }, which, name })
}

/// What a coverage test draws more often than the oracles do (#791): its arm of the structural
/// slot (and the slot itself), or only the Thread fixture. What the test counts is then drawn
/// well above its floor, so adding or reweighting another arm does not push it under. The focused
/// tests floor what follows a draw (accepted, refused, inherited marks, GUIDs, B2's path);
/// `the_oracles_generators_draw_every_arm` floors how often the oracles' own generators draw
/// each arm (PR #805 M1).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Focus {
    Structural,
    Copy,
    Names,
    TabColor,
    Table,
    Move,
    Thread,
}

/// A structural op or a sheet op (`focus`: that arm's weight times 6).
fn struct_or_sheet_s(focus: Option<Focus>) -> impl Strategy<Value = GenOp> {
    let w = |arm, n: u32| if focus == Some(arm) { n * 6 } else { n };
    prop_oneof![
        w(Focus::Structural, 3) => sgen_s().prop_map(GenOp::Structural),
        1 => sheet_g_s().prop_map(GenOp::SheetOp),
        // `copy_sheet` (ADR-0031 C1), apart from the other sheet ops so a case draws one often
        w(Focus::Copy, 1) => sheet_g_s().prop_map(|g| GenOp::SheetOp(SheetG { kind: 8 + g.kind % 2, ..g })),
        w(Focus::Names, 1) => name_g_s().prop_map(GenOp::Names),
        w(Focus::TabColor, 1) => tab_color_s(),
        w(Focus::Table, 2) => table_g_s().prop_map(GenOp::Table),
        w(Focus::Move, 2) => move_g_s().prop_map(GenOp::Move),
    ]
}

/// One structural op, drawn small and biased to the fixtures' boundaries.
#[derive(Clone, Debug)]
pub(super) struct SGen {
    /// The sheet's position: 0 or 1, or `copy_writes_s`'s copy (#826).
    sheet: usize,
    row: bool,
    insert: bool,
    at: u32,
    count: u32,
}

impl SGen {
    fn op(&self) -> StructOp {
        StructOp {
            sheet: self.sheet,
            axis: if self.row { Axis::Row } else { Axis::Col },
            insert: self.insert,
            at: self.at,
            count: self.count,
        }
    }
}

fn sgen_s() -> impl Strategy<Value = SGen> {
    (any::<bool>(), any::<bool>(), any::<bool>(), 0u32..10, 1u32..=3).prop_map(
        |(sheet2, row, insert, at, count)| SGen { sheet: usize::from(sheet2 && at % 3 == 0), row, insert, at, count },
    )
}

/// One barrier call, drawn by index (`r` into [`RANGES`], the rest into the
/// small tables of `Resolver::barrier`).
#[derive(Clone, Debug)]
pub(super) enum BGen {
    Merge(u8),
    MergeClearing(u8),
    Unmerge(u8),
    Link { r: u8, kind: u8, text: u8 },
    RemoveLink(u8),
    Validation { r: u8, kind: u8 },
    RemoveValidation(u8),
    Cf { r: u8, mode: u8, dxf: u8 },
    Filter(u8),
    RemoveFilter,
    Dxf(u8),
    /// ADR-0039 N: `add_named_style` of `named_spec(k)`.
    NamedStyle(u8),
    // ---- J1c2 ----
    Spark(u8),
    Note { cell: u8, kind: u8 },
    Thread(u8),
    Image { kind: u8, at: u8 },
    Table { kind: u8, r: u8 },
    /// A table named `Alpha{k}` with display name `Beta{k}` (kind 0), styled (1) or removed (2) by the display name.
    DispTable { kind: u8, k: u8 },
    Break { kind: u8, n: u8 },
    View(u8, u8),
    State { sheet2: bool, s: u8 },
    Prot(u8),
    /// `set_tab_color_attributes` (ADR-0031 T): the sheet (2 is out of range on the two-sheet
    /// fixtures) and an index into [`TAB_COLORS`].
    TabColor { sheet: u8, k: u8 },
    /// ADR-0039 G-W7: `set_active_sheet` of sheet 0 or 1 (refused when it is hidden).
    Active(bool),
}

/// The attribute lists the tab colour op draws: a removal, two colours, a theme colour, a list
/// with a repeated key (the first is taken), and an invalid key (the call's refusal), and a
/// theme colour without the tint (fewer keys than the current colour: logged). A small table, so
/// the same colour is drawn again (the no-op rule).
const TAB_COLORS: [&[(&str, &str)]; 7] = [
    &[],
    &[("rgb", "FF00FF00")],
    &[("rgb", "FFFF0000")],
    &[("theme", "4"), ("tint", "0.5")],
    &[("theme", "4")],
    &[("rgb", "FF00FF00"), ("rgb", "FF0000FF")],
    &[("bad", "1")],
];

/// One tab colour op, drawn into the structural slot (ADR-0031 §9).
fn tab_color_s() -> impl Strategy<Value = GenOp> {
    (prop_oneof![3 => Just(0u8), 2 => Just(1u8), 1 => Just(2u8)], 0u8..TAB_COLORS.len() as u8)
        .prop_map(|(sheet, k)| GenOp::Barrier(BGen::TabColor { sheet, k }))
}

/// Cells the note and image calls draw (a missing cell, a merged one, an
/// existing one).
const NOTE_CELLS: [&str; 5] = ["A1", "C3", "D10", "B4", "H1"];

/// The `BGen::Thread` draw that names `B2` on [`Fx::Thread`] (#761); past [`NOTE_CELLS`].
const THREAD_B2: u8 = NOTE_CELLS.len() as u8;

/// The table a generated table op names: `r < 6` by its generated name,
/// otherwise (r >= 6) by a display name that differs from the name.
fn table_ref(r: u8) -> String {
    if r >= 6 { format!("Disp{}", r % 3) } else { format!("Table{}", r % 3 + 1) }
}

/// Ranges the table calls draw: a free area, an existing header text, a
/// range over numbers, one beside the merge, a totals-row one.
const TABLE_RANGES: [&str; 6] = ["E1:G4", "B1:B3", "A1:C5", "H7:J9", "E1:E4", "G1:G2"];

/// Ranges and `sqref`s the barrier ops draw: merges and hidden values of
/// both fixtures, a missing cell outside the dimension, lower case and `$`
/// spellings, several ranges, and a text that does not parse.
const RANGES: [&str; 14] = [
    "B3:C3", "B5:C5", "A1:B2", "B4:C4", "D10", "A6:B6", "C2:E3", "A1:A3", "B1:B2", "D2:E2",
    "a1:a3", "$A$1:A3 C1:C2", "G2:G3", "A1:",
];

/// A row or column property op (values are indices into the tables in `resolve`).
#[derive(Clone, Debug)]
pub(super) struct Rc {
    sheet2: bool,
    row: bool,
    /// rows `0..9`, columns `0..6`
    first: u32,
    len: u32,
    /// `0..100`: below 2 a full-width range, below 7 `first > last`
    shape: u8,
    prop: u8,
    val: u8,
}

/// `(op index, step selector, panic)`: the fault is injected before that op
/// (`fault-injection` only).
type Fault = Option<(usize, u8, bool)>;

/// Faults waiting for a turn: each case attempts the front fault (its own
/// joins the back), and an unfired fault rotates to the back, so a fault
/// waiting on a rare op never starves the rest.
pub(super) type FaultQueue = std::collections::VecDeque<(usize, u8, bool)>;

#[derive(Clone, Debug)]
pub(super) struct Case {
    pub(super) fx: Fx,
    pub(super) ops: Vec<GenOp>,
    fault: Fault,
}

impl Case {
    /// The case's first `k` ops, without a fault: what oracle 8 compares a
    /// truncated Journal with.
    pub(super) fn prefix(&self, k: usize) -> Case {
        Case { fx: self.fx, ops: self.ops[..k.min(self.ops.len())].to_vec(), fault: None }
    }

    pub(super) fn len(&self) -> usize {
        self.ops.len()
    }
}

fn where_s() -> impl Strategy<Value = Where> {
    prop_oneof![
        40 => (0usize..9).prop_map(Where::Hot),
        15 => (0u32..7, 0u32..8).prop_map(|(r, c)| Where::Grid(r, c)),
        10 => (0u32..2, 0u32..2).prop_map(|(r, c)| Where::Sheet2(r, c)),
        35 => (0usize..64).prop_map(Where::Earlier),
    ]
}

fn lit_s() -> impl Strategy<Value = Lit> {
    prop_oneof![
        15 => prop::sample::select(vec![1.0, 2.0, 3.0, 7.0, 5.0, 0.5, -3.25, 1e10, 100.0]).prop_map(Lit::Number),
        8 => prop::sample::select(vec!["x", "m", "y", "abc", "  pad ", "é"]).prop_map(Lit::Str),
        3 => prop::sample::select(vec!["x", "  pad "]).prop_map(Lit::Inline),
        3 => (0u8..4).prop_map(|k| if k < 2 { Lit::Rich(k == 1) } else { Lit::RichDecl(k == 3) }),
        3 => any::<bool>().prop_map(Lit::Bool),
        3 => prop::sample::select(vec!["#N/A", "#DIV/0!", "#BAD"]).prop_map(Lit::Error),
        3 => Just(Lit::DateTime),
        3 => prop::sample::select(vec!["A1*2", "SUM(A1:A3)", "1+1", "1+", "B5*2"]).prop_map(Lit::Formula),
        2 => Just(Lit::OwnFormula),
        2 => Just(Lit::RemoveFormula),
        3 => Just(Lit::ClearValue),
        4 => prop::sample::select(vec!["1+1", "_xlfn.SEQUENCE(3)", "1+"]).prop_map(Lit::Dynamic),
        4 => (prop::sample::select(vec!["X1:X3+1", "1+1", "1+", "A1:A3*2", "SUM(B1:C2)"]), 0u32..3, 0u32..3)
            .prop_map(|(t, r, c)| Lit::Array(t, r, c)),
    ]
}

fn value_s() -> impl Strategy<Value = Value> {
    prop_oneof![
        35 => Just(Value::Revert),
        15 => Just(Value::Repeat),
        50 => lit_s().prop_map(Value::Lit),
    ]
}

fn style_s() -> impl Strategy<Value = StyleK> {
    prop_oneof![
        any::<bool>().prop_map(StyleK::Font),
        any::<bool>().prop_map(StyleK::Fill),
        Just(StyleK::Border),
        any::<bool>().prop_map(StyleK::Align),
        any::<bool>().prop_map(StyleK::NumFmt),
        Just(StyleK::Format),
        prop::sample::select(vec![0u32, 1, 2, 3, 99]).prop_map(StyleK::Index),
        (0u32..3).prop_map(StyleK::Session),
        any::<bool>().prop_map(StyleK::Named),
        any::<bool>().prop_map(StyleK::DeclaredFont),
        (0u8..3).prop_map(StyleK::NamedGen), // ADR-0039 N
    ]
}

fn wval_s() -> impl Strategy<Value = WVal> {
    prop_oneof![
        3 => prop::sample::select(vec![1.0, 7.0, 0.5]).prop_map(WVal::Number),
        2 => prop::sample::select(vec!["x", "abc"]).prop_map(WVal::Str),
        2 => prop::sample::select(vec!["A1*2", "1+1"]).prop_map(WVal::Formula),
        1 => Just(WVal::Remove),
        1 => Just(WVal::ClearValue),
    ]
}

/// Every kind of `WriteValue` (U4b-2), for the `groups` batches. (No
/// `FormulaWithResult`: the Journal does not take a call that supplies a
/// cache, ADR-0024 J1a (a).)
fn wval_all_s() -> impl Strategy<Value = WVal> {
    prop_oneof![
        4 => wval_s(),
        1 => Just(WVal::Iso("2024-01-02T03:04:05.000Z")),
        1 => Just(WVal::DateTime),
        1 => prop::sample::select(vec![0.5, 2.0]).prop_map(WVal::Duration),
        1 => prop::sample::select(vec!["#N/A", "#DIV/0!"]).prop_map(WVal::Error),
        1 => any::<bool>().prop_map(WVal::Bool),
        1 => Just(WVal::Clear),
    ]
}

fn write_value(v: &WVal) -> WriteValue {
    match v {
        WVal::Number(n) => WriteValue::Number(*n),
        WVal::Str(s) => WriteValue::String((*s).into()),
        WVal::Formula(t) => WriteValue::Formula((*t).into()),
        WVal::Remove => WriteValue::RemoveFormula,
        WVal::ClearValue => WriteValue::ClearValue,
        WVal::Iso(s) => WriteValue::IsoDate((*s).into()),
        WVal::DateTime => WriteValue::DateTime(date(), crate::DateKind::Date),
        WVal::Duration(d) => WriteValue::Duration(*d),
        WVal::Error(e) => WriteValue::Error((*e).into()),
        WVal::Bool(b) => WriteValue::Bool(*b),
        WVal::Clear => WriteValue::Clear,
    }
}

fn rc_s() -> impl Strategy<Value = Rc> {
    (
        0u32..10,
        any::<bool>(),
        0u32..9,
        1u32..=3,
        0u8..100,
        0u8..3,
        0u8..4,
    )
        .prop_map(|(s, row, first, len, shape, prop, val)| Rc {
            sheet2: s == 0,
            row,
            first: if row { first } else { first % 6 },
            len,
            shape,
            prop,
            val,
        })
}

fn op_s() -> BoxedStrategy<GenOp> {
    let keyed = keyed_op_s();
    // structural ops about 1 in 5 (ADR-0024 oracle 1, generator), once the
    // Journal runs them
    if super::STRUCTURAL_OPS {
        prop_oneof![4 => keyed, 1 => struct_or_sheet_s(None)].boxed()
    } else {
        keyed.boxed()
    }
}

fn keyed_op_s() -> impl Strategy<Value = GenOp> {
    prop_oneof![
        42 => (where_s(), value_s()).prop_map(|(w, v)| GenOp::Content(w, v)),
        8 => (prop::collection::vec((where_s(), wval_s()), 1..=3), 0u32..10).prop_map(|(c, d)| GenOp::Write(c, d == 0)),
        4 => prop::collection::vec((where_s(), wval_all_s()), 1..=3).prop_map(GenOp::Groups),
        4 => (0u8..4, any::<bool>()).prop_map(|(kind, write)| GenOp::Block { kind, write }),
        26 => (where_s(), style_s()).prop_map(|(w, s)| GenOp::Style(w, s)),
        12 => (where_s(), 0u8..6).prop_map(|(w, k)| GenOp::TwoHalf(w, k)),
        7 => (0u8..5).prop_map(GenOp::Bait),
        7 => Just(GenOp::SharedBait),
        8 => rc_s().prop_map(GenOp::RowCol),
        14 => bgen_s().prop_map(GenOp::Barrier),
        // PR #548 round 2 m1: tables whose display name differs from the name, added, then
        // styled or removed by the display name, are drawn often enough that the default-count
        // oracle kills a table cached by its name (`table_display_name_mutant_is_killed_by_generated_cases`)
        5 => (prop_oneof![4 => Just(0u8), 1 => Just(1u8), 1 => Just(2u8)], 0u8..2)
            .prop_map(|(kind, k)| GenOp::Barrier(BGen::DispTable { kind, k })),
    ]
}

fn bgen_s() -> impl Strategy<Value = BGen> {
    prop_oneof![40 => bgen1_s(), 27 => bgen2_s()]
}

fn bgen1_s() -> impl Strategy<Value = BGen> {
    let r = 0u8..RANGES.len() as u8;
    prop_oneof![
        4 => r.clone().prop_map(BGen::Merge),
        5 => r.clone().prop_map(BGen::MergeClearing),
        3 => r.clone().prop_map(BGen::Unmerge),
        6 => (r.clone(), 0u8..5, 0u8..3).prop_map(|(r, kind, text)| BGen::Link { r, kind, text }),
        2 => r.clone().prop_map(BGen::RemoveLink),
        5 => (r.clone(), 0u8..5).prop_map(|(r, kind)| BGen::Validation { r, kind }),
        2 => r.clone().prop_map(BGen::RemoveValidation),
        6 => (r.clone(), 0u8..3, 0u8..6).prop_map(|(r, mode, dxf)| BGen::Cf { r, mode, dxf }),
        3 => r.prop_map(BGen::Filter),
        1 => Just(BGen::RemoveFilter),
        3 => (0u8..3).prop_map(BGen::Dxf),
        3 => (0u8..4).prop_map(BGen::NamedStyle), // ADR-0039 N
    ]
}

/// The J1c2 barrier ops.
fn bgen2_s() -> impl Strategy<Value = BGen> {
    prop_oneof![
        2 => (0u8..3).prop_map(BGen::Spark),
        4 => (0u8..5, 0u8..3).prop_map(|(cell, kind)| BGen::Note { cell, kind }),
        1 => (0u8..5).prop_map(BGen::Thread),
        2 => (0u8..2, 0u8..5).prop_map(|(kind, at)| BGen::Image { kind, at }),
        5 => (0u8..4, 0u8..9).prop_map(|(kind, r)| BGen::Table { kind, r }),
        3 => (0u8..3, 0u8..8).prop_map(|(kind, n)| BGen::Break { kind, n }),
        5 => (0u8..9, 0u8..2).prop_map(|(a, b)| BGen::View(a, b)),
        2 => (any::<bool>(), 0u8..3).prop_map(|(sheet2, s)| BGen::State { sheet2, s }),
        // the weight comes out of `Prot`'s 3, so the others' draws keep their place in the stream
        1 => (0u8..4).prop_map(BGen::Prot),
        // the same draw shape as `Prot`'s, so the rest of the stream is unchanged
        2 => (0u8..4).prop_map(|k| BGen::Active(k % 2 == 1)),
    ]
}

#[cfg(feature = "fault-injection")]
fn fault_s() -> impl Strategy<Value = Fault> {
    prop_oneof![
        2 => Just(None),
        1 => (
            0usize..32,
            // the rarely reachable steps are chosen more often
            prop_oneof![1 => Just(0u8), 6 => Just(1u8), 2 => Just(2u8), 2 => Just(3u8), 1 => Just(4u8), 1 => Just(5u8), 4 => Just(6u8)],
            0u8..4
        )
            .prop_map(|(i, k, p)| Some((i, k, p == 0))),
    ]
}

#[cfg(not(feature = "fault-injection"))]
fn fault_s() -> impl Strategy<Value = Fault> {
    Just(None)
}

/// Oracle 1's ops over the style-sensitive fixture.
pub(super) fn sensitive_case_s() -> impl Strategy<Value = Case> {
    (prop::collection::vec(op_s(), 1..=32), fault_s())
        .prop_map(|(ops, fault)| Case { fx: Fx::Sensitive, ops, fault })
}

/// The shrunk case of `truncate.txt`'s Thread seed (`dfb30f1e…`), which the Thread fixture's
/// draws no longer make since #761: a copy (to the first position) among reverts.
pub(super) fn thread_copy_revert_case() -> Case {
    let revert = || GenOp::Content(Where::Hot(0), Value::Revert);
    let mut ops = vec![revert(), revert(), GenOp::SheetOp(SheetG { kind: 8, which: 138, name: 0 })];
    ops.extend(std::iter::repeat_with(revert).take(5));
    Case { fx: Fx::Thread, ops, fault: None }
}

/// The generated shape that kills `R3SeedRaw` (a group member's own text
/// written back), built directly: the draws of [`case_s`] differ between
/// feature sets (`fault-injection`), so the ledger must not rely on reaching it.
pub(super) fn group_member_revert_case() -> Case {
    Case { fx: Fx::Group, ops: vec![GenOp::Content(Where::Hot(0), Value::Revert)], fault: None }
}

/// PR 779 M1: a session `xf` that `Format` cannot express (a declared-only
/// font) must not read as its session index, which a save renumbers.
pub(super) fn declared_font_reload_case() -> Case {
    Case {
        fx: Fx::Sensitive,
        ops: vec![
            GenOp::Style(Where::Hot(0), StyleK::DeclaredFont(false)),
            GenOp::Content(Where::Hot(0), Value::Revert),
            GenOp::Content(Where::Hot(0), Value::Revert),
            GenOp::Style(Where::Earlier(0), StyleK::Fill(false)),
        ],
        fault: None,
    }
}

/// Drives `case` with `mutant` on and the oracles' save-side checks.
pub(super) fn drive_with_mutant(case: &Case, mutant: Option<crate::lib_journal::commit::SaveMutant>) {
    let mut tally = Tally { mutant, ..Tally::default() };
    drive(case, &mut tally, &mut FaultQueue::new()).finish();
}

pub(super) fn case_s() -> impl Strategy<Value = Case> {
    case_over(op_s())
}

/// [`case_s`] without structural ops (the coverage floors of the keyed
/// families were set on it; the structural generator has its own).
pub(super) fn keyed_case_s() -> impl Strategy<Value = Case> {
    case_over(keyed_op_s().boxed())
}

fn case_over(op: BoxedStrategy<GenOp>) -> impl Strategy<Value = Case> {
    let fx = prop_oneof![
        3 => Just(Fx::Oracle("A1:C5")),
        1 => Just(Fx::Oracle("A1:A2")),
        1 => Just(Fx::Oracle("A1")),
        3 => Just(Fx::Group),
        1 => Just(Fx::OutOfOrder),
    ];
    (fx, prop::collection::vec(op, 1..=32), fault_s())
        .prop_map(|(fx, ops, fault)| Case { fx, ops: with_table(ops), fault })
}

/// Oracle 1 with structural ops drawn half the time, over the fixtures with
/// position-dependent formulas, a calcChain and a shared group (J2b): short
/// cases, many of them.
pub(super) fn structural_case_s() -> impl Strategy<Value = Case> {
    focused_case_s(None)
}

/// [`structural_case_s`] with [`Focus`]: a focused arm's slot is drawn twice as often as the
/// keyed ops; `Focus::Thread` draws the Thread fixture only. `None` draws as the oracles do.
pub(super) fn focused_case_s(focus: Option<Focus>) -> impl Strategy<Value = Case> {
    let fx = if focus == Some(Focus::Thread) {
        Just(Fx::Thread).boxed()
    } else if focus == Some(Focus::Move) {
        prop_oneof![4 => Just(Fx::Move), 1 => Just(Fx::Position), 1 => Just(Fx::Oracle("A1:C5")), 1 => Just(Fx::Group), 1 => Just(Fx::Thread)].boxed()
    } else {
        prop_oneof![
            3 => Just(Fx::Position),
            3 => Just(Fx::Oracle("A1:C5")),
            2 => Just(Fx::Group),
            2 => Just(Fx::Thread),
        ]
        .boxed()
    };
    let slot = if focus.is_some_and(|f| f != Focus::Thread) { 2 } else { 1 };
    fx.prop_flat_map(move |fx| {
        let op = move || prop_oneof![1 => keyed_op_s(), slot => struct_or_sheet_s(focus)];
        // #817: a third of the cases splice in `copy_writes_s` at a random place
        let case = move |op: BoxedStrategy<GenOp>| {
            let block = prop::option::weighted(1.0 / 3.0, (copy_writes_s(), any::<prop::sample::Index>()));
            (prop::collection::vec(op, 1..=10), fault_s(), block).prop_map(move |(mut ops, fault, block)| {
                if let Some((block, at)) = block {
                    let at = at.index(ops.len() + 1);
                    ops.splice(at..at, block);
                }
                Case { fx, ops: with_table(ops), fault }
            })
        };
        if !matches!(fx, Fx::Thread) {
            return case(op().boxed()).boxed();
        }
        // #761: half the Thread fixture's cases remove `B2`'s thread and draw structural ops at
        // `B2`, mostly deletes of its row or column, which only the removal lets through (the
        // probe replays no barrier: it skips those cases); the other half draw as before, so the
        // fixture's other ops (copies with GUIDs among them) stay common
        let insert = prop_oneof![3 => Just(false), 1 => Just(true)];
        let across = (any::<bool>(), insert, 0u32..2, 1u32..=3)
            .prop_map(|(row, insert, at, count)| GenOp::Structural(SGen { sheet: 0, row, insert, at, count }));
        let b2 = prop_oneof![2 => op(), 1 => Just(GenOp::Barrier(BGen::Thread(THREAD_B2))), 1 => across].boxed();
        any::<bool>().prop_flat_map(move |at_b2| case(if at_b2 { b2.clone() } else { op().boxed() })).boxed()
    })
}

/// #817 (PR #783's probes): a write on `Sheet2!A1` (a Base formula on every fixture) or `B1`
/// (empty), `Sheet2` copied to the third position as `Cb` (a name no other copy takes, so the
/// copy is not refused in a longer case, PR #831 m1), then writes on the same cell of the copy
/// and of the source, in either order, so a copy's base formula-ness and the source's at the
/// copy can differ. Formulas are drawn more often after the copy (round 3 M1 needs two).
/// #826: a quarter of the blocks copy `Sheet1` instead, a quarter place `Cb` first or second
/// (the writes follow both: `Where` holds their positions), and half end with a row or column
/// insert or delete on `Cb`.
fn copy_writes_s() -> impl Strategy<Value = Vec<GenOp>> {
    let lit = |formula: u32| {
        prop_oneof![
            formula => Just(Lit::Formula("1+1")),
            1 => Just(Lit::Number(3.0)),
            1 => Just(Lit::ClearValue),
            1 => Just(Lit::RemoveFormula),
        ]
    };
    let source = prop_oneof![3 => Just(1usize), 1 => Just(0)];
    let position = prop_oneof![3 => Just(2usize), 1 => 0usize..2];
    let structural = prop::option::weighted(0.5, (any::<bool>(), any::<bool>(), 0u32..2, 1u32..=2));
    let writes = (0u32..2, prop::option::weighted(0.8, lit(1)), lit(3), prop::option::weighted(0.75, lit(3)), any::<bool>());
    (writes, source, position, structural).prop_map(
        |((c, before, on_copy, on_source, swapped), source, position, structural)| {
            let w = |w, l| GenOp::Content(w, Value::Lit(l));
            let mut ops: Vec<GenOp> = before.map(|l| w(Where::Sheet(source, 0, c), l)).into_iter().collect();
            // `which` the source, `name` 0..=2: "Cb" at that position (on two sheets or more)
            ops.push(GenOp::SheetOp(SheetG { kind: BLOCK_COPY, which: source as u8, name: position as u8 }));
            let source = source + usize::from(position <= source);
            let mut after = vec![w(Where::Copy(position, 0, c), on_copy)];
            after.extend(on_source.map(|l| w(Where::Sheet(source, 0, c), l)));
            if swapped {
                after.reverse();
            }
            ops.extend(after);
            ops.extend(structural.map(|(row, insert, at, count)| GenOp::Structural(SGen { sheet: position, row, insert, at, count })));
            ops
        },
    )
}

/// A keyed case with a chart sheet drawn in at a random place (J3e-a): the sources are
/// constants, formulas with caches and an array's results, so a write to their inputs
/// before the chart makes the Journal's chart caches differ from a stale read.
pub(super) fn chart_case_s() -> impl Strategy<Value = Case> {
    (keyed_case_s(), any::<prop::sample::Index>(), sheet_g_s(), prop::option::of(any::<prop::sample::Index>()))
        .prop_map(|(mut case, at, g, again)| {
            let chart = |g: &SheetG| GenOp::SheetOp(SheetG { kind: 3, which: g.which, name: g.name });
            case.ops.insert(at.index(case.ops.len() + 1), chart(&g));
            if let Some(a) = again {
                // a second one, or a delete/rename of the first, after more ops
                case.ops.insert(a.index(case.ops.len() + 1), GenOp::SheetOp(SheetG { kind: g.kind, which: g.which.wrapping_add(1), name: g.name.wrapping_add(1) }));
            }
            case
        })
}

/// Cases made to carry marks across epochs (J2e's ledger): cell writes (and
/// style writes) between row and column ops, so a cell is written, closed by a
/// structural op, restored in a later epoch or killed with its row or column.
pub(super) fn carried_case_s() -> impl Strategy<Value = Case> {
    let fx = prop_oneof![Just(Fx::Oracle("A1:C5")), Just(Fx::Position), Just(Fx::Group)];
    let op = prop_oneof![
        3 => (where_s(), value_s()).prop_map(|(w, v)| GenOp::Content(w, v)),
        1 => (where_s(), style_s()).prop_map(|(w, s)| GenOp::Style(w, s)),
        3 => sgen_s().prop_map(GenOp::Structural),
    ];
    (fx, prop::collection::vec(op, 2..=8)).prop_map(|(fx, ops)| Case { fx, ops, fault: None })
}

/// Resolves a generated case against its fixture's Base.
struct Resolver {
    fx: Fx,
    base: HashMap<(usize, CellIndex), BaseCell>,
    targets: Vec<(usize, CellIndex)>,
    /// `cellXfs` count of the Base.
    base_xfs: u32,
    written: HashMap<(usize, CellIndex), CellCall>,
    /// `SharedBait` occurrences so far: odd ones write away, even ones back.
    shared_bait: u32,
    /// The ranges barrier adds named so far (index into [`RANGES`]): merges,
    /// hyperlinks, validations; a removal usually picks one of them.
    added: [Vec<u8>; 3],
}

impl Resolver {
    fn new(fx: Fx) -> Self {
        let base = project::base_cells(&fx.bytes())
            .into_iter()
            .map(|c| ((c.ts_sheet(), c.ts_at()), c))
            .collect();
        let base_xfs = Workbook::from_bytes(fx.bytes())
            .and_then(|mut w| w.cell_format_count())
            .expect("a fixture opens");
        Resolver {
            fx,
            base,
            base_xfs,
            targets: Vec::new(),
            written: HashMap::new(),
            shared_bait: 0,
            added: Default::default(),
        }
    }

    /// A barrier op from its draw. A hyperlink's text goes in its anchor, so
    /// the anchor is recorded as a place later ops may revisit.
    fn barrier(&mut self, b: &BGen) -> OpInput {
        let range = |r: &u8| RANGES[usize::from(*r) % RANGES.len()];
        // an add remembers its range; a removal picks one of them 3 times in 4
        let remember = |added: &mut Vec<u8>, r: u8| {
            added.push(r);
            r
        };
        let recall = |added: &[u8], r: u8| {
            if !r.is_multiple_of(4) && !added.is_empty() {
                added[usize::from(r) % added.len()]
            } else {
                r
            }
        };
        match b {
            BGen::Merge(r) | BGen::MergeClearing(r) => {
                let r = remember(&mut self.added[0], *r);
                let call = if matches!(b, BGen::Merge(_)) {
                    BarrierCall::Merge
                } else {
                    BarrierCall::MergeClearing
                };
                barrier::barrier(0, Some(range(&r)), call)
            }
            BGen::Unmerge(r) => {
                let r = recall(&self.added[0], *r);
                barrier::barrier(0, Some(range(&r)), BarrierCall::Unmerge)
            }
            BGen::Link { r, kind, text } => {
                let r = &remember(&mut self.added[1], *r);
                let link = match kind {
                    0 => Link::Url("https://example.com/a".into()),
                    1 => Link::Location("Sheet2!A1".into()),
                    2 => Link::File("a b.xlsx".into()),
                    3 => Link::Location("Nope!A1".into()),
                    _ => Link::Url("no scheme".into()),
                };
                let text = match text {
                    0 => None,
                    1 => Some("x".to_owned()),
                    _ => Some("link".to_owned()),
                };
                if text.is_some()
                    && let Some(first) = range(r).split_ascii_whitespace().next()
                    && let Ok(a) = crate::CellRange::parse(first)
                {
                    self.targets.push((0, a.first));
                }
                barrier::barrier(
                    0,
                    Some(range(r)),
                    BarrierCall::SetHyperlink(
                        link,
                        LinkOptions {
                            text,
                            ..LinkOptions::default()
                        },
                    ),
                )
            }
            BGen::RemoveLink(r) => {
                let r = recall(&self.added[1], *r);
                barrier::barrier(0, Some(range(&r)), BarrierCall::RemoveHyperlink)
            }
            BGen::Validation { r, kind } => {
                let r = &remember(&mut self.added[2], *r);
                let v = match kind {
                    0 => Validation::list(&["a", "b"]),
                    1 => Validation::custom("A1>0"),
                    2 => Validation::custom("Sheet2!A1>0"),
                    3 => Validation::list(&["a,b"]),
                    _ => Validation::any(),
                };
                barrier::barrier(0, Some(range(r)), BarrierCall::AddValidation(v))
            }
            BGen::RemoveValidation(r) => {
                let r = recall(&self.added[2], *r);
                barrier::barrier(0, Some(range(&r)), BarrierCall::RemoveValidation)
            }
            BGen::Cf { r, mode, dxf } => {
                // dxf 0 and 1 may or may not exist yet; 2 and up: no format
                let rule = Rule::new(RuleKind::CellIs(CfOperator::GreaterThan, "1".into(), None));
                let rule = if *dxf < 2 { rule.with_dxf(u32::from(*dxf)) } else { rule };
                let mode = [CfMode::Add, CfMode::First, CfMode::Append][usize::from(*mode) % 3];
                barrier::barrier(0, Some(range(r)), BarrierCall::AddConditionalFormat(rule, mode))
            }
            BGen::Filter(r) => barrier::barrier(0, Some(range(r)), BarrierCall::SetAutofilter),
            BGen::RemoveFilter => barrier::barrier(0, None, BarrierCall::RemoveAutofilter),
            BGen::Dxf(k) => barrier::add_dxf(*k % 2 == 0),
            BGen::NamedStyle(k) => barrier::barrier(0, None, BarrierCall::AddNamedStyle(named_spec(*k))), // ADR-0039 N
            other => self.barrier2(other),
        }
    }

    /// The J1c2 barrier ops from their draws (no call that is Unsupported:
    /// the sequential side would accept it).
    fn barrier2(&mut self, b: &BGen) -> OpInput {
        use crate::{Anchor, Col, Image, Note, SheetProtection, SheetState, SparklineGroup, SparklineType, Table, TableStyle, Total, WorkbookProtection};
        let on = |sheet: usize, call: BarrierCall| barrier::barrier(sheet, None, call);
        let cell = |k: &u8| NOTE_CELLS[usize::from(*k) % NOTE_CELLS.len()];
        match b {
            BGen::Spark(k) => {
                let mut g = SparklineGroup::new(SparklineType::Line);
                g = match k {
                    0 => g.add("D1", "Sheet1!A1:C1"),
                    1 => g.add("E2", "Sheet2!A1:A1").add("E3", "Sheet1!A2:C2"),
                    _ => g.add("D1", "A1:C1"),
                };
                on(0, BarrierCall::AddSparklines(g))
            }
            BGen::Note { cell: c, kind } => {
                let call = match kind {
                    0 => BarrierCall::AddNote(Note::new("n").author("Ana")),
                    1 => BarrierCall::SetNoteText("changed".into()),
                    _ => BarrierCall::RemoveNote,
                };
                barrier::barrier(0, Some(cell(c)), call)
            }
            // #761: the Thread fixture's own thread, on `B2` (no other fixture has a thread)
            BGen::Thread(THREAD_B2) if matches!(self.fx, Fx::Thread) => barrier::barrier(0, Some("B2"), BarrierCall::RemoveCommentThread),
            BGen::Thread(c) => barrier::barrier(0, Some(cell(c)), BarrierCall::RemoveCommentThread),
            BGen::Image { kind: 0, at: a } => {
                let anchor = Anchor::one_cell(crate::Marker::from(at(cell(a))), crate::Size::Natural);
                on(0, BarrierCall::InsertImage(anchor, Image::from_bytes(barrier2::png()).unwrap()))
            }
            BGen::Image { at: a, .. } => on(0, BarrierCall::RemoveImage(barrier2::IMAGE_IDS[usize::from(*a % 2)])),
            BGen::Table { kind: 0, r } => {
                let range = TABLE_RANGES[usize::from(*r) % TABLE_RANGES.len()];
                let t = Table::new(crate::CellRange::parse(range).unwrap());
                let t = match r % 3 {
                    0 => t,
                    1 => t.columns([Col::new("Amount").total(Total::Sum)]).totals_row(true),
                    _ => t.header_row(false),
                };
                // r >= 6: a display name that differs from the (generated) name
                let t = if *r >= 6 { t.display_name(table_ref(*r)) } else { t };
                on(0, BarrierCall::AddTable(t))
            }
            BGen::DispTable { kind: 0, k } => {
                let range = ["E1:G4", "H7:J9"][usize::from(*k)];
                let t = Table::new(crate::CellRange::parse(range).unwrap()).name(format!("Alpha{k}")).display_name(format!("Beta{k}"));
                on(0, BarrierCall::AddTable(t))
            }
            BGen::DispTable { kind: 1, k } => on(0, BarrierCall::SetTableStyle(format!("Beta{k}"), Some(TableStyle::Medium(3)), [true, false, true, false])),
            BGen::DispTable { k, .. } => on(0, BarrierCall::RemoveTable(format!("Beta{k}"))),
            BGen::Table { kind: 1, r } => on(0, BarrierCall::RemoveTable(table_ref(*r))),
            BGen::Table { kind: 2, r } => on(
                0,
                BarrierCall::SetTableStyle(table_ref(*r), Some(TableStyle::Medium(2)), [true, false, true, false]),
            ),
            BGen::Table { r, .. } => on(0, BarrierCall::SetTableFilterButton(table_ref(*r), u32::from(r % 2), false)),
            BGen::Break { kind: 0, n } => on(0, BarrierCall::AddRowBreak(u32::from(*n))),
            BGen::Break { kind: 1, n } => on(0, BarrierCall::AddColBreak(u32::from(*n))),
            BGen::Break { n, .. } => on(0, BarrierCall::AddRowBreakSpan(u32::from(*n), 1, u32::from(*n % 4))),
            BGen::View(k, s) => {
                let sheet = usize::from(*s);
                match k {
                    0 => on(sheet, BarrierCall::FreezePanes(1, 1)),
                    1 => on(sheet, BarrierCall::FreezePanes(0, 0)),
                    2 => on(sheet, BarrierCall::Unfreeze),
                    3 => on(sheet, BarrierCall::SplitPanes(1800.0, 600.0)),
                    4 => on(sheet, BarrierCall::ViewSelection(Some("A1".into()), Some("B2".into()), Some("topRight".into()))),
                    5 => on(sheet, BarrierCall::Zoom(if *s == 0 { 150 } else { 5 })),
                    6 => on(sheet, BarrierCall::ViewDisplay(Some(120), Some(false), None, Some(true), Some("pageBreakPreview".into()))),
                    7 => on(sheet, BarrierCall::ShowGridlines(*s == 0)),
                    _ => on(sheet, BarrierCall::RightToLeft(true)),
                }
            }
            BGen::State { sheet2, s } => on(
                usize::from(*sheet2),
                BarrierCall::SetSheetState([SheetState::Hidden, SheetState::VeryHidden, SheetState::Visible][usize::from(*s) % 3]),
            ),
            BGen::Active(sheet2) => on(usize::from(*sheet2), BarrierCall::SetActiveSheet),
            BGen::Prot(k) => match k {
                0 => on(0, BarrierCall::ProtectSheet(SheetProtection::new())),
                1 => on(0, BarrierCall::UnprotectSheet),
                2 => on(0, BarrierCall::ProtectWorkbook(WorkbookProtection::default().password("pw").with_salt([3; 16]))),
                _ => on(0, BarrierCall::UnprotectWorkbook),
            },
            BGen::TabColor { sheet, k } => on(
                usize::from(*sheet),
                BarrierCall::SetTabColor(TAB_COLORS[usize::from(*k)].iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect()),
            ),
            _ => unreachable!("part one's draws are handled in `barrier`"),
        }
    }

    fn place(&mut self, w: &Where) -> (usize, CellIndex) {
        let p = match w {
            Where::Hot(i) => {
                let hot = self.fx.hot();
                (0, at(hot[i % hot.len()]))
            }
            Where::Grid(r, c) => (0, CellIndex { row: *r, col: *c }),
            Where::Sheet2(r, c) => (1, CellIndex { row: *r, col: *c }),
            Where::Sheet(s, r, c) | Where::Copy(s, r, c) => (*s, CellIndex { row: *r, col: *c }),
            Where::Earlier(i) if !self.targets.is_empty() => self.targets[i % self.targets.len()],
            Where::Earlier(_) => (0, at(self.fx.hot()[0])),
        };
        self.targets.push(p);
        p
    }

    fn revert(&self, p: (usize, CellIndex)) -> CellCall {
        // the oracle fixture's one inline string cell, so an inline snapshot
        // can come back (a full restore on `t="inlineStr"`)
        if matches!(self.fx, Fx::Oracle(_) | Fx::Thread) && p == (0, at("D2")) {
            return CellCall::StringInline("il".into());
        }
        match self.base.get(&p) {
            None => CellCall::RemoveFormula,
            Some(cell) if cell.ts_formula().is_some() => CellCall::Formula(cell.ts_formula().clone().unwrap()),
            Some(cell) => match cell.ts_value() {
                PVal::Number(bits) => CellCall::Number(f64::from_bits(*bits)),
                PVal::Str { text, .. } => CellCall::String(text.clone()),
                PVal::Bool(b) => CellCall::Bool(*b),
                PVal::Error(e) => CellCall::Error(e.clone()),
                PVal::Empty | PVal::Cache => CellCall::RemoveFormula,
            },
        }
    }

    fn lit(&self, p: (usize, CellIndex), l: &Lit) -> CellCall {
        match l {
            Lit::Number(v) => CellCall::Number(*v),
            Lit::Str(s) => CellCall::String((*s).into()),
            Lit::Inline(s) => CellCall::StringInline((*s).into()),
            Lit::Rich(false) => {
                CellCall::RichString(vec![(bold(), "ab".into()), (Font::default(), "c".into())])
            }
            Lit::Rich(true) => {
                CellCall::RichString(vec![(bold(), "a".into()), (italic(), "bc".into())])
            }
            Lit::RichDecl(b) => CellCall::RichStringDeclared(declared_rich_runs(*b)),
            Lit::Bool(b) => CellCall::Bool(*b),
            Lit::Error(e) => CellCall::Error((*e).into()),
            Lit::DateTime => CellCall::DateTime(date()),
            Lit::Formula(t) => CellCall::Formula((*t).into()),
            Lit::OwnFormula => CellCall::Formula(
                self.base
                    .get(&p)
                    .and_then(|c| c.ts_formula().clone())
                    .unwrap_or_else(|| "A1*2".into()),
            ),
            Lit::RemoveFormula => CellCall::RemoveFormula,
            Lit::ClearValue => CellCall::ClearValue,
            Lit::Dynamic(t) => CellCall::DynamicFormula((*t).into()),
            Lit::Array(t, rows, cols) => CellCall::ArrayFormula { text: (*t).into(), rows: *rows, cols: *cols },
        }
    }

    fn resolve(&mut self, op: &GenOp) -> OpInput {
        match op {
            GenOp::Content(w, v) => {
                let p = self.place(w);
                let call = match v {
                    Value::Revert => self.revert(p),
                    Value::Repeat => self
                        .written
                        .get(&p)
                        .cloned()
                        .unwrap_or(CellCall::Number(1.0)),
                    Value::Lit(l) => self.lit(p, l),
                };
                self.written.insert(p, call.clone());
                OpInput::ts_new(p.0, OpKind::Cell { at: p.1, call })
            }
            GenOp::Write(cells, dup) => {
                let mut out: Vec<(CellIndex, WriteValue)> = Vec::new();
                for (w, v) in cells {
                    let (_, a) = self.place_on_sheet1(w);
                    out.push((a, write_value(v)));
                }
                if *dup {
                    let first = out[0].clone();
                    out.push(first);
                }
                OpInput::ts_new(0, OpKind::WriteCells { cells: out, groups: false })
            }
            GenOp::Groups(cells) => {
                let mut out: Vec<(CellIndex, WriteValue)> = Vec::new();
                for (w, v) in cells {
                    let (_, a) = self.place_on_sheet1(w);
                    // one item per cell, as a drop leaves it
                    if out.iter().all(|(b, _)| *b != a) {
                        out.push((a, write_value(v)));
                    }
                }
                OpInput::ts_new(0, OpKind::WriteCells { cells: out, groups: true })
            }
            GenOp::Block { kind, write } => {
                let names: &[&str] = match kind {
                    0 => &["C2", "D2", "E2", "C3", "D3", "E3"],
                    1 => &["C2", "D2", "E2"],
                    2 => &["C2", "D2", "E2", "C3", "D3", "E3", "H1"],
                    _ => &["D2", "D3"],
                };
                let cells = names
                    .iter()
                    .map(|a| (at(a), if *write { WriteValue::Number(9.0) } else { WriteValue::ClearValue }))
                    .collect();
                OpInput::ts_new(0, OpKind::WriteCells { cells, groups: true })
            }
            GenOp::Style(w, s) => {
                let p = self.place(w);
                let call = match s {
                    StyleK::Font(b) => CellCall::Font(if *b { bold() } else { italic() }),
                    StyleK::Fill(b) => CellCall::Fill(if *b { red() } else { blue() }),
                    StyleK::Border => CellCall::Border(thin()),
                    StyleK::Align(b) => CellCall::Alignment(crate::Alignment {
                        horizontal: Some(if *b { "center" } else { "right" }.into()),
                        wrap: *b,
                        ..crate::Alignment::default()
                    }),
                    StyleK::NumFmt(b) => {
                        CellCall::NumFormat(if *b { "0.00" } else { "0.000" }.into())
                    }
                    StyleK::Format => CellCall::Format(full_format()),
                    StyleK::Index(i) => CellCall::StyleIndex(*i),
                    StyleK::Session(k) => CellCall::StyleIndex(self.base_xfs + k),
                    StyleK::Named(b) => {
                        CellCall::NamedStyle(if *b { "Normal" } else { "Nope" }.into())
                    }
                    StyleK::NamedGen(k) => CellCall::NamedStyle(format!("Gen{}", k % 3)),
                    StyleK::DeclaredFont(b) => {
                        let blank = crate::Font { color: None, family: None, scheme: None, name: String::new(), ..crate::Font::default() };
                        CellCall::DeclaredFont(if *b {
                            crate::DeclaredFont { font: crate::Font { bold: true, ..blank }, fields: 0 }
                        } else {
                            crate::DeclaredFont { font: crate::Font { italic: true, ..blank }, fields: crate::DECLARED_FONT_SIZE }
                        })
                    }
                };
                OpInput::ts_new(p.0, OpKind::Cell { at: p.1, call })
            }
            GenOp::TwoHalf(w, k) => {
                let p = self.place(w);
                let call = match k {
                    0 => CellCall::NumberWithFormat(5.0, full_format()),
                    1 => CellCall::StringWithFormat("s".into(), Format::new().set_italic()),
                    2 => CellCall::FormulaWithFormat("A1*2".into(), full_format()),
                    3 => CellCall::DateTimeWithFormat(date(), Format::date()),
                    4 => CellCall::DateTimeNumFormat(date(), "yyyy\\-mm\\-dd".into()),
                    _ => CellCall::DurationNumFormat(1.5, "[h]:mm".into()),
                };
                OpInput::ts_new(p.0, OpKind::Cell { at: p.1, call })
            }
            GenOp::Barrier(b) => self.barrier(b),
            GenOp::RowCol(rc) => {
                let sheet = usize::from(rc.sheet2);
                if rc.row {
                    let call = match rc.prop {
                        0 => RowCall::Height([20.0, 15.0, 500.0, f64::NAN][usize::from(rc.val)]),
                        1 => RowCall::Hidden(rc.val % 2 == 0),
                        _ => RowCall::Outline([0, 2, 8][usize::from(rc.val) % 3]),
                    };
                    return OpInput::ts_new(sheet, OpKind::Row {
                            row: rc.first,
                            call,
                        });
                }
                let (first, last) = match rc.shape {
                    0..2 => (0, 16_383),
                    2..7 => (rc.first + rc.len, rc.first),
                    _ => (rc.first, rc.first + rc.len - 1),
                };
                let call = match rc.prop {
                    0 => ColCall::Width([10.0, 20.0, 300.0][usize::from(rc.val) % 3]),
                    1 => ColCall::Hidden(rc.val % 2 == 0),
                    _ => ColCall::Outline([0, 2, 8][usize::from(rc.val) % 3]),
                };
                OpInput::ts_new(sheet, OpKind::Cols { first, last, call })
            }
            GenOp::Bait(k) => {
                let (a1, call) = match (k, self.fx) {
                    (0, Fx::Oracle(_) | Fx::Thread) => ("C4", CellCall::Number(1.0)),
                    (0, Fx::Group) => ("B6", CellCall::Number(1.0)),
                    (1, _) => ("G3", CellCall::Number(4.0)),
                    (3, Fx::Oracle(_) | Fx::Thread) => ("C4", CellCall::ClearValue),
                    (3, _) => ("B6", CellCall::ClearValue),
                    (4, _) => ("G3", CellCall::ClearValue),
                    (_, _) => (
                        "A1",
                        CellCall::Number(if *k == 2 { f64::NAN } else { f64::INFINITY }),
                    ),
                };
                self.targets.push((0, at(a1)));
                OpInput::ts_new(0, OpKind::Cell { at: at(a1), call })
            }
            GenOp::SharedBait => {
                // a fixed plain cell per fixture (Oracle B1 holds shared
                // "x"; Group A2 holds a number; OutOfOrder A1 refuses, so
                // the bait is a refusal or a skip there)
                let p = match self.fx {
                    Fx::Oracle(_) | Fx::Sensitive | Fx::Thread => (0, at("B1")),
                    Fx::Group => (0, at("A2")),
                    Fx::OutOfOrder => (0, at("A1")),
                    Fx::Position => (0, at("A2")),
                    Fx::Move => (0, at("A1")),
                };
                self.shared_bait += 1;
                self.targets.push(p);
                let call = if self.shared_bait % 2 == 1 {
                    CellCall::String("shbait".into())
                } else {
                    self.revert(p)
                };
                OpInput::ts_new(p.0, OpKind::Cell { at: p.1, call })
            }
            GenOp::Names(g) => g.input(),
            GenOp::Table(g) => g.input(),
            GenOp::Move(g) => g.input(),
            // `drive` runs a structural op itself (it is not an `OpInput`)
            GenOp::Structural(_) | GenOp::SheetOp(_) => unreachable!("`drive` runs it itself"),
        }
    }

    /// A position on `Sheet1` (`write_cells` is one sheet's call).
    fn place_on_sheet1(&mut self, w: &Where) -> (usize, CellIndex) {
        let w = match w {
            Where::Sheet2(r, c) | Where::Sheet(_, r, c) | Where::Copy(_, r, c) => Where::Grid(*r, *c),
            w => w.clone(),
        };
        let p = self.place(&w);
        if p.0 == 0 { p } else { (0, p.1) }
    }
}

/// The structural generator's case count (`OOXML_J2B_CASES`; J2b: 500 on a full run, 125 on a pull request, 2,000 by hand: 0.33 s a case in a debug build).
pub(super) fn structural_cases() -> u32 {
    crate::journal::case_count("OOXML_J2B_CASES", 500)
}

pub(super) fn cases() -> u32 {
    crate::journal::case_count("OOXML_J0_CASES", 256)
}

/// What a case did, for the coverage test.
#[derive(Default)]
pub(super) struct Tally {
    /// Reads a caller wants to make at fixed points (J1f).
    pub(super) hooks: Hooks,
    /// A hand mutant for the whole case (J1g's ledger over generated cases).
    pub(super) mutant: Option<crate::lib_journal::commit::SaveMutant>,
    /// A hand mutant of the normalized read (DT-9's mutant rows).
    pub(super) norm_mutant: Option<crate::lib_journal::normalized::NormMutant>,
    /// A hand mutant of the structural ops (J2e's ledger over generated cases).
    pub(super) struct_mutant: Option<crate::lib_journal::structural::StructuralMutant>,
    /// A hand mutant of the sheet ops (J3e-a: the chart sheets of the generated cases).
    pub(super) sheet_mutant: Option<crate::lib_journal::sheets::SheetMutant>,
    /// Accepted chart sheets (`AddChart`).
    pub(super) charts_ok: u32,
    ok: u32,
    refused: u32,
    rc_ok: u32,
    rc_refused: u32,
    barrier_ok: u32,
    barrier_refused: u32,
    /// accepted barrier ops by call name
    barrier_kinds: std::collections::BTreeMap<&'static str, u32>,
    clear_ok: u32,
    dynamic_ok: u32,
    session_ok: u32,
    fired: u32,
    recovered: u32,
    steps: std::collections::HashSet<String>,
    skips: u32,
    skip_content: u32,
    skip_style: u32,
    skip_twohalf: u32,
    skip_cells: u32,
}

const ALL_STEPS: [ApplyStep; 7] = [
    ApplyStep::Target,
    ApplyStep::LaterTarget,
    ApplyStep::Registries,
    ApplyStep::HandOff,
    ApplyStep::Index,
    ApplyStep::RangeFeature,
    ApplyStep::Registry,
];

/// The steps an op can reach, for a fault (`fault-injection`).
fn reachable(kind: &OpKind) -> Vec<ApplyStep> {
    use ApplyStep::*;
    match kind {
        OpKind::Row { .. } | OpKind::Cols { .. } => vec![RangeFeature],
        // the generator draws no structural op until J2b; `structural.rs` injects its own faults
        OpKind::Structural { .. } | OpKind::Splice { .. } | OpKind::Sheet(_) | OpKind::Names(_) | OpKind::Table(_) | OpKind::MoveRange { .. } => vec![],
        // the cell writes of `merge_clearing` and of a hyperlink's text
        OpKind::Barrier {
            call: BarrierCall::MergeClearing | BarrierCall::SetHyperlink(..),
            ..
        }
        | OpKind::Barrier {
            call: BarrierCall::AddTable(_),
            ..
        } => vec![Target],
        OpKind::Barrier { .. } => vec![],
        OpKind::Cell {
            call: CellCall::DynamicFormula(_),
            ..
        } => vec![Registry],
        OpKind::WriteCells { cells: c, .. } if c.len() >= 2 => vec![LaterTarget, Target, HandOff, Index],
        OpKind::WriteCells { .. } => vec![Target, HandOff, Index],
        OpKind::Cell { call, .. } if crate::lib_journal::op::writes_content(call) => {
            vec![Target, Index, HandOff, Registries]
        }
        OpKind::Cell { .. } => vec![Registries, Target],
    }
}

fn family(kind: &OpKind) -> (bool, bool, bool) {
    // (row/col, clear, dynamic)
    match kind {
        OpKind::Row { .. } | OpKind::Cols { .. } => (true, false, false),
        OpKind::Barrier { .. } => (false, false, false),
        OpKind::Cell {
            call: CellCall::ClearValue,
            ..
        } => (false, true, false),
        OpKind::Cell {
            call: CellCall::DynamicFormula(_),
            ..
        } => (false, false, true),
        OpKind::WriteCells { cells: c, .. } => (
            false,
            c.iter().any(|(_, w)| matches!(w, WriteValue::ClearValue)),
            false,
        ),
        _ => (false, false, false),
    }
}

fn barrier_name(c: &BarrierCall) -> &'static str {
    match c {
        BarrierCall::Merge => "merge",
        BarrierCall::MergeClearing => "merge_clearing",
        BarrierCall::Unmerge => "unmerge",
        BarrierCall::SetHyperlink(_, o) if o.text.is_some() => "hyperlink+text",
        BarrierCall::SetHyperlink(..) => "hyperlink",
        BarrierCall::RemoveHyperlink => "remove_hyperlink",
        BarrierCall::AddValidation(_) => "validation",
        BarrierCall::RemoveValidation => "remove_validation",
        BarrierCall::AddConditionalFormat(..) => "cf",
        BarrierCall::SetAutofilter => "autofilter",
        BarrierCall::RemoveAutofilter => "remove_autofilter",
        BarrierCall::AddDxf(_) => "dxf",
        BarrierCall::AddSparklines(_) => "sparklines",
        BarrierCall::AddNote(_) => "add_note",
        BarrierCall::SetNoteText(_) => "set_note_text",
        BarrierCall::RemoveNote => "remove_note",
        BarrierCall::RemoveCommentThread => "remove_comment_thread",
        BarrierCall::InsertImage(..) => "insert_image",
        BarrierCall::RemoveImage(_) => "remove_image",
        BarrierCall::AddTable(_) => "add_table",
        BarrierCall::RemoveTable(_) => "remove_table",
        BarrierCall::SetTableStyle(..) => "table_style",
        BarrierCall::SetTableFilterButton(..) => "table_filter_button",
        BarrierCall::AddRowBreak(_) | BarrierCall::AddRowBreakSpan(..) | BarrierCall::AddColBreak(_) => "break",
        BarrierCall::FreezePanes(..) => "freeze",
        BarrierCall::SplitPanes(..) => "split",
        BarrierCall::Unfreeze => "unfreeze",
        BarrierCall::ViewSelection(..) => "view_selection",
        BarrierCall::Zoom(_) => "zoom",
        BarrierCall::ViewDisplay(..) => "view_display",
        BarrierCall::ShowGridlines(_) => "gridlines",
        BarrierCall::RightToLeft(_) => "rtl",
        BarrierCall::SetSheetState(_) => "sheet_state",
        BarrierCall::SetTabColor(_) => "tab_color",
        BarrierCall::SetActiveSheet => "active_sheet",
        BarrierCall::ProtectSheet(_) => "protect_sheet",
        BarrierCall::UnprotectSheet => "unprotect_sheet",
        BarrierCall::ProtectWorkbook(_) => "protect_workbook",
        BarrierCall::UnprotectWorkbook => "unprotect_workbook",
        BarrierCall::PageSetup(_) => "page_setup",
        BarrierCall::AddNamedStyle(_) => "add_named_style", // ADR-0039 N
        BarrierCall::Unsupported(_) => "unsupported",
    }
}

/// R1 coverage: when the Journal skipped the op, tally its kind.
fn tally_skip(tally: &mut Tally, p: &Pair, input: &OpInput) {
    // a name op or a tab colour is never skipped (a no-op call logs nothing: the last entry is an
    // earlier op's)
    if matches!(input.ts_kind(), OpKind::Names(_) | OpKind::Table(_) | OpKind::MoveRange { .. } | OpKind::Barrier { call: BarrierCall::SetTabColor(_), .. })
        || p.j.log().last().is_none_or(|o| o.ts_applied())
    {
        return;
    }
    tally.skips += 1;
    match &input.ts_kind() {
        OpKind::WriteCells { .. } => tally.skip_cells += 1,
        OpKind::Cell { call, .. } => match call {
            CellCall::DateTime(_)
            | CellCall::DateTimeKind(..)
            | CellCall::Duration(_)
            | CellCall::NumberWithFormat(..)
            | CellCall::StringWithFormat(..)
            | CellCall::FormulaWithFormat(..)
            | CellCall::DateTimeNumFormat(..)
            | CellCall::DurationNumFormat(..)
            | CellCall::DateTimeWithFormat(..) => tally.skip_twohalf += 1,
            CellCall::Format(_)
            | CellCall::NumFormat(_)
            | CellCall::Font(_)
            | CellCall::Fill(_)
            | CellCall::Border(_)
            | CellCall::Alignment(_)
            | CellCall::Protection(_)
            | CellCall::StyleIndex(_)
            | CellCall::StyleXf(..)
            | CellCall::NamedStyle(_)
            | CellCall::DeclaredFont(_) => tally.skip_style += 1,
            _ => tally.skip_content += 1,
        },
        OpKind::Row { .. } | OpKind::Cols { .. } | OpKind::Barrier { .. } | OpKind::Structural { .. } | OpKind::Splice { .. } | OpKind::Sheet(_) | OpKind::Names(_) | OpKind::Table(_) | OpKind::MoveRange { .. } => {
            unreachable!("row/col and barrier ops bypass R1 and are always applied (C2)")
        }
    }
}

/// Runs a case through a Pair. A fault op runs the Journal first: if it
/// returns `Internal` the sequential side skips the op and the Journal is as
/// it was before; otherwise the usual checks apply. `carried` is the
/// round-robin fault queue (see [`FaultQueue`]).
/// Read points inside `drive`: after each accepted or refused op, and
/// around the recovery of a call that panicked (`before_settle` runs on the
/// Journal exactly as the panic left it, `after_settle` once recovery ran).
#[derive(Default)]
pub(super) struct Hooks {
    pub(super) after_op: Option<fn(&mut Journal)>,
    pub(super) before_settle: Option<fn(&mut Journal)>,
    pub(super) after_settle: Option<fn(&mut Journal)>,
}

pub(super) fn drive(case: &Case, tally: &mut Tally, carried: &mut FaultQueue) -> Pair {
    let mut r = Resolver::new(case.fx);
    let mut p = Pair::new(&case.fx.bytes());
    p.mutant = tally.mutant;
    *p.j.ts_mutant_mut() = tally.mutant;
    *p.j.ts_norm_mutant_mut() = tally.norm_mutant;
    p.struct_mutant = tally.struct_mutant;
    *p.j.ts_structural_mutant_mut() = tally.struct_mutant;
    *p.j.ts_sheet_mutant_mut() = tally.sheet_mutant;
    p.prefix_check_under_mutant = tally.sheet_mutant.is_some();
    if let Some(f) = case.fault {
        carried.push_back(f);
    }
    let mut pending = carried
        .pop_front()
        .map(|(at, k, panic)| (at, ALL_STEPS[usize::from(k) % ALL_STEPS.len()], panic));
    for (i, op) in case.ops.iter().enumerate() {
        if let GenOp::Structural(s) = op {
            if s.row && p.opens_window_over_cell(None) {
                continue;
            }
            let _ = p.step_structural(s.op());
            continue;
        }
        if let GenOp::SheetOp(g) = op {
            if let Some(input) = g.input(&p.j).filter(|i| !p.opens_window_over_cell(Some(i))) {
                let chart = super::is_add_chart(&input);
                tally.charts_ok += u32::from(p.step(input).is_ok() && chart);
            }
            continue;
        }
        let input = r.resolve(op);
        if p.past_model_window(&input) {
            continue;
        }
        let (rc, clear, dynamic) = family(input.ts_kind());
        // the fault goes to the first op at or after its index that can
        // reach its step
        let fault = pending.filter(|&(at, step, _)| {
            i >= at % case.ops.len() && reachable(input.ts_kind()).contains(&step)
        });
        if fault.is_some() {
            pending = None;
        }
        let result = match fault {
            #[cfg(feature = "fault-injection")]
            Some((_, step, panic)) => {
                if panic {
                    p.j.shadow_mut().inject_apply_panic(step);
                } else {
                    p.j.shadow_mut().inject_apply_failure(step);
                }
                let before = state_of_journal(&p.j);
                let rj = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    p.j.append(Api::Native, input.clone())
                }));
                *p.j.shadow_mut().ts_fault_mut() = None;
                let internal = match &rj {
                    Err(_) => {
                        // the next call would recover; do it now (a hook
                        // may read first, as a caller's next call could)
                        if let Some(h) = tally.hooks.before_settle {
                            h(&mut p.j);
                        }
                        p.j.settle().expect("recovery by replay");
                        if let Some(h) = tally.hooks.after_settle {
                            h(&mut p.j);
                        }
                        true
                    }
                    Ok(Err(JournalError::Internal { .. })) => {
                        assert!(!p.j.ts_broken(), "{input:?}: the recovery failed");
                        true
                    }
                    Ok(_) => false,
                };
                if internal {
                    tally.fired += 1;
                    tally.recovered += 1;
                    tally.steps.insert(format!("{step:?}"));
                    let after = state_of_journal(&p.j);
                    assert_eq!(after.log, before.log, "{input:?}: log");
                    assert_eq!(after.next_seq, before.next_seq, "{input:?}: next_seq");
                    assert_eq!(after.keys, before.keys, "{input:?}: keys");
                    assert_eq!(after.open, before.open, "{input:?}: open");
                    assert_eq!(after.tracked, before.tracked, "{input:?}: tracked");
                    // the written-back bytes are the same, part by part
                    let (pa, pb) = (
                        ooxml_core::Package::from_bytes(after.bytes.clone()).unwrap(),
                        ooxml_core::Package::from_bytes(before.bytes.clone()).unwrap(),
                    );
                    for n in pa.part_names() {
                        let (x, y) = (pa.read_part(n).ok(), pb.read_part(n).ok());
                        assert_eq!(x, y, "{input:?}: {n} differs after recovery");
                    }
                    continue;
                }
                // not a failure: finish what `Pair::step` does, with the
                // Journal's result in hand. The fault never fired (a
                // refusal, an R1 skip, or the op never reached the step),
                // so it is re-armed at the next op.
                pending = Some((i + 1, step, panic));
                let rj = rj.unwrap();
                let rs = p.apply_seq_recorded(&input);
                p.applied.push(input.clone());
                match (&rs, &rj) {
                    (Ok(()), Ok(_)) => p.check_accepted(&input, &before),
                    (Err(es), Err(JournalError::Op(ej))) => assert_eq!(
                        discriminant(es),
                        discriminant(ej),
                        "{input:?}: refused with {es:?} sequentially, {ej:?} by the Journal"
                    ),
                    _ => panic!("{input:?}: sequential {rs:?}, Journal {rj:?}"),
                }
                rs
            }
            _ => p.step(input.clone()),
        };
        if let Some(h) = tally.hooks.after_op {
            h(&mut p.j);
        }
        match result {
            Ok(()) => {
                if let OpKind::Barrier { call, .. } = &input.ts_kind() {
                    tally.barrier_ok += 1;
                    *tally.barrier_kinds.entry(barrier_name(call)).or_default() += 1;
                }
                tally.ok += 1;
                tally_skip(tally, &p, &input);
                tally.rc_ok += u32::from(rc);
                tally.clear_ok += u32::from(clear);
                tally.dynamic_ok += u32::from(dynamic);
                tally.session_ok += u32::from(matches!(
                    &input.ts_kind(),
                    OpKind::Cell { call: CellCall::StyleIndex(i), .. } if *i >= p.j.ts_base_counts().ts_cell_xfs()
                ));
            }
            Err(_) => {
                tally.barrier_refused += u32::from(matches!(input.ts_kind(), OpKind::Barrier { .. }));
                tally.refused += 1;
                tally.rc_refused += u32::from(rc);
            }
        }
    }
    if let Some((at, step, panic)) = pending {
        let k = ALL_STEPS
            .iter()
            .position(|s| *s == step)
            .expect("a selected step") as u8;
        carried.push_back((at, k, panic));
    }
    p
}

/// One resolved step of a case (J3c: a second session replays a case's steps
/// on two Journals).
#[derive(Clone, Debug)]
#[expect(clippy::large_enum_variant, reason = "test-only; boxed ops would churn every use")]
pub(super) enum Step {
    Op(OpInput),
    Structural(StructOp),
    /// Drawn against the sheets the runner holds when it gets there (`SheetG::input`).
    Sheet(SheetG),
}

/// A case's steps resolved against its fixture's Base, no sequential side.
pub(super) fn steps_of(case: &Case) -> Vec<Step> {
    let mut r = Resolver::new(case.fx);
    case.ops
        .iter()
        .map(|op| match op {
            GenOp::Structural(s) => Step::Structural(s.op()),
            GenOp::SheetOp(g) => Step::Sheet(g.clone()),
            _ => Step::Op(r.resolve(op)),
        })
        .collect()
}

/// A first session and a second one over the same fixture (J3c, oracle 13):
/// `structural` draws the structural generator's mix, otherwise [`case_s`]'s.
pub(super) fn paired_case_s(structural: bool) -> BoxedStrategy<(Case, Case)> {
    let first: BoxedStrategy<Case> = if structural {
        structural_case_s().boxed()
    } else {
        case_s().boxed()
    };
    first
        .prop_flat_map(move |c1| {
            let fx = c1.fx;
            let op: BoxedStrategy<GenOp> = if structural {
                prop_oneof![1 => keyed_op_s().boxed(), 1 => struct_or_sheet_s(None).boxed()].boxed()
            } else {
                op_s()
            };
            let l2 = prop::collection::vec(op, 1..=8)
                .prop_map(move |ops| Case { fx, ops, fault: None });
            (Just(c1), l2)
        })
        .boxed()
}

/// Cases over the position-dependent fixture (J2h). Its own strategy, so the
/// draws of [`case_s`] (and its coverage tests) are what they were.
fn position_case_s() -> impl Strategy<Value = Case> {
    (prop::collection::vec(op_s(), 1..=32), fault_s())
        .prop_map(|(ops, fault)| Case { fx: Fx::Position, ops, fault })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// [`sequential_equals_shadow`] over the position-dependent fixture.
    /// Its first run found the pre-J1g self-strip divergence (`write_cells`
    /// `[B5 = 1, B5 = 1]`, then a font on `B5`); the seed stays in
    /// `proptest-regressions`.
    #[test]
    fn sequential_equals_shadow_on_the_position_fixture(case in position_case_s()) {
        let mut tally = Tally::default();
        drive(&case, &mut tally, &mut FaultQueue::new()).finish();
        // the probe's skip rate over this run (counts are per thread)
        super::probe_report();
    }
}
mod twenty_k;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Sequential application equals the Journal's shadow, op by op and in P.
    #[test]
    fn sequential_equals_shadow(case in case_s()) {
        let mut tally = Tally::default();
        drive(&case, &mut tally, &mut FaultQueue::new()).finish_live();
        super::rebase::print_tally("oracle12");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 12 (the rebase, C6d; the only save path since ADR-0029): the live Journal's
    /// save equals a fresh replay's, and the rebased shadow is a fresh open of the output.
    #[test]
    fn oracle12_under_the_default_policy(case in case_s()) {
        drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
        super::rebase::print_tally("oracle12");
    }

    /// The same over the structural generator.
    #[test]
    fn oracle12_under_the_default_policy_with_structural_ops(case in structural_case_s()) {
        drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
        super::rebase::print_tally("oracle12s");
    }

    /// Oracle 12 with the full rebuild forced on every save (ADR-0029 §5, R1): each save
    /// builds the shadow with `from_package` on the rebased package.
    #[test]
    fn oracle12_with_the_full_rebuild_forced(case in case_s()) {
        let _g = super::rebase::force_full();
        drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
        super::rebase::print_tally("oracle12 forced full");
    }

    /// The same over the structural generator.
    #[test]
    fn oracle12_with_the_full_rebuild_forced_with_structural_ops(case in structural_case_s()) {
        let _g = super::rebase::force_full();
        drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
        super::rebase::print_tally("oracle12s forced full");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(structural_cases()))]

    /// Oracle 1 with the save over the structural generator (J2b): P, every
    /// predicate on both sides (the structural direction, the probe, the
    /// calcChain and flag clauses), the live Journal's save equal to a replay's.
    #[test]
    fn oracle1_with_structural_ops(case in structural_case_s()) {
        let mut tally = Tally::default();
        drive(&case, &mut tally, &mut FaultQueue::new()).finish_live();
        super::probe_report();
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(structural_cases()))]

    /// Oracle 1 over cases with a chart sheet (J3e-a): every chart equals the chart a plain
    /// workbook builds over `save(prefix)` (at the `AddChart` step, `Pair::step`), P differs
    /// at most in the chart caches the net rule allows, and the save meets the predicates.
    #[test]
    fn oracle1_with_chart_sheets(case in chart_case_s()) {
        let mut tally = Tally::default();
        drive(&case, &mut tally, &mut FaultQueue::new()).finish_live();
    }

    /// The same over the structural generator, which draws sheet ops (chart sheets among them).
    #[test]
    fn oracle1_with_structural_chart_sheets(case in structural_case_s()) {
        let mut tally = Tally::default();
        drive(&case, &mut tally, &mut FaultQueue::new()).finish_live();
    }
}

/// The chart-sheet generators reach accepted chart sheets, and the stale-cache mutant
/// (`ChartReadsStaleCache`) is caught by generated cases, not only by the fixed ones.
#[test]
fn the_generated_chart_sheets_are_accepted_and_kill_the_stale_cache_mutant() {
    if crate::journal::skip_in_pr("the_generated_chart_sheets_are_accepted_and_kill_the_stale_cache_mutant") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let (mut accepted, mut killed) = (0, 0);
    for i in 0..300 {
        let case = if i % 3 == 2 { structural_case_s().new_tree(&mut runner).unwrap().current() } else { chart_case_s().new_tree(&mut runner).unwrap().current() };
        let mut tally = Tally::default();
        drive(&case, &mut tally, &mut FaultQueue::new()).finish();
        accepted += tally.charts_ok;
        let case2 = case.clone();
        killed += u32::from(std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let mut tally = Tally { sheet_mutant: Some(crate::lib_journal::sheets::SheetMutant::ChartReadsStaleCache), ..Tally::default() };
            drive(&case2, &mut tally, &mut FaultQueue::new()).finish();
        })).is_err());
    }
    println!("chart sheets accepted {accepted}, stale-cache mutant killed in {killed} cases");
    assert!(accepted >= 100, "{accepted} accepted chart sheets");
    assert!(killed >= 5, "the stale-cache mutant survives the generated cases: {killed}");
}

/// PR #805 M1, M2: the oracles' own generators (`structural_case_s`, its `fault_s`), drawn only
/// (no drive), draw each arm the focused coverage tests count, and every fault step, at a floor
/// about a third of what they draw (#791: hundreds of draws, so another arm's change does not
/// push them under); the focused tests then floor what follows a draw.
#[test]
fn the_oracles_generators_draw_every_arm() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let mut n: HashMap<&'static str, u32> = HashMap::new();
    for _ in 0..480 {
        let case = structural_case_s().new_tree(&mut runner).unwrap().current();
        let thread = matches!(case.fx, Fx::Thread);
        for op in &case.ops {
            let arm = match op {
                // only `copy_writes_s` draws sheet 2: its copy at the third position (#826)
                GenOp::Structural(s) if s.sheet == 2 => "structural on the copy",
                GenOp::Structural(_) => "structural",
                GenOp::Content(Where::Copy(..), _) => "copy writes",
                GenOp::SheetOp(g) if g.kind % 10 >= 8 => "copy",
                GenOp::Names(_) => "name",
                GenOp::Barrier(BGen::TabColor { .. }) => "tab colour",
                GenOp::Barrier(BGen::Thread(THREAD_B2)) if thread => "B2's thread",
                GenOp::Table(g) if (1..=3).contains(&(g.kind % 8)) => "table rename",
                GenOp::Table(g) if (4..=6).contains(&(g.kind % 8)) => "column rename",
                _ => continue,
            };
            *n.entry(arm).or_default() += 1;
        }
    }
    println!("drawn in 480 cases: {n:?}");
    for (arm, floor) in [
        ("structural", 150),
        ("copy", 60),
        ("name", 50),
        ("tab colour", 50),
        ("table rename", 35),
        ("column rename", 35),
        ("copy writes", 55),
        ("structural on the copy", 20),
        ("B2's thread", 20),
    ] {
        let got = n.get(arm).copied().unwrap_or(0);
        assert!(got >= floor, "{arm} drawn {got} times (floor {floor}): {n:?}");
    }
    // `fault_s` draws every step (none without `fault-injection`): 1,200 more cases, so the
    // rarest steps (1 in 17 of a case's fault, a third of the cases) are drawn about 23 times
    // (PR #805 round 2 n1)
    let mut steps = [0u32; ALL_STEPS.len()];
    for _ in 0..1200 {
        if let Some((_, k, _)) = structural_case_s().new_tree(&mut runner).unwrap().current().fault {
            steps[usize::from(k) % ALL_STEPS.len()] += 1;
        }
    }
    println!("fault steps drawn in 1,200 cases: {steps:?}");
    #[cfg(feature = "fault-injection")]
    assert!(steps.iter().all(|&k| k >= 3), "fault steps drawn {steps:?}");
}

/// The structural generator draws both axes, insert and delete, and its ops
/// are accepted and refused (and reaches the probe).
#[test]
fn the_structural_generator_accepts_and_refuses_structural_ops() {
    if crate::journal::skip_in_pr("the_structural_generator_accepts_and_refuses_structural_ops") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let (mut drawn, mut accepted) = (0usize, 0usize);
    let mut kinds = std::collections::HashSet::new();
    // the structural arm drawn more often (#791): 100 cases (240 on the oracles' generator)
    for _ in 0..100 {
        let case = focused_case_s(Some(Focus::Structural)).new_tree(&mut runner).unwrap().current();
        drawn += case.ops.iter().filter(|o| matches!(o, GenOp::Structural(_))).count();
        let p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
        accepted += p.struct_log.len();
        kinds.extend(p.struct_log.iter().map(|(_, o)| (o.axis == super::model::Axis::Row, o.insert, o.sheet)));
    }
    println!("structural ops drawn {drawn}, accepted {accepted}, kinds {}", kinds.len());
    assert!(drawn >= 150 && accepted >= 100 && drawn - accepted >= 1, "drawn {drawn}, accepted {accepted}");
    assert!(kinds.len() >= 6, "{kinds:?}");
}

/// #761: `B2`'s thread was removed (the removal logged), and later a delete of `B2`'s row or
/// column was accepted on the sheet the removal named (by the Journal's sheet id, so a copy or
/// move that changes which sheet is first is followed), with no structural op at `B2` on the
/// first sheet before the removal (so the thread was still there). Inserts and deletes that keep
/// `B2` pass with the thread too.
fn removes_b2s_thread_then_deletes_b2(p: &Pair) -> bool {
    use crate::lib_journal::op::Op;
    // the structural ops both sides accepted, in the order the Journal logged them
    let mut accepted = p.struct_log.iter().map(|(_, o)| o);
    let mut thread = None;
    for l in p.j.log() {
        match &l.ts_op() {
            Op::Barrier { sheet: Some(s), call: BarrierCall::RemoveCommentThread, .. } if thread.is_none() => thread = Some(*s),
            Op::Structural { sheet, .. } => {
                let Some(o) = accepted.next() else { return false };
                let at_b2 = o.at <= 1;
                match thread {
                    None if o.sheet == 0 && at_b2 => return false,
                    Some(t) if *sheet == t && at_b2 && !o.insert && o.at + o.count > 1 => return true,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    false
}

/// #761 (PR #757 round 1 m3): on the Thread fixture `B2`'s thread is removed and then a delete
/// of `B2`'s row or column is accepted, without and with a copy of the sheet; without the
/// removal the same delete is refused. The cases without a copy are held to every predicate.
#[test]
fn a_delete_of_b2_after_its_thread_is_removed() {
    let s = |row, at, count| GenOp::Structural(SGen { sheet: 0, row, insert: false, at, count });
    let thread = GenOp::Barrier(BGen::Thread(THREAD_B2));
    let copy = GenOp::SheetOp(SheetG { kind: 8, which: 0, name: 5 });
    for (ops, held) in [
        (vec![thread.clone(), s(false, 1, 1)], false),
        (vec![thread.clone(), s(true, 0, 2)], false),
        (vec![copy.clone(), thread.clone(), s(true, 1, 1)], true),
        (vec![thread.clone(), copy, s(false, 1, 1)], true),
    ] {
        let without: Vec<GenOp> = ops.iter().filter(|o| !matches!(o, GenOp::Barrier(_))).cloned().collect();
        let refused = drive(&Case { fx: Fx::Thread, ops: without, fault: None }, &mut Tally::default(), &mut FaultQueue::new());
        assert!(refused.struct_log.is_empty(), "the delete is refused while the thread is there: {ops:?}");
        let case = Case { fx: Fx::Thread, ops, fault: None };
        let mut p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
        assert!(removes_b2s_thread_then_deletes_b2(&p), "{case:?}");
        let before = super::held_to_p();
        p.finish_live();
        if !held {
            assert_eq!(super::held_to_p(), before, "held to P only: {case:?}");
        }
    }
    // PR #777 round 2 m1: a copy of `Sheet2` put first, then a delete of column B on the first
    // sheet (the copy, with no thread): accepted, but not on the sheet whose thread was removed
    let first_copy = GenOp::SheetOp(SheetG { kind: 8, which: 1, name: 0 });
    let case = Case { fx: Fx::Thread, ops: vec![thread, first_copy, s(false, 1, 1)], fault: None };
    let p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
    assert_eq!(p.struct_log.len(), 1, "the delete on the copy is accepted");
    assert!(!removes_b2s_thread_then_deletes_b2(&p), "a delete on another sheet is not the path");
}

/// #761: the structural generator reaches the path above (on the deterministic seed, 10 of
/// 300 cases over every fixture, and 5 to 11 on seven ChaCha seeds; #791: 28 of 240 on the
/// Thread fixture only; with the removal at `B2` taken out, or only inserts at `B2`, or the
/// Thread fixture's cases not split, none).
#[test]
fn the_structural_generator_removes_b2s_thread_before_a_delete_of_b2() {
    if crate::journal::skip_in_pr("the_structural_generator_removes_b2s_thread_before_a_delete_of_b2") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let mut reached = 0;
    // the Thread fixture only (#791): 240 cases (300 over every fixture)
    for _ in 0..240 {
        let case = focused_case_s(Some(Focus::Thread)).new_tree(&mut runner).unwrap().current();
        let p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
        reached += u32::from(removes_b2s_thread_then_deletes_b2(&p));
    }
    println!("B2's thread removed before a delete of B2 in {reached} of 240 cases");
    assert!(reached >= 4, "reached in {reached} cases");
}

/// PR #548 round 2 m1: the display-name table arm of the generator is drawn often
/// enough that the default-count oracle (256 cases, keyed and structural alternating,
/// `finish_live`; since ADR-0029 R2 the only save path, so #606 is gone) kills a table cached by its name instead of
/// its display name (`CACHE_TABLE_NAME_NOT_DISPLAY_NAME`), the M1 regression of
/// PR #548. Before the `DispTable` arm 9 of 256 cases drew such a table op and
/// none killed the mutant; now 40 of 256 do (an add accepted, then a save) and 20 kill it.
#[test]
fn table_display_name_mutant_is_killed_by_generated_cases() {
    if crate::journal::skip_in_pr("table_display_name_mutant_is_killed_by_generated_cases") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let (mut drawn, mut killed) = (0, 0);
    for i in 0..256 {
        let case = if i % 2 == 0 { case_s().new_tree(&mut runner).unwrap().current() } else { structural_case_s().new_tree(&mut runner).unwrap().current() };
        drawn += u32::from(case.ops.iter().any(|op| matches!(op, GenOp::Barrier(BGen::DispTable { kind: 0, .. }))));
        crate::tables::CACHE_TABLE_NAME_NOT_DISPLAY_NAME.with(|c| c.set(true));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
        }));
        crate::tables::CACHE_TABLE_NAME_NOT_DISPLAY_NAME.with(|c| c.set(false));
        killed += u32::from(r.is_err());
    }
    println!("display-name table adds drawn in {drawn} of 256 cases, mutant killed in {killed}");
    assert!(drawn >= 25, "the display-name arm is drawn in {drawn} cases");
    assert!(killed >= 10, "the table-cached-by-name mutant survives the generated cases: {killed}");
}

#[test]
fn the_generator_hits_every_op_family_and_some_refusals() {
    if crate::journal::skip_in_pr("the_generator_hits_every_op_family_and_some_refusals") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::{Config, TestRunner};
    // a fixed seed: the floors below are then not flaky
    let mut runner = TestRunner::deterministic();
    let _ = Config::default();
    let mut tally = Tally::default();
    let mut families = std::collections::HashSet::new();
    let mut full: HashMap<&'static str, u32> = HashMap::new();
    let mut content = 0;
    // #791: a fault of every step waits from the first case (a draw's fault joins behind them), so
    // each step fires early instead of on the stream's first draw of it (`RangeFeature` first
    // fired past case 384 without them); that `fault_s` draws every step is floored in
    // `the_oracles_generators_draw_every_arm` (PR #805 M2)
    let mut carried: FaultQueue = (0..ALL_STEPS.len() as u8).map(|k| (0, k, k % 2 == 0)).collect();
    // ADR-0039 G-W7 added a barrier arm: the deterministic stream moved, the floors need more cases
    for _ in 0..640 {
        let case = keyed_case_s().new_tree(&mut runner).unwrap().current();
        for op in &case.ops {
            families.insert(std::mem::discriminant(op));
        }
        let mut p = drive(&case, &mut tally, &mut carried);
        for (k, n) in p.j.stats().ts_full() {
            *full.entry(k).or_default() += n;
        }
        content += p.j.stats().ts_content();
        p.finish();
        // oracle 12 (PR 199 m2): replaying the generated sequence, barrier
        // ops included, rebuilds the shadow byte for byte (§3.2)
        let mut p = p;
        let before = p.j.shadow().to_bytes().unwrap();
        p.j.rebuild().expect("replay of a generated sequence");
        assert!(
            p.j.shadow().to_bytes().unwrap() == before,
            "replay changed the shadow\nops: {:#?}",
            case.ops
        );
    }
    // R2 is actually exercised: full restores on every string kind and on
    // formulas, and content-only restores. R1 absorbs the write-backs that
    // repeat the current value (they skip instead of apply-and-restore),
    // so the formula/shared floors sit below their R1-off levels; every
    // kind still restores.
    println!("full restores {full:?}, content {content}");
    let n = |k: &str| full.get(k).copied().unwrap_or(0);
    assert!(
        n("value") >= 10 && n("formula") >= 3 && n("shared") >= 1 && n("inline") >= 1,
        "full restores {full:?}"
    );
    assert!(content >= 10, "content restores {content}");
    assert_eq!(families.len(), 10);
    let t = &tally;
    println!(
        "ok {} refused {}; row/col ok {} refused {}; clear ok {}; dynamic ok {}; faults fired {} recovered {}; steps {:?}",
        t.ok, t.refused, t.rc_ok, t.rc_refused, t.clear_ok, t.dynamic_ok, t.fired, t.recovered, t.steps
    );
    println!(
        "skips {} (content {} style {} two-half {} cells {})",
        t.skips, t.skip_content, t.skip_style, t.skip_twohalf, t.skip_cells
    );
    // R1 fires on every kind (fail loudly if it never fires). Two-half
    // and whole-batch skips are rare under the fixed generator (fixed
    // two-half values, all-cells-must-match batches), so their floors sit
    // at "fires", not > 5; the seed is fixed, so they are still exact.
    assert!(t.skips > 50, "skips {}", t.skips);
    assert!(
        t.skip_content > 5 && t.skip_style > 5 && t.skip_twohalf > 2 && t.skip_cells > 0,
        "content {} style {} two-half {} cells {}",
        t.skip_content,
        t.skip_style,
        t.skip_twohalf,
        t.skip_cells
    );
    assert!(t.ok > 1000 && t.refused > 100, "ok {}, refused {}", t.ok, t.refused);
    assert!(t.rc_ok > 50 && t.rc_refused > 10, "row/col {} {}", t.rc_ok, t.rc_refused);
    println!("barrier ok {} refused {}: {:?}", t.barrier_ok, t.barrier_refused, t.barrier_kinds);
    assert!(t.barrier_ok > 100 && t.barrier_refused > 30, "barrier {} {}", t.barrier_ok, t.barrier_refused);
    // the removals (`remove_hyperlink`, `remove_validation`) are accepted only on a range that holds one: fixed
    // cases b05 and b09 cover them, the generated stream (reshaped by J1c2's arms) may not
    for kind in [
        "merge", "merge_clearing", "unmerge", "hyperlink", "hyperlink+text",
        "validation", "cf", "autofilter", "remove_autofilter", "dxf",
    ] {
        assert!(t.barrier_kinds.contains_key(kind), "no accepted {kind}: {:?}", t.barrier_kinds);
    }
    assert!(t.clear_ok > 20, "clear {}", t.clear_ok);
    assert!(t.dynamic_ok > 10, "dynamic {}", t.dynamic_ok);
    assert!(t.session_ok > 10, "session xf {}", t.session_ok);
    #[cfg(feature = "fault-injection")]
    {
        assert!(t.fired > 10 && t.recovered > 10, "faults {} {}", t.fired, t.recovered);
        assert_eq!(t.steps.len(), 7, "steps fired: {:?}", t.steps);
    }
}

/// ADR-0031 N: the structural generator draws name ops (`set_defined_names`, print
/// references); a floor of them is logged (accepted and not a no-op), and some are refused or
/// no-ops. Each case meets oracle 1 and replays byte for byte (oracle 12).
#[test]
fn the_structural_generator_draws_name_ops() {
    if crate::journal::skip_in_pr("the_structural_generator_draws_name_ops") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let (mut drawn, mut logged) = (0, 0);
    // the name arm drawn more often (#791): 100 cases (200 on the oracles' generator)
    for _ in 0..100 {
        let case = focused_case_s(Some(Focus::Names)).new_tree(&mut runner).unwrap().current();
        drawn += case.ops.iter().filter(|op| matches!(op, GenOp::Names(_))).count();
        let mut p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
        logged += p.j.log().iter().filter(|l| matches!(l.ts_op(), crate::lib_journal::op::Op::Names(_))).count();
        p.finish();
        let before = p.j.shadow().to_bytes().unwrap();
        p.j.rebuild().expect("replay");
        assert!(p.j.shadow().to_bytes().unwrap() == before, "replay changed the shadow\nops: {:#?}", case.ops);
    }
    println!("name ops drawn {drawn}, logged {logged}");
    assert!(logged >= 30, "logged name ops {logged} of {drawn}");
    assert!(drawn - logged >= 10, "refused or no-op name ops {}", drawn - logged);
}

/// ADR-0031 T: the structural generator draws tab colour ops; a floor of them is logged, some
/// are refused or no-ops (the same colour again), and some are logged on a sheet a move or a
/// later op moved. Each case meets oracle 1 and replays byte for byte (oracle 12).
#[test]
fn the_structural_generator_draws_tab_colour_ops() {
    if crate::journal::skip_in_pr("the_structural_generator_draws_tab_colour_ops") {
        return;
    }
    use crate::lib_journal::op::Op;
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let (mut drawn, mut logged, mut with_sheet_ops) = (0, 0, 0);
    // the tab colour arm drawn more often (#791): 100 cases (128 on the oracles' generator)
    for _ in 0..100 {
        let case = focused_case_s(Some(Focus::TabColor)).new_tree(&mut runner).unwrap().current();
        let n = case.ops.iter().filter(|op| matches!(op, GenOp::Barrier(BGen::TabColor { .. }))).count();
        drawn += n;
        let mut p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
        let l = p.j.log().iter().filter(|l| matches!(&l.ts_op(), Op::Barrier { call: BarrierCall::SetTabColor(_), .. })).count();
        logged += l;
        if l > 0 && case.ops.iter().any(|op| matches!(op, GenOp::SheetOp(_))) {
            with_sheet_ops += 1;
        }
        p.finish();
        let before = p.j.shadow().to_bytes().unwrap();
        p.j.rebuild().expect("replay");
        assert!(p.j.shadow().to_bytes().unwrap() == before, "replay changed the shadow\nops: {:#?}", case.ops);
    }
    println!("tab colour ops drawn {drawn}, logged {logged}, cases with sheet ops {with_sheet_ops}");
    assert!(logged >= 20, "logged tab colour ops {logged} of {drawn}");
    assert!(drawn - logged >= 10, "refused or no-op tab colour ops {}", drawn - logged);
    assert!(with_sheet_ops >= 5, "logged tab colours in cases with sheet ops {with_sheet_ops}");
}

/// ADR-0031 C1: the structural generator draws `copy_sheet` (of a Base sheet, of a sheet the
/// session added or copied, at any position); a floor of them is logged, some are refused, and
/// a floor of them takes the source's recorded strips (a name edit, a sheet op, a row or column
/// op or `set_autofilter` before the copy recorded strips on its source) or inherits marks. Each
/// case meets oracle 1 and replays byte for byte, with the same records (oracle 12).
#[test]
fn the_structural_generator_draws_copies() {
    if crate::journal::skip_in_pr("the_structural_generator_draws_copies") {
        return;
    }
    use crate::lib_journal::op::{Op, SheetLogged};
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let is_copy = |op: &GenOp| matches!(op, GenOp::SheetOp(g) if g.kind % 10 >= 8);
    let (mut drawn, mut logged, mut of_session, mut with_guids, mut pending, mut marks) = (0, 0, 0, 0, 0, 0);
    let copies = || crate::lib_journal::copy::COPIES.with(std::cell::Cell::get);
    // the copy arm drawn more often (#791): 240 cases (640 on the oracles' generator)
    for _ in 0..240 {
        let case = focused_case_s(Some(Focus::Copy)).new_tree(&mut runner).unwrap().current();
        drawn += case.ops.iter().filter(|op| is_copy(op)).count();
        // the live appends only: `finish` and the rebuild replay the same copies (m4)
        let before = copies();
        let mut p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
        let after = copies();
        (pending, marks) = (pending + after.1 - before.1, marks + after.2 - before.2);
        for l in p.j.log() {
            if let Op::Sheet { call: SheetLogged::Copy { source, guids, .. }, .. } = &l.ts_op() {
                logged += 1;
                with_guids += usize::from(!guids.is_empty());
                of_session += usize::from(matches!(source, crate::lib_journal::ids::SheetId::New(_)));
            }
        }
        p.finish();
        let (bytes, calcs) = (p.j.shadow().to_bytes().unwrap(), p.j.ts_calcs().clone());
        p.j.rebuild().expect("replay");
        assert!(p.j.shadow().to_bytes().unwrap() == bytes, "replay changed the shadow\nops: {:#?}", case.ops);
        assert_eq!(*p.j.ts_calcs(), calcs, "replay changed the records\nops: {:#?}", case.ops);
    }
    println!("copies drawn {drawn}, logged {logged} ({of_session} of a session sheet, {with_guids} with GUIDs), with recorded source strips {pending}, with inherited marks {marks}");
    assert!(logged >= 30, "logged copies {logged} of {drawn}");
    assert!(of_session >= 2, "copies of an added or copied sheet {of_session}");
    assert!(with_guids >= 3, "copies that drew GUIDs {with_guids}");
    assert!(drawn - logged >= 10, "refused copies {}", drawn - logged);
    assert!(pending >= 5, "copies with the source's recorded strips {pending}");
    assert!(marks >= 10, "copies with inherited marks {marks}");
}

/// #817: `copy_writes_s` alone on each fixture copies the source to its position as `Cb`, its
/// writes are accepted, and the copy's writes are logged on `Cb` (PR #825 M1: a copy placed
/// elsewhere, or `Where::Copy` resolved to another sheet, would write the source only). #826: the
/// blocks that copy `Sheet1` or place `Cb` first or second write `Cb` too, and the row and column
/// ops on `Cb` are logged on it.
#[test]
fn the_copy_writes_land_on_the_copy() {
    use crate::lib_journal::op::{Op, SheetLogged};
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let (mut on_copy, mut sheet1, mut placed, mut on_placed, mut structural) = (0, 0, 0, 0, 0);
    for fx in [Fx::Oracle("A1:C5"), Fx::Position, Fx::Group, Fx::Thread] {
        for _ in 0..10 {
            let ops = copy_writes_s().new_tree(&mut runner).unwrap().current();
            let Some(GenOp::SheetOp(g)) = ops.iter().find(|o| matches!(o, GenOp::SheetOp(_))) else { unreachable!() };
            let position = usize::from(g.name);
            let structs = ops.iter().filter(|o| matches!(o, GenOp::Structural(_))).count();
            let mut tally = Tally::default();
            let mut p = drive(&Case { fx, ops: ops.clone(), fault: None }, &mut tally, &mut FaultQueue::new());
            let copied = p.j.log().iter().any(|l| matches!(&l.ts_op(), Op::Sheet { call: SheetLogged::Copy { .. }, .. }));
            assert!(copied && tally.refused == 0 && tally.ok as usize == ops.len() - 1 - structs, "{fx:?} {ops:?}");
            assert_eq!(p.j.shadow().sheet_names().nth(position), Some("Cb"), "{fx:?} {ops:?}");
            let cp = p.j.sheet_id(position);
            // a write that changes nothing is not logged (R1), so at most the one write per block
            let n = p.j.log().iter().filter(|l| matches!(&l.ts_op(), Op::Cell { sheet, .. } if *sheet == cp)).count();
            assert!(n <= 1, "{fx:?} {ops:?}: {n} writes on Cb");
            on_copy += n;
            sheet1 += usize::from(g.which == 0);
            placed += usize::from(position != 2);
            on_placed += if position != 2 { n } else { 0 };
            structural += p.j.log().iter().filter(|l| matches!(&l.ts_op(), Op::Structural { sheet, .. } if *sheet == cp)).count();
            p.finish();
        }
    }
    println!("writes logged on Cb in {on_copy} of 40 blocks ({on_placed} of the {placed} placing Cb first or second), {sheet1} copies of Sheet1, row/column ops on Cb {structural}");
    assert!(on_copy >= 30, "writes logged on Cb in {on_copy} of 40 blocks");
    assert!(sheet1 >= 3 && placed >= 3 && on_placed >= 3, "{sheet1} copies of Sheet1, {on_placed} writes on Cb in {placed} blocks placing it first or second");
    assert!(structural >= 7, "row/column ops logged on Cb {structural}");
}

/// ADR-0031 R: the structural generator draws table renames; a floor of them is logged (table
/// and column renames, some writing a header), some are refused or no-ops. Each case meets
/// oracle 1 and replays byte for byte (oracle 12). The generator adds no pivot cache or chart,
/// so its saves take outcome 1 only (ADR-0029's outcome 2 is the fixed case's).
#[test]
fn the_structural_generator_draws_table_renames() {
    if crate::journal::skip_in_pr("the_structural_generator_draws_table_renames") {
        return;
    }
    use crate::lib_journal::op::{Op, TableCall};
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let is_rename = |op: &GenOp| matches!(op, GenOp::Table(g) if (1..=6).contains(&(g.kind % 8)));
    let (mut drawn, mut renames, mut columns, mut headers) = (0, 0, 0, 0);
    let full_before = super::rebase::full_outcomes();
    // the table arm drawn more often (#791): 320 cases (480 on the oracles' generator, where
    // column renames sat at the floor)
    for _ in 0..320 {
        let case = focused_case_s(Some(Focus::Table)).new_tree(&mut runner).unwrap().current();
        drawn += case.ops.iter().filter(|op| is_rename(op)).count();
        let mut p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
        for l in p.j.log() {
            match &l.ts_op() {
                Op::Table(TableCall::Rename { .. }) => renames += 1,
                Op::Table(TableCall::RenameColumn { .. }) => columns += 1,
                _ => {}
            }
        }
        headers += p.j.ts_carried().keys().filter(|k| p.j.cell_index(k).is_some_and(|(s, at)| s == 0 && at.row == 0 && (9..=10).contains(&at.col))).count();
        p.finish();
        let before = p.j.shadow().to_bytes().unwrap();
        p.j.rebuild().expect("replay");
        assert!(p.j.shadow().to_bytes().unwrap() == before, "replay changed the shadow\nops: {:#?}", case.ops);
    }
    println!("table renames drawn {drawn}, logged {renames} + {columns} columns, carried headers {headers}, full rebuilds {}", super::rebase::full_outcomes() - full_before);
    assert!(renames >= 10, "logged table renames {renames} of {drawn}");
    // 10 before ADR-0039 G-W5: the extra style variant shifted this deterministic draw to 6 columns
    assert!(columns >= 5, "logged column renames {columns} of {drawn}");
    assert!(headers >= 5, "carried header cells {headers}");
    assert!(drawn - renames - columns >= 20, "refused or no-op renames {}", drawn - renames - columns);
}

/// J1c2's kinds are all accepted somewhere: cases of only those ops (a
/// removal usually follows its add within a case).
#[test]
fn the_generator_accepts_every_part_two_barrier_kind() {
    if crate::journal::skip_in_pr("the_generator_accepts_every_part_two_barrier_kind") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    // #791: table ops on `Table1`..`Table3` drawn more often, so a removal or edit finds the
    // table an add made (once or twice in 64 cases on `bgen2_s` alone): 96 cases
    let table = (0u8..4, 0u8..3).prop_map(|(kind, r)| BGen::Table { kind, r });
    let ops = prop::collection::vec(prop_oneof![6 => bgen2_s(), 1 => table].prop_map(GenOp::Barrier), 12..=40);
    let mut tally = Tally::default();
    let mut carried = FaultQueue::new();
    for _ in 0..96 {
        let ops = ops.new_tree(&mut runner).unwrap().current();
        let case = Case { fx: Fx::Oracle("A1:C5"), ops, fault: None };
        let mut p = drive(&case, &mut tally, &mut carried);
        p.finish();
        let before = p.j.shadow().to_bytes().unwrap();
        p.j.rebuild().expect("replay");
        assert!(p.j.shadow().to_bytes().unwrap() == before, "replay changed the shadow\nops: {ops:#?}", ops = case.ops);
    }
    println!("part two: {:?}", tally.barrier_kinds);
    for kind in [
        "sparklines", "add_note", "set_note_text", "remove_note", "insert_image", "remove_image",
        "add_table", "remove_table", "table_style", "table_filter_button", "break", "freeze",
        "split", "unfreeze", "view_selection", "zoom", "view_display", "gridlines", "rtl",
        "sheet_state", "protect_sheet", "unprotect_sheet", "protect_workbook", "unprotect_workbook",
        "active_sheet",
    ] {
        assert!(tally.barrier_kinds.contains_key(kind), "no accepted {kind}: {:?}", tally.barrier_kinds);
    }
    assert!(tally.barrier_refused > 20, "refused {}", tally.barrier_refused);
}

/// m2: a fixed mixed sequence (keyed ops between the adds and the removals and
/// edits that need them) accepts every removal and edit kind, which the
/// fixed-seed random stream no longer guarantees; strict, with replay.
#[test]
fn a_mixed_sequence_accepts_every_removal_and_edit_kind() {
    let num = |w, v| GenOp::Content(w, Value::Lit(Lit::Number(v)));
    let b = GenOp::Barrier;
    let ops = vec![
        b(BGen::Image { kind: 0, at: 0 }),
        b(BGen::Image { kind: 1, at: 0 }),
        b(BGen::Link { r: 7, kind: 0, text: 0 }),
        num(Where::Hot(0), 2.0),
        b(BGen::RemoveLink(1)),
        b(BGen::Validation { r: 7, kind: 0 }),
        num(Where::Hot(1), 3.0),
        b(BGen::RemoveValidation(1)),
        b(BGen::Note { cell: 1, kind: 0 }),
        num(Where::Hot(2), 4.0),
        b(BGen::Note { cell: 1, kind: 1 }),
        b(BGen::Note { cell: 1, kind: 2 }),
        b(BGen::Table { kind: 0, r: 0 }),
        num(Where::Hot(3), 5.0),
        b(BGen::Table { kind: 2, r: 0 }),
        b(BGen::Table { kind: 3, r: 0 }),
        b(BGen::Table { kind: 1, r: 0 }),
        b(BGen::View(3, 0)),
        b(BGen::View(4, 0)),
        b(BGen::View(0, 0)),
        b(BGen::View(8, 0)),
    ];
    let case = Case { fx: Fx::Oracle("A1:C5"), ops, fault: None };
    let mut tally = Tally::default();
    let mut p = drive(&case, &mut tally, &mut FaultQueue::new());
    p.finish();
    let before = p.j.shadow().to_bytes().unwrap();
    p.j.rebuild().expect("replay");
    assert!(p.j.shadow().to_bytes().unwrap() == before, "replay changed the shadow");
    for kind in [
        "remove_hyperlink", "remove_validation", "remove_note", "set_note_text", "remove_image",
        "remove_table", "table_style", "table_filter_button", "view_selection", "freeze", "rtl",
    ] {
        assert!(tally.barrier_kinds.contains_key(kind), "no accepted {kind}: {:?}", tally.barrier_kinds);
    }
}

fn chart_sheet(series: crate::Series) -> OpInput {
    let chart = crate::Chart::new(crate::ChartType::Column).series(series);
    OpInput::ts_new(0, OpKind::Sheet(crate::lib_journal::op::SheetCall::AddChart {
            name: "Plot".into(),
            chart: Box::new(chart),
            position: 2,
        }))
}

fn keyed_write_then_chart_sheet(unmasked: bool) -> Pair {
    let mut p = Pair::new(&group_workbook("A1:H6"));
    if unmasked {
        *p.j.ts_sheet_mutant_mut() = Some(crate::lib_journal::sheets::SheetMutant::ChartReadsStaleCache);
        crate::mutant_env::own();
    }
    p.step(OpInput::ts_new(0, OpKind::Cell { at: CellIndex { row: 1, col: 0 }, call: CellCall::Number(9.0) })).unwrap();
    p.step(chart_sheet(
        crate::Series::values("Sheet1!$G$2:$G$3")
            .categories("Sheet1!$A$2:$A$3")
            .name("Sheet1!$G$2"),
    )).unwrap();
    p
}

#[test]
fn keyed_write_then_chart_sheet_masks_array_and_formula_cache_reads() {
    keyed_write_then_chart_sheet(false).finish_live();
    let p = keyed_write_then_chart_sheet(true);
    let seq = project::project(&p.seq.to_bytes().unwrap());
    let journal = project::project(&p.j.shadow().to_bytes().unwrap());
    let difference = first_diff(&seq, &journal).expect("unmasked chart cache must change P");
    assert!(difference.contains("xl/charts/chart1.xml"), "{difference}");
}

#[test]
fn chart_sheet_refusal_with_pending_cache_strips_preserves_bytes() {
    let base = oracle_workbook("A1:C5");
    let mut p = Pair::new(&base);
    p.step(OpInput::ts_new(0, OpKind::Cell { at: CellIndex { row: 0, col: 0 }, call: CellCall::Number(9.0) })).unwrap();
    let before = p.j.shadow().to_bytes().unwrap();
    assert!(p.step(chart_sheet(crate::Series::values("Missing!$A$1"))).is_err());
    assert_eq!(p.j.shadow().to_bytes().unwrap(), before);
    p.finish_live();
}

#[test]
fn chart_sheet_masks_malformed_cache_before_decoding() {
    for (ty, value) in [("", "abc"), (r#" t="s""#, "9999")] {
        let sheet = format!(
            r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="C1"{ty}><f>A1*2</f><v>{value}</v></c></row></sheetData>"#,
        );
        let base = fixtures::package(
            &[("Sheet1", sheet), ("Sheet2", "<sheetData/>".into())],
            &[fixtures::plain("known")],
            None,
            &fixtures::custom_styles(false),
        );
        let mut j = Journal::open(base.clone()).unwrap();
        let mut seq = Workbook::from_bytes(base).unwrap();
        let write = num("A1", 9.0);
        let add = chart_sheet(crate::Series::values("Sheet1!$C$1"));
        for op in [write, add] {
            crate::lib_journal::op::apply_seq(&mut seq, &op).unwrap();
            j.append(Api::Native, op).unwrap();
        }
        chart_parts_match(&seq, j.shadow());
    }
}

fn chart_part(wb: &Workbook) -> Vec<u8> {
    let package = ooxml_core::Package::from_bytes(wb.to_bytes().unwrap()).unwrap();
    package.read_part("xl/charts/chart1.xml").unwrap()
}

fn chart_parts_match(first: &Workbook, second: &Workbook) {
    assert_eq!(chart_part(first), chart_part(second));
}

#[test]
fn chart_sheet_rebuild_masks_only_records_before_its_operation() {
    use crate::lib_journal::sheets::SheetMutant;
    let base = oracle_workbook("A1:C5");
    let make = |mutant| {
        let mut j = Journal::open(base.clone()).unwrap();
        *j.ts_sheet_mutant_mut() = mutant;
        let add = chart_sheet(crate::Series::values("Sheet2!$A$1"));
        j.append(Api::Native, add).unwrap();
        let chart = chart_part(j.shadow());
        journal_structural(&mut j, &StructOp { sheet: 0, axis: Axis::Col, insert: false, at: 0, count: 2 }).unwrap();
        j.append(Api::Native, num("A1", 9.0)).unwrap();
        assert_eq!(chart_part(j.shadow()), chart, "later source changes must not recache a chart");
        let before = j.shadow().to_bytes().unwrap();
        j.rebuild().unwrap();
        (before, j.shadow().to_bytes().unwrap())
    };
    let (live, rebuilt) = make(None);
    assert_eq!(live, rebuilt);
    let (live, rebuilt) = make(Some(SheetMutant::ChartReadsFutureStrips));
    assert_ne!(live, rebuilt, "including future strips must change rebuild output");
}

/// Manual release measurement. Both paths read the same formulas after insertion.
#[test]
#[ignore = "manual chart source scaling measurement"]
fn chart_sheet_structural_mask_cost() {
    use std::fmt::Write as _;
    use std::time::Instant;

    for rows in [1000, 2000, 4000] {
        let mut xml = "<sheetData>".to_owned();
        for row in 1..=rows {
            write!(xml, r#"<row r="{row}"><c r="A{row}"><v>1</v></c><c r="C{row}"><f>A{row}*2</f><v>2</v></c></row>"#).unwrap();
        }
        xml.push_str("</sheetData>");
        let base = fixtures::package(
            &[("Sheet1", xml), ("Sheet2", "<sheetData/>".into())],
            &[],
            None,
            &fixtures::custom_styles(false),
        );
        let mut j = Journal::open(base.clone()).unwrap();
        let mut seq = Workbook::from_bytes(base).unwrap();
        let structural = OpInput::ts_new(0, OpKind::Structural {
                axis: crate::lib_journal::ids::Axis::Row,
                kind: crate::lib_journal::ids::StepKind::Insert,
                at: 0,
                count: 1,
            });
        crate::lib_journal::op::apply_seq(&mut seq, &structural).unwrap();
        j.append(Api::Native, structural).unwrap();

        let add = chart_sheet(crate::Series::values(format!("Sheet1!$C$2:$C${}", rows + 1)));
        let start = Instant::now();
        crate::lib_journal::op::apply_seq(&mut seq, &add).unwrap();
        let sequential = start.elapsed();
        let start = Instant::now();
        j.append(Api::Native, add).unwrap();
        eprintln!("{rows} formula cells: sequential {sequential:?}, Journal {:?}", start.elapsed());
        chart_parts_match(&seq, j.shadow());
    }
}

#[test]
fn chart_sheet_limits_strip_errors_to_source_cells() {
    use crate::lib_journal::commit::CalcInputs;

    let base = out_of_order_dependent_workbook();
    let mut workbook = Workbook::from_bytes(base.clone()).unwrap();
    let at = CellIndex { row: 0, col: 0 };
    let inputs = || {
        let mut inputs = CalcInputs::default();
        *inputs.ts_seeds_mut() = vec![(0, at)];
        *inputs.ts_written_mut() = vec![(0, at, 1)];
        inputs
    };
    assert!(workbook.pending_strips(&inputs().as_edit()).is_err());
    let chart = |reference| crate::Chart::new(crate::ChartType::Column)
        .series(crate::Series::values(reference));
    let bad = chart("Sheet2!$A$1");
    let projection_failed = std::cell::Cell::new(false);
    let pending = || Some(crate::charts::ChartCacheInputs::ts_new(Ok(inputs()), &projection_failed));
    assert!(workbook.add_chart_sheet_with_inputs("Plot", &bad, 2, pending()).is_err());
    assert!(projection_failed.get());
    assert_eq!(workbook.to_bytes().unwrap(), base);

    let good = chart("Sheet1!$A$1");
    projection_failed.set(false);
    workbook.add_chart_sheet_with_inputs("Plot", &good, 2, pending()).unwrap();
    assert!(!projection_failed.get());
}

#[cfg(feature = "fault-injection")]
#[test]
fn chart_sheet_failure_restores_pending_sources_for_retry() {
    let base = oracle_workbook("A1:C5");
    let mut j = Journal::open(base.clone()).unwrap();
    let write = num("A1", 9.0);
    let add = chart_sheet(crate::Series::values("Sheet1!$C$1"));
    j.append(Api::Native, write.clone()).unwrap();
    let before = j.shadow().to_bytes().unwrap();
    j.shadow_mut().inject_apply_failure(ApplyStep::StructuralRebuild);
    assert!(matches!(j.append(Api::Native, add.clone()), Err(JournalError::Internal { .. })));
    assert_eq!(j.shadow().to_bytes().unwrap(), before);
    j.append(Api::Native, add.clone()).unwrap();

    let mut sequential = Workbook::from_bytes(base).unwrap();
    crate::lib_journal::op::apply_seq(&mut sequential, &write).unwrap();
    crate::lib_journal::op::apply_seq(&mut sequential, &add).unwrap();
    chart_parts_match(&sequential, j.shadow());
}


#[test]
fn chart_sheet_projection_errors_are_internal_and_preserve_bytes() {
    let mut journal = Journal::open(oracle_workbook("A1:C5")).unwrap();
    journal.append(Api::Native, num("A1", 9.0)).unwrap();
    *journal.ts_sheet_mutant_mut() = Some(crate::lib_journal::sheets::SheetMutant::ChartProjectionFails);
    crate::mutant_env::own();
    let before = journal.shadow().to_bytes().unwrap();
    let add = chart_sheet(crate::Series::values("Sheet1!$C$1"));
    assert!(matches!(
        journal.append(Api::Native, add),
        Err(JournalError::Internal { .. })
    ));
    assert_eq!(journal.shadow().to_bytes().unwrap(), before);
}

/// J2e finding (fixed by PR #278): a chart sheet added after a structural op builds its
/// `numCache` from the cells' cached values. The sequential op has stripped
/// the cells its record names (`C1 = A1*2` after `delete_cols(0, 2)`), the
/// Journal's shadow (`Deferred`) has not, so P differs in `xl/charts/chart1.xml`.
/// It was a J2 acceptance blocker; the chart now reads the R3 inputs before its
/// operation. The generator draws chart sheets since J3e-a.
#[test]
fn a_chart_sheet_after_a_structural_op_matches_the_sequential_call() {
    use crate::lib_journal::op::SheetCall;
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3"));
    let mut p = Pair::new(&oracle_workbook("A1:C5"));
    p.step_structural(StructOp { sheet: 0, axis: Axis::Col, insert: false, at: 0, count: 2 }).unwrap();
    p.step(OpInput::ts_new(0, OpKind::Sheet(SheetCall::AddChart { name: "Plot".into(), chart: Box::new(chart), position: 2 }))).unwrap();
    p.finish();
}

/// #898: an array over `C2:C3` leaves the literal `C3` in the sequential output, which the
/// chart over `C1:C3` reads; the Journal save strips it as a result cell, so its chart lacks
/// that point. The chart-cache allowance lets it omit exactly such a point.
#[test]
fn a_chart_over_an_array_result_cell_may_omit_the_leftover_literal_point() {
    let case = Case {
        fx: Fx::Group,
        ops: vec![
            GenOp::Content(Where::Earlier(0), Value::Revert),
            GenOp::SharedBait,
            GenOp::Content(Where::Hot(3), Value::Repeat),
            GenOp::Content(Where::Earlier(0), Value::Lit(Lit::Array("A1:A3*2", 1, 0))),
            GenOp::SheetOp(SheetG { kind: 3, which: 235, name: 227 }),
        ],
        fault: None,
    };
    drive_with_mutant(&case, None);
}

#[test]
fn writing_an_old_sheet_reference_after_rename_changes_formula_content() {
    use crate::lib_journal::op::SheetCall;

    let base = oracle_workbook("A1:C5");
    let base_doc = Doc::of(&base);
    let formula_cell = (1, CellIndex { row: 0, col: 0 });
    for reuse_name in [false, true] {
        let mut pair = Pair::new(&base);
        pair.step(OpInput::ts_new(0, OpKind::Sheet(SheetCall::Rename {
                name: "Sheet1".into(),
                new_name: "Extra2".into(),
            }))).unwrap();
        let renamed = Doc::of(&pair.j.shadow().to_bytes().unwrap());
        assert!(!renamed.content_differs(&base_doc, formula_cell, false));
        if reuse_name {
            pair.step(OpInput::ts_new(0, OpKind::Sheet(SheetCall::Add { name: "Sheet1".into(), position: 2, id: None }))).unwrap();
            pair.step(cell(2, "A1", CellCall::Number(5.0))).unwrap();
        } else {
            pair.step(num("D7", 1.0)).unwrap();
        }
        pair.step(cell(1, "A1", CellCall::Formula("Sheet1!A1+1".into()))).unwrap();
        let old_reference = Doc::of(&pair.j.shadow().to_bytes().unwrap());
        assert!(old_reference.content_differs(&base_doc, formula_cell, false), "reuse_name={reuse_name}");
        pair.finish_live();
    }
}

// Sequential writes strip immediately, while Journal R3 uses net seeds.
// Use oracle 1's fixture, coordinate and literal generators, but ensure
// each content write changes the Base and only write each coordinate once.
// The fixed R2 case checks restoration against the unchanged sequential Base.
fn range_case_s() -> impl Strategy<Value = Case> {
    let writes = lit_s().prop_filter_map("fresh literal cell value", |value| {
        Some(match value {
            Lit::Number(value) => Lit::Number(value + 1000.0),
            Lit::Str(_) => Lit::Str("new shared string"),
            Lit::Inline(_) => Lit::Inline("new inline string"),
            Lit::Rich(_) => Lit::Rich(true),
            Lit::RichDecl(_) => Lit::RichDecl(true),
            Lit::Bool(_) => Lit::Bool(false),
            Lit::Error(error) => Lit::Error(error),
            Lit::DateTime => Lit::DateTime,
            Lit::Formula(_) => Lit::Formula("42+1"),
            _ => return None,
        })
    });
    case_over(
        (where_s(), writes)
            .prop_map(|(pos, value)| GenOp::Content(pos, Value::Lit(value)))
            .boxed(),
    )
    .prop_map(|mut case| {
        case.fault = None;
        case
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    #[test]
    fn sequential_equals_journal_range_reads(case in range_case_s()) {
        use crate::{CellRange, DateRead, FormulaRead, ReadOptions, UsedRange};

        let mut resolver = Resolver::new(case.fx);
        let mut pair = Pair::new(&case.fx.bytes());
        let mut written = std::collections::HashSet::new();
        for op in &case.ops {
            let input = resolver.resolve(op);
            let OpKind::Cell { at, .. } = *input.ts_kind() else { unreachable!() };
            if written.insert((input.ts_sheet(), at)) {
                let _ = pair.step(input);
            }
        }
        for sheet in 0..pair.seq.sheet_names().count() {
            let mut worksheet = pair.seq.worksheet_by_index(sheet).unwrap();
            let stored = match worksheet.used_range(UsedRange::Stored) {
                Ok(stored) => {
                    assert_eq!(pair.j.used_range(sheet, UsedRange::Stored).unwrap(), stored);
                    stored
                }
                Err(crate::Error::OutOfOrder(_)) => {
                    std::assert_matches!(
                        pair.j.used_range(sheet, UsedRange::Stored),
                        Err(JournalError::Op(crate::Error::OutOfOrder(_)))
                    );
                    None
                }
                Err(error) => panic!("stored extent: {error}"),
            };
            let touched = written.iter()
                .filter(|&&(s, _)| s == sheet)
                .map(|&(_, at)| at)
                .fold(None, |range: Option<CellRange>, at| {
                    Some(range.map_or(CellRange { first: at, last: at }, |r| r.union(at)))
                });
            for range in [touched, stored].into_iter().flatten() {
                for dates in [DateRead::Typed, DateRead::Serial] {
                    for formulas in [FormulaRead::Omit, FormulaRead::Text] {
                        let opts = ReadOptions { dates, formulas, ..ReadOptions::default() };
                        let actual = pair.j.read_range(sheet, range, &opts);
                        let expected = match worksheet.read_range(range, &opts) {
                            Ok(expected) => expected,
                            Err(crate::Error::OutOfOrder(_)) => {
                                std::assert_matches!(actual, Err(JournalError::Op(crate::Error::OutOfOrder(_))));
                                continue;
                            }
                            Err(error) => panic!("range read: {error}"),
                        };
                        let actual = actual.unwrap();
                        assert_eq!(
                            actual, expected,
                            "{case:?}, sheet {sheet}, {range}, {opts:?}"
                        );
                    }
                }
            }
        }
    }
}

/// Main-red cases (PR #474 follow-up): the dimension clause after sheet ops.
#[cfg(test)]
mod dimension_after_sheet_ops {
    use super::*;

    fn sg(kind: u8, which: u8, name: u8) -> GenOp {
        GenOp::SheetOp(SheetG { kind, which, name })
    }

    fn run(case: Case) {
        let mut p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
        p.finish();
    }

    #[test]
    fn chart_sheet_between_baits_then_write() {
        run(Case {
            fx: Fx::Oracle("A1:A2"),
            ops: vec![
                sg(3, 0, 74),
                GenOp::SharedBait,
                sg(212, 1, 75),
                GenOp::SharedBait,
                GenOp::Write(vec![(Where::Earlier(0), WVal::Number(1.0)), (Where::Earlier(0), WVal::Number(1.0))], true),
            ],
            fault: None,
        });
    }

    #[test]
    fn bait_chart_sheet_bait() {
        run(Case {
            fx: Fx::Oracle("A1:A2"),
            ops: vec![GenOp::SharedBait, sg(3, 0, 0), GenOp::SharedBait],
            fault: None,
        });
    }

    #[test]
    fn rename_structural_link() {
        run(Case {
            fx: Fx::Position,
            ops: vec![
                sg(144, 0, 24),
                GenOp::Structural(SGen { sheet: 0, row: false, insert: true, at: 0, count: 2 }),
                GenOp::Barrier(BGen::Link { r: 0, kind: 0, text: 1 }),
            ],
            fault: None,
        });
    }

    /// PR #508's failing case: a sheet add, 3 rows inserted at 7, a hyperlink with text.
    #[test]
    fn add_sheet_insert_rows_link() {
        run(Case {
            fx: Fx::Oracle("A1:C5"),
            ops: vec![
                sg(0, 0, 24),
                GenOp::Structural(SGen { sheet: 0, row: true, insert: true, at: 7, count: 3 }),
                GenOp::Barrier(BGen::Link { r: 4, kind: 0, text: 1 }),
            ],
            fault: None,
        });
    }

    /// Issue #505: a sheet add, one column inserted at 1 on sheet 0, a hyperlink with text.
    /// Reported as `DOHGS1` differing from the Base; no longer reproduces on main.
    #[test]
    fn add_sheet_insert_column_link_505() {
        run(Case {
            fx: Fx::Oracle("A1:C5"),
            ops: vec![
                sg(16, 0, 104),
                GenOp::Structural(SGen { sheet: 0, row: false, insert: true, at: 1, count: 1 }),
                GenOp::Barrier(BGen::Link { r: 8, kind: 0, text: 1 }),
            ],
            fault: None,
        });
    }

    /// Issue #505, production side: the sequential Workbook shifts `dimension` by the
    /// inserted column and the hyperlink text grows it to the written cell; no garbage ref.
    #[test]
    fn sequential_dimension_after_insert_column_505() {
        use crate::Workbook;
        use std::io::Read;
        let mut wb = Workbook::from_bytes(crate::journal::fixtures::oracle_workbook("A1:C5")).unwrap();
        wb.add_sheet("Added", 2).unwrap();
        wb.worksheet_by_index(0).unwrap().insert_cols(1, 1).unwrap();
        wb.worksheet_by_index(0)
            .unwrap()
            .set_hyperlink(
                "D10",
                &Link::Url("https://example.com/a".into()),
                &LinkOptions { text: Some("x".into()), ..LinkOptions::default() },
            )
            .unwrap();
        let bytes = wb.to_bytes().unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut xml = String::new();
        z.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut xml).unwrap();
        assert!(xml.contains(r#"<dimension ref="A1:D10"/>"#), "{xml}");
        assert!(!xml.contains("DOHGS"), "{xml}");
    }

    /// Issue #536: a hyperlink with text at a cell outside `dimension`.
    #[test]
    fn dimension_after_hyperlink_barrier_536() {
        run(Case {
            fx: Fx::Oracle("A1:A2"),
            ops: vec![GenOp::Barrier(BGen::Link { r: 8, kind: 0, text: 1 })],
            fault: None,
        });
    }
}

/// Issue #537: a `t="d"` write (`IsoDate`) reads as a content change to R3 (P compares
/// the raw `t`/`v`) and the sequential path, so `fullCalcOnLoad` is set; the predicate's
/// `Doc` ignored the raw value and expected it unset.
#[cfg(test)]
mod full_calc_after_revert_and_group_write {
    use super::*;

    #[test]
    fn revert_then_group_write_of_an_empty_cell() {
        run();
    }

    fn run() {
        let case = Case {
            fx: Fx::Position,
            ops: vec![
                GenOp::Content(Where::Grid(0, 3), Value::Revert),
                GenOp::Groups(vec![(Where::Earlier(0), WVal::Iso("2024-01-02T03:04:05.000Z"))]),
            ],
            fault: None,
        };
        drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
    }
}

/// PR #539 review m1, PR #556 review n1: raw-only writes (`IsoDate` is `t="d"`, which P
/// compares as raw `t`/`v`) were drawn too rarely by the shared generators to kill a
/// mutant that stops R3 seeding them. This is a separate family (the shared streams do
/// not move): up to two ordinary ops, then one `groups` batch made only of Iso writes
/// (same place or others), so the Iso write is the call that decides `fullCalcOnLoad`
/// and the dependents' caches. Kills `PContent` mapping `"d"` to `Empty` in
/// `state::p_content` at the default case count.
fn iso_case_s() -> impl Strategy<Value = Case> {
    let iso = prop::sample::select(vec!["2024-01-02T03:04:05.000Z", "2025-06-01T05:04:03.012Z"]);
    let batch = prop::collection::vec((where_s(), iso), 1..=3)
        .prop_map(|c| GenOp::Groups(c.into_iter().map(|(w, s)| (w, WVal::Iso(s))).collect()));
    (prop::collection::vec(keyed_op_s(), 0..=2), batch, prop_oneof![Just(Fx::Position), Just(Fx::Sensitive)])
        .prop_map(|(mut ops, batch, fx)| {
            ops.push(batch);
            Case { fx, ops, fault: None }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 1 over cases that end in an Iso-only `groups` batch.
    #[test]
    fn oracle1_with_iso_writes(case in iso_case_s()) {
        drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
    }
}

/// Found by a proptest draw while fixing PR #548 (independent of table naming): columns
/// inserted at D shift the fixture's D1 (stored outside its stale dimension A1:C5) to G1, where
/// the table header reuses its text without writing it; the sequential-side dimension predicate
/// demanded every target of the table (a superset) be inside the dimension.
#[test]
fn a_table_after_a_column_insert_is_inside_the_dimension() {
    let case = Case { fx: Fx::Oracle("A1:C5"), ops: vec![GenOp::Structural(SGen { sheet: 0, row: false, insert: true, at: 3, count: 3 }), GenOp::Barrier(BGen::Table { kind: 0, r: 0 })], fault: None };
    drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
}




/// Found on PR #657's CI (cc 466587ce…): a copy of `Sheet2` (`A1 = Sheet1!A1+1`), a column
/// deleted on `Sheet1` (strips the copy's `A1`), the copy deleted, a sheet added at its
/// position. The harness's model kept the deleted copy's id at that position, so the added
/// sheet took it and the dead copy's strip was wanted from the Journal's records.
#[test]
fn a_sheet_added_where_a_copy_was_deleted_takes_a_fresh_id() {
    let sheet = |kind, which, name| GenOp::SheetOp(SheetG { kind, which, name });
    let case = |fx, which, name, at, del, add| Case {
        fx,
        ops: vec![
            sheet(8, which, name),
            GenOp::Structural(SGen { sheet: 0, row: false, insert: false, at, count: 1 }),
            sheet(del, 0, 0),
            sheet(add, 0, 4),
        ],
        fault: None,
    };
    // cc 466587ce (`oracle1_with_structural_ops`) and cc 09f565c0 (`…_with_structural_chart_sheets`,
    // main's CI at 90e427fa)
    for case in [case(Fx::Thread, 157, 20, 5, 204, 210), case(Fx::Position, 0, 89, 0, 74, 80)] {
        drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
    }
}

/// Issue #778 and PR #783 round 1 M1: a copy's inherited marks and `fullCalcOnLoad`. Sheet 1
/// is the copy "Cp" once Sheet2 (`A1 = Sheet1!A1+1`) is copied to position 1, so the ops after
/// the copy act on the copy. Each case states both sides' flags.
mod full_calc_after_a_copy {
    use super::*;

    fn flags(ops: Vec<GenOp>) -> (bool, bool) {
        let case = Case { fx: Fx::Oracle("A1:C5"), ops, fault: None };
        let out = drive(&case, &mut Tally::default(), &mut FaultQueue::new()).finish_live();
        let journal = out.journal.expect("the Journal saves");
        (Doc::of(&out.seq).full_calc_on_load(), Doc::of(&journal).full_calc_on_load())
    }

    fn a1(v: Lit) -> GenOp {
        GenOp::Content(Where::Sheet2(0, 0), Value::Lit(v))
    }

    fn style() -> GenOp {
        GenOp::Style(Where::Sheet2(0, 0), StyleK::Font(false))
    }

    fn copy() -> GenOp {
        GenOp::SheetOp(SheetG { kind: 8, which: 127, name: 202 })
    }

    fn delete_col_a() -> GenOp {
        GenOp::Structural(SGen { sheet: 1, row: false, insert: false, at: 0, count: 1 })
    }

    /// #778 (PR #774's CI): a style-only mark on the copied formula `Cp!A1`, then the cell dies.
    #[test]
    fn a_style_a_copy_and_a_column_delete_778() {
        assert_eq!(flags(vec![style(), copy(), delete_col_a()]), (false, false));
    }

    /// M1: a formula written over the Base formula, then the copy: formula-ness unchanged.
    #[test]
    fn a_formula_then_a_copy() {
        assert_eq!(flags(vec![a1(Lit::Formula("1+1")), copy()]), (false, false));
        assert_eq!(flags(vec![a1(Lit::Formula("1+1")), copy(), delete_col_a()]), (false, false));
    }

    /// M1: a formula written on the copy's formula cell (which carries a style mark).
    #[test]
    fn a_style_a_copy_then_a_formula_on_the_copy() {
        assert_eq!(flags(vec![style(), copy(), a1(Lit::Formula("1+1"))]), (false, false));
        assert_eq!(flags(vec![style(), copy(), a1(Lit::Formula("1+1")), delete_col_a()]), (false, false));
    }

    /// No false negative: the copy's inherited formula written over with a number is a
    /// formula-set change on both sides, alive or deleted.
    #[test]
    fn a_number_over_the_copys_formula_still_flags() {
        assert_eq!(flags(vec![a1(Lit::Formula("1+1")), copy(), a1(Lit::Number(1.0))]), (true, true));
        assert_eq!(flags(vec![a1(Lit::Formula("1+1")), copy(), a1(Lit::Number(1.0)), delete_col_a()]), (true, true));
    }

    /// PR #783 round 2 M1: a formula on the empty `Sheet2!B1`, Sheet2 copied to the end (sheet 1
    /// stays the source), then the source cell is no formula again. Net, the copy's `B1` is a
    /// formula the session added: the copy's base is the source cell's base, not its state at the
    /// copy.
    #[test]
    fn a_formula_copied_then_taken_off_the_source() {
        let b1 = |v| GenOp::Content(Where::Sheet2(0, 1), Value::Lit(v));
        let copy_to_end = GenOp::SheetOp(SheetG { kind: 8, which: 127, name: 2 });
        for last in [Lit::Number(3.0), Lit::ClearValue, Lit::RemoveFormula] {
            let ops = vec![b1(Lit::Formula("1+1")), copy_to_end.clone(), b1(last.clone())];
            assert_eq!(flags(ops), (true, true), "{last:?}");
        }
    }

    /// `(sequential flag, Journal flag, Journal output has a calcChain)` of `ops` on the Oracle
    /// fixture, through `finish_live` (`Where` cannot name a third sheet).
    fn flags_of(ops: Vec<OpInput>) -> (bool, bool, bool) {
        let mut p = Pair::new(&oracle_workbook("A1:C5"));
        for op in ops {
            let _ = p.step(op);
        }
        let out = p.finish_live();
        let journal = out.journal.expect("the Journal saves");
        let chain = zip::ZipArchive::new(std::io::Cursor::new(&journal))
            .expect("a zip")
            .by_name("xl/calcChain.xml")
            .is_ok();
        (Doc::of(&out.seq).full_calc_on_load(), Doc::of(&journal).full_calc_on_load(), chain)
    }

    /// PR #783 round 3 M1: the Base formula `Sheet2!A1` made a number, Sheet2 copied to the end
    /// as Cp (no formula at the copy, so the copy keeps calcChain), then a formula on Cp!A1 and
    /// the source cell written (back to a formula, or cleared), in both orders. Cp!A1's base is
    /// the source's (a formula), its state at the copy is not: a sticky formula-set change.
    #[test]
    fn the_source_off_a_formula_at_the_copy_then_formulas_on_both() {
        use crate::lib_journal::op::CellCall;
        let s2 = |call| cell(1, "A1", call);
        let cp = cell(2, "A1", CellCall::Formula("1+1".into()));
        for third in [CellCall::Formula("1+1".into()), CellCall::ClearValue, CellCall::RemoveFormula] {
            for swapped in [false, true] {
                let mut ops = vec![s2(CellCall::Number(3.0)), crate::journal::copy::copy(1, "Cp", 2)];
                if swapped {
                    ops.extend([cp.clone(), s2(third.clone())]);
                } else {
                    ops.extend([s2(third.clone()), cp.clone()]);
                }
                assert_eq!(flags_of(ops), (true, true, false), "{third:?} swapped={swapped}");
            }
        }
    }

    /// Round 3: a Clear, a `RemoveFormula` or a style-only write on the source before the copy,
    /// then a formula or a number on the copy: never a flag the sequential side sets and the
    /// Journal misses.
    #[test]
    fn other_writes_before_the_copy_never_drop_the_flag() {
        use crate::lib_journal::op::CellCall;
        let before = [CellCall::ClearValue, CellCall::RemoveFormula, CellCall::Font(bold())];
        let after = [CellCall::Formula("1+1".into()), CellCall::Number(2.0), CellCall::ClearValue];
        for b in &before {
            for a in &after {
                let ops = vec![cell(1, "A1", b.clone()), crate::journal::copy::copy(1, "Cp", 2), cell(2, "A1", a.clone())];
                let (seq, journal, _) = flags_of(ops);
                assert!(!seq || journal, "{b:?} then {a:?}: the sequential side flags and the Journal does not");
            }
        }
    }

    /// Formula, number, formula on the copy: the sequential flag is sticky, the Journal's net
    /// (it may flag less, oracle 1's direction).
    #[test]
    fn a_round_trip_on_the_copy() {
        let ops = vec![a1(Lit::Formula("1+1")), copy(), a1(Lit::Number(1.0)), a1(Lit::Formula("1+1"))];
        assert_eq!(flags(ops), (true, false));
    }
}

// ADR-0039 N
/// The named styles oracle 1 adds: `Gen0`, `Gen1`, `Gen2` and `GEN0` (the same name under case folding, a refusal
/// once `Gen0` exists).
fn named_spec(k: u8) -> crate::NamedStyleSpec {
    let blank = crate::Font { color: None, family: None, scheme: None, name: String::new(), ..crate::Font::default() };
    let spec = |name: &str| crate::NamedStyleSpec {
        name: name.into(),
        builtin_id: None,
        hidden: false,
        num_format: None,
        font: None,
        fill: None,
        border: None,
        alignment: None,
        protection: None,
    };
    match k % 4 {
        0 => crate::NamedStyleSpec {
            num_format: Some(crate::NumFormat::Code("0.000".into())),
            font: Some(crate::DeclaredFont { font: crate::Font { bold: true, ..blank }, fields: 0 }),
            fill: Some(red()),
            protection: Some(crate::Protection { locked: false, hidden: true }),
            ..spec("Gen0")
        },
        1 => crate::NamedStyleSpec {
            builtin_id: Some(7),
            hidden: true,
            font: Some(crate::DeclaredFont { font: crate::Font { italic: true, ..blank }, fields: crate::DECLARED_FONT_SIZE }),
            border: Some(thin()),
            alignment: Some(crate::Alignment { wrap: true, ..crate::Alignment::default() }),
            ..spec("Gen1")
        },
        2 => crate::NamedStyleSpec { fill: Some(blue()), ..spec("Gen2") },
        _ => spec("GEN0"),
    }
}

/// #939 item 1 (main's minimal failing case): the Base's inline `D2` is rewritten unchanged, a
/// column is inserted before it, then an array is anchored at `D2` over `D2:E2`.
#[test]
fn array_anchor_after_a_column_insert_is_in_the_changed_set() {
    let case = Case {
        fx: Fx::Oracle("A1:C5"),
        ops: vec![
            GenOp::Content(Where::Hot(8), Value::Revert),
            GenOp::Structural(SGen { sheet: 0, row: false, insert: true, at: 0, count: 1 }),
            GenOp::Content(Where::Hot(8), Value::Lit(Lit::Array("X1:X3+1", 0, 1))),
        ],
        fault: None,
    };
    drive_with_mutant(&case, None);
}

/// #939 item 1 (the 20k run's minimal case after the array fix): a group workbook, a move over
/// shared-formula groups, a link barrier.
#[test]
fn group_move_then_link_keeps_the_changed_set_whole() {
    let case = Case {
        fx: Fx::Group,
        ops: vec![
            GenOp::Content(Where::Hot(4), Value::Revert),
            GenOp::Content(Where::Hot(4), Value::Revert),
            GenOp::Groups(vec![(Where::Hot(4), WVal::Number(1.0))]),
            GenOp::Content(Where::Hot(2), Value::Revert),
            GenOp::Content(Where::Hot(4), Value::Revert),
            GenOp::Style(Where::Hot(0), StyleK::Font(false)),
            GenOp::Move(MoveG { sheet: 0, kind: 40, r: 192, c: 183, h: 28, w: 22, dr: -73, dc: -15, translate: false }),
            GenOp::Style(Where::Hot(0), StyleK::Font(false)),
            GenOp::Barrier(BGen::Link { r: 9, kind: 0, text: 1 }),
        ],
        fault: None,
    };
    drive_with_mutant(&case, None);
}

/// #939 item 1 (20k, sensitive fixture): an array over `A1:A2`, then a sheet op.
#[test]
fn array_result_cell_after_a_sheet_op_is_in_the_changed_set() {
    let case = Case {
        fx: Fx::Sensitive,
        ops: vec![
            GenOp::Groups(vec![(Where::Sheet2(1, 0), WVal::Remove)]),
            GenOp::Bait(0),
            GenOp::Content(Where::Hot(0), Value::Revert),
            GenOp::Content(Where::Hot(0), Value::Revert),
            GenOp::Content(Where::Hot(0), Value::Lit(Lit::Number(2.0))),
            GenOp::Content(Where::Hot(0), Value::Lit(Lit::Array("X1:X3+1", 1, 0))),
            GenOp::SheetOp(SheetG { kind: 8, which: 0, name: 183 }),
            GenOp::Content(Where::Hot(0), Value::Revert),
            GenOp::Content(Where::Hot(0), Value::Revert),
        ],
        fault: None,
    };
    drive_with_mutant(&case, None);
}

/// #939 item 1 (20k, oracle fixture): an array at `Sheet2!A1` over `A1:B1` after a move.
#[test]
fn array_on_the_second_sheet_after_a_move_keeps_the_upper_bound() {
    let case = Case {
        fx: Fx::Oracle("A1:C5"),
        ops: vec![
            GenOp::Content(Where::Earlier(0), Value::Revert),
            GenOp::Move(MoveG { sheet: 1, kind: 86, r: 0, c: 1, h: 0, w: 0, dr: 0, dc: -80, translate: false }),
            GenOp::Content(Where::Hot(0), Value::Revert),
            GenOp::Content(Where::Sheet2(0, 0), Value::Lit(Lit::Array("X1:X3+1", 0, 1))),
        ],
        fault: None,
    };
    drive_with_mutant(&case, None);
}

/// #939 item 1 (20k, sensitive fixture): a sheet copied after an array write; the copy's result
/// cell is covered through the copy's anchor.
#[test]
fn array_result_cell_on_a_sheet_copy_is_in_the_changed_set() {
    for name in 140..=144 {
    let case = Case {
        fx: Fx::Sensitive,
        ops: vec![
            GenOp::TwoHalf(Where::Earlier(0), 0),
            GenOp::Content(Where::Earlier(0), Value::Revert),
            GenOp::SharedBait,
            GenOp::Content(Where::Earlier(2), Value::Revert),
            GenOp::Write(vec![(Where::Hot(0), WVal::Number(1.0)), (Where::Earlier(19), WVal::Number(1.0)), (Where::Hot(0), WVal::Number(1.0))], true),
            GenOp::Style(Where::Earlier(4), StyleK::DeclaredFont(false)),
            GenOp::Content(Where::Hot(0), Value::Revert),
            GenOp::Content(Where::Hot(0), Value::Revert),
            GenOp::Content(Where::Hot(0), Value::Revert),
            GenOp::Style(Where::Hot(0), StyleK::Font(false)),
            GenOp::Content(Where::Hot(0), Value::Revert),
            GenOp::Block { kind: 0, write: false },
            GenOp::Content(Where::Earlier(17), Value::Lit(Lit::Array("X1:X3+1", 0, 1))),
            GenOp::SheetOp(SheetG { kind: 8, which: 50, name }),
        ],
        fault: None,
    };
    drive_with_mutant(&case, None);
    }
}

/// PR #943 M1: the copy lands before, at and after the source sheet (`name` is the position mod n+1).
#[test]
fn array_result_cell_on_a_copy_at_every_position() {
    for name in [0u8, 1, 2, 140, 141, 144] {
        for which in [0u8, 1] {
            let case = Case {
                fx: Fx::Oracle("A1:C5"),
                ops: vec![
                    GenOp::Content(Where::Hot(8), Value::Lit(Lit::Array("X1:X3+1", 0, 1))),
                    GenOp::SheetOp(SheetG { kind: 8, which, name }),
                ],
                fault: None,
            };
            drive_with_mutant(&case, None);
        }
    }
}

/// #944: the Journal's copy `dimension` reaches the array's corner, as the sequential copy's does,
/// for a copy before, at and after the source sheet.
#[test]
fn the_copy_dimension_reaches_the_array_corner() {
    use crate::journal::fixtures::oracle_workbook;
    for (cell, rows, cols) in [("D2", 0, 1), ("F3", 1, 1), ("E6", 0, 1)] {
        for position in 0..=2 {
            let mut p = Pair::new(&oracle_workbook("A1:C5"));
            p.step(c1(cell, CellCall::ArrayFormula { text: "X1:X3+1".into(), rows, cols })).unwrap();
            let copy = crate::lib_journal::op::SheetCall::Copy { source: 0, new_name: "Cb".into(), position };
            p.step(OpInput::ts_new(0, OpKind::Sheet(copy))).unwrap();
            let seq = p.seq.to_bytes().unwrap();
            let journal = journal_save(&mut p.j);
            let dim = |bytes: &[u8]| Doc::of_model(bytes, &p.model).dimension(position);
            assert_eq!(dim(&journal), dim(&seq), "{cell} copy at {position}");
            p.finish_live();
        }
    }
}

/// #944 (seed 463f1b04): a copy made after a structural op on its source.
#[test]
fn a_copy_after_a_structural_op_keeps_the_upper_bound() {
    let case = Case {
        fx: Fx::Oracle("A1:C5"),
        ops: vec![
            GenOp::TwoHalf(Where::Grid(5, 4), 0),
            GenOp::Move(MoveG { sheet: 0, kind: 88, r: 20, c: 48, h: 83, w: 1, dr: 46, dc: 1, translate: false }),
            GenOp::Structural(SGen { sheet: 0, row: true, insert: false, at: 6, count: 1 }),
            GenOp::SheetOp(SheetG { kind: 48, which: 14, name: 0 }),
        ],
        fault: None,
    };
    drive_with_mutant(&case, None);
}

/// #944 m1 (PR #967 round 2): a copy's upper bound starts from the source's extent at the copy; the
/// minimal case the "ignore the recorded extent" mutant fails on (the seed 282a563b class).
#[test]
fn a_copy_of_a_moved_and_shrunk_sheet_is_bounded_by_the_source_extent() {
    let case = Case {
        fx: Fx::Oracle("A1:C5"),
        ops: vec![
            GenOp::SheetOp(SheetG { kind: 248, which: 1, name: 2 }),
            GenOp::Content(Where::Copy(2, 0, 0), Value::Lit(Lit::Formula("1+1"))),
            GenOp::Move(MoveG { sheet: 0, kind: 88, r: 45, c: 10, h: 0, w: 0, dr: 23, dc: 42, translate: false }),
            GenOp::Structural(SGen { sheet: 0, row: true, insert: false, at: 1, count: 3 }),
            GenOp::SheetOp(SheetG { kind: 8, which: 141, name: 0 }),
        ],
        fault: None,
    };
    drive_with_mutant(&case, None);
}
