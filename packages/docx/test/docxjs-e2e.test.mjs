import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  Header, Footer, PageNumber, SectionType, NumberFormat, AlignmentType, convertInchesToTwip, Document, DocxJSCompatError, HeadingLevel, Packer, PageOrientation, Paragraph, TextRun,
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

test('two sections with first, even and default headers and footers', async () => {
  const header = (...labels) => new Header({ children: labels.map(t => new Paragraph(t)) });
  const footer = t => new Footer({ children: [new Paragraph(t)] });
  const pages = new Paragraph({ children: [new TextRun({ children: [
    'Page ', PageNumber.CURRENT, '/', PageNumber.TOTAL_PAGES, ' in ', PageNumber.TOTAL_PAGES_IN_SECTION,
  ] })] });
  const doc = new Document({ evenAndOddHeaderAndFooters: true, sections: [
    { children: [new Paragraph('A')], properties: { titlePage: true, column: { count: 2, separate: true },
      page: { pageNumbers: { start: 5, formatType: NumberFormat.UPPER_ROMAN } } },
      headers: { default: header('head', 'line'), first: new Header({ children: [pages, new Paragraph('intro')] }), even: header('left') },
      footers: { default: new Footer({ children: [pages, new Paragraph('tail')] }), first: footer('start'), even: footer('end') } },
    { children: [new Paragraph('B')], properties: { type: SectionType.ODD_PAGE, page: { size: { orientation: PageOrientation.LANDSCAPE } } },
      headers: { default: header('second') }, footers: { even: footer('other') } },
  ] });
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-sections-'));
  try {
    const result = await readback(await Packer.toBuffer(doc), dir);
    assert.equal(result.even, true);
    assert.deepEqual(result.paragraphs.map(p => p.text), ['A', 'B']);
    assert.deepEqual(result.sections, [
      ['NEW_PAGE', true, 'PORTRAIT', [['head', 'line'], ['Page 1/1 in 1', 'intro'], ['left'], ['Page 1/1 in 1', 'tail'], ['start'], ['end']]],
      ['ODD_PAGE', false, 'LANDSCAPE', [['second'], ['Page 1/1 in 1', 'intro'], ['left'], ['Page 1/1 in 1', 'tail'], ['start'], ['other']]],
    ]);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test('page field at a section break before a populated or empty section', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-break-'));
  try {
    for (const children of [[new Paragraph('next')], []]) {
      const page = new Paragraph({ children: [new TextRun({ children: [PageNumber.CURRENT] })] });
      const doc = new Document({ sections: [{ children: [page] }, { children }] });
      const result = await readback(await Packer.toBuffer(doc), dir);
      assert.equal(result.sections.length, 2);
      assert.deepEqual(result.paragraphs.map(p => p.text), ['1', children.length ? 'next' : '']);
    }
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
