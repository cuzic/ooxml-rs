const frame = ['x', 'y', 'w', 'h', 'objectName', 'fill', 'line', 'rectRadius', 'rotate', 'flipH', 'flipV', 'shadow', 'hyperlink'];
const style = ['fontSize', 'fontFace', 'bold', 'italic', 'underline', 'color', 'transparency', 'align'];
const paragraph = ['bullet', 'paraSpaceBefore', 'paraSpaceAfter', 'lineSpacing', 'lineSpacingMultiple', 'tabStops', 'indentLevel'];

const tableStyle = ['fontSize', 'fontFace', 'bold', 'italic', 'underline', 'color', 'hyperlink'];
const cellStyle = [...tableStyle, 'margin', 'align', 'border', 'fill', 'valign'];

export const contracts = {
  'pres.defineLayout': ['name', 'width', 'height'],
  'pres.defineSlideMaster': ['title', 'objects', 'background', 'slideNumber'],
  'pres.defineSlideMaster.object': ['image', 'line', 'rect', 'text', 'placeholder'],
  'pres.defineSlideMaster.text': ['text', 'options'],
  'pres.defineSlideMaster.placeholder': ['name', 'type', 'x', 'y', 'w', 'h'],
  'pres.addSlide.defined': ['masterName', 'sectionTitle'],
  'pres.addSection': ['title', 'order'],
  'pres.addSlide': ['sectionTitle'],
  // Extension options of a deck made by `load` (ADR-0037 §4).
  'pres.addSlide.loaded': ['sectionTitle', 'masterName', 'layoutPart'],
  'pres.write': ['outputType', 'compression'],
  'slide.background': ['color', 'transparency', 'data', 'path'],
  'slide.addImage': ['x', 'y', 'w', 'h', 'data', 'path', 'altText', 'objectName', 'rotate', 'flipH', 'flipV', 'transparency', 'shadow', 'hyperlink', 'sizing', 'rounding'],
  sizing: ['type', 'w', 'h', 'x', 'y'],
  'slide.slideNumber': ['x', 'y', 'w', 'h', 'align', 'bold', 'color', 'fontFace', 'fontSize', 'margin', 'valign'],
  'slide.addShape': frame,
  'slide.addTable': ['x', 'y', 'w', 'h', 'colW', 'rowH', 'autoPage', 'autoPageRepeatHeader', 'autoPageHeaderRows', 'autoPageLineWeight', 'autoPageCharWeight', 'autoPageSlideStartY', ...cellStyle],
  tableCell: ['text', 'options'],
  tableCellOptions: [...cellStyle, 'colspan', 'rowspan'],
  tableRun: [...tableStyle, 'breakLine', 'align', 'bullet'],
  tableFill: ['color', 'transparency'],
  tableBorder: ['pt', 'color', 'type'],
  'slide.addText': [...frame, ...style, 'valign', 'margin', 'shape', 'fit', 'wrap', 'placeholder', ...paragraph],
  run: ['text', 'options'],
  runOptions: [...style, 'breakLine', ...paragraph, 'hyperlink'],
  hyperlink: ['url', 'slide', 'tooltip'],
  underline: ['style'],
  fill: ['color', 'transparency'],
  line: ['color', 'width', 'dashType', 'beginArrowType', 'endArrowType'],
  shadow: ['type', 'blur', 'offset', 'angle', 'opacity', 'color'],
  bullet: ['type', 'style', 'startAt', 'code', 'characterCode', 'indent'],
  tabStop: ['position', 'alignment'],
};
