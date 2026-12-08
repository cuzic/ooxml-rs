# Spike: PowerPoint templates filled from JSON (ADR-0028)

Throwaway code. Run outside the repository (scratch directory); inputs are generated, not
third-party.

| File | What |
|---|---|
| `Cargo.toml.txt` | manifest of the spike crate (copy to `Cargo.toml` in a scratch dir, fix the path) |
| `spike_lib.rs` | `analyze` / `render` on the public `ooxml-pptx` API, plus a wasm-bindgen wrapper |
| `spike_run.rs` | native driver (`examples/run.rs`): `run <tpl> analyze`, `run <tpl> render <data.json> <out>` |
| `mk_tpl.py` | builds the two-slide template with python-pptx 1.0.2 (`{{title}}` split over three runs) |
| `d1.json` | 4-slide data; the 60-slide data is generated inline (see below) |
| `dump.py` | reads an output back with python-pptx (layout, paragraph levels and text, notes) |
| `node-run.mjs` | loads the wasm-bindgen `--target web` output in Node and times init / analyse / render |
| `powerpoint_probe.ps1` | PowerPoint COM on the Windows VM: authors a template the way a user would, dumps its runs; opens the spike outputs, exports PNGs, saves as. Kept as UTF-8 with a BOM (Windows PowerShell 5 needs it for the Japanese literals). Results: ADR-0028 "PowerPoint check" |

## Commands (2026-12-08, `main` 303a5def, Rust 1.99.1, Node 26.13.0)

```sh
S=$(mktemp -d); mkdir -p $S/src $S/examples
cp Cargo.toml.txt $S/Cargo.toml; cp spike_lib.rs $S/src/lib.rs; cp spike_run.rs $S/examples/run.rs
# fix the ooxml-pptx path in $S/Cargo.toml
uv run -q --with python-pptx==1.0.2 python -I mk_tpl.py $S/t1.pptx
(cd $S && cargo build --release --example run)
$S/target/release/examples/run $S/t1.pptx analyze
$S/target/release/examples/run $S/t1.pptx render d1.json $S/o1.pptx
(cd $S && cargo build --release --lib --target wasm32-unknown-unknown)
wasm-bindgen --target web --out-dir $S/pkg $S/target/wasm32-unknown-unknown/release/tplspike.wasm
node node-run.mjs $S/pkg $S/t1.pptx d60.json $S/o60w.pptx
```

`d60.json`: 60 slides alternating `cover` and `points` (5 bullets each).

## Results

| Measure | Result |
|---|---|
| render 4 slides, native | 27 ms |
| render 60 slides, native release | 446, 464, 434 ms |
| render 60 slides, Wasm (Node) | 807, 679, 660, 729, 652 ms; init 34.9 ms; analyse 27.5 ms |
| native vs Wasm output | `ppt/slides/slide40.xml` byte-identical |
| Wasm size (`opt-level="s"`, LTO, no `wasm-opt`) | 1,613,306 B; gzip -9 443,199 B |
| python-pptx read-back of `o1.pptx` | 4 slides, layouts `Title Slide`, `Title and Content` ×2, `Title Slide`; texts as in `d1.json`; notes emptied |

The spike predates owner decision Q5 and implements the first grammar (one-paragraph `{{#x}}`).
Its numbers are about slide duplication, cross-run replace, Wasm size and speed, which Q5 does not
change. Known spike shortcut: list items after the first are appended at the end of the body
(`add_paragraph`), so the fixed paragraph after `{{#bullets}}` lands between items. ADR-0028 §2
copies the section's paragraphs in place instead.

## PowerPoint probe

See the ADR's "PowerPoint check" section.
