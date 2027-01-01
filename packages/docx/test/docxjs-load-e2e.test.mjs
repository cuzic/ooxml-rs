// Document.load through the real Wasm module (ADR-0038 §4; Conformance "Existing-document tests" (a), (b), (d)).
// The bases are generated here: by Packer, then rewritten with python3 -I (zipfile, no entity resolution) where a
// Word-made shape is needed. A Word-made fixture and the "opens in Word" check (c) are owner work.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  Document, DocxJSCompatError, Footer, Header, Packer, Paragraph, Table, TableCell, TableOfContents, TableRow, TextRun,
} from '@ooxml-rs/docx/docxjs';

const reader = fileURLToPath(new URL('./docxjs-readback.py', import.meta.url));

const py = (script, input, ...args) => execFileSync('python3', ['-I', '-c', script, ...args], { input, maxBuffer: 1 << 28 });

// Rewrites parts of a package: `edits` is a python function body over (name, data: bytes) returning bytes.
const rewrite = (bytes, body) => py(`
import io, sys, zipfile
def edit(name, data):
${body.split('\n').map(l => '    ' + l).join('\n')}
    return data
src = zipfile.ZipFile(io.BytesIO(sys.stdin.buffer.read()))
out = io.BytesIO()
with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as dst:
    for item in src.infolist():
        dst.writestr(item.filename, edit(item.filename, src.read(item.filename)))
sys.stdout.buffer.write(out.getvalue())
`, bytes);

const partOf = (bytes, name) => py(`
import io, sys, zipfile
sys.stdout.buffer.write(zipfile.ZipFile(io.BytesIO(sys.stdin.buffer.read())).read(sys.argv[1]))
`, bytes, name).toString('utf8');

const names = bytes => JSON.parse(py(`
import io, json, sys, zipfile
print(json.dumps(sorted(zipfile.ZipFile(io.BytesIO(sys.stdin.buffer.read())).namelist())))
`, bytes));

const readback = async (bytes, dir) => {
  const path = join(dir, 'out.docx');
  await writeFile(path, bytes);
  return JSON.parse(execFileSync('python3', ['-I', reader, path], { maxBuffer: 1 << 28 }));
};

const texts = out => out.paragraphs.map(p => p.text);

// A base as Word would leave it: two sections, headers and footers, a custom list and a table of contents (dirty, so it is
// a stale-field risk), ending in a paragraph.
const twoSections = async () => Packer.toBuffer(new Document({
  creator: 'Base', title: 'Base',
  numbering: { config: [{ reference: 'mine', levels: [{ level: 0, format: 'decimal', text: '%1)' }] }] },
  sections: [
    { headers: { default: new Header({ children: [new Paragraph('Header one')] }) }, footers: { default: new Footer({ children: [new Paragraph('Footer one')] }) },
      children: [new Paragraph({ text: 'Contents' }), new TableOfContents('TOC', { beginDirty: true }), new Paragraph({ text: 'item', numbering: { reference: 'mine', level: 0 } })] },
    { properties: { page: { pageNumbers: { start: 5 } } }, children: [new Paragraph('Second section'), new Paragraph('Last base paragraph')] },
  ],
}));

const endsInTable = () => Packer.toBuffer(new Document({
  sections: [{ children: [new Paragraph('Before the table'), new Table({ rows: [new TableRow({ children: [new TableCell({ children: [new Paragraph('cell')] })] })] })] }],
}));

const appended = sections => ({ sections, features: { updateFields: true } });

