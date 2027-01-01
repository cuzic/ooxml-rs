//! # ooxml-xlsx
//!
//! Lossless Excel (`.xlsx`/`.xlsm`) editing on the `ooxml-core` foundation:
//! open a workbook written by anyone, overwrite or create cell values and
//! formulas on any worksheet, save, and lose nothing else. Untouched parts
//! are copied through with their original compressed bytes; inside an
//! edited part, untouched elements are written back byte for byte.
//!
//! - Phase0 ([ADR-0001](https://github.com/cuzic/ooxml-rs/blob/main/docs/adr/0001-lossless-round-trip-architecture.md)):
//!   value edits, refusals, a from-scratch template.
//! - Phase1 ([ADR-0003](https://github.com/cuzic/ooxml-rs/blob/main/docs/adr/0003-xlsx-phase1-formula-and-calc-state.md)):
//!   edits in workbooks with formulas. Every formula that may depend on an
//!   edited cell loses its cached value (so no reader sees a stale one),
//!   `fullCalcOnLoad` is set, and `calcChain.xml` is removed when the set of
//!   formula cells changes. Formulas can be written and removed.
//!
//! ```no_run
//! # fn main() -> ooxml_xlsx::Result<()> {
//! let mut wb = ooxml_xlsx::Workbook::open("book.xlsx")?;
//! let mut ws = wb.worksheet_by_name("Inputs")?;
//! ws.cell_mut(1, 1)?.set_number(42.0)?;         // B2; dependents lose their caches
//! ws.cell_mut(0, 0)?.set_string("  padded ")?;  // A1: shared string if the file has a table
//! ws.cell_mut(2, 1)?.set_formula("B2*2")?;      // B3
//! wb.save("book.xlsx")?;                         // same path is safe
//! # Ok(()) }
//! ```
//!
//! From scratch (`Workbook::new` opens an embedded template):
//!
//! ```
//! # fn main() -> ooxml_xlsx::Result<()> {
//! let mut wb = ooxml_xlsx::Workbook::new()?;
//! let mut ws = wb.add_worksheet()?;
//! ws.write_string(0, 0, "a")?;
//! ws.write_number(1, 1, 2.0)?;
//! let bytes = wb.to_bytes()?;
//! # assert!(!bytes.is_empty()); Ok(()) }
//! ```
//!
//! ## What is refused (`Err`, nothing changed)
//!
//! - every edit when the formula census is incomplete or the workbook has
//!   cell metadata Phase1 does not model ([`Workbook::edit_refusal`]);
//! - writes into array/data-table/spill ranges, edits that would invalidate
//!   macro-sheet formulas, edits with dependents under iterative
//!   calculation, shared-formula hand-offs whose translation fails;
//! - writes into a merged range (top-left cell included), non-string writes
//!   into a table's header row, or writes into a cell with a rich value (`vm`);
//!   a string write to a table header also updates the column name and is
//!   refused when the column is in use;
//! - reads and writes where `row`/`c` elements lack `r`
//!   ([`Error::MissingReference`]);
//! - adding or naming sheets (except the template's one sheet);
//! - encrypted and Strict packages, DTDs (from `ooxml-core`).
//!
//! See `README.md` for the full contract.

mod census;
mod biff_properties;
mod biff_strings;
pub use biff_strings::{biff_shared_strings, encode_biff_shared_strings};
pub use biff_properties::{biff_document_properties, encode_biff_document_properties};
mod core_props;
pub use core_props::{encode_document_properties, package_document_properties};
mod edit;
mod dynamic;
mod error;
mod escape;
#[doc(hidden)]
pub use escape::decode as __xstring_decode;
mod formula;
mod graph;
mod condfmt;
mod hyperlink;
pub(crate) mod images;
mod comments;
pub use comments::{Comment, Note, NoteBox, NoteEditAs, NoteSource, Person, PersonId};
pub use images::{Anchor, CellImage, EditAs, Image, ImageInfo, ImageMedia, Marker, Size};
mod charts;
pub use charts::{Chart, ChartMarker, ChartType, DataLabels, LegendPosition, Series, Stacking};
mod index;
mod journal;
#[cfg(any(test, feature = "test-support"))]
mod mutant_hooks;
#[cfg(any(test, feature = "test-support"))]
mod mutant_env;
#[cfg(any(test, feature = "test-support"))]
mod read_counts;
#[cfg(test)]
mod wasm_guard;
mod layout;
mod sheet_chunks;
pub mod xlsb;
mod locations;
mod protect;
mod range;
mod rebase;
mod rangefmla;
mod validation;
mod x14;
mod sparklines;
pub use sparklines::{SparklineAxis, SparklineColors, SparklineEmptyCells, SparklineGroup, SparklineType};
mod read_range;
mod scalar;
pub use scalar::{ScalarDates, ScalarOptions};
#[doc(hidden)]
pub use scalar::ScalarGuards;
mod reference;
mod sheet_ops;
mod registry;
mod setters;
mod cell_style_read;
mod condfmt_read; // ADR-0039 M3 CF
mod canonical;
mod cell_state;
mod defined_names;
pub use defined_names::{DefinedName, NameScope, ResolvedName};
mod snapshot;
mod workbook;
mod worksheet;
pub mod streaming;
mod row_writer;
pub use row_writer::{FinishError, RowOptions, RowStrings, RowValue, RowWriter, RowWriterOptions, SheetId};
mod streaming_rows;
mod streaming_manifest;
mod tables;
pub use tables::{Col, ColumnTotal, Table, TableStyle, Total};

