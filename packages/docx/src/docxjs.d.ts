// Types for the M1 contract (docxjs-option-contracts.mjs). Options outside it are refused at run time.
export const HeadingLevel: Readonly<Record<'HEADING_1' | 'HEADING_2' | 'HEADING_3' | 'HEADING_4' | 'HEADING_5' | 'HEADING_6' | 'TITLE', string>>;
export const AlignmentType: Readonly<Record<string, string>>;
export const UnderlineType: Readonly<Record<string, string>>;
export const LineRuleType: Readonly<Record<string, string>>;
export const HighlightColor: Readonly<Record<string, string>>;
export const PageOrientation: Readonly<{ PORTRAIT: 'portrait'; LANDSCAPE: 'landscape' }>;
export const SectionType: Readonly<Record<string, string>>;
export function convertInchesToTwip(inches: number): number;
export function convertMillimetersToTwip(millimeters: number): number;

export type Measure = number | `${number}` | `${number}${'mm' | 'cm' | 'in' | 'pt' | 'pc' | 'pi'}`;

export class DocxJSCompatError extends Error {
  code: 'UNSUPPORTED_OPTION' | 'INVALID_VALUE';
  api: string;
  option: string;
  value: unknown;
}
/** A refusal raised by the Rust side, with ooxml-docx-wasm's `{ code, path, message }`. */
export interface BuildError extends Error { code: string; path: string; message: string }

export interface ITextRunOptions {
  text?: string;
  children?: (string | Tab)[];
  break?: number | `${number}` | boolean;
  bold?: boolean;
  italics?: boolean;
  underline?: boolean | { type?: string };
  strike?: boolean;
  color?: string;
  size?: Measure;
  font?: string | { ascii?: string; hAnsi?: string; eastAsia?: string; cs?: string };
  highlight?: string;
}
export class TextRun { constructor(options: string | ITextRunOptions); }
export class Tab { constructor(); }
export class PageBreak { constructor(); }

export interface IParagraphOptions {
  text?: string;
  children?: (TextRun | PageBreak)[];
  heading?: string;
  style?: string;
  alignment?: string;
  spacing?: { before?: Measure; after?: Measure; line?: Measure; lineRule?: string };
  indent?: { left?: Measure; right?: Measure; firstLine?: Measure; hanging?: Measure };
  keepNext?: boolean;
  keepLines?: boolean;
  pageBreakBefore?: boolean;
}
export class Paragraph { constructor(options: string | IParagraphOptions); }

export interface IDocumentOptions {
  sections: {
    properties?: {
      page?: {
        size?: { width?: Measure; height?: Measure; orientation?: 'portrait' | 'landscape' };
        margin?: Partial<Record<'top' | 'right' | 'bottom' | 'left' | 'header' | 'footer' | 'gutter', Measure>>;
      };
      type?: string;
      titlePage?: boolean;
    };
    children: Paragraph[];
  }[];
  title?: string;
  subject?: string;
  creator?: string;
  keywords?: string;
  description?: string;
  lastModifiedBy?: string;
}
export class Document { constructor(options: IDocumentOptions); }

// Use Buffer when Node types are present without requiring them in browsers.
type NodeBuffer = typeof globalThis extends { Buffer: { prototype: infer B } } ? B : Uint8Array;
/** `prettify` and `overrides` are outside the contract: passing either rejects with UNSUPPORTED_OPTION. */
export const Packer: {
  toBuffer(doc: Document, prettify?: undefined, overrides?: undefined): Promise<NodeBuffer>;
  toBlob(doc: Document, prettify?: undefined, overrides?: undefined): Promise<Blob>;
  toArrayBuffer(doc: Document, prettify?: undefined, overrides?: undefined): Promise<ArrayBuffer>;
  toBase64String(doc: Document, prettify?: undefined, overrides?: undefined): Promise<string>;
  /** A binary string, one character per byte, as upstream's JSZip `string` output. */
  toString(doc: Document, prettify?: undefined, overrides?: undefined): Promise<string>;
};
