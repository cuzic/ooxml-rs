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
    const { created, ...result } = JSON.parse(execFileSync('python3', ['-I', reader, path]));
    assert.ok(Date.parse(created) >= start - 1000 && Date.parse(created) <= end, created);
    assert.deepEqual(result, {
      size: [12192000, 6858000], title: 'Research & design', author: 'Alex',
      slides: [
        { hidden: false, notes: 'Speaker notes', shapes: [
          { rect: [914400, 1828800, 2743200, 914400], text: 'Heading', fill: 'ABCDEF',
            paragraphs: [[['Heading', 24, '123456', true]]] },
          { rect: [1828800, 3657600, 4572000, 1828800], text: '', fill: 'AABBCC', line: ['112233', 2] },
        ] },
        { hidden: true, notes: null, shapes: [
          { rect: [0, 914400, 6096000, 2743200], text: 'First\nSecond', fill: 'ABCDEF',
            paragraphs: [[['First', 24, '123456', true]], [['Second', 18, '654321', true]]] },
        ] },
      ],
    });
  }
});

test('paragraph formatting reads back paragraph by paragraph', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-para-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const deck = new PptxGenJS();
  const slide = deck.addSlide();
  const cases = [
    ['Bulleted', { bullet: true }],
    ['Numbered', { bullet: { type: 'number', style: 'romanUcPeriod', startAt: 3 } }],
    ['Pointer', { bullet: { characterCode: '25BA' } }],
    ['NoBullet', { bullet: false }],
    ['Spaced', { paraSpaceBefore: 12, paraSpaceAfter: 6 }],
    ['Tall', { lineSpacing: 28 }],
    ['Wide', { lineSpacingMultiple: 1.5 }],
    ['Tabbed', { tabStops: [{ position: 1 }, { position: 2, alignment: 'r' }] }],
    ['Leveled', { bullet: true, indentLevel: 2 }],
    ['Indented', { indentLevel: 1 }],
  ];
  for (const [value, opts] of cases) {
    slide.addText(value, { x: 1, y: 1, w: 4, h: 1, fontSize: 18, color: '123456', ...opts });
  }
  const path = join(dir, 'para.pptx');
  await writeFile(path, await deck.write({ outputType: 'uint8array' }));
  const shapes = JSON.parse(execFileSync('python3', ['-I', reader, path])).slides[0].shapes;
  assert.deepEqual(shapes.map(shape => shape.text), cases.map(([value]) => value));
  assert.deepEqual(shapes.map(shape => shape.paraProps), [
    [{ bullet: { char: '•' }, marL: 342900, indent: -342900 }],
    [{ bullet: { scheme: 'romanUcPeriod', startAt: 3 }, marL: 342900, indent: -342900 }],
    [{ bullet: { char: '►' }, marL: 342900, indent: -342900 }],
    [{ bullet: 'none', marL: 0, indent: 0 }],
    [{ space_before: 152400, space_after: 76200 }],
    [{ line_spacing: 355600 }],
    [{ line_spacing: 1.5 }],
    [{ tabStops: [{ pos: 914400, algn: 'l' }, { pos: 1828800, algn: 'r' }] }],
    [{ level: 2, bullet: { char: '•' }, marL: 1028700, indent: -342900 }],
    [{ level: 1 }],
  ]);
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
