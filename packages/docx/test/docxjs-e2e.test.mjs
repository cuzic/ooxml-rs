import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  AlignmentType, BorderStyle, convertInchesToTwip, Document, DocxJSCompatError, HeadingLevel, LeaderType, LevelFormat, Packer, PageOrientation, Paragraph,
  ShadingType, TabStopPosition, TabStopType, TextRun, TableOfContents, StyleLevel,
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
