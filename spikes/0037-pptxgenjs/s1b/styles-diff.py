"""Spike S1b item 6: default text style, theme colours and fonts, ours vs upstream.

Usage: python3 -I styles-diff.py OURS.pptx UPSTREAM.pptx

Reads ppt/theme/theme1.xml and ppt/slideMasters/slideMaster1.xml from each
deck and prints the colour scheme, the major/minor latin typefaces, and the
title/body/other default run sizes and colours side by side. Parts containing
a DOCTYPE or ENTITY declaration are refused. stdlib only.
"""

import sys
import xml.etree.ElementTree as ET
import zipfile

A = '{http://schemas.openxmlformats.org/drawingml/2006/main}'


def part(zf, name):
    data = zf.read(name)
    if b'<!DOCTYPE' in data or b'<!ENTITY' in data:
        raise SystemExit(f'refused: active DTD content in {name}')
    return ET.fromstring(data)


def color(el):
    if el is None:
        return None
    for tag, key in (('srgbClr', 'srgb'), ('schemeClr', 'scheme'), ('sysClr', 'sys')):
        c = el.find(f'{A}{tag}')
        if c is not None:
            return f"{key}={c.get('val') or c.get('lastClr')}"
    return None


def scheme(theme):
    out = {}
    for child in theme.find(f'{A}themeElements/{A}clrScheme') or []:
        out[child.tag[len(A):]] = color(child)
    return out


def fonts(theme):
    out = {}
    fs = theme.find(f'{A}themeElements/{A}fontScheme')
    for key in ('majorFont', 'minorFont'):
        latin = fs.find(f'{A}{key}/{A}latin') if fs is not None else None
        out[key] = latin.get('typeface') if latin is not None else None
    return out


def txstyles(master):
    out = {}
    ts = master.find('{http://schemas.openxmlformats.org/presentationml/2006/main}txStyles')
    for key, lvl in (('titleStyle', 'lvl1pPr'), ('bodyStyle', 'lvl1pPr'), ('otherStyle', 'lvl1pPr')):
        st = ts.find(f'{{http://schemas.openxmlformats.org/presentationml/2006/main}}{key}') \
            if ts is not None else None
        rpr = st.find(f'{A}{lvl}/{A}defRPr') if st is not None else None
        out[key] = {
            'sz': rpr.get('sz') if rpr is not None else None,
            'color': color(rpr.find(f'{A}solidFill') if rpr is not None else None),
        }
    return out


def main(argv):
    if len(argv) != 3:
        raise SystemExit('usage: styles-diff.py OURS.pptx UPSTREAM.pptx')
    rows = []
    for label, path in (('ours', argv[1]), ('upstream', argv[2])):
        with zipfile.ZipFile(path) as zf:
            names = set(zf.namelist())
            theme = part(zf, 'ppt/theme/theme1.xml')
            master = next(n for n in names
                           if n.startswith('ppt/slideMasters/') and n.endswith('.xml')
                           and '/_rels/' not in n)
            rows.append((label, scheme(theme), fonts(theme), txstyles(part(zf, master))))
    (lo, so, fo, to), (lu, su, fu, tu) = rows
    print(f'{"item":<22}{lo:<28}{lu}')
    for k in sorted(set(so) | set(su)):
        print(f'{("theme." + k):<22}{str(so.get(k)):<28}{su.get(k)}')
    for k in ('majorFont', 'minorFont'):
        print(f'{("font." + k):<22}{str(fo.get(k)):<28}{fu.get(k)}')
    for k in ('titleStyle', 'bodyStyle', 'otherStyle'):
        print(f'{(k + " lvl1"):<22}{str(to.get(k)):<28}{tu.get(k)}')


if __name__ == '__main__':
    main(sys.argv)
