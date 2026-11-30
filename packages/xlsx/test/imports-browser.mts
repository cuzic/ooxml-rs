import ExcelJS, { Workbook, ValueType } from '@ooxml-rs/xlsx/exceljs';

const workbook: Workbook = new ExcelJS.Workbook();
const numberType: typeof ValueType.Number = ExcelJS.ValueType.Number;
// @ts-expect-error The browser entry does not export Node streaming APIs.
ExcelJS.stream;
// @ts-expect-error The browser entry does not export the Node model container.
ExcelJS.ModelContainer;
