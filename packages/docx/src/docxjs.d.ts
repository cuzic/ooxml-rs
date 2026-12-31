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
export class TextRun { private readonly _brandTextRun: never; constructor(options: string | ITextRunOptions); }
export class Tab { private readonly _brandTab: never; constructor(); }
export class PageBreak { private readonly _brandPageBreak: never; constructor(); }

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
export class Paragraph { private readonly _brandParagraph: never; constructor(options: string | IParagraphOptions); }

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
    children: (Paragraph | Table)[];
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

export const WidthType: Readonly<{ AUTO: 'auto'; DXA: 'dxa'; PERCENTAGE: 'pct'; NIL: 'nil' }>;
export const TableLayoutType: Readonly<{ AUTOFIT: 'autofit'; FIXED: 'fixed' }>;
export const HeightRule: Readonly<{ AUTO: 'auto'; ATLEAST: 'atLeast'; EXACT: 'exact' }>;
export const VerticalAlignTable: Readonly<{ TOP: 'top'; CENTER: 'center'; BOTTOM: 'bottom' }>;
export const VerticalAlign: typeof VerticalAlignTable & Readonly<{ BOTH: 'both' }>;
export const BorderStyle: Readonly<Record<string, string>>;
export const ShadingType: Readonly<Record<string, string>>;
export interface ITableWidthProperties { type?: string; size: Measure | `${number}%` }
export interface IBorderOptions { style: string; size?: number; space?: number; color?: string }
type Sides<K extends string, V> = Partial<Record<'top' | 'bottom' | 'left' | 'right' | K, V>>;
export type ITableCellMarginOptions = Sides<never, Measure> & { marginUnitType?: string };
export interface ITableCellOptions {
  children: (Paragraph | Table)[];
  width?: ITableWidthProperties;
  columnSpan?: number;
  rowSpan?: number;
  verticalAlign?: string;
  shading?: { type?: string; fill?: string; color?: string };
  margins?: ITableCellMarginOptions;
  borders?: Sides<'diagonalDown' | 'diagonalUp', IBorderOptions>;
}
export interface ITableRowOptions {
  children: TableCell[];
  tableHeader?: boolean;
  cantSplit?: boolean;
  height?: { value: Measure; rule: string };
}
export interface ITableOptions {
  rows: TableRow[];
  width?: ITableWidthProperties;
  columnWidths?: Measure[];
  layout?: string;
  alignment?: string;
  indent?: ITableWidthProperties;
  margins?: ITableCellMarginOptions;
  borders?: Sides<'insideHorizontal' | 'insideVertical', IBorderOptions>;
}
export class TableCell { private readonly _brandCell: never; constructor(options: ITableCellOptions); }
export class TableRow { private readonly _brandRow: never; constructor(options: ITableRowOptions); }
export class Table { private readonly _brandTable: never; constructor(options: ITableOptions); }
