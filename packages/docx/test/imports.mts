// Type test, checked by tsc under nodenext and bundler (ci-node.sh). Runs nothing.
import {
  Table, TableCell, TableRow, WidthType, Document, DocxJSCompatError, Packer, Paragraph, TextRun, Tab, PageBreak, FootnoteReferenceRun, EndnoteReferenceRun, type BuildError,
} from "@ooxml-rs/docx/docxjs";

const para = new Paragraph({ children: [new TextRun({ text: "x", bold: true }), new PageBreak()] });
const doc = new Document({ sections: [{ children: [para, new Paragraph("y")] }] });

async function pack() {
  const bytes: Uint8Array = await Packer.toBuffer(doc);
  const blob: Blob = await Packer.toBlob(doc);
  const ab: ArrayBuffer = await Packer.toArrayBuffer(doc, false, []);
  const b64: string = await Packer.toBase64String(doc, undefined, undefined);
  const bin: string = await Packer.toString(doc, "");
  const err: BuildError | DocxJSCompatError | null = null;
  return { bytes, blob, ab, b64, bin, err };
}
void pack;
void new TextRun({ children: ["a", new Tab()] });

// @ts-expect-error a Paragraph is not a Document
void Packer.toBuffer(new Paragraph("x"));
// @ts-expect-error a TextRun is not a Paragraph child slot of Document sections
void new Document({ sections: [{ children: [new TextRun("x")] }] });
// @ts-expect-error prettify is outside the contract
void Packer.toBuffer(doc, true);
// @ts-expect-error overrides is outside the contract
void Packer.toBuffer(doc, undefined, [{ path: "a", data: "b" }]);
// @ts-expect-error the result is not a string
const wrong: string = Packer.toBuffer(doc);
void wrong;
async function notAny() {
  // @ts-expect-error toBuffer resolves to bytes, not any (review of #871 round 2, m1)
  (await Packer.toBuffer(doc)).nonexistent();
}
void notAny;
const table = new Table({
  width: { type: WidthType.PERCENTAGE, size: '50%' },
  rows: [new TableRow({ children: [new TableCell({ children: [para] })] })],
});
void new Document({ sections: [{ children: [table] }] });

// n1: NumberFormat has literal keys, so a misspelled one is a type error
import { NumberFormat } from "@ooxml-rs/docx/docxjs";
void NumberFormat.UPPER_ROMAN;
// @ts-expect-error no such key
void NumberFormat.UPPER_ROMANN;

void new Document({
  sections: [{ children: [new Paragraph({ children: [new FootnoteReferenceRun(1), new EndnoteReferenceRun(1)] })] }],
  footnotes: { 1: { children: [new Paragraph("note")] } },
  endnotes: { 1: { children: [new Paragraph("end")] } },
});

// du13: Document.load (ADR-0038 §4)
import { Document as LoadedDocument, Paragraph as LoadedParagraph } from '@ooxml-rs/docx/docxjs';
const loaded: Promise<LoadedDocument> = LoadedDocument.load(new Uint8Array(), { sections: [{ children: [new LoadedParagraph('x')] }], features: { updateFields: true }, styles: { paragraphStyles: [{ id: 'A', name: 'A' }] } });
void loaded;
// @ts-expect-error evenAndOddHeaderAndFooters is not a load option
LoadedDocument.load(new Uint8Array(), { sections: [], evenAndOddHeaderAndFooters: true });
