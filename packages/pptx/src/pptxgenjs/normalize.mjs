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
  for (const key of Reflect.ownKeys(input)) {
    if (!contracts[contract].includes(key)) {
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
  const sz = Math.round(check(Number.isFinite(n), api, key, n) * 100);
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
  if (/^#?[\da-f]{6}$/i.test(value)) return { rgb: value.replace('#', '').toUpperCase() };
  check(/^(tx[12]|bg[12]|accent[1-6])$/.test(value), api, prefix + 'color', value);
  return { scheme: value };
}

// src/gen-xml.ts:397-405,1083-1086. Plan order is left, top, right, bottom.
function insets(margin, api) {
  const m = Array.isArray(margin) ? margin : Array(4).fill(margin);
  check(m.length <= 4, api, 'margin', margin);
  return [0, 3, 1, 2].map(i => points(m[i] === undefined ? 0 : m[i], api, 'margin', 2147483647));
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
  let line;
  if (o.line !== undefined) {
    const { width = 1, color: ink = '333333' } = options(api, o.line, 'line', 'line.');
    const w = points(width === 0 ? 1 : width, api, 'line.width', 20116800);
    line = { w, solid: color(ink, api, 'line.') };
  }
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
    sz: o.fontSize === undefined ? defaults.sz : fontSize(o.fontSize, api, prefix + 'fontSize'),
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
  check(typeof text === 'string' || Array.isArray(text), api, 'text', text);
  const items = typeof text === 'string' ? [{ text }] : text.length ? text : [{ text: '' }];
  let paragraph, previous;
  for (const [i, item] of items.entries()) {
    const path = 'text[' + i + '].';
    const { text: raw, options: opts = {} } = options(api, item, 'run', path);
    check(typeof raw === 'string', api, path + 'text', raw);
    const prefix = path + 'options.';
    const r = options(api, opts, 'runOptions', prefix);
    const run = style(r, prefix, defaults);
    defaults.sz ??= run.sz;
    const align = r.align === undefined ? o.align : r.align;
    const token = align === undefined ? undefined : choice(alignments, align, prefix + 'align');
    if (align && previous !== r.align) paragraph = undefined;
    previous = r.align;
    const normalized = raw.replace(/\r*\n/g, '\r\n');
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
