import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import PptxGenJS, { PptxGenJSCompatError } from '@ooxml-rs/pptx/pptxgenjs';

const reader = fileURLToPath(new URL('./pptxgenjs-readback.py', import.meta.url));

// python-pptx at the repo oracle pin (crates/ooxml-pptx/tests/oracle/requirements.txt).
// CI provides it through a venv first on PATH (test/ci-node.sh); otherwise
// bootstrap `pip install --target` into scratch once per process and hand the
// directory to the reader, which stays plain `python3 -I` either way.
let depsDir = null;
let pythonArgsPromise = null;
function pythonArgs() {
  pythonArgsPromise ??= (async () => {
    try {
      execFileSync('python3', ['-I', '-c', 'import pptx'], { stdio: 'pipe' });
      return [];
    } catch {
      depsDir = await mkdtemp(join(tmpdir(), 'pptxgenjs-deps-'));
      execFileSync('python3', ['-m', 'pip', 'install', '--quiet', '--target', depsDir, 'python-pptx==1.0.2'],
        { stdio: 'pipe', timeout: 300_000 });
      execFileSync('python3', ['-I', '-c', 'import sys; sys.path.insert(0, sys.argv[1]); import pptx', depsDir],
        { stdio: 'pipe' });
      return ['--deps-dir', depsDir];
    }
  })();
  return pythonArgsPromise;
}
after(async () => {
  if (depsDir) await rm(depsDir, { recursive: true, force: true });
});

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
  const py = await pythonArgs();
  for (const data of [null, bytes, buffer, stream]) {
    const path = join(dir, data ? 'bytes.pptx' : 'example.pptx');
    if (data) await writeFile(path, data);
    const { created, rtl, themeFonts, ...result } = JSON.parse(execFileSync('python3', ['-I', reader, path, ...py]));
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

// PptxGenJS v4.0.1 src/pptxgen.ts:194-201,219-226; src/gen-xml.ts:1767-1769,1780-1784
test('rtlMode and theme fonts round-trip through python-pptx', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-rtl-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const py = await pythonArgs();
  const read = async (deck, name) => {
    const path = join(dir, name);
    await writeFile(path, await deck.write({ outputType: 'uint8array' }));
    return JSON.parse(execFileSync('python3', ['-I', reader, path, ...py]));
  };
  const deck = new PptxGenJS();
  deck.rtlMode = true;
  deck.theme = { headFontFace: 'Arial Narrow', bodyFontFace: 'Arial' };
  deck.addSlide().addText('Hello', { x: 1, y: 1, w: 4, h: 1, fontSize: 18, color: '000000' });
  const back = await read(deck, 'rtl-theme.pptx');
  assert.equal(back.rtl, true);
  assert.deepEqual(back.themeFonts, { major: 'Arial Narrow', minor: 'Arial' });

  const plain = new PptxGenJS();
  plain.addSlide().addText('Hi', { x: 1, y: 1, w: 2, h: 1, fontSize: 18, color: '000000' });
  const plainBack = await read(plain, 'plain.pptx');
  assert.equal(plainBack.rtl, false);
  assert.deepEqual(plainBack.themeFonts, { major: 'Calibri Light', minor: 'Calibri' });

  const off = new PptxGenJS();
  off.rtlMode = false;
  off.theme = { headFontFace: 'Arial' };
  off.addSlide();
  const offBack = await read(off, 'off.pptx');
  assert.equal(offBack.rtl, false);
  assert.deepEqual(offBack.themeFonts, { major: 'Arial', minor: 'Calibri' });
});
