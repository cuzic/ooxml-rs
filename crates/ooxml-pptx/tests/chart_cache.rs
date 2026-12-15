use ooxml_core::Package;
use ooxml_pptx::{BarChart, ChartCache, ChartSetting, ChartSource, Presentation};
use ooxml_schema::dml::{BarDirectionValues, BarGroupingValues};

const SLIDE: &str = "ppt/slides/slide1.xml";
const RELS: &str = "ppt/slides/_rels/slide1.xml.rels";
const CHART: &str = "ppt/charts/chart1.xml";
const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

fn fixture() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../reference/fixtures/pptx/poi/bar-chart.pptx"
    ))
    .unwrap()
}

fn changed(part: &str, f: impl FnOnce(String) -> String) -> Vec<u8> {
    let mut package = Package::from_bytes(fixture()).unwrap();
    let original = String::from_utf8(package.read_part(part).unwrap()).unwrap();
    let output = f(original.clone());
    assert_ne!(original, output);
    package.set_part(part, output.into_bytes()).unwrap();
    package.to_bytes().unwrap()
}

fn raw_chart(plot: &str) -> Vec<u8> {
    changed(CHART, |_| {
        format!(
            r#"<c:chartSpace xmlns:c="{C}" xmlns:mc="{MC}" xmlns:x="urn:unsupported"><c:chart><c:plotArea>{plot}</c:plotArea></c:chart></c:chartSpace>"#
        )
    })
}

fn bars(series: &str) -> String {
    format!("<c:barChart><c:barDir/>{series}</c:barChart>")
}

