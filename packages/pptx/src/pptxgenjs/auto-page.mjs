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

// Positions are [item index, offset in String(item text)], as recorded by
// tableCell's trace in normalize.mjs. The estimate below only decides where
// a cell is cut; the content always comes from the one normalized table.
const START = [-Infinity, 0];
const END = [Infinity, 0];
const cmp = (a, b) => a[0] - b[0] || a[1] - b[1];
const within = (at, lo, hi) => cmp(at, lo) >= 0 && cmp(at, hi) < 0;

// src/gen-tables.ts:16-171 (parseTextToLines). Returns the estimated lines
// of a raw cell as { at, words }. Character width uses the cell font or 12pt,
// even when the table font is larger (:22, src/core-enums.ts:23).
function lines(cell, width, weight) {
  const limit = Math.floor(width / 12700 * EMU) / ((cell.options?.fontSize || 12) / (2.3 + weight));
  const result = [];
  // :139-162. A word keeps its trailing space; an oversized first word
  // emits a line without words (:146-151).
  function wrap(item, piece, offset) {
    const words = piece.split(' ');
    let length = 0, count = 0, start = offset;
    for (const [k, word] of words.entries()) {
      const token = word + (k + 1 < words.length ? ' ' : '');
      if (length + token.length > limit) {
        result.push({ at: [item, start], words: count });
        length = count = 0;
        start = offset;
      }
      count++;
      length += token.length;
      offset += token.length;
    }
    result.push({ at: [item, start], words: count });
  }
  // :55-63. Whitespace (and an empty run array, which stringifies to '')
  // counts as one ' ' line; other scalar text is trimmed first.
  const { text } = cell;
  const lead = s => s.length - s.trimStart().length;
  let items;
  if (text && String(text).trim() === '') items = [[0, ' ', 0]];
  else if (typeof text === 'number' || typeof text === 'string') {
    const s = String(text || '');
    items = [[0, s.trim(), lead(s)]];
  } else items = text.map((run, i) => [i, run.text, 0]);
  for (const [item, s, base] of items) {
    // :78-109. Numeric runs have no lines; each '\n' piece keeps its
    // spaces (and a CR before the LF), a single piece is trimmed.
    if (typeof s !== 'string') continue;
    if (s.includes('\n')) {
      let offset = base;
      for (const piece of s.split('\n')) {
        wrap(item, piece, offset);
        offset += piece.length + 1;
      }
    } else wrap(item, s.trim(), base + lead(s));
  }
  return result;
}

