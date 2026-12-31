import { listRequest, resolveLists } from './numbering.mjs';
import { check, DocxJSCompatError, enumValue, options } from './contract.mjs';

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

// A color given as a ThemeColor object is not in the contract (theme/theme-color.ts); a string is a hex color.
function colorOption(val, api, key) {
  if (val !== null && typeof val === 'object') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, key, val);
  return hexColor(val, api, key);
}

// src/util/values.ts:140-146 (unsignedDecimalNumber, floors, refuses negatives); numbers only (a string is not finite).
function unsigned(val, api, key) {
  check(typeof val === 'number' && Number.isFinite(val) && Math.floor(val) >= 0, api, key, val);
  return Math.floor(val);
}

// src/file/border/border.ts:27-35 (createBorderElement): style, color, size (eighth-points), space (points).
// Known difference: upstream leaves out an attribute that is not given; the plan writes size 0, space 0 and color auto.
function borderLine(input, api, contract, prefix) {
  const b = options(api, input, contract, prefix);
  const out = { val: enumValue('BorderStyle', check(b.style !== undefined, api, prefix + 'style', b.style) && b.style, api, prefix + 'style') };
  if (b.color !== undefined) out.color = colorOption(b.color, api, prefix + 'color');
  if (b.size !== undefined) out.sz = unsigned(b.size, api, prefix + 'size');
  if (b.space !== undefined) out.space = unsigned(b.space, api, prefix + 'space');
  return out;
}

// src/file/shading/shading.ts:11-24 (createShading): `type` defaults to CLEAR, fill and color are optional.
function shadingOption(input, api, contract, prefix) {
  const s = options(api, input, contract, prefix);
  const out = {};
  if (s.type !== undefined) out.val = enumValue('ShadingType', s.type, api, prefix + 'type');
  if (s.color !== undefined) out.color = colorOption(s.color, api, prefix + 'color');
  if (s.fill !== undefined) out.fill = colorOption(s.fill, api, prefix + 'fill');
  return out;
}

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
  // run/properties.ts:341-347 (smallCaps, else allCaps: mutually exclusive), 353-355 (dstrike)
  const caps = o.allCaps !== undefined ? bool(o.allCaps, api, 'allCaps') : undefined;
  const smallCaps = o.smallCaps !== undefined ? bool(o.smallCaps, api, 'smallCaps') : undefined;
  if (smallCaps !== undefined) rPr.smallCaps = smallCaps;
  else if (caps !== undefined) rPr.caps = caps;
  if (o.doubleStrike !== undefined) rPr.dstrike = bool(o.doubleStrike, api, 'doubleStrike');
  // run/properties.ts:313-323: bCs/iCs follow bold/italics (boldComplexScript/italicsComplexScript are not in the contract)
  if (o.bold !== undefined) rPr.bCs = rPr.b = bool(o.bold, api, 'bold');
  if (o.italics !== undefined) rPr.iCs = rPr.i = bool(o.italics, api, 'italics');
  if (o.strike !== undefined) rPr.strike = bool(o.strike, api, 'strike');
  if (o.color) rPr.color = hexColor(o.color, api, 'color'); // truthiness: run/properties.ts:365
  // run/properties.ts:379 (characterSpacing, truthy: 0 is not written; signed twips, formatting.ts:35-44)
  if (o.characterSpacing) rPr.spacing = twips(o.characterSpacing, api, 'characterSpacing', true);
  // run/properties.ts:381-387 (kern, truthy; half-points)
  // Known difference: a kern that floors to 0 (0.5) is refused; upstream writes w:kern 0 and the plan range is 1..=3276.
  if (o.kern) {
    const kern = halfPoints(o.kern, api, 'kern');
    check(kern > 0, api, 'kern', o.kern);
    rPr.kern = kern;
  }
  if (o.size !== undefined) rPr.sz = halfPoints(o.size, api, 'size');
  // run/properties.ts:395-399: szCs is `size` unless sizeComplexScript is a value, and `false` or 0 writes none (truthy)
  if (o.sizeComplexScript === undefined || o.sizeComplexScript === true) {
    if (rPr.sz) rPr.szCs = rPr.sz;
  } else if (o.sizeComplexScript) {
    rPr.szCs = halfPoints(o.sizeComplexScript, api, 'sizeComplexScript');
  }
  if (o.highlight) rPr.highlight = enumValue('HighlightColor', o.highlight, api, 'highlight');
  // run/properties.ts:419-425 (border, shading), 431-437 (language: `value`, `eastAsia`, `bidirectional`)
  if (o.border) rPr.bdr = borderLine(o.border, api, 'TextRun.border', 'border.');
  if (o.shading) rPr.shd = shadingOption(o.shading, api, 'TextRun.shading', 'shading.');
  if (o.language) {
    const l = options(api, o.language, 'TextRun.language', 'language.');
    const lang = {};
    for (const [from, to] of [['value', 'val'], ['eastAsia', 'eastAsia'], ['bidirectional', 'bidi']]) {
      if (l[from] !== undefined) lang[to] = check(typeof l[from] === 'string' && /^[A-Za-z0-9-]+$/.test(l[from]), api, 'language.' + from, l[from]); // the plan takes letters, digits and hyphens only
    }
    // Known difference: upstream writes an empty w:lang; the plan has no such element.
    if (Object.keys(lang).length) rPr.lang = lang;
  }
  // run/properties.ts:439-445: both vertAlign elements are written when both are set, which is not valid; refused here
  const sub = o.subScript !== undefined && bool(o.subScript, api, 'subScript');
  const sup = o.superScript !== undefined && bool(o.superScript, api, 'superScript');
  if (sub && sup) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'superScript', o.superScript);
  if (sub) rPr.vertAlign = 'subscript';
  if (sup) rPr.vertAlign = 'superscript';
  if (o.underline === true) {
    rPr.u = 'single'; // m4: `true.type` is undefined, so createUnderline (underline.ts:121-124) defaults to SINGLE
  } else if (o.underline) {
    const u = options(api, o.underline, 'TextRun.underline', 'underline.');
    // underline.ts:122: SINGLE is the default type
    rPr.u = u.type === undefined ? 'single' : enumValue('UnderlineType', u.type, api, 'underline.type');
  }
  return rPr;
}

