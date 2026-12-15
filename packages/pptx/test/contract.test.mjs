import assert from "node:assert/strict";
import { copyFile, readFile, stat } from "node:fs/promises";
import { test } from "node:test";
import { DOMParser } from "@xmldom/xmldom";
import Docxtemplater from "docxtemplater";
import PizZip from "pizzip";
import * as esm from "@ooxml-rs/pptx/template";

const bundleUrl = new URL("./node_modules/@ooxml-rs/pptx/dist/template.bundle.js", import.meta.url);
const pptx = new Uint8Array(await readFile(new URL("./template.pptx", import.meta.url)));
const populated = {
  layout: "agenda",
  title: "Review & planning",
  points: [
    { head: "Schedule", details: ["Today", "Tomorrow"] },
    { head: "Budget", details: ["Approved"] },
  ],
  tags: ["QA", "Ops"],
  vip: true,
  summary: "Open\nDiscussion",
};

function shapeParagraphs(bytes) {
  const zip = new PizZip(bytes);
  const parts = zip.file(/^ppt\/slides\/slide\d+\.xml$/);
  assert.equal(parts.length, 1);
  const xml = parts[0].asText();
  assert.doesNotMatch(xml, /<!DOCTYPE/i);
  const doc = new DOMParser().parseFromString(xml, "text/xml");
  const drawing = "http://schemas.openxmlformats.org/drawingml/2006/main";
  const presentation = "http://schemas.openxmlformats.org/presentationml/2006/main";
  return Array.from(doc.getElementsByTagNameNS(presentation, "sp"), (shape) =>
    Array.from(shape.getElementsByTagNameNS(drawing, "p"), (paragraph) => {
      const level = Number(paragraph.getElementsByTagNameNS(drawing, "pPr")[0]?.getAttribute("lvl") || 0);
      const text = Array.from(paragraph.childNodes, (node) => {
        if (node.namespaceURI !== drawing) return "";
        if (node.localName === "br") return "\n";
        if (node.localName === "r") return node.getElementsByTagNameNS(drawing, "t")[0]?.textContent ?? "";
        return "";
      }).join("");
      return { text, level };
    }),
  );
}

async function roundTrip(api) {
  const data = { slides: [populated] };
  const info = await api.analyzeTemplate(pptx.buffer);
  assert.deepEqual(info.problems, []);
  assert.equal(info.layouts[0].name, "agenda");
  assert.deepEqual(await api.validateData(info, data), []);
  assert.deepEqual(await api.validateData(info, JSON.stringify(data)), []);
  const out = await api.renderPptx(pptx, data);
  const fromJson = await api.renderPptx(pptx, JSON.stringify(data));
  assert.deepEqual(shapeParagraphs(fromJson), shapeParagraphs(out));
  assert.ok(out instanceof Uint8Array);
  const shapes = shapeParagraphs(out);
  assert.deepEqual(shapes[0], [{ text: "Title: Review & planning", level: 0 }]);
  assert.deepEqual(shapes.at(-1).slice(1, 4), [
    { text: "Schedule", level: 0 },
    { text: "Today", level: 1 },
    { text: "Tomorrow", level: 1 },
  ]);
  return info;
}

test("ESM round trip, validation limits, and error paths", async () => {
  const info = await roundTrip(esm);
  const invalid = (length) => ({ slides: Array.from({ length }, () => ({ layout: "unknown" })) });
  const errors = await esm.validateData(info, invalid(60));
  assert.deepEqual(await esm.validateData(info, invalid(60), null), errors);
  assert.equal(errors.length, 51);
  assert.deepEqual(errors.at(-1), {
    path: "",
    code: "Truncated",
    message: "60 errors; the first 50 are shown",
  });
  assert.deepEqual(await esm.validateData(info, invalid(60), { limit: 2 }), [
    ...errors.slice(0, 2),
    { path: "", code: "Truncated", message: "60 errors; the first 2 are shown" },
  ]);
  assert.deepEqual(await esm.validateData(info, invalid(60), { limit: 0 }), [
    { path: "", code: "Truncated", message: "60 errors; the first 0 are shown" },
  ]);
  assert.deepEqual(await esm.validateData(info, invalid(50)), errors.slice(0, 50));
  assert.deepEqual(await esm.validateData(info, invalid(49)), errors.slice(0, 49));
  const [syntax] = await esm.validateData(info, '{"slides":');
  assert.equal(syntax.code, "InvalidJson");
  const before = pptx.slice();
  await assert.rejects(esm.renderPptx(pptx, invalid(60)), (error) => {
    assert.ok(error instanceof esm.TemplateError);
    assert.deepEqual(error.errors.slice(0, 50), errors.slice(0, 50));
    assert.equal(error.errors.length, 60);
    assert.ok(error.errors.every(({ code }) => code === "UnknownLayout"));
    return true;
  });
  assert.deepEqual(pptx, before);
  await assert.rejects(esm.validateData({ ...info, schema: null }, {}), {
    name: "TemplateError",
    code: "InvalidTemplateInfo",
  });
  await assert.rejects(esm.analyzeTemplate(new Uint8Array()), esm.TemplateError);
});

