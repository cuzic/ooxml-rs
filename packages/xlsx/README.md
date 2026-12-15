# ooxml-rs XLSX browser adapters

The browser package exposes separate `@ooxml-rs/xlsx/exceljs` and
`@ooxml-rs/xlsx/sheetjs` ESM entry points. Each loads the shared Wasm asset
during module initialization. See ADR-0021 for the supported workflows and
the remaining compatibility checks.

Both entry points also support Node.js ESM imports. In Node.js, SheetJS
file APIs use the filesystem passed to `set_fs`, for example
`SheetJS.set_fs(fs)` after importing `fs` from `node:fs`. To verify both
entry points from a packed install, copy `test/node-install.mjs` into the
scratch project and run `node node-install.mjs`.
Both SheetJS entry points expose `CFB` for low-level Compound File, ZIP,
and MIME archive operations. The Node.js entry also supports filesystem
paths through the CFB file APIs.
SheetJS reads BIFF5 and BIFF8 workbooks through `read` or
`parse_xlscfb`. Use `bookType: 'biff5'`, `'biff8'`, or `'xls'` to write
legacy workbooks with cell values and number formats.

Both ExcelJS entries support `import ExcelJS from '@ooxml-rs/xlsx/exceljs'`.
The default object exposes the same `Workbook` and enums as named imports.
In Node.js it also exposes `ModelContainer` and `stream`.

In Node.js, ExcelJS exposes `workbook.xlsx.readFile` and `writeFile`.
The `read` and `write` methods accept Node.js streams as well as Web
Streams. The Node.js `writeBuffer` returns a `Buffer`.
With the default in-memory `WorkbookWriter` stream, one unsized, non-flowing
`writer.stream.read()` after `await writer.commit()` returns all unread
XLSX bytes. A sized read still uses the Node stream's normal behavior.
Caller-supplied streams and filename output keep their own delivery
behavior.
The Node.js entry also exposes `workbook.csv` for stream and file
reads, stream and file writes, and buffer output. In browsers,
`workbook.csv.read` accepts a Web ReadableStream of bytes,
`workbook.csv.writeBuffer` returns UTF-8 bytes, and `workbook.csv.write`
accepts a Web WritableStream.

ExcelJS XLSX output accepts `useStyles: false` to export neutral cell
formats while retaining dates, row heights, and column widths.

The SheetJS entry reads XLSX byte views, numeric byte arrays, Base64, and
binary strings. With `type: 'string'`, it reads delimited text with support
for quoted fields, `raw`, `dense`, `FS`, `cellText`, and `sheetRows`.
Scalar CSV data can be saved as XLSX. CSV-specific date and formula
inference is outside this input profile. XLSX `read` accepts `sheets` to
select worksheet projections by name or zero-based index,
`bookSheets: true` to return only names, and `bookProps: true` to read
standard and custom document properties without projecting cells. Use
both options to retrieve properties and sheet names. Ordinary XLSX reads
expose the same properties as read-only fields. Fresh XLSX drafts can set
standard document properties through `Props` and scalar custom properties
through `Custprops`. XLSX write options can
override supported core properties in fresh and loaded workbooks.
`bookVBA: true` exposes a copy of the raw VBA project in `vbaraw` when present.
`bookDeps: true` reads any recorded calculation chain into `Deps`.
`bookFiles: true` exposes ZIP entry names and copies of their decompressed
contents through `keys` and `files`. Use `sheetRows` to limit the
projected rows while recording a truncated extent in `!fullref`.
`dense: true` projects cells into the editable zero-based `!data` arrays.
`sheetStubs: true` exposes stored blank cells as `t: 'z'`, including
their number format when `cellNF` is also enabled. `cellStyles: true` enables
both options and exposes row and column layout plus read-only cell fills
in `s`. XLSX write methods accept `cellStyles` and `sheetStubs`.
Fresh workbooks use the default fill when a draft cell carries `s`,
matching the SheetJS CE XLSX writer. Explicit `compression: true` writes
DEFLATE entries, and `compression: false` stores them uncompressed.
Omitting the option keeps the default package-preservation behavior.
Fresh workbooks suppress the number-stored-as-text warning by default.
Set `ignoreEC: false` to enable it. For loaded XLSX workbooks the setting
changes only when `ignoreEC` is explicitly supplied.
New workbooks use inline strings by default. With `bookSST: true`,
they build a shared-string table when needed. Loaded workbooks retain
their original string storage by default. Set `bookSST: false` in
SheetJS or `useSharedStrings: false` in ExcelJS to export cell-local
strings. Set either option to `true` to put cell-local strings in a
workbook-wide shared string table. `themeXLSX` accepts replacement DrawingML
theme XML when saving fresh or loaded workbooks. With `cellDates: true`,
XLSX writes store supported Date cells as ISO timestamps. Read the same
cells as Date objects or spreadsheet serials using the read option.
Explicit `cellDates: false` converts ordinary ISO dates on loaded sheets
to serials in the workbook's date system. Replacing a supported
value cell with `{ t: 'z' }` clears its value and preserves its format.
SheetJS exposes the worksheet filter as `!autofilter.ref`. New and loaded
workbooks can save a filter range; the Rust layer guards active filters.
New workbooks can save explicit array formula ranges and retain
caller-supplied results for ordinary and array formulas. Loaded workbooks
can update or clear the cached result of an ordinary formula. Loaded workbooks can add array formulas within
the original worksheet range. XLSX reads strip `_xlfn.` from displayed formula
text unless `xlfn: true` is set. When reading with `cellText: true`,
`dateNF` overrides the display text for built-in date format 14. The
`cellNF` format code is preserved. Saving these XLSX workbooks
preserves unprojected sheets and returns the original bytes when unedited.
XML workbook reads expose `bookType: 'xlsx'`, including macro-enabled
workbooks. The generic write APIs accept `xlsx`, `xlsm`, and `xlam`
for new workbooks and preserve the declared format of loaded files.
`write` and `writeXLSX` support ArrayBuffer, browser
Uint8Array, Base64, and binary string output. In a browser document,
`writeFile`, `writeFileSync`, and `writeFileXLSX` start an XLSX download
using the supplied filename.

The SheetJS entry also exports A1 helpers and `utils.sheet_to_json` (including
the `sheet_to_row_object_array` alias). Data export accepts sparse and dense
worksheet objects, explicit ranges, array or object headers, and hidden-row
and hidden-column filters. Formatted export uses existing cell display text
or a basic scalar representation. Worksheets can also be exported as CSV,
tab-separated text, or lists of formula assignments. `format_cell` and the formatted exports support common fixed-decimal,
grouping, percentage and date codes. Other formats require additional support. Array and JSON input helpers can
populate a new workbook built with `book_new` and `book_append_sheet`.
For new XLSX output, `write` accepts sparse or dense sheets of unformatted
numbers, strings, booleans, blank stubs, Excel errors, dates and formulas without
cached results. Cell number format codes are written to XLSX. The XLSX extent is computed from written cells; explicit
blank margins and other cell styles are outside this creation profile.

ExcelJS `xlsx.load` accepts a Base64 string with `{ base64: true }`.
Optional `maxRows` and `maxCols` validate stored row counts per worksheet
and stored cell counts per row before the workbook is published. These
checks run after opening the package.

The ExcelJS entry exposes worksheet IDs, name and numeric ID lookup, and
`eachSheet`. Iteration follows document order. Omitting the lookup argument
selects the worksheet with the lowest ID. Row and cell lookups share handles
across A1 and numeric coordinates. Row and cell counts and iteration include
stored row metadata and support the `includeEmpty` option. The values
getters return sparse one-based arrays of supported cell values.
`addRow` and `addRows` accept scalar arrays or objects using column keys.
Column definitions support keys, headers, width, and hidden state. Width
and hidden state are read from the XLSX and persist on save. Column keys
and header declarations are JavaScript metadata; the header cells persist.
Row height, hidden state, and row and column outline levels are read from
and written to XLSX. ExcelJS `collapsed` follows the worksheet's
`properties.outlineLevelRow` and `properties.outlineLevelCol`.
Assigning `null` clears a supported ExcelJS cell value and preserves the
cell style. Clearing an already empty cell keeps the original bytes.
ExcelJS exposes date-formatted serials as JavaScript `Date` in both Excel
date systems. Date assignments preserve a date format already on the cell
or apply `mm-dd-yy`. Explicit ISO-date XML cells remain guarded.
`addWorksheet` adds a default or named worksheet to a new or loaded
workbook and accepts the initial worksheet `state`. The new sheet uses the first free ID
provided that the underlying workbook has no reference reserving it.
Assigning to `Worksheet.name` renames the sheet using Rust's reference-aware
rename operation and preserves existing row and cell handles.
`Worksheet.state` reads or writes `visible`, `hidden`, and `veryHidden`.
Hiding the last visible worksheet is refused. `Worksheet.autoFilter`
accepts an A1 range or two endpoints, and returns the serialized A1 range.
The filter can also be supplied to `addWorksheet`. ExcelJS `mergeCells`
clears covered values before merging. Covered cell handles read and write
through the master value, while existing cell styles are preserved.
`removeWorksheet` accepts a name or ID and invalidates the removed sheet's
handles. The last visible worksheet and deletions rejected by the Rust
reference and relationship checks are refused before publication.

## API compatibility

From the repository root, install the development dependencies with `npm install --prefix packages/xlsx --include=dev --ignore-scripts --no-package-lock`.
Regenerate these tables with `node packages/xlsx/generate-compat-table.mjs`.

<!-- compat-table:begin -->
Rejection codes depend on the contract and the failed check. Each entry point lists its declarations and validation rules below.

<details>
<summary><strong>ExcelJS 4.4.0</strong> · <code>@ooxml-rs/xlsx/exceljs</code></summary>

#### Shared declarations

