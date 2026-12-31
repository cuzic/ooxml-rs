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
  const blocks = s.children.map((child, i) => {
    const rec = records.get(child);
    if (rec?.kind !== 'paragraph') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'sections[0].children[' + i + ']', child);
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

// Sums the break counts (a reused run counts every time) before any break object exists.
export function countBreaks(blocks) {
  let total = 0;
  for (const b of blocks) {
    for (const i of b.inlines) {
      if (i.kind !== 'breaks') continue;
      total += i.count;
      if (total > MAX_TOTAL_BREAKS) throw new DocxJSCompatError('INVALID_VALUE', 'TextRun', 'break', total);
    }
  }
  return total;
}

// The document plan (plan.schema.json). `created` is `YYYY-MM-DDTHH:MM:SSZ`, supplied by the Packer.
export function toPlan(doc, created) {
  const { props, section } = recordOf(doc, 'Document');
  // m2: a copy, so changing the returned plan never changes the record behind the next toPlan
  countBreaks(section.blocks);
  const blocks = section.blocks.map(b => ({ ...b, inlines: b.inlines.flatMap(i => i.kind === 'breaks' ? Array.from({ length: i.count }, () => ({ kind: 'break', type: 'line' })) : [i]) }));
  const { media, lengths } = mediaOf(blocks);
  const withMedia = blocks.map(b => ({ ...b, inlines: b.inlines.map(i => i.kind === 'image' ? imagePlan(i, media) : i) }));
  return structuredClone({ version: 1, base: null, created, props, ...(lengths.length ? { media: lengths } : {}), sections: [{ ...section, blocks: withMedia }] });
}

// An image's bytes by index, in plan order; one ImageRun used twice is one entry.
function mediaOf(blocks) {
  const media = new Map();
  for (const b of blocks) for (const i of b.inlines) if (i.kind === 'image' && !media.has(i.data)) media.set(i.data, media.size);
  return { media, lengths: [...media.keys()].map(d => ({ len: d.length })) };
}
const imagePlan = ({ data, ...image }, media) => ({ ...image, media: media.get(data) });

const MAX_MEDIA_TOTAL = 64 * 1024 * 1024; // plan.rs MAX_MEDIA_BYTES

// The media bytes `toPlan` lists, back to back (one buffer crosses into Wasm).
export function toMedia(doc) {
  const { section } = recordOf(doc, 'Document');
  const parts = [...mediaOf(section.blocks).media.keys()];
  // Over the limit, copy nothing: Rust refuses the listed lengths first (PlanTooLarge).
  if (parts.reduce((n, p) => n + p.length, 0) > MAX_MEDIA_TOTAL) return new Uint8Array(0);
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  parts.reduce((at, p) => (out.set(p, at), at + p.length), 0);
  return out;
}
