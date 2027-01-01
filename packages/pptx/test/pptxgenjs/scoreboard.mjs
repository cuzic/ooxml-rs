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
import { existsSync, mkdtempSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism, tmpdir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';
import { contracts } from '../../pptxgenjs-option-contracts.mjs';
import { milestoneOf } from './milestones.mjs';
import { decks } from './cases/index.mjs';

const run = promisify(execFile);
const here = fileURLToPath(new URL('.', import.meta.url));
const scoreboardUrl = new URL('../../../../docs/compat/pptxgenjs-scoreboard.md', import.meta.url);
const knownDifferences = JSON.parse(readFileSync(new URL('known-differences.json', import.meta.url), 'utf8')).entries;
const MODULES = ['demo_text', 'demo_shape', 'demo_image', 'demo_master', 'demo_table', 'demo_chart', 'demo_media'];
// Our own cases (ADR-0037 § Conformance "Inputs", m5), scored in their own row.
const CASE_DECKS = decks.map(deck => deck.name);
const LIBS = ['upstream', 'ours'];

// ----------------------------------------------------------------- classification

export { milestoneOf };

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

// `merge-equal-runs`: autoPage writes a table cell's text as one run per word
// (src/gen-tables.ts:117-128), ours as the normalized runs. Adjacent runs whose
// fields other than `text` are equal are joined (on both sides) before comparing,
// so the joined text and every other field are still compared.
export function mergeEqualRuns(paragraph) {
  if (!Array.isArray(paragraph?.runs)) return paragraph;
  const runs = [];
  for (const run of paragraph.runs) {
    const last = runs.at(-1);
    const { text: a, ...restA } = last ?? {};
    const { text: b, ...restB } = run;
    if (last && typeof a === 'string' && typeof b === 'string' && same(restA, restB)) runs[runs.length - 1] = { ...last, text: a + b };
    else runs.push(run);
  }
  return { ...paragraph, runs };
}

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
    for (const rule of rulesFor(`${generic}.runs`)) {
      if (rule.rule === 'merge-equal-runs') [up, ours] = [mergeEqualRuns(up), mergeEqualRuns(ours)];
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
export function outputIds(record) {
  const placed = record.slides.filter(s => s.index !== null);
  const ids = new Map();
  placed.forEach((slide, i) => {
    const end = placed[i + 1]?.index ?? record.slideCount;
    ids.set(String(slide.id), slide.index);
    for (let k = 1; slide.index + k < end; k++) ids.set(`${slide.id}.${k}`, slide.index + k);
  });
  return ids;
}

const refusalText = r => `${r.code} at ${[r.api, r.option].filter(Boolean).join('.') || r.message}${r.rust ? ` (${r.rust})` : ''}`;

// How upstream treated a case's calls: what it threw, else what it warned, else nothing.
export function upstreamHandling(slide, write) {
  if (slide?.refusals.length) return 'throws: ' + slide.refusals[0].message;
  if (slide?.warnings?.length) return 'warns: ' + slide.warnings[0];
  if (write) return 'write throws: ' + write.message;
  return 'accepts';
}

// A case that expects a refusal passes when ours refused exactly its one call
// (or, `at: 'write'`, the deck's build) with the expected code, option and Rust code.
export function expectedRefusal(expect, refusals, write, leftover = []) {
  const got = expect.at === 'write' ? write : refusals.length === 1 ? refusals[0] : null;
  const matches = got && got.phase !== 'exception' && got.code === expect.code
    // The refusal names the option under test or a field inside it (`shadow` covers `shadow.type`).
    && (expect.option === undefined || [expect.option, expect.option + '.', expect.option + '['].some(o => o === got.option || (o !== expect.option && got.option?.startsWith(o))))
    && (expect.rust === undefined || got.rust === expect.rust);
  // The refused call recorded nothing: ours' slide holds nothing the case added (m5 of PR #975).
  if (matches && expect.at !== 'write' && leftover.length) return `refused as expected, but ours' slide has ${leftover.join(', ')}`;
  if (matches) return null;
  const want = refusalText({ code: expect.code, option: expect.option, rust: expect.rust });
  const actual = expect.at === 'write' ? (write ? refusalText(write) : 'no write refusal')
    : refusals.length ? refusals.map(refusalText).join('; ') : 'accepted';
  return `expected refusal ${want}, got ${actual}`;
}

// ----------------------------------------------------------------- golden refusals

// ADR-0037 criterion 5: "A refusal counts as a failure unless the slide's golden
// expects that refusal with the same code." `golden/refusals/<module>/<slide>.json` holds
// `{ "refusals": [{ "code", "path" }, ...], "reason" }`: every refusal ours
// records on the slide, in order, with its code and path (`api.option`, as the
// scoreboard prints it), and why the refusal is the expected result. The slide
// passes when ours' refusals are exactly these and the refused calls left nothing on
// the slide; nothing else is compared. Golden dumps (§ "Upstream-defect slides") have a
// directory of their own, golden/dumps/ (below; PR #1009 m2).
const refusalPath = r => [r.api, r.option].filter(Boolean).join('.');

function readGoldens(dir, kind, shape, valid, keys = 2) {
  const goldens = new Map();
  if (!existsSync(dir)) return goldens;
  for (const module of readdirSync(dir)) {
    for (const file of readdirSync(new URL(module + '/', dir))) {
      const golden = JSON.parse(readFileSync(new URL(`${module}/${file}`, dir), 'utf8'));
      const ok = file.endsWith('.json') && typeof golden.reason === 'string' && golden.reason
        && Object.keys(golden).length === keys && valid(golden);
      if (!ok) throw new Error(`golden/${kind}/${module}/${file}: expected ${shape}`);
      goldens.set(`${module}/${file.slice(0, -'.json'.length)}`, golden);
    }
  }
  return goldens;
}

export function loadGoldens(dir = new URL('golden/refusals/', import.meta.url)) {
  return readGoldens(dir, 'refusals', '{ "refusals": [{ "code", "path" }, ...], "reason" }', golden =>
    Array.isArray(golden.refusals) && golden.refusals.length
    && golden.refusals.every(r => typeof r.code === 'string' && typeof r.path === 'string' && Object.keys(r).length === 2));
}

// Golden dumps (owner decision 2027-01-01): `golden/dumps/<module>/<slide>.json` holds
// `{ "slide": <ours' expected dump.py slide>, "reason" }` for a slide whose upstream output is no
// usable reference. Ours' slide must equal `slide` exactly (no known difference applies); the
// deck-level fields are still compared with upstream. A slide has at most one golden.
// It also says how it stands to upstream (PR #1016 m1): `allowedDiffs` lists the generic paths
// (`slides.*.…`, known differences applied) where upstream may differ from it; a difference outside
// them, or none at all (a stale golden), is an error. Only when upstream throws or its XML cannot be
// read does `"upstream": "unavailable"` replace them; then the golden is the only comparison.
export function loadGoldenDumps(dir = new URL('golden/dumps/', import.meta.url)) {
  return readGoldens(dir, 'dumps', '{ "slide": { ... }, "allowedDiffs": ["slides.*.…", ...] | "upstream": "unavailable", "reason" }', golden =>
    golden.slide !== null && typeof golden.slide === 'object' && !Array.isArray(golden.slide)
    && ((Array.isArray(golden.allowedDiffs) && golden.allowedDiffs.length > 0 && golden.allowedDiffs.every(p => typeof p === 'string'))
      !== (golden.upstream === 'unavailable')), 3);
}

// Both kinds in one map, so the unused check covers them; a slide with both is an error.
export function mergeGoldens(refusals, dumps) {
  const both = [...dumps.keys()].filter(key => refusals.has(key));
  if (both.length) throw new Error(`Slides with a golden refusal and a golden dump: ${both.join(', ')}`);
  return new Map([...refusals, ...dumps]);
}

// null when ours' refusals are exactly the golden's (code and path, in order), else why not.
export function goldenRefusal(golden, refusals) {
  const want = golden.refusals.map(r => `${r.code} at ${r.path}`);
  const got = refusals.map(r => `${r.code} at ${refusalPath(r)}`);
  if (refusals.every(r => r.phase !== 'exception') && JSON.stringify(want) === JSON.stringify(got)) return null;
  return `golden expects ${want.join('; ')}, got ${got.length ? got.join('; ') : 'no refusal'}`;
}

// Goldens naming no scored slide (a renamed module or a slide the demo no longer adds), or
// a case that expects a refusal itself, which the golden cannot change (PR #1009 nit1).
export function unusedGoldens(goldens, slides) {
  const ids = new Set(slides.filter(s => !s.expect).map(s => `${s.module}/${s.id}`));
  return [...goldens.keys()].filter(key => !ids.has(key));
}

export function scoreModule(name, records, dumps, goldens = new Map()) {
  const [up, ours] = LIBS.map(lib => records[lib]);
  const [upDump, oursDump] = LIBS.map(lib => dumps[lib]);
  const upIds = outputIds(up), oursIds = outputIds(ours);
  const oursById = new Map(ours.slides.map(s => [String(s.id), s]));
  const upById = new Map(up.slides.map(s => [String(s.id), s]));
  const deckDiff = upDump && oursDump ? compare(upDump.deck, oursDump.deck, 'deck', 'deck') : [];
  // Cases run on a deck of their own have no output slide in the module's deck.
  const isolated = up.slides.filter(s => s.case?.expect && s.index === null).map(s => String(s.id));
  return [...upIds.keys(), ...isolated].map(id => {
    const origin = id.split('.')[0];
    // The demo's calls as ours saw them: upstream mutates some option objects
    // in place (e.g. the shared heading-table options), which would add keys
    // the demo never passed.
    const recorded = oursById.get(origin) ?? upById.get(origin);
    const features = [...new Set([...ours.module_.features, ...recorded.features])].sort();
    const { milestone, because } = classify(features);
    const refusals = oursById.get(origin)?.refusals ?? [];
    const about = recorded.case;
    const slide = { module: name, id, milestone, because, features,
      ...(about && { case: about.name, expect: about.expect, upstream: upstreamHandling(upById.get(origin), upById.get(origin)?.write ?? up.write) }) };
    const fail = reason => ({ ...slide, pass: false, reason });
    // Presentation-level refusals fail every slide of the module (§ "Matching").
    const phase = p => ours.module_.refusals.find(r => r.phase === p);
    if (phase('setup')) return fail('setup refused: ' + refusalText(phase('setup')));
    if (phase('demo')) return fail('presentation call refused: ' + refusalText(phase('demo')));
    if (phase('exception')) return fail('demo threw: ' + refusalText(phase('exception')));
    if (about?.expect) {
      const wrong = expectedRefusal(about.expect, refusals, oursById.get(origin)?.write ?? ours.write, oursById.get(origin)?.leftover);
      return wrong ? fail(wrong) : { ...slide, pass: true };
    }
    // A write refusal fails every slide, also one whose golden expects its refusals (PR #1009 M1).
    const write = ours.write ?? oursById.get(origin)?.write;
    if (write) return fail('write refused: ' + refusalText(write));
    const golden = goldens.get(`${name}/${id}`);
    // A case deck's slides are independent: only the case's own upstream calls count.
    const upRefused = about ? upById.get(origin)?.refusals[0] : up.slides.find(s => s.refusals.length)?.refusals[0];
    const upFailed = up.module_.refusals.length || upRefused || up.write || !upDump;
    if (golden?.slide) {
      if (refusals.length) return fail('refused: ' + refusalText(refusals[0]));
      if (!oursDump || !oursIds.has(id)) return fail('no output slide');
      // A golden that does not hold against upstream is an error of the golden, not a slide result (PR #1016 m1).
      const bad = why => ({ ...fail('golden dump: ' + why), goldenError: true });
      const upSlide = upFailed || !upIds.has(id) ? null : upDump.slides[upIds.get(id)];
      if (golden.upstream === 'unavailable' && upSlide) return bad('upstream wrote a readable slide; list its allowedDiffs instead of upstream: "unavailable"');
      if (golden.allowedDiffs) {
        if (!upSlide) return bad('upstream has no readable slide; allowedDiffs needs one');
        const upDiff = compare(upSlide, golden.slide, `slides.${id}`, 'slides.*');
        if (!upDiff.length) return bad('equal to upstream, stale');
        const outside = [...new Set(upDiff.map(d => d.generic).filter(g => !golden.allowedDiffs.includes(g)))];
        if (outside.length) return bad(`differs from upstream outside allowedDiffs: ${outside.join(', ')}`);
      }
      // Exact: `golden` as the generic path matches no known difference and no ±1 EMU rule.
      const differences = [...deckDiff, ...compare(golden.slide, oursDump.slides[oursIds.get(id)], `slides.${id}`, 'golden')];
      return differences.length ? { ...fail('differs from its golden dump'), differences } : { ...slide, pass: true, golden: 'dump' };
    }
    if (golden) {
      const left = oursById.get(origin)?.leftover ?? [];
      const wrong = goldenRefusal(golden, refusals)
        ?? (left.length ? `refused as the golden expects, but ours' slide has ${left.join(', ')}` : null);
      return wrong ? fail(wrong) : { ...slide, pass: true, golden: true };
    }
    if (refusals.length) return fail('refused: ' + refusalText(refusals[0]));
    // A case whose upstream output is defective has no usable reference until a golden dump exists.
    const defect = about?.defect && `upstream defect, no golden dump: ${about.defect}`;
    if (defect && !upDump) return fail(defect);
    if (upFailed) {
      return fail('reference failed: ' + refusalText(up.module_.refusals[0] ?? upRefused ?? up.write ?? { code: 'NO_DUMP' }));
    }
    if (!oursDump || !oursIds.has(id)) return fail('no output slide');
    const differences = [
      ...deckDiff,
      ...compare(upDump.slides[upIds.get(id)], oursDump.slides[oursIds.get(id)], `slides.${id}`, 'slides.*'),
    ];
    return differences.length ? { ...fail(defect || 'differs'), differences } : { ...slide, pass: true };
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

function render(all, declared) {
  const slides = all.filter(s => MODULES.includes(s.module));
  const cases = all.filter(s => !MODULES.includes(s.module));
  const m1 = slides.filter(s => s.milestone === 'M1');
  const m2 = slides.filter(s => s.milestone === 'M2');
  const m1Cases = cases.filter(s => s.milestone === 'M1');
  const expected = m1Cases.filter(s => s.expect);
  const compared = m1Cases.filter(s => !s.expect);
  const m2Cases = cases.filter(s => s.milestone === 'M2');
  const m2Expected = m2Cases.filter(s => s.expect);
  const m2Compared = m2Cases.filter(s => !s.expect);
  const passing = list => list.filter(s => s.pass).length;
  const upstreamSays = (prefix, list = expected) => list.filter(s => s.upstream.startsWith(prefix)).length;
  const lines = [
    '# PptxGenJS 4.0.1 compatibility scoreboard (ADR-0037)',
    '',
    'Generated by `node packages/pptx/test/pptxgenjs/scoreboard.mjs`; CI runs it with `--check` (job `pptx-pptxgenjs`).',
    'Each vendored demo module (`packages/pptx/test/pptxgenjs/upstream/`) runs on PptxGenJS 4.0.1 and on',
    '`@ooxml-rs/pptx/pptxgenjs` with the setup of ADR-0037 § Conformance "Running a demo"; both decks are dumped by',
    '`dump.py` (python-pptx 1.0.2) and compared with `known-differences.json` applied. A slide passes when ours',
    'refused nothing and the dumps are equal. A slide is M1 when every API and option it used is M1 in',
    '`pptxgenjs-option-contracts.mjs` (`milestones`), M2 when it also uses an M2 one; the denominator is every slide of',
    'every module. A slide ours refuses passes only when its golden (`golden/refusals/<module>/<slide>.json`) expects exactly',
    'those refusals (ADR-0037 criterion 5). A slide with a golden dump (`golden/dumps/<module>/<slide>.json`) is compared',
    'with that dump exactly instead of with upstream.',
    '',
    `M1: ${m1.filter(s => s.pass).length} of ${m1.length} M1 slides pass. All slides: ${slides.filter(s => s.pass).length} of ${slides.length} pass.`,
    '',
    `M2: ${passing(m2)} of ${m2.length} M2 slides pass.`,
    '',
    // Compared cases and expected refusals apart: a refusal passing says nothing about output (m1 of PR #975).
    `Cases compared with upstream: ${compared.filter(s => s.pass).length} of ${compared.length} M1 cases pass. Cases where ours refuses the call: ${expected.filter(s => s.pass).length} of ${expected.length} refused as expected (upstream accepts ${upstreamSays('accepts')} of them silently). ${cases.length} cases in all; § "Our own cases".`,
    '',
    `M2 cases compared with upstream: ${passing(m2Compared)} of ${m2Compared.length} M2 cases pass. M2 cases where ours refuses the call: ${passing(m2Expected)} of ${m2Expected.length} refused as expected (upstream accepts ${upstreamSays('accepts', m2Expected)} of them silently).`,
    '',
    '## Per module',
    '',
    'The rendering comparison (ADR-0037 criterion 6) has not run yet: no rendering job exists.',
    '',
    '| Module | Slides | M1 slides | M2 slides | Semantic pass (all) | Semantic pass (M1) | Semantic pass (M2) | Rendering |',
    '| --- | --- | --- | --- | --- | --- | --- | --- |',
    ...MODULES.map(name => {
      const mine = slides.filter(s => s.module === name);
      const mineM1 = mine.filter(s => s.milestone === 'M1');
      const mineM2 = mine.filter(s => s.milestone === 'M2');
      return `| ${code(name)} | ${mine.length} | ${mineM1.length} | ${mineM2.length} | ${passing(mine)} | ${passing(mineM1)} | ${passing(mineM2)} | not run |`;
    }),
    '',
    '## Per slide',
    '',
    'Harness ids count `addSlide` calls in the module; `N.k` is the k-th autoPage slide of slide N.',
    'Milestone `—` means the slide uses something outside the contract (listed).',
    '',
    '| Module | Slide | Milestone | Semantic | Reason | Not M1 |',
    '| --- | --- | --- | --- | --- | --- |',
    ...slides.map(s => `| ${code(s.module)} | ${s.id} | ${s.milestone ?? '—'} | ${s.pass ? 'pass' : 'fail'} | ${cell(s.pass ? (s.golden === 'dump' ? 'equals its golden dump' : s.golden ? 'refused as its golden expects' : '') : s.reason + (s.differences ? ` (${s.differences.length} fields)` : ''))} | ${s.because.map(code).join(', ')} |`),
    '',
    '## Differences of failing M1 and M2 slides',
    '',
    ...[...m1, ...m2].filter(s => s.differences).flatMap(s => [
      `### ${s.module} ${s.id}`,
      '',
      // Grouped by field (list positions as `*`) and values; the count is the number of places.
      ...Object.entries(Object.groupBy(s.differences, d => d.generic + ': ' + d.text))
        .map(([line, places]) => `- ${code(line)}` + (places.length > 1 ? ` (${places.length}×)` : '')),
      '',
    ]),
    '## Our own cases',
    '',
    'ADR-0037 § Conformance "Inputs" (m5): `packages/pptx/test/pptxgenjs/cases/index.mjs` generates one case per M1 option of',
    'the contract, its accepted values at and around each boundary side by side on one slide (one slide per value for',
    'slide-wide options), and one case per value ours refuses at the call; hand-written cases combine options the demos',
    'do not. The M2 options (`case_m2_…` decks) get one slide per value; a `defineSlideMaster` case defines its own master',
    'before its slide. Each deck runs like a demo module, with the M1 setup. A case that expects a refusal passes when ours refuses',
    'that one call with the expected code and option (nothing is compared); the Upstream column shows what PptxGenJS',
    '4.0.1 did with the same call.',
    '',
    `Expected refusals: ${expected.filter(s => s.pass).length} of ${expected.length} pass. Upstream accepts ${upstreamSays('accepts')} of them silently, warns on ${upstreamSays('warns')}, throws on ${upstreamSays('throws')} and fails to write ${upstreamSays('write throws')}.`,
    '',
    `M2: expected refusals ${passing(m2Expected)} of ${m2Expected.length} pass. Upstream accepts ${upstreamSays('accepts', m2Expected)} of them silently, warns on ${upstreamSays('warns', m2Expected)}, throws on ${upstreamSays('throws', m2Expected)} and fails to write ${upstreamSays('write throws', m2Expected)}.`,
    '',
    '| Deck | Cases | M1 cases | Pass (M1) | M2 cases | Pass (M2) | Expected refusals (pass) |',
    '| --- | --- | --- | --- | --- | --- | --- |',
    ...CASE_DECKS.map(name => {
      const mine = cases.filter(s => s.module === name);
      const mineM1 = mine.filter(s => s.milestone === 'M1');
      const mineM2 = mine.filter(s => s.milestone === 'M2');
      const refused = mine.filter(s => s.expect);
      return `| ${code(name)} | ${mine.length} | ${mineM1.length} | ${passing(mineM1)} | ${mineM2.length} | ${passing(mineM2)} | ${refused.length} (${passing(refused)}) |`;
    }),
    '',
    '### Per case',
    '',
    '| Deck | Slide | Case | Milestone | Result | Reason | Upstream |',
    '| --- | --- | --- | --- | --- | --- | --- |',
    ...cases.map(s => `| ${code(s.module)} | ${s.id} | ${cell(s.case)} | ${s.milestone ?? '—'} | ${s.pass ? 'pass' : 'fail'} | ${cell(s.pass ? (s.expect ? 'refused as expected' : '') : s.reason + (s.differences ? ` (${s.differences.length} fields)` : ''))} | ${cell(s.upstream.replaceAll(here, '').slice(0, 120))} |`),
    '',
    '### Differences of failing M1 and M2 cases',
    '',
    ...[...m1Cases, ...m2Cases].filter(s => s.differences).flatMap(s => [
      `#### ${s.module} ${s.id}: ${cell(s.case)}`,
      '',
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

// Runs `task` over `items`, at most one per CPU at a time (the case decks add ~90 processes).
async function limited(items, task) {
  const queue = [...items];
  const worker = async () => { while (queue.length) await task(queue.shift()); };
  await Promise.all(Array.from({ length: Math.min(availableParallelism(), 8) }, worker));
}

async function main() {
  const args = process.argv.slice(2);
  const keep = args.includes('--keep') ? args[args.indexOf('--keep') + 1] : null;
  const work = keep ?? mkdtempSync(join(tmpdir(), 'pptxgenjs-harness-'));
  mkdirSync(work, { recursive: true });
  try {
    const jobs = [...MODULES, ...CASE_DECKS].flatMap(name => LIBS.map(lib => ({ name, lib, pptx: join(work, `${lib}-${name}.pptx`), json: join(work, `${lib}-${name}.json`) })));
    await limited(jobs, job => run(process.execPath, [join(here, 'run-demo.mjs'), job.lib, job.name, job.pptx, job.json], { maxBuffer: 1 << 26 }));
    const records = {}, dumps = {};
    for (const job of jobs) {
      (records[job.name] ??= {})[job.lib] = JSON.parse(readFileSync(job.json, 'utf8'));
      (dumps[job.name] ??= {})[job.lib] = null;
    }
    // One python-pptx process per deck, so one unreadable deck fails only its module.
    // A deck whose cases all ran on decks of their own has no slide to dump.
    await limited(jobs.filter(job => records[job.name][job.lib].write === null && records[job.name][job.lib].slides.some(s => s.index !== null)), async job => {
      try {
        const { stdout } = await run(process.env.PYTHON ?? 'python3', ['-I', join(here, 'dump.py'), job.pptx], { maxBuffer: 1 << 28 });
        dumps[job.name][job.lib] = JSON.parse(stdout)[0];
      } catch (error) {
        console.error(`dump.py failed on ${job.lib} ${job.name}: ${error.stderr || error.message}`);
      }
    });
    if (keep) writeFileSync(join(work, 'dumps.json'), JSON.stringify(dumps, null, 1));
    const goldens = mergeGoldens(loadGoldens(), loadGoldenDumps());
    const slides = [...MODULES, ...CASE_DECKS].flatMap(name => scoreModule(name, records[name], dumps[name], goldens));
    const broken = slides.filter(s => s.goldenError);
    if (broken.length) {
      console.error(`Golden dumps that do not hold: ${broken.map(s => `${s.module}/${s.id} (${s.reason})`).join('; ')}`);
      process.exitCode = 1;
    }
    const stale = unusedGoldens(goldens, slides);
    if (stale.length) {
      console.error(`Goldens for slides that do not exist: ${stale.join(', ')}`);
      process.exitCode = 1;
    }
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
    const demo = slides.filter(s => MODULES.includes(s.module));
    const m1 = demo.filter(s => s.milestone === 'M1');
    const m1Cases = slides.filter(s => !MODULES.includes(s.module) && s.milestone === 'M1');
    const m2 = demo.filter(s => s.milestone === 'M2');
    const m2Cases = slides.filter(s => !MODULES.includes(s.module) && s.milestone === 'M2');
    const share = list => `${list.filter(s => s.pass).length}/${list.length}`;
    console.log(`M1 ${share(m1)}, all ${share(demo)}, cases compared ${share(m1Cases.filter(s => !s.expect))}, refused ${share(m1Cases.filter(s => s.expect))}`);
    console.log(`M2 ${share(m2)}, M2 cases compared ${share(m2Cases.filter(s => !s.expect))}, refused ${share(m2Cases.filter(s => s.expect))}`);
  } finally {
    if (!keep) rmSync(work, { recursive: true, force: true });
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await main();
