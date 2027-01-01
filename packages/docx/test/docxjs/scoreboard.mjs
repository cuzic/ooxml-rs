// ADR-0038 § Conformance: run every vendored upstream demo against our `@ooxml-rs/docx/docxjs`,
// dump the output with dump-docx.py, compare it with the committed golden dump (upstream's output, made
// in the S1 sandbox; CI does not run upstream) with packages/docx/known-differences.json applied,
// and write docs/compat/docxjs-scoreboard.md.
//
// Usage: node scoreboard.mjs [--write | --check] [--keep DIR]
//   --write   write the scoreboard
//   --check   fail when the committed scoreboard differs from the regenerated one
//   --keep    keep the outputs, results and dumps in DIR (default: a temporary directory)
// Needs the built package (packages/docx/build.sh) and PYTHON (default python3) with python-docx 1.2.0.
import { execFile, spawn } from 'node:child_process';
import { existsSync, mkdtempSync, mkdirSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';

const run = promisify(execFile);
const here = fileURLToPath(new URL('.', import.meta.url));
const packageDir = fileURLToPath(new URL('../../', import.meta.url));
const scoreboardUrl = new URL('../../../../docs/compat/docxjs-scoreboard.md', import.meta.url);
const knownDifferences = JSON.parse(readFileSync(new URL('../../known-differences.json', import.meta.url), 'utf8'));
const classification = JSON.parse(readFileSync(new URL('classification.json', import.meta.url), 'utf8'));
const MILESTONES = ['M1', 'M2', 'later', 'not planned'];
const STATUSES = ['pass', 'fail', 'refused', 'error', 'skipped'];

// ----------------------------------------------------------------- comparison

// Equal apart from the excluded ids.
const same = (a, b) => { const out = []; diff(a, b, '', '', out); return out.length === 0; };
const isEmptyParagraph = x => x?.t === 'p' && !x.content?.length && !x.style && (!x.props || !Object.keys(x.props).length);

// TRAILING_EMPTY_PARAGRAPH (known-differences.json): ours ends the body with one empty paragraph that upstream
// does not write, right after a table (review M2 of #963). Returns `ours` without that paragraph when the bodies
// are then equal, or null. The python-docx paragraph-format row of that paragraph goes with it.
export function withoutExtraEmptyParagraph(up, ours) {
  if (!Array.isArray(up?.body) || !Array.isArray(ours?.body) || ours.body.length !== up.body.length + 1) return null;
  const i = ours.body.length - 2; // the last element is the body's sectPr
  if (ours.body.at(-1)?.t !== 'sectPr' || !isEmptyParagraph(ours.body[i]) || ours.body[i - 1]?.t !== 'tbl') return null;
  const body = ours.body.toSpliced(i, 1);
  if (!same(body, up.body)) return null;
  const row = ours.body.slice(0, i).filter(x => x.t === 'p').length;
  return { ...ours, body, pyd_paragraph_format: ours.pyd_paragraph_format?.toSpliced(row, 1) };
}

// TRAILING_EMPTY_PARAGRAPH, header/footer form: a header or footer that ends in a table keeps one empty paragraph
// after it too (the story must end in a paragraph). Returns `ours` without those paragraphs, or null when none matched.
export function withoutExtraStoryParagraphs(up, ours) {
  if (!Array.isArray(up?.sections) || !Array.isArray(ours?.sections) || up.sections.length !== ours.sections.length) return null;
  let found = false;
  const sections = ours.sections.map((sec, n) => Object.fromEntries(Object.entries(sec).map(([k, v]) => {
    const u = up.sections[n][k];
    if (!Array.isArray(v) || !Array.isArray(u) || v.length !== u.length + 1 || !isEmptyParagraph(v.at(-1)) || v.at(-2)?.t !== 'tbl') return [k, v];
    const kept = v.slice(0, -1);
    if (!same(kept, u)) return [k, v];
    found = true;
    return [k, kept];
  })));
  return found ? { ...ours, sections } : null;
}

// EMPTY_RUN (known-differences.json): upstream writes a run whose only content is an empty w:t (`new Paragraph("")`,
// `new TextRun("")`); a plan run cannot be empty, so ours has none. Returns `up` without those runs, or null when
// there are none.
const isEmptyRun = c => c?.run && !c.run.props && !c.run.style && c.run.items?.length === 1 && c.run.items[0] === '';
export function withoutEmptyRuns(up) {
  let found = false;
  const strip = v => {
    if (Array.isArray(v)) return v.map(strip);
    if (!v || typeof v !== 'object') return v;
    const out = {};
    for (const [k, x] of Object.entries(v)) {
      out[k] = k === 'content' && Array.isArray(x) ? x.filter(c => !(isEmptyRun(c) && (found = true))).map(strip) : strip(x);
    }
    return out;
  };
  const out = strip(up);
  return found ? out : null;
}

// SEQ_FIELD_SHAPE (known-differences.json): docx 9.21.0 writes a SEQ field as one run holding begin, instruction,
// separate and end with the identifier unquoted; ours writes one run per part with a quoted identifier (ADR-0015
// §7, D3e). Applied to both dumps, to SEQ instructions only: the four runs of a SEQ field (same props and style)
// are joined and `SEQ "X"` reads `SEQ X`. Returns the value, and whether a run was joined or an instruction unquoted.
const only = (r, kind) => r?.run?.items?.length === 1 && r.run.items[0]?.fldChar === kind;
const isSeq = r => r?.run?.items?.length === 1 && /^SEQ\s/.test(r.run.items[0]?.instr ?? '');
export function joinSeqFields(v) {
  let changed = false;
  const walk = v => {
    if (Array.isArray(v)) return v.map(walk);
    if (!v || typeof v !== 'object') return v;
    const out = {};
    for (const [k, x] of Object.entries(v)) {
      if (k !== 'content' || !Array.isArray(x)) { out[k] = walk(x); continue; }
      const runs = [];
      for (let i = 0; i < x.length; i++) {
        const [b, n, s, e] = x.slice(i, i + 4);
        const same = [n, s, e].every(r => JSON.stringify({ ...r?.run, items: 0 }) === JSON.stringify({ ...b?.run, items: 0 }));
        if (only(b, 'begin') && isSeq(n) && only(s, 'separate') && only(e, 'end') && same) {
          runs.push({ run: { ...b.run, items: [b, n, s, e].map(r => r.run.items[0]) } });
          i += 3;
          changed = true;
        } else runs.push(walk(x[i]));
      }
      out[k] = runs;
    }
    return out;
  };
  const unquote = v => {
    if (Array.isArray(v)) return v.map(unquote);
    if (!v || typeof v !== 'object') return v;
    const out = {};
    for (const [k, x] of Object.entries(v)) {
      const m = k === 'instr' && typeof x === 'string' && /^SEQ "([^"]*)"(.*)$/.exec(x);
      if (m) { out[k] = `SEQ ${m[1]}${m[2]}`; changed = true; } else out[k] = unquote(x);
    }
    return out;
  };
  const out = unquote(walk(v));
  return { value: out, changed };
}

