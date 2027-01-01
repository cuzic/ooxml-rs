import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  Table, TableCell, TableRow, AlignmentType, BorderStyle, Bookmark, convertInchesToTwip, Document, DocxJSCompatError, ExternalHyperlink, HeadingLevel, InternalHyperlink, LeaderType, LevelFormat, Packer, PageOrientation, PageReference, Paragraph,
  SequentialIdentifier, ShadingType, TabStopPosition, TabStopType, TextRun, TableOfContents, StyleLevel,
  Header, Footer, PageNumber, SectionType, NumberFormat, FootnoteReferenceRun, EndnoteReferenceRun,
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

test('du5 styles and du10 links combine: one Hyperlink style, the link run unstyled, DefaultParagraphFont kept', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const doc = new Document({
    styles: { default: { hyperlink: { run: { color: 'FF0000' } } }, characterStyles: [{ id: 'Mine', name: 'Mine', run: { bold: true } }] },
    features: { updateFields: true },
    sections: [{ children: [new Paragraph({ children: [
      new ExternalHyperlink({ link: 'https://example.com/', children: [new TextRun('x')] }), new SequentialIdentifier('Figure')] })] }],
  });
  const file = join(dir, 'a.docx');
  await writeFile(file, await Packer.toBuffer(doc));
  const xml = name => execFileSync('unzip', ['-p', file, name]).toString();
  const styles = xml('word/styles.xml');
  assert.equal((styles.match(/w:styleId="Hyperlink"/g) ?? []).length, 1);
  assert.equal((styles.match(/w:styleId="DefaultParagraphFont"/g) ?? []).length, 1);
  assert.ok(styles.includes('w:styleId="Mine"') && styles.includes('FF0000'));
  assert.ok(!xml('word/document.xml').includes('w:rStyle'));
});

test('link refusals from Rust: unknown anchor, duplicate bookmark, no scheme, field before the first text', async () => {
  const para = children => new Document({ sections: [{ children: [new Paragraph({ children })] }] });
  const bm = id => new Bookmark({ id, children: [new TextRun('x')] });
  const rejects = (doc, code, path) => assert.rejects(Packer.toBuffer(doc), e => e.code === code && e.path === path);
  await rejects(para([new InternalHyperlink({ anchor: 'nope', children: [new TextRun('x')] })]), 'UNKNOWN_BOOKMARK', '/sections/0/blocks/0/inlines/0');
  await rejects(para([bm('a'), bm('A')]), 'BOOKMARK_EXISTS', '/sections/0/blocks/0/inlines/1/name');
  const two = new Document({ sections: [{ children: [
    new Paragraph({ children: [new TextRun('see '), new PageReference('later')] }),
    new Paragraph({ children: [bm('later')] }),
  ] }] });
  await Packer.toBuffer(two); // references resolve against the whole plan
  await rejects(para([new PageReference('x'), new TextRun('t'), bm('x')]), 'UnsupportedInUnit', '/sections/0/blocks/0/inlines/0');
  await Packer.toBuffer(para([new TextRun('t'), new PageReference('x'), bm('x')])); // same paragraph: the field is added last
  await rejects(para([new ExternalHyperlink({ link: 'example.com', children: [new TextRun('x')] })]), 'InvalidValue', '/sections/0/blocks/0/inlines/0');
});

test('#959: links and page references cross the body and the notes', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const bm = id => new Bookmark({ id, children: [new TextRun('x')] });
  const make = (body, note) => new Document({
    sections: [{ children: [new Paragraph({ children: [new TextRun('a'), new FootnoteReferenceRun(1)] }), new Paragraph({ children: body })] }],
    footnotes: { 1: { children: [new Paragraph({ children: note })] } },
  });
  const file = join(dir, 'a.docx');
  await writeFile(file, await Packer.toBuffer(make(
    [new TextRun('t'), new InternalHyperlink({ anchor: 'inNote', children: [new TextRun('go')] }), new TextRun('u'), new PageReference('inNote'), bm('inBody')],
    [new TextRun('n'), bm('inNote'), new TextRun('m'), new InternalHyperlink({ anchor: 'inBody', children: [new TextRun('back')] })])));
  const xml = name => execFileSync('unzip', ['-p', file, name]).toString();
  assert.ok(xml('word/document.xml').includes('w:anchor="inNote"') && xml('word/document.xml').includes('PAGEREF "inNote"'));
  assert.ok(xml('word/footnotes.xml').includes('w:name="inNote"') && xml('word/footnotes.xml').includes('w:anchor="inBody"'));
  const rejects = (doc, path) => assert.rejects(Packer.toBuffer(doc), e => e.code === 'BOOKMARK_EXISTS' && e.path === path);
  await rejects(make([bm('d')], [bm('D')]), '/footnotes/0/blocks/0/inlines/0/name');
  await assert.rejects(Packer.toBuffer(make([new PageReference('nope')], [new TextRun('y')])), e => e.code === 'UNKNOWN_BOOKMARK');
});

