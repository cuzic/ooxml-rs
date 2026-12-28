# Spike S1a for ADR-0037: upstream harness and render noise

Throwaway measurement scripts. They run PptxGenJS 4.0.1's M1 demo modules
(`demo_text`, `demo_shape`, `demo_image`) with generated stand-in images,
dump the decks semantically, render them with pinned LibreOffice, and measure
render noise. Everything the spike writes outside the repo goes under the
`OUT` directory passed to `run-all.sh`.

> **Safety note.** `run-upstream.mjs` imports the demo modules of a fresh clone
> of PptxGenJS (tag `v4.0.1`, commit `3c9ec1b`, checked by `fetch-upstream.sh`),
> so this spike runs downloaded code, which AGENTS.md does not allow for
> repository tooling. It is kept only as a throwaway measurement. ADR-0037's
> real harness runs demos vendored into `packages/pptx/test/pptxgenjs/upstream/`
> and reviewed like code. Do not reuse `fetch-upstream.sh` there.

## How to run

Prerequisites: `git`, `node`, `npm`, `python3`, `docker`, network access.

```sh
spikes/0037-pptxgenjs/run-all.sh OUT   # OUT must be outside this repo
```

This runs steps 2–7 end to end (about 10 minutes, mostly LibreOffice
renders; the Docker image builds once and is reused). Layout under `OUT`:

| Directory | Contents |
|---|---|
| `upstream/` | pinned clone + `modules/` copy + `s1a-source.txt` (tag, commit) |
| `common/` | cwd-relative staging for the demo's `../common/images/…` path |
| `venv/` | Pillow + python-pptx==1.0.2 + lxml |
| `images/` | generated stand-ins + `manifest.json` + `table.txt` |
| `decks/` | `<module>.pptx` + `<module>.calls.json` |
| `extra/` | shadow-reuse case: two decks, object snapshots, dumps |
| `dumps/` | semantic dumps of upstream and resaved decks |
| `resaved/` | LibreOffice re-saves of the upstream decks |
| `renders/` | `<module>-a1`, `<module>-a2` (same file twice), `<module>-b` (resaved) |
| `compare/` | `<module>-noise-a.json`, `<module>-noise-b.json` |

Individual steps (same order as `run-all.sh`):

```sh
fetch-upstream.sh OUT/upstream
python3 -m venv OUT/venv && OUT/venv/bin/python -I -m pip install Pillow python-pptx==1.0.2 lxml
OUT/venv/bin/python -I make-images.py OUT/upstream OUT/images
(cd spikes/0037-pptxgenjs && npm ci)   # creates gitignored node_modules/
(cd OUT/upstream && node run-upstream.mjs OUT/upstream OUT/images OUT/decks)
node extra-shadow-reuse.mjs OUT/images OUT/extra
OUT/venv/bin/python -I dump.py OUT/decks/demo_text.pptx > dump.json
render.sh OUT/decks/demo_text.pptx OUT/renders/demo_text-a1
resave.sh OUT/decks/demo_text.pptx OUT/resaved/demo_text.pptx
OUT/venv/bin/python -I compare.py OUT/renders/demo_text-a1 OUT/renders/demo_text-b
OUT/venv/bin/python -I summarize.py OUT/compare
```

Notes:

- `run-upstream.mjs` must run with cwd = `UPSTREAM_DIR`: demo_image slide 02
  builds one image path as `".." + "/common/images/cc_license_comp.png"`,
  and the script stages the generated file at `<cwd>/../common/images/`.
  Every other `IMAGE_PATHS` entry is rewritten in memory to its local file.
- Files created inside the container (`input.pdf`, `slide-*.png`, re-saves)
  are root-owned; everything else is owned by the caller.
- `dump.py`, `make-images.py`, `compare.py` and `summarize.py` run with
  `python3 -I`. The upstream clone is only read and imported, never executed
  (no `npm install` inside it).

## Environment of the numbers below

Measured 2026-12-26 by running `run-all.sh` above:

- upstream tag `v4.0.1` = commit `3c9ec1b`, `pptxgenjs` 4.0.1 from npm
- LibreOffice `25.2.7.2 5cbfd1ab…` (SHA-256 of the tarball verified in the
  Docker build), ubuntu:24.04, fonts-dejavu + fonts-liberation +
  fonts-noto-cjk, `pdftoppm -r 96 -png` (slides render at 1281×720)
