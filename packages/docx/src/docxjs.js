import init, { build, inspect } from '../wasm/ooxml_docx_wasm.js';
import { hook } from './docxjs/hook.mjs';
import { createLoad, createPacker } from './docxjs/packer.mjs';

export * from './docxjs/index.mjs';

await init();
hook.load = createLoad(inspect);
export const Packer = createPacker(build);
