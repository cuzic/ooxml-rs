import { CONTRACTS, check, DocxJSCompatError, enumValue, options } from './contract.mjs';

// Normalized records, kept off the public objects. A constructor stores what it normalized;
// `toPlan` only assembles them (ADR-0038 §1).
const records = new WeakMap();
export const record = (object, value) => (records.set(object, value), object);
export function recordOf(object, api) {
  const value = records.get(object);
  check(value !== undefined, api, undefined, object);
  return value;
}

// src/util/values.ts:227-229 (patterns), 245 (readNumberString)
const MEASURE = /^\s*([-+]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?)\s*(mm|cm|in|pt|pc|pi)$/;
const NUMBER = /^\s*[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?\s*$/;
// src/util/values.ts:292-299 (TWIPS_PER_UNIT)
const TWIPS_PER_UNIT = { in: 1440, cm: 1440 / 2.54, mm: 1440 / 25.4, pt: 20, pc: 240, pi: 240 };

// ADR-0038 §2: round half away from zero.
const roundAway = x => Math.sign(x) * Math.round(Math.abs(x)) || 0; // `|| 0`: no -0

// Twips (or half-points with `hps`) as an integer from a number, a numeric string or a universal measure.
// src/util/values.ts:99-104 (decimalNumber floors), 245 (numeric strings), 255-266 (parseUniversalMeasure),
// 317-328 (universalMeasureToTwips). `signed: false` refuses negatives as upstream's unsigned measures throw:
// numbers after flooring (values.ts:140-146), measure strings by the amount given, before rounding (values.ts:345-351).
function measure(val, api, key, { signed, hps = false }) {
  let n;
  const given = typeof val === 'string' && NUMBER.test(val) ? Number(val) : val;
  if (typeof given === 'number') {
    check(Number.isFinite(given), api, key, val);
    n = Math.floor(given);
  } else {
    const match = typeof given === 'string' ? MEASURE.exec(given) : null;
    check(match !== null, api, key, val);
    const twips = Number(match[1]) * TWIPS_PER_UNIT[match[2]];
    check(Number.isFinite(twips), api, key, val);
    check(signed || Number(match[1]) >= 0, api, key, val); // n1: the sign of the given amount, not of the rounded value
    n = roundAway(hps ? twips / 10 : twips);
  }
  check(signed || n >= 0, api, key, val);
  return n;
}
const twips = (val, api, key, signed = false) => measure(val, api, key, { signed });
const halfPoints = (val, api, key) => measure(val, api, key, { hps: true, signed: false });

// src/util/convenience-functions.ts:30,47 (floor)
export const convertInchesToTwip = inches => Math.floor(inches * 72 * 20);
export const convertMillimetersToTwip = millimeters => Math.floor((millimeters / 25.4) * 72 * 20);

// src/util/values.ts:373-381
function hexColor(val, api, key) {
  check(typeof val === 'string', api, key, val);
  if (val === 'auto') return val;
  const hex = val.charAt(0) === '#' ? val.substring(1) : val;
  check(/^[0-9a-fA-F]{6}$/.test(hex), api, key, val);
  return hex;
}

const bool = (val, api, key) => check(typeof val === 'boolean', api, key, val);

// src/file/paragraph/run/properties.ts:299-398 (the order and conditions below follow the constructor at 288)
const PAGE_NUMBER_FIELDS = ['CURRENT', 'TOTAL_PAGES', 'TOTAL_PAGES_IN_SECTION', 'SECTION'];

function runProperties(o, api) {
  const rPr = {};
  if (o.font) {
    if (typeof o.font === 'string') {
      rPr.font = { ascii: o.font, hAnsi: o.font, eastAsia: o.font, cs: o.font }; // run-fonts.ts:94-106
    } else {
      const f = options(api, o.font, 'TextRun.font', 'font.');
      for (const k of Object.keys(f)) check(typeof f[k] === 'string', api, 'font.' + k, f[k]);
      if (Object.keys(f).length) rPr.font = { ...f };
    }
  }
  if (o.bold !== undefined) rPr.b = bool(o.bold, api, 'bold');
  if (o.italics !== undefined) rPr.i = bool(o.italics, api, 'italics');
  if (o.strike !== undefined) rPr.strike = bool(o.strike, api, 'strike');
  if (o.color) rPr.color = hexColor(o.color, api, 'color'); // truthiness: run/properties.ts:365
  if (o.size !== undefined) rPr.sz = halfPoints(o.size, api, 'size');
  if (o.highlight) rPr.highlight = enumValue('HighlightColor', o.highlight, api, 'highlight');
  if (o.underline === true) {
    rPr.u = 'single'; // m4: `true.type` is undefined, so createUnderline (underline.ts:121-124) defaults to SINGLE
  } else if (o.underline) {
    const u = options(api, o.underline, 'TextRun.underline', 'underline.');
    // underline.ts:122: SINGLE is the default type
    rPr.u = u.type === undefined ? 'single' : enumValue('UnderlineType', u.type, api, 'underline.type');
  }
  return rPr;
}

const MAX_PLAN_BYTES = 16 * 1024 * 1024;
// Each cell includes at least span and blocks, plus '[' or ',' in the cells array.
const MIN_CELL_BYTES = '{"span":1,"blocks":[]}'.length + 1;
const MAX_BREAKS = 100_000;
// M1: 1 break is >= 31 bytes of plan, so more than 541,187 breaks in one document always exceed the 16 MiB plan limit
const MAX_TOTAL_BREAKS = 541_187;

export function textRun(input) {
  const api = 'TextRun';
  const o = typeof input === 'string' ? { text: input } : options(api, input);
  const rPr = runProperties(o, api);
  const run = text => ({ kind: 'run', text, ...(Object.keys(rPr).length ? { rPr } : {}) });
  const inlines = [];
  // src/file/paragraph/run/run.ts:200-204: `break` writes w:br before the content, `i < options.break` (m4: so
  // `true` is 1 and "2" is 2)
  if (o.break) {
    const n = o.break === true ? 1 : typeof o.break === 'number' || typeof o.break === 'string' ? Number(o.break) : NaN;
    check(Number.isFinite(n), api, 'break', o.break);
    // M1: 1 break is >= 31 bytes of plan, so > 541,187 always exceeds the 16 MiB plan limit; refuse before the loop
    check(n <= MAX_BREAKS, api, 'break', o.break);
    // kept as a count and expanded by toPlan after the document total is checked
    if (n > 0) inlines.push({ kind: 'breaks', count: Math.ceil(n) });
  }
  // run.ts:206 (`children`) and 247 (`else if`): `children` wins over `text`
  if (o.children) {
    check(Array.isArray(o.children), api, 'children', o.children);
    for (const [i, child] of o.children.entries()) {
      if (typeof child === 'string') {
        // M2: run.ts:129-139 (PageNumber) and 141-154 (pageNumberFieldOf) turn these into fields; until du9 they are refused
        if (PAGE_NUMBER_FIELDS.includes(child)) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'children[' + i + ']', child);
        if (child !== '') inlines.push(run(child));
      } else if (records.get(child)?.kind === 'tab') {
        inlines.push({ kind: 'tab' });
      } else {
        throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'children[' + i + ']', child);
      }
    }
  } else if (o.text !== undefined) {
    check(typeof o.text === 'string', api, 'text', o.text);
    if (o.text !== '') inlines.push(run(o.text)); // a plan run cannot be empty (du1 known difference)
  }
  return { kind: 'runs', inlines };
}

