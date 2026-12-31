#!/usr/bin/env bash
set -euo pipefail

test_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
package_dir=$(dirname -- "$test_dir")
scratch_dir=$(mktemp -d)
trap 'rm -rf -- "$scratch_dir"' EXIT
export npm_config_cache="$scratch_dir/npm-cache"

npm --prefix "$package_dir" ci
bash "$package_dir/build.sh"
python3 -m venv "$scratch_dir/venv"
"$scratch_dir/venv/bin/python" -m pip install --no-cache-dir -r \
    "$package_dir/../../crates/ooxml-pptx/tests/oracle/requirements.txt"
"$scratch_dir/venv/bin/python" -I "$test_dir/make-fixture.py" "$scratch_dir/template.pptx"

cd "$scratch_dir"
tarball=$(npm pack "$package_dir" --quiet)
printf '{"private":true}\n' > package.json
npm install --ignore-scripts --no-package-lock "./$tarball" typescript@5.9.3
# Internal modules are not exported in the tarball.
node --test "$test_dir/pptxgenjs-model.test.mjs" "$test_dir/pptxgenjs-generated.test.mjs"
node "$test_dir/generate-compat-table.mjs" --check
cp "$test_dir/pptxgenjs-e2e.test.mjs" "$test_dir/pptxgenjs-readback.py" .
for file in "$test_dir/"*.test.mjs; do
    [[ $(basename "$file") == pptxgenjs-* ]] || cp "$file" .
done
for dependency in docxtemplater pizzip @xmldom; do
    ln -s "$package_dir/node_modules/$dependency" "node_modules/$dependency"
done
PATH="$scratch_dir/venv/bin:$PATH" node --test ./*.test.mjs
cp "$test_dir/imports.mts" .
./node_modules/.bin/tsc --noEmit --strict --target es2022 --module nodenext imports.mts
./node_modules/.bin/tsc --noEmit --strict --target es2022 --module esnext --moduleResolution bundler imports.mts
