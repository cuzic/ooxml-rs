use super::*;

mirror!(BorderStyle => docx::BorderStyle {
    Nil = "nil",
    None = "none",
    Single = "single",
    Thick = "thick",
    Double = "double",
    Dotted = "dotted",
    Dashed = "dashed",
    DotDash = "dotDash",
    DotDotDash = "dotDotDash",
    Triple = "triple",
    ThinThickSmallGap = "thinThickSmallGap",
    ThickThinSmallGap = "thickThinSmallGap",
    ThinThickThinSmallGap = "thinThickThinSmallGap",
    ThinThickMediumGap = "thinThickMediumGap",
    ThickThinMediumGap = "thickThinMediumGap",
    ThinThickThinMediumGap = "thinThickThinMediumGap",
    ThinThickLargeGap = "thinThickLargeGap",
    ThickThinLargeGap = "thickThinLargeGap",
    ThinThickThinLargeGap = "thinThickThinLargeGap",
    Wave = "wave",
    DoubleWave = "doubleWave",
    DashSmallGap = "dashSmallGap",
    DashDotStroked = "dashDotStroked",
    ThreeDEmboss = "threeDEmboss",
    ThreeDEngrave = "threeDEngrave",
    Outset = "outset",
    Inset = "inset",
});
mirror!(ShadingPattern => docx::ShadingPattern {
    Nil = "nil",
    Clear = "clear",
    Solid = "solid",
    HorzStripe = "horzStripe",
    VertStripe = "vertStripe",
    ReverseDiagStripe = "reverseDiagStripe",
    DiagStripe = "diagStripe",
    HorzCross = "horzCross",
    DiagCross = "diagCross",
    ThinHorzStripe = "thinHorzStripe",
    ThinVertStripe = "thinVertStripe",
    ThinReverseDiagStripe = "thinReverseDiagStripe",
    ThinDiagStripe = "thinDiagStripe",
    ThinHorzCross = "thinHorzCross",
    ThinDiagCross = "thinDiagCross",
    Pct5 = "pct5",
    Pct10 = "pct10",
    Pct12 = "pct12",
    Pct15 = "pct15",
    Pct20 = "pct20",
    Pct25 = "pct25",
    Pct30 = "pct30",
    Pct35 = "pct35",
    Pct37 = "pct37",
    Pct40 = "pct40",
    Pct45 = "pct45",
    Pct50 = "pct50",
    Pct55 = "pct55",
    Pct60 = "pct60",
    Pct62 = "pct62",
    Pct65 = "pct65",
    Pct70 = "pct70",
    Pct75 = "pct75",
    Pct80 = "pct80",
    Pct85 = "pct85",
    Pct87 = "pct87",
    Pct90 = "pct90",
    Pct95 = "pct95",
});
mirror!(Layout => docx::TableLayout { Autofit = "autofit", Fixed = "fixed" });
mirror!(Alignment => docx::TableAlignment { Left = "left", Center = "center", Right = "right" });
mirror!(Vertical => docx::CellVAlign { Top = "top", Center = "center", Bottom = "bottom" });
mirror!(Merge => docx::CellMerge { Restart = "restart", Continue = "continue" });
mirror!(Rule => docx::RowHeightRule { Auto = "auto", AtLeast = "atLeast", Exact = "exact" });

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
enum Width {
    Auto { size: Option<u32> },
    Nil {},
    Dxa { size: Twips },
    Pct { size: u32 },
}

impl Width {
    fn value(&self) -> docx::TableWidth {
        match self {
            Self::Auto { size: None | Some(0) } => docx::TableWidth::Auto,
            Self::Auto { size: Some(n) } => docx::TableWidth::AutoSized(*n),
            Self::Nil {} => docx::TableWidth::Nil,
            Self::Dxa { size } => docx::TableWidth::Dxa(size.0 as u32),
            Self::Pct { size } => docx::TableWidth::Pct(*size),
        }
    }
}

macro_rules! records {
    ($($name:ident { $($key:ident: $ty:ty),* $(,)? })*) => {$(
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        #[cfg_attr(test, derive(schemars::JsonSchema))]
        pub struct $name { $($key: $ty),* }
    )*};
}

