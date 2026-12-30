import { contracts } from '../../pptxgenjs-option-contracts.mjs';
import { ShapeType } from './presets.mjs';

export class PptxGenJSCompatError extends Error {
  constructor(code, api, option, value) {
    super(code + ' at ' + api + (option ? '.' + option : ''));
    Object.assign(this, { name: 'PptxGenJSCompatError', code, api, option, value });
  }
}

export function check(ok, api, option, value) {
  if (!ok) throw new PptxGenJSCompatError('INVALID_VALUE', api, option, value);
  return value;
}

export function options(api, input, contract = api, prefix = '') {
  check(input && typeof input === 'object' && !Array.isArray(input), api, prefix || 'options', input);
  const proto = Object.getPrototypeOf(input);
  check(proto === Object.prototype || proto === null, api, prefix || 'options', input);
  const result = Object.create(null);
  const allowed = Array.isArray(contract) ? contract : contracts[contract];
  for (const key of Reflect.ownKeys(input)) {
    if (!allowed.includes(key)) {
      throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, prefix + String(key), input[key]);
    }
    result[key] = input[key];
  }
  return result;
}

// src/gen-utils.ts:19-41, src/gen-xml.ts:136-139
function coordinate(value, axis, api, key) {
  const percent = typeof value === 'string' && /^[-+]?(?:\d+\.?\d*|\.\d+)%$/.test(value);
  check(typeof value === 'number' || typeof value === 'string', api, key, value);
  const n = percent ? parseFloat(value) : Number(value);
  const emu = percent ? Math.round(n / 100 * axis) : n < 100 ? Math.round(n * 914400) : n;
  const min = key === 'x' || key === 'y' ? -27273042329600 : 0;
  check(Number.isInteger(emu) && emu >= min && emu <= 27273042316900, api, key, value);
  return emu;
}

// src/gen-utils.ts:87-89
function points(n, api, key, max) {
  const emu = Math.round(check(Number.isFinite(n) && n >= 0, api, key, n) * 12700);
  check(emu <= max, api, key, n);
  return emu;
}

// src/gen-xml.ts:965
function fontSize(n, api, key) {
  const numeric = typeof n === 'string' ? Number(n) : n;
  const sz = Math.round(check(Number.isFinite(numeric), api, key, n) * 100);
  check(sz >= 100 && sz <= 400000, api, key, n);
  return sz;
}

// src/gen-utils.ts:200, src/gen-xml.ts:992
function alpha(t, api, key) {
  check(Number.isFinite(t) && t >= 0 && t <= 100, api, key, t);
  return t ? Math.round((100 - t) * 1000) : undefined;
}

// src/gen-utils.ts:136-159, src/core-enums.ts:305-315
function color(value, api, prefix) {
  check(typeof value === 'string', api, prefix + 'color', value);
  const token = value.replace(/^#/, '');
  if (/^[\da-f]{6}$/i.test(token)) return { rgb: token.toUpperCase() };
  check(/^(tx[12]|bg[12]|accent[1-6])$/.test(token), api, prefix + 'color', value);
  return { scheme: token };
}

// src/gen-xml.ts:397-405,1083-1086. Plan order is left, top, right, bottom.
function insets(margin, api) {
  const m = Array.isArray(margin) ? margin : Array(4).fill(margin);
  check(m.length <= 4, api, 'margin', margin);
  return [0, 3, 1, 2].map(i => points(m[i] === undefined ? 0 : m[i], api, 'margin', 2147483647));
}

function outline(api, input) {
  if (input === undefined) return undefined;
  const { width, color: ink } = options(api, input, 'line', 'line.');
  // src/gen-objects.ts:684-692 supplies both defaults only for addShape here.
  if (api === 'slide.addShape') {
    const w = points(width === undefined || width === 0 ? 1 : width, api, 'line.width', 20116800);
    return { w, solid: color(ink === undefined ? '333333' : ink, api, 'line.') };
  }
  // src/gen-objects.ts:1062 and src/gen-xml.ts:508-511 omit width and
  // color independently. Plan v1 requires both for every recorded text line.
  if ((width === undefined || width === 0) && ink === undefined) return undefined;
  if (width === undefined || width === 0 || ink === undefined) {
    throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, 'line', input);
  }
  return { w: points(width, api, 'line.width', 20116800), solid: color(ink, api, 'line.') };
}

