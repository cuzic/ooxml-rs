import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import PptxGenJS, { PptxGenJSCompatError } from '@ooxml-rs/pptx/pptxgenjs';

const reader = fileURLToPath(new URL('./pptxgenjs-readback.py', import.meta.url));
// Source-tree runs can use the package venv. Packed CI runs put python3 on PATH.
const localPython = fileURLToPath(new URL('../.venv/bin/python3', import.meta.url));
const python = existsSync(localPython) ? localPython : 'python3';

test('Wasm writes readable decks through all Node paths', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const deck = new PptxGenJS();
  deck.layout = 'LAYOUT_WIDE';
  deck.title = 'Research & design';
  deck.author = 'Alex';
  const style = { fontSize: 24, color: '123456', bold: true, fill: { color: 'ABCDEF' } };
  deck.addSlide()
    .addText('Heading', { x: 1, y: 2, w: 3, h: 1, ...style })
    .addShape('roundRect', {
      x: 2, y: 4, w: 5, h: 2, fill: { color: 'AABBCC' }, line: { color: '112233', width: 2 },
    })
    .addNotes('Speaker notes');
  const second = deck.addSlide();
  second.hidden = true;
  second.addText([
    { text: 'First', options: { breakLine: true } },
    { text: 'Second', options: { fontSize: 18, color: '654321' } },
  ], { x: 0, y: 1, w: '50%', h: 3, ...style });

  const start = Date.now();
  const bytes = await deck.write({ outputType: 'uint8array' });
  assert.equal(bytes.constructor, Uint8Array);
  const buffer = await deck.write({ outputType: 'nodebuffer' });
  assert.ok(Buffer.isBuffer(buffer));
  const stream = await deck.stream();
  assert.ok(Buffer.isBuffer(stream));
  const fileName = join(dir, 'example');
  assert.equal(await deck.writeFile({ fileName }), fileName + '.pptx');
  const end = Date.now();
  for (const data of [null, bytes, buffer, stream]) {
    const path = join(dir, data ? 'bytes.pptx' : 'example.pptx');
    if (data) await writeFile(path, data);
    const { created, ...result } = JSON.parse(execFileSync(python, ['-I', reader, path]));
    assert.ok(Date.parse(created) >= start - 1000 && Date.parse(created) <= end, created);
    assert.deepEqual(result, {
      size: [12192000, 6858000], title: 'Research & design', author: 'Alex',
      slides: [
        { hidden: false, background: null, slideNumber: null, notes: 'Speaker notes', shapes: [
          { rect: [914400, 1828800, 2743200, 914400], text: 'Heading', fill: 'ABCDEF',
            paragraphs: [[['Heading', 24, '123456', true]]] },
          { rect: [1828800, 3657600, 4572000, 1828800], text: '', fill: 'AABBCC', line: ['112233', 2] },
        ] },
        { hidden: true, background: null, slideNumber: null, notes: null, shapes: [
          { rect: [0, 914400, 6096000, 2743200], text: 'First\nSecond', fill: 'ABCDEF',
            paragraphs: [[['First', 24, '123456', true]], [['Second', 18, '654321', true]]] },
        ] },
      ],
    });
  }
});

test('slide background and slide number read back position and formatting', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const deck = new PptxGenJS();
  deck.addSlide().addText('Plain', { x: 1, y: 1, w: 2, h: 1, fontSize: 24, color: '123456', bold: true });
  const slide = deck.addSlide();
  slide.background = { color: '112233' };
  slide.slideNumber = {
    x: 1, y: 2, w: 3, h: 0.5, align: 'right', bold: true, color: '445566',
    fontFace: 'Arial', fontSize: 14, margin: [1, 2, 3, 4], valign: 'bottom',
  };
  // Upstream writes b="0" for both omitted and explicit non-bold (gen-xml.ts:746).
  deck.addSlide().slideNumber = {};
  deck.addSlide().slideNumber = { bold: false };
  const path = join(dir, 'number.pptx');
  await writeFile(path, await deck.write({ outputType: 'uint8array' }));
  const result = JSON.parse(execFileSync(python, ['-I', reader, path]));
  assert.equal(result.slides[0].background, null);
  assert.equal(result.slides[0].slideNumber, null);
  assert.equal(result.slides[1].background, '112233');
  assert.deepEqual(result.slides[1].slideNumber, {
    rect: [914400, 1828800, 2743200, 457200], text: '2',
    sz: 14, bold: true, b: '1', color: '445566', font: 'Arial',
    eastAsian: 'Arial', complexScript: 'Arial',
    align: 'r', anchor: 'b', insets: [50800, 12700, 25400, 38100],
  });
  for (const i of [2, 3]) {
    const sn = result.slides[i].slideNumber;
    assert.equal(sn.text, String(i + 1));
    assert.equal(sn.bold, false);
    assert.equal(sn.b, '0');
  }
});

test('option refusal is synchronous and Rust errors retain the plan path', async () => {
  const deck = new PptxGenJS();
  const slide = deck.addSlide();
  assert.throws(() => slide.addText('x', { rotate: 10 }),
    { constructor: PptxGenJSCompatError, code: 'UNSUPPORTED_OPTION', option: 'rotate' });
  deck.title = '\0';
  await assert.rejects(deck.write(), {
    constructor: PptxGenJSCompatError, code: 'BUILD',
    path: '/presentation/props/title', rustCode: 'InvalidXmlChar',
  });
});
