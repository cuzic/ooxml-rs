import init, { build } from '../wasm/ooxml_docx_wasm.js';
import { createPacker } from './docxjs/packer.mjs';

export * from './docxjs/index.mjs';

await init();
export const Packer = createPacker(build);
