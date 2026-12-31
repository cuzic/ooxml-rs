/* Adapted from PptxGenJS v4.0.1, src/gen-tables.ts
The MIT License (MIT)

Copyright (c) 2015-2022 Brent Ely

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
*/
import { check, options, PptxGenJSCompatError, tableObject } from './normalize.mjs';

const api = 'slide.addTable';
const EMU = 914400;
// PptxGenJS v4.0.1 src/gen-utils.ts:74-89
const inches = n => n > 100 ? n : Math.round(n * EMU);

// src/gen-tables.ts:21-22,355-364. Character width uses the cell font
// or 12pt, even when the table font is larger (src/core-enums.ts:23).
function lines(cell, width, weight) {
  const limit = Math.floor(width / 12700 * EMU) / ((cell.options?.fontSize || 12) / (2.3 + weight));
  const result = [];
  // src/gen-objects.ts:774-790; src/gen-tables.ts:56-109,117-162.
  // Each run starts a new estimated line. A space belongs to the
  // preceding word, and an oversized first word emits an empty line.
  // src/gen-tables.ts:56-62,80-94. An empty array stringifies to ''
  // and enters the whitespace branch before the array branch.
  const runs = Array.isArray(cell.text) && cell.text.length
    ? cell.text : [{ text: String(cell.text || '').trim() }];
  for (const run of runs) {
    if (typeof run.text !== 'string') continue;
    const parts = run.text.includes('\n') ? run.text.split('\n') : [run.text.trim()];
    for (const part of parts) {
      const words = part.split(' ');
      let line = '';
      for (const [i, word] of words.entries()) {
        const token = word + (i + 1 < words.length ? ' ' : '');
        if (line.length + token.length > limit) {
          result.push(line ? { text: line, options: { ...run.options, breakLine: false } } : null);
          line = '';
        }
        line += token;
      }
      result.push({ text: line, options: parts.length > 1 ? { ...run.options, breakLine: true } : run.options });
    }
  }
  return result;
}

// src/gen-tables.ts:319-334. A scalar cell margin has no indexed
// sides. The table margin is expanded first (src/gen-objects.ts:830-831).
function margins(row, margin = [0.05, 0.1, 0.05, 0.1]) {
  const maxima = [0, 0, 0];
  for (const cell of row) {
    const m = cell.options?.margin;
    const convert = m?.[0] >= 1 ? n => Math.round(n * 12700) : inches;
    for (const side of [0, 2]) {
      const own = convert(m?.[side]);
      const fallback = convert(typeof margin === 'number' ? margin : margin[side]);
      if (own > maxima[side]) maxima[side] = own;
      else if (fallback > maxima[side]) maxima[side] = fallback;
    }
  }
  return maxima[0] + maxima[2];
}

