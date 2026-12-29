const frame = ['x', 'y', 'w', 'h', 'objectName', 'fill', 'line'];
const style = ['fontSize', 'fontFace', 'bold', 'italic', 'underline', 'color', 'transparency', 'align'];
const paragraph = ['bullet', 'paraSpaceBefore', 'paraSpaceAfter', 'lineSpacing', 'lineSpacingMultiple', 'tabStops', 'indentLevel'];

export const contracts = {
  'pres.defineLayout': ['name', 'width', 'height'],
  'pres.addSection': ['title', 'order'],
  'pres.addSlide': ['sectionTitle'],
  // Extension options of a deck made by `load` (ADR-0037 §4).
  'pres.addSlide.loaded': ['sectionTitle', 'masterName', 'layoutPart'],
  'pres.write': ['outputType', 'compression'],
  'slide.addShape': frame,
  'slide.addText': [...frame, ...style, 'valign', 'margin', 'shape', 'fit', 'wrap', 'placeholder', ...paragraph],
  run: ['text', 'options'],
  runOptions: [...style, 'breakLine', ...paragraph],
  underline: ['style'],
  fill: ['color', 'transparency'],
  line: ['color', 'width'],
  bullet: ['type', 'style', 'startAt', 'code', 'characterCode', 'indent'],
  tabStop: ['position', 'alignment'],
};
