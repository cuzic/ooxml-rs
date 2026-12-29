#!/usr/bin/env bash
set -euo pipefail

test_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
package_dir=$(dirname -- "$test_dir")

scratch_dir=$(mktemp -d)
trap 'rm -rf -- "$scratch_dir"' EXIT
export npm_config_cache="$scratch_dir/npm-cache"

cd "$scratch_dir"
cp "$test_dir/browser-project/package.json" "$test_dir/browser-project/package-lock.json" .
npm ci --ignore-scripts

npm --prefix "$package_dir" ci
bash "$package_dir/build.sh"
tarball=$(npm pack "$package_dir" --quiet)
npm install --offline --ignore-scripts --no-save "./$tarball"

node "$test_dir/browser/build.mjs"

# On hosts where Playwright cannot install browsers (e.g. Ubuntu 26.04 for
# Playwright 1.58.2), fall back to cached executables: CHROMIUM_PATH and
# FIREFOX_PATH when set, else the newest entries in the browser cache.
if [[ -z ${CHROMIUM_PATH:-} || -z ${FIREFOX_PATH:-} ]] && ! npx playwright install --with-deps chromium firefox; then
  echo "warning: Playwright install failed; trying cached browser executables" >&2
  browsers_dir="${PLAYWRIGHT_BROWSERS_PATH:-$HOME/.cache/ms-playwright}"
  if [[ -z ${CHROMIUM_PATH:-} ]]; then
    CHROMIUM_PATH=$(ls -d "$browsers_dir"/chromium-*/chrome-linux*/chrome 2>/dev/null | sort -V | tail -n 1 || true)
  fi
  if [[ -z ${FIREFOX_PATH:-} ]]; then
    FIREFOX_PATH=$(ls -d "$browsers_dir"/firefox-*/firefox/firefox 2>/dev/null | sort -V | tail -n 1 || true)
  fi
  if [[ ! -x ${CHROMIUM_PATH:-} || ! -x ${FIREFOX_PATH:-} ]]; then
    echo "error: no cached Chromium/Firefox executables under $browsers_dir" >&2
    exit 1
  fi
  export CHROMIUM_PATH FIREFOX_PATH
fi

# Serve the project and check it in each engine.
python3 -I - "$test_dir/browser/run-distribution.mjs" <<'PY'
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