const MAX_BREAKS = 100_000;
// M1: 1 break is >= 31 bytes of plan, so more than 541,187 breaks in one document always exceed the 16 MiB plan limit
const MAX_TOTAL_BREAKS = 541_187;

// src/file/paragraph/run/image-data.ts:48-53 (a data URI or bare base64 string), 62-67 (the signatures)
const SIGNATURES = [
  ['png', [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]], ['jpg', [0xff, 0xd8, 0xff]],
  ['gif', [0x47, 0x49, 0x46, 0x38, 0x37, 0x61]], ['gif', [0x47, 0x49, 0x46, 0x38, 0x39, 0x61]], ['bmp', [0x42, 0x4d]],
];
const IMAGE_TYPES = ['png', 'jpg', 'gif', 'bmp'];

// A snapshot of the bytes, so changing the caller's buffer later changes nothing.
function imageBytes(data, api) {
  if (typeof data === 'string') {
    const marker = ';base64,';
    const at = data.indexOf(marker);
    let binary;
    try { binary = atob(data.substring(at === -1 ? 0 : at + marker.length)); } catch { check(false, api, 'data', data); }
    return Uint8Array.from(binary, c => c.charCodeAt(0));
  }
  if (ArrayBuffer.isView(data)) return Uint8Array.from(new Uint8Array(data.buffer, data.byteOffset, data.byteLength));
  check(data instanceof ArrayBuffer, api, 'data', data);
  return new Uint8Array(data.slice(0));
}

