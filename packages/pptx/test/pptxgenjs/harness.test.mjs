// Unit checks of the ADR-0037 harness's classification and comparison rules.
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { compare, dropEmptyTextBody, expectedRefusal, milestoneOf, upstreamHandling } from './scoreboard.mjs';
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

// Review M1 (PR #950 round 1): hand-edited upstream output must show up in the
// dump comparison. Needs PYTHON with python-pptx 1.0.2 (ci.sh sets it).
test('dump.py sees slide-number run formatting, border fills, line ends, underline, strike, bullets, joins, alpha and shadows', { skip: !process.env.PYTHON && 'PYTHON not set' }, async () => {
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
