import { copiesTables, listRequest, resolveLists, userCell } from './numbering.mjs';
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

const MAX_PLAN_BYTES = 16 * 1024 * 1024;
// Each cell includes at least span and blocks, plus '[' or ',' in the cells array.
const MIN_CELL_BYTES = '{"span":1,"blocks":[]}'.length + 1;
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

const isPage = i => i.kind === 'field' && ['page', 'numPages', 'sectionPages'].includes(i.field);
const PAGE_FIELDS = new Map([['CURRENT', 'page'], ['TOTAL_PAGES', 'numPages'], ['TOTAL_PAGES_IN_SECTION', 'sectionPages']]);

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
  const joinBreaks = () => { if (inlines[0]?.kind === 'breaks' && inlines[1]?.kind === 'run') inlines[0].joined = true; };
  // run.ts:206 (`children`) and 247 (`else if`): `children` wins over `text`
  if (o.children) {
    check(Array.isArray(o.children), api, 'children', o.children);
    // B: upstream writes the strings and tabs of `children` into one w:r; a plan run keeps a tab as "\t" in its text
    let pending = '';
    const flush = () => { if (pending !== '') inlines.push(run(pending)); pending = ''; };
    for (const [i, child] of o.children.entries()) {
      if (typeof child === 'string') {
        // run.ts:129-154 and 206-247: only `children` recognize these strings; the field takes the run's rPr
        const field = PAGE_FIELDS.get(child);
        if (child === 'SECTION') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'children[' + i + ']', child);
        if (field) {
          flush();
          inlines.push({ kind: 'field', field, ...(Object.keys(rPr).length ? { rPr } : {}) });
        } else pending += child;
      } else if (records.get(child)?.kind === 'tab') {
        pending += '\t';
      } else {
        throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'children[' + i + ']', child);
      }
    }
    flush();
  } else if (o.text !== undefined) {
    check(typeof o.text === 'string', api, 'text', o.text);
    if (o.text !== '') inlines.push(run(o.text)); // a plan run cannot be empty (du1 known difference)
  }
  joinBreaks();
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

const holdsLater = inlines => inlines.some(i => i.kind === 'hyperlink' || (i.kind === 'field' && !isPage(i)) || (i.kind === 'bookmark' && holdsLater(i.inlines)));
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
  let page = -1;
  if (o.children) {
    check(Array.isArray(o.children), api, 'children', o.children);
    for (const [i, child] of o.children.entries()) {
      const rec = records.get(child);
      if (rec?.kind !== 'runs') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'children[' + i + ']', child);
      if (page < 0 && rec.inlines.some(isPage)) page = i;
      inlines.push(...rec.inlines);
    }
  }
  // A page field is written from an anchor run by run index, so a link, PageReference or SequentialIdentifier (added later) cannot share its paragraph.
  if (inlines.some(isPage) && inlines.some(i => i.kind === 'hyperlink' || (i.kind === 'field' && !isPage(i)) || (i.kind === 'bookmark' && holdsLater(i.inlines)))) {
    throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'children[' + page + ']', o.children[page]);
  }
  return { kind: 'paragraph', ...(list ? { list } : {}), ...(style ? { style } : {}), ...(Object.keys(pPr).length ? { pPr } : {}), inlines };
}

// src/file/document/body/section-properties/section-properties.ts:161-198 (defaults), 256-285 (constructor)
const MARGIN_DEFAULTS = { top: 1440, right: 1440, bottom: 1440, left: 1440, header: 708, footer: 708, gutter: 0 };
const SIGNED_MARGINS = ['top', 'bottom'];

// src/file/document/body/section-properties/properties/column.ts:63-75
export function column(input) {
  const c = options('Column', input);
  const value = { width: twips(c.width, 'Column', 'width') };
  if (c.space !== undefined) value.space = twips(c.space, 'Column', 'space');
  return { kind: 'column', value };
}

// src/util/values.ts:99-104
const decimal = (v, api, key) => Math.floor(check(Number.isFinite(v), api, key, v));

// Upstream writes these, the plan cannot: refused when the option is built (m1 of PR #937), not at Packer time.
const unsupported = (ok, api, key, value) => { if (!ok) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, key, value); };

// src/file/document/body/section-properties/properties/columns.ts:78-88
function columns(input, api, prefix) {
  const c = options(api, input, 'section.properties.column', prefix);
  const result = {};
  if (c.space !== undefined) result.space = twips(c.space, api, prefix + 'space');
  for (const k of ['separate', 'equalWidth']) if (c[k] !== undefined) result[k] = bool(c[k], api, prefix + k);
  let children = [];
  if (c.children !== undefined) {
    check(Array.isArray(c.children), api, prefix + 'children', c.children);
    children = Array.from(c.children, (child, i) => {
      const rec = records.get(child);
      if (rec?.kind !== 'column') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, prefix + 'children[' + i + ']', child);
      return rec.value;
    });
    if (!c.equalWidth) result.children = children;
  }
  result.count = c.count === undefined ? (result.children?.length || 1) : decimal(c.count, api, prefix + 'count');
  unsupported(result.count >= 1 && result.count <= 65535, api, prefix + 'count', c.count);
  // plan: unequal columns carry exactly one width each (up to 45); equal columns none
  const equal = result.equalWidth ?? children.length === 0;
  const expected = equal ? 0 : result.count;
  unsupported((result.children?.length ?? 0) === expected && expected <= 45, api, prefix + 'children', c.children);
  return result;
}