test("validation combines shape and template errors before applying the limit", async () => {
  const info = await esm.analyzeTemplate(pptx);
  const { title, ...withoutTitle } = populated;
  const data = { slides: [{ ...withoutTitle, extra: 1 }] };
  const errors = await esm.validateData(info, data);
  assert.deepEqual(errors.map(({ path, code }) => [path, code]), [
    ["/slides/0/extra", "UnknownKey"],
    ["/slides/0/title", "MissingKey"],
  ]);
  assert.deepEqual(await esm.validateData(info, data, { limit: 1 }), [
    errors[0],
    { path: "", code: "Truncated", message: "2 errors; the first 1 are shown" },
  ]);

  const before = pptx.slice();
  await assert.rejects(esm.renderPptx(pptx, data), (error) => {
    assert.ok(error instanceof esm.TemplateError);
    assert.deepEqual(error.errors.map(({ path, code }) => [path, code]), [
      ["/slides/0/extra", "WrongType"],
    ]);
    return true;
  });
  assert.deepEqual(pptx, before);
});

test("render and validation reject unpaired surrogates in JSON text and objects", async () => {
  const info = await esm.analyzeTemplate(pptx);
  const before = pptx.slice();
  for (const surrogate of ["\ud800", "\udfff"]) {
    const data = { slides: [{ ...populated, title: surrogate }] };
    const escapedJson = JSON.stringify(data);
    const rawJson = escapedJson.replace(/\\u[0-9a-f]{4}/, surrogate);
    for (const input of [data, escapedJson, rawJson]) {
      const errors = await esm.validateData(info, input);
      assert.deepEqual(errors.map(({ code }) => code), ["InvalidJson"]);
      await assert.rejects(esm.renderPptx(pptx, input), (error) => {
        assert.ok(error instanceof esm.TemplateError);
        assert.deepEqual(error.errors, errors);
        return true;
      });
    }
  }
  assert.deepEqual(pptx, before);
});

test("prompt language defaults to English", async () => {
  const info = await esm.analyzeTemplate(pptx);
  const english = esm.buildPrompt(info, { lang: "en" });
  assert.equal(esm.buildPrompt(info), english);
  assert.equal(esm.buildPrompt(info, {}), english);
});

test("bilingual prompts describe layouts, nested fields, and text constraints", async () => {
  const info = await esm.analyzeTemplate(pptx);
  for (const [lang, singleLine, list] of [
    ["en", /single-line/, /non-empty strings/],
    ["ja", /単一行（改行不可）/, /空でない文字列/],
  ]) {
    const prompt = esm.buildPrompt(info, { lang });
    assert.match(prompt, /agenda.*An agenda and its discussion points/);
    assert.match(prompt, /- title .*The meeting title/);
    assert.match(prompt, /^  - points.*\n    - head /m);
    assert.match(prompt, singleLine);
    assert.match(prompt, list);
    assert.match(prompt, /\\n/);
    assert.match(prompt, /true\/false/);
    assert.match(prompt, /"layout"/);
  }
});

test("prompt descriptions preserve quotes and keep each entry on one line", async () => {
  const info = await esm.analyzeTemplate(pptx);
  const [layout] = info.layouts;
  layout.description = 'Agenda "notes"\nSecond line';
  const title = layout.fields.find(({ name }) => name === "title");
  title.description = 'Field "example"\r\nNext line';
  for (const lang of ["ja", "en"]) {
    const lines = esm.buildPrompt(info, { lang }).split("\n");
    assert.ok(lines.some((line) => line.endsWith(JSON.stringify(layout.description))));
    assert.ok(lines.some((line) => line.endsWith(JSON.stringify(title.description))));
  }
});

test("single-file bundle fits the budget and works without fetch", async () => {
  const { size } = await stat(bundleUrl);
  assert.ok(size <= 3_000_000, `Bundle is ${size} bytes`);
  const standaloneUrl = new URL("./template.bundle.mjs", import.meta.url);
  await copyFile(bundleUrl, standaloneUrl);
  const fetch = globalThis.fetch;
  delete globalThis.fetch;
  try {
    const bundle = await import(standaloneUrl);
    assert.deepEqual(Object.keys(bundle), Object.keys(esm));
    await roundTrip(bundle);
    const installed = await import("@ooxml-rs/pptx/bundle");
    assert.deepEqual(Object.keys(installed), Object.keys(esm));
    await roundTrip(installed);
  } finally {
    globalThis.fetch = fetch;
  }
});

test("paragraph text and levels match docxtemplater for the shared subset", async () => {
  for (const slide of [
    populated,
    { ...populated, points: [], tags: [], vip: false },
  ]) {
    const reference = new Docxtemplater(new PizZip(pptx), {
      delimiters: { start: "{{", end: "}}" },
      paragraphLoop: true,
      linebreaks: true,
      nullGetter(part) {
        throw new Error(`Missing value for ${part.value}`);
      },
    });
    reference.render(slide);
    const expected = reference.getZip().generate({ type: "uint8array" });
    const actual = await esm.renderPptx(pptx, { slides: [slide] });
    assert.deepEqual(shapeParagraphs(actual), shapeParagraphs(expected));
  }
});