// src/file/paragraph/run/image-run.ts:68-82 (createImageData: pixels to EMU, rotation in degrees to 60,000ths)
// and 114-143 (the constructor). Only the inline form is in the plan: `floating`, `outline`, `solidFill`,
// `crop`, `locks`, `run`, `insertion`, `deletion`, `link`, `decorative` and an svg `type` are refused.
export function imageRun(input) {
  const api = 'ImageRun';
  // svg first: its `fallback` option would otherwise be the one named
  if (input?.type === 'svg') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'type', input.type);
  const o = options(api, input);
  check(o.data !== undefined, api, 'data', o.data);
  const data = imageBytes(o.data, api);
  // image-data.ts:75-89: a missing `type` is read from the first bytes
  const type = o.type ?? SIGNATURES.find(([, start]) => start.every((b, i) => data[i] === b))?.[0];
  check(IMAGE_TYPES.includes(type), api, 'type', o.type);
  const t = options(api, o.transformation, 'ImageRun.transformation', 'transformation.');
  for (const k of ['width', 'height']) check(typeof t[k] === 'number' && Number.isFinite(t[k]), api, 'transformation.' + k, t[k]);
  const image = { kind: 'image', data, type, cx: Math.round(t.width * 9525), cy: Math.round(t.height * 9525) };
  // image-run.ts:80 (`rotation ? … : undefined`); form.ts:82 wholeNumber
  if (t.rotation) {
    check(typeof t.rotation === 'number' && Number.isFinite(t.rotation), api, 'transformation.rotation', t.rotation);
    image.rotation = Math.round(t.rotation * 60000);
  }
  if (t.flip !== undefined) {
    const f = options(api, t.flip, 'ImageRun.transformation.flip', 'transformation.flip.');
    // form.ts:80-81: flipH / flipV are written when true
    for (const [k, key] of [['horizontal', 'flipH'], ['vertical', 'flipV']]) {
      if (f[k] !== undefined && bool(f[k], api, 'transformation.flip.' + k)) image[key] = true;
    }
  }
  // doc-properties.ts:43-83 (`id` is not accepted: Rust allocates ids). Empty description and title are left out.
  if (o.altText !== undefined) {
    const a = options(api, o.altText, 'ImageRun.altText', 'altText.');
    const alt = {};
    for (const k of ['name', 'description', 'title']) {
      if (a[k] === undefined) continue;
      check(typeof a[k] === 'string', api, 'altText.' + k, a[k]);
      if (k === 'name' || a[k] !== '') alt[k] = a[k];
    }
    if (Object.keys(alt).length) image.alt = alt;
  }
  return { kind: 'runs', inlines: [image] };
}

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

// links/hyperlink.ts:132-165 (ConcreteHyperlink: children are pushed as they are). ooxml-docx writes a hyperlink around one
// run's text, so the children must come to exactly one run (`ooxml-docx` has no hyperlink with several runs).
function hyperlinkRun(children, api) {
  check(Array.isArray(children), api, 'children', children);
  const found = [];
  for (const [i, child] of children.entries()) {
    const rec = records.get(child);
    if (rec?.kind !== 'runs' || rec.inlines.some(x => x.kind !== 'run')) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'children[' + i + ']', child);
    found.push(...rec.inlines);
  }
  if (found.length !== 1) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'children', children);
  return found;
}

const linkTarget = (val, api, key) => check(typeof val === 'string' && val !== '', api, key, val);

// links/hyperlink.ts:191-196 (InternalHyperlink: `anchor`), 232-240 (ExternalHyperlink: `link`)
export function hyperlink(input, api) {
  const o = options(api, input);
  const target = api === 'ExternalHyperlink' ? { url: linkTarget(o.link, api, 'link') } : { anchor: linkTarget(o.anchor, api, 'anchor') };
  return { kind: 'runs', inlines: [{ kind: 'hyperlink', ...target, inlines: hyperlinkRun(o.children, api) }] };
}

const holdsLink = inlines => inlines.some(i => i.kind === 'hyperlink' || (i.kind === 'bookmark' && holdsLink(i.inlines)));

// links/bookmark.ts:60-72 (`id` is the bookmark's name, `children` are written between its start and end)
export function bookmark(input) {
  const api = 'Bookmark';
  const o = options(api, input);
  check(typeof o.id === 'string' && o.id !== '', api, 'id', o.id);
  check(Array.isArray(o.children), api, 'children', o.children);
  const inlines = [];
  for (const [i, child] of o.children.entries()) {
    const rec = records.get(child);
    // ooxml-docx cannot bookmark a run inside w:hyperlink (UnsupportedContext at Packer time)
    if (rec?.kind !== 'runs' || holdsLink(rec.inlines)) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'children[' + i + ']', child);
    inlines.push(...rec.inlines);
  }
  return { kind: 'runs', inlines: [{ kind: 'bookmark', name: o.id, inlines }] };
}

// links/pageref.ts:70-82 (a dirty PAGEREF run; \h from `hyperlink`)
export function pageReference(bookmarkId, input) {
  const api = 'PageReference';
  check(typeof bookmarkId === 'string' && bookmarkId !== '', api, 'bookmarkId', bookmarkId);
  const o = input === undefined ? {} : options(api, input);
  const field = { kind: 'field', field: 'pageRef', bookmark: bookmarkId };
  if (o.hyperlink !== undefined) field.hyperlink = bool(o.hyperlink, api, 'hyperlink'); // pageref-field-instruction.ts:40 (truthy)
  return { kind: 'runs', inlines: [field] };
}

