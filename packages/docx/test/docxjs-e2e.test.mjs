import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  AlignmentType, convertInchesToTwip, Document, DocxJSCompatError, HeadingLevel, LevelFormat, Packer, PageOrientation, Paragraph, TextRun,
} from '@ooxml-rs/docx/docxjs';

const reader = fileURLToPath(new URL('./docxjs-readback.py', import.meta.url));
// A missing Wasm build fails the import above; this suite is never skipped.
const readback = async (bytes, dir) => {
  const path = join(dir, 'out.docx');
  await writeFile(path, bytes);
  return JSON.parse(execFileSync('python3', ['-I', reader, path]));
};

const sample = () => new Document({
  creator: 'Alex', title: 'Report & plan', subject: 'S',
  sections: [{
    properties: { page: { size: { orientation: PageOrientation.LANDSCAPE }, margin: { top: convertInchesToTwip(1), left: 1000 } } },
    children: [
      new Paragraph({ text: 'Report', heading: HeadingLevel.HEADING_1 }),
      new Paragraph({
        alignment: AlignmentType.CENTER,
        children: [
          new TextRun({ text: 'Hello', bold: true, color: '#FF0000', size: 28 }),
          new TextRun({ text: ' world', italics: true, strike: true, underline: { type: 'single' } }),
        ],
      }),
    ],
  }],
});

test('Packer output reads back through python-docx on every Node path', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const start = Date.now();
  const doc = sample();
  const buffer = await Packer.toBuffer(doc);
  assert.ok(Buffer.isBuffer(buffer));
  const blobObj = await Packer.toBlob(doc);
  assert.equal(blobObj.type, 'application/vnd.openxmlformats-officedocument.wordprocessingml.document');
  const blob = new Uint8Array(await blobObj.arrayBuffer());
  const ab = new Uint8Array(await Packer.toArrayBuffer(doc));
  const b64 = Buffer.from(await Packer.toBase64String(doc), 'base64');
  const str = Buffer.from(await Packer.toString(doc), 'binary');
  const chunks = [];
  for await (const c of Packer.toStream(doc)) { assert.ok(Buffer.isBuffer(c)); chunks.push(c); }
  const stream = Buffer.concat(chunks);
  for (const bytes of [buffer, blob, ab, b64, str, stream]) {
    assert.equal(bytes[0], 0x50); // PK
    const { core: { created, ...core }, ...result } = await readback(bytes, dir);
    assert.ok(Date.parse(created) >= start - 2000 && Date.parse(created) <= Date.now() + 1000, created);
    assert.deepEqual(core, { title: 'Report & plan', author: 'Alex', subject: 'S' });
    assert.deepEqual(result.page, [16838 * 635, 11906 * 635, 'LANDSCAPE', 1440 * 635, 1440 * 635, 1440 * 635, 1000 * 635]);
    assert.deepEqual(result.paragraphs.map(p => [p.style, p.align, p.text]),
      [['Heading 1', null, 'Report'], ['Normal', 'CENTER', 'Hello world']]);
    assert.deepEqual(result.paragraphs[1].runs, [
      { text: 'Hello', b: true, i: null, u: null, strike: null, size: 14, color: 'FF0000' },
      { text: ' world', b: null, i: true, u: true, strike: true, size: null, color: null },
    ]);
  }
});

test('same plan, same bytes apart from the clock; refusals are Errors with code, path, message', async () => {
  const same = () => new Document({ sections: [{ children: [new Paragraph('x')] }] });
  const a = await Packer.toBuffer(same());
  assert.ok(a.length > 1000);
  // Same plan and same second: identical bytes. Date is pinned so the test cannot straddle a second.
  const RealDate = Date;
  globalThis.Date = class extends RealDate { constructor(...x) { super(...(x.length ? x : ['2026-12-29T00:00:00.123Z'])); } };
  try {
    assert.deepEqual(await Packer.toBuffer(same()), await Packer.toBuffer(same()));
  } finally { globalThis.Date = RealDate; }
  // Rust refusal: a style the blank base lacks.
  const bad = new Document({ sections: [{ children: [new Paragraph({ text: 'x', style: 'NoSuchStyle' })] }] });
  await assert.rejects(Packer.toBuffer(bad), e => e instanceof Error && e.code === 'UnknownStyle'
    && typeof e.path === 'string' && e.path.endsWith('/style') && typeof e.message === 'string');
  // JS refusal stays a DocxJSCompatError and happens at the constructor.
  assert.throws(() => new Paragraph({ text: 'x', bogus: 1 }), DocxJSCompatError);
});

test('Packer accepts the values upstream treats as not set', async () => {
  const doc = new Document({ sections: [{ children: [new Paragraph('x')] }] });
  for (const m of ['toBuffer', 'toBlob', 'toArrayBuffer', 'toBase64String', 'toString']) {
    for (const args of [[false], [''], [undefined, []], [false, undefined], ['', []]]) await Packer[m](doc, ...args);
  }
  for await (const _ of Packer.toStream(doc, false, [])) { /* drained */ }
});

