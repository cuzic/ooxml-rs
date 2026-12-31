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

export interface IExternalHyperlinkOptions { children: TextRun[]; link: string }
export interface IInternalHyperlinkOptions { children: TextRun[]; anchor: string }
/** The hyperlink must hold exactly one TextRun with text; `tooltip` is outside the contract. */
export class ExternalHyperlink { private readonly _brandExternalHyperlink: never; constructor(options: IExternalHyperlinkOptions); }
export class InternalHyperlink { private readonly _brandInternalHyperlink: never; constructor(options: IInternalHyperlinkOptions); }
export interface IBookmarkOptions { id: string; children: ParagraphChild[] }
export class Bookmark { private readonly _brandBookmark: never; constructor(options: IBookmarkOptions); }
/** Written dirty. `useRelativePosition` is outside the contract. */
export class PageReference { private readonly _brandPageReference: never; constructor(bookmarkId: string, options?: { hyperlink?: boolean }); }
/** Written dirty. */
export class SequentialIdentifier { private readonly _brandSequentialIdentifier: never; constructor(identifier: string); }
export type ParagraphChild = TextRun | PageBreak | ExternalHyperlink | InternalHyperlink | Bookmark | PageReference | SequentialIdentifier;

export interface IParagraphOptions {
  text?: string;
  children?: ParagraphChild[];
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
    children: (Paragraph | TableOfContents)[];
  }[];
  features?: { updateFields?: boolean };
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

export const LeaderType: Readonly<{ DOT: 'dot'; HYPHEN: 'hyphen'; MIDDLE_DOT: 'middleDot'; NONE: 'none'; UNDERSCORE: 'underscore' }>;
export class StyleLevel {
  readonly styleName: string;
  readonly level: number;
  constructor(styleName: string, level: number);
}
export interface ITableOfContentsOptions {
  captionLabel?: string;
  entriesFromBookmark?: string;
  captionLabelIncludingNumbers?: string;
  sequenceAndPageNumbersSeparator?: string;
  tcFieldIdentifier?: string;
  hyperlink?: boolean;
  tcFieldLevelRange?: string;
  pageNumbersEntryLevelsRange?: string;
  headingStyleRange?: string;
  entryAndPageNumberSeparator?: string;
  seqFieldIdentifierForPrefix?: string;
  stylesWithLevels?: readonly StyleLevel[];
  useAppliedParagraphOutlineLevel?: boolean;
  preserveTabInEntries?: boolean;
  preserveNewLineInEntries?: boolean;
  hideTabAndPageNumbersInWebView?: boolean;
  beginDirty?: boolean;
  tabLeader?: (typeof LeaderType)[keyof typeof LeaderType];
  cachedEntries?: readonly { title: string; level: number; page?: number; href?: string }[];
}
export class TableOfContents {
  private readonly _brandTableOfContents: never;
  constructor(alias?: string, options?: ITableOfContentsOptions);
}
