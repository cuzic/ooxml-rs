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
import { execFile } from 'node:child_process';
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

const isEmptyParagraph = x => x?.t === 'p' && !x.content?.length && !x.style && (!x.props || !Object.keys(x.props).length);

// TRAILING_EMPTY_PARAGRAPH and REUSED_PARAGRAPH_SECTION_BREAK (known-differences.json): ours holds one body
// paragraph upstream does not write. Returns `ours` without the first empty body paragraph whose removal
// makes the bodies equal, or null. The python-docx paragraph-format row of that paragraph goes with it.
export function withoutExtraEmptyParagraph(up, ours) {
  if (!Array.isArray(up?.body) || !Array.isArray(ours?.body) || ours.body.length !== up.body.length + 1) return null;
  for (let i = 0; i < ours.body.length; i++) {
    if (!isEmptyParagraph(ours.body[i])) continue;
    const body = ours.body.toSpliced(i, 1);
    if (JSON.stringify(body) !== JSON.stringify(up.body)) continue;
    const row = ours.body.slice(0, i).filter(x => x.t === 'p').length;
    return { ...ours, body, pyd_paragraph_format: ours.pyd_paragraph_format?.toSpliced(row, 1) };
  }
  return null;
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
    if (!EXCLUDED.test(generic)) out.push({ path: path.slice(1), generic: generic.slice(1), up, ours });
  }
}

// Compare two dumps with the known differences applied. Returns { diffs, applied } (applied: the entries used).
export function compare(up, ours) {
  const applied = [];
  const extra = withoutExtraEmptyParagraph(up, ours);
  if (extra) { ours = extra; applied.push('TRAILING_EMPTY_PARAGRAPH'); }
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
  let result;
  try {
    await run(process.execPath, args, { cwd: scratch, timeout: 120_000, env: { PATH: process.env.PATH, HOME: scratch }, maxBuffer: 1 << 24 });
  } catch (err) {
    if (err.killed) result = { status: 'error', code: 'Timeout', message: 'no result within 120 s' };
  }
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
  const { stdout } = await run(python, ['-I', join(here, 'dump-docx.py'), docx], { maxBuffer: 1 << 28 });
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
