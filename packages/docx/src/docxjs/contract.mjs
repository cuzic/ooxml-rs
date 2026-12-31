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
  'Document.numbering': ['config'],
  'numbering.config[]': ['reference', 'levels'],
  'numbering.config[].levels[]': ['level', 'format', 'text', 'alignment', 'start', 'style'],
  'numbering.config[].levels[].style': ['paragraph', 'run'],
  'numbering.config[].levels[].style.paragraph': ['alignment', 'spacing', 'indent', 'keepNext', 'keepLines', 'pageBreakBefore'],
  'numbering.config[].levels[].style.run': ['bold', 'italics', 'underline', 'strike', 'color', 'size', 'font', 'highlight'],
  'Paragraph.numbering': ['reference', 'level', 'instance', 'restart', 'custom'],
  'Paragraph.bullet': ['level'],
  Document: ['numbering', 'sections', 'title', 'subject', 'creator', 'keywords', 'description', 'lastModifiedBy'],
  section: ['properties', 'children'],
  'section.properties': ['page', 'type', 'titlePage'],
  'section.properties.page': ['size', 'margin'],
  'section.properties.page.size': ['width', 'height', 'orientation'],
  'section.properties.page.margin': margin,
  Paragraph: ['numbering', 'bullet', 'text', 'children', 'heading', 'style', 'alignment', 'spacing', 'indent', 'keepNext', 'keepLines', 'pageBreakBefore'],
  'Paragraph.spacing': ['before', 'after', 'line', 'lineRule'],
  'numbering.config[].levels[].style.paragraph.spacing': ['before', 'after', 'line', 'lineRule'],
  'Paragraph.indent': ['left', 'right', 'firstLine', 'hanging'],
  'numbering.config[].levels[].style.paragraph.indent': ['left', 'right', 'firstLine', 'hanging'],
  TextRun: ['text', 'children', 'break', 'bold', 'italics', 'underline', 'strike', 'color', 'size', 'font', 'highlight'],
  'TextRun.underline': ['type'],
  'numbering.config[].levels[].style.run.underline': ['type'],
  'TextRun.font': ['ascii', 'hAnsi', 'eastAsia', 'cs'],
  'numbering.config[].levels[].style.run.font': ['ascii', 'hAnsi', 'eastAsia', 'cs'],
  Tab: [],
  PageBreak: [],
};

// Every member of upstream's enum constants (src/file/...), exported as upstream does so that
// `AlignmentType.START` is the string upstream writes and not `undefined` (M1).
export const ENUMS = Object.fromEntries(Object.entries({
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
  PageOrientation: { PORTRAIT: 'portrait', LANDSCAPE: 'landscape' },
  SectionType: { NEXT_PAGE: 'nextPage', NEXT_COLUMN: 'nextColumn', CONTINUOUS: 'continuous', EVEN_PAGE: 'evenPage', ODD_PAGE: 'oddPage' },
}).map(([k, v]) => [k, Object.freeze(v)])); // n1: a changed enum object must not widen `enumValue`

// Values that exist upstream but have no plan field: refused as UNSUPPORTED_OPTION, never dropped (M1).
// `exactly` is also not a value the schema allows (spacing.ts:23-30).
export const NOT_IN_PLAN = {
  LevelFormat: ['custom'],
  AlignmentType: ['start', 'end', 'mediumKashida', 'numTab', 'highKashida', 'lowKashida', 'thaiDistribute'],
  LineRuleType: ['exactly'],
  SectionType: ['nextColumn'],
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
