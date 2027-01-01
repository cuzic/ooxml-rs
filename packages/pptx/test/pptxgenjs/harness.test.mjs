// Unit checks of the ADR-0037 harness's classification and comparison rules.
import assert from 'node:assert/strict';
import test from 'node:test';
import { compare, milestoneOf } from './scoreboard.mjs';

test('features are classified from the contract and its milestones', () => {
  assert.equal(milestoneOf('slide.addText'), 'M1');
  assert.equal(milestoneOf('slide.addText.fontSize'), 'M1');
  assert.equal(milestoneOf('shadow.blur'), 'M1');
  assert.equal(milestoneOf('slide.addTable.x'), 'M1');
  assert.equal(milestoneOf('tableCellOptions.border'), 'M1');
  assert.equal(milestoneOf('slide.addTable.w'), 'M2');
  assert.equal(milestoneOf('tableCellOptions.fill'), 'M2');
  assert.equal(milestoneOf('tableFill.color'), 'M2');
  assert.equal(milestoneOf('tableBorder.type'), 'M2');
  assert.equal(milestoneOf('slide.addTable:rows'), 'M2');
  assert.equal(milestoneOf('pres.defineSlideMaster.object.rect'), 'M2');
  assert.equal(milestoneOf('pres.addSlide.defined.masterName'), 'M2');
  assert.equal(milestoneOf('pres.addSlide.sectionTitle'), 'M1');
  assert.equal(milestoneOf('slide.addText.glow'), null);
  assert.equal(milestoneOf('pres.theme.headFontFace'), 'M1');
  assert.equal(milestoneOf('pres.theme.titleFontFace'), null);
  assert.equal(milestoneOf('pres.shapes'), 'M1');
  assert.equal(milestoneOf('slide.bkgd'), 'M1');
  assert.equal(milestoneOf('textBorder.pt'), 'M1');
  assert.equal(milestoneOf('pres.masters'), null);
  assert.equal(milestoneOf('slide.addChart'), null);
});

const slide = (shape, extra = {}) => ({ layout: 'Blank', notes: null, ...extra, shapes: [shape] });
const differs = (up, ours) => compare(up, ours, 'slides.1', 'slides.*').map(d => d.generic);

test('known differences apply only where they are listed', () => {
  const shape = { id: 2, name: 'Text 0', rect: { x: 10, y: 10, cx: 10, cy: 10 } };
  const up = slide(shape, { layout: 'DEFAULT', notes: '' });
  assert.deepEqual(differs(up, slide({ ...shape, id: 7, name: 'Text 4' })), []);
  assert.deepEqual(differs(up, slide({ ...shape, rect: { x: 11, y: 9, cx: 10, cy: 10 } })), []);
  assert.deepEqual(differs(up, slide({ ...shape, rect: { x: 12, y: 10, cx: 10, cy: 10 } })), ['slides.*.shapes.*.rect.x']);
  assert.deepEqual(differs(slide({ ...shape, name: 'Mine' }), slide({ ...shape, name: 'Text 0' })), ['slides.*.shapes.*.name']);
  assert.deepEqual(differs({ ...up, layout: 'Other' }, slide(shape)), ['slides.*.layout']);
  assert.deepEqual(differs({ ...up, notes: 'a' }, slide(shape)), ['slides.*.notes']);
  const pic = { kind: 'pic', sha256: 'a', ext: 'png', svg: { sha256: 's' } };
  assert.deepEqual(differs(slide(pic), slide({ ...pic, sha256: 'b', ext: 'svg' })), []);
  assert.deepEqual(differs(slide(pic), slide({ ...pic, svg: { sha256: 't' } })), ['slides.*.shapes.*.svg.sha256']);
  assert.deepEqual(differs(slide({ ...pic, svg: null }), slide({ ...pic, svg: null, sha256: 'b' })), ['slides.*.shapes.*.sha256']);
});

