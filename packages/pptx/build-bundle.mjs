import { copyFile } from "node:fs/promises";
import { basename, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

const packageDir = fileURLToPath(new URL(".", import.meta.url));
const templateDir = resolve(process.argv[2]);
await build({
  // Redirect both the inline bytes and api.js's relative glue import.
  plugins: [{
    name: "template-only-wasm",
    setup(builder) {
      builder.onResolve({ filter: /\/wasm\/ooxml_pptx_wasm(\.js|_bg\.wasm)$/ }, ({ path }) => ({
        path: resolve(templateDir, basename(path)),
      }));
    },
  }],
  absWorkingDir: packageDir,
  stdin: {
    resolveDir: packageDir,
    contents: `
      import encoded from "./wasm/ooxml_pptx_wasm_bg.wasm";
      import init from "./wasm/ooxml_pptx_wasm.js";
      import { templateApi } from "./src/api.js";
      export { TemplateError } from "./src/api.js";
      export { buildPrompt } from "./src/prompt.js";
      export const { analyzeTemplate, validateData, renderPptx } = templateApi(() =>
        init({ module_or_path: Uint8Array.from(atob(encoded), c => c.charCodeAt(0)) })
      );
    `,
  },
  bundle: true,
  format: "esm",
  minify: true,
  loader: { ".wasm": "base64" },
  outfile: "dist/template.bundle.js",
});

await copyFile(
  new URL("src/template.d.ts", import.meta.url),
  new URL("dist/template.bundle.d.ts", import.meta.url),
);