| Export kind or owner | Names (overloads grouped) |
| --- | --- |
| `export` | `default` |
| `interface` | `CellBorderSide`, `CellBorder`, `CellPatternFill`, `CellFont`, `CellAlignment`, `CellErrorValue`, `CellRichTextValue`, `CellHyperlinkValue`, `CellFormulaValue`, `CellArrayFormulaValue` |
| `interface` | `CellSharedFormulaMasterValue`, `CellSharedFormulaValue`, `CellStyle`, `BufferedWorkbookImage`, `FileWorkbookImage`, `CellNote`, `CellNoteInput`, `CellModel`, `Cell`, `RowModel` |
| `interface` | `Row`, `Column`, `ColumnDefinition`, `PageMargins`, `PrintOptions`, `PageLayoutSettings`, `PageSetupOptions`, `HeaderFooter`, `WorksheetView`, `ConditionalFormattingBlock` |
| `interface` | `TableColumn`, `TableColumnOptions`, `Table`, `ImageAnchor`, `WorksheetImage`, `TabColor`, `OutlineProperties`, `WorksheetProperties`, `WorksheetProtection`, `WorksheetDimensions` |
| `interface` | `WorksheetMergeRange`, `WorksheetModel`, `WorksheetTableModel`, `WorksheetProtectionModel`, `WorksheetModelInput`, `Worksheet`, `LoadOptions`, `WorkbookView`, `DefinedNamesRanges`, `DefinedNameMatrixCell` |
| `interface` | `DefinedNameCellMatrix`, `DefinedNameMatrix`, `DefinedNames`, `CsvReadOptions`, `CsvWriteOptions`, `XlsxWriteOptions`, `WorkbookModel`, `WorkbookModelInput` |
| `type` | `CellGradientFill`, `DataValidation`, `WorkbookImage`, `CellModelInput`, `RowModelInput`, `RowInput`, `ColumnStyle`, `FilterPoint`, `AutoFilter`, `ConditionalFormattingThreshold` |
| `type` | `ExtendedDataBarThreshold`, `ConditionalFormattingRule`, `TableCellValue`, `ImageMarker`, `ImageRange`, `WorksheetState`, `WorksheetMergeEndpoints`, `WorksheetMergeArgumentList`, `WorksheetMergeArguments`, `WorksheetImageModelAnchor` |
| `type` | `TableColumnDxfKey`, `TableBorderDxfKey`, `TableDifferentialFormats`, `DefinedNameLocation`, `CsvQuoteSelection`, `CsvFormatterRow`, `CsvRowCallback` |
| `const` | `ValueType`, `FormulaType`, `RelationshipType`, `DocumentType`, `ReadingOrder`, `ErrorValue` |
| `class` | `Workbook` |
| `CellBorderSide properties` | `style`, `color` |
| `CellBorder properties` | `top`, `left`, `bottom`, `right`, `diagonal` |
| `CellBorder.diagonal properties` | `up`, `down` |
| `CellPatternFill properties` | `type`, `pattern`, `fgColor`, `bgColor` |
| `CellFont properties` | `name`, `size`, `bold`, `italic`, `strike`, `underline`, `vertAlign`, `scheme`, `family`, `charset` |
| `CellFont properties` | `color` |
| `CellAlignment properties` | `horizontal`, `vertical`, `textRotation`, `wrapText`, `indent`, `shrinkToFit`, `readingOrder` |
| `ValueType properties` | `Null`, `Merge`, `Number`, `String`, `Date`, `Hyperlink`, `Formula`, `SharedString`, `RichText`, `Boolean` |
| `ValueType properties` | `Error` |
| `FormulaType properties` | `None`, `Master`, `Shared` |
| `RelationshipType properties` | `None`, `OfficeDocument`, `Worksheet`, `CalcChain`, `SharedStrings`, `Styles`, `Theme`, `Hyperlink` |
| `DocumentType properties` | `Xlsx` |
| `ReadingOrder properties` | `LeftToRight`, `RightToLeft` |
| `ErrorValue properties` | `NotApplicable`, `Ref`, `Name`, `DivZero`, `Null`, `Value`, `Num` |
| `CellErrorValue properties` | `error` |
| `CellRichTextValue properties` | `richText` |
| `CellHyperlinkValue properties` | `text`, `hyperlink`, `tooltip` |
| `CellFormulaValue properties` | `formula`, `result` |
| `CellArrayFormulaValue properties` | `shareType`, `ref`, `formula`, `result` |
| `CellSharedFormulaMasterValue properties` | `shareType`, `ref`, `formula`, `result` |
| `CellSharedFormulaValue properties` | `sharedFormula`, `result` |
| `CellStyle properties` | `numFmt`, `font`, `fill`, `border`, `alignment`, `protection` |
| `CellStyle.protection properties` | `locked`, `hidden` |
| `BufferedWorkbookImage properties` | `type`, `extension`, `buffer` |
| `FileWorkbookImage properties` | `type`, `extension`, `filename` |
| `CellNote properties` | `margins`, `protection`, `editAs`, `texts` |
| `CellNote.margins properties` | `insetmode`, `inset` |
| `CellNote.protection properties` | `locked`, `lockText` |
| `CellNoteInput properties` | `texts`, `margins`, `protection`, `editAs` |
| `CellModel properties` | `address`, `type`, `style`, `value`, `master`, `text`, `hyperlink`, `tooltip`, `shareType`, `ref` |
| `CellModel properties` | `formula`, `sharedFormula`, `result`, `comment` |
| `CellModel.comment properties` | `type`, `note` |
| `Cell` | `destroy()`, `addName()`, `removeName()`, `removeAllNames()`, `merge()`, `unmerge()`, `addMergeRef()`, `releaseMergeRef()`, `isMergedTo()`, `toString()` |
| `Cell` | `toCsvString()` |
| `Cell accessors` | `model`, `name`, `border`, `fill`, `font`, `alignment`, `protection`, `numFmt`, `dataValidation`, `note` |
| `Cell accessors` | `value` |
| `Cell properties` | `style`, `workbook`, `names`, `fullAddress`, `$col$row`, `isHyperlink`, `address`, `row`, `col`, `worksheet` |
| `Cell properties` | `master`, `isMerged`, `type`, `effectiveType`, `formulaType`, `hyperlink`, `text`, `html`, `formula`, `result` |
| `Cell.fullAddress properties` | `sheetName`, `address`, `row`, `col` |
| `RowModel properties` | `cells`, `number`, `min`, `max`, `height`, `style`, `hidden`, `outlineLevel`, `collapsed` |
| `Row` | `destroy()`, `commit()`, `splice()`, `addPageBreak()`, `eachCell()`, `getCell()`, `getCellEx()`, `findCell()` |
| `Row accessors` | `model`, `border`, `fill`, `protection`, `alignment`, `font`, `numFmt`, `height`, `values` |
| `Row properties` | `style`, `dimensions`, `number`, `hidden`, `outlineLevel`, `collapsed`, `cellCount`, `actualCellCount`, `hasValues`, `worksheet` |
| `Column accessors` | `border`, `fill`, `protection`, `alignment`, `font`, `numFmt`, `defn`, `values`, `width` |
| `Column properties` | `style`, `worksheet`, `headers`, `headerCount`, `isCustomWidth`, `isDefault`, `number`, `letter`, `key`, `header` |
| `Column properties` | `hidden`, `outlineLevel`, `collapsed` |
| `Column` | `equivalentTo()`, `toString()`, `eachCell()` |
| `ColumnDefinition properties` | `style`, `key`, `header`, `width`, `hidden`, `outlineLevel` |
| `PageMargins properties` | `left`, `right`, `top`, `bottom`, `header`, `footer` |
| `PrintOptions properties` | `showGridLines`, `showRowColHeaders`, `horizontalCentered`, `verticalCentered` |
| `PageLayoutSettings properties` | `orientation`, `paperSize`, `scale`, `fitToWidth`, `fitToHeight`, `fitToPage`, `pageOrder`, `cellComments`, `errors`, `blackAndWhite` |
| `PageLayoutSettings properties` | `draft`, `useFirstPageNumber`, `usePrinterDefaults`, `horizontalDpi`, `verticalDpi`, `firstPageNumber`, `copies`, `printArea`, `printTitlesRow`, `printTitlesColumn` |
| `PageSetupOptions properties` | `margins`, `showGridLines`, `showRowColHeaders`, `horizontalCentered`, `verticalCentered`, `orientation`, `paperSize`, `scale`, `fitToWidth`, `fitToHeight` |
| `PageSetupOptions properties` | `fitToPage`, `pageOrder`, `cellComments`, `errors`, `blackAndWhite`, `draft`, `useFirstPageNumber`, `usePrinterDefaults`, `horizontalDpi`, `verticalDpi` |
| `PageSetupOptions properties` | `firstPageNumber`, `copies`, `printArea`, `printTitlesRow`, `printTitlesColumn` |
| `HeaderFooter properties` | `oddHeader`, `oddFooter`, `evenHeader`, `evenFooter`, `firstHeader`, `firstFooter`, `differentOddEven`, `differentFirst` |
| `WorksheetView properties` | `state`, `xSplit`, `ySplit`, `zoomScale`, `zoomScaleNormal`, `showRuler`, `showRowColHeaders`, `tabSelected`, `style`, `showGridLines` |
| `WorksheetView properties` | `rightToLeft`, `workbookViewId`, `topLeftCell`, `activePane`, `activeCell` |
| `ConditionalFormattingBlock properties` | `ref`, `rules` |
| `TableColumn properties` | `name`, `filterButton`, `totalsRowLabel`, `totalsRowFormula`, `totalsRowResult`, `style`, `calculatedColumnFormula` |
| `TableColumn accessors` | `totalsRowFunction` |
| `TableColumnOptions properties` | `name`, `filterButton`, `totalsRowLabel`, `totalsRowFunction`, `totalsRowFormula`, `totalsRowResult`, `style` |
| `Table properties` | `name`, `displayName`, `ref`, `tableRef`, `headerRow`, `totalsRow`, `showFirstColumn`, `showLastColumn`, `showRowStripes`, `showColumnStripes` |
| `Table properties` | `columns` |
| `Table accessors` | `theme` |
| `Table` | `addRow()`, `addColumn()`, `removeColumns()`, `removeRows()`, `commit()`, `getColumn()` |
| `ImageAnchor properties` | `nativeCol`, `nativeColOff`, `nativeRow`, `nativeRowOff`, `col`, `row` |
| `WorksheetImage properties` | `type`, `imageId`, `name`, `altText`, `range` |
| `WorksheetImage.range properties` | `tl`, `br`, `ext`, `editAs`, `hyperlinks` |
| `WorksheetImage.range.ext properties` | `width`, `height` |
| `WorksheetImage.range.hyperlinks properties` | `hyperlink`, `tooltip` |
| `TabColor properties` | `argb`, `theme`, `indexed`, `tint` |
| `OutlineProperties properties` | `summaryBelow`, `summaryRight` |
| `WorksheetProperties properties` | `outlineProperties`, `tabColor`, `dyDescent`, `defaultRowHeight`, `defaultColWidth`, `outlineLevelRow`, `outlineLevelCol` |
| `WorksheetProtection properties` | `objects`, `scenarios`, `selectLockedCells`, `selectUnlockedCells`, `formatCells`, `formatColumns`, `formatRows`, `insertColumns`, `insertRows`, `insertHyperlinks` |
| `WorksheetProtection properties` | `deleteColumns`, `deleteRows`, `sort`, `autoFilter`, `pivotTables`, `spinCount` |
| `WorksheetDimensions properties` | `top`, `left`, `bottom`, `right`, `tl`, `br`, `$t$l`, `$b$r`, `range`, `$range` |
| `WorksheetDimensions properties` | `count`, `shortRange`, `$shortRange` |
| `WorksheetMergeRange properties` | `top`, `left`, `bottom`, `right`, `sheetName` |
| `WorksheetModel properties` | `dataValidations`, `rows`, `dimensions`, `merges`, `cols`, `tables`, `media`, `id`, `name`, `properties` |
| `WorksheetModel properties` | `state`, `rowBreaks`, `sheetProtection`, `conditionalFormattings` |
| `WorksheetModel.dimensions properties` | `model` |
| `WorksheetModel accessors` | `pageSetup`, `headerFooter`, `views`, `autoFilter` |
| `WorksheetTableModel properties` | `name`, `displayName`, `ref`, `tableRef`, `headerRow`, `totalsRow`, `theme`, `showFirstColumn`, `showLastColumn`, `showRowStripes` |
| `WorksheetTableModel properties` | `showColumnStripes`, `style`, `columns`, `differentialStyles` |
| `WorksheetProtectionModel properties` | `sheet`, `algorithmName`, `hashValue`, `saltValue`, `objects`, `scenarios`, `selectLockedCells`, `selectUnlockedCells`, `formatCells`, `formatColumns` |
| `WorksheetProtectionModel properties` | `formatRows`, `insertColumns`, `insertRows`, `insertHyperlinks`, `deleteColumns`, `deleteRows`, `sort`, `autoFilter`, `pivotTables`, `spinCount` |
| `WorksheetModelInput properties` | `id`, `name`, `rows`, `rowBreaks`, `dimensions`, `media`, `tables`, `merges`, `mergeCells`, `cols` |
| `WorksheetModelInput properties` | `dataValidations`, `conditionalFormattings`, `sheetProtection`, `properties`, `pageSetup`, `headerFooter`, `views`, `autoFilter`, `state` |
| `WorksheetModelInput.pageSetup properties` | `rowBreaks`, `colBreaks` |
| `Worksheet accessors` | `model`, `headerFooter`, `pageSetup`, `views`, `autoFilter`, `columns` |
| `Worksheet` | `destroy()`, `protect()`, `unprotect()`, `addTable()`, `addImage()`, `getImages()`, `addBackgroundImage()`, `getBackgroundImageId()`, `getTables()`, `getTable()` |
| `Worksheet` | `removeTable()`, `removeConditionalFormatting()`, `addConditionalFormatting()`, `mergeCells()`, `mergeCellsWithoutStyle()`, `unMergeCells()`, `getCell()`, `findCell()`, `eachRow()`, `getSheetValues()` |
| `Worksheet` | `addRow()`, `addRows()`, `getColumn()`, `getRow()`, `findRow()`, `findRows()`, `getColumnKey()`, `setColumnKey()`, `deleteColumnKey()`, `eachColumnKey()` |
| `Worksheet` | `insertRow()`, `spliceColumns()`, `duplicateRow()`, `fillFormula()`, `spliceRows()`, `insertRows()`, `getRows()` |
| `Worksheet properties` | `workbook`, `dimensions`, `dataValidations`, `rowBreaks`, `sheetProtection`, `state`, `conditionalFormattings`, `properties`, `tabColor`, `hasMerges` |
| `Worksheet properties` | `name`, `id`, `columnCount`, `actualColumnCount`, `lastColumn`, `rowCount`, `actualRowCount`, `lastRow` |
| `Worksheet.dataValidations properties` | `model` |
| `Worksheet.dataValidations` | `add()`, `find()`, `remove()` |
| `LoadOptions properties` | `ignoreNodes`, `maxRows`, `maxCols` |
| `WorkbookView properties` | `x`, `y`, `width`, `height`, `firstSheet`, `activeTab`, `visibility` |
| `DefinedNamesRanges properties` | `name`, `ranges` |
| `DefinedNameMatrixCell properties` | `sheetName`, `address`, `row`, `col`, `mark` |
| `DefinedNameCellMatrix` | `findCellAt()`, `forEach()`, `map()` |
| `DefinedNameMatrix` | `addCell()`, `addCellEx()`, `findCell()`, `findCellEx()`, `getCell()`, `getCellEx()`, `getCellAt()`, `removeCellEx()`, `spliceRows()`, `spliceColumns()` |
| `DefinedNameMatrix` | `forEachInSheet()`, `findCellAt()`, `forEach()`, `map()` |
| `DefinedNames` | `add()`, `addEx()`, `remove()`, `removeEx()`, `removeAllNames()`, `spliceRows()`, `spliceColumns()`, `getRanges()`, `normaliseMatrix()`, `getMatrix()` |
| `DefinedNames` | `getNames()`, `getNamesEx()`, `forEach()` |
| `DefinedNames properties` | `model` |
| `CsvReadOptions properties` | `sheetName`, `dateFormats`, `map`, `parserOptions` |
| `CsvReadOptions.parserOptions properties` | `delimiter`, `quote`, `escape`, `encoding`, `trim`, `ltrim`, `rtrim`, `comment`, `ignoreEmpty`, `maxRows` |
| `CsvReadOptions.parserOptions properties` | `skipRows`, `skipLines` |
| `CsvWriteOptions properties` | `sheetName`, `sheetId`, `dateFormat`, `dateUTC`, `map`, `includeEmptyRows`, `formatterOptions` |
| `CsvWriteOptions.formatterOptions properties` | `delimiter`, `rowDelimiter`, `quote`, `escape`, `headers`, `writeHeaders`, `quoteColumns`, `quoteHeaders`, `includeEndRowDelimiter`, `writeBOM` |
| `CsvWriteOptions.formatterOptions properties` | `alwaysWriteHeaders`, `transform` |
| `XlsxWriteOptions properties` | `useSharedStrings`, `useStyles`, `zip` |
| `XlsxWriteOptions.zip properties` | `compression`, `compressionOptions` |
| `WorkbookModel properties` | `creator`, `lastModifiedBy`, `worksheets`, `sheets`, `definedNames`, `themes`, `media` |
| `WorkbookModel accessors` | `properties`, `views`, `lastPrinted`, `created`, `modified`, `company`, `manager`, `title`, `subject`, `keywords` |
| `WorkbookModel accessors` | `category`, `description`, `language`, `revision`, `contentStatus`, `calcProperties` |
| `WorkbookModelInput properties` | `worksheets`, `sheets`, `media`, `creator`, `lastModifiedBy`, `definedNames`, `themes` |
| `WorkbookModelInput accessors` | `properties`, `views`, `lastPrinted`, `created`, `modified`, `company`, `manager`, `title`, `subject`, `keywords` |
| `WorkbookModelInput accessors` | `category`, `description`, `language`, `revision`, `contentStatus`, `calcProperties` |
| `Workbook accessors` | `model`, `company`, `manager`, `created`, `modified`, `lastPrinted`, `revision`, `creator`, `lastModifiedBy`, `title` |
| `Workbook accessors` | `subject`, `keywords`, `category`, `description`, `language`, `identifier`, `version`, `contentStatus`, `contentType`, `properties` |
| `Workbook accessors` | `calcProperties`, `views` |
| `Workbook properties` | `csv`, `xlsx`, `worksheets`, `nextId`, `definedNames`, `media` |
| `Workbook.csv` | `read()`, `createInputStream(): never`, `write()`, `writeBuffer()` |
| `Workbook.xlsx` | `load()`, `read()`, `write()`, `writeBuffer()` |
| `Workbook` | `clearThemes()`, `addImage()`, `getImage()`, `addWorksheet()`, `removeWorksheet()`, `removeWorksheetEx()`, `getWorksheet()`, `eachSheet()` |

