#!/usr/bin/env bash
set -euo pipefail

test_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
package_dir=$(dirname -- "$test_dir")

scratch_dir=$(mktemp -d)
trap 'rm -rf -- "$scratch_dir"' EXIT
export npm_config_cache="$scratch_dir/npm-cache"

node "$package_dir/generate-compat-table.mjs" --check
bash "$package_dir/build.sh"

cd "$scratch_dir"
tarball=$(npm pack "$package_dir" --quiet)
printf '{"private":true}\n' > package.json
npm install --ignore-scripts --no-package-lock "./$tarball"

python3 -I "$test_dir/make-fixtures.py" "$scratch_dir/fixtures"
cp "$test_dir/node-install.mjs" .
node node-install.mjs
node --test "$test_dir/contract.test.js"
