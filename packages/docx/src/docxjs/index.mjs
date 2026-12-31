import { DocxJSCompatError, ENUMS } from './contract.mjs';
import { convertInchesToTwip, convertMillimetersToTwip, document, noteReferenceRun, paragraph, record, textRun } from './normalize.mjs';

export { DocxJSCompatError, convertInchesToTwip, convertMillimetersToTwip };
export const { HeadingLevel, AlignmentType, UnderlineType, LineRuleType, HighlightColor, PageOrientation, SectionType } = ENUMS;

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

// src/file/footnotes/footnote/run/reference-run.ts:117-125 and src/file/endnotes/endnote/run/reference-run.ts:48-56
export class FootnoteReferenceRun {
  constructor(id) { record(this, noteReferenceRun(id, false)); }
}
export class EndnoteReferenceRun {
  constructor(id) { record(this, noteReferenceRun(id, true)); }
}

export class Paragraph {
  constructor(input) { record(this, paragraph(input)); }
}

export class Document {
  constructor(input) { record(this, document(input)); }
}
