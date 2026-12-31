// Types for the M1 contract (docxjs-option-contracts.mjs). Options outside it are refused at run time.
export const HeadingLevel: Readonly<Record<'HEADING_1' | 'HEADING_2' | 'HEADING_3' | 'HEADING_4' | 'HEADING_5' | 'HEADING_6' | 'TITLE', string>>;
export const LevelFormat: Readonly<Record<string, string>>;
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
  code: 'UNSUPPORTED_OPTION' | 'INVALID_VALUE' | 'UNKNOWN_NUMBERING';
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
export class TextRun { private readonly _brandTextRun: never; constructor(options: string | ITextRunOptions); }
export class Tab { private readonly _brandTab: never; constructor(); }
export class PageBreak { private readonly _brandPageBreak: never; constructor(); }

export interface IParagraphOptions {
  numbering?: { reference: string; level: number; instance?: number; restart?: boolean; custom?: boolean };
  bullet?: { level: number };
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
export class Paragraph { private readonly _brandParagraph: never; constructor(options: string | IParagraphOptions); }

export interface ILevelOptions {
  level: number;
  format?: string;
  text?: string;
  start?: number;
  alignment?: string;
  style?: {
    paragraph?: Pick<IParagraphOptions, 'alignment' | 'spacing' | 'indent' | 'keepNext' | 'keepLines' | 'pageBreakBefore'>;
    run?: Omit<ITextRunOptions, 'text' | 'children' | 'break'>;
  };
}

export interface IDocumentOptions {
  numbering?: { config: readonly { reference: string; levels: readonly ILevelOptions[] }[] };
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
export class Document { private readonly _brandDocument: never; constructor(options: IDocumentOptions); }

/**
 * `prettify` and `overrides` are outside the contract. Only the values upstream treats as not set are
 * accepted (`false`, `PrettifyType.NONE` = `""`, `undefined`, `[]`); anything else rejects with UNSUPPORTED_OPTION.
 */
type Prettify = false | '';
type Overrides = readonly [];
export const Packer: {
  toBuffer(doc: Document, prettify?: Prettify, overrides?: Overrides): Promise<Uint8Array>;
  toBlob(doc: Document, prettify?: Prettify, overrides?: Overrides): Promise<Blob>;
  toArrayBuffer(doc: Document, prettify?: Prettify, overrides?: Overrides): Promise<ArrayBuffer>;
  toBase64String(doc: Document, prettify?: Prettify, overrides?: Overrides): Promise<string>;
  /** A binary string, one character per byte, as upstream's JSZip `string` output. */
  toString(doc: Document, prettify?: Prettify, overrides?: Overrides): Promise<string>;
};
