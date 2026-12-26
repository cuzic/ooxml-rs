#!/bin/bash
# Spike S1b (ADR-0037): raw and gzip sizes of both Wasm files and of the
# ./pptxgenjs JS entry. Untested draft (staging sandbox had no shell).
#
# Usage: sizes.sh   (run via tools/heavy.sh after `npm --prefix packages/pptx ci`)
set -euo pipefail

S1B="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$S1B/../../.." && pwd)"
if [[ ! -d "$REPO/packages/pptx/node_modules/esbuild" ]]; then
	echo 'Run npm ci in packages/pptx before running sizes.sh.' >&2
	exit 1
fi

bash "$REPO/packages/pptx/build.sh"

target_dir=${CARGO_TARGET_DIR:-"$REPO/target"}
full="$REPO/packages/pptx/wasm/ooxml_pptx_wasm_bg.wasm"
tpl_only="$target_dir/pptx-template-wasm/ooxml_pptx_wasm_bg.wasm"

size_row() {
	printf '%-28s %10s %10s  %s\n' "$1" "$(wc -c <"$2")" "$(gzip -9nc "$2" | wc -c)" "$2"
}

printf '%-28s %10s %10s\n' kind raw gzip
size_row wasm-shared "$full"
size_row wasm-template-only "$tpl_only"
js_total_raw=0
js_total_gz=0
for f in src/pptxgenjs.js src/pptxgenjs/index.mjs src/pptxgenjs/normalize.mjs \
	src/pptxgenjs/presets.mjs pptxgenjs-option-contracts.mjs; do
	size_row "js/$f" "$REPO/packages/pptx/$f"
	js_total_raw=$((js_total_raw + $(wc -c <"$REPO/packages/pptx/$f")))
	js_total_gz=$((js_total_gz + $(gzip -9nc "$REPO/packages/pptx/$f" | wc -c)))
done
printf '%-28s %10s %10s\n' js-total "$js_total_raw" "$js_total_gz"