// Owner decision on the PR #950 differences 1, 4, 7 and 9: only those fields are skipped.
test('harness known differences: lastModifiedBy, slide number names and format', () => {
  const deck = (who, title = 't') => ({ core: { lastModifiedBy: who, title } });
  // src/gen-xml.ts:1520
  assert.deepEqual(compare(deck('Brent Ely'), deck(''), 'deck', 'deck'), []);
  assert.deepEqual(compare(deck('Brent Ely'), deck('', 'u'), 'deck', 'deck').map(d => d.generic), ['deck.core.title']);
  // src/gen-xml.ts:1308-1326: endParaRPr is compared (review M1): it sets the last line's height.
  const para = (endPara, text = 'a') => ({ marL: 0, runs: [{ text }], endPara });
  assert.deepEqual(differs(slide({ paragraphs: [para({ sz: 1200 })] }), slide({ paragraphs: [para({ sz: 4800 })] })),
    ['slides.*.shapes.*.paragraphs.*.endPara.sz']);
  assert.deepEqual(differs(slide({ paragraphs: [para({ sz: 1200 })] }), slide({ paragraphs: [para(null)] })),
    ['slides.*.shapes.*.paragraphs.*.endPara']);
  // src/gen-xml.ts:705, src/pptxgen.ts:413-414
  const number = (name, layoutName, extra = {}) => ({ name, placeholder: { type: 13, layoutName }, ...extra });
  assert.deepEqual(differs(slide(number('Slide Number Placeholder 0', 'Slide Number Placeholder 0')),
    slide(number('Slide Number Placeholder 8', 'Slide Number Placeholder 3'))), []);
  assert.deepEqual(differs(slide(number('Mine', 'Slide Number Placeholder 0')),
    slide(number('Slide Number Placeholder 8', 'Slide Number Placeholder 3'))), ['slides.*.shapes.*.name']);
  // src/gen-xml.ts:733-740: the same values pass, a different value fails as a run field.
  const nulls = { sz: null, b: null, color: null, font: null };
  const fld = (props = {}) => ({ paragraphs: [{ runs: [{ field: 'slidenum', text: '4', ...nulls, b: false, ...props }] }] });
  const listStyle = defRPr => [{ level: 'lvl1pPr', align: null, marL: null, indent: null, rtl: null, defRPr: { ...nulls, ...defRPr } }];
  const red = { srgb: 'FF0000', alpha: null, mods: null };
  const up = defRPr => slide(number('n', 'n', { listStyle: listStyle(defRPr), ...fld() }));
  const ours = props => slide(number('n', 'n', { listStyle: null, ...fld(props) }));
  assert.deepEqual(differs(up({ sz: 1200, color: red }), ours({ sz: 1200, color: red })), []);
  assert.deepEqual(differs(up({ sz: 1200, color: red }), ours({ sz: 1400, color: red })), ['slides.*.shapes.*.paragraphs.*.runs.*.sz']);
  assert.deepEqual(differs(up({ sz: 1200, color: red }), ours({ sz: 1200 })), ['slides.*.shapes.*.paragraphs.*.runs.*.color']);
  // A defRPr field outside the rule keeps the list style compared.
  assert.deepEqual(differs(up({ sz: 1200, b: true }), ours({ sz: 1200 })), ['slides.*.shapes.*.listStyle', 'slides.*.shapes.*.paragraphs.*.runs.*.sz']);
  // Only a level-1 defRPr is lifted (review m1).
  const lvl2 = up({ sz: 1200 });
  lvl2.shapes[0].listStyle[0].level = 'lvl2pPr';
  assert.deepEqual(differs(lvl2, ours({ sz: 1200 })), ['slides.*.shapes.*.listStyle', 'slides.*.shapes.*.paragraphs.*.runs.*.sz']);
  // Only slide numbers: another placeholder's list style is compared.
  const body = { ...up({ sz: 1200 }).shapes[0], placeholder: { type: 2, layoutName: 'n' } };
  assert.deepEqual(differs(slide(body), slide({ ...ours({ sz: 1200 }).shapes[0], placeholder: { type: 2, layoutName: 'n' } })),
    ['slides.*.shapes.*.listStyle', 'slides.*.shapes.*.paragraphs.*.runs.*.sz']);
});

