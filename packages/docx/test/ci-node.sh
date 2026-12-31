#!/usr/bin/env bash
set -euo pipefail

test_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
package_dir=$(dirname -- "$test_dir")
scratch_dir=$(mktemp -d)
trap 'rm -rf -- "$scratch_dir"' EXIT

bash "$package_dir/build.sh"
python3 -m venv "$scratch_dir/venv"
"$scratch_dir/venv/bin/python" -m pip install --no-cache-dir python-docx==1.2.0
export PATH="$scratch_dir/venv/bin:$PATH"

node --test "$package_dir"/test/*.test.mjs
node "$package_dir/scripts/gen-contracts.mjs" --check

# Type tests: tsc over the d.ts files, as an installed package would see them.
ts_dir="$scratch_dir/types"
mkdir -p "$ts_dir/node_modules/@ooxml-rs"
(cd "$ts_dir" && printf '{"private":true}\n' > package.json \
    && npm install --ignore-scripts --no-package-lock typescript@5.9.3 @types/node@22.20.8)
ln -s "$package_dir" "$ts_dir/node_modules/@ooxml-rs/docx"
cp "$test_dir/imports.mts" "$test_dir/imports-node.mts" "$ts_dir/"
cd "$ts_dir"
./node_modules/.bin/tsc --noEmit --strict --target es2022 --module nodenext imports.mts imports-node.mts
./node_modules/.bin/tsc --noEmit --strict --target es2022 --module esnext --moduleResolution bundler imports.mts
