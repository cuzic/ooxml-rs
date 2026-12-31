import { DocxJSCompatError, ENUMS } from './contract.mjs';
import { convertInchesToTwip, convertMillimetersToTwip, document, paragraph, record, styleLevel, tableOfContents, textRun } from './normalize.mjs';

// paragraph/formatting/tab-stop.ts:TabStopPosition
export const TabStopPosition = Object.freeze({ MAX: 9026 });
export { DocxJSCompatError, convertInchesToTwip, convertMillimetersToTwip };
export const { LevelFormat, HeadingLevel, AlignmentType, UnderlineType, LineRuleType, HighlightColor, PageOrientation, SectionType, BorderStyle, ShadingType, TabStopType, LeaderType } = ENUMS;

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

// src/file/table-of-contents/table-of-contents-properties.ts:20-29
export class StyleLevel {
  constructor(styleName, level) { Object.assign(this, styleLevel(styleName, level)); }
}

export class TableOfContents {
  constructor(alias, input) { record(this, tableOfContents(alias, input)); }
}

export class Document {
  constructor(input) { record(this, document(input)); }
}
