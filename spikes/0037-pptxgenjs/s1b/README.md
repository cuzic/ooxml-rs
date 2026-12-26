# Spike S1b for ADR-0037: our build's numbers (staged, untested)

Throwaway measurement scripts. Nothing here has been run: the staging
sandbox could not execute shell commands at all (bubblewrap failure), so
there are no measured numbers yet and no `package-lock.json`. Every file
below is an untested draft for a working environment.

Pins: `pptxgenjs` 4.0.1 matches S1a; `playwright`/`webpack` match
`packages/xlsx/test/browser-project`; `esbuild` matches `packages/pptx`.
`vite`/`rollup` pins are provisional: after the first successful install,
commit the lockfile and record any pin change here.

## How to run (needs `node`, `npm`, `python3`, `docker`, network)

`OUT` must be outside this repo. Wrap the cargo steps in
`tools/heavy.sh` (see AGENTS.md).

```sh
tools/heavy.sh spikes/0037-pptxgenjs/s1b/sizes.sh
spikes/0037-pptxgenjs/s1b/time-node.sh OUT            # import + write + plan cost
spikes/0037-pptxgenjs/s1b/tla/run-matrix.sh OUT       # browsers + bundlers
spikes/0037-pptxgenjs/s1b/cases/run-cases.sh OUT      # synthetic decks, both libs
spikes/0037-pptxgenjs/s1b/cases/render-compare.sh OUT OUT/s1a-venv/bin/python
python3 -I spikes/0037-pptxgenjs/s1b/styles-diff.py OUT/decks/plain-text.ours.pptx OUT/decks/plain-text.upstream.pptx
```

`render-compare.sh` reuses S1a's `render.sh`, `compare.py` and `dump.py`
next to this directory, and any venv with Pillow + python-pptx==1.0.2 +
lxml (e.g. the S1a run's `OUT/venv`).

## Layout

| Path | Measures (ADR §8 item) |
|---|---|
| `sizes.sh` | Wasm raw/gzip (shared + template-only) and the `./pptxgenjs` JS entry |
| `time-node.sh`, `bench/` | import time (median of 10 fresh processes); `write()` for 1/10/50/200-slide decks (median of 5 + plan JSON size); JS-vs-Wasm split of the 200-slide `write()` |
| `tla/` | native ESM in Chromium/Firefox/WebKit; Vite/webpack/esbuild/Rollup bundles in Chromium |
| `cases/` | 4 synthetic cases built with upstream 4.0.1 and ours, rendered and compared |
| `styles-diff.py` | template/master default style, theme colours and fonts, ours vs upstream |
