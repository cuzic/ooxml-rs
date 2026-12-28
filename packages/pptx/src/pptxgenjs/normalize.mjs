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
  const { width, color: ink, dashType, beginArrowType, endArrowType } = options(api, input, 'line', 'line.');
  // src/gen-xml.ts:511-513 writes dash and arrowheads verbatim when present.
  const dashes = ['solid', 'dash', 'dashDot', 'lgDash', 'lgDashDot', 'lgDashDotDot', 'sysDash', 'sysDot'];
  const arrows = ['none', 'arrow', 'diamond', 'oval', 'stealth', 'triangle'];
  const extras = {
    dash: dashType === undefined ? undefined : check(dashes.includes(dashType), api, 'line.dashType', dashType),
    head: beginArrowType === undefined ? undefined : check(arrows.includes(beginArrowType), api, 'line.beginArrowType', beginArrowType),
    tail: endArrowType === undefined ? undefined : check(arrows.includes(endArrowType), api, 'line.endArrowType', endArrowType),
  };
  // src/gen-objects.ts:684-692 supplies both defaults only for addShape here.
  if (api === 'slide.addShape') {
    const w = points(width === undefined || width === 0 ? 1 : width, api, 'line.width', 20116800);
    return { w, solid: color(ink === undefined ? '333333' : ink, api, 'line.'), ...extras };
  }
  // src/gen-objects.ts:1062 and src/gen-xml.ts:508-511 omit width and
  // color independently. Plan v1 requires both for every recorded text line.
  const bare = (width === undefined || width === 0) && ink === undefined
    && extras.dash === undefined && extras.head === undefined && extras.tail === undefined;
  if (bare) return undefined;
  if (width === undefined || width === 0 || ink === undefined) {
    throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, 'line', input);
  }
  return { w: points(width, api, 'line.width', 20116800), solid: color(ink, api, 'line.'), ...extras };
}

// src/gen-utils.ts:242-272; src/gen-xml.ts:519-531,614-627. Falsy numerics
// become upstream defaults; NaN is refused as non-numeric even though falsy.
function shadow(api, input) {
  if (input === undefined) return undefined;
  const o = options(api, input, 'shadow', 'shadow.');
  const type = check(o.type === 'outer' || o.type === 'inner' || o.type === 'none', api, 'shadow.type', o.type);
  const or = (value, key, standard) => {
    if (!value && !Number.isNaN(value)) return standard;
    return check(typeof value === 'number' && Number.isFinite(value), api, key, value);
  };
  // src/gen-xml.ts:521-524: blur and offset are points; angle is rounded
  // after the range check (src/gen-utils.ts:252-260), opacity is a fraction.
  const blur = points(or(o.blur, 'shadow.blur', 8), api, 'shadow.blur', 27273042316900);
  const distance = points(or(o.offset, 'shadow.offset', 4), api, 'shadow.offset', 27273042316900);
  const angle = or(o.angle, 'shadow.angle', 270);
  check(angle >= 0 && angle <= 359, api, 'shadow.angle', o.angle);
  const opacity = or(o.opacity, 'shadow.opacity', 0.75);
  check(opacity >= 0 && opacity <= 1, api, 'shadow.opacity', o.opacity);
  // src/gen-utils.ts:266-272 strips one leading '#' but keeps scheme names;
  // those would be invalid srgbClr values, so they are refused instead.
  const raw = o.color === undefined ? '000000'
    : check(typeof o.color === 'string', api, 'shadow.color', o.color).replace(/^#/, '');
  check(/^[0-9a-fA-F]{6}$/.test(raw), api, 'shadow.color', o.color);
  if (type === 'none') return undefined;
  const rgb = raw.toUpperCase();
  // src/gen-xml.ts:523: the default 270 applies to the rounded angle, so 0.4 becomes 270.
  const direction = (Math.round(angle) || 270) * 60000;
  const alpha = Math.round(opacity * 100000);
  return { [type]: { blur, distance, direction, color: { rgb }, alpha } };
}

// ShapeType entries with an "adj" guide in ooxml-pptx/src/write/preset_geometry.rs.
const adjPresets = new Set(`
bevel bracePair bracketPair can chevron cube diagStripe donut hexagon homePlate horizontalScroll
leftBracket moon noSmoking octagon parallelogram plaque plus rightBracket round1Rect roundRect
smileyFace snip1Rect star10 star12 star16 star24 star32 star4 star5 star6 star7 star8 sun
teardrop trapezoid triangle verticalScroll
`.trim().split(/\s+/));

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
  // src/gen-utils.ts:97-99; src/gen-xml.ts:153-155. Falsy rotate writes no
  // attribute; larger than 360 gets one -360 correction, as upstream.
  let rot;
  if (o.rotate !== undefined) {
    check(typeof o.rotate === 'number' && Number.isFinite(o.rotate), api, 'rotate', o.rotate);
    if (o.rotate) {
      rot = Math.round((o.rotate > 360 ? o.rotate - 360 : o.rotate) * 60000);
      check(rot >= -2147483648 && rot <= 2147483647, api, 'rotate', o.rotate);
    }
  }
  // src/gen-xml.ts:153-154 writes each flip only when set.
  for (const key of ['flipH', 'flipV']) {
    if (o[key] !== undefined) check(typeof o[key] === 'boolean', api, key, o[key]);
  }
  // src/gen-xml.ts:489-490. Inches times EMU, scaled by the smaller side.
  // Upstream always names the guide `adj`. Reject presets lacking that exact guide.
  let geometry = { preset };
  if (o.rectRadius !== undefined && o.rectRadius !== 0) {
    check(typeof o.rectRadius === 'number' && Number.isFinite(o.rectRadius) && o.rectRadius > 0,
      api, 'rectRadius', o.rectRadius);
    check(adjPresets.has(preset), api, 'rectRadius', o.rectRadius);
    const adj = Math.round((o.rectRadius * 914400 * 100000) / Math.min(rect.cx, rect.cy));
    // The plan uses i64. Its inclusive maximum rounds to 2 ** 63 in JS.
    check(adj >= -(2 ** 63) && adj < 2 ** 63, api, 'rectRadius', o.rectRadius);
    geometry = { preset, adj: [['adj', adj]] };
  }
  // Shapes have null text (src/gen-objects.ts:676), so src/gen-xml.ts:1160
  // skips the whole text body, including the wrap branch at src/gen-xml.ts:1080.
  // isTextBox is opt-in upstream, outside the v1 option contract.
  return {
    kind: 'shape', name: o.objectName || (shape ? 'Shape ' : 'Text ') + index,
    rect, rot, flipH: o.flipH || undefined, flipV: o.flipV || undefined,
    geometry, textBox: false, fill, line, shadow: shadow(api, o.shadow), body: {}, paragraphs: [],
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