| API | Named option types | Inline option keys across overloads |
| --- | --- | --- |
| `Row.eachCell` | — | `includeEmpty` |
| `Column.eachCell` | — | `includeEmpty` |
| `Worksheet.protect` | `Partial<WorksheetProtection>` | — |
| `Worksheet.addTable` | `TableColumnOptions` | `name`, `displayName`, `ref`, `headerRow`, `totalsRow`, `columns`, `rows`, `style` |
| `Worksheet.addConditionalFormatting` | — | `ref`, `rules` |
| `Worksheet.eachRow` | — | `includeEmpty` |
| `Workbook.csv.read` | `CsvReadOptions` | — |
| `Workbook.csv.write` | `CsvWriteOptions` | — |
| `Workbook.csv.writeBuffer` | `CsvWriteOptions` | — |
| `Workbook.xlsx.load` | `LoadOptions` | `base64` |
| `Workbook.xlsx.read` | `LoadOptions` | `base64` |
| `Workbook.xlsx.write` | `XlsxWriteOptions` | — |
| `Workbook.xlsx.writeBuffer` | `XlsxWriteOptions` | — |
| `Workbook.addWorksheet` | `PageSetupOptions`, `Partial<HeaderFooter>`, `Partial<WorksheetProperties>` | `state`, `autoFilter`, `views`, `pageSetup`, `headerFooter`, `properties` |

#### Node.js declarations

These rows show Node.js additions and overrides. Shared names can have different signatures in Node.js.

| Export kind or owner | Names (overloads grouped) |
| --- | --- |
| `export` | `default` |
| `type` | `Cell`, `Column`, `Row`, `Worksheet`, `StreamingCellValue`, `StreamingRowInput`, `StreamingWorksheetReadEvent`, `StreamingWorkbookReadEvent`, `StreamingWorkbookEntry` |
| `interface` | `CsvReadOptions`, `CsvWriteOptions`, `Csv`, `StreamingWorkbookWriterOptions`, `StreamingCell`, `StreamingRow`, `StreamingWriteColumn`, `StreamingWorksheet`, `StreamingWorksheetWriterOptions`, `StreamingWorkbookWriter` |
| `interface` | `StreamingWorkbookReaderOptions`, `StreamingReadCell`, `StreamingReadRow`, `StreamingReadColumn`, `StreamingReadDimensions`, `StreamingWorksheetReader`, `StreamingHyperlinkRelationship`, `StreamingHyperlinkReader`, `StreamingWorkbookReader` |
| `class` | `Workbook`, `ModelContainer` |
| `const` | `stream` |
| `CsvReadOptions properties` | `parserOptions`, `sheetName`, `dateFormats`, `map` |
| `CsvWriteOptions properties` | `encoding`, `sheetName`, `sheetId`, `dateFormat`, `dateUTC`, `map`, `includeEmptyRows`, `formatterOptions` |
| `CsvWriteOptions.formatterOptions properties` | `delimiter`, `rowDelimiter`, `quote`, `escape`, `headers`, `writeHeaders`, `quoteColumns`, `quoteHeaders`, `includeEndRowDelimiter`, `writeBOM` |
| `CsvWriteOptions.formatterOptions properties` | `alwaysWriteHeaders`, `transform` |
| `Csv` | `read()`, `readFile()`, `createInputStream(): never`, `write()`, `writeFile()`, `writeBuffer()` |
| `Workbook properties` | `csv`, `xlsx`, `worksheets`, `nextId`, `definedNames`, `media` |
| `Workbook.csv` | `read()`, `readFile()`, `createInputStream(): never`, `write()`, `writeFile()`, `writeBuffer()` |
| `Workbook.xlsx` | `load()`, `read()`, `readFile()`, `write()`, `writeFile()`, `writeBuffer()` |
| `Workbook accessors` | `model`, `company`, `manager`, `created`, `modified`, `lastPrinted`, `revision`, `creator`, `lastModifiedBy`, `title` |
| `Workbook accessors` | `subject`, `keywords`, `category`, `description`, `language`, `identifier`, `version`, `contentStatus`, `contentType`, `properties` |
| `Workbook accessors` | `calcProperties`, `views` |
| `Workbook` | `clearThemes()`, `addImage()`, `getImage()`, `addWorksheet()`, `removeWorksheet()`, `removeWorksheetEx()`, `getWorksheet()`, `eachSheet()` |
| `ModelContainer` | `constructor()` |
| `ModelContainer properties` | `model`, `xlsx` |
| `ModelContainer.xlsx` | `createInputStream(): never`, `load()`, `read()`, `readFile()`, `write()`, `writeFile()`, `writeBuffer()` |
| `StreamingWorkbookWriterOptions properties` | `stream`, `filename`, `creator`, `lastModifiedBy`, `created`, `modified`, `lastPrinted`, `useStyles`, `useSharedStrings`, `zip` |
| `StreamingWorkbookWriterOptions.zip properties` | `store`, `comment`, `forceZip64`, `forceLocalTime`, `level`, `zlib` |
| `StreamingWorkbookWriterOptions.zip.zlib properties` | `level` |
| `StreamingCell` | `destroy()`, `isMergedTo()`, `addName()`, `removeName()`, `removeAllNames()`, `merge()`, `unmerge()`, `addMergeRef()`, `releaseMergeRef()`, `toString()` |
| `StreamingCell` | `toCsvString()` |
| `StreamingCell accessors` | `model`, `name`, `dataValidation`, `note` |
| `StreamingCell properties` | `worksheet`, `workbook`, `row`, `col`, `fullAddress`, `$col$row`, `names`, `style`, `address`, `master` |
| `StreamingCell properties` | `isMerged`, `hyperlink`, `text`, `html`, `isHyperlink`, `type`, `effectiveType`, `formulaType`, `formula`, `result` |
| `StreamingCell properties` | `value`, `numFmt`, `font`, `fill`, `border`, `alignment`, `protection` |
| `StreamingCell.protection properties` | `locked`, `hidden` |
| `StreamingRow` | `destroy()`, `eachCell()`, `addPageBreak()`, `getCell()`, `getCellEx()`, `splice()`, `findCell()`, `commit()` |
| `StreamingRow accessors` | `model`, `values` |
| `StreamingRow properties` | `worksheet`, `style`, `number`, `cellCount`, `actualCellCount`, `dimensions`, `hasValues`, `height`, `hidden`, `outlineLevel` |
| `StreamingRow properties` | `collapsed`, `numFmt`, `font`, `fill`, `border`, `alignment`, `protection` |
| `StreamingRow.protection properties` | `locked`, `hidden` |
| `StreamingWriteColumn properties` | `worksheet`, `collapsed`, `style`, `number`, `letter`, `header`, `headers`, `headerCount`, `isCustomWidth`, `isDefault` |
| `StreamingWriteColumn properties` | `key`, `width`, `hidden`, `outlineLevel`, `numFmt`, `font`, `fill`, `border`, `alignment`, `protection` |
| `StreamingWriteColumn accessors` | `defn`, `values` |
| `StreamingWriteColumn` | `eachCell()`, `equivalentTo()`, `toString()` |
| `StreamingWriteColumn.protection properties` | `locked`, `hidden` |
| `StreamingWorksheet properties` | `workbook`, `dimensions`, `dataValidations`, `useSharedStrings`, `id`, `name`, `committed`, `startedData`, `hasComments`, `lastRow` |
| `StreamingWorksheet properties` | `rowBreaks`, `properties`, `state`, `conditionalFormatting`, `sheetProtection` |
| `StreamingWorksheet` | `destroy(): never`, `getRow()`, `findRow()`, `findCell()`, `eachRow()`, `getCell()`, `mergeCells()`, `addBackgroundImage()`, `getBackgroundImageId()`, `addConditionalFormatting()` |
| `StreamingWorksheet` | `removeConditionalFormatting()`, `protect()`, `unprotect()`, `getColumn()`, `getColumnKey()`, `setColumnKey()`, `deleteColumnKey()`, `eachColumnKey()`, `addRow()`, `commit()` |
| `StreamingWorksheet accessors` | `views`, `pageSetup`, `headerFooter`, `autoFilter`, `columns` |
| `StreamingWorksheetWriterOptions properties` | `tabColor`, `state`, `autoFilter`, `views`, `pageSetup`, `headerFooter`, `properties`, `useSharedStrings` |
| `StreamingWorkbookWriter properties` | `stream`, `definedNames`, `nextId`, `views`, `media`, `useSharedStrings` |
| `StreamingWorkbookWriter accessors` | `properties`, `calcProperties`, `creator`, `lastModifiedBy`, `created`, `modified`, `lastPrinted` |
| `StreamingWorkbookWriter` | `addImage()`, `getImage()`, `addWorksheet()`, `getWorksheet()`, `commit()` |
| `StreamingWorkbookReaderOptions properties` | `worksheets`, `sharedStrings`, `hyperlinks`, `styles`, `entries` |
| `StreamingReadCell` | `destroy()`, `toString()`, `toCsvString()`, `isMergedTo()`, `addMergeRef()`, `releaseMergeRef()`, `merge()`, `unmerge()` |
| `StreamingReadCell properties` | `row`, `col`, `worksheet`, `workbook`, `fullAddress`, `$col$row`, `master`, `text`, `html`, `isHyperlink` |
| `StreamingReadCell properties` | `type`, `effectiveType`, `formulaType`, `isMerged`, `address`, `value`, `hyperlink`, `numFmt`, `font`, `fill` |
| `StreamingReadCell properties` | `border`, `alignment`, `protection`, `style`, `formula`, `result` |
| `StreamingReadCell accessors` | `model` |
| `StreamingReadRow` | `destroy()`, `splice()`, `getCell()`, `getCellEx()`, `findCell()`, `eachCell()` |
| `StreamingReadRow accessors` | `model`, `values` |
| `StreamingReadRow properties` | `number`, `height`, `hidden`, `outlineLevel`, `collapsed`, `numFmt`, `font`, `fill`, `border`, `alignment` |
| `StreamingReadRow properties` | `protection`, `style`, `dimensions`, `cellCount`, `actualCellCount` |
| `StreamingReadRow.dimensions properties` | `min`, `max` |
| `StreamingReadColumn properties` | `number`, `letter`, `numFmt`, `font`, `fill`, `border`, `alignment`, `protection`, `key`, `width` |
| `StreamingReadColumn properties` | `hidden`, `outlineLevel`, `collapsed`, `style` |
| `StreamingReadDimensions properties` | `model`, `top`, `left`, `bottom`, `right`, `tl`, `br`, `range` |
| `StreamingWorksheetReader properties` | `workbook`, `id`, `name`, `state`, `columns`, `dimensions` |
| `StreamingWorksheetReader` | `getColumn()`, `getColumnKey()`, `setColumnKey()`, `deleteColumnKey()`, `eachColumnKey()`, `destroy(): never`, `parse()`, `read()`, `on()`, `once()` |
| `StreamingHyperlinkRelationship properties` | `type`, `rId`, `target`, `targetMode` |
| `StreamingHyperlinkReader properties` | `workbook`, `options`, `id`, `count` |
| `StreamingHyperlinkReader` | `read()`, `on()`, `once()` |
| `StreamingWorkbookReader properties` | `input`, `options`, `sharedStrings`, `properties`, `model` |
| `StreamingWorkbookReader.properties properties` | `model` |
| `StreamingWorkbookReader.properties.model properties` | `date1904` |
| `StreamingWorkbookReader.model properties` | `sheets` |
| `StreamingWorkbookReader` | `parse()`, `read()`, `on()`, `once()` |
| `stream properties` | `xlsx` |
| `stream.xlsx properties` | `WorkbookReader`, `WorkbookWriter` |
| `stream.xlsx.WorkbookReader` | `new()` |
| `stream.xlsx.WorkbookReader properties` | `Options` |
| `stream.xlsx.WorkbookWriter` | `new()` |