- python-pptx 1.0.2, Pillow 13.0.0, lxml 6.2.1, node v26, python 3.15

## Render noise

Per slide pair, (a) mean absolute RGB difference in 0..1 and (b) fraction of
pixels whose max channel difference exceeds 0.1. Summary (max and nearest-rank
p95 over the module's slides):

| module | noise | n | max mean | p95 mean | max frac | p95 frac |
|---|---|---|---|---|---|---|
| demo_image | A (rerender) | 5 | 0.000000 | 0.000000 | 0.000000 | 0.000000 |
| demo_image | B (resave) | 5 | 0.003944 | 0.003944 | 0.013544 | 0.013544 |
| demo_shape | A (rerender) | 2 | 0.000000 | 0.000000 | 0.000000 | 0.000000 |
| demo_shape | B (resave) | 2 | 0.001600 | 0.001600 | 0.006604 | 0.006604 |
| demo_text | A (rerender) | 6 | 0.000000 | 0.000000 | 0.000000 | 0.000000 |
| demo_text | B (resave) | 6 | 0.006263 | 0.006263 | 0.019042 | 0.019042 |

Per-slide noise B (mean, frac): text slides 1–6: (0.0029, 0.0068),
(0.0021, 0.0101), (0.0032, 0.0146), (0.0063, 0.0190), (0.0037, 0.0164),
(0.0012, 0.0057); shape: (0.0009, 0.0043), (0.0016, 0.0066); image:
(0.0008, 0.0041), (0.0039, 0.0135), (0.0018, 0.0077), (0.0009, 0.0041),
(0.0037, 0.0132).

- Noise A is exactly 0 on all 13 slides: headless LibreOffice rendering is
  deterministic, so the metric floor is 0.
- Noise B (LibreOffice re-save) stays under mean 0.007 / frac 0.02 on every
  slide. Text-heavy slides differ most (text slide 04 is the max); the
  re-save rewrites the XML heavily (see items 1, 2, 5) yet renders nearly
  identically.

## ADR §8 output behaviour, items 1–5

### Item 1: heading-table frame vs grid

Upstream (all 13 slides, e.g. `dumps/demo_text.json` slide 0): frame
`cx=9144000 cy=914400` at `x=457200 y=118872`, grid `[8229600, 3044952]`
summing to 11274552 — the ADR's numbers exactly.

LibreOffice draws the grid, not the frame: the heading underline in the
render spans the full grid width (~11.27 M EMU) with "PptxGenJS" at the
right edge, overflowing the 9.14 M EMU frame without clipping.

After `--convert-to pptx` LibreOffice keeps the grid and re-fits the frame:
`cx=11274120 cy=228600`, grid `[8229600, 3044880]` (second column −72 EMU),
i.e. the frame becomes the grid width and the content height.

PowerPoint: unmeasured (no Windows VM in this environment).

### Item 2: rows with `h="0"`

Upstream writes every heading row as `<a:tr h="0">`. LibreOffice keeps
`h="0"` on re-save and lays the row out from its content (one text line;
the resaved frame height is 228600 EMU ≈ 0.25 in). The heading row renders
normally in both the upstream and the resaved renders.

PowerPoint: unmeasured (no Windows VM in this environment).

### Item 3: crop of every `sizing` case

From `dumps/demo_image.json` slide index 2 (`a:srcRect l/t/r/b` in 1000ths
of a percent, then python-pptx `crop_*`):

| case | srcRect l,t,r,b | crop_left,top,right,bottom |
|---|---|---|
| none (plain `w/h`) | absent | 0, 0, 0, 0 |
| `contain, w:3, h:2` | 0, −61111, 0, −61111 | 0, −0.61111, 0, −0.61111 |
| `cover, w:3, h:2` | 12500, 0, 12500, 0 | 0.125, 0, 0.125, 0 |
| `crop, w:3, h:1.5, x:0.5, y:0.5` | 10000, 33333, 30000, −33333 | 0.1, 0.33333, 0.3, −0.33333 |

Yes: `srcRect` reads back through python-pptx's `crop_*` exactly as
srcRect/100000, including the negative pad values of `contain` and `crop`.
(`crop_width`/`crop_height` do not exist in python-pptx 1.0.2; the dump
records them as null.) After a LibreOffice re-save the values survive with
±1 rounding (12500→12501, −61111→−61110).

### Item 4: one shadow object reused, `write()` twice

`extra-shadow-reuse.mjs` puts the same
`{type:'outer', opacity:0.5, blur:20, color:'000000', offset:20, angle:320}`
object on two images and calls `write()` twice. Confirmed: upstream
converts in place on every use (`src/gen-xml.ts:616-619`), so values
compound:

|  | image 0 XML | image 1 XML |
|---|---|---|
| write #1 | blurRad 254000, dist 254000, dir 19200000, alpha 50000 | blurRad 3225800000, dist 3225800000, dir 1152000000000, alpha 5000000000 |
| write #2 | blurRad 40967660000000, … alpha 500000000000000 | blurRad 520289282000000000, … alpha 50000000000000000000 |

Image 0 of write #1 is the only correct one (20 pt → 254000 EMU,
0.5 → alpha 50000, 320° → dir 19200000). The shared object after write #1
is `{opacity:5000000000, blur:3225800000, offset:3225800000,
angle:1152000000000}`; after write #2 the exponents grow again
(`extra/shadow-reuse.json`). Per the ADR this becomes a known difference;
the M1 demos use a separate object per shadow and are unaffected (their
dumped values match image 0 of write #1).

### Item 5: `<a:lnB w=…>` values

Every heading-table cell writes `<a:lnB w="12700">` (the `pt: "1"` string
substitution → 1 pt) with `prstDash solid` and `srgbClr CFCFCF`. After a
LibreOffice re-save the width becomes `w="12240"` (−460 EMU, −3.6%).
The 1 pt underline renders as a hairline in both renders; its contribution
is inside the noise-B budget above (max frac 0.019 on text slide 04) but
was not isolated per element.

## Other S1 observations (candidate known differences)

- Upstream mutates the caller's option objects: after slide 0, the shared
  `BASE_TABLE_OPTS` carries 11 keys (`autoPage`, `fontSize`, `margin`, …)
  that the demo never passed (`demo_text.calls.json` slides 1+). A future
  harness must snapshot or freeze options to classify calls.
- `line: { type: "none" }` writes a bare `<a:ln/>` (`src/gen-xml.ts:509`;
  `type` is ignored), i.e. the theme default outline, not no line. The
  dump records this as `"type": "default"`.
- In Node, the SVG fallback `.png` part holds the SVG bytes themselves:
  `image-1-7.png` (content type `image/png`) and the `svgBlip`
  `image-1-8.svg` have identical SHA-256. The dump records both.
- LibreOffice re-save drops the `p14:sectionLst` entirely, converts the
  `rounding:true` (ellipse) picture into an `sp`, and renames the slide
  number placeholder (`Slide Number Placeholder 0` → `PlaceHolder 1`).
  None of this affects slide rendering (noise B stays small).
- `slide.bkgd`/`slide.color` (demo_text slide 01) write a solid slide
  background (`030303`); the dump records it under `background`.

## Unmeasured

- PowerPoint rendering and re-save behaviour (items 1, 2): no Windows VM
  here. Needs the ADR-0028 procedure at a milestone.
- Everything in the "later S1b" scope: Wasm size, build time, init/`build`
  time, the top-level-await browser matrix, plan transfer cost, and the
  built-in-template vs PptxGenJS-master style comparison. None of it can be
  measured before the implementation exists.
- `dump.py` comparison tolerance (±1 EMU) and `known-differences.json`
  are future work; the dump excludes nothing.

# Spike S1b for ADR-0037 (2026-12-26)

This run supersedes the S1a deferral above for the implemented subset.
See [the reproduction steps](s1b/README.md). The original exact pins all
installed successfully, including Vite 5.4.8 and Rollup 4.24.0.

## Release sizes in bytes

| Artifact | Raw | gzip -nc |
|---|---:|---:|
| Shared Wasm | 3,543,020 | 741,666 |
| Template-only Wasm | 1,969,350 | 520,529 |
| Browser entry src/pptxgenjs.js alone | 426 | 277 |
| Browser JS including entry, glue, model, normalizer, presets and contract | 34,202 | 11,375 |

The last row sums individually compressed files. Both Wasm sizes are
after wasm-bindgen, from packages/pptx/build.sh.

## Installed tarball in Node 25.9.0

Load averages immediately before timing were 6.28 / 5.82 / 6.16
(1 / 5 / 15 minutes, 32 available CPUs). Median import including Wasm
initialization was **65.66 ms** across ten fresh processes.

| Slides | Median write() ms | UTF-8 plan bytes |
|---:|---:|---:|
| 1 | 5.0 | 1,261 |
| 10 | 15.7 | 10,243 |
| 50 | 72.9 | 50,163 |
| 200 | 510.2 | 199,863 |

Five writes per size in one process per size, each on a fresh wide deck
with three paragraphs, a rectangle and an ellipse per slide. Output was
uint8array. Option normalization runs during add calls before the timer.
In a separate five-run 200-slide probe, median JS preparation including
JSON.stringify was 1.1 ms and median Wasm build was 484.2 ms (485.2 ms
median total). The median paired JS share was **0.2%**, insignificant
here. Build includes string transfer and Rust parsing. This experiment
does not isolate those costs or benchmark serde-wasm-bindgen.

## Top-level await

Playwright 1.58.2 rejected browser installation with “Playwright does not
support chromium on ubuntu26.04-x64”. The matrix used cached Playwright
executables via executablePath. Each OK page imported the package
specifier, added a slide with text and wrote 22,093 bytes in the final run.

| Page | Browser | Result and Wasm handling |
|---|---|---|
| Native ESM | Chromium 161.0.8219.4 | OK, import map to the installed browser entry |
| Native ESM | Firefox 162.0.1 | OK, same import map |
| Native ESM | WebKit build 2413 | Launch FAIL, TLA unmeasured: MiniBrowser could not load libevent-2.1.so.7 |
| Vite 5.4.8 | Chromium | OK, esnext, relative base, fixed bundle.mjs, automatic hashed URL asset |
| webpack 5.113.0 | Chromium | OK, web/es2022, outputModule, module library, automatic URL asset |
| esbuild 0.28.1 | Chromium | OK, ESM bundle targeting esnext, copy Wasm beside entry.js |
| Rollup 4.24.0 | Chromium | OK, ES output, resolve package specifier to browser JS, copy Wasm beside bundle.mjs |

## Initial LibreOffice comparisons

All 13 S1a demo slides use heading tables (six text, two shape, five
image). The subset lacks addTable, so the four cases below were written
from scratch and run against both the tarball and PptxGenJS 4.0.1.
No demo code ran. S1a render.sh produced 1281×720 images with LibreOffice
25.2.7.2. All pass mean ≤ 0.01 and changed fraction ≤ 0.03.

| Case | Mean | Fraction | dump.py observations |
|---|---:|---:|---|
| plain-text | 0 | 0 | Same run, upstream has unsized endPara |
| text-runs | 0 | 0 | Both formatted runs match, upstream endPara is 24 pt |
| roundrect | 0 | 0 | Same fill and line width, upstream specifies solid dash, ours omits dash and adds an empty text body with one paragraph |
| two-paragraph | 0 | 0 | Both split left then right, upstream endPara is 18 pt |

All three text cases omit upstream's default line, explicit zero left
margin and indent, no-bullet marker and endPara in our output. Across all
four decks ours uses Blank versus DEFAULT, absent versus empty notes
(count 0 versus 1), empty lastModifiedBy versus PptxGenJS, ooxml-rs
versus Microsoft Office PowerPoint, absent totalTime versus 0, and
Widescreen versus On-screen Show (16:9).

## Inherited styles from the plain-text outputs

| XML property | Ours | PptxGenJS 4.0.1 |
|---|---|---|
| Master level 1 title / body / other (pt) | 44 / 28 / 18 | 44 / 32 / 18 |
| Master level 1 colours | tx1 throughout | tx1 throughout |
| Major / minor Latin | Calibri Light / Calibri | Calibri Light / Calibri |
| dk1 / lt1 | windowText / window | windowText / window |
| dk2 / lt2 | 1F2A44 / EDEFF2 | 44546A / E7E6E6 |
| Accents 1–3 | 2F6DB5 E07B39 8C8C8C | 4472C4 ED7D31 A5A5A5 |
| Accents 4–6 | E8B931 4A90C9 5BA35B | FFC000 5B9BD5 70AD47 |
| Link / followed | 1F5FBF / 7A4FA0 | 0563C1 / 954F72 |

Unformatted addText rendered identically. Neither run sets size or
typeface, and both explicitly write black (000000) despite the omitted
colour option. This case therefore cannot show the effect of inheriting
a different theme colour or using a body placeholder.
