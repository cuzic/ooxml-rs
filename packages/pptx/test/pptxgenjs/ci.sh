#!/usr/bin/env bash
# ADR-0037 criterion 5: the semantic harness and the scoreboard check (CI job pptx-pptxgenjs).
set -euo pipefail

harness_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
package_dir=$(cd -- "$harness_dir/../.." && pwd)
scratch_dir=$(mktemp -d)
trap 'rm -rf -- "$scratch_dir"' EXIT
export npm_config_cache="$scratch_dir/npm-cache"

npm --prefix "$package_dir" ci
bash "$package_dir/build.sh"
python3 -m venv "$scratch_dir/venv"
"$scratch_dir/venv/bin/python" -m pip install --no-cache-dir -r \
    "$package_dir/../../crates/ooxml-pptx/tests/oracle/requirements.txt"
PYTHON="$scratch_dir/venv/bin/python" node --test "$harness_dir/harness.test.mjs"
PYTHON="$scratch_dir/venv/bin/python" node "$harness_dir/scoreboard.mjs" --check
