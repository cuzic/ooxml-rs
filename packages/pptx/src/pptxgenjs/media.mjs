import { MAX_MEDIA, PptxGenJSCompatError } from './normalize.mjs';

const isNode = () => typeof process !== 'undefined' && !!process.versions?.node && process.release?.name === 'node';

function failed(source, cause) {
  const error = new PptxGenJSCompatError('MEDIA_LOAD', 'pres.write', 'path', source.path);
  error.cause = cause;
  return error;
}

function tooLarge(source) {
  return new PptxGenJSCompatError('INVALID_VALUE', 'pres.write', 'path', source.path);
}

// Node HTTPS: only 200 responses, and the download stops at the limit.
// Upstream (src/gen-media.ts:77-95) reads any status and has no limit.
async function download(url, source) {
  const module = 'node:https';
  const { get } = await import(module);
  return new Promise((resolve, reject) => {
    get(url, response => {
      if (response.statusCode !== 200) {
        response.resume();
        return reject(failed(source, new Error('HTTP ' + response.statusCode)));
      }
      const chunks = [];
      let size = 0;
      response.on('data', chunk => {
        size += chunk.length;
        if (size > MAX_MEDIA) {
          response.destroy();
          reject(tooLarge(source));
        } else chunks.push(chunk);
      });
      response.on('end', () => resolve(new Uint8Array(Buffer.concat(chunks))));
      response.on('error', cause => reject(failed(source, cause)));
    }).on('error', cause => reject(failed(source, cause)));
  });
}

// PptxGenJS v4.0.1 src/gen-media.ts:54-102 reads `path` at export: Node `fs`
// or https, a browser request otherwise. Ours is a fetch in browsers, and a
// failed read rejects the write (upstream also throws after substituting a
// placeholder image, which ours never writes).
export async function loadMedia(source) {
  let bytes;
  if (source.data !== undefined) {
    try {
      bytes = Uint8Array.from(atob(source.data), c => c.charCodeAt(0));
    } catch (cause) {
      throw new PptxGenJSCompatError('INVALID_VALUE', 'pres.write', 'data', source.data);
    }
  } else if (isNode() && !/^https:\/\//i.test(source.path)) {
    const module = 'node:fs/promises';
    const { readFile, stat } = await import(module);
    try {
      if ((await stat(source.path)).size > MAX_MEDIA) throw tooLarge(source);
      bytes = new Uint8Array(await readFile(source.path));
    } catch (cause) {
      throw cause instanceof PptxGenJSCompatError ? cause : failed(source, cause);
    }
  } else if (isNode()) {
    bytes = await download(source.path, source);
  } else {
    try {
      const response = await fetch(source.path);
      if (!response.ok) throw new Error('HTTP ' + response.status);
      bytes = new Uint8Array(await response.arrayBuffer());
    } catch (cause) {
      throw failed(source, cause);
    }
  }
  if (bytes.length > MAX_MEDIA) throw tooLarge(source);
  return bytes;
}

// Upstream writes the bytes whatever the extension or MIME type says
// (src/gen-media.ts:54-102), so the kind comes from the content when it is a
// PNG, JPEG or GIF; anything else keeps the declared kind and Rust refuses it.
export function sniffKind(bytes) {
  const starts = (...head) => head.every((b, i) => bytes[i] === b);
  if (starts(0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)) return 'png';
  if (starts(0xFF, 0xD8, 0xFF)) return 'jpeg';
  if (starts(0x47, 0x49, 0x46, 0x38) && (bytes[4] === 0x37 || bytes[4] === 0x39) && bytes[5] === 0x61) return 'gif';
  return undefined;
}

// Upstream rasterizes in browsers only; in Node it keeps IMG_BROKEN (src/gen-media.ts:136-148).
// Ours asks for a DOM instead of for "not Node", so a DOM shim in Node counts as a browser.
export const canRasterize = () => typeof document !== 'undefined' && typeof Image !== 'undefined';

// src/gen-media.ts:157-190 createSvgPngPreview: draw the SVG at its own size on a canvas and
// take a PNG. A zero size or a tainted canvas fails, and so does the write
// (upstream also rejects after substituting IMG_BROKEN).
export async function rasterizeSvg(svg, source) {
  let binary = '';
  for (let i = 0; i < svg.length; i += 0x8000) binary += String.fromCharCode(...svg.subarray(i, i + 0x8000));
  try {
    const image = new Image();
    await new Promise((resolve, reject) => {
      image.onload = resolve;
      image.onerror = () => reject(new Error('image.onerror'));
      image.src = 'data:image/svg+xml;base64,' + btoa(binary);
    });
    if (image.width === 0 || image.height === 0) throw new Error('h/w=0');
    const canvas = document.createElement('canvas');
    canvas.width = image.width;
    canvas.height = image.height;
    canvas.getContext('2d').drawImage(image, 0, 0);
    const url = canvas.toDataURL('image/png');
    const png = atob(url.slice(url.indexOf(',') + 1));
    if (!png.length) throw new Error('empty canvas PNG');
    return Uint8Array.from(png, c => c.charCodeAt(0));
  } catch (cause) {
    throw failed(source, cause);
  }
}
