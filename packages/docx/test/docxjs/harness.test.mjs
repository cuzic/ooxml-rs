// Unit checks of the ADR-0038 harness: normalization, known-differences application, classification.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { compare, knownRefusal, reason, runGroup } from './scoreboard.mjs';

const python = process.env.PYTHON ?? 'python3';
const here = fileURLToPath(new URL('.', import.meta.url));
const py = (script, ...args) => execFileSync(python, ['-I', ...script, ...args], { encoding: 'utf8' });

const para = content => ({ t: 'p', content, props: null, style: null });
const text = s => ({ run: { eff: {}, items: [s], props: null, style: null } });
const sect = { t: 'sectPr', props: { pgSz: { w: '1' } } };
const dump = body => ({ body, pyd_paragraph_format: body.filter(x => x.t === 'p').map(() => ({})) });

test('compare: equal dumps, and a difference shows its path', () => {
  const up = dump([para([text('a')]), sect]);
  assert.deepEqual(compare(up, structuredClone(up)).diffs, []);
  const ours = dump([para([text('b')]), sect]);
  const { diffs } = compare(up, ours);
  assert.deepEqual(diffs.map(d => d.path), ['body.0.content.0.run.items.0']);
  assert.equal(diffs[0].generic, 'body.*.content.*.run.items.*');
});

test('compare: an array that is longer on one side is reported once, at its length', () => {
  const up = dump([para([text('a')]), sect]);
  const { diffs } = compare(up, dump([para([text('a'), text('b')]), sect]));
  assert.deepEqual(diffs.map(d => [d.path, d.up, d.ours]), [['body.0.content.length', 1, 2]]);
});

test('known differences: one extra empty paragraph in ours is applied, a second or a non-empty one is not', () => {
  const up = dump([para([text('a')]), { t: 'tbl' }, sect]);
  const withEmpty = dump([para([text('a')]), { t: 'tbl' }, para([]), sect]);
  assert.deepEqual(compare(up, withEmpty), { diffs: [], applied: ['TRAILING_EMPTY_PARAGRAPH'] });
  assert.notEqual(compare(up, dump([para([text('a')]), { t: 'tbl' }, para([text('x')]), sect])).diffs.length, 0);
  assert.notEqual(compare(up, dump([para([text('a')]), { t: 'tbl' }, para([]), para([]), sect])).diffs.length, 0);
  // review M2 of #963: anywhere else it is a difference
  const b = [para([text('a')]), para([text('b')])];
  const upTwo = dump([...b, sect]);
  assert.notEqual(compare(upTwo, dump([b[0], para([]), b[1], sect])).diffs.length, 0); // in the middle
  assert.notEqual(compare(upTwo, dump([para([]), ...b, sect])).diffs.length, 0); // at the start
  assert.notEqual(compare(upTwo, dump([...b, para([]), sect])).diffs.length, 0); // at the end, no table before it
  assert.notEqual(compare(up, dump([para([text('a')]), para([]), { t: 'tbl' }, sect])).diffs.length, 0); // before the table
  // the extra paragraph must be the only difference
  assert.notEqual(compare(up, dump([para([text('b')]), { t: 'tbl' }, para([]), sect])).diffs.length, 0);
});

test('known differences: a header that ends in a table may hold one extra empty paragraph in ours', () => {
  const story = items => ({ ...dump([sect]), sections: [{ header: items }] });
  const up = story([{ t: 'tbl' }]);
  assert.deepEqual(compare(up, story([{ t: 'tbl' }, para([])])), { diffs: [], applied: ['TRAILING_EMPTY_PARAGRAPH'] });
  assert.notEqual(compare(up, story([{ t: 'tbl' }, para([text('x')])])).diffs.length, 0);
  assert.notEqual(compare(up, story([para([]), { t: 'tbl' }])).diffs.length, 0);
  // An empty paragraph after a paragraph (not a table) is a real difference.
  const ends = story([para([text('a')])]);
  assert.notEqual(compare(ends, story([para([text('a')]), para([])])).diffs.length, 0);
});

