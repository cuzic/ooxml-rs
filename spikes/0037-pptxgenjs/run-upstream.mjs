// Spike S1a (ADR-0037): run the M1 upstream demos against local images.
//
// Usage: node run-upstream.mjs UPSTREAM_DIR IMAGES_DIR OUTDIR
//   Run with cwd = UPSTREAM_DIR (see the ccLicenseComp note below).
//
// For each of demo_text, demo_shape and demo_image, applies the ADR's
// "Running a demo" M1 setup (docProps assignments and layout =
// "LAYOUT_WIDE", no createMasterSlides), runs the module's genSlides_*
// function with IMAGE_PATHS rewritten in memory to the generated local
// images, and writes OUTDIR/<module>.pptx via write({outputType:
// 'nodebuffer'}) plus OUTDIR/<module>.calls.json recording each addSlide
// index and the add* API and option names used on that slide.
//
// The slide object is wrapped in a Proxy; pptxgenjs itself is never modified.
//
// ccLicenseComp note: demo_image slide 02 builds the path as
// `".." + IMAGE_PATHS.ccLicenseComp.path` ("../common/images/...", relative
// to cwd) and the script keeps that entry unchanged, staging the generated
// file at <cwd>/../common/images/cc_license_comp.png instead.
import pptxgen from "pptxgenjs";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { createRequire } from "node:module";

const SPIKE_DIR = dirname(resolve(process.argv[1]));

function usageFail(msg) {
	console.error(`error: ${msg}\nusage: node run-upstream.mjs UPSTREAM_DIR IMAGES_DIR OUTDIR`);
	process.exit(2);
}

const [upstreamDir, imagesDir, outDir] = (process.argv.slice(2) || []).map((a) => resolve(a));
if (!upstreamDir || !imagesDir || !outDir) usageFail("three arguments required");
for (const [label, dir] of [["OUTDIR", outDir]]) {
	if (dir === SPIKE_DIR || dir.startsWith(SPIKE_DIR + "/")) usageFail(`${label} must be outside the repo`);
}

// pptxgenjs must resolve to the pinned version (spike's node_modules).
// (Its exports map hides package.json, so read it via the resolved entry.)
const require = createRequire(import.meta.url);
const pkgPath = join(dirname(require.resolve("pptxgenjs")), "..", "package.json");
const pkg = JSON.parse(readFileSync(pkgPath, "utf-8"));
if (pkg.version !== "4.0.1") {
	console.error(`error: expected pptxgenjs 4.0.1, resolved ${pkg.version}`);
	process.exit(1);
}

const modulesUrl = pathToFileURL(join(upstreamDir, "modules") + "/").href;
const { IMAGE_PATHS, CUST_NAME } = await import(modulesUrl + "enums.mjs");
const { genSlides_Text } = await import(modulesUrl + "demo_text.mjs");
const { genSlides_Shape } = await import(modulesUrl + "demo_shape.mjs");
const { genSlides_Image } = await import(modulesUrl + "demo_image.mjs");

const manifest = JSON.parse(readFileSync(join(imagesDir, "manifest.json"), "utf-8"));

// Rewrite IMAGE_PATHS in memory (never in the repo, never in the clone).
for (const [key, entry] of Object.entries(manifest)) {
	if (key === "ccLicenseComp") continue; // served via the cwd-relative copy below
	if (!IMAGE_PATHS[key]) {
		console.error(`error: manifest key ${key} has no IMAGE_PATHS entry`);
		process.exit(1);
	}
	IMAGE_PATHS[key].path = join(imagesDir, entry.file);
}
const ccStageDir = resolve(process.cwd(), "../common/images");
if (ccStageDir === SPIKE_DIR || ccStageDir.startsWith(SPIKE_DIR + "/")) {
	usageFail("cwd must be outside the repo (run with cwd = UPSTREAM_DIR)");
}
mkdirSync(ccStageDir, { recursive: true });
copyFileSync(join(imagesDir, manifest.ccLicenseComp.file), join(ccStageDir, "cc_license_comp.png"));

