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

// ADR-0037 acceptance criterion 12: accepted call orders concatenate to p:sldIdLst.
test('sections concatenate to the slide order', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const deck = new PptxGenJS();
  deck.addSlide().addText('before sections');
  deck.addSection({ title: 'Text' });
  deck.addSlide({ sectionTitle: 'Text' }).addText('in Text');
  deck.addSlide().addText('default one');
  deck.addSlide().addText('default two');
  deck.addSection({ title: 'Shapes' });
  deck.addSlide({ sectionTitle: 'Shapes' }).addShape('rect');
  const path = join(dir, 'sections.pptx');
  await writeFile(path, await deck.write({ outputType: 'uint8array' }));
  const { order, sections } = JSON.parse(execFileSync('python3', ['-I', reader, path, '--sections']));
  assert.deepEqual(sections.map(section => section.name), ['Default Section', 'Text', 'Default-1', 'Shapes']);
  assert.deepEqual(sections.flatMap(section => section.slides), order);
  assert.equal(order.length, 5);
  assert.throws(() => deck.addSlide({ sectionTitle: 'Text' }),
    { constructor: PptxGenJSCompatError, code: 'SECTION_ORDER' });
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
