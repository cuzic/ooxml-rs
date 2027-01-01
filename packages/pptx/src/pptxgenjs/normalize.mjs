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
function color(value, api, prefix, key = prefix + 'color') {
  check(typeof value === 'string', api, key, value);
  const token = value.replace(/^#/, '');
  if (/^[\da-f]{6}$/i.test(token)) return { rgb: token.toUpperCase() };
  check(/^(tx[12]|bg[12]|accent[1-6])$/.test(token), api, key, value);
  return { scheme: token };
}

// A ShapeFillProps object (src/core-interfaces.ts:175-200) as the solid colour,
// or undefined for `type: 'none'`, which upstream writes as no fill element
// (src/gen-utils.ts:198,206-213). A colour or transparency next to 'none' is
// still checked, then unused, as upstream ignores it (like `shadow.type: 'none'`).
function fillColor(api, input, contract, prefix) {
  const f = options(api, input, contract, prefix);
  check(f.type === undefined || f.type === 'solid' || f.type === 'none', api, prefix + 'type', f.type);
  if (f.type === 'none') {
    if (f.color !== undefined) color(f.color, api, prefix);
    if (f.transparency !== undefined) alpha(f.transparency, api, prefix + 'transparency');
    return undefined;
  }
  const solid = color(f.color, api, prefix);
  if (f.transparency !== undefined) solid.alpha = alpha(f.transparency, api, prefix + 'transparency');
  return solid;
}

// `slide.bkgd` and `slide.color` (src/slide.ts:86-92,122-125) take a bare colour.
export function slideColor(value, api) {
  try {
    return color(value, api, '');
  } catch {
    throw new PptxGenJSCompatError('INVALID_VALUE', api, undefined, value);
  }
}

// src/gen-xml.ts:397-405,1083-1086. Plan order is left, top, right, bottom.
function insets(margin, api) {
  const m = Array.isArray(margin) ? margin : Array(4).fill(margin);
  check(m.length <= 4, api, 'margin', margin);
  return [0, 3, 1, 2].map(i => points(m[i] === undefined ? 0 : m[i], api, 'margin', 2147483647));
}

// An empty `{}` line is upstream's bare `<a:ln>`: addText always has a line
// object (src/gen-objects.ts:1062), addShape `{ type: 'none' }` when none is
// given (src/gen-objects.ts:671), and src/gen-xml.ts:507-515 writes `<a:ln>`
// for any line object, its width and color only when set.
function outline(api, input) {
  if (input === undefined) return {};
  const { width: raw, color: ink, dashType, beginArrowType, endArrowType } = options(api, input, 'line', 'line.');
  // src/gen-utils.ts:87-89 (valToPts): a numeric string is its number (demo_text.mjs:182 `width: "2"`).
  const width = typeof raw === 'string' && raw.trim() !== '' && Number.isFinite(Number(raw)) ? Number(raw) : raw;
  // Upstream tests the option before converting it (`width || 1`, src/gen-objects.ts:684-692;
  // `line.width ?`, src/gen-xml.ts:508): the string "0" is truthy and writes w="0" (review M1).
  const unset = width === undefined || (width === 0 && typeof raw !== 'string');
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
    const w = points(unset ? 1 : width, api, 'line.width', 20116800);
    return { w, solid: color(ink === undefined ? '333333' : ink, api, 'line.'), ...extras };
  }
  // src/gen-objects.ts:1062 and src/gen-xml.ts:508-511 omit width and
  // color independently. Plan v1 requires both for every recorded text line.
  const bare = unset && ink === undefined
    && extras.dash === undefined && extras.head === undefined && extras.tail === undefined;
  if (bare) return {};
  if (unset || ink === undefined) {
    throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, 'line', input);
  }
  return { w: points(width, api, 'line.width', 20116800), solid: color(ink, api, 'line.'), ...extras };
}

// types/index.d.ts:945-959; src/gen-objects.ts:1211-1228; src/gen-xml.ts:414-419,1003-1012.
// Upstream takes url when both are present but then writes a slide-typed
// relationship for it (src/gen-objects.ts:1221-1226), so both is refused.
// An empty url and a non-positive slide are refused; the range against the
// final deck is checked by Rust (LinkSlideNotFound).
function link(value, api, base) {
  const o = options(api, value, 'hyperlink', base + '.');
  if (o.url !== undefined) check(typeof o.url === 'string' && o.url.length > 0, api, base + '.url', o.url);
  if (o.slide !== undefined) check(Number.isInteger(o.slide) && o.slide >= 1, api, base + '.slide', o.slide);
  check(o.url !== undefined || o.slide !== undefined, api, base, value);
  check(o.url === undefined || o.slide === undefined, api, base, value);
  if (o.tooltip !== undefined) check(typeof o.tooltip === 'string', api, base + '.tooltip', o.tooltip);
  return {
    ...(o.url !== undefined ? { url: o.url } : { slide: o.slide }),
    ...(o.tooltip === undefined ? {} : { tooltip: o.tooltip }),
  };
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
  // src/gen-xml.ts:523: addShape does not call correctShadowOptions, so it only rounds the
  // product (0.4 -> 24000). addText and images round the angle first (0.4 -> 0 -> 270).
  const direction = api === 'slide.addShape' ? Math.round(angle * 60000) : (Math.round(angle) || 270) * 60000;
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

// src/gen-utils.ts:97-99; src/gen-xml.ts:153-155. Falsy rotate writes no
// attribute; larger than 360 gets one -360 correction, as upstream. Each
// flip is written only when set (src/gen-xml.ts:153-154).
function rotation(api, o) {
  let rot;
  if (o.rotate !== undefined) {
    check(typeof o.rotate === 'number' && Number.isFinite(o.rotate), api, 'rotate', o.rotate);
    if (o.rotate) {
      rot = Math.round((o.rotate > 360 ? o.rotate - 360 : o.rotate) * 60000);
      check(rot >= -2147483648 && rot <= 2147483647, api, 'rotate', o.rotate);
    }
  }
  for (const key of ['flipH', 'flipV']) {
    if (o[key] !== undefined) check(typeof o[key] === 'boolean', api, key, o[key]);
  }
  return rot;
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
  if (o.isTextBox !== undefined) check(typeof o.isTextBox === 'boolean', api, 'isTextBox', o.isTextBox);
  const { x = shape ? 1 : 0, y = shape ? 1 : 0, w = shape ? 1 : '75%', h = shape ? 1 : 0 } = o;
  const rect = {
    x: coordinate(x, size.cx, api, 'x'), y: coordinate(y, size.cy, api, 'y'),
    cx: coordinate(w, size.cx, api, 'w'), cy: coordinate(h, size.cy, api, 'h'),
  };
  let fill = { none: true };
  if (typeof o.fill === 'string') {
    // src/gen-utils.ts:195 (genXmlColorSelection), src/gen-xml.ts:505: a string is the solid colour.
    fill = { solid: color(o.fill, api, '', 'fill') };
  } else if (o.fill !== undefined) {
    const solid = fillColor(api, o.fill, 'fill', 'fill.');
    // src/gen-utils.ts:198,206-213: `type: 'none'` writes no fill element at all (src/gen-xml.ts:505).
    fill = solid && { solid };
  }
  const line = outline(api, o.line);
  const rot = rotation(api, o);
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
  // src/gen-xml.ts:422: `isTextBox` (addText only) adds txBox="1".
  // A top-level hyperlink is the shape's click action
  // (src/gen-objects.ts:714-715, src/gen-xml.ts:414-419); runs do not
  // inherit it, unlike upstream's scalar addText form (known difference).
  return {
    kind: 'shape', name: o.objectName || (shape ? 'Shape ' : 'Text ') + index,
    rect, rot, flipH: o.flipH || undefined, flipV: o.flipV || undefined,
    geometry, textBox: o.isTextBox === true, fill, line, shadow: shadow(api, o.shadow),
    link: o.hyperlink === undefined ? undefined : link(o.hyperlink, api, 'hyperlink'),
    body: {}, paragraphs: [],
  };
}

export function shapeObject(preset, input, size, index) {
  const api = 'slide.addShape';
  return frame(api, preset, options(api, input), size, index);
}

// Media sources by plan object. JSON.stringify skips the WeakMap, so the plan
// stays plain data; `write()` loads each source and fills in the plan index.
export const mediaSources = new WeakMap();

// Per-item limit, equal to the Rust side's provisional MAX_MEDIA (plan.rs).
export const MAX_MEDIA = 16 * 1024 * 1024;

// src/gen-objects.ts:395-398,419-433; src/gen-media.ts:54-102. `data` needs
// a base64 header (upstream logs an error and drops the image, ours
// refuses); the kind is the MIME type in `data` or the extension of `path`.
// SVG is for pictures only (m1u12); a background refuses it. `jpg` is `jpeg` (src/gen-objects.ts:1154).
function mediaSource(api, o, allowSvg = false) {
  const hasData = o.data !== undefined && o.data !== '', hasPath = o.path !== undefined && o.path !== '';
  check(hasData !== hasPath, api, hasData ? 'path' : 'data', hasData ? o.path : o.data);
  let extn, source;
  if (hasData) {
    check(typeof o.data === 'string' && /base64,/i.test(o.data), api, 'data', o.data);
    const mime = /image\/(\w+);/.exec(o.data);
    // src/gen-objects.ts:419-433: the MIME subtype as written (any case), svg by substring, else png.
    extn = (mime ? mime[1] : o.data.toLowerCase().includes('image/svg+xml') ? 'svg' : 'png').toLowerCase();
    const payload = o.data.slice(o.data.search(/base64,/i) + 7).replace(/\s/g, '');
    check(/^[A-Za-z0-9+/]*={0,2}$/.test(payload) && payload.length % 4 !== 1, api, 'data', o.data);
    check(payload.length / 4 * 3 <= MAX_MEDIA, api, 'data', o.data);
    source = { data: payload };
  } else {
    check(typeof o.path === 'string', api, 'path', o.path);
    extn = (o.path.substring(o.path.lastIndexOf('/') + 1).split('?')[0].split('.').pop().split('#')[0] || 'png').toLowerCase();
    check(!/^http:/i.test(o.path), api, 'path', o.path);
    source = { path: o.path };
  }
  if (extn === 'svg' && !allowSvg) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, hasData ? 'data' : 'path', hasData ? o.data : o.path);
  if (extn === 'jpg') extn = 'jpeg';
  check(extn === 'png' || extn === 'jpeg' || extn === 'gif' || extn === 'svg', api, hasData ? 'data' : 'path', hasData ? o.data : o.path);
  return { ...source, kind: extn };
}

