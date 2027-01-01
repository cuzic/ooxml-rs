import test from 'node:test';
import assert from 'node:assert/strict';
import { copyFile, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { build } from 'esbuild';
import { validatePlan } from './plan-schema-validate.mjs';
import { createPptxGenJS, PptxGenJSCompatError } from '../src/pptxgenjs/index.mjs';
import { IMG_BROKEN } from '../src/pptxgenjs/img-broken.mjs';

// plan.rs v1. Every object key is checked on the JSON actually crossing the boundary.
const color = { rgb: true, scheme: true, alpha: true };
const link = { url: true, slide: true, tooltip: true };
const run = { text: true, sz: true, b: true, i: true, u: true, font: true, color, link,
  strike: true, baseline: true, spc: true, kern: true, highlight: color, uFill: color, breakBefore: true };
const borderLine = { w: true, solid: color, dash: true };
const tableCell = {
  anchor: true, fill: color, colspan: true, rowspan: true,
  paragraphs: [{ align: true, level: true, marL: true, indent: true, runs: [run], endPara: { lang: true, sz: true, font: true },
    bullet: { none: true, char: { char: true, sizePct: true }, autoNum: { scheme: true, startAt: true, sizePct: true, font: true } } }],
  margins: [true],
  borders: { left: borderLine, top: borderLine, right: borderLine, bottom: borderLine },
};
const shadowBody = { blur: true, distance: true, direction: true, color: { rgb: true }, alpha: true };
const shape = {
  kind: true, name: true, media: true, svg: true, crop: { l: true, t: true, r: true, b: true }, rounding: true, alpha: true,
  altText: true, rect: { x: true, y: true, cx: true, cy: true },
  rot: true, flipH: true, flipV: true,
  geometry: { preset: true, adj: [[true]] }, textBox: true, placeholder: { name: true, type: true, idx: true },
  fill: { none: true, solid: color }, line: { w: true, solid: color, dash: true, head: true, tail: true },
  link,
  shadow: { outer: shadowBody, inner: shadowBody },
  body: { anchor: true, insets: [true], wrap: true, autofit: true },
  paragraphs: [{
    align: true, level: true,
    bullet: { none: true, char: { char: true, sizePct: true }, autoNum: { scheme: true, startAt: true, sizePct: true, font: true } },
    spaceBefore: { points: true, percent: true }, spaceAfter: { points: true, percent: true },
    lineSpacing: { points: true, percent: true }, tabStops: [{ pos: true, algn: true }],
    marL: true, indent: true, runs: [run], endPara: { lang: true, sz: true, font: true },
  }],
  grid: [true], rowHeights: [true], rows: [{ cells: [tableCell] }],
};
const schema = {
  version: true, base: { sha256: true }, created: true, media: [{ kind: true, len: true }],
  presentation: {
    slideSize: { cx: true, cy: true }, rtl: true,
    props: { author: true, company: true, subject: true, title: true, revision: true },
    themeFonts: { major: true, minor: true },
  },
  sections: [{ title: true }],
  slides: [{
    layout: { defined: true, existing: { master: true, layout: true, name: true, part: true } },
    hidden: true, background: { solid: color, image: { media: true } },
    slideNumber: {
      rect: { x: true, y: true, cx: true, cy: true }, align: true,
      body: { anchor: true, insets: [true] },
      run: { sz: true, b: true, color, font: true },
    },
    notes: true, section: { new: true, existing: true, name: true }, objects: [shape],
  }],
};

schema.layouts = [{
  name: true, objects: [shape], background: schema.slides[0].background, slideNumber: schema.slides[0].slideNumber,
  placeholders: [{ name: true, kind: true, rect: shape.rect, prompt: true, paragraphs: shape.paragraphs }],
}];

function verify(value, allowed) {
  if (value === null || typeof value !== 'object') return;
  assert.equal(Array.isArray(value), Array.isArray(allowed));
  if (Array.isArray(value)) return value.forEach(item => verify(item, allowed[0]));
  for (const [key, child] of Object.entries(value)) {
    assert.ok(Object.hasOwn(allowed, key), key);
    verify(child, allowed[key]);
  }
}

// Built-in inspect layout data. Fingerprint and placeholder details are unused in this unit.
const blankDeckInfo = {
  masters: [{
    part: '/ppt/slideMasters/slideMaster1.xml',
    layouts: [
      'Title Slide', 'Title and Content', 'Section Header', 'Two Content', 'Comparison',
      'Title Only', 'Blank', 'Content with Caption', 'Picture with Caption',
      'Title and Vertical Text', 'Vertical Title and Text',
    ].map((name, i) => ({ name, part: '/ppt/slideLayouts/slideLayout' + (i + 1) + '.xml', placeholders: [] })),
  }],
  slideCount: 0, sections: [], slideSize: { cx: 12192000, cy: 6858000 },
};

function fixture(build = () => Uint8Array.of(10, 0, 255, 42).subarray(1, 3)) {
  const plans = [];
  const compressedFlags = [];
  const PptxGenJS = createPptxGenJS({
    blankDeckInfo,
    build(base, json, compressed) {
      assert.equal(base, null);
      const plan = JSON.parse(json);
      verify(plan, schema);
      validatePlan(plan);
      plans.push(plan);
      compressedFlags.push(compressed);
      return build();
    },
  }, () => new Date('2026-12-26T10:30:00.999+01:00'));
  const pres = new PptxGenJS();
  return {
    pres, plans, compressedFlags,
    async plan() {
      await pres.write('uint8array');
      return plans.at(-1);
    },
  };
}

// src/pptxgen.ts:315-335,679
function expected(object) {
  return {
    version: 1, base: null, created: '2026-12-26T09:30:00Z',
    presentation: {
      slideSize: { cx: 9144000, cy: 5143500 },
      props: {
        title: 'PptxGenJS Presentation', subject: 'PptxGenJS Presentation',
        company: 'PptxGenJS', author: 'PptxGenJS', revision: '1',
      },
    },
    sections: [],
    slides: [{
      layout: { existing: { master: 0, layout: 6, name: 'Blank', part: '/ppt/slideLayouts/slideLayout7.xml' } },
      hidden: false, background: null, slideNumber: null, notes: null, section: null, objects: [object],
    }],
  };
}

// src/gen-xml.ts:136-139,422,488,505,965,992,1080-1092; src/gen-objects.ts:1032,1069
test('Hello plan', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addText('Hello', { x: 1, y: 1, w: 4, h: 1, fontSize: 24, color: '0088CC' });
  assert.deepEqual(await plan(), expected({
    kind: 'shape', name: 'Text 0', textBox: false, geometry: { preset: 'rect' },
    rect: { x: 914400, y: 914400, cx: 3657600, cy: 914400 },
    fill: { none: true }, line: {}, body: { anchor: 'ctr', wrap: 'square' },
    paragraphs: [{ bullet: { none: true }, marL: 0, indent: 0, endPara: { lang: 'en-US', sz: 2400 }, runs: [{ text: 'Hello', sz: 2400, color: { rgb: '0088CC' } }] }],
  }));
});

// src/gen-xml.ts:107-110,392,965-971,1247-1256,1292-1299; src/gen-objects.ts:1062
test('two paragraphs with styled runs', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addText([
    { text: 'First', options: { bold: true, breakLine: true } },
    { text: 'Second', options: { italic: true, underline: true } },
    { text: '!', options: { underline: { style: 'dbl' } } },
  ]);
  assert.deepEqual(await plan(), expected({
    kind: 'shape', name: 'Text 0', textBox: false, geometry: { preset: 'rect' },
    rect: { x: 0, y: 0, cx: 6858000, cy: 0 }, fill: { none: true }, line: {},
    body: { anchor: 'ctr', wrap: 'square' },
    paragraphs: [
      { bullet: { none: true }, marL: 0, indent: 0, endPara: { lang: 'en-US' }, runs: [{ text: 'First', b: true, color: { rgb: '000000' } }] },
      { bullet: { none: true }, marL: 0, indent: 0, endPara: { lang: 'en-US' }, runs: [
        { text: 'Second', i: true, u: 'sng', color: { rgb: '000000' } },
        { text: '!', u: 'dbl', color: { rgb: '000000' } },
      ] },
    ],
  }));
});

// src/gen-objects.ts:675-701; src/gen-xml.ts:422,488,505-511,1160; src/gen-utils.ts:89,200
test('roundRect plan and point width', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addShape('roundRect', {
    fill: { color: 'FF0000', transparency: 50 }, line: { color: '0000FF', width: 2 },
  });
  assert.deepEqual(await plan(), expected({
    kind: 'shape', name: 'Shape 0', textBox: false, geometry: { preset: 'roundRect' },
    rect: { x: 914400, y: 914400, cx: 914400, cy: 914400 },
    fill: { solid: { rgb: 'FF0000', alpha: 50000 } },
    line: { w: 25400, solid: { rgb: '0000FF' } }, body: {}, paragraphs: [],
  }));
});

// #979: ShapeFillProps.type (src/core-interfaces.ts:190-194). src/gen-utils.ts:198,206-213
// writes no fill element for 'none' (src/gen-xml.ts:505), the plain solid fill for 'solid'.
test('fill.type on shapes and text', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  slide.addShape('rect', { fill: { type: 'none' } });
  slide.addShape('rect', { fill: { type: 'none', color: 'FF0000', transparency: 50 } });
  slide.addText('t', { fill: { type: 'none' } });
  slide.addShape('rect', { fill: { type: 'solid', color: 'accent1', transparency: 25 } });
  const before = await plan();
  const objects = before.slides[0].objects;
  for (const object of objects.slice(0, 3)) assert.ok(!('fill' in object));
  assert.deepEqual(objects[3].fill, { solid: { scheme: 'accent1', alpha: 75000 } });
  for (const [api, add] of [['slide.addShape', fill => slide.addShape('rect', { fill })], ['slide.addText', fill => slide.addText('t', { fill })]]) {
    // Outside the d.ts union, or `solid` with no colour (upstream warns and writes black).
    for (const type of ['gradient', '', null, 'NONE']) {
      assert.throws(() => add({ type, color: 'FF0000' }), refusal('INVALID_VALUE', api, 'fill.type'));
    }
    assert.throws(() => add({ type: 'solid' }), refusal('INVALID_VALUE', api, 'fill.color'));
    assert.throws(() => add({ type: 'none', color: 'bad' }), refusal('INVALID_VALUE', api, 'fill.color'));
    assert.throws(() => add({ type: 'none', transparency: 101 }), refusal('INVALID_VALUE', api, 'fill.transparency'));
  }
  assert.deepEqual(await plan(), before);
});

async function text(opts, value = 'X') {
  const { pres, plan } = fixture();
  pres.addSlide().addText(value, opts);
  return (await plan()).slides[0].objects[0];
}

// src/gen-utils.ts:25-29
test('99.99 inches and 100 EMU', async () => {
  assert.deepEqual((await text({ x: 99.99, y: 100, w: 0, h: 0 })).rect, { x: 91430856, y: 100, cx: 0, cy: 0 });
});

// src/gen-utils.ts:21
test('numeric strings', async () => {
  const { rect } = await text({ x: '1.5', y: '100' });
  assert.equal(rect.x, 1371600);
  assert.equal(rect.y, 100);
});

// src/pptxgen.ts:315-318,679; src/gen-utils.ts:32-34
test('percentages use the captured layout', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  pres.layout = 'LAYOUT_WIDE';
  slide.addText('X', { x: '50%', y: '50%', w: '50%', h: '50%' });
  const result = await plan();
  assert.deepEqual(result.presentation.slideSize, { cx: 12192000, cy: 6858000 });
  assert.deepEqual(result.slides[0].objects[0].rect, { x: 4572000, y: 2571750, cx: 4572000, cy: 2571750 });
});

// src/gen-utils.ts:136-159
test('hex and scheme colors', async () => {
  for (const color of ['#aabcDE', 'aabcde']) {
    assert.deepEqual((await text({ color })).paragraphs[0].runs[0].color, { rgb: 'AABCDE' });
  }
  for (const scheme of 'tx1 tx2 bg1 bg2 accent1 accent2 accent3 accent4 accent5 accent6'.split(' ')) {
    assert.deepEqual((await text({ color: scheme })).paragraphs[0].runs[0].color, { scheme });
  }
});

// src/gen-utils.ts:200; src/gen-xml.ts:992
test('text transparency', async () => {
  const obj = await text({ transparency: 32.5, color: 'tx1' });
  assert.deepEqual(obj.paragraphs[0].runs[0].color, { scheme: 'tx1', alpha: 67500 });
});

// src/gen-xml.ts:397-405; src/gen-utils.ts:89
test('margin order and uniform points', async () => {
  assert.deepEqual((await text({ margin: [1, 2, 3, 4] })).body.insets, [12700, 50800, 25400, 38100]);
  assert.deepEqual((await text({ margin: 0.5 })).body.insets, Array(4).fill(6350));
});

// src/gen-xml.ts:965,996-998,1292-1304
test('font size rounding and inheritance', async () => {
  const obj = await text({ fontFace: 'Arial' }, [{ text: 'a', options: { fontSize: 10.126 } }, { text: 'b' }]);
  assert.deepEqual(obj.paragraphs[0].runs.map(r => [r.sz, r.font]), [[1013, 'Arial'], [1013, 'Arial']]);
});

// src/gen-xml.ts:846-857,1065,1080-1109,1211-1222; src/gen-objects.ts:1093-1095
test('body, alignment, and newlines', async () => {
  const obj = await text({ align: 'center', valign: 'top', fit: 'shrink', wrap: false, shape: 'ellipse' }, 'a\r\n\nb');
  assert.deepEqual(obj.geometry, { preset: 'ellipse' });
  assert.deepEqual(obj.body, { anchor: 't', wrap: 'none', autofit: 'normal' });
  assert.deepEqual(obj.paragraphs.map(p => [p.align, p.runs.length]), [['ctr', 1], ['ctr', 0], ['ctr', 1]]);
  assert.equal((await text({ fit: 'resize' }, 'a')).body.autofit, 'shape');
});

// src/gen-xml.ts:1214-1222: text ending in a newline is written unsplit, its
// line breaks inside one a:t, which Rust refuses at build ("line break in
// run"); ours refuses it at the call and records nothing (M1 cases).
test('text ending in a newline is refused at the call', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  assert.throws(() => slide.addText('a\n', { fit: 'resize' }), refusal('INVALID_VALUE', 'slide.addText', 'text[0].text'));
  assert.throws(() => slide.addText([{ text: 'a' }, { text: 'b\nc\r\n' }]), refusal('INVALID_VALUE', 'slide.addText', 'text[1].text'));
  slide.addText('a\nb');
  assert.deepEqual((await plan()).slides[0].objects.map(o => o.paragraphs.map(p => p.runs.map(r => r.text))), [[['a'], ['b']]]);
});

// src/pptxgen.ts:119-131,315-332,720-736; src/slide.ts:135,202; src/gen-xml.ts:1579-1582
test('settings, notes, and independent slide records', async () => {
  const { pres, plan } = fixture();
  for (const [layout, cy] of [['LAYOUT_4x3', 6858000], ['LAYOUT_16x10', 5715000], ['LAYOUT_16x9', 5143500]]) {
    pres.layout = layout;
    assert.deepEqual((await plan()).presentation.slideSize, { cx: 9144000, cy });
  }
  pres.defineLayout({ name: 'custom', width: 8, height: 5 });
  pres.layout = 'custom';
  const props = { author: 'A', company: 'B', title: 'C', subject: 'D', revision: '3' };
  Object.assign(pres, props);
  const slide = pres.addSlide().addNotes('A').addNotes('\nB');
  slide.hidden = true;
  pres.addSlide().addShape(pres.ShapeType.star5, { objectName: 'Star', line: {} }).addText('next');
  const result = await plan();
  assert.deepEqual(result.presentation, { props, slideSize: { cx: 7315200, cy: 4572000 } });
  assert.equal(result.slides[0].notes, 'A\r\nB');
  assert.equal(result.slides[0].hidden, true);
  const [star, next] = result.slides[1].objects;
  assert.equal(star.name, 'Star');
  assert.equal(star.geometry.preset, 'star5');
  assert.deepEqual(star.line, { w: 12700, solid: { rgb: '333333' } });
  assert.equal(next.name, 'Text 1');
});

function refusal(code, api, option) {
  return error => {
    assert.ok(error instanceof PptxGenJSCompatError);
    assert.deepEqual([error.code, error.api, error.option], [code, api, option]);
    return true;
  };
}

// src/pptxgen.ts:640,742; src/slide.ts:86-92,146-244
for (const [scope, names] of [
  ['pres', ['defineSlideMaster']],
  ['slide', ['addTable', 'addChart', 'addMedia']],
]) {
  for (const name of names) test('refuse ' + scope + '.' + name, async () => {
    const { pres, plan } = fixture();
    const target = scope === 'pres' ? pres : pres.addSlide();
    const before = await plan();
    const call = /^(add|define)/.test(name) ? () => target[name]({}) : () => { target[name] = true; };
    assert.throws(call, refusal('UNSUPPORTED_API', scope + '.' + name));
    assert.deepEqual(await plan(), before);
  });
}

// src/gen-utils.ts:139-154; src/gen-xml.ts:429,511-513,989-995; src/pptxgen.ts:670,695
test('reject unknown options and invalid values atomically', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  const before = await plan();
  assert.throws(() => pres.addSlide({ masterName: 'A' }), refusal('UNSUPPORTED_OPTION', 'pres.addSlide', 'masterName'));
  assert.throws(() => pres.addSlide({ sectionTitle: 'A' }), refusal('NOT_FOUND', 'pres.addSlide', 'sectionTitle'));
  for (const key of ['lang', 'baseline', 'autoFit', 'constructor']) {
    assert.throws(() => slide.addText('bad', { [key]: false }), refusal('UNSUPPORTED_OPTION', 'slide.addText', key));
  }
  for (const key of ['glow']) {
    assert.throws(() => slide.addShape('rect', { [key]: 1 }), refusal('UNSUPPORTED_OPTION', 'slide.addShape', key));
  }
  for (const key of ['type', 'transparency']) {
    assert.throws(() => slide.addShape('line', { line: { [key]: 'x' } }),
      refusal('UNSUPPORTED_OPTION', 'slide.addShape', 'line.' + key));
  }
  assert.throws(() => slide.addShape('custGeom'), refusal('UNSUPPORTED_OPTION', 'slide.addShape', 'shape'));
  assert.throws(() => slide.addText([{ text: 'ok' }, { text: 'bad', options: { glow: {} } }]),
    refusal('UNSUPPORTED_OPTION', 'slide.addText', 'text[1].options.glow'));
  for (const color of ['red', '#123', 'accent7', 'FFFFFF00']) {
    assert.throws(() => slide.addText('bad', { color }), { code: 'INVALID_VALUE', api: 'slide.addText', option: 'color', value: color });
  }
  assert.throws(() => slide.addShape('rect', { fill: { color: 'bad' } }),
    refusal('INVALID_VALUE', 'slide.addShape', 'fill.color'));
  assert.throws(() => { pres.layout = 'bad'; }, refusal('INVALID_VALUE', 'pres.layout'));
  assert.deepEqual(await plan(), before);
});

// src/pptxgen.ts:553-560,585-590
test('write formats preserve the byte range', async () => {
  const { pres } = fixture();
  const bytes = Uint8Array.of(0, 255);
  for (const input of [undefined, '', { outputType: '' }, { outputType: 'blob' }]) {
    const blob = await pres.write(input);
    assert.ok(blob instanceof Blob);
    assert.deepEqual(new Uint8Array(await blob.arrayBuffer()), bytes);
  }
  assert.equal(await pres.write('base64'), 'AP8=');
  assert.equal(await pres.write('binarystring'), '\x00\xff');
  assert.deepEqual(await pres.write('nodebuffer'), Buffer.from(bytes));
  assert.deepEqual(await pres.write('arraybuffer'), bytes.buffer);
  assert.deepEqual(await pres.write({ outputType: 'uint8array' }), bytes);
  const saved = globalThis.Buffer;
  try {
    globalThis.Buffer = undefined;
    await assert.rejects(pres.write('nodebuffer'), refusal('INVALID_VALUE', 'pres.write', 'outputType'));
    assert.equal(await pres.write('base64'), 'AP8=');
  } finally {
    globalThis.Buffer = saved;
  }
});

test('build error retains path and allows retry', async () => {
  let fail = true;
  const { pres, plans } = fixture(() => {
    if (fail) throw JSON.stringify({ code: 'InvalidPlan', path: '/slides/0', message: 'failure' });
    return Uint8Array.of(42);
  });
  pres.addSlide().addText('recorded');
  await assert.rejects(pres.write(), { name: 'PptxGenJSCompatError', code: 'BUILD', rustCode: 'InvalidPlan', path: '/slides/0' });
  fail = false;
  assert.deepEqual(await pres.write('uint8array'), Uint8Array.of(42));
  assert.deepEqual(plans[1], plans[0]);
});

// src/core-enums.ts:121-300,210; src/gen-xml.ts:429,488
test('only representable ShapeType values can reach the backend', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  const names = Object.keys(pres.ShapeType);
  assert.equal(names.length, 179);
  const supported = names.filter(name => !['custGeom', 'folderCorner'].includes(name));
  for (const name of supported) slide.addShape(name);
  for (const name of ['custGeom', 'folderCorner']) {
    assert.throws(() => slide.addShape(name), refusal('UNSUPPORTED_OPTION', 'slide.addShape', 'shape'));
    assert.throws(() => slide.addText('x', { shape: name }), refusal('UNSUPPORTED_OPTION', 'slide.addText', 'shape'));
  }
  assert.deepEqual((await plan()).slides[0].objects.map(obj => obj.geometry.preset), supported);
});

// src/gen-xml.ts:505-511,965-998,1292-1299; src/gen-objects.ts:1030-1032
test('text frame and run options are captured at add time', async () => {
  const { pres, plan } = fixture();
  const fill = { color: 'bg1' };
  const options = { color: '#abc123', fontSize: 14, bold: false };
  pres.addSlide().addText([{ text: 'A', options }], {
    objectName: 'A&B', bold: true, italic: true, transparency: 10, fill, line: { color: 'tx2', width: 0.5 },
  });
  fill.color = 'bad';
  options.color = 'bad';
  const obj = (await plan()).slides[0].objects[0];
  assert.equal(obj.name, 'A&B');
  assert.deepEqual(obj.fill, { solid: { scheme: 'bg1' } });
  assert.deepEqual(obj.line, { solid: { scheme: 'tx2' }, w: 6350 });
  assert.deepEqual(obj.paragraphs[0].runs[0], {
    text: 'A', sz: 1400, b: true, i: true, color: { rgb: 'ABC123', alpha: 90000 },
  });
});

// src/pptxgen.ts:679,720-736; src/gen-xml.ts:136-139
test('shape percentages capture a custom size even across layout redefinition', async () => {
  const { pres, plan } = fixture();
  pres.defineLayout({ name: 'small', width: 4, height: 3 });
  pres.layout = 'small';
  const slide = pres.addSlide();
  pres.defineLayout({ name: 'small', width: 8, height: 6 });
  pres.layout = 'small';
  slide.addShape('rect', { x: 0, y: 0, w: '50%', h: '50%' });
  assert.deepEqual((await plan()).slides[0].objects[0].rect, { x: 0, y: 0, cx: 1828800, cy: 1371600 });
});

// src/gen-objects.ts:1062; src/gen-xml.ts:507-515: a bare `<a:ln>` without width or color.
test('text lines never borrow shape defaults', async () => {
  assert.deepEqual((await text({})).line, {});
  assert.deepEqual((await text({ line: {} })).line, {});
  assert.deepEqual((await text({ line: { width: 0 } })).line, {});
  const line = { color: 'FF0000', width: 2 };
  assert.deepEqual((await text({ line })).line, { w: 25400, solid: { rgb: 'FF0000' } });
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  const before = await plan();
  for (const partial of [{ color: 'FF0000' }, { width: 1 }, { ...line, width: 0 }]) {
    assert.throws(() => slide.addText('bad', { line: partial }),
      refusal('UNSUPPORTED_OPTION', 'slide.addText', 'line'));
  }
  assert.deepEqual(await plan(), before);
});

// src/gen-objects.ts:671 gives a shape without a line `{ type: 'none' }`, which
// src/gen-xml.ts:507-515 writes as a bare `<a:ln>`.
test('a shape without a line records an empty line', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addShape('rect', {});
  assert.deepEqual((await plan()).slides[0].objects[0].line, {});
});

// src/gen-objects.ts:676,684-692; src/gen-xml.ts:1160 returns before src/gen-xml.ts:1080.
test('shapes retain line defaults and have no text body wrap', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  for (const line of [{}, { width: 0 }, { color: 'tx1' }, { width: 2 }]) slide.addShape('rect', { line });
  const objects = (await plan()).slides[0].objects;
  for (const object of objects) assert.deepEqual(object.body, {});
  assert.deepEqual(objects.map(o => o.line), [
    { w: 12700, solid: { rgb: '333333' } },
    { w: 12700, solid: { rgb: '333333' } },
    { w: 12700, solid: { scheme: 'tx1' } },
    { w: 25400, solid: { rgb: '333333' } },
  ]);
});

// src/pptxgen.ts:552-560,587; JSZip lib/object.js:330-342, lib/support.js:3-12
test('null write and JSZip output aliases', async () => {
  const { pres } = fixture();
  assert.ok(await pres.write(null) instanceof Blob);
  assert.deepEqual(await pres.write('array'), [0, 255]);
  assert.equal(await pres.write({ outputType: 'string' }), String.fromCharCode(0, 255));
  assert.equal(await pres.write('BASE64'), 'AP8=');
  assert.deepEqual(await pres.write('STREAM'), Buffer.from([0, 255]));
  for (const type of ['text', 'stream', 'nodestream', 'other']) {
    await assert.rejects(pres.write(type), refusal('INVALID_VALUE', 'pres.write', 'outputType'));
  }
});

// src/slide.ts:242; src/gen-xml.ts:1202-1211,1065
test('numeric text and zero follow run conversion', async () => {
  assert.equal((await text({}, 5)).paragraphs[0].runs[0].text, '5');
  assert.deepEqual((await text({}, 0)).paragraphs[0].runs, []);
  const obj = await text({}, [{ text: -1.5 }, { text: 0 }]);
  assert.deepEqual(obj.paragraphs[0].runs.map(r => r.text), ['-1.5']);
});

// src/gen-xml.ts:965,1295
test('font size strings, omitted zero and inherited zero', async () => {
  assert.ok(!Object.hasOwn((await text({ fontSize: 0 })).paragraphs[0].runs[0], 'sz'));
  const obj = await text({ fontSize: '7.5' }, [
    { text: 'a', options: { fontSize: 0 } }, { text: 'b', options: { fontSize: '10.126' } },
  ]);
  assert.deepEqual(obj.paragraphs[0].runs.map(r => r.sz), [750, 1013]);
  for (const fontSize of ['0', 'bad']) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { fontSize }),
      refusal('INVALID_VALUE', 'slide.addText', 'fontSize'));
  }
});

// Heading-table fixtures: the demo form (demos/modules/enums.mjs:19,29-33).
const TABLE_OPTS = { x: 0.5, y: 0.13, colW: [9, 3.33] };
function headingRows(left = 'Demo', right = 'PptxGenJS') {
  return [[
    { text: left, options: { color: '9F9F9F', margin: 3, border: [null, null, { pt: '1', color: 'CFCFCF' }, null] } },
    { text: right, options: { color: '9F9F9F', margin: 3, border: [0, 0, { pt: '1', color: 'CFCFCF' }, 0], align: 'right' } },
  ]];
}
async function table(rows, opts = TABLE_OPTS, layout = 'LAYOUT_WIDE') {
  const { pres, plan } = fixture();
  pres.layout = layout;
  pres.addSlide().addTable(rows, opts);
  return (await plan()).slides[0].objects[0];
}

// src/gen-xml.ts:1214-1222: a trailing newline is not split, so no empty paragraph appears.
test('table cell run ending in a newline adds no empty paragraph', async () => {
  const cell = async text => (await table([[{ text }]], { ...TABLE_OPTS, colW: [9] })).rows[0].cells[0];
  const trailing = await cell([{ text: 'A\n' }, { text: 'B' }]);
  assert.equal(trailing.paragraphs.length, 1);
  assert.equal((await cell([{ text: 'A\nB' }])).paragraphs.length, 2);
});

