import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { inflateRawSync } from 'node:zlib';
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

// ZIP central-directory entries as [name, method] pairs (0 = stored,
// 8 = deflated), parsed without dependencies so the matrix below checks the
// method the real Wasm build wrote for every entry.
function zipMethods(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let eocd = -1;
  for (let i = bytes.byteLength - 22; i >= Math.max(0, bytes.byteLength - 22 - 65535); i--) {
    if (view.getUint32(i, true) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  assert.notEqual(eocd, -1);
  const count = view.getUint16(eocd + 10, true);
  let offset = view.getUint32(eocd + 16, true);
  const methods = [];
  for (let n = 0; n < count; n++) {
    assert.equal(view.getUint32(offset, true), 0x02014b50);
    const method = view.getUint16(offset + 10, true);
    const nameLength = view.getUint16(offset + 28, true);
    const extraLength = view.getUint16(offset + 30, true);
    const commentLength = view.getUint16(offset + 32, true);
    const name = Buffer.from(bytes.subarray(offset + 46, offset + 46 + nameLength)).toString('utf8');
    methods.push([name, method]);
    offset += 46 + nameLength + extraLength + commentLength;
  }
  return methods;
}

async function outputBytes(value, type) {
  switch (type) {
    case 'blob': return new Uint8Array(await value.arrayBuffer());
    case 'arraybuffer': return new Uint8Array(value);
    case 'array': return Uint8Array.from(value);
    case 'base64': return Buffer.from(value, 'base64');
    case 'binarystring':
    case 'string': return Buffer.from(value, 'binary');
    default: return value; // uint8array, nodebuffer
  }
}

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
  const py = await pythonArgs();
  for (const data of [null, bytes, buffer, stream]) {
    const path = join(dir, data ? 'bytes.pptx' : 'example.pptx');
    if (data) await writeFile(path, data);
    const { created, rtl, themeFonts, ...result } = JSON.parse(execFileSync('python3', ['-I', reader, path, ...py]));
    assert.ok(Date.parse(created) >= start - 1000 && Date.parse(created) <= end, created);
    assert.deepEqual(result, {
      size: [12192000, 6858000], title: 'Research & design', author: 'Alex',
      slides: [
        { hidden: false, background: null, slideNumber: null, notes: 'Speaker notes', shapes: [
          { rect: [914400, 1828800, 2743200, 914400], text: 'Heading', fill: 'ABCDEF',
            // src/gen-xml.ts:930-935: no bullet writes marL/indent 0 and buNone.
            paragraphs: [[['Heading', 24, '123456', true]]], paraProps: [{ bullet: 'none', marL: 0, indent: 0 }] },
          { rect: [1828800, 3657600, 4572000, 1828800], text: '', fill: 'AABBCC', line: ['112233', 2] },
          { rect: [914400, 914400, 1828800, 1828800], text: '', fill: 'AABBCC', line: ['112233', 1],
            rot: 2700000, flipH: true, adj: [['adj', 'val 25000']],
            dash: 'dash', head: 'triangle', tail: 'oval',
            shadow: { type: 'outer', blur: 101600, dist: 50800, dir: 5400000, color: 'FF0000', alpha: 50000 } },
        ] },
        { hidden: true, background: null, slideNumber: null, notes: null, shapes: [
          { rect: [0, 914400, 6096000, 2743200], text: 'First\nSecond', fill: 'ABCDEF',
            paragraphs: [[['First', 24, '123456', true]], [['Second', 18, '654321', true]]],
            paraProps: [{ bullet: 'none', marL: 0, indent: 0 }, { bullet: 'none', marL: 0, indent: 0 }] },
          { rect: [0, 3657600, 2743200, 914400], text: 'Shadowed', fill: 'ABCDEF', flipV: true,
            paragraphs: [[['Shadowed', 24, '123456', true]]], paraProps: [{ bullet: 'none', marL: 0, indent: 0 }],
            shadow: { type: 'inner', blur: 101600, dist: 50800, dir: 16200000, color: '000000', alpha: 75000 } },
        ] },
      ],
    });
  }
});

