#!/bin/bash
# reports non-zero bytes.
#
# Usage: tla/run-matrix.sh OUT   (OUT outside the repo; cargo via heavy.sh)
# Native ESM over a static server in Chromium/Firefox/WebKit, plus
# Vite/webpack/esbuild/Rollup bundles loaded in Chromium.
set -euo pipefail

if [ "$#" -ne 1 ]; then
	echo "usage: run-matrix.sh OUT" >&2
	exit 2
fi
S1B="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$S1B/../../.." && pwd)"
OUT="$1"
case "$OUT" in /*) ;; *) OUT="$(pwd)/$OUT" ;; esac
case "$OUT" in "$REPO"|"$REPO"/*) echo "error: OUT must be outside the repo" >&2; exit 2 ;; esac

npm --prefix "$REPO/packages/pptx" ci
bash "$REPO/packages/pptx/build.sh"

work="$OUT/matrix"
mkdir -p "$work"
cp "$S1B/package.json" "$work/"
cp "$S1B/package-lock.json" "$work/"
cp -r "$S1B/tla" "$work/"
cd "$work"
npm ci --ignore-scripts
tarball=$(npm pack "$REPO/packages/pptx" --quiet)
npm install --offline --ignore-scripts --no-save "./$tarball"
cp tla/native.html ./native.html

WASM=node_modules/@ooxml-rs/pptx/wasm/ooxml_pptx_wasm_bg.wasm
npx vite build --config tla/vite.config.js
node tla/webpack.config.js
node tla/esbuild.mjs
cp "$WASM" dist/esbuild/
npx rollup --config tla/rollup.config.js
cp "$WASM" dist/rollup/

for b in vite webpack esbuild rollup; do
	file=dist/$b/bundle.mjs
	[ "$b" = esbuild ] && file=dist/esbuild/entry.js
	cat >"check-$b.html" <<HTML
<!doctype html><meta charset="utf8"><title>s1b $b</title>
<body>Running</body>
<script type="module" src="/$file"></script>
HTML
done

if [[ -z ${CHROMIUM_PATH:-} || -z ${FIREFOX_PATH:-} || -z ${WEBKIT_PATH:-} ]]; then
	npx playwright install chromium firefox webkit || echo "Trying available browsers" >&2
fi

# Serve the project and check every matrix cell, keeping going on failure.
python3 -I - <<'PY'
import json
import subprocess
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread

cells = [(e, '/native.html') for e in ('chromium', 'firefox', 'webkit')]
cells += [('chromium', f'/check-{b}.html') for b in ('vite', 'webpack', 'esbuild', 'rollup')]
results = []
with ThreadingHTTPServer(('127.0.0.1', 0), SimpleHTTPRequestHandler) as server:
	Thread(target=server.serve_forever, daemon=True).start()
	origin = f'http://127.0.0.1:{server.server_port}'
	for engine, path in cells:
		proc = subprocess.run(['node', 'tla/check.mjs', engine, origin + path],
			text=True, capture_output=True, timeout=120)
		ok = proc.returncode == 0
		results.append({'cell': f'{engine} {path}', 'ok': ok,
			'output': (proc.stdout + proc.stderr).strip().splitlines()})
with open('matrix.json', 'w') as f:
	json.dump(results, f, indent=1)
for r in results:
	print(('OK  ' if r['ok'] else 'FAIL'), r['cell'], *r['output'])
PY
