//! Oracle 1's validity predicates (ADR-0024 "Test oracles" 1 (iv)): pure
//! functions over a Base's bytes, one side's output bytes and that side's
//! record. They are what justifies P's exclusions (the `sst`, style tables,
//! metadata part, `dimension`, calcChain and the cached values).
//!
//! The sequential side is held to the "both" rows; the Journal side is held to
//! those and to the "Journal side only" ones ([`Who`]).
//!
//! Cells are aligned **by Base id** (J2h): a [`Cell`] is `(sheet, id)`, where
//! the id of a Base cell is its Base position and a cell in an output is
//! mapped to its id through the test-side [`Model`] (`Doc::of_model`). Until
//! the Journal has structural ops the model is the identity, so positions and
//! ids coincide. The structural clauses (the structural direction, the probe)
//! are exercised by hand-built records in `structural.rs`.

use std::collections::{BTreeMap, BTreeSet};

use ooxml_core::{Package, QName, RawNode};

use crate::census::SheetKind;
use crate::formula::lexer::{Prefix, TokKind, lex};
use crate::formula::precedents::fold;
use crate::lib_journal::project::{BaseCell, Val, base_cells};
use super::model::{FRESH, Model};
use crate::lib_journal::state::{Tree, tree};
use crate::reference::{CellIndex, CellRange};
use crate::workbook::{REL_CALC_CHAIN, REL_METADATA, REL_SHARED_STRINGS, Workbook};

/// `(sheet index, cell id)`: the id's row and column are the Base position
/// of the lines the cell sat on (see `model.rs`), so a Base cell's id is its
/// Base position.
pub(crate) type Cell = (usize, CellIndex);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Who {
    Sequential,
    Journal,
}

/// What a side did, as the predicates need it.
#[derive(Clone, Debug)]
pub(crate) struct SideRecord {
    pub(crate) side: Who,
    /// Sequential: every cell the plan of a call it ran targets (its written
    /// cells; a cell a conditional op skips is not one). Journal: every cell a
    /// keyed or barrier op of the log targeted.
    pub(crate) targets: BTreeSet<Cell>,
    /// Observed Journal barrier writes for the dimension predicate.
    pub(super) dimension_barrier_cells: BTreeSet<Cell>,
    /// Lower and upper bounds on independently observed carries for C5.
    pub(super) dimension_carries: DimensionCarries,
    /// The cells a content write targeted (not a style-only write, not a
    /// hand-off's new master; the Journal: of applied ops): the "cell the
    /// side wrote" of the `fullCalcOnLoad` rule.
    pub(crate) content_written: BTreeSet<Cell>,
    /// Sequential: some call had a dependent it did not write, cached or not
    /// (decided per call before the call ran). The Journal side reads the net
    /// strips from the bytes instead.
    pub(crate) unwritten_strip: bool,
    /// The cells a style call that found the workbook style-sensitive
    /// changed (one that leaves the cell's state as it is changes nothing, on
    /// either side): recorded on the sequential side, shared with the Journal.
    pub(crate) style_targets: BTreeSet<Cell>,
    /// Journal only: its changed set (§4.4).
    pub(crate) changed: BTreeSet<Cell>,
    /// Sequential: some call changed the formula-cell set when it ran, even if
    /// a later call put it back (ADR-0003 §3.3 item 2). The Journal side's is
    /// the net change, read from the bytes.
    pub(crate) formula_set_changed: bool,
    /// The side's log or calls hold a `set_dynamic_formula`.
    pub(crate) dynamic_formula: bool,
    /// ADR-0039 A-write, Journal side: the anchors an applied array write of the log targeted.
    pub(crate) array_anchors: BTreeSet<Cell>,
    /// Journal side: the anchors a sheet copy took from its source's array writes (#939). They
    /// exempt the result cells from the changed set. The copy's `dimension` is not asked to reach
    /// the array's corner: a known product difference, the Journal's copy misses it where the
    /// sequential one has it (#944; `the_copy_dimension_reaches_the_array_corner`).
    pub(crate) copy_array_anchors: BTreeSet<Cell>,
    /// A structural op ran (none in J1).
    pub(crate) structural_ops: bool,
    /// Journal side: a `move_range` is in the log. A shared-formula group member whose formula
    /// text changed through its master's rewrite is not in the changed set (its XML bytes are
    /// unchanged; the master is, ADR-0041 Delivery 3), so the formula text of a cell no call
    /// wrote is not compared. Everything else still is; `journal::move_range` guards the
    /// rewritten cells' marks (#939, PR #943 m1).
    pub(crate) moved_ranges: bool,
    /// Journal side: the sheets a structural op moved cells of (the upper bound of the
    /// `dimension` is not checked on them; PR #513 round 1 m3).
    pub(crate) structural_sheets: BTreeSet<usize>,
    /// The sheets an accepted sheet op (add, delete, rename, move) affected: the formula-text
    /// and dimension clauses are loosened for them only (PR #270 round 1 m3).
    pub(crate) loosened_sheets: BTreeSet<usize>,
    /// J2: cells a structural op's ADR strips (by id), the structural direction.
    pub(crate) structural_strips: BTreeSet<Cell>,
    /// J2: a structural op met its ADR's calcChain condition.
    pub(crate) structural_calc_chain: bool,
    /// J2: a structural op met its ADR's `fullCalcOnLoad` condition.
    pub(crate) structural_full_calc: bool,
    /// Journal only: the cells the **probe** (the Base with only the log's
    /// structural ops applied, in order) saw stripped, by id (round 9, M1).
    pub(crate) probe_strips: BTreeSet<Cell>,
    /// Journal only: a cell a structural op killed held a formula-ness
    /// different from the Base's (R3, `adr_dead_mark_drops_fx`).
    pub(crate) dead_formula_changed: bool,
    /// Journal only: the cells whose carried mark has a content mark (§4.4: a
    /// structural op closed a snapshot while the content differed; R3 seeds
    /// them though a later write put them back).
    pub(crate) carried_content: BTreeSet<Cell>,
    /// Journal only: the probe refused a structural op, so the probe clause
    /// is skipped for the case (and counted by the harness).
    pub(crate) probe_refused: bool,
}

impl SideRecord {
    /// A structural op the sequential side ran. `strips`, `removes_calc_chain`
    /// and `needs_full_calc` are the white-box record of the op itself
    /// (`Workbook::take_structural_calc()`: ADR-0018 §3.7, ADR-0009 §12), with
    /// the strips already mapped to ids by the vectors from before the op. It
    /// lists a cell whose `<v>` was already gone too (round 1, M2), which a
    /// diff of the outputs cannot see. `before` and `after` (keyed by id,
    /// `after` under the new vectors) give the formula-set change and are a
    /// cross-check: every cell the diff saw stripped is in `strips`.
    pub(crate) fn note_structural(
        &mut self,
        before: &Doc,
        after: &Doc,
        strips_by_id: BTreeSet<Cell>,
        removes_calc_chain: bool,
        needs_full_calc: bool,
    ) {
        let seen = strips(before, after);
        assert!(
            seen.is_subset(&strips_by_id),
            "the op stripped {:?} that its record does not list",
            seen.difference(&strips_by_id).collect::<Vec<_>>()
        );
        self.structural_ops = true;
        self.structural_strips.extend(strips_by_id);
        self.structural_calc_chain |= removes_calc_chain;
        self.structural_full_calc |= needs_full_calc;
    }

