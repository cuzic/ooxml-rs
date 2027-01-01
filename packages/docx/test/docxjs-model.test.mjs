import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  Table, TableCell, TableRow, AlignmentType, convertInchesToTwip, convertMillimetersToTwip, Document, DocxJSCompatError, HeadingLevel,
  Bookmark, ExternalHyperlink, InternalHyperlink, PageReference, SequentialIdentifier,
  PageBreak, Paragraph, Tab, TextRun, UnderlineType, PageOrientation, LineRuleType, SectionType,
  BorderStyle, ShadingType, TabStopType, LeaderType, TabStopPosition, TableOfContents, StyleLevel,
  Header, Footer, Column, NumberFormat, PageNumber, LevelFormat, EndnoteReferenceRun, FootnoteReferenceRun, ImageRun,
} from '../src/docxjs/index.mjs';
import { toMedia, toPlan } from '../src/docxjs/normalize.mjs';
import { CONTRACTS, ENUMS } from '../src/docxjs/contract.mjs';
import { render } from '../scripts/gen-contracts.mjs';

const schema = JSON.parse(readFileSync(new URL('../../../crates/ooxml-docx-wasm/plan.schema.json', import.meta.url), 'utf8'));
const created = '2026-12-29T00:00:00Z';

// Just enough JSON Schema for plan.schema.json: $ref, anyOf, oneOf, const, enum, type, bounds,
// required, properties, additionalProperties, items.
function validate(value, s, path = '') {
  if (s.$ref) return validate(value, schema.$defs[s.$ref.replace('#/$defs/', '')], path);
  if (s.anyOf) {
    assert.ok(s.anyOf.some(alt => { try { validate(value, alt, path); return true; } catch { return false; } }), path + ': anyOf');
    return;
  }
  if (s.oneOf) {
    const hits = s.oneOf.filter(alt => { try { validate(value, alt, path); return true; } catch { return false; } });
    assert.equal(hits.length, 1, path + ': oneOf');
    return;
  }
  if ('const' in s) assert.equal(value, s.const, path);
  if (s.enum) assert.ok(s.enum.includes(value), path + ': enum ' + value);
  const types = [].concat(s.type ?? []);
  const kind = value === null ? 'null' : Array.isArray(value) ? 'array' : Number.isInteger(value) ? 'integer' : typeof value;
  if (types.length) assert.ok(types.includes(kind) || (kind === 'integer' && types.includes('number')), path + ': type ' + kind);
  if (typeof value === 'number') {
    if (s.minimum !== undefined) assert.ok(value >= s.minimum, path + ': minimum');
    if (s.maximum !== undefined) assert.ok(value <= s.maximum, path + ': maximum');
  }
  if (Array.isArray(value)) value.forEach((v, i) => validate(v, s.prefixItems?.[i] ?? s.items, path + '/' + i));
  if (kind === 'object') {
    for (const k of s.required ?? []) assert.ok(k in value, path + ': missing ' + k);
    for (const [k, v] of Object.entries(value)) {
      assert.ok(s.properties?.[k], path + '/' + k + ': unknown field');
      validate(v, s.properties[k], path + '/' + k);
    }
  }
}
const plan = doc => { const p = toPlan(doc, created); validate(p, schema); return p; };
// line breaks of an inline list: break inlines, and the leading newlines of a run that a TextRun's break joined (D)
const breaksOf = inlines => inlines.reduce((n, i) => n + (i.kind === 'break') + (i.text?.match(/\n/g)?.length ?? 0), 0);
const one = (children, extra = {}) => new Document({ sections: [{ children }], ...extra });
const body = children => plan(one(children)).sections[0].blocks;
const refused = (fn, code, option) => {
  assert.throws(fn, e => e instanceof DocxJSCompatError && e.code === code && (option === undefined || e.option === option), `${code} ${option}`);
};

test('unit conversion functions floor (src/util/convenience-functions.ts:30,47)', () => {
  assert.equal(convertInchesToTwip(1), 1440);
  assert.equal(convertInchesToTwip(0.999), 1438);
  assert.equal(convertMillimetersToTwip(25.4), 1440);
  assert.equal(convertMillimetersToTwip(10), 566);
});

test('defaults: A4, margins, props (section-properties.ts:161-198; file.ts:230-232)', () => {
  const p = plan(one([]));
  assert.deepEqual(p.sections[0].page, {
    w: 11906, h: 16838, orient: 'portrait',
    margin: { top: 1440, right: 1440, bottom: 1440, left: 1440, header: 708, footer: 708, gutter: 0 },
  });
  assert.deepEqual(p.props, { creator: 'Un-named', lastModifiedBy: 'Un-named' });
  assert.equal(p.base, null);
  assert.equal(p.version, 1);
  assert.equal(p.created, created);
  assert.deepEqual(p.sections[0].blocks, []);
});

test('document props (core-properties/properties.ts:182-203)', () => {
  const p = plan(one([], { title: 'T', subject: 'S', creator: 'C', keywords: 'K', description: 'D', lastModifiedBy: 'L' }));
  assert.deepEqual(p.props, { creator: 'C', lastModifiedBy: 'L', title: 'T', subject: 'S', keywords: 'K', description: 'D' });
  refused(() => one([], { title: 1 }), 'INVALID_VALUE', 'title');
  // m1: "" writes no element upstream
  const e = plan(one([], { title: '', subject: '', creator: '', keywords: '', description: '', lastModifiedBy: '' }));
  assert.deepEqual(e.props, {});
});

test('break count is capped before any loop (M1) and enums are frozen (n1)', () => {
  const t0 = Date.now();
  for (const b of [1e9, '1e9', 100_001]) refused(() => new TextRun({ text: 'x', break: b }), 'INVALID_VALUE', 'break');
  assert.ok(Date.now() - t0 < 1000);
  assert.doesNotThrow(() => new TextRun({ text: 'x', break: 100_000 }));
  // M1 (round 3): the total over the document is capped, for distinct runs and for one reused run
  const t1 = Date.now();
  const para = runs => new Paragraph({ children: runs });
  const six = Array.from({ length: 6 }, () => new TextRun({ text: 'a', break: 100_000 }));
  refused(() => toPlan(new Document({ sections: [{ children: [para(six)] }] }), created), 'INVALID_VALUE', 'break');
  const same = new TextRun({ text: 'a', break: 100_000 });
  refused(() => toPlan(new Document({ sections: [{ children: [para(Array(6).fill(same))] }] }), created), 'INVALID_VALUE', 'break');
  refused(() => toPlan(new Document({ sections: [{ children: six.map(r => para([r])) }] }), created), 'INVALID_VALUE', 'break');
  assert.ok(Date.now() - t1 < 1000);
  const five = toPlan(new Document({ sections: [{ children: [para(six.slice(0, 5))] }] }), created);
  assert.equal(five.sections[0].blocks[0].inlines.length, 5); assert.equal(breaksOf(five.sections[0].blocks[0].inlines), 500_000);
  assert.ok(Object.isFrozen(AlignmentType));
  assert.throws(() => { 'use strict'; AlignmentType.FOO = 'weird'; }, TypeError);
});

test('universal measures convert to integer twips, half away from zero (ADR-0038 §2; values.ts:317-328)', () => {
  const margin = m => plan(new Document({
    sections: [{ properties: { page: { margin: m } }, children: [] }],
  })).sections[0].page.margin;
  assert.equal(margin({ left: '1in' }).left, 1440);
  assert.equal(margin({ left: '2.54cm' }).left, 1440);
  assert.equal(margin({ left: '25.4mm' }).left, 1440);
  assert.equal(margin({ left: '72pt' }).left, 1440);
  assert.equal(margin({ left: '6pc' }).left, 1440);
  assert.equal(margin({ left: '1pi' }).left, 240);
  assert.equal(margin({ left: '0.025pt' }).left, 1); // 0.5 rounds away from zero
  assert.equal(margin({ top: '-0.025pt' }).top, -1);
  assert.equal(margin({ top: '-1in' }).top, -1440); // top and bottom are signed (page-margin.ts:70-90)
  assert.equal(margin({ left: 1440.9 }).left, 1440); // numbers floor (values.ts:99-104)
  refused(() => margin({ left: '-1in' }), 'INVALID_VALUE', 'sections[0].properties.page.margin.left');
  refused(() => margin({ left: -1 }), 'INVALID_VALUE');
  refused(() => margin({ left: '1 inch' }), 'INVALID_VALUE');
  refused(() => margin({ left: '1e308in' }), 'INVALID_VALUE');
  refused(() => margin({ left: NaN }), 'INVALID_VALUE');
  refused(() => margin({ left: null }), 'INVALID_VALUE');
});

test('numeric strings are read as numbers (values.ts:245)', () => {
  const p = body([new Paragraph({ text: 'x', indent: { left: '720', firstLine: ' 360.7 ' } })]);
  assert.deepEqual(p[0].pPr.ind, { left: 720, firstLine: 360 });
  assert.equal(body([new Paragraph({ children: [new TextRun({ text: 'x', size: '24' })] })])[0].inlines[0].rPr.sz, 24);
  refused(() => new TextRun({ text: 'x', size: 'big' }), 'INVALID_VALUE', 'size');
});

test('LANDSCAPE swaps width and height (page-size.ts:122-133)', () => {
  const page = size => plan(new Document({ sections: [{ properties: { page: { size } }, children: [] }] })).sections[0].page;
  assert.deepEqual([page({ orientation: PageOrientation.LANDSCAPE }).w, page({ orientation: 'landscape' }).h], [16838, 11906]);
  assert.equal(page({ orientation: 'landscape' }).orient, 'landscape');
  assert.deepEqual([page({ width: '8in', height: '5in', orientation: 'landscape' }).w, page({ width: '8in', height: '5in', orientation: 'landscape' }).h], [7200, 11520]);
  assert.deepEqual([page({ width: '8in', height: '5in' }).w, page({ width: '8in', height: '5in' }).h], [11520, 7200]);
  assert.equal(page({}).orient, 'portrait');
  refused(() => page({ orientation: 'sideways' }), 'UNSUPPORTED_OPTION');
  refused(() => page({ width: 0, code: 9 }), 'UNSUPPORTED_OPTION', 'sections[0].properties.page.size.code');
});

test('section type and titlePage (section-properties.ts:309-311,334-336)', () => {
  const s = props => plan(new Document({ sections: [{ properties: props, children: [] }] })).sections[0];
  assert.equal(s({ type: 'continuous' }).type, 'continuous');
  assert.equal(s({ titlePage: false }).titlePage, false);
  assert.equal('type' in s({}), false);
  refused(() => s({ type: 'nextColumn' }), 'UNSUPPORTED_OPTION', 'sections[0].properties.type');
  refused(() => s({ titlePage: 'yes' }), 'INVALID_VALUE', 'sections[0].properties.titlePage');
  assert.deepEqual(s({ column: { count: 2.5 } }).columns, { count: 2 });
});

test('colours: with and without #, auto, invalid (values.ts:373-381)', () => {
  const color = c => body([new Paragraph({ children: [new TextRun({ text: 'x', color: c })] })])[0].inlines[0].rPr.color;
  assert.equal(color('FF0000'), 'FF0000');
  assert.equal(color('#00ff00'), '00ff00');
  assert.equal(color('auto'), 'auto');
  for (const bad of ['#auto', 'FF00', 'FF00000', 'GG0000', '##FF0000', 'FF000 ', 12, { theme: 'accent1' }]) {
    refused(() => new TextRun({ text: 'x', color: bad }), 'INVALID_VALUE', 'color');
  }
  assert.equal(body([new Paragraph({ children: [new TextRun({ text: 'x', color: '' })] })])[0].inlines[0].rPr, undefined); // truthiness (run/properties.ts:365)
});

