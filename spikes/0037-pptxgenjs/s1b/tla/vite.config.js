// Spike S1b (untested draft): minimal Vite config for the Wasm asset.
// The wasm-bindgen glue fetches ooxml_pptx_wasm_bg.wasm by relative URL, so
// no plugin is configured; the driver copies the .wasm next to the bundle.
// Target esnext keeps top-level await; the fixed entry name lets the check
// page import the bundle without guessing a hash.
export default {
	build: {
		target: 'esnext',
		outDir: 'dist/vite',
		rollupOptions: { input: 'tla/entry.mjs', output: { entryFileNames: 'bundle.mjs' } },
	},
};