const imageApi = 'slide.addImage';

// src/gen-xml.ts:593-601 and :46-78 (ImageSizingXml). Upstream takes the object's own w and h
// as the image size (it never reads the file), and the box defaults to that size. The box
// replaces the extent; x and y of the object stay.
// Negative srcRect edges extend the source bounds (contain and oversized crop).
// A falsy `type` writes no sizing upstream and ours records none.
function sizing(input, rect, size) {
  check(input && typeof input === 'object' && !Array.isArray(input), imageApi, 'sizing', input);
  const s = options(imageApi, input, 'sizing', 'sizing.');
  if (!s.type) return undefined;
  check(s.type === 'contain' || s.type === 'cover' || s.type === 'crop', imageApi, 'sizing.type', s.type);
  const part = (value, axis, key) => value ? coordinate(value, axis, imageApi, 'sizing.' + key) : undefined;
  const box = { cx: part(s.w, size.cx, 'w') ?? rect.cx, cy: part(s.h, size.cy, 'h') ?? rect.cy };
  const [boxX, boxY] = [part(s.x, size.cx, 'x') ?? 0, part(s.y, size.cy, 'y') ?? 0];
  const img = { w: rect.cx, h: rect.cy }, dim = { w: box.cx, h: box.cy, x: boxX, y: boxY };
  const pct = (a, b) => Math.round(1e5 * (a / b)); // gen-xml.ts:72-75 order of operations
  let l, t, r, b;
  if (s.type === 'crop') {
    l = pct(dim.x, img.w); r = pct(img.w - (dim.x + dim.w), img.w);
    t = pct(dim.y, img.h); b = pct(img.h - (dim.y + dim.h), img.h);
  } else {
    const imgRatio = img.h / img.w, boxRatio = dim.h / dim.w;
    const basedOnBox = boxRatio > imgRatio;
    // cover (:47-55) is box based when the box is taller, contain (:57-66) is width based then.
    const widthFixed = s.type === 'cover' ? !basedOnBox : basedOnBox;
    const width = widthFixed ? dim.w : dim.h / imgRatio;
    const height = widthFixed ? dim.w * imgRatio : dim.h;
    l = r = Math.round(1e5 * 0.5 * (1 - dim.w / width));
    t = b = Math.round(1e5 * 0.5 * (1 - dim.h / height));
  }
  // DrawingML ST_Percentage uses signed 32-bit integers.
  check([l, t, r, b].every(n => n >= -2147483648 && n <= 2147483647), imageApi, 'sizing', input);
  // Opposite edges that reach 100000 leave nothing to show; Rust refuses them, so refuse at call time.
  check(l + r < 1e5 && t + b < 1e5, imageApi, 'sizing', input);
  return { box, srcRect: { l, t, r, b } };
}

// src/gen-objects.ts:385-470; src/gen-xml.ts:556-628. `imageCount` is the
// number of images already on the slide (the `Image N` default, :404).
export function imageObject(input, size, imageCount) {
  const o = options(imageApi, input);
  const source = mediaSource(imageApi, o, true);
  if (o.objectName !== undefined) check(typeof o.objectName === 'string', imageApi, 'objectName', o.objectName);
  if (o.altText !== undefined) check(typeof o.altText === 'string', imageApi, 'altText', o.altText);
  // src/gen-objects.ts:395-398,424-427: x, y default to 0; w, h to 1 inch when falsy.
  const number = (value, axis, key, standard) => !value
    ? standard : coordinate(value, axis, imageApi, key);
  const rect = {
    x: number(o.x, size.cx, 'x', 0), y: number(o.y, size.cy, 'y', 0),
    cx: number(o.w, size.cx, 'w', 914400), cy: number(o.h, size.cy, 'h', 914400),
  };
  // src/gen-objects.ts:459, src/gen-xml.ts:581,590: a truthy transparency writes
  // `a:alphaModFix amt=round((100 - t) * 1000)`; ImageProps documents 0-100
  // (src/core-interfaces.ts:562-569), so other values are refused (§5).
  const opacity = o.transparency === undefined ? undefined : alpha(o.transparency, imageApi, 'transparency');
  // src/gen-objects.ts:429: `typeof opt.rounding === 'boolean' ? opt.rounding : false`;
  // ours refuses other types. src/gen-xml.ts:611 writes an ellipse for true.
  if (o.rounding !== undefined) check(typeof o.rounding === 'boolean', imageApi, 'rounding', o.rounding);
  const crop = o.sizing ? sizing(o.sizing, rect, size) : undefined;
  if (crop) Object.assign(rect, crop.box);
  const object = {
    kind: 'picture', name: o.objectName || 'Image ' + imageCount, rect,
    ...(crop ? { crop: crop.srcRect } : {}), ...(o.rounding ? { rounding: true } : {}),
    rot: rotation(imageApi, o), flipH: o.flipH || undefined, flipV: o.flipV || undefined,
    alpha: opacity,
    // src/gen-xml.ts:559: `altText || image`, where image is the path or 'preencoded.png'
    // (src/gen-objects.ts:416).
    altText: o.altText || source.path || 'preencoded.png',
    shadow: shadow(imageApi, o.shadow),
    // src/gen-objects.ts:1211-1228; src/gen-xml.ts:575-580: the click action, as for addShape.
    link: o.hyperlink === undefined ? undefined : link(o.hyperlink, imageApi, 'hyperlink'),
  };
  mediaSources.set(object, source);
  return object;
}

const backgroundApi = 'slide.background';

// src/slide.ts:108-112; src/gen-objects.ts:1142-1176; src/gen-xml.ts:89-97
export function backgroundProp(input) {
  const o = options(backgroundApi, input);
  // src/gen-xml.ts:90-93: an image wins over a colour upstream, which drops the
  // colour silently; ours refuses the combination (ADR-0037 §5).
  if (o.data !== undefined || o.path !== undefined) {
    for (const key of ['color', 'transparency']) {
      if (o[key] !== undefined) throw new PptxGenJSCompatError('INVALID_VALUE', backgroundApi, key, o[key]);
    }
    const { kind, ...source } = mediaSource(backgroundApi, o);
    const image = {};
    mediaSources.set(image, { ...source, kind });
    return { plan: { image }, src: { ...o } };
  }
  // src/gen-utils.ts:188-214: without `color` upstream warns and writes
  // black; ours refuses (a missing value fails the string check below).
  // `type`/`alpha`/`fill`/`src` are outside the contract.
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
    cx: o.w === undefined || o.w === 0 || o.w === '' ? 800000 : coordinate(o.w, size.cx, slideNumberApi, 'w'),
    cy: o.h === undefined || o.h === 0 || o.h === '' ? 300000 : coordinate(o.h, size.cy, slideNumberApi, 'h'),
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
  // An empty fontFace is falsy upstream (`fontFace || fontSize || color`, :734): unset.
  const face = o.fontFace || undefined;
  const ink = o.color === undefined ? undefined : color(o.color, slideNumberApi, '');
  const sz = o.fontSize === undefined || o.fontSize === 0 ? undefined : fontSize(o.fontSize, slideNumberApi, 'fontSize');
  const run = {
    sz: sz ?? (ink === undefined && face === undefined ? undefined : 1200),
    b: o.bold ?? false,
    color: ink,
    font: face,
  };
  const src = { ...o };
  if (Array.isArray(o.margin)) src.margin = [...o.margin];
  return { plan: { rect, align: alignToken[o.align ?? 'left'], body: { anchor, insets }, run }, src };
}

