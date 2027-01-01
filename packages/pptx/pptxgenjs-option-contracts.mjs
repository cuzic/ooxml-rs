const frame = ['x', 'y', 'w', 'h', 'objectName', 'fill', 'line', 'rectRadius', 'rotate', 'flipH', 'flipV', 'shadow', 'hyperlink'];
const style = ['fontSize', 'fontFace', 'bold', 'italic', 'underline', 'color', 'transparency', 'align', 'strike', 'highlight', 'charSpacing', 'subscript', 'superscript'];
const paragraph = ['bullet', 'paraSpaceBefore', 'paraSpaceAfter', 'lineSpacing', 'lineSpacingMultiple', 'tabStops', 'indentLevel'];

const tableStyle = ['fontSize', 'fontFace', 'bold', 'italic', 'underline', 'color', 'hyperlink'];
const cellStyle = [...tableStyle, 'margin', 'align', 'border', 'fill', 'valign'];

export const contracts = {
  'pres.defineLayout': ['name', 'width', 'height'],
  'pres.defineSlideMaster': ['title', 'objects', 'background', 'slideNumber', 'margin'],
  'pres.defineSlideMaster.object': ['image', 'line', 'rect', 'text', 'placeholder'],
  'pres.defineSlideMaster.text': ['text', 'options'],
  'pres.defineSlideMaster.placeholder': ['name', 'type', 'x', 'y', 'w', 'h', 'align', 'valign', 'margin', 'color', 'fontSize', 'fontFace'],
  'pres.addSlide.defined': ['masterName', 'sectionTitle'],
  'pres.addSection': ['title', 'order'],
  'pres.addSlide': ['sectionTitle'],
  // Extension options of a deck made by `load` (ADR-0037 §4).
  'pres.addSlide.loaded': ['sectionTitle', 'masterName', 'layoutPart'],
  'pres.write': ['outputType', 'compression'],
  // index.mjs checks the same keys (themeKeys); listed here for the compat table and the harness.
  'pres.theme': ['headFontFace', 'bodyFontFace'],
  'slide.background': ['color', 'transparency', 'data', 'path'],
  'slide.addImage': ['x', 'y', 'w', 'h', 'data', 'path', 'altText', 'objectName', 'rotate', 'flipH', 'flipV', 'transparency', 'shadow', 'hyperlink', 'sizing', 'rounding'],
  sizing: ['type', 'w', 'h', 'x', 'y'],
  'slide.slideNumber': ['x', 'y', 'w', 'h', 'align', 'bold', 'color', 'fontFace', 'fontSize', 'margin', 'valign'],
  'slide.addShape': frame,
  'slide.addTable': ['x', 'y', 'w', 'h', 'colW', 'rowH', 'autoPage', 'autoPageRepeatHeader', 'autoPageHeaderRows', 'autoPageLineWeight', 'autoPageCharWeight', 'autoPageSlideStartY', 'verbose', ...cellStyle],
  tableCell: ['text', 'options'],
  tableCellOptions: [...cellStyle, 'colspan', 'rowspan'],
  tableRun: [...tableStyle, 'breakLine', 'align', 'bullet'],
  tableFill: ['color', 'transparency', 'type'],
  tableBorder: ['pt', 'color', 'type'],
  'slide.addText': [...frame, ...style, 'valign', 'margin', 'shape', 'fit', 'wrap', 'placeholder', 'isTextBox', 'border', ...paragraph],
  textBorder: ['type', 'color', 'pt'],
  run: ['text', 'options'],
  runOptions: [...style, 'breakLine', 'softBreakBefore', ...paragraph, 'hyperlink'],
  hyperlink: ['url', 'slide', 'tooltip'],
  underline: ['style', 'color'],
  fill: ['color', 'transparency', 'type'],
  line: ['color', 'width', 'dashType', 'beginArrowType', 'endArrowType'],
  shadow: ['type', 'blur', 'offset', 'angle', 'opacity', 'color'],
  bullet: ['type', 'style', 'startAt', 'numberStartAt', 'code', 'characterCode', 'indent'],
  tabStop: ['position', 'alignment'],
};

// ADR-0037 § Milestones, read by the compatibility harness (§ Conformance
// "Score") to classify each demo slide from the APIs and option keys it used.
// An entry names an API, a whole contract or one `contract.key`; a contract
// key not covered here is M1, and anything outside `contracts` and this table
// is unsupported. `slide.addTable:*` entries are call shapes, not options.
const headingTable = { 'slide.addTable': ['x', 'y', 'colW'], tableCellOptions: ['color', 'margin', 'align', 'border'] };
export const milestones = {
  ...Object.fromEntries([
    'pres.author', 'pres.company', 'pres.revision', 'pres.subject', 'pres.title', 'pres.layout',
    'pres.rtlMode', 'pres.theme', 'pres.defineLayout', 'pres.addSection', 'pres.addSlide',
    'pres.write', 'pres.writeFile', 'pres.stream', 'pres.ShapeType', 'pres.shapes', 'pres.SchemeColor', 'pres.colors',
    'slide.background', 'slide.bkgd', 'slide.color', 'slide.hidden', 'slide.slideNumber', 'slide.addText', 'slide.addShape',
    'slide.addImage', 'slide.addNotes', 'slide.addTable',
  ].map(api => [api, 'M1'])),
  // The heading table (§ Milestones "Heading table"): one row of
  // `{ text: string, options }` cells; everything else in addTable is M2.
  ...Object.fromEntries(Object.entries(headingTable).flatMap(([api, m1]) =>
    contracts[api].filter(key => !m1.includes(key)).map(key => [api + '.' + key, 'M2']))),
  'slide.addTable:rows': 'M2', 'tableCell:string': 'M2', 'tableCell.text:runs': 'M2',
  'tableBorder.type': 'M2', tableFill: 'M2', tableRun: 'M2',
  'pres.defineSlideMaster': 'M2', 'pres.addSlide.defined': 'M2',
};
