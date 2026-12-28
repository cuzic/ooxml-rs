#!/bin/bash
# Spike S1 (ADR-0038): fetch the pinned upstream docx 9.21.0 source and its npm
# deps OUTSIDE any container, into OUT. Nothing downloaded is run here
# (npm --ignore-scripts); demos run later in a --network none container.
#
# Usage: fetch-upstream.sh OUT   (OUT outside this repo)
set -euo pipefail
OUT="$1"; HERE="$(cd "$(dirname "$0")" && pwd)"
case "$OUT" in "$HERE"*|"$HERE"/*) echo "OUT must be outside the repo" >&2; exit 2;; esac
mkdir -p "$OUT/src" "$OUT/deps"
cd "$OUT"
curl -fsSL -o docx-9.21.0.tar.gz https://github.com/dolanmiu/docx/archive/refs/tags/9.21.0.tar.gz
sha256sum docx-9.21.0.tar.gz | tee docx-9.21.0.tar.gz.sha256
echo "tag object: $(git ls-remote https://github.com/dolanmiu/docx refs/tags/9.21.0 'refs/tags/9.21.0^{}' | tr '\n' ' ')"
tar -xzf docx-9.21.0.tar.gz -C src
# Dependency versions: package.json of the tag (fflate ^0.8.3, nanoid ^6.0.1);
# parse5/domhandler/adapter are devDependencies the docx/html entry imports.
(cd deps && echo '{"private":true,"type":"module"}' > package.json &&
 npm install --ignore-scripts --no-audit --no-fund fflate@0.8.3 nanoid@6.0.1 tsx@4 css-select@7 css-what@8 \
   parse5@8.0.1 domhandler@6.0.1 parse5-htmlparser2-tree-adapter@8.0.1 && npm ls --depth=0 --all >../deps-versions.txt)
# run/: a copy of the tag with stand-in images and node_modules; mounted read-only.
rm -rf run && mkdir run && cp -r src/docx-9.21.0/demo src/docx-9.21.0/src src/docx-9.21.0/package.json run/ && cp -r deps/node_modules run/node_modules
"$OUT/venv/bin/python" -I "$HERE/make-images.py" run/demo/assets | tee images-table.txt
# tsconfig with the aliases of the tag's tsconfig.json plus the sub-entries.
python3 -I - <<'PY'
import json
p = {"@util/*":["./src/util/*"],"@export/*":["./src/export/*"],"@file/*":["./src/file/*"],"@shared":["./src/shared/index.ts"],"tests/*":["./src/tests/*"],"docx":["./src/index.ts"]}
for m in "shapes watermarks charts math layout html macros embedded-files editor signature-lines bibliography".split():
    p["docx/"+m] = [f"./src/{m}/index.ts"]
json.dump({"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","baseUrl":".","paths":p}}, open("run/tsconfig.json","w"), indent=1)
PY