// src/gen-xml.ts:1229-1235: compare the raw align, like addText; an item without options takes the cell's.
test('table cell run lists split paragraphs by raw align (M1)', async () => {
  const paras = async (text, options) =>
    (await table([[{ text, options }]], { ...TABLE_OPTS, colW: [9] })).rows[0].cells[0].paragraphs.map(p => p.runs.map(r => r.text));
  assert.deepEqual(await paras([{ text: 'a', options: { align: 'left' } }, { text: 'b', options: { bold: true } }]),
    [['a', 'b']]);
  assert.deepEqual(await paras([{ text: 'a', options: { align: 'center' } }, { text: 'b', options: { bold: true } }],
    { align: 'center' }), [['a'], ['b']]);
  assert.deepEqual(await paras([{ text: 'a' }, { text: 'b' }], { align: 'center' }), [['a', 'b']]);
});

// src/gen-objects.ts:782, gen-xml.ts:1202: a falsy 0 in an object cell or run is empty; a plain 0 cell stays "0".
test('table numeric zero text is empty except for a plain cell (M2)', async () => {
  const cell = async c => (await table([[c]], { ...TABLE_OPTS, colW: [9] })).rows[0].cells[0];
  assert.equal((await cell(0)).paragraphs[0].runs[0].text, '0');
  assert.deepEqual((await cell({ text: 0 })).paragraphs.flatMap(p => p.runs), []);
  assert.deepEqual((await cell({ text: [{ text: 0 }, { text: 'x' }] })).paragraphs.flatMap(p => p.runs.map(r => r.text)), ['x']);
});

test('table valign accepts the aliases upstream maps (m3)', async () => {
  for (const [valign, anchor] of [['C', 'ctr'], ['M', 'ctr'], ['t', 't'], ['b', 'b'], ['ctr', 'ctr']]) {
    assert.equal((await table([[{ text: 'x', options: { valign } }]], { ...TABLE_OPTS, colW: [9] })).rows[0].cells[0].anchor, anchor);
  }
});

test('table cell with internal newlines and a trailing newline still splits paragraphs', async () => {
  const cell = async text => (await table([[{ text }]], { ...TABLE_OPTS, colW: [9] })).rows[0].cells[0];
  const texts = c => c.paragraphs.map(p => p.runs.map(r => r.text));
  assert.deepEqual(texts(await cell('A\nB\n')), [['A'], ['B']]);
  assert.deepEqual(texts(await cell('A\r\nB\r\n')), [['A'], ['B']]);
  assert.deepEqual(texts(await cell([{ text: 'A\nB\n' }])), [['A'], ['B']]);
  assert.deepEqual(texts(await cell([{ text: 'A\nB\n' }, { text: 'C' }])), [['A'], ['B'], ['C']]);
});

// src/gen-xml.ts:109,180,195; src/gen-objects.ts:806-813,826-828
test('heading table frame and grid on LAYOUT_WIDE', async () => {
  const bottom = { w: 12700, solid: { rgb: 'CFCFCF' } };
  const margins = [38100, 38100, 38100, 38100];
  const borders = { left: null, top: null, right: null, bottom };
  assert.deepEqual(await table(headingRows()), {
    kind: 'table',
    rect: { x: 457200, y: 118872, cx: 9144000, cy: 914400 },
    grid: [8229600, 3044952], rowHeights: [0],
    rows: [{ cells: [
      { paragraphs: [{ bullet: { none: true }, marL: 0, indent: 0, endPara: { lang: 'en-US', sz: 1200 }, runs: [{ text: 'Demo', sz: 1200, color: { rgb: '9F9F9F' } }] }], margins, borders },
      { paragraphs: [{ align: 'r', bullet: { none: true }, marL: 0, indent: 0, endPara: { lang: 'en-US', sz: 1200 }, runs: [{ text: 'PptxGenJS', sz: 1200, color: { rgb: '9F9F9F' } }] }], margins, borders },
    ] }],
  });
});

// src/gen-objects.ts:826-828,906-909; src/gen-utils.ts:19-41
test('table coordinates use the 100 rule then the 20 test', async () => {
  assert.equal((await table(headingRows(), { ...TABLE_OPTS, x: 50 })).rect.x, 45720000);
  assert.equal((await table(headingRows(), { ...TABLE_OPTS, x: 150 })).rect.x, 150);
  assert.equal((await table(headingRows(), { ...TABLE_OPTS, x: 0.00001 })).rect.x, 8229600);
  assert.equal((await table(headingRows(), { ...TABLE_OPTS, y: '50%' })).rect.y, 3429000);
  const omitted = await table(headingRows(), { colW: [9, 3.33] });
  assert.deepEqual([omitted.rect.x, omitted.rect.y], [457200, 457200]);
  assert.equal((await table(headingRows(), { ...TABLE_OPTS, x: 0 })).rect.x, 0);
});

// src/gen-xml.ts:136-137 parses the stored coordinate once more at write time:
// a stored value below 100 is inches again (PptxGenJS 4.0.1: x 0.00003 writes
// 24688800), and a result outside the coordinate range is refused.
test('table coordinates get the write-time smart parse', async () => {
  assert.equal((await table(headingRows(), { ...TABLE_OPTS, x: 0.00003 })).rect.x, 24688800);
  assert.equal((await table(headingRows(), { ...TABLE_OPTS, y: 0.00003 })).rect.y, 24688800);
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  const before = await plan();
  for (const key of ['x', 'y']) {
    assert.throws(() => slide.addTable(headingRows(), { ...TABLE_OPTS, [key]: -1 }),
      refusal('INVALID_VALUE', 'slide.addTable', key));
  }
  assert.deepEqual(await plan(), before);
});

// src/slide.ts:231; src/gen-objects.ts:826-828
test('table percentages use the captured layout', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  pres.layout = 'LAYOUT_WIDE';
  slide.addTable(headingRows(), { x: '50%', y: '50%', colW: [9, 3.33] });
  const object = (await plan()).slides[0].objects[0];
  assert.deepEqual([object.rect.x, object.rect.y, object.rect.cx], [4572000, 2571750, 6858000]);
});

// src/gen-utils.ts:74-80; src/gen-objects.ts:891-898; src/gen-xml.ts:195,203-210
test('colW follows inch2Emu with one-item expansion', async () => {
  assert.deepEqual((await table(headingRows(), { ...TABLE_OPTS, colW: [100, 0.5] })).grid, [91440000, 457200]);
  assert.deepEqual((await table(headingRows(), { ...TABLE_OPTS, colW: [150, 200] })).grid, [150, 200]);
  // src/gen-objects.ts:891-894: opt.w = floor(colW[0] * n), then the omitted-colW
  // path (frame from the smart-parsed width, grid = round(w / n)). Values are
  // from PptxGenJS 4.0.1 on LAYOUT_WIDE with two cells.
  const one = await table(headingRows(), { ...TABLE_OPTS, colW: [9] });
  assert.equal(one.rect.cx, 16459200);
  assert.deepEqual(one.grid, [8229600, 8229600]);
  const upstream = await table(headingRows(), { ...TABLE_OPTS, colW: [3.33] });
  assert.equal(upstream.rect.cx, 5486400);
  assert.deepEqual(upstream.grid, [2743200, 2743200]);
  const wide = await table(headingRows(), { ...TABLE_OPTS, colW: [30] });
  assert.equal(wide.rect.cx, 54864000);
  assert.deepEqual(wide.grid, [30, 30]);
  const emu = await table(headingRows(), { ...TABLE_OPTS, colW: [150] });
  assert.equal(emu.rect.cx, 300);
  assert.deepEqual(emu.grid, [150, 150]);
  const single = await table([[headingRows()[0][0]]], { ...TABLE_OPTS, colW: [9] });
  assert.equal(single.rect.cx, 9144000);
  assert.deepEqual(single.grid, [8229600]);
});

// src/gen-objects.ts:810; src/core-enums.ts:17
test('border pt strings become 1 pt and numbers stay', async () => {
  const borders = async border => (await table([[{
    text: 'x', options: { border: [border, null, null, null] },
  }]], { ...TABLE_OPTS, colW: [9] })).rows[0].cells[0].borders.top;
  assert.deepEqual(await borders({ pt: '1', color: 'CFCFCF' }), { w: 12700, solid: { rgb: 'CFCFCF' } });
  assert.deepEqual(await borders({ pt: 2, color: 'CFCFCF' }), { w: 25400, solid: { rgb: 'CFCFCF' } });
  assert.deepEqual(await borders({ pt: true, color: 'CFCFCF' }), { w: 12700, solid: { rgb: 'CFCFCF' } });
  assert.deepEqual(await borders({ color: 'CFCFCF' }), { w: 12700, solid: { rgb: 'CFCFCF' } });
  assert.deepEqual(await borders({ pt: 1 }), { w: 12700, solid: { rgb: '666666' } });
  assert.deepEqual(await borders({}), { w: 12700, solid: { rgb: '666666' } });
});

// Upstream keeps each cell's edges independent (src/gen-xml.ts:344-362),
// but ooxml-pptx set_border couples both sides (ADR-0013 §3), so differing
// shared edges are refused per §5 fail-closed; equal sides are accepted.
test('shared vertical edges must match', async () => {
  const { pres, plan } = fixture();
  pres.layout = 'LAYOUT_WIDE';
  const slide = pres.addSlide().addTable(headingRows(), TABLE_OPTS);
  const before = await plan();
  const rows = (right, left) => [[
    { text: 'a', options: { border: [null, right, null, null] } },
    { text: 'b', options: { border: [null, null, null, left] } },
  ]];
  const line = { w: 12700, solid: { rgb: 'FF0000' } };
  const equal = await table(rows({ pt: 1, color: 'FF0000' }, { pt: 1, color: 'FF0000' }));
  assert.deepEqual(equal.rows[0].cells[0].borders.right, line);
  assert.deepEqual(equal.rows[0].cells[1].borders.left, line);
  const red = { pt: 1, color: 'FF0000' };
  const green = { pt: 2, color: '00FF00' };
  // src/gen-objects.ts:810 substitutes 1 pt before comparing the sides.
  const normalized = await table(rows(red, { ...red, pt: '2' }));
  assert.deepEqual(normalized.rows[0].cells[1].borders.left, line);
  for (const other of [{ ...red, pt: 2 }, { ...red, color: '00FF00' }]) {
    assert.throws(() => slide.addTable(rows(red, other), TABLE_OPTS),
      refusal('INVALID_VALUE', 'slide.addTable', 'rows[0][1].options.border[3]'));
  }
  assert.throws(() => slide.addTable(rows(red, green), TABLE_OPTS),
    refusal('INVALID_VALUE', 'slide.addTable', 'rows[0][1].options.border[3]'));
  assert.throws(() => slide.addTable(rows(red, null), TABLE_OPTS),
    refusal('INVALID_VALUE', 'slide.addTable', 'rows[0][1].options.border[3]'));
  assert.throws(() => slide.addTable(rows(null, green), TABLE_OPTS),
    refusal('INVALID_VALUE', 'slide.addTable', 'rows[0][1].options.border[3]'));
  assert.deepEqual(await plan(), before);
});

// src/gen-xml.ts:320-329; src/core-enums.ts:19
test('cell margins default and switch at 1', async () => {
  const margins = async options => (await table([[{
    text: 'x', options,
  }]], { ...TABLE_OPTS, colW: [9] })).rows[0].cells[0].margins;
  assert.deepEqual(await margins({ margin: [0, 1, 0.5, 2] }), [1828800, 0, 914400, 457200]);
  assert.deepEqual(await margins({ margin: [1, 0.5, 1, 2] }), [25400, 12700, 6350, 12700]);
  assert.deepEqual(await margins({}), [91440, 45720, 91440, 45720]);
  assert.deepEqual(await margins({ margin: 3 }), [38100, 38100, 38100, 38100]);
  assert.deepEqual(await margins({ margin: 1 }), [12700, 12700, 12700, 12700]);
  assert.deepEqual(await margins({ margin: 0.5 }), [457200, 457200, 457200, 457200]);
  assert.deepEqual(await margins({ margin: 0 }), [0, 0, 0, 0]);
});

// src/gen-xml.ts:846-857,965-998; src/gen-objects.ts:829-834
test('cell text defaults and alignment', async () => {
  const cell = async options => (await table([[{
    text: 'a\nb', options,
  }]], { ...TABLE_OPTS, colW: [9] })).rows[0].cells[0];
  assert.deepEqual((await cell({})).paragraphs, [
    { bullet: { none: true }, marL: 0, indent: 0, endPara: { lang: 'en-US', sz: 1200 }, runs: [{ text: 'a', sz: 1200, color: { rgb: '000000' } }] },
    { bullet: { none: true }, marL: 0, indent: 0, endPara: { lang: 'en-US', sz: 1200 }, runs: [{ text: 'b', sz: 1200, color: { rgb: '000000' } }] },
  ]);
  assert.deepEqual((await cell({ color: 'tx1', align: 'center' })).paragraphs[0].align, 'ctr');
  assert.deepEqual((await cell({ align: 'left' })).paragraphs[0].align, 'l');
  // src/gen-xml.ts:1311-1319: the cell's size and face close each paragraph.
  assert.deepEqual((await cell({ fontFace: 'Arial', fontSize: 9 })).paragraphs[1].endPara, { lang: 'en-US', sz: 900, font: 'Arial' });
  const empty = await table([[{
    text: '', options: {},
  }]], { ...TABLE_OPTS, colW: [9] });
  assert.deepEqual(empty.rows[0].cells[0].paragraphs, [{ bullet: { none: true }, marL: 0, indent: 0, endPara: { lang: 'en-US', sz: 1200 }, runs: [] }]);
});

// A lone CR splits paragraphs like LF, so no recorded run keeps a line
// break that Rust validate_paragraphs would refuse only at write time.
test('lone CR in cell text splits paragraphs', async () => {
  const cell = async text => (await table([[{
    text, options: {},
  }]], { ...TABLE_OPTS, colW: [9] })).rows[0].cells[0];
  assert.deepEqual((await cell('a\rb')).paragraphs, [
    { bullet: { none: true }, marL: 0, indent: 0, endPara: { lang: 'en-US', sz: 1200 }, runs: [{ text: 'a', sz: 1200, color: { rgb: '000000' } }] },
    { bullet: { none: true }, marL: 0, indent: 0, endPara: { lang: 'en-US', sz: 1200 }, runs: [{ text: 'b', sz: 1200, color: { rgb: '000000' } }] },
  ]);
  assert.deepEqual((await cell('a\r\nb')).paragraphs.map(p => p.runs.map(r => r.text)), [['a'], ['b']]);
  assert.deepEqual((await cell('a\r')).paragraphs.map(p => p.runs.length), [1, 0]);
  assert.deepEqual((await cell('a\r\r\nb')).paragraphs.map(p => p.runs.map(r => r.text)), [['a'], ['b']]);
});

