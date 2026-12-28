const frame = ['x', 'y', 'w', 'h', 'objectName', 'fill', 'line', 'rectRadius', 'rotate', 'flipH', 'flipV', 'shadow'];
const style = ['fontSize', 'fontFace', 'bold', 'italic', 'underline', 'color', 'transparency', 'align'];

export const contracts = {
  'pres.defineLayout': ['name', 'width', 'height'],
  'pres.addSlide': [],
  'pres.write': ['outputType'],
  'slide.addShape': frame,
  'slide.addText': [...frame, ...style, 'valign', 'margin', 'shape', 'fit', 'wrap'],
  run: ['text', 'options'],
  runOptions: [...style, 'breakLine'],
  underline: ['style'],
  fill: ['color', 'transparency'],
  line: ['color', 'width', 'dashType', 'beginArrowType', 'endArrowType'],
  shadow: ['type', 'blur', 'offset', 'angle', 'opacity', 'color'],
};
