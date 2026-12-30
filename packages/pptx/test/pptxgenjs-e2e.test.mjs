import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import PptxGenJS, { PptxGenJSCompatError } from '@ooxml-rs/pptx/pptxgenjs';

const reader = fileURLToPath(new URL('./pptxgenjs-readback.py', import.meta.url));

// The read-back tests need python-pptx (pinned in CI's venv by ci-node.sh).
// Where it is not importable the asserts cannot run, so they skip loudly
// instead of failing on ModuleNotFoundError; the asserts themselves are
// unchanged and still run wherever the prerequisite exists.
const havePptx = (() => {
  try {
    execFileSync('python3', ['-I', '-c', 'import pptx'], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
})();
const needsPptx = { skip: !havePptx && 'python-pptx is not importable by python3' };
if (!havePptx) console.warn('pptxgenjs-e2e: skipping read-back tests (no python-pptx)');

test('Wasm writes readable decks through all Node paths', needsPptx, async t => {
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

test('heading tables read back frame, grid, and cell formatting', needsPptx, async t => {
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-table-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const deck = new PptxGenJS();
  deck.layout = 'LAYOUT_WIDE';
  deck.addSlide().addTable(
    [[
      { text: 'Demo title', options: { color: '9F9F9F', margin: 3, border: [null, null, { pt: '1', color: 'CFCFCF' }, null] } },
      { text: 'PptxGenJS', options: { color: '9F9F9F', margin: 3, border: [0, 0, { pt: '1', color: 'CFCFCF' }, 0], align: 'right' } },
    ]],
    { x: 0.5, y: 0.13, colW: [9, 3.33] });
  deck.addSlide().addTable(
    [[
      { text: 'Left', options: { border: [null, { pt: 1, color: 'FF0000' }, null, null] } },
      { text: 'Right', options: { border: [null, null, null, { pt: 1, color: 'FF0000' }] } },
    ]],
    { x: 0.5, y: 0.13, colW: [9, 3.33] });
  const path = join(dir, 'table.pptx');
  await writeFile(path, await deck.write({ outputType: 'uint8array' }));
  const result = JSON.parse(execFileSync('python3', ['-I', reader, path]));
  assert.deepEqual(result.slides[0].shapes[0], {
    rect: [457200, 118872, 9144000, 914400],
    table: {
      grid: [8229600, 3044952], rowHeights: [0],
      cells: [[
        {
          text: 'Demo title', align: [null], margins: [38100, 38100, 38100, 38100],
          borders: { left: 'none', top: 'none', right: 'none', bottom: [12700, 'CFCFCF'] },
          paragraphs: [[['Demo title', 12, '9F9F9F', null]]],
        },
        {
          text: 'PptxGenJS', align: ['r'], margins: [38100, 38100, 38100, 38100],
          borders: { left: 'none', top: 'none', right: 'none', bottom: [12700, 'CFCFCF'] },
          paragraphs: [[['PptxGenJS', 12, '9F9F9F', null]]],
        },
      ]],
    },
  });
  // Both sides of the shared edge read back the coupled line.
  assert.deepEqual(result.slides[1].shapes[0].table.cells[0].map(cell => cell.borders), [
    { left: 'none', top: 'none', right: [12700, 'FF0000'], bottom: 'none' },
    { left: [12700, 'FF0000'], top: 'none', right: 'none', bottom: 'none' },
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

// Read the generated XML even on hosts without python-pptx.
test('heading frame and grid are independent in slide XML', async () => {
  const { default: PizZip } = await import('pizzip');
  const { DOMParser } = await import('@xmldom/xmldom');
  const deck = new PptxGenJS();
  deck.layout = 'LAYOUT_WIDE';
  const slide = deck.addSlide();
  const rows = [['7', 2].map(pt => ({
    text: 'Heading', options: { border: [0, null, { pt, color: 'CFCFCF' }, null] },
  }))];
  slide.addTable(rows, { x: 50, colW: [9, 3.33] })
    .addTable(rows, { x: 150, colW: [100, 150] })
    .addTable(rows, { colW: [150] })
    .addTable(rows);
  const zip = new PizZip(await deck.write({ outputType: 'uint8array' }));
  const xml = new DOMParser().parseFromString(zip.file('ppt/slides/slide1.xml').asText(), 'application/xml');
  const frames = Array.from(xml.getElementsByTagNameNS('*', 'graphicFrame'));
  const values = (frame, tag, key) =>
    Array.from(frame.getElementsByTagNameNS('*', tag), el => Number(el.getAttribute(key)));
  assert.deepEqual(frames.map(f => [
    ...values(f, 'off', 'x'), ...values(f, 'ext', 'cx'), ...values(f, 'ext', 'cy'), values(f, 'gridCol', 'w'),
  ]), [
    [45720000, 9144000, 914400, [8229600, 3044952]],
    [150, 9144000, 914400, [91440000, 150]],
    [457200, 9144000, 914400, [150, 150]],
    [457200, 10972800, 914400, [5486400, 5486400]],
  ]);
  assert.deepEqual(values(frames[0], 'lnB', 'w'), [12700, 25400]);
});