| API | Named option types | Inline option keys across overloads |
| --- | --- | --- |
| `Csv.read` | `CsvReadOptions` | — |
| `Csv.readFile` | `CsvReadOptions` | — |
| `Csv.write` | `CsvWriteOptions` | — |
| `Csv.writeFile` | `CsvWriteOptions` | — |
| `Csv.writeBuffer` | `CsvWriteOptions` | — |
| `Workbook.csv.read` | `CsvReadOptions` | — |
| `Workbook.csv.readFile` | `CsvReadOptions` | — |
| `Workbook.csv.write` | `CsvWriteOptions` | — |
| `Workbook.csv.writeFile` | `CsvWriteOptions` | — |
| `Workbook.csv.writeBuffer` | `CsvWriteOptions` | — |
| `Workbook.xlsx.load` | `LoadOptions` | `base64` |
| `Workbook.xlsx.read` | `LoadOptions` | `base64` |
| `Workbook.xlsx.readFile` | `LoadOptions` | `base64` |
| `Workbook.xlsx.write` | `XlsxWriteOptions` | — |
| `Workbook.xlsx.writeFile` | `XlsxWriteOptions` | — |
| `Workbook.xlsx.writeBuffer` | `XlsxWriteOptions` | — |
| `Workbook.addWorksheet` | `PageSetupOptions`, `Partial<HeaderFooter>`, `Partial<WorksheetProperties>` | `state`, `autoFilter`, `views`, `pageSetup`, `headerFooter`, `properties` |
| `ModelContainer.xlsx.load` | `LoadOptions` | `base64` |
| `ModelContainer.xlsx.read` | `LoadOptions` | `base64` |
| `ModelContainer.xlsx.readFile` | `LoadOptions` | `base64` |
| `ModelContainer.xlsx.write` | `XlsxWriteOptions` | — |
| `ModelContainer.xlsx.writeFile` | `XlsxWriteOptions` | — |
| `ModelContainer.xlsx.writeBuffer` | `XlsxWriteOptions` | — |
| `StreamingRow.eachCell` | — | `includeEmpty` |
| `StreamingWriteColumn.eachCell` | — | `includeEmpty` |
| `StreamingWorksheet.eachRow` | — | `includeEmpty` |
| `StreamingWorkbookWriter.addWorksheet` | `StreamingWorksheetWriterOptions` | — |
| `StreamingReadRow.eachCell` | — | `includeEmpty` |
| `StreamingWorkbookReader.parse` | `StreamingWorkbookReaderOptions` | — |
| `StreamingWorkbookReader.read` | `StreamingWorkbookReaderOptions` | — |
| `stream.xlsx.WorkbookReader` | `StreamingWorkbookReaderOptions` | — |
| `stream.xlsx.WorkbookWriter` | `StreamingWorkbookWriterOptions` | `stream`, `filename` |

#### Option and input contracts

These are validation rule names. Indented rows add variant-specific keys. A listed key can have value restrictions. The unknown-key column covers checks made by that contract. A dash means no check is listed here. An arrow refers to the parent contract.