// Spellings of one value (review of #963, ADR-0038 note "Comparison normalization"): applied to both dumps.
//  - CT_Border/@w:space "0" is the schema default: same as absent.
//  - sectPr/type nextPage: same as no w:type element.
//  - ST_OnOff "1"/"0" on cols equalWidth and sep: "true"/"false". An absent equalWidth is "true" when w:cols has no w:col.
//  - hex colours (color, fill) are case-insensitive.
//  - w:shd fill "auto" is the same as no fill; a bare w:vMerge is w:vMerge w:val="continue" (CT_VMerge default).
const HEX = /^[0-9a-fA-F]{6}$/;
export function normalizeSpellings(v, key = '') {
  if (Array.isArray(v)) return v.map(x => normalizeSpellings(x, key));
  if (typeof v === 'string') return (key === 'color' || key === 'fill') && HEX.test(v) ? v.toUpperCase() : v;
  if (!v || typeof v !== 'object') return v;
  const out = {};
  for (const [k, x] of Object.entries(v)) {
    if (k === 'space' && x === '0' && 'val' in v) continue;
    if (key === 'shd' && k === 'fill' && x === 'auto') continue;
    if (k === 'vMerge' && x === true) { out[k] = { val: 'continue' }; continue; }
    if (k === 'type' && x && typeof x === 'object' && x.val === 'nextPage' && Object.keys(x).length === 1) continue;
    out[k] = normalizeSpellings(x, k === 'val' ? key : k);
  }
  if (key === 'cols') {
    for (const k of ['equalWidth', 'sep']) if (k in out) out[k] = { 1: 'true', 0: 'false' }[out[k]] ?? out[k];
    if (!('equalWidth' in out) && !('_' in out)) out.equalWidth = 'true';
  }
  return out;
}