test('heading tables read back frame, grid, and cell formatting', async t => {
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
  const result = JSON.parse(execFileSync('python3', ['-I', reader, path, ...await pythonArgs()]));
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


test('hyperlinks resolve to relationship targets with tooltips', async t => {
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
  const result = JSON.parse(execFileSync('python3', ['-I', reader, path, ...await pythonArgs()]));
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
  const shapes = JSON.parse(execFileSync('python3', ['-I', reader, path, ...await pythonArgs()])).slides[0].shapes;
  assert.deepEqual(shapes.map(shape => shape.text), cases.map(([value]) => value));
  const none = { bullet: 'none', marL: 0, indent: 0 };
  assert.deepEqual(shapes.map(shape => shape.paraProps), [
    [{ bullet: { char: '•' }, marL: 342900, indent: -342900 }],
    [{ bullet: { scheme: 'romanUcPeriod', startAt: 3 }, marL: 342900, indent: -342900 }],
    [{ bullet: { char: '►' }, marL: 342900, indent: -342900 }],
    [{ bullet: 'none', marL: 0, indent: 0 }],
    // src/gen-xml.ts:930-935: a paragraph without a bullet writes marL/indent 0 and buNone.
    [{ space_before: 152400, space_after: 76200, ...none }],
    [{ line_spacing: 355600, ...none }],
    [{ line_spacing: 1.5, ...none }],
    [{ tabStops: [{ pos: 914400, algn: 'l' }, { pos: 1828800, algn: 'r' }], ...none }],
    [{ level: 2, bullet: { char: '•' }, marL: 1028700, indent: -342900 }],
    [{ level: 1, ...none }],
  ]);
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
  // Membership, not only the concatenation: a boundary that never advances still concatenates.
  assert.deepEqual(sections.map(section => section.slides.map(id => order.indexOf(id))), [[0], [1], [2, 3], [4]]);
  assert.throws(() => deck.addSlide({ sectionTitle: 'Text' }),
    { constructor: PptxGenJSCompatError, code: 'SECTION_ORDER' });
});

test('option refusal is synchronous and Rust errors retain the plan path', async () => {
  const deck = new PptxGenJS();
  const slide = deck.addSlide();
  assert.throws(() => slide.addText('x', { glow: { size: 1 } }),
    { constructor: PptxGenJSCompatError, code: 'UNSUPPORTED_OPTION', option: 'glow' });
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
    [457200, 300, 914400, [150, 150]],
    // #990: LAYOUT_WIDE has no _sizeW upstream (src/gen-objects.ts:903, src/gen-utils.ts:41).
    [457200, 0, 914400, [914400, 914400]],
  ]);
  assert.deepEqual(values(frames[0], 'lnB', 'w'), [12700, 25400]);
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

// PptxGenJS v4.0.1 src/pptxgen.ts:552-560; ADR-0037 §6. Every output type with
// compression unspecified, true and false, verified against the real Wasm
// output by reading each ZIP entry's method (8 = deflated, 0 = stored).
test('compression and outputType matrix reaches the real ZIP entries', async t => {
  const deck = new PptxGenJS();
  deck.addSlide().addText('Matrix', { x: 1, y: 1, w: 4, h: 1, fontSize: 18, color: '000000' });
  const stored = 0, deflated = 8;
  // [write input, output type for decoding, expected method]
  const outputs = ['blob', 'uint8array', 'arraybuffer', 'base64', 'binarystring', 'string', 'array', 'nodebuffer'];
  const cases = [
    [undefined, 'blob', deflated], [null, 'blob', deflated], ['', 'blob', deflated],
    ...['blob', 'uint8array', 'arraybuffer', 'base64', 'binarystring', 'string', 'array', 'nodebuffer', 'STREAM']
      .map(type => [type, type === 'STREAM' ? 'nodebuffer' : type, deflated]),
    [{}, 'blob', deflated], [{ outputType: '' }, 'blob', deflated],
    [{ outputType: undefined }, 'blob', deflated],
    ...outputs.map(type => [{ outputType: type }, type, deflated]),
    [{ outputType: 'STREAM' }, 'nodebuffer', deflated],
    [{ compression: true }, 'blob', deflated],
    [{ outputType: '', compression: true }, 'blob', deflated],
    [{ outputType: undefined, compression: true }, 'blob', deflated],
    [{ outputType: 'STREAM', compression: true }, 'nodebuffer', deflated],
    ...outputs.map(type => [{ outputType: type, compression: true }, type, stored]),
    [{ compression: false }, 'blob', stored],
    [{ outputType: '', compression: false }, 'blob', stored],
    [{ outputType: undefined, compression: false }, 'blob', stored],
    [{ outputType: 'STREAM', compression: false }, 'nodebuffer', stored],
    ...outputs.map(type => [{ outputType: type, compression: false }, type, stored]),
  ];
  for (const [input, type, want] of cases) {
    const bytes = await outputBytes(await deck.write(input), type);
    assert.ok(bytes.byteLength > 0, JSON.stringify(input));
    const methods = zipMethods(bytes);
    assert.ok(methods.length > 0, JSON.stringify(input));
    for (const [name, method] of methods) {
      if (name.endsWith('/')) continue; // directory entries stay stored
      assert.equal(method, want, JSON.stringify(input) + ' ' + name);
    }
  }
  for (const [input, want] of [[undefined, deflated], [{ compression: true }, deflated], [{ compression: false }, stored]]) {
    const bytes = input === undefined ? await deck.stream() : await deck.stream(input);
    for (const [name, method] of zipMethods(bytes)) {
      if (name.endsWith('/')) continue;
      assert.equal(method, want, 'stream(' + JSON.stringify(input) + ') ' + name);
    }
  }

  // A stored deck stays a readable deck.
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-stored-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const path = join(dir, 'stored.pptx');
  await writeFile(path, await deck.write({ outputType: 'uint8array', compression: false }));
  const py = await pythonArgs();
  const back = JSON.parse(execFileSync('python3', ['-I', reader, path, ...py]));
  assert.equal(back.slides.length, 1);
  assert.equal(back.slides[0].shapes[0].text, 'Matrix');
});

// ADR-0037 §4 and "Existing-deck tests" (a)-(d), M1 unit 13. The PowerPoint
// deck with two masters and sections is owner-inbox 4; until it exists the
// LibreOffice sections fixture (3 masters) stands in for it.
const fixtureDir = process.env.OOXML_PPTX_FIXTURES
  ?? fileURLToPath(new URL('../../../reference/fixtures/pptx/', import.meta.url));

// M1 unit 10: pictures and image backgrounds through the real Wasm build.
// The reader below needs no python-pptx: it lists the ZIP and inflates parts.
function zipParts(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let eocd = bytes.byteLength - 22;
  while (view.getUint32(eocd, true) !== 0x06054b50) eocd--;
  const parts = new Map();
  let offset = view.getUint32(eocd + 16, true);
  for (let n = view.getUint16(eocd + 10, true); n > 0; n--) {
    const method = view.getUint16(offset + 10, true);
    const size = view.getUint32(offset + 20, true);
    const [nameLength, extraLength, commentLength] = [28, 30, 32].map(at => view.getUint16(offset + at, true));
    const local = view.getUint32(offset + 42, true);
    const name = Buffer.from(bytes.subarray(offset + 46, offset + 46 + nameLength)).toString('utf8');
    const start = local + 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true);
    const raw = bytes.subarray(start, start + size);
    parts.set(name, method === 0 ? Buffer.from(raw) : inflateRawSync(raw));
    offset += 46 + nameLength + extraLength + commentLength;
  }
  return parts;
}

const IMAGES = {
  png: Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==', 'base64'),
  jpeg: Buffer.from([0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 0, 3, 0, 2, 1, 1, 0x11, 0]),
  gif: Buffer.concat([Buffer.from('GIF89a'), Buffer.from([2, 0, 3, 0, 0, 0, 0])]),
};

test('addImage and image backgrounds write PNG, JPEG and GIF media', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-image-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const jpg = join(dir, 'photo.jpg');
  await writeFile(jpg, IMAGES.jpeg);
  const deck = new PptxGenJS();
  const slide = deck.addSlide();
  slide.background = { data: 'image/gif;base64,' + IMAGES.gif.toString('base64') };
  slide.addImage({
    data: 'image/png;base64,' + IMAGES.png.toString('base64'), x: 1, y: 1, w: 2, h: 1, altText: 'Pixel',
    rotate: 15, flipV: true, shadow: { type: 'outer' },
  });
  slide.addImage({ path: jpg, x: 4, y: 1, w: 2, h: 1, objectName: 'Photo' });
  const parts = zipParts(await deck.write({ outputType: 'uint8array' }));
  const xml = parts.get('ppt/slides/slide1.xml').toString();
  assert.equal(xml.match(/<p:pic>/g).length, 2, xml);
  for (const token of [
    'name="Image 0" descr="Pixel"', 'name="Photo" descr="' + jpg + '"', 'rot="900000"', 'flipV="1"',
    '<a:ext cx="1828800" cy="914400"/>', '<a:outerShdw blurRad="101600" dist="50800" dir="16200000"', '<p:bg>',
  ]) assert.ok(xml.includes(token), token + ' in ' + xml);
  const media = [...parts].filter(([name]) => name.startsWith('ppt/media/'));
  assert.deepEqual(media.map(([name]) => name.split('.').pop()).sort(), ['gif', 'jpeg', 'png']);
  for (const [name, bytes] of media) assert.deepEqual(bytes, IMAGES[name.split('.').pop()], name);
});