// src/file/paragraph/formatting/spacing.ts:93-104 (createSpacing, wholeNumber at values.ts:123)
function spacing(input, api) {
  const s = options(api, input, 'Paragraph.spacing', 'spacing.');
  const out = {};
  // m1: upstream does not check the sign, but ST_TwipsMeasure is unsigned and plan.schema.json is 0..
  for (const k of ['before', 'after']) if (s[k] !== undefined) out[k] = twips(s[k], api, 'spacing.' + k);
  if (s.lineRule !== undefined) out.lineRule = enumValue('LineRuleType', s.lineRule, api, 'spacing.lineRule');
  if (s.line !== undefined) {
    // Under "auto" the value is in 240ths of a line, so a measure string has no meaning there.
    const lineMeasure = typeof s.line === 'string' && !NUMBER.test(s.line);
    if (lineMeasure && (out.lineRule === undefined || out.lineRule === 'auto')) {
      throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'spacing.line', s.line);
    }
    out.line = twips(s.line, api, 'spacing.line', true);
  } else if (out.lineRule !== undefined) {
    throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'spacing.lineRule', s.lineRule); // plan: lineRule needs line
  }
  return out;
}

// src/file/paragraph/formatting/indent.ts:73-85 (left/right signed, firstLine/hanging unsigned)
function indent(input, api) {
  const s = options(api, input, 'Paragraph.indent', 'indent.');
  if (s.firstLine !== undefined && s.hanging !== undefined) {
    throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'indent.hanging', s.hanging); // plan: one of the two
  }
  const out = {};
  for (const k of ['left', 'right']) if (s[k] !== undefined) out[k] = twips(s[k], api, 'indent.' + k, true);
  for (const k of ['firstLine', 'hanging']) if (s[k] !== undefined) out[k] = twips(s[k], api, 'indent.' + k);
  return out;
}

