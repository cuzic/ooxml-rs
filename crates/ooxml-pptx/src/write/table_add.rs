//! Slide-local table creation (G2): `SlideMut::add_table`.
//!
//! A new `p:graphicFrame` holding an unstyled `a:tbl`, appended at the end
//! of `p:spTree` (top of z-order) like [`SlideMut::add_text_box`]. The
//! cells are edited afterwards through [`ShapeMut::table_cell_mut`] and
//! the structure through [`TableMut`](super::TableMut).

use core::fmt::NumBuffer;

use ooxml_core::{ElementSpec, LensMut, NsDecl, RegistryPlan};
use ooxml_schema::{dml, pml};

use super::shape_properties::{validate_rect, write_box};
use super::text_box::{direct_child, has_shape};
use super::{EditPart, Guard, ShapeMut, SheetId, SlideMut, node_at};
use crate::error::{Error, Result};
use crate::names::{A_NS, TABLE_URI};
use crate::refs::SlideRefs;
use crate::resolve::Rect;
use crate::slides::next_shape_id_in_part;

/// Maximum rows or columns of a created table: a practical limit set by the
/// issue #682 spec to keep creation time down (ADR-0013 sets none, and the
/// schema leaves `a:tr` and `a:gridCol` unbounded).
const MAX_ROWS_COLS: usize = 1000;

impl SlideMut<'_> {
    /// Adds an unstyled `rows` × `cols` table at the front of this slide's
    /// z-order. The rectangle is in EMU; each column gets
    /// `rect.cx / cols` EMU and each row `rect.cy / rows` EMU, with the
    /// remainder on the last column and row.
    ///
    /// The frame is `p:nvGraphicFramePr` (`p:cNvPr` named `Table {id-1}`,
    /// `p:cNvGraphicFramePr/a:graphicFrameLocks noGrp="1"`, `p:nvPr`),
    /// `p:xfrm` from `rect`, and `a:graphic/a:graphicData` (the table URI)
    /// holding `a:tbl`: an empty `a:tblPr` (no style, no flags), `cols`
    /// `a:gridCol`, and `rows` `a:tr`, each cell with an `a:txBody`
    /// (empty `a:bodyPr`, `a:lstStyle`, one `a:p`) and an empty `a:tcPr`.
    /// The returned [`ShapeMut`] supports [`ShapeMut::table_mut`] and
    /// [`ShapeMut::table_cell_mut`] directly.
    ///
    /// Errors include [`Error::ValueOutOfRange`] for an invalid rectangle,
    /// for 0 or more than 1000 rows or columns, and when the rectangle is
    /// too small for the grid (a column or row would be 0 EMU), and
    /// [`Error::ShapeIdsExhausted`]. An unreadable comment part, a missing
    /// or ambiguous shape tree, or an indeterminate z-order also refuses
    /// before the slide changes.
    pub fn add_table(&mut self, rect: Rect, rows: usize, cols: usize) -> Result<ShapeMut<'_>> {
        insert_table(
            &mut self.doc,
            &self.refs,
            &self.table_styles,
            &mut *self.tables,
            SheetId::Slide(self.info.slide_id),
            rect,
            rows,
            cols,
        )
    }
}

