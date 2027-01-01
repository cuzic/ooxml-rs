// ADR-0037 § Conformance: run every vendored demo module on PptxGenJS 4.0.1 and
// on ours, dump both outputs with dump.py, compare them with the known
// differences applied, and write docs/compat/pptxgenjs-scoreboard.md.
//
// Usage: node packages/pptx/test/pptxgenjs/scoreboard.mjs [--check] [--keep DIR]
//   --check   fail when the committed scoreboard differs from the regenerated one
//   --keep    keep the decks, records and dumps in DIR (default: a temporary directory)
// Needs the built package (packages/pptx/build.sh) and PYTHON (default python3)
// with python-pptx 1.0.2 (crates/ooxml-pptx/tests/oracle/requirements.txt).
import { execFile } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';
import { contracts, milestones } from '../../pptxgenjs-option-contracts.mjs';

const run = promisify(execFile);
const here = fileURLToPath(new URL('.', import.meta.url));
const scoreboardUrl = new URL('../../../../docs/compat/pptxgenjs-scoreboard.md', import.meta.url);
const knownDifferences = JSON.parse(readFileSync(new URL('known-differences.json', import.meta.url), 'utf8')).entries;
const MODULES = ['demo_text', 'demo_shape', 'demo_image', 'demo_master', 'demo_table', 'demo_chart', 'demo_media'];
const LIBS = ['upstream', 'ours'];

// ----------------------------------------------------------------- classification

// The milestone of one recorded feature (`api`, `contract.key` or a call shape):
// an exact entry of `milestones`, else a key of a contract, whose milestone is
// that of the longest listed prefix (M1 when none), else unsupported (null).
export function milestoneOf(feature) {
  if (milestones[feature]) return milestones[feature];
  const dot = feature.lastIndexOf('.');
  const contract = feature.slice(0, dot);
  if (dot < 0 || !contracts[contract]?.includes(feature.slice(dot + 1))) return null;
  for (let prefix = contract; prefix; prefix = prefix.slice(0, Math.max(prefix.lastIndexOf('.'), 0))) {
    if (milestones[prefix]) return milestones[prefix];
  }
  return 'M1';
}

function classify(features) {
  const outside = features.filter(f => milestoneOf(f) === null);
  const m2 = features.filter(f => milestoneOf(f) === 'M2');
  if (outside.length) return { milestone: null, because: outside };
  if (m2.length) return { milestone: 'M2', because: m2 };
  return { milestone: 'M1', because: [] };
}

// ----------------------------------------------------------------- comparison

const RECT = /^slides\.\*\.shapes\.\*\.rect\.(x|y|cx|cy)$/;

// `path` is one dump path or a list of them (one decision covering several fields).
function rulesFor(path) {
  return knownDifferences.filter(rule => [rule.path].flat().includes(path));
}

// `run-format-in-list-style`: upstream's slide number carries its format in
// `lstStyle/lvl1pPr/defRPr` (src/gen-xml.ts:733-740), ours on the field's
// `rPr`. When ours has no list style and upstream's is that single defRPr with
// nothing outside `fields`, move the defRPr onto upstream's field runs, so the
// values are still compared (as run fields). Otherwise the shape is unchanged.
const SLIDE_NUMBER = 13; // python-pptx PP_PLACEHOLDER.SLIDE_NUMBER
export function liftListStyle(up, ours, fields) {
  const [level, ...rest] = up.listStyle ?? [];
  if (up.placeholder?.type !== SLIDE_NUMBER || ours.listStyle != null || !level || rest.length) return up;
  const { level: name, defRPr, ...paragraph } = level;
  if (name !== 'lvl1pPr' || !defRPr || Object.values(paragraph).some(v => v !== null)) return up;
  if (Object.entries(defRPr).some(([key, v]) => v !== null && !fields.includes(key))) return up;
  const lift = run => run.field === undefined ? run
    : { ...run, ...Object.fromEntries(fields.filter(f => run[f] == null).map(f => [f, defRPr[f]])) };
  return { ...up, listStyle: null, paragraphs: up.paragraphs?.map(p => ({ ...p, runs: p.runs.map(lift) })) };
}

