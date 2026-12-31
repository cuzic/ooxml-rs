// Node entry: the browser declarations, with toBuffer returning a Buffer, plus toStream (needs @types/node).
import type { Buffer } from 'node:buffer';
import type { Readable } from 'node:stream';
import { Packer as BrowserPacker, type Document } from './docxjs.js';
export * from './docxjs.js';
export const Packer: Omit<typeof BrowserPacker, 'toBuffer'> & {
  toBuffer(doc: Document, prettify?: false | '', overrides?: readonly []): Promise<Buffer>;
  toStream(doc: Document, prettify?: false | '', overrides?: readonly []): Readable;
};
