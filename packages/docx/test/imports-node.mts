// Type test for the Node entry only (nodenext resolves the "node" condition). Needs @types/node.
import { Buffer } from "node:buffer";
import type { Readable } from "node:stream";
import { Document, Packer, Paragraph } from "@ooxml-rs/docx/docxjs";

const doc = new Document({ sections: [{ children: [new Paragraph("x")] }] });

async function pack() {
  const buf: Buffer = await Packer.toBuffer(doc);
  const hex: string = buf.toString("hex");
  const stream: Readable = Packer.toStream(doc);
  return { hex, stream };
}
void pack;

async function negative() {
  const buf = await Packer.toBuffer(doc);
  // @ts-expect-error not a Buffer method; also fails if toBuffer degrades to any
  buf.nonexistent();
  // @ts-expect-error a Buffer is not a string
  const s: string = buf;
  void s;
}
void negative;
// @ts-expect-error prettify is outside the contract
void Packer.toStream(doc, true);