test('Packer refuses prettify and overrides with UNSUPPORTED_OPTION and the argument name', async () => {
  const doc = new Document({ sections: [{ children: [new Paragraph('x')] }] });
  for (const m of ['toBuffer', 'toBlob', 'toArrayBuffer', 'toBase64String', 'toString']) {
    await assert.rejects(Packer[m](doc, true), e => e.code === 'UNSUPPORTED_OPTION' && e.option === 'prettify');
    await assert.rejects(Packer[m](doc, 'x'), e => e.code === 'UNSUPPORTED_OPTION' && e.option === 'prettify');
    await assert.rejects(Packer[m](doc, undefined, [{ path: 'a', data: 'b' }]), e => e.code === 'UNSUPPORTED_OPTION' && e.option === 'overrides');
  }
  assert.throws(() => Packer.toStream(doc, true), e => e.code === 'UNSUPPORTED_OPTION' && e.option === 'prettify');
});

test('numbering round trip resolves concrete lists, levels and marker formats', async () => {
  const reference = 'chapters';
  const levels = [
    { level: 0, format: LevelFormat.DECIMAL, text: '%1.', start: 5 },
    { level: 1, format: LevelFormat.LOWER_ROMAN, text: '%2)', style: { run: { bold: true }, paragraph: { indent: { left: '1in' } } } },
  ];
  const item = options => new Paragraph({ text: 'item', numbering: { reference, level: 1, ...options } });
  const children = [item({ level: 0 }), item({ custom: true }), item({ restart: true }), item({ instance: 0 }),
    item(), new Paragraph({ text: 'bullet', bullet: { level: 2 } })];
  const doc = new Document({ numbering: { config: [{ reference, levels }] }, sections: [{ children }] });
  const bytes = await Packer.toBuffer(doc);
  const out = JSON.parse(execFileSync('python3', ['-I', reader, '-'], { input: bytes }));
  assert.deepEqual(out.lists, [[1], [5, 1], [5, 1]]);
  assert.deepEqual(out.paragraphs.map(p => p.list), [
    [2, 0, 'decimal'], [2, 1, 'lowerRoman'], [3, 1, 'lowerRoman'], [2, 1, 'lowerRoman'], [3, 1, 'lowerRoman'], [1, 2, 'bullet'],
  ]);
  assert.deepEqual(out.paragraphs.map(p => p.style), ['List Paragraph', 'Normal', 'List Paragraph', 'List Paragraph', 'List Paragraph', 'List Paragraph']);
  assert.deepEqual(out.paragraphs[1].marker, [true, '1440']);
});

test('each concrete instance restarts every configured level in numbering.xml', async () => {
  const reference = 'steps';
  const levels = [{ level: 0, text: '%1.' }, { level: 1, text: '%2.', start: 7 }];
  for (const [requests, count] of [
    [[{}, { instance: 0 }], 1],
    [[{}, { instance: 2, restart: true }, {}, { instance: 2 }], 2],
    [[{}, { restart: true }, {}, { instance: 0 }, { restart: true }], 3],
  ]) {
    const children = requests.map(r => new Paragraph({ numbering: { reference, level: 0, ...r } }));
    const doc = new Document({ numbering: { config: [{ reference, levels }] }, sections: [{ children }] });
    const input = await Packer.toBuffer(doc);
    const out = JSON.parse(execFileSync('python3', ['-I', reader, '-'], { input }));
    // The normalized blank already carries upstream's level-0 bullet override.
    assert.deepEqual(out.lists, [[1], ...Array.from({ length: count }, () => [1, 7])]);
  }
});

test('numbering XML uses marker alignments and leaves highlighting to text', async () => {
  const reference = 'markers';
  const levels = [AlignmentType.JUSTIFIED, AlignmentType.THAI_DISTRIBUTE, AlignmentType.CENTER, AlignmentType.END]
    .map((alignment, level) => ({ level, alignment, text: '%1', style: { run: { bold: true, highlight: 'yellow' } } }));
  const children = levels.map(({ level }) => new Paragraph({
    numbering: { reference, level }, children: [new TextRun({ text: 'item', highlight: 'yellow' })],
  }));
  const doc = new Document({ numbering: { config: [{ reference, levels }] }, sections: [{ children }] });
  const input = await Packer.toBuffer(doc);
  const { paragraphs } = JSON.parse(execFileSync('python3', ['-I', reader, '-'], { input }));
  assert.deepEqual(paragraphs.map(p => p.markerAlignment), ['left', 'left', 'center', 'right']);
  for (const p of paragraphs) {
    assert.equal(p.markerHighlight, false);
    assert.deepEqual(p.textHighlights, ['yellow']);
  }
});
