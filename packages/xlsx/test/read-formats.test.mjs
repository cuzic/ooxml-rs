import assert from 'node:assert/strict';
import { test } from 'node:test';
import { read, utils, write } from '@ooxml-rs/xlsx/sheetjs';
import { readFormats } from '../sheetjs-option-contracts.mjs';

test('read accepts exactly the documented formats in the sample matrix', () => {
  // Keep the inputs independent of readFormats. Exercise every version in a grouped row.
  const samples = {
    XLSX: ['xlsx'], XLSM: ['xlsm'], XLAM: ['xlam'], XLSB: ['xlsb'],
    'compound XLS (BIFF5/8)': ['biff5', 'biff8'],
    'early BIFF (BIFF2/3/4)': ['biff2', 'biff3', 'biff4'],
    'Lotus WK1/WK3': ['wk1', 'wk3'], DBF: ['dbf'],
    CSV: ['csv'], TXT: ['txt'], PRN: ['prn'], HTML: ['html'], DIF: ['dif'],
    SYLK: ['sylk'], ETH: ['eth'], RTF: ['rtf'], XLML: ['xlml'], FODS: ['fods'], ODS: ['ods'],
  };
  const accepted = new Set();
  for (const [format, versions] of Object.entries(samples)) {
    for (const bookType of versions) {
      const book = utils.book_new(utils.aoa_to_sheet([['Value', 'Other'], [42, 17]]));
      const bytes = write(book, { bookType, type: 'array' });
      const result = read(bytes, bookType === 'prn' ? { PRN: true } : {});
      const sheet = result.Sheets[result.SheetNames[0]];
      assert.equal(Number(sheet.A2?.v), 42, bookType);
    }
    accepted.add(format);
  }
  assert.deepEqual(accepted, new Set(Object.keys(readFormats)));
});
