import { DocxJSCompatError, ENUMS } from './contract.mjs';
import { convertInchesToTwip, convertMillimetersToTwip, column, document, story, paragraph, record, textRun } from './normalize.mjs';

export { DocxJSCompatError, convertInchesToTwip, convertMillimetersToTwip };
export const { HeadingLevel, AlignmentType, UnderlineType, LineRuleType, HighlightColor, PageOrientation, SectionType, NumberFormat, PageNumber } = ENUMS;

// Constructors only record normalized options (ADR-0038 §1); a refused option records nothing.
export class TextRun {
  constructor(input) { record(this, textRun(input)); }
}

// src/file/paragraph/run/empty-children.ts:207-211
export class Tab {
  constructor() { record(this, { kind: 'tab' }); }
}

// src/file/paragraph/formatting/break.ts:65-70
export class PageBreak {
  constructor() { record(this, { kind: 'runs', inlines: [{ kind: 'break', type: 'page' }] }); }
}

export class Paragraph {
  constructor(input) { record(this, paragraph(input)); }
}

export class Document {
  constructor(input) { record(this, document(input)); }
}

// src/file/header.ts:42-73
export class Header {
  constructor(input = { children: [] }) { record(this, story(input, 'Header')); }
}

export class Footer {
  constructor(input = { children: [] }) { record(this, story(input, 'Footer')); }
}

export class Column {
  constructor(input) { record(this, column(input)); }
}
