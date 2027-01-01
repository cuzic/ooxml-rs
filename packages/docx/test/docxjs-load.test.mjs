// Document.load (ADR-0038 §4), the JS half: option contract, write gates, style resolution and the section fields a
// loaded document writes. The base is described by ooxml-docx-wasm's `inspect` output, faked here (the Rust half and the
// real Wasm are in crates/ooxml-docx-wasm/tests/load.rs and docxjs-e2e.test.mjs).
import assert from 'node:assert/strict';
import test from 'node:test';
import { Document, DocxJSCompatError, Paragraph, Table, TableCell, TableRow, TextRun } from '../src/docxjs/index.mjs';
import { hook } from '../src/docxjs/hook.mjs';
import { createLoad } from '../src/docxjs/packer.mjs';
import { loadedDocument, toMedia, toPlan } from '../src/docxjs/normalize.mjs';

const created = '2027-01-01T00:00:00Z';
const SHA = 'ab'.repeat(32);

const style = (id, name, type = 'paragraph') => ({ id, type, name });
const A4 = { w: 11906, h: 16838, orient: 'portrait', margin: { top: 1440, right: 1440, bottom: 1440, left: 1440, header: 708, footer: 708, gutter: 0 } };
const western = [style('Normal', 'Normal'), style('DefaultParagraphFont', 'Default Paragraph Font', 'character'), style('Heading1', 'heading 1'), style('ListParagraph', 'List Paragraph')];
// A Japanese Word document: Normal is `a`, and `List Paragraph` is only latent.
const japanese = [style('a', 'Normal'), style('a0', 'Default Paragraph Font', 'character'), style('1', 'heading 1')];
const info = (over = {}) => ({ sha256: SHA, styles: western, numIds: [], section: { page: A4, headers: [], footers: [] }, bookmarks: [], footnoteCount: 0, writeGate: { ok: true, errors: [] }, ...over });

const load = (options, facts = info()) => loadedDocument(Object.create(Document.prototype), new Uint8Array([1, 2, 3]), options, () => facts);
const plan = (options, facts) => toPlan(load(options, facts), created);
const one = (children, extra = {}) => ({ sections: [{ children }], ...extra });
const refused = (fn, code, option) => assert.throws(fn, e => e instanceof DocxJSCompatError && e.code === code && (option === undefined || e.option === option), code + ' ' + option);

test('du13: only the options of §4 are accepted, and a refused option records nothing', () => {
  const bad = [
    ['evenAndOddHeaderAndFooters', true], ['externalStyles', '<x/>'], ['externalNumbering', {}], ['compatibility', {}], ['background', {}], ['foo', 1],
  ];
  for (const [key, value] of bad) refused(() => load(one([], { [key]: value })), 'UNSUPPORTED_OPTION', key);
  // the built-in styles' definitions are the base's own
  refused(() => load(one([], { styles: { default: { document: {} } } })), 'UNSUPPORTED_OPTION', 'styles.default');
  refused(() => load(one([], { styles: { paragraphStyles: [{ id: 'X', nope: 1 }] } })), 'UNSUPPORTED_OPTION');
  refused(() => load(one([], { features: { x: true } })), 'UNSUPPORTED_OPTION', 'features.x');
  const ok = load(one([new Paragraph('x')], { title: 'T', numbering: { config: [] }, footnotes: {}, endnotes: {}, features: { updateFields: false } }));
  assert.ok(ok instanceof Document);
  // the argument of the class is the constructor's: a loaded document is not built with `new`
  refused(() => load({ sections: [] }), 'UNSUPPORTED_OPTION', 'sections');
});

test('du13: the write gate of the base refuses with upstream-free codes; updateFields answers only the stale-field gate', () => {
  const gate = (code) => info({ writeGate: { ok: false, errors: [{ code, message: code }] } });
  refused(() => load(one([]), gate('TrackRevisionsOn')), 'TRACK_CHANGES_ON');
  refused(() => load(one([]), gate('DocumentProtected')), 'DOCUMENT_PROTECTED');
  refused(() => load(one([]), gate('StaleFieldRisk')), 'STALE_FIELDS');
  const opted = one([new Paragraph('x')], { features: { updateFields: true } });
  const p = plan(opted, gate('StaleFieldRisk'));
  assert.deepEqual(p.settings, { updateFields: true });
  refused(() => load(opted, gate('TrackRevisionsOn')), 'TRACK_CHANGES_ON');
  refused(() => load(opted, info({ writeGate: { ok: false, errors: [{ code: 'StaleFieldRisk', message: '' }, { code: 'DocumentProtected', message: '' }] } })), 'DOCUMENT_PROTECTED');
});