test('du4: run and paragraph formats read back through python-docx, the rest through the XML', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const border = { style: BorderStyle.SINGLE, size: 4, space: 1, color: 'FF0000' };
  const doc = new Document({
    sections: [{
      children: [
        new Paragraph({
          alignment: AlignmentType.LEFT, bidirectional: true, widowControl: false, outlineLevel: 2, thematicBreak: true,
          border: { top: border, bottom: { style: BorderStyle.DOUBLE } }, shading: { type: ShadingType.CLEAR, fill: 'CCCCCC' },
          tabStops: [{ type: TabStopType.RIGHT, position: TabStopPosition.MAX, leader: LeaderType.DOT }],
          leftTabStop: 720,
          children: [
            new TextRun({ text: 'Caps', allCaps: true, bold: true, italics: false, size: 24, characterSpacing: 20, kern: 16, language: { value: 'en-US', eastAsia: 'ja-JP' } }),
            new TextRun({ text: 'Small', smallCaps: true, doubleStrike: true, border, shading: { type: ShadingType.PERCENT_25, fill: 'FFFF00' } }),
            new TextRun({ text: 'Sup', superScript: true, sizeComplexScript: 30 }),
            new TextRun({ text: 'Sub', subScript: true, font: { ascii: 'Arial', eastAsia: 'MS Gothic', hAnsi: 'Times New Roman', cs: 'Tahoma' } }),
          ],
        }),
        new Paragraph({ text: 'plain' }),
      ],
    }],
  });
  const { extra } = await readback(await Packer.toBuffer(doc), dir);
  const [first, second] = extra;
  // written as given: tabStops, then leftTabStop (properties.ts:480-496)
  assert.deepEqual(first.tabs, [[9026, 'RIGHT', 'DOTS'], [720, 'LEFT', 'SPACES']]);
  assert.equal(first.widow, false);
  assert.deepEqual(first.runs.map(r => [r.caps, r.small_caps, r.dstrike, r.sup, r.sub, r.size]), [
    [true, null, null, null, null, 12], [null, true, true, null, null, null], [null, null, null, true, false, null], [null, null, null, false, true, null], // python-docx: a set vertAlign reads the other as false
  ]);
  for (const needle of [
    '<w:bidi/>', '<w:jc w:val="right"/>', '<w:widowControl w:val="0"/>', '<w:outlineLvl w:val="2"/>',
    '<w:top w:val="single" w:sz="4" w:space="1" w:color="FF0000"/>', '<w:bottom w:val="single" w:sz="6" w:space="1" w:color="auto"/>',
    '<w:shd w:val="clear" w:color="auto" w:fill="CCCCCC"/>',
    '<w:spacing w:val="20"/>', '<w:kern w:val="16"/>', '<w:bCs/>', '<w:iCs w:val="0"/>', '<w:szCs w:val="24"/>', '<w:szCs w:val="30"/>', 'w:eastAsia="ja-JP"', '<w:lang ',
    '<w:bdr w:val="single" w:sz="4" w:space="1" w:color="FF0000"/>', '<w:shd w:val="pct25" w:color="auto" w:fill="FFFF00"/>',
    'w:ascii="Arial"', 'w:hAnsi="Times New Roman"', 'w:eastAsia="MS Gothic"', 'w:cs="Tahoma"',
  ]) assert.ok(first.xml.includes(needle), needle + ' in ' + first.xml);
  assert.deepEqual(second.tabs, []);
  assert.equal(second.widow, null);
  assert.ok(!second.xml.includes('w:pBdr'));
});