// ADR-0038 §4 rule 3: in a loaded document only what the caller gave goes into the plan; the rest stays the base's
// (`format_section` Keep). The base's `page` (ooxml-docx-wasm `inspect`) can be outside the plan's ranges, so it is never copied.
function loadPage(size, m, page, api, root) {
  const key = root + 'properties.page.';
  const given = {};
  for (const k of ['width', 'height']) if (size[k] !== undefined) given[k] = twips(size[k], api, key + 'size.' + k);
  if (size.orientation != null) given.orientation = enumValue('PageOrientation', size.orientation, api, key + 'size.orientation');
  const margin = {};
  for (const k of Object.keys(MARGIN_DEFAULTS)) if (m[k] !== undefined) margin[k] = twips(m[k], api, key + 'margin.' + k, SIGNED_MARGINS.includes(k));
  return { size: given, margin };
}

function sectionProperties(input, api, root, load = false) {
  // Upstream defaults apply to `undefined` only (destructuring), so `null` is refused as an object.
  const orEmpty = x => (x === undefined ? {} : x);
  const p = options(api, orEmpty(input), 'section.properties', root + 'properties.');
  const page = options(api, orEmpty(p.page), 'section.properties.page', root + 'properties.page.');
  const size = options(api, orEmpty(page.size), 'section.properties.page.size', root + 'properties.page.size.');
  const m = options(api, orEmpty(page.margin), 'section.properties.page.margin', root + 'properties.page.margin.');
  // section-properties.ts:187-198 (default A4); page-size.ts:122-133 (createPageSize: LANDSCAPE swaps width and height, 128-129)
  if (load) return loadSection(p, page, size, m, api, root);
  const w = twips(size.width === undefined ? 11906 : size.width, api, root + 'properties.page.size.width');
  const h = twips(size.height === undefined ? 16838 : size.height, api, root + 'properties.page.size.height');
  // m4: a null orientation is not LANDSCAPE upstream (it skips the default, page-size.ts:128), so it is portrait here
  const orient = size.orientation == null ? 'portrait' : enumValue('PageOrientation', size.orientation, api, root + 'properties.page.size.orientation');
  const landscape = orient === 'landscape';
  // page-margin.ts:70-90 (createPageMargin: top and bottom are signed)
  const margin = {};
  for (const k of Object.keys(MARGIN_DEFAULTS)) {
    margin[k] = twips(m[k] === undefined ? MARGIN_DEFAULTS[k] : m[k], api, root + 'properties.page.margin.' + k, SIGNED_MARGINS.includes(k));
  }
  const section = { page: { w: landscape ? h : w, h: landscape ? w : h, orient, margin } };
  // section-properties.ts:309-311 (type, truthy), 334-336 (titlePage, defined)
  if (p.type) section.type = enumValue('SectionType', p.type, api, root + 'properties.type');
  if (p.titlePage !== undefined) section.titlePage = bool(p.titlePage, api, root + 'properties.titlePage');
  // section-properties.ts:324-327 and properties/page-number.ts:95-100
  if (page.pageNumbers !== undefined) {
    const key = root + 'properties.page.pageNumbers.';
    const n = options(api, page.pageNumbers, 'section.properties.page.pageNumbers', key);
    section.pageNumbers = {};
    if (n.start !== undefined) {
      section.pageNumbers.start = decimal(n.start, api, key + 'start');
      unsupported(section.pageNumbers.start >= 0 && section.pageNumbers.start <= 4294967295, api, key + 'start', n.start);
    }
    // the one mapping of number formats is LevelFormat's (its values are the same set)
    if (n.formatType !== undefined) section.pageNumbers.fmt = enumValue('LevelFormat', n.formatType, api, key + 'formatType');
  }
  if (p.column !== undefined) section.columns = columns(p.column, api, root + 'properties.column.');
  return section;
}

// The fields of a section other than its page, shared by a new and a loaded document.
function loadSection(p, page, size, m, api, root) {
  const section = { given: loadPage(size, m, page, api, root) };
  if (p.type) section.type = enumValue('SectionType', p.type, api, root + 'properties.type');
  if (p.titlePage !== undefined) section.titlePage = bool(p.titlePage, api, root + 'properties.titlePage');
  if (page.pageNumbers !== undefined) {
    const key = root + 'properties.page.pageNumbers.';
    const n = options(api, page.pageNumbers, 'section.properties.page.pageNumbers', key);
    section.pageNumbers = {};
    if (n.start !== undefined) {
      section.pageNumbers.start = decimal(n.start, api, key + 'start');
      unsupported(section.pageNumbers.start >= 0 && section.pageNumbers.start <= 4294967295, api, key + 'start', n.start);
    }
    if (n.formatType !== undefined) section.pageNumbers.fmt = enumValue('LevelFormat', n.formatType, api, key + 'formatType');
  }
  if (p.column !== undefined) section.columns = columns(p.column, api, root + 'properties.column.');
  return section;
}

