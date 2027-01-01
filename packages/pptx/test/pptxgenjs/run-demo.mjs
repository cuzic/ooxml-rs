// ADR-0037 § Conformance "Running a demo": run one vendored demo module on one
// library and record, per harness id, the APIs and options used and any refusal.
//
// Usage: node run-demo.mjs upstream|ours MODULE OUT.pptx OUT.json
//
// One process per library and module, so neither library sees option objects
// the other one mutated (upstream rewrites some options in place at export).
// The recording proxy below is the test-only hook: the package exports nothing
// for it. A refused call is recorded on its slide (or on the module, for
// presentation-level calls) and replaced by an inert value so the module runs on.
import { registerHooks } from 'node:module';
import { writeFileSync } from 'node:fs';
import { contracts } from '../../pptxgenjs-option-contracts.mjs';

const [lib, moduleName, outPptx, outJson] = process.argv.slice(2);
if (!['upstream', 'ours'].includes(lib) || !moduleName || !outJson) {
  throw new Error('usage: node run-demo.mjs upstream|ours MODULE OUT.pptx OUT.json');
}
const upstreamDir = new URL('./upstream/', import.meta.url);

// masters.mjs imports "../modules/enums.mjs" (upstream's directory layout);
// the vendored modules sit side by side.
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.startsWith(upstreamDir.href) && specifier.startsWith('../modules/')) {
      return next(new URL(specifier.slice('../modules/'.length), upstreamDir).href, context);
    }
    return next(specifier, context);
  },
});

// Both libraries see the same clock and random numbers: docProps times and
// `demo_chart.mjs:2396` (ADR-0037 note of 2026-12-28, "Non-determinism").
const FIXED = Date.UTC(2027, 0, 1);
const RealDate = Date;
globalThis.Date = class extends RealDate {
  constructor(...args) { super(...(args.length ? args : [FIXED])); }
  static now() { return FIXED; }
};
let seed = 1;
Math.random = () => (seed = (seed * 16807) % 2147483647) / 2147483647; // Park-Miller

// demo_image.mjs:217 reads `".." + IMAGE_PATHS.ccLicenseComp.path` relative to
// the working directory; from "/" that is the absolute path.
process.chdir('/');

const MODULES = {
  demo_text: 'genSlides_Text', demo_shape: 'genSlides_Shape', demo_image: 'genSlides_Image',
  demo_master: 'genSlides_Master', demo_table: 'genSlides_Table', demo_chart: 'genSlides_Chart',
  demo_media: 'genSlides_Media',
};
// § "Running a demo", Setup table: the M1 modules skip createMasterSlides.
const M1_MODULES = ['demo_text', 'demo_shape', 'demo_image'];

// Slide count of the deck being built, read at each addSlide and at the end.
// Upstream has a `slides` getter; ours is built like src/pptxgenjs.js and
// src/pptxgenjs-node.js with the test-only `probe` of createPptxGenJS, so
// slides ours adds itself (autoPage) are counted too.
let slideCount;
let PptxGenJS;
if (lib === 'upstream') {
  PptxGenJS = (await import('pptxgenjs')).default;
} else {
  const { readFile } = await import('node:fs/promises');
  const { default: init, build, inspect } = await import('../../wasm/ooxml_pptx_wasm.js');
  const { createPptxGenJS } = await import('../../src/pptxgenjs/index.mjs');
  await init({ module_or_path: await readFile(new URL('../../wasm/ooxml_pptx_wasm_bg.wasm', import.meta.url)) });
  const blankDeckInfo = JSON.parse(inspect(build(null, JSON.stringify({
    version: 1, base: null, created: '2000-01-01T00:00:00Z', presentation: {}, slides: [],
  }))));
  PptxGenJS = createPptxGenJS({ build, inspect, blankDeckInfo }, undefined, count => { slideCount = count; });
}
const demo = await import(new URL(moduleName + '.mjs', upstreamDir).href);
const { CUST_NAME } = await import(new URL('enums.mjs', upstreamDir).href);

// ----------------------------------------------------------------- recording

const moduleRecord = { features: new Set(), refusals: [] };
const slides = []; // harness id order: { id, index, features, refusals }
let current = moduleRecord;
// Refusals on the module are tagged with the phase: `setup` (docProps, layout,
// createMasterSlides), `demo` (presentation-level calls of the module) or
// `exception` (an error the demo function itself did not survive).
let phase = 'setup';

function refusal(error) {
  return { phase, code: error?.code ?? 'ERROR', api: error?.api, option: error?.option, message: String(error?.message ?? error) };
}

// Anything: absorbs property reads and calls after a refusal.
const inert = new Proxy(function inert() {}, {
  get: (_, key) => (key === 'then' || typeof key === 'symbol' ? undefined : inert),
  apply: () => inert,
});

// Nested option objects, by contract: key -> contract of its value.
const NESTED = { fill: 'fill', border: 'textBorder', line: 'line', shadow: 'shadow', hyperlink: 'hyperlink', bullet: 'bullet', underline: 'underline', sizing: 'sizing', tabStops: 'tabStop' };
const TABLE_NESTED = { ...NESTED, fill: 'tableFill', border: 'tableBorder' };

function walk(record, contract, value, nested = NESTED) {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return;
  for (const key of Object.keys(value)) {
    record.features.add(contract + '.' + key);
    const sub = nested[key];
    if (!sub) continue;
    for (const item of [value[key]].flat()) walk(record, sub, item, nested);
  }
}

