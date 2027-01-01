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

import PptxGenJS, {
  PptxGenJSCompatError,
  type Slide,
  type SlideBackground,
  type SlideNumberOptions,
} from "@ooxml-rs/pptx/pptxgenjs";

const deck = new PptxGenJS();
deck.layout = "LAYOUT_WIDE";
const slide: Slide = deck.addSlide();
slide.background = { color: "112233", transparency: 25 };
slide.slideNumber = { x: 1, y: 2, w: 3, h: 0.5, align: "right", fontSize: 14 };
slide.background = null; // clears, as upstream
slide.slideNumber = null;
slide.background = { color: "112233" };
slide.slideNumber = { x: 1 };
const bg: SlideBackground | null = slide.background;
const num: SlideNumberOptions | null = slide.slideNumber;
// Getter results are deeply frozen; these must stay type errors.
// @ts-expect-error - background getter is readonly
bg!.color = "000000";
// @ts-expect-error - slideNumber getter is readonly
num!.margin = [1];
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

import PptxGenJSBundle from "@ooxml-rs/pptx/pptxgenjs/bundle";

const bundled = new PptxGenJSBundle();
bundled.addSlide().addText("Bundled");
void bundled.write({ outputType: "uint8array" });

slide.addTable([
  [{ text: [{ text: "Next", options: { align: "right", bullet: { type: "number" }, hyperlink: { slide: 2 } } }], options: { rowspan: 2, colspan: 2 } }, "A"],
  [2],
], { w: "50%", h: 2, rowH: [1, 1], fill: { color: "ABCDEF", transparency: 25 }, valign: "middle", fontFace: "Arial" });
slide.addShape("rect", { fill: { type: "none" } }).addText("t", { fill: { type: "solid", color: "FF0000" } });
slide.addTable([["a"]], { fill: { type: "none" } });
// @ts-expect-error - a solid fill needs a colour
slide.addShape("rect", { fill: { type: "solid" } });
slide.newAutoPagedSlides.forEach(page => page.addText("continued", { x: 1 }));
// @ts-expect-error - newAutoPagedSlides is a getter
slide.newAutoPagedSlides = [];
