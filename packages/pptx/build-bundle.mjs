import { copyFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

const packageDir = fileURLToPath(new URL(".", import.meta.url));
await build({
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
