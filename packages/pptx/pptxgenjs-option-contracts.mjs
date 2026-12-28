const frame = ['x', 'y', 'w', 'h', 'objectName', 'fill', 'line', 'hyperlink'];
const style = ['fontSize', 'fontFace', 'bold', 'italic', 'underline', 'color', 'transparency', 'align'];

export const contracts = {
  'pres.defineLayout': ['name', 'width', 'height'],
  'pres.addSlide': [],
  'pres.write': ['outputType'],
  'slide.addShape': frame,
  'slide.addText': [...frame, ...style, 'valign', 'margin', 'shape', 'fit', 'wrap'],
  run: ['text', 'options'],
  runOptions: [...style, 'breakLine', 'hyperlink'],
  hyperlink: ['url', 'slide', 'tooltip'],
  underline: ['style'],
  fill: ['color', 'transparency'],
  line: ['color', 'width'],
};
