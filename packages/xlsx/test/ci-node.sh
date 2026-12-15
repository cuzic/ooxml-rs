#!/usr/bin/env bash
set -euo pipefail

test_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
package_dir=$(dirname -- "$test_dir")

scratch_dir=$(mktemp -d)
trap 'rm -rf -- "$scratch_dir"' EXIT
export npm_config_cache="$scratch_dir/npm-cache"

npm install --prefix "$package_dir" --include=dev --ignore-scripts --no-package-lock
node "$package_dir/generate-compat-table.mjs" --check
node --test "$test_dir/compat-table.test.mjs"
bash "$package_dir/build.sh"
node --test "$test_dir/read-formats.test.mjs"

cd "$scratch_dir"
tarball=$(npm pack "$package_dir" --quiet)
printf '{"private":true}\n' > package.json
npm install --ignore-scripts --no-package-lock "./$tarball"

python3 -I "$test_dir/make-fixtures.py" "$scratch_dir/fixtures"
cp "$test_dir/node-install.mjs" .
node node-install.mjs
node --test "$test_dir/contract.test.js"

# Compare the installed adapter with the unknown-key column in its packed README.
node --input-type=module <<'JS'
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { Workbook } from '@ooxml-rs/xlsx/exceljs';

test('conditional formatting rejects unknown keys with the documented code', () => {
  const readme = readFileSync('node_modules/@ooxml-rs/xlsx/README.md', 'utf8');
  const row = readme.split('\n').find(line => line.startsWith('| `conditionalFormattingSettings` |'));
  assert.ok(row);
  const unknownKey = row.split('|')[3].trim();
  assert.equal(unknownKey, '`INVALID_VALUE`');
  const sheet = new Workbook().addWorksheet('Test');
  const rules = [{ type: 'expression', formulae: ['A1>0'] }];
  assert.throws(() => sheet.addConditionalFormatting({ ref: 'A1', rules, extra: true }),
    { code: unknownKey.slice(1, -1) });
  assert.doesNotThrow(() => sheet.addConditionalFormatting({ ref: 'A1', rules }));
});
JS