test('du4: a Rust refusal of a format value is an Error with code and path, and no bytes', async () => {
  const bad = new Document({ sections: [{ children: [new Paragraph({ outlineLevel: 10, text: 'x' })] }] });
  await assert.rejects(Packer.toBuffer(bad), e => e.code === 'ValueOutOfRange' && e.path === '/sections/0/blocks/0/pPr/outlineLvl');
  const run = new Document({ sections: [{ children: [new Paragraph({ children: [new TextRun({ text: 'x', border: { style: 'single', size: 97 } })] })] }] });
  await assert.rejects(Packer.toBuffer(run), e => e.code === 'ValueOutOfRange' && e.path === '/sections/0/blocks/0/inlines/0/rPr/bdr/sz');
});

test('style precedence, displaced TOC and retained defaults survive packing', async () => {
  const doc = new Document({
    sections: [{ children: [new Paragraph({ text: 'Item', style: 'Entry' })] }],
    styles: {
      default: { document: { run: { size: 24 } }, heading2: { run: { bold: true } }, heading3: { run: { size: 42 } } },
      paragraphStyles: [{ id: 'Normal', name: 'Body', basedOn: 'Normal', next: 'Normal', link: '' },
        { id: 'Custom', name: 'Custom', basedOn: 'Custom', next: 'Custom', link: '' },
        { id: 'Heading3', name: 'Old' },
        { id: 'Heading3', name: 'Final', run: { italics: true } },
        { id: 'Entry', name: 'toc 2', basedOn: 'Normal', next: 'Normal', link: 'Glyph', quickFormat: true }],
      characterStyles: [{ id: 'DefaultParagraphFont', name: 'Base font' },
        { id: 'Glyph', name: 'Glyph', link: 'Entry', run: { bold: true } }],
    },
  });
  execFileSync('python3', ['-I', '-c', `
import io, sys, zipfile, docx
from docx.oxml.ns import qn
data = io.BytesIO(sys.stdin.buffer.read())
with zipfile.ZipFile(data) as z:
    xml = z.read("word/styles.xml").upper()
    if b"<!DOCTYPE" in xml or b"<!ENTITY" in xml:
        raise ValueError("unsafe styles")
d = docx.Document(data)
styles = {s.style_id: s for s in d.styles}
for key in ('Normal', 'Custom'):
    element = styles[key].element
    assert element.find(qn('w:basedOn')) is None and element.find(qn('w:link')) is None
    assert element.find(qn('w:next')).get(qn('w:val')) == key
assert styles["Heading1"].font.size.pt == 16
assert styles["Heading2"].font.bold and styles["Heading2"].font.size is None
assert styles["Heading3"].name == "Final" and styles["Heading3"].font.italic and styles["Heading3"].font.size is None
assert "TOC2" not in styles and d.paragraphs[0].style.style_id == "Entry"
assert styles["TOC3"].paragraph_format.left_indent.twips == 480
assert styles["Entry"].base_style.name == "Body" and styles["Entry"].next_paragraph_style.name == "Body"
assert styles["Entry"].quick_style and styles["Glyph"].font.bold
assert styles["Entry"].element.find(qn("w:link")).get(qn("w:val")) == "Glyph"
assert {k for k,s in styles.items() if s.element.get(qn("w:default")) in ("true","1")} == {"Normal","DefaultParagraphFont","TableNormal"}
`], { input: await Packer.toBuffer(doc) });
});

test('TOC links to the selected heading with dirty TOC and PAGEREF fields', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true }));
  const body = async children => (await readback(await Packer.toBuffer(new Document({ sections: [{ children }] })), dir)).body;
  const heading = new Paragraph({ text: 'First', heading: HeadingLevel.HEADING_1 });
  const xml = await body([new Paragraph('Before'), new TableOfContents('Contents', {
    hyperlink: true, headingStyleRange: '1-1', stylesWithLevels: [new StyleLevel('Display Name', 3)],
  }), heading, new Paragraph({ text: 'Excluded', heading: HeadingLevel.HEADING_2 })]);
  const sdt = xml.match(/<w:sdt>[\s\S]*?<\/w:sdt>/)[0];
  // the heading paragraph (its _Toc bookmark) comes after the SDT, not just the entry text inside it
  assert.ok(xml.indexOf('Before') < xml.indexOf(sdt) && xml.indexOf('<w:bookmarkStart') > xml.indexOf(sdt) + sdt.length);
  assert.ok(sdt.includes('<w:alias w:val="Contents"') && sdt.includes('w:docPartGallery w:val="Table of Contents"'));
  assert.ok(sdt.includes(String.raw`TOC \h \o "1-1" \t "Display Name,3"`));
  assert.ok(sdt.includes('First') && !sdt.includes('Excluded'));
  const names = [...xml.matchAll(/<w:bookmarkStart[^>]*w:name="(_Toc\d+)"/g)].map(m => m[1]);
  assert.equal(names.length, 1);
  assert.ok(sdt.includes('w:anchor="' + names[0] + '"') && sdt.includes('PAGEREF ' + names[0]));
  assert.equal(sdt.match(/<w:fldChar(?=[^>]*w:fldCharType="begin")(?=[^>]*w:dirty="true")/g)?.length, 2);
  const cached = await body([heading, new TableOfContents('', { hyperlink: true,
    cachedEntries: [{ title: 'Manual', level: 2, page: 42, href: 'Book' }] })]);
  assert.ok(cached.includes('Manual') && cached.includes('>42<') && cached.includes('w:anchor="Book"'));
  assert.ok(!cached.includes('_Toc') && !cached.includes('PAGEREF'));
});