| Contract or variant | Keys checked | Unknown key | Value or descriptor errors |
| --- | --- | --- | --- |
| `streamingWorkbookReaderSettings` | `worksheets`, `sharedStrings`, `hyperlinks`, `styles`, `entries` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `streamingWorksheetOptions` | `useSharedStrings`, `tabColor` | — | `UNSUPPORTED_OPTIONS` |
| `checkedStreamingSharedStrings` | — | — | `INVALID_VALUE` |
| `checkedStreamingRowHeight` | — | — | `INVALID_VALUE` |
| `streamingWorkbookWriterSettings` | `filename`, `stream`, `creator`, `lastModifiedBy`, `created`, `modified`, `lastPrinted`, `useStyles`, `useSharedStrings`, `zip` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `streamingZipSettings` | `store`, `forceLocalTime`, `forceZip64`, `comment`, `level`, `zlib` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `checkedStreamingZipCommentLength` | — | — | `INVALID_VALUE` |
| `streamingZlibSettings` | `level` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `checkedWorkbookRevision` | — | — | `INVALID_VALUE` |
| `workbookModelSettings` | `creator`, `lastModifiedBy`, `title`, `subject`, `keywords`, `category`, `description`, `language`, `identifier`, `version`, `contentStatus`, `contentType`, `company`, `manager`, `created`, `modified`, `lastPrinted`, `revision`, `properties`, `calcProperties`, `worksheets`, `sheets`, `definedNames`, `views`, `themes`, `media` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `checkedWorksheetModelId` | — | — | `INVALID_VALUE` |
| `worksheetModelSettings` | `id`, `name`, `rows`, `pageSetup`, `headerFooter`, `views`, `autoFilter`, `state`, `dataValidations`, `merges`, `mergeCells`, `cols`, `properties`, `conditionalFormattings`, `sheetProtection`, `rowBreaks`, `dimensions`, `media`, `tables` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `columnModelSettings` | `min`, `max`, `width`, `style`, `isCustomWidth`, `hidden`, `outlineLevel`, `collapsed` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `rowModelSettings` | `cells`, `number`, `min`, `max`, `height`, `style`, `hidden`, `outlineLevel`, `collapsed` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `cellModelSettings` | `address`, `type`, `value`, `master`, `text`, `hyperlink`, `tooltip`, `shareType`, `ref`, `formula`, `sharedFormula`, `result`, `style`, `comment` | `UNSUPPORTED_OPTIONS` | — |
| `streamingReaderCellModelSettings` | `address`, `type`, `value`, `master`, `text`, `hyperlink`, `tooltip`, `shareType`, `ref`, `formula`, `sharedFormula`, `result`, `style`, `comment`, `rawValue` | `UNSUPPORTED_OPTIONS` | — |
| `cellNoteSettings` | `texts`, `margins`, `protection`, `editAs` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE`, `UNSUPPORTED_OPTIONS` |
| `cellNoteMarginsSettings` | `insetmode`, `inset` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS`, `INVALID_VALUE` |
| `cellNoteProtectionSettings` | `locked`, `lockText` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `checkedCellNote` | — | — | `UNSUPPORTED_OPTIONS` |
| `autofilterEndpointSettings` | `row`, `column` | — | — |
| `checkedPrintReference` | — | — | `INVALID_VALUE` |
| `readCellFormulaResult` | `formula`, `result` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| ↳ `range` | `shareType`, `ref` | `UNSUPPORTED_OPTIONS` | ↑ |
| `readSharedFormulaResult` | `sharedFormula`, `result` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `cellHyperlinkSettings` | `hyperlink`, `text`, `tooltip` | `INVALID_VALUE` | `INVALID_VALUE` |
| `cellRichTextSettings` | `richText` | `INVALID_VALUE` | `INVALID_VALUE` |
| `cellRichTextRunSettings` | `text`, `font` | `INVALID_VALUE` | `INVALID_VALUE` |
| `workbookImageSettings` | `extension`, `buffer`, `base64` | — | `INVALID_VALUE` |
| `workbookImageFileSettings` | `extension`, `filename`, `buffer`, `base64` | — | `INVALID_VALUE` |
| `worksheetMediaSettings` | `type`, `imageId`, `range`, `hyperlinks` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `imageAnchorSettings` | `tl`, `br`, `ext`, `hyperlinks`, `editAs` | — | `INVALID_VALUE` |
| `imageHyperlinkSettings` | `hyperlink`, `tooltip` | — | `INVALID_VALUE` |
| `imageGridCoordinates` | `col`, `row` | — | `INVALID_ADDRESS` |
| `checkedImageAnchorOffset` | — | — | `INVALID_VALUE` |
| `definedNameLocationSettings` | `sheetName`, `top`, `left`, `bottom`, `right`, `row`, `col` | — | `INVALID_ADDRESS` |
| `definedNameSpliceSettings` | `start`, `count`, `insert` | — | `INVALID_ADDRESS` |
| `checkedDefinedNamesModel` | — | — | `INVALID_VALUE` |
| `definedNameModelEntry` | `name`, `ranges` | — | `INVALID_VALUE` |
| `checkedDefinedName` | — | — | `INVALID_VALUE` |
| `checkedDefinedNameAddress` | — | — | `INVALID_ADDRESS` |
| `workbookPropertySettings` | `date1904` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `workbookCalculationSettings` | `fullCalcOnLoad` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `workbookViewSettings` | `x`, `y`, `width`, `height`, `firstSheet`, `activeTab`, `visibility` | `INVALID_VALUE` | `INVALID_VALUE` |
| `checkedCellNumberFormat` | — | — | `INVALID_VALUE` |
| `checkedRowNumberFormat` | — | — | `INVALID_VALUE` |
| `checkedColumnNumberFormat` | — | — | `INVALID_VALUE` |
| `defaultCellStyleSettings` | `numFmt`, `font`, `alignment`, `protection`, `fill`, `border` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `validateCellStyle` | `numFmt`, `font`, `alignment`, `protection`, `fill`, `border` | `UNSUPPORTED_OPTIONS` | — |
| `patternFillSettings` | `type`, `pattern`, `fgColor`, `bgColor` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `differentialPatternFillSettings` | `type`, `pattern`, `fgColor`, `bgColor` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `gradientFillSettings` | `type`, `gradient`, `degree`, `center`, `stops` | `INVALID_VALUE` | `INVALID_VALUE` |
| `gradientCenterSettings` | `left`, `top`, `right`, `bottom` | `INVALID_VALUE` | `INVALID_VALUE` |
| `gradientStopSettings` | `position`, `color` | `INVALID_VALUE` | `INVALID_VALUE` |
| `cellProtectionSettings` | `locked`, `hidden` | `INVALID_VALUE` | `INVALID_VALUE` |
| `excelColorSettings` | `argb`, `theme`, `indexed`, `tint` | `INVALID_VALUE` | `INVALID_VALUE` |
| `cellBorderSettings` | `top`, `left`, `bottom`, `right`, `diagonal` | `INVALID_VALUE` | — |
| `cellBorderSideSettings` | `style`, `color` | `INVALID_VALUE` | `INVALID_VALUE` |
| `cellBorderDiagonalSettings` | `style`, `color`, `up`, `down` | `INVALID_VALUE` | `INVALID_VALUE` |
| `cellFontSettings` | `name`, `size`, `bold`, `italic`, `strike`, `underline`, `vertAlign`, `scheme`, `family`, `charset`, `color` | `INVALID_VALUE` | `INVALID_VALUE` |
| `cellAlignmentSettings` | `horizontal`, `vertical`, `textRotation`, `wrapText`, `indent`, `shrinkToFit`, `readingOrder` | `INVALID_VALUE` | `INVALID_VALUE` |
| `checkedValidationModel` | — | — | `INVALID_VALUE` |
| `dataValidationSettings` | `type`, `operator`, `formulae`, `errorStyle`, `allowBlank`, `showInputMessage`, `showErrorMessage`, `promptTitle`, `prompt`, `errorTitle`, `error` | `INVALID_VALUE` | `INVALID_VALUE` |
| `conditionalFormattingSettings` | `ref`, `rules` | `INVALID_VALUE` | `INVALID_VALUE` |
| `checkedConditionalModelDxf` | — | — | `INVALID_VALUE` |
| `conditionalRuleSettings` | `priority`, `stopIfTrue` | — | `INVALID_VALUE` |
| `conditionalRankSettings` | `rank`, `percent`, `bottom` | — | `INVALID_VALUE` |
| `conditionalAverageSettings` | `aboveAverage`, `equalAverage`, `stdDev` | — | `INVALID_VALUE` |
| `validateConditionalRule` | `type`, `priority`, `stopIfTrue`, `style` | `UNSUPPORTED_OPTIONS` | — |
| ↳ `expression` | `formulae` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `cellIs` | `operator`, `formulae` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `containsText` | `operator`, `text` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `colorScale` | `cfvo`, `color` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `dataBar` | `cfvo`, `color`, `minLength`, `maxLength`, `showValue` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `iconSet` | `cfvo`, `iconSet`, `reverse`, `showValue`, `custom` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `timePeriod` | `timePeriod`, `formulae` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `top10` | `rank`, `percent`, `bottom` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `aboveAverage` | `aboveAverage`, `equalAverage`, `stdDev` | `UNSUPPORTED_OPTIONS` | ↑ |
| `extendedDataBarSettings` | `border`, `gradient`, `negativeBarColorSameAsPositive`, `negativeBarBorderColorSameAsPositive`, `axisPosition`, `direction`, `minLength`, `maxLength` | — | `INVALID_VALUE` |
| `conditionalDataBarSettings` | `cfvo`, `color`, `minLength`, `maxLength`, `showValue` | — | `INVALID_VALUE` |
| `conditionalCustomIconSettings` | `iconSet`, `iconId` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `checkedConditionalThresholdGte` | — | — | `INVALID_VALUE` |
| `conditionalIconSetSettings` | `cfvo`, `iconSet`, `reverse`, `showValue`, `custom` | — | `INVALID_VALUE` |
| `formulaRectangleSettings` | `top`, `left`, `bottom`, `right` | — | `INVALID_ADDRESS` |
| `checkedFillFormulaMode` | — | — | `UNSUPPORTED_OPTIONS` |
| `checkedFillFormulaText` | — | — | `INVALID_VALUE` |
| `checkedFillFormulaResults` | — | — | `INVALID_VALUE` |
| `checkedOutline` | — | — | `INVALID_VALUE` |
| `checkedRowDescent` | — | — | `INVALID_VALUE` |
| `checkedDefaultRowHeight` | — | — | `INVALID_VALUE` |
| `checkedDefaultColWidth` | — | — | `INVALID_VALUE` |
| `worksheetPropertySettings` | `tabColor`, `dyDescent`, `defaultRowHeight`, `defaultColWidth`, `outlineLevelRow`, `outlineLevelCol`, `outlineProperties` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `worksheetOutlineSettings` | `summaryBelow`, `summaryRight` | `INVALID_VALUE` | `INVALID_VALUE` |
| `worksheetViewSettings` | `state`, `xSplit`, `ySplit`, `zoomScale`, `showGridLines`, `rightToLeft`, `workbookViewId`, `topLeftCell`, `activeCell`, `zoomScaleNormal`, `showRuler`, `showRowColHeaders`, `tabSelected`, `style`, `activePane` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `rowStyleSettings` | — | — | `UNSUPPORTED_OPTIONS` |
| `validateColumnDefinition` | `key`, `header`, `width`, `hidden`, `outlineLevel`, `style` | `UNSUPPORTED_OPTIONS` | — |
| `checkedPageMargins` | — | — | `INVALID_VALUE` |
| `pageSetupSettings` | `margins`, `rowBreaks`, `colBreaks`, `showGridLines`, `showRowColHeaders`, `horizontalCentered`, `verticalCentered`, `orientation`, `paperSize`, `scale`, `fitToWidth`, `fitToHeight`, `fitToPage`, `printArea`, `printTitlesRow`, `printTitlesColumn`, `pageOrder`, `cellComments`, `errors`, `blackAndWhite`, `draft`, `useFirstPageNumber`, `usePrinterDefaults`, `horizontalDpi`, `verticalDpi`, `firstPageNumber`, `copies` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `headerFooterSettings` | `oddHeader`, `oddFooter`, `evenHeader`, `evenFooter`, `firstHeader`, `firstFooter`, `differentOddEven`, `differentFirst` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `sheetProtectionModelSettings` | `sheet`, `objects`, `scenarios`, `selectLockedCells`, `selectUnlockedCells`, `formatCells`, `formatColumns`, `formatRows`, `insertColumns`, `insertRows`, `insertHyperlinks`, `deleteColumns`, `deleteRows`, `sort`, `autoFilter`, `pivotTables`, `algorithmName`, `hashValue`, `saltValue`, `spinCount` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `sheetProtectionSettings` | `objects`, `scenarios`, `selectLockedCells`, `selectUnlockedCells`, `formatCells`, `formatColumns`, `formatRows`, `insertColumns`, `insertRows`, `insertHyperlinks`, `deleteColumns`, `deleteRows`, `sort`, `autoFilter`, `pivotTables`, `spinCount` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `tableDifferentialStyles` | `headerRowDxfId`, `dataDxfId`, `totalsRowDxfId`, `headerRowBorderDxfId`, `tableBorderDxfId`, `totalsRowBorderDxfId` | `UNSUPPORTED_OPTIONS` | — |
| `tableModelSettings` | `id`, `headerRowDxfId`, `dataDxfId`, `totalsRowDxfId`, `headerRowBorderDxfId`, `tableBorderDxfId`, `totalsRowBorderDxfId`, `differentialStyles`, `name`, `displayName`, `ref`, `tableRef`, `autoFilterRef`, `headerRow`, `totalsRow`, `style`, `theme`, `columns`, `rows`, `tl`, `showFirstColumn`, `showLastColumn`, `showRowStripes`, `showColumnStripes` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `tableModelColumnSettings` | `name`, `filterButton`, `totalsRowFunction`, `totalsRowLabel`, `totalsRowFormula`, `totalsRowResult`, `calculatedColumnFormula`, `colId`, `dxfId`, `headerRowDxfId`, `dataDxfId`, `totalsRowDxfId`, `differentialStyles` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE`, `UNSUPPORTED_OPTIONS` |
| `tableSettings` | `name`, `displayName`, `ref`, `headerRow`, `totalsRow`, `style`, `columns`, `rows` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `tableStyleSettings` | `theme`, `showFirstColumn`, `showLastColumn`, `showRowStripes`, `showColumnStripes` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `tableColumnSettings` | `name`, `filterButton`, `totalsRowFunction`, `totalsRowLabel`, `totalsRowFormula`, `totalsRowResult`, `style` | `UNSUPPORTED_OPTIONS` | `INVALID_VALUE` |
| `checkedTableTheme` | — | — | `INVALID_VALUE` |
| `checkedTableStyleFlag` | — | — | `INVALID_VALUE` |
| `checkedTableColumnName` | — | — | `INVALID_VALUE` |
| `checkedTableColumnFilterButton` | — | — | `INVALID_VALUE` |
| `checkedTableTotalFunction` | — | — | `INVALID_VALUE` |
| `checkedTableTotalText` | — | — | `INVALID_VALUE` |
| `checkedTableColumnValues` | — | — | `INVALID_VALUE` |
| `checkedTableColumnIndex` | — | — | `INVALID_VALUE` |
| `checkedTableRow` | — | — | `INVALID_VALUE` |
| `checkedTableRowIndex` | — | — | `INVALID_VALUE` |
| `worksheetIterationSettings` | `includeEmpty` | — | — |
| `csvWorksheetSettings` | `sheetName`, `sheetId`, `includeEmptyRows`, `map`, `dateFormat`, `dateUTC` | — | `INVALID_VALUE` |
| `csvReadSettings` | `map`, `dateFormats` | — | `INVALID_VALUE` |
| `csvReadDestinationSettings` | `sheetName` | — | — |
| `csvReadStreamSettings` | `parserOptions` | — | — |
| `csvWriteStreamSettings` | `formatterOptions` | — | — |
| `csvWriteFileSettings` | `encoding` | — | — |
| `csvParserSettings` | `delimiter`, `quote`, `escape`, `encoding`, `trim`, `ltrim`, `rtrim`, `comment`, `headers`, `objectMode`, `renameHeaders`, `ignoreEmpty`, `maxRows`, `skipRows`, `skipLines` | — | `UNSUPPORTED_OPTIONS` |
| `checkedCsvTransform` | — | — | `INVALID_VALUE` |
| `csvFormatterSettings` | `delimiter`, `rowDelimiter`, `quote`, `escape`, `quoteColumns`, `quoteHeaders`, `headers`, `writeHeaders`, `alwaysWriteHeaders`, `writeBOM`, `includeEndRowDelimiter`, `transform` | — | — |
| `workbookLoadSettings` | `base64`, `maxRows`, `maxCols`, `ignoreNodes` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `workbookOutputSettings` | `zip`, `useSharedStrings`, `useStyles` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `zipOutputSettings` | `compression`, `compressionOptions` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `zipLevelSettings` | `level` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `checkedWorksheetCreationState` | — | — | `UNSUPPORTED_OPTIONS` |
| `worksheetSettings` | `state`, `autoFilter`, `views`, `pageSetup`, `headerFooter`, `properties` | `UNSUPPORTED_OPTIONS` | — |

</details>

<details>
<summary><strong>SheetJS CE 0.20.3</strong> · <code>@ooxml-rs/xlsx/sheetjs</code></summary>

#### Shared declarations

| Export kind or owner | Names (overloads grouped) |
| --- | --- |
| `const` | `CFB`, `writeFileSync`, `readFileSync`, `version` |
| `export` | `default` |
| `function` | `read`, `write`, `writeXLSX`, `writeFile`, `set_fs`, `readFile`, `writeFileAsync`, `writeFileXLSX`, `parse_xlscfb`, `parse_zip` |
| `function` | `set_cptable` |
| `interface` | `CellFillColor`, `CellFill`, `XlsbStringRun`, `CellHyperlink`, `RowLayout`, `ColumnLayout`, `SheetMargins`, `SheetProtection`, `Worksheet`, `DefinedName` |
| `interface` | `LoadedWorkbookMetadata`, `CalculationChainEntry`, `ZipFileEntry`, `Workbook`, `DelimitedReadOptions`, `SelectedWorkbook`, `DenseWorksheet`, `DenseWorkbook`, `SheetNamesWorkbook`, `PropertiesWorkbook` |
| `interface` | `CsvWriteOptions`, `HtmlWriteOptions`, `BinarySheetWriteOptions`, `OdsWriteOptions`, `XlsbWriteOptions`, `XlsxWriteOptions`, `SheetJsFileSystem`, `CellAddress`, `Range`, `SheetJsonOptions` |
| `interface` | `UtilityCell`, `ArraySheetOptions`, `JsonSheetOptions`, `UtilityWorksheet`, `JsonSource`, `DraftDocumentProperties`, `UtilityWorkbook`, `SheetCsvOptions`, `SheetHtmlOptions`, `TableReadOptions` |
| `interface` | `ZipContainerEntry`, `CodepageTable` |
| `type` | `Cell`, `ByteInput`, `SheetSelection`, `DocumentProperty`, `SpreadsheetMlWriteOptions`, `XmlWorkbookFormat`, `ArrayCell`, `ZipContainer` |
| `namespace` | `utils`, `SSF`, `stream` |
| `CFB properties` | `version`, `find`, `parse`, `read`, `write`, `writeFile`, `utils` |
| `CFB.utils` | `cfb_new()`, `cfb_add()`, `prep_blob()`, `use_zlib()`, `_deflateRaw()`, `_inflateRaw()` |
| `CFB.utils properties` | `consts` |
| `default properties` | `CFB` |
| `CellFillColor properties` | `rgb`, `raw_rgb`, `theme`, `tint`, `indexed` |
| `CellFill properties` | `patternType`, `fgColor`, `bgColor` |
| `XlsbStringRun properties` | `ich`, `ifnt` |
| `CellHyperlink properties` | `Target`, `Tooltip`, `display`, `ref`, `location`, `Rel`, `id`, `uid` |
| `CellHyperlink.Rel properties` | `Target`, `TargetMode`, `Type`, `Id` |
| `RowLayout properties` | `hpt`, `hpx`, `hidden`, `level` |
| `ColumnLayout properties` | `DBF`, `width`, `wpx`, `wch`, `MDW`, `hidden`, `level`, `outlineLevel`, `outlinelevel`, `customwidth` |
| `ColumnLayout properties` | `style`, `bestFit`, `bestfit`, `collapsed`, `phonetic` |
| `ColumnLayout.DBF properties` | `name`, `type`, `len`, `dec`, `offset` |
| `SheetMargins properties` | `left`, `right`, `top`, `bottom`, `header`, `footer` |
| `SheetProtection properties` | `password`, `objects`, `scenarios`, `formatCells`, `formatColumns`, `formatRows`, `insertColumns`, `insertRows`, `insertHyperlinks`, `deleteColumns` |
| `SheetProtection properties` | `deleteRows`, `selectLockedCells`, `sort`, `autoFilter`, `pivotTables`, `selectUnlockedCells` |
| `Worksheet properties` | `'!ref'`, `'!fullref'`, `'!autofilter'`, `'!merges'`, `'!margins'`, `'!protect'`, `'!rows'`, `'!cols'` |
| `Worksheet.'!autofilter' properties` | `ref` |
| `DefinedName properties` | `Name`, `Ref`, `Sheet`, `Comment` |
| `LoadedWorkbookMetadata properties` | `Names`, `WBProps`, `Views`, `WBView`, `Sheets`, `xmlns`, `AppVersion`, `CalcPr` |
| `LoadedWorkbookMetadata.WBProps properties` | `date1904`, `CodeName`, `filterPrivacy`, `defaultThemeVersion` |
| `CalculationChainEntry properties` | `i`, `r`, `a`, `l`, `s`, `t` |
| `ZipFileEntry properties` | `name`, `type`, `content`, `size`, `mt` |
| `Workbook properties` | `Workbook`, `SheetNames`, `Sheets`, `bookType`, `keys`, `files`, `cfb`, `Deps`, `vbaraw`, `Props` |
| `Workbook properties` | `Custprops` |
| `DelimitedReadOptions properties` | `cellFormula`, `sheetStubs`, `type`, `codepage`, `PRN`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `raw` |
| `DelimitedReadOptions properties` | `dense`, `FS`, `sheets`, `cellText`, `sheetRows` |
| `SelectedWorkbook properties` | `Workbook`, `SheetNames`, `Sheets`, `bookType`, `keys`, `files`, `cfb`, `Deps`, `vbaraw`, `Props` |
| `SelectedWorkbook properties` | `Custprops` |
| `DenseWorksheet properties` | `'!ref'`, `'!fullref'`, `'!autofilter'`, `'!merges'`, `'!margins'`, `'!protect'`, `'!rows'`, `'!cols'`, `'!data'` |
| `DenseWorksheet.'!autofilter' properties` | `ref` |
| `DenseWorkbook properties` | `Workbook`, `SheetNames`, `Sheets`, `bookType`, `keys`, `files`, `cfb`, `Deps`, `vbaraw`, `Props` |
| `DenseWorkbook properties` | `Custprops` |
| `SheetNamesWorkbook properties` | `cfb`, `Workbook`, `SheetNames` |
| `PropertiesWorkbook properties` | `cfb`, `Props`, `Custprops` |
| `CsvWriteOptions properties` | `codepage`, `sheet`, `dateNF`, `FS`, `RS`, `skipHidden`, `blankrows`, `strip`, `forceQuotes`, `rawNumbers` |
| `HtmlWriteOptions properties` | `codepage`, `sheet`, `id`, `editable`, `header`, `footer` |
| `BinarySheetWriteOptions properties` | `bookType`, `bookSST`, `WTF`, `sheet`, `codepage` |
| `OdsWriteOptions properties` | `bookType`, `compression` |
| `XlsbWriteOptions properties` | `bookType`, `compression`, `bookSST`, `Props` |
| `XlsxWriteOptions properties` | `codepage`, `cellDates`, `themeXLSX`, `bookSST`, `ignoreEC`, `compression`, `Props`, `cellStyles`, `sheetStubs` |
| `SheetJsFileSystem` | `readFileSync()`, `writeFileSync()`, `writeFile()` |
| `CellAddress properties` | `r`, `c` |
| `Range properties` | `s`, `e` |
| `SheetJsonOptions properties` | `dateNF`, `header`, `range`, `raw`, `rawNumbers`, `defval`, `blankrows`, `skipHidden`, `UTC` |
| `UtilityCell properties` | `l`, `s`, `t`, `v`, `w`, `z`, `f`, `F` |
| `ArraySheetOptions properties` | `origin`, `dense`, `dateNF`, `cellDates`, `sheetStubs`, `nullError`, `UTC`, `date1904` |
| `JsonSheetOptions properties` | `header`, `skipHeader`, `dateNF`, `origin`, `dense`, `cellDates`, `nullError`, `UTC` |
| `UtilityWorksheet properties` | `'!ref'`, `'!autofilter'`, `'!merges'`, `'!margins'`, `'!protect'`, `'!data'`, `'!rows'`, `'!cols'` |
| `UtilityWorksheet.'!autofilter' properties` | `ref` |
| `JsonSource properties` | `'!ref'`, `'!autofilter'`, `'!merges'`, `'!margins'`, `'!protect'`, `'!data'`, `'!rows'`, `'!cols'` |
| `JsonSource.'!autofilter' properties` | `ref` |
| `DraftDocumentProperties properties` | `Author`, `Title`, `Subject`, `Comments`, `Identifier`, `Language`, `Keywords`, `Category`, `LastAuthor`, `RevNumber` |
| `DraftDocumentProperties properties` | `Version`, `ContentStatus`, `CreatedDate`, `ModifiedDate`, `LastPrinted`, `Company`, `Manager` |
| `UtilityWorkbook properties` | `bookType`, `Props`, `Custprops`, `Workbook`, `SheetNames`, `Sheets` |
| `SheetCsvOptions properties` | `dateNF`, `FS`, `RS`, `skipHidden`, `blankrows`, `strip`, `forceQuotes`, `rawNumbers`, `type` |
| `SheetHtmlOptions properties` | `id`, `editable`, `header`, `footer` |
| `TableReadOptions properties` | `cellDates`, `cellNF`, `dateNF`, `UTC`, `raw`, `dense`, `display`, `sheetRows`, `origin`, `sheet` |
| `utils` | `table_to_sheet`, `table_to_book`, `sheet_add_dom`, `sheet_to_html`, `book_set_sheet_visibility`, `sheet_new`, `sheet_get_cell`, `sheet_set_array_formula`, `cell_add_comment`, `cell_set_hyperlink` |
| `utils` | `cell_set_internal_link`, `cell_set_number_format`, `format_cell`, `sheet_to_csv`, `sheet_to_txt`, `sheet_to_formulae`, `book_new`, `book_append_sheet`, `json_to_sheet`, `sheet_add_json` |
| `utils` | `aoa_to_sheet`, `sheet_add_aoa`, `sheet_to_json`, `encode_row`, `decode_row`, `encode_col`, `decode_col`, `encode_cell`, `decode_cell`, `encode_range` |
| `utils` | `decode_range`, `split_cell`, `consts`, `sheet_to_row_object_array` |
| `utils.consts properties` | `SHEET_VISIBLE`, `SHEET_HIDDEN`, `SHEET_VERY_HIDDEN` |
| `SSF` | `get_table`, `load`, `load_table`, `is_date`, `parse_date_code`, `format`, `_table` |
| `stream` | `set_readable`, `to_xlml`, `to_csv`, `to_html`, `to_json`, `Readable`, `ReadableOptions` |
| `stream.Readable` | `push()`, `destroy()` |
| `ZipContainerEntry properties` | `content`, `type`, `dir` |
| `ZipContainerEntry` | `asUint8Array()`, `asNodeBuffer()`, `asBinary()` |
| `CodepageTable properties` | `utils` |
| `CodepageTable.utils` | `decode()`, `encode()` |

| API | Named option types | Inline option keys across overloads |
| --- | --- | --- |
| `CFB.utils.cfb_new` | — | `root`, `CLSID` |
| `CFB.utils.cfb_add` | — | `CLSID`, `ct`, `mt` |
| `read` | `DelimitedReadOptions`, `FileReadOptions` | `type`, `bookProps`, `bookSheets`, `cellStyles`, `raw`, `FS`, `PRN`, `codepage`, `bookVBA`, `bookDeps`, `bookFiles`, `WTF`, `sheets`, `sheetRows`, `cellNF`, `cellText`, `cellDates`, `sheetStubs`, `nodim`, `cellFormula`, `cellHTML`, `xlfn`, `dateNF`, `dense` |
| `write` | `SpreadsheetMlWriteOptions`, `BinarySheetWriteOptions`, `OdsWriteOptions`, `XlsbWriteOptions`, `TextWriteOptions`, `XlsxWriteOptions` | `type`, `file`, `bookType` |
| `writeXLSX` | `XlsxWriteOptions` | `type`, `file`, `bookType` |
| `writeFile` | `SpreadsheetMlWriteOptions`, `OdsWriteOptions`, `XlsbWriteOptions`, `BinarySheetWriteOptions`, `XlsxWriteOptions`, `CsvWriteOptions`, `HtmlWriteOptions` | `Props`, `bookType`, `sheet`, `codepage` |
| `readFile` | `FileReadOptions` | `bookProps`, `bookSheets`, `dense`, `sheets` |
| `writeFileAsync` | `AsyncFileOptions` | — |
| `writeFileXLSX` | `XlsxWriteOptions` | `bookType` |
| `parse_xlscfb` | `BiffReadOptions` | `bookProps`, `bookSheets`, `dense`, `sheets` |
| `parse_zip` | `ZipReadOptions` | `bookProps`, `bookSheets`, `dense`, `sheets` |
| `utils.table_to_sheet` | `TableReadOptions` | — |
| `utils.table_to_book` | `TableReadOptions` | — |
| `utils.sheet_add_dom` | `TableReadOptions` | — |
| `utils.sheet_to_html` | `SheetHtmlOptions` | — |
| `utils.sheet_new` | — | `dense` |
| `utils.format_cell` | — | `dateNF` |
| `utils.sheet_to_csv` | `SheetCsvOptions` | — |
| `utils.sheet_to_txt` | `SheetCsvOptions` | — |
| `utils.sheet_to_formulae` | — | `values` |
| `utils.json_to_sheet` | `JsonSheetOptions` | — |
| `utils.sheet_add_json` | `JsonSheetOptions` | — |
| `utils.aoa_to_sheet` | `ArraySheetOptions` | — |
| `utils.sheet_add_aoa` | `ArraySheetOptions` | — |
| `utils.sheet_to_json` | `SheetJsonOptions` | `header` |
| `SSF.parse_date_code` | — | `date1904` |
| `SSF.format` | — | `date1904`, `dateNF`, `table` |
| `stream.to_xlml` | — | `stride`, `Props` |
| `stream.to_csv` | `SheetCsvOptions` | — |
| `stream.to_html` | `SheetHtmlOptions` | — |
| `stream.to_json` | `SheetJsonOptions` | — |

#### Node.js declarations

These rows show Node.js additions and overrides. Shared names can have different signatures in Node.js.

| Export kind or owner | Names (overloads grouped) |
| --- | --- |
| `namespace` | `stream` |
| `export` | `default` |
| `stream` | `set_readable`, `to_xlml`, `to_csv`, `to_html`, `to_json`, `Readable`, `ReadableOptions` |
| `default properties` | `stream`, `CFB` |

| API | Named option types | Inline option keys across overloads |
| --- | --- | --- |
| `stream.to_xlml` | — | `stride`, `Props` |
| `stream.to_csv` | `SheetCsvOptions` | — |
| `stream.to_html` | `SheetHtmlOptions` | — |
| `stream.to_json` | `SheetJsonOptions` | — |

#### Book types

Read rows list accepted keys. Some keys apply only to specific inputs. Book type rows show literals declared directly on each type. Read results may omit the input format. Rows marked “no effect” list keys accepted without effect for that format. See the contracts below for other options.

| Direction | Format or declaration | Keys or values |
| --- | --- | --- |
| Read | XLSX | `type`, `sheets`, `bookSheets`, `bookProps`, `bookVBA`, `bookDeps`, `bookFiles`, `sheetRows`, `dense`, `cellNF`, `cellText`, `cellDates`, `sheetStubs`, `nodim`, `cellStyles`, `cellFormula`, `cellHTML`, `xlfn`, `dateNF`, `codepage`, `WTF` |
| Read (no effect) | XLSX | `raw`, `password`, `PRN`, `FS`, `UTC` |
| Read | XLSB | `type`, `sheets`, `bookSheets`, `dense`, `sheetRows`, `sheetStubs`, `cellDates`, `cellNF`, `cellText`, `cellFormula`, `cellStyles`, `codepage`, `nodim`, `cellHTML`, `bookFiles`, `bookVBA`, `bookProps`, `bookDeps`, `dateNF`, `xlfn`, `WTF` |
| Read (no effect) | XLSB | `raw`, `password`, `PRN`, `FS`, `UTC` |
| Read | compound XLS (BIFF5/8) | `type`, `sheets`, `bookSheets`, `dense`, `sheetRows`, `sheetStubs`, `cellDates`, `cellNF`, `cellText`, `cellFormula`, `cellStyles`, `codepage`, `dateNF`, `bookFiles`, `bookProps`, `cellHTML`, `WTF`, `xlfn`, `raw` |
| Read | early BIFF (BIFF2/3/4) | `type`, `dense`, `sheetRows`, `sheetStubs`, `cellDates`, `cellNF`, `cellText`, `codepage`, `dateNF`, `cellHTML`, `WTF` |
| Read (no effect) | early BIFF (BIFF2/3/4) | `raw` |
| Read | Lotus WK1/WK3 | `type`, `dense`, `cellDates`, `dateNF`, `codepage`, `sheetRows`, `cellFormula`, `WTF` |
| Read (no effect) | Lotus WK1/WK3 | `raw` |
| Read | DBF | `type`, `sheetRows`, `dense`, `cellDates`, `cellText`, `dateNF`, `codepage`, `UTC`, `sheetStubs`, `WTF` |
| Read (no effect) | DBF | `raw` |
| Read | XLSM | `type`, `sheets`, `bookSheets`, `bookProps`, `bookVBA`, `bookDeps`, `bookFiles`, `sheetRows`, `dense`, `cellNF`, `cellText`, `cellDates`, `sheetStubs`, `nodim`, `cellStyles`, `cellFormula`, `cellHTML`, `xlfn`, `dateNF`, `codepage`, `WTF` |
| Read (no effect) | XLSM | `raw`, `password`, `PRN`, `FS`, `UTC` |
| Read | XLAM | `type`, `sheets`, `bookSheets`, `bookProps`, `bookVBA`, `bookDeps`, `bookFiles`, `sheetRows`, `dense`, `cellNF`, `cellText`, `cellDates`, `sheetStubs`, `nodim`, `cellStyles`, `cellFormula`, `cellHTML`, `xlfn`, `dateNF`, `codepage`, `WTF` |
| Read (no effect) | XLAM | `raw`, `password`, `PRN`, `FS`, `UTC` |
| Read | CSV | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs` |
| Read | TXT | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs` |
| Read | PRN | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs` |
| Read | HTML | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs` |
| Read | DIF | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs` |
| Read | SYLK | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs` |
| Read | ETH | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs` |
| Read | RTF | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs` |
| Read | XLML | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs`, `bookProps`, `bookSheets`, `cellStyles`, `sheets` |
| Read | FODS | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs`, `sheets`, `bookProps`, `bookSheets` |
| Read | ODS | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs`, `sheets`, `bookProps`, `bookSheets` |
| Read result | `LoadedDocumentProperties` (internal, not importable) | `xlsx`, `xlsb` |
| Write book type | `TextWriteOptions` (internal, not importable) | `csv`, `txt`, `html`, `htm`, `prn`, `dif`, `sylk`, `slk`, `eth`, `rtf` |
| Write book type | `SpreadsheetMlWriteOptions` | `xml`, `xlml`, `fods` |
| Write book type | `BinarySheetWriteOptions` | `dbf`, `wk1`, `wk3`, `biff2`, `biff3`, `biff4`, `biff5`, `biff8`, `xls`, `xla` |
| Write book type | `OdsWriteOptions` | `ods` |
| Write book type | `XlsbWriteOptions` | `xlsb` |
| Write book type | `XmlWorkbookFormat` | `xlsx`, `xlsm`, `xlam` |
| Write book type | `AsyncFileOptions` (internal, not importable) | `socialcalc` |
| Read result | `UtilityWorkbook` | `html`, `xlml`, `dif`, `sylk`, `rtf`, `fods`, `ods` |
| Write (no effect) | xlsx / xlsm / xlam | `sheet`, `WTF`, `numbers`, `bookVBA`, `FS`, `RS` |
| Write (no effect) | xlsb | `sheet`, `WTF`, `cellDates`, `cellStyles`, `sheetStubs`, `numbers`, `codepage`, `bookVBA`, `FS`, `RS` |
| Write (no effect) | ods | `sheet`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `codepage`, `bookVBA`, `FS`, `RS` |
| Write (no effect) | fods | `sheet`, `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA`, `FS`, `RS`, `codepage` |
| Write (no effect) | xlml / xml | `sheet`, `compression`, `bookSST`, `cellDates`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA`, `FS`, `RS`, `codepage` |
| Write (no effect) | csv / txt | `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA` |
| Write (no effect) | html, prn, dif, sylk / slk, eth, rtf, dbf, wk1, wk3 | `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA`, `FS`, `RS` |
| Write (no effect) | biff5 / biff8 / xls / xla | `sheet`, `compression`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `numbers`, `password`, `bookVBA`, `FS`, `RS` |
| Write (no effect) | biff2 / biff3 / biff4 | `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `numbers`, `password`, `bookVBA`, `FS`, `RS` |
| `writeAliases` | `htm` | → `html` |
| `asyncWriteAliases` | `socialcalc` | → `eth` |
| Write output type | `xlsx` | `array`, `buffer`, `base64`, `binary` |
| Write output type | `xlsb` | `array`, `buffer`, `base64`, `binary` |
| Write output type | `ods` | `array`, `buffer`, `base64`, `binary` |
| Write output type | `fods` | `array`, `buffer`, `base64`, `binary`, `string` |
| Write output type | `xlml` | `array`, `buffer`, `base64`, `binary`, `string` |
| Write output type | `text` | `array`, `buffer`, `base64`, `binary`, `string` |
| Write output type | `binarySheet` | `array`, `buffer`, `base64`, `binary` |