// src/gen-objects.ts:731-910; invalid tables are never recorded.
test('malformed and unsupported tables are refused atomically', async () => {
  const { pres, plan } = fixture();
  pres.layout = 'LAYOUT_WIDE';
  const slide = pres.addSlide().addTable(headingRows(), TABLE_OPTS);
  const before = await plan();
  const unsupportedApi = (rows, option) =>
    assert.throws(() => slide.addTable(rows, TABLE_OPTS), refusal('UNSUPPORTED_API', 'slide.addTable', option));
  unsupportedApi({}, undefined);
  unsupportedApi('rows', undefined);
  unsupportedApi(['a'], 'rows[0]');
  unsupportedApi([headingRows()[0], 'b'], 'rows[1]');
  assert.equal((await table([headingRows()[0], headingRows()[0]])).rows.length, 2);
  assert.equal((await table([['a', 'b']])).rows[0].cells[1].paragraphs[0].runs[0].text, 'b');
  for (const [item, expected] of [[42, '42'], [{ text: [{ text: 'a' }] }, 'a'], [{ text: 5 }, '5']]) {
    assert.equal((await table([[item]], {})).rows[0].cells[0].paragraphs[0].runs[0].text, expected);
  }
  const invalid = (rows, opts, option) =>
    assert.throws(() => slide.addTable(rows, opts), refusal('INVALID_VALUE', 'slide.addTable', option));
  invalid([], TABLE_OPTS, 'rows');
  invalid([[]], TABLE_OPTS, 'rows[0]');
  invalid([[null]], TABLE_OPTS, 'rows[0][0]');
  invalid([[{ text: null }]], TABLE_OPTS, 'rows[0][0].text');
  invalid([[{ text: 'x' }]], { ...TABLE_OPTS, colW: [9, 9, 9] }, 'colW');
  invalid([[{ text: 'x' }]], { ...TABLE_OPTS, colW: undefined }, 'colW');
  invalid(headingRows(), { ...TABLE_OPTS, colW: [9, null] }, 'colW[1]');
  // Sparse holes read as undefined at every index and are refused at the
  // call, not recorded as nulls that fail at write time.
  invalid([Array(1)], TABLE_OPTS, 'rows[0][0]');
  const holed = [Array(2)];
  holed[0][0] = headingRows()[0][0];
  invalid(holed, TABLE_OPTS, 'rows[0][1]');
  invalid([[{ text: 'x' }]], { ...TABLE_OPTS, colW: Array(1) }, 'colW[0]');
  invalid(headingRows(), { ...TABLE_OPTS, colW: Array(2) }, 'colW[0]');
  const unsupported = (rows, opts, option) =>
    assert.throws(() => slide.addTable(rows, opts), refusal('UNSUPPORTED_OPTION', 'slide.addTable', option));
  for (const key of ['autoPage', 'objectName', 'unknown']) {
    unsupported(headingRows(), { ...TABLE_OPTS, [key]: 1 }, key);
  }
  const cell = options => [[{ text: 'x', options }]];
  for (const key of ['colspan', 'rowspan', 'fontSize', 'fontFace', 'valign', 'bold']) {
    invalid(cell({ [key]: -1 }), {}, 'rows[0][0].options.' + key);
  }
  invalid(cell({ fill: { color: 'ABCDEF', transparency: 101 } }), {}, 'rows[0][0].options.fill.transparency');
  unsupported(cell({ bogus: 1 }), {}, 'rows[0][0].options.bogus');
  invalid(cell({ margin: [1, 1] }), {}, 'rows[0][0].options.margin');
  invalid(cell({ margin: [1, 1, 1, 1, 1] }), {}, "rows[0][0].options.margin");
  invalid(cell({ align: 'bogus' }), {}, 'rows[0][0].options.align');
  unsupported(cell({ border: null }), undefined, 'rows[0][0].options.border');
  unsupported(cell({ border: { pt: 1, color: '000000', dash: true } }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border[0].dash');
  unsupported(cell({ border: [null, null] }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border');
  unsupported(cell({ border: [{ type: 'dash' }, null, null, null] }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border[0].type');
  unsupported(cell({ border: ['x', null, null, null] }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border[0]');
  unsupported(cell({ border: [false, null, null, null] }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border[0]');
  unsupported(headingRows(), { ...TABLE_OPTS, colW: '9' }, 'colW');
  unsupported(headingRows(), { ...TABLE_OPTS, colW: [9, '3'] }, 'colW[1]');
  invalid(cell({ align: 'middle' }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.align');
  invalid(cell({ color: 'red' }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.color');
  invalid(cell({ margin: -1 }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.margin');
  invalid(cell({ border: [null, null, null, { pt: -1, color: '000000' }] }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border[3].pt');
  invalid(cell({ border: [null, null, null, { pt: 1, color: 'red' }] }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border[3].color');
  invalid(headingRows(), { ...TABLE_OPTS, x: 'wide' }, 'x');
  assert.deepEqual(await plan(), before);
});

// src/gen-utils.ts:137-157
test('strip leading hash before matching scheme colors', async () => {
  const obj = await text({ color: '#tx1', fill: { color: '#bg2' }, line: { color: '#accent6', width: 1 } });
  assert.deepEqual(obj.paragraphs[0].runs[0].color, { scheme: 'tx1' });
  assert.deepEqual(obj.fill.solid, { scheme: 'bg2' });
  assert.deepEqual(obj.line.solid, { scheme: 'accent6' });
});

// src/gen-objects.ts:859,903,909 and src/gen-xml.ts:203-210
test('omitting colW divides the inch-floored default width across cells', async () => {
  const { pres: defined, plan: definedPlan } = fixture();
  defined.defineLayout({ name: 'W', width: 13.333, height: 7.5 });
  defined.layout = 'W';
  defined.addSlide().addTable(headingRows());
  const wide = (await definedPlan()).slides[0].objects[0];
  assert.equal(wide.rect.cx, 10972800);
  assert.deepEqual(wide.grid, [5486400, 5486400]);
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  pres.layout = 'LAYOUT_WIDE';
  slide.addTable(headingRows());
  const captured = (await plan()).slides[0].objects[0];
  assert.equal(captured.rect.cx, 8229600);
  assert.deepEqual(captured.grid, [4114800, 4114800]);
});

// #990: src/pptxgen.ts:119-128,315-325 give a layout assigned by name no _sizeW, so
// src/gen-objects.ts:903 stores NaN: src/gen-utils.ts:41 writes a 0 EMU frame and
// src/gen-xml.ts:203-207 914,400 EMU per column. defineLayout (:731) and the default (:336) have _sizeW.
test('omitting w and colW on a named layout writes a zero frame over one-inch columns', async () => {
  for (const name of ['LAYOUT_16x9', 'LAYOUT_16x10', 'LAYOUT_4x3', 'LAYOUT_WIDE']) {
    const named = await table(headingRows(), {}, name);
    assert.equal(named.rect.cx, 0, name);
    assert.deepEqual(named.grid, [914400, 914400], name);
  }
  // A defineLayout that reuses a built-in name replaces it and carries _sizeW.
  const { pres, plan } = fixture();
  pres.defineLayout({ name: 'LAYOUT_WIDE', width: 13.333, height: 7.5 });
  pres.layout = 'LAYOUT_WIDE';
  pres.addSlide().addTable(headingRows());
  assert.equal((await plan()).slides[0].objects[0].rect.cx, 10972800);
  // An explicit w is unaffected.
  assert.equal((await table(headingRows(), { w: 4 })).rect.cx, 3657600);
});

// src/gen-tables.ts:275,293 size autoPage columns from x and the margins on a
// named layout; not implemented, so refused with nothing recorded.
test('autoPage without w or colW on a named layout is refused before recording', async () => {
  const { pres, plan } = fixture();
  pres.layout = 'LAYOUT_WIDE';
  const slide = pres.addSlide();
  const before = await plan();
  assert.throws(() => slide.addTable(headingRows(), { autoPage: true }),
    { constructor: PptxGenJSCompatError, code: 'UNSUPPORTED_OPTION', option: 'autoPage' });
  assert.deepEqual(await plan(), before);
  slide.addTable(headingRows(), { autoPage: true, w: 4 });
  assert.equal((await plan()).slides[0].objects.length, 1);
});

test('addTable respects the add_table limit of 1000 columns before recording', async () => {
  const { pres, plan } = fixture();
  const cells = Array(1000).fill({ text: 'cell' });
  const slide = pres.addSlide().addTable([cells]);
  const before = await plan();
  assert.equal(before.slides[0].objects[0].grid.length, 1000);
  assert.throws(() => slide.addTable([[...cells, { text: 'extra' }]]),
    refusal('INVALID_VALUE', 'slide.addTable', 'rows[0]'));
  assert.deepEqual(await plan(), before);
});

// src/gen-objects.ts:891-894,906: floor(0.25 * 2) is 0, so the frame is empty.
test('a one-item colW that floors to a zero frame is refused before recording', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  const before = await plan();
  assert.throws(() => slide.addTable(headingRows(), { colW: [0.25] }),
    refusal('INVALID_VALUE', 'slide.addTable', 'w'));
  assert.deepEqual(await plan(), before);
});

test('addTable rejects a zero default frame before recording (src/gen-objects.ts:903)', async () => {
  const { pres, plan } = fixture();
  pres.defineLayout({ name: 'narrow', width: 1, height: 3 });
  pres.layout = 'narrow';
  const slide = pres.addSlide().addTable(headingRows(), { colW: [0.25, 0.25] });
  const before = await plan();
  assert.equal(before.slides[0].objects[0].rect.cx, 685800);
  assert.throws(() => slide.addTable(headingRows()),
    refusal('INVALID_VALUE', 'slide.addTable', 'w'));
  assert.deepEqual(await plan(), before);
});

// src/slide.ts:108-112; src/gen-utils.ts:188-214; src/gen-xml.ts:89-97
test('slide background plan', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  assert.equal(slide.background, null);
  slide.background = { color: '#aabbcc', transparency: 25 };
  assert.deepEqual(slide.background, { color: '#aabbcc', transparency: 25 });
  pres.addSlide().background = { color: 'accent1' };
  assert.deepEqual((await plan()).slides.map(s => s.background), [
    { solid: { rgb: 'AABBCC', alpha: 75000 } },
    { solid: { scheme: 'accent1' } },
  ]);
});

// M1 unit B. src/slide.ts:86-92 (the bkgd setter), src/gen-xml.ts:92-93 (the
// solid background it fills in), src/gen-utils.ts:136-159 (hex or scheme).
test('slide.bkgd fills in a solid background', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  assert.equal(slide.bkgd, undefined);
  slide.bkgd = '030303';
  assert.equal(slide.bkgd, '030303');
  assert.deepEqual(slide.background, { color: '030303' });
  const second = pres.addSlide();
  second.bkgd = 'accent2';
  // A cleared background takes a new bkgd again (`!this._background`, :88-89).
  second.background = null;
  second.bkgd = '#a1b2c3';
  assert.deepEqual((await plan()).slides.map(s => s.background), [
    { solid: { rgb: '030303' } },
    { solid: { rgb: 'A1B2C3' } },
  ]);
});

// src/slide.ts:86-92; src/gen-objects.ts:1144-1153; src/gen-xml.ts:90-93. Upstream
// drops a bkgd over a background colour, replaces a later background colour with
// the bkgd string, and writes nothing for the object form; each is refused (§5).
test('slide.bkgd refusals record nothing', async () => {
  const { pres, plan } = fixture();
  const set = pres.addSlide();
  set.background = { color: 'FF0000' };
  const bare = pres.addSlide();
  const before = await plan();
  assert.throws(() => { set.bkgd = '00FF00'; }, refusal('INVALID_VALUE', 'slide.bkgd'));
  for (const value of [{ path: 'a.png' }, 'red', '', 3]) {
    assert.throws(() => { bare.bkgd = value; }, refusal('INVALID_VALUE', 'slide.bkgd'));
  }
  assert.equal(bare.bkgd, undefined);
  assert.equal(set.bkgd, undefined);
  assert.deepEqual(await plan(), before);
  bare.bkgd = '00FF00';
  const withBkgd = await plan();
  assert.throws(() => { bare.background = { color: '0000FF' }; }, refusal('INVALID_VALUE', 'slide.background', 'color'));
  assert.deepEqual(bare.background, { color: '00FF00' });
  // A different string over it is dropped upstream: refused.
  assert.throws(() => { bare.bkgd = '0000FF'; }, refusal('INVALID_VALUE', 'slide.bkgd'));
  assert.deepEqual(await plan(), withBkgd);
});

// Review m1 (PR #970): src/slide.ts:86-92. Assignments that lose nothing upstream are
// accepted: the string in effect again, and null (clears `_bkgd`, writes nothing).
test('slide.bkgd accepts null and the same string again', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  slide.bkgd = null;
  assert.equal(slide.bkgd, null);
  assert.equal(slide.background, null);
  slide.bkgd = '030303';
  slide.bkgd = '030303';
  assert.deepEqual((await plan()).slides[0].background, { solid: { rgb: '030303' } });
  // After null the background stays, and a later background colour is no longer replaced (:1144).
  slide.bkgd = null;
  assert.equal(slide.bkgd, null);
  slide.background = { color: 'FF0000' };
  assert.deepEqual((await plan()).slides[0].background, { solid: { rgb: 'FF0000' } });
  // Set over a background it did not write: still refused.
  assert.throws(() => { slide.bkgd = 'FF0000'; }, refusal('INVALID_VALUE', 'slide.bkgd'));
});

// src/gen-objects.ts:1013: run, then shape, then slide colour, then black, read
// when addText is called; placeholders and tables do not use it (:834).
test('slide.color is the default text colour of later addText calls', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  slide.addText('before');
  slide.color = '9f9f9f';
  assert.equal(slide.color, '9f9f9f');
  slide.addText([{ text: 'a' }, { text: 'b', options: { color: 'FF0000' } }]);
  slide.addText('shape', { color: 'FFFFFF', transparency: 50 });
  slide.addText('alpha', { transparency: 50 });
  slide.addTable([[{ text: 'cell' }]], { x: 1, y: 1, w: 1 });
  slide.color = null;
  slide.addText('after');
  const colors = (await plan()).slides[0].objects.map(o => o.paragraphs?.[0]?.runs.map(r => r.color)
    ?? o.rows[0].cells[0].paragraphs[0].runs.map(r => r.color));
  assert.deepEqual(colors, [
    [{ rgb: '000000' }],
    [{ rgb: '9F9F9F' }, { rgb: 'FF0000' }],
    [{ rgb: 'FFFFFF', alpha: 50000 }],
    [{ rgb: '9F9F9F', alpha: 50000 }],
    [{ rgb: '000000' }],
    [{ rgb: '000000' }],
  ]);
  for (const value of ['red', '', 7, { color: 'FFFFFF' }]) {
    assert.throws(() => { slide.color = value; }, refusal('INVALID_VALUE', 'slide.color'));
  }
  assert.equal(slide.color, null);
});

// Review M1 (PR #970): src/slide.ts:242 passes a string's options (with `placeholder`)
// as its run options, so src/gen-objects.ts:1012-1014 sets no colour and the layout's
// applies; array runs have no `placeholder` and take the slide colour.
test('slide.color and placeholder text', async () => {
  const { pres, plan } = fixture();
  pres.defineSlideMaster({ title: 'P', objects: [{ placeholder: { options: { name: 'body', type: 'body' } } }] });
  const runColors = async make => {
    const slide = pres.addSlide({ masterName: 'P' });
    slide.color = '00FF00';
    make(slide);
    return (await plan()).slides.at(-1).objects.at(-1).paragraphs.flatMap(p => p.runs.map(r => r.color));
  };
  assert.deepEqual(await runColors(s => s.addText('ph', { placeholder: 'body' })), [undefined]);
  assert.deepEqual(await runColors(s => s.addText(5, { placeholder: 'body' })), [undefined]);
  assert.deepEqual(await runColors(s => s.addText([{ text: 'a' }, { text: 'b', options: { color: 'FF0000' } }], { placeholder: 'body' })),
    [{ rgb: '00FF00' }, { rgb: 'FF0000' }]);
});

// src/gen-xml.ts:422 (txBox="1"); src/core-interfaces.ts:1035 (boolean, addText only).
test('addText isTextBox marks a text box', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  slide.addText('box', { isTextBox: true, shape: 'roundRect' });
  slide.addText('shape', { isTextBox: false });
  const before = await plan();
  assert.deepEqual(before.slides[0].objects.map(o => [o.textBox, o.geometry.preset]), [[true, 'roundRect'], [false, 'rect']]);
  for (const value of [1, 'true', null]) {
    assert.throws(() => slide.addText('bad', { isTextBox: value }), refusal('INVALID_VALUE', 'slide.addText', 'isTextBox'));
  }
  assert.throws(() => slide.addShape('rect', { isTextBox: true }), refusal('UNSUPPORTED_OPTION', 'slide.addShape', 'isTextBox'));
  assert.deepEqual(await plan(), before);
});

// src/core-interfaces.ts:94-115 (BorderProps), :979-1100 (no `border` in
// TextPropsOptions); src/gen-xml.ts reads `border` only for table cells (:345-362).
test('addText border is validated and, as upstream, not written', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  slide.addText('code', { x: 1, fill: { color: 'F1F1F1' } });
  const plain = structuredClone(await plan());
  slide.addText('code', { x: 1, fill: { color: 'F1F1F1' }, border: { pt: '1', color: 'CFCFCF', type: 'dash' } });
  const objects = (await plan()).slides[0].objects;
  assert.deepEqual({ ...objects[1], name: 'Text 0' }, plain.slides[0].objects[0]);
  const before = await plan();
  for (const [border, option] of [
    [{ type: 'dotted' }, 'border.type'], [{ color: 'red' }, 'border.color'], [{ pt: -1 }, 'border.pt'],
    [{ pt: 'x' }, 'border.pt'], [{ pt: '' }, 'border.pt'], [[{ pt: 1 }], 'border'], ['solid', 'border'], [null, 'border'],
  ]) {
    assert.throws(() => slide.addText('bad', { border }), refusal('INVALID_VALUE', 'slide.addText', option));
  }
  assert.throws(() => slide.addText('bad', { border: { width: 1 } }), refusal('UNSUPPORTED_OPTION', 'slide.addText', 'border.width'));
  assert.deepEqual(await plan(), before);
});

// src/pptxgen.ts:309-312, src/core-enums.ts:329-515
test('pres.shapes mirrors SHAPE_TYPE', async () => {
  const { pres, plan } = fixture();
  assert.equal(Object.keys(pres.shapes).length, 184);
  assert.ok(Object.isFrozen(pres.shapes));
  assert.equal(pres.shapes.RECTANGLE, 'rect');
  assert.equal(pres.shapes.TEAR, 'teardrop');
  assert.equal(pres.shapes.LINE_CALLOUT_4_ACCENT_BAR, 'accentCallout3=4');
  const slide = pres.addSlide().addShape(pres.shapes.OVAL);
  const before = await plan();
  assert.equal(before.slides[0].objects[0].geometry.preset, 'ellipse');
  // Upstream writes these values verbatim, which is not a valid preset.
  assert.throws(() => slide.addShape(pres.shapes.LINE_CALLOUT_4), refusal('INVALID_VALUE', 'slide.addShape', 'shape'));
  assert.throws(() => slide.addShape(pres.shapes.FOLDED_CORNER), refusal('UNSUPPORTED_OPTION', 'slide.addShape', 'shape'));
  assert.deepEqual(await plan(), before);
});

// src/slide.ts:108-112; src/gen-objects.ts:1142-1176
test('slide background refusals record nothing', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  slide.background = { color: 'FF0000' };
  const before = await plan();
  for (const key of ['type', 'alpha', 'fill', 'src']) {
    assert.throws(() => { slide.background = { color: 'FF0000', [key]: 'x' }; },
      refusal('UNSUPPORTED_OPTION', 'slide.background', key));
  }
  for (const value of ['FF0000', 42, []]) {
    assert.throws(() => { slide.background = value; },
      refusal('INVALID_VALUE', 'slide.background', 'options'));
  }
  assert.throws(() => { slide.background = { transparency: 10 }; },
    refusal('INVALID_VALUE', 'slide.background', 'color'));
  assert.throws(() => { slide.background = { color: 'red' }; },
    refusal('INVALID_VALUE', 'slide.background', 'color'));
  assert.throws(() => { slide.background = { color: 'FF0000', transparency: 101 }; },
    refusal('INVALID_VALUE', 'slide.background', 'transparency'));
  assert.deepEqual(slide.background, { color: 'FF0000' });
  assert.deepEqual(await plan(), before);
});

// src/gen-xml.ts:698-749
test('slide number defaults', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  assert.equal(slide.slideNumber, null);
  slide.slideNumber = {};
  assert.deepEqual(slide.slideNumber, {});
  assert.deepEqual((await plan()).slides[0].slideNumber, {
    rect: { x: 0, y: 0, cx: 800000, cy: 300000 }, align: 'l', body: {}, run: { b: false },
  });
});

// src/gen-xml.ts:746 writes b="0" when bold is falsy or missing.
test('slide number preserves explicit non-bold', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().slideNumber = { bold: false };
  pres.addSlide().slideNumber = {};
  assert.deepEqual((await plan()).slides.map(s => s.slideNumber.run), [
    { b: false },
    { b: false },
  ]);
});

// src/gen-xml.ts:710-747
test('slide number options resolve like upstream', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().slideNumber = {
    x: 1, y: '50%', w: '50%', h: 2, align: 'center', bold: true,
    color: 'tx1', fontFace: 'Arial', fontSize: 14, margin: 1, valign: 'bottom',
  };
  assert.deepEqual((await plan()).slides[0].slideNumber, {
    rect: { x: 914400, y: 2571750, cx: 4572000, cy: 1828800 },
    align: 'ctr', body: { anchor: 'b', insets: [12700, 12700, 12700, 12700] },
    run: { sz: 1400, b: true, color: { scheme: 'tx1' }, font: 'Arial' },
  });
});

// src/gen-xml.ts:710-711,718-728
test('slide number zero sizes and TRBL margin order', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().slideNumber = { w: 0, h: 0, margin: [1, 2, 3, 4] };
  const sn = (await plan()).slides[0].slideNumber;
  assert.deepEqual(sn.rect, { x: 0, y: 0, cx: 800000, cy: 300000 });
  assert.deepEqual(sn.body.insets, [50800, 12700, 25400, 38100]);
  const { pres: pres2, plan: plan2 } = fixture();
  pres2.addSlide().slideNumber = { margin: [1] };
  assert.deepEqual((await plan2()).slides[0].slideNumber.body.insets, [0, 12700, 0, 0]);
});

// src/slide.ts:108-112,146-150: assigning null clears the setting.
test('null clears slide background and slide number', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  slide.background = { color: 'FF0000' };
  slide.slideNumber = { x: 1 };
  slide.background = null;
  slide.slideNumber = null;
  assert.equal(slide.background, null);
  assert.equal(slide.slideNumber, null);
  const [{ background, slideNumber }] = (await plan()).slides;
  assert.deepEqual([background, slideNumber], [null, null]);
});

// src/gen-xml.ts:710-711,734: empty strings are falsy upstream, so unset.
test('slide number empty w, h and fontFace behave as missing', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().slideNumber = { w: '', h: '', fontFace: '' };
  pres.addSlide().slideNumber = { fontFace: '', color: 'FF0000' };
  const [a, b] = (await plan()).slides.map(s => s.slideNumber);
  assert.deepEqual(a.rect, { x: 0, y: 0, cx: 800000, cy: 300000 });
  assert.deepEqual(a.run, { b: false });
  assert.deepEqual(b.run, { sz: 1200, b: false, color: { rgb: 'FF0000' } });
});

// src/gen-xml.ts:734-735
test('slide number zero font size behaves as missing', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().slideNumber = { fontSize: 0, color: 'FF0000' };
  pres.addSlide().slideNumber = { fontSize: 0 };
  assert.deepEqual((await plan()).slides.map(s => s.slideNumber.run), [
    { sz: 1200, b: false, color: { rgb: 'FF0000' } },
    { b: false },
  ]);
});

// TextBaseProps options the sldNum output ignores (src/gen-xml.ts:698-749)
test('slide number refusals record nothing', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  slide.slideNumber = { x: 1 };
  const before = await plan();
  for (const key of ['italic', 'transparency', 'underline', 'highlight', 'lang', 'breakLine',
                     'bullet', 'softBreakBefore', 'tabStops', 'textDirection', 'strike']) {
    assert.throws(() => { slide.slideNumber = { [key]: 1 }; },
      refusal('UNSUPPORTED_OPTION', 'slide.slideNumber', key));
  }
  for (const [key, value] of [['align', 'justify'], ['align', 'constructor'], ['align', ['left']],
                              ['valign', 'top '], ['bold', 'yes'],
                              ['fontFace', 42], ['fontSize', -1], ['fontSize', 'big'],
                              ['color', 'red'], ['margin', -1], ['margin', [1, 2, 3, 4, 5]],
                              ['margin', 'x'], ['x', null]]) {
    assert.throws(() => { slide.slideNumber = { [key]: value }; },
      refusal('INVALID_VALUE', 'slide.slideNumber', key));
  }
  assert.throws(() => { slide.slideNumber = 'x'; },
    refusal('INVALID_VALUE', 'slide.slideNumber', 'options'));
  assert.deepEqual(slide.slideNumber, { x: 1 });
  assert.deepEqual(await plan(), before);
});

// src/pptxgen.ts:679; src/gen-xml.ts:710-711
test('slide number captures options and layout at assignment', async () => {
  const { pres, plan } = fixture();
  const margin = [1, 2, 3, 4];
  const input = { x: '50%', margin };
  const slide = pres.addSlide();
  pres.layout = 'LAYOUT_WIDE';
  slide.slideNumber = input;
  input.x = '10%';
  margin[0] = 9;
  const sn = (await plan()).slides[0].slideNumber;
  assert.equal(sn.rect.x, 4572000);
  assert.deepEqual(sn.body.insets, [50800, 12700, 25400, 38100]);
  assert.deepEqual(slide.slideNumber, { x: '50%', margin: [1, 2, 3, 4] });
});

// Upstream serializes the getter object itself at export (src/slide.ts:80-154),
// while this API normalizes at assignment; the getters return the assigned
// options deeply frozen so reads cannot diverge from the written deck.
test('slide background and slide number getters are deeply immutable', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  slide.background = { color: 'FF0000' };
  slide.slideNumber = { x: 1, margin: [1, 2, 3, 4] };
  const before = await plan();
  assert.ok(Object.isFrozen(slide.background));
  assert.ok(Object.isFrozen(slide.slideNumber));
  assert.ok(Object.isFrozen(slide.slideNumber.margin));
  assert.throws(() => { slide.background.color = '000000'; }, TypeError);
  assert.throws(() => { slide.slideNumber.color = '000000'; }, TypeError);
  assert.throws(() => { slide.slideNumber.margin[0] = 9; }, TypeError);
  assert.throws(() => { slide.slideNumber.margin.push(5); }, TypeError);
  assert.deepEqual(slide.background, { color: 'FF0000' });
  assert.deepEqual(slide.slideNumber, { x: 1, margin: [1, 2, 3, 4] });
  assert.deepEqual(await plan(), before);
});

async function shp(preset, opts) {
  const { pres, plan } = fixture();
  pres.addSlide().addShape(preset, opts);
  return (await plan()).slides[0].objects[0];
}

// src/gen-xml.ts:489-490; values 0.0-1.0 per core-interfaces.ts:681
test('rectRadius scales by the smaller side', async () => {
  assert.deepEqual((await shp('roundRect', { x: 0, y: 0, w: 1, h: 1, rectRadius: 1 })).geometry,
    { preset: 'roundRect', adj: [['adj', 100000]] });
  assert.deepEqual((await shp('roundRect', { x: 0, y: 0, w: 3, h: 1.5, rectRadius: 1 })).geometry,
    { preset: 'roundRect', adj: [['adj', 66667]] });
  assert.deepEqual((await shp('roundRect', { rectRadius: 0 })).geometry, { preset: 'roundRect' });
  assert.deepEqual((await text({ shape: 'roundRect', w: 2, h: 2, rectRadius: 0.5 })).geometry,
    { preset: 'roundRect', adj: [['adj', 25000]] });
});

// src/gen-xml.ts:489-490 writes the same guide for shapes and text.
test('rectRadius uses the adj guide on round1Rect for shapes and text', async () => {
  const options = { w: 2, h: 1, rectRadius: 0.1 };
  const expected = { preset: 'round1Rect', adj: [['adj', 10000]] };
  assert.deepEqual((await shp('round1Rect', options)).geometry, expected);
  assert.deepEqual((await text({ ...options, shape: 'round1Rect' })).geometry, expected);
});

for (const method of ['addShape', 'addText']) {
  test(method + ' rejects rectRadius adjustments outside i64 before recording', async () => {
    const { pres, plan } = fixture();
    const slide = pres.addSlide().addText('kept');
    const before = await plan();
    for (const rectRadius of [1e14, 2 ** 63 / 100000]) {
      const options = { w: 1, h: 1, rectRadius };
      assert.throws(() => method === 'addShape'
        ? slide.addShape('roundRect', options)
        : slide.addText('x', { ...options, shape: 'roundRect' }),
        refusal('INVALID_VALUE', 'slide.' + method, 'rectRadius'));
      assert.deepEqual(await plan(), before);
    }
  });
}

test('rectRadius is refused without an adj guide and for unusable values', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  const before = await plan();
  assert.throws(() => slide.addShape('rect', { rectRadius: 1 }),
    refusal('INVALID_VALUE', 'slide.addShape', 'rectRadius'));
  assert.throws(() => slide.addText('x', { shape: 'round2DiagRect', rectRadius: 0.1 }),
    refusal('INVALID_VALUE', 'slide.addText', 'rectRadius'));
  for (const rectRadius of [-1, '1', NaN, true]) {
    assert.throws(() => slide.addShape('roundRect', { rectRadius }),
      refusal('INVALID_VALUE', 'slide.addShape', 'rectRadius'));
  }
  assert.throws(() => slide.addShape('roundRect', { w: 0, h: 0, rectRadius: 1 }),
    refusal('INVALID_VALUE', 'slide.addShape', 'rectRadius'));
  assert.deepEqual(await plan(), before);
});

// src/gen-utils.ts:97-99; src/gen-xml.ts:153-155
test('rotate, flipH and flipV', async () => {
  assert.equal((await shp('rect', { rotate: 45 })).rot, 2700000);
  assert.equal((await shp('rect', { rotate: 361 })).rot, 60000);
  assert.equal((await shp('rect', { rotate: -90 })).rot, -5400000);
  assert.deepEqual(await shp('rect', { rotate: 0, flipH: false, flipV: false }), await shp('rect', {}));
  const flipped = await shp('rect', { flipH: true, flipV: true });
  assert.deepEqual([flipped.flipH, flipped.flipV], [true, true]);
  assert.deepEqual((await text({ rotate: 90, flipH: true })).rot, 5400000);
  const { pres } = fixture();
  const slide = pres.addSlide();
  for (const rotate of ['45', NaN, null, 1e10, true]) {
    assert.throws(() => slide.addShape('rect', { rotate }),
      refusal('INVALID_VALUE', 'slide.addShape', 'rotate'));
  }
  for (const key of ['flipH', 'flipV']) {
    assert.throws(() => slide.addShape('rect', { [key]: 1 }),
      refusal('INVALID_VALUE', 'slide.addShape', key));
  }
});

// src/gen-objects.ts:684-692; src/gen-xml.ts:511-513
test('line dash and arrowheads keep shape defaults', async () => {
  assert.deepEqual((await shp('line', { line: { color: 'FF0000', width: 1, dashType: 'lgDash' } })).line,
    { w: 12700, solid: { rgb: 'FF0000' }, dash: 'lgDash' });
  assert.deepEqual((await shp('line', { line: { beginArrowType: 'diamond', endArrowType: 'oval' } })).line,
    { w: 12700, solid: { rgb: '333333' }, head: 'diamond', tail: 'oval' });
  assert.deepEqual((await text({ line: { color: 'FF0000', width: 2, dashType: 'dash' } })).line,
    { w: 25400, solid: { rgb: 'FF0000' }, dash: 'dash' });
  for (const dashType of ['solid', 'dash', 'dashDot', 'lgDash', 'lgDashDot', 'lgDashDotDot', 'sysDash', 'sysDot']) {
    assert.equal((await shp('rect', { line: { dashType } })).line.dash, dashType);
  }
  for (const arrow of ['none', 'arrow', 'diamond', 'oval', 'stealth', 'triangle']) {
    const line = (await shp('rect', { line: { beginArrowType: arrow, endArrowType: arrow } })).line;
    assert.deepEqual([line.head, line.tail], [arrow, arrow]);
  }
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  const before = await plan();
  assert.throws(() => slide.addShape('rect', { line: { dashType: 'dot' } }),
    refusal('INVALID_VALUE', 'slide.addShape', 'line.dashType'));
  assert.throws(() => slide.addShape('rect', { line: { beginArrowType: 'square' } }),
    refusal('INVALID_VALUE', 'slide.addShape', 'line.beginArrowType'));
  assert.throws(() => slide.addShape('rect', { line: { endArrowType: '' } }),
    refusal('INVALID_VALUE', 'slide.addShape', 'line.endArrowType'));
  assert.throws(() => slide.addText('bad', { line: { dashType: 'dash' } }),
    refusal('UNSUPPORTED_OPTION', 'slide.addText', 'line'));
  assert.deepEqual(await plan(), before);
});

// src/gen-utils.ts:242-272; src/gen-xml.ts:519-531; src/core-enums.ts:31
test('shadow defaults, explicit values and falsy substitution', async () => {
  const body = { blur: 101600, distance: 50800, direction: 16200000, color: { rgb: '000000' }, alpha: 75000 };
  assert.deepEqual((await shp('rect', { shadow: { type: 'outer' } })).shadow, { outer: body });
  assert.deepEqual((await shp('rect', { shadow: { type: 'inner' } })).shadow, { inner: body });
  assert.ok(!Object.hasOwn(await shp('rect', { shadow: { type: 'none' } }), 'shadow'));
  const disabled = { type: 'none', color: '#abcdef', angle: 90, blur: 2, offset: 1, opacity: 0.5 };
  assert.ok(!Object.hasOwn(await shp('rect', { shadow: disabled }), 'shadow'));
  assert.ok(!Object.hasOwn(await text({ shadow: disabled }), 'shadow'));
  assert.deepEqual((await shp('rect', {
    shadow: { type: 'outer', blur: 20, offset: 20, angle: 320, opacity: 0.5, color: '#ff0000' },
  })).shadow, { outer: {
    blur: 254000, distance: 254000, direction: 19200000, color: { rgb: 'FF0000' }, alpha: 50000,
  } });
  assert.deepEqual((await shp('rect', {
    shadow: { type: 'outer', blur: 0, offset: 0, angle: 0, opacity: 0 },
  })).shadow, { outer: body });
  assert.equal((await shp('rect', { shadow: { type: 'outer', angle: 90.4 } })).shadow.outer.direction, 5424000);
  assert.equal((await shp('rect', { shadow: { type: 'outer', angle: 90.5 } })).shadow.outer.direction, 5430000);
  assert.equal((await shp('rect', { shadow: { type: 'outer', angle: 45.5 } })).shadow.outer.direction, 2730000);
  assert.equal((await shp('rect', { shadow: { type: 'outer', angle: 0.4 } })).shadow.outer.direction, 24000);
  assert.equal((await shp('rect', { shadow: { type: 'outer', angle: 0.5 } })).shadow.outer.direction, 30000);
  // addText goes through correctShadowOptions: round first, then the 270 default.
  assert.equal((await text({ shadow: { type: 'outer', angle: 0.4 } })).shadow.outer.direction, 16200000);
  assert.equal((await text({ shadow: { type: 'outer', angle: 0.5 } })).shadow.outer.direction, 60000);
  assert.equal((await text({ shadow: { type: 'outer', angle: 45.5 } })).shadow.outer.direction, 2760000);
  assert.deepEqual((await text({ shadow: { type: 'inner', opacity: 1 } })).shadow,
    { inner: { ...body, alpha: 100000 } });
});

// src/gen-utils.ts:242-272: warned values are refused instead of substituted.
test('shadow refusals are atomic', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  const before = await plan();
  for (const value of [{}, { type: 'drop' }]) {
    assert.throws(() => slide.addShape('rect', { shadow: value }),
      refusal('INVALID_VALUE', 'slide.addShape', 'shadow.type'));
  }
  assert.throws(() => slide.addShape('rect', { shadow: { type: 'outer', rotateWithShape: true } }),
    refusal('UNSUPPORTED_OPTION', 'slide.addShape', 'shadow.rotateWithShape'));
  for (const [key, values] of [
    ['shadow.blur', [-1, 'x', NaN, 3e9]], ['shadow.offset', [-2, true]], ['shadow.opacity', [-0.1, 1.5, '0.5']],
    ['shadow.angle', [-1, 360, 359.6, '90', NaN]], ['shadow.color', ['accent1', 'red', '#12345', 0xFF0000, false, null, 0, '', NaN]],
  ]) {
    for (const value of values) {
      assert.throws(() => slide.addShape('rect', { shadow: { type: 'outer', [key.slice(7)]: value } }),
        refusal('INVALID_VALUE', 'slide.addShape', key));
      const shadow = { type: 'none', [key.slice(7)]: value };
      assert.throws(() => slide.addShape('rect', { shadow }),
        refusal('INVALID_VALUE', 'slide.addShape', key));
      assert.throws(() => slide.addText('rejected', { shadow }),
        refusal('INVALID_VALUE', 'slide.addText', key));
    }
  }
  for (const shadow of ['x', [], 0]) {
    assert.throws(() => slide.addShape('rect', { shadow }),
      refusal('INVALID_VALUE', 'slide.addShape', 'shadow.'));
  }
  assert.deepEqual(await plan(), before);
});

// src/gen-xml.ts:887-935; src/core-enums.ts:16,760
test('bullet true, false, and the default object form', async () => {
  const on = await text({ bullet: true });
  assert.deepEqual(on.paragraphs[0].bullet, { char: { char: '•', sizePct: 100000 } });
  assert.deepEqual([on.paragraphs[0].marL, on.paragraphs[0].indent], [342900, -342900]);
  const off = await text({ bullet: false });
  assert.deepEqual(off.paragraphs[0].bullet, { none: true });
  assert.deepEqual([off.paragraphs[0].marL, off.paragraphs[0].indent], [0, 0]);
  const empty = await text({ bullet: {} });
  assert.deepEqual(empty.paragraphs[0].bullet, on.paragraphs[0].bullet);
  assert.deepEqual([empty.paragraphs[0].marL, empty.paragraphs[0].indent], [342900, -342900]);
  // src/gen-xml.ts:930-935: a falsy bullet writes indent="0" marL="0" and a:buNone.
  const omitted = await text({});
  assert.deepEqual(omitted.paragraphs[0].bullet, { none: true });
  assert.deepEqual([omitted.paragraphs[0].marL, omitted.paragraphs[0].indent], [0, 0]);
});

// src/gen-xml.ts:890-896; types/index.d.ts:1127-1150
test('numbered bullets default the scheme and start', async () => {
  const numbered = await text({ bullet: { type: 'number' } });
  // src/gen-xml.ts:894: buSzPct 100000 and buFont +mj-lt before buAutoNum.
  assert.deepEqual(numbered.paragraphs[0].bullet, { autoNum: { scheme: 'arabicPeriod', startAt: 1, sizePct: 100000, font: '+mj-lt' } });
  const upper = await text({ bullet: { type: 'NUMBER', style: 'romanUcPeriod', startAt: 5 } });
  assert.deepEqual(upper.paragraphs[0].bullet, { autoNum: { scheme: 'romanUcPeriod', startAt: 5, sizePct: 100000, font: '+mj-lt' } });
  const textStart = await text({ bullet: { type: 'number', startAt: '10' } });
  assert.equal(textStart.paragraphs[0].bullet.autoNum.startAt, 10);
  const maxed = await text({ bullet: { type: 'number', startAt: 32767 } });
  assert.equal(maxed.paragraphs[0].bullet.autoNum.startAt, 32767);
  assert.equal((await text({ bullet: { type: 'number', startAt: 0 } })).paragraphs[0].bullet.autoNum.startAt, 1);
  for (const startAt of [32768, 5.5, '', 'x']) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { bullet: { type: 'number', startAt } }),
      refusal('INVALID_VALUE', 'slide.addText', 'bullet.startAt'));
  }
  for (const style of ['bogus', '', 5]) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { bullet: { type: 'number', style } }),
      refusal('INVALID_VALUE', 'slide.addText', 'bullet.style'));
  }
  assert.throws(() => fixture().pres.addSlide().addText('x', { bullet: { type: 'bullet' } }),
    refusal('INVALID_VALUE', 'slide.addText', 'bullet.type'));
});

// types/index.d.ts:1127-1143; ST_TextAutonumberScheme has 25 more names.
test('every autonumber scheme reaches the plan', async () => {
  const documented = 'alphaLcParenBoth alphaLcParenR alphaLcPeriod alphaUcParenBoth alphaUcParenR alphaUcPeriod arabicParenBoth arabicParenR arabicPeriod arabicPlain romanLcParenBoth romanLcParenR romanLcPeriod romanUcParenBoth romanUcParenR romanUcPeriod'.split(' ');
  const extended = ['thaiNumPeriod', 'hindiNumPeriod', 'ea1ChsPeriod', 'arabic1Minus', 'hebrew2Minus', 'circleNumWdBlackPlain'];
  for (const style of [...documented, ...extended]) {
    const obj = await text({ bullet: { type: 'number', style } });
    assert.equal(obj.paragraphs[0].bullet.autoNum.scheme, style);
  }
});

// src/gen-xml.ts:897-921; types/index.d.ts:1114,1158
test('character and deprecated code bullets', async () => {
  const pointer = await text({ bullet: { characterCode: '25BA' } });
  assert.deepEqual(pointer.paragraphs[0].bullet, { char: { char: '►', sizePct: 100000 } });
  const check = await text({ bullet: { code: '2713' } });
  assert.deepEqual(check.paragraphs[0].bullet, { char: { char: '✓', sizePct: 100000 } });
  for (const characterCode of ['xyz', '202', '20222', 0x2022, 'D800', '0000', 'FFFE']) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { bullet: { characterCode } }),
      refusal('INVALID_VALUE', 'slide.addText', 'bullet.characterCode'));
  }
  assert.throws(() => fixture().pres.addSlide().addText('x', { bullet: { code: 'nope' } }),
    refusal('INVALID_VALUE', 'slide.addText', 'bullet.code'));
});

