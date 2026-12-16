//! ADR-0018 L44, #253. Coordinates here are zero-based, offsets are EMU.
use super::*;

// Fixed 96 dpi profile measured in Excel. Quantize each row before summing.
fn height(pt: &str) -> Option<u64> {
    let pixels = (4.0 * pt.trim().parse::<f64>().ok()? / 3.0).floor();
    (pixels >= 1.0).then_some(pixels as u64)?.checked_mul(9525)
}

fn visible(node: &RawNode, flag: &'static str) -> bool {
    node.attr(attr(flag))
        .is_none_or(|value| ooxml_core::value::parse_bool(value.trim()) == Some(false))
}

/// A run begins at each key. An unknown height blocks only shapes crossing it.
/// Past the old last row the default applies to rows added at the bottom.
pub(super) struct RowHeights(BTreeMap<u32, Option<u64>>);

impl RowHeights {
    pub(super) fn read(sheet: &RawNode) -> Option<Self> {
        let mut formats = sheet.elements().filter(|n| n.is(tag("sheetFormatPr")));
        let format = formats.next();
        let default = format.and_then(|n| height(n.attr(attr("defaultRowHeight"))?));
        let visible_default = format.is_none_or(|n| visible(n, "zeroHeight"));
        let gap = if visible_default { default } else { None };
        let mut runs = BTreeMap::from([(0, gap)]);
        let mut data = sheet.elements().filter(|n| n.is(tag("sheetData")));
        let mut previous = None;
        for row in data.next()?.elements().filter(|n| n.is(tag("row"))) {
            let index = xml_row(row, "worksheet").ok()?;
            if previous.is_some_and(|last| last >= index) {
                return None;
            }
            previous = Some(index);
            let value = if visible(row, "hidden")
                && (visible_default || row.attr(attr("hidden")).is_some())
            {
                row.attr(attr("ht")).map_or(default, height)
            } else {
                None
            };
            if value != gap {
                runs.insert(index, value);
                runs.insert(index + 1, gap);
            }
        }
        (formats.next().is_none() && data.next().is_none()).then_some(Self(runs))
    }

    fn run(&self, row: u32, end: u32) -> Option<(u64, u32)> {
        let height = (*self.0.range(..=row).next_back()?.1)?;
        let next = self.0.range(row + 1..end).next().map_or(end, |(&i, _)| i);
        Some((height, next))
    }

    pub(super) fn clamp(
        &self,
        band: Band,
        (from, start): (u32, u64),
        (to, finish): (u32, u64),
    ) -> Option<(u32, u64)> {
        let survivor = band.at + band.count;
        if survivor >= MAX_ROWS
            || to < survivor
            || to >= MAX_ROWS
            || start >= self.run(from, MAX_ROWS)?.0
            || finish >= self.run(to, MAX_ROWS)?.0
        {
            return None;
        }
        let mut size = finish;
        let mut row = from;
        while row < to {
            let (height, next) = self.run(row, to)?;
            size = size.checked_add(height.checked_mul(u64::from(next - row))?)?;
            row = next;
        }
        size = size.checked_sub(start)?;

        // Walk in original coordinates, including the newly defaulted tail.
        row = survivor;
        let end = MAX_ROWS + band.count;
        while row < end {
            let (height, next) = self.run(row, end)?;
            let whole = size / height;
            if whole < u64::from(next - row) {
                return Some((row - band.count + whole as u32, size % height));
            }
            size -= height * u64::from(next - row);
            row = next;
        }
        None
    }
}
