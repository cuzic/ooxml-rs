"""Spike S1 (ADR-0038): replace the demo images with generated stand-ins.

Usage: python3 -I make-images.py ASSETS_DIR   (a copy of demo/assets, outside the repo)

Every png/jpg/jpeg/gif/bmp/svg under ASSETS_DIR is overwritten in place with a
generated image of the same format and pixel size (svg: same width/height or
viewBox). Prints name, format, size, original bytes, new bytes. The files are
untrusted input: only their headers are read (Pillow / regex).
"""
import os, re, sys
from PIL import Image

def pattern(w, h, seed):
    im = Image.new("RGB", (w, h))
    px = im.load()
    for y in range(h):
        for x in range(w):
            px[x, y] = ((x * 255 // max(w, 1) + seed * 40) % 256,
                        (y * 255 // max(h, 1)) % 256,
                        ((x // 8 + y // 8) % 2) * 160 + 40)
    return im

def main(root):
    seed = 0
    for dp, _, fs in sorted(os.walk(root)):
        for f in sorted(fs):
            p = os.path.join(dp, f)
            ext = f.rsplit(".", 1)[-1].lower()
            old = os.path.getsize(p)
            seed += 1
            if ext in ("png", "jpg", "jpeg", "gif", "bmp"):
                with Image.open(p) as im:
                    fmt, size = im.format, im.size
                img = pattern(*size, seed)
                if fmt == "BMP": img = img.quantize(256)  # 8-bit palette: 1/3 the size
                img.save(p, format=fmt)
            elif ext == "svg":
                s = open(p, encoding="utf-8", errors="replace").read()
                m = re.search(r'viewBox="[^"]*?([\d.]+)[ ,]+([\d.]+)"', s)
                w = re.search(r'<svg[^>]*?\swidth="([\d.]+)', s)
                h = re.search(r'<svg[^>]*?\sheight="([\d.]+)', s)
                W = w.group(1) if w else (m.group(1) if m else "100")
                H = h.group(1) if h else (m.group(2) if m else "100")
                size, fmt = (W, H), "SVG"
                open(p, "w").write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}"><rect width="{W}" height="{H}" fill="#3366cc"/><circle cx="{float(W)/2}" cy="{float(H)/2}" r="{min(float(W),float(H))/3}" fill="#ffcc33"/></svg>')
            else:
                continue
            print(f"{os.path.relpath(p, root)}\t{fmt}\t{size}\t{old}\t{os.path.getsize(p)}")

if __name__ == "__main__":
    main(sys.argv[1])
