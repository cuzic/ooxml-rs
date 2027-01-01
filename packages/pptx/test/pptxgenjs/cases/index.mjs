// ADR-0037 § Conformance "Inputs" (m5): our own demo-style cases for M1.
//
// Each case adds exactly one slide. `generated` turns the option table below
// into one case per contract option (its accepted values side by side on one
// slide, or one slide per value for slide-wide options) and one case per value
// that ours refuses at the call (`expect`: the slide passes only when ours
// refuses it with that code and option). `handWritten` adds combinations the
// upstream demos do not cover. run-demo.mjs runs a deck like a demo module, on
// both libraries, with the M1 setup; scoreboard.mjs scores the decks in their
// own scoreboard row.
//
// Values sit at and around each boundary of the contract (ours:
// src/pptxgenjs/normalize.mjs and index.mjs; upstream: PptxGenJS v4.0.1,
// src/gen-utils.ts, src/gen-xml.ts, src/gen-objects.ts).
import { readFileSync } from 'node:fs';
import { IMAGE_PATHS } from '../upstream/enums.mjs';
import { ShapeType } from '../../../src/pptxgenjs/presets.mjs';
import { contracts } from '../../../pptxgenjs-option-contracts.mjs';
import { optionsOf } from '../milestones.mjs';

// ----------------------------------------------------------------- helpers

const INVALID = 'INVALID_VALUE', UNSUPPORTED = 'UNSUPPORTED_OPTION', NOT_FOUND = 'NOT_FOUND';
// Image paths are shown relative to upstream/, so names do not depend on the checkout.
const upstreamDir = decodeURIComponent(new URL('../upstream/', import.meta.url).pathname);
const show = v => (typeof v === 'number' && !Number.isFinite(v)) || v === undefined ? String(v)
  : typeof v === 'string' ? JSON.stringify(v.replace(upstreamDir, '')) : JSON.stringify(v).replaceAll(upstreamDir, '').slice(0, 60);
// A 6 × 8 grid on LAYOUT_WIDE (13.33 × 7.5 in).
const box = i => ({ x: 0.15 + (i % 6) * 2.2, y: 0.15 + Math.floor(i / 6) * 0.9, w: 2.1, h: 0.8 });
const label = (key, v) => `${key}: ${show(v)}`;
const image = name => IMAGE_PATHS[name].path;
const dataOf = (name, mime) => `${mime};base64,` + readFileSync(image(name)).toString('base64');
// An accepted value for which upstream writes malformed or wrong output (for the
// APIs listed, all when none): it runs on a deck of its own, so it spoils no
// other case's reference, and fails while no golden dump exists for it
// (ADR-0037 § Conformance "Upstream-defect slides").
const DEFECT = Symbol('defect');
const defect = (value, why, apis) => ({ [DEFECT]: { why, apis }, value });
const INNER = 'a:innerShdw closed with </a:outerShdw>, malformed XML (src/gen-xml.ts:528, 531)';
// addText and addShape escape the target (src/gen-objects.ts:1225); addImage does not.
const URL_AMP = ['addImage leaves "&" unescaped in the relationship target, malformed XML (src/gen-objects.ts:515, src/gen-xml.ts:778)', ['slide.addImage']];
const NAME_TWICE = 'addText escapes objectName twice, the name reads "&lt;&amp;…" (src/gen-objects.ts:1030-1032, src/gen-xml.ts:412)';
const HASH_SHADOW = 'addShape keeps the "#" in the shadow srgbClr val, schema-invalid (src/gen-xml.ts:529)';
const COMPANY = 'unescaped Company text, malformed docProps/app.xml (src/gen-xml.ts:1498)';
// src/gen-xml.ts:86 writes a layout's name (the master title) into p:cSld@name unescaped.
const CSLD_NAME = 'unescaped defineSlideMaster title in the layout\'s p:cSld@name, malformed XML (src/gen-xml.ts:86)';
const PNG = 'image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

// ----------------------------------------------------------------- calls

// Each maker places value `v` as object `i` of the slide.
const text = key => (s, v, i) => s.addText(label(key, v), { ...box(i), [key]: v });
const shape = key => (s, v, i) => s.addShape('rect', { ...box(i), [key]: v });
const picture = key => (s, v, i) => s.addImage({ path: image('peace4'), ...box(i), [key]: v });
const runOption = key => (s, v, i) => s.addText([{ text: label(key, v), options: { [key]: v } }], box(i));
const nested = (outer, key, base = {}) => ({
  'slide.addText': (s, v, i) => s.addText(label(key, v), { ...box(i), [outer]: { ...base, [key]: v } }),
  'slide.addShape': (s, v, i) => s.addShape('rect', { ...box(i), [outer]: { ...base, [key]: v } }),
  'slide.addImage': (s, v, i) => s.addImage({ path: image('peace4'), ...box(i), [outer]: { ...base, [key]: v } }),
  runOptions: (s, v, i) => s.addText([{ text: label(key, v), options: { [outer]: { ...base, [key]: v } } }], box(i)),
});
// The heading table (§ Milestones): one row of `{ text, options }` cells.
const cell = key => (s, v) => s.addTable([[{ text: label(key, v), options: { [key]: v } }]], { x: 0.5, y: 0.5, colW: [6] });
const border = key => (s, v) => s.addTable([[{ text: label(key, v), options: { border: [{ pt: 1, color: '0088CC', [key]: v }, null, null, null] } }]], { x: 0.5, y: 0.5, colW: [6] });
const table = key => (s, v) => s.addTable([[{ text: 'a', options: { align: 'left' } }, { text: label(key, v), options: {} }]], { x: 0.5, y: 0.5, colW: [6, 3], [key]: v });

// ----------------------------------------------------------------- values

// [accepted values, refused values as [value, code]]
const flag = [[true, false], [['yes', INVALID], [1, INVALID]]];
const hexOrScheme = [['FF0000', '#00ff00', '0088CC', 'accent1', 'accent6', 'tx1', 'bg2'], [['F00', INVALID], ['accent7', INVALID], ['red', INVALID], [1, INVALID]]];
// src/gen-utils.ts:19-41 (getSmartParseNumber): below 100 is inches, from 100 EMU; "%" of the slide.
const position = [[0, 0.5, 99.99, 100, 914400, '50%', '0%', '2.5', -1], [['abc', INVALID], [true, INVALID], [27273042316901, INVALID]]];
const extent = [[0.01, 0.5, 2, 99.99, 100, 914400, '25%', '1.5'], [[-1, INVALID], ['abc', INVALID]]];
// src/gen-xml.ts:965: sz = size × 100, ST_TextFontSize 100..400000.
const fontSize = [[1, 1.01, 10.5, 12, 3999.99, 4000, '14', 0], [[0.99, INVALID], [4000.01, INVALID], [-12, INVALID], ['x', INVALID]]];
// src/gen-utils.ts:200: alpha = (100 - t) × 1000, t in 0..100.
const transparency = [[0, 0.5, 50, 99.5, 100], [[-0.5, INVALID], [100.5, INVALID], ['50', INVALID]]];
const rotate = [[0, 0.5, 1, 90, 359, 360, 361, 720, -90, -360], [['90', INVALID], [NaN, INVALID], [Infinity, INVALID]]];
// src/gen-xml.ts:397-405: points; ours caps at 2147483647 EMU.
const margin = [[0, 0.5, 5, 169093, [1, 2, 3, 4], [1, 2], [0, 0, 0, 0]], [[-1, INVALID], [169094, INVALID], [[1, 2, 3, 4, 5], INVALID], ['5', INVALID]]];
const link = [[{ url: 'https://example.com/' }, { url: 'https://example.com/', tooltip: 'Tip <&>' }, defect({ url: 'https://example.com/?a=1&b=2' }, ...URL_AMP), { slide: 1 }, { slide: 2, tooltip: '' }],
  [[{ url: '' }, INVALID], [{ url: 'https://example.com/', slide: 1 }, INVALID], [{ slide: 0 }, INVALID], [{ tooltip: 't' }, INVALID], ['https://example.com/', INVALID]]];
const shadowObject = [[{ type: 'outer' }, defect({ type: 'inner' }, INNER, ['slide.addShape', 'slide.addText']), { type: 'none' }, { type: 'outer', blur: 3, offset: 2, angle: 45, opacity: 0.4, color: '00FF00' }],
  [[{ type: 'glow' }, INVALID], [{}, INVALID], ['outer', INVALID]]];