#### Option and input contracts

These are validation rule names. Indented rows add variant-specific keys. A listed key can have value restrictions. The unknown-key column covers checks made by that contract. A dash means no check is listed here. An arrow refers to the parent contract.

| Contract or variant | Keys checked | Unknown key | Value or descriptor errors |
| --- | --- | --- | --- |
| `checkedZipEntryName` | — | — | `INVALID_INPUT` |
| `writeFileOptionFields` | `type`, `file` | — | `UNSUPPORTED_OPTIONS` |
| `asyncFileOptionFields` | `bookType` | — | `UNSUPPORTED_OPTIONS` |
| `checkedMergeList` | — | — | `INVALID_VALUE` |
| `validateWorksheetRowLayout` | `hidden`, `level`, `hpt`, `hpx` | `UNSUPPORTED_STRUCTURE` | — |
| `validateWorksheetColumnLayout` | `hidden`, `level`, `DBF`, `outlineLevel`, `outlinelevel`, `customwidth`, `style`, `bestFit`, `bestfit`, `collapsed`, `phonetic`, `width`, `wpx`, `wch`, `MDW` | `UNSUPPORTED_STRUCTURE` | — |
| `checkedWorkbookViews` | — | — | `UNSUPPORTED_STRUCTURE` |
| `xlsxWorkbookViewSettings` | `RTL`, `zoom` | `UNSUPPORTED_STRUCTURE` | `INVALID_VALUE` |
| `workbookDateSystemSettings` | `date1904`, `allowRefreshQuery`, `autoCompressPictures`, `backupFile`, `checkCompatibility`, `CodeName`, `defaultThemeVersion`, `filterPrivacy`, `hidePivotFieldList`, `promptedSolutions`, `publishItems`, `refreshAllConnections`, `saveExternalLinkValues`, `showBorderUnselectedTables`, `showInkAnnotation`, `showObjects`, `showPivotChartFilter`, `updateLinks` | `UNSUPPORTED_STRUCTURE` | `INVALID_VALUE`, `UNSUPPORTED_STRUCTURE` |
| `worksheetPrintMarginPatch` | `left`, `right`, `top`, `bottom`, `header`, `footer` | `INVALID_VALUE` | `INVALID_VALUE` |
| `worksheetAutofilterSettings` | `ref` | `INVALID_VALUE` | `INVALID_VALUE` |
| `checkedAsyncFileCallback` | — | — | `INVALID_VALUE` |
| `checkedDownloadFilename` | — | — | `INVALID_INPUT` |
| `checkedLegacyComments` | — | — | `UNSUPPORTED_CELL` |
| `xlsxCellCommentSettings` | `a`, `t`, `r`, `h`, `T` | `INVALID_VALUE` | `INVALID_VALUE`, `UNSUPPORTED_CELL` |
| `xlsxCellHyperlinkSettings` | `Target`, `Tooltip`, `display`, `ref`, `id`, `location`, `Rel`, `uid` | `INVALID_VALUE` | `INVALID_VALUE` |
| `xlsxDefinedNameSettings` | `Name`, `Ref`, `Sheet`, `Comment` | — | `INVALID_VALUE` |
| `sheetArrayInputSettings` | `dense`, `origin`, `dateNF`, `cellDates`, `nullError`, `UTC`, `sheetStubs`, `date1904` | — | — |
| `sheetJsonInputSettings` | `dense`, `origin`, `dateNF`, `cellDates`, `nullError`, `UTC`, `header`, `skipHeader` | — | — |
| `sheetDomSettings` | `origin`, `sheetRows`, `display`, `raw`, `cellDates`, `UTC`, `dateNF`, `cellText` | — | — |
| `sheetHtmlSettings` | `header`, `footer`, `id`, `editable` | — | — |
| `sheetNewSettings` | `dense` | — | — |
| `sheetFormulaSettings` | `values` | — | — |
| `sheetArrayFormulaSettings` | `formula`, `dynamic` | — | `INVALID_VALUE` |
| `sheetJsonSettings` | `range`, `header`, `skipHidden`, `defval`, `blankrows`, `rawNumbers`, `UTC` | — | — |
| `sheetCsvSettings` | `FS`, `RS`, `skipHidden`, `blankrows`, `strip`, `forceQuotes`, `rawNumbers`, `dateNF`, `date1904` | — | — |
| `readInputSettings` | `codepage`, `type` | — | `UNSUPPORTED_OPTIONS` |
| `textReadSettings` | `type`, `raw`, `dense`, `FS`, `cellText`, `sheetRows`, `WTF`, `cellDates`, `cellNF`, `dateNF`, `UTC`, `PRN`, `codepage`, `cellFormula`, `sheetStubs` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| ↳ `spreadsheetMl` | `bookProps`, `bookSheets`, `cellStyles`, `sheets` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `openDocument` | `sheets`, `bookProps`, `bookSheets` | `UNSUPPORTED_OPTIONS` | ↑ |
| `textWriteSettings` | `bookType`, `sheet`, `codepage` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| ↳ `csv`, `txt` | `FS`, `RS`, `skipHidden`, `blankrows`, `strip`, `forceQuotes`, `rawNumbers`, `dateNF`, `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA`, `type` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `csv:file`, `txt:file` | `FS`, `RS`, `skipHidden`, `blankrows`, `strip`, `forceQuotes`, `rawNumbers`, `dateNF`, `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `html` | `header`, `footer`, `id`, `editable`, `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA`, `FS`, `RS`, `type` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `html:file` | `header`, `footer`, `id`, `editable`, `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA`, `FS`, `RS` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `biff5`, `biff8`, `xls`, `xla` | `bookSST`, `WTF`, `compression`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `numbers`, `password`, `bookVBA`, `FS`, `RS`, `type` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `biff5:file`, `biff8:file`, `xls:file`, `xla:file` | `bookSST`, `WTF`, `compression`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `numbers`, `password`, `bookVBA`, `FS`, `RS` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `biff2`, `biff3`, `biff4` | `WTF`, `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `numbers`, `password`, `bookVBA`, `FS`, `RS`, `type` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `biff2:file`, `biff3:file`, `biff4:file` | `WTF`, `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `numbers`, `password`, `bookVBA`, `FS`, `RS` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `prn`, `dif`, `sylk`, `slk`, `eth`, `rtf`, `dbf`, `wk1`, `wk3` | `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA`, `FS`, `RS`, `type` | `UNSUPPORTED_OPTIONS` | ↑ |
| ↳ `prn:file`, `dif:file`, `sylk:file`, `slk:file`, `eth:file`, `rtf:file`, `dbf:file`, `wk1:file`, `wk3:file` | `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA`, `FS`, `RS` | `UNSUPPORTED_OPTIONS` | ↑ |
| `xlsbReadSettings` | `type`, `sheets`, `bookSheets`, `dense`, `sheetRows`, `sheetStubs`, `cellDates`, `cellNF`, `cellText`, `cellFormula`, `cellStyles`, `codepage`, `nodim`, `cellHTML`, `bookFiles`, `bookVBA`, `bookProps`, `bookDeps`, `dateNF`, `xlfn`, `raw`, `password`, `PRN`, `FS`, `UTC`, `WTF` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `compoundReadSettings` | `type`, `sheets`, `bookSheets`, `dense`, `sheetRows`, `sheetStubs`, `cellDates`, `cellNF`, `cellText`, `cellFormula`, `cellStyles`, `codepage`, `dateNF`, `bookFiles`, `bookProps`, `cellHTML`, `WTF`, `xlfn`, `raw` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `earlyBiffReadSettings` | `type`, `dense`, `sheetRows`, `sheetStubs`, `cellDates`, `cellNF`, `cellText`, `codepage`, `dateNF`, `cellHTML`, `raw`, `WTF` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `lotusReadSettings` | `type`, `dense`, `cellDates`, `dateNF`, `codepage`, `sheetRows`, `cellFormula`, `raw`, `WTF` | `UNSUPPORTED_OPTIONS` | — |
| `dbfReadSettings` | `type`, `sheetRows`, `dense`, `cellDates`, `cellText`, `dateNF`, `codepage`, `UTC`, `sheetStubs`, `raw`, `WTF` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `xlsxReadSettings` | `type`, `sheets`, `bookSheets`, `bookProps`, `bookVBA`, `bookDeps`, `bookFiles`, `sheetRows`, `dense`, `cellNF`, `cellText`, `cellDates`, `sheetStubs`, `nodim`, `cellStyles`, `cellFormula`, `cellHTML`, `xlfn`, `dateNF`, `codepage`, `raw`, `password`, `PRN`, `FS`, `UTC`, `WTF` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `xlsxWriteSettings` | `cellStyles`, `sheetStubs`, `compression`, `ignoreEC`, `bookSST`, `cellDates`, `themeXLSX`, `codepage`, `Props`, `sheet`, `WTF`, `numbers`, `bookVBA`, `FS`, `RS` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `odsWriteSettings` | `compression`, `sheet`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `codepage`, `bookVBA`, `FS`, `RS` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |
| `fodsWriteSettings` | `sheet`, `compression`, `bookSST`, `cellDates`, `Props`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA`, `FS`, `RS`, `codepage` | `UNSUPPORTED_OPTIONS` | — |
| `xlmlWriteSettings` | `Props`, `sheet`, `compression`, `bookSST`, `cellDates`, `cellStyles`, `sheetStubs`, `ignoreEC`, `themeXLSX`, `WTF`, `numbers`, `password`, `bookVBA`, `FS`, `RS`, `codepage` | `UNSUPPORTED_OPTIONS` | — |
| `xlmlStreamSettings` | `stride` | — | `INVALID_VALUE` |
| `xlsbWriteSettings` | `compression`, `bookSST`, `Props`, `sheet`, `WTF`, `cellDates`, `cellStyles`, `sheetStubs`, `numbers`, `codepage`, `bookVBA`, `FS`, `RS` | `UNSUPPORTED_OPTIONS` | `UNSUPPORTED_OPTIONS` |

