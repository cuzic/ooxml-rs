"""Vendor PptxGenJS v4.0.1 demos/modules into upstream/ (ADR-0037 § Conformance, Q6).

Usage: python3 -E -P vendor-upstream.py <PptxGenJS checkout at v4.0.1> <out dir>

The checkout is untrusted input: nothing in it is executed. Image headers are read only for their
format and pixel size; every image (remote IMAGE_PATHS and data URIs in media.mjs) is replaced by
a generated one of the same format and size, so no third-party image is redistributed.
"""

import base64
import hashlib
import io
import re
import shutil
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageDraw

MODULES = [
    "demo_chart.mjs", "demo_image.mjs", "demo_master.mjs", "demo_media.mjs", "demo_shape.mjs",
    "demo_table.mjs", "demo_text.mjs", "enums.mjs", "enums_charts.mjs", "enums_tables.mjs",
    "masters.mjs", "media.mjs",
]
MEDIA = ["sample.aif", "sample.avi", "sample.m4v", "sample.mov", "sample.mp4", "sample.mpg",
         "sample.mp3", "sample.wav", "earth-big.mp4"]


def colour(name: str) -> tuple[int, int, int]:
    h = hashlib.sha256(name.encode()).digest()
    return h[0], h[1], h[2]


def raster(name: str, fmt: str, size: tuple[int, int], mode: str, frames: int) -> bytes:
    w, h = size
    base = colour(name)

    def frame(k: int) -> Image.Image:
        im = Image.new("RGB", size, base)
        d = ImageDraw.Draw(im)
        d.rectangle([w // 8, h // 8, w - 1 - w // 8, h - 1 - h // 8], outline=(255, 255, 255), width=max(1, min(w, h) // 40))
        d.line([0, 0, w - 1, h - 1], fill=(255 - base[0], 255 - base[1], 255 - base[2]), width=max(1, min(w, h) // 60))
        d.text((w // 6, h // 6 + k * 4), f"{name} {w}x{h}", fill=(255, 255, 255))
        return im

    out = io.BytesIO()
    if fmt == "GIF":
        imgs = [frame(k).convert("P") for k in range(2 if frames > 1 else 1)]
        imgs[0].save(out, "GIF", save_all=frames > 1, append_images=imgs[1:], duration=200, loop=0)
    elif fmt == "JPEG":
        frame(0).save(out, "JPEG", quality=70)
    else:
        im = frame(0)
        im = im.convert(mode) if mode in ("RGB", "RGBA", "P", "L", "LA") else im
        im.save(out, "PNG", optimize=True)
    return out.getvalue()


def svg_attrs(text: str) -> tuple[str, str, str]:
    root = re.search(r"<svg\b[^>]*>", text, re.S).group(0)
    get = lambda a: (m.group(1) if (m := re.search(rf'\s{a}="([^"]*)"', root)) else "")
    return get("width"), get("height"), get("viewBox")


def svg(name: str, width: str, height: str, view_box: str) -> str:
    r, g, b = colour(name)
    attrs = "".join(f' {k}="{v}"' for k, v in (("width", width), ("height", height), ("viewBox", view_box)) if v)
    return (f'<svg xmlns="http://www.w3.org/2000/svg"{attrs}>'
            f'<rect x="0" y="0" width="100%" height="100%" fill="#{r:02X}{g:02X}{b:02X}"/></svg>')


def describe(data: bytes) -> tuple[str, tuple[int, int], str, int]:
    im = Image.open(io.BytesIO(data))
    return im.format, im.size, im.mode, getattr(im, "n_frames", 1)


def main(src: Path, out: Path) -> None:
    mods = src / "demos" / "modules"
    imgs = src / "demos" / "common" / "images"
    (out / "images").mkdir(parents=True, exist_ok=True)
    (out / "media").mkdir(parents=True, exist_ok=True)
    for m in MODULES:
        shutil.copyfile(mods / m, out / m)
    shutil.copyfile(src / "LICENSE", out / "LICENSE")
    log: list[str] = []

    def local(rel: str) -> str:
        return f'decodeURIComponent(new URL("./{rel}", import.meta.url).pathname)'

    # enums.mjs: IMAGE_PATHS → generated local files (query strings dropped).
    enums = (out / "enums.mjs").read_text(encoding="utf-8")

    def repl(m: re.Match) -> str:
        url = m.group(1)
        file = url.split("?")[0].rsplit("/", 1)[1]
        if "/media/" in url:
            return f"path: {local('media/' + file)}"
        dest = out / "images" / file
        if not dest.exists():
            data = (imgs / file).read_bytes()
            if file.lower().endswith(".svg"):
                dest.write_text(svg(file, *svg_attrs(data.decode("utf-8", "replace"))), encoding="utf-8")
                log.append(f"images/{file}: generated SVG, same width/height/viewBox as upstream")
            else:
                fmt, size, mode, frames = describe(data)
                dest.write_bytes(raster(file, fmt, size, mode, frames))
                log.append(f"images/{file}: generated {fmt} {size[0]}x{size[1]}" + (" (2 frames; upstream is animated)" if frames > 1 else ""))
        return f"path: {local('images/' + file)}"

    enums, n = re.subn(r'path:\s*"([^"]+)"', repl, enums)
    assert n == 30, n
    (out / "enums.mjs").write_text(enums, encoding="utf-8")

    # demo_master.mjs: the one remote background outside IMAGE_PATHS.
    master = (out / "demo_master.mjs").read_text(encoding="utf-8")
    old = '"https://raw.githubusercontent.com/gitbrent/PptxGenJS/v2.1.0/examples/images/title_bkgd_alt.jpg"'
    assert master.count(old) == 1
    fmt, size, mode, frames = describe((imgs / "title_bkgd_alt.jpg").read_bytes())
    (out / "images" / "title_bkgd_alt.jpg").write_bytes(raster("title_bkgd_alt.jpg", fmt, size, mode, frames))
    log.append(f"images/title_bkgd_alt.jpg: generated {fmt} {size[0]}x{size[1]} (size of demos/common/images/title_bkgd_alt.jpg)")
    (out / "demo_master.mjs").write_text(master.replace(old, local("images/title_bkgd_alt.jpg")), encoding="utf-8")

    # media.mjs: every embedded image (base64 data URIs and raw SVG strings).
    media = (out / "media.mjs").read_text(encoding="utf-8")

    def b64(m: re.Match) -> str:
        name, prefix, kind, payload = m.group(1), m.group(2), m.group(3), m.group(4)
        data = base64.b64decode(payload)
        if kind == "svg+xml":
            new = svg(name, *svg_attrs(data.decode("utf-8", "replace"))).encode()
            log.append(f"media.mjs {name}: generated SVG, same width/height/viewBox")
        else:
            fmt, size, mode, frames = describe(data)
            new = raster(name, fmt, size, mode, frames)
            log.append(f"media.mjs {name}: generated {fmt} {size[0]}x{size[1]}")
        return f'{m.group(0)[:m.start(2) - m.start(0)]}{prefix}{base64.b64encode(new).decode()}{m.group(5)}'

    media, n = re.subn(r'export const (\w+) =\s*["\']((?:data:)?image/(png|jpeg|gif|svg\+xml);base64,)([A-Za-z0-9+/=]+)(["\'])', b64, media)
    assert n == 18, n

    def raw(m: re.Match) -> str:
        log.append(f"media.mjs {m.group(1)}: generated SVG, same width/height/viewBox")
        return f"export const {m.group(1)} =\n\t'{svg(m.group(1), *svg_attrs(m.group(2)))}'"

    media, n = re.subn(r"export const (\w+) =\s*'(<svg\b.*?</svg>)'", raw, media, flags=re.S)
    assert n == 5, n
    (out / "media.mjs").write_text(media, encoding="utf-8")

    for f in MEDIA:
        ext = f.rsplit(".", 1)[1]
        if ext in ("mp3", "wav", "aif"):
            args = ["-f", "lavfi", "-i", "sine=frequency=440:duration=1"]
        else:
            args = ["-f", "lavfi", "-i", "testsrc=size=320x180:rate=25:duration=1"]
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", *args, "-fflags", "+bitexact", "-flags", "+bitexact",
                        "-map_metadata", "-1", str(out / "media" / f)], check=True)
        log.append(f"media/{f}: generated 1 s {'tone' if ext in ('mp3', 'wav', 'aif') else 'test pattern 320x180'}")

    (out / "replacements.txt").write_text("\n".join(sorted(log)) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]))
