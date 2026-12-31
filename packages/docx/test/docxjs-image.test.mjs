// ImageRun (ADR-0038 M1 unit du8): normalization, refusals and python-docx read-back.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { Document, DocxJSCompatError, ImageRun, Packer, Paragraph, TextRun } from '@ooxml-rs/docx/docxjs';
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
  assert.deepEqual(result.docpr[0], { id: '1', name: 'Picture 1', descr: 'a logo' });
  assert.deepEqual(Object.keys(result.docpr[1]).sort(), ['id', 'name']);
  assert.equal(result.docpr[1].id, '2');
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
