import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  AlignmentType, Bookmark, convertInchesToTwip, Document, DocxJSCompatError, ExternalHyperlink, HeadingLevel, InternalHyperlink, Packer, PageOrientation, PageReference, Paragraph, SequentialIdentifier, TextRun,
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

// ---- du10

const linked = features => new Document({
  ...(features ? { features } : {}),
  sections: [{
    children: [
      new Paragraph({ children: [new Bookmark({ id: 'chapter1', children: [new TextRun('Chapter 1 ')] }), new TextRun('body')] }),
      new Paragraph({
        children: [
          new TextRun('See '),
          new ExternalHyperlink({ link: 'https://example.com/path?q=1&r=2#frag', children: [new TextRun({ text: 'the site', bold: true })] }),
          new TextRun(' and '),
          new InternalHyperlink({ anchor: 'chapter1', children: [new TextRun('chapter 1')] }),
          new TextRun(', page '),
          new PageReference('chapter1', { hyperlink: true }),
          new TextRun(' / '),
          new SequentialIdentifier('Figure'),
        ],
      }),
    ],
  }],
});

test('links, bookmarks, PAGEREF and SEQ read back through python-docx; fields are dirty, settings untouched', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const result = await readback(await Packer.toBuffer(linked()), dir);
  const [first, second] = result.paragraphs;
  assert.deepEqual(first.bookmarks, ['chapter1']);
  assert.equal(first.text, 'Chapter 1 body');
  assert.deepEqual(second.hyperlinks, [
    { text: 'the site', url: 'https://example.com/path?q=1&r=2#frag', fragment: '', address: 'https://example.com/path?q=1&r=2#frag' },
    { text: 'chapter 1', url: '', fragment: 'chapter1', address: '' },
  ]);
  assert.deepEqual(second.fields, [
    { instr: 'PAGEREF "chapter1" \\h', dirty: 'true' },
    { instr: 'SEQ "Figure"', dirty: 'true' },
  ]);
  assert.deepEqual(result.updateFields, []); // settings change only for features.updateFields
  const on = await readback(await Packer.toBuffer(linked({ updateFields: true })), dir);
  assert.deepEqual(on.updateFields, ['true']);
});

test('link refusals from Rust: unknown anchor, duplicate bookmark, reference in an earlier paragraph than its bookmark, no scheme, field before the first text', async () => {
  const para = children => new Document({ sections: [{ children: [new Paragraph({ children })] }] });
  const bm = id => new Bookmark({ id, children: [new TextRun('x')] });
  const rejects = (doc, code, path) => assert.rejects(Packer.toBuffer(doc), e => e.code === code && e.path === path);
  await rejects(para([new InternalHyperlink({ anchor: 'nope', children: [new TextRun('x')] })]), 'UnknownBookmark', '/sections/0/blocks/0/inlines/0');
  await rejects(para([bm('a'), bm('A')]), 'BookmarkExists', '/sections/0/blocks/0/inlines/1/name');
  const two = new Document({ sections: [{ children: [
    new Paragraph({ children: [new TextRun('see '), new PageReference('later')] }),
    new Paragraph({ children: [bm('later')] }),
  ] }] });
  await rejects(two, 'UnknownBookmark', '/sections/0/blocks/0/inlines/1');
  await rejects(para([new PageReference('x'), new TextRun('t'), bm('x')]), 'UnsupportedInUnit', '/sections/0/blocks/0/inlines/0');
  await Packer.toBuffer(para([new TextRun('t'), new PageReference('x'), bm('x')])); // same paragraph: the field is added last
  await rejects(para([new ExternalHyperlink({ link: 'example.com', children: [new TextRun('x')] })]), 'InvalidValue', '/sections/0/blocks/0/inlines/0');
});