// src/gen-xml.ts:888,892-893,906-907,919-920,923-924,928-929; src/gen-utils.ts:87-90
test('bullet indent scales marL with the level', async () => {
  const custom = await text({ bullet: { indent: 10 } });
  assert.deepEqual(custom.paragraphs[0].bullet, { char: { char: '•', sizePct: 100000 } });
  assert.deepEqual([custom.paragraphs[0].marL, custom.paragraphs[0].indent], [127000, -127000]);
  const leveled = await text({ bullet: true, indentLevel: 2 });
  assert.deepEqual([leveled.paragraphs[0].marL, leveled.paragraphs[0].indent], [1028700, -342900]);
  const both = await text({ bullet: { indent: 10 }, indentLevel: 1 });
  assert.deepEqual([both.paragraphs[0].marL, both.paragraphs[0].indent], [254000, -127000]);
  const plain = await text({ indentLevel: 3 });
  assert.equal(plain.paragraphs[0].level, 3);
  assert.deepEqual([plain.paragraphs[0].marL, plain.paragraphs[0].indent], [0, 0]);
  assert.deepEqual((await text({ bullet: { indent: 0 } })).paragraphs[0].marL, 342900);
  for (const indent of [-1, 'abc', NaN]) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { bullet: { indent } }),
      refusal('INVALID_VALUE', 'slide.addText', 'bullet.indent'));
  }
  // 448 pt at level 8 and 4032 pt at level 0 are the marL bound exactly.
  assert.equal((await text({ bullet: { indent: 448 }, indentLevel: 8 })).paragraphs[0].marL, 51206400);
  assert.equal((await text({ bullet: { indent: 4032 } })).paragraphs[0].marL, 51206400);
  assert.throws(() => fixture().pres.addSlide().addText('x', { bullet: { indent: 449 }, indentLevel: 8 }),
    refusal('INVALID_VALUE', 'slide.addText', 'bullet.indent'));
  assert.throws(() => fixture().pres.addSlide().addText([{ text: 'x', options: { bullet: { indent: 5000 } } }]),
    refusal('INVALID_VALUE', 'slide.addText', 'text[0].options.bullet.indent'));
});

// src/gen-xml.ts:871-874
test('indent levels round-trip and zero is omitted', async () => {
  assert.equal((await text({ indentLevel: 8 })).paragraphs[0].level, 8);
  assert.ok(!Object.hasOwn((await text({ indentLevel: 0 })).paragraphs[0], 'level'));
  assert.equal((await text({ indentLevel: '4' })).paragraphs[0].level, 4);
  for (const indentLevel of [-1, 9, 2.5, '', 'x', NaN]) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { indentLevel }),
      refusal('INVALID_VALUE', 'slide.addText', 'indentLevel'));
  }
});

// src/gen-xml.ts:877-882
test('paragraph spacing converts points and refuses the rest', async () => {
  const obj = await text({ paraSpaceBefore: 12, paraSpaceAfter: '6' });
  assert.deepEqual(obj.paragraphs[0].spaceBefore, { points: 1200 });
  assert.deepEqual(obj.paragraphs[0].spaceAfter, { points: 600 });
  assert.deepEqual((await text({ paraSpaceBefore: 1584 })).paragraphs[0].spaceBefore, { points: 158400 });
  const zero = (await text({ paraSpaceBefore: 0, paraSpaceAfter: 0, lineSpacing: 0, lineSpacingMultiple: 0 })).paragraphs[0];
  for (const key of ['spaceBefore', 'spaceAfter', 'lineSpacing']) assert.ok(!Object.hasOwn(zero, key));
  for (const [key, value] of [
    ['paraSpaceBefore', -1], ['paraSpaceBefore', 1584.01],
    ['paraSpaceBefore', 'x'], ['paraSpaceBefore', true],
    ['paraSpaceAfter', NaN],
  ]) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { [key]: value }),
      refusal('INVALID_VALUE', 'slide.addText', key));
  }
});

// src/gen-xml.ts:865-869; src/gen-objects.ts:1063-1064
test('line spacing prefers points over multiples', async () => {
  assert.deepEqual((await text({ lineSpacing: 28 })).paragraphs[0].lineSpacing, { points: 2800 });
  assert.deepEqual((await text({ lineSpacingMultiple: 1.5 })).paragraphs[0].lineSpacing, { percent: 150000 });
  assert.deepEqual(
    (await text({ lineSpacing: 28, lineSpacingMultiple: 1.5 })).paragraphs[0].lineSpacing, { points: 2800 });
  assert.deepEqual((await text({ lineSpacingMultiple: 132 })).paragraphs[0].lineSpacing, { percent: 13200000 });
  for (const [key, value] of [
    ['lineSpacing', 1584.01],
    ['lineSpacingMultiple', 132.01], ['lineSpacingMultiple', 132.00001], ['lineSpacingMultiple', 'x'],
    ['lineSpacingMultiple', true],
  ]) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { [key]: value }),
      refusal('INVALID_VALUE', 'slide.addText', key));
  }
});

// src/gen-xml.ts:937-941; src/gen-utils.ts:74-80; types/index.d.ts:1222
test('tab stops default, convert, and bound their inputs', async () => {
  const obj = await text({ tabStops: [{ position: 1 }, { position: 3 }] });
  assert.deepEqual(obj.paragraphs[0].tabStops, [{ pos: 914400, algn: 'l' }, { pos: 2743200, algn: 'l' }]);
  const defaults = await text({ tabStops: [{}] });
  assert.deepEqual(defaults.paragraphs[0].tabStops, [{ pos: 914400, algn: 'l' }]);
  assert.deepEqual((await text({ tabStops: [{ position: 100 }] })).paragraphs[0].tabStops, [{ pos: 91440000, algn: 'l' }]);
  assert.deepEqual((await text({ tabStops: [{ position: 101 }] })).paragraphs[0].tabStops, [{ pos: 101, algn: 'l' }]);
  assert.deepEqual((await text({ tabStops: [{ position: 2, alignment: 'dec' }] })).paragraphs[0].tabStops,
    [{ pos: 1828800, algn: 'dec' }]);
  assert.deepEqual((await text({ tabStops: [] })).paragraphs[0].tabStops, []);
  assert.deepEqual((await text({ tabStops: [{ position: 0 }] })).paragraphs[0].tabStops, [{ pos: 914400, algn: 'l' }]);
  assert.deepEqual((await text({ tabStops: [{ position: 2147483647 }] })).paragraphs[0].tabStops,
    [{ pos: 2147483647, algn: 'l' }]);
  const many = Array(32).fill({ position: 1 });
  assert.equal((await text({ tabStops: many })).paragraphs[0].tabStops.length, 32);
  assert.throws(() => fixture().pres.addSlide().addText('x', { tabStops: [{ position: 2147483648 }] }),
    refusal('INVALID_VALUE', 'slide.addText', 'tabStops[0].position'));
  for (const [stop, option] of [
    [{ position: -1 }, 'tabStops[0].position'],
    [{ position: '2' }, 'tabStops[0].position'], [{ position: 150.5 }, 'tabStops[0].position'],
    [{ alignment: 'left' }, 'tabStops[0].alignment'], [{ alignment: '' }, 'tabStops[0].alignment'],
    [null, 'tabStops[0]'], ['x', 'tabStops[0]'],
  ]) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { tabStops: [stop] }),
      refusal('INVALID_VALUE', 'slide.addText', option));
  }
  for (const tabStops of ['x', {}, Array(33).fill({ position: 1 })]) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { tabStops }),
      refusal('INVALID_VALUE', 'slide.addText', 'tabStops'));
  }
  assert.throws(() => fixture().pres.addSlide().addText('x', { tabStops: [{ position: 1, foo: 1 }] }),
    refusal('UNSUPPORTED_OPTION', 'slide.addText', 'tabStops[0].foo'));
});

// src/gen-xml.ts:1237,1269-1299,1280-1284
test('paragraph options group, inherit, and conflict atomically', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  slide.addText([
    { text: 'a', options: { bullet: true } },
    { text: 'b', options: { bullet: { characterCode: '2713' } } },
  ]);
  slide.addText([{ text: 'c', options: { bullet: true } }, { text: 'd' }]);
  slide.addText([{ text: 'e', options: { paraSpaceBefore: 5 } }, { text: 'f' }]);
  slide.addText('g\nh', { bullet: true, indentLevel: 1 });
  const result = await plan();
  const [, split, shared, inherited, lines] = result.slides[0].objects;
  assert.deepEqual(split.paragraphs.map(p => p.bullet), [
    { char: { char: '•', sizePct: 100000 } }, { char: { char: '✓', sizePct: 100000 } },
  ]);
  assert.equal(shared.paragraphs.length, 1);
  assert.deepEqual(shared.paragraphs[0].bullet, { char: { char: '•', sizePct: 100000 } });
  assert.deepEqual(inherited.paragraphs[0].spaceBefore, { points: 500 });
  assert.deepEqual(lines.paragraphs.map(p => [p.runs[0].text, p.level, p.marL]),
    [['g', 1, 685800], ['h', 1, 685800]]);
  for (const [value, option] of [
    [[{ text: 'a', options: { paraSpaceBefore: 5 } }, { text: 'b', options: { paraSpaceBefore: 6 } }],
      'text[1].options.paraSpaceBefore'],
    [[{ text: 'a', options: { bullet: true } }, { text: 'b', options: { bullet: false } }], 'text[1].options.bullet'],
    [[{ text: 'a', options: { indentLevel: 1 } }, { text: 'b', options: { indentLevel: 2 } }],
      'text[1].options.indentLevel'],
  ]) {
    assert.throws(() => slide.addText(value), refusal('INVALID_VALUE', 'slide.addText', option));
  }
  // Upstream writes a second pPr (buNone) for the second run; one paragraph cannot hold both.
  assert.throws(() => slide.addText([{ text: 'c' }, { text: 'd' }], { bullet: true }),
    refusal('INVALID_VALUE', 'slide.addText', 'text[1].options.bullet'));
  assert.throws(() => slide.addText([{ text: 'a' }, { text: 'b', options: { bullet: false } }], { bullet: true }),
    refusal('INVALID_VALUE', 'slide.addText', 'text[1].options.bullet'));
  assert.deepEqual(await plan(), result);
});

// types/index.d.ts:1101-1175; src/gen-xml.ts:894
test('unsupported bullet keys and contradictory combinations are refused', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  const before = await plan();
  for (const key of ['numberType', 'marginPt']) {
    assert.throws(() => slide.addText('bad', { bullet: { [key]: 1 } }),
      refusal('UNSUPPORTED_OPTION', 'slide.addText', 'bullet.' + key));
  }
  for (const [bullet, option] of [
    [{ type: 'number', characterCode: '2022' }, 'bullet.characterCode'],
    [{ type: 'number', code: '2022' }, 'bullet.code'],
    [{ characterCode: '2022', code: '2022' }, 'bullet.code'],
    [{ style: 'arabicPeriod' }, 'bullet.style'],
    [{ startAt: 2 }, 'bullet.startAt'],
    [{ numberStartAt: 2 }, 'bullet.numberStartAt'],
    ['yes', 'bullet'],
    [0, 'bullet'],
    [null, 'bullet'],
    [[], 'bullet'],
  ]) {
    assert.throws(() => slide.addText('bad', { bullet }), refusal('INVALID_VALUE', 'slide.addText', option));
  }
  assert.deepEqual(await plan(), before);
});

// src/pptxgen.ts:640-652
test('addSection records titles and splices order', async () => {
  const { pres, plan } = fixture();
  pres.addSection({ title: 'A' });
  pres.addSection({ title: 'B', order: 0 });
  pres.addSection({ title: 'C', order: 9 });
  pres.addSection({ title: 'D', order: 1 });
  assert.deepEqual((await plan()).sections, [{ title: 'A' }, { title: 'D' }, { title: 'B' }, { title: 'C' }]);
});

// src/pptxgen.ts:641-642,650; §5 refuses where upstream warns and records
// src/pptxgen.ts:640-652,693-710: splice keeps each section's slides.
test('middle insertion keeps slides in their original sections', async () => {
  const { pres, plan } = fixture();
  pres.addSection({ title: 'A' });
  pres.addSlide({ sectionTitle: 'A' });
  pres.addSection({ title: 'B' });
  pres.addSlide({ sectionTitle: 'B' });
  pres.addSlide();
  pres.addSection({ title: 'C', order: 1 });
  pres.addSlide();
  const result = await plan();
  assert.deepEqual(result.sections.map(s => s.title), ['A', 'C', 'B', 'Default-1']);
  assert.deepEqual(result.slides.map(s => s.section.new), [0, 2, 3, 3]);
});

// src/pptxgen.ts:650: inserting just before the last section moves its slides with it.
test('insertion before the last section keeps its slides', async () => {
  const { pres, plan } = fixture();
  pres.addSection({ title: 'A' });
  pres.addSection({ title: 'B' });
  pres.addSlide({ sectionTitle: 'B' });
  pres.addSection({ title: 'C', order: 1 });
  const result = await plan();
  assert.deepEqual(result.sections.map(s => s.title), ['A', 'C', 'B']);
  assert.deepEqual(result.slides.map(s => s.section.new), [2]);
});

test('addSection refuses bad titles and orders without recording', async () => {
  const { pres, plan } = fixture();
  pres.addSection({ title: 'kept' });
  const before = await plan();
  assert.throws(() => pres.addSection(), refusal('INVALID_VALUE', 'pres.addSection', 'options'));
  for (const title of [undefined, '', 0, 7, null, {}]) {
    assert.throws(() => pres.addSection({ title }), refusal('INVALID_VALUE', 'pres.addSection', 'title'));
  }
  for (const order of [-1, 1.5, '1', NaN, true, null]) {
    assert.throws(() => pres.addSection({ title: 'x', order }), refusal('INVALID_VALUE', 'pres.addSection', 'order'));
  }
  assert.throws(() => pres.addSection({ title: 'x', at: 1 }), refusal('UNSUPPORTED_OPTION', 'pres.addSection', 'at'));
  assert.deepEqual(await plan(), before);
});

// src/pptxgen.ts:693-696; §4b refuses anything but the last section
test('sectionTitle joins the last section only', async () => {
  const { pres, plan } = fixture();
  pres.addSection({ title: 'A' });
  pres.addSection({ title: 'B' });
  pres.addSlide({ sectionTitle: 'B' });
  const before = await plan();
  assert.deepEqual(before.slides.map(slide => slide.section), [{ new: 1 }]);
  assert.throws(() => pres.addSlide({ sectionTitle: 'A' }), refusal('SECTION_ORDER', 'pres.addSlide', 'sectionTitle'));
  assert.throws(() => pres.addSlide({ sectionTitle: 'Z' }), refusal('NOT_FOUND', 'pres.addSlide', 'sectionTitle'));
  for (const sectionTitle of [7, null, {}, []]) {
    assert.throws(() => pres.addSlide({ sectionTitle }), refusal('INVALID_VALUE', 'pres.addSlide', 'sectionTitle'));
  }
  assert.deepEqual(await plan(), before);
});

// PptxGenJS v4.0.1 src/pptxgen.ts:219-226,341; src/gen-xml.ts:1780-1784
test('rtlMode true, false, and unassigned', async () => {
  const unset = fixture();
  assert.equal(unset.pres.rtlMode, false);
  assert.ok(!Object.hasOwn((await unset.plan()).presentation, 'rtl'));
  for (const value of [true, false]) {
    const { pres, plan } = fixture();
    pres.rtlMode = value;
    assert.equal(pres.rtlMode, value);
    assert.equal((await plan()).presentation.rtl, value);
  }
  const { pres, plan } = fixture();
  const before = await plan();
  for (const value of ['true', 1, null, {}]) {
    assert.throws(() => { pres.rtlMode = value; }, refusal('INVALID_VALUE', 'pres.rtlMode'));
  }
  assert.deepEqual(await plan(), before);
});

// PptxGenJS v4.0.1 src/pptxgen.ts:194-201; src/core-interfaces.ts:462-475; src/gen-xml.ts:1767-1769
test('theme head and body faces enter the plan separately', async () => {
  const unset = fixture();
  assert.equal(unset.pres.theme, undefined);
  assert.ok(!Object.hasOwn((await unset.plan()).presentation, 'themeFonts'));
  const { pres, plan } = fixture();
  pres.theme = { headFontFace: 'Arial Narrow' };
  assert.deepEqual((await plan()).presentation.themeFonts, { major: 'Arial Narrow' });
  pres.theme = { bodyFontFace: 'Arial' };
  assert.deepEqual((await plan()).presentation.themeFonts, { minor: 'Arial' });
  pres.theme = { headFontFace: 'Arial Narrow', bodyFontFace: 'Arial' };
  assert.deepEqual((await plan()).presentation.themeFonts, { major: 'Arial Narrow', minor: 'Arial' });
  // Falsy faces fall back to the defaults upstream, which the template carries.
  pres.theme = {};
  assert.ok(!Object.hasOwn((await plan()).presentation, 'themeFonts'));
  pres.theme = { headFontFace: '', bodyFontFace: '' };
  assert.ok(!Object.hasOwn((await plan()).presentation, 'themeFonts'));
  pres.theme = { headFontFace: 'Arial', bodyFontFace: '' };
  assert.deepEqual((await plan()).presentation.themeFonts, { major: 'Arial' });
});

// PptxGenJS v4.0.1 src/pptxgen.ts:194-201; src/core-interfaces.ts:462-475
test('theme rejects unknown faces and non-strings atomically', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addText('kept');
  pres.theme = { headFontFace: 'Arial' };
  const before = await plan();
  assert.throws(() => { pres.theme = { headFont: 'Arial' }; },
    refusal('UNSUPPORTED_OPTION', 'pres.theme', 'headFont'));
  assert.throws(() => { pres.theme = { headFontFace: 42 }; },
    refusal('INVALID_VALUE', 'pres.theme', 'headFontFace'));
  assert.throws(() => { pres.theme = { bodyFontFace: null }; },
    refusal('INVALID_VALUE', 'pres.theme', 'bodyFontFace'));
  for (const value of [null, 'Arial', 42, []]) {
    assert.throws(() => { pres.theme = value; }, { code: 'INVALID_VALUE', api: 'pres.theme' });
  }
  assert.deepEqual(await plan(), before);
});

// PptxGenJS v4.0.1 src/pptxgen.ts:552-560,585-593; src/core-interfaces.ts:1686-1701
test('compression applies only to default Blob and STREAM outputs', async () => {
  const cases = [
    // [write input, expected backend compressed flag]
    [undefined, undefined], [null, undefined], [{}, undefined], ['', undefined],
    [{ outputType: '' }, undefined], [{ outputType: undefined }, undefined],
    ['blob', undefined], ['uint8array', undefined],
    ['STREAM', undefined], [{ outputType: 'STREAM' }, undefined],
    [{ compression: true }, true], [{ compression: false }, false],
    [{ outputType: '', compression: true }, true],
    [{ outputType: undefined, compression: true }, true],
    [{ outputType: 'blob', compression: true }, false],
    [{ outputType: 'blob', compression: false }, false],
    [{ outputType: 'uint8array', compression: true }, false],
    [{ outputType: 'STREAM', compression: true }, true],
    [{ outputType: 'STREAM', compression: false }, false],
    ['base64', undefined],
  ];
  for (const [input, want] of cases) {
    const { pres, compressedFlags } = fixture();
    await pres.write(input);
    assert.equal(compressedFlags.at(-1), want, JSON.stringify(input));
  }
  // String form carries no compression flag.
  const { pres, compressedFlags } = fixture();
  await pres.write('STREAM');
  assert.equal(compressedFlags.at(-1), undefined);
  // stream() forwards compression to a STREAM write.
  await pres.stream();
  assert.equal(compressedFlags.at(-1), undefined);
  await pres.stream({ compression: true });
  assert.equal(compressedFlags.at(-1), true);
  await pres.stream({ compression: false });
  assert.equal(compressedFlags.at(-1), false);
});

// PptxGenJS v4.0.1 src/pptxgen.ts:194-201; ADR-0037 §5 fails closed at the assignment.
test('theme per-property changes validate synchronously and reject atomically', async () => {
  const { pres, plan } = fixture();
  const input = { headFontFace: 'Arial' };
  pres.theme = input;
  input.headFontFace = 'Mutated';
  assert.equal(pres.theme.headFontFace, 'Arial');
  assert.deepEqual((await plan()).presentation.themeFonts, { major: 'Arial' });
  pres.theme.bodyFontFace = 'Calibri';
  assert.deepEqual((await plan()).presentation.themeFonts, { major: 'Arial', minor: 'Calibri' });
  assert.throws(() => { pres.theme.headFont = 'xxx'; },
    refusal('UNSUPPORTED_OPTION', 'pres.theme', 'headFont'));
  assert.throws(() => { pres.theme.headFontFace = 0; },
    refusal('INVALID_VALUE', 'pres.theme', 'headFontFace'));
  assert.throws(() => { pres.theme.bodyFontFace = null; },
    refusal('INVALID_VALUE', 'pres.theme', 'bodyFontFace'));
  assert.throws(() => { delete pres.theme.headFont; },
    refusal('UNSUPPORTED_OPTION', 'pres.theme', 'headFont'));
  assert.equal(pres.theme.headFontFace, 'Arial');
  assert.equal(pres.theme.bodyFontFace, 'Calibri');
  assert.deepEqual((await plan()).presentation.themeFonts, { major: 'Arial', minor: 'Calibri' });
  delete pres.theme.bodyFontFace;
  assert.ok(!('bodyFontFace' in pres.theme));
  assert.deepEqual((await plan()).presentation.themeFonts, { major: 'Arial' });
  const stale = pres.theme;
  pres.theme = { bodyFontFace: 'Verdana' };
  stale.headFontFace = 'Stale';
  assert.deepEqual({ ...pres.theme }, { bodyFontFace: 'Verdana' });
  assert.deepEqual((await plan()).presentation.themeFonts, { minor: 'Verdana' });
});

// PptxGenJS v4.0.1 src/pptxgen.ts:585-593,596-631; src/core-interfaces.ts:1686-1708
test('compression rejects non-booleans and unknown outputs atomically', async () => {
  const { pres, plan, compressedFlags } = fixture();
  pres.addSlide().addText('kept');
  const before = await plan();
  const flags = compressedFlags.length;
  for (const compression of ['true', 1, 0, null, {}]) {
    await assert.rejects(pres.write({ compression }), refusal('INVALID_VALUE', 'pres.write', 'compression'));
    await assert.rejects(pres.stream({ compression }), refusal('INVALID_VALUE', 'pres.stream', 'compression'));
    await assert.rejects(pres.writeFile({ compression }), refusal('INVALID_VALUE', 'pres.writeFile', 'compression'));
  }
  await assert.rejects(pres.write({ outputType: 'uint8array', bogus: 1 }),
    refusal('UNSUPPORTED_OPTION', 'pres.write', 'bogus'));
  await assert.rejects(pres.stream({ outputType: 'blob' }),
    refusal('UNSUPPORTED_OPTION', 'pres.stream', 'outputType'));
  await assert.rejects(pres.writeFile({ fileName: 'a', outputType: 'blob' }),
    refusal('UNSUPPORTED_OPTION', 'pres.writeFile', 'outputType'));
  assert.equal(compressedFlags.length, flags);
  assert.deepEqual(await plan(), before);
});

// src/gen-xml.ts:1206,1279-1284 (PptxGenJS 4.0.1): shape bullet reaches item 0 only, tabStops never
// reach items that carry options; later items write buNone under a shape bullet.
test('shape bullet and tabStops with array text follow upstream', async () => {
  const paras = async (value, opts) => (await text(opts, value)).paragraphs;
  const NONE = { none: true };
  const num = { autoNum: { scheme: 'arabicPeriod', startAt: 1, sizePct: 100000, font: '+mj-lt' } };
  const three = await paras([
    { text: 'A', options: { breakLine: true } }, { text: 'B', options: { breakLine: true } }, { text: 'C' },
  ], { bullet: { type: 'number' } });
  assert.deepEqual(three.map(p => p.bullet), [num, NONE, NONE]);
  assert.deepEqual(three.map(p => [p.marL, p.indent]), [[342900, -342900], [0, 0], [0, 0]]);
  const two = await paras([{ text: 'A', options: { breakLine: true } }, { text: 'B', options: {} }], { bullet: true });
  assert.deepEqual(two.map(p => p.bullet), [{ char: { char: '•', sizePct: 100000 } }, NONE]);
  // Item 0's own `bullet: false` is replaced by the shape bullet.
  const falsy = await paras([{ text: 'A', options: { bullet: false } }], { bullet: true });
  assert.deepEqual(falsy[0].bullet, { char: { char: '•', sizePct: 100000 } });
  // tabStops reach strings, never array items.
  assert.deepEqual((await paras('A', { tabStops: [{ position: 1 }] }))[0].tabStops, [{ pos: 914400, algn: 'l' }]);
  assert.ok(!Object.hasOwn((await paras([{ text: 'A' }], { tabStops: [{ position: 1 }] }))[0], 'tabStops'));
  const tabbed = await paras([{ text: 'A', options: {} }], { tabStops: [{ position: 1 }] });
  assert.ok(!Object.hasOwn(tabbed[0], 'tabStops'));
  const levelled = await paras([{ text: 'A', options: { breakLine: true } }, { text: 'B' }],
    { indentLevel: 1, tabStops: [{ position: 2 }] });
  assert.deepEqual(levelled.map(p => [p.level, Object.hasOwn(p, 'tabStops')]), [[1, false], [1, false]]);
  // Strings keep the bullet on every line.
  assert.deepEqual((await paras('A\nB', { bullet: true })).map(p => p.bullet),
    Array(2).fill({ char: { char: '•', sizePct: 100000 } }));
});

// src/gen-xml.ts:937-941: an empty list still writes an empty tabLst.
test('empty tabStops reaches the plan as an empty list', async () => {
  const [p] = (await text({ tabStops: [] })).paragraphs;
  assert.deepEqual(p.tabStops, []);
});

// src/pptxgen.ts:694 takes the first match
test('duplicate section titles resolve to the first match', async () => {
  const { pres, plan } = fixture();
  pres.addSection({ title: 'A' });
  pres.addSection({ title: 'A' });
  const before = await plan();
  assert.deepEqual(before.sections, [{ title: 'A' }, { title: 'A' }]);
  assert.throws(() => pres.addSlide({ sectionTitle: 'A' }), refusal('SECTION_ORDER', 'pres.addSlide', 'sectionTitle'));
  assert.deepEqual(await plan(), before);
});

// src/pptxgen.ts:697-710
test('slides without sectionTitle follow the Default-N rule', async () => {
  const { pres, plan } = fixture();
  pres.addSlide();
  pres.addSection({ title: 'A' });
  pres.addSlide();
  pres.addSlide({ sectionTitle: '' });
  pres.addSection({ title: 'B' });
  pres.addSlide();
  const result = await plan();
  assert.deepEqual(result.sections.map(section => section.title), ['A', 'Default-1', 'B', 'Default-2']);
  assert.deepEqual(result.slides.map(slide => slide.section), [null, { new: 1 }, { new: 1 }, { new: 3 }]);
});

// §4b: slides before the first addSection land in Default Section (Rust add_section)
test('slides before the first section stay unsectioned in the plan', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addText('early');
  pres.addSection({ title: 'A' });
  pres.addSlide({ sectionTitle: 'A' });
  const result = await plan();
  assert.deepEqual(result.sections, [{ title: 'A' }]);
  assert.deepEqual(result.slides.map(slide => slide.section), [null, { new: 0 }]);
});

// ADR-0037 §4 and §4b: the load extension (M1 unit 13). A fake `inspect`
// stands in for the Wasm one; tests/load.rs in ooxml-pptx-wasm and the
// e2e test cover the real Rust side.
const part = n => '/ppt/slideLayouts/slideLayout' + n + '.xml';
const holder = (name, type, idx = null) => ({ name, type, idx });
function deckInfo(change = {}) {
  return {
    sha256: 'a'.repeat(64), slideSize: { cx: 9144000, cy: 6858000 }, slideCount: 3,
    masters: [
      {
        part: '/ppt/slideMasters/slideMaster1.xml',
        layouts: [
          {
            name: 'Title Slide', type: 'title', part: part(1),
            placeholders: [
              holder('Title 1', 'ctrTitle'), holder('Subtitle 2', 'subTitle', 1), holder('Date 3', 'dt', 10),
              holder('Content Placeholder 4', 'obj', 2), holder('Content Placeholder 4', 'obj', 3),
            ],
          },
          { name: 'Blank', type: 'blank', part: part(2), placeholders: [] },
        ],
      },
      {
        part: '/ppt/slideMasters/slideMaster2.xml',
        layouts: [
          { name: 'Title Slide', type: 'title', part: part(3), placeholders: [] },
          { name: 'Blank', type: 'blank', part: part(4), placeholders: [] },
        ],
      },
    ],
    sections: [{ name: 'Intro', slideCount: 1 }, { name: 'Body', slideCount: 2 }],
    ...change,
  };
}