test('du13: appended sections on a two-section base; the base reads back unchanged (b) and only the listed spans change (a)', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-load-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const base = await twoSections();
  const before = await readback(base, dir);
  const doc = await Document.load(base, { ...appended([{ children: [new Paragraph('Appendix'), new Paragraph({ text: 'Appendix two', heading: 'Heading1' })] }]), title: 'Retitled' });
  const out = await Packer.toBuffer(doc);
  const after = await readback(out, dir);
  // (b) python-docx reads the base's content unchanged, then the appended content
  assert.deepEqual(texts(after).slice(0, texts(before).length), texts(before));
  assert.deepEqual(texts(after).slice(texts(before).length), ['Appendix', 'Appendix two']);
  assert.equal(after.sections.length, before.sections.length + 1);
  // the appended section inherits the last section's header and footer (nothing given, nothing written)
  assert.deepEqual(after.sections.at(-1)[3].slice(0, 1), before.sections.at(-1)[3].slice(0, 1));
  assert.deepEqual(after.core.title, 'Retitled');
  assert.deepEqual(after.updateFields, ['true']);
  // (a) the base's body is byte-identical up to its last paragraph, whose pPr alone gains the section break
  const [b, a] = [partOf(base, 'word/document.xml'), partOf(out, 'word/document.xml')];
  const last = b.lastIndexOf('<w:p>', b.indexOf('Last base paragraph'));
  assert.ok(a.startsWith(b.slice(0, last + '<w:p>'.length)));
  const rest = a.slice(last + '<w:p>'.length);
  assert.ok(rest.startsWith('<w:pPr>') && rest.includes('<w:sectPr'));
  assert.ok(rest.slice(rest.indexOf('</w:pPr>') + '</w:pPr>'.length).startsWith('<w:r><w:t>Last base paragraph</w:t></w:r></w:p>'), 'the paragraph keeps its runs');
  // the other parts: only the registries the plan touches
  const [kept, changed] = [names(base), names(out)];
  assert.deepEqual(changed.filter(n => !kept.includes(n)), [], 'no new part without a new header, note or image');
  for (const name of kept) {
    if (['word/document.xml', 'word/settings.xml', 'word/styles.xml', 'docProps/core.xml'].includes(name)) continue;
    assert.equal(partOf(out, name), partOf(base, name), name);
  }
  // the page-number restart of the base's last section stays with it; the appended section continues
  const xml = a.slice(a.indexOf('<w:body>'));
  assert.equal([...xml.matchAll(/w:start="5"/g)].length, 1);
  assert.ok(xml.indexOf('w:start="5"') < xml.indexOf('Appendix'));
});

test('du13: a base that ends in a table gets one empty paragraph for the break', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-load-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const base = await endsInTable();
  const out = await Packer.toBuffer(await Document.load(base, { sections: [{ children: [new Paragraph('After')] }] }));
  const after = await readback(out, dir);
  assert.deepEqual(after.blocks.slice(0, 3), ['p', 'tbl', 'p']);
  assert.equal(after.tables[0].cells[0][0], 'cell');
  const xml = partOf(out, 'word/document.xml');
  assert.match(xml, /<\/w:tbl><w:p><w:pPr><w:sectPr/);
  assert.equal(after.sections.length, 2);
});