const style = {
  fontSize,
  fontFace: [['Arial', 'Noto Sans JP', 'Courier New', ''], [[12, INVALID]]],
  bold: flag,
  italic: flag,
  underline: [[true, false, { style: 'sng' }, { style: 'dbl' }, { style: 'wavyDbl' }, { style: 'none' }, { style: 'sng', color: 'FF0000' }], [['sng', INVALID], [{ style: 'bogus' }, INVALID], [{}, INVALID]]],
  color: hexOrScheme,
  transparency,
  align: [['left', 'center', 'right', 'justify'], [['middle', INVALID], ['ctr', INVALID]]],
  strike: [[true, false, 'sngStrike', 'dblStrike'], [['noStrike', INVALID], [1, INVALID]]],
  highlight: [['FFFF00', '#00FFFF', 'accent2'], [['yellow', INVALID], [1, INVALID]]],
  // src/gen-xml.ts:985: spc = round(value × 100), ±400000.
  charSpacing: [[0, 0.004, 0.005, 1.5, -1.5, 4000, -4000], [[4000.01, INVALID], [-4000.01, INVALID], ['2', INVALID], [NaN, INVALID]]],
  subscript: flag,
  superscript: flag,
};
// src/gen-xml.ts:870-935
const paragraph = {
  bullet: [[true, false, {}, { type: 'number' }, { code: '25BA' }, { characterCode: '2605' }, { indent: 10 }], [['yes', INVALID], [{ type: 'letter' }, INVALID], [{ code: '25BA', characterCode: '2605' }, INVALID]]],
  // spcPts in 1/100 pt, 0..158400; 0 is omitted, a nonzero value rounding to 0 writes val="0".
  paraSpaceBefore: [[0, 0.004, 0.01, 6, 1584, '6'], [[1584.01, INVALID], [-1, INVALID]]],
  paraSpaceAfter: [[0, 0.004, 0.01, 6, 1584, '6'], [[1584.01, INVALID], [-1, INVALID]]],
  lineSpacing: [[0, 0.004, 0.01, 18, 1584, '18'], [[1584.01, INVALID], [-1, INVALID]]],
  // spcPct in 1/1000 %, 0..13200000.
  lineSpacingMultiple: [[0, 0.000001, 0.00001, 0.5, 1, 1.5, 132], [[132.00001, INVALID], [-0.5, INVALID]]],
  tabStops: [[[], [{}], [{ position: 0 }], [{ position: 2, alignment: 'r' }], Array.from({ length: 32 }, (_, k) => ({ position: k + 1 }))],
    [[Array.from({ length: 33 }, (_, k) => ({ position: k + 1 })), INVALID], ['x', INVALID], [[1], INVALID]]],
  indentLevel: [[0, 1, 8, '2'], [[9, INVALID], [-1, INVALID], [1.5, INVALID], ['', INVALID]]],
};
const frame = {
  x: position,
  y: position,
  w: extent,
  h: extent,
  objectName: [['Named', defect('<&>"', NAME_TWICE, ['slide.addText']), ''], [[1, INVALID]]],
  // src/gen-utils.ts:198,206-213: `type: 'none'` writes no fill and ignores the colour (#979).
  fill: [['FF0000', 'accent1', { color: '00FF00' }, { color: 'accent1', transparency: 50 }, { color: 'FF0000', type: 'solid' }, { type: 'none' }, { type: 'none', color: 'FF0000', transparency: 50 }],
    [['bogus', INVALID], [{ transparency: 50 }, INVALID], [{ type: 'solid' }, INVALID], [{ type: 'gradient', color: 'FF0000' }, INVALID], [{ type: 'none', color: 'bogus' }, INVALID], [{ glow: 1 }, UNSUPPORTED]]],
  rotate,
  flipH: flag,
  flipV: flag,
  shadow: shadowObject,
  hyperlink: link,
};

// `[contract, key, accepted, refused, make, options]`. `options.perSlide` puts
// each accepted value on its own slide; `options.deck` names the deck (default
// `case_<contract>`); `options.path` is the refusal's option path.
const table_ = [];
const add = (contract, key, [ok, refused], make, options = {}) => table_.push({ contract, key, ok, refused, make, ...options });

for (const api of ['slide.addText', 'slide.addShape']) {
  const make = api === 'slide.addText' ? text : shape;
  for (const [key, values] of Object.entries(frame)) add(api, key, values, make(key));
  // src/gen-xml.ts:489-490: needs a preset with an `adj` guide.
  add(api, 'rectRadius', [[0, 0.05, 0.2, 0.4, 1], [[-0.1, INVALID], ['0.2', INVALID], [NaN, INVALID]]],
    api === 'slide.addText'
      ? (s, v, i) => s.addText(label('rectRadius', v), { ...box(i), shape: 'roundRect', rectRadius: v })
      : (s, v, i) => s.addShape('roundRect', { ...box(i), rectRadius: v }));
}
// A preset without an `adj` guide (upstream writes a bogus guide, M1 unit 8).
add('slide.addShape', 'rectRadius', [[], [[0.2, INVALID]]], (s, v, i) => s.addShape('rect', { ...box(i), rectRadius: v }), { name: 'slide.addShape.rectRadius on rect' });
add('slide.addText', 'line', [[{}, { width: 1, color: 'FF0000' }, { width: '2', color: '00FF00' }, { width: '0', color: '0000FF' }, { width: 1, color: 'FF0000', dashType: 'dash' }],
  [[{ width: 1 }, UNSUPPORTED], [{ color: 'FF0000' }, UNSUPPORTED], [{ dashType: 'dash' }, UNSUPPORTED], ['FF0000', INVALID]]], text('line'), { path: 'line' });
add('slide.addShape', 'line', [[{}, { width: 2 }, { color: 'FF0000' }, { width: 0, color: '00FF00' }], [['FF0000', INVALID], [{ type: 'solid' }, UNSUPPORTED]]], shape('line'));
for (const [key, values] of Object.entries(style)) {
  add('slide.addText', key, values, text(key));
  add('runOptions', key, values, runOption(key), { path: 'text[0].options.' + key });
}
for (const [key, values] of Object.entries(paragraph)) {
  const make = key === 'tabStops' ? (s, v, i) => s.addText(`a\t${label(key, v)}`, { ...box(i), [key]: v }) : text(key);
  add('slide.addText', key, values, make);
  add('runOptions', key, values, key === 'tabStops'
    ? (s, v, i) => s.addText([{ text: `a\t${label(key, v)}`, options: { [key]: v } }], box(i)) : runOption(key), { path: 'text[0].options.' + key });
}
add('slide.addText', 'valign', [['top', 'middle', 'bottom'], [['center', INVALID], ['t', INVALID]]], text('valign'));
add('slide.addText', 'margin', margin, text('margin'));
const LINE_THROWS = 'addText with shape "line" and no `line` option throws a TypeError (src/gen-objects.ts:1035-1045)';
add('slide.addText', 'shape', [['rect', 'roundRect', 'ellipse', 'triangle', defect('line', LINE_THROWS), 'star5'], [['custGeom', UNSUPPORTED], ['folderCorner', UNSUPPORTED], ['bogus', INVALID], ['RECTANGLE', INVALID]]], text('shape'));
add('slide.addText', 'fit', [['none', 'shrink', 'resize'], [['auto', INVALID], [true, INVALID]]], text('fit'));
add('slide.addText', 'wrap', flag, text('wrap'));
add('slide.addText', 'isTextBox', flag, text('isTextBox'));
add('slide.addText', 'border', [[{}, { type: 'solid', color: 'FF0000', pt: 1 }, { type: 'none' }], [['solid', INVALID], [{ width: 1 }, UNSUPPORTED]]], text('border'));
// A blank deck's slides use the Blank layout, whose placeholders are date, footer and slide number.
add('slide.addText', 'placeholder', [[], [['body', NOT_FOUND], [{ type: 'body' }, NOT_FOUND], [{ type: 'sldNum' }, UNSUPPORTED], [{ idx: 99 }, NOT_FOUND]]], text('placeholder'));

add('textBorder', 'type', [['none', 'dash', 'solid'], [['double', INVALID]]], nested('border', 'type')['slide.addText'], { deck: 'case_slide.addText', path: 'border.type' });
add('textBorder', 'color', [['FF0000', 'accent1'], [['bogus', INVALID]]], nested('border', 'color')['slide.addText'], { deck: 'case_slide.addText', path: 'border.color' });
add('textBorder', 'pt', [[0, 1, 2.5, '1'], [[-1, INVALID], ['x', INVALID]]], nested('border', 'pt')['slide.addText'], { deck: 'case_slide.addText', path: 'border.pt' });

// Run-only options.
add('runOptions', 'breakLine', flag, (s, v, i) => s.addText([{ text: label('breakLine', v), options: { breakLine: v } }, { text: 'next' }], box(i)), { path: 'text[0].options.breakLine' });
add('runOptions', 'softBreakBefore', flag, (s, v, i) => s.addText([{ text: 'first\n' + label('softBreakBefore', v), options: { softBreakBefore: v } }], box(i)), { path: 'text[0].options.softBreakBefore' });
add('runOptions', 'hyperlink', link, runOption('hyperlink'), { path: 'text[0].options.hyperlink' });
add('run', 'text', [['', 'a', 0, 12.5, 'a\nb', 'a\r\nb', '<&>"\''], [['trailing\n', INVALID], ['a\nb\r\n', INVALID], [null, INVALID], [{}, INVALID], [true, INVALID]]],
  (s, v, i) => s.addText([{ text: v }], box(i)), { deck: 'case_runOptions', path: 'text[0].text' });
add('run', 'options', [[{}], [['x', INVALID], [[], INVALID]]], (s, v, i) => s.addText([{ text: label('options', v), options: v }], box(i)), { deck: 'case_runOptions', path: 'text[0].options' });