async function loaded(info = deckInfo(), bytes = Uint8Array.of(1, 2, 3)) {
  const calls = [];
  const PptxGenJS = createPptxGenJS({
    blankDeckInfo,
    inspect: input => {
      assert.deepEqual([...input], [...bytes]);
      return JSON.stringify(info);
    },
    build(base, json) {
      calls.push({ base: [...base], plan: JSON.parse(json) });
      return Uint8Array.of(9);
    },
  }, () => new Date('2026-12-26T10:30:00Z'));
  const pres = await PptxGenJS.load(bytes);
  return {
    pres, calls,
    async plan() {
      await pres.write('uint8array');
      return calls.at(-1).plan;
    },
  };
}

// src/pptxgen.ts:328-332 (defaults not applied), ADR-0037 §4 M4
test('load copies the bytes and plans only what was assigned', async () => {
  const bytes = Uint8Array.of(1, 2, 3);
  const { pres, calls, plan } = await loaded(deckInfo(), bytes);
  bytes[0] = 99;
  assert.deepEqual(await plan(), {
    version: 1, base: { sha256: 'a'.repeat(64) }, created: '2026-12-26T10:30:00Z',
    presentation: { props: {} }, sections: [], slides: [],
  });
  assert.deepEqual(calls[0].base, [1, 2, 3]);
  assert.equal(pres.title, undefined);
  pres.title = 'T';
  pres.author = 'A';
  pres.rtlMode = true;
  assert.deepEqual((await plan()).presentation, { props: { title: 'T', author: 'A' }, rtl: true });
});

test('load accepts Blob, ArrayBuffer and views, and refuses other input', async () => {
  const info = JSON.stringify(deckInfo());
  const PptxGenJS = createPptxGenJS({ blankDeckInfo, inspect: () => info, build: () => Uint8Array.of() });
  for (const input of [new Blob([Uint8Array.of(1)]), Uint8Array.of(1).buffer, Buffer.from([1]), new DataView(new ArrayBuffer(1))]) {
    assert.ok(await PptxGenJS.load(input) instanceof PptxGenJS);
  }
  for (const input of ['x', null, {}, [1]]) {
    await assert.rejects(PptxGenJS.load(input), refusal('INVALID_VALUE', 'PptxGenJS.load', 'bytes'));
  }
  const broken = createPptxGenJS({ blankDeckInfo, inspect: () => { throw JSON.stringify({ code: 'X', path: '/base', message: 'bad' }); } });
  await assert.rejects(broken.load(Uint8Array.of(1)), error => error.code === 'BUILD' && error.rustCode === 'X' && error.path === '/base');
});

// ADR-0037 §4: size and theme
test('a loaded deck keeps its size and theme', async () => {
  const { pres, plan } = await loaded();
  pres.layout = 'LAYOUT_4x3';
  assert.equal(pres.layout, 'LAYOUT_4x3');
  pres.defineLayout({ name: 'SAME', width: 10, height: 7.5 });
  pres.layout = 'SAME';
  assert.throws(() => { pres.layout = 'LAYOUT_WIDE'; }, refusal('INVALID_VALUE', 'pres.layout', undefined));
  pres.defineLayout({ name: 'OTHER', width: 10, height: 5 });
  assert.throws(() => { pres.layout = 'OTHER'; }, refusal('INVALID_VALUE', 'pres.layout', undefined));
  assert.equal(pres.layout, 'SAME');
  assert.throws(() => { pres.theme = { headFontFace: 'Arial' }; }, refusal('INVALID_VALUE', 'pres.theme', undefined));
  assert.equal(pres.theme, undefined);
  assert.equal((await plan()).presentation.slideSize, undefined);
});

// "%" resolves against the deck's size without any assignment
test('a loaded deck resolves percentages against its own size', async () => {
  const { pres, plan } = await loaded();
  pres.addSlide().addText('x', { x: 0, y: 0, w: '50%', h: '10%' });
  const { rect } = (await plan()).slides[0].objects[0];
  assert.deepEqual([rect.cx, rect.cy], [4572000, 685800]);
});

// ADR-0037 §4 "Layouts", Q2
test('addSlide resolves layouts on a loaded deck', async () => {
  const { pres, plan } = await loaded();
  const existing = (master, layout, name, n) => ({ master, layout, name, part: part(n) });
  pres.addSlide();
  pres.addSlide({ layoutPart: part(3) });
  pres.addSlide({ layoutPart: part(1) });
  const refused = [
    [{ masterName: 'Nope' }, 'NOT_FOUND', 'masterName'],
    [{ masterName: 'Blank' }, 'AMBIGUOUS', 'masterName'],
    [{ masterName: 'Title Slide' }, 'AMBIGUOUS', 'masterName'],
    [{ layoutPart: part(9) }, 'NOT_FOUND', 'layoutPart'],
    [{ layoutPart: 7 }, 'INVALID_VALUE', 'layoutPart'],
    [{ masterName: 7 }, 'INVALID_VALUE', 'masterName'],
    [{ masterName: 'Blank', layoutPart: part(2) }, 'INVALID_VALUE', 'layoutPart'],
    [{ other: 1 }, 'UNSUPPORTED_OPTION', 'other'],
  ];
  for (const [input, code, option] of refused) {
    assert.throws(() => pres.addSlide(input), refusal(code, 'pres.addSlide', option));
  }
  const slides = (await plan()).slides;
  assert.deepEqual(slides.map(slide => slide.layout.existing), [
    existing(0, 1, 'Blank', 2), existing(1, 0, 'Title Slide', 3), existing(0, 0, 'Title Slide', 1),
  ]);
});

test('the default layout needs exactly one blank layout in the first master', async () => {
  const none = deckInfo();
  none.masters[0].layouts.pop();
  const first = await loaded(none);
  assert.throws(() => first.pres.addSlide(), refusal('NOT_FOUND', 'pres.addSlide', undefined));
  const two = deckInfo();
  two.masters[0].layouts.push({ ...two.masters[0].layouts[1], part: part(5) });
  const second = await loaded(two);
  assert.throws(() => second.pres.addSlide(), refusal('AMBIGUOUS', 'pres.addSlide', undefined));
  assert.deepEqual((await second.plan()).slides, []);
  // A named layout still works on both.
  first.pres.addSlide({ layoutPart: part(1) });
  second.pres.addSlide({ layoutPart: part(5) });
});

// ADR-0037 §4 "Placeholders (m2)"
test('placeholders are selected by type, idx or name', async () => {
  const { pres, plan } = await loaded();
  const slide = pres.addSlide({ layoutPart: part(1) });
  slide.addText('Heading', { placeholder: { type: 'ctrTitle' }, color: 'FF0000' });
  slide.addText('Sub', { placeholder: 'Subtitle 2', objectName: 'My sub', valign: 'top' });
  slide.addText('Body', { placeholder: { idx: 2 }, fontSize: 20 });
  slide.addText('Other', { placeholder: { type: 'obj', idx: 3 } });
  const [title, sub, body, other] = (await plan()).slides[0].objects;
  assert.deepEqual(title.placeholder, { type: 'ctrTitle' });
  assert.deepEqual(sub.placeholder, { type: 'subTitle', idx: 1 });
  assert.equal(sub.name, 'My sub');
  assert.deepEqual(body.placeholder, { idx: 2 });
  assert.deepEqual(other.placeholder, { type: 'obj', idx: 3 });
  // Geometry, fill and line come from the layout; a run without colour inherits.
  for (const object of [title, sub, body, other]) {
    for (const key of ['rect', 'geometry', 'textBox', 'fill', 'line']) assert.ok(!(key in object), key);
  }
  assert.deepEqual(title.body, {});
  assert.deepEqual(sub.body, { anchor: 't' });
  assert.deepEqual(title.paragraphs[0].runs[0], { text: 'Heading', color: { rgb: 'FF0000' } });
  assert.deepEqual(body.paragraphs[0].runs[0], { text: 'Body', sz: 2000 });
});

// Review M2 (PR #962): upstream's buNone/marL/indent defaults (src/gen-xml.ts:930-935) are
// for the shapes upstream writes; a template placeholder keeps inheriting its bullets.
test('template placeholders keep their bullets, text boxes get buNone', async () => {
  const { pres, plan } = await loaded();
  const slide = pres.addSlide({ layoutPart: part(1) });
  slide.addText('Body', { placeholder: { idx: 2 } });
  slide.addText('Box', { x: 1, y: 1, w: 2, h: 1 });
  slide.addText('Off', { placeholder: { type: 'ctrTitle' }, bullet: false });
  const [body, box, off] = (await plan()).slides[0].objects;
  for (const key of ['bullet', 'marL', 'indent']) assert.ok(!(key in body.paragraphs[0]), key);
  assert.deepEqual([box.paragraphs[0].bullet, box.paragraphs[0].marL, box.paragraphs[0].indent], [{ none: true }, 0, 0]);
  assert.deepEqual([off.paragraphs[0].bullet, off.paragraphs[0].marL, off.paragraphs[0].indent], [{ none: true }, 0, 0]);
});

test('placeholder refusals record nothing', async () => {
  const { pres, plan } = await loaded();
  const slide = pres.addSlide({ layoutPart: part(1) });
  slide.addText('ok', { placeholder: { idx: 2 } });
  const before = await plan();
  const refused = [
    [{ placeholder: 'Missing' }, 'NOT_FOUND', 'placeholder'],
    [{ placeholder: { type: 'body' } }, 'NOT_FOUND', 'placeholder'],
    [{ placeholder: 'Content Placeholder 4' }, 'AMBIGUOUS', 'placeholder'],
    [{ placeholder: { type: 'obj' } }, 'AMBIGUOUS', 'placeholder'],
    [{ placeholder: { idx: 2 } }, 'INVALID_VALUE', 'placeholder'],
    [{ placeholder: 'Date 3' }, 'UNSUPPORTED_OPTION', 'placeholder'],
    [{ placeholder: {} }, 'INVALID_VALUE', 'placeholder'],
    [{ placeholder: { idx: -1 } }, 'INVALID_VALUE', 'placeholder.idx'],
    [{ placeholder: { type: 3 } }, 'INVALID_VALUE', 'placeholder.type'],
    [{ placeholder: { idx: 3, name: 'x' } }, 'UNSUPPORTED_OPTION', 'placeholder.name'],
    [{ placeholder: { idx: 3 }, x: 1 }, 'UNSUPPORTED_OPTION', 'x'],
    [{ placeholder: { idx: 3 }, fill: { color: 'FF0000' } }, 'UNSUPPORTED_OPTION', 'fill'],
    [{ placeholder: { idx: 3 }, shape: 'rect' }, 'UNSUPPORTED_OPTION', 'shape'],
    [{ placeholder: { idx: 3 }, transparency: 20 }, 'INVALID_VALUE', 'transparency'],
    [{ placeholder: { idx: 3 }, rectRadius: 1 }, 'UNSUPPORTED_OPTION', 'rectRadius'],
    [{ placeholder: { idx: 3 }, rotate: 45 }, 'UNSUPPORTED_OPTION', 'rotate'],
    [{ placeholder: { idx: 3 }, flipH: true }, 'UNSUPPORTED_OPTION', 'flipH'],
    [{ placeholder: { idx: 3 }, flipV: true }, 'UNSUPPORTED_OPTION', 'flipV'],
    [{ placeholder: { idx: 3 }, shadow: { type: 'outer' } }, 'UNSUPPORTED_OPTION', 'shadow'],
    [{ placeholder: { idx: 3 }, hyperlink: { url: 'https://example.org/link' } }, 'UNSUPPORTED_OPTION', 'hyperlink'],
  ];
  for (const [input, code, option] of refused) {
    assert.throws(() => slide.addText('bad', input), refusal(code, 'slide.addText', option));
  }
  assert.deepEqual(await plan(), before);
  slide.addText('now free', { placeholder: { idx: 3 } });
});

// ADR-0037 §4b on a loaded deck with sections Intro, Body
test('sections on a loaded deck', async () => {
  const { pres, plan } = await loaded();
  pres.addSlide({ sectionTitle: 'Body' }).addText('joins Body');
  assert.throws(() => pres.addSlide({ sectionTitle: 'Intro' }), refusal('SECTION_ORDER', 'pres.addSlide', 'sectionTitle'));
  assert.throws(() => pres.addSection({ title: 'Body' }), refusal('INVALID_VALUE', 'pres.addSection', 'title'));
  for (const order of [1, 2]) {
    if (order < 2) assert.throws(() => pres.addSection({ title: 'Early', order }), refusal('SECTION_ORDER', 'pres.addSection', 'order'));
  }
  pres.addSection({ title: 'Appendix' });
  pres.addSlide({ sectionTitle: 'Appendix' });
  assert.throws(() => pres.addSlide({ sectionTitle: 'Body' }), refusal('SECTION_ORDER', 'pres.addSlide', 'sectionTitle'));
  const result = await plan();
  assert.deepEqual(result.sections, [{ title: 'Appendix' }]);
  assert.deepEqual(result.slides.map(slide => slide.section), [{ existing: 1, name: 'Body' }, { new: 0 }]);
});

test('slides without a title on a loaded deck with sections', async () => {
  const { pres, plan } = await loaded();
  pres.addSlide();
  pres.addSlide();
  pres.addSection({ title: 'Later', order: 5 });
  pres.addSlide();
  const result = await plan();
  assert.deepEqual(result.sections, [{ title: 'Default-1' }, { title: 'Later' }, { title: 'Default-2' }]);
  assert.deepEqual(result.slides.map(slide => slide.section), [{ new: 0 }, { new: 0 }, { new: 2 }]);
  const taken = deckInfo({ sections: [{ name: 'Default-1', slideCount: 3 }] });
  const other = await loaded(taken);
  assert.throws(() => other.pres.addSlide(), refusal('INVALID_VALUE', 'pres.addSlide', 'sectionTitle'));
  assert.deepEqual((await other.plan()).slides, []);
});

test('a loaded deck without sections keeps unsectioned slides', async () => {
  const { pres, plan } = await loaded(deckInfo({ sections: [] }));
  pres.addSlide();
  pres.addSection({ title: 'A' });
  pres.addSlide({ sectionTitle: 'A' });
  const result = await plan();
  assert.deepEqual(result.sections, [{ title: 'A' }]);
  assert.deepEqual(result.slides.map(slide => slide.section), [null, { new: 0 }]);
});

// ADR-0037 criterion 8: one bundler (esbuild) over the entry. Runs from the
// repo (not the scratch project): esbuild comes from the package's own
// node_modules and the fixture resolves ./pptxgenjs by self-reference, so
// the node export condition is what gets bundled.
test('esbuild bundle of ./pptxgenjs excludes ./template JS and round-trips', async t => {
  const packageDir = dirname(fileURLToPath(new URL('.', import.meta.url)));
  const project = await mkdtemp(join(tmpdir(), 'pptxgenjs-esbuild-'));
  t.after(() => rm(project, { recursive: true, force: true }));
  const result = await build({
    entryPoints: [join(packageDir, 'test', 'bundle-fixture.mjs')],
    bundle: true,
    platform: 'node',
    format: 'esm',
    target: 'es2022',
    metafile: true,
    outfile: join(project, 'dist', 'bundle.mjs'),
  });
  const inputs = Object.keys(result.metafile.inputs);
  assert.ok(inputs.some(input => /(^|\/)src\/pptxgenjs(-node)?\.js$/.test(input)), inputs.join('\n'));
  assert.deepEqual(inputs.filter(input => /(^|\/)src\/(api|prompt|template[^/]*)\.js$/.test(input)), []);
  // The node entry reads the Wasm next to the package; mirror that layout.
  await mkdir(join(project, 'wasm'), { recursive: true });
  await copyFile(join(packageDir, 'wasm', 'ooxml_pptx_wasm_bg.wasm'), join(project, 'wasm', 'ooxml_pptx_wasm_bg.wasm'));
  const { length } = await import(pathToFileURL(join(project, 'dist', 'bundle.mjs')));
  assert.ok(length > 0);
});

// M1 unit 10: addImage and image backgrounds. src/gen-objects.ts:385-470,
// 1142-1176; src/gen-xml.ts:556-628; src/gen-media.ts:54-102.
const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';
const png = 'image/png;base64,' + PNG;

function mediaFixture() {
  const calls = [];
  const PptxGenJS = createPptxGenJS({
    blankDeckInfo,
    build(base, json, compressed, media) {
      const plan = JSON.parse(json);
      verify(plan, schema);
      calls.push({ plan, media });
      return Uint8Array.of(1);
    },
  }, () => new Date('2026-12-26T10:30:00.999+01:00'));
  const pres = new PptxGenJS();
  return { pres, calls, async last() { await pres.write('uint8array'); return calls.at(-1); } };
}

test('addImage records a picture and its media', async () => {
  const { pres, last } = mediaFixture();
  const slide = pres.addSlide();
  slide.addShape('rect', {}).addImage({ data: png });
  slide.addImage({
    data: 'data:' + png, x: '10%', y: 1, w: 2, h: '50%', objectName: 'Logo <1>', altText: 'A logo',
    rotate: 30, flipH: true, flipV: false, transparency: 0,
    shadow: { type: 'outer', blur: 4, offset: 2, angle: 90, opacity: 0.5, color: '#ff0000' },
  });
  const { plan, media } = await last();
  const [shape, first, second] = plan.slides[0].objects;
  assert.equal(shape.kind, 'shape');
  // `Image N` counts images only (src/gen-objects.ts:404); defaults at :395-398,424-427; descr at gen-xml.ts:559.
  assert.deepEqual(first, {
    kind: 'picture', name: 'Image 0', rect: { x: 0, y: 0, cx: 914400, cy: 914400 }, altText: 'preencoded.png', media: 0,
  });
  assert.deepEqual(second, {
    kind: 'picture', name: 'Logo <1>', rect: { x: 914400, y: 914400, cx: 1828800, cy: 2571750 },
    rot: 1800000, flipH: true, altText: 'A logo', media: 0,
    shadow: { outer: { blur: 50800, distance: 25400, direction: 5400000, color: { rgb: 'FF0000' }, alpha: 50000 } },
  });
  // One media entry for both pictures, with the decoded bytes.
  assert.deepEqual(plan.media, [{ kind: 'png', len: media.length }]);
  assert.deepEqual(Buffer.from(media), Buffer.from(PNG, 'base64'));
});

// ADR-0037 M1 additional unit C: src/gen-objects.ts:459 (`transparency || 0`),
// src/gen-xml.ts:581,590 (alphaModFix amt = round((100 - t) * 1000), only when truthy).
test('addImage transparency writes alphaModFix as upstream', async () => {
  const { pres, last } = mediaFixture();
  const slide = pres.addSlide();
  for (const transparency of [50, 100, 33.3333, 0.0001, 0, undefined]) slide.addImage({ data: png, transparency });
  slide.addImage({ data: svg, transparency: 25 });
  const { plan } = await last();
  assert.deepEqual(plan.slides[0].objects.map(o => o.alpha), [50000, 0, 66667, 100000, undefined, undefined, 75000]);
});

test('addImage reads path at write time and shares one item per source', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-media-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const file = join(dir, 'a.JPG');
  const { pres, calls } = mediaFixture();
  const slide = pres.addSlide();
  // Nothing is read before the write (src/gen-media.ts:54).
  slide.addImage({ path: file }).addImage({ path: file, x: 1 });
  await writeFile(file, Buffer.from(PNG, 'base64'));
  await pres.write('uint8array');
  const { plan, media } = calls.at(-1);
  // The bytes are PNG, so they are written as PNG whatever `a.JPG` says: upstream writes the bytes as given
  // (`jpg` is `jpeg`, src/gen-objects.ts:1154); descr is the path (src/gen-xml.ts:559).
  assert.deepEqual(plan.media, [{ kind: 'png', len: media.length }]);
  assert.deepEqual(plan.slides[0].objects.map(o => [o.media, o.altText]), [[0, file], [0, file]]);
  await rm(file);
  await assert.rejects(pres.write('uint8array'), e => e instanceof PptxGenJSCompatError && e.code === 'MEDIA_LOAD' && e.value === file);
});

test('addImage links, falsy sizes and MIME forms follow upstream', async () => {
  const { pres, last } = mediaFixture();
  const slide = pres.addSlide();
  slide.addImage({ data: png, hyperlink: { url: 'https://example.com/', tooltip: 'Go' } });
  slide.addImage({ data: png, hyperlink: { slide: 1 } });
  slide.addImage({ data: 'IMAGE/png;base64,' + PNG, w: null, h: false, x: NaN, y: '' });
  slide.addImage({ data: 'image/PNG;base64,' + PNG, w: NaN });
  slide.addImage({ data: 'base64,' + PNG });
  const { plan } = await last();
  const [a, b, c, d, e] = plan.slides[0].objects;
  assert.deepEqual(a.link, { url: 'https://example.com/', tooltip: 'Go' });
  assert.deepEqual(b.link, { slide: 1 });
  for (const o of [c, d, e]) assert.deepEqual(o.rect, { x: 0, y: 0, cx: 914400, cy: 914400 });
  assert.deepEqual(plan.media, [{ kind: 'png', len: Buffer.from(PNG, 'base64').length }]);
  const bad = (input, option) => assert.throws(() => slide.addImage({ data: png, hyperlink: input }), refusal('INVALID_VALUE', 'slide.addImage', option));
  bad({}, 'hyperlink');
  bad({ url: '' }, 'hyperlink.url');
  bad({ url: 'https://a', slide: 1 }, 'hyperlink');
});

test('addImage refusals record nothing', async () => {
  const { pres, last } = mediaFixture();
  const slide = pres.addSlide().addImage({ data: png });
  const before = JSON.stringify((await last()).plan);
  const fail = (code, option, input) => assert.throws(() => slide.addImage(input), refusal(code, 'slide.addImage', option));
  for (const key of ['placeholder', 'svg']) fail('UNSUPPORTED_OPTION', key, { data: png, [key]: 1 });
  // m1u12: sizing and rounding are supported; their own refusals are in 'addImage sizing and rounding'.
  fail('INVALID_VALUE', 'sizing', { data: png, sizing: 1 });
  fail('INVALID_VALUE', 'rounding', { data: png, rounding: 1 });
  // ImageProps.transparency is a number 0-100 (src/core-interfaces.ts:562-569).
  for (const transparency of [-1, 100.5, '50', NaN, Infinity, true]) fail('INVALID_VALUE', 'transparency', { data: png, transparency });
  fail('INVALID_VALUE', 'data', {});
  fail('INVALID_VALUE', 'path', { data: png, path: 'a.png' });
  fail('INVALID_VALUE', 'data', { data: 'image/png;base64' });
  fail('INVALID_VALUE', 'data', { data: 'image/png;base64,@@@@' });
  fail('INVALID_VALUE', 'data', { data: 'image/png;base64,' + 'A'.repeat(23 * 1024 * 1024) });
  fail('INVALID_VALUE', 'data', { data: 'image/bmp;base64,' + PNG });
  fail('INVALID_VALUE', 'w', { data: 'base64,' + PNG, w: 'x' });
  fail('INVALID_VALUE', 'data', { data: 42 });
  fail('INVALID_VALUE', 'path', { path: 'http://example.test/a.png' });
  fail('INVALID_VALUE', 'path', { path: 'a.webp' });
  fail('INVALID_VALUE', 'objectName', { data: png, objectName: 1 });
  fail('INVALID_VALUE', 'altText', { data: png, altText: 1 });
  fail('INVALID_VALUE', 'rotate', { data: png, rotate: '5' });
  fail('INVALID_VALUE', 'flipH', { data: png, flipH: 1 });
  fail('INVALID_VALUE', 'w', { data: png, w: -1 });
  fail('INVALID_VALUE', 'shadow.angle', { data: png, shadow: { type: 'outer', angle: 400 } });
  assert.throws(() => slide.addImage(), refusal('INVALID_VALUE', 'slide.addImage', 'data'));
  assert.equal(JSON.stringify((await last()).plan), before);
});

const svg = 'image/svg+xml;base64,' + Buffer.from('<svg xmlns="http://www.w3.org/2000/svg"/>').toString('base64');

// src/gen-xml.ts:46-78,593-601 (ImageSizingXml), :611 (rounding).
test('addImage sizing and rounding', async () => {
  const { pres, last } = mediaFixture();
  const slide = pres.addSlide();
  // The image is 2 x 1 inch; the box is the 1 x 1 inch default (w and h of sizing absent: the object's own size).
  const base = { data: png, w: 2, h: 1 };
  slide.addImage({ ...base, sizing: { type: 'cover', w: 1, h: 1 } });
  slide.addImage({ ...base, sizing: { type: 'crop', x: 0.5, y: 0.25, w: 1, h: 0.5 }, rounding: true });
  slide.addImage({ ...base, sizing: { type: 'contain', w: 1, h: 0.5 }, rounding: false });
  slide.addImage({ ...base, sizing: { type: 'cover' } });
  slide.addImage({ ...base, sizing: { type: '' } });
  slide.addImage({ ...base, sizing: null });
  slide.addImage({ ...base, sizing: { type: 'cover', w: '50%', h: '100%' } });
  const [cover, crop, contain, whole, empty, none, percent] = (await last()).plan.slides[0].objects;
  assert.deepEqual([cover.rect.cx, cover.rect.cy, cover.crop], [914400, 914400, { l: 25000, t: 0, r: 25000, b: 0 }]);
  assert.equal(cover.rounding, undefined);
  // crop: l = x / w, r = (w - x - boxW) / w, t = y / h, b = (h - y - boxH) / h
  assert.deepEqual([crop.rect.cx, crop.rect.cy, crop.crop, crop.rounding], [914400, 457200, { l: 25000, t: 25000, r: 25000, b: 25000 }, true]);
  // contain with the image's own ratio needs no crop.
  assert.deepEqual([contain.rect.cx, contain.rect.cy, contain.crop, contain.rounding], [914400, 457200, { l: 0, t: 0, r: 0, b: 0 }, undefined]);
  // A box without w and h is the object's own size (:594-595).
  assert.deepEqual([whole.rect.cx, whole.rect.cy, whole.crop], [1828800, 914400, { l: 0, t: 0, r: 0, b: 0 }]);
  // Without a type nothing is written (:593).
  for (const o of [empty, none]) assert.deepEqual([o.rect.cx, o.crop], [1828800, undefined]);
  // Percentages are of the slide (10 x 5.625 inch): 50% = 4572000, 100% = 5143500 -> box is taller than the image.
  assert.deepEqual([percent.rect.cx, percent.rect.cy], [4572000, 5143500]);
  assert.equal(percent.crop.t, 0);
  assert.equal(percent.crop.l, Math.round(1e5 * 0.5 * (1 - 4572000 / (5143500 / 0.5))));
  // PptxGenJS 4.0.1 src/gen-xml.ts:47-77,599. Cover scales up before trimming.
  const cases = [
    [{ type: 'contain', w: 1, h: 1 }, { l: 0, t: -50000, r: 0, b: -50000 }],
    [{ type: 'contain', w: 4, h: 1 }, { l: -50000, t: 0, r: -50000, b: 0 }],
    [{ type: 'cover', w: 3, h: 2 }, { l: 12500, t: 0, r: 12500, b: 0 }],
    [{ type: 'crop', x: 0, y: 0, w: 3, h: 1 }, { l: 0, t: 0, r: -50000, b: 0 }],
    [{ type: 'crop', y: 0.75, w: 1, h: 0.5 }, { l: 0, t: 75000, r: 50000, b: -25000 }],
    [{ type: 'crop', x: 3, w: 3, h: 2 }, { l: 150000, t: 0, r: -200000, b: -100000 }],
  ];
  for (const [sizing] of cases) slide.addImage({ ...base, sizing });
  assert.deepEqual((await last()).plan.slides[0].objects.slice(-cases.length).map(o => o.crop), cases.map(([, crop]) => crop));
  // The plan crosses the real schema check in mediaFixture.build.
  const before = JSON.stringify((await last()).plan);
  const fail = (code, option, input) => assert.throws(() => slide.addImage({ data: png, w: 2, h: 1, ...input }), refusal(code, 'slide.addImage', option));
  // With a 100000 EMU image each EMU is one crop unit.
  fail('INVALID_VALUE', 'sizing', { w: 100000, sizing: { type: 'crop', w: 2147583649 } });
  fail('INVALID_VALUE', 'sizing', { w: 100000, sizing: { type: 'crop', x: 2147483648, w: 100000 } });
  fail('INVALID_VALUE', 'sizing.type', { sizing: { type: 'zoom' } });
  fail('INVALID_VALUE', 'sizing.w', { sizing: { type: 'cover', w: 'x' } });
  fail('INVALID_VALUE', 'sizing.x', { sizing: { type: 'crop', x: -1, w: 1, h: 1 } });
  fail('UNSUPPORTED_OPTION', 'sizing.z', { sizing: { type: 'cover', z: 1 } });
  fail('INVALID_VALUE', 'sizing', { sizing: [] });
  // Opposite edges reaching 100000 are refused at call time (a 1 x 1 inch image in a 1 EMU box).
  fail('INVALID_VALUE', 'sizing', { w: 1, h: 1, sizing: { type: 'cover', w: 1e-6, h: 1 } });
  fail('INVALID_VALUE', 'rounding', { rounding: 'yes' });
  assert.equal(JSON.stringify((await last()).plan), before);
});