// run/sequential-identifier.ts:52-58 (a dirty `SEQ <identifier>` run)
export function sequentialIdentifier(identifier) {
  const api = 'SequentialIdentifier';
  check(typeof identifier === 'string' && identifier !== '', api, 'identifier', identifier);
  return { kind: 'runs', inlines: [{ kind: 'field', field: 'seq', identifier }] };
}

const RIGHT_TO_LEFT = { left: 'right', right: 'left' };
const BORDER_SIDES = ['top', 'left', 'bottom', 'right', 'between'];

// src/file/paragraph/properties.ts:395-540 (the order and conditions follow the constructor at 402)
function paragraphFormat(o, pPr, api) {
  if (o.widowControl !== undefined) pPr.widowControl = bool(o.widowControl, api, 'widowControl');
  const bidirectional = o.bidirectional !== undefined && bool(o.bidirectional, api, 'bidirectional');
  if (o.bidirectional !== undefined) pPr.bidi = bidirectional;
  // properties.ts:526-528: with `bidirectional`, left and right swap
  if (bidirectional && pPr.jc in RIGHT_TO_LEFT) pPr.jc = RIGHT_TO_LEFT[pPr.jc];
  if (o.outlineLevel !== undefined) {
    check(Number.isInteger(o.outlineLevel), api, 'outlineLevel', o.outlineLevel); // known difference: upstream writes a fraction as given
    pPr.outlineLvl = o.outlineLevel;
  }
  // properties.ts:467-471 (thematicBreak: a bottom border `single`, size 6, space 1, color auto, in place of `border.bottom`)
  const thematic = o.thematicBreak !== undefined && bool(o.thematicBreak, api, 'thematicBreak');
  if (o.border !== undefined || thematic) {
    const b = o.border ? options(api, o.border, 'Paragraph.border', 'border.') : {};
    const pBdr = {};
    for (const side of BORDER_SIDES) {
      if (b[side]) pBdr[side] = borderLine(b[side], api, 'Paragraph.border.' + side, 'border.' + side + '.');
    }
    if (thematic) pBdr.bottom = { val: 'single', sz: 6, space: 1, color: 'auto' };
    if (Object.keys(pBdr).length) pPr.pBdr = pBdr;
  }
  if (o.shading) pPr.shd = shadingOption(o.shading, api, 'Paragraph.shading', 'shading.');
  // properties.ts:487-504: rightTabStop, tabStops, leftTabStop, in that order (src/file/paragraph/formatting/tab-stop.ts:35-47)
  const stops = [];
  const stop = (type, position, leader, key, positionKey = key + 'position') => {
    const out = { val: enumValue('TabStopType', type, api, key + 'type'), pos: twips(position, api, positionKey, true) };
    if (leader !== undefined) out.leader = enumValue('LeaderType', leader, api, key + 'leader');
    stops.push(out);
  };
  if (o.rightTabStop !== undefined) stop('right', o.rightTabStop, undefined, 'rightTabStop.', 'rightTabStop');
  if (o.tabStops) {
    check(Array.isArray(o.tabStops), api, 'tabStops', o.tabStops);
    for (const [i, t] of o.tabStops.entries()) {
      const d = options(api, t, 'Paragraph.tabStops', 'tabStops[' + i + '].');
      check(d.type !== undefined && d.position !== undefined, api, 'tabStops[' + i + ']', t);
      stop(d.type, d.position, d.leader, 'tabStops[' + i + '].');
    }
  }
  if (o.leftTabStop !== undefined) stop('left', o.leftTabStop, undefined, 'leftTabStop.', 'leftTabStop');
  if (stops.length) pPr.tabs = stops;
}

function paragraphProperties(o, api) {
  const pPr = {};
  if (o.keepNext !== undefined) pPr.keepNext = bool(o.keepNext, api, 'keepNext');
  if (o.keepLines !== undefined) pPr.keepLines = bool(o.keepLines, api, 'keepLines');
  if (o.pageBreakBefore !== undefined) pPr.pageBreakBefore = bool(o.pageBreakBefore, api, 'pageBreakBefore');
  if (o.spacing) pPr.spacing = spacing(o.spacing, api);
  if (o.indent) pPr.ind = indent(o.indent, api);
  if (o.alignment) pPr.jc = enumValue('AlignmentType', o.alignment, api, 'alignment');
  paragraphFormat(o, pPr, api);
  return pPr;
}

