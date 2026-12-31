import { copyFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { build } from "esbuild";

// Builds dist/pptxgenjs.bundle.js, the single-file ./pptxgenjs/bundle entry
// with the full shared Wasm inlined as base64 (same shape as ./bundle).
// Run from build.sh; also used by the tarball checks.
const packageDir = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const packageUrl = pathToFileURL(packageDir + "/");
await build({
  absWorkingDir: packageDir,
  stdin: {
    resolveDir: packageDir,
    contents: `
      import encoded from "./wasm/ooxml_pptx_wasm_bg.wasm";
      import init, { build, inspect } from "./wasm/ooxml_pptx_wasm.js";
      import { createPptxGenJS } from "./src/pptxgenjs/index.mjs";
      export { PptxGenJSCompatError } from "./src/pptxgenjs/index.mjs";
      await init({ module_or_path: Uint8Array.from(atob(encoded), c => c.charCodeAt(0)) });
      const blankDeckInfo = JSON.parse(inspect(build(null, JSON.stringify({
        version: 1, base: null, created: '2000-01-01T00:00:00Z', presentation: {}, slides: [],
      }))));
      export default createPptxGenJS({ build, inspect, blankDeckInfo });
    `,
  },
  bundle: true,
  format: "esm",
  minify: true,
  loader: { ".wasm": "base64" },
  outfile: "dist/pptxgenjs.bundle.js",
});

await copyFile(
  new URL("src/pptxgenjs.d.ts", packageUrl),
  new URL("dist/pptxgenjs.bundle.d.ts", packageUrl),
);