// Nested option objects.
const sub = (contract, outer, key, values, apis, base = {}) => {
  for (const api of apis) {
    add(contract, key, values, nested(outer, key, base)[api], {
      name: `${contract}.${key} (${api})`, deck: 'case_' + contract, api,
      path: (api === 'runOptions' ? 'text[0].options.' : '') + `${outer}.${key}`,
    });
  }
};
sub('fill', 'fill', 'color', [['FF0000', '#00ff00', 'accent1', 'bg1'], [['red', INVALID], ['accent0', INVALID], [undefined, INVALID]]], ['slide.addShape', 'slide.addText']);
sub('fill', 'fill', 'transparency', transparency, ['slide.addShape'], { color: 'FF0000' });
// ShapeFillProps.type is 'none' | 'solid' (src/core-interfaces.ts:190-194); upstream writes nothing
// for any other truthy value and solid for a falsy one (src/gen-utils.ts:198,206-213).
sub('fill', 'fill', 'type', [['solid', 'none'], [['gradient', INVALID], ['', INVALID], ['None', INVALID], [null, INVALID]]], ['slide.addShape', 'slide.addText'], { color: 'FF0000' });
sub('line', 'line', 'color', [['FF0000', '#0000ff', 'accent2'], [['bogus', INVALID]]], ['slide.addShape']);
// 20116800 EMU = 1584 pt.
sub('line', 'line', 'width', [[0, 0.25, 1, 1584, '2', '0'], [[1584.01, INVALID], [-1, INVALID], ['x', INVALID]]], ['slide.addShape']);
sub('line', 'line', 'dashType', [['solid', 'dash', 'dashDot', 'lgDash', 'lgDashDot', 'lgDashDotDot', 'sysDash', 'sysDot'], [['dot', INVALID], ['sysDashDot', INVALID], ['bogus', INVALID]]], ['slide.addShape']);
for (const key of ['beginArrowType', 'endArrowType']) {
  sub('line', 'line', key, [['none', 'arrow', 'diamond', 'oval', 'stealth', 'triangle'], [['bogus', INVALID]]], ['slide.addShape'], { width: 2, color: '000000' });
}
// src/gen-utils.ts:242-272, src/gen-xml.ts:519-531,614-627.
const shadowApis = ['slide.addShape', 'slide.addText', 'slide.addImage'];
sub('shadow', 'shadow', 'type', [['outer', defect('inner', INNER, ['slide.addShape', 'slide.addText']), 'none'], [['glow', INVALID], [undefined, INVALID]]], shadowApis);
for (const key of ['blur', 'offset']) {
  sub('shadow', 'shadow', key, [[0, 0.5, 1, 8, 100, 1000000], [[-1, INVALID], ['8', INVALID], [NaN, INVALID], [2147483648, INVALID]]], shadowApis, { type: 'outer' });
}
sub('shadow', 'shadow', 'angle', [[0, 0.4, 0.5, 1, 45.5, 270, 359], [[359.01, INVALID], [-1, INVALID], ['45', INVALID]]], shadowApis, { type: 'outer' });
sub('shadow', 'shadow', 'opacity', [[0, 0.001, 0.5, 1], [[1.01, INVALID], [-0.01, INVALID], ['0.5', INVALID]]], shadowApis, { type: 'outer' });
sub('shadow', 'shadow', 'color', [['000000', defect('#FF0000', HASH_SHADOW, ['slide.addShape']), 'ff00ff'], [['accent1', INVALID], ['F00', INVALID], [1, INVALID]]], shadowApis, { type: 'outer' });
sub('hyperlink', 'hyperlink', 'url', [['https://example.com/', 'mailto:someone@example.com', defect('https://example.com/?a=1&b=2', ...URL_AMP)], [['', INVALID], [1, INVALID]]], ['slide.addShape', 'slide.addImage', 'runOptions']);
sub('hyperlink', 'hyperlink', 'slide', [[1, 2], [[0, INVALID], [1.5, INVALID], ['1', INVALID]]], ['slide.addShape', 'slide.addImage', 'runOptions']);
sub('hyperlink', 'hyperlink', 'tooltip', [['', 'Tip', '<&>"'], [[1, INVALID]]], ['slide.addShape', 'runOptions'], { url: 'https://example.com/' });
sub('underline', 'underline', 'style', [['none', 'words', 'sng', 'dbl', 'heavy', 'dotted', 'dottedHeavy', 'dash', 'dashHeavy', 'dashLong', 'dashLongHeavy', 'dotDash', 'dotDashHeavy', 'dotDotDash', 'dotDotDashHeavy', 'wavy', 'wavyHeavy', 'wavyDbl'], [['bogus', INVALID], [undefined, INVALID]]], ['runOptions', 'slide.addText']);
sub('underline', 'underline', 'color', [['FF0000', 'accent1', '#00ff00'], [['bogus', INVALID]]], ['runOptions', 'slide.addText'], { style: 'sng' });
// src/gen-xml.ts:870-935; numbered bullets take the 41 ST_TextAutonumberScheme values.
const schemes = 'alphaLcParenBoth alphaUcParenBoth alphaLcParenR alphaUcParenR alphaLcPeriod alphaUcPeriod arabicParenBoth arabicParenR arabicPeriod arabicPlain romanLcParenBoth romanUcParenBoth romanLcParenR romanUcParenR romanLcPeriod romanUcPeriod circleNumDbPlain circleNumWdBlackPlain circleNumWdWhitePlain arabicDbPeriod arabicDbPlain ea1ChsPeriod ea1ChsPlain ea1ChtPeriod ea1ChtPlain ea1JpnChsDbPeriod ea1JpnKorPlain ea1JpnKorPeriod arabic1Minus arabic2Minus hebrew2Minus thaiAlphaPeriod thaiAlphaParenR thaiAlphaParenBoth thaiNumPeriod thaiNumParenR thaiNumParenBoth hindiAlphaPeriod hindiNumPeriod hindiNumParenR hindiAlpha1Period'.split(' ');
const bulletApis = ['slide.addText', 'runOptions'];
sub('bullet', 'bullet', 'type', [['number', 'NUMBER', 'Number'], [['bullet', INVALID], [1, INVALID]]], bulletApis);
sub('bullet', 'bullet', 'style', [schemes, [['bogus', INVALID]]], bulletApis, { type: 'number' });
for (const key of ['startAt', 'numberStartAt']) {
  sub('bullet', 'bullet', key, [[0, 1, 2, 32767, '5'], [[32768, INVALID], [-1, INVALID], [1.5, INVALID], ['', INVALID]]], bulletApis, { type: 'number' });
}
for (const key of ['code', 'characterCode']) {
  sub('bullet', 'bullet', key, [['25BA', '2605', '0020', 'fffd', 'E000'], [['FFFE', INVALID], ['D800', INVALID], ['123', INVALID], ['0008', INVALID]]], bulletApis);
}
// marL = indent × 12700 × (1 + level) ≤ 51206400 EMU (4032 pt).
sub('bullet', 'bullet', 'indent', [[0, 0.5, 10, 27, 4032, '10'], [[4032.01, INVALID], [-1, INVALID], ['x', INVALID]]], bulletApis);
add('tabStop', 'position', [[0, 0.5, 1, 100, 101, 2147483647], [[-1, INVALID], ['1', INVALID], [2147483648, INVALID], [2348.43, INVALID]]],
  (s, v, i) => s.addText(`a\t${label('position', v)}`, { ...box(i), tabStops: [{ position: v }] }), { path: 'tabStops[0].position' });
add('tabStop', 'alignment', [['l', 'ctr', 'r', 'dec'], [['left', INVALID], ['center', INVALID]]],
  (s, v, i) => s.addText(`a\t${label('alignment', v)}`, { ...box(i), tabStops: [{ position: 1, alignment: v }] }), { path: 'tabStops[0].alignment' });

// addImage.
for (const key of ['x', 'y', 'w', 'h', 'objectName', 'rotate', 'flipH', 'flipV', 'shadow', 'hyperlink']) {
  // src/gen-objects.ts:395-398: falsy x/y are 0, falsy w/h 1 inch.
  add('slide.addImage', key, key === 'w' || key === 'h' ? [[0, ...extent[0]], extent[1]] : frame[key], picture(key));
}
add('slide.addImage', 'transparency', [[0, 0.5, 50, 99.5, 100], [[-1, INVALID], [100.01, INVALID], ['50', INVALID]]], picture('transparency'));
add('slide.addImage', 'altText', [['', 'Alt', '<&>"'], [[1, INVALID]]], picture('altText'));
add('slide.addImage', 'rounding', flag, picture('rounding'));
add('slide.addImage', 'sizing', [[{ type: 'crop', w: 1, h: 0.5 }, { type: 'contain', w: 2, h: 0.5 }, { type: 'cover', w: 1, h: 0.8 }, { type: '' }, { w: 1 }], [['crop', INVALID], [{ type: 'fill' }, INVALID]]], picture('sizing'));
add('slide.addImage', 'data', [[PNG, dataOf('ccLogo', 'image/jpeg'), dataOf('ccCopyRemix', 'image/gif'), dataOf('wikimedia_svg', 'image/svg+xml'), 'data:' + PNG],
  [['image/png;base64,@@@', INVALID], ['iVBORw0KGgo=', INVALID], [1, INVALID]]], (s, v, i) => s.addImage({ data: v, ...box(i) }));
add('slide.addImage', 'path', [[image('peace4'), image('ccLogo'), image('ccCopyRemix'), image('wikimedia_svg'), image('UPPERCASE')],
  [['http://example.com/a.png', INVALID], [1, INVALID], [image('peace4').replace(/png$/, 'bmp'), INVALID]]], (s, v, i) => s.addImage({ path: v, ...box(i) }));
add('sizing', 'type', [['crop', 'contain', 'cover', ''], [['fill', INVALID]]], nested('sizing', 'type', { w: 1, h: 0.5 })['slide.addImage'], { deck: 'case_slide.addImage', path: 'sizing.type' });
for (const key of ['w', 'h']) {
  add('sizing', key, [[0.25, 1, 2, '50%'], [[-1, INVALID]]], nested('sizing', key, { type: 'crop' })['slide.addImage'], { deck: 'case_slide.addImage', path: 'sizing.' + key });
}
for (const key of ['x', 'y']) {
  add('sizing', key, [[0, 0.1, 0.5, '10%'], [['abc', INVALID]]], nested('sizing', key, { type: 'crop', w: 0.2, h: 0.2 })['slide.addImage'], { deck: 'case_slide.addImage', path: 'sizing.' + key });
}

// The heading table.
add('slide.addTable', 'x', [[0, 0.00001, 0.0001, 0.5, 19.99, 20, 99.99, 100, 150, '10%'], [['abc', INVALID], [-27273042329601, INVALID]]], table('x'), { perSlide: true });
add('slide.addTable', 'y', [[0, 0.00001, 0.0001, 0.5, 19.99, 20, 99.99, 100, 150, '10%'], [['abc', INVALID]]], table('y'), { perSlide: true });
add('slide.addTable', 'colW', [[[6, 3], [0.5, 0.5], [100, 150], [150, 100], [3.33], [30], [0.00001, 1], 3], [[[1, 2, 3], INVALID], ['3', UNSUPPORTED], [[-1, 1], INVALID], [0, INVALID]]],
  (s, v) => s.addTable([[{ text: 'a', options: {} }, { text: label('colW', v), options: {} }]], { x: 0.5, y: 0.5, colW: v }), { perSlide: true });
add('tableCell', 'text', [['', 'a', '<&>"'], [[null, INVALID]]], (s, v) => s.addTable([[{ text: v, options: {} }]], { x: 0.5, y: 0.5, colW: [6] }), { perSlide: true, deck: 'case_slide.addTable', path: 'rows[0][0].text' });
add('tableCell', 'options', [[{}], [['x', INVALID]]], (s, v) => s.addTable([[{ text: 'a', options: v }]], { x: 0.5, y: 0.5, colW: [6] }), { perSlide: true, deck: 'case_slide.addTable', path: 'rows[0][0].options' });
add('tableCellOptions', 'color', [hexOrScheme[0], hexOrScheme[1]], cell('color'), { perSlide: true, deck: 'case_slide.addTable', path: 'rows[0][0].options.color' });
// src/gen-xml.ts:320-329: a top margin ≥ 1 means points, below 1 inches.
const cellMargin = [[0, 0.5, 0.99, 1, 5, 100], [[-1, INVALID]]];
add('tableCellOptions', 'margin', cellMargin, cell('margin'), { perSlide: true, deck: 'case_slide.addTable', path: 'rows[0][0].options.margin' });
const cellAlign = [['left', 'center', 'right'], [['middle', INVALID]]];
add('tableCellOptions', 'align', cellAlign, cell('align'), { perSlide: true, deck: 'case_slide.addTable', path: 'rows[0][0].options.align' });
const cellBorder = [[[null, null, null, null], [0, 0, 0, 0], [{ pt: 1, color: 'FF0000' }, null, { pt: '1', color: '00FF00' }, null], [{ pt: 0, color: '000000' }, { pt: 2, color: 'accent1' }, { pt: 3, color: '0000FF' }, { pt: 4, color: 'FFFF00' }], { pt: 1, color: 'FF0000' }],
  [[[null, null, null], UNSUPPORTED], ['x', INVALID]]];
