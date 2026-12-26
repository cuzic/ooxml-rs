// Spike S1b (untested draft): minimal Rollup config for the Wasm asset.
// The inline resolver maps the bare specifier to the tarball's browser
// entry (require.resolve would pick the node condition); ESM output keeps
// top-level await. The driver copies the .wasm next to the bundle.
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';

const require = createRequire(import.meta.url);
const pkgDir = dirname(require.resolve('@ooxml-rs/pptx/package.json'));

export default {
	input: 'tla/entry.mjs',
	output: { file: 'dist/rollup/bundle.mjs', format: 'es' },
	plugins: [{
		name: 's1b-resolve',
		resolveId(id) {
			if (id === '@ooxml-rs/pptx/pptxgenjs') return join(pkgDir, 'src/pptxgenjs.js');
			return null;
		},
	}],
};