    pub(crate) fn new(side: Who) -> SideRecord {
        SideRecord {
            side,
            targets: BTreeSet::new(),
            dimension_barrier_cells: BTreeSet::new(),
            dimension_carries: DimensionCarries::default(),
            content_written: BTreeSet::new(),
            style_targets: BTreeSet::new(),
            unwritten_strip: false,
            changed: BTreeSet::new(),
            formula_set_changed: false,
            dynamic_formula: false,
            array_anchors: BTreeSet::new(),
            structural_ops: false,
            moved_ranges: false,
            copy_array_anchors: BTreeSet::new(),
            structural_sheets: BTreeSet::new(),
            loosened_sheets: BTreeSet::new(),
            structural_strips: BTreeSet::new(),
            structural_calc_chain: false,
            structural_full_calc: false,
            probe_strips: BTreeSet::new(),
            carried_content: BTreeSet::new(),
            dead_formula_changed: false,
            probe_refused: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Reading an output
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
struct RawCell {
    s: Option<u32>,
    t: Option<String>,
    cm: Option<u32>,
    vm: Option<u32>,
    has_f: bool,
    v: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct RawSheet {
    name: String,
    /// The `dimension` element's `ref`, and the element as a tree.
    dim_ref: Option<String>,
    dim_tree: Option<Tree>,
    cells: BTreeMap<CellIndex, RawCell>,
    /// Array and data-table `ref` ranges.
    result_ranges: Vec<(CellIndex, CellIndex)>,
    row_s: Vec<u32>,
    col_style: Vec<u32>,
    /// 1-based row -> `s`, for a row with `customFormat`.
    row_default: BTreeMap<u32, u32>,
    /// 1-based `(min, max, style)` of each `col`.
    col_default: Vec<(u32, u32, u32)>,
    dxf_ids: Vec<u32>,
}

/// A parsed output.
pub(crate) struct Doc {
    bytes: Vec<u8>,
    sheets: BTreeMap<usize, RawSheet>,
    content: BTreeMap<Cell, BaseCell>,
    epoch_cells: BTreeMap<Cell, Tree>,
    /// The sheets' names by index (J2e: a rename rewrites formula text, not content).
    names: Vec<String>,
    sheet_ids: Vec<Option<u32>>,
    sst_items: Option<usize>,
    sst_count: Option<u64>,
    sst_unique: Option<u64>,
    has_styles: bool,
    cell_xfs: usize,
    /// `(numFmtId, fontId, fillId, borderId)` of each `cellXfs/xf`.
    xfs: Vec<(u32, u32, u32, u32)>,
    /// ADR-0039 N: the `cellStyleXfs` entries' ids, which are roots of R4.
    csx_xfs: Vec<(u32, u32, u32, u32)>,
    fonts: usize,
    fills: usize,
    borders: usize,
    dxfs: usize,
    /// Custom `numFmts` ids and every `numFmtId` read outside `numFmts`.
    num_fmts: BTreeSet<u32>,
    num_fmt_refs: BTreeSet<u32>,
    /// `dxfId`-like attributes of table parts.
    table_dxf_ids: Vec<u32>,
    has_metadata: bool,
    cell_meta: usize,
    value_meta: usize,
    pub(crate) calc_chain: Option<Vec<u8>>,
    full_calc: bool,
    manual: bool,
    /// Position -> id and id -> position for the cells present (J2h). Empty
    /// when the model is the identity.
    fwd: BTreeMap<Cell, Cell>,
    back: BTreeMap<Cell, Cell>,
    /// The vectors the ids come from (`None`: the identity).
    model: Option<Model>,
    /// A Base's copies (ADR-0031 C1, [`Doc::with_copies`]): sheets keyed by the copy's id,
    /// read by the cell-level clauses only (not by the workbook-level counts).
    virtual_sheets: BTreeSet<usize>,
}

fn local<'a>(n: &'a RawNode, name: &str) -> Option<&'a RawNode> {
    n.elements().find(|e| e.name().local() == name)
}

fn attr<'a>(n: &'a RawNode, name: &'static str) -> Option<&'a str> {
    n.attr(QName::new("", name))
}

fn num<T: std::str::FromStr>(n: &RawNode, name: &'static str) -> Option<T> {
    attr(n, name).and_then(|v| v.trim().parse().ok())
}

fn related(pkg: &Package, wb: &Workbook, ty: &str) -> Option<String> {
    let rels = pkg.relationships(wb.workbook_part()).ok()?;
    rels.by_type(ty)
        .next()
        .and_then(|r| rels.resolve(r))
        .filter(|p| pkg.contains(p))
}

const REL_STYLES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";

fn walk(n: &RawNode, f: &mut dyn FnMut(&RawNode)) {
    f(n);
    for e in n.elements() {
        walk(e, f);
    }
}

fn truthy(v: Option<&str>) -> bool {
    matches!(v.map(str::trim), Some("1" | "true"))
}

impl Doc {
    pub(crate) fn of(bytes: &[u8]) -> Doc {
        Doc::of_model(bytes, &Model::identity())
    }

    /// The output's cells keyed by their id under `model` (the vectors after
    /// the structural ops the output went through).
    pub(crate) fn of_model(bytes: &[u8], model: &Model) -> Doc {
        Self::read(bytes, model, &BTreeSet::new())
    }

    fn read(bytes: &[u8], model: &Model, epoch_targets: &BTreeSet<Cell>) -> Doc {
        let mut pkg = Package::from_bytes(bytes.to_vec()).expect("package");
        let wb = Workbook::from_bytes(bytes.to_vec()).expect("workbook");
        let mut d = Doc {
            bytes: bytes.to_vec(),
            sheets: BTreeMap::new(),
            // an output with a dangling `s` or `t="s"` index (what the
            // index predicates exist to catch) cannot be resolved: no content
            content: std::panic::catch_unwind(|| base_cells(bytes))
                .unwrap_or_default()
                .into_iter()
                .map(|c| ((c.ts_sheet(), c.ts_at()), c))
                .collect(),
            epoch_cells: BTreeMap::new(),
            names: wb.sheet_names().map(str::to_owned).collect(),
            sheet_ids: wb.ts_sheets().iter().map(|sheet| sheet.ts_sheet_id()).collect(),
            sst_items: None,
            sst_count: None,
            sst_unique: None,
            has_styles: false,
            cell_xfs: 0,
            xfs: Vec::new(),
            csx_xfs: Vec::new(),
            fonts: 0,
            fills: 0,
            borders: 0,
            dxfs: 0,
            num_fmts: BTreeSet::new(),
            num_fmt_refs: BTreeSet::new(),
            table_dxf_ids: Vec::new(),
            has_metadata: false,
            cell_meta: 0,
            value_meta: 0,
            calc_chain: None,
            full_calc: false,
            manual: false,
            fwd: BTreeMap::new(),
            back: BTreeMap::new(),
            model: None,
            virtual_sheets: BTreeSet::new(),
        };
        // workbook.xml: calcPr
        let root = pkg
            .xml_part(wb.workbook_part())
            .expect("workbook")
            .root()
            .clone();
        if let Some(c) = local(&root, "calcPr") {
            d.full_calc = truthy(attr(c, "fullCalcOnLoad"));
            d.manual = attr(c, "calcMode") == Some("manual");
        }
        // shared strings
        if let Some(p) = related(&pkg, &wb, REL_SHARED_STRINGS) {
            let root = pkg.xml_part(&p).expect("sst").root().clone();
            d.sst_items = Some(root.elements().filter(|e| e.name().local() == "si").count());
            d.sst_count = num(&root, "count");
            d.sst_unique = num(&root, "uniqueCount");
        }
        // styles
        if let Some(p) = related(&pkg, &wb, REL_STYLES) {
            d.has_styles = true;
            let root = pkg.xml_part(&p).expect("styles").root().clone();
            let count = |name: &str| local(&root, name).map_or(0, |n| n.elements().count());
            d.fonts = count("fonts");
            d.fills = count("fills");
            d.borders = count("borders");
            d.dxfs = count("dxfs");
            if let Some(x) = local(&root, "cellXfs") {
                for xf in x.elements() {
                    d.xfs.push((
                        num(xf, "numFmtId").unwrap_or(0),
                        num(xf, "fontId").unwrap_or(0),
                        num(xf, "fillId").unwrap_or(0),
                        num(xf, "borderId").unwrap_or(0),
                    ));
                }
                d.cell_xfs = d.xfs.len();
            }
            if let Some(x) = local(&root, "cellStyleXfs") {
                for xf in x.elements() {
                    d.csx_xfs.push((num(xf, "numFmtId").unwrap_or(0), num(xf, "fontId").unwrap_or(0), num(xf, "fillId").unwrap_or(0), num(xf, "borderId").unwrap_or(0)));
                }
            }
            if let Some(n) = local(&root, "numFmts") {
                d.num_fmts = n.elements().filter_map(|e| num(e, "numFmtId")).collect();
            }
            for e in root.elements().filter(|e| e.name().local() != "numFmts") {
                walk(e, &mut |n| {
                    if let Some(id) = num(n, "numFmtId") {
                        d.num_fmt_refs.insert(id);
                    }
                });
            }
        }
        // metadata
        if let Some(p) = related(&pkg, &wb, REL_METADATA) {
            d.has_metadata = true;
            let root = pkg.xml_part(&p).expect("metadata").root().clone();
            let bks = |name: &str| {
                local(&root, name).map_or(0, |n| {
                    n.elements().filter(|e| e.name().local() == "bk").count()
                })
            };
            d.cell_meta = bks("cellMetadata");
            d.value_meta = bks("valueMetadata");
        }
        // calcChain
        if let Some(p) = related(&pkg, &wb, REL_CALC_CHAIN) {
            d.calc_chain = Some(pkg.read_part(&p).expect("calcChain").to_vec());
        }
        // table parts
        let names: Vec<String> = pkg.part_names().map(str::to_owned).collect();
        for n in names
            .iter()
            .filter(|n| n.starts_with("xl/tables/") && n.ends_with(".xml"))
        {
            let root = pkg.xml_part(n).expect("table").root().clone();
            walk(&root, &mut |e| {
                for a in e.attrs() {
                    if a.name().local().to_ascii_lowercase().ends_with("dxfid")
                        && let Ok(i) = a.value().trim().parse()
                    {
                        d.table_dxf_ids.push(i);
                    }
                }
            });
        }
        // worksheets
        for (i, s) in wb.ts_sheets().iter().enumerate() {
            if s.ts_kind() != SheetKind::Worksheet {
                continue;
            }
            let Some(part) = s.ts_part().clone() else { continue };
            let root = pkg.xml_part(&part).expect("worksheet").root().clone();
            let mut sh = RawSheet {
                name: s.ts_name().clone(),
                ..RawSheet::default()
            };
            if let Some(dim) = local(&root, "dimension") {
                sh.dim_ref = attr(dim, "ref").map(str::to_owned);
                sh.dim_tree = Some(tree(dim));
            }
            if let Some(cols) = local(&root, "cols") {
                sh.col_style = cols.elements().filter_map(|c| num(c, "style")).collect();
                sh.col_default = cols
                    .elements()
                    .filter_map(|c| Some((num(c, "min")?, num(c, "max")?, num(c, "style")?)))
                    .collect();
            }
            walk(&root, &mut |n| {
                if let Some(id) = num(n, "dxfId") {
                    sh.dxf_ids.push(id);
                }
            });
            if let Some(sd) = local(&root, "sheetData") {
                for row in sd.elements() {
                    sh.row_s.extend(num::<u32>(row, "s"));
                    if let (Some(r), Some(s)) = (num::<u32>(row, "r"), num::<u32>(row, "s"))
                        && truthy(attr(row, "customFormat"))
                    {
                        sh.row_default.insert(r, s);
                    }
                    for c in row.elements() {
                        let Some(at) = attr(c, "r").and_then(|r| CellIndex::parse(r).ok()) else {
                            continue;
                        };
                        let f = local(c, "f");
                        if !epoch_targets.is_empty() {
                            let id = model.id_of((i, at));
                            if epoch_targets.contains(&id) {
                                d.epoch_cells.insert(id, cell_state_tree(c, f.is_some()));
                            }
                        }
                        if let Some(f) = f
                            && matches!(attr(f, "t"), Some("array" | "dataTable"))
                            && let Some(r) = attr(f, "ref")
                        {
                            let (a, b) = r.split_once(':').unwrap_or((r, r));
                            if let (Ok(a), Ok(b)) = (CellIndex::parse(a), CellIndex::parse(b)) {
                                sh.result_ranges.push((a, b));
                            }
                        }
                        sh.cells.insert(
                            at,
                            RawCell {
                                s: num(c, "s"),
                                t: attr(c, "t").map(str::to_owned),
                                cm: num(c, "cm"),
                                vm: num(c, "vm"),
                                has_f: f.is_some(),
                                v: local(c, "v").map(|v| v.text().into_owned()),
                            },
                        );
                    }
                }
            }
            d.sheets.insert(i, sh);
        }
        if !model.is_identity() {
            let present: BTreeSet<Cell> = d
                .content
                .keys()
                .copied()
                .chain(
                    d.sheets
                        .iter()
                        .flat_map(|(i, s)| s.cells.keys().map(move |at| (*i, *at))),
                )
                .collect();
            for pos in present {
                let id = model.id_of(pos);
                d.fwd.insert(pos, id);
                d.back.insert(id, pos);
            }
            d.model = Some(model.clone());
            d.content = std::mem::take(&mut d.content)
                .into_iter()
                .map(|(pos, c)| (d.fwd[&pos], c))
                .collect();
        }
        d
    }

    /// The id of the cell at a position of this output.
    fn id(&self, pos: Cell) -> Cell {
        match (self.fwd.get(&pos), &self.model) {
            (Some(id), _) => *id,
            (None, Some(m)) => m.id_of(pos),
            (None, None) => pos,
        }
    }

    /// The position of a cell id in this output (`None`: no such cell here).
    fn pos(&self, id: Cell) -> Option<Cell> {
        match &self.model {
            // a Base line's id is its position; any other id is not one (but a copy's cell
            // in a Base with copies, `with_copies`)
            None => self.back.get(&id).copied().or((id.1.row < FRESH && id.1.col < FRESH).then_some(id)),
            Some(m) => self.back.get(&id).copied().or_else(|| m.pos_of(id)),
        }
    }

    pub(crate) fn cache_of(&self, c: Cell) -> Option<(Option<String>, String)> {
        self.caches().remove(&c)
    }

    /// The id the model maps `position` to: a Base sheet's Base id across every sheet op
    /// (an added sheet's and a copy's are their own, PR #661 round 1 m1).
    fn stable_sheet(&self, position: usize) -> usize {
        self.model.as_ref().map_or(position, |m| m.sheet_id(position))
    }

    fn sheet_position(&self, id: usize) -> usize {
        self.model.as_ref().map_or(id, |m| m.sheet_position(id))
    }

    /// Dimension of a sheet by its current position.
    pub(crate) fn dimension(&self, sheet: usize) -> Option<String> {
        self.sheets.get(&sheet).and_then(|s| s.dim_ref.clone())
    }

    pub(crate) fn full_calc_on_load(&self) -> bool {
        self.full_calc
    }

    fn sheet_by_name(&self, name: &str) -> Option<usize> {
        self.sheets
            .iter()
            .find(|(_, s)| s.name == name)
            .map(|(i, _)| *i)
    }

    fn raw(&self, c: Cell) -> Option<&RawCell> {
        let (sheet, at) = self.pos(c)?;
        self.sheets.get(&sheet).and_then(|s| s.cells.get(&at))
    }

    /// Does the cell hold a cached value: an `f` cell or an array / data-table
    /// result cell?
    fn is_cache_cell(&self, c: Cell) -> bool {
        let Some((sheet, at)) = self.pos(c) else {
            return false;
        };
        let Some(s) = self.sheets.get(&sheet) else {
            return false;
        };
        s.cells.get(&at).is_some_and(|x| x.has_f)
            || s.result_ranges.iter().any(|(a, b)| {
                (a.row..=b.row).contains(&at.row) && (a.col..=b.col).contains(&at.col)
            })
    }

    fn all_cells(&self) -> impl Iterator<Item = (Cell, &RawCell)> {
        self.cells_in(false)
    }

    /// The cells, with a Base's copies (`with_copies`) when `copies`.
    fn cells_in(&self, copies: bool) -> impl Iterator<Item = (Cell, &RawCell)> {
        self.sheets
            .iter()
            .filter(move |(i, _)| copies || !self.virtual_sheets.contains(i))
            .flat_map(move |(i, s)| s.cells.iter().map(move |(at, c)| (self.id((*i, *at)), c)))
    }

    /// The Base with the copies a case made (ADR-0031 C1): a copy's cells have no Base, so they
    /// are taken, by the copy's ids, from `probe` (the Base with only the case's structural and
    /// sheet ops applied sequentially, `model`'s ids): what the copy holds when no cell write
    /// ran. The cache and dimension clauses read them like Base cells.
    pub(crate) fn with_copies(mut self, probe: &Doc, model: &Model) -> Doc {
        for (&position, sh) in &probe.sheets {
            let id = model.sheet_id(position);
            if !super::model::is_copy(id) {
                continue;
            }
            self.virtual_sheets.insert(id);
            self.sheets.insert(id, sh.clone());
            for &at in sh.cells.keys() {
                let cid = probe.id((position, at));
                self.fwd.insert((id, at), cid);
                self.back.insert(cid, (id, at));
            }
            // formula text in the Base's sheet names, as `content_differs` reads an output's
            let cells: Vec<(Cell, BaseCell)> = probe
                .content
                .iter()
                .filter(|(c, _)| c.0 == id)
                .map(|(c, x)| {
                    let mut x = x.clone();
                    *x.ts_formula_mut() = probe.unrenamed(x.ts_formula().as_deref(), &self);
                    (*c, x)
                })
                .collect();
            self.content.extend(cells);
        }
        self
    }

    /// The cells holding a formula. A Base's copies are left out: a copy that kept calcChain
    /// changed the set it lists (`p_calc_chain`, PR #816 M1).
    pub(crate) fn formula_set(&self) -> BTreeSet<Cell> {
        self.formula_cells(false)
    }

    /// The cells holding a formula, with a Base's copies (`with_copies`) when `copies`.
    pub(crate) fn formula_cells(&self, copies: bool) -> BTreeSet<Cell> {
        self.cells_in(copies)
            .filter(|(_, c)| c.has_f)
            .map(|(k, _)| k)
            .collect()
    }

    fn shared_string_cells(&self) -> usize {
        self.all_cells()
            .filter(|(_, c)| c.t.as_deref() == Some("s"))
            .count()
    }

    /// Cached cells that hold a `<v>`.
    pub(crate) fn caches(&self) -> BTreeMap<Cell, (Option<String>, String)> {
        self.cells_in(true)
            .filter(|(k, _)| self.is_cache_cell(*k))
            .filter_map(|(k, c)| c.v.clone().map(|v| (k, (c.t.clone(), v))))
            .collect()
    }

    /// R3's style-only change (C3b (d)): a style call that found the workbook
    /// style-sensitive (`rec.style_targets`) targeted the cell, and the cell
    /// differs from the Base's: its resolved style differs, or the Base lacks
    /// it and the output has it (existence is a difference, §4.4, so
    /// `StyleIndex(0)` and `StyleIndex(1)` on a missing cell in a styled row
    /// both count). The raw `s` of a created cell is not read. `self` is the
    /// output.
    fn style_seed(&self, base: &Doc, c: Cell, rec: &SideRecord) -> bool {
        rec.style_targets.contains(&c)
            && match (base.content.get(&c), self.content.get(&c)) {
                (Some(a), Some(b)) => a.ts_style() != b.ts_style(),
                (None, _) => self.raw(c).is_some(),
                (Some(_), None) => true,
            }
    }

    /// Does the cell's content differ from `other`'s (value, formula text;
    /// the resolved style when `style`)? A missing cell and an empty one
    /// without a formula are the same content.
    pub(crate) fn content_differs(&self, other: &Doc, c: Cell, style: bool) -> bool {
        self.content_differs_in(other, c, style, true)
    }

    /// A formula of this output with the sheet names it holds put back to `other`'s
    /// (a rename rewrites the text of every reference to the same Base sheet).
    pub(super) fn unrenamed(&self, f: Option<&str>, other: &Doc) -> Option<String> {
        let quote = |n: &str| -> String {
            if n.chars().all(|c| c.is_alphanumeric() || c == '_') { n.to_owned() } else { format!("'{}'", n.replace('\'', "''")) }
        };
        // by token: a name is replaced where a sheet prefix starts (not inside a
        // longer name such as `xName!`, not inside a string literal)
        let mut pairs: Vec<(String, String)> = Vec::new();
        for (position, mine) in self.names.iter().enumerate() {
            let stable = self.stable_sheet(position);
            if let Some(theirs) = other.names.get(other.sheet_position(stable))
                && mine != theirs
            {
                pairs.push((format!("{}!", quote(mine)), format!("{}!", quote(theirs))));
            }
        }
        let text = f?;
        let mut out = String::with_capacity(text.len());
        let (mut in_string, mut prev) = (false, None::<char>);
        let mut i = 0;
        while i < text.len() {
            let c = text[i..].chars().next().expect("in range");
            if c == '"' {
                in_string = !in_string;
            }
            let boundary = prev.is_none_or(|p| !(p.is_alphanumeric() || matches!(p, '_' | '.' | '\'' | '!')));
            if let Some((mine, theirs)) = (!in_string && boundary).then(|| pairs.iter().find(|(m, _)| text[i..].starts_with(m.as_str()))).flatten() {
                out.push_str(theirs);
                prev = Some('!');
                i += mine.len();
                continue;
            }
            out.push(c);
            prev = Some(c);
            i += c.len_utf8();
        }
        Some(out)
    }

    /// A formula can reuse its original spelling after a rename without
    /// referring to the same sheet. The old name still resolves in the Base,
    /// but in the output it may be missing or name a newly added sheet.
    fn refers_to_retired_sheet(&self, formula: Option<&str>, base: &Doc) -> bool {
        if self.names == base.names && self.sheet_ids == base.sheet_ids {
            return false;
        }
        let retired = |name: &str| {
            let name = fold(name);
            if !base.names.iter().any(|n| fold(n) == name) {
                return false;
            }
            match self.names.iter().position(|n| fold(n) == name) {
                None => true,
                Some(index) => self.sheet_ids[index].is_some()
                    && !base.sheet_ids.contains(&self.sheet_ids[index]),
            }
        };
        formula.and_then(|text| lex(text).ok()).is_some_and(|tokens| {
            tokens.iter().any(|token| {
                let prefix = match &token.ts_kind() {
                    TokKind::Ref(r) => r.ts_prefix(),
                    TokKind::Name { prefix, .. } => prefix,
                    _ => return false,
                };
                match prefix {
                    Prefix::Sheet(name) => retired(name),
                    Prefix::Sheets(first, last) => retired(first) || retired(last),
                    _ => false,
                }
            })
        })
    }

    /// [`Doc::content_differs`], with the formula text compared or not (a
    /// structural op rewrites it without a write).
    fn content_differs_in(&self, other: &Doc, c: Cell, style: bool, formula: bool) -> bool {
        let empty = |x: &BaseCell| *x.ts_value() == Val::Empty && x.ts_formula().is_none() && x.ts_raw().is_none();
        match (self.content.get(&c), other.content.get(&c)) {
            (None, None) => false,
            (Some(a), Some(b)) => {
                a.ts_value() != b.ts_value()
                    || a.ts_raw() != b.ts_raw()
                    || (formula
                        && (self.unrenamed(a.ts_formula().as_deref(), other) != b.ts_formula().as_deref().map(str::to_owned)
                            || a.ts_formula_shape() != b.ts_formula_shape()
                            || self.refers_to_retired_sheet(a.ts_formula().as_deref(), other)))
                    || (style && a.ts_style() != b.ts_style())
            }
            (Some(x), None) | (None, Some(x)) => !empty(x),
        }
    }
}

// ---------------------------------------------------------------------------
// The predicates. Each returns the failure as text.
// ---------------------------------------------------------------------------

type Res = Result<(), String>;

thread_local! {
    /// Clauses a Base that itself fails them is excused from (per clause).
    static WAIVED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// One clause of a predicate: skipped when waived, its failure tagged.
fn clause(tag: &str, f: impl FnOnce() -> Res) -> Res {
    if WAIVED.with(|w| w.borrow().iter().any(|t| t == tag)) {
        return Ok(());
    }
    f().map_err(|e| format!("[{tag}] {e}"))
}

/// `sst`: `@uniqueCount` = item count; every index in range; Journal side:
/// `@count` as R4 states it (review round 7, m2; round 8, n2).
pub(crate) fn p_sst(base: &Doc, out: &Doc, rec: &SideRecord) -> Res {
    let items = out.sst_items.unwrap_or(0);
    clause("sst/unique", || {
        if let (Some(u), Some(_)) = (out.sst_unique, out.sst_items)
            && u as usize != items
        {
            return Err(format!("sst: uniqueCount {u} != {items} items"));
        }
        Ok(())
    })?;
    clause("sst/index", || {
        for ((sheet, at), c) in out.all_cells() {
            if c.t.as_deref() == Some("s") {
                let i: usize =
                    c.v.as_deref()
                        .and_then(|v| v.trim().parse().ok())
                        .ok_or_else(|| {
                            format!("sst: sheet {sheet} {at}: a t=\"s\" cell without an index")
                        })?;
                if i >= items {
                    return Err(format!(
                        "sst: sheet {sheet} {at}: index {i} >= {items} items"
                    ));
                }
            }
        }
        Ok(())
    })?;
    if rec.side == Who::Journal {
        clause("sst/count", || {
            let (nb, no) = (
                base.shared_string_cells() as i64,
                out.shared_string_cells() as i64,
            );
            match (base.sst_items, base.sst_count) {
                // the Base has a part with `count`: the count follows the cells
                (Some(_), Some(bc)) => {
                    let want = bc as i64 + (no - nb);
                    if out.sst_count.map(|c| c as i64) != Some(want) {
                        return Err(format!(
                            "sst: count {:?}, expected {want} (Base {bc}, {nb} -> {no} t=\"s\" cells)",
                            out.sst_count
                        ));
                    }
                }
                // a part without `count`: absent in the output too
                (Some(_), None) => {
                    if out.sst_count.is_some() {
                        return Err("sst: count present, the Base's has none".into());
                    }
                }
                // no part: counts as 0
                (None, _) => {
                    if let Some(c) = out.sst_count
                        && c as i64 != no - nb
                    {
                        return Err(format!("sst: count {c}, expected {}", no - nb));
                    }
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Every `s`, `dxfId`, `cm` and `vm` in range; Journal side: no unreferenced
/// session item (R4).
pub(crate) fn p_indices(base: &Doc, out: &Doc, rec: &SideRecord) -> Res {
    clause("idx/s", || {
        if out.has_styles {
            for (sheet, sh) in &out.sheets {
                let s_values = sh
                    .cells
                    .iter()
                    .filter_map(|(at, c)| c.s.map(|s| (format!("{at}"), s)))
                    .chain(sh.row_s.iter().map(|s| ("a row".to_owned(), *s)))
                    .chain(sh.col_style.iter().map(|s| ("a col".to_owned(), *s)));
                for (what, s) in s_values {
                    if s as usize >= out.cell_xfs {
                        return Err(format!(
                            "indices: sheet {sheet} {what}: s={s} >= {} cellXfs",
                            out.cell_xfs
                        ));
                    }
                }
            }
        }
        Ok(())
    })?;
    clause("idx/dxf", || {
        let dxf_ids = out
            .sheets
            .values()
            .flat_map(|s| s.dxf_ids.iter())
            .chain(out.table_dxf_ids.iter());
        for id in dxf_ids {
            if *id as usize >= out.dxfs {
                return Err(format!("indices: dxfId {id} >= {} dxfs", out.dxfs));
            }
        }
        Ok(())
    })?;
    clause("idx/meta", || {
        for ((sheet, at), c) in out.all_cells() {
            if let Some(cm) = c.cm
                && !(1..=out.cell_meta).contains(&(cm as usize))
            {
                return Err(format!(
                    "indices: sheet {sheet} {at}: cm={cm}, {} cellMetadata blocks",
                    out.cell_meta
                ));
            }
            if let Some(vm) = c.vm
                && !(1..=out.value_meta).contains(&(vm as usize))
            {
                return Err(format!(
                    "indices: sheet {sheet} {at}: vm={vm}, {} valueMetadata blocks",
                    out.value_meta
                ));
            }
        }
        Ok(())
    })?;
    if rec.side == Who::Journal {
        clause("idx/unref", || unreferenced_session_items(base, out))?;
    }
    Ok(())
}

/// R4: an item numbered past the Base's counts is used by something.
fn unreferenced_session_items(base: &Doc, out: &Doc) -> Res {
    if out.has_styles {
        let used_xf: BTreeSet<u32> = out
            .sheets
            .values()
            .flat_map(|s| {
                s.cells
                    .values()
                    .filter_map(|c| c.s)
                    .chain(s.row_s.iter().copied())
                    .chain(s.col_style.iter().copied())
            })
            .collect();
        for i in base.cell_xfs..out.cell_xfs {
            if !used_xf.contains(&(i as u32)) {
                return Err(format!("unreferenced: cellXfs entry {i} (a session item)"));
            }
        }
        let by = |pick: fn(&(u32, u32, u32, u32)) -> u32| -> BTreeSet<u32> {
            out.xfs.iter().chain(out.csx_xfs.iter()).map(pick).collect()
        };
        for (name, from, to, used) in [
            ("fonts", base.fonts, out.fonts, by(|x| x.1)),
            ("fills", base.fills, out.fills, by(|x| x.2)),
            ("borders", base.borders, out.borders, by(|x| x.3)),
        ] {
            for i in from..to {
                if !used.contains(&(i as u32)) {
                    return Err(format!("unreferenced: {name} entry {i} (a session item)"));
                }
            }
        }
        for id in out.num_fmts.difference(&base.num_fmts) {
            if !out.num_fmt_refs.contains(id) && !out.xfs.iter().chain(out.csx_xfs.iter()).any(|x| x.0 == *id) {
                return Err(format!("unreferenced: numFmt {id} (a session item)"));
            }
        }
        // `dxfs` are append-only and outside R4 (ADR §4.4): not counted
    }
    if let Some(items) = out.sst_items {
        let used: BTreeSet<usize> = out
            .all_cells()
            .filter(|(_, c)| c.t.as_deref() == Some("s"))
            .filter_map(|(_, c)| c.v.as_deref().and_then(|v| v.trim().parse().ok()))
            .collect();
        for i in base.sst_items.unwrap_or(0)..items {
            if !used.contains(&i) {
                return Err(format!("unreferenced: sst item {i} (a session item)"));
            }
        }
    }
    Ok(())
}

/// The metadata part's presence.
pub(crate) fn p_metadata(base: &Doc, out: &Doc, rec: &SideRecord) -> Res {
    if base.has_metadata && !out.has_metadata {
        return Err("metadata: the Base's part was dropped".into());
    }
    if !base.has_metadata && out.has_metadata && !rec.dynamic_formula {
        return Err("metadata: a part appeared without a set_dynamic_formula".into());
    }
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub(super) struct DimensionCarries {
    must: BTreeSet<Cell>,
    may: BTreeSet<Cell>,
}

fn cell_state_tree(cell: &RawNode, formula: bool) -> Tree {
    let mut state = tree(cell);
    if formula && let Tree::El { attrs, children, .. } = &mut state {
        // The cached value, its type, and inline representation do not
        // participate in a formula cell's C8 state.
        attrs.remove("t");
        children.retain(|child| !matches!(child, Tree::El { name, .. }
            if name.strip_prefix("{http://schemas.openxmlformats.org/spreadsheetml/2006/main}")
                .is_some_and(|local| matches!(local, "v" | "is"))));
    }
    state
}

impl DimensionCarries {
    /// A cell an epoch may have carried: oracle 11 across epoch-closing ops marks the cell of
    /// every noise block that spanned an epoch, as it observes no epoch one by one.
    pub(super) fn may_carry(&mut self, cell: Cell) {
        self.may.insert(cell);
    }

    /// A copy inherits its source's carried marks (ADR-0031 C1, #653): `to_copy` maps a source
    /// cell to the copy's.
    pub(super) fn copy_sheet(&mut self, to_copy: impl Fn(Cell) -> Option<Cell>) {
        for set in [&mut self.must, &mut self.may] {
            let copied: Vec<Cell> = set.iter().filter_map(|&c| to_copy(c)).collect();
            set.extend(copied);
        }
    }

    pub(super) fn observe(
        &mut self,
        start: (&[u8], &Model),
        end: (&[u8], &Model),
        touched: &BTreeSet<Cell>,
    ) {
        if touched.is_empty() {
            return;
        }
        let start = Doc::read(start.0, start.1, touched);
        let end = Doc::read(end.0, end.1, touched);
        for &cell in touched {
            if end.epoch_cells.get(&cell) == start.epoch_cells.get(&cell) {
                continue;
            }
            // P can equate states that C8 distinguishes (equivalent raw
            // style indices or two representations of the same string).
            if cell_differs(&start, &end, cell) || end.content_differs(&start, cell, true) {
                self.must.insert(cell);
            } else {
                self.may.insert(cell);
            }
        }
    }

    fn check(&self, sheet: usize, base: &RawSheet, output: &RawSheet, doc: &Doc) -> Res {
        let positions = |cells: &BTreeSet<Cell>| -> Vec<CellIndex> {
            cells.iter().filter(|cell| cell.0 == sheet)
                .filter_map(|&cell| doc.pos(cell).map(|(_, at)| at))
                .collect()
        };
        let must = positions(&self.must);
        let may = positions(&self.may);
        let parse = |raw: &RawSheet| {
            raw.dim_ref.as_deref().and_then(|text| CellRange::parse(text).ok())
        };
        let base_ref = parse(base).filter(|_| !must.is_empty() || !may.is_empty());
        let Some(base_ref) = base_ref else {
            if output.dim_tree != base.dim_tree {
                return Err(format!(
                    "dimension: sheet {sheet}: no cell differs, yet {:?} is not the Base's {:?}",
                    output.dim_ref, base.dim_ref
                ));
            }
            return Ok(());
        };
        let output_ref = parse(output)
            .ok_or_else(|| format!("dimension: sheet {sheet}: invalid ref {:?}", output.dim_ref))?;
        let lower = must.into_iter().fold(base_ref, |range, at| range.union(at));
        let upper = may.into_iter().fold(lower, |range, at| range.union(at));
        if !output_ref.contains(lower.first) || !output_ref.contains(lower.last)
            || !upper.contains(output_ref.first) || !upper.contains(output_ref.last)
        {
            return Err(format!(
                "dimension: sheet {sheet}: {output_ref} is outside carry bounds {lower} through {upper}"
            ));
        }
        // C5 leaves the exact tree alone if the range did not grow.
        if output_ref == base_ref && output.dim_tree != base.dim_tree {
            return Err(format!("dimension: sheet {sheet}: unchanged extent rewrote the Base tree"));
        }
        let without_ref = |raw: &RawSheet| {
            let mut dim = raw.dim_tree.clone();
            if let Some(Tree::El { attrs, .. }) = &mut dim {
                attrs.remove("ref");
            }
            dim
        };
        if without_ref(base) != without_ref(output) {
            return Err(format!("dimension: sheet {sheet}: content besides ref changed"));
        }
        Ok(())
    }
}

/// `dimension/@ref`, both rules (review round 8, M3).
pub(crate) fn p_dimension(base: &Doc, out: &Doc, rec: &SideRecord) -> Res {
    let covers = |sh: &RawSheet, at: CellIndex| -> Option<bool> {
        let r = sh.dim_ref.as_deref()?;
        let (a, b) = r.split_once(':').unwrap_or((r, r));
        let (a, b) = (CellIndex::parse(a).ok()?, CellIndex::parse(b).ok()?);
        Some((a.row..=b.row).contains(&at.row) && (a.col..=b.col).contains(&at.col))
    };
    for (&position, sh) in &out.sheets {
        let i = out.stable_sheet(position);
        let Some(bs) = base.sheets.get(&base.sheet_position(i)) else {
            continue;
        };
        if sh.dim_tree.is_some() != bs.dim_tree.is_some() {
            return Err(format!(
                "dimension: sheet {i}: present {}, the Base's {}",
                sh.dim_tree.is_some(),
                bs.dim_tree.is_some()
            ));
        }
        if sh.dim_tree.is_none() {
            continue;
        }
        // from the op list's targets and the bytes, not from the Journal's
        // own changed set (round 1, m2)
        let differing: Vec<CellIndex> = rec
            .targets
            .union(&rec.dimension_barrier_cells)
            .filter(|&&(s, at)| {
                s == i
                    && (!base.content.contains_key(&(s, at))
                        || cell_differs(base, out, (s, at))
                        // formula text too, unless a structural op ran: it
                        // rewrites formula text without a write (round 8, M3)
                        || out.content_differs_in(base, (s, at), true, !(rec.structural_ops || (rec.moved_ranges && !rec.content_written.contains(&(s, at))) || rec.loosened_sheets.contains(&s))))
            })
            .map(|(_, at)| *at)
            .collect();
        let must: Vec<CellIndex> = match rec.side {
            // every surviving cell it wrote
            // (a table's targets are a superset: a header cell that keeps its text is
            // not written, and after a structural op it may sit outside a stale
            // dimension the Base already had; so with a structural op, a target the
            // Base had and the output holds unchanged is not required)
            Who::Sequential => rec
                .targets
                .iter()
                .filter(|(s, _)| *s == i)
                .filter(|&&(s, at)| !(rec.structural_ops && base.content.contains_key(&(s, at)) && !cell_differs(base, out, (s, at))))
                .map(|(_, at)| *at)
                .collect(),
            // every surviving cell the log targeted that differs from the Base's
            Who::Journal => differing.clone(),
        };
        for at in must {
            let pos = out.pos((i, at)).filter(|p| sh.cells.contains_key(&p.1));
            if let Some((_, pat)) = pos
                && covers(sh, pat) == Some(false)
            {
                return Err(format!(
                    "dimension: sheet {i}: {at} is outside {:?}",
                    sh.dim_ref
                ));
            }
        }
        if rec.side == Who::Journal {
            // the changed set must contain what differs (it feeds C5)
            for at in &differing {
                // ADR-0039 A-write: an array's result range is covered through its anchor (the C5 corner)
                // (a non-anchor cell of an array written in this session)
                // `at` is an id; the ranges are output positions (#939)
                let here = out.pos((i, *at)).map_or(*at, |p| p.1);
                let in_array = sh.result_ranges.iter().any(|(a, z)| {
                    *a != here
                        && (a.row..=z.row).contains(&here.row)
                        && (a.col..=z.col).contains(&here.col)
                        && { let id = out.id((position, *a)); rec.array_anchors.contains(&id) || rec.copy_array_anchors.contains(&id) }
                });
                if !in_array && out.raw((i, *at)).is_some() && !rec.changed.contains(&(i, *at)) {
                    return Err(format!(
                        "dimension: sheet {i}: {at} differs from the Base but is not in the changed set"
                    ));
                }
            }
            // Sheet operations only relax the check on the sheets they affect.
            if !(rec.structural_ops || rec.loosened_sheets.contains(&i)) && differing.is_empty() {
                // A changed cell that P cannot tell from the Base's (a string
                // written back as inline text, `t="s"` against `t="inlineStr"`)
                // is in the changed set (§4.4: its state differs from the
                // snapshot), so the save grows `dimension` by it (§7.2 step 4:
                // "grown to cover every cell of the changed set"; PR #538 m1).
                // That holds only for a surviving cell whose bytes differ from
                // the Base's; any other changed cell still has to leave the
                // Base's `dimension` alone (issue #536).
                let mut carries = rec.dimension_carries.clone();
                carries.must.extend(
                    rec.changed
                        .iter()
                        .filter(|&&c| c.0 == i && out.raw(c).is_some() && out.raw(c) != base.raw(c))
                        .copied(),
                );
                carries.check(i, bs, sh, out)?;
            }
            // ADR-0039 A-write: the far corner of the range of an array anchor this
            // session's write changed (the sequential call extends `dimension` to it)
            // (an epoch's close carries the mark instead of the changed set: the upper bound
            // allows every array write's corner, the lower one asks for the changed ones)
            let corners = |changed_only: bool| -> Vec<CellIndex> {
                rec.array_anchors
                    .iter()
                    .filter(|id| id.0 == i && (!changed_only || rec.changed.contains(id)))
                    .filter_map(|&id| out.pos(id).map(|(_, at)| at))
                    .filter_map(|at| sh.result_ranges.iter().find(|(a, _)| *a == at).map(|&(_, b)| b))
                    .collect()
            };
            let array_corners = corners(false);
            if let Some(out_ref) = sh.dim_ref.as_deref().and_then(|t| CellRange::parse(t).ok()) {
                for b in corners(true) {
                    if !out_ref.contains(b) {
                        return Err(format!("dimension: sheet {i}: {out_ref} does not reach the array range's end {b}"));
                    }
                }
            }
            // Upper bound for a sheet with changed cells (PR #510 nit; the carry check above
            // bounds only the sheets without any): no larger than the Base's range grown by
            // the changed set, the cells that differ and the cells the epochs carried.
            if !(rec.structural_sheets.contains(&i) || rec.loosened_sheets.contains(&i)) && !differing.is_empty() {
                let parse = |raw: &RawSheet| raw.dim_ref.as_deref().and_then(|t| CellRange::parse(t).ok());
                if let (Some(base_ref), Some(out_ref)) = (parse(bs), parse(sh)) {
                    let carried = rec.dimension_carries.must.iter().chain(&rec.dimension_carries.may);
                    let grown = rec
                        .changed
                        .iter()
                        .chain(carried)
                        .filter(|c| c.0 == i)
                        .filter_map(|&c| out.pos(c).map(|(_, at)| at))
                        .chain(differing.iter().filter_map(|&at| out.pos((i, at)).map(|(_, p)| p)))
                        .chain(array_corners.iter().copied())
                        .fold(base_ref, |range, at| range.union(at));
                    if !grown.contains(out_ref.first) || !grown.contains(out_ref.last) {
                        return Err(format!(
                            "dimension: sheet {i}: {out_ref} is larger than the Base's {base_ref} grown by the changed set ({grown})"
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Value, type, resolved style, presence or formula-ness differ.
pub(super) fn cell_differs(base: &Doc, out: &Doc, c: Cell) -> bool {
    match (base.content.get(&c), out.content.get(&c)) {
        (Some(a), Some(b)) => {
            a.ts_value() != b.ts_value() || a.ts_style() != b.ts_style() || a.ts_formula().is_some() != b.ts_formula().is_some()
        }
        (None, None) => false,
        _ => true,
    }
}

/// calcChain: present only if the formula-cell set equals the Base's and no
/// structural op met its ADR's condition, and then byte-equal.
pub(crate) fn p_calc_chain(base: &Doc, out: &Doc, rec: &SideRecord) -> Res {
    let Some(bytes) = &out.calc_chain else {
        return Ok(());
    };
    if base.formula_set() != out.formula_set() {
        return Err("calcChain: kept although the formula-cell set changed".into());
    }
    if rec.structural_calc_chain {
        return Err("calcChain: kept although a structural op met its condition".into());
    }
    if base.calc_chain.as_ref() != Some(bytes) {
        return Err("calcChain: not byte-equal to the Base's".into());
    }
    Ok(())
}

/// Cells whose Base cache a side removed: a cache cell with `<v>` in the Base,
/// still a cache cell in the output, without `<v>`.
pub(crate) fn strips(base: &Doc, out: &Doc) -> BTreeSet<Cell> {
    let out_caches = out.caches();
    base.caches()
        .into_keys()
        .filter(|c| out.is_cache_cell(*c) && out.raw(*c).is_some() && !out_caches.contains_key(c))
        .collect()
}

/// The cache predicate (both halves, the structural direction) and
/// `fullCalcOnLoad` in both directions.
pub(crate) fn p_cache(base: &Doc, out: &Doc, rec: &SideRecord) -> Res {
    let mut bwb = Workbook::from_bytes(base.bytes.clone()).expect("Base workbook");
    let base_caches = base.caches();
    let kept = out.caches();
    // ADR-0039 A-write: a constant a new array range covers reads as its cached result
    let new_member = |c: &Cell| {
        // (a constant, not a Base result cell: it was there before the array write covered it)
        out.raw(*c).is_some_and(|o| !o.has_f) && !(base.is_cache_cell(*c) && !base.raw(*c).is_some_and(|b| b.has_f))
    };
    // half 1: a kept `<v>` is byte-equal to the Base's for that cell id
    clause("cache/half1", || {
        for (c, v) in &kept {
            if new_member(c) {
                continue;
            }
            if base_caches.get(c) != Some(v) {
                return Err(format!(
                    "cache: sheet {} {}: kept <v> {v:?}, the Base's is {:?}",
                    c.0,
                    c.1,
                    base_caches.get(c)
                ));
            }
        }
        Ok(())
    })?;
    // half 2: no cell it reads differs in content. The cell's own value or
    // formula counts (a kept `<v>` over it is stale); its own style does not
    // (a style-only write exempts the written cell, ADR-0003)
    clause("cache/own", || {
        for c in kept.keys().filter(|c| !new_member(c)) {
            if out.content_differs(base, *c, false) {
                return Err(format!(
                    "cache: sheet {} {}: kept <v> but the cell's own content differs",
                    c.0, c.1
                ));
            }
        }
        Ok(())
    })?;
    let cells: BTreeSet<Cell> = out.content.keys().chain(base.content.keys()).copied().collect();
    // the net content-changed cells (R3's flag clause looks beyond these) and,
    // as walk seeds only, the sensitive style-only ones (#585: a restyled
    // formula whose input changed is stripped, so it raises the flag)
    #[cfg_attr(not(test), allow(unused_mut))]
    let mut content_changed: BTreeSet<Cell> = cells
        .iter()
        .copied()
        .filter(|c| out.content_differs(base, *c, false))
        .chain(rec.carried_content.iter().copied())
        .collect();
    // ADR-0039 A-write: the result cells of a content-changed static array (or
    // data-table) anchor change with it, as the sequential write seeds `anchor..last`
    let mut results = Vec::new();
    for c in &content_changed {
        let Some((sheet, at)) = out.pos(*c) else { continue };
        let Some(s) = out.sheets.get(&sheet) else { continue };
        for (a, b) in s.result_ranges.iter().filter(|(a, _)| *a == at) {
            for row in a.row..=b.row {
                for col in a.col..=b.col {
                    results.push(out.id((sheet, CellIndex { row, col })));
                }
            }
        }
    }
    content_changed.extend(results);
    let changed: BTreeSet<Cell> = cells
        .into_iter()
        .filter(|c| out.style_seed(base, *c, rec))
        .chain(content_changed.iter().copied())
        .collect();
    let mut owb = Workbook::from_bytes(out.bytes.clone()).expect("output workbook");
    // the dependents (transitively) of the net content-changed cells, on the
    // Base's graph and the output's; a failed graph read is a failure
    let mut deps_all: BTreeSet<Cell> = BTreeSet::new();
    let mut violation: Option<String> = None;
    let mut graph_error: Option<String> = None;
    for y in &changed {
        for (wb, doc) in [(&mut bwb, base), (&mut owb, out)] {
            // the cell's position in this workbook; a cell with none (a dead
            // or not-yet-existing id) has no dependents here
            let Some((sheet_pos, ypos)) = doc.pos(*y) else {
                continue;
            };
            let Some(name) = doc.sheets.get(&sheet_pos).map(|s| s.name.clone()) else {
                continue;
            };
            // a Base's copy is not in the Base's graph (the output's covers it)
            if doc.virtual_sheets.contains(&sheet_pos) {
                continue;
            }
            let deps = match wb.dependents(&name, ypos) {
                Ok(d) => d,
                Err(e) => {
                    graph_error.get_or_insert(format!("cache: dependents of {name}!{ypos}: {e}"));
                    continue;
                }
            };
            for (sheet, at) in deps {
                let Some(si) = doc.sheet_by_name(&sheet) else {
                    continue;
                };
                // a dependent in the Base's graph is a Base position, in the
                // output's an output one: both become ids
                let dep = doc.id((si, at));
                deps_all.insert(dep);
                if kept.contains_key(&dep) && !new_member(&dep) {
                    violation.get_or_insert(format!(
                        "cache: {sheet}!{at} keeps a <v> but {name}!{ypos} changed in content"
                    ));
                }
            }
        }
    }
    clause("cache/graph", || graph_error.clone().map_or(Ok(()), Err))?;
    clause("cache/deps", || violation.clone().map_or(Ok(()), Err))?;
    // the structural direction: a cell the side's structural ops strip has no <v>
    clause("cache/structural", || {
        for c in &rec.structural_strips {
            if out.raw(*c).is_some_and(|x| x.has_f) && kept.contains_key(c) {
                return Err(format!(
                    "cache: sheet {} {}: a structural op strips it, yet it keeps a <v>",
                    c.0, c.1
                ));
            }
        }
        Ok(())
    })?;
    // the probe clause (round 9, M1), independent of the sequential record:
    // a cell a log op targeted that the probe (the Base with only the log's
    // structural ops) stripped has no <v> either. Skipped when the probe
    // refused an op (the harness counts those cases).
    clause("cache/probe", || {
        if rec.side != Who::Journal || rec.probe_refused {
            return Ok(());
        }
        for c in rec.targets.intersection(&rec.probe_strips) {
            if out.raw(*c).is_some_and(|x| x.has_f) && kept.contains_key(c) {
                return Err(format!(
                    "cache: sheet {} {}: a structural op of the log strips it (probe), yet it keeps a <v>",
                    c.0, c.1
                ));
            }
        }
        Ok(())
    })?;
    // fullCalcOnLoad, in both directions
    // sequential: decided per call (sticky), recorded by the harness. The
    // Journal (R3, C3a (b)): once, as one edit, over the net content-changed
    // cells (a cell restored to its Base is not one, §4.4): a dependent
    // beyond them exists (stripped or not)
    let stripped_unwritten = match rec.side {
        Who::Sequential => {
            rec.unwritten_strip
                || strips(base, out)
                    .into_iter()
                    .any(|c| !rec.content_written.contains(&c))
        }
        Who::Journal => deps_all.iter().any(|c| !content_changed.contains(c)),
    };
    // a structural op that deletes a formula cell is not a write that changed
    // the set (ADR-0003 §3.3 item 2: the flag is `calc.needs_full_calc`'s
    // business): the ids that died are left out of the comparison, except
    // through a write (`dead_formula_changed`, the sequential side's sticky
    // flag, ADR §7.1 R3 "dead ids included")
    // (a Base's copies count on both sides: a copy's formulas are no change of the set, ADR-0031
    // C1, and a Base then meets this clause against itself, so it is not waived, #792)
    // limit (#826): the Journal's side takes its own `dead_formula_changed` as given, so a Journal
    // that raises it without cause is not seen here; only a missed flag is
    let live_base: BTreeSet<Cell> = base.formula_cells(true).into_iter().filter(|c| out.pos(*c).is_some()).collect();
    let set_changed = (rec.side == Who::Sequential && rec.formula_set_changed)
        || (rec.side == Who::Journal && rec.dead_formula_changed)
        || live_base != out.formula_cells(true);
    let want = base.full_calc
        || (!base.manual && (stripped_unwritten || set_changed || rec.structural_full_calc));
    clause("cache/flag", || {
        if out.full_calc != want {
            return Err(format!(
                "fullCalcOnLoad: {} in the output, expected {want} (Base {}, unwritten strip {stripped_unwritten}, formula set changed {set_changed}, manual {})",
                out.full_calc, base.full_calc, base.manual
            ));
        }
        Ok(())
    })
}

type Predicate = fn(&Doc, &Doc, &SideRecord) -> Res;

pub(crate) const PREDICATES: [(&str, Predicate); 6] = [
    ("sst", p_sst),
    ("indices", p_indices),
    ("metadata", p_metadata),
    ("dimension", p_dimension),
    ("calcChain", p_calc_chain),
    ("cache", p_cache),
];

/// Every predicate, for one side. A predicate the Base itself fails (a
/// third-party Base with a stale `uniqueCount`, say) is waived: it is not the
/// writer's doing. The waived names are returned.
pub(crate) fn check_side(base: &[u8], out: &[u8], rec: &SideRecord) -> Result<Vec<String>, String> {
    check_side_in(base, out, rec, &Model::identity())
}

/// [`check_side`] for an output that went through the structural ops `model`
/// holds: its cells are aligned with the Base's by id.
pub(crate) fn check_side_in(
    base: &[u8],
    out: &[u8],
    rec: &SideRecord,
    model: &Model,
) -> Result<Vec<String>, String> {
    let (b, o) = (Doc::of(base), Doc::of_model(out, model));
    check_docs(&b, &o, rec)
}

/// [`check_side_in`] against a Base Doc made already (a Base with copies, `Doc::with_copies`).
pub(crate) fn check_side_with(base: &Doc, out: &[u8], rec: &SideRecord, model: &Model) -> Result<Vec<String>, String> {
    check_docs(base, &Doc::of_model(out, model), rec)
}

pub(crate) fn check_docs(b: &Doc, o: &Doc, rec: &SideRecord) -> Result<Vec<String>, String> {
    // clauses the Base itself fails are waived, one by one
    WAIVED.with(|w| w.borrow_mut().clear());
    let empty = SideRecord::new(rec.side);
    'again: for _ in 0..32 {
        for (name, p) in PREDICATES {
            if let Err(e) = p(b, b, &empty) {
                let tag = e
                    .strip_prefix('[')
                    .and_then(|t| t.split_once(']'))
                    .map_or(name.to_owned(), |(t, _)| t.to_owned());
                let fresh = WAIVED.with(|w| {
                    let mut w = w.borrow_mut();
                    let fresh = !w.contains(&tag);
                    if fresh {
                        w.push(tag);
                    }
                    fresh
                });
                if fresh {
                    continue 'again;
                }
            }
        }
        break;
    }
    let waived = WAIVED.with(|w| w.borrow().clone());
    let mut result = Ok(waived);
    for (name, p) in PREDICATES {
        if let Err(e) = p(b, o, rec) {
            result = Err(if e.starts_with('[') {
                e
            } else {
                format!("[{name}] {e}")
            });
            break;
        }
    }
    WAIVED.with(|w| w.borrow_mut().clear());
    result
}

/// The Journal's strip set is a subset of the sequential one, **modulo
/// value-preserving formula removal** (a known ADR divergence): a cell that
/// held `f` and `<v>` in the Base and holds the same `t`/`<v>` without `f` in
/// the output is a content-changed seed for R3 (§4.4: P sees a formula lost)
/// but not for `main`, whose `remove_formula` keeps the value, so its
/// dependents are valid and the sequential side strips none. R3 strips them
/// (safe, conservative); they are allowed here and only they.
pub(crate) fn p_strip_subset(base: &[u8], journal_out: &[u8], seq_out: &[u8]) -> Res {
    p_strip_subset_in(base, journal_out, seq_out, &Model::identity())
}

/// [`p_strip_subset`] for outputs that went through `model`'s structural ops.
pub(crate) fn p_strip_subset_in(
    base: &[u8],
    journal_out: &[u8],
    seq_out: &[u8],
    model: &Model,
) -> Res {
    let (b, jo) = (Doc::of(base), Doc::of_model(journal_out, model));
    let j = strips(&b, &jo);
    let s = strips(&b, &Doc::of_model(seq_out, model));
    let base_caches = b.caches();
    let mut bwb = Workbook::from_bytes(b.bytes.clone()).expect("Base workbook");
    let mut allowed: BTreeSet<Cell> = BTreeSet::new();
    for (c, v) in &base_caches {
        let kept_value = jo
            .raw(*c)
            .is_some_and(|x| !x.has_f && x.v.as_ref() == Some(&v.1) && x.t == v.0);
        if kept_value && let Some(sh) = b.sheets.get(&c.0) {
            for (name, at) in bwb
                .dependents(&sh.name.clone(), c.1)
                .map_err(|e| format!("strip subset: dependents of {}!{}: {e}", sh.name, c.1))?
            {
                if let Some(i) = b.sheet_by_name(&name) {
                    allowed.insert((i, at));
                }
            }
        }
    }
    // ADR-0039 A-write (M1): the Journal strips a constant inside a result range when the array's
    // inputs changed in the session; the sequential call, which wrote them first, keeps it.
    // (non-anchor result cells of arrays written in this session: a Base array's anchor is in the Base)
    let base_anchors: BTreeSet<Cell> = b
        .sheets
        .iter()
        .flat_map(|(&bi, bsh)| bsh.result_ranges.iter().map(move |(a, _)| (bi, *a)))
        .map(|pos| b.id(pos))
        .collect();
    for (&si, sh) in &jo.sheets {
        for (a, z) in sh.result_ranges.iter().filter(|(a, _)| !base_anchors.contains(&jo.id((si, *a)))) {
            for r in a.row..=z.row {
                for c in a.col..=z.col {
                    if let Ok(at) = CellIndex::new(r, c)
                        && at != *a
                    {
                        allowed.insert(jo.id((si, at)));
                    }
                }
            }
        }
    }
    match j.difference(&s).find(|c| !allowed.contains(*c)) {
        None => Ok(()),
        Some(c) => Err(format!(
            "strip subset: the Journal strips sheet {} {} and the sequential side does not",
            c.0, c.1
        )),
    }
}
