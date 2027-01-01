// Types for the M1 contract (docxjs-option-contracts.mjs). Options outside it are refused at run time.
export const HeadingLevel: Readonly<Record<'HEADING_1' | 'HEADING_2' | 'HEADING_3' | 'HEADING_4' | 'HEADING_5' | 'HEADING_6' | 'TITLE', string>>;
export const LevelFormat: Readonly<Record<string, string>>;
export const NumberFormat: Readonly<{ DECIMAL: 'decimal'; UPPER_ROMAN: 'upperRoman'; LOWER_ROMAN: 'lowerRoman'; UPPER_LETTER: 'upperLetter'; LOWER_LETTER: 'lowerLetter'; ORDINAL: 'ordinal'; CARDINAL_TEXT: 'cardinalText'; ORDINAL_TEXT: 'ordinalText'; HEX: 'hex'; CHICAGO: 'chicago'; IDEOGRAPH_DIGITAL: 'ideographDigital'; JAPANESE_COUNTING: 'japaneseCounting'; AIUEO: 'aiueo'; IROHA: 'iroha'; DECIMAL_FULL_WIDTH: 'decimalFullWidth'; DECIMAL_HALF_WIDTH: 'decimalHalfWidth'; JAPANESE_LEGAL: 'japaneseLegal'; JAPANESE_DIGITAL_TEN_THOUSAND: 'japaneseDigitalTenThousand'; DECIMAL_ENCLOSED_CIRCLE: 'decimalEnclosedCircle'; DECIMAL_FULL_WIDTH_2: 'decimalFullWidth2'; AIUEO_FULL_WIDTH: 'aiueoFullWidth'; IROHA_FULL_WIDTH: 'irohaFullWidth'; DECIMAL_ZERO: 'decimalZero'; BULLET: 'bullet'; GANADA: 'ganada'; CHOSUNG: 'chosung'; DECIMAL_ENCLOSED_FULL_STOP: 'decimalEnclosedFullstop'; DECIMAL_ENCLOSED_PAREN: 'decimalEnclosedParen'; DECIMAL_ENCLOSED_CIRCLE_CHINESE: 'decimalEnclosedCircleChinese'; IDEOGRAPH_ENCLOSED_CIRCLE: 'ideographEnclosedCircle'; IDEOGRAPH_TRADITIONAL: 'ideographTraditional'; IDEOGRAPH_ZODIAC: 'ideographZodiac'; IDEOGRAPH_ZODIAC_TRADITIONAL: 'ideographZodiacTraditional'; TAIWANESE_COUNTING: 'taiwaneseCounting'; IDEOGRAPH_LEGAL_TRADITIONAL: 'ideographLegalTraditional'; TAIWANESE_COUNTING_THOUSAND: 'taiwaneseCountingThousand'; TAIWANESE_DIGITAL: 'taiwaneseDigital'; CHINESE_COUNTING: 'chineseCounting'; CHINESE_LEGAL_SIMPLIFIED: 'chineseLegalSimplified'; CHINESE_COUNTING_TEN_THOUSAND: 'chineseCountingThousand'; KOREAN_DIGITAL: 'koreanDigital'; KOREAN_COUNTING: 'koreanCounting'; KOREAN_LEGAL: 'koreanLegal'; KOREAN_DIGITAL_2: 'koreanDigital2'; VIETNAMESE_COUNTING: 'vietnameseCounting'; RUSSIAN_LOWER: 'russianLower'; RUSSIAN_UPPER: 'russianUpper'; NONE: 'none'; NUMBER_IN_DASH: 'numberInDash'; HEBREW_1: 'hebrew1'; HEBREW_2: 'hebrew2'; ARABIC_ALPHA: 'arabicAlpha'; ARABIC_ABJAD: 'arabicAbjad'; HINDI_VOWELS: 'hindiVowels'; HINDI_CONSONANTS: 'hindiConsonants'; HINDI_NUMBERS: 'hindiNumbers'; HINDI_COUNTING: 'hindiCounting'; THAI_LETTERS: 'thaiLetters'; THAI_NUMBERS: 'thaiNumbers'; THAI_COUNTING: 'thaiCounting'; BAHT_TEXT: 'bahtText'; DOLLAR_TEXT: 'dollarText'; CUSTOM: 'custom' }>;
export const PageNumber: Readonly<{ CURRENT: 'CURRENT'; TOTAL_PAGES: 'TOTAL_PAGES'; TOTAL_PAGES_IN_SECTION: 'TOTAL_PAGES_IN_SECTION'; CURRENT_SECTION: 'SECTION' }>;
export const AlignmentType: Readonly<Record<string, string>>;
export const UnderlineType: Readonly<Record<string, string>>;
export const LineRuleType: Readonly<Record<string, string>>;
export const HighlightColor: Readonly<Record<string, string>>;
export const PageOrientation: Readonly<{ PORTRAIT: 'portrait'; LANDSCAPE: 'landscape' }>;
export const SectionType: Readonly<Record<string, string>>;
export const BorderStyle: Readonly<Record<string, string>>;
export const ShadingType: Readonly<Record<string, string>>;
export const TabStopType: Readonly<Record<'LEFT' | 'RIGHT' | 'CENTER' | 'BAR' | 'CLEAR' | 'DECIMAL' | 'END' | 'NUM' | 'START', string>>;
export const TabStopPosition: Readonly<{ MAX: 9026 }>;
export function convertInchesToTwip(inches: number): number;
export function convertMillimetersToTwip(millimeters: number): number;

