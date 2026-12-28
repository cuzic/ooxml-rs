const frame = ['x', 'y', 'w', 'h', 'objectName', 'fill', 'line'];
const style = ['fontSize', 'fontFace', 'bold', 'italic', 'underline', 'color', 'transparency', 'align'];

export const contracts = {
  'pres.defineLayout': ['name', 'width', 'height'],
  'pres.addSlide': [],
  'pres.write': ['outputType'],
  'slide.addShape': frame,
  'slide.addText': [...frame, ...style, 'valign', 'margin', 'shape', 'fit', 'wrap'],
  'slide.addTable': ['x', 'y', 'colW'],
  tableCell: ['text', 'options'],
  tableCellOptions: ['color', 'margin', 'align', 'border'],
  tableBorder: ['pt', 'color'],
  run: ['text', 'options'],
  runOptions: [...style, 'breakLine'],
  underline: ['style'],
  fill: ['color', 'transparency'],
  line: ['color', 'width'],
};