// PR #903 M2: Math.round(1e5 * (l / w)), not Math.round(1e5 * l / w).
test('addImage crop rounds like upstream', async () => {
  const { pres, last } = mediaFixture();
  pres.addSlide().addImage({ data: png, w: 3.2, h: 1, sizing: { type: 'crop', x: 0.23, y: 0, w: 1, h: 1 } });
  assert.equal((await last()).plan.slides[0].objects[0].crop.l, 7187);
});

// src/gen-objects.ts:419-433,462-486; src/gen-media.ts:136-190; src/core-enums.ts:767.
test('addImage svg records the svg and its PNG fallback', async () => {
  const { pres, last } = mediaFixture();
  const slide = pres.addSlide();
  slide.addImage({ data: svg, x: 1, y: 1, w: 2, h: 2, altText: 'Vector', rounding: true, sizing: { type: 'cover', w: 1, h: 1 } });
  slide.addImage({ data: svg });
  slide.addImage({ data: png });
  const { plan, media } = await last();
  const [first, second, third] = plan.slides[0].objects;
  const bytes = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg"/>');
  // One svg item and one fallback per distinct svg; no upstream-style duplicate of the PNG.
  assert.deepEqual(plan.media, [
    { kind: 'svg', len: bytes.length }, { kind: 'png', len: IMG_BROKEN.length }, { kind: 'png', len: Buffer.from(PNG, 'base64').length },
  ]);
  assert.deepEqual([first.svg, first.media, second.svg, second.media, third.svg, third.media], [0, 1, 0, 1, undefined, 2]);
  assert.equal(first.rounding, true);
  assert.deepEqual(Buffer.from(media), Buffer.concat([bytes, IMG_BROKEN, Buffer.from(PNG, 'base64')]));
  // The fixed upstream PNG: 100 x 119.
  assert.deepEqual([...IMG_BROKEN.slice(0, 8)], [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
  assert.deepEqual([new DataView(IMG_BROKEN.buffer).getUint32(16), new DataView(IMG_BROKEN.buffer).getUint32(20)], [100, 119]);
  // path form: the extension decides (src/gen-objects.ts:407-417).
  const dir = await mkdtemp(join(tmpdir(), 'pptxgenjs-svg-'));
  try {
    const file = join(dir, 'a.SVG');
    await writeFile(file, bytes);
    const again = mediaFixture();
    again.pres.addSlide().addImage({ path: file });
    const call = await again.last();
    assert.deepEqual(call.plan.media.map(m => m.kind), ['svg', 'png']);
    assert.equal(call.plan.slides[0].objects[0].altText, file);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test('addImage svg is rasterized only after the build accepted it, and only with a DOM', async t => {
  const rendered = [];
  globalThis.Image = class {
    width = 10; height = 20;
    set src(value) { rendered.push(value); queueMicrotask(() => this.onload()); }
  };
  globalThis.document = { createElement: () => ({ getContext: () => ({ drawImage() {} }), toDataURL: type => (rendered.push(type), 'data:image/png;base64,' + PNG) }) };
  t.after(() => { delete globalThis.Image; delete globalThis.document; });
  const calls = [];
  let refuse = false;
  const PptxGenJS = createPptxGenJS({
    blankDeckInfo,
    build(base, json, compressed, media) {
      calls.push({ plan: JSON.parse(json), media });
      if (refuse) throw Object.assign(new Error('refused'), { code: 'UnsupportedImage', path: '/slides/0/objects/0/svg' });
      return Uint8Array.of(1);
    },
  }, () => new Date(0));
  const pres = new PptxGenJS();
  pres.addSlide().addImage({ data: svg });
  // Rust refuses first: nothing is rendered, and there is no second build.
  refuse = true;
  await assert.rejects(pres.write('uint8array'), e => e.code === 'BUILD' && e.rustCode === 'UnsupportedImage');
  assert.equal(rendered.length, 0);
  assert.equal(calls.length, 1);
  // Accepted: the second build carries the rendered PNG in place of IMG_BROKEN.
  refuse = false;
  calls.length = 0;
  await pres.write('uint8array');
  assert.equal(calls.length, 2);
  assert.ok(rendered[0].startsWith('data:image/svg+xml;base64,'));
  assert.deepEqual(calls[0].plan.media[1], { kind: 'png', len: IMG_BROKEN.length });
  assert.deepEqual(calls[1].plan.media[1], { kind: 'png', len: Buffer.from(PNG, 'base64').length });
  assert.deepEqual(Buffer.from(calls[1].media).subarray(-Buffer.from(PNG, 'base64').length), Buffer.from(PNG, 'base64'));
});

test('addImage svg fallback rejects zero dimensions and empty canvas output before rebuilding', async t => {
  let width, height, canvases = 0;
  globalThis.Image = class {
    set src(value) { this.width = width; this.height = height; this.onload(); }
  };
  globalThis.document = { createElement() {
    canvases++;
    return { getContext: () => ({ drawImage() {} }), toDataURL: () => 'data:,' };
  } };
  t.after(() => { delete globalThis.Image; delete globalThis.document; });
  for ([width, height] of [[0, 1], [1, 0], [1, 1]]) {
    const { pres, calls } = mediaFixture();
    pres.addSlide().addImage({ data: svg });
    await assert.rejects(pres.write('uint8array'), { code: 'MEDIA_LOAD' });
    assert.equal(calls.length, 1);
    assert.equal(canvases, width * height);
  }
});

test('addImage svg fallback build errors identify the original SVG', async t => {
  globalThis.Image = class {
    width = 1; height = 1;
    set src(value) { this.onload(); }
  };
  globalThis.document = { createElement: () => ({
    getContext: () => ({ drawImage() {} }), toDataURL: () => 'data:image/png;base64,' + PNG,
  }) };
  t.after(() => { delete globalThis.Image; delete globalThis.document; });
  for (const [field, code] of [['kind', 'MediaKindMismatch'], ['len', 'ValueOutOfRange']]) {
    const path = '/media/1/' + field;
    let builds = 0;
    const PptxGenJS = createPptxGenJS({
      blankDeckInfo,
      build() {
        if (++builds === 2) throw { code, path, message: 'refused' };
        return Uint8Array.of(1);
      },
    }, () => new Date(0));
    const pres = new PptxGenJS();
    pres.addSlide().addImage({ data: svg });
    await assert.rejects(pres.write('uint8array'), {
      code: 'BUILD', rustCode: code, path, source: 'data:' + svg.split(',')[1].slice(0, 32),
    });
  }
});

test('addImage svg keeps IMG_BROKEN without a DOM (Node)', async () => {
  const { pres, calls, last } = mediaFixture();
  pres.addSlide().addImage({ data: svg });
  await last();
  assert.equal(calls.length, 1);
  assert.deepEqual(Buffer.from(calls[0].media).subarray(-IMG_BROKEN.length), Buffer.from(IMG_BROKEN));
});

test('slide background image', async () => {
  const { pres, last } = mediaFixture();
  const slide = pres.addSlide();
  slide.background = { data: png };
  assert.deepEqual(slide.background, { data: png });
  const { plan, media } = await last();
  assert.deepEqual(plan.slides[0].background, { image: { media: 0 } });
  assert.deepEqual(plan.media, [{ kind: 'png', len: media.length }]);
  // An image wins over a colour upstream (src/gen-xml.ts:90-93); ours refuses the pair.
  for (const key of ['color', 'transparency']) {
    assert.throws(() => { slide.background = { data: png, [key]: key === 'color' ? 'FF0000' : 10 }; },
      refusal('INVALID_VALUE', 'slide.background', key));
  }
  assert.throws(() => { slide.background = { data: 'image/svg+xml;base64,PHN2Zy8+' }; },
    refusal('UNSUPPORTED_OPTION', 'slide.background', 'data'));
  assert.throws(() => { slide.background = { data: png, path: 'a.png' }; }, refusal('INVALID_VALUE', 'slide.background', 'path'));
  assert.deepEqual(slide.background, { data: png });
  slide.background = null;
  assert.equal((await last()).plan.media, undefined);
});

// src/gen-objects.ts:714-715,1211-1228; src/gen-xml.ts:414-419
test('shape hyperlinks keep url or slide with tooltip', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  slide.addShape('rect', { hyperlink: { url: 'https://example.com/a?b=c&d', tooltip: 'Visit' } });
  slide.addShape('ellipse', { hyperlink: { slide: 2 } });
  const [url, jump] = (await plan()).slides[0].objects;
  assert.deepEqual(url.link, { url: 'https://example.com/a?b=c&d', tooltip: 'Visit' });
  assert.deepEqual(jump.link, { slide: 2 });
  assert.ok(!Object.hasOwn(jump.link, 'tooltip'));
});

// src/gen-objects.ts:1211-1228; src/gen-xml.ts:975-977,1003-1022
test('run hyperlinks default to single underline', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addText([
    { text: 'Docs', options: { hyperlink: { url: 'https://example.com/docs', tooltip: 'Read' } } },
    { text: 'Next', options: { hyperlink: { slide: 2 } } },
    { text: 'Styled', options: { hyperlink: { url: 'https://example.com' }, underline: { style: 'dbl' }, color: 'EE40EE' } },
    { text: 'Flat', options: { hyperlink: { url: 'https://example.com' }, underline: false } },
  ]);
  const runs = (await plan()).slides[0].objects[0].paragraphs[0].runs;
  assert.deepEqual(runs.map(r => [r.text, r.link, r.u]), [
    ['Docs', { url: 'https://example.com/docs', tooltip: 'Read' }, 'sng'],
    ['Next', { slide: 2 }, 'sng'],
    ['Styled', { url: 'https://example.com' }, 'dbl'],
    ['Flat', { url: 'https://example.com' }, 'sng'],
  ]);
  assert.deepEqual(runs[2].color, { rgb: 'EE40EE' });
});

// src/gen-xml.ts:414-419; src/slide.ts:242. A top-level addText hyperlink is
// the shape's link; string text takes the top-level options as its run
// options, so its run is linked and underlined too (src/gen-xml.ts:975-977,
// 1003-1012). Array items do not inherit it (upstream writes a corrupt
// rIdundefined there).
test('top-level addText hyperlink links the shape and a string text run', async () => {
  const obj = await text({ hyperlink: { slide: 1, tooltip: 'Top' } }, 'Title');
  assert.deepEqual(obj.link, { slide: 1, tooltip: 'Top' });
  assert.deepEqual(obj.paragraphs[0].runs[0].link, { slide: 1, tooltip: 'Top' });
  assert.equal(obj.paragraphs[0].runs[0].u, 'sng');
  const styled = await text({ hyperlink: { url: 'https://example.com/' }, underline: { style: 'dbl' } }, 7);
  assert.deepEqual(styled.paragraphs[0].runs.map(r => [r.text, r.link, r.u]), [['7', { url: 'https://example.com/' }, 'dbl']]);
  // m2 of PR #975: empty text writes no run, also with the inherited link (src/gen-xml.ts:1065,1211-1222).
  for (const value of ['', 0]) assert.deepEqual((await text({ hyperlink: { url: 'https://example.com/' } }, value)).paragraphs[0].runs, []);
  assert.deepEqual((await text({ hyperlink: { slide: 1 } }, 'a\n\nb')).paragraphs.map(p => p.runs.map(r => r.text)), [['a'], [], ['b']]);
  const array = await text({ hyperlink: { slide: 1 } }, [{ text: 'a' }, { text: 'b', options: { bold: true } }]);
  assert.deepEqual(array.link, { slide: 1 });
  assert.ok(array.paragraphs[0].runs.every(r => !Object.hasOwn(r, 'link') && !r.u));
});

// src/slide.ts:242; src/gen-xml.ts:1065,1211-1222. Empty text and numeric
// zero are dropped, but a linked empty run is kept so Rust validates the
// target (LinkSlideNotFound for an out-of-range slide).
test('linked empty runs are kept for Rust validation', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addText([
    { text: '', options: { hyperlink: { slide: 99 } } },
    { text: 0, options: { hyperlink: { url: 'https://example.com/zero' } } },
    { text: '' },
    { text: 0 },
  ]);
  const runs = (await plan()).slides[0].objects[0].paragraphs[0].runs;
  assert.deepEqual(runs.map(r => [r.text, r.link, r.u]), [
    ['', { slide: 99 }, 'sng'],
    ['', { url: 'https://example.com/zero' }, 'sng'],
  ]);
});

// src/gen-objects.ts:507,1212-1216; src/gen-xml.ts:1004-1005
test('hyperlink refusals record nothing', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  const before = await plan();
  const cases = [
    ['https://example.com', 'INVALID_VALUE', 'hyperlink.'],
    [null, 'INVALID_VALUE', 'hyperlink.'],
    [[], 'INVALID_VALUE', 'hyperlink.'],
    [{}, 'INVALID_VALUE', 'hyperlink'],
    [{ tooltip: 'x' }, 'INVALID_VALUE', 'hyperlink'],
    [{ url: 'https://example.com', slide: 1 }, 'INVALID_VALUE', 'hyperlink'],
    [{ url: '' }, 'INVALID_VALUE', 'hyperlink.url'],
    [{ url: 7 }, 'INVALID_VALUE', 'hyperlink.url'],
    [{ slide: 0 }, 'INVALID_VALUE', 'hyperlink.slide'],
    [{ slide: -1 }, 'INVALID_VALUE', 'hyperlink.slide'],
    [{ slide: 1.5 }, 'INVALID_VALUE', 'hyperlink.slide'],
    [{ slide: '2' }, 'INVALID_VALUE', 'hyperlink.slide'],
    [{ url: 'https://example.com', tooltip: 7 }, 'INVALID_VALUE', 'hyperlink.tooltip'],
    [{ url: 'https://example.com', target: '_blank' }, 'UNSUPPORTED_OPTION', 'hyperlink.target'],
  ];
  for (const [hyperlink, code, option] of cases) {
    assert.throws(() => slide.addShape('rect', { hyperlink }), refusal(code, 'slide.addShape', option));
    assert.throws(() => slide.addText([{ text: 'bad', options: { hyperlink } }]),
      refusal(code, 'slide.addText', option.replace('hyperlink', 'text[0].options.hyperlink')));
  }
  assert.deepEqual(await plan(), before);
});

// Review m1/m2 of #861.
test('a title repeated among existing sections resolves to the first one', async () => {
  const { pres, plan } = await loaded(deckInfo({ sections: [{ name: 'A', slideCount: 1 }, { name: 'B', slideCount: 1 }, { name: 'A', slideCount: 1 }] }));
  assert.throws(() => pres.addSlide({ sectionTitle: 'A' }), refusal('SECTION_ORDER', 'pres.addSlide', 'sectionTitle'));
  assert.deepEqual((await plan()).slides, []);
  assert.throws(() => pres.addSlide({ sectionTitle: 'B' }), refusal('SECTION_ORDER', 'pres.addSlide', 'sectionTitle'));
});

test('a name whose type selector is ambiguous is refused at the call', async () => {
  const twins = deckInfo();
  twins.masters[0].layouts[0].placeholders = [holder('Left', 'body'), holder('Right', 'body'), holder('Solo', 'title')];
  const { pres } = await loaded(twins);
  const slide = pres.addSlide({ layoutPart: part(1) });
  assert.throws(() => slide.addText('x', { placeholder: 'Left' }), refusal('AMBIGUOUS', 'slide.addText', 'placeholder'));
  slide.addText('ok', { placeholder: 'Solo' });
});

// src/pptxgen.ts:119-128,750: the layout keeps the presLayout object of its definition, and `layout =`
// swaps in a new one, so '50%' and inch values resolve against the size at definition time
// (src/gen-xml.ts:109,136-139; slideNumber src/gen-xml.ts:710). src/pptxgen.ts:745 throws on a falsy
// title; a duplicate one is silently shadowed (src/pptxgen.ts:671-674) and only an object's first key
// is read (src/gen-objects.ts:68-74): both refused here.
test('defineSlideMaster snapshots size and refuses invalid definitions atomically', async () => {
  const { pres, plan } = fixture();
  pres.layout = 'LAYOUT_WIDE';
  const slot = { placeholder: { options: { name: 'body', type: 'body', w: '50%', h: 1 }, text: 'Prompt' } };
  pres.defineSlideMaster({ title: 'A', background: { color: 'ABCDEF' }, slideNumber: { x: 1, y: 2 },
    objects: [{ rect: { w: '50%', h: 1 } }, { line: { w: 1, h: 1 } }, { text: { text: 'Fixed' } }, slot] });
  pres.layout = 'LAYOUT_4x3';
  pres.addSlide({ masterName: 'A' }).addText('Value', { placeholder: 'body' });
  const before = await plan();
  const [layout] = before.layouts;
  assert.equal(layout.placeholders[0].rect.cx, 6096000);
  assert.equal(layout.objects[0].rect.cx, 6096000);
  assert.equal(layout.objects[1].geometry.preset, 'line');
  assert.equal(layout.objects[2].paragraphs[0].runs[0].text, 'Fixed');
  assert.equal(layout.background.solid.rgb, 'ABCDEF');
  assert.equal(layout.slideNumber.rect.x, 914400);
  assert.deepEqual(before.slides[0].layout, { defined: 0 });
  for (const title of ['A', 'Blank', '']) assert.throws(() => pres.defineSlideMaster({ title }), { code: 'INVALID_VALUE' });
  for (const objects of [[slot, slot], [{ chart: {} }], [{ text: { text: 'x', extra: true } }]]) {
    assert.throws(() => pres.defineSlideMaster({ title: 'B', objects }), { code: objects[0] === slot ? 'INVALID_VALUE' : 'UNSUPPORTED_OPTION' });
  }
  assert.deepEqual(await plan(), before);
});

// src/gen-objects.ts:67-83 and src/core-enums.ts:723-730,744-752: master object keys and placeholder
// types. Upstream ignores an unknown masterName (src/pptxgen.ts:671-674), unknown keys and types, and
// matches slots by name only (src/gen-objects.ts:1022-1026, src/gen-xml.ts:122-131); here they fail closed.
test('master object keys, placeholder kinds and session references fail closed', async () => {
  const { pres, plan } = fixture();
  const slot = (name, type) => ({ placeholder: { options: { name, type } } });
  pres.defineSlideMaster({ title: 'One', objects: [slot('a', 'body'), slot('b', 'body')] });
  pres.defineSlideMaster({ title: 'Two', objects: ['title', 'pic', 'chart', 'tbl', 'media'].map(k => slot(k, k)) });
  const slide = pres.addSlide({ masterName: 'One' });
  assert.throws(() => slide.addText('bad', { placeholder: { type: 'body' } }), { code: 'AMBIGUOUS' });
  slide.addText('ok', { placeholder: 'b' });
  pres.addSlide({ masterName: 'Two' });
  const before = await plan();
  assert.deepEqual(before.slides[1].layout, { defined: 1 });
  assert.deepEqual(before.slides[0].objects[0].placeholder, { name: 'b' });
  assert.throws(() => pres.addSlide({ masterName: 'unknown' }), { code: 'NOT_FOUND' });
  for (const objects of [null, [{}], [{ rect: {}, line: {} }], [slot('', 'body')], [slot('a', 'unknown')],
    [slot('x', 'title'), slot('y', 'title')], [{ text: { text: 2 } }]]) {
    assert.throws(() => pres.defineSlideMaster({ title: 'Bad', objects }), { code: 'INVALID_VALUE' });
  }
  for (const extra of [{ bkgd: 'FFFFFF' }, { objects: [{ text: { options: { placeholder: 'a' } } }] },
    { objects: [{ rect: { hyperlink: { url: 'https://example.org' } } }] },
    { objects: [{ placeholder: { options: { name: 'x', extra: 1 } } }] }]) {
    assert.throws(() => pres.defineSlideMaster({ title: 'Bad', ...extra }), { code: 'UNSUPPORTED_OPTION' });
  }
  assert.deepEqual(await plan(), before);
});

// src/pptxgen.ts:743 deep-clones the definition; slides inherit its slideNumber (src/pptxgen.ts:756,
// src/slide.ts:77) and the setter replaces it, null included (src/slide.ts:146-153). Upstream slot idx
// is 100 + object index (src/gen-objects.ts:82); selectors here use ADR-0036's indices from 10.
test('defineSlideMaster keeps inherited options separate from explicit null and resolves idx aliases', async () => {
  const { pres, plan } = fixture();
  const slideNumber = { x: '50%', margin: [1, 2, 3, 4] };
  pres.defineSlideMaster({ title: 'Slots', slideNumber, objects: ['title', 'body', 'body'].map((type, i) =>
    ({ placeholder: { options: { name: 'slot' + i, type, w: 1, h: 1 } } })) });
  slideNumber.margin[0] = 9;
  const first = pres.addSlide({ masterName: 'Slots' });
  assert.equal(first.slideNumber.margin[0], 1);
  assert.ok(Object.isFrozen(first.slideNumber.margin));
  first.addText('One', { placeholder: { type: 'body', idx: 10 } });
  assert.throws(() => first.addText('Again', { placeholder: 'slot1' }));
  first.addText('Two', { placeholder: { idx: 11 } });
  pres.addSlide({ masterName: 'Slots' }).slideNumber = null;
  const { slides } = await plan();
  assert.equal(Object.hasOwn(slides[0], 'slideNumber'), false);
  assert.equal(slides[1].slideNumber, null);
});

// src/gen-objects.ts:76-83,1022-1026: upstream builds every slot as text and fills a pic, chart, tbl or
// media slot with text all the same (its type is written at src/gen-xml.ts:1359-1366); refused here.
test('addText refuses non-text master slots without recording an object', async () => {
  const { pres, plan } = fixture();
  const kinds = ['pic', 'chart', 'tbl', 'media'];
  pres.defineSlideMaster({ title: 'Media', objects: kinds.map(type =>
    ({ placeholder: { options: { type, name: type } } })) });
  const slide = pres.addSlide({ masterName: 'Media' });
  const before = await plan();
  for (const [i, type] of kinds.entries()) {
    for (const placeholder of [type, { type, idx: 10 + i }, { idx: 10 + i }]) {
      assert.throws(() => slide.addText('bad', { placeholder }), { code: 'UNSUPPORTED_OPTION' });
    }
  }
  assert.deepEqual(await plan(), before);
});

// ADR-0037 M2 setup unit. Values from PptxGenJS 4.0.1 on the default layout: src/pptxgen.ts:748
// keeps `margin` (TRBL inches) on the layout; addTable's default width subtracts its right and left
// sides (src/gen-objects.ts:859-864,903) and autoPage its top and bottom (src/gen-tables.ts:189-213,
// 243-246; later pages start at the top margin, src/gen-objects.ts:970).
test('defineSlideMaster margin sets the default table width and the autoPage area', async () => {
  const { pres, plan } = fixture();
  pres.defineSlideMaster({ title: 'M', margin: [1.5, 1, 1, 1.5] });
  pres.defineSlideMaster({ title: 'N', margin: 0.75 });
  pres.addSlide({ masterName: 'M' }).addTable([['a', 'b']]);
  pres.addSlide({ masterName: 'N' }).addTable([['a', 'b']]);
  pres.addSlide().addTable([['a', 'b']]);
  pres.addSlide({ masterName: 'M' }).addTable([...'ABCDEFGHIJKLMNOPQRSTUVWXYZ'].map(c => [c]),
    { autoPage: true, margin: 0, w: 1, fontSize: 20 });
  const { slides } = await plan();
  const table = slide => slide.objects.find(o => o.rows);
  assert.deepEqual(slides.slice(0, 3).map(s => [table(s).rect.cx, table(s).grid]),
    [[6400800, [3200400, 3200400]], [7315200, [3657600, 3657600]], [8229600, [4114800, 4114800]]]);
  assert.deepEqual(slides.slice(3).map(pageRows), ['ABCDEFGHIJKL', 'MNOPQRSTU', 'VWXYZ'].map(p => [...p]));
  assert.deepEqual(slides.slice(3).map(s => table(s).rect.y), [457200, 1371600, 1371600]);
  // src/pptxgen.ts:748: upstream silently replaces a falsy margin with the default (§5: refused).
  for (const margin of [0, [1, 2, 3], [0, 0, 0, -1], [0, 0, 0, 57], '1', [0, 0, 0, '1'], NaN]) {
    assert.throws(() => pres.defineSlideMaster({ title: 'Bad', margin }), refusal('INVALID_VALUE', 'pres.defineSlideMaster', 'margin'));
  }
});

// src/gen-objects.ts:1154: the deprecated `background.fill` becomes the colour.
test('defineSlideMaster background.fill is the background colour', async () => {
  const { pres, plan } = fixture();
  pres.defineSlideMaster({ title: 'F', background: { fill: 'F1F1F1', transparency: 50 } });
  assert.deepEqual((await plan()).layouts[0].background, { solid: { rgb: 'F1F1F1', alpha: 50000 } });
  assert.throws(() => pres.defineSlideMaster({ title: 'G', background: { fill: 'F1F1F1', color: '000000' } }),
    refusal('INVALID_VALUE', 'pres.defineSlideMaster', 'background.color'));
  assert.throws(() => pres.defineSlideMaster({ title: 'G', background: { fill: 'nope' } }), { code: 'INVALID_VALUE' });
});

// src/gen-objects.ts:76-83,1021-1026; src/gen-xml.ts:1122-1125,1174; src/pptxgen.ts:495-498.
test('defineSlideMaster placeholder style: the prompt format, and text in the slot takes over the options', async () => {
  const { pres, plan } = fixture();
  pres.defineSlideMaster({ title: 'S', objects: [
    { placeholder: { text: 'Prompt', options: { name: 'head', type: 'title', x: 1, y: 1, w: 4, h: 1,
      align: 'center', valign: 'middle', margin: 5, color: '404040', fontSize: 28, fontFace: 'Arial' } } },
    { placeholder: { options: { name: 'body', x: 1, y: 2, w: 4, h: 3, fontSize: 18 } } },
    { placeholder: { options: { name: 'plain', x: 1, y: 5, w: 4, h: 1 } } },
  ] });
  const slide = pres.addSlide({ masterName: 'S' });
  slide.addText('Hello', { placeholder: 'head', bold: true });
  const first = await plan();
  const [head, body, plain] = first.layouts[0].placeholders;
  // The layout keeps the prompt's paragraph and run format only (no valign, no margin).
  assert.equal(head.paragraphs[0].align, 'ctr');
  assert.deepEqual(head.paragraphs[0].runs.map(r => [r.text, r.sz, r.color, r.font]), [['Prompt', 2800, { rgb: '404040' }, 'Arial']]);
  assert.deepEqual(body.paragraphs[0].runs, []);
  assert.equal(body.paragraphs[0].endPara.sz, 1800);
  assert.equal(plain.paragraphs, undefined);
  const [text, ...empty] = first.slides[0].objects;
  // The text takes the slot's options.
  assert.deepEqual(text.rect, head.rect);
  assert.deepEqual([text.geometry, text.fill, text.line], [{ preset: 'rect' }, { none: true }, {}]);
  assert.deepEqual(text.body, { anchor: 'ctr', wrap: 'square', insets: [63500, 63500, 63500, 63500] });
  assert.deepEqual(text.paragraphs[0].runs.map(r => [r.text, r.sz, r.color, r.font, r.b]), [['Hello', 2800, { rgb: '404040' }, 'Arial', true]]);
  // Slots the slide left empty get empty text at export, once per write.
  assert.deepEqual(empty.map(o => [o.placeholder, o.paragraphs.map(p => p.runs.length), o.paragraphs[0].endPara.sz]),
    [[{ name: 'body' }, [0], 1800], [{ name: 'plain' }, [0], undefined]]);
  assert.deepEqual(await plan(), first);
  // A.3 also carries cleanOpts' bullet, objectName, lineSpacing and lineSpacingMultiple of the
  // slot (src/gen-objects.ts:1017-1019,1032,1061-1063): upstream drops the caller's silently,
  // and a style key the slot sets (PR #988 round 1 M1). Refused, nothing recorded.
  const other = pres.addSlide({ masterName: 'S' });
  const before = await plan();
  for (const [placeholder, key, value] of [['body', 'bullet', true], ['body', 'lineSpacing', 40],
    ['body', 'lineSpacingMultiple', 2], ['body', 'objectName', 'Mine'], ['body', 'fontSize', 20],
    ['head', 'color', 'FF0000'], ['plain', 'bullet', false]]) {
    assert.throws(() => other.addText('x', { placeholder, [key]: value }), refusal('UNSUPPORTED_OPTION', 'slide.addText', key));
  }
  assert.deepEqual(await plan(), before);
  // Run options are not merged: a run's own bullet and spacing stay.
  other.addText([{ text: 'a', options: { bullet: true, lineSpacing: 40 } }], { placeholder: 'body', color: '00FF00' });
  const [, runs] = (await plan()).slides.map(s => s.objects.find(o => o.placeholder?.name === 'body'));
  assert.ok(runs.paragraphs[0].bullet?.char);
  assert.deepEqual(runs.paragraphs[0].lineSpacing, { points: 4000 });
  const last = await plan();
  for (const options of [{ name: 'x', color: 'nope' }, { name: 'x', fontSize: -1 }, { name: 'x', valign: 'up' },
    { name: 'x', align: 1 }, { name: 'x', margin: [1, 2, 3, 4, 5] }, { name: 'x', fontFace: 3 }]) {
    assert.throws(() => pres.defineSlideMaster({ title: 'Bad', objects: [{ placeholder: { options } }] }), { code: 'INVALID_VALUE' });
  }
  assert.deepEqual(await plan(), last);
});

// src/gen-tables.ts:55-63,117-128: autoPage writes a cell's trimmed text.
test('autoPage trims a single-line cell as upstream rebuilds it from words', async () => {
  // src/gen-tables.ts:56-60,81-92: the whole string, then each run without a line break (PR #988 round 1 M2).
  const cells = [' A B ', { text: ' C' }, '  x\ny  ', 'D\n E ', '  ',
    { text: [{ text: 'Acc' }, { text: ' Col ', options: { bold: true } }] },
    { text: [{ text: 'Acc ' }, { text: ' Col' }] }, { text: [{ text: ' p\n q ' }] }];
  for (const [autoPage, texts] of [
    [true, ['A B', 'C', 'x\ny', 'D\n E', '  ', 'Acc|Col', 'Acc|Col', ' p\n q ']],
    [false, [' A B ', ' C', '  x\ny  ', 'D\n E ', '  ', 'Acc| Col ', 'Acc | Col', ' p\n q ']],
  ]) {
    const { pres, plan } = fixture();
    pres.addSlide().addTable([cells], { autoPage });
    const [row] = (await plan()).slides[0].objects[0].rows;
    assert.deepEqual(row.cells.map(c => c.paragraphs.map(p => p.runs.map(r => r.text).join('|')).join('\n')), texts);
  }
});

// src/pptxgen.ts:343-379: an upstream presentation always has its own master; only `load` can lack one.
test('defineSlideMaster on a loaded deck without a master raises a compat error (PR #877 m1)', async () => {
  const { pres } = await loaded(deckInfo({ masters: [] }));
  assert.throws(() => pres.defineSlideMaster({ title: 'A' }), { name: 'PptxGenJSCompatError', code: 'NOT_FOUND' });
});

// src/gen-xml.ts:168-171,204 (grid from w and colspans), 226-255 (span merge cells), 259-268 (rowH,
// else h split over rows; getSmartParseNumber takes 100 or more as EMU for the frame, src/gen-utils.ts:25-29,
// but inch2Emu only above 100, src/gen-utils.ts:77, so h: 100 splits as 100 inches), 302-304 (cell
// inherits table style), 306-308 (valign), 320-335 (margin of 1 or more is points), 1292-1296 (runs
// inherit cell options); src/gen-xml.ts:975-976 (a link underlines). Known difference: the linked run
// keeps the table colour, which upstream filters (src/gen-xml.ts:1292).
test('M2 table spans, inherited style, coordinates and linked runs', async () => {
  const t = await table([[{ text: [
    { text: 'one', options: { bold: true, hyperlink: { slide: 2 }, breakLine: true } },
    { text: 'two', options: { italic: true, fontSize: 18 } },
  ], options: { colspan: 2, rowspan: 2, fill: 'accent1', valign: 'bottom', fontFace: 'Arial' } }, 'a'], ['b']],
  { w: 6, h: 2, rowH: [0.25, 150], fill: { color: 'ABCDEF' }, valign: 'middle', align: 'justify',
    fontSize: 14, fontFace: 'Calibri', color: '123456', margin: [1, 2, 3, 4], border: { pt: 1, color: '000000' } });
  assert.deepEqual(t.grid, [1828800, 1828800, 1828800]);
  assert.deepEqual(t.rowHeights, [228600, 150]);
  assert.deepEqual([t.rect.cx, t.rect.cy], [5486400, 1828800]);
  const [a, b] = t.rows[0].cells;
  assert.deepEqual([a.colspan, a.rowspan, a.anchor, a.fill], [2, 2, 'b', { scheme: 'accent1' }]);
  assert.deepEqual([b.anchor, b.fill, b.margins, b.paragraphs[0].align], ['ctr', { rgb: 'ABCDEF' }, [50800, 12700, 25400, 38100], 'just']);
  assert.equal(b.borders.bottom.w, 12700);
  assert.deepEqual(a.paragraphs.map(p => p.runs[0]), [
    { text: 'one', font: 'Arial', sz: 1400, b: true, link: { slide: 2 }, u: 'sng', color: { rgb: '123456' } },
    { text: 'two', font: 'Arial', sz: 1800, i: true, color: { rgb: '123456' } },
  ]);
  assert.equal(b.paragraphs[0].runs[0].font, 'Calibri');
  const linked = await table([[{ text: 'url', options: { hyperlink: { url: 'https://example.org' },
    border: [{ type: 'none' }, null, null, null] } }]], { colW: 9, rowH: 1 });
  assert.deepEqual(linked.grid, [8229600]);
  assert.deepEqual(linked.rowHeights, [914400]);
  assert.equal(linked.rows[0].cells[0].borders.top, null);
  assert.deepEqual(linked.rows[0].cells[0].paragraphs[0].runs[0], {
    text: 'url', sz: 1200, u: 'sng', link: { url: 'https://example.org' },
  });
  const boundary = await table([['a']], { h: 100 });
  assert.equal(boundary.rect.cy, 100);
  assert.deepEqual(boundary.rowHeights, [91440000]);
  assert.deepEqual((await table([['a'], ['b']], { h: 3 })).rowHeights, [1371600, 1371600]);
});

// Upstream validates none of these: spans are expanded as given (src/gen-xml.ts:226-255), missing
// rowH entries fall back (src/gen-xml.ts:261-262), bad colours become 000000 (src/gen-utils.ts:139-154),
// h: 0 writes a 914400 frame (src/gen-xml.ts:180-181) and an unknown valign passes through
// (src/gen-xml.ts:306-308). Refused here.
test('M2 rejects overlapping spans, missing cells and invalid defaults before recording', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  const before = await plan();
  const span = { text: 'a', options: { rowspan: 2 } };
  for (const [rows, opts, path] of [
    [Array(1001).fill(['a']), {}, 'rows'],
    [[[{ text: 'a', options: { colspan: 1001 } }]], {}, 'rows[0][0].options.colspan'],
    [[[{ text: 'a', options: { rowspan: 1.5 } }]], {}, 'rows[0][0].options.rowspan'],
    [[['a']], { colW: -1 }, 'colW'],
    [[['a']], { rowH: Array(1) }, 'rowH[0]'],
    [[['a']], { margin: [1, 2, -1, 0] }, 'margin'],
    [[['a']], { fill: { color: 'red' } }, 'fill.color'],
    [[['a']], { hyperlink: { slide: 0 } }, 'hyperlink.slide'],
    [[[span]], {}, 'rows[0][0].options.rowspan'],
    [[['a', span], [{ text: 'b', options: { colspan: 2 } }]], {}, 'rows[1][0].options.colspan'],
    [[['a'], []], {}, 'rows[1]'],
    [[['a']], { rowH: [1, 2] }, 'rowH'],
    [[['a']], { rowH: -1 }, 'rowH'],
    [[['a']], { h: 2147483648 }, 'h'],
    [[['a']], { h: 0 }, 'h'],
    [[['a']], { w: -1 }, 'w'],
    [[['a']], { valign: 'left' }, 'valign'],
  ]) assert.throws(() => slide.addTable(rows, opts), refusal('INVALID_VALUE', 'slide.addTable', path));
  assert.throws(() => slide.addTable([[{ text: [{ text: 'a', options: { glow: true } }] }]]),
    refusal('UNSUPPORTED_OPTION', 'slide.addTable', 'rows[0][0].text[0].options.glow'));
  assert.deepEqual(await plan(), before);
});