// src/gen-objects.ts:671-701,1003,1030-1046,1062; src/gen-xml.ts:107-110,422,488,505-511
function frame(api, preset, o, size, index) {
  const shape = api === 'slide.addShape';
  // src/core-enums.ts:210 spells foldedCorner as folderCorner, invalid in plan v1.
  if (preset === 'custGeom' || preset === 'folderCorner') {
    throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, 'shape', preset);
  }
  check(typeof preset === 'string' && Object.hasOwn(ShapeType, preset), api, 'shape', preset);
  if (o.objectName !== undefined) check(typeof o.objectName === 'string', api, 'objectName', o.objectName);
  const { x = shape ? 1 : 0, y = shape ? 1 : 0, w = shape ? 1 : '75%', h = shape ? 1 : 0 } = o;
  const rect = {
    x: coordinate(x, size.cx, api, 'x'), y: coordinate(y, size.cy, api, 'y'),
    cx: coordinate(w, size.cx, api, 'w'), cy: coordinate(h, size.cy, api, 'h'),
  };
  let fill = { none: true };
  if (o.fill !== undefined) {
    const f = options(api, o.fill, 'fill', 'fill.');
    const solid = color(f.color, api, 'fill.');
    if (f.transparency !== undefined) solid.alpha = alpha(f.transparency, api, 'fill.transparency');
    fill = { solid };
  }
  const line = outline(api, o.line);
  // Shapes have null text (src/gen-objects.ts:676), so src/gen-xml.ts:1160
  // skips the whole text body, including the wrap branch at src/gen-xml.ts:1080.
  // isTextBox is opt-in upstream, outside the v1 option contract.
  return {
    kind: 'shape', name: o.objectName || (shape ? 'Shape ' : 'Text ') + index,
    rect, geometry: { preset }, textBox: false, fill, line, body: {}, paragraphs: [],
  };
}

export function shapeObject(preset, input, size, index) {
  const api = 'slide.addShape';
  return frame(api, preset, options(api, input), size, index);
}

const api = 'slide.addText';
function choice(map, value, key) {
  check(typeof value === 'string' && Object.hasOwn(map, value), api, key, value);
  return map[value];
}

// src/gen-objects.ts:1069-1071,1093-1095; src/gen-xml.ts:1080-1109
function body(o) {
  const { valign = 'middle', wrap = true, fit = 'none' } = o;
  check(typeof wrap === 'boolean', api, 'wrap', wrap);
  return {
    anchor: choice({ top: 't', middle: 'ctr', bottom: 'b' }, valign, 'valign'),
    wrap: wrap ? 'square' : 'none',
    autofit: choice({ none: undefined, shrink: 'normal', resize: 'shape' }, fit, 'fit'),
    insets: o.margin === undefined ? undefined : insets(o.margin, api),
  };
}

// src/gen-objects.ts:1083; src/gen-xml.ts:970-974
function underline(value, key) {
  if (typeof value === 'boolean') return value ? 'sng' : undefined;
  const { style } = options(api, value, 'underline', key + '.');
  const styles = 'none words sng dbl heavy dotted dottedHeavy dash dashHeavy dashLong dashLongHeavy dotDash dotDashHeavy dotDotDash dotDotDashHeavy wavy wavyHeavy wavyDbl';
  return check(styles.split(' ').includes(style), api, key + '.style', style);
}

// src/gen-objects.ts:1013; src/gen-xml.ts:846-857,965-998,1292-1305.
// Upstream inherits falsy run options, including false flags and zero transparency.
function style(o, prefix, defaults = {}) {
  for (const key of ['bold', 'italic', 'breakLine']) {
    if (o[key] !== undefined) check(typeof o[key] === 'boolean', api, prefix + key, o[key]);
  }
  if (o.fontFace !== undefined) check(typeof o.fontFace === 'string', api, prefix + 'fontFace', o.fontFace);
  const ink = o.color === undefined ? defaults.color || { rgb: '000000' } : color(o.color, api, prefix);
  const opacity = o.transparency === undefined ? undefined : alpha(o.transparency, api, prefix + 'transparency');
  return {
    color: { ...ink, alpha: opacity ?? defaults.color?.alpha },
    sz: o.fontSize === undefined || o.fontSize === 0 ? defaults.sz : fontSize(o.fontSize, api, prefix + 'fontSize'),
    font: o.fontFace || defaults.font,
    b: o.bold || defaults.b, i: o.italic || defaults.i,
    u: o.underline === undefined ? defaults.u : underline(o.underline, prefix + 'underline') || defaults.u,
  };
}

const tableApi = 'slide.addTable';