// ADR-0038 § Semantic comparison: relationship ids are excluded. The dump keeps the `id` of a header/footer reference.
const EXCLUDED = /(^|\.)(header|footer)Reference(\.\*)?\.id$/;

// Differences between two dump values as { path, generic, up, ours }; `generic` has array indices as `*`.
function diff(up, ours, path, generic, out) {
  if (JSON.stringify(up) === JSON.stringify(ours)) return;
  const isObj = v => v && typeof v === 'object' && !Array.isArray(v);
  if (isObj(up) && isObj(ours)) {
    for (const key of [...new Set([...Object.keys(up), ...Object.keys(ours)])].sort()) {
      diff(up[key], ours[key], `${path}.${key}`, `${generic}.${key}`, out);
    }
  } else if (Array.isArray(up) && Array.isArray(ours)) {
    const common = Math.min(up.length, ours.length);
    for (let i = 0; i < common; i++) diff(up[i], ours[i], `${path}.${i}`, `${generic}.*`, out);
    if (up.length !== ours.length) out.push({ path: `${path}.length`.slice(1), generic: `${generic}.length`.slice(1), up: up.length, ours: ours.length });
  } else {
    const excluded = EXCLUDED.test(generic) && typeof up === 'string' && typeof ours === 'string'; // an id must be present on both sides
    if (!excluded) out.push({ path: path.slice(1), generic: generic.slice(1), up, ours });
  }
}

// Compare two dumps with the known differences applied. Returns { diffs, applied } (applied: the entries used).
export function compare(up, ours) {
  const applied = [];
  up = normalizeSpellings(up);
  ours = normalizeSpellings(ours);
  const stripped = withoutEmptyRuns(up);
  if (stripped) { up = stripped; applied.push('EMPTY_RUN'); }
  const seqUp = joinSeqFields(up);
  const seqOurs = joinSeqFields(ours);
  up = seqUp.value;
  ours = seqOurs.value;
  if (seqUp.changed || seqOurs.changed) applied.push('SEQ_FIELD_SHAPE');
  const extra = withoutExtraEmptyParagraph(up, ours);
  if (extra) { ours = extra; applied.push('TRAILING_EMPTY_PARAGRAPH'); }
  const story = withoutExtraStoryParagraphs(up, ours);
  if (story) { ours = story; if (!applied.includes('TRAILING_EMPTY_PARAGRAPH')) applied.push('TRAILING_EMPTY_PARAGRAPH'); }
  const diffs = [];
  diff(up, ours, '', '', diffs);
  return { diffs, applied };
}

// A refusal is explained when an entry with its code names its option or path (by name or as a prefix of the
// entry's comma-separated list).
export function knownRefusal({ code, option, message }) {
  const where = `${option ?? ''} ${message ?? ''}`;
  return knownDifferences.find(e => e.code === code
    && e.option.split(', ').some(o => where.includes(o)));
}

// ----------------------------------------------------------------- running

const short = (v, n = 60) => {
  const s = JSON.stringify(v) ?? 'undefined';
  return s.length > n ? s.slice(0, n - 1) + '…' : s;
};
const inline = s => s.replaceAll('|', '\\|').replaceAll('\n', ' ');

