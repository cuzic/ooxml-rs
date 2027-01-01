import { tablePages } from './auto-page.mjs';
import { IMG_BROKEN } from './img-broken.mjs';
import { canRasterize, loadMedia, rasterizeSvg, sniffKind } from './media.mjs';
import { backgroundProp, check, DEF_SLIDE_MARGIN, imageObject, masterDefinition, mediaSources, options, PptxGenJSCompatError, shapeObject, slideColor, slideNumberProp, textObject } from './normalize.mjs';
import { shapes, ShapeType } from './presets.mjs';

export { PptxGenJSCompatError };

// PptxGenJS v4.0.1 src/core-enums.ts:305-316,710-721
const SchemeColor = Object.freeze({
  text1: 'tx1', text2: 'tx2', background1: 'bg1', background2: 'bg2',
  accent1: 'accent1', accent2: 'accent2', accent3: 'accent3',
  accent4: 'accent4', accent5: 'accent5', accent6: 'accent6',
});
const colors = Object.freeze(Object.fromEntries(
  Object.entries(SchemeColor).map(([key, value]) => [key.toUpperCase(), value]),
));

// src/pptxgen.ts:315-335
const sizes = {
  LAYOUT_16x9: { cx: 9144000, cy: 5143500 },
  LAYOUT_16x10: { cx: 9144000, cy: 5715000 },
  LAYOUT_4x3: { cx: 9144000, cy: 6858000 },
  LAYOUT_WIDE: { cx: 12192000, cy: 6858000 },
};

// src/slide.ts:48,156-158,231: the slides that received the later pages of
// the slide's last addTable, by record. Unset until its first addTable.
const autoPaged = new WeakMap();
// Slide record -> the layout its slide model resolves placeholders against.
const layoutOf = new WeakMap();

// src/pptxgen.ts:495-498, src/gen-objects.ts:1121-1133: at export every placeholder of a
// defineSlideMaster layout that the slide left empty, of any type, gets empty text with the
// placeholder's options, in layout order after the slide's objects (`exportSlot` lets the
// pic, chart, tbl and media slots addText refuses take it; the wasm builder brings each to the front).
function withPlaceholders(slide, size) {
  const layout = layoutOf.get(slide);
  if (!layout?.defined) return slide;
  const extra = layout.placeholders.flatMap((p, i) => layout.used.has(i) ? []
    : [textObject([{ text: '' }], { placeholder: p.name }, size, slide.objects.length, { ...layout, used: new Set(), exportSlot: true })]);
  return extra.length ? { ...slide, objects: [...slide.objects, ...extra] } : slide;
}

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