test('du13: each write gate and section refusal leaves no output and the base unchanged (d)', async () => {
  const base = await twoSections();
  const snapshot = Buffer.from(base);
  // the stale-field gate: the base has a table of contents
  await assert.rejects(Document.load(base, { sections: [{ children: [new Paragraph('x')] }] }), e => e instanceof DocxJSCompatError && e.code === 'STALE_FIELDS');
  assert.ok(await Document.load(base, appended([{ children: [new Paragraph('x')] }])));
  const plain = await endsInTable();
  const tracked = rewrite(plain, "if name == 'word/settings.xml':\n    data = data.replace(b'<w:defaultTabStop', b'<w:trackRevisions/><w:defaultTabStop')");
  const protectedBase = rewrite(plain, "if name == 'word/settings.xml':\n    data = data.replace(b'<w:defaultTabStop', b'<w:documentProtection w:edit=\"readOnly\" w:enforcement=\"1\"/><w:defaultTabStop')");
  const keep = Buffer.from(tracked);
  await assert.rejects(Document.load(tracked, appended([{ children: [] }])), e => e.code === 'TRACK_CHANGES_ON');
  await assert.rejects(Document.load(protectedBase, appended([{ children: [] }])), e => e.code === 'DOCUMENT_PROTECTED');
  assert.ok(keep.equals(tracked));
  // no body-level w:sectPr: the last section cannot be kept (a Rust refusal, at Packer time)
  const bare = rewrite(plain, "if name == 'word/document.xml':\n    import re\n    data = re.sub(rb'<w:sectPr>(?:(?!</w:sectPr>).)*</w:sectPr></w:body>', b'</w:body>', data, flags=re.S)");
  const doc = await Document.load(bare, { sections: [{ children: [new Paragraph('x')] }] });
  await assert.rejects(Packer.toBuffer(doc), e => e.code === 'NO_SECTION_PROPERTIES' && e.path === '/base');
  // an even header on a base without evenAndOddHeaders
  const even = await Document.load(plain, { sections: [{ headers: { even: new Header({ children: [new Paragraph('E')] }) }, children: [new Paragraph('x')] }] });
  await assert.rejects(Packer.toBuffer(even), e => e.code === 'EVEN_HEADERS_OFF' && e.path === '/sections/0/headers/even');
  // options outside §4, and a base that is not a document
  await assert.rejects(Document.load(plain, { sections: [{ children: [] }], evenAndOddHeaderAndFooters: true }), e => e.code === 'UNSUPPORTED_OPTION');
  await assert.rejects(Document.load(new Uint8Array([1, 2, 3]), { sections: [{ children: [] }] }), e => e.name === 'DocxJSBuildError');
  // a bookmark the base has, a style it has
  const marked = rewrite(plain, "if name == 'word/document.xml':\n    data = data.replace(b'<w:body>', b'<w:body><w:p><w:bookmarkStart w:id=\"1\" w:name=\"Here\"/><w:r><w:t>m</w:t></w:r><w:bookmarkEnd w:id=\"1\"/></w:p>', 1)");
  const { Bookmark } = await import('@ooxml-rs/docx/docxjs');
  const dup = await Document.load(marked, { sections: [{ children: [new Paragraph({ children: [new Bookmark({ id: 'Here', children: [new TextRun('x')] })] })] }] });
  await assert.rejects(Packer.toBuffer(dup), e => e.code === 'BOOKMARK_EXISTS');
  await assert.rejects(Document.load(plain, { sections: [{ children: [] }], styles: { paragraphStyles: [{ id: 'Heading1', name: 'X' }] } }), e => e.code === 'STYLE_EXISTS');
  assert.ok(snapshot.equals(base));
});

test('du13: a Japanese Word base (Normal is `a`, List Paragraph only latent) resolves built-in styles by name', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-load-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const plain = await endsInTable();
  const japanese = rewrite(plain, `
if name == 'word/styles.xml':
    import re
    s = data.decode('utf8')
    s = s.replace('w:styleId="Normal"', 'w:styleId="a"').replace('<w:basedOn w:val="Normal"/>', '<w:basedOn w:val="a"/>').replace('<w:next w:val="Normal"/>', '<w:next w:val="a"/>')
    s = re.sub(r'<w:style w:type="paragraph" w:styleId="ListParagraph">.*?</w:style>', '', s, flags=re.S)
    s = s.replace('</w:docDefaults>', '</w:docDefaults><w:latentStyles w:defLockedState="0" w:count="1"><w:lsdException w:name="List Paragraph" w:uiPriority="34" w:qFormat="1"/></w:latentStyles>')
    data = s.encode('utf8')
`);
  const doc = await Document.load(japanese, { sections: [{ children: [new Paragraph({ text: 'item', bullet: { level: 0 } })] }] });
  const out = await Packer.toBuffer(doc);
  const after = await readback(out, dir);
  const item = after.paragraphs.find(p => p.text === 'item');
  assert.equal(item.style, 'List Paragraph');
  const styles = partOf(out, 'word/styles.xml');
  const added = styles.slice(styles.indexOf('w:styleId="ListParagraph"') - 40);
  assert.ok(!added.slice(0, added.indexOf('</w:style>')).includes('customStyle'));
  assert.match(styles, /w:styleId="ListParagraph"[^>]*><w:name w:val="List Paragraph"\/><w:basedOn w:val="a"\/>/);
  assert.ok(styles.includes('w:styleId="a"'), 'the base Normal stays');
  // a caller style based on Normal resolves to `a`
  const mine = await Document.load(japanese, { sections: [{ children: [new Paragraph({ text: 'mine', style: 'Mine' })] }], styles: { paragraphStyles: [{ id: 'Mine', name: 'Mine', basedOn: 'Normal', run: { bold: true } }] } });
  const out2 = await Packer.toBuffer(mine);
  assert.match(partOf(out2, 'word/styles.xml'), /w:styleId="Mine"[^>]*><w:name w:val="Mine"\/><w:basedOn w:val="a"\/>/);
});

