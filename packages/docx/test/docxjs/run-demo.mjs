// ADR-0038 § Conformance: run one vendored upstream demo against our `@ooxml-rs/docx/docxjs`.
//
// Usage (cwd = a scratch directory holding a `demo` link to upstream/demo, as scoreboard.mjs sets up):
//   node run-demo.mjs DEMO_TS RESULT_JSON
// The demo's `import ... from "docx"` is redirected to our entry by a resolve hook. The demo writes
// `My Document.docx` into the cwd. RESULT_JSON gets { status, code, option, message }:
//   ok      the demo ran to the end
//   refused a DocxJSCompatError or a build refusal ({ code, path, message }) stopped it
//   error   anything else (an upstream API we do not export, a type-stripping failure, ...)
// The demo code is untrusted input (read in review, no network/child_process/eval): scoreboard.mjs runs
// this in its own temp directory with a timeout.
import { registerHooks } from 'node:module';
import { writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const [demo, resultFile] = process.argv.slice(2);
if (!demo || !resultFile) throw new Error('usage: node run-demo.mjs DEMO_TS RESULT_JSON');
const entry = new URL('../../src/docxjs-node.js', import.meta.url).href;

registerHooks({
  resolve: (specifier, context, next) => next(specifier === 'docx' ? entry : specifier, context),
});

let result = { status: 'ok' };
const fail = err => {
  if (result.status !== 'ok') return;
  const refusal = err?.name === 'DocxJSCompatError' || (typeof err?.code === 'string' && typeof err?.path === 'string');
  result = {
    status: refusal ? 'refused' : 'error',
    code: err?.code ?? err?.name ?? 'Error',
    option: err?.option ?? err?.path ?? null,
    message: String(err?.message ?? err).split('\n')[0],
  };
  process.exitCode = 1;
};
process.on('uncaughtException', fail);
process.on('unhandledRejection', fail);
process.on('exit', () => writeFileSync(resultFile, JSON.stringify(result)));

try {
  await import(pathToFileURL(demo).href);
} catch (err) {
  fail(err);
}
