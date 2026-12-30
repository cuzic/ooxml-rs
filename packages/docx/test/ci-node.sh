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
