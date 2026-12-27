import assert from "node:assert/strict";
import { readFile, realpath } from "node:fs/promises";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

test("browser ESM loads its relative Wasm URL only once after a failed fetch", async () => {
  const root = new URL("./node_modules/@ooxml-rs/pptx/", import.meta.url);
  const { analyzeTemplate } = await import(new URL("src/template.js", root));
  const pptx = new Uint8Array(await readFile(new URL("./template.pptx", import.meta.url)));
  const originalFetch = globalThis.fetch;
  const fetched = [];
  const wasmFile = await realpath(new URL("wasm/ooxml_pptx_wasm_bg.wasm", root));
  globalThis.fetch = async (url) => {
    fetched.push(fileURLToPath(url));
    if (fetched.length <= 2) throw new Error("Temporary Wasm fetch failure");
    return new Response(await readFile(url), {
      headers: { "Content-Type": "application/wasm" },
    });
  };
  try {
    const failures = await Promise.allSettled([analyzeTemplate(pptx), analyzeTemplate(pptx)]);
    for (const failure of failures) {
      assert.equal(failure.status, "rejected");
      assert.equal(failure.reason.message, "Temporary Wasm fetch failure");
    }
    assert.deepEqual(fetched, [wasmFile]);
    await assert.rejects(import(new URL("src/pptxgenjs.js?missing", root)), /Temporary Wasm fetch failure/);
    const [first, second] = await Promise.all([analyzeTemplate(pptx), analyzeTemplate(pptx)]);
    assert.deepEqual(first, second);
    assert.equal(first.layouts[0].name, "agenda");
    const { default: PptxGenJS } = await import(new URL("src/pptxgenjs.js", root));
    const deck = new PptxGenJS();
    deck.addSlide().addText("Browser");
    assert.ok((await deck.write({ outputType: "uint8array" })).byteLength > 0);
    assert.deepEqual(fetched, [wasmFile, wasmFile, wasmFile]);
  } finally {
    globalThis.fetch = originalFetch;
  }
});