add('tableCellOptions', 'border', cellBorder, cell('border'), { perSlide: true, deck: 'case_slide.addTable', path: 'rows[0][0].options.border' });
// src/gen-objects.ts:810: a pt that is not a number is 1 pt (the § Milestones exception).
add('tableBorder', 'pt', [[0, 0.5, 1, '1', 'x', 1584], [[-1, INVALID], [1584.01, INVALID]]], border('pt'), { perSlide: true, deck: 'case_slide.addTable', path: 'rows[0][0].options.border[0].pt' });
add('tableBorder', 'color', [['FF0000', 'accent1', '#00ff00'], [['bogus', INVALID]]], border('color'), { perSlide: true, deck: 'case_slide.addTable', path: 'rows[0][0].options.border[0].color' });

// Slide-wide options: one slide per value.
// A refused value adds no label, so the refused case's slide stays empty (m5 of PR #975).
const slideProp = key => (s, v, i, pres, refused) => { s[key] = v; if (!refused) s.addText(label(key, v), box(0)); };
add('slide.background', 'color', [['FF0000', '#00ff00', 'accent1', 'bg2'], [['bogus', INVALID], [1, INVALID]]], (s, v) => { s.background = { color: v }; }, { perSlide: true, path: 'color' });
add('slide.background', 'transparency', [[0, 0.5, 50, 100], [[-1, INVALID], [101, INVALID]]], (s, v) => { s.background = { color: 'FF0000', transparency: v }; }, { perSlide: true });
add('slide.background', 'data', [[PNG, dataOf('ccLogo', 'image/jpeg')], [['nobase64', INVALID], [dataOf('wikimedia_svg', 'image/svg+xml'), UNSUPPORTED]]], (s, v) => { s.background = { data: v }; }, { perSlide: true });
add('slide.background', 'path', [[image('peace4'), image('starlabsBkgd'), image('ccCopyRemix')], [['http://example.com/a.png', INVALID], [image('wikimedia_svg'), UNSUPPORTED]]], (s, v) => { s.background = { path: v }; }, { perSlide: true });
const number = key => (s, v, i, pres, refused) => { s.slideNumber = { x: 0.5, y: 6.8, [key]: v }; if (!refused) s.addText(label(key, v), box(0)); };
add('slide.slideNumber', 'x', [[0, 0.5, 99.99, 100, '50%'], [['abc', INVALID]]], (s, v) => { s.slideNumber = { x: v, y: 6.8 }; }, { perSlide: true });
add('slide.slideNumber', 'y', [[0, 0.5, 99.99, 100, '50%'], [['abc', INVALID]]], (s, v) => { s.slideNumber = { x: 0.5, y: v }; }, { perSlide: true });
add('slide.slideNumber', 'w', [[0, '', 0.5, 2, '10%'], [[-1, INVALID]]], number('w'), { perSlide: true });
add('slide.slideNumber', 'h', [[0, '', 0.2, 1, '10%'], [[-1, INVALID]]], number('h'), { perSlide: true });
add('slide.slideNumber', 'align', [['left', 'center', 'right'], [['justify', INVALID]]], number('align'), { perSlide: true });
add('slide.slideNumber', 'bold', flag, number('bold'), { perSlide: true });
add('slide.slideNumber', 'color', [['FF0000', 'accent1'], [['bogus', INVALID]]], number('color'), { perSlide: true });
add('slide.slideNumber', 'fontFace', [['Arial', ''], [[1, INVALID]]], number('fontFace'), { perSlide: true });
add('slide.slideNumber', 'fontSize', [[0, 1, 12, 4000], [[0.99, INVALID], [4000.01, INVALID]]], number('fontSize'), { perSlide: true });
add('slide.slideNumber', 'margin', [[0, 5, [1, 2, 3, 4]], [[-1, INVALID], [[1, 2, 3, 4, 5], INVALID]]], number('margin'), { perSlide: true });
add('slide.slideNumber', 'valign', [['top', 'middle', 'bottom'], [['center', INVALID]]], number('valign'), { perSlide: true });
add('slide', 'hidden', flag, slideProp('hidden'), { perSlide: true, path: null });
add('slide', 'bkgd', [['FF0000', '#00ff00', 'accent1'], [['bogus', INVALID], [{ color: 'FF0000' }, INVALID]]], slideProp('bkgd'), { perSlide: true, path: null });
add('slide', 'color', [['FF0000', 'accent1', null], [['bogus', INVALID]]], slideProp('color'), { perSlide: true, path: null });
add('slide', 'addNotes', [['Notes', '', 'a\nb', '<&>"'], [[1, INVALID]]], (s, v) => { s.addNotes(v); }, { perSlide: true, path: 'text' });

// ----------------------------------------------------------------- M2

// One generated case per M2 option of the contract (`optionsOf('M2')`: the keys
// `milestones` marks M2 per § Milestones, M2 units 1-3 and the M2 setup unit),
// each value on a slide of its own, in decks of their own (`case_m2_…`). The
// values are those of the rule each key goes through: table, cell and run style
// keys go through addText's `style` (normalize.mjs), so they take the M1 sets;
// the other keys state their M2 rule and its upstream source. A key without a set
// throws, so the cases follow the contract (ADR-0037 note "M2 の生成ケースと golden の仕組み").
const text2 = (t, options = {}) => ({ text: t, options });
const grid = t => [[text2(t), text2('b')], [text2('c'), text2('d')]];
// A table that autoPage splits on LAYOUT_WIDE: a header row and 29 rows.
const longRows = t => [[text2(t, { bold: true }), text2('header')], ...Array.from({ length: 29 }, (_, r) => [text2(`row ${r + 1}`), text2('text')])];
const at = { x: 0.5, y: 0.5 };