const api = 'slide.addText';
const alignments = { left: 'l', center: 'ctr', right: 'r', justify: 'just' };
function choice(map, value, key, api = 'slide.addText') {
  check(typeof value === 'string' && Object.hasOwn(map, value), api, key, value);
  return map[value];
}

// src/gen-objects.ts:1069-1071,1093-1095; src/gen-xml.ts:1080-1109
// A placeholder inherits its layout's body properties, so only assigned
// options are written for it (`inherit`).
function body(o, inherit = false) {
  const { valign = inherit ? undefined : 'middle', wrap = inherit ? undefined : true, fit = inherit ? undefined : 'none' } = o;
  if (wrap !== undefined) check(typeof wrap === 'boolean', api, 'wrap', wrap);
  return {
    anchor: valign === undefined ? undefined : choice({ top: 't', middle: 'ctr', bottom: 'b' }, valign, 'valign'),
    wrap: wrap === undefined ? undefined : wrap ? 'square' : 'none',
    autofit: fit === undefined ? undefined : choice({ none: undefined, shrink: 'normal', resize: 'shape' }, fit, 'fit'),
    insets: o.margin === undefined ? undefined : insets(o.margin, api),
  };
}

// src/gen-objects.ts:1083; src/gen-xml.ts:970-974,988,994. Returns { u, uFill }:
// `underline.color` is written as `a:uFill` (src/gen-xml.ts:994).
function underline(value, key, apiName = api) {
  if (typeof value === 'boolean') return { u: value ? 'sng' : undefined };
  const { style, color: c } = options(apiName, value, 'underline', key + '.');
  const styles = 'none words sng dbl heavy dotted dottedHeavy dash dashHeavy dashLong dashLongHeavy dotDash dotDashHeavy dotDotDash dotDotDashHeavy wavy wavyHeavy wavyDbl';
  return {
    u: check(styles.split(' ').includes(style), apiName, key + '.style', style),
    uFill: c === undefined ? undefined : color(c, apiName, key + '.'),
  };
}

// src/gen-xml.ts:969: `true` is sngStrike, a string is written as given.
function strike(value, key, apiName) {
  check(typeof value === 'boolean' || value === 'sngStrike' || value === 'dblStrike', apiName, key, value);
  return value === true ? 'sngStrike' : value || undefined;
}

// src/gen-xml.ts:985: `spc` is charSpacing × 100 and kerning is disabled. Upstream tests the
// value before rounding, so only zero is omitted; 0.004 writes spc="0" (review n1).
function charSpacing(value, key, apiName) {
  check(typeof value === 'number' && Number.isFinite(value), apiName, key, value);
  const spc = Math.round(value * 100) || 0;
  check(spc >= -400000 && spc <= 400000, apiName, key, value);
  return value ? spc : undefined;
}

