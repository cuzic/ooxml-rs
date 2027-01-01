// Unit checks of the ADR-0037 harness's classification and comparison rules.
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { compare, dropEmptyTextBody, expectedRefusal, goldenRefusal, loadGoldenDumps, loadGoldens, mergeGoldens, milestoneOf, outputIds, scoreModule, unusedGoldens, upstreamHandling } from './scoreboard.mjs';
import { optionsOf } from './milestones.mjs';
import { contracts } from '../../pptxgenjs-option-contracts.mjs';
import { coveredOptions, decks } from './cases/index.mjs';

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

const knownDifferences = JSON.parse(readFileSync(new URL('known-differences.json', import.meta.url), 'utf8')).entries;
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
  // text-object-name-escaped-twice (src/gen-objects.ts:1030-1032): only the exact pair.
  assert.deepEqual(differs(slide({ ...shape, name: '&lt;&amp;&gt;&quot;' }), slide({ ...shape, name: '<&>"' })), []);
  assert.deepEqual(differs(slide({ ...shape, name: '&lt;&amp;&gt;&quot;' }), slide({ ...shape, name: '<&>' })), ['slides.*.shapes.*.name']);
  assert.deepEqual(differs(slide({ ...shape, name: '&amp;' }), slide({ ...shape, name: '&' })), ['slides.*.shapes.*.name']);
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

// ADR-0037 M1 additional unit C: known differences that hold only for the default values.
test('harness known differences: shadow scale and skew, table border join, empty text body', () => {
  // src/gen-xml.ts:528,623: upstream writes sx/sy 100000 and kx/ky 0 on every outer shadow.
  const shadow = extra => ({ kind: 'outer', blurRad: 1, dist: 1, dir: 1, algn: 'bl', rotWithShape: false,
    sx: null, sy: null, kx: null, ky: null, color: null, ...extra });
  const defaults = { sx: 100000, sy: 100000, kx: 0, ky: 0 };
  assert.deepEqual(differs(slide({ shadow: shadow(defaults) }), slide({ shadow: shadow() })), []);
  for (const [key, value] of [['sx', 50000], ['sy', 0], ['kx', 1], ['ky', -60000]]) {
    assert.deepEqual(differs(slide({ shadow: shadow({ ...defaults, [key]: value }) }), slide({ shadow: shadow() })),
      [`slides.*.shapes.*.shadow.${key}`]);
  }
  // Ours writing another value still fails against upstream's default.
  assert.deepEqual(differs(slide({ shadow: shadow(defaults) }), slide({ shadow: shadow({ sx: 90000 }) })), ['slides.*.shapes.*.shadow.sx']);
  // src/gen-xml.ts:358: a:round on table cell edges only; a straight edge draws the same with any join.
  const edge = join => ({ w: 12700, join });
  const table = join => slide({ rows: [{ cells: [{ borders: { l: edge(join), r: edge(join), t: edge(join), b: edge(join) } }] }] });
  assert.deepEqual(differs(table('round'), table(null)), []);
  assert.deepEqual(differs(table('bevel'), table(null)), ['l', 'r', 't', 'b'].map(k => `slides.*.shapes.*.rows.*.cells.*.borders.${k}.join`));
  assert.deepEqual(differs(table('round'), table('miter')), ['l', 'r', 't', 'b'].map(k => `slides.*.shapes.*.rows.*.cells.*.borders.${k}.join`));
  // A shape's outline has corners: its join is compared.
  assert.deepEqual(differs(slide({ line: edge('round') }), slide({ line: edge(null) })), ['slides.*.shapes.*.line.join']);
  // src/gen-objects.ts:676, src/gen-xml.ts:1160: no p:txBody for a shape without text.
  const rule = knownDifferences.find(r => r.id === 'empty-text-body');
  const blank = { align: null, level: null, marL: null, marR: null, indent: null, rtl: null, spaceBefore: null,
    spaceAfter: null, lineSpacing: null, tabs: null, bullet: null, runs: [], endPara: null };
  const none = { bodyPr: null, listStyle: null, paragraphs: [] };
  const body = (paragraphs = [blank], bodyPr = rule.bodyPr) => ({ bodyPr, listStyle: null, paragraphs });
  assert.deepEqual(differs(slide(none), slide(body())), []);
  assert.deepEqual(dropEmptyTextBody(none, body(), rule.bodyPr), { ...none });
  // Text, a second paragraph, a paragraph field or another bodyPr keep the body compared.
  assert.deepEqual(differs(slide(none), slide(body([{ ...blank, runs: [{ text: 'a' }] }]))),
    ['slides.*.shapes.*.bodyPr', 'slides.*.shapes.*.paragraphs']);
  assert.deepEqual(differs(slide(none), slide(body([blank, blank]))), ['slides.*.shapes.*.bodyPr', 'slides.*.shapes.*.paragraphs']);
  for (const field of [{ bullet: { type: 'none' } }, { endPara: { sz: 4800 } }]) {
    assert.deepEqual(differs(slide(none), slide(body([{ ...blank, ...field }]))), ['slides.*.shapes.*.bodyPr', 'slides.*.shapes.*.paragraphs']);
  }
  assert.deepEqual(differs(slide(none), slide({ ...body(), listStyle: [] })), ['slides.*.shapes.*.bodyPr', 'slides.*.shapes.*.listStyle', 'slides.*.shapes.*.paragraphs']);
  assert.deepEqual(differs(slide(none), slide(body([blank], { ...rule.bodyPr, autofit: { mode: 'shape' } }))),
    ['slides.*.shapes.*.bodyPr', 'slides.*.shapes.*.paragraphs']);
  // Upstream with a body is compared as before, also against ours' empty body.
  assert.deepEqual(differs(slide(body()), slide(none)), ['slides.*.shapes.*.bodyPr', 'slides.*.shapes.*.paragraphs']);
  assert.deepEqual(differs(slide(body([{ ...blank, runs: [{ text: 'a' }] }])), slide(body())), ['slides.*.shapes.*.paragraphs.*.runs']);
});

