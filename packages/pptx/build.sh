#!/usr/bin/env bash
set -euo pipefail

package_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
if [[ ! -d "$package_dir/node_modules/esbuild" ]]; then
    echo 'Run npm ci in packages/pptx before running build.sh.' >&2
    exit 1
fi
cd "$package_dir/../.."
target_dir=${CARGO_TARGET_DIR:-target}
CARGO_PROFILE_RELEASE_LTO=true CARGO_PROFILE_RELEASE_OPT_LEVEL=s \
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
    cargo build --release --target wasm32-unknown-unknown -p ooxml-pptx-wasm
wasm-bindgen --target web --out-dir "$package_dir/wasm" \
    "$target_dir/wasm32-unknown-unknown/release/ooxml_pptx_wasm.wasm"
node "$package_dir/build-bundle.mjs"
cp LICENSE-MIT LICENSE-APACHE "$package_dir/"
