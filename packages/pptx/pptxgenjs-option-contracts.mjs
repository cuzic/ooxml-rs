const frame = ['x', 'y', 'w', 'h', 'objectName', 'fill', 'line'];
const style = ['fontSize', 'fontFace', 'bold', 'italic', 'underline', 'color', 'transparency', 'align'];

export const contracts = {
  'pres.defineLayout': ['name', 'width', 'height'],
  'pres.addSlide': [],
  'pres.write': ['outputType'],
  'slide.background': ['color', 'transparency'],
  'slide.slideNumber': ['x', 'y', 'w', 'h', 'align', 'bold', 'color', 'fontFace', 'fontSize', 'margin', 'valign'],
  'slide.addShape': frame,
  'slide.addText': [...frame, ...style, 'valign', 'margin', 'shape', 'fit', 'wrap'],
  run: ['text', 'options'],
  runOptions: [...style, 'breakLine'],
  underline: ['style'],
  fill: ['color', 'transparency'],
  line: ['color', 'width'],
};