test('TOC instruction text is exact for all 16 switches and each tabLeader', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true }));
  const body = async toc => (await readback(await Packer.toBuffer(new Document({ sections: [{ children: [toc] }] })), dir)).body;
  const all = {
    captionLabel: 'A', entriesFromBookmark: 'Book', captionLabelIncludingNumbers: 'C', sequenceAndPageNumbersSeparator: '-',
    tcFieldIdentifier: 'F', hyperlink: true, tcFieldLevelRange: '1-2', pageNumbersEntryLevelsRange: '2-3',
    headingStyleRange: '1-4', entryAndPageNumberSeparator: '/', seqFieldIdentifierForPrefix: 'S',
    stylesWithLevels: [new StyleLevel('X', 2)], useAppliedParagraphOutlineLevel: true, preserveTabInEntries: true,
    preserveNewLineInEntries: true, hideTabAndPageNumbersInWebView: true,
  };
  const xml = await body(new TableOfContents('T', all));
  const instr = [...xml.matchAll(/<w:instrText[^>]*>([^<]*)</g)].map(m => m[1].trim());
  assert.deepEqual(instr.filter(i => i.startsWith('TOC')),
    [String.raw`TOC \a "A" \b "Book" \c "C" \d "-" \f "F" \h \l "1-2" \n "2-3" \o "1-4" \p "/" \s "S" \t "X,2" \u \w \x \z`]);
  for (const [type, leader] of [['dot', 'dot'], ['hyphen', 'hyphen'], ['middleDot', 'middleDot'], ['underscore', 'underscore'], ['none', 'none']]) {
    const x = await body(new TableOfContents('T', { cachedEntries: [{ title: 'E', level: 1, page: 1 }], tabLeader: type }));
    assert.ok(x.includes('w:leader="' + leader + '"'), type);
    for (const other of ['dot', 'hyphen', 'middleDot', 'underscore', 'none'].filter(o => o !== leader))
      assert.ok(!x.includes('w:leader="' + other + '"'), type + ' vs ' + other);
  }
});

test('python-docx reads table widths, mixed spans, nested blocks and trailing paragraphs', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const row = (...children) => new TableRow({ children, height: { value: 300, rule: 'atLeast' }, tableHeader: true });
  const cell = (text, options = {}) => new TableCell({ children: [new Paragraph(text)], ...options });
  const nested = new Table({ rows: [row(cell('inside'))] });
  const children = ['auto', 'nil', 'dxa', 'pct'].map(type => new Table({
    width: { type, size: type === 'pct' ? 50 : 6000 }, columnWidths: [1000, 2000, 3000], layout: 'fixed',
    margins: { left: 30 }, alignment: 'center', indent: { type: 'dxa', size: 20 },
    rows: [
      row(cell('A', { columnSpan: 2, rowSpan: 2, shading: { fill: 'aabbcc' }, verticalAlign: 'bottom',
        borders: { top: { style: 'dashed' } }, margins: { right: 80 } }), cell('B', { rowSpan: 2 })),
      row(),
      row(cell('C', { columnSpan: 2 }), new TableCell({ children: [
        new Paragraph({ children: [new TextRun({ text: 'D', bold: true })] }), nested,
      ] })),
    ],
  }));
  children.splice(1, 0, new Paragraph('between'));
  const result = await readback(await Packer.toBuffer(new Document({ sections: [{ children }] })), dir);
  assert.deepEqual(result.paragraphs.map(p => p.text), ['between', '']);
  assert.deepEqual(result.tables.map(t => t.width), [['auto', '6000'], ['nil', '0'], ['dxa', '6000'], ['pct', '2500']]);
  for (const table of result.tables) {
    assert.deepEqual(table.grid, [1000, 2000, 3000]);
    assert.deepEqual(table.cells, [['A', 'A', 'B'], ['A', 'A', 'B'], ['C', 'C', 'D\n']]);
    assert.deepEqual(table.spans, [[2, 1], [2, 1], [2, 1]]);
    assert.deepEqual(table.bold, ['D']);
    assert.equal(table.nested.length, 1);
    assert.deepEqual(table.nested[0].cells, [['inside']]);
    assert.deepEqual(table.nested[0].grid, [3000]);
  }
});

