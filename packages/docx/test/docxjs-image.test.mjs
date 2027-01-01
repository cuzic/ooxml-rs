// ImageRun (ADR-0038 M1 unit du8): normalization, refusals and python-docx read-back.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { Bookmark, Document, DocxJSCompatError, ExternalHyperlink, Footer, Header, ImageRun, PageNumber, Packer, Paragraph, Tab, Table, TableCell, TableOfContents, TableRow, TextRun } from '@ooxml-rs/docx/docxjs';
import { toMedia, toPlan } from '../src/docxjs/normalize.mjs';

const reader = fileURLToPath(new URL('./docxjs-readback.py', import.meta.url));
const created = '2026-12-31T00:00:00Z';

// Smallest files whose headers ooxml-docx can read a size from.
const PNG = Uint8Array.from(Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYGAAAAAEAAH2FzhVAAAAAElFTkSuQmCC', 'base64'));
const GIF = Uint8Array.from(Buffer.from('R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7', 'base64'));
const JPG = Uint8Array.from([0xff, 0xd8, 0xff, 0xc0, 0, 17, 8, 0, 1, 0, 1, 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0, 0xff, 0xd9]);
const BMP = Uint8Array.from([0x42, 0x4d, 58, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 24, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
const image = (data, extra = {}) => ({ data, transformation: { width: 100, height: 50 }, ...extra });
const doc = (...runs) => new Document({ sections: [{ children: [new Paragraph({ children: runs })] }] });
const px = n => Math.round(n * 9525);

const readback = async (bytes, dir) => {
  const path = join(dir, 'out.docx');
  await writeFile(path, bytes);
  return JSON.parse(execFileSync('python3', ['-I', reader, path]));
};

test('every format reads back with its inline size (EMU = px * 9525), in document order', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-img-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const cases = [['png', PNG], ['jpg', JPG], ['gif', GIF], ['bmp', BMP]];
  const runs = [new TextRun('a')];
  cases.forEach(([type, data], i) => runs.push(new ImageRun({ type, data, transformation: { width: 10 + i, height: 20 + i } })));
  const result = await readback(await Packer.toBuffer(doc(...runs)), dir);
  assert.deepEqual(result.shapes, cases.map((_, i) => [px(10 + i), px(20 + i)]));
  assert.equal(result.paragraphs[0].text, 'a');
});

test('data may be a Uint8Array, an ArrayBuffer, a Buffer, base64 or a data URI; type is read from the bytes when omitted', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-img-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const b64 = Buffer.from(PNG).toString('base64');
  const forms = [PNG, PNG.buffer.slice(PNG.byteOffset, PNG.byteOffset + PNG.length), Buffer.from(PNG), b64, 'data:image/png;base64,' + b64];
  const result = await readback(await Packer.toBuffer(doc(...forms.map(data => new ImageRun(image(data))))), dir);
  assert.equal(result.shapes.length, forms.length);
  assert.ok(result.shapes.every(([w, h]) => w === px(100) && h === px(50)));
});

test('rotation and flip reach a:xfrm; altText reaches wp:docPr; the id is Rust\'s', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-img-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const r = new ImageRun(image(PNG, {
    transformation: { width: 10, height: 10, rotation: 45.5, flip: { horizontal: true, vertical: false } },
    altText: { description: 'a logo' },
  }));
  const plain = new ImageRun(image(PNG));
  const result = await readback(await Packer.toBuffer(doc(r, plain)), dir);
  assert.deepEqual(result.xfrm[0], { rot: '2730000', flipH: '1' });
  assert.deepEqual(result.xfrm[1], {});
  // upstream's name is empty unless given (doc-properties.ts); m4 of PR #941
  assert.deepEqual(result.docpr[0], { id: '1', name: '', descr: 'a logo' });
  assert.deepEqual(result.docpr[1], { id: '2', name: '' });
  assert.equal(result.docpr[1].id, '2');
});

test('altText.name and altText.title reach wp:docPr (M1 of PR #941)', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-img-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const r = new ImageRun(image(PNG, { altText: { name: 'logo.png', description: 'd', title: 'the title' } }));
  const result = await readback(await Packer.toBuffer(doc(r)), dir);
  assert.deepEqual(result.docpr[0], { id: '1', name: 'logo.png', descr: 'd', title: 'the title' });
});

test('a vertical flip alone reaches a:xfrm (m1 of PR #941)', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-img-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const r = new ImageRun(image(PNG, { transformation: { width: 10, height: 10, flip: { vertical: true } } }));
  const result = await readback(await Packer.toBuffer(doc(r)), dir);
  assert.deepEqual(result.xfrm[0], { flipV: '1' });
});

