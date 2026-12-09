export interface TemplateInfo {
  layouts: LayoutInfo[];
  problems: Problem[];
  schema: object;
}

export interface LayoutInfo {
  name: string;
  description?: string;
  slideLayout?: { name: string | null; type: string | null };
  fields: FieldInfo[];
}

export type FieldInfo = {
  name: string;
  description?: string;
  singleLine: boolean;
} & (
  | { type: "text" | "bool" | "textList" }
  | { type: "objectList"; properties: FieldInfo[] }
);

export interface Problem {
  severity: "error" | "warning";
  slide: number;
  shape?: number;
  paragraph?: number;
  code: string;
  message: string;
}

export interface DataError {
  path: string;
  code: string;
  message: string;
}

export class TemplateError extends Error {
  constructor(message: string, errors?: DataError[], code?: string);
  errors: DataError[];
  code: string;
}

export function analyzeTemplate(pptx: Uint8Array | ArrayBuffer): Promise<TemplateInfo>;
/** Validates a value or JSON text. A null options argument uses the defaults. */
export function validateData(info: TemplateInfo, data: unknown, opts?: { limit?: number } | null): Promise<DataError[]>;
/** Renders a deck using a value or JSON text as input. */
export function renderPptx(pptx: Uint8Array | ArrayBuffer, data: unknown): Promise<Uint8Array>;
/** Builds instructions for the template. The default language is `"en"`. */
export function buildPrompt(info: TemplateInfo, opts?: { lang?: "ja" | "en" }): string;
