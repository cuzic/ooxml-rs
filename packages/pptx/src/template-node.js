import { readFile } from "node:fs/promises";
import init from "../wasm/ooxml_pptx_wasm.js";
import { templateApi } from "./api.js";

export { TemplateError } from "./api.js";
export { buildPrompt } from "./prompt.js";
export const { analyzeTemplate, validateData, renderPptx } = templateApi(async () => {
  const module_or_path = await readFile(new URL("../wasm/ooxml_pptx_wasm_bg.wasm", import.meta.url));
  await init({ module_or_path });
});
