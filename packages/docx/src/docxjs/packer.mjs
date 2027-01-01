import { DocxJSCompatError, PACKER_REFUSED_ARGS } from './contract.mjs';
import { loadedDocument, recordOf, toMedia, toPlan } from './normalize.mjs';

const MIME = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';

// Rust refusals are JSON `{ code, path, message }` strings (ooxml-docx-wasm bindings).
function buildError(thrown) {
  try {
    const { code: raw, path, message } = JSON.parse(String(thrown));
    // Codes first raised by du10 are upper snake case. Shared ones (UnsupportedInUnit, InvalidValue, UnknownStyle, ...)
    // keep their Rust names for existing callers; renaming them is a du-wide decision.
    const code = { UnknownBookmark: 'UNKNOWN_BOOKMARK', BookmarkExists: 'BOOKMARK_EXISTS', AmbiguousStyle: 'STYLE_AMBIGUOUS',
      UnsupportedContext: 'UNSUPPORTED_CONTEXT', TrackRevisionsOn: 'TRACK_CHANGES_ON', DocumentProtected: 'DOCUMENT_PROTECTED',
      StaleFieldRisk: 'STALE_FIELDS' }[raw] ?? raw;
    return Object.assign(new Error(message), { name: 'DocxJSBuildError', code, path });
  } catch {
    return thrown;
  }
}

// `Document.load` (ADR-0038 §4), async like the rest of the entry; `inspect` is the Wasm module's.
export function createLoad(inspect) {
  const facts = bytes => {
    try {
      return JSON.parse(inspect(bytes));
    } catch (e) {
      throw e instanceof DocxJSCompatError ? e : buildError(e);
    }
  };
  return async (object, input, options) => {
    // one copy: later changes to the caller's buffer must not change the plan's digest or the base written
    const bytes = input instanceof ArrayBuffer ? new Uint8Array(input.slice(0)) : ArrayBuffer.isView(input) ? Uint8Array.from(new Uint8Array(input.buffer, input.byteOffset, input.byteLength)) : undefined;
    if (!bytes) throw new DocxJSCompatError('INVALID_VALUE', 'Document.load', 'bytes', input);
    return loadedDocument(object, bytes, options, facts);
  };
}

export function createPacker(build, { Readable } = {}) {
  const bytes = (api, doc, extra) => {
    extra.forEach((v, i) => {
      // Upstream treats these as "not set": prettify false/NONE (""), overrides [].
      if (!(v === undefined || (i === 0 ? v === false || v === '' : Array.isArray(v) && v.length === 0))) throw new DocxJSCompatError('UNSUPPORTED_OPTION', 'Packer.' + api, PACKER_REFUSED_ARGS[i], v);
    });
    // Second precision, UTC; the Wasm side never reads a clock (ADR-0038 §1).
    const created = new Date().toISOString().replace(/\.\d+Z$/, 'Z');
    try {
      // a loaded document carries its base (ADR-0038 §4); the plan names it by digest
      return build(recordOf(doc, 'Document').load?.bytes ?? null, JSON.stringify(toPlan(doc, created)), toMedia(doc));
    } catch (e) {
      throw e instanceof DocxJSCompatError ? e : buildError(e);
    }
  };
  // src/export/packer/packer.ts:94-190 — async.
  // toStream gives one Buffer, then ends (packer.ts:177-205); errors are thrown at the call here.
  const toBuffer = async (doc, ...x) => { const b = bytes('toBuffer', doc, x); return typeof Buffer === 'undefined' ? b : Buffer.from(b); };
  return {
    toBuffer,
    toBlob: async (doc, ...x) => new Blob([bytes('toBlob', doc, x)], { type: MIME }),
    toArrayBuffer: async (doc, ...x) => { const b = bytes('toArrayBuffer', doc, x); return b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength); },
    toBase64String: async (doc, ...x) => toBase64(bytes('toBase64String', doc, x)),
    // upstream: JSZip generateAsync({ type: 'string' }) — a binary string, one char per byte.
    toString: async (doc, ...x) => Array.from(bytes('toString', doc, x), c => String.fromCharCode(c)).join(''),
    ...(Readable && { toStream: (doc, ...x) => Readable.from([Buffer.from(bytes('toStream', doc, x))]) }),
  };
}

function toBase64(b) {
  if (typeof Buffer !== 'undefined') return Buffer.from(b).toString('base64');
  let s = '';
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
}