// src/gen-xml.ts:192-201 (colW array sets the grid, w the frame), 302-304 and 1292-1296 (table and cell
// options reach each run); src/gen-utils.ts:32-34 ('50%').
test('table defaults apply to each run and explicit sizes leave the grid independent', async () => {
  const t = await table([[{ text: [{ text: 'A' }, { text: 'B', options: { color: 'FFFFFF' } }] }]],
    { colW: [3], w: '50%', h: '50%', fontSize: 16, bold: true, italic: false, underline: { style: 'dbl' }, valign: 'top' });
  assert.deepEqual([t.rect.cx, t.rect.cy], [6096000, 3429000]);
  assert.deepEqual(t.grid, [2743200]);
  const cell = t.rows[0].cells[0];
  assert.equal(cell.anchor, 't');
  const format = { color: { rgb: '000000' }, sz: 1600, b: true, u: 'dbl' };
  assert.deepEqual(cell.paragraphs[0].runs, [
    { ...format, text: 'A' }, { ...format, text: 'B', color: { rgb: 'FFFFFF' } },
  ]);
});

// Owner decision 2027-01-01 (ADR-0037 M2 unit 1): upstream ignores a table's italic, hyperlink and
// `underline: true` (only the keys of src/gen-xml.ts:302 reach the cells; src/gen-xml.ts:969-977), so
// they are refused at the call, with a table cell's or run's `underline: true`. Other cell and run values stay accepted.
test('M2 refuses table-level italic, underline: true and hyperlink before recording', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  const before = await plan();
  for (const [key, value] of [['italic', true], ['underline', true], ['hyperlink', { url: 'https://example.org' }],
    ['hyperlink', { slide: 1 }]]) {
    assert.throws(() => slide.addTable([['a']], { [key]: value }), refusal('UNSUPPORTED_OPTION', 'slide.addTable', key));
    assert.throws(() => slide.addTable([['a']], { [key]: value, autoPage: true, colW: [2] }), refusal('UNSUPPORTED_OPTION', 'slide.addTable', key));
  }
  // A table cell's and a table run's `underline: true` too (src/gen-objects.ts:1083 is addText only).
  assert.throws(() => slide.addTable([[{ text: 'a', options: { underline: true } }]]),
    refusal('UNSUPPORTED_OPTION', 'slide.addTable', 'rows[0][0].options.underline'));
  assert.throws(() => slide.addTable([[{ text: [{ text: 'a', options: { underline: true } }] }]]),
    refusal('UNSUPPORTED_OPTION', 'slide.addTable', 'rows[0][0].text[0].options.underline'));
  // An invalid value of the same level comes first, as at the table level (PR #1018 m1).
  assert.throws(() => slide.addTable([['a']], { underline: true, italic: 'yes' }), refusal('INVALID_VALUE', 'slide.addTable', 'italic'));
  assert.throws(() => slide.addTable([[{ text: 'a', options: { underline: true, italic: 'yes' } }]]),
    refusal('INVALID_VALUE', 'slide.addTable', 'rows[0][0].options.italic'));
  assert.throws(() => slide.addTable([[{ text: [{ text: 'a', options: { underline: true, hyperlink: { slide: 0 } } }] }]]),
    refusal('INVALID_VALUE', 'slide.addTable', 'rows[0][0].text[0].options.hyperlink.slide'));
  assert.deepEqual(await plan(), before);
  const t = await table([[{ text: [{ text: 'a', options: { underline: { style: 'dbl' } } }],
    options: { italic: true, underline: false, hyperlink: { url: 'https://example.org' } } }]], { colW: [2] });
  assert.deepEqual(t.rows[0].cells[0].paragraphs[0].runs[0], { text: 'a', sz: 1200, i: true, u: 'dbl', link: { url: 'https://example.org' } });
});

// #979: a cell's own `{ type: 'none' }` is truthy, so it is not replaced by the table's
// fill (src/gen-xml.ts:303-305) and writes none (src/gen-xml.ts:317-318, src/gen-utils.ts:206-213).
test('table fill.type', async () => {
  const t = await table([[{ text: 'a', options: { fill: { type: 'none', color: 'FF0000' } } }, 'b',
    { text: 'c', options: { fill: { type: 'solid', color: '00FF00' } } }]], { fill: { color: 'ABCDEF' } });
  assert.deepEqual(t.rows[0].cells.map(c => c.fill), [undefined, { rgb: 'ABCDEF' }, { rgb: '00FF00' }]);
  const none = await table([['a', { text: 'b', options: { fill: 'accent1' } }]], { fill: { type: 'none' } });
  assert.deepEqual(none.rows[0].cells.map(c => c.fill), [undefined, { scheme: 'accent1' }]);
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  const before = await plan();
  assert.throws(() => slide.addTable([['a']], { fill: { type: 'pattern', color: 'FF0000' } }), refusal('INVALID_VALUE', 'slide.addTable', 'fill.type'));
  assert.throws(() => slide.addTable([[{ text: 'a', options: { fill: { type: 'solid' } } }]]), refusal('INVALID_VALUE', 'slide.addTable', 'rows[0][0].options.fill.color'));
  assert.deepEqual(await plan(), before);
});

// src/gen-utils.ts:197-200 (transparency is alpha), src/gen-xml.ts:1231-1241 (an align change starts a
// paragraph), 884-895,927-930 (numbered and default bullets, indent -342900). Upstream checks the bullet
// only when no align is set, so it keeps 'two' in the first paragraph with a second a:pPr; here a
// bulleted run starts its own paragraph.
test('M2 table run paragraphs and translucent fill', async () => {
  const t = await table([[{ text: [
    { text: 'one', options: { align: 'right', bullet: true } },
    { text: 'two', options: { align: 'right', bullet: { type: 'number' } } },
    { text: 'three', options: { align: 'center' } },
  ] }]], { fill: { color: 'accent1', transparency: 25 } });
  const cell = t.rows[0].cells[0];
  assert.deepEqual(cell.fill, { scheme: 'accent1', alpha: 75000 });
  assert.deepEqual(cell.paragraphs.map(p => p.align), ['r', 'r', 'ctr']);
  assert.equal(cell.paragraphs[0].bullet.char.char, '•');
  assert.equal(cell.paragraphs[1].bullet.autoNum.scheme, 'arabicPeriod');
  assert.equal(cell.paragraphs[1].indent, -342900);
});

// Upstream expands spans without a bound (src/gen-xml.ts:226-255), drops an unknown run align
// (src/gen-xml.ts:845-863) and writes any bullet.indent (src/gen-xml.ts:888). Refused here.
test('M2 physical cell budget and run validation precede recording', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  const before = await plan();
  const rows = [[{ text: '', options: { colspan: 1000, rowspan: 1000 } }], ...Array(999).fill([])];
  assert.throws(() => slide.addTable(rows), refusal('INVALID_VALUE', 'slide.addTable', 'rows'));
  for (const [options, key] of [[{ align: 'bad' }, 'align'], [{ bullet: { indent: -1 } }, 'bullet.indent']]) {
    assert.throws(() => slide.addTable([[{ text: [{ text: 'x', options }] }]]),
      refusal('INVALID_VALUE', 'slide.addTable', 'rows[0][0].text[0].options.' + key));
  }
  assert.deepEqual(await plan(), before);
});

// src/pptxgen.ts:280-283,301-304 with src/core-enums.ts:305-316,710-721 (scheme maps); table border
// array entries default type, colour and pt and null becomes none (src/gen-objects.ts:839-844);
// 'dash' writes sysDash (src/gen-xml.ts:354-361); scheme tokens are schemeClr (src/gen-utils.ts:136-159).
test('table scheme constants and dashed defaults', async () => {
  const { pres, plan } = fixture();
  assert.equal(pres.colors.TEXT2, 'tx2');
  assert.equal(pres.SchemeColor.background2, 'bg2');
  for (let i = 1; i <= 6; i++) assert.equal(pres.colors['ACCENT' + i], 'accent' + i);
  pres.addSlide().addTable([['Borders 2!']], {
    border: [{ type: 'dash', color: pres.colors.ACCENT2, pt: 2 }, null, { type: 'dash', pt: 5 }, null],
  });
  const { borders } = (await plan()).slides[0].objects[0].rows[0].cells[0];
  assert.deepEqual(borders.top, { w: 25400, solid: { scheme: 'accent2' }, dash: 'sysDash' });
  assert.equal(borders.bottom.dash, 'sysDash');
  assert.equal(borders.left, null);
  assert.equal(borders.right, null);
});

// src/gen-xml.ts:1209-1220 (each line of a run is its own breakLine object), 1246-1256 (a breakLine
// ends the paragraph; the last one is flushed).
test('M2 multiline table runs close the last paragraph', async () => {
  const t = await table([[{ text: [{ text: 'A\nB' }, { text: 'C' }, { text: 'D' }] }]], {});
  assert.deepEqual(t.rows[0].cells[0].paragraphs.map(p => p.runs.map(r => r.text)),
    [['A'], ['B'], ['C', 'D']]);
});

// Fixed v4.0.1 src/gen-tables.ts:194-214,334-364,408-503 traces.
// 0.65 inches holds three 0.2004-inch lines. Headers cost zero on repeats.
const pageRows = slide => slide.objects.at(-1)?.rows.map(row =>
  row.cells[0].paragraphs.flatMap(p => p.runs.map(r => r.text)).join(''));
const pageOpts = { autoPage: true, h: 1.65, margin: 0, w: 1 };

// src/gen-objects.ts:962 (the header is the whole source row), src/gen-tables.ts:452-462 (repeated on
// the next page); each page's addTable indexes rowH from zero and falls back to Number(rowH)
// (src/gen-objects.ts:982, src/gen-xml.ts:261-262).
test('autoPage repeats a split header and extends rowH on the continuation slide', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  const opts = { ...pageOpts, autoPageRepeatHeader: true, rowH: [0.3] };
  assert.throws(() => slide.addTable([['A'], ['B']], opts), { code: 'INVALID_VALUE', option: 'rowH' });
  slide.addTable([['A\nB\nC\nD']], opts);
  const { slides } = await plan();
  assert.deepEqual(slides.map(pageRows), [['ABC'], ['ABCD', 'D']]);
  assert.deepEqual(slides.map(s => s.objects[0].rowHeights), [[274320], [274320, 274320]]);
});

// src/gen-objects.ts:962 (autoPageHeaderRows), 965-970 (existing slides reused, later pages start at
// autoPageSlideStartY), src/gen-tables.ts:197,203-204 (their height); src/slide.ts:229-233 returns the slide.
test('autoPage reuses slides and repeats two headers with a new start Y', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  pres.addSlide().addText('existing');
  const rows = [...'ABCDEFGH'].map(c => [c]);
  assert.equal(slide.addTable(rows, { ...pageOpts, autoPageRepeatHeader: true,
    autoPageHeaderRows: 2, autoPageSlideStartY: 0.7 }), slide);
  const { slides } = await plan();
  assert.deepEqual(slides.map(pageRows), ['ABC', 'ABDE', 'ABFG', 'ABH'].map(s => [...s]));
  assert.equal(slides[1].objects.length, 2);
  assert.deepEqual(slides.map(s => s.objects.at(-1).rect.y), [457200, 640080, 640080, 640080]);
});

// src/gen-objects.ts:830 (default cell margin), 847-854 (autoPage switch, line weight clamped to ±1),
// src/gen-tables.ts:319-334,342-346 (margins and line height), 208-211 (from the third page the height
// is at least h).
test('autoPage v4.0.1 line weight clamp, default margins and third-page capacity', async () => {
  for (const [opts, pages] of [
    [{}, ['ABC', 'DEF', 'G']],
    [{ autoPageRepeatHeader: true }, ['ABC', 'ADEF', 'AG']],
    [{ margin: undefined }, ['AB', 'CD', 'EFG']],
    [{ autoPageLineWeight: 4 }, ['AB', 'CD', 'EFG']],
    [{ autoPageLineWeight: -4 }, ['ABCDEFG']],
    [{ autoPage: false }, ['ABCDEFG']],
  ]) {
    const { pres, plan } = fixture();
    pres.addSlide().addTable([...'ABCDEFG'].map(c => [c]), { ...pageOpts, ...opts });
    assert.deepEqual((await plan()).slides.map(pageRows), pages.map(s => [...s]));
  }
});

// src/gen-tables.ts:21-22 (CPL with autoPageCharWeight, set at 355), 117-161 (word wrap), 421-467 (a
// row that overflows continues on the next page).
test('autoPage wraps words at cell CPL and continues a partial row', async () => {
  for (const [weight, pages] of [
    [0, [['A', 'B', 'abcdefg '], ['hijklmn', 'C']]],
    [0.25, [['A', 'B', 'abcdefg hijklmn'], ['C']]],
  ]) {
    const { pres, plan } = fixture();
    pres.addSlide().addTable([['A'], ['B'], ['abcdefg hijklmn'], ['C']],
      { ...pageOpts, autoPageCharWeight: weight });
    assert.deepEqual((await plan()).slides.map(pageRows), pages);
  }
});

// Upstream coerces these: src/gen-objects.ts:847-850 (switches, numbers), newSlideStartY is a silent
// alias (src/gen-objects.ts:970, src/gen-tables.ts:197,205-207), verbose only logs (src/gen-tables.ts:216),
// and a broken rowspan throws on an undefined srcCell (src/gen-tables.ts:412,470). Refused here.
test('autoPage refuses invalid options and broken spans before recording any page', async () => {
  const bytes = Uint8Array.of(1, 2, 3);
  const { pres, plan, calls } = await loaded(deckInfo(), bytes);
  const slide = pres.addSlide();
  const rows = [['A'], ['B'], ['C'], ['D']];
  for (const [key, value, code] of [
    ['autoPageHeaderRows', -1], ['autoPageHeaderRows', 1.5], ['autoPageSlideStartY', -1],
    ['autoPageLineWeight', Infinity], ['autoPageCharWeight', NaN],
    ['autoPageRepeatHeader', 1, 'UNSUPPORTED_OPTION'], ['newSlideStartY', 1, 'UNSUPPORTED_OPTION'],
    ['verbose', true, 'UNSUPPORTED_OPTION'], ['verbose', 0, 'UNSUPPORTED_OPTION'],
  ]) {
    assert.throws(() => slide.addTable(rows, { ...pageOpts, [key]: value }),
      refusal(code ?? 'INVALID_VALUE', 'slide.addTable', key));
  }
  assert.throws(() => slide.addTable([['A', 'a'], ['B', 'b'],
    [{ text: 'C', options: { rowspan: 2 } }, 'c'], ['d']], pageOpts),
    refusal('INVALID_VALUE', 'slide.addTable', 'rows[2][0].options.rowspan'));
  assert.equal(calls.length, 0);
  assert.deepEqual([...bytes], [1, 2, 3]);
  assert.deepEqual((await plan()).slides.map(s => s.objects), [[]]);
  assert.deepEqual(calls[0].base, [1, 2, 3]);
});

test('addTable verbose: false records the same plan as no verbose, with and without autoPage', async () => {
  // src/gen-tables.ts:64-163, 216-505, 549-724 only log when verbose is truthy.
  const run = async extra => {
    const { pres, plan } = await loaded(deckInfo(), Uint8Array.of(1));
    pres.addSlide().addTable([['A\nB\nC\nD'], ['X']], { ...pageOpts, ...extra });
    pres.addSlide().addTable([['A']], { x: 1, y: 1, ...extra });
    return plan();
  };
  assert.deepEqual(await run({ verbose: false }), await run({}));
  assert.deepEqual(await run({ autoPage: false, verbose: false }), await run({ autoPage: false }));
});

// src/gen-tables.ts:452-462: upstream repeats the header rows on every page without a bound.
test('autoPage bounds repeated header expansion before publishing pages', async () => {
  const bytes = Uint8Array.of(1, 2, 3);
  const { pres, calls, plan } = await loaded(deckInfo(), bytes);
  const slide = pres.addSlide();
  const rows = [['x'.repeat(256 * 1024)], ...Array.from({ length: 140 }, () => ['body'])];
  assert.throws(() => slide.addTable(rows, { ...pageOpts, h: 1.25,
    autoPageSlideStartY: 0.5, autoPageRepeatHeader: true }),
    refusal('INVALID_VALUE', 'slide.addTable', 'autoPage'));
  assert.equal(calls.length, 0);
  assert.deepEqual((await plan()).slides.map(s => s.objects), [[]]);
  assert.deepEqual(calls[0].base, [1, 2, 3]);
  assert.deepEqual([...bytes], [1, 2, 3]);
});

test('autoPage charges a line only at the last column and uses the tallest cell', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addTable([
    ['first\nsecond', 'a'],
    ['B', { text: 'b', options: { fontSize: 24 } }],
    ['C', 'c'],
  ], { ...pageOpts, colW: [1, 1] });
  assert.deepEqual((await plan()).slides.map(pageRows), [['firstsecond', 'B'], ['C']]);
});

// v4.0.1 src/gen-tables.ts:56-62,80-94,159-161,479-487.
test('autoPage counts an empty run array in the last column as one line', async () => {
  const { pres, plan } = fixture();
  const rows = [...'ABCDEFG'].map(label => [label, { text: [] }]);
  pres.addSlide().addTable(rows, { ...pageOpts, colW: [1, 1] });
  assert.deepEqual((await plan()).slides.map(pageRows), [['A', 'B', 'C'], ['D', 'E', 'F'], ['G']]);
});

// Numeric runs have no estimated lines (src/gen-tables.ts:80) but keep their
// text and link, as in the ordinary addTable.
test('autoPage keeps numeric runs and their links without charging extra lines', async () => {
  const { pres, plan } = fixture();
  const rows = [...'ABCDEFG'].map(label => [{ text: [
    { text: label }, { text: 42, options: { hyperlink: { slide: 3 } } },
  ] }]);
  pres.addSlide().addTable(rows, pageOpts);
  const { slides } = await plan();
  assert.deepEqual(slides.map(pageRows), [['A42', 'B42', 'C42'], ['D42', 'E42', 'F42'], ['G42']]);
  for (const slide of slides) {
    for (const row of slide.objects[0].rows) {
      const runs = row.cells[0].paragraphs.flatMap(p => p.runs);
      assert.deepEqual(runs.map(r => r.link?.slide), [undefined, 3]);
    }
  }
});

// The pages share one normalization: a table that fits on one page gives
// the plan of the same call without autoPage.
test('autoPage on one page plans exactly the ordinary table', async () => {
  const rows = [
    [{ text: 'Head', options: { hyperlink: { slide: 2 }, align: 'center' } }, 'p\n\nq'],
    // No space or break at the ends: autoPage trims them (src/gen-tables.ts:60,92).
    [{ text: [{ text: 7, options: { hyperlink: { slide: 1 } } }, { text: 'a  b', options: { bold: true } }] },
      { text: 'x\r\n\r\ny\rz', options: { hyperlink: { url: 'https://example.com' } } }],
    [{ text: [] }, ''],
    [{ text: 0, options: { colspan: 2 } }],
  ];
  const opts = { x: 1, y: 0.5, w: 4, colW: [2, 2], rowH: [0.3, 0, 0.2, 0.4], fontSize: 10, margin: 0.02 };
  const plans = [];
  for (const extra of [{}, { autoPage: true }, { autoPage: true, autoPageRepeatHeader: true }]) {
    const { pres, plan } = fixture();
    pres.addSlide().addTable(rows, { ...opts, ...extra });
    plans.push((await plan()).slides);
  }
  assert.equal(plans[0].length, 1);
  // Except the empty run array: a bare paragraph without autoPage (src/gen-xml.ts:1340-1342), and
  // upstream's padding with autoPage (src/gen-tables.ts:56-62,473-476), which has the cell's end size.
  const empty = slides => slides[0].objects.at(-1).rows[2].cells[0];
  assert.deepEqual(empty(plans[0]).paragraphs, [{ runs: [], endPara: { lang: 'en-US' } }]);
  for (const other of plans.slice(1)) {
    assert.deepEqual(empty(other).paragraphs.map(p => [p.runs, p.bullet, p.endPara]), [[[], { none: true }, { lang: 'en-US', sz: 1000 }]]);
    empty(other).paragraphs = empty(plans[0]).paragraphs;
  }
  assert.deepEqual(plans[1], plans[0]);
  assert.deepEqual(plans[2], plans[0]);
});

