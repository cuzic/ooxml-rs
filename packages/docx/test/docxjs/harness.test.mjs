// Unit checks of the ADR-0038 harness: normalization, known-differences application, classification.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { compare, knownRefusal, reason } from './scoreboard.mjs';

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
  // the extra paragraph must be the only difference
  assert.notEqual(compare(up, dump([para([text('b')]), { t: 'tbl' }, para([]), sect])).diffs.length, 0);
});

test('relationship ids of header and footer references are excluded, other ids are not', () => {
  const ref = id => dump([{ t: 'sectPr', props: { footerReference: [{ type: 'default', id }] } }]);
  assert.deepEqual(compare(ref('rId7'), ref('rId9')).diffs, []);
  const type = t => dump([{ t: 'sectPr', props: { footerReference: [{ type: t, id: 'rId7' }] } }]);
  assert.equal(compare(type('default'), type('first')).diffs.length, 1);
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
      classes: { Paragraph: ['text'] }, nested: {}, enums: {}, functions: [], enumValuesNotInPlan: {},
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
  assert.equal(classifyDemo(head + 'new Paragraph({ text: "a" }); const d = { items: 1 };'), 'M1'); // review m1 of #956
  assert.equal(classifyDemo(head + 'import { Chart } from "docx/charts";\nnew Paragraph({ text: "a" });'), 'later');
  assert.equal(classifyDemo(head + 'import { X } from "docx/layout";'), 'not planned');
  assert.equal(classifyDemo(head + 'import { patchDocument } from "docx";'), 'M2');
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
