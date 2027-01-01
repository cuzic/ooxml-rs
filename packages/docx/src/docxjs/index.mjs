import { DocxJSCompatError, ENUMS } from './contract.mjs';
import { hook } from './hook.mjs';
import {
  bookmark, column, convertInchesToTwip, convertMillimetersToTwip, document, hyperlink, imageRun, noteReferenceRun, pageReference, paragraph, record, sequentialIdentifier,
  story, styleLevel, table, tableCell, tableOfContents, tableRow, textRun,
} from './normalize.mjs';

// paragraph/formatting/tab-stop.ts:TabStopPosition
export const TabStopPosition = Object.freeze({ MAX: 9026 });
export { DocxJSCompatError, convertInchesToTwip, convertMillimetersToTwip };
export const { LevelFormat, NumberFormat, PageNumber, HeadingLevel, AlignmentType, UnderlineType, LineRuleType, HighlightColor, PageOrientation, SectionType, WidthType, TableLayoutType, HeightRule, VerticalAlignTable, VerticalAlign, BorderStyle, ShadingType, TabStopType, LeaderType } = ENUMS;

// Constructors only record normalized options (ADR-0038 §1); a refused option records nothing.
export class TextRun {
  constructor(input) { record(this, textRun(input)); }
}

// src/file/paragraph/run/image-run.ts:114
export class ImageRun {
  constructor(input) { record(this, imageRun(input)); }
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

// src/file/table-of-contents/table-of-contents-properties.ts:20-29
export class StyleLevel {
  constructor(styleName, level) { Object.assign(this, styleLevel(styleName, level)); }
}

export class TableOfContents {
  constructor(alias, input) { record(this, tableOfContents(alias, input)); }
}

export class Document {
  constructor(input) { record(this, document(input)); }

  // ADR-0038 §4: the extension. Appends `options.sections` to an existing document; a refused option records nothing.
  static async load(bytes, options) {
    // this file alone has no way to read a base: the entry that holds the Wasm module installs the reader
    if (!hook.load) throw new DocxJSCompatError('INVALID_VALUE', 'Document.load', undefined, undefined);
    return hook.load(Object.create(Document.prototype), bytes, options);
  }
}

export class TableCell {
  constructor(input) { record(this, tableCell(input)); }
}

export class TableRow {
  constructor(input) { record(this, tableRow(input)); }
}

export class Table {
  constructor(input) { record(this, table(input)); }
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