// Issue #973: bodyPr fields dump.py reads nowhere else, covered table cells,
// sizing fill rectangles, shape line dashes and rtlCol.
test('harness known differences: empty bodies are really empty, fillRect, prstDash solid, rtlCol', () => {
  const rule = knownDifferences.find(r => r.id === 'empty-text-body');
  const blank = { align: null, level: null, marL: null, marR: null, indent: null, rtl: null, spaceBefore: null,
    spaceAfter: null, lineSpacing: null, tabs: null, bullet: null, runs: [], endPara: null };
  const none = { bodyPr: null, listStyle: null, paragraphs: [] };
  const body = (bodyPr = rule.bodyPr, paragraphs = [blank]) => ({ bodyPr, listStyle: null, paragraphs });
  // PR #971 round 1 m1: an attribute or child outside the read fields keeps the body compared.
  for (const other of [{ rot: '5400000' }, { numCol: '2' }, { vertOverflow: 'clip' }, { prstTxWarp: '<a:prstTxWarp/>' }]) {
    assert.deepEqual(differs(slide(none), slide(body({ ...rule.bodyPr, other }))), ['slides.*.shapes.*.bodyPr', 'slides.*.shapes.*.paragraphs']);
  }
  // src/gen-xml.ts:291-293: a covered cell is `<a:tcPr/>` upstream; ours' empty body is known, text is not.
  const cell = (extra = {}) => ({ hMerge: true, borders: { l: null, r: null, t: null, b: null }, ...none, ...extra });
  const table = c => slide({ rows: [{ cells: [c] }] });
  assert.deepEqual(differs(table(cell()), table(cell(body()))), []);
  // PR #976 round 1 M1: only when the cell is covered on both sides.
  assert.deepEqual(differs(table(cell()), table(cell({ ...body(), hMerge: null }))),
    ['slides.*.shapes.*.rows.*.cells.*.hMerge', 'slides.*.shapes.*.rows.*.cells.*.bodyPr', 'slides.*.shapes.*.rows.*.cells.*.paragraphs']);
  assert.deepEqual(differs(table(cell({ hMerge: null })), table(cell(body()))),
    ['slides.*.shapes.*.rows.*.cells.*.hMerge', 'slides.*.shapes.*.rows.*.cells.*.bodyPr', 'slides.*.shapes.*.rows.*.cells.*.paragraphs']);
  assert.deepEqual(differs(table(cell({ hMerge: null })), table(cell({ ...body(), hMerge: null }))),
    ['slides.*.shapes.*.rows.*.cells.*.bodyPr', 'slides.*.shapes.*.rows.*.cells.*.paragraphs']);
  assert.deepEqual(differs(table(cell({ hMerge: null, vMerge: true })), table(cell({ ...body(), hMerge: null, vMerge: true }))), []);
  assert.deepEqual(differs(table(cell()), table(cell(body(rule.bodyPr, [{ ...blank, runs: [{ text: 'a' }] }])))),
    ['slides.*.shapes.*.rows.*.cells.*.bodyPr', 'slides.*.shapes.*.rows.*.cells.*.paragraphs']);
  // A covered cell's border is not known (issue #973: ours writes none there now).
  const edge = { w: 12700, dash: 'solid' };
  assert.deepEqual(differs(table(cell()), table(cell({ ...body(), borders: { l: null, r: edge, t: null, b: null } }))),
    ['slides.*.shapes.*.rows.*.cells.*.borders.r']);
  // src/gen-xml.ts:55,65,76: `<a:stretch/>` against a zero fillRect only.
  const zero = { l: 0, t: 0, r: 0, b: 0 };
  assert.deepEqual(differs(slide({ fillRect: null }), slide({ fillRect: zero })), []);
  assert.deepEqual(differs(slide({ fillRect: null }), slide({ fillRect: { ...zero, l: 5000 } })), ['slides.*.shapes.*.fillRect']);
  assert.deepEqual(differs(slide({ fillRect: { ...zero, b: 1 } }), slide({ fillRect: zero })), ['slides.*.shapes.*.fillRect.b']);
  assert.deepEqual(differs(slide({ fillRect: zero }), slide({ fillRect: null })), ['slides.*.shapes.*.fillRect']);
  // src/gen-objects.ts:688, src/gen-xml.ts:511: upstream's default solid dash against none.
  const line = (dash, extra = {}) => slide({ style: false, placeholder: null, line: { w: 12700, dash }, ...extra });
  assert.deepEqual(differs(line('solid'), line(null)), []);
  // PR #976 round 1 n1: a p:style or a placeholder could supply another dash.
  assert.deepEqual(differs(line('solid', { style: true }), line(null, { style: true })), ['slides.*.shapes.*.line.dash']);
  const ph = { placeholder: { type: 2, layoutName: 'n' } };
  assert.deepEqual(differs(line('solid', ph), line(null, ph)), ['slides.*.shapes.*.line.dash']);
  assert.deepEqual(differs(slide({ line: { w: 12700, dash: 'solid' } }), slide({ line: { w: 12700, dash: null } })), ['slides.*.shapes.*.line.dash']);
  assert.deepEqual(differs(line('dash'), line(null)), ['slides.*.shapes.*.line.dash']);
  assert.deepEqual(differs(line('solid'), line('sysDash')), ['slides.*.shapes.*.line.dash']);
  assert.deepEqual(differs(line(null), line('solid')), ['slides.*.shapes.*.line.dash']);
  // A table edge's dash is compared as before.
  const border = dash => table({ borders: { l: { dash }, r: null, t: null, b: null } });
  assert.deepEqual(differs(border('solid'), border(null)), ['slides.*.shapes.*.rows.*.cells.*.borders.l.dash']);
  // src/gen-xml.ts:1089,1124: rtlCol="0" alone, nothing else.
  const other = o => slide({ bodyPr: { ...rule.bodyPr, other: o } });
  assert.deepEqual(differs(other({ rtlCol: '0' }), other(null)), []);
  assert.deepEqual(differs(other({ rtlCol: '1' }), other(null)), ['slides.*.shapes.*.bodyPr.other']);
  assert.deepEqual(differs(other({ rtlCol: '0', numCol: '2' }), other(null)), ['slides.*.shapes.*.bodyPr.other']);
  assert.deepEqual(differs(other({ rtlCol: '0' }), other({ numCol: '2' })), ['slides.*.shapes.*.bodyPr.other.rtlCol', 'slides.*.shapes.*.bodyPr.other.numCol']);
});