test('rotation is rounded to 60,000ths, not truncated (n2 of PR #941)', () => {
  const rot = deg => toPlan(doc(new ImageRun(image(PNG, { transformation: { width: 1, height: 1, rotation: deg } }))), created)
    .sections[0].blocks[0].inlines[0].rotation;
  assert.equal(rot(0.0000125), 1); // 0.75 rounds up
  assert.equal(rot(45.5), 2730000);
});

test('an image after a TOC, a link beside an image, and an image in a numbered paragraph keep their places (M2 of PR #941)', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-img-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const link = new ExternalHyperlink({ link: 'https://a.b', children: [new TextRun('l')] });
  const d = new Document({
    numbering: { config: [{ reference: 'n', levels: [{ level: 0, format: 'decimal', text: '%1' }] }] },
    sections: [{ children: [
      new Paragraph('a'),
      new TableOfContents('Contents', { cachedEntries: [] }),
      new Paragraph({ children: [new TextRun('x'), link, new ImageRun(image(PNG)), new TextRun('y')] }),
      new Paragraph({ numbering: { reference: 'n', level: 0 }, children: [new ImageRun(image(PNG))] }),
    ] }],
  });
  const result = await readback(await Packer.toBuffer(d), dir);
  assert.equal(result.shapes.length, 2);
  assert.ok(result.paragraphs.some(p => p.text.includes('x') && p.text.includes('y')), JSON.stringify(result.paragraphs));
});

test('media over 64 MiB in total is refused with PlanTooLarge at /media (m3 of PR #941)', async () => {
  const big = new Uint8Array(33 * 1024 * 1024);
  big.set(PNG);
  const a = new ImageRun(image(big)), b = new ImageRun(image(Uint8Array.from(big).fill(7, PNG.length)));
  const d = doc(a, b);
  assert.equal(toMedia(d).length, 0);
  await assert.rejects(Packer.toBuffer(d), e => e.code === 'PlanTooLarge' && e.path === '/media');
});

test('plan: image inline and media by index; one ImageRun used twice is one media entry', () => {
  const shared = new ImageRun(image(PNG));
  const p = toPlan(doc(shared, new ImageRun(image(GIF)), shared), created);
  assert.deepEqual(p.media, [{ len: PNG.length }, { len: GIF.length }]);
  const inlines = p.sections[0].blocks[0].inlines;
  assert.deepEqual(inlines.map(i => i.media), [0, 1, 0]);
  assert.deepEqual(inlines[0], { kind: 'image', media: 0, type: 'png', cx: px(100), cy: px(50) });
  assert.deepEqual(toMedia(doc(shared, new ImageRun(image(GIF)), shared)), Uint8Array.from([...PNG, ...GIF]));
  assert.equal(toPlan(doc(new TextRun('x')), created).media, undefined);
});

test('an image inside a Bookmark is listed in the media too', () => {
  const d = new Document({ sections: [{ children: [new Paragraph({ children: [new Bookmark({ id: 'b', children: [new TextRun('t'), new ImageRun(image(PNG))] })] })] }] });
  const [bookmark] = toPlan(d, created).sections[0].blocks[0].inlines;
  assert.equal(bookmark.inlines[1].media, 0);
  assert.deepEqual(toMedia(d), PNG);
});

test('the bytes are a snapshot taken by the constructor', async () => {
  const bytes = Uint8Array.from(PNG);
  const run = new ImageRun(image(bytes));
  bytes.fill(0);
  assert.deepEqual(toMedia(doc(run)), PNG);
});

test('options outside the contract are refused at the constructor with their path', () => {
  const bad = (opts, option, code = 'UNSUPPORTED_OPTION') => assert.throws(() => new ImageRun(opts),
    e => e instanceof DocxJSCompatError && e.code === code && e.option === option, option);
  bad(image(PNG, { floating: {} }), 'floating');
  bad(image(PNG, { outline: {} }), 'outline');
  bad(image(PNG, { link: 'x' }), 'link');
  bad({ ...image(PNG), type: 'svg', fallback: { type: 'png', data: PNG } }, 'type');
  bad(image(PNG, { altText: { id: '7' } }), 'altText.id');
  bad(image(PNG, { transformation: { width: 1, height: 1, offset: {} } }), 'transformation.offset');
  bad(image(PNG, { transformation: { width: 1, height: 1, flip: { diagonal: true } } }), 'transformation.flip.diagonal');
  bad(image(PNG, { transformation: { width: Infinity, height: 1 } }), 'transformation.width', 'INVALID_VALUE');
  bad(image(PNG, { transformation: { width: 1, height: 1, rotation: Infinity } }), 'transformation.rotation', 'INVALID_VALUE');
  bad(image(PNG, { altText: { name: 3 } }), 'altText.name', 'INVALID_VALUE');
  bad(image('not base64 !!'), 'data', 'INVALID_VALUE');
  bad(image(new Uint8Array([1, 2, 3])), 'type', 'INVALID_VALUE');
  bad({ transformation: { width: 1, height: 1 } }, 'data', 'INVALID_VALUE');
  bad(image(PNG, { type: 'tiff' }), 'type', 'INVALID_VALUE');
  assert.throws(() => new Paragraph({ children: [{}] }), e => e.code === 'UNSUPPORTED_OPTION');
});

