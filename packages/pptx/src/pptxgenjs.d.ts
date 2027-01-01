export class PptxGenJSCompatError extends Error {
  constructor(code: string, api: string, option?: string, value?: unknown);
  code: string;
  api: string;
  option?: string;
  value?: unknown;
  path?: string;
  rustCode?: string;
}

type Coordinate = number | `${number}` | `${number}%`;
export interface HyperlinkOptions {
  url?: string;
  slide?: number;
  tooltip?: string;
}
export type LineDashType = 'solid' | 'dash' | 'dashDot' | 'lgDash' | 'lgDashDot' | 'lgDashDotDot' | 'sysDash' | 'sysDot';
export type LineArrowType = 'none' | 'arrow' | 'diamond' | 'oval' | 'stealth' | 'triangle';
export interface ShadowOptions {
  type: 'outer' | 'inner' | 'none';
  blur?: number;
  offset?: number;
  angle?: number;
  opacity?: number;
  color?: string;
}
// ShapeFillProps (PptxGenJS 4.0.1): `type: 'none'` needs no colour.
export type FillOptions = string | { color: string; transparency?: number; type?: 'solid' } | { type: 'none'; color?: string; transparency?: number };
export interface ShapeOptions {
  x?: Coordinate;
  y?: Coordinate;
  w?: Coordinate;
  h?: Coordinate;
  objectName?: string;
  fill?: FillOptions;
  line?: { color?: string; width?: number; dashType?: LineDashType; beginArrowType?: LineArrowType; endArrowType?: LineArrowType };
  hyperlink?: HyperlinkOptions;
  rectRadius?: number;
  rotate?: number;
  flipH?: boolean;
  flipV?: boolean;
  shadow?: ShadowOptions;
}
// PNG, JPEG, GIF and SVG. `transparency` is 0-100 percent (written as a:alphaModFix).
// Signed srcRect edges allow padding when the sizing box extends beyond the image.
export interface ImageSizing {
  type: 'contain' | 'cover' | 'crop';
  w?: Coordinate;
  h?: Coordinate;
  x?: Coordinate;
  y?: Coordinate;
}
export interface ImageOptions {
  x?: Coordinate;
  y?: Coordinate;
  w?: Coordinate;
  h?: Coordinate;
  data?: string;
  path?: string;
  altText?: string;
  objectName?: string;
  rotate?: number;
  flipH?: boolean;
  flipV?: boolean;
  transparency?: number;
  shadow?: ShadowOptions;
  hyperlink?: HyperlinkOptions;
  sizing?: ImageSizing;
  rounding?: boolean;
}
interface Style {
  fontSize?: number | `${number}`;
  fontFace?: string;
  bold?: boolean;
  italic?: boolean;
  underline?: boolean | { style: string; color?: string };
  color?: string;
  transparency?: number;
  align?: 'left' | 'center' | 'right' | 'justify';
}
/** Run character options (addText shape and run level, not table cells). */
interface RunStyle {
  strike?: boolean | 'sngStrike' | 'dblStrike';
  highlight?: string;
  charSpacing?: number;
  subscript?: boolean;
  superscript?: boolean;
}
export interface BulletOptions {
  type?: string;
  style?: string;
  startAt?: number | `${number}`;
  numberStartAt?: number | `${number}`;
  code?: string;
  characterCode?: string;
  indent?: number | `${number}`;
}
export interface TabStopOptions {
  position?: number;
  alignment?: 'l' | 'r' | 'ctr' | 'dec';
}
interface Paragraph {
  bullet?: boolean | BulletOptions;
  paraSpaceBefore?: number | `${number}`;
  paraSpaceAfter?: number | `${number}`;
  lineSpacing?: number | `${number}`;
  lineSpacingMultiple?: number | `${number}`;
  tabStops?: TabStopOptions[];
  indentLevel?: number | `${number}`;
}
export interface TextOptions extends ShapeOptions, Style, RunStyle, Paragraph {
  shape?: string;
  valign?: 'top' | 'middle' | 'bottom';
  margin?: number | number[];
  fit?: 'none' | 'shrink' | 'resize';
  wrap?: boolean;
  isTextBox?: boolean;
  /** Accepted and, as upstream, not written. */
  border?: { type?: 'none' | 'dash' | 'solid'; color?: string; pt?: number | `${number}` };
  /** Extension (decks made by `load`): a layout placeholder by name or by `{ type, idx }`. */
  placeholder?: string | { type?: string; idx?: number };
}
export interface TextRun {
  text: string | number;
  options?: Style & RunStyle & Paragraph & { breakLine?: boolean; softBreakBefore?: boolean; hyperlink?: HyperlinkOptions };
}
// Readonly: the slide getters return these deeply frozen, unlike upstream's
// mutable objects (upstream serializes the getter object itself; this API
// normalizes at assignment, so a mutable getter would split read state from
// the written deck). Object literals still assign to readonly members.
export type SlideBackground =
  | { readonly color: string; readonly transparency?: number }
  // `data` is a base64 data URI; `path` a file (Node), https URL or browser URL, read at write time.
  | { readonly data: string; readonly path?: undefined }
  | { readonly path: string; readonly data?: undefined };
