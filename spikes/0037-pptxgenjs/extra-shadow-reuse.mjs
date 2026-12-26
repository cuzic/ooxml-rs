// Spike S1a (ADR-0037 §8 item 4): one shadow object, two images, two writes.
//
// Usage: node extra-shadow-reuse.mjs IMAGES_DIR OUTDIR
//
// Reuses a single `shadow` options object on two images and calls write()
// twice on the same instance. Upstream rewrites shadow options to EMU in
// place at export (src/gen-xml.ts:616-619), so the second use may convert
// the values again. Writes OUTDIR/shadow-reuse-1.pptx,
// OUTDIR/shadow-reuse-2.pptx and OUTDIR/shadow-reuse.json (snapshots of the
// shared object after each write).
import pptxgen from "pptxgenjs";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

const SPIKE_DIR = dirname(resolve(process.argv[1]));

const [imagesDir, outDir] = (process.argv.slice(2) || []).map((a) => resolve(a));
if (!imagesDir || !outDir) {
	console.error("usage: node extra-shadow-reuse.mjs IMAGES_DIR OUTDIR");
	process.exit(2);
}
if (outDir === SPIKE_DIR || outDir.startsWith(SPIKE_DIR + "/")) {
	console.error("error: OUTDIR must be outside the repo");
	process.exit(2);
}

const manifest = JSON.parse(readFileSync(join(imagesDir, "manifest.json"), "utf-8"));
const nyc = join(imagesDir, manifest.nycSubway.file);

const pres = new pptxgen();
pres.layout = "LAYOUT_WIDE";
const slide = pres.addSlide();
// Same values as demo_image slide 05's outer shadow.
const shared = { type: "outer", opacity: 0.5, blur: 20, color: "000000", offset: 20, angle: 320 };
slide.addImage({ path: nyc, x: 0.5, y: 0.5, w: 4, h: 3, shadow: shared });
slide.addImage({ path: nyc, x: 5.5, y: 0.5, w: 4, h: 3, shadow: shared });

const buf1 = await pres.write({ outputType: "nodebuffer" });
const afterWrite1 = JSON.parse(JSON.stringify(shared));
const buf2 = await pres.write({ outputType: "nodebuffer" });
const afterWrite2 = JSON.parse(JSON.stringify(shared));

mkdirSync(outDir, { recursive: true });
writeFileSync(join(outDir, "shadow-reuse-1.pptx"), buf1);
writeFileSync(join(outDir, "shadow-reuse-2.pptx"), buf2);
writeFileSync(
	join(outDir, "shadow-reuse.json"),
	JSON.stringify({ sharedAfterWrite1: afterWrite1, sharedAfterWrite2: afterWrite2 }, null, 2) + "\n",
);
console.log(`after write #1: ${JSON.stringify(afterWrite1)}`);
console.log(`after write #2: ${JSON.stringify(afterWrite2)}`);