// Review M1 (PR #950 round 1): hand-edited upstream output must show up in the
// dump comparison. Needs PYTHON with python-pptx 1.0.2 (ci.sh sets it).
test('dump.py sees slide-number run formatting, border fills, line ends, underline and strike', { skip: !process.env.PYTHON && 'PYTHON not set' }, async () => {
  const { execFileSync } = await import('node:child_process');
  const { mkdtempSync, rmSync, writeFileSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { join } = await import('node:path');
  const { default: PptxGenJS } = await import('pptxgenjs');
  const { default: JSZip } = await import('jszip');
  const pres = new PptxGenJS();
  const s = pres.addSlide();
  s.slideNumber = { x: 1, y: 1, color: '0088CC', fontSize: 12 };
  s.addTable([[{ text: 'a', options: { border: [null, 0, { pt: '1', color: 'CFCFCF' }, null] } }]], { x: 0.5, y: 0.5, colW: [3] });
  s.addShape('line', { x: 1, y: 3, w: 3, h: 0, line: { color: 'FF0000', width: 2, beginArrowType: 'arrow', endArrowType: 'oval' } });
  s.addText([{ text: 'x', options: { strike: true, underline: { style: 'sng' } } }], { x: 1, y: 4, w: 3, h: 1 });
  const original = await pres.write({ outputType: 'nodebuffer' });
  const dir = mkdtempSync(join(tmpdir(), 'pptxgenjs-dump-'));
  const dumpOf = async edit => {
    const zip = await JSZip.loadAsync(original);
    const xml = await zip.file('ppt/slides/slide1.xml').async('string');
    const edited = edit(xml);
    assert.notEqual(edited, xml, 'the edit applies');
    const file = join(dir, 'edited.pptx');
    writeFileSync(file, await zip.file('ppt/slides/slide1.xml', edited).generateAsync({ type: 'nodebuffer' }));
    return JSON.parse(execFileSync(process.env.PYTHON, ['-I', new URL('dump.py', import.meta.url).pathname, file], { encoding: 'utf8' }))[0];
  };
  try {
    const base = await dumpOf(xml => xml + ' ');
    const changed = async edit => [...new Set(compare(base.slides[0], (await dumpOf(edit)).slides[0], 'slides.0', 'slides.*').map(d => d.generic))];
    assert.deepEqual(await changed(xml => xml.replace('<a:defRPr sz="1200">', '<a:defRPr sz="4800">')), ['slides.*.shapes.*.listStyle.*.defRPr.sz']);
    assert.deepEqual(await changed(xml => xml.replace('<a:srgbClr val="0088CC"/></a:solidFill></a:defRPr>', '<a:srgbClr val="FF0000"/></a:solidFill></a:defRPr>')), ['slides.*.shapes.*.listStyle.*.defRPr.color.srgb']);
    assert.deepEqual(await changed(xml => xml.replace(/(<a:fld [^>]*><a:rPr) b="0"/, '$1 b="1"')), ['slides.*.shapes.*.paragraphs.*.runs.*.b']);
    assert.deepEqual(await changed(xml => xml.replace(/(<a:lnL [^>]*>)<a:noFill\/>/, '$1')), ['slides.*.shapes.*.rows.*.cells.*.borders.l.fill.type']);
    assert.deepEqual(await changed(xml => xml.replace(/(<a:lnR [^>]*>)<a:noFill\/>/, '$1<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs></a:gsLst></a:gradFill>')),
      ['slides.*.shapes.*.rows.*.cells.*.borders.r.fill.type', 'slides.*.shapes.*.rows.*.cells.*.borders.r.fill.stops']);
    // Review M1 (PR #962): a table cell's endParaRPr size, 48 pt against 12 pt.
    assert.deepEqual(await changed(xml => xml.replace(/(<a:endParaRPr lang="en-US") sz="1200"/, '$1 sz="4800"')),
      ['slides.*.shapes.*.rows.*.cells.*.paragraphs.*.endPara.sz']);
    assert.deepEqual(await changed(xml => xml.replace('<a:headEnd type="arrow"/>', '<a:headEnd type="triangle"/>')), ['slides.*.shapes.*.line.head.type']);
    assert.deepEqual(await changed(xml => xml.replace('<a:tailEnd type="oval"/>', '')), ['slides.*.shapes.*.line.tail']);
    // Review m1 (PR #964 round 1): u and strike are attributes of a:rPr.
    assert.deepEqual(await changed(xml => xml.replace('strike="sngStrike"', 'strike="dblStrike"')), ['slides.*.shapes.*.paragraphs.*.runs.*.strike']);
    assert.deepEqual(await changed(xml => xml.replace('u="sng"', 'u="dbl"')), ['slides.*.shapes.*.paragraphs.*.runs.*.u']);
    // src/gen-xml.ts:422: `isTextBox` is compared (M1 unit B).
    assert.deepEqual(await changed(xml => xml.replace('<p:cNvSpPr/>', '<p:cNvSpPr txBox="1"/>')), ['slides.*.shapes.*.txBox']);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