// The part of a normalized cell between two positions. A run that
// straddles a cut is split into two runs with the same properties; a
// paragraph without runs goes to the page its start falls on.
function slice(cell, trace, lo, hi) {
  const paragraphs = [];
  for (const [p, { at, runs }] of trace.paragraphs.entries()) {
    const source = cell.paragraphs[p];
    const kept = [];
    for (const [k, [item, from]] of runs.entries()) {
      const run = source.runs[k];
      if (!run.text) {
        if (within([item, from], lo, hi)) kept.push({ ...run });
        continue;
      }
      const a = item > lo[0] ? 0 : item < lo[0] ? Infinity : Math.max(0, lo[1] - from);
      const b = item < hi[0] ? run.text.length : item > hi[0] ? 0 : Math.min(run.text.length, hi[1] - from);
      if (a < b) kept.push({ ...run, text: run.text.slice(a, b) });
    }
    if (kept.length || within(at, lo, hi)) paragraphs.push({ ...source, runs: kept });
  }
  // src/gen-tables.ts:472-477 pads a cell without lines with an empty run.
  // Here that is an empty paragraph: no run, so no inherited cell link. Its
  // bullet is falsy, so src/gen-xml.ts:930-935 writes marL/indent 0 and buNone.
  const padding = { align: trace.align, bullet: { none: true }, marL: 0, indent: 0, endPara: cell.paragraphs[0]?.endPara, runs: [] };
  return { ...cell, paragraphs: paragraphs.length ? paragraphs : [padding] };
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
  // `verbose` only logs the layout to the console (src/gen-tables.ts:64-163, 216-505, 549-724);
  // `false` is what ours does, and `true` asks for output ours does not write.
  if (o.verbose !== undefined && o.verbose !== false) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, 'verbose', o.verbose);
  for (const key of ['autoPageLineWeight', 'autoPageCharWeight', 'autoPageHeaderRows', 'autoPageSlideStartY']) {
    if (o[key] !== undefined) check(Number.isFinite(o[key]), api, key, o[key]);
  }
  const count = o.autoPageHeaderRows ?? 1;
  check(Number.isInteger(count) && count >= 0, api, 'autoPageHeaderRows', count);
  const start = o.autoPageSlideStartY;
  if (start !== undefined) check(start >= 0 && inches(start) <= 2147483647, api, 'autoPageSlideStartY', start);
  // src/gen-tables.ts:55-63,79-98: autoPage rebuilds a cell from the words of its text,
  // trimming a string cell's whole text before splitting it at line breaks (:60,81-82) and each
  // run without a line break (:92); a blank string stays a space (:56-58).
  const plain = v => v && typeof v === 'object' && [Object.prototype, null].includes(Object.getPrototypeOf(v));
  const trim = t => typeof t === 'string' && t.trim() !== '' ? t.trim() : t;
  const text = t => !Array.isArray(t) ? trim(t) : t.map(run =>
    plain(run) && typeof run.text === 'string' && !run.text.includes('\n') ? { ...run, text: run.text.trim() } : run);
  if (o.autoPage && Array.isArray(rows)) {
    rows = rows.map(row => !Array.isArray(row) ? row : row.map(cell =>
      cell && typeof cell === 'object' ? (plain(cell) ? { ...cell, text: text(cell.text) } : cell) : trim(cell)));
  }
  // The one normalization of runs, links, line breaks and formats.
  const trace = o.autoPage ? [] : undefined;
  // src/gen-tables.ts:275,293: on a named layout without w or colW, autoPage
  // sizes the columns from x and the margins instead (#990); not implemented.
  if (o.autoPage && size.named && o.w === undefined && !Object.hasOwn(o, 'colW')) {
    throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, 'autoPage', true);
  }
  const table = tableObject(rows, o, size, trace);
  if (!o.autoPage) return [table];

  const weight = Math.max(-1, Math.min(1, o.autoPageLineWeight ?? 0));
  const headers = o.autoPageRepeatHeader ? table.rows.slice(0, count) : [];
  // src/gen-objects.ts:833-835,982: every page is its own addTable, so a
  // page without links gets the default black even when the table has links.
  // Upstream finds `hyperlink` in the page rows' JSON: a run link, or the
  // cell options every fragment (padding included) keeps, so count both.
  const origin = new Map(table.rows.map((row, r) => [row, rows[r]]));
  const linkless = page => !page.some(row => row.cells.some(({ paragraphs }) =>
    paragraphs.some(({ runs }) => runs.some(run => run.link)))
    || origin.get(row).some(cell => cell?.options?.hyperlink !== undefined));
  const black = page => page.map(row => ({ cells: row.cells.map(cell => ({ ...cell,
    paragraphs: cell.paragraphs.map(p => ({ ...p, runs: p.runs.map(run => ({ ...run, color: run.color ?? { rgb: '000000' } })) })) })) }));
  const pages = [];
  let page = [];
  let bytes = 0;
  // src/gen-objects.ts:965-982. Each page is an ordinary table: a skeleton
  // with the page's spans goes through tableObject for the frame, grid,
  // rowH and span checks, then takes the normalized rows.
  // The layout's margin, TRBL inches (src/gen-tables.ts:243-246).
  const [top, , foot] = size.margin ?? [0.5, 0.5, 0.5, 0.5];
  function finish() {
    let part = null;
    if (page.length) {
      const skeleton = page.map(({ cells }) => cells.map(({ colspan, rowspan }) =>
        ({ text: '', options: { ...colspan && { colspan }, ...rowspan && { rowspan } } })));
      part = tableObject(skeleton, {
        ...o, autoPage: false, y: pages.length ? inches(start || top) : o.y,
        // src/gen-objects.ts:981-982, src/gen-xml.ts:259-268. Each page
        // restarts at index zero. A repeated header can add an extra row.
        rowH: Array.isArray(o.rowH)
          ? page.map((_, i) => o.rowH[i] ?? (Number(o.rowH) || 0))
          : o.rowH,
      }, size);
      part.rows = linkless(page) ? black(page) : page;
    }
    // Upstream throws on a page without rows (src/gen-objects.ts:746-749,982:
    // addTable([]) is "Array expected!"), so refuse it.
    check(part, api, 'autoPage', true);
    bytes += new TextEncoder().encode(JSON.stringify(part)).length;
    check(bytes <= 16 * 1024 * 1024, api, 'autoPage', true);
    pages.push(part);
  }
  // src/gen-tables.ts:188-214,241-249; src/core-enums.ts:30.
  const h = o.h === undefined ? 0 : table.rect.cy;
  const y = table.rect.y;
  function capacity() {
    const bottom = h || size.cy;
    if (pages.length === 0) return bottom - (y || inches(top)) - inches(foot);
    if (pages.length > 1) {
      if (start !== undefined) return bottom - inches(start + foot);
      if (y) return Math.max(h, bottom - inches(Math.min(y / EMU, top) + foot));
    }
    return bottom - inches(start || top) - inches(foot);
  }

  // src/gen-tables.ts:258-295,358-364. The upstream colspan filter
  // sums all remaining widths, including columns beyond the span.
  const cols = table.grid.length;
  const widths = Array.isArray(o.colW) && o.colW.length === cols
    ? o.colW : Array(cols).fill(table.rect.cx / EMU / cols);
  let used = 0;
  for (const [r, source] of rows.entries()) {
    const normalized = table.rows[r];
    // Upstream throws on a row that rowspans cover entirely
    // (src/gen-tables.ts:412,470: srcCell is undefined).
    check(source.length, api, 'rows[' + r + ']', source);
    const row = source.map(cell => typeof cell === 'object' ? cell : { text: String(cell) });
    used += margins(row, o.margin);
    // src/gen-tables.ts:342-355,416-418; src/core-enums.ts:14.
    const height = Math.max(0, ...row.map(({ options: c }) => c?.rowspan ? 0
      : inches((c?.fontSize || o.fontSize || 12) * (1.67 + weight) / 100)));
    const estimated = row.map((cell, i) => lines(cell, cell.options?.colspan
      ? widths.slice(i).reduce((a, b) => a + b, 0) : widths[i], o.autoPageCharWeight ?? 0));
    const taken = row.map(() => 0);
    let lo = row.map(() => START);
    let added = row.map(() => 0);
    // src/gen-tables.ts:441,473-476: a cell the loop never reached on this page keeps `text: []`,
    // which src/gen-xml.ts:1340-1342 writes as `<a:p><a:endParaRPr/></a:p>` (default size), the
    // same paragraph as normalize.mjs gives an empty run array.
    const fragment = hi => {
      const part = { cells: normalized.cells.map((cell, i) => added[i]
        ? slice(cell, trace[r][i], lo[i], hi[i])
        : { ...cell, paragraphs: [{ runs: [], endPara: { lang: 'en-US' } }] }) };
      origin.set(part, source);
      return part;
    };
    // src/gen-tables.ts:408-491. Stop immediately after the final
    // available line, even mid-cycle. Only the last column charges height.
    const remaining = () => estimated.reduce((sum, list, i) => sum + list.length - taken[i], 0);
    for (let step = 0; step === 0 || remaining(); step++) {
      const i = step % row.length;
      if (used + height > capacity()) {
        // :429-430 keeps the fragment only if it got words or padding. A
        // dropped fragment keeps its start, so its content moves on.
        if (added.some(Boolean)) {
          const next = estimated.map((list, c) => list[taken[c]]?.at ?? END);
          page.push(fragment(next));
          lo = next;
        }
        // src/gen-tables.ts:449-463. Original headers have no _lineHeight.
        finish();
        page = headers.slice();
        added = row.map(() => 0);
        used = 0;
      }
      // :469-477. Padding counts as content for :430.
      if (taken[i] < estimated[i].length) added[i] += estimated[i][taken[i]++].words;
      else added[i] ||= 1;
      if (i === row.length - 1) used += height;
    }
    page.push(fragment(row.map(() => END)));
  }

  finish();
  return pages;
}
