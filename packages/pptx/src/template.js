import init from "../wasm/ooxml_pptx_wasm.js";
import { templateApi } from "./api.js";

export { TemplateError } from "./api.js";
export { buildPrompt } from "./prompt.js";
export const { analyzeTemplate, validateData, renderPptx } = templateApi(() => init());