// src/gen-xml.ts:307: the valign tokens upstream maps, and those it writes through.
const valign = [['top', 'middle', 'center', 'bottom', 'btm', 'c', 'm', 'C', 'M', 't', 'b', 'ctr'], [['bogus', INVALID], ['Top', INVALID], [1, INVALID]]];
const m2Values = {
  // src/gen-xml.ts:302-335,965-998: the table, cell and run style keys (the addText rules).
  ...Object.fromEntries(['fontSize', 'fontFace', 'underline', 'color'].map(key => [key, style[key]])),
  bold: flag, italic: flag, hyperlink: link, breakLine: flag, bullet: paragraph.bullet,
  margin: cellMargin, align: cellAlign, border: cellBorder, valign,
  // As the table's border, a value with four different sides makes adjacent cells' shared edges differ,
  // which ours refuses (M2 unit 1 known difference; the 2 × 2 grid's first shared edge).
  'slide.addTable.border': [cellBorder[0].filter(v => !sidesDiffer(v)),
    [...cellBorder[1], ...cellBorder[0].filter(sidesDiffer).map(v => [v, INVALID, 'rows[0][1].options.border[3]'])]],
  // src/gen-utils.ts:195-213, src/gen-xml.ts:317-318: a cell fill is a shape fill.
  fill: frame.fill,
  'tableRun.align': style.align,
  // src/gen-objects.ts:774-790, src/gen-xml.ts:216-258: spans 1-1000 that fit the grid.
  colspan: [[1, 2, 3], [[0, INVALID], [1.5, INVALID], ['2', INVALID], [1001, INVALID]]],
  rowspan: [[1, 2, 3], [[0, INVALID], [1.5, INVALID], [4, INVALID], [1001, INVALID]]],
  // src/gen-objects.ts:900-910, src/gen-xml.ts:138,180,203-210: the 100 rule, then the 20 test on the stored value.
  'slide.addTable.w': [[0.5, 2, 19.99, 20, 99.99, 100, 150, 914400, '50%'], [[0, INVALID], [-1, INVALID], ['abc', INVALID]]],
  'slide.addTable.h': [[0.5, 2, 19.99, 20, 100, 914400, '50%'], [[0, INVALID], [-1, INVALID], ['abc', INVALID]]],
  // src/gen-xml.ts:259-268: rowH in inches (inch2Emu), one value or one per row.
  'slide.addTable.rowH': [[0, 0.25, 1, 19.99, 100, 150, [0.5, 1], [0, 1]], [[[0.5], INVALID], [-1, INVALID], ['x', INVALID]]],
  // src/gen-tables.ts:189-505, src/gen-objects.ts:947-989 (M2 unit 3).
  'slide.addTable.autoPage': [[true, false], [['yes', UNSUPPORTED]]],
  'slide.addTable.autoPageRepeatHeader': [[true, false], [['yes', UNSUPPORTED]]],
  // Up to and past the table's 30 rows (PR #1009 m5).
  'slide.addTable.autoPageHeaderRows': [[0, 1, 2, 29, 30, 31], [[-1, INVALID], [1.5, INVALID]]],
  'slide.addTable.autoPageLineWeight': [[-1, -0.5, 0, 0.5, 1], [[NaN, INVALID], ['0.5', INVALID]]],
  'slide.addTable.autoPageCharWeight': [[-1, -0.5, 0, 0.5, 1], [[NaN, INVALID], ['0.5', INVALID]]],
  'slide.addTable.autoPageSlideStartY': [[0, 0.5, 1.5, 100, 914400], [[-1, INVALID], [NaN, INVALID]]],
  // src/gen-tables.ts:64-163 only logs (M2 "verbose" unit).
  'slide.addTable.verbose': [[false], [[true, UNSUPPORTED], ['no', UNSUPPORTED]]],
  // src/gen-utils.ts:195-213 (#979).
  'tableFill.color': [hexOrScheme[0], [['bogus', INVALID], [undefined, INVALID]]],
  'tableFill.transparency': transparency,
  'tableFill.type': [['solid', 'none'], [['gradient', INVALID], ['', INVALID], [null, INVALID]]],
  // src/gen-xml.ts:349-358: solid and none on a cell; dash only as the table's border.
  'tableBorder.type': [['solid', 'none'], [['dash', UNSUPPORTED], ['double', UNSUPPORTED]]],
  // src/pptxgen.ts:742-772 (M2 unit 2, M2 setup unit).
  'pres.defineSlideMaster.title': [['T', defect('Title <&>"\' ü', CSLD_NAME), 'Title ü'], [['', INVALID], [1, INVALID]]],
  'pres.defineSlideMaster.objects': [[[], [{ rect: { x: 0, y: 6.9, w: '100%', h: 0.6, fill: { color: '003B75' } } }, { text: { text: 'footer', options: { x: 0, y: 6.9, w: '100%', h: 0.6, color: 'FFFFFF' } } }]],
    [['x', INVALID], [[{ rect: { x: 1, y: 1, w: 1, h: 1 }, line: { x: 1, y: 1, w: 1, h: 0 } }], INVALID], [[{ chart: {} }], UNSUPPORTED, 'chart']]],
  // src/gen-objects.ts:1154: the deprecated `fill` is the colour.
  'pres.defineSlideMaster.background': [[{ color: 'FF0000' }, { color: 'accent1' }, { color: 'FF0000', transparency: 50 }, { fill: '00FF00' }, { path: image('peace4') }, { data: PNG }],
    // The background is checked as slide.background (normalize.mjs backgroundProp), so its errors name that API's keys.
    [[{ color: 'bogus' }, INVALID, 'color'], [{ fill: 'FF0000', color: '00FF00' }, INVALID], [{ path: image('wikimedia_svg') }, UNSUPPORTED, 'path']]],
  'pres.defineSlideMaster.slideNumber': [[{ x: 0.5, y: 6.8 }, { x: 12, y: 7, w: 1, h: 0.4, color: 'FF0000', fontFace: 'Arial', fontSize: 14, bold: true, align: 'right' }], [[{ x: 'abc', y: 1 }, INVALID, 'x']]],
  // src/pptxgen.ts:748, src/core-enums.ts:30: TRBL inches; a falsy margin is the default upstream.
  'pres.defineSlideMaster.margin': [[0.25, 1, 56, [0, 0, 0, 0], [0.5, 0.25, 1, 0.25], [2, 0, 2, 0]], [[0, INVALID], [-1, INVALID], [56.01, INVALID], [[1, 2, 3], INVALID], ['1', INVALID]]],
  'pres.defineSlideMaster.object.image': [[{ x: 1, y: 2, w: 2, h: 1, path: image('peace4') }, { x: 1, y: 2, w: 2, h: 1, data: PNG }, { x: 1, y: 2, w: 2, h: 2, path: image('wikimedia_svg') }],
    [[{ x: 1, y: 2, w: 2, h: 1 }, INVALID, null], [{ x: 1, y: 2, w: 2, h: 1, path: image('peace4'), hyperlink: { url: 'https://example.com/' } }, UNSUPPORTED, 'hyperlink']]],
  'pres.defineSlideMaster.object.line': [[{ x: 1, y: 2, w: 4, h: 0, line: { color: 'FF0000', width: 2 } }, { x: 1, y: 2, w: 4, h: 0 }], [[{ x: 1, y: 2, w: 4, h: 0, line: 'FF0000' }, INVALID, 'line']]],
  'pres.defineSlideMaster.object.rect': [[{ x: 0, y: 6.9, w: '100%', h: 0.6, fill: { color: 'F1F1F1' } }, { x: 1, y: 2, w: 2, h: 1, line: { color: '0088CC', width: 1 } }],
    [[{ x: 'abc', y: 1, w: 1, h: 1 }, INVALID, 'x'], [{ x: 1, y: 1, w: 1, h: 1, hyperlink: { slide: 1 } }, UNSUPPORTED, 'hyperlink']]],
  'pres.defineSlideMaster.object.text': [[{ text: 'fixed', options: { x: 1, y: 2, w: 6, h: 1 } }, { text: 'styled', options: { x: 1, y: 2, w: 6, h: 1, fontSize: 20, color: 'FF0000', align: 'center', valign: 'middle', margin: 0 } }],
    [[{ text: 'a', options: { x: 1, y: 2, w: 6, h: 1, placeholder: 'x' } }, UNSUPPORTED, 'placeholder']]],
  'pres.defineSlideMaster.object.placeholder': [[{ text: 'prompt', options: { name: 'slot', x: 1, y: 2, w: 6, h: 2 } }, { text: '', options: { name: 'slot', type: 'title', x: 1, y: 2, w: 6, h: 1 } }],
    [[{ text: 'prompt', options: { x: 1, y: 2, w: 6, h: 2 } }, INVALID, 'name']]],
  'pres.defineSlideMaster.text.text': [['', 'a', 'a\nb', '<&>"'], [[1, INVALID]]],
  'pres.defineSlideMaster.text.options': [[{}, { x: 1, y: 2, w: 6, h: 1, fontSize: 20, color: 'FF0000' }], [['x', INVALID, null]]],
  'pres.defineSlideMaster.placeholder.name': [['slot', 'Name <&>"'], [['', INVALID], [1, INVALID]]],
  'pres.defineSlideMaster.placeholder.type': [['body', 'title', 'pic', 'chart', 'tbl', 'media'], [['bogus', INVALID], ['obj', INVALID]]],
  ...Object.fromEntries(['x', 'y'].map(key => [`pres.defineSlideMaster.placeholder.${key}`, position])),
  ...Object.fromEntries(['w', 'h'].map(key => [`pres.defineSlideMaster.placeholder.${key}`, extent])),
  'pres.defineSlideMaster.placeholder.align': style.align,
  'pres.defineSlideMaster.placeholder.valign': [['top', 'middle', 'bottom'], [['center', INVALID]]],
  'pres.defineSlideMaster.placeholder.margin': margin,
  // src/gen-objects.ts:66-84,1121-1133; src/pptxgen.ts:372-420.
  // A name that is no master's is NOT_FOUND, whatever its type (index.mjs addSlide).
  'pres.addSlide.defined.masterName': [['Named', defect('Named <&>"', CSLD_NAME), 'Named ü'], [['nope', NOT_FOUND], [1, NOT_FOUND]]],
  'pres.addSlide.defined.sectionTitle': [['S'], [['nope', NOT_FOUND]]],
};
function sidesDiffer(v) {
  return Array.isArray(v) && JSON.stringify(v[1]) !== JSON.stringify(v[3]);
}
const valuesOf = (contract, key) => m2Values[`${contract}.${key}`] ?? m2Values[key]
  ?? (() => { throw new Error(`no M2 values for ${contract}.${key}`); })();

// Makers by contract. Table options put a 2 × 2 table on the slide; autoPage
// options a table that splits; cell options a one-column table of two rows.
const tableMakers = {
  'slide.addTable': key => key.startsWith('autoPage') || key === 'verbose'
    ? (s, v) => s.addTable(longRows(label(key, v)), { ...at, colW: [4, 4], ...key !== 'autoPage' && { autoPage: true }, ...key === 'autoPageHeaderRows' && { autoPageRepeatHeader: true }, [key]: v })
    // Without colW the stored width sets the grid too (src/gen-xml.ts:203-210).
    : key === 'w' ? (s, v) => s.addTable(grid(label(key, v)), { ...at, [key]: v })
      : (s, v) => s.addTable(grid(label(key, v)), { ...at, colW: [4, 4], [key]: v }),
  tableCellOptions: key => key === 'colspan'
    // Row 0: the spanned cell and the cells after it; row 1: three cells.
    ? (s, v) => s.addTable([[text2(label(key, v), { colspan: v }), ...Array.from({ length: Math.max(3 - v, 0) }, () => text2('x'))], [text2('1'), text2('2'), text2('3')]], { ...at, colW: [2, 2, 2] })
    : key === 'rowspan'
      ? (s, v) => s.addTable([0, 1, 2].map(r => r === 0 ? [text2(label(key, v), { rowspan: v }), text2('b')] : r < v ? [text2('covered')] : [text2('a'), text2('b')]), { ...at, colW: [3, 3] })
      : (s, v) => s.addTable([[text2(label(key, v), { [key]: v })], [text2('below')]], { ...at, colW: [6] }),
  tableRun: key => (s, v) => s.addTable([[{ text: [text2(label(key, v), { [key]: v }), text2(' next')], options: {} }]], { ...at, colW: [6] }),
};
const m2Deck = contract => 'case_m2_' + contract;
const paths = { tableCellOptions: 'rows[0][0].options.', tableRun: 'rows[0][0].text[0].options.' };
for (const contract of ['slide.addTable', 'tableCellOptions', 'tableRun']) {
  for (const key of contracts[contract].filter(k => optionsOf('M2').includes(`${contract}.${k}`))) {
    add(contract, key, valuesOf(contract, key), tableMakers[contract](key), { perSlide: true, deck: m2Deck(contract), path: (paths[contract] ?? '') + key });
  }
}
// A colspan past the grid's width in a later row (src/gen-xml.ts:216-258; PR #1009 m5): 2 fits, 3 does not.
add('tableCellOptions', 'colspan', [[2], [[3, INVALID, 'rows[1][0].options.colspan']]],
  (s, v) => s.addTable([[text2(label('colspan', v)), text2('b')], [text2('span', { colspan: v })]], { ...at, colW: [3, 3] }),
  { perSlide: true, deck: m2Deck('tableCellOptions'), name: 'tableCellOptions.colspan in a later row' });
