// Node entry: the browser declarations plus toStream (needs @types/node).
import type { Readable } from 'node:stream';
import { Packer as BrowserPacker } from './docxjs.js';
export * from './docxjs.js';
export const Packer: typeof BrowserPacker & {
  toStream(doc: import('./docxjs.js').Document, prettify?: undefined, overrides?: undefined): Readable;
};