test('du13: the plan names the base by digest, writes properties only when assigned and has no default bullet list', () => {
  const p = plan(one([new Paragraph('x')]));
  assert.deepEqual(p.base, { sha256: SHA });
  assert.equal(p.version, 1);
  assert.equal(p.created, created);
  assert.deepEqual(p.props, {}, 'no "Un-named"');
  assert.equal(p.abstractNums, undefined);
  assert.equal(p.styles, undefined);
  assert.equal(p.settings, undefined);
  assert.deepEqual(plan(one([new Paragraph('x')], { creator: 'C', title: 'T' })).props, { creator: 'C', title: 'T' });
  // an assigned empty string writes no element, as for a new document; null is not assigned
  assert.deepEqual(plan(one([], { creator: null, title: '' })).props, {});
  // the bullet list appears only when a paragraph uses it
  const bullet = plan(one([new Paragraph({ text: 'b', bullet: { level: 0 } })]));
  assert.equal(bullet.abstractNums.length, 1);
});

test('du13: a section writes only the fields the caller gave (the base page may be outside the plan ranges)', () => {
  const odd = info({ section: { page: { w: 0, h: 16838, margin: null }, headers: [], footers: [] } });
  const none = plan(one([new Paragraph('x')]), odd);
  assert.equal(none.sections[0].page, undefined, 'nothing is copied from inspect');
  assert.deepEqual(Object.keys(none.sections[0]).sort(), ['blocks'], 'no layout, no defaults');
  // a given width completes from the base's height
  const width = plan({ sections: [{ properties: { page: { size: { width: 12000 } } }, children: [] }] });
  assert.deepEqual(width.sections[0].page, { w: 12000, h: 16838 });
  // LANDSCAPE swaps the given pair (page-size.ts:128-129); alone it keeps the base's dimensions, longer side first
  const land = plan({ sections: [{ properties: { page: { size: { width: 12000, height: 15000, orientation: 'landscape' } } }, children: [] }] });
  assert.deepEqual(land.sections[0].page, { w: 15000, h: 12000, orient: 'landscape' });
  const alone = plan({ sections: [{ properties: { page: { size: { orientation: 'landscape' } } }, children: [] }] });
  assert.deepEqual(alone.sections[0].page, { w: 16838, h: 11906, orient: 'landscape' });
  // an invalid base dimension never reaches the plan: the default stands in
  const invalid = plan({ sections: [{ properties: { page: { size: { orientation: 'landscape' } } }, children: [] }] }, odd);
  assert.deepEqual(invalid.sections[0].page, { w: 16838, h: 11906, orient: 'landscape' });
  // a partial margin is completed from the base's, else from upstream's defaults
  const margin = plan({ sections: [{ properties: { page: { margin: { top: 100 } } }, children: [] }] });
  assert.deepEqual(margin.sections[0].page, { margin: { ...A4.margin, top: 100 } });
  const defaults = plan({ sections: [{ properties: { page: { margin: { left: 7 } } }, children: [] }] }, odd);
  assert.deepEqual(defaults.sections[0].page.margin, { top: 1440, right: 1440, bottom: 1440, left: 7, header: 708, footer: 708, gutter: 0 });
  // type, titlePage (false is given), page numbers and columns are as for a new document
  const more = plan({ sections: [{ properties: { type: 'continuous', titlePage: false, page: { pageNumbers: { start: 5 } }, column: { count: 2 } }, children: [] }] });
  assert.deepEqual(more.sections[0], { type: 'continuous', titlePage: false, pageNumbers: { start: 5 }, columns: { count: 2 }, blocks: [] });
});

test('du13: a table is sized against the section it lands in, not against a base page outside the range', () => {
  const table = () => new Table({ rows: [new TableRow({ children: [new TableCell({ children: [new Paragraph('c')] })] })], width: { size: '100%', type: 'pct' } });
  const wide = plan({ sections: [{ properties: { page: { size: { width: 10000 }, margin: { left: 1000, right: 1000, gutter: 0 } } }, children: [table()] }] });
  assert.equal(wide.sections[0].blocks[0].columnWidths[0], 8000);
  const odd = info({ section: { page: { w: 0, h: 16838, margin: null }, headers: [], footers: [] } });
  // base width 0: the default A4 width stands in; no negative width
  const inherit = plan(one([table()]), odd);
  assert.equal(inherit.sections[0].blocks[0].columnWidths[0], 11906 - 2880);
});