// src/gen-utils.ts:74-80. The boundary differs from getSmartParseNumber's:
// `> 100` is already EMU, so 100 is inches and 150 is EMU.
function inch2Emu(n, key) {
  check(typeof n === 'number' && Number.isFinite(n), tableApi, key, n);
  const emu = Math.round(n > 100 ? n : n * 914400);
  check(emu >= 0 && emu <= 2147483647, tableApi, key, n);
  return emu;
}

// src/gen-objects.ts:826-828 (STEP 3: the ordinary 100 rule at add time
// against the captured layout) and :906-909 (STEP 4: a truthy result below
// 20 is inches again). Omitted coordinates default to EMU / 2.
function tableCoordinate(value, axis, key) {
  if (value === undefined) return 457200;
  const emu = coordinate(value, axis, tableApi, key);
  if (!emu || emu >= 20) return emu;
  const inches = Math.round(emu * 914400);
  check(inches >= -27273042329600 && inches <= 27273042316900, tableApi, key, value);
  return inches;
}

// src/gen-objects.ts:877-904; each grid column is inch2Emu(colW[i])
// (src/gen-xml.ts:195). A one-item array means that width for every column
// (:891-894); any other length mismatch warns and drops colW upstream
// (:895-898), which M1 refuses instead (known difference).
function tableGrid(opts, ncols, slideWidth) {
  // src/core-enums.ts:30, src/gen-objects.ts:859,903,909. Without
  // colW, subtract two half-inch slide margins before flooring.
  if (!Object.hasOwn(opts, 'colW')) {
    const inches = Math.floor(slideWidth / 914400 - 1);
    const width = inches < 20 ? inches * 914400 : inches;
    // src/gen-xml.ts:138,203-210. The frame goes through smart parsing
    // again, while the grid divides the stored width directly.
    const frameCx = coordinate(width, slideWidth, tableApi, 'w');
    const column = width ? Math.round(width / ncols) : 914400;
    return { frameCx, grid: Array(ncols).fill(column) };
  }
  const { colW } = opts;
  if (colW === undefined || colW === null) {
    throw new PptxGenJSCompatError('INVALID_VALUE', tableApi, 'colW', colW);
  }
  if (typeof colW === 'string' || typeof colW === 'number') {
    throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', tableApi, 'colW', colW);
  }
  check(Array.isArray(colW), tableApi, 'colW', colW);
  // Holes read as undefined at every index, but forEach and map skip
  // them, so each index is visited explicitly and refused here, before
  // anything is recorded.
  for (let i = 0; i < colW.length; i++) {
    const v = colW[i];
    if (typeof v === 'string') throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', tableApi, `colW[${i}]`, v);
    check(typeof v === 'number', tableApi, `colW[${i}]`, v);
  }
  if (colW.length === ncols) {
    const grid = [];
    for (let i = 0; i < colW.length; i++) grid.push(inch2Emu(colW[i], `colW[${i}]`));
    return { frameCx: undefined, grid };
  }
  if (colW.length === 1 && ncols > 1) {
    // src/gen-objects.ts:891-894: one item means that width for every
    // column, each through inch2Emu (src/gen-xml.ts:195). The frame stays
    // the 75 % width of the colW case (src/gen-xml.ts:109).
    const emu = inch2Emu(colW[0], 'colW[0]');
    return { frameCx: undefined, grid: Array(ncols).fill(emu) };
  }
  throw new PptxGenJSCompatError('INVALID_VALUE', tableApi, 'colW', colW);
}

// src/gen-xml.ts:320-329: a number means all four sides; 1 or more is
// points, less is inches. Plan order is left, top, right, bottom.
function cellMargins(margin, prefix) {
  // src/core-enums.ts:19: [0.05, 0.1, 0.05, 0.1] inches, top first.
  if (margin === undefined) return [91440, 45720, 91440, 45720];
  if (Array.isArray(margin)) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', tableApi, prefix + 'margin', margin);
  check(typeof margin === 'number' && Number.isFinite(margin) && margin >= 0, tableApi, prefix + 'margin', margin);
  const emu = Math.round(margin * (margin >= 1 ? 12700 : 914400));
  check(emu <= 2147483647, tableApi, prefix + 'margin', margin);
  return [emu, emu, emu, emu];
}

