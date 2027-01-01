// Playwright check for the packed @ooxml-rs/pptx in one engine. Usage:
// node run-distribution.mjs ENGINE ORIGIN (chromium|firefox). Native ESM, the
// esbuild bundle and the single-file bundle each write bytes; native ESM loads
// no ./template JS; a missing Wasm asset rejects the import; the single-file
// bundle fetches no Wasm.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';

const require = createRequire(resolve(process.cwd(), 'package.json'));
const { chromium, firefox } = require('playwright');
const [engine, origin] = process.argv.slice(2);
assert.ok(engine === 'chromium' || engine === 'firefox');
const type = engine === 'firefox' ? firefox : chromium;
const browser = await type.launch({
  executablePath: process.env[engine.toUpperCase() + '_PATH'],
  timeout: 15000,
});
console.log(engine, browser.version());

async function bytes(page, path) {
  await page.goto(origin + path);
  await page.waitForFunction(() => document.body.innerText !== 'Running', null, { timeout: 30000 });
  const n = Number(await page.locator('body').innerText());
  assert.ok(Number.isInteger(n) && n > 0, path + ': ' + n);
  return n;
}

try {
  const page = await browser.newPage();
  page.on('pageerror', (error) => { throw error; });
  // ADR-0037 criterion 8: the native module graph must not reach ./template JS.
  const templateJs = [];
  const recordTemplateJs = (request) => {
    if (/\/src\/(api|prompt|template[^/]*)\.js$/.test(request.url())) templateJs.push(request.url());
  };
  page.on('request', recordTemplateJs);
  console.log(engine, 'native', await bytes(page, '/native.html'));
  page.off('request', recordTemplateJs);
  assert.deepEqual(templateJs, [], 'native ESM must not load ./template JS');
  console.log(engine, 'esbuild', await bytes(page, '/check-esbuild.html'));
  let wasmRequests = 0;
  page.on('request', (request) => { if (request.url().endsWith('.wasm')) wasmRequests++; });
  console.log(engine, 'single-file', await bytes(page, '/single-file.html'));
  assert.equal(wasmRequests, 0, 'single-file bundle must not fetch Wasm');

  // A missing Wasm asset rejects the entry import. Use a fresh document so a
  // cached module cannot bypass the missing asset.
  let attempts = 0;
  await page.route('**/*.wasm', (route) => {
    attempts++;
    return route.fulfill({ status: 404 });
  });
  await page.goto(origin + '/');
  const rejected = await page.evaluate(() =>
    import('/node_modules/@ooxml-rs/pptx/src/pptxgenjs.js').then(() => false, () => true));
  assert.ok(attempts > 0, 'expected an attempted Wasm load');
  assert.ok(rejected, 'expected import to reject when Wasm is missing');
  console.log(engine, 'missing-wasm rejects');
} finally {
  await browser.close();
}
