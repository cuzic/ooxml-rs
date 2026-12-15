import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { readFormats } from '../sheetjs-option-contracts.mjs';

function generate(t, declaration) {
  const cwd = mkdtempSync(join(tmpdir(), 'xlsx-compat-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  mkdirSync(join(cwd, 'src'));
  symlinkSync(new URL('../node_modules/', import.meta.url), join(cwd, 'node_modules'), 'junction');
  for (const file of ['package.json', 'generate-compat-table.mjs', 'exceljs-option-contracts.mjs',
    'sheetjs-option-contracts.mjs', 'core-property-kinds.mjs', 'print-margin-defaults.mjs',
    'worksheet-visibility.mjs']) {
    copyFileSync(new URL('../' + file, import.meta.url), join(cwd, file));
  }
  for (const entry of ['exceljs', 'exceljs-node', 'exceljs-node-entry', 'sheetjs', 'sheetjs-browser', 'sheetjs-node']) {
    writeFileSync(join(cwd, 'src', entry + '.d.ts'), '// placeholder\n\n');
  }
  writeFileSync(join(cwd, 'src/exceljs-entry.d.ts'), declaration);
  const path = join(cwd, 'README.md');
  const original = '<!-- compat-table:begin -->\n<!-- compat-table:end -->\n';
  writeFileSync(path, original);
  const result = spawnSync(process.execPath, ['generate-compat-table.mjs'], { cwd, encoding: 'utf8' });
  return { ...result, cwd, original, output: readFileSync(path, 'utf8') };
}

for (const [name, declaration, expected] of [
  ['object constraint and newline separators', `export interface Foo<T extends { a: 1 }> {
    other: string
    realMember(): void
  }`, ['| `Foo properties` | `other` |', '| `Foo` | `realMember()` |']],
  ['ambient module', "declare module 'x' { export function hidden(): void; }",
    ['| `namespace` | `"x"` |', '| `"x"` | `hidden` |']],
  ['re-export and inheritance', `declare class Base<T> { inherited(): void; static make(): void; }
    declare class Hid extends Base<{ x: 1 }> { m(): void; }
    export { Hid as Visible };`, ['| `class` | `Visible` |', '| `Visible` | `m()`, `inherited()` |',
    '| `Visible static` | `make()` |']],
  ['generic callback', 'export interface List { sortBy<T extends (a: number) => void>(fn: T): void; }',
    ['| `List` | `sortBy()` |']],
  ['static members', 'export class Item { static of(): Item; static readonly count: number; }',
    ['| `Item static` | `of()` |', '| `Item static properties` | `count` |']],
  ['declare class', 'export declare class Extra { name: string; }',
    ['| `class` | `Extra` |', '| `Extra properties` | `name` |']],
  ['comments and literals', `// see foo(
    export interface Text {
      /* ) ) ; } */ readonly sep: '(';
      "quoted(": "// (";
      next(): void; // (
    }`, ['| \`Text properties\` | \`sep\`, \`"quoted("\` |', '| \`Text\` | \`next()\` |']],
]) {
  test('lists ' + name, t => {
    const { status, stderr, output } = generate(t, declaration);
    assert.equal(status, 0, stderr);
    for (const row of expected) assert.ok(output.includes(row), row);
  });
}

for (const [name, declaration, diagnostic] of [
  ['const enum', 'export declare const enum E { A }', '1: Unsupported export E'],
  ['enum', '\nexport enum Mode { A, B }', '2: Unsupported export'],
  ['unresolved star', "export * from './missing.js';", '1: Unsupported export'],
  ['re-export', "export { a as b } from './other.js';", '1: Unsupported export'],
  ['computed method', 'export interface Items {\n  // iterator\n  [Symbol.iterator](): Iterator<number>;\n}',
    '3: Unsupported member of Items'],
]) {
  test('reports the location of an unsupported ' + name, t => {
    const { status, stderr, original, output } = generate(t, declaration);
    assert.equal(status, 1);
    assert.ok(stderr.includes('exceljs-entry.d.ts:' + diagnostic), stderr);
    assert.equal(output, original);
  });
}

test('lists read formats and the keys of their readText variants', t => {
  const { status, stderr, output } = generate(t, '');
  assert.equal(status, 0, stderr);
  const rows = output.split('\n').filter(row => row.startsWith('| Read | '));
  assert.deepEqual(rows.map(row => row.split(' | ')[1]).sort(), Object.keys(readFormats).sort());
  const row = format => rows.find(line => line.startsWith('| Read | ' + format + ' |'));
  assert.doesNotMatch(row('CSV'), /bookProps/);
  assert.match(row('XLML'), /cellStyles/);
  for (const format of ['FODS', 'ODS']) {
    assert.match(row(format), /bookProps/);
    assert.doesNotMatch(row(format), /cellStyles/);
  }
});

test('--check rejects an additional package export even when it reuses existing types', t => {
  const { cwd, status, stderr } = generate(t, 'export interface Item { name: string }');
  assert.equal(status, 0, stderr);
  const check = () => spawnSync(process.execPath, ['generate-compat-table.mjs', '--check'], { cwd, encoding: 'utf8' });
  assert.equal(check().status, 0);
  const path = join(cwd, 'package.json');
  const manifest = JSON.parse(readFileSync(path, 'utf8'));
  manifest.exports['./extra'] = manifest.exports['./exceljs'];
  writeFileSync(path, JSON.stringify(manifest));
  const result = check();
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Unsupported package export \.\/extra/);
});

test('follows both types conditions and labels internal book types', t => {
  const { cwd } = generate(t, '');
  const path = join(cwd, 'package.json');
  const manifest = JSON.parse(readFileSync(path, 'utf8'));
  const entry = manifest.exports['./sheetjs'].import;
  entry.types = './browser.d.ts';
  entry.node.types = './node.d.ts';
  writeFileSync(path, JSON.stringify(manifest));
  writeFileSync(join(cwd, 'browser.d.ts'), `
    interface Metadata { bookType: 'xlsx' }
    export interface BrowserBook extends Metadata {}
    export function read(): BrowserBook;
    export default read;
  `);
  writeFileSync(join(cwd, 'node.d.ts'), 'export interface NodeBook { path: string }');
  const result = spawnSync(process.execPath, ['generate-compat-table.mjs'], { cwd, encoding: 'utf8' });
  assert.equal(result.status, 0, result.stderr);
  const output = readFileSync(join(cwd, 'README.md'), 'utf8');
  assert.ok(output.includes('| `BrowserBook properties` | `bookType` |'));
  assert.ok(output.includes('| `NodeBook properties` | `path` |'));
  assert.ok(output.includes('| Read result | `Metadata` (internal, not importable) | `xlsx` |'));
});
