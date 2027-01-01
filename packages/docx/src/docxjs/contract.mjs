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

// IBorderOptions (border/border.ts:12-25) and IShadingAttributesProperties (shading/shading.ts:5-9), shared by the run and the paragraph.
const borderLine = ['style', 'color', 'size', 'space'];
const shading = ['fill', 'color', 'type'];
const margin = ['top', 'right', 'bottom', 'left', 'header', 'footer', 'gutter'];

// Keys are the option objects a class reads; a value is the list of option keys it accepts.
export const CONTRACTS = {
  Table: ['rows', 'width', 'columnWidths', 'layout', 'alignment', 'indent', 'margins', 'borders'],
  TableRow: ['children', 'height', 'tableHeader', 'cantSplit'],
  TableCell: ['children', 'width', 'columnSpan', 'rowSpan', 'shading', 'verticalAlign', 'margins', 'borders'],
  'Table.width': ['type', 'size'],
  'Table.margins': ['marginUnitType', 'top', 'bottom', 'left', 'right'],
  'Table.borders': ['top', 'bottom', 'left', 'right', 'insideHorizontal', 'insideVertical'],
  'TableCell.borders': ['top', 'bottom', 'left', 'right', 'diagonalDown', 'diagonalUp'],
  'Table.border': ['style', 'color', 'size', 'space'],
  'TableRow.height': ['value', 'rule'],
  'TableCell.shading': ['type', 'color', 'fill'],
  'Document.features': ['updateFields'],
  'Document.footnotes': ['children'],
  'Document.endnotes': ['children'],
  TableOfContents: [
    'captionLabel', 'entriesFromBookmark', 'captionLabelIncludingNumbers', 'sequenceAndPageNumbersSeparator',
    'tcFieldIdentifier', 'hyperlink', 'tcFieldLevelRange', 'pageNumbersEntryLevelsRange', 'headingStyleRange',
    'entryAndPageNumberSeparator', 'seqFieldIdentifierForPrefix', 'stylesWithLevels', 'useAppliedParagraphOutlineLevel',
    'preserveTabInEntries', 'preserveNewLineInEntries', 'hideTabAndPageNumbersInWebView',
    'cachedEntries', 'beginDirty', 'tabLeader',
  ],
  StyleLevel: ['styleName', 'level'],
  'TableOfContents.cachedEntries': ['title', 'level', 'page', 'href'],
  'Document.numbering': ['config'],
  'numbering.config[]': ['reference', 'levels'],
  'numbering.config[].levels[]': ['level', 'format', 'text', 'alignment', 'start', 'style'],
  'numbering.config[].levels[].style': ['paragraph', 'run'],
  'numbering.config[].levels[].style.paragraph': ['alignment', 'spacing', 'indent', 'keepNext', 'keepLines', 'pageBreakBefore'],
  'numbering.config[].levels[].style.run': ['bold', 'italics', 'underline', 'strike', 'color', 'size', 'font', 'highlight'],
  'Paragraph.numbering': ['reference', 'level', 'instance', 'restart', 'custom'],
  'Paragraph.bullet': ['level'],
  Document: ['numbering', 'styles', 'sections', 'footnotes', 'endnotes', 'features', 'evenAndOddHeaderAndFooters', 'title', 'subject', 'creator', 'keywords', 'description', 'lastModifiedBy'],
  styles: ['default', 'paragraphStyles', 'characterStyles'],
  // ADR-0038 §4: the options `Document.load` takes; any other is refused (UNSUPPORTED_OPTION).
  'Document.load': ['sections', 'styles', 'numbering', 'footnotes', 'endnotes', 'features', 'title', 'subject', 'creator', 'keywords', 'description', 'lastModifiedBy'],
  'Document.load.styles': ['paragraphStyles', 'characterStyles'],
  'styles.default': ['document', 'title', 'heading1', 'heading2', 'heading3', 'heading4', 'heading5', 'heading6',
    'strong', 'listParagraph', 'caption', 'bibliography', 'hyperlink', 'footnoteReference', 'footnoteText',
    'footnoteTextChar', 'endnoteReference', 'endnoteText', 'endnoteTextChar', 'lineNumber'],
  'styles.default.document': ['run', 'paragraph'],
  section: ['properties', 'children', 'headers', 'footers'],
  'section.headers': ['default', 'first', 'even'],
  'section.footers': ['default', 'first', 'even'],
  Header: ['children'],
  Footer: ['children'],
  Column: ['width', 'space'],
  'section.properties.column': ['count', 'space', 'separate', 'equalWidth', 'children'],
  'section.properties.page.pageNumbers': ['start', 'formatType'],
  'section.properties': ['page', 'type', 'titlePage', 'column'],
  'section.properties.page': ['size', 'margin', 'pageNumbers'],
  'section.properties.page.size': ['width', 'height', 'orientation'],
  'section.properties.page.margin': margin,
  Paragraph: [
    'numbering', 'bullet', 'text', 'children', 'heading', 'style', 'alignment', 'spacing', 'indent', 'keepNext', 'keepLines', 'pageBreakBefore',
    'border', 'shading', 'tabStops', 'leftTabStop', 'rightTabStop', 'outlineLevel', 'widowControl', 'bidirectional', 'thematicBreak',
  ],
  'Paragraph.border': ['top', 'bottom', 'left', 'right', 'between'],
  'Paragraph.tabStops': ['type', 'position', 'leader'],
  'Paragraph.spacing': ['before', 'after', 'line', 'lineRule'],
  'Paragraph.indent': ['left', 'right', 'firstLine', 'hanging'],
  'numbering.config[].levels[].style.paragraph.spacing': ['before', 'after', 'line', 'lineRule'],
  'numbering.config[].levels[].style.paragraph.indent': ['left', 'right', 'firstLine', 'hanging'],
  TextRun: [
    'text', 'children', 'break', 'bold', 'italics', 'underline', 'strike', 'color', 'size', 'font', 'highlight',
    'allCaps', 'smallCaps', 'doubleStrike', 'characterSpacing', 'kern', 'language', 'border', 'shading',
    'superScript', 'subScript', 'sizeComplexScript',
  ],
  'TextRun.border': borderLine,
  'TextRun.shading': shading,
  'Paragraph.shading': shading,
  ...Object.fromEntries(['top', 'bottom', 'left', 'right', 'between'].map(side => ['Paragraph.border.' + side, borderLine])),
  'TextRun.language': ['value', 'eastAsia', 'bidirectional'],
  'TextRun.underline': ['type'],
  'numbering.config[].levels[].style.run.underline': ['type'],
  'TextRun.font': ['ascii', 'hAnsi', 'eastAsia', 'cs'],
  'numbering.config[].levels[].style.run.font': ['ascii', 'hAnsi', 'eastAsia', 'cs'],
  ImageRun: ['type', 'data', 'transformation', 'altText'],
  'ImageRun.transformation': ['width', 'height', 'rotation', 'flip'],
  'ImageRun.transformation.flip': ['horizontal', 'vertical'],
  'ImageRun.altText': ['name', 'description', 'title'],
  Tab: [],
  PageBreak: [],
  FootnoteReferenceRun: [],
  EndnoteReferenceRun: [],
  // links/hyperlink.ts:33-61 (`tooltip` has no ooxml-docx API: refused)
  ExternalHyperlink: ['children', 'link'],
  InternalHyperlink: ['children', 'anchor'],
  Bookmark: ['id', 'children'],
  // links/pageref.ts:22-37 (`useRelativePosition`, the \\p switch, has no ooxml-docx API: refused)
  PageReference: ['hyperlink'],
};

