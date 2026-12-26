// Spike S1b: build each synthetic case with upstream PptxGenJS 4.0.1 and with
// our entry. The cases are written for this spike; no upstream demo code is
// imported or executed.
// Usage: node run-cases.mjs OUT   (cwd: s1b dir with pptxgenjs + tarball
// installed; OUT outside the repo)
import upstream from 'pptxgenjs';
import ours from '@ooxml-rs/pptx/pptxgenjs';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';

const S1B = resolve(dirname(process.argv[1]));
const REPO = resolve(S1B, '..', '..', '..');
const OUT = resolve(process.argv[2] ?? '');
if (!process.argv[2] || OUT === REPO || OUT.startsWith(REPO + '/')) {
	console.error('error: OUT must be outside the repo');
	process.exit(2);
}

// Upstream must be the pinned release (its exports map hides package.json,
// so read it via the resolved entry).
const require = createRequire(import.meta.url);
const pkgPath = join(dirname(require.resolve('pptxgenjs')), '..', 'package.json');
if (JSON.parse(readFileSync(pkgPath, 'utf8')).version !== '4.0.1') {
	console.error('error: expected pptxgenjs 4.0.1');
	process.exit(1);
}

const cases = await Promise.all(
	['case-plain-text.mjs', 'case-text-runs.mjs', 'case-roundrect.mjs', 'case-two-paragraph.mjs']
		.map(f => import('./' + f)),
);
mkdirSync(join(OUT, 'decks'), { recursive: true });
for (const { name, build } of cases) {
	for (const [lib, P] of [['upstream', upstream], ['ours', ours]]) {
		const pres = new P();
		build(pres);
		const buf = await pres.write({ outputType: 'nodebuffer' });
		writeFileSync(join(OUT, 'decks', `${name}.${lib}.pptx`), buf);
		console.log(`wrote ${name}.${lib}.pptx (${buf.length} bytes)`);
	}
}
