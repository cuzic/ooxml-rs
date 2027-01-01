// Insert image from a buffer

import * as fs from "fs";
import { Document, ImageRun, Packer, Paragraph } from "docx";

const imageBase64Data = `iVBORw0KGgoAAAANSUhEUgAAAIAAAACACAIAAABMXPacAAABeUlEQVR4nO3ZsQ3CQBAAwfPLxVCWy6Acl0oD/gQhbcCMiN4XIK0uuuM9r2NmPfzup8dZc23ezX8zf84xhM5Z9V/4bwLEBIgJEBMgJkDsnHVvPl2bd/O/nLcBMQFiAsQEiAkQEyAmQOycdW0+3Zt387+ctwExAWICxASICRATICZAzD0gnrcBMQFiAsQEiAkQEyAmQMw9IJ63ATEBYgLEBIgJEBMgJkDMPSCetwExAWICxASICRATICZAzD0gnrcBMQFiAsQEiAkQEyAmQMw9IJ63ATEBYgLEBIgJEBMgJkDMPSCetwExAWICxASICRATICZAzD0gnrcBMQFiAsQEiAkQEyAmQMw9IJ63ATEBYgLEBIgJEBMgJkDMPSCetwExAWICxASICRATICZAzD0gnrcBMQFiAsQEiAkQEyAmQMw9IJ63ATEBYgLEBIgJEBMgJkDMPSCetwExAWICxASICRATICZAzD0gnrcBMQFiAsQEiAkQEyAmQOwDdkeEOLOIU0EAAAAASUVORK5CYII=`;

const doc = new Document({
    sections: [
        {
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
        },
    ],
});

Packer.toBuffer(doc).then((buffer) => {
    fs.writeFileSync("My Document.docx", buffer);
});
