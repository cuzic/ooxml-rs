//! G1–G8 creation oracle (issue #700): one deck built with the new
//! creation APIs, read back by python-pptx in `check.py`
//! `check_creation`. Covers `add_picture`, `add_shape`, `add_table`,
//! `set_background` (solid and picture, slide and layout),
//! `add_section`, `add_slide_number`, `set_slide_size`, `add_layout` and
//! `add_placeholder` (all seven kinds) with a slide that inherits
//! the layout rects.

use std::path::Path;

use ooxml_pptx::{ColorSpec, PlaceholderKind, Presentation, Rect, SlideBackground, WriteColor};
use ooxml_schema::dml::ShapeTypeValues;

pub const NAME: &str = "g1-g8-creation";
pub const LAYOUT_NAME: &str = "Oracle G8";
pub const SECTION_NAME: &str = "Oracle Section";

/// 4:3, distinct from the 16:9 template default.
pub const SIZE: (i64, i64) = (9_144_000, 6_858_000);

// Layout placeholder rects, all inside the 4:3 slide.
pub const TITLE_RECT: Rect = Rect { x: 100_000, y: 100_000, cx: 8_000_000, cy: 1_000_000 };
pub const BODY_RECT: Rect = Rect { x: 100_000, y: 1_200_000, cx: 8_000_000, cy: 3_000_000 };
pub const PIC_RECT: Rect = Rect { x: 100_000, y: 4_300_000, cx: 2_000_000, cy: 1_500_000 };
pub const CHART_RECT: Rect = Rect { x: 2_200_000, y: 4_300_000, cx: 2_000_000, cy: 1_500_000 };
pub const TABLE_PH_RECT: Rect = Rect { x: 4_300_000, y: 4_300_000, cx: 2_000_000, cy: 1_500_000 };
pub const MEDIA_RECT: Rect = Rect { x: 6_400_000, y: 4_300_000, cx: 2_000_000, cy: 1_500_000 };
pub const SLDNUM_RECT: Rect = Rect { x: 8_000_000, y: 6_200_000, cx: 1_000_000, cy: 500_000 };

// Slide 1 (Blank) content rects.
pub const PIC_SHAPE_RECT: Rect = Rect { x: 100_000, y: 100_000, cx: 2_000_000, cy: 2_000_000 };
pub const SHAPE_RECT: Rect = Rect { x: 2_200_000, y: 100_000, cx: 2_000_000, cy: 2_000_000 };
pub const TABLE_SHAPE_RECT: Rect = Rect { x: 4_300_000, y: 100_000, cx: 3_000_000, cy: 2_000_000 };

/// A valid 1×1 transparent PNG (67 bytes, correct CRCs) so Pillow
/// (via python-pptx) accepts it, unlike the zero-CRC fixtures.
pub const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
    0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 10, 73, 68, 65, 84, 120, 156, 99, 0, 1, 0, 0, 5, 0, 1,
    13, 10, 45, 180, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn solid(r: u8, g: u8, b: u8) -> SlideBackground {
    SlideBackground::Solid(ColorSpec::from(WriteColor::Rgb([r, g, b])))
}

pub fn write(out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut deck = Presentation::new()?;
    deck.set_slide_size(SIZE.0, SIZE.1)?;
    let layout = deck.add_layout(0, LAYOUT_NAME)?;
    {
        let mut l = deck.layout_mut(&layout)?;
        l.add_placeholder(PlaceholderKind::Title, TITLE_RECT, None, None)?;
        l.add_placeholder(PlaceholderKind::Body, BODY_RECT, None, None)?;
        l.add_placeholder(PlaceholderKind::Picture, PIC_RECT, None, None)?;
        l.add_placeholder(PlaceholderKind::Chart, CHART_RECT, None, None)?;
        l.add_placeholder(PlaceholderKind::Table, TABLE_PH_RECT, None, None)?;
        l.add_placeholder(PlaceholderKind::Media, MEDIA_RECT, None, None)?;
        l.add_placeholder(PlaceholderKind::SlideNumber, SLDNUM_RECT, None, None)?;
        l.set_background(Some(SlideBackground::Picture(PNG.to_vec())))?;
    }
    // Slide 0 inherits the new layout's placeholders; the slide number
    // (skipped by add_slide) is added explicitly and inherits too.
    let ours = deck
        .layouts()?
        .into_iter()
        .find(|l| l.name.as_deref() == Some(LAYOUT_NAME))
        .ok_or("new layout missing")?;
    {
        let mut slide = deck.add_slide(&ours, None)?;
        slide.add_slide_number(None)?;
        slide.set_background(Some(solid(255, 0, 0)))?;
    }
    // Slide 1 (Blank) carries the slide-level creations.
    let blank = deck
        .layouts()?
        .into_iter()
        .find(|l| l.layout_type.as_deref() == Some("blank"))
        .ok_or("no blank layout")?;
    {
        let mut slide = deck.add_slide(&blank, None)?;
        slide.add_picture(PIC_SHAPE_RECT, PNG)?;
        let mut shape = slide.add_shape(SHAPE_RECT, ShapeTypeValues::Ellipse)?;
        shape.set_fill(ooxml_pptx::ShapeFill::Solid(WriteColor::Rgb([0, 0, 255]).into()))?;
        drop(shape);
        let mut table = slide.add_table(TABLE_SHAPE_RECT, 2, 3)?;
        for (r, c) in [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)] {
            table.table_cell_mut(r, c)?.set_text(&format!("R{r}C{c}"))?;
        }
        drop(table);
        slide.set_background(Some(SlideBackground::Picture(PNG.to_vec())))?;
    }
    deck.add_section(SECTION_NAME, 1)?;
    deck.save(out.join(format!("{NAME}.pptx")))?;
    // The expected image bytes for check.py (avoids duplicating them).
    std::fs::write(out.join(format!("{NAME}.png")), PNG)?;
    Ok(())
}
