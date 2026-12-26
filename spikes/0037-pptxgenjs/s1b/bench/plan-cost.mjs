// Spike S1b: split one write() into JS (normalize + JSON.stringify) and the
// Wasm build call, for the 200-slide deck. No serde-wasm-bindgen is
// implemented; this only reports whether the JSON part is significant.
// Usage: node plan-cost.mjs SLIDES RUNS   (cwd: installed-tarball scratch)
// Method: the internal createPptxGenJS with the real Wasm build wrapped in
// a timer. JS part = total write() time minus the wrapped build time.
// Prints JSON with medians and the JSON share of the total.
import { readFile } from 'node:fs/promises';

const [slides, runs] = process.argv.slice(2).map(Number);
if (!Number.isInteger(slides) || slides < 1 || !Number.isInteger(runs) || runs < 1) {
	throw new Error('usage: node plan-cost.mjs SLIDES RUNS');
}
const PKG = './node_modules/@ooxml-rs/pptx';

// Same Node init as the tarball's node entry (binary read, not fetch).
const glue = await import(`${PKG}/wasm/ooxml_pptx_wasm.js`);
const wasm = await readFile(new URL(`${PKG}/wasm/ooxml_pptx_wasm_bg.wasm`, import.meta.url));
await glue.default({ module_or_path: wasm });
const { createPptxGenJS } = await import(`${PKG}/src/pptxgenjs/index.mjs`);
const blankDeckInfo = JSON.parse(glue.inspect(glue.build(null, JSON.stringify({
	version: 1, base: null, created: '2000-01-01T00:00:00Z', presentation: {}, slides: [],
}))));

let wasmMs = 0;
const P = createPptxGenJS({
	blankDeckInfo,
	build: async (base, plan) => {
		const t0 = performance.now();
		try {
			return await glue.build(base, plan);
		} finally {
			wasmMs += performance.now() - t0;
		}
	},
});

function deck(pres) {
	pres.layout = 'LAYOUT_WIDE';
	for (let i = 0; i < slides; i++) {
		const s = pres.addSlide();
		s.addText('para one\npara two\npara three', { x: 0.5, y: 0.5, w: 9, h: 2, fontSize: 18 });
		s.addShape('rect', { x: 0.5, y: 3, w: 2, h: 1, fill: { color: '0088CC' }, line: { color: '333333', width: 1 } });
		s.addShape('ellipse', { x: 3, y: 3, w: 2, h: 1, fill: { color: 'E07B39' } });
	}
}

const totals = [];
const parts = [];
for (let r = 0; r < runs; r++) {
	const pres = new P();
	deck(pres);
	wasmMs = 0;
	const t0 = performance.now();
	await pres.write({ outputType: 'uint8array' });
	const total = performance.now() - t0;
	totals.push(total);
	parts.push({ totalMs: +total.toFixed(1), wasmMs: +wasmMs.toFixed(1), jsMs: +(total - wasmMs).toFixed(1) });
}
const med = xs => +[...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)].toFixed(1);
const medianTotalMs = med(totals);
const medianWasmMs = med(parts.map(p => p.wasmMs));
console.log(JSON.stringify({
	slides, runs: parts, medianTotalMs, medianWasmMs,
	medianJsMs: +(medianTotalMs - medianWasmMs).toFixed(1),
	jsonShare: +((medianTotalMs - medianWasmMs) / medianTotalMs).toFixed(3),
}));
