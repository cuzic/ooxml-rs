"""Spike S1a (ADR-0037): generated stand-ins for the upstream demo images.

Usage: python3 -I make-images.py UPSTREAM_DIR OUTDIR   (OUTDIR outside the repo)

For every image that demos/modules/enums.mjs IMAGE_PATHS references from the
M1 demo modules (demo_text, demo_shape, demo_image), writes a generated image
of the same format and pixel size (ADR Q6: the upstream images are not
vendored; both libraries will use these stand-ins). Dimensions come from the
pinned clone's demos/common/images, so no network access is needed. For SVGs,
writes a simple valid SVG with the same viewBox (or width/height).

Also writes OUTDIR/manifest.json mapping each IMAGE_PATHS key to its file,
and prints a table with name, format, size and the source licence if the
file states one.

The upstream clone is untrusted input: it is only regex-read (enums.mjs) and
opened with Pillow / ElementTree (images). Nothing from it is executed.
"""

import colorsys
import hashlib
import json
import os
import re
import sys
import xml.etree.ElementTree as ET

M1_MODULES = ("demo_text.mjs", "demo_shape.mjs", "demo_image.mjs")


def strip_js_comments(src):
    """Remove /* */ and // comments, keeping string literals intact.

    Handles '...' "..." `...` (with ${} nesting). Regex literals containing
    '//' or '/*' would confuse it; the M1 demo modules have none.
    """
    out = []
    i, n = 0, len(src)
    state = "code"  # code, sq, dq, tpl
    tpl_stack = []  # one entry per open template literal: open ${ brace depth
    while i < n:
        c = src[i]
        nxt = src[i + 1] if i + 1 < n else ""
        if state == "code":
            if c == "/" and nxt == "*":
                end = src.find("*/", i + 2)
                i = n if end < 0 else end + 2
            elif c == "/" and nxt == "/":
                end = src.find("\n", i + 2)
                i = n if end < 0 else end
            elif c == "'":
                state = "sq"
                out.append(c)
                i += 1
            elif c == '"':
                state = "dq"
                out.append(c)
                i += 1
            elif c == "`":
                state = "tpl"
                tpl_stack.append(0)
                out.append(c)
                i += 1
            elif c == "{" and tpl_stack and tpl_stack[-1] > 0:
                tpl_stack[-1] += 1
                out.append(c)
                i += 1
            elif c == "}" and tpl_stack and tpl_stack[-1] > 0:
                tpl_stack[-1] -= 1
                if tpl_stack[-1] == 0:
                    state = "tpl"
                out.append(c)
                i += 1
            else:
                out.append(c)
                i += 1
        elif state in ("sq", "dq"):
            quote = "'" if state == "sq" else '"'
            out.append(c)
            if c == "\\" and i + 1 < n:
                out.append(src[i + 1])
                i += 2
            elif c == quote:
                state = "code"  # strings only start in code, so they end there
                i += 1
            else:
                i += 1
        else:  # tpl
            out.append(c)
            if c == "\\" and i + 1 < n:
                out.append(src[i + 1])
                i += 2
            elif c == "`":
                tpl_stack.pop()
                state = "code"
                i += 1
            elif c == "$" and nxt == "{":
                out.append(nxt)
                tpl_stack[-1] += 1
                state = "code"
                i += 2
            else:
                i += 1
    return "".join(out)


def parse_image_paths(enums_src):
    """Return {key: url} from the IMAGE_PATHS block (regex-read only)."""
    m = re.search(r"IMAGE_PATHS\s*=\s*\{(.*?)\n\};", enums_src, re.S)
    if not m:
        raise SystemExit("error: IMAGE_PATHS block not found in enums.mjs")
    block = m.group(1)
    pairs = re.findall(r"([A-Za-z0-9_]+)\s*:\s*\{\s*path\s*:\s*\"([^\"]+)\"\s*,?\s*\}", block)
    if not pairs:
        raise SystemExit("error: no IMAGE_PATHS entries parsed from enums.mjs")
    return dict(pairs)


