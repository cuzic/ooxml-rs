#!/usr/bin/env bash
set -euo pipefail

package_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
if [[ ! -d "$package_dir/node_modules/esbuild" ]]; then
    echo 'Run npm ci in packages/pptx before running build.sh.' >&2
    exit 1
fi
cd "$package_dir/../.."
target_dir=${CARGO_TARGET_DIR:-target}
build_wasm() {
    local out_dir=$1
    shift
    CARGO_PROFILE_RELEASE_LTO=true CARGO_PROFILE_RELEASE_OPT_LEVEL=s \
        CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
        cargo build --release --target wasm32-unknown-unknown -p ooxml-pptx-wasm "$@"
    wasm-bindgen --target web --remove-name-section --remove-producers-section --out-dir "$out_dir" \
        "$target_dir/wasm32-unknown-unknown/release/ooxml_pptx_wasm.wasm"
}

build_wasm "$package_dir/wasm"
# `cargo xtask manual-check` refuses a wasm that was not built from its HEAD (PR #974 M1);
# outside wasm/ so npm pack does not ship it.
dirty=false
if [[ -n $(git status --porcelain -- crates Cargo.lock Cargo.toml) ]]; then dirty=true; fi
# The hashes tie the stamp to these files, so a wasm/ copied in later is refused (PR #974 m2).
hash() { sha256sum "$package_dir/wasm/$1" | cut -d' ' -f1; }
printf 'commit=%s\ndirty=%s\nwasm_sha256=%s\njs_sha256=%s\n' "$(git rev-parse HEAD)" "$dirty" \
    "$(hash ooxml_pptx_wasm_bg.wasm)" "$(hash ooxml_pptx_wasm.js)" > "$package_dir/wasm-build-stamp"
template_dir="$target_dir/pptx-template-wasm"
build_wasm "$template_dir" --no-default-features
node "$package_dir/build-bundle.mjs" "$template_dir"
node "$package_dir/test/build-pptxgenjs-bundle.mjs"
cp LICENSE-MIT LICENSE-APACHE "$package_dir/"
