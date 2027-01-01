import { readFile } from 'node:fs/promises';
import { Readable } from 'node:stream';
import init, { build, inspect } from '../wasm/ooxml_docx_wasm.js';
import { hook } from './docxjs/hook.mjs';
import { createLoad, createPacker } from './docxjs/packer.mjs';

export * from './docxjs/index.mjs';

const module_or_path = await readFile(new URL('../wasm/ooxml_docx_wasm_bg.wasm', import.meta.url));
await init({ module_or_path });
hook.load = createLoad(inspect);
export const Packer = createPacker(build, { Readable });
