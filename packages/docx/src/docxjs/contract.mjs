// Source of truth for the supported docx 9.21.0 classes and option paths (ADR-0038 §2).
// `docxjs-option-contracts.mjs` at the package root is generated from this file
// (`node scripts/gen-contracts.mjs`, verified with `--check`).

export class DocxJSCompatError extends Error {
  constructor(code, api, option, value) {
    super(code + ' at ' + api + (option ? '.' + option : ''));
    Object.assign(this, { name: 'DocxJSCompatError', code, api, option, value });
  }
}

export function check(ok, api, option, value) {
  if (!ok) throw new DocxJSCompatError('INVALID_VALUE', api, option, value);
  return value;
}

const margin = ['top', 'right', 'bottom', 'left', 'header', 'footer', 'gutter'];

// Keys are the option objects a class reads; a value is the list of option keys it accepts.
export const CONTRACTS = {
  TableOfContents: [
    'captionLabel', 'entriesFromBookmark', 'captionLabelIncludingNumbers', 'sequenceAndPageNumbersSeparator',
    'tcFieldIdentifier', 'hyperlink', 'tcFieldLevelRange', 'pageNumbersEntryLevelsRange', 'headingStyleRange',
    'entryAndPageNumberSeparator', 'seqFieldIdentifierForPrefix', 'stylesWithLevels', 'useAppliedParagraphOutlineLevel',
    'preserveTabInEntries', 'preserveNewLineInEntries', 'hideTabAndPageNumbersInWebView',
    'cachedEntries', 'beginDirty', 'tabLeader',
  ],
  StyleLevel: ['styleName', 'level'],
  'TableOfContents.cachedEntries': ['title', 'level', 'page', 'href'],
  Document: ['styles', 'sections', 'title', 'subject', 'creator', 'keywords', 'description', 'lastModifiedBy'],
  styles: ['default', 'paragraphStyles', 'characterStyles'],
  'styles.default': ['document', 'title', 'heading1', 'heading2', 'heading3', 'heading4', 'heading5', 'heading6',
    'strong', 'listParagraph', 'caption', 'bibliography', 'hyperlink', 'footnoteReference', 'footnoteText',
    'footnoteTextChar', 'endnoteReference', 'endnoteText', 'endnoteTextChar', 'lineNumber'],
  'styles.default.document': ['run', 'paragraph'],
  section: ['properties', 'children'],
  'section.properties': ['page', 'type', 'titlePage'],
  'section.properties.page': ['size', 'margin'],
  'section.properties.page.size': ['width', 'height', 'orientation'],
  'section.properties.page.margin': margin,
  Paragraph: ['text', 'children', 'heading', 'style', 'alignment', 'spacing', 'indent', 'keepNext', 'keepLines', 'pageBreakBefore'],
  'Paragraph.spacing': ['before', 'after', 'line', 'lineRule'],
  'Paragraph.indent': ['left', 'right', 'firstLine', 'hanging'],
  TextRun: ['text', 'children', 'break', 'bold', 'italics', 'underline', 'strike', 'color', 'size', 'font', 'highlight'],
  'TextRun.underline': ['type'],
  'TextRun.font': ['ascii', 'hAnsi', 'eastAsia', 'cs'],
  Tab: [],
  PageBreak: [],
};

const character = ['name', 'basedOn', 'next', 'link', 'quickFormat', 'run'];
CONTRACTS['styles.default.character'] = character;
CONTRACTS['styles.default.paragraph'] = [...character, 'paragraph'];
CONTRACTS['styles.characterStyles'] = ['id', ...character];
CONTRACTS['styles.paragraphStyles'] = ['id', ...character, 'paragraph'];
CONTRACTS['styles.run'] = CONTRACTS.TextRun.filter(k => !['text', 'children', 'break'].includes(k));
CONTRACTS['styles.paragraph'] = CONTRACTS.Paragraph.filter(k => !['text', 'children', 'style', 'heading'].includes(k));
for (const k of ['font', 'underline']) CONTRACTS['styles.run.' + k] = CONTRACTS['TextRun.' + k];
for (const k of ['spacing', 'indent']) CONTRACTS['styles.paragraph.' + k] = CONTRACTS['Paragraph.' + k];