// tableFill on a cell and on the table (src/gen-xml.ts:303-305,317-318).
for (const key of contracts.tableFill) {
  const base = key === 'color' ? {} : { color: 'FF0000' };
  add('tableFill', key, valuesOf('tableFill', key), (s, v) => s.addTable([[text2(label(key, v), { fill: { ...base, [key]: v } })], [text2('below')]], { ...at, colW: [6] }),
    { perSlide: true, deck: m2Deck('tableFill'), name: `tableFill.${key} (cell)`, path: `rows[0][0].options.fill.${key}` });
  add('tableFill', key, valuesOf('tableFill', key), (s, v) => s.addTable(grid(label(key, v)), { ...at, colW: [4, 4], fill: { ...base, [key]: v } }),
    { perSlide: true, deck: m2Deck('tableFill'), name: `tableFill.${key} (table)`, path: `fill.${key}` });
}
add('tableBorder', 'type', valuesOf('tableBorder', 'type'), (s, v) => s.addTable([[text2(label('type', v), { border: [{ type: v, pt: 2, color: 'FF0000' }, null, null, null] })], [text2('below')]], { ...at, colW: [6] }),
  { perSlide: true, deck: m2Deck('tableBorder'), name: 'tableBorder.type (cell)', path: 'rows[0][0].options.border[0].type' });
add('tableBorder', 'type', [['solid', 'none', 'dash'], [['double', UNSUPPORTED]]], (s, v) => s.addTable(grid(label('type', v)), { ...at, colW: [4, 4], border: { type: v, pt: 2, color: 'FF0000' } }),
  { perSlide: true, deck: m2Deck('tableBorder'), name: 'tableBorder.type (table)', path: 'border[0].type' });

// defineSlideMaster: each value defines a master of its own and adds a slide on
// it (`own`), so the definition is the case's call (run-demo.mjs records the
// calls before a case's addSlide on its slide). A refused definition is
// followed by a plain addSlide. `fill` puts the slide's content.
let masters = 0;
const master = (key, props, fill) => (pres, v, refused) => {
  const definition = { title: `M2 case ${++masters}`, ...props(v) };
  pres.defineSlideMaster(definition);
  if (refused) return pres.addSlide();
  const s = pres.addSlide({ masterName: definition.title });
  s.addText(label(key, v), { x: 0.2, y: 0.2, w: 6, h: 0.5 });
  fill?.(s, v);
};
const slot = options => ({ placeholder: { text: 'prompt', options: { name: 'slot', x: 1, y: 2, w: 6, h: 2, ...options } } });
const masterMakers = {
  'pres.defineSlideMaster': key => master(key, v => ({ [key]: v }), key === 'margin'
    // autoPage reads the margin (src/gen-tables.ts:189-214,243-246); an oversized margin leaves no room.
    ? (s, v) => [v].flat().every(m => m <= 2) && s.addTable(longRows('margin'), { ...at, colW: [4, 4], autoPage: true }) : undefined),
  'pres.defineSlideMaster.object': key => master(key, v => ({ objects: [{ [key]: v }] }), key === 'placeholder'
    ? (s, v) => s.addText('filled', { placeholder: v.options.name }) : undefined),
  'pres.defineSlideMaster.text': key => master(key, v => ({ objects: [{ text: { text: 'fixed', options: { x: 1, y: 2, w: 6, h: 1 }, [key]: v } }] })),
  'pres.defineSlideMaster.placeholder': key => master(key, v => ({ objects: [slot({ [key]: v })] }),
    // Text goes into text slots; a pic, chart, tbl or media slot stays empty (addText refuses it).
    (s, v) => (key !== 'type' || ['body', 'title'].includes(v)) && s.addText('filled', { placeholder: key === 'name' ? v : 'slot' })),
};
for (const [contract, maker] of Object.entries(masterMakers)) {
  for (const key of contracts[contract].filter(k => optionsOf('M2').includes(`${contract}.${k}`))) {
    const make = key === 'title' ? master(key, v => ({ title: v })) : maker(key);
    add(contract, key, valuesOf(contract, key), make, { own: true, deck: m2Deck(contract) });
  }
}
// addText into a slot passes a key the slot already sets (M2 setup unit: cleanOpts sets bullet,
// objectName, line and the spacing, the slot its style keys): refused with UNSUPPORTED_OPTION (PR #1009 m5).
add('pres.defineSlideMaster.placeholder', 'fontSize', [[], [{ fontSize: 14 }, { color: 'FF0000' }, { bullet: true }, { objectName: 'n' }, { lineSpacing: 20 }]
  .map(v => [v, UNSUPPORTED, Object.keys(v)[0]])], (pres, v) => {
  pres.defineSlideMaster({ title: `Styled ${++masters}`, objects: [slot({ fontSize: 20, color: '0000FF' })] });
  pres.addSlide({ masterName: `Styled ${masters}` }).addText('x', { placeholder: 'slot', ...v });
}, { own: true, deck: m2Deck('pres.defineSlideMaster.placeholder'), name: 'addText into a styled slot' });
// addSlide({ masterName }): the value names a master the case defined before (or not).
add('pres.addSlide.defined', 'masterName', valuesOf('pres.addSlide.defined', 'masterName'), (pres, v, refused) => {
  const title = refused ? `Defined ${++masters}` : v;
  pres.defineSlideMaster({ title, objects: [slot({})] });
  const s = pres.addSlide({ masterName: v });
  if (!refused) s.addText('filled', { placeholder: 'slot' });
}, { own: true, deck: m2Deck('pres.addSlide.defined') });
// A section before every slide of its deck: a slide outside every section is an upstream defect (case_defect_sections).
add('pres.addSlide.defined', 'sectionTitle', valuesOf('pres.addSlide.defined', 'sectionTitle'), (pres, v) => {
  pres.defineSlideMaster({ title: `Section ${++masters}`, objects: [slot({})] });
  pres.addSection({ title: 'S' });
  pres.addSlide({ masterName: `Section ${masters}`, sectionTitle: v }).addText('in S', { placeholder: 'slot' });
}, { own: true, deck: 'case_m2_pres.addSlide.defined.sectionTitle' });

// Call shapes (`milestones`): several rows, plain string and number cells, run arrays.
add('slide.addTable:rows', 'rows', [[2, 3, 20], [[0, INVALID]]], (s, n) => s.addTable(Array.from({ length: n }, (_, r) => [text2(`row ${r + 1} of ${n}`)]), { ...at, colW: [6] }),
  { perSlide: true, deck: m2Deck('tableShapes'), option: 'slide.addTable:rows', path: 'rows' });
add('tableCell:string', 'text', [['a', '', 0, 12.5, '<&>"', 'a\nb'], [[NaN, INVALID, 'rows[0][0]']]], (s, v) => s.addTable([[v, 'b'], ['c', 'd']], { ...at, colW: [4, 4] }),
  { perSlide: true, deck: m2Deck('tableShapes'), option: 'tableCell:string', path: 'rows[0][0]' });
add('tableCell.text:runs', 'runs', [[[], [text2('a')], [text2('a'), text2('b', { bold: true })], [text2('a\nb')], [text2(0)]], [[[{ text: null }], INVALID, 'rows[0][0].text[0]']]],
  (s, v) => s.addTable([[{ text: v, options: {} }], [text2('below')]], { ...at, colW: [6] }),
  { perSlide: true, deck: m2Deck('tableShapes'), option: 'tableCell.text:runs' });

// ----------------------------------------------------------------- generation

function generated() {
  const decks = new Map();
  const deckOf = name => decks.get(name) ?? decks.set(name, { name, cases: [] }).get(name);
  let defects = 0;
  for (const { contract, key, ok: values, refused, make, perSlide, own, deck, path = key, name, api = contract, option = `${contract}.${key}` } of table_) {
    const cases = deckOf(deck ?? 'case_' + contract).cases;
    const title = name ?? option;
    const bad = v => v?.[DEFECT] && (!v[DEFECT].apis || v[DEFECT].apis.includes(api));
    // `own`: the maker adds the case's slide itself, after the presentation calls it needs.
    const one = (pres, v, refused) => (own ? make(pres, v, refused) : make(pres.addSlide(), v, 0, pres, refused));
    for (const v of values.filter(bad)) {
      deckOf(`case_defect_${++defects}`).cases.push({
        name: `${title} = ${show(v.value)}`, option, defect: v[DEFECT].why,
        run: pres => one(pres, v.value),
      });
    }
    const ok = values.filter(v => !bad(v)).map(v => (v?.[DEFECT] ? v.value : v));
    const groups = perSlide || own ? ok.map(v => [v]) : ok.length ? [ok] : [];
    for (const values of groups) {
      cases.push({
        name: perSlide || own ? `${title} = ${show(values[0])}` : title, option,
        run: pres => {
          if (own) return one(pres, values[0]);
          const s = pres.addSlide();
          values.forEach((v, i) => make(s, v, i, pres));
        },
      });
    }
    // A refused entry may name its own option path as a third item.
    for (const [value, code, at = path] of refused) {
      cases.push({
        name: `${title} = ${show(value)}`, option, expect: { code, ...(at === null ? {} : { option: at }) },
        run: pres => one(pres, value, true),
      });
    }
  }
  return [...decks.values()];
}

// Presentation-wide options: one deck per accepted value, one deck for the refusals.
const presAccepted = [
  ...['title', 'subject', 'author', 'company'].flatMap(key => ['', '<&>"\' ü'].map(v => [`pres.${key}`, v, pres => { pres[key] = v; },
    key === 'company' && v ? COMPANY : undefined])),
  ...['1', '0', '2147483647'].map(v => ['pres.revision', v, pres => { pres.revision = v; }]),
  ...['LAYOUT_16x9', 'LAYOUT_16x10', 'LAYOUT_4x3', 'LAYOUT_WIDE'].map(v => ['pres.layout', v, pres => { pres.layout = v; }]),
  // src/pptxgen.ts:581-590; ours takes 1..56 inches (index.mjs `dimension`).
  ...[['width', 1], ['width', 1.0001], ['width', 55.9999], ['width', 56], ['height', 1], ['height', 56], ['height', 7.5], ['name', 'Layout <&>']]
    .map(([key, v]) => [`pres.defineLayout.${key}`, v, pres => {
      const layout = { name: 'CASE', width: 10, height: 5, [key]: v };
      pres.defineLayout(layout);
      pres.layout = layout.name;
    }]),
  ...[true, false].map(v => ['pres.rtlMode', v, pres => { pres.rtlMode = v; }]),
  ...['Arial', 'Noto Sans JP', ''].flatMap(v => ['headFontFace', 'bodyFontFace'].map(key => [`pres.theme.${key}`, v, pres => { pres.theme = { [key]: v }; }])),
];
const presRefused = [
  ...['title', 'subject', 'author', 'company', 'revision'].map(key => [`pres.${key}`, 1, INVALID, undefined, pres => { pres[key] = 1; }]),
  ['pres.layout', 'LAYOUT_BOGUS', INVALID, undefined, pres => { pres.layout = 'LAYOUT_BOGUS'; }],
  ...[['width', 0.99], ['width', 56.01], ['height', 0.99], ['height', 56.01], ['width', '10']].map(([key, v]) => [`pres.defineLayout.${key}`, v, INVALID, key,
    pres => { pres.defineLayout({ name: 'BAD', width: 10, height: 5, [key]: v }); }]),
  ['pres.defineLayout.name', '', INVALID, 'name', pres => { pres.defineLayout({ name: '', width: 10, height: 5 }); }],
  ['pres.rtlMode', 'yes', INVALID, undefined, pres => { pres.rtlMode = 'yes'; }],
  ['pres.theme.headFontFace', 1, INVALID, 'headFontFace', pres => { pres.theme = { headFontFace: 1 }; }],
  ['pres.theme.bodyFontFace', 1, INVALID, 'bodyFontFace', pres => { pres.theme = { bodyFontFace: 1 }; }],
  ['pres.theme', { titleFontFace: 'Arial' }, UNSUPPORTED, 'titleFontFace', pres => { pres.theme = { titleFontFace: 'Arial' }; }],
];

