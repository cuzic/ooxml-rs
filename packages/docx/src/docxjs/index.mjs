import { DocxJSCompatError, ENUMS } from './contract.mjs';
import {
  bookmark, convertInchesToTwip, convertMillimetersToTwip, document, hyperlink, pageReference, paragraph, record, sequentialIdentifier, textRun,
} from './normalize.mjs';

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

// src/file/paragraph/links/hyperlink.ts
export class ExternalHyperlink {
  constructor(input) { record(this, hyperlink(input, 'ExternalHyperlink')); }
}
export class InternalHyperlink {
  constructor(input) { record(this, hyperlink(input, 'InternalHyperlink')); }
}

// src/file/paragraph/links/bookmark.ts
export class Bookmark {
  constructor(input) { record(this, bookmark(input)); }
}

// src/file/paragraph/links/pageref.ts
export class PageReference {
  constructor(bookmarkId, input) { record(this, pageReference(bookmarkId, input)); }
}

// src/file/paragraph/run/sequential-identifier.ts
export class SequentialIdentifier {
  constructor(identifier) { record(this, sequentialIdentifier(identifier)); }
}

export class Paragraph {
  constructor(input) { record(this, paragraph(input)); }
}

export class Document {
  constructor(input) { record(this, document(input)); }
}
