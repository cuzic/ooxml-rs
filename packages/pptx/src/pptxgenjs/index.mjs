import { check, options, PptxGenJSCompatError, shapeObject, textObject } from './normalize.mjs';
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

// src/slide.ts:135-140,202-204,241-244; src/gen-xml.ts:1579-1582
function slideModel(record, size) {
  const objects = record.objects;
  return facade({
    get hidden() { return record.hidden; },
    set hidden(value) { record.hidden = check(typeof value === 'boolean', 'slide.hidden', undefined, value); },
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

// PptxGenJS v4.0.1 src/pptxgen.ts:693-710 with §4b refusals. Slides
// without a section title join the trailing Default-N section when
// there is one (CASE 1, :701), else start Default-N numbered from the
// default sections so far (CASE 2, :704-708); with no sections at all
// the slide stays outside every section. A title takes the first
// match (:694), refused when unknown (upstream only warns, :695) and
// when it is not the last section (§4b; upstream pushes into any
// match, :696, and breaks the concatenation invariant).
function sectionOf(sections, sectionTitle) {
  if (sectionTitle === undefined || sectionTitle === '') {
    if (sections.length === 0) return null;
    const last = sections.length - 1;
    if (sections[last].type === 'default') return { new: last };
    const n = sections.filter(section => section.type === 'default').length + 1;
    sections.push({ title: 'Default-' + n, type: 'default' });
    return { new: last + 1 };
  }
  check(typeof sectionTitle === 'string', 'pres.addSlide', 'sectionTitle', sectionTitle);
  const found = sections.findIndex(section => section.title === sectionTitle);
  if (found < 0) throw new PptxGenJSCompatError('NOT_FOUND', 'pres.addSlide', 'sectionTitle', sectionTitle);
  if (found !== sections.length - 1) {
    throw new PptxGenJSCompatError('SECTION_ORDER', 'pres.addSlide', 'sectionTitle', sectionTitle);
  }
  return { new: found };
}

export function createPptxGenJS(backend, clock = () => new Date()) {
  return class PptxGenJS {
    constructor() {
      const layouts = new Map(Object.entries(sizes));
      let layout, slideSize = sizes.LAYOUT_16x9;
      const slides = [];
      // PptxGenJS v4.0.1 src/pptxgen.ts:644-648,704-708. Entries are user
      // sections from addSection and automatic Default-N sections; only
      // titles cross into the plan, in this order.
      const sections = [];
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
        // PptxGenJS v4.0.1 src/pptxgen.ts:640-652. Upstream only warns
        // without an argument or a title, then still records (:641-648);
        // a missing title and a bad order are refused here instead (§5).
        // Order follows splice (:650): absent or 0 appends, past the end
        // clamps to the end; a middle position inserts an empty section.
        addSection(input) {
          const { title, order } = options('pres.addSection', input);
          check(typeof title === 'string' && title.length > 0, 'pres.addSection', 'title', title);
          const entry = { title, type: 'user' };
          if (order === undefined || order === 0) sections.push(entry);
          else {
            check(Number.isInteger(order) && order > 0, 'pres.addSection', 'order', order);
            // Upstream keeps slides on the section object. Our plan
            // refers to sections by position, so shift those references.
            if (order < sections.length) {
              for (const { section } of slides) {
                if (section && section.new >= order) section.new++;
              }
            }
            sections.splice(order, 0, entry);
          }
        },
        addSlide(input = {}) {
          const { sectionTitle } = options('pres.addSlide', input);
          const { name, part } = backend.blankDeckInfo.masters[0].layouts[6];
          const existing = { master: 0, layout: 6, name, part };
          const record = {
            layout: { existing }, hidden: false, notes: null,
            section: sectionOf(sections, sectionTitle), objects: [],
          };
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
          const plan = {
            version: 1, base: null, created, presentation: { slideSize, props },
            sections: sections.map(({ title }) => ({ title })), slides,
          };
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