// Every member of upstream's enum constants (src/file/...), exported as upstream does so that
// `AlignmentType.START` is the string upstream writes and not `undefined` (M1).
export const ENUMS = Object.fromEntries(Object.entries({
  // src/file/paragraph/formatting/tab-stop.ts:66-77
  LeaderType: { DOT: 'dot', HYPHEN: 'hyphen', MIDDLE_DOT: 'middleDot', NONE: 'none', UNDERSCORE: 'underscore' },
  HeadingLevel: { HEADING_1: 'Heading1', HEADING_2: 'Heading2', HEADING_3: 'Heading3', HEADING_4: 'Heading4', HEADING_5: 'Heading5', HEADING_6: 'Heading6', TITLE: 'Title' },
  // paragraph/formatting/alignment.ts:45-70
  AlignmentType: {
    START: 'start', CENTER: 'center', END: 'end', BOTH: 'both', MEDIUM_KASHIDA: 'mediumKashida', DISTRIBUTE: 'distribute',
    NUM_TAB: 'numTab', HIGH_KASHIDA: 'highKashida', LOW_KASHIDA: 'lowKashida', THAI_DISTRIBUTE: 'thaiDistribute',
    LEFT: 'left', RIGHT: 'right', JUSTIFIED: 'both',
  },
  LineRuleType: { AT_LEAST: 'atLeast', EXACTLY: 'exactly', EXACT: 'exact', AUTO: 'auto' },
  UnderlineType: {
    SINGLE: 'single', WORDS: 'words', DOUBLE: 'double', THICK: 'thick', DOTTED: 'dotted', DOTTEDHEAVY: 'dottedHeavy',
    DASH: 'dash', DASHEDHEAVY: 'dashedHeavy', DASHLONG: 'dashLong', DASHLONGHEAVY: 'dashLongHeavy', DOTDASH: 'dotDash',
    DASHDOTHEAVY: 'dashDotHeavy', DOTDOTDASH: 'dotDotDash', DASHDOTDOTHEAVY: 'dashDotDotHeavy', WAVE: 'wave',
    WAVYHEAVY: 'wavyHeavy', WAVYDOUBLE: 'wavyDouble', NONE: 'none',
  },
  HighlightColor: {
    BLACK: 'black', BLUE: 'blue', CYAN: 'cyan', DARK_BLUE: 'darkBlue', DARK_CYAN: 'darkCyan', DARK_GRAY: 'darkGray',
    DARK_GREEN: 'darkGreen', DARK_MAGENTA: 'darkMagenta', DARK_RED: 'darkRed', DARK_YELLOW: 'darkYellow', GREEN: 'green',
    LIGHT_GRAY: 'lightGray', MAGENTA: 'magenta', NONE: 'none', RED: 'red', WHITE: 'white', YELLOW: 'yellow',
  },
  PageOrientation: { PORTRAIT: 'portrait', LANDSCAPE: 'landscape' },
  SectionType: { NEXT_PAGE: 'nextPage', NEXT_COLUMN: 'nextColumn', CONTINUOUS: 'continuous', EVEN_PAGE: 'evenPage', ODD_PAGE: 'oddPage' },
}).map(([k, v]) => [k, Object.freeze(v)])); // n1: a changed enum object must not widen `enumValue`

// Values that exist upstream but have no plan field: refused as UNSUPPORTED_OPTION, never dropped (M1).
// `exactly` is also not a value the schema allows (spacing.ts:23-30).
export const NOT_IN_PLAN = {
  AlignmentType: ['start', 'end', 'mediumKashida', 'numTab', 'highKashida', 'lowKashida', 'thaiDistribute'],
  LineRuleType: ['exactly'],
  SectionType: ['nextColumn'],
};

// Check an option object against a contract: plain object, and only listed keys.
export function options(api, input, contract = api, prefix = '') {
  check(input && typeof input === 'object' && !Array.isArray(input), api, prefix.replace(/\.$/, '') || 'options', input);
  const proto = Object.getPrototypeOf(input);
  check(proto === Object.prototype || proto === null, api, prefix.replace(/\.$/, '') || 'options', input);
  const allowed = CONTRACTS[contract];
  const result = Object.create(null);
  for (const key of Reflect.ownKeys(input)) {
    if (!allowed.includes(key)) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, prefix + String(key), input[key]);
    if (input[key] !== undefined) result[key] = input[key];
  }
  return result;
}

// An enum value outside the plan's subset is a contract gap, not a malformed value.
export function enumValue(name, value, api, option) {
  const values = Object.values(ENUMS[name]).filter(v => !NOT_IN_PLAN[name]?.includes(v));
  check(typeof value === 'string', api, option, value);
  if (!values.includes(value)) throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, option, value);
  return value;
}

// Packer methods take only the document; upstream's prettify and overrides arguments are refused (packer.ts:94-190).
export const PACKER_REFUSED_ARGS = ['prettify', 'overrides'];