// M1 setup: demos.mjs steps 2-3 (docProps, layout); no createMasterSlides.
const SETUP = {
	docProps: {
		title: "PptxGenJS Test Suite Presentation",
		subject: "PptxGenJS Test Suite Export",
		author: "Brent Ely",
		company: CUST_NAME,
		revision: "15",
	},
	layout: "LAYOUT_WIDE",
	createMasterSlides: false,
};

function applySetup(pres) {
	for (const [k, v] of Object.entries(SETUP.docProps)) pres[k] = v;
	pres.layout = SETUP.layout;
}

function optionKeys(v) {
	return v && typeof v === "object" && !Array.isArray(v) ? Object.keys(v).sort() : null;
}

// Slide-level property assignments used by the M1 demos.
const TRACKED_SETS = new Set(["slideNumber", "background", "hidden", "bkgd", "color"]);

function describeCall(api, args) {
	const rec = { api };
	if (api === "addTable") {
		const rows = Array.isArray(args[0]) ? args[0] : [];
		const cellKeys = new Set();
		let cols = 0;
		for (const row of rows) {
			if (!Array.isArray(row)) continue;
			cols = Math.max(cols, row.length);
			for (const cell of row) {
				if (cell && typeof cell === "object") {
					for (const k of Object.keys(cell)) cellKeys.add(`cell.${k}`);
					for (const k of Object.keys(cell.options || {})) cellKeys.add(`cell.options.${k}`);
				} else {
					cellKeys.add("cell.string");
				}
			}
		}
		rec.rows = rows.length;
		rec.cols = cols;
		rec.cellKeys = [...cellKeys].sort();
		rec.options = optionKeys(args[1]);
	} else if (api === "addText") {
		rec.textArg = Array.isArray(args[0]) ? `runs:${args[0].length}` : typeof args[0];
		rec.options = optionKeys(args[1]);
	} else if (api === "addNotes") {
		rec.textArg = typeof args[0];
	} else if (api === "addShape") {
		rec.shape = String(args[0]);
		rec.options = optionKeys(args[1]);
	} else {
		// addImage, addChart, addMedia take a single options object.
		rec.options = optionKeys(args[0]);
	}
	return rec;
}

function wrapSlide(slide) {
	const calls = [];
	const proxy = new Proxy(slide, {
		get(t, p, r) {
			const v = Reflect.get(t, p, r);
			if (typeof v === "function" && typeof p === "string" && p.startsWith("add")) {
				return (...a) => {
					calls.push(describeCall(p, a));
					return v.apply(t, a);
				};
			}
			return v;
		},
		set(t, p, v, r) {
			if (TRACKED_SETS.has(p)) calls.push({ api: `set:${p}`, options: optionKeys(v) });
			return Reflect.set(t, p, v, r);
		},
	});
	return { proxy, calls };
}

async function runModule(name, genFn) {
	const pres = new pptxgen();
	applySetup(pres);
	const slides = [];
	const sections = [];
	const origAddSection = pres.addSection.bind(pres);
	pres.addSection = (opts) => {
		sections.push(optionKeys(opts));
		return origAddSection(opts);
	};
	const origAddSlide = pres.addSlide.bind(pres);
	pres.addSlide = (opts) => {
		const index = slides.length;
		const slide = origAddSlide(opts);
		const w = wrapSlide(slide);
		slides.push({ index, addSlideOptions: optionKeys(opts), calls: w.calls });
		return w.proxy;
	};
	genFn(pres);
	const buf = await pres.write({ outputType: "nodebuffer" });
	writeFileSync(join(outDir, `${name}.pptx`), buf);
	writeFileSync(join(outDir, `${name}.calls.json`), JSON.stringify({ module: name, setup: SETUP, sections, slides }, null, 2) + "\n");
	console.log(`wrote ${name}.pptx (${buf.length} bytes, ${slides.length} slides)`);
}

mkdirSync(outDir, { recursive: true });
await runModule("demo_text", genSlides_Text);
await runModule("demo_shape", genSlides_Shape);
await runModule("demo_image", genSlides_Image);