export function paragraph(input) {
  const api = 'Paragraph';
  const o = typeof input === 'string' ? { text: input } : options(api, input);
  const pPr = paragraphProperties(o, api);
  // src/file/paragraph/properties.ts:407-414: `style` takes the place of `heading`
  let style;
  if (o.style) style = check(typeof o.style === 'string', api, 'style', o.style);
  else if (o.heading) style = enumValue('HeadingLevel', o.heading, api, 'heading');
  const list = listRequest(o);
  // src/file/paragraph/properties.ts:409-415
  if (!style && list && !list.custom) style = 'ListParagraph';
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
  return { kind: 'paragraph', ...(list ? { list } : {}), ...(style ? { style } : {}), ...(Object.keys(pPr).length ? { pPr } : {}), inlines };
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
  const blocks = s.children.map((child, i) => {
    const rec = records.get(child);
    if (rec?.kind !== 'paragraph' && rec?.kind !== 'toc') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'sections[0].children[' + i + ']', child);
    return rec;
  });
  // src/file/file.ts:279 (`features.updateFields`; settings.ts:353 also writes `false`, which is left out here: settings stay as they are)
  let updateFields = false;
  if (o.features !== undefined) {
    const f = options(api, o.features, 'Document.features', 'features.');
    if (f.updateFields !== undefined) updateFields = bool(f.updateFields, api, 'features.updateFields');
  }
  const props = {};
  // src/file/file.ts:230-232 (`??`, so null is "Un-named" too: m4); core-properties/properties.ts:182-203
  // m1: core-properties/properties.ts:182-203 tests `if (options.creator)` etc., so "" writes no element
  for (const k of ['creator', 'lastModifiedBy']) {
    const v = o[k] == null ? 'Un-named' : text(o[k], api, k);
    if (v !== '') props[k] = v;
  }
  for (const k of ['title', 'subject', 'keywords', 'description']) if (o[k] != null) { const v = text(o[k], api, k); if (v !== '') props[k] = v; }
  const lists = resolveLists(o.numbering, blocks, { paragraph: paragraphProperties, run: runProperties });
  return { props, lists, updateFields, ...(o.styles === undefined ? {} : { styles: normalizeStyles(o.styles) }), section: { ...sectionProperties(s.properties, api), blocks } };
}

// Sums the break counts (a reused run counts every time) before any break object exists.
export function countBreaks(blocks) {
  let total = 0;
  const walk = inlines => {
    for (const i of inlines) {
      if (i.kind === 'bookmark') walk(i.inlines);
      if (i.kind !== 'breaks') continue;
      total += i.count;
      if (total > MAX_TOTAL_BREAKS) throw new DocxJSCompatError('INVALID_VALUE', 'TextRun', 'break', total);
    }
  };
  for (const b of blocks) if (b.kind !== 'toc') walk(b.inlines);
  return total;
}

// A bookmark holds inlines too, so the counts expand at every depth.
const expand = inlines => inlines.flatMap(i => i.kind === 'breaks' ? Array.from({ length: i.count }, () => ({ kind: 'break', type: 'line' }))
  : i.kind === 'bookmark' ? [{ ...i, inlines: expand(i.inlines) }] : [i]);

// The document plan (plan.schema.json). `created` is `YYYY-MM-DDTHH:MM:SSZ`, supplied by the Packer.
export function toPlan(doc, created, base = null) {
  const { props, updateFields, section, styles, lists } = recordOf(doc, 'Document');
  // m2: a copy, so changing the returned plan never changes the record behind the next toPlan
  countBreaks(section.blocks);
  const { media, lengths } = mediaOf(section.blocks);
  const blocks = section.blocks.map(b => {
    // ADR-0038 §1b: never bookmark headings in an existing document.
    if (b.kind === 'toc') return base && b.fill === 'fromHeadings' ? { ...b, fill: 'empty' } : b;
    return { ...b, inlines: expand(b.inlines).map(i => imagePlan(i, media)) };
  });
  return structuredClone({ version: 1, base, created, props, ...lists, ...(lengths.length ? { media: lengths } : {}), ...(updateFields ? { settings: { updateFields } } : {}), ...(styles && { styles }), sections: [{ ...section, blocks }] });
}