// Review M1 (PR #950 round 1): hand-edited upstream output must show up in the
// dump comparison. Needs PYTHON with python-pptx 1.0.2 (ci.sh sets it).
test('dump.py sees slide-number run formatting, border fills, line ends, underline, strike, bullets, joins, alpha, shadows, bodyPr extras, fillRect, dashes and covered cells', { skip: !process.env.PYTHON && 'PYTHON not set' }, async () => {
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
  s.addText('n', { x: 1, y: 5, w: 3, h: 1, bullet: { type: 'number' } });
  const png = 'image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
  s.addImage({ data: png, x: 4, y: 1, w: 1, h: 1, transparency: 50, shadow: { type: 'outer' } });
  s.addShape('rect', { x: 5, y: 5, w: 1, h: 1, objectName: 'Rect' });
  // Issue #973: a shape line, a sizing picture and a colspan.
  s.addShape('rect', { x: 6, y: 5, w: 1, h: 1, line: { color: '00FF00', width: 1 } });
  s.addImage({ data: png, x: 7, y: 1, w: 2, h: 1, sizing: { type: 'contain', w: 2, h: 1 } });
  s.addTable([[{ text: 'ab', options: { colspan: 2 } }]], { x: 0.5, y: 6, colW: [1, 1] });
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
    // PR #964 round 2 m1: numbered bullets' size and face, table edges' join (src/gen-xml.ts:894, :358).
    assert.deepEqual(await changed(xml => xml.replace('<a:buSzPct val="100000"/><a:buFont typeface="+mj-lt"/>', '<a:buSzPct val="50000"/><a:buFont typeface="+mj-lt"/>')),
      ['slides.*.shapes.*.paragraphs.*.bullet.size.pct']);
    assert.deepEqual(await changed(xml => xml.replace('<a:buFont typeface="+mj-lt"/>', '<a:buFont typeface="Arial"/>')),
      ['slides.*.shapes.*.paragraphs.*.bullet.font']);
    assert.deepEqual(await changed(xml => xml.replace('<a:buFont typeface="+mj-lt"/>', '')), ['slides.*.shapes.*.paragraphs.*.bullet.font']);
    assert.deepEqual(await changed(xml => xml.replace('<a:round/>', '<a:bevel/>')), ['slides.*.shapes.*.rows.*.cells.*.borders.b.join']);
    // ADR-0037 M1 additional unit C: picture transparency and outer shadow scale/skew (src/gen-xml.ts:590, :623).
    assert.deepEqual(await changed(xml => xml.replace('<a:alphaModFix amt="50000"/>', '<a:alphaModFix amt="40000"/>')), ['slides.*.shapes.*.alphaMod']);
    assert.deepEqual(await changed(xml => xml.replace(/<a:outerShdw sx="100000" sy="100000" kx="0" ky="0"/, '<a:outerShdw sx="50000" sy="100000" kx="0" ky="600000"')),
      ['slides.*.shapes.*.shadow.sx', 'slides.*.shapes.*.shadow.ky']);
    // src/gen-objects.ts:676, src/gen-xml.ts:1160: ours' empty body on a shape without text is known; text in it is not.
    const body = inner => xml => xml.replace(/(name="Rect"[\s\S]*?<\/p:spPr>)<\/p:sp>/, `$1<p:txBody><a:bodyPr/><a:lstStyle/>${inner}</p:txBody></p:sp>`);
    assert.deepEqual(await changed(body('<a:p/>')), []);
    assert.deepEqual(await changed(body('<a:p><a:r><a:t>x</a:t></a:r></a:p>')), ['slides.*.shapes.*.bodyPr', 'slides.*.shapes.*.paragraphs']);
    assert.deepEqual(await changed(body('<a:p><a:pPr algn="ctr"/></a:p>')), ['slides.*.shapes.*.bodyPr', 'slides.*.shapes.*.paragraphs']);
    // PR #971 round 1 m1: bodyPr attributes and children dump.py reads nowhere else keep the body compared.
    assert.deepEqual(await changed(xml => body('<a:p/>')(xml).replace(/(name="Rect"[\s\S]*?)<a:bodyPr\/>/,
      '$1<a:bodyPr rot="5400000" numCol="2" vertOverflow="clip"><a:prstTxWarp prst="textArchUp"><a:avLst/></a:prstTxWarp></a:bodyPr>')),
    ['slides.*.shapes.*.bodyPr', 'slides.*.shapes.*.paragraphs']);
    assert.deepEqual(await changed(xml => body('<a:p/>')(xml).replace(/(name="Rect"[\s\S]*?)<a:bodyPr\/>/, '$1<a:bodyPr rot="5400000"/>')),
      ['slides.*.shapes.*.bodyPr', 'slides.*.shapes.*.paragraphs']);
    // src/gen-xml.ts:1089: rtlCol="0" is known, another value is not.
    assert.deepEqual(await changed(xml => xml.replaceAll(' rtlCol="0"', '')), []);
    assert.deepEqual(await changed(xml => xml.replace(' rtlCol="0"', ' rtlCol="1"')), ['slides.*.shapes.*.bodyPr.other.rtlCol']);
    // src/gen-xml.ts:65: the sizing picture's `<a:stretch/>` against ours' empty fillRect; an offset fails.
    assert.deepEqual(await changed(xml => xml.replace('<a:stretch/>', '<a:stretch><a:fillRect/></a:stretch>')), []);
    assert.deepEqual(await changed(xml => xml.replace('<a:stretch/>', '<a:stretch><a:fillRect l="5000"/></a:stretch>')), ['slides.*.shapes.*.fillRect']);
    assert.deepEqual(await changed(xml => xml.replace('<a:stretch><a:fillRect/></a:stretch>', '<a:stretch><a:fillRect t="-5000"/></a:stretch>')), ['slides.*.shapes.*.fillRect.t']);
    // src/gen-xml.ts:511: the shape line's prstDash solid may be missing; another dash fails.
    const shapeLine = /(<a:ln w="12700"><a:solidFill><a:srgbClr val="00FF00"\/><\/a:solidFill>)<a:prstDash val="solid"\/>/;
    assert.deepEqual(await changed(xml => xml.replace(shapeLine, '$1')), []);
    assert.deepEqual(await changed(xml => xml.replace(shapeLine, '$1<a:prstDash val="sysDash"/>')), ['slides.*.shapes.*.line.dash']);
    // PR #976 round 1 n1: with a p:style (lnRef) the missing dash is not known.
    const style = '<p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="0"><a:schemeClr val="accent1"/></a:fillRef>'
      + '<a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="tx1"/></a:fontRef></p:style>';
    assert.deepEqual(await changed(xml => xml.replace(shapeLine, '$1').replace(/(<a:srgbClr val="00FF00"\/><\/a:solidFill><\/a:ln><\/p:spPr>)/, `$1${style}`)),
      ['slides.*.shapes.*.style', 'slides.*.shapes.*.line.dash']);
    // src/gen-xml.ts:291-293: the covered cell may carry an empty body, not a border or text.
    const covered = inner => xml => xml.replace('<a:tc hMerge="1"><a:tcPr/></a:tc>', `<a:tc hMerge="1">${inner}</a:tc>`);
    assert.deepEqual(await changed(covered('<a:txBody><a:bodyPr/><a:lstStyle/><a:p/></a:txBody><a:tcPr/>')), []);
    assert.deepEqual(await changed(covered('<a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>x</a:t></a:r></a:p></a:txBody><a:tcPr/>')),
      ['slides.*.shapes.*.rows.*.cells.*.bodyPr', 'slides.*.shapes.*.rows.*.cells.*.paragraphs']);
    assert.deepEqual(await changed(covered('<a:tcPr><a:lnR w="12700"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:lnR></a:tcPr>')),
      ['slides.*.shapes.*.rows.*.cells.*.borders.r']);
    // src/gen-xml.ts:422: `isTextBox` is compared (M1 unit B).
    assert.deepEqual(await changed(xml => xml.replace('<p:cNvSpPr/>', '<p:cNvSpPr txBox="1"/>')), ['slides.*.shapes.*.txBox']);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// ADR-0037 § Conformance "Inputs" (m5): one generated case per M1 option of the contract.
test('the cases cover every M1 option of the contract', () => {
  // Not exercisable by the harness: a loaded deck's addSlide options (upstream has no
  // `load`) and write's output form (the harness writes a nodebuffer; nothing reaches the dump).
  const outside = ['pres.addSlide.loaded.sectionTitle', 'pres.addSlide.loaded.masterName', 'pres.addSlide.loaded.layoutPart',
    'pres.write.outputType', 'pres.write.compression'];
  const m1 = Object.entries(contracts).flatMap(([api, keys]) => keys.map(key => `${api}.${key}`)).filter(f => milestoneOf(f) === 'M1');
  assert.deepEqual(m1.filter(f => !coveredOptions.has(f) && !outside.includes(f)), []);
  assert.deepEqual(outside.filter(f => !m1.includes(f) || coveredOptions.has(f)), []);
  // The settings of the § Milestones M1 row that are not contract keys.
  for (const api of ['pres.title', 'pres.subject', 'pres.author', 'pres.company', 'pres.revision', 'pres.layout', 'pres.rtlMode',
    'slide.hidden', 'slide.bkgd', 'slide.color', 'slide.addNotes']) assert.ok(coveredOptions.has(api), api);
  const names = decks.map(d => d.name);
  assert.equal(new Set(names).size, names.length);
  for (const deck of decks) {
    assert.match(deck.name, /^case_/);
    for (const c of deck.cases) assert.ok(typeof c.run === 'function' && c.name && c.option, `${deck.name}: ${c.name}`);
  }
});

// ADR-0037 note "M2 の生成ケースと golden の仕組み": one generated case per M2 option of the contract.
test('the cases cover every M2 option of the contract', () => {
  const m2 = optionsOf('M2');
  assert.ok(m2.length > 60, 'the M2 options come from the contract');
  assert.deepEqual(m2.filter(f => !coveredOptions.has(f)), []);
  // The M2 call shapes of `milestones`.
  for (const shape of ['slide.addTable:rows', 'tableCell:string', 'tableCell.text:runs']) assert.ok(coveredOptions.has(shape), shape);
  // M2 cases sit in decks of their own, so no M1 deck's slide is classified M2 by a shared call.
  const m2Decks = decks.filter(d => d.cases.some(c => optionsOf('M2').includes(c.option)));
  assert.deepEqual(m2Decks.map(d => d.name).filter(n => !n.startsWith('case_m2_') && !n.startsWith('case_defect_')), []);
});

// Criterion 5: a refusal fails unless the slide's golden expects it (same code and path).
test('a golden refusal passes only with the same codes and paths, in order', () => {
  const at = (code, api, option, extra = {}) => ({ phase: 'demo', code, api, option, ...extra });
  const golden = { refusals: [{ code: 'UNSUPPORTED_OPTION', path: 'slide.addText.text[0].options.valign' }], reason: 'r' };
  assert.equal(goldenRefusal(golden, [at('UNSUPPORTED_OPTION', 'slide.addText', 'text[0].options.valign')]), null);
  assert.match(goldenRefusal(golden, [at('INVALID_VALUE', 'slide.addText', 'text[0].options.valign')]), /golden expects UNSUPPORTED_OPTION .*, got INVALID_VALUE/);
  assert.match(goldenRefusal(golden, [at('UNSUPPORTED_OPTION', 'slide.addText', 'text[1].options.valign')]), /got UNSUPPORTED_OPTION at slide.addText.text\[1\]/);
  assert.match(goldenRefusal(golden, [at('UNSUPPORTED_OPTION', 'slide.addShape', 'text[0].options.valign')]), /got UNSUPPORTED_OPTION at slide.addShape/);
  assert.match(goldenRefusal(golden, []), /got no refusal/);
  const twice = [at('UNSUPPORTED_OPTION', 'slide.addText', 'text[0].options.valign'), at('UNSUPPORTED_OPTION', 'slide.addText', 'text[0].options.valign')];
  assert.match(goldenRefusal(golden, twice), /golden expects/);
  assert.equal(goldenRefusal({ ...golden, refusals: [...golden.refusals, golden.refusals[0]] }, twice), null);
  assert.match(goldenRefusal(golden, [at('UNSUPPORTED_OPTION', 'slide.addText', 'text[0].options.valign', { phase: 'exception' })]), /golden expects/);
  // An API-level refusal has no option: its path is the API.
  assert.equal(goldenRefusal({ refusals: [{ code: 'UNSUPPORTED_API', path: 'slide.addChart' }], reason: 'r' }, [at('UNSUPPORTED_API', 'slide.addChart')]), null);
});

test('goldens are read from golden/refusals/<module>/<slide>.json and checked', async () => {
  const { mkdtempSync, mkdirSync, rmSync, writeFileSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { join } = await import('node:path');
  const { pathToFileURL } = await import('node:url');
  const dir = mkdtempSync(join(tmpdir(), 'pptxgenjs-golden-'));
  const url = pathToFileURL(dir + '/');
  const write = (file, value) => { mkdirSync(join(dir, file, '..'), { recursive: true }); writeFileSync(join(dir, file), JSON.stringify(value)); };
  try {
    assert.equal(loadGoldens(new URL('missing/', url)).size, 0);
    const golden = { refusals: [{ code: 'UNSUPPORTED_OPTION', path: 'slide.addTable.rows[0][0].options.colW' }], reason: 'owner' };
    write('demo_x/13.1.json', golden);
    assert.deepEqual([...loadGoldens(url)], [['demo_x/13.1', golden]]);
    for (const bad of [{ refusals: [], reason: 'r' }, { refusals: golden.refusals }, { ...golden, extra: 1 },
      { refusals: [{ code: 'X' }], reason: 'r' }, { refusals: [{ code: 'X', path: 'p', option: 'o' }], reason: 'r' }, { ...golden, reason: '' }]) {
      write('demo_x/13.1.json', bad);
      assert.throws(() => loadGoldens(url), /golden\/refusals\/demo_x\/13.1.json: expected/);
    }
    write('demo_x/13.1.json', golden);
    write('demo_x/note.txt', golden);
    assert.throws(() => loadGoldens(url), /golden\/refusals\/demo_x\/note.txt/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  const goldens = new Map([['demo_x/2', {}], ['demo_y/1', {}]]);
  assert.deepEqual(unusedGoldens(goldens, [{ module: 'demo_x', id: '2' }, { module: 'demo_x', id: '3' }]), ['demo_y/1']);
  // PR #1009 nit1: a golden on a case that expects a refusal is reported too.
  assert.deepEqual(unusedGoldens(goldens, [{ module: 'demo_x', id: '2', expect: { code: 'X' } }, { module: 'demo_y', id: '1' }]), ['demo_x/2']);
});

test('the scoreboard passes a refused slide only through its golden', () => {
  // Two slides, both refused on ours; upstream writes them. Nothing is dumped: a golden pass compares nothing.
  const refusal = { phase: 'demo', code: 'UNSUPPORTED_OPTION', api: 'slide.addTable', option: 'rows[0][0].options.colW', message: 'm' };
  const record = (slides, extra = {}) => ({ slideCount: slides.length, write: null, module_: { features: [], refusals: [] }, slides, ...extra });
  const slide = (id, refusals = []) => ({ id, index: id - 1, features: ['slide.addTable', 'slide.addTable:rows'], refusals });
  const records = { upstream: record([slide(1), slide(2)]), ours: record([slide(1, [refusal]), slide(2, [refusal])]) };
  const dumps = { upstream: null, ours: null };
  const path = 'slide.addTable.rows[0][0].options.colW';
  const score = goldens => scoreModule('demo_x', records, dumps, new Map(Object.entries(goldens))).map(s => [s.id, s.pass, s.reason ?? null]);
  assert.deepEqual(score({}), [['1', false, `refused: UNSUPPORTED_OPTION at ${path}`], ['2', false, `refused: UNSUPPORTED_OPTION at ${path}`]]);
  assert.deepEqual(score({ 'demo_x/1': { refusals: [{ code: 'UNSUPPORTED_OPTION', path }] } }),
    [['1', true, null], ['2', false, `refused: UNSUPPORTED_OPTION at ${path}`]]);
  assert.deepEqual(score({ 'demo_x/1': { refusals: [{ code: 'INVALID_VALUE', path }] } })[0],
    ['1', false, `golden expects INVALID_VALUE at ${path}, got UNSUPPORTED_OPTION at ${path}`]);
  assert.deepEqual(score({ 'demo_x/1': { refusals: [{ code: 'UNSUPPORTED_OPTION', path: 'slide.addTable.colW' }] } })[0],
    ['1', false, `golden expects UNSUPPORTED_OPTION at slide.addTable.colW, got UNSUPPORTED_OPTION at ${path}`]);
  assert.equal(scoreModule('demo_x', records, dumps, new Map([['demo_x/1', { refusals: [{ code: 'UNSUPPORTED_OPTION', path }] }]]))[0].golden, true);
  // A golden does not excuse a setup refusal of the module.
  const setup = { ...records, ours: { ...records.ours, module_: { features: [], refusals: [{ ...refusal, phase: 'setup' }] } } };
  assert.match(scoreModule('demo_x', setup, dumps, new Map([['demo_x/1', { refusals: [{ code: 'UNSUPPORTED_OPTION', path }] }]]))[0].reason, /^setup refused/);
  // PR #1009 M1: a write refusal fails the slide whatever its golden says, the deck's or the slide's own.
  const one = new Map([['demo_x/1', { refusals: [{ code: 'UNSUPPORTED_OPTION', path }] }]]);
  const writeRefusal = { phase: 'write', code: 'BUILD', api: 'pres.write', rust: 'InvalidPlan', message: 'm' };
  const deckWrite = { ...records, ours: { ...records.ours, write: writeRefusal } };
  assert.match(scoreModule('demo_x', deckWrite, dumps, one)[0].reason, /^write refused: BUILD/);
  const slideWrite = { ...records, ours: { ...records.ours, slides: [{ ...slide(1, [refusal]), write: writeRefusal }, slide(2, [refusal])] } };
  assert.match(scoreModule('demo_x', slideWrite, dumps, one)[0].reason, /^write refused: BUILD/);
  // PR #1009 m1: the refused call must have left nothing on the slide, as for an expected refusal.
  const left = { ...records, ours: { ...records.ours, slides: [{ ...slide(1, [refusal]), leftover: ['a shape'] }, slide(2, [refusal])] } };
  assert.match(scoreModule('demo_x', left, dumps, one)[0].reason, /ours' slide has a shape/);
  // A golden for a slide ours does not refuse fails.
  const accepted = { ...records, ours: record([slide(1), slide(2)]) };
  assert.match(scoreModule('demo_x', accepted, dumps, new Map([['demo_x/1', { refusals: [{ code: 'UNSUPPORTED_OPTION', path }] }]]))[0].reason, /got no refusal/);
});

// Owner decision 2027-01-01: a golden dump replaces the comparison with upstream, exactly.
test('a golden dump is compared exactly instead of upstream', async () => {
  const shape = y => ({ kind: 'sp', rect: { x: 0, y, cx: 1, cy: 1 } });
  const record = (refusals = []) => ({ slideCount: 1, write: null, module_: { features: [], refusals: [] },
    slides: [{ id: 1, index: 0, features: ['slide.addText'], refusals }] });
  const dumps = { upstream: { deck: {}, slides: [{ shapes: [shape(6)] }] }, ours: { deck: {}, slides: [{ shapes: [shape(1)] }] } };
  const records = { upstream: record(), ours: record() };
  const g = (y, extra = { allowedDiffs: ['slides.*.shapes.*.rect.y'] }) => ({ slide: { shapes: [shape(y)] }, ...extra, reason: 'r' });
  const score = (golden, recs = records, d = dumps) => scoreModule('demo_x', recs, d, new Map([['demo_x/1', golden]]))[0];
  assert.equal(score(g(1)).golden, 'dump');
  assert.equal(score(g(1)).pass, true);
  // Exact: the ±1 EMU tolerance of the upstream comparison does not apply.
  const off = score(g(2));
  assert.equal(off.pass, false);
  assert.equal(off.reason, 'differs from its golden dump');
  assert.deepEqual(off.differences.map(d => d.text), ['2 != 1']);
  assert.match(score(g(1), { ...records, ours: record([{ phase: 'demo', code: 'UNSUPPORTED_OPTION', api: 'slide.addText', option: 'x' }]) }).reason, /^refused:/);
  assert.match(score(g(1), records, { ...dumps, ours: null }).reason, /^no output slide/);
  // The deck is still compared with upstream.
  assert.match(score(g(1), records, { ...dumps, ours: { ...dumps.ours, deck: { title: 't' } } }).differences[0].generic, /^deck/);

  // PR #1016 m1: the golden is checked against upstream; each broken rule is a golden error.
  const broken = golden => { const s = score(golden); assert.equal(s.pass, false); assert.equal(s.goldenError, true); return s.reason; };
  // upstream differs outside allowedDiffs (x as well as y)
  assert.match(broken({ ...g(1), slide: { shapes: [{ ...shape(1), rect: { ...shape(1).rect, x: 5 } }] } }), /outside allowedDiffs: slides\.\*\.shapes\.\*\.rect\.x/);
  // upstream equals the golden: stale
  assert.match(score(g(6), { ...records, ours: record() }, { ...dumps, ours: { deck: {}, slides: [{ shapes: [shape(6)] }] } }).reason, /equal to upstream, stale/);
  // "unavailable" while upstream wrote a readable slide
  assert.match(broken(g(1, { upstream: 'unavailable' })), /upstream wrote a readable slide/);
  // upstream unreadable: "unavailable" compares with the golden only; allowedDiffs is an error
  const noUp = { ...dumps, upstream: null };
  assert.equal(score(g(1, { upstream: 'unavailable' }), records, noUp).pass, true);
  assert.equal(score(g(2, { upstream: 'unavailable' }), records, noUp).reason, 'differs from its golden dump');
  assert.match(score(g(1), records, noUp).reason, /upstream has no readable slide/);
  // upstream threw on the slide's call: unavailable as well
  const threw = { ...records, upstream: record([{ phase: 'demo', code: 'ERROR', message: 'boom' }]) };
  assert.equal(score(g(1, { upstream: 'unavailable' }), threw).pass, true);

  const { mkdtempSync, mkdirSync, rmSync, writeFileSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { join } = await import('node:path');
  const { pathToFileURL } = await import('node:url');
  const dir = mkdtempSync(join(tmpdir(), 'pptxgenjs-golden-dump-'));
  const url = pathToFileURL(dir + '/');
  const write = value => { mkdirSync(join(dir, 'demo_x'), { recursive: true }); writeFileSync(join(dir, 'demo_x/4.json'), JSON.stringify(value)); };
  try {
    const golden = { slide: { shapes: [] }, allowedDiffs: ['slides.*.shapes'], reason: 'owner' };
    write(golden);
    assert.deepEqual([...loadGoldenDumps(url)], [['demo_x/4', golden]]);
    const unavailable = { slide: { shapes: [] }, upstream: 'unavailable', reason: 'owner' };
    write(unavailable);
    assert.deepEqual([...loadGoldenDumps(url)], [['demo_x/4', unavailable]]);
    for (const bad of [{ slide: { shapes: [] }, reason: 'r' }, { ...golden, reason: '' }, { ...golden, slide: [] }, { ...golden, slide: null }, { ...golden, extra: 1 },
      { ...golden, allowedDiffs: [] }, { ...golden, allowedDiffs: [1] }, { ...golden, upstream: 'unavailable' }, { ...unavailable, upstream: 'other' }]) {
      write(bad);
      assert.throws(() => loadGoldenDumps(url), /golden\/dumps\/demo_x\/4.json: expected/);
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  assert.throws(() => mergeGoldens(new Map([['demo_x/4', {}]]), new Map([['demo_x/4', {}]])), /demo_x\/4/);
  assert.deepEqual([...mergeGoldens(new Map([['a/1', 1]]), new Map([['a/2', 2]])).keys()], ['a/1', 'a/2']);
  // An unused golden dump is reported like an unused golden refusal.
  assert.deepEqual(unusedGoldens(mergeGoldens(new Map(), new Map([['demo_x/9', {}]])), [{ module: 'demo_x', id: '1' }]), ['demo_x/9']);
});

// run-demo.mjs: a case's presentation calls before its addSlide (its defineSlideMaster) are the case's own.
test('a case deck records a definition before the case slide on that slide', { skip: !process.env.PYTHON && 'PYTHON not set' }, async () => {
  const { execFileSync } = await import('node:child_process');
  const { mkdtempSync, readFileSync, rmSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { join } = await import('node:path');
  const here = new URL('.', import.meta.url).pathname;
  const dir = mkdtempSync(join(tmpdir(), 'pptxgenjs-pending-'));
  try {
    execFileSync(process.execPath, [join(here, 'run-demo.mjs'), 'ours', 'case_m2_pres.defineSlideMaster.text', join(dir, 'o.pptx'), join(dir, 'o.json')]);
    const record = JSON.parse(readFileSync(join(dir, 'o.json'), 'utf8'));
    assert.deepEqual(record.module_.refusals, []);
    assert.ok(!record.module_.features.includes('pres.defineSlideMaster'));
    for (const slide of record.slides) assert.ok(slide.features.includes('pres.defineSlideMaster'), slide.case.name);
    const refused = record.slides.find(s => s.case.expect);
    assert.deepEqual(refused.refusals.map(r => [r.code, r.api, r.option]), [['INVALID_VALUE', 'pres.defineSlideMaster', 'text']]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('an expected refusal passes only with its code, option and Rust code', () => {
  const at = (code, option, extra = {}) => ({ phase: 'demo', code, api: 'slide.addText', option, ...extra });
  const shadow = { code: 'INVALID_VALUE', option: 'shadow' };
  assert.equal(expectedRefusal(shadow, [at('INVALID_VALUE', 'shadow')]), null);
  // The option under test or a field inside it.
  assert.equal(expectedRefusal(shadow, [at('INVALID_VALUE', 'shadow.type')]), null);
  assert.equal(expectedRefusal(shadow, [at('INVALID_VALUE', 'shadow.')]), null);
  assert.equal(expectedRefusal({ code: 'INVALID_VALUE', option: 'tabStops' }, [at('INVALID_VALUE', 'tabStops[0]')]), null);
  assert.match(expectedRefusal(shadow, [at('INVALID_VALUE', 'shadowColor')]), /expected refusal INVALID_VALUE at shadow, got INVALID_VALUE at slide.addText.shadowColor/);
  assert.match(expectedRefusal(shadow, [at('UNSUPPORTED_OPTION', 'shadow')]), /got UNSUPPORTED_OPTION/);
  assert.match(expectedRefusal(shadow, [at('INVALID_VALUE', 'x')]), /got INVALID_VALUE at slide.addText.x/);
  assert.match(expectedRefusal(shadow, []), /got accepted/);
  // One refused call: a second refusal or an exception of the case itself fails.
  assert.match(expectedRefusal(shadow, [at('INVALID_VALUE', 'shadow'), at('INVALID_VALUE', 'shadow')]), /expected refusal/);
  assert.match(expectedRefusal(shadow, [at('INVALID_VALUE', 'shadow', { phase: 'exception' })]), /expected refusal/);
  assert.equal(expectedRefusal({ code: 'NOT_FOUND' }, [at('NOT_FOUND', undefined)]), null);
  // m5 of PR #975: the refused call left nothing on ours' slide.
  assert.equal(expectedRefusal(shadow, [at('INVALID_VALUE', 'shadow')], undefined, []), null);
  assert.match(expectedRefusal(shadow, [at('INVALID_VALUE', 'shadow')], undefined, ['a shape', 'notes']), /ours' slide has a shape, notes/);
  // At write: the build's refusal with its Rust code.
  const write = { code: 'BUILD', at: 'write', rust: 'LinkSlideNotFound' };
  assert.equal(expectedRefusal(write, [], { phase: 'write', code: 'BUILD', rust: 'LinkSlideNotFound' }), null);
  assert.match(expectedRefusal(write, [], { phase: 'write', code: 'BUILD', rust: 'InvalidPlan' }), /got BUILD at .*InvalidPlan/);
  assert.match(expectedRefusal(write, [], undefined), /no write refusal/);
  assert.match(expectedRefusal(write, [at('BUILD', undefined)], undefined), /no write refusal/);
});

test('upstream handling names what upstream threw, warned or wrote', () => {
  assert.equal(upstreamHandling({ refusals: [{ message: 'boom' }], warnings: ['w'] }), 'throws: boom');
  assert.equal(upstreamHandling({ refusals: [], warnings: ['careful'] }, { message: 'x' }), 'warns: careful');
  assert.equal(upstreamHandling({ refusals: [] }, { message: 'bad zip' }), 'write throws: bad zip');
  assert.equal(upstreamHandling({ refusals: [], warnings: [] }), 'accepts');
});

// M1 cases: upstream writes tooltip="" on every link and action="" on a run's URL link
// (src/gen-xml.ts:415, 418, 563, 567, 1008, 1011); only those empty values are known.
test('harness known differences: empty link tooltip and run link action', () => {
  const link = (extra = {}) => ({ target: { url: 'https://example.com/' }, tooltip: '', action: '', ...extra });
  const shape = (shapeLink, runLink) => slide({ link: shapeLink, paragraphs: [{ runs: [{ text: 'a', link: runLink }] }] });
  assert.deepEqual(differs(shape(link(), link()), shape(link({ tooltip: null, action: null }), link({ tooltip: null, action: null }))),
    ['slides.*.shapes.*.link.action']);
  assert.deepEqual(differs(shape({ tooltip: '' }, link()), shape({ tooltip: null }, link({ tooltip: null, action: null }))), []);
  assert.deepEqual(differs(shape({ tooltip: 'Go' }, link({ tooltip: 'Go' })), shape({ tooltip: null }, link({ tooltip: null, action: null }))),
    ['slides.*.shapes.*.link.tooltip', 'slides.*.shapes.*.paragraphs.*.runs.*.link.tooltip']);
  assert.deepEqual(differs(shape({ tooltip: '' }, link()), shape({ tooltip: 'Go' }, link({ tooltip: 'Go', action: null }))),
    ['slides.*.shapes.*.link.tooltip', 'slides.*.shapes.*.paragraphs.*.runs.*.link.tooltip']);
  const jump = 'ppaction://hlinksldjump';
  assert.deepEqual(differs(shape({ tooltip: '' }, link({ action: jump })), shape({ tooltip: null }, link({ tooltip: null, action: null }))),
    ['slides.*.shapes.*.paragraphs.*.runs.*.link.action']);
  assert.deepEqual(differs(shape({ tooltip: '' }, link()), shape({ tooltip: null }, link({ tooltip: null, action: jump }))),
    ['slides.*.shapes.*.paragraphs.*.runs.*.link.action']);
});

// ADR-0037 M2 setup unit: the known differences of the demo_master and demo_table slides.
test('harness known differences: master placeholders, table cell links and autoPage word runs', () => {
  // src/gen-objects.ts:76-83,1029-1032: upstream's layout placeholder keeps the default `Text N` name.
  const ph = (type, layoutName) => slide({ placeholder: { type, layoutName } });
  assert.deepEqual(differs(ph(2, 'Text 2'), ph(2, 'header')), []);
  assert.deepEqual(differs(ph(2, 'Title 1'), ph(2, 'header')), ['slides.*.shapes.*.placeholder.layoutName']);
  // src/gen-xml.ts:1359-1366: an omitted type is OBJECT (7) upstream, body (2) ours; nothing else.
  assert.deepEqual(differs(ph(7, 'Text 1'), ph(2, 'footer')), []);
  assert.deepEqual(differs(ph(7, 'Text 1'), ph(1, 'footer')), ['slides.*.shapes.*.placeholder.type']);
  assert.deepEqual(differs(ph(2, 'Text 1'), ph(7, 'footer')), ['slides.*.shapes.*.placeholder.type']);
  // src/gen-xml.ts:1008,1011 in table cells: only the empty tooltip and action are known.
  const cellLink = (tooltip, action) => slide({ rows: [{ cells: [{ paragraphs: [{ runs: [{ text: 'a', link: { tooltip, action } }] }] }] }] });
  const runLink = 'slides.*.shapes.*.rows.*.cells.*.paragraphs.*.runs.*.link';
  assert.deepEqual(differs(cellLink('', ''), cellLink(null, null)), []);
  assert.deepEqual(differs(cellLink('Go', ''), cellLink(null, null)), [runLink + '.tooltip']);
  assert.deepEqual(differs(cellLink('', 'ppaction://hlinksldjump'), cellLink(null, null)), [runLink + '.action']);
  // src/gen-tables.ts:117-128: one run per word; equal adjacent runs are joined on both sides.
  const run = (text, extra = {}) => ({ text, sz: 1200, color: { srgb: '000000' }, link: null, ...extra });
  const cell = (...runs) => slide({ rows: [{ cells: [{ paragraphs: [{ marL: 0, runs }] }] }] });
  assert.deepEqual(differs(cell(run('First '), run('Name')), cell(run('First Name'))), []);
  assert.deepEqual(differs(cell(run('First '), run('Name')), cell(run('First '), run('Name'))), []);
  // The joined text is compared: a leading or lost space still fails.
  assert.deepEqual(differs(cell(run('First '), run('Name')), cell(run(' First Name'))), ['slides.*.shapes.*.rows.*.cells.*.paragraphs.*.runs.*.text']);
  // Runs that differ in another field are not joined.
  assert.deepEqual(differs(cell(run('First '), run('Name', { b: true })), cell(run('First Name'))),
    ['slides.*.shapes.*.rows.*.cells.*.paragraphs.*.runs', 'slides.*.shapes.*.rows.*.cells.*.paragraphs.*.runs.*.text']);
  // Outside table cells runs are compared one by one.
  const text = (...runs) => slide({ paragraphs: [{ runs }] });
  assert.deepEqual(differs(text(run('First '), run('Name')), text(run('First Name'))),
    ['slides.*.shapes.*.paragraphs.*.runs', 'slides.*.shapes.*.paragraphs.*.runs.*.text']);
});

// The same two rules on hand-edited upstream output read by dump.py.
test('dump.py: link tooltip and action edits are still differences', { skip: !process.env.PYTHON && 'PYTHON not set' }, async () => {
  const { execFileSync } = await import('node:child_process');
  const { mkdtempSync, rmSync, writeFileSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { join } = await import('node:path');
  const { default: PptxGenJS } = await import('pptxgenjs');
  const { default: JSZip } = await import('jszip');
  const pres = new PptxGenJS();
  const s = pres.addSlide();
  s.addShape('rect', { x: 1, y: 1, w: 1, h: 1, hyperlink: { url: 'https://example.com/shape' } });
  s.addText([{ text: 'run', options: { hyperlink: { url: 'https://example.com/run' } } }], { x: 1, y: 3, w: 3, h: 1 });
  const original = await pres.write({ outputType: 'nodebuffer' });
  const dir = mkdtempSync(join(tmpdir(), 'pptxgenjs-links-'));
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
    // Ours' form: no tooltip and no action attribute.
    assert.deepEqual(await changed(xml => xml.replaceAll(' tooltip=""', '').replace(' action=""', '')), []);
    assert.deepEqual(await changed(xml => xml.replace(/(<p:cNvPr[^>]*><a:hlinkClick [^>]*)tooltip=""/, '$1tooltip="Shape"')), ['slides.*.shapes.*.link.tooltip']);
    assert.deepEqual(await changed(xml => xml.replace('tgtFrame="" tooltip=""', 'tgtFrame="" tooltip="Run"')), ['slides.*.shapes.*.paragraphs.*.runs.*.link.tooltip']);
    assert.deepEqual(await changed(xml => xml.replace(' action=""', ' action="ppaction://hlinkshowjump?jump=nextslide"')), ['slides.*.shapes.*.paragraphs.*.runs.*.link.action']);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// PR #976 round 1 M1: merges are compared. demo_table's real output on both
// libraries, with ours' merge attributes removed by hand, must differ from
// upstream on the merge fields. Needs PYTHON and the built package (ci.sh).
test('dump.py compares table merges on the demo_table output', { skip: !process.env.PYTHON && 'PYTHON not set' }, async () => {
  const { execFileSync } = await import('node:child_process');
  const { mkdtempSync, readFileSync, rmSync, writeFileSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { join } = await import('node:path');
  const { default: JSZip } = await import('jszip');
  const here = new URL('.', import.meta.url).pathname;
  const dir = mkdtempSync(join(tmpdir(), 'pptxgenjs-merge-'));
  const dumpOf = file => JSON.parse(execFileSync(process.env.PYTHON, ['-I', join(here, 'dump.py'), file],
    { encoding: 'utf8', maxBuffer: 1 << 28 }))[0];
  try {
    for (const lib of ['upstream', 'ours']) {
      execFileSync(process.execPath, [join(here, 'run-demo.mjs'), lib, 'demo_table', join(dir, `${lib}.pptx`), join(dir, `${lib}.json`)]);
    }
    // Issue #955: EX-3's `newAutoPagedSlides.forEach` runs on both sides, a refused slide's stand-in included.
    for (const lib of ['upstream', 'ours']) {
      const record = JSON.parse(readFileSync(join(dir, `${lib}.json`), 'utf8'));
      assert.deepEqual(record.module_.refusals.filter(r => r.phase === 'exception'), []);
    }
    const zip = await JSZip.loadAsync(readFileSync(join(dir, 'ours.pptx')));
    let edited = 0;
    for (const name of Object.keys(zip.files).filter(n => /^ppt\/slides\/slide\d+\.xml$/.test(n))) {
      const xml = await zip.file(name).async('string');
      const bare = xml.replace(/ (gridSpan|rowSpan|hMerge|vMerge)="[^"]*"/g, '');
      if (bare !== xml) { zip.file(name, bare); edited++; }
    }
    assert.ok(edited > 0, 'ours writes merges in demo_table');
    writeFileSync(join(dir, 'unmerged.pptx'), await zip.generateAsync({ type: 'nodebuffer' }));
    const [up, ours, unmerged] = ['upstream', 'ours', 'unmerged'].map(n => dumpOf(join(dir, `${n}.pptx`)));
    // Slides are paired by harness id, as the scoreboard does (a refused slide shifts positions).
    const [upIds, oursIds] = ['upstream', 'ours'].map(lib => outputIds(JSON.parse(readFileSync(join(dir, `${lib}.json`), 'utf8'))));
    const pairs = [...upIds].filter(([id]) => oursIds.has(id)).map(([id, i]) => [i, oursIds.get(id)]);
    const fields = (a, b) => new Set(pairs.flatMap(([i, j]) => a.slides[i] && b.slides[j] ? compare(a.slides[i], b.slides[j], `slides.${i}`, 'slides.*') : [])
      .map(d => d.generic.replace(/^slides\.\*\.shapes\.\*\.rows\.\*\.cells\.\*\./, '')));
    const merge = ['gridSpan', 'rowSpan', 'hMerge', 'vMerge'];
    // Against upstream, ours has no merge-field difference; without its merges it has.
    assert.deepEqual(merge.filter(f => fields(up, ours).has(f)), []);
    assert.deepEqual(merge.filter(f => fields(up, unmerged).has(f)), merge);
    // Covered cells' empty bodies are no longer dropped once the cells are not covered.
    assert.ok(fields(up, unmerged).has('paragraphs'));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// Issue #955: the same autoPage calls on both libraries, with text added to
// the slides newAutoPagedSlides returns (a new one, a reused one, and the
// list of a later plain addTable), dump alike.
test('newAutoPagedSlides matches upstream through dump.py', { skip: !process.env.PYTHON && 'PYTHON not set' }, async () => {
  const { execFileSync } = await import('node:child_process');
  const { mkdtempSync, rmSync, writeFileSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { join } = await import('node:path');
  const dir = mkdtempSync(join(tmpdir(), 'pptxgenjs-paged-'));
  const build = PptxGenJS => {
    // Fresh inputs per library: upstream writes into its option objects.
    const rows = [...'ABCDEFGHIJ'].map(c => [c, 'row' + c]); // one word: upstream splits runs at spaces (known difference)
    const opts = { x: 0.5, y: 0.5, w: 4, h: 1.65, colW: [1, 3], margin: 0, autoPage: true };
    const pres = new PptxGenJS();
    const first = pres.addSlide();
    const second = pres.addSlide();
    second.addText('second', { x: 5, y: 0.5, w: 3, h: 0.5 });
    first.addTable(rows, opts);
    const paged = first.newAutoPagedSlides;
    assert.equal(paged.length, 2);
    assert.equal(paged[0], second);
    paged.forEach((slide, i) => slide.addText('continued ' + i, { x: 5, y: 1, w: 3, h: 0.5 }));
    paged.at(-1).addTable([['plain']], { x: 0.5, y: 4 });
    assert.deepEqual(paged.at(-1).newAutoPagedSlides, []);
    return pres.write({ outputType: 'nodebuffer' });
  };
  try {
    const dumps = [];
    for (const [name, lib] of [['upstream', 'pptxgenjs'], ['ours', '@ooxml-rs/pptx/pptxgenjs']]) {
      const file = join(dir, name + '.pptx');
      writeFileSync(file, await build((await import(lib)).default));
      dumps.push(JSON.parse(execFileSync(process.env.PYTHON, ['-I', new URL('dump.py', import.meta.url).pathname, file], { encoding: 'utf8' }))[0]);
    }
    const [up, ours] = dumps;
    assert.equal(up.slides.length, 3);
    assert.equal(ours.slides.length, up.slides.length);
    assert.deepEqual(up.slides.map((s, i) => compare(s, ours.slides[i], `slides.${i}`, 'slides.*')), up.slides.map(() => []));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