// src/file/footnotes/footnote/run/reference-run.ts:117-125 (FootnoteReferenceRun) and
// src/file/endnotes/endnote/run/reference-run.ts:48-56 (EndnoteReferenceRun): a number is the note's id, an object is a
// note the run brings with it (`NoteContent`), which ooxml-docx cannot write (refused, not dropped).
// Ids 0 and -1 are the separators; the id is a w:id (ST_DecimalNumber, here 32-bit).
const MAX_NOTE_ID = 2_147_483_647;
function noteId(id, api, key) {
  if (id !== null && typeof id === 'object') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, key, id);
  check(Number.isInteger(id) && id >= 1 && id <= MAX_NOTE_ID, api, key, id);
  return id;
}
export const noteReferenceRun = (id, endnote) => {
  const api = endnote ? 'EndnoteReferenceRun' : 'FootnoteReferenceRun';
  return { kind: 'runs', inlines: [{ kind: endnote ? 'endnoteRef' : 'footnoteRef', key: String(noteId(id, api, 'id')) }] };
};

const NOTE_REFS = { footnoteRef: 'footnotes', endnoteRef: 'endnotes' };
const holdsRef = inlines => inlines.some(n => n.kind in NOTE_REFS || (n.kind === 'bookmark' && holdsRef(n.inlines)));

// src/file/file.ts:340-352: `for (const key in options.footnotes)` makes a note of `parseFloat(key)` with the
// supplied children (src/file/footnotes/footnotes.ts:135-141). The mark precedes the first paragraph's text
// (src/file/footnotes/footnote/note-paragraph.ts:34-37,51-56).
// Written in key order (the order of for...in), whether referenced or not.
function notes(input, api, name) {
  const out = new Map();
  if (input === undefined) return out;
  const o = input;
  check(o && typeof o === 'object' && !Array.isArray(o), api, name, input);
  const proto = Object.getPrototypeOf(o);
  check(proto === Object.prototype || proto === null, api, name, input);
  for (const key of Object.keys(o)) {
    const at = name + '.' + key;
    const id = parseFloat(key);
    check(Number.isInteger(id) && id >= 1 && id <= MAX_NOTE_ID, api, at, key);
    const normalized = String(id);
    check(!out.has(normalized), api, at, key); // "1" and "01" are the same w:id
    const value = o[key];
    const content = options(api, value, 'Document.' + name, at + '.');
    check(Array.isArray(content.children), api, at + '.children', content.children);
    // An empty note has no paragraph to hold the number; ooxml-docx refuses it too.
    if (content.children.length === 0) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, at + '.children', content.children);
    const blocks = Array.from(content.children, (child, i) => {
      const rec = records.get(child);
      if (rec?.kind !== 'paragraph') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, at + '.children[' + i + ']', child);
      // Word has no note inside a note.
      if (holdsRef(rec.inlines)) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, at + '.children[' + i + ']', child);
      return rec;
    });
    out.set(normalized, { at, value, blocks });
  }
  return out;
}

// A reference needs its note (upstream writes a dangling w:id; Word then drops the run), and ooxml-docx writes a note
// with its one reference, so a note is referenced once and a note nobody references is refused. A reference may sit
// in a table cell or a bookmark of any section (a header or footer takes none: `plainBlock`).
function checkReferences(sections, noteLists, api) {
  const used = { footnotes: new Set(), endnotes: new Set() };
  const visit = (blocks, option) => blocks.forEach((b, i) => {
    const here = option(i);
    if (b.kind === 'table') return b.rows.forEach(r => r.cells.forEach(c => visit(c.blocks, () => here)));
    if (b.kind !== 'paragraph') return;
    const walk = inlines => {
      for (const n of inlines) {
        if (n.kind === 'bookmark') { walk(n.inlines); continue; }
        const name = NOTE_REFS[n.kind];
        if (!name) continue;
        if (!noteLists[name].has(n.key)) throw new DocxJSCompatError('UNKNOWN_FOOTNOTE', api, here, Number(n.key));
        if (used[name].has(n.key)) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, here, Number(n.key));
        used[name].add(n.key);
      }
    };
    walk(b.inlines);
  });
  sections.forEach((s, n) => visit(s.blocks, i => 'sections[' + n + '].children[' + i + ']'));
  const checkedNotes = name => Array.from(noteLists[name], ([key, { at, value, blocks }]) => {
    if (!used[name].has(key)) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, at, value);
    return { key, blocks };
  });
  return { footnotes: checkedNotes('footnotes'), endnotes: checkedNotes('endnotes') };
}

const text = (val, api, key) => (val === undefined ? undefined : check(typeof val === 'string', api, key, val));

// A header or footer holds paragraphs and tables of runs, tabs, breaks, images and page fields
// (known difference: no list, TOC, link, bookmark, pageRef or seq).
const plainBlock = b => b.kind === 'table' ? b.rows.every(r => r.cells.every(c => c.blocks.every(plainBlock)))
  : b.kind === 'paragraph' && !b.list && b.inlines.every(x => ['run', 'tab', 'breaks', 'image'].includes(x.kind) || isPage(x));

function storyBlocks(children, api, key) {
  check(Array.isArray(children), api, key, children);
  return Array.from(children, (child, i) => {
    const rec = records.get(child);
    if (!rec || !plainBlock(rec)) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, key + '[' + i + ']', child);
    return rec;
  });
}