// An image's bytes by index, in plan order (bookmarks hold inlines too); one ImageRun used twice is one entry.
function mediaOf(blocks) {
  const media = new Map();
  const walk = inlines => {
    for (const i of inlines) {
      if (i.kind === 'image' && !media.has(i.data)) media.set(i.data, media.size);
      else if (i.kind === 'bookmark') walk(i.inlines);
    }
  };
  for (const b of blocks) if (b.kind !== 'toc') walk(b.inlines);
  return { media, lengths: [...media.keys()].map(d => ({ len: d.length })) };
}
const imagePlan = (i, media) => i.kind === 'image' ? (({ data, ...image }) => ({ ...image, media: media.get(data) }))(i)
  : i.kind === 'bookmark' ? { ...i, inlines: i.inlines.map(x => imagePlan(x, media)) } : i;

const MAX_MEDIA_TOTAL = 64 * 1024 * 1024; // plan.rs MAX_MEDIA_BYTES

// The media bytes `toPlan` lists, back to back (one buffer crosses into Wasm).
export function toMedia(doc) {
  const { section } = recordOf(doc, 'Document');
  const parts = [...mediaOf(section.blocks).media.keys()];
  const total = parts.reduce((n, p) => n + p.length, 0);
  // Over the limit, copy nothing: Rust refuses the listed lengths first (PlanTooLarge).
  if (total > MAX_MEDIA_TOTAL) return new Uint8Array(0);
  const out = new Uint8Array(total);
  parts.reduce((at, p) => (out.set(p, at), at + p.length), 0);
  return out;
}

// src/file/styles/factory.ts:118-231 and style/default-styles.ts:37-478.
// Defaults are shallow: supplying run or paragraph replaces that entire group.
function builtins(indent) {
  const heading = { type: 'paragraph', basedOn: 'Normal', next: 'Normal', quickFormat: true };
  const character = { type: 'character', basedOn: 'DefaultParagraphFont', uiPriority: 99, unhideWhenUsed: true };
  const hidden = { uiPriority: 99, semiHidden: true, unhideWhenUsed: true };
  const blue = '2E74B5', dark = '1F4D78';
  const styles = {
    Title: { ...heading, name: 'Title', run: { size: 56 } },
    Strong: { ...heading, name: 'Strong', run: { bold: true } },
    ListParagraph: { type: 'paragraph', name: 'List Paragraph', basedOn: 'Normal', quickFormat: true },
    Caption: { ...heading, ...hidden, name: 'caption', uiPriority: 35, paragraph: { spacing: { after: 200 } },
      run: { italics: true, color: '44546A', size: 18 } },
    Bibliography: { type: 'paragraph', name: 'Bibliography', basedOn: 'Normal', next: 'Normal', uiPriority: 37, unhideWhenUsed: true },
    Hyperlink: { ...character, name: 'Hyperlink', run: { color: '0563C1', underline: true } },
    LineNumber: { ...character, name: 'line number', semiHidden: true },
  };
  [{ color: blue, size: 32 }, { color: blue, size: 26 }, { color: dark, size: 24 },
    { color: blue, italics: true }, { color: blue }, { color: dark }].forEach((run, i) => {
    styles['Heading' + (i + 1)] = { ...heading, name: 'heading ' + (i + 1), run };
  });
  for (const note of ['Footnote', 'Endnote']) {
    const id = note + 'Text';
    styles[note + 'Reference'] = { ...character, ...hidden, name: note.toLowerCase() + ' reference', superscript: true };
    styles[id] = { ...hidden, type: 'paragraph', basedOn: 'Normal', name: note.toLowerCase() + ' text', link: id + 'Char',
      paragraph: { spacing: { after: 0, line: 240, lineRule: 'auto' } }, run: { size: 20 } };
    styles[id + 'Char'] = { ...character, ...hidden, name: note + ' Text Char', link: id, run: { size: 20 } };
  }
  for (let n = 1; n <= 9; n++) {
    styles['TOC' + n] = { ...hidden, type: 'paragraph', basedOn: 'Normal', next: 'Normal', name: 'toc ' + n,
      uiPriority: 39, paragraph: { spacing: { after: 100 }, ...(n > 1 && { indent: { left: (n - 1) * indent } }) } };
  }
  return styles;
}

