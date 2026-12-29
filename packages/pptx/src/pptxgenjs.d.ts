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
export interface ShapeOptions {
  x?: Coordinate;
  y?: Coordinate;
  w?: Coordinate;
  h?: Coordinate;
  objectName?: string;
  fill?: { color: string; transparency?: number };
  line?: { color?: string; width?: number };
}
interface Style {
  fontSize?: number | `${number}`;
  fontFace?: string;
  bold?: boolean;
  italic?: boolean;
  underline?: boolean | { style: string };
  color?: string;
  transparency?: number;
  align?: 'left' | 'center' | 'right' | 'justify';
}
export interface BulletOptions {
  type?: string;
  style?: string;
  startAt?: number | `${number}`;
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
export interface TextOptions extends ShapeOptions, Style, Paragraph {
  shape?: string;
  valign?: 'top' | 'middle' | 'bottom';
  margin?: number | number[];
  fit?: 'none' | 'shrink' | 'resize';
  wrap?: boolean;
  /** Extension (decks made by `load`): a layout placeholder by name or by `{ type, idx }`. */
  placeholder?: string | { type?: string; idx?: number };
}
export interface TextRun {
  text: string | number;
  options?: Style & Paragraph & { breakLine?: boolean };
}
export interface Slide {
  hidden: boolean;
  addText(text: string | number | TextRun[], options?: TextOptions): this;
  addShape(name: string, options?: ShapeOptions): this;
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
  readonly ShapeType: Readonly<Record<string, string>>;
  defineLayout(options: { name: string; width: number; height: number }): void;
  addSection(options: { title: string; order?: number }): void;
  addSlide(options?: { sectionTitle?: string; masterName?: string; layoutPart?: string }): Slide;
  write<T extends keyof Outputs = 'blob'>(input?: T | { outputType?: T } | null): Promise<Outputs[T]>;
  writeFile(input?: string | { fileName?: string }): Promise<string>;
  stream(): Promise<NodeBuffer>;
}
