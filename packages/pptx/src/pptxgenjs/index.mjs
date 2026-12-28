import { backgroundProp, check, options, PptxGenJSCompatError, shapeObject, slideNumberProp, textObject } from './normalize.mjs';
import { ShapeType } from './presets.mjs';

export { PptxGenJSCompatError };

// src/pptxgen.ts:315-335
const sizes = {
  LAYOUT_16x9: { cx: 9144000, cy: 5143500 },
  LAYOUT_16x10: { cx: 9144000, cy: 5715000 },
  LAYOUT_4x3: { cx: 9144000, cy: 6858000 },
  LAYOUT_WIDE: { cx: 12192000, cy: 6858000 },
};

// Reject unimplemented properties as well as methods, including unknown assignments.
function facade(target, scope) {
  return new Proxy(target, {
    get(obj, key, receiver) {
      if (typeof key === 'string' && !(key in obj) && key !== 'then') {
        throw new PptxGenJSCompatError('UNSUPPORTED_API', scope + '.' + key);
      }
      return Reflect.get(obj, key, receiver);
    },
    set(obj, key, value) {
      const setter = Object.getOwnPropertyDescriptor(obj, key)?.set;
      if (!setter) throw new PptxGenJSCompatError('UNSUPPORTED_API', scope + '.' + String(key), undefined, value);
      setter.call(obj, value);
      return true;
    },
  });
}

// Upstream serializes the getter object itself at export, so mutating a
// returned object changes the output there (src/slide.ts:80-154). Here the
// plan is normalized at assignment, so a mutable getter would split state:
// reads would change while the recorded plan (and the written deck) would
// not. Freeze the input-shaped copy deeply instead; mutations throw a
// TypeError in modules (strict mode) and the plan stays untouched.
function deepFreeze(value) {
  if (value && typeof value === 'object' && !Object.isFrozen(value)) {
    for (const child of Object.values(value)) deepFreeze(child);
    Object.freeze(value);
  }
  return value;
}

// src/slide.ts:80-154; src/gen-xml.ts:1579-1582
function slideModel(record, size) {
  const objects = record.objects;
  // Getters return the assigned options in input shape, as upstream does,
  // but deeply frozen (see deepFreeze); the normalized plan lives on the
  // record. `bkgd` stays refused: its string form is a deprecated alias of
  // `background` (src/slide.ts:86-92) and its object form is silently
  // ignored upstream, which §5 forbids.
  let backgroundSrc = null, slideNumberSrc = null;
  return facade({
    get hidden() { return record.hidden; },
    set hidden(value) { record.hidden = check(typeof value === 'boolean', 'slide.hidden', undefined, value); },
    get background() { return backgroundSrc; },
    set background(value) {
      const { plan, src } = backgroundProp(value);
      record.background = plan;
      backgroundSrc = deepFreeze(src);
    },
    get slideNumber() { return slideNumberSrc; },
    set slideNumber(value) {
      const { plan, src } = slideNumberProp(value, size);
      record.slideNumber = plan;
      slideNumberSrc = deepFreeze(src);
    },
    addNotes(text) {
      check(typeof text === 'string', 'slide.addNotes', 'text', text);
      record.notes = ((record.notes ?? '') + text).replace(/\r*\n/g, '\r\n');
      return this;
    },
    addShape(name, opts = {}) {
      objects.push(shapeObject(name, opts, size, objects.length));
      return this;
    },
    addText(text, opts = {}) {
      objects.push(textObject(text, opts, size, objects.length));
      return this;
    },
  }, 'slide');
}

// src/pptxgen.ts:720-736
function dimension(value, key) {
  check(Number.isFinite(value) && value >= 1 && value <= 56, 'pres.defineLayout', key, value);
  return Math.round(value * 914400);
}

// src/pptxgen.ts:553-560,585-590
function outputType(input) {
  if (input === null) return 'blob';
  const { outputType = 'blob' } = options('pres.write', typeof input === 'string' ? { outputType: input } : input);
  // src/pptxgen.ts:552-557 handles exact STREAM before JSZip 3.10.2
  // lib/object.js:330-342 lowercases the types listed in lib/support.js:3-12.
  check(typeof outputType === 'string', 'pres.write', 'outputType', outputType);
  if (outputType === '') return 'blob';
  const type = outputType === 'STREAM' ? 'nodebuffer' : outputType.toLowerCase();
  const types = ['array', 'arraybuffer', 'base64', 'binarystring', 'blob', 'string', 'uint8array'];
  if (typeof Buffer !== 'undefined') types.push('nodebuffer');
  check(types.includes(type), 'pres.write', 'outputType', outputType);
  return type;
}