// `empty-text-body`: upstream writes no p:txBody for a shape without text
// (src/gen-objects.ts:676, src/gen-xml.ts:1160); ours writes a body with one
// empty paragraph (`<a:bodyPr/><a:lstStyle/><a:p/>`); so for a table cell
// covered by a merge (src/gen-xml.ts:291-293). When upstream has no body and
// ours' body is exactly that (the listed `bodyPr`, whose `other` is null: no
// bodyPr attribute or child beyond the read ones; no list style, one paragraph
// with no runs and every other field null; for a table cell, both cells are
// covered), ours' body is dropped before comparing.
// Otherwise the shape is unchanged and every field is compared.
const covered = cell => cell.hMerge === true || cell.vMerge === true;
export function dropEmptyTextBody(up, ours, bodyPr) {
  // A table cell: only a cell covered by a merge on both sides (PR #976 round 1 M1).
  if ('hMerge' in ours && !(covered(up) && covered(ours))) return ours;
  if (up.bodyPr !== null || up.listStyle !== null || up.paragraphs?.length !== 0) return ours;
  if (ours.listStyle !== null || ours.paragraphs?.length !== 1) return ours;
  if (JSON.stringify(ours.bodyPr) !== JSON.stringify(bodyPr)) return ours;
  const { runs, ...rest } = ours.paragraphs[0];
  if (runs.length || Object.values(rest).some(v => v !== null)) return ours;
  return { ...ours, bodyPr: null, paragraphs: [] };
}

// Dump values are JSON; dump.py writes object keys in a fixed order.
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// Differences between two dump values as `path: upstream != ours` lines.
// `when` (optional) lists shape fields that must hold these values on both
// sides for the rule to apply (PR #976 round 1 n1).
const holds = (rule, shape) => !rule.when
  || (shape && Object.entries(rule.when).every(([k, v]) => same(shape[0][k] ?? null, v) && same(shape[1][k] ?? null, v)));
function diff(up, ours, path, generic, parents, out, shape = null) {
  if (generic === 'slides.*.shapes.*') shape = [up, ours];
  for (const rule of rulesFor(generic)) {
    if (!holds(rule, shape)) continue;
    if (rule.rule === 'ignore') return;
    if (rule.rule === 'equivalent' && same(up, rule.upstream) && same(ours, rule.ours)) return;
    if (rule.rule === 'ignore-when-upstream-matches' && typeof up === 'string' && new RegExp(rule.pattern).test(up)) return;
    if (rule.rule === 'ignore-when-svg' && parents[0]?.svg && parents[1]?.svg) return;
  }
  if (RECT.test(generic) && typeof up === 'number' && typeof ours === 'number' && Math.abs(up - ours) <= 1) return;
  const isObject = v => v !== null && typeof v === 'object';
  if (Array.isArray(up) && Array.isArray(ours)) {
    if (up.length !== ours.length) out.push({ generic, text: `${up.length} items != ${ours.length} items` });
    for (let i = 0; i < Math.min(up.length, ours.length); i++) {
      diff(up[i], ours[i], `${path}.${i}`, `${generic}.*`, [up, ours], out, shape);
    }
    return;
  }
  if (isObject(up) && isObject(ours) && !Array.isArray(up) && !Array.isArray(ours)) {
    for (const rule of rulesFor(`${generic}.listStyle`)) {
      if (rule.rule === 'run-format-in-list-style') up = liftListStyle(up, ours, rule.fields);
    }
    for (const rule of rulesFor(`${generic}.paragraphs`)) {
      if (rule.rule === 'empty-text-body') ours = dropEmptyTextBody(up, ours, rule.bodyPr);
    }
    for (const key of new Set([...Object.keys(up), ...Object.keys(ours)])) {
      diff(up[key] ?? null, ours[key] ?? null, `${path}.${key}`, `${generic}.${key}`, [up, ours], out, shape);
    }
    return;
  }
  if (JSON.stringify(up) !== JSON.stringify(ours)) {
    out.push({ generic, text: `${JSON.stringify(up)} != ${JSON.stringify(ours)}` });
  }
}