// src/file/header.ts:42-73
export function story(input, api) {
  return { kind: api, blocks: storyBlocks(options(api, input).children, api, 'children') };
}

export function document(input, load = false) {
  const api = 'Document';
  // ADR-0038 §4: a loaded document takes only the options of `Document.load`; any other is refused.
  const o = options(api, input, load ? 'Document.load' : api);
  check(Array.isArray(o.sections), api, 'sections', o.sections);
  if (!o.sections.length) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'sections', o.sections);
  // src/file/file.ts:376-423
  const sections = Array.from(o.sections, (input, n) => {
    const root = 'sections[' + n + '].';
    const s = options(api, input, 'section', root);
    check(Array.isArray(s.children), api, root + 'children', s.children);
    const blocks = Array.from(s.children, (child, i) => {
      const rec = records.get(child);
      if (!['paragraph', 'toc', 'table'].includes(rec?.kind)) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, root + 'children[' + i + ']', child);
      return rec;
    });
    const section = { ...sectionProperties(s.properties, api, root, load), blocks };
    for (const [name, kind] of [['headers', 'Header'], ['footers', 'Footer']]) {
      if (s[name] === undefined) continue;
      const prefix = root + name + '.';
      const stories = options(api, s[name], 'section.' + name, prefix);
      section[name] = {};
      for (const [key, child] of Object.entries(stories)) {
        const rec = records.get(child);
        if (rec?.kind !== kind) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, prefix + key, child);
        section[name][key] = { blocks: rec.blocks };
      }
    }
    return section;
  });
  // src/file/file.ts:277 (`? true : false`: any truthy value is on, null is off)
  const evenAndOddHeaders = o.evenAndOddHeaderAndFooters === undefined ? undefined : Boolean(o.evenAndOddHeaderAndFooters);
  // src/file/file.ts:279 (`features.updateFields`; settings.ts:353 also writes `false`, which is left out here: settings stay as they are)
  let updateFields = false;
  if (o.features !== undefined) {
    const f = options(api, o.features, 'Document.features', 'features.');
    if (f.updateFields !== undefined) updateFields = bool(f.updateFields, api, 'features.updateFields');
  }
  const props = {};
  // src/file/file.ts:230-232 (`??`, so null is "Un-named" too: m4); core-properties/properties.ts:182-203
  // m1: core-properties/properties.ts:182-203 tests `if (options.creator)` etc., so "" writes no element
  // ADR-0038 §4: a loaded document's properties are written only when assigned, so there is no "Un-named".
  for (const k of ['creator', 'lastModifiedBy']) {
    if (load && o[k] == null) continue;
    const v = o[k] == null ? 'Un-named' : text(o[k], api, k);
    if (v !== '') props[k] = v;
  }
  for (const k of ['title', 'subject', 'keywords', 'description']) if (o[k] != null) { const v = text(o[k], api, k); if (v !== '') props[k] = v; }
  const noteLists = { footnotes: notes(o.footnotes, api, 'footnotes'), endnotes: notes(o.endnotes, api, 'endnotes') };
  const { footnotes, endnotes } = checkReferences(sections, noteLists, api);
  const bodies = sections.map(s => s.blocks);
  if (copiesTables(bodies.flat())) countBreaks(bodies.flat());
  // A note's paragraphs take lists like a body's; its blocks are resolved in place, named by the note's option path.
  const noted = [['footnotes', footnotes], ['endnotes', endnotes]].flatMap(([name, list]) => list.map(n => [name + '.' + n.key + '.children', n.blocks]));
  const lists = resolveLists(o.numbering, [...bodies, ...noted.map(([, blocks]) => blocks)], { paragraph: paragraphProperties, run: runProperties }, [...bodies.map(() => undefined), ...noted.map(([prefix]) => prefix)]);
  if (load) return { props, lists, updateFields, footnotes, endnotes, ...(o.styles === undefined ? {} : { callerStyles: normalizeLoadStyles(o.styles) }), sections };
  return { props, lists, updateFields, evenAndOddHeaders, footnotes, endnotes, ...(o.styles === undefined ? {} : { styles: normalizeStyles(o.styles) }), sections };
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
    if (block.kind === 'toc') {
      bytes = JSON.stringify(block).length;
    } else if (block.kind === 'paragraph') {
      // `list` never reaches the plan (it becomes numbering {num, ilvl}), so its names are not counted.
      const { inlines, list, ...props } = block;
      bytes = JSON.stringify(props).length;
      // A bookmark holds inlines too.
      const walk = list => {
        for (const inline of list) {
          if (inline.kind === 'breaks') breaks += inline.count;
          else if (inline.kind === 'bookmark') {
            const { inlines: inner, ...rest } = inline;
            bytes += JSON.stringify(rest).length;
            walk(inner);
          } else if (inline.kind === 'image') {
            const { data, ...rest } = inline; // the bytes are not in the plan (media)
            bytes += JSON.stringify(rest).length;
          } else bytes += JSON.stringify(inline).length;
        }
      };
      walk(inlines);
    } else {
      const { rows, columnWidths, ...props } = block;
      bytes = JSON.stringify(props).length;
      // At least one digit and a separator per column, including the opening '['.
      bytes += 2 * rows.reduce((m, r) => Math.max(m, r.cells.reduce((n, cell) => n + cell.span, 0)), 0);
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

// A bookmark holds inlines too, so the counts expand at every depth.
// D: a `break` and the text of the same TextRun are one w:r upstream, so a joined count becomes leading "\n"s of
// the run that follows (a newline in plan text is a line break).
const expand = inlines => inlines.flatMap((i, at) => i.kind === 'breaks'
  ? (i.joined ? [] : Array.from({ length: i.count }, () => ({ kind: 'break', type: 'line' })))
  : i.kind === 'bookmark' ? [{ ...i, inlines: expand(i.inlines) }]
  : i.kind === 'run' && inlines[at - 1]?.joined ? [{ ...i, text: '\n'.repeat(inlines[at - 1].count) + i.text }] : [i]);

// The document plan (plan.schema.json). `created` is `YYYY-MM-DDTHH:MM:SSZ`, supplied by the Packer.
export function toPlan(doc, created, base = null) {
  const { props, updateFields, evenAndOddHeaders, sections, styles, lists, footnotes, endnotes, load } = recordOf(doc, 'Document');
  if (load) base = { sha256: load.sha256 };
  const noted = [...footnotes, ...endnotes].flatMap(n => n.blocks);
  const storiesOf = s => [s.headers, s.footers].flatMap(group => Object.values(group ?? {}));
  // m2: a copy, so changing the returned plan never changes the record behind the next toPlan
  countBreaks([...sections.flatMap(s => [...s.blocks, ...storiesOf(s).flatMap(x => x.blocks)]), ...noted]);
  const { media, lengths } = mediaOf([...allBlocks(sections), ...noted]);
  const settings = { ...(updateFields ? { updateFields } : {}), ...(evenAndOddHeaders === undefined ? {} : { evenAndOddHeaders }) };
  const planned = sections.map(section => {
    // a loaded section's `page` holds only what the caller gave; `layout` is what tables and images measure against
    const { w, margin } = section.layout ?? section.page;
    const available = w - margin.left - margin.right - margin.gutter;
    // a loaded base's own page can be narrower than its margins; a width is never negative
    const { layout, ...rest } = section;
    const out = { ...rest, blocks: resolveBlocks(section.blocks, load ? Math.max(0, available) : available, base, media) };
    for (const name of ['headers', 'footers']) {
      if (!section[name]) continue;
      out[name] = Object.fromEntries(Object.entries(section[name]).map(([key, story]) => [key, { blocks: resolveBlocks(story.blocks, available, null, media) }]));
    }
    return out;
  });
  const noteList = list => list.map(n => ({ key: n.key, blocks: resolveBlocks(n.blocks, 0, null, media) }));
  return structuredClone({ version: 1, base, created, props, ...lists, ...(footnotes.length ? { footnotes: noteList(footnotes) } : {}), ...(endnotes.length ? { endnotes: noteList(endnotes) } : {}), ...(lengths.length ? { media: lengths } : {}), ...(Object.keys(settings).length ? { settings } : {}), ...(styles && { styles }), sections: planned });
}

// ---- Document.load (ADR-0038 §4) -------------------------------------------------------------------------------------

const GATE_CODES = { TrackRevisionsOn: 'TRACK_CHANGES_ON', DocumentProtected: 'DOCUMENT_PROTECTED', StaleFieldRisk: 'STALE_FIELDS' };
// Ids upstream's own styles refer to that are not in `builtins` (src/file/styles/defaults).
const BASE_NAMES = { Normal: 'Normal', DefaultParagraphFont: 'Default Paragraph Font', TableNormal: 'Normal Table' };
const validSize = n => Number.isInteger(n) && n >= 1 && n <= 31680;
const validMargin = m => m && Object.entries(m).every(([k, v]) => Number.isInteger(v) && Math.abs(v) <= 31680 && (v >= 0 || SIGNED_MARGINS.includes(k)));

// The same blocks with each paragraph style replaced by `fn(id, path)`; an untouched subtree is returned as it is.
function mapStyles(blocks, path, fn) {
  let changed = false;
  const out = blocks.map((b, i) => {
    const at = path + '[' + i + ']';
    if (b.kind === 'paragraph' && b.style) {
      const style = fn(b.style, at + '.style');
      if (style === b.style) return b;
      changed = true;
      return { ...b, style };
    }
    if (b.kind !== 'table') return b;
    let touched = false;
    const rows = b.rows.map((row, r) => {
      let rowTouched = false;
      const cells = row.cells.map((cell, c) => {
        const inner = mapStyles(cell.blocks, at + '.rows[' + r + '].cells[' + c + '].children', fn);
        if (inner === cell.blocks) return cell;
        rowTouched = true;
        return { ...cell, blocks: inner };
      });
      touched ||= rowTouched;
      return rowTouched ? { ...row, cells } : row;
    });
    if (!touched) return b;
    changed = true;
    return { ...b, rows };
  });
  return changed ? out : blocks;
}

// §4 "Styles": upstream's built-in ids resolve by Word's built-in name, any other id by id; the caller's own styles are
// added; a built-in the base lacks is added with upstream's definition. Returns the plan's `styles` and the blocks it applies to.
function resolveLoadStyles(rec, info, api) {
  const base = info.styles;
  const byName = name => base.filter(s => s.name != null && foldName(s.name) === foldName(name));
  const byId = id => base.filter(s => foldName(s.id) === foldName(id));
  const callers = new Map((rec.callerStyles ?? []).map(entry => [entry.value.id, entry]));
  for (const { path, value } of callers.values()) {
    if (byId(value.id).length || byName(value.name).length) throw new DocxJSCompatError('STYLE_EXISTS', api, path, value.id);
  }
  const defs = builtins(200);
  const taken = new Set([...base.map(s => foldName(s.id)), ...[...callers.keys()].map(foldName)]);
  const added = new Map();
  const ambiguous = (path, id) => new DocxJSCompatError('STYLE_AMBIGUOUS', api, path, id);
  // A reference from a style: by name for a built-in id, else by id. `strict` (a caller's style) refuses what does not resolve.
  const refer = (id, path, strict) => {
    if (callers.has(id)) return id;
    const name = BASE_NAMES[id] ?? (Object.hasOwn(defs, id) ? defs[id].name : undefined);
    const found = name === undefined ? byId(id).filter(s => s.id === id) : byName(name);
    if (found.length > 1) throw ambiguous(path, id);
    if (found.length === 1) return found[0].id;
    if (strict) throw new DocxJSCompatError('UNKNOWN_STYLE', api, path, id);
    return undefined;
  };
  const define = (upstream, id) => {
    const { basedOn, next, link, ...def } = defs[upstream];
    const path = 'styles.default.' + upstream;
    const entry = { ...def, id };
    for (const [key, ref] of [['basedOn', basedOn], ['next', next], ['link', link]]) {
      const to = ref && refer(ref, path + '.' + key, false);
      if (to) entry[key] = to;
    }
    return { ...styleEntry(id, entry, path), builtin: true };
  };
  const resolve = (id, path) => {
    if (callers.has(id) || !Object.hasOwn(defs, id)) return id;
    const def = defs[id];
    const found = byName(def.name);
    if (found.length > 1 || (found.length === 1 && found[0].type !== 'paragraph') || def.type !== 'paragraph') throw ambiguous(path, id);
    if (found.length === 1) return found[0].id;
    if (!added.has(id)) {
      let fresh = id;
      for (let k = 1; taken.has(foldName(fresh)); k++) fresh = id + k;
      taken.add(foldName(fresh));
      added.set(id, fresh);
    }
    return added.get(id);
  };
  const sections = rec.sections.map((section, n) => {
    const root = 'sections[' + n + '].';
    const out = { ...section, blocks: mapStyles(section.blocks, root + 'children', resolve) };
    for (const name of ['headers', 'footers']) {
      if (!section[name]) continue;
      out[name] = Object.fromEntries(Object.entries(section[name]).map(([key, story]) =>
        [key, { blocks: mapStyles(story.blocks, root + name + '.' + key + '.children', resolve) }]));
    }
    return out;
  });
  const notes = (list, name) => list.map(note => ({ ...note, blocks: mapStyles(note.blocks, name + '.' + note.key + '.children', resolve) }));
  const footnotes = notes(rec.footnotes, 'footnotes');
  const endnotes = notes(rec.endnotes, 'endnotes');
  const add = [...added].map(([upstream, id]) => define(upstream, id));
  for (const { path, value } of callers.values()) {
    const entry = { ...value };
    for (const key of ['basedOn', 'next', 'link']) if (entry[key] !== undefined) entry[key] = refer(entry[key], path + '.' + key, true);
    add.push(entry);
  }
  return { sections, footnotes, endnotes, styles: add.length ? { add } : undefined };
}

// §4 rule 3: what each appended section writes. An omitted field is not written, so the base's stays; the page a table
// or image measures against is the given one, else the previous section's (the base's, for the first).
function loadPages(sections, info) {
  const at = info.section?.page ?? {};
  let layout = {
    w: validSize(at.w) ? at.w : 11906, h: validSize(at.h) ? at.h : 16838,
    margin: validMargin(at.margin) ? at.margin : MARGIN_DEFAULTS,
  };
  return sections.map(({ given, ...section }) => {
    const { size, margin } = given;
    const page = {};
    let { w, h } = layout;
    if (size.width !== undefined || size.height !== undefined || size.orientation !== undefined) {
      if (size.width === undefined && size.height === undefined) {
        // orientation alone: the base's own dimensions, in the orientation asked
        [w, h] = size.orientation === 'landscape' ? [Math.max(w, h), Math.min(w, h)] : [Math.min(w, h), Math.max(w, h)];
      } else {
        // page-size.ts:128-129: LANDSCAPE swaps the width and height in effect
        w = size.width ?? w;
        h = size.height ?? h;
        if (size.orientation === 'landscape') [w, h] = [h, w];
      }
      Object.assign(page, { w, h }, size.orientation === undefined ? {} : { orient: size.orientation });
    }
    let m = layout.margin;
    if (Object.keys(margin).length) page.margin = m = { ...m, ...margin };
    layout = { w, h, margin: m };
    return { ...section, ...(Object.keys(page).length ? { page } : {}), layout };
  });
}

/**
 * `Document.load`'s record for `object` (ADR-0038 §4): the options are checked first (nothing is recorded when one is
 * refused), then the base's write gate, then its styles against the caller's. `inspect` is ooxml-docx-wasm's.
 */
export function loadedDocument(object, bytes, input, inspect) {
  const api = 'Document.load';
  const rec = document(input, true);
  const info = inspect(bytes);
  for (const gate of info.writeGate.errors) {
    if (gate.code === 'StaleFieldRisk' && rec.updateFields) continue;
    throw new DocxJSCompatError(GATE_CODES[gate.code] ?? gate.code, api, 'base', gate.message);
  }
  const { sections, footnotes, endnotes, styles } = resolveLoadStyles(rec, info, api);
  const { callerStyles, ...rest } = rec;
  return record(object, { ...rest, sections: loadPages(sections, info), footnotes, endnotes, ...(styles && { styles }), load: { bytes, sha256: info.sha256 } });
}

// Body blocks, then the blocks of the headers and footers, of every section.
const allBlocks = sections => sections.flatMap(s => [...s.blocks, ...[s.headers, s.footers].flatMap(g => Object.values(g ?? {})).flatMap(x => x.blocks)]);

// An image's bytes by index, in plan order (bookmarks hold inlines, tables hold cells); one ImageRun used twice is one entry.
function mediaOf(blocks) {
  const media = new Map();
  const walk = inlines => {
    for (const i of inlines) {
      if (i.kind === 'image' && !media.has(i.data)) media.set(i.data, media.size);
      else if (i.kind === 'bookmark') walk(i.inlines);
    }
  };
  const walkBlocks = bs => {
    for (const b of bs) {
      if (b.kind === 'table') b.rows.forEach(r => r.cells.forEach(c => walkBlocks(c.blocks)));
      else if (b.kind !== 'toc') walk(b.inlines);
    }
  };
  walkBlocks(blocks);
  return { media, lengths: [...media.keys()].map(d => ({ len: d.length })) };
}
const imagePlan = (i, media) => i.kind === 'image' ? (({ data, ...image }) => ({ ...image, media: media.get(data) }))(i)
  : i.kind === 'bookmark' ? { ...i, inlines: i.inlines.map(x => imagePlan(x, media)) } : i;

const MAX_MEDIA_TOTAL = 64 * 1024 * 1024; // plan.rs MAX_MEDIA_BYTES

// The media bytes `toPlan` lists, back to back (one buffer crosses into Wasm).
export function toMedia(doc) {
  const { sections, footnotes, endnotes } = recordOf(doc, 'Document');
  const parts = [...mediaOf([...allBlocks(sections), ...[...footnotes, ...endnotes].flatMap(n => n.blocks)]).media.keys()];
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

function styleEntry(id, style, path) {
  const api = 'Document';
  check(typeof id === 'string' && id.trim(), api, path + '.id', id);
  const { run, paragraph, ...entry } = style;
  if (!entry.name) entry.name = id;
  for (const k of ['name', 'basedOn', 'next', 'link']) text(entry[k], api, path + '.' + k);
  // src/file/styles/style/style.ts:171-183. Empty overrides clear inherited references.
  if (!entry.basedOn || entry.basedOn === id) delete entry.basedOn;
  if (!entry.next) delete entry.next;
  if (!entry.link) delete entry.link;
  if (entry.quickFormat !== undefined) bool(entry.quickFormat, api, path + '.quickFormat');
  return { ...entry, id, ...styleFormats({ run, paragraph }, path) };
}

const foldName = s => Array.from(s, c => c.toLowerCase()).join('');

// ADR-0038 §4: the caller's own styles of a loaded document. `default` (the built-ins' definitions) is not a load option:
// a loaded base keeps its own. A later definition with the same id replaces an earlier one (file.ts:297-319).
function normalizeLoadStyles(input) {
  const api = 'Document';
  const o = options(api, input, 'Document.load.styles', 'styles.');
  if (!Object.keys(o).length) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'styles', input);
  const entries = new Map();
  for (const type of ['paragraph', 'character']) {
    const key = type + 'Styles';
    if (o[key] === undefined) continue;
    check(Array.isArray(o[key]), api, 'styles.' + key, o[key]);
    for (const [i, item] of o[key].entries()) {
      const path = 'styles.' + key + '[' + i + ']';
      const style = options(api, item, 'styles.' + key, path + '.');
      // src/file/styles/style/character-style.ts:67-76
      const value = styleEntry(style.id, { type, ...(type === 'character' && { uiPriority: 99, unhideWhenUsed: true }), ...style }, path);
      entries.delete(style.id);
      entries.set(style.id, { path, value });
    }
  }
  const names = new Set();
  for (const { path, value } of entries.values()) {
    const name = foldName(value.name);
    if (names.has(name)) throw new DocxJSCompatError('DUPLICATE_STYLE_NAME', api, path + '.name', value.name);
    names.add(name);
  }
  return [...entries.values()];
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
    changed.delete(id);
    changed.set(id, { path, value: styleEntry(id, style, path) });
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
      // upstream reads href only for hyperlinks; G10 requires a bookmark name (ADR-0011 syntax, leading _ allowed for _Toc…; #935)
      if (!switches.hyperlink) delete entry.href;
      else if (entry.href !== undefined) check(/^[\p{L}_][\p{L}\p{N}_]{0,39}$/u.test(entry.href), api, prefix + 'href', entry.href);
      const page = entry.page;
      if (page !== undefined) check(Number.isInteger(page) && page >= 0 && page <= 0xffffffff, api, prefix + 'page', page);
      return { ...entry };
    });
  }
  return block;
}

