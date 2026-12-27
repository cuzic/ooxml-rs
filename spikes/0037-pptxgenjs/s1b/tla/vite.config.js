// Spike S1b: minimal Vite config for the Wasm asset.
// Vite rewrites new URL to a hashed asset relative to the bundle.
// Target esnext keeps top-level await; the fixed entry name lets the check
// page import the bundle without guessing a hash.
export default {
	base: './',
	build: {
		target: 'esnext',
		outDir: 'dist/vite',
		rollupOptions: { input: 'tla/entry.mjs', output: { entryFileNames: 'bundle.mjs' } },
	},
};