test('a new table-only body has no leading paragraph and one trailing paragraph', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const table = new Table({ rows: [new TableRow({ children: [
    new TableCell({ children: [new Paragraph('cell')] }),
  ] })] });
  for (const children of [[table], [table, table]]) {
    const result = await readback(await Packer.toBuffer(new Document({ sections: [{ children }] })), dir);
    assert.deepEqual(result.blocks, [...children.map(() => 'tbl'), 'p', 'sectPr']);
    assert.deepEqual(result.paragraphs.map(p => p.text), ['']);
  }
});

test('M1: cell paragraphs keep lists, links and bookmarks; a TOC and a bookmark work after a table', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const numbering = { config: [{ reference: 'n', levels: [{ level: 0, format: LevelFormat.DECIMAL, text: '%1.' }] }] };
  const cell = (...children) => new TableCell({ children });
  const table = new Table({ rows: [new TableRow({ children: [
    cell(new Paragraph({ text: 'first', numbering: { reference: 'n', level: 0 } }),
      new Paragraph({ children: [new InternalHyperlink({ anchor: 'later', children: [new TextRun('jump')] })] })),
    cell(new Paragraph({ children: [new ExternalHyperlink({ link: 'https://example.com/', children: [new TextRun('site')] })] })),
  ] })] });
  const heading = new Paragraph({ text: 'Chapter', heading: HeadingLevel.HEADING_1 });
  const target = new Paragraph({ children: [new Bookmark({ id: 'later', children: [new TextRun('target')] })] });
  const doc = new Document({ numbering, sections: [{ children: [
    new Paragraph({ text: 'top', numbering: { reference: 'n', level: 0 } }), table, new TableOfContents('Contents'), target, heading,
  ] }] });
  const result = await readback(await Packer.toBuffer(doc), dir);
  const xml = result.body;
  const cells = xml.split('<w:tc>').slice(1).map(c => c.slice(0, c.indexOf('</w:tc>')));
  assert.equal(cells.length, 2);
  assert.ok(cells[0].includes('<w:numPr>') && cells[0].includes('w:anchor="later"') && cells[0].includes('jump'));
  assert.ok(cells[1].includes('<w:hyperlink') && cells[1].includes('site') && !cells[1].includes('<w:numPr>'));
  // the TOC follows the table and precedes the paragraph it was written before
  const tocAt = xml.indexOf('<w:sdt>');
  assert.ok(xml.indexOf('</w:tbl>') < tocAt && tocAt < xml.indexOf('w:name="later"'));
  assert.ok(xml.slice(tocAt, xml.indexOf('</w:sdt>')).includes('Chapter'));
  assert.ok(xml.indexOf('</w:tbl>') < xml.indexOf('w:name="later"'));
  assert.equal(xml.match(/<w:numPr>/g).length, 2);
  assert.deepEqual(result.blocks.filter(b => b === 'tbl' || b === 'sdt').length, 2);
});