// src/gen-objects.ts:793-802: falsy items become { type: 'none' }; :806-813
// complete each side from DEF_CELL_BORDER (src/core-enums.ts:17). Input
// order is top, right, bottom, left (src/gen-xml.ts:344-362).
function cellBorder(border, prefix) {
  const key = prefix + 'border';
  const none = () => ({ left: null, top: null, right: null, bottom: null });
  if (border === undefined || border === null) return none();
  if (!Array.isArray(border)) {
    if ((typeof border === 'object' && border !== null) || !border) {
      throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', tableApi, key, border);
    }
    throw new PptxGenJSCompatError('INVALID_VALUE', tableApi, key, border);
  }
  if (border.length !== 4) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', tableApi, key, border);
  const out = none();
  for (const [i, side] of ['top', 'right', 'bottom', 'left'].entries()) {
    const item = border[i];
    if (item === null || item === 0) continue;
    const path = `${key}[${i}]`;
    if (typeof item !== 'object' || item === null || Array.isArray(item)) {
      throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', tableApi, path, item);
    }
    const { pt, color: ink } = options(tableApi, item, 'tableBorder', path + '.');
    // src/gen-objects.ts:810. The §5 exception: a pt that is not a number
    // (the demos pass "1") becomes the 1 pt default whatever its value.
    let w = 12700;
    if (typeof pt === 'number') {
      check(Number.isFinite(pt) && pt >= 0, tableApi, path + '.pt', pt);
      w = Math.round(pt * 12700);
      check(w <= 20116800, tableApi, path + '.pt', pt);
    }
    out[side] = { w, solid: color(ink === undefined ? '666666' : ink, tableApi, path + '.') };
  }
  return out;
}

// src/gen-objects.ts:774-790 (STEP 2 A-B): M1 cells are { text, options }
// objects with string text; plain strings and run arrays stay M2, as do
// colspan/rowspan (read from cell options upstream).
function tableCell(cell, i) {
  const base = `rows[0][${i}]`;
  if (typeof cell === 'string' || typeof cell === 'number') {
    throw new PptxGenJSCompatError('UNSUPPORTED_API', tableApi, base, cell);
  }
  check(cell !== null && typeof cell === 'object' && !Array.isArray(cell), tableApi, base, cell);
  const { text, options: opts = {} } = options(tableApi, cell, 'tableCell', base + '.');
  if (typeof text !== 'string') {
    if (typeof text === 'number' || (text !== null && typeof text === 'object')) {
      throw new PptxGenJSCompatError('UNSUPPORTED_API', tableApi, base + '.text', text);
    }
    check(false, tableApi, base + '.text', text);
  }
  const prefix = base + '.options.';
  const o = options(tableApi, opts, 'tableCellOptions', prefix);
  // src/gen-objects.ts:830-834 with src/gen-xml.ts:300-303: with no
  // hyperlinks (no links in M1) the table color defaults to black and the
  // cell inherits it.
  const ink = color(o.color === undefined ? '000000' : o.color, tableApi, prefix);
  // src/gen-xml.ts:846-857. justify stays M2.
  let align;
  if (o.align !== undefined) {
    if (o.align === 'justify') throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', tableApi, prefix + 'align', o.align);
    const aligns = { left: 'l', center: 'ctr', right: 'r' };
    check(typeof o.align === 'string' && Object.hasOwn(aligns, o.align), tableApi, prefix + 'align', o.align);
    align = aligns[o.align];
  }
  // Table font 12 pt: DEF_FONT_SIZE (src/core-enums.ts:23) through the table
  // default (src/gen-objects.ts:829). Newlines split paragraphs, as for text.
  // A lone CR splits too: it would survive /\r*\n/ normalization and stay in
  // the run text, but plan runs must not contain line breaks (Rust
  // validate_paragraphs), so recording it would fail only at write time.
  const paragraphs = text.replace(/\r*\n/g, '\n').replace(/\r/g, '\n').split('\n')
    .map(line => ({ align, runs: line ? [{ text: line, sz: 1200, color: ink }] : [] }));
  return { paragraphs, margins: cellMargins(o.margin, prefix), borders: cellBorder(o.border, prefix) };
}

// Upstream writes each cell's edges independently
// (src/gen-xml.ts:344-362), but ooxml-pptx `set_border` couples both sides
// of a shared edge (ADR-0013 §3). M1 rejects differing normalized lines
// before recording the table (ADR-0037 unit 11, owner decision 2026-12-30).
function sameBorder(a, b) {
  if (a === null || b === null) return a === b;
  if (a.w !== b.w) return false;
  const [x, y] = [a.solid, b.solid];
  if (x.rgb !== undefined || y.rgb !== undefined) return x.rgb === y.rgb;
  return x.scheme === y.scheme;
}