export function paragraph(input) {
  const api = 'Paragraph';
  const o = typeof input === 'string' ? { text: input } : options(api, input);
  const pPr = {};
  // src/file/paragraph/properties.ts:407-414: `style` takes the place of `heading`
  let style;
  if (o.style) style = check(typeof o.style === 'string', api, 'style', o.style);
  else if (o.heading) style = enumValue('HeadingLevel', o.heading, api, 'heading');
  if (o.keepNext !== undefined) pPr.keepNext = bool(o.keepNext, api, 'keepNext');
  if (o.keepLines !== undefined) pPr.keepLines = bool(o.keepLines, api, 'keepLines');
  if (o.pageBreakBefore !== undefined) pPr.pageBreakBefore = bool(o.pageBreakBefore, api, 'pageBreakBefore');
  if (o.spacing) pPr.spacing = spacing(o.spacing, api);
  if (o.indent) pPr.ind = indent(o.indent, api);
  if (o.alignment) pPr.jc = enumValue('AlignmentType', o.alignment, api, 'alignment');
  const inlines = [];
  // src/file/paragraph/paragraph.ts:126-134 (a string argument), 141-143 (`text`, truthy), 145-155 (`children`)
  if (o.text) {
    check(typeof o.text === 'string', api, 'text', o.text);
    inlines.push({ kind: 'run', text: o.text });
  }
  if (o.children) {
    check(Array.isArray(o.children), api, 'children', o.children);
    for (const [i, child] of o.children.entries()) {
      const rec = records.get(child);
      if (rec?.kind !== 'runs') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'children[' + i + ']', child);
      inlines.push(...rec.inlines);
    }
  }
  return { kind: 'paragraph', ...(style ? { style } : {}), ...(Object.keys(pPr).length ? { pPr } : {}), inlines };
}

// src/file/document/body/section-properties/section-properties.ts:161-198 (defaults), 256-285 (constructor)
const MARGIN_DEFAULTS = { top: 1440, right: 1440, bottom: 1440, left: 1440, header: 708, footer: 708, gutter: 0 };
const SIGNED_MARGINS = ['top', 'bottom'];

function sectionProperties(input, api) {
  // Upstream defaults apply to `undefined` only (destructuring), so `null` is refused as an object.
  const orEmpty = x => (x === undefined ? {} : x);
  const p = options(api, orEmpty(input), 'section.properties', 'sections[0].properties.');
  const page = options(api, orEmpty(p.page), 'section.properties.page', 'sections[0].properties.page.');
  const size = options(api, orEmpty(page.size), 'section.properties.page.size', 'sections[0].properties.page.size.');
  const m = options(api, orEmpty(page.margin), 'section.properties.page.margin', 'sections[0].properties.page.margin.');
  // section-properties.ts:187-198 (default A4); page-size.ts:122-133 (createPageSize: LANDSCAPE swaps width and height, 128-129)
  const w = twips(size.width === undefined ? 11906 : size.width, api, 'sections[0].properties.page.size.width');
  const h = twips(size.height === undefined ? 16838 : size.height, api, 'sections[0].properties.page.size.height');
  // m4: a null orientation is not LANDSCAPE upstream (it skips the default, page-size.ts:128), so it is portrait here
  const orient = size.orientation == null ? 'portrait' : enumValue('PageOrientation', size.orientation, api, 'sections[0].properties.page.size.orientation');
  const landscape = orient === 'landscape';
  // page-margin.ts:70-90 (createPageMargin: top and bottom are signed)
  const margin = {};
  for (const k of Object.keys(MARGIN_DEFAULTS)) {
    margin[k] = twips(m[k] === undefined ? MARGIN_DEFAULTS[k] : m[k], api, 'sections[0].properties.page.margin.' + k, SIGNED_MARGINS.includes(k));
  }
  const section = { page: { w: landscape ? h : w, h: landscape ? w : h, orient, margin } };
  // section-properties.ts:309-311 (type, truthy), 334-336 (titlePage, defined)
  if (p.type) section.type = enumValue('SectionType', p.type, api, 'sections[0].properties.type');
  if (p.titlePage !== undefined) section.titlePage = bool(p.titlePage, api, 'sections[0].properties.titlePage');
  return section;
}

