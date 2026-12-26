// Spike S1b: write() time for synthetic decks via the public entry.
// Usage: node write-bench.mjs SLIDES RUNS   (cwd: installed-tarball scratch)
// Each slide: one text box with 3 paragraphs + 2 preset shapes.
// Prints JSON: per-run ms, median ms, output bytes, plan JSON bytes.
// The plan size comes from an untimed sizing-only second construction
// through the tarball's internal normalizer with a stub backend.
import pptxgen from '@ooxml-rs/pptx/pptxgenjs';

const [slides, runs] = process.argv.slice(2).map(Number);
if (!Number.isInteger(slides) || slides < 1 || !Number.isInteger(runs) || runs < 1) {
	throw new Error('usage: node write-bench.mjs SLIDES RUNS');
}

function deck(pres) {
	pres.layout = 'LAYOUT_WIDE';
	for (let i = 0; i < slides; i++) {
		const s = pres.addSlide();
		s.addText('para one\npara two\npara three', { x: 0.5, y: 0.5, w: 9, h: 2, fontSize: 18 });
		s.addShape('rect', { x: 0.5, y: 3, w: 2, h: 1, fill: { color: '0088CC' }, line: { color: '333333', width: 1 } });
		s.addShape('ellipse', { x: 3, y: 3, w: 2, h: 1, fill: { color: 'E07B39' } });
	}
}

const times = [];
let bytes = 0;
for (let r = 0; r < runs; r++) {
	const pres = new pptxgen();
	deck(pres);
	const t0 = performance.now();
	const out = await pres.write({ outputType: 'uint8array' });
	times.push(performance.now() - t0);
	bytes = out.length;
}

// Sizing-only: same deck through the internal model with a stub backend
// that captures the plan JSON length. Not timed.
const { createPptxGenJS } = await import('./node_modules/@ooxml-rs/pptx/src/pptxgenjs/index.mjs');
let planJsonBytes = 0;
{
	const layouts = [null, null, null, null, null, null, { name: 'Blank', part: '/ppt/slideLayouts/slideLayout7.xml' }];
	const P = createPptxGenJS({
		blankDeckInfo: { masters: [{ layouts }] },
		build: (_base, plan) => { planJsonBytes = Buffer.byteLength(plan); return new Uint8Array(); },
	});
	const pres = new P();
	deck(pres);
	await pres.write({ outputType: 'uint8array' });
}

const sorted = [...times].sort((a, b) => a - b);
console.log(JSON.stringify({
	slides,
	runs: times.map(t => +t.toFixed(1)),
	medianMs: +sorted[Math.floor(sorted.length / 2)].toFixed(1),
	bytes,
	planJsonBytes,
}));
