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

const backgroundApi = 'slide.background';

// src/slide.ts:108-112; src/gen-objects.ts:1142-1176; src/gen-xml.ts:89-97
export function backgroundProp(input) {
  const o = options(backgroundApi, input);
  // src/gen-utils.ts:188-214: without `color` upstream warns and writes
  // black; ours refuses (a missing value fails the string check below).
  // `type`/`alpha`/`fill`/`src`/`path`/`data` are outside the M1 unit 6
  // contract (image backgrounds are m1u10).
  const solid = color(o.color, backgroundApi, '');
  if (o.transparency !== undefined) solid.alpha = alpha(o.transparency, backgroundApi, 'transparency');
  return { plan: { solid }, src: { ...o } };
}

const slideNumberApi = 'slide.slideNumber';

// src/slide.ts:146-150; src/gen-xml.ts:698-749
export function slideNumberProp(input, size) {
  const o = options(slideNumberApi, input);
  // src/gen-xml.ts:710-711: x/y default to 0, w to 800000 EMU and h to
  // 300000 EMU. The `?:` also maps a numeric 0 to the default; a numeric
  // string still goes through getSmartParseNumber.
  const rect = {
    x: o.x === undefined ? 0 : coordinate(o.x, size.cx, slideNumberApi, 'x'),
    y: o.y === undefined ? 0 : coordinate(o.y, size.cy, slideNumberApi, 'y'),
    cx: o.w === undefined || o.w === 0 ? 800000 : coordinate(o.w, size.cx, slideNumberApi, 'w'),
    cy: o.h === undefined || o.h === 0 ? 300000 : coordinate(o.h, size.cy, slideNumberApi, 'h'),
  };
  // src/gen-xml.ts:701,742-745: align defaults to 'left'; only the l/c/r
  // starts are honored ('justify' silently becomes 'l' upstream, ours
  // refuses it).
  const alignToken = { left: 'l', center: 'ctr', right: 'r' };
  check(o.align === undefined || (typeof o.align === 'string' && Object.hasOwn(alignToken, o.align)), slideNumberApi, 'align', o.align);
  // src/gen-xml.ts:718-728: the margin array is top/right/bottom/left
  // (unlike text margins at src/gen-xml.ts:397-400); a number covers every
  // side. Plan order is left, top, right, bottom.
  let insets;
  if (o.margin !== undefined) {
    const m = Array.isArray(o.margin) ? o.margin : Array(4).fill(o.margin);
    check(m.length <= 4, slideNumberApi, 'margin', o.margin);
    insets = [3, 0, 1, 2].map(i => points(m[i] === undefined ? 0 : m[i], slideNumberApi, 'margin', 2147483647));
  }
  // src/gen-xml.ts:729-731 replaces substrings ('topping' would become
  // 'ting'); ours only takes the full names.
  check(o.valign === undefined || ['top', 'middle', 'bottom'].includes(o.valign), slideNumberApi, 'valign', o.valign);
  const anchor = o.valign === undefined ? undefined : { top: 't', middle: 'ctr', bottom: 'b' }[o.valign];
  if (o.fontFace !== undefined) check(typeof o.fontFace === 'string', slideNumberApi, 'fontFace', o.fontFace);
  // src/gen-xml.ts:746 reads `bold` for truthiness and writes b="0" when it
  // is falsy or missing; ours requires a boolean but still emits false, so
  // a bold layout placeholder cannot make the number bold.
  if (o.bold !== undefined) check(typeof o.bold === 'boolean', slideNumberApi, 'bold', o.bold);
  // src/gen-xml.ts:734-739: the size/color/face block exists when fontFace,
  // fontSize or color is set, and its sz defaults to 12. A zero fontSize
  // behaves as missing (`|| 12`), as with text runs.
  const ink = o.color === undefined ? undefined : color(o.color, slideNumberApi, '');
  const sz = o.fontSize === undefined || o.fontSize === 0 ? undefined : fontSize(o.fontSize, slideNumberApi, 'fontSize');
  const run = {
    sz: sz ?? (ink === undefined && o.fontFace === undefined ? undefined : 1200),
    b: o.bold ?? false,
    color: ink,
    font: o.fontFace,
  };
  const src = { ...o };
  if (Array.isArray(o.margin)) src.margin = [...o.margin];
  return { plan: { rect, align: alignToken[o.align ?? 'left'], body: { anchor, insets }, run }, src };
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