fn series(data: &str) -> String {
    format!(r#"<c:ser><c:idx val="3"/><c:order val="2"/>{data}</c:ser>"#)
}

fn read(bytes: Vec<u8>, id: u32) -> ooxml_pptx::Result<BarChart> {
    let mut deck = Presentation::from_bytes(bytes).unwrap();
    let baseline = deck.to_bytes().unwrap();
    let result = deck.bar_chart(0, id);
    assert!(
        deck.to_bytes().unwrap() == baseline,
        "chart read changed package bytes"
    );
    result
}

fn reject(bytes: Vec<u8>, id: u32, kind: &str) {
    let error = read(bytes, id).unwrap_err();
    assert_eq!(error.kind(), kind, "{error:?}");
    assert!(error.cell().is_none());
}

#[test]
fn reads_saved_poi_series_without_following_the_workbook() {
    let chart = read(fixture(), 2).unwrap();
    assert!(chart.other_plot_groups.is_empty());
    let [group] = &chart.groups[..] else {
        panic!("one group")
    };
    assert_eq!(
        group.direction,
        ChartSetting::Known(BarDirectionValues::Bar)
    );
    assert_eq!(
        group.grouping,
        Some(ChartSetting::Known(BarGroupingValues::Clustered))
    );
    let [series] = &group.series[..] else {
        panic!("one series")
    };
    assert_eq!((series.idx, series.order), (0, 0));
    let ChartSource::Ref {
        formula,
        cache: Some(ChartCache::Strings {
            declared_count,
            points,
        }),
    } = &series.name
    else {
        panic!("expected cached title");
    };
    assert_eq!(formula, "Sheet1!$B$1");
    assert_eq!(*declared_count, Some(1));
    assert_eq!(points[0].value, "Sales");
    let ChartSource::Ref {
        formula,
        cache:
            Some(ChartCache::Numbers {
                declared_count,
                format_code,
                points,
            }),
    } = &series.values
    else {
        panic!("expected cached values");
    };
    assert_eq!(formula, "Sheet1!$B$2:$B$5");
    assert_eq!(*declared_count, Some(4));
    assert_eq!(format_code.as_deref(), Some("General"));
    assert_eq!(
        points.iter().map(|p| p.value.value).collect::<Vec<_>>(),
        [8.200000000000001, 3.2, 1.4, 1.2]
    );
    assert_eq!(points[0].value.raw, "8.200000000000001");

    // A missing embedded workbook does not affect the read of chart data.
    let no_external_data = changed(CHART, |s| s.replace("rId1", "missingWorkbook"));
    assert_eq!(read(no_external_data, 2).unwrap(), chart);
}

#[test]
fn chart_cache_ignores_chart_group_and_cache_extensions() {
    let expected = read(fixture(), 2).unwrap();
    // The first extension occurs in LibreOffice's tdf114821.pptx fixture.
    // The second has series-like content in an unrelated extension namespace.
    let extension = r#"<c:extLst>
      <c:ext uri="{56B9EC1D-385E-4148-901F-78D8002777C0}">
        <c16r3:dataDisplayOptions16 xmlns:c16r3="http://schemas.microsoft.com/office/drawing/2017/03/chart">
          <c16r3:dispNaAsBlank val="1"/>
        </c16r3:dataDisplayOptions16>
      </c:ext>
      <c:ext uri="urn:example:chart-extension">
        <x:shadowSeries xmlns:x="urn:example:chart-extension">
          <c:ser><c:idx val="99"/><c:order val="88"/>
            <c:val><c:numLit><c:pt idx="0"><c:v>123</c:v></c:pt></c:numLit></c:val>
          </c:ser>
        </x:shadowSeries>
      </c:ext>
    </c:extLst>"#;

    for parent in ["chart", "barChart", "numCache"] {
        let input = changed(CHART, |xml| {
            let closing = format!("</c:{parent}>");
            assert_eq!(xml.matches(&closing).count(), 1, "{parent}");
            xml.replacen(&closing, &format!("{extension}{closing}"), 1)
        });
        assert_eq!(read(input, 2).expect(parent), expected, "{parent}");
    }
}

#[test]
fn reads_bar_grouping_defaults_and_stored_values() {
    use BarGroupingValues::{Clustered, PercentStacked, Stacked, Standard};
    use ChartSetting::{Known, Unknown};

    for (element, expected) in [
        ("", None),
        ("<c:grouping/>", Some(Known(Clustered))),
        (r#"<c:grouping val="standard"/>"#, Some(Known(Standard))),
        (r#"<c:grouping val="stacked"/>"#, Some(Known(Stacked))),
        (
            r#"<c:grouping val="percentStacked"/>"#,
            Some(Known(PercentStacked)),
        ),
        (
            r#"<c:grouping val="futureGrouping"/>"#,
            Some(Unknown("futureGrouping".into())),
        ),
    ] {
        let chart = read(raw_chart(&bars(element)), 2).unwrap();
        let [group] = chart.groups.as_slice() else {
            panic!("expected one group for {element:?}");
        };
        assert_eq!(group.grouping, expected, "{element:?}");
    }
}

#[test]
fn keeps_document_order_and_sparse_indices_with_bounded_allocation() {
    let first = series(
        r#"<c:tx><c:v>Title &amp; _x0041_</c:v></c:tx>
        <c:cat><c:strLit><c:pt idx="9"><c:v>cat</c:v></c:pt></c:strLit></c:cat>
        <c:val><c:numLit><c:formatCode>0.00</c:formatCode><c:ptCount val="4294967295"/>
          <c:pt idx="4294967294" formatCode="0.0"><c:v>-.5e+2</c:v></c:pt>
          <c:pt idx="0"><c:v>-0</c:v></c:pt></c:numLit></c:val>"#,
    );
    let second = r#"<c:ser><c:idx val="01"/><c:order val="0"/></c:ser>"#;
    let chart = read(raw_chart(&format!(
        "<c:lineChart/>{}<c:barChart><c:barDir val=\"future\"/><c:grouping/></c:barChart><c:pieChart/>",
        bars(&format!("{first}{second}"))
    )), 2).unwrap();
    assert_eq!(chart.other_plot_groups, ["lineChart", "pieChart"]);
    assert_eq!(chart.groups.len(), 2);
    assert_eq!(
        chart.groups[0].direction,
        ChartSetting::Known(BarDirectionValues::Column)
    );
    assert_eq!(chart.groups[0].grouping, None);
    assert_eq!(
        chart.groups[1].direction,
        ChartSetting::Unknown("future".into())
    );
    assert!(chart.groups[1].series.is_empty());
    assert_eq!(
        chart.groups[0]
            .series
            .iter()
            .map(|s| (s.idx, s.order))
            .collect::<Vec<_>>(),
        [(3, 2), (1, 0)]
    );
    let first = &chart.groups[0].series[0];
    let ChartSource::Literal(ChartCache::Strings { points, .. }) = &first.name else {
        panic!("literal name")
    };
    assert_eq!(
        (points[0].idx, points[0].value.as_str()),
        (0, "Title & _x0041_")
    );
    let ChartSource::Literal(ChartCache::Numbers {
        declared_count,
        format_code,
        points,
    }) = &first.values
    else {
        panic!("literal numbers")
    };
    assert_eq!(*declared_count, Some(u32::MAX));
    assert_eq!(format_code.as_deref(), Some("0.00"));
    assert_eq!(
        points.iter().map(|p| p.idx).collect::<Vec<_>>(),
        [u32::MAX - 1, 0]
    );
    assert_eq!(points[0].value.format_code.as_deref(), Some("0.0"));
    assert_eq!(points[0].value.value, -50.0);
    assert!(points[1].value.value.is_sign_negative());
}

#[test]
fn reads_all_other_transitional_plot_group_names_in_document_order() {
    // CT_PlotArea in the vendored Transitional chart XSD. Use a different
    // order from the schema so schema order cannot satisfy the assertion.
    let expected = [
        "surface3DChart",
        "stockChart",
        "areaChart",
        "line3DChart",
        "bubbleChart",
        "bar3DChart",
        "pieChart",
        "radarChart",
        "doughnutChart",
        "surfaceChart",
        "lineChart",
        "ofPieChart",
        "pie3DChart",
        "scatterChart",
        "area3DChart",
    ];
    let plot = format!(
        "<c:layout/>{}<c:barChart><c:barDir/></c:barChart>{}<c:catAx/><c:valAx/><c:extLst/>",
        expected[..6]
            .iter()
            .map(|name| format!("<c:{name}/>"))
            .collect::<String>(),
        expected[6..]
            .iter()
            .map(|name| format!("<c:{name}/>"))
            .collect::<String>(),
    );

    let chart = read(raw_chart(&plot), 2).unwrap();
    assert_eq!(chart.groups.len(), 1);
    assert_eq!(chart.other_plot_groups, expected);
}

#[test]
fn distinguishes_missing_empty_and_unsupported_sources() {
    let source = series(
        r#"<c:tx><c:strRef><c:f><![CDATA[ '[1]Sheet'!$A$1 ]]></c:f></c:strRef></c:tx>
        <c:cat><c:multiLvlStrRef><c:f>Sheet!$A$1:$B$2</c:f><c:multiLvlStrCache/></c:multiLvlStrRef></c:cat>
        <c:val><c:numRef><c:f>Sheet!$C$1</c:f><c:numCache><c:ptCount val="0"/></c:numCache></c:numRef></c:val>"#,
    );
    let chart = read(raw_chart(&bars(&source)), 2).unwrap();
    let series = &chart.groups[0].series[0];
    assert_eq!(
        series.name,
        ChartSource::Ref {
            formula: " '[1]Sheet'!$A$1 ".into(),
            cache: None
        }
    );
    assert_eq!(
        series.categories,
        ChartSource::Unsupported {
            element: "multiLvlStrRef".into(),
            formula: "Sheet!$A$1:$B$2".into()
        }
    );
    assert_eq!(
        series.values,
        ChartSource::Ref {
            formula: "Sheet!$C$1".into(),
            cache: Some(ChartCache::Numbers {
                declared_count: Some(0),
                format_code: None,
                points: Vec::new()
            })
        }
    );
}

#[test]
fn reads_numeric_category_reference_and_cached_points() {
    // This category cache shape occurs in the pinned ShapeCrawler 021 deck.
    let source = series(
        r#"<c:cat><c:numRef><c:f>Графики!$D$189:$F$189</c:f>
          <c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/>
            <c:pt idx="0"><c:v>2015</c:v></c:pt>
            <c:pt idx="1"><c:v>2016</c:v></c:pt>
            <c:pt idx="2"><c:v>2017</c:v></c:pt>
          </c:numCache></c:numRef></c:cat>"#,
    );
    let chart = read(raw_chart(&bars(&source)), 2).unwrap();
    let categories = &chart.groups[0].series[0].categories;
    let ChartSource::Ref {
        formula,
        cache:
            Some(ChartCache::Numbers {
                declared_count,
                format_code,
                points,
            }),
    } = categories
    else {
        panic!("expected numeric categories, got {categories:?}");
    };
    assert_eq!(formula, "Графики!$D$189:$F$189");
    assert_eq!(*declared_count, Some(3));
    assert_eq!(format_code.as_deref(), Some("General"));
    assert_eq!(
        points
            .iter()
            .map(|point| (point.idx, point.value.raw.as_str(), point.value.value))
            .collect::<Vec<_>>(),
        [
            (0, "2015", 2015.0),
            (1, "2016", 2016.0),
            (2, "2017", 2017.0)
        ]
    );
}

#[test]
fn malformed_values_keep_context_and_bytes() {
    for text in [
        "", " 1", "1 ", "NaN", "INF", "1e999", "1e", "1.2.3", "--2", "７",
    ] {
        let source = format!(
            r#"<c:val><c:numLit><c:pt idx="0"><c:v>{text}</c:v></c:pt></c:numLit></c:val>"#
        );
        let err = read(raw_chart(&bars(&series(&source))), 2).unwrap_err();
        std::assert_matches!(
            err,
            ooxml_pptx::Error::ChartCacheMalformed {
                group: Some(0),
                series: Some(0),
                role: Some("val"),
                ..
            }
        );
    }
    for invalid in [
        r#"<c:ptCount val="1"/><c:pt idx="1"><c:v>1</c:v></c:pt>"#,
        r#"<c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="0"><c:v>2</c:v></c:pt>"#,
        r#"<c:pt idx="+0"><c:v>1</c:v></c:pt>"#,
        r#"<c:pt idx="0"/>"#,
        r#"<c:pt idx="0"><c:v>1<c:ignored/>2</c:v></c:pt>"#,
        r#"<c:ptCount val="1"/><c:ptCount val="2"/>"#,
    ] {
        let source = format!("<c:val><c:numLit>{invalid}</c:numLit></c:val>");
        reject(raw_chart(&bars(&series(&source))), 2, "ChartCacheMalformed");
    }
    let valid = series(
        r#"<c:cat><c:numRef><c:f>A!B2</c:f><c:numCache>
        <c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>1.</c:v></c:pt>
        <c:pt idx="2"><c:v>+.5</c:v></c:pt><c:pt idx="3"><c:v>1E3</c:v></c:pt>
        <c:pt idx="4"><c:v>1e+3</c:v></c:pt><c:pt idx="5"><c:v>1e-999</c:v></c:pt>
    </c:numCache></c:numRef></c:cat>"#,
    );
    read(raw_chart(&bars(&valid)), 2).unwrap();
}

#[test]
fn rejects_ambiguous_or_unsupported_data_paths() {
    for malformed in [
        "<c:barChart/>",
        "<c:barChart><c:barDir/><c:barDir/></c:barChart>",
        "<c:barChart><c:barDir/><c:ser><c:idx val=\"0\"/></c:ser></c:barChart>",
    ] {
        reject(raw_chart(malformed), 2, "ChartCacheMalformed");
    }
    for invalid in [
        "<c:val/><c:val/>",
        "<c:val><c:strLit/></c:val>",
        "<c:val><c:numRef><c:f>a</c:f><c:f>b</c:f></c:numRef></c:val>",
        "<c:val><c:numRef><c:f>a</c:f><c:numCache/><c:numCache/></c:numRef></c:val>",
    ] {
        reject(raw_chart(&bars(&series(invalid))), 2, "ChartCacheMalformed");
    }
    for invalid in [
        "<mc:AlternateContent/>",
        "<x:unexpected/>",
        "<c:val><mc:AlternateContent/></c:val>",
        "<c:val><c:numRef><c:f>A!B2</c:f><c:numCache><x:numCache/></c:numCache></c:numRef></c:val>",
    ] {
        reject(raw_chart(&bars(&series(invalid))), 2, "UnsupportedContent");
    }
    for naked in ["", "<c:chart><c:plotArea/><c:plotArea/></c:chart>"] {
        let input = changed(CHART, |_| {
            format!(r#"<c:chartSpace xmlns:c="{C}">{naked}</c:chartSpace>"#)
        });
        reject(input, 2, "ChartCacheMalformed");
    }
    reject(
        raw_chart("<c:bar3DChart/><c:lineChart/>"),
        2,
        "UnsupportedContent",
    );
    let input = changed(CHART, |_| {
        format!(
            r#"<c:chartSpace xmlns:c="{C}" xmlns:mc="{MC}"><mc:AlternateContent><mc:Fallback><c:chart/></mc:Fallback></mc:AlternateContent></c:chartSpace>"#
        )
    });
    reject(input, 2, "UnsupportedContent");
}

#[test]
fn rejects_alternate_content_at_each_direct_chart_scope() {
    for (parent, wrapped) in [
        ("chart", "<c:title/>"),
        ("plotArea", "<c:lineChart/>"),
        (
            "barChart",
            "<c:ser><c:idx val=\"4\"/><c:order val=\"3\"/></c:ser>",
        ),
    ] {
        let input = changed(CHART, |_| {
            let chart = format!(
                r#"<c:chartSpace xmlns:c="{C}" xmlns:mc="{MC}" xmlns:feature="urn:future">
                  <c:chart><c:plotArea>{}</c:plotArea></c:chart>
                </c:chartSpace>"#,
                bars(&series(""))
            );
            let closing = format!("</c:{parent}>");
            let wrapper = format!(
                r#"<mc:AlternateContent><mc:Choice Requires="feature">{wrapped}</mc:Choice>
                  <mc:Fallback>{wrapped}</mc:Fallback></mc:AlternateContent>"#
            );
            assert_eq!(chart.matches(&closing).count(), 1);
            chart.replacen(&closing, &format!("{wrapper}{closing}"), 1)
        });
        let error = read(input, 2).expect_err(parent);
        assert_eq!(error.kind(), "UnsupportedContent", "{parent}: {error:?}");
        assert!(error.cell().is_none(), "{parent}: {error:?}");
    }
}

#[test]
fn validates_frame_and_relationships_before_reading() {
    reject(fixture(), 4000, "ShapeNotFound");
    reject(fixture(), 4, "NotAChart");
    for replacement in ["/image", "/chartX"] {
        reject(
            changed(RELS, |s| {
                s.replace(r#"/chart""#, &format!(r#"{replacement}""#))
            }),
            2,
            "ChartPartUnavailable",
        );
    }
    reject(
        changed(RELS, |s| s.replace(r#"Id="rId2""#, r#"Id="rId3""#)),
        2,
        "ChartPartUnavailable",
    );
    reject(
        changed(RELS, |s| s.replace("chart1.xml", "missing.xml")),
        2,
        "ChartPartUnavailable",
    );
    reject(
        changed(RELS, |s| {
            s.replace(r#"chart1.xml"/>"#, r#"chart1.xml" TargetMode="External"/>"#)
        }),
        2,
        "ChartPartUnavailable",
    );
    reject(
        changed(RELS, |s| {
            s.replace("</Relationships>", r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/></Relationships>"#)
        }),
        2,
        "ChartPartUnavailable",
    );
    reject(
        changed(CHART, |_| "<unclosed".into()),
        2,
        "ChartPartUnavailable",
    );
    reject(
        changed(CHART, |_| "<notChartSpace/>".into()),
        2,
        "UnsupportedContent",
    );
    reject(
        changed(SLIDE, |s| {
            s.replace(r#"id="4" name="Title 3""#, r#"id="2" name="Title 3""#)
        }),
        2,
        "AmbiguousShapeId",
    );
    reject(
        changed(SLIDE, |s| s.replace(r#"r:id="rId2""#, r#"id="rId2""#)),
        2,
        "NotAChart",
    );
    let grouped = changed(SLIDE, |s| {
        s.replace("<p:graphicFrame>", r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="71" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:graphicFrame>"#)
        .replace("</p:graphicFrame>", "</p:graphicFrame></p:grpSp>")
    });
    assert_eq!(read(grouped, 2).unwrap(), read(fixture(), 2).unwrap());
    let alternated = changed(SLIDE, |s| {
        s.replace(
            "<p:graphicFrame>",
            &format!(
                r#"<mc:AlternateContent xmlns:mc="{MC}"><mc:Choice Requires="p"><p:graphicFrame>"#
            ),
        )
        .replace(
            "</p:graphicFrame>",
            "</p:graphicFrame></mc:Choice></mc:AlternateContent>",
        )
    });
    reject(alternated, 2, "InsideAlternateContent");
}

#[test]
#[ignore = "requires the pinned PPTX corpora in PPTX_CHART_CORPUS"]
fn pinned_chart_cache() {
    use ooxml_pptx::ShapeKind;
    use sha2::{Digest, Sha256};
    use std::collections::{BTreeMap, HashSet};
    use std::path::{Path, PathBuf};

    fn scan(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                scan(&entry.path(), out);
            } else if kind.is_file() && entry.path().extension().is_some_and(|ext| ext == "pptx") {
                out.push(entry.path());
            }
        }
    }

    let mut files = Vec::new();
    for root in
        std::env::split_paths(&std::env::var_os("PPTX_CHART_CORPUS").expect("pinned input roots"))
    {
        scan(&root, &mut files);
    }
    scan(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/fixtures/pptx"),
        &mut files,
    );
    let mut seen = HashSet::new();
    let mut outcomes = BTreeMap::new();
    for file in files {
        let bytes = std::fs::read(&file).unwrap();
        if !seen.insert(Sha256::digest(&bytes)) {
            continue;
        }
        let Ok(mut deck) = Presentation::from_bytes(bytes) else {
            continue;
        };
        let baseline = deck.to_bytes().unwrap();
        for index in 0..deck.slide_count() {
            let Ok(slide) = deck.slide(index) else {
                continue;
            };
            let ids = slide.shapes().into_iter().filter(|shape| {
                matches!(shape.kind(), ShapeKind::GraphicFrame { uri: Some(uri) } if uri == C)
            }).filter_map(|shape| shape.id().ok()).collect::<Vec<_>>();
            for id in ids {
                let outcome = match deck.bar_chart(index, id) {
                    Ok(_) => "barChart".into(),
                    Err(err) => err.to_string(),
                };
                *outcomes.entry(outcome).or_insert(0usize) += 1;
            }
        }
        assert!(
            deck.to_bytes().unwrap() == baseline,
            "{} changed",
            file.display()
        );
    }
    assert!(outcomes.get("barChart").is_some_and(|count| *count > 0));
    eprintln!(
        "{} distinct files, standard chart reads: {outcomes:?}",
        seen.len()
    );
}

#[test]
fn rejects_foreign_children_of_the_slide_chart_carrier() {
    for injected in [
        format!(
            r#"<mc:AlternateContent xmlns:mc="{MC}" xmlns:feature="urn:future"><mc:Choice Requires="feature"/><mc:Fallback/></mc:AlternateContent>"#
        ),
        r#"<x:foreign xmlns:x="urn:future"/>"#.to_owned(),
    ] {
        for (id, kind) in [
            (r#"r:id="rId2""#, "UnsupportedContent"),
            (r#"r:id="""#, "NotAChart"),
            ("", "NotAChart"),
        ] {
            let input = changed(SLIDE, |slide| {
                let carrier_end = r#"r:id="rId2" />"#;
                assert_eq!(slide.matches(carrier_end).count(), 1);
                slide.replace(carrier_end, &format!("{id}>{injected}</c:chart>"))
            });
            reject(input, 2, kind);
        }
    }
}

#[test]
fn chart_cache_resolves_an_internal_target_with_surrounding_xml_whitespace() {
    let input = changed(RELS, |xml| {
        xml.replace("../charts/chart1.xml", "&#x9;../charts/chart1.xml&#xA;")
    });
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    assert_eq!(deck.bar_chart(0, 2).unwrap(), read(fixture(), 2).unwrap());
    assert!(deck.to_bytes().unwrap() == input, "reading the chart changed its package");
}
