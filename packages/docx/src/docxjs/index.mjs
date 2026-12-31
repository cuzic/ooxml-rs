import { DocxJSCompatError, ENUMS } from './contract.mjs';
import { convertInchesToTwip, convertMillimetersToTwip, document, paragraph, record, textRun } from './normalize.mjs';

// paragraph/formatting/tab-stop.ts:TabStopPosition
export const TabStopPosition = Object.freeze({ MAX: 9026 });
export { DocxJSCompatError, convertInchesToTwip, convertMillimetersToTwip };
export const { HeadingLevel, AlignmentType, UnderlineType, LineRuleType, HighlightColor, PageOrientation, SectionType, BorderStyle, ShadingType, TabStopType, LeaderType } = ENUMS;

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
