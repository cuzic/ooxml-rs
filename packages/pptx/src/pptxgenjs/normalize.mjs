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
  // isTextBox is opt-in upstream, outside the v1 option contract.
  // A top-level hyperlink is the shape's click action
  // (src/gen-objects.ts:714-715, src/gen-xml.ts:414-419); runs do not
  // inherit it, unlike upstream's scalar addText form (known difference).
  return {
    kind: 'shape', name: o.objectName || (shape ? 'Shape ' : 'Text ') + index,
    rect, rot, flipH: o.flipH || undefined, flipV: o.flipV || undefined,
    geometry, textBox: false, fill, line, shadow: shadow(api, o.shadow),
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
// replaces the extent; x and y of the object stay. A srcRect edge can come out negative
// (`contain` always does unless the ratios match, `cover` and `crop` when the box is
// larger than the image); ooxml-pptx's PictureCrop is unsigned, so those are refused.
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
  check([l, t, r, b].every(Number.isFinite), imageApi, 'sizing', input);
  if ([l, t, r, b].some(n => n < 0)) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', imageApi, 'sizing', input);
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
  // src/gen-xml.ts:588-590 writes alphaModFix for it; ooxml-pptx has no picture
  // transparency API yet (PR Open questions), so only zero is accepted.
  if (o.transparency !== undefined) {
    check(typeof o.transparency === 'number' && Number.isFinite(o.transparency), imageApi, 'transparency', o.transparency);
    if (o.transparency) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', imageApi, 'transparency', o.transparency);
  }
  // src/gen-objects.ts:429: `typeof opt.rounding === 'boolean' ? opt.rounding : false`;
  // ours refuses other types. src/gen-xml.ts:611 writes an ellipse for true.
  if (o.rounding !== undefined) check(typeof o.rounding === 'boolean', imageApi, 'rounding', o.rounding);
  const crop = o.sizing ? sizing(o.sizing, rect, size) : undefined;
  if (crop) Object.assign(rect, crop.box);
  const object = {
    kind: 'picture', name: o.objectName || 'Image ' + imageCount, rect,
    ...(crop ? { crop: crop.srcRect } : {}), ...(o.rounding ? { rounding: true } : {}),
    rot: rotation(imageApi, o), flipH: o.flipH || undefined, flipV: o.flipV || undefined,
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
function choice(map, value, key) {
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

// src/gen-objects.ts:1083; src/gen-xml.ts:970-974
function underline(value, key) {
  if (typeof value === 'boolean') return value ? 'sng' : undefined;
  const { style } = options(api, value, 'underline', key + '.');
  const styles = 'none words sng dbl heavy dotted dottedHeavy dash dashHeavy dashLong dashLongHeavy dotDash dotDashHeavy dotDotDash dotDotDashHeavy wavy wavyHeavy wavyDbl';
  return check(styles.split(' ').includes(style), api, key + '.style', style);
}

// src/gen-objects.ts:1013; src/gen-xml.ts:846-857,965-998,1292-1305.
// Upstream inherits falsy run options, including false flags and zero transparency.
function style(o, prefix, defaults = {}, inherit = false) {
  for (const key of ['bold', 'italic', 'breakLine']) {
    if (o[key] !== undefined) check(typeof o[key] === 'boolean', api, prefix + key, o[key]);
  }
  if (o.fontFace !== undefined) check(typeof o.fontFace === 'string', api, prefix + 'fontFace', o.fontFace);
  // A placeholder run without a colour inherits the layout's (no black default).
  const ink = o.color === undefined ? defaults.color || (inherit ? undefined : { rgb: '000000' }) : color(o.color, api, prefix);
  const opacity = o.transparency === undefined ? undefined : alpha(o.transparency, api, prefix + 'transparency');
  if (ink === undefined) check(opacity === undefined, api, prefix + 'transparency', o.transparency);
  return {
    color: ink && { ...ink, alpha: opacity ?? defaults.color?.alpha },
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
// against the captured layout), :906-909 (STEP 4: a truthy result below 20
// is inches again) and src/gen-xml.ts:136-137 (the write-time
// getSmartParseNumber: a stored value below 100 is inches once more). The
// last pass is `coordinate` on the stored number, so a result outside the
// valid coordinate range is refused. Omitted coordinates default to EMU / 2.
function tableCoordinate(value, axis, key) {
  if (value === undefined) return 457200;
  let emu = coordinate(value, axis, tableApi, key);
  if (emu && emu < 20) emu = Math.round(emu * 914400);
  return coordinate(emu, axis, tableApi, key);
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
function tableGrid(opts, ncols, slideWidth) {
  // src/core-enums.ts:30, src/gen-objects.ts:859,903,909. Without
  // colW, subtract two half-inch slide margins before flooring.
  if (!Object.hasOwn(opts, 'colW')) return storedWidth(Math.floor(slideWidth / 914400 - 1), ncols, slideWidth);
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
    // src/gen-objects.ts:891-894: `opt.w = Math.floor(colW * n)` and colW is
    // unset, so the frame and the grid come from that stored width exactly
    // as when colW is omitted (src/gen-xml.ts:203-210). The stored width is
    // in inches, or in EMU from 20 up.
    check(Number.isFinite(colW[0]), tableApi, 'colW[0]', colW[0]);
    return storedWidth(Math.floor(colW[0] * ncols), ncols, slideWidth);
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
  if (border === undefined) return none();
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


// ST_TextAutonumberScheme (dml-main.xsd). src/gen-xml.ts:894 writes `style`
// raw, so only schema-valid names reach the plan; anything else is refused.
const schemes = 'alphaLcParenBoth alphaUcParenBoth alphaLcParenR alphaUcParenR alphaLcPeriod alphaUcPeriod arabicParenBoth arabicParenR arabicPeriod arabicPlain romanLcParenBoth romanUcParenBoth romanLcParenR romanUcParenR romanLcPeriod romanUcPeriod circleNumDbPlain circleNumWdBlackPlain circleNumWdWhitePlain arabicDbPeriod arabicDbPlain ea1ChsPeriod ea1ChsPlain ea1ChtPeriod ea1ChtPlain ea1JpnChsDbPeriod ea1JpnKorPlain ea1JpnKorPeriod arabic1Minus arabic2Minus hebrew2Minus thaiAlphaPeriod thaiAlphaParenR thaiAlphaParenBoth thaiNumPeriod thaiNumParenR thaiNumParenBoth hindiAlphaPeriod hindiNumPeriod hindiNumParenR hindiAlpha1Period'.split(' ');

// src/gen-xml.ts:865-866,877-882; src/gen-objects.ts:1063. Zero is omitted
// like upstream; other values that round to zero are refused.
function spacingPoints(value, key) {
  if (value === undefined) return undefined;
  const n = typeof value === 'string' ? Number(value) : value;
  if (n === 0) return undefined;
  const pts = Math.round(check(Number.isFinite(n), api, key, value) * 100);
  check(pts >= 1 && pts <= 158400, api, key, value);
  return { points: pts };
}

// src/gen-xml.ts:867-868; src/gen-objects.ts:1064
function spacingPercent(value, key) {
  if (value === undefined) return undefined;
  const n = typeof value === 'string' ? Number(value) : value;
  if (n === 0) return undefined;
  const pct = Math.round(check(Number.isFinite(n), api, key, value) * 100000);
  check(pct >= 1 && pct <= 13200000, api, key, value);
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
function bullet(value, prefix) {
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
    const startAt = typeof b.startAt === 'string' ? (b.startAt === '' ? NaN : Number(b.startAt)) : b.startAt;
    check(startAt === undefined || startAt === 0 || (Number.isInteger(startAt) && startAt >= 1 && startAt <= 32767),
      api, key + '.startAt', b.startAt);
    // `startAt || '1'`: numeric zero is 1.
    return pack({ autoNum: { scheme: style, startAt: startAt || 1 } });
  }
  check(b.style === undefined, api, key + '.style', b.style);
  check(b.startAt === undefined, api, key + '.startAt', b.startAt);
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

function adoptParagraph(paragraph, defaults, own, raw, prefix, indents) {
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
export function textObject(text, input, size, index, layout) {
  const o = options(api, input);
  let object, inherit = false, target;
  if (o.placeholder !== undefined) {
    target = placeholderOf(o.placeholder, layout);
    check(!layout.used.has(target.index), api, 'placeholder', o.placeholder);
    // The layout supplies geometry and style; overriding them is not in the contract.
    for (const key of ['x', 'y', 'w', 'h', 'fill', 'line', 'shape', 'rectRadius', 'rotate', 'flipH', 'flipV', 'shadow', 'hyperlink']) {
      if (o[key] !== undefined) throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', api, key, o[key]);
    }
    if (o.objectName !== undefined) check(typeof o.objectName === 'string', api, 'objectName', o.objectName);
    inherit = true;
    object = { kind: 'shape', name: o.objectName || undefined, placeholder: target.selector, body: body(o, true), paragraphs: [] };
  } else {
    const { shape = 'rect' } = o;
    object = frame(api, shape, o, size, index);
    object.body = body(o);
  }
  const defaults = style(o, '', {}, inherit);
  const paraDefaults = paragraphOpts(o, '');
  const alignments = { left: 'l', center: 'ctr', right: 'r', justify: 'just' };
  if (o.align !== undefined) choice(alignments, o.align, 'align');
  // src/slide.ts:242, src/gen-xml.ts:1202-1211,1065: numeric zero becomes empty.
  const scalar = typeof text === 'string' || typeof text === 'number';
  check(scalar || Array.isArray(text), api, 'text', text);
  const items = scalar ? [{ text }] : text.length ? text : [{ text: '' }];
  const indents = new Map();
  let paragraph, previous;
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
    }
    defaults.sz ??= run.sz;
    const align = r.align === undefined ? o.align : r.align;
    const token = align === undefined ? undefined : choice(alignments, align, prefix + 'align');
    if (align && previous !== r.align) paragraph = undefined;
    // src/gen-xml.ts:1237: a run with a bullet starts a paragraph.
    if (rPara.bullet && !rPara.bullet.value.none && paragraph) paragraph = undefined;
    previous = r.align;
    const normalized = String(raw || '').replace(/\r*\n/g, '\r\n');
    const lines = normalized.endsWith('\n') ? [normalized] : normalized.split('\r\n');
    for (const line of lines) {
      if (!paragraph) {
        paragraph = { align: token, runs: [] };
        object.paragraphs.push(paragraph);
      }
      adoptParagraph(paragraph, itemDefaults, rPara, r, prefix, indents);
      // src/slide.ts:242, src/gen-xml.ts:1065: empty fragments are dropped.
      // A linked empty run is kept anyway so Rust validates the target
      // (LinkSlideNotFound); dropping it would discard the link (fail closed).
      if (line || run.link !== undefined) paragraph.runs.push({ text: line, ...run });
      if (r.breakLine || lines.length > 1) paragraph = undefined;
    }
  }
  for (const p of object.paragraphs) {
    if (p.bullet !== undefined) p.bullet = p.bullet.value;
  }
  if (target) layout.used.add(target.index);
  return object;
}


// PptxGenJS v4.0.1 src/pptxgen.ts:742-772 captures the size and copies
// options now. Keep the draft private until every object has normalized.
export function masterDefinition(input, size, taken) {
  const api = 'pres.defineSlideMaster';
  const { title, objects = [], background, slideNumber } = options(api, input, api);
  if (!Reflect.ownKeys(input).length) throw new PptxGenJSCompatError('UNSUPPORTED_API', api);
  check(typeof title === 'string' && title.length && !taken(title), api, 'title', title);
  check(Array.isArray(objects), api, 'objects', objects);
  const fixed = [], placeholders = [];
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
        const { name, type = 'body', ...position } = options(api, opts, 'pres.defineSlideMaster.placeholder');
        check(typeof name === 'string' && name.length && !placeholders.some(p => p.name === name), api, 'name', name);
        check(['body', 'title', 'pic', 'chart', 'tbl', 'media'].includes(type)
          && !(type === 'title' && placeholders.some(p => p.kind === type)), api, 'type', type);
        const { rect } = textObject('', position, size, i);
        placeholders.push({ name, kind: type, rect, prompt: text || null });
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
  return { numberSrc: number?.src ?? null, plan: { name: title, objects: fixed, placeholders,
    background: background === undefined ? null : backgroundProp(background).plan,
    slideNumber: number?.plan ?? null } };
}
