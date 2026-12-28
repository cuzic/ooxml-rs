import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const reader = fileURLToPath(new URL('./pptxgenjs-readback.py', import.meta.url));

// The Node entry needs packages/pptx/wasm/*, built by `bash packages/pptx/build.sh`.
// CI's pptx-node job builds it and installs this package into a scratch directory,
// so the tests below must run for real there: detect the build by importing the real
// entry (a ../wasm/ path check would point at the scratch dir's parent and wrongly
// skip). Without the build, skip instead; anything else that breaks the import
// still fails. Under GitHub Actions a missing dependency is a failure, not a skip.
const noSkip = Boolean(process.env.GITHUB_ACTIONS);
let PptxGenJS, PptxGenJSCompatError, wasmSkip = false;
try {
  ({ default: PptxGenJS, PptxGenJSCompatError } = await import('@ooxml-rs/pptx/pptxgenjs'));
} catch (error) {
  const missingFile = error?.code === 'ERR_MODULE_NOT_FOUND' || error?.code === 'ENOENT';
  const missingWasm = missingFile && String(error.url ?? error.message).includes('ooxml_pptx_wasm');
  if (!missingWasm || noSkip) throw error;
  wasmSkip = `wasm is not built (bash packages/pptx/build.sh): ${error.message}`;
}

// The readback script needs python3, and its default mode needs python-pptx
// (CI's pptx-node job installs it into a venv on PATH).
function missingPython() {
  if (noSkip) return false;
  try {
    execFileSync('python3', ['--version'], { stdio: 'ignore' });
  } catch {
    return 'python3 is not available';
  }
  return false;
}
function missingPptxModule() {
  if (noSkip) return false;
  try {
    execFileSync('python3', ['-I', '-c', 'import pptx'], { stdio: 'ignore' });
  } catch {
    return 'python-pptx is not installed';
  }
  return false;
}
const pythonSkip = wasmSkip || missingPython();
const readbackSkip = pythonSkip || missingPptxModule();

test('Wasm writes readable decks through all Node paths', { skip: readbackSkip }, async t => {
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

test('hyperlinks resolve to relationship targets with tooltips', { skip: pythonSkip }, async t => {
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const deck = new PptxGenJS();
  deck.addSlide()
    .addText([{ text: 'Docs', options: { hyperlink: { url: 'https://example.com/docs', tooltip: 'Read the docs' } } }],
      { x: 1, y: 1, w: 3, h: 1 })
    .addText([{ text: 'Next', options: { hyperlink: { slide: 2 } } }], { x: 1, y: 2, w: 3, h: 1 })
    .addShape('rect', { x: 1, y: 3, w: 2, h: 1, hyperlink: { url: 'https://example.com/shape' } })
    .addShape('ellipse', { x: 4, y: 3, w: 2, h: 1, hyperlink: { slide: 2, tooltip: 'Go' } });
  deck.addSlide().addText('Second', { x: 1, y: 1, w: 2, h: 1 });
  const path = join(dir, 'links.pptx');
  await writeFile(path, await deck.write({ outputType: 'uint8array' }));
  const links = JSON.parse(execFileSync('python3', ['-I', reader, path, '--links']));
  assert.deepEqual(links, {
    slides: [
      {
        rels: [
          { type: 'hyperlink', target: 'https://example.com/docs', mode: 'External' },
          { type: 'slide', target: 'slide2.xml', mode: 'Internal' },
          { type: 'hyperlink', target: 'https://example.com/shape', mode: 'External' },
          { type: 'slide', target: 'slide2.xml', mode: 'Internal' },
        ],
        links: [
          { on: 'run', target: 'https://example.com/docs', action: null, tooltip: 'Read the docs' },
          { on: 'run', target: 'ppt/slides/slide2.xml', action: 'ppaction://hlinksldjump', tooltip: null },
          { on: 'shape', target: 'https://example.com/shape', action: null, tooltip: null },
          { on: 'shape', target: 'ppt/slides/slide2.xml', action: 'ppaction://hlinksldjump', tooltip: 'Go' },
        ],
      },
      { rels: [], links: [] },
    ],
  });
  for (const text of ['bad', '', 0]) {
    const bad = new PptxGenJS();
    bad.addSlide().addText([{ text, options: { hyperlink: { slide: 9 } } }]);
    await assert.rejects(bad.write(), {
      constructor: PptxGenJSCompatError, code: 'BUILD',
      path: '/slides/0/objects/0/paragraphs/0/runs/0/link/slide', rustCode: 'LinkSlideNotFound',
    });
  }
});

test('option refusal is synchronous and Rust errors retain the plan path', { skip: wasmSkip }, async () => {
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
