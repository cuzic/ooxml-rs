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