// src/slide.ts:80-154,202-204,241-244; src/gen-xml.ts:1579-1582
function slideModel(record, size, layout, addTables) {
  const objects = record.objects;
  // Getters return the assigned options in input shape, as upstream does,
  // but deeply frozen (see deepFreeze); the normalized plan lives on the
  // record.
  let backgroundSrc = null, slideNumberSrc = layout.numberSrc ?? null, bkgdSrc, colorSrc, ink;
  return facade({
    // src/slide.ts:86-92: the deprecated string form fills in the background
    // colour only when the background has none, and a later `background`
    // colour is replaced by it (src/gen-objects.ts:1144-1147). Both would
    // drop a value silently (§5), so ours refuses the assignment that loses:
    // `bkgd` over a set background, and a `background` colour after `bkgd`.
    // The object form has no output of its own upstream: refused by the
    // colour check. `null` only clears the string (no output), and the
    // string already in effect again changes nothing: both are accepted.
    get bkgd() { return bkgdSrc; },
    set bkgd(value) {
      if (value === null || (value === bkgdSrc && backgroundSrc?.color === value)) {
        bkgdSrc = value;
        return;
      }
      const solid = slideColor(value, 'slide.bkgd');
      check(backgroundSrc === null, 'slide.bkgd', undefined, value);
      record.background = { solid };
      backgroundSrc = deepFreeze({ color: value });
      bkgdSrc = value;
    },
    // src/slide.ts:122-125; src/gen-objects.ts:1013: the text colour of later
    // addText calls that set none (after the run's and the shape's own).
    get color() { return colorSrc; },
    set color(value) {
      ink = value === null ? undefined : slideColor(value, 'slide.color');
      colorSrc = value;
    },
    get newAutoPagedSlides() { return autoPaged.get(record); },
    get hidden() { return record.hidden; },
    set hidden(value) { record.hidden = check(typeof value === 'boolean', 'slide.hidden', undefined, value); },
    get background() { return backgroundSrc; },
    set background(value) {
      // null clears the setting, as upstream (src/slide.ts:108-112).
      const { plan, src } = value === null ? { plan: null, src: null } : backgroundProp(value);
      check(!(bkgdSrc != null && plan?.solid), 'slide.background', 'color', value?.color);
      record.background = plan;
      backgroundSrc = deepFreeze(src);
    },
    get slideNumber() { return slideNumberSrc; },
    set slideNumber(value) {
      const { plan, src } = value === null ? { plan: null, src: null } : slideNumberProp(value, size);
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
    addTable(rows, opts = {}) {
      // The layout's margin sets the default width and autoPage's area (src/gen-objects.ts:859-864).
      // src/pptxgen.ts:119-128,315-325: a built-in layout assigned by name has no _sizeW (#990).
      addTables(tablePages(rows, opts, { ...size, margin: layout.margin, named: Object.values(sizes).includes(size) }));
      return this;
    },

    // src/gen-objects.ts:385-470. The `Image N` default counts the slide's images (:404).
    addImage(opts = {}) {
      objects.push(imageObject(opts, size, objects.filter(object => object.kind === 'picture').length));
      return this;
    },
    addText(text, opts = {}) {
      objects.push(textObject(text, opts, size, objects.length, layout, ink));
      return this;
    },
  }, 'slide');
}

// src/pptxgen.ts:720-736
function dimension(value, key) {
  check(Number.isFinite(value) && value >= 1 && value <= 56, 'pres.defineLayout', key, value);
  return Math.round(value * 914400);
}

// PptxGenJS v4.0.1 src/pptxgen.ts:552-560,585-593; src/core-interfaces.ts:1686-1701
// `compression` applies only to the default Blob output and to STREAM; an
// explicit outputType stores (no compression option, src/pptxgen.ts:553-557).
// Unspecified compression keeps `to_bytes()`; specified true/false maps to
// `to_bytes_with_compression` (STREAM applies, explicit outputType stores).
function outputType(input) {
  if (input === null) return { type: 'blob', compressed: undefined };
  const raw = typeof input === 'string' ? { outputType: input } : input;
  const opts = options('pres.write', raw);
  const { compression } = opts;
  if (compression !== undefined) check(typeof compression === 'boolean', 'pres.write', 'compression', compression);
  let { outputType } = opts;
  const missing = outputType === undefined;
  if (missing) outputType = 'blob';
  // src/pptxgen.ts:552-557 handles exact STREAM before JSZip 3.10.2
  // lib/object.js:330-342 lowercases the types listed in lib/support.js:3-12.
  check(typeof outputType === 'string', 'pres.write', 'outputType', outputType);
  if (outputType === '') return { type: 'blob', compressed: compression };
  const type = outputType === 'STREAM' ? 'nodebuffer' : outputType.toLowerCase();
  const types = ['array', 'arraybuffer', 'base64', 'binarystring', 'blob', 'string', 'uint8array'];
  if (typeof Buffer !== 'undefined') types.push('nodebuffer');
  check(types.includes(type), 'pres.write', 'outputType', outputType);
  const compressed = compression === undefined ? undefined
    : outputType === 'STREAM' || missing ? compression : false;
  return { type, compressed };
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

function buildError(cause, api = 'pres.write') {
  let detail = cause;
  if (typeof cause === 'string') {
    try { detail = JSON.parse(cause); } catch { /* Non-JSON backend failure. */ }
  }
  const error = new PptxGenJSCompatError('BUILD', api);
  error.cause = cause;
  error.path = detail?.path;
  error.rustCode = detail?.code;
  if (detail?.message) error.message += ' ' + detail.message;
  return error;
}

// ADR-0037 §4 (load extension, not a PptxGenJS API): copy the bytes so later
// edits of the caller's buffer cannot change the base the plan fingerprints.
async function loadBytes(input) {
  const api = 'PptxGenJS.load';
  if (typeof Blob !== 'undefined' && input instanceof Blob) return new Uint8Array(await input.arrayBuffer());
  if (input instanceof ArrayBuffer) return new Uint8Array(input.slice(0));
  check(ArrayBuffer.isView(input), api, 'bytes', input);
  return new Uint8Array(input.buffer.slice(input.byteOffset, input.byteOffset + input.byteLength));
}

// ADR-0037 §4, existing layouts only.
function resolveLayout(info, { masterName, layoutPart }) {
  const api = 'pres.addSlide';
  const all = info.masters.flatMap((master, m) => master.layouts.map((layout, l) => ({ master: m, layout: l, info: layout })));
  let hits, option, value;
  if (masterName !== undefined && layoutPart !== undefined) check(false, api, 'layoutPart', layoutPart);
  if (layoutPart !== undefined) {
    check(typeof layoutPart === 'string', api, 'layoutPart', layoutPart);
    [option, value, hits] = ['layoutPart', layoutPart, all.filter(l => l.info.part === layoutPart)];
  } else if (masterName !== undefined) {
    check(typeof masterName === 'string', api, 'masterName', masterName);
    [option, value, hits] = ['masterName', masterName, all.filter(l => l.info.name === masterName)];
  } else {
    hits = (info.masters[0]?.layouts ?? []).flatMap((layout, l) => (layout.type === 'blank' ? [{ master: 0, layout: l, info: layout }] : []));
  }
  if (hits.length === 0) throw new PptxGenJSCompatError('NOT_FOUND', api, option, value);
  if (hits.length > 1) throw new PptxGenJSCompatError('AMBIGUOUS', api, option, value);
  const [{ master, layout, info: found }] = hits;
  return { existing: { master, layout, name: found.name, part: found.part }, info: found };
}

// PptxGenJS v4.0.1 src/pptxgen.ts:693-710 with §4b refusals. Slides
// without a section title join the trailing Default-N section when
// there is one (CASE 1, :701), else start Default-N numbered from the
// default sections so far (CASE 2, :704-708); with no sections at all
// the slide stays outside every section. A title takes the first
// match (:694), refused when unknown (upstream only warns, :695) and
// when it is not the last section (§4b; upstream pushes into any
// match, :696, and breaks the concatenation invariant).
function sectionOf(sections, sectionTitle, api = 'pres.addSlide') {
  if (sectionTitle === undefined || sectionTitle === '') {
    if (sections.length === 0) return null;
    const last = sections.length - 1;
    if (sections[last].type === 'default') return { new: last };
    const n = sections.filter(section => section.type === 'default').length + 1;
    // §4b: a Default-N upstream would create is refused when the deck has that name.
    const title = 'Default-' + n;
    check(!sections.some(section => section.type === 'existing' && section.title === title), api, 'sectionTitle', title);
    sections.push({ title, type: 'default' });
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

// `probe` is for the ADR-0037 compatibility harness only (the package entries
// never pass it): it receives a function returning the current slide count.
export function createPptxGenJS(backend, clock = () => new Date(), probe = undefined) {
  // Set by `load` for the synchronous `new` that follows it.
  let loading = null;
  return class PptxGenJS {
    // ADR-0037 §4: a deck made by `load` keeps its slides untouched and appends
    // new ones; it carries no constructor defaults (M4). Not a PptxGenJS API.
    static async load(input) {
      const base = await loadBytes(input);
      let info;
      try {
        info = JSON.parse(backend.inspect(base));
      } catch (cause) {
        throw buildError(cause, 'PptxGenJS.load');
      }
      loading = { base, info };
      try {
        return new this();
      } finally {
        loading = null;
      }
    }

    constructor() {
      const loaded = loading;
      loading = null;
      const deck = loaded ? loaded.info : backend.blankDeckInfo;
      const layouts = new Map(Object.entries(sizes));
      // src/pptxgen.ts:334-340: the default layout is a copy that carries _sizeW.
      let layout, slideSize = loaded ? loaded.info.slideSize : { ...sizes.LAYOUT_16x9 };
      // views[i] is the slide object of slides[i], so autoPage returns the
      // same object the caller already holds for a reused slide.
      const slides = [], views = [], definitions = [];
      probe?.(() => slides.length);
      // PptxGenJS v4.0.1 src/pptxgen.ts:644-648,704-708. Entries are the
      // deck's own sections (`existing`, loaded decks), user sections from
      // addSection and automatic Default-N sections; only the new ones cross
      // into the plan, in this order.
      const sections = deck.sections.map(({ name }) => ({ title: name, type: 'existing' }));
      const existing = sections.length;
      // src/pptxgen.ts:328-335. Keep constructor defaults separate from slide
      // recording. A loaded deck has none: only assigned properties enter the plan.
      const props = loaded ? {} : {
        author: 'PptxGenJS', company: 'PptxGenJS', revision: '1',
        title: 'PptxGenJS Presentation', subject: 'PptxGenJS Presentation',
      };
      for (const key of ['author', 'company', 'revision', 'title', 'subject']) {
        Object.defineProperty(this, key, {
          get: () => props[key],
          set(value) { props[key] = check(typeof value === 'string', 'pres.' + key, undefined, value); },
        });
      }
      // src/pptxgen.ts:119-131,659-679
      Object.defineProperty(this, 'layout', {
        get: () => layout,
        set(value) {
          check(layouts.has(value), 'pres.layout', undefined, value);
          const size = layouts.get(value);
          // §4: a loaded deck keeps its size; the same size is accepted and changes nothing.
          if (loaded) check(size.cx === deck.slideSize.cx && size.cy === deck.slideSize.cy, 'pres.layout', undefined, value);
          layout = value;
          slideSize = size;
        },
      });
      // PptxGenJS v4.0.1 src/pptxgen.ts:219-226,341; src/gen-xml.ts:1780-1784.
      // Only an explicit assignment enters the plan (ADR-0037 §4 M4).
      let rtlMode = false, rtlAssigned = false;
      Object.defineProperty(this, 'rtlMode', {
        get: () => rtlMode,
        set(value) {
          rtlMode = check(typeof value === 'boolean', 'pres.rtlMode', undefined, value);
          rtlAssigned = true;
        },
      });
      // PptxGenJS v4.0.1 src/pptxgen.ts:194-201; src/core-interfaces.ts:462-475;
      // src/gen-xml.ts:1767-1769. Falsy faces fall back to the defaults upstream,
      // which the template already carries, so only truthy faces enter the plan.
      // The getter returns a validating view of the stored faces rather than the
      // faces themselves: each per-property change validates synchronously
      // (ADR-0037 §5) and a rejection leaves the stored faces unchanged.
      const themeKeys = ['headFontFace', 'bodyFontFace'];
      let theme;
      function checkThemeFace(key, value) {
        if (!themeKeys.includes(key)) {
          throw new PptxGenJSCompatError('UNSUPPORTED_OPTION', 'pres.theme', String(key), value);
        }
        if (value !== undefined) check(typeof value === 'string', 'pres.theme', key, value);
      }
      function themeView(current) {
        return new Proxy({}, {
          get(target, key, receiver) {
            if (themeKeys.includes(key)) return current[key];
            return Reflect.get(target, key, receiver);
          },
          has(target, key) {
            return key in current || key in target;
          },
          ownKeys() {
            return themeKeys.filter(key => key in current);
          },
          getOwnPropertyDescriptor(target, key) {
            if (!themeKeys.includes(key)) return Reflect.getOwnPropertyDescriptor(target, key);
            if (!(key in current)) return undefined;
            return { value: current[key], writable: true, enumerable: true, configurable: true };
          },
          set(target, key, value) {
            checkThemeFace(key, value);
            current[key] = value;
            return true;
          },
          deleteProperty(target, key) {
            checkThemeFace(key, undefined);
            delete current[key];
            return true;
          },
          defineProperty(target, key, descriptor) {
            checkThemeFace(key, descriptor.value);
            check('value' in descriptor, 'pres.theme', String(key), descriptor);
            current[key] = descriptor.value;
            return true;
          },
        });
      }
      Object.defineProperty(this, 'theme', {
        get: () => theme === undefined ? undefined : themeView(theme),
        set(value) {
          // §4: the theme is shared with every existing slide, so it is never restyled.
          check(!loaded, 'pres.theme', undefined, value);
          const faces = options('pres.theme', value, themeKeys);
          for (const key of themeKeys) {
            if (faces[key] !== undefined) check(typeof faces[key] === 'string', 'pres.theme', key, faces[key]);
          }
          theme = faces;
        },
      });
      Object.assign(this, {
        ShapeType, shapes, SchemeColor, colors,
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
          // §4b: a title equal to an existing section's is refused.
          check(!sections.some(s => s.type === 'existing' && s.title === title), 'pres.addSection', 'title', title);
          const entry = { title, type: 'user' };
          if (order === undefined || order === 0) sections.push(entry);
          else {
            check(Number.isInteger(order) && order > 0, 'pres.addSection', 'order', order);
            // §4b: the section may not go before an existing one.
            if (order < existing) throw new PptxGenJSCompatError('SECTION_ORDER', 'pres.addSection', 'order', order);
            // Upstream keeps slides on the section object. Our plan
            // refers to sections by position, so shift those references.
            for (const { section } of slides) {
              if (section && section.new >= order) section.new++;
            }
            sections.splice(order, 0, entry);
          }
        },
        defineSlideMaster(input) {
          if (!deck.masters.length) throw new PptxGenJSCompatError('NOT_FOUND', 'pres.defineSlideMaster', 'master');
          const taken = name => definitions.some(d => d.plan.name === name)
            || deck.masters.some(m => m.layouts.some(l => l.name === name));
          const definition = masterDefinition(input, slideSize, taken);
          // ADR-0036 §2. Each new layout starts with only master 0's indices
          // reserved. Title has no idx and the number is allocated last.
          const used = new Set(deck.masters[0].placeholderIndices);
          let next = 10;
          // `style` is what addText into the placeholder takes over (src/gen-objects.ts:1021-1026).
          definition.placeholders = definition.plan.placeholders.map(({ name, kind: type, rect }, i) => {
            const style = definition.placeholderStyles[i];
            if (type === 'title') return { name, type, idx: null, style, rect };
            while (used.has(next)) next++;
            return { name, type, idx: next++, style, rect };
          });
          definition.numberSrc = deepFreeze(definition.numberSrc);
          definitions.push(definition);
        },
        addSlide(input = {}) {
          const { sectionTitle, ...pick } = options('pres.addSlide', input, loaded ? 'pres.addSlide.loaded' : definitions.length ? 'pres.addSlide.defined' : 'pres.addSlide');
          // Blank decks: the template's Blank layout (ADR-0012 §8). Resolve
          // before touching the sections so a refusal records nothing.
          const blank = deck.masters[0].layouts[6];
          // src/pptxgen.ts:670-679, ADR-0037 §4. Session definitions win.
          const defined = definitions.findIndex(d => d.plan.name === pick.masterName);
          if (defined >= 0) check(pick.layoutPart === undefined, 'pres.addSlide', 'layoutPart', pick.layoutPart);
          if (!loaded && defined < 0 && pick.masterName !== undefined)
            throw new PptxGenJSCompatError('NOT_FOUND', 'pres.addSlide', 'masterName', pick.masterName);
          const found = defined >= 0 ? { info: definitions[defined] }
            : loaded ? resolveLayout(deck, pick)
            : { existing: { master: 0, layout: 6, name: blank.name, part: blank.part }, info: blank };
          const record = {
            layout: defined >= 0 ? { defined } : { existing: found.existing }, hidden: false, background: null, slideNumber: defined >= 0 ? undefined : null, notes: null,
            section: sectionOf(sections, sectionTitle), objects: [],
          };
          slides.push(record);
          const info = { defined: defined >= 0, numberSrc: found.info.numberSrc, placeholders: found.info.placeholders,
            margin: found.info.margin ?? DEF_SLIDE_MARGIN };
          // src/gen-objects.ts:965-988. Reuse following slides before adding
          // slides on the same layout. Resolve the default section before
          // publishing any table, since sectionOf can refuse a collision.
          // Every page's slide gets an empty list (its own page addTable,
          // :982), then the calling slide gets the slides of pages 2..n (:985,
          // src/slide.ts:231), reused ones included; each addTable replaces it.
          const open = at => {
            const addTables = pages => {
              // src/pptxgen.ts:387-396: a page's new slide continues the last section when the
              // deck's last slide is in it, else takes addSlide()'s default section.
              const lastIn = sections.length && slides.at(-1).section?.new === sections.length - 1;
              const section = at + pages.length > slides.length
                ? sectionOf(sections, lastIn ? sections.at(-1).title : undefined, 'slide.addTable') : null;
              pages.forEach((table, index) => {
                if (at + index === slides.length) {
                  slides.push({
                    layout: record.layout, hidden: false, background: null, notes: null,
                    slideNumber: defined >= 0 ? undefined : null, section: section && { ...section }, objects: [],
                  });
                  open(slides.length - 1);
                }
                if (table) slides[at + index].objects.push(table);
                autoPaged.set(slides[at + index], []);
              });
              autoPaged.set(slides[at], views.slice(at + 1, at + pages.length));
            };
            const layout = { ...info, used: new Set() };
            layoutOf.set(slides[at], layout);
            return views[at] = slideModel(slides[at], slideSize, layout, addTables);
          };
          return open(slides.length - 1);
        },
        // PptxGenJS v4.0.1 src/pptxgen.ts:552-554,568-578; src/core-interfaces.ts:1686-1693
        async stream(input = {}) {
          const { compression } = options('pres.stream', input, ['compression']);
          if (compression !== undefined) check(typeof compression === 'boolean', 'pres.stream', 'compression', compression);
          return this.write(compression === undefined ? 'STREAM' : { outputType: 'STREAM', compression });
        },
        // PptxGenJS v4.0.1 src/pptxgen.ts:596-631; src/core-interfaces.ts:1702-1708
        async writeFile(input = {}) {
          const api = 'pres.writeFile';
          if (typeof input === 'string') input = { fileName: input };
          const { fileName: raw = 'Presentation.pptx', compression } = options(api, input, ['fileName', 'compression']);
          check(typeof raw === 'string', api, 'fileName', raw);
          if (compression !== undefined) check(typeof compression === 'boolean', api, 'compression', compression);
          const fileName = raw.toLowerCase().endsWith('.pptx') ? raw : raw + '.pptx';
          if (typeof process !== 'undefined' && process.versions?.node && process.release?.name === 'node') {
            const data = await this.write(compression === undefined ? 'nodebuffer' : { outputType: 'nodebuffer', compression });
            const fsModule = 'node:fs/promises';
            const { writeFile } = await import(fsModule);
            await writeFile(fileName, data);
          } else {
            const anchor = document.createElement('a');
            const url = URL.createObjectURL(await this.write(compression === undefined ? undefined : { compression }));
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
          const { type, compressed } = outputType(input);
          // src/gen-xml.ts:1522-1523
          const created = clock().toISOString().slice(0, 19) + 'Z';
          // A loaded deck keeps its size (§4), so only assigned settings enter the plan.
          const presentation = loaded ? { props } : { slideSize, props };
          if (rtlAssigned) presentation.rtl = rtlMode;
          if (theme?.headFontFace || theme?.bodyFontFace) {
            presentation.themeFonts = {
              ...(theme.headFontFace ? { major: theme.headFontFace } : {}),
              ...(theme.bodyFontFace ? { minor: theme.bodyFontFace } : {}),
            };
          }
          // Media are read at write time (src/gen-media.ts:54-102), one entry per
          // distinct source in plan order; the bytes cross the boundary
          // concatenated, next to the plan text (ADR-0037 S1b).
          const entries = [], indexOf = new Map(), svgOf = new Map(), found = new Map();
          const add = (key, entry) => {
            if (!found.has(key)) found.set(key, entries.push(entry) - 1);
            return found.get(key);
          };
          const note = object => {
            const source = mediaSources.get(object);
            if (!source) return;
            const key = source.kind + ' ' + (source.path ?? 'data:' + source.data);
            const index = add(key, source);
            if (source.kind !== 'svg') return indexOf.set(object, index);
            // src/gen-media.ts:136-190: an SVG needs a PNG next to it (`isSvgPng`), the fixed
            // IMG_BROKEN in Node and a canvas rendering in browsers (after Rust checked the SVG, below).
            svgOf.set(object, index);
            indexOf.set(object, add('fallback ' + key, { kind: 'png', bytes: IMG_BROKEN, of: index }));
          };
          for (const slide of [...definitions.map(d => d.plan), ...slides]) {
            if (slide.background?.image) note(slide.background.image);
            slide.objects.forEach(note);
          }
          const mediaBytes = await Promise.all(entries.map(entry => entry.bytes ?? loadMedia(entry)));
          // Slides address sections by position in `sections`; the plan counts
          // only the new ones and names an existing one (§4b).
          const planSlides = slides.map(slide => withPlaceholders(slide, slideSize)).map(slide => {
            if (!slide.section || slide.section.new >= existing) {
              return slide.section ? { ...slide, section: { new: slide.section.new - existing } } : slide;
            }
            const k = slide.section.new;
            return { ...slide, section: { existing: k, name: sections[k].title } };
          });
          const buildOnce = async () => {
            const kinds = mediaBytes.map((bytes, i) => sniffKind(bytes) ?? entries[i].kind);
            const blob = new Uint8Array(mediaBytes.reduce((n, bytes) => n + bytes.length, 0));
            mediaBytes.reduce((at, bytes) => (blob.set(bytes, at), at + bytes.length), 0);
            const plan = {
              version: 1, base: loaded ? { sha256: deck.sha256 } : null, created, presentation,
              ...(entries.length ? { media: kinds.map((kind, i) => ({ kind, len: mediaBytes[i].length })) } : {}),
              ...(definitions.length ? { layouts: definitions.map(d => d.plan) } : {}),
              sections: sections.slice(existing).map(({ title }) => ({ title })), slides: planSlides,
            };
            const text = JSON.stringify(plan, (key, value) => {
              const source = value && typeof value === 'object' ? mediaSources.get(value) : undefined;
              return source ? { ...value, media: indexOf.get(value), ...(svgOf.has(value) ? { svg: svgOf.get(value) } : {}) } : value;
            });
            try {
              return await backend.build(loaded ? loaded.base : null, text, compressed, entries.length ? blob : undefined);
            } catch (cause) {
              const error = buildError(cause);
              // Name the image behind a `/media/N` path (path, or the data URI's head).
              const n = /^\/media\/(\d+)/.exec(error.path ?? '')?.[1];
              if (n !== undefined && entries[n]) {
                const source = entries[entries[n].of ?? n];
                error.source = source.path ?? 'data:' + source.data.slice(0, 32);
              }
              throw error;
            }
          };
          let bytes = await buildOnce();
          // Only a build that passed Rust's SVG checks (DTD, external references, scripts) gets here;
          // the browser then renders each SVG and builds again with the real PNG.
          const fallbacks = entries.flatMap((entry, i) => entry.of === undefined ? [] : [i]);
          if (fallbacks.length && canRasterize()) {
            for (const i of fallbacks) mediaBytes[i] = await rasterizeSvg(mediaBytes[entries[i].of], entries[entries[i].of]);
            bytes = await buildOnce();
          }
          return convert(bytes, type);
        },
      });
      return facade(this, 'pres');
    }
  };
}