</details>
<!-- compat-table:end -->

## Declare JS input options

Add API input fields to `exceljs-option-contracts.mjs` or
`sheetjs-option-contracts.mjs`. For example, the ExcelJS streaming reader's
`worksheets` option uses `type: 'enum'`, `presence: 'optional'`, a list of
`choices` and `default: 'emit'`. For strings, use `unicodeString` when an
empty string is valid and `nonemptyUnicodeString` when it is invalid.
These types reject unpaired surrogates. Optional fields allow
`undefined`. The declared string and enum types reject `null` unless it
appears in an enum's choices. For ZIP options, `store` uses
`type: 'boolean'` and `level` uses `type: 'integer'` with an inclusive
`range: [-1, 9]`.

Field declarations validate values after the contract's input-reading
rules and defaults run. For example, the streaming reader uses
`ownDataProperties` to read only own data properties. Keep validation
that needs workbook state, such as resolving worksheet references, in Rust.

A field's `when` can depend on earlier own data fields. For example, the
ExcelJS color contract checks `tint` only when `argb` is absent and
`theme` is defined. An array of conditions requires all conditions to match.

For SheetJS XLSX reads, add options to `xlsxReadOptions`. Each entry
holds its validation rule and default. Use `projection: {}` to pass a
normalized option through to worksheet settings under the same name.
Boolean projections can specify `trueWhen` and `alsoEnabledBy`. XLSB
projections can specify `rustField` to name a field expected by Rust.
List each projected option in the corresponding projection order to
preserve the order of option reads. For workbook resources, declare
`workbookResource.output` and `workbookResource.disabledBy`. For
example, `bookVBA` requests `vba` unless `bookSheets` is enabled. Add
validated XLSX fields to `xlsxReadValidationOrder` to give them an
explicit position in error precedence.