function describe(record, api, args) {
  record.features.add(api);
  switch (api) {
    case 'slide.addText': {
      const [text, opts] = args;
      walk(record, api, opts);
      if (Array.isArray(text)) {
        for (const run of text) {
          walk(record, 'run', run);
          walk(record, 'runOptions', run?.options);
        }
      }
      return;
    }
    case 'slide.addShape': return walk(record, api, args[1]);
    case 'slide.addTable': {
      const [rows, opts] = args;
      walk(record, api, opts, TABLE_NESTED);
      if (!Array.isArray(rows) || rows.length !== 1) record.features.add('slide.addTable:rows');
      for (const cell of (Array.isArray(rows) ? rows : []).flat()) {
        if (cell === null || typeof cell !== 'object') { record.features.add('tableCell:string'); continue; }
        walk(record, 'tableCell', cell);
        if (Array.isArray(cell.text)) {
          record.features.add('tableCell.text:runs');
          for (const run of cell.text) walk(record, 'tableRun', run?.options, TABLE_NESTED);
        }
        walk(record, 'tableCellOptions', cell.options, TABLE_NESTED);
      }
      return;
    }
    case 'pres.addSlide':
      for (const key of Object.keys(args[0] ?? {})) {
        const contract = contracts[api].includes(key) || !contracts['pres.addSlide.defined'].includes(key) ? api : 'pres.addSlide.defined';
        record.features.add(contract + '.' + key);
      }
      return;
    case 'pres.defineSlideMaster': {
      walk(record, api, args[0]);
      for (const object of args[0]?.objects ?? []) walk(record, 'pres.defineSlideMaster.object', object);
      return;
    }
    default:
      // addImage, addSection, defineLayout, addNotes, addChart, addMedia, ...
      return walk(record, api, args[0]);
  }
}

function attempt(record, thunk, fallback) {
  try {
    return thunk();
  } catch (error) {
    record.refusals.push(refusal(error));
    return fallback;
  }
}

function wrapSlide(slide, record) {
  const proxy = new Proxy(slide, {
    get(target, key) {
      let value;
      try {
        value = Reflect.get(target, key);
      } catch (error) {
        // A refused read (e.g. an unsupported slide property) is a feature too.
        if (typeof key === 'string') record.features.add('slide.' + key);
        record.refusals.push(refusal(error));
        value = inert;
      }
      // Not a method, also on a refused slide's inert stand-in. autoPage
      // slides belong to the harness id of their table's slide.
      if (key === 'newAutoPagedSlides') return Array.isArray(value) ? value.map(s => wrapSlide(s, record)) : value;
      if (typeof key !== 'string' || typeof value !== 'function') return value;
      return (...args) => {
        describe(record, 'slide.' + key, args);
        attempt(record, () => value.apply(target, args));
        return proxy;
      };
    },
    set(target, key, value) {
      describe(record, 'slide.' + String(key), [value]);
      attempt(record, () => { target[key] = value; });
      return true;
    },
  });
  return proxy;
}

function wrapPres(pres) {
  return new Proxy(pres, {
    get(target, key) {
      if (key === 'addSlide') {
        return (...args) => {
          const record = { id: slides.length + 1, index: null, features: new Set(), refusals: [] };
          slides.push(record);
          current = record;
          describe(record, 'pres.addSlide', args);
          const index = lib === 'upstream' ? target.slides.length : slideCount();
          const slide = attempt(record, () => target.addSlide(...args), null);
          // A refused addSlide still records what the demo does with the slide.
          if (!slide) return wrapSlide(inert, record);
          record.index = index;
          return wrapSlide(slide, record);
        };
      }
      // Presentation-level calls belong to the module, reads of constants to the slide being built.
      if (typeof key !== 'string') return Reflect.get(target, key);
      let value;
      try {
        value = Reflect.get(target, key);
      } catch (error) {
        current.features.add('pres.' + key);
        current.refusals.push(refusal(error));
        return inert;
      }
      if (typeof value === 'function') {
        return (...args) => {
          describe(moduleRecord, 'pres.' + key, args);
          return attempt(moduleRecord, () => value.apply(target, args), inert);
        };
      }
      current.features.add('pres.' + key);
      return value;
    },
    set(target, key, value) {
      describe(moduleRecord, 'pres.' + String(key), [value]);
      attempt(moduleRecord, () => { target[key] = value; });
      return true;
    },
  });
}

// ----------------------------------------------------------------- run

// Setup per § "Running a demo": the docProps assignments and layout of
// demos.mjs:31-69 (`execGenSlidesFuncs`), then createMasterSlides for M2+ modules.
const raw = new PptxGenJS();
const pres = wrapPres(raw);
pres.title = 'PptxGenJS Test Suite Presentation';
pres.subject = 'PptxGenJS Test Suite Export';
pres.author = 'Brent Ely';
pres.company = CUST_NAME;
pres.revision = '15';
pres.layout = 'LAYOUT_WIDE';
if (!M1_MODULES.includes(moduleName)) {
  const { createMasterSlides } = await import(new URL('masters.mjs', upstreamDir).href);
  attempt(moduleRecord, () => createMasterSlides(pres));
}
phase = 'demo';
try {
  demo[MODULES[moduleName]](pres);
} catch (error) {
  phase = 'exception';
  moduleRecord.refusals.push(refusal(error));
}

let write = null;
const bytes = await raw.write({ outputType: 'nodebuffer' }).catch(error => {
  write = refusal(error);
  return null;
});
if (bytes) writeFileSync(outPptx, bytes);
// Upstream adds autoPage slides inside addTable; they follow their table's slide.
const total = lib === 'upstream' ? raw.slides.length : slideCount();
const sorted = (set) => [...set].sort();
writeFileSync(outJson, JSON.stringify({
  lib, module: moduleName, slideCount: bytes ? total : 0, write,
  module_: { features: sorted(moduleRecord.features), refusals: moduleRecord.refusals },
  slides: slides.map(s => ({ ...s, features: sorted(s.features) })),
}, null, 1) + '\n');
