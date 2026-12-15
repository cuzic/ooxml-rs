#!/usr/bin/env bash
set -euo pipefail

test_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
package_dir=$(dirname -- "$test_dir")

cd "$test_dir"
node --input-type=commonjs <<'JS'
const assert = require('node:assert/strict');
assert.deepStrictEqual(
  require('./browser-project/package.json').dependencies,
  require('../package.json').dependencies,
  'browser-project dependencies must match @ooxml-rs/xlsx',
);
JS

scratch_dir=$(mktemp -d)
trap 'rm -rf -- "$scratch_dir"' EXIT
export npm_config_cache="$scratch_dir/npm-cache"

cd "$scratch_dir"
cp "$test_dir/browser-project/"{package.json,package-lock.json} .
curl -fsSL https://cdn.sheetjs.com/xlsx-0.20.3/xlsx-0.20.3.tgz -o xlsx-0.20.3.tgz
# SHA-512 from the SheetJS CDN URL above on 2026-12-15.
sheetjs_sha512=a0b0eade3c3b01c2ea2961f60210a9553665f267fa5f661178ff8d7a1d12254cd5fc1759623b61f78b46e6da22301d4f3eb62dc4e09f6a850292fb6e1fedc024
printf '%s  xlsx-0.20.3.tgz\n' "$sheetjs_sha512" | sha512sum --check
npm ci --ignore-scripts

bash "$package_dir/build.sh"
tarball=$(npm pack "$package_dir" --quiet)
npm install --offline --ignore-scripts --no-save "./$tarball"

python3 -I "$test_dir/make-fixtures.py" "$scratch_dir/fixtures"
node "$test_dir/bundle.mjs"
cp "$test_dir/imports.mts" "$test_dir/imports-browser.mts" .
./node_modules/.bin/tsc --noEmit --strict --target es2022 --module nodenext imports.mts
./node_modules/.bin/tsc --noEmit --strict --target es2022 --module esnext --moduleResolution bundler imports-browser.mts

if [[ ${OOXML_SKIP_PLAYWRIGHT_DEPS:-0} == 1 ]]; then
  npx playwright install chromium firefox
else
  npx playwright install --with-deps chromium firefox
fi

# Bind an available loopback port before launching either browser.
python3 -I - "$test_dir/run-distribution.mjs" <<'PY'
import subprocess
import sys
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread

with ThreadingHTTPServer(("127.0.0.1", 0), SimpleHTTPRequestHandler) as server:
    Thread(target=server.serve_forever, daemon=True).start()
    origin = f"http://127.0.0.1:{server.server_port}"
    for engine in ("chromium", "firefox"):
        subprocess.run(["node", sys.argv[1], engine, origin], check=True)
PY