test('Rust refusals: type against the bytes, size range', async () => {
  const refusal = (run, code, path) => assert.rejects(Packer.toBuffer(doc(run)), e => e.code === code && e.path === path);
  await refusal(new ImageRun(image(PNG, { type: 'jpg' })), 'MediaKindMismatch', '/sections/0/blocks/0/inlines/0/type');
  await refusal(new ImageRun(image(PNG, { transformation: { width: 0, height: 5 } })), 'ValueOutOfRange', '/sections/0/blocks/0/inlines/0/cx');
  await refusal(new ImageRun(image(PNG, { transformation: { width: 5, height: -3 } })), 'ValueOutOfRange', '/sections/0/blocks/0/inlines/0/cy');
});

// Images in a body that has a table (du7 with du8).
const cellDoc = (...runs) => new Document({ sections: [{ children: [
  new Paragraph({ children: [new ImageRun(image(PNG))] }),
  new Table({ rows: [new TableRow({ children: [new TableCell({ children: [new Paragraph({ children: runs })] })] })] }),
] }] });

test('an image in a table cell and one outside the table are both listed and written, in order', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-img-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const d = cellDoc(new TextRun('c'), new ImageRun(image(GIF)));
  assert.deepEqual(toPlan(d, created).media, [{ len: PNG.length }, { len: GIF.length }]);
  assert.deepEqual([...toMedia(d)], [...PNG, ...GIF]);
  const result = await readback(await Packer.toBuffer(d), dir);
  assert.equal(result.shapes.length, 2);
});

test('an image refusal inside a table cell names the cell path and returns no bytes', async () => {
  await assert.rejects(Packer.toBuffer(cellDoc(new ImageRun(image(PNG, { type: 'jpg' })))),
    e => e.code === 'MediaKindMismatch' && e.path === '/sections/0/blocks/1/rows/0/cells/0/blocks/0/inlines/0/type');
});

test('M1 of PR #937 round 2: images and tables in headers and footers read back, each with its own relationship', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-img-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const logo = new Paragraph({ children: [new ImageRun(image(PNG)), new TextRun({ children: [new Tab(), 'Page ', PageNumber.CURRENT] })] });
  const cell = new Table({ rows: [new TableRow({ children: [new TableCell({ children: [new Paragraph({ children: [new ImageRun(image(GIF))] })] })] })] });
  const foot = new Table({ rows: [new TableRow({ children: [new TableCell({ children: [new Paragraph({ children: [new TextRun({ children: ['of ', PageNumber.TOTAL_PAGES] })] })] })] })] });
  const d = new Document({ sections: [{ properties: { titlePage: true }, children: [new Paragraph({ children: [new ImageRun(image(JPG))] })],
    headers: { default: new Header({ children: [logo] }), first: new Header({ children: [new Paragraph({ children: [new ImageRun(image(PNG))] })] }), even: new Header({ children: [cell] }) },
    footers: { default: new Footer({ children: [foot] }) } }] });
  // one media entry per ImageRun across the body and the stories
  assert.equal(toMedia(d).length, 2 * PNG.length + JPG.length + GIF.length);
  assert.equal(toPlan(d, created).media.length, 4);
  const result = await readback(await Packer.toBuffer(d), dir);
  assert.deepEqual(result.shapes, [[px(100), px(50)]]);
  const [header, first, even, footer] = result.storyMedia[0];
  assert.deepEqual(header[0], [PNG.length]);
  assert.equal(header[2].length, 0);
  assert.deepEqual(first[0], [PNG.length]);
  assert.deepEqual([even[0], even[1]], [[GIF.length], 1]);
  assert.deepEqual([footer[0], footer[1], footer[2]], [[], 1, [['of 1']]]);
});
