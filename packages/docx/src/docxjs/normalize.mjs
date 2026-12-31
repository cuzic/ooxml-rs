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
  // run.ts:206 (`children`) and 247 (`else if`): `children` wins over `text`
  if (o.children) {
    check(Array.isArray(o.children), api, 'children', o.children);
    for (const [i, child] of o.children.entries()) {
      if (typeof child === 'string') {
        // src/file/paragraph/run/run.ts:129-154,206-247 (only children recognize fields)
        const field = PAGE_FIELDS.get(child);
        if (child === 'SECTION') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'children[' + i + ']', child);
        if (field) inlines.push({ kind: 'field', field, ...(Object.keys(rPr).length ? { rPr } : {}) });
        else if (child !== '') inlines.push(run(child));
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

// src/file/document/body/section-properties/properties/column.ts:63-75
export function column(input) {
  const c = options('Column', input);
  const value = { width: twips(c.width, 'Column', 'width') };
  if (c.space !== undefined) value.space = twips(c.space, 'Column', 'space');
  return { kind: 'column', value };
}

// src/util/values.ts:99-104
const decimal = (v, api, key) => Math.floor(check(Number.isFinite(v), api, key, v));

// src/file/document/body/section-properties/properties/columns.ts:78-88
function columns(input, api, prefix) {
  const c = options(api, input, 'section.properties.column', prefix);
  const result = {};
  if (c.space !== undefined) result.space = twips(c.space, api, prefix + 'space');
  for (const k of ['separate', 'equalWidth']) if (c[k] !== undefined) result[k] = bool(c[k], api, prefix + k);
  if (c.children !== undefined) {
    check(Array.isArray(c.children), api, prefix + 'children', c.children);
    const children = Array.from(c.children, (child, i) => {
      const rec = records.get(child);
      if (rec?.kind !== 'column') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, prefix + 'children[' + i + ']', child);
      return rec.value;
    });
    if (!c.equalWidth) result.children = children;
  }
  result.count = c.count === undefined ? (result.children?.length || 1) : decimal(c.count, api, prefix + 'count');
  return result;
}

function sectionProperties(input, api, root) {
  // Upstream defaults apply to `undefined` only (destructuring), so `null` is refused as an object.
  const orEmpty = x => (x === undefined ? {} : x);
  const p = options(api, orEmpty(input), 'section.properties', root + 'properties.');
  const page = options(api, orEmpty(p.page), 'section.properties.page', root + 'properties.page.');
  const size = options(api, orEmpty(page.size), 'section.properties.page.size', root + 'properties.page.size.');
  const m = options(api, orEmpty(page.margin), 'section.properties.page.margin', root + 'properties.page.margin.');
  // section-properties.ts:187-198 (default A4); page-size.ts:122-133 (createPageSize: LANDSCAPE swaps width and height, 128-129)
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
    if (n.start !== undefined) section.pageNumbers.start = decimal(n.start, api, key + 'start');
    if (n.formatType !== undefined) section.pageNumbers.fmt = enumValue('NumberFormat', n.formatType, api, key + 'formatType');
  }
  if (p.column !== undefined) section.columns = columns(p.column, api, root + 'properties.column.');
  return section;
}

const text = (val, api, key) => (val === undefined ? undefined : check(typeof val === 'string', api, key, val));

function paragraphs(children, api, key) {
  check(Array.isArray(children), api, key, children);
  return Array.from(children, (child, i) => {
    const rec = records.get(child);
    if (rec?.kind !== 'paragraph') throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, key + '[' + i + ']', child);
    return rec;
  });
}

export function story(input, api) {
  return { kind: api, blocks: paragraphs(options(api, input).children, api, 'children') };
}

export function document(input) {
  const api = 'Document';
  const o = options(api, input);
  check(Array.isArray(o.sections), api, 'sections', o.sections);
  if (!o.sections.length) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, 'sections', o.sections);
  // src/file/file.ts:376-423
  const sections = Array.from(o.sections, (input, i) => {
    const root = 'sections[' + i + '].';
    const s = options(api, input, 'section', root);
    const section = sectionProperties(s.properties, api, root);
    section.blocks = paragraphs(s.children, api, root + 'children');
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
  const props = {};
  // src/file/file.ts:230-232 (`??`, so null is "Un-named" too: m4); core-properties/properties.ts:182-203
  // m1: core-properties/properties.ts:182-203 tests `if (options.creator)` etc., so "" writes no element
  for (const k of ['creator', 'lastModifiedBy']) {
    const v = o[k] == null ? 'Un-named' : text(o[k], api, k);
    if (v !== '') props[k] = v;
  }
  for (const k of ['title', 'subject', 'keywords', 'description']) if (o[k] != null) { const v = text(o[k], api, k); if (v !== '') props[k] = v; }
  // src/file/file.ts:277
  const result = { props, sections };
  if (o.evenAndOddHeaderAndFooters !== undefined) {
    result.settings = { evenAndOddHeaders: bool(o.evenAndOddHeaderAndFooters, api, 'evenAndOddHeaderAndFooters') };
  }
  return result;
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
  const plan = structuredClone(recordOf(doc, 'Document'));
  const stories = plan.sections.flatMap(s => [s, ...Object.values(s.headers ?? {}), ...Object.values(s.footers ?? {})]);
  countBreaks(stories.flatMap(s => s.blocks));
  for (const story of stories) {
    story.blocks = story.blocks.map(b => ({ ...b, inlines: b.inlines.flatMap(i => i.kind === 'breaks'
      ? Array.from({ length: i.count }, () => ({ kind: 'break', type: 'line' })) : [i]) }));
  }
  return { version: 1, base: null, created, ...plan };
}