function presDecks() {
  const counts = new Map();
  const decks = presAccepted.map(([option, value, assign, why]) => {
    const n = counts.set(option, (counts.get(option) ?? 0) + 1).get(option);
    return {
      name: `case_${option}_${n}`,
      cases: [{ name: `${option} = ${show(value)}`, option, ...(why && { defect: why }), run: pres => {
        const s = pres.addSlide();
        assign(pres);
        s.addText(`${option} = ${show(value)}`, { x: 0.5, y: 0.5, w: 6, h: 1, fontSize: 24 });
      } }],
    };
  });
  decks.push({
    name: 'case_pres_refused',
    cases: presRefused.map(([option, value, code, path, assign]) => ({
      name: `${option} = ${show(value)}`, option, expect: { code, ...(path === undefined ? {} : { option: path }) },
      run: pres => { pres.addSlide(); assign(pres); },
    })),
  });
  return decks;
}

// Sections (src/pptxgen.ts:640-652,693-710): the calls depend on the deck's
// earlier sections, so the accepted calls are one sequence. A refusal case sets
// up the sections it needs on a deck of its own.
const sections = {
  name: 'case_pres.addSection',
  cases: [
    { name: 'pres.addSection.title = "A"', option: 'pres.addSection.title', run: pres => { pres.addSection({ title: 'A' }); pres.addSlide({ sectionTitle: 'A' }).addText('A', box(0)); } },
    { name: 'pres.addSlide.sectionTitle = "A" again', option: 'pres.addSlide.sectionTitle', run: pres => pres.addSlide({ sectionTitle: 'A' }).addText('A again', box(0)) },
    { name: 'pres.addSection.order = 0', option: 'pres.addSection.order', run: pres => { pres.addSection({ title: 'C', order: 0 }); pres.addSlide({ sectionTitle: 'C' }).addText('C', box(0)); } },
    { name: 'pres.addSection.order = 1 (before C, empty)', option: 'pres.addSection.order', run: pres => { pres.addSection({ title: 'B', order: 1 }); pres.addSlide({ sectionTitle: 'C' }).addText('C after B', box(0)); } },
    { name: 'pres.addSlide.sectionTitle = ""', option: 'pres.addSlide.sectionTitle', run: pres => pres.addSlide({ sectionTitle: '' }).addText('Default-1', box(0)) },
    { name: 'pres.addSection.order = 99 (past the end)', option: 'pres.addSection.order', run: pres => { pres.addSection({ title: 'Last <&>', order: 99 }); pres.addSlide({ sectionTitle: 'Last <&>' }).addText('last', box(0)); } },
    { name: 'pres.addSlide.sectionTitle = "C" (not last)', option: 'pres.addSlide.sectionTitle', expect: { code: 'SECTION_ORDER', option: 'sectionTitle' },
      run: pres => { pres.addSection({ title: 'A' }); pres.addSection({ title: 'C' }); pres.addSlide({ sectionTitle: 'A' }); } },
    // Duplicate titles resolve to the first match (src/pptxgen.ts:694), here not the last section (ADR-0037 M1 unit 13, m1).
    { name: 'pres.addSection.title = "A" (duplicate)', option: 'pres.addSection.title', expect: { code: 'SECTION_ORDER', option: 'sectionTitle' },
      run: pres => { pres.addSection({ title: 'A' }); pres.addSection({ title: 'B' }); pres.addSection({ title: 'A' }); pres.addSlide({ sectionTitle: 'A' }); } },
    { name: 'pres.addSlide.sectionTitle = "nope"', option: 'pres.addSlide.sectionTitle', expect: { code: NOT_FOUND, option: 'sectionTitle' }, run: pres => pres.addSlide({ sectionTitle: 'nope' }) },
    { name: 'pres.addSlide.sectionTitle = 1', option: 'pres.addSlide.sectionTitle', expect: { code: INVALID, option: 'sectionTitle' }, run: pres => pres.addSlide({ sectionTitle: 1 }) },
    { name: 'pres.addSection.title = ""', option: 'pres.addSection.title', expect: { code: INVALID, option: 'title' }, run: pres => { pres.addSlide(); pres.addSection({ title: '' }); } },
    { name: 'pres.addSection.order = -1', option: 'pres.addSection.order', expect: { code: INVALID, option: 'order' }, run: pres => { pres.addSlide(); pres.addSection({ title: 'N', order: -1 }); } },
    { name: 'pres.addSection.order = 1.5', option: 'pres.addSection.order', expect: { code: INVALID, option: 'order' }, run: pres => { pres.addSlide(); pres.addSection({ title: 'N', order: 1.5 }); } },
  ],
};
// Upstream leaves a slide added before the first section outside every section
// (src/pptxgen.ts:693-710), so the deck's sections do not cover p:sldIdLst;
// ours puts it in "Default Section" (ADR-0037 M1 unit 5).
const sectionless = {
  name: 'case_defect_sections',
  cases: [{ name: 'pres.addSlide before the first pres.addSection', option: 'pres.addSlide.sectionTitle',
    defect: 'slides before the first section are in no section (src/pptxgen.ts:693-710)',
    run: pres => { pres.addSlide().addText('no section', box(0)); pres.addSection({ title: 'A' }); } }],
};

// Refused when the deck is built (ADR-0037 §2): a link to a slide beyond the
// final deck (LinkSlideNotFound) and an unsafe scheme (UnsafeLinkScheme).
const atWrite = [
  { name: 'hyperlink.slide = 2 on a one-slide deck', option: 'hyperlink.slide', expect: { code: 'BUILD', at: 'write', rust: 'LinkSlideNotFound' },
    run: pres => pres.addSlide().addShape('rect', { ...box(0), hyperlink: { slide: 2 } }) },
  { name: 'hyperlink.url = "javascript:..."', option: 'hyperlink.url', expect: { code: 'BUILD', at: 'write', rust: 'UnsafeLinkScheme' },
    run: pres => pres.addSlide().addShape('rect', { ...box(0), hyperlink: { url: 'javascript:alert(1)' } }) },
];

// ----------------------------------------------------------------- hand-written

