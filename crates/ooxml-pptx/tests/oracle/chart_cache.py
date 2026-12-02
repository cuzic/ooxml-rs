"""ADR-0027 independent XML and python-pptx cache checks for the POI bars."""
import json
import re
from xml.etree import ElementTree
from zipfile import ZipFile

import readback

C = "{http://schemas.openxmlformats.org/drawingml/2006/chart}"


def xml_cache(source):
    typed_ref = list(source)[0]
    numeric = typed_ref.tag == C + "numRef"
    cache = typed_ref.find(C + ("numCache" if numeric else "strCache"))
    count = cache.find(C + "ptCount")
    result = {"count": int(count.get("val")) if count is not None else None,
              "points": []}
    for point in cache.findall(C + "pt"):
        row = [int(point.get("idx")), point.findtext(C + "v")]
        if numeric:
            row.extend([float(row[1]), point.get("formatCode")])
        result["points"].append(row)
    if numeric:
        result["format"] = cache.findtext(C + "formatCode")
    return {"formula": typed_ref.findtext(C + "f"), "cache": result}


def main(out, site):
    presentation, _, _, _ = readback.import_pptx(site)
    for name in ("chart-cache", "chart-cache-sparse"):
        path = out / (name + ".pptx")
        with ZipFile(path) as package:
            data = package.read("ppt/charts/chart1.xml")
            if re.search(rb"<!\s*(?:DOCTYPE|ENTITY)\b", data, re.I) or b"\0" in data:
                raise ValueError("unsupported chart XML")
            root = ElementTree.fromstring(data)
        series_element = root.find(f"{C}chart/{C}plotArea/{C}barChart/{C}ser")
        expected = {k: int(series_element.find(C + k).get("val")) for k in ("idx", "order")}
        expected.update({k: xml_cache(series_element.find(C + k)) for k in ("tx", "cat", "val")})
        assert json.loads((out / (name + ".json")).read_bytes()) == [expected], name
        chart = next(shape.chart for shape in presentation(path).slides[0].shapes if shape.has_chart)
        assert chart.series[0].name == expected["tx"]["cache"]["points"][0][1]
        assert [category.label for category in chart.plots[0].categories] == [
            row[1] for row in expected["cat"]["cache"]["points"]
        ]
        values = {row[0]: row[2] for row in expected["val"]["cache"]["points"]}
        assert list(chart.series[0].values) == [
            values.get(i) for i in range(expected["val"]["cache"]["count"])
        ]
    print("ADR-0027 chart cache: XML and python-pptx matched two packages")
