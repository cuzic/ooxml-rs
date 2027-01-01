// Add image to table cell

import * as fs from "fs";
import { Document, ImageRun, Packer, Paragraph, Table, TableCell, TableRow, WidthType } from "docx";

const imageBase64Data = `iVBORw0KGgoAAAANSUhEUgAAAIAAAACACAIAAABMXPacAAABeUlEQVR4nO3ZsQ3CQBAAwfPLxVCWy6Acl0oD/gQhbcCMiN4XIK0uuuM9r2NmPfzup8dZc23ezX8zf84xhM5Z9V/4bwLEBIgJEBMgJkDsnHVvPl2bd/O/nLcBMQFiAsQEiAkQEyAmQOycdW0+3Zt387+ctwExAWICxASICRATICZAzD0gnrcBMQFiAsQEiAkQEyAmQMw9IJ63ATEBYgLEBIgJEBMgJkDMPSCetwExAWICxASICRATICZAzD0gnrcBMQFiAsQEiAkQEyAmQMw9IJ63ATEBYgLEBIgJEBMgJkDMPSCetwExAWICxASICRATICZAzD0gnrcBMQFiAsQEiAkQEyAmQMw9IJ63ATEBYgLEBIgJEBMgJkDMPSCetwExAWICxASICRATICZAzD0gnrcBMQFiAsQEiAkQEyAmQMw9IJ63ATEBYgLEBIgJEBMgJkDMPSCetwExAWICxASICRATICZAzD0gnrcBMQFiAsQEiAkQEyAmQOwDdkeEOLOIU0EAAAAASUVORK5CYII=`;

const table = new Table({
    width: {
        size: 8640,
        type: WidthType.DXA,
    },
    rows: [
        new TableRow({
            children: [
                new TableCell({
                    children: [],
                }),
                new TableCell({
                    children: [],
                }),
                new TableCell({
                    children: [],
                }),
                new TableCell({
                    children: [
                        new Paragraph({
                            children: [
                                new ImageRun({
                                    type: "png",
                                    data: Buffer.from(imageBase64Data, "base64"),
                                    transformation: {
                                        width: 100,
                                        height: 100,
                                    },
                                }),
                            ],
                        }),
                    ],
                }),
            ],
        }),
        new TableRow({
            children: [
                new TableCell({
                    children: [],
                }),
                new TableCell({
                    children: [
                        new Paragraph({
                            children: [
                                new ImageRun({
                                    type: "jpg",
                                    data: fs.readFileSync("./demo/assets/images/image1.jpeg"),
                                    transformation: {
                                        width: 100,
                                        height: 100,
                                    },
                                }),
                            ],
                        }),
                    ],
                }),
                new TableCell({
                    children: [],
                }),
                new TableCell({
                    children: [],
                    rowSpan: 2,
                }),
            ],
        }),
        new TableRow({
            children: [
                new TableCell({
                    children: [],
                }),
                new TableCell({
                    children: [],
                }),
                new TableCell({
                    children: [new Paragraph("Hello")],
                }),
                new TableCell({
                    children: [],
                }),
            ],
        }),
        new TableRow({
            children: [
                new TableCell({
                    children: [],
                }),
                new TableCell({
                    children: [],
                }),
                new TableCell({
                    children: [],
                }),
                new TableCell({
                    children: [],
                }),
            ],
        }),
    ],
});

const doc = new Document({
    sections: [
        {
            children: [table],
        },
    ],
});

Packer.toBuffer(doc).then((buffer) => {
    fs.writeFileSync("My Document.docx", buffer);
});
