#!/usr/bin/env bash
# ADR-0038 criterion 5: the semantic harness, the scoreboard check and the classification check
# (CI job docx-docxjs). Upstream is not run here: its side is the committed golden dumps.
set -euo pipefail

harness_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
package_dir=$(cd -- "$harness_dir/../.." && pwd)
scratch_dir=$(mktemp -d)
trap 'rm -rf -- "$scratch_dir"' EXIT

bash "$package_dir/build.sh"
python3 -m venv "$scratch_dir/venv"
"$scratch_dir/venv/bin/python" -m pip install --no-cache-dir python-docx==1.2.0 lxml==6.1.3
export PYTHON="$scratch_dir/venv/bin/python"
node --test "$harness_dir/harness.test.mjs"
node "$package_dir/scripts/gen-contracts.mjs" --check
python3 -I "$harness_dir/classify.py" "$harness_dir/upstream/demo" "$package_dir/docxjs-option-contracts.mjs" \
    "$harness_dir/upstream-names.json" --check "$harness_dir/classification.json"
node "$harness_dir/scoreboard.mjs" --check