test('du13: style resolution by built-in name (a Japanese Word base)', () => {
  const jp = info({ styles: japanese });
  // Heading1 is `heading 1` under id `1`: the reference becomes the base's id and nothing is added
  const heading = plan(one([new Paragraph({ text: 'h', heading: 'Heading1' })]), jp);
  assert.equal(heading.sections[0].blocks[0].style, '1');
  assert.equal(heading.styles, undefined);
  // a numbered paragraph uses ListParagraph, which the base has only as a latent style: added under upstream's id,
  // based on the base's Normal (id `a`), as a built-in (no w:customStyle)
  const list = plan(one([new Paragraph({ text: 'b', bullet: { level: 0 } })]), jp);
  assert.equal(list.sections[0].blocks[0].style, 'ListParagraph');
  assert.equal(list.styles.add.length, 1);
  assert.deepEqual(
    { id: list.styles.add[0].id, name: list.styles.add[0].name, type: list.styles.add[0].type, basedOn: list.styles.add[0].basedOn, builtin: list.styles.add[0].builtin, quickFormat: list.styles.add[0].quickFormat },
    { id: 'ListParagraph', name: 'List Paragraph', type: 'paragraph', basedOn: 'a', builtin: true, quickFormat: true });
  // used twice, added once
  const twice = plan(one([new Paragraph({ text: 'b', bullet: { level: 0 } }), new Paragraph({ text: 'c', bullet: { level: 0 } })]), jp);
  assert.equal(twice.styles.add.length, 1);
  // a reference that does not resolve is omitted: no style named Normal, no basedOn
  const bare = plan(one([new Paragraph({ text: 'b', bullet: { level: 0 } })]), info({ styles: [style('Body', 'Body Text')] }));
  assert.equal(bare.styles.add[0].basedOn, undefined);
  // any other id is resolved by id only, and left alone when the base lacks it (Rust refuses the reference)
  assert.equal(plan(one([new Paragraph({ text: 'x', style: 'Custom' })]), info({ styles: [...western, style('Custom', 'My')] })).sections[0].blocks[0].style, 'Custom');
  assert.equal(plan(one([new Paragraph({ text: 'x', style: 'Nope' })])).sections[0].blocks[0].style, 'Nope');
  // styles in tables, headers, footers and notes are resolved too
  const table = new Table({ rows: [new TableRow({ children: [new TableCell({ children: [new Paragraph({ text: 'c', heading: 'Heading1' })] })] })] });
  const nested = plan(one([table]), jp);
  assert.equal(nested.sections[0].blocks[0].rows[0].cells[0].blocks[0].style, '1');
});

test('du13: an upstream id taken by a style of another name gets a fresh id, and every reference follows it', () => {
  const taken = info({ styles: [style('Normal', 'Normal'), style('Heading1', 'Company heading')] });
  const p = plan(one([new Paragraph({ text: 'a', heading: 'Heading1' }), new Paragraph({ text: 'b', heading: 'Heading1' })]), taken);
  assert.deepEqual(p.sections[0].blocks.map(b => b.style), ['Heading11', 'Heading11']);
  assert.equal(p.styles.add.length, 1);
  assert.equal(p.styles.add[0].id, 'Heading11');
  assert.equal(p.styles.add[0].name, 'heading 1');
  assert.equal(p.styles.add[0].basedOn, 'Normal');
});

