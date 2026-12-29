// Run from the scratch browser project (cwd): bundle the pptxgenjs entry with
// esbuild, check the module graph excludes ./template JS (ADR-0037 criterion
// 8, browser condition), and stage the check pages.
import assert from 'node:assert/strict';
import { copyFile, mkdir, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';

const project = process.cwd();
const here = new URL('.', import.meta.url);
const require = createRequire(resolve(project, 'package.json'));
const { build } = require('esbuild');
console.log('esbuild', require('esbuild/package.json').version);

await mkdir(resolve(project, 'sources'), { recursive: true });
await copyFile(new URL('entry.mjs', here), resolve(project, 'sources', 'entry.mjs'));
const result = await build({
  entryPoints: [resolve(project, 'sources', 'entry.mjs')],
  bundle: true,
  format: 'esm',
  target: 'esnext',
  metafile: true,
  outdir: resolve(project, 'dist', 'esbuild'),
});
const inputs = Object.keys(result.metafile.inputs);
assert.ok(inputs.some((input) => input.endsWith('/src/pptxgenjs.js')), inputs.join('\n'));
assert.deepEqual(inputs.filter((input) => /\/src\/(api|prompt|template[^/]*)\.js$/.test(input)), []);
// The glue fetches the .wasm by relative URL instead of importing it, so
// no wasm loader is configured; serve the asset next to the bundle.
await copyFile(
  resolve(project, 'node_modules/@ooxml-rs/pptx/wasm/ooxml_pptx_wasm_bg.wasm'),
  resolve(project, 'dist', 'esbuild', 'ooxml_pptx_wasm_bg.wasm'),
);

await copyFile(new URL('native.html', here), resolve(project, 'native.html'));
await copyFile(new URL('single-file.html', here), resolve(project, 'single-file.html'));
await writeFile(resolve(project, 'check-esbuild.html'), `<!doctype html>
<meta charset="utf8">
<title>pptxgenjs esbuild bundle</title>
<body>Running</body>
<script type="module" src="/dist/esbuild/entry.js"></script>
`);