test('run formats (run/properties.ts:299-398)', () => {
  const rPr = o => body([new Paragraph({ children: [new TextRun({ text: 'x', ...o })] })])[0].inlines[0].rPr;
  assert.deepEqual(rPr({ bold: true, italics: false, strike: true }), { b: true, bCs: true, i: false, iCs: false, strike: true }); // run/properties.ts:313-323: bCs/iCs follow b/i, false included
  assert.deepEqual(rPr({ size: '12pt' }), { sz: 24, szCs: 24 }); // run/properties.ts:395-399: szCs follows size
  assert.deepEqual(rPr({ size: 24.9 }), { sz: 24, szCs: 24 });
  assert.deepEqual(rPr({ size: '10.25pt' }), { sz: 21, szCs: 21 }); // 20.5 half-points
  assert.deepEqual(rPr({ underline: {} }), { u: 'single' }); // underline.ts:122
  assert.deepEqual(rPr({ underline: { type: UnderlineType.WAVE } }), { u: 'wave' });
  assert.deepEqual(rPr({ highlight: 'yellow' }), { highlight: 'yellow' });
  assert.deepEqual(rPr({ font: 'Arial' }), { font: { ascii: 'Arial', hAnsi: 'Arial', eastAsia: 'Arial', cs: 'Arial' } });
  assert.deepEqual(rPr({ font: { eastAsia: 'MS Mincho' } }), { font: { eastAsia: 'MS Mincho' } });
  assert.equal(rPr({}), undefined);
  refused(() => new TextRun({ text: 'x', size: -2 }), 'INVALID_VALUE', 'size');
  refused(() => new TextRun({ text: 'x', size: '-1pt' }), 'INVALID_VALUE', 'size');
  refused(() => new TextRun({ text: 'x', bold: 1 }), 'INVALID_VALUE', 'bold');
  refused(() => new TextRun({ text: 'x', highlight: 'pink' }), 'UNSUPPORTED_OPTION', 'highlight');
  refused(() => new TextRun({ text: 'x', underline: { type: 'zigzag' } }), 'UNSUPPORTED_OPTION', 'underline.type');
  refused(() => new TextRun({ text: 'x', underline: { color: 'FF0000' } }), 'UNSUPPORTED_OPTION', 'underline.color');
  refused(() => new TextRun({ text: 'x', font: { name: 'A', hint: 'eastAsia' } }), 'UNSUPPORTED_OPTION', 'font.name');
});

