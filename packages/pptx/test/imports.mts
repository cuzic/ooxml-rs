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
