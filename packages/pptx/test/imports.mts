import * as template from "@ooxml-rs/pptx/template";
import * as bundle from "@ooxml-rs/pptx/bundle";
import type { DataError, TemplateInfo } from "@ooxml-rs/pptx/template";

async function fill(api: typeof template, pptx: Uint8Array | ArrayBuffer) {
  const info: TemplateInfo = await api.analyzeTemplate(pptx);
  const prompt: string = api.buildPrompt(info, { lang: "ja" });
  const json = '{"slides":[]}';
  const errors: DataError[] = await api.validateData(info, json, null);
  const output: Uint8Array = await api.renderPptx(pptx, json);
  const failure: template.TemplateError = new api.TemplateError("Invalid data", errors);
  return { prompt, output, failure };
}

void fill(template, new ArrayBuffer(0));
void fill(bundle, new Uint8Array());

import PptxGenJS, { PptxGenJSCompatError, type Slide } from "@ooxml-rs/pptx/pptxgenjs";

const deck = new PptxGenJS();
deck.layout = "LAYOUT_WIDE";
const slide: Slide = deck.addSlide();
slide.addText([{ text: "Example", options: { bold: true } }], { w: "40%" })
  .addShape(deck.ShapeType.roundRect, { line: { width: 1 } }).addNotes("Note");
slide.addTable(
  [[{ text: "Head", options: { color: "9F9F9F", margin: 3, align: "right", border: [null, null, { pt: "1", color: "CFCFCF" }, null] } }]],
  { x: 0.5, y: 0.13, colW: [9, 3.33] },
);
const bytes: Promise<Uint8Array> = deck.write({ outputType: "uint8array" });
const blob: Promise<Blob> = deck.write();
const name: Promise<string> = deck.writeFile({ fileName: "Example" });
const stream: Promise<Uint8Array> = deck.stream();
void new PptxGenJSCompatError("BUILD", "pres.write");
