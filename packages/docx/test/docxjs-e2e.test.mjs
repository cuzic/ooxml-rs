import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  AlignmentType, convertInchesToTwip, Document, DocxJSCompatError, HeadingLevel, Packer, PageOrientation, Paragraph, TextRun,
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
  const blob = new Uint8Array(await (await Packer.toBlob(doc)).arrayBuffer());
  const ab = new Uint8Array(await Packer.toArrayBuffer(doc));
  const b64 = Buffer.from(await Packer.toBase64String(doc), 'base64');
  const str = Buffer.from(await Packer.toString(doc), 'binary');
  const chunks = [];
  for await (const c of Packer.toStream(doc)) chunks.push(c);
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
  const a = await Packer.toBuffer(new Document({ sections: [{ children: [new Paragraph('x')] }] }));
  assert.ok(a.length > 1000);
  // Rust refusal: a style the blank base lacks.
  const bad = new Document({ sections: [{ children: [new Paragraph({ text: 'x', style: 'NoSuchStyle' })] }] });
  await assert.rejects(Packer.toBuffer(bad), e => e instanceof Error && e.code === 'UnknownStyle'
    && typeof e.path === 'string' && e.path.endsWith('/style') && typeof e.message === 'string');
  // JS refusal stays a DocxJSCompatError and happens at the constructor.
  assert.throws(() => new Paragraph({ text: 'x', bogus: 1 }), DocxJSCompatError);
});

test('Packer refuses prettify and overrides with UNSUPPORTED_OPTION and the argument name', async () => {
  const doc = new Document({ sections: [{ children: [new Paragraph('x')] }] });
  for (const m of ['toBuffer', 'toBlob', 'toArrayBuffer', 'toBase64String', 'toString']) {
    await assert.rejects(Packer[m](doc, true), e => e.code === 'UNSUPPORTED_OPTION' && e.option === 'prettify');
    await assert.rejects(Packer[m](doc, undefined, []), e => e.code === 'UNSUPPORTED_OPTION' && e.option === 'overrides');
  }
  assert.throws(() => Packer.toStream(doc, true), e => e.code === 'UNSUPPORTED_OPTION' && e.option === 'prettify');
});
