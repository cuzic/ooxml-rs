// Spike S1b: minimal esbuild config for the Wasm asset.
// The glue fetches the .wasm by relative URL instead of importing it, so
// no wasm loader is configured; the driver copies the .wasm next to entry.js.
import { build } from 'esbuild';

await build({
	entryPoints: ['tla/entry.mjs'],
	bundle: true,
	format: 'esm',
	target: 'esnext',
	outdir: 'dist/esbuild',
});