test('text, children and break in a run (run.ts:200-249)', () => {
  const inl = o => body([new Paragraph({ children: [new TextRun(o)] })])[0].inlines;
  assert.deepEqual(inl('plain'), [{ kind: 'run', text: 'plain' }]);
  // children wins over text (run.ts:247 `else if`)
  assert.deepEqual(inl({ text: 'ignored', children: ['a', new Tab(), 'b'], bold: true }), [
    { kind: 'run', text: 'a\tb', rPr: { b: true, bCs: true } }, // B: one run
  ]);
  assert.deepEqual(inl({ text: 'x', break: 2 }), [{ kind: 'run', text: '\n\nx' }]); // D: one run, as upstream
  assert.deepEqual(inl({ text: '' }), []); // an empty plan run is refused by Rust (du1 known difference)
  assert.deepEqual(inl({}), []);
  refused(() => new TextRun({ children: [new PageBreak()] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new TextRun({ children: ['PAGE'].concat([1]) }), 'UNSUPPORTED_OPTION', 'children[1]');
  refused(() => new TextRun({ text: 5 }), 'INVALID_VALUE', 'text');
});

test('paragraph: string, text, children (paragraph.ts:126-155)', () => {
  assert.deepEqual(body([new Paragraph('hi')]), [{ kind: 'paragraph', inlines: [{ kind: 'run', text: 'hi' }] }]);
  // `text` comes first, then `children`
  const b = body([new Paragraph({ text: 'a', children: [new TextRun('b'), new PageBreak(), new TextRun({ text: 'c', italics: true })] })]);
  assert.deepEqual(b[0].inlines, [
    { kind: 'run', text: 'a' }, { kind: 'run', text: 'b' }, { kind: 'break', type: 'page' }, { kind: 'run', text: 'c', rPr: { i: true, iCs: true } },
  ]);
  assert.deepEqual(body([new Paragraph({ text: '' })])[0].inlines, []); // `if (options.text)` is truthy-only
  refused(() => new Paragraph({ children: ['loose'] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new Paragraph({ children: [new Tab()] }), 'UNSUPPORTED_OPTION', 'children[0]');
});

test('heading and style ids (paragraph/properties.ts:407-414; style.ts:63-68)', () => {
  assert.equal(body([new Paragraph({ heading: HeadingLevel.HEADING_1 })])[0].style, 'Heading1');
  assert.equal(body([new Paragraph({ heading: HeadingLevel.TITLE })])[0].style, 'Title');
  assert.equal(body([new Paragraph({ heading: HeadingLevel.HEADING_6, style: 'MyStyle' })])[0].style, 'MyStyle'); // style wins
  assert.equal(body([new Paragraph({ heading: 'Heading2', style: '' })])[0].style, 'Heading2'); // empty style is falsy
  refused(() => new Paragraph({ heading: 'Heading7' }), 'UNSUPPORTED_OPTION', 'heading');
  refused(() => new Paragraph({ style: 3 }), 'INVALID_VALUE', 'style');
});

test('alignment (alignment.ts:45-70)', () => {
  const jc = a => body([new Paragraph({ alignment: a })])[0].pPr.jc;
  assert.equal(jc(AlignmentType.CENTER), 'center');
  assert.equal(jc(AlignmentType.JUSTIFIED), 'both');
  assert.equal(jc(AlignmentType.DISTRIBUTE), 'distribute');
  refused(() => new Paragraph({ alignment: 'start' }), 'UNSUPPORTED_OPTION', 'alignment');
  refused(() => new Paragraph({ alignment: 'thaiDistribute' }), 'UNSUPPORTED_OPTION', 'alignment');
});

test('spacing and indent (spacing.ts:93-104; indent.ts:73-85)', () => {
  const pPr = o => body([new Paragraph(o)])[0].pPr;
  assert.deepEqual(pPr({ spacing: { before: 120.9, after: '240', line: 276, lineRule: 'auto' } }).spacing, { before: 120, after: 240, line: 276, lineRule: 'auto' });
  assert.deepEqual(pPr({ spacing: { before: '0.5in', line: '12pt', lineRule: 'exact' } }).spacing, { before: 720, line: 240, lineRule: 'exact' });
  assert.deepEqual(pPr({ indent: { left: '1in', right: -100, hanging: 360 } }).ind, { left: 1440, right: -100, hanging: 360 });
  assert.deepEqual(pPr({ keepNext: true, keepLines: false, pageBreakBefore: true }), { keepNext: true, keepLines: false, pageBreakBefore: true });
  refused(() => new Paragraph({ spacing: { line: '12pt' } }), 'UNSUPPORTED_OPTION', 'spacing.line');
  refused(() => new Paragraph({ spacing: { lineRule: 'exact' } }), 'UNSUPPORTED_OPTION', 'spacing.lineRule');
  refused(() => new Paragraph({ spacing: { line: 1, lineRule: 'exactly' } }), 'UNSUPPORTED_OPTION', 'spacing.lineRule');
  refused(() => new Paragraph({ spacing: { beforeAutoSpacing: true } }), 'UNSUPPORTED_OPTION', 'spacing.beforeAutoSpacing');
  refused(() => new Paragraph({ indent: { firstLine: 1, hanging: 1 } }), 'UNSUPPORTED_OPTION', 'indent.hanging');
  refused(() => new Paragraph({ indent: { start: 1 } }), 'UNSUPPORTED_OPTION', 'indent.start');
  refused(() => new Paragraph({ indent: { hanging: -1 } }), 'INVALID_VALUE', 'indent.hanging');
  refused(() => new Paragraph({ keepNext: 'yes' }), 'INVALID_VALUE', 'keepNext');
});

test('options outside the contract are UNSUPPORTED_OPTION and record nothing (ADR-0038 criterion 4)', () => {
  for (const [Class, option] of [[Paragraph, 'numbering'], [Paragraph, 'bullet'], [Paragraph, 'frame'], [TextRun, 'emphasisMark'], [TextRun, 'style']]) {
    refused(() => new Class({ [option]: {} }), 'UNSUPPORTED_OPTION', option);
  }
  refused(() => one([], { styles: {} }), 'UNSUPPORTED_OPTION', 'styles');
  assert.deepEqual(plan(new Document({ sections: [{ children: [], headers: {} }] })).sections[0].headers, {});
  assert.deepEqual(plan(new Document({ sections: [{ children: [] }, { children: [] }] })).sections, [plan(one([])).sections[0], plan(one([])).sections[0]]);
  refused(() => new Document({ sections: [] }), 'UNSUPPORTED_OPTION', 'sections');
  refused(() => one([{ not: 'a paragraph' }]), 'UNSUPPORTED_OPTION', 'sections[0].children[0]');
  refused(() => new Document({}), 'INVALID_VALUE', 'sections');
  refused(() => new Paragraph(new Paragraph('x')), 'INVALID_VALUE');
  refused(() => new Paragraph([]), 'INVALID_VALUE');
  // The refusing constructor leaves no record, so the object cannot enter a plan.
  const fake = Object.create(Paragraph.prototype);
  refused(() => toPlan(fake, created), 'INVALID_VALUE');
});

test('every contracted option is accepted and every other key refused', () => {
  const ok = {
    Header: { children: [] }, Footer: { children: [] }, Column: { width: 100, space: 0 },
    Document: { numbering: { config: [] }, styles: { default: {} }, features: {}, evenAndOddHeaderAndFooters: true, title: 't', subject: 's', creator: 'c', keywords: 'k', description: 'd', lastModifiedBy: 'l', sections: [{ children: [] }], footnotes: {}, endnotes: {} },
    Paragraph: { bullet: undefined, numbering: { reference: 'a', level: 0 }, text: 'x', children: [], heading: 'Heading1', style: 's', alignment: 'left', spacing: {}, indent: {}, keepNext: true, keepLines: true, pageBreakBefore: true,
      border: {}, shading: {}, tabStops: [], leftTabStop: 1, rightTabStop: 2, outlineLevel: 0, widowControl: true, bidirectional: false, thematicBreak: false },
    TextRun: { text: 'x', children: ['x'], break: 1, bold: true, italics: true, underline: {}, strike: true, color: 'auto', size: 2, font: 'F', highlight: 'red',
      allCaps: true, smallCaps: true, doubleStrike: true, characterSpacing: 1, kern: 1, language: {}, border: { style: 'single' }, shading: {},
      superScript: true, subScript: false, sizeComplexScript: true },
  };
  const classes = { Header, Footer, Column, Document, Paragraph, TextRun };
  for (const [name, options] of Object.entries(ok)) {
    assert.deepEqual(Object.keys(options).sort(), [...CONTRACTS[name]].sort(), name);
    new classes[name](options);
    refused(() => new classes[name]({ ...options, zzz: 1 }), 'UNSUPPORTED_OPTION', 'zzz');
  }
  const run = [new TextRun('x')];
  const links = {
    ExternalHyperlink: [{ children: run, link: 'https://a.b' }, o => new ExternalHyperlink(o)],
    InternalHyperlink: [{ children: run, anchor: 'a' }, o => new InternalHyperlink(o)],
    Bookmark: [{ id: 'a', children: run }, o => new Bookmark(o)],
    PageReference: [{ hyperlink: true }, o => new PageReference('a', o)],
  };
  for (const [name, [options, make]] of Object.entries(links)) {
    assert.deepEqual(Object.keys(options).sort(), [...CONTRACTS[name]].sort(), name);
    make(options);
    refused(() => make({ ...options, zzz: 1 }), 'UNSUPPORTED_OPTION', 'zzz');
  }
  assert.deepEqual(CONTRACTS['Document.features'], ['updateFields']);
});

test('the generated contract table matches the code (--check)', () => {
  assert.equal(readFileSync(new URL('../docxjs-option-contracts.mjs', import.meta.url), 'utf8'), render());
});

test('M1: exported enums have every upstream member; plan-less values are refused, not dropped', () => {
  assert.equal(AlignmentType.START, 'start');
  assert.equal(AlignmentType.THAI_DISTRIBUTE, 'thaiDistribute');
  assert.equal(LineRuleType.EXACTLY, 'exactly');
  assert.equal(SectionType.NEXT_COLUMN, 'nextColumn');
  assert.equal(Object.keys(ENUMS.AlignmentType).length, 13);
  const props = type => new Document({ sections: [{ properties: { type }, children: [] }] });
  for (const a of ['START', 'END', 'MEDIUM_KASHIDA', 'NUM_TAB', 'HIGH_KASHIDA', 'LOW_KASHIDA', 'THAI_DISTRIBUTE']) {
    refused(() => new Paragraph({ text: 'x', alignment: AlignmentType[a] }), 'UNSUPPORTED_OPTION', 'alignment');
  }
  refused(() => new Paragraph({ spacing: { line: 240, lineRule: LineRuleType.EXACTLY } }), 'UNSUPPORTED_OPTION', 'spacing.lineRule');
  refused(() => props(SectionType.NEXT_COLUMN), 'UNSUPPORTED_OPTION', 'sections[0].properties.type');
  assert.equal(plan(props(SectionType.ODD_PAGE)).sections[0].type, 'oddPage');
  assert.equal(body([new Paragraph({ alignment: AlignmentType.LEFT })])[0].pPr.jc, 'left');
});

test('page-number field strings in TextRun children (run.ts:129-154)', () => {
  const fields = [PageNumber.CURRENT, PageNumber.TOTAL_PAGES, PageNumber.TOTAL_PAGES_IN_SECTION];
  assert.deepEqual(body([new Paragraph({ children: [new TextRun({ children: fields })] })])[0].inlines,
    ['page', 'numPages', 'sectionPages'].map(field => ({ kind: 'field', field })));
  refused(() => new TextRun({ children: ['Page ', 'SECTION'] }), 'UNSUPPORTED_OPTION', 'children[1]');
  // as `text` they are plain text upstream too (run.ts:247)
  assert.deepEqual(body([new Paragraph({ children: [new TextRun({ text: 'CURRENT' })] })])[0].inlines, [{ kind: 'run', text: 'CURRENT' }]);
  assert.equal(body([new Paragraph({ children: [new TextRun({ children: ['CURRENT_SECTION'] })] })])[0].inlines[0].text, 'CURRENT_SECTION');
});

test('m1/n1: spacing before and after are unsigned; the sign is read before rounding', () => {
  refused(() => new Paragraph({ spacing: { before: -20 } }), 'INVALID_VALUE', 'spacing.before');
  refused(() => new Paragraph({ spacing: { after: '-1pt' } }), 'INVALID_VALUE', 'spacing.after');
  const margin = m => new Document({ sections: [{ properties: { page: { margin: m } }, children: [] }] });
  refused(() => margin({ left: '-0.01pt' }), 'INVALID_VALUE', 'sections[0].properties.page.margin.left');
  refused(() => new Paragraph({ indent: { hanging: '-0.01pt' } }), 'INVALID_VALUE', 'indent.hanging');
  assert.equal(plan(margin({ top: '-0.01pt' })).sections[0].page.margin.top, 0); // signed: rounds to 0
});

test('m2: toPlan returns a deep copy', () => {
  const d = one([new Paragraph({ children: [new TextRun({ text: 'x', bold: true })] })]);
  const p = toPlan(d, created);
  p.sections[0].page.w = 1;
  p.sections[0].page.margin.top = 1;
  p.sections[0].blocks[0].inlines[0].text = 'changed';
  p.sections[0].blocks[0].inlines[0].rPr.b = false;
  p.props.creator = 'changed';
  const q = plan(d);
  assert.equal(q.sections[0].page.w, 11906);
  assert.equal(q.sections[0].page.margin.top, 1440);
  assert.deepEqual(q.sections[0].blocks[0].inlines, [{ kind: 'run', text: 'x', rPr: { b: true, bCs: true } }]);
  assert.equal(q.props.creator, 'Un-named');
});

test('m4: values upstream accepts through JS coercion are accepted', () => {
  assert.deepEqual(plan(one([], { creator: null, lastModifiedBy: null, title: null })).props, { creator: 'Un-named', lastModifiedBy: 'Un-named' });
  const inl = o => body([new Paragraph({ children: [new TextRun(o)] })])[0].inlines;
  assert.equal(breaksOf(inl({ text: 'x', break: true })), 1); // run.ts:200-204 `i < true`
  assert.equal(breaksOf(inl({ text: 'x', break: '2' })), 2);
  assert.equal(breaksOf(inl({ text: 'x', break: 1.5 })), 2);
  refused(() => new TextRun({ text: 'x', break: 'many' }), 'INVALID_VALUE', 'break');
  refused(() => new TextRun({ text: 'x', break: {} }), 'INVALID_VALUE', 'break');
  assert.deepEqual(inl({ text: 'x', underline: true })[0].rPr, { u: 'single' });
  const page = size => plan(new Document({ sections: [{ properties: { page: { size } }, children: [] }] })).sections[0].page;
  assert.deepEqual([page({ orientation: null }).orient, page({ orientation: null }).w], ['portrait', 11906]);
  // still refused (known differences): upstream writes a val-less `w:b` for null
  refused(() => new TextRun({ text: 'x', bold: null }), 'INVALID_VALUE', 'bold');
});

test('numbering.ts:404-447 and properties.ts:592-617 group instances and restarts per reference', () => {
  const levels = [{ level: 0, start: 3.8 }, { level: 2, format: ENUMS.LevelFormat.UPPER_ROMAN, text: '%3.' }];
  const numbering = { config: ['a', 'b'].map(reference => ({ reference, levels })) };
  const numbered = opts => new Paragraph({ numbering: { reference: 'a', level: 2, ...opts } });
  const restart = numbered({ restart: true });
  for (const [children, ids] of [
    [[numbered(), numbered({ instance: 0 })], [0, 0]],
    [[numbered(), numbered({ instance: 1, restart: true }), numbered()], [0, 1, 0]],
    [[numbered({ instance: 1 }), numbered({ instance: 1, restart: true }), numbered()], [0, 0, 1]],
    [[restart, numbered(), numbered({ instance: 0 }), numbered()], [0, 0, 1, 0]],
    [[numbered(), restart, numbered({ reference: 'b' }), numbered(), numbered({ restart: true }), restart], [0, 1, 2, 1, 3, 1]],
  ]) {
    const p = plan(one(children, { numbering }));
    assert.deepEqual(p.sections[0].blocks.map(b => b.pPr.numbering.num), ids);
    assert.equal(p.nums.length, new Set(ids).size);
    for (const n of p.nums) assert.deepEqual(n.startOverrides, [[0, 3], [2, 1]]);
    assert.deepEqual(p.abstractNums[0].levels[1], { ilvl: 2, fmt: 'upperRoman', text: '%3.', start: 1, jc: 'left' });
  }
});

test('bullet and numbering styles, level formatting, and constructor errors', () => {
  assert.equal(plan(one([])).nums, undefined);
  const bullet = new Paragraph({ bullet: { level: 8 } });
  const n = { reference: 'x', level: 0 };
  const style = { paragraph: { indent: { left: '1in' } }, run: { bold: true, size: '12pt' } };
  const config = [{ reference: 'x', levels: [{ level: 0, style, alignment: AlignmentType.END }] }];
  const p = plan(one([bullet, new Paragraph({ numbering: n }), new Paragraph({ numbering: { ...n, custom: true } }),
    new Paragraph({ numbering: n, heading: 'Heading1' }), new Paragraph({ bullet: { level: 1 }, style: 'Normal' })], { numbering: { config } }));
  assert.deepEqual(p.sections[0].blocks.map(b => b.style), ['ListParagraph', 'ListParagraph', undefined, 'Heading1', 'Normal']);
  assert.deepEqual(p.nums[0], { abstract: 0, startOverrides: [[0, 1]] });
  assert.equal(p.abstractNums[0].levels.map(l => l.text).join(''), '●○■●○■●●●');
  assert.deepEqual(p.abstractNums[1].levels[0], { ilvl: 0, start: 1, text: '', fmt: 'decimal', jc: 'right',
    pPr: { ind: { left: 1440 } }, rPr: { b: true, bCs: true, sz: 24, szCs: 24 } }); // du4: RunProperties also writes bCs and szCs (level.ts:442)
  refused(() => one([new Paragraph({ numbering: n })]), 'UNKNOWN_NUMBERING', 'sections[0].children[0].numbering.reference');
  refused(() => one([], { numbering: { config: config.concat(config) } }), 'INVALID_VALUE', 'numbering.config[1].reference');
  refused(() => new Paragraph({ bullet: { level: 9 } }), 'INVALID_VALUE', 'bullet.level');
  refused(() => new Paragraph({ numbering: { ...n, levels: [] } }), 'UNSUPPORTED_OPTION', 'numbering.levels');
  const withLevel = l => one([], { numbering: { config: [{ reference: 'r', levels: [{ level: 0, ...l }] }] } });
  refused(() => withLevel({ format: 'custom' }), 'UNSUPPORTED_OPTION', 'numbering.config[0].levels[0].format');
  refused(() => withLevel({ style: { run: { font: { extra: 1 } } } }), 'UNSUPPORTED_OPTION', 'numbering.config[0].levels[0].style.run.font.extra');
});

test('numbering config validates levels and keeps an unused definition abstract', () => {
  const config = levels => one([], { numbering: { config: [{ reference: 'r', levels }] } });
  assert.deepEqual(plan(config([{ level: 0 }])).nums, []);
  refused(() => config([{ level: 0 }, { level: 0 }]), 'INVALID_VALUE', 'numbering.config[0].levels[1].level');
  refused(() => config([{ level: 0, start: -1 }]), 'INVALID_VALUE', 'numbering.config[0].levels[0].start');
  refused(() => config([]), 'INVALID_VALUE', 'numbering.config[0].levels');
  for (const option of ['custom', 'restart', 'instance']) {
    refused(() => new Paragraph({ numbering: { reference: 'x', level: 0, [option]: 'a' } }), 'INVALID_VALUE', 'numbering.' + option);
  }
  refused(() => one([new Paragraph({ numbering: { reference: 'r', level: 1 } })],
    { numbering: { config: [{ reference: 'r', levels: [{ level: 0 }] }] } }), 'INVALID_VALUE', 'sections[0].children[0].numbering.level');
});

test('level.ts:220-232 maps every AlignmentType to a marker alignment', () => {
  for (const [name, alignment] of Object.entries(AlignmentType)) {
    const config = [{ reference: 'r', levels: [{ level: 0, alignment }] }];
    const expected = name === 'CENTER' ? 'center' : ['END', 'RIGHT'].includes(name) ? 'right' : 'left';
    assert.equal(plan(one([], { numbering: { config } })).abstractNums[0].levels[0].jc, expected, name);
  }
});

// m1 (PR #913): upstream always has the built-in definition (numbering.ts:235-356), used or not.
test('an explicit default-bullet-numbering reference works without any bullet paragraph', () => {
  const p = plan(one([new Paragraph({ numbering: { reference: 'default-bullet-numbering', level: 3 } })]));
  assert.equal(p.abstractNums[0].ref, 'default-bullet-numbering');
  assert.deepEqual(p.sections[0].blocks[0].pPr.numbering, { num: 0, ilvl: 3 });
  assert.deepEqual(p.nums, [{ abstract: 0, startOverrides: [[0, 1]] }]);
});

// n1 (PR #913): a `bullet` paragraph always takes the built-in instance 0 (properties.ts:438-451), even after
// an explicit reference to the built-in list restarted.
test('bullet ignores a restarted instance of the built-in reference', () => {
  const ref = { reference: 'default-bullet-numbering', level: 0 };
  const p = plan(one([new Paragraph({ numbering: { ...ref, restart: true } }), new Paragraph({ bullet: { level: 0 } })]));
  assert.deepEqual(p.sections[0].blocks.map(b => b.pPr.numbering.num), [1, 0]);
});

// m2 (PR #913): shapes upstream accepts that the plan cannot carry are refused as UNSUPPORTED_OPTION.
test('numbering: false and an inline definition are UNSUPPORTED_OPTION', () => {
  refused(() => new Paragraph({ numbering: false }), 'UNSUPPORTED_OPTION', 'numbering');
  refused(() => new Paragraph({ numbering: { reference: { levels: [] }, level: 0 } }), 'UNSUPPORTED_OPTION', 'numbering.reference');
  refused(() => new Paragraph({ numbering: { reference: 1, level: 0 } }), 'INVALID_VALUE', 'numbering.reference');
});

// du5 x du6 (PR #913): paragraph styles derive their options from Paragraph; a list option there would be dropped.
test('numbering and bullet are refused in paragraph styles, not dropped', () => {
  for (const key of ['numbering', 'bullet']) {
    const value = key === 'bullet' ? { level: 0 } : { reference: 'x', level: 0 };
    refused(() => one([], { styles: { paragraphStyles: [{ id: 'P', paragraph: { [key]: value } }] } }), 'UNSUPPORTED_OPTION', 'styles.paragraphStyles[0].paragraph.' + key);
    refused(() => one([], { styles: { default: { heading1: { paragraph: { [key]: value } } } } }), 'UNSUPPORTED_OPTION', 'styles.default.heading1.paragraph.' + key);
    refused(() => one([], { styles: { default: { document: { paragraph: { [key]: value } } } } }), 'UNSUPPORTED_OPTION', 'styles.default.document.paragraph.' + key);
  }
});

test('level.ts:441-442 drops highlight only from the marker', () => {
  const run = { bold: true, highlight: 'yellow' };
  const config = [{ reference: 'r', levels: [{ level: 0, style: { run } }] }];
  const p = plan(one([new Paragraph({ children: [new TextRun({ ...run, text: 'x' })] })], { numbering: { config } }));
  assert.deepEqual(p.abstractNums[0].levels[0].rPr, { b: true, bCs: true });
  assert.equal(p.sections[0].blocks[0].inlines[0].rPr.highlight, 'yellow');
});

// ---- du10: links, bookmarks, PAGEREF and SEQ

test('hyperlinks, bookmarks and fields become plan inlines (links/hyperlink.ts:191-240, bookmark.ts:60-72, pageref.ts:70-82, sequential-identifier.ts:52-58)', () => {
  const [p] = body([new Paragraph({
    children: [
      new Bookmark({ id: 'top', children: [new TextRun('a'), new Bookmark({ id: 'in', children: [new TextRun({ text: 'b', break: 2 })] })] }),
      new ExternalHyperlink({ link: 'https://example.com/#x', children: [new TextRun({ text: 'site', bold: true })] }),
      new InternalHyperlink({ anchor: 'in', children: [new TextRun('go')] }),
      new PageReference('top', { hyperlink: true }),
      new PageReference('in'),
      new SequentialIdentifier('Figure'),
    ],
  })]);
  assert.deepEqual(p.inlines, [
    { kind: 'bookmark', name: 'top', inlines: [
      { kind: 'run', text: 'a' },
      { kind: 'bookmark', name: 'in', inlines: [{ kind: 'run', text: '\n\nb' }] },
    ] },
    { kind: 'hyperlink', url: 'https://example.com/#x', inlines: [{ kind: 'run', text: 'site', rPr: { b: true, bCs: true } }] },
    { kind: 'hyperlink', anchor: 'in', inlines: [{ kind: 'run', text: 'go' }] },
    { kind: 'field', field: 'pageRef', bookmark: 'top', hyperlink: true },
    { kind: 'field', field: 'pageRef', bookmark: 'in' },
    { kind: 'field', field: 'seq', identifier: 'Figure' },
  ]);
});

test('link option rules: unknown options, wrong types and shapes ooxml-docx cannot write are refused', () => {
  const run = () => new TextRun('x');
  refused(() => new ExternalHyperlink({ link: 'https://a.b', children: [run()], tooltip: 't' }), 'UNSUPPORTED_OPTION', 'tooltip');
  refused(() => new InternalHyperlink({ anchor: 'a', children: [run()], tooltip: 't' }), 'UNSUPPORTED_OPTION', 'tooltip');
  refused(() => new ExternalHyperlink({ link: 5, children: [run()] }), 'INVALID_VALUE', 'link');
  refused(() => new ExternalHyperlink({ link: '', children: [run()] }), 'INVALID_VALUE', 'link');
  refused(() => new InternalHyperlink({ children: [run()] }), 'INVALID_VALUE', 'anchor');
  refused(() => new ExternalHyperlink({ link: 'https://a.b' }), 'INVALID_VALUE', 'children');
  // one run only
  refused(() => new ExternalHyperlink({ link: 'https://a.b', children: [run(), run()] }), 'UNSUPPORTED_OPTION', 'children');
  refused(() => new ExternalHyperlink({ link: 'https://a.b', children: [] }), 'UNSUPPORTED_OPTION', 'children');
  refused(() => new ExternalHyperlink({ link: 'https://a.b', children: [new TextRun({ text: 'x', break: 1 })] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new ExternalHyperlink({ link: 'https://a.b', children: [new PageBreak()] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new ExternalHyperlink({ link: 'https://a.b', children: [new Bookmark({ id: 'b', children: [run()] })] }), 'UNSUPPORTED_OPTION', 'children[0]');
  // m5: a bookmark around a link is refused here (Rust would say UnsupportedContext)
  refused(() => new Bookmark({ id: 'b', children: [new ExternalHyperlink({ link: 'https://a.b', children: [run()] })] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new Bookmark({ id: 'b', children: [new Bookmark({ id: 'c', children: [new InternalHyperlink({ anchor: 'a', children: [run()] })] })] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new Bookmark({ id: '', children: [run()] }), 'INVALID_VALUE', 'id');
  refused(() => new Bookmark({ id: 'b' }), 'INVALID_VALUE', 'children');
  refused(() => new Bookmark({ id: 'b', children: [{}] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new Bookmark({ id: 'b', children: [], name: 'x' }), 'UNSUPPORTED_OPTION', 'name');
  refused(() => new PageReference('b', { useRelativePosition: true }), 'UNSUPPORTED_OPTION', 'useRelativePosition');
  refused(() => new PageReference('b', { hyperlink: 1 }), 'INVALID_VALUE', 'hyperlink');
  refused(() => new PageReference(5), 'INVALID_VALUE', 'bookmarkId');
  refused(() => new SequentialIdentifier(''), 'INVALID_VALUE', 'identifier');
  refused(() => new SequentialIdentifier(), 'INVALID_VALUE', 'identifier');
  assert.doesNotThrow(() => new PageReference('b', { hyperlink: false }));
});

test('a break inside a bookmark counts toward the document total and expands at depth', () => {
  const nest = (n, inner) => { let c = inner; for (let i = 0; i < n; i++) c = new Bookmark({ id: 'b' + i, children: [c] }); return c; };
  const six = Array.from({ length: 6 }, () => nest(1, new TextRun({ text: 'a', break: 100_000 })));
  refused(() => body([new Paragraph({ children: six })]), 'INVALID_VALUE', 'break');
  assert.equal(body([new Paragraph({ children: [nest(3, new TextRun({ text: 'a', break: 2 }))] })])[0].inlines[0].inlines[0].inlines[0].inlines.length, 1);
  assert.equal(breaksOf(body([new Paragraph({ children: [nest(3, new TextRun({ text: 'a', break: 2 }))] })])[0].inlines[0].inlines[0].inlines[0].inlines), 2);
});

test('features.updateFields: only updateFields, boolean, and only true reaches the plan (file.ts:279)', () => {
  const p = f => plan(new Document({ sections: [{ children: [] }], ...(f === undefined ? {} : { features: f }) }));
  assert.deepEqual(p({ updateFields: true }).settings, { updateFields: true });
  assert.equal(p({ updateFields: false }).settings, undefined); // known difference: upstream writes val=false
  assert.equal(p({}).settings, undefined);
  assert.equal(p().settings, undefined);
  refused(() => new Document({ sections: [{ children: [] }], features: { trackRevisions: true } }), 'UNSUPPORTED_OPTION', 'features.trackRevisions');
  refused(() => new Document({ sections: [{ children: [] }], features: { updateFields: 1 } }), 'INVALID_VALUE', 'features.updateFields');
  refused(() => new Document({ sections: [{ children: [] }], features: null }), 'INVALID_VALUE', 'features');
});

// ---- du4 (ADR-0038 M1 unit 4): run and paragraph formats. Upstream lines are for ~/ref/docx-9.21.0/src/file.
const rPr = o => body([new Paragraph({ children: [new TextRun({ text: 'x', ...o })] })])[0].inlines[0].rPr;
const pPr = o => body([new Paragraph(o)])[0].pPr;

test('du4 run: caps, smallCaps, doubleStrike (run/properties.ts:341-355)', () => {
  assert.deepEqual(rPr({ allCaps: true }), { caps: true });
  assert.deepEqual(rPr({ smallCaps: false }), { smallCaps: false });
  assert.deepEqual(rPr({ doubleStrike: true }), { dstrike: true });
  assert.deepEqual(rPr({ allCaps: true, smallCaps: true }), { smallCaps: true }); // mutually exclusive: smallCaps wins (:341-345)
  assert.deepEqual(rPr({ allCaps: true, smallCaps: false }), { smallCaps: false });
  for (const k of ['allCaps', 'smallCaps', 'doubleStrike']) refused(() => new TextRun({ text: 'x', [k]: 1 }), 'INVALID_VALUE', k);
  refused(() => new TextRun({ text: 'x', allCaps: true, smallCaps: 'y' }), 'INVALID_VALUE', 'smallCaps');
});

test('du4 run: characterSpacing and kern are truthy options (properties.ts:379-387; formatting.ts:35-44)', () => {
  assert.deepEqual(rPr({ characterSpacing: 20 }), { spacing: 20 });
  assert.deepEqual(rPr({ characterSpacing: -20.9 }), { spacing: -21 }); // floor
  assert.deepEqual(rPr({ characterSpacing: '1pt' }), { spacing: 20 });
  assert.equal(rPr({ characterSpacing: 0 }), undefined);
  assert.deepEqual(rPr({ kern: 16 }), { kern: 16 });
  assert.deepEqual(rPr({ kern: '8pt' }), { kern: 16 });
  assert.equal(rPr({ kern: 0 }), undefined);
  refused(() => new TextRun({ text: 'x', kern: 0.5 }), 'INVALID_VALUE', 'kern'); // floors to 0: the plan range is 1..=3276
  refused(() => new TextRun({ text: 'x', language: { value: 'en_US' } }), 'INVALID_VALUE', 'language.value');
  refused(() => new TextRun({ text: 'x', kern: -1 }), 'INVALID_VALUE', 'kern');
  refused(() => new TextRun({ text: 'x', kern: '-1pt' }), 'INVALID_VALUE', 'kern');
  refused(() => new TextRun({ text: 'x', characterSpacing: 'wide' }), 'INVALID_VALUE', 'characterSpacing');
  refused(() => new TextRun({ text: 'x', characterSpacing: Infinity }), 'INVALID_VALUE', 'characterSpacing');
});

test('du4 run: sizeComplexScript (properties.ts:395-399)', () => {
  assert.deepEqual(rPr({ size: 24 }), { sz: 24, szCs: 24 });
  assert.deepEqual(rPr({ size: 24, sizeComplexScript: true }), { sz: 24, szCs: 24 });
  assert.deepEqual(rPr({ size: 24, sizeComplexScript: false }), { sz: 24 });
  assert.deepEqual(rPr({ size: 24, sizeComplexScript: 30 }), { sz: 24, szCs: 30 });
  assert.deepEqual(rPr({ size: 24, sizeComplexScript: '10pt' }), { sz: 24, szCs: 20 });
  assert.deepEqual(rPr({ sizeComplexScript: 30 }), { szCs: 30 });
  assert.equal(rPr({ sizeComplexScript: true }), undefined);
  refused(() => new TextRun({ text: 'x', sizeComplexScript: -1 }), 'INVALID_VALUE', 'sizeComplexScript');
  refused(() => new TextRun({ text: 'x', sizeComplexScript: 'big' }), 'INVALID_VALUE', 'sizeComplexScript');
});

test('du4 run: superScript, subScript (properties.ts:439-445)', () => {
  assert.deepEqual(rPr({ superScript: true }), { vertAlign: 'superscript' });
  assert.deepEqual(rPr({ subScript: true }), { vertAlign: 'subscript' });
  assert.equal(rPr({ superScript: false, subScript: false }), undefined); // truthy: false writes nothing
  assert.deepEqual(rPr({ superScript: false, subScript: true }), { vertAlign: 'subscript' });
  refused(() => new TextRun({ text: 'x', superScript: true, subScript: true }), 'UNSUPPORTED_OPTION', 'superScript');
  refused(() => new TextRun({ text: 'x', subScript: 'y' }), 'INVALID_VALUE', 'subScript');
});

test('du4 run: language, border, shading (properties.ts:419-437; border.ts:27-35; shading.ts:11-24)', () => {
  assert.deepEqual(rPr({ language: { value: 'en-US', eastAsia: 'ja-JP', bidirectional: 'ar-SA' } }), { lang: { val: 'en-US', eastAsia: 'ja-JP', bidi: 'ar-SA' } });
  assert.equal(rPr({ language: {} }), undefined); // known difference: upstream writes an empty w:lang
  refused(() => new TextRun({ text: 'x', language: { value: 1 } }), 'INVALID_VALUE', 'language.value');
  refused(() => new TextRun({ text: 'x', language: { id: 'en' } }), 'UNSUPPORTED_OPTION', 'language.id');
  assert.deepEqual(rPr({ border: { style: BorderStyle.DOUBLE, color: '#ff0000', size: 6.9, space: 2 } }), { bdr: { val: 'double', color: 'ff0000', sz: 6, space: 2 } });
  assert.deepEqual(rPr({ border: { style: 'single' } }), { bdr: { val: 'single' } });
  refused(() => new TextRun({ text: 'x', border: {} }), 'INVALID_VALUE', 'border.style');
  refused(() => new TextRun({ text: 'x', border: { style: 'wavy' } }), 'UNSUPPORTED_OPTION', 'border.style');
  refused(() => new TextRun({ text: 'x', border: { style: 'single', size: -1 } }), 'INVALID_VALUE', 'border.size');
  refused(() => new TextRun({ text: 'x', border: { style: 'single', space: '1' } }), 'INVALID_VALUE', 'border.space');
  refused(() => new TextRun({ text: 'x', border: { style: 'single', color: 'red' } }), 'INVALID_VALUE', 'border.color');
  refused(() => new TextRun({ text: 'x', border: { style: 'single', color: { value: 'FF0000', themeColor: 'accent1' } } }), 'UNSUPPORTED_OPTION', 'border.color');
  assert.deepEqual(rPr({ shading: { type: ShadingType.PERCENT_25, fill: 'FFFF00', color: 'auto' } }), { shd: { val: 'pct25', fill: 'FFFF00', color: 'auto' } });
  assert.deepEqual(rPr({ shading: { fill: '00ff00' } }), { shd: { fill: '00ff00' } });
  refused(() => new TextRun({ text: 'x', shading: { type: 'pct7' } }), 'UNSUPPORTED_OPTION', 'shading.type');
  refused(() => new TextRun({ text: 'x', shading: { fill: 'zz' } }), 'INVALID_VALUE', 'shading.fill');
  refused(() => new TextRun({ text: 'x', shading: { fill: { value: 'FFFFFF', themeFill: 'accent1' } } }), 'UNSUPPORTED_OPTION', 'shading.fill');
  refused(() => new TextRun({ text: 'x', emphasisMark: { type: 'dot' } }), 'UNSUPPORTED_OPTION', 'emphasisMark');
});

test('du4 paragraph: widowControl, bidirectional, outlineLevel, alignment under bidirectional (properties.ts:432-433,452-454,526-532)', () => {
  assert.deepEqual(pPr({ widowControl: false, bidirectional: true, outlineLevel: 3 }), { widowControl: false, bidi: true, outlineLvl: 3 });
  assert.deepEqual(pPr({ bidirectional: false }), { bidi: false });
  assert.deepEqual(pPr({ outlineLevel: 0 }), { outlineLvl: 0 });
  assert.deepEqual(pPr({ bidirectional: true, alignment: 'left' }), { bidi: true, jc: 'right' });
  assert.deepEqual(pPr({ bidirectional: true, alignment: 'right' }), { bidi: true, jc: 'left' });
  assert.deepEqual(pPr({ bidirectional: true, alignment: 'center' }), { bidi: true, jc: 'center' });
  assert.deepEqual(pPr({ bidirectional: false, alignment: 'left' }), { bidi: false, jc: 'left' });
  refused(() => new Paragraph({ widowControl: 1 }), 'INVALID_VALUE', 'widowControl');
  refused(() => new Paragraph({ bidirectional: 'y' }), 'INVALID_VALUE', 'bidirectional');
  refused(() => new Paragraph({ outlineLevel: 1.5 }), 'INVALID_VALUE', 'outlineLevel');
  refused(() => new Paragraph({ outlineLevel: '1' }), 'INVALID_VALUE', 'outlineLevel');
});

test('du4 paragraph: border, thematicBreak, shading (properties.ts:467-475; border.ts:62-118)', () => {
  const b = { style: BorderStyle.SINGLE, size: 4, color: 'ff0000' };
  assert.deepEqual(pPr({ border: { top: b, bottom: { style: 'dotted' }, left: b, right: b, between: b } }).pBdr, {
    top: { val: 'single', sz: 4, color: 'ff0000' }, left: { val: 'single', sz: 4, color: 'ff0000' }, bottom: { val: 'dotted' },
    right: { val: 'single', sz: 4, color: 'ff0000' }, between: { val: 'single', sz: 4, color: 'ff0000' },
  });
  assert.equal(pPr({ border: {} }), undefined); // IgnoreIfEmptyXmlComponent
  const rule = { val: 'single', sz: 6, space: 1, color: 'auto' };
  assert.deepEqual(pPr({ thematicBreak: true }), { pBdr: { bottom: rule } });
  assert.deepEqual(pPr({ thematicBreak: true, border: { top: b, bottom: { style: 'double' } } }).pBdr.bottom, rule); // the line gives way to `bottom`
  assert.deepEqual(pPr({ thematicBreak: true, border: { top: b } }).pBdr.top, { val: 'single', sz: 4, color: 'ff0000' });
  assert.equal(pPr({ thematicBreak: false }), undefined);
  assert.deepEqual(pPr({ shading: { type: 'solid', fill: 'cccccc' } }), { shd: { val: 'solid', fill: 'cccccc' } });
  refused(() => new Paragraph({ border: { diagonal: b } }), 'UNSUPPORTED_OPTION', 'border.diagonal');
  refused(() => new Paragraph({ border: { top: {} } }), 'INVALID_VALUE', 'border.top.style');
  refused(() => new Paragraph({ border: { top: { style: 'single', size: 'a' } } }), 'INVALID_VALUE', 'border.top.size');
  refused(() => new Paragraph({ border: { top: { style: 'single', extra: 1 } } }), 'UNSUPPORTED_OPTION', 'border.top.extra');
  refused(() => new Paragraph({ thematicBreak: 1 }), 'INVALID_VALUE', 'thematicBreak');
  refused(() => new Paragraph({ shading: { type: 'nope' } }), 'UNSUPPORTED_OPTION', 'shading.type');
  refused(() => new Paragraph({ shading: { fill: 5 } }), 'INVALID_VALUE', 'shading.fill');
});

test('du4 paragraph: tabStops, leftTabStop, rightTabStop (properties.ts:480-496; tab-stop.ts:35-92)', () => {
  assert.deepEqual(pPr({ tabStops: [{ type: TabStopType.CENTER, position: 2000 }, { type: TabStopType.RIGHT, position: TabStopPosition.MAX, leader: LeaderType.DOT }] }).tabs,
    [{ val: 'center', pos: 2000 }, { val: 'right', pos: 9026, leader: 'dot' }]);
  assert.deepEqual(pPr({ leftTabStop: 100, rightTabStop: 200, tabStops: [{ type: 'bar', position: '1in' }] }).tabs,
    [{ val: 'right', pos: 200 }, { val: 'bar', pos: 1440 }, { val: 'left', pos: 100 }]); // right, tabStops, left
  assert.deepEqual(pPr({ tabStops: [{ type: 'clear', position: -5.5 }] }).tabs, [{ val: 'clear', pos: -6 }]);
  assert.equal(pPr({ tabStops: [] }), undefined);
  assert.equal(TabStopPosition.MAX, 9026);
  for (const [k, v] of Object.entries({ LEFT: 'left', RIGHT: 'right', CENTER: 'center', BAR: 'bar', CLEAR: 'clear', DECIMAL: 'decimal', END: 'end', NUM: 'num', START: 'start' })) assert.equal(TabStopType[k], v);
  for (const [k, v] of Object.entries({ DOT: 'dot', HYPHEN: 'hyphen', MIDDLE_DOT: 'middleDot', NONE: 'none', UNDERSCORE: 'underscore' })) assert.equal(LeaderType[k], v);
  refused(() => new Paragraph({ tabStops: {} }), 'INVALID_VALUE', 'tabStops');
  refused(() => new Paragraph({ tabStops: [{ type: 'left' }] }), 'INVALID_VALUE', 'tabStops[0]');
  refused(() => new Paragraph({ tabStops: [{ position: 1 }] }), 'INVALID_VALUE', 'tabStops[0]');
  refused(() => new Paragraph({ tabStops: [{ type: 'middle', position: 1 }] }), 'UNSUPPORTED_OPTION', 'tabStops[0].type');
  refused(() => new Paragraph({ tabStops: [{ type: 'left', position: 1, leader: 'dash' }] }), 'UNSUPPORTED_OPTION', 'tabStops[0].leader');
  refused(() => new Paragraph({ tabStops: [{ type: 'left', position: 'far' }] }), 'INVALID_VALUE', 'tabStops[0].position');
  refused(() => new Paragraph({ tabStops: [{ type: 'left', position: 1, x: 1 }] }), 'UNSUPPORTED_OPTION', 'tabStops[0].x');
  refused(() => new Paragraph({ leftTabStop: 'far' }), 'INVALID_VALUE', 'leftTabStop');
  refused(() => new Paragraph({ rightTabStop: NaN }), 'INVALID_VALUE', 'rightTabStop');
});

test('du4 not in the contract: contextualSpacing and indent start/end are refused, not dropped (open question: ooxml-docx has no API)', () => {
  refused(() => new Paragraph({ contextualSpacing: true }), 'UNSUPPORTED_OPTION', 'contextualSpacing');
  refused(() => new Paragraph({ indent: { start: 1 } }), 'UNSUPPORTED_OPTION', 'indent.start');
  refused(() => new Paragraph({ indent: { end: 1 } }), 'UNSUPPORTED_OPTION', 'indent.end');
});

test('du4 enums carry upstream values', () => {
  assert.equal(Object.keys(BorderStyle).length, 27);
  assert.equal(BorderStyle.THREE_D_EMBOSS, 'threeDEmboss');
  assert.equal(BorderStyle.NIL, 'nil');
  assert.equal(Object.keys(ShadingType).length, 37);
  assert.equal(ShadingType.REVERSE_DIAGONAL_STRIPE, 'reverseDiagStripe');
  assert.equal(ShadingType.PERCENT_5, 'pct5');
  assert.equal(ShadingType.THIN_VERTICAL_STRIPE, 'thinVertStripe');
  assert.throws(() => { BorderStyle.SINGLE = 'x'; }, TypeError);

});

test('styles resolve factory defaults, shallow overrides and final ids before names', () => {
  const styles = {
    default: { heading1: { paragraph: { keepNext: true } }, heading2: { run: { italics: true } },
      heading3: { run: { size: 30 } }, document: { run: { size: '12pt' } } },
    paragraphStyles: [{ id: 'Heading3', name: 'Normal' }, { id: 'Heading3', name: 'Final', run: { bold: true } },
      { id: 'Entry', name: 'toc 2', next: 'Normal', link: 'C', quickFormat: false, paragraph: { indent: { left: '1in' } } }],
    characterStyles: [{ id: 'C', name: 'Glyph', basedOn: 'DefaultParagraphFont', link: 'Entry', run: { color: '#456789' } }],
  };
  const plan = toPlan(one([], { styles }), created);
  validate(plan, schema);
  const { replace, remove, add, docDefaults } = plan.styles;
  assert.deepEqual(docDefaults, { rPr: { sz: 24, szCs: 24 } });
  const byId = Object.fromEntries(replace.map(s => [s.id, s]));
  assert.deepEqual(byId.Heading1.rPr, { sz: 32, szCs: 32, color: '2E74B5' });
  assert.equal(byId.Heading1.pPr.keepNext, true);
  assert.deepEqual(byId.Heading2.rPr, { i: true, iCs: true });
  assert.deepEqual(byId.Heading3, { id: 'Heading3', type: 'paragraph', name: 'Final', rPr: { b: true, bCs: true } });
  assert.equal(byId.TOC3.pPr.ind.left, 480);
  assert.equal(byId.TOC2, undefined);
  assert.deepEqual(remove, ['TOC2']);
  assert.deepEqual(add[0], { type: 'paragraph', id: 'Entry', name: 'toc 2', next: 'Normal', link: 'C',
    quickFormat: false, pPr: { ind: { left: 1440 } } });
  assert.equal(add[1].basedOn, 'DefaultParagraphFont');
  assert.equal(add[1].rPr.color, '456789');
});

test('rule (a) ignores name case; empty name falls back to the id', () => {
  // styles.ts:62-65 styleNameOf lower-cases names, so `TOC 2` removes TOC2 and is written as given.
  const styles = plan(one([], { styles: { paragraphStyles: [{ id: 'Entry', name: 'TOC 2' }] } })).styles;
  assert.deepEqual(styles.remove, ['TOC2']);
  assert.equal(styles.add[0].name, 'TOC 2');
  const add = plan(one([], { styles: { paragraphStyles: [{ id: 'Blank', name: '' }] } })).styles.add;
  assert.equal(add[0].name, 'Blank');
});

test('default ids stay replacements, TOC exceptions are paragraph-only and invalid options have paths', () => {
  const styles = { paragraphStyles: [{ id: 'Normal' }], characterStyles: [{ id: 'DefaultParagraphFont' }] };
  const plan = toPlan(one([], { styles }), created).styles;
  assert.deepEqual(plan.replace.map(s => s.id), ['Normal', 'DefaultParagraphFont']);
  assert.deepEqual(plan.remove, []);
  refused(() => one([], { styles: { characterStyles: [{ id: 'X', name: 'toc 1' }] } }),
    'DUPLICATE_STYLE_NAME', 'styles.characterStyles[0].name');
  refused(() => one([], { styles: { paragraphStyles: [{ id: 'X', name: 'a' }, { id: 'Y', name: 'A' }] } }),
    'DUPLICATE_STYLE_NAME', 'styles.paragraphStyles[1].name');
  refused(() => one([], { styles: { default: { heading1: { run: { font: { hint: 'x' } } } } } }),
    'UNSUPPORTED_OPTION', 'styles.default.heading1.run.font.hint');
  refused(() => one([], { styles: { paragraphStyles: [{ id: 'X', default: true }] } }),
    'UNSUPPORTED_OPTION', 'styles.paragraphStyles[0].default');
});

test('every contracted factory default produces its blank definition with style metadata', () => {
  const defaults = Object.fromEntries(CONTRACTS['styles.default'].map(key => [key, {}]));
  const plan = toPlan(one([], { styles: { default: defaults } }), created);
  validate(plan, schema);
  const byId = Object.fromEntries(plan.styles.replace.map(s => [s.id, s]));
  for (const key of Object.keys(defaults)) {
    if (key !== 'document') assert.ok(byId[key[0].toUpperCase() + key.slice(1)], key);
  }
  assert.deepEqual(byId.Title.rPr, { sz: 56, szCs: 56 });
  assert.deepEqual(byId.Strong.rPr, { b: true, bCs: true });
  assert.deepEqual(byId.Hyperlink.rPr, { color: '0563C1', u: 'single' });
  assert.equal(byId.Caption.pPr.spacing.after, 200);
  assert.equal(byId.Bibliography.uiPriority, 37);
  assert.equal(byId.LineNumber.semiHidden, true);
  for (const note of ['Footnote', 'Endnote']) {
    assert.equal(byId[note + 'TextChar'].link, note + 'Text');
    assert.equal(byId[note + 'Text'].link, note + 'TextChar');
    assert.equal(byId[note + 'Reference'].superscript, true);
  }
});

test('style references omit empty overrides and self basedOn but keep self next', () => {
  const styles = {
    default: { heading1: { basedOn: '', next: '', link: '' } },
    paragraphStyles: ['Normal', 'Custom'].map(id => ({ id, basedOn: id, next: id, link: '' })),
  };
  const { replace, add } = toPlan(one([], { styles }), created).styles;
  const heading = replace.find(s => s.id === 'Heading1');
  for (const key of ['basedOn', 'next', 'link']) assert.ok(!Object.hasOwn(heading, key));
  for (const style of [replace.find(s => s.id === 'Normal'), add[0]]) {
    assert.ok(!Object.hasOwn(style, 'basedOn'));
    assert.ok(!Object.hasOwn(style, 'link'));
    assert.equal(style.next, style.id);
  }
});

test('TOC switches and caches (src/file/table-of-contents/field-instruction.ts:55-103, table-of-contents.ts:75-146)', () => {
  const plan = toc => toPlan(new Document({ sections: [{ children: [toc] }] }), created);
  const block = toc => plan(toc).sections[0].blocks[0];
  assert.deepEqual(block(new TableOfContents()), {
    kind: 'toc', alias: 'Table of Contents', switches: {}, fill: 'fromHeadings', tabLeader: 'dot',
  });
  const switches = {
    captionLabel: 'A', entriesFromBookmark: 'Book', captionLabelIncludingNumbers: 'C',
    sequenceAndPageNumbersSeparator: '-', tcFieldIdentifier: 'F', hyperlink: true,
    tcFieldLevelRange: '1-2', pageNumbersEntryLevelsRange: '2-3', headingStyleRange: '1-4',
    entryAndPageNumberSeparator: '/', seqFieldIdentifierForPrefix: 'S',
    stylesWithLevels: [{ styleName: 'Display Name', level: 2 }],
    useAppliedParagraphOutlineLevel: true, preserveTabInEntries: true, preserveNewLineInEntries: true,
    hideTabAndPageNumbersInWebView: true,
  };
  const entry = { title: 'Cached', level: 2, page: 8, href: 'Bookmark' };
  const toc = new TableOfContents('', { ...switches, stylesWithLevels: [new StyleLevel('Display Name', 2)],
    cachedEntries: [entry], beginDirty: true, tabLeader: LeaderType.HYPHEN });
  validate(plan(toc), schema);
  assert.deepEqual(block(toc), { kind: 'toc', alias: '', switches, fill: 'cached', cachedEntries: [entry],
    beginDirty: true, tabLeader: 'hyphen' });
  const doc = new Document({ sections: [{ children: [new TableOfContents(), toc] }] });
  const loaded = toPlan(doc, created, { sha256: 'a'.repeat(64) });
  assert.deepEqual(loaded.sections[0].blocks.map(b => b.fill), ['empty', 'cached']);
  assert.equal(toPlan(doc, created).sections[0].blocks[0].fill, 'fromHeadings');
  entry.page = 10;
  assert.equal(block(toc).cachedEntries[0].page, 8);
  // m2: an empty cachedEntries is absent (table-of-contents.ts:123)
  assert.equal(block(new TableOfContents('', { cachedEntries: [] })).fill, 'fromHeadings');
  // M1: empty-string switches are dropped, as upstream writes nothing for them
  const dropped = block(new TableOfContents('', { captionLabel: '', headingStyleRange: '', entryAndPageNumberSeparator: '' }));
  assert.deepEqual(dropped.switches, {});
  // m3: values the Packer can never write are refused at construction
  refused(() => new TableOfContents('', { beginDirty: false }), 'UNSUPPORTED_OPTION', 'beginDirty');
  for (const v of [' ', 'a"b', 'a\\b', 'a\nb']) {
    assert.throws(() => new TableOfContents('', { entryAndPageNumberSeparator: v }), { code: 'INVALID_VALUE', option: 'entryAndPageNumberSeparator' });
    assert.throws(() => new StyleLevel(v, 1), { code: 'INVALID_VALUE' });
  }
  // href is read only with hyperlink (upstream); a bad name is refused only then
  const bad = { title: 't', level: 1, href: 'bad name' };
  assert.equal(block(new TableOfContents('', { cachedEntries: [bad] })).cachedEntries[0].href, undefined);
  assert.throws(() => new TableOfContents('', { hyperlink: true, cachedEntries: [bad] }), { code: 'INVALID_VALUE' });
  // #935: Word's _Toc… bookmark names are accepted; other bad names stay refused
  const tocHref = (href) => new TableOfContents('', { hyperlink: true, cachedEntries: [{ title: 't', level: 1, href }] });
  assert.equal(block(tocHref('_Toc001')).cachedEntries[0].href, '_Toc001');
  for (const href of ['1bad', '_bad name', '', 'a'.repeat(41)]) assert.throws(() => tocHref(href), { code: 'INVALID_VALUE' });
  // m4: a non-enumerable own key is not copied away
  const hidden = { styleName: 'S', level: 1 };
  Object.defineProperty(hidden, 'x', { value: 1, enumerable: false });
  assert.throws(() => new TableOfContents('', { stylesWithLevels: [hidden] }), { code: 'UNSUPPORTED_OPTION', option: 'stylesWithLevels[0].x' });
  for (const [input, option] of [
    [{ contentChildren: [] }, 'contentChildren'], [{ cachedEntries: [{ x: 1 }] }, 'cachedEntries[0].x'],
    [{ stylesWithLevels: [{ x: 1 }] }, 'stylesWithLevels[0].x'],
  ]) assert.throws(() => new TableOfContents('', input), { code: 'UNSUPPORTED_OPTION', option });
  for (const input of [{ headingStyleRange: '2-1' }, { cachedEntries: [{ title: '', level: 0 }] },
    { hyperlink: 1 }, { beginDirty: 1 }, { cachedEntries: [{ title: '', level: 1, page: -1 }] }])
    assert.throws(() => new TableOfContents('', input), { code: 'INVALID_VALUE' });
  assert.throws(() => new StyleLevel('a,b', 2), { code: 'INVALID_VALUE' });
});

const cell = (options = {}) => new TableCell({ children: [], ...options });
const row = (...children) => new TableRow({ children });

test('table continuation positions, formatting, grid and nested available width', () => {
  const nested = new Table({ rows: [row(cell(), cell())] });
  const merged = cell({ rowSpan: 3, columnSpan: 2, children: [nested, new Paragraph({ text: 'x', alignment: 'right' })],
    shading: { fill: '#abcdef' }, verticalAlign: 'center', margins: { left: '1pt' },
    borders: { diagonalDown: { style: 'dotted' } } });
  const first = new TableRow({ children: [cell(), merged, cell({ rowSpan: 2 })], height: { value: '1in', rule: 'exact' },
    tableHeader: true, cantSplit: true });
  const t = new Table({ rows: [first, row(cell()), row(cell(), cell())], columnWidths: [100, 200, 400, 300],
    width: { type: 'pct', size: '50%' }, layout: 'fixed', alignment: 'center', indent: { type: 'dxa', size: '1cm' },
    borders: { insideVertical: { style: 'double', space: 2, size: 8, color: '#FF0000' } }, margins: { top: 40 } });
  const [b] = body([t]);
  assert.deepEqual(b.width, { type: 'pct', size: 2500 });
  assert.equal(b.layout, 'fixed');
  assert.equal(b.alignment, 'center');
  assert.equal(b.indent.size, 567);
  assert.equal(b.margins.top.size, 40);
  assert.deepEqual(b.borders.insideVertical, { style: 'double', space: 2, size: 8, color: 'FF0000' });
  assert.equal(b.borders.left.style, 'single');
  assert.deepEqual(b.rows[0].height, { value: 1440, rule: 'exact' });
  assert.ok(b.rows[0].header && b.rows[0].cantSplit);
  assert.deepEqual(b.rows.map(r => r.cells.map(c => c.vMerge)), [
    [undefined, 'restart', 'restart'], [undefined, 'continue', 'continue'], [undefined, 'continue', undefined],
  ]);
  assert.deepEqual(b.rows[0].cells[1].blocks[0].columnWidths, [300, 300]);
  const c = b.rows[2].cells[1];
  assert.equal(c.width.size, 2708);
  assert.equal(c.span, 2);
  assert.equal(c.shading.fill, 'abcdef');
  assert.equal(c.vAlign, 'center');
  assert.equal(c.margins.left.size, 20);
  assert.equal(c.borders.diagonalDown.style, 'dotted');
  assert.deepEqual(c.blocks, [{ kind: 'paragraph', pPr: { jc: 'right' }, inlines: [] }]);
  assert.deepEqual(body([t]), [b]);
});

test('auto, nil, dxa and pct, with horizontal span after single-column constraints', () => {
  for (const type of ['auto', 'nil', 'dxa', 'pct']) {
    const width = { type, size: 80 };
    const [b] = body([new Table({ width, rows: [row(cell({ width }))] })]);
    assert.deepEqual(b.width, b.rows[0].cells[0].width);
    assert.equal(b.width.type, type);
    assert.deepEqual(b.columnWidths, [({ auto: 9026, nil: 9026, dxa: 80, pct: 5777 })[type]]);
  }
  const [b] = body([new Table({ rows: [
    row(cell({ columnSpan: 2, width: { type: 'dxa', size: 1000 } }), cell()),
    row(cell({ width: { type: 'dxa', size: 300 } }), cell(), cell()),
  ] })]);
  assert.deepEqual(b.columnWidths, [300, 700, 8026]);
});

test('unsupported table options refuse at construction', () => {
  refused(() => cell({ shading: { fill: { theme: 'accent1' } } }), 'UNSUPPORTED_OPTION', 'shading.fill');
  refused(() => cell({ shading: { theme: 1 } }), 'UNSUPPORTED_OPTION', 'shading.theme');
  refused(() => cell({ borders: { left: { shadow: true } } }), 'UNSUPPORTED_OPTION', 'borders.left.shadow');
  refused(() => new TableRow({ children: [], height: { extra: 1 } }), 'UNSUPPORTED_OPTION', 'height.extra');
  refused(() => new Table({ rows: [row(cell())], style: 'x' }), 'UNSUPPORTED_OPTION', 'style');
  refused(() => new Table({ rows: [row(cell({ rowSpan: 2 }))] }), 'INVALID_VALUE', 'rows[0].children');
  // Ragged rows are written as given; the grid is the widest row (upstream countGridColumns).
  const [r] = body([new Table({ rows: [row(cell(), cell(), cell()), row(cell()), row(cell(), cell({ columnSpan: 2 }))] })]);
  assert.deepEqual(r.rows.map(x => x.cells.length), [3, 1, 2]);
  // A table with 130,000 rows must not overflow the call stack (no spread of a row-sized array).
  const big = row(cell());
  assert.equal(body([new Table({ rows: Array(130000).fill(big) })])[0].rows.length, 130000);
  // A row wider than explicit columnWidths is still refused.
  refused(() => new Table({ rows: [row(cell(), cell())], columnWidths: [100] }), 'INVALID_VALUE', 'rows[0].children');
});

test('reused table records count once per occurrence before expansion', () => {
  const wrap = children => new Table({ rows: [row(cell({ children }))] });
  const leaf = wrap([]);
  const pair = wrap([leaf, leaf]);
  assert.equal(body([pair])[0].rows[0].cells[0].blocks.length, 2);
  let t = leaf;
  for (let i = 0; i < 5; i++) t = wrap(Array(64).fill(t));
  refused(() => toPlan(one([t]), created), 'INVALID_VALUE', 'sections[0].children');
  const p = new Paragraph({ children: [new TextRun({ break: 100_000 })] });
  const repeated = wrap([p, p]);
  refused(() => toPlan(one([repeated, repeated, repeated]), created), 'INVALID_VALUE', 'break');
});

test('Table bounds reused rows and vertical continuations before copying the oversized row', () => {
  const width = 4096;
  const limit = Math.floor(16 * 1024 * 1024 / (width * 23));
  const repeated = row(...Array(width).fill(cell()));
  const rows = Array(limit + 1).fill(repeated);
  const path = 'rows[' + limit + '].children';
  refused(() => new Table({ rows }), 'INVALID_VALUE', path);
  rows.fill(row());
  rows[0] = row(...Array(width).fill(cell({ rowSpan: rows.length })));
  refused(() => new Table({ rows }), 'INVALID_VALUE', path);
});

test('refusal values do not expose records of an earlier document', () => {
  const para1 = new Paragraph('keep');
  const r = row(cell({ children: [para1] }));
  const d = one([new Table({ rows: [r] })]);
  const before = JSON.stringify(toPlan(d, created));
  for (const make of [() => new Table({ rows: [row(cell({ children: [para1] }), cell())], columnWidths: [1] }), () => new Table({ rows: [row(cell({ rowSpan: 3 }))] })]) {
    try { make(); assert.fail('accepted'); } catch (e) {
      assert.ok(e instanceof DocxJSCompatError);
      if (Array.isArray(e.value)) e.value.length = 0;
      if (e.value?.[0]?.blocks) e.value[0].blocks.length = 0;
    }
  }
  assert.equal(JSON.stringify(toPlan(d, created)), before);
});

test('m1: a percentage sizes the grid as upstream resolvePreferredWidth does, not its fiftieths', () => {
  // src/file/table/column-widths.ts:57-64: (size / 100) * reference, rounded once at the end
  const pct = size => cell({ width: { type: 'pct', size } });
  const [a] = body([new Table({ rows: [row(pct('33.33%'), cell())] })]);
  assert.deepEqual(a.columnWidths, [3008, 6018]);
  assert.deepEqual(a.rows[0].cells[0].width, { type: 'pct', size: 1667 });
  const [b] = body([new Table({ width: { type: 'dxa', size: 10000 }, rows: [row(pct('0.009%'), cell())] })]);
  assert.deepEqual(b.columnWidths, [1, 9999]);
  assert.deepEqual(b.rows[0].cells[0].width, { type: 'pct', size: 0 });
});

test('m2: tables nested beyond the decoder depth are refused, never a RangeError', () => {
  let t = new Table({ rows: [row(cell())] });
  for (let i = 1; i < 16; i++) t = new Table({ rows: [row(cell({ children: [t] }))] });
  assert.equal(body([t]).length, 1);
  refused(() => new Table({ rows: [row(cell({ children: [t] }))] }), 'INVALID_VALUE', 'rows');
  for (let i = 0; i < 2000; i++) {
    try { t = new Table({ rows: [row(cell({ children: [t] }))] }); } catch (e) {
      assert.ok(e instanceof DocxJSCompatError && e.code === 'INVALID_VALUE');
      return;
    }
  }
  assert.fail('accepted 2000 levels');
});

test('m4: the first single-column width of a column wins, and each cell keeps its own blocks', () => {
  const dxa = size => cell({ width: { type: 'dxa', size } });
  const [b] = body([new Table({ rows: [row(dxa(100), dxa(500)), row(dxa(900), cell())] })]);
  assert.deepEqual(b.columnWidths, [100, 500]);
  const [c] = body([new Table({ rows: [row(cell({ children: [new Paragraph('a'), new Paragraph('b')] }), cell({ children: [new Paragraph('c')] }))] })]);
  assert.deepEqual(c.rows[0].cells.map(x => x.blocks.length), [2, 1]);
});

test('M1: list numbering reaches paragraphs in cells without changing shared records', () => {
  const numbering = { config: [{ reference: 'n', levels: [{ level: 0, format: 'decimal', text: '%1.' }] }] };
  const item = new Paragraph({ text: 'i', numbering: { reference: 'n', level: 0 } });
  const t = new Table({ rows: [row(cell({ children: [item, new Paragraph({ text: 'b', bullet: { level: 0 } })] }))] });
  const d = new Document({ numbering, sections: [{ children: [item, t, t] }] });
  const p = plan(d);
  const numbered = p.sections[0].blocks.flatMap(b => b.kind === 'table' ? b.rows[0].cells[0].blocks : [b]).map(x => x.pPr?.numbering);
  assert.deepEqual(numbered, [{ num: 1, ilvl: 0 }, { num: 1, ilvl: 0 }, { num: 0, ilvl: 0 }, { num: 1, ilvl: 0 }, { num: 0, ilvl: 0 }]);
  assert.equal(p.nums.length, 2);
  // the cell's own record still holds the request, so another document resolves it on its own
  const other = plan(new Document({ numbering, sections: [{ children: [t] }] }));
  assert.deepEqual(other.sections[0].blocks[0].rows[0].cells[0].blocks.map(x => x.pPr?.numbering), [{ num: 1, ilvl: 0 }, { num: 0, ilvl: 0 }]);
  assert.deepEqual(plan(d), p);
});

test('du7 M1: a body of 200000 paragraphs is built (no argument spreading)', () => {
  const p = new Paragraph('x');
  assert.equal(one(Array(200000).fill(p)) instanceof Document, true);
});

test('du7 m2: numbering reference names are not counted as plan bytes inside tables', () => {
  const reference = 'r'.repeat(200000);
  const config = [{ reference, levels: [{ level: 0, format: 'decimal', text: '%1.' }] }];
  const t = new Table({ rows: [row(cell({ children: [new Paragraph({ text: 'a', numbering: { reference, level: 0 } })] }))] });
  assert.equal(plan(one(Array(200).fill(t), { numbering: { config } })).sections[0].blocks.length, 200);
});

test('du7 m3: numbering errors inside cells point at the index in the input', () => {
  const bad = new Paragraph({ text: 'a', numbering: { reference: 'nope', level: 0 } });
  const t = new Table({ rows: [row(cell({ rowSpan: 2 }), cell()), row(cell({ children: [bad] }))] });
  refused(() => one([t]), 'UNKNOWN_NUMBERING', 'sections[0].children[0].rows[1].children[0].children[0].numbering.reference');
});

test('sections, stories, columns and page numbering', () => {
  const make = properties => new Document({ evenAndOddHeaderAndFooters: false, sections: [{ children: [] }, {
    properties, children: [], headers: { first: new Header() }, footers: { even: new Footer() },
  }] });
  const p = plan(make({ column: { space: '1pt', separate: true, equalWidth: false,
    children: [new Column({ width: '1in', space: 0 }), new Column({ width: 2000 })] },
    page: { pageNumbers: { start: 0.9, formatType: NumberFormat.LOWER_ROMAN } } }));
  assert.deepEqual(p.settings, { evenAndOddHeaders: false });
  assert.deepEqual(p.sections[1].headers, { first: { blocks: [] } });
  assert.deepEqual(p.sections[1].footers, { even: { blocks: [] } });
  assert.deepEqual(p.sections[1].pageNumbers, { start: 0, fmt: 'lowerRoman' });
  assert.deepEqual(p.sections[1].columns, { count: 2, space: 20, separate: true, equalWidth: false,
    children: [{ width: 1440, space: 0 }, { width: 2000 }] });
  refused(() => make({ page: { pageNumbers: { formatType: NumberFormat.CUSTOM } } }), 'UNSUPPORTED_OPTION', 'sections[1].properties.page.pageNumbers.formatType');
  refused(() => make({ lineNumbers: {} }), 'UNSUPPORTED_OPTION', 'sections[1].properties.lineNumbers');
  refused(() => make({ column: { children: [{}] } }), 'UNSUPPORTED_OPTION', 'sections[1].properties.column.children[0]');
  refused(() => new Header({ children: [new TextRun('x')] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new Document({ sections: [{ children: [], headers: { even: new Footer() } }] }), 'UNSUPPORTED_OPTION', 'sections[0].headers.even');
});

test('field formatting, column defaults and the shared break budget', () => {
  const run = new TextRun({ bold: true, children: [PageNumber.CURRENT] });
  assert.deepEqual(body([new Paragraph({ children: [run] })])[0].inlines,
    [{ kind: 'field', field: 'page', rPr: { b: true, bCs: true } }]);
  const column = { equalWidth: true, children: [new Column({ width: 3000 })] };
  assert.deepEqual(plan(new Document({ sections: [{ properties: { column }, children: [] }] })).sections[0].columns,
    { count: 1, equalWidth: true });
  const p = new Paragraph({ children: [new TextRun({ break: 100000 })] });
  const h = new Header({ children: [p, p] });
  const doc = new Document({ sections: [{ children: [p] }, { children: [p], headers: { first: h, even: h } }] });
  refused(() => toPlan(doc, created), 'INVALID_VALUE', 'break');
});

test('m1 of PR #937: what the plan cannot hold is refused when the option is built', () => {
  const sec = properties => new Document({ sections: [{ properties, children: [] }] });
  refused(() => sec({ column: { count: 2, equalWidth: false } }), 'UNSUPPORTED_OPTION', 'sections[0].properties.column.children');
  refused(() => sec({ column: { count: 3, children: [new Column({ width: 1 }), new Column({ width: 1 })] } }), 'UNSUPPORTED_OPTION', 'sections[0].properties.column.children');
  refused(() => sec({ column: { count: 0 } }), 'UNSUPPORTED_OPTION', 'sections[0].properties.column.count');
  assert.equal(plan(sec({ column: { count: 2 } })).sections[0].columns.count, 2); // equal columns need no widths
  refused(() => sec({ page: { pageNumbers: { start: -1 } } }), 'UNSUPPORTED_OPTION', 'sections[0].properties.page.pageNumbers.start');
  // the accepted edges
  assert.equal(plan(sec({ column: { count: 1 } })).sections[0].columns.count, 1);
  assert.equal(plan(sec({ page: { pageNumbers: { start: 0 } } })).sections[0].pageNumbers.start, 0);
});

test('m4 of PR #937: evenAndOddHeaderAndFooters is read as a truth value (file.ts:277)', () => {
  const even = v => plan(new Document({ evenAndOddHeaderAndFooters: v, sections: [{ children: [] }] })).settings;
  assert.deepEqual(even(null), { evenAndOddHeaders: false });
  assert.deepEqual(even(0), { evenAndOddHeaders: false });
  assert.deepEqual(even(1), { evenAndOddHeaders: true });
  assert.deepEqual(even('x'), { evenAndOddHeaders: true });
  assert.equal(plan(new Document({ sections: [{ children: [] }] })).settings, undefined);
});

test('NumberFormat has the values of LevelFormat, the one mapping', () => {
  assert.deepEqual([...Object.values(NumberFormat)].sort(), [...Object.values(LevelFormat)].sort());
});

test('a header or footer holds only what its writer can place', () => {
  const p = children => new Paragraph({ children });
  const run = new TextRun('x');
  refused(() => new Header({ children: [p([new ExternalHyperlink({ link: 'https://a.b', children: [run] })])] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new Header({ children: [p([new Bookmark({ id: 'b', children: [run] })])] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new Footer({ children: [p([new SequentialIdentifier('Figure')])] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new Footer({ children: [new Paragraph({ bullet: { level: 0 }, text: 'x' })] }), 'UNSUPPORTED_OPTION', 'children[0]');
  const cell = child => new Table({ rows: [new TableRow({ children: [new TableCell({ children: [child] })] })] });
  // a table is accepted, its cells are held to the same rules
  assert.equal(plan(new Document({ sections: [{ children: [], footers: { default: new Footer({ children: [cell(new Paragraph('x'))] }) } }] })).sections[0].footers.default.blocks[0].kind, 'table');
  refused(() => new Header({ children: [cell(new Paragraph({ bullet: { level: 0 }, text: 'x' }))] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new Header({ children: [new Paragraph('ok'), cell(p([new ExternalHyperlink({ link: 'https://a.b', children: [run] })]))] }), 'UNSUPPORTED_OPTION', 'children[1]');
  refused(() => new Header({ children: [new TableOfContents('c')] }), 'UNSUPPORTED_OPTION', 'children[0]');
  // a page field next to a link in a body paragraph
  refused(() => p([new TextRun('a'), new TextRun({ children: [PageNumber.CURRENT] }), new ExternalHyperlink({ link: 'https://a.b', children: [run] })]), 'UNSUPPORTED_OPTION', 'children[1]');
  // an image or a bookmark may share a paragraph with a page field
  assert.equal(body([p([new TextRun({ children: [PageNumber.CURRENT] }), new Bookmark({ id: 'b', children: [run] })])])[0].inlines.length, 2);
});

// ---- du11: FootnoteReferenceRun, EndnoteReferenceRun, footnotes, endnotes
const para = (...children) => new Paragraph({ children });
const withNotes = (children, extra) => plan(new Document({ sections: [{ children }], ...extra }));

test('du11: notes and references reach the plan, keys in for...in order (file.ts:340-352)', () => {
  const p = withNotes(
    [para(new TextRun('a'), new FootnoteReferenceRun(10), new EndnoteReferenceRun(1), new FootnoteReferenceRun(2))],
    { footnotes: { 10: { children: [new Paragraph('ten')] }, 2: { children: [new Paragraph({ text: 'two', alignment: 'right' }), new Paragraph('more')] } }, endnotes: { 1: { children: [new Paragraph('end')] } } },
  );
  assert.deepEqual(p.sections[0].blocks[0].inlines.map(i => [i.kind, i.key]),
    [['run'], ['footnoteRef', '10'], ['endnoteRef', '1'], ['footnoteRef', '2']].map(([k, key]) => [k, key]));
  // integer keys ascend, as for...in does; a note's paragraphs are plan blocks
  assert.deepEqual(p.footnotes.map(n => [n.key, n.blocks.length]), [['2', 2], ['10', 1]]);
  assert.equal(p.footnotes[0].blocks[0].pPr.jc, 'right');
  assert.deepEqual(p.endnotes, [{ key: '1', blocks: [{ kind: 'paragraph', inlines: [{ kind: 'run', text: 'end' }] }] }]);
  // a document without notes has no note fields
  assert.ok(!('footnotes' in plan(one([new Paragraph('x')]))) && !('endnotes' in plan(one([new Paragraph('x')]))));
  // a note's breaks are expanded like the body's
  const b = withNotes([para(new FootnoteReferenceRun(1))], { footnotes: { 1: { children: [new Paragraph({ children: [new TextRun({ text: 'x', break: 2 })] })] } } });
  assert.equal(breaksOf(b.footnotes[0].blocks[0].inlines), 2);
});

test('du11: a note keeps its list numbering and its links (resolved like a body paragraph)', () => {
  const numbering = { config: [{ reference: 'n', levels: [{ level: 0, format: NumberFormat.DECIMAL, text: '%1.' }] }] };
  const p = withNotes([para(new FootnoteReferenceRun(1))], {
    numbering,
    footnotes: { 1: { children: [
      new Paragraph({ numbering: { reference: 'n', level: 0 }, text: 'item' }),
      para(new ExternalHyperlink({ link: 'https://a.b', children: [new TextRun('l')] }), new Bookmark({ id: 'b', children: [new TextRun('m')] })),
    ] } },
  });
  assert.deepEqual(p.footnotes[0].blocks[0].pPr.numbering, { num: 0, ilvl: 0 });
  assert.deepEqual(p.footnotes[0].blocks[1].inlines.map(i => i.kind), ['hyperlink', 'bookmark']);
  // an unknown list names the note's path
  refused(() => one([para(new FootnoteReferenceRun(1))], { footnotes: { 1: { children: [new Paragraph({ numbering: { reference: 'zz', level: 0 }, text: 'x' })] } } }),
    'UNKNOWN_NUMBERING', 'footnotes.1.children[0].numbering.reference');
});

test('du11: a reference in a table cell, a bookmark and a later section is counted; one in a header is refused', () => {
  const note = { children: [new Paragraph('x')] };
  const cell = ref => new Table({ rows: [new TableRow({ children: [new TableCell({ children: [para(ref)] })] })] });
  const fn = id => new FootnoteReferenceRun(id);
  assert.equal(plan(new Document({ sections: [{ children: [cell(fn(1))] }], footnotes: { 1: note } })).footnotes.length, 1);
  refused(() => new Document({ sections: [{ children: [cell(fn(7))] }] }), 'UNKNOWN_FOOTNOTE', 'sections[0].children[0]');
  // a note referenced in two sections, or in a cell and in the body, is referenced twice
  refused(() => new Document({ sections: [{ children: [cell(fn(1))] }, { children: [para(fn(1))] }], footnotes: { 1: note } }), 'UNSUPPORTED_OPTION', 'sections[1].children[0]');
  refused(() => new Document({ sections: [{ children: [] }, { children: [para(fn(9))] }] }), 'UNKNOWN_FOOTNOTE', 'sections[1].children[0]');
  const inMark = new Document({ sections: [{ children: [para(new Bookmark({ id: 'b', children: [fn(1)] }))] }], footnotes: { 1: note } });
  assert.equal(plan(inMark).sections[0].blocks[0].inlines[0].inlines[0].kind, 'footnoteRef');
  refused(() => new Header({ children: [para(fn(1))] }), 'UNSUPPORTED_OPTION', 'children[0]');
  refused(() => new Footer({ children: [cell(new EndnoteReferenceRun(1))] }), 'UNSUPPORTED_OPTION', 'children[0]');
});

test('du11: UNKNOWN_FOOTNOTE for a reference with no note (upstream writes a dangling id)', () => {
  refused(() => one([para(new FootnoteReferenceRun(3))]), 'UNKNOWN_FOOTNOTE', 'sections[0].children[0]');
  refused(() => one([para(new EndnoteReferenceRun(3))]), 'UNKNOWN_FOOTNOTE', 'sections[0].children[0]');
  // the two kinds have their own ids
  refused(() => one([para(new EndnoteReferenceRun(1))], { footnotes: { 1: { children: [new Paragraph('x')] } } }), 'UNKNOWN_FOOTNOTE');
  assert.throws(() => one([para(new FootnoteReferenceRun(3))]), e => e.value === 3);
});

test('du11: unreferenced notes expose only the original input and preserve shared paragraphs', () => {
  const shared = new Paragraph('original');
  const doc = one([shared]);
  const before = structuredClone(plan(doc));
  for (const name of ['footnotes', 'endnotes']) {
    const note = { children: [shared] };
    assert.throws(() => one([], { [name]: { '01': note } }), e => {
      if (e.value.blocks) e.value.blocks[0].inlines[0].text = 'changed';
      assert.deepEqual(plan(doc), before);
      assert.equal(e.option, name + '.01');
      assert.equal(e.value, note);
      return e.code === 'UNSUPPORTED_OPTION';
    });
  }
});

test('du11: what ooxml-docx cannot write is refused, never dropped', () => {
  const note = { children: [new Paragraph('x')] };
  // a note nobody references, and one referenced twice (a note is written with its one reference)
  refused(() => one([para(new TextRun('a'))], { footnotes: { 1: note } }), 'UNSUPPORTED_OPTION', 'footnotes.1');
  refused(() => one([], { endnotes: { 1: note } }), 'UNSUPPORTED_OPTION', 'endnotes.1');
  refused(() => one([para(new FootnoteReferenceRun(1)), para(new FootnoteReferenceRun(1))], { footnotes: { 1: note } }), 'UNSUPPORTED_OPTION', 'sections[0].children[1]');
  const ref = new FootnoteReferenceRun(1);
  refused(() => one([para(ref, ref)], { footnotes: { 1: note } }), 'UNSUPPORTED_OPTION', 'sections[0].children[0]');
  // an object in place of the id: a note the run brings along (reference-run.ts:44-52)
  refused(() => new FootnoteReferenceRun({ children: [new Paragraph('x')] }), 'UNSUPPORTED_OPTION', 'id');
  refused(() => new EndnoteReferenceRun({ children: [] }), 'UNSUPPORTED_OPTION', 'id');
  // empty note, a note in a note, a table-like child, bad content options
  refused(() => one([para(new FootnoteReferenceRun(1))], { footnotes: { 1: { children: [] } } }), 'UNSUPPORTED_OPTION', 'footnotes.1.children');
  refused(() => one([para(new FootnoteReferenceRun(1))], { footnotes: { 1: { children: [{ not: 'a paragraph' }] } } }), 'UNSUPPORTED_OPTION', 'footnotes.1.children[0]');
  refused(() => one([para(new FootnoteReferenceRun(1))], { footnotes: { 1: { children: [para(new FootnoteReferenceRun(1))] } } }), 'UNSUPPORTED_OPTION', 'footnotes.1.children[0]');
  refused(() => one([para(new FootnoteReferenceRun(1))], { footnotes: { 1: { children: [para(new Bookmark({ id: 'b', children: [new FootnoteReferenceRun(1)] }))] } } }), 'UNSUPPORTED_OPTION', 'footnotes.1.children[0]');
  refused(() => one([], { footnotes: { 1: { children: [], extra: 1 } } }), 'UNSUPPORTED_OPTION', 'footnotes.1.extra');
  refused(() => one([], { footnotes: { 1: { } } }), 'INVALID_VALUE', 'footnotes.1.children');
  refused(() => one([], { footnotes: [] }), 'INVALID_VALUE', 'footnotes');
  refused(() => one([], { endnotes: 'x' }), 'INVALID_VALUE', 'endnotes');
});

test('du11: ids are positive 32-bit integers (0 and -1 are the separators)', () => {
  for (const id of [0, -1, 1.5, NaN, '1', undefined, null, 2 ** 31]) {
    refused(() => new FootnoteReferenceRun(id), 'INVALID_VALUE', 'id');
    refused(() => new EndnoteReferenceRun(id), 'INVALID_VALUE', 'id');
  }
  for (const key of ['0', '-1', '1.5', 'x', '']) {
    refused(() => one([], { footnotes: { [key]: { children: [new Paragraph('x')] } } }), 'INVALID_VALUE', 'footnotes.' + key);
  }
  // "1" and "01" are one w:id
  refused(() => one([para(new FootnoteReferenceRun(1))], { footnotes: { 1: { children: [new Paragraph('x')] }, '01': { children: [new Paragraph('y')] } } }), 'INVALID_VALUE', 'footnotes.01');
  new FootnoteReferenceRun(2 ** 31 - 1);
});

test('du11: parseFloat keys are scoped to each note kind and missing children fail immediately', () => {
  const body = [para(new FootnoteReferenceRun(10), new EndnoteReferenceRun(10))];
  const p = withNotes(body, {
    footnotes: { '1e1': { children: [new Paragraph('foot')] } },
    endnotes: { '010': { children: [new Paragraph('end')] } },
  });
  assert.equal(p.footnotes[0].key, '10');
  assert.equal(p.endnotes[0].key, '10');
  refused(() => one([], { endnotes: { 1: { children: Array(1) } } }),
    'UNSUPPORTED_OPTION', 'endnotes.1.children[0]');
});

test('du11: an image in a note is in the plan media and the media buffer', () => {
  const png = Uint8Array.from(Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYGAAAAAEAAH2FzhVAAAAAElFTkSuQmCC', 'base64'));
  const doc = one([para(new TextRun('a'), new FootnoteReferenceRun(1))], {
    footnotes: { 1: { children: [para(new ImageRun({ type: 'png', data: png, transformation: { width: 10, height: 10 } }))] } },
  });
  const p = plan(doc);
  assert.deepEqual(p.media, [{ len: png.length }]);
  assert.equal(p.footnotes[0].blocks[0].inlines[0].media, 0);
  assert.equal(toMedia(doc).length, png.length);
});

// ADR-0038 criterion 5 (M1 harness fixes)
test('A: a table without a width is auto with size 100, as upstream (table.ts:142); an auto size is kept', () => {
  const cell = () => new TableCell({ children: [new Paragraph('x')] });
  const [t] = body([new Table({ rows: [new TableRow({ children: [cell()] })] })]);
  assert.deepEqual(t.width, { type: 'auto', size: 100 });
  const [u] = body([new Table({ width: { size: 7, type: 'auto' }, rows: [new TableRow({ children: [cell()] })] })]);
  assert.deepEqual(u.width, { type: 'auto', size: 7 });
  const [v] = body([new Table({ width: { size: 0, type: 'auto' }, rows: [new TableRow({ children: [cell()] })] })]);
  assert.deepEqual(v.width, { type: 'auto' });
});

test('B: the strings and tabs of one TextRun are one plan run that keeps the run format', () => {
  const [p] = body([new Paragraph({ children: [new TextRun({ children: [new Tab(), 'Bar'], bold: true })] })]);
  assert.deepEqual(p.inlines, [{ kind: 'run', text: '\tBar', rPr: { b: true, bCs: true } }]);
  const [q] = body([new Paragraph({ children: [new TextRun({ children: ['a', new Tab()], bold: true })] })]);
  assert.deepEqual(q.inlines, [{ kind: 'run', text: 'a\t', rPr: { b: true, bCs: true } }]);
});

test('D: a break and the text of one TextRun are one plan run; a break in its own TextRun stays a break', () => {
  const [p] = body([new Paragraph({ children: [new TextRun({ break: 1, text: 'Address' })] })]);
  assert.deepEqual(p.inlines, [{ kind: 'run', text: '\nAddress' }]);
  const [q] = body([new Paragraph({ children: [new TextRun({ break: 1 }), new TextRun('x')] })]);
  assert.deepEqual(q.inlines, [{ kind: 'break', type: 'line' }, { kind: 'run', text: 'x' }]);
});