// Runs a command in its own process group and kills the whole group with SIGKILL after `timeout` ms (a demo that
// ignores SIGTERM, or leaves children behind, cannot hold the harness; review m1 of #963). Resolves to { timedOut }.
export function runGroup(cmd, args, { cwd, env, timeout }) {
  return new Promise((resolve, reject) => {
    const child = spawn(cmd, args, { cwd, env, stdio: 'ignore', detached: true });
    let timedOut = false;
    const timer = setTimeout(() => { timedOut = true; try { process.kill(-child.pid, 'SIGKILL'); } catch {} }, timeout);
    child.on('error', reject);
    child.on('close', () => { clearTimeout(timer); try { process.kill(-child.pid, 'SIGKILL'); } catch {} resolve({ timedOut }); });
  });
}

async function runOne(id, dir, python) {
  const scratch = join(dir, id);
  mkdirSync(scratch, { recursive: true });
  // The demos read ./demo/assets and write "My Document.docx" into the cwd.
  const upstream = join(here, 'upstream', 'demo');
  symlinkSync(upstream, join(scratch, 'demo'));
  const topic = id.replace('__', '/');
  const resultFile = join(dir, id + '.result.json');
  // Node's permission model: read only what the run needs, write only the scratch directory. No network,
  // child processes, workers or addons are allowed (the flags for those are absent).
  const args = ['--permission', `--allow-fs-read=${packageDir}`, `--allow-fs-read=${upstream}`, `--allow-fs-read=${here}`, `--allow-fs-read=${scratch}`,
    `--allow-fs-write=${scratch}`, `--allow-fs-write=${resultFile}`,
    join(here, 'run-demo.mjs'), join(upstream, topic + '.ts'), resultFile];
  const { timedOut } = await runGroup(process.execPath, args, { cwd: scratch, timeout: 120_000, env: { PATH: process.env.PATH, HOME: scratch } });
  let result = timedOut ? { status: 'error', code: 'Timeout', message: 'no result within 120 s' } : undefined;
  result ??= existsSync(resultFile) ? JSON.parse(readFileSync(resultFile, 'utf8'))
    : { status: 'error', code: 'NoResult', message: 'the runner exited without a result' };
  const docx = join(scratch, 'My Document.docx');
  if (result.status === 'ok' && !existsSync(docx)) {
    result = { status: 'error', code: 'NoOutput', message: 'the demo ended without writing My Document.docx' };
  }
  // Messages name files of the checkout and of the scratch directory; the scoreboard must not depend on them.
  const repo = fileURLToPath(new URL('../../../../', import.meta.url)).replace(/\/$/, '');
  if (result.message) result.message = result.message.replaceAll(repo, '<repo>').replaceAll(scratch, '<scratch>').replaceAll(dir, '<run>');
  if (result.status !== 'ok') return { id, ...result };
  const { stdout } = await run(python, ['-I', join(here, 'dump-docx.py'), docx], { maxBuffer: 1 << 28, timeout: 120_000, killSignal: 'SIGKILL' });
  const golden = JSON.parse(readFileSync(join(here, 'golden', id + '.json'), 'utf8'));
  const { diffs, applied } = compare(golden, JSON.parse(stdout));
  writeFileSync(join(dir, id + '.dump.json'), stdout);
  return diffs.length
    ? { id, status: 'fail', diffs: diffs.length, first: diffs.slice(0, 3), generic: [...new Set(diffs.map(d => d.generic))], applied }
    : { id, status: 'pass', applied };
}

async function runAll(dir, python) {
  const ids = Object.keys(classification.demos);
  const results = new Map();
  let next = 0;
  await Promise.all(Array.from({ length: 4 }, async () => {
    while (next < ids.length) {
      const id = ids[next++];
      const golden = JSON.parse(readFileSync(join(here, 'golden', id + '.json'), 'utf8'));
      results.set(id, golden.skipped ? { id, status: 'skipped', reason: `asset: ${golden.needs.join(', ')}` } : await runOne(id, dir, python));
    }
  }));
  return ids.map(id => results.get(id));
}

// ----------------------------------------------------------------- scoreboard

