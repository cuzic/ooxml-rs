// Spike S1b: time one import of the ./pptxgenjs entry, including Wasm init.
// Run in a fresh process per sample (see time-node.sh); prints ms.
const t0 = performance.now();
await import('@ooxml-rs/pptx/pptxgenjs');
console.log((performance.now() - t0).toFixed(1));
