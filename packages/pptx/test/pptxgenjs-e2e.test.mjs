import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import PptxGenJS, { PptxGenJSCompatError } from '@ooxml-rs/pptx/pptxgenjs';

const reader = fileURLToPath(new URL('./pptxgenjs-readback.py', import.meta.url));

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
    .addShape('roundRect', {
      x: 1, y: 1, w: 2, h: 2, rectRadius: 0.5, rotate: 45, flipH: true,
      fill: { color: 'AABBCC' },
      line: { color: '112233', width: 1, dashType: 'dash', beginArrowType: 'triangle', endArrowType: 'oval' },
      shadow: { type: 'outer', blur: 8, offset: 4, angle: 90, opacity: 0.5, color: 'FF0000' },
    })
    .addNotes('Speaker notes');
  const second = deck.addSlide();
  second.hidden = true;
  second.addText([
    { text: 'First', options: { breakLine: true } },
    { text: 'Second', options: { fontSize: 18, color: '654321' } },
  ], { x: 0, y: 1, w: '50%', h: 3, ...style });
  second.addText('Shadowed', {
    x: 0, y: 4, w: 3, h: 1, flipV: true, shadow: { type: 'inner', angle: 0, opacity: 0 }, ...style,
  });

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
    const { created, ...result } = JSON.parse(execFileSync('python3', ['-I', reader, path]));
    assert.ok(Date.parse(created) >= start - 1000 && Date.parse(created) <= end, created);
    assert.deepEqual(result, {
      size: [12192000, 6858000], title: 'Research & design', author: 'Alex',
      slides: [
        { hidden: false, notes: 'Speaker notes', shapes: [
          { rect: [914400, 1828800, 2743200, 914400], text: 'Heading', fill: 'ABCDEF',
            paragraphs: [[['Heading', 24, '123456', true]]] },
          { rect: [1828800, 3657600, 4572000, 1828800], text: '', fill: 'AABBCC', line: ['112233', 2] },
          { rect: [914400, 914400, 1828800, 1828800], text: '', fill: 'AABBCC', line: ['112233', 1],
            rot: 2700000, flipH: true, adj: [['adj', 'val 25000']],
            dash: 'dash', head: 'triangle', tail: 'oval',
            shadow: { type: 'outer', blur: 101600, dist: 50800, dir: 5400000, color: 'FF0000', alpha: 50000 } },
        ] },
        { hidden: true, notes: null, shapes: [
          { rect: [0, 914400, 6096000, 2743200], text: 'First\nSecond', fill: 'ABCDEF',
            paragraphs: [[['First', 24, '123456', true]], [['Second', 18, '654321', true]]] },
          { rect: [0, 3657600, 2743200, 914400], text: 'Shadowed', fill: 'ABCDEF', flipV: true,
            paragraphs: [[['Shadowed', 24, '123456', true]]],
            shadow: { type: 'inner', blur: 101600, dist: 50800, dir: 16200000, color: '000000', alpha: 75000 } },
        ] },
      ],
    });
  }
});

test('option refusal is synchronous and Rust errors retain the plan path', async () => {
  const deck = new PptxGenJS();
  const slide = deck.addSlide();
  assert.throws(() => slide.addText('x', { hyperlink: { url: 'https://example.com' } }),
    { constructor: PptxGenJSCompatError, code: 'UNSUPPORTED_OPTION', option: 'hyperlink' });
  deck.title = '\0';
  await assert.rejects(deck.write(), {
    constructor: PptxGenJSCompatError, code: 'BUILD',
    path: '/presentation/props/title', rustCode: 'InvalidXmlChar',
  });
});