// ADR-0037 note "M2 の生成ケースと golden の仕組み": differences the M2 cases found.
test('a cell fontSize 0 writes no size and an empty run array a bare paragraph', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addTable([
    [{ text: 'zero', options: { fontSize: 0 } }, { text: [], options: {} }],
    [{ text: [{ text: 'own', options: { fontSize: 20 } }, { text: ' sticks' }], options: { fontSize: 0 } }, { text: [{ text: '' }], options: {} }],
  ], { x: 1, y: 1, colW: [2, 2], fontSize: 0 });
  const rows = (await plan()).slides[0].objects[0].rows.map(row => row.cells.map(cell => cell.paragraphs));
  // src/gen-xml.ts:302-303,965,1311-1326: the cell's 0 keeps the table's size (0 there is 12 pt,
  // src/gen-objects.ts:829) out; a run's own size still applies.
  assert.deepEqual(rows[0][0].map(p => [p.runs[0].sz, p.endPara]), [[undefined, { lang: 'en-US' }]]);
  // Then the first run with a size sets the end size and later runs' size (src/gen-xml.ts:1288-1305).
  assert.deepEqual(rows[1][0].map(p => [p.runs.map(r => r.sz), p.endPara]), [[[2000, 2000], { lang: 'en-US', sz: 2000 }]]);
  // src/gen-xml.ts:1340-1342: `<a:p><a:endParaRPr/></a:p>` for `[]` only; an empty run keeps the paragraph form.
  assert.deepEqual(rows[0][1], [{ runs: [], endPara: { lang: 'en-US' } }]);
  assert.deepEqual(rows[1][1].map(p => [p.bullet, p.endPara]), [[{ none: true }, { lang: 'en-US', sz: 1200 }]]);
});

// PR #1009 m3: checked against pptxgenjs@4.0.1 output.
test('an empty run array writes no link, and its cell hyperlink still keeps the default black off', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addTable([[{ text: [], options: { hyperlink: { url: 'https://example.com/' } } }, 'x']], { x: 1, y: 1, colW: [2, 2], fontSize: 18 });
  pres.addSlide().addTable([[{ text: [], options: { hyperlink: { slide: 99 } } }, 'y']], { x: 1, y: 1, colW: [2, 2] });
  const slides = (await plan()).slides;
  const [empty, other] = slides[0].objects[0].rows[0].cells;
  assert.deepEqual(empty.paragraphs, [{ runs: [], endPara: { lang: 'en-US' } }]);
  // src/gen-objects.ts:832-835: 'hyperlink' occurs in the rows, so no cell gets 000000.
  assert.deepEqual(other.paragraphs[0].runs.map(r => [r.text, r.color]), [['x', undefined]]);
  // No run carries the link, so the slide target is not checked (upstream writes no relationship).
  assert.deepEqual(slides[1].objects[0].rows[0].cells[0].paragraphs, [{ runs: [], endPara: { lang: 'en-US' } }]);
  assert.equal('ownLink' in empty, false);
});

// Regression inputs from the failed loop task m2u3 (docs/reviews/m2u3-loop-failure.md).
const cellLinks = slide => slide.objects.at(-1).rows.map(row => row.cells.map(cell =>
  cell.paragraphs.flatMap(p => p.runs.map(r => [r.text, r.link?.slide]))));

test('m2u3 regression 1: rowH with autoPageRepeatHeader follows upstream per page', async () => {
  // The single-value case is 'autoPage repeats a split header and extends rowH ...' above.
  const { pres, plan } = fixture();
  pres.addSlide().addTable([['A\nB\nC\nD'], ['X']], { ...pageOpts, rowH: [0.3, 0.2], autoPageRepeatHeader: true });
  const { slides } = await plan();
  assert.deepEqual(slides.map(pageRows), [['ABC'], ['ABCD', 'D', 'X']]);
  // src/gen-xml.ts:259-268: page rows index rowH from zero. The extra row
  // finds no value, Number([0.3, 0.2]) is NaN, so h is shared by the rows.
  assert.deepEqual(slides.map(s => s.objects[0].rowHeights), [[274320], [274320, 182880, 502920]]);
});

test('m2u3 regression 2 and 3: numeric runs keep their own or the inherited cell link', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addTable([
    [{ text: [{ text: 42, options: { hyperlink: { slide: 99 } } }] }],
    [{ options: { hyperlink: { slide: 98 } }, text: [{ text: 43 }, { text: 'ok', options: { hyperlink: { slide: 1 } } }] }],
  ], { ...pageOpts, autoPage: true });
  const { slides } = await plan();
  assert.deepEqual(slides.map(cellLinks), [[[[['42', 99]]], [[['43', 98], ['ok', 1]]]]]);
});

test('m2u3 regression 4 and 5: padding on any page carries no cell link', async () => {
  const { pres, plan } = fixture();
  const linked = { options: { hyperlink: { slide: 99 } } };
  pres.addSlide().addTable([
    // Only a numeric run: no estimated line, so upstream pads this cell.
    [{ ...linked, text: [{ text: 42, options: { hyperlink: { slide: 1 } } }] }, 'a'],
    // The long second cell continues on the next page, the first is padded there.
    [{ ...linked, text: [{ text: 'b', options: { hyperlink: { slide: 1 } } }] }, 'c\nd\ne\nf'],
  ], { ...pageOpts, colW: [1, 1] });
  const { slides } = await plan();
  assert.deepEqual(slides.map(cellLinks), [
    [[[['42', 1]], [['a', undefined]]], [[['b', 1]], [['c', undefined], ['d', undefined]]]],
    [[[], [['e', undefined], ['f', undefined]]]],
  ]);
  // src/gen-xml.ts:930-935: the padding paragraph has no bullet, so marL/indent 0 and buNone.
  assert.deepEqual(slides[1].objects[0].rows[0].cells[0].paragraphs, [{ bullet: { none: true }, marL: 0, indent: 0, endPara: { lang: 'en-US', sz: 1200 }, runs: [] }]);
});

test('m2u3 regression 6: CRLF splits into one paragraph per line on every page', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addTable([['A\r\nB\r\nC\r\nD\r\nE']], pageOpts);
  const { slides } = await plan();
  const paragraphs = slides.map(s => s.objects[0].rows[0].cells[0].paragraphs.map(p => p.runs.map(r => r.text)));
  assert.deepEqual(paragraphs, [[['A'], ['B'], ['C']], [['D'], ['E']]]);
});

test('autoPage splits a wrapped run inside a paragraph and keeps its format', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addTable([['A'], ['B'], [{ text: [{ text: 'abcdefg hijklmn', options: { bold: true, hyperlink: { slide: 2 } } }] }]], pageOpts);
  const { slides } = await plan();
  const last = slides.map(s => s.objects[0].rows.at(-1).cells[0].paragraphs);
  assert.deepEqual(last.map(ps => ps.map(p => p.runs.map(r => [r.text, r.b, r.link.slide]))),
    [[[['abcdefg ', true, 2]]], [[['hijklmn', true, 2]]]]);
});

// PR #948 round 1 M1: src/gen-objects.ts:833-835,982 decide the default
// black per page, since every page is its own addTable.
test('autoPage gives the default black to the pages without links', async () => {
  const rows = [[{ text: 'L', options: { hyperlink: { url: 'https://example.com' } } }], ...[...'ABCDEFG'].map(c => [c])];
  const colors = async extra => {
    const { pres, plan } = fixture();
    pres.addSlide().addTable(rows, { ...pageOpts, ...extra });
    return (await plan()).slides.map(s => s.objects[0].rows.map(row => row.cells[0].paragraphs[0].runs[0].color?.rgb));
  };
  assert.deepEqual(await colors({}), [[undefined, undefined, undefined], ['000000', '000000', '000000'], ['000000', '000000']]);
  // A repeated linked header makes every page linked.
  const repeated = await colors({ autoPageRepeatHeader: true });
  assert.equal(repeated.length, 3);
  assert.ok(repeated.flat().every(color => color === undefined));
});

// PR #948 round 1 Q1: both inputs throw in upstream v4.0.1.
test('autoPage refuses a row only rowspans cover and an empty first page', async () => {
  const bytes = Uint8Array.of(1, 2, 3);
  const { pres, plan, calls } = await loaded(deckInfo(), bytes);
  const slide = pres.addSlide();
  const spanned = [[{ text: 'A', options: { rowspan: 2 } }], []];
  assert.throws(() => slide.addTable(spanned, pageOpts), refusal('INVALID_VALUE', 'slide.addTable', 'rows[1]'));
  assert.throws(() => slide.addTable([['A']], { autoPage: true, y: 7 }), refusal('INVALID_VALUE', 'slide.addTable', 'autoPage'));
  assert.equal(calls.length, 0);
  assert.deepEqual((await plan()).slides.map(s => s.objects), [[]]);
  assert.deepEqual(calls[0].base, [1, 2, 3]);
  assert.deepEqual([...bytes], [1, 2, 3]);
  // Without autoPage both stay ordinary tables.
  slide.addTable(spanned, { h: 1.65 });
  slide.addTable([['A']], { y: 7 });
  assert.equal((await plan()).slides[0].objects.length, 2);
});

// src/pptxgen.ts:387-396 (addNewSlide): added slides continue the last section when the
// deck's last slide is in it, else follow addSlide()'s Default-N rule (PR #948 round 1 m2).
test('autoPage slides continue the last section or join the one a plain addSlide would, or refuse before recording', async () => {
  const rows = [...'ABCDEFG'].map(c => [c]);
  const same = async (build, reference) => {
    const ours = await loaded();
    build(ours.pres);
    const ref = await loaded();
    reference(ref.pres);
    const [result, expected] = [await ours.plan(), await ref.plan()];
    assert.deepEqual(result.sections, expected.sections);
    assert.deepEqual(result.slides.map(s => s.section), expected.slides.map(s => s.section));
  };
  await same(pres => pres.addSlide({ sectionTitle: 'Body' }).addTable(rows, pageOpts),
    pres => { for (let i = 0; i < 3; i++) pres.addSlide({ sectionTitle: 'Body' }); });
  await same(pres => {
    const slide = pres.addSlide({ sectionTitle: 'Body' });
    pres.addSection({ title: 'Later' });
    slide.addTable(rows, pageOpts);
  }, pres => {
    pres.addSlide({ sectionTitle: 'Body' });
    pres.addSection({ title: 'Later' });
    pres.addSlide();
    pres.addSlide();
  });

  const bytes = Uint8Array.of(1, 2, 3);
  const taken = await loaded(deckInfo({ sections: [{ name: 'Default-1', slideCount: 1 }, { name: 'Body', slideCount: 2 }] }), bytes);
  const slide = taken.pres.addSlide({ sectionTitle: 'Body' });
  taken.pres.addSection({ title: 'Later' });
  const before = await taken.plan();
  assert.throws(() => slide.addTable(rows, pageOpts), refusal('INVALID_VALUE', 'slide.addTable', 'sectionTitle'));
  assert.deepEqual(await taken.plan(), before);
  // PR #982 m1: the late refusal leaves newAutoPagedSlides unset.
  assert.equal(slide.newAutoPagedSlides, undefined);
  assert.deepEqual(taken.calls.map(c => c.base), [[1, 2, 3], [1, 2, 3]]);
  assert.deepEqual([...bytes], [1, 2, 3]);
});

// Issue #955. src/slide.ts:48,156-158,231 and src/gen-objects.ts:947,965-989:
// each addTable replaces the list with the slides of pages 2..n, reused
// slides included; every page's slide gets [] from its own page addTable.
test('newAutoPagedSlides returns the continuation slides of the last addTable', async () => {
  const { pres, plan } = fixture();
  pres.defineSlideMaster({ title: 'P', objects: [{ placeholder: { options: { name: 'footer', type: 'body' } } }] });
  const slide = pres.addSlide({ masterName: 'P' });
  assert.equal(slide.newAutoPagedSlides, undefined);
  slide.addText('first', { placeholder: 'footer' });
  assert.equal(slide.addTable([...'ABCDEFG'].map(c => [c]), pageOpts), slide);
  const pages = slide.newAutoPagedSlides;
  assert.equal(pages.length, 2);
  assert.equal(slide.newAutoPagedSlides, pages);
  for (const page of pages) {
    assert.deepEqual(page.newAutoPagedSlides, []);
    // A continuation slide is a fresh slide on the same layout.
    assert.equal(page.addText('continued', { placeholder: 'footer' }), page);
  }
  assert.throws(() => pages[0].newAutoPagedSlides = [], refusal('UNSUPPORTED_API', 'slide.newAutoPagedSlides'));
  const { slides } = await plan();
  assert.deepEqual(slides.map(s => s.layout), Array(3).fill({ defined: 0 }));
  assert.deepEqual(slides.map(s => s.objects.map(o => o.kind)), [['shape', 'table'], ['table', 'shape'], ['table', 'shape']]);
  assert.deepEqual(slides.map(s => s.objects.at(-1).placeholder), [undefined, ...pages.map(() => slides[0].objects[0].placeholder)]);
  // A page's own autoPage continues past the last slide; a later addTable replaces the list.
  pages[1].addTable([...'HIJK'].map(c => [c]), pageOpts);
  assert.equal(pages[1].newAutoPagedSlides.length, 1);
  assert.equal(slide.newAutoPagedSlides, pages);
  slide.addTable([['x']]);
  assert.deepEqual(slide.newAutoPagedSlides, []);
  assert.deepEqual(pages[1].newAutoPagedSlides.length, 1);
  assert.equal((await plan()).slides.length, 4);
});

test('newAutoPagedSlides returns a reused slide as the object the caller holds', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  const next = pres.addSlide();
  next.addTable([...'ABCDEFG'].map(c => [c]), pageOpts);
  const kept = next.newAutoPagedSlides;
  assert.equal(kept.length, 2);
  slide.addTable([...'ABCDEFG'].map(c => [c]), pageOpts);
  assert.deepEqual(slide.newAutoPagedSlides, [next, kept[0]]);
  // The reused slides' own lists are replaced by their page addTable.
  assert.deepEqual(next.newAutoPagedSlides, []);
  // A refused addTable leaves the list as it was.
  assert.throws(() => slide.addTable([['A']], { ...pageOpts, autoPageHeaderRows: -1 }), { code: 'INVALID_VALUE' });
  assert.deepEqual(slide.newAutoPagedSlides, [next, kept[0]]);
  slide.newAutoPagedSlides[1].addText('third');
  const { slides } = await plan();
  assert.equal(slides.length, 4);
  assert.deepEqual(slides[2].objects.map(o => o.kind), ['table', 'table', 'shape']);
});

// PR #948 round 2 M1: any page without rows is refused, as upstream's
// addTable([]) throws (src/gen-objects.ts:746-749,982). An oversized first
// word estimates a line without words (src/gen-tables.ts:146-151), which
// alone fills a one-line page and leaves it empty.
test('autoPage refuses an empty middle page before recording', async () => {
  const bytes = Uint8Array.of(1, 2, 3);
  const { pres, plan, calls } = await loaded(deckInfo(), bytes);
  const slide = pres.addSlide();
  assert.throws(() => slide.addTable([['A'], ['B'], ['C'], ['dddddddddd']],
    { ...pageOpts, colW: [0.5], autoPageSlideStartY: 0.85 }), refusal('INVALID_VALUE', 'slide.addTable', 'autoPage'));
  assert.equal(calls.length, 0);
  assert.deepEqual((await plan()).slides.map(s => s.objects), [[]]);
  assert.deepEqual(calls[0].base, [1, 2, 3]);
  assert.deepEqual([...bytes], [1, 2, 3]);
});

// PR #948 round 2 m1: upstream finds `hyperlink` in the cell options a
// padded fragment keeps (src/gen-objects.ts:833), so that page gets no black.
test('autoPage counts the cell link of a padded cell as a link on its page', async () => {
  const { pres, plan } = fixture();
  pres.addSlide().addTable([
    [{ text: 'L', options: { hyperlink: { url: 'https://example.com' } } }, 'a\nb\nc\nd\ne'],
  ], { ...pageOpts, colW: [1, 1] });
  const { slides } = await plan();
  const cells = slides.map(s => s.objects[0].rows[0].cells.map(c => c.paragraphs.flatMap(p => p.runs.map(r => [r.text, r.color?.rgb]))));
  assert.deepEqual(cells, [
    [[['L', undefined]], [['a', undefined], ['b', undefined], ['c', undefined]]],
    [[], [['d', undefined], ['e', undefined]]],
  ]);
});

// ADR-0037 M1 additional unit A. src/gen-xml.ts:969 (strike), :978-984 (baseline),
// :985 (spc/kern), :988,993 (highlight), :970-971,994 (underline style and uFill).
test('run character options follow the upstream run properties', async () => {
  const runs = async (items, opts = {}) => (await text(opts, items)).paragraphs.flatMap(p => p.runs);
  const [a, b, c, d, e] = await runs([
    { text: 'a', options: { strike: true, subscript: true, superscript: true, charSpacing: 16, color: '112233', highlight: '#ffff00' } },
    { text: 'b', options: { strike: 'dblStrike', superscript: true, charSpacing: -0.5, underline: { style: 'wavy', color: 'accent4' } } },
    { text: 'c', options: { strike: false, subscript: false, charSpacing: 0 } },
    { text: 'd', options: { underline: true } },
    { text: 'e', options: { underline: false } },
  ], { strike: 'sngStrike', subscript: true, charSpacing: 2, underline: { style: 'dbl', color: 'FF0000' }, highlight: 'accent1' });
  assert.deepEqual([a.strike, a.baseline, a.spc, a.kern, a.highlight], ['sngStrike', -40000, 1600, 0, { rgb: 'FFFF00' }]);
  // Shape subscript merges with the run's superscript; subscript wins (src/gen-xml.ts:978-984).
  assert.deepEqual([b.strike, b.baseline, b.spc, b.u, b.uFill], ['dblStrike', -40000, -50, 'wavy', { scheme: 'accent4' }]);
  // Falsy run options inherit the shape's (src/gen-xml.ts:1285-1289).
  assert.deepEqual([c.strike, c.baseline, c.spc, c.kern, c.u, c.uFill, c.highlight],
    ['sngStrike', -40000, 200, 0, 'dbl', { rgb: 'FF0000' }, { scheme: 'accent1' }]);
  // The underline object travels whole: a run's own `true` drops the shape's colour.
  assert.deepEqual([d.u, d.uFill, e.u, e.uFill], ['sng', undefined, 'dbl', { rgb: 'FF0000' }]);
  const [sup] = await runs([{ text: 's', options: { superscript: true } }]);
  assert.equal(sup.baseline, 30000);
  const [plain] = await runs([{ text: 'p' }]);
  for (const key of ['strike', 'baseline', 'spc', 'kern', 'highlight', 'uFill', 'breakBefore']) {
    assert.ok(!Object.hasOwn(plain, key), key);
  }
});

// src/gen-xml.ts:988,993: without a colour, font or underline colour there is no a:highlight.
test('highlight needs a colour, font or underline colour like upstream', async () => {
  const { pres, plan } = await loaded();
  const slide = pres.addSlide({ layoutPart: part(1) });
  slide.addText([
    { text: 'bare', options: { highlight: 'FFFF00' } },
    { text: 'font', options: { highlight: 'FFFF00', fontFace: 'Arial' } },
    { text: 'uline', options: { highlight: 'FFFF00', underline: { style: 'sng', color: '00FF00' } } },
  ], { placeholder: { type: 'ctrTitle' } });
  const [bare, font, uline] = (await plan()).slides[0].objects[0].paragraphs[0].runs;
  assert.deepEqual([bare.highlight, font.highlight, uline.highlight], [undefined, { rgb: 'FFFF00' }, { rgb: 'FFFF00' }]);
  // A non-placeholder run has the black default colour, so it keeps the highlight.
  assert.deepEqual((await text({ highlight: 'FFFF00' })).paragraphs[0].runs[0].highlight, { rgb: 'FFFF00' });
});

test('run character option refusals record nothing', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide().addText('kept');
  const before = await plan();
  for (const [opts, option] of [
    [{ strike: 'noStrike' }, 'strike'], [{ strike: 1 }, 'strike'], [{ strike: 'sng' }, 'strike'],
    [{ subscript: 1 }, 'subscript'], [{ superscript: 'yes' }, 'superscript'],
    [{ charSpacing: '16' }, 'charSpacing'], [{ charSpacing: NaN }, 'charSpacing'], [{ charSpacing: 4000.01 }, 'charSpacing'],
    [{ charSpacing: -4001 }, 'charSpacing'],
    [{ highlight: 'yellow' }, 'highlight'], [{ highlight: 0xffff00 }, 'highlight'],
    [{ underline: { style: 'sng', color: 'red' } }, 'underline.color'],
    [{ underline: { style: 'sng', color: 1 } }, 'underline.color'],
  ]) {
    assert.throws(() => slide.addText('bad', opts), refusal('INVALID_VALUE', 'slide.addText', option));
    assert.throws(() => slide.addText([{ text: 'bad', options: opts }]),
      refusal('INVALID_VALUE', 'slide.addText', 'text[0].options.' + option));
  }
  assert.throws(() => slide.addText([{ text: 'bad', options: { softBreakBefore: 'yes' } }]),
    refusal('INVALID_VALUE', 'slide.addText', 'text[0].options.softBreakBefore'));
  // Only runs take softBreakBefore: upstream checks it before the shape options are inherited (src/gen-xml.ts:1274-1289).
  assert.throws(() => slide.addText('bad', { softBreakBefore: true }),
    refusal('UNSUPPORTED_OPTION', 'slide.addText', 'softBreakBefore'));
  assert.deepEqual(await plan(), before);
});

// src/gen-xml.ts:1274-1276: a:br before every run of a paragraph but the first, even an empty one.
test('softBreakBefore breaks inside the paragraph', async () => {
  const paras = (await text({}, [
    { text: 'First line', options: { bullet: true, breakLine: true } },
    { text: 'Second line', options: { bullet: true } },
    { text: 'Third line', options: { softBreakBefore: true } },
    { text: '', options: { softBreakBefore: true } },
    { text: 'Next', options: { softBreakBefore: true, breakLine: true } },
    { text: 'Own paragraph', options: { softBreakBefore: true } },
    { text: 'a\nb', options: { softBreakBefore: true } },
  ])).paragraphs;
  assert.deepEqual(paras.map(p => p.runs.map(r => [r.text, r.breakBefore])), [
    [['First line', undefined]],
    [['Second line', undefined], ['Third line', true], ['', true], ['Next', true]],
    [['Own paragraph', undefined], ['a', true]],
    [['b', undefined]],
  ]);
});

// src/gen-xml.ts:894 `numberStartAt || startAt || '1'`
test('bullet numberStartAt wins over startAt', async () => {
  const start = async bullet => (await text({ bullet })).paragraphs[0].bullet.autoNum.startAt;
  assert.equal(await start({ type: 'number', numberStartAt: '5' }), 5);
  assert.equal(await start({ type: 'number', numberStartAt: 7, startAt: 3 }), 7);
  assert.equal(await start({ type: 'number', numberStartAt: 0, startAt: 3 }), 3);
  assert.equal(await start({ type: 'number', numberStartAt: 0 }), 1);
  for (const numberStartAt of [32768, 5.5, '', 'x', -1]) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { bullet: { type: 'number', numberStartAt, startAt: 2 } }),
      refusal('INVALID_VALUE', 'slide.addText', 'bullet.numberStartAt'));
  }
});

// src/gen-utils.ts:195, src/gen-xml.ts:505 (demo_text.mjs:181,297: `fill: "F2F2F2"`).
test('a string fill is the solid colour', async () => {
  assert.deepEqual((await text({ fill: '#f2f2f2' })).fill, { solid: { rgb: 'F2F2F2' } });
  assert.deepEqual((await text({ fill: 'bg2' })).fill, { solid: { scheme: 'bg2' } });
  assert.throws(() => fixture().pres.addSlide().addText('x', { fill: 'grey' }),
    refusal('INVALID_VALUE', 'slide.addText', 'fill'));
});

// src/gen-utils.ts:87-89 (demo_text.mjs:182: `line: { color: "C7C7C7", width: "2" }`).
test('a numeric string line width is its number', async () => {
  assert.equal((await text({ line: { color: 'C7C7C7', width: '2' } })).line.w, 25400);
  for (const width of ['', 'x', ' ']) {
    assert.throws(() => fixture().pres.addSlide().addText('x', { line: { color: 'C7C7C7', width } }),
      refusal('INVALID_VALUE', 'slide.addText', 'line.width'));
  }
});

// Review M1 (PR #964 round 1), checked against PptxGenJS 4.0.1 output: numeric 0 on a shape is
// the 1 pt default (`width || 1`), the string "0" is truthy and writes w="0" on shapes and text.
test('line width zero follows upstream for numbers and strings', async () => {
  const { pres, plan } = fixture();
  const slide = pres.addSlide();
  slide.addShape('rect', { line: { color: 'FF0000', width: 0 } });
  slide.addShape('rect', { line: { color: 'FF0000', width: '0' } });
  slide.addText('t', { line: { color: 'FF0000', width: '0' } });
  const [num, str, txt] = (await plan()).slides[0].objects;
  assert.deepEqual([num.line.w, str.line.w, txt.line.w], [12700, 0, 0]);
  // Numeric 0 on text writes a width-less a:ln upstream, which plan v1 cannot carry (unit 8).
  assert.throws(() => slide.addText('t', { line: { color: 'FF0000', width: 0 } }),
    refusal('UNSUPPORTED_OPTION', 'slide.addText', 'line'));
});

// Review n1 (PR #964 round 1): upstream tests charSpacing before rounding (src/gen-xml.ts:985).
test('a tiny charSpacing writes spc 0 like upstream', async () => {
  const [run] = (await text({ charSpacing: 0.004 })).paragraphs[0].runs;
  assert.deepEqual([run.spc, run.kern], [0, 0]);
  const [inherited] = (await text({ charSpacing: 0.004 }, [{ text: 'x', options: { charSpacing: 0 } }])).paragraphs[0].runs;
  assert.deepEqual([inherited.spc, inherited.kern], [0, 0]);
});

// Review m2 (PR #964 round 1): the schema takes only what Rust takes. Rust refuses
// `breakBefore: false` (tests/runs.rs run_option_refusals); the schema must as well.
test('the plan schema takes breakBefore true only', async () => {
  const plan = await (async () => {
    const { pres, plan } = fixture();
    pres.addSlide().addText([{ text: 'a' }, { text: 'b', options: { softBreakBefore: true } }]);
    return plan();
  })();
  const runs = plan.slides[0].objects[0].paragraphs[0].runs;
  assert.equal(runs[1].breakBefore, true);
  validatePlan(plan);
  runs[1].breakBefore = false;
  assert.throws(() => validatePlan(plan));
});

// m3 of PR #975: a nonzero spacing that rounds to 0 writes val="0", as upstream
// (src/gen-xml.ts:860-868); exactly 0 is omitted, a negative value is refused.
test('spacing values that round to zero are written as zero', async () => {
  const para = async opts => (await text(opts, 'x')).paragraphs[0];
  const p = await para({ paraSpaceBefore: 0.004, paraSpaceAfter: -0.004, lineSpacingMultiple: 0.000001 });
  assert.deepEqual([p.spaceBefore, p.spaceAfter, p.lineSpacing], [{ points: 0 }, { points: 0 }, { percent: 0 }]);
  assert.deepEqual((await para({ lineSpacing: 0.004 })).lineSpacing, { points: 0 });
  assert.equal((await para({ paraSpaceBefore: 0 })).spaceBefore, undefined);
  const { pres } = fixture();
  assert.throws(() => pres.addSlide().addText('x', { paraSpaceBefore: -0.01 }), refusal('INVALID_VALUE', 'slide.addText', 'paraSpaceBefore'));
});
