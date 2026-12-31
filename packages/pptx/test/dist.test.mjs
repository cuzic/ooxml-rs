// Installed-tarball checks for the pptxgenjs entries (ADR-0037 criterion 8):
// the single-file bundle, a missing Wasm asset, and exclusion of
// ./template JS. Runs in the scratch project of ci-node.sh against the
// packed tarball, and also directly from the repo against the build tree.
// The bundler check is in pptxgenjs-model.test.mjs.
import assert from "node:assert/strict";
import { copyFile, cp, mkdtemp, readFile, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import PptxGenJS from "@ooxml-rs/pptx/pptxgenjs";
import * as entry from "@ooxml-rs/pptx/pptxgenjs";

// ADR-0037 M1 unit 16: measured 5,664,901 bytes in CI after main's units 4, 7 and 17,
// with ~14% headroom, the same thinking as ./bundle (3,000,000 over 2,633,466).
// Re-measured locally on this PR's merge with main (unit 9 hyperlinks): main alone is 6,421,573 bytes
// (budget 6,450,000), this PR 6,609,306; the budget moves to 6,900,000 (~4% headroom).
// #853: build.sh strips the Wasm name and producers sections (-1.78 MB raw); the bundle is 4,250,506 bytes,
// so the budget moves down to 4,850,000 (~14% headroom).
// ADR-0037 M1 unit 11 (#889): CI measured 4,850,972 bytes after the table unit merged with main;
// the budget moves to 5,500,000 (~13% headroom).
const BUDGET = 5_500_000;

async function packageRoot() {
  try {
    const sibling = new URL("../package.json", import.meta.url);
    if (JSON.parse(await readFile(sibling, "utf8")).name === "@ooxml-rs/pptx") {
      return new URL("..", import.meta.url);
    }
  } catch {
    // Not inside the package checkout; use the scratch layout below.
  }
  return new URL("./node_modules/@ooxml-rs/pptx/", import.meta.url);
}

async function oneSlide(Pres) {
  const pres = new Pres();
  pres.addSlide().addText("Dist", { x: 1, y: 1, w: 4, h: 1 });
  const bytes = await pres.write({ outputType: "uint8array" });
  assert.ok(bytes instanceof Uint8Array && bytes.length > 0);
  assert.deepEqual(bytes.subarray(0, 2), Uint8Array.of(0x50, 0x4b));
  return bytes;
}

test("pptxgenjs single-file bundle fits the budget and needs no asset", async (t) => {
  const root = await packageRoot();
  const bundleUrl = new URL("dist/pptxgenjs.bundle.js", root);
  const { size } = await stat(bundleUrl);
  assert.ok(size <= BUDGET, `Bundle is ${size} bytes`);

  const standaloneDir = await mkdtemp(join(tmpdir(), "pptxgenjs-bundle-"));
  t.after(() => rm(standaloneDir, { recursive: true, force: true }));
  const standaloneUrl = pathToFileURL(join(standaloneDir, "pptxgenjs.bundle.mjs"));
  await copyFile(bundleUrl, standaloneUrl);
  const fetch = globalThis.fetch;
  delete globalThis.fetch;
  try {
    const standalone = await import(standaloneUrl);
    assert.deepEqual(Object.keys(standalone).sort(), Object.keys(entry).sort());
    await oneSlide(standalone.default);
    const installed = await import("@ooxml-rs/pptx/pptxgenjs/bundle");
    assert.deepEqual(Object.keys(installed).sort(), Object.keys(entry).sort());
    const [fromEntry, fromBundle] = await Promise.all([
      oneSlide(PptxGenJS),
      oneSlide(installed.default),
    ]);
    assert.ok(fromEntry.length > 0 && fromBundle.length > 0);
  } finally {
    globalThis.fetch = fetch;
  }

  // The single-file bundle must not pull in ./template JS. The template
  // bundle contains the same markers, so the check is not vacuous.
  const markers = [
    "analyzeTemplate",
    "TemplateError",
    "buildPrompt",
    "Invalid template data",
    "Populate a PowerPoint deck",
  ];
  const [single, template] = await Promise.all([
    readFile(bundleUrl, "utf8"),
    readFile(new URL("dist/template.bundle.js", root), "utf8"),
  ]);
  for (const marker of markers) {
    assert.ok(template.includes(marker), marker);
    assert.ok(!single.includes(marker), marker);
  }
  assert.ok(single.includes("PptxGenJSCompatError"));
});

// The bundler check (esbuild over ./pptxgenjs) lives in
// pptxgenjs-model.test.mjs: it runs from the repo, where esbuild is
// installed, while this file also runs where it is not.

test("a missing Wasm asset rejects the ./pptxgenjs import", async (t) => {
  const packageDir = dirname(dirname(fileURLToPath(import.meta.resolve("@ooxml-rs/pptx/pptxgenjs"))));
  const copy = await mkdtemp(join(tmpdir(), "pptxgenjs-no-wasm-"));
  t.after(() => rm(copy, { recursive: true, force: true }));
  await cp(packageDir, copy, {
    recursive: true,
    filter: (src) => relative(packageDir, src).split("/")[0] !== "node_modules",
  });
  await rm(join(copy, "wasm", "ooxml_pptx_wasm_bg.wasm"));
  await assert.rejects(import(pathToFileURL(join(copy, "src", "pptxgenjs-node.js")).href), /ENOENT/);
  const { default: SingleFile } = await import(pathToFileURL(join(copy, "dist", "pptxgenjs.bundle.js")).href);
  await oneSlide(SingleFile);
});