test('relationship ids of header and footer references are excluded, other ids are not', () => {
  const ref = id => dump([{ t: 'sectPr', props: { footerReference: [{ type: 'default', id }] } }]);
  assert.deepEqual(compare(ref('rId7'), ref('rId9')).diffs, []);
  const type = t => dump([{ t: 'sectPr', props: { footerReference: [{ type: t, id: 'rId7' }] } }]);
  assert.equal(compare(type('default'), type('first')).diffs.length, 1);
  // an id present on one side only is a difference (review n2 of #963)
  const none = dump([{ t: 'sectPr', props: { footerReference: [{ type: 'default' }] } }]);
  assert.equal(compare(ref('rId7'), none).diffs.length, 1);
});

// Review of #963: spellings of one value are not differences; a different value still is.
test('comparison normalization: each spelling of one value is equal, another value is not', () => {
  const same = (a, b) => assert.deepEqual(compare(dump(a), dump(b)).diffs, []);
  const differ = (a, b) => assert.notEqual(compare(dump(a), dump(b)).diffs.length, 0);
  const tbl = border => [{ t: 'tbl', props: { tblBorders: { top: border } } }];
  same(tbl({ val: 'single', space: '0' }), tbl({ val: 'single' }));
  differ(tbl({ val: 'single', space: '4' }), tbl({ val: 'single' }));
  const sec = props => [{ t: 'sectPr', props }];
  same(sec({ type: { val: 'nextPage' }, pgSz: { w: '1' } }), sec({ pgSz: { w: '1' } }));
  differ(sec({ type: { val: 'continuous' } }), sec({}));
  same(sec({ cols: { equalWidth: '0', sep: '1' } }), sec({ cols: { equalWidth: 'false', sep: 'true' } }));
  differ(sec({ cols: { equalWidth: '0' } }), sec({ cols: { equalWidth: 'true' } }));
  same(sec({ cols: { num: '2' } }), sec({ cols: { num: '2', equalWidth: '1' } }));
  differ(sec({ cols: { num: '2', _: { col: { w: '1' } } } }), sec({ cols: { num: '2', equalWidth: '1', _: { col: { w: '1' } } } }));
  const run = props => [para([{ run: { eff: { color: props.color }, items: [], props: { color: { val: props.color }, shd: { fill: props.fill } }, style: null } }])];
  same(run({ color: 'ff0000', fill: 'aabbcc' }), run({ color: 'FF0000', fill: 'AABBCC' }));
  differ(run({ color: 'ff0000', fill: 'aabbcc' }), run({ color: 'FF0001', fill: 'AABBCC' }));
  // only six hex digits are upper-cased: `auto` and `AUTO` are different values (review n1 of #963)
  differ(run({ color: 'auto', fill: 'aabbcc' }), run({ color: 'AUTO', fill: 'aabbcc' }));
});