test('m4: a cell keeps its paragraphs, nested table and neighbours in plan order', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const inner = new Table({ rows: [new TableRow({ children: [new TableCell({ children: [new Paragraph('inner')] })] })] });
  const cell = (...children) => new TableCell({ children });
  const outer = new Table({ rows: [new TableRow({ children: [
    cell(new Paragraph('a1'), new Paragraph('a2'), inner), cell(new Paragraph('b1'), new Paragraph('b2')), cell(new Paragraph('c')),
  ] })] });
  const result = await readback(await Packer.toBuffer(new Document({ sections: [{ children: [new Paragraph('before'), outer, new Paragraph('after')] }] })), dir);
  assert.deepEqual(result.paragraphs.map(p => p.text), ['before', 'after']);

  assert.deepEqual(result.tables[0].nested[0].cells, [['inner']]);
  const text = result.body.match(/<w:t(?: [^>]*)?>([^<]*)<\/w:t>/g).map(t => t.replace(/<[^>]*>/g, ''));
  assert.deepEqual(text, ['before', 'a1', 'a2', 'inner', 'b1', 'b2', 'c', 'after']);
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
      ['NEW_PAGE', true, 'PORTRAIT', [['head', 'line'], ['Page / in ', 'intro'], ['left'], ['Page / in ', 'tail'], ['start'], ['end']]],
      ['ODD_PAGE', false, 'LANDSCAPE', [['second'], ['Page / in ', 'intro'], ['left'], ['Page / in ', 'tail'], ['start'], ['other']]],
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
      assert.deepEqual(result.paragraphs.map(p => p.text), ['', children.length ? 'next' : '']);
    }
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test('lists, links, bookmarks, a table and a TOC work in a later section and a list in no header', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-later-'));
  try {
    const doc = new Document({
      numbering: { config: [{ reference: 'n', levels: [{ level: 0, format: LevelFormat.DECIMAL, text: '%1.' }] }] },
      sections: [
        { children: [new Paragraph('first'), new TableOfContents('Contents', { hyperlink: true, headingStyleRange: '1-3' })] },
        { children: [
          new Paragraph({ numbering: { reference: 'n', level: 0 }, text: 'item' }),
          new Paragraph({ children: [new Bookmark({ id: 'bm', children: [new TextRun('marked')] }), new ExternalHyperlink({ link: 'https://example.com/', children: [new TextRun('web')] })] }),
          new Table({ rows: [new TableRow({ children: [new TableCell({ children: [new Paragraph('cell')] })] })] }),
        ] },
        { children: [
          new Paragraph({ children: [new InternalHyperlink({ anchor: 'bm', children: [new TextRun('back')] })] }),
          new Paragraph({ children: [new TextRun({ children: ['page ', PageNumber.CURRENT] })] }),
        ] },
      ],
    });
    const result = await readback(await Packer.toBuffer(doc), dir);
    assert.equal(result.sections.length, 3);
    const texts = result.paragraphs.map(p => p.text);
    for (const t of ['first', 'item', 'marked', 'web', 'back', 'page ']) assert.ok(texts.some(x => x.includes(t)), t + ' in ' + JSON.stringify(texts));
    assert.deepEqual(result.tables.map(t => t.cells), [[['cell']]]);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test('du11: footnotes and endnotes: bodies and reference positions read back from the XML and python-docx', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const doc = new Document({
    sections: [{ children: [
      new Paragraph({ children: [new TextRun('Before'), new FootnoteReferenceRun(5), new TextRun(' middle'), new EndnoteReferenceRun(2), new TextRun(' after')] }),
      new Paragraph({ children: [new FootnoteReferenceRun(1)] }),
    ] }],
    // keys ascend and reference ids follow the order of the references, whatever the keys are
    footnotes: {
      5: { children: [new Paragraph({ children: [new TextRun({ text: 'Five', bold: true })] }), new Paragraph('Five, second paragraph')] },
      1: { children: [new Paragraph('One')] },
    },
    endnotes: { 2: { children: [new Paragraph({ text: 'Two', alignment: AlignmentType.RIGHT })] } },
  });
  const out = await readback(await Packer.toBuffer(doc), dir);
  assert.deepEqual(out.paragraphs.map(p => p.refs), [
    ['Before', ['footnote', '1'], ' middle', ['endnote', '1'], ' after'],
    [['footnote', '2']],
  ]);
  // the note named by key 5 is the first reference, so it is w:id 1; the number's run starts its first paragraph
  const pick = ({ id, paragraphs, mark, markFirst, bold, align }) => ({ id, paragraphs, mark, markFirst, bold, align });
  assert.deepEqual(out.footnotes.map(pick), [
    { id: '1', paragraphs: ['Five', 'Five, second paragraph'], mark: 1, markFirst: true, bold: ['Five'], align: null },
    { id: '2', paragraphs: ['One'], mark: 1, markFirst: true, bold: [], align: null },
  ]);
  assert.deepEqual(out.endnotes.map(pick), [{ id: '1', paragraphs: ['Two'], mark: 1, markFirst: true, bold: [], align: 'RIGHT' }]);
  // not a body paragraph's text: python-docx's paragraph text has no note text in it
  assert.deepEqual(out.paragraphs.map(p => p.text), ['Before middle after', '']);
});

test('du11: a note paragraph keeps its link, bookmark, field and list; the reference sits in a cell and in a later section', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const doc = new Document({
    numbering: { config: [{ reference: 'n', levels: [{ level: 0, format: LevelFormat.DECIMAL, text: '%1.' }] }] },
    sections: [
      { children: [new Table({ rows: [new TableRow({ children: [new TableCell({ children: [new Paragraph({ children: [new TextRun('cell'), new FootnoteReferenceRun(1)] })] })] })] })] },
      { children: [new Paragraph({ children: [new TextRun('second'), new EndnoteReferenceRun(1)] })] },
    ],
    footnotes: { 1: { children: [
      new Paragraph({ children: [
        new TextRun('see '), new ExternalHyperlink({ link: 'https://example.com/n', children: [new TextRun('site')] }),
        new Bookmark({ id: 'inNote', children: [new TextRun('marked')] }), new SequentialIdentifier('Fig'),
      ] }),
      new Paragraph({ numbering: { reference: 'n', level: 0 }, text: 'listed' }),
    ] } },
    endnotes: { 1: { children: [new Paragraph('end')] } },
  });
  const out = await readback(await Packer.toBuffer(doc), dir);
  assert.deepEqual(out.footnotes.map(n => [n.id, n.paragraphs, n.hyperlinks, n.bookmarks, n.fields.map(f => f.instr), n.numbered]),
    [['1', ['see sitemarked', 'listed'], ['site'], ['inNote'], ['SEQ "Fig"'], [false, true]]]);
  assert.deepEqual(out.endnotes.map(n => n.paragraphs), [['end']]);
  // d.paragraphs has the body's own paragraphs only: the cell's reference is read from the XML
  assert.deepEqual(out.paragraphs.flatMap(p => p.refs.filter(Array.isArray)), [['endnote', '1']]);
  assert.match(out.body, /<w:tc>.*<w:footnoteReference w:id="1"\/>.*<\/w:tc>/s);
  assert.deepEqual(out.tables.map(t => t.cells), [[['cell']]]);
});

