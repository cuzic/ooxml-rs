// Spike S1b (untested draft): minimal webpack config, mirroring
// packages/xlsx/test/bundle.mjs. Webpack 5 resolves the
// `new URL('*.wasm', import.meta.url)` in the wasm-bindgen glue as an
// emitted asset, so no wasm-specific rule is configured.
import { resolve } from 'node:path';

export default {
	mode: 'production',
	target: ['web', 'es2022'],
	entry: './tla/entry.mjs',
	experiments: { outputModule: true },
	output: {
		path: resolve('dist/webpack'),
		clean: true,
		filename: 'bundle.mjs',
		library: { type: 'module' },
	},
};