test('runGroup: a demo that ignores SIGTERM is killed with its children (review m1 of #963)', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'docxjs-kill-'));
  try {
    const probe = `process.on('SIGTERM', () => {}); const c = require('node:child_process').spawn('sleep', ['60'], { stdio: 'ignore' });
      require('node:fs').writeFileSync(${JSON.stringify(join(dir, 'pid'))}, String(c.pid)); setInterval(() => {}, 1000);`;
    const t0 = Date.now();
    const { timedOut } = await runGroup(process.execPath, ['-e', probe], { cwd: dir, env: { PATH: process.env.PATH }, timeout: 1500 });
    assert.equal(timedOut, true);
    assert.ok(Date.now() - t0 < 10_000);
    const pid = Number(readFileSync(join(dir, 'pid'), 'utf8'));
    await new Promise(r => setTimeout(r, 300));
    assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('a refusal is explained only by an entry with its code that names its option', () => {
  const r = { status: 'refused', code: 'UNSUPPORTED_OPTION', option: 'Document.footnotes', message: 'UNSUPPORTED_OPTION at Document.footnotes' };
  assert.equal(knownRefusal(r)?.option, 'Document.footnotes, Document.endnotes');
  assert.equal(knownRefusal({ ...r, code: 'INVALID_VALUE' }), undefined);
  assert.equal(knownRefusal({ ...r, option: 'TextRun.style', message: 'x' }), undefined);
  assert.match(reason(r), /known difference: UNSUPPORTED_OPTION/);
  assert.doesNotMatch(reason({ ...r, option: 'TextRun.style', message: 'x' }), /known difference/);
});

test('normalize.py makes dates, random ids and zip metadata equal', () => {
  const script = `
import io, sys, zipfile
sys.path.insert(0, sys.argv[1])
from normalize import normalize
def docx(date, rid, mtime, target=b"x"):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z:
        for name, data in [("word/document.xml", b'<w:document><w:ins w:date="%s"/><a r:id="%s"/></w:document>' % (date, rid)),
                           ("word/_rels/document.xml.rels", b'<Relationships><Relationship Id="%s" Target="%s"/></Relationships>' % (rid, target)),
                           ("docProps/core.xml", b'<cp><dcterms:created xsi:type="x">%s</dcterms:created></cp>' % date),
                           ("[Content_Types].xml", b"<Types/>")]:
            zi = zipfile.ZipInfo(name, mtime); z.writestr(zi, data)
    return b.getvalue()
a = docx(b"2024-01-01T00:00:00Z", b"rIdAAAAAAAAAAAAAAAAAAAAA", (2024, 1, 1, 0, 0, 0))
b = docx(b"2025-05-05T05:05:05Z", b"rIdBBBBBBBBBBBBBBBBBBBBB", (2025, 5, 5, 5, 5, 6))
c = docx(b"2025-05-05T05:05:05Z", b"rIdBBBBBBBBBBBBBBBBBBBBB", (2025, 5, 5, 5, 5, 6), b"y")
print(a != b, normalize(a) == normalize(b), normalize(b) != normalize(c))
`;
  assert.equal(py(['-c', script, here]).trim(), 'True True True');
});

// A demo directory with one demo and a contract/names pair small enough to read.
function classifyDemo(source) {
  const dir = mkdtempSync(join(tmpdir(), 'docxjs-classify-'));
  try {
    mkdirSync(join(dir, 'demo', 'topic'), { recursive: true });
    writeFileSync(join(dir, 'demo', 'topic', 'd.ts'), source);
    writeFileSync(join(dir, 'contract.mjs'), 'export const x = ' + JSON.stringify({
      classes: { Paragraph: ['text'], FootnoteReferenceRun: [], EndnoteReferenceRun: [], TextRun: [] },
      nested: { 'styles.run.underline': [], 'TextRun.font': [] }, enums: {}, functions: [], enumValuesNotInPlan: {},
    }) + ';\n');
    writeFileSync(join(dir, 'names.json'), JSON.stringify({ keys: ['text', 'chart', 'width'], patcherKeys: [], enums: {} }));
    return JSON.parse(py([join(here, 'classify.py'), join(dir, 'demo'), join(dir, 'contract.mjs'), join(dir, 'names.json')])).demos.topic__d.class;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('classify.py: the contract decides M1; an option upstream declares outside it is later', () => {
  const head = 'import { Paragraph } from "docx";\n';
  assert.equal(classifyDemo(head + 'new Paragraph({ text: "a" });'), 'M1');
  assert.equal(classifyDemo(head + 'new Paragraph({ text: "a", width: 1 });'), 'later');
  assert.equal(classifyDemo(head + 'const width = 1; new Paragraph({ text: "a", width });'), 'later'); // shorthand property (review m2 of #963)
  assert.equal(classifyDemo(head + 'const width = 1; new Paragraph({ text: "a" }); f([1, width, 2]); g(1, width, 2);'), 'M1'); // not an object
  assert.equal(classifyDemo(head + 'new Paragraph({ text: "a" }); const d = { items: 1 };'), 'M1'); // review m1 of #956
  assert.equal(classifyDemo(head + 'import { Chart } from "docx/charts";\nnew Paragraph({ text: "a" });'), 'later');
  assert.equal(classifyDemo(head + 'import { X } from "docx/layout";'), 'not planned');
  assert.equal(classifyDemo(head + 'import { patchDocument } from "docx";'), 'M2');
});

test('classify.py: a demo listed as outside the contract fails once the contract has the option (review m1 of #963)', () => {
  const script = `
import sys, json, importlib.util
sp = importlib.util.spec_from_file_location("classify", sys.argv[1] + "/classify.py"); m = importlib.util.module_from_spec(sp); sp.loader.exec_module(m)
c = {"classes": {"FootnoteReferenceRun": [], "EndnoteReferenceRun": [], "TextRun": []}, "nested": {"styles.run.underline": [], "TextRun.font": []}}
m.check_usage_table(c)  # consistent: no exit
c["classes"]["TextRun"].append("style")
try: m.check_usage_table(c)
except SystemExit as e: print("exit", "styles__character-styles" in str(e))
`;
  assert.equal(py(['-c', script, here]).trim(), 'exit True');
});

test('classify.py: a renamed contract class or nested key fails the usage table (review n1 of #963)', () => {
  const script = `
import sys, importlib.util
sp = importlib.util.spec_from_file_location("classify", sys.argv[1] + "/classify.py"); m = importlib.util.module_from_spec(sp); sp.loader.exec_module(m)
c = {"classes": {"FootnoteReferenceRun": [], "EndnoteReferenceRun": [], "TextRun": []}, "nested": {"styles.run.underline": [], "TextRun.font": []}}
del c["classes"]["TextRun"]
try: m.check_usage_table(c)
except SystemExit as e: print("exit", "styles__character-styles" in str(e))
c["classes"]["TextRun"] = []; del c["nested"]["TextRun.font"]
try: m.check_usage_table(c)
except SystemExit as e: print("exit", "text__highlighting-text" in str(e))
`;
  assert.equal(py(['-c', script, here]).trim(), 'exit True\nexit True');
});

// dump.py on a hand-made docx: numbering levels are dumped whole, table styles of headers, footers and notes are used styles.
function dumpOf(parts) {
  const dir = mkdtempSync(join(tmpdir(), 'docxjs-dump-'));
  try {
    writeFileSync(join(dir, 'parts.json'), JSON.stringify(parts));
    const script = `
import io, json, sys, zipfile
sys.path.insert(0, sys.argv[1])
from dump import dump
W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"'
P = json.load(open(sys.argv[2]))
T = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
tbl = lambda s: f'<w:tbl><w:tblPr><w:tblStyle w:val="{s}"/></w:tblPr><w:tblGrid><w:gridCol w:w="1"/></w:tblGrid><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>'
style = lambda s: f'<w:style w:type="table" w:styleId="{s}"><w:name w:val="{s}"/></w:style>'
files = {
 "[Content_Types].xml": '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>'
   '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
   '<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>'
   '<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>'
   '<Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>'
   '<Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>'
   '<Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/>'
   '<Override PartName="/word/endnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml"/></Types>',
 "_rels/.rels": f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{T}officeDocument" Target="word/document.xml"/></Relationships>',
 "word/_rels/document.xml.rels": '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">' + "".join(
   f'<Relationship Id="rId{i}" Type="{T}{t}" Target="{f}"/>' for i, (t, f) in enumerate([("styles", "styles.xml"), ("numbering", "numbering.xml"), ("header", "header1.xml"),
   ("footer", "footer1.xml"), ("footnotes", "footnotes.xml"), ("endnotes", "endnotes.xml")], 1)) + '</Relationships>',
 "word/document.xml": f'<w:document {W}><w:body><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr></w:p>'
   f'<w:sectPr><w:headerReference w:type="default" r:id="rId3"/><w:footerReference w:type="default" r:id="rId4"/></w:sectPr></w:body></w:document>',
 "word/styles.xml": f'<w:styles {W}>' + "".join(style(s) for s in ("TH", "TF", "TN", "TE", "TB")) + '</w:styles>',
 "word/numbering.xml": f'<w:numbering {W}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/><w:suff w:val="{P["suff"]}"/><w:lvlJc w:val="{P["jc"]}"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>',
 "word/header1.xml": f'<w:hdr {W}>{tbl("TH")}</w:hdr>',
 "word/footer1.xml": f'<w:ftr {W}>{tbl("TF")}</w:ftr>',
 "word/footnotes.xml": f'<w:footnotes {W}><w:footnote w:id="1">{tbl("TN")}</w:footnote></w:footnotes>',
 "word/endnotes.xml": f'<w:endnotes {W}><w:endnote w:id="1">{tbl("TE")}</w:endnote></w:endnotes>',
}
b = io.BytesIO()
with zipfile.ZipFile(b, "w") as z:
    for n, d in files.items(): z.writestr(n, d)
b.seek(0)
with open(sys.argv[3], "wb") as f: f.write(b.getvalue())
d = dump(sys.argv[3])
print(json.dumps({"lvl": d["body"][0]["numbering"]["lvl"], "styles": sorted(d["styles_used"])}))
`;
    return JSON.parse(py(['-c', script, here, join(dir, 'parts.json'), join(dir, 'a.docx')]));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('dump.py: a numbering level is dumped whole (lvlJc, suff) and table styles of headers, footers and notes are used styles', () => {
  const a = dumpOf({ suff: 'tab', jc: 'left' });
  assert.deepEqual(a.lvl.lvlJc, { val: 'left' });
  assert.deepEqual(a.lvl.suff, { val: 'tab' });
  assert.deepEqual(a.lvl.numFmt, { val: 'decimal' });
  const b = dumpOf({ suff: 'space', jc: 'right' });
  assert.deepEqual([b.lvl.suff, b.lvl.lvlJc], [{ val: 'space' }, { val: 'right' }]);
  // header (TH), footer (TF), footnote (TN) and endnote (TE) table styles; TB is used nowhere
  for (const s of ['TH', 'TF', 'TN', 'TE']) assert.ok(a.styles.includes(s), s);
  assert.ok(!a.styles.includes('TB'));
});

test('classify.py --extract leaves out option names declared only under later or not-planned entries', () => {
  const dir = mkdtempSync(join(tmpdir(), 'docxjs-extract-'));
  try {
    for (const [sub, key] of [['file', 'width'], ['charts', 'items'], ['patcher', 'placeholder']]) {
      mkdirSync(join(dir, sub));
      writeFileSync(join(dir, sub, 'a.ts'), `interface I { readonly ${key}?: number; }\n`);
    }
    const names = JSON.parse(py([join(here, 'classify.py'), '--extract', dir]));
    assert.deepEqual([names.keys, names.patcherKeys], [['width'], ['placeholder']]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('classification.json is what classify.py generates from the contract', () => {
  const out = py([join(here, 'classify.py'), join(here, 'upstream', 'demo'), join(here, '..', '..', 'docxjs-option-contracts.mjs'),
    join(here, 'upstream-names.json'), '--check', join(here, 'classification.json')]);
  assert.match(out, /up to date/);
});

test('spellings: shd fill auto is no fill, a bare vMerge is continue; a real difference stays', () => {
  const up = dump([para([text('a')]), sect]);
  const withProps = props => ({ ...up, body: [{ ...up.body[0], props }, sect] });
  assert.deepEqual(compare(withProps({ shd: { val: 'solid', color: 'FFF000' } }), withProps({ shd: { val: 'solid', color: 'fff000', fill: 'auto' } })).diffs, []);
  assert.notEqual(compare(withProps({ shd: { val: 'solid' } }), withProps({ shd: { val: 'solid', fill: 'FF0000' } })).diffs.length, 0);
  assert.deepEqual(compare(withProps({ vMerge: { val: 'continue' } }), withProps({ vMerge: true })).diffs, []);
  assert.notEqual(compare(withProps({ vMerge: { val: 'restart' } }), withProps({ vMerge: true })).diffs.length, 0);
});

test('known differences: EMPTY_RUN drops empty runs of upstream only, and only when nothing else differs', () => {
  const empty = { run: { eff: {}, items: [''], props: null, style: null } };
  const up = dump([para([text('a'), empty]), para([empty]), sect]);
  const ours = dump([para([text('a')]), para([]), sect]);
  assert.deepEqual(compare(up, ours), { diffs: [], applied: ['EMPTY_RUN'] });
  // an empty run that carries formatting is a difference, and so is a non-empty one
  const bold = { run: { eff: { b: true }, items: [''], props: { b: true }, style: null } };
  assert.notEqual(compare(dump([para([bold]), sect]), dump([para([]), sect])).diffs.length, 0);
  // m3 of #969: a styled empty run is a difference too
  const styled = { run: { eff: {}, items: [''], props: null, style: 'Strong' } };
  assert.notEqual(compare(dump([para([styled]), sect]), dump([para([]), sect])).diffs.length, 0);
  assert.notEqual(compare(dump([para([text('a')]), sect]), dump([para([]), sect])).diffs.length, 0);
  assert.notEqual(compare(up, dump([para([text('b')]), para([]), sect])).diffs.length, 0);
});

test('known differences: SEQ_FIELD_SHAPE joins the runs and unquotes the identifier of SEQ fields only', () => {
  const r = (item, props = null) => ({ run: { eff: {}, items: [item], props, style: null } });
  const fld = (instr, props) => [r({ fldChar: 'begin' }, props), r({ instr }, props), r({ fldChar: 'separate' }, props), r({ fldChar: 'end' }, props)];
  const joined = instr => ({ run: { eff: {}, items: [{ fldChar: 'begin' }, { instr }, { fldChar: 'separate' }, { fldChar: 'end' }], props: null, style: null } });
  const up = dump([para([text('a'), joined('SEQ Caption')]), sect]);
  const ours = dump([para([text('a'), ...fld('SEQ "Caption"')]), sect]);
  assert.deepEqual(compare(up, ours), { diffs: [], applied: ['SEQ_FIELD_SHAPE'] });
  // n3 of #980: recorded when only the upstream side changed (the shapes are swapped here)
  assert.deepEqual(compare(ours, up), { diffs: [], applied: ['SEQ_FIELD_SHAPE'] });
  // not SEQ: the runs and the quotes are differences
  const page = dump([para([...fld(' PAGE ')]), sect]);
  assert.notEqual(compare(dump([para([joined(' PAGE ')]), sect]), page).diffs.length, 0);
  assert.notEqual(compare(dump([para([joined('REF "x"')]), sect]), dump([para(fld('REF x')), sect])).diffs.length, 0);
  assert.notEqual(compare(dump([para([joined('REF x')]), sect]), dump([para(fld('REF "x"')), sect])).diffs.length, 0);
  assert.notEqual(compare(dump([para(fld('REF "x"')), sect]), dump([para(fld('REF x')), sect])).diffs.length, 0);
  // a different identifier, and runs with different formatting, are differences
  assert.notEqual(compare(dump([para([joined('SEQ Other')]), sect]), dump([para(fld('SEQ "Caption"')), sect])).diffs.length, 0);
  const mixed = [...fld('SEQ "Caption"')]; mixed[3] = r({ fldChar: 'end' }, { b: true });
  assert.notEqual(compare(dump([para([joined('SEQ Caption')]), sect]), dump([para(mixed), sect])).diffs.length, 0);
});