test('du11: the Rust refusals of notes carry code and path; a reference in a header is refused', async () => {
  assert.throws(() => new Document({ sections: [{ children: [new Paragraph({ children: [new FootnoteReferenceRun(9)] })] }] }),
    e => e instanceof DocxJSCompatError && e.code === 'UNKNOWN_FOOTNOTE');
  // a note whose paragraph style the blank base lacks: Rust refuses, at the reference that writes the note
  const bad = new Document({
    sections: [{ children: [new Paragraph({ children: [new FootnoteReferenceRun(1)] })] }],
    footnotes: { 1: { children: [new Paragraph({ text: 'x', style: 'NoSuchStyle' })] } },
  });
  await assert.rejects(Packer.toBuffer(bad), e => e.code === 'UnknownStyle' && e.path === '/sections/0/blocks/0/inlines/0');
  // upstream does not put a note reference in a header either
  assert.throws(() => new Header({ children: [new Paragraph({ children: [new FootnoteReferenceRun(1)] })] }), e => e.code === 'UNSUPPORTED_OPTION');
});

test('du11: a style that renames the note reference style is refused, not duplicated as FootnoteReference1', async () => {
  const doc = name => new Document({
    styles: { characterStyles: [{ id: 'FootnoteReference', name, run: { bold: true } }] },
    sections: [{ children: [new Paragraph({ children: [new FootnoteReferenceRun(1)] })] }],
    footnotes: { 1: { children: [new Paragraph('x')] } },
  });
  await assert.rejects(Packer.toBuffer(doc('my ref')), e => e.code === 'UnsupportedInUnit' && e.path.startsWith('/styles/replace/'));
  const ok = await Packer.toBuffer(doc('footnote reference'));
  assert.ok(ok.length > 0);
});

test('n1: the reader handles a loaded document with no footnotes.xml and no numbering part', () => {
  const fixture = fileURLToPath(new URL('../../../reference/fixtures/docx/poi-61745.docx', import.meta.url));
  const out = JSON.parse(execFileSync('python3', ['-I', reader, fixture]));
  assert.deepEqual([out.footnotes, out.endnotes], [[], []]);
});
