#!/bin/bash
# Vendors docx 9.21.0's demo/ into upstream/ (ADR-0038 § Conformance). Executes nothing from SRC.
# Usage: vendor-upstream.sh SRC PYTHON
#   SRC    = the extracted tag tarball (docx-9.21.0/), read as data only
#   PYTHON = a python with Pillow (make-images.py)
set -euo pipefail
SRC="$1"; PY="$2"; HERE="$(cd "$(dirname "$0")" && pwd)"; DST="$HERE/upstream"
rm -rf "$DST"; mkdir -p "$DST"
cp "$SRC/LICENSE" "$DST/LICENSE"
# demo/index.ts is the interactive runner (inquirer, execa); exporting/browser.html loads a CDN script.
# Assets of unclear origin or licence stay out: templates (.docx/.dotx), Word style/numbering XML,
# vbaProject.bin, budget.xlsx, tone.wav, Pacifico.ttf (no licence statement in the file).
rsync -a --exclude=/index.ts --exclude=/exporting/browser.html \
  --exclude='*.docx' --exclude='*.dotx' --exclude='*.xml' --exclude='*.bin' --exclude='*.xlsx' --exclude='*.wav' \
  --exclude=/assets/Pacifico.ttf --exclude='/assets/CrimsonText-*' "$SRC/demo/" "$DST/demo/"
# getting-started/cv.ts holds the upstream author's real contact details and a third-party referee's
# name, job title, address and email: replace them with placeholders (recorded in replacements.txt).
sed -i \
  -e 's|PHONE_NUMBER = "[0-9]*"|PHONE_NUMBER = "+44 0000 000000"|' \
  -e 's|https://www\.linkedin\.com/in/[A-Za-z0-9_-]*|https://www.example.com/in/jane-doe|' \
  -e 's|text: "Dolan Miu"|text: "Jane Doe"|' \
  -e 's|www\.[a-z]*\.bio|www.example.com|' \
  -e 's|"Dr\. [^"]*Director of Postgraduate Studies[^"]*"|"Dr. Referee Name Director of Postgraduate Studies Department of Computer Science, Example University 1 Example Street, Example City EX1 1AA referee@example.com"|' \
  "$DST/demo/getting-started/cv.ts"
# Each replacement must have applied: a pattern that no longer matches would leave personal data in.
for p in '+44 0000 000000' 'www.example.com/in/jane-doe' 'text: "Jane Doe"' 'website www.example.com' 'referee@example.com'; do
  grep -qF -- "$p" "$DST/demo/getting-started/cv.ts" || { echo "vendor-upstream: replacement not applied: $p" >&2; exit 1; }
done
# Every image is replaced by a generated one of the same format and pixel size.
"$PY" -I "$HERE/../../../../spikes/0038-docxjs/make-images.py" "$DST/demo/assets" > "$DST/replacements.txt"
# The same 128x128 PNG is inlined as base64 in three demos: replace it too.
"$PY" -I - "$DST/demo" "$HERE/../../../../spikes/0038-docxjs" >> "$DST/replacements.txt" <<'PY'
import base64, io, re, struct, sys
sys.path.insert(0, sys.argv[2])
from importlib import import_module
pattern = import_module("make-images").pattern
for f in ["images/base64-images.ts", "images/image-from-buffer.ts", "images/image-in-merged-table-cell.ts"]:
    p = f"{sys.argv[1]}/{f}"; s = open(p).read()
    (old,) = re.findall(r"const imageBase64Data = `([^`]*)`", s)
    raw = base64.b64decode(old); assert raw[:8] == b"\x89PNG\r\n\x1a\n"
    w, h = struct.unpack(">II", raw[16:24])
    bio = io.BytesIO(); pattern(w, h, 99).save(bio, format="PNG")
    open(p, "w").write(s.replace(old, base64.b64encode(bio.getvalue()).decode()))
    print(f"demo/{f} (imageBase64Data)\tPNG\t({w}, {h})\t{len(raw)}\t{len(bio.getvalue())}")
PY
# Kaushan Script is OFL (its name table says so) but ships without the licence text: add it.
{ echo "Copyright (c) 2011, Pablo Impallari (www.impallari.com|impallari@gmail.com),"
  echo "Copyright (c) 2011, Igino Marini. (www.ikern.com|mail@iginomarini.com),"
  echo "with Reserved Font Name Kaushan Script."
  sed -n '/^This Font Software is licensed/,$p' "$SRC/demo/assets/CrimsonText-OFL.txt"; } > "$DST/demo/assets/KaushanScript-OFL.txt"
printf 'demo/getting-started/cv.ts (contact details)\tplaceholders\tphone, LinkedIn URL, name, personal website, referee line\n' >> "$DST/replacements.txt"
