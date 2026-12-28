// Spike S1b: minimal webpack config, mirroring
// packages/xlsx/test/bundle.mjs. Webpack 5 resolves the
// `new URL('*.wasm', import.meta.url)` in the wasm-bindgen glue as an
// emitted asset, so no wasm-specific rule is configured.
import { resolve } from 'node:path';

const config = {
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

import webpack from 'webpack';
webpack(config, (error, stats) => {
	if (error) throw error;
	if (stats.hasErrors()) throw new Error(stats.toString());
});