// A symbol key is copied by spread and dropped by structuredClone, so it never reaches the plan.
const PERCENT = Symbol('percent');

// The plan is decoded by serde_json, which stops at 128 levels; a table adds six (table, rows, row,
// cells, cell, blocks). Tables nested deeper are refused here, before any recursion walks them.
const MAX_TABLE_DEPTH = 16;
const tableDepth = new WeakMap();

// src/file/table/table-width.ts:70-90. G3 stores pct in fiftieths, auto/nil as zero.
function width(input, api, key) {
  const o = options(api, input, 'Table.width', key + '.');
  const type = enumValue('WidthType', o.type ?? 'auto', api, key + '.type');
  if (type === 'pct') {
    const n = typeof o.size === 'string' ? o.size.replace(/%$/, '') : o.size;
    check(typeof n === 'number' || (typeof n === 'string' && NUMBER.test(n)), api, key + '.size', o.size);
    check(n >= 0 && Number.isFinite(Number(n)), api, key + '.size', o.size);
    // The grid uses the ratio as given, as upstream's resolvePreferredWidth does; the wire rounds it.
    return { type, size: Math.round(n * 50), [PERCENT]: Number(n) };
  }
  const size = twips(o.size, api, key + '.size');
  // upstream writes the size of an auto width as given (default table width: size 100)
  return type === 'dxa' || (type === 'auto' && size) ? { type, size } : { type };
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
  const t = { kind: 'table', width: { type: 'auto', size: 100 }, ...box(o, api), rows: [] };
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
  let depth = 1;
  for (const row of rows) for (const c of row.cells) for (const b of c.blocks) depth = Math.max(depth, 1 + (tableDepth.get(b) ?? 0));
  check(depth <= MAX_TABLE_DEPTH, api, 'rows', depth);
  tableDepth.set(t, depth);
  let minBytes = 0;
  let pending = new Map();
  const count = t.columnWidths?.length;
  for (const [i, { kind, cells, ...props }] of rows.entries()) {
    // Charge each occurrence before copying the row, including inherited vertical merges.
    minBytes += (cells.length + pending.size) * MIN_CELL_BYTES;
    check(minBytes <= MAX_PLAN_BYTES, api, 'rows[' + i + '].children', minBytes);
    const next = new Map();
    const expanded = [];
    let col = 0;
    let j = 0;
    while (j < cells.length || pending.has(col)) {
      const carried = pending.get(col);
      const { kind, rowSpan, ...cell } = carried ?? cells[j++];
      if (!carried) userCell.set(cell, j - 1);
      pending.delete(col);
      check(rowSpan <= rows.length - i, api, 'rows[' + i + '].children', rowSpan);
      if (rowSpan > 1) {
        cell.vMerge ??= 'restart';
        const jc = cell.blocks.at(-1)?.pPr?.jc;
        const blocks = jc ? [{ kind: 'paragraph', pPr: { jc }, inlines: [] }] : [];
        next.set(col, { ...cell, rowSpan: rowSpan - 1, vMerge: 'continue', blocks });
      }
      expanded.push(cell);
      col += cell.span;
    }
    // Ragged rows are written as given; the grid is the widest row (column-widths.ts:countGridColumns).
    check(!pending.size && col > 0 && col <= (count ?? 16384), api, 'rows[' + i + '].children', col);
    pending = next;
    t.rows.push({ ...props, cells: expanded });
  }
  return t;
}