// src/slide.ts:231-234; src/gen-objects.ts:731-770 (addTableDefinition).
// M1 accepts only the one-row heading-table form; anything else is refused
// without recording anything.
export function tableObject(rows, input, size, index) {
  // src/gen-objects.ts:748-762 (STEP 1): null, empty and non-array rows.
  // Without an array there are no row paths to report, as for the facade.
  if (!Array.isArray(rows)) throw new PptxGenJSCompatError('UNSUPPORTED_API', tableApi, undefined, rows);
  if (rows.length !== 1) {
    if (rows.length === 0) check(false, tableApi, 'rows', rows);
    throw new PptxGenJSCompatError('UNSUPPORTED_API', tableApi, 'rows', rows);
  }
  const cells = rows[0];
  if (!Array.isArray(cells)) throw new PptxGenJSCompatError('UNSUPPORTED_API', tableApi, 'rows[0]', cells);
  // ooxml-pptx table_add.rs:79-86 caps columns before allocating the grid.
  check(cells.length > 0 && cells.length <= 1000, tableApi, 'rows[0]', cells);
  const o = options(tableApi, input);
  // Cells before coordinates and widths, as upstream runs STEP 2 first.
  // Holes read as undefined at every index, but map skips them and would
  // record nulls, so each index is visited explicitly.
  const normalized = [];
  for (let i = 0; i < cells.length; i++) normalized.push(tableCell(cells[i], i));
  for (let c = 0; c + 1 < normalized.length; c++) {
    const next = c + 1;
    if (!sameBorder(normalized[c].borders.right, normalized[next].borders.left)) {
      const original = cells[next]?.options?.border?.[3] ?? normalized[next].borders.left;
      throw new PptxGenJSCompatError('INVALID_VALUE', tableApi, `rows[0][${next}].options.border[3]`, original);
    }
  }
  // src/gen-xml.ts:109,180: with colW the frame defaults to 75% of the
  // captured width. Without h the height is always 914400 EMU.
  const { frameCx: cx = Math.round(0.75 * size.cx), grid } = tableGrid(o, cells.length, size.cx);
  // add_table divides the frame equally before applying the explicit grid.
  check(cx >= cells.length, tableApi, 'w', cx);
  return {
    kind: 'table',
    rect: {
      x: tableCoordinate(o.x, size.cx, 'x'), y: tableCoordinate(o.y, size.cy, 'y'),
      cx, cy: 914400,
    },
    grid, rowHeights: [0], rows: [{ cells: normalized }],
  };
}

// src/slide.ts:241-244; src/gen-xml.ts:1065,1211-1256,1279,1304
export function textObject(text, input, size, index) {
  const o = options(api, input);
  const { shape = 'rect' } = o;
  const object = frame(api, shape, o, size, index);
  object.body = body(o);
  const defaults = style(o, '');
  const alignments = { left: 'l', center: 'ctr', right: 'r', justify: 'just' };
  if (o.align !== undefined) choice(alignments, o.align, 'align');
  // src/slide.ts:242, src/gen-xml.ts:1202-1211,1065: numeric zero becomes empty.
  const scalar = typeof text === 'string' || typeof text === 'number';
  check(scalar || Array.isArray(text), api, 'text', text);
  const items = scalar ? [{ text }] : text.length ? text : [{ text: '' }];
  let paragraph, previous;
  for (const [i, item] of items.entries()) {
    const path = 'text[' + i + '].';
    const { text: raw, options: opts = {} } = options(api, item, 'run', path);
    check(typeof raw === 'string' || typeof raw === 'number', api, path + 'text', raw);
    const prefix = path + 'options.';
    const r = options(api, opts, 'runOptions', prefix);
    const run = style(r, prefix, defaults);
    defaults.sz ??= run.sz;
    const align = r.align === undefined ? o.align : r.align;
    const token = align === undefined ? undefined : choice(alignments, align, prefix + 'align');
    if (align && previous !== r.align) paragraph = undefined;
    previous = r.align;
    const normalized = String(raw || '').replace(/\r*\n/g, '\r\n');
    const lines = normalized.endsWith('\n') ? [normalized] : normalized.split('\r\n');
    for (const line of lines) {
      if (!paragraph) {
        paragraph = { align: token, runs: [] };
        object.paragraphs.push(paragraph);
      }
      if (line) paragraph.runs.push({ text: line, ...run });
      if (r.breakLine || lines.length > 1) paragraph = undefined;
    }
  }
  return object;
}