const text = (val, api, key) => (val === undefined ? undefined : check(typeof val === 'string', api, key, val));

export function document(input) {
  const api = 'Document';
  const o = options(api, input);
  check(Array.isArray(o.sections), api, 'sections', o.sections);
  // du1: one section per plan.
  if (o.sections.length !== 1) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'sections', o.sections);
  const s = options(api, o.sections[0], 'section', 'sections[0].');
  check(Array.isArray(s.children), api, 'sections[0].children', s.children);
  const blocks = Array.from(s.children, (child, i) => {
    const rec = records.get(child);
    if (rec?.kind !== 'paragraph' && rec?.kind !== 'table') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'sections[0].children[' + i + ']', child);
    return rec;
  });
  const props = {};
  // src/file/file.ts:230-232 (`??`, so null is "Un-named" too: m4); core-properties/properties.ts:182-203
  // m1: core-properties/properties.ts:182-203 tests `if (options.creator)` etc., so "" writes no element
  for (const k of ['creator', 'lastModifiedBy']) {
    const v = o[k] == null ? 'Un-named' : text(o[k], api, k);
    if (v !== '') props[k] = v;
  }
  for (const k of ['title', 'subject', 'keywords', 'description']) if (o[k] != null) { const v = text(o[k], api, k); if (v !== '') props[k] = v; }
  return { props, section: { ...sectionProperties(s.properties, api), blocks } };
}

// Lower bound on serialized bytes before resolveBlocks allocates repeated subtrees.
// Count each record once, but charge its full cost at every reference. JSON lengths
// in UTF-16 units underestimate UTF-8, and generated widths can only add bytes.
export function countBreaks(blocks) {
  const memo = new WeakMap();
  function cost(block) {
    if (memo.has(block)) return memo.get(block);
    let bytes = 0;
    let breaks = 0;
    if (block.kind === 'paragraph') {
      const { inlines, ...props } = block;
      bytes = JSON.stringify(props).length;
      for (const inline of inlines) {
        if (inline.kind === 'breaks') breaks += inline.count;
        else bytes += JSON.stringify(inline).length;
      }
    } else {
      const { rows, columnWidths, ...props } = block;
      bytes = JSON.stringify(props).length;
      // At least one digit and a separator per column, including the opening '['.
      bytes += 2 * rows[0].cells.reduce((n, cell) => n + cell.span, 0);
      for (const row of rows) {
        for (const { blocks, ...cell } of row.cells) {
          const nested = sum(blocks);
          bytes += JSON.stringify(cell).length + nested.bytes;
          breaks += nested.breaks;
        }
      }
    }
    const result = { bytes, breaks };
    memo.set(block, result);
    return result;
  }

  function sum(children) {
    let bytes = 0;
    let breaks = 0;
    for (const block of children) {
      const child = cost(block);
      bytes += child.bytes;
      breaks += child.breaks;
      check(breaks <= MAX_TOTAL_BREAKS, 'TextRun', 'break', breaks);
      check(bytes + 31 * breaks <= MAX_PLAN_BYTES, 'Document', 'sections[0].children', bytes);
    }
    return { bytes, breaks };
  }
  return sum(blocks).breaks;
}

// The document plan (plan.schema.json). `created` is `YYYY-MM-DDTHH:MM:SSZ`, supplied by the Packer.
export function toPlan(doc, created) {
  const { props, section } = recordOf(doc, 'Document');
  // m2: a copy, so changing the returned plan never changes the record behind the next toPlan
  countBreaks(section.blocks);
  const { w, margin } = section.page;
  const blocks = resolveBlocks(section.blocks, w - margin.left - margin.right - margin.gutter);
  return structuredClone({ version: 1, base: null, created, props, sections: [{ ...section, blocks }] });
}

// src/file/table/table-width.ts:70-90. G3 stores pct in fiftieths, auto/nil as zero.
function width(input, api, key) {
  const o = options(api, input, 'Table.width', key + '.');
  const type = enumValue('WidthType', o.type ?? 'auto', api, key + '.type');
  if (type === 'pct') {
    const n = typeof o.size === 'string' ? o.size.replace(/%$/, '') : o.size;
    check(typeof n === 'number' || (typeof n === 'string' && NUMBER.test(n)), api, key + '.size', o.size);
    check(n >= 0 && Number.isFinite(Number(n)), api, key + '.size', o.size);
    return { type, size: Math.round(n * 50) };
  }
  const size = twips(o.size, api, key + '.size');
  return type === 'dxa' ? { type, size } : { type };
}