export type Measure = number | `${number}` | `${number}${'mm' | 'cm' | 'in' | 'pt' | 'pc' | 'pi'}`;

export class DocxJSCompatError extends Error {
  code: 'UNSUPPORTED_OPTION' | 'INVALID_VALUE' | 'UNKNOWN_NUMBERING' | 'UNKNOWN_FOOTNOTE'
    // Document.load (ADR-0038 §4)
    | 'TRACK_CHANGES_ON' | 'DOCUMENT_PROTECTED' | 'STALE_FIELDS' | 'STYLE_EXISTS' | 'UNKNOWN_STYLE' | 'STYLE_AMBIGUOUS' | 'DUPLICATE_STYLE_NAME';
  api: string;
  option: string;
  value: unknown;
}
/** A refusal raised by the Rust side, with ooxml-docx-wasm's `{ code, path, message }`. */
export interface BuildError extends Error { code: string; path: string; message: string }

export interface IBorderOptions { style: string; color?: string; size?: number; space?: number }
export interface IShadingOptions { fill?: string; color?: string; type?: string }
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
  allCaps?: boolean;
  smallCaps?: boolean;
  doubleStrike?: boolean;
  characterSpacing?: Measure;
  kern?: Measure;
  language?: { value?: string; eastAsia?: string; bidirectional?: string };
  border?: IBorderOptions;
  shading?: IShadingOptions;
  superScript?: boolean;
  subScript?: boolean;
  sizeComplexScript?: boolean | Measure;
}
export class TextRun { private readonly _brandTextRun: never; constructor(options: string | ITextRunOptions); }
export class Tab { private readonly _brandTab: never; constructor(); }
export class PageBreak { private readonly _brandPageBreak: never; constructor(); }
/** The id of a note in `footnotes` / `endnotes` (an integer from 1). A note object in its place is refused (UNSUPPORTED_OPTION). */
export class FootnoteReferenceRun { private readonly _brandFootnoteReferenceRun: never; constructor(id: number); }
export class EndnoteReferenceRun { private readonly _brandEndnoteReferenceRun: never; constructor(id: number); }

export interface IExternalHyperlinkOptions { children: TextRun[]; link: string }
export interface IInternalHyperlinkOptions { children: TextRun[]; anchor: string }
/** The hyperlink must hold exactly one TextRun with text; `tooltip` is outside the contract. */
export class ExternalHyperlink { private readonly _brandExternalHyperlink: never; constructor(options: IExternalHyperlinkOptions); }
export class InternalHyperlink { private readonly _brandInternalHyperlink: never; constructor(options: IInternalHyperlinkOptions); }
/** `data` is bytes or a base64 string (a data URI too); `width` and `height` are pixels at 96 to the inch. */
export interface IImageOptions {
  type?: 'png' | 'jpg' | 'gif' | 'bmp';
  data: Uint8Array | ArrayBuffer | string;
  transformation: { width: number; height: number; rotation?: number; flip?: { horizontal?: boolean; vertical?: boolean } };
  altText?: { name?: string; description?: string; title?: string };
}
export class ImageRun { private readonly _brandImageRun: never; constructor(options: IImageOptions); }
export interface IBookmarkOptions { id: string; children: ParagraphChild[] }
export class Bookmark { private readonly _brandBookmark: never; constructor(options: IBookmarkOptions); }
/** Written dirty. `useRelativePosition` is outside the contract. */
export class PageReference { private readonly _brandPageReference: never; constructor(bookmarkId: string, options?: { hyperlink?: boolean }); }
/** Written dirty. */
export class SequentialIdentifier { private readonly _brandSequentialIdentifier: never; constructor(identifier: string); }
export type ParagraphChild = TextRun | PageBreak | FootnoteReferenceRun | EndnoteReferenceRun | ImageRun | ExternalHyperlink | InternalHyperlink | Bookmark | PageReference | SequentialIdentifier;