// src/gen-objects.ts:1013; src/gen-xml.ts:846-857,965-998,1292-1305.
// Upstream inherits falsy run options, including false flags and zero transparency.
function style(o, prefix, defaults = {}, inherit = false, apiName = api) {
  for (const key of ['bold', 'italic', 'breakLine', 'subscript', 'superscript', 'softBreakBefore']) {
    if (o[key] !== undefined) check(typeof o[key] === 'boolean', apiName, prefix + key, o[key]);
  }
  if (o.fontFace !== undefined) check(typeof o.fontFace === 'string', apiName, prefix + 'fontFace', o.fontFace);
  // A placeholder run without a colour inherits the layout's (no black default).
  const ink = o.color === undefined ? defaults.color || (inherit ? undefined : { rgb: '000000' }) : color(o.color, apiName, prefix);
  const opacity = o.transparency === undefined ? undefined : alpha(o.transparency, apiName, prefix + 'transparency');
  if (ink === undefined) check(opacity === undefined, apiName, prefix + 'transparency', o.transparency);
  // The underline object is inherited whole (src/gen-xml.ts:1285-1289), so `u` and `uFill` travel together.
  const own = o.underline === undefined ? {} : underline(o.underline, prefix + 'underline', apiName);
  const line = own.u ? own : { u: defaults.u, uFill: defaults.uFill };
  // src/gen-xml.ts:978-984: subscript wins over superscript on the merged options.
  const sub = o.subscript || defaults.baseline === -40000;
  const sup = o.superscript || defaults.baseline === 30000;
  const spc = o.charSpacing === undefined ? undefined : charSpacing(o.charSpacing, prefix + 'charSpacing', apiName);
  // src/gen-xml.ts:993, src/gen-utils.ts:136-159 (createColorElement: hex or scheme name).
  const highlight = o.highlight === undefined ? defaults.highlight : color(o.highlight, apiName, prefix, prefix + 'highlight');
  const font = o.fontFace || defaults.font;
  const fill = ink && { ...ink, alpha: opacity ?? defaults.color?.alpha };
  return {
    color: fill,
    sz: o.fontSize === undefined || o.fontSize === 0 ? defaults.sz : fontSize(o.fontSize, apiName, prefix + 'fontSize'),
    font,
    b: o.bold || defaults.b, i: o.italic || defaults.i,
    ...line,
    strike: (o.strike === undefined ? undefined : strike(o.strike, prefix + 'strike', apiName)) || defaults.strike,
    baseline: sub ? -40000 : sup ? 30000 : undefined,
    spc: spc ?? defaults.spc,
    kern: (spc ?? defaults.spc) === undefined ? undefined : 0,
    // src/gen-xml.ts:988,993: a:highlight is written only inside the colour/font/underline-colour branch.
    highlight: fill || font || line.uFill ? highlight : undefined,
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
// against the captured layout), :906-909 (STEP 4: a truthy result below 20
// is inches again) and src/gen-xml.ts:136-137 (the write-time
// getSmartParseNumber: a stored value below 100 is inches once more). The
// last pass is `coordinate` on the stored number, so a result outside the
// valid coordinate range is refused. Omitted coordinates default to EMU / 2.
function storedCoordinate(value, axis, key) {
  let emu = coordinate(value, axis, tableApi, key);
  if (emu && emu < 20) emu = Math.round(emu * 914400);
  return emu;
}

function tableCoordinate(value, axis, key) {
  if (value === undefined) return 457200;
  return coordinate(storedCoordinate(value, axis, key), axis, tableApi, key);
}

// src/gen-objects.ts:906-909 (STEP 4: a truthy width below 20 is inches),
// then src/gen-xml.ts:138,203-210: the frame goes through smart parsing
// again while the grid divides the stored width directly.
function storedWidth(stored, ncols, slideWidth) {
  const width = stored && stored < 20 ? Math.round(stored * 914400) : stored;
  const frameCx = coordinate(width, slideWidth, tableApi, 'w');
  const column = width ? Math.round(width / ncols) : 914400;
  check(column <= 2147483647, tableApi, 'w', width);
  return { frameCx, grid: Array(ncols).fill(column) };
}

// src/gen-objects.ts:877-904; each grid column is inch2Emu(colW[i])
// (src/gen-xml.ts:195). Any length mismatch other than a one-item array
// warns and drops colW upstream (:895-898), which M1 refuses instead
// (known difference).
function tableGrid(opts, ncols, slideWidth, margin = DEF_SLIDE_MARGIN, named = false) {
  // src/core-enums.ts:30, src/gen-objects.ts:859-864,903,909. Without
  // colW, subtract the layout's right and left margins before flooring.
  if (!Object.hasOwn(opts, 'colW')) {
    // src/gen-objects.ts:903 on a named layout (no _sizeW) stores NaN, which
    // src/gen-utils.ts:41 writes as a 0 EMU frame and src/gen-xml.ts:203 as
    // 914,400 EMU columns (#990).
    if (opts.w === undefined && named) return { frameCx: 0, grid: Array(ncols).fill(914400), unsized: true };
    const w = opts.w === undefined ? Math.floor(slideWidth / 914400 - margin[1] - margin[3]) : coordinate(opts.w, slideWidth, tableApi, 'w');
    return storedWidth(w, ncols, slideWidth);
  }
  const { colW } = opts;
  if (colW === undefined || colW === null) {
    throw new PptxGenJSCompatError('INVALID_VALUE', tableApi, 'colW', colW);
  }
  // src/gen-objects.ts:887-890
  if (typeof colW === 'number') {
    check(Number.isFinite(colW) && colW > 0, tableApi, 'colW', colW);
    return storedWidth(Math.floor(colW * ncols), ncols, slideWidth);
  }
  if (typeof colW === 'string') {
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
    // src/gen-objects.ts:877-909 skips the first smart parse with colW.
    const w = opts.w;
    const frameCx = w === undefined ? undefined : coordinate(
      typeof w === 'number' && w < 20 ? inch2Emu(w, 'w') : w, slideWidth, tableApi, 'w');
    return { frameCx, grid };
  }
  if (colW.length === 1 && ncols > 1) {
    // src/gen-objects.ts:891-894: `opt.w = Math.floor(colW * n)` and colW is
    // unset, so the frame and the grid come from that stored width exactly
    // as when colW is omitted (src/gen-xml.ts:203-210). The stored width is
    // in inches, or in EMU from 20 up.
    check(Number.isFinite(colW[0]), tableApi, 'colW[0]', colW[0]);
    return storedWidth(Math.floor(colW[0] * ncols), ncols, slideWidth);
  }
  throw new PptxGenJSCompatError('INVALID_VALUE', tableApi, 'colW', colW);
}

// src/gen-xml.ts:320-335. The top margin determines units for all sides.
// src/core-enums.ts:19 defaults to [0.05, 0.1, 0.05, 0.1] inches, top first.
function cellMargins(margin, prefix) {
  if (margin === undefined) return [91440, 45720, 91440, 45720];
  const sides = Array.isArray(margin) ? margin : Array(4).fill(margin);
  const key = prefix + 'margin';
  check(sides.length === 4, tableApi, key, margin);
  for (const n of sides) check(Number.isFinite(n) && n >= 0, tableApi, key, n);
  return [3, 0, 1, 2].map(i => sides[0] >= 1
    ? points(sides[i], tableApi, key, 2147483647)
    : inch2Emu(sides[i], key));
}

// src/gen-objects.ts:793-802: falsy items become { type: 'none' }; :806-813
// complete each side from DEF_CELL_BORDER (src/core-enums.ts:17). Input
// order is top, right, bottom, left (src/gen-xml.ts:344-362).
function cellBorder(border, prefix) {
  const key = prefix + 'border';
  const none = () => ({ left: null, top: null, right: null, bottom: null });
  if (border === undefined) return none();
  if (border && typeof border === 'object' && !Array.isArray(border)) border = Array(4).fill(border);
  if (!Array.isArray(border)) {
    if (typeof border === 'object' || !border) {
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
    const { pt, color: ink, type } = options(tableApi, item, 'tableBorder', path + '.');
    if (type === 'none') continue;
    // src/gen-xml.ts:349-358. Only the table default accepts dash in M2.
    const dashed = prefix === '' && type === 'dash';
    if (!dashed && type !== undefined && type !== 'solid') throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', tableApi, path + '.type', type);
    // src/gen-objects.ts:810. The §5 exception: a pt that is not a number
    // (the demos pass "1") becomes the 1 pt default whatever its value.
    let w = 12700;
    if (typeof pt === 'number') {
      check(Number.isFinite(pt) && pt >= 0, tableApi, path + '.pt', pt);
      w = Math.round(pt * 12700);
      check(w <= 20116800, tableApi, path + '.pt', pt);
    }
    out[side] = { w, solid: color(ink === undefined ? '666666' : ink, tableApi, path + '.') };
    if (dashed) out[side].dash = 'sysDash';
  }
  return out;
}

// src/gen-xml.ts:302-335,846-857. Normalize each level separately so
// an override cannot hide an unsupported or invalid table default.
function cellDefaults(o, prefix, parent = {}) {
  const result = { ...parent, format: style(o, prefix, parent.format ?? { sz: 1200 }, true, tableApi) };
  // src/gen-xml.ts:302-303: a cell's own `fontSize: 0` keeps the table's size out, and 0 writes
  // no sz on its runs or endParaRPr (:965, 1311-1326); the table's own 0 is the 12 pt default
  // (src/gen-objects.ts:829).
  if (prefix && o.fontSize === 0) result.format = { ...result.format, sz: undefined };
  for (const [key, field, tokens] of [
    ['align', 'align', alignments],
    // src/gen-xml.ts:307 maps these and writes 't'/'b'/'ctr' through unchanged.
    ['valign', 'anchor', { top: 't', middle: 'ctr', center: 'ctr', bottom: 'b', btm: 'b', c: 'ctr', m: 'ctr', C: 'ctr', M: 'ctr', t: 't', b: 'b', ctr: 'ctr' }],
  ]) {
    if (o[key] === undefined) continue;
    check(typeof o[key] === 'string' && Object.hasOwn(tokens, o[key]), tableApi, prefix + key, o[key]);
    result[field] = tokens[o[key]];
    // Raw align, for upstream's paragraph-split comparison (src/gen-xml.ts:1229-1235).
    if (key === 'align') result.rawAlign = o.align;
  }
  if (o.fill !== undefined) {
    // src/gen-utils.ts:197-200
    // `type: 'none'` also drops the table's fill: the cell's own object wins (src/gen-xml.ts:303-305,318).
    result.fill = typeof o.fill === 'string' ? color(o.fill, tableApi, prefix + 'fill.')
      : fillColor(tableApi, o.fill, 'tableFill', prefix + 'fill.');
  }
  if (o.hyperlink !== undefined) result.target = link(o.hyperlink, tableApi, prefix + 'hyperlink');
  if (o.margin !== undefined || !parent.margins) result.margins = cellMargins(o.margin, prefix);
  if (o.border !== undefined || !parent.borders) result.borders = cellBorder(o.border, prefix);
  return result;
}

// Owner decision 2027-01-01 (ADR-0037 M2 unit 1): a table cell's or table run's `underline: true` is
// ignored upstream, which turns `true` into `{ style: 'sng' }` only in addText (src/gen-objects.ts:1083,
// dist pptxgen.es.js:2591-2592) and writes `u` only for an object or string (src/gen-xml.ts:969-977,
// dist :5925-5934), so it is refused (§5). Called after the level's other checks, so an invalid value
// keeps its INVALID_VALUE, as at the table level (PR #1018 m1).
function refuseUnderlineTrue(o, prefix) {
  if (o.underline === true) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', tableApi, prefix + 'underline', true);
}

// src/gen-objects.ts:774-790,829-835,1211-1228; src/gen-xml.ts:965-998,1237-1305.
// `trace`, when given, records where each paragraph and run starts in the
// input as [item index, offset in String(raw)], for autoPage (auto-page.mjs).
function tableCell(input, base, defaults, trace) {
  // A plain number is stringified up front (so 0 stays "0"); an object cell's 0 is falsy upstream
  // (src/gen-objects.ts:782, gen-xml.ts:1202) and becomes empty below.
  if (typeof input === 'number') check(Number.isFinite(input), tableApi, base, input);
  const cell = typeof input === 'string' || typeof input === 'number' ? { text: String(input) } : input;
  check(cell && typeof cell === 'object' && !Array.isArray(cell), tableApi, base, cell);
  const { text, options: opts = {} } = options(tableApi, cell, 'tableCell', base + '.');
  const prefix = base + '.options.';
  const o = options(tableApi, opts, 'tableCellOptions', prefix);
  const { format, target, align, rawAlign: cellAlign, anchor, fill, margins, borders } = cellDefaults(o, prefix, defaults);
  refuseUnderlineTrue(o, prefix);
  for (const key of ['colspan', 'rowspan']) {
    const n = o[key];
    if (n !== undefined) check(Number.isInteger(n) && n >= 1 && n <= 1000, tableApi, prefix + key, n);
  }
  const paragraphs = [];
  if (trace) Object.assign(trace, { align, paragraphs: [] });
  const indents = new Map();
  let paragraph;
  let previous;
  let ends = format.sz;
  const items = Array.isArray(text) ? (text.length ? text : [{ text: '' }]) : [{ text }];
  for (const [i, item] of items.entries()) {
    const path = base + '.text' + (Array.isArray(text) ? '[' + i + ']' : '');
    const { text: raw, options: props = {} } = options(tableApi, item, 'run', path + '.');
    check(typeof raw === 'string' || Number.isFinite(raw), tableApi, path, raw);
    const key = path + '.options.';
    const r = options(tableApi, props, 'tableRun', key);
    // With a cell's own `fontSize: 0`, a run's size sticks to the cell options for later runs (src/gen-xml.ts:1288-1305).
    const run = style(r, key, { ...format, sz: ends }, true, tableApi);
    run.link = r.hyperlink === undefined ? target : link(r.hyperlink, tableApi, key + 'hyperlink');
    refuseUnderlineTrue(r, key);
    if (run.link) run.u ??= 'sng';
    // src/gen-xml.ts:1237,1280-1284. Start a paragraph on bullet or alignment change.
    const token = r.align === undefined ? align : choice(alignments, r.align, key + 'align', tableApi);
    const own = { bullet: bullet(r.bullet, key, tableApi) };
    // Like addText: compare the raw align with the previous item's; an item without options takes the cell's.
    const rawAlign = item.options === undefined ? cellAlign : r.align;
    if ((rawAlign || cellAlign) && previous !== rawAlign) paragraph = undefined;
    previous = rawAlign;
    if (own.bullet && !own.bullet.value.none) paragraph = undefined;
    // src/gen-xml.ts:1214-1222: a trailing newline is neither split nor given breakLine; drop it
    // (Rust refuses line breaks inside a run).
    // Internal newlines still become paragraphs (upstream would emit them raw; Rust refuses that).
    const stripped = String(raw || '').replace(/\r*\n$/, '');
    const lines = stripped.split(/\r*\n|\r/);
    const starts = [0, ...Array.from(stripped.matchAll(/\r*\n|\r/g), m => m.index + m[0].length)];
    for (const [j, line] of lines.entries()) {
      if (j || !paragraph) {
        paragraph = { align: token, runs: [] };
        paragraphs.push(paragraph);
        trace?.paragraphs.push({ at: [i, starts[j]], runs: [] });
      }
      adoptParagraph(paragraph, {}, own, r, key, indents, tableApi);
      // src/gen-objects.ts:829 gives every table a font size, so src/gen-xml.ts:1311-1319
      // writes the cell's size (and its face when set) into endParaRPr. Only a cell's own
      // `fontSize: 0` leaves it without one; then the first run with a size sets it (:1302-1305).
      ends ??= run.sz;
      paragraph.endPara = endPara(ends, format.font);
      // Keep empty links for completed-deck validation, as in addText.
      if (line || run.link !== undefined) {
        paragraph.runs.push({ ...run, text: line });
        trace?.paragraphs.at(-1).runs.push([i, starts[j]]);
      }
    }
    // src/gen-xml.ts:1214-1222,1246-1253. Every split line gets breakLine, including the last.
    if (r.breakLine || lines.length > 1) paragraph = undefined;
  }
  for (const p of paragraphs) finishBullet(p);
  // src/gen-xml.ts:1340-1342: a cell whose text is an empty run array writes `<a:p><a:endParaRPr/></a:p>`:
  // no paragraph properties, an end run without a size (the empty line takes the default size) and
  // no link, also with a cell or table hyperlink (PR #1009 m3). Not under autoPage (`trace`), which
  // rebuilds the cell as a blank line (src/gen-tables.ts:56-62,473-476).
  if (!trace && Array.isArray(text) && !text.length) paragraphs[0] = { runs: [], endPara: { lang: 'en-US' } };
  // `ownLink`: the cell's options name a hyperlink, which keeps upstream's default black off the
  // table even when no run carries it (src/gen-objects.ts:832-835).
  return { paragraphs, margins, borders, anchor, fill, colspan: o.colspan, rowspan: o.rowspan, ownLink: o.hyperlink !== undefined };
}

function sameBorder(a, b) {
  if (a === null || b === null) return a === b;
  if (a.w !== b.w || a.dash !== b.dash) return false;
  const [x, y] = [a.solid, b.solid];
  if (x.rgb !== undefined || y.rgb !== undefined) return x.rgb === y.rgb;
  return x.scheme === y.scheme;
}

// src/slide.ts:231-234; src/gen-objects.ts:731-770 (addTableDefinition).
export function tableObject(rows, input, size, trace) {
  if (!Array.isArray(rows)) throw new PptxGenJSCompatError('UNSUPPORTED_API', tableApi, undefined, rows);
  check(rows.length > 0 && rows.length <= 1000, tableApi, 'rows', rows);
  const o = options(tableApi, input);
  if (o.w !== undefined) coordinate(o.w, size.cx, tableApi, 'w');
  const defaults = cellDefaults(o, '');
  // Owner decision 2027-01-01 (ADR-0037 M2 unit 1): upstream ignores these table-level values, as
  // only the keys of src/gen-xml.ts:302 reach the cells and `underline: true` becomes an underline
  // only in addText (src/gen-objects.ts:1083, src/gen-xml.ts:969-977), so they are refused (§5).
  // Checked after cellDefaults, so an invalid value keeps its INVALID_VALUE.
  for (const [key, ignored] of [['italic', o.italic === true], ['underline', o.underline === true], ['hyperlink', o.hyperlink !== undefined]]) {
    if (ignored) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', tableApi, key, o[key]);
  }
  const normalized = [];
  const until = [];
  let linked = false;
  // src/gen-xml.ts:180-195,216-258. Skip slots covered by earlier rowspans.
  for (const [r, row] of rows.entries()) {
    const path = 'rows[' + r + ']';
    if (!Array.isArray(row)) throw new PptxGenJSCompatError('UNSUPPORTED_API', tableApi, path, row);
    check((r > 0 || row.length > 0) && row.length <= 1000, tableApi, path, row);
    const cells = [];
    let c = 0;
    for (const [i, item] of row.entries()) {
      const base = path + '[' + i + ']';
      const cellTrace = trace && {};
      const { ownLink, ...cell } = tableCell(item, base, defaults, cellTrace);
      if (trace) (trace[r] ??= []).push(cellTrace);
      const start = c;
      while (until[c] > r) c++;
      const end = c + (cell.colspan ?? 1);
      const bottom = r + (cell.rowspan ?? 1);
      check(bottom <= rows.length, tableApi, base + '.options.rowspan', bottom);
      check(end <= (r ? until.length : 1000) && !until.slice(c, end).some(n => n > r),
        tableApi, base + '.options.colspan', end);
      check(end * rows.length <= 10000, tableApi, 'rows', rows);
      if (i && c === start && !sameBorder(cells.at(-1).borders.right, cell.borders.left)) {
        throw new PptxGenJSCompatError('INVALID_VALUE', tableApi, base + '.options.border[3]', cell.borders.left);
      }
      while (c < end) until[c++] = bottom;
      cells.push(cell);
      linked ||= ownLink || cell.paragraphs.some(p => p.runs.some(run => run.link));
    }
    check(until.every(n => n > r), tableApi, path, row);
    normalized.push({ cells });
  }
  // src/gen-objects.ts:832-835 suppresses default black on linked tables.
  if (!linked) {
    for (const { cells } of normalized) for (const { paragraphs } of cells) {
      for (const { runs } of paragraphs) for (const run of runs) run.color ??= { rgb: '000000' };
    }
  }
  const { frameCx: cx = Math.round(0.75 * size.cx), grid, unsized } = tableGrid(o, until.length, size.cx, size.margin, size.named);
  check(unsized || cx >= grid.length, tableApi, 'w', cx);
  // src/gen-objects.ts:828,910; src/gen-xml.ts:139,259-268.
  const h = o.h === undefined ? undefined : storedCoordinate(o.h, size.cy, 'h');
  const cy = h === undefined ? 914400 : coordinate(h, size.cy, tableApi, 'h');
  check(cy >= rows.length, tableApi, 'h', cy);
  const heights = Array.isArray(o.rowH) ? o.rowH : Array(rows.length).fill(o.rowH);
  check(heights.length === rows.length, tableApi, 'rowH', o.rowH);
  const rowHeights = Array.from(heights, (height, i) => {
    if (o.rowH === undefined || height === 0) {
      if (h === undefined) return 0;
      const share = Math.round((h > 100 ? h : h * 914400) / rows.length);
      return check(share <= 2147483647, tableApi, 'h', share);
    }
    return inch2Emu(height, Array.isArray(o.rowH) ? 'rowH[' + i + ']' : 'rowH');
  });
  return {
    kind: 'table',
    rect: { x: tableCoordinate(o.x, size.cx, 'x'), y: tableCoordinate(o.y, size.cy, 'y'), cx, cy },
    grid, rowHeights, rows: normalized,
  };
}

// ST_TextAutonumberScheme (dml-main.xsd). src/gen-xml.ts:894 writes `style`
// raw, so only schema-valid names reach the plan; anything else is refused.
const schemes = 'alphaLcParenBoth alphaUcParenBoth alphaLcParenR alphaUcParenR alphaLcPeriod alphaUcPeriod arabicParenBoth arabicParenR arabicPeriod arabicPlain romanLcParenBoth romanUcParenBoth romanLcParenR romanUcParenR romanLcPeriod romanUcPeriod circleNumDbPlain circleNumWdBlackPlain circleNumWdWhitePlain arabicDbPeriod arabicDbPlain ea1ChsPeriod ea1ChsPlain ea1ChtPeriod ea1ChtPlain ea1JpnChsDbPeriod ea1JpnKorPlain ea1JpnKorPeriod arabic1Minus arabic2Minus hebrew2Minus thaiAlphaPeriod thaiAlphaParenR thaiAlphaParenBoth thaiNumPeriod thaiNumParenR thaiNumParenBoth hindiAlphaPeriod hindiNumPeriod hindiNumParenR hindiAlpha1Period'.split(' ');

// src/gen-xml.ts:865-866,877-882; src/gen-objects.ts:1063. Zero is omitted
// like upstream; other values that round to zero write val="0" like upstream.
function spacingPoints(value, key) {
  if (value === undefined) return undefined;
  const n = typeof value === 'string' ? Number(value) : value;
  if (n === 0) return undefined;
  // A nonzero value that rounds to 0 is written as val="0", as upstream does (m3 of PR #975).
  const pts = Math.round(check(Number.isFinite(n), api, key, value) * 100) || 0;
  check(pts >= 0 && pts <= 158400, api, key, value);
  return { points: pts };
}

// src/gen-xml.ts:867-868; src/gen-objects.ts:1064
function spacingPercent(value, key) {
  if (value === undefined) return undefined;
  const n = typeof value === 'string' ? Number(value) : value;
  if (n === 0) return undefined;
  const pct = Math.round(check(Number.isFinite(n), api, key, value) * 100000) || 0;
  check(pct >= 0 && pct <= 13200000, api, key, value);
  return { percent: pct };
}

// src/gen-xml.ts:871-874. Zero renders as the default level, so it is
// omitted like upstream, which writes no `lvl` for it.
function indentLevel(value, key) {
  if (value === undefined) return undefined;
  const n = typeof value === 'string' ? (value === '' ? NaN : Number(value)) : value;
  check(Number.isInteger(n) && n >= 0 && n <= 8, api, key, value);
  return n === 0 ? undefined : n;
}

// src/gen-xml.ts:937-941; src/gen-utils.ts:74-80
function tabStops(value, prefix) {
  if (value === undefined) return undefined;
  const key = prefix + 'tabStops';
  check(Array.isArray(value), api, key, value);
  check(value.length <= 32, api, key, value);
  return value.map((stop, i) => {
    const at = key + '[' + i + '].';
    if (typeof stop !== 'object' || stop === null || Array.isArray(stop)) {
      throw new PptxGenJSCompatError('INVALID_VALUE', api, key + '[' + i + ']', stop);
    }
    const s = options(api, stop, 'tabStop', at);
    const pos = s.position === undefined ? 1 : s.position;
    check(typeof pos === 'number' && Number.isFinite(pos) && pos >= 0, api, at + 'position', s.position);
    // `stop.position || 1`: zero is the 1 in default.
    const emu = pos === 0 ? 914400 : pos > 100 ? pos : Math.round(pos * 914400);
    check(Number.isInteger(emu) && emu <= 2147483647, api, at + 'position', s.position);
    const algn = s.alignment === undefined ? 'l' : s.alignment;
    check(algn === 'l' || algn === 'ctr' || algn === 'r' || algn === 'dec', api, at + 'alignment', s.alignment);
    return { pos: emu, algn };
  });
}

// src/gen-xml.ts:887-935; src/core-enums.ts:16,760; src/gen-utils.ts:87-90.
// Returns the assembly form { value, indentEmu, rawIndent }; textObject
// strips it to the plan `value` after deriving marL/indent.
function bullet(value, prefix, api = 'slide.addText') {
  if (value === undefined) return undefined;
  const key = prefix + 'bullet';
  if (value === false) return { value: { none: true }, indentEmu: 0, rawIndent: undefined };
  if (value === true) {
    return { value: { char: { char: '•', sizePct: 100000 } }, indentEmu: 27 * 12700, rawIndent: undefined };
  }
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    throw new PptxGenJSCompatError('INVALID_VALUE', api, key, value);
  }
  const b = options(api, value, 'bullet', key + '.');
  const n = typeof b.indent === 'string' ? Number(b.indent) : b.indent;
  // `if (bullet.indent)`: numeric zero is the 27 pt default.
  const indent = b.indent === undefined || b.indent === 0 ? 27
    : check(Number.isFinite(n) && n > 0, api, key + '.indent', b.indent);
  const indentEmu = Math.round(indent * 12700);
  const pack = value => ({ value, indentEmu, rawIndent: b.indent });
  if (b.type !== undefined) {
    check(typeof b.type === 'string' && b.type.toLowerCase() === 'number', api, key + '.type', b.type);
    check(b.characterCode === undefined, api, key + '.characterCode', b.characterCode);
    check(b.code === undefined, api, key + '.code', b.code);
    const style = b.style === undefined ? 'arabicPeriod' : b.style;
    check(typeof style === 'string' && schemes.includes(style), api, key + '.style', b.style);
    const start = name => {
      const v = typeof b[name] === 'string' ? (b[name] === '' ? NaN : Number(b[name])) : b[name];
      check(v === undefined || v === 0 || (Number.isInteger(v) && v >= 1 && v <= 32767), api, key + '.' + name, b[name]);
      return v;
    };
    const numberStartAt = start('numberStartAt');
    const startAt = start('startAt');
    // src/gen-xml.ts:894 `numberStartAt || startAt || '1'`: numeric zero falls through;
    // the numbers are written at 100% in the theme's major Latin face.
    return pack({ autoNum: { scheme: style, startAt: numberStartAt || startAt || 1, sizePct: 100000, font: '+mj-lt' } });
  }
  check(b.style === undefined, api, key + '.style', b.style);
  check(b.startAt === undefined, api, key + '.startAt', b.startAt);
  check(b.numberStartAt === undefined, api, key + '.numberStartAt', b.numberStartAt);
  check(b.characterCode === undefined || b.code === undefined, api, key + '.code', b.code);
  const which = b.characterCode === undefined ? 'code' : 'characterCode';
  if (b[which] !== undefined) {
    const hex = b[which];
    check(typeof hex === 'string' && /^[0-9A-Fa-f]{4}$/.test(hex), api, key + '.' + which, hex);
    const cp = parseInt(hex, 16);
    const xmlChar = cp === 0x9 || cp === 0xA || cp === 0xD
      || (cp >= 0x20 && cp <= 0xD7FF) || (cp >= 0xE000 && cp <= 0xFFFD);
    check(xmlChar, api, key + '.' + which, hex);
    return pack({ char: { char: String.fromCodePoint(cp), sizePct: 100000 } });
  }
  return pack({ char: { char: '•', sizePct: 100000 } });
}

// src/gen-xml.ts:832-951. Run options override the shape options per key
// (src/gen-xml.ts:1280-1284); bullet is wholesale, never merged.
function paragraphOpts(o, prefix) {
  return {
    bullet: bullet(o.bullet, prefix),
    level: indentLevel(o.indentLevel, prefix + 'indentLevel'),
    spaceBefore: spacingPoints(o.paraSpaceBefore, prefix + 'paraSpaceBefore'),
    spaceAfter: spacingPoints(o.paraSpaceAfter, prefix + 'paraSpaceAfter'),
    lineSpacingPts: spacingPoints(o.lineSpacing, prefix + 'lineSpacing'),
    lineSpacingPct: spacingPercent(o.lineSpacingMultiple, prefix + 'lineSpacingMultiple'),
    tabStops: tabStops(o.tabStops, prefix),
  };
}

// Adopts a joining run's paragraph options into its paragraph. A paragraph
// holds one value per key: the first specified value wins, and a run that
// specifies a different one is refused, because upstream would emit one
// `a:pPr` per run there (src/gen-xml.ts:1269-1299). Unspecified runs inherit.
function paragraphEqual(a, b) {
  const strip = v => (v && typeof v === 'object' && 'value' in v ? [v.value, v.indentEmu] : v);
  return JSON.stringify(strip(a)) === JSON.stringify(strip(b));
}

function adoptParagraph(paragraph, defaults, own, raw, prefix, indents, api = 'slide.addText') {
  const keys = [
    ['bullet', 'bullet'], ['level', 'indentLevel'],
    ['spaceBefore', 'paraSpaceBefore'], ['spaceAfter', 'paraSpaceAfter'], ['tabStops', 'tabStops'],
  ];
  for (const [key, opt] of keys) {
    const specified = own[key] === undefined ? defaults[key] : own[key];
    if (specified === undefined) continue;
    if (paragraph[key] === undefined) {
      paragraph[key] = specified;
      if (key === 'bullet') {
        indents.set(paragraph, [(own.bullet === undefined ? '' : prefix) + 'bullet.indent', specified.rawIndent]);
      }
    } else if (!paragraphEqual(paragraph[key], specified)) {
      throw new PptxGenJSCompatError('INVALID_VALUE', api, prefix + opt, raw[opt]);
    }
  }
  // src/gen-xml.ts:865: points win over multiples on the merged options.
  const pts = own.lineSpacingPts === undefined ? defaults.lineSpacingPts : own.lineSpacingPts;
  const pct = own.lineSpacingPct === undefined ? defaults.lineSpacingPct : own.lineSpacingPct;
  const lineSpacing = pts === undefined ? pct : pts;
  if (lineSpacing !== undefined) {
    if (paragraph.lineSpacing === undefined) {
      paragraph.lineSpacing = lineSpacing;
    } else if (JSON.stringify(paragraph.lineSpacing) !== JSON.stringify(lineSpacing)) {
      const opt = raw.lineSpacing !== undefined ? 'lineSpacing'
        : raw.lineSpacingMultiple !== undefined ? 'lineSpacingMultiple'
        : defaults.lineSpacingPts !== undefined ? 'lineSpacing' : 'lineSpacingMultiple';
      throw new PptxGenJSCompatError('INVALID_VALUE', api, prefix + opt, raw[opt]);
    }
  }
  const bullet = paragraph.bullet;
  if (bullet === undefined) {
    delete paragraph.marL;
    delete paragraph.indent;
  } else if (bullet.value.none) {
    paragraph.marL = 0;
    paragraph.indent = 0;
  } else {
    const level = paragraph.level === undefined ? 0 : paragraph.level;
    const marL = bullet.indentEmu * (1 + level);
    const [opt, val] = indents.get(paragraph);
    check(marL <= 51206400, api, opt, val);
    paragraph.marL = marL;
    paragraph.indent = -bullet.indentEmu;
  }
}

const NO_BULLET = { value: { none: true }, indentEmu: 0, rawIndent: undefined };

// Strips the assembly form to the plan value. src/gen-xml.ts:930-935: a
// paragraph whose bullet is falsy writes `indent="0" marL="0"` and `a:buNone`.
// src/gen-xml.ts:1308-1326; `lang` is fixed there, `dirty` is not recorded.
function endPara(sz, font) {
  return { lang: 'en-US', ...(sz !== undefined && { sz }), ...(font !== undefined && { font }) };
}

function finishBullet(paragraph, upstreamDefault = true) {
  if (paragraph.bullet !== undefined) {
    paragraph.bullet = paragraph.bullet.value;
    return;
  }
  if (!upstreamDefault) return;
  paragraph.bullet = { none: true };
  paragraph.marL = 0;
  paragraph.indent = 0;
}

// Extension (ADR-0037 §4, m2): `placeholder: name` or `{ type, idx }` selects
// one of the chosen layout's placeholders (PptxGenJS: `src/gen-objects.ts`
// placeholder text via its own layouts). Returns the placeholder's index in
// `layout.placeholders` and the selector the plan carries.
// ADR-0036: a prompt does not make a picture, chart, table or media slot text-editable.
const unfilled = ['dt', 'ftr', 'sldNum', 'pic', 'chart', 'tbl', 'media'];
function placeholderOf(value, layout) {
  const list = layout.placeholders;
  let hits, selector;
  if (typeof value === 'string') {
    hits = list.flatMap((p, i) => (p.name === value ? [i] : []));
    if (hits.length === 1) {
      const { type, idx } = list[hits[0]];
      if (layout.defined) {
        selector = { name: value };
      } else {
        selector = idx === null || idx === undefined ? { type } : { type, idx };
        // The plan carries `{ type, idx }`, so the name is only usable when that selector is as unique as the name (§5).
        if (list.filter(p => p.type === type && (selector.idx === undefined || p.idx === idx)).length > 1) {
          throw new PptxGenJSCompatError('AMBIGUOUS', api, 'placeholder', value);
        }
      }
    }
  } else {
    selector = options(api, value, ['type', 'idx'], 'placeholder.');
    const { type, idx } = selector;
    check(type !== undefined || idx !== undefined, api, 'placeholder', value);
    if (type !== undefined) check(typeof type === 'string', api, 'placeholder.type', type);
    if (idx !== undefined) check(Number.isInteger(idx) && idx >= 0 && idx <= 4294967295, api, 'placeholder.idx', idx);
    hits = list.flatMap((p, i) => ((type === undefined || p.type === type) && (idx === undefined || p.idx === idx) ? [i] : []));
    selector = { ...selector };
  }
  if (hits.length === 0) throw new PptxGenJSCompatError('NOT_FOUND', api, 'placeholder', value);
  if (hits.length > 1) throw new PptxGenJSCompatError('AMBIGUOUS', api, 'placeholder', value);
  if (unfilled.includes(list[hits[0]].type)) {
    throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, 'placeholder', value);
  }
  return { index: hits[0], selector };
}

// src/slide.ts:241-244; src/gen-xml.ts:1065,1211-1256,1279,1304
// `layout` is the slide's layout (`{ placeholders, used }`; `used` collects the
// placeholder indices this slide already filled).
// `border` is not a TextPropsOptions key upstream and writes nothing
// (src/core-interfaces.ts:979-1100; src/gen-xml.ts reads it only for table
// cells, :345-362), but the demos pass it to addText (demo enums.mjs:38).
// Accepted with BorderProps values (src/core-interfaces.ts:94-115) and
// otherwise ignored, as upstream; `pt` may be a numeric string ("1" there).
function textBorder(value) {
  check(value && typeof value === 'object' && !Array.isArray(value), api, 'border', value);
  const { type, color: ink, pt } = options(api, value, 'textBorder', 'border.');
  if (type !== undefined) check(['none', 'dash', 'solid'].includes(type), api, 'border.type', type);
  if (ink !== undefined) color(ink, api, 'border.');
  if (pt !== undefined) {
    const n = typeof pt === 'string' && pt.trim() !== '' ? Number(pt) : pt;
    check(typeof n === 'number' && Number.isFinite(n) && n >= 0, api, 'border.pt', pt);
  }
}

// `slideInk` is the slide's `color` (src/gen-objects.ts:1013), for text that sets none.
export function textObject(text, input, size, index, layout, slideInk) {
  let o = options(api, input);
  if (o.border !== undefined) textBorder(o.border);
  let object, inherit = false, target;
  if (o.placeholder !== undefined) {
    target = placeholderOf(o.placeholder, layout);
    check(!layout.used.has(target.index), api, 'placeholder', o.placeholder);
    // src/gen-objects.ts:1021-1026 (A.3): text in a defineSlideMaster placeholder takes over the
    // placeholder's options, which win over its own. Those options hold the slot's style keys and
    // what cleanOpts put there at definition (:1017-1019,1032,1061-1063): `bullet: false`,
    // `objectName: 'Text N'`, `line: {}`, `lineSpacing`/`lineSpacingMultiple: null`. Upstream
    // drops the caller's value of each of them silently (§5: refused; `line` is refused below).
    if (layout.defined) {
      const { style } = layout.placeholders[target.index];
      for (const key of ['bullet', 'lineSpacing', 'lineSpacingMultiple', 'objectName', ...Object.keys(style)]) {
        if (o[key] !== undefined) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, key, o[key]);
      }
      o = { ...o, ...style };
    }
    // The layout supplies geometry and style; overriding them is not in the contract.
    for (const key of ['x', 'y', 'w', 'h', 'fill', 'line', 'shape', 'rectRadius', 'rotate', 'flipH', 'flipV', 'shadow', 'hyperlink', 'isTextBox']) {
      if (o[key] !== undefined) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, key, o[key]);
    }
    if (o.objectName !== undefined) check(typeof o.objectName === 'string', api, 'objectName', o.objectName);
    inherit = true;
    object = { kind: 'shape', name: o.objectName || undefined, placeholder: target.selector, body: body(o, true), paragraphs: [] };
    if (layout.defined) {
      // Upstream writes this text as an ordinary shape at the placeholder's position
      // (src/gen-objects.ts:1021-1026, src/gen-xml.ts:390-500): prstGeom rect, noFill,
      // a bare a:ln and wrap="square"; the anchor only from valign (:1069).
      const { geometry, fill, line } = frame(api, 'rect', {}, size, index);
      Object.assign(object, { rect: { ...layout.placeholders[target.index].rect }, geometry, fill, line });
      object.body.wrap ??= 'square';
    }
  } else {
    const { shape = 'rect' } = o;
    object = frame(api, shape, o, size, index);
    object.body = body(o);
  }
  // Upstream passes the top-level options (with `placeholder`) as a string's
  // only run options (src/slide.ts:242), so cleanOpts skips the colour there
  // (src/gen-objects.ts:1012-1014); array runs lack `placeholder` and get it.
  const runsOwnOptions = typeof text !== 'string' && typeof text !== 'number';
  const defaults = style(o, '', { color: inherit && !runsOwnOptions ? undefined : slideInk }, inherit);
  const paraDefaults = paragraphOpts(o, '');
  if (o.align !== undefined) choice(alignments, o.align, 'align');
  // src/slide.ts:242, src/gen-xml.ts:1202-1211,1065: numeric zero becomes empty.
  const scalar = typeof text === 'string' || typeof text === 'number';
  check(scalar || Array.isArray(text), api, 'text', text);
  const items = scalar ? [{ text }] : text.length ? text : [{ text: '' }];
  const indents = new Map();
  let paragraph, previous, lineIdx;
  for (const [i, item] of items.entries()) {
    const path = 'text[' + i + '].';
    const { text: raw, options: opts = {} } = options(api, item, 'run', path);
    check(typeof raw === 'string' || typeof raw === 'number', api, path + 'text', raw);
    const prefix = path + 'options.';
    const r = options(api, opts, 'runOptions', prefix);
    const run = style(r, prefix, defaults, inherit);
    let rPara = paragraphOpts(r, prefix);
    // src/gen-xml.ts:1206,1279-1284 (checked against 4.0.1 output): in array text only item 0
    // takes the shape bullet (when its own is falsy), later items write buNone under a shape
    // bullet, and tabStops never reach array items. Strings take both on every line.
    let itemDefaults = paraDefaults;
    if (Array.isArray(text)) {
      itemDefaults = { ...paraDefaults, tabStops: undefined };
      const on = b => b && !b.value.none;
      if (i === 0) {
        if (!on(rPara.bullet) && on(paraDefaults.bullet)) rPara = { ...rPara, bullet: undefined };
        else itemDefaults.bullet = undefined;
      } else {
        itemDefaults.bullet = rPara.bullet === undefined && on(paraDefaults.bullet) ? NO_BULLET : undefined;
      }
    }
    if (r.hyperlink !== undefined) {
      // src/gen-objects.ts:1211-1228; src/gen-xml.ts:975-977,1003-1022.
      // Upstream underlines a linked run unless it carries its own style,
      // even when underline is explicitly false (src/gen-xml.ts:975-977).
      run.link = link(r.hyperlink, api, prefix + 'hyperlink');
      run.u ??= 'sng';
    } else if (scalar && object.link) {
      // src/slide.ts:242: string or number text takes the top-level options as its run
      // options, so upstream links and underlines the run too (src/gen-xml.ts:975-977,
      // 1003-1012). Array items inherit it into a corrupt `rIdundefined` upstream; ours does not.
      run.link = object.link;
      run.u ??= 'sng';
    }
    defaults.sz ??= run.sz;
    const align = r.align === undefined ? o.align : r.align;
    const token = align === undefined ? undefined : choice(alignments, align, prefix + 'align');
    if (align && previous !== r.align) paragraph = undefined;
    // src/gen-xml.ts:1237: a run with a bullet starts a paragraph.
    if (rPara.bullet && !rPara.bullet.value.none && paragraph) paragraph = undefined;
    previous = r.align;
    const normalized = String(raw || '').replace(/\r*\n/g, '\r\n');
    // src/gen-xml.ts:1214-1222: text ending in a newline is not split
    // and upstream writes the line breaks inside one a:t, which Rust refuses at build
    // ("line break in run"); refuse it at the call instead (§5).
    check(!normalized.endsWith('\n'), api, path + 'text', raw);
    const lines = normalized.split('\r\n');
    for (const line of lines) {
      if (!paragraph) {
        paragraph = { align: token, runs: [] };
        object.paragraphs.push(paragraph);
        lineIdx = 0;
      }
      adoptParagraph(paragraph, itemDefaults, rPara, r, prefix, indents);
      // src/gen-xml.ts:1274-1276: a soft break before every fragment but the paragraph's first,
      // written even when the fragment itself is empty (Rust then writes the break only).
      const breakBefore = lineIdx++ > 0 && r.softBreakBefore ? true : undefined;
      // src/gen-xml.ts:1296-1299,1320-1326: once a run (or the shape) has a font
      // size it sticks to the shape options, and every later endParaRPr carries it.
      paragraph.endPara = endPara(defaults.sz);
      // src/slide.ts:242, src/gen-xml.ts:1065: empty fragments are dropped.
      // A linked empty run is kept anyway so Rust validates the target
      // (LinkSlideNotFound); dropping it would discard the link (fail closed).
      // A run's own link keeps an empty run (for Rust's target check); a link inherited
      // from the shape does not: upstream writes no run for empty text (m2 of PR #975).
      if (line || r.hyperlink !== undefined || breakBefore) paragraph.runs.push({ text: line, ...run, breakBefore });
      if (r.breakLine || lines.length > 1) paragraph = undefined;
    }
  }
  // A placeholder of a loaded or template layout keeps inheriting its bullets
  // and indents (M1 unit 7); upstream's defaults are for the shapes and
  // defineSlideMaster layouts it writes (PR #962 round 2 M1).
  for (const p of object.paragraphs) finishBullet(p, !target || layout.defined);
  if (target) layout.used.add(target.index);
  return object;
}


