// ADR-0030 D1 readers of the chunked worksheet that `--example chunked_sheet` writes:
// SheetJS (npm `xlsx`) and ExcelJS, which inflate with their own code, not zlib.
//
//   NODE_PATH=<dir>/node_modules node chunked.cjs chunked-ROWS.xlsx ROWS
'use strict';
const fs = require('node:fs');
const assert = require('node:assert/strict');
const XLSX = require('xlsx');
const ExcelJS = require('exceljs');

const [file, countArg] = process.argv.slice(2);
const count = Number(countArg);
// cell (row, col), 1-based row and 0-based column; the example set B2 to 0.5
const expected = (row, col) => (row === 2 && col === 1 ? 0.5 : row * 10 + col);

function checkRow(reader, row, values) {
  for (let col = 0; col < 10; col++) {
    assert.equal(values[col], expected(row, col), `${reader}: row ${row}, column ${col}`);
  }
}

(async () => {
  const sheet = XLSX.read(fs.readFileSync(file)).Sheets.Sheet1;
  const rows = XLSX.utils.sheet_to_json(sheet, { header: 1, raw: true });
  assert.equal(rows.length, count, 'SheetJS row count');
  rows.forEach((values, i) => checkRow('SheetJS', i + 1, values));
  console.log(`SheetJS: ${rows.length} rows match`);

  const book = new ExcelJS.Workbook();
  await book.xlsx.readFile(file);
  let n = 0;
  book.getWorksheet('Sheet1').eachRow((row, number) => {
    n += 1;
    assert.equal(number, n, 'ExcelJS row number');
    checkRow('ExcelJS', number, Array.from({ length: 10 }, (_, c) => row.getCell(c + 1).value));
  });
  assert.equal(n, count, 'ExcelJS row count');
  console.log(`ExcelJS: ${n} rows match`);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
