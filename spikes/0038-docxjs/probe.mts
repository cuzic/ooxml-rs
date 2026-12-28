// Spike S1 (ADR-0038): small upstream documents for items 1 and 4. Runs in the
// no-network container (see run-probes.sh); writes into the cwd.
import fs from "fs";
import { Document, Packer, Paragraph, Table, TableCell, TableRow, TextRun, WidthType } from "docx";

const save = async (name: string, doc: Document) => fs.writeFileSync(name, await Packer.toBuffer(doc));

await save("blank.docx", new Document({ sections: [{ children: [] }] }));

// Item 4: the same layout written as universal-measure strings and as the
// integer twips/half-points they denote (1in=1440, 2.5cm=1417 (floor), 12pt=240/24).
const make = (m: { in: any; cm: any; pt: any; sz: any; margin: any; pageW: any; pageH: any }) =>
    new Document({
        sections: [
            {
                properties: { page: { size: { width: m.pageW, height: m.pageH }, margin: { top: m.margin, bottom: m.margin, left: m.margin, right: m.margin } } },
                children: [
                    new Paragraph({ indent: { left: m.in }, children: [new TextRun("left indent 1in")] }),
                    new Paragraph({ indent: { left: m.cm }, children: [new TextRun("left indent 2.5cm")] }),
                    new Paragraph({ indent: { left: m.pt, hanging: m.pt }, children: [new TextRun("left 12pt hanging 12pt, a long line of text that wraps over to the next line to show the hanging indent working in the renderer")] }),
                    new Paragraph({ indent: { firstLine: m.cm }, children: [new TextRun("first line 2.5cm")] }),
                    new Paragraph({ children: [new TextRun({ text: "size 12pt", size: m.sz })] }),
                    new Table({
                        width: { size: m.in, type: WidthType.DXA },
                        columnWidths: [1440, 1440],
                        rows: [new TableRow({ children: [
                            new TableCell({ width: { size: m.in, type: WidthType.DXA }, children: [new Paragraph("cell 1in")] }),
                            new TableCell({ width: { size: m.cm, type: WidthType.DXA }, children: [new Paragraph("cell 2.5cm")] }),
                        ] })],
                    }),
                ],
            },
        ],
    });
await save("measure-strings.docx", make({ in: "1in", cm: "2.5cm", pt: "12pt", sz: "12pt", margin: "1in", pageW: "21cm", pageH: "29.7cm" }));
await save("measure-ints.docx", make({ in: 1440, cm: 1417, pt: 240, sz: 24, margin: 1440, pageW: 11906, pageH: 16838 }));