// src/core-enums.ts:30 (TRBL inches): a layout's margin unless defineSlideMaster sets one.
export const DEF_SLIDE_MARGIN = Object.freeze([0.5, 0.5, 0.5, 0.5]);

// PptxGenJS v4.0.1 src/pptxgen.ts:742-772 captures the size and copies
// options now. Keep the draft private until every object has normalized.
export function masterDefinition(input, size, taken) {
  const api = 'pres.defineSlideMaster';
  let { title, objects = [], background, slideNumber, margin = DEF_SLIDE_MARGIN } = options(api, input, api);
  if (!Reflect.ownKeys(input).length) throw new PptxGenJSCompatError('UNSUPPORTED_API', api);
  check(typeof title === 'string' && title.length && !taken(title), api, 'title', title);
  check(Array.isArray(objects), api, 'objects', objects);
  // src/pptxgen.ts:748 `_margin: props.margin || DEF_SLIDE_MARGIN_IN` (TRBL inches), read by
  // addTable's default width and autoPage (src/gen-objects.ts:859-864,903,966; src/gen-tables.ts:243-246).
  // A scalar is all four sides. Upstream turns a falsy margin into the default silently (§5: refused).
  const margins = Array.isArray(margin) ? margin : [margin, margin, margin, margin];
  check(margins.length === 4 && margins.every(m => typeof m === 'number' && Number.isFinite(m) && m >= 0 && m <= 56)
    && (Array.isArray(margin) || margin > 0), api, 'margin', margin);
  // src/gen-objects.ts:1154: the deprecated `background.fill` (before v3.5.0) becomes `color`,
  // replacing one given with it (refused together, §5).
  if (background && typeof background === 'object' && Object.hasOwn(background, 'fill')) {
    const { fill, ...rest } = background;
    check(rest.color === undefined, api, 'background.color', rest.color);
    background = { ...rest, color: fill };
  }
  const fixed = [], placeholders = [], placeholderStyles = [];
  let images = 0;
  // src/gen-objects.ts:66-84 dispatches by object key and remaps name/type.
  for (const [i, item] of objects.entries()) {
    const entry = options(api, item, 'pres.defineSlideMaster.object');
    check(Object.keys(entry).length === 1, api, 'objects', item);
    const [[key, value]] = Object.entries(entry);
    let object;
    if (key === 'text' || key === 'placeholder') {
      const { text = '', options: opts = {} } = options(api, value, 'pres.defineSlideMaster.text');
      check(typeof text === 'string', api, 'text', text);
      if (key === 'placeholder') {
        const { name, type = 'body', align, valign, margin: inset, color: ink, fontSize: sz, fontFace, ...position } =
          options(api, opts, 'pres.defineSlideMaster.placeholder');
        check(typeof name === 'string' && name.length && !placeholders.some(p => p.name === name), api, 'name', name);
        check(['body', 'title', 'pic', 'chart', 'tbl', 'media'].includes(type)
          && !(type === 'title' && placeholders.some(p => p.kind === type)), api, 'type', type);
        const style = Object.fromEntries(Object.entries({ align, valign, margin: inset, color: ink, fontSize: sz, fontFace })
          .filter(([, v]) => v !== undefined));
        // Validates the style as addText does. The layout itself takes only the prompt's
        // paragraph and run format: upstream writes a placeholder's bodyPr without its
        // valign or margin (src/gen-xml.ts:1076,1122-1125), and the format also as the
        // lstStyle level 1 (:1174), which ours does not write (known difference).
        const { rect, paragraphs } = textObject(text, { ...position, ...style }, size, i);
        const styled = [align, ink, sz, fontFace].some(v => v !== undefined);
        placeholders.push({ name, kind: type, rect, prompt: text || null, ...styled && { paragraphs } });
        placeholderStyles.push(style);
        continue;
      }
      if (opts?.placeholder !== undefined) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, 'placeholder', opts.placeholder);
      object = textObject(text, opts, size, i);
    } else if (key === 'image') object = imageObject(value, size, images++);
    else object = shapeObject(key, value, size, i);
    if (object.link) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, 'hyperlink', object.link);
    fixed.push(object);
  }
  // src/pptxgen.ts:756-769, src/gen-objects.ts:102-103
  const number = slideNumber === undefined ? null : slideNumberProp(slideNumber, size);
  return { numberSrc: number?.src ?? null, margin: margins, placeholderStyles, plan: { name: title, objects: fixed, placeholders,
    background: background === undefined ? null : backgroundProp(background).plan,
    slideNumber: number?.plan ?? null } };
}