function convert(bytes, type) {
  switch (type) {
    case 'array': return Array.from(bytes);
    case 'uint8array': return bytes;
    case 'arraybuffer': return new Uint8Array(bytes).buffer;
    case 'blob': return new Blob([bytes], { type: 'application/zip' });
    case 'nodebuffer': return Buffer.from(bytes);
    default: {
      const chunks = [];
      for (let i = 0; i < bytes.length; i += 16384) {
        chunks.push(String.fromCharCode(...bytes.subarray(i, i + 16384)));
      }
      const binary = chunks.join('');
      return type === 'base64' ? btoa(binary) : binary;
    }
  }
}

function buildError(cause) {
  let detail = cause;
  if (typeof cause === 'string') {
    try { detail = JSON.parse(cause); } catch { /* Non-JSON backend failure. */ }
  }
  const error = new PptxGenJSCompatError('BUILD', 'pres.write');
  error.cause = cause;
  error.path = detail?.path;
  error.rustCode = detail?.code;
  if (detail?.message) error.message += ' ' + detail.message;
  return error;
}

export function createPptxGenJS(backend, clock = () => new Date()) {
  return class PptxGenJS {
    constructor() {
      const layouts = new Map(Object.entries(sizes));
      let layout, slideSize = sizes.LAYOUT_16x9;
      const slides = [];
      // src/pptxgen.ts:328-335. Keep constructor defaults separate from slide recording.
      const props = {
        author: 'PptxGenJS', company: 'PptxGenJS', revision: '1',
        title: 'PptxGenJS Presentation', subject: 'PptxGenJS Presentation',
      };
      for (const key of Object.keys(props)) {
        Object.defineProperty(this, key, {
          get: () => props[key],
          set(value) { props[key] = check(typeof value === 'string', 'pres.' + key, undefined, value); },
        });
      }
      // src/pptxgen.ts:119-131,659-679
      Object.defineProperty(this, 'layout', {
        get: () => layout,
        set(value) {
          layout = check(layouts.has(value), 'pres.layout', undefined, value);
          slideSize = layouts.get(layout);
        },
      });
      Object.assign(this, {
        ShapeType,
        defineLayout(input) {
          const { name, width, height } = options('pres.defineLayout', input);
          check(typeof name === 'string' && name.length, 'pres.defineLayout', 'name', name);
          layouts.set(name, { cx: dimension(width, 'width'), cy: dimension(height, 'height') });
        },
        addSlide(input = {}) {
          options('pres.addSlide', input);
          const { name, part } = backend.blankDeckInfo.masters[0].layouts[6];
          const existing = { master: 0, layout: 6, name, part };
          const record = { layout: { existing }, hidden: false, background: null, slideNumber: null, notes: null, objects: [] };
          slides.push(record);
          return slideModel(record, slideSize);
        },
        // PptxGenJS v4.0.1 src/pptxgen.ts:552-554,568-578
        async stream(input = {}) {
          options('pres.stream', input, []);
          return this.write('STREAM');
        },
        // PptxGenJS v4.0.1 src/pptxgen.ts:596-631
        async writeFile(input = {}) {
          const api = 'pres.writeFile';
          if (typeof input === 'string') input = { fileName: input };
          const { fileName: raw = 'Presentation.pptx' } = options(api, input, ['fileName']);
          check(typeof raw === 'string', api, 'fileName', raw);
          const fileName = raw.toLowerCase().endsWith('.pptx') ? raw : raw + '.pptx';
          if (typeof process !== 'undefined' && process.versions?.node && process.release?.name === 'node') {
            const data = await this.write('nodebuffer');
            const fsModule = 'node:fs/promises';
            const { writeFile } = await import(fsModule);
            await writeFile(fileName, data);
          } else {
            const anchor = document.createElement('a');
            const url = URL.createObjectURL(await this.write());
            try {
              anchor.href = url;
              anchor.download = fileName;
              document.body.append(anchor);
              anchor.click();
            } finally {
              anchor.remove();
              setTimeout(() => URL.revokeObjectURL(url), 1000);
            }
          }
          return fileName;
        },
        async write(input = {}) {
          const type = outputType(input);
          // src/gen-xml.ts:1522-1523
          const created = clock().toISOString().slice(0, 19) + 'Z';
          const plan = { version: 1, base: null, created, presentation: { slideSize, props }, slides };
          let bytes;
          try {
            bytes = await backend.build(null, JSON.stringify(plan));
          } catch (cause) {
            throw buildError(cause);
          }
          return convert(bytes, type);
        },
      });
      return facade(this, 'pres');
    }
  };
}
