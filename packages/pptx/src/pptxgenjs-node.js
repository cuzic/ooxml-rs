import { readFile } from 'node:fs/promises';
import init from '../wasm/ooxml_pptx_wasm.js';

export { PptxGenJSCompatError } from './pptxgenjs/index.mjs';

const module_or_path = await readFile(new URL('../wasm/ooxml_pptx_wasm_bg.wasm', import.meta.url));
await init({ module_or_path });
// Evaluate the common entry only after init() can reuse the Node instance.
const { default: PptxGenJS } = await import('./pptxgenjs.js');
export default PptxGenJS;
