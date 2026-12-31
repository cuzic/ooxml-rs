import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  Table, TableCell, TableRow, AlignmentType, convertInchesToTwip, convertMillimetersToTwip, Document, DocxJSCompatError, HeadingLevel,
  PageBreak, Paragraph, Tab, TextRun, UnderlineType, PageOrientation, LineRuleType, SectionType,
} from '../src/docxjs/index.mjs';
import { toPlan } from '../src/docxjs/normalize.mjs';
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
  if (Array.isArray(value)) value.forEach((v, i) => validate(v, s.items, path + '/' + i));
  if (kind === 'object') {
    for (const k of s.required ?? []) assert.ok(k in value, path + ': missing ' + k);
    for (const [k, v] of Object.entries(value)) {
      assert.ok(s.properties?.[k], path + '/' + k + ': unknown field');
      validate(v, s.properties[k], path + '/' + k);
    }
  }
}
const plan = doc => { const p = toPlan(doc, created); validate(p, schema); return p; };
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
  assert.equal(five.sections[0].blocks[0].inlines.filter(i => i.kind === 'break').length, 500_000);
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
  refused(() => s({ column: { count: 2 } }), 'UNSUPPORTED_OPTION', 'sections[0].properties.column');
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
  assert.deepEqual(rPr({ bold: true, italics: false, strike: true }), { b: true, i: false, strike: true });
  assert.deepEqual(rPr({ size: '12pt' }), { sz: 24 });
  assert.deepEqual(rPr({ size: 24.9 }), { sz: 24 });
  assert.deepEqual(rPr({ size: '10.25pt' }), { sz: 21 }); // 20.5 half-points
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
    { kind: 'run', text: 'a', rPr: { b: true } }, { kind: 'tab' }, { kind: 'run', text: 'b', rPr: { b: true } },
  ]);
  assert.deepEqual(inl({ text: 'x', break: 2 }), [{ kind: 'break', type: 'line' }, { kind: 'break', type: 'line' }, { kind: 'run', text: 'x' }]);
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
    { kind: 'run', text: 'a' }, { kind: 'run', text: 'b' }, { kind: 'break', type: 'page' }, { kind: 'run', text: 'c', rPr: { i: true } },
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
  for (const [Class, option] of [[Paragraph, 'numbering'], [Paragraph, 'bullet'], [Paragraph, 'border'], [TextRun, 'superScript'], [TextRun, 'style']]) {
    refused(() => new Class({ [option]: {} }), 'UNSUPPORTED_OPTION', option);
  }
  refused(() => one([], { styles: {} }), 'UNSUPPORTED_OPTION', 'styles');
  refused(() => new Document({ sections: [{ children: [], headers: {} }] }), 'UNSUPPORTED_OPTION', 'sections[0].headers');
  refused(() => new Document({ sections: [{ children: [] }, { children: [] }] }), 'UNSUPPORTED_OPTION', 'sections');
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
    Document: { title: 't', subject: 's', creator: 'c', keywords: 'k', description: 'd', lastModifiedBy: 'l', sections: [{ children: [] }] },
    Paragraph: { text: 'x', children: [], heading: 'Heading1', style: 's', alignment: 'left', spacing: {}, indent: {}, keepNext: true, keepLines: true, pageBreakBefore: true },
    TextRun: { text: 'x', children: ['x'], break: 1, bold: true, italics: true, underline: {}, strike: true, color: 'auto', size: 2, font: 'F', highlight: 'red' },
  };
  const classes = { Document, Paragraph, TextRun };
  for (const [name, options] of Object.entries(ok)) {
    assert.deepEqual(Object.keys(options).sort(), [...CONTRACTS[name]].sort(), name);
    new classes[name](options);
    refused(() => new classes[name]({ ...options, zzz: 1 }), 'UNSUPPORTED_OPTION', 'zzz');
  }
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

test('M2: page-number field strings in TextRun children are refused until du9 (run.ts:129-154)', () => {
  for (const f of ['CURRENT', 'TOTAL_PAGES', 'TOTAL_PAGES_IN_SECTION', 'SECTION']) {
    refused(() => new TextRun({ children: ['Page ', f] }), 'UNSUPPORTED_OPTION', 'children[1]');
  }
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
  assert.deepEqual(q.sections[0].blocks[0].inlines, [{ kind: 'run', text: 'x', rPr: { b: true } }]);
  assert.equal(q.props.creator, 'Un-named');
});

test('m4: values upstream accepts through JS coercion are accepted', () => {
  assert.deepEqual(plan(one([], { creator: null, lastModifiedBy: null, title: null })).props, { creator: 'Un-named', lastModifiedBy: 'Un-named' });
  const inl = o => body([new Paragraph({ children: [new TextRun(o)] })])[0].inlines;
  assert.equal(inl({ text: 'x', break: true }).filter(i => i.kind === 'break').length, 1); // run.ts:200-204 `i < true`
  assert.equal(inl({ text: 'x', break: '2' }).filter(i => i.kind === 'break').length, 2);
  assert.equal(inl({ text: 'x', break: 1.5 }).filter(i => i.kind === 'break').length, 2);
  refused(() => new TextRun({ text: 'x', break: 'many' }), 'INVALID_VALUE', 'break');
  refused(() => new TextRun({ text: 'x', break: {} }), 'INVALID_VALUE', 'break');
  assert.deepEqual(inl({ text: 'x', underline: true })[0].rPr, { u: 'single' });
  const page = size => plan(new Document({ sections: [{ properties: { page: { size } }, children: [] }] })).sections[0].page;
  assert.deepEqual([page({ orientation: null }).orient, page({ orientation: null }).w], ['portrait', 11906]);
  // still refused (known differences): upstream writes a val-less `w:b` for null
  refused(() => new TextRun({ text: 'x', bold: null }), 'INVALID_VALUE', 'bold');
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
});

test('reused table records count once per occurrence before expansion', () => {
  const wrap = children => new Table({ rows: [row(cell({ children }))] });
  const leaf = wrap([]);
  const pair = wrap([leaf, leaf]);
  assert.equal(body([pair])[0].rows[0].cells[0].blocks.length, 2);
  let t = leaf;
  for (let i = 0; i < 20; i++) t = wrap([t, t]);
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
  for (const make of [() => new Table({ rows: [r], columnWidths: [1, 2] }), () => new Table({ rows: [row(cell({ rowSpan: 3 }))] })]) {
    try { make(); assert.fail('accepted'); } catch (e) {
      assert.ok(e instanceof DocxJSCompatError);
      if (Array.isArray(e.value)) e.value.length = 0;
      if (e.value?.[0]?.blocks) e.value[0].blocks.length = 0;
    }
  }
  assert.equal(JSON.stringify(toPlan(d, created)), before);
});
