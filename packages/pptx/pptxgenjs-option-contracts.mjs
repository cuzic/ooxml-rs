const frame = ['x', 'y', 'w', 'h', 'objectName', 'fill', 'line', 'rectRadius', 'rotate', 'flipH', 'flipV', 'shadow'];
const style = ['fontSize', 'fontFace', 'bold', 'italic', 'underline', 'color', 'transparency', 'align'];
const paragraph = ['bullet', 'paraSpaceBefore', 'paraSpaceAfter', 'lineSpacing', 'lineSpacingMultiple', 'tabStops', 'indentLevel'];

export const contracts = {
  'pres.defineLayout': ['name', 'width', 'height'],
  'pres.addSlide': [],
  'pres.write': ['outputType', 'compression'],
  'slide.addShape': frame,
  'slide.addText': [...frame, ...style, 'valign', 'margin', 'shape', 'fit', 'wrap', ...paragraph],
  run: ['text', 'options'],
  runOptions: [...style, 'breakLine', ...paragraph],
  underline: ['style'],
  fill: ['color', 'transparency'],
  line: ['color', 'width', 'dashType', 'beginArrowType', 'endArrowType'],
  shadow: ['type', 'blur', 'offset', 'angle', 'opacity', 'color'],
  bullet: ['type', 'style', 'startAt', 'code', 'characterCode', 'indent'],
  tabStop: ['position', 'alignment'],
};