test('addImage media that is not the declared kind or too large rejects the write', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-image-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const fake = join(dir, 'fake.png');
  await writeFile(fake, Buffer.from('not an image'));
  const huge = join(dir, 'huge.png');
  await writeFile(huge, Buffer.alloc(16 * 1024 * 1024 + 1));
  for (const [options, check] of [
    [{ data: 'image/png;base64,' + Buffer.from('not an image').toString('base64') },
      e => e.code === 'BUILD' && e.rustCode === 'MediaKindMismatch' && e.path === '/media/0/kind' && e.source.startsWith('data:bm90')],
    [{ path: fake }, e => e.code === 'BUILD' && e.rustCode === 'MediaKindMismatch' && e.source === fake],
    [{ path: huge }, e => e.code === 'INVALID_VALUE' && e.value === huge],
    [{ path: join(dir, 'missing.png') }, e => e.code === 'MEDIA_LOAD'],
  ]) {
    const deck = new PptxGenJS();
    deck.addSlide().addImage(options);
    await assert.rejects(deck.write({ outputType: 'uint8array' }), e => e instanceof PptxGenJSCompatError && check(e), JSON.stringify(options));
  }
});

test('addImage writes the kind of the bytes, links pictures', async () => {
  const deck = new PptxGenJS();
  const slide = deck.addSlide();
  // GIF bytes labelled PNG: written as GIF, as upstream writes the bytes as given.
  slide.addImage({ data: 'image/png;base64,' + IMAGES.gif.toString('base64'), hyperlink: { url: 'https://example.com/x', tooltip: 'T' } });
  deck.addSlide().addImage({ data: 'image/png;base64,' + IMAGES.png.toString('base64'), hyperlink: { slide: 1 } });
  const parts = zipParts(await deck.write({ outputType: 'uint8array' }));
  assert.deepEqual([...parts.keys()].filter(n => n.startsWith('ppt/media/')).map(n => n.split('.').pop()).sort(), ['gif', 'png']);
  const one = parts.get('ppt/slides/slide1.xml').toString();
  assert.match(one, /<p:cNvPr [^>]*>\s*<a:hlinkClick r:id="rId\d+" tooltip="T"\/>/, one);
  assert.match(parts.get('ppt/slides/_rels/slide1.xml.rels').toString(), /Target="https:\/\/example.com\/x" TargetMode="External"/);
  assert.match(parts.get('ppt/slides/slide2.xml').toString(), /action="ppaction:\/\/hlinksldjump"/);
  // python-pptx-side readback: the picture's cNvPr carries the link like a shape's.
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-'));
  try {
    const file = join(dir, 'picture-links.pptx');
    await writeFile(file, await deck.write({ outputType: 'uint8array' }));
    const read = JSON.parse(execFileSync('python3', ['-I', reader, file, '--links']));
    assert.deepEqual(read.slides.map(s => s.links), [
      [{ on: 'shape', target: 'https://example.com/x', action: null, tooltip: 'T' }],
      [{ on: 'shape', target: 'ppt/slides/slide1.xml', action: 'ppaction://hlinksldjump', tooltip: null }],
    ]);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
  // An unsafe scheme is refused by the same check as shape links.
  const unsafe = new PptxGenJS();
  unsafe.addSlide().addImage({ data: 'image/png;base64,' + IMAGES.png.toString('base64'), hyperlink: { url: 'javascript:alert(1)' } });
  await assert.rejects(unsafe.write({ outputType: 'uint8array' }), e => e.code === 'BUILD' && e.rustCode === 'UnsafeLinkScheme');
});

// ADR-0037 M1 unit 12. The plan check, the Rust SVG checks and python-pptx's crop_* all see the same file.
test('addImage sizing, rounding and svg read back through python-pptx', async () => {
  const png = 'image/png;base64,' + IMAGES.png.toString('base64');
  const svg = 'image/svg+xml;base64,' + Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"/>').toString('base64');
  const deck = new PptxGenJS();
  const slide = deck.addSlide();
  // The image is 2 x 1 inch; cover into 1 x 1 inch crops 25% from each side.
  slide.addImage({ data: png, objectName: 'cover', x: 1, y: 1, w: 2, h: 1, sizing: { type: 'cover', w: 1, h: 1 } });
  slide.addImage({ data: png, objectName: 'crop', x: 1, y: 1, w: 2, h: 1, sizing: { type: 'crop', x: 0.5, y: 0.25, w: 1, h: 0.5 }, rounding: true });
  slide.addImage({ data: png, objectName: 'wide', w: 2, h: 1, sizing: { type: 'contain', w: 4, h: 1 } });
  for (const type of ['contain', 'cover', 'crop']) {
    slide.addImage({ data: png, objectName: 'large-' + type, w: 2, h: 1, sizing: { type, w: 3, h: 2 } });
  }
  slide.addImage({ data: svg, objectName: 'vector', x: 4, y: 1, w: 2, h: 1, rounding: true });
  const parts = zipParts(await deck.write({ outputType: 'uint8array' }));
  const xml = parts.get('ppt/slides/slide1.xml').toString();
  assert.match(xml, /<a:srcRect l="25000" t="0" r="25000" b="0"\/>/, xml);
  assert.match(xml, /<asvg:svgBlip [^>]*r:embed="rId\d+"/, xml);
  // Node keeps upstream's fixed fallback PNG (IMG_BROKEN, 100 x 119) behind the svg.
  const fallbacks = [...parts].filter(([name]) => name.startsWith('ppt/media/') && name.endsWith('.png'));
  assert.ok(fallbacks.some(([, bytes]) => bytes.readUInt32BE(16) === 100 && bytes.readUInt32BE(20) === 119));
  assert.equal([...parts.keys()].filter(name => name.endsWith('.svg')).length, 1);
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-'));
  try {
    const file = join(dir, 'pictures.pptx');
    await writeFile(file, await deck.write({ outputType: 'uint8array' }));
    const read = JSON.parse(execFileSync('python3', ['-I', reader, file, '--pictures', ...await pythonArgs()]));
    const pic = (name) => read[0].find(p => p.name === name);
    assert.deepEqual([pic('cover').crop, pic('cover').prst, pic('cover').size], [[0.25, 0, 0.25, 0], 'rect', [914400, 914400]]);
    assert.deepEqual([pic('crop').crop, pic('crop').prst, pic('crop').size], [[0.25, 0.25, 0.25, 0.25], 'ellipse', [914400, 457200]]);
    assert.deepEqual(pic('wide').crop, [-0.5, 0, -0.5, 0]);
    assert.deepEqual(pic('large-contain').crop, [0, -0.16667, 0, -0.16667]);
    assert.deepEqual(pic('large-cover').crop, [0.125, 0, 0.125, 0]);
    assert.deepEqual(pic('large-crop').crop, [0, 0, -0.5, -1]);
    assert.deepEqual([pic('vector').prst, pic('vector').svg, pic('vector').image], ['ellipse', 1, 'image/png']);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test('addImage svg refused by Rust leaves no output', async () => {
  for (const svg of [
    '<!DOCTYPE svg [<!ENTITY x SYSTEM "file:///etc/passwd">]><svg xmlns="http://www.w3.org/2000/svg">&x;</svg>',
    '<svg xmlns="http://www.w3.org/2000/svg"><image href="https://example.test/a.png"/></svg>',
    '<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>',
    // ADR-0037 §2: data: references are refused; a local #fragment href and url(#id) are refused too.
    '<svg xmlns="http://www.w3.org/2000/svg"><image href="data:image/png;base64,AAAA"/></svg>',
    '<svg xmlns="http://www.w3.org/2000/svg"><defs><g id="a"/></defs><use href="#a"/></svg>',
    '<svg xmlns="http://www.w3.org/2000/svg"><rect style="fill:url(#a)"/></svg>',
  ]) {
    const deck = new PptxGenJS();
    deck.addSlide().addImage({ data: 'image/svg+xml;base64,' + Buffer.from(svg).toString('base64') });
    await assert.rejects(deck.write({ outputType: 'uint8array' }),
      e => e instanceof PptxGenJSCompatError && e.code === 'BUILD' && e.rustCode === 'UnsupportedImage' && e.path === '/slides/0/objects/0/svg', svg);
  }
});

const listed = ['[Content_Types].xml', 'ppt/presentation.xml', 'ppt/_rels/presentation.xml.rels', 'docProps/app.xml'];

for (const [name, open] of [
  ['poi/sample.pptx', pres => pres.addSlide().addText('Loaded', { x: 1, y: 1, w: 4, h: 1 }).addNotes('n')],
  ['libreoffice/slide-sections.pptx', pres => pres
    .addSlide({ layoutPart: '/ppt/slideLayouts/slideLayout1.xml', sectionTitle: 'section-demo' })
    .addText('Joined', { x: 1, y: 1, w: 4, h: 1 })],
]) {
  // The installed-tarball run (ci-node.sh) has no repository around it: skip there;
  // the same checks run natively in crates/ooxml-pptx-wasm/tests/load.rs.
  test('load ' + name + ': locality and byte-identical no-op', { skip: !existsSync(fixtureDir) }, async () => {
    const base = new Uint8Array(await readFile(join(fixtureDir, name)));
    const copy = Uint8Array.from(base);
    // (c) a plan that adds nothing builds the base bytes.
    const same = await (await PptxGenJS.load(base)).write('uint8array');
    assert.deepEqual(same, base);
    // (a) and (c) only the listed parts change; core.xml and the themes are untouched.
    const pres = await PptxGenJS.load(base);
    open(pres);
    const out = await pres.write('uint8array');
    const [before, after] = [zipParts(base), zipParts(out)];
    for (const [part, data] of before) {
      if (!listed.includes(part)) assert.ok(data.equals(after.get(part)), part);
    }
    assert.ok([...after.keys()].some(part => !before.has(part) && /^ppt\/slides\/slide\d+\.xml$/.test(part)));
    // (d) a build refused in Rust returns no bytes; the input is unchanged.
    const refused = await PptxGenJS.load(base);
    open(refused);
    refused.addSlide({ layoutPart: '/ppt/slideLayouts/slideLayout1.xml', ...(name.includes('sections') ? { sectionTitle: 'section-demo' } : {}) })
      .addText('bad \u0001', { x: 1, y: 1, w: 1, h: 1 });
    await assert.rejects(refused.write('uint8array'), error => error.code === 'BUILD' && error.rustCode === 'InvalidXmlChar');
    assert.deepEqual(base, copy);
  });
}

test('load refuses a different slide size and the theme at assignment', { skip: !existsSync(fixtureDir) }, async () => {
  const base = new Uint8Array(await readFile(join(fixtureDir, 'poi/sample.pptx')));
  const pres = await PptxGenJS.load(base);
  pres.layout = 'LAYOUT_4x3';
  assert.throws(() => { pres.layout = 'LAYOUT_WIDE'; }, error => error.code === 'INVALID_VALUE');
  assert.throws(() => { pres.theme = { headFontFace: 'Arial' }; }, error => error.code === 'INVALID_VALUE');
  assert.deepEqual(await pres.write('uint8array'), base);
});

test('defineSlideMaster creates a layout on blank and loaded decks', async () => {
  const fresh = new PptxGenJS();
  fresh.addSlide().addText('Original');
  const base = await fresh.write('uint8array');
  for (const pres of [new PptxGenJS(), await PptxGenJS.load(base)]) {
    pres.defineSlideMaster({ title: 'Custom', background: { color: '112233' }, slideNumber: { x: 1, y: 1, fontSize: 12 },
      objects: [{ text: { text: 'Fixed' } }, { image: { data: 'data:image/png;base64,' + IMAGES.png.toString('base64'), w: 1, h: 1 } },
        { placeholder: { options: { name: 'topic', type: 'body', w: '50%', h: 1 }, text: 'Prompt' } }] });
    pres.addSlide({ masterName: 'Custom' }).addText('Filled', { placeholder: 'topic' });
    const parts = zipParts(await pres.write('uint8array'));
    const layout = parts.get('ppt/slideLayouts/slideLayout12.xml').toString();
    for (const token of ['Custom', 'Fixed', '112233', 'topic', 'Prompt', 'sldNum', 'p:pic']) assert.ok(layout.includes(token), token);
    const loaded = parts.has('ppt/slides/slide2.xml');
    const slide = parts.get(loaded ? 'ppt/slides/slide2.xml' : 'ppt/slides/slide1.xml').toString();
    assert.match(slide, /Filled/);
    assert.match(slide, /slidenum/);
    const changed = new Set(['[Content_Types].xml', 'docProps/app.xml', 'ppt/presentation.xml',
      'ppt/_rels/presentation.xml.rels', 'ppt/slideMasters/slideMaster1.xml',
      'ppt/slideMasters/_rels/slideMaster1.xml.rels']);
    if (loaded) for (const [name, bytes] of zipParts(base)) {
      if (!changed.has(name)) assert.deepEqual(parts.get(name), bytes, name);
    }
  }
});

// src/gen-xml.ts:930-935 (PR #962 round 2 M1): on a master with bullets, a
// defineSlideMaster placeholder gets upstream's buNone and zero indents, and
// an existing placeholder of the loaded deck keeps inheriting the bullet.
test('defineSlideMaster placeholders write buNone, loaded placeholders inherit bullets', async () => {
  const { default: PizZip } = await import('pizzip');
  const zip = new PizZip(await new PptxGenJS().write('uint8array'));
  const master = 'ppt/slideMasters/slideMaster1.xml';
  const xml = zip.file(master).asText();
  const bulleted = xml.replace(/(<p:bodyStyle><a:lvl1pPr)(.*?)<a:buNone\/>/s,
    '$1 marL="228600" indent="-228600"$2<a:buFont typeface="Arial"/><a:buChar char="&#8226;"/>');
  assert.notEqual(bulleted, xml);
  zip.file(master, bulleted);
  const pres = await PptxGenJS.load(zip.generate({ type: 'uint8array' }));
  pres.addSlide({ layoutPart: '/ppt/slideLayouts/slideLayout2.xml' }).addText('Kept', { placeholder: { idx: 1 } });
  pres.defineSlideMaster({ title: 'Custom', objects: [{ placeholder: { options: { name: 'topic', type: 'body', w: '50%', h: 1 } } }] });
  pres.addSlide({ masterName: 'Custom' }).addText('Defined', { placeholder: 'topic' });
  const parts = zipParts(await pres.write('uint8array'));
  const para = text => {
    const slide = [...parts].find(([name, data]) => /^ppt\/slides\/slide\d+\.xml$/.test(name) && data.includes(text))[1].toString();
    return slide.match(new RegExp(`<a:p>(?:(?!</a:p>).)*${text}`, 's'))[0];
  };
  assert.doesNotMatch(para('Kept'), /buNone|marL|indent/);
  assert.match(para('Defined'), /<a:pPr(?=[^>]*marL="0")(?=[^>]*indent="0")[^>]*><a:buNone\/>/);
  assert.match(parts.get(master).toString(), /buChar/);
});

// PR #903 M1: SVG, crop and rounding on a layout image; an SVG Rust refuses leaves no output.
test('defineSlideMaster image accepts svg, sizing and rounding', async () => {
  const svg = 'image/svg+xml;base64,' + Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"/>').toString('base64');
  const deck = new PptxGenJS();
  deck.defineSlideMaster({ title: 'Vec', objects: [{ image: { data: svg, x: 1, y: 1, w: 2, h: 1, rounding: true, sizing: { type: 'cover', w: 1, h: 1 } } }] });
  deck.addSlide({ masterName: 'Vec' });
  const layout = zipParts(await deck.write('uint8array')).get('ppt/slideLayouts/slideLayout12.xml').toString();
  for (const token of ['<asvg:svgBlip', 'prst="ellipse"', '<a:srcRect l="25000" t="0" r="25000" b="0"']) assert.ok(layout.includes(token), token);
  const bad = new PptxGenJS();
  const evil = 'image/svg+xml;base64,' + Buffer.from('<svg xmlns="http://www.w3.org/2000/svg"><script>1</script></svg>').toString('base64');
  bad.defineSlideMaster({ title: 'Bad', objects: [{ image: { data: evil } }] });
  bad.addSlide({ masterName: 'Bad' });
  await assert.rejects(bad.write('uint8array'), e => e instanceof PptxGenJSCompatError && e.rustCode === 'UnsupportedImage');
});

test('defineSlideMaster inherits, overrides and clears slide numbers independently', async () => {
  const pres = new PptxGenJS();
  pres.defineSlideMaster({ title: 'Numbered', slideNumber: { color: '123456' } });
  const add = () => pres.addSlide({ masterName: 'Numbered' });
  assert.deepEqual(add().slideNumber, { color: '123456' });
  const override = add();
  override.slideNumber = { color: 'ABCDEF' };
  assert.deepEqual(override.slideNumber, { color: 'ABCDEF' });
  const clear = add();
  clear.slideNumber = null;
  assert.equal(clear.slideNumber, null);
  const parts = zipParts(await pres.write('uint8array'));
  const slide = n => parts.get('ppt/slides/slide' + n + '.xml').toString();
  assert.match(slide(1), /slidenum/);
  assert.match(slide(1), /123456/);
  assert.match(slide(2), /slidenum/);
  assert.match(slide(2), /ABCDEF/);
  assert.doesNotMatch(slide(3), /slidenum/);
});

test('defineSlideMaster resolves body idx before and after load, skipping master indices', async () => {
  const { default: Zip } = await import('pizzip');
  const zip = new Zip(await new PptxGenJS().write('uint8array'));
  const master = 'ppt/slideMasters/slideMaster1.xml';
  const xml = zip.file(master).asText();
  zip.file(master, xml.replace(/idx="1"/, 'idx="10"'));
  for (const [pres, idx] of [[new PptxGenJS(), 10], [await PptxGenJS.load(zip.generate({ type: 'uint8array' })), 11]]) {
    pres.defineSlideMaster({ title: 'Slots', objects: [{ placeholder: { options: { name: 'topic', type: 'body', w: 2, h: 1 } } }] });
    const fill = deck => deck.addSlide({ masterName: 'Slots' }).addText('Filled', { placeholder: { type: 'body', idx } });
    fill(pres);
    const bytes = await pres.write('uint8array');
    const loaded = await PptxGenJS.load(bytes);
    fill(loaded);
    const parts = zipParts(await loaded.write('uint8array'));
    for (const n of [1, 2]) assert.match(parts.get('ppt/slides/slide' + n + '.xml').toString(), /Filled/);
  }
});

test('a rejected non-text placeholder fill leaves the slide writable with or without a prompt', async () => {
  for (const text of ['', 'Prompt']) {
    const pres = new PptxGenJS();
    pres.defineSlideMaster({ title: 'Photo', objects: [
      { placeholder: { text, options: { name: 'photo', type: 'pic', w: 2, h: 1 } } },
    ] });
    const slide = pres.addSlide({ masterName: 'Photo' });
    for (const placeholder of ['photo', { type: 'pic', idx: 10 }]) {
      assert.throws(() => slide.addText('Rejected', { placeholder }), { code: 'UNSUPPORTED_OPTION' });
    }
    slide.addText('Accepted');
    const xml = zipParts(await pres.write('uint8array')).get('ppt/slides/slide1.xml').toString();
    assert.match(xml, /Accepted/);
    assert.doesNotMatch(xml, /Rejected/);
  }
});

test('M2 table spans, heights, fills, formatting and links reach the package', async () => {
  const { default: PizZip } = await import('pizzip');
  const deck = new PptxGenJS();
  deck.addSlide().addTable([
    [{ text: [
      { text: 'next', options: { hyperlink: { slide: 2 }, bold: true } },
      { text: 'web', options: { hyperlink: { url: 'https://example.org/' }, italic: true, fontSize: 18 } },
    ], options: { colspan: 2, rowspan: 2, fill: 'ABCDEF', valign: 'bottom' } }, 'top'],
    ['last'],
  ], { w: 6, h: 2, rowH: [0.25, 0.5], fontSize: 14, fontFace: 'Arial', color: '112233',
    align: 'right', margin: 3, fill: { color: 'accent1' }, valign: 'middle', border: { pt: 2 } });
  deck.addSlide();
  const zip = new PizZip(await deck.write({ outputType: 'uint8array' }));
  const xml = zip.file('ppt/slides/slide1.xml').asText();
  for (const token of ['cx="5486400"', 'cy="1828800"', 'w="1828800"', 'h="228600"', 'h="457200"',
    'gridSpan="2"', 'rowSpan="2"', 'hMerge=', 'vMerge=', 'anchor="b"', 'anchor="ctr"', 'ABCDEF', 'accent1',
    'sz="1400"', 'sz="1800"', 'Arial', '112233', 'algn="r"', 'marL="38100"', 'w="25400"', 'last', 'next', 'web']) {
    assert.ok(xml.includes(token), token);
  }
  assert.equal(xml.match(/<a:hlinkClick\b/g).length, 2);
  const rels = zip.file('ppt/slides/_rels/slide1.xml.rels').asText();
  assert.match(rels, /slide2\.xml/);
  assert.ok(rels.includes('https://example.org/'));
});

test('M2 table paragraphs and alpha reach slide XML', async () => {
  const deck = new PptxGenJS();
  deck.addSlide().addTable([[{ text: [
    { text: 'first', options: { align: 'center', bullet: true, hyperlink: { slide: 1 }, breakLine: true } },
    { text: 'second', options: { align: 'right', bullet: { type: 'number' } } },
  ], options: { fill: { color: 'ABCDEF', transparency: 25 } } }]]);
  const xml = zipParts(await deck.write('uint8array')).get('ppt/slides/slide1.xml').toString();
  assert.match(xml, /algn="ctr".*?buChar.*?hlinkClick.*?first.*?algn="r".*?buAutoNum.*?arabicPeriod.*?second/s);
  assert.match(xml, /ABCDEF".*?<a:alpha val="75000"/s);
});

test('M2 empty linked cells validate against the loaded deck', async () => {
  const source = new PptxGenJS();
  source.addSlide();
  const base = await source.write('uint8array');
  const copy = Uint8Array.from(base);
  for (const text of ['', '\n', [{ text: '', options: { hyperlink: { slide: 99 } } }]]) {
    const deck = await PptxGenJS.load(base);
    deck.addSlide().addTable([[{ text, options: text.length && Array.isArray(text) ? {} : { hyperlink: { slide: 99 } } }]]);
    await assert.rejects(deck.write(), { code: 'BUILD', rustCode: 'LinkSlideNotFound',
      path: '/slides/0/objects/0/rows/0/cells/0/paragraphs/0/runs/0/link/slide' });
    assert.deepEqual(base, copy);
  }
  // PR #1009 round 2 M1: an empty run array writes `<a:p><a:endParaRPr/></a:p>` and no link, as
  // upstream (src/gen-xml.ts:1340-1342), so its cell hyperlink is neither written nor checked.
  const deck = await PptxGenJS.load(base);
  deck.addSlide().addTable([[{ text: [], options: { hyperlink: { slide: 99 } } }]]);
  const parts = zipParts(await deck.write('uint8array'));
  assert.deepEqual(base, copy);
  const xml = parts.get('ppt/slides/slide2.xml').toString();
  assert.match(xml, /<a:txBody><a:bodyPr\/><a:lstStyle\/><a:p><a:endParaRPr lang="en-US"\/><\/a:p><\/a:txBody>/);
  assert.doesNotMatch(xml, /hlinkClick/);
  assert.doesNotMatch(parts.get('ppt/slides/_rels/slide2.xml.rels').toString(), /relationships\/slide"/);
});

// Owner decision 2027-01-01 (ADR-0037 M2 unit 1): keys upstream ignores in tables (table level; a cell's or run's `underline: true`) are refused at the
// call, and a refused call leaves a loaded deck byte-identical (§5).
test('M2 table-level italic, underline: true and hyperlink are refused on a loaded deck', async () => {
  const source = new PptxGenJS();
  source.addSlide().addText('Base');
  const deck = await PptxGenJS.load(await source.write('uint8array'));
  const slide = deck.addSlide();
  const before = await deck.write('uint8array');
  for (const [key, value] of [['italic', true], ['underline', true], ['hyperlink', { url: 'https://example.com/' }], ['hyperlink', { slide: 1 }]]) {
    assert.throws(() => slide.addTable([['a']], { x: 1, y: 1, colW: [2], [key]: value }),
      { code: 'UNSUPPORTED_OPTION', api: 'slide.addTable', option: key });
  }
  for (const [rows, option] of [[[[{ text: 'a', options: { underline: true } }]], 'rows[0][0].options.underline'],
    [[[{ text: [{ text: 'a', options: { underline: true } }] }]], 'rows[0][0].text[0].options.underline']]) {
    assert.throws(() => slide.addTable(rows, { x: 1, y: 1, colW: [2] }), { code: 'UNSUPPORTED_OPTION', api: 'slide.addTable', option });
  }
  assert.deepEqual(await deck.write('uint8array'), before);
});

test('demo table color constants and dashed horizontal edges reach XML', async () => {
  const { default: PizZip } = await import('pizzip');
  const pptx = new PptxGenJS();
  pptx.addSlide().addTable([['Borders 2!']], {
    fill: pptx.SchemeColor.background2, color: pptx.colors.TEXT2,
    border: [{ type: 'dash', color: pptx.colors.ACCENT1, pt: 2 }, null,
      { type: 'dash', color: pptx.colors.ACCENT6, pt: 5 }, null],
  });
  const zip = new PizZip(await pptx.write({ outputType: 'uint8array' }));
  const xml = zip.file('ppt/slides/slide1.xml').asText();
  assert.match(xml, /<a:rPr[^>]*><a:solidFill><a:schemeClr val="tx2"/);
  assert.match(xml, /<a:solidFill><a:schemeClr val="bg2"[^]*?<\/a:tcPr>/);
  for (const [side, width, color] of [['T', 25400, 'accent1'], ['B', 63500, 'accent6']]) {
    const line = xml.split('<a:ln' + side)[1].split('</a:ln' + side + '>')[0];
    assert.ok(line.includes('w="' + width + '"'));
    assert.ok(line.includes('<a:schemeClr val="' + color + '"'));
    assert.match(line, /<a:prstDash val="sysDash"/);
  }
  // src/gen-xml.ts:361: an edge without a border is written in full with w="0".
  assert.match(xml, /<a:lnL w="0" cap="flat" cmpd="sng" algn="ctr"><a:noFill\/><\/a:lnL>/);
  assert.match(xml, /<a:lnR w="0" cap="flat" cmpd="sng" algn="ctr"><a:noFill\/><\/a:lnR>/);
});

test('M2 multiline table run followed by another run writes three XML paragraphs', async () => {
  const { default: PizZip } = await import('pizzip');
  const pptx = new PptxGenJS();
  pptx.addSlide().addTable([[{ text: [{ text: 'A\nB' }, { text: 'C' }] }]]);
  const zip = new PizZip(await pptx.write('uint8array'));
  const xml = zip.file('ppt/slides/slide1.xml').asText();
  const paragraphs = Array.from(xml.matchAll(/<a:p\b[^>]*>(.*?)<\/a:p>/gs),
    ([, p]) => Array.from(p.matchAll(/<a:t>(.*?)<\/a:t>/gs), m => m[1]));
  assert.deepEqual(paragraphs, [['A'], ['B'], ['C']]);
});

test('M2 table cells ending in a newline write without error', async () => {
  const { default: PizZip } = await import('pizzip');
  const pptx = new PptxGenJS();
  pptx.addSlide().addTable([['A\nB\n', { text: [{ text: 'C\nD\n' }] }]]);
  const zip = new PizZip(await pptx.write('uint8array'));
  const xml = zip.file('ppt/slides/slide1.xml').asText();
  const paragraphs = Array.from(xml.matchAll(/<a:p\b[^>]*>(.*?)<\/a:p>/gs),
    ([, p]) => Array.from(p.matchAll(/<a:t>(.*?)<\/a:t>/gs), m => m[1]));
  assert.deepEqual(paragraphs, [['A'], ['B'], ['C'], ['D']]);
});

test('M2 autoPage writes the repeated headers and body rows to the expected slides', async () => {
  const { default: PizZip } = await import('pizzip');
  const deck = new PptxGenJS();
  // v4.0.1 src/gen-tables.ts:194-214,342-346,421-463. Three lines fit
  // initially, then two body lines plus the two uncharged header rows.
  deck.addSlide().addTable([...'ABCDEFGH'].map(value => [value]), {
    w: 1, h: 1.65, margin: 0, autoPage: true, autoPageRepeatHeader: true,
    autoPageHeaderRows: 2, autoPageSlideStartY: 0.7,
  });
  const zip = new PizZip(await deck.write('uint8array'));
  const slides = zip.file(/^ppt\/slides\/slide\d+\.xml$/).sort((a, b) => a.name.localeCompare(b.name));
  assert.deepEqual(slides.map(slide => Array.from(slide.asText().matchAll(/<a:tr\b[^>]*>(.*?)<\/a:tr>/gs),
    ([, row]) => row.match(/<a:t>(.*?)<\/a:t>/s)?.[1])), ['ABC', 'ABDE', 'ABFG', 'ABH'].map(s => [...s]));
});

test('autoPage validates numeric run links against the completed deck', async () => {
  const source = new PptxGenJS();
  source.addSlide();
  const base = await source.write('uint8array');
  const copy = Uint8Array.from(base);
  const deck = await PptxGenJS.load(base);
  deck.addSlide().addTable([[{ text: [
    { text: 42, options: { hyperlink: { slide: 99 } } },
  ] }]], { autoPage: true });
  await assert.rejects(deck.write(), { code: 'BUILD', rustCode: 'LinkSlideNotFound',
    path: '/slides/0/objects/0/rows/0/cells/0/paragraphs/0/runs/0/link/slide' });
  assert.deepEqual(base, copy);
});

test('autoPage keeps the cell link a numeric run inherits next to an overriding string run', async () => {
  const source = new PptxGenJS();
  source.addSlide();
  const base = await source.write('uint8array');
  const copy = Uint8Array.from(base);
  const deck = await PptxGenJS.load(base);
  deck.addSlide().addTable([[{ options: { hyperlink: { slide: 99 } }, text: [
    { text: 42 },
    { text: 'ok', options: { hyperlink: { slide: 1 } } },
  ] }]], { autoPage: true });
  await assert.rejects(deck.write(), { code: 'BUILD', rustCode: 'LinkSlideNotFound' });
  assert.deepEqual(base, copy);
});

test('autoPage padding does not revive an overridden cell link on any page', async () => {
  const { default: PizZip } = await import('pizzip');
  const source = new PptxGenJS();
  source.addSlide();
  const deck = await PptxGenJS.load(await source.write('uint8array'));
  const linked = { options: { hyperlink: { slide: 99 } } };
  deck.addSlide().addTable([
    [{ ...linked, text: [{ text: 42, options: { hyperlink: { slide: 1 } } }] }, 'a'],
    [{ ...linked, text: [{ text: 'b', options: { hyperlink: { slide: 1 } } }] }, 'c\nd\ne\nf'],
  ], { w: 2, h: 1.65, margin: 0, colW: [1, 1], autoPage: true });
  const zip = new PizZip(await deck.write('uint8array'));
  assert.equal(zip.file(/^ppt\/slides\/slide\d+\.xml$/).length, 3);
  // The continuation slide holds e and f; its padded cell has no run.
  assert.deepEqual(Array.from(zip.file('ppt/slides/slide3.xml').asText().matchAll(/<a:t>(.*?)<\/a:t>/gs), m => m[1]), ['e', 'f']);
});