test('du13: STYLE_AMBIGUOUS, UNKNOWN_STYLE, STYLE_EXISTS', () => {
  // more than one style of the name, or one of the wrong type
  const two = info({ styles: [style('Normal', 'Normal'), style('H1', 'heading 1'), style('H1b', 'Heading 1')] });
  refused(() => load(one([new Paragraph({ text: 'a', heading: 'Heading1' })]), two), 'STYLE_AMBIGUOUS', 'sections[0].children[0].style');
  const wrong = info({ styles: [style('Normal', 'Normal'), style('Mine', 'heading 1', 'character')] });
  refused(() => load(one([new Paragraph({ text: 'a', heading: 'Heading1' })]), wrong), 'STYLE_AMBIGUOUS');
  // a character style's id used for a paragraph
  refused(() => load(one([new Paragraph({ text: 'a', style: 'Hyperlink' })])), 'STYLE_AMBIGUOUS');
  // not referenced: no refusal
  assert.doesNotThrow(() => load(one([new Paragraph('a')]), two));
  // the caller's own styles: basedOn/next/link resolve built-in ids by name, others by id
  const mine = (extra) => one([new Paragraph({ text: 'x', style: 'Mine' })], { styles: { paragraphStyles: [{ id: 'Mine', name: 'Mine', ...extra }] } });
  const jp = info({ styles: japanese });
  const p = plan(mine({ basedOn: 'Normal', next: 'Heading1' }), jp);
  assert.equal(p.styles.add.length, 1);
  assert.deepEqual([p.styles.add[0].id, p.styles.add[0].basedOn, p.styles.add[0].next, p.styles.add[0].builtin], ['Mine', 'a', '1', undefined]);
  refused(() => load(mine({ basedOn: 'Nope' }), jp), 'UNKNOWN_STYLE', 'styles.paragraphStyles[0].basedOn');
  refused(() => load(mine({ next: 'ListParagraph' }), jp), 'UNKNOWN_STYLE', 'styles.paragraphStyles[0].next');
  refused(() => load(mine({ link: 'Nope' }), jp), 'UNKNOWN_STYLE');
  // two caller styles may refer to each other
  const pair = plan(one([], { styles: { paragraphStyles: [{ id: 'Pa', name: 'Pa', basedOn: 'Pb' }, { id: 'Pb', name: 'Pb' }] } }), jp);
  assert.equal(pair.styles.add[0].basedOn, 'Pb');
  // a style whose id or name the base has is never replaced
  refused(() => load(one([], { styles: { paragraphStyles: [{ id: 'Heading1', name: 'X' }] } })), 'STYLE_EXISTS', 'styles.paragraphStyles[0]');
  refused(() => load(one([], { styles: { paragraphStyles: [{ id: 'X', name: 'HEADING 1' }] } })), 'STYLE_EXISTS');
  refused(() => load(one([], { styles: { characterStyles: [{ id: 'DefaultParagraphFont', name: 'X' }] } })), 'STYLE_EXISTS');
  refused(() => load(one([], { styles: { paragraphStyles: [{ id: 'X', name: 'Same' }, { id: 'Y', name: 'same' }] } })), 'DUPLICATE_STYLE_NAME');
  // a caller style with an upstream built-in id stands for that id, and the built-in is not added
  const own = plan(one([new Paragraph({ text: 'a', heading: 'Heading1' })], { styles: { paragraphStyles: [{ id: 'Heading1', name: 'My heading' }] } }), info({ styles: [style('Normal', 'Normal')] }));
  assert.deepEqual(own.styles.add.map(s => s.name), ['My heading']);
});

test('du13: Document.load copies the bytes, checks the argument and reports Wasm refusals', async () => {
  const seen = [];
  const inspect = bytes => { seen.push(Array.from(bytes)); return JSON.stringify(info()); };
  const loader = createLoad(inspect);
  const input = new Uint8Array([9, 8, 7]);
  const doc = await loader(Object.create(Document.prototype), input, one([new Paragraph('x')]));
  input[0] = 0;
  assert.deepEqual(seen, [[9, 8, 7]]);
  assert.ok(doc instanceof Document);
  const buffer = new Uint8Array([1, 2]).buffer;
  await loader(Object.create(Document.prototype), buffer, one([]));
  assert.deepEqual(seen[1], [1, 2]);
  await assert.rejects(loader(Object.create(Document.prototype), 'text', one([])), e => e.code === 'INVALID_VALUE' && e.option === 'bytes');
  // options are checked before the base is read
  await assert.rejects(loader(Object.create(Document.prototype), input, { sections: [], foo: 1 }), e => e.code === 'UNSUPPORTED_OPTION');
  assert.equal(seen.length, 2);
  // a Rust refusal is `{ code, path, message }`
  const failing = createLoad(() => { throw JSON.stringify({ code: 'Core', path: '/base', message: 'not a zip' }); });
  await assert.rejects(failing(Object.create(Document.prototype), input, one([])), e => e.name === 'DocxJSBuildError' && e.path === '/base');
  // without the Wasm entry, Document.load has no reader
  assert.equal(hook.load, undefined);
  await assert.rejects(Document.load(input, one([])), e => e.code === 'INVALID_VALUE');
});

test('du13: a loaded document has media and notes like a new one', () => {
  const doc = load(one([new Paragraph('x')]));
  assert.equal(toMedia(doc).length, 0);
  assert.throws(() => toPlan({}, created), DocxJSCompatError);
  assert.ok(new TextRun('x'));
});