// src/file/table/column-widths.ts:30-160. Single columns take precedence over spanning cells.
function preferred(w, available) {
  const size = w?.type === 'pct' ? w[PERCENT] / 100 * available : w?.type === 'dxa' ? w.size : 0;
  return size > 0 ? size : 0;
}

function grid(rows, total) {
  const n = rows.reduce((m, r) => Math.max(m, r.cells.reduce((sum, c) => sum + c.span, 0)), 0);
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
function resolveBlocks(blocks, available, base = null, media = new Map()) {
  return blocks.map(b => {
    // ADR-0038 §1b: never bookmark headings in an existing document.
    if (b.kind === 'toc') return base && b.fill === 'fromHeadings' ? { ...b, fill: 'empty' } : b;
    if (b.kind === 'paragraph') return { ...b, inlines: expand(b.inlines).map(i => imagePlan(i, media)) };
    const target = preferred(b.width, available);
    const columnWidths = b.columnWidths ?? grid(b.rows, target || available);
    const total = columnWidths.reduce((sum, v) => sum + v, 0);
    const scale = total > 0 && target > total ? target / total : 1;
    const rows = b.rows.map(row => {
      let col = 0;
      const cells = row.cells.map(c => {
        const size = columnWidths.slice(col, col + c.span).reduce((sum, v) => sum + v, 0);
        col += c.span;
        const cell = { ...c, blocks: resolveBlocks(c.blocks, size, null, media) };
        if (b.columnWidths && size > 0) cell.width ??= { type: 'dxa', size: Math.round(size * scale) };
        return cell;
      });
      return { ...row, cells };
    });
    return { ...b, columnWidths, rows };
  });
}
