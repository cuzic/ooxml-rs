// Run from a scratch project with the packed @ooxml-rs/xlsx and webpack installed.
import assert from 'node:assert/strict';
import { copyFile, cp, mkdir, readdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { gzipSync } from 'node:zlib';

const project = process.cwd();
const require = createRequire(resolve(project, 'package.json'));
const webpack = require('webpack');
assert.equal(require('exceljs/package.json').version, '4.4.0');
const inputDir = resolve(project, 'sources');
await mkdir(inputDir, { recursive: true });

const fixtures = {
  exceljs: "export { Workbook } from '@ooxml-rs/xlsx/exceljs';",
  'exceljs-default': [
    "import ExcelJS from '@ooxml-rs/xlsx/exceljs';",
    "import * as named from '@ooxml-rs/xlsx/exceljs';",
    "const { default: omitted, ...exports } = named;",
    "if (Object.keys(ExcelJS).length !== Object.keys(exports).length || Object.entries(exports).some(([key, value]) => ExcelJS[key] !== value)) throw Error('ExcelJS default namespace');",
    "export default ExcelJS;",
  ].join('\n'),
  sheetjs: "export { read, write, stream } from '@ooxml-rs/xlsx/sheetjs';",
  both: [
    "export { Workbook } from '@ooxml-rs/xlsx/exceljs';",
    "export { read, write } from '@ooxml-rs/xlsx/sheetjs';",
  ].join('\n'),
};

const pairedFixtures = {
  ssf: "export { SSF } from '@ooxml-rs/xlsx/sheetjs';",
  ...fixtures,
  'exceljs-reference': fixtures.exceljs.replace('@ooxml-rs/xlsx/exceljs', 'exceljs'),
  'exceljs-default-reference': "export { default } from 'exceljs';",
  'sheetjs-reference': fixtures.sheetjs.replace('@ooxml-rs/xlsx/sheetjs', 'xlsx'),
};

for (const [name, source] of Object.entries(pairedFixtures)) {
  const entry = resolve(inputDir, name + '.mjs');
  const path = resolve(project, 'dist', name);
  await writeFile(entry, source);
  const compiler = webpack({
    mode: 'production',
    target: ['web', 'es2022'],
    entry,
    experiments: { outputModule: true },
    output: { path, clean: true, filename: 'bundle.mjs', library: { type: 'module' } },
  });
  const stats = await new Promise((resolve, reject) => {
    compiler.run((error, result) => compiler.close((closeError) => {
      if (error || closeError) reject(error ?? closeError);
      else resolve(result);
    }));
  });
  const result = stats.toJson({ all: false, assets: true, errors: true, modules: true, nestedModules: true, usedExports: true });
  assert.equal(stats.hasErrors(), false, JSON.stringify(result.errors));
  function flatten(modules) {
    return modules.flatMap((module) => [module, ...flatten(module.modules ?? [])]);
  }
  const modules = flatten(result.modules ?? []);
  const names = modules.map(module => module.name).filter(Boolean);
  for (const adapter of ['exceljs', 'sheetjs']) {
    assert.equal(names.some((module) => module.endsWith('/src/' + adapter + '.js')),
      name === adapter || name === 'both' || adapter === 'exceljs' && name === 'exceljs-default', names.join('\n'));
  }
  if (name === 'exceljs-default') {
    assert.ok(!names.some(module => /exceljs-(?:node|stream-.*-node)\.js$/.test(module)), names.join('\n'));
  }
  if (name === 'exceljs' || name === 'exceljs-default') {
    const adapter = modules.find(module => module.name?.endsWith('/src/exceljs.js'));
    const bundle = await readFile(resolve(path, 'bundle.mjs'), 'utf8');
    // RelationshipType is a public key of the namespace and is unused by Workbook.
    const namespaceKey = /\bRelationshipType\b/;
    if (name === 'exceljs') assert.deepEqual(adapter.usedExports, ['Workbook']);
    assert.equal(namespaceKey.test(bundle), name === 'exceljs-default',
      name + ': unexpected default namespace retention');
  }
  const reference = name.endsWith('-reference');
  const assets = await readdir(path);
  assert.equal(assets.filter((name) => name.endsWith('.wasm')).length, reference || name === 'ssf' ? 0 : 1);
  if (reference) continue;
  for (const filename of assets) {
    const bytes = await readFile(resolve(path, filename));
    console.log(name, filename, bytes.length, gzipSync(bytes).length);
  }
}

await copyFile(new URL('./reference.html', import.meta.url), resolve(project, 'reference.html'));
await copyFile(new URL('./bundles.html', import.meta.url), resolve(project, 'bundles.html'));
await copyFile(new URL('../../../reference/fixtures/xlsx/poi/57523.xlsx', import.meta.url),
  resolve(project, '57523.xlsx'));

const deployment = resolve(project, 'deployment');
await mkdir(deployment, { recursive: true });
await copyFile(resolve(project, 'bundles.html'), resolve(deployment, 'bundles.html'));
await copyFile(resolve(project, '57523.xlsx'), resolve(deployment, '57523.xlsx'));
await cp(resolve(project, 'dist/both'), resolve(deployment, 'dist/both'), { recursive: true });