test('du13: a base page outside the plan ranges loads when no section setting is given (PR #857 review n2)', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-load-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const odd = rewrite(await endsInTable(), "if name == 'word/document.xml':\n    data = data.replace(b'w:w=\"11906\"', b'w:w=\"0\"').replace(b'<w:docGrid', b'<w:cols w:num=\"2\" w:space=\"720\"/><w:docGrid')");
  const out = await Packer.toBuffer(await Document.load(odd, { sections: [{ children: [new Paragraph('x')] }] }));
  const xml = partOf(out, 'word/document.xml');
  assert.equal([...xml.matchAll(/<w:pgSz w:w="0"/g)].length, 2, 'both sections keep the base page as it is');
  assert.equal([...xml.matchAll(/<w:cols w:num="2" w:space="720"\/>/g)].length, 2);
  // a table sized against that page is not negative
  const table = new Table({ rows: [new TableRow({ children: [new TableCell({ children: [new Paragraph('c')] })] })] });
  assert.ok((await Packer.toBuffer(await Document.load(odd, { sections: [{ children: [table] }] }))).length > 0);
});

test('du13: headers, restarts and the title page follow §4 on a real base', async () => {
  const base = await Packer.toBuffer(new Document({ sections: [{
    headers: { default: new Header({ children: [new Paragraph('H')] }) },
    properties: { page: { pageNumbers: { start: 3 } }, titlePage: true },
    children: [new Paragraph('a'), new Paragraph('b')],
  }] }));
  const loaded = await Packer.toBuffer(await Document.load(base, { sections: [{
    headers: { default: new Header({ children: [new Paragraph('New header')] }) },
    properties: { titlePage: false, page: { pageNumbers: { start: 1 } } },
    children: [new Paragraph('c')],
  }] }));
  const xml = partOf(loaded, 'word/document.xml');
  const sects = [...xml.matchAll(/<w:sectPr[\s\S]*?<\/w:sectPr>/g)].map(m => m[0]);
  assert.equal(sects.length, 2);
  assert.ok(sects[0].includes('w:start="3"') && sects[0].includes('<w:titlePg/>'));
  assert.ok(sects[1].includes('w:start="1"') && !sects[1].includes('<w:titlePg/>'));
  assert.equal(names(loaded).filter(n => n.startsWith('word/header')).length, 2);
  // omitted: page numbers continue, the title page and the header are the base's
  const plain = await Packer.toBuffer(await Document.load(base, { sections: [{ children: [new Paragraph('c')] }] }));
  const [first, second] = [...partOf(plain, 'word/document.xml').matchAll(/<w:sectPr[\s\S]*?<\/w:sectPr>/g)].map(m => m[0]);
  assert.ok(first.includes('w:start="3"') && !second.includes('w:start='));
  assert.ok(second.includes('<w:titlePg/>'));
});

test('du13: two builds of the same loaded document are byte-identical and read no clock', async () => {
  const base = await endsInTable();
  const doc = await Document.load(base, { sections: [{ children: [new Paragraph('x')] }] });
  assert.ok((await Packer.toBuffer(doc)).equals(await Packer.toBuffer(doc)));
  // properties assigned: modified is the build time, created stays the base's
  const titled = await Packer.toBuffer(await Document.load(base, { title: 'T', sections: [{ children: [] }] }));
  const core = partOf(titled, 'docProps/core.xml');
  assert.match(core, /<dc:title>T<\/dc:title>/);
  assert.equal(core.match(/<dcterms:created[^>]*>([^<]*)</)[1], partOf(base, 'docProps/core.xml').match(/<dcterms:created[^>]*>([^<]*)</)[1]);
});