pub use error::{Error, MoveReason, Result, TruncateRefusal};
pub use journal::public::{DateWrite, Journal};
#[doc(hidden)]
pub use error::__surface_kinds;
pub use read_range::{
    CellRole, DateRead, FormulaRead, FormulaRole, FormulaText, MergeRole, RangeCell, RangeRead,
    ReadOptions, ReadValue,
};
pub use reference::{CellIndex, CellRange, SheetRef, MAX_COLS, MAX_ROWS};
#[doc(hidden)]
pub use workbook::ApplyStep;
pub use sheet_ops::{RewrittenLocation, SheetState};
pub use sheet_ops::grid::{MoveReport, RemovedItem, StructuralEditReport};
pub use registry::dates::ExcelDateTime;
pub use cell_style_read::{CellStyleRead, DeclaredFlags, GroupRead};
pub use registry::styles::NamedStyleSpec; // ADR-0039 N
pub use registry::read::{DECLARED_FONT_CONDENSE, DECLARED_FONT_EXTEND, DECLARED_FONT_NAME, DECLARED_FONT_OUTLINE, DECLARED_FONT_SHADOW, DECLARED_FONT_SIZE, DECLARED_FONT_STRIKE, DeclaredFont, FormatRead};
pub use registry::format::{Alignment, Border, Color, DateKind, DxfFont, DxfFormat, Fill, Font, FontSize, Format, Gradient, NumFormat, Protection, Side, Tint, Underline, VertAlign};
pub use workbook::{CalcPolicy, Workbook};
pub use validation::{ErrorStyle, Validation, ValidationOperator, ValidationRead, ValidationRuleAttributes, ValidationType};
pub use condfmt_read::{CfBlockRead, CfColorScaleRead, CfDataBarRead, CfIconSetRead, CfRead, CfRuleRead, CfvoRead, DxfRead}; // ADR-0039 M3 CF
pub use condfmt::{CfOperator, CfRemoval, Cfvo, ExtendedDataBar, ExtendedDataBarThreshold, ExtendedIconRule, IconSetValues, Rule, RuleKind};
pub use hyperlink::{HyperlinkInfo, Link, LinkOptions, hyperlink_address};
pub use layout::{ColumnRange, LineStyle, HeaderFooter, Margins, Orientation, Pane, PaneState, PageSetup, PrintOptions, RowDimension, RowPageBreak};
pub use formula::future::add_future_prefixes;
/// Text and optional font for one rich-text run.
pub type RichTextRun = (String, Option<Font>);

pub use worksheet::{CellMut, CellRef, CellValue, CellWrite, UsedRange, Worksheet};
pub use protect::{Allow, DEFAULT_SPIN_COUNT, MAX_SPIN_COUNT, SheetProtection, SheetProtectionModel, WorkbookProtection};

/// Test hook (not API): does `text` lex and parse, and does translating it
/// by one row and column either succeed or fail cleanly? Never panics.
#[doc(hidden)]
pub fn __formula_parses(text: &str) -> bool {
    let ok = formula::parse::parse(text).is_ok();
    let _ = formula::translate::translate(text, 1, 1, &|_| false);
    let _ = formula::translate::translate(text, -1, -1, &|_| false);
    ok
}

/// The SpreadsheetML main namespace (Transitional).
pub const SML_NS: &str = ooxml_schema::sml::NS_X;

/// ADR-0040: the one door for `ooxml-xlsx-oracles`. Not a stable API.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod test_support {
    // Re-exports for `ooxml-xlsx-oracles`; each module mirrors its library path.
    pub use crate::*;
    pub mod images { pub use crate::images::MAX_EMU; }
    pub mod workbook { pub use crate::workbook::*; }
    pub mod mutant_hooks { pub use crate::mutant_hooks::*; }
    pub mod sheet_ops { pub use crate::sheet_ops::*; }
    pub mod registry { pub use crate::registry::*; }
    pub mod mutant_env { pub use crate::mutant_env::*; }
    pub mod reference { pub use crate::reference::*; }
    pub mod error { pub use crate::error::*; }
    pub mod read_counts { pub use crate::read_counts::*; }
    pub mod census { pub use crate::census::*; }
    pub mod rebase { pub use crate::rebase::*; }
    pub mod worksheet { pub use crate::worksheet::*; }
    pub mod tables { pub use crate::tables::*; }
    pub mod comments { pub use crate::comments::*; }
    pub mod formula { pub use crate::formula::*; }
    pub mod sheet_chunks { pub use crate::sheet_chunks::*; }
    pub mod edit { pub use crate::edit::*; }
    pub mod cell_state { pub use crate::cell_state::*; }
    pub mod read_range { pub use crate::read_range::*; }
    pub mod index { pub use crate::index::*; }
    pub mod charts { pub use crate::charts::*; }
    pub mod journal {
        pub use crate::journal::*;
        pub mod commit { pub use crate::journal::commit::*; }
        pub mod copy { pub use crate::journal::copy::*; }
        pub mod ids { pub use crate::journal::ids::*; }
        pub mod op { pub use crate::journal::op::*; }
        pub mod public { pub use crate::journal::public::*; }
        pub mod rebase { pub use crate::journal::rebase::*; }
        pub mod state { pub use crate::journal::state::*; }
        pub mod replay { pub use crate::journal::replay::*; }
        pub mod project { pub use crate::journal::project::*; }
        pub mod truncate { pub use crate::journal::truncate::*; }
        pub mod sheets { pub use crate::journal::sheets::*; }
        pub mod splice { pub use crate::journal::splice::*; }
        pub mod structural { pub use crate::journal::structural::*; }
        pub mod view { pub use crate::journal::view::*; }
        pub mod normalized { pub use crate::journal::normalized::*; }
        pub mod range_writes { pub use crate::journal::range_writes::*; }
    }
}