function styleFormats(o, path) {
  const result = {};
  for (const [key, field, normalize] of [['run', 'rPr', runProperties], ['paragraph', 'pPr', paragraphProperties]]) {
    if (o[key] === undefined) continue;
    const prefix = path + '.' + key + '.';
    const values = options('Document', o[key], 'styles.' + key, prefix);
    try {
      result[field] = normalize(values, 'Document');
    } catch (e) {
      if (e instanceof DocxJSCompatError) throw new DocxJSCompatError(e.code, 'Document', prefix + e.option, e.value);
      throw e;
    }
  }
  return result;
}

function normalizeStyles(input) {
  const api = 'Document';
  const o = options(api, input, 'styles', 'styles.');
  if (!Object.keys(o).length) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'styles', input);
  const defaults = options(api, o.default === undefined ? {} : o.default, 'styles.default', 'styles.default.');
  const plan = { replace: [], add: [], remove: [] };
  if (defaults.document !== undefined) {
    const path = 'styles.default.document';
    plan.docDefaults = styleFormats(options(api, defaults.document, path, path + '.'), path);
  }
  const indent = (plan.docDefaults?.rPr?.sz ?? 20) * 10;
  const built = builtins(indent);
  const names = new Map([['Normal', 'Normal'], ['DefaultParagraphFont', 'Default Paragraph Font'], ['TableNormal', 'Normal Table']]);
  for (const [id, style] of Object.entries(built)) names.set(id, style.name);
  const changed = new Map();
  // src/file/file.ts:297-324, styles/styles.ts:143-204. Last id wins before comparing names.
  function put(id, style, path) {
    check(typeof id === 'string' && id.trim(), api, path + '.id', id);
    const { run, paragraph, ...entry } = style;
    if (!entry.name) entry.name = id;
    for (const k of ['name', 'basedOn', 'next', 'link']) text(entry[k], api, path + '.' + k);
    // src/file/styles/style/style.ts:171-183. Empty overrides clear inherited references.
    if (!entry.basedOn || entry.basedOn === id) delete entry.basedOn;
    if (!entry.next) delete entry.next;
    if (!entry.link) delete entry.link;
    if (entry.quickFormat !== undefined) bool(entry.quickFormat, api, path + '.quickFormat');
    changed.delete(id);
    changed.set(id, { path, value: { ...entry, id, ...styleFormats({ run, paragraph }, path) } });
  }
  for (const [id, style] of Object.entries(built)) {
    const key = id[0].toLowerCase() + id.slice(1);
    const path = 'styles.default.' + key;
    if (defaults[key] !== undefined) {
      const override = options(api, defaults[key], 'styles.default.' + style.type, path + '.');
      const merged = { ...style, ...override };
      if (override.run !== undefined) delete merged.superscript;
      put(id, merged, path);
    } else if (indent !== 200 && /^TOC[2-9]$/.test(id)) {
      put(id, style, 'styles.default.document');
    }
  }
  const explicit = new Set();
  for (const type of ['paragraph', 'character']) {
    const key = type + 'Styles';
    if (o[key] === undefined) continue;
    check(Array.isArray(o[key]), api, 'styles.' + key, o[key]);
    for (const [i, item] of o[key].entries()) {
      const path = 'styles.' + key + '[' + i + ']';
      const style = options(api, item, 'styles.' + key, path + '.');
      // src/file/styles/style/character-style.ts:67-76
      put(style.id, { type, ...(type === 'character' && { uiPriority: 99, unhideWhenUsed: true }), ...style }, path);
      explicit.add(style.id);
    }
  }
  // Only the factory TOCs can be displaced by name. The three default marks
  // stay on the blank's ids: style constructors expose no default attribute.
  for (const [id, { value }] of changed) {
    if (/^TOC[1-9]$/.test(id) && !explicit.has(id)) continue;
    const match = /^toc ([1-9])$/i.exec(value.name);
    if (value.type === 'paragraph' && match && !explicit.has('TOC' + match[1])) {
      const toc = 'TOC' + match[1];
      if (names.delete(toc)) plan.remove.push(toc);
      changed.delete(toc);
    }
  }
  const fold = s => Array.from(s, c => c.toLowerCase()).join('');
  const used = new Set();
  for (const [id, name] of names) if (!changed.has(id)) used.add(fold(name));
  for (const [id, { path, value }] of changed) {
    const name = fold(value.name);
    if (used.has(name)) throw new DocxJSCompatError('DUPLICATE_STYLE_NAME', api, path + '.name', value.name);
    used.add(name);
    plan[names.has(id) ? 'replace' : 'add'].push(value);
  }
  return plan;
}