// src/file/table/table-properties/table-cell-margin.ts:92-107, table-borders.ts:41-45,94-111;
// src/file/table/table-cell/table-cell-components.ts:82-108, src/file/border/border.ts:43-75
function tableColor(value, api, key) {
  if (value && typeof value === 'object') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, key, value);
  return hexColor(value ?? 'auto', api, key);
}

function box(o, api) {
  const result = {};
  if (o.width !== undefined) result.width = width(o.width, api, 'width');
  if (o.margins !== undefined) {
    const m = options(api, o.margins, 'Table.margins', 'margins.');
    const type = enumValue('WidthType', m.marginUnitType ?? 'dxa', api, 'margins.marginUnitType');
    result.margins = {};
    for (const side of ['top', 'bottom', 'left', 'right']) {
      if (m[side] !== undefined) result.margins[side] = width({ type, size: m[side] }, api, 'margins.' + side);
    }
  }
  if (api === 'Table' || o.borders !== undefined) {
    const contract = api + '.borders';
    const borders = options(api, o.borders ?? {}, contract, 'borders.');
    result.borders = {};
    for (const side of CONTRACTS[contract]) {
      if (!Object.hasOwn(borders, side) && api !== 'Table') continue;
      const key = 'borders.' + side + '.';
      const b = options(api, borders[side] ?? { style: 'single' }, 'Table.border', key);
      result.borders[side] = {
        style: enumValue('BorderStyle', b.style, api, key + 'style'),
        color: tableColor(b.color, api, key + 'color'),
        size: twips(b.size ?? 4, api, key + 'size'), space: twips(b.space ?? 0, api, key + 'space'),
      };
    }
  }
  return result;
}

function children(api, list, key, kinds) {
  check(Array.isArray(list), api, key, list);
  return Array.from(list, (child, i) => {
    const rec = records.get(child);
    if (!kinds.includes(rec?.kind)) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, key + '[' + i + ']', child);
    return rec;
  });
}

// src/file/table/table-cell/table-cell-properties.ts:159-201, src/file/shading/shading.ts:37-79
export function tableCell(input) {
  const api = 'TableCell';
  const o = options(api, input);
  const blocks = children(api, o.children, 'children', ['paragraph', 'table']);
  const span = o.columnSpan ?? 1;
  const rowSpan = o.rowSpan ?? 1;
  check(Number.isSafeInteger(span) && span > 0 && span <= 16384, api, 'columnSpan', span);
  check(Number.isSafeInteger(rowSpan) && rowSpan > 0, api, 'rowSpan', rowSpan);
  const cell = { kind: 'cell', ...box(o, api), blocks, span, rowSpan };
  if (o.verticalAlign !== undefined) cell.vAlign = enumValue('VerticalAlignTable', o.verticalAlign, api, 'verticalAlign');
  if (o.shading !== undefined) {
    const s = options(api, o.shading, 'TableCell.shading', 'shading.');
    cell.shading = {
      type: enumValue('ShadingType', s.type ?? 'clear', api, 'shading.type'),
      color: tableColor(s.color, api, 'shading.color'),
      fill: tableColor(s.fill, api, 'shading.fill'),
    };
  }
  return cell;
}

// src/file/table/table-row/table-row-properties.ts:118-128
export function tableRow(input) {
  const api = 'TableRow';
  const o = options(api, input);
  const row = { kind: 'row', cells: children(api, o.children, 'children', ['cell']),
    header: bool(o.tableHeader ?? false, api, 'tableHeader'), cantSplit: bool(o.cantSplit ?? false, api, 'cantSplit') };
  if (o.height !== undefined) {
    const h = options(api, o.height, 'TableRow.height', 'height.');
    row.height = { value: twips(h.value, api, 'height.value'), rule: enumValue('HeightRule', h.rule, api, 'height.rule') };
  }
  return row;
}

