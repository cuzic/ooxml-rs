import test from 'node:test';
import assert from 'node:assert/strict';
import { createPptxGenJS, PptxGenJSCompatError } from '../src/pptxgenjs/index.mjs';

// plan.rs v1. Every object key is checked on the JSON actually crossing the boundary.
const color = { rgb: true, scheme: true, alpha: true };
const run = { text: true, sz: true, b: true, i: true, u: true, font: true, color };
const borderLine = { w: true, solid: color };
const tableCell = {
  paragraphs: [{ align: true, level: true, runs: [run] }],
  margins: [true],
  borders: { left: borderLine, top: borderLine, right: borderLine, bottom: borderLine },
};
const shape = {
  kind: true, name: true, rect: { x: true, y: true, cx: true, cy: true },
  geometry: { preset: true }, textBox: true, placeholder: { type: true, idx: true },
  fill: { none: true, solid: color }, line: { w: true, solid: color },
  body: { anchor: true, insets: [true], wrap: true, autofit: true },
  paragraphs: [{ align: true, level: true, runs: [run] }],
  grid: [true], rowHeights: [true], rows: [{ cells: [tableCell] }],
};
const schema = {
  version: true, base: { sha256: true }, created: true,
  presentation: {
    slideSize: { cx: true, cy: true },
    props: { author: true, company: true, subject: true, title: true, revision: true },
  },
  slides: [{
    layout: { existing: { master: true, layout: true, name: true, part: true } },
    hidden: true, notes: true, objects: [shape],
  }],
};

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
  const PptxGenJS = createPptxGenJS({
    blankDeckInfo,
    build(base, json) {
      assert.equal(base, null);
      const plan = JSON.parse(json);
      verify(plan, schema);
      plans.push(plan);
      return build();
    },
  }, () => new Date('2026-12-26T10:30:00.999+01:00'));
  const pres = new PptxGenJS();
  return {
    pres, plans,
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
    slides: [{
      layout: { existing: { master: 0, layout: 6, name: 'Blank', part: '/ppt/slideLayouts/slideLayout7.xml' } },
      hidden: false, notes: null, objects: [object],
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
    fill: { none: true }, body: { anchor: 'ctr', wrap: 'square' },
    paragraphs: [{ runs: [{ text: 'Hello', sz: 2400, color: { rgb: '0088CC' } }] }],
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
    rect: { x: 0, y: 0, cx: 6858000, cy: 0 }, fill: { none: true },
    body: { anchor: 'ctr', wrap: 'square' },
    paragraphs: [
      { runs: [{ text: 'First', b: true, color: { rgb: '000000' } }] },
      { runs: [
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
  const trailing = await text({ fit: 'resize' }, 'a\n');
  assert.equal(trailing.body.autofit, 'shape');
  assert.equal(trailing.paragraphs[0].runs[0].text, 'a\r\n');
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

// src/pptxgen.ts:640,742; src/slide.ts:146-244
for (const [scope, names] of [
  ['pres', ['rtlMode', 'theme', 'addSection', 'defineSlideMaster']],
  ['slide', ['background', 'slideNumber', 'addImage', 'addTable', 'addChart', 'addMedia']],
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
  for (const key of ['masterName', 'sectionTitle']) {
    assert.throws(() => pres.addSlide({ [key]: 'A' }), refusal('UNSUPPORTED_OPTION', 'pres.addSlide', key));
  }
  for (const key of ['bullet', 'shadow', 'lang', 'strike', 'isTextBox', 'constructor']) {
    assert.throws(() => slide.addText('bad', { [key]: false }), refusal('UNSUPPORTED_OPTION', 'slide.addText', key));
  }
  for (const key of ['rectRadius', 'rotate', 'flipH', 'flipV', 'shadow', 'hyperlink']) {
    assert.throws(() => slide.addShape('rect', { [key]: 1 }), refusal('UNSUPPORTED_OPTION', 'slide.addShape', key));
  }
  for (const key of ['dashType', 'beginArrowType', 'endArrowType']) {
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
  await assert.rejects(pres.write({ compression: false }), refusal('UNSUPPORTED_OPTION', 'pres.write', 'compression'));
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

// src/gen-objects.ts:1062; src/gen-xml.ts:508-511
test('text lines never borrow shape defaults', async () => {
  assert.ok(!Object.hasOwn(await text({ line: {} }), 'line'));
  assert.ok(!Object.hasOwn(await text({ line: { width: 0 } }), 'line'));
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
      { paragraphs: [{ runs: [{ text: 'Demo', sz: 1200, color: { rgb: '9F9F9F' } }] }], margins, borders },
      { paragraphs: [{ align: 'r', runs: [{ text: 'PptxGenJS', sz: 1200, color: { rgb: '9F9F9F' } }] }], margins, borders },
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
  const one = await table(headingRows(), { ...TABLE_OPTS, colW: [9] });
  assert.equal(one.rect.cx, 9144000);
  assert.deepEqual(one.grid, [8229600, 8229600]);
  const wide = await table(headingRows(), { ...TABLE_OPTS, colW: [30] });
  assert.equal(wide.rect.cx, 9144000);
  assert.deepEqual(wide.grid, [27432000, 27432000]);
  const quarter = await table(headingRows(), { ...TABLE_OPTS, colW: [0.25] });
  assert.equal(quarter.rect.cx, 9144000);
  assert.deepEqual(quarter.grid, [228600, 228600]);
  const emu = await table(headingRows(), { ...TABLE_OPTS, colW: [150] });
  assert.equal(emu.rect.cx, 9144000);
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
    { runs: [{ text: 'a', sz: 1200, color: { rgb: '000000' } }] },
    { runs: [{ text: 'b', sz: 1200, color: { rgb: '000000' } }] },
  ]);
  assert.deepEqual((await cell({ color: 'tx1', align: 'center' })).paragraphs[0].align, 'ctr');
  assert.deepEqual((await cell({ align: 'left' })).paragraphs[0].align, 'l');
  const empty = await table([[{
    text: '', options: {},
  }]], { ...TABLE_OPTS, colW: [9] });
  assert.deepEqual(empty.rows[0].cells[0].paragraphs, [{ runs: [] }]);
});

// A lone CR splits paragraphs like LF, so no recorded run keeps a line
// break that Rust validate_paragraphs would refuse only at write time.
test('lone CR in cell text splits paragraphs', async () => {
  const cell = async text => (await table([[{
    text, options: {},
  }]], { ...TABLE_OPTS, colW: [9] })).rows[0].cells[0];
  assert.deepEqual((await cell('a\rb')).paragraphs, [
    { runs: [{ text: 'a', sz: 1200, color: { rgb: '000000' } }] },
    { runs: [{ text: 'b', sz: 1200, color: { rgb: '000000' } }] },
  ]);
  assert.deepEqual((await cell('a\r\nb')).paragraphs.map(p => p.runs.map(r => r.text)), [['a'], ['b']]);
  assert.deepEqual((await cell('a\r')).paragraphs.map(p => p.runs.length), [1, 0]);
  assert.deepEqual((await cell('a\r\r\nb')).paragraphs.map(p => p.runs.map(r => r.text)), [['a'], ['b']]);
});

// src/gen-objects.ts:731-910; nothing outside the heading form is recorded.
test('non-heading tables are refused atomically', async () => {
  const { pres, plan } = fixture();
  pres.layout = 'LAYOUT_WIDE';
  const slide = pres.addSlide().addTable(headingRows(), TABLE_OPTS);
  const before = await plan();
  const unsupportedApi = (rows, option) =>
    assert.throws(() => slide.addTable(rows, TABLE_OPTS), refusal('UNSUPPORTED_API', 'slide.addTable', option));
  unsupportedApi({}, undefined);
  unsupportedApi('rows', undefined);
  unsupportedApi([headingRows()[0], headingRows()[0]], 'rows');
  unsupportedApi(['a'], 'rows[0]');
  unsupportedApi([['a', 'b']], 'rows[0][0]');
  unsupportedApi([[42]], 'rows[0][0]');
  unsupportedApi([[{ text: [{ text: 'a' }] }]], 'rows[0][0].text');
  unsupportedApi([[{ text: 5 }]], 'rows[0][0].text');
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
  for (const key of ['w', 'h', 'rowH', 'fill', 'fontSize', 'margin', 'color', 'valign', 'border', 'autoPage', 'objectName']) {
    unsupported(headingRows(), { ...TABLE_OPTS, [key]: 1 }, key);
  }
  const cell = options => [[{ text: 'x', options }]];
  for (const key of ['colspan', 'rowspan', 'fill', 'fontSize', 'fontFace', 'valign', 'bold']) {
    unsupported(cell({ [key]: 1 }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.' + key);
  }
  unsupported(cell({ margin: [1, 1, 1, 1] }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.margin');
  unsupported(cell({ align: 'justify' }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.align');
  unsupported(cell({ border: null }), undefined, 'rows[0][0].options.border');
  unsupported(cell({ border: { pt: 1, color: '000000' } }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border');
  unsupported(cell({ border: [null, null] }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border');
  unsupported(cell({ border: [{ type: 'none' }, null, null, null] }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border[0].type');
  unsupported(cell({ border: ['x', null, null, null] }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border[0]');
  unsupported(cell({ border: [false, null, null, null] }), { ...TABLE_OPTS, colW: [9] }, 'rows[0][0].options.border[0]');
  unsupported(headingRows(), { ...TABLE_OPTS, colW: 9 }, 'colW');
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
  const wide = await table(headingRows(), {});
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

test('addTable rejects a zero default frame before recording (src/gen-objects.ts:903)', async () => {
  const { pres, plan } = fixture();
  pres.defineLayout({ name: 'narrow', width: 1, height: 3 });
  pres.layout = 'narrow';
  const slide = pres.addSlide().addTable(headingRows(), { colW: [0.25] });
  const before = await plan();
  assert.equal(before.slides[0].objects[0].rect.cx, 685800);
  assert.throws(() => slide.addTable(headingRows()),
    refusal('INVALID_VALUE', 'slide.addTable', 'w'));
  assert.deepEqual(await plan(), before);
});