export function compare(up, ours, path, generic) {
  const out = [];
  diff(up, ours, path, generic, [], out);
  return out;
}

// Output slides per harness id. autoPage slides follow the slide of the table
// that created them and get ids derived from it (`7.1`, `7.2`, ...).
function outputIds(record) {
  const placed = record.slides.filter(s => s.index !== null);
  const ids = new Map();
  placed.forEach((slide, i) => {
    const end = placed[i + 1]?.index ?? record.slideCount;
    ids.set(String(slide.id), slide.index);
    for (let k = 1; slide.index + k < end; k++) ids.set(`${slide.id}.${k}`, slide.index + k);
  });
  return ids;
}

const refusalText = r => `${r.code} at ${[r.api, r.option].filter(Boolean).join('.') || r.message}`;

function scoreModule(name, records, dumps) {
  const [up, ours] = LIBS.map(lib => records[lib]);
  const [upDump, oursDump] = LIBS.map(lib => dumps[lib]);
  const upIds = outputIds(up), oursIds = outputIds(ours);
  const oursById = new Map(ours.slides.map(s => [String(s.id), s]));
  const upById = new Map(up.slides.map(s => [String(s.id), s]));
  const deckDiff = upDump && oursDump ? compare(upDump.deck, oursDump.deck, 'deck', 'deck') : [];
  return [...upIds.keys()].map(id => {
    const origin = id.split('.')[0];
    // The demo's calls as ours saw them: upstream mutates some option objects
    // in place (e.g. the shared heading-table options), which would add keys
    // the demo never passed.
    const recorded = oursById.get(origin) ?? upById.get(origin);
    const features = [...new Set([...ours.module_.features, ...recorded.features])].sort();
    const { milestone, because } = classify(features);
    const refusals = oursById.get(origin)?.refusals ?? [];
    const slide = { module: name, id, milestone, because, features };
    const fail = reason => ({ ...slide, pass: false, reason });
    // Presentation-level refusals fail every slide of the module (§ "Matching").
    const phase = p => ours.module_.refusals.find(r => r.phase === p);
    if (phase('setup')) return fail('setup refused: ' + refusalText(phase('setup')));
    if (phase('demo')) return fail('presentation call refused: ' + refusalText(phase('demo')));
    if (phase('exception')) return fail('demo threw: ' + refusalText(phase('exception')));
    if (refusals.length) return fail('refused: ' + refusalText(refusals[0]));
    if (ours.write) return fail('write refused: ' + refusalText(ours.write));
    if (up.module_.refusals.length || up.slides.some(s => s.refusals.length) || !upDump) {
      return fail('reference failed: ' + refusalText(up.module_.refusals[0] ?? up.slides.find(s => s.refusals.length)?.refusals[0] ?? up.write ?? { code: 'NO_DUMP' }));
    }
    if (!oursDump || !oursIds.has(id)) return fail('no output slide');
    const differences = [
      ...deckDiff,
      ...compare(upDump.slides[upIds.get(id)], oursDump.slides[oursIds.get(id)], `slides.${id}`, 'slides.*'),
    ];
    return differences.length ? { ...fail('differs'), differences } : { ...slide, pass: true };
  });
}

// ----------------------------------------------------------------- coverage

// Option keys declared by PptxGenJS 4.0.1 (types/index.d.ts) for the contracts
// that have a declaration; `extends` is followed.
const DECLARATIONS = {
  'slide.addText': 'TextPropsOptions', 'slide.addShape': 'ShapeProps', 'slide.addImage': 'ImageProps',
  'slide.addTable': 'TableProps', tableCellOptions: 'TableCellProps', 'slide.background': 'BackgroundProps',
  'slide.slideNumber': 'SlideNumberProps', 'pres.addSlide': 'AddSlideProps', 'pres.addSection': 'SectionProps',
  'pres.defineLayout': 'PresLayout', 'pres.defineSlideMaster': 'SlideMasterProps', 'pres.write': 'WriteProps',
  shadow: 'ShadowProps', hyperlink: 'HyperlinkProps', fill: 'ShapeFillProps', line: 'ShapeLineProps',
  tableBorder: 'BorderProps',
};

