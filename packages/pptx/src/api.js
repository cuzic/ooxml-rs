import { analyze, render, validate } from "../wasm/ooxml_pptx_wasm.js";

export class TemplateError extends Error {
  constructor(message, errors = [], code = "InvalidData") {
    super(message);
    this.name = "TemplateError";
    this.errors = errors;
    this.code = code;
  }
}

function call(operation, ...args) {
  try {
    return operation(...args);
  } catch (error) {
    // wasm-bindgen throws the JSON string returned in Rust's Err.
    if (typeof error !== "string") throw error;
    const failure = JSON.parse(error);
    if (Array.isArray(failure)) {
      throw new TemplateError("Invalid template data.", failure);
    }
    throw new TemplateError(failure.message, [], failure.name);
  }
}

function bytes(pptx) {
  return pptx instanceof Uint8Array ? pptx : new Uint8Array(pptx);
}

function dataJson(data) {
  try {
    const json = JSON.stringify(data);
    if (json !== undefined) return json;
    throw new TypeError("Expected a JSON value.");
  } catch (error) {
    throw new TemplateError("Invalid template data.", [
      { path: "", code: "InvalidJson", message: String(error) },
    ]);
  }
}

export function templateApi(initialize) {
  let ready;
  function wasm() {
    ready ??= initialize();
    return ready;
  }

  return {
    async analyzeTemplate(pptx) {
      await wasm();
      return JSON.parse(call(analyze, bytes(pptx)));
    },

    async validateData(info, data, { limit = 50 } = {}) {
      if (!Number.isSafeInteger(limit) || limit < 0) {
        throw new RangeError("limit must be a non-negative safe integer.");
      }
      await wasm();
      let errors;
      try {
        const json = typeof data === "string" ? data : dataJson(data);
        errors = JSON.parse(call(validate, JSON.stringify(info), json));
      } catch (error) {
        if (!(error instanceof TemplateError) || error.code !== "InvalidData") throw error;
        errors = error.errors;
      }
      if (errors.length <= limit) return errors;
      return [
        ...errors.slice(0, limit),
        {
          path: "",
          code: "Truncated",
          message: `${errors.length} errors; the first ${limit} are shown`,
        },
      ];
    },

    async renderPptx(pptx, data) {
      await wasm();
      return call(render, bytes(pptx), dataJson(data));
    },
  };
}
