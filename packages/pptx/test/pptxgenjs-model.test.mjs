import test from 'node:test';
import assert from 'node:assert/strict';
import { createPptxGenJS, PptxGenJSCompatError } from '../src/pptxgenjs/index.mjs';

// plan.rs v1. Every object key is checked on the JSON actually crossing the boundary.
const color = { rgb: true, scheme: true, alpha: true };
const run = { text: true, sz: true, b: true, i: true, u: true, font: true, color };
const shadowBody = { blur: true, distance: true, direction: true, color: { rgb: true }, alpha: true };
const shape = {
  kind: true, name: true, rect: { x: true, y: true, cx: true, cy: true },
  rot: true, flipH: true, flipV: true,
  geometry: { preset: true, adj: [[true]] }, textBox: true, placeholder: { type: true, idx: true },
  fill: { none: true, solid: color }, line: { w: true, solid: color, dash: true, head: true, tail: true },
  shadow: { outer: shadowBody, inner: shadowBody },
  body: { anchor: true, insets: [true], wrap: true, autofit: true },
  paragraphs: [{ align: true, level: true, runs: [run] }],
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
  for (const key of ['bullet', 'lang', 'strike', 'isTextBox', 'constructor']) {
    assert.throws(() => slide.addText('bad', { [key]: false }), refusal('UNSUPPORTED_OPTION', 'slide.addText', key));
  }
  for (const key of ['hyperlink']) {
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

// src/gen-utils.ts:137-157
test('strip leading hash before matching scheme colors', async () => {
  const obj = await text({ color: '#tx1', fill: { color: '#bg2' }, line: { color: '#accent6', width: 1 } });
  assert.deepEqual(obj.paragraphs[0].runs[0].color, { scheme: 'tx1' });
  assert.deepEqual(obj.fill.solid, { scheme: 'bg2' });
  assert.deepEqual(obj.line.solid, { scheme: 'accent6' });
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
  assert.equal((await shp('rect', { shadow: { type: 'outer', angle: 90.4 } })).shadow.outer.direction, 5400000);
  assert.equal((await shp('rect', { shadow: { type: 'outer', angle: 90.5 } })).shadow.outer.direction, 5460000);
  assert.equal((await shp('rect', { shadow: { type: 'outer', angle: 0.4 } })).shadow.outer.direction, 16200000);
  assert.equal((await shp('rect', { shadow: { type: 'outer', angle: 0.5 } })).shadow.outer.direction, 60000);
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
