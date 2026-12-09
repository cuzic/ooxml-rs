import assert from "node:assert/strict";
import { readFile, realpath } from "node:fs/promises";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

test("browser ESM loads its relative Wasm URL only once", async () => {
  const root = new URL("./node_modules/@ooxml-rs/pptx/", import.meta.url);
  const { analyzeTemplate } = await import(new URL("src/template.js", root));
  const pptx = new Uint8Array(await readFile(new URL("./template.pptx", import.meta.url)));
  const originalFetch = globalThis.fetch;
  const fetched = [];
  const wasmFile = await realpath(new URL("wasm/ooxml_pptx_wasm_bg.wasm", root));
  globalThis.fetch = async (url) => {
    fetched.push(fileURLToPath(url));
    return new Response(await readFile(url), {
      headers: { "Content-Type": "application/wasm" },
    });
  };
  try {
    const [first, second] = await Promise.all([analyzeTemplate(pptx), analyzeTemplate(pptx)]);
    assert.deepEqual(first, second);
    assert.equal(first.layouts[0].name, "agenda");
    assert.deepEqual(fetched, [wasmFile]);
  } finally {
    globalThis.fetch = originalFetch;
  }
});