// Combinations the upstream demos do not cover.
const presets = Object.keys(ShapeType).filter(name => !['custGeom', 'folderCorner'].includes(name));
const handWritten = {
  name: 'case_combinations',
  cases: [
    ...Array.from({ length: Math.ceil(presets.length / 48) }, (_, k) => ({
      name: `every preset ${k * 48 + 1}-${Math.min((k + 1) * 48, presets.length)}`, option: 'slide.addShape',
      run: pres => { const s = pres.addSlide(); presets.slice(k * 48, (k + 1) * 48).forEach((name, i) => s.addShape(name, { ...box(i), fill: { color: 'DDEEFF' } })); },
    })),
    { name: 'subscript and superscript together (subscript wins)', option: 'runOptions.subscript', run: pres => pres.addSlide().addText([
      { text: 'H', options: {} }, { text: '2', options: { subscript: true, superscript: true } }, { text: 'O', options: { superscript: true } },
    ], { ...box(0), subscript: false }) },
    { name: 'run options inherit falsy values from the shape', option: 'runOptions', run: pres => pres.addSlide().addText([
      { text: 'a', options: { bold: false, fontSize: 0, color: 'FF0000' } }, { text: 'b', options: { italic: true, transparency: 0 } },
    ], { ...box(0), w: 6, bold: true, fontSize: 20, color: '0000FF', transparency: 40, fontFace: 'Arial' }) },
    { name: 'numbered bullets with indent levels and numberStartAt', option: 'bullet.numberStartAt', run: pres => pres.addSlide().addText([
      { text: 'one', options: { bullet: { type: 'number', numberStartAt: 3 }, breakLine: true } },
      { text: 'two', options: { bullet: { type: 'number', style: 'romanUcPeriod' }, indentLevel: 1, breakLine: true } },
      { text: 'three', options: { bullet: { code: '25BA', indent: 20 }, indentLevel: 2 } },
    ], { x: 0.5, y: 0.5, w: 8, h: 3 }) },
    { name: 'shape bullet reaches only the first array item', option: 'slide.addText.bullet', run: pres => pres.addSlide().addText([
      { text: 'first', options: { breakLine: true } }, { text: 'second', options: { breakLine: true } }, { text: 'third', options: { bullet: true } },
    ], { x: 0.5, y: 0.5, w: 8, h: 3, bullet: { type: 'number' } }) },
    { name: 'linked runs: colour, explicit underline false, tooltip, slide link', option: 'runOptions.hyperlink', run: pres => pres.addSlide().addText([
      { text: 'coloured ', options: { color: 'FF0000', hyperlink: { url: 'https://example.com/' } } },
      { text: 'no underline ', options: { underline: false, hyperlink: { url: 'https://example.com/b', tooltip: 'b' } } },
      { text: 'to slide 1', options: { hyperlink: { slide: 1 } } },
    ], { x: 0.5, y: 0.5, w: 10, h: 1 }) },
    { name: 'slide.color: before black, after run and shape colours', option: 'slide.color', run: pres => {
      const s = pres.addSlide();
      s.color = '00AA00';
      s.addText('slide colour', box(0));
      s.addText('shape colour', { ...box(1), color: 'FF0000' });
      s.addText([{ text: 'run colour', options: { color: '0000FF' } }, { text: ' slide colour' }], box(2));
      s.addTable([[{ text: 'tables ignore slide.color', options: {} }]], { x: 0.5, y: 3, colW: [6] });
      s.color = null;
      s.addText('black again', box(3));
    } },
    { name: 'slide.bkgd, then cleared, then an image background', option: 'slide.bkgd', run: pres => {
      const s = pres.addSlide();
      s.bkgd = 'FFEEDD';
      s.bkgd = null;
      s.background = { path: image('peace4') };
      s.addText('image background wins', box(0));
    } },
    { name: 'lineSpacing wins over lineSpacingMultiple', option: 'slide.addText.lineSpacing', run: pres => pres.addSlide().addText('a\nb\nc', { x: 0.5, y: 0.5, w: 4, h: 3, lineSpacing: 30, lineSpacingMultiple: 2 }) },
    { name: 'paragraph breaks: align changes, breakLine, softBreakBefore', option: 'runOptions.align', run: pres => pres.addSlide().addText([
      { text: 'left', options: { align: 'left' } }, { text: ' same paragraph', options: { align: 'left', breakLine: true } },
      { text: 'centred', options: { align: 'center' } }, { text: 'right\nsoft', options: { align: 'right', softBreakBefore: true } },
    ], { x: 0.5, y: 0.5, w: 8, h: 3 }) },
    { name: 'tabStops on a string apply to every line', option: 'slide.addText.tabStops', run: pres => pres.addSlide().addText('a\tb\nc\td', { x: 0.5, y: 0.5, w: 8, h: 2, tabStops: [{ position: 1 }, { position: 3, alignment: 'r' }] }) },
    { name: 'body: fit shrink, no wrap, bottom, margins', option: 'slide.addText.fit', run: pres => pres.addSlide().addText('a long line of text that would wrap in a narrow box', {
      x: 0.5, y: 0.5, w: 3, h: 1, fit: 'shrink', wrap: false, valign: 'bottom', margin: [2, 4, 6, 8], isTextBox: true,
    }) },
    { name: 'shape formatting together', option: 'slide.addShape', run: pres => pres.addSlide().addShape('roundRect', {
      x: 1, y: 1, w: 4, h: 2, fill: { color: 'accent2', transparency: 30 }, line: { color: 'FF0000', width: 3, dashType: 'lgDashDot', beginArrowType: 'oval', endArrowType: 'stealth' },
      shadow: { type: 'outer', blur: 5, offset: 3, angle: 120, opacity: 0.6, color: '333333' }, rotate: 30, flipH: true, rectRadius: 0.3, objectName: 'Combined', hyperlink: { slide: 1, tooltip: 'first' },
    }) },
    { name: 'image formatting together', option: 'slide.addImage', run: pres => pres.addSlide().addImage({
      path: image('starlabsLogo'), x: 1, y: 1, w: 3, h: 2, rotate: 15, flipV: true, transparency: 25, altText: 'logo', objectName: 'Logo',
      shadow: { type: 'outer', blur: 2, angle: 30, opacity: 0.3 }, hyperlink: { url: 'https://example.com/' }, sizing: { type: 'crop', w: 2, h: 1, x: 0.5, y: 0.5 },
    }) },
    { name: 'run formatting together', option: 'runOptions', run: pres => pres.addSlide().addText([
      { text: 'strike', options: { strike: 'dblStrike', charSpacing: 3, underline: { style: 'wavy', color: '00FF00' }, highlight: 'FFFF00' } },
      { text: ' sub', options: { subscript: true, fontFace: 'Courier New', fontSize: 18 } },
    ], { x: 0.5, y: 0.5, w: 8, h: 1 }) },
    { name: 'hidden slide with notes and a slide number', option: 'slide.hidden', run: pres => {
      const s = pres.addSlide();
      s.hidden = true;
      s.addNotes('first ');
      s.addNotes('second');
      s.slideNumber = { x: 12, y: 7, w: 1, h: 0.4, color: 'FF0000', fontFace: 'Arial', fontSize: 14, bold: true, align: 'right', valign: 'bottom', margin: [1, 2, 3, 4] };
      s.background = { color: 'EEEEEE', transparency: 20 };
    } },
    { name: 'addText with shape line and a line', option: 'slide.addText.shape', run: pres => pres.addSlide().addText('line', {
      x: 1, y: 1, w: 4, h: 0, shape: 'line', line: { width: 2, color: 'FF0000', dashType: 'dash', endArrowType: 'triangle' } }) },
    // src/gen-xml.ts:1065,1211-1222: empty text writes no run, also with a top-level link (m2 of PR #975).
    { name: 'top-level hyperlink on empty, zero and blank-line text', option: 'slide.addText.hyperlink', run: pres => {
      const s = pres.addSlide();
      s.addText('', { ...box(0), hyperlink: { url: 'https://example.com/empty' } });
      s.addText(0, { ...box(1), hyperlink: { url: 'https://example.com/zero' } });
      s.addText('a\n\nb', { ...box(2), h: 2, hyperlink: { slide: 1 } });
    } },
    { name: 'percent coordinates on every side', option: 'slide.addText.x', run: pres => pres.addSlide().addText('percent', { x: '10%', y: '20%', w: '50%', h: '30%', fill: 'DDDDDD' }) },
    // src/gen-xml.ts:303-305,317-318: a cell's own `{ type: 'none' }` keeps the table's fill out (#979).
    { name: 'table fill.type none on the table and on a cell', option: 'slide.addTable', run: pres => {
      const s = pres.addSlide();
      s.addTable([[{ text: 'none', options: { fill: { type: 'none', color: 'FF0000' } } }, { text: 'table', options: {} },
        { text: 'solid', options: { fill: { type: 'solid', color: '00FF00', transparency: 40 } } }]], { x: 0.5, y: 0.5, colW: [3, 3, 3], fill: { color: 'DDEEFF' } });
      s.addTable([[{ text: 'none', options: {} }, { text: 'own', options: { fill: 'accent1' } }]], { x: 0.5, y: 2, colW: [3, 3], fill: { type: 'none' } });
    } },
    { name: 'heading table as in the demos with an image background', option: 'slide.addTable', run: pres => {
      const s = pres.addSlide();
      s.background = { data: PNG };
      s.addTable([[
        { text: 'Heading', options: { color: 'FFFFFF', margin: 5, align: 'left', border: [null, null, { pt: '1', color: 'CFCFCF' }, null] } },
        { text: 'right', options: { color: 'accent1', margin: 0.1, align: 'right', border: [null, null, { pt: '1', color: 'CFCFCF' }, null] } },
      ]], { x: 0.5, y: 0.13, colW: [9, 3.33] });
    } },
  ],
};

// #990: without w and colW, the default table width needs the layout's _sizeW
// (src/gen-objects.ts:903). LAYOUT_WIDE (the setup's) assigned by name has none, so
// upstream writes a 0 EMU frame over 914,400 EMU columns; a defineLayout layout
// has one (src/pptxgen.ts:731), so the width is the slide less the margins.
const twoCells = [[{ text: 'a', options: {} }, { text: 'no w or colW', options: {} }]];
const tableDefaultWidth = [
  { name: 'case_table_width_named', cases: [{ name: 'addTable without w or colW on LAYOUT_WIDE (0 EMU frame)', option: 'slide.addTable.colW',
    run: pres => pres.addSlide().addTable(twoCells, { x: 0.5, y: 0.5 }) }] },
  { name: 'case_table_width_defined', cases: [{ name: 'addTable without w or colW on a defineLayout layout', option: 'slide.addTable.colW',
    run: pres => {
      pres.defineLayout({ name: 'CASE', width: 13.333, height: 7.5 });
      pres.layout = 'CASE';
      pres.addSlide().addTable(twoCells, { x: 0.5, y: 0.5 });
    } }] },
];

// M2 combinations the generated cases do not reach.
const m2HandWritten = {
  name: 'case_m2_combinations',
  cases: [
    // src/gen-xml.ts:302-303,1302-1305,1340-1342.
    { name: 'cell fontSize 0 under a table fontSize 0, a run size, empty run arrays', option: 'tableCellOptions.fontSize', run: pres => pres.addSlide().addTable([
      [text2('zero', { fontSize: 0 }), { text: [], options: {} }],
      [{ text: [text2('own', { fontSize: 20 }), text2(' inherits')], options: { fontSize: 0 } }, { text: [text2('')], options: {} }],
    ], { x: 1, y: 1, colW: [3, 3], fontSize: 0 }) },
    // src/gen-xml.ts:1340-1342, src/gen-objects.ts:832-835 (PR #1009 m3).
    { name: 'empty run array in a linked cell', option: 'tableCell.text:runs', run: pres => pres.addSlide().addTable([
      [{ text: [], options: { hyperlink: { url: 'https://example.com/' } } }, text2('no default black')],
    ], { x: 1, y: 1, colW: [3, 3], fontSize: 18 }) },
    { name: 'spans, fills, borders and valign together', option: 'tableCellOptions.colspan', run: pres => pres.addSlide().addTable([
      [text2('span 2 × 2', { colspan: 2, rowspan: 2, fill: { color: 'DDEEFF' }, valign: 'middle', align: 'center' }), text2('c', { color: 'FF0000' })],
      [text2('d', { fill: 'accent2', bold: true })],
      [text2('e'), text2('f', { italic: true }), text2('g', { fontFace: 'Arial', fontSize: 18 })],
    ], { x: 1, y: 1, colW: [2, 2, 2], rowH: [0.5, 0.5, 0.8], fill: { color: 'F4F4F4' }, border: { type: 'dash', pt: 1, color: '999999' }, valign: 'bottom' }) },
  ],
};

const all = [...generated(), ...presDecks(), sections, sectionless, handWritten, ...tableDefaultWidth, m2HandWritten];
all.find(deck => deck.name === 'case_hyperlink').cases.push(...atWrite);
export const decks = all;

// Every M1 option the cases cover, for the coverage test.
export const coveredOptions = new Set(decks.flatMap(d => d.cases.map(c => c.option)));