export function tablePages(rows, input, size) {
  const o = options(api, input);
  // src/gen-objects.ts:847-854,962,970. Only typed options enter the contract.
  for (const key of ['autoPage', 'autoPageRepeatHeader']) {
    if (o[key] !== undefined && typeof o[key] !== 'boolean') {
      throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, key, o[key]);
    }
  }
  for (const key of ['autoPageLineWeight', 'autoPageCharWeight', 'autoPageHeaderRows', 'autoPageSlideStartY']) {
    if (o[key] !== undefined) check(Number.isFinite(o[key]), api, key, o[key]);
  }
  const count = o.autoPageHeaderRows ?? 1;
  check(Number.isInteger(count) && count >= 0, api, 'autoPageHeaderRows', count);
  const start = o.autoPageSlideStartY;
  if (start !== undefined) check(start >= 0 && inches(start) <= 2147483647, api, 'autoPageSlideStartY', start);
  const table = tableObject(rows, o, size);
  if (!o.autoPage) return [table];

  const weight = Math.max(-1, Math.min(1, o.autoPageLineWeight ?? 0));
  const headers = o.autoPageRepeatHeader ? rows.slice(0, count) : [];
  const pages = [];
  let page = [];
  let bytes = 0;
  // src/gen-objects.ts:965-982. Validate each fragment before recording.
  // Bound expansion from repeated headers by the v1 plan byte limit.
  function finish() {
    const part = page.length ? tableObject(page, {
      ...o, autoPage: false, y: pages.length ? inches(start || 0.5) : o.y,
      // src/gen-objects.ts:981-982, src/gen-xml.ts:259-268. Each page
      // restarts at index zero. A repeated header can add an extra row.
      rowH: Array.isArray(o.rowH)
        ? page.map((_, i) => o.rowH[i] ?? (Number(o.rowH) || 0))
        : o.rowH,
    }, size) : null;
    bytes += new TextEncoder().encode(JSON.stringify(part)).length;
    check(bytes <= 16 * 1024 * 1024, api, 'autoPage', true);
    pages.push(part);
  }
  // src/gen-tables.ts:188-214,241-249; src/core-enums.ts:30.
  const h = o.h === undefined ? 0 : table.rect.cy;
  const y = table.rect.y;
  function capacity() {
    const bottom = h || size.cy;
    if (pages.length === 0) return bottom - (y || EMU / 2) - EMU / 2;
    if (pages.length > 1) {
      if (start !== undefined) return bottom - inches(start + 0.5);
      if (y) return Math.max(h, bottom - inches(Math.min(y / EMU, 0.5) + 0.5));
    }
    return bottom - inches(start || 0.5) - EMU / 2;
  }

  // src/gen-tables.ts:258-295,358-364. The upstream colspan filter
  // sums all remaining widths, including columns beyond the span.
  const cols = table.grid.length;
  const widths = Array.isArray(o.colW) && o.colW.length === cols
    ? o.colW : Array(cols).fill(table.rect.cx / EMU / cols);
  let used = 0;
  for (const source of rows) {
    if (!source.length) { page.push([]); continue; }
    const row = source.map(cell => typeof cell === 'object' ? cell : { text: String(cell) });
    used += margins(row, o.margin);
    // src/gen-tables.ts:342-355,416-418; src/core-enums.ts:14.
    const height = Math.max(0, ...row.map(({ options: c }) => c?.rowspan ? 0
      : inches((c?.fontSize || o.fontSize || 12) * (1.67 + weight) / 100)));
    const columns = row.map((cell, i) => lines(cell, cell.options?.colspan
      ? widths.slice(i).reduce((a, b) => a + b, 0) : widths[i], o.autoPageCharWeight ?? 0));
    const blank = () => row.map(cell => ({ options: cell.options, text: [] }));
    let fragment = blank();
    // src/gen-tables.ts:408-491. Stop immediately after the final
    // available line, even mid-cycle. Only the last column charges height.
    let remaining = columns.reduce((sum, col) => sum + col.length, 0);
    for (let step = 0; step === 0 || remaining; step++) {
      const i = step % row.length;
      if (used + height > capacity()) {
        if (fragment.some(c => c.text.length)) page.push(fragment);
        // src/gen-tables.ts:449-463. Original headers have no _lineHeight.
        finish();
        page = headers.slice();
        fragment = blank();
        used = 0;
      }
      const line = columns[i][Math.floor(step / row.length)];
      if (line !== undefined) remaining--;
      if (line) fragment[i].text.push(line);
      else if (line === undefined && !fragment[i].text.length) fragment[i].text.push({ text: '' });
      if (i === row.length - 1) used += height;
    }
    // src/gen-tables.ts:80 skips numeric runs when estimating lines.
    // Keep their links for completed-deck validation only after splitting,
    // so even an otherwise empty fragment cannot create another page.
    for (const [i, cell] of row.entries()) {
      if (!Array.isArray(cell.text)) continue;
      for (const run of cell.text) {
        // Effective link as in normalize.mjs:680: the run's own link, else the cell's.
        const hyperlink = run.options?.hyperlink ?? cell.options?.hyperlink;
        if (typeof run.text === 'number' && hyperlink !== undefined) {
          fragment[i].text.push({ text: '', options: { hyperlink } });
        }
      }
    }
    page.push(fragment);
  }

  finish();
  return pages;
}