function declaredKeys() {
  const text = readFileSync(new URL('../../node_modules/pptxgenjs/types/index.d.ts', import.meta.url), 'utf8');
  const interfaces = new Map();
  for (const match of text.matchAll(/^\texport interface (\w+)(?: extends ([^{]+))? \{\n([\s\S]*?)^\t\}/gm)) {
    const own = [...match[3].matchAll(/^\t\t(\w+)\??:/gm)].map(m => m[1]);
    interfaces.set(match[1], { own, parents: match[2] ? match[2].split(',').map(s => s.trim()) : [] });
  }
  const keys = name => {
    const found = interfaces.get(name);
    return found ? [...new Set([...found.parents.flatMap(keys), ...found.own])] : [];
  };
  return Object.fromEntries(Object.entries(DECLARATIONS).map(([api, name]) => [api, { name, keys: keys(name) }]));
}

// ----------------------------------------------------------------- report

const code = s => '`' + String(s).replaceAll('|', '\\|') + '`';
const cell = s => String(s).replaceAll('|', '\\|').replaceAll('\n', ' ');

function render(slides, declared) {
  const m1 = slides.filter(s => s.milestone === 'M1');
  const lines = [
    '# PptxGenJS 4.0.1 compatibility scoreboard (ADR-0037)',
    '',
    'Generated by `node packages/pptx/test/pptxgenjs/scoreboard.mjs`; CI runs it with `--check` (job `pptx-pptxgenjs`).',
    'Each vendored demo module (`packages/pptx/test/pptxgenjs/upstream/`) runs on PptxGenJS 4.0.1 and on',
    '`@ooxml-rs/pptx/pptxgenjs` with the setup of ADR-0037 § Conformance "Running a demo"; both decks are dumped by',
    '`dump.py` (python-pptx 1.0.2) and compared with `known-differences.json` applied. A slide passes when ours',
    'refused nothing and the dumps are equal. A slide is M1 when every API and option it used is M1 in',
    '`pptxgenjs-option-contracts.mjs` (`milestones`); the denominator is every slide of every module.',
    '',
    `M1: ${m1.filter(s => s.pass).length} of ${m1.length} M1 slides pass. All slides: ${slides.filter(s => s.pass).length} of ${slides.length} pass.`,
    '',
    '## Per module',
    '',
    'The rendering comparison (ADR-0037 criterion 6) has not run yet: no rendering job exists.',
    '',
    '| Module | Slides | M1 slides | Semantic pass (all) | Semantic pass (M1) | Rendering |',
    '| --- | --- | --- | --- | --- | --- |',
    ...MODULES.map(name => {
      const mine = slides.filter(s => s.module === name);
      const mineM1 = mine.filter(s => s.milestone === 'M1');
      return `| ${code(name)} | ${mine.length} | ${mineM1.length} | ${mine.filter(s => s.pass).length} | ${mineM1.filter(s => s.pass).length} | not run |`;
    }),
    '',
    '## Per slide',
    '',
    'Harness ids count `addSlide` calls in the module; `N.k` is the k-th autoPage slide of slide N.',
    'Milestone `—` means the slide uses something outside the contract (listed).',
    '',
    '| Module | Slide | Milestone | Semantic | Reason | Not M1 |',
    '| --- | --- | --- | --- | --- | --- |',
    ...slides.map(s => `| ${code(s.module)} | ${s.id} | ${s.milestone ?? '—'} | ${s.pass ? 'pass' : 'fail'} | ${cell(s.pass ? '' : s.reason + (s.differences ? ` (${s.differences.length} fields)` : ''))} | ${s.because.map(code).join(', ')} |`),
    '',
    '## Differences of failing M1 slides',
    '',
    ...m1.filter(s => s.differences).flatMap(s => [
      `### ${s.module} ${s.id}`,
      '',
      // Grouped by field (list positions as `*`) and values; the count is the number of places.
      ...Object.entries(Object.groupBy(s.differences, d => d.generic + ': ' + d.text))
        .map(([line, places]) => `- ${code(line)}` + (places.length > 1 ? ` (${places.length}×)` : '')),
      '',
    ]),
    '## Option coverage against `types/index.d.ts`',
    '',
    'Keys PptxGenJS 4.0.1 declares for each API that our contract accepts; the rest is refused with `UNSUPPORTED_OPTION`.',
    '',
    '| Contract | Declaration | Accepted | Declared keys not accepted |',
    '| --- | --- | --- | --- |',
    ...Object.entries(declared).map(([api, { name, keys }]) => {
      const accepted = keys.filter(k => contracts[api].includes(k));
      return `| ${code(api)} | ${code(name)} | ${accepted.length} of ${keys.length} | ${keys.filter(k => !accepted.includes(k)).map(code).join(', ')} |`;
    }),
    '',
  ];
  return lines.join('\n');
}

// ----------------------------------------------------------------- main

async function main() {
  const args = process.argv.slice(2);
  const keep = args.includes('--keep') ? args[args.indexOf('--keep') + 1] : null;
  const work = keep ?? mkdtempSync(join(tmpdir(), 'pptxgenjs-harness-'));
  mkdirSync(work, { recursive: true });
  try {
    const jobs = MODULES.flatMap(name => LIBS.map(lib => ({ name, lib, pptx: join(work, `${lib}-${name}.pptx`), json: join(work, `${lib}-${name}.json`) })));
    await Promise.all(jobs.map(job => run(process.execPath, [join(here, 'run-demo.mjs'), job.lib, job.name, job.pptx, job.json], { maxBuffer: 1 << 26 })));
    const records = {}, dumps = {};
    for (const job of jobs) {
      (records[job.name] ??= {})[job.lib] = JSON.parse(readFileSync(job.json, 'utf8'));
      (dumps[job.name] ??= {})[job.lib] = null;
    }
    // One python-pptx process per deck, so one unreadable deck fails only its module.
    await Promise.all(jobs.filter(job => records[job.name][job.lib].write === null).map(async job => {
      try {
        const { stdout } = await run(process.env.PYTHON ?? 'python3', ['-I', join(here, 'dump.py'), job.pptx], { maxBuffer: 1 << 28 });
        dumps[job.name][job.lib] = JSON.parse(stdout)[0];
      } catch (error) {
        console.error(`dump.py failed on ${job.lib} ${job.name}: ${error.stderr || error.message}`);
      }
    }));
    if (keep) writeFileSync(join(work, 'dumps.json'), JSON.stringify(dumps, null, 1));
    const slides = MODULES.flatMap(name => scoreModule(name, records[name], dumps[name]));
    const generated = render(slides, declaredKeys());
    let original = null;
    try { original = readFileSync(scoreboardUrl, 'utf8'); } catch (error) { if (error.code !== 'ENOENT') throw error; }
    if (args.includes('--check')) {
      if (original !== generated) {
        console.error('Stale scoreboard. Run node packages/pptx/test/pptxgenjs/scoreboard.mjs and commit docs/compat/pptxgenjs-scoreboard.md');
        process.exitCode = 1;
      }
    } else if (original !== generated) {
      writeFileSync(scoreboardUrl, generated);
    }
    const m1 = slides.filter(s => s.milestone === 'M1');
    console.log(`M1 ${m1.filter(s => s.pass).length}/${m1.length}, all ${slides.filter(s => s.pass).length}/${slides.length}`);
  } finally {
    if (!keep) rmSync(work, { recursive: true, force: true });
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await main();