/// Adds an unstyled table at the front of a slide's or layout's z-order.
/// Shared by [`SlideMut::add_table`] and [`LayoutMut::add_table`].
#[expect(clippy::too_many_arguments)]
pub(crate) fn insert_table<'s>(
    doc: &'s mut EditPart<'_>,
    refs: &SlideRefs,
    styles: &'s [String],
    tables: &'s mut super::table::TableSession,
    sheet: SheetId,
    rect: Rect,
    rows: usize,
    cols: usize,
) -> Result<ShapeMut<'s>> {
    validate_rect(rect)?;
    if rows == 0 || rows > MAX_ROWS_COLS {
        return Err(Error::ValueOutOfRange { what: "table rows" });
    }
    if cols == 0 || cols > MAX_ROWS_COLS {
        return Err(Error::ValueOutOfRange { what: "table columns" });
    }
    // Both are at most 1000, so the casts are exact.
    let (rows, cols) = (rows as i64, cols as i64);
    if rect.cx / cols == 0 {
        return Err(Error::ValueOutOfRange { what: "table column width" });
    }
    if rect.cy / rows == 0 {
        return Err(Error::ValueOutOfRange { what: "table row height" });
    }

    let mut staged = doc.clone();
    let EditPart::Package { package, name, .. } = &mut *doc else {
        unreachable!("table creation always edits a package part");
    };
    let id = next_shape_id_in_part(package, name)?;

    let root = staged.root();
    let csld = direct_child::<pml::CommonSlideData>(root)?;
    let tree =
        direct_child::<pml::ShapeTree>(node_at(root, &[csld]).expect("direct child exists"))?;
    let shape_path = {
        let mut tree = staged.lens_mut_at::<pml::ShapeTree>(&[csld, tree])?;
        let mut frame = tree.insert_with_ns::<pml::GraphicFrame>(&[NsDecl::new("a", A_NS)])?;
        fill_table(&mut frame, id, rect, rows, cols)?;
        frame.path().to_vec()
    };
    // As in `add_text_box`: the ranked append may place the new frame
    // before an AC whose interval covers both the shape and extension
    // slots. A shape in any such branch would still draw above it.
    let following = &node_at(staged.root(), &[csld, tree])
        .expect("shape tree exists")
        .children()[shape_path[2] + 1..];
    if following
        .iter()
        .filter_map(|item| item.as_element())
        .any(has_shape)
    {
        return Err(ooxml_core::Error::UnresolvedSibling(pml::ShapeTree::QNAME).into());
    }

    let mut plan = RegistryPlan::new(package);
    plan.stage_part(package, name, staged)?;
    package.apply(plan)?;

    Ok(ShapeMut {
        doc: doc.reborrow(),
        sheet,
        path: shape_path,
        guard: Guard::new(refs, &[id]),
        styles,
        tables,
    })
}

fn fill_table(
    frame: &mut LensMut<'_, pml::GraphicFrame>,
    id: u32,
    rect: Rect,
    rows: i64,
    cols: i64,
) -> Result<()> {
    let mut nonvisual = frame.insert::<pml::NonVisualGraphicFrameProperties>()?;
    let mut identity = nonvisual.insert::<pml::NonVisualDrawingProperties>()?;
    identity.set_attr(
        pml::NonVisualDrawingProperties::ATTR_ID,
        id.format_into(&mut NumBuffer::new()),
    )?;
    identity.set_attr(
        pml::NonVisualDrawingProperties::ATTR_NAME,
        &format!("Table {}", id - 1),
    )?;
    nonvisual
        .insert::<pml::NonVisualGraphicFrameDrawingProperties>()?
        .insert::<dml::GraphicFrameLocks>()?
        .set_attr(dml::GraphicFrameLocks::ATTR_NO_GRP, "1")?;
    nonvisual.insert::<pml::ApplicationNonVisualDrawingProperties>()?;

    write_box::<_, dml::Offset, dml::Extents>(&mut frame.insert::<pml::Transform>()?, rect)?;

    let mut graphic = frame.insert::<dml::Graphic>()?;
    let mut data = graphic.insert::<dml::GraphicData>()?;
    data.set_attr(dml::GraphicData::ATTR_URI, TABLE_URI)?;
    let mut tbl = data.insert::<dml::Table>()?;
    tbl.insert::<dml::TableProperties>()?;

    let mut buf = NumBuffer::new();
    {
        let mut grid = tbl.insert::<dml::TableGrid>()?;
        let (base, rem) = (rect.cx / cols, rect.cx % cols);
        // `insert_at` at the end keeps creation linear: `insert` re-scans
        // every sibling per child (quadratic for large grids), while the
        // grid starts empty so index `c` is always the append position.
        for c in 0..cols {
            let w = if c + 1 == cols { base + rem } else { base };
            grid
                .insert_at::<dml::GridColumn>(c as usize)?
                .set_attr(dml::GridColumn::ATTR_W, w.format_into(&mut buf))?;
        }
    }
    {
        let (base, rem) = (rect.cy / rows, rect.cy % rows);
        // Rows append after `tblPr` + `tblGrid`, so `rows_base + r` is the
        // end; cells append into an empty row, so `c` is the end. Same
        // output as `insert`, without the per-child sibling scan.
        let rows_base = tbl.node().children().len();
        for r in 0..rows {
            let h = if r + 1 == rows { base + rem } else { base };
            let mut tr = tbl.insert_at::<dml::TableRow>(rows_base + r as usize)?;
            tr.set_attr(dml::TableRow::ATTR_H, h.format_into(&mut buf))?;
            for c in 0..cols {
                let mut tc = tr.insert_at::<dml::TableCell>(c as usize)?;
                let mut body = tc.insert::<dml::TextBody>()?;
                body.insert::<dml::BodyProperties>()?;
                body.insert::<dml::ListStyle>()?;
                body.insert::<dml::Paragraph>()?;
                tc.insert::<dml::TableCellProperties>()?;
            }
        }
    }
    Ok(())
}