Regenerate both adapters with
`node packages/xlsx/generate-sheetjs-options.mjs`. Append `--check` to
verify that the committed generated files match the declarations.

Generate a Markdown reference for the declared contracts with
`node packages/xlsx/generate-sheetjs-options.mjs --reference`. Search
the output by format under `SheetJS read(data, options)` to find the
option tables. The tables describe rules declared in the DSL, including
format-specific checks. Search by generated helper name for expanded option
lists, validation and fallback rules, and Rust projection inputs. Use
the public API definitions for function signatures and overloads.

## Build and verify

With Node 26 and Python 3 installed, install the Rust
`wasm32-unknown-unknown` target and wasm-bindgen CLI 0.2.130. Run
`bash packages/xlsx/test/ci-node.sh` from the repository root for the
same Node checks that CI runs. The script builds the Wasm package, packs
and installs it in a temporary npm project, prepares fixture files, and
runs the packed Node ESM and source JS contract tests. It removes the
temporary project on exit.

For a build alone, run `bash packages/xlsx/build.sh`. Serve the repository
root over HTTP and open `/packages/xlsx/test/browser.html` for the native
ESM smoke test.

With Node 24, run `bash packages/xlsx/test/ci-browser.sh` from the repository root to
verify the distribution in Chromium and Firefox. The script uses `curl` to
download SheetJS CE 0.20.3 from the SheetJS CDN and checks its SHA-512
digest with `sha512sum` before installation. In a temporary directory,
`npm ci --ignore-scripts` installs the dependencies locked in
`test/browser-project/`, including the verified local SheetJS tarball.
The script then builds and installs the adapter tarball with `--no-save`
to keep it out of the lockfile. It generates fixtures, checks
production bundles and tree shaking with webpack 5.113.0, and checks both
NodeNext and browser imports with TypeScript 5.9.3. It serves the project
on a local port and compares the adapters with ExcelJS 4.4.0 and SheetJS
CE 0.20.3. The project is removed on exit.

By default, `npx playwright install --with-deps chromium firefox` uses
sudo and apt on Ubuntu to install system dependencies. Playwright 1.58.2
fails on Ubuntu 26.04, so CI uses Ubuntu 24.04. If the system dependencies
are already installed, set `OOXML_SKIP_PLAYWRIGHT_DEPS=1` to install only
the browsers. On Ubuntu 26.04 x86-64, also select the Ubuntu 24.04 builds
as a local workaround:

```sh
OOXML_SKIP_PLAYWRIGHT_DEPS=1 PLAYWRIGHT_HOST_PLATFORM_OVERRIDE=ubuntu24.04-x64 \
  bash packages/xlsx/test/ci-browser.sh
```

On Linux, the browser cache remains in `~/.cache/ms-playwright` by default
after the temporary project is removed. To use a custom executable, set
`OOXML_BROWSER_BINARY` to its path when running `run-distribution.mjs` for
one engine. Leave it unset for `ci-browser.sh`, which runs both engines.

## Characteristic fixtures

Generate fixtures with `python3 -I packages/xlsx/test/make-fixtures.py
<scratch>/fixtures`. Build the Wasm crate with `--all-features`
and generate wasm-bindgen output under `<scratch>/wasm`. Copy `src` and
`test` to the same scratch directory and open `/test/properties.html`
through an HTTP server. The fault-injection artifact is separate from the
normal package build. Use `run-properties.mjs` from the scratch Playwright
project to save outputs for `check-parts.py`. Run it with a final `mutation`
argument to verify the failure test catches premature publication.
Use `run-staging.mjs` against that same scratch server to measure the
byte-snapshot and Rust-held staging paths in fresh browser documents.
Pass a sample count after the server URL to alternate the order of the
two paths across repeated measurements.

## Reference differences verified so far

The SheetJS adapter infers a display range when dimension is absent and
exposes stored cells outside an undersized dimension. The existing edit
bounds still apply to the newly visible cells. Dates outside those bounds
retain their stored representation when a write specifies `cellDates`.
On sheets without a usable dimension, single-cell links expose blank
cells. Multi-cell links add blank cells only inside the display range
before link expansion and within `sheetRows`, including with `nodim`.
The adapter keeps `!ref` and the edit bounds. SheetJS CE 0.20.3 can
expose link stubs outside these bounds. The adapter keeps its existing
external-link metadata fields and decodes XML entities in attributes
where the reference can expose their XML spelling.
The XLSX hyperlink range projection refuses reads over 1,048,576
assignments per sheet after clipping. The budget includes overlapping
assignments and applies to declared dimensions and `nodim`.
The adapter counts explicit
rows when inferring the range, including leading self-closing rows that
SheetJS CE 0.20.3 can skip. ExcelJS 4.4.0 keeps old cell objects readable
after a successful reload. The adapter reports a stale handle to avoid
applying edits to an obsolete workbook.

## Baseline measurements

One local run with webpack 5.113.0 produced the following raw and gzip
sizes. Both adapters shared one 8,510,679-byte Wasm asset (2,380,349 bytes
gzip).

| JS bundle | Raw bytes | Gzip bytes |
| --- | ---: | ---: |
| ExcelJS only | 333,878 | 74,702 |
| SheetJS only | 380,951 | 106,592 |
| Both | 614,128 | 166,937 |

| Browser | Fixture | Initialization ms | ExcelJS load / 10 setters / save ms | SheetJS load and projection / save ms | Wasm linear-memory high water |
| --- | --- | ---: | ---: | ---: | ---: |
| Chromium 158.0.8127.18 | 4,580 bytes | 13.9 | 1.2 / 6.6 / <0.1 | 1.1 / 1.0 | 1,769,472 bytes |
| Chromium 158.0.8127.18 | 26,165 bytes | 11.5 | 8.6 / 94.2 / <0.1 | 21.2 / 11.8 | 3,014,656 bytes |
| Firefox 146.0.1 | 4,580 bytes | 47 | 3 / 35 / <1 | 4 / 4 | 1,769,472 bytes |
| Firefox 146.0.1 | 26,165 bytes | 50 | 86 / 943 / <1 | 183 / 98 | 3,014,656 bytes |

The sparse fixture has two worksheets and 4,004 stored numeric cells. The
ExcelJS setter figures include reloading and serializing each candidate.
Memory is Wasm linear memory measured at the end of the run. JS heap and
browser-process overhead are outside this measurement.

Same-origin loading passed with `script-src 'self' 'wasm-unsafe-eval'` and
`connect-src 'self'`, plus a nonce for the probe page's inline loader.

### Rust staging comparison

The comparison candidate keeps the committed bytes in Rust. Both paths still
serialize to validate a setter before publishing its result. In one isolated
run against the 26,165-byte sparse fixture, ten setters took 95.3 ms with the
baseline and 91.4 ms with the candidate in Chromium. In Firefox the times
were 936 ms and 994 ms respectively. The candidate's Wasm memory high water
was 2,949,120 bytes versus 3,014,656 bytes for the baseline. Successful edits
produced identical committed bytes in the fixture test. The candidate also
retained the previous read view and committed bytes across fault injection.
The distributed adapters use the baseline due to the mixed timing results.


Delimited and HTML text reads can infer common numeric date and time patterns.
`cellDates` selects Date objects, `cellNF` exposes the date number format,
and `UTC: false` uses the local timezone.


Use `PRN: true` to read fixed-width text when a delimiter is absent.
Use `bookType: 'prn'` to export a worksheet as fixed-width text.


For byte-based text imports, `codepage` selects a supported browser
encoding, such as CP932 or Windows-1252. Unicode byte-order marks take
precedence. Use `set_cptable` to supply a legacy codepage decoder, such as
one that supports CP437. XLSX detection is independent of the text codepage.


Browser saves also accept `write(wb, { type: 'file', file: 'result.xlsx' })`.
The XLSX-specific write methods always select XLSX. The `codepage` write
option is accepted without changing the standard encodings for CSV,
TXT, HTML and PRN.