def find_used_keys(modules_dir):
    """Keys referenced as IMAGE_PATHS.<key> in executed M1 module code."""
    keys = set()
    for mod in M1_MODULES:
        with open(os.path.join(modules_dir, mod), encoding="utf-8") as f:
            code = strip_js_comments(f.read())
        keys.update(re.findall(r"IMAGE_PATHS\.([A-Za-z0-9_]+)", code))
    return sorted(keys)


def key_colors(key):
    """Two deterministic contrasting RGB colors for a key."""
    h = int(hashlib.sha1(key.encode()).hexdigest(), 16) % 360 / 360.0
    c1 = tuple(int(v * 255) for v in colorsys.hsv_to_rgb(h, 0.55, 0.85))
    c2 = tuple(int(v * 255) for v in colorsys.hsv_to_rgb((h + 0.5) % 1.0, 0.65, 0.45))
    return c1, c2


def make_raster(path, fmt, width, height, key):
    from PIL import Image, ImageDraw

    c1, c2 = key_colors(key)
    img = Image.new("RGB", (width, height), c1)
    d = ImageDraw.Draw(img)
    d.rectangle([0, height // 2, width, height], fill=c2)  # bottom half
    d.ellipse(
        [width * 0.2, height * 0.2, width * 0.8, height * 0.8],
        outline=(255, 255, 255),
        width=max(1, min(width, height) // 100),
    )
    d.line([0, 0, width, height], fill=(255, 255, 255), width=max(1, min(width, height) // 200))
    bw = max(2, min(width, height) // 64)  # border
    d.rectangle([0, 0, width - 1, height - 1], outline=(32, 32, 32), width=bw)
    if fmt == "JPEG":
        img.save(path, "JPEG", quality=88)
    elif fmt == "GIF":
        img.save(path, "GIF")
    else:
        img.save(path, "PNG")


def svg_licence(data):
    m = re.search(r"creativecommons\.org/licenses/[A-Za-z0-9./-]+", data)
    if m:
        return "CC: " + m.group(0).split("licenses/", 1)[1]
    m = re.search(r"<cc:license[^>]*rdf:resource=\"([^\"]+)\"", data)
    if m:
        return m.group(1)
    m = re.search(r"(Copyright[^<\n]{0,60}|©[^\n<]{0,60})", data)
    if m:
        return m.group(1).strip()
    return None


def raster_licence(img):
    info = getattr(img, "info", {}) or {}
    for k, v in info.items():
        if not isinstance(v, str):  # skip binary chunks (icc_profile, ...)
            continue
        s = f"{k}={v}"
        if re.search(r"licen[cs]e|copyright|©|\bCC-BY\b|author|artist", s, re.I):
            return s[:80]
    try:
        exif = img.getexif() or {}
    except Exception:
        exif = {}
    for tag in (0x8298, 0x010E, 0x013B):  # Copyright, ImageDescription, Artist
        if exif.get(tag):
            return str(exif[tag])[:80]
    return None


def make_svg(path, width_attr, height_attr, viewBox, key):
    c1, c2 = key_colors(key)
    if viewBox:
        try:
            _, _, vbw, vgl_h = [float(v) for v in viewBox.split()]
        except ValueError:
            vbw, vgl_h = 300.0, 150.0
    else:
        vbw = float(re.sub(r"[^0-9.]", "", width_attr) or 300)
        vgl_h = float(re.sub(r"[^0-9.]", "", height_attr) or 150)
    vb_attr = f' viewBox="{viewBox}"' if viewBox else ""
    w_attr = f' width="{width_attr}"' if width_attr else ""
    h_attr = f' height="{height_attr}"' if height_attr else ""
    doc = f"""<svg xmlns="http://www.w3.org/2000/svg"{w_attr}{h_attr}{vb_attr}>
  <rect x="0" y="0" width="{vbw:g}" height="{vgl_h:g}" fill="#{c1[0]:02x}{c1[1]:02x}{c1[2]:02x}"/>
  <rect x="0" y="{vgl_h / 2:g}" width="{vbw:g}" height="{vgl_h / 2:g}" fill="#{c2[0]:02x}{c2[1]:02x}{c2[2]:02x}"/>
  <circle cx="{vbw / 2:g}" cy="{vgl_h / 2:g}" r="{min(vbw, vgl_h) / 4:g}" fill="none" stroke="white" stroke-width="{max(1, min(vbw, vgl_h) / 100):g}"/>
  <text x="{vbw / 2:g}" y="{vgl_h / 2:g}" text-anchor="middle" font-size="{max(8, min(vbw, vgl_h) / 8):g}" fill="white">{key}</text>
</svg>
"""
    with open(path, "w", encoding="utf-8") as f:
        f.write(doc)


def main(argv):
    if len(argv) != 3:
        raise SystemExit("usage: make-images.py UPSTREAM_DIR OUTDIR")
    upstream, outdir = argv[1], argv[2]
    spike_dir = os.path.dirname(os.path.abspath(__file__))
    if os.path.abspath(outdir) == spike_dir or os.path.abspath(outdir).startswith(spike_dir + os.sep):
        raise SystemExit("error: OUTDIR must be outside the repo")

    modules_dir = os.path.join(upstream, "modules")
    enums_path = os.path.join(modules_dir, "enums.mjs")
    if not os.path.isfile(enums_path):
        raise SystemExit(f"error: not found: {enums_path}")
    with open(enums_path, encoding="utf-8") as f:
        image_paths = parse_image_paths(f.read())
    img_dir = os.path.join(upstream, "demos", "common", "images")

    keys = find_used_keys(modules_dir)
    media_exts = {".aif", ".avi", ".m4v", ".mov", ".mp4", ".mpg", ".mp3", ".wav"}
    os.makedirs(outdir, exist_ok=True)
    manifest = {}
    rows = []
    for key in keys:
        url = image_paths.get(key)
        if url is None:
            raise SystemExit(f"error: {key} has no IMAGE_PATHS entry")
        base = os.path.basename(url.split("?", 1)[0].split("#", 1)[0])
        ext = os.path.splitext(base)[1].lower()
        if ext in media_exts:
            continue  # audio/video, not an image
        src = os.path.join(img_dir, base)
        if not os.path.isfile(src):
            raise SystemExit(f"error: {key}: source image not in clone: {src}")
        out_name = key + os.path.splitext(base)[1]
        out_path = os.path.join(outdir, out_name)
        if ext == ".svg":
            with open(src, encoding="utf-8", errors="replace") as f:
                data = f.read()
            try:
                root = ET.fromstring(data)
            except ET.ParseError as e:
                raise SystemExit(f"error: {key}: invalid SVG: {e}")
            w_attr = root.get("width", "")
            h_attr = root.get("height", "")
            viewBox = root.get("viewBox", "")
            make_svg(out_path, w_attr, h_attr, viewBox, key)
            fmt = "SVG"
            size = f"viewBox={viewBox or '-'} {w_attr}x{h_attr}"
            licence = svg_licence(data)
        else:
            from PIL import Image

            with Image.open(src) as img:
                img.load()
                fmt = img.format or ext.lstrip(".").upper()
                width, height = img.size
                licence = raster_licence(img)
            make_raster(out_path, fmt, width, height, key)
            size = f"{width}x{height}"
        manifest[key] = {
            "file": out_name,
            "format": fmt,
            "size": size,
            "source_url": url,
            "source_file": f"demos/common/images/{base}",
            "licence": licence,
        }
        rows.append((key, out_name, fmt, size, licence or "-"))

    with open(os.path.join(outdir, "manifest.json"), "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2, sort_keys=True)
        f.write("\n")

    w = [max(len(r[i]) for r in rows + [("key", "file", "format", "size")]) for i in range(4)]
    print(f"{'key':<{w[0]}}  {'file':<{w[1]}}  {'format':<{w[2]}}  {'size':<{w[3]}}  licence")
    for key, name, fmt, size, lic in rows:
        print(f"{key:<{w[0]}}  {name:<{w[1]}}  {fmt:<{w[2]}}  {size:<{w[3]}}  {lic}")
    print(f"wrote {len(rows)} images + manifest.json to {outdir}")


if __name__ == "__main__":
    main(sys.argv)