// src/file/table/table.ts:141-204. Expand at grid positions, without mutating reusable row records.
export function table(input) {
  const api = 'Table';
  const o = options(api, input);
  const rows = children(api, o.rows, 'rows', ['row']);
  check(rows.length > 0, api, 'rows', o.rows);
  const t = { kind: 'table', width: { type: 'auto' }, ...box(o, api), rows: [] };
  if (o.layout !== undefined) t.layout = enumValue('TableLayoutType', o.layout, api, 'layout');
  if (o.indent !== undefined) t.indent = width(o.indent, api, 'indent');
  if (o.alignment !== undefined) {
    if (!['left', 'center', 'right'].includes(o.alignment)) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'alignment', o.alignment);
    t.alignment = o.alignment;
  }
  if (o.columnWidths !== undefined) {
    check(Array.isArray(o.columnWidths), api, 'columnWidths', o.columnWidths);
    t.columnWidths = Array.from(o.columnWidths, (v, i) => twips(v, api, 'columnWidths[' + i + ']'));
  }
  let minBytes = 0;
  let pending = new Map();
  let count = t.columnWidths?.length;
  for (const [i, { kind, cells, ...props }] of rows.entries()) {
    // Charge each occurrence before copying the row, including inherited vertical merges.
    minBytes += (cells.length + pending.size) * MIN_CELL_BYTES;
    check(minBytes <= MAX_PLAN_BYTES, api, 'rows[' + i + '].children', minBytes);
    const next = new Map();
    const expanded = [];
    let col = 0;
    let j = 0;
    while (j < cells.length || pending.has(col)) {
      const { kind, rowSpan, ...cell } = pending.get(col) ?? cells[j++];
      pending.delete(col);
      check(rowSpan <= rows.length - i, api, 'rows[' + i + '].children', cells);
      if (rowSpan > 1) {
        cell.vMerge ??= 'restart';
        const jc = cell.blocks.at(-1)?.pPr?.jc;
        const blocks = jc ? [{ kind: 'paragraph', pPr: { jc }, inlines: [] }] : [];
        next.set(col, { ...cell, rowSpan: rowSpan - 1, vMerge: 'continue', blocks });
      }
      expanded.push(cell);
      col += cell.span;
    }
    count ??= col;
    check(!pending.size && col === count && col > 0 && col <= 16384, api, 'rows[' + i + '].children', cells);
    pending = next;
    t.rows.push({ ...props, cells: expanded });
  }
  return t;
}

// src/file/table/column-widths.ts:30-160. Single columns take precedence over spanning cells.
function preferred(w, available) {
  return w?.type === 'pct' ? available * w.size / 5000 : w?.type === 'dxa' ? w.size : 0;
}

function grid(rows, total) {
  const n = rows[0].cells.reduce((sum, c) => sum + c.span, 0);
  const widths = Array(n).fill(undefined);
  const spans = [];
  for (const row of rows) {
    let col = 0;
    for (const c of row.cells) {
      const size = preferred(c.width, total);
      if (size && c.span === 1) widths[col] ??= size;
      else if (size) spans.push([col, c.span, size]);
      col += c.span;
    }
  }
  for (const [start, span, size] of [...spans, [0, n, total]]) {
    const part = widths.slice(start, start + span);
    const remaining = size - part.reduce((sum, v) => sum + (v ?? 0), 0);
    if (remaining <= 0) continue;
    const missing = part.filter(v => v === undefined).length;
    if (!missing) continue;
    const share = remaining / missing;
    for (let j = start; j < start + span; j++) widths[j] ??= share;
  }
  return widths.map(w => Math.round(w ?? total / n));
}

// src/file/table/table.ts:234-260,273-291,300-325. Nested tables use the unscaled grid.
function resolveBlocks(blocks, available) {
  return blocks.map(b => {
    if (b.kind === 'paragraph') {
      const inlines = b.inlines.flatMap(i => i.kind === 'breaks'
        ? Array.from({ length: i.count }, () => ({ kind: 'break', type: 'line' })) : [i]);
      return { ...b, inlines };
    }
    const target = preferred(b.width, available);
    const columnWidths = b.columnWidths ?? grid(b.rows, target || available);
    const total = columnWidths.reduce((sum, v) => sum + v, 0);
    const scale = total > 0 && target > total ? target / total : 1;
    const rows = b.rows.map(row => {
      let col = 0;
      const cells = row.cells.map(c => {
        const size = columnWidths.slice(col, col + c.span).reduce((sum, v) => sum + v, 0);
        col += c.span;
        const cell = { ...c, blocks: resolveBlocks(c.blocks, size) };
        if (b.columnWidths && size > 0) cell.width ??= { type: 'dxa', size: Math.round(size * scale) };
        return cell;
      });
      return { ...row, cells };
    });
    return { ...b, columnWidths, rows };
  });
}