const character = ['name', 'basedOn', 'next', 'link', 'quickFormat', 'run'];
CONTRACTS['styles.default.character'] = character;
CONTRACTS['styles.default.paragraph'] = [...character, 'paragraph'];
CONTRACTS['styles.characterStyles'] = ['id', ...character];
CONTRACTS['styles.paragraphStyles'] = ['id', ...character, 'paragraph'];
CONTRACTS['styles.run'] = CONTRACTS.TextRun.filter(k => !['text', 'children', 'break'].includes(k));
CONTRACTS['styles.paragraph'] = CONTRACTS.Paragraph.filter(k => !['text', 'children', 'style', 'heading', 'numbering', 'bullet'].includes(k));
for (const k of ['font', 'underline']) CONTRACTS['styles.run.' + k] = CONTRACTS['TextRun.' + k];
for (const k of ['spacing', 'indent']) CONTRACTS['styles.paragraph.' + k] = CONTRACTS['Paragraph.' + k];

// Every member of upstream's enum constants (src/file/...), exported as upstream does so that
// `AlignmentType.START` is the string upstream writes and not `undefined` (M1).
export const ENUMS = Object.fromEntries(Object.entries({
  // src/file/table/table-width.ts:30-39, table-properties/table-layout.ts:20-40,
  // table-row/table-row-height.ts:32-38, src/file/vertical-align/vertical-align.ts:32-56
  WidthType: { AUTO: 'auto', DXA: 'dxa', NIL: 'nil', PERCENTAGE: 'pct' },
  TableLayoutType: { AUTOFIT: 'autofit', FIXED: 'fixed' },
  HeightRule: { AUTO: 'auto', ATLEAST: 'atLeast', EXACT: 'exact' },
  VerticalAlignTable: { TOP: 'top', CENTER: 'center', BOTTOM: 'bottom' },
  VerticalAlign: { TOP: 'top', CENTER: 'center', BOTTOM: 'bottom', BOTH: 'both' },
  // src/file/paragraph/formatting/tab-stop.ts:66-77
  LeaderType: { DOT: 'dot', HYPHEN: 'hyphen', MIDDLE_DOT: 'middleDot', NONE: 'none', UNDERSCORE: 'underscore' },
  // src/file/numbering/level.ts:41-168
  LevelFormat: {
    DECIMAL: 'decimal',
    UPPER_ROMAN: 'upperRoman',
    LOWER_ROMAN: 'lowerRoman',
    UPPER_LETTER: 'upperLetter',
    LOWER_LETTER: 'lowerLetter',
    ORDINAL: 'ordinal',
    CARDINAL_TEXT: 'cardinalText',
    ORDINAL_TEXT: 'ordinalText',
    HEX: 'hex',
    CHICAGO: 'chicago',
    IDEOGRAPH__DIGITAL: 'ideographDigital',
    JAPANESE_COUNTING: 'japaneseCounting',
    AIUEO: 'aiueo',
    IROHA: 'iroha',
    DECIMAL_FULL_WIDTH: 'decimalFullWidth',
    DECIMAL_HALF_WIDTH: 'decimalHalfWidth',
    JAPANESE_LEGAL: 'japaneseLegal',
    JAPANESE_DIGITAL_TEN_THOUSAND: 'japaneseDigitalTenThousand',
    DECIMAL_ENCLOSED_CIRCLE: 'decimalEnclosedCircle',
    DECIMAL_FULL_WIDTH2: 'decimalFullWidth2',
    AIUEO_FULL_WIDTH: 'aiueoFullWidth',
    IROHA_FULL_WIDTH: 'irohaFullWidth',
    DECIMAL_ZERO: 'decimalZero',
    BULLET: 'bullet',
    GANADA: 'ganada',
    CHOSUNG: 'chosung',
    DECIMAL_ENCLOSED_FULLSTOP: 'decimalEnclosedFullstop',
    DECIMAL_ENCLOSED_PARENTHESES: 'decimalEnclosedParen',
    DECIMAL_ENCLOSED_CIRCLE_CHINESE: 'decimalEnclosedCircleChinese',
    IDEOGRAPH_ENCLOSED_CIRCLE: 'ideographEnclosedCircle',
    IDEOGRAPH_TRADITIONAL: 'ideographTraditional',
    IDEOGRAPH_ZODIAC: 'ideographZodiac',
    IDEOGRAPH_ZODIAC_TRADITIONAL: 'ideographZodiacTraditional',
    TAIWANESE_COUNTING: 'taiwaneseCounting',
    IDEOGRAPH_LEGAL_TRADITIONAL: 'ideographLegalTraditional',
    TAIWANESE_COUNTING_THOUSAND: 'taiwaneseCountingThousand',
    TAIWANESE_DIGITAL: 'taiwaneseDigital',
    CHINESE_COUNTING: 'chineseCounting',
    CHINESE_LEGAL_SIMPLIFIED: 'chineseLegalSimplified',
    CHINESE_COUNTING_THOUSAND: 'chineseCountingThousand',
    KOREAN_DIGITAL: 'koreanDigital',
    KOREAN_COUNTING: 'koreanCounting',
    KOREAN_LEGAL: 'koreanLegal',
    KOREAN_DIGITAL2: 'koreanDigital2',
    VIETNAMESE_COUNTING: 'vietnameseCounting',
    RUSSIAN_LOWER: 'russianLower',
    RUSSIAN_UPPER: 'russianUpper',
    NONE: 'none',
    NUMBER_IN_DASH: 'numberInDash',
    HEBREW1: 'hebrew1',
    HEBREW2: 'hebrew2',
    ARABIC_ALPHA: 'arabicAlpha',
    ARABIC_ABJAD: 'arabicAbjad',
    HINDI_VOWELS: 'hindiVowels',
    HINDI_CONSONANTS: 'hindiConsonants',
    HINDI_NUMBERS: 'hindiNumbers',
    HINDI_COUNTING: 'hindiCounting',
    THAI_LETTERS: 'thaiLetters',
    THAI_NUMBERS: 'thaiNumbers',
    THAI_COUNTING: 'thaiCounting',
    BAHT_TEXT: 'bahtText',
    DOLLAR_TEXT: 'dollarText',
    CUSTOM: 'custom',
  },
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
  // border/border.ts:BorderStyle
  BorderStyle: {
    SINGLE: 'single', DASH_DOT_STROKED: 'dashDotStroked', DASHED: 'dashed', DASH_SMALL_GAP: 'dashSmallGap', DOT_DASH: 'dotDash',
    DOT_DOT_DASH: 'dotDotDash', DOTTED: 'dotted', DOUBLE: 'double', DOUBLE_WAVE: 'doubleWave', INSET: 'inset', NIL: 'nil', NONE: 'none',
    OUTSET: 'outset', THICK: 'thick', THICK_THIN_LARGE_GAP: 'thickThinLargeGap', THICK_THIN_MEDIUM_GAP: 'thickThinMediumGap',
    THICK_THIN_SMALL_GAP: 'thickThinSmallGap', THIN_THICK_LARGE_GAP: 'thinThickLargeGap', THIN_THICK_MEDIUM_GAP: 'thinThickMediumGap',
    THIN_THICK_SMALL_GAP: 'thinThickSmallGap', THIN_THICK_THIN_LARGE_GAP: 'thinThickThinLargeGap',
    THIN_THICK_THIN_MEDIUM_GAP: 'thinThickThinMediumGap', THIN_THICK_THIN_SMALL_GAP: 'thinThickThinSmallGap',
    THREE_D_EMBOSS: 'threeDEmboss', THREE_D_ENGRAVE: 'threeDEngrave', TRIPLE: 'triple', WAVE: 'wave',
  },
  // shading/shading.ts:ShadingType
  ShadingType: {
    CLEAR: 'clear', DIAGONAL_CROSS: 'diagCross', DIAGONAL_STRIPE: 'diagStripe', HORIZONTAL_CROSS: 'horzCross',
    HORIZONTAL_STRIPE: 'horzStripe', NIL: 'nil', PERCENT_5: 'pct5', PERCENT_10: 'pct10', PERCENT_12: 'pct12', PERCENT_15: 'pct15',
    PERCENT_20: 'pct20', PERCENT_25: 'pct25', PERCENT_30: 'pct30', PERCENT_35: 'pct35', PERCENT_37: 'pct37', PERCENT_40: 'pct40',
    PERCENT_45: 'pct45', PERCENT_50: 'pct50', PERCENT_55: 'pct55', PERCENT_60: 'pct60', PERCENT_62: 'pct62', PERCENT_65: 'pct65',
    PERCENT_70: 'pct70', PERCENT_75: 'pct75', PERCENT_80: 'pct80', PERCENT_85: 'pct85', PERCENT_87: 'pct87', PERCENT_90: 'pct90',
    PERCENT_95: 'pct95', REVERSE_DIAGONAL_STRIPE: 'reverseDiagStripe', SOLID: 'solid', THIN_DIAGONAL_CROSS: 'thinDiagCross',
    THIN_DIAGONAL_STRIPE: 'thinDiagStripe', THIN_HORIZONTAL_CROSS: 'thinHorzCross',
    THIN_REVERSE_DIAGONAL_STRIPE: 'thinReverseDiagStripe', THIN_VERTICAL_STRIPE: 'thinVertStripe', VERTICAL_STRIPE: 'vertStripe',
  },
  // paragraph/formatting/tab-stop.ts:TabStopType, LeaderType
  TabStopType: {
    LEFT: 'left', RIGHT: 'right', CENTER: 'center', BAR: 'bar', CLEAR: 'clear', DECIMAL: 'decimal', END: 'end', NUM: 'num', START: 'start',
  },
  LeaderType: { DOT: 'dot', HYPHEN: 'hyphen', MIDDLE_DOT: 'middleDot', NONE: 'none', UNDERSCORE: 'underscore' },
  PageOrientation: { PORTRAIT: 'portrait', LANDSCAPE: 'landscape' },
  // src/file/paragraph/run/run.ts:129-138
  PageNumber: { CURRENT: 'CURRENT', TOTAL_PAGES: 'TOTAL_PAGES', TOTAL_PAGES_IN_SECTION: 'TOTAL_PAGES_IN_SECTION', CURRENT_SECTION: 'SECTION' },
  // src/file/shared/number-format.ts:46-177; the same values as LevelFormat, the one mapping (pageNumbers.formatType goes through it)
  NumberFormat: {
    DECIMAL: 'decimal',
    UPPER_ROMAN: 'upperRoman',
    LOWER_ROMAN: 'lowerRoman',
    UPPER_LETTER: 'upperLetter',
    LOWER_LETTER: 'lowerLetter',
    ORDINAL: 'ordinal',
    CARDINAL_TEXT: 'cardinalText',
    ORDINAL_TEXT: 'ordinalText',
    HEX: 'hex',
    CHICAGO: 'chicago',
    IDEOGRAPH_DIGITAL: 'ideographDigital',
    JAPANESE_COUNTING: 'japaneseCounting',
    AIUEO: 'aiueo',
    IROHA: 'iroha',
    DECIMAL_FULL_WIDTH: 'decimalFullWidth',
    DECIMAL_HALF_WIDTH: 'decimalHalfWidth',
    JAPANESE_LEGAL: 'japaneseLegal',
    JAPANESE_DIGITAL_TEN_THOUSAND: 'japaneseDigitalTenThousand',
    DECIMAL_ENCLOSED_CIRCLE: 'decimalEnclosedCircle',
    DECIMAL_FULL_WIDTH_2: 'decimalFullWidth2',
    AIUEO_FULL_WIDTH: 'aiueoFullWidth',
    IROHA_FULL_WIDTH: 'irohaFullWidth',
    DECIMAL_ZERO: 'decimalZero',
    BULLET: 'bullet',
    GANADA: 'ganada',
    CHOSUNG: 'chosung',
    DECIMAL_ENCLOSED_FULL_STOP: 'decimalEnclosedFullstop',
    DECIMAL_ENCLOSED_PAREN: 'decimalEnclosedParen',
    DECIMAL_ENCLOSED_CIRCLE_CHINESE: 'decimalEnclosedCircleChinese',
    IDEOGRAPH_ENCLOSED_CIRCLE: 'ideographEnclosedCircle',
    IDEOGRAPH_TRADITIONAL: 'ideographTraditional',
    IDEOGRAPH_ZODIAC: 'ideographZodiac',
    IDEOGRAPH_ZODIAC_TRADITIONAL: 'ideographZodiacTraditional',
    TAIWANESE_COUNTING: 'taiwaneseCounting',
    IDEOGRAPH_LEGAL_TRADITIONAL: 'ideographLegalTraditional',
    TAIWANESE_COUNTING_THOUSAND: 'taiwaneseCountingThousand',
    TAIWANESE_DIGITAL: 'taiwaneseDigital',
    CHINESE_COUNTING: 'chineseCounting',
    CHINESE_LEGAL_SIMPLIFIED: 'chineseLegalSimplified',
    CHINESE_COUNTING_TEN_THOUSAND: 'chineseCountingThousand',
    KOREAN_DIGITAL: 'koreanDigital',
    KOREAN_COUNTING: 'koreanCounting',
    KOREAN_LEGAL: 'koreanLegal',
    KOREAN_DIGITAL_2: 'koreanDigital2',
    VIETNAMESE_COUNTING: 'vietnameseCounting',
    RUSSIAN_LOWER: 'russianLower',
    RUSSIAN_UPPER: 'russianUpper',
    NONE: 'none',
    NUMBER_IN_DASH: 'numberInDash',
    HEBREW_1: 'hebrew1',
    HEBREW_2: 'hebrew2',
    ARABIC_ALPHA: 'arabicAlpha',
    ARABIC_ABJAD: 'arabicAbjad',
    HINDI_VOWELS: 'hindiVowels',
    HINDI_CONSONANTS: 'hindiConsonants',
    HINDI_NUMBERS: 'hindiNumbers',
    HINDI_COUNTING: 'hindiCounting',
    THAI_LETTERS: 'thaiLetters',
    THAI_NUMBERS: 'thaiNumbers',
    THAI_COUNTING: 'thaiCounting',
    BAHT_TEXT: 'bahtText',
    DOLLAR_TEXT: 'dollarText',
    CUSTOM: 'custom',
  },
  SectionType: { NEXT_PAGE: 'nextPage', NEXT_COLUMN: 'nextColumn', CONTINUOUS: 'continuous', EVEN_PAGE: 'evenPage', ODD_PAGE: 'oddPage' },
}).map(([k, v]) => [k, Object.freeze(v)])); // n1: a changed enum object must not widen `enumValue`

// Values that exist upstream but have no plan field: refused as UNSUPPORTED_OPTION, never dropped (M1).
// `exactly` is also not a value the schema allows (spacing.ts:23-30).
export const NOT_IN_PLAN = {
  LevelFormat: ['custom'],
  AlignmentType: ['start', 'end', 'mediumKashida', 'numTab', 'highKashida', 'lowKashida', 'thaiDistribute'],
  LineRuleType: ['exactly'],
  SectionType: ['nextColumn'],
  PageNumber: ['SECTION'],
};

// src/file/numbering/level.ts:220-232,441-442
export const levelAlignment = Object.freeze(Object.fromEntries(Object.values(ENUMS.AlignmentType).map(value =>
  [value, value === 'center' ? 'center' : ['end', 'right'].includes(value) ? 'right' : 'left'])));
export const ignoredLevelRunOptions = Object.freeze(['highlight']);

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