export interface SlideNumberOptions {
  readonly x?: Coordinate;
  readonly y?: Coordinate;
  readonly w?: Coordinate;
  readonly h?: Coordinate;
  readonly align?: 'left' | 'center' | 'right';
  readonly bold?: boolean;
  readonly color?: string;
  readonly fontFace?: string;
  readonly fontSize?: number | `${number}`;
  readonly margin?: number | readonly number[];
  readonly valign?: 'top' | 'middle' | 'bottom';
}
export interface TableBorder {
  type?: 'solid' | 'none' | 'dash';
  pt?: number | string;
  color?: string;
}
interface TableFont extends Omit<Style, 'align' | 'transparency'> {
  hyperlink?: HyperlinkOptions;
}
interface TableFormat<B = TableBorder> extends TableFont {
  fill?: FillOptions;
  valign?: 'top' | 'middle' | 'center' | 'bottom' | 'btm' | 'c' | 'm';
  margin?: number | [number, number, number, number];
  align?: Style['align'];
  border?: B | [B | null | 0, B | null | 0, B | null | 0, B | null | 0];
}
export interface TableCellOptions extends TableFormat<TableBorder & { type?: 'solid' | 'none' }> {
  colspan?: number;
  rowspan?: number;
}
export interface TableCell {
  text: string | number | { text: string | number; options?: TableFont & { breakLine?: boolean; align?: Style['align']; bullet?: Paragraph['bullet'] } }[];
  options?: TableCellOptions;
}
export interface TableOptions extends TableFormat {
  autoPage?: boolean;
  autoPageRepeatHeader?: boolean;
  autoPageHeaderRows?: number;
  autoPageLineWeight?: number;
  autoPageCharWeight?: number;
  autoPageSlideStartY?: number;
  /** Only `false` (upstream logs the layout with `true`). */
  verbose?: false;
  x?: Coordinate;
  y?: Coordinate;
  w?: Coordinate;
  h?: Coordinate;
  colW?: number | number[];
  rowH?: number | number[];
}
export interface Slide {
  hidden: boolean;
  background: SlideBackground | null;
  /** @deprecated upstream since v3.3.0; use `background`. Refused once a background is set. */
  bkgd?: string;
  /** Default text colour of later `addText` calls. */
  color?: string | null;
  slideNumber: SlideNumberOptions | null;
  /** The slides that got pages 2..n of this slide's last `addTable` (`[]` without autoPage); undefined before any `addTable`, as upstream. */
  readonly newAutoPagedSlides: Slide[];
  addText(text: string | number | TextRun[], options?: TextOptions): this;
  addShape(name: string, options?: ShapeOptions): this;
  addTable(rows: (TableCell | string | number)[][], options?: TableOptions): this;
  addImage(options: ImageOptions): this;
  addNotes(text: string): this;
}

// Use Buffer when Node types are present without requiring them in browsers.
type NodeBuffer = typeof globalThis extends { Buffer: { prototype: infer B } } ? B : Uint8Array;
interface Outputs {
  '': Blob;
  blob: Blob;
  array: number[];
  arraybuffer: ArrayBuffer;
  uint8array: Uint8Array;
  nodebuffer: NodeBuffer;
  STREAM: NodeBuffer;
  string: string;
  binarystring: string;
  base64: string;
}
export default class PptxGenJS {
  /** Extension, not PptxGenJS: open an existing deck and append slides to it (ADR-0037 §4). */
  static load(input: Uint8Array | ArrayBuffer | Blob): Promise<PptxGenJS>;
  get layout(): string | undefined;
  set layout(name: string);
  // On a deck made by `load` these read undefined until assigned.
  author: string;
  title: string;
  company: string;
  subject: string;
  revision: string;
  readonly SchemeColor: Readonly<{
    text1: 'tx1'; text2: 'tx2'; background1: 'bg1'; background2: 'bg2';
    accent1: 'accent1'; accent2: 'accent2'; accent3: 'accent3';
    accent4: 'accent4'; accent5: 'accent5'; accent6: 'accent6';
  }>;
  readonly colors: { readonly [K in keyof PptxGenJS['SchemeColor'] as Uppercase<K>]: PptxGenJS['SchemeColor'][K] };
  readonly ShapeType: Readonly<Record<string, string>>;
  readonly shapes: Readonly<Record<string, string>>;
  defineSlideMaster(options: {
    title: string;
    /** `fill` is upstream's deprecated name of `color` (before v3.5.0). */
    background?: SlideBackground | { readonly fill: string; readonly transparency?: number };
    slideNumber?: SlideNumberOptions;
    /** Slide margin in inches, top/right/bottom/left or one for all; sets addTable's default width and autoPage's area. */
    margin?: number | [number, number, number, number];
    objects?: Array<
      | { rect: Omit<ShapeOptions, 'hyperlink'> }
      | { line: Omit<ShapeOptions, 'hyperlink'> }
      | { image: Omit<ImageOptions, 'hyperlink'> }
      | { text: { text: string; options?: Omit<TextOptions, 'hyperlink' | 'placeholder'> } }
      | { placeholder: { text?: string; options: Pick<ShapeOptions, 'x' | 'y' | 'w' | 'h'>
          & Pick<TextOptions, 'align' | 'valign' | 'margin' | 'color' | 'fontSize' | 'fontFace'> & {
          name: string; type?: 'body' | 'title' | 'pic' | 'chart' | 'tbl' | 'media'
        } } }
    >;
  }): void;
  defineLayout(options: { name: string; width: number; height: number }): void;
  addSection(options: { title: string; order?: number }): void;
  addSlide(options?: { sectionTitle?: string; masterName?: string; layoutPart?: string }): Slide;
  write<T extends keyof Outputs = 'blob'>(input?: T | { outputType?: T } | null): Promise<Outputs[T]>;
  writeFile(input?: string | { fileName?: string }): Promise<string>;
  stream(): Promise<NodeBuffer>;
}