// src/file/table-of-contents/table-of-contents-properties.ts:20-29
const tocLevel = (v, api, key) => check(Number.isInteger(v) && v >= 1 && v <= 9, api, key, v);
// Field arguments the Packer cannot quote (ooxml-docx insert_field.rs quote) are refused here, not at Packer time.
const unquotable = v => !v.trim() || /["\u201C-\u201F\uFF02\\\p{Cc}]/u.test(v);
export function styleLevel(styleName, level, api = 'StyleLevel', prefix = '') {
  check(typeof styleName === 'string' && styleName.length && !styleName.includes(',') && !unquotable(styleName), api, prefix + 'styleName', styleName);
  return { styleName, level: tocLevel(level, api, prefix + 'level') };
}

const ownCopy = item => (item && typeof item === 'object' && !Array.isArray(item)
  ? Object.create(null, Object.getOwnPropertyDescriptors(item)) : item);

// src/file/table-of-contents/table-of-contents.ts:75-113, 157-176.
// ADR-0038 §1b treats an explicitly supplied empty cache as authoritative too.
export function tableOfContents(alias = 'Table of Contents', input = {}) {
  const api = 'TableOfContents';
  const { cachedEntries, tabLeader = 'dot', beginDirty, ...switches } = options(api, input);
  check(typeof alias === 'string', api, 'alias', alias);
  const block = { kind: 'toc', alias, switches, fill: 'fromHeadings',
    tabLeader: enumValue('LeaderType', tabLeader, api, 'tabLeader') };
  if (beginDirty !== undefined) {
    check(typeof beginDirty === 'boolean', api, 'beginDirty', beginDirty);
    // A clean field needs settings.updateFields, which M1 cannot pass (G10 StaleFieldRisk).
    if (!beginDirty) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'beginDirty', beginDirty);
    block.beginDirty = beginDirty;
  }

  // src/file/table-of-contents/field-instruction.ts:55-103. Pass styleName verbatim for \t.
  for (const [key, value] of Object.entries(switches)) {
    if (key === 'stylesWithLevels') {
      check(Array.isArray(value), api, key, value);
      switches[key] = Array.from(value, (item, i) => {
        const prefix = key + '[' + i + '].';
        // own keys of every kind are checked (a spread would drop non-enumerable ones)
        const o = options(api, ownCopy(item), 'StyleLevel', prefix);
        return styleLevel(o.styleName, o.level, api, prefix);
      });
    } else if (['hyperlink', 'useAppliedParagraphOutlineLevel', 'preserveTabInEntries',
                'preserveNewLineInEntries', 'hideTabAndPageNumbersInWebView'].includes(key)) {
      check(typeof value === 'boolean', api, key, value);
    } else {
      text(value, api, key);
      if (!value) delete switches[key];
      else if (key.endsWith('Range')) check(/^[1-9]-[1-9]$/.test(value) && value[0] <= value[2], api, key, value);
      else check(!unquotable(value), api, key, value);
    }
  }
  // src/file/table-of-contents/table-of-contents.ts:115-146, 217-242
  // m2: upstream treats an empty array as absent (table-of-contents.ts:123)
  if (cachedEntries !== undefined && !(Array.isArray(cachedEntries) && cachedEntries.length === 0)) {
    check(Array.isArray(cachedEntries), api, 'cachedEntries', cachedEntries);
    block.fill = 'cached';
    block.cachedEntries = Array.from(cachedEntries, (item, i) => {
      const prefix = 'cachedEntries[' + i + '].';
      const entry = options(api, item, 'TableOfContents.cachedEntries', prefix);
      check(typeof entry.title === 'string', api, prefix + 'title', entry.title);
      tocLevel(entry.level, api, prefix + 'level');
      text(entry.href, api, prefix + 'href');
      // upstream reads href only for hyperlinks; G10 requires a bookmark name (ADR-0011 syntax)
      if (!switches.hyperlink) delete entry.href;
      else if (entry.href !== undefined) check(/^\p{L}[\p{L}\p{N}_]{0,39}$/u.test(entry.href), api, prefix + 'href', entry.href);
      const page = entry.page;
      if (page !== undefined) check(Number.isInteger(page) && page >= 0 && page <= 0xffffffff, api, prefix + 'page', page);
      return { ...entry };
    });
  }
  return block;
}