export function reason(r) {
  if (r.status === 'skipped') return `needs ${r.reason.replace('asset: ', '')}, not vendored`;
  if (r.status === 'pass') return r.applied?.length ? `known difference applied: ${r.applied.join(', ')}` : '';
  if (r.status === 'fail') {
    const d = r.first[0];
    return `${r.diffs} difference(s), ${r.generic.length} path(s); first \`${d.path}\`: upstream ${short(d.up)}, ours ${short(d.ours)}`;
  }
  const entry = r.status === 'refused' ? knownRefusal(r) : null;
  const text = r.message.startsWith(r.code) ? r.message : `${r.code}${r.option ? ` at \`${r.option}\`` : ''}: ${short(r.message, 90).slice(1, -1)}`;
  return entry ? `${text} (known difference: ${entry.code} ${entry.option})` : text;
}

export function render(results) {
  const milestoneOf = id => classification.demos[id].class;
  const rows = MILESTONES.map(m => {
    const mine = results.filter(r => milestoneOf(r.id) === m);
    return [m, mine.length, ...STATUSES.map(s => mine.filter(r => r.status === s).length)];
  });
  const total = ['all', results.length, ...STATUSES.map(s => results.filter(r => r.status === s).length)];
  const m1 = rows[0];
  const lines = [
    '# docx 9.21.0 compatibility scoreboard (ADR-0038)',
    '',
    'Generated by `node packages/docx/test/docxjs/scoreboard.mjs --write`; CI runs it with `--check` (job `docx-docxjs`).',
    'Each vendored demo (`packages/docx/test/docxjs/upstream/demo/`) runs against `@ooxml-rs/docx/docxjs`; our output',
    'and the committed golden dump of upstream\'s output (`golden/`, made in the S1 sandbox) are dumped by `dump.py`',
    '(python-docx 1.2.0, after `normalize.py`) and compared with `packages/docx/known-differences.json` applied.',
    'A demo passes when it ran to the end and the dumps are equal. `refused`: our library refused an option',
    '(`DocxJSCompatError` or a build refusal). `error`: the demo failed in another way (an upstream export we do not',
    'have, a crash). `skipped`: the demo reads an asset that is not vendored, so no golden dump exists.',
    'Milestones are those of `classification.json` (regenerated by `classify.py`).',
    '',
    `M1: ${m1[2]} of ${m1[1]} demos pass. All demos: ${total[2]} of ${total[1]} pass.`,
    '',
    '## Per milestone',
    '',
    '| Milestone | Demos | pass | fail | refused | error | skipped |',
    '| --- | --- | --- | --- | --- | --- | --- |',
    ...[...rows, total].map(r => `| ${r.join(' | ')} |`),
    '',
    '## Per demo',
    '',
    '| Demo | Milestone | Result | Reason |',
    '| --- | --- | --- | --- |',
    ...MILESTONES.flatMap(m => results.filter(r => milestoneOf(r.id) === m)
      .map(r => `| \`${r.id}\` | ${m} | ${r.status} | ${inline(reason(r))} |`)),
    '',
  ];
  return lines.join('\n');
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  const keep = args.includes('--keep') ? args[args.indexOf('--keep') + 1] : null;
  const dir = keep ?? mkdtempSync(join(tmpdir(), 'docxjs-harness-'));
  mkdirSync(dir, { recursive: true });
  try {
    const text = render(await runAll(dir, process.env.PYTHON ?? 'python3'));
    if (args.includes('--write')) writeFileSync(scoreboardUrl, text);
    else if (args.includes('--check')) {
      if (readFileSync(scoreboardUrl, 'utf8') !== text) {
        writeFileSync(join(dir, 'docxjs-scoreboard.md'), text);
        const old = new Set(readFileSync(scoreboardUrl, 'utf8').split('\n'));
        for (const line of text.split('\n')) if (!old.has(line)) console.error('+ ' + line);
        console.error(`docs/compat/docxjs-scoreboard.md is out of date; regenerate it with --write (new text in ${dir})`);
        process.exitCode = 1;
      }
    } else console.log(text);
  } finally {
    if (!keep && process.exitCode !== 1) rmSync(dir, { recursive: true, force: true });
  }
}