records! {
    Table {
        width: Option<Width>, column_widths: Vec<PageDim>, layout: Option<Layout>,
        alignment: Option<Alignment>, indent: Option<Width>, margins: Option<Margins>,
        borders: Option<TableBorders>, rows: Vec<Row>,
    }
    Row { height: Option<Height>, header: bool, cant_split: bool, cells: Vec<Cell> }
    Height { value: Twips, rule: Rule }
    Cell {
        width: Option<Width>, span: Number<1, 16384>, v_merge: Option<Merge>,
        shading: Option<Shade>, v_align: Option<Vertical>, margins: Option<Margins>,
        borders: Option<CellBorders>, blocks: Vec<Block>,
    }
    Margins { top: Option<Width>, left: Option<Width>, bottom: Option<Width>, right: Option<Width> }
    Shade { r#type: ShadingPattern, color: String, fill: String }
    Border { style: BorderStyle, size: Number<0, 96>, space: Number<0, 31>, color: String }
    TableBorders {
        top: Option<Border>, left: Option<Border>, bottom: Option<Border>, right: Option<Border>,
        inside_horizontal: Option<Border>, inside_vertical: Option<Border>,
    }
    CellBorders {
        top: Option<Border>, left: Option<Border>, bottom: Option<Border>, right: Option<Border>,
        diagonal_down: Option<Border>, diagonal_up: Option<Border>,
    }
}

impl Margins {
    fn value(&self) -> docx::CellMargins {
        docx::CellMargins {
            top: self.top.as_ref().map(Width::value), left: self.left.as_ref().map(Width::value),
            bottom: self.bottom.as_ref().map(Width::value), right: self.right.as_ref().map(Width::value),
        }
    }
}

fn side(b: &Option<Border>, path: &str, name: &str) -> Result<Option<docx::Border>> {
    b.as_ref().map(|b| Ok(docx::Border {
        style: b.style.docx(), size: b.size.0 as u8, space: b.space.0 as u32,
        color: color(&b.color, &format!("{path}/borders/{name}/color"))?,
    })).transpose()
}

impl Table {
    // Upstream src/file/table/table.ts:155-157 avoids a lone restart.
    // Walk the next row once by grid column, since cell indices may differ.
    fn check_restarts(&self, i: usize, path: &str) -> Result<()> {
        let mut below = self.rows.get(i + 1).into_iter().flat_map(|row| &row.cells);
        let mut next_col = 0;
        let mut col = 0;
        for (j, cell) in self.rows[i].cells.iter().enumerate() {
            if matches!(cell.v_merge, Some(Merge::Restart)) {
                let found = below.find(|c| {
                    let start = next_col;
                    next_col += c.span.0;
                    start >= col
                });
                if !found.is_some_and(|c| next_col == col + cell.span.0
                    && c.span.0 == cell.span.0 && matches!(c.v_merge, Some(Merge::Continue)))
                {
                    return Err(invalid(&format!("{path}/rows/{i}/cells/{j}/vMerge"),
                        "restart needs a continuation at the same column and span in the next row"));
                }
            }
            col += cell.span.0;
        }
        Ok(())
    }

    pub fn spec(&self, path: &str) -> Result<docx::TableSpec> {
        let mut t = docx::TableSpec::default();
        t.width = self.width.as_ref().map(Width::value);
        t.column_widths = self.column_widths.iter().map(|w| w.0 as u32).collect();
        t.layout = self.layout.map(Layout::docx);
        t.alignment = self.alignment.map(Alignment::docx);
        t.indent = self.indent.as_ref().map(Width::value);
        t.cell_margins = self.margins.as_ref().map(Margins::value);
        if let Some(b) = &self.borders {
            t.borders = Some(docx::TableBorders {
                top: side(&b.top, path, "top")?, left: side(&b.left, path, "left")?,
                bottom: side(&b.bottom, path, "bottom")?, right: side(&b.right, path, "right")?,
                inside_h: side(&b.inside_horizontal, path, "insideHorizontal")?,
                inside_v: side(&b.inside_vertical, path, "insideVertical")?,
            });
        }
        for (i, row) in self.rows.iter().enumerate() {
            // Leave malformed row widths to G3 (InconsistentGrid).
            if row.cells.iter().map(|c| c.span.0).sum::<i64>() == self.column_widths.len() as i64 {
                self.check_restarts(i, path)?;
            }
            let r = t.rows.push_mut(docx::RowSpec::default());
            r.height = row.height.as_ref().map(|h| (h.value.0 as u32, h.rule.docx()));
            r.header = row.header;
            r.cant_split = row.cant_split;
            for (j, cell) in row.cells.iter().enumerate() {
                let path = &format!("{path}/rows/{i}/cells/{j}");
                let c = r.cells.push_mut(docx::CellSpec::default());
                c.width = cell.width.as_ref().map(Width::value);
                c.span = cell.span.0 as u32;
                c.v_merge = cell.v_merge.map(Merge::docx);
                c.v_align = cell.v_align.map(Vertical::docx);
                c.margins = cell.margins.as_ref().map(Margins::value);
                if let Some(s) = &cell.shading {
                    c.shading = Some(docx::Shading {
                        pattern: s.r#type.docx(), color: color(&s.color, &format!("{path}/shading/color"))?,
                        fill: color(&s.fill, &format!("{path}/shading/fill"))?,
                    });
                }
                if let Some(b) = &cell.borders {
                    c.borders = Some(docx::CellBorders {
                        top: side(&b.top, path, "top")?, left: side(&b.left, path, "left")?,
                        bottom: side(&b.bottom, path, "bottom")?, right: side(&b.right, path, "right")?,
                        tl2br: side(&b.diagonal_down, path, "diagonalDown")?,
                        tr2bl: side(&b.diagonal_up, path, "diagonalUp")?,
                        ..Default::default()
                    });
                }
            }
        }
        Ok(t)
    }

    pub fn cells(&self) -> impl DoubleEndedIterator<Item = (usize, usize, &[Block])> {
        self.rows.iter().enumerate().flat_map(|(i, r)| {
            r.cells.iter().enumerate().map(move |(j, c)| (i, j, c.blocks.as_slice()))
        })
    }
}