export interface IParagraphOptions {
  numbering?: { reference: string; level: number; instance?: number; restart?: boolean; custom?: boolean };
  bullet?: { level: number };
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
  border?: Partial<Record<'top' | 'bottom' | 'left' | 'right' | 'between', IBorderOptions>>;
  shading?: IShadingOptions;
  tabStops?: { type: string; position: Measure; leader?: string }[];
  leftTabStop?: Measure;
  rightTabStop?: Measure;
  outlineLevel?: number;
  widowControl?: boolean;
  bidirectional?: boolean;
  thematicBreak?: boolean;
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

type StyleRun = Omit<ITextRunOptions, 'text' | 'children' | 'break'>;
type StyleParagraph = Omit<IParagraphOptions, 'text' | 'children' | 'heading' | 'style' | 'numbering' | 'bullet'>;
interface CharacterStyle {
  name?: string;
  basedOn?: string;
  next?: string;
  link?: string;
  quickFormat?: boolean;
  run?: StyleRun;
}
interface ParagraphStyle extends CharacterStyle { paragraph?: StyleParagraph }
export interface IStylesOptions {
  default?: { document?: { run?: StyleRun; paragraph?: StyleParagraph } }
    & Partial<Record<'title' | 'heading1' | 'heading2' | 'heading3' | 'heading4' | 'heading5' | 'heading6'
      | 'strong' | 'listParagraph' | 'caption' | 'bibliography' | 'footnoteText' | 'endnoteText', ParagraphStyle>>
    & Partial<Record<'hyperlink' | 'footnoteReference' | 'endnoteReference' | 'footnoteTextChar'
      | 'endnoteTextChar' | 'lineNumber', CharacterStyle>>;
  paragraphStyles?: (ParagraphStyle & { id: string })[];
  characterStyles?: (CharacterStyle & { id: string })[];
}

/** Paragraphs of text, tabs, breaks and page numbers: a list, link, bookmark, image, pageRef or seq is refused (known differences). */
export class Header { private readonly _brandHeader: never; constructor(options?: { children: (Paragraph | Table)[] }); }
export class Footer { private readonly _brandFooter: never; constructor(options?: { children: (Paragraph | Table)[] }); }
export class Column { private readonly _brandColumn: never; constructor(options: { width: Measure; space?: Measure }); }

export interface IDocumentOptions {
  evenAndOddHeaderAndFooters?: boolean;
  styles?: IStylesOptions;
  numbering?: { config: readonly { reference: string; levels: readonly ILevelOptions[] }[] };
  sections: {
    headers?: Partial<Record<'default' | 'first' | 'even', Header>>;
    footers?: Partial<Record<'default' | 'first' | 'even', Footer>>;
    properties?: {
      column?: { count?: number; space?: Measure; separate?: boolean; equalWidth?: boolean; children?: Column[] };
      page?: {
        pageNumbers?: { start?: number; formatType?: (typeof NumberFormat)[keyof typeof NumberFormat] };
        size?: { width?: Measure; height?: Measure; orientation?: 'portrait' | 'landscape' };
        margin?: Partial<Record<'top' | 'right' | 'bottom' | 'left' | 'header' | 'footer' | 'gutter', Measure>>;
      };
      type?: string;
      titlePage?: boolean;
    };
    children: (Paragraph | Table | TableOfContents)[];
  }[];
  /** Keyed by the id a reference names; each must be referenced once, in the body (not a header or footer). Paragraphs only. */
  footnotes?: Record<number, { children: Paragraph[] }>;
  endnotes?: Record<number, { children: Paragraph[] }>;
  features?: { updateFields?: boolean };
  title?: string;
  subject?: string;
  creator?: string;
  keywords?: string;
  description?: string;
  lastModifiedBy?: string;
}
/** The options `Document.load` takes (ADR-0038 §4); any other is refused (UNSUPPORTED_OPTION). */
export type ILoadOptions = Omit<IDocumentOptions, 'evenAndOddHeaderAndFooters' | 'styles'> & { styles?: Pick<IStylesOptions, 'paragraphStyles' | 'characterStyles'> };
export class Document {
  private readonly _brandDocument: never;
  constructor(options: IDocumentOptions);
  /**
   * Extension: appends `options.sections` to an existing document. The base's own content is kept byte for byte outside
   * the section break, the registries and the appended content; a write gate of the base rejects with TRACK_CHANGES_ON,
   * DOCUMENT_PROTECTED or STALE_FIELDS (unless `features.updateFields`).
   */
  static load(bytes: Uint8Array | ArrayBuffer, options: ILoadOptions): Promise<Document>;
}

/**
 * `prettify` and `overrides` are outside the contract. Only the values upstream treats as not set are
 * accepted (`false`, `PrettifyType.NONE` = `""`, `undefined`, `[]`); anything else rejects with UNSUPPORTED_OPTION.
 */
type Prettify = false | '';
type Overrides = readonly [];
/** When a plan has several problems, which refusal is reported is not specified. */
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
